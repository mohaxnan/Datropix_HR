//! The fixed monthly commission in the contribution wage (T-0291 S-E, migration 0169): counted only from the version on that says so, for
//! its own law, never in a locked month; and a new rate version asks for a new calculation. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod group_world;

use group_world::{World, approve, caller, locked, meta, refused, world};
use kernel::{AppError, CivilDate, ErrorCode, Money, PageRequest};
use payroll::gosi::{self, GosiRate, GosiRateInput, GosiRegime};
use payroll::insurance_people::{self, InsuranceFilter, InsuranceIssue, InsurancePerson};
use payroll::payslips::Payslip;
use payroll::runs::{EntryKind, RunEntryInput, RunStatus};
use uuid::Uuid;

const JANUARY: &str = "2027-01";
const FEBRUARY: &str = "2027-02";

/// The old law from a day of 2027, with the figures of the ready version.
fn version(month: u32, day: u32, counts_commission: Option<bool>) -> GosiRateInput {
    GosiRateInput {
        regime: GosiRegime::SaudiLegacy,
        effective_from: CivilDate::from_ymd(2027, month, day).unwrap(),
        employee_rate_bp: 975,
        employer_rate_bp: 1_175,
        branches: None,
        min_wage: Money::from_halalas(150_000),
        max_wage: Money::from_halalas(4_500_000),
        counts_commission,
        note: None,
    }
}

async fn enter(w: &World, input: &GosiRateInput) -> Result<GosiRate, AppError> {
    gosi::create(&w.module, &caller(&w.owner), &meta(), input).await
}

/// A monthly amount of `code` from `from` on.
async fn monthly(w: &World, employee: Uuid, code: &str, amount: i64, from: &str) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_pay_components (tenant_id, employee_id, code, name_ar, name_en, amount, effective_from) \
         VALUES ($1, $2, $3, 'عمولة', 'Commission', $4, $5::date)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(code)
    .bind(amount)
    .bind(from)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// A Saudi of the old law with 6 000.00 and a commission of 1 500.00 from his first day.
async fn hire(w: &World, code: &str, from: &str, registered: Option<bool>, pensioner: bool) {
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, family_name_en, \
         nationality, gender, hire_date, legal_entity_id, birth_date) \
         VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', $3::date, $4, DATE '1960-01-01') \
         RETURNING id",
    )
    .bind(t)
    .bind(code)
    .bind(from)
    .bind(w.entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    // As the people module writes them: these columns take no INSERT.
    sqlx::query(
        "UPDATE employees SET gosi_registered = $3, gosi_prior_periods = true, \
           gosi_case = CASE WHEN $4 THEN 'PENSIONER' END WHERE tenant_id = $1 AND id = $2",
    )
    .bind(t)
    .bind(id)
    .bind(registered)
    .bind(pensioner)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
         housing_allowance) VALUES ($1, $2, 'INDEFINITE', $3::date, 48, 600000, 0)",
    )
    .bind(t)
    .bind(id)
    .bind(from)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    monthly(w, id, "COMMISSION_ALLOWANCE", 150_000, from).await;
}

async fn registered_wage(w: &World, employee: Uuid, wage: i64) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE employees SET gosi_registered_wage = $3, gosi_registered_wage_on = DATE '2027-01-01' \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(wage)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn listed(w: &World) -> Vec<InsurancePerson> {
    let page = PageRequest::new(None, None).unwrap();
    let all = InsuranceFilter::default();
    insurance_people::list(&w.module, &caller(&w.hr), &meta(), &all, &page)
        .await
        .unwrap()
        .items
}

async fn slip(w: &World, run: Uuid, employee: Uuid) -> Payslip {
    payroll::payslips::get(&w.module, &caller(&w.hr), run, employee)
        .await
        .unwrap()
}

fn without_id(slip: &Payslip) -> serde_json::Value {
    let mut content = serde_json::to_value(slip).unwrap();
    content.as_object_mut().unwrap().remove("id");
    content
}

/// January is locked before, February counts: E1 has a commission of 1 500.00, E2 one that passes the highest wage, E3 one typed into the
/// run. Beside them a joiner of the middle of February, one who is not registered and a pensioner.
#[tokio::test]
async fn the_fixed_commission_counts_from_the_version_that_says_so() {
    let w = world().await;
    let fixed = "COMMISSION_ALLOWANCE";
    monthly(&w, w.people[0], fixed, 150_000, "2027-01-01").await;
    monthly(&w, w.people[1], fixed, 4_500_000, "2027-01-01").await;
    monthly(&w, w.people[2], "TRANSPORT", 60_000, "2027-01-01").await;
    hire(&w, "E4", "2027-02-15", Some(true), false).await;
    hire(&w, "E5", "2020-01-01", Some(false), false).await;
    hire(&w, "E6", "2020-01-01", Some(true), true).await;
    registered_wage(&w, w.people[0], 750_000).await;
    let group = w.default_group().await;
    let january = w.open(group, JANUARY).await;

    // As before this release: nobody said that it counts.
    let differs = |rows: &[InsurancePerson]| rows[0].issues.contains(&InsuranceIssue::WageDiffers);
    let rows = listed(&w).await;
    assert_eq!(rows[0].insurable_wage, Some(Money::from_halalas(600_000)));
    assert!(rows.iter().all(|row| row.insurable_commission.is_none()));
    assert!(differs(&rows), "7 500.00 at the authority, 6 000.00 here");
    locked(&w, january).await;
    let paid = slip(&w, january, w.people[0]).await;
    assert_eq!(paid.facts.insurable_wage, Some(600_000));
    assert_eq!(paid.facts.insurable_commission, None);

    let february = w.open(group, FEBRUARY).await;
    w.calculate(february).await;
    let before = slip(&w, february, w.people[2]).await;
    let made = enter(&w, &version(2, 1, Some(true))).await.unwrap();
    assert!(made.counts_commission);
    assert!(w.run(february).await.needs_recalculation);
    let typed = RunEntryInput {
        days: None,
        employee_id: w.people[2],
        kind: EntryKind::Addition,
        code: Some("COMMISSION".to_owned()),
        name_ar: None,
        name_en: None,
        amount: Some(Money::from_halalas(100_000)),
        overtime_minutes: None,
        note: Some("synthetic".to_owned()),
        idempotency_key: None,
        consent_on: None,
        reason: None,
        payment_way: None,
    };
    payroll::runs::add_entry(&w.module, &caller(&w.hr), &meta(), february, &typed)
        .await
        .unwrap();
    let rows = listed(&w).await;
    w.calculate(february).await;
    let codes: Vec<&str> = rows
        .iter()
        .map(|row| row.employee.employee_code.as_str())
        .collect();
    assert_eq!(codes, ["E1", "E2", "E3", "E4", "E5", "E6"]);
    // Wage, his share, the employer's share, the commission in it.
    let expected = [
        (Some(750_000), Some(73_125), Some(88_125), Some(150_000)),
        (
            Some(4_500_000),
            Some(438_750),
            Some(528_750),
            Some(4_500_000),
        ),
        (Some(450_000), Some(43_875), Some(52_875), None),
        // 7 500.00 for 14 of 28 days.
        (Some(375_000), Some(36_563), Some(44_063), Some(150_000)),
        (None, None, None, None),
        (Some(750_000), Some(0), Some(15_000), Some(150_000)),
    ];
    for (row, (wage, employee, employer, commission)) in rows.iter().zip(expected) {
        let code = &row.employee.employee_code;
        let halalas = |amount: Option<Money>| amount.map(Money::halalas);
        assert_eq!(halalas(row.insurable_wage), wage, "{code}");
        assert_eq!(halalas(row.employee_share), employee, "{code}");
        assert_eq!(halalas(row.employer_share), employer, "{code}");
        assert_eq!(halalas(row.insurable_commission), commission, "{code}");
        // The run takes what the list said.
        let slip = slip(&w, february, row.employee.id).await;
        assert_eq!(slip.facts.insurable_wage, wage, "{code}");
        assert_eq!(slip.facts.insurable_commission, commission, "{code}");
        let insurance = slip.social_insurance.as_ref();
        let shares = |one: fn(&payroll::payslips::PayslipSocialInsurance) -> Money| {
            insurance.map(|insurance| one(insurance).halalas())
        };
        assert_eq!(shares(|one| one.employee_share), employee, "{code}");
        assert_eq!(shares(|one| one.employer_share), employer, "{code}");
    }
    assert!(!differs(&rows));
    let typed = slip(&w, february, w.people[2]).await;
    assert_eq!(
        typed.net_amount.halalas(),
        before.net_amount.halalas() + 100_000,
        "the typed commission is paid and counts in no insurance"
    );
    assert_eq!(slip(&w, january, w.people[0]).await, paid);
    w.db.drop_database().await;
}

/// While no version says it, the payslips of people with a commission are those of before, and a version that leaves it out goes on as the
/// one before. What changes it never reaches a locked month; what does not is taken as today.
#[tokio::test]
async fn a_version_changes_what_counts_only_after_the_locked_months() {
    let w = world().await;
    monthly(
        &w,
        w.people[0],
        "COMMISSION_ALLOWANCE",
        150_000,
        "2027-01-01",
    )
    .await;
    let group = w.default_group().await;
    let january = w.open(group, JANUARY).await;
    w.calculate(january).await;
    let first = slip(&w, january, w.people[0]).await;
    let plain = enter(&w, &version(1, 1, None)).await.unwrap();
    assert!(!plain.counts_commission);
    w.calculate(january).await;
    let again = slip(&w, january, w.people[0]).await;
    // Only the split is gone, which this version was entered without.
    let strip = |slip: &Payslip| {
        let mut content = without_id(slip);
        content["facts"]
            .as_object_mut()
            .unwrap()
            .remove("gosi_branches");
        let insurance = content["social_insurance"].as_object_mut().unwrap();
        insurance.remove("branches");
        content
    };
    assert_eq!(strip(&again), strip(&first));
    locked(&w, january).await;

    for (day, what) in [(2, "inside the locked month"), (31, "its last day")] {
        let answer = enter(&w, &version(1, day, Some(true))).await;
        let error = answer.as_ref().unwrap_err();
        assert!(error.message.contains(JANUARY), "{what}");
        refused(
            answer,
            ErrorCode::Conflict,
            "effective_from",
            "LOCKED_MONTH",
        );
    }
    let plain = enter(&w, &version(1, 15, None)).await.unwrap();
    assert!(
        !plain.counts_commission,
        "a date that changes no wage is taken"
    );

    assert!(
        enter(&w, &version(2, 1, Some(true)))
            .await
            .unwrap()
            .counts_commission
    );
    assert!(
        enter(&w, &version(3, 1, None))
            .await
            .unwrap()
            .counts_commission
    );
    let february = w.open(group, FEBRUARY).await;
    locked(&w, february).await;
    let paid = slip(&w, february, w.people[0]).await;
    assert_eq!(paid.facts.insurable_wage, Some(750_000));
    refused(
        enter(&w, &version(2, 10, Some(false))).await,
        ErrorCode::Conflict,
        "effective_from",
        "LOCKED_MONTH",
    );
    assert!(
        !enter(&w, &version(4, 1, Some(false)))
            .await
            .unwrap()
            .counts_commission
    );

    // The other laws are as they were.
    let list = gosi::list(&w.module, &caller(&w.owner))
        .await
        .unwrap()
        .items;
    let others = list
        .iter()
        .filter(|rate| rate.regime != GosiRegime::SaudiLegacy);
    assert!(others.clone().count() > 1 && others.clone().all(|rate| !rate.counts_commission));
    w.db.drop_database().await;
}

/// A calculated run says by itself that it is to be calculated again once a version it must count with was entered: another lowest wage at
/// the same rates is enough. A version of another month or of a law nobody in it is under is not.
#[tokio::test]
async fn a_new_rate_version_asks_for_a_calculation() {
    let w = world().await;
    let run = w.open(w.default_group().await, JANUARY).await;
    w.calculate(run).await;
    let higher = |month| GosiRateInput {
        min_wage: Money::from_halalas(700_000),
        ..version(month, 1, None)
    };
    enter(&w, &higher(2)).await.unwrap();
    let foreigners = GosiRateInput {
        regime: GosiRegime::NonSaudi,
        ..higher(1)
    };
    enter(&w, &foreigners).await.unwrap();
    assert!(!w.run(run).await.needs_recalculation);

    enter(&w, &higher(1)).await.unwrap();
    assert!(w.run(run).await.needs_recalculation);
    let me = caller(&w.hr);
    let early = payroll::runs::review(&w.module, &me, &meta(), run).await;
    assert_eq!(early.unwrap_err().code, ErrorCode::Conflict);
    w.calculate(run).await;
    assert!(!w.run(run).await.needs_recalculation);
    let slip = slip(&w, run, w.people[0]).await;
    assert_eq!(slip.facts.insurable_wage, Some(700_000));
    w.db.drop_database().await;
}

/// Until a transaction of this database waits for an advisory lock.
async fn somebody_waits(w: &World) {
    let sql = "SELECT count(*) FROM pg_locks WHERE locktype = 'advisory' AND NOT granted \
               AND database = (SELECT oid FROM pg_database WHERE datname = current_database())";
    for _ in 0..600 {
        let waiting: i64 = sqlx::query_scalar(sql)
            .fetch_one(w.db.migrator())
            .await
            .unwrap();
        if waiting > 0 {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("nobody waited for the lock");
}

/// q0173-1: a version never falls between the reading of a calculation and its commit. While something holds the rates, or works on a
/// run the version reaches, it is refused and nothing is stored; and a calculation waits while a version is being stored.
#[tokio::test]
async fn a_version_and_a_calculation_never_pass_each_other() {
    let w = world().await;
    let run = w.open(w.default_group().await, JANUARY).await;
    w.calculate(run).await;
    let tenant = *w.tenant.tenant_id.as_uuid();
    let stored = async || {
        let list = gosi::list(&w.module, &caller(&w.owner)).await.unwrap();
        list.items.len()
    };
    let before = stored().await;

    let mut reading = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "SELECT pg_advisory_xact_lock_shared(hashtextextended('payroll.gosi_rates:' || $1::text, 0))",
    )
    .bind(tenant)
    .execute(&mut *reading)
    .await
    .unwrap();
    let busy = enter(&w, &version(1, 1, None)).await.unwrap_err();
    assert_eq!(busy.details[0].code, "PAYROLL_BUSY");
    reading.rollback().await.unwrap();

    let mut working = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("SELECT id FROM payroll_runs WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(tenant)
        .bind(run)
        .execute(&mut *working)
        .await
        .unwrap();
    let busy = enter(&w, &version(1, 1, None)).await.unwrap_err();
    assert_eq!(busy.details[0].code, "PAYROLL_BUSY");
    working.rollback().await.unwrap();
    assert_eq!(stored().await, before);
    assert!(!w.run(run).await.needs_recalculation);

    let mut storing = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('payroll.gosi_rates:' || $1::text, 0))",
    )
    .bind(tenant)
    .execute(&mut *storing)
    .await
    .unwrap();
    let release = async {
        somebody_waits(&w).await;
        storing.rollback().await.unwrap();
    };
    let (calculated, ()) = tokio::join!(w.calculate(run), release);
    assert!(!calculated.needs_recalculation);
    w.db.drop_database().await;
}

/// q1116-1: the locking of a run holds the rates until its commit, not only while it checks the pay. The lock is stopped between the two
/// by a trigger of this test, and a version that would count the commission in the month being locked is refused.
#[tokio::test]
async fn no_version_passes_a_run_that_is_being_locked() {
    let w = world().await;
    let run = w.open(w.default_group().await, JANUARY).await;
    w.calculate(run).await;
    let me = caller(&w.hr);
    payroll::runs::review(&w.module, &me, &meta(), run)
        .await
        .unwrap();
    approve(&w, run).await;
    sqlx::raw_sql(
        "CREATE FUNCTION test_stop_at_lock() RETURNS trigger LANGUAGE plpgsql AS \
         $$ BEGIN PERFORM pg_advisory_xact_lock(1116); RETURN NEW; END $$; \
         CREATE TRIGGER test_stop_at_lock BEFORE UPDATE ON payroll_runs \
         FOR EACH ROW WHEN (NEW.status = 'LOCKED') EXECUTE FUNCTION test_stop_at_lock();",
    )
    .execute(w.db.migrator())
    .await
    .unwrap();
    let mut gate = w.db.migrator().begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(1116)")
        .execute(&mut *gate)
        .await
        .unwrap();
    let request = meta();
    let locking = payroll::runs::lock(&w.module, &me, &request, run);
    let entering = async {
        somebody_waits(&w).await;
        let answer = enter(&w, &version(1, 1, Some(true))).await;
        gate.rollback().await.unwrap();
        answer
    };
    let (locked_run, answer) = tokio::join!(locking, entering);
    assert_eq!(locked_run.unwrap().status, RunStatus::Locked);
    assert_eq!(answer.unwrap_err().details[0].code, "PAYROLL_BUSY");
    refused(
        enter(&w, &version(1, 1, Some(true))).await,
        ErrorCode::Conflict,
        "effective_from",
        "LOCKED_MONTH",
    );
    w.db.drop_database().await;
}

/// q1116-4: the rate of a non-Saudi stands in for a Saudi pensioner whose own version has no split, so a new one reaches his run too;
/// with a split it does not.
#[tokio::test]
async fn a_rate_of_foreigners_reaches_the_pensioner_it_stands_in_for() {
    let w = world().await;
    hire(&w, "E4", "2020-01-01", Some(true), true).await;
    let run = w.open(w.default_group().await, JANUARY).await;
    w.calculate(run).await;
    let foreigners = |day| GosiRateInput {
        regime: GosiRegime::NonSaudi,
        ..version(1, day, None)
    };
    enter(&w, &foreigners(1)).await.unwrap();
    assert!(!w.run(run).await.needs_recalculation, "his own split holds");

    let own = enter(&w, &version(1, 1, None)).await.unwrap();
    assert_eq!(own.next_entered_from, None);
    w.calculate(run).await;
    enter(&w, &foreigners(2)).await.unwrap();
    assert!(w.run(run).await.needs_recalculation);
    w.db.drop_database().await;
}
