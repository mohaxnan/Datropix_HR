//! T-0125 legal caps on payroll deductions against a real PostgreSQL (TestDb), end to end:
//! - Labour Law Art. 70: the disciplinary DEDUCTION penalties of one month stay ≤ 5 days' wage
//!   (basic / 30 × 5); the rest of a penalty carries to the next run (partly deducted penalty);
//!   SUSPENSION money has its own cap;
//! - Art. 93: loan installments + penalties stay ≤ half the wage due; an installment that does not
//!   fit waits for the next month (never split);
//! - the payslip shows what was carried and why (`facts.carried_forward` + warnings); locking adds
//!   the held amounts to `deducted_total`; the next month takes the rest.
//!
//! January / February 2027 runs with the clock on 2026-12-11: no attendance day is counted, so the
//! wage due is the full wage. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use approvals::requests::{Decision, DecisionInput, RequestStatus};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use discipline::Discipline;
use discipline::violations::DeductionStatus;
use jobs::{Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{FakeClock, Money, TenantContext};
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
    discipline::PERMISSIONS,
]);

/// Basic 30 000 SAR: daily wage 1 000 SAR, Art. 70 cap 5 000 SAR, Art. 93 half wage 15 000 SAR.
const BASIC: i64 = 3_000_000;

struct World {
    db: TestDb,
    tenant: TenantContext,
    discipline: Discipline,
    payroll: Payroll,
    owner: Principal,
    hr: Principal,
    entity: Uuid,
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

/// `nationality` "SAU" (hired 2020: GOSI legacy regime, employee share 9.75 % — inside the Art. 93
/// cap since T-0128) or another code (no employee share).
async fn world(nationality: &str) -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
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
    let employee: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, 'EMP01', 'موظف', 'تجريبي', 'Synthetic', 'Employee', $3, 'MALE', DATE '2020-01-01', $2) \
         RETURNING id",
    )
    .bind(t)
    .bind(entity)
    .bind(nationality)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary) \
         VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', 40, $3)",
    )
    .bind(t)
    .bind(employee)
    .bind(BASIC)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    // 2026-12-11 12:00 Riyadh.
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    World {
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
        entity,
        employee,
    }
}

/// An APPROVED money penalty (written as the decision job would approve it), due from December.
async fn approved_penalty(w: &World, kind: &str, occurred: &str, amount: i64) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let (bp, days) = if kind == "SUSPENSION" {
        (None, Some(1))
    } else {
        (Some(10_000), None)
    };
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, discovered_on, \
         prior_count, occurrence, penalty_kind, deduction_bp, suspension_days, daily_wage, deduction_amount, \
         investigation_notes) VALUES ($1, $2, 'LATE_15', $3::date, $3::date, 0, 1, $4, $5, $6, 100000, $7, \
         'Synthetic investigation') RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.employee)
    .bind(occurred)
    .bind(kind)
    .bind(bp)
    .bind(days)
    .bind(amount)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE discipline_violations SET status = 'APPROVED', decided_at = now(), deduct_month = DATE '2026-12-01' \
         WHERE id = $1",
    )
    .bind(id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

/// An ACTIVE one-installment loan due in `month` (written as the loans decision job would).
async fn active_loan(w: &World, month: &str, amount: i64) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let t = *w.tenant.tenant_id.as_uuid();
    let loan: Uuid = sqlx::query_scalar(
        "INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
         VALUES ($1, $2, 'LOAN', $3, 1, $4::date) RETURNING id",
    )
    .bind(t)
    .bind(w.employee)
    .bind(amount)
    .bind(month)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO loan_installments (tenant_id, loan_id, seq, due_month, amount) VALUES ($1, $2, 1, $3::date, $4)",
    )
    .bind(t)
    .bind(loan)
    .bind(month)
    .bind(amount)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE loans SET status = 'ACTIVE', decided_at = now() WHERE id = $1")
        .bind(loan)
        .execute(&mut *tx)
        .await
        .unwrap();
    // T-0154: payroll deducts a loan only once its payment to the employee is recorded.
    sqlx::query(
        "UPDATE loans SET disbursed_on = DATE '2026-01-01', disbursement_method = 'CASH', \
         disbursement_recorded_at = now() WHERE id = $1",
    )
    .bind(loan)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    loan
}

/// (lines, facts, warnings) of the employee's payslip in `run`.
async fn payslip(w: &World, run: Uuid) -> (serde_json::Value, serde_json::Value, Vec<String>) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let row: (serde_json::Value, serde_json::Value, Vec<String>) = sqlx::query_as(
        "SELECT lines, facts, warnings FROM payroll_payslips WHERE tenant_id = $1 AND run_id = $2 \
         AND employee_id = $3",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(run)
    .bind(w.employee)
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
        .find(|l| l["code"] == code)
        .map(|l| l["amount"].as_i64().unwrap())
}

fn carried(facts: &serde_json::Value) -> Vec<(String, i64, String)> {
    facts["carried_forward"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["code"].as_str().unwrap().to_owned(),
                c["amount"].as_i64().unwrap(),
                c["reason"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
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
    payroll::runs::calculate_run(&w.payroll, &caller(&w.hr), &meta(), run.id)
        .await
        .unwrap();
    run.id
}

async fn approve_and_lock(w: &World, run: Uuid) {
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
        WorkerConfig::new("deduction-caps-test"),
    )
    .unwrap();
    for _ in 0..10 {
        if worker.run_once().await.unwrap() == 0 {
            break;
        }
    }
    let locked = payroll::runs::lock(&w.payroll, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    assert_eq!(locked.status, RunStatus::Locked);
}

#[tokio::test]
async fn penalties_and_loans_stay_within_the_legal_caps_and_carry_forward() {
    let w = world("EGY").await;
    let hr = caller(&w.hr);
    // Penalties 3 000 + 4 000 SAR (deduction) and 1 000 SAR (suspension); loans 9 000 SAR (due
    // December, overdue) and 7 000 SAR (due January).
    let first = approved_penalty(&w, "DEDUCTION", "2026-12-01", 300_000).await;
    let second = approved_penalty(&w, "DEDUCTION", "2026-12-02", 400_000).await;
    let suspension = approved_penalty(&w, "SUSPENSION", "2026-12-03", 100_000).await;
    active_loan(&w, "2026-12-01", 900_000).await;
    let late_loan = active_loan(&w, "2027-01-01", 700_000).await;

    // --- January: half wage 15 000 = loan 9 000 + penalties 6 000 --------------------------------
    let january = run_for(&w, "2027-01").await;
    let (lines, facts, warnings) = payslip(&w, january).await;
    assert_eq!(line(&lines, "BASIC"), Some(BASIC));
    assert_eq!(line(&lines, "ABSENCE"), None, "no attendance day counted");
    assert_eq!(line(&lines, "LOAN_INSTALLMENT"), Some(900_000));
    // Art. 70: 3 000 + 2 000 of the 4 000 (cap 5 000); suspension 1 000 within its own cap.
    assert_eq!(line(&lines, "DISCIPLINARY_DEDUCTION"), Some(500_000));
    assert_eq!(line(&lines, "SUSPENSION_UNPAID"), Some(100_000));
    let mut moved = carried(&facts);
    moved.sort();
    assert_eq!(
        moved,
        vec![
            (
                "DISCIPLINARY_DEDUCTION".to_owned(),
                200_000,
                "ART_70_MONTHLY_PENALTY_CAP".to_owned()
            ),
            (
                "LOAN_INSTALLMENT".to_owned(),
                700_000,
                "ART_93_HALF_WAGE_CAP".to_owned()
            ),
        ]
    );
    assert!(warnings.contains(&"PENALTIES_OVER_MONTHLY_CAP".to_owned()));
    assert!(warnings.contains(&"DEDUCTIONS_OVER_HALF_WAGE".to_owned()));
    assert!(!warnings.contains(&"MANUAL_DEDUCTIONS_OVER_HALF_WAGE".to_owned()));

    // Recalculating holds exactly the same amounts.
    payroll::runs::calculate_run(&w.payroll, &hr, &meta(), january)
        .await
        .unwrap();
    let (lines, _, _) = payslip(&w, january).await;
    assert_eq!(line(&lines, "DISCIPLINARY_DEDUCTION"), Some(500_000));
    assert_eq!(line(&lines, "LOAN_INSTALLMENT"), Some(900_000));
    let held = discipline::violations::get(&w.discipline, &hr, second)
        .await
        .unwrap();
    assert_eq!(held.deduction_status, DeductionStatus::InPayroll);
    assert_eq!(held.deducted_amount, Money::from_halalas(0));

    // --- lock: the first and the suspension are deducted, the second in part -----------------------
    approve_and_lock(&w, january).await;
    for id in [first, suspension] {
        let done = discipline::violations::get(&w.discipline, &hr, id)
            .await
            .unwrap();
        assert_eq!(done.deduction_status, DeductionStatus::Deducted);
        assert_eq!(done.deducted_amount, done.deduction_amount);
    }
    let part = discipline::violations::get(&w.discipline, &hr, second)
        .await
        .unwrap();
    assert_eq!(part.deduction_status, DeductionStatus::Scheduled);
    assert_eq!(part.deducted_amount, Money::from_halalas(200_000));
    assert_eq!(part.payroll_run_id, None);

    // The database never lets a deducted amount go back.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let refused = sqlx::query("UPDATE discipline_violations SET deducted_total = 0 WHERE id = $1")
        .bind(second)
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
    drop(tx);

    // --- February: the rest of the penalty and the waiting installment ---------------------------
    let february = run_for(&w, "2027-02").await;
    let (lines, facts, warnings) = payslip(&w, february).await;
    assert_eq!(line(&lines, "DISCIPLINARY_DEDUCTION"), Some(200_000));
    assert_eq!(line(&lines, "SUSPENSION_UNPAID"), None);
    assert_eq!(line(&lines, "LOAN_INSTALLMENT"), Some(700_000));
    assert!(carried(&facts).is_empty());
    assert!(
        !warnings
            .iter()
            .any(|w| w.contains("CAP") || w.contains("HALF"))
    );
    approve_and_lock(&w, february).await;
    let done = discipline::violations::get(&w.discipline, &hr, second)
        .await
        .unwrap();
    assert_eq!(done.deduction_status, DeductionStatus::Deducted);
    assert_eq!(done.deducted_amount, Money::from_halalas(400_000));
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let status: String = sqlx::query_scalar("SELECT status FROM loans WHERE id = $1")
        .bind(late_loan)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(status, "COMPLETED");
}

#[tokio::test]
async fn deduction_entries_over_half_the_wage_are_flagged_and_leave_no_room() {
    let w = world("EGY").await;
    let hr = caller(&w.hr);
    approved_penalty(&w, "DEDUCTION", "2026-12-01", 100_000).await;
    let run = create_run(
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
    payroll::runs::add_entry(
        &w.payroll,
        &hr,
        &meta(),
        run.id,
        &payroll::runs::RunEntryInput {
            days: None,
            employee_id: w.employee,
            kind: payroll::runs::EntryKind::Deduction,
            code: Some("DAMAGE_RECOVERY".to_owned()),
            name_ar: None,
            name_en: None,
            amount: Some(Money::from_halalas(1_600_000)),
            overtime_minutes: None,
            note: None,
            idempotency_key: None,
            consent_on: None,
            reason: None,
            payment_way: None,
        },
    )
    .await
    .unwrap();
    payroll::runs::calculate_run(&w.payroll, &hr, &meta(), run.id)
        .await
        .unwrap();
    let (lines, facts, warnings) = payslip(&w, run.id).await;
    // HR's own entry is kept (and flagged); the penalty waits for a month with room.
    assert_eq!(line(&lines, "DAMAGE_RECOVERY"), Some(1_600_000));
    assert_eq!(line(&lines, "DISCIPLINARY_DEDUCTION"), None);
    assert!(warnings.contains(&"MANUAL_DEDUCTIONS_OVER_HALF_WAGE".to_owned()));
    assert_eq!(
        carried(&facts),
        vec![(
            "DISCIPLINARY_DEDUCTION".to_owned(),
            100_000,
            "ART_93_HALF_WAGE_CAP".to_owned()
        )]
    );
}

#[tokio::test]
async fn the_gosi_employee_share_counts_inside_the_half_wage_cap() {
    // T-0128 (Labour Law Arts. 92 / 93; LEGAL-CONFIRM in T-0116): a Saudi on the legacy regime pays
    // 9.75 % of 30 000 SAR = 2 925 SAR GOSI, so the half wage of 15 000 SAR leaves 12 075 SAR for
    // the loan (12 000) and the penalty: 75 of the 3 000 SAR penalty, the rest waits.
    let w = world("SAU").await;
    let penalty = approved_penalty(&w, "DEDUCTION", "2026-12-01", 300_000).await;
    active_loan(&w, "2026-12-01", 1_200_000).await;
    let january = run_for(&w, "2027-01").await;
    let (lines, facts, warnings) = payslip(&w, january).await;
    assert_eq!(line(&lines, "GOSI_EMPLOYEE"), Some(292_500));
    assert_eq!(line(&lines, "LOAN_INSTALLMENT"), Some(1_200_000));
    assert_eq!(line(&lines, "DISCIPLINARY_DEDUCTION"), Some(7_500));
    assert_eq!(
        carried(&facts),
        vec![(
            "DISCIPLINARY_DEDUCTION".to_owned(),
            292_500,
            "ART_93_HALF_WAGE_CAP".to_owned()
        )]
    );
    assert!(warnings.contains(&"DEDUCTIONS_OVER_HALF_WAGE".to_owned()));
    // GOSI + loan + penalty = exactly half the wage due.
    assert_eq!(292_500 + 1_200_000 + 7_500, BASIC / 2);
    let held = discipline::violations::get(&w.discipline, &caller(&w.hr), penalty)
        .await
        .unwrap();
    assert_eq!(held.deduction_status, DeductionStatus::InPayroll);
}
