//! T-0154 B3: what a damaged custody item costs the employee, against a real PostgreSQL (TestDb), end
//! to end: the case after the return, a person's decision, the five-days cap and the rest carried to
//! the next month, the employee's objection (nothing is deducted while it is open) and its answer by
//! another person, a run that no longer fits a changed case (at sending and at the lock), a waiver, a
//! direct payment, the clearance, who sees a case, and what the database freezes.
//!
//! With #528: a correction never gives a charge back and stays with it inside half the wage, a deleted run
//! frees it, whoever decided it prepared the run; a run calculated early takes nothing inside the window;
//! a waiver and the lock at the same moment.
//!
//! Since 0062 the time to object starts when he was told: he opens the case, or HR records a paper.
//!
//! Basic 4 500 SAR: daily wage 150 SAR, Art. 91 cap 750 SAR a month. Custody stands on 2026-12-11. The company
//! of these tests gives 15 days, which is never less than the 15 working days for the court: the last day to
//! object is 2026-12-31 and January is the first month that deducts; payroll stands on
//! 2027-02-05 unless a test says otherwise. Synthetic data
//! only. (Lives in the payroll crate: it has custody, approvals and payroll together.)
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use approvals::requests::{Decision, DecisionInput, RequestStatus};
use approvals::stand_in::{DecideForInput, decide_for};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use custody::Custody;
use custody::assets::{AssetCategory, AssetInput};
use custody::assignments::{AssignmentFilter, AssignmentInput, Condition, ReturnInput};
use custody::damage::{
    CustodyDamageCase, CustodyDamageDecisionInput, CustodyDamageFilter, CustodyDamageInput,
    CustodyDamageOutcome, CustodyDamageStatus, CustodyPaymentInput, CustodyRecovery,
    CustodyToldInput, CustodyToldVia, CustodyWaiveInput,
};
use custody::damage_files::DamageFiles;
use custody::objections::{
    CustodyObjectionAnswerInput, CustodyObjectionInput, CustodyObjectionOutcome,
};
use custody::receipts::CustodyPrintLanguage;
use db::testing::TestDb;
use files::{FileAction, FileOwner};
use jobs::{Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, Money, PageRequest, TenantContext};
use payroll::Payroll;
use payroll::corrections::{
    self, PayslipCorrectedLine, PayslipCorrectionDraft, PayslipCorrectionInput,
    PayslipCorrectionStart,
};
use payroll::payslips::Payslip;
use payroll::runs::{EntryKind, PayrollRunInput, RunEntryInput, RunStatus};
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
]);
const CODE: &str = "CUSTODY_DAMAGE";

struct World {
    db: TestDb,
    tenant: TenantContext,
    custody: Custody,
    payroll: Payroll,
    owner: Principal,
    hr: Principal,
    staff: Principal,
    entity: Uuid,
    /// Linked to `staff`.
    employee: Uuid,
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

fn clock(year: i32, month: u32, day: u32) -> Arc<FakeClock> {
    Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(year, month, day, 9, 0, 0).unwrap(),
    ))
}

fn day(d: u32) -> CivilDate {
    CivilDate::from_ymd(2026, 12, d).unwrap()
}

fn sar(amount: i64) -> Money {
    Money::from_halalas(amount * 100)
}

/// (field, code) of the first problem.
fn problem(error: &AppError) -> (&str, &str) {
    (&error.details[0].field, &error.details[0].code)
}

fn payroll_on(db: &TestDb, clock: Arc<FakeClock>) -> Payroll {
    Payroll::new(
        db.app_user().clone(),
        clock,
        Arc::new(leave::calendar::LeaveCalendar),
        None,
    )
}

async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let staff = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("employee", DataScope::OwnSelf)],
    )
    .await;
    let t = *tenant.tenant_id.as_uuid();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة تجريبية', 'Synthetic Co') \
         RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let employee: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, 'EMP01', 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'EGY', 'MALE', DATE '2020-01-01', $2) \
         RETURNING id",
    )
    .bind(t)
    .bind(entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary) \
         VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', 40, 450000)",
    )
    .bind(t)
    .bind(employee)
    .execute(&mut *tx)
    .await
    .unwrap();
    // These runs take attendance live: no sheet has to be confirmed before they are sent (T-0149).
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) \
         VALUES ($1, 'payroll.attendance_source', 'string', '\"LIVE\"'), \
                ($1, 'custody.objection_days', 'integer', '15')",
    )
    .bind(t)
    .execute(&mut *tx)
    .await
    .unwrap();
    people::directory::seed_user_link(&mut tx, employee, staff.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    World {
        custody: Custody::new(db.app_user().clone(), clock(2026, 12, 11)),
        payroll: payroll_on(&db, clock(2027, 2, 5)),
        db,
        tenant,
        owner,
        hr,
        staff,
        entity,
        employee,
    }
}

/// An item handed to the employee and returned in `condition`: the assignment.
async fn returned(w: &World, code: &str, condition: Condition) -> Uuid {
    let hr = caller(&w.hr);
    let asset = custody::assets::create(
        &w.custody,
        &hr,
        &meta(),
        &AssetInput {
            asset_code: code.into(),
            category: AssetCategory::Laptop,
            type_id: None,
            name: "Synthetic laptop".into(),
            serial_number: None,
            value: Some(sar(4_000)),
            note: None,
        },
    )
    .await
    .unwrap();
    let given = custody::assignments::assign(
        &w.custody,
        &hr,
        &meta(),
        &AssignmentInput {
            asset_id: asset.id,
            employee_id: w.employee,
            assigned_on: day(1),
            condition: Condition::Good,
            signed_form: true,
            note: None,
            expected_return_on: None,
            accessories: None,
            request_id: None,
        },
    )
    .await
    .unwrap();
    custody::assignments::return_asset(
        &w.custody,
        &hr,
        &meta(),
        given.id,
        &ReturnInput {
            returned_on: day(10),
            condition,
            note: None,
            accessories_missing: None,
        },
    )
    .await
    .unwrap();
    given.id
}

fn opening(assignment_id: Uuid) -> CustodyDamageInput {
    CustodyDamageInput {
        assignment_id,
        description: "Synthetic broken screen".into(),
        estimated_cost: sar(1_200),
    }
}

async fn open(w: &World, code: &str) -> CustodyDamageCase {
    let assignment = returned(w, code, Condition::Damaged).await;
    custody::damage::open(&w.custody, &caller(&w.hr), &meta(), &opening(assignment))
        .await
        .unwrap()
}

/// `hr` charges the whole cost, 1 200 SAR, and the employee opens the case.
async fn charge(w: &World, case: Uuid, recovery: CustodyRecovery) -> CustodyDamageCase {
    charge_by(w, &w.hr, case, recovery).await
}

async fn charge_by(
    w: &World,
    who: &Principal,
    case: Uuid,
    recovery: CustodyRecovery,
) -> CustodyDamageCase {
    decide_charge(w, who, case, recovery).await;
    custody::damage::seen(&w.custody, &caller(&w.staff), &meta(), case)
        .await
        .unwrap()
}

/// The charge alone: the employee does not know of it yet.
async fn decide_charge(
    w: &World,
    who: &Principal,
    case: Uuid,
    recovery: CustodyRecovery,
) -> CustodyDamageCase {
    custody::damage::decide(
        &w.custody,
        &caller(who),
        &meta(),
        case,
        &CustodyDamageDecisionInput {
            outcome: CustodyDamageOutcome::Charge,
            charge_amount: Some(sar(1_200)),
            recovery: Some(recovery),
            reason: "Synthetic reason".into(),
        },
    )
    .await
    .unwrap()
}

async fn object(module: &Custody, w: &World, case: Uuid) -> Result<CustodyDamageCase, AppError> {
    custody::objections::file(
        module,
        &caller(&w.staff),
        &meta(),
        case,
        &CustodyObjectionInput {
            text: "Synthetic objection".into(),
        },
    )
    .await
}

async fn seen(w: &World, case: Uuid) -> CustodyDamageCase {
    custody::damage::get(&w.custody, &caller(&w.staff), case)
        .await
        .unwrap()
}

// --- payroll ------------------------------------------------------------------------------------

async fn calculate(w: &World, run: Uuid) {
    payroll::runs::calculate_run(&w.payroll, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
}

async fn run_for(w: &World, month: &str) -> Uuid {
    let run = create_run(
        &w.payroll,
        &caller(&w.hr),
        &meta(),
        &PayrollRunInput {
            legal_entity_id: w.entity,
            month: month.to_owned(),
        },
    )
    .await
    .unwrap();
    calculate(w, run.id).await;
    run.id
}

/// (the charge on the payslip, what is carried as (amount, reason)).
async fn on_payslip(w: &World, run: Uuid) -> (Option<i64>, Vec<(i64, String)>) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let (lines, facts): (serde_json::Value, serde_json::Value) = sqlx::query_as(
        "SELECT lines, facts FROM payroll_payslips WHERE tenant_id = $1 AND run_id = $2 AND employee_id = $3",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(run)
    .bind(w.employee)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let taken = lines
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["code"] == CODE)
        .map(|l| l["amount"].as_i64().unwrap());
    let carried = facts["carried_forward"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["code"] == CODE)
        .map(|c| {
            (
                c["amount"].as_i64().unwrap(),
                c["reason"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    (taken, carried)
}

async fn approve(w: &World, run: Uuid) {
    let reviewed = payroll::runs::review(&w.payroll, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    let engine = &w.payroll.attendance.approvals;
    let request = reviewed.approval_request_id.unwrap();
    for _ in 0..4 {
        let detail = approvals::requests::get(engine, &caller(&w.owner), request)
            .await
            .unwrap();
        if detail.request.status != RequestStatus::InApproval {
            break;
        }
        approvals::requests::decide(
            engine,
            &caller(&w.owner),
            &meta(),
            request,
            &DecisionInput {
                decision: Decision::Approve,
                activation: detail.request.activation,
                comment: None,
            },
        )
        .await
        .unwrap();
    }
    let mut registry = JobRegistry::new();
    registry
        .register_job(
            payroll::decision::DECISION_JOB,
            payroll::decision::DecisionHandler,
            jobs::JobOptions::default(),
        )
        .unwrap();
    registry
        .subscribe(
            approvals::REQUEST_APPROVED,
            payroll::decision::DECISION_JOB,
            Retry::UpTo(3),
        )
        .unwrap();
    let worker = Worker::new(
        w.db.app_worker().clone(),
        registry,
        WorkerConfig::new("custody-damage-test"),
    )
    .unwrap();
    for _ in 0..10 {
        if worker.run_once().await.unwrap() == 0 {
            break;
        }
    }
}

async fn lock(w: &World, run: Uuid) -> Result<RunStatus, AppError> {
    payroll::runs::lock(&w.payroll, &caller(&w.hr), &meta(), run)
        .await
        .map(|run| run.status)
}

fn out_of_date(error: &AppError) -> bool {
    error
        .details
        .iter()
        .any(|d| d.field == "employee:EMP01" && d.code == "CUSTODY_DAMAGE_CHANGED")
}

// --- tests --------------------------------------------------------------------------------------

#[tokio::test]
async fn a_charge_is_taken_within_five_days_wage_a_month_and_the_rest_is_carried() {
    let w = world().await;
    let case = open(&w, "LT-1").await;
    assert_eq!(case.status, CustodyDamageStatus::Open);
    // Nobody decided yet: January takes nothing.
    let january = run_for(&w, "2027-01").await;
    assert_eq!(on_payslip(&w, january).await, (None, vec![]));
    let charged = charge(&w, case.id, CustodyRecovery::Payroll).await;
    assert_eq!(charged.objection_deadline, Some(day(31)));
    assert_eq!(charged.deduct_from, CivilDate::from_ymd(2027, 1, 1));
    assert!(charged.may_object);

    // The run calculated before the decision is refused when it is sent.
    let error = payroll::runs::review(&w.payroll, &caller(&w.hr), &meta(), january)
        .await
        .unwrap_err();
    assert!(out_of_date(&error), "{error:?}");
    // December began before the last day to object: nothing.
    let december = run_for(&w, "2026-12").await;
    assert_eq!(on_payslip(&w, december).await, (None, vec![]));
    calculate(&w, january).await;
    let cap = "ART_91_MONTHLY_DAMAGE_CAP".to_owned();
    assert_eq!(
        on_payslip(&w, january).await,
        (Some(75_000), vec![(45_000, cap)])
    );
    assert_eq!(seen(&w, case.id).await.in_payroll, sar(750));
    approve(&w, january).await;
    assert_eq!(lock(&w, january).await.unwrap(), RunStatus::Locked);
    let left = seen(&w, case.id).await;
    assert_eq!(left.status, CustodyDamageStatus::Charged);
    assert_eq!((left.deducted_amount, left.remaining), (sar(750), sar(450)));

    let february = run_for(&w, "2027-02").await;
    assert_eq!(on_payslip(&w, february).await, (Some(45_000), vec![]));
    approve(&w, february).await;
    assert_eq!(lock(&w, february).await.unwrap(), RunStatus::Locked);
    let done = seen(&w, case.id).await;
    assert_eq!(done.status, CustodyDamageStatus::Recovered);
    assert_eq!((done.deducted_amount, done.remaining), (sar(1_200), sar(0)));
    // Locked payslips stay as they were.
    assert_eq!(on_payslip(&w, january).await.0, Some(75_000));
}

#[tokio::test]
async fn nothing_is_deducted_while_an_objection_is_open() {
    let w = world().await;
    let case = open(&w, "LT-1").await;
    charge(&w, case.id, CustodyRecovery::Payroll).await;
    // The last day to object is the 31st.
    let late = Custody::new(w.db.app_user().clone(), clock(2027, 1, 1));
    let error = object(&late, &w, case.id).await.unwrap_err();
    assert_eq!(
        problem(&error),
        ("objection_deadline", "OBJECTION_DEADLINE_PASSED")
    );
    let objected = object(&w.custody, &w, case.id).await.unwrap();
    assert!(!objected.may_object);
    let error = object(&w.custody, &w, case.id).await.unwrap_err();
    assert_eq!(problem(&error), ("status", "OBJECTION_EXISTS"));

    let january = run_for(&w, "2027-01").await;
    assert_eq!(
        on_payslip(&w, january).await,
        (None, vec![(120_000, "OBJECTION_PENDING".to_owned())])
    );
    // Not the person who decided the charge; another one lowers it.
    let answer = CustodyObjectionAnswerInput {
        outcome: CustodyObjectionOutcome::Reduced,
        amount: Some(sar(500)),
        reason: "Synthetic answer".into(),
    };
    let error = custody::objections::answer(&w.custody, &caller(&w.hr), &meta(), case.id, &answer)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    assert_eq!(problem(&error), ("status", "DECIDER_CANNOT_ANSWER"));
    let answered =
        custody::objections::answer(&w.custody, &caller(&w.owner), &meta(), case.id, &answer)
            .await
            .unwrap();
    assert_eq!(answered.due_amount, Some(sar(500)));
    let error = payroll::runs::review(&w.payroll, &caller(&w.hr), &meta(), january)
        .await
        .unwrap_err();
    assert!(out_of_date(&error), "{error:?}");
    calculate(&w, january).await;
    assert_eq!(on_payslip(&w, january).await, (Some(50_000), vec![]));

    // HR waives the rest after the approval: the lock refuses the run, and the next one has no line.
    approve(&w, january).await;
    let waived = custody::damage::waive(
        &w.custody,
        &caller(&w.hr),
        &meta(),
        case.id,
        &CustodyWaiveInput {
            reason: "Synthetic waiver".into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(waived.status, CustodyDamageStatus::Waived);
    let error = lock(&w, january).await.unwrap_err();
    assert!(out_of_date(&error), "{error:?}");
    calculate(&w, january).await;
    assert_eq!(on_payslip(&w, january).await, (None, vec![]));
    // What is closed stays closed.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let error = sqlx::query("UPDATE custody_damage_cases SET status = 'CHARGED' WHERE id = $1")
        .bind(case.id)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(
        error.as_database_error().unwrap().code().as_deref(),
        Some("23514")
    );
}

#[tokio::test]
async fn an_accepted_objection_ends_the_charge() {
    let w = world().await;
    let case = open(&w, "LT-1").await;
    charge(&w, case.id, CustodyRecovery::Payroll).await;
    object(&w.custody, &w, case.id).await.unwrap();
    let answered = custody::objections::answer(
        &w.custody,
        &caller(&w.owner),
        &meta(),
        case.id,
        &CustodyObjectionAnswerInput {
            outcome: CustodyObjectionOutcome::Accepted,
            amount: None,
            reason: "Synthetic answer".into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(answered.status, CustodyDamageStatus::NotCharged);
    assert_eq!(answered.remaining, sar(0));
    let january = run_for(&w, "2027-01").await;
    assert_eq!(on_payslip(&w, january).await, (None, vec![]));
}

#[tokio::test]
async fn a_case_needs_a_damage_and_is_closed_by_a_payment() {
    let w = world().await;
    let (hr, staff) = (caller(&w.hr), caller(&w.staff));
    let good = returned(&w, "LT-0", Condition::Good).await;
    let error = custody::damage::open(&w.custody, &hr, &meta(), &opening(good))
        .await
        .unwrap_err();
    assert_eq!(problem(&error), ("assignment_id", "NO_DAMAGE"));
    let case = open(&w, "LT-1").await;
    let error = custody::damage::open(&w.custody, &hr, &meta(), &opening(case.assignment_id))
        .await
        .unwrap_err();
    assert_eq!(problem(&error), ("assignment_id", "CASE_EXISTS"));
    let error = custody::damage::open(&w.custody, &staff, &meta(), &opening(case.assignment_id))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    charge(&w, case.id, CustodyRecovery::Direct).await;
    // A charge paid directly is not payroll's.
    let january = run_for(&w, "2027-01").await;
    assert_eq!(on_payslip(&w, january).await, (None, vec![]));

    let error = custody::receipts::clearance(
        &w.custody,
        &staff,
        &meta(),
        w.employee,
        CustodyPrintLanguage::Ar,
    )
    .await
    .unwrap_err();
    assert_eq!(problem(&error), ("outstanding", "DAMAGE_CASE_OPEN"));
    let mut payment = CustodyPaymentInput {
        amount: sar(1_000),
        paid_on: day(11),
        reference: Some("SYNTH-1".into()),
    };
    let error = custody::damage::record_payment(&w.custody, &hr, &meta(), case.id, &payment)
        .await
        .unwrap_err();
    assert_eq!(problem(&error), ("amount", "STALE"));
    payment.amount = sar(1_200);
    let paid = custody::damage::record_payment(&w.custody, &hr, &meta(), case.id, &payment)
        .await
        .unwrap();
    assert_eq!(paid.status, CustodyDamageStatus::Recovered);
    let pdf = custody::receipts::clearance(
        &w.custody,
        &staff,
        &meta(),
        w.employee,
        CustodyPrintLanguage::Ar,
    )
    .await
    .unwrap();
    assert!(pdf.bytes.starts_with(b"%PDF"));
}

#[tokio::test]
async fn a_case_is_seen_by_the_employee_and_by_who_decides_it() {
    let w = world().await;
    let case = open(&w, "LT-1").await;
    let page = PageRequest::new(None, None).unwrap();
    let officer = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::HrOfficer,
    )
    .await;
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::HrAdmin,
    )
    .await;
    for who in [&officer, &stranger] {
        let error = custody::damage::get(&w.custody, &caller(who), case.id)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound);
    }
    let error = object(&w.custody, &w, case.id).await.unwrap_err();
    assert_eq!(problem(&error), ("status", "NOT_CHARGED"));
    let own = CustodyDamageFilter {
        employee_id: Some(w.employee),
        ..CustodyDamageFilter::default()
    };
    let mine = custody::damage::list(&w.custody, &caller(&w.staff), own, &page)
        .await
        .unwrap();
    assert_eq!(mine.items.len(), 1);
    let error = custody::damage::list(
        &w.custody,
        &caller(&w.staff),
        CustodyDamageFilter::default(),
        &page,
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    // The owner is the employee of the case: another person decides it.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    people::directory::seed_user_link(&mut tx, w.employee, w.owner.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let error = custody::damage::decide(
        &w.custody,
        &caller(&w.owner),
        &meta(),
        case.id,
        &CustodyDamageDecisionInput {
            outcome: CustodyDamageOutcome::NoCharge,
            charge_amount: None,
            recovery: None,
            reason: "Synthetic reason".into(),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(problem(&error), ("employee_id", "OWN_CUSTODY"));
}

// --- with corrections, the deletion of a run and the preparers (#528) ------------------------------

async fn slip(w: &World, run: Uuid) -> Payslip {
    payroll::payslips::get(&w.payroll, &caller(&w.hr), run, w.employee)
        .await
        .unwrap()
}

fn amount(payslip: &Payslip, code: &str) -> Option<i64> {
    let line = payslip.lines.iter().find(|l| l.code == code);
    line.map(|l| l.amount)
}

/// `count` days of absence that nobody recorded, found by a new calculation of the month.
fn absence(count: i32) -> PayslipCorrectionDraft {
    PayslipCorrectionDraft {
        start_from: Some(PayslipCorrectionStart::Data),
        keep: None,
        lines: Some(vec![PayslipCorrectedLine {
            code: "ABSENCE".into(),
            days: Some(count),
            minutes: None,
            amount: None,
        }]),
    }
}

/// J1: the month is calculated again without its charge, and the charge is still not owed back.
#[tokio::test]
async fn a_correction_never_gives_a_charge_back() {
    let w = world().await;
    let case = open(&w, "LT-1").await;
    charge(&w, case.id, CustodyRecovery::Payroll).await;
    let january = run_for(&w, "2027-01").await;
    approve(&w, january).await;
    lock(&w, january).await.unwrap();
    assert_eq!(on_payslip(&w, january).await.0, Some(75_000));
    let shown = corrections::preview(&w.payroll, &caller(&w.hr), january, w.employee, &absence(1))
        .await
        .unwrap();
    // One day of 150 SAR, and nothing of the 750 SAR.
    assert_eq!(shown.figures.net_difference.halalas(), -15_000);
}

/// J2: half the wage is 2 250 SAR; the charge takes 750 of it first, the correction what is left.
#[tokio::test]
async fn a_charge_and_a_correction_stay_together_within_half_the_wage() {
    let w = world().await;
    let case = open(&w, "LT-1").await;
    charge(&w, case.id, CustodyRecovery::Payroll).await;
    let december = run_for(&w, "2026-12").await;
    approve(&w, december).await;
    lock(&w, december).await.unwrap();
    let draft = absence(20);
    let hr = caller(&w.hr);
    let shown = corrections::preview(&w.payroll, &hr, december, w.employee, &draft)
        .await
        .unwrap();
    assert_eq!(shown.figures.net_difference.halalas(), -300_000);
    let input = PayslipCorrectionInput {
        draft,
        check: shown.check,
        reason: "Synthetic reason".into(),
        consent_on: CivilDate::from_ymd(2027, 1, 20),
    };
    corrections::create(&w.payroll, &hr, &meta(), december, w.employee, &input)
        .await
        .unwrap();
    let january = run_for(&w, "2027-01").await;
    let payslip = slip(&w, january).await;
    assert_eq!(amount(&payslip, CODE), Some(75_000));
    assert_eq!(amount(&payslip, "CORRECTION_DEDUCTED"), Some(150_000));
    assert_eq!(payslip.deduction_amount.halalas(), 225_000);
}

/// T-0229: what HR typed is never cut, then the charge, and the correction gets what is left of the half: the
/// payslip stands at exactly half of the wage due, and the run can be sent.
#[tokio::test]
async fn a_typed_deduction_a_charge_and_a_correction_fill_half_the_wage_and_no_more() {
    let w = world().await;
    let case = open(&w, "LT-1").await;
    charge(&w, case.id, CustodyRecovery::Payroll).await;
    let december = run_for(&w, "2026-12").await;
    approve(&w, december).await;
    lock(&w, december).await.unwrap();
    let hr = caller(&w.hr);
    let draft = absence(20);
    let shown = corrections::preview(&w.payroll, &hr, december, w.employee, &draft)
        .await
        .unwrap();
    let input = PayslipCorrectionInput {
        draft,
        check: shown.check,
        reason: "Synthetic reason".into(),
        consent_on: CivilDate::from_ymd(2027, 1, 20),
    };
    corrections::create(&w.payroll, &hr, &meta(), december, w.employee, &input)
        .await
        .unwrap();
    let january = run_for(&w, "2027-01").await;
    let typed = RunEntryInput {
        employee_id: w.employee,
        kind: EntryKind::Deduction,
        code: Some("TRAFFIC_FINE".into()),
        name_ar: None,
        name_en: None,
        amount: Some(sar(1_000)),
        overtime_minutes: None,
        days: None,
        note: None,
        idempotency_key: None,
        consent_on: None,
        reason: None,
        payment_way: None,
    };
    payroll::runs::add_entry(&w.payroll, &hr, &meta(), january, &typed)
        .await
        .unwrap();
    calculate(&w, january).await;
    let payslip = slip(&w, january).await;
    assert_eq!(amount(&payslip, "TRAFFIC_FINE"), Some(100_000));
    assert_eq!(amount(&payslip, CODE), Some(75_000));
    assert_eq!(amount(&payslip, "CORRECTION_DEDUCTED"), Some(50_000));
    let limit = payslip.facts.deduction_limit.unwrap();
    assert_eq!((limit.half, limit.taken), (225_000, 225_000));
    let waits = payslip.facts.carried_forward.iter();
    let waits = waits.filter(|line| line.code == "CORRECTION_DEDUCTED");
    assert_eq!(waits.map(|line| line.amount).sum::<i64>(), 250_000);
    let stops = payroll::sending::of_run(&w.payroll, &hr, january)
        .await
        .unwrap();
    assert!(stops.items.is_empty());
    payroll::runs::review(&w.payroll, &hr, &meta(), january)
        .await
        .unwrap();
}

/// J3: a run that holds a charge is deleted; the later run with him asks for a calculation and takes it.
#[tokio::test]
async fn a_deleted_run_frees_its_charge() {
    let w = world().await;
    let case = open(&w, "LT-1").await;
    charge(&w, case.id, CustodyRecovery::Payroll).await;
    let january = run_for(&w, "2027-01").await;
    let february = run_for(&w, "2027-02").await;
    assert_eq!(on_payslip(&w, january).await.0, Some(75_000));
    assert_eq!(on_payslip(&w, february).await.0, None);
    let hr = caller(&w.hr);
    let shown = payroll::run_delete::preview(&w.payroll, &hr, january)
        .await
        .unwrap();
    assert_eq!((shown.custody_charges, shown.later_runs.len()), (1, 1));
    assert_eq!(seen(&w, case.id).await.in_payroll, sar(750));
    payroll::run_delete::delete(&w.payroll, &hr, &meta(), january)
        .await
        .unwrap();
    assert_eq!(seen(&w, case.id).await.in_payroll, sar(0));
    let waiting = payroll::runs::get(&w.payroll, &hr, february).await.unwrap();
    assert!(waiting.needs_recalculation);
    calculate(&w, february).await;
    assert_eq!(on_payslip(&w, february).await.0, Some(75_000));
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let released: i64 = sqlx::query_scalar(
        "SELECT (before_data->>'custody_charges_released')::bigint FROM audit_events \
         WHERE tenant_id = $1 AND action = 'payroll.run.delete'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(released, 1);
}

/// Whoever decided a charge that the run takes, or answered the objection to it, does not approve that run
/// in the owner's place.
#[tokio::test]
async fn whoever_settled_a_charge_never_approves_its_run_in_a_place() {
    let w = world().await;
    let admin = || {
        member_with_role(
            w.db.migrator(),
            w.db.app_user(),
            w.tenant,
            DefaultRole::HrAdmin,
        )
    };
    let (decider, answerer, other) = (admin().await, admin().await, admin().await);
    let case = open(&w, "LT-1").await;
    charge_by(&w, &decider, case.id, CustodyRecovery::Payroll).await;
    object(&w.custody, &w, case.id).await.unwrap();
    custody::objections::answer(
        &w.custody,
        &caller(&answerer),
        &meta(),
        case.id,
        &CustodyObjectionAnswerInput {
            outcome: CustodyObjectionOutcome::Rejected,
            amount: None,
            reason: "Synthetic answer".into(),
        },
    )
    .await
    .unwrap();
    let january = run_for(&w, "2027-01").await;
    let engine = w
        .payroll
        .attendance
        .approvals
        .clone()
        .with_stand_in_guard(Arc::new(payroll::stand_in::PreparersGuard));
    let sent = payroll::runs::review(&w.payroll, &caller(&w.hr), &meta(), january)
        .await
        .unwrap();
    let id = sent.approval_request_id.unwrap();
    let detail = approvals::requests::get(&engine, &caller(&w.owner), id)
        .await
        .unwrap();
    let decision = DecideForInput {
        decision: Decision::Approve,
        activation: detail.request.activation,
        reason: "Synthetic: the owner is travelling".into(),
    };
    for who in [&decider, &answerer] {
        let refused = decide_for(&engine, &caller(who), &meta(), id, &decision)
            .await
            .unwrap_err();
        assert_eq!(refused.details[0].code, "PREPARED_THE_RUN");
    }
    decide_for(&engine, &caller(&other), &meta(), id, &decision)
        .await
        .unwrap();
}

/// s530-B1: January is calculated and locked in December, before the last day to object. Nothing is taken, the
/// run says until when the charge waits, and an accepted objection ends it with nothing to pay back.
#[tokio::test]
async fn a_run_locked_before_the_last_day_to_object_takes_nothing() {
    let mut w = world().await;
    let case = open(&w, "LT-1").await;
    charge(&w, case.id, CustodyRecovery::Payroll).await;
    w.payroll = payroll_on(&w.db, clock(2026, 12, 11));
    let january = run_for(&w, "2027-01").await;
    let waits = (None, vec![(120_000, "OBJECTION_WINDOW".to_owned())]);
    assert_eq!(on_payslip(&w, january).await, waits);
    let shown = slip(&w, january).await;
    assert_eq!(shown.facts.carried_forward[0].until, Some(day(31)));
    assert!(shown.warnings.iter().any(|w| w == "CUSTODY_CHARGE_WAITS"));
    approve(&w, january).await;
    assert_eq!(lock(&w, january).await.unwrap(), RunStatus::Locked);
    let open = seen(&w, case.id).await;
    assert!(open.may_object);
    assert_eq!((open.deducted_amount, open.remaining), (sar(0), sar(1_200)));

    object(&w.custody, &w, case.id).await.unwrap();
    let ended = custody::objections::answer(
        &w.custody,
        &caller(&w.owner),
        &meta(),
        case.id,
        &CustodyObjectionAnswerInput {
            outcome: CustodyObjectionOutcome::Accepted,
            amount: None,
            reason: "Synthetic answer".into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(ended.status, CustodyDamageStatus::NotCharged);
    assert_eq!((ended.deducted_amount, ended.remaining), (sar(0), sar(0)));
}

/// The last day to object passes between the calculation and the lock: the run is locked as it is, also when he
/// objected meanwhile to a charge it never took, and the next calculation takes what is due.
#[tokio::test]
async fn a_window_that_ends_before_the_lock_does_not_refuse_the_run() {
    let mut w = world().await;
    let case = open(&w, "LT-1").await;
    let other = open(&w, "LT-2").await;
    for id in [case.id, other.id] {
        charge(&w, id, CustodyRecovery::Payroll).await;
    }
    // On the last day itself he may still object.
    w.payroll = payroll_on(&w.db, clock(2026, 12, 31));
    let january = run_for(&w, "2027-01").await;
    assert_eq!(on_payslip(&w, january).await.0, None);
    object(&w.custody, &w, other.id).await.unwrap();
    w.payroll = payroll_on(&w.db, clock(2027, 1, 1));
    approve(&w, january).await;
    assert_eq!(lock(&w, january).await.unwrap(), RunStatus::Locked);
    assert_eq!(seen(&w, case.id).await.deducted_amount, sar(0));
    let february = run_for(&w, "2027-02").await;
    let (taken, carried) = on_payslip(&w, february).await;
    assert_eq!(taken, Some(75_000));
    assert_eq!(
        carried,
        [
            (45_000, "ART_91_MONTHLY_DAMAGE_CAP".to_owned()),
            (120_000, "OBJECTION_PENDING".to_owned())
        ]
    );
}

async fn tell(
    w: &World,
    case: Uuid,
    told_on: CivilDate,
    told_via: CustodyToldVia,
) -> Result<CustodyDamageCase, AppError> {
    let input = CustodyToldInput { told_on, told_via };
    custody::damage::tell(&w.custody, &caller(&w.hr), &meta(), case, &input).await
}

/// Law check of the objection period: it starts when he was told, 30 days inside the company by default and 15
/// working days for the court. Until then nothing is deducted, however late the run is.
#[tokio::test]
async fn the_time_to_object_starts_when_he_was_told() {
    let w = world().await;
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    sqlx::query(
        "DELETE FROM tenant_settings WHERE tenant_id = $1 AND key = 'custody.objection_days'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let case = open(&w, "LT-1").await;
    let error = tell(&w, case.id, day(11), CustodyToldVia::SignedPaper)
        .await
        .unwrap_err();
    assert_eq!(problem(&error), ("status", "NOT_CHARGED"));
    let untold = decide_charge(&w, &w.hr, case.id, CustodyRecovery::Payroll).await;
    assert!(untold.may_object);
    assert_eq!(
        (
            untold.told_on,
            untold.objection_deadline,
            untold.deduct_from
        ),
        (None, None, None)
    );
    // Reading the case is not being told, and HR cannot open it for him.
    assert_eq!(seen(&w, case.id).await.told_on, None);
    let error = custody::damage::seen(&w.custody, &caller(&w.hr), &meta(), case.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let page = PageRequest::new(None, None).unwrap();
    let not_told = CustodyDamageFilter {
        not_told: true,
        ..CustodyDamageFilter::default()
    };
    let listed = custody::damage::list(&w.custody, &caller(&w.hr), not_told, &page)
        .await
        .unwrap();
    assert_eq!(listed.items.len(), 1);

    // Payroll stands in February: still nothing.
    let january = run_for(&w, "2027-01").await;
    let waits = (None, vec![(120_000, "OBJECTION_WINDOW".to_owned())]);
    assert_eq!(on_payslip(&w, january).await, waits);
    let shown = slip(&w, january).await;
    assert_eq!(shown.facts.carried_forward[0].until, None);
    assert!(shown.warnings.iter().any(|w| w == "CUSTODY_CHARGE_WAITS"));

    for (on, via, expected) in [
        (day(11), CustodyToldVia::Opened, ("told_via", "NOT_ALLOWED")),
        (
            day(10),
            CustodyToldVia::Email,
            ("told_on", "BEFORE_DECISION"),
        ),
        (day(12), CustodyToldVia::Email, ("told_on", "IN_THE_FUTURE")),
    ] {
        let error = tell(&w, case.id, on, via).await.unwrap_err();
        assert_eq!(problem(&error), expected);
    }
    let told = tell(&w, case.id, day(11), CustodyToldVia::SignedPaper)
        .await
        .unwrap();
    assert_eq!(told.told_on, Some(day(11)));
    assert_eq!(told.court_deadline, Some(day(31)));
    assert_eq!(told.objection_deadline, CivilDate::from_ymd(2027, 1, 10));
    assert_eq!(told.deduct_from, CivilDate::from_ymd(2027, 2, 1));
    let error = tell(&w, case.id, day(11), CustodyToldVia::Email)
        .await
        .unwrap_err();
    assert_eq!(problem(&error), ("told_on", "ALREADY_TOLD"));
    // He opens it later: the day stays.
    let opened = custody::damage::seen(&w.custody, &caller(&w.staff), &meta(), case.id)
        .await
        .unwrap();
    assert_eq!(opened.told_via, Some(CustodyToldVia::SignedPaper));

    // That he was told meanwhile does not refuse the run: it never took the charge. February does.
    approve(&w, january).await;
    assert_eq!(lock(&w, january).await.unwrap(), RunStatus::Locked);
    let february = run_for(&w, "2027-02").await;
    assert_eq!(on_payslip(&w, february).await.0, Some(75_000));
}

/// Who objects knows of the charge, so his time is counted from that day; and the case tells each reader
/// whether he may answer.
#[tokio::test]
async fn an_objection_tells_who_may_answer_it() {
    let w = world().await;
    let case = open(&w, "LT-1").await;
    decide_charge(&w, &w.hr, case.id, CustodyRecovery::Payroll).await;
    let objected = object(&w.custody, &w, case.id).await.unwrap();
    assert_eq!(objected.told_via, Some(CustodyToldVia::Opened));
    assert_eq!(objected.objection_deadline, Some(day(31)));
    for (who, may) in [(&w.staff, false), (&w.hr, false), (&w.owner, true)] {
        let read = custody::damage::get(&w.custody, &caller(who), case.id)
            .await
            .unwrap();
        assert_eq!(read.may_answer, may);
    }
}

#[tokio::test]
async fn returns_without_a_case_are_found() {
    let w = world().await;
    let hr = caller(&w.hr);
    let page = PageRequest::new(None, None).unwrap();
    let filter = AssignmentFilter {
        without_case: true,
        ..AssignmentFilter::default()
    };
    returned(&w, "LT-0", Condition::Good).await;
    let damaged = returned(&w, "LT-1", Condition::Damaged).await;
    let found = custody::assignments::list(&w.custody, &hr, filter, &page)
        .await
        .unwrap();
    let ids: Vec<Uuid> = found.items.iter().map(|a| a.id).collect();
    assert_eq!(ids, [damaged]);
    let summary = custody::assignments::summary(&w.custody, &hr)
        .await
        .unwrap();
    assert_eq!(summary.returns_without_case, 1);
    custody::damage::open(&w.custody, &hr, &meta(), &opening(damaged))
        .await
        .unwrap();
    let found = custody::assignments::list(&w.custody, &hr, filter, &page)
        .await
        .unwrap();
    assert!(found.items.is_empty());
}

/// The papers of a case: the employee opens them, only who decides adds them, and none is removed once the
/// case is decided.
#[tokio::test]
async fn the_papers_of_a_case_are_for_him_and_for_who_decides() {
    let w = world().await;
    let case = open(&w, "LT-1").await;
    let officer = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::HrOfficer,
    )
    .await;
    let ask = |who: Principal, action: FileAction| {
        let w = &w;
        async move {
            let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
            DamageFiles
                .authorize(&mut tx, &caller(&who), case.id, action)
                .await
                .map_err(|error| error.code)
        }
    };
    assert_eq!(ask(w.staff, FileAction::Open).await, Ok(()));
    assert_eq!(
        ask(w.staff, FileAction::Attach).await,
        Err(ErrorCode::Forbidden)
    );
    assert_eq!(
        ask(officer, FileAction::Open).await,
        Err(ErrorCode::NotFound)
    );
    for action in [FileAction::Open, FileAction::Attach, FileAction::Remove] {
        assert_eq!(ask(w.hr, action).await, Ok(()));
    }
    charge(&w, case.id, CustodyRecovery::Payroll).await;
    assert_eq!(ask(w.hr, FileAction::Attach).await, Ok(()));
    assert_eq!(
        ask(w.hr, FileAction::Remove).await,
        Err(ErrorCode::Conflict)
    );
}

/// Waits until `count` sessions of this database stand in front of a lock.
async fn waiting(w: &World, count: i64) {
    let admin = w.db.admin_pool().await;
    for _ in 0..400 {
        let now: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity WHERE datname = $1 AND wait_event_type = 'Lock'",
        )
        .bind(w.db.name())
        .fetch_one(&admin)
        .await
        .unwrap();
        if now >= count {
            admin.close().await;
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("the sessions never met at the lock");
}

/// d0062-4: he opens the case just before midnight and waits behind a lock until after it: his time starts on the
/// day he got through, so he never loses one.
#[tokio::test]
async fn opening_the_case_at_midnight_counts_the_new_day() {
    let w = world().await;
    let case = open(&w, "LT-1").await;
    decide_charge(&w, &w.hr, case.id, CustodyRecovery::Payroll).await;
    let midnight = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 20, 59, 0).unwrap(),
    ));
    let late = Custody::new(w.db.app_user().clone(), midnight.clone());
    let mut gate = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    sqlx::query("SELECT id FROM custody_damage_cases WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(case.id)
        .execute(&mut *gate)
        .await
        .unwrap();
    let (staff, request) = (caller(&w.staff), meta());
    let (opened, ()) = tokio::join!(
        custody::damage::seen(&late, &staff, &request, case.id),
        async {
            waiting(&w, 1).await;
            midnight.advance(chrono::TimeDelta::minutes(2));
            gate.commit().await.unwrap();
        }
    );
    assert_eq!(opened.unwrap().told_on, Some(day(12)));
}

/// d530-1: the waiver and the lock of the run stand in front of the charge together. Whoever comes first,
/// the case and the payslip tell the same story.
#[tokio::test]
async fn a_waiver_and_the_lock_at_the_same_moment_agree() {
    for lock_first in [true, false] {
        let w = world().await;
        let case = open(&w, "LT-1").await;
        charge(&w, case.id, CustodyRecovery::Payroll).await;
        let january = run_for(&w, "2027-01").await;
        approve(&w, january).await;
        let mut gate = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
            .await
            .unwrap();
        sqlx::query(
            "SELECT id FROM custody_damage_cases WHERE tenant_id = $1 AND id = $2 FOR UPDATE",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(case.id)
        .execute(&mut *gate)
        .await
        .unwrap();
        let give_up = async {
            if lock_first {
                waiting(&w, 1).await;
            }
            custody::damage::waive(
                &w.custody,
                &caller(&w.hr),
                &meta(),
                case.id,
                &CustodyWaiveInput {
                    reason: "Synthetic waiver".into(),
                },
            )
            .await
        };
        let finish = async {
            if !lock_first {
                waiting(&w, 1).await;
            }
            lock(&w, january).await
        };
        let (waived, locked, ()) = tokio::join!(give_up, finish, async {
            waiting(&w, 2).await;
            gate.commit().await.unwrap();
        });
        let waived = waived.unwrap();
        assert_eq!(waived.status, CustodyDamageStatus::Waived);
        let deducted = match locked {
            Ok(status) => {
                assert_eq!(status, RunStatus::Locked);
                assert_eq!(on_payslip(&w, january).await.0, Some(75_000));
                sar(750)
            }
            Err(error) => {
                assert!(out_of_date(&error), "{error:?}");
                sar(0)
            }
        };
        let after = seen(&w, case.id).await;
        assert_eq!(
            (after.deducted_amount, after.in_payroll),
            (deducted, sar(0))
        );
        w.db.drop_database().await;
    }
}
