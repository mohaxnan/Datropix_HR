//! T-0251 S1 against a real PostgreSQL: payroll calculation settings of the company and of one pay group (migration
//! 0114). Nothing stated = the built-in values; a pay group follows the company default unless it states its own;
//! a run takes the values of its group when it is opened; until it is sent, the day basis and the part month follow a later change
//! (T-0286), and a sent or closed month keeps its values; only offered values pass the API; every change is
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
use payroll::calc::{
    DayBasis, DayRules, JoinerDifference, PaidLeaveDifference, Proration, SalaryChangeInMonth,
    WorkedDays,
};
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
            expected_pay_group_id: None,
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
            ..CalculationSettingsInput::default()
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
    joiner_difference: JoinerDifference::InPay,
    paid_leave_difference: PaidLeaveDifference::InPay,
    salary_change_in_month: SalaryChangeInMonth::WholeMonth,
    worked_days: WorkedDays::CALENDAR,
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
    assert_eq!(
        company.offered_day_bases,
        [
            DayBasis::Days30,
            DayBasis::CalendarDays,
            DayBasis::Days24,
            DayBasis::Days26
        ]
    );
    assert_eq!((company.version, company.open_runs.len()), (0, 0));
    assert_eq!(
        company.offered_prorations,
        [Proration::CalendarDays, Proration::ByParts]
    );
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
async fn a_run_takes_the_settings_of_its_group_until_it_is_sent_and_then_keeps_them() {
    let w = world().await;
    let [j1, j2] = w.joiners;
    let branch = group(&w, "مجموعة الفرع").await;
    place(&w, branch, j2, "2027-01").await;
    // The branch pays a month worked in part by the day (30 days); the company states nothing.
    state(&w, Some(branch), None, Some(Proration::DayBasis)).await;
    let by_the_day = DayRules {
        day_basis: DayBasis::Days30,
        proration: Proration::DayBasis,
        ..BUILT_IN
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
    // The open month takes them at its next calculation (T-0286), and closes with them.
    let by_calendar = DayRules {
        day_basis: DayBasis::CalendarDays,
        proration: Proration::CalendarDays,
        ..BUILT_IN
    };
    assert_eq!(calculate(&w, main.id).await.day_rules, by_calendar);
    assert_eq!(calculate(&w, other.id).await.day_rules, by_calendar);
    assert_eq!(gross(&w, main.id, j1).await, 309_677);
    assert_eq!(gross(&w, other.id, j2).await, 309_677);
    let closed = close(&w, main.id).await;
    assert_eq!(closed.status, RunStatus::Locked);
    assert_eq!(close(&w, other.id).await.day_rules, by_calendar);

    // February 2027 (28 days) opens with the same: the group follows the company's day basis.
    let february = default_run(&w, "2027-02").await;
    assert_eq!(february.day_rules, by_calendar);
    assert_eq!(
        group_run(&w, branch, "2027-02").await.day_rules,
        by_calendar
    );
    // One day taken off by hand would be 6 000 / 28 = 214.29; it never costs more than 1 / 30 = 200.00 (T-0286).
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
            payment_way: None,
        },
    )
    .await
    .unwrap();
    calculate(&w, february.id).await;
    assert_eq!(
        line(&w, february.id, w.old_hand, "WORK_DAYS_DEDUCTED").await,
        20_000
    );
    assert_eq!(gross(&w, february.id, w.old_hand).await, 600_000);
    w.db.drop_database().await;
}

/// T-0286: a change of the day basis reaches the runs that were never sent and no other: a calculated one is marked, one that was not
/// calculated has it at once, a sent one and a locked one keep theirs. The page names the
/// runs before, and a change that did not see the last one is refused.
#[tokio::test]
async fn a_change_of_the_day_basis_reaches_the_runs_that_were_never_sent() {
    let w = world().await;
    let branch = group(&w, "مجموعة الفرع").await;
    place(&w, branch, w.joiners[1], "2027-01").await;
    let january = default_run(&w, "2027-01").await;
    close(&w, january.id).await;
    let february = default_run(&w, "2027-02").await;
    calculate(&w, february.id).await;
    let of_branch = group_run(&w, branch, "2027-01").await;
    let named = |settings: &CalculationSettings| -> Vec<(Uuid, RunStatus, bool)> {
        let runs = settings.open_runs.iter();
        runs.map(|run| (run.run_id, run.status, run.follows_day_basis))
            .collect()
    };
    let company = settings(&w, None).await;
    assert_eq!(
        named(&company),
        [
            (february.id, RunStatus::Calculated, true),
            (of_branch.id, RunStatus::Draft, true),
        ]
    );
    assert_eq!(company.open_runs[0].month, "2027-02");

    let change = async |basis: DayBasis, read: Option<i32>| {
        let input = CalculationSettingsInput {
            day_basis: Some(basis),
            expected_version: read,
            ..CalculationSettingsInput::default()
        };
        calculation_settings::set(&w.module, &caller(&w.hr), &meta(), None, &input).await
    };
    let first = change(DayBasis::Days24, Some(0)).await.unwrap();
    assert_eq!((first.day_basis, first.version), (DayBasis::Days24, 1));
    let run = async |id: Uuid| {
        payroll::runs::get(&w.module, &caller(&w.hr), id)
            .await
            .unwrap()
    };
    let marked = run(february.id).await;
    assert!(marked.needs_recalculation);
    assert_eq!(
        marked.day_rules, BUILT_IN,
        "what its payslips were priced with"
    );
    // Marked, it is not sent before it is calculated again.
    let sent = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), february.id).await;
    assert_eq!(sent.unwrap_err().code, ErrorCode::Conflict);
    let draft = run(of_branch.id).await;
    assert!(!draft.needs_recalculation);
    assert_eq!(draft.day_rules.day_basis, DayBasis::Days24);
    assert_eq!(run(january.id).await.day_rules, BUILT_IN);
    let again = calculate(&w, february.id).await;
    assert!(!again.needs_recalculation);
    assert_eq!(again.day_rules.day_basis, DayBasis::Days24);

    // Somebody else changed it since.
    let stale = change(DayBasis::Days26, Some(0)).await.unwrap_err();
    refused(
        &stale,
        ErrorCode::Conflict,
        "expected_version",
        "STALE_VERSION",
    );
    // A group that states its own is not reached by the company.
    set(&w, &w.hr, Some(branch), Some(DayBasis::Days30), None)
        .await
        .unwrap();
    assert_eq!(run(of_branch.id).await.day_rules, BUILT_IN);
    let second = change(DayBasis::Days26, Some(1)).await.unwrap();
    assert_eq!(second.version, 2);
    assert_eq!(run(of_branch.id).await.day_rules, BUILT_IN);
    assert!(run(february.id).await.needs_recalculation);
    assert_eq!(
        named(&second),
        [
            (february.id, RunStatus::Calculated, true),
            (of_branch.id, RunStatus::Draft, false),
        ]
    );

    // Sent: it keeps what it was sent with.
    calculate(&w, february.id).await;
    payroll::runs::review(&w.module, &caller(&w.hr), &meta(), february.id)
        .await
        .unwrap();
    change(DayBasis::CalendarDays, None).await.unwrap();
    let sent = run(february.id).await;
    assert!(!sent.needs_recalculation);
    assert_eq!(sent.day_rules.day_basis, DayBasis::Days26);

    // q1100-2: it comes back. The change made while it was sent reaches it now.
    approvals::requests::cancel(
        &w.module.attendance.approvals,
        &caller(&w.hr),
        &meta(),
        sent.approval_request_id.unwrap(),
        &approvals::requests::CancelInput { comment: None },
    )
    .await
    .unwrap();
    decisions_applied(&w).await;
    let back = run(february.id).await;
    assert_eq!(back.status, RunStatus::Calculated);
    assert!(back.needs_recalculation);
    assert_eq!(back.day_rules.day_basis, DayBasis::Days26);
    let error = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), february.id).await;
    assert_eq!(error.unwrap_err().code, ErrorCode::Conflict);
    let again = calculate(&w, february.id).await;
    assert!(!again.needs_recalculation);
    assert_eq!(again.day_rules.day_basis, DayBasis::CalendarDays);
    w.db.drop_database().await;
}

/// T-0286: January was locked with the built-in rules. Opened again it keeps them, whatever the company chose since. (No later month
/// was ever sent: that keeps it locked.)
#[tokio::test]
async fn a_locked_run_opened_again_keeps_the_rules_it_was_locked_with() {
    let w = world().await;
    let january = default_run(&w, "2027-01").await;
    close(&w, january.id).await;
    set(&w, &w.hr, None, Some(DayBasis::Days24), None)
        .await
        .unwrap();
    let owner = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::Owner,
    )
    .await;
    let input = payroll::reopen::PayrollRunReopenInput {
        reason: "Synthetic reopen reason".into(),
        expected_reopen_count: 0,
        acknowledge_bank_file: false,
    };
    payroll::reopen::reopen(&w.module, &caller(&owner), &meta(), january.id, &input)
        .await
        .unwrap();
    assert_eq!(calculate(&w, january.id).await.day_rules, BUILT_IN);
    set(&w, &w.hr, None, Some(DayBasis::CalendarDays), None)
        .await
        .unwrap();
    let opened = payroll::runs::get(&w.module, &caller(&w.hr), january.id)
        .await
        .unwrap();
    assert!(!opened.needs_recalculation);
    assert_eq!(opened.day_rules, BUILT_IN);
    w.db.drop_database().await;
}

/// q1134-4: the worked days alone change, with the same proration: a calculated run is marked and is not sent before it is calculated
/// again, a sent one keeps what it was sent with.
#[tokio::test]
async fn a_change_of_the_worked_days_alone_reaches_the_run_until_it_is_sent() {
    let w = world().await;
    let change = async |days: WorkedDays| {
        let input = CalculationSettingsInput {
            proration: Some(Proration::ByParts),
            worked_days: Some(days),
            ..CalculationSettingsInput::default()
        };
        calculation_settings::set(&w.module, &caller(&w.hr), &meta(), None, &input)
            .await
            .unwrap()
    };
    change(WorkedDays::CALENDAR).await;
    let id = default_run(&w, "2027-01").await.id;
    let run = async || {
        payroll::runs::get(&w.module, &caller(&w.hr), id)
            .await
            .unwrap()
    };
    let calculated = calculate(&w, id).await;
    assert_eq!(calculated.day_rules.worked_days, WorkedDays::CALENDAR);
    assert_eq!(gross(&w, id, w.joiners[0]).await, 320_000);

    change(WorkedDays::fixed(30)).await;
    let marked = run().await;
    assert!(marked.needs_recalculation);
    assert_eq!(marked.day_rules.worked_days, WorkedDays::CALENDAR);
    let sent = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), id).await;
    assert_eq!(sent.unwrap_err().code, ErrorCode::Conflict);
    let again = calculate(&w, id).await;
    assert!(!again.needs_recalculation);
    assert_eq!(again.day_rules.worked_days, WorkedDays::fixed(30));
    assert_eq!(gross(&w, id, w.joiners[0]).await, 309_677);

    payroll::runs::review(&w.module, &caller(&w.hr), &meta(), id)
        .await
        .unwrap();
    change(WorkedDays::CALENDAR).await;
    let sent = run().await;
    assert!(!sent.needs_recalculation);
    assert_eq!(sent.day_rules.worked_days, WorkedDays::fixed(30));
    assert_eq!(gross(&w, id, w.joiners[0]).await, 309_677);
    w.db.drop_database().await;
}

/// The job that follows a decided request, as the worker runs it, until the queue is empty.
async fn decisions_applied(w: &World) {
    let job = payroll::decision::DECISION_JOB;
    let mut registry = jobs::Registry::new();
    registry
        .register_job(
            job.clone(),
            payroll::decision::DecisionHandler,
            jobs::JobOptions::default(),
        )
        .unwrap();
    registry
        .subscribe(approvals::REQUEST_CANCELLED, job, jobs::Retry::UpTo(3))
        .unwrap();
    let config = jobs::WorkerConfig::new("calculation-settings-test");
    let worker = jobs::Worker::new(w.db.app_worker().clone(), registry, config).unwrap();
    for _ in 0..20 {
        if worker.run_once().await.unwrap() == 0 {
            return;
        }
    }
    panic!("the queue did not drain");
}

/// T-0287: the worked days follow the proration of their scope into the run, and are raised to the calendar; a day basis of 24 or 26
/// days is refused beside them, whichever of the two comes second and in whichever scope.
#[tokio::test]
async fn a_part_month_by_parts_reaches_the_run_and_is_refused_with_24_or_26_days() {
    let w = world().await;
    let branch = group(&w, "مجموعة الفرع").await;
    place(&w, branch, w.joiners[1], "2027-01").await;
    let by_parts = |worked_days, day_basis| CalculationSettingsInput {
        day_basis,
        proration: Some(Proration::ByParts),
        worked_days,
        ..CalculationSettingsInput::default()
    };
    let change = async |scope: Option<Uuid>, input: CalculationSettingsInput| {
        calculation_settings::set(&w.module, &caller(&w.hr), &meta(), scope, &input).await
    };
    let of_30 = Some(WorkedDays::fixed(30));
    let main = default_run(&w, "2027-01").await;
    let other = group_run(&w, branch, "2027-01").await;
    calculate(&w, main.id).await;
    change(None, by_parts(of_30, None)).await.unwrap();
    change(Some(branch), by_parts(None, None)).await.unwrap();
    let company = settings(&w, None).await;
    assert_eq!(company.worked_days, WorkedDays::fixed(30));
    let of_branch = settings(&w, Some(branch)).await;
    assert_eq!(of_branch.worked_days, WorkedDays::CALENDAR);
    // 30 - 15 = 15 days at 200.00 are less than 16 / 31, so he gets 3 096.77; by the calendar 16 days at 200.00 are 3 200.00.
    let main = calculate(&w, main.id).await;
    assert_eq!(main.day_rules.worked_days, WorkedDays::fixed(30));
    assert_eq!(gross(&w, main.id, w.joiners[0]).await, 309_677);
    calculate(&w, other.id).await;
    assert_eq!(gross(&w, other.id, w.joiners[1]).await, 320_000);

    let company = settings(&w, None).await;
    for (scope, input) in [
        (None, by_parts(of_30, Some(DayBasis::Days24))),
        // The branch follows the basis of the company and keeps its own part month.
        (
            None,
            CalculationSettingsInput {
                day_basis: Some(DayBasis::Days26),
                ..CalculationSettingsInput::default()
            },
        ),
        (Some(branch), by_parts(None, Some(DayBasis::Days26))),
    ] {
        let error = change(scope, input).await.unwrap_err();
        refused(
            &error,
            ErrorCode::ValidationFailed,
            "proration",
            "PAIR_NOT_OFFERED",
        );
    }
    assert_eq!(settings(&w, None).await, company, "nothing was saved");
    w.db.drop_database().await;
}

/// q0165-1: the company takes 24 days while a group takes its part month by parts. Each is allowed alone, and the second one is refused
/// also when neither had been saved as the other began.
#[tokio::test]
async fn two_changes_at_once_never_leave_a_pair_that_is_not_offered() {
    let w = world().await;
    let branch = group(&w, "مجموعة الفرع").await;
    for _ in 0..5 {
        let of_24 = CalculationSettingsInput {
            day_basis: Some(DayBasis::Days24),
            ..CalculationSettingsInput::default()
        };
        let by_parts = CalculationSettingsInput {
            proration: Some(Proration::ByParts),
            ..CalculationSettingsInput::default()
        };
        let none = CalculationSettingsInput::default();
        let change = async |scope: Option<Uuid>, input: &CalculationSettingsInput| {
            calculation_settings::set(&w.module, &caller(&w.hr), &meta(), scope, input).await
        };
        let (company, of_branch) =
            tokio::join!(change(None, &of_24), change(Some(branch), &by_parts));
        assert_ne!(company.is_ok(), of_branch.is_ok(), "one of the two");
        let error = company.err().or(of_branch.err()).unwrap();
        refused(
            &error,
            ErrorCode::ValidationFailed,
            "proration",
            "PAIR_NOT_OFFERED",
        );
        change(None, &none).await.unwrap();
        change(Some(branch), &none).await.unwrap();
    }
    w.db.drop_database().await;
}

/// T-0286, acceptance: all days of a month absent never cost more than the month, whatever it is divided by, and the day is held to
/// 1 / 30.
#[tokio::test]
async fn a_month_of_absence_never_costs_more_than_the_month() {
    let w = world().await;
    for basis in [DayBasis::CalendarDays, DayBasis::Days24, DayBasis::Days26] {
        state(&w, None, Some(basis), None).await;
        let run = match sqlx_open_run(&w).await {
            Some(run) => run,
            None => default_run(&w, "2027-01").await.id,
        };
        calculate(&w, run).await;
        for entry in [1, 31] {
            let added = days_off(&w, run, entry).await;
            calculate(&w, run).await;
            let taken = line(&w, run, w.old_hand, "WORK_DAYS_DEDUCTED").await;
            let one = match basis {
                DayBasis::CalendarDays => 19_355,
                _ => 20_000,
            };
            assert_eq!(taken, if entry == 1 { one } else { 600_000 }, "{basis:?}");
            remove(&w, run, added).await;
        }
    }
    w.db.drop_database().await;
}

/// The open run of January, if there is one.
async fn sqlx_open_run(w: &World) -> Option<Uuid> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let run = sqlx::query_scalar("SELECT id FROM payroll_runs WHERE status <> 'LOCKED'")
        .fetch_optional(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    run
}

/// Days taken off by hand: the entry and its version.
async fn days_off(w: &World, run: Uuid, days: i32) -> (Uuid, i32) {
    let input = RunEntryInput {
        employee_id: w.old_hand,
        kind: EntryKind::Deduction,
        code: None,
        name_ar: None,
        name_en: None,
        amount: None,
        overtime_minutes: None,
        days: Some(days),
        note: Some("synthetic".to_owned()),
        idempotency_key: None,
        consent_on: None,
        reason: None,
        payment_way: None,
    };
    let entry = payroll::runs::add_entry(&w.module, &caller(&w.hr), &meta(), run, &input)
        .await
        .unwrap();
    (entry.id, entry.version)
}

async fn remove(w: &World, run: Uuid, (entry, version): (Uuid, i32)) {
    payroll::runs::delete_entry(&w.module, &caller(&w.hr), &meta(), run, entry, version)
        .await
        .unwrap();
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

    // No runtime role may write the values of a run but the two that follow the choice until it is sent (T-0286).
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let denied =
        sqlx::query("UPDATE payroll_runs SET joiner_difference = 'OWN_LINES' WHERE id = $1")
            .bind(run.id)
            .execute(&mut *tx)
            .await
            .unwrap_err();
    assert_eq!(code(denied).as_deref(), Some("42501"));
    tx.rollback().await.unwrap();

    // Nor does the owner of the table change them; the two only while the run was never sent.
    calculate(&w, run.id).await;
    payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run.id)
        .await
        .unwrap();
    for statement in [
        "UPDATE payroll_runs SET day_basis = 'CALENDAR_DAYS' WHERE id = $1",
        "UPDATE payroll_runs SET proration = 'DAY_BASIS' WHERE id = $1",
        "UPDATE payroll_runs SET joiner_difference = 'OWN_LINES' WHERE id = $1",
        "UPDATE payroll_runs SET paid_leave_difference = 'OWN_LINES' WHERE id = $1",
        "UPDATE payroll_runs SET salary_change_in_month = 'FROM_ITS_DAY' WHERE id = $1",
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
    let taken: (String, String, String, String) = sqlx::query_as(
        "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end, day_basis, proration, \
           joiner_difference, paid_leave_difference) \
         VALUES ($1, $2, DATE '2031-01-01', DATE '2031-01-31', 'CALENDAR_DAYS', 'DAY_BASIS', 'OWN_LINES', 'OWN_LINES') \
         RETURNING day_basis, proration, joiner_difference, paid_leave_difference",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let built_in = ("DAYS_30", "CALENDAR_DAYS", "IN_PAY", "IN_PAY");
    assert_eq!((&*taken.0, &*taken.1, &*taken.2, &*taken.3), built_in);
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
        (
            "UPDATE payroll_calculation_settings SET joiner_difference = 'HIDDEN' WHERE tenant_id = $1",
            "23514",
        ),
        (
            "UPDATE payroll_calculation_settings SET paid_leave_difference = 'HIDDEN' WHERE tenant_id = $1",
            "23514",
        ),
        (
            "UPDATE payroll_calculation_settings SET salary_change_in_month = 'DAYS' WHERE tenant_id = $1",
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

/// 6 000.00 basic, 1 500.00 housing and 400.00 transport for one of the joiners.
async fn full_pay(w: &World, employee: Uuid) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE contracts SET housing_allowance = 150000 WHERE employee_id = $1")
        .bind(employee)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    payroll::components::create(
        &w.module,
        &caller(&w.hr),
        &meta(),
        employee,
        &payroll::components::PayComponentInput {
            code: None,
            name_ar: "بدل نقل".to_owned(),
            name_en: None,
            amount: kernel::Money::from_halalas(40_000),
            effective_from: "2027-01-16".parse().unwrap(),
            effective_to: None,
        },
    )
    .await
    .unwrap();
}

async fn payslip(w: &World, run: Uuid, employee: Uuid) -> payroll::payslips::Payslip {
    payroll::payslips::get(&w.module, &caller(&w.hr), run, employee)
        .await
        .unwrap()
}

/// (code, of_code, amount, quantity) of the lines of a payslip, in their order.
fn lines(slip: &payroll::payslips::Payslip) -> Vec<(&str, Option<&str>, i64, Option<i64>)> {
    slip.lines
        .iter()
        .map(|l| (l.code.as_str(), l.of_code.as_deref(), l.amount, l.quantity))
        .collect()
}

async fn show_joiners(
    w: &World,
    pay_group: Option<Uuid>,
    joiner_difference: Option<JoinerDifference>,
) -> CalculationSettings {
    calculation_settings::set(
        &w.module,
        &caller(&w.hr),
        &meta(),
        pay_group,
        &CalculationSettingsInput {
            joiner_difference,
            ..CalculationSettingsInput::default()
        },
    )
    .await
    .unwrap()
}

/// T-0278 S7, two people with the same pay and the same first day: the company shows the days before joining on lines of
/// their own, the branch in the pay. What is paid is the same, and a run keeps its way when closed, reopened and
/// calculated again.
#[tokio::test]
async fn the_days_before_joining_are_shown_as_the_run_was_opened_and_change_no_net() {
    let w = world().await;
    let [j1, j2] = w.joiners;
    full_pay(&w, j1).await;
    full_pay(&w, j2).await;
    let branch = group(&w, "مجموعة الفرع").await;
    place(&w, branch, j2, "2027-01").await;

    // Built in: in the pay. The company chooses its own lines, the branch states the old way.
    let company = settings(&w, None).await;
    assert_eq!(company.joiner_difference, JoinerDifference::InPay);
    assert!(company.joiner_difference_inherited);
    assert_eq!(
        company.offered_joiner_differences,
        [JoinerDifference::InPay, JoinerDifference::OwnLines]
    );
    let company = show_joiners(&w, None, Some(JoinerDifference::OwnLines)).await;
    assert_eq!(company.joiner_difference, JoinerDifference::OwnLines);
    assert!(!company.joiner_difference_inherited && company.proration_inherited);
    let of_branch = settings(&w, Some(branch)).await;
    assert_eq!(of_branch.joiner_difference, JoinerDifference::OwnLines);
    assert!(of_branch.joiner_difference_inherited);
    show_joiners(&w, Some(branch), Some(JoinerDifference::InPay)).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let audits: Vec<(Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT before_data->>'joiner_difference', after_data->>'joiner_difference' FROM audit_events \
         WHERE action = 'payroll.calculation_setting.update' ORDER BY occurred_at",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(
        audits,
        [
            (None, Some("OWN_LINES".to_owned())),
            (None, Some("IN_PAY".to_owned()))
        ]
    );
    // The third proration is known and explained, and cannot be chosen (ADR-0018).
    assert!(
        company
            .proration_choices
            .iter()
            .any(|c| c.proration == Proration::DaysBeforeJoining && !c.offered)
    );
    let error = set(&w, &w.hr, None, None, Some(Proration::DaysBeforeJoining))
        .await
        .unwrap_err();
    refused(
        &error,
        ErrorCode::ValidationFailed,
        "proration",
        "NOT_OFFERED",
    );

    let main = default_run(&w, "2027-01").await;
    let other = group_run(&w, branch, "2027-01").await;
    assert_eq!(main.day_rules.joiner_difference, JoinerDifference::OwnLines);
    assert_eq!(other.day_rules, BUILT_IN);
    calculate(&w, main.id).await;
    calculate(&w, other.id).await;

    // 16 of 31 days: 3 096.77, 774.19 and 206.45.
    let (own, in_pay) = (
        payslip(&w, main.id, j1).await,
        payslip(&w, other.id, j2).await,
    );
    let fixed = |slip: &payroll::payslips::Payslip| -> Vec<_> {
        lines(slip)
            .into_iter()
            .take_while(|l| l.0 != "GOSI_EMPLOYEE")
            .map(|(code, of, amount, days)| (code.to_owned(), of.map(str::to_owned), amount, days))
            .collect()
    };
    let is = |code: &str, of: Option<&str>, amount: i64, days: Option<i64>| {
        (code.to_owned(), of.map(str::to_owned), amount, days)
    };
    let (basic, allowance) = ("JOINER_DIFFERENCE_BASIC", "JOINER_DIFFERENCE_ALLOWANCE");
    assert_eq!(
        fixed(&in_pay)[..3],
        [
            is("BASIC", None, 309_677, Some(16)),
            is("HOUSING", None, 77_419, Some(16)),
            is("TRANSPORT", None, 20_645, Some(16)),
        ]
    );
    let shown = fixed(&own);
    let amounts: Vec<_> = shown[..6]
        .iter()
        .map(|l| (&*l.0, l.1.as_deref(), l.2))
        .collect();
    assert_eq!(
        amounts,
        [
            ("BASIC", None, 600_000),
            ("HOUSING", None, 150_000),
            ("TRANSPORT", None, 40_000),
            (basic, Some("BASIC"), 309_677 - 600_000),
            (allowance, Some("HOUSING"), 77_419 - 150_000),
            (allowance, Some("TRANSPORT"), 20_645 - 40_000),
        ]
    );
    assert!(shown[3..6].iter().all(|l| l.3 == Some(15)));
    assert_eq!(own.gross_amount.halalas(), 309_677 + 77_419 + 20_645);
    let money = |slip: &payroll::payslips::Payslip| {
        (
            slip.gross_amount.halalas(),
            slip.deduction_amount.halalas(),
            slip.net_amount.halalas(),
            slip.employer_contribution.halalas(),
        )
    };
    assert_eq!(money(&own), money(&in_pay));
    assert_eq!(own.work_days, in_pay.work_days);
    assert_eq!(
        (own.work_days.days_paid, own.work_days.month_counted_as),
        (16, None)
    );

    // The columns, the summary and the file: two columns, and the totals of what is paid.
    let columns = payroll::columns::run_columns(&w.module, &caller(&w.hr), main.id)
        .await
        .unwrap();
    let of = |code: &str| {
        let found: Vec<_> = columns.columns.iter().filter(|c| c.code == code).collect();
        assert_eq!(found.len(), 1, "{code}");
        (found[0].amount.halalas(), found[0].employee_count)
    };
    assert_eq!(of("BASIC"), (600_000 * 2, 2));
    assert_eq!(of(basic), (309_677 - 600_000, 1));
    assert_eq!(of(allowance), (77_419 + 20_645 - 190_000, 1));
    let named = columns.columns.iter().find(|c| c.code == basic).unwrap();
    assert_eq!(named.name_ar, "فرق الأيام قبل المباشرة: الراتب الأساسي");
    assert_eq!(named.name_en, "Days before joining: basic salary");
    let paid = 600_000 + own.gross_amount.halalas();
    assert_eq!(columns.totals.fixed_pay.halalas(), paid);
    assert_eq!(columns.totals.gross.halalas(), paid);
    let summary =
        payroll::summary::summary(&w.module, &caller(&w.hr), main.id, &Default::default())
            .await
            .unwrap();
    assert_eq!(summary.totals, columns.totals);
    let item = summary
        .by_item
        .iter()
        .find(|c| c.code == allowance)
        .unwrap();
    assert_eq!(item.amount.halalas(), 77_419 + 20_645 - 190_000);
    let table = table_of_joiner(&w, main.id, j1).await;
    // The columns of the basic salary and of the allowances hold the days before joining; the two columns
    // after them say how much of them that is.
    assert_eq!(
        table,
        [3_096.77, 980.64, -2_903.23, -919.36, 4_077.41, 4_077.41]
    );

    // The company goes back; the run does not: calculated again, closed, corrected, reopened.
    show_joiners(&w, None, Some(JoinerDifference::InPay)).await;
    let rules = calculate(&w, main.id).await.day_rules;
    assert_eq!(rules.joiner_difference, JoinerDifference::OwnLines);
    assert_eq!(payslip(&w, main.id, j1).await.lines, own.lines);
    close(&w, main.id).await;
    assert_eq!(payslip(&w, main.id, j1).await.lines, own.lines);
    // The month calculated again for a correction reads the same: nothing to correct.
    let nothing = payroll::corrections::PayslipCorrectionDraft {
        start_from: None,
        keep: None,
        lines: None,
    };
    let check = payroll::corrections::preview(&w.module, &caller(&w.hr), main.id, j1, &nothing)
        .await
        .unwrap();
    assert!(!check.changed);
    let owner = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::Owner,
    )
    .await;
    payroll::reopen::reopen(
        &w.module,
        &caller(&owner),
        &meta(),
        main.id,
        &payroll::reopen::PayrollRunReopenInput {
            reason: "Synthetic reopen reason".into(),
            expected_reopen_count: 0,
            acknowledge_bank_file: false,
        },
    )
    .await
    .unwrap();
    calculate(&w, main.id).await;
    assert_eq!(payslip(&w, main.id, j1).await.lines, own.lines);
    w.db.drop_database().await;
}

/// Basic, allowances, the two differences, gross and fixed pay of one person, as the Excel file has them.
async fn table_of_joiner(w: &World, run: Uuid, employee: Uuid) -> Vec<f64> {
    use calamine::{Data, Reader};
    use payroll::run_table::{RunTableColumn, RunTableColumnName as Name, RunTableInput};
    let calculated = payroll::runs::get(&w.module, &caller(&w.hr), run)
        .await
        .unwrap();
    let column = |column| RunTableColumn {
        column,
        code: None,
        kind: None,
        loan_type_id: None,
        loan_type_rest: false,
    };
    let item = |code: &str| RunTableColumn {
        column: Name::Item,
        code: Some(code.to_owned()),
        kind: Some(payroll::calc::LineKind::Earning),
        loan_type_id: None,
        loan_type_rest: false,
    };
    let file = payroll::run_table::xlsx(
        &w.module,
        &caller(&w.hr),
        &meta(),
        run,
        &RunTableInput {
            calculated_at: calculated.calculated_at.unwrap(),
            employee_ids: vec![employee],
            columns: vec![
                column(Name::Basic),
                column(Name::Allowances),
                item("JOINER_DIFFERENCE_BASIC"),
                item("JOINER_DIFFERENCE_ALLOWANCE"),
                column(Name::Gross),
                column(Name::FixedPayTotal),
            ],
            language: Some(payroll::payslip_pdf::PayslipLanguage::En),
        },
    )
    .await
    .unwrap();
    let mut book: calamine::Xlsx<_> =
        calamine::Xlsx::new(std::io::Cursor::new(file.bytes)).unwrap();
    let sheet = book.worksheet_range_at(0).unwrap().unwrap();
    let rows: Vec<Vec<Data>> = sheet.rows().map(<[Data]>::to_vec).collect();
    let texts: Vec<String> = rows.iter().flatten().map(ToString::to_string).collect();
    for name in [
        "Of basic: Days before joining: basic salary",
        "Of allowances and additions: Days before joining: allowances",
    ] {
        assert!(texts.iter().any(|t| t == name), "{name} in {texts:?}");
    }
    let row = rows
        .iter()
        .find(|row| {
            row.first()
                .is_some_and(|cell| *cell == Data::String("J1".to_owned()))
        })
        .unwrap();
    row[2..]
        .iter()
        .map(|cell| match cell {
            Data::Float(value) => *value,
            Data::Int(value) => *value as f64,
            other => panic!("no amount: {other:?}"),
        })
        .collect()
}

/// T-0278 S7, the third proration as a run carries it (stated by SQL, it is not offered): January has 31 days, in which 15
/// of 30 are less than 16 of 31: he is paid and shown by the days of the calendar (T-0286).
#[tokio::test]
async fn a_month_counted_as_thirty_days_pays_a_joiner_no_less_than_the_calendar() {
    let w = world().await;
    let [j1, _] = w.joiners;
    full_pay(&w, j1).await;
    show_joiners(&w, None, Some(JoinerDifference::OwnLines)).await;
    state(&w, None, None, Some(Proration::DaysBeforeJoining)).await;
    let run = default_run(&w, "2027-01").await;
    assert_eq!(run.day_rules.proration, Proration::DaysBeforeJoining);
    calculate(&w, run.id).await;
    let slip = payslip(&w, run.id, j1).await;
    assert_eq!(
        lines(&slip)[..6],
        [
            ("BASIC", None, 600_000, Some(31)),
            ("HOUSING", None, 150_000, Some(31)),
            ("TRANSPORT", None, 40_000, Some(31)),
            // 600 000 x 16 / 31 = 309 677, 150 000: 77 419, 40 000: 20 645
            ("JOINER_DIFFERENCE_BASIC", Some("BASIC"), -290_323, Some(15)),
            (
                "JOINER_DIFFERENCE_ALLOWANCE",
                Some("HOUSING"),
                -72_581,
                Some(15)
            ),
            (
                "JOINER_DIFFERENCE_ALLOWANCE",
                Some("TRANSPORT"),
                -19_355,
                Some(15)
            ),
        ]
    );
    assert_eq!(slip.gross_amount.halalas(), 407_741);
    assert_eq!(slip.facts.employment.as_ref().unwrap().days_of_thirty, None);
    assert_eq!(
        (slip.work_days.days_paid, slip.work_days.month_counted_as),
        (16, None)
    );
    // Somebody employed the whole month is paid in full, 31 days of 31.
    let whole = payslip(&w, run.id, w.old_hand).await;
    assert_eq!(whole.gross_amount.halalas(), 600_000);
    assert_eq!(
        (whole.work_days.days_paid, whole.work_days.month_counted_as),
        (31, None)
    );
    w.db.drop_database().await;
}

async fn show_leave(
    w: &World,
    pay_group: Option<Uuid>,
    paid_leave_difference: PaidLeaveDifference,
) -> CalculationSettings {
    calculation_settings::set(
        &w.module,
        &caller(&w.hr),
        &meta(),
        pay_group,
        &CalculationSettingsInput {
            paid_leave_difference: Some(paid_leave_difference),
            ..CalculationSettingsInput::default()
        },
    )
    .await
    .unwrap()
}

/// A leave of the seeded type `code` as the leave module stores it; `half` = the morning of its one day.
async fn leave(
    w: &World,
    employee: Uuid,
    code: &str,
    days: (&str, &str),
    status: &str,
    half: bool,
) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    leave::ensure_setup(&mut tx).await.unwrap();
    let inserted = sqlx::query(
        "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
         days, pay_breakdown, status, decided_at, day_part, part_start_minute, part_end_minute) \
         SELECT $1, $2, id, code, $4::date, $5::date, $5::date - $4::date + 1, '[]', $6, \
                CASE WHEN $6 = 'PENDING' THEN NULL ELSE TIMESTAMPTZ '2026-12-20 09:00:00+00' END, \
                CASE WHEN $7 THEN 'FIRST_HALF' END, CASE WHEN $7 THEN 480 END, CASE WHEN $7 THEN 720 END \
         FROM leave_types WHERE tenant_id = $1 AND code = $3 ORDER BY effective_from DESC LIMIT 1",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(code)
    .bind(days.0)
    .bind(days.1)
    .bind(status)
    .bind(half)
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(inserted.rows_affected(), 1);
    tx.commit().await.unwrap();
}

/// T-0280 S7: the company shows annual leave on lines of its own, the branch in the pay. What is paid is the same; only days of
/// approved annual leave inside the employment and the month count; a run keeps its way; a leave approved after the run was sent
/// does not stop it and is nothing to correct.
#[tokio::test]
async fn annual_leave_is_shown_as_the_run_was_opened_and_changes_no_net() {
    let w = world().await;
    let [j1, j2] = w.joiners;
    full_pay(&w, j1).await;
    full_pay(&w, j2).await;
    let branch = group(&w, "مجموعة الفرع").await;
    place(&w, branch, j2, "2027-01").await;
    let company = settings(&w, None).await;
    assert_eq!(company.paid_leave_difference, PaidLeaveDifference::InPay);
    assert!(company.paid_leave_difference_inherited);
    assert_eq!(
        company.offered_paid_leave_differences,
        [PaidLeaveDifference::InPay, PaidLeaveDifference::OwnLines]
    );
    show_leave(&w, None, PaidLeaveDifference::OwnLines).await;
    let of_branch = settings(&w, Some(branch)).await;
    assert_eq!(
        of_branch.paid_leave_difference,
        PaidLeaveDifference::OwnLines
    );
    assert!(of_branch.paid_leave_difference_inherited);
    show_leave(&w, Some(branch), PaidLeaveDifference::InPay).await;

    // E1: ten days, two of a leave that goes on in February, and half a day; what is not approved does not count.
    leave(
        &w,
        w.old_hand,
        "annual",
        ("2027-01-04", "2027-01-13"),
        "APPROVED",
        false,
    )
    .await;
    leave(
        &w,
        w.old_hand,
        "annual",
        ("2027-01-30", "2027-02-05"),
        "APPROVED",
        false,
    )
    .await;
    leave(
        &w,
        w.old_hand,
        "annual",
        ("2027-01-18", "2027-01-18"),
        "APPROVED",
        true,
    )
    .await;
    leave(
        &w,
        w.old_hand,
        "annual",
        ("2027-01-20", "2027-01-21"),
        "PENDING",
        false,
    )
    .await;
    // Both joiners: five days after the first day of work, and days before it, which are nobody's pay.
    for joiner in [j1, j2] {
        leave(
            &w,
            joiner,
            "annual",
            ("2027-01-14", "2027-01-20"),
            "APPROVED",
            false,
        )
        .await;
    }

    let main = default_run(&w, "2027-01").await;
    let other = group_run(&w, branch, "2027-01").await;
    assert_eq!(
        main.day_rules.paid_leave_difference,
        PaidLeaveDifference::OwnLines
    );
    assert_eq!(other.day_rules, BUILT_IN);
    calculate(&w, main.id).await;
    calculate(&w, other.id).await;
    let (basic, allowance) = ("PAID_LEAVE_BASIC", "PAID_LEAVE_ALLOWANCE");
    let e1 = payslip(&w, main.id, w.old_hand).await;
    // 6 000.00 x 12.5 / 30
    assert_eq!(
        lines(&e1)[..2],
        [
            ("BASIC", None, 350_000, Some(18)),
            (basic, Some("BASIC"), 250_000, Some(12)),
        ]
    );
    assert_eq!(
        (e1.lines[0].quantity_x100, e1.lines[1].quantity_x100),
        (Some(1_850), Some(1_250))
    );
    assert_eq!(e1.gross_amount.halalas(), 600_000);
    let (own, in_pay) = (
        payslip(&w, main.id, j1).await,
        payslip(&w, other.id, j2).await,
    );
    assert_eq!(
        lines(&own)[..6],
        [
            ("BASIC", None, 309_677 - 100_000, Some(11)),
            ("HOUSING", None, 77_419 - 25_000, Some(11)),
            ("TRANSPORT", None, 20_645 - 6_667, Some(11)),
            (basic, Some("BASIC"), 100_000, Some(5)),
            (allowance, Some("HOUSING"), 25_000, Some(5)),
            (allowance, Some("TRANSPORT"), 6_667, Some(5)),
        ]
    );
    let money = |slip: &payroll::payslips::Payslip| {
        (
            slip.gross_amount.halalas(),
            slip.deduction_amount.halalas(),
            slip.net_amount.halalas(),
            slip.employer_contribution.halalas(),
        )
    };
    assert_eq!(money(&own), money(&in_pay));
    assert_eq!(own.work_days, in_pay.work_days);
    assert!(in_pay.lines.iter().all(|line| line.of_code.is_none()));
    let columns = payroll::columns::run_columns(&w.module, &caller(&w.hr), main.id)
        .await
        .unwrap();
    let named = columns.columns.iter().find(|c| c.code == basic).unwrap();
    assert_eq!((named.amount.halalas(), named.employee_count), (350_000, 2));
    assert_eq!(named.name_ar, "الإجازة السنوية: الراتب الأساسي");
    assert_eq!(named.name_en, "Annual leave: basic salary");
    assert_eq!(columns.totals.fixed_pay, columns.totals.gross);

    // The company goes back; the run does not. A leave approved after the run was sent moves no money: it locks as it is.
    show_leave(&w, None, PaidLeaveDifference::InPay).await;
    calculate(&w, main.id).await;
    assert_eq!(payslip(&w, main.id, j1).await.lines, own.lines);
    payroll::runs::review(&w.module, &caller(&w.hr), &meta(), main.id)
        .await
        .unwrap();
    leave(
        &w,
        w.old_hand,
        "annual",
        ("2027-01-25", "2027-01-26"),
        "APPROVED",
        false,
    )
    .await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE payroll_runs SET status = 'APPROVED', approved_at = now() WHERE id = $1")
        .bind(main.id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    payroll::runs::lock(&w.module, &caller(&w.hr), &meta(), main.id)
        .await
        .unwrap();
    assert_eq!(payslip(&w, main.id, w.old_hand).await.lines, e1.lines);
    let nothing = payroll::corrections::PayslipCorrectionDraft {
        start_from: None,
        keep: None,
        lines: None,
    };
    for employee in [w.old_hand, j1] {
        let check =
            payroll::corrections::preview(&w.module, &caller(&w.hr), main.id, employee, &nothing)
                .await
                .unwrap();
        assert!(!check.changed);
    }
    // February takes the company's way of today.
    let february = default_run(&w, "2027-02").await;
    assert_eq!(
        february.day_rules.paid_leave_difference,
        PaidLeaveDifference::InPay
    );
    w.db.drop_database().await;
}
