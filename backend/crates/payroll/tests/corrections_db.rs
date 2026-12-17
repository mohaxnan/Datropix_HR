//! T-0203 slice 1 against a real PostgreSQL: the correction of one locked payslip. Found by a new calculation
//! or typed, settled by later runs within the legal limits, never twice, taken back while no sent run has it;
//! the locked payslip never changes. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, Money, TenantContext};
use payroll::Payroll;
use payroll::corrections::{
    self, PayslipCorrectedLine, PayslipCorrection, PayslipCorrectionCancelReason,
    PayslipCorrectionDraft, PayslipCorrectionInput, PayslipCorrectionPreview,
    PayslipCorrectionStart, PayslipCorrectionStatus, PayslipCorrectionWaitsFor,
};
use payroll::payslip_pdf::PayslipLanguage;
use payroll::payslips::Payslip;
use payroll::runs::{PayrollRunInput, RunStatus};
use uuid::Uuid;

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
    let run = payroll::runs::create(&w.module, &caller(&w.hr), &meta(), &input)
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
