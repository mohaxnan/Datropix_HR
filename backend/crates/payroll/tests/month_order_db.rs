//! T-0244 slice 5 against a real PostgreSQL: months close in order. A new run is refused while an earlier month of
//! its legal entity is neither LOCKED nor SKIPPED (the first run never is); a DRAFT or CALCULATED run that was never
//! sent and has no entry can be skipped with a reason, which frees what its calculation held, removes its payslips and
//! moves every loan installment of that month and later one month on, so the next month deducts one installment, not
//! two; the skip is taken back while no later run exists. The database refuses the same moves (migration 0101).
//! Audited; only `payroll.run.manage` (owner, hr_admin); another company's run is not found. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::{NaiveDate, TimeZone, Utc};
use db::testing::TestDb;
use kernel::{AppError, ErrorCode, FakeClock, Money, TenantContext};
use payroll::Payroll;
use payroll::month_order::PayrollRunSkipInput;
use payroll::runs::{EntryKind, PayrollRun, PayrollRunInput, RunEntryInput, RunStatus};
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

const REASON: &str = "The company paid January together with December.";

struct World {
    db: TestDb,
    tenant: TenantContext,
    module: Payroll,
    owner: Principal,
    hr: Principal,
    officer: Principal,
    manager: Principal,
    employee: Principal,
    entity: Uuid,
    /// E1, with a loan.
    person: Uuid,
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

fn month(year: i32, month: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, 1).unwrap()
}

/// 11 March 2027: December 2026 to February 2027 are over, and nobody has a punch.
async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let role = async |role| member_with_role(db.migrator(), db.app_user(), tenant, role).await;
    let owner = role(DefaultRole::Owner).await;
    let hr = role(DefaultRole::HrAdmin).await;
    let officer = role(DefaultRole::HrOfficer).await;
    let manager = role(DefaultRole::Manager).await;
    let employee = role(DefaultRole::Employee).await;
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
    let person: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, 'E1', 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', '2020-01-01', $2) \
         RETURNING id",
    )
    .bind(t)
    .bind(entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
         housing_allowance) VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', 48, 600000, 0)",
    )
    .bind(t)
    .bind(person)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let module = Payroll::new(
        db.app_user().clone(),
        Arc::new(FakeClock::new(
            Utc.with_ymd_and_hms(2027, 3, 11, 9, 0, 0).unwrap(),
        )),
        Arc::new(leave::calendar::LeaveCalendar),
        None,
    );
    World {
        db,
        tenant,
        module,
        owner,
        hr,
        officer,
        manager,
        employee,
        entity,
        person,
    }
}

/// An ACTIVE, paid-out loan of E1 with one installment of 500 SAR in each of `months` (written as the loans
/// decision job and the payout record would).
async fn loan_of(w: &World, months: &[NaiveDate]) -> Uuid {
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let count = i32::try_from(months.len()).unwrap();
    let loan: Uuid = sqlx::query_scalar(
        "INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
         VALUES ($1, $2, 'LOAN', $3, $4, $5) RETURNING id",
    )
    .bind(t)
    .bind(w.person)
    .bind(50_000 * i64::from(count))
    .bind(count)
    .bind(months[0])
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    for (seq, due) in (1..).zip(months) {
        sqlx::query(
            "INSERT INTO loan_installments (tenant_id, loan_id, seq, due_month, amount) VALUES ($1, $2, $3, $4, 50000)",
        )
        .bind(t)
        .bind(loan)
        .bind(seq)
        .bind(due)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    sqlx::query("UPDATE loans SET status = 'ACTIVE', decided_at = now() WHERE id = $1")
        .bind(loan)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE loans SET disbursed_on = DATE '2026-12-01', disbursement_method = 'CASH', \
         disbursement_recorded_at = now() WHERE id = $1",
    )
    .bind(loan)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    loan
}

/// (due month, run holding it) of each installment, in seq order.
async fn installments(w: &World, loan: Uuid) -> Vec<(NaiveDate, Option<Uuid>)> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows = sqlx::query_as(
        "SELECT due_month, payroll_run_id FROM loan_installments WHERE loan_id = $1 ORDER BY due_month, seq",
    )
    .bind(loan)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    rows
}

async fn scalar_i64(w: &World, sql: &'static str, id: Uuid) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let value: i64 = sqlx::query_scalar(sql)
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    value
}

async fn version(w: &World, loan: Uuid) -> i64 {
    scalar_i64(
        w,
        "SELECT schedule_version::bigint FROM loans WHERE id = $1",
        loan,
    )
    .await
}

async fn audits(w: &World, action: &str, run: Uuid) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let value: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE entity_id = $1 AND action = $2",
    )
    .bind(run)
    .bind(action)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    value
}

async fn create(w: &World, text: &str) -> Result<PayrollRun, AppError> {
    let input = PayrollRunInput {
        legal_entity_id: w.entity,
        month: text.into(),
    };
    payroll::runs::create(&w.module, &caller(&w.hr), &meta(), &input).await
}

async fn calculated(w: &World, text: &str) -> Uuid {
    let run = create(w, text).await.unwrap().id;
    payroll::runs::calculate_run(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    run
}

/// E1 has a wage in every month, so each skip here confirms that it was paid outside (T-0244 S5 safeguards; the
/// refusal without it is in tests/skip_items_db.rs).
async fn skip(w: &World, who: &Principal, run: Uuid, reason: &str) -> Result<PayrollRun, AppError> {
    let input = PayrollRunSkipInput {
        reason: reason.to_owned(),
        wages_paid_outside: true,
    };
    payroll::month_order::skip(&w.module, &caller(who), &meta(), run, &input)
        .await
        .map(|skipped| skipped.run)
}

async fn unskip(w: &World, who: &Principal, run: Uuid) -> Result<PayrollRun, AppError> {
    payroll::month_order::unskip(&w.module, &caller(who), &meta(), run).await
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

/// `sql` as the api's own role on `run`: the database must refuse it (23514), at once or when the transaction ends (0176).
async fn assert_refused(w: &World, sql: &'static str, run: Uuid) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let mut done = sqlx::query(sql).bind(run).execute(&mut *tx).await;
    if done.is_ok() {
        done = sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
            .execute(&mut *tx)
            .await;
    }
    let refused = done.unwrap_err();
    assert_eq!(
        refused
            .as_database_error()
            .and_then(|e| e.code())
            .as_deref(),
        Some("23514"),
        "{sql}"
    );
    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn months_close_in_order_and_a_skipped_month_moves_the_loans_on() {
    let w = world().await;
    let loan = loan_of(&w, &[month(2027, 1), month(2027, 2), month(2027, 3)]).await;
    // q799 B1: a loan that starts after the skipped month is never moved.
    let later_loan = loan_of(&w, &[month(2027, 4), month(2027, 5)]).await;
    // The first run of the legal entity is never refused.
    let january = calculated(&w, "2027-01").await;
    assert_eq!(
        installments(&w, loan).await[0],
        (month(2027, 1), Some(january))
    );

    // January is only calculated: February waits for it.
    let error = create(&w, "2027-02").await.unwrap_err();
    assert_conflict(&error, "month", "PREVIOUS_UNCLOSED");
    assert_eq!(
        (
            error.details[1].field.as_str(),
            error.details[1].code.as_str()
        ),
        ("previous_month:2027-01", "CALCULATED")
    );

    // Only payroll.run.manage skips: hr_officer, manager and employee get 403; a reason of 10 to 300 characters.
    for who in [&w.officer, &w.manager, &w.employee] {
        let error = skip(&w, who, january, REASON).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden);
        let error = unskip(&w, who, january).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden);
    }
    let long = "x".repeat(301);
    for reason in ["  too short ", long.as_str()] {
        let error = skip(&w, &w.hr, january, reason).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::ValidationFailed);
        assert_eq!(error.details[0].field, "reason");
    }
    let error = unskip(&w, &w.hr, january).await.unwrap_err();
    assert_conflict(&error, "status", "NOT_SKIPPED");

    let skipped = skip(&w, &w.hr, january, &format!("  {REASON} "))
        .await
        .unwrap();
    assert_eq!(skipped.status, RunStatus::Skipped);
    assert_eq!(skipped.skip_reason.as_deref(), Some(REASON));
    assert!(skipped.skipped_at.is_some());
    assert_eq!(skipped.employee_count, 0);
    assert_eq!(skipped.net_total, Money::from_halalas(0));
    assert_eq!(
        scalar_i64(
            &w,
            "SELECT count(*) FROM payroll_payslips WHERE run_id = $1",
            january
        )
        .await,
        0
    );
    // January's installment moved to one month added at the end, free; the others keep their months (T-0279).
    assert_eq!(
        installments(&w, loan).await,
        vec![
            (month(2027, 2), None),
            (month(2027, 3), None),
            (month(2027, 4), None)
        ]
    );
    assert_eq!(version(&w, loan).await, 2);
    let untouched = vec![(month(2027, 4), None), (month(2027, 5), None)];
    assert_eq!(installments(&w, later_loan).await, untouched);
    assert_eq!(version(&w, later_loan).await, 1);
    assert_eq!(
        scalar_i64(
            &w,
            "SELECT count(*) FROM loan_events WHERE loan_id = $1 AND kind = 'MONTH_SKIPPED' \
             AND month = DATE '2027-01-01' AND to_month = DATE '2027-04-01'",
            loan
        )
        .await,
        1
    );
    assert_eq!(audits(&w, "payroll.run.skip", january).await, 1);
    // Skipped once: a second skip and every change are refused; the database freezes the row.
    let error = skip(&w, &w.hr, january, REASON).await.unwrap_err();
    assert_conflict(&error, "status", "RUN_NOT_OPEN");
    let error = payroll::runs::calculate_run(&w.module, &caller(&w.hr), &meta(), january)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_refused(
        &w,
        "UPDATE payroll_runs SET skip_reason = 'Another reason, written later.' WHERE id = $1",
        january,
    )
    .await;
    assert_refused(
        &w,
        "UPDATE payroll_runs SET status = 'CALCULATED', skipped_at = NULL, skip_reason = NULL WHERE id = $1",
        january,
    )
    .await;

    // February may start now, and deducts one installment: its own.
    let february = calculated(&w, "2027-02").await;
    let held: Vec<_> = installments(&w, loan)
        .await
        .into_iter()
        .filter(|(_, run)| *run == Some(february))
        .collect();
    assert_eq!(held, vec![(month(2027, 2), Some(february))]);

    // A later run exists: January can be neither taken back nor skipped again, in the service and in the database.
    let error = unskip(&w, &w.hr, january).await.unwrap_err();
    assert_conflict(&error, "month", "LATER_RUN_EXISTS");
    assert_refused(
        &w,
        "UPDATE payroll_runs SET status = 'DRAFT', skipped_at = NULL, skip_reason = NULL WHERE id = $1",
        january,
    )
    .await;

    // February goes (never sent); then the skip is taken back. The moved installments stay moved.
    payroll::run_delete::delete(&w.module, &caller(&w.hr), &meta(), february)
        .await
        .unwrap();
    let back = unskip(&w, &w.owner, january).await.unwrap();
    assert_eq!(back.status, RunStatus::Draft);
    assert_eq!((back.skipped_at, back.skip_reason), (None, None));
    assert_eq!(audits(&w, "payroll.run.unskip", january).await, 1);
    assert_eq!(installments(&w, loan).await[0], (month(2027, 2), None));
    let error = create(&w, "2027-02").await.unwrap_err();
    assert_conflict(&error, "month", "PREVIOUS_UNCLOSED");

    // q799 B1: skipping the same month again moves nothing twice: no loan has an installment in January any more.
    skip(&w, &w.hr, january, REASON).await.unwrap();
    assert_eq!(
        installments(&w, loan).await,
        vec![
            (month(2027, 2), None),
            (month(2027, 3), None),
            (month(2027, 4), None)
        ]
    );
    assert_eq!(installments(&w, later_loan).await, untouched);
    assert_eq!(version(&w, loan).await, 2);
    assert_eq!(audits(&w, "payroll.run.skip", january).await, 2);
    create(&w, "2027-02").await.unwrap();
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_new_run_never_comes_before_the_latest_month() {
    let w = world().await;
    // The first run of a legal entity may be any month.
    create(&w, "2027-03").await.unwrap();
    let error = create(&w, "2027-02").await.unwrap_err();
    assert_conflict(&error, "month", "EARLIER_THAN_LATEST");
    assert_eq!(
        (
            error.details[1].field.as_str(),
            error.details[1].code.as_str()
        ),
        ("latest_month:2027-03", "DRAFT")
    );
    let error = create(&w, "2027-03").await.unwrap_err();
    assert_conflict(&error, "month", "DUPLICATE");
    let error = create(&w, "2027-04").await.unwrap_err();
    assert_conflict(&error, "month", "PREVIOUS_UNCLOSED");
    // Nothing of the refused runs stays.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let runs: i64 = sqlx::query_scalar("SELECT count(*) FROM payroll_runs")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(runs, 1);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_run_with_entries_or_that_was_sent_is_never_skipped() {
    let w = world().await;
    let january = create(&w, "2027-01").await.unwrap().id;
    let entry = RunEntryInput {
        days: None,
        employee_id: w.person,
        kind: EntryKind::Addition,
        code: None,
        name_ar: Some("مكافأة تجريبية".into()),
        name_en: None,
        amount: Some(Money::from_halalas(10_000)),
        overtime_minutes: None,
        note: None,
        idempotency_key: None,
        consent_on: None,
        reason: None,
        payment_way: None,
    };
    payroll::runs::add_entry(&w.module, &caller(&w.hr), &meta(), january, &entry)
        .await
        .unwrap();
    let error = skip(&w, &w.hr, january, REASON).await.unwrap_err();
    assert_conflict(&error, "run", "HAS_ENTRIES");
    let skip_sql = "UPDATE payroll_runs SET status = 'SKIPPED', skip_reason = 'Synthetic reason of a skip.' \
                    WHERE id = $1";
    assert_refused(&w, skip_sql, january).await;

    // Without the entry, calculated and sent for approval: not open any more.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("DELETE FROM payroll_run_entries WHERE run_id = $1")
        .bind(january)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    payroll::runs::calculate_run(&w.module, &caller(&w.hr), &meta(), january)
        .await
        .unwrap();
    payroll::runs::review(&w.module, &caller(&w.hr), &meta(), january)
        .await
        .unwrap();
    let error = skip(&w, &w.hr, january, REASON).await.unwrap_err();
    assert_conflict(&error, "status", "RUN_NOT_OPEN");
    assert_refused(&w, skip_sql, january).await;

    // Back to CALCULATED (as a returned approval does): it was sent once, so it is kept as it is.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE payroll_runs SET status = 'CALCULATED' WHERE id = $1")
        .bind(january)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let error = skip(&w, &w.hr, january, REASON).await.unwrap_err();
    assert_conflict(&error, "status", "WAS_SENT");
    assert_refused(&w, skip_sql, january).await;
    assert_eq!(audits(&w, "payroll.run.skip", january).await, 0);
    w.db.drop_database().await;
}

#[tokio::test]
async fn another_company_never_skips_a_run() {
    let w = world().await;
    let january = create(&w, "2027-01").await.unwrap().id;
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    let error = skip(&w, &stranger, january, REASON).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = unskip(&w, &stranger, january).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    // Straight in SQL from the other company: no row is seen, none is changed.
    let mut tx = w.db.app_user().begin_tenant(&other).await.unwrap();
    let changed = sqlx::query(
        "UPDATE payroll_runs SET status = 'SKIPPED', skip_reason = 'Synthetic reason of a skip.' WHERE id = $1",
    )
    .bind(january)
    .execute(&mut *tx)
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(changed, 0);
    tx.commit().await.unwrap();
    // The owner of the run skips it; the stranger still cannot take it back.
    skip(&w, &w.owner, january, REASON).await.unwrap();
    let error = unskip(&w, &stranger, january).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    w.db.drop_database().await;
}
