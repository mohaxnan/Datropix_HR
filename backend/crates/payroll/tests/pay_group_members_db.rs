//! T-0280 S1 against a real PostgreSQL: the people of a pay group and who can be chosen or added. The list names whom the
//! next run pays, says from when somebody can be moved as `place` answers it, and tells nobody more than his right.
//! Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod group_world;

use access::testing::{set_membership_status, tenant_with_roles};
use access::{DefaultRole, Principal};
use group_world::{
    REGISTRY, World, caller, forbidden, group, locked, member, meta, refused, world,
};
use kernel::{AppError, ErrorCode, PageRequest};
use payroll::group_rights::GroupRole;
use payroll::pay_group_members::{
    PayGroupMemberFilter, PayGroupNotMovable, PayGroupPeopleFilter, PayGroupPersonPage, list,
};
use payroll::pay_group_people::{
    PayGroupCandidatePage, PayGroupManagerInput, PayGroupManagersInput, candidates, set_managers,
};
use payroll::pay_groups::{MOVED_MEANWHILE, PayGroupMember, PayGroupMemberInput, place};
use payroll::run_people::RunPeopleText;
use uuid::Uuid;

fn all() -> PageRequest {
    PageRequest {
        limit: 50,
        cursor: None,
    }
}

async fn read(
    w: &World,
    who: &Principal,
    group: Uuid,
    filter: PayGroupMemberFilter,
) -> Result<PayGroupPersonPage, AppError> {
    list(&w.module, &caller(who), group, &filter, &all()).await
}

fn others() -> PayGroupMemberFilter {
    PayGroupMemberFilter {
        who: PayGroupPeopleFilter::Others,
        ..PayGroupMemberFilter::default()
    }
}

fn in_month(month: &str) -> PayGroupMemberFilter {
    PayGroupMemberFilter {
        month: Some(month.into()),
        ..PayGroupMemberFilter::default()
    }
}

fn codes(page: &PayGroupPersonPage) -> Vec<&str> {
    page.items
        .iter()
        .map(|person| person.employee.employee_code.as_str())
        .collect()
}

async fn move_to(
    w: &World,
    group: Uuid,
    employee: Uuid,
    from: &str,
    expected: Option<Uuid>,
) -> Result<PayGroupMember, AppError> {
    let input = PayGroupMemberInput {
        employee_id: employee,
        from_month: from.into(),
        expected_pay_group_id: expected,
    };
    place(&w.module, &caller(&w.hr), &meta(), group, &input).await
}

#[tokio::test]
async fn the_list_names_whom_the_next_run_pays() {
    let w = world().await;
    let (main, a) = (w.default_group().await, group(&w, "أ").await);
    // Nobody ran anything yet: this month, April 2027.
    let page = read(&w, &w.hr, main, in_month("2027-01")).await.unwrap();
    assert_eq!((codes(&page), page.total), (vec!["E1", "E2", "E3"], 3));
    assert_eq!(
        read(&w, &w.hr, main, PayGroupMemberFilter::default())
            .await
            .unwrap()
            .month,
        "2027-04"
    );
    move_to(&w, a, w.people[0], "2027-02", Some(main))
        .await
        .unwrap();

    // January still pays all three from the main group; the move shows as his next one.
    let january = read(&w, &w.hr, main, in_month("2027-01")).await.unwrap();
    assert_eq!(codes(&january), ["E1", "E2", "E3"]);
    let e1 = &january.items[0];
    let next = e1.next_move.as_ref().unwrap();
    assert_eq!(
        (next.pay_group_id, next.from_month.as_str()),
        (a, "2027-02")
    );
    assert_eq!((e1.pay_group_id, &e1.since_month), (main, &None));

    // The open run decides the month; once it is locked it is the month after.
    let run = w.open(main, "2027-01").await;
    let page = read(&w, &w.hr, main, PayGroupMemberFilter::default())
        .await
        .unwrap();
    assert_eq!((page.month.as_str(), page.total), ("2027-01", 3));
    locked(&w, run).await;
    let page = read(&w, &w.hr, main, PayGroupMemberFilter::default())
        .await
        .unwrap();
    assert_eq!(
        (page.month.as_str(), codes(&page)),
        ("2027-02", vec!["E2", "E3"])
    );
    let page = read(&w, &w.hr, a, in_month("2027-02")).await.unwrap();
    assert_eq!(codes(&page), ["E1"]);
    assert_eq!(page.items[0].since_month.as_deref(), Some("2027-02"));
    assert_eq!(page.items[0].org_unit_name_ar, None);

    // The same people as the run that is made then.
    let run = w.open(main, "2027-02").await;
    let run = w.calculate(run).await;
    assert_eq!(run.employee_count, 2);
    w.db.drop_database().await;
}

#[tokio::test]
async fn from_when_somebody_can_be_moved_is_what_placing_answers() {
    let w = world().await;
    let (main, a, b) = (
        w.default_group().await,
        group(&w, "أ").await,
        group(&w, "ب").await,
    );
    move_to(&w, a, w.people[0], "2027-01", None).await.unwrap();
    // January of the main group is open: from February on.
    w.open(main, "2027-01").await;
    let january = PayGroupMemberFilter {
        month: Some("2027-01".into()),
        ..others()
    };
    let page = read(&w, &w.hr, b, january.clone()).await.unwrap();
    let shown: Vec<_> = page
        .items
        .iter()
        .map(|p| {
            (
                p.employee.employee_code.as_str(),
                p.pay_group_id,
                p.movable_from.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            ("E1", a, Some("2027-01")),
            ("E2", main, Some("2027-02")),
            ("E3", main, Some("2027-02")),
        ]
    );
    refused(
        move_to(&w, b, w.people[1], "2027-01", None).await,
        ErrorCode::Conflict,
        "from_month",
        "MONTH_OPENED",
    );
    move_to(&w, b, w.people[1], "2027-02", Some(main))
        .await
        .unwrap();
    // A stored later move is not passed over.
    let page = read(&w, &w.hr, a, january).await.unwrap();
    assert_eq!(
        (codes(&page), page.items[0].movable_from.as_deref()),
        (vec!["E2", "E3"], None)
    );
    assert_eq!(
        page.items[0].not_movable,
        Some(PayGroupNotMovable::LaterMove)
    );
    assert_eq!(page.items[1].not_movable, None);
    // Nobody is placed in a group that is turned off.
    let off = group(&w, "ج").await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE payroll_pay_groups SET active = false WHERE id = $1")
        .bind(off)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let page = read(&w, &w.hr, off, others()).await.unwrap();
    assert_eq!(page.items.len(), 3);
    assert!(page.items.iter().all(|person| {
        person.movable_from.is_none() && person.not_movable == Some(PayGroupNotMovable::GroupOff)
    }));

    // Back to the main group: E1's group never ran, the main one has January.
    let page = read(&w, &w.hr, a, in_month("2027-01")).await.unwrap();
    assert_eq!(page.items[0].movable_from.as_deref(), Some("2027-02"));
    // The members of the main group have nowhere to go back to.
    let page = read(&w, &w.hr, main, in_month("2027-01")).await.unwrap();
    assert!(
        page.items
            .iter()
            .all(|person| person.movable_from.is_none() && person.not_movable.is_none())
    );

    // q976-1: somebody else moved him since the page was read.
    refused(
        move_to(&w, main, w.people[1], "2027-03", Some(main)).await,
        ErrorCode::Conflict,
        "expected_pay_group_id",
        MOVED_MEANWHILE,
    );
    assert_eq!(
        move_to(&w, main, w.people[1], "2027-03", Some(b))
            .await
            .unwrap()
            .previous_pay_group_id,
        b
    );
    w.db.drop_database().await;
}

/// q1048-1, q1048-2: who leaves, and when, is told to who may move people or read their files, not to a reader of one group.
#[tokio::test]
async fn who_leaves_is_told_only_to_who_may_know_it() {
    let w = world().await;
    let (main, a) = (w.default_group().await, group(&w, "أ").await);
    for person in &w.people[..2] {
        move_to(&w, a, *person, "2027-01", None).await.unwrap();
    }
    // January of both groups is open and E1 leaves in it: no month is left to move him in.
    w.open(a, "2027-01").await;
    w.open(main, "2027-01").await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET status = 'INACTIVE', end_date = '2027-01-20' WHERE id = $1")
        .bind(w.people[0])
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let shown =
        |page: &PayGroupPersonPage| -> Vec<(String, Option<String>, Option<PayGroupNotMovable>)> {
            page.items
                .iter()
                .map(|one| {
                    let code = one.employee.employee_code.clone();
                    (code, one.movable_from.clone(), one.not_movable)
                })
                .collect()
        };
    let leaves = Some(PayGroupNotMovable::LeavesBefore);
    let next = PayGroupMemberFilter::default;
    let page = read(&w, &w.hr, a, next()).await.unwrap();
    assert_eq!(page.month, "2027-01");
    assert_eq!(
        shown(&page),
        [
            ("E1".to_owned(), None, leaves),
            ("E2".to_owned(), Some("2027-02".to_owned()), None),
        ]
    );
    let page = read(&w, &w.hr, a, in_month("2027-02")).await.unwrap();
    assert_eq!(codes(&page), ["E2"]);

    let reader = member(&w, DefaultRole::Employee).await;
    let input = PayGroupManagersInput {
        managers: vec![PayGroupManagerInput {
            membership_id: reader.membership_id,
            role: GroupRole::PayrollAdmin,
        }],
        expected_version: 1,
    };
    set_managers(&w.module, &caller(&w.owner), &meta(), a, &input)
        .await
        .unwrap();
    for filter in [next(), in_month("2027-01")] {
        let page = read(&w, &reader, a, filter).await.unwrap();
        assert_eq!(
            shown(&page),
            [("E1".to_owned(), None, None), ("E2".to_owned(), None, None)]
        );
    }
    assert!(read(&w, &reader, a, in_month("2026-12")).await.is_ok());
    refused(
        read(&w, &reader, a, in_month("2027-02")).await,
        ErrorCode::ValidationFailed,
        "month",
        "OUT_OF_RANGE",
    );
    // q1048-3: nor does the number of people in the months of the landing page tell it.
    for (who, next, later) in [(&w.hr, Some(2), Some(1)), (&reader, Some(2), None)] {
        for (month, expected) in [("2027-01", next), ("2027-02", later)] {
            let months = payroll::month_overview::overview(&w.module, &caller(who), None, month)
                .await
                .unwrap();
            let row = months.items.iter().find(|one| one.pay_group_id == a);
            assert_eq!(row.unwrap().people_count, expected, "{month}");
        }
    }
    w.db.drop_database().await;
}

#[tokio::test]
async fn search_and_pages() {
    let w = world().await;
    let main = w.default_group().await;
    let me = caller(&w.hr);
    let filter = PayGroupMemberFilter {
        q: Some("e2".into()),
        ..in_month("2027-01")
    };
    let page = read(&w, &w.hr, main, filter).await.unwrap();
    assert_eq!((codes(&page), page.total), (vec!["E2"], 1));
    let two = |cursor| PageRequest { limit: 2, cursor };
    let filter = in_month("2027-01");
    let first = list(&w.module, &me, main, &filter, &two(None))
        .await
        .unwrap();
    assert_eq!((codes(&first), first.total), (vec!["E1", "E2"], 3));
    let cursor = first.page.next_cursor().map(str::to_owned);
    let rest = list(&w.module, &me, main, &filter, &two(cursor))
        .await
        .unwrap();
    assert_eq!((codes(&rest), rest.page.has_more()), (vec!["E3"], false));
    let bad = read(&w, &w.hr, main, in_month("2027-13")).await;
    refused(bad, ErrorCode::ValidationFailed, "month", "INVALID_FORMAT");
    w.db.drop_database().await;
}

async fn choose(
    w: &World,
    who: &Principal,
    group: Uuid,
    q: Option<&str>,
) -> Result<PayGroupCandidatePage, AppError> {
    candidates(&w.module, &caller(who), group, q, &all()).await
}

#[tokio::test]
async fn who_can_be_chosen_is_everybody_with_access_and_only_by_name() {
    let w = world().await;
    let a = group(&w, "أ").await;
    let (linked, left) = (
        member(&w, DefaultRole::Employee).await,
        member(&w, DefaultRole::Employee).await,
    );
    w.link(w.people[1], &linked).await;
    set_membership_status(w.db.app_user(), &left, "suspended").await;
    let page = choose(&w, &w.hr, a, None).await.unwrap();
    // The one with a number first, the others after him; who left is not here.
    let first = &page.items[0];
    assert_eq!(first.membership_id, linked.membership_id);
    assert_eq!(first.employee.as_ref().unwrap().employee_code, "E2");
    assert_eq!(page.items.len(), 3);
    assert!(
        page.items
            .iter()
            .all(|one| one.active && one.membership_id != left.membership_id)
    );
    let page = choose(&w, &w.hr, a, Some("E2")).await.unwrap();
    assert_eq!(page.items.len(), 1);

    // Not for who may change neither card, also not for a manager of the group.
    let officer = member(&w, DefaultRole::HrOfficer).await;
    forbidden(choose(&w, &officer, a, None).await, "officer");
    let input = PayGroupManagersInput {
        managers: vec![PayGroupManagerInput {
            membership_id: linked.membership_id,
            role: GroupRole::PayrollAdmin,
        }],
        expected_version: 1,
    };
    set_managers(&w.module, &caller(&w.owner), &meta(), a, &input)
        .await
        .unwrap();
    forbidden(choose(&w, &linked, a, None).await, "manager");
    // He reads the people of his group and of no other, and not who else is in the company.
    read(&w, &linked, a, PayGroupMemberFilter::default())
        .await
        .unwrap();
    forbidden(read(&w, &linked, a, others()).await, "others");
    let main = w.default_group().await;
    forbidden(
        read(&w, &linked, main, PayGroupMemberFilter::default()).await,
        "another group",
    );

    // Another company finds nothing.
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger = access::testing::member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::Owner,
    )
    .await;
    let answer = read(&w, &stranger, a, PayGroupMemberFilter::default()).await;
    assert_eq!(answer.unwrap_err().code, ErrorCode::NotFound);
    assert_eq!(
        choose(&w, &stranger, a, None).await.unwrap_err().code,
        ErrorCode::NotFound
    );
    w.db.drop_database().await;
}

/// T-0280 S6: the filters, over every page and in the count, for the members and for the others.
#[tokio::test]
async fn the_list_is_filtered_by_what_the_record_says() {
    let w = world().await;
    let (main, a) = (w.default_group().await, group(&w, "أ").await);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let mut made = Vec::new();
    for insert in [
        "INSERT INTO org_units (tenant_id, name_ar, name_en) VALUES ($1, 'قسم', 'Synthetic Unit') RETURNING id",
        "INSERT INTO work_locations (tenant_id, name_ar, name_en) VALUES ($1, 'موقع', 'Synthetic Site') RETURNING id",
        "INSERT INTO business_units (tenant_id, name_ar, name_en) VALUES ($1, 'وحدة', 'Synthetic Business') RETURNING id",
    ] {
        let id: Uuid = sqlx::query_scalar(insert)
            .bind(w.tenant.tenant_id.as_uuid())
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        made.push(id);
    }
    let (unit, site, business) = (made[0], made[1], made[2]);
    for (sql, person, id) in [
        (
            "UPDATE employees SET org_unit_id = $2 WHERE id = $1",
            0,
            unit,
        ),
        (
            "UPDATE employees SET work_location_id = $2 WHERE id = $1",
            1,
            site,
        ),
        (
            "UPDATE employees SET nationality = 'EGY', org_unit_id = $2 WHERE id = $1",
            2,
            unit,
        ),
        (
            "UPDATE employees SET business_unit_id = $2 WHERE id = $1",
            1,
            business,
        ),
    ] {
        sqlx::query(sql)
            .bind(w.people[person])
            .bind(id)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    for sql in [
        "UPDATE employees SET salary_destination = 'CASH', gosi_registered_basic = 700000, gosi_registered_housing = 0, \
         gosi_registered_wage = 700000, gosi_registered_wage_on = '2026-01-01' WHERE id = $1",
        "UPDATE contracts SET employment_kind = 'PART_TIME', contract_type = 'FIXED', end_date = '2027-12-31' WHERE employee_id = $1",
    ] {
        sqlx::query(sql)
            .bind(w.people[1])
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();

    let only = |set: fn(&mut RunPeopleText, String), value: String| {
        let mut people = RunPeopleText::default();
        set(&mut people, value);
        PayGroupMemberFilter {
            people,
            ..in_month("2027-01")
        }
    };
    let by_unit = |value: String| only(|people, v| people.department_id = Some(v), value);
    let by_site = |value: String| only(|people, v| people.location_id = Some(v), value);
    let by_nation = |value: &str| only(|people, v| people.nationality = Some(v), value.into());
    let by_pay = |value: &str| only(|people, v| people.payment = Some(v), value.into());
    let by_kind = |value: &str| only(|people, v| people.employment_kind = Some(v), value.into());
    let by_business = |value: String| only(|people, v| people.business_unit_id = Some(v), value);
    let by_insurance = |value: &str| only(|people, v| people.insurance = Some(v), value.into());
    let both = PayGroupMemberFilter {
        q: Some("e1".into()),
        ..by_unit(unit.to_string())
    };
    for (filter, expected) in [
        (by_unit(unit.to_string()), vec!["E1", "E3"]),
        (by_unit("NONE".into()), vec!["E2"]),
        (by_unit(format!("{unit},NONE")), vec!["E1", "E2", "E3"]),
        (by_site(site.to_string()), vec!["E2"]),
        (by_nation("SAU"), vec!["E1", "E2"]),
        (by_nation("NON_SAUDI"), vec!["E3"]),
        (by_pay("CASH"), vec!["E2"]),
        (by_pay("NO_BANK_ACCOUNT"), vec!["E1", "E3"]),
        (by_kind("PART_TIME"), vec!["E2"]),
        (by_business(business.to_string()), vec!["E2"]),
        (by_business("NONE".into()), vec!["E1", "E3"]),
        (by_insurance("REGISTERED"), vec!["E2"]),
        (by_insurance("NOT_REGISTERED"), vec!["E1", "E3"]),
        (
            by_insurance("REGISTERED,NOT_REGISTERED"),
            vec!["E1", "E2", "E3"],
        ),
        (both, vec!["E1"]),
    ] {
        let page = read(&w, &w.hr, main, filter.clone()).await.unwrap();
        assert_eq!(codes(&page), expected, "{filter:?}");
        assert_eq!(page.total, expected.len() as i64, "{filter:?}");
    }
    // Page by page.
    let filter = by_unit(unit.to_string());
    let me = caller(&w.hr);
    let one = |cursor| PageRequest { limit: 1, cursor };
    let first = list(&w.module, &me, main, &filter, &one(None))
        .await
        .unwrap();
    assert_eq!((codes(&first), first.total), (vec!["E1"], 2));
    let cursor = first.page.next_cursor().map(str::to_owned);
    let rest = list(&w.module, &me, main, &filter, &one(cursor))
        .await
        .unwrap();
    assert_eq!((codes(&rest), rest.page.has_more()), (vec!["E3"], false));
    // Who can be added to another group.
    let add = PayGroupMemberFilter {
        who: PayGroupPeopleFilter::Others,
        ..by_nation("EGY")
    };
    assert_eq!(codes(&read(&w, &w.hr, a, add).await.unwrap()), ["E3"]);

    for (filter, field) in [
        (by_unit("nonsense".into()), "org_unit_id"),
        (by_unit(site.to_string()), "org_unit_id"),
        (by_site(unit.to_string()), "work_location_id"),
        (by_nation("egy"), "nationality"),
        (by_pay("CHEQUE"), "payment_method"),
        (by_kind("TEAM"), "employment_type"),
        (by_business(unit.to_string()), "business_unit_id"),
        (by_insurance("YES"), "insurance"),
    ] {
        let answer = read(&w, &w.hr, main, filter).await;
        refused(answer, ErrorCode::ValidationFailed, field, "INVALID_VALUE");
    }
    w.db.drop_database().await;
}

/// The picker of a group by the group that pays somebody in that month, and what the page shows before the group is made (SG-1, SG-2, SG-6).
#[tokio::test]
async fn who_can_be_added_is_filtered_by_his_present_group() {
    let w = world().await;
    let list_of = async || {
        payroll::pay_groups::list(&w.module, &caller(&w.hr), None)
            .await
            .unwrap()
    };
    let before = list_of().await;
    assert_eq!(before.currency, "SAR");
    let (main, a, b) = (
        w.default_group().await,
        group(&w, "أ").await,
        group(&w, "ب").await,
    );
    // The month that was named is the one the new group shows.
    let mine = read(&w, &w.hr, a, PayGroupMemberFilter::default())
        .await
        .unwrap();
    assert_eq!(mine.month, before.new_group_month);

    move_to(&w, a, w.people[0], "2027-01", None).await.unwrap();
    move_to(&w, a, w.people[1], "2027-02", None).await.unwrap();
    let from = |groups: String, month: &str| PayGroupMemberFilter {
        from_groups: Some(groups),
        month: Some(month.into()),
        ..others()
    };
    for (groups, month, expected) in [
        (a.to_string(), "2027-01", vec!["E1"]),
        (a.to_string(), "2027-02", vec!["E1", "E2"]),
        (main.to_string(), "2027-02", vec!["E3"]),
        (format!("{main},{a}"), "2027-02", vec!["E1", "E2", "E3"]),
        (b.to_string(), "2027-02", vec![]),
    ] {
        let page = read(&w, &w.hr, b, from(groups.clone(), month))
            .await
            .unwrap();
        assert_eq!(codes(&page), expected, "{groups} {month}");
        assert_eq!(page.total, expected.len() as i64);
    }
    for (groups, code) in [
        ("nonsense".to_owned(), "INVALID_VALUE"),
        (w.entity.to_string(), "INVALID_VALUE"),
        (vec![a.to_string(); 101].join(","), "TOO_MANY"),
    ] {
        let answer = read(&w, &w.hr, b, from(groups, "2027-02")).await;
        refused(
            answer,
            ErrorCode::ValidationFailed,
            "from_pay_group_id",
            code,
        );
    }
    w.db.drop_database().await;
}
