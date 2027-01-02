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
use approvals::audience::Audience;
use approvals::requests::{Decision, DecisionInput, RequestStatus};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use discipline::Discipline;
use discipline::case::{StatementInput, ViolationEventKind};
use discipline::categories::{self, ViolationCategoryInput, ViolationCategoryUpdate};
use discipline::exemptions::{TakenMoney, ViolationExemption, ViolationExemptionInput};
use discipline::log::{
    ViolationLogCounts, ViolationLogFilter, ViolationLogOrder, ViolationLogPage,
    ViolationLogPosition, ViolationLogSort, ViolationLogState, ViolationTelling,
};
use discipline::objections::{
    ObjectionDecisionInput, ObjectionFilter, ObjectionInput, ObjectionOutcome, ObjectionStatus,
};
use discipline::reports::{
    self, ViolationReportFilter, ViolationReportInput, ViolationReportStatus, ViolationReportUpdate,
};
use discipline::rules::{Penalty, PenaltyKind};
use discipline::severities::{
    self, ViolationSeverity, ViolationSeverityLevelInput, ViolationSeverityLevelUpdate,
};
use discipline::types::{
    self, ViolationRuleSource, ViolationType, ViolationTypeActiveInput, ViolationTypeInput,
    ViolationTypeResetInput, ViolationTypeUpdate,
};
use discipline::violations::{DeductionStatus, ViolationInput, ViolationStatus};
use files::{FileAction, FileOwner};
use jobs::{Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, Money, PageRequest, TenantContext};
use payroll::Payroll;
use payroll::runs::PayrollRunInput;
use people::groups::uses::GroupUseSource;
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
    audit::PERMISSIONS,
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

fn high() -> ViolationSeverity {
    ViolationSeverity::new("HIGH")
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
        discipline: Discipline::new(db.app_user().clone(), clock.clone())
            .with_penalty_runs(Arc::new(payroll::penalty_runs::HoldingRuns)),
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
            discipline::decision::DecisionHandler::new(w.discipline.clone(), Arc::new(RoleAccess)),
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
        investigation_notes: Some("SECRET-NOTES synthetic investigation.".into()),
        occurred_time: None,
        severity: None,
        share_with_employee: None,
        attachment_file_ids: None,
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

// --- T-0299: the exemption and the log ------------------------------------------------------------

fn exemption(taken_money: Option<TakenMoney>) -> ViolationExemptionInput {
    ViolationExemptionInput {
        reason: "Synthetic reason to exempt.".into(),
        taken_money,
    }
}

async fn exempted(
    w: &World,
    id: Uuid,
    taken_money: Option<TakenMoney>,
) -> Result<ViolationExemption, AppError> {
    let hr = caller(&w.hr);
    discipline::exemptions::exempt(&w.discipline, &hr, &meta(), id, &exemption(taken_money)).await
}

fn first_detail(error: &AppError) -> (&str, &str) {
    let detail = &error.details[0];
    (detail.field.as_str(), detail.code.as_str())
}

async fn read(w: &World, id: Uuid) -> discipline::violations::Violation {
    discipline::violations::get(&w.discipline, &caller(&w.hr), id)
        .await
        .unwrap()
}

async fn month(w: &World, month: &str) -> Uuid {
    let input = PayrollRunInput {
        legal_entity_id: w.entity,
        month: month.to_owned(),
    };
    create_run(&w.payroll, &caller(&w.hr), &meta(), &input)
        .await
        .unwrap()
        .id
}

async fn calculate(w: &World, run: Uuid) {
    payroll::runs::calculate_run(&w.payroll, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
}

/// (Earlier ones that count, the step) for another absence of the senior today.
async fn repeats(w: &World) -> (i32, i32) {
    let input = discipline::violations::PenaltyPreviewInput {
        employee_id: w.senior,
        violation_code: "absence_day".into(),
        occurred_on: day(2026, 12, 11),
    };
    let preview = discipline::violations::preview(&w.discipline, &caller(&w.hr), &input)
        .await
        .unwrap();
    (preview.prior_count, preview.occurrence)
}

/// Nothing was taken yet: the penalty is given up; a calculated run lets go of it, a sent run keeps it.
#[tokio::test]
async fn an_exemption_before_payroll_took_anything_gives_the_penalty_up() {
    let w = world().await;
    let penalty = approved(&w, w.senior, "absence_day", day(2026, 12, 1)).await;
    notified_at(&w, penalty, "2026-12-05T09:00:00Z").await;
    let other = approved(&w, w.junior, "absence_day", day(2026, 12, 2)).await;
    let amount = read(&w, penalty).await.deduction_amount;
    let december = month(&w, "2026-12").await;
    calculate(&w, december).await;

    // Who may, and what is asked of him.
    let input = exemption(None);
    for principal in [&w.staff, &w.staff2] {
        let error = discipline::exemptions::exempt(
            &w.discipline,
            &caller(principal),
            &meta(),
            penalty,
            &input,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden);
    }
    let short = ViolationExemptionInput {
        reason: "  too short ".into(),
        taken_money: None,
    };
    let error =
        discipline::exemptions::exempt(&w.discipline, &caller(&w.hr), &meta(), penalty, &short)
            .await
            .unwrap_err();
    assert_eq!(first_detail(&error), ("reason", "OUT_OF_RANGE"));
    let error = exempted(&w, penalty, Some(TakenMoney::Refund))
        .await
        .unwrap_err();
    assert_eq!(first_detail(&error), ("taken_money", "NOT_ALLOWED"));

    // The run is open: it gives the penalty up and has to be calculated again.
    let before = repeats(&w).await;
    assert_eq!(before, (1, 2));
    let done = exempted(&w, penalty, None).await.unwrap();
    assert_eq!(done.given_up_amount, amount);
    assert_eq!(done.taken_amount, Money::ZERO);
    assert_eq!(done.taken_money, None);
    assert_eq!(done.refund_due, Money::ZERO);
    assert_eq!(done.run_to_recalculate_id, Some(december));
    let run = payroll::runs::get(&w.payroll, &caller(&w.hr), december)
        .await
        .unwrap();
    assert!(run.needs_recalculation);
    let error = exempted(&w, penalty, None).await.unwrap_err();
    assert_eq!(first_detail(&error), ("status", "ALREADY_EXEMPTED"));
    let after = read(&w, penalty).await;
    assert_eq!(after.deduction_status, DeductionStatus::Cancelled);
    assert_eq!(after.deducted_amount, Money::ZERO);

    // No run takes it any more, and there is nothing left to object to.
    calculate(&w, december).await;
    let (lines, _) = payslip(&w, december, w.senior).await;
    assert_eq!(line(&lines, "DISCIPLINARY_DEDUCTION"), None);
    // A run that was sent keeps its amounts; locked, it took them and the exemption asks what becomes of them.
    approve_run(&w, december).await;
    let error = exempted(&w, other, None).await.unwrap_err();
    assert_eq!(first_detail(&error), ("item", "IN_RUN"));
    assert_eq!(error.details[1].field, "run_month:2026-12");
    payroll::runs::lock(&w.payroll, &caller(&w.hr), &meta(), december)
        .await
        .unwrap();
    let error = exempted(&w, other, None).await.unwrap_err();
    assert_eq!(first_detail(&error), ("taken_money", "REQUIRED"));
    assert_eq!(read(&w, penalty).await.deducted_amount, Money::ZERO);
    let error = discipline::objections::file(
        &w.discipline,
        &caller(&w.staff),
        &meta(),
        penalty,
        &ObjectionInput {
            text: "Synthetic objection.".into(),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(first_detail(&error), ("status", "ALREADY_EXEMPTED"));

    // It no longer counts as an earlier one.
    assert_eq!(repeats(&w).await, (0, 1));

    // He is told that it happened, without the reason and without who did it.
    let kinds = kinds_for(&w, w.staff.membership_id).await;
    assert_eq!(
        kinds
            .iter()
            .filter(|kind| *kind == "VIOLATION_DECIDED")
            .count(),
        2
    );
    let own = discipline::case::get_own(&w.discipline, &caller(&w.staff), penalty)
        .await
        .unwrap();
    assert!(own.exempted_at.is_some());
    assert_eq!(own.shared_reason, None);
    let mine = discipline::case::timeline_own(&w.discipline, &caller(&w.staff), penalty)
        .await
        .unwrap();
    let hrs = discipline::case::timeline(&w.discipline, &caller(&w.hr), penalty)
        .await
        .unwrap();
    for (timeline, told) in [(mine, false), (hrs, true)] {
        let event = timeline.events.last().unwrap();
        assert_eq!(event.kind, ViolationEventKind::Exempted);
        assert_eq!(event.text.is_some(), told);
        assert_eq!(event.actor_membership_id.is_some(), told);
    }
    // The trail keeps the amounts, never the reason.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let trail: String = sqlx::query_scalar(
        "SELECT after_data::text FROM audit_events WHERE tenant_id = $1 AND action = 'discipline.violation.exempt'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert!(!trail.contains("Synthetic"), "{trail}");
    w.db.drop_database().await;
}

/// A locked run took the money: kept or paid back as chosen, and never twice together with an objection.
#[tokio::test]
async fn an_exemption_after_payroll_took_the_money_keeps_it_or_pays_it_back_once() {
    let w = world().await;
    let hr = caller(&w.hr);
    let whole = approved(&w, w.senior, "absence_day", day(2026, 12, 1)).await;
    let amended = approved(&w, w.senior, "absence_day", day(2026, 12, 3)).await;
    let kept = approved(&w, w.junior, "absence_day", day(2026, 12, 2)).await;
    let amount = |id| {
        let w = &w;
        async move { read(w, id).await.deduction_amount.halalas() }
    };
    let (whole_amount, amended_amount, kept_amount) = (
        amount(whole).await,
        amount(amended).await,
        amount(kept).await,
    );
    let december = month(&w, "2026-12").await;
    calculate(&w, december).await;
    lock_run(&w, december).await;
    for (id, taken) in [
        (whole, whole_amount),
        (amended, amended_amount),
        (kept, kept_amount),
    ] {
        assert!(taken > 0);
        assert_eq!(read(&w, id).await.deducted_amount.halalas(), taken);
    }
    let object = |who: Principal, id: Uuid| {
        let w = &w;
        async move {
            discipline::objections::file(
                &w.discipline,
                &caller(&who),
                &meta(),
                id,
                &ObjectionInput {
                    text: "Synthetic objection.".into(),
                },
            )
            .await
        }
    };
    let answer = |id: Uuid, outcome, amount: Option<i64>| {
        let w = &w;
        async move {
            let input = ObjectionDecisionInput {
                outcome,
                amended_amount: amount.map(Money::from_halalas),
                reason: "Synthetic answer.".into(),
            };
            discipline::objections::decide(&w.discipline, &caller(&w.hr2), &meta(), id, &input)
                .await
                .unwrap()
        }
    };

    // The choice has to be made; nothing happened without it.
    let error = exempted(&w, whole, None).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(first_detail(&error), ("taken_money", "REQUIRED"));
    assert_eq!(
        read(&w, whole).await.deduction_status,
        DeductionStatus::Deducted
    );
    let done = exempted(&w, whole, Some(TakenMoney::Refund)).await.unwrap();
    assert_eq!(done.given_up_amount, Money::ZERO);
    assert_eq!(done.taken_amount.halalas(), whole_amount);
    assert_eq!(done.refund_due.halalas(), whole_amount);
    assert_eq!(done.run_to_recalculate_id, None);

    // An open objection is answered first. What its answer gives back is not given back again.
    let objection = object(w.staff, amended).await.unwrap();
    let error = exempted(&w, amended, Some(TakenMoney::Refund))
        .await
        .unwrap_err();
    assert_eq!(first_detail(&error), ("objection_id", "OBJECTION_OPEN"));
    let left = amended_amount / 3;
    answer(objection.id, ObjectionOutcome::Amended, Some(left)).await;
    let done = exempted(&w, amended, Some(TakenMoney::Refund))
        .await
        .unwrap();
    assert_eq!(done.taken_amount.halalas(), left);
    let own = discipline::case::get_own(&w.discipline, &caller(&w.staff), amended)
        .await
        .unwrap();
    assert_eq!(own.refund_due.halalas(), amended_amount);
    assert_eq!(own.refunded_amount, Money::ZERO);

    // Kept: nothing comes back, unless his objection is accepted later.
    let done = exempted(&w, kept, Some(TakenMoney::Keep)).await.unwrap();
    assert_eq!(done.refund_due, Money::ZERO);
    w.clock
        .set(Utc.with_ymd_and_hms(2027, 1, 20, 9, 0, 0).unwrap());
    let january = month(&w, "2027-01").await;
    calculate(&w, january).await;
    let refund = |employee| {
        let w = &w;
        async move {
            line(
                &payslip(w, january, employee).await.0,
                "DISCIPLINARY_REFUND",
            )
        }
    };
    assert_eq!(refund(w.senior).await, Some(whole_amount + amended_amount));
    assert_eq!(refund(w.junior).await, None);
    let objection = object(w.staff2, kept).await.unwrap();
    answer(objection.id, ObjectionOutcome::Accepted, None).await;

    // Calculating again holds the same money, not more; the lock pays it once.
    calculate(&w, january).await;
    calculate(&w, january).await;
    assert_eq!(refund(w.senior).await, Some(whole_amount + amended_amount));
    assert_eq!(refund(w.junior).await, Some(kept_amount));
    lock_run(&w, january).await;
    for (who, id, back) in [
        (&w.staff, whole, whole_amount),
        (&w.staff, amended, amended_amount),
        (&w.staff2, kept, kept_amount),
    ] {
        let own = discipline::case::get_own(&w.discipline, &caller(who), id)
            .await
            .unwrap();
        assert_eq!(own.refund_due, Money::ZERO);
        assert_eq!(own.refunded_amount.halalas(), back);
    }
    w.clock
        .set(Utc.with_ymd_and_hms(2027, 2, 20, 9, 0, 0).unwrap());
    let february = month(&w, "2027-02").await;
    calculate(&w, february).await;
    for employee in [w.senior, w.junior] {
        let (lines, _) = payslip(&w, february, employee).await;
        assert_eq!(line(&lines, "DISCIPLINARY_REFUND"), None);
        assert_eq!(line(&lines, "DISCIPLINARY_DEDUCTION"), None);
    }

    // Nobody exempts himself, whatever his role.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    people::directory::seed_user_link(&mut tx, w.junior, w.hr.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let error = discipline::exemptions::exempt(&w.discipline, &hr, &meta(), kept, &exemption(None))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    assert_eq!(
        code_of(&error),
        Some(discipline::exemptions::OWN_VIOLATION_EXEMPTION)
    );
    w.db.drop_database().await;
}

/// The log: states and counts, order, search, the place of one in the list, who sees whom, and the files.
#[tokio::test]
async fn the_log_counts_sorts_and_finds_only_what_its_reader_may_read() {
    let w = world().await;
    let hr = caller(&w.hr);
    let exempt = approved(&w, w.senior, "absence_day", day(2026, 12, 1)).await;
    exempted(&w, exempt, None).await.unwrap();
    let closed = approved(&w, w.junior, "absence_day", day(2026, 12, 2)).await;
    let mut input = violation(w.senior, "late_15_no_impact", day(2026, 12, 5));
    input.severity = Some(high());
    input.occurred_time = Some("09:05".into());
    input.share_with_employee = Some(true);
    for (time, code) in [("9:05", "INVALID_FORMAT"), ("24:00", "INVALID_FORMAT")] {
        let bad = ViolationInput {
            occurred_time: Some(time.into()),
            ..input.clone()
        };
        let error = discipline::violations::record(&w.discipline, &hr, &meta(), &bad)
            .await
            .unwrap_err();
        assert_eq!(first_detail(&error), ("occurred_time", code));
    }
    input.attachment_file_ids = Some(vec![unsent_file(&w, &w.hr2).await]);
    let error = discipline::violations::record(&w.discipline, &hr, &meta(), &input)
        .await
        .unwrap_err();
    assert_eq!(
        first_detail(&error),
        ("attachment_file_ids[0]", "NOT_FOUND"),
        "somebody else sent it"
    );
    input.attachment_file_ids = Some(vec![unsent_file(&w, &w.hr).await]);
    let open = discipline::violations::record(&w.discipline, &hr, &meta(), &input)
        .await
        .unwrap()
        .id;

    let page = PageRequest::new(None, None).unwrap();
    let all = ViolationLogFilter::default();
    let list = |who: Principal, filter: ViolationLogFilter| {
        let (w, page) = (&w, &page);
        async move { discipline::log::list(&w.discipline, &caller(&who), &filter, page).await }
    };
    let ids = |page: &ViolationLogPage| page.items.iter().map(|v| v.id).collect::<Vec<_>>();
    let found = list(w.hr, all.clone()).await.unwrap();
    assert_eq!(ids(&found), [open, closed, exempt]);
    let counts = ViolationLogCounts {
        open: 1,
        closed: 1,
        exempted: 1,
        expired: 0,
        all: 3,
    };
    assert_eq!((found.counts, found.total), (counts, 3));
    let newest = &found.items[0];
    // The refused recordings gave their numbers back with everything else.
    assert_eq!(newest.number, 3);
    assert_eq!(newest.severity, Some(high()));
    assert_eq!(newest.occurred_time.as_deref(), Some("09:05"));
    assert_eq!(newest.category.as_deref(), Some("WORK_HOURS"));
    assert_eq!(newest.attachment_count, 1);
    assert_eq!(newest.state, ViolationLogState::Open);
    assert_eq!(found.items[2].state, ViolationLogState::Exempted);

    // The state narrows the rows and the total, never the counts; the other filters narrow both.
    let only = |state| ViolationLogFilter {
        state: Some(state),
        ..ViolationLogFilter::default()
    };
    let some = list(w.hr, only(ViolationLogState::Exempted)).await.unwrap();
    assert_eq!((ids(&some), some.total), (vec![exempt], 1));
    assert_eq!(some.counts, counts);
    for (filter, hits) in [
        (
            ViolationLogFilter {
                q: Some("SAU12".into()),
                ..all.clone()
            },
            vec![closed],
        ),
        (
            ViolationLogFilter {
                q: Some(" #3 ".into()),
                ..all.clone()
            },
            vec![open],
        ),
        (
            ViolationLogFilter {
                employee_id: Some(w.senior),
                sort: ViolationLogSort::OccurredOn,
                order: ViolationLogOrder::Asc,
                ..all.clone()
            },
            vec![exempt, open],
        ),
        (
            ViolationLogFilter {
                severity: Some(high()),
                ..all.clone()
            },
            vec![open],
        ),
        (
            ViolationLogFilter {
                from: Some(day(2026, 12, 2)),
                to: Some(day(2026, 12, 2)),
                ..all.clone()
            },
            vec![closed],
        ),
        (
            ViolationLogFilter {
                category: Some("BEHAVIOUR".into()),
                ..all.clone()
            },
            vec![],
        ),
        (
            ViolationLogFilter {
                sort: ViolationLogSort::NameEn,
                order: ViolationLogOrder::Asc,
                ..all.clone()
            },
            vec![exempt, closed, open],
        ),
    ] {
        let found = list(w.hr, filter.clone()).await.unwrap();
        assert_eq!(ids(&found), hits, "{filter:?}");
        assert_eq!(found.counts.all, i64::try_from(hits.len()).unwrap());
    }
    let backwards = ViolationLogFilter {
        from: Some(day(2026, 12, 3)),
        to: Some(day(2026, 12, 2)),
        ..all.clone()
    };
    let error = list(w.hr, backwards).await.unwrap_err();
    assert_eq!(first_detail(&error), ("to", "BEFORE_FROM"));

    // Page by page, without a gap or a double.
    let (mut seen, mut cursor) = (Vec::new(), None);
    loop {
        let page = PageRequest::new(Some(1), cursor).unwrap();
        let part = discipline::log::list(&w.discipline, &hr, &all, &page)
            .await
            .unwrap();
        seen.extend(ids(&part));
        let json = serde_json::to_value(&part.page).unwrap();
        cursor = json["next_cursor"].as_str().map(str::to_owned);
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(seen, [open, closed, exempt]);

    // The place in the list that was asked for.
    let detail = |who: Principal, id: Uuid, filter: ViolationLogFilter| {
        let w = &w;
        async move { discipline::log::get(&w.discipline, &caller(&who), id, &filter).await }
    };
    let middle = detail(w.hr, closed, all.clone()).await.unwrap();
    assert_eq!(
        middle.position,
        Some(ViolationLogPosition {
            number: 2,
            total: 3,
            previous_id: Some(open),
            next_id: Some(exempt),
        })
    );
    assert!(middle.can_exempt);
    assert_eq!(middle.exempt_taken_amount, Money::ZERO);
    let outside = detail(w.hr, closed, only(ViolationLogState::Open))
        .await
        .unwrap();
    assert_eq!(outside.position, None);
    let gone = detail(w.hr, exempt, all.clone()).await.unwrap();
    assert!(!gone.can_exempt);
    assert!(gone.exemption.unwrap().reason.is_some());
    assert!(read(&w, exempt).await.waive_reason.is_some());

    // His own are not in his log, and he opens them only on his own page.
    let own = list(w.staff, all.clone()).await.unwrap();
    assert_eq!((own.total, own.counts.all), (0, 0));
    assert!(detail(w.staff, open, all.clone()).await.is_err());
    let mine = discipline::case::get_own(&w.discipline, &caller(&w.staff), open)
        .await
        .unwrap();
    assert!(mine.shared_reason.is_some());
    assert_eq!(mine.attachment_owner_id, Some(open));

    // A manager reads his team, never himself; the counts tell of nobody else.
    let manager = member(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        &[("manager", DataScope::Team)],
    )
    .await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET manager_id = $2 WHERE tenant_id = $1 AND id = $3")
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(w.senior)
        .bind(w.junior)
        .execute(&mut *tx)
        .await
        .unwrap();
    people::directory::seed_user_link(&mut tx, w.senior, manager.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let team = list(manager, all.clone()).await.unwrap();
    assert_eq!((ids(&team), team.counts.all), (vec![closed], 1));
    let only_one = detail(manager, closed, all.clone()).await.unwrap();
    assert_eq!(only_one.position.unwrap().total, 1);
    assert!(!only_one.can_exempt);
    assert!(detail(manager, open, all.clone()).await.is_err());

    // Another company sees nothing of it.
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::HrAdmin,
    )
    .await;
    assert_eq!(list(stranger, all.clone()).await.unwrap().counts.all, 0);
    assert_eq!(
        detail(stranger, open, all.clone()).await.unwrap_err().code,
        ErrorCode::NotFound
    );
    let error = discipline::exemptions::exempt(
        &w.discipline,
        &caller(&stranger),
        &meta(),
        closed,
        &exemption(None),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);

    // Who records violations does not read why his own penalty was given up.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    people::directory::seed_user_link(&mut tx, w.junior, w.hr2.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    exempted(&w, closed, None).await.unwrap();
    assert!(read(&w, closed).await.waive_reason.is_some());
    let himself = discipline::violations::get(&w.discipline, &caller(&w.hr2), closed)
        .await
        .unwrap();
    assert!(himself.waived_at.is_some());
    assert_eq!(himself.waive_reason, None);
    // The list says the same: his own without the reason, his colleague's with it.
    let page = PageRequest::new(None, None).unwrap();
    let all = Default::default();
    let listed = discipline::violations::list(&w.discipline, &caller(&w.hr2), all, &page)
        .await
        .unwrap();
    for (id, hidden) in [(closed, true), (exempt, false)] {
        let row = listed.items.iter().find(|row| row.id == id).unwrap();
        assert!(row.waived_at.is_some());
        assert_eq!(row.waive_reason.is_none(), hidden);
    }
    // The course of the case too.
    let course = discipline::case::timeline(&w.discipline, &caller(&w.hr2), closed)
        .await
        .unwrap();
    let event = course.events.last().unwrap();
    assert_eq!(
        (event.kind, event.text.is_none()),
        (ViolationEventKind::Exempted, true)
    );
    w.db.drop_database().await;
}

/// Who opens, adds and removes the files of a violation.
#[tokio::test]
async fn the_files_of_a_violation_follow_its_state_and_its_readers() {
    let w = world().await;
    let files = discipline::attachments::ViolationFiles(w.generic.clone());
    let may = |who: Principal, id: Uuid, action: FileAction| {
        let (w, files) = (&w, &files);
        async move {
            let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
            let who = caller(&who);
            let answer = files.authorize(&mut tx, &who, id, action).await;
            tx.rollback().await.unwrap();
            answer
                .err()
                .map(|error| code_of(&error).map_or(format!("{:?}", error.code), str::to_owned))
        }
    };
    let hr = caller(&w.hr);
    let hidden = violation(w.senior, "absence_day", day(2026, 12, 1));
    let shown = ViolationInput {
        share_with_employee: Some(true),
        ..violation(w.senior, "absence_day", day(2026, 12, 2))
    };
    let mut ids = Vec::new();
    for input in [&hidden, &shown] {
        let recorded = discipline::violations::record(&w.discipline, &hr, &meta(), input)
            .await
            .unwrap();
        ids.push(recorded.id);
    }
    let (hidden, shown) = (ids[0], ids[1]);
    let no = Some("NotFound".to_owned());
    for (who, id, action, answer) in [
        (w.hr, hidden, FileAction::Open, None),
        (w.hr, hidden, FileAction::Attach, None),
        (w.hr, hidden, FileAction::Remove, None),
        (w.staff, hidden, FileAction::Open, no.clone()),
        (w.staff, shown, FileAction::Open, None),
        (w.staff, shown, FileAction::Attach, no.clone()),
        (w.staff, shown, FileAction::Remove, no.clone()),
        (w.staff2, shown, FileAction::Open, no.clone()),
        (w.hr, Uuid::from_u128(1), FileAction::Open, no.clone()),
    ] {
        assert_eq!(may(who, id, action).await, answer, "{action:?}");
    }
    // Approved: what the decision rests on stays, more may come. Exempted: closed.
    let closed = Some(discipline::attachments::VIOLATION_CLOSED.to_owned());
    let decided = approved(&w, w.junior, "absence_day", day(2026, 12, 3)).await;
    assert_eq!(may(w.hr, decided, FileAction::Attach).await, None);
    assert_eq!(may(w.hr, decided, FileAction::Remove).await, closed);
    exempted(&w, decided, None).await.unwrap();
    assert_eq!(may(w.hr, decided, FileAction::Attach).await, closed);
    assert_eq!(may(w.hr, decided, FileAction::Open).await, None);
    w.db.drop_database().await;
}

/// A file `who` uploaded and did not put anywhere yet.
async fn unsent_file(w: &World, who: &Principal) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO files (tenant_id, owner_type, owner_id, file_name, content_type, size_bytes, sha256, \
         uploaded_by_membership_id) VALUES ($1, $2, gen_random_uuid(), 'synthetic.pdf', 'application/pdf', 10, \
         sha256('synthetic'::bytea), $3) RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(files::UNSENT)
    .bind(who.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE files SET status = 'QUARANTINED', uploaded_at = now() WHERE tenant_id = $1 AND id = $2")
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    id
}

/// A report about `employee` by `who`, of the day before the clock's.
fn report_of(employee: Uuid, files: Option<Vec<Uuid>>) -> ViolationReportInput {
    ViolationReportInput {
        employee_id: employee,
        violation_code: "absence_day".into(),
        occurred_on: day(2026, 12, 10),
        occurred_time: Some("08:15".into()),
        severity: Some(high()),
        description: Some("SECRET-REPORT synthetic text.".into()),
        attachment_file_ids: files,
    }
}

/// Gives `request` the decision of whichever of `deciders` may; the last refusal when nobody may.
async fn decided_by(
    w: &World,
    deciders: &[Principal],
    request: Uuid,
    decision: Decision,
) -> Result<Principal, AppError> {
    let detail = approvals::requests::get(&w.generic, &caller(&w.owner), request)
        .await
        .unwrap();
    let mut last = AppError::internal();
    for who in deciders {
        let input = DecisionInput {
            decision,
            activation: detail.request.activation,
            comment: Some("Synthetic comment.".into()),
        };
        match approvals::requests::decide(&w.generic, &caller(who), &meta(), request, &input).await
        {
            Ok(_) => return Ok(*who),
            Err(error) => last = error,
        }
    }
    Err(last)
}

/// A manager who may report anybody and record nobody.
async fn manager(w: &World) -> Principal {
    member(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        &[("manager", DataScope::All)],
    )
    .await
}

async fn violations_of(w: &World, employee: Uuid) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM discipline_violations WHERE tenant_id = $1 AND employee_id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    count
}

/// T-0299: returned, changed and sent again; approved it is one violation in the name of who reported it, with its files,
/// and the penalty goes its own way.
#[tokio::test]
async fn a_report_becomes_one_violation_only_once_it_is_approved() {
    let w = world().await;
    let boss = manager(&w).await;
    let by_boss = caller(&boss);
    let file = unsent_file(&w, &boss).await;
    let report = reports::create(
        &w.discipline,
        &by_boss,
        &meta(),
        &report_of(w.senior, Some(vec![file])),
    )
    .await
    .unwrap();
    assert_eq!(
        (report.number, report.status, report.attachment_count),
        (1, ViolationReportStatus::Pending, 1)
    );
    assert!(!report.can_edit);
    assert_eq!(report.violation_id, None);
    let request = report.approval_request_id.unwrap();
    let change = ViolationReportUpdate {
        occurred_on: day(2026, 12, 9),
        occurred_time: None,
        description: Some("SECRET-REPORT corrected text.".into()),
    };
    let update = |who: Principal| {
        let (w, change) = (&w, &change);
        async move { reports::update(&w.discipline, &caller(&who), &meta(), report.id, change).await }
    };
    // Only while it is returned, and only by who sent it.
    let refused = update(boss).await.unwrap_err();
    assert_eq!(code_of(&refused), Some("NOT_RETURNED"));
    assert_eq!(update(w.hr).await.unwrap_err().code, ErrorCode::Forbidden);
    // He never decides what he reported.
    assert!(
        decided_by(&w, &[boss], request, Decision::Approve)
            .await
            .is_err()
    );
    let deciders = [w.hr2, w.owner, w.hr];
    decided_by(&w, &deciders, request, Decision::Return)
        .await
        .unwrap();
    assert!(
        reports::get(&w.discipline, &by_boss, report.id)
            .await
            .unwrap()
            .can_edit
    );
    let changed = update(boss).await.unwrap();
    assert_eq!(
        (changed.occurred_on, changed.occurred_time),
        (day(2026, 12, 9), None)
    );
    approvals::requests::resubmit(
        &w.generic,
        &by_boss,
        &meta(),
        request,
        &approvals::requests::ResubmitInput {
            facts: None,
            comment: None,
            answers: None,
        },
    )
    .await
    .unwrap();
    drain(&w).await;
    assert_eq!(violations_of(&w, w.senior).await, 0);
    assert!(
        decide_all(&w.generic, &w, request, Decision::Approve)
            .await
            .is_none()
    );
    drain(&w).await;
    drain(&w).await;
    assert_eq!(violations_of(&w, w.senior).await, 1);
    let report = reports::get(&w.discipline, &by_boss, report.id)
        .await
        .unwrap();
    assert_eq!(report.status, ViolationReportStatus::Approved);
    assert!(report.decided_at.is_some());
    let violation = read(&w, report.violation_id.unwrap()).await;
    assert_eq!(violation.occurred_on, day(2026, 12, 9));
    assert_eq!(violation.discovered_on, day(2026, 12, 11));
    assert_eq!(violation.status, ViolationStatus::PendingApproval);
    assert_ne!(violation.approval_request_id, Some(request));
    // He is charged now, and has his days to answer before the penalty is decided.
    assert_eq!(
        kinds_for(&w, w.staff.membership_id).await,
        ["VIOLATION_RECORDED"]
    );
    let early = decide_all(
        &w.generic,
        &w,
        violation.approval_request_id.unwrap(),
        Decision::Approve,
    )
    .await
    .unwrap();
    assert_eq!(code_of(&early), Some("STATEMENT_WINDOW_OPEN"));
    // The log shows who reported it and finds the files under the report.
    let entry = discipline::log::get(
        &w.discipline,
        &caller(&w.hr),
        violation.id,
        &ViolationLogFilter::default(),
    )
    .await
    .unwrap();
    assert_eq!(entry.report_id, Some(report.id));
    assert_eq!(entry.entry.attachment_owner_id, report.id);
    assert_eq!(entry.entry.attachment_count, 1);
    assert_eq!(entry.entry.severity, Some(high()));
    // What was written is in no audit row.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let told: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND concat(before_data::text, after_data::text) LIKE '%SECRET%'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(told, 0);
    w.db.drop_database().await;
}

/// T-0299: the person it is about learns nothing of a report, whatever his rights, before it is a violation.
#[tokio::test]
async fn nobody_learns_of_or_decides_a_report_about_himself() {
    let w = world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let accused: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, 'SAU13', 'موظف', 'تجريبي', 'Synthetic', 'Officer', 'SAU', 'MALE', '2020-01-01', $2) RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    people::directory::seed_user_link(&mut tx, accused, w.hr2.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let boss = manager(&w).await;
    let by_boss = caller(&boss);
    let report = reports::create(&w.discipline, &by_boss, &meta(), &report_of(accused, None))
        .await
        .unwrap();
    let request = report.approval_request_id.unwrap();
    let himself = caller(&w.hr2);
    let not_found = |error: AppError| assert_eq!(error.code, ErrorCode::NotFound);
    not_found(
        reports::get(&w.discipline, &himself, report.id)
            .await
            .unwrap_err(),
    );
    not_found(
        approvals::requests::get(&w.generic, &himself, request)
            .await
            .unwrap_err(),
    );
    assert!(
        decided_by(&w, &[w.hr2], request, Decision::Approve)
            .await
            .is_err()
    );
    let page = PageRequest::new(None, None).unwrap();
    let all = ViolationReportFilter::default();
    let listed = |who: Principal| {
        let (w, page) = (&w, &page);
        async move {
            let found = reports::list(&w.discipline, &caller(&who), all, page)
                .await
                .unwrap();
            let overview = approvals::overview::list(
                &w.generic,
                &caller(&who),
                &approvals::overview::OverviewFilter::default(),
                page,
            )
            .await
            .unwrap();
            let inbox = approvals::requests::inbox(&w.generic, &caller(&who), page)
                .await
                .unwrap();
            (found.items.len(), overview.items.len(), inbox.items.len())
        }
    };
    assert_eq!(listed(w.hr2).await, (0, 0, 0));
    let (reports_of_hr, overview_of_hr, _) = listed(w.hr).await;
    assert_eq!((reports_of_hr, overview_of_hr), (1, 1));
    let files = discipline::attachments::ViolationFiles(w.generic.clone());
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for (who, action, allowed) in [
        (&w.hr2, FileAction::Open, false),
        (&w.staff, FileAction::Open, false),
        (&w.hr, FileAction::Open, true),
        (&w.hr, FileAction::Attach, false),
        (&boss, FileAction::Open, true),
        (&boss, FileAction::Attach, false),
    ] {
        let answer = files
            .authorize(&mut tx, &caller(who), report.id, action)
            .await;
        assert_eq!(answer.is_ok(), allowed, "{action:?}");
    }
    tx.rollback().await.unwrap();
    // Refused: no violation, nobody is charged.
    assert!(
        decide_all(&w.generic, &w, request, Decision::Reject)
            .await
            .is_none()
    );
    drain(&w).await;
    assert_eq!(violations_of(&w, accused).await, 0);
    assert!(kinds_for(&w, w.hr2.membership_id).await.is_empty());
    let report = reports::get(&w.discipline, &by_boss, report.id)
        .await
        .unwrap();
    assert_eq!(report.status, ViolationReportStatus::Rejected);

    // Nobody reports himself; an employee reports nobody.
    let own = reports::create(&w.discipline, &himself, &meta(), &report_of(accused, None))
        .await
        .unwrap_err();
    assert_eq!(code_of(&own), Some("OWN_VIOLATION_RECORD"));
    for error in [
        reports::create(
            &w.discipline,
            &caller(&w.staff),
            &meta(),
            &report_of(w.junior, None),
        )
        .await
        .unwrap_err(),
        reports::list(&w.discipline, &caller(&w.staff), all, &page)
            .await
            .unwrap_err(),
    ] {
        assert_eq!(error.code, ErrorCode::Forbidden);
    }
    w.db.drop_database().await;
}

/// T-0299: an action of the path and the settings of the type tell the members of a role and named people of an approved
/// report, never the person it is about, although he holds the role, is named and is meant as the subject.
#[tokio::test]
async fn neither_a_path_action_nor_a_role_tells_the_person_a_report_is_about() {
    let w = world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let accused: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, 'SAU13', 'موظف', 'تجريبي', 'Synthetic', 'Officer', 'SAU', 'MALE', '2020-01-01', $2) RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    people::directory::seed_user_link(&mut tx, accused, w.hr2.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let boss = manager(&w).await;
    let report = reports::create(
        &w.discipline,
        &caller(&boss),
        &meta(),
        &report_of(accused, None),
    )
    .await
    .unwrap();
    let request = report.approval_request_id.unwrap();

    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let after = serde_json::json!({
        "notify_subject_on_approve": true, "notify_role_codes": ["hr_admin"],
        "notify_membership_ids": [w.hr2.membership_id],
    });
    let actions = serde_json::json!([{
        "kind": "EMAIL", "text_en": "Synthetic text",
        "to": {"subject": true, "role_codes": ["hr_admin"], "membership_ids": [w.hr2.membership_id]},
    }]);
    for (statement, value) in [
        (
            "UPDATE approval_request_types t SET after_approval = $3 FROM approval_requests r \
             WHERE r.tenant_id = $1 AND r.id = $2 AND t.tenant_id = $1 AND t.id = r.request_type_id",
            after,
        ),
        (
            "UPDATE approval_chains c SET after_actions = $3 FROM approval_requests r \
             WHERE r.tenant_id = $1 AND r.id = $2 AND c.tenant_id = $1 AND c.id = r.chain_id",
            actions,
        ),
    ] {
        let done = sqlx::query(statement)
            .bind(w.tenant.tenant_id.as_uuid())
            .bind(request)
            .bind(value)
            .execute(&mut *tx)
            .await
            .unwrap();
        assert_eq!(done.rows_affected(), 1);
    }
    tx.commit().await.unwrap();

    assert!(
        decide_all(&w.generic, &w, request, Decision::Approve)
            .await
            .is_none()
    );
    // Before the report becomes a violation: from then on he is charged and told of that.
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    let written = approvals::after_actions::run(&w.generic, &mut tx, request)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(written, 1);
    // The other HR admin has the notice of the type and that of the path.
    let approved = kinds_for(&w, w.hr.membership_id)
        .await
        .into_iter()
        .filter(|kind| kind == "REQUEST_APPROVED")
        .count();
    assert_eq!(approved, 2);
    assert!(kinds_for(&w, w.hr2.membership_id).await.is_empty());
    w.db.drop_database().await;
}

/// T-0299 (q1190-2 to -4): the audit log hides the report and its request from the person it is about, an HR admin or an owner, and
/// nobody else; the request answers him as one that does not exist.
#[tokio::test]
async fn the_audit_log_does_not_tell_the_person_a_report_is_about() {
    let w = world().await;
    let boss = manager(&w).await;
    let mut reported = Vec::new();
    for (code, who) in [("SAU13", w.hr2), ("SAU14", w.owner)] {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let employee: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Officer', 'SAU', 'MALE', '2020-01-01', $3) RETURNING id",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(code)
        .bind(w.entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        people::directory::seed_user_link(&mut tx, employee, who.membership_id)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let report = reports::create(
            &w.discipline,
            &caller(&boss),
            &meta(),
            &report_of(employee, None),
        )
        .await
        .unwrap();
        reported.push((who, report.id, report.approval_request_id.unwrap()));
    }
    let read = async |who: &Principal, filter: audit::AuditFilter, limit: u32| {
        let page = PageRequest::new(Some(limit), None).unwrap();
        approvals::audit_view::list(&w.generic, &caller(who), &filter, &page)
            .await
            .unwrap()
    };
    let about = |id: Uuid| audit::AuditFilter {
        entity_id: Some(id),
        ..audit::AuditFilter::default()
    };
    let everything = audit::AuditFilter::default;
    let whole = read(&w.hr, everything(), 200).await;
    assert!(!whole.page.has_more());
    for (who, report, request) in &reported {
        let names = |event: &audit::AuditEventView| {
            let text = serde_json::to_string(event).unwrap();
            text.contains(&report.to_string()) || text.contains(&request.to_string())
        };
        let hidden = whole.items.iter().filter(|event| names(event)).count();
        assert!(hidden >= 2);
        let his = read(who, everything(), 200).await;
        assert!(!his.items.iter().any(names));
        assert_eq!(his.items.len(), whole.items.len() - hidden);
        // A page is as full as any other, so it shows no gap.
        assert_eq!(read(who, everything(), 1).await.items.len(), 1);
        for id in [*report, *request] {
            assert!(read(who, about(id), 50).await.items.is_empty());
            assert!(!read(&w.hr, about(id), 50).await.items.is_empty());
        }
        let cancelled = approvals::requests::cancel(
            &w.generic,
            &caller(who),
            &meta(),
            *request,
            &approvals::requests::CancelInput { comment: None },
        )
        .await
        .unwrap_err();
        assert_eq!(cancelled.code, ErrorCode::NotFound);
        let decided = approvals::stand_in::decide_for(
            &w.generic,
            &caller(who),
            &meta(),
            *request,
            &approvals::stand_in::DecideForInput {
                decision: Decision::Approve,
                activation: 1,
                reason: "Synthetic reason of a test.".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(decided.code, ErrorCode::NotFound);
    }
    w.db.drop_database().await;
}

/// T-0299: 30 days after the report it is too late for a charge (Art. 69): approving is refused, rejecting stays possible.
#[tokio::test]
async fn a_report_is_not_approved_after_thirty_days() {
    let w = world().await;
    let boss = manager(&w).await;
    let create = |input: ViolationReportInput| {
        let w = &w;
        async move { reports::create(&w.discipline, &caller(&boss), &meta(), &input).await }
    };
    for (occurred_on, code) in [
        (day(2026, 12, 12), "IN_THE_FUTURE"),
        (day(2026, 11, 10), "TOO_FAR_BACK"),
    ] {
        let refused = create(ViolationReportInput {
            occurred_on,
            ..report_of(w.senior, None)
        })
        .await
        .unwrap_err();
        assert_eq!(code_of(&refused), Some(code));
    }
    let report = create(report_of(w.senior, None)).await.unwrap();
    let request = report.approval_request_id.unwrap();
    w.clock
        .set(Utc.with_ymd_and_hms(2027, 1, 11, 9, 0, 0).unwrap());
    let late = decide_all(&w.generic, &w, request, Decision::Approve)
        .await
        .unwrap();
    assert_eq!(code_of(&late), Some(reports::OVER_30_DAYS));
    assert!(
        decide_all(&w.generic, &w, request, Decision::Reject)
            .await
            .is_none()
    );
    drain(&w).await;
    assert_eq!(violations_of(&w, w.senior).await, 0);
    w.db.drop_database().await;
}

/// What a save of `rule` as it is sends, without the three fields an older client does not know.
fn as_saved(rule: &ViolationType) -> ViolationTypeUpdate {
    ViolationTypeUpdate {
        category: rule.category.clone(),
        name_ar: rule.name_ar.clone(),
        name_en: rule.name_en.clone(),
        penalties: rule.penalties.clone(),
        active: rule.active,
        severity: None,
        attachments_required: None,
        reason_required: None,
        applies_to: None,
    }
}

/// T-0299: steps come and go and each is the law's or the company's own; going back to the law; whom a rule applies to
/// and the file it asks for hold for recording and reporting.
#[tokio::test]
async fn a_rule_has_its_own_steps_people_and_files() {
    let w = world().await;
    let hr = caller(&w.hr);
    let code = "absence_day";
    let rule_of = |who: Principal, employee: Option<Uuid>| {
        let w = &w;
        async move {
            types::list(&w.discipline, &caller(&who), employee)
                .await
                .map(|list| list.items.into_iter().find(|rule| rule.code == code))
        }
    };
    let save = |change: ViolationTypeUpdate| {
        let (w, hr) = (&w, &hr);
        async move { types::update(&w.discipline, hr, &meta(), code, &change).await }
    };
    let reset = |code: &'static str, occurrence: Option<i32>| {
        let (w, hr) = (&w, &hr);
        async move {
            let input = ViolationTypeResetInput { occurrence };
            types::reset(&w.discipline, hr, &meta(), code, input).await
        }
    };
    use ViolationRuleSource::{Law, Own};
    let seeded = rule_of(w.hr, None).await.unwrap().unwrap();
    assert_eq!((seeded.source, seeded.law_penalties.len()), (Law, 4));
    assert_eq!(seeded.step_sources, [Law; 4]);
    assert_eq!(seeded.applies_to, Some(Audience::default()));
    assert_eq!(
        rule_of(w.staff, None).await.unwrap().unwrap().applies_to,
        None
    );

    // Switched off and on: nobody read its penalties, so it stays flagged. Saved as it is: read.
    for active in [false, true] {
        let switched = save(ViolationTypeUpdate {
            active,
            ..as_saved(&seeded)
        })
        .await
        .unwrap();
        assert_eq!(
            (switched.active, switched.needs_verification),
            (active, true)
        );
    }
    assert!(!save(as_saved(&seeded)).await.unwrap().needs_verification);

    // One step of its own: it counts for every later occurrence too.
    let first = approved(&w, w.senior, code, day(2026, 12, 1)).await;
    notified_at(&w, first, "2026-12-05T09:00:00Z").await;
    let short = save(ViolationTypeUpdate {
        penalties: vec![Penalty::deduction(100)],
        severity: Some(Some(high())),
        ..as_saved(&seeded)
    })
    .await
    .unwrap();
    assert_eq!(short.step_sources, [Own]);
    assert_eq!(repeats(&w).await, (1, 1));
    for (occurrence, refusal) in [(3, "NOT_CONSECUTIVE"), (5, "OUT_OF_RANGE")] {
        let refused = reset(code, Some(occurrence)).await.unwrap_err();
        assert_eq!(first_detail(&refused), ("occurrence", refusal));
    }
    let two = reset(code, Some(2)).await.unwrap();
    assert_eq!(
        two.penalties,
        [Penalty::deduction(100), seeded.penalties[1]]
    );
    assert_eq!(two.step_sources, [Own, Law]);
    assert_eq!(repeats(&w).await, (1, 2));
    let back = reset(code, None).await.unwrap();
    assert_eq!(back.penalties, seeded.penalties);
    assert_eq!(back.severity, Some(high()));
    // Saved without it: it stays. Sent as null: none is stated any more.
    let sent = |severity: &str| {
        serde_json::from_str::<ViolationTypeUpdate>(&format!(
            r#"{{"category": "WORK_HOURS", "name_ar": "a", "name_en": "a", "penalties": [], "active": true{severity}}}"#
        ))
        .unwrap()
        .severity
    };
    let kept = save(ViolationTypeUpdate {
        severity: sent(""),
        ..as_saved(&back)
    })
    .await
    .unwrap();
    assert_eq!(kept.severity, Some(high()));
    let without = save(ViolationTypeUpdate {
        severity: sent(r#", "severity": null"#),
        ..as_saved(&back)
    })
    .await
    .unwrap();
    assert_eq!(without.severity, None);
    // The law's limit stays above what the company chooses; no rule is without a step.
    for (penalties, field, refusal) in [
        (
            vec![Penalty::suspension(6)],
            "penalties[0]",
            "SUSPENSION_DAYS_OUT_OF_RANGE",
        ),
        (Vec::new(), "penalties", "MUST_HAVE_1_TO_10_STEPS"),
    ] {
        let refused = save(ViolationTypeUpdate {
            penalties,
            ..as_saved(&back)
        })
        .await
        .unwrap_err();
        assert_eq!(first_detail(&refused), (field, refusal));
    }
    // A rule of the company has no law to go back to.
    let own = types::create(
        &w.discipline,
        &hr,
        &meta(),
        &ViolationTypeInput {
            code: "own_rule".into(),
            category: "BEHAVIOUR".into(),
            name_ar: "قاعدة".into(),
            name_en: "Own rule".into(),
            penalties: vec![Penalty::warning(); 6],
            active: true,
            severity: None,
            attachments_required: None,
            reason_required: None,
            applies_to: None,
        },
    )
    .await
    .unwrap();
    assert_eq!((own.source, own.step_sources.len()), (Own, 6));
    assert_eq!(own.penalties[5].kind, PenaltyKind::WrittenWarning);
    let refused = reset("own_rule", None).await.unwrap_err();
    assert_eq!(first_detail(&refused), ("violation_code", "NOT_A_LAW_RULE"));

    // Deleted only when the company added it and nothing names it; then the code is free again.
    let delete = |who: Principal, code: &'static str| {
        let w = &w;
        async move { types::delete(&w.discipline, &caller(&who), &meta(), code).await }
    };
    let refused = delete(w.hr, code).await.unwrap_err();
    assert_eq!(
        first_detail(&refused),
        ("violation_code", "NOT_A_COMPANY_RULE")
    );
    assert_eq!(
        delete(w.staff, "own_rule").await.unwrap_err().code,
        ErrorCode::Forbidden
    );
    let report = reports::create(
        &w.discipline,
        &hr,
        &meta(),
        &ViolationReportInput {
            violation_code: "own_rule".into(),
            ..report_of(w.senior, None)
        },
    )
    .await
    .unwrap();
    assert_eq!(report.violation_code, "own_rule");
    let refused = delete(w.hr, "own_rule").await.unwrap_err();
    assert_eq!(first_detail(&refused), ("violation_code", "IN_USE"));
    let unused = ViolationTypeInput {
        code: "unused_rule".into(),
        category: "BEHAVIOUR".into(),
        name_ar: "قاعدة".into(),
        name_en: "Unused rule".into(),
        penalties: vec![Penalty::warning()],
        active: true,
        severity: None,
        attachments_required: None,
        reason_required: None,
        applies_to: None,
    };
    for _ in 0..2 {
        types::create(&w.discipline, &hr, &meta(), &unused)
            .await
            .unwrap();
        delete(w.hr, "unused_rule").await.unwrap();
    }
    assert_eq!(
        delete(w.hr, "unused_rule").await.unwrap_err().code,
        ErrorCode::NotFound
    );

    // For everyone but the junior, and only with a file.
    let chosen = Audience {
        exclude: vec![w.junior],
        ..Audience::default()
    };
    let narrow = save(ViolationTypeUpdate {
        attachments_required: Some(true),
        applies_to: Some(chosen.clone()),
        ..as_saved(&back)
    })
    .await
    .unwrap();
    assert_eq!(narrow.applies_to, Some(chosen.clone()));
    // An older client saves the rule without knowing of them: they stay.
    let kept = save(as_saved(&narrow)).await.unwrap();
    assert_eq!(kept.applies_to, Some(chosen));
    assert!(kept.attachments_required);
    assert!(rule_of(w.hr, Some(w.senior)).await.unwrap().is_some());
    assert!(rule_of(w.hr, Some(w.junior)).await.unwrap().is_none());
    let denied = rule_of(w.staff, Some(w.junior)).await.unwrap_err();
    assert_eq!(denied.code, ErrorCode::Forbidden);
    let record = |employee: Uuid| {
        let (w, hr) = (&w, &hr);
        async move {
            let input = violation(employee, code, day(2026, 12, 2));
            discipline::violations::record(&w.discipline, hr, &meta(), &input)
                .await
                .unwrap_err()
        }
    };
    let report = |employee: Uuid| {
        let (w, hr) = (&w, &hr);
        async move {
            reports::create(&w.discipline, hr, &meta(), &report_of(employee, None))
                .await
                .unwrap_err()
        }
    };
    let not_his = ("violation_code", "NOT_FOR_EMPLOYEE");
    let no_file = ("attachment_file_ids", "REQUIRED");
    assert_eq!(first_detail(&record(w.junior).await), not_his);
    assert_eq!(first_detail(&report(w.junior).await), not_his);
    assert_eq!(first_detail(&record(w.senior).await), no_file);
    assert_eq!(first_detail(&report(w.senior).await), no_file);

    // A group it names must exist, and is in use as long as it names it.
    let group = Uuid::from_u128(7);
    let refused = save(ViolationTypeUpdate {
        applies_to: Some(Audience {
            group_ids: vec![group],
            ..Audience::default()
        }),
        ..as_saved(&kept)
    })
    .await
    .unwrap_err();
    assert_eq!(
        first_detail(&refused),
        ("applies_to.group_ids[0]", "NOT_FOUND")
    );
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE discipline_violation_types SET applies_to = jsonb_build_object('group_ids', jsonb_build_array($3::text)) \
         WHERE tenant_id = $1 AND code = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(code)
    .bind(group.to_string())
    .execute(&mut *tx)
    .await
    .unwrap();
    let source = discipline::audience::RuleGroupUses;
    let uses = source.uses_of(&mut tx, group).await.unwrap();
    assert_eq!(uses.len(), 1);
    assert_eq!(uses[0].code.as_deref(), Some(code));
    let other = source.uses_of(&mut tx, Uuid::from_u128(8)).await.unwrap();
    assert!(other.is_empty());
    tx.rollback().await.unwrap();
    w.db.drop_database().await;
}

/// T-0299: the categories are the company's own, with a name in each language; a rule takes only one that is there.
#[tokio::test]
async fn a_company_names_its_own_categories() {
    let w = world().await;
    let hr = caller(&w.hr);
    let codes = |who: Principal| {
        let w = &w;
        async move {
            categories::list(&w.discipline, &caller(&who))
                .await
                .map(|list| {
                    list.items
                        .into_iter()
                        .map(|one| one.code)
                        .collect::<Vec<_>>()
                })
        }
    };
    let add = |code: Option<&str>, name_ar: &str| {
        let (w, hr) = (&w, &hr);
        let input = ViolationCategoryInput {
            code: code.map(str::to_owned),
            name_ar: name_ar.to_owned(),
            name_en: "Vehicles".into(),
        };
        async move { categories::create(&w.discipline, hr, &meta(), &input).await }
    };
    let delete = |code: String| {
        let (w, hr) = (&w, &hr);
        async move { categories::delete(&w.discipline, hr, &meta(), &code).await }
    };
    let ready = ["BEHAVIOUR", "WORK_HOURS", "WORK_ORGANISATION"];
    assert_eq!(codes(w.staff).await.unwrap(), ready);

    let refused = add(None, " ").await.unwrap_err();
    assert_eq!(first_detail(&refused), ("name_ar", "INVALID_LENGTH"));
    let refused = add(Some("WORK_HOURS"), "فئة").await.unwrap_err();
    assert_eq!(first_detail(&refused), ("code", "DUPLICATE"));
    let own = add(None, " المركبات ").await.unwrap();
    assert_eq!(own.name_ar, "المركبات");
    // Also a ready one gets other names.
    let named = categories::update(
        &w.discipline,
        &hr,
        &meta(),
        "BEHAVIOUR",
        &ViolationCategoryUpdate {
            name_ar: "السلوك".into(),
            name_en: "Behaviour".into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (named.code.as_str(), named.name_en.as_str()),
        ("BEHAVIOUR", "Behaviour")
    );
    let input = ViolationCategoryInput {
        code: None,
        name_ar: "فئة".into(),
        name_en: "Own".into(),
    };
    let refused = categories::create(&w.discipline, &caller(&w.staff), &meta(), &input)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);

    // A rule goes only into a category that is there, and holds it.
    let rule = types::list(&w.discipline, &hr, None)
        .await
        .unwrap()
        .items
        .into_iter()
        .find(|rule| rule.code == "absence_day")
        .unwrap();
    let move_to = |category: &str| {
        let (w, hr) = (&w, &hr);
        let input = ViolationTypeUpdate {
            category: category.to_owned(),
            ..as_saved(&rule)
        };
        async move { types::update(&w.discipline, hr, &meta(), "absence_day", &input).await }
    };
    let refused = move_to("NOT_THERE").await.unwrap_err();
    assert_eq!(first_detail(&refused), ("category", "NOT_FOUND"));
    assert_eq!(move_to(&own.code).await.unwrap().category, own.code);
    let refused = delete(own.code.clone()).await.unwrap_err();
    assert_eq!(first_detail(&refused), ("category_code", "IN_USE"));
    move_to("WORK_HOURS").await.unwrap();
    delete(own.code.clone()).await.unwrap();
    assert_eq!(
        delete(own.code).await.unwrap_err().code,
        ErrorCode::NotFound
    );
    assert_eq!(codes(w.hr).await.unwrap(), ready);

    // A company from before the categories had names: the ready ones, and what its rules hold.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE discipline_violation_types SET category = 'VEHICLES' WHERE code = 'absence_day'",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("DELETE FROM discipline_categories WHERE tenant_id = $1")
        .bind(w.tenant.tenant_id.as_uuid())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        codes(w.hr).await.unwrap(),
        ["BEHAVIOUR", "VEHICLES", "WORK_HOURS", "WORK_ORGANISATION"]
    );

    // The switch changes nothing else, whatever somebody saved since the page was read.
    let named = types::update(
        &w.discipline,
        &hr,
        &meta(),
        "absence_day",
        &ViolationTypeUpdate {
            name_en: "Renamed by a colleague".into(),
            ..as_saved(&rule)
        },
    )
    .await
    .unwrap();
    let input = ViolationTypeActiveInput { active: false };
    let off = types::switch(&w.discipline, &hr, &meta(), "absence_day", input)
        .await
        .unwrap();
    assert!(named.active && !off.active);
    assert_eq!(off.name_en, "Renamed by a colleague");
    let refused = types::switch(
        &w.discipline,
        &caller(&w.staff),
        &meta(),
        "absence_day",
        input,
    )
    .await
    .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    w.db.drop_database().await;
}

/// A choice of the company, for what is recorded from now on.
async fn choose(w: &World, key: &str, value_type: &str, value: serde_json::Value) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) VALUES ($1, $2, $3, $4)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(key)
    .bind(value_type)
    .bind(value)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// T-0327: one rule for both, how long a violation counts as an earlier one and when it shows as expired. No money changes.
#[tokio::test]
async fn a_violation_expires_after_the_days_the_company_chose() {
    let w = world().await;
    choose(&w, "discipline.violation_expiry_days", "integer", 30.into()).await;
    let id = approved(&w, w.senior, "absence_day", day(2026, 12, 1)).await;
    // Today is 11 December: its last day.
    notified_at(&w, id, "2026-11-11T09:00:00Z").await;
    let page = PageRequest::new(None, None).unwrap();
    let all = ViolationLogFilter::default();
    let log = async |filter: &ViolationLogFilter| {
        discipline::log::list(&w.discipline, &caller(&w.hr), filter, &page)
            .await
            .unwrap()
    };
    let before = read(&w, id).await;
    assert_eq!(before.expires_on, Some(day(2026, 12, 11)));
    assert_eq!(repeats(&w).await, (1, 2));
    assert_eq!(log(&all).await.items[0].state, ViolationLogState::Closed);

    notified_at(&w, id, "2026-11-10T09:00:00Z").await;
    let after = read(&w, id).await;
    assert_eq!(after.expires_on, Some(day(2026, 12, 10)));
    assert_eq!(repeats(&w).await, (0, 1));
    assert_eq!(after.status, ViolationStatus::Approved);
    assert_eq!(
        (after.deduction_status, after.deduction_amount),
        (before.deduction_status, before.deduction_amount)
    );
    let only = ViolationLogFilter {
        state: Some(ViolationLogState::Expired),
        ..all.clone()
    };
    let found = log(&only).await;
    assert_eq!((found.total, found.items[0].id), (1, id));
    assert_eq!((found.counts.expired, found.counts.closed), (1, 0));
    assert_eq!(found.by_category.len(), 1);
    assert_eq!(found.by_category[0].category.as_deref(), Some("WORK_HOURS"));
    let timeline = discipline::case::timeline(&w.discipline, &caller(&w.hr), id)
        .await
        .unwrap();
    let expired = timeline
        .events
        .iter()
        .find(|event| event.kind == ViolationEventKind::Expired)
        .unwrap();
    // Midnight in Riyadh.
    assert_eq!(
        expired.at.as_datetime(),
        Utc.with_ymd_and_hms(2026, 12, 10, 21, 0, 0).unwrap()
    );
    // An exempted one does not count at all, so it does not expire either.
    exempted(&w, id, None).await.unwrap();
    assert_eq!(read(&w, id).await.expires_on, None);
    assert_eq!(log(&all).await.items[0].state, ViolationLogState::Exempted);
    w.db.drop_database().await;
}

/// T-0327: each rule says whether what happened must be written.
#[tokio::test]
async fn a_rule_may_do_without_a_reason() {
    let w = world().await;
    let hr = caller(&w.hr);
    let rule = types::list(&w.discipline, &hr, None)
        .await
        .unwrap()
        .items
        .into_iter()
        .find(|rule| rule.code == "absence_day")
        .unwrap();
    assert!(rule.reason_required, "as it always was");
    let silent = ViolationInput {
        investigation_notes: Some(" ".into()),
        ..violation(w.senior, "absence_day", day(2026, 12, 9))
    };
    let silent_report = ViolationReportInput {
        description: None,
        ..report_of(w.senior, None)
    };
    let refused = discipline::violations::record(&w.discipline, &hr, &meta(), &silent)
        .await
        .unwrap_err();
    assert_eq!(first_detail(&refused), ("investigation_notes", "REQUIRED"));
    let refused = reports::create(&w.discipline, &hr, &meta(), &silent_report)
        .await
        .unwrap_err();
    assert_eq!(first_detail(&refused), ("description", "REQUIRED"));

    let change = ViolationTypeUpdate {
        reason_required: Some(false),
        ..as_saved(&rule)
    };
    let saved = types::update(&w.discipline, &hr, &meta(), "absence_day", &change)
        .await
        .unwrap();
    assert!(!saved.reason_required);
    // Saved by an older page, which does not know it: it stays.
    let kept = types::update(
        &w.discipline,
        &hr,
        &meta(),
        "absence_day",
        &as_saved(&saved),
    )
    .await
    .unwrap();
    assert!(!kept.reason_required);
    let recorded = discipline::violations::record(&w.discipline, &hr, &meta(), &silent)
        .await
        .unwrap();
    assert_eq!(recorded.investigation_notes, None);
    let report = reports::create(&w.discipline, &hr, &meta(), &silent_report)
        .await
        .unwrap();
    assert_eq!(report.description, "");
    w.db.drop_database().await;
}

/// T-0327: the severities are the company's own. What holds one keeps it, also when it is switched off.
#[tokio::test]
async fn a_company_has_its_own_severities() {
    let w = world().await;
    let hr = caller(&w.hr);
    let codes = async || {
        severities::list(&w.discipline, &caller(&w.staff))
            .await
            .unwrap()
            .items
            .into_iter()
            .map(|one| one.code.as_str().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(codes().await, ["LOW", "MEDIUM", "HIGH"]);
    let new = |code: Option<&str>, position: Option<i32>| ViolationSeverityLevelInput {
        code: code.map(str::to_owned),
        name_ar: " شديدة ".into(),
        name_en: "Severe".into(),
        position,
    };
    let create = async |who: Principal, input: ViolationSeverityLevelInput| {
        severities::create(&w.discipline, &caller(&who), &meta(), &input).await
    };
    let refused = create(w.staff, new(None, None)).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    let refused = create(w.hr, new(Some("HIGH"), None)).await.unwrap_err();
    assert_eq!(first_detail(&refused), ("code", "DUPLICATE"));
    let refused = create(w.hr, new(None, Some(-1))).await.unwrap_err();
    assert_eq!(first_detail(&refused), ("position", "OUT_OF_RANGE"));
    let severe = create(w.hr, new(Some("SEVERE"), None)).await.unwrap();
    assert_eq!((severe.name_ar.as_str(), severe.position), ("شديدة", 40));
    // No two of the same name, in either language: lists show nothing else of them.
    let refused = create(w.hr, new(Some("TRIVIAL"), Some(5)))
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Conflict);
    assert_eq!(first_detail(&refused), ("name_ar", "DUPLICATE"));
    assert_eq!(refused.details[1].field, "name_en");
    let trivial = ViolationSeverityLevelInput {
        name_ar: "طفيفة".into(),
        ..new(Some("TRIVIAL"), Some(5))
    };
    let refused = create(w.hr, trivial.clone()).await.unwrap_err();
    assert_eq!(first_detail(&refused), ("name_en", "DUPLICATE"));
    let trivial = ViolationSeverityLevelInput {
        name_en: "Trivial".into(),
        ..trivial
    };
    create(w.hr, trivial).await.unwrap();
    assert_eq!(
        codes().await,
        ["TRIVIAL", "LOW", "MEDIUM", "HIGH", "SEVERE"]
    );

    let with = |code: &str, occurred| ViolationInput {
        severity: Some(ViolationSeverity::new(code)),
        ..violation(w.senior, "absence_day", occurred)
    };
    let record = async |input: ViolationInput| {
        discipline::violations::record(&w.discipline, &caller(&w.hr), &meta(), &input).await
    };
    let refused = record(with("NOT_THERE", day(2026, 12, 1)))
        .await
        .unwrap_err();
    assert_eq!(first_detail(&refused), ("severity", "UNKNOWN"));
    let of_high = record(with("HIGH", day(2026, 12, 1))).await.unwrap().id;
    let of_severe = record(with("SEVERE", day(2026, 12, 2))).await.unwrap().id;
    let off = ViolationSeverityLevelUpdate {
        name_ar: "بالغة".into(),
        name_en: "Grave".into(),
        active: false,
        position: None,
    };
    let changed = severities::update(&w.discipline, &hr, &meta(), "SEVERE", &off)
        .await
        .unwrap();
    assert_eq!(
        (changed.name_en.as_str(), changed.position, changed.active),
        ("Grave", 40, false)
    );
    // Renamed into another one it is refused, also into a switched off one; its own names are no others'.
    let rename = async |code: &str, name_ar: &str, name_en: &str| {
        let input = ViolationSeverityLevelUpdate {
            name_ar: name_ar.into(),
            name_en: name_en.into(),
            active: true,
            position: None,
        };
        severities::update(&w.discipline, &hr, &meta(), code, &input).await
    };
    let refused = rename("LOW", "منخفضة", " GRAVE ").await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::Conflict);
    assert_eq!(first_detail(&refused), ("name_en", "DUPLICATE"));
    rename("LOW", "منخفضة", "low").await.unwrap();
    let missing = severities::update(&w.discipline, &hr, &meta(), "NOT_THERE", &off)
        .await
        .unwrap_err();
    assert_eq!(missing.code, ErrorCode::NotFound);
    let refused = record(with("SEVERE", day(2026, 12, 3))).await.unwrap_err();
    assert_eq!(first_detail(&refused), ("severity", "INACTIVE"));
    // The log sorts by the company's order, and the old one still holds its severity.
    let filter = ViolationLogFilter {
        sort: ViolationLogSort::Severity,
        order: ViolationLogOrder::Desc,
        ..ViolationLogFilter::default()
    };
    let page = PageRequest::new(None, None).unwrap();
    let found = discipline::log::list(&w.discipline, &hr, &filter, &page)
        .await
        .unwrap();
    assert_eq!(
        found.items.iter().map(|one| one.id).collect::<Vec<_>>(),
        [of_severe, of_high]
    );
    assert_eq!(
        found.items[0].severity,
        Some(ViolationSeverity::new("SEVERE"))
    );
    w.db.drop_database().await;
}

/// What the task engine was told about the telling of violations, the oldest first.
async fn telling(w: &World) -> Vec<String> {
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let states = sqlx::query_scalar(
        "SELECT payload ->> 'state' FROM outbox_events WHERE tenant_id = $1 AND event_type = 'record.state_changed' \
           AND payload ->> 'record_type' = 'VIOLATION' ORDER BY occurred_at",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    states
}

async fn own_violations(w: &World, who: &Principal) -> Vec<Uuid> {
    let page = PageRequest {
        limit: 50,
        cursor: None,
    };
    discipline::violations::list_own(&w.discipline, &caller(who), None, &page)
        .await
        .unwrap()
        .items
        .into_iter()
        .map(|one| one.id)
        .collect()
}

/// The requests and records the approvals keep from `who`.
async fn kept_requests(w: &World, who: &Principal) -> Vec<Uuid> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let directory = people::directory::PeopleDirectory;
    approvals::requests::untold_about(&mut tx, &directory, who.membership_id)
        .await
        .unwrap()
}

/// `who`, the employee of `violation`, finds nothing of it: not in his own list, by its id, in its course or through its request.
async fn he_finds_nothing_of(
    w: &World,
    who: &Principal,
    violation: &discipline::violations::Violation,
) {
    let me = caller(who);
    let missing = |error: AppError| assert_eq!(error.code, ErrorCode::NotFound);
    let id = violation.id;
    assert!(!own_violations(w, who).await.contains(&id));
    missing(
        discipline::case::get_own(&w.discipline, &me, id)
            .await
            .unwrap_err(),
    );
    missing(
        discipline::case::timeline_own(&w.discipline, &me, id)
            .await
            .unwrap_err(),
    );
    missing(
        discipline::violations::get(&w.discipline, &me, id)
            .await
            .unwrap_err(),
    );
    missing(
        discipline::case::timeline(&w.discipline, &me, id)
            .await
            .unwrap_err(),
    );
    missing(
        discipline::log::get(&w.discipline, &me, id, &ViolationLogFilter::default())
            .await
            .unwrap_err(),
    );
    let request = violation.approval_request_id.unwrap();
    missing(
        approvals::requests::get(&w.generic, &me, request)
            .await
            .unwrap_err(),
    );
    let kept = kept_requests(w, who).await;
    assert!(kept.contains(&id) && kept.contains(&request));
}

/// T-0327: also who reads every violation finds nothing of his own before he was told, nor its place among the others; and nobody
/// but the others is told that nobody can tell him.
#[tokio::test]
async fn hr_finds_nothing_of_a_violation_of_its_own_before_it_was_told() {
    let w = world().await;
    choose(&w, "discipline.tell_by_task", "boolean", true.into()).await;
    let hr2 = w.hr2;
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    sqlx::query("UPDATE employees SET membership_id = $2 WHERE id = $1")
        .bind(w.junior)
        .bind(hr2.membership_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let input = violation(w.junior, "absence_day", day(2026, 12, 9));
    let his = discipline::violations::record(&w.discipline, &caller(&w.hr), &meta(), &input)
        .await
        .unwrap();
    he_finds_nothing_of(&w, &hr2, &his).await;
    let error = discipline::case::tell(&w.discipline, &caller(&hr2), &meta(), his.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let page = PageRequest {
        limit: 50,
        cursor: None,
    };
    let log = async |who: &Principal| {
        discipline::log::list(
            &w.discipline,
            &caller(who),
            &ViolationLogFilter::default(),
            &page,
        )
        .await
        .unwrap()
    };
    let all = async |who: &Principal| {
        let filter = discipline::violations::ViolationFilter::default();
        discipline::violations::list(&w.discipline, &caller(who), filter, &page)
            .await
            .unwrap()
            .items
            .len()
    };
    let figures = async |who: Uuid| {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let (from, to) = (day(2026, 12, 1).as_naive(), day(2026, 12, 31).as_naive());
        discipline::reporting::violations_between(&mut tx, who, &[w.junior], from, to)
            .await
            .unwrap()
            .len()
    };
    let seen = log(&hr2).await;
    assert_eq!((seen.total, seen.counts.all, all(&hr2).await), (0, 0, 0));
    assert!(seen.by_category.is_empty());
    assert_eq!(figures(hr2.membership_id).await, 0);
    let seen = log(&w.hr).await;
    assert_eq!((seen.total, all(&w.hr).await), (1, 1));
    assert_eq!(figures(w.hr.membership_id).await, 1);
    assert_eq!(seen.items[0].telling, Some(ViolationTelling::ToTell));

    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    let today = day(2026, 12, 10).as_naive();
    discipline::case::nobody_to_tell(&mut tx, his.id, today)
        .await
        .unwrap();
    // Who may record on him hears of it at once and in the last days of the 30, never he himself.
    let mut warned = Vec::new();
    for later in [0, 1, 25, 26, 40] {
        let on = today + chrono::Duration::days(later);
        let (_, new) = discipline::case::warn_untold(&mut tx, None, on)
            .await
            .unwrap();
        warned.push(new > 0);
    }
    assert_eq!(warned, [false, false, true, false, false]);
    tx.commit().await.unwrap();
    let not_told = async |who: &Principal| {
        let kinds = kinds_for(&w, who.membership_id).await;
        kinds
            .iter()
            .filter(|kind| *kind == "VIOLATION_NOT_TOLD")
            .count()
    };
    assert_eq!((not_told(&w.hr).await, not_told(&hr2).await), (2, 0));
    let telling = async || log(&w.hr).await.items[0].telling;
    assert_eq!(telling().await, Some(ViolationTelling::NobodyToTell));
    discipline::case::tell(&w.discipline, &caller(&w.hr), &meta(), his.id)
        .await
        .unwrap();
    assert_eq!(telling().await, None);
    assert_eq!((log(&hr2).await.total, all(&hr2).await), (1, 1));
    assert_eq!(own_violations(&w, &hr2).await, [his.id]);
    w.db.drop_database().await;
}

/// T-0327: HR tells him instead of the system. His days to answer start with that, and nothing is approved before.
#[tokio::test]
async fn hr_tells_the_employee_when_the_company_chose_so() {
    let w = world().await;
    let hr = caller(&w.hr);
    let record = async |employee: Uuid, code: &str| {
        let input = violation(employee, code, day(2026, 12, 9));
        discipline::violations::record(&w.discipline, &caller(&w.hr), &meta(), &input)
            .await
            .unwrap()
    };
    let tell = async |who: Principal, id: Uuid| {
        discipline::case::tell(&w.discipline, &caller(&who), &meta(), id).await
    };
    let can_tell = async |id: Uuid| {
        discipline::log::get(
            &w.discipline,
            &caller(&w.hr),
            id,
            &ViolationLogFilter::default(),
        )
        .await
        .unwrap()
        .can_tell
    };
    let approve = async |request: Option<Uuid>| {
        decide_all(&w.generic, &w, request.unwrap(), Decision::Approve).await
    };
    // Recorded before the company chose: the system told him, and that stays so.
    let old = record(w.junior, "late_15_no_impact").await;
    choose(&w, "discipline.tell_by_task", "boolean", true.into()).await;
    let refused = tell(w.hr, old.id).await.unwrap_err();
    assert_eq!(first_detail(&refused), ("status", "NOT_TOLD_BY_HR"));
    assert!(!can_tell(old.id).await);
    assert!(telling(&w).await.is_empty());

    let one = record(w.senior, "absence_day").await;
    assert!(one.tell_by_task);
    assert_eq!((one.told_at, one.statement_due_on), (None, None));
    assert!(kinds_for(&w, w.staff.membership_id).await.is_empty());
    assert_eq!(telling(&w).await, ["TO_TELL"]);
    assert!(can_tell(one.id).await);
    he_finds_nothing_of(&w, &w.staff, &one).await;
    let text = StatementInput {
        text: "Synthetic statement.".into(),
    };
    let answer = async |id: Uuid| {
        discipline::case::submit_statement(&w.discipline, &caller(&w.staff), &meta(), id, &text)
            .await
    };
    assert_eq!(
        answer(one.id).await.unwrap_err().code,
        ErrorCode::NotFound,
        "he cannot answer what he was not told of"
    );
    let early = approve(one.approval_request_id).await.unwrap();
    assert_eq!(code_of(&early), Some(discipline::case::EMPLOYEE_NOT_TOLD));
    assert_eq!(
        tell(w.staff, one.id).await.unwrap_err().code,
        ErrorCode::Forbidden
    );
    w.clock
        .set(Utc.with_ymd_and_hms(2026, 12, 13, 9, 0, 0).unwrap());
    let told = tell(w.hr, one.id).await.unwrap();
    assert!(told.told_at.is_some());
    assert_eq!(told.statement_due_on, Some(day(2026, 12, 18)));
    assert!(!can_tell(one.id).await);
    let again = tell(w.hr, one.id).await.unwrap_err();
    assert_eq!(first_detail(&again), ("told_at", "ALREADY_TOLD"));
    assert_eq!(telling(&w).await, ["TO_TELL", "TOLD"]);
    let early = approve(one.approval_request_id).await.unwrap();
    assert_eq!(code_of(&early), Some("STATEMENT_WINDOW_OPEN"));
    assert!(
        kinds_for(&w, w.staff.membership_id).await.is_empty(),
        "he is not told twice"
    );
    // From now on it is his like every other one, with his days to answer.
    let his = discipline::case::get_own(&w.discipline, &caller(&w.staff), one.id)
        .await
        .unwrap();
    assert_eq!(his.statement_due_on, Some(day(2026, 12, 18)));
    assert_eq!(own_violations(&w, &w.staff).await, [one.id]);
    assert!(!kept_requests(&w, &w.staff).await.contains(&one.id));
    let timeline = discipline::case::timeline(&w.discipline, &hr, one.id)
        .await
        .unwrap();
    assert!(timeline.events.iter().any(|event| {
        event.kind == ViolationEventKind::ChargeNotified
            && event.actor_membership_id == Some(w.hr.membership_id)
    }));

    // He answers as soon as he was told, and it can be decided.
    answer(one.id).await.unwrap();
    assert!(approve(one.approval_request_id).await.is_none());
    drain(&w).await;
    let heard = kinds_for(&w, w.staff.membership_id).await;
    assert!(heard.contains(&"VIOLATION_DECIDED".to_owned()));

    // Rejected before he was told: nobody has to tell him of the charge any more, and he never hears of it.
    let three = record(w.senior, "late_30_no_impact").await;
    let request = three.approval_request_id.unwrap();
    assert!(
        decide_all(&w.generic, &w, request, Decision::Reject)
            .await
            .is_none()
    );
    // Decided, and the job that writes it on the violation has not run yet: too late to tell him.
    let refused = tell(w.hr, three.id).await.unwrap_err();
    assert_eq!(first_detail(&refused), ("status", "VIOLATION_NOT_PENDING"));
    drain(&w).await;
    assert_eq!(telling(&w).await.last().unwrap(), "NOT_TO_TELL");
    let refused = tell(w.hr, three.id).await.unwrap_err();
    assert_eq!(first_detail(&refused), ("status", "VIOLATION_NOT_PENDING"));
    assert_eq!(kinds_for(&w, w.staff.membership_id).await, heard);
    he_finds_nothing_of(&w, &w.staff, &three).await;
    assert_eq!(
        read(&w, three.id).await.status,
        ViolationStatus::Rejected,
        "HR still reads it"
    );

    // 30 days after the company learned of it he cannot be charged any more (Art. 69).
    let late = record(w.junior, "absence_day").await;
    let on_day = |days: i64| {
        let day = late.discovered_on.as_naive() + chrono::Duration::days(days);
        w.clock.set(day.and_hms_opt(9, 0, 0).unwrap().and_utc());
    };
    on_day(30);
    assert!(can_tell(late.id).await, "the 30th day still counts");
    on_day(31);
    assert!(!can_tell(late.id).await);
    let refused = tell(w.hr, late.id).await.unwrap_err();
    assert_eq!(
        first_detail(&refused),
        ("discovered_on", "DISCOVERED_OVER_30_DAYS_AGO")
    );
    w.db.drop_database().await;
}

/// T-0327 with T-0299: no task about a report that waits; HR gets one only once it is a violation.
#[tokio::test]
async fn nobody_is_to_tell_him_of_a_report_that_waits() {
    let w = world().await;
    choose(&w, "discipline.tell_by_task", "boolean", true.into()).await;
    let boss = manager(&w).await;
    let report = reports::create(
        &w.discipline,
        &caller(&boss),
        &meta(),
        &report_of(w.senior, None),
    )
    .await
    .unwrap();
    drain(&w).await;
    assert!(telling(&w).await.is_empty());
    let request = report.approval_request_id.unwrap();
    assert!(
        decide_all(&w.generic, &w, request, Decision::Approve)
            .await
            .is_none()
    );
    drain(&w).await;
    assert_eq!(telling(&w).await, ["TO_TELL"]);
    assert!(kinds_for(&w, w.staff.membership_id).await.is_empty());
    w.db.drop_database().await;
}
