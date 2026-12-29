//! T-0251 S1 against a real PostgreSQL: payroll calculation settings of the company and of one pay group (migration
//! 0114). Nothing stated = the built-in values; a pay group follows the company default unless it states its own;
//! a run takes the values of its group when it is opened and keeps them, so a change made while a month is open
//! does not alter that month and a closed month keeps its values; only offered values pass the API; every change is
//! audited; the database keeps the values of a run. Values the API does not offer yet are stated here by SQL, as
//! the calculation already follows whatever a run carries. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use kernel::{AppError, ErrorCode, FakeClock, TenantContext};
use payroll::Payroll;
use payroll::calc::{DayBasis, DayRules, Proration};
use payroll::calculation_settings::{self, CalculationSettings, CalculationSettingsInput};
use payroll::pay_groups::{PayGroupInput, PayGroupMemberInput, PayGroupRunInput};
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

struct World {
    db: TestDb,
    tenant: TenantContext,
    module: Payroll,
    hr: Principal,
    officer: Principal,
    entity: Uuid,
    /// E1 (6,000.00 SAR), hired in 2020, in the default group.
    old_hand: Uuid,
    /// J1 and J2 (6,000.00 SAR each), both hired on 16 January 2027: 16 employed days of 31.
    joiners: [Uuid; 2],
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

/// 11 April 2027: January to March 2027 are over, and nobody has a punch.
async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let officer =
        member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrOfficer).await;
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
    for (code, hired) in [
        ("E1", "2020-01-01"),
        ("J1", "2027-01-16"),
        ("J2", "2027-01-16"),
    ] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', $3::date, $4) \
             RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(hired)
        .bind(entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
             housing_allowance) VALUES ($1, $2, 'INDEFINITE', $3::date, 48, 600000, 0)",
        )
        .bind(t)
        .bind(id)
        .bind(hired)
        .execute(&mut *tx)
        .await
        .unwrap();
        people.push(id);
    }
    tx.commit().await.unwrap();
    let module = Payroll::new(
        db.app_user().clone(),
        Arc::new(FakeClock::new(
            Utc.with_ymd_and_hms(2027, 4, 11, 9, 0, 0).unwrap(),
        )),
        Arc::new(leave::calendar::LeaveCalendar),
        None,
    );
    World {
        db,
        tenant,
        module,
        hr,
        officer,
        entity,
        old_hand: people[0],
        joiners: [people[1], people[2]],
    }
}

async fn group(w: &World, name: &str) -> Uuid {
    payroll::pay_groups::create(
        &w.module,
        &caller(&w.hr),
        &meta(),
        &PayGroupInput {
            legal_entity_id: w.entity,
            name_ar: name.into(),
            name_en: None,
        },
    )
    .await
    .unwrap()
    .id
}

async fn place(w: &World, group: Uuid, employee: Uuid, from: &str) {
    payroll::pay_groups::place(
        &w.module,
        &caller(&w.hr),
        &meta(),
        group,
        &PayGroupMemberInput {
            employee_id: employee,
            from_month: from.into(),
        },
    )
    .await
    .unwrap();
}

/// A live run of the default group.
async fn default_run(w: &World, month: &str) -> PayrollRun {
    payroll::runs::create(
        &w.module,
        &caller(&w.hr),
        &meta(),
        &PayrollRunInput {
            legal_entity_id: w.entity,
            month: month.into(),
        },
    )
    .await
    .unwrap()
}

async fn group_run(w: &World, group: Uuid, month: &str) -> PayrollRun {
    payroll::pay_groups::create_run(
        &w.module,
        &caller(&w.hr),
        &meta(),
        group,
        &PayGroupRunInput {
            month: month.into(),
            is_trial: false,
        },
    )
    .await
    .unwrap()
}

async fn calculate(w: &World, run: Uuid) -> PayrollRun {
    payroll::runs::calculate_run(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap()
}

/// Calculated, sent, approved as the decision job does it, then locked.
async fn close(w: &World, run: Uuid) -> PayrollRun {
    calculate(w, run).await;
    payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE payroll_runs SET status = 'APPROVED', approved_at = now() WHERE id = $1")
        .bind(run)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    payroll::runs::lock(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap()
}

/// The gross pay of the employee's payslip in the run, in halalas.
async fn gross(w: &World, run: Uuid, employee: Uuid) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let gross: i64 = sqlx::query_scalar(
        "SELECT gross_amount FROM payroll_payslips WHERE run_id = $1 AND employee_id = $2",
    )
    .bind(run)
    .bind(employee)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    gross
}

/// The amount of the payslip line `code` of the employee in the run, in halalas.
async fn line(w: &World, run: Uuid, employee: Uuid, code: &str) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let amount: i64 = sqlx::query_scalar(
        "SELECT (l->>'amount')::bigint FROM payroll_payslips p, jsonb_array_elements(p.lines::jsonb) AS l \
         WHERE p.run_id = $1 AND p.employee_id = $2 AND l->>'code' = $3",
    )
    .bind(run)
    .bind(employee)
    .bind(code)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    amount
}

/// States values by SQL, as the runtime role of the API writes them: also those the API does not offer yet.
async fn state(
    w: &World,
    pay_group: Option<Uuid>,
    day_basis: Option<DayBasis>,
    proration: Option<Proration>,
) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_calculation_settings (tenant_id, pay_group_id, day_basis, proration) \
         VALUES ($1, $2, $3, $4) \
         ON CONFLICT ON CONSTRAINT payroll_calculation_settings_scope \
         DO UPDATE SET day_basis = EXCLUDED.day_basis, proration = EXCLUDED.proration",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(pay_group)
    .bind(day_basis.map(DayBasis::as_db))
    .bind(proration.map(Proration::as_db))
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn settings(w: &World, pay_group: Option<Uuid>) -> CalculationSettings {
    calculation_settings::get(&w.module, &caller(&w.hr), pay_group)
        .await
        .unwrap()
}

async fn set(
    w: &World,
    by: &Principal,
    pay_group: Option<Uuid>,
    day_basis: Option<DayBasis>,
    proration: Option<Proration>,
) -> Result<CalculationSettings, AppError> {
    calculation_settings::set(
        &w.module,
        &caller(by),
        &meta(),
        pay_group,
        &CalculationSettingsInput {
            day_basis,
            proration,
        },
    )
    .await
}

/// (old day basis, new day basis, old proration, new proration, pay group of the settings row the audit row is
/// about) of every audited change, oldest first. The audit keeps the changed values only.
type Audited = (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

async fn audited(w: &World) -> Vec<Audited> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows: Vec<Audited> = sqlx::query_as(
        "SELECT before_data->>'day_basis', after_data->>'day_basis', before_data->>'proration', \
                after_data->>'proration', \
                (SELECT s.pay_group_id::text FROM payroll_calculation_settings s WHERE s.id = audit_events.entity_id) \
         FROM audit_events WHERE action = 'payroll.calculation_setting.update' ORDER BY occurred_at",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    rows
}

fn refused(error: &AppError, code: ErrorCode, field: &str, detail: &str) {
    assert_eq!(error.code, code, "{error:?}");
    assert_eq!(
        (
            error.details[0].field.as_str(),
            error.details[0].code.as_str()
        ),
        (field, detail),
        "{error:?}"
    );
}

const BUILT_IN: DayRules = DayRules {
    day_basis: DayBasis::Days30,
    proration: Proration::CalendarDays,
};

#[tokio::test]
async fn settings_are_built_in_until_stated_and_a_group_follows_the_company() {
    let w = world().await;
    let branch = group(&w, "مجموعة الفرع").await;

    // Nobody states anything: the built-in values, marked as inherited, for the company and for a group.
    let company = settings(&w, None).await;
    assert_eq!(company.pay_group_id, None);
    assert_eq!(
        (company.day_basis, company.proration),
        (BUILT_IN.day_basis, BUILT_IN.proration)
    );
    assert!(company.day_basis_inherited && company.proration_inherited);
    assert_eq!(company.offered_day_bases, [DayBasis::Days30]);
    assert_eq!(company.offered_prorations, [Proration::CalendarDays]);
    let of_group = settings(&w, Some(branch)).await;
    assert_eq!(of_group.pay_group_id, Some(branch));
    assert!(of_group.day_basis_inherited && of_group.proration_inherited);
    assert!(audited(&w).await.is_empty());

    // The company states one value: audited once with the old and the new value; the same again changes nothing.
    let stated = set(&w, &w.hr, None, Some(DayBasis::Days30), None)
        .await
        .unwrap();
    assert!(!stated.day_basis_inherited && stated.proration_inherited);
    set(&w, &w.hr, None, Some(DayBasis::Days30), None)
        .await
        .unwrap();
    let days_30 = Some("DAYS_30".to_owned());
    assert_eq!(
        audited(&w).await,
        [(None, days_30.clone(), None, None, None)]
    );
    // The group still states nothing: it follows the company.
    let of_group = settings(&w, Some(branch)).await;
    assert_eq!(of_group.day_basis, DayBasis::Days30);
    assert!(of_group.day_basis_inherited);

    // The group states its own proration, then takes it back: its row stays, both changes are audited.
    let own = set(&w, &w.hr, Some(branch), None, Some(Proration::CalendarDays))
        .await
        .unwrap();
    assert!(own.day_basis_inherited && !own.proration_inherited);
    assert_eq!(own.pay_group_id, Some(branch));
    let back = set(&w, &w.hr, Some(branch), None, None).await.unwrap();
    assert!(back.day_basis_inherited && back.proration_inherited);
    let calendar = Some("CALENDAR_DAYS".to_owned());
    let of_branch = Some(branch.to_string());
    assert_eq!(
        audited(&w).await[1..],
        [
            (None, None, None, calendar.clone(), of_branch.clone()),
            (None, None, calendar, None, of_branch),
        ]
    );
    // The company's own answer did not move.
    assert!(!settings(&w, None).await.day_basis_inherited);

    // Values that are not offered yet are refused, and nothing is written.
    let basis = set(&w, &w.hr, None, Some(DayBasis::CalendarDays), None)
        .await
        .unwrap_err();
    refused(
        &basis,
        ErrorCode::ValidationFailed,
        "day_basis",
        "NOT_OFFERED",
    );
    let by_the_day = set(&w, &w.hr, Some(branch), None, Some(Proration::DayBasis))
        .await
        .unwrap_err();
    refused(
        &by_the_day,
        ErrorCode::ValidationFailed,
        "proration",
        "NOT_OFFERED",
    );
    assert_eq!(audited(&w).await.len(), 3);

    // An unknown pay group, to read and to change.
    let nobody = Uuid::from_u128(404);
    let unknown = calculation_settings::get(&w.module, &caller(&w.hr), Some(nobody))
        .await
        .unwrap_err();
    assert_eq!(unknown.code, ErrorCode::NotFound);
    let unknown = set(&w, &w.hr, Some(nobody), None, None).await.unwrap_err();
    assert_eq!(unknown.code, ErrorCode::NotFound);

    // Rights: the officer reads (payroll.run.read) and may not change (payroll.component.manage).
    let read = calculation_settings::get(&w.module, &caller(&w.officer), Some(branch))
        .await
        .unwrap();
    assert_eq!(read.pay_group_id, Some(branch));
    let denied = set(&w, &w.officer, None, None, None).await.unwrap_err();
    assert_eq!(denied.code, ErrorCode::Forbidden);
    let denied = set(&w, &w.officer, Some(branch), Some(DayBasis::Days30), None)
        .await
        .unwrap_err();
    assert_eq!(denied.code, ErrorCode::Forbidden);
    assert_eq!(audited(&w).await.len(), 3);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_run_takes_the_settings_of_its_group_when_opened_and_keeps_them() {
    let w = world().await;
    let [j1, j2] = w.joiners;
    let branch = group(&w, "مجموعة الفرع").await;
    place(&w, branch, j2, "2027-01").await;
    // The branch pays a month worked in part by the day (30 days); the company states nothing.
    state(&w, Some(branch), None, Some(Proration::DayBasis)).await;
    let by_the_day = DayRules {
        day_basis: DayBasis::Days30,
        proration: Proration::DayBasis,
    };

    // January 2027 (31 days), both joined on the 16th: 16 employed days.
    let main = default_run(&w, "2027-01").await;
    let other = group_run(&w, branch, "2027-01").await;
    assert_eq!(main.day_rules, BUILT_IN);
    assert_eq!(other.day_rules, by_the_day);
    assert_eq!(calculate(&w, main.id).await.day_rules, BUILT_IN);
    calculate(&w, other.id).await;
    // The default group, by the days of the month: 6 000 × 16 / 31 = 3 096.77.
    assert_eq!(gross(&w, main.id, j1).await, 309_677);
    // The branch only, by the day: 6 000 × 16 / 30 = 3 200.00.
    assert_eq!(gross(&w, other.id, j2).await, 320_000);
    // Somebody employed the whole month is paid in full either way.
    assert_eq!(gross(&w, main.id, w.old_hand).await, 600_000);

    // A change while January is open: the company takes the days of the month as its day basis, and the branch
    // goes back to the proration by those days.
    state(&w, None, Some(DayBasis::CalendarDays), None).await;
    state(&w, Some(branch), None, Some(Proration::CalendarDays)).await;
    let company = settings(&w, None).await;
    assert_eq!(company.day_basis, DayBasis::CalendarDays);
    assert!(!company.day_basis_inherited && company.proration_inherited);
    let of_branch = settings(&w, Some(branch)).await;
    assert_eq!(of_branch.day_basis, DayBasis::CalendarDays);
    assert!(of_branch.day_basis_inherited && !of_branch.proration_inherited);
    // The open month is not altered, calculated again or not.
    assert_eq!(calculate(&w, main.id).await.day_rules, BUILT_IN);
    assert_eq!(calculate(&w, other.id).await.day_rules, by_the_day);
    assert_eq!(gross(&w, main.id, j1).await, 309_677);
    assert_eq!(gross(&w, other.id, j2).await, 320_000);

    // Both close with the values they were opened with.
    let closed = close(&w, main.id).await;
    assert_eq!(closed.status, RunStatus::Locked);
    assert_eq!(closed.day_rules, BUILT_IN);
    assert_eq!(close(&w, other.id).await.day_rules, by_the_day);

    // February 2027 (28 days) opens with the new values: the group follows the company's day basis.
    let by_calendar = DayRules {
        day_basis: DayBasis::CalendarDays,
        proration: Proration::CalendarDays,
    };
    let february = default_run(&w, "2027-02").await;
    assert_eq!(february.day_rules, by_calendar);
    assert_eq!(
        group_run(&w, branch, "2027-02").await.day_rules,
        by_calendar
    );
    // One day taken off by hand costs the wage of a day of 28: 6 000 / 28 = 214.29 (it was 200.00 with 30 days).
    payroll::runs::add_entry(
        &w.module,
        &caller(&w.hr),
        &meta(),
        february.id,
        &RunEntryInput {
            employee_id: w.old_hand,
            kind: EntryKind::Deduction,
            code: None,
            name_ar: None,
            name_en: None,
            amount: None,
            overtime_minutes: None,
            days: Some(1),
            note: Some("synthetic".to_owned()),
            idempotency_key: None,
            consent_on: None,
            reason: None,
        },
    )
    .await
    .unwrap();
    calculate(&w, february.id).await;
    assert_eq!(
        line(&w, february.id, w.old_hand, "WORK_DAYS_DEDUCTED").await,
        21_429
    );
    assert_eq!(gross(&w, february.id, w.old_hand).await, 600_000);
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_database_keeps_the_settings_of_a_run_and_one_row_per_scope() {
    let w = world().await;
    let run = default_run(&w, "2027-01").await;
    let code = |error: sqlx::Error| {
        error
            .as_database_error()
            .and_then(|e| e.code())
            .map(|code| code.into_owned())
    };

    // No runtime role may write the values of a run.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let denied = sqlx::query("UPDATE payroll_runs SET day_basis = 'CALENDAR_DAYS' WHERE id = $1")
        .bind(run.id)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(code(denied).as_deref(), Some("42501"));
    tx.rollback().await.unwrap();

    // Nor does the owner of the table change them.
    for statement in [
        "UPDATE payroll_runs SET day_basis = 'CALENDAR_DAYS' WHERE id = $1",
        "UPDATE payroll_runs SET proration = 'DAY_BASIS' WHERE id = $1",
    ] {
        let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
            .await
            .unwrap();
        let kept = sqlx::query(statement)
            .bind(run.id)
            .execute(&mut *tx)
            .await
            .unwrap_err();
        assert_eq!(code(kept).as_deref(), Some("23514"));
        tx.rollback().await.unwrap();
    }

    // A writer that names the values gets those of the settings all the same.
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let taken: (String, String) = sqlx::query_as(
        "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end, day_basis, proration) \
         VALUES ($1, $2, DATE '2031-01-01', DATE '2031-01-31', 'CALENDAR_DAYS', 'DAY_BASIS') \
         RETURNING day_basis, proration",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(taken, ("DAYS_30".to_owned(), "CALENDAR_DAYS".to_owned()));
    tx.rollback().await.unwrap();

    // One row per scope, the company's too; only known values.
    state(&w, None, Some(DayBasis::Days30), None).await;
    for (statement, sqlstate) in [
        (
            "INSERT INTO payroll_calculation_settings (tenant_id, day_basis) VALUES ($1, 'DAYS_30')",
            "23505",
        ),
        (
            "UPDATE payroll_calculation_settings SET day_basis = 'WORKING_DAYS' WHERE tenant_id = $1",
            "23514",
        ),
        (
            "UPDATE payroll_calculation_settings SET proration = 'DAYS_30' WHERE tenant_id = $1",
            "23514",
        ),
    ] {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let refused = sqlx::query(statement)
            .bind(w.tenant.tenant_id.as_uuid())
            .execute(&mut *tx)
            .await
            .unwrap_err();
        assert_eq!(code(refused).as_deref(), Some(sqlstate), "{statement}");
        tx.rollback().await.unwrap();
    }
    w.db.drop_database().await;
}
