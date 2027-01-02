//! The list "employees and social insurance" (T-0291 S-B): it says of everybody what the calculated run takes, in the month his
//! group runs next, to who may see his pay. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod group_world;

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{DefaultRole, Principal};
use group_world::{
    REGISTRY, World, approve, caller, forbidden, group, locked, member, meta, refused, world,
};
use kernel::{AppError, ErrorCode, PageRequest};
use payroll::gosi::{GosiBasis, GosiReduction, GosiRegime};
use payroll::group_rights::GroupRole;
use payroll::insurance_people::{
    self, CaseFilter, InsuranceFilter, InsuranceIssue, InsurancePerson, InsurancePersonPage,
    NationalityGroup, RegisteredFilter,
};
use payroll::pay_group_people::{PayGroupManagerInput, PayGroupManagersInput, set_managers};
use payroll::pay_groups::PayGroupMemberInput;
use people::payroll_details::GosiCase;
use secrets::{FieldRef, Keyring, LocalKek};
use uuid::Uuid;

const JANUARY: &str = "2027-01";
const FEBRUARY: &str = "2027-02";

/// An employee of the legal entity of `w`; `wage` = basic and housing of a contract from his first day.
async fn hire(
    w: &World,
    (code, nationality): (&str, &str),
    (from, to): (&str, Option<&str>),
    wage: Option<(i64, i64)>,
) -> Uuid {
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, end_date, status, legal_entity_id) \
         VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', $3, 'MALE', $4::date, $5::date, \
                 CASE WHEN $5::date IS NULL THEN 'ACTIVE' ELSE 'INACTIVE' END, $6) RETURNING id",
    )
    .bind(t)
    .bind(code)
    .bind(nationality)
    .bind(from)
    .bind(to)
    .bind(w.entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    if let Some((basic, housing)) = wage {
        sqlx::query(
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
             housing_allowance) VALUES ($1, $2, 'INDEFINITE', $3::date, 48, $4, $5)",
        )
        .bind(t)
        .bind(id)
        .bind(from)
        .bind(basic)
        .bind(housing)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    id
}

/// What HR recorded of one employee, as it stands in his record.
#[derive(Default)]
struct Facts {
    registered: Option<bool>,
    prior_periods: Option<bool>,
    case: Option<&'static str>,
    born: Option<&'static str>,
    wage: Option<i64>,
}

async fn record(w: &World, employee: Uuid, facts: Facts) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let done = sqlx::query(
        "UPDATE employees SET gosi_registered = $3, gosi_prior_periods = $4, gosi_case = $5, birth_date = $6::date, \
         gosi_registered_wage = $7, gosi_registered_basic = $7, \
         gosi_registered_housing = CASE WHEN $7::bigint IS NULL THEN NULL ELSE 0 END, \
         gosi_registered_wage_on = CASE WHEN $7::bigint IS NULL THEN NULL ELSE DATE '2027-01-01' END \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(facts.registered)
    .bind(facts.prior_periods)
    .bind(facts.case)
    .bind(facts.born)
    .bind(facts.wage)
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(done.rows_affected(), 1);
    tx.commit().await.unwrap();
}

async fn ask(
    w: &World,
    who: &Principal,
    filter: &InsuranceFilter,
) -> Result<InsurancePersonPage, AppError> {
    let page = PageRequest::new(None, None).unwrap();
    insurance_people::list(&w.module, &caller(who), &meta(), filter, &page).await
}

async fn everybody(w: &World) -> Vec<InsurancePerson> {
    ask(w, &w.hr, &InsuranceFilter::default())
        .await
        .unwrap()
        .items
}

fn codes(rows: &[InsurancePerson]) -> Vec<&str> {
    let codes = rows.iter().map(|row| row.employee.employee_code.as_str());
    codes.collect()
}

fn row<'a>(rows: &'a [InsurancePerson], code: &str) -> &'a InsurancePerson {
    let mut of = rows.iter().filter(|row| row.employee.employee_code == code);
    of.next().unwrap()
}

/// E1 to E3 of [`world`] and eight more, one for every way the insurance of a month is read.
async fn all_sorts(w: &World) {
    hire(
        w,
        ("E4", "EGY"),
        ("2021-01-01", None),
        Some((300_000, 75_000)),
    )
    .await;
    hire(w, ("E5", "KWT"), ("2021-01-01", None), Some((700_000, 0))).await;
    // The new law, for the 21 days from the 11th.
    hire(
        w,
        ("E6", "SAU"),
        ("2027-01-11", None),
        Some((800_000, 200_000)),
    )
    .await;
    hire(w, ("E7", "SAU"), ("2020-01-01", None), Some((5_000_000, 0))).await;
    hire(w, ("E8", "SAU"), ("2020-01-01", None), None).await;
    let leaver = ("2020-01-01", Some("2027-01-20"));
    hire(w, ("E9", "SAU"), leaver, Some((640_000, 0))).await;
    hire(w, ("F1", "SAU"), ("2020-01-01", None), Some((100_000, 0))).await;
    hire(w, ("F2", "SAU"), ("2027-02-01", None), Some((900_000, 0))).await;
    // Not registered; a pensioner of 60; a pensioner who is younger.
    record(
        w,
        w.people[0],
        Facts {
            registered: Some(false),
            ..Facts::default()
        },
    )
    .await;
    for (person, born) in [(1, "1966-05-01"), (2, "1980-05-01")] {
        let pensioner = Facts {
            registered: Some(true),
            prior_periods: Some(true),
            case: Some("PENSIONER"),
            born: Some(born),
            wage: None,
        };
        record(w, w.people[person], pensioner).await;
    }
}

/// The proof of the slice: whoever is in the calculated run is in the list with the same law, rates, wage and shares to the halala,
/// and nobody else is in it. The list is read before the calculation, so it says what the run WILL take.
#[tokio::test]
async fn the_list_says_what_the_run_takes() {
    let w = world().await;
    all_sorts(&w).await;
    let run = w.open(w.default_group().await, JANUARY).await;
    let before = everybody(&w).await;
    assert_eq!(
        codes(&before),
        ["E1", "E2", "E3", "E4", "E5", "E6", "E7", "E8", "E9", "F1"],
        "who starts in February is not in the run of January"
    );
    w.calculate(run).await;
    let by = caller(&w.hr);
    for row in &before {
        let code = row.employee.employee_code.as_str();
        let slip = payroll::payslips::get(&w.module, &by, run, row.employee.id)
            .await
            .unwrap();
        assert_eq!(row.month, JANUARY);
        assert_eq!(slip.gosi_regime, Some(row.regime), "{code}");
        let insurance = slip.social_insurance.as_ref();
        assert_eq!(
            row.insurable_wage.map(|wage| wage.halalas()),
            slip.facts.insurable_wage,
            "{code}"
        );
        assert_eq!(
            row.employee_share,
            insurance.map(|one| one.employee_share),
            "{code}"
        );
        assert_eq!(
            row.employer_share,
            insurance.map(|one| one.employer_share),
            "{code}"
        );
        assert_eq!(row.branches, slip.facts.gosi_branches, "{code}");
        if code != "E8" {
            assert_eq!(slip.facts.gosi_basis, Some(row.basis), "{code}");
        }
        assert_eq!(slip.facts.gosi_reduction, row.reduction, "{code}");
        // The rate of each line, 0 without one.
        let rate = |line_code: &str| {
            let mut lines = slip.lines.iter().filter(|line| line.code == line_code);
            lines.next().and_then(|line| line.rate_bp).unwrap_or(0)
        };
        let of_lines = (rate("GOSI_EMPLOYEE"), rate("GOSI_EMPLOYER"));
        let of_row = (row.employee_rate_bp, row.employer_rate_bp);
        assert_eq!(
            (of_row.0.unwrap_or(0), of_row.1.unwrap_or(0)),
            of_lines,
            "{code}"
        );
        assert_eq!(
            row.total_rate_bp,
            of_row.0.zip(of_row.1).map(|(a, b)| a + b)
        );
    }
    assert_eq!(everybody(&w).await, before, "a calculation changes no fact");

    // So that the comparison above compares something: the figures written out.
    let figures = |code: &str| {
        let row = row(&before, code);
        (
            row.regime,
            row.insurable_wage.map(|wage| wage.halalas()),
            row.employee_share.map(|share| share.halalas()),
            row.employer_share.map(|share| share.halalas()),
        )
    };
    let legacy = GosiRegime::SaudiLegacy;
    assert_eq!(figures("E1"), (legacy, None, None, None));
    assert_eq!(
        figures("E2"),
        (legacy, Some(500_000), Some(0), Some(10_000))
    );
    assert_eq!(
        figures("E3"),
        (legacy, Some(450_000), Some(43_875), Some(52_875))
    );
    assert_eq!(
        figures("E4"),
        (GosiRegime::NonSaudi, Some(375_000), Some(0), Some(7_500))
    );
    assert_eq!(figures("E6").0, GosiRegime::SaudiNew);
    // 10 000.00 for 21 of 31 days; 45 000.00 is the highest wage and 1 500.00 the lowest.
    assert_eq!(figures("E6").1, Some(677_419));
    assert_eq!(figures("E7").1, Some(4_500_000));
    assert_eq!(figures("E8"), (legacy, None, None, None));
    assert_eq!(figures("E9").1, Some(412_903));
    assert_eq!(figures("F1").1, Some(150_000));
    w.db.drop_database().await;
}

/// Each remark stands where it belongs, and the basis is ASSUMED exactly when one of its five reasons does.
#[tokio::test]
async fn a_row_says_what_somebody_should_look_at() {
    use InsuranceIssue::{
        GccUnverified, NoBirthDate, NoContract, PensionAge, PensionerUsualShares, RegimeAssumed,
        RegistrationAssumed, WageDiffers,
    };
    let w = world().await;
    all_sorts(&w).await;
    w.open(w.default_group().await, JANUARY).await;
    let known = |born, wage| Facts {
        registered: Some(true),
        prior_periods: Some(true),
        case: Some("ACTIVE"),
        born: Some(born),
        wage,
    };
    let rows = everybody(&w).await;
    let id = |code: &str| row(&rows, code).employee.id;
    // The wage of the cap is what the authority can hold of 50 000.00.
    record(&w, id("E7"), known("1985-02-01", Some(4_500_000))).await;
    record(&w, id("E9"), known("1985-02-01", Some(600_000))).await;
    let old = Facts {
        case: None,
        ..known("1960-01-01", None)
    };
    record(&w, id("F1"), old).await;
    let rows = everybody(&w).await;
    for (code, issues) in [
        ("E1", vec![]),
        ("E2", vec![]),
        ("E3", vec![PensionerUsualShares]),
        ("E4", vec![RegistrationAssumed]),
        ("E5", vec![RegistrationAssumed, GccUnverified]),
        ("E6", vec![RegistrationAssumed, RegimeAssumed, NoBirthDate]),
        ("E7", vec![]),
        (
            "E8",
            vec![RegistrationAssumed, RegimeAssumed, NoBirthDate, NoContract],
        ),
        ("E9", vec![WageDiffers]),
        ("F1", vec![PensionAge]),
    ] {
        let row = row(&rows, code);
        assert_eq!(row.issues, issues, "{code}");
        let assumed = issues.iter().any(|issue| {
            matches!(
                issue,
                RegistrationAssumed
                    | RegimeAssumed
                    | PensionAge
                    | PensionerUsualShares
                    | GccUnverified
            )
        });
        assert_eq!(row.basis == GosiBasis::Assumed, assumed, "{code}");
    }
    let pensioner = row(&rows, "E2");
    assert_eq!(
        (pensioner.age, pensioner.case),
        (Some(60), Some(GosiCase::Pensioner))
    );
    assert_eq!(pensioner.reduction, Some(GosiReduction::HazardsOnly));
    assert!(pensioner.gosi_rate_id.is_some());
    let free = row(&rows, "E1");
    assert_eq!((free.registered, free.gosi_rate_id), (Some(false), None));
    assert_eq!(
        (free.employee_rate_bp, free.total_rate_bp),
        (Some(0), Some(0))
    );
    assert_eq!(row(&rows, "E8").total_rate_bp, None);

    // One filter at a time, two together, the search and the pages.
    let none = InsuranceFilter::default;
    for (filter, expected) in [
        (
            InsuranceFilter {
                nationality_group: Some(NationalityGroup::Gcc),
                ..none()
            },
            vec!["E5"],
        ),
        (
            InsuranceFilter {
                nationality_group: Some(NationalityGroup::Other),
                ..none()
            },
            vec!["E4"],
        ),
        (
            InsuranceFilter {
                regime: Some(GosiRegime::NonSaudi),
                ..none()
            },
            vec!["E4", "E5"],
        ),
        (
            InsuranceFilter {
                registered: Some(RegisteredFilter::No),
                ..none()
            },
            vec!["E1"],
        ),
        (
            InsuranceFilter {
                registered: Some(RegisteredFilter::NotRecorded),
                ..none()
            },
            vec!["E4", "E5", "E6", "E8"],
        ),
        (
            InsuranceFilter {
                basis: Some(GosiBasis::Recorded),
                ..none()
            },
            vec!["E1", "E2", "E7", "E9"],
        ),
        (
            InsuranceFilter {
                case: Some(CaseFilter::Pensioner),
                ..none()
            },
            vec!["E2", "E3"],
        ),
        (
            InsuranceFilter {
                case: Some(CaseFilter::Active),
                ..none()
            },
            vec!["E7", "E9"],
        ),
        (
            InsuranceFilter {
                issue: Some(NoContract),
                ..none()
            },
            vec!["E8"],
        ),
        (
            InsuranceFilter {
                case: Some(CaseFilter::Pensioner),
                basis: Some(GosiBasis::Assumed),
                ..none()
            },
            vec!["E3"],
        ),
        (
            InsuranceFilter {
                q: Some(" f1 ".into()),
                ..none()
            },
            vec!["F1"],
        ),
        (
            InsuranceFilter {
                q: Some("nobody".into()),
                legal_entity_id: Some(w.entity),
                ..none()
            },
            vec![],
        ),
    ] {
        let page = ask(&w, &w.hr, &filter).await.unwrap();
        assert_eq!(codes(&page.items), expected, "{filter:?}");
        assert_eq!(page.total, i64::try_from(expected.len()).unwrap());
    }
    let (mut cursor, mut seen) = (None, Vec::new());
    loop {
        let page = PageRequest::new(Some(4), cursor).unwrap();
        let by = caller(&w.hr);
        let found = insurance_people::list(&w.module, &by, &meta(), &none(), &page)
            .await
            .unwrap();
        assert_eq!(found.total, 10);
        seen.extend(found.items);
        cursor = found.page.next_cursor().map(str::to_owned);
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(seen, rows);
    w.db.drop_database().await;
}

/// Once January is locked the list speaks of February, with the facts that hold there.
#[tokio::test]
async fn after_the_lock_the_list_speaks_of_the_next_month() {
    let w = world().await;
    hire(&w, ("F2", "SAU"), ("2027-02-01", None), Some((900_000, 0))).await;
    hire(
        &w,
        ("F3", "SAU"),
        ("2020-01-01", Some("2027-01-20")),
        Some((900_000, 0)),
    )
    .await;
    let run = w.open(w.default_group().await, JANUARY).await;
    assert_eq!(codes(&everybody(&w).await), ["E1", "E2", "E3", "F3"]);
    locked(&w, run).await;
    let rows = everybody(&w).await;
    assert_eq!(codes(&rows), ["E1", "E2", "E3", "F2"]);
    assert!(rows.iter().all(|row| row.month == FEBRUARY));
    w.db.drop_database().await;
}

async fn place(w: &World, group: Uuid, person: Uuid, from_month: &str) {
    let input = PayGroupMemberInput {
        employee_id: person,
        from_month: from_month.into(),
        expected_pay_group_id: None,
    };
    payroll::pay_groups::place(&w.module, &caller(&w.hr), &meta(), group, &input)
        .await
        .unwrap();
}

/// Somebody who sees the runs of `group` and nothing else.
async fn viewer_of(w: &World, group: Uuid) -> Principal {
    let viewer = member(w, DefaultRole::Employee).await;
    let input = PayGroupManagersInput {
        managers: vec![PayGroupManagerInput {
            membership_id: viewer.membership_id,
            role: GroupRole::RunViewer,
        }],
        expected_version: 1,
    };
    set_managers(&w.module, &caller(&w.owner), &meta(), group, &input)
        .await
        .unwrap();
    viewer
}

fn places(rows: &[InsurancePerson]) -> Vec<(&str, Uuid, &str)> {
    rows.iter()
        .map(|row| {
            let code = row.employee.employee_code.as_str();
            (code, row.pay_group_id, row.month.as_str())
        })
        .collect()
}

/// q1091-1: who moves to another group after the next run of his own is in the next run of both, so he has a row in each, and whoever
/// sees one group sees him there.
#[tokio::test]
async fn who_is_in_two_next_runs_has_two_rows() {
    let w = world().await;
    let (main, other) = (w.default_group().await, group(&w, "أ").await);
    let january = w.open(main, JANUARY).await;
    locked(&w, january).await;
    // The other group never ran: it starts with the month of today, April.
    place(&w, other, w.people[0], "2027-04").await;
    let april = "2027-04";
    let rows = everybody(&w).await;
    let expected = [
        ("E1", main, FEBRUARY),
        ("E1", other, april),
        ("E2", main, FEBRUARY),
        ("E3", main, FEBRUARY),
    ];
    assert_eq!(places(&rows), expected);

    // One row a page: the cursor tells the two rows of one person apart.
    let (mut cursor, mut seen) = (None, Vec::new());
    loop {
        let page = PageRequest::new(Some(1), cursor).unwrap();
        let (by, all) = (caller(&w.hr), InsuranceFilter::default());
        let found = insurance_people::list(&w.module, &by, &meta(), &all, &page)
            .await
            .unwrap();
        assert_eq!(found.total, 4);
        seen.extend(found.items);
        cursor = found.page.next_cursor().map(str::to_owned);
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(seen, rows);

    for (group, expected) in [(main, [0, 2, 3].as_slice()), (other, [1].as_slice())] {
        let viewer = viewer_of(&w, group).await;
        let found = ask(&w, &viewer, &InsuranceFilter::default()).await.unwrap();
        let of: Vec<_> = places(&rows)
            .into_iter()
            .enumerate()
            .filter(|(at, _)| expected.contains(at))
            .map(|(_, place)| place)
            .collect();
        assert_eq!(places(&found.items), of);
    }
    w.db.drop_database().await;
}

/// q1091-2: who is in no next run stands with the first month his new group still owes him, for who knows who moves; not for somebody
/// who sees only the runs of that group.
#[tokio::test]
async fn who_is_in_no_next_run_stands_with_the_first_month_owed() {
    let w = world().await;
    let (main, other) = (w.default_group().await, group(&w, "أ").await);
    place(&w, other, w.people[2], JANUARY).await;
    place(&w, other, w.people[1], FEBRUARY).await;
    // Here only between the two next months (q1091-5).
    let short = ("2027-02-10", Some("2027-02-20"));
    let gone = hire(&w, ("E4", "SAU"), short, Some((300_000, 0))).await;
    place(&w, other, gone, FEBRUARY).await;
    w.open(other, JANUARY).await;
    for month in [JANUARY, FEBRUARY, "2027-03"] {
        let run = w.open(main, month).await;
        locked(&w, run).await;
    }
    // The main group runs April next and paid him January; the other one runs January next and has him from February.
    let rows = everybody(&w).await;
    assert_eq!(
        places(&rows),
        [
            ("E1", main, "2027-04"),
            ("E2", other, FEBRUARY),
            ("E3", other, JANUARY),
            ("E4", other, FEBRUARY)
        ]
    );
    let viewer = viewer_of(&w, other).await;
    let found = ask(&w, &viewer, &InsuranceFilter::default()).await.unwrap();
    assert_eq!(places(&found.items), [("E3", other, JANUARY)]);
    w.db.drop_database().await;
}

/// q1091-3: a run that was sent or approved takes what its payslips say, whatever is recorded afterwards.
#[tokio::test]
async fn a_sent_run_takes_what_its_payslips_say() {
    let w = world().await;
    let run = w.open(w.default_group().await, JANUARY).await;
    w.calculate(run).await;
    let before = everybody(&w).await;
    assert!(before.iter().all(|row| !row.from_payslip));
    payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    let free = Facts {
        registered: Some(false),
        ..Facts::default()
    };
    record(&w, w.people[0], free).await;
    let sent = everybody(&w).await;
    let (old, new) = (row(&before, "E1"), row(&sent, "E1"));
    assert!(new.from_payslip && old.employee_share.is_some());
    assert_eq!((new.registered, new.gosi_rate_id), (Some(false), None));
    let figures = |row: &InsurancePerson| {
        (
            (row.regime, row.basis, row.reduction),
            (
                row.employee_rate_bp,
                row.employer_rate_bp,
                row.total_rate_bp,
            ),
            row.branches.clone(),
            (row.insurable_wage, row.employee_share, row.employer_share),
        )
    };
    assert_eq!(figures(new), figures(old));
    approve(&w, run).await;
    assert_eq!(everybody(&w).await, sent);
    w.db.drop_database().await;
}

async fn sealed(w: &World, keyring: &Keyring, person: Uuid, number: &str) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let field = FieldRef {
        table: "employees",
        column: "national_id_enc",
        row: person.as_bytes(),
    };
    let sealed = keyring
        .seal_field(&mut tx, field, number.as_bytes())
        .await
        .unwrap();
    sqlx::query("UPDATE employees SET national_id_enc = $2, national_id_bidx = $3 WHERE id = $1")
        .bind(person)
        .bind(sealed)
        .bind([person.as_bytes().as_slice(); 2].concat())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn events(w: &World, action: &str) -> Vec<serde_json::Value> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query_scalar(
        "SELECT after_data FROM audit_events WHERE tenant_id = $1 AND action = $2 ORDER BY occurred_at",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(action)
    .fetch_all(&mut *tx)
    .await
    .unwrap()
}

/// The company's payroll readers see everybody; a role in a group the people it pays, without identity numbers, and exports only when
/// the role does; an employee nothing; another company nobody.
#[tokio::test]
async fn who_reads_and_exports_the_list() {
    let mut w = world().await;
    let keyring = Arc::new(Keyring::new(Arc::new(LocalKek::for_tests(7))));
    w.module.keyring = Some(keyring.clone());
    sealed(&w, &keyring, w.people[0], "1000000001").await;
    sealed(&w, &keyring, w.people[1], "1000000002").await;
    let (main, other_group) = (w.default_group().await, group(&w, "أ").await);
    let place = PayGroupMemberInput {
        employee_id: w.people[1],
        from_month: "2027-04".into(),
        expected_pay_group_id: None,
    };
    payroll::pay_groups::place(&w.module, &caller(&w.hr), &meta(), other_group, &place)
        .await
        .unwrap();

    let born = Facts {
        born: Some("1980-05-01"),
        ..Facts::default()
    };
    record(&w, w.people[1], born).await;

    let rows = everybody(&w).await;
    assert_eq!(row(&rows, "E2").age, Some(46));
    let groups: Vec<Uuid> = rows.iter().map(|row| row.pay_group_id).collect();
    assert_eq!(groups, [main, other_group, main]);
    let numbers: Vec<Option<&str>> = rows.iter().map(|row| row.id_number.as_deref()).collect();
    assert!(numbers[0].unwrap().ends_with("0001") && numbers[1].unwrap().ends_with("0002"));
    assert!(
        numbers
            .iter()
            .flatten()
            .all(|number| !number.contains("100000"))
    );
    assert_eq!(numbers[2], None);
    let read = events(&w, "people.personal.list_view").await;
    assert_eq!(read.len(), 1, "one page, one event: {read:?}");

    let (viewer, admin) = (
        member(&w, DefaultRole::Employee).await,
        member(&w, DefaultRole::Employee).await,
    );
    let input = PayGroupManagersInput {
        managers: [
            (&viewer, GroupRole::RunViewer),
            (&admin, GroupRole::PayrollAdmin),
        ]
        .map(|(who, role)| PayGroupManagerInput {
            membership_id: who.membership_id,
            role,
        })
        .to_vec(),
        expected_version: 1,
    };
    set_managers(&w.module, &caller(&w.owner), &meta(), other_group, &input)
        .await
        .unwrap();
    let all = InsuranceFilter::default();
    for who in [&viewer, &admin] {
        let page = ask(&w, who, &all).await.unwrap();
        assert_eq!((codes(&page.items), page.total), (vec!["E2"], 1));
        assert_eq!((&page.items[0].id_number, page.items[0].age), (&None, None));
        // Nor does the search or a filter say that somebody else exists.
        let named = InsuranceFilter {
            q: Some("E1".into()),
            ..InsuranceFilter::default()
        };
        assert_eq!(ask(&w, who, &named).await.unwrap().total, 0);
    }
    assert_eq!(events(&w, "people.personal.list_view").await.len(), 1);

    let officer = member(&w, DefaultRole::HrOfficer).await;
    let nobody = member(&w, DefaultRole::Employee).await;
    let export = async |who: &Principal| {
        insurance_people::export_rows(&w.module, &caller(who), &meta(), &all).await
    };
    assert_eq!(ask(&w, &officer, &all).await.unwrap().total, 3);
    forbidden(export(&officer).await, "reads, but exports nothing");
    forbidden(ask(&w, &nobody, &all).await, "an employee");
    forbidden(export(&nobody).await, "an employee");
    assert_eq!(
        codes(&export(&w.hr).await.unwrap().rows),
        ["E1", "E2", "E3"]
    );
    assert_eq!(codes(&export(&admin).await.unwrap().rows), ["E2"]);

    // Another company: its owner sees none of these people, and the legal entity does not exist for him.
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    assert_eq!(ask(&w, &stranger, &all).await.unwrap().total, 0);
    assert!(export(&stranger).await.unwrap().rows.is_empty());
    let ours = InsuranceFilter {
        legal_entity_id: Some(w.entity),
        ..InsuranceFilter::default()
    };
    assert_eq!(
        ask(&w, &stranger, &ours).await.unwrap_err().code,
        ErrorCode::NotFound
    );

    let long = InsuranceFilter {
        q: Some("x".repeat(101)),
        ..InsuranceFilter::default()
    };
    refused(
        ask(&w, &w.hr, &long).await,
        ErrorCode::ValidationFailed,
        "q",
        "TOO_LONG",
    );
    w.db.drop_database().await;
}
