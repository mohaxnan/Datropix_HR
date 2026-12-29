//! T-0244 S5 safeguards against a real PostgreSQL (migration 0105): before a month is skipped, the server says how
//! many people have a wage due and which items the month would give back; a month with wages due is skipped only
//! with `wages_paid_outside`; the skip stores the items (penalties, unpaid suspension days, custody charges, loan
//! installments that moved), and HR closes a penalty, a suspension or a custody charge once, SETTLED_OUTSIDE or
//! CANCELLED, so the next run never takes it again; a calculated next run that held it gives it up and asks for a new
//! calculation. The next run says that the skipped month's wage is not in it. Only `payroll.run.manage`; another
//! company finds nothing. Synthetic data only.
//!
//! Basic 4 500 SAR (daily wage 150 SAR). Custody stands on 2026-12-11 (15 days to object, so January is the first
//! month that deducts a charge), payroll on 2027-02-05.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use custody::Custody;
use custody::assets::{AssetCategory, AssetInput};
use custody::assignments::{AssignmentInput, Condition, ReturnInput};
use custody::damage::{
    CustodyDamageDecisionInput, CustodyDamageInput, CustodyDamageOutcome, CustodyDamageStatus,
    CustodyRecovery,
};
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, Money, TenantContext};
use payroll::Payroll;
use payroll::month_order::PayrollRunSkipInput;
use payroll::runs::{PayrollRun, PayrollRunInput, RunStatus};
use payroll::skip_items::{
    PayrollRunSkipResult, PayrollSkipItem, PayrollSkipItemCloseInput, PayrollSkipItemKind,
    PayrollSkipItemOutcome, PayrollSkipItems,
};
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

const REASON: &str = "January was paid by the HR system we still run beside this one.";

struct World {
    db: TestDb,
    tenant: TenantContext,
    custody: Custody,
    payroll: Payroll,
    owner: Principal,
    hr: Principal,
    officer: Principal,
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

fn sar(amount: i64) -> Money {
    Money::from_halalas(amount * 100)
}

fn day(d: u32) -> CivilDate {
    CivilDate::from_ymd(2026, 12, d).unwrap()
}

async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let officer =
        member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrOfficer).await;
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
    let at = |year, month, day| {
        Arc::new(FakeClock::new(
            Utc.with_ymd_and_hms(year, month, day, 9, 0, 0).unwrap(),
        ))
    };
    World {
        custody: Custody::new(db.app_user().clone(), at(2026, 12, 11)),
        payroll: Payroll::new(
            db.app_user().clone(),
            at(2027, 2, 5),
            Arc::new(leave::calendar::LeaveCalendar),
            None,
        ),
        db,
        tenant,
        owner,
        hr,
        officer,
        staff,
        entity,
        employee,
    }
}

/// `statements` as the api's own role, with `$1` = the tenant and `$2` = the employee.
async fn write(w: &World, statements: &[&'static str]) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for sql in statements {
        sqlx::query(*sql)
            .bind(w.tenant.tenant_id.as_uuid())
            .bind(w.employee)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
}

/// An approved money penalty of 100 SAR and an unpaid suspension of 2 days (300 SAR), both from January 2027; a paid-out
/// loan of 300 SAR a month from January to March.
async fn penalties_and_loan(w: &World) {
    write(
        w,
        &[
            "INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, discovered_on, \
             prior_count, occurrence, penalty_kind, deduction_bp, daily_wage, deduction_amount, investigation_notes) \
             VALUES ($1, $2, 'LATE_15', DATE '2026-12-10', DATE '2026-12-10', 0, 1, 'DEDUCTION', 6667, 15000, 10000, \
             'Synthetic investigation')",
            "INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, discovered_on, \
             prior_count, occurrence, penalty_kind, suspension_days, daily_wage, deduction_amount, investigation_notes) \
             VALUES ($1, $2, 'ABSENT_DAY', DATE '2026-12-12', DATE '2026-12-12', 0, 1, 'SUSPENSION', 2, 15000, 30000, \
             'Synthetic investigation')",
            "UPDATE discipline_violations SET status = 'APPROVED', decided_at = now(), \
             deduct_month = DATE '2027-01-01' WHERE tenant_id = $1 AND employee_id = $2",
            "INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
             VALUES ($1, $2, 'LOAN', 90000, 3, DATE '2027-01-01')",
            "INSERT INTO loan_installments (tenant_id, loan_id, seq, due_month, amount) \
             SELECT tenant_id, id, s.seq, (DATE '2027-01-01' + make_interval(months => s.seq - 1))::date, 30000 \
             FROM loans, generate_series(1, 3) AS s(seq) WHERE tenant_id = $1 AND employee_id = $2",
            "UPDATE loans SET status = 'ACTIVE', decided_at = now() WHERE tenant_id = $1 AND employee_id = $2",
            "UPDATE loans SET disbursed_on = DATE '2026-12-01', disbursement_method = 'CASH', \
             disbursement_recorded_at = now() WHERE tenant_id = $1 AND employee_id = $2",
        ],
    )
    .await;
}

/// A custody item returned damaged and charged at `amount` SAR, from payroll; the employee opened the case.
async fn charged(w: &World, code: &str, amount: i64) -> Uuid {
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
            condition: Condition::Damaged,
            note: None,
            accessories_missing: None,
        },
    )
    .await
    .unwrap();
    let case = custody::damage::open(
        &w.custody,
        &hr,
        &meta(),
        &CustodyDamageInput {
            assignment_id: given.id,
            description: "Synthetic broken screen".into(),
            estimated_cost: sar(1_200),
        },
    )
    .await
    .unwrap();
    custody::damage::decide(
        &w.custody,
        &hr,
        &meta(),
        case.id,
        &CustodyDamageDecisionInput {
            outcome: CustodyDamageOutcome::Charge,
            charge_amount: Some(sar(amount)),
            recovery: Some(CustodyRecovery::Payroll),
            reason: "Synthetic reason".into(),
        },
    )
    .await
    .unwrap();
    custody::damage::seen(&w.custody, &caller(&w.staff), &meta(), case.id)
        .await
        .unwrap();
    case.id
}

async fn create(w: &World, text: &str) -> PayrollRun {
    create_for(w, w.entity, text).await
}

async fn create_for(w: &World, entity: Uuid, text: &str) -> PayrollRun {
    let input = PayrollRunInput {
        legal_entity_id: entity,
        month: text.into(),
    };
    payroll::runs::create(&w.payroll, &caller(&w.hr), &meta(), &input)
        .await
        .unwrap()
}

async fn skip(
    w: &World,
    who: &Principal,
    run: Uuid,
    wages_paid_outside: bool,
) -> Result<PayrollRunSkipResult, AppError> {
    let input = PayrollRunSkipInput {
        reason: REASON.to_owned(),
        wages_paid_outside,
    };
    payroll::month_order::skip(&w.payroll, &caller(who), &meta(), run, &input).await
}

async fn preview(w: &World, who: &Principal, run: Uuid) -> Result<PayrollSkipItems, AppError> {
    payroll::skip_items::preview(&w.payroll, &caller(who), run).await
}

async fn close(
    w: &World,
    who: &Principal,
    run: Uuid,
    item: Uuid,
    outcome: PayrollSkipItemOutcome,
    reason: &str,
) -> Result<PayrollSkipItem, AppError> {
    let input = PayrollSkipItemCloseInput {
        outcome,
        reason: reason.to_owned(),
    };
    payroll::skip_items::close(&w.payroll, &caller(who), &meta(), run, item, &input).await
}

fn assert_conflict(error: &AppError, field: &str, code: &str) {
    assert_eq!(error.code, ErrorCode::Conflict, "{error:?}");
    assert_eq!(
        (
            error.details[0].field.as_str(),
            error.details[0].code.as_str()
        ),
        (field, code)
    );
}

/// (kind, amount in halalas) of each item, in the order shown.
fn kinds(list: &PayrollSkipItems) -> Vec<(PayrollSkipItemKind, i64)> {
    list.items
        .iter()
        .map(|item| (item.kind, item.amount.halalas()))
        .collect()
}

fn item(list: &PayrollSkipItems, kind: PayrollSkipItemKind, amount: i64) -> &PayrollSkipItem {
    list.items
        .iter()
        .find(|item| item.kind == kind && item.amount.halalas() == amount)
        .unwrap()
}

async fn count(w: &World, sql: &'static str, id: Uuid) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let value: i64 = sqlx::query_scalar(sql)
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    value
}

async fn run_of(w: &World, sql: &'static str, id: Uuid) -> Option<Uuid> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let value: Option<Uuid> = sqlx::query_scalar(sql)
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    value
}

async fn audit_of_skip(w: &World, run: Uuid) -> serde_json::Value {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let value: serde_json::Value = sqlx::query_scalar(
        "SELECT after_data FROM audit_events WHERE entity_id = $1 AND action = 'payroll.run.skip'",
    )
    .bind(run)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    value
}

/// The amount of `code` on the employee's payslip of `run`.
async fn line(w: &World, run: Uuid, code: &str) -> Option<i64> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let lines: serde_json::Value = sqlx::query_scalar(
        "SELECT lines FROM payroll_payslips WHERE tenant_id = $1 AND run_id = $2 AND employee_id = $3",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(run)
    .bind(w.employee)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    lines
        .as_array()
        .unwrap()
        .iter()
        .filter(|l| l["code"] == code)
        .map(|l| l["amount"].as_i64().unwrap())
        .reduce(|a, b| a + b)
}

const EXPECTED: [(PayrollSkipItemKind, i64); 5] = [
    (PayrollSkipItemKind::Penalty, 10_000),
    (PayrollSkipItemKind::Suspension, 30_000),
    (PayrollSkipItemKind::CustodyCharge, 20_000),
    (PayrollSkipItemKind::CustodyCharge, 50_000),
    (PayrollSkipItemKind::LoanInstallment, 30_000),
];

fn sorted(mut list: Vec<(PayrollSkipItemKind, i64)>) -> Vec<(PayrollSkipItemKind, i64)> {
    list.sort();
    list
}

#[tokio::test]
async fn a_month_with_wages_due_is_skipped_only_when_paid_outside_and_its_items_are_closed_once() {
    let w = world().await;
    penalties_and_loan(&w).await;
    let recovered = charged(&w, "LT-1", 500).await;
    let waived = charged(&w, "LT-2", 200).await;
    let january = create(&w, "2027-01").await.id;

    // Before the skip: a calculation that rolls back. One wage due, five items, nothing stored or held.
    let before = preview(&w, &w.hr, january).await.unwrap();
    assert_eq!(before.wages_due_count, Some(1));
    assert_eq!(sorted(kinds(&before)), EXPECTED.to_vec());
    assert!(before.items.iter().all(|i| i.id.is_none() && !i.closable));
    assert_eq!(before.next_run_note, "SKIPPED_WAGE_NOT_ADDED");
    let charges = before
        .totals
        .iter()
        .find(|t| t.kind == PayrollSkipItemKind::CustodyCharge)
        .unwrap();
    assert_eq!((charges.count, charges.amount), (2, sar(700)));
    assert_eq!(before.status, RunStatus::Draft);
    let draft = payroll::runs::get(&w.payroll, &caller(&w.hr), january)
        .await
        .unwrap();
    assert_eq!((draft.status, draft.employee_count), (RunStatus::Draft, 0));
    assert_eq!(
        count(
            &w,
            "SELECT count(*) FROM discipline_violations WHERE payroll_run_id = $1",
            january
        )
        .await,
        0
    );

    // Only payroll.run.manage: hr_officer and the employee are refused, the owner may.
    for who in [&w.officer, &w.staff] {
        let error = preview(&w, who, january).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden);
        let error = skip(&w, who, january, true).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden);
    }
    preview(&w, &w.owner, january).await.unwrap();

    // A wage is due: without the confirmation the month stays as it is.
    let error = skip(&w, &w.hr, january, false).await.unwrap_err();
    assert_conflict(&error, "wages_paid_outside", "WAGES_DUE_CONFIRM");
    assert_eq!(
        (
            error.details[1].field.as_str(),
            error.details[1].code.as_str()
        ),
        ("wages_due_count:1", "WAGES_DUE")
    );
    let still = payroll::runs::get(&w.payroll, &caller(&w.hr), january)
        .await
        .unwrap();
    assert_eq!(still.status, RunStatus::Draft);

    let skipped = skip(&w, &w.hr, january, true).await.unwrap();
    assert_eq!(skipped.run.status, RunStatus::Skipped);
    let released = skipped.released;
    assert_eq!(released.wages_due_count, Some(1));
    assert_eq!(sorted(kinds(&released)), EXPECTED.to_vec());
    for shown in &released.items {
        assert!(shown.id.is_some());
        assert!(shown.closable);
        assert_eq!(shown.employee.employee_code, "EMP01");
    }
    // The audit row keeps the confirmation and the counts, no amount.
    let audit = audit_of_skip(&w, january).await;
    assert_eq!(audit["wages_paid_outside"], true);
    assert_eq!(audit["wages_due_count"], 1);
    assert_eq!(audit["items_given_back"]["CUSTODY_CHARGE"], 2);
    assert!(!audit.to_string().contains("10000"));

    // After the skip the list is the stored one.
    let stored = preview(&w, &w.hr, january).await.unwrap();
    assert_eq!(stored.wages_due_count, None);
    assert_eq!(stored.status, RunStatus::Skipped);
    assert_eq!(sorted(kinds(&stored)), EXPECTED.to_vec());

    // A moved loan installment is only settled outside, never cancelled here. A reason has 10-300 characters.
    let loan = item(&stored, PayrollSkipItemKind::LoanInstallment, 30_000)
        .id
        .unwrap();
    let error = close(
        &w,
        &w.hr,
        january,
        loan,
        PayrollSkipItemOutcome::Cancelled,
        REASON,
    )
    .await
    .unwrap_err();
    assert_conflict(&error, "outcome", "SETTLE_ONLY");
    let penalty = item(&stored, PayrollSkipItemKind::Penalty, 10_000);
    let error = close(
        &w,
        &w.hr,
        january,
        penalty.id.unwrap(),
        PayrollSkipItemOutcome::SettledOutside,
        "short",
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    let error = close(
        &w,
        &w.officer,
        january,
        penalty.id.unwrap(),
        PayrollSkipItemOutcome::SettledOutside,
        REASON,
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);

    // The penalty was taken outside: it counts as deducted, with the skipped run.
    let closed = close(
        &w,
        &w.hr,
        january,
        penalty.id.unwrap(),
        PayrollSkipItemOutcome::SettledOutside,
        REASON,
    )
    .await
    .unwrap();
    assert_eq!(closed.outcome, Some(PayrollSkipItemOutcome::SettledOutside));
    assert!(!closed.closable && closed.decided_at.is_some());
    assert_eq!(
        count(
            &w,
            "SELECT deducted_total FROM discipline_violations WHERE id = $1",
            penalty.item_id
        )
        .await,
        10_000
    );
    assert_eq!(
        run_of(
            &w,
            "SELECT payroll_run_id FROM discipline_violations WHERE id = $1",
            penalty.item_id
        )
        .await,
        Some(january)
    );
    let error = close(
        &w,
        &w.hr,
        january,
        penalty.id.unwrap(),
        PayrollSkipItemOutcome::Cancelled,
        REASON,
    )
    .await
    .unwrap_err();
    assert_conflict(&error, "outcome", "CLOSED_ALREADY");

    // The suspension is given up: waived, and the database freezes it.
    let suspension = item(&stored, PayrollSkipItemKind::Suspension, 30_000);
    close(
        &w,
        &w.owner,
        january,
        suspension.id.unwrap(),
        PayrollSkipItemOutcome::Cancelled,
        REASON,
    )
    .await
    .unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let refused = sqlx::query(
        "UPDATE discipline_violations SET waive_reason = 'Another reason, later.' WHERE id = $1",
    )
    .bind(suspension.item_id)
    .execute(&mut *tx)
    .await
    .unwrap_err();
    assert_eq!(
        refused
            .as_database_error()
            .and_then(|e| e.code())
            .as_deref(),
        Some("23514")
    );
    tx.rollback().await.unwrap();

    // The 500 SAR charge was taken outside: RECOVERED.
    let first = item(&stored, PayrollSkipItemKind::CustodyCharge, 50_000);
    close(
        &w,
        &w.hr,
        january,
        first.id.unwrap(),
        PayrollSkipItemOutcome::SettledOutside,
        REASON,
    )
    .await
    .unwrap();
    let case = custody::damage::get(&w.custody, &caller(&w.hr), recovered)
        .await
        .unwrap();
    assert_eq!(case.status, CustodyDamageStatus::Recovered);

    // February: it says that January was skipped, and takes only the 200 SAR charge and its own installment.
    let february = create(&w, "2027-02").await.id;
    payroll::runs::calculate_run(&w.payroll, &caller(&w.hr), &meta(), february)
        .await
        .unwrap();
    let run = payroll::runs::get(&w.payroll, &caller(&w.hr), february)
        .await
        .unwrap();
    assert_eq!(run.previous_month_skipped.as_deref(), Some("2027-01"));
    assert!(!run.needs_recalculation);
    assert_eq!(line(&w, february, "DISCIPLINARY_DEDUCTION").await, None);
    assert_eq!(line(&w, february, "SUSPENSION_UNPAID").await, None);
    assert_eq!(line(&w, february, "CUSTODY_DAMAGE").await, Some(20_000));
    assert_eq!(line(&w, february, "LOAN_INSTALLMENT").await, Some(30_000));
    let held = run_of(
        &w,
        "SELECT payroll_run_id FROM loan_installments WHERE due_month = DATE '2027-02-01' AND seq = 2 \
         AND loan_id = (SELECT loan_id FROM loan_installments WHERE id = $1)",
        loan_item(&stored),
    )
    .await;
    assert_eq!(held, Some(february));

    // The 200 SAR charge is given up while February holds it: February lets it go and asks for a new calculation.
    let second = item(&stored, PayrollSkipItemKind::CustodyCharge, 20_000);
    close(
        &w,
        &w.hr,
        january,
        second.id.unwrap(),
        PayrollSkipItemOutcome::Cancelled,
        REASON,
    )
    .await
    .unwrap();
    let case = custody::damage::get(&w.custody, &caller(&w.hr), waived)
        .await
        .unwrap();
    assert_eq!(case.status, CustodyDamageStatus::Waived);
    let run = payroll::runs::get(&w.payroll, &caller(&w.hr), february)
        .await
        .unwrap();
    assert!(run.needs_recalculation);
    payroll::runs::calculate_run(&w.payroll, &caller(&w.hr), &meta(), february)
        .await
        .unwrap();
    assert_eq!(line(&w, february, "CUSTODY_DAMAGE").await, None);
    assert_eq!(
        count(
            &w,
            "SELECT count(*) FROM audit_events WHERE action = 'payroll.skip_item.close' \
             AND (before_data->>'run_id')::uuid = $1",
            january
        )
        .await,
        4
    );
    let after = preview(&w, &w.hr, january).await.unwrap();
    assert_eq!(
        after
            .items
            .iter()
            .filter(|i| i.outcome.is_some() && !i.closable)
            .count(),
        4
    );
    w.db.drop_database().await;
}

fn loan_item(list: &PayrollSkipItems) -> Uuid {
    item(list, PayrollSkipItemKind::LoanInstallment, 30_000).item_id
}

#[tokio::test]
async fn a_month_nobody_is_paid_in_needs_no_confirmation_and_another_company_finds_nothing() {
    let w = world().await;
    // A second legal entity nobody works for: nobody has a wage due.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let empty: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة فارغة', 'Synthetic Empty') \
         RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let january = create_for(&w, empty, "2027-01").await.id;
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    let error = preview(&w, &stranger, january).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);

    let before = preview(&w, &w.hr, january).await.unwrap();
    assert_eq!(before.wages_due_count, Some(0));
    assert!(before.items.is_empty() && before.totals.is_empty());
    let skipped = skip(&w, &w.hr, january, false).await.unwrap();
    assert_eq!(skipped.run.status, RunStatus::Skipped);
    assert!(skipped.released.items.is_empty());
    let error = preview(&w, &stranger, january).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = close(
        &w,
        &stranger,
        january,
        Uuid::now_v7(),
        PayrollSkipItemOutcome::Cancelled,
        REASON,
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = close(
        &w,
        &w.hr,
        january,
        Uuid::now_v7(),
        PayrollSkipItemOutcome::Cancelled,
        REASON,
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    // Straight in SQL from the other company: the rows of this one are not seen.
    let mut tx = w.db.app_user().begin_tenant(&other).await.unwrap();
    let seen: i64 = sqlx::query_scalar("SELECT count(*) FROM payroll_skip_items")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(seen, 0);
    // The next month's run says that January was skipped.
    let february = create_for(&w, empty, "2027-02").await;
    assert_eq!(february.previous_month_skipped.as_deref(), Some("2027-01"));
    w.db.drop_database().await;
}

/// How many `kind` notifications the company has.
async fn notices(w: &World, kind: &str) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let value: i64 = sqlx::query_scalar("SELECT count(*) FROM notifications WHERE kind = $1")
        .bind(kind)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    value
}

/// `YYYY-MM` of the open (SCHEDULED) installments of the loan of installment `id`, in order.
async fn open_months(w: &World, id: Uuid) -> Vec<String> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let value: Vec<String> = sqlx::query_scalar(
        "SELECT coalesce(array_agg(to_char(due_month, 'YYYY-MM') ORDER BY due_month), '{}') FROM loan_installments \
         WHERE status = 'SCHEDULED' AND loan_id = (SELECT loan_id FROM loan_installments WHERE id = $1)",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    value
}

async fn text_of(w: &World, sql: &'static str, id: Uuid) -> String {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let value: String = sqlx::query_scalar(sql)
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    value
}

/// What a run holds of loans.
const HELD: &str =
    "SELECT coalesce(sum(amount), 0)::bigint FROM loan_installments WHERE payroll_run_id = $1";

/// A paid-out loan of 300 SAR a month from January to March, then (later) one of 3 000 SAR in January, above what
/// January leaves for deductions (half of the 4 500 SAR wage): a calculation carries it and tells him.
async fn two_paid_loans(w: &World) {
    write(
        w,
        &[
            "INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
             VALUES ($1, $2, 'LOAN', 90000, 3, DATE '2027-01-01')",
            "INSERT INTO loan_installments (tenant_id, loan_id, seq, due_month, amount) \
             SELECT tenant_id, id, s.seq, (DATE '2027-01-01' + make_interval(months => s.seq - 1))::date, 30000 \
             FROM loans, generate_series(1, 3) AS s(seq) WHERE tenant_id = $1 AND employee_id = $2",
            "UPDATE loans SET status = 'ACTIVE', decided_at = now() WHERE tenant_id = $1 AND employee_id = $2",
            "UPDATE loans SET disbursed_on = DATE '2026-12-01', disbursement_method = 'CASH', \
             disbursement_recorded_at = now() WHERE tenant_id = $1 AND employee_id = $2",
        ],
    )
    .await;
    write(
        w,
        &[
            "INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
             VALUES ($1, $2, 'LOAN', 300000, 1, DATE '2027-01-01')",
            "INSERT INTO loan_installments (tenant_id, loan_id, seq, due_month, amount) \
             SELECT tenant_id, id, 1, DATE '2027-01-01', 300000 FROM loans \
             WHERE tenant_id = $1 AND employee_id = $2 AND principal = 300000",
            "UPDATE loans SET status = 'ACTIVE', decided_at = now() \
             WHERE tenant_id = $1 AND employee_id = $2 AND principal = 300000",
            "UPDATE loans SET disbursed_on = DATE '2026-12-01', disbursement_method = 'CASH', \
             disbursement_recorded_at = now() WHERE tenant_id = $1 AND employee_id = $2 AND principal = 300000",
        ],
    )
    .await;
}

#[tokio::test]
async fn the_skip_tells_nobody_of_its_own_calculation_and_a_moved_installment_is_settled_outside_alone()
 {
    let w = world().await;
    two_paid_loans(&w).await;
    let january = create(&w, "2027-01").await.id;

    // q828-1: the calculations of the preview and of the skip are undone, so nobody hears of a carried installment.
    let before = preview(&w, &w.hr, january).await.unwrap();
    assert_eq!(
        sorted(kinds(&before)),
        vec![
            (PayrollSkipItemKind::LoanInstallment, 30_000),
            (PayrollSkipItemKind::LoanInstallment, 300_000)
        ]
    );
    assert_eq!(notices(&w, "LOAN_CARRIED").await, 0);
    let stored = skip(&w, &w.hr, january, true).await.unwrap().released;
    // One notice per loan, of the skip itself: an installment moved to a later month.
    assert_eq!(notices(&w, "LOAN_CARRIED").await, 2);
    assert_eq!(notices(&w, "LOAN_SHIFTED").await, 0);
    for shown in &stored.items {
        assert!(shown.closable);
    }
    let small = item(&stored, PayrollSkipItemKind::LoanInstallment, 30_000).clone();
    let large = item(&stored, PayrollSkipItemKind::LoanInstallment, 300_000).clone();
    assert_eq!(
        open_months(&w, small.item_id).await,
        ["2027-02", "2027-03", "2027-04"]
    );

    // February is calculated first and holds its own installment; January's waits in April.
    let february = create(&w, "2027-02").await.id;
    payroll::runs::calculate_run(&w.payroll, &caller(&w.hr), &meta(), february)
        .await
        .unwrap();
    assert_eq!(count(&w, HELD, february).await, 30_000);

    // q828-9: never cancelled here; settled outside, that one installment only, and nothing else moves (T-0279).
    let error = close(
        &w,
        &w.hr,
        january,
        small.id.unwrap(),
        PayrollSkipItemOutcome::Cancelled,
        REASON,
    )
    .await
    .unwrap_err();
    assert_conflict(&error, "outcome", "SETTLE_ONLY");
    let closed = close(
        &w,
        &w.hr,
        january,
        small.id.unwrap(),
        PayrollSkipItemOutcome::SettledOutside,
        REASON,
    )
    .await
    .unwrap();
    assert_eq!(closed.outcome, Some(PayrollSkipItemOutcome::SettledOutside));
    assert!(!closed.closable);
    assert_eq!(
        text_of(
            &w,
            "SELECT status FROM loan_installments WHERE id = $1",
            small.item_id
        )
        .await,
        "SETTLED"
    );
    assert_eq!(open_months(&w, small.item_id).await, ["2027-02", "2027-03"]);
    let run = payroll::runs::get(&w.payroll, &caller(&w.hr), february)
        .await
        .unwrap();
    // February pays what it paid before: its installment stays, and it needs no new calculation.
    assert!(!run.needs_recalculation);
    assert_eq!(count(&w, HELD, february).await, 30_000);
    let error = close(
        &w,
        &w.hr,
        january,
        small.id.unwrap(),
        PayrollSkipItemOutcome::SettledOutside,
        REASON,
    )
    .await
    .unwrap_err();
    assert_conflict(&error, "outcome", "CLOSED_ALREADY");

    // The one-installment loan, carried by February: settled outside, nothing is left, so the loan is complete.
    close(
        &w,
        &w.owner,
        january,
        large.id.unwrap(),
        PayrollSkipItemOutcome::SettledOutside,
        REASON,
    )
    .await
    .unwrap();
    assert!(open_months(&w, large.item_id).await.is_empty());
    assert_eq!(
        text_of(
            &w,
            "SELECT status FROM loans WHERE id = (SELECT loan_id FROM loan_installments WHERE id = $1)",
            large.item_id
        )
        .await,
        "COMPLETED"
    );

    // February again: the installment due in February of the first loan, once.
    payroll::runs::calculate_run(&w.payroll, &caller(&w.hr), &meta(), february)
        .await
        .unwrap();
    assert_eq!(count(&w, HELD, february).await, 30_000);
    assert_eq!(
        count(
            &w,
            "SELECT count(*) FROM audit_events WHERE action = 'payroll.skip_item.close' \
             AND (before_data->>'run_id')::uuid = $1",
            january
        )
        .await,
        2
    );
    w.db.drop_database().await;
}

/// Puts the loan of the skipped January installment `id` back as a skip before migration 0124 left it: that
/// installment and every later one moved one month on, one SHIFTED event, no skip record.
async fn as_before_0124(w: &World, id: Uuid) {
    let admin = w.db.admin_pool().await;
    let mut tx = admin.begin().await.unwrap();
    for sql in [
        "ALTER TABLE loan_installments DISABLE TRIGGER USER",
        "ALTER TABLE loan_events DISABLE TRIGGER USER",
    ] {
        sqlx::query(sql).execute(&mut *tx).await.unwrap();
    }
    for sql in [
        "UPDATE loan_installments SET due_month = (due_month + interval '1 month')::date \
         WHERE id <> $1 AND loan_id = (SELECT loan_id FROM loan_installments WHERE id = $1)",
        "UPDATE loan_installments SET due_month = DATE '2027-02-01', added_by_skip_id = NULL WHERE id = $1",
        "DELETE FROM loan_skipped_months WHERE loan_id = (SELECT loan_id FROM loan_installments WHERE id = $1)",
        "UPDATE loan_events SET kind = 'SHIFTED', to_month = DATE '2027-02-01', amount = NULL, count = 1 \
         WHERE kind = 'MONTH_SKIPPED' AND loan_id = (SELECT loan_id FROM loan_installments WHERE id = $1)",
    ] {
        sqlx::query(sql).bind(id).execute(&mut *tx).await.unwrap();
    }
    for sql in [
        "ALTER TABLE loan_installments ENABLE TRIGGER USER",
        "ALTER TABLE loan_events ENABLE TRIGGER USER",
    ] {
        sqlx::query(sql).execute(&mut *tx).await.unwrap();
    }
    tx.commit().await.unwrap();
}

/// A skip from before migration 0124 moved every later installment: settled outside, they come back (q828-9).
#[tokio::test]
async fn an_installment_shifted_by_an_earlier_release_is_settled_outside_the_old_way() {
    let w = world().await;
    two_paid_loans(&w).await;
    let january = create(&w, "2027-01").await.id;
    let stored = skip(&w, &w.hr, january, true).await.unwrap().released;
    let small = item(&stored, PayrollSkipItemKind::LoanInstallment, 30_000).clone();
    as_before_0124(&w, small.item_id).await;
    assert_eq!(
        open_months(&w, small.item_id).await,
        ["2027-02", "2027-03", "2027-04"]
    );
    let february = create(&w, "2027-02").await.id;
    payroll::runs::calculate_run(&w.payroll, &caller(&w.hr), &meta(), february)
        .await
        .unwrap();
    assert_eq!(count(&w, HELD, february).await, 30_000);

    // d847-3: a run that holds a LATER installment of the loan (here put in by hand: February holding March's)
    // would deduct two in one month once the free ones come back, so the close is refused and nothing changes.
    const HOLD_LATER: &str = "UPDATE loan_installments SET payroll_run_id = $2 WHERE status = 'SCHEDULED' \
         AND due_month = DATE '2027-03-01' AND loan_id = (SELECT loan_id FROM loan_installments WHERE id = $1)";
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(HOLD_LATER)
        .bind(small.item_id)
        .bind(february)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let error = close(
        &w,
        &w.hr,
        january,
        small.id.unwrap(),
        PayrollSkipItemOutcome::SettledOutside,
        REASON,
    )
    .await
    .unwrap_err();
    assert_conflict(&error, "item", "SKIP_LATER_RUN_HOLDS_INSTALLMENT");
    assert_eq!(error.details[1].field, "run_month:2027-02");
    assert_eq!(
        open_months(&w, small.item_id).await,
        ["2027-02", "2027-03", "2027-04"]
    );
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE loan_installments SET payroll_run_id = NULL WHERE due_month = DATE '2027-03-01' \
         AND loan_id = (SELECT loan_id FROM loan_installments WHERE id = $1)",
    )
    .bind(small.item_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    close(
        &w,
        &w.hr,
        january,
        small.id.unwrap(),
        PayrollSkipItemOutcome::SettledOutside,
        REASON,
    )
    .await
    .unwrap();
    assert_eq!(open_months(&w, small.item_id).await, ["2027-02", "2027-03"]);
    let run = payroll::runs::get(&w.payroll, &caller(&w.hr), february)
        .await
        .unwrap();
    assert!(run.needs_recalculation);
    assert_eq!(count(&w, HELD, february).await, 0);
    payroll::runs::calculate_run(&w.payroll, &caller(&w.hr), &meta(), february)
        .await
        .unwrap();
    assert_eq!(count(&w, HELD, february).await, 30_000);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_calculation_that_fails_is_answered_as_it_is_and_never_skips_the_month_as_unknown() {
    let w = world().await;
    penalties_and_loan(&w).await;
    let january = create(&w, "2027-01").await.id;
    // Test-only sabotage, as the table owner: no payslip can be written, so every calculation fails with a database
    // error, like a lock or serialization failure would (q847-2).
    sqlx::raw_sql(
        "CREATE FUNCTION test_fail_payslip() RETURNS trigger LANGUAGE plpgsql AS \
         $$ BEGIN RAISE EXCEPTION 'synthetic calculation failure'; END $$; \
         CREATE TRIGGER test_fail_payslip BEFORE INSERT ON payroll_payslips \
         FOR EACH ROW EXECUTE FUNCTION test_fail_payslip();",
    )
    .execute(w.db.migrator())
    .await
    .unwrap();

    // Neither the preview nor the skip takes the failure for "the month cannot be calculated".
    let error = preview(&w, &w.hr, january).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Internal, "{error:?}");
    let error = skip(&w, &w.hr, january, true).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Internal, "{error:?}");
    const STATUS: &str = "SELECT status FROM payroll_runs WHERE id = $1";
    assert_eq!(text_of(&w, STATUS, january).await, "DRAFT");
    const SKIPS: &str =
        "SELECT count(*) FROM audit_events WHERE entity_id = $1 AND action = 'payroll.run.skip'";
    assert_eq!(count(&w, SKIPS, january).await, 0);
    w.db.drop_database().await;
}

#[tokio::test]
async fn what_was_settled_outside_stays_settled_when_the_skip_is_taken_back() {
    let w = world().await;
    // A money penalty of 1 000 SAR (January takes 750 SAR: five days' wage) and an unpaid suspension of 300 SAR.
    write(
        &w,
        &[
            "INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, discovered_on, \
             prior_count, occurrence, penalty_kind, deduction_bp, daily_wage, deduction_amount, investigation_notes) \
             VALUES ($1, $2, 'LATE_15', DATE '2026-12-10', DATE '2026-12-10', 0, 1, 'DEDUCTION', 50000, 15000, 100000, \
             'Synthetic investigation')",
            "INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, discovered_on, \
             prior_count, occurrence, penalty_kind, suspension_days, daily_wage, deduction_amount, investigation_notes) \
             VALUES ($1, $2, 'ABSENT_DAY', DATE '2026-12-12', DATE '2026-12-12', 0, 1, 'SUSPENSION', 2, 15000, 30000, \
             'Synthetic investigation')",
            "UPDATE discipline_violations SET status = 'APPROVED', decided_at = now(), \
             deduct_month = DATE '2027-01-01' WHERE tenant_id = $1 AND employee_id = $2",
        ],
    )
    .await;
    let january = create(&w, "2027-01").await.id;
    let stored = skip(&w, &w.hr, january, true).await.unwrap().released;
    assert_eq!(
        sorted(kinds(&stored)),
        vec![
            (PayrollSkipItemKind::Penalty, 75_000),
            (PayrollSkipItemKind::Suspension, 30_000)
        ]
    );
    let penalty = item(&stored, PayrollSkipItemKind::Penalty, 75_000).clone();
    let suspension = item(&stored, PayrollSkipItemKind::Suspension, 30_000).clone();
    for shown in [&penalty, &suspension] {
        close(
            &w,
            &w.hr,
            january,
            shown.id.unwrap(),
            PayrollSkipItemOutcome::SettledOutside,
            REASON,
        )
        .await
        .unwrap();
    }
    // January's share of the penalty is deducted, the rest stays open; the suspension is deducted with January.
    const DEDUCTED: &str = "SELECT deducted_total FROM discipline_violations WHERE id = $1";
    assert_eq!(count(&w, DEDUCTED, penalty.item_id).await, 75_000);
    assert_eq!(
        run_of(
            &w,
            "SELECT payroll_run_id FROM discipline_violations WHERE id = $1",
            suspension.item_id
        )
        .await,
        Some(january)
    );

    // q828-5 (1): the skip is taken back; January's new calculation never takes either again.
    payroll::month_order::unskip(&w.payroll, &caller(&w.hr), &meta(), january)
        .await
        .unwrap();
    payroll::runs::calculate_run(&w.payroll, &caller(&w.hr), &meta(), january)
        .await
        .unwrap();
    assert_eq!(line(&w, january, "DISCIPLINARY_DEDUCTION").await, None);
    assert_eq!(line(&w, january, "SUSPENSION_UNPAID").await, None);
    assert_eq!(count(&w, DEDUCTED, penalty.item_id).await, 75_000);

    // q828-6: the run is kept, with a clean refusal.
    let error = payroll::run_delete::preview(&w.payroll, &caller(&w.hr), january)
        .await
        .unwrap_err();
    assert_conflict(&error, "run", "SKIP_ITEMS_CLOSED");
    let error = payroll::run_delete::delete(&w.payroll, &caller(&w.hr), &meta(), january)
        .await
        .unwrap_err();
    assert_conflict(&error, "run", "SKIP_ITEMS_CLOSED");

    // q828-5 (2): skipped again, the penalty is not given back a second time, so it cannot be settled twice.
    let again = skip(&w, &w.hr, january, true).await.unwrap().released;
    assert!(again.items.is_empty(), "{:?}", kinds(&again));
    let error = close(
        &w,
        &w.hr,
        january,
        penalty.id.unwrap(),
        PayrollSkipItemOutcome::SettledOutside,
        REASON,
    )
    .await
    .unwrap_err();
    assert_conflict(&error, "outcome", "CLOSED_ALREADY");

    // February takes the 250 SAR left of the penalty.
    let february = create(&w, "2027-02").await.id;
    payroll::runs::calculate_run(&w.payroll, &caller(&w.hr), &meta(), february)
        .await
        .unwrap();
    assert_eq!(
        line(&w, february, "DISCIPLINARY_DEDUCTION").await,
        Some(25_000)
    );
    w.db.drop_database().await;
}
