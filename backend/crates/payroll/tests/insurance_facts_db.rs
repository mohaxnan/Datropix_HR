//! The social insurance facts of a person and the calculation that follows them (T-0291 S-A, migration 0153): nothing recorded =
//! the pay of the release before, a change marks the open runs and calculates nothing, a locked month stays. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod group_world;

use chrono::NaiveDate;
use group_world::{World, approve, caller, forbidden, locked, meta, queued, world};
use kernel::{AppError, CivilDate, ErrorCode, RecordedDate};
use payroll::calc::LineKind;
use payroll::corrections::{
    PayslipCorrectedLine, PayslipCorrectionDraft, PayslipCorrectionInput, PayslipCorrectionPreview,
};
use payroll::gosi::{GosiBasis, GosiReduction};
use payroll::payslips::Payslip;
use payroll::run_operations::RunAction;
use payroll::runs::RunStatus;
use payroll::time_locks::{LockedMonths, RecordFollows};
use people::Ctx;
use people::employees::{self, EmployeeInput, Gender};
use people::payroll_details::{
    self, GosiCase, PayrollDetails, PayrollDetailsInput, SalaryDestination,
};
use uuid::Uuid;

const JANUARY: &str = "2027-01";
const FEBRUARY: &str = "2027-02";
const MARCH: &str = "2027-03";

fn facts() -> PayrollDetailsInput {
    PayrollDetailsInput {
        salary_destination: SalaryDestination::BankAccountKsa,
        payroll_card_number: None,
        foreign_account: None,
        foreign_bank_bic: None,
        foreign_bank_name: None,
        gosi_prior_periods: None,
        gosi_registered_basic: None,
        gosi_registered_housing: None,
        gosi_registered_commission: None,
        gosi_registered_wage: None,
        gosi_registered_wage_on: None,
        gosi_registered: None,
        gosi_number: None,
        gosi_registered_on: None,
        gosi_case: None,
        gosi_applies_from: None,
        gosi_later_facts: None,
        gosi_change_reason: Some("As GOSI shows it".into()),
    }
}

fn registered(registered: bool) -> PayrollDetailsInput {
    PayrollDetailsInput {
        gosi_registered: Some(Some(registered)),
        ..facts()
    }
}

/// As the api saves them: HR admin, with payroll beside it.
async fn save(
    w: &World,
    employee: Uuid,
    input: &PayrollDetailsInput,
) -> Result<PayrollDetails, AppError> {
    let by = caller(&w.hr);
    let ctx = Ctx {
        database: w.db.app_user(),
        keyring: None,
        caller: &by,
    };
    payroll_details::update_marking(&ctx, &meta(), employee, input, &LockedMonths).await
}

async fn born(w: &World, employee: Uuid, on: NaiveDate) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET birth_date = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(employee)
        .bind(on)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn slip(w: &World, run: Uuid, person: usize) -> Payslip {
    payroll::payslips::get(&w.module, &caller(&w.hr), run, w.people[person])
        .await
        .unwrap()
}

/// (kind, code, amount, rate) of every line.
fn lines(slip: &Payslip) -> Vec<(LineKind, &str, i64, Option<i32>)> {
    let lines = slip.lines.iter();
    lines
        .map(|line| (line.kind, line.code.as_str(), line.amount, line.rate_bp))
        .collect()
}

/// The whole payslip without its id, which every calculation gives anew.
fn content(slip: &Payslip) -> serde_json::Value {
    let mut content = serde_json::to_value(slip).unwrap();
    content.as_object_mut().unwrap().remove("id");
    content
}

/// The golden test: three Saudis of the old law by their hire date, nothing recorded. Lines and totals are written out, as the
/// release before calculated them; the only thing new is that the payslip says the shares rest on an assumption.
#[tokio::test]
async fn without_a_recorded_fact_every_payslip_is_as_before() {
    let w = world().await;
    let run = w.open(w.default_group().await, JANUARY).await;
    w.calculate(run).await;
    // 9.75 % and 11.75 % of 6 000, 5 000 and 4 500.
    for (person, wage, employee, employer) in [
        (0, 600_000, 58_500, 70_500),
        (1, 500_000, 48_750, 58_750),
        (2, 450_000, 43_875, 52_875),
    ] {
        let slip = slip(&w, run, person).await;
        assert_eq!(
            lines(&slip),
            vec![
                (LineKind::Earning, "BASIC", wage, None),
                (LineKind::Deduction, "GOSI_EMPLOYEE", employee, Some(975)),
                (LineKind::Employer, "GOSI_EMPLOYER", employer, Some(1175)),
            ]
        );
        assert_eq!(slip.net_amount.halalas(), wage - employee);
        assert_eq!(slip.employer_contribution.halalas(), employer);
        assert_eq!(slip.facts.insurable_wage, Some(wage));
        assert_eq!(slip.facts.gosi_basis, Some(GosiBasis::Assumed));
        assert_eq!(slip.facts.gosi_reduction, None);
    }

    // To record that he is registered, since when and that he is a contributor changes no halala either.
    let before = slip(&w, run, 0).await;
    let usual = PayrollDetailsInput {
        gosi_prior_periods: Some(true),
        gosi_registered_on: Some(CivilDate::from_ymd(2020, 1, 1)),
        gosi_case: Some(Some(GosiCase::Active)),
        ..registered(true)
    };
    save(&w, w.people[0], &usual).await.unwrap();
    w.calculate(run).await;
    let after = slip(&w, run, 0).await;
    assert_eq!(after.facts.gosi_basis, Some(GosiBasis::Recorded));
    let mut expected = content(&before);
    expected["facts"]["gosi_basis"] = serde_json::json!("RECORDED");
    assert_eq!(content(&after), expected);
    w.db.drop_database().await;
}

/// HR records that one of three is not registered: the calculated run asks for a calculation and keeps its payslips until HR
/// does it. Then he alone has no share of either side.
#[tokio::test]
async fn who_is_not_registered_has_no_share_after_the_next_calculation() {
    let w = world().await;
    let run = w.open(w.default_group().await, JANUARY).await;
    let before = w.calculate(run).await;
    let slips = [slip(&w, run, 0).await, slip(&w, run, 1).await];

    save(&w, w.people[0], &registered(false)).await.unwrap();
    let marked = w.run(run).await;
    assert!(marked.needs_recalculation);
    assert_eq!(marked.net_total, before.net_total);
    assert_eq!(slip(&w, run, 0).await, slips[0]);

    // The worker calculates a large run with its own database role.
    queued(&w, RunAction::Calculate, run).await;
    let after = w.run(run).await;
    assert!(!after.needs_recalculation);
    let free = slip(&w, run, 0).await;
    assert_eq!(
        lines(&free),
        vec![(LineKind::Earning, "BASIC", 600_000, None)]
    );
    assert_eq!(free.net_amount.halalas(), 600_000);
    assert_eq!(free.social_insurance, None);
    assert_eq!(free.facts.insurable_wage, None);
    assert_eq!(free.facts.gosi_basis, Some(GosiBasis::Recorded));
    assert_eq!(
        free.facts.gosi_reduction,
        Some(GosiReduction::NotRegistered)
    );
    assert_eq!(content(&slip(&w, run, 1).await), content(&slips[1]));
    assert_eq!(
        after.employer_contribution_total.halalas(),
        before.employer_contribution_total.halalas() - 70_500
    );

    // The same again changes no fact, so no calculation is asked for.
    save(&w, w.people[0], &registered(false)).await.unwrap();
    assert!(!w.run(run).await.needs_recalculation);
    w.db.drop_database().await;
}

/// A pensioner of 60 and more of the old law: the employer's 2 % of hazards on the same wage. A younger one goes on as usual.
#[tokio::test]
async fn a_pensioner_of_age_costs_only_the_hazards_share() {
    let w = world().await;
    let run = w.open(w.default_group().await, JANUARY).await;
    let pensioner = PayrollDetailsInput {
        gosi_prior_periods: Some(true),
        gosi_case: Some(Some(GosiCase::Pensioner)),
        ..registered(true)
    };
    let date = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
    born(&w, w.people[0], date(1967, 1, 1)).await;
    born(&w, w.people[1], date(1967, 1, 2)).await;
    for person in &w.people {
        save(&w, *person, &pensioner).await.unwrap();
    }
    w.calculate(run).await;
    let of_age = slip(&w, run, 0).await;
    assert_eq!(
        lines(&of_age),
        vec![
            (LineKind::Earning, "BASIC", 600_000, None),
            (LineKind::Employer, "GOSI_EMPLOYER", 12_000, Some(200)),
        ]
    );
    assert_eq!(of_age.net_amount.halalas(), 600_000);
    let insurance = of_age.social_insurance.clone().unwrap();
    assert_eq!(
        (
            insurance.employee_share.halalas(),
            insurance.employer_share.halalas()
        ),
        (0, 12_000)
    );
    assert_eq!(
        of_age.facts.gosi_reduction,
        Some(GosiReduction::HazardsOnly)
    );
    // A day too young, and no birth date at all: an open question of law, so nothing stops, and the payslip says so.
    for (person, employee) in [(1, 48_750), (2, 43_875)] {
        let young = slip(&w, run, person).await;
        let insurance = young.social_insurance.clone().unwrap();
        assert_eq!(insurance.employee_share.halalas(), employee);
        assert_eq!(young.facts.gosi_basis, Some(GosiBasis::Assumed));
        assert_eq!(young.facts.gosi_reduction, None);
    }
    w.db.drop_database().await;
}

/// January is locked, February calculated: the fact leaves January as it was paid and marks February.
#[tokio::test]
async fn a_locked_month_never_changes() {
    let w = world().await;
    let group = w.default_group().await;
    let january = w.open(group, JANUARY).await;
    locked(&w, january).await;
    let paid = w.run(january).await;
    let slip_paid = slip(&w, january, 0).await;
    let february = w.open(group, FEBRUARY).await;
    w.calculate(february).await;

    save(&w, w.people[0], &registered(false)).await.unwrap();
    assert_eq!(w.run(january).await, paid);
    assert_eq!(slip(&w, january, 0).await, slip_paid);
    assert!(w.run(february).await.needs_recalculation);
    w.calculate(february).await;
    assert_eq!(slip(&w, february, 0).await.net_amount.halalas(), 600_000);
    assert_eq!(slip(&w, january, 0).await, slip_paid);
    w.db.drop_database().await;
}

/// An approved run is not locked with shares that no longer hold: it goes back to be calculated, as for any other change.
#[tokio::test]
async fn an_approved_run_goes_back_instead_of_being_locked() {
    let w = world().await;
    let run = w.open(w.default_group().await, JANUARY).await;
    w.calculate(run).await;
    let me = caller(&w.hr);
    payroll::runs::review(&w.module, &me, &meta(), run)
        .await
        .unwrap();
    approve(&w, run).await;
    save(&w, w.people[0], &registered(false)).await.unwrap();
    assert_eq!(w.run(run).await.status, RunStatus::Approved);
    let error = payroll::runs::lock(&w.module, &me, &meta(), run)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    let named = |field: &str, code: &str| {
        let details = error.details.iter();
        details
            .filter(|d| d.field == field && d.code == code)
            .count()
    };
    assert_eq!(named("run", "INPUTS_CHANGED"), 1, "{error:?}");
    assert_eq!(named("employee:E1", "GOSI_CHANGED"), 1, "{error:?}");
    let back = w.run(run).await;
    assert_eq!(back.status, RunStatus::Calculated);
    assert!(back.needs_recalculation);
    w.db.drop_database().await;
}

/// While somebody works on the run the change is refused at once and nothing of it is stored; without the right, never.
#[tokio::test]
async fn a_change_never_passes_a_run_that_is_being_worked_on() {
    let w = world().await;
    let run = w.open(w.default_group().await, JANUARY).await;
    w.calculate(run).await;
    let mut working = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("SELECT id FROM payroll_runs WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(run)
        .execute(&mut *working)
        .await
        .unwrap();
    let error = save(&w, w.people[0], &registered(false)).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(error.details[0].code, "PAYROLL_BUSY");
    working.rollback().await.unwrap();

    let by = caller(&w.hr);
    let ctx = Ctx {
        database: w.db.app_user(),
        keyring: None,
        caller: &by,
    };
    let stored = payroll_details::get(&ctx, w.people[0]).await.unwrap();
    assert_eq!(stored.gosi_registered, None);
    assert!(!w.run(run).await.needs_recalculation);

    let manager = group_world::member(&w, access::DefaultRole::Employee).await;
    let by = caller(&manager);
    let ctx = Ctx { caller: &by, ..ctx };
    let refused = payroll_details::update_marking(
        &ctx,
        &meta(),
        w.people[0],
        &registered(false),
        &LockedMonths,
    )
    .await;
    forbidden(refused, "an employee without the right");
    w.db.drop_database().await;
}

fn from(month: u32, input: PayrollDetailsInput) -> PayrollDetailsInput {
    PayrollDetailsInput {
        gosi_applies_from: Some(CivilDate::from_ymd(2027, month, 1)),
        ..input
    }
}

const BY_DATA: PayslipCorrectionDraft = PayslipCorrectionDraft {
    start_from: None,
    keep: None,
    lines: None,
};

async fn corrected(w: &World, run: Uuid) -> PayslipCorrectionPreview {
    payroll::corrections::preview(&w.module, &caller(&w.hr), run, w.people[0], &BY_DATA)
        .await
        .unwrap()
}

/// q1064-5: not registered from March on. January, locked with his share, has nothing to correct, and opened again it is calculated
/// with the facts of January. A fact dated into January is a difference, and the correction says where it comes from.
#[tokio::test]
async fn an_earlier_month_keeps_the_facts_of_its_time() {
    let w = world().await;
    let group = w.default_group().await;
    let january = w.open(group, JANUARY).await;
    locked(&w, january).await;
    let february = w.open(group, FEBRUARY).await;
    locked(&w, february).await;
    let march = w.open(group, MARCH).await;
    w.calculate(march).await;

    save(&w, w.people[0], &from(3, registered(false)))
        .await
        .unwrap();
    assert!(w.run(march).await.needs_recalculation);
    w.calculate(march).await;
    assert_eq!(slip(&w, march, 0).await.net_amount.halalas(), 600_000);
    for run in [january, february] {
        let same = corrected(&w, run).await;
        assert!(!same.changed, "the share of that month was right");
        assert!(!same.insurance_fact_changed);
    }

    // April on: March is asked for again, the months before still are not touched.
    save(&w, w.people[0], &from(4, registered(false)))
        .await
        .unwrap();
    assert!(w.run(march).await.needs_recalculation);
    w.calculate(march).await;
    assert_eq!(slip(&w, march, 0).await.net_amount.halalas(), 541_500);

    // He was never registered in February and after: that month paid 585.00 too little, January did not. The save names the locked
    // month it reaches (q1078-4).
    let saved = save(&w, w.people[0], &from(2, registered(false)))
        .await
        .unwrap();
    let reached: Vec<_> = saved
        .gosi_locked_months
        .iter()
        .map(|m| (m.run_id, m.month.as_str()))
        .collect();
    assert_eq!(reached, [(february, FEBRUARY)]);
    assert!(!corrected(&w, january).await.changed);
    let shown = corrected(&w, february).await;
    assert!(shown.insurance_fact_changed);
    assert_eq!(shown.figures.net_difference.halalas(), 58_500);
    assert_eq!(shown.figures.employer_difference.halalas(), -70_500);
    let input = PayslipCorrectionInput {
        draft: BY_DATA,
        check: shown.check,
        reason: "Not registered in that month".into(),
        consent_on: None,
    };
    let me = caller(&w.hr);
    let saved =
        payroll::corrections::create(&w.module, &me, &meta(), february, w.people[0], &input)
            .await
            .unwrap();
    assert!(saved.insurance_fact_changed);

    // q1078-6: the next one is compared with that correction, not with the payslip: nothing is left to correct, and back again is a
    // changed fact although the payslip says the same.
    let same = corrected(&w, february).await;
    assert!(!same.changed && !same.insurance_fact_changed);
    save(&w, w.people[0], &from(2, registered(true)))
        .await
        .unwrap();
    let back = corrected(&w, february).await;
    assert_eq!(back.figures.net_difference.halalas(), -58_500);
    assert!(back.insurance_fact_changed);

    // q0162-5: HR can keep both shares, and then no fact behind them changed. Nobody types a share.
    let shares = ["GOSI_EMPLOYEE", "GOSI_EMPLOYER"];
    let keeping = PayslipCorrectionDraft {
        keep: Some(shares.map(str::to_owned).to_vec()),
        ..BY_DATA
    };
    let kept = payroll::corrections::preview(&w.module, &me, february, w.people[0], &keeping)
        .await
        .unwrap();
    assert!(!kept.changed && !kept.insurance_fact_changed);
    let typing = PayslipCorrectionDraft {
        lines: Some(
            shares
                .map(|code| PayslipCorrectedLine {
                    code: code.to_owned(),
                    days: None,
                    minutes: None,
                    amount: Some(kernel::Money::from_halalas(50_000)),
                })
                .to_vec(),
        ),
        ..BY_DATA
    };
    let refused =
        payroll::corrections::preview(&w.module, &me, february, w.people[0], &typing).await;
    let error = refused.unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    let codes: Vec<_> = error.details.iter().map(|d| d.code.as_str()).collect();
    assert_eq!(codes, ["NOT_ALLOWED", "NOT_ALLOWED"]);
    w.db.drop_database().await;
}

/// The same for a month that is opened again and calculated anew.
#[tokio::test]
async fn a_month_opened_again_counts_with_the_facts_of_its_time() {
    let w = world().await;
    let january = w.open(w.default_group().await, JANUARY).await;
    locked(&w, january).await;
    let paid = slip(&w, january, 0).await;
    save(&w, w.people[0], &from(3, registered(false)))
        .await
        .unwrap();
    payroll::reopen::reopen(
        &w.module,
        &caller(&w.owner),
        &meta(),
        january,
        &payroll::reopen::PayrollRunReopenInput {
            reason: "Synthetic reopen reason".into(),
            expected_reopen_count: 0,
            acknowledge_bank_file: false,
        },
    )
    .await
    .unwrap();
    w.calculate(january).await;
    assert_eq!(lines(&slip(&w, january, 0).await), lines(&paid));
    w.db.drop_database().await;
}

/// q1064-10: the nationality and the birth date of a Saudi decide his shares, so a change marks the calculated runs; his name does
/// not.
#[tokio::test]
async fn another_birth_date_or_nationality_marks_the_calculated_runs() {
    let w = world().await;
    let run = w.open(w.default_group().await, JANUARY).await;
    let by = caller(&w.hr);
    let ctx = Ctx {
        database: w.db.app_user(),
        keyring: None,
        caller: &by,
    };
    let follows = RecordFollows {
        dates: attendance::sheet::SheetDates {
            calendar: std::sync::Arc::new(leave::calendar::LeaveCalendar),
            payroll_locks: std::sync::Arc::new(payroll::time_locks::LockedMonths),
        },
    };
    let as_it_is = EmployeeInput {
        employee_code: "E1".into(),
        first_name_ar: "موظف".into(),
        second_name_ar: None,
        third_name_ar: None,
        family_name_ar: "تجريبي".into(),
        first_name_en: "Synthetic".into(),
        second_name_en: None,
        third_name_en: None,
        family_name_en: "Employee".into(),
        national_id: None,
        iqama_number: None,
        passport_number: None,
        iban: None,
        nationality: "SAU".into(),
        gender: Gender::Male,
        birth_date: None,
        mobile: None,
        hire_date: CivilDate::from_ymd(2020, 1, 1).unwrap(),
        legal_entity_id: w.entity,
        org_unit_id: None,
        position_id: None,
        manager_id: None,
        work_location_id: None,
        business_unit_id: None,
        grade_id: None,
    };
    let renamed = EmployeeInput {
        first_name_en: "Renamed".into(),
        ..as_it_is.clone()
    };
    let born = EmployeeInput {
        birth_date: CivilDate::from_ymd(1967, 1, 1).map(RecordedDate::gregorian),
        ..renamed.clone()
    };
    let foreigner = EmployeeInput {
        nationality: "EGY".into(),
        ..born.clone()
    };
    let foreigner_younger = EmployeeInput {
        birth_date: CivilDate::from_ymd(1977, 1, 1).map(RecordedDate::gregorian),
        ..foreigner.clone()
    };
    for (what, input, marks) in [
        ("another name", &renamed, false),
        ("a birth date", &born, true),
        ("another nationality", &foreigner, true),
        ("the birth date of a foreigner", &foreigner_younger, false),
    ] {
        w.calculate(run).await;
        employees::update(&ctx, &meta(), w.people[0], input, &follows)
            .await
            .unwrap();
        assert_eq!(w.run(run).await.needs_recalculation, marks, "{what}");
    }
    w.db.drop_database().await;
}
