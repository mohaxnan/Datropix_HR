//! T-0229 against a real PostgreSQL: a run in which somebody is deducted more than half of his wage due is not sent
//! or locked without a court decision, money paid too much before is taken back with written consent only, nobody who
//! works on after his contract is left without pay, and what the release before sent stays as it was approved.
//! Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use approvals::requests::Decision;
use approvals::stand_in::{DecideForInput, decide_for};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, Money, TenantContext};
use payroll::Payroll;
use payroll::deduction_limit::{
    CourtDecision, CourtDecisionInput, court_decisions, create_court_decision, end_court_decision,
};
use payroll::runs::{
    EntryKind, PayrollRun, PayrollRunInput, RunEntry, RunEntryInput, RunEntryUpdate, RunStatus,
};
use payroll::sending::{PayrollSendingStop, PayrollSendingStopCode};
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
const REFERENCE: &str = "JUDGMENT-4471";
/// Half of 6 000.00 less 9.75 % social insurance of 585.00.
const ROOM: i64 = 300_000 - 58_500;

struct World {
    db: TestDb,
    tenant: TenantContext,
    module: Payroll,
    hr: Principal,
    officer: Principal,
    entity: Uuid,
    /// By employee code.
    people: BTreeMap<&'static str, Uuid>,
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

/// 11 December 2026; November is paid from live attendance and nobody has a punch. S1 is a Saudi with 6 000.00,
/// X1 is not a Saudi and earns the same.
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
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) \
         VALUES ($1, 'payroll.attendance_source', 'string', '\"LIVE\"')",
    )
    .bind(t)
    .execute(&mut *tx)
    .await
    .unwrap();
    let mut people = BTreeMap::new();
    for (code, nationality) in [("S1", "SAU"), ("X1", "EGY")] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', $4, 'MALE', '2020-01-01', $3) \
             RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(entity)
        .bind(nationality)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        people.insert(code, id);
    }
    tx.commit().await.unwrap();
    let module = Payroll::new(
        db.app_user().clone(),
        Arc::new(FakeClock::new(
            Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
        )),
        Arc::new(leave::calendar::LeaveCalendar),
        None,
    );
    let w = World {
        db,
        tenant,
        module,
        hr,
        officer,
        entity,
        people,
    };
    contract(&w, "S1", "2020-01-01", None).await;
    w
}

async fn contract(w: &World, code: &str, start: &str, end: Option<&str>) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, end_date, weekly_hours, \
         basic_salary) VALUES ($1, $2, CASE WHEN $4::text IS NULL THEN 'INDEFINITE' ELSE 'FIXED' END, \
         $3::date, $4::date, 48, 600000)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.people[code])
    .bind(start)
    .bind(end)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn calculate(w: &World, run: Uuid) {
    payroll::runs::calculate_run(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
}

async fn run(w: &World) -> Uuid {
    let input = PayrollRunInput {
        legal_entity_id: w.entity,
        month: "2026-11".into(),
    };
    let run = create_run(&w.module, &caller(&w.hr), &meta(), &input)
        .await
        .unwrap()
        .id;
    calculate(w, run).await;
    run
}

fn typed(w: &World, code: &str, amount: i64) -> RunEntryInput {
    RunEntryInput {
        employee_id: w.people["S1"],
        kind: EntryKind::Deduction,
        code: Some(code.into()),
        name_ar: None,
        name_en: None,
        amount: Some(Money::from_halalas(amount)),
        overtime_minutes: None,
        days: None,
        note: None,
        idempotency_key: None,
        consent_on: None,
        reason: None,
    }
    payment_way: None,
        payment_way: None,
    }
}

async fn add(w: &World, run: Uuid, input: &RunEntryInput) -> RunEntry {
    let entry = payroll::runs::add_entry(&w.module, &caller(&w.hr), &meta(), run, input)
        .await
        .unwrap();
    calculate(w, run).await;
    entry
}

async fn send(w: &World, run: Uuid) -> Result<PayrollRun, AppError> {
    payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run).await
}

async fn approve_and_lock(w: &World, run: Uuid) -> Result<PayrollRun, AppError> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE payroll_runs SET status = 'APPROVED', approved_at = now() WHERE id = $1")
        .bind(run)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    payroll::runs::lock(&w.module, &caller(&w.hr), &meta(), run).await
}

async fn stops(w: &World, run: Uuid) -> Vec<PayrollSendingStop> {
    payroll::sending::of_run(&w.module, &caller(&w.officer), run)
        .await
        .unwrap()
        .items
}

fn refusal(error: &AppError) -> Vec<(&str, &str)> {
    assert_eq!(error.code, ErrorCode::Conflict, "{error:?}");
    let details = error.details.iter();
    details
        .map(|detail| (detail.field.as_str(), detail.code.as_str()))
        .collect()
}

fn day(month: u32, day: u32) -> CivilDate {
    CivilDate::from_ymd(2026, month, day).unwrap()
}

async fn decide(
    w: &World,
    who: &Principal,
    amount: Option<i64>,
    share_bp: Option<i32>,
) -> Result<CourtDecision, AppError> {
    let input = CourtDecisionInput {
        reference: REFERENCE.into(),
        decided_on: day(12, 1),
        month_amount: amount.map(Money::from_halalas),
        share_bp,
    };
    create_court_decision(&w.module, &caller(who), &meta(), w.people["S1"], &input).await
}

/// Statements of another time or hand, as the owner of the tables; $1 = the run.
async fn as_owner(w: &World, run: Uuid, statements: &[&'static str]) {
    let mut tx = w.db.migrator().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(w.tenant.tenant_id.as_uuid().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    for statement in statements {
        let done = sqlx::query(*statement)
            .bind(run)
            .execute(&mut *tx)
            .await
            .unwrap();
        assert!(done.rows_affected() > 0, "{statement}");
    }
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn more_than_half_of_the_wage_due_needs_a_court_decision() {
    let w = world().await;
    let run = run(&w).await;
    // Exactly half with social insurance in it: nobody is stopped.
    let entry = add(&w, run, &typed(&w, "TRAFFIC_FINE", ROOM)).await;
    assert!(stops(&w, run).await.is_empty());

    let more = RunEntryUpdate {
        expected_version: entry.version,
        amount: Some(Money::from_halalas(ROOM + 1)),
        ..RunEntryUpdate::default()
    };
    payroll::runs::update_entry(&w.module, &caller(&w.hr), &meta(), run, entry.id, &more)
        .await
        .unwrap();
    calculate(&w, run).await;
    let found = stops(&w, run).await;
    assert_eq!(found.len(), 1);
    let stop = &found[0];
    assert_eq!(stop.employee.employee_code, "S1");
    assert_eq!(stop.code, PayrollSendingStopCode::DeductionsOverHalf);
    assert_eq!(stop.amount, Some(Money::from_halalas(300_001)));
    assert_eq!(stop.limit, Some(Money::from_halalas(300_000)));
    assert_eq!(stop.over_by, Some(Money::from_halalas(1)));
    assert_eq!(stop.entries.len(), 1);
    assert_eq!(stop.entries[0].entry_id, entry.id);
    assert!(stop.entries[0].can_split && stop.entries[0].can_move);
    let expected = [
        ("run", "SENDING_STOPPED"),
        ("employee:S1", "DEDUCTIONS_OVER_HALF"),
    ];
    assert_eq!(refusal(&send(&w, run).await.unwrap_err()), expected);

    // A decision that allows less than he is deducted does not help; it is ended, never changed.
    let little = decide(&w, &w.hr, Some(300_000), None).await.unwrap();
    assert_eq!(refusal(&send(&w, run).await.unwrap_err()), expected);
    let error = decide(&w, &w.hr, None, Some(7_500)).await.unwrap_err();
    assert_eq!(refusal(&error), [("employee_id", "DECISION_IN_FORCE")]);
    end_court_decision(&w.module, &caller(&w.hr), &meta(), little.id)
        .await
        .unwrap();
    let error = decide(&w, &w.officer, None, Some(7_500)).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let decision = decide(&w, &w.hr, None, Some(7_500)).await.unwrap();
    assert!(stops(&w, run).await.is_empty());
    let list = court_decisions(&w.module, &caller(&w.officer), w.people["S1"])
        .await
        .unwrap()
        .items;
    assert_eq!(list.len(), 2);
    assert_eq!(list.iter().filter(|d| d.ended_at.is_none()).count(), 1);
    // Another company does not learn that he exists.
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let stranger = member_with_role(migrator, app, other, DefaultRole::HrAdmin).await;
    let error = decide(&w, &stranger, None, Some(7_500)).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = end_court_decision(&w.module, &caller(&stranger), &meta(), decision.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);

    // Sent with the decision; ended before the lock, so the run comes back.
    assert_eq!(send(&w, run).await.unwrap().status, RunStatus::Reviewed);
    end_court_decision(&w.module, &caller(&w.hr), &meta(), decision.id)
        .await
        .unwrap();
    let error = approve_and_lock(&w, run).await.unwrap_err();
    assert_eq!(
        refusal(&error),
        [
            ("run", "DEDUCTIONS_OVER_HALF"),
            ("employee:S1", "DEDUCTIONS_OVER_HALF")
        ]
    );
    let back = payroll::runs::get(&w.module, &caller(&w.hr), run)
        .await
        .unwrap();
    assert_eq!(back.status, RunStatus::Calculated);

    // The trail says who and how much, never the number of the judgment.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let audited: Vec<String> = sqlx::query_scalar(
        "SELECT concat(before_data, after_data) FROM audit_events WHERE action LIKE 'payroll.court_decision.%'",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(audited.len(), 4);
    assert!(audited.iter().all(|data| !data.contains(REFERENCE)));
    w.db.drop_database().await;
}

/// Whoever recorded the decision that lets a run take more prepared that run.
#[tokio::test]
async fn whoever_recorded_the_decision_never_approves_the_run_in_a_place() {
    let w = world().await;
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let admin = async || member_with_role(migrator, app, w.tenant, DefaultRole::HrAdmin).await;
    let (recorder, other) = (admin().await, admin().await);
    let run = run(&w).await;
    add(&w, run, &typed(&w, "TRAFFIC_FINE", ROOM + 1)).await;
    decide(&w, &recorder, None, Some(7_500)).await.unwrap();
    let id = send(&w, run).await.unwrap().approval_request_id.unwrap();
    let engine = w
        .module
        .attendance
        .approvals
        .clone()
        .with_stand_in_guard(Arc::new(payroll::stand_in::PreparersGuard));
    let seen = approvals::requests::get(&engine, &caller(&other), id)
        .await
        .unwrap();
    // The approver is told how many and how much (s538-1), and reads who beside the sent run.
    let facts = serde_json::to_value(&seen.request.facts).unwrap();
    assert_eq!(facts["above_half_count"], 1);
    assert_eq!(facts["above_half_total"], 1);
    let shown = payroll::sending::of_run(&w.module, &caller(&w.officer), run)
        .await
        .unwrap();
    assert!(shown.items.is_empty());
    let court = &shown.allowed_by_court[0];
    assert_eq!(court.employee.employee_code, "S1");
    assert_eq!(court.amount, Money::from_halalas(300_001));
    assert_eq!(court.over_by, Money::from_halalas(1));
    assert_eq!(court.decided_on, Some(day(12, 1)));
    assert!(!format!("{shown:?}{facts}").contains(REFERENCE));
    let decision = DecideForInput {
        decision: Decision::Approve,
        activation: seen.request.activation,
        reason: "Synthetic: the owner is travelling".into(),
    };
    let refused = decide_for(&engine, &caller(&recorder), &meta(), id, &decision)
        .await
        .unwrap_err();
    assert_eq!(refused.details[0].code, "PREPARED_THE_RUN");
    decide_for(&engine, &caller(&other), &meta(), id, &decision)
        .await
        .unwrap();
    w.db.drop_database().await;
}

#[tokio::test]
async fn money_paid_too_much_before_is_taken_back_with_written_consent_only() {
    let w = world().await;
    let run = run(&w).await;
    let future = RunEntryInput {
        consent_on: Some(day(12, 12)),
        ..typed(&w, "PRIOR_OVERPAYMENT", 10_000)
    };
    let error = payroll::runs::add_entry(&w.module, &caller(&w.hr), &meta(), run, &future)
        .await
        .unwrap_err();
    assert_eq!(error.details[0].code, "IN_THE_FUTURE");

    let entry = add(&w, run, &typed(&w, "PRIOR_OVERPAYMENT", 10_000)).await;
    let found = stops(&w, run).await;
    assert_eq!(found[0].code, PayrollSendingStopCode::ConsentMissing);
    assert_eq!(found[0].amount, Some(Money::from_halalas(10_000)));
    assert_eq!(found[0].entries[0].entry_id, entry.id);
    let expected = [
        ("run", "SENDING_STOPPED"),
        ("employee:S1", "CONSENT_MISSING"),
    ];
    assert_eq!(refusal(&send(&w, run).await.unwrap_err()), expected);

    let change = async |update: RunEntryUpdate| {
        payroll::runs::update_entry(&w.module, &caller(&w.hr), &meta(), run, entry.id, &update)
            .await
            .unwrap()
    };
    // The date changes no pay, so nothing has to be calculated again.
    let signed = change(RunEntryUpdate {
        expected_version: entry.version,
        consent_on: Some(day(12, 10)),
        ..RunEntryUpdate::default()
    })
    .await;
    assert_eq!(signed.consent_on, Some(day(12, 10)));
    assert!(stops(&w, run).await.is_empty());
    let now = payroll::runs::get(&w.module, &caller(&w.hr), run)
        .await
        .unwrap();
    assert!(!now.needs_recalculation);
    // He agreed to 100.00, not to 200.00.
    let other = change(RunEntryUpdate {
        expected_version: signed.version,
        amount: Some(Money::from_halalas(20_000)),
        ..RunEntryUpdate::default()
    })
    .await;
    assert_eq!(other.consent_on, None);
    calculate(&w, run).await;
    assert_eq!(refusal(&send(&w, run).await.unwrap_err()), expected);
    change(RunEntryUpdate {
        expected_version: other.version,
        consent_on: Some(day(12, 11)),
        ..RunEntryUpdate::default()
    })
    .await;
    assert_eq!(send(&w, run).await.unwrap().status, RunStatus::Reviewed);
    w.db.drop_database().await;
}

#[tokio::test]
async fn who_works_on_after_his_contract_is_not_left_without_pay() {
    let w = world().await;
    contract(&w, "X1", "2025-09-01", Some("2026-08-31")).await;
    let run = run(&w).await;
    let found = stops(&w, run).await;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].code, PayrollSendingStopCode::ContractEnded);
    assert_eq!(found[0].contract_ended_on, Some(day(8, 31)));
    assert!(found[0].article_37, "he is not a Saudi");
    assert!(found[0].amount.is_none() && found[0].entries.is_empty());
    assert_eq!(
        refusal(&send(&w, run).await.unwrap_err()),
        [
            ("run", "SENDING_STOPPED"),
            ("employee:X1", "CONTRACT_ENDED")
        ]
    );
    let check = payroll::month::check(&w.module, &caller(&w.officer), w.entity, "2026-11")
        .await
        .unwrap();
    let first = &check.items[0];
    assert_eq!(first.employee.employee_code, "X1");
    assert_eq!(first.reasons[0].code, "CONTRACT_ENDED");
    assert!(first.reasons[0].blocks_sending && first.reasons[0].article_37);

    // HR records the renewal: he is paid, and the run can go.
    contract(&w, "X1", "2026-09-01", Some("2027-08-31")).await;
    let error = send(&w, run).await.unwrap_err();
    assert_eq!(refusal(&error)[0], ("run", "INPUTS_CHANGED"));
    calculate(&w, run).await;
    let slip = payroll::payslips::get(&w.module, &caller(&w.hr), run, w.people["X1"])
        .await
        .unwrap();
    assert_eq!(slip.gross_amount, Money::from_halalas(600_000));
    assert_eq!(send(&w, run).await.unwrap().status, RunStatus::Reviewed);
    w.db.drop_database().await;
}

#[tokio::test]
async fn his_last_day_lets_the_run_go_too() {
    let w = world().await;
    contract(&w, "X1", "2025-09-01", Some("2026-08-31")).await;
    let run = run(&w).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE employees SET status = 'INACTIVE', end_date = DATE '2026-08-31' WHERE tenant_id = $1 AND id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.people["X1"])
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    calculate(&w, run).await;
    assert!(stops(&w, run).await.is_empty());
    assert_eq!(send(&w, run).await.unwrap().employee_count, 1);
    w.db.drop_database().await;
}

/// The day of the release: a calculated run is calculated again, a sent one is locked as it was approved.
#[tokio::test]
async fn a_run_of_the_release_before_is_calculated_again_or_locked_as_it_was_sent() {
    const BEFORE: &str =
        "UPDATE payroll_payslips SET facts = facts - 'deduction_limit' WHERE run_id = $1";
    const SENT: &str =
        "UPDATE payroll_runs SET status = 'REVIEWED', reviewed_at = now() WHERE id = $1";
    let w = world().await;
    let run = run(&w).await;
    add(&w, run, &typed(&w, "TRAFFIC_FINE", ROOM + 50_000)).await;
    as_owner(&w, run, &[BEFORE]).await;
    let shown = payroll::runs::get(&w.module, &caller(&w.hr), run)
        .await
        .unwrap();
    assert!(shown.needs_recalculation);
    assert_eq!(
        refusal(&send(&w, run).await.unwrap_err()),
        [("run", "ENTRIES_CHANGED")]
    );

    as_owner(&w, run, &[SENT]).await;
    let s1 = w.people["S1"];
    let sent = payroll::payslips::get(&w.module, &caller(&w.hr), run, s1)
        .await
        .unwrap();
    let locked = approve_and_lock(&w, run).await.unwrap();
    assert_eq!(locked.status, RunStatus::Locked);
    let paid = payroll::payslips::get(&w.module, &caller(&w.hr), run, s1)
        .await
        .unwrap();
    assert_eq!((paid.lines, paid.facts), (sent.lines, sent.facts));
    w.db.drop_database().await;
}
