//! T-0124 custody + discipline against a real PostgreSQL (TestDb), end to end.
//!
//! Custody: HR adds an asset, assigns it, the employee acknowledges in the app, reads his own
//! clearance (the EOS read sees the item), HR records the return, retires the asset; conflicts,
//! scope and database-level freezing.
//!
//! Discipline: the table is seeded on first use; preview; two late arrivals → warning then 5 % of
//! the daily wage (repeat count), a violation outside the 180-day window starts again at the 1st
//! step, a pending one counts; approvals decide (approve / reject) through the worker job; the
//! December payroll run deducts the approved money penalty and the lock marks it deducted; the
//! table as data (edit does not change recorded penalties), validation, permissions, tenant
//! isolation. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use approvals::Approvals;
use approvals::requests::{Decision, DecisionInput, RequestStatus};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use custody::Custody;
use custody::assets::{AssetCategory, AssetInput, AssetStatus, AssetUpdate};
use custody::assignments::{
    AcknowledgeInput, AcknowledgedVia, AssignmentFilter, AssignmentInput, AssignmentStatus,
    Condition, ReturnInput,
};
use db::testing::TestDb;
use discipline::Discipline;
use discipline::rules::{Penalty, PenaltyKind};
use discipline::types::ViolationTypeUpdate;
use discipline::violations::{
    DeductionStatus, PenaltyPreviewInput, ViolationFilter, ViolationInput, ViolationStatus,
};
use jobs::{Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{CivilDate, ErrorCode, FakeClock, Money, PageRequest, TenantContext};
use payroll::Payroll;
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
    custody: Custody,
    discipline: Discipline,
    payroll: Payroll,
    owner: Principal,
    hr: Principal,
    /// A second HR administrator (decides what `hr` recorded: a requester never decides).
    hr2: Principal,
    staff: Principal,
    entity: Uuid,
    /// Hired 2020-01-01, basic 10 000 SAR, linked to `staff`.
    senior: Uuid,
    /// Hired 2025-06-01, basic 8 000 SAR.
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
        ("SAU01", "2020-01-01", 1_000_000i64),
        ("SAU02", "2025-06-01", 800_000),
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
    tx.commit().await.unwrap();
    // 2026-12-11 12:00 Riyadh.
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    World {
        custody: Custody::new(db.app_user().clone(), clock.clone()),
        discipline: Discipline::new(db.app_user().clone(), clock.clone()),
        payroll: Payroll::new(
            db.app_user().clone(),
            clock,
            Arc::new(leave::calendar::LeaveCalendar),
            None,
        ),
        db,
        tenant,
        owner,
        hr,
        hr2,
        staff,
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
        WorkerConfig::new("custody-discipline-test"),
    )
    .unwrap();
    for _ in 0..30 {
        if worker.run_once().await.unwrap() == 0 {
            break;
        }
    }
}

/// Decides `request` until it leaves IN_APPROVAL, by whichever of `deciders` may decide the step.
async fn decide_all(
    engine: &Approvals,
    w: &World,
    request: Uuid,
    decision: Decision,
    deciders: &[&Principal],
) {
    for _ in 0..4 {
        let detail = approvals::requests::get(engine, &caller(&w.owner), request)
            .await
            .unwrap();
        if detail.request.status != RequestStatus::InApproval {
            return;
        }
        let mut decided = false;
        for principal in deciders {
            let result = approvals::requests::decide(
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
            .await;
            if result.is_ok() {
                decided = true;
                break;
            }
        }
        assert!(decided, "nobody could decide the step");
    }
}

async fn payslip_line(w: &World, run: Uuid, employee: Uuid, code: &str) -> Option<i64> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let lines: serde_json::Value = sqlx::query_scalar(
        "SELECT lines FROM payroll_payslips WHERE tenant_id = $1 AND run_id = $2 AND employee_id = $3",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(run)
    .bind(employee)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    lines
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["code"] == code)
        .map(|l| l["amount"].as_i64().unwrap())
}

/// The SQLSTATE of a statement run as app_user in the tenant (None = it succeeded).
async fn sqlstate_of(w: &World, sql: &'static str, id: Uuid) -> Option<String> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let result = sqlx::query(sql).bind(id).execute(&mut *tx).await;
    match result {
        Ok(_) => None,
        Err(sqlx::Error::Database(error)) => error.code().map(|c| c.into_owned()),
        Err(other) => panic!("unexpected error {other}"),
    }
}

#[tokio::test]
async fn custody_end_to_end() {
    let w = world().await;
    let (hr, staff) = (caller(&w.hr), caller(&w.staff));
    let page = PageRequest::new(None, None).unwrap();
    let laptop = AssetInput {
        asset_code: "LT-0001".into(),
        category: AssetCategory::Laptop,
        type_id: None,
        name: "Laptop 14\"".into(),
        serial_number: Some("SN-SYNTH-1".into()),
        value: Some(Money::from_halalas(450_000)),
        note: None,
    };
    let asset = custody::assets::create(&w.custody, &hr, &meta(), &laptop)
        .await
        .unwrap();
    assert_eq!(asset.status, AssetStatus::Available);
    let error = custody::assets::create(&w.custody, &hr, &meta(), &laptop)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(error.details[0].code, "DUPLICATE");
    // The catalog is HR's.
    let error = custody::assets::list(&w.custody, &staff, Default::default(), &page)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);

    // --- assign ---------------------------------------------------------------------------------
    let input = AssignmentInput {
        asset_id: asset.id,
        employee_id: w.senior,
        assigned_on: day(2026, 12, 1),
        condition: Condition::Good,
        signed_form: false,
        note: Some("synthetic".into()),
        expected_return_on: None,
        accessories: None,
        request_id: None,
    };
    let error = custody::assignments::assign(
        &w.custody,
        &hr,
        &meta(),
        &AssignmentInput {
            condition: Condition::Lost,
            assigned_on: day(2026, 12, 12),
            ..input.clone()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    let codes: Vec<_> = error.details.iter().map(|d| d.code.as_str()).collect();
    assert_eq!(codes, vec!["IN_THE_FUTURE", "INVALID_VALUE"]);
    // Staff cannot hand out custody.
    let error = custody::assignments::assign(&w.custody, &staff, &meta(), &input)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let assignment = custody::assignments::assign(&w.custody, &hr, &meta(), &input)
        .await
        .unwrap();
    assert_eq!(assignment.status, AssignmentStatus::Open);
    assert!(!assignment.acknowledged);
    // T-0130: the employee's own user is told (kind + the assignment, no asset text).
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let told: Vec<(String, Uuid)> = sqlx::query_as(
        "SELECT kind, entity_id FROM notifications WHERE tenant_id = $1 AND recipient_membership_id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.staff.membership_id)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(told, vec![("CUSTODY_ASSIGNED".to_owned(), assignment.id)]);
    let held = custody::assets::get(&w.custody, &hr, asset.id)
        .await
        .unwrap();
    assert_eq!(held.status, AssetStatus::Assigned);
    assert_eq!(held.current_employee_id, Some(w.senior));
    let error = custody::assignments::assign(
        &w.custody,
        &hr,
        &meta(),
        &AssignmentInput {
            employee_id: w.junior,
            ..input.clone()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.details[0].code, "NOT_AVAILABLE");

    // --- acknowledge: the employee himself --------------------------------------------------------
    let acknowledged = custody::assignments::acknowledge(
        &w.custody,
        &staff,
        &meta(),
        assignment.id,
        &AcknowledgeInput::default(),
    )
    .await
    .unwrap();
    assert!(acknowledged.acknowledged);
    assert_eq!(
        acknowledged.acknowledged_via,
        Some(AcknowledgedVia::Employee)
    );
    let error = custody::assignments::acknowledge(
        &w.custody,
        &hr,
        &meta(),
        assignment.id,
        &AcknowledgeInput::default(),
    )
    .await
    .unwrap_err();
    assert_eq!(error.details[0].code, "ALREADY_ACKNOWLEDGED");

    // --- clearance --------------------------------------------------------------------------------
    let clearance = custody::clearance::clearance(&w.custody, &staff, w.senior)
        .await
        .unwrap();
    assert!(!clearance.cleared);
    assert_eq!(clearance.outstanding.len(), 1);
    assert_eq!(clearance.outstanding_value.halalas(), 450_000);
    let error = custody::clearance::clearance(&w.custody, &staff, w.junior)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    // What the end-of-service module calls.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let items = custody::clearance::outstanding_of(&mut tx, w.senior)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].asset_code, "LT-0001");
    assert_eq!(items[0].category, "LAPTOP");
    // Own list: allowed; the company list: HR only.
    let mine = custody::assignments::list(
        &w.custody,
        &staff,
        AssignmentFilter {
            employee_id: Some(w.senior),
            ..Default::default()
        },
        &page,
    )
    .await
    .unwrap();
    assert_eq!(mine.items.len(), 1);
    let error = custody::assignments::list(&w.custody, &staff, Default::default(), &page)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);

    // --- return, retire ---------------------------------------------------------------------------
    let error = custody::assets::retire(&w.custody, &hr, &meta(), asset.id)
        .await
        .unwrap_err();
    assert_eq!(error.details[0].code, "ASSIGNED");
    let back = ReturnInput {
        returned_on: day(2026, 12, 10),
        condition: Condition::Damaged,
        note: Some("screen cracked".into()),
        accessories_missing: None,
    };
    let error = custody::assignments::return_asset(
        &w.custody,
        &hr,
        &meta(),
        assignment.id,
        &ReturnInput {
            returned_on: day(2026, 11, 30),
            ..back.clone()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.details[0].code, "BEFORE_ASSIGNED_ON");
    let returned =
        custody::assignments::return_asset(&w.custody, &hr, &meta(), assignment.id, &back)
            .await
            .unwrap();
    assert_eq!(returned.status, AssignmentStatus::Returned);
    assert_eq!(returned.condition_in, Some(Condition::Damaged));
    let error = custody::assignments::return_asset(&w.custody, &hr, &meta(), assignment.id, &back)
        .await
        .unwrap_err();
    assert_eq!(error.details[0].code, "NOT_OPEN");
    let clearance = custody::clearance::clearance(&w.custody, &hr, w.senior)
        .await
        .unwrap();
    assert!(clearance.cleared);
    let retired = custody::assets::retire(&w.custody, &hr, &meta(), asset.id)
        .await
        .unwrap();
    assert_eq!(retired.status, AssetStatus::Retired);
    let error = custody::assets::update(
        &w.custody,
        &hr,
        &meta(),
        asset.id,
        &AssetUpdate {
            category: AssetCategory::Laptop,
            type_id: None,
            name: "x".into(),
            serial_number: None,
            value: None,
            note: None,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.details[0].code, "RETIRED");

    // --- the database freezes what must not change ------------------------------------------------
    assert_eq!(
        sqlstate_of(
            &w,
            "UPDATE custody_assignments SET return_note = 'changed' WHERE id = $1",
            assignment.id
        )
        .await
        .as_deref(),
        Some("23514")
    );
    assert_eq!(
        sqlstate_of(
            &w,
            "UPDATE custody_assets SET name = 'changed' WHERE id = $1",
            asset.id
        )
        .await
        .as_deref(),
        Some("23514")
    );
    assert_eq!(
        sqlstate_of(&w, "DELETE FROM custody_assets WHERE id = $1", asset.id)
            .await
            .as_deref(),
        Some("42501")
    );

    // --- tenant isolation -------------------------------------------------------------------------
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::HrAdmin,
    )
    .await;
    let error = custody::assets::get(&w.custody, &caller(&stranger), asset.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = custody::assignments::get(&w.custody, &caller(&stranger), assignment.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
}

/// Sets when the employee was notified of an approved penalty (Riyadh noon of `on`), and its
/// decision time — the Art. 68 window starts at the notification, else at the decision.
async fn notified(w: &World, id: Uuid, on: Option<&str>, decided: &str) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE discipline_violations SET notified_at = ($2::text::date + time '12:00') AT TIME ZONE 'Asia/Riyadh', \
         decided_at = ($3::text::date + time '12:00') AT TIME ZONE 'Asia/Riyadh' WHERE id = $1",
    )
    .bind(id)
    .bind(on)
    .bind(decided)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// The occurrence the table proposes for a `late_15_no_impact` of the senior on `occurred`.
async fn senior_late_occurrence(w: &World, occurred: CivilDate) -> i32 {
    discipline::violations::preview(
        &w.discipline,
        &caller(&w.hr),
        &PenaltyPreviewInput {
            employee_id: w.senior,
            violation_code: "late_15_no_impact".into(),
            occurred_on: occurred,
        },
    )
    .await
    .unwrap()
    .occurrence
}

fn violation(employee: Uuid, code: &str, occurred: CivilDate) -> ViolationInput {
    ViolationInput {
        employee_id: employee,
        violation_code: code.into(),
        occurred_on: occurred,
        discovered_on: None,
        investigation_notes: Some("Synthetic investigation: statement taken.".into()),
        occurred_time: None,
        severity: None,
        share_with_employee: None,
        attachment_file_ids: None,
    }
}

#[tokio::test]
async fn discipline_end_to_end() {
    let w = world().await;
    let (hr, staff) = (caller(&w.hr), caller(&w.staff));
    let engine = &w.discipline.approvals;
    let page = PageRequest::new(None, None).unwrap();

    // --- the table: seeded on first use, readable by everyone -------------------------------------
    let table = discipline::types::list(&w.discipline, &staff, None)
        .await
        .unwrap();
    assert_eq!(table.items.len(), discipline::rules::DEFAULT_TYPES.len());
    assert!(table.items.iter().all(|t| t.needs_verification));

    // --- preview + record with the repeat count ---------------------------------------------------
    let preview = discipline::violations::preview(
        &w.discipline,
        &hr,
        &PenaltyPreviewInput {
            employee_id: w.senior,
            violation_code: "late_15_no_impact".into(),
            occurred_on: day(2026, 11, 20),
        },
    )
    .await
    .unwrap();
    assert_eq!(preview.occurrence, 1);
    assert_eq!(preview.penalty, Penalty::warning());
    assert_eq!(preview.deduction_amount.halalas(), 0);
    assert!(
        preview
            .warnings
            .contains(&"TABLE_NEEDS_VERIFICATION".to_owned())
    );
    let error = discipline::violations::preview(
        &w.discipline,
        &staff,
        &PenaltyPreviewInput {
            employee_id: w.senior,
            violation_code: "late_15_no_impact".into(),
            occurred_on: day(2026, 11, 20),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);

    let first = discipline::violations::record(
        &w.discipline,
        &hr,
        &meta(),
        &violation(w.senior, "late_15_no_impact", day(2026, 11, 20)),
    )
    .await
    .unwrap();
    assert_eq!(first.status, ViolationStatus::PendingApproval);
    assert_eq!(first.deduction_status, DeductionStatus::None);
    // Labour Law Art. 68 (T-0128): a pending penalty was never notified, so it is no repeat yet.
    let pending_preview = discipline::violations::preview(
        &w.discipline,
        &hr,
        &PenaltyPreviewInput {
            employee_id: w.senior,
            violation_code: "late_15_no_impact".into(),
            occurred_on: day(2026, 12, 1),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (pending_preview.prior_count, pending_preview.occurrence),
        (0, 1)
    );
    decide_all(
        engine,
        &w,
        first.approval_request_id.unwrap(),
        Decision::Approve,
        &[&w.hr, &w.hr2, &w.owner],
    )
    .await;
    drain(&w).await;
    let approved = discipline::violations::get(&w.discipline, &hr, first.id)
        .await
        .unwrap();
    assert!(approved.notified_at.is_some());
    // Notified on 22 November (the decision job stamps the real time; pin it).
    notified(&w, first.id, Some("2026-11-22"), "2026-11-22").await;
    let second = discipline::violations::record(
        &w.discipline,
        &hr,
        &meta(),
        &violation(w.senior, "late_15_no_impact", day(2026, 12, 1)),
    )
    .await
    .unwrap();
    assert_eq!((second.prior_count, second.occurrence), (1, 2));
    assert_eq!(second.penalty, Penalty::deduction(500));
    // Basic 10 000 SAR: a day = 333.33 SAR; 5 % = 16.67 SAR.
    assert_eq!(second.daily_wage.halalas(), 33_333);
    assert_eq!(second.deduction_amount.halalas(), 1_667);
    assert_eq!(second.deduction_status, DeductionStatus::Pending);
    // Labour Law Art. 69 (T-0128): discovered more than 30 days ago (today is 11 December) → 422.
    let error = discipline::violations::record(
        &w.discipline,
        &hr,
        &meta(),
        &ViolationInput {
            discovered_on: Some(day(2026, 11, 10)),
            ..violation(w.senior, "late_15_no_impact", day(2026, 11, 1))
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    assert_eq!(
        (
            error.details[0].field.as_str(),
            error.details[0].code.as_str()
        ),
        ("discovered_on", "DISCOVERED_OVER_30_DAYS_AGO")
    );
    // Exactly 30 days ago is still allowed.
    let at_limit = discipline::violations::record(
        &w.discipline,
        &hr,
        &meta(),
        &ViolationInput {
            discovered_on: Some(day(2026, 11, 11)),
            ..violation(w.senior, "late_30_no_impact", day(2026, 11, 1))
        },
    )
    .await
    .unwrap();
    assert_eq!(at_limit.occurrence, 1);
    assert!(
        at_limit
            .warnings
            .iter()
            .all(|w| w != "DISCOVERED_OVER_30_DAYS_AGO")
    );
    // A third one in December while the second is still PENDING: only the notified (approved)
    // first one counts → the 2nd step again, not the 3rd.
    let third = discipline::violations::record(
        &w.discipline,
        &hr,
        &meta(),
        &violation(w.senior, "late_15_no_impact", day(2026, 12, 5)),
    )
    .await
    .unwrap();
    assert_eq!((third.prior_count, third.occurrence), (1, 2));
    assert_eq!(third.deduction_amount.halalas(), 1_667);
    // The 180 days run from the notification: notified 13 June is 181 days before 11 December
    // (outside), 14 June is 180 days (inside).
    notified(&w, first.id, Some("2026-06-13"), "2026-06-13").await;
    assert_eq!(senior_late_occurrence(&w, day(2026, 12, 11)).await, 1);
    notified(&w, first.id, Some("2026-06-14"), "2026-06-13").await;
    assert_eq!(senior_late_occurrence(&w, day(2026, 12, 11)).await, 2);
    // Without a notification time the decision time counts.
    notified(&w, first.id, None, "2026-11-22").await;
    assert_eq!(senior_late_occurrence(&w, day(2026, 12, 11)).await, 2);
    // Notified only after the new violation: no repeat.
    notified(&w, first.id, Some("2026-12-11"), "2026-11-22").await;
    assert_eq!(senior_late_occurrence(&w, day(2026, 12, 10)).await, 1);
    notified(&w, first.id, Some("2026-11-22"), "2026-11-22").await;
    // Absence of the junior (Annex 1 row 11, T-0128): half a day of a 8 000 SAR basic.
    let absence = discipline::violations::record(
        &w.discipline,
        &hr,
        &meta(),
        &violation(w.junior, "absence_day", day(2026, 12, 2)),
    )
    .await
    .unwrap();
    assert_eq!(absence.penalty, Penalty::deduction(5_000));
    assert_eq!(absence.deduction_amount.halalas(), 13_333);

    // Validation and permissions.
    let error = discipline::violations::record(
        &w.discipline,
        &hr,
        &meta(),
        &ViolationInput {
            investigation_notes: Some("  ".into()),
            ..violation(w.senior, "unknown_type", day(2026, 12, 12))
        },
    )
    .await
    .unwrap_err();
    let codes: Vec<_> = error.details.iter().map(|d| d.code.as_str()).collect();
    assert_eq!(codes, vec!["IN_THE_FUTURE", "BEFORE_OCCURRED_ON"]);
    let error = discipline::violations::record(
        &w.discipline,
        &hr,
        &meta(),
        &violation(w.senior, "unknown_type", day(2026, 12, 1)),
    )
    .await
    .unwrap_err();
    assert_eq!(error.details[0].code, "UNKNOWN");
    let error = discipline::violations::record(
        &w.discipline,
        &staff,
        &meta(),
        &violation(w.junior, "absence_day", day(2026, 12, 2)),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    // The employee reads his own violations only through the employee view (T-0131): the HR
    // views carry the investigation notes, so they refuse his own record; not the company's or
    // the junior's either.
    let error = discipline::violations::get(&w.discipline, &staff, second.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let error = discipline::violations::list(
        &w.discipline,
        &staff,
        ViolationFilter {
            employee_id: Some(w.senior),
            status: None,
        },
        &page,
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    // HR still reads the notes.
    let as_hr = discipline::violations::get(&w.discipline, &hr, second.id)
        .await
        .unwrap();
    assert_eq!(as_hr.investigation_notes, second.investigation_notes);
    let error = discipline::violations::get(&w.discipline, &staff, absence.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let error = discipline::violations::list(&w.discipline, &staff, Default::default(), &page)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let mine = discipline::violations::list_own(&w.discipline, &staff, None, &page)
        .await
        .unwrap();
    assert_eq!(mine.items.len(), 4);
    assert!(mine.items.iter().all(|v| v.employee_id == w.senior));

    // --- approvals: approve the second (the first is approved above), reject the absence ----------
    decide_all(
        engine,
        &w,
        second.approval_request_id.unwrap(),
        Decision::Approve,
        &[&w.hr, &w.hr2, &w.owner],
    )
    .await;
    decide_all(
        engine,
        &w,
        absence.approval_request_id.unwrap(),
        Decision::Reject,
        &[&w.hr, &w.hr2, &w.owner],
    )
    .await;
    drain(&w).await;
    let second = discipline::violations::get(&w.discipline, &hr, second.id)
        .await
        .unwrap();
    assert_eq!(second.status, ViolationStatus::Approved);
    assert_eq!(second.deduction_status, DeductionStatus::Scheduled);
    assert_eq!(second.deduct_month.as_deref(), Some("2026-12"));
    let first = discipline::violations::get(&w.discipline, &hr, first.id)
        .await
        .unwrap();
    assert_eq!(first.status, ViolationStatus::Approved);
    assert_eq!(first.deduction_status, DeductionStatus::None);
    let absence = discipline::violations::get(&w.discipline, &hr, absence.id)
        .await
        .unwrap();
    assert_eq!(absence.status, ViolationStatus::Rejected);
    assert_eq!(absence.deduction_status, DeductionStatus::Cancelled);

    // --- payroll: a November run does not take the December penalty; December does -----------------
    let november = create_run(
        &w.payroll,
        &hr,
        &meta(),
        &PayrollRunInput {
            legal_entity_id: w.entity,
            month: "2026-11".to_owned(),
        },
    )
    .await
    .unwrap();
    payroll::runs::calculate_run(&w.payroll, &hr, &meta(), november.id)
        .await
        .unwrap();
    assert_eq!(
        payslip_line(&w, november.id, w.senior, "DISCIPLINARY_DEDUCTION").await,
        None
    );
    let run = create_run(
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
    payroll::runs::calculate_run(&w.payroll, &hr, &meta(), run.id)
        .await
        .unwrap();
    assert_eq!(
        payslip_line(&w, run.id, w.senior, "DISCIPLINARY_DEDUCTION").await,
        Some(1_667)
    );
    assert_eq!(
        payslip_line(&w, run.id, w.junior, "DISCIPLINARY_DEDUCTION").await,
        None
    );
    // Recalculating keeps exactly one hold.
    payroll::runs::calculate_run(&w.payroll, &hr, &meta(), run.id)
        .await
        .unwrap();
    assert_eq!(
        payslip_line(&w, run.id, w.senior, "DISCIPLINARY_DEDUCTION").await,
        Some(1_667)
    );
    let held = discipline::violations::get(&w.discipline, &hr, second.id)
        .await
        .unwrap();
    assert_eq!(held.deduction_status, DeductionStatus::InPayroll);
    assert_eq!(held.payroll_run_id, Some(run.id));
    let reviewed = payroll::runs::review(&w.payroll, &hr, &meta(), run.id)
        .await
        .unwrap();
    decide_all(
        &w.payroll.attendance.approvals,
        &w,
        reviewed.approval_request_id.unwrap(),
        Decision::Approve,
        &[&w.owner],
    )
    .await;
    drain(&w).await;
    let locked = payroll::runs::lock(&w.payroll, &hr, &meta(), run.id)
        .await
        .unwrap();
    assert_eq!(locked.status, RunStatus::Locked);
    let deducted = discipline::violations::get(&w.discipline, &hr, second.id)
        .await
        .unwrap();
    assert_eq!(deducted.deduction_status, DeductionStatus::Deducted);
    // The November run, recalculated now, still does not take it.
    payroll::runs::calculate_run(&w.payroll, &hr, &meta(), november.id)
        .await
        .unwrap();
    assert_eq!(
        payslip_line(&w, november.id, w.senior, "DISCIPLINARY_DEDUCTION").await,
        None
    );

    // --- the table as data: an edit does not change recorded penalties ----------------------------
    let edit = ViolationTypeUpdate {
        category: "WORK_HOURS".into(),
        name_ar: "تأخر".into(),
        name_en: "Late".into(),
        penalties: vec![
            Penalty::deduction(1_000),
            Penalty::deduction(2_000),
            Penalty::suspension(1),
            Penalty::dismissal(true),
        ],
        active: true,
        severity: None,
        attachments_required: None,
        reason_required: None,
        applies_to: None,
    };
    let error =
        discipline::types::update(&w.discipline, &staff, &meta(), "late_15_no_impact", &edit)
            .await
            .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let edited = discipline::types::update(&w.discipline, &hr, &meta(), "late_15_no_impact", &edit)
        .await
        .unwrap();
    assert!(!edited.needs_verification);
    let unchanged = discipline::violations::get(&w.discipline, &hr, first.id)
        .await
        .unwrap();
    assert_eq!(unchanged.penalty.kind, PenaltyKind::WrittenWarning);
    let error = discipline::types::update(
        &w.discipline,
        &hr,
        &meta(),
        "late_15_no_impact",
        &ViolationTypeUpdate {
            penalties: vec![Penalty::deduction(60_000); 4],
            ..edit.clone()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.details[0].code, "DEDUCTION_BP_OUT_OF_RANGE");

    // --- the database freezes what must not change ------------------------------------------------
    assert_eq!(
        sqlstate_of(
            &w,
            "UPDATE discipline_violations SET deduction_amount = 1 WHERE id = $1",
            first.id
        )
        .await
        .as_deref(),
        Some("42501")
    );
    assert_eq!(
        sqlstate_of(
            &w,
            "UPDATE discipline_violations SET status = 'PENDING_APPROVAL' WHERE id = $1",
            first.id
        )
        .await
        .as_deref(),
        Some("23514")
    );
    assert_eq!(
        sqlstate_of(
            &w,
            "UPDATE discipline_violations SET payroll_run_id = NULL WHERE id = $1",
            second.id
        )
        .await
        .as_deref(),
        Some("23514")
    );

    // --- tenant isolation -------------------------------------------------------------------------
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::HrAdmin,
    )
    .await;
    let error = discipline::violations::get(&w.discipline, &caller(&stranger), second.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let foreign = discipline::types::list(&w.discipline, &caller(&stranger), None)
        .await
        .unwrap();
    assert!(foreign.items.iter().all(|t| t.needs_verification));
}

/// Absence of 11 to 14 days: the official schedule dismisses at the 3rd offence. A company that still
/// has the old default gets the right one; a row its HR saved and a recorded penalty stay.
#[tokio::test]
async fn absence_of_11_to_14_days_dismisses_at_the_third_offence() {
    const CODE: &str = "absence_11_14_days";
    const OLD: &str = "UPDATE discipline_violation_types SET penalties = jsonb_build_array(penalties->0, \
                       penalties->2, penalties->2, penalties->2) WHERE code = $1 RETURNING penalties";
    let w = world().await;
    let hr = caller(&w.hr);
    let steps = async || -> Vec<PenaltyKind> {
        let table = discipline::types::list(&w.discipline, &hr, None)
            .await
            .unwrap();
        let row = table.items.into_iter().find(|t| t.code == CODE).unwrap();
        row.penalties.iter().map(|p| p.kind).collect()
    };
    let old_default = async || {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let _: serde_json::Value = sqlx::query_scalar(OLD)
            .bind(CODE)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    };
    let dismissal = PenaltyKind::DismissalWithoutAward;
    let right = vec![
        PenaltyKind::Deduction,
        PenaltyKind::DeferPromotion,
        dismissal,
        dismissal,
    ];
    let wrong = vec![PenaltyKind::Deduction, dismissal, dismissal, dismissal];
    // A new company.
    assert_eq!(steps().await, right);

    // A penalty is recorded, then the company is put back on the old default: the next use corrects
    // the table and leaves the recorded penalty.
    let recorded = discipline::violations::record(
        &w.discipline,
        &hr,
        &meta(),
        &violation(w.junior, CODE, day(2026, 12, 2)),
    )
    .await
    .unwrap();
    old_default().await;
    assert_eq!(steps().await, right);
    let kept = discipline::violations::get(&w.discipline, &hr, recorded.id)
        .await
        .unwrap();
    assert_eq!(kept.penalty, recorded.penalty);

    // The same steps saved by HR are the company's own rule.
    old_default().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE discipline_violation_types SET needs_verification = false WHERE code = $1")
        .bind(CODE)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(steps().await, wrong);
}

/// T-0136 (decision t131-2): an HR user whose own membership is linked to an employee never reads
/// the investigation notes on that employee's violations through the HR views (record, get, list
/// by employee, company list); every other field stays, other employees' notes stay visible, an
/// HR user without an employee link reads all notes, and another tenant still sees nothing.
#[tokio::test]
async fn hr_never_reads_the_notes_on_his_own_violations() {
    let w = world().await;
    let (hr, hr2) = (caller(&w.hr), caller(&w.hr2));
    let page = PageRequest::new(None, None).unwrap();
    let notes = Some("Synthetic investigation: statement taken.");
    // hr2 (HR administrator) is the junior employee.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    people::directory::seed_user_link(&mut tx, w.junior, w.hr2.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let about_hr2 = discipline::violations::record(
        &w.discipline,
        &hr,
        &meta(),
        &violation(w.junior, "absence_day", day(2026, 12, 2)),
    )
    .await
    .unwrap();
    let about_senior = discipline::violations::record(
        &w.discipline,
        &hr2,
        &meta(),
        &violation(w.senior, "late_15_no_impact", day(2026, 12, 1)),
    )
    .await
    .unwrap();
    // The recorder of another employee's violation gets the notes back.
    assert_eq!(about_senior.investigation_notes.as_deref(), notes);

    // His own violation: the notes are hidden, the rest is there.
    let own = discipline::violations::get(&w.discipline, &hr2, about_hr2.id)
        .await
        .unwrap();
    assert_eq!(own.investigation_notes, None);
    assert_eq!(own.violation_code, "absence_day");
    assert_eq!(own.penalty, about_hr2.penalty);
    assert_eq!(own.deduction_amount, about_hr2.deduction_amount);
    assert_eq!(own.status, ViolationStatus::PendingApproval);
    let by_employee = discipline::violations::list(
        &w.discipline,
        &hr2,
        ViolationFilter {
            employee_id: Some(w.junior),
            status: None,
        },
        &page,
    )
    .await
    .unwrap();
    assert_eq!(by_employee.items.len(), 1);
    assert_eq!(by_employee.items[0].investigation_notes, None);
    // The company list: his own row blank, the senior's notes visible.
    let all = discipline::violations::list(&w.discipline, &hr2, Default::default(), &page)
        .await
        .unwrap();
    assert_eq!(all.items.len(), 2);
    for v in &all.items {
        assert_eq!(v.investigation_notes.is_none(), v.employee_id == w.junior);
    }
    // Another employee's violation: visible to him.
    let other = discipline::violations::get(&w.discipline, &hr2, about_senior.id)
        .await
        .unwrap();
    assert_eq!(other.investigation_notes.as_deref(), notes);

    // An HR user without an employee link reads every note, hr2's included.
    let as_hr = discipline::violations::get(&w.discipline, &hr, about_hr2.id)
        .await
        .unwrap();
    assert_eq!(as_hr.investigation_notes.as_deref(), notes);
    let all = discipline::violations::list(&w.discipline, &hr, Default::default(), &page)
        .await
        .unwrap();
    assert_eq!(all.items.len(), 2);
    assert!(all.items.iter().all(|v| v.investigation_notes.is_some()));

    // Tenant isolation unchanged.
    let foreign = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        foreign,
        DefaultRole::HrAdmin,
    )
    .await;
    let stranger = caller(&stranger);
    let error = discipline::violations::get(&w.discipline, &stranger, about_senior.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let theirs = discipline::violations::list(&w.discipline, &stranger, Default::default(), &page)
        .await
        .unwrap();
    assert!(theirs.items.is_empty());
}

fn detail_code(error: &kernel::AppError) -> Option<&str> {
    error.details.first().map(|d| d.code.as_str())
}

async fn link(w: &World, employee: Uuid, membership: Uuid) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    people::directory::seed_user_link(&mut tx, employee, membership)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// T-0136 (orch decision, conflict of interest): nobody records a violation on his own employee
/// record, and nobody cancels the penalty request of a violation about himself — not through the
/// discipline engine, not through the generic approvals engine the api's cancel endpoint uses, and
/// not as the company owner. A colleague with `cancel_any` still cancels it, and an employee still
/// cancels his own leave request through the same generic engine.
#[tokio::test]
async fn nobody_records_or_cancels_his_own_penalty() {
    let w = world().await;
    let (hr, hr2, owner) = (caller(&w.hr), caller(&w.hr2), caller(&w.owner));
    // hr2 (HR administrator) is the junior employee.
    link(&w, w.junior, w.hr2.membership_id).await;
    // The engine exactly as the api's `/v1/approvals/*` routes build it.
    let generic = Approvals::new(
        w.db.app_user().clone(),
        Arc::new(people::directory::PeopleDirectory),
        w.discipline.approvals.clock.clone(),
    )
    .with_cancel_guard(discipline::cancel_guard());
    let cancel = approvals::requests::CancelInput { comment: None };

    // (a) Record (and preview) on himself: refused, nothing written.
    let own = violation(w.junior, "absence_day", day(2026, 12, 2));
    let error = discipline::violations::record(&w.discipline, &hr2, &meta(), &own)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    assert_eq!(detail_code(&error), Some(discipline::OWN_VIOLATION_RECORD));
    let error = discipline::violations::preview(
        &w.discipline,
        &hr2,
        &PenaltyPreviewInput {
            employee_id: w.junior,
            violation_code: "absence_day".into(),
            occurred_on: day(2026, 12, 2),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(detail_code(&error), Some(discipline::OWN_VIOLATION_RECORD));
    let page = PageRequest::new(None, None).unwrap();
    let none = discipline::violations::list(&w.discipline, &hr, Default::default(), &page)
        .await
        .unwrap();
    assert!(none.items.is_empty());

    // A colleague records it: fine.
    let recorded = discipline::violations::record(&w.discipline, &hr, &meta(), &own)
        .await
        .unwrap();
    let request_id = recorded.approval_request_id.unwrap();

    // (b) hr2 (cancel_any, scope ALL) cancels the request about himself: refused on every engine.
    for engine in [&w.discipline.approvals, &generic] {
        let error = approvals::requests::cancel(engine, &hr2, &meta(), request_id, &cancel)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden);
        assert_eq!(detail_code(&error), Some(discipline::OWN_VIOLATION_CANCEL));
    }
    // The company owner, once he is the employee concerned, is refused too (the link is read at
    // cancel time, not at submit time).
    link(&w, w.junior, w.owner.membership_id).await;
    let error = approvals::requests::cancel(&generic, &owner, &meta(), request_id, &cancel)
        .await
        .unwrap_err();
    assert_eq!(detail_code(&error), Some(discipline::OWN_VIOLATION_CANCEL));
    let still = discipline::violations::get(&w.discipline, &hr, recorded.id)
        .await
        .unwrap();
    assert_eq!(still.status, ViolationStatus::PendingApproval);

    // Back to hr2; another HR user (not the subject) cancels it through the generic endpoint.
    link(&w, w.junior, w.hr2.membership_id).await;
    let cancelled = approvals::requests::cancel(&generic, &hr, &meta(), request_id, &cancel)
        .await
        .unwrap();
    assert_eq!(cancelled.status, RequestStatus::Cancelled);

    // The owner (not the subject any more) cancels another penalty request: fine.
    let second = discipline::violations::record(
        &w.discipline,
        &hr,
        &meta(),
        &violation(w.junior, "late_15_no_impact", day(2026, 12, 3)),
    )
    .await
    .unwrap();
    let cancelled = approvals::requests::cancel(
        &generic,
        &owner,
        &meta(),
        second.approval_request_id.unwrap(),
        &cancel,
    )
    .await
    .unwrap();
    assert_eq!(cancelled.status, RequestStatus::Cancelled);

    // hr2 still cancels his OWN leave request through the same generic engine.
    let leave = leave::Leave::new(
        w.db.app_user().clone(),
        w.discipline.approvals.clock.clone(),
    )
    .with_settlements(Arc::new(leave::demo::NoSettlements));
    let request = leave::requests::submit(
        &leave,
        &hr2,
        &meta(),
        &leave::requests::LeaveRequestInput {
            day_part: None,
            outside_window_reason: None,
            employee_id: None,
            leave_type_code: "exam".into(),
            start_date: day(2027, 2, 1),
            end_date: day(2027, 2, 1),
            note: None,
            paper_file_ids: Vec::new(),
            event_date: None,
        },
    )
    .await
    .unwrap();
    let cancelled = approvals::requests::cancel(
        &generic,
        &hr2,
        &meta(),
        request.approval_request_id.unwrap(),
        &cancel,
    )
    .await
    .unwrap();
    assert_eq!(cancelled.status, RequestStatus::Cancelled);
}

/// T-0280 S3h: 10 000.00 basic and 2 500.00 housing. A penalty is priced from the basic salary until the company chooses, and a
/// recorded one keeps its amount.
#[tokio::test]
async fn the_company_chooses_what_a_penalty_is_priced_from() {
    use payroll::attendance_items::{self, AttendanceItemInput};
    let mut w = world().await;
    w.discipline = w
        .discipline
        .with_penalty_wage(Arc::new(payroll::full_month::PenaltyWages));
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE contracts SET housing_allowance = 250000 WHERE employee_id = $1")
        .bind(w.senior)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let hr = caller(&w.hr);
    let set = async |version, base: Option<serde_json::Value>| {
        let input = AttendanceItemInput {
            expected_version: version,
            enabled: None,
            base: base.map(|base| serde_json::from_value(base).unwrap()),
            formula: None,
            payment_way: None,
            default_payment_way: None,
            description: None,
        };
        let code = "DISCIPLINARY_DEDUCTION";
        attendance_items::set(&w.payroll, &hr, &meta(), code, None, &input)
            .await
            .unwrap();
    };
    let full = serde_json::json!({"type": "VARIABLE", "key": "FULL_PACKAGE"});
    let preview = async |code: &str| {
        let input = PenaltyPreviewInput {
            employee_id: w.senior,
            violation_code: code.into(),
            occurred_on: day(2026, 12, 1),
        };
        discipline::violations::preview(&w.discipline, &hr, &input)
            .await
            .unwrap()
    };
    // Its first step takes money.
    let of_money = discipline::types::list(&w.discipline, &hr, None)
        .await
        .unwrap()
        .items
        .into_iter()
        .find(|t| t.active && t.penalties[0].kind == PenaltyKind::Deduction)
        .unwrap();
    let (code, share) = (of_money.code, of_money.penalties[0].deduction_bp.unwrap());
    let share_of = |monthly: i64| (monthly * i64::from(share) * 2 + 300_000) / 600_000;

    let before = preview(&code).await;
    assert_eq!(before.daily_wage.halalas(), 33_333);
    assert_eq!(before.deduction_amount.halalas(), share_of(1_000_000));
    let recorded = discipline::violations::record(
        &w.discipline,
        &hr,
        &meta(),
        &violation(w.senior, &code, day(2026, 12, 1)),
    )
    .await
    .unwrap();

    set(0, Some(serde_json::json!([full]))).await;
    let now = preview(&code).await;
    assert_eq!(now.daily_wage.halalas(), 41_667);
    assert_eq!(now.deduction_amount.halalas(), share_of(1_250_000));
    let kept = discipline::violations::get(&w.discipline, &hr, recorded.id)
        .await
        .unwrap();
    assert_eq!(kept.daily_wage.halalas(), 33_333);
    assert_eq!(kept.deduction_amount, before.deduction_amount);
    // What it was worked out from stays with it (T-0327).
    let base_of = |one: &discipline::violations::Violation| {
        (
            one.monthly_base.map(|base| base.halalas()),
            one.base_items.clone().unwrap_or_default(),
        )
    };
    assert_eq!(base_of(&kept), (Some(1_000_000), vec!["BASIC".to_owned()]));
    let record = async |code: &str| {
        let input = violation(w.senior, code, day(2026, 12, 2));
        discipline::violations::record(&w.discipline, &hr, &meta(), &input)
            .await
            .unwrap()
    };
    let items = vec!["BASIC".to_owned(), "HOUSING".to_owned()];
    assert_eq!(base_of(&record(&code).await), (Some(1_250_000), items));
    let warning = record("late_15_no_impact").await;
    assert_eq!((warning.monthly_base, warning.base_items), (None, None));
    // A warning takes no money: nothing to price.
    let warning = preview("late_15_no_impact").await;
    assert_eq!(warning.deduction_amount.halalas(), 0);

    // Never more than a day of the full wage.
    let times = serde_json::json!({"type": "OPERATOR", "name": "TIMES"});
    let three = serde_json::json!({"type": "NUMBER", "value": "3"});
    set(1, Some(serde_json::json!([full, times, three]))).await;
    assert_eq!(preview(&code).await.daily_wage.halalas(), 41_667);

    // What cannot be worked out for him is the basic salary, and the proposal says so.
    let by = serde_json::json!({"type": "OPERATOR", "name": "DIVIDED_BY"});
    let minus = serde_json::json!({"type": "OPERATOR", "name": "MINUS"});
    let (open, close) = (
        serde_json::json!({"type": "OPEN"}),
        serde_json::json!({"type": "CLOSE"}),
    );
    set(
        2,
        Some(serde_json::json!([
            full, by, open, full, minus, full, close
        ])),
    )
    .await;
    let stopped = preview(&code).await;
    assert_eq!(stopped.daily_wage.halalas(), 33_333);
    assert!(
        stopped
            .warnings
            .contains(&"PENALTY_BASE_NOT_WORKED_OUT".to_owned())
    );

    // An allowance whose formula stops for him: the full wage is not known, the basic salary is.
    let component = payroll::components::PayComponentInput {
        code: None,
        name_ar: "بدل مواصلات".into(),
        name_en: None,
        amount: kernel::Money::from_halalas(50_000),
        effective_from: day(2026, 1, 1),
        effective_to: None,
    };
    payroll::components::create(&w.payroll, &hr, &meta(), w.senior, &component)
        .await
        .unwrap();
    let fixed = serde_json::json!({"type": "VARIABLE", "key": "FIXED_AMOUNT"});
    let stops = serde_json::json!([fixed, by, open, fixed, minus, fixed, close]);
    let transport = (payroll::pay_items::PayItemKind::Allowance, "TRANSPORT");
    let now = payroll::item_settings::get(&w.payroll, &hr, transport.0, transport.1, None)
        .await
        .unwrap();
    let input = payroll::item_settings::PayItemSettingInput {
        expected_version: now.version,
        enabled: Some(Some(now.enabled)),
        payment_way: None,
        default_payment_way: None,
        calculation: Some(payroll::pay_items::PayItemCalculation::Formula),
        formula: Some(serde_json::from_value(stops).unwrap()),
    };
    payroll::item_settings::set(&w.payroll, &hr, &meta(), transport, None, &input)
        .await
        .unwrap();
    let said = |preview: &discipline::violations::PenaltyProposal| {
        let code = "PENALTY_BASE_NOT_WORKED_OUT".to_owned();
        (
            preview.daily_wage.halalas(),
            preview.warnings.contains(&code),
        )
    };
    set(3, Some(serde_json::json!([full]))).await;
    assert_eq!(said(&preview(&code).await), (33_333, true));
    let basic = serde_json::json!({"type": "VARIABLE", "key": "BASIC_SALARY"});
    let one = serde_json::json!({"type": "NUMBER", "value": "1"});
    set(4, Some(serde_json::json!([basic, times, one]))).await;
    assert_eq!(said(&preview(&code).await), (33_333, false));

    set(5, None).await;
    assert_eq!(preview(&code).await, before);
}

/// T-0295: the group of the day of the violation prices the day, in the legal entity of that day. He moves on 2026-12-05: a violation of
/// before keeps the base of the group he was in, one of after has that of the new one, and a recorded penalty keeps its amount.
#[tokio::test]
async fn a_penalty_is_priced_by_the_group_of_the_day_of_the_violation() {
    use payroll::attendance_items::{self, AttendanceItemInput};
    let mut w = world().await;
    w.discipline = w
        .discipline
        .with_penalty_wage(Arc::new(payroll::full_month::PenaltyWages));
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE contracts SET housing_allowance = 250000 WHERE employee_id = $1")
        .bind(w.senior)
        .execute(&mut *tx)
        .await
        .unwrap();
    let old: Uuid = sqlx::query_scalar("SELECT legal_entity_id FROM employees WHERE id = $1")
        .bind(w.senior)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let new: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة أخرى', 'Synthetic Two') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let mut groups = Vec::new();
    for entity in [old, new] {
        let group: Uuid = sqlx::query_scalar(
            "INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar) VALUES ($1, $2, 'مجموعة') RETURNING id",
        )
        .bind(t)
        .bind(entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        groups.push((entity, group));
    }
    let place = "INSERT INTO payroll_pay_group_members (tenant_id, employee_id, legal_entity_id, pay_group_id, from_month) \
                 VALUES ($1, $2, $3, $4, $5)";
    sqlx::query(place)
        .bind(t)
        .bind(w.senior)
        .bind(old)
        .bind(groups[0].1)
        .bind(day(2026, 1, 1).as_naive())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let hr = caller(&w.hr);
    // The full wage of 12 500.00 in the old group, the basic salary of 10 000.00 less a tenth in the new one.
    let basic = serde_json::json!({"type": "VARIABLE", "key": "BASIC_SALARY"});
    let full = serde_json::json!({"type": "VARIABLE", "key": "FULL_PACKAGE"});
    let times = serde_json::json!({"type": "OPERATOR", "name": "TIMES"});
    let part = serde_json::json!({"type": "NUMBER", "value": "0.9"});
    for (group, base) in [
        (groups[0].1, serde_json::json!([full])),
        (groups[1].1, serde_json::json!([basic, times, part])),
    ] {
        let input = AttendanceItemInput {
            expected_version: 0,
            enabled: None,
            base: Some(serde_json::from_value(base).unwrap()),
            formula: None,
            payment_way: None,
            default_payment_way: None,
            description: None,
        };
        let code = "DISCIPLINARY_DEDUCTION";
        attendance_items::set(&w.payroll, &hr, &meta(), code, Some(group), &input)
            .await
            .unwrap();
    }
    // Its first step takes money.
    let code = discipline::types::list(&w.discipline, &hr, None)
        .await
        .unwrap()
        .items
        .into_iter()
        .find(|t| t.active && t.penalties[0].kind == PenaltyKind::Deduction)
        .unwrap()
        .code;
    let daily = async |occurred_on| {
        let input = PenaltyPreviewInput {
            employee_id: w.senior,
            violation_code: code.clone(),
            occurred_on,
        };
        discipline::violations::preview(&w.discipline, &hr, &input)
            .await
            .unwrap()
            .daily_wage
            .halalas()
    };
    assert_eq!(daily(day(2026, 12, 1)).await, 41_667);
    let recorded = discipline::violations::record(
        &w.discipline,
        &hr,
        &meta(),
        &violation(w.senior, &code, day(2026, 12, 1)),
    )
    .await
    .unwrap();
    assert_eq!(recorded.daily_wage.halalas(), 41_667);

    // As `people::employees::update` writes a move, and his group there from December on.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO employment_events (tenant_id, employee_id, event_type, effective_date, changes) \
         VALUES ($1, $2, 'TRANSFER', DATE '2026-12-05', jsonb_build_array(jsonb_build_object('field', \
         'legal_entity_id', 'before', $3::uuid, 'after', $4::uuid)))",
    )
    .bind(t)
    .bind(w.senior)
    .bind(old)
    .bind(new)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE employees SET legal_entity_id = $2 WHERE id = $1")
        .bind(w.senior)
        .bind(new)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(place)
        .bind(t)
        .bind(w.senior)
        .bind(new)
        .bind(groups[1].1)
        .bind(day(2026, 12, 1).as_naive())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(daily(day(2026, 12, 4)).await, 41_667);
    assert_eq!(daily(day(2026, 12, 5)).await, 30_000);
    let kept = discipline::violations::get(&w.discipline, &hr, recorded.id)
        .await
        .unwrap();
    assert_eq!(kept.daily_wage.halalas(), 41_667);
    assert_eq!(kept.deduction_amount, recorded.deduction_amount);
}
