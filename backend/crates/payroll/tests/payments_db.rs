//! T-0150 slice 1 against a real PostgreSQL: who was paid from a locked run. The sums are those of the rows
//! after every step, one amount is never recorded twice (two people at once, the same save twice), a wrong
//! record is undone and stays in the history, nobody records his own salary, the bank file leaves out who is
//! paid, and neither the run nor its payslips change. Slice 2: the employee says whether the money arrived, HR
//! records the signed sheet, and the task engine is told when the month is complete. Synthetic data only.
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
use payroll::open_payments::{
    self, OpenSalary, OpenSalaryFilter, OpenSalaryPage, OpenSalaryStatus,
};
use payroll::payments::{
    self, PayslipPayment, RunPaymentItem, RunPaymentState, RunPayments, SalaryPaymentAction,
    SalaryPaymentEventKind, SalaryPaymentInput, SalaryPaymentStatus, SalaryPaymentTarget,
    SalaryPaymentUndoInput,
};
use payroll::payslips::Payslip;
use payroll::receipts::{self, SalaryAnswer, SalaryAnswerInput, SalaryReceiptInput};
use payroll::runs::{EntryKind, PayrollRunInput, RunEntryInput, RunStatus};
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
    /// Linked to the employee HR1.
    hr: Principal,
    second_hr: Principal,
    officer: Principal,
    /// Linked to the employee E1.
    employee: Principal,
    entity: Uuid,
    /// In the order of [`CODES`].
    people: Vec<Uuid>,
}

/// E1, E2 and HR1 have a wage; ZERO has no contract, so his net is 0; BELOW is deducted more than he earns.
const CODES: [&str; 5] = ["BELOW", "E1", "E2", "HR1", "ZERO"];
const BELOW: usize = 0;
const E1: usize = 1;
const E2: usize = 2;
const HR1: usize = 3;
const ZERO: usize = 4;

fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

fn meta() -> RequestMeta {
    RequestMeta::default()
}

/// 11 January 2027: October to December 2026 are over, and nobody has a punch.
async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let role = async |role| member_with_role(db.migrator(), db.app_user(), tenant, role).await;
    // The approver of the runs.
    role(DefaultRole::Owner).await;
    let hr = role(DefaultRole::HrAdmin).await;
    let second_hr = role(DefaultRole::HrAdmin).await;
    let officer = role(DefaultRole::HrOfficer).await;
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
    // The months are paid from live attendance: the confirmed sheet has its own tests (T-0149).
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) \
         VALUES ($1, 'payroll.attendance_source', 'string', '\"LIVE\"')",
    )
    .bind(t)
    .execute(&mut *tx)
    .await
    .unwrap();
    let mut people = Vec::new();
    for (code, wage) in CODES
        .into_iter()
        .zip([100_000i64, 600_000, 500_000, 700_000, 0])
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
        if wage > 0 {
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
        }
        people.push(id);
    }
    for (index, user) in [(HR1, &hr), (E1, &employee)] {
        people::directory::seed_user_link(&mut tx, people[index], user.membership_id)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    let module = Payroll::new(
        db.app_user().clone(),
        Arc::new(FakeClock::new(
            Utc.with_ymd_and_hms(2027, 1, 11, 9, 0, 0).unwrap(),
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
        officer,
        employee,
        entity,
        people,
    }
}

/// Calculated, with more taken from BELOW than he earns.
async fn calculated(w: &World, month: &str) -> Uuid {
    let hr = caller(&w.hr);
    let input = PayrollRunInput {
        legal_entity_id: w.entity,
        month: month.into(),
    };
    let run = create_run(&w.module, &hr, &meta(), &input)
        .await
        .unwrap()
        .id;
    let entry = RunEntryInput {
        employee_id: w.people[BELOW],
        kind: EntryKind::Deduction,
        code: None,
        name_ar: None,
        name_en: None,
        amount: Some(Money::from_halalas(150_000)),
        overtime_minutes: None,
        days: None,
        note: Some(REASON.into()),
        idempotency_key: None,
        consent_on: None,
        reason: None,
        payment_way: None,
    };
    payroll::runs::add_entry(&w.module, &hr, &meta(), run, &entry)
        .await
        .unwrap();
    payroll::runs::calculate_run(&w.module, &hr, &meta(), run)
        .await
        .unwrap();
    run
}

async fn locked(w: &World, month: &str) -> Uuid {
    let run = calculated(w, month).await;
    let hr = caller(&w.hr);
    // Sent by the release before T-0229: since then nobody can be deducted more than he earns, but such months
    // are still approved, locked and paid.
    let mut tx = w.db.migrator().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(w.tenant.tenant_id.as_uuid().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    for statement in [
        "UPDATE payroll_payslips SET facts = facts - 'deduction_limit' WHERE run_id = $1",
        "UPDATE payroll_runs SET status = 'REVIEWED', reviewed_at = now() WHERE id = $1",
    ] {
        sqlx::query(statement)
            .bind(run)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    // Approved as the decision job does it.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE payroll_runs SET status = 'APPROVED', approved_at = now() WHERE id = $1")
        .bind(run)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let locked = payroll::runs::lock(&w.module, &hr, &meta(), run)
        .await
        .unwrap();
    assert_eq!(locked.status, RunStatus::Locked);
    run
}

async fn page(w: &World, who: &Principal, run: Uuid) -> RunPayments {
    payments::list(&w.module, &caller(who), run).await.unwrap()
}

/// The company recorded the exemption from paying wages through a bank (T-0229).
async fn exempt(w: &World) {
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
}

/// T-0229: a salary goes through the bank. Cash needs the recorded exemption, a cheque is not offered.
#[tokio::test]
async fn cash_needs_an_exemption_and_a_cheque_is_not_offered() {
    let w = world().await;
    let run = locked(&w, "2026-10").await;
    let start = page(&w, &w.hr, run).await;
    assert_eq!(start.methods, [PayoutMethod::BankTransfer]);
    let cash = SalaryPaymentInput {
        method: PayoutMethod::Cash,
        reference: None,
        method_reason: Some(REASON.into()),
        ..transfer(targets(&start, &[E1]))
    };
    let cheque = SalaryPaymentInput {
        method: PayoutMethod::Cheque,
        method_reason: Some(REASON.into()),
        ..transfer(targets(&start, &[E1]))
    };
    let code = |error: AppError| {
        assert_eq!(error.code, ErrorCode::ValidationFailed);
        assert_eq!(error.details[0].field, "method");
        error.details[0].code.clone()
    };
    let refused = record(&w, &w.hr, run, &cash).await.unwrap_err();
    assert_eq!(code(refused), "CASH_NOT_EXEMPT");
    let refused = record(&w, &w.hr, run, &cheque).await.unwrap_err();
    assert_eq!(code(refused), "NOT_OFFERED");
    assert_eq!(page(&w, &w.hr, run).await, start, "nothing was stored");

    exempt(&w).await;
    let paid = record(&w, &w.hr, run, &cash).await.unwrap();
    assert_eq!(
        paid.methods,
        [PayoutMethod::BankTransfer, PayoutMethod::Cash]
    );
    let refused = record(&w, &w.hr, run, &cheque).await.unwrap_err();
    assert_eq!(code(refused), "NOT_OFFERED");
    w.db.drop_database().await;
}

fn day(year: i32, month: u32, day: u32) -> CivilDate {
    CivilDate::from_ymd(year, month, day).unwrap()
}

/// The chosen rows of `page`, as the screen sends them back.
fn targets(page: &RunPayments, chosen: &[usize]) -> Vec<SalaryPaymentTarget> {
    chosen
        .iter()
        .map(|index| SalaryPaymentTarget {
            payslip_id: page.items[*index].payslip_id,
            expected_version: page.items[*index].version,
        })
        .collect()
}

fn transfer(payslips: Vec<SalaryPaymentTarget>) -> SalaryPaymentInput {
    SalaryPaymentInput {
        payslips,
        paid_on: day(2026, 11, 1),
        method: PayoutMethod::BankTransfer,
        reference: Some("TRX-001".into()),
        method_reason: None,
        note: Some("Synthetic note".into()),
        idempotency_key: Uuid::now_v7(),
    }
}

async fn record(
    w: &World,
    who: &Principal,
    run: Uuid,
    input: &SalaryPaymentInput,
) -> Result<RunPayments, AppError> {
    payments::record(&w.module, &caller(who), &meta(), run, input).await
}

async fn undo(
    w: &World,
    who: &Principal,
    run: Uuid,
    payslips: Vec<SalaryPaymentTarget>,
) -> Result<RunPayments, AppError> {
    let input = SalaryPaymentUndoInput {
        payslips,
        reason: REASON.into(),
        idempotency_key: Uuid::now_v7(),
    };
    payments::undo(&w.module, &caller(who), &meta(), run, &input).await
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

fn invalid(details: &str) -> (ErrorCode, String) {
    (ErrorCode::ValidationFailed, details.to_owned())
}

/// Everybody's stored payslip.
async fn slips(w: &World, run: Uuid) -> Vec<Payslip> {
    let page = PageRequest::new(None, None).unwrap();
    payroll::payslips::list(&w.module, &caller(&w.hr), run, &page)
        .await
        .unwrap()
        .items
}

/// The SQLSTATE with which the database refuses `statement` ($1 the run, $2 a person) from the app role.
async fn database_refuses(
    w: &World,
    statement: &'static str,
    run: Uuid,
    person: Uuid,
) -> Option<String> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let result = sqlx::query(statement)
        .bind(run)
        .bind(person)
        .execute(&mut *tx)
        .await;
    tx.rollback().await.unwrap();
    result
        .err()
        .and_then(|e| e.as_database_error()?.code().map(|c| c.into_owned()))
}

#[tokio::test]
async fn a_month_is_paid_in_two_parts_and_a_wrong_record_is_undone() {
    let w = world().await;
    let run = locked(&w, "2026-10").await;
    let slips_before = slips(&w, run).await;
    let run_before = payroll::runs::get(&w.module, &caller(&w.hr), run)
        .await
        .unwrap();

    let start = page(&w, &w.hr, run).await;
    let codes: Vec<&str> = start
        .items
        .iter()
        .map(|i| i.employee.employee_code.as_str())
        .collect();
    assert_eq!(codes, CODES);
    let named = |i: &RunPaymentItem| i.employee.full_name_en == "Synthetic Employee";
    assert!(start.items.iter().all(named));
    assert_eq!(start.summary.state, RunPaymentState::NotStarted);
    assert_eq!(start.summary.due.people, 3);
    assert_eq!(start.summary.below_zero.people, 1);
    let net = |index: usize| start.items[index].amount.halalas();
    assert!(net(BELOW) < 0 && net(ZERO) == 0);
    let actions = |item: &RunPaymentItem| (item.status, item.allowed_actions.clone(), item.is_own);
    use SalaryPaymentStatus::{Due, HandedOver, NothingToPay};
    let due = vec![SalaryPaymentAction::Record, SalaryPaymentAction::Carry];
    assert_eq!(
        start.items.iter().map(actions).collect::<Vec<_>>(),
        [
            (NothingToPay, vec![], false),
            (Due, due.clone(), false),
            (Due, due.clone(), false),
            (Due, vec![], true),
            (NothingToPay, vec![], false),
        ]
    );
    assert_eq!(start.items[E1].due_since, run_before.locked_at);
    // Who may only read gets no button.
    let reader = page(&w, &w.officer, run).await;
    assert!(reader.items.iter().all(|i| i.allowed_actions.is_empty()));

    // The first payday.
    let first = transfer(targets(&start, &[E1, E2]));
    let saved = record(&w, &w.hr, run, &first).await.unwrap();
    assert_eq!(saved.items.len(), 2);
    assert_eq!(saved.summary.state, RunPaymentState::Partly);
    assert_eq!(saved.summary.paid.amount.halalas(), net(E1) + net(E2));
    assert_eq!(saved.summary.due.amount.halalas(), net(HR1));
    let paid = saved.items[0].payment.as_ref().unwrap();
    assert_eq!(paid.reference.as_deref(), Some("TRX-001"));
    assert_eq!(paid.recorded_by.as_ref().unwrap().employee_code, "HR1");
    // The same save again: the same answer, nothing new.
    assert_eq!(record(&w, &w.hr, run, &first).await.unwrap(), saved);
    let other = SalaryPaymentInput {
        reference: Some("TRX-002".into()),
        ..first.clone()
    };
    assert_eq!(
        refused(record(&w, &w.hr, run, &other).await),
        conflict("idempotency_key KEY_REUSED")
    );

    // The bank file of the second payday does not pay the first one again.
    let file = payroll::wps::export(
        &w.module,
        &caller(&w.hr),
        &meta(),
        run,
        &WpsFileInput::default(),
    )
    .await
    .unwrap();
    let reasons: Vec<SkipReason> = file.skipped.iter().map(|s| s.reason).collect();
    assert_eq!(
        reasons,
        [
            SkipReason::NetNotPositive,
            SkipReason::AlreadyPaid,
            SkipReason::AlreadyPaid,
            SkipReason::NoIban,
            SkipReason::NetNotPositive,
        ]
    );
    let chosen = |ids: Vec<Uuid>| WpsFileInput {
        employee_ids: Some(ids),
        ..Default::default()
    };
    let one = chosen(vec![w.people[HR1]]);
    let file = payroll::wps::export(&w.module, &caller(&w.hr), &meta(), run, &one)
        .await
        .unwrap();
    assert_eq!(file.skipped.len(), 1);
    let stranger = chosen(vec![w.people[HR1], Uuid::now_v7()]);
    let result = payroll::wps::export(&w.module, &caller(&w.hr), &meta(), run, &stranger).await;
    assert_eq!(refused(result), invalid("employee_ids[1] NOT_IN_RUN"));

    // The employee reads when and how, and nothing else.
    let everything = PageRequest::new(None, None).unwrap();
    let own = async || {
        payroll::payslips::list_own(&w.module, &caller(&w.employee), &everything)
            .await
            .unwrap()
            .items
            .remove(0)
            .payment
            .unwrap()
    };
    let seen = own().await;
    assert_eq!(seen.status, HandedOver);
    assert_eq!(seen.paid_on, Some(day(2026, 11, 1)));
    assert_eq!(seen.method, Some(PayoutMethod::BankTransfer));
    let opened = payroll::payslips::get_own(&w.module, &caller(&w.employee), run)
        .await
        .unwrap();
    assert_eq!(opened.payment, Some(seen));

    // E1 was the wrong person.
    let after = undo(&w, &w.second_hr, run, targets(&saved, &[0]))
        .await
        .unwrap();
    assert_eq!((after.items[0].status, after.items[0].version), (Due, 2));
    assert!(after.items[0].due_since > run_before.locked_at);
    assert_eq!(own().await.status, Due);
    let payslip = after.items[0].payslip_id;
    let history = payments::history(&w.module, &caller(&w.second_hr), payslip)
        .await
        .unwrap();
    let steps: Vec<_> = history
        .events
        .iter()
        .map(|e| (e.kind, e.by_membership_id, e.reason.as_deref()))
        .collect();
    assert_eq!(
        steps,
        [
            (
                SalaryPaymentEventKind::Undone,
                w.second_hr.membership_id,
                Some(REASON)
            ),
            (SalaryPaymentEventKind::Recorded, w.hr.membership_id, None),
        ]
    );
    assert_eq!(history.events[0].payment, history.events[1].payment);
    assert_eq!(history.item, after.items[0]);
    // The late retry of the first save records nothing again.
    let late = record(&w, &w.hr, run, &first).await.unwrap();
    assert_eq!(late.items[0].status, Due);

    // Paid alone, in cash, with the exemption the company recorded; the salary of HR by somebody else.
    exempt(&w).await;
    let cash = SalaryPaymentInput {
        method: PayoutMethod::Cash,
        reference: None,
        method_reason: Some(REASON.into()),
        ..transfer(targets(&after, &[0]))
    };
    record(&w, &w.hr, run, &cash).await.unwrap();
    let rest = transfer(targets(&start, &[HR1]));
    let done = record(&w, &w.second_hr, run, &rest).await.unwrap();
    assert_eq!(done.summary.state, RunPaymentState::Done);
    assert_eq!(done.summary.paid, done.summary.to_pay);

    // Payments never touched the run or its payslips.
    assert_eq!(slips(&w, run).await, slips_before);
    let run_after = payroll::runs::get(&w.module, &caller(&w.hr), run)
        .await
        .unwrap();
    assert_eq!(run_after.payment, Some(done.summary));
    // The bank files above are recorded on the run (T-0244 S2, d776-5); nothing else moved.
    assert!(run_before.wps_exported_at.is_none());
    assert!(run_after.wps_exported_at.is_some());
    let without = |mut run: payroll::runs::PayrollRun| {
        run.payment = None;
        run.wps_exported_at = None;
        run
    };
    assert_eq!(without(run_after), without(run_before));
    let year = payroll::history::pay_history(&w.module, &caller(&w.hr), w.people[E1], None)
        .await
        .unwrap();
    let month = year.months[0].payment.as_ref().unwrap();
    assert_eq!(month.method, Some(PayoutMethod::Cash));

    // Audited: who and how much, no reference, reason or note.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let audited: Vec<(String, String)> = sqlx::query_as(
        "SELECT action, after_data::text FROM audit_events WHERE entity_id = $1 \
         AND action LIKE 'payroll.payment.%' ORDER BY occurred_at",
    )
    .bind(run)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    let actions: Vec<&str> = audited.iter().map(|(action, _)| action.as_str()).collect();
    assert_eq!(
        actions,
        [
            "payroll.payment.record",
            "payroll.payment.undo",
            "payroll.payment.record",
            "payroll.payment.record"
        ]
    );
    for (_, data) in &audited {
        assert!(!data.contains("TRX") && !data.contains("Synthetic"));
    }
    w.db.drop_database().await;
}

/// Spec §7: after every step of a long random order of moves the sums are those of the rows, and the list of
/// runs says the same.
#[tokio::test]
async fn the_sums_hold_after_every_step() {
    let w = world().await;
    let run = locked(&w, "2026-10").await;
    let mut random = 20_261_217_u64;
    let mut pick = |below: u64| {
        // A small linear congruential generator: the same order in every run of the test.
        random = random
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (random >> 33) % below
    };
    for step in 0..40 {
        let now = page(&w, &w.second_hr, run).await;
        let index = usize::try_from(pick(5)).unwrap();
        let (item, chosen) = (&now.items[index], targets(&now, &[index]));
        // Also moves that are not allowed: they change nothing.
        let (action, result) = if pick(2) == 0 {
            let input = transfer(chosen);
            let result = record(&w, &w.second_hr, run, &input).await;
            (SalaryPaymentAction::Record, result)
        } else {
            let result = undo(&w, &w.second_hr, run, chosen).await;
            (SalaryPaymentAction::Undo, result)
        };
        assert_eq!(
            result.is_ok(),
            item.allowed_actions.contains(&action),
            "step {step}: the button and the server agree"
        );

        let after = page(&w, &w.second_hr, run).await;
        let of = |status: SalaryPaymentStatus| -> (i64, i64) {
            let rows = after.items.iter().filter(|i| i.status == status);
            rows.fold((0, 0), |(people, sum), i| {
                (people + 1, sum + i.amount.halalas())
            })
        };
        let sum = after.summary;
        let pair = |s: payments::RunPaymentSum| (s.people, s.amount.halalas());
        assert_eq!(pair(sum.due), of(SalaryPaymentStatus::Due), "step {step}");
        assert_eq!(
            pair(sum.paid),
            of(SalaryPaymentStatus::HandedOver),
            "step {step}"
        );
        assert_eq!(
            sum.to_pay.amount.halalas(),
            sum.due.amount.halalas() + sum.paid.amount.halalas()
        );
        let listed = payroll::runs::list(
            &w.module,
            &caller(&w.officer),
            payroll::runs::RunFilter::default(),
            &PageRequest::new(None, None).unwrap(),
        )
        .await
        .unwrap()
        .items
        .remove(0);
        assert_eq!(listed.payment, Some(sum), "step {step}");
        assert_eq!(
            listed.net_total.halalas(),
            sum.to_pay.amount.halalas() + sum.below_zero.amount.halalas()
        );
    }
    w.db.drop_database().await;
}

#[tokio::test]
async fn two_at_once_record_one_payment() {
    let w = world().await;
    let run = locked(&w, "2026-10").await;
    let start = page(&w, &w.hr, run).await;

    // Two people record E1; one of them has E2 in the same save.
    let (mine, his) = (
        transfer(targets(&start, &[E1])),
        transfer(targets(&start, &[E1, E2])),
    );
    let (a, b) = tokio::join!(
        record(&w, &w.hr, run, &mine),
        record(&w, &w.second_hr, run, &his)
    );
    let now = page(&w, &w.hr, run).await;
    match (a, b) {
        (Ok(_), refusal) => {
            assert_eq!(refused(refusal), conflict("payslips[0] ALREADY_PAID"));
            assert_eq!(now.summary.paid.people, 1, "all of a save or nothing");
        }
        (refusal, Ok(_)) => {
            assert_eq!(refused(refusal), conflict("payslips[0] ALREADY_PAID"));
            assert_eq!(now.summary.paid.people, 2);
        }
        both => panic!("one of them must be stored: {both:?}"),
    }

    // The same press sent twice: both are answered, one payment.
    let run = locked(&w, "2026-11").await;
    let start = page(&w, &w.hr, run).await;
    let mut press = transfer(targets(&start, &[E1, E2]));
    press.paid_on = day(2026, 12, 1);
    let (a, b) = tokio::join!(
        record(&w, &w.hr, run, &press),
        record(&w, &w.hr, run, &press)
    );
    assert_eq!(a.unwrap(), b.unwrap());
    let now = page(&w, &w.hr, run).await;
    assert_eq!(now.summary.paid.people, 2);
    assert_eq!((now.items[E1].version, now.items[E2].version), (1, 1));
    w.db.drop_database().await;
}

#[tokio::test]
async fn what_is_refused_changes_nothing() {
    let w = world().await;
    // A month locked before payments were recorded: the old lock did not mark it.
    let mark = |on: bool| {
        let statement = if on {
            "ALTER TABLE payroll_runs ENABLE TRIGGER payroll_runs_track_payments"
        } else {
            "ALTER TABLE payroll_runs DISABLE TRIGGER payroll_runs_track_payments"
        };
        sqlx::query(statement).execute(w.db.migrator())
    };
    mark(false).await.unwrap();
    let old = locked(&w, "2026-10").await;
    mark(true).await.unwrap();
    let before = page(&w, &w.hr, old).await;
    assert_eq!(before.summary.state, RunPaymentState::NotTracked);
    assert!(before.items.is_empty());
    assert_eq!(before.summary.due.people, 0, "nobody is shown as unpaid");
    let slip = slips(&w, old).await.remove(E1);
    let old_row = SalaryPaymentTarget {
        payslip_id: slip.id,
        expected_version: 0,
    };
    let result = record(&w, &w.hr, old, &transfer(vec![old_row])).await;
    assert_eq!(refused(result), conflict("status NOT_TRACKED"));

    let open = calculated(&w, "2026-12").await;
    let slip = slips(&w, open).await.remove(E1);
    let open_row = SalaryPaymentTarget {
        payslip_id: slip.id,
        expected_version: 0,
    };
    let result = record(&w, &w.hr, open, &transfer(vec![open_row])).await;
    assert_eq!(refused(result), conflict("status RUN_NOT_LOCKED"));
    let result = payments::list(&w.module, &caller(&w.hr), open).await;
    assert_eq!(refused(result), conflict("status RUN_NOT_LOCKED"));

    let run = locked(&w, "2026-11").await;
    let start = page(&w, &w.hr, run).await;
    let on = |input: SalaryPaymentInput| SalaryPaymentInput {
        paid_on: day(2026, 12, 1),
        ..input
    };
    // Nobody records his own salary, alone or among others, and nothing of that save is stored.
    let mixed = on(transfer(targets(&start, &[E1, HR1])));
    let result = record(&w, &w.hr, run, &mixed).await;
    assert_eq!(refused(result), invalid("payslips[1] OWN_SALARY"));
    // Somebody of another run; people with nothing to pay; both dates out of range.
    let mut foreign = targets(&start, &[E1]);
    foreign.push(old_row);
    let result = record(&w, &w.hr, run, &on(transfer(foreign))).await;
    assert_eq!(refused(result), invalid("payslips[1] NOT_IN_RUN"));
    let nothing = on(transfer(targets(&start, &[E1, BELOW, ZERO])));
    let result = record(&w, &w.hr, run, &nothing).await;
    assert_eq!(
        refused(result),
        conflict("payslips[1] NOTHING_TO_PAY, payslips[2] NOTHING_TO_PAY")
    );
    for (paid_on, code) in [
        (day(2027, 1, 12), "paid_on FUTURE_DATE"),
        (day(2026, 10, 31), "paid_on DATE_BEFORE_MONTH"),
    ] {
        let input = SalaryPaymentInput {
            paid_on,
            ..transfer(targets(&start, &[E1]))
        };
        assert_eq!(refused(record(&w, &w.hr, run, &input).await), invalid(code));
    }
    // Who may only read does not record; another company does not even learn that the run exists.
    let input = on(transfer(targets(&start, &[E1])));
    let refusal = record(&w, &w.officer, run, &input).await.unwrap_err();
    assert_eq!(refusal.code, ErrorCode::Forbidden);
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let stranger = member_with_role(migrator, app, other, DefaultRole::HrAdmin).await;
    let not_found = [
        payments::list(&w.module, &caller(&stranger), run)
            .await
            .map(drop),
        record(&w, &stranger, run, &input).await.map(drop),
        undo(&w, &stranger, run, targets(&start, &[E1]))
            .await
            .map(drop),
        payments::history(&w.module, &caller(&stranger), start.items[E1].payslip_id)
            .await
            .map(drop),
    ];
    for result in not_found {
        assert_eq!(result.unwrap_err().code, ErrorCode::NotFound);
    }
    assert_eq!(page(&w, &w.hr, run).await, start, "nothing was stored");

    // An old page: recorded and undone in between, so the row is due again but not the one that was seen.
    let saved = record(&w, &w.hr, run, &input).await.unwrap();
    undo(&w, &w.hr, run, targets(&saved, &[0])).await.unwrap();
    let again = on(transfer(targets(&start, &[E1])));
    let result = record(&w, &w.hr, run, &again).await;
    assert_eq!(refused(result), conflict("payslips[0] STALE"));
    let result = undo(&w, &w.hr, run, targets(&saved, &[0])).await;
    assert_eq!(refused(result), conflict("payslips[0] STALE"));
    w.db.drop_database().await;
}

/// The second layer: whatever the code path, the database keeps one whole amount in one place.
#[tokio::test]
async fn the_database_keeps_one_whole_amount_per_payslip() {
    let w = world().await;
    let run = locked(&w, "2026-10").await;
    let open = calculated(&w, "2026-11").await;
    let start = page(&w, &w.hr, run).await;
    record(&w, &w.hr, run, &transfer(targets(&start, &[E1])))
        .await
        .unwrap();
    const WHOLE: &str = "INSERT INTO payroll_salary_places (tenant_id, run_id, employee_id, amount, state, paid_on, \
         method, method_reason) SELECT tenant_id, run_id, employee_id, net_amount, 'HANDED_OVER', \
         DATE '2026-12-01', 'CASH', 'Synthetic reason' FROM payroll_payslips WHERE run_id = $1 AND employee_id = $2";
    // Both rows in one statement: no transfer has the salary, so only the unique index stands in the way.
    const TWICE: &str = "INSERT INTO payroll_salary_places (tenant_id, run_id, employee_id, amount, state, paid_on, \
         method, method_reason) SELECT tenant_id, run_id, employee_id, net_amount, 'HANDED_OVER', \
         DATE '2026-12-01', 'CASH', 'Synthetic reason' FROM payroll_payslips, generate_series(1, 2) \
         WHERE run_id = $1 AND employee_id = $2";
    const PART: &str = "INSERT INTO payroll_salary_places (tenant_id, run_id, employee_id, amount, state, paid_on, \
         method, method_reason) SELECT tenant_id, run_id, employee_id, net_amount - 1, 'HANDED_OVER', \
         DATE '2026-12-01', 'CASH', 'Synthetic reason' FROM payroll_payslips WHERE run_id = $1 AND employee_id = $2";
    const REOPEN: &str = "UPDATE payroll_salary_places SET closed_at = NULL, closed_as = NULL \
         WHERE run_id = $1 AND employee_id = $2";
    const CHANGE: &str = "UPDATE payroll_salary_places SET paid_on = DATE '2026-12-02' \
         WHERE run_id = $1 AND employee_id = $2";
    const FORGET: &str = "DELETE FROM payroll_salary_places WHERE run_id = $1 AND employee_id = $2";
    const TRACK: &str = "UPDATE payroll_runs SET payments_tracked = true \
         WHERE id = $1 AND $2::uuid IS NOT NULL";
    let (e1, e2) = (w.people[E1], w.people[E2]);
    for (what, statement, run, person, expected) in [
        ("paid beside its transfer", WHOLE, run, e1, Some("23514")),
        ("paid twice", TWICE, run, e2, Some("23505")),
        ("paid once", WHOLE, run, e2, None),
        ("a part", PART, run, e2, Some("23514")),
        ("not locked", WHOLE, open, e2, Some("23514")),
        ("another date", CHANGE, run, e1, Some("42501")),
        ("deleted", FORGET, run, e1, Some("42501")),
        ("marked by hand", TRACK, open, e1, Some("42501")),
    ] {
        let state = database_refuses(&w, statement, run, person).await;
        assert_eq!(state.as_deref(), expected, "{what}");
    }
    let saved = page(&w, &w.hr, run).await;
    undo(&w, &w.hr, run, targets(&saved, &[E1])).await.unwrap();
    let state = database_refuses(&w, REOPEN, run, e1).await;
    assert_eq!(state.as_deref(), Some("23514"), "a closed place is final");
    w.db.drop_database().await;
}

// --- slice 2: did it arrive ---------------------------------------------------------------------

async fn answer(
    w: &World,
    run: Uuid,
    answer: SalaryAnswer,
    expected_version: i32,
) -> Result<PayslipPayment, AppError> {
    let input = SalaryAnswerInput {
        answer,
        note: (answer == SalaryAnswer::NotReceived).then(|| "Synthetic note".to_owned()),
        expected_version,
    };
    receipts::answer_own(&w.module, &caller(&w.employee), &meta(), run, &input).await
}

async fn sheet(
    w: &World,
    run: Uuid,
    payslips: Vec<SalaryPaymentTarget>,
    received_on: CivilDate,
) -> Result<RunPayments, AppError> {
    let input = SalaryReceiptInput {
        payslips,
        received_on,
        idempotency_key: Uuid::now_v7(),
    };
    receipts::record_sheet(&w.module, &caller(&w.hr), &meta(), run, &input).await
}

async fn undo_sheet(
    w: &World,
    run: Uuid,
    payslips: Vec<SalaryPaymentTarget>,
) -> Result<RunPayments, AppError> {
    let input = SalaryPaymentUndoInput {
        payslips,
        reason: REASON.into(),
        idempotency_key: Uuid::now_v7(),
    };
    receipts::undo_sheet(&w.module, &caller(&w.hr), &meta(), run, &input).await
}

/// Moves every denial to 20 December: the clock of the database is not the clock of the test.
async fn denied_on_20_december(w: &World) {
    let mut tx = w.db.migrator().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(w.tenant.tenant_id.as_uuid().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE payroll_payment_events SET at = TIMESTAMPTZ '2026-12-20 09:00Z' WHERE kind = 'NOT_RECEIVED'",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// Who was told `kind`, oldest first.
async fn told(w: &World, kind: &str) -> Vec<Uuid> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows = sqlx::query_scalar(
        "SELECT recipient_membership_id FROM notifications WHERE kind = $1 ORDER BY created_at",
    )
    .bind(kind)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    rows
}

/// What the task engine was told about the run: the state, and the one employee it names.
async fn announced(w: &World) -> Vec<(String, Option<String>)> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows = sqlx::query_as(
        "SELECT payload->>'state', payload->>'employee_id' FROM outbox_events \
         WHERE event_type = 'record.state_changed' ORDER BY occurred_at",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    rows
}

#[tokio::test]
async fn the_employee_answers_and_hr_records_the_signed_sheet() {
    use SalaryAnswer::{NotReceived, Received};
    let w = world().await;
    let run = locked(&w, "2026-10").await;
    let start = page(&w, &w.hr, run).await;
    // Nothing is recorded: there is nothing to answer.
    let early = answer(&w, run, Received, 0).await;
    assert_eq!(refused(early), conflict("expected_version STALE"));

    record(&w, &w.hr, run, &transfer(targets(&start, &[E1, E2])))
        .await
        .unwrap();
    let all = record(&w, &w.second_hr, run, &transfer(targets(&start, &[HR1])))
        .await
        .unwrap();
    // Silence keeps no month open, and it is never "received".
    assert_eq!(all.summary.state, RunPaymentState::Done);
    assert_eq!(all.summary.awaiting_receipt, 3);
    assert_eq!(
        told(&w, "SALARY_PAID").await,
        [w.employee.membership_id, w.hr.membership_id]
    );
    let now = page(&w, &w.hr, run).await;
    assert!(now.items[E1].has_login && !now.items[E2].has_login);

    // He did not get it: everybody who can record payments learns it at once.
    let denied = answer(&w, run, NotReceived, 1).await.unwrap();
    assert_eq!(denied.status, SalaryPaymentStatus::NotReceived);
    assert!(denied.can_answer && denied.receipt_via.is_none());
    assert_eq!(
        answer(&w, run, NotReceived, 1).await.unwrap(),
        denied,
        "the same answer again"
    );
    assert_eq!(told(&w, "SALARY_NOT_RECEIVED").await.len(), 3);
    let now = page(&w, &w.hr, run).await;
    assert_eq!(now.summary.state, RunPaymentState::Partly);
    assert_eq!(now.summary.not_received.people, 1);
    let receipt = now.items[E1].receipt.as_ref().unwrap();
    assert_eq!(receipt.note.as_deref(), Some("Synthetic note"));
    assert_eq!(receipt.by.as_ref().unwrap().employee_code, "E1");
    denied_on_20_december(&w).await;

    // An older sheet does not overrule him; a later one does.
    let his = targets(&now, &[E1]);
    for (signed, code) in [
        (day(2026, 10, 31), "SHEET_BEFORE_PAYMENT"),
        (day(2026, 12, 19), "SHEET_BEFORE_DENIAL"),
    ] {
        let result = sheet(&w, run, his.clone(), signed).await;
        assert_eq!(refused(result), invalid(&format!("payslips[0] {code}")));
    }
    let result = sheet(&w, run, his.clone(), day(2027, 1, 12)).await;
    assert_eq!(refused(result), invalid("received_on FUTURE_DATE"));
    let result = sheet(&w, run, targets(&now, &[HR1]), day(2026, 12, 20)).await;
    assert_eq!(refused(result), invalid("payslips[0] OWN_SALARY"));
    let both = sheet(&w, run, targets(&now, &[E1, E2]), day(2026, 12, 20))
        .await
        .unwrap();
    assert_eq!(both.summary.state, RunPaymentState::Done);
    assert_eq!(both.summary.awaiting_receipt, 1);
    assert_eq!(
        both.items[0].allowed_actions,
        [SalaryPaymentAction::UndoReceipt]
    );

    // The sheet goes first, then the payment. Both are again what they were before the sheet.
    let result = undo(&w, &w.hr, run, targets(&both, &[0])).await;
    assert_eq!(refused(result), conflict("payslips[0] RECEIPT_RECORDED"));
    let back = undo_sheet(&w, run, targets(&both, &[0, 1])).await.unwrap();
    let statuses: Vec<_> = back.items.iter().map(|i| i.status).collect();
    assert_eq!(
        statuses,
        [
            SalaryPaymentStatus::NotReceived,
            SalaryPaymentStatus::HandedOver
        ]
    );

    // It arrived after all. His word is final, for HR and for himself.
    let version = back.items[0].version;
    let arrived = answer(&w, run, Received, version).await.unwrap();
    assert!(!arrived.can_answer);
    let now = page(&w, &w.hr, run).await;
    assert!(now.items[E1].allowed_actions.is_empty());
    let by_him = conflict("payslips[0] RECEIVED_BY_EMPLOYEE");
    let his = targets(&now, &[E1]);
    assert_eq!(refused(undo(&w, &w.hr, run, his.clone()).await), by_him);
    assert_eq!(refused(undo_sheet(&w, run, his).await), by_him);
    let taken_back = answer(&w, run, NotReceived, version + 1).await;
    assert_eq!(refused(taken_back), conflict("expected_version STALE"));

    use SalaryPaymentEventKind as Kind;
    let history = payments::history(&w.module, &caller(&w.hr), start.items[E1].payslip_id)
        .await
        .unwrap();
    let kinds: Vec<Kind> = history.events.iter().map(|e| e.kind).collect();
    assert_eq!(
        kinds,
        [
            Kind::Received,
            Kind::ReceiptUndone,
            Kind::Received,
            Kind::NotReceived,
            Kind::Recorded
        ]
    );
    assert_eq!(history.events[0].received_on, None);
    assert_eq!(history.events[2].received_on, Some(day(2026, 12, 20)));

    // Complete, open again because of him alone, complete, open, complete.
    let him = Some(w.people[E1].to_string());
    let states = announced(&w).await;
    let names: Vec<&str> = states.iter().map(|(state, _)| state.as_str()).collect();
    assert_eq!(
        names,
        ["LOCKED", "PAID", "LOCKED", "PAID", "LOCKED", "PAID"]
    );
    let people: Vec<&Option<String>> = [0, 2, 4].map(|at: usize| &states[at].1).to_vec();
    assert_eq!(people, [&None, &him, &him]);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_withdrawn_record_is_told_and_his_old_page_answers_nothing() {
    let w = world().await;
    let run = locked(&w, "2026-10").await;
    let start = page(&w, &w.hr, run).await;
    let paid = record(&w, &w.hr, run, &transfer(targets(&start, &[E1, E2])))
        .await
        .unwrap();
    undo(&w, &w.hr, run, targets(&paid, &[0, 1])).await.unwrap();
    assert_eq!(
        told(&w, "SALARY_RECORD_UNDONE").await,
        [w.employee.membership_id]
    );
    let late = answer(&w, run, SalaryAnswer::Received, 1).await;
    assert_eq!(refused(late), conflict("expected_version STALE"));
    // Paid again: he is asked again.
    let now = page(&w, &w.hr, run).await;
    record(&w, &w.hr, run, &transfer(targets(&now, &[E1])))
        .await
        .unwrap();
    assert_eq!(told(&w, "SALARY_PAID").await.len(), 2);
    // Somebody without a payslip in the run has nothing to answer.
    let input = SalaryAnswerInput {
        answer: SalaryAnswer::Received,
        note: None,
        expected_version: 1,
    };
    let stranger = caller(&w.second_hr);
    let error = receipts::answer_own(&w.module, &stranger, &meta(), run, &input)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);

    // The second layer: the database knows the moves too, and one payment is recorded once.
    answer(&w, run, SalaryAnswer::Received, 3).await.unwrap();
    const TAKE_BACK: &str = "UPDATE payroll_salary_places SET state = 'HANDED_OVER', receipt_via = NULL \
         WHERE run_id = $1 AND employee_id = $2 AND closed_at IS NULL";
    const CLOSE: &str = "UPDATE payroll_salary_places SET closed_at = now(), closed_as = 'UNDONE' \
         WHERE run_id = $1 AND employee_id = $2 AND closed_at IS NULL";
    const TWICE: &str = "INSERT INTO payroll_payment_events (tenant_id, place_id, run_id, employee_id, seq, kind, \
         by_membership_id) SELECT tenant_id, place_id, run_id, employee_id, 99, 'RECORDED', by_membership_id \
         FROM payroll_payment_events WHERE run_id = $1 AND employee_id = $2 AND kind = 'RECORDED' LIMIT 1";
    for (what, statement, expected) in [
        ("his word", TAKE_BACK, "23514"),
        ("a received salary", CLOSE, "23514"),
        ("recorded twice", TWICE, "23505"),
    ] {
        let state = database_refuses(&w, statement, run, w.people[E1]).await;
        assert_eq!(state.as_deref(), Some(expected), "{what}");
    }

    // The one reminder: only payments that nobody answered, on their day.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let (from, to) = (day(2026, 1, 1).as_naive(), day(2100, 1, 1).as_naive());
    let waiting = receipts::unanswered(&mut tx, from, to).await.unwrap();
    assert!(waiting.is_empty(), "answered, or undone");
    tx.rollback().await.unwrap();
    let now = page(&w, &w.hr, run).await;
    record(&w, &w.hr, run, &transfer(targets(&now, &[E2])))
        .await
        .unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let waiting = receipts::unanswered(&mut tx, from, to).await.unwrap();
    assert_eq!(waiting.len(), 1);
    assert_eq!(
        (waiting[0].employee_id, waiting[0].month.as_str()),
        (w.people[E2], "2026-10")
    );
    tx.rollback().await.unwrap();
    w.db.drop_database().await;
}

/// A wrong sheet never silences the employee, and HR has no way around what he said: not by taking the sheet back,
/// not by undoing the payment and recording it again.
#[tokio::test]
async fn a_signed_sheet_does_not_silence_the_employee() {
    use SalaryAnswer::{NotReceived, Received};
    let w = world().await;
    let run = locked(&w, "2026-10").await;
    let start = page(&w, &w.hr, run).await;
    let e1 = [E1];
    record(&w, &w.hr, run, &transfer(targets(&start, &e1)))
        .await
        .unwrap();
    let now = page(&w, &w.hr, run).await;
    let signed = sheet(&w, run, targets(&now, &e1), day(2026, 11, 2))
        .await
        .unwrap();
    assert_eq!(signed.items[0].status, SalaryPaymentStatus::Received);
    let him = [w.employee.membership_id];
    assert_eq!(told(&w, "SALARY_SHEET_RECORDED").await, him);

    // To confirm it changes nothing; to deny it does, and the sheet stays in the history.
    let seen = answer(&w, run, Received, 2).await.unwrap();
    assert!(seen.can_answer && seen.version == 2);
    let denied = answer(&w, run, NotReceived, 2).await.unwrap();
    assert_eq!(denied.status, SalaryPaymentStatus::NotReceived);
    assert_eq!(told(&w, "SALARY_NOT_RECEIVED").await.len(), 3);
    let now = page(&w, &w.hr, run).await;
    assert_eq!(now.summary.not_received.people, 1);
    assert_eq!(now.summary.paid.people, 0);
    let payslip = now.items[E1].payslip_id;
    let history = payments::history(&w.module, &caller(&w.hr), payslip)
        .await
        .unwrap();
    assert_eq!(history.events[1].received_on, Some(day(2026, 11, 2)));
    denied_on_20_december(&w).await;

    // The same sheet again, also after the payment was undone and recorded with the old date (B1).
    let too_old = invalid("payslips[0] SHEET_BEFORE_DENIAL");
    let again = sheet(&w, run, targets(&now, &e1), day(2026, 11, 2)).await;
    assert_eq!(refused(again), too_old);
    undo(&w, &w.hr, run, targets(&now, &e1)).await.unwrap();
    let due = page(&w, &w.hr, run).await;
    record(&w, &w.hr, run, &transfer(targets(&due, &e1)))
        .await
        .unwrap();
    let now = page(&w, &w.hr, run).await;
    let again = sheet(&w, run, targets(&now, &e1), day(2026, 12, 19)).await;
    assert_eq!(refused(again), too_old);

    // Of the new payment he said nothing yet: a newer sheet that is taken back leaves it paid.
    let newer = sheet(&w, run, targets(&now, &e1), day(2026, 12, 20))
        .await
        .unwrap();
    let back = undo_sheet(&w, run, targets(&newer, &[0])).await.unwrap();
    assert_eq!(back.items[0].status, SalaryPaymentStatus::HandedOver);
    // Once he did, the database itself refuses to make it "paid" again.
    answer(&w, run, NotReceived, back.items[0].version)
        .await
        .unwrap();
    denied_on_20_december(&w).await;
    let now = page(&w, &w.hr, run).await;
    sheet(&w, run, targets(&now, &e1), day(2026, 12, 20))
        .await
        .unwrap();
    const PAID_AGAIN: &str = "UPDATE payroll_salary_places SET state = 'HANDED_OVER', receipt_via = NULL \
         WHERE run_id = $1 AND employee_id = $2 AND closed_at IS NULL";
    let state = database_refuses(&w, PAID_AGAIN, run, w.people[E1]).await;
    assert_eq!(state.as_deref(), Some("23514"));
    w.db.drop_database().await;
}

// --- T-0231: who is still due over all months --------------------------------------------------------

async fn still_due(w: &World, filter: &OpenSalaryFilter, page: &PageRequest) -> OpenSalaryPage {
    open_payments::list(&w.module, &caller(&w.officer), filter, page)
        .await
        .unwrap()
}

/// Month and employee code of the rows.
fn who(items: &[OpenSalary]) -> Vec<(&str, &str)> {
    items
        .iter()
        .map(|item| (item.month.as_str(), item.employee.employee_code.as_str()))
        .collect()
}

#[tokio::test]
async fn who_is_still_due_is_one_list_over_the_months() {
    use OpenSalaryStatus::{Due, NotReceived};
    let w = world().await;
    let october = locked(&w, "2026-10").await;
    let november = locked(&w, "2026-11").await;
    // Not locked, so nobody is due yet.
    calculated(&w, "2026-12").await;
    let everybody = OpenSalaryFilter::default;
    let whole = PageRequest::new(None, None).unwrap();

    // Nobody without a net pay above zero is in it, the oldest month comes first.
    let start = still_due(&w, &everybody(), &whole).await;
    let (oct, nov) = ("2026-10", "2026-11");
    assert_eq!(
        who(&start.items),
        [
            (oct, "E1"),
            (oct, "E2"),
            (oct, "HR1"),
            (nov, "E1"),
            (nov, "E2"),
            (nov, "HR1")
        ]
    );
    assert_eq!((start.due.salaries, start.people), (6, 3));
    let of_runs = async || {
        let (one, two) = (
            page(&w, &w.hr, october).await.summary,
            page(&w, &w.hr, november).await.summary,
        );
        let due = one.due.amount.halalas() + two.due.amount.halalas();
        let denied = one.not_received.amount.halalas() + two.not_received.amount.halalas();
        (due, denied)
    };
    let sums = |page: &OpenSalaryPage| {
        (
            page.due.amount.halalas(),
            page.not_received.amount.halalas(),
        )
    };
    assert_eq!(sums(&start), of_runs().await);
    let row = &start.items[0];
    assert_eq!((row.run_id, row.legal_entity_id), (october, w.entity));
    assert_eq!((row.status, row.is_own), (Due, false));

    // October is paid to E1 and E2; E1 says that nothing arrived. E2 is undone and due again.
    let rows = page(&w, &w.hr, october).await;
    let paid = record(&w, &w.hr, october, &transfer(targets(&rows, &[E1, E2])))
        .await
        .unwrap();
    let now = still_due(&w, &everybody(), &whole).await;
    assert_eq!(now.items.len(), 4);
    let version = paid
        .items
        .iter()
        .find(|item| item.employee.employee_id == w.people[E1])
        .unwrap()
        .version;
    answer(&w, october, SalaryAnswer::NotReceived, version)
        .await
        .unwrap();
    denied_on_20_december(&w).await;
    let rows = page(&w, &w.hr, october).await;
    undo(&w, &w.hr, october, targets(&rows, &[E2]))
        .await
        .unwrap();
    let now = still_due(&w, &everybody(), &whole).await;
    assert_eq!(now.items.len(), 6);
    assert_eq!((now.due.salaries, now.not_received.salaries), (5, 1));
    assert_eq!(sums(&now), of_runs().await);
    assert_eq!(
        (now.items[0].status, now.items[0].days_waiting),
        (NotReceived, 22)
    );
    assert_eq!(now.items[1].status, Due);

    // Filters; the sums follow them.
    let count = async |filter: OpenSalaryFilter| still_due(&w, &filter, &whole).await.items.len();
    let denied = |min_days| OpenSalaryFilter {
        status: Some(NotReceived),
        min_days: Some(min_days),
        ..everybody()
    };
    assert_eq!(count(denied(22)).await, 1);
    assert_eq!(count(denied(23)).await, 0);
    let of_november = OpenSalaryFilter {
        month: Some(nov.to_owned()),
        legal_entity_id: Some(w.entity),
        ..everybody()
    };
    assert_eq!(count(of_november).await, 3);
    let search = |q: &str| OpenSalaryFilter {
        q: Some(q.to_owned()),
        ..everybody()
    };
    let his = still_due(&w, &search("e2"), &whole).await;
    assert_eq!(who(&his.items), [(oct, "E2"), (nov, "E2")]);
    assert_eq!((his.due.salaries, his.people), (2, 1));
    assert_eq!(count(search("تجريبي")).await, 6);

    // Pages: everybody once, also when somebody is paid in between.
    let first = still_due(&w, &everybody(), &PageRequest::new(Some(2), None).unwrap()).await;
    assert_eq!(who(&first.items), [(oct, "E1"), (oct, "E2")]);
    let rows = page(&w, &w.hr, october).await;
    record(&w, &w.hr, october, &transfer(targets(&rows, &[E2])))
        .await
        .unwrap();
    let cursor = first.page.next_cursor().map(str::to_owned);
    let rest = PageRequest::new(Some(50), cursor).unwrap();
    let rest = still_due(&w, &everybody(), &rest).await;
    assert_eq!(who(&rest.items)[0], (oct, "HR1"));
    assert_eq!((rest.items.len(), rest.page.has_more()), (4, false));

    let broken = PageRequest::new(None, Some("nonsense".to_owned())).unwrap();
    let hr = caller(&w.hr);
    let error = open_payments::list(&w.module, &hr, &everybody(), &broken).await;
    assert_eq!(refused(error), invalid("cursor INVALID_VALUE"));
    let employee = caller(&w.employee);
    let error = open_payments::list(&w.module, &employee, &everybody(), &whole).await;
    assert_eq!(refused(error).0, ErrorCode::Forbidden);
    w.db.drop_database().await;
}

/// T-0261 slice 1: what is paid together.
mod payment_transfers;
