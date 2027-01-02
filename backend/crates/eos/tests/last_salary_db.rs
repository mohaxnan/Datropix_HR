//! T-0290 S-F1 (migration 0176): the salary up to the last working day in the settlement, against a real PostgreSQL. Its amount is that of a
//! payroll run, so the runs are the measure here: what he is paid is compared with the payslip a run of that month gives him once he has left.
//! January 2027 is locked with everybody in it. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use approvals::requests::{Decision, DecisionInput};
use audit::RequestMeta;
use chrono::{NaiveDate, TimeZone, Utc};
use db::testing::TestDb;
use eos::Eos;
use eos::last_salary::{
    CHANGED, IN_SENT_RUN, NOT_CALCULATED, PAID_TOO_LONG, RUN_CLOSED, SENT_RUN_TOO_LONG, decide,
};
use eos::open_attendance::{TICKETS_UNPAID, TRIP_BY_HAND, TRIPS_UNPAID};
use eos::open_leaves::{BALANCE_CHANGED, LEAVE_WAITING, SettlementSubmitInput};
use eos::rules::TerminationType;
use eos::settlement_amounts::{self, SettlementEntryUpdate};
use eos::settlement_requests::{
    self, SettlementRequestInput, SettlementRequestKind, SettlementRequestsInput,
};
use eos::settlements::{self, RecalculateInput, Settlement, SettlementInput, SettlementStatus};
use jobs::{Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, Money, TenantContext};
use payroll::Payroll;
use payroll::calc::PayLine;
use payroll::carry::SalaryCarryInput;
use payroll::entry_ways::EntryPaymentWay;
use payroll::holds::{SalaryHoldDebtKind, SalaryHoldInput, SalaryHoldReasonCode};
use payroll::last_salary::{
    SettlementSalaryDecision, SettlementSalaryMonth, SettlementSalaryMonthInput,
    SettlementSalaryMonthState as State, SettlementSalaryProblem as Problem,
};
use payroll::pay_group_settings::{self, PayGroupSettingsInput};
use payroll::payments::{self, SalaryPaymentStatus, SalaryPaymentTarget};
use payroll::payslips::PayComponentName;
use payroll::reopen::PayrollRunReopenInput;
use payroll::runs::{EntryKind, PayrollRun, PayrollRunInput, RunEntryInput};
use serde_json::Value;
use uuid::Uuid;

mod last_salary_blocks;

/// The operator's check: the facts of a request are those of its record.
const FACT_CHECK: &str = include_str!("../../../bins/api/ops/builtin_request_facts.sql");
const REASON: &str = "synthetic: payroll pays it";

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
    loans::PERMISSIONS,
    eos::PERMISSIONS,
]);

struct World {
    db: TestDb,
    tenant: TenantContext,
    eos: Eos,
    payroll: Payroll,
    owner: Principal,
    hr: Principal,
    entity: Uuid,
    /// E1 (6,000.00), E2 (5,000.00), E3 (4,500.00): hired in 2020.
    people: Vec<Uuid>,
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

fn day(month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2027, month, day).unwrap()
}

/// 11 April 2027: the months January to March are over.
fn clock() -> Arc<FakeClock> {
    Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2027, 4, 11, 9, 0, 0).unwrap(),
    ))
}

/// The company, its three people and the locked run of January.
async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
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
    let mut people = Vec::new();
    for (code, wage) in [("E1", 600_000_i64), ("E2", 500_000), ("E3", 450_000)] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', '2020-01-01', $3) RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
             housing_allowance) VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', 48, $3, 0)",
        )
        .bind(t)
        .bind(id)
        .bind(wage)
        .execute(&mut *tx)
        .await
        .unwrap();
        people.push(id);
    }
    leave::ensure_setup(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    let calendar = Arc::new(leave::calendar::LeaveCalendar);
    let w = World {
        eos: Eos::new(db.app_user().clone(), clock()),
        payroll: Payroll::new(db.app_user().clone(), clock(), calendar, None),
        db,
        tenant,
        owner,
        hr,
        entity,
        people,
    };
    let january = open(&w, "2027-01").await;
    locked(&w, january).await;
    w
}

// --- payroll ---------------------------------------------------------------------------------------

async fn open(w: &World, month: &str) -> Uuid {
    let input = PayrollRunInput {
        legal_entity_id: w.entity,
        month: month.into(),
    };
    payroll::runs::create(&w.payroll, &caller(&w.hr), &meta(), &input)
        .await
        .unwrap()
        .id
}

async fn calculate(w: &World, run: Uuid) -> PayrollRun {
    payroll::runs::calculate_run(&w.payroll, &caller(&w.hr), &meta(), run)
        .await
        .unwrap()
}

async fn send(w: &World, run: Uuid) -> PayrollRun {
    calculate(w, run).await;
    payroll::runs::review(&w.payroll, &caller(&w.hr), &meta(), run)
        .await
        .unwrap()
}

async fn locked(w: &World, run: Uuid) -> PayrollRun {
    let sent = send(w, run).await;
    answer(w, sent.approval_request_id.unwrap(), Decision::Approve).await;
    payroll::runs::lock(&w.payroll, &caller(&w.hr), &meta(), run)
        .await
        .unwrap()
}

/// The owner decides `request`, and the worker applies it with the rights of its own database role.
async fn answer(w: &World, request: Uuid, decision: Decision) {
    let engine = &w.eos.approvals;
    let owner = caller(&w.owner);
    let now = approvals::requests::get(engine, &owner, request)
        .await
        .unwrap();
    let input = DecisionInput {
        decision,
        activation: now.request.activation,
        comment: Some("synthetic".into()),
    };
    approvals::requests::decide(engine, &owner, &meta(), request, &input)
        .await
        .unwrap();
    let mut registry = JobRegistry::new();
    let options = jobs::JobOptions::default;
    let (of_runs, of_settlements) = (payroll::decision::DECISION_JOB, eos::decision::DECISION_JOB);
    registry
        .register_job(
            of_runs.clone(),
            payroll::decision::DecisionHandler,
            options(),
        )
        .unwrap();
    let handler = eos::decision::DecisionHandler {
        module: Eos::new(w.db.app_worker().clone(), clock()),
    };
    registry
        .register_job(of_settlements.clone(), handler, options())
        .unwrap();
    for job in [of_runs, of_settlements] {
        for event in [
            approvals::REQUEST_APPROVED,
            approvals::REQUEST_REJECTED,
            approvals::REQUEST_CANCELLED,
        ] {
            registry
                .subscribe(event, job.clone(), Retry::UpTo(3))
                .unwrap();
        }
    }
    let config = WorkerConfig::new("last-salary");
    let worker = Worker::new(w.db.app_worker().clone(), registry, config).unwrap();
    for _ in 0..20 {
        if worker.run_once().await.unwrap() == 0 {
            return;
        }
    }
    panic!("the queue did not drain");
}

/// His payslip in `run`: (net, lines). None: the run does not pay him.
async fn payslip(w: &World, run: Uuid, employee: Uuid) -> Option<(i64, Value)> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query_as(
        "SELECT net_amount, lines FROM payroll_payslips WHERE run_id = $1 AND employee_id = $2",
    )
    .bind(run)
    .bind(employee)
    .fetch_optional(&mut *tx)
    .await
    .unwrap()
}

// --- the database ---------------------------------------------------------------------------------

/// Runs one statement with `$1` = the company and `$2` = `id`.
async fn sql(w: &World, statement: &'static str, id: Uuid) -> Result<(), sqlx::Error> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(statement)
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await.unwrap();
    Ok(())
}

async fn number(w: &World, statement: &'static str, id: Uuid) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query_scalar(statement)
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .unwrap()
}

/// The facts of every request are those of its record.
async fn facts_agree(w: &World) {
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let differs = sqlx::query(FACT_CHECK).fetch_all(&mut *tx).await.unwrap();
    assert!(differs.is_empty(), "the facts are those of the record");
}

/// The days that `settlement` holds now.
async fn held_days(w: &World, settlement: Uuid) -> i64 {
    const HELD: &str =
        "SELECT count(*) FROM payroll_settled_days WHERE settlement_id = $1 AND ended_at IS NULL";
    number(w, HELD, settlement).await
}

async fn left(w: &World, employee: Uuid, last: NaiveDate) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET status = 'INACTIVE', end_date = $2 WHERE id = $1")
        .bind(employee)
        .bind(last)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// An approved penalty of `amount`, to be deducted from February on.
async fn penalty(w: &World, employee: Uuid, amount: i64) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, discovered_on, prior_count, \
         occurrence, penalty_kind, deduction_bp, daily_wage, deduction_amount, investigation_notes) \
         VALUES ($1, $2, 'LATE_15', DATE '2027-01-20', DATE '2027-01-20', 0, 1, 'DEDUCTION', 10000, 20000, $3, 'Synthetic') RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(amount)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE discipline_violations SET status = 'APPROVED', decided_at = now(), deduct_month = DATE '2027-02-01' WHERE id = $1",
    )
    .bind(id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

/// He objects to penalty `fine`, and nobody answered yet.
async fn objection(w: &World, fine: Uuid) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO discipline_objections (tenant_id, violation_id, employee_id, filed_by_membership_id, text, objection_deadline, \
         answer_due_on) SELECT tenant_id, id, employee_id, $2, 'Synthetic', DATE '2027-12-31', DATE '2028-01-15' \
         FROM discipline_violations WHERE id = $1",
    )
    .bind(fine)
    .bind(w.hr.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// A charge of `amount` for a damaged item he gave back. He was told of it in December.
async fn charge(w: &World, employee: Uuid, amount: i64) -> Uuid {
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let assignment: Uuid = sqlx::query_scalar(
        "WITH a AS (INSERT INTO custody_assets (tenant_id, asset_code, category, name) VALUES ($1, 'L1', 'LAPTOP', 'Synthetic') RETURNING id) \
         INSERT INTO custody_assignments (tenant_id, asset_id, employee_id, assigned_on, condition_out, status, returned_on, condition_in) \
         SELECT $1, id, $2, DATE '2026-01-01', 'GOOD', 'RETURNED', DATE '2026-11-30', 'DAMAGED' FROM a RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO custody_damage_cases (tenant_id, assignment_id, employee_id, cause, description, estimated_cost, \
         opened_by_membership_id) VALUES ($1, $2, $3, 'DAMAGED', 'Synthetic damage', $4, $5) RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(assignment)
    .bind(employee)
    .bind(amount)
    .bind(w.hr.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    for step in [
        "UPDATE custody_damage_cases SET status = 'CHARGED', decided_at = TIMESTAMPTZ '2026-12-01 09:00:00+00', \
         decided_by_membership_id = $2, decision_reason = 'Synthetic', charge_amount = estimated_cost, due_amount = estimated_cost, \
         recovery = 'PAYROLL' WHERE id = $1 AND $2::uuid IS NOT NULL",
        "UPDATE custody_damage_cases SET told_on = DATE '2026-12-01', told_via = 'OPENED', court_deadline = DATE '2026-12-16', \
         objection_deadline = DATE '2026-12-16', deduct_month = DATE '2027-02-01' WHERE id = $1 AND $2::uuid IS NOT NULL",
    ] {
        sqlx::query(step)
            .bind(id)
            .bind(w.hr.membership_id)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    id
}

/// A loan of three instalments of 500.00 from February on, paid out long ago.
async fn loan(w: &World, employee: Uuid) -> Uuid {
    // As the owner of the tables: the app never writes `payout_required`.
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month, payout_required) \
         VALUES ($1, $2, 'LOAN', 150000, 3, DATE '2027-02-01', false) RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    for planned in loans::schedule::plan(150_000, 3, day(2, 1)) {
        sqlx::query(
            "INSERT INTO loan_installments (tenant_id, loan_id, seq, due_month, amount) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(id)
        .bind(planned.seq)
        .bind(planned.due_month)
        .bind(planned.amount)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    sqlx::query("UPDATE loans SET status = 'ACTIVE', decided_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    id
}

/// Approved unpaid leave.
async fn unpaid_leave(w: &World, employee: Uuid, from: NaiveDate, to: NaiveDate) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let stored = sqlx::query(
        "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
         days, pay_breakdown, status, decided_at) \
         SELECT $1, $2, id, code, $3, $4, $4 - $3 + 1, '[]', 'APPROVED', now() \
         FROM leave_types WHERE tenant_id = $1 AND code = 'unpaid' ORDER BY effective_from DESC LIMIT 1",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(from)
    .bind(to)
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(stored.rows_affected(), 1);
    tx.commit().await.unwrap();
}

/// Something entered for him in `run`.
async fn entry(
    w: &World,
    (run, employee): (Uuid, Uuid),
    (kind, code): (EntryKind, &str),
    amount: i64,
) {
    let input = RunEntryInput {
        code: Some(code.into()),
        ..entry_of(employee, kind, amount)
    };
    payroll::runs::add_entry(&w.payroll, &caller(&w.hr), &meta(), run, &input)
        .await
        .unwrap();
}

fn entry_of(employee: Uuid, kind: EntryKind, amount: i64) -> RunEntryInput {
    RunEntryInput {
        employee_id: employee,
        kind,
        code: None,
        name_ar: None,
        name_en: None,
        amount: Some(Money::from_halalas(amount)),
        overtime_minutes: None,
        days: None,
        note: None,
        idempotency_key: None,
        consent_on: None,
        payment_way: None,
        reason: None,
    }
}

// --- the settlement ------------------------------------------------------------------------------

async fn draft(w: &World, employee: Uuid, last: NaiveDate) -> Settlement {
    let input = SettlementInput {
        employee_id: employee,
        termination_type: TerminationType::Resignation,
        last_working_day: CivilDate::from_naive(last),
        note: None,
    };
    settlements::create(&w.eos, &caller(&w.hr), &meta(), &input)
        .await
        .unwrap()
}

async fn again(w: &World, id: Uuid) -> Settlement {
    settlements::recalculate(
        &w.eos,
        &caller(&w.hr),
        &meta(),
        id,
        &RecalculateInput::default(),
    )
    .await
    .unwrap()
}

async fn submit(w: &World, id: Uuid) -> Result<Settlement, AppError> {
    settlements::submit(&w.eos, &caller(&w.hr), &meta(), id).await
}

async fn read(w: &World, id: Uuid) -> Settlement {
    settlements::get(&w.eos, &caller(&w.hr), id).await.unwrap()
}

fn month<'a>(s: &'a Settlement, month: &str) -> &'a SettlementSalaryMonth {
    s.salary_months
        .iter()
        .find(|one| one.month == month)
        .unwrap()
}

fn paid(s: &Settlement) -> (i64, i64) {
    (s.salary_to_pay.halalas(), s.salary_to_take.halalas())
}

fn says(s: &Settlement, warning: &str) -> bool {
    s.warnings.iter().any(|one| one == warning)
}

fn saying(decision: SettlementSalaryDecision, seen: i64) -> SettlementSalaryMonthInput {
    let left_out = decision == SettlementSalaryDecision::LeaveOut;
    SettlementSalaryMonthInput {
        decision,
        reason: left_out.then(|| REASON.to_owned()),
        seen_amount: seen,
    }
}

#[track_caller]
fn refused<T: std::fmt::Debug>(
    answer: Result<T, AppError>,
    code: ErrorCode,
    field: &str,
    detail: &str,
) {
    let error = answer.unwrap_err();
    let found = error
        .details
        .first()
        .map(|one| (one.field.as_str(), one.code.as_str()));
    assert_eq!(
        (error.code, found),
        (code, Some((field, detail))),
        "{error:?}"
    );
}

/// The one month of `s` is what `run` pays him once it knows that he left.
async fn same_as_run(w: &World, s: &Settlement, run: Uuid) {
    let (employee, last) = (s.employee_id, s.last_working_day.as_naive());
    left(w, employee, last).await;
    calculate(w, run).await;
    let (net, lines) = payslip(w, run, employee).await.unwrap();
    let [one] = s.salary_months.as_slice() else {
        panic!("one month: {:?}", s.salary_months);
    };
    assert_eq!(serde_json::to_value(&one.lines).unwrap(), lines, "{last}");
    assert_eq!((one.amount, one.counts, one.problem), (net, true, None));
    let slip = payroll::payslips::get(&w.payroll, &caller(&w.hr), run, employee)
        .await
        .unwrap();
    assert_eq!(
        (&one.component_names, one.words),
        (&slip.component_names, slip.facts.words),
        "the lines are named as on the payslip"
    );
    assert_eq!(paid(s), (net, 0));
    let sums = (s.net_amount, s.award_amount, s.leave_encashment);
    assert_eq!(
        sums.0.halalas(),
        sums.1.halalas() + sums.2.halalas() + net,
        "the net has it once"
    );
    // The same once he has left.
    assert_eq!(again(w, s.id).await.salary_months, s.salary_months);
}

// --- what it is worth ----------------------------------------------------------------------------

/// A whole month and a part of one, with what stands in the open run, unpaid leave, a penalty, a custody charge and a court hold.
#[tokio::test]
async fn the_salary_is_that_of_a_run() {
    let w = world().await;
    let [one, two, three] = [w.people[0], w.people[1], w.people[2]];
    // No run of February yet: it is calculated as one all the same, and none is left behind.
    let whole = draft(&w, three, day(2, 28)).await;
    assert_eq!(whole.salary_months[0].run_id, None);
    assert!(whole.salary_to_pay.halalas() > 0);
    const RUNS: &str = "SELECT count(*) FROM payroll_runs WHERE legal_entity_id = $1";
    assert_eq!(number(&w, RUNS, w.entity).await, 1);

    let february = open(&w, "2027-02").await;
    same_as_run(&w, &again(&w, whole.id).await, february).await;

    unpaid_leave(&w, two, day(2, 3), day(2, 4)).await;
    same_as_run(&w, &draft(&w, two, day(2, 14)).await, february).await;

    entry(&w, (february, one), (EntryKind::Addition, "BONUS"), 12_345).await;
    entry(
        &w,
        (february, one),
        (EntryKind::Deduction, "TRAFFIC_FINE"),
        5_000,
    )
    .await;
    // One with a name of its own.
    let gift = RunEntryInput {
        code: None,
        name_ar: Some("هدية تجريبية".into()),
        name_en: Some("Synthetic gift".into()),
        ..entry_of(one, EntryKind::Addition, 7_000)
    };
    payroll::runs::add_entry(&w.payroll, &caller(&w.hr), &meta(), february, &gift)
        .await
        .unwrap();
    penalty(&w, one, 200_000).await;
    charge(&w, one, 30_000).await;
    let order = SalaryHoldInput {
        from_month: "2027-02".into(),
        reason_code: SalaryHoldReasonCode::CourtOrder,
        document_reference: "SYN-COURT-1".into(),
        debt_kind: SalaryHoldDebtKind::Nafaqa,
        share_bp: Some(2_500),
        month_amount: None,
        reason: "Synthetic court order reason".into(),
    };
    payroll::holds::hold(&w.payroll, &caller(&w.owner), &meta(), one, &order)
        .await
        .unwrap();
    let part = draft(&w, one, day(2, 20)).await;
    let feb = month(&part, "2027-02");
    assert!(feb.held_amount.halalas() > 0, "{feb:?}");
    let named = |one: &PayComponentName| one.name_en == "Synthetic gift";
    assert!(feb.component_names.iter().any(named), "{feb:?}");
    assert!(
        feb.kept_back.halalas() > 0,
        "the limits of a month: {feb:?}"
    );
    for code in ["BONUS", "TRAFFIC_FINE", "DISCIPLINARY_DEDUCTION"] {
        assert!(feb.lines.iter().any(|line| line.code == code), "{code}");
    }
    same_as_run(&w, &part, february).await;
    w.db.drop_database().await;
}

/// q1138-1: the group counts attendance to the 20th. Unpaid leave of 25 February is March's, as in the runs, and in no month twice.
#[tokio::test]
async fn a_day_after_the_cut_off_is_counted_once() {
    let w = world().await;
    let (one, owner) = (w.people[0], caller(&w.owner));
    let groups = payroll::pay_groups::list(&w.payroll, &owner, Some(w.entity))
        .await
        .unwrap();
    let group = groups.items.iter().find(|g| g.is_default).unwrap().id;
    let now = pay_group_settings::get(&w.payroll, &owner, group)
        .await
        .unwrap();
    let input = PayGroupSettingsInput {
        pay_day: now.pay_day,
        cutoff_day: Some(Some(20)),
        attendance_source: now.attendance_source,
        payslip_sharing: now.payslip_sharing,
        expected_version: now.version,
    };
    pay_group_settings::set(&w.payroll, &owner, &meta(), group, &input)
        .await
        .unwrap();
    let february = open(&w, "2027-02").await;
    unpaid_leave(&w, one, day(2, 25), day(2, 25)).await;

    let s = draft(&w, one, day(3, 31)).await;
    let leave = |lines: &[PayLine]| {
        lines
            .iter()
            .filter(|line| line.code == "UNPAID_LEAVE")
            .count()
    };
    let (feb, mar) = (month(&s, "2027-02"), month(&s, "2027-03"));
    assert_eq!(
        (leave(&feb.lines), leave(&mar.lines)),
        (0, 1),
        "{feb:?} {mar:?}"
    );

    // The runs say the same once he has left: February, then March.
    left(&w, one, day(3, 31)).await;
    calculate(&w, february).await;
    let (net, lines) = payslip(&w, february, one).await.unwrap();
    assert_eq!(serde_json::to_value(&feb.lines).unwrap(), lines);
    assert_eq!(feb.amount, net);
    locked(&w, february).await;
    let march = open(&w, "2027-03").await;
    calculate(&w, march).await;
    let (net, lines) = payslip(&w, march, one).await.unwrap();
    assert_eq!(serde_json::to_value(&mar.lines).unwrap(), lines);
    assert_eq!(mar.amount, net);
    w.db.drop_database().await;
}

/// Nothing of a calculation stays: the run of the others, his penalty and his own record are what they were.
#[tokio::test]
async fn calculating_a_settlement_changes_nothing_else() {
    let w = world().await;
    let one = w.people[0];
    let february = open(&w, "2027-02").await;
    let fine = penalty(&w, one, 10_000).await;
    let before = calculate(&w, february).await;
    let slip = payslip(&w, february, one).await;
    draft(&w, one, day(2, 10)).await;
    let after = payroll::runs::get(&w.payroll, &caller(&w.hr), february)
        .await
        .unwrap();
    assert_eq!(
        (after.net_total, after.status),
        (before.net_total, before.status)
    );
    assert!(!after.needs_recalculation);
    assert_eq!(payslip(&w, february, one).await, slip);
    const HELD: &str = "SELECT held_amount FROM discipline_violations WHERE id = $1";
    assert_eq!(number(&w, HELD, fine).await, 10_000);
    const ACTIVE: &str = "SELECT count(*) FROM employees WHERE id = $1 AND status <> 'INACTIVE' AND end_date IS NULL";
    assert_eq!(number(&w, ACTIVE, one).await, 1);
    w.db.drop_database().await;
}

// --- one day, one payment -------------------------------------------------------------------------

/// From the sending on no run pays him; rejected, the run has him again; confirmed, his penalty and his charge are deducted once.
#[tokio::test]
async fn a_month_is_paid_once() {
    let w = world().await;
    let one = w.people[0];
    let february = open(&w, "2027-02").await;
    let fine = penalty(&w, one, 10_000).await;
    let damage = charge(&w, one, 15_000).await;
    calculate(&w, february).await;
    let s = draft(&w, one, day(2, 20)).await;
    assert_eq!(held_days(&w, s.id).await, 0, "a draft holds nothing");

    let sent = submit(&w, s.id).await.unwrap();
    assert_eq!(held_days(&w, s.id).await, 20);
    facts_agree(&w).await;
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let fact: Option<i64> = sqlx::query_scalar(
        "SELECT (facts ->> 'salary_to_pay')::bigint FROM approval_requests WHERE id = $1",
    )
    .bind(sent.approval_request_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(fact, Some(s.salary_to_pay.halalas()));
    drop(tx);

    // The run of before the sending is not locked with him, whoever tries.
    let run = payroll::runs::get(&w.payroll, &caller(&w.hr), february)
        .await
        .unwrap();
    assert!(run.needs_recalculation);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for step in ["REVIEWED", "APPROVED"] {
        sqlx::query(
            "UPDATE payroll_runs SET status = $2, needs_recalculation = false WHERE id = $1",
        )
        .bind(february)
        .bind(step)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    let lock =
        sqlx::query("UPDATE payroll_runs SET status = 'LOCKED', locked_at = now() WHERE id = $1")
            .bind(february)
            .execute(&mut *tx)
            .await;
    let refusal = lock.unwrap_err().to_string();
    assert!(refusal.contains("final settlement"), "{refusal}");
    drop(tx);
    calculate(&w, february).await;
    assert!(payslip(&w, february, one).await.is_none());
    assert!(payslip(&w, february, w.people[1]).await.is_some());

    // Rejected: the days are free, and the run has him again.
    answer(&w, sent.approval_request_id.unwrap(), Decision::Reject).await;
    assert_eq!(read(&w, s.id).await.status, SettlementStatus::Draft);
    assert_eq!(held_days(&w, s.id).await, 0);
    calculate(&w, february).await;
    assert!(payslip(&w, february, one).await.is_some());

    let sent = submit(&w, s.id).await.unwrap();
    locked(&w, february).await;
    assert!(payslip(&w, february, one).await.is_none());
    answer(&w, sent.approval_request_id.unwrap(), Decision::Approve).await;
    let done = read(&w, s.id).await;
    assert_eq!(done.status, SettlementStatus::Confirmed);
    assert_eq!(held_days(&w, s.id).await, 20);
    const FINE: &str = "SELECT deducted_total FROM discipline_violations \
         WHERE id = $1 AND deducted_at IS NOT NULL AND deducted_by_settlement_id IS NOT NULL AND payroll_run_id IS NULL";
    assert_eq!(number(&w, FINE, fine).await, 10_000);
    const DAMAGE: &str = "SELECT deducted_total FROM custody_damage_cases WHERE id = $1 AND status = 'RECOVERED' AND held_amount = 0";
    assert_eq!(number(&w, DAMAGE, damage).await, 15_000);
    w.db.drop_database().await;
}

/// The run of February is locked between the sending and the approval, and March has none: February stands as it was sent, March is worked out
/// again without what February took, and the penalty is deducted once.
#[tokio::test]
async fn a_month_locked_while_the_settlement_waits_stands() {
    let w = world().await;
    let one = w.people[0];
    let february = open(&w, "2027-02").await;
    let fine = penalty(&w, one, 10_000).await;
    let s = draft(&w, one, day(3, 10)).await;
    assert!(month(&s, "2027-02").counts && month(&s, "2027-03").counts);
    let sent = submit(&w, s.id).await.unwrap();
    assert!(!says(&read(&w, s.id).await, RUN_CLOSED));
    locked(&w, february).await;
    assert!(
        says(&read(&w, s.id).await, RUN_CLOSED),
        "the approver reads it before he decides"
    );
    answer(&w, sent.approval_request_id.unwrap(), Decision::Approve).await;
    let done = read(&w, s.id).await;
    assert!(says(&done, RUN_CLOSED), "it stays: {:?}", done.warnings);
    let found = (done.status, paid(&done));
    assert_eq!(
        found,
        (SettlementStatus::Confirmed, paid(&s)),
        "{:?}",
        done.warnings
    );
    const FINE: &str = "SELECT deducted_total FROM discipline_violations WHERE id = $1 AND deducted_at IS NOT NULL";
    assert_eq!(number(&w, FINE, fine).await, 10_000);
    w.db.drop_database().await;
}

/// q1138-12: as above, but he objects to the penalty after the run was locked. The settlement cannot deduct it, so it goes back to DRAFT and does
/// not hang: with March to be worked out as well, and with February alone.
#[tokio::test]
async fn an_objection_after_the_run_closed_sends_it_back() {
    let w = world().await;
    let february = open(&w, "2027-02").await;
    let mut waiting = Vec::new();
    for (one, last) in [(w.people[0], day(3, 10)), (w.people[1], day(2, 20))] {
        let fine = penalty(&w, one, 10_000).await;
        let s = draft(&w, one, last).await;
        assert!(month(&s, "2027-02").counts);
        waiting.push((fine, submit(&w, s.id).await.unwrap()));
    }
    locked(&w, february).await;
    for (fine, sent) in waiting {
        objection(&w, fine).await;
        answer(&w, sent.approval_request_id.unwrap(), Decision::Approve).await;
        let back = read(&w, sent.id).await;
        assert_eq!(back.status, SettlementStatus::Draft, "{:?}", back.warnings);
        assert!(says(&back, CHANGED), "{:?}", back.warnings);
        assert_eq!(held_days(&w, sent.id).await, 0);
        const TAKEN: &str = "SELECT deducted_total FROM discipline_violations WHERE id = $1 AND deducted_at IS NULL";
        assert_eq!(number(&w, TAKEN, fine).await, 0);
        let again = again(&w, sent.id).await;
        let february = month(&again, "2027-02");
        assert_eq!(february.problem, Some(Problem::RunClosed));
    }
    w.db.drop_database().await;
}

/// q1138-2: the open run held an instalment when the settlement was drafted. The settlement takes the whole loan and is confirmed, whether or
/// not the run is calculated in between.
#[tokio::test]
async fn an_instalment_of_the_open_run_goes_with_the_settlement() {
    let w = world().await;
    let february = open(&w, "2027-02").await;
    let people = [(w.people[0], false), (w.people[1], true)];
    let loans = [loan(&w, w.people[0]).await, loan(&w, w.people[1]).await];
    const HELD: &str =
        "SELECT count(*) FROM loan_installments WHERE loan_id = $1 AND payroll_run_id IS NOT NULL";
    const DONE: &str = "SELECT count(*) FROM loan_installments i JOIN loans l ON l.id = i.loan_id \
         WHERE l.id = $1 AND l.status = 'COMPLETED' AND i.status = 'SETTLED' AND i.eos_settlement_id IS NOT NULL";
    calculate(&w, february).await;
    for ((employee, between), loan) in people.into_iter().zip(loans) {
        assert_eq!(number(&w, HELD, loan).await, 1);
        let s = draft(&w, employee, day(2, 20)).await;
        assert_eq!(s.loan_deduction.halalas(), 150_000, "between: {between}");
        assert!(!says(&s, "LOANS_IN_PAYROLL"));
        let feb = month(&s, "2027-02");
        assert!(feb.counts);
        assert!(
            feb.lines.iter().all(|line| line.code != "LOAN_INSTALLMENT"),
            "the loan is in one place only: {feb:?}"
        );
        assert_eq!(number(&w, HELD, loan).await, 1, "a draft frees nothing");
        let sent = submit(&w, s.id).await.unwrap();
        assert_eq!(number(&w, HELD, loan).await, 0);
        if between {
            calculate(&w, february).await;
            assert_eq!(number(&w, HELD, loan).await, 0);
        }
        answer(&w, sent.approval_request_id.unwrap(), Decision::Approve).await;
        let done = read(&w, s.id).await;
        assert_eq!(
            done.status,
            SettlementStatus::Confirmed,
            "{:?}",
            done.warnings
        );
        assert_eq!(number(&w, DONE, loan).await, 3);
    }
    locked(&w, february).await;
    w.db.drop_database().await;
}

/// q1138-3: February was skipped and March has its run. February is calculated, sent and confirmed all the same, and stays skipped; to take the
/// skip back for good is refused as before.
#[tokio::test]
async fn a_skipped_month_before_an_open_run_is_settled() {
    let w = world().await;
    let (one, hr) = (w.people[0], caller(&w.hr));
    let february = open(&w, "2027-02").await;
    let skip = payroll::month_order::PayrollRunSkipInput {
        reason: "Synthetic reason of a skip".into(),
        wages_paid_outside: true,
    };
    payroll::month_order::skip(&w.payroll, &hr, &meta(), february, &skip)
        .await
        .unwrap();
    let march = open(&w, "2027-03").await;
    calculate(&w, march).await;

    let s = draft(&w, one, day(3, 31)).await;
    let feb = month(&s, "2027-02");
    assert_eq!((feb.state, feb.problem), (State::Skipped, None));
    assert!(feb.amount > 0);
    // Nobody decided: the approver reads that the month is not paid (q1163-4).
    let unsaid = submit(&w, s.id).await.unwrap();
    let request = unsaid.approval_request_id.unwrap();
    const SKIPS: &str = "SELECT coalesce((facts ->> 'salary_months_skipped')::bigint, 0) FROM approval_requests WHERE id = $1";
    assert_eq!(number(&w, SKIPS, request).await, 1);
    facts_agree(&w).await;
    answer(&w, request, Decision::Reject).await;
    let pay = saying(SettlementSalaryDecision::Pay, feb.amount);
    let s = decide(&w.eos, &hr, &meta(), (s.id, "2027-02"), &pay)
        .await
        .unwrap();
    assert!(month(&s, "2027-02").counts && month(&s, "2027-03").counts);
    let sent = submit(&w, s.id).await.unwrap();
    let request = sent.approval_request_id.unwrap();
    assert_eq!(number(&w, SKIPS, request).await, 0);
    answer(&w, request, Decision::Approve).await;
    let done = read(&w, s.id).await;
    assert_eq!(
        done.status,
        SettlementStatus::Confirmed,
        "{:?}",
        done.warnings
    );
    const SKIPPED: &str = "SELECT count(*) FROM payroll_runs WHERE id = $1 AND status = 'SKIPPED'";
    assert_eq!(number(&w, SKIPPED, february).await, 1);

    // Kept to the end of a transaction, the same change is refused by the database.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE payroll_runs SET status = 'DRAFT', skipped_at = NULL, skip_reason = NULL WHERE id = $1")
        .bind(february)
        .execute(&mut *tx)
        .await
        .unwrap();
    assert!(tx.commit().await.is_err());
    assert_eq!(number(&w, SKIPPED, february).await, 1);
    w.db.drop_database().await;
}

/// The run that was sent first keeps the month; a locked one that went past his last day is only named.
#[tokio::test]
async fn a_sent_run_keeps_its_month() {
    let w = world().await;
    let [one, two] = [w.people[0], w.people[1]];
    let february = open(&w, "2027-02").await;
    send(&w, february).await;
    let s = draft(&w, one, day(2, 28)).await;
    assert_eq!(month(&s, "2027-02").state, State::RunNotLocked);
    assert_eq!(paid(&s), (0, 0));
    assert!(says(&s, IN_SENT_RUN));
    submit(&w, s.id).await.unwrap();
    assert_eq!(held_days(&w, s.id).await, 0);

    let early = draft(&w, two, day(1, 20)).await;
    let january = month(&early, "2027-01");
    assert_eq!(january.state, State::PaidTooLong);
    assert_eq!(
        (january.from.as_naive(), january.to.as_naive()),
        (day(1, 21), day(1, 31))
    );
    assert!(says(&early, PAID_TOO_LONG));
    assert_eq!(paid(&early), (0, 0));
    w.db.drop_database().await;
}

/// q1163-3: a run that is only sent has paid nobody. It is named with the days after his last one, and only once it is locked it paid too long.
#[tokio::test]
async fn a_sent_run_did_not_pay_too_long() {
    let w = world().await;
    let february = open(&w, "2027-02").await;
    let sent = send(&w, february).await;
    let s = draft(&w, w.people[0], day(2, 20)).await;
    let days = |s: &Settlement| {
        let one = month(s, "2027-02");
        (one.state, one.from.as_naive(), one.to.as_naive())
    };
    assert_eq!(days(&s), (State::SentRunTooLong, day(2, 21), day(2, 28)));
    assert!(says(&s, SENT_RUN_TOO_LONG) && !says(&s, PAID_TOO_LONG));
    assert_eq!(paid(&s), (0, 0));
    // A whole month after it.
    let early = draft(&w, w.people[1], day(1, 31)).await;
    assert_eq!(days(&early), (State::SentRunTooLong, day(2, 1), day(2, 28)));
    assert!(!says(&early, PAID_TOO_LONG));

    answer(&w, sent.approval_request_id.unwrap(), Decision::Approve).await;
    assert!(
        !says(&again(&w, s.id).await, PAID_TOO_LONG),
        "approved only"
    );
    payroll::runs::lock(&w.payroll, &caller(&w.hr), &meta(), february)
        .await
        .unwrap();
    let s = again(&w, s.id).await;
    assert_eq!(days(&s), (State::PaidTooLong, day(2, 21), day(2, 28)));
    assert!(says(&s, PAID_TOO_LONG) && !says(&s, SENT_RUN_TOO_LONG));
    w.db.drop_database().await;
}

/// January is locked and was not paid; HR let it go with February, which the settlement then pays. January stays a salary of its own run: it is
/// due there again, once, and no part of the settlement.
#[tokio::test]
async fn an_unpaid_salary_before_it_stays_with_its_run() {
    let w = world().await;
    let (one, hr) = (w.people[0], caller(&w.hr));
    const JANUARY: &str = "SELECT p.run_id FROM payroll_payslips p JOIN payroll_runs r ON r.id = p.run_id \
         WHERE p.employee_id = $1 AND r.period_start = DATE '2027-01-01'";
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let january: Uuid = sqlx::query_scalar(JANUARY)
        .bind(one)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    drop(tx);
    let february = open(&w, "2027-02").await;
    let his = async || {
        let page = payments::list(&w.payroll, &hr, january).await.unwrap();
        let mut items = page.items.into_iter();
        items.find(|item| item.employee.employee_id == one).unwrap()
    };
    let row = his().await;
    let later = SalaryCarryInput {
        payslips: vec![SalaryPaymentTarget {
            payslip_id: row.payslip_id,
            expected_version: row.version,
        }],
        reason: REASON.into(),
        idempotency_key: Uuid::now_v7(),
    };
    payroll::carry::carry(&w.payroll, &hr, &meta(), january, &later)
        .await
        .unwrap();
    assert_eq!(his().await.carried.unwrap().run_id, Some(february));

    let s = draft(&w, one, day(2, 20)).await;
    let months: Vec<&str> = s.salary_months.iter().map(|m| m.month.as_str()).collect();
    assert_eq!(months, ["2027-02"]);
    submit(&w, s.id).await.unwrap();
    locked(&w, february).await;
    let back = his().await;
    assert!(back.carried.is_none(), "{back:?}");
    assert_eq!(
        (back.status, back.amount),
        (SalaryPaymentStatus::Due, row.amount)
    );
    let whole = Some((row.amount.halalas(), false));
    let page = last_salary_blocks::blocks(&w, january).await;
    assert_eq!(last_salary_blocks::of_him(&page, one), whole);
    let page = payments::list(&w.payroll, &hr, february).await.unwrap();
    let of_him = page.items.iter().chain(&page.earlier);
    assert_eq!(
        of_him
            .filter(|item| item.employee.employee_id == one)
            .count(),
        0
    );
    w.db.drop_database().await;
}

/// A run that is being worked on is never waited for, and nothing is sent beside it.
#[tokio::test]
async fn sending_does_not_pass_a_run_at_work() {
    let w = world().await;
    let february = open(&w, "2027-02").await;
    let s = draft(&w, w.people[0], day(2, 20)).await;
    let mut other = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("SELECT id FROM payroll_runs WHERE id = $1 FOR UPDATE")
        .bind(february)
        .execute(&mut *other)
        .await
        .unwrap();
    refused(
        submit(&w, s.id).await,
        ErrorCode::Conflict,
        "month",
        "PAYROLL_BUSY",
    );
    assert_eq!(held_days(&w, s.id).await, 0);
    drop(other);
    // Both at once: whoever is second sees what the first did, and nobody is paid twice.
    let me = caller(&w.hr);
    let about = meta();
    let (run, sent) = tokio::join!(
        payroll::runs::calculate_run(&w.payroll, &me, &about, february),
        submit(&w, s.id),
    );
    assert!(run.is_ok() || sent.is_ok(), "{run:?} {sent:?}");
    if sent.is_err() {
        submit(&w, s.id).await.unwrap();
    }
    locked(&w, february).await;
    assert!(payslip(&w, february, w.people[0]).await.is_none());
    assert_eq!(held_days(&w, s.id).await, 20);
    w.db.drop_database().await;
}

// --- what changed meanwhile ----------------------------------------------------------------------

/// Another amount than the draft says is not sent; another one than was sent is not confirmed.
#[tokio::test]
async fn another_amount_goes_back() {
    let w = world().await;
    let one = w.people[0];
    let s = draft(&w, one, day(2, 20)).await;
    unpaid_leave(&w, one, day(2, 2), day(2, 3)).await;
    refused(
        submit(&w, s.id).await,
        ErrorCode::Conflict,
        "salary_months",
        CHANGED,
    );
    let less = again(&w, s.id).await;
    assert!(less.salary_to_pay < s.salary_to_pay);
    let sent = submit(&w, s.id).await.unwrap();
    unpaid_leave(&w, one, day(2, 9), day(2, 9)).await;
    answer(&w, sent.approval_request_id.unwrap(), Decision::Approve).await;
    let back = read(&w, s.id).await;
    assert_eq!(back.status, SettlementStatus::Draft);
    assert!(says(&back, CHANGED), "{:?}", back.warnings);
    assert_eq!(held_days(&w, s.id).await, 0);
    w.db.drop_database().await;
}

/// The last working day that the real settlements tell leave, or the field and code of the refusal.
async fn told_to_leave(w: &World, employee: Uuid, hold: bool) -> Result<Option<NaiveDate>, String> {
    use leave::cancel::Settlements;
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    eos::leavers::KnownLeavers
        .sent_to(&mut tx, employee, hold)
        .await
        .map_err(|error| error.details[0].code.clone())
}

/// A settlement that was sent or confirmed keeps the leave it counted: HR cannot take it back. While it is a draft, or in the hands of somebody
/// else, leave hears that too.
#[tokio::test]
async fn a_leave_that_was_settled_is_not_taken_back() {
    let w = world().await;
    let (one, two) = (w.people[0], w.people[1]);
    unpaid_leave(&w, one, day(2, 3), day(2, 4)).await;
    let s = draft(&w, one, day(2, 20)).await;
    let module = leave::Leave::new(w.db.app_user().clone(), clock())
        .with_pay_runs(Arc::new(payroll::time_locks::LockedMonths))
        .with_settlements(Arc::new(eos::leavers::KnownLeavers));
    let hr = caller(&w.hr);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let id: Uuid = sqlx::query_scalar("SELECT id FROM leave_requests WHERE employee_id = $1")
        .bind(one)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let why = leave::cancel::CancelLeaveInput {
        reason: "Synthetic reason".into(),
    };
    assert_eq!(told_to_leave(&w, one, true).await, Ok(None), "a draft");
    leave::cancel::preview(&module, &hr, id).await.unwrap();

    let mut working = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("SELECT id FROM eos_settlements WHERE id = $1 FOR UPDATE")
        .bind(s.id)
        .execute(&mut *working)
        .await
        .unwrap();
    let busy = Err("PAYROLL_BUSY".to_owned());
    assert_eq!(told_to_leave(&w, one, true).await, busy);
    working.rollback().await.unwrap();

    let sent = submit(&w, s.id).await.unwrap();
    for status in [
        SettlementStatus::PendingApproval,
        SettlementStatus::Confirmed,
    ] {
        if status == SettlementStatus::Confirmed {
            answer(&w, sent.approval_request_id.unwrap(), Decision::Approve).await;
        }
        assert_eq!(read(&w, s.id).await.status, status);
        for hold in [false, true] {
            assert_eq!(told_to_leave(&w, one, hold).await, Ok(Some(day(2, 20))));
            assert_eq!(told_to_leave(&w, two, hold).await, Ok(None));
        }
        refused(
            leave::cancel::cancel(&module, &hr, &meta(), id, &why).await,
            ErrorCode::Conflict,
            "settlement",
            "SETTLED",
        );
    }
    w.db.drop_database().await;
}

/// A leave request of his of the type `code`, waiting in an approval. Returns (leave, approval request).
async fn waiting_leave(
    w: &World,
    employee: Uuid,
    code: &str,
    from: NaiveDate,
    to: NaiveDate,
) -> (Uuid, Uuid) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let made = sqlx::query_as(
        "WITH t AS (INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en) \
                    VALUES ($1, 'synthetic_' || left(md5(random()::text), 12), 'نوع', 'type') RETURNING tenant_id, id), \
              a AS (INSERT INTO approval_requests (tenant_id, request_type_id, requester_membership_id, subject_ref, \
                    chain_id, chain_version, steps, current_step, assignee_role_code) \
                    SELECT tenant_id, id, $5, $2, gen_random_uuid(), 1, '[]', 1, 'owner' FROM t RETURNING id) \
         INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
           days, pay_breakdown, approval_request_id) \
         SELECT $1, $2, l.id, l.code, $3, $4, $4 - $3 + 1, '[]', a.id FROM a, \
           (SELECT id, code FROM leave_types WHERE tenant_id = $1 AND code = $6 ORDER BY effective_from DESC LIMIT 1) AS l \
         RETURNING id, approval_request_id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(from)
    .bind(to)
    .bind(w.hr.membership_id)
    .bind(code)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    made
}

/// A change of his approved leave, waiting in an approval: `CANCEL`, or an `EARLY_RETURN` after its first day. Returns (change,
/// approval request).
async fn waiting_change(w: &World, leave: Uuid, kind: &str) -> (Uuid, Uuid) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let made = sqlx::query_as(
        "WITH t AS (INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en) \
                    VALUES ($1, 'synthetic_' || left(md5(random()::text), 12), 'نوع', 'type') RETURNING tenant_id, id), \
              a AS (INSERT INTO approval_requests (tenant_id, request_type_id, requester_membership_id, subject_ref, \
                    chain_id, chain_version, steps, current_step, assignee_role_code) \
                    SELECT t.tenant_id, t.id, $3, r.employee_id, gen_random_uuid(), 1, '[]', 1, 'owner' \
                    FROM t, leave_requests r WHERE r.tenant_id = $1 AND r.id = $2 RETURNING id) \
         INSERT INTO leave_changes (tenant_id, leave_request_id, employee_id, kind, end_date_before, end_date_after, \
           return_date, days_change_x100, reason, approval_request_id, requested_by_membership_id) \
         SELECT r.tenant_id, r.id, r.employee_id, $4, r.end_date, \
           CASE $4 WHEN 'EARLY_RETURN' THEN r.start_date END, CASE $4 WHEN 'EARLY_RETURN' THEN r.start_date + 1 END, \
           CASE $4 WHEN 'EARLY_RETURN' THEN (r.start_date - r.end_date) * 100 ELSE -r.days_x100 END, \
           'Synthetic reason', a.id, $3 \
         FROM leave_requests r, a WHERE r.tenant_id = $1 AND r.id = $2 AND r.status = 'APPROVED' \
         RETURNING id, approval_request_id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(leave)
    .bind(w.hr.membership_id)
    .bind(kind)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    made
}

async fn write(w: &World, statement: &'static str, id: Uuid) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let done = sqlx::query(statement)
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap();
    assert_eq!(done.rows_affected(), 1);
    tx.commit().await.unwrap();
}

const APPROVED_IN_CHAIN: &str = "UPDATE approval_requests SET status = 'APPROVED', current_step = NULL, \
     assignee_role_code = NULL, decided_at = now() WHERE tenant_id = $1 AND id = $2";

const REFUSED_IN_CHAIN: &str = "UPDATE approval_requests SET status = 'REJECTED', current_step = NULL, \
     assignee_role_code = NULL, decided_at = now() WHERE tenant_id = $1 AND id = $2";
const APPROVED: &str = "UPDATE leave_requests SET status = 'APPROVED', decided_at = now() WHERE tenant_id = $1 AND id = $2";
const REFUSED: &str = "UPDATE leave_requests SET status = 'REJECTED', decided_at = now() WHERE tenant_id = $1 AND id = $2";

/// A leave that waits is named, and the settlement is sent only by who names it (q1190-5). One that holds days of the balance is
/// decided first, whoever names it (q1190-9).
#[tokio::test]
async fn a_waiting_leave_is_named_before_the_settlement_is_sent() {
    let w = world().await;
    let (one, hr) = (w.people[0], caller(&w.hr));
    let free = draft(&w, one, day(2, 20)).await;
    assert!(free.open_leaves.is_empty() && !says(&free, LEAVE_WAITING));
    let (leave, request) = waiting_leave(&w, one, "unpaid", day(2, 3), day(2, 4)).await;
    // After his last day: the paid balance has less all the same.
    let (holds, of_holds) = waiting_leave(&w, one, "annual", day(3, 1), day(3, 2)).await;
    let s = again(&w, free.id).await;
    let named: Vec<_> = s
        .open_leaves
        .iter()
        .map(|open| {
            (
                open.id,
                open.leave_request_id,
                open.days_x100,
                open.held_x100,
                open.moves_x100,
            )
        })
        .collect();
    assert_eq!(
        named,
        [(leave, leave, 200, 0, 0), (holds, holds, 200, 200, -200)]
    );
    assert_eq!(s.open_leaves[0].approval_request_id, Some(request));
    assert!(
        s.open_leaves
            .iter()
            .all(|open| !open.decided && open.change.is_none())
    );
    assert!(says(&s, LEAVE_WAITING) && says(&read(&w, s.id).await, LEAVE_WAITING));
    assert_eq!(free.leave_days_x100 - s.leave_days_x100, 200);

    let send = async |seen: Vec<Uuid>| {
        let input = SettlementSubmitInput {
            seen_open_leaves: seen,
        };
        settlements::submit_with(&w.eos, &hr, &meta(), s.id, &input).await
    };
    for seen in [Vec::new(), vec![leave, holds]] {
        refused(
            send(seen).await,
            ErrorCode::Conflict,
            "open_leaves",
            "OPEN_LEAVES_HOLD_BALANCE",
        );
    }
    write(&w, REFUSED_IN_CHAIN, of_holds).await;
    refused(
        send(vec![leave, holds]).await,
        ErrorCode::Conflict,
        "open_leaves",
        "LEAVE_NOT_APPLIED",
    );
    write(&w, REFUSED, holds).await;
    // The refusal gave the days back: the settlement is calculated again before it is sent.
    assert!(says(&read(&w, s.id).await, BALANCE_CHANGED));
    let s = again(&w, s.id).await;
    assert_eq!(s.leave_days_x100, free.leave_days_x100);
    for seen in [Vec::new(), vec![request]] {
        refused(
            send(seen).await,
            ErrorCode::Conflict,
            "open_leaves",
            "OPEN_LEAVES_UNSEEN",
        );
    }
    let sent = send(vec![leave]).await.unwrap();
    assert_eq!(sent.status, SettlementStatus::PendingApproval);
    assert_eq!(sent.open_leaves, s.open_leaves);
    let kept = number(
        &w,
        "SELECT count(*) FROM audit_events WHERE entity_id = $1 \
         AND action = 'eos.settlement.submit' AND jsonb_array_length(after_data -> 'open_leaves') = 1",
        s.id,
    )
    .await;
    assert_eq!(kept, 1);
    w.db.drop_database().await;
}

/// Approved and not applied yet: the settlement waits for it, whatever its sender saw (q1190-6).
#[tokio::test]
async fn an_approved_leave_is_applied_before_the_settlement_is_sent() {
    let w = world().await;
    let (one, hr) = (w.people[0], caller(&w.hr));
    let s = draft(&w, one, day(2, 20)).await;
    let (leave, request) = waiting_leave(&w, one, "annual", day(3, 1), day(3, 2)).await;
    write(&w, APPROVED_IN_CHAIN, request).await;
    assert!(read(&w, s.id).await.open_leaves[0].decided);
    let seen = SettlementSubmitInput {
        seen_open_leaves: vec![leave],
    };
    refused(
        settlements::submit_with(&w.eos, &hr, &meta(), s.id, &seen).await,
        ErrorCode::Conflict,
        "open_leaves",
        "LEAVE_NOT_APPLIED",
    );
    write(&w, APPROVED, leave).await;
    let sent = submit(&w, s.id).await.unwrap();
    assert!(sent.open_leaves.is_empty());
    w.db.drop_database().await;
}

const CHANGE_REFUSED: &str = "UPDATE leave_changes SET status = 'REJECTED', decided_at = now() WHERE tenant_id = $1 AND id = $2";
/// The cancellation is approved and its leave taken back.
const TAKEN_BACK: &str = "WITH c AS (UPDATE leave_changes SET status = 'APPROVED', decided_at = now() \
       WHERE tenant_id = $1 AND id = $2 RETURNING leave_request_id, requested_by_membership_id, reason) \
     UPDATE leave_requests r SET status = 'CANCELLED', cancelled_at = now(), \
       cancelled_by_membership_id = c.requested_by_membership_id, cancel_reason = c.reason \
     FROM c WHERE r.tenant_id = $1 AND r.id = c.leave_request_id";

/// A cancellation or an early return that waits holds nothing, but its approval gives days back. So it is decided first, whoever
/// names it: after the sending it could only be refused (q1190-9).
#[tokio::test]
async fn a_waiting_cancellation_is_decided_before_the_settlement_is_sent() {
    let w = world().await;
    let (one, hr) = (w.people[0], caller(&w.hr));
    let free = draft(&w, one, day(2, 20)).await;
    let (leave, request) = waiting_leave(&w, one, "annual", day(3, 1), day(3, 2)).await;
    // Asked for after the calculation: off the balance already, and off the settlement from its next one.
    let late = read(&w, free.id).await;
    let held = &late.open_leaves[0];
    assert_eq!((held.held_x100, held.moves_x100), (200, -200));
    assert!(says(&late, BALANCE_CHANGED));
    assert_eq!(late.leave_days_x100, free.leave_days_x100);
    write(&w, APPROVED_IN_CHAIN, request).await;
    write(&w, APPROVED, leave).await;

    for (kind, days) in [("EARLY_RETURN", 100), ("CANCEL", 200)] {
        let (change, of_change) = waiting_change(&w, leave, kind).await;
        let s = again(&w, free.id).await;
        assert_eq!(s.open_leaves.len(), 1);
        let named = &s.open_leaves[0];
        assert_eq!((named.id, named.leave_request_id), (change, leave));
        assert!(named.change.is_some() && !named.decided);
        assert_eq!(
            (named.days_x100, named.held_x100, named.moves_x100),
            (-days, 0, days)
        );
        assert_eq!(free.leave_days_x100 - s.leave_days_x100, 200);
        let seen = SettlementSubmitInput {
            seen_open_leaves: vec![change],
        };
        let (answered, applied) = if kind == "CANCEL" {
            (APPROVED_IN_CHAIN, TAKEN_BACK)
        } else {
            (REFUSED_IN_CHAIN, CHANGE_REFUSED)
        };
        refused(
            settlements::submit_with(&w.eos, &hr, &meta(), s.id, &seen).await,
            ErrorCode::Conflict,
            "open_leaves",
            "OPEN_LEAVES_HOLD_BALANCE",
        );
        write(&w, answered, of_change).await;
        refused(
            settlements::submit_with(&w.eos, &hr, &meta(), s.id, &seen).await,
            ErrorCode::Conflict,
            "open_leaves",
            "LEAVE_NOT_APPLIED",
        );
        write(&w, applied, change).await;
    }
    // The sending calculates again: the days that came back are paid.
    let sent = submit(&w, free.id).await.unwrap();
    assert!(sent.open_leaves.is_empty());
    assert_eq!(sent.leave_days_x100, free.leave_days_x100);
    w.db.drop_database().await;
}

/// HR gives him two days of annual leave by hand.
const TWO_DAYS_MORE: &str = "INSERT INTO leave_balances (tenant_id, employee_id, leave_type_code, adjustment_x100) \
     VALUES ($1, $2, 'annual', 200) ON CONFLICT (tenant_id, employee_id, leave_type_code) \
     DO UPDATE SET adjustment_x100 = leave_balances.adjustment_x100 + 200";

/// The balance was corrected between the sending and the approval: the settlement comes back, and the next one pays the days. With
/// nothing moved it is confirmed, also while a leave that holds no days still waits (q1190-7).
#[tokio::test]
async fn a_moved_leave_balance_brings_the_settlement_back() {
    let w = world().await;
    let hr = caller(&w.hr);
    let (one, two) = (w.people[0], w.people[1]);
    let s = draft(&w, one, day(2, 20)).await;
    let sent = submit(&w, s.id).await.unwrap();
    assert!(!says(&sent, BALANCE_CHANGED));
    write(&w, TWO_DAYS_MORE, one).await;
    assert!(says(&read(&w, s.id).await, BALANCE_CHANGED));
    answer(&w, sent.approval_request_id.unwrap(), Decision::Approve).await;
    let back = read(&w, s.id).await;
    assert_eq!(back.status, SettlementStatus::Draft);
    assert!(says(&back, BALANCE_CHANGED), "{:?}", back.warnings);
    let fresh = again(&w, s.id).await;
    assert!(!says(&fresh, BALANCE_CHANGED));
    assert_eq!(fresh.leave_days_x100 - s.leave_days_x100, 200);
    let sent = submit(&w, s.id).await.unwrap();
    answer(&w, sent.approval_request_id.unwrap(), Decision::Approve).await;
    assert_eq!(read(&w, s.id).await.status, SettlementStatus::Confirmed);

    let (leave, _) = waiting_leave(&w, two, "unpaid", day(2, 3), day(2, 4)).await;
    let s = draft(&w, two, day(2, 20)).await;
    let seen = SettlementSubmitInput {
        seen_open_leaves: vec![leave],
    };
    let sent = settlements::submit_with(&w.eos, &hr, &meta(), s.id, &seen)
        .await
        .unwrap();
    answer(&w, sent.approval_request_id.unwrap(), Decision::Approve).await;
    let after = read(&w, s.id).await;
    assert_eq!(after.status, SettlementStatus::Confirmed);
    assert!(!says(&after, BALANCE_CHANGED));
    w.db.drop_database().await;
}

/// Sent before the rule about leaves that can move the balance: one that still waits at the approval brings the settlement back,
/// although the balance is the same (q1190-9).
#[tokio::test]
async fn a_leave_that_can_move_the_balance_stops_the_approval() {
    let w = world().await;
    let (asks, cancels) = (w.people[0], w.people[1]);
    let (leave, request) = waiting_leave(&w, cancels, "annual", day(3, 1), day(3, 2)).await;
    write(&w, APPROVED_IN_CHAIN, request).await;
    write(&w, APPROVED, leave).await;
    for one in [asks, cancels] {
        let s = draft(&w, one, day(2, 20)).await;
        let sent = submit(&w, s.id).await.unwrap();
        if one == asks {
            waiting_leave(&w, one, "annual", day(3, 1), day(3, 2)).await;
            write(&w, TWO_DAYS_MORE, one).await;
        } else {
            waiting_change(&w, leave, "CANCEL").await;
        }
        assert!(!says(&read(&w, s.id).await, BALANCE_CHANGED));
        answer(&w, sent.approval_request_id.unwrap(), Decision::Approve).await;
        let back = read(&w, s.id).await;
        assert_eq!(back.status, SettlementStatus::Draft);
        assert!(says(&back, BALANCE_CHANGED), "{:?}", back.warnings);
    }
    w.db.drop_database().await;
}

/// A leave that is being sent holds the person before there is a settlement, so none is sent in the same instant (q1190-3).
#[tokio::test]
async fn a_leave_and_a_settlement_never_pass_each_other() {
    let w = world().await;
    let one = w.people[0];
    let mut of_leave = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    {
        use leave::cancel::Settlements;
        let none = eos::leavers::KnownLeavers
            .sent_to(&mut of_leave, one, true)
            .await
            .unwrap();
        assert_eq!(none, None);
    }
    let s = draft(&w, one, day(2, 20)).await;
    refused(
        submit(&w, s.id).await,
        ErrorCode::Conflict,
        "month",
        "PAYROLL_BUSY",
    );
    // Another person's leave is not held.
    assert_eq!(told_to_leave(&w, w.people[1], true).await, Ok(None));
    of_leave.rollback().await.unwrap();
    submit(&w, s.id).await.unwrap();
    w.db.drop_database().await;
}

// --- HR's decision ---------------------------------------------------------------------------------

/// Two unpaid months, one of them skipped: the skipped one waits for a word, each can be left out, and a run then pays it.
#[tokio::test]
async fn hr_decides_about_a_month() {
    let w = world().await;
    let (one, hr) = (w.people[0], caller(&w.hr));
    let february = open(&w, "2027-02").await;
    let skip = payroll::month_order::PayrollRunSkipInput {
        reason: "Synthetic reason of a skip".into(),
        wages_paid_outside: true,
    };
    payroll::month_order::skip(&w.payroll, &hr, &meta(), february, &skip)
        .await
        .unwrap();
    let s = draft(&w, one, day(3, 31)).await;
    let (feb, mar) = (month(&s, "2027-02"), month(&s, "2027-03"));
    assert_eq!((feb.state, feb.counts), (State::Skipped, false));
    assert_eq!((mar.state, mar.counts), (State::Unpaid, true));
    assert_eq!(paid(&s), (mar.amount, 0));
    let both = feb.amount + mar.amount;

    let say = |month: &'static str, input: SettlementSalaryMonthInput| {
        let (w, hr, id) = (&w, &hr, s.id);
        async move { decide(&w.eos, hr, &meta(), (id, month), &input).await }
    };
    let pay = saying(SettlementSalaryDecision::Pay, feb.amount);
    assert_eq!(paid(&say("2027-02", pay.clone()).await.unwrap()), (both, 0));
    let same = say("2027-02", pay).await.unwrap();
    assert_eq!(paid(&same), (both, 0), "the same again changes nothing");

    let wrong = saying(SettlementSalaryDecision::LeaveOut, mar.amount + 1);
    refused(
        say("2027-03", wrong).await,
        ErrorCode::Conflict,
        "seen_amount",
        "AMOUNTS_CHANGED",
    );
    let silent = SettlementSalaryMonthInput {
        reason: Some("short".into()),
        ..saying(SettlementSalaryDecision::LeaveOut, mar.amount)
    };
    refused(
        say("2027-03", silent).await,
        ErrorCode::ValidationFailed,
        "reason",
        "LENGTH",
    );
    let paid_one = saying(SettlementSalaryDecision::LeaveOut, 0);
    refused(
        say("2027-01", paid_one).await,
        ErrorCode::Conflict,
        "month",
        "NOT_IN_SETTLEMENT",
    );

    let out = saying(SettlementSalaryDecision::LeaveOut, mar.amount);
    let left_out = say("2027-03", out).await.unwrap();
    assert_eq!(paid(&left_out), (feb.amount, 0));
    assert_eq!(month(&left_out, "2027-03").reason.as_deref(), Some(REASON));
    submit(&w, s.id).await.unwrap();
    assert_eq!(held_days(&w, s.id).await, 28, "only February");
    refused(
        say("2027-03", saying(SettlementSalaryDecision::Pay, mar.amount)).await,
        ErrorCode::Conflict,
        "status",
        "NOT_DRAFT",
    );
    let march = open(&w, "2027-03").await;
    calculate(&w, march).await;
    assert!(
        payslip(&w, march, one).await.is_some(),
        "the run pays March"
    );
    // Two people wrote about it; the reason is in neither.
    const SAID: &str = "SELECT count(*) FROM audit_events WHERE entity_id = $1 AND action = 'eos.settlement.salary_month_decide' \
         AND position('synthetic' IN coalesce(after_data::text, '')) = 0";
    assert_eq!(number(&w, SAID, s.id).await, 2);
    w.db.drop_database().await;
}

/// A month that cannot be paid as it stands stops the sending until it is repaired or left out.
#[tokio::test]
async fn a_month_with_a_problem_is_not_sent() {
    let w = world().await;
    let one = w.people[0];
    let february = open(&w, "2027-02").await;
    // A fine above half of the part of the month he worked.
    entry(
        &w,
        (february, one),
        (EntryKind::Deduction, "TRAFFIC_FINE"),
        290_000,
    )
    .await;
    let s = draft(&w, one, day(2, 10)).await;
    let feb = month(&s, "2027-02");
    assert_eq!((feb.problem, feb.counts), (Some(Problem::OverLimit), false));
    assert!(says(&s, NOT_CALCULATED));
    assert_eq!(paid(&s), (0, 0));
    refused(
        submit(&w, s.id).await,
        ErrorCode::Conflict,
        "salary_months",
        NOT_CALCULATED,
    );
    let out = saying(SettlementSalaryDecision::LeaveOut, feb.amount);
    let hr = caller(&w.hr);
    let free = decide(&w.eos, &hr, &meta(), (s.id, "2027-02"), &out)
        .await
        .unwrap();
    assert!(!says(&free, NOT_CALCULATED));
    submit(&w, s.id).await.unwrap();
    w.db.drop_database().await;
}

/// An approved trip of somebody in February 2027, worth 300.00.
const TRIP: &str = "WITH c AS (INSERT INTO payroll_trip_cities (tenant_id, name, name_key) VALUES ($1, 'Synthetic', 'synthetic') RETURNING id) \
     INSERT INTO payroll_trips (tenant_id, employee_id, city_id, first_day, last_day, purpose, accommodation, transport, food, \
       requested_by_membership_id, status, decided_at, terms, amount) \
     SELECT $1, $2, c.id, DATE '2027-02-02', DATE '2027-02-03', 'synthetic', true, true, true, m.id, 'APPROVED', now(), '{}'::jsonb, 30000 \
     FROM c, (SELECT id FROM user_memberships WHERE tenant_id = $1 LIMIT 1) m";
/// An approved ticket request of 2027, worth 300.00.
const TICKET: &str = "INSERT INTO payroll_ticket_requests (tenant_id, employee_id, year, family_members, requested_by_membership_id, \
       created_at, status, decided_at, terms, amount) \
     SELECT $1, $2, 2027, 0, id, '2027-02-01T09:00:00Z', 'APPROVED', now(), '{}'::jsonb, 30000 FROM user_memberships WHERE tenant_id = $1 LIMIT 1";
/// How many of his trips, and of his ticket requests, a run carries.
const TRIPS_ON_A_RUN: &str =
    "SELECT count(*) FROM payroll_trips WHERE employee_id = $1 AND pay_run_id IS NOT NULL";
const TICKETS_ON_A_RUN: &str = "SELECT count(*) FROM payroll_ticket_requests WHERE employee_id = $1 AND pay_run_id IS NOT NULL";

async fn approved(w: &World, employee: Uuid, request: &'static str) {
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    sqlx::query(request)
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(employee)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// The unpaid trips that `s` names: how many, and their sum.
fn trips_named(s: &Settlement) -> Option<(i64, i64)> {
    let trips = s.unpaid_trips.as_ref()?;
    Some((trips.count, trips.amount.halalas()))
}

/// An approved trip is not in the month: the month is paid all the same, the settlement names the trip and HR takes it, also out of the open
/// run that carries it already. It is paid once (q1138-9).
#[tokio::test]
async fn a_trip_beside_the_salary_is_named_and_taken_once() {
    let w = world().await;
    let one = w.people[0];
    let february = open(&w, "2027-02").await;
    let s = draft(&w, one, day(2, 10)).await;
    let salary = month(&s, "2027-02").amount;
    assert!(salary > 0);
    approved(&w, one, TRIP).await;
    for calculated in [false, true] {
        if calculated {
            calculate(&w, february).await;
            assert_eq!(number(&w, TRIPS_ON_A_RUN, one).await, 1);
        }
        again(&w, s.id).await;
        let s = read(&w, s.id).await;
        let feb = month(&s, "2027-02");
        assert_eq!((feb.problem, feb.counts, feb.amount), (None, true, salary));
        assert_eq!(trips_named(&s), Some((1, 30_000)), "{calculated}");
        assert!(says(&s, TRIPS_UNPAID) && !says(&s, TRIP_BY_HAND));
    }
    let named = read(&w, s.id).await;
    let input = SettlementRequestsInput {
        requests: vec![SettlementRequestInput {
            kind: SettlementRequestKind::BusinessTrip,
            request_id: named.unpaid_trips.unwrap().trips[0].trip_id,
        }],
    };
    let hr = caller(&w.hr);
    let taken = settlement_requests::add(&w.eos, &hr, &meta(), s.id, &input)
        .await
        .unwrap();
    let addition = taken.entries[0].clone();
    let with_it = SettlementEntryUpdate {
        amount: addition.amount,
        note: None,
        payment_way: Some(EntryPaymentWay::InRun),
        expected_version: addition.version,
    };
    let place = (s.id, addition.id);
    let taken = settlement_amounts::change_entry(&w.eos, &hr, &meta(), place, &with_it)
        .await
        .unwrap();
    assert_eq!(paid(&taken), (salary, 0));
    assert_eq!(
        taken.net_amount.halalas(),
        named.net_amount.halalas() + 30_000,
        "the salary and the trip, each once"
    );
    let sent = submit(&w, s.id).await.unwrap();
    assert_eq!(trips_named(&sent), None);
    assert_eq!(number(&w, TRIPS_ON_A_RUN, one).await, 0, "free at once");
    answer(&w, sent.approval_request_id.unwrap(), Decision::Approve).await;
    let done = read(&w, s.id).await;
    assert_eq!(done.status, SettlementStatus::Confirmed);
    assert_eq!(done.net_amount, taken.net_amount);
    calculate(&w, february).await;
    assert_eq!(payslip(&w, february, one).await, None);
    w.db.drop_database().await;
}

/// Tickets that nobody took stay named, also once the settlement is sent and confirmed, and no run has them. A month that is left out gives
/// its trip back to the run.
#[tokio::test]
async fn what_nobody_took_stays_named() {
    let w = world().await;
    let [one, two] = [w.people[1], w.people[2]];
    approved(&w, one, TICKET).await;
    approved(&w, two, TRIP).await;
    let february = open(&w, "2027-02").await;
    calculate(&w, february).await;
    assert_eq!(number(&w, TICKETS_ON_A_RUN, one).await, 1);

    let tickets = |s: &Settlement| s.unpaid_tickets.as_ref().map(|found| found.count);
    let s = draft(&w, one, day(2, 10)).await;
    assert_eq!(tickets(&read(&w, s.id).await), Some(1));
    let sent = submit(&w, s.id).await.unwrap();
    assert_eq!(tickets(&sent), Some(1));
    assert_eq!(number(&w, TICKETS_ON_A_RUN, one).await, 0);
    answer(&w, sent.approval_request_id.unwrap(), Decision::Approve).await;
    let done = read(&w, s.id).await;
    assert_eq!(
        (done.status, tickets(&done)),
        (SettlementStatus::Confirmed, Some(1))
    );
    assert!(says(&done, TICKETS_UNPAID));

    let s = draft(&w, two, day(2, 10)).await;
    assert_eq!(trips_named(&read(&w, s.id).await), Some((1, 30_000)));
    let out = saying(
        SettlementSalaryDecision::LeaveOut,
        month(&s, "2027-02").amount,
    );
    decide(&w.eos, &caller(&w.hr), &meta(), (s.id, "2027-02"), &out)
        .await
        .unwrap();
    assert_eq!(trips_named(&read(&w, s.id).await), None);
    submit(&w, s.id).await.unwrap();
    assert_eq!(number(&w, TRIPS_ON_A_RUN, two).await, 1, "the run pays it");
    w.db.drop_database().await;
}

/// A run that was locked and is open again may have paid the trip it carries, so nobody takes it from there. The settlement does not pay that
/// month either: left out, the run pays both. With and without a bank file (q1181-1).
#[tokio::test]
async fn a_reopened_run_keeps_its_trip_and_the_month() {
    let w = world().await;
    let one = w.people[0];
    approved(&w, one, TRIP).await;
    let february = open(&w, "2027-02").await;
    let mut settlement = None;
    for (times, exported) in [(0, false), (1, true)] {
        locked(&w, february).await;
        if exported {
            const EXPORTED: &str =
                "UPDATE payroll_runs SET wps_exported_at = now() WHERE tenant_id = $1 AND id = $2";
            sql(&w, EXPORTED, february).await.unwrap();
        }
        let input = PayrollRunReopenInput {
            reason: "synthetic: opened again".into(),
            expected_reopen_count: times,
            acknowledge_bank_file: exported,
        };
        payroll::reopen::reopen(&w.payroll, &caller(&w.owner), &meta(), february, &input)
            .await
            .unwrap();
        let s = match settlement {
            Some(id) => again(&w, id).await,
            None => draft(&w, one, day(2, 10)).await,
        };
        settlement = Some(s.id);
        let feb = month(&s, "2027-02");
        assert_eq!(
            (feb.problem, feb.counts),
            (Some(Problem::OtherAmounts), false),
            "exported: {exported}"
        );
        assert_eq!(paid(&s), (0, 0));
        refused(
            submit(&w, s.id).await,
            ErrorCode::Conflict,
            "salary_months",
            NOT_CALCULATED,
        );
        assert_eq!(number(&w, TRIPS_ON_A_RUN, one).await, 1);
    }
    let id = settlement.unwrap();
    let seen = month(&read(&w, id).await, "2027-02").amount;
    let out = saying(SettlementSalaryDecision::LeaveOut, seen);
    decide(&w.eos, &caller(&w.hr), &meta(), (id, "2027-02"), &out)
        .await
        .unwrap();
    submit(&w, id).await.unwrap();
    calculate(&w, february).await;
    assert!(payslip(&w, february, one).await.is_some());
    assert_eq!(number(&w, TRIPS_ON_A_RUN, one).await, 1, "the run pays it");
    w.db.drop_database().await;
}

/// The item of trips typed by hand into the open run is an entry like any other: paid with the month. The settlement warns, for it may be the
/// approved trip that it names.
#[tokio::test]
async fn a_trip_item_typed_into_the_run_is_warned_of() {
    let w = world().await;
    let one = w.people[0];
    let february = open(&w, "2027-02").await;
    entry(
        &w,
        (february, one),
        (EntryKind::Addition, payroll::trip_pay::BUSINESS_TRIP),
        20_000,
    )
    .await;
    let s = draft(&w, one, day(2, 10)).await;
    let feb = month(&s, "2027-02");
    assert_eq!((feb.problem, feb.counts), (None, true));
    assert!(!says(&read(&w, s.id).await, TRIP_BY_HAND));
    approved(&w, one, TRIP).await;
    let now = read(&w, s.id).await;
    assert_eq!(trips_named(&now), Some((1, 30_000)));
    assert!(says(&now, TRIP_BY_HAND) && says(&now, TRIPS_UNPAID));
    w.db.drop_database().await;
}

// --- who --------------------------------------------------------------------------------------------

#[tokio::test]
async fn who_may_decide() {
    let w = world().await;
    let one = w.people[0];
    let s = draft(&w, one, day(2, 20)).await;
    let seen = month(&s, "2027-02").amount;
    let out = saying(SettlementSalaryDecision::LeaveOut, seen);
    let place = (s.id, "2027-02");
    for role in [
        DefaultRole::HrOfficer,
        DefaultRole::Manager,
        DefaultRole::Employee,
    ] {
        let by = member_with_role(w.db.migrator(), w.db.app_user(), w.tenant, role).await;
        let answer = decide(&w.eos, &caller(&by), &meta(), place, &out).await;
        assert_eq!(answer.unwrap_err().code, ErrorCode::Forbidden, "{role:?}");
    }
    let away = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let other = member_with_role(w.db.migrator(), w.db.app_user(), away, DefaultRole::Owner).await;
    let answer = decide(&w.eos, &caller(&other), &meta(), place, &out).await;
    assert_eq!(answer.unwrap_err().code, ErrorCode::NotFound);
    for by in [&w.owner, &w.hr] {
        for input in [&out, &saying(SettlementSalaryDecision::Pay, seen)] {
            decide(&w.eos, &caller(by), &meta(), place, input)
                .await
                .unwrap();
        }
    }
    // His own one.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    people::directory::seed_user_link(&mut tx, one, w.hr.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    refused(
        decide(&w.eos, &caller(&w.hr), &meta(), place, &out).await,
        ErrorCode::ValidationFailed,
        "settlement_id",
        "OWN_SETTLEMENT",
    );
    w.db.drop_database().await;
}

// --- the database ---------------------------------------------------------------------------------

/// A day is in one settlement only, of that person, and a settlement with a salary is not sent without its days.
#[tokio::test]
async fn the_database_holds_the_days_together() {
    let w = world().await;
    let s = draft(&w, w.people[0], day(2, 20)).await;
    let sent = sql(
        &w,
        "UPDATE eos_settlements SET status = 'PENDING_APPROVAL', submitted_at = now() WHERE tenant_id = $1 AND id = $2",
        s.id,
    )
    .await;
    let refusal = sent.unwrap_err().to_string();
    assert!(refusal.contains("with the days it pays"), "{refusal}");
    let of_another = sql(
        &w,
        "INSERT INTO payroll_settled_days (tenant_id, settlement_id, employee_id, work_date) \
         SELECT $1, $2, id, DATE '2027-02-01' FROM employees WHERE tenant_id = $1 AND employee_code = 'E2'",
        s.id,
    )
    .await;
    let refusal = of_another.unwrap_err().to_string();
    assert!(
        refusal.contains("payroll_settled_days_settlement_fk"),
        "{refusal}"
    );
    submit(&w, s.id).await.unwrap();
    let again = sql(
        &w,
        "INSERT INTO payroll_settled_days (tenant_id, settlement_id, employee_id, work_date) \
         SELECT $1, $2, employee_id, DATE '2027-02-01' FROM eos_settlements WHERE tenant_id = $1 AND id = $2",
        s.id,
    )
    .await;
    assert!(again.is_err(), "the day stands already");
    assert_eq!(
        read(&w, s.id).await.status,
        SettlementStatus::PendingApproval
    );
    w.db.drop_database().await;
}
