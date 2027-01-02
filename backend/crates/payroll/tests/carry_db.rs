//! T-0150 slice 3 against a real PostgreSQL: an unpaid salary goes with the next one. It is paid in exactly one place,
//! also when two people act at once and when the later run is calculated again, deleted, sent or sent back; the later
//! run and its payslips are the same with and without it; the employee who is not in the later run is never lost.
//! Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, Money, PageRequest, TenantContext};
use loans::loans::PayoutMethod;
use payroll::Payroll;
use payroll::carry::{self, SalaryCarryInput, SalaryCarryStepKind};
use payroll::payments::{
    self, RunPaymentItem, RunPaymentState, RunPayments, SalaryPaymentAction, SalaryPaymentInput,
    SalaryPaymentStatus, SalaryPaymentTarget, SalaryPaymentUndoInput,
};
use payroll::payslips::Payslip;
use payroll::receipts::{self, SalaryAnswer, SalaryAnswerInput};
use payroll::runs::{EntryKind, PayrollRun, PayrollRunInput, RunEntryInput, RunStatus};
use payroll::wps::{SkipReason, WpsFileInput};
use uuid::Uuid;

/// T-0244 S5: `payroll::runs::create`, also behind an earlier month that is still open (409 PREVIOUS_UNCLOSED) or
/// before the latest month (409 EARLIER_THAN_LATEST). These tests need several open months at once, or build months
/// newest first, as a reopened month or the release before S5 leaves them; such a run is written as `runs::create`
/// writes it. Every other answer is passed on.
async fn create_run(
    module: &payroll::Payroll,
    by: &access::Caller<'_>,
    meta: &audit::RequestMeta,
    input: &payroll::runs::PayrollRunInput,
) -> Result<payroll::runs::PayrollRun, kernel::AppError> {
    match payroll::runs::create(module, by, meta, input).await {
        Err(error)
            if error.details.first().is_some_and(|detail| {
                detail.code == "PREVIOUS_UNCLOSED" || detail.code == "EARLIER_THAN_LATEST"
            }) =>
        {
            let tenant = by.principal.tenant;
            let mut tx = module.database().begin_tenant(&tenant).await.unwrap();
            let id: uuid::Uuid = sqlx::query_scalar(
                "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end, created_by_membership_id) \
                 SELECT $1, $2, m.d, (m.d + interval '1 month - 1 day')::date, $4 FROM (SELECT $3::date AS d) m RETURNING id",
            )
            .bind(*tenant.tenant_id.as_uuid())
            .bind(input.legal_entity_id)
            .bind(format!("{}-01", input.month))
            .bind(by.principal.membership_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            tx.commit().await.unwrap();
            payroll::runs::get(module, by, id).await
        }
        other => other,
    }
}

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    alerts::PERMISSIONS,
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    leave::PERMISSIONS,
    attendance::PERMISSIONS,
    payroll::PERMISSIONS,
]);
const REASON: &str = "Synthetic reason";

struct World {
    db: TestDb,
    tenant: TenantContext,
    module: Payroll,
    hr: Principal,
    second_hr: Principal,
    /// Linked to the employee E1.
    employee: Principal,
    entity: Uuid,
    /// E1 and E2.
    people: [Uuid; 2],
}

const E1: usize = 0;
const E2: usize = 1;

fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

fn meta() -> RequestMeta {
    RequestMeta::default()
}

/// 11 February 2027: October 2026 to January 2027 are over, and nobody has a punch.
async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let role = async |role| member_with_role(db.migrator(), db.app_user(), tenant, role).await;
    // The approver of the runs.
    role(DefaultRole::Owner).await;
    let hr = role(DefaultRole::HrAdmin).await;
    let second_hr = role(DefaultRole::HrAdmin).await;
    let employee = role(DefaultRole::Employee).await;
    let t = *tenant.tenant_id.as_uuid();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en, mhrsd_office_code, mhrsd_sequence) \
         VALUES ($1, 'منشأة', 'Synthetic Main', '1', '12345') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) \
         VALUES ($1, 'payroll.attendance_source', 'string', '\"LIVE\"')",
    )
    .bind(t)
    .execute(&mut *tx)
    .await
    .unwrap();
    let mut people = [Uuid::nil(); 2];
    for (index, (code, wage)) in [("E1", 600_000i64), ("E2", 500_000)]
        .into_iter()
        .enumerate()
    {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', '2020-01-01', $3) \
             RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary) \
             VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', 48, $3)",
        )
        .bind(t)
        .bind(id)
        .bind(wage)
        .execute(&mut *tx)
        .await
        .unwrap();
        people[index] = id;
    }
    people::directory::seed_user_link(&mut tx, people[E1], employee.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let module = Payroll::new(
        db.app_user().clone(),
        Arc::new(FakeClock::new(
            Utc.with_ymd_and_hms(2027, 2, 11, 9, 0, 0).unwrap(),
        )),
        Arc::new(leave::calendar::LeaveCalendar),
        None,
    );
    World {
        db,
        tenant,
        module,
        hr,
        second_hr,
        employee,
        entity,
        people,
    }
}

async fn draft(w: &World, month: &str) -> Uuid {
    let input = PayrollRunInput {
        legal_entity_id: w.entity,
        month: month.into(),
    };
    create_run(&w.module, &caller(&w.hr), &meta(), &input)
        .await
        .unwrap()
        .id
}

async fn calculate(w: &World, run: Uuid) -> PayrollRun {
    payroll::runs::calculate_run(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap()
}

async fn send(w: &World, run: Uuid) -> PayrollRun {
    payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap()
}

/// A statement in the tenant of `w`, as the app role; $1 = `id`.
async fn run_sql(w: &World, statement: &'static str, id: Uuid) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(statement)
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// Approved as the decision job does it, then locked.
async fn approve_and_lock(w: &World, run: Uuid) {
    run_sql(
        w,
        "UPDATE payroll_runs SET status = 'APPROVED', approved_at = now() WHERE id = $1",
        run,
    )
    .await;
    let locked = payroll::runs::lock(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    assert_eq!(locked.status, RunStatus::Locked);
}

async fn locked(w: &World, month: &str) -> Uuid {
    let run = draft(w, month).await;
    calculate(w, run).await;
    send(w, run).await;
    approve_and_lock(w, run).await;
    run
}

async fn page(w: &World, run: Uuid) -> RunPayments {
    payments::list(&w.module, &caller(&w.hr), run)
        .await
        .unwrap()
}

fn targets(rows: &[&RunPaymentItem]) -> Vec<SalaryPaymentTarget> {
    rows.iter()
        .map(|row| SalaryPaymentTarget {
            payslip_id: row.payslip_id,
            expected_version: row.version,
        })
        .collect()
}

fn carry_input(rows: &[&RunPaymentItem]) -> SalaryCarryInput {
    SalaryCarryInput {
        payslips: targets(rows),
        reason: REASON.into(),
        idempotency_key: Uuid::now_v7(),
    }
}

async fn put(
    w: &World,
    who: &Principal,
    run: Uuid,
    rows: &[&RunPaymentItem],
) -> Result<RunPayments, AppError> {
    carry::carry(&w.module, &caller(who), &meta(), run, &carry_input(rows)).await
}

fn undo_input(rows: &[&RunPaymentItem]) -> SalaryPaymentUndoInput {
    SalaryPaymentUndoInput {
        payslips: targets(rows),
        reason: REASON.into(),
        idempotency_key: Uuid::now_v7(),
    }
}

async fn take_back(
    w: &World,
    run: Uuid,
    rows: &[&RunPaymentItem],
) -> Result<RunPayments, AppError> {
    carry::undo(&w.module, &caller(&w.hr), &meta(), run, &undo_input(rows)).await
}

async fn undo_payment(
    w: &World,
    run: Uuid,
    rows: &[&RunPaymentItem],
) -> Result<RunPayments, AppError> {
    payments::undo(&w.module, &caller(&w.hr), &meta(), run, &undo_input(rows)).await
}

fn transfer(rows: &[&RunPaymentItem]) -> SalaryPaymentInput {
    SalaryPaymentInput {
        payslips: targets(rows),
        paid_on: CivilDate::from_ymd(2027, 2, 1).unwrap(),
        method: PayoutMethod::BankTransfer,
        reference: Some("TRX-001".into()),
        method_reason: None,
        note: None,
        idempotency_key: Uuid::now_v7(),
    }
}

async fn pay(
    w: &World,
    who: &Principal,
    run: Uuid,
    rows: &[&RunPaymentItem],
) -> Result<RunPayments, AppError> {
    payments::record(&w.module, &caller(who), &meta(), run, &transfer(rows)).await
}

/// The status and every `field code` of a refusal.
fn refused<T: std::fmt::Debug>(result: Result<T, AppError>) -> (ErrorCode, String) {
    let error = result.unwrap_err();
    let details: Vec<String> = error
        .details
        .iter()
        .map(|d| format!("{} {}", d.field, d.code))
        .collect();
    (error.code, details.join(", "))
}

fn conflict(details: &str) -> (ErrorCode, String) {
    (ErrorCode::Conflict, details.to_owned())
}

/// (people, halalas)
fn sum(part: payments::RunPaymentSum) -> (i64, i64) {
    (part.people, part.amount.halalas())
}

/// Everybody's payslip without what changes with every calculation: its id.
async fn slips(w: &World, run: Uuid) -> Vec<Payslip> {
    let everything = PageRequest::new(None, None).unwrap();
    let mut slips = payroll::payslips::list(&w.module, &caller(&w.hr), run, &everything)
        .await
        .unwrap()
        .items;
    for slip in &mut slips {
        slip.id = Uuid::nil();
    }
    slips
}

/// The open places of a payslip: 1 at most, whatever happened.
async fn open_places(w: &World, run: Uuid, employee: Uuid) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let count = sqlx::query_scalar(
        "SELECT count(*) FROM payroll_salary_places WHERE run_id = $1 AND employee_id = $2 AND closed_at IS NULL",
    )
    .bind(run)
    .bind(employee)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    count
}

/// Who was told `kind`.
async fn told(w: &World, kind: &str) -> usize {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows: Vec<Uuid> =
        sqlx::query_scalar("SELECT recipient_membership_id FROM notifications WHERE kind = $1")
            .bind(kind)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    tx.rollback().await.unwrap();
    rows.len()
}

/// The equations of spec §7, from the rows of the page.
fn assert_sums(page: &RunPayments) {
    let s = page.summary;
    let halalas = |part: payments::RunPaymentSum| part.amount.halalas();
    assert_eq!(
        halalas(s.to_pay),
        halalas(s.due) + halalas(s.paid) + halalas(s.not_received) + halalas(s.with_later)
    );
    let later = page.items.iter().filter(|i| i.carried.is_some());
    assert_eq!(
        halalas(s.with_later),
        later.map(|i| i.amount.halalas()).sum::<i64>()
    );
    let earlier = page.earlier.iter().map(|i| i.amount.halalas());
    assert_eq!(halalas(s.earlier.to_pay), earlier.sum::<i64>());
    assert_eq!(
        halalas(s.earlier.to_pay),
        halalas(s.earlier.due) + halalas(s.earlier.paid) + halalas(s.earlier.not_received)
    );
}

/// The whole way: forgotten in October, put with November, paid there, undone, paid, answered by the employee.
#[tokio::test]
async fn a_forgotten_salary_is_paid_with_the_next_one_and_changes_nothing_of_it() {
    let w = world().await;
    let october = locked(&w, "2026-10").await;
    let november = draft(&w, "2026-11").await;
    let plain = calculate(&w, november).await;
    let plain_slips = slips(&w, november).await;
    let october_slips = slips(&w, october).await;

    let start = page(&w, october).await;
    let net = start.items[E1].amount;
    assert_eq!(
        start.items[E1].allowed_actions,
        [SalaryPaymentAction::Record, SalaryPaymentAction::Carry]
    );
    pay(&w, &w.hr, october, &[&start.items[E2]]).await.unwrap();
    let input = carry_input(&[&start.items[E1]]);
    let put = carry::carry(&w.module, &caller(&w.hr), &meta(), october, &input)
        .await
        .unwrap();
    let row = &put.items[0];
    assert_eq!(row.status, SalaryPaymentStatus::Due);
    assert_eq!(row.allowed_actions, [SalaryPaymentAction::UndoCarry]);
    let goes = row.carried.as_ref().unwrap();
    assert_eq!(
        (goes.run_id, goes.month.as_deref(), goes.fixed),
        (Some(november), Some("2026-11"), false)
    );
    // October owes nobody any more; its numbers still add up.
    assert_eq!(put.summary.state, RunPaymentState::Done);
    assert_eq!(sum(put.summary.with_later), (1, net.halalas()));
    assert_sums(&page(&w, october).await);
    // The same save again changes nothing; its key for something else is refused, in both directions.
    let again = carry::carry(&w.module, &caller(&w.hr), &meta(), october, &input)
        .await
        .unwrap();
    assert_eq!(again, put);
    let other = SalaryPaymentInput {
        idempotency_key: input.idempotency_key,
        ..transfer(&[row])
    };
    let result = payments::record(&w.module, &caller(&w.hr), &meta(), october, &other).await;
    assert_eq!(refused(result), conflict("idempotency_key KEY_REUSED"));

    // Not at its own month: neither by hand nor in the bank file.
    let result = pay(&w, &w.second_hr, october, &[row]).await;
    assert_eq!(refused(result), conflict("payslips[0] CARRIED"));
    let file = async || {
        payroll::wps::export(
            &w.module,
            &caller(&w.hr),
            &meta(),
            october,
            &WpsFileInput::default(),
        )
        .await
        .unwrap()
        .skipped
        .iter()
        .map(|s| s.reason)
        .collect::<Vec<_>>()
    };
    assert_eq!(
        file().await,
        [SkipReason::WithLaterSalary, SkipReason::AlreadyPaid]
    );

    // November asks for no new calculation, and a new one gives the same figures.
    let shown = carry::of_run(&w.module, &caller(&w.hr), november)
        .await
        .unwrap();
    assert_eq!((shown.people, shown.amount), (1, net));
    assert_eq!(
        (shown.items[0].in_run, shown.items[0].can_undo),
        (Some(true), true)
    );
    assert_eq!(shown.items[0].run_id, october);
    let before = payroll::runs::get(&w.module, &caller(&w.hr), november)
        .await
        .unwrap();
    assert_eq!(before, plain);
    let after = calculate(&w, november).await;
    let figures = |run: &PayrollRun| {
        (
            run.gross_total,
            run.deduction_total,
            run.net_total,
            run.employer_contribution_total,
            run.warning_count,
        )
    };
    assert_eq!(figures(&after), figures(&plain));
    assert_eq!(slips(&w, november).await, plain_slips);

    // Sent: the two belong together, and the approver reads it beside the totals.
    let sent = send(&w, november).await;
    assert_eq!(figures(&sent), figures(&plain));
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let facts: serde_json::Value =
        sqlx::query_scalar("SELECT facts FROM approval_requests WHERE id = $1")
            .bind(sent.approval_request_id.unwrap())
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(facts["earlier_salary_people"], 1);
    assert_eq!(facts["earlier_salary_total"], net.halalas());
    assert_eq!(facts["net_total"], plain.net_total.halalas());
    let row = page(&w, october).await.items.remove(E1);
    assert!(row.carried.as_ref().unwrap().fixed && row.allowed_actions.is_empty());
    let result = take_back(&w, october, &[&row]).await;
    assert_eq!(refused(result), conflict("payslips[0] CARRY_FIXED"));

    // Locked: it stands on the page of November, apart from November's own numbers.
    approve_and_lock(&w, november).await;
    let both = page(&w, november).await;
    assert_sums(&both);
    assert_eq!((both.items.len(), both.earlier.len()), (2, 1));
    assert_eq!(both.summary.to_pay.amount, plain.net_total);
    assert_eq!(sum(both.summary.earlier.due), (1, net.halalas()));
    assert_eq!(
        (both.earlier[0].month.as_str(), both.earlier[0].amount),
        ("2026-10", net)
    );
    // The bank file of October can send it now.
    assert_eq!(file().await, [SkipReason::NoIban, SkipReason::AlreadyPaid]);
    let result = pay(&w, &w.hr, october, &[&row]).await;
    assert_eq!(refused(result), conflict("payslips[0] CARRIED"));

    // Both parts of one person in one save; then the rest of November.
    let paid = pay(&w, &w.hr, november, &[&both.items[E1], &both.earlier[0]])
        .await
        .unwrap();
    assert_eq!((paid.items.len(), paid.earlier.len()), (1, 1));
    assert_eq!(paid.earlier[0].status, SalaryPaymentStatus::HandedOver);
    let rest = pay(&w, &w.hr, november, &[&both.items[E2]]).await.unwrap();
    assert_eq!(rest.summary.state, RunPaymentState::Done);
    let result = pay(&w, &w.hr, november, &[&paid.earlier[0]]).await;
    assert_eq!(refused(result), conflict("payslips[0] ALREADY_PAID"));
    assert_eq!(open_places(&w, october, w.people[E1]).await, 1);
    let at_home = page(&w, october).await;
    assert_sums(&at_home);
    assert_eq!(at_home.items[E1].status, SalaryPaymentStatus::HandedOver);
    assert!(at_home.items[E1].allowed_actions.is_empty());

    // A wrong record goes back to November, not to October.
    let undone = undo_payment(&w, november, &[&paid.earlier[0]])
        .await
        .unwrap();
    assert_eq!(undone.earlier[0].status, SalaryPaymentStatus::Due);
    assert_eq!(undone.summary.state, RunPaymentState::Partly);
    let result = take_back(&w, october, &[&undone.earlier[0]]).await;
    assert_eq!(refused(result), conflict("payslips[0] CARRY_FIXED"));
    pay(&w, &w.second_hr, november, &[&undone.earlier[0]])
        .await
        .unwrap();

    // The employee answers for October on the payslip of October; November is open again because of it.
    let own = payroll::payslips::get_own(&w.module, &caller(&w.employee), october)
        .await
        .unwrap()
        .payment
        .unwrap();
    assert_eq!(own.carried.unwrap().month.as_deref(), Some("2026-11"));
    let answer = SalaryAnswerInput {
        answer: SalaryAnswer::NotReceived,
        note: None,
        expected_version: own.version,
    };
    receipts::answer_own(&w.module, &caller(&w.employee), &meta(), october, &answer)
        .await
        .unwrap();
    let denied = page(&w, november).await;
    assert_sums(&denied);
    assert_eq!(denied.summary.state, RunPaymentState::Partly);
    assert_eq!(denied.summary.earlier.not_received.people, 1);
    assert_eq!(page(&w, october).await.summary.state, RunPaymentState::Done);

    // His payslip of November names it under the net, the PDF is made with it, and the year counts it once.
    let slip = payroll::payslips::get_own(&w.module, &caller(&w.employee), november)
        .await
        .unwrap();
    let earlier = slip.payment.unwrap().earlier;
    assert_eq!(earlier.len(), 1);
    assert_eq!(
        (earlier[0].month.as_str(), earlier[0].amount),
        ("2026-10", net)
    );
    for language in [
        payroll::payslip_pdf::PayslipLanguage::Ar,
        payroll::payslip_pdf::PayslipLanguage::En,
    ] {
        let employee = caller(&w.employee);
        let pdf =
            payroll::payslips::pdf_own(&w.module, &employee, &meta(), november, language).await;
        assert!(pdf.unwrap().bytes.starts_with(b"%PDF"));
    }
    assert_eq!(slips(&w, november).await, plain_slips);
    assert_eq!(slips(&w, october).await, october_slips);

    let history = payments::history(&w.module, &caller(&w.hr), row.payslip_id)
        .await
        .unwrap();
    assert_eq!(history.events.len(), 4, "paid, undone, paid, denied");
    assert_eq!(history.carry_steps.len(), 1);
    let step = &history.carry_steps[0];
    assert_eq!(step.kind, SalaryCarryStepKind::Carried);
    assert_eq!(step.month.as_deref(), Some("2026-11"));
    assert_eq!(step.reason.as_deref(), Some(REASON));
    w.db.drop_database().await;
}

/// The later run is deleted, made again, sent and sent back: the amount is in one place all the time.
#[tokio::test]
async fn the_later_run_may_go_and_come_back() {
    let w = world().await;
    let october = locked(&w, "2026-10").await;
    let start = page(&w, october).await;
    // No later run yet: it waits for the next one.
    put(&w, &w.hr, october, &[&start.items[E1]]).await.unwrap();
    let goes = async || page(&w, october).await.items.remove(E1).carried.unwrap();
    assert_eq!((goes().await.run_id, goes().await.fixed), (None, false));

    // December is made first, then November: the earlier one takes it.
    let december = draft(&w, "2026-12").await;
    assert_eq!(goes().await.run_id, Some(december));
    let november = draft(&w, "2026-11").await;
    calculate(&w, november).await;
    assert_eq!(goes().await.run_id, Some(november));
    let nothing = carry::of_run(&w.module, &caller(&w.hr), december)
        .await
        .unwrap();
    assert!(nothing.items.is_empty());

    payroll::run_delete::delete(&w.module, &caller(&w.hr), &meta(), november)
        .await
        .unwrap();
    assert_eq!(goes().await.run_id, Some(december));
    assert_eq!(open_places(&w, october, w.people[E1]).await, 1);

    // Sent, then sent back: still with that run, and free to be taken back; sent again: fixed again.
    calculate(&w, december).await;
    send(&w, december).await;
    assert!(goes().await.fixed);
    const SENT_BACK: &str =
        "UPDATE payroll_runs SET status = 'CALCULATED', approved_at = NULL WHERE id = $1";
    run_sql(&w, SENT_BACK, december).await;
    assert_eq!(
        (goes().await.run_id, goes().await.fixed),
        (Some(december), false)
    );
    calculate(&w, december).await;
    send(&w, december).await;
    run_sql(&w, SENT_BACK, december).await;
    let row = page(&w, october).await.items.remove(E1);
    let back = take_back(&w, october, &[&row]).await.unwrap();
    assert_eq!(back.items[0].carried, None);
    assert_eq!(back.summary.state, RunPaymentState::NotStarted);
    // Sent without him now, and nobody can join it any more.
    send(&w, december).await;
    let result = put(&w, &w.hr, october, &[&back.items[0]]).await;
    assert_eq!(refused(result), conflict("status NO_OPEN_RUN"));
    approve_and_lock(&w, december).await;
    assert!(page(&w, december).await.earlier.is_empty());
    let slip = payroll::payslips::get_own(&w.module, &caller(&w.employee), december)
        .await
        .unwrap();
    assert!(slip.payment.unwrap().earlier.is_empty());

    // Paid alone in its own month, as if nothing had been.
    let paid = pay(&w, &w.hr, october, &[&back.items[0]]).await.unwrap();
    assert_eq!(paid.items[0].status, SalaryPaymentStatus::HandedOver);
    let result = put(&w, &w.hr, october, &[&paid.items[0]]).await;
    assert_eq!(refused(result), conflict("payslips[0] ALREADY_PAID"));
    assert_eq!(open_places(&w, october, w.people[E1]).await, 1);
    w.db.drop_database().await;
}

/// Not paid with November either: it moves on to December, and the paper of November keeps what it said.
#[tokio::test]
async fn it_can_move_on_once_its_run_is_locked() {
    let w = world().await;
    let october = locked(&w, "2026-10").await;
    let start = page(&w, october).await;
    put(&w, &w.hr, october, &[&start.items[E1]]).await.unwrap();
    let november = locked(&w, "2026-11").await;
    let there = page(&w, november).await;
    // His November too, in one save with the October part.
    let moved = put(&w, &w.hr, november, &[&there.items[E1], &there.earlier[0]])
        .await
        .unwrap();
    assert!(moved.earlier.is_empty());
    assert_eq!(moved.summary.earlier.to_pay.people, 0);
    let december = locked(&w, "2026-12").await;
    let there = page(&w, december).await;
    assert_sums(&there);
    let months: Vec<&str> = there.earlier.iter().map(|i| i.month.as_str()).collect();
    assert_eq!(months, ["2026-10", "2026-11"]);
    assert_eq!(there.summary.earlier.due.people, 2);
    let slip = async |run| {
        payroll::payslips::get_own(&w.module, &caller(&w.employee), run)
            .await
            .unwrap()
            .payment
            .unwrap()
            .earlier
            .len()
    };
    assert_eq!((slip(november).await, slip(december).await), (1, 2));
    pay(&w, &w.hr, december, &[&there.earlier[0], &there.earlier[1]])
        .await
        .unwrap();
    for run in [october, november] {
        assert_eq!(open_places(&w, run, w.people[E1]).await, 1);
        assert_sums(&page(&w, run).await);
    }
    w.db.drop_database().await;
}

/// He has no payslip in the next run: sending it makes his old salary due again, and HR is told.
#[tokio::test]
async fn who_is_not_in_the_next_run_is_due_again_and_never_lost() {
    let w = world().await;
    let october = locked(&w, "2026-10").await;
    let start = page(&w, october).await;
    put(&w, &w.hr, october, &[&start.items[E1], &start.items[E2]])
        .await
        .unwrap();
    run_sql(
        &w,
        "UPDATE employees SET status = 'INACTIVE', end_date = DATE '2026-10-31' WHERE id = $1",
        w.people[E2],
    )
    .await;
    let november = draft(&w, "2026-11").await;
    calculate(&w, november).await;
    let shown = carry::of_run(&w.module, &caller(&w.hr), november)
        .await
        .unwrap();
    let there: Vec<_> = shown.items.iter().map(|i| i.in_run).collect();
    assert_eq!(there, [Some(true), Some(false)]);
    assert_eq!(shown.people, 1);

    send(&w, november).await;
    let now = page(&w, october).await;
    assert_sums(&now);
    assert!(now.items[E1].carried.as_ref().unwrap().fixed);
    assert_eq!(now.items[E2].carried, None);
    assert_eq!(now.summary.due.people, 1);
    // The owner and both HR admins.
    assert_eq!(told(&w, "SALARY_CARRY_FAILED").await, 3);
    let history = payments::history(&w.module, &caller(&w.hr), now.items[E2].payslip_id)
        .await
        .unwrap();
    let kinds: Vec<_> = history.carry_steps.iter().map(|s| s.kind).collect();
    assert_eq!(
        kinds,
        [SalaryCarryStepKind::NotInRun, SalaryCarryStepKind::Carried]
    );
    assert_eq!(history.carry_steps[0].by, None);
    // He left before November: there is no next salary for him.
    approve_and_lock(&w, november).await;
    draft(&w, "2026-12").await;
    let result = put(&w, &w.hr, october, &[&now.items[E2]]).await;
    assert_eq!(refused(result), conflict("payslips[0] LEAVES_BEFORE"));
    pay(&w, &w.hr, october, &[&now.items[E2]]).await.unwrap();
    w.db.drop_database().await;
}

/// Two people at the same moment: one of the two things happens, never both.
#[tokio::test]
async fn two_at_once_put_it_in_one_place() {
    let w = world().await;
    let october = locked(&w, "2026-10").await;
    let november = draft(&w, "2026-11").await;
    calculate(&w, november).await;

    // One pays it alone while the other puts it with November.
    let start = page(&w, october).await;
    let row = [&start.items[E1]];
    let (paid, put_there) = tokio::join!(
        pay(&w, &w.hr, october, &row),
        put(&w, &w.second_hr, october, &row)
    );
    match (paid, put_there) {
        (Ok(_), refusal) => {
            assert_eq!(refused(refusal), conflict("payslips[0] ALREADY_PAID"));
        }
        (refusal, Ok(_)) => assert_eq!(refused(refusal), conflict("payslips[0] CARRIED")),
        both => panic!("one of them must be stored: {both:?}"),
    }
    assert_eq!(open_places(&w, october, w.people[E1]).await, 1);

    // One puts E2 with November while the other sends November.
    let row = [&start.items[E2]];
    let (sender, request) = (caller(&w.second_hr), meta());
    let (put_there, sent) = tokio::join!(
        put(&w, &w.hr, october, &row),
        payroll::runs::review(&w.module, &sender, &request, november)
    );
    sent.unwrap();
    let now = page(&w, october).await.items.remove(E2);
    match put_there {
        // First: it is in November, and fixed there.
        Ok(_) => {
            let goes = now.carried.unwrap();
            assert_eq!((goes.run_id, goes.fixed), (Some(november), true));
        }
        refusal => {
            assert_eq!(refused(refusal), conflict("status NO_OPEN_RUN"));
            assert_eq!(now.carried, None);
            assert_eq!(now.status, SalaryPaymentStatus::Due);
        }
    }

    // Locked: both pay the same old salary with November.
    approve_and_lock(&w, november).await;
    let there = page(&w, november).await;
    if let Some(row) = there.earlier.first() {
        let row = [row];
        let (a, b) = tokio::join!(
            pay(&w, &w.hr, november, &row),
            pay(&w, &w.second_hr, november, &row)
        );
        let refusal = if a.is_ok() { b } else { a };
        assert_eq!(refused(refusal), conflict("payslips[0] ALREADY_PAID"));
        let now = page(&w, november).await;
        assert_eq!(
            now.summary.earlier.paid.people,
            now.summary.earlier.to_pay.people
        );
    }
    for employee in w.people {
        assert!(open_places(&w, october, employee).await <= 1);
    }
    w.db.drop_database().await;
}

/// T-0229: an older salary is wage like any other: through the bank, in cash only with the recorded exemption. And it is
/// not wage of the later month: half of the wage due is the same with and without it.
#[tokio::test]
async fn a_carried_salary_goes_through_the_bank_and_lifts_no_limit() {
    let w = world().await;
    let october = locked(&w, "2026-10").await;
    let november = draft(&w, "2026-11").await;
    let typed = async |halalas: i64| {
        let entry = RunEntryInput {
            employee_id: w.people[E1],
            kind: EntryKind::Deduction,
            code: None,
            name_ar: None,
            name_en: None,
            amount: Some(Money::from_halalas(halalas)),
            overtime_minutes: None,
            days: None,
            note: Some(REASON.into()),
            idempotency_key: None,
            consent_on: None,
            reason: None,
            payment_way: None,
        };
        payroll::runs::add_entry(&w.module, &caller(&w.hr), &meta(), november, &entry)
            .await
            .unwrap()
    };
    // Half of his wage, and social insurance on top: above the half by itself, with room if October counted.
    let too_much = typed(300_000).await;
    calculate(&w, november).await;
    let limit = async || slips(&w, november).await.remove(E1).facts.deduction_limit;
    let before = limit().await.unwrap();
    assert_eq!((before.wage_due, before.half), (600_000, 300_000));
    let start = page(&w, october).await;
    put(&w, &w.hr, october, &[&start.items[E1]]).await.unwrap();
    calculate(&w, november).await;
    assert_eq!(limit().await, Some(before));
    let result = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), november).await;
    assert_eq!(
        refused(result),
        conflict("run SENDING_STOPPED, employee:E1 DEDUCTIONS_OVER_HALF")
    );
    let row = page(&w, october).await.items.remove(E1);
    assert!(
        !row.carried.unwrap().fixed,
        "not tied to a run that was not sent"
    );

    // The version that was read (main #556).
    let (id, version) = (too_much.id, too_much.version);
    payroll::runs::delete_entry(&w.module, &caller(&w.hr), &meta(), november, id, version)
        .await
        .unwrap();
    typed(200_000).await;
    calculate(&w, november).await;
    send(&w, november).await;
    approve_and_lock(&w, november).await;
    let there = page(&w, november).await;
    assert_eq!(there.methods, [PayoutMethod::BankTransfer]);
    let cash = SalaryPaymentInput {
        method: PayoutMethod::Cash,
        reference: None,
        method_reason: Some(REASON.into()),
        ..transfer(&[&there.earlier[0]])
    };
    let cheque = SalaryPaymentInput {
        method: PayoutMethod::Cheque,
        reference: Some("17".into()),
        ..cash.clone()
    };
    let record = async |input: &SalaryPaymentInput| {
        payments::record(&w.module, &caller(&w.hr), &meta(), november, input).await
    };
    let invalid = |details: &str| (ErrorCode::ValidationFailed, details.to_owned());
    assert_eq!(
        refused(record(&cash).await),
        invalid("method CASH_NOT_EXEMPT")
    );
    assert_eq!(
        refused(record(&cheque).await),
        invalid("method NOT_OFFERED")
    );
    assert_eq!(page(&w, november).await, there, "nothing was stored");

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for (key, value) in [
        ("payroll.cash_exemption_reference", "\"SYN-1\""),
        ("payroll.cash_exemption_date", "\"2026-01-01\""),
    ] {
        sqlx::query(
            "INSERT INTO tenant_settings (tenant_id, key, value_type, value) VALUES ($1, $2, 'string', $3::jsonb)",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(key)
        .bind(value)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    let paid = record(&cash).await.unwrap();
    assert_eq!(paid.earlier[0].status, SalaryPaymentStatus::HandedOver);
    w.db.drop_database().await;
}

/// The second layer: the database itself knows where a carried amount may go.
#[tokio::test]
async fn the_database_knows_the_moves_too() {
    let w = world().await;
    let october = locked(&w, "2026-10").await;
    let november = draft(&w, "2026-11").await;
    calculate(&w, november).await;
    let start = page(&w, october).await;
    put(&w, &w.hr, october, &[&start.items[E1]]).await.unwrap();
    const PAID_TOO: &str = "INSERT INTO payroll_salary_places (tenant_id, run_id, employee_id, amount, state, paid_on, \
         method, reference) SELECT p.tenant_id, p.run_id, p.employee_id, p.net_amount, 'HANDED_OVER', \
         DATE '2027-02-01', 'BANK_TRANSFER', 'TRX-1' FROM payroll_payslips p \
         WHERE p.run_id = $1 AND p.employee_id = $2 AND $3::uuid IS NOT NULL";
    const PAID_EARLY: &str = "INSERT INTO payroll_salary_places (tenant_id, run_id, employee_id, amount, state, paid_on, \
         method, reference, home_run_id) SELECT p.tenant_id, p.run_id, p.employee_id, p.net_amount, 'HANDED_OVER', \
         DATE '2027-02-01', 'BANK_TRANSFER', 'TRX-1', $3 FROM payroll_payslips p \
         WHERE p.run_id = $1 AND p.employee_id = $2";
    const WITH_ITSELF: &str = "INSERT INTO payroll_salary_places (tenant_id, run_id, employee_id, amount, state, \
         home_run_id) SELECT p.tenant_id, p.run_id, p.employee_id, p.net_amount, 'CARRIED', p.run_id \
         FROM payroll_payslips p WHERE p.run_id = $1 AND p.employee_id = $2 AND $3::uuid IS NOT NULL";
    const BECOMES_PAID: &str = "UPDATE payroll_salary_places SET state = 'RECEIVED', receipt_via = 'EMPLOYEE' \
         WHERE run_id = $1 AND employee_id = $2 AND $3::uuid IS NOT NULL";
    const CLOSED_AS_PAID: &str = "UPDATE payroll_salary_places SET closed_at = now(), closed_as = 'PAID' \
         WHERE run_id = $1 AND employee_id = $2 AND $3::uuid IS NOT NULL";
    const CLOSED_AS_UNDONE: &str = "UPDATE payroll_salary_places SET closed_at = now(), closed_as = 'UNDONE' \
         WHERE run_id = $1 AND employee_id = $2 AND $3::uuid IS NOT NULL";
    const TIED: &str =
        "UPDATE payroll_salary_places SET home_run_id = $3 WHERE run_id = $1 AND employee_id = $2";
    const TAKEN_BACK: &str = "UPDATE payroll_salary_places SET closed_at = now(), closed_as = 'CARRY_UNDONE' \
         WHERE run_id = $1 AND employee_id = $2 AND $3::uuid IS NOT NULL";
    let refuses = async |statement: &'static str, person: usize| {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let result = sqlx::query(statement)
            .bind(october)
            .bind(w.people[person])
            .bind(november)
            .execute(&mut *tx)
            .await;
        tx.rollback().await.unwrap();
        result
            .err()
            .and_then(|e| e.as_database_error()?.code().map(|c| c.into_owned()))
    };
    for (what, statement, person, expected) in [
        ("carried and paid", PAID_TOO, E1, Some("23505")),
        ("paid with an open run", PAID_EARLY, E2, Some("23514")),
        ("with its own month", WITH_ITSELF, E2, Some("23514")),
        ("carried, then received", BECOMES_PAID, E1, Some("23514")),
        ("paid before the lock", CLOSED_AS_PAID, E1, Some("23514")),
        ("not a payment", CLOSED_AS_UNDONE, E1, Some("23514")),
        ("tied to a calculated run", TIED, E1, None),
        ("taken back", TAKEN_BACK, E1, None),
    ] {
        assert_eq!(
            refuses(statement, person).await.as_deref(),
            expected,
            "{what}"
        );
    }
    send(&w, november).await;
    let late = refuses(TAKEN_BACK, E1).await;
    assert_eq!(late.as_deref(), Some("23514"), "its run was sent");
    // Another company does not even learn that the run exists, and who may only read changes nothing.
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let stranger = member_with_role(migrator, app, other, DefaultRole::HrAdmin).await;
    let officer = member_with_role(migrator, app, w.tenant, DefaultRole::HrOfficer).await;
    let row = [&start.items[E2]];
    let result = put(&w, &stranger, october, &row).await.map(drop);
    assert_eq!(result.unwrap_err().code, ErrorCode::NotFound);
    let result = carry::of_run(&w.module, &caller(&stranger), november).await;
    assert_eq!(result.unwrap_err().code, ErrorCode::NotFound);
    let result = put(&w, &officer, october, &row).await;
    assert_eq!(result.unwrap_err().code, ErrorCode::Forbidden);
    let shown = carry::of_run(&w.module, &caller(&officer), november).await;
    assert!(shown.unwrap().items.iter().all(|item| !item.can_undo));
    w.db.drop_database().await;
}

/// T-0231 (open point of #543): who is still due over the months names a carried salary as a row of its own, with the
/// month of the salary it goes with, and never counts it in `due`.
#[tokio::test]
async fn who_is_still_due_names_a_carried_salary_apart() {
    use payroll::open_payments::{self, OpenSalaryFilter, OpenSalaryPage, OpenSalaryStatus};
    let w = world().await;
    let october = locked(&w, "2026-10").await;
    let list = async |status: Option<OpenSalaryStatus>| {
        let filter = OpenSalaryFilter {
            status,
            ..OpenSalaryFilter::default()
        };
        let whole = PageRequest::new(None, None).unwrap();
        open_payments::list(&w.module, &caller(&w.hr), &filter, &whole)
            .await
            .unwrap()
    };
    // (status, the month it goes with) of E1.
    let his = |page: &OpenSalaryPage| {
        let row = page
            .items
            .iter()
            .find(|row| row.employee.employee_code == "E1");
        row.map(|row| (row.status, row.with_month.clone()))
    };
    let start = list(None).await;
    assert_eq!((start.due.salaries, start.carried.salaries), (2, 0));
    assert_eq!(his(&start), Some((OpenSalaryStatus::Due, None)));

    // No run follows October yet: it goes with the next salary, whose month is not known.
    let rows = page(&w, october).await;
    let net = rows.items[E1].amount.halalas();
    put(&w, &w.hr, october, &[&rows.items[E1]]).await.unwrap();
    let now = list(None).await;
    assert_eq!(his(&now), Some((OpenSalaryStatus::Carried, None)));
    assert_eq!(
        (now.due.salaries, now.carried.salaries, now.people),
        (1, 1, 2)
    );
    assert_eq!(now.carried.amount.halalas(), net);
    assert_eq!(now.due.amount.halalas(), start.due.amount.halalas() - net);

    // November is made, then sent: it goes with that salary all the way.
    let november = draft(&w, "2026-11").await;
    let november_month = Some(Some("2026-11".to_owned()));
    let with = |page: &OpenSalaryPage| his(page).map(|(_, month)| month);
    assert_eq!(with(&list(None).await), november_month);
    calculate(&w, november).await;
    send(&w, november).await;
    let sent = list(None).await;
    assert_eq!(with(&sent), november_month);
    assert_eq!((sent.due.salaries, sent.carried.salaries), (1, 1));

    // Its own status filter.
    let carried = list(Some(OpenSalaryStatus::Carried)).await;
    assert_eq!(carried.items.len(), 1);
    assert_eq!(carried.due.salaries, 0);
    let due = list(Some(OpenSalaryStatus::Due)).await;
    assert_eq!(his(&due), None);
    w.db.drop_database().await;
}

/// q852-1 (T-0250): with two pay groups in the legal entity, a carried salary goes with the run of the employee's OWN
/// group. E1 stays in the default group and E2 moves to the branch group from January; both December salaries are
/// carried. The branch group's January shows, ties and pays only E2's; E1's is neither shown there nor sent back when
/// the branch run is sent: it waits for the default group's January and is paid with it.
#[tokio::test]
async fn a_carried_salary_goes_with_the_run_of_the_employees_own_pay_group() {
    use payroll::open_payments::{self, OpenSalaryFilter};
    use payroll::pay_groups::{self, PayGroupInput, PayGroupMemberInput, PayGroupRunInput};
    let w = world().await;
    let hr = caller(&w.hr);
    let december = locked(&w, "2026-12").await;
    let branch = pay_groups::create(
        &w.module,
        &hr,
        &meta(),
        &PayGroupInput {
            legal_entity_id: w.entity,
            name_ar: "مجموعة الفرع".into(),
            name_en: None,
        },
    )
    .await
    .unwrap()
    .id;
    let moved = PayGroupMemberInput {
        employee_id: w.people[E2],
        from_month: "2027-01".into(),
        expected_pay_group_id: None,
    };
    pay_groups::place(&w.module, &hr, &meta(), branch, &moved)
        .await
        .unwrap();
    let start = page(&w, december).await;
    let (net_1, net_2) = (start.items[E1].amount, start.items[E2].amount);
    put(&w, &w.hr, december, &[&start.items[E1], &start.items[E2]])
        .await
        .unwrap();

    // The branch group's January: E2's December goes with it, E1's does not.
    let branch_january = pay_groups::create_run(
        &w.module,
        &hr,
        &meta(),
        branch,
        &PayGroupRunInput {
            month: "2027-01".into(),
            is_trial: false,
        },
    )
    .await
    .unwrap()
    .id;
    assert_eq!(calculate(&w, branch_january).await.employee_count, 1);
    let shown = async |run: Uuid| {
        let found = carry::of_run(&w.module, &hr, run).await.unwrap();
        let who: Vec<(Uuid, Option<bool>)> = found
            .items
            .iter()
            .map(|item| (item.employee.employee_id, item.in_run))
            .collect();
        (found.people, found.amount, who)
    };
    assert_eq!(
        shown(branch_january).await,
        (1, net_2, vec![(w.people[E2], Some(true))])
    );
    // (the run it goes with, tied to it)
    let goes = async |index: usize| {
        let row = page(&w, december).await.items.remove(index);
        row.carried.map(|carried| (carried.run_id, carried.fixed))
    };
    assert_eq!(goes(E1).await, Some((None, false)), "no run of his group");
    assert_eq!(goes(E2).await, Some((Some(branch_january), false)));
    let with_month = async || {
        let everything = PageRequest::new(None, None).unwrap();
        let filter = OpenSalaryFilter::default();
        let listed = open_payments::list(&w.module, &hr, &filter, &everything)
            .await
            .unwrap();
        let month = |index: usize| {
            let row = listed
                .items
                .iter()
                .find(|item| item.employee.employee_id == w.people[index]);
            row.and_then(|item| item.with_month.clone())
        };
        (month(E1), month(E2))
    };
    assert_eq!(with_month().await, (None, Some("2027-01".to_owned())));

    // Sending the branch run ties E2's and leaves E1's where it is: nothing is sent back, nobody is told.
    send(&w, branch_january).await;
    assert_eq!(goes(E2).await, Some((Some(branch_january), true)));
    assert_eq!(goes(E1).await, Some((None, false)));
    assert_eq!(open_places(&w, december, w.people[E1]).await, 1);
    assert_eq!(told(&w, "SALARY_CARRY_FAILED").await, 0);

    // The default group's January picks E1's up, and only his.
    let january = draft(&w, "2027-01").await;
    calculate(&w, january).await;
    assert_eq!(
        shown(january).await,
        (1, net_1, vec![(w.people[E1], Some(true))])
    );
    assert_eq!(goes(E1).await, Some((Some(january), false)));
    assert_eq!(
        with_month().await,
        (Some("2027-01".to_owned()), Some("2027-01".to_owned()))
    );
    send(&w, january).await;
    approve_and_lock(&w, january).await;
    approve_and_lock(&w, branch_january).await;
    for (run, net) in [(january, net_1), (branch_january, net_2)] {
        let paid_there = page(&w, run).await;
        assert_sums(&paid_there);
        assert_eq!(paid_there.earlier.len(), 1);
        assert_eq!(sum(paid_there.summary.earlier.due), (1, net.halalas()));
    }
    assert_eq!(told(&w, "SALARY_CARRY_FAILED").await, 0);
    w.db.drop_database().await;
}
