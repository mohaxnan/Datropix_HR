//! T-0278 S0 against a real PostgreSQL: a salary changes from a date (`payroll::salary`, migration 0125). A raise and a
//! cut from the first day of a month and inside one, allowances added, changed and removed, a locked month that keeps
//! every halala, closed months, pay recorded for later, two people at once, rights, one's own record, another company,
//! a renewal and an edit of the contract after a change. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{
    AccessControl, Caller, DefaultRole, Grants, GrantsFuture, Permission, Principal, Registry,
    RoleAccess,
};
use audit::RequestMeta;
use chrono::{Days, NaiveDate, TimeZone, Utc};
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, Money, TenantContext};
use payroll::Payroll;
use payroll::attendance_items::{self, AttendanceItemInput};
use payroll::calc::SalaryChangeInMonth;
use payroll::calculation_settings::{self, CalculationSettingsInput};
use payroll::components::PayComponentInput;
use payroll::corrections::{
    self, PayslipCorrectedLine, PayslipCorrectionDraft, PayslipCorrectionInput,
    PayslipCorrectionPreview, PayslipCorrectionStart,
};
use payroll::entry_ways::EntryPaymentWay;
use payroll::item_settings::PaymentWay;
use payroll::month_order::PayrollRunSkipInput;
use payroll::runs::{EntryKind, PayrollRunInput, RunEntryInput, RunStatus};
use payroll::salary::{
    self, EmployeeSalary, EmployeeSalaryChange, EmployeeSalaryChangeInput, LaterSalaryKind,
    SalaryAllowanceInput, SalaryPart,
};
use payroll::salary_kinds::{self, RaiseMonthState};
use payroll::salary_preview::{self, EmployeeSalaryChangePreview, NotCalculatedReason};
use people::contract_reviews::{
    self, ContractDecisionInput, RenewalInput, ReviewDecision, ReviewSubject,
};
use people::contracts::{self, ContractInput, ContractType};
use people::events::{self, EmploymentEventType};
use people::pay_changes::{PastNotPaid, SalaryChangeKind};
use people::probation::NoPauses;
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

const BASIC: i64 = 600_000;
const HOUSING: i64 = 150_000;

struct World {
    db: TestDb,
    tenant: TenantContext,
    module: Payroll,
    hr: Principal,
    officer: Principal,
    manager: Principal,
    employee: Principal,
    /// HR_ADMIN of another company.
    stranger: Principal,
    entity: Uuid,
    /// Basic 6,000 and housing 1,500 SAR, open-ended since 2020.
    person: Uuid,
    /// The employee record of `hr`.
    own: Uuid,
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

fn day(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

fn civil(date: NaiveDate) -> CivilDate {
    CivilDate::from_naive(date)
}

/// 11 March 2027; nobody has a punch.
async fn world() -> World {
    let db = TestDb::create().await;
    let (migrator, app) = (db.migrator(), db.app_user());
    let tenant = tenant_with_roles(migrator, app, &REGISTRY).await;
    member_with_role(migrator, app, tenant, DefaultRole::Owner).await;
    let hr = member_with_role(migrator, app, tenant, DefaultRole::HrAdmin).await;
    let officer = member_with_role(migrator, app, tenant, DefaultRole::HrOfficer).await;
    let manager = member_with_role(migrator, app, tenant, DefaultRole::Manager).await;
    let employee = member_with_role(migrator, app, tenant, DefaultRole::Employee).await;
    let other = tenant_with_roles(migrator, app, &REGISTRY).await;
    let stranger = member_with_role(migrator, app, other, DefaultRole::HrAdmin).await;
    let t = *tenant.tenant_id.as_uuid();
    let mut tx = app.begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic Main') RETURNING id",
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
    for (code, membership) in [("E1", None), ("E2", Some(hr.membership_id))] {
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
        sqlx::query("UPDATE employees SET membership_id = $2 WHERE id = $1")
            .bind(id)
            .bind(membership)
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
             housing_allowance) VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', 48, $3, $4)",
        )
        .bind(t)
        .bind(id)
        .bind(BASIC)
        .bind(HOUSING)
        .execute(&mut *tx)
        .await
        .unwrap();
        people.push(id);
    }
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
        hr,
        officer,
        manager,
        employee,
        stranger,
        entity,
        person: people[0],
        own: people[1],
    }
}

impl World {
    async fn on(&self, date: NaiveDate) -> EmployeeSalary {
        salary::salary_on(
            &self.module,
            &caller(&self.hr),
            self.person,
            Some(civil(date)),
        )
        .await
        .unwrap()
    }

    /// The form as it was read for `date`, nothing changed yet.
    async fn form(&self, date: NaiveDate) -> EmployeeSalaryChangeInput {
        filled(&self.on(date).await)
    }

    async fn change_as(
        &self,
        who: &Principal,
        employee: Uuid,
        input: &EmployeeSalaryChangeInput,
    ) -> Result<EmployeeSalaryChange, AppError> {
        salary::change(&self.module, &caller(who), &meta(), employee, input).await
    }

    async fn change(
        &self,
        input: &EmployeeSalaryChangeInput,
    ) -> Result<EmployeeSalaryChange, AppError> {
        self.change_as(&self.hr, self.person, input).await
    }

    async fn new_basic(&self, date: NaiveDate, basic: i64) -> EmployeeSalaryChange {
        let mut input = self.form(date).await;
        input.basic_salary = Money::from_halalas(basic);
        self.change(&input).await.unwrap()
    }

    async fn allowance(&self, name: &str, amount: i64, from: NaiveDate, to: Option<NaiveDate>) {
        payroll::components::create(
            &self.module,
            &caller(&self.hr),
            &meta(),
            self.person,
            &PayComponentInput {
                code: None,
                name_ar: name.to_owned(),
                name_en: None,
                amount: Money::from_halalas(amount),
                effective_from: civil(from),
                effective_to: to.map(civil),
            },
        )
        .await
        .unwrap();
    }

    async fn run(&self, month: &str) -> Uuid {
        payroll::runs::create(
            &self.module,
            &caller(&self.hr),
            &meta(),
            &PayrollRunInput {
                legal_entity_id: self.entity,
                month: month.to_owned(),
            },
        )
        .await
        .unwrap()
        .id
    }

    async fn calculate(&self, run: Uuid) {
        payroll::runs::calculate_run(&self.module, &caller(&self.hr), &meta(), run)
            .await
            .unwrap();
    }

    async fn calculated(&self, month: &str) -> Uuid {
        let run = self.run(month).await;
        self.calculate(run).await;
        run
    }

    /// Moves a calculated run on through the states, as sending, the decision and the lock do.
    async fn move_to(&self, run: Uuid, status: RunStatus) {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        for step in [RunStatus::Reviewed, RunStatus::Approved, RunStatus::Locked] {
            sqlx::query(
                "UPDATE payroll_runs SET status = $2, locked_at = CASE WHEN $2 = 'LOCKED' THEN now() END WHERE id = $1",
            )
            .bind(run)
            .bind(step.db_value())
            .execute(&mut *tx)
            .await
            .unwrap();
            if step == status {
                break;
            }
        }
        tx.commit().await.unwrap();
    }

    /// The whole stored payslip of the person, as text.
    async fn payslip(&self, run: Uuid) -> String {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        let text = sqlx::query_scalar(
            "SELECT to_jsonb(p)::text FROM payroll_payslips p WHERE run_id = $1 AND employee_id = $2",
        )
        .bind(run)
        .bind(self.person)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        text
    }

    /// code → amount of the earnings of his payslip.
    async fn earnings(&self, run: Uuid) -> BTreeMap<String, i64> {
        let slip: serde_json::Value = serde_json::from_str(&self.payslip(run).await).unwrap();
        slip["lines"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|line| line["kind"] == "EARNING")
            .map(|line| {
                (
                    line["code"].as_str().unwrap().to_owned(),
                    line["amount"].as_i64().unwrap(),
                )
            })
            .collect()
    }

    async fn needs_recalculation(&self, run: Uuid) -> bool {
        payroll::runs::get(&self.module, &caller(&self.hr), run)
            .await
            .unwrap()
            .needs_recalculation
    }

    async fn sql_i64(&self, sql: &'static str, id: Uuid) -> i64 {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        let value = sqlx::query_scalar(sql)
            .bind(id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        value
    }

    async fn execute(&self, sql: &'static str, id: Uuid, date: NaiveDate) {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        sqlx::query(sql)
            .bind(id)
            .bind(date)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
}

fn filled(now: &EmployeeSalary) -> EmployeeSalaryChangeInput {
    EmployeeSalaryChangeInput {
        effective_from: now.on,
        basic_salary: now.basic_salary,
        housing_allowance: now.housing_allowance,
        other_allowances: now.other_allowances,
        allowances: now
            .allowances
            .iter()
            .map(|a| SalaryAllowanceInput {
                id: Some(a.id),
                amount: a.amount,
                ..SalaryAllowanceInput::default()
            })
            .collect(),
        reason: "Synthetic yearly raise".to_owned(),
        expected_version: now.version.clone(),
        keep_later_changes: false,
        check: None,
        kind: None,
        past_not_paid: None,
    }
}

fn expected(lines: &[(&str, i64)]) -> BTreeMap<String, i64> {
    lines
        .iter()
        .map(|(code, amount)| ((*code).to_owned(), *amount))
        .collect()
}

fn assert_problem(error: &AppError, code: ErrorCode, wanted: &[(&str, &str)]) {
    assert_eq!(error.code, code, "{error:?}");
    let details: Vec<(&str, &str)> = error
        .details
        .iter()
        .map(|d| (d.field.as_str(), d.code.as_str()))
        .collect();
    assert_eq!(details, wanted);
}

#[tokio::test]
async fn a_raise_from_the_first_day_leaves_the_locked_month_to_the_halala() {
    let w = world().await;
    let january = w.calculated("2027-01").await;
    w.move_to(january, RunStatus::Locked).await;
    let february = w.calculated("2027-02").await;
    let (paid, before) = (w.payslip(january).await, w.earnings(february).await);
    assert_eq!(before, expected(&[("BASIC", BASIC), ("HOUSING", HOUSING)]));

    let form = w.on(day(2027, 2, 1)).await;
    assert_eq!(form.earliest_change, civil(day(2027, 2, 1)));
    assert_eq!(form.monthly_total.halalas(), BASIC + HOUSING);
    let changed = w.new_basic(day(2027, 2, 1), 700_001).await;
    assert_eq!(changed.salary.basic_salary.halalas(), 700_001);
    assert_eq!(changed.salary.housing_allowance.halalas(), HOUSING);
    assert_ne!(changed.salary.version, form.version);
    // The open run is named and asks for a new calculation; nothing else is touched.
    let runs: Vec<_> = changed
        .runs
        .iter()
        .map(|r| (r.run_id, r.month.as_str(), r.status, r.needs_recalculation))
        .collect();
    assert_eq!(
        runs,
        vec![(february, "2027-02", RunStatus::Calculated, true)]
    );
    assert!(w.needs_recalculation(february).await);
    assert_eq!(w.earnings(february).await, before);
    w.calculate(february).await;
    assert_eq!(
        w.earnings(february).await,
        expected(&[("BASIC", 700_001), ("HOUSING", HOUSING)])
    );
    assert!(!w.needs_recalculation(february).await);
    assert_eq!(w.payslip(january).await, paid);

    // January still reads the pay it was paid by, for every reader of a day or a month.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for (from, to, basic) in [
        (day(2027, 1, 1), day(2027, 1, 31), BASIC),
        (day(2027, 1, 31), day(2027, 1, 31), BASIC),
        (day(2027, 2, 1), day(2027, 2, 1), 700_001),
    ] {
        let read =
            people::payroll::employees_for_period(&mut tx, w.entity, from, to, Some(w.person))
                .await
                .unwrap();
        assert_eq!(read[0].contract.unwrap().basic_salary, basic, "{from}");
        let wages = people::directory::monthly_wages_on(&mut tx, &[w.person], to)
            .await
            .unwrap();
        assert_eq!(wages[&w.person], basic + HOUSING);
        let terms = people::directory::contract_terms_on(&mut tx, w.person, to)
            .await
            .unwrap();
        assert_eq!(terms.unwrap().0, basic + HOUSING);
        let letter = people::letters::letter_facts(&mut tx, w.person, to)
            .await
            .unwrap();
        assert_eq!(letter.unwrap().contract.unwrap().basic_salary, basic);
    }
    tx.commit().await.unwrap();

    // One contract still; who, why, before and after are kept.
    let contracts = "SELECT count(*) FROM contracts WHERE employee_id = $1 AND basic_salary = 600000 AND end_date IS NULL";
    assert_eq!(w.sql_i64(contracts, w.person).await, 1);
    let line = "SELECT count(*) FROM employment_events WHERE id = $1 AND event_type = 'SALARY_CHANGE' \
                AND effective_date = DATE '2027-02-01' AND reason = 'Synthetic yearly raise' \
                AND changes = '[{\"field\": \"basic_salary\", \"before\": \"600000\", \"after\": \"700001\"}]'";
    assert_eq!(w.sql_i64(line, changed.history_event_id).await, 1);
    let audited = "SELECT count(*) FROM audit_events WHERE entity_id = $1 AND action = 'payroll.salary.change' \
                   AND before_data->>'basic_salary' = '600000' AND after_data->>'basic_salary' = '700001' \
                   AND after_data->>'reason' = 'Synthetic yearly raise' AND actor_user_id IS NOT NULL";
    assert_eq!(w.sql_i64(audited, changed.salary.contract_id).await, 1);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_cut_inside_a_month_pays_the_whole_month_by_the_new_pay() {
    let w = world().await;
    let january = w.calculated("2027-01").await;
    w.new_basic(day(2027, 1, 20), 450_000).await;
    w.calculate(january).await;
    // The rule of payroll: what is in force on the last paid day pays the whole month, nothing is split.
    assert_eq!(
        w.earnings(january).await,
        expected(&[("BASIC", 450_000), ("HOUSING", HOUSING)])
    );
    assert_eq!(w.on(day(2027, 1, 19)).await.basic_salary.halalas(), BASIC);

    // He leaves before a later change starts: his last month is paid by the pay of his last day.
    w.new_basic(day(2027, 2, 15), 900_000).await;
    w.execute(
        "UPDATE employees SET status = 'INACTIVE', end_date = $2 WHERE id = $1",
        w.person,
        day(2027, 2, 10),
    )
    .await;
    w.move_to(january, RunStatus::Locked).await;
    let february = w.calculated("2027-02").await;
    let basic = w.earnings(february).await["BASIC"];
    assert!(basic < 450_000, "ten days of the old pay, got {basic}");
    let error = salary::salary_on(
        &w.module,
        &caller(&w.hr),
        w.person,
        Some(civil(day(2027, 2, 11))),
    )
    .await
    .unwrap_err();
    assert_problem(
        &error,
        ErrorCode::Conflict,
        &[("effective_from", "AFTER_LAST_WORKING_DAY")],
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn allowances_are_added_changed_and_removed_from_the_date() {
    let w = world().await;
    w.allowance("بدل نقل", 40_000, day(2020, 1, 1), None).await;
    w.allowance(
        "بدل وجبات",
        30_000,
        day(2020, 1, 1),
        Some(day(2027, 12, 31)),
    )
    .await;
    let january = w.calculated("2027-01").await;
    let first = w.earnings(january).await;
    w.move_to(january, RunStatus::Locked).await;
    let paid = w.payslip(january).await;
    let february = w.run("2027-02").await;

    let date = day(2027, 2, 10);
    let now = w.on(date).await;
    let transport = now
        .allowances
        .iter()
        .find(|a| a.code == "TRANSPORT")
        .unwrap()
        .clone();
    let food = now
        .allowances
        .iter()
        .find(|a| a.code != "TRANSPORT")
        .unwrap()
        .clone();
    assert_eq!(
        now.monthly_total.halalas(),
        BASIC + HOUSING + 40_000 + 30_000
    );
    let item = |id, amount| SalaryAllowanceInput {
        id: Some(id),
        amount: Money::from_halalas(amount),
        ..SalaryAllowanceInput::default()
    };
    let phone = |name: &str, amount| SalaryAllowanceInput {
        name_ar: Some(name.to_owned()),
        amount: Money::from_halalas(amount),
        ..SalaryAllowanceInput::default()
    };
    let refused = |allowances: Vec<SalaryAllowanceInput>| {
        let mut input = filled(&now);
        input.allowances = allowances;
        let w = &w;
        async move { w.change(&input).await.unwrap_err() }
    };
    // One that is left out never ends by mistake.
    let error = refused(vec![item(transport.id, 40_000)]).await;
    let missing = format!("allowance:{}", food.id);
    assert_problem(
        &error,
        ErrorCode::ValidationFailed,
        &[("allowances", "MISSING"), (&missing, "MISSING")],
    );
    let all = |more: Vec<SalaryAllowanceInput>| {
        let mut list = vec![item(transport.id, 40_000), item(food.id, 30_000)];
        list.extend(more);
        list
    };
    for (more, field, code) in [
        (item(food.id, 1), "allowances[2].id", "DUPLICATE"),
        (item(Uuid::nil(), 1), "allowances[2].id", "NOT_PAID_THEN"),
        // The same allowance in another spelling.
        (
            phone("بدل النقل", 1),
            "allowances[2].name_ar",
            "ALREADY_PAID",
        ),
        (phone(" ", 1), "allowances[2].name_ar", "REQUIRED"),
        (phone("بدل جوال", 0), "allowances[2].amount", "OUT_OF_RANGE"),
        (phone("بدل جوال", -1), "allowances[2].amount", "NEGATIVE"),
    ] {
        let error = refused(all(vec![more])).await;
        assert_problem(&error, ErrorCode::ValidationFailed, &[(field, code)]);
    }
    // A new name twice in one change is one allowance, in any spelling.
    let twice = vec![phone("بدل جوال", 1), phone("بدل الجوال", 2)];
    let error = refused(all(twice)).await;
    let again = [("allowances[3].name_ar", "ALREADY_PAID")];
    assert_problem(&error, ErrorCode::ValidationFailed, &again);
    assert_problem(
        &refused(all(vec![])).await,
        ErrorCode::ValidationFailed,
        &[("salary", "NO_CHANGE")],
    );

    // Transport goes up, food goes, a phone allowance comes; the contract amounts stay.
    let mut input = filled(&now);
    input.allowances = vec![
        item(transport.id, 55_000),
        item(food.id, 0),
        phone("بدل جوال", 20_000),
    ];
    let changed = w.change(&input).await.unwrap();
    assert_eq!(changed.salary.allowances.len(), 2);
    assert_eq!(
        changed.salary.monthly_total.halalas(),
        BASIC + HOUSING + 55_000 + 20_000
    );
    assert_eq!(changed.runs[0].status, RunStatus::Draft);
    assert!(!changed.runs[0].needs_recalculation);
    w.calculate(february).await;
    let mut second = expected(&[
        ("BASIC", BASIC),
        ("HOUSING", HOUSING),
        ("TRANSPORT", 55_000),
    ]);
    let phone_code = changed
        .salary
        .allowances
        .iter()
        .find(|a| a.code != "TRANSPORT")
        .unwrap()
        .code
        .clone();
    second.insert(phone_code, 20_000);
    assert_eq!(w.earnings(february).await, second);
    // The day before reads as it was; the locked payslip too.
    let before = w.on(day(2027, 2, 9)).await;
    assert_eq!(
        before.monthly_total.halalas(),
        BASIC + HOUSING + 40_000 + 30_000
    );
    assert_eq!(w.payslip(january).await, paid);
    assert_eq!(first["TRANSPORT"], 40_000);

    // A second change from the same date corrects the first one and leaves no trace in the pay.
    let mut again = w.form(date).await;
    for allowance in &mut again.allowances {
        allowance.amount = Money::from_halalas(0);
    }
    again.basic_salary = Money::from_halalas(BASIC + 1);
    let corrected = w.change(&again).await.unwrap();
    assert!(corrected.salary.allowances.is_empty());
    assert_eq!(corrected.salary.basic_salary.halalas(), BASIC + 1);
    assert_eq!(w.on(day(2027, 2, 9)).await.allowances.len(), 2);
    let kept = "SELECT count(*) FROM contract_pay_changes WHERE contract_id = $1";
    assert_eq!(w.sql_i64(kept, corrected.salary.contract_id).await, 2);
    w.db.drop_database().await;
}

/// q970-14: an allowance with a last day of its own that is taken away and given back from the same day ends where it did.
#[tokio::test]
async fn an_allowance_given_back_from_the_same_day_keeps_its_last_day() {
    let w = world().await;
    let last = day(2027, 3, 31);
    w.allowance("بدل وجبات", 30_000, day(2020, 1, 1), Some(last))
        .await;
    w.allowance("بدل مواصلات", 40_000, day(2020, 1, 1), None)
        .await;
    let date = day(2027, 2, 1);
    let ends = |read: &EmployeeSalary| -> Vec<(i64, Option<NaiveDate>)> {
        let mut found: Vec<_> = read
            .allowances
            .iter()
            .map(|a| (a.amount.halalas(), a.effective_to.map(|d| d.as_naive())))
            .collect();
        found.sort_unstable();
        found
    };
    let set = async |date: NaiveDate, food: i64, transport: i64| {
        let mut input = w.form(date).await;
        let now = w.on(date).await;
        for (name, amount) in [("بدل وجبات", food), ("بدل مواصلات", transport)] {
            match now.allowances.iter().find(|a| a.name_ar == name) {
                Some(paid) => {
                    let item = input
                        .allowances
                        .iter_mut()
                        .find(|a| a.id == Some(paid.id))
                        .unwrap();
                    item.amount = Money::from_halalas(amount);
                }
                None if amount > 0 => input.allowances.push(SalaryAllowanceInput {
                    name_ar: Some(name.to_owned()),
                    amount: Money::from_halalas(amount),
                    ..SalaryAllowanceInput::default()
                }),
                None => {}
            }
        }
        input.keep_later_changes = true;
        w.change(&input).await.unwrap().salary
    };

    // Taken away by mistake and given back, twice, the second time with another amount.
    assert!(ends(&set(date, 0, 0).await).is_empty());
    let back = set(date, 30_000, 40_000).await;
    assert_eq!(ends(&back), [(30_000, Some(last)), (40_000, None)]);
    assert!(ends(&set(date, 0, 40_000).await) == [(40_000, None)]);
    let back = set(date, 35_000, 40_000).await;
    assert_eq!(ends(&back), [(35_000, Some(last)), (40_000, None)]);
    assert_eq!(ends(&w.on(date).await), ends(&back));

    // Paid until its last day and not after it.
    for (month, food) in [
        ("2027-02", Some(35_000)),
        ("2027-03", Some(35_000)),
        ("2027-04", None),
    ] {
        let run = w.calculated(month).await;
        let paid = w.earnings(run).await;
        assert_eq!(paid["TRANSPORT"], 40_000, "{month}");
        let others: Vec<i64> = paid
            .iter()
            .filter(|(code, _)| !["BASIC", "HOUSING", "TRANSPORT"].contains(&code.as_str()))
            .map(|(_, amount)| *amount)
            .collect();
        assert_eq!(others, food.into_iter().collect::<Vec<_>>(), "{month}");
        w.move_to(run, RunStatus::Locked).await;
    }
    w.db.drop_database().await;
}

/// q970-14 with pay recorded for later: the earlier of the two days ends it.
#[tokio::test]
async fn an_allowance_given_back_ends_at_its_last_day_or_the_change_that_ends_it() {
    for (last, ended_from, ends) in [
        (day(2027, 5, 31), day(2027, 4, 1), day(2027, 3, 31)),
        (day(2027, 3, 31), day(2027, 6, 1), day(2027, 3, 31)),
    ] {
        let w = world().await;
        w.allowance("بدل وجبات", 30_000, day(2020, 1, 1), Some(last))
            .await;
        let date = day(2027, 2, 1);
        // Something recorded for later: it takes the allowance away while it is still paid then, else a raise.
        let mut later = w.form(ended_from).await;
        match later.allowances.first_mut() {
            Some(food) => food.amount = Money::from_halalas(0),
            None => later.basic_salary = Money::from_halalas(BASIC + 100),
        }
        w.change(&later).await.unwrap();
        let mut away = w.form(date).await;
        away.allowances[0].amount = Money::from_halalas(0);
        away.keep_later_changes = true;
        w.change(&away).await.unwrap();
        let mut back = w.form(date).await;
        back.allowances.push(SalaryAllowanceInput {
            name_ar: Some("بدل وجبات".to_owned()),
            amount: Money::from_halalas(30_000),
            ..SalaryAllowanceInput::default()
        });
        back.keep_later_changes = true;
        let done = w.change(&back).await.unwrap().salary;
        assert_eq!(done.allowances[0].effective_to, Some(civil(ends)));
        assert!(w.on(ends.succ_opt().unwrap()).await.allowances.is_empty());
        w.db.drop_database().await;
    }
}

#[tokio::test]
async fn a_closed_month_and_a_day_without_a_contract_are_refused() {
    let w = world().await;
    let january = w.calculated("2027-01").await;
    let refused = |date: NaiveDate| {
        let w = &w;
        async move {
            let mut input = w.form(date).await;
            input.basic_salary = Money::from_halalas(BASIC + 100);
            w.change(&input).await.unwrap_err()
        }
    };
    for (status, name) in [
        (RunStatus::Reviewed, "REVIEWED"),
        (RunStatus::Approved, "APPROVED"),
        (RunStatus::Locked, "LOCKED"),
    ] {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        sqlx::query(
            "UPDATE payroll_runs SET status = $2, locked_at = CASE WHEN $2 = 'LOCKED' THEN now() END WHERE id = $1",
        )
        .bind(january)
        .bind(status.db_value())
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        // Inside the month, and before it: that change would reach the closed month too.
        for date in [
            day(2027, 1, 1),
            day(2027, 1, 31),
            day(2026, 12, 5),
            day(2020, 1, 1),
        ] {
            assert_problem(
                &refused(date).await,
                ErrorCode::Conflict,
                &[
                    ("effective_from", "MONTH_CLOSED"),
                    ("closed_month:2027-01", name),
                ],
            );
        }
    }
    // A skipped month is closed as well: its wages were paid outside this system.
    let february = w.run("2027-02").await;
    payroll::month_order::skip(
        &w.module,
        &caller(&w.hr),
        &meta(),
        february,
        &PayrollRunSkipInput {
            reason: "Synthetic: paid outside.".to_owned(),
            wages_paid_outside: true,
        },
    )
    .await
    .unwrap();
    assert_problem(
        &refused(day(2027, 2, 28)).await,
        ErrorCode::Conflict,
        &[
            ("effective_from", "MONTH_CLOSED"),
            ("closed_month:2027-02", "SKIPPED"),
        ],
    );
    assert_eq!(
        w.on(day(2027, 2, 28)).await.earliest_change,
        civil(day(2027, 3, 1))
    );
    w.new_basic(day(2027, 3, 1), BASIC + 100).await;

    // Before the contract, after it, and nobody's contract.
    let mut input = w.form(day(2027, 3, 1)).await;
    input.effective_from = civil(day(2019, 12, 31));
    let error = w.change(&input).await.unwrap_err();
    assert_problem(
        &error,
        ErrorCode::Conflict,
        &[("effective_from", "BEFORE_CONTRACT_START")],
    );
    w.execute(
        "UPDATE contracts SET contract_type = 'FIXED', end_date = $2 WHERE employee_id = $1",
        w.person,
        day(2027, 6, 30),
    )
    .await;
    input.effective_from = civil(day(2027, 7, 1));
    let error = w.change(&input).await.unwrap_err();
    assert_problem(
        &error,
        ErrorCode::Conflict,
        &[("effective_from", "CONTRACT_ENDED")],
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn pay_recorded_for_later_stays_and_must_be_confirmed() {
    let w = world().await;
    w.new_basic(day(2027, 5, 1), 800_000).await;
    w.allowance("بدل جوال", 10_000, day(2027, 6, 1), None).await;
    let now = w.on(day(2027, 3, 1)).await;
    let later: Vec<_> = now
        .later
        .iter()
        .map(|l| (l.effective_from, l.kind))
        .collect();
    assert_eq!(
        later,
        vec![
            (civil(day(2027, 5, 1)), LaterSalaryKind::SalaryChange),
            (civil(day(2027, 6, 1)), LaterSalaryKind::Allowance),
        ]
    );
    let phone = now.later[1].amounts[0].code.clone().unwrap();
    let mut input = filled(&now);
    input.basic_salary = Money::from_halalas(650_000);
    input.allowances.push(SalaryAllowanceInput {
        name_ar: Some("بدل جوال".to_owned()),
        amount: Money::from_halalas(5_000),
        ..SalaryAllowanceInput::default()
    });
    let error = w.change(&input).await.unwrap_err();
    assert_problem(
        &error,
        ErrorCode::Conflict,
        &[
            ("keep_later_changes", "LATER_PAY_EXISTS"),
            ("later_pay:2027-05-01", "SALARY_CHANGE"),
            ("later_pay:2027-05-01:BASIC_SALARY", "800000"),
            ("later_pay:2027-06-01", "ALLOWANCE"),
            (&format!("later_pay:2027-06-01:ALLOWANCE:{phone}"), "10000"),
        ],
    );
    input.keep_later_changes = true;
    w.change(&input).await.unwrap();
    for (date, basic, phone) in [
        (day(2027, 2, 28), BASIC, None),
        (day(2027, 3, 1), 650_000, Some(5_000)),
        (day(2027, 4, 30), 650_000, Some(5_000)),
        (day(2027, 5, 1), 800_000, Some(5_000)),
        (day(2027, 5, 31), 800_000, Some(5_000)),
        // The one recorded for June takes over on its day: never both.
        (day(2027, 6, 1), 800_000, Some(10_000)),
    ] {
        let read = w.on(date).await;
        let paid: Vec<i64> = read.allowances.iter().map(|a| a.amount.halalas()).collect();
        assert_eq!(read.basic_salary.halalas(), basic, "{date}");
        assert_eq!(paid, phone.into_iter().collect::<Vec<i64>>(), "{date}");
    }
    w.db.drop_database().await;
}

#[tokio::test]
async fn of_two_people_at_once_one_wins_and_the_other_reads_again() {
    let w = world().await;
    let form = w.form(day(2027, 2, 1)).await;
    let with = |basic: i64| {
        let mut input = form.clone();
        input.basic_salary = Money::from_halalas(basic);
        input
    };
    let (a, b) = (with(610_000), with(620_000));
    let (one, two) = tokio::join!(
        w.change_as(&w.hr, w.person, &a),
        w.change_as(&w.officer, w.person, &b)
    );
    assert!(one.is_ok() != two.is_ok(), "{one:?} {two:?}");
    let lost = one.err().or(two.err()).unwrap();
    assert_problem(
        &lost,
        ErrorCode::Conflict,
        &[("expected_version", "STALE_VERSION")],
    );
    let contract = w.on(day(2027, 2, 1)).await.contract_id;
    let kept = "SELECT count(*) FROM contract_pay_changes WHERE contract_id = $1";
    assert_eq!(w.sql_i64(kept, contract).await, 1);
    // The version of one day never saves another day, and an allowance added in between counts.
    let mut other_day = with(630_000);
    other_day.effective_from = civil(day(2027, 2, 2));
    other_day.expected_version = w.on(day(2027, 2, 1)).await.version;
    let error = w.change(&other_day).await.unwrap_err();
    assert_problem(
        &error,
        ErrorCode::Conflict,
        &[("expected_version", "STALE_VERSION")],
    );
    let mut input = w.form(day(2027, 3, 1)).await;
    input.basic_salary = Money::from_halalas(640_000);
    w.allowance("بدل جوال", 10_000, day(2027, 3, 1), None).await;
    let error = w.change(&input).await.unwrap_err();
    assert_problem(
        &error,
        ErrorCode::Conflict,
        &[("expected_version", "STALE_VERSION")],
    );

    // While somebody works on the run, the change is refused at once and leaves nothing.
    let april = w.run("2027-04").await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("SELECT id FROM payroll_runs WHERE id = $1 FOR UPDATE")
        .bind(april)
        .execute(&mut *tx)
        .await
        .unwrap();
    let mut input = w.form(day(2027, 4, 1)).await;
    input.basic_salary = Money::from_halalas(640_000);
    let error = w.change(&input).await.unwrap_err();
    assert_problem(&error, ErrorCode::Conflict, &[("month", "PAYROLL_BUSY")]);
    tx.rollback().await.unwrap();
    assert_eq!(w.sql_i64(kept, contract).await, 1);
    w.change(&input).await.unwrap();
    w.db.drop_database().await;
}

#[tokio::test]
async fn who_may_change_a_salary() {
    let w = world().await;
    let date = day(2027, 2, 1);
    let mut input = w.form(date).await;
    input.basic_salary = Money::from_halalas(BASIC + 5);
    // No pay figure and no change without the rights; another company finds nobody.
    for who in [&w.manager, &w.employee] {
        let error = salary::salary_on(&w.module, &caller(who), w.person, None)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden);
        let error = w.change_as(who, w.person, &input).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden);
    }
    let error = salary::salary_on(&w.module, &caller(&w.stranger), w.person, None)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = w
        .change_as(&w.stranger, w.person, &input)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);

    // Never his own salary, whoever he is.
    let own = salary::salary_on(&w.module, &caller(&w.hr), w.own, Some(civil(date)))
        .await
        .unwrap();
    let mut mine = filled(&own);
    mine.basic_salary = Money::from_halalas(BASIC * 2);
    let error = w.change_as(&w.hr, w.own, &mine).await.unwrap_err();
    assert_problem(
        &error,
        ErrorCode::Conflict,
        &[("employee_id", "OWN_RECORD")],
    );
    w.change_as(&w.officer, w.own, &mine).await.unwrap();

    // The HR officer changes contract pay, as on the contract; a recurring allowance needs its own right.
    let seen = salary::salary_on(&w.module, &caller(&w.officer), w.person, Some(civil(date)))
        .await
        .unwrap();
    assert!(!seen.can_change_allowances);
    let mut with_allowance = input.clone();
    with_allowance.allowances.push(SalaryAllowanceInput {
        name_ar: Some("بدل جوال".to_owned()),
        amount: Money::from_halalas(1_000),
        ..SalaryAllowanceInput::default()
    });
    let error = w
        .change_as(&w.officer, w.person, &with_allowance)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    for (reason, basic, field, code) in [
        (" ab ", 1, "reason", "LENGTH"),
        ("Synthetic", -1, "basic_salary", "NEGATIVE"),
        ("Synthetic", 100_000_000_001, "basic_salary", "OUT_OF_RANGE"),
    ] {
        let mut wrong = input.clone();
        wrong.reason = reason.to_owned();
        wrong.basic_salary = Money::from_halalas(basic);
        let error = w.change_as(&w.officer, w.person, &wrong).await.unwrap_err();
        assert_problem(&error, ErrorCode::ValidationFailed, &[(field, code)]);
    }
    w.change_as(&w.officer, w.person, &input).await.unwrap();
    w.db.drop_database().await;
}

/// Dates around the real today: the contract decisions read the clock of the database.
#[tokio::test]
async fn the_contract_its_edit_and_its_renewal_after_a_change() {
    let w = world().await;
    let today = Utc::now().date_naive();
    let end = today.checked_add_days(Days::new(40)).unwrap();
    let from = today.checked_add_days(Days::new(20)).unwrap();
    w.execute(
        "UPDATE contracts SET contract_type = 'FIXED', end_date = $2 WHERE employee_id = $1",
        w.person,
        end,
    )
    .await;
    let hr = caller(&w.hr);
    let ctx = people::Ctx {
        database: w.db.app_user(),
        keyring: None,
        caller: &hr,
    };
    let past = today.checked_sub_days(Days::new(10)).unwrap();
    let id = w.new_basic(past, 640_000).await.salary.contract_id;
    w.new_basic(from, 660_000).await;

    // The contract shows what is paid today and is one contract with its own dates.
    let listed = contracts::list(&ctx, w.person).await.unwrap().items;
    assert_eq!(listed.len(), 1);
    let contract = &listed[0];
    assert_eq!(contract.basic_salary.halalas(), 640_000);
    assert_eq!(contract.total_salary.halalas(), 640_000 + HOUSING);
    assert!(contract.pay_is_dated);
    assert_eq!(
        (contract.start_date, contract.end_date),
        (civil(day(2020, 1, 1)), Some(civil(end)))
    );
    // Saved back as it was shown, with other hours: the pay of every date stays. Another amount is refused.
    let mut edit = ContractInput {
        contract_type: contract.contract_type,
        start_date: contract.start_date,
        end_date: contract.end_date,
        probation_end_date: None,
        weekly_hours: 40,
        basic_salary: contract.basic_salary,
        housing_allowance: contract.housing_allowance,
        other_allowances: contract.other_allowances,
        employment_kind: None,
        work_days_per_week: None,
        eos_applies: None,
    };
    let saved = contracts::update(&ctx, &meta(), w.person, id, &edit)
        .await
        .unwrap();
    assert_eq!(
        (saved.weekly_hours, saved.basic_salary.halalas()),
        (40, 640_000)
    );
    assert_eq!(w.on(day(2026, 1, 1)).await.basic_salary.halalas(), BASIC);
    edit.basic_salary = Money::from_halalas(BASIC);
    let error = contracts::update(&ctx, &meta(), w.person, id, &edit)
        .await
        .unwrap_err();
    assert_problem(
        &error,
        ErrorCode::Conflict,
        &[("basic_salary", "PAY_CHANGED_FROM_DATE")],
    );

    // The review still finds the contract, and the renewal goes on with the pay of the last day.
    let list = contract_reviews::list(&ctx, &NoPauses, None).await.unwrap();
    assert_eq!(list.items.len(), 1);
    assert_eq!(list.items[0].contract_id, id);
    contract_reviews::decide(
        &ctx,
        &NoPauses,
        &meta(),
        &ContractDecisionInput {
            employee_id: w.person,
            contract_id: id,
            subject: ReviewSubject::ContractEnd,
            decision: ReviewDecision::Renew,
            reason: "Synthetic renewal".to_owned(),
            last_working_day: None,
            renewal: Some(RenewalInput::default()),
        },
        None,
    )
    .await
    .unwrap();
    let next = end.succ_opt().unwrap();
    let renewed = w.on(next).await;
    assert_ne!(renewed.contract_id, id);
    assert_eq!(renewed.basic_salary.halalas(), 660_000);
    // The renewal is pay recorded for later; a change of the new contract stays in the new contract.
    assert_eq!(w.on(end).await.later[0].kind, LaterSalaryKind::Contract);
    w.new_basic(next, 700_000).await;
    assert_eq!(w.on(end).await.basic_salary.halalas(), 660_000);
    assert_eq!(w.on(next).await.basic_salary.halalas(), 700_000);
    w.db.drop_database().await;
}

/// q970-2: a later change that moved only an allowance, or only the housing, never brings the old basic back.
#[tokio::test]
async fn a_later_change_keeps_only_what_it_moved() {
    let w = world().await;
    w.allowance("بدل جوال", 10_000, day(2027, 1, 1), None).await;
    // April ends the allowance, May moves the housing.
    let mut april = w.form(day(2027, 4, 1)).await;
    april.allowances[0].amount = Money::ZERO;
    w.change(&april).await.unwrap();
    let mut may = w.form(day(2027, 5, 1)).await;
    may.housing_allowance = Money::from_halalas(200_000);
    w.change(&may).await.unwrap();

    let mut march = w.form(day(2027, 3, 1)).await;
    let moved: Vec<_> = w
        .on(day(2027, 3, 1))
        .await
        .later
        .into_iter()
        .map(|later| {
            assert_eq!(later.kind, LaterSalaryKind::SalaryChange);
            let amounts: Vec<_> = later
                .amounts
                .iter()
                .map(|a| (a.part, a.amount.halalas()))
                .collect();
            (later.effective_from, amounts)
        })
        .collect();
    assert_eq!(
        moved,
        vec![
            (civil(day(2027, 4, 1)), vec![(SalaryPart::Allowance, 0)]),
            (
                civil(day(2027, 5, 1)),
                vec![(SalaryPart::HousingAllowance, 200_000)]
            ),
        ]
    );
    march.basic_salary = Money::from_halalas(650_000);
    march.housing_allowance = Money::from_halalas(170_000);
    let error = w.change(&march).await.unwrap_err();
    assert_eq!(error.details[0].code, "LATER_PAY_EXISTS");
    march.keep_later_changes = true;
    w.change(&march).await.unwrap();
    for (date, basic, housing, phone) in [
        (day(2027, 2, 28), BASIC, HOUSING, 1),
        (day(2027, 3, 31), 650_000, 170_000, 1),
        (day(2027, 4, 1), 650_000, 170_000, 0),
        (day(2027, 5, 1), 650_000, 200_000, 0),
    ] {
        let read = w.on(date).await;
        assert_eq!(
            (
                read.basic_salary.halalas(),
                read.housing_allowance.halalas(),
                read.allowances.len()
            ),
            (basic, housing, phone),
            "{date}"
        );
    }
    // Payroll reads the same for the later month.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let paid = people::payroll::employees_for_period(
        &mut tx,
        w.entity,
        day(2027, 5, 1),
        day(2027, 5, 31),
        Some(w.person),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let pay = paid[0].contract.as_ref().unwrap();
    assert_eq!(
        (pay.basic_salary, pay.housing_allowance),
        (650_000, 200_000)
    );
    w.db.drop_database().await;
}

/// q970-1: he left before the raise came, so no letter names it.
#[tokio::test]
async fn a_letter_never_shows_a_raise_after_the_last_working_day() {
    let w = world().await;
    w.new_basic(day(2027, 5, 1), 800_000).await;
    let basic = async |on: NaiveDate| {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let facts = people::letters::letter_facts(&mut tx, w.person, on)
            .await
            .unwrap()
            .unwrap();
        tx.commit().await.unwrap();
        facts.contract.unwrap().basic_salary
    };
    assert_eq!(basic(day(2027, 6, 1)).await, 800_000);
    w.execute(
        "UPDATE employees SET end_date = $2, status = 'INACTIVE' WHERE id = $1",
        w.person,
        day(2027, 4, 15),
    )
    .await;
    assert_eq!(basic(day(2027, 6, 1)).await, BASIC);
    w.db.drop_database().await;
}

/// q970-4, around the real today: the contract is ended before a change that was in force already.
#[tokio::test]
async fn a_contract_ended_before_a_change_neither_pays_it_nor_tells_a_salary_change() {
    let w = world().await;
    let today = Utc::now().date_naive();
    let raised = today.checked_sub_days(Days::new(10)).unwrap();
    let end = today.checked_sub_days(Days::new(12)).unwrap();
    let id = w.new_basic(raised, 700_000).await.salary.contract_id;
    let hr = caller(&w.hr);
    let ctx = people::Ctx {
        database: w.db.app_user(),
        keyring: None,
        caller: &hr,
    };
    let shown = contracts::list(&ctx, w.person)
        .await
        .unwrap()
        .items
        .remove(0);
    assert_eq!(shown.basic_salary.halalas(), 700_000);
    let saved = contracts::update(
        &ctx,
        &meta(),
        w.person,
        id,
        &ContractInput {
            contract_type: ContractType::Fixed,
            start_date: shown.start_date,
            end_date: Some(civil(end)),
            probation_end_date: None,
            weekly_hours: shown.weekly_hours,
            basic_salary: shown.basic_salary,
            housing_allowance: shown.housing_allowance,
            other_allowances: shown.other_allowances,
            employment_kind: None,
            work_days_per_week: None,
            eos_applies: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(saved.basic_salary.halalas(), BASIC);
    let line = &events::list(&ctx, w.person).await.unwrap().items[0];
    assert_eq!(line.event_type, EmploymentEventType::ContractChange);
    assert!(line.changes.iter().any(|c| c.field == "end_date"));
    assert!(line.changes.iter().all(|c| c.field != "basic_salary"));

    // The person has no last working day yet, and the period runs past the change.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let paid = people::payroll::employees_for_period(&mut tx, w.entity, end, today, Some(w.person))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(paid[0].contract.as_ref().unwrap().basic_salary, BASIC);
    assert!(w.on(end).await.later.is_empty());
    w.db.drop_database().await;
}

/// The rights of the role without `payroll.run.read`.
struct NoRuns;

impl AccessControl for NoRuns {
    fn grants<'a>(
        &'a self,
        tx: &'a mut db::TenantTx,
        principal: &'a Principal,
        permission: Permission,
    ) -> GrantsFuture<'a> {
        if permission == payroll::RUN_READ {
            return Box::pin(async { Ok(Grants::none()) });
        }
        ACCESS.grants(tx, principal, permission)
    }
}

/// q970-5: the history tells an allowance only to those who may see payroll.
#[tokio::test]
async fn the_history_shows_allowances_only_to_payroll_readers() {
    let w = world().await;
    let mut input = w.form(day(2027, 3, 1)).await;
    input.basic_salary = Money::from_halalas(650_000);
    input.allowances.push(SalaryAllowanceInput {
        name_ar: Some("بدل جوال".to_owned()),
        amount: Money::from_halalas(5_000),
        ..SalaryAllowanceInput::default()
    });
    w.change(&input).await.unwrap();
    let fields = async |access: &dyn AccessControl| {
        let who = Caller {
            principal: w.hr,
            access,
        };
        let ctx = people::Ctx {
            database: w.db.app_user(),
            keyring: None,
            caller: &who,
        };
        let line = events::list(&ctx, w.person).await.unwrap().items.remove(0);
        assert_eq!(line.event_type, EmploymentEventType::SalaryChange);
        line.changes
            .into_iter()
            .map(|c| c.field)
            .collect::<Vec<_>>()
    };
    let all = fields(&ACCESS).await;
    assert_eq!(all.len(), 2);
    assert!(all[1].starts_with("allowance:"));
    assert_eq!(fields(&NoRuns).await, vec!["basic_salary".to_owned()]);
    w.db.drop_database().await;
}

/// b970-2, the reviewer's three steps for every kind of amount: a raise from March, the same brought forward to
/// February, February put right again. March keeps what was entered for it, and the confirmation names it.
#[tokio::test]
async fn a_raise_that_was_entered_survives_every_earlier_change() {
    let w = world().await;
    w.allowance("بدل جوال", 10_000, day(2027, 1, 1), None).await;
    let phone = w.on(day(2027, 1, 1)).await.allowances[0].code.clone();
    let (feb, mar) = (day(2027, 2, 1), day(2027, 3, 1));
    type Set = fn(&mut EmployeeSalaryChangeInput, i64);
    let parts: [(&str, Set, SalaryPart, i64); 4] = [
        (
            "BASIC",
            |i, a| i.basic_salary = Money::from_halalas(a),
            SalaryPart::BasicSalary,
            BASIC,
        ),
        (
            "HOUSING",
            |i, a| i.housing_allowance = Money::from_halalas(a),
            SalaryPart::HousingAllowance,
            HOUSING,
        ),
        (
            "OTHER",
            |i, a| i.other_allowances = Money::from_halalas(a),
            SalaryPart::OtherAllowances,
            0,
        ),
        (
            &phone,
            |i, a| i.allowances[0].amount = Money::from_halalas(a),
            SalaryPart::Allowance,
            10_000,
        ),
    ];
    let mut wanted = BTreeMap::new();
    for (code, set, part, old) in parts {
        let raised = old + 100_000;
        for (from, amount) in [(mar, raised), (feb, raised), (feb, old)] {
            let mut input = w.form(from).await;
            set(&mut input, amount);
            if from == feb {
                let later = w.on(feb).await.later;
                let named = later.iter().flat_map(|l| &l.amounts);
                let named: Vec<i64> = named
                    .filter(|a| a.part == part)
                    .map(|a| a.amount.halalas())
                    .collect();
                assert_eq!(named, vec![raised], "{code}");
                input.keep_later_changes = true;
            }
            let done = w.change(&input).await.unwrap();
            assert!(done.moved_later.is_empty(), "{code}");
        }
        wanted.insert(code.to_owned(), raised);
    }
    let run = w.calculated("2027-03").await;
    assert_eq!(w.earnings(run).await, wanted);

    // The same for an allowance that March ends: taken away and given again in February, March still ends it.
    let mut end = w.form(mar).await;
    end.allowances[0].amount = Money::ZERO;
    w.change(&end).await.unwrap();
    let mut away = w.form(feb).await;
    away.allowances[0].amount = Money::ZERO;
    away.keep_later_changes = true;
    w.change(&away).await.unwrap();
    let mut again = w.form(feb).await;
    let of_march: Vec<_> = w.on(feb).await.later[0]
        .amounts
        .iter()
        .map(|a| (a.part, a.amount.halalas()))
        .collect();
    assert_eq!(of_march.last(), Some(&(SalaryPart::Allowance, 0)));
    again.allowances.push(SalaryAllowanceInput {
        name_ar: Some("بدل جوال".to_owned()),
        amount: Money::from_halalas(30_000),
        ..SalaryAllowanceInput::default()
    });
    again.keep_later_changes = true;
    w.change(&again).await.unwrap();
    assert_eq!(w.on(feb).await.allowances[0].amount.halalas(), 30_000);
    w.calculate(run).await;
    wanted.remove(&phone);
    assert_eq!(w.earnings(run).await, wanted);
    w.db.drop_database().await;
}

/// q970-12: the later dates that a change moves are in the answer and in the history. A renewal is never moved.
#[tokio::test]
async fn the_dates_a_change_moves_are_named_and_a_renewal_keeps_its_pay() {
    let w = world().await;
    let hr = caller(&w.hr);
    let ctx = people::Ctx {
        database: w.db.app_user(),
        keyring: None,
        caller: &hr,
    };
    w.execute(
        "UPDATE contracts SET contract_type = 'FIXED', end_date = $2 WHERE employee_id = $1",
        w.person,
        day(2027, 6, 30),
    )
    .await;
    contracts::create(
        &ctx,
        &meta(),
        w.person,
        &ContractInput {
            contract_type: ContractType::Indefinite,
            start_date: civil(day(2027, 7, 1)),
            end_date: None,
            probation_end_date: None,
            weekly_hours: 48,
            basic_salary: Money::from_halalas(BASIC),
            housing_allowance: Money::from_halalas(HOUSING),
            other_allowances: Money::ZERO,
            employment_kind: None,
            work_days_per_week: None,
            eos_applies: None,
        },
    )
    .await
    .unwrap();
    // Housing alone, from May in the first contract and from September in the renewal.
    for from in [day(2027, 5, 1), day(2027, 9, 1)] {
        let mut housing = w.form(from).await;
        housing.housing_allowance = Money::from_halalas(200_000);
        housing.keep_later_changes = true;
        assert!(w.change(&housing).await.unwrap().moved_later.is_empty());
    }
    for (from, moved) in [
        (day(2027, 3, 1), day(2027, 5, 1)),
        (day(2027, 8, 1), day(2027, 9, 1)),
    ] {
        let mut raise = w.form(from).await;
        raise.basic_salary = Money::from_halalas(650_000);
        raise.keep_later_changes = true;
        let done = w.change(&raise).await.unwrap();
        let named: Vec<_> = done
            .moved_later
            .iter()
            .map(|m| {
                (
                    m.effective_from,
                    m.basic_salary.halalas(),
                    m.housing_allowance.halalas(),
                )
            })
            .collect();
        assert_eq!(named, vec![(civil(moved), 650_000, 200_000)]);
        let lines = events::list(&ctx, w.person).await.unwrap().items;
        let line = lines
            .iter()
            .find(|l| l.id == done.history_event_id)
            .unwrap();
        let fields: Vec<_> = line
            .changes
            .iter()
            .map(|c| (c.field.clone(), c.after.clone().unwrap()))
            .collect();
        assert_eq!(
            fields,
            vec![
                ("basic_salary".to_owned(), "650000".to_owned()),
                (format!("later:{moved}:basic_salary"), "650000".to_owned()),
            ]
        );
    }
    let july = w.on(day(2027, 7, 1)).await;
    assert_eq!(
        (
            july.basic_salary.halalas(),
            july.housing_allowance.halalas()
        ),
        (BASIC, HOUSING)
    );
    w.db.drop_database().await;
}

/// q970-10: the contract ends before a recorded change; the month pays neither its basic nor its allowance.
#[tokio::test]
async fn an_allowance_stops_where_the_pay_of_the_contract_stops() {
    let w = world().await;
    let mut input = w.form(day(2027, 3, 15)).await;
    input.basic_salary = Money::from_halalas(700_000);
    input.allowances.push(SalaryAllowanceInput {
        name_ar: Some("بدل جوال".to_owned()),
        amount: Money::from_halalas(5_000),
        ..SalaryAllowanceInput::default()
    });
    w.change(&input).await.unwrap();
    let run = w.calculated("2027-03").await;
    assert_eq!(w.earnings(run).await.len(), 3);
    w.execute(
        "UPDATE contracts SET contract_type = 'FIXED', end_date = $2 WHERE employee_id = $1",
        w.person,
        day(2027, 3, 10),
    )
    .await;
    w.calculate(run).await;
    assert_eq!(
        w.earnings(run).await,
        expected(&[("BASIC", BASIC), ("HOUSING", HOUSING)])
    );
    w.db.drop_database().await;
}

/// splitmix64: small, seeded, the same everywhere.
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        usize::try_from((z ^ (z >> 31)) % n as u64).unwrap()
    }
}

/// Basic, housing, other, phone allowance (0 = not paid).
type Paid = [i64; 4];

/// "The amount on day D is the last one entered for a date on or before D, in the order of the dates; the later entry wins
/// on the same date." An amount that is sent back as the form showed it was not entered.
#[derive(Default)]
struct Model {
    start: Paid,
    entered: BTreeMap<NaiveDate, [Option<i64>; 4]>,
}

impl Model {
    fn on(&self, day: NaiveDate) -> Paid {
        let mut paid = self.start;
        for (_, entered) in self.entered.range(..=day) {
            for (now, new) in paid.iter_mut().zip(entered) {
                *now = new.unwrap_or(*now);
            }
        }
        paid
    }

    fn enter(&mut self, day: NaiveDate, wanted: Paid) {
        let shown = self.on(day);
        let entered = self.entered.entry(day).or_default();
        for part in 0..4 {
            if wanted[part] != shown[part] {
                entered[part] = Some(wanted[part]);
            }
        }
    }
}

fn paid(read: &EmployeeSalary) -> Paid {
    assert!(
        read.allowances.len() <= 1,
        "an allowance is paid twice: {read:?}"
    );
    [
        read.basic_salary.halalas(),
        read.housing_allowance.halalas(),
        read.other_allowances.halalas(),
        read.allowances.first().map_or(0, |a| a.amount.halalas()),
    ]
}

/// Generated sequences of changes, few amounts and few dates so that equal amounts, corrections and long chains are common.
/// After every step every date is compared with the model, and the confirmation with everything entered for later.
/// `SALARY_SEQUENCES=<first>..<last>` runs other seeds.
#[tokio::test]
async fn generated_changes_pay_what_was_entered_last() {
    const STEPS: usize = 14;
    let seeds = std::env::var("SALARY_SEQUENCES").unwrap_or_else(|_| "0..16".to_owned());
    let (first, last) = seeds.split_once("..").unwrap();
    let mut w = world().await;
    let all_dates = [
        day(2027, 2, 1),
        day(2027, 3, 1),
        day(2027, 3, 15),
        day(2027, 5, 1),
        day(2027, 6, 1),
        day(2027, 8, 1),
    ];
    let amounts: [[i64; 3]; 4] = [
        [BASIC, 700_000, 800_000],
        [HOUSING, 0, 200_000],
        [0, 10_000, 20_000],
        [0, 0, 7_000],
    ];
    let mut changes = 0;
    for seed in first.parse::<u64>().unwrap()..last.parse().unwrap() {
        let mut dice = Dice(seed);
        // Two dates: the same ones again and again. Six: long chains.
        let dates = &all_dates[..2 + dice.below(5)];
        // A new person for every sequence.
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        w.person = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', '2020-01-01', $3) RETURNING id",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(format!("G{seed}"))
        .bind(w.entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
             housing_allowance) VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', 48, $3, $4)",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(w.person)
        .bind(BASIC)
        .bind(HOUSING)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let mut model = Model {
            start: [BASIC, HOUSING, 0, 0],
            ..Model::default()
        };
        let mut told = Vec::new();
        for _ in 0..STEPS {
            let date = dates[dice.below(dates.len())];
            let shown = w.on(date).await;
            let now = paid(&shown);
            let mut wanted = now;
            for part in 0..4 {
                if dice.below(5) < 2 {
                    wanted[part] = amounts[part][dice.below(3)];
                }
            }
            if wanted == now {
                continue;
            }
            told.push((date, wanted));
            // The confirmation: every amount entered for a later date, and nothing else.
            let mut named: BTreeMap<NaiveDate, [Option<i64>; 4]> = BTreeMap::new();
            for later in &shown.later {
                let entry = named.entry(later.effective_from.as_naive()).or_default();
                for amount in &later.amounts {
                    let part = match amount.part {
                        SalaryPart::BasicSalary => 0,
                        SalaryPart::HousingAllowance => 1,
                        SalaryPart::OtherAllowances => 2,
                        SalaryPart::Allowance => 3,
                    };
                    assert_eq!(entry[part].replace(amount.amount.halalas()), None);
                }
            }
            let entered: BTreeMap<_, _> = model
                .entered
                .iter()
                .filter(|(day, _)| **day > date)
                .map(|(day, entered)| (*day, *entered))
                .collect();
            assert_eq!(named, entered, "seed {seed}, confirmation of {told:?}");

            let mut input = filled(&shown);
            input.basic_salary = Money::from_halalas(wanted[0]);
            input.housing_allowance = Money::from_halalas(wanted[1]);
            input.other_allowances = Money::from_halalas(wanted[2]);
            match input.allowances.first_mut() {
                Some(phone) => phone.amount = Money::from_halalas(wanted[3]),
                None if wanted[3] > 0 => input.allowances.push(SalaryAllowanceInput {
                    name_ar: Some("بدل جوال".to_owned()),
                    amount: Money::from_halalas(wanted[3]),
                    ..SalaryAllowanceInput::default()
                }),
                None => {}
            }
            input.keep_later_changes = true;
            let before: Vec<Paid> = dates.iter().map(|day| model.on(*day)).collect();
            let done = w.change(&input).await.unwrap();
            changes += 1;
            model.enter(date, wanted);
            let mut moved = Vec::new();
            for (day, before) in dates.iter().zip(before) {
                let now = model.on(*day);
                assert_eq!(
                    paid(&w.on(*day).await),
                    now,
                    "seed {seed}, {day} after {told:?}"
                );
                if *day > date && now[..3] != before[..3] && model.entered.contains_key(day) {
                    moved.push(*day);
                }
            }
            let named: Vec<_> = done
                .moved_later
                .iter()
                .map(|m| m.effective_from.as_naive())
                .collect();
            assert_eq!(named, moved, "seed {seed}, moved by {told:?}");
        }
        // Payroll reads the same as the form.
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        for (from, to) in
            [(3, 31), (6, 30), (8, 31)].map(|(m, d)| (day(2027, m, 1), day(2027, m, d)))
        {
            let read =
                people::payroll::employees_for_period(&mut tx, w.entity, from, to, Some(w.person))
                    .await
                    .unwrap();
            let pay = read[0].contract.unwrap();
            assert_eq!(
                [
                    pay.basic_salary,
                    pay.housing_allowance,
                    pay.other_allowances
                ],
                model.on(to)[..3],
                "seed {seed}, payroll of {to} after {told:?}"
            );
        }
        tx.commit().await.unwrap();
    }
    assert!(changes > 0);
    w.db.drop_database().await;
}

impl World {
    async fn preview_as(
        &self,
        who: &Principal,
        employee: Uuid,
        input: &EmployeeSalaryChangeInput,
    ) -> Result<EmployeeSalaryChangePreview, AppError> {
        salary_preview::preview(&self.module, &caller(who), employee, input).await
    }

    /// A new basic salary from `date`, without a reason, as the form asks while it is filled in.
    async fn owed(
        &self,
        date: NaiveDate,
        basic: i64,
    ) -> Result<EmployeeSalaryChangePreview, AppError> {
        let mut input = self.form(date).await;
        input.basic_salary = Money::from_halalas(basic);
        input.reason = String::new();
        self.preview_as(&self.hr, self.person, &input).await
    }

    /// (English name, amount) of the lines that pay him differences of earlier months: by month and name.
    async fn differences_in(&self, run: Uuid) -> Vec<(String, i64)> {
        let slip: serde_json::Value = serde_json::from_str(&self.payslip(run).await).unwrap();
        let mut lines: Vec<_> = slip["lines"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|line| line["code"] == "CORRECTION_ADDED")
            .map(|line| {
                let month = line["correction"]["month"].as_str().unwrap().to_owned();
                let name = line["name_en"].as_str().unwrap().to_owned();
                (month, name, line["amount"].as_i64().unwrap())
            })
            .collect();
        lines.sort();
        lines
            .into_iter()
            .map(|(_, name, amount)| (name, amount))
            .collect()
    }

    /// Somebody who may open a locked run again: no role that comes with the system may.
    async fn reopener(&self) -> Principal {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        let role: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (tenant_id, code, name_ar, name_en) VALUES ($1, 'run_reopener', 'دور', 'Custom') RETURNING id",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        for code in ["payroll.run.read", "payroll.run.reopen"] {
            sqlx::query(
                "INSERT INTO role_permissions (tenant_id, role_id, permission_code) VALUES ($1, $2, $3)",
            )
            .bind(self.tenant.tenant_id.as_uuid())
            .bind(role)
            .bind(code)
            .execute(&mut *tx)
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();
        access::testing::member(
            self.db.migrator(),
            self.db.app_user(),
            self.tenant,
            &[("run_reopener", access::DataScope::All)],
        )
        .await
    }

    /// January, closed, with two hours of overtime that were paid by hand.
    async fn january_with_hours_by_hand(&self) -> Uuid {
        let by = caller(&self.hr);
        let items = attendance_items::list(&self.module, &by, None)
            .await
            .unwrap();
        let overtime = items.items.iter().find(|i| i.code == "OVERTIME").unwrap();
        let way = AttendanceItemInput {
            expected_version: overtime.version,
            payment_way: Some(Some(PaymentWay::OutsideRun)),
            ..AttendanceItemInput::default()
        };
        attendance_items::set(&self.module, &by, &meta(), "OVERTIME", None, &way)
            .await
            .unwrap();
        let january = self.run("2027-01").await;
        self.entry(
            january,
            RunEntryInput {
                overtime_minutes: Some(120),
                payment_way: Some(EntryPaymentWay::OutsideRun),
                ..entry(EntryKind::Overtime)
            },
        )
        .await;
        self.calculate(january).await;
        self.move_to(january, RunStatus::Locked).await;
        january
    }

    /// The amount is due in the list of what the locked run does not pay, and is recorded as paid by hand once (T-0280 S3m-3).
    async fn recorded_once_by_hand(&self, run: Uuid, code: &str, amount: i64) {
        use payroll::outside_payments::{
            self, OutsidePaymentInput, OutsidePaymentStatus, OutsidePaymentTarget,
        };
        let status = async || {
            let all = outside_payments::list(&self.module, &caller(&self.hr), run).await;
            let found = all.unwrap().items.into_iter();
            let found: Vec<_> = found.filter(|one| one.code == code).collect();
            let [one] = &found[..] else {
                panic!("one amount of {code}");
            };
            assert_eq!(one.employee.employee_id, self.person);
            one.status
        };
        let input = || OutsidePaymentInput {
            items: vec![OutsidePaymentTarget {
                employee_id: self.person,
                code: code.to_owned(),
                expected_amount: Money::from_halalas(amount),
            }],
            paid_on: CivilDate::from_ymd(2026, 12, 28).unwrap(),
            reference: None,
            idempotency_key: Uuid::now_v7(),
        };
        let record = async |input: OutsidePaymentInput| {
            let by = caller(&self.hr);
            outside_payments::record(&self.module, &by, &meta(), run, &input).await
        };
        assert_eq!(status().await, OutsidePaymentStatus::Due);
        record(input()).await.unwrap();
        assert_eq!(status().await, OutsidePaymentStatus::Paid);
        let again = record(input()).await.unwrap_err();
        assert_eq!(again.details[0].code, "ALREADY_PAID");
    }

    /// (code, halalas) of what HR pays him by hand beside the run, by its payslip.
    async fn by_hand_in(&self, run: Uuid) -> Vec<(String, i64)> {
        let slip: serde_json::Value = serde_json::from_str(&self.payslip(run).await).unwrap();
        let outside = slip["facts"]["outside_run"].as_array().cloned();
        let of = |one: &serde_json::Value| {
            (
                one["code"].as_str().unwrap().to_owned(),
                one["amount"].as_i64().unwrap(),
            )
        };
        outside.unwrap_or_default().iter().map(of).collect()
    }

    async fn typed_on_paid(
        &self,
        run: Uuid,
        code: &str,
    ) -> Result<PayslipCorrectionPreview, AppError> {
        let draft = one_day_on_paid(code);
        corrections::preview(&self.module, &caller(&self.hr), run, self.person, &draft).await
    }

    async fn entry(&self, run: Uuid, input: RunEntryInput) {
        let input = RunEntryInput {
            employee_id: self.person,
            note: Some("Synthetic".to_owned()),
            ..input
        };
        payroll::runs::add_entry(&self.module, &caller(&self.hr), &meta(), run, &input)
            .await
            .unwrap();
    }
}

/// One day typed by hand, starting from what was paid.
fn one_day_on_paid(code: &str) -> PayslipCorrectionDraft {
    PayslipCorrectionDraft {
        start_from: Some(PayslipCorrectionStart::Paid),
        keep: None,
        lines: Some(vec![PayslipCorrectedLine {
            code: code.to_owned(),
            days: Some(1),
            minutes: None,
            amount: None,
        }]),
    }
}

fn entry(kind: EntryKind) -> RunEntryInput {
    RunEntryInput {
        employee_id: Uuid::nil(),
        kind,
        code: None,
        name_ar: None,
        name_en: None,
        amount: None,
        overtime_minutes: None,
        days: None,
        note: None,
        idempotency_key: None,
        consent_on: None,
        reason: None,
        payment_way: None,
    }
}

/// T-0280 S7: every closed month at the old and at the new pay, from what its payslip counted; nothing is stored.
#[tokio::test]
async fn a_raise_in_closed_months_shows_what_each_of_them_owes() {
    let w = world().await;
    let january = w.run("2027-01").await;
    for input in [
        RunEntryInput {
            overtime_minutes: Some(120),
            ..entry(EntryKind::Overtime)
        },
        RunEntryInput {
            days: Some(2),
            ..entry(EntryKind::Deduction)
        },
        RunEntryInput {
            code: Some("BONUS".to_owned()),
            amount: Some(Money::from_halalas(50_000)),
            ..entry(EntryKind::Addition)
        },
    ] {
        w.entry(january, input).await;
    }
    w.calculate(january).await;
    w.move_to(january, RunStatus::Locked).await;
    let february = w.calculated("2027-02").await;
    w.move_to(february, RunStatus::Locked).await;
    let march = w.calculated("2027-03").await;
    let slips = [w.payslip(january).await, w.payslip(february).await];
    let from = day(2026, 12, 15);
    let version = w.on(from).await.version;

    let owed = w.owed(from, 720_000).await.unwrap();
    let months: Vec<_> = owed
        .months
        .iter()
        .map(|m| {
            let items: Vec<_> = m
                .items
                .iter()
                .map(|i| {
                    assert!(!i.name_ar.is_empty() && !i.name_en.is_empty());
                    (
                        i.code.as_str(),
                        i.before.halalas(),
                        i.now.halalas(),
                        i.difference.halalas(),
                    )
                })
                .collect();
            (m.run_id, m.month.as_str(), items, m.difference.halalas())
        })
        .collect();
    // An hour of overtime is 31.25 and half of 25.00, then 36.25 and half of 30.00; a day taken off 250.00, then 290.00.
    assert_eq!(
        months,
        vec![
            (
                january,
                "2027-01",
                vec![
                    ("BASIC", 600_000, 720_000, 120_000),
                    ("OVERTIME", 8_750, 10_250, 1_500),
                    ("WORK_DAYS_DEDUCTED", 50_000, 58_000, -8_000),
                ],
                113_500
            ),
            (
                february,
                "2027-02",
                vec![("BASIC", 600_000, 720_000, 120_000)],
                120_000
            ),
        ]
    );
    assert_eq!(owed.total.halalas(), 233_500);
    for month in &owed.months {
        assert!(month.outside_run.is_none() && !month.paid_differs);
    }
    for month in &owed.months {
        assert_eq!(
            month.insurable_wage_before.map(Money::halalas),
            Some(750_000)
        );
        assert_eq!(month.insurable_wage_now.map(Money::halalas), Some(870_000));
    }
    let left_out: Vec<_> = owed
        .not_calculated
        .iter()
        .map(|m| (m.month.as_str(), m.reason))
        .collect();
    assert_eq!(left_out, vec![("2026-12", NotCalculatedReason::NoRun)]);

    // Nothing was kept: not the pay, no history, no run to calculate again.
    assert_eq!(w.on(from).await.version, version);
    let changes = "SELECT (SELECT count(*) FROM contract_pay_changes) + (SELECT count(*) FROM employment_events \
                   WHERE employee_id = $1 AND event_type = 'SALARY_CHANGE')";
    assert_eq!(w.sql_i64(changes, w.person).await, 0);
    assert!(!w.needs_recalculation(march).await);
    assert_eq!([w.payslip(january).await, w.payslip(february).await], slips);

    // From the second day of February on only that month; after the closed months nothing.
    let owed = w.owed(day(2027, 2, 2), 720_000).await.unwrap();
    assert_eq!(owed.months.len(), 1);
    assert_eq!(owed.total.halalas(), 120_000);
    let owed = w.owed(day(2027, 3, 1), 720_000).await.unwrap();
    assert!(owed.months.is_empty() && owed.not_calculated.is_empty());
    assert_eq!(owed.total, Money::ZERO);

    // A new allowance is owed too. Saving is still refused.
    let mut input = w.form(day(2027, 2, 1)).await;
    input.allowances.push(SalaryAllowanceInput {
        name_ar: Some("بدل جوال".to_owned()),
        amount: Money::from_halalas(30_000),
        ..SalaryAllowanceInput::default()
    });
    let owed = w.preview_as(&w.hr, w.person, &input).await.unwrap();
    assert_eq!(owed.total.halalas(), 30_000);
    assert_eq!(owed.months[0].items[0].name_ar, "بدل جوال");
    let error = w.change(&input).await.unwrap_err();
    assert_problem(
        &error,
        ErrorCode::Conflict,
        &[
            ("effective_from", "MONTH_CLOSED"),
            ("closed_month:2027-02", "LOCKED"),
        ],
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_raise_in_a_closed_month_is_refused_or_names_what_it_leaves_out() {
    let w = world().await;
    let january = w.calculated("2027-01").await;
    w.move_to(january, RunStatus::Locked).await;
    let first = day(2027, 1, 1);
    // Less pay is never taken back from a closed month.
    let error = w.owed(first, BASIC - 1).await.unwrap_err();
    assert_problem(
        &error,
        ErrorCode::Conflict,
        &[
            ("salary", "LOWERED_IN_CLOSED_MONTH"),
            ("closed_month:2027-01", "LOWERED"),
        ],
    );
    let mut stale = w.form(day(2027, 1, 2)).await;
    stale.effective_from = civil(first);
    stale.basic_salary = Money::from_halalas(BASIC + 1);
    let error = w.preview_as(&w.hr, w.person, &stale).await.unwrap_err();
    assert_problem(
        &error,
        ErrorCode::Conflict,
        &[("expected_version", "STALE_VERSION")],
    );

    // Rights, and never one's own.
    let mut input = w.form(first).await;
    input.basic_salary = Money::from_halalas(BASIC + 1);
    for (who, code) in [
        (&w.manager, ErrorCode::Forbidden),
        (&w.employee, ErrorCode::Forbidden),
        (&w.stranger, ErrorCode::NotFound),
    ] {
        let error = w.preview_as(who, w.person, &input).await.unwrap_err();
        assert_eq!(error.code, code);
    }
    let error = w.preview_as(&w.hr, w.own, &input).await.unwrap_err();
    assert_problem(
        &error,
        ErrorCode::Conflict,
        &[("employee_id", "OWN_RECORD")],
    );

    // A month that is with the approvers.
    let february = w.calculated("2027-02").await;
    w.move_to(february, RunStatus::Reviewed).await;
    let error = w.owed(first, BASIC + 1).await.unwrap_err();
    assert_problem(
        &error,
        ErrorCode::Conflict,
        &[
            ("effective_from", "MONTH_CLOSED"),
            ("closed_month:2027-02", "REVIEWED"),
        ],
    );

    // He left in the last closed month.
    w.move_to(february, RunStatus::Locked).await;
    w.execute(
        "UPDATE employees SET end_date = $2, status = 'INACTIVE' WHERE id = $1",
        w.person,
        day(2027, 2, 28),
    )
    .await;
    let error = w.owed(first, BASIC + 1).await.unwrap_err();
    assert_problem(
        &error,
        ErrorCode::Conflict,
        &[("effective_from", "LAST_MONTH_CLOSED")],
    );
    w.db.drop_database().await;
}

/// Hours that were paid by hand are named beside the sum, and a month that was paid by another pay than today's says so.
#[tokio::test]
async fn overtime_by_hand_and_pay_of_another_day_are_named() {
    let w = world().await;
    w.january_with_hours_by_hand().await;
    let first = day(2027, 1, 1);

    let owed = w.owed(first, 720_000).await.unwrap();
    let month = &owed.months[0];
    let by_hand = month.outside_run.unwrap();
    assert_eq!(
        (
            by_hand.minutes,
            by_hand.before.halalas(),
            by_hand.now.halalas(),
            by_hand.difference.halalas()
        ),
        (120, 8_750, 10_250, 1_500)
    );
    assert_eq!(month.items.len(), 1, "only the basic salary");
    assert_eq!(month.difference.halalas(), 120_000);
    assert_eq!(owed.total.halalas(), 120_000);
    assert!(!month.paid_differs);

    // Recorded another way than with a salary change: no raise, but the month was paid by less.
    w.execute(
        "UPDATE contracts SET basic_salary = 700000 WHERE employee_id = $1 AND $2::date IS NOT NULL",
        w.person,
        first,
    )
    .await;
    let owed = w.owed(first, 720_000).await.unwrap();
    assert!(owed.months[0].paid_differs);
    assert_eq!(owed.months[0].items[0].before.halalas(), 700_000);
    assert_eq!(owed.total.halalas(), 20_000);

    // Saved, the answer names the hours again: neither the correction nor a run pays them.
    let mut input = w.form(first).await;
    input.basic_salary = Money::from_halalas(720_000);
    let shown = w.preview_as(&w.hr, w.person, &input).await.unwrap();
    input.check = Some(shown.check.clone());
    let saved = w.change(&input).await.unwrap();
    assert_eq!(saved.differences.len(), 1);
    assert_eq!(saved.differences[0].difference.halalas(), 20_000);
    assert!(saved.differences[0].outside_run.is_some());
    assert_eq!(
        saved.differences[0].outside_run,
        shown.months[0].outside_run
    );
    let february = w.calculated("2027-02").await;
    let paid: i64 = w
        .differences_in(february)
        .await
        .iter()
        .map(|one| one.1)
        .sum();
    assert_eq!(paid, 20_000);
    // The run that pays the correction names the hours outside its total, once.
    let owed = shown.months[0].outside_run.unwrap().difference.halalas();
    let named = vec![("SALARY_DIFFERENCE_2027_01".to_owned(), owed)];
    assert_eq!(w.by_hand_in(february).await, named);
    w.calculate(february).await;
    assert_eq!(w.by_hand_in(february).await, named);
    w.move_to(february, RunStatus::Locked).await;
    w.recorded_once_by_hand(february, "SALARY_DIFFERENCE_2027_01", owed)
        .await;
    let march = w.calculated("2027-03").await;
    assert!(w.by_hand_in(march).await.is_empty());
    w.db.drop_database().await;
}

/// q1057-8: basic salary up, housing down by the same. The salary is the same, and two hours by hand are worth more: the
/// correction owes nothing, and its hours wait for the run that names them.
#[tokio::test]
async fn hours_paid_by_hand_wait_for_a_run_also_when_nothing_else_is_owed() {
    use payroll::corrections::PayslipCorrectionStatus::{InRun, Settled, Waiting};
    let w = world().await;
    let january = w.january_with_hours_by_hand().await;
    let first = day(2027, 1, 1);
    let mut input = w.form(first).await;
    input.basic_salary = Money::from_halalas(BASIC + HOUSING);
    input.housing_allowance = Money::ZERO;
    let shown = w.preview_as(&w.hr, w.person, &input).await.unwrap();
    assert_eq!(shown.total, Money::ZERO);
    // Half of the basic hour on top: 12.50 before, 15.63 now.
    let hours = shown.months[0].outside_run.unwrap();
    assert!(hours.difference.halalas() > 0);
    input.check = Some(shown.check);
    let saved = w.change(&input).await.unwrap();
    assert_eq!(saved.differences[0].difference, Money::ZERO);
    assert_eq!(saved.differences[0].outside_run, Some(hours));

    let of_january = async || {
        let list = corrections::list(&w.module, &caller(&w.hr), january, w.person).await;
        let [one] = &list.unwrap().items[..] else {
            panic!("one correction");
        };
        let open = corrections::open(&w.module, &caller(&w.hr)).await.unwrap();
        (
            one.status,
            one.salary_change.unwrap().outside_run,
            open.items.len(),
        )
    };
    assert_eq!(of_january().await, (Waiting, Some(hours), 1));
    let february = w.calculated("2027-02").await;
    let named = vec![(
        "SALARY_DIFFERENCE_2027_01".to_owned(),
        hours.difference.halalas(),
    )];
    assert!(w.differences_in(february).await.is_empty());
    assert_eq!(w.by_hand_in(february).await, named);
    assert_eq!(of_january().await, (InRun, Some(hours), 1));
    w.move_to(february, RunStatus::Locked).await;
    assert_eq!(of_january().await, (Settled, Some(hours), 0));
    w.db.drop_database().await;
}

/// q1077-3: he leaves with January, which is closed, and only his hours by hand are open. The final settlement takes them over, and
/// they stay named; a second closing finds nothing.
#[tokio::test]
async fn hours_by_hand_of_somebody_who_left_close_with_his_final_settlement() {
    use payroll::corrections::{
        PayslipCorrectionCancelReason, PayslipCorrectionStatus, PayslipCorrectionWaitsFor,
    };
    let w = world().await;
    let january = w.january_with_hours_by_hand().await;
    let mut input = w.form(day(2027, 1, 1)).await;
    input.basic_salary = Money::from_halalas(BASIC + HOUSING);
    input.housing_allowance = Money::ZERO;
    let shown = w.preview_as(&w.hr, w.person, &input).await.unwrap();
    input.check = Some(shown.check);
    let saved = w.change(&input).await.unwrap();
    let hours = saved.differences[0].outside_run;
    assert!(hours.is_some());
    let close = async || {
        corrections::cancel(
            &w.module,
            &caller(&w.hr),
            &meta(),
            saved.differences[0].correction_id,
            PayslipCorrectionCancelReason::FinalSettlement,
        )
        .await
    };
    let error = close().await.unwrap_err();
    assert_problem(&error, ErrorCode::Conflict, &[("reason", "NOT_LEFT")]);

    w.execute(
        "UPDATE employees SET status = 'INACTIVE', end_date = $2 WHERE id = $1",
        w.person,
        day(2027, 1, 31),
    )
    .await;
    let list = corrections::list(&w.module, &caller(&w.hr), january, w.person).await;
    assert_eq!(
        list.unwrap().items[0].waits_for,
        Some(PayslipCorrectionWaitsFor::FinalSettlement)
    );
    let closed = close().await.unwrap();
    assert_eq!(closed.status, PayslipCorrectionStatus::Settled);
    assert_eq!(closed.waits_for, None);
    assert_eq!(closed.salary_change.unwrap().outside_run, hours);
    let open = corrections::open(&w.module, &caller(&w.hr)).await.unwrap();
    assert!(open.items.is_empty());
    w.db.drop_database().await;
}

/// q1057-5: two saves of the same change at the same moment owe it once.
#[tokio::test]
async fn of_two_saves_of_one_raise_over_a_closed_month_one_wins() {
    let w = world().await;
    let january = w.calculated("2027-01").await;
    w.move_to(january, RunStatus::Locked).await;
    let mut input = w.form(day(2027, 1, 1)).await;
    input.basic_salary = Money::from_halalas(720_000);
    input.check = Some(w.preview_as(&w.hr, w.person, &input).await.unwrap().check);
    let (one, two) = tokio::join!(
        w.change_as(&w.hr, w.person, &input),
        w.change_as(&w.officer, w.person, &input)
    );
    assert!(one.is_ok() != two.is_ok(), "{one:?} {two:?}");
    assert_eq!(one.err().or(two.err()).unwrap().code, ErrorCode::Conflict);
    let kept = "SELECT count(*) FROM payroll_payslip_corrections WHERE employee_id = $1";
    assert_eq!(w.sql_i64(kept, w.person).await, 1);
    w.db.drop_database().await;
}

/// q1057-5: a paying run that is deleted, or opened again, neither loses the difference nor pays it twice.
#[tokio::test]
async fn the_run_that_pays_a_raise_may_be_deleted_or_opened_again() {
    let w = world().await;
    let january = w.calculated("2027-01").await;
    w.move_to(january, RunStatus::Locked).await;
    let mut input = w.form(day(2027, 1, 1)).await;
    input.basic_salary = Money::from_halalas(720_000);
    input.check = Some(w.preview_as(&w.hr, w.person, &input).await.unwrap().check);
    w.change(&input).await.unwrap();
    let paid = async |run| -> i64 {
        let lines = w.differences_in(run).await;
        lines.iter().map(|one| one.1).sum()
    };
    let february = w.calculated("2027-02").await;
    assert_eq!(paid(february).await, 120_000);
    payroll::run_delete::delete(&w.module, &caller(&w.hr), &meta(), february)
        .await
        .unwrap();
    let february = w.calculated("2027-02").await;
    assert_eq!(paid(february).await, 120_000);
    w.move_to(february, RunStatus::Locked).await;

    let reopener = w.reopener().await;
    let input = payroll::reopen::PayrollRunReopenInput {
        reason: "Synthetic reason of a test".to_owned(),
        expected_reopen_count: 0,
        acknowledge_bank_file: false,
    };
    payroll::reopen::reopen(&w.module, &caller(&reopener), &meta(), february, &input)
        .await
        .unwrap();
    w.calculate(february).await;
    assert_eq!(paid(february).await, 120_000);
    w.move_to(february, RunStatus::Locked).await;
    let march = w.calculated("2027-03").await;
    assert_eq!(paid(march).await, 0);
    w.db.drop_database().await;
}

/// Two closed runs of one month that paid one person, as no run is made today: the raise is refused, never counted twice.
#[tokio::test]
async fn a_month_that_paid_him_in_two_runs_refuses_the_raise() {
    let w = world().await;
    let january = w.calculated("2027-01").await;
    let group = payroll::pay_groups::PayGroupInput {
        legal_entity_id: w.entity,
        name_ar: "مجموعة".to_owned(),
        name_en: None,
    };
    let group = payroll::pay_groups::create(&w.module, &caller(&w.hr), &meta(), &group)
        .await
        .unwrap();
    let month = payroll::pay_groups::PayGroupRunInput {
        month: "2027-01".to_owned(),
        is_trial: false,
    };
    let second =
        payroll::pay_groups::create_run(&w.module, &caller(&w.hr), &meta(), group.id, &month)
            .await
            .unwrap()
            .id;
    w.calculate(second).await;
    let mut tx = w.db.migrator().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(w.tenant.tenant_id.as_uuid().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let copied = sqlx::query(
        "INSERT INTO payroll_payslips SELECT (jsonb_populate_record(p,          jsonb_build_object('run_id', $2::uuid, 'id', gen_random_uuid()))).* \
         FROM payroll_payslips p WHERE p.run_id = $1 AND p.employee_id = $3",
    )
    .bind(january)
    .bind(second)
    .bind(w.person)
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(copied.rows_affected(), 1);
    tx.commit().await.unwrap();
    w.move_to(january, RunStatus::Locked).await;
    w.move_to(second, RunStatus::Locked).await;
    let error = w.owed(day(2027, 1, 1), 720_000).await.unwrap_err();
    assert_problem(
        &error,
        ErrorCode::Conflict,
        &[
            ("effective_from", "NOT_IN_RUN"),
            ("closed_month:2027-01", "LOCKED"),
        ],
    );
    assert!(error.message.contains("two runs of one month"));
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_skipped_month_is_named_and_left_to_the_company() {
    let w = world().await;
    let january = w.calculated("2027-01").await;
    w.move_to(january, RunStatus::Locked).await;
    let february = w.run("2027-02").await;
    payroll::month_order::skip(
        &w.module,
        &caller(&w.hr),
        &meta(),
        february,
        &PayrollRunSkipInput {
            reason: "Synthetic: paid outside.".to_owned(),
            wages_paid_outside: true,
        },
    )
    .await
    .unwrap();
    let owed = w.owed(day(2027, 1, 1), BASIC + 100).await.unwrap();
    assert_eq!(owed.total.halalas(), 100);
    assert_eq!(owed.not_calculated.len(), 1);
    assert_eq!(owed.not_calculated[0].month, "2027-02");
    assert_eq!(owed.not_calculated[0].reason, NotCalculatedReason::Skipped);
    w.db.drop_database().await;
}

/// T-0280 S7: what closed months owe is saved as it was shown, and the next run pays it once.
#[tokio::test]
async fn a_raise_in_closed_months_is_paid_once_by_the_next_run() {
    let w = world().await;
    let january = w.run("2027-01").await;
    w.entry(
        january,
        RunEntryInput {
            overtime_minutes: Some(120),
            ..entry(EntryKind::Overtime)
        },
    )
    .await;
    w.calculate(january).await;
    w.move_to(january, RunStatus::Locked).await;
    let february = w.calculated("2027-02").await;
    w.move_to(february, RunStatus::Locked).await;
    let slips = [w.payslip(january).await, w.payslip(february).await];
    let march = w.calculated("2027-03").await;

    let mut input = w.form(day(2027, 1, 1)).await;
    input.basic_salary = Money::from_halalas(720_000);
    input.allowances.push(SalaryAllowanceInput {
        name_ar: Some("بدل جوال".to_owned()),
        name_en: Some("Phone".to_owned()),
        amount: Money::from_halalas(30_000),
        ..SalaryAllowanceInput::default()
    });
    let shown = w.preview_as(&w.hr, w.person, &input).await.unwrap();
    // The preview of another pay is not the one that is saved, and nothing of it is kept.
    input.check = Some(shown.check.clone());
    input.basic_salary = Money::from_halalas(720_100);
    let error = w.change(&input).await.unwrap_err();
    assert_problem(&error, ErrorCode::Conflict, &[("check", "CHANGED")]);
    let kept = "SELECT (SELECT count(*) FROM contract_pay_changes) + (SELECT count(*) FROM payroll_payslip_corrections \
                WHERE employee_id = $1)";
    assert_eq!(w.sql_i64(kept, w.person).await, 0);

    input.basic_salary = Money::from_halalas(720_000);
    let saved = w.change(&input).await.unwrap();
    let owed: Vec<_> = saved
        .differences
        .iter()
        .map(|d| (d.run_id, d.month.as_str(), d.difference.halalas()))
        .collect();
    let of_january = shown.months[0].difference.halalas();
    assert_eq!(
        owed,
        [
            (january, "2027-01", of_january),
            (february, "2027-02", 150_000)
        ]
    );
    assert_eq!([w.payslip(january).await, w.payslip(february).await], slips);
    assert!(w.needs_recalculation(march).await);
    assert!(saved.runs.iter().all(|run| run.run_id == march));
    // The same request again finds another version.
    let error = w.change(&input).await.unwrap_err();
    assert_problem(
        &error,
        ErrorCode::Conflict,
        &[("expected_version", "STALE_VERSION")],
    );

    w.calculate(march).await;
    let lines = w.differences_in(march).await;
    let paid: Vec<(&str, i64)> = lines.iter().map(|(name, a)| (name.as_str(), *a)).collect();
    assert_eq!(
        paid,
        [
            ("Salary difference, January 2027: Basic Salary", 120_000),
            (
                "Salary difference, January 2027: Days and hours",
                of_january - 150_000
            ),
            ("Salary difference, January 2027: Phone", 30_000),
            ("Salary difference, February 2027: Basic Salary", 120_000),
            ("Salary difference, February 2027: Phone", 30_000),
        ]
    );
    assert_eq!(w.earnings(march).await["BASIC"], 720_000);

    // The correction names the change; who saved it is a maker of what March pays.
    let open = corrections::open(&w.module, &caller(&w.hr)).await.unwrap();
    assert_eq!(open.items.len(), 2);
    for one in &open.items {
        let change = one.salary_change.unwrap();
        assert_eq!(change.id, saved.id);
        assert_eq!(
            change.insurable_wage_before.map(Money::halalas),
            Some(750_000)
        );
        assert_eq!(
            one.created_by.as_ref().map(|by| by.id),
            Some(w.own),
            "the recorder"
        );
    }

    // Paid by March, so April has none of it, and the next raise starts from this one.
    w.move_to(march, RunStatus::Locked).await;
    let april = w.calculated("2027-04").await;
    assert!(w.differences_in(april).await.is_empty());
    let again = w.owed(day(2027, 2, 1), 720_100).await.unwrap();
    assert_eq!(again.total.halalas(), 200, "February and March, 1.00 each");
    assert!(again.months.iter().all(|month| !month.paid_differs));
    w.db.drop_database().await;
}

/// T-0280 S7: a correction of a raised month starts from the new pay; taken back, nothing is owed by itself.
#[tokio::test]
async fn the_difference_of_a_raise_is_a_correction_like_any_other() {
    use payroll::corrections::{PayslipCorrectionCancelReason, PayslipCorrectionStatus};
    let w = world().await;
    let january = w.calculated("2027-01").await;
    w.move_to(january, RunStatus::Locked).await;
    let mut input = w.form(day(2027, 1, 1)).await;
    input.basic_salary = Money::from_halalas(720_000);
    input.check = Some(w.preview_as(&w.hr, w.person, &input).await.unwrap().check);
    let saved = w.change(&input).await.unwrap();
    assert_eq!(saved.differences[0].difference.halalas(), 120_000);

    // The month calculated again with the data of today is what the raise made of it: nothing is paid twice.
    let draft = PayslipCorrectionDraft::default();
    let preview = corrections::preview(&w.module, &caller(&w.hr), january, w.person, &draft)
        .await
        .unwrap();
    assert!(!preview.changed);

    // The month stays locked, and the refusal says why.
    let reopener = w.reopener().await;
    let reopen = async || {
        let input = payroll::reopen::PayrollRunReopenInput {
            reason: "Synthetic reason of a test".to_owned(),
            expected_reopen_count: 0,
            acknowledge_bank_file: false,
        };
        payroll::reopen::reopen(&w.module, &caller(&reopener), &meta(), january, &input)
            .await
            .unwrap_err()
    };
    let error = reopen().await;
    assert_problem(
        &error,
        ErrorCode::Conflict,
        &[
            ("run", "RUN_HAS_CORRECTIONS"),
            ("salary_change:2027-01-01", "UNPAID"),
        ],
    );
    assert!(error.message.contains("2027-01-01"));

    let february = w.calculated("2027-02").await;
    assert_eq!(w.differences_in(february).await.len(), 1);
    let taken_back = corrections::cancel(
        &w.module,
        &caller(&w.hr),
        &meta(),
        saved.differences[0].correction_id,
        PayslipCorrectionCancelReason::Mistake,
    )
    .await
    .unwrap();
    assert_eq!(taken_back.status, PayslipCorrectionStatus::Cancelled);
    assert!(w.needs_recalculation(february).await);
    w.calculate(february).await;
    assert!(w.differences_in(february).await.is_empty());
    let error = reopen().await;
    assert_problem(
        &error,
        ErrorCode::Conflict,
        &[
            ("run", "RUN_HAS_CORRECTIONS"),
            ("salary_change:2027-01-01", "SETTLED"),
        ],
    );
    w.db.drop_database().await;
}

/// q0162-4: every correction of a payslip keeps the insurance facts its shares were calculated with. A correction takes the shares
/// back, a raise and a day typed after it leave them so and say the same facts, whatever the payslip said.
#[tokio::test]
async fn a_raise_and_what_follows_keep_the_insurance_facts_that_stand() {
    let w = world().await;
    let january = w.calculated("2027-01").await;
    w.move_to(january, RunStatus::Locked).await;
    let regime: serde_json::Value = serde_json::from_str(&w.payslip(january).await).unwrap();
    let regime = regime["gosi_regime"].as_str().unwrap().to_owned();
    let registered_now = async |registered: bool| {
        let sql = if registered {
            "UPDATE employees SET gosi_registered = true, gosi_applies_from = $2 WHERE id = $1"
        } else {
            "UPDATE employees SET gosi_registered = false, gosi_applies_from = $2 WHERE id = $1"
        };
        w.execute(sql, w.person, day(2027, 1, 1)).await;
    };
    let preview = async |draft: &PayslipCorrectionDraft| {
        corrections::preview(&w.module, &caller(&w.hr), january, w.person, draft)
            .await
            .unwrap()
    };
    let correct = async |draft: PayslipCorrectionDraft| {
        let input = PayslipCorrectionInput {
            check: preview(&draft).await.check,
            draft,
            reason: "Synthetic reason".to_owned(),
            consent_on: None,
        };
        corrections::create(
            &w.module,
            &caller(&w.hr),
            &meta(),
            january,
            w.person,
            &input,
        )
        .await
        .unwrap()
    };

    registered_now(false).await;
    let first = correct(PayslipCorrectionDraft::default()).await;
    assert!(first.insurance_fact_changed);

    let mut input = w.form(day(2027, 1, 1)).await;
    input.basic_salary = Money::from_halalas(720_000);
    input.check = Some(w.preview_as(&w.hr, w.person, &input).await.unwrap().check);
    let raised = w.change(&input).await.unwrap();
    assert_eq!(raised.differences.len(), 1);

    // Registered again: the shares stay as the raise left them, so no fact behind them changed.
    registered_now(true).await;
    let data = preview(&PayslipCorrectionDraft::default()).await;
    assert!(!data.insurance_fact_changed);
    let typed = PayslipCorrectionDraft {
        start_from: None,
        ..one_day_on_paid("WORK_DAYS_ADDED")
    };
    let third = correct(typed).await;
    assert!(!third.insurance_fact_changed);

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let kept: Vec<(i32, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT seq, gosi_regime, gosi_reduction FROM payroll_payslip_corrections WHERE run_id = $1 ORDER BY seq",
    )
    .bind(january)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    let not_registered = Some("NOT_REGISTERED".to_owned());
    let all = [1, 2, 3].map(|seq| (seq, Some(regime.clone()), not_registered.clone()));
    assert_eq!(kept, all);
    w.db.drop_database().await;
}

/// T-0280 S7 (q1057-7): the payslip of the month knows one pay, the raise that was saved later made two of it. A day typed on
/// what was paid has no price then, neither the average nor the lower pay.
#[tokio::test]
async fn days_typed_after_a_raise_inside_a_closed_month_need_the_month_again() {
    let w = world().await;
    let input = CalculationSettingsInput {
        salary_change_in_month: Some(SalaryChangeInMonth::FromItsDay),
        ..CalculationSettingsInput::default()
    };
    calculation_settings::set(&w.module, &caller(&w.hr), &meta(), None, &input)
        .await
        .unwrap();
    let january = w.calculated("2027-01").await;
    w.move_to(january, RunStatus::Locked).await;
    assert!(w.typed_on_paid(january, "ABSENCE").await.is_ok());

    let mut input = w.form(day(2027, 1, 16)).await;
    input.basic_salary = Money::from_halalas(720_000);
    input.check = Some(w.preview_as(&w.hr, w.person, &input).await.unwrap().check);
    let saved = w.change(&input).await.unwrap();
    // Sixteen of thirty-one days.
    assert_eq!(saved.differences[0].difference.halalas(), 61_935);
    for code in ["ABSENCE", "WORK_DAYS_ADDED"] {
        let error = w.typed_on_paid(january, code).await.unwrap_err();
        assert_problem(
            &error,
            ErrorCode::Conflict,
            &[("draft.start_from", "WAGE_UNKNOWN")],
        );
    }
    // The month calculated again has the price: the added day at the new pay.
    let draft = PayslipCorrectionDraft {
        start_from: None,
        ..one_day_on_paid("WORK_DAYS_ADDED")
    };
    let again = corrections::preview(&w.module, &caller(&w.hr), january, w.person, &draft)
        .await
        .unwrap();
    assert_eq!(again.figures.net_difference.halalas(), 29_000);
    w.db.drop_database().await;
}

/// T-0280 S7: a company that pays a change from its day; a run that was open before keeps the whole month.
#[tokio::test]
async fn a_raise_inside_the_month_is_paid_from_its_day_where_the_run_says_so() {
    let w = world().await;
    let january = w.calculated("2027-01").await;
    w.move_to(january, RunStatus::Locked).await;
    let february = w.run("2027-02").await;
    let before = calculation_settings::get(&w.module, &caller(&w.hr), None)
        .await
        .unwrap();
    assert_eq!(
        before.salary_change_in_month,
        SalaryChangeInMonth::WholeMonth
    );
    assert!(before.salary_change_in_month_inherited);
    let input = CalculationSettingsInput {
        salary_change_in_month: Some(SalaryChangeInMonth::FromItsDay),
        ..CalculationSettingsInput::default()
    };
    let now = calculation_settings::set(&w.module, &caller(&w.hr), &meta(), None, &input)
        .await
        .unwrap();
    assert_eq!(now.salary_change_in_month, SalaryChangeInMonth::FromItsDay);

    w.new_basic(day(2027, 2, 15), 660_000).await;
    w.calculate(february).await;
    assert_eq!(
        w.earnings(february).await,
        expected(&[("BASIC", 660_000), ("HOUSING", HOUSING)])
    );
    w.move_to(february, RunStatus::Locked).await;

    // March: a raise and a new allowance from the 16th.
    let march = w.run("2027-03").await;
    let mut input = w.form(day(2027, 3, 16)).await;
    input.basic_salary = Money::from_halalas(720_000);
    input.allowances.push(SalaryAllowanceInput {
        name_ar: Some("بدل جوال".to_owned()),
        amount: Money::from_halalas(31_000),
        ..SalaryAllowanceInput::default()
    });
    w.change(&input).await.unwrap();
    w.calculate(march).await;
    let slip: serde_json::Value = serde_json::from_str(&w.payslip(march).await).unwrap();
    let lines: Vec<(&str, i64, Option<i64>)> = slip["lines"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|line| line["of_code"].is_string())
        .map(|line| {
            (
                line["code"].as_str().unwrap(),
                line["amount"].as_i64().unwrap(),
                line["quantity"].as_i64(),
            )
        })
        .collect();
    // Fifteen of thirty-one days: 600.00 and 310.00 less for each month.
    assert_eq!(
        lines,
        vec![
            ("SALARY_CHANGE_BASIC", -29_032, Some(15)),
            ("SALARY_CHANGE_ALLOWANCE", -15_000, Some(15)),
        ]
    );
    let gross = 720_000 + HOUSING + 31_000 - 29_032 - 15_000;
    assert_eq!(slip["gross_amount"].as_i64(), Some(gross));

    // Days typed on what was paid: one added has the highest pay of the month, what one taken off costs only the month
    // calculated again knows. After a correction the payslip alone no longer says it.
    w.move_to(march, RunStatus::Locked).await;
    let added = w.typed_on_paid(march, "WORK_DAYS_ADDED").await.unwrap();
    assert_eq!(added.figures.net_difference.halalas(), 30_033);
    let error = w.typed_on_paid(march, "ABSENCE").await.unwrap_err();
    let unknown = [("draft.start_from", "WAGE_UNKNOWN")];
    assert_problem(&error, ErrorCode::Conflict, &unknown);
    let input = PayslipCorrectionInput {
        draft: one_day_on_paid("WORK_DAYS_ADDED"),
        check: added.check,
        reason: "Synthetic reason of a test".to_owned(),
        consent_on: None,
    };
    corrections::create(&w.module, &caller(&w.hr), &meta(), march, w.person, &input)
        .await
        .unwrap();
    for code in ["WORK_DAYS_ADDED", "ABSENCE"] {
        let error = w.typed_on_paid(march, code).await.unwrap_err();
        assert_problem(&error, ErrorCode::Conflict, &unknown);
    }
    w.db.drop_database().await;
}

/// The rights of the role without `people.employee.read`.
struct NoHistory;

impl AccessControl for NoHistory {
    fn grants<'a>(
        &'a self,
        tx: &'a mut db::TenantTx,
        principal: &'a Principal,
        permission: Permission,
    ) -> GrantsFuture<'a> {
        if permission == people::EMPLOYEE_READ {
            return Box::pin(async { Ok(Grants::none()) });
        }
        ACCESS.grants(tx, principal, permission)
    }
}

/// T-0280 S7: what the lines of a raise inside the month come from, and who recorded it. His own payslip names nobody.
#[tokio::test]
async fn the_payslip_says_who_changed_the_pay_inside_the_month() {
    let w = world().await;
    let input = CalculationSettingsInput {
        salary_change_in_month: Some(SalaryChangeInMonth::FromItsDay),
        ..CalculationSettingsInput::default()
    };
    calculation_settings::set(&w.module, &caller(&w.hr), &meta(), None, &input)
        .await
        .unwrap();
    let january = w.run("2027-01").await;
    // A raise, corrected from the same day, and an allowance that somebody added on its own ten days later.
    w.new_basic(day(2027, 1, 11), 660_000).await;
    let mut input = w.form(day(2027, 1, 11)).await;
    input.basic_salary = Money::from_halalas(690_000);
    input.reason = "Synthetic corrected raise".to_owned();
    let raise = w.change(&input).await.unwrap();
    // Somebody without an employee record changes only the housing from the same day, and an allowance starts then on its own.
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let second = member_with_role(migrator, app, w.tenant, DefaultRole::HrAdmin).await;
    let mut input = w.form(day(2027, 1, 11)).await;
    input.housing_allowance = Money::from_halalas(HOUSING + 30_000);
    input.reason = "Synthetic housing".to_owned();
    let housing = w.change_as(&second, w.person, &input).await.unwrap();
    w.allowance("بدل عمل", 20_000, day(2027, 1, 11), None).await;
    w.allowance("بدل جوال", 31_000, day(2027, 1, 21), None)
        .await;
    w.calculate(january).await;

    let read = async |who: &Principal, access: &dyn AccessControl| {
        let caller = Caller {
            principal: *who,
            access,
        };
        payroll::payslips::get(&w.module, &caller, january, w.person)
            .await
            .unwrap()
            .facts
            .salary_changes
    };
    let seen = read(&w.hr, &ACCESS).await;
    let wage = BASIC + HOUSING;
    let of = |at: usize| {
        let one = &seen[at];
        let items: Vec<_> = one
            .items
            .iter()
            .map(|item| (item.name_ar.as_deref(), item.before, item.now))
            .collect();
        let days = (one.days, one.days_without_contract);
        let wages = (one.monthly_wage_before, one.monthly_wage_now);
        (one.effective_from, days, wages, items)
    };
    assert_eq!(seen.len(), 2);
    let (from, days, wages, mut items) = of(0);
    items.sort_by_key(|item| item.1);
    assert_eq!((from, days), (civil(day(2027, 1, 11)), (10, 0)));
    assert_eq!(wages, (wage, wage + 140_000));
    assert_eq!(
        items,
        [
            (Some("بدل عمل"), 0, 20_000),
            (None, HOUSING, HOUSING + 30_000),
            (None, BASIC, 690_000)
        ]
    );
    assert_eq!(
        of(1),
        (
            civil(day(2027, 1, 21)),
            (10, 0),
            (wage + 140_000, wage + 171_000),
            vec![(Some("بدل جوال"), 0, 31_000)]
        )
    );
    // Each part with whoever entered it; the allowance was entered by no salary change, and neither was the later one.
    let [basic, other] = &seen[0].recorded[..] else {
        panic!("{seen:?}")
    };
    assert_eq!(
        (&basic.codes[..], &other.codes[..]),
        (&["BASIC".to_owned()][..], &["HOUSING".to_owned()][..])
    );
    assert_eq!(basic.changed_by.as_ref().map(|who| who.id), Some(w.own));
    assert_eq!(basic.reason.as_deref(), Some("Synthetic corrected raise"));
    assert_eq!(basic.history_event_id, Some(raise.history_event_id));
    assert!(other.changed_by.is_none(), "no employee record");
    assert_eq!(other.reason.as_deref(), Some("Synthetic housing"));
    assert_eq!(other.history_event_id, Some(housing.history_event_id));
    assert!(seen[1].recorded.is_empty());

    // Without the right to the employment history: who and when, not why.
    let short = read(&w.hr, &NoHistory).await;
    assert_eq!(short[0].recorded.len(), 2);
    for (one, full) in short[0].recorded.iter().zip(&seen[0].recorded) {
        assert_eq!(one.changed_by, full.changed_by);
        assert_eq!(one.changed_at, full.changed_at);
        assert!(one.reason.is_none() && one.history_event_id.is_none());
    }

    // Recorded after the calculation, in an open run and in a locked one: not what this payslip was calculated with.
    let mut input = w.form(day(2027, 1, 11)).await;
    input.basic_salary = Money::from_halalas(720_000);
    input.reason = "Synthetic later raise".to_owned();
    input.keep_later_changes = true;
    w.change_as(&second, w.person, &input).await.unwrap();
    assert_eq!(read(&w.hr, &ACCESS).await, seen);
    w.calculate(january).await;
    let seen = read(&w.hr, &ACCESS).await;
    let reasons = seen[0].recorded.iter().map(|one| one.reason.as_deref());
    assert!(reasons.eq([Some("Synthetic later raise"), Some("Synthetic housing")]));
    w.move_to(january, RunStatus::Locked).await;
    let mut input = w.form(day(2027, 1, 11)).await;
    input.basic_salary = Money::from_halalas(730_000);
    input.reason = "Synthetic raise after the lock".to_owned();
    input.keep_later_changes = true;
    input.check = Some(w.preview_as(&second, w.person, &input).await.unwrap().check);
    w.change_as(&second, w.person, &input).await.unwrap();
    assert_eq!(read(&w.hr, &ACCESS).await, seen);

    // In the list of the run, and for himself in it and on his own payslip: the same amounts, nobody named.
    let page = kernel::PageRequest {
        limit: 50,
        cursor: None,
    };
    let listed = payroll::payslips::list(&w.module, &caller(&w.hr), january, &page)
        .await
        .unwrap()
        .items;
    let listed = listed.into_iter().find(|one| one.employee_id == w.person);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET membership_id = $2 WHERE id = $1")
        .bind(w.person)
        .bind(second.membership_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let own = payroll::payslips::get_own(&w.module, &caller(&second), january)
        .await
        .unwrap();
    for unnamed in [
        listed.unwrap().facts.salary_changes,
        read(&second, &ACCESS).await,
        own.facts.salary_changes,
    ] {
        assert_eq!(unnamed.len(), 2);
        assert_eq!(unnamed[0].items, seen[0].items);
        assert!(unnamed.iter().all(|one| one.recorded.is_empty()));
    }
    w.db.drop_database().await;
}

/// Between two contracts nobody employed him by one: those days are in neither pay and are said.
#[tokio::test]
async fn days_between_two_contracts_are_counted_on_the_payslip() {
    let w = world().await;
    let input = CalculationSettingsInput {
        salary_change_in_month: Some(SalaryChangeInMonth::FromItsDay),
        ..CalculationSettingsInput::default()
    };
    calculation_settings::set(&w.module, &caller(&w.hr), &meta(), None, &input)
        .await
        .unwrap();
    let ends = "UPDATE contracts SET contract_type = 'FIXED', end_date = $2 WHERE employee_id = $1";
    w.execute(ends, w.person, day(2027, 1, 5)).await;
    let starts = "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
         housing_allowance) SELECT tenant_id, id, 'INDEFINITE', $2, 48, 640000, 150000 FROM employees WHERE id = $1";
    w.execute(starts, w.person, day(2027, 1, 11)).await;
    w.new_basic(day(2027, 1, 20), 700_000).await;
    let january = w.calculated("2027-01").await;
    let changes = payroll::payslips::get(&w.module, &caller(&w.hr), january, w.person)
        .await
        .unwrap()
        .facts
        .salary_changes;
    let said: Vec<_> = changes
        .iter()
        .map(|one| {
            let days = (one.days, one.days_without_contract);
            (one.effective_from, days, one.recorded.len())
        })
        .collect();
    assert_eq!(
        said,
        [
            (civil(day(2027, 1, 11)), (5, 5), 0),
            (civil(day(2027, 1, 20)), (9, 0), 1)
        ]
    );
    w.db.drop_database().await;
}

/// T-0280 S7: agreed from the middle of January and, on purpose, not paid for January and February. March pays it, nothing of it is
/// a difference, whoever approves March reads why, and a later raise over those months says that it pays this one too.
#[tokio::test]
async fn a_raise_can_leave_its_closed_months_unpaid_on_purpose() {
    let w = world().await;
    for month in ["2027-01", "2027-02"] {
        let run = w.calculated(month).await;
        w.move_to(run, RunStatus::Locked).await;
    }
    let over = w.owed(day(2027, 1, 1), 650_000).await.unwrap();
    assert_eq!(over.months.len(), 2);
    assert!(over.months.iter().all(|month| !month.raise_left_unpaid));

    let why = "Agreed with him in writing";
    let past = |agreed: NaiveDate, reason: &str| {
        Some(PastNotPaid {
            agreed_from: civil(agreed),
            reason: reason.to_owned(),
        })
    };
    let mut input = w.form(day(2027, 3, 1)).await;
    input.basic_salary = Money::from_halalas(700_000);
    input.kind = Some(SalaryChangeKind::Raise);
    input.past_not_paid = past(day(2027, 1, 15), why);
    let refused = async |change: &dyn Fn(&mut EmployeeSalaryChangeInput), wanted| {
        let mut other = input.clone();
        change(&mut other);
        let error = w.change(&other).await.unwrap_err();
        let detail = &error.details[0];
        assert_eq!((detail.field.as_str(), detail.code.as_str()), wanted);
    };
    refused(&|i| i.kind = None, ("past_not_paid", "NOT_ALLOWED")).await;
    let correction = Some(SalaryChangeKind::Correction);
    refused(&|i| i.kind = correction, ("past_not_paid", "NOT_ALLOWED")).await;
    refused(
        &|i| i.check = Some("x".to_owned()),
        ("check", "NOT_ALLOWED"),
    )
    .await;
    let short = past(day(2027, 1, 15), " short     ");
    refused(
        &|i| i.past_not_paid = short.clone(),
        ("past_not_paid.reason", "LENGTH"),
    )
    .await;
    for (agreed, wanted) in [
        (day(2027, 3, 1), ("past_not_paid.agreed_from", "NOT_BEFORE")),
        (
            day(2019, 12, 31),
            ("past_not_paid.agreed_from", "BEFORE_CONTRACT_START"),
        ),
    ] {
        refused(&|i| i.past_not_paid = past(agreed, why), wanted).await;
    }
    let mut late = w.form(day(2027, 4, 1)).await;
    late.basic_salary = Money::from_halalas(700_000);
    late.kind = Some(SalaryChangeKind::Raise);
    late.past_not_paid = past(day(2027, 1, 15), why);
    let error = w.change(&late).await.unwrap_err();
    assert_eq!(error.details[0].code, salary_kinds::NOT_FIRST_OPEN_DAY);
    late.past_not_paid = past(day(2027, 3, 5), why);
    let error = w.change(&late).await.unwrap_err();
    assert_eq!(error.details[0].code, salary_kinds::NO_CLOSED_MONTH);

    let saved = w.change(&input).await.unwrap();
    assert!(saved.differences.is_empty());
    let audited = "SELECT count(*) FROM audit_events WHERE entity_id = $1 AND action = 'payroll.salary.change' \
                   AND after_data->'past_not_paid' = '{\"agreed_from\": \"2027-01-15\"}'";
    assert_eq!(w.sql_i64(audited, saved.salary.contract_id).await, 1);
    let march = w.calculated("2027-03").await;
    assert!(w.differences_in(march).await.is_empty());
    assert_eq!(w.earnings(march).await["BASIC"], 700_000);

    let by = caller(&w.hr);
    let shown = salary_kinds::list(&w.module, &by, march)
        .await
        .unwrap()
        .items;
    let [one] = &shown[..] else {
        panic!("{shown:?}")
    };
    assert_eq!(one.employee.id, w.person);
    assert_eq!(
        (one.agreed_from, one.effective_from),
        (civil(day(2027, 1, 15)), civil(day(2027, 3, 1)))
    );
    assert_eq!(
        states(one),
        [
            ("2027-01", RaiseMonthState::NotPaid),
            ("2027-02", RaiseMonthState::NotPaid)
        ]
    );
    assert_eq!(one.not_paid_reason, why);
    assert_eq!(one.recorded_by.as_ref().map(|who| who.id), Some(w.own));
    assert_eq!(one.reason.as_deref(), Some(input.reason.as_str()));
    assert_eq!(one.history_event_id, Some(saved.history_event_id));
    // Without the right to the employment history: who and when, and why the months are not paid, not why the pay changed.
    let short = Caller {
        principal: w.hr,
        access: &NoHistory,
    };
    let short = salary_kinds::list(&w.module, &short, march).await.unwrap();
    let [less] = &short.items[..] else {
        panic!("{short:?}")
    };
    assert_eq!(less.recorded_by, one.recorded_by);
    assert_eq!(less.not_paid_reason, why);
    assert!(less.reason.is_none() && less.history_event_id.is_none());
    let elsewhere = salary_kinds::list(&w.module, &caller(&w.stranger), march).await;
    assert_eq!(elsewhere.unwrap_err().code, ErrorCode::NotFound);
    let ctx = people::Ctx {
        database: w.db.app_user(),
        keyring: None,
        caller: &by,
    };
    let line = events::list(&ctx, w.person).await.unwrap().items.remove(0);
    assert_eq!(line.salary_change_kind, Some(SalaryChangeKind::Raise));
    assert_eq!(line.past_not_paid, past(day(2027, 1, 15), why));

    let mut over = w.form(day(2027, 1, 1)).await;
    over.basic_salary = Money::from_halalas(650_000);
    over.keep_later_changes = true;
    let over = w.preview_as(&w.hr, w.person, &over).await.unwrap();
    assert_eq!(over.months.len(), 2);
    assert!(over.months.iter().all(|month| month.raise_left_unpaid));

    // Who may not open the run reads in its request how many such raises it pays, and nothing else of them (q1132-5).
    let facts = w.sent_facts(march).await;
    assert_eq!(facts["raises_without_past_count"], 1);
    assert!(!facts.to_string().contains(why));
    w.db.drop_database().await;
}

fn states(raise: &salary_kinds::RaiseWithoutPastPay) -> Vec<(&str, RaiseMonthState)> {
    let months = raise.months.iter();
    months.map(|one| (one.month.as_str(), one.state)).collect()
}

impl World {
    /// January and February are locked; a raise of his to `basic` is agreed from 15 January and paid from 1 March.
    async fn months_left_unpaid(&self, basic: i64) -> [Uuid; 2] {
        let mut runs = [Uuid::nil(); 2];
        for (run, month) in runs.iter_mut().zip(["2027-01", "2027-02"]) {
            *run = self.calculated(month).await;
            self.move_to(*run, RunStatus::Locked).await;
        }
        self.leave_unpaid(&self.hr, basic).await;
        runs
    }

    async fn leave_unpaid(&self, who: &Principal, basic: i64) {
        let mut input = self.form(day(2027, 3, 1)).await;
        input.basic_salary = Money::from_halalas(basic);
        // His allowances, when he has any, go up with it.
        for allowance in &mut input.allowances {
            allowance.amount = Money::from_halalas(allowance.amount.halalas() + 5_000);
        }
        input.kind = Some(SalaryChangeKind::Raise);
        input.past_not_paid = Some(PastNotPaid {
            agreed_from: civil(day(2027, 1, 15)),
            reason: "Agreed with him in writing".to_owned(),
        });
        self.change_as(who, self.person, &input).await.unwrap();
    }

    /// Sends the run; what its approval request says.
    async fn sent_facts(&self, run: Uuid) -> serde_json::Value {
        let sent = payroll::runs::review(&self.module, &caller(&self.hr), &meta(), run)
            .await
            .unwrap();
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        let facts = sqlx::query_scalar("SELECT facts FROM approval_requests WHERE id = $1")
            .bind(sent.approval_request_id.unwrap())
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        tx.rollback().await.unwrap();
        facts
    }

    async fn left_unpaid(&self, run: Uuid) -> Vec<salary_kinds::RaiseWithoutPastPay> {
        let list = salary_kinds::list(&self.module, &caller(&self.hr), run).await;
        list.unwrap().items
    }
}

/// T-0280 S7: the first month of the raise is skipped, so the next run is the first to pay it, and only that one names it.
#[tokio::test]
async fn a_raise_without_its_past_is_named_by_the_first_run_that_pays_it() {
    let w = world().await;
    w.allowance("بدل جوال", 20_000, day(2020, 1, 1), None).await;
    w.months_left_unpaid(700_000).await;
    let march = w.run("2027-03").await;
    // No payslip of the run has the allowance yet: its name comes with the raise.
    let shown = w.left_unpaid(march).await;
    let [one] = &shown[..] else {
        panic!("{shown:?}")
    };
    let [name] = &one.allowance_names[..] else {
        panic!("{one:?}")
    };
    assert_eq!(name.name_ar, "بدل جوال");
    let field = format!("allowance:{}", name.code);
    assert!(one.changes.iter().any(|change| change.field == field));
    payroll::month_order::skip(
        &w.module,
        &caller(&w.hr),
        &meta(),
        march,
        &PayrollRunSkipInput {
            reason: "Synthetic: paid outside.".to_owned(),
            wages_paid_outside: true,
        },
    )
    .await
    .unwrap();
    let april = w.calculated("2027-04").await;
    assert!(w.left_unpaid(march).await.is_empty(), "it pays nobody");
    let shown = w.left_unpaid(april).await;
    assert_eq!(shown.len(), 1);
    assert_eq!(
        states(&shown[0]),
        [
            ("2027-01", RaiseMonthState::NotPaid),
            ("2027-02", RaiseMonthState::NotPaid)
        ]
    );
    w.move_to(april, RunStatus::Locked).await;
    let may = w.calculated("2027-05").await;
    assert!(w.left_unpaid(may).await.is_empty());
    assert_eq!(w.left_unpaid(april).await.len(), 1);
    w.db.drop_database().await;
}

/// q1140-1: the only month between is open again when the run is sent: it pays him without the raise, so the request counts it.
#[tokio::test]
async fn a_raise_can_leave_a_reopened_month_unpaid_and_is_counted() {
    let w = world().await;
    let february = w.calculated("2027-02").await;
    w.move_to(february, RunStatus::Locked).await;
    let mut input = w.form(day(2027, 3, 1)).await;
    input.basic_salary = Money::from_halalas(700_000);
    input.kind = Some(SalaryChangeKind::Raise);
    input.past_not_paid = Some(PastNotPaid {
        agreed_from: civil(day(2027, 2, 1)),
        reason: "Agreed with him in writing".to_owned(),
    });
    w.change(&input).await.unwrap();
    // No new month is opened while an earlier one is open, so March is there before February is opened again.
    let march = w.calculated("2027-03").await;
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let owner = member_with_role(migrator, app, w.tenant, DefaultRole::Owner).await;
    let again = payroll::reopen::PayrollRunReopenInput {
        reason: "Synthetic reopen reason".into(),
        expected_reopen_count: 0,
        acknowledge_bank_file: false,
    };
    payroll::reopen::reopen(&w.module, &caller(&owner), &meta(), february, &again)
        .await
        .unwrap();
    w.calculate(march).await;
    let listed = w.left_unpaid(march).await;
    assert_eq!(states(&listed[0]), [("2027-02", RaiseMonthState::Open)]);
    let facts = w.sent_facts(march).await;
    assert_eq!(facts["raises_without_past_count"], 1);
    w.db.drop_database().await;
}

/// T-0280 S7: the months between are named as they are now: opened again, and paid after all by a later raise.
#[tokio::test]
async fn the_months_of_a_raise_without_its_past_are_named_as_they_are() {
    let w = world().await;
    let [_, february] = w.months_left_unpaid(700_000).await;
    let march = w.calculated("2027-03").await;
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let owner = member_with_role(migrator, app, w.tenant, DefaultRole::Owner).await;
    payroll::reopen::reopen(
        &w.module,
        &caller(&owner),
        &meta(),
        february,
        &payroll::reopen::PayrollRunReopenInput {
            reason: "Synthetic reopen reason".into(),
            expected_reopen_count: 0,
            acknowledge_bank_file: false,
        },
    )
    .await
    .unwrap();
    let now = w.left_unpaid(march).await;
    assert_eq!(
        states(&now[0]),
        [
            ("2027-01", RaiseMonthState::NotPaid),
            ("2027-02", RaiseMonthState::Open)
        ]
    );

    // A raise from 1 January: the closed month owes it as a difference, the open one pays it itself, also once it is locked again.
    let mut later = w.form(day(2027, 1, 1)).await;
    later.basic_salary = Money::from_halalas(650_000);
    later.keep_later_changes = true;
    let shown = w.preview_as(&w.hr, w.person, &later).await.unwrap();
    assert!(shown.months[0].raise_left_unpaid);
    later.check = Some(shown.check);
    w.change(&later).await.unwrap();
    // It is lower than the raise that was left unpaid: 500 a month of that one stay open (q1108-5).
    let partly = [
        ("2027-01", RaiseMonthState::PartlyPaid),
        ("2027-02", RaiseMonthState::PartlyPaid),
    ];
    let both = |raise: &salary_kinds::RaiseWithoutPastPay| -> Vec<_> {
        let halalas = |amount: Option<Money>| amount.map(Money::halalas);
        let months = raise.months.iter();
        months
            .map(|one| (halalas(one.agreed_amount), halalas(one.paid_amount)))
            .collect()
    };
    let now = w.left_unpaid(march).await;
    assert_eq!(states(&now[0]), partly);
    assert_eq!(both(&now[0]), [(Some(700_000), Some(650_000)); 2]);
    w.calculate(february).await;
    w.move_to(february, RunStatus::Locked).await;
    w.calculate(march).await;
    let now = w.left_unpaid(march).await;
    assert_eq!(states(&now[0]), partly);
    assert_eq!(both(&now[0]), [(Some(700_000), Some(650_000)); 2]);

    // So a third raise over them pays only what it adds (q1108-1).
    let mut third = w.form(day(2027, 1, 1)).await;
    third.basic_salary = Money::from_halalas(710_000);
    third.keep_later_changes = true;
    let shown = w.preview_as(&w.hr, w.person, &third).await.unwrap();
    assert_eq!(shown.months.len(), 2);
    assert!(shown.months.iter().all(|month| !month.raise_left_unpaid));
    third.check = Some(shown.check);
    w.change(&third).await.unwrap();
    let now = w.left_unpaid(march).await;
    assert_eq!(
        states(&now[0]),
        [
            ("2027-01", RaiseMonthState::PaidByLaterChange),
            ("2027-02", RaiseMonthState::PaidByLaterChange)
        ]
    );
    assert_eq!(both(&now[0]), [(Some(700_000), Some(710_000)); 2]);

    // The differences are taken back: nothing pays January after all, and February keeps what its own run paid.
    let mut tx = app.begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE payroll_payslip_corrections SET cancelled_at = now(), cancel_reason = 'MISTAKE' \
         WHERE contract_pay_change_id IS NOT NULL",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        states(&w.left_unpaid(march).await[0]),
        [("2027-01", RaiseMonthState::NotPaid), partly[1]]
    );
    w.db.drop_database().await;
}

/// T-0280 S7: whoever chose not to pay the past does not approve that run in somebody's place, the account owner excepted; and the
/// employee himself is not told who chose it.
#[tokio::test]
async fn whoever_left_the_past_unpaid_does_not_approve_the_run() {
    use approvals::{StandInAttempt, StandInGuard};

    let w = world().await;
    w.months_left_unpaid(700_000).await;
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let admin = || member_with_role(migrator, app, w.tenant, DefaultRole::HrAdmin);
    let (chooser, other) = (admin().await, admin().await);
    let owner = member_with_role(migrator, app, w.tenant, DefaultRole::Owner).await;
    w.leave_unpaid(&chooser, 710_000).await;
    w.leave_unpaid(&owner, 720_000).await;
    let march = w.calculated("2027-03").await;
    assert_eq!(w.left_unpaid(march).await.len(), 3);

    let asked = async |who: &Principal, run: Uuid| {
        let mut tx = app.begin_tenant(&w.tenant).await.unwrap();
        let attempt = StandInAttempt {
            request_type_code: "payroll_run",
            entity_ref: Some(run),
            membership_id: who.membership_id,
        };
        let guard = payroll::stand_in::PreparersGuard;
        guard.check(&mut tx, attempt).await
    };
    let refused = asked(&chooser, march).await.unwrap_err();
    assert_eq!(refused.details[0].code, "PREPARED_THE_RUN");
    asked(&owner, march).await.unwrap();
    asked(&other, march).await.unwrap();
    // The next month pays nothing of that choice.
    w.move_to(march, RunStatus::Locked).await;
    let april = w.calculated("2027-04").await;
    asked(&chooser, april).await.unwrap();

    let mut tx = app.begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET membership_id = $2 WHERE id = $1")
        .bind(w.person)
        .bind(other.membership_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let own = salary_kinds::list(&w.module, &caller(&other), march).await;
    for one in own.unwrap().items {
        assert!(one.recorded_by.is_none() && one.reason.is_none());
        assert!(one.history_event_id.is_none() && !one.not_paid_reason.is_empty());
    }
    w.db.drop_database().await;
}

/// T-0280 S7: a correction is of the open payroll month: not of a closed one, whatever was looked at, and not planned ahead.
#[tokio::test]
async fn a_correction_starts_in_the_open_month() {
    let w = world().await;
    let february = w.calculated("2027-02").await;
    w.move_to(february, RunStatus::Locked).await;
    let form = async |from: NaiveDate| {
        let mut input = w.form(from).await;
        input.basic_salary = Money::from_halalas(610_000);
        input.kind = Some(SalaryChangeKind::Correction);
        input
    };
    let mut closed = form(day(2027, 2, 1)).await;
    closed.check = Some("x".to_owned());
    for error in [
        w.change(&closed).await.unwrap_err(),
        w.preview_as(&w.hr, w.person, &closed).await.unwrap_err(),
    ] {
        assert_eq!(error.details[0].code, salary::MONTH_CLOSED);
    }
    let error = w.change(&form(day(2027, 4, 1)).await).await.unwrap_err();
    assert_eq!(error.details[0].code, salary_kinds::CORRECTION_SCHEDULED);
    w.change(&form(day(2027, 3, 10)).await).await.unwrap();

    // March is closed too: April is the open month now.
    let march = w.calculated("2027-03").await;
    w.move_to(march, RunStatus::Locked).await;
    let mut april = form(day(2027, 4, 1)).await;
    april.basic_salary = Money::from_halalas(620_000);
    w.change(&april).await.unwrap();
    w.db.drop_database().await;
}
