//! The business trip policies (T-0283, migration 0136): cities, a policy with its destinations and employees, one policy per
//! employee, who can be chosen, two people at once, rights, audit, tenant isolation and what the database refuses. Synthetic
//! data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod group_world;

use access::{Caller, DefaultRole};
use group_world::{World, caller, forbidden, member, meta, refused, world};
use kernel::{AppError, ErrorCode, Money, PageRequest};
use payroll::trip_policies::{
    self, TripCandidateFilter, TripCandidateOptions, TripCandidatePage, TripCity, TripCityInput,
    TripDestinationInput, TripPolicy, TripPolicyInput, TripPolicySummary, TripPolicyUpdate,
    TripStayBasis,
};
use uuid::Uuid;

fn place(city: Uuid, travel_days: i32, [stay, transport, food]: [i64; 3]) -> TripDestinationInput {
    TripDestinationInput {
        city_id: city,
        travel_days,
        accommodation: Money::from_halalas(stay),
        transport: Money::from_halalas(transport),
        food: Money::from_halalas(food),
    }
}

fn policy(name: &str, destinations: &[TripDestinationInput], people: &[Uuid]) -> TripPolicyInput {
    TripPolicyInput {
        name: name.into(),
        stay_basis: TripStayBasis::PerDay,
        destinations: destinations.to_vec(),
        employee_ids: people.to_vec(),
    }
}

fn update(input: TripPolicyInput, expected_version: i32) -> TripPolicyUpdate {
    TripPolicyUpdate {
        name: input.name,
        stay_basis: input.stay_basis,
        destinations: input.destinations,
        employee_ids: input.employee_ids,
        expected_version,
    }
}

async fn add_city(w: &World, name: &str) -> Result<TripCity, AppError> {
    let input = TripCityInput { name: name.into() };
    trip_policies::add_city(&w.module, &caller(&w.hr), &meta(), &input).await
}

async fn create(w: &World, input: &TripPolicyInput) -> Result<TripPolicy, AppError> {
    trip_policies::create(&w.module, &caller(&w.hr), &meta(), input).await
}

async fn replace(w: &World, id: Uuid, input: &TripPolicyUpdate) -> Result<TripPolicy, AppError> {
    trip_policies::replace(&w.module, &caller(&w.hr), &meta(), id, input).await
}

async fn delete(w: &World, id: Uuid, version: i32) -> Result<(), AppError> {
    trip_policies::delete(&w.module, &caller(&w.hr), &meta(), id, version).await
}

/// Each policy of the list as it is when it is opened; the list has the same, with a count for the names.
async fn all(w: &World) -> Vec<TripPolicy> {
    let hr = caller(&w.hr);
    let mut policies = Vec::new();
    for one in trip_policies::list(&w.module, &hr).await.unwrap().items {
        let policy = trip_policies::get(&w.module, &hr, one.id).await.unwrap();
        let summary = TripPolicySummary {
            id: policy.id,
            name: policy.name.clone(),
            stay_basis: policy.stay_basis,
            version: policy.version,
            destinations: policy.destinations.clone(),
            employee_count: i64::try_from(policy.employees.len()).unwrap(),
        };
        assert_eq!(one, summary);
        policies.push(policy);
    }
    policies
}

async fn candidates(
    w: &World,
    filter: TripCandidateFilter,
    page: (u32, Option<&str>),
) -> Result<TripCandidatePage, AppError> {
    let page = PageRequest::new(Some(page.0), page.1.map(str::to_owned)).unwrap();
    trip_policies::candidates(&w.module, &caller(&w.hr), &filter, &page).await
}

fn codes(policy: &TripPolicy) -> Vec<(&str, bool)> {
    let people = policy.employees.iter();
    people
        .map(|one| (one.employee.employee_code.as_str(), one.active))
        .collect()
}

#[track_caller]
fn stale<T: std::fmt::Debug>(answer: Result<T, AppError>) {
    refused(
        answer,
        ErrorCode::Conflict,
        "expected_version",
        "STALE_VERSION",
    );
}

async fn leaves(w: &World, employee: Uuid) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE employees SET status = 'INACTIVE', end_date = DATE '2027-01-31' WHERE tenant_id = $1 AND id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn a_policy_is_saved_read_changed_and_deleted() {
    let w = world().await;
    assert!(all(&w).await.is_empty());
    let north = add_city(&w, " North   City ").await.unwrap();
    assert_eq!(north.name, "North City");
    let coast = add_city(&w, "مدينة الساحل").await.unwrap();

    // The worked example: 3 days of travel, 500 + 200 + 150 = 850 SAR, by day and by night.
    let example = [
        place(north.id, 3, [50_000, 20_000, 15_000]),
        place(coast.id, 0, [0, 0, 0]),
    ];
    let people = [w.people[1], w.people[0]];
    let by_day = create(&w, &policy("Managers", &example, &people))
        .await
        .unwrap();
    assert_eq!(
        (by_day.version, by_day.stay_basis),
        (1, TripStayBasis::PerDay)
    );
    assert_eq!(codes(&by_day), [("E1", true), ("E2", true)]);
    let shown: Vec<_> = by_day
        .destinations
        .iter()
        .map(|one| (one.city_name.as_str(), one.travel_days, one.total.halalas()))
        .collect();
    assert_eq!(shown, [("North City", 3, 85_000), ("مدينة الساحل", 0, 0)]);

    let by_night = TripPolicyInput {
        stay_basis: TripStayBasis::PerNight,
        ..policy("Managers", &example, &people)
    };
    let by_night = replace(&w, by_day.id, &update(by_night, 1)).await.unwrap();
    assert_eq!(
        (by_night.version, by_night.stay_basis),
        (2, TripStayBasis::PerNight)
    );
    assert_eq!(by_night.destinations, by_day.destinations);

    // The same again changes nothing, in whatever order the employees are sent.
    let same = TripPolicyInput {
        stay_basis: TripStayBasis::PerNight,
        ..policy("Managers", &example, &[w.people[0], w.people[1]])
    };
    assert_eq!(
        replace(&w, by_day.id, &update(same, 2)).await.unwrap(),
        by_night
    );

    // Whatever is not in the new one is gone; a policy may be empty.
    let moved = policy(
        "Managers 2",
        &[place(coast.id, 2, [1, 2, 3])],
        &[w.people[2]],
    );
    let moved = replace(&w, by_day.id, &update(moved, 2)).await.unwrap();
    assert_eq!(codes(&moved), [("E3", true)]);
    assert_eq!(moved.destinations.len(), 1);
    assert_eq!(moved.destinations[0].total, Money::from_halalas(6));
    let empty = create(&w, &policy("Nobody", &[], &[])).await.unwrap();
    assert_eq!(all(&w).await, [moved.clone(), empty.clone()]);
    let read = trip_policies::get(&w.module, &caller(&w.hr), moved.id).await;
    assert_eq!(read.unwrap(), moved);

    delete(&w, moved.id, moved.version).await.unwrap();
    assert_eq!(all(&w).await, [empty]);
    let gone = delete(&w, moved.id, moved.version).await;
    assert_eq!(gone.unwrap_err().code, ErrorCode::NotFound);
    // Its employee is free again.
    create(&w, &policy("Managers 2", &[], &[w.people[2]]))
        .await
        .unwrap();
    w.db.drop_database().await;
}

#[tokio::test]
async fn names_exist_once_in_any_spelling() {
    let w = world().await;
    let city = add_city(&w, "أبها").await.unwrap();
    for name in ["ابها", " أبها "] {
        refused(
            add_city(&w, name).await,
            ErrorCode::Conflict,
            "name",
            "NAME_TAKEN",
        );
    }
    for (name, code) in [
        ("  ", "REQUIRED"),
        ("...", "INVALID_VALUE"),
        (&"x".repeat(101), "TOO_LONG"),
    ] {
        refused(
            add_city(&w, name).await,
            ErrorCode::ValidationFailed,
            "name",
            code,
        );
        let answer = create(&w, &policy(name, &[], &[])).await;
        refused(answer, ErrorCode::ValidationFailed, "name", code);
    }
    let list = trip_policies::cities(&w.module, &caller(&w.hr))
        .await
        .unwrap();
    assert_eq!(list.items, [city]);

    let one = create(&w, &policy("Gulf trips", &[], &[])).await.unwrap();
    let two = create(&w, &policy("Other", &[], &[])).await.unwrap();
    let taken = create(&w, &policy("GULF  trips", &[], &[])).await;
    refused(taken, ErrorCode::Conflict, "name", "NAME_TAKEN");
    let taken = replace(&w, two.id, &update(policy("gulf trips", &[], &[]), 1)).await;
    refused(taken, ErrorCode::Conflict, "name", "NAME_TAKEN");
    // Its own name in another spelling is no other policy.
    let own = replace(&w, one.id, &update(policy("GULF trips", &[], &[]), 1)).await;
    assert_eq!(own.unwrap().name, "GULF trips");
    w.db.drop_database().await;
}

#[tokio::test]
async fn nobody_has_two_policies_and_the_list_says_who_has_which() {
    let w = world().await;
    let [e1, e2, e3] = w.people[..] else { panic!() };
    let first = create(&w, &policy("First", &[], &[e1])).await.unwrap();
    let second = create(&w, &policy("Second", &[], &[e2])).await.unwrap();
    let taken = create(&w, &policy("Third", &[], &[e3, e1])).await;
    refused(
        taken,
        ErrorCode::Conflict,
        "employee_ids[1]",
        "IN_OTHER_POLICY",
    );
    let taken = replace(&w, second.id, &update(policy("Second", &[], &[e2, e1]), 1)).await;
    refused(
        taken,
        ErrorCode::Conflict,
        "employee_ids[1]",
        "IN_OTHER_POLICY",
    );
    // Nothing of a refused change is left.
    assert_eq!(all(&w).await, [first.clone(), second.clone()]);

    let list = |page: TripCandidatePage| -> Vec<(String, Option<String>)> {
        let items = page.items.into_iter();
        items
            .map(|one| (one.employee.employee_code, one.other_policy.map(|p| p.name)))
            .collect()
    };
    let named = |code: &str, policy: Option<&str>| (code.to_owned(), policy.map(str::to_owned));
    let everybody = candidates(&w, TripCandidateFilter::default(), (50, None))
        .await
        .unwrap();
    assert_eq!(everybody.total, 3);
    assert_eq!(everybody.options.legal_entities.len(), 1);
    assert!(everybody.options.grades.as_ref().unwrap().is_empty());
    assert_eq!(
        list(everybody),
        [
            named("E1", Some("First")),
            named("E2", Some("Second")),
            named("E3", None)
        ]
    );
    let of_first = TripCandidateFilter {
        policy_id: Some(first.id),
        ..Default::default()
    };
    let page = candidates(&w, of_first.clone(), (1, None)).await.unwrap();
    let next = page.page.next_cursor().unwrap().to_owned();
    assert_eq!(list(page), [named("E1", None)]);
    let page = candidates(&w, of_first.clone(), (1, Some(&next)))
        .await
        .unwrap();
    assert_eq!(list(page), [named("E2", Some("Second"))]);

    // Somebody who left stays where he is, and is offered to nobody else.
    leaves(&w, e1).await;
    assert_eq!(codes(&all(&w).await[0]), [("E1", false)]);
    let page = candidates(&w, of_first, (50, None)).await.unwrap();
    assert!(!page.items[0].active);
    let others = candidates(&w, TripCandidateFilter::default(), (50, None)).await;
    assert_eq!(others.unwrap().total, 2);
    let kept = replace(&w, first.id, &update(policy("First", &[], &[e1, e3]), 1)).await;
    assert_eq!(codes(&kept.unwrap()), [("E1", false), ("E3", true)]);
    let out = replace(&w, first.id, &update(policy("First", &[], &[]), 2)).await;
    assert!(out.unwrap().employees.is_empty());
    let back = replace(&w, first.id, &update(policy("First", &[], &[e1]), 3)).await;
    refused(
        back,
        ErrorCode::ValidationFailed,
        "employee_ids[0]",
        "NOT_FOUND",
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_list_of_employees_can_be_searched_and_filtered() {
    let w = world().await;
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let unit: Uuid = sqlx::query_scalar(
        "INSERT INTO org_units (tenant_id, name_ar, name_en) VALUES ($1, 'المبيعات', 'Sales') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let job: Uuid = sqlx::query_scalar(
        "INSERT INTO positions (tenant_id, title_ar, title_en) VALUES ($1, 'مندوب', 'Agent') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE employees SET org_unit_id = $2, position_id = $3 WHERE tenant_id = $1 AND id = $4",
    )
    .bind(t)
    .bind(unit)
    .bind(job)
    .bind(w.people[1])
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let found = async |filter: TripCandidateFilter| {
        let page = candidates(&w, filter, (50, None)).await.unwrap();
        // The choices are those of everybody, whatever is filtered.
        assert_eq!(page.options.org_units.len(), 1);
        assert_eq!(page.options.positions[0].name_en, "Agent");
        let items = page.items.into_iter();
        items
            .map(|one| (one.employee.employee_code, one.job_title_en))
            .collect::<Vec<_>>()
    };
    let agent = [("E2".to_owned(), Some("Agent".to_owned()))];
    let of = |change: fn(&mut TripCandidateFilter, Uuid), id| {
        let mut filter = TripCandidateFilter::default();
        change(&mut filter, id);
        filter
    };
    assert_eq!(
        found(of(|f, id| f.org_unit_id = Some(id), unit)).await,
        agent
    );
    assert_eq!(
        found(of(|f, id| f.position_id = Some(id), job)).await,
        agent
    );
    assert_eq!(
        found(of(|f, id| f.legal_entity_id = Some(id), w.entity))
            .await
            .len(),
        3
    );
    assert!(
        found(of(|f, id| f.grade_id = Some(id), job))
            .await
            .is_empty()
    );
    assert!(
        found(of(|f, id| f.work_location_id = Some(id), job))
            .await
            .is_empty()
    );
    let search = |q: &str| TripCandidateFilter {
        q: Some(q.into()),
        ..Default::default()
    };
    assert_eq!(found(search("e2")).await, agent);
    assert_eq!(found(search("synthetic")).await.len(), 3);
    let long = candidates(&w, search(&"x".repeat(101)), (50, None)).await;
    refused(long, ErrorCode::ValidationFailed, "q", "TOO_LONG");
    let unknown = candidates(&w, of(|f, id| f.policy_id = Some(id), unit), (50, None)).await;
    assert_eq!(unknown.unwrap_err().code, ErrorCode::NotFound);

    // Who may not read the employee file is not told where somebody works or his grade, and cannot find it out with a filter.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let taken = sqlx::query(
        "DELETE FROM role_permissions WHERE tenant_id = $1 AND permission_code = 'people.employee.read'",
    )
    .bind(t)
    .execute(&mut *tx)
    .await
    .unwrap();
    assert!(taken.rows_affected() > 0);
    tx.commit().await.unwrap();
    let page = candidates(&w, TripCandidateFilter::default(), (50, None))
        .await
        .unwrap();
    assert_eq!(page.total, 3);
    assert_eq!(
        (page.options.work_locations, page.options.grades),
        (None, None)
    );
    assert_eq!(page.options.org_units.len(), 1);
    for filter in [
        of(|f, id| f.grade_id = Some(id), job),
        of(|f, id| f.work_location_id = Some(id), job),
    ] {
        forbidden(
            candidates(&w, filter, (50, None)).await,
            "a filter of the file",
        );
    }
    w.db.drop_database().await;
}

/// The contract allows 10,000 employees and an audit value takes 65,536 bytes: 2,000 are named over several audit rows.
#[tokio::test]
async fn two_thousand_employees_are_added_and_deleted_and_audited_to_the_last() {
    let w = world().await;
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let many: Vec<Uuid> = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         SELECT $1, 'M' || n, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', '2020-01-01', $2 \
         FROM generate_series(1, 2000) n RETURNING id",
    )
    .bind(t)
    .bind(w.entity)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let mut places = Vec::new();
    for n in 0..200 {
        let city = add_city(&w, &format!("City {n}")).await.unwrap();
        places.push(place(city.id, 365, [1_000_000_000; 3]));
    }
    let saved = create(&w, &policy("All", &places, &many)).await.unwrap();
    assert_eq!(saved.employees.len(), 2_000);
    let none = replace(&w, saved.id, &update(policy("All", &places, &[]), 1)).await;
    assert!(none.unwrap().employees.is_empty());
    let back = replace(&w, saved.id, &update(policy("All", &places, &many), 2)).await;
    assert_eq!(back.unwrap().employees.len(), 2_000);
    delete(&w, saved.id, 3).await.unwrap();
    assert!(all(&w).await.is_empty());

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows: Vec<(String, Option<serde_json::Value>, Option<serde_json::Value>)> = sqlx::query_as(
        "SELECT action, before_data, after_data FROM audit_events WHERE entity_id = $1 ORDER BY occurred_at",
    )
    .bind(saved.id)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    drop(tx);
    let named = |action: &str, list: &str| {
        let mut ids: Vec<Uuid> = rows
            .iter()
            .filter(|(of, _, _)| of == action)
            .flat_map(|(_, before, after)| [before, after])
            .flatten()
            .filter_map(|value| value.get(list))
            .flat_map(|ids| serde_json::from_value::<Vec<Uuid>>(ids.clone()).unwrap())
            .collect();
        ids.sort_unstable();
        ids
    };
    let mut everybody = many.clone();
    everybody.sort_unstable();
    for (action, list) in [
        ("payroll.trip_policy.create", "employee_ids"),
        ("payroll.trip_policy.update", "employees_removed"),
        ("payroll.trip_policy.update", "employees_added"),
        ("payroll.trip_policy.delete", "employee_ids"),
    ] {
        assert_eq!(named(action, list), everybody, "{action} {list}");
    }
    let counts: Vec<_> = rows
        .iter()
        .filter(|(action, _, _)| action == "payroll.trip_policy.delete")
        .filter_map(|(_, before, _)| before.as_ref()?.get("employee_count"))
        .collect();
    assert_eq!(counts, [&serde_json::json!(2_000)]);
    w.db.drop_database().await;
}

#[tokio::test]
async fn two_people_who_save_follow_each_other() {
    let w = world().await;
    let [e1, e2, _] = w.people[..] else { panic!() };
    let one = create(&w, &policy("One", &[], &[])).await.unwrap();
    let two = create(&w, &policy("Two", &[], &[])).await.unwrap();

    // The same version twice at the same moment: one of them wins.
    let (a, b) = (
        update(policy("One", &[], &[e1]), 1),
        update(policy("One", &[], &[e2]), 1),
    );
    let (a, b) = tokio::join!(replace(&w, one.id, &a), replace(&w, one.id, &b));
    let (won, lost) = if a.is_ok() { (a, b) } else { (b, a) };
    let won = won.unwrap();
    assert_eq!((won.version, won.employees.len()), (2, 1));
    stale(lost);
    stale(delete(&w, one.id, 1).await);

    // The same employee into two policies at the same moment: he gets one.
    let free = if won.employees[0].employee.id == e1 {
        e2
    } else {
        e1
    };
    let (a, b) = (
        update(policy("One", &[], &[free]), 2),
        update(policy("Two", &[], &[free]), 1),
    );
    let (a, b) = tokio::join!(replace(&w, one.id, &a), replace(&w, two.id, &b));
    assert!(a.is_ok() != b.is_ok());
    let lost = if a.is_ok() { b } else { a };
    refused(
        lost,
        ErrorCode::Conflict,
        "employee_ids[0]",
        "IN_OTHER_POLICY",
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn rights_audit_and_another_company() {
    let w = world().await;
    let city = add_city(&w, "North").await.unwrap();
    let example = [place(city.id, 1, [100, 200, 300])];
    let saved = create(&w, &policy("A", &example, &w.people[..2]))
        .await
        .unwrap();
    let input = policy("A", &[place(city.id, 1, [100, 200, 400])], &w.people[1..]);
    let now = replace(&w, saved.id, &update(input.clone(), 1))
        .await
        .unwrap();

    // (role, reads, changes)
    for (role, reads, changes) in [
        (DefaultRole::Owner, true, true),
        (DefaultRole::HrAdmin, true, true),
        (DefaultRole::HrOfficer, true, false),
        (DefaultRole::Manager, false, false),
        (DefaultRole::Employee, false, false),
    ] {
        let who = member(&w, role).await;
        let who = caller(&who);
        let what = format!("{role:?}");
        let list = trip_policies::list(&w.module, &who).await;
        let one = trip_policies::get(&w.module, &who, now.id).await;
        let cities = trip_policies::cities(&w.module, &who).await;
        if reads {
            assert_eq!(list.unwrap().may_change, changes, "{what}");
            assert_eq!(one.unwrap(), now, "{what}");
            assert_eq!(cities.unwrap().items, std::slice::from_ref(&city), "{what}");
        } else {
            forbidden(list, &what);
            forbidden(one, &what);
            forbidden(cities, &what);
        }
        let page = PageRequest::new(None, None).unwrap();
        let filter = TripCandidateFilter::default();
        let people = trip_policies::candidates(&w.module, &who, &filter, &page).await;
        let new = TripCityInput { name: what.clone() };
        let new = trip_policies::add_city(&w.module, &who, &meta(), &new).await;
        // The same values again: nothing differs, so the version stays for the next role.
        let same = update(input.clone(), now.version);
        let same = trip_policies::replace(&w.module, &who, &meta(), now.id, &same).await;
        let more = policy(&what, &[], &[]);
        let more = trip_policies::create(&w.module, &who, &meta(), &more).await;
        let id = more.as_ref().map_or(now.id, |policy| policy.id);
        let gone = trip_policies::delete(&w.module, &who, &meta(), id, 1).await;
        if changes {
            assert_eq!(people.unwrap().total, 3, "{what}");
            assert!(new.is_ok() && more.is_ok() && gone.is_ok(), "{what}");
            assert_eq!(same.unwrap(), now, "{what}");
            // For the next role the list of cities is that of before.
            let mut tx = w.db.migrator().begin().await.unwrap();
            sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
                .bind(w.tenant.tenant_id.as_uuid().to_string())
                .execute(&mut *tx)
                .await
                .unwrap();
            sqlx::query("DELETE FROM payroll_trip_cities WHERE name = $1")
                .bind(&what)
                .execute(&mut *tx)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        } else {
            forbidden(people, &what);
            forbidden(new, &what);
            forbidden(same, &what);
            forbidden(more, &what);
            forbidden(gone, &what);
        }
    }

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows: Vec<(String, Option<serde_json::Value>, Option<serde_json::Value>)> = sqlx::query_as(
        "SELECT action, before_data, after_data FROM audit_events \
         WHERE action LIKE 'payroll.trip_%' ORDER BY occurred_at LIMIT 3",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    drop(tx);
    let (ids, text) = (&w.people, |id: Uuid| serde_json::json!([id]));
    assert_eq!(rows[0].0, "payroll.trip_city.create");
    assert_eq!(rows[1].0, "payroll.trip_policy.create");
    assert_eq!(
        rows[1].2.as_ref().unwrap()["employee_ids"],
        serde_json::json!(ids[..2])
    );
    assert_eq!(rows[2].0, "payroll.trip_policy.update");
    let (before, after) = (rows[2].1.as_ref().unwrap(), rows[2].2.as_ref().unwrap());
    assert_eq!(before["employees_removed"], text(ids[0]));
    assert_eq!(after["employees_added"], text(ids[2]));
    assert_eq!(before["destinations"][0]["food"], 300);
    assert_eq!(after["destinations"][0]["food"], 400);

    // Another company sees nothing of it, and cannot use its city or its employees.
    let (migrator, user) = (w.db.migrator(), w.db.app_user());
    let other = access::testing::tenant_with_roles(migrator, user, &group_world::REGISTRY).await;
    let stranger =
        access::testing::member_with_role(migrator, user, other, DefaultRole::Owner).await;
    let stranger: Caller<'_> = caller(&stranger);
    let (m, me) = (&w.module, &stranger);
    assert!(trip_policies::list(m, me).await.unwrap().items.is_empty());
    assert!(trip_policies::cities(m, me).await.unwrap().items.is_empty());
    let page = PageRequest::new(None, None).unwrap();
    let filter = TripCandidateFilter::default();
    let people = trip_policies::candidates(m, me, &filter, &page)
        .await
        .unwrap();
    let nothing = TripCandidateOptions {
        work_locations: Some(Vec::new()),
        grades: Some(Vec::new()),
        ..Default::default()
    };
    assert_eq!((people.total, people.options), (0, nothing));
    let filter = TripCandidateFilter {
        policy_id: Some(now.id),
        ..Default::default()
    };
    let missing = |answer: Option<AppError>| assert_eq!(answer.unwrap().code, ErrorCode::NotFound);
    missing(trip_policies::candidates(m, me, &filter, &page).await.err());
    missing(trip_policies::get(m, me, now.id).await.err());
    let change = update(policy("B", &[], &[]), now.version);
    missing(
        trip_policies::replace(m, me, &meta(), now.id, &change)
            .await
            .err(),
    );
    missing(
        trip_policies::delete(m, me, &meta(), now.id, now.version)
            .await
            .err(),
    );
    let theirs = trip_policies::create(m, me, &meta(), &policy("A", &example, &[])).await;
    refused(
        theirs,
        ErrorCode::ValidationFailed,
        "destinations[0].city_id",
        "NOT_FOUND",
    );
    let theirs = trip_policies::create(m, me, &meta(), &policy("A", &[], &ids[..1])).await;
    refused(
        theirs,
        ErrorCode::ValidationFailed,
        "employee_ids[0]",
        "NOT_FOUND",
    );
    // The same names are free there.
    trip_policies::create(m, me, &meta(), &policy("A", &[], &[]))
        .await
        .unwrap();
    assert_eq!(all(&w).await, [now]);
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_database_refuses_what_the_api_never_sends() {
    let w = world().await;
    let t = *w.tenant.tenant_id.as_uuid();
    let city = add_city(&w, "North").await.unwrap();
    let one = create(&w, &policy("One", &[], &[w.people[0]]))
        .await
        .unwrap();
    let two = create(&w, &policy("Two", &[], &[])).await.unwrap();
    let to_city = |days: i32, stay: i64, transport: i64, food: i64| {
        // Audited: made of numbers and ids of this test only.
        format!(
            "INSERT INTO payroll_trip_policy_destinations (tenant_id, policy_id, city_id, position, travel_days, \
             accommodation, transport, food) VALUES ($1, $2, '{}', 1, {days}, {stay}, {transport}, {food})",
            city.id
        )
    };
    // Audited: made of numbers and ids of this test only.
    let person = format!(
        "INSERT INTO payroll_trip_policy_employees (tenant_id, policy_id, employee_id) VALUES ($1, $2, '{}')",
        w.people[0]
    );
    for (statement, code, why) in [
        (to_city(-1, 0, 0, 0), "23514", "days below zero"),
        (to_city(366, 0, 0, 0), "23514", "too many days"),
        (to_city(0, -1, 0, 0), "23514", "a stay below zero"),
        (to_city(0, 0, 1_000_000_001, 0), "23514", "too much transport"),
        (to_city(0, 0, 0, -1), "23514", "food below zero"),
        (person, "23505", "a second policy of one employee"),
        (
            "UPDATE payroll_trip_policies SET stay_basis = 'PER_HOUR' WHERE tenant_id = $1 AND id = $2".to_owned(),
            "23514",
            "an unknown way to count",
        ),
        (
            "DELETE FROM payroll_trip_cities WHERE tenant_id = $1 AND id = $2".to_owned(),
            "42501",
            "no right to delete a city",
        ),
    ] {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        // Audited: made of numbers and ids of this test only.
        let answer = sqlx::query(sqlx::AssertSqlSafe(statement))
            .bind(t)
            .bind(two.id)
            .execute(&mut *tx)
            .await;
        let error = answer.expect_err(why);
        let found = error.as_database_error().and_then(|e| e.code());
        assert_eq!(found.as_deref(), Some(code), "{why}");
    }
    assert_eq!(all(&w).await, [one, two]);
    w.db.drop_database().await;
}
