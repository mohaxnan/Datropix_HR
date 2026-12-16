//! T-0154 B3: what a damaged custody item costs the employee, against a real PostgreSQL (TestDb), end
//! to end: the case after the return, a person's decision, the five-days cap and the rest carried to
//! the next month, the employee's objection (nothing is deducted while it is open) and its answer by
//! another person, a run that no longer fits a changed case (at sending and at the lock), a waiver, a
//! direct payment, the clearance, who sees a case, and what the database freezes.
//!
//! Basic 4 500 SAR: daily wage 150 SAR, Art. 91 cap 750 SAR a month. The clock stands on 2026-12-11, so
//! the last day to object is 2026-12-31 and January is the first month that deducts. Synthetic data
//! only. (Lives in the payroll crate: it has custody, approvals and payroll together.)
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use approvals::requests::{Decision, DecisionInput, RequestStatus};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use custody::Custody;
use custody::assets::{AssetCategory, AssetInput};
use custody::assignments::{AssignmentInput, Condition, ReturnInput};
use custody::damage::{
    CustodyDamageCase, CustodyDamageDecisionInput, CustodyDamageFilter, CustodyDamageInput,
    CustodyDamageOutcome, CustodyDamageStatus, CustodyPaymentInput, CustodyRecovery,
    CustodyWaiveInput,
};
use custody::objections::{
    CustodyObjectionAnswerInput, CustodyObjectionInput, CustodyObjectionOutcome,
};
use custody::receipts::CustodyPrintLanguage;
use db::testing::TestDb;
use jobs::{Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, Money, PageRequest, TenantContext};
use payroll::Payroll;
use payroll::runs::{PayrollRunInput, RunStatus};
use uuid::Uuid;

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
    people::directory::seed_user_link(&mut tx, employee, staff.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let now = clock(2026, 12, 11);
    World {
        custody: Custody::new(db.app_user().clone(), now.clone()),
        payroll: Payroll::new(
            db.app_user().clone(),
            now,
            Arc::new(leave::calendar::LeaveCalendar),
            None,
        ),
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

/// `hr` charges the whole cost, 1 200 SAR.
async fn charge(w: &World, case: Uuid, recovery: CustodyRecovery) -> CustodyDamageCase {
    custody::damage::decide(
        &w.custody,
        &caller(&w.hr),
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
    let run = payroll::runs::create(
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
