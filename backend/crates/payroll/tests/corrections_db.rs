//! T-0203 slice 1 against a real PostgreSQL: the correction of one locked payslip. Found by a new calculation
//! or typed, settled by later runs within the legal limits, never twice, taken back while no sent run has it;
//! the locked payslip never changes. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod part_month;

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, Money, TenantContext};
use loans::loans::PayoutMethod;
use payroll::Payroll;
use payroll::corrections::{
    self, PayslipCorrectedLine, PayslipCorrection, PayslipCorrectionCancelReason,
    PayslipCorrectionDraft, PayslipCorrectionInput, PayslipCorrectionPreview,
    PayslipCorrectionStart, PayslipCorrectionStatus, PayslipCorrectionWaitsFor,
};
use payroll::payments::{
    RunPaymentItem, RunPayments, SalaryPaymentInput, SalaryPaymentStatus, SalaryPaymentTarget,
};
use payroll::payslip_pdf::PayslipLanguage;
use payroll::payslips::Payslip;
use payroll::runs::{PayrollRunInput, RunStatus};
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

struct World {
    db: TestDb,
    tenant: TenantContext,
    module: Payroll,
    /// Linked to `hr_person`.
    hr: Principal,
    officer: Principal,
    entity: Uuid,
    /// Saudi, 6 000 a month (basic only), hired 2020.
    person: Uuid,
    hr_person: Uuid,
}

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
    let officer = role(DefaultRole::HrOfficer).await;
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
    // The months are paid from live attendance: with the confirmed sheet see tests/sheet_pay_db.rs (T-0149).
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) \
         VALUES ($1, 'payroll.attendance_source', 'string', '\"LIVE\"')",
    )
    .bind(t)
    .execute(&mut *tx)
    .await
    .unwrap();
    let mut people = Vec::new();
    for code in ["E1", "HR1"] {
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
             VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', 48, 600000)",
        )
        .bind(t)
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap();
        people.push(id);
    }
    people::directory::seed_user_link(&mut tx, people[1], hr.membership_id)
        .await
        .unwrap();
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
        officer,
        entity,
        person: people[0],
        hr_person: people[1],
    }
}

/// A statement of another module on E1, as the owner of the tables.
async fn elsewhere(w: &World, statement: &'static str) {
    let mut tx = w.db.migrator().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(w.tenant.tenant_id.as_uuid().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let done = sqlx::query(statement)
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(w.person)
        .execute(&mut *tx)
        .await
        .unwrap();
    assert!(done.rows_affected() > 0, "{statement}");
    tx.commit().await.unwrap();
}

async fn calculate(w: &World, run: Uuid) {
    payroll::runs::calculate_run(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
}

async fn calculated(w: &World, month: &str) -> Uuid {
    let input = PayrollRunInput {
        legal_entity_id: w.entity,
        month: month.into(),
    };
    let run = create_run(&w.module, &caller(&w.hr), &meta(), &input)
        .await
        .unwrap();
    calculate(w, run.id).await;
    run.id
}

async fn send(w: &World, run: Uuid) {
    payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
}

/// Approved as the decision job does it, then locked.
async fn approve_and_lock(w: &World, run: Uuid) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE payroll_runs SET status = 'APPROVED', approved_at = now() WHERE id = $1")
        .bind(run)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let locked = payroll::runs::lock(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    assert_eq!(locked.status, RunStatus::Locked);
}

async fn locked(w: &World, month: &str) -> Uuid {
    let run = calculated(w, month).await;
    send(w, run).await;
    approve_and_lock(w, run).await;
    run
}

async fn slip(w: &World, run: Uuid) -> Payslip {
    payroll::payslips::get(&w.module, &caller(&w.hr), run, w.person)
        .await
        .unwrap()
}

fn amount(payslip: &Payslip, code: &str) -> Option<i64> {
    let line = payslip.lines.iter().find(|l| l.code == code);
    line.map(|l| l.amount)
}

fn days(code: &str, days: i32) -> PayslipCorrectedLine {
    PayslipCorrectedLine {
        code: code.to_owned(),
        days: Some(days),
        minutes: None,
        amount: None,
    }
}

fn halalas(code: &str, amount: i64) -> PayslipCorrectedLine {
    PayslipCorrectedLine {
        code: code.to_owned(),
        days: None,
        minutes: None,
        amount: Some(Money::from_halalas(amount)),
    }
}

fn typed(start: PayslipCorrectionStart, line: PayslipCorrectedLine) -> PayslipCorrectionDraft {
    PayslipCorrectionDraft {
        start_from: Some(start),
        keep: None,
        lines: Some(vec![line]),
    }
}

async fn preview(
    w: &World,
    run: Uuid,
    draft: &PayslipCorrectionDraft,
) -> Result<PayslipCorrectionPreview, AppError> {
    corrections::preview(&w.module, &caller(&w.hr), run, w.person, draft).await
}

async fn save(
    w: &World,
    run: Uuid,
    input: &PayslipCorrectionInput,
) -> Result<PayslipCorrection, AppError> {
    corrections::create(&w.module, &caller(&w.hr), &meta(), run, w.person, input).await
}

/// Preview, then save what was shown.
async fn correct(
    w: &World,
    run: Uuid,
    draft: PayslipCorrectionDraft,
    consent_on: Option<CivilDate>,
) -> Result<PayslipCorrection, AppError> {
    let shown = preview(w, run, &draft).await?;
    let input = PayslipCorrectionInput {
        draft,
        check: shown.check,
        reason: "Synthetic reason".into(),
        consent_on,
    };
    save(w, run, &input).await
}

async fn close(
    w: &World,
    id: Uuid,
    reason: PayslipCorrectionCancelReason,
) -> Result<PayslipCorrection, AppError> {
    corrections::cancel(&w.module, &caller(&w.hr), &meta(), id, reason).await
}

async fn take_back(w: &World, id: Uuid) -> Result<PayslipCorrection, AppError> {
    close(w, id, PayslipCorrectionCancelReason::Mistake).await
}

/// The correction `id` of the payslip in `run`, as it stands now.
async fn now(w: &World, run: Uuid, id: Uuid) -> PayslipCorrection {
    let list = corrections::list(&w.module, &caller(&w.officer), run, w.person)
        .await
        .unwrap();
    list.items.into_iter().find(|c| c.id == id).unwrap()
}

async fn open(w: &World) -> Vec<PayslipCorrection> {
    corrections::open(&w.module, &caller(&w.officer))
        .await
        .unwrap()
        .items
}

fn refused<T: std::fmt::Debug>(result: Result<T, AppError>) -> (ErrorCode, String, String) {
    let error = result.unwrap_err();
    let detail = error.details.first().cloned().unwrap();
    (error.code, detail.field, detail.code)
}

fn conflict(field: &str, code: &str) -> (ErrorCode, String, String) {
    (ErrorCode::Conflict, field.to_owned(), code.to_owned())
}

/// The day he agreed.
fn some_day() -> Option<CivilDate> {
    CivilDate::from_ymd(2027, 1, 5)
}

#[tokio::test]
async fn a_repaired_wage_is_paid_by_the_next_run_as_a_line_that_names_its_month() {
    let w = world().await;
    let october = locked(&w, "2026-10").await;
    let before = slip(&w, october).await;
    assert_eq!(amount(&before, "GOSI_EMPLOYEE"), Some(58_500));
    // Nothing was wrong yet.
    let nothing = preview(&w, october, &PayslipCorrectionDraft::default())
        .await
        .unwrap();
    assert!(!nothing.changed && nothing.waits_for.is_none());

    elsewhere(
        &w,
        "UPDATE contracts SET basic_salary = 660000 WHERE tenant_id = $1 AND employee_id = $2",
    )
    .await;
    let made = correct(&w, october, PayslipCorrectionDraft::default(), None)
        .await
        .unwrap();
    // 600 more wage less 58.50 more social insurance; the employer pays 70.50 more.
    assert_eq!(made.figures.net_difference.halalas(), 54_150);
    assert_eq!(made.figures.employer_difference.halalas(), 7_050);
    assert_eq!(made.status, PayslipCorrectionStatus::Waiting);
    assert_eq!(made.waits_for, Some(PayslipCorrectionWaitsFor::NextRun));
    assert_eq!(slip(&w, october).await, before, "the payslip never changes");

    let november = calculated(&w, "2026-11").await;
    calculate(&w, november).await;
    let paying = slip(&w, november).await;
    let line = paying
        .lines
        .iter()
        .find(|l| l.code == "CORRECTION_ADDED")
        .unwrap();
    assert_eq!(line.amount, 54_150);
    assert_eq!(line.correction.as_ref().unwrap().month, "2026-10");
    assert_eq!(
        line.name_en.as_deref(),
        Some("Correction of the October 2026 payslip")
    );
    assert_eq!(paying.gross_amount.halalas(), 660_000 + 54_150);
    // No social insurance on the difference again.
    assert_eq!(amount(&paying, "GOSI_EMPLOYEE"), Some(64_350));
    assert_eq!(
        now(&w, october, made.id).await.status,
        PayslipCorrectionStatus::InRun
    );

    send(&w, november).await;
    approve_and_lock(&w, november).await;
    let settled = now(&w, october, made.id).await;
    assert_eq!(settled.status, PayslipCorrectionStatus::Settled);
    assert_eq!(settled.settlements[0].month, "2026-11");
    assert!(open(&w).await.is_empty());
    let december = calculated(&w, "2026-12").await;
    assert_eq!(
        amount(&slip(&w, december).await, "CORRECTION_ADDED"),
        None,
        "never twice"
    );

    let paper = corrections::pdf(
        &w.module,
        &caller(&w.officer),
        &meta(),
        made.id,
        PayslipLanguage::Ar,
    )
    .await
    .unwrap();
    assert!(paper.bytes.starts_with(b"%PDF"));
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let audited: Vec<String> = sqlx::query_scalar(
        "SELECT action FROM audit_events WHERE entity_id = $1 ORDER BY occurred_at",
    )
    .bind(made.id)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(
        audited,
        [
            "payroll.payslip_correction.create",
            "payroll.payslip_correction.download"
        ]
    );
    w.db.drop_database().await;
}

/// q990-3: an allowance that the payslip does not have is named as the company's list names it today.
#[tokio::test]
async fn an_allowance_added_by_a_correction_has_the_name_of_the_list() {
    let w = world().await;
    let by = caller(&w.hr);
    let give = async |name_ar: &str, from: i32, to: Option<CivilDate>| {
        let input = payroll::components::PayComponentInput {
            code: None,
            name_ar: name_ar.into(),
            name_en: None,
            amount: Money::from_halalas(20_000),
            effective_from: CivilDate::from_ymd(from, 1, 1).unwrap(),
            effective_to: to,
        };
        payroll::components::create(&w.module, &by, &meta(), w.person, &input)
            .await
            .unwrap()
    };
    let old = give("بدل الجوال", 2019, CivilDate::from_ymd(2019, 12, 31)).await;
    let october = locked(&w, "2026-10").await;
    let kind = payroll::pay_items::PayItemKind::Allowance;
    let patch = payroll::pay_items::PayItemPatch {
        expected_version: 1,
        name_ar: Some("بدل اتصالات".into()),
        ..Default::default()
    };
    payroll::pay_items::update(&w.module, &by, &meta(), kind, &old.code, &patch)
        .await
        .unwrap();
    assert_eq!(give("بدل اتصالات", 2020, None).await.code, old.code);

    let made = correct(&w, october, PayslipCorrectionDraft::default(), None)
        .await
        .unwrap();
    let stored = now(&w, october, made.id).await;
    for shown in [&made, &stored] {
        let line = shown.figures.lines.iter().find(|l| l.code == old.code);
        assert_eq!(line.unwrap().name_ar, "بدل اتصالات");
    }
    w.db.drop_database().await;
}

/// T-0280 S3f: what was paid by hand outside the run was never on the payslip, so a new calculation of that month does not find it
/// missing and the next run does not pay it a second time.
#[tokio::test]
async fn an_addition_outside_the_run_is_no_difference_of_the_month() {
    use payroll::item_settings::{self, PayItemSettingInput, PaymentWay};
    let w = world().await;
    let october = calculated(&w, "2026-10").await;
    let before = slip(&w, october).await;
    let outside = PayItemSettingInput {
        enabled: Some(Some(true)),
        payment_way: Some(PaymentWay::OutsideRun),
        ..Default::default()
    };
    let item = (payroll::pay_items::PayItemKind::Addition, "BONUS");
    item_settings::set(&w.module, &caller(&w.hr), &meta(), item, None, &outside)
        .await
        .unwrap();
    let bonus = payroll::runs::RunEntryInput {
        employee_id: w.person,
        kind: payroll::runs::EntryKind::Addition,
        code: Some("BONUS".into()),
        name_ar: None,
        name_en: None,
        amount: Some(Money::from_halalas(77_700)),
        overtime_minutes: None,
        days: None,
        note: None,
        idempotency_key: None,
        consent_on: None,
        payment_way: None,
        reason: None,
    };
    payroll::runs::add_entry(&w.module, &caller(&w.hr), &meta(), october, &bonus)
        .await
        .unwrap();
    calculate(&w, october).await;
    send(&w, october).await;
    approve_and_lock(&w, october).await;
    let paid = slip(&w, october).await;
    assert_eq!(paid.net_amount, before.net_amount);
    assert_eq!(paid.facts.outside_run[0].amount, 77_700);
    // One day added by hand, 6 000 / 30, is the whole difference.
    let draft = typed(PayslipCorrectionStart::Data, days("WORK_DAYS_ADDED", 1));
    let shown = preview(&w, october, &draft).await.unwrap();
    assert_eq!(shown.figures.net_difference.halalas(), 20_000);
    w.db.drop_database().await;
}

#[tokio::test]
async fn what_he_owes_needs_his_consent_and_is_taken_within_half_the_wage() {
    let w = world().await;
    let october = locked(&w, "2026-10").await;
    // Twenty days of absence that nobody recorded: 6 000 / 30 × 20.
    let draft = typed(PayslipCorrectionStart::Data, days("ABSENCE", 20));
    let shown = preview(&w, october, &draft).await.unwrap();
    assert!(shown.consent_required);
    assert_eq!(shown.figures.net_difference.halalas(), -400_000);
    let refusal = refused(correct(&w, october, draft.clone(), None).await);
    let required = (
        ErrorCode::ValidationFailed,
        "consent_on".to_owned(),
        "REQUIRED".to_owned(),
    );
    assert_eq!(refusal, required);
    let made = correct(&w, october, draft, some_day()).await.unwrap();

    // Half of 6 000 less his social insurance of 585 is 2 415.
    let november = locked(&w, "2026-11").await;
    let first = slip(&w, november).await;
    assert_eq!(amount(&first, "CORRECTION_DEDUCTED"), Some(241_500));
    assert_eq!(first.facts.carried_forward[0].amount, 158_500);
    assert!(
        first
            .warnings
            .iter()
            .any(|w| w == "DEDUCTIONS_OVER_HALF_WAGE")
    );
    let half = now(&w, october, made.id).await;
    assert_eq!(half.status, PayslipCorrectionStatus::Waiting);
    assert_eq!(half.still_owed.halalas(), 158_500);
    assert_eq!(open(&w).await.len(), 1);

    let december = locked(&w, "2026-12").await;
    let rest = slip(&w, december).await;
    assert_eq!(amount(&rest, "CORRECTION_DEDUCTED"), Some(158_500));
    assert!(rest.facts.carried_forward.is_empty());
    let done = now(&w, october, made.id).await;
    assert_eq!(
        (done.status, done.still_owed.halalas()),
        (PayslipCorrectionStatus::Settled, 0)
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_second_correction_starts_from_the_first_and_only_the_last_is_taken_back() {
    let w = world().await;
    let october = locked(&w, "2026-10").await;
    let bonus = |amount| typed(PayslipCorrectionStart::Paid, halalas("BONUS", amount));
    let shown = preview(&w, october, &bonus(10_000)).await.unwrap();
    let input = PayslipCorrectionInput {
        draft: bonus(10_000),
        check: shown.check,
        reason: "Synthetic reason".into(),
        consent_on: None,
    };
    let first = save(&w, october, &input).await.unwrap();
    // The same save again stores nothing.
    let again = refused(save(&w, october, &input).await);
    assert_eq!(again, conflict("check", "CHANGED"));
    // A new calculation does not know the bonus HR typed: it stands.
    let same = preview(&w, october, &PayslipCorrectionDraft::default())
        .await
        .unwrap();
    assert!(!same.changed);
    let none = refused(correct(&w, october, PayslipCorrectionDraft::default(), None).await);
    assert_eq!(none, conflict("draft", "NO_DIFFERENCE"));

    let second = correct(&w, october, bonus(4_000), some_day())
        .await
        .unwrap();
    assert_eq!(second.seq, 2);
    assert_eq!(second.figures.net_difference.halalas(), -6_000);
    let refusal = refused(take_back(&w, first.id).await);
    assert_eq!(refusal, conflict("seq", "LATER_CORRECTION"));
    let taken = take_back(&w, second.id).await.unwrap();
    assert_eq!(taken.status, PayslipCorrectionStatus::Cancelled);
    let refusal = refused(take_back(&w, second.id).await);
    assert_eq!(refusal, conflict("status", "CANCELLED"));

    // A calculated run has it: taking it back asks for a new calculation, and the line is gone.
    let november = calculated(&w, "2026-11").await;
    let line = |slip: &Payslip| amount(slip, "CORRECTION_ADDED");
    assert_eq!(line(&slip(&w, november).await), Some(10_000));
    take_back(&w, first.id).await.unwrap();
    let is_stale = async || {
        payroll::runs::get(&w.module, &caller(&w.hr), november)
            .await
            .unwrap()
            .needs_recalculation
    };
    assert!(is_stale().await);
    calculate(&w, november).await;
    assert_eq!(line(&slip(&w, november).await), None);

    // A new one reaches the calculated run the same way; once it is sent nothing is taken back.
    let third = correct(&w, october, bonus(10_000), None).await.unwrap();
    assert_eq!(third.seq, 3);
    assert!(is_stale().await);
    calculate(&w, november).await;
    send(&w, november).await;
    let refusal = refused(take_back(&w, third.id).await);
    assert_eq!(refusal, conflict("status", "IN_SENT_RUN"));

    // What is made after the sending does not disturb the sent run: the run after it pays.
    correct(&w, october, bonus(12_000), None).await.unwrap();
    approve_and_lock(&w, november).await;
    assert_eq!(line(&slip(&w, november).await), Some(10_000));
    let december = calculated(&w, "2026-12").await;
    assert_eq!(line(&slip(&w, december).await), Some(2_000));
    w.db.drop_database().await;
}

#[tokio::test]
async fn typed_minutes_and_kept_lines_meet_the_new_calculation() {
    let w = world().await;
    let october = locked(&w, "2026-10").await;
    elsewhere(
        &w,
        "UPDATE contracts SET basic_salary = 660000 WHERE tenant_id = $1 AND employee_id = $2",
    )
    .await;
    // The wage of the old contract was right for October: HR keeps its three lines. An hour of overtime at
    // today's wage: 6 600 / 30 / 8 = 27.50, and half of it on top.
    let keep = ["BASIC", "GOSI_EMPLOYEE", "GOSI_EMPLOYER"];
    let draft = PayslipCorrectionDraft {
        start_from: None,
        keep: Some(keep.iter().map(|code| (*code).to_owned()).collect()),
        lines: Some(vec![PayslipCorrectedLine {
            code: "OVERTIME".into(),
            days: None,
            minutes: Some(60),
            amount: None,
        }]),
    };
    let shown = preview(&w, october, &draft).await.unwrap();
    let changed: Vec<(&str, i64)> = shown
        .figures
        .lines
        .iter()
        .filter(|l| l.difference.halalas() != 0)
        .map(|l| (l.code.as_str(), l.difference.halalas()))
        .collect();
    assert_eq!(changed, [("OVERTIME", 4_125)]);
    w.db.drop_database().await;
}

#[tokio::test]
async fn corrections_need_a_locked_payslip_the_right_and_somebody_else() {
    let w = world().await;
    let october = locked(&w, "2026-10").await;
    let november = calculated(&w, "2026-11").await;
    let draft = PayslipCorrectionDraft::default();
    let refusal = refused(preview(&w, november, &draft).await);
    assert_eq!(refusal, conflict("status", "NOT_LOCKED"));

    let own = corrections::preview(&w.module, &caller(&w.hr), october, w.hr_person, &draft).await;
    let (code, _, detail) = refused(own);
    assert_eq!(
        (code, detail.as_str()),
        (ErrorCode::Forbidden, "OWN_PAYSLIP")
    );

    let reader = caller(&w.officer);
    let refusal = corrections::preview(&w.module, &reader, october, w.person, &draft).await;
    assert_eq!(refusal.unwrap_err().code, ErrorCode::Forbidden);

    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::HrAdmin,
    )
    .await;
    let stranger = caller(&stranger);
    let made = correct(
        &w,
        october,
        typed(PayslipCorrectionStart::Paid, days("WORK_DAYS_ADDED", 2)),
        None,
    )
    .await
    .unwrap();
    assert_eq!(made.figures.net_difference.halalas(), 40_000);
    let not_found = [
        corrections::preview(&w.module, &stranger, october, w.person, &draft)
            .await
            .map(drop),
        corrections::list(&w.module, &stranger, october, w.person)
            .await
            .map(drop),
        corrections::cancel(
            &w.module,
            &stranger,
            &meta(),
            made.id,
            PayslipCorrectionCancelReason::Mistake,
        )
        .await
        .map(drop),
        corrections::pdf(&w.module, &stranger, &meta(), made.id, PayslipLanguage::Ar)
            .await
            .map(drop),
    ];
    for result in not_found {
        assert_eq!(result.unwrap_err().code, ErrorCode::NotFound);
    }
    let theirs = corrections::open(&w.module, &stranger).await.unwrap();
    assert!(theirs.items.is_empty());
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_difference_of_somebody_who_left_waits_for_his_final_settlement() {
    let w = world().await;
    elsewhere(
        &w,
        "UPDATE employees SET status = 'INACTIVE', end_date = DATE '2026-10-31' WHERE tenant_id = $1 AND id = $2",
    )
    .await;
    let october = locked(&w, "2026-10").await;
    let draft = typed(PayslipCorrectionStart::Data, days("WORK_DAYS_ADDED", 1));
    let made = correct(&w, october, draft, None).await.unwrap();
    assert_eq!(
        made.waits_for,
        Some(PayslipCorrectionWaitsFor::FinalSettlement)
    );
    locked(&w, "2026-11").await;
    let waiting = open(&w).await;
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].still_owed.halalas(), 20_000);

    // d516-5: HR settled it by hand and says so. Back in a later run, he is not paid again.
    let settled = close(&w, made.id, PayslipCorrectionCancelReason::FinalSettlement)
        .await
        .unwrap();
    assert_eq!(settled.status, PayslipCorrectionStatus::Settled);
    assert_eq!((settled.still_owed.halalas(), settled.waits_for), (0, None));
    assert!(open(&w).await.is_empty());
    // The right values still hold: a new correction starts from them.
    let same = preview(&w, october, &PayslipCorrectionDraft::default())
        .await
        .unwrap();
    assert!(!same.changed);
    elsewhere(
        &w,
        "UPDATE employees SET status = 'ACTIVE', end_date = NULL WHERE tenant_id = $1 AND id = $2",
    )
    .await;
    let december = calculated(&w, "2026-12").await;
    assert_eq!(amount(&slip(&w, december).await, "CORRECTION_ADDED"), None);
    w.db.drop_database().await;
}

#[tokio::test]
async fn only_somebody_who_left_is_settled_by_hand() {
    let w = world().await;
    let october = locked(&w, "2026-10").await;
    let draft = typed(PayslipCorrectionStart::Paid, halalas("BONUS", 10_000));
    let made = correct(&w, october, draft, None).await.unwrap();
    let refusal = refused(close(&w, made.id, PayslipCorrectionCancelReason::FinalSettlement).await);
    assert_eq!(refusal, conflict("reason", "NOT_LEFT"));
    assert_eq!(open(&w).await.len(), 1);
    w.db.drop_database().await;
}

/// Waits until two sessions of this database stand in front of a lock.
async fn two_wait(w: &World) {
    let admin = w.db.admin_pool().await;
    for _ in 0..400 {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity WHERE datname = $1 AND wait_event_type = 'Lock'",
        )
        .bind(w.db.name())
        .fetch_one(&admin)
        .await
        .unwrap();
        if waiting >= 2 {
            admin.close().await;
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("the two sessions never met at the lock");
}

/// d516-1: the test holds the correction until both calculations stand in front of it.
#[tokio::test]
async fn two_runs_calculated_at_the_same_moment_take_the_difference_once() {
    let w = world().await;
    let october = locked(&w, "2026-10").await;
    let november = calculated(&w, "2026-11").await;
    let december = calculated(&w, "2026-12").await;
    let draft = typed(PayslipCorrectionStart::Paid, halalas("BONUS", 10_000));
    let made = correct(&w, october, draft, None).await.unwrap();

    let mut gate = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    sqlx::query(
        "SELECT id FROM payroll_payslip_corrections WHERE tenant_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(made.id)
    .execute(&mut *gate)
    .await
    .unwrap();
    tokio::join!(calculate(&w, november), calculate(&w, december), async {
        two_wait(&w).await;
        gate.commit().await.unwrap();
    });
    let taken = [slip(&w, november).await, slip(&w, december).await]
        .iter()
        .filter_map(|slip| amount(slip, "CORRECTION_ADDED"))
        .collect::<Vec<_>>();
    assert_eq!(taken, [10_000], "one run, the whole difference");
    let stands = now(&w, october, made.id).await;
    assert_eq!(stands.settlements.len(), 1);
    w.db.drop_database().await;
}

/// d516-1: the test holds the locked run until both saves stand in front of it.
#[tokio::test]
async fn two_saves_at_the_same_moment_are_one_correction() {
    let w = world().await;
    let october = locked(&w, "2026-10").await;
    let draft = typed(PayslipCorrectionStart::Paid, halalas("BONUS", 10_000));
    let input = PayslipCorrectionInput {
        check: preview(&w, october, &draft).await.unwrap().check,
        draft,
        reason: "Synthetic reason".into(),
        consent_on: None,
    };
    let mut gate = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    sqlx::query("SELECT id FROM payroll_runs WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(october)
        .execute(&mut *gate)
        .await
        .unwrap();
    let (one, other, ()) = tokio::join!(
        save(&w, october, &input),
        save(&w, october, &input),
        async {
            two_wait(&w).await;
            gate.commit().await.unwrap();
        }
    );
    assert!(one.is_ok() != other.is_ok(), "exactly one save");
    let refusal = refused(if one.is_ok() { other } else { one });
    assert_eq!(refusal, conflict("check", "CHANGED"));
    let november = calculated(&w, "2026-11").await;
    let paid = amount(&slip(&w, november).await, "CORRECTION_ADDED");
    assert_eq!(paid, Some(10_000));
    w.db.drop_database().await;
}

// --- with the deletion of a run (T-0226) ----------------------------------------------------------

async fn asks_for_a_calculation(w: &World, run: Uuid) -> bool {
    payroll::runs::get(&w.module, &caller(&w.hr), run)
        .await
        .unwrap()
        .needs_recalculation
}

/// The run that pays a correction is deleted: the preview says so and changes nothing; then the amount is owed
/// again, the later run with him asks for a calculation, and takes it.
#[tokio::test]
async fn a_deleted_run_leaves_the_difference_to_the_later_one() {
    let w = world().await;
    let october = locked(&w, "2026-10").await;
    let draft = typed(PayslipCorrectionStart::Paid, halalas("BONUS", 10_000));
    let made = correct(&w, october, draft, None).await.unwrap();
    let november = calculated(&w, "2026-11").await;
    let december = calculated(&w, "2026-12").await;
    let added = async |run| amount(&slip(&w, run).await, "CORRECTION_ADDED");
    assert_eq!(
        (added(november).await, added(december).await),
        (Some(10_000), None)
    );

    let seen = payroll::run_delete::preview(&w.module, &caller(&w.hr), november)
        .await
        .unwrap();
    assert_eq!(
        (
            seen.corrections,
            seen.loan_installments,
            seen.penalties,
            seen.refunds
        ),
        (1, 0, 0, 0)
    );
    let later: Vec<_> = seen
        .later_runs
        .iter()
        .map(|run| (run.run_id, run.status, run.people))
        .collect();
    assert_eq!(later, [(december, RunStatus::Calculated, 1)]);
    assert_eq!(added(november).await, Some(10_000));
    assert!(!asks_for_a_calculation(&w, december).await);

    payroll::run_delete::delete(&w.module, &caller(&w.hr), &meta(), november)
        .await
        .unwrap();
    let owed = now(&w, october, made.id).await;
    assert_eq!(
        (
            owed.status,
            owed.still_owed.halalas(),
            owed.settlements.len()
        ),
        (PayslipCorrectionStatus::Waiting, 10_000, 0)
    );
    assert!(asks_for_a_calculation(&w, december).await);
    calculate(&w, december).await;
    assert_eq!(added(december).await, Some(10_000));

    // Nothing is later than December, and without a correction nobody is freed.
    let seen = payroll::run_delete::preview(&w.module, &caller(&w.hr), december)
        .await
        .unwrap();
    assert_eq!((seen.corrections, seen.later_runs.len()), (1, 0));
    take_back(&w, made.id).await.unwrap();
    calculate(&w, december).await;
    let seen = payroll::run_delete::preview(&w.module, &caller(&w.hr), december)
        .await
        .unwrap();
    assert_eq!(seen.corrections, 0);
    w.db.drop_database().await;
}

/// What is taken back in two runs: the first one is deleted, and the second takes up to the same limit again.
/// Nothing of what he owes is lost and nothing is taken twice.
#[tokio::test]
async fn a_deleted_run_gives_back_only_its_part_of_what_he_owes() {
    let w = world().await;
    let october = locked(&w, "2026-10").await;
    // Twenty days of absence: 4 000. Half of 6 000 less his social insurance of 585 is 2 415 a month.
    let draft = typed(PayslipCorrectionStart::Data, days("ABSENCE", 20));
    let made = correct(&w, october, draft, some_day()).await.unwrap();
    let november = calculated(&w, "2026-11").await;
    let december = calculated(&w, "2026-12").await;
    let taken = async |run| amount(&slip(&w, run).await, "CORRECTION_DEDUCTED");
    assert_eq!(
        (taken(november).await, taken(december).await),
        (Some(241_500), Some(158_500))
    );
    payroll::run_delete::delete(&w.module, &caller(&w.hr), &meta(), november)
        .await
        .unwrap();
    assert!(asks_for_a_calculation(&w, december).await);
    calculate(&w, december).await;
    let alone = slip(&w, december).await;
    assert_eq!(amount(&alone, "CORRECTION_DEDUCTED"), Some(241_500));
    assert_eq!(alone.facts.carried_forward[0].amount, 158_500);
    // The month starts again and takes the rest.
    let again = calculated(&w, "2026-11").await;
    assert_eq!(taken(again).await, Some(158_500));
    let parts = now(&w, october, made.id).await.settlements;
    let sum: i64 = parts.iter().map(|part| part.amount.halalas()).sum();
    assert_eq!((parts.len(), sum), (2, 400_000));
    w.db.drop_database().await;
}

// --- with the record of payments (T-0150) ---------------------------------------------------------

async fn payments(w: &World, run: Uuid) -> (RunPayments, RunPaymentItem) {
    let all = payroll::payments::list(&w.module, &caller(&w.hr), run)
        .await
        .unwrap();
    let his = all
        .items
        .iter()
        .find(|item| item.employee.employee_id == w.person)
        .cloned()
        .unwrap();
    (all, his)
}

/// Records that his salary of `run` was paid, and returns the amount.
async fn pay(w: &World, run: Uuid) -> Money {
    let (_, due) = payments(w, run).await;
    assert_eq!(due.status, SalaryPaymentStatus::Due);
    let input = SalaryPaymentInput {
        payslips: vec![SalaryPaymentTarget {
            payslip_id: due.payslip_id,
            expected_version: due.version,
        }],
        paid_on: CivilDate::from_ymd(2027, 1, 10).unwrap(),
        method: PayoutMethod::BankTransfer,
        reference: Some("TRX-1".into()),
        method_reason: None,
        note: None,
        idempotency_key: Uuid::now_v7(),
    };
    let saved = payroll::payments::record(&w.module, &caller(&w.hr), &meta(), run, &input)
        .await
        .unwrap();
    assert_eq!(saved.items[0].status, SalaryPaymentStatus::HandedOver);
    // Only he is paid: the sum of the run is his amount.
    assert_eq!(
        (saved.summary.paid.people, saved.summary.paid.amount),
        (1, saved.items[0].amount)
    );
    saved.items[0].amount
}

/// The corrected payslip was not paid yet: it is paid with the net it was locked with, and the difference comes
/// once, inside the net of the later run.
#[tokio::test]
async fn the_difference_is_paid_once_inside_the_later_salary() {
    let w = world().await;
    let october = locked(&w, "2026-10").await;
    let old = slip(&w, october).await.net_amount;
    let total = payments(&w, october).await.0.summary.to_pay;
    let draft = typed(PayslipCorrectionStart::Paid, halalas("BONUS", 10_000));
    let made = correct(&w, october, draft, None).await.unwrap();
    let (all, his) = payments(&w, october).await;
    assert_eq!((his.status, his.amount), (SalaryPaymentStatus::Due, old));
    assert_eq!(
        all.summary.to_pay, total,
        "a correction adds nothing to pay"
    );

    let november = locked(&w, "2026-11").await;
    let later = slip(&w, november).await;
    assert_eq!(amount(&later, "CORRECTION_ADDED"), Some(10_000));
    // The two months are the same but for the difference.
    assert_eq!(later.net_amount.halalas(), old.halalas() + 10_000);
    assert_eq!(pay(&w, november).await, later.net_amount);
    assert_eq!(pay(&w, october).await, old);
    assert_eq!(
        now(&w, october, made.id).await.status,
        PayslipCorrectionStatus::Settled
    );

    // Never again: not in the next run, and not in what is still due of the two months.
    let december = locked(&w, "2026-12").await;
    assert_eq!(slip(&w, december).await.net_amount, old);
    for run in [october, november] {
        let (all, _) = payments(&w, run).await;
        assert_eq!(
            all.summary.paid.people + all.summary.due.people,
            all.summary.to_pay.people
        );
        assert!(all.summary.due.amount < all.summary.to_pay.amount);
    }
    w.db.drop_database().await;
}

/// What he owes is no smaller payment of the old month: the unpaid payslip is paid whole, and the later net is
/// smaller.
#[tokio::test]
async fn what_he_owes_never_shortens_the_unpaid_old_salary() {
    let w = world().await;
    let october = locked(&w, "2026-10").await;
    let old = slip(&w, october).await.net_amount;
    let draft = typed(PayslipCorrectionStart::Data, days("ABSENCE", 5));
    correct(&w, october, draft, some_day()).await.unwrap();
    assert_eq!(pay(&w, october).await, old);
    let november = locked(&w, "2026-11").await;
    let later = slip(&w, november).await;
    // 6 000 / 30 × 5.
    assert_eq!(amount(&later, "CORRECTION_DEDUCTED"), Some(100_000));
    assert_eq!(later.net_amount.halalas(), old.halalas() - 100_000);
    assert_eq!(pay(&w, november).await, later.net_amount);
    w.db.drop_database().await;
}

/// T-0286, q1085-4: October has 31 days and its run divides by them. Ten sick days at 75 % cost 6 000 / 31 x 10 x 25 % = 483.87, and
/// the five of them that stay are 241.94 in HR's list (250.00 by thirty). A typed day off is 6 000 / 31 = 193.55, a typed day added
/// 6 000 / 30. The company's later choice does not reach the closed month.
#[tokio::test]
async fn a_closed_month_by_calendar_days_is_reviewed_and_corrected_by_them() {
    let w = world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    leave::ensure_setup(&mut tx).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_calculation_settings (tenant_id, day_basis) VALUES ($1, 'CALENDAR_DAYS')",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    elsewhere(
        &w,
        "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
         days, pay_breakdown, status, decided_at) \
         SELECT $1, $2, t.id, t.code, d.first, d.last, d.last - d.first + 1, '[]', 'APPROVED', now() \
         FROM leave_types t, (VALUES (DATE '2025-11-01', DATE '2025-11-30'), (DATE '2026-10-05', DATE '2026-10-14')) \
           AS d (first, last) WHERE t.tenant_id = $1 AND t.code = 'sick'",
    )
    .await;
    let october = locked(&w, "2026-10").await;
    let paid = slip(&w, october).await;
    assert_eq!(amount(&paid, "SICK_LEAVE_REDUCED"), Some(48_387));
    assert_eq!(
        (paid.work_days.day_divisor, paid.work_days.day_divisor_added),
        (31, 30)
    );
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE payroll_calculation_settings SET day_basis = 'DAYS_30' WHERE tenant_id = $1",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    // A day of 10 October 2025 opens the sick year earlier: 5 to 9 October 2026 are still in it, the others open a new one.
    elsewhere(
        &w,
        "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
         days, pay_breakdown, status, decided_at) \
         SELECT $1, $2, id, code, DATE '2025-10-10', DATE '2025-10-10', 1, '[]', 'APPROVED', now() \
         FROM leave_types WHERE tenant_id = $1 AND code = 'sick'",
    )
    .await;
    let list = payroll::sick_review::list(&w.module, &caller(&w.officer))
        .await
        .unwrap();
    assert_eq!(list.items.len(), 1);
    assert_eq!(
        (
            list.items[0].paid_deduction.halalas(),
            list.items[0].right_deduction.halalas()
        ),
        (48_387, 24_194)
    );
    for (line, difference) in [
        (days("UNPAID_LEAVE", 1), -19_355),
        (days("WORK_DAYS_ADDED", 1), 20_000),
    ] {
        let draft = typed(PayslipCorrectionStart::Paid, line);
        let shown = preview(&w, october, &draft).await.unwrap();
        assert_eq!(shown.figures.net_difference.halalas(), difference);
    }
    w.db.drop_database().await;
}

/// T-0228: a locked payslip that took too much for sick leave is shown to HR until it is corrected. Nothing
/// is paid by itself. The wrong month is made as it happens with imported history: an older sick leave
/// entered after the lock moves the start of the sick year.
#[tokio::test]
async fn a_payslip_that_took_too_much_for_sick_leave_is_shown_until_it_is_corrected() {
    let w = world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    leave::ensure_setup(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    elsewhere(
        &w,
        "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
         days, pay_breakdown, status, decided_at) \
         SELECT $1, $2, t.id, t.code, d.first, d.last, d.last - d.first + 1, '[]', 'APPROVED', now() \
         FROM leave_types t, (VALUES (DATE '2025-11-01', DATE '2025-11-30'), (DATE '2026-10-05', DATE '2026-10-14')) \
           AS d (first, last) WHERE t.tenant_id = $1 AND t.code = 'sick'",
    )
    .await;
    let october = locked(&w, "2026-10").await;
    let paid = slip(&w, october).await;
    // 30 days in November 2025, so ten days at 75 %: 6 000 / 30 × 10 × 25 %.
    assert_eq!(amount(&paid, "SICK_LEAVE_REDUCED"), Some(50_000));
    let shown = async || {
        payroll::sick_review::list(&w.module, &caller(&w.officer))
            .await
            .unwrap()
    };
    assert!(shown().await.items.is_empty());

    // One day in October 2025: that year was over before October 2026, so the ten days open a new one.
    elsewhere(
        &w,
        "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
         days, pay_breakdown, status, decided_at) \
         SELECT $1, $2, id, code, DATE '2025-10-01', DATE '2025-10-01', 1, '[]', 'APPROVED', now() \
         FROM leave_types WHERE tenant_id = $1 AND code = 'sick'",
    )
    .await;
    let list = shown().await;
    assert_eq!(list.items.len(), 1);
    let item = &list.items[0];
    assert_eq!(
        (item.run_id, item.month.as_str(), item.employee.id),
        (october, "2026-10", w.person)
    );
    assert_eq!(item.paid_deduction.halalas(), 50_000);
    assert_eq!(item.right_deduction.halalas(), 0);
    assert_eq!(item.difference.halalas(), 50_000);
    assert_eq!(list.total_difference.halalas(), 50_000);
    assert_eq!(item.waits_for, PayslipCorrectionWaitsFor::NextRun);
    assert_eq!(slip(&w, october).await, paid, "the payslip never changes");
    assert!(open(&w).await.is_empty(), "nothing is owed by itself");

    let made = correct(&w, october, PayslipCorrectionDraft::default(), None)
        .await
        .unwrap();
    assert_eq!(made.figures.net_difference.halalas(), 50_000);
    assert!(shown().await.items.is_empty());
    take_back(&w, made.id).await.unwrap();
    assert_eq!(shown().await.items.len(), 1);
    w.db.drop_database().await;
}

/// E1 has transport of 600.00 that only a full month pays, and joined on 21 November: ten of thirty days.
async fn joined_on_the_21st(w: &World) {
    let from = CivilDate::from_ymd(2026, 1, 1).unwrap();
    let by = caller(&w.hr);
    part_month::transport_only_in_a_full_month(&w.module, &by, w.person, from).await;
    for statement in [
        "UPDATE employees SET hire_date = DATE '2026-11-21' WHERE tenant_id = $1 AND id = $2",
        "UPDATE contracts SET start_date = DATE '2026-11-21' WHERE tenant_id = $1 AND employee_id = $2",
    ] {
        elsewhere(w, statement).await;
    }
}

/// q999-9 and N1 of #999: in a month that does not pay the allowance a day taken off costs 200.00, and an added day pays the
/// full 220.00 (ADR-0018, amendment 1, row 7), wherever the correction starts.
#[tokio::test]
async fn a_correction_of_a_reduced_month_adds_days_at_the_full_wage() {
    use PayslipCorrectionStart::{Data, Paid};
    let w = world().await;
    joined_on_the_21st(&w).await;
    let november = locked(&w, "2026-11").await;
    let paid = slip(&w, november).await;
    assert_eq!(amount(&paid, "BASIC"), Some(200_000));
    assert_eq!(amount(&paid, "TRANSPORT"), None);
    let employment = paid.facts.employment.unwrap();
    let wages = (employment.monthly_wage, employment.days_wage);
    assert_eq!(wages, (660_000, Some(600_000)));
    let december = locked(&w, "2026-12").await;
    let full = slip(&w, december).await;
    assert_eq!(amount(&full, "TRANSPORT"), Some(60_000));

    let right = async |run: Uuid, start, line: PayslipCorrectedLine| {
        let code = line.code.clone();
        let shown = preview(&w, run, &typed(start, line)).await?;
        let line = shown.figures.lines.into_iter().find(|l| l.code == code);
        Ok::<_, AppError>(line.unwrap().right_amount.halalas())
    };
    let (added, off) = ("WORK_DAYS_ADDED", "WORK_DAYS_DEDUCTED");
    for start in [Paid, Data] {
        assert_eq!(
            right(november, start, days(added, 1)).await.unwrap(),
            22_000
        );
        assert_eq!(right(november, start, days(off, 1)).await.unwrap(), 20_000);
        assert_eq!(
            right(december, start, days(added, 1)).await.unwrap(),
            22_000
        );
        assert_eq!(right(december, start, days(off, 1)).await.unwrap(), 22_000);
    }

    // A correction keeps only the lower wage. The next one adds no day at it: it starts from the data.
    for run in [november, december] {
        correct(&w, run, typed(Paid, days(added, 1)), None)
            .await
            .unwrap();
    }
    assert_eq!(
        refused(right(november, Paid, days(added, 2)).await),
        conflict("draft.start_from", "WAGE_UNKNOWN")
    );
    assert_eq!(right(november, Paid, days(off, 1)).await.unwrap(), 20_000);
    assert_eq!(right(november, Data, days(added, 2)).await.unwrap(), 44_000);
    // Nothing was reduced in December, so its wage is known.
    assert_eq!(right(december, Paid, days(added, 2)).await.unwrap(), 44_000);
    w.db.drop_database().await;
}

/// q999-9: the list of sick leave that took too much measures with the wage the days were taken at, not with the full one.
#[tokio::test]
async fn sick_leave_of_a_reduced_month_is_measured_with_its_own_wage() {
    let w = world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    leave::ensure_setup(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    joined_on_the_21st(&w).await;
    elsewhere(
        &w,
        "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
         days, pay_breakdown, status, decided_at) \
         SELECT $1, $2, t.id, t.code, d.first, d.last, d.last - d.first + 1, '[]', 'APPROVED', now() \
         FROM leave_types t, (VALUES (DATE '2025-12-01', DATE '2025-12-30'), (DATE '2026-11-22', DATE '2026-11-26')) \
           AS d (first, last) WHERE t.tenant_id = $1 AND t.code = 'sick'",
    )
    .await;
    let november = locked(&w, "2026-11").await;
    // Five days at 75 %: 6 000 / 30 x 5 x 25 %.
    let paid = slip(&w, november).await;
    assert_eq!(amount(&paid, "SICK_LEAVE_REDUCED"), Some(25_000));

    // A day of 23 November 2025 opens the sick year earlier: only 22 November 2026 is still in it, the others open a new one.
    elsewhere(
        &w,
        "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
         days, pay_breakdown, status, decided_at) \
         SELECT $1, $2, id, code, DATE '2025-11-23', DATE '2025-11-23', 1, '[]', 'APPROVED', now() \
         FROM leave_types WHERE tenant_id = $1 AND code = 'sick'",
    )
    .await;
    let list = payroll::sick_review::list(&w.module, &caller(&w.officer))
        .await
        .unwrap();
    assert_eq!(list.items.len(), 1);
    let item = &list.items[0];
    // One day at 75 % of 6 000, not of 6 600 (55.00).
    assert_eq!(
        (
            item.paid_deduction.halalas(),
            item.right_deduction.halalas()
        ),
        (25_000, 5_000)
    );
    w.db.drop_database().await;
}
