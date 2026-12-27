//! T-0142 the employee side of a violation against a real PostgreSQL (TestDb): the charge notice
//! and the statement window (approve refused while it is open, allowed after a statement or after
//! the window), the decision acknowledgement, the case timeline without investigation notes, the
//! objection deadline edge (last day allowed, next day refused, an official holiday not counted),
//! who decides (never the employee, never the recorder), AMENDED never above the penalty, payroll
//! exclusion of a penalty under objection and the refund of money deducted above the decision,
//! the unanswered scan, and tenant isolation. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use approvals::Approvals;
use approvals::requests::{Decision, DecisionInput, RequestStatus};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use discipline::Discipline;
use discipline::case::{StatementInput, ViolationEventKind};
use discipline::objections::{
    ObjectionDecisionInput, ObjectionFilter, ObjectionInput, ObjectionOutcome, ObjectionStatus,
};
use discipline::violations::{DeductionStatus, ViolationInput, ViolationStatus};
use jobs::{Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, Money, PageRequest, TenantContext};
use payroll::Payroll;
use payroll::runs::PayrollRunInput;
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
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    leave::PERMISSIONS,
    attendance::PERMISSIONS,
    payroll::PERMISSIONS,
    custody::PERMISSIONS,
    discipline::PERMISSIONS,
]);

struct World {
    db: TestDb,
    tenant: TenantContext,
    clock: Arc<FakeClock>,
    discipline: Discipline,
    payroll: Payroll,
    /// The engine exactly as the api's `/v1/approvals/*` routes build it (cancel + decide guards).
    generic: Approvals,
    owner: Principal,
    /// Records the violations (so never decides their objections).
    hr: Principal,
    hr2: Principal,
    /// Linked to `senior`.
    staff: Principal,
    /// Linked to `junior`.
    staff2: Principal,
    entity: Uuid,
    senior: Uuid,
    junior: Uuid,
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

fn day(y: i32, m: u32, d: u32) -> CivilDate {
    CivilDate::from_ymd(y, m, d).unwrap()
}

fn code_of(error: &AppError) -> Option<&str> {
    error.details.first().map(|d| d.code.as_str())
}

async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let hr2 = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let staff = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("employee", DataScope::OwnSelf)],
    )
    .await;
    let staff2 = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("employee", DataScope::OwnSelf)],
    )
    .await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let t = *tenant.tenant_id.as_uuid();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة تجريبية', 'Synthetic Co') \
         RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    // The month is paid from live attendance: the confirmed sheet has its own tests (T-0149).
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) \
         VALUES ($1, 'payroll.attendance_source', 'string', '\"LIVE\"')",
    )
    .bind(t)
    .execute(&mut *tx)
    .await
    .unwrap();
    let mut ids = Vec::new();
    for (code, hire, basic) in [
        ("SAU11", "2020-01-01", 1_000_000i64),
        ("SAU12", "2025-06-01", 800_000),
    ] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', $3::date, $4) RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(hire)
        .bind(entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary) \
             VALUES ($1, $2, 'INDEFINITE', $3::date, 40, $4)",
        )
        .bind(t)
        .bind(id)
        .bind(hire)
        .bind(basic)
        .execute(&mut *tx)
        .await
        .unwrap();
        ids.push(id);
    }
    people::directory::seed_user_link(&mut tx, ids[0], staff.membership_id)
        .await
        .unwrap();
    people::directory::seed_user_link(&mut tx, ids[1], staff2.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // 2026-12-11 12:00 Riyadh.
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    let generic = Approvals::new(
        db.app_user().clone(),
        Arc::new(people::directory::PeopleDirectory),
        clock.clone(),
    )
    .with_cancel_guard(discipline::cancel_guard())
    .with_decide_guard(discipline::decide_guard(clock.clone()));
    World {
        discipline: Discipline::new(db.app_user().clone(), clock.clone()),
        payroll: Payroll::new(
            db.app_user().clone(),
            clock.clone(),
            Arc::new(leave::calendar::LeaveCalendar),
            None,
        ),
        generic,
        clock,
        db,
        tenant,
        owner,
        hr,
        hr2,
        staff,
        staff2,
        entity,
        senior: ids[0],
        junior: ids[1],
    }
}

async fn drain(w: &World) {
    let mut registry = JobRegistry::new();
    registry
        .register_job(
            payroll::decision::DECISION_JOB,
            payroll::decision::DecisionHandler,
            jobs::JobOptions::default(),
        )
        .unwrap();
    registry
        .register_job(
            discipline::decision::DECISION_JOB,
            discipline::decision::DecisionHandler,
            jobs::JobOptions::default(),
        )
        .unwrap();
    for kind in [
        payroll::decision::DECISION_JOB,
        discipline::decision::DECISION_JOB,
    ] {
        for event in [
            approvals::REQUEST_APPROVED,
            approvals::REQUEST_REJECTED,
            approvals::REQUEST_CANCELLED,
        ] {
            registry
                .subscribe(event, kind.clone(), Retry::UpTo(3))
                .unwrap();
        }
    }
    let worker = Worker::new(
        w.db.app_worker().clone(),
        registry,
        WorkerConfig::new("employee-side-test"),
    )
    .unwrap();
    for _ in 0..30 {
        if worker.run_once().await.unwrap() == 0 {
            break;
        }
    }
}

/// Tries each decider on each step of `request` until it leaves IN_APPROVAL; returns the first
/// error of the last step nobody could decide (None = decided).
async fn decide_all(
    engine: &Approvals,
    w: &World,
    request: Uuid,
    decision: Decision,
) -> Option<AppError> {
    for _ in 0..4 {
        let detail = approvals::requests::get(engine, &caller(&w.owner), request)
            .await
            .unwrap();
        if detail.request.status != RequestStatus::InApproval {
            return None;
        }
        let mut last = None;
        let mut decided = false;
        for principal in [&w.hr2, &w.owner, &w.hr] {
            match approvals::requests::decide(
                engine,
                &caller(principal),
                &meta(),
                request,
                &DecisionInput {
                    decision,
                    activation: detail.request.activation,
                    comment: None,
                },
            )
            .await
            {
                Ok(_) => {
                    decided = true;
                    break;
                }
                Err(error) => {
                    if code_of(&error).is_some() {
                        last = Some(error);
                    }
                }
            }
        }
        if !decided {
            return last;
        }
    }
    None
}

fn violation(employee: Uuid, code: &str, occurred: CivilDate) -> ViolationInput {
    ViolationInput {
        employee_id: employee,
        violation_code: code.into(),
        occurred_on: occurred,
        discovered_on: None,
        investigation_notes: "SECRET-NOTES synthetic investigation.".into(),
    }
}

/// Records a violation (hr) and gets it approved: the employee answers first when he has a user.
async fn approved(w: &World, employee: Uuid, code: &str, occurred: CivilDate) -> Uuid {
    let recorded = discipline::violations::record(
        &w.discipline,
        &caller(&w.hr),
        &meta(),
        &violation(employee, code, occurred),
    )
    .await
    .unwrap();
    let who = if employee == w.senior {
        &w.staff
    } else {
        &w.staff2
    };
    discipline::case::submit_statement(
        &w.discipline,
        &caller(who),
        &meta(),
        recorded.id,
        &StatementInput {
            text: "Synthetic statement.".into(),
        },
    )
    .await
    .unwrap();
    assert!(
        decide_all(
            &w.generic,
            w,
            recorded.approval_request_id.unwrap(),
            Decision::Approve
        )
        .await
        .is_none()
    );
    drain(w).await;
    recorded.id
}

/// Pins the notification instant of an approved violation.
async fn notified_at(w: &World, id: Uuid, at: &str) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE discipline_violations SET notified_at = $3::timestamptz, decided_at = $3::timestamptz \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(id)
    .bind(at)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn kinds_for(w: &World, membership: Uuid) -> Vec<String> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let kinds: Vec<String> = sqlx::query_scalar(
        "SELECT kind FROM notifications WHERE tenant_id = $1 AND recipient_membership_id = $2 ORDER BY created_at",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(membership)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    kinds
}

async fn payslip(w: &World, run: Uuid, employee: Uuid) -> (serde_json::Value, serde_json::Value) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let row: (serde_json::Value, serde_json::Value) = sqlx::query_as(
        "SELECT lines, facts FROM payroll_payslips WHERE tenant_id = $1 AND run_id = $2 AND employee_id = $3",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(run)
    .bind(employee)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    row
}

fn line(lines: &serde_json::Value, code: &str) -> Option<i64> {
    lines
        .as_array()
        .unwrap()
        .iter()
        .filter(|l| l["code"] == code)
        .map(|l| l["amount"].as_i64().unwrap())
        .reduce(|a, b| a + b)
}

async fn lock_run(w: &World, run: Uuid) {
    approve_run(w, run).await;
    payroll::runs::lock(&w.payroll, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
}

/// Reviews `run` and gets it approved (not locked).
async fn approve_run(w: &World, run: Uuid) {
    let hr = caller(&w.hr);
    let reviewed = payroll::runs::review(&w.payroll, &hr, &meta(), run)
        .await
        .unwrap();
    let request = reviewed.approval_request_id.unwrap();
    for _ in 0..4 {
        let detail =
            approvals::requests::get(&w.payroll.attendance.approvals, &caller(&w.owner), request)
                .await
                .unwrap();
        if detail.request.status != RequestStatus::InApproval {
            break;
        }
        for principal in [&w.owner, &w.hr2] {
            if approvals::requests::decide(
                &w.payroll.attendance.approvals,
                &caller(principal),
                &meta(),
                request,
                &DecisionInput {
                    decision: Decision::Approve,
                    activation: detail.request.activation,
                    comment: None,
                },
            )
            .await
            .is_ok()
            {
                break;
            }
        }
    }
    drain(w).await;
}

/// T-0140 (violations review): a run calculated BEFORE an objection was filed — or before it was
/// accepted / amended — is refused at lock with a stable code naming the employee, goes back to
/// CALCULATED, and locks after a recalculation with the right amount.
#[tokio::test]
async fn a_lock_after_an_objection_changed_is_refused_until_recalculated() {
    let w = world().await;
    let hr = caller(&w.hr);
    let decision = |outcome| ObjectionDecisionInput {
        outcome,
        amended_amount: None,
        reason: "Synthetic answer.".into(),
    };
    let month_run = |month: &'static str| PayrollRunInput {
        legal_entity_id: w.entity,
        month: month.to_owned(),
    };
    let refused_codes = |error: &AppError| -> Vec<(String, String)> {
        error
            .details
            .iter()
            .map(|d| (d.field.clone(), d.code.clone()))
            .collect()
    };

    // Case 1: the objection is FILED after the calculation.
    let penalty = approved(&w, w.senior, "absence_day", day(2026, 12, 1)).await;
    let december = create_run(&w.payroll, &hr, &meta(), &month_run("2026-12"))
        .await
        .unwrap();
    payroll::runs::calculate_run(&w.payroll, &hr, &meta(), december.id)
        .await
        .unwrap();
    let (lines, _) = payslip(&w, december.id, w.senior).await;
    assert!(line(&lines, "DISCIPLINARY_DEDUCTION").is_some());
    approve_run(&w, december.id).await;
    let objection = discipline::objections::file(
        &w.discipline,
        &caller(&w.staff),
        &meta(),
        penalty,
        &ObjectionInput {
            text: "Filed after the calculation (synthetic).".into(),
        },
    )
    .await
    .unwrap();
    let error = payroll::runs::lock(&w.payroll, &hr, &meta(), december.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(
        refused_codes(&error),
        [
            ("run".to_owned(), "INPUTS_CHANGED".to_owned()),
            ("employee:SAU11".to_owned(), "PENALTY_CHANGED".to_owned()),
        ]
    );
    let reopened = payroll::runs::get(&w.payroll, &hr, december.id)
        .await
        .unwrap();
    assert_eq!(reopened.status, payroll::runs::RunStatus::Calculated);
    // T-0168: it cannot be sent again as it is; its totals are out of date.
    assert!(reopened.needs_recalculation);
    let error = payroll::runs::review(&w.payroll, &hr, &meta(), december.id)
        .await
        .unwrap_err();
    assert_eq!(
        refused_codes(&error),
        [("run".to_owned(), "ENTRIES_CHANGED".to_owned())]
    );
    // Nothing was deducted by the refused lock.
    let held = discipline::violations::get(&w.discipline, &hr, penalty)
        .await
        .unwrap();
    assert_ne!(held.deduction_status, DeductionStatus::Deducted);

    // Case 2: the objection is ACCEPTED between the (re)calculation and the lock.
    payroll::runs::calculate_run(&w.payroll, &hr, &meta(), december.id)
        .await
        .unwrap();
    let (lines, facts) = payslip(&w, december.id, w.senior).await;
    assert_eq!(line(&lines, "DISCIPLINARY_DEDUCTION"), None);
    assert!(
        facts["carried_forward"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["reason"] == "OBJECTION_PENDING")
    );
    approve_run(&w, december.id).await;
    discipline::objections::decide(
        &w.discipline,
        &caller(&w.hr2),
        &meta(),
        objection.id,
        &decision(ObjectionOutcome::Accepted),
    )
    .await
    .unwrap();
    let error = payroll::runs::lock(&w.payroll, &hr, &meta(), december.id)
        .await
        .unwrap_err();
    assert_eq!(
        refused_codes(&error),
        [
            ("run".to_owned(), "INPUTS_CHANGED".to_owned()),
            ("employee:SAU11".to_owned(), "PENALTY_CHANGED".to_owned()),
        ]
    );
    // Recalculated and sent again: the lock goes through and the voided penalty is never taken.
    payroll::runs::calculate_run(&w.payroll, &hr, &meta(), december.id)
        .await
        .unwrap();
    lock_run(&w, december.id).await;
    let (lines, _) = payslip(&w, december.id, w.senior).await;
    assert_eq!(line(&lines, "DISCIPLINARY_DEDUCTION"), None);
    w.db.drop_database().await;
}

#[tokio::test]
async fn statement_window_notice_acknowledgement_and_timeline() {
    let w = world().await;
    let (hr, staff, staff2) = (caller(&w.hr), caller(&w.staff), caller(&w.staff2));

    // The charge: recorded today (11 Dec) → statement window until 16 Dec (default 5 days); the
    // employee is notified in-app (kind + ids only).
    let recorded = discipline::violations::record(
        &w.discipline,
        &hr,
        &meta(),
        &violation(w.senior, "late_15_no_impact", day(2026, 12, 10)),
    )
    .await
    .unwrap();
    assert_eq!(recorded.statement_due_on, Some(day(2026, 12, 16)));
    // Art. 69 (R-DP-04): imposed at most 30 days after the investigation ends.
    assert_eq!(recorded.decision_due_on, Some(day(2027, 1, 15)));
    assert_eq!(recorded.statement, None);
    assert_eq!(
        kinds_for(&w, w.staff.membership_id).await,
        vec!["VIOLATION_RECORDED".to_owned()]
    );

    // Silent employee, window open: approve refused on the api's engine; reject stays possible
    // (tested on another violation below).
    let error = decide_all(
        &w.generic,
        &w,
        recorded.approval_request_id.unwrap(),
        Decision::Approve,
    )
    .await
    .expect("refused");
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(
        code_of(&error),
        Some(discipline::case::STATEMENT_WINDOW_OPEN)
    );

    // Only his own: the other employee gets 404 on every employee path.
    for result in [
        discipline::case::get_own(&w.discipline, &staff2, recorded.id)
            .await
            .map(|_| ()),
        discipline::case::submit_statement(
            &w.discipline,
            &staff2,
            &meta(),
            recorded.id,
            &StatementInput { text: "x".into() },
        )
        .await
        .map(|_| ()),
        discipline::case::timeline_own(&w.discipline, &staff2, recorded.id)
            .await
            .map(|_| ()),
        discipline::case::acknowledge(&w.discipline, &staff2, &meta(), recorded.id)
            .await
            .map(|_| ()),
    ] {
        assert_eq!(result.unwrap_err().code, ErrorCode::NotFound);
    }
    // He reads his own (no investigation notes in the employee view); empty text refused.
    let own = discipline::case::get_own(&w.discipline, &staff, recorded.id)
        .await
        .unwrap();
    assert_eq!(own.statement_due_on, Some(day(2026, 12, 16)));
    assert!(
        !serde_json::to_string(&own)
            .unwrap()
            .contains("SECRET-NOTES")
    );
    let error = discipline::case::submit_statement(
        &w.discipline,
        &staff,
        &meta(),
        recorded.id,
        &StatementInput { text: "  ".into() },
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    // Acknowledge before a decision: 409.
    let error = discipline::case::acknowledge(&w.discipline, &staff, &meta(), recorded.id)
        .await
        .unwrap_err();
    assert_eq!(code_of(&error), Some("NOT_APPROVED"));

    // The statement, once; the decider sees it; now approval goes through.
    let answered = discipline::case::submit_statement(
        &w.discipline,
        &staff,
        &meta(),
        recorded.id,
        &StatementInput {
            text: "I was stuck in traffic (synthetic).".into(),
        },
    )
    .await
    .unwrap();
    assert!(answered.statement_submitted_at.is_some());
    let error = discipline::case::submit_statement(
        &w.discipline,
        &staff,
        &meta(),
        recorded.id,
        &StatementInput {
            text: "again".into(),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(code_of(&error), Some("STATEMENT_ALREADY_SUBMITTED"));
    let seen = discipline::violations::get(&w.discipline, &hr, recorded.id)
        .await
        .unwrap();
    assert_eq!(
        seen.statement.as_deref(),
        Some("I was stuck in traffic (synthetic).")
    );
    assert!(
        decide_all(
            &w.generic,
            &w,
            recorded.approval_request_id.unwrap(),
            Decision::Approve
        )
        .await
        .is_none()
    );
    drain(&w).await;
    // The decision job stamps the real time; pin the notification to today (11 Dec).
    notified_at(&w, recorded.id, "2026-12-11T09:00:00Z").await;
    let decided = discipline::case::get_own(&w.discipline, &staff, recorded.id)
        .await
        .unwrap();
    assert_eq!(decided.status, ViolationStatus::Approved);
    assert!(decided.notified_at.is_some());
    assert_eq!(
        audited_decisions(&w, "discipline.violation.decide", recorded.id).await,
        ["APPROVED"]
    );
    // Notified today (11 Dec, no holidays in the window) → last objection day 10 Jan 2027.
    assert_eq!(decided.objection_deadline, Some(day(2027, 1, 10)));
    // Statement after the decision: 409.
    let error = discipline::case::submit_statement(
        &w.discipline,
        &staff,
        &meta(),
        recorded.id,
        &StatementInput {
            text: "late".into(),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(code_of(&error), Some("VIOLATION_NOT_PENDING"));

    // Acknowledge (idempotent).
    let read = discipline::case::acknowledge(&w.discipline, &staff, &meta(), recorded.id)
        .await
        .unwrap();
    let at = read.acknowledged_at.unwrap();
    let again = discipline::case::acknowledge(&w.discipline, &staff, &meta(), recorded.id)
        .await
        .unwrap();
    assert_eq!(again.acknowledged_at, Some(at));

    // Timeline: same events for HR and for him; never the investigation notes.
    let mine = discipline::case::timeline_own(&w.discipline, &staff, recorded.id)
        .await
        .unwrap();
    let theirs = discipline::case::timeline(&w.discipline, &hr, recorded.id)
        .await
        .unwrap();
    assert_eq!(mine, theirs);
    let recorded_event = mine
        .events
        .iter()
        .find(|e| e.kind == ViolationEventKind::Recorded)
        .unwrap();
    assert_eq!(
        recorded_event.actor_membership_id,
        Some(w.hr.membership_id),
        "the recorder"
    );
    assert!(
        mine.events
            .iter()
            .any(|e| e.kind == ViolationEventKind::StatementSubmitted
                && e.actor_membership_id == Some(w.staff.membership_id))
    );
    let kinds: Vec<ViolationEventKind> = mine.events.iter().map(|e| e.kind).collect();
    for kind in [
        ViolationEventKind::Recorded,
        ViolationEventKind::ChargeNotified,
        ViolationEventKind::StatementSubmitted,
        ViolationEventKind::Decided,
        ViolationEventKind::DecisionNotified,
        ViolationEventKind::Acknowledged,
    ] {
        assert!(kinds.contains(&kind), "{kind:?}");
    }
    assert!(
        mine.events
            .windows(2)
            .all(|p| p[0].at.as_datetime() <= p[1].at.as_datetime())
    );
    assert!(
        !serde_json::to_string(&mine)
            .unwrap()
            .contains("SECRET-NOTES")
    );
    // The employee role cannot read the HR timeline of his own case without the record right.
    assert_eq!(
        discipline::case::timeline(&w.discipline, &staff, recorded.id)
            .await
            .unwrap_err()
            .code,
        ErrorCode::Forbidden
    );

    // A silent employee does not block forever: after the window (17 Dec) approval works; a
    // rejection is possible at any time.
    let silent = discipline::violations::record(
        &w.discipline,
        &hr,
        &meta(),
        &violation(w.junior, "late_15_no_impact", day(2026, 12, 10)),
    )
    .await
    .unwrap();
    let too_late = discipline::violations::record(
        &w.discipline,
        &hr,
        &meta(),
        &violation(w.junior, "late_15_no_impact", day(2026, 12, 8)),
    )
    .await
    .unwrap();
    let rejected = discipline::violations::record(
        &w.discipline,
        &hr,
        &meta(),
        &violation(w.junior, "absence_day", day(2026, 12, 9)),
    )
    .await
    .unwrap();
    assert!(
        decide_all(
            &w.generic,
            &w,
            rejected.approval_request_id.unwrap(),
            Decision::Reject
        )
        .await
        .is_none()
    );
    // The last window day (16 Dec) is still refused …
    w.clock
        .set(Utc.with_ymd_and_hms(2026, 12, 16, 18, 0, 0).unwrap());
    assert!(
        decide_all(
            &w.generic,
            &w,
            silent.approval_request_id.unwrap(),
            Decision::Approve
        )
        .await
        .is_some()
    );
    // … the next day it is not.
    w.clock
        .set(Utc.with_ymd_and_hms(2026, 12, 16, 21, 30, 0).unwrap());
    assert!(
        decide_all(
            &w.generic,
            &w,
            silent.approval_request_id.unwrap(),
            Decision::Approve
        )
        .await
        .is_none()
    );
    // After the Art. 69 limit (last day 15 Jan 2027, Riyadh): approval refused, stable code.
    w.clock
        .set(Utc.with_ymd_and_hms(2027, 1, 15, 21, 30, 0).unwrap());
    let error = decide_all(
        &w.generic,
        &w,
        too_late.approval_request_id.unwrap(),
        Decision::Approve,
    )
    .await
    .expect("refused");
    assert_eq!(code_of(&error), Some(discipline::case::DECISION_TOO_LATE));
    w.db.drop_database().await;
}

#[tokio::test]
async fn objection_deadline_deciders_payroll_and_refund() {
    let w = world().await;
    let (hr, hr2, owner, staff, staff2) = (
        caller(&w.hr),
        caller(&w.hr2),
        caller(&w.owner),
        caller(&w.staff),
        caller(&w.staff2),
    );
    let page = PageRequest::new(None, None).unwrap();
    let text = |t: &str| ObjectionInput { text: t.into() };

    // Two absence penalties of the senior (each half a day's wage, 16 667 halalas).
    let first = approved(&w, w.senior, "absence_day", day(2026, 12, 1)).await;
    let second = approved(&w, w.senior, "late_15_no_impact", day(2026, 12, 2)).await;
    let third = approved(&w, w.senior, "absence_day", day(2026, 12, 3)).await;
    let first_amount = discipline::violations::get(&w.discipline, &hr, first)
        .await
        .unwrap()
        .deduction_amount
        .halalas();
    assert!(first_amount > 0);

    // --- the deadline edge (today = 11 Dec 2026) ----------------------------------------------
    // Notified 10 Nov → last day 10 Dec: refused, stable code.
    notified_at(&w, second, "2026-11-10T09:00:00Z").await;
    let error = discipline::objections::file(&w.discipline, &staff, &meta(), second, &text("late"))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(error.details[0].field, "objection_deadline".to_owned());
    assert_eq!(
        code_of(&error),
        Some(discipline::objections::OBJECTION_DEADLINE_PASSED)
    );
    // An official holiday inside the window is not counted → last day 11 Dec: allowed.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO leave_holidays (tenant_id, holiday_date, code, name_ar, name_en) \
         VALUES ($1, DATE '2026-11-20', 'SYNTHETIC_DAY', 'يوم تجريبي', 'Synthetic day')",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let on_last_day = discipline::objections::file(
        &w.discipline,
        &staff,
        &meta(),
        second,
        &text("I object (synthetic)."),
    )
    .await
    .unwrap();
    assert_eq!(on_last_day.objection_deadline, day(2026, 12, 11));
    assert_eq!(on_last_day.answer_due_on, day(2026, 12, 26));
    assert_eq!(on_last_day.status, ObjectionStatus::Submitted);
    // One per violation.
    let error =
        discipline::objections::file(&w.discipline, &staff, &meta(), second, &text("again"))
            .await
            .unwrap_err();
    assert_eq!(code_of(&error), Some("OBJECTION_EXISTS"));
    // Never on another employee's violation.
    let error = discipline::objections::file(&w.discipline, &staff2, &meta(), first, &text("x"))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    // The deciders are told (kind + date, no text); the employee withdraws while open.
    assert!(
        kinds_for(&w, w.hr2.membership_id)
            .await
            .contains(&"OBJECTION_SUBMITTED".to_owned())
    );
    assert!(
        !kinds_for(&w, w.hr.membership_id)
            .await
            .contains(&"OBJECTION_SUBMITTED".to_owned()),
        "the recorder is not asked to decide"
    );
    let withdrawn = discipline::objections::withdraw(&w.discipline, &staff, &meta(), second)
        .await
        .unwrap();
    assert_eq!(withdrawn.status, ObjectionStatus::Withdrawn);
    let error = discipline::objections::withdraw(&w.discipline, &staff, &meta(), second)
        .await
        .unwrap_err();
    assert_eq!(code_of(&error), Some("OBJECTION_NOT_OPEN"));

    // --- payroll: the open objection keeps the third penalty out of a NEW calculation ----------
    notified_at(&w, third, "2026-12-05T09:00:00Z").await;
    let open = discipline::objections::file(
        &w.discipline,
        &staff,
        &meta(),
        third,
        &text("The day was approved leave (synthetic)."),
    )
    .await
    .unwrap();
    let held = discipline::violations::get(&w.discipline, &hr, third)
        .await
        .unwrap();
    assert_eq!(held.deduction_status, DeductionStatus::OnHold);
    assert_eq!(held.objection_status, Some(ObjectionStatus::Submitted));
    let december = create_run(
        &w.payroll,
        &hr,
        &meta(),
        &PayrollRunInput {
            legal_entity_id: w.entity,
            month: "2026-12".to_owned(),
        },
    )
    .await
    .unwrap();
    payroll::runs::calculate_run(&w.payroll, &hr, &meta(), december.id)
        .await
        .unwrap();
    let (lines, facts) = payslip(&w, december.id, w.senior).await;
    // Only the first penalty is deducted; the third is carried with its reason.
    assert_eq!(line(&lines, "DISCIPLINARY_DEDUCTION"), Some(first_amount));
    let carried = facts["carried_forward"].as_array().unwrap();
    assert!(
        carried
            .iter()
            .any(|c| c["reason"] == "OBJECTION_PENDING" && c["code"] == "DISCIPLINARY_DEDUCTION")
    );

    // --- who decides ----------------------------------------------------------------------------
    let decision = |outcome, amount: Option<i64>| ObjectionDecisionInput {
        outcome,
        amended_amount: amount.map(Money::from_halalas),
        reason: "Synthetic answer.".into(),
    };
    // The recorder (hr) never decides it.
    let error = discipline::objections::decide(
        &w.discipline,
        &hr,
        &meta(),
        open.id,
        &decision(ObjectionOutcome::Rejected, None),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    assert_eq!(
        code_of(&error),
        Some(discipline::objections::RECORDER_CANNOT_DECIDE)
    );
    // The employee role holds no decide permission.
    let error = discipline::objections::decide(
        &w.discipline,
        &staff,
        &meta(),
        open.id,
        &decision(ObjectionOutcome::Accepted, None),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    // An HR administrator who IS the employee concerned never decides his own objection.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    people::directory::seed_user_link(&mut tx, w.junior, w.hr2.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let juniors = approved_by_owner_linked(&w, w.junior).await;
    let own_objection =
        discipline::objections::file(&w.discipline, &hr2, &meta(), juniors, &text("Mine."))
            .await
            .unwrap();
    let error = discipline::objections::decide(
        &w.discipline,
        &hr2,
        &meta(),
        own_objection.id,
        &decision(ObjectionOutcome::Accepted, None),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    assert_eq!(
        code_of(&error),
        Some(discipline::objections::OWN_OBJECTION_DECISION)
    );
    // Never increased.
    let error = discipline::objections::decide(
        &w.discipline,
        &owner,
        &meta(),
        open.id,
        &decision(
            ObjectionOutcome::Amended,
            Some(held.deduction_amount.halalas() + 1),
        ),
    )
    .await
    .unwrap_err();
    assert_eq!(code_of(&error), Some("NOT_REDUCED"));
    // Amended by the owner: the penalty takes less; it is picked up again by a recalculation.
    let amended_to = held.deduction_amount.halalas() / 2;
    let amended = discipline::objections::decide(
        &w.discipline,
        &owner,
        &meta(),
        open.id,
        &decision(ObjectionOutcome::Amended, Some(amended_to)),
    )
    .await
    .unwrap();
    assert_eq!(amended.status, ObjectionStatus::Amended);
    assert_eq!(
        amended.amended_amount,
        Some(Money::from_halalas(amended_to))
    );
    assert!(
        kinds_for(&w, w.staff.membership_id)
            .await
            .contains(&"OBJECTION_DECIDED".to_owned())
    );
    let error = discipline::objections::decide(
        &w.discipline,
        &owner,
        &meta(),
        open.id,
        &decision(ObjectionOutcome::Rejected, None),
    )
    .await
    .unwrap_err();
    assert_eq!(code_of(&error), Some("OBJECTION_NOT_OPEN"));
    payroll::runs::calculate_run(&w.payroll, &hr, &meta(), december.id)
        .await
        .unwrap();
    let (lines, _) = payslip(&w, december.id, w.senior).await;
    assert_eq!(
        line(&lines, "DISCIPLINARY_DEDUCTION"),
        Some(first_amount + amended_to)
    );
    lock_run(&w, december.id).await;
    let after = discipline::violations::get(&w.discipline, &hr, third)
        .await
        .unwrap();
    assert_eq!(after.effective_amount.halalas(), amended_to);
    assert_eq!(after.deduction_status, DeductionStatus::Deducted);

    // --- refund: the first penalty was deducted, then its objection is ACCEPTED ----------------
    // (Deducted rows never change: the first penalty keeps the real notification time of its
    // approval, which is after the fake today, so it is inside the window.)
    let late = discipline::objections::file(
        &w.discipline,
        &staff,
        &meta(),
        first,
        &text("I was on a mission (synthetic)."),
    )
    .await
    .unwrap();
    let accepted = discipline::objections::decide(
        &w.discipline,
        &hr2,
        &meta(),
        late.id,
        &decision(ObjectionOutcome::Accepted, None),
    )
    .await
    .unwrap();
    assert_eq!(accepted.refund_due.halalas(), first_amount);
    // The next run pays it back as a visible line; its manual lock confirms it.
    w.clock
        .set(Utc.with_ymd_and_hms(2027, 1, 20, 9, 0, 0).unwrap());
    let january = create_run(
        &w.payroll,
        &hr,
        &meta(),
        &PayrollRunInput {
            legal_entity_id: w.entity,
            month: "2027-01".to_owned(),
        },
    )
    .await
    .unwrap();
    payroll::runs::calculate_run(&w.payroll, &hr, &meta(), january.id)
        .await
        .unwrap();
    let (lines, _) = payslip(&w, january.id, w.senior).await;
    assert_eq!(line(&lines, "DISCIPLINARY_REFUND"), Some(first_amount));
    assert_eq!(line(&lines, "DISCIPLINARY_DEDUCTION"), None);
    lock_run(&w, january.id).await;
    let refunded = discipline::objections::get(&w.discipline, &hr, late.id)
        .await
        .unwrap();
    assert_eq!(refunded.refund_due.halalas(), 0);
    assert_eq!(refunded.refunded_amount.halalas(), first_amount);

    // An accepted objection no longer counts for recurrence (the first absence is voided): a new
    // absence is a 1st occurrence again… only the third (AMENDED, still a penalty) counts.
    let preview = discipline::violations::preview(
        &w.discipline,
        &hr,
        &discipline::violations::PenaltyPreviewInput {
            employee_id: w.senior,
            violation_code: "absence_day".into(),
            occurred_on: day(2027, 1, 19),
        },
    )
    .await
    .unwrap();
    assert_eq!(preview.prior_count, 1);

    // HR lists: overdue filter, company-wide read; the employee role may not list.
    let all = discipline::objections::list(&w.discipline, &hr, ObjectionFilter::default(), &page)
        .await
        .unwrap();
    assert!(all.items.len() >= 3);
    assert_eq!(
        discipline::objections::list(&w.discipline, &staff, ObjectionFilter::default(), &page)
            .await
            .unwrap_err()
            .code,
        ErrorCode::Forbidden
    );
    w.db.drop_database().await;
}

/// An approved money penalty of `employee` recorded by `hr` (decided without a statement, after
/// the window), notified today.
async fn approved_by_owner_linked(w: &World, employee: Uuid) -> Uuid {
    let recorded = discipline::violations::record(
        &w.discipline,
        &caller(&w.hr),
        &meta(),
        &violation(employee, "absence_day", day(2026, 12, 8)),
    )
    .await
    .unwrap();
    let later = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 20, 9, 0, 0).unwrap(),
    ));
    let engine = Approvals::new(
        w.db.app_user().clone(),
        Arc::new(people::directory::PeopleDirectory),
        w.clock.clone(),
    )
    .with_decide_guard(discipline::decide_guard(later));
    assert!(
        decide_all(
            &engine,
            w,
            recorded.approval_request_id.unwrap(),
            Decision::Approve
        )
        .await
        .is_none()
    );
    drain(w).await;
    recorded.id
}

#[tokio::test]
async fn unanswered_scan_and_tenant_isolation() {
    let w = world().await;
    let staff = caller(&w.staff);
    let first = approved(&w, w.senior, "absence_day", day(2026, 12, 1)).await;
    let objection = discipline::objections::file(
        &w.discipline,
        &staff,
        &meta(),
        first,
        &ObjectionInput {
            text: "Synthetic objection.".into(),
        },
    )
    .await
    .unwrap();
    // Answer due 26 Dec; the scan on the 26th does nothing, on the 27th it marks it once.
    for (at, marked) in [
        (Utc.with_ymd_and_hms(2026, 12, 26, 9, 0, 0).unwrap(), 0),
        (Utc.with_ymd_and_hms(2026, 12, 27, 9, 0, 0).unwrap(), 1),
        (Utc.with_ymd_and_hms(2026, 12, 28, 9, 0, 0).unwrap(), 0),
    ] {
        let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
        assert_eq!(
            discipline::objections::scan_unanswered(&mut tx, at)
                .await
                .unwrap(),
            marked
        );
        tx.commit().await.unwrap();
    }
    w.clock
        .set(Utc.with_ymd_and_hms(2026, 12, 28, 9, 0, 0).unwrap());
    let overdue = discipline::objections::get(&w.discipline, &caller(&w.hr), objection.id)
        .await
        .unwrap();
    // Never decided automatically.
    assert_eq!(overdue.status, ObjectionStatus::Submitted);
    assert!(overdue.overdue && overdue.unanswered_at.is_some());
    assert!(
        kinds_for(&w, w.hr2.membership_id)
            .await
            .contains(&"OBJECTION_UNANSWERED".to_owned())
    );
    assert!(
        kinds_for(&w, w.staff.membership_id)
            .await
            .contains(&"OBJECTION_UNANSWERED".to_owned())
    );
    let page = PageRequest::new(None, None).unwrap();
    let only_overdue = discipline::objections::list(
        &w.discipline,
        &caller(&w.hr),
        ObjectionFilter {
            overdue: true,
            ..ObjectionFilter::default()
        },
        &page,
    )
    .await
    .unwrap();
    assert_eq!(only_overdue.items.len(), 1);

    // Another company sees none of it: RLS on both tables, and its owner gets 404s.
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let other_owner =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    let mut tx = w.db.app_user().begin_tenant(&other).await.unwrap();
    for table in [
        "SELECT count(*) FROM discipline_objections",
        "SELECT count(*) FROM discipline_violation_responses",
    ] {
        let visible: i64 = sqlx::query_scalar(table).fetch_one(&mut *tx).await.unwrap();
        assert_eq!(visible, 0, "{table}");
    }
    tx.commit().await.unwrap();
    let outsider = caller(&other_owner);
    assert_eq!(
        discipline::objections::get(&w.discipline, &outsider, objection.id)
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    assert_eq!(
        discipline::case::timeline(&w.discipline, &outsider, first)
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    assert_eq!(
        discipline::objections::decide(
            &w.discipline,
            &outsider,
            &meta(),
            objection.id,
            &ObjectionDecisionInput {
                outcome: ObjectionOutcome::Accepted,
                amended_amount: None,
                reason: "x".into(),
            },
        )
        .await
        .unwrap_err()
        .code,
        ErrorCode::NotFound
    );
    // Written once at the database too: a filed text never changes.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let changed = sqlx::query(
        "UPDATE discipline_objections SET status = 'SUBMITTED', unanswered_at = NULL WHERE id = $1",
    )
    .bind(objection.id)
    .execute(&mut *tx)
    .await;
    assert!(changed.is_err());
    // Close the failed transaction before the database is dropped (an open one blocks the drop).
    tx.rollback().await.unwrap();
    w.db.drop_database().await;
}

/// The statuses the decision job wrote to the audit log for `action` on a record, oldest first (T-0223).
async fn audited_decisions(w: &World, action: &str, id: Uuid) -> Vec<String> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let statuses = sqlx::query_scalar(
        "SELECT after_data ->> 'status' FROM audit_events WHERE tenant_id = $1 AND action = $2 AND entity_id = $3 \
         AND actor_kind = 'SYSTEM' ORDER BY occurred_at",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(action)
    .bind(id)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    statuses
}
