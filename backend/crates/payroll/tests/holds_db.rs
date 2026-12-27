//! T-0244 slice 7 against a real PostgreSQL: who a calculated run leaves out is stored with a typed reason and counted
//! in the summary; a salary held on a court order is left out, never paid while held, and goes with the next salary
//! when the hold is released (never lost); another company's employee or hold is never found. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, TenantContext};
use loans::loans::PayoutMethod;
use payroll::Payroll;
use payroll::exclusions::{self, PayrollExclusionReason};
use payroll::holds::{self, SalaryHoldInput, SalaryHoldReasonCode, SalaryHoldReleaseInput};
use payroll::payments::{self, SalaryPaymentInput, SalaryPaymentTarget};
use payroll::runs::{PayrollRunInput, RunStatus};
use payroll::wps::{SkipReason, WpsFileInput};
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
    hr: Principal,
    entity: Uuid,
    /// PAID (a contract); with `strays` also NO_CONTRACT (none ever) and ENDED (his contract ended in 2025: that one
    /// stops the sending, T-0229).
    paid: Uuid,
    no_contract: Uuid,
    ended: Uuid,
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

async fn employee(
    tx: &mut db::TenantTx,
    tenant: Uuid,
    entity: Uuid,
    code: &str,
    contract: Option<(&str, Option<&str>)>,
) -> Uuid {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', '2020-01-01', $3) RETURNING id",
    )
    .bind(tenant)
    .bind(code)
    .bind(entity)
    .fetch_one(&mut **tx)
    .await
    .unwrap();
    if let Some((start, end)) = contract {
        sqlx::query(
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, end_date, weekly_hours, \
             basic_salary) VALUES ($1, $2, $3, $4::date, $5::date, 48, 600000)",
        )
        .bind(tenant)
        .bind(id)
        .bind(if end.is_some() { "FIXED" } else { "INDEFINITE" })
        .bind(start)
        .bind(end)
        .execute(&mut **tx)
        .await
        .unwrap();
    }
    id
}

/// 11 February 2027: October 2026 to January 2027 are over, and nobody has a punch.
async fn world(strays: bool) -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let role = async |role| member_with_role(db.migrator(), db.app_user(), tenant, role).await;
    role(DefaultRole::Owner).await;
    let hr = role(DefaultRole::HrAdmin).await;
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
    let paid = employee(&mut tx, t, entity, "E1", Some(("2020-01-01", None))).await;
    let (mut no_contract, mut ended) = (Uuid::nil(), Uuid::nil());
    if strays {
        no_contract = employee(&mut tx, t, entity, "E2", None).await;
        let last = Some(("2020-01-01", Some("2025-12-31")));
        ended = employee(&mut tx, t, entity, "E3", last).await;
    }
    tx.commit().await.unwrap();
    let module = Payroll::new(
        db.app_user().clone(),
        Arc::new(FakeClock::new(
            Utc.with_ymd_and_hms(2027, 2, 11, 9, 0, 0).unwrap(),
        )),
        Arc::new(leave::calendar::LeaveCalendar),
        None,
    );
    World {
        db,
        tenant,
        module,
        hr,
        entity,
        paid,
        no_contract,
        ended,
    }
}

async fn draft(w: &World, month: &str) -> Uuid {
    let input = PayrollRunInput {
        legal_entity_id: w.entity,
        month: month.into(),
    };
    payroll::runs::create(&w.module, &caller(&w.hr), &meta(), &input)
        .await
        .unwrap()
        .id
}

async fn calculate(w: &World, run: Uuid) {
    payroll::runs::calculate_run(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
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

fn court_order(month: &str) -> SalaryHoldInput {
    SalaryHoldInput {
        from_month: month.into(),
        reason_code: SalaryHoldReasonCode::CourtOrder,
        document_reference: "SYN-COURT-1".into(),
        reason: "Synthetic court order reason".into(),
    }
}

fn release_input() -> SalaryHoldReleaseInput {
    SalaryHoldReleaseInput {
        reason: "Synthetic release reason".into(),
    }
}

/// (reason, employees) of every group, and the total.
async fn left_out(w: &World, run: Uuid) -> (Vec<(PayrollExclusionReason, Vec<Uuid>)>, i64) {
    let read = exclusions::of_run(&w.module, &caller(&w.hr), run)
        .await
        .unwrap();
    let groups = read
        .groups
        .iter()
        .map(|group| {
            assert_eq!(group.count, i64::try_from(group.people.len()).unwrap());
            let people = group
                .people
                .iter()
                .map(|p| p.employee.employee_id)
                .collect();
            (group.reason, people)
        })
        .collect();
    (groups, read.total)
}

async fn summary_left_out(w: &World, run: Uuid) -> i64 {
    payroll::summary::summary(&w.module, &caller(&w.hr), run)
        .await
        .unwrap()
        .counts
        .left_out
}

fn error_code<T: std::fmt::Debug>(result: Result<T, AppError>) -> ErrorCode {
    result.unwrap_err().code
}

fn code_of<T: std::fmt::Debug>(result: Result<T, AppError>) -> (ErrorCode, String) {
    let error = result.unwrap_err();
    let details: Vec<String> = error
        .details
        .iter()
        .map(|d| format!("{} {}", d.field, d.code))
        .collect();
    (error.code, details.join(", "))
}

#[tokio::test]
async fn the_calculation_stores_who_is_left_out_with_a_typed_reason_and_the_summary_counts_them() {
    let w = world(true).await;
    let run = draft(&w, "2026-10").await;
    // Not calculated yet: nothing to read.
    let result = exclusions::of_run(&w.module, &caller(&w.hr), run).await;
    assert_eq!(
        code_of(result),
        (ErrorCode::Conflict, "status NOT_CALCULATED".into())
    );
    calculate(&w, run).await;
    let (groups, total) = left_out(&w, run).await;
    assert_eq!(
        groups,
        [
            (PayrollExclusionReason::NoContract, vec![w.no_contract]),
            (PayrollExclusionReason::ContractEnded, vec![w.ended]),
        ]
    );
    assert_eq!(total, 2);
    assert_eq!(summary_left_out(&w, run).await, 2);
    // A new calculation writes them again, once.
    calculate(&w, run).await;
    assert_eq!(left_out(&w, run).await.1, 2);
    assert_eq!(summary_left_out(&w, run).await, 2);
}

#[tokio::test]
async fn a_held_salary_is_left_out_never_paid_and_goes_with_the_next_one_when_released() {
    let w = world(false).await;
    let hold = holds::hold(
        &w.module,
        &caller(&w.hr),
        &meta(),
        w.paid,
        &court_order("2026-10"),
    )
    .await
    .unwrap();
    assert_eq!(hold.from_month, "2026-10");
    assert!(hold.released_at.is_none());
    // One open hold per employee; another ground than a court order cannot even be sent (enum).
    let again = holds::hold(
        &w.module,
        &caller(&w.hr),
        &meta(),
        w.paid,
        &court_order("2026-11"),
    )
    .await;
    assert_eq!(
        code_of(again),
        (ErrorCode::Conflict, "employee_id ALREADY_HELD".into())
    );

    let october = draft(&w, "2026-10").await;
    calculate(&w, october).await;
    let (groups, total) = left_out(&w, october).await;
    assert_eq!(
        groups[0],
        (PayrollExclusionReason::SalaryHeld, vec![w.paid])
    );
    assert_eq!(total, 1);
    assert_eq!(summary_left_out(&w, october).await, 1);
    send(&w, october).await;
    // Sent and not locked: the release waits for the lock.
    let early = holds::release(
        &w.module,
        &caller(&w.hr),
        &meta(),
        w.paid,
        hold.id,
        &release_input(),
    )
    .await;
    assert_eq!(
        code_of(early),
        (ErrorCode::Conflict, "status HELD_RUN_SENT".into())
    );
    approve_and_lock(&w, october).await;

    // Locked: his salary is due, but neither paid by hand nor in the bank file while it is held.
    let page = payments::list(&w.module, &caller(&w.hr), october)
        .await
        .unwrap();
    let row = page
        .items
        .iter()
        .find(|item| item.employee.employee_id == w.paid)
        .unwrap();
    let net = row.amount;
    assert!(net.halalas() > 0);
    let pay = SalaryPaymentInput {
        payslips: vec![SalaryPaymentTarget {
            payslip_id: row.payslip_id,
            expected_version: row.version,
        }],
        paid_on: CivilDate::from_ymd(2027, 2, 1).unwrap(),
        method: PayoutMethod::BankTransfer,
        reference: Some("TRX-001".into()),
        method_reason: None,
        note: None,
        idempotency_key: Uuid::now_v7(),
    };
    let result = payments::record(&w.module, &caller(&w.hr), &meta(), october, &pay).await;
    assert_eq!(
        code_of(result),
        (ErrorCode::Conflict, "payslips[0] SALARY_HELD".into())
    );
    let file = payroll::wps::export(
        &w.module,
        &caller(&w.hr),
        &meta(),
        october,
        &WpsFileInput::default(),
    )
    .await
    .unwrap();
    let skipped = file
        .skipped
        .iter()
        .find(|s| s.employee_id == w.paid)
        .unwrap();
    assert_eq!(skipped.reason, SkipReason::SalaryHeld);

    // Released while November is open: October's salary goes with November, beside its own pay.
    let november = draft(&w, "2026-11").await;
    calculate(&w, november).await;
    assert_eq!(
        left_out(&w, november).await.0[0].0,
        PayrollExclusionReason::SalaryHeld
    );
    let released = holds::release(
        &w.module,
        &caller(&w.hr),
        &meta(),
        w.paid,
        hold.id,
        &release_input(),
    )
    .await
    .unwrap();
    assert!(released.hold.released_at.is_some());
    assert_eq!(
        released
            .carried
            .iter()
            .map(|m| m.month.as_str())
            .collect::<Vec<_>>(),
        ["2026-10"]
    );
    assert!(released.due_now.is_empty());
    assert_eq!(
        released
            .recalculate
            .iter()
            .map(|m| m.month.as_str())
            .collect::<Vec<_>>(),
        ["2026-11"]
    );
    let shown = payroll::carry::of_run(&w.module, &caller(&w.hr), november)
        .await
        .unwrap();
    assert_eq!((shown.people, shown.amount), (1, net));
    assert_eq!(shown.items[0].month, "2026-10");
    // November pays him again once calculated.
    calculate(&w, november).await;
    let (groups, _) = left_out(&w, november).await;
    assert!(
        groups
            .iter()
            .all(|(reason, _)| *reason != PayrollExclusionReason::SalaryHeld)
    );
    // Released once.
    let twice = holds::release(
        &w.module,
        &caller(&w.hr),
        &meta(),
        w.paid,
        hold.id,
        &release_input(),
    )
    .await;
    assert_eq!(
        code_of(twice),
        (ErrorCode::Conflict, "status ALREADY_RELEASED".into())
    );
    // The audit rows name no reason text and no reference.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT concat(before_data, after_data) FROM audit_events \
         WHERE action IN ('payroll.salary.hold', 'payroll.salary.release')",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(rows.len(), 2);
    assert!(
        rows.iter()
            .all(|row| !row.contains("Synthetic") && !row.contains("SYN-COURT"))
    );
}

#[tokio::test]
async fn a_hold_released_before_the_calculation_brings_him_back_and_refusals_hold() {
    let w = world(false).await;
    // The court document is required; the month must be a month.
    let mut input = court_order("2026-10");
    input.document_reference = "  ".into();
    let result = holds::hold(&w.module, &caller(&w.hr), &meta(), w.paid, &input).await;
    assert_eq!(
        code_of(result),
        (
            ErrorCode::ValidationFailed,
            "document_reference REQUIRED".into()
        )
    );
    let result = holds::hold(
        &w.module,
        &caller(&w.hr),
        &meta(),
        w.paid,
        &court_order("2026-13"),
    )
    .await;
    assert_eq!(
        code_of(result),
        (
            ErrorCode::ValidationFailed,
            "from_month INVALID_FORMAT".into()
        )
    );

    let october = draft(&w, "2026-10").await;
    calculate(&w, october).await;
    let hold = holds::hold(
        &w.module,
        &caller(&w.hr),
        &meta(),
        w.paid,
        &court_order("2026-10"),
    )
    .await
    .unwrap();
    // The calculated run is marked for a new calculation; calculated again, he is left out.
    let run = payroll::runs::get(&w.module, &caller(&w.hr), october)
        .await
        .unwrap();
    assert!(run.needs_recalculation);
    calculate(&w, october).await;
    assert_eq!(
        left_out(&w, october).await.0[0].0,
        PayrollExclusionReason::SalaryHeld
    );
    let released = holds::release(
        &w.module,
        &caller(&w.hr),
        &meta(),
        w.paid,
        hold.id,
        &release_input(),
    )
    .await
    .unwrap();
    assert!(released.carried.is_empty());
    assert_eq!(released.recalculate.len(), 1);
    calculate(&w, october).await;
    let (groups, total) = left_out(&w, october).await;
    assert!(groups.is_empty());
    assert_eq!(total, 0);

    // A month whose run was sent cannot be held any more.
    send(&w, october).await;
    let result = holds::hold(
        &w.module,
        &caller(&w.hr),
        &meta(),
        w.paid,
        &court_order("2026-10"),
    )
    .await;
    assert_eq!(
        code_of(result),
        (ErrorCode::Conflict, "from_month MONTH_SENT".into())
    );
    let list = holds::list(&w.module, &caller(&w.hr), w.paid)
        .await
        .unwrap();
    assert_eq!(list.items.len(), 1);
}

#[tokio::test]
async fn another_company_never_finds_the_employee_the_hold_or_the_run() {
    let w = world(false).await;
    let hold = holds::hold(
        &w.module,
        &caller(&w.hr),
        &meta(),
        w.paid,
        &court_order("2026-10"),
    )
    .await
    .unwrap();
    let october = draft(&w, "2026-10").await;
    calculate(&w, october).await;
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::HrAdmin,
    )
    .await;
    let result = holds::hold(
        &w.module,
        &caller(&stranger),
        &meta(),
        w.paid,
        &court_order("2026-10"),
    )
    .await;
    assert_eq!(error_code(result), ErrorCode::NotFound);
    let result = holds::release(
        &w.module,
        &caller(&stranger),
        &meta(),
        w.paid,
        hold.id,
        &release_input(),
    )
    .await;
    assert_eq!(error_code(result), ErrorCode::NotFound);
    let result = holds::list(&w.module, &caller(&stranger), w.paid).await;
    assert_eq!(error_code(result), ErrorCode::NotFound);
    let result = exclusions::of_run(&w.module, &caller(&stranger), october).await;
    assert_eq!(error_code(result), ErrorCode::NotFound);
    // Nothing changed at home.
    let list = holds::list(&w.module, &caller(&w.hr), w.paid)
        .await
        .unwrap();
    assert!(list.items[0].released_at.is_none());
}
