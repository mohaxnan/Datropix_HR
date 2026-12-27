//! T-0254 S5 against a real PostgreSQL (TestDb): the team leave calendar answers the leave of the people the reader's
//! `leave.request.read` covers, and his own; a private type is masked exactly as the list masks it; another company
//! never appears. Two teams, one org unit, a second company. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use chrono::{NaiveDate, TimeZone, Utc};
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, PageRequest, TenantContext};
use leave::Leave;
use leave::requests::{LeaveStatus, RequestFilter};
use leave::team_calendar::{self, LeaveCalendarEntry, MAX_RANGE_DAYS};
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    alerts::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    attendance::PERMISSIONS,
    leave::PERMISSIONS,
]);

struct World {
    db: TestDb,
    tenant: TenantContext,
    leave: Leave,
    /// `hr_admin`, the whole company, linked to no employee.
    hr: Principal,
    /// `manager` TEAM, linked to `lead_one`: the manager of `her` and `him`; `deep` reports to `her`.
    manager_one: Principal,
    /// `manager` TEAM, linked to `lead_two`: the manager of `other`.
    manager_two: Principal,
    /// `manager` TEAM, linked to no employee.
    manager_nobody: Principal,
    /// `employee` SELF, linked to `her`.
    her_user: Principal,
    /// `hr_officer` on the org unit of `other` and `deep`.
    unit_hr: Principal,
    /// A member with no role.
    no_role: Principal,
    lead_one: Uuid,
    lead_two: Uuid,
    her: Uuid,
    him: Uuid,
    deep: Uuid,
    other: Uuid,
}

fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

fn date(y: i32, m: u32, d: u32) -> CivilDate {
    CivilDate::from_ymd(y, m, d).unwrap()
}

fn dec(day: u32) -> NaiveDate {
    date(2026, 12, day).as_naive()
}

fn field_codes(error: &AppError) -> Vec<(String, String)> {
    error
        .details
        .iter()
        .map(|d| (d.field.clone(), d.code.clone()))
        .collect()
}

/// A legal entity and employees `codes` of it (all hired 2019, `FEMALE` for a code that starts with `HER`).
async fn people_of(db: &TestDb, tenant: &TenantContext, codes: &[&str]) -> Vec<Uuid> {
    let mut tx = db.app_user().begin_tenant(tenant).await.unwrap();
    let t = *tenant.tenant_id.as_uuid();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let mut ids = Vec::new();
    for code in codes {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', $2, 'Synthetic', $2, 'SAU', $3, DATE '2019-01-01', $4) RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(if code.starts_with("HER") { "FEMALE" } else { "MALE" })
        .bind(entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        ids.push(id);
    }
    leave::ensure_setup(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    ids
}

async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let team = [("manager", DataScope::Team)];
    let manager_one = member(db.migrator(), db.app_user(), tenant, &team).await;
    let manager_two = member(db.migrator(), db.app_user(), tenant, &team).await;
    let manager_nobody = member(db.migrator(), db.app_user(), tenant, &team).await;
    let her_user = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("employee", DataScope::OwnSelf)],
    )
    .await;
    let no_role = member(db.migrator(), db.app_user(), tenant, &[]).await;
    let ids = people_of(
        &db,
        &tenant,
        &["LEAD1", "LEAD2", "HER", "HIM", "DEEP", "OTHER"],
    )
    .await;
    let (lead_one, lead_two, her, him, deep, other) =
        (ids[0], ids[1], ids[2], ids[3], ids[4], ids[5]);
    let t = *tenant.tenant_id.as_uuid();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    for (employee, user) in [
        (lead_one, &manager_one),
        (lead_two, &manager_two),
        (her, &her_user),
    ] {
        people::directory::seed_user_link(&mut tx, employee, user.membership_id)
            .await
            .unwrap();
    }
    // DEEP reports to HER, who reports to LEAD1: two levels below the first manager.
    for (employee, manager) in [
        (her, lead_one),
        (him, lead_one),
        (deep, her),
        (other, lead_two),
    ] {
        sqlx::query("UPDATE employees SET manager_id = $3 WHERE tenant_id = $1 AND id = $2")
            .bind(t)
            .bind(employee)
            .bind(manager)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    let unit: Uuid = sqlx::query_scalar(
        "INSERT INTO org_units (tenant_id, name_ar, name_en) VALUES ($1, 'وحدة', 'Unit') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE employees SET org_unit_id = $2 WHERE tenant_id = $1 AND id IN ($3, $4)")
        .bind(t)
        .bind(unit)
        .bind(other)
        .bind(deep)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let unit_hr = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("hr_officer", DataScope::OrgUnit(unit))],
    )
    .await;
    // 2026-12-11 12:00 Riyadh.
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    let leave = Leave::new(db.app_user().clone(), clock);
    World {
        db,
        tenant,
        leave,
        hr,
        manager_one,
        manager_two,
        manager_nobody,
        her_user,
        unit_hr,
        no_role,
        lead_one,
        lead_two,
        her,
        him,
        deep,
        other,
    }
}

/// A leave written as an import does (no approval chain): `days` days from `start`, in `status`.
async fn leave_in(
    db: &TestDb,
    tenant: &TenantContext,
    employee: Uuid,
    code: &str,
    start: NaiveDate,
    days: i32,
    status: &str,
) -> Uuid {
    let mut tx = db.app_user().begin_tenant(tenant).await.unwrap();
    let id = sqlx::query_scalar(
        "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
         days, pay_breakdown, status, decided_at) \
         SELECT tenant_id, $2, id, code, $4, $4 + $5 - 1, $5, '[]', $6, CASE WHEN $6 = 'PENDING' THEN NULL ELSE now() END \
         FROM leave_types WHERE tenant_id = $1 AND code = $3 ORDER BY effective_from DESC LIMIT 1 RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(code)
    .bind(start)
    .bind(days)
    .bind(status)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn approved(w: &World, employee: Uuid, code: &str, start: NaiveDate, days: i32) -> Uuid {
    leave_in(&w.db, &w.tenant, employee, code, start, days, "APPROVED").await
}

/// Every page of the calendar of `who` for `from..=to`, read `limit` at a time.
async fn calendar_by(
    w: &World,
    who: &Principal,
    from: CivilDate,
    to: CivilDate,
    limit: u32,
) -> Vec<LeaveCalendarEntry> {
    let mut all = Vec::new();
    let mut cursor = None;
    loop {
        let page = PageRequest::new(Some(limit), cursor).unwrap();
        let answer = team_calendar::list(&w.leave, &caller(who), from, to, &page)
            .await
            .unwrap();
        assert!(answer.items.len() <= limit as usize);
        all.extend(answer.items);
        match answer.page.next_cursor() {
            Some(next) => cursor = Some(next.to_owned()),
            None => return all,
        }
    }
}

/// December 2026 as `who` reads it.
async fn december(w: &World, who: &Principal) -> Vec<LeaveCalendarEntry> {
    calendar_by(w, who, date(2026, 12, 1), date(2026, 12, 31), 200).await
}

fn employees(entries: &[LeaveCalendarEntry]) -> BTreeSet<Uuid> {
    entries.iter().map(|entry| entry.employee.id).collect()
}

/// One leave each in December for the two managers and the four employees; returns nothing, the ids are the people.
async fn everyone_off(w: &World) {
    for (employee, day) in [
        (w.lead_one, 1),
        (w.lead_two, 2),
        (w.her, 3),
        (w.him, 4),
        (w.deep, 5),
        (w.other, 6),
    ] {
        approved(w, employee, "annual", dec(day), 2).await;
    }
}

/// Reach: the whole company for a company-wide grant (linked to an employee or not), the team and himself for a
/// manager, the org unit for a grant on a unit, himself only for an employee; nobody for a manager without an
/// employee; 403 without the permission. Never another team.
#[tokio::test]
async fn a_reader_sees_the_leave_of_the_people_he_reaches_and_his_own() {
    let w = world().await;
    everyone_off(&w).await;
    let all = BTreeSet::from([w.lead_one, w.lead_two, w.her, w.him, w.deep, w.other]);

    // Company-wide, with no employee of her own.
    assert_eq!(employees(&december(&w, &w.hr).await), all);
    // The manager: his own leave, his direct reports and theirs (DEEP, two levels down). Never the other team.
    let team_one = employees(&december(&w, &w.manager_one).await);
    assert_eq!(team_one, BTreeSet::from([w.lead_one, w.her, w.him, w.deep]));
    assert_eq!(
        employees(&december(&w, &w.manager_two).await),
        BTreeSet::from([w.lead_two, w.other])
    );
    // The calendar and the read of one employee decide alike, person by person. The one difference is the reader's
    // own employee: a manager is not in his own team, so the list refuses him his own employee by id and gives him
    // his own requests when asked without one; the calendar gives them too.
    for (who, own) in [
        (&w.manager_one, Some(w.lead_one)),
        (&w.manager_two, Some(w.lead_two)),
        (&w.unit_hr, None),
        (&w.her_user, Some(w.her)),
        (&w.manager_nobody, None),
    ] {
        let seen = employees(&december(&w, who).await);
        let unfiltered = leave::requests::list(
            &w.leave,
            &caller(who),
            &RequestFilter::default(),
            &PageRequest::new(None, None).unwrap(),
        )
        .await
        .unwrap();
        assert_eq!(
            unfiltered
                .items
                .iter()
                .map(|request| request.employee_id)
                .collect::<BTreeSet<_>>(),
            own.into_iter().collect::<BTreeSet<_>>()
        );
        for employee in all.iter().filter(|employee| Some(**employee) != own) {
            let filter = RequestFilter {
                employee_id: Some(*employee),
                status: None,
            };
            let alone = leave::requests::list(
                &w.leave,
                &caller(who),
                &filter,
                &PageRequest::new(None, None).unwrap(),
            )
            .await;
            assert_eq!(
                seen.contains(employee),
                alone.is_ok(),
                "the calendar and the list disagree on an employee"
            );
        }
        assert_eq!(own.is_some_and(|own| seen.contains(&own)), own.is_some());
    }
    // A grant on an org unit: its people, whoever manages them.
    assert_eq!(
        employees(&december(&w, &w.unit_hr).await),
        BTreeSet::from([w.other, w.deep])
    );
    // An employee: herself only.
    assert_eq!(
        employees(&december(&w, &w.her_user).await),
        BTreeSet::from([w.her])
    );
    // A manager linked to no employee has no team and no leave of his own.
    assert!(december(&w, &w.manager_nobody).await.is_empty());
    // No `leave.request.read` at all.
    let page = PageRequest::new(None, None).unwrap();
    let refused = team_calendar::list(
        &w.leave,
        &caller(&w.no_role),
        date(2026, 12, 1),
        date(2026, 12, 31),
        &page,
    )
    .await
    .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    w.db.drop_database().await;
}

/// Another company's leave never appears, also not to a company-wide reader, and its reader sees none of ours.
#[tokio::test]
async fn another_company_never_appears() {
    let w = world().await;
    everyone_off(&w).await;
    let elsewhere = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let their_hr = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        elsewhere,
        DefaultRole::HrAdmin,
    )
    .await;
    let theirs = people_of(&w.db, &elsewhere, &["THEIRS"]).await[0];
    let their_leave = leave_in(&w.db, &elsewhere, theirs, "annual", dec(3), 2, "APPROVED").await;

    for who in [&w.hr, &w.manager_one, &w.unit_hr, &w.her_user] {
        let seen = december(&w, who).await;
        assert!(
            seen.iter()
                .all(|entry| entry.employee.id != theirs && entry.request_id != their_leave)
        );
    }
    let page = PageRequest::new(None, None).unwrap();
    let seen = team_calendar::list(
        &w.leave,
        &caller(&their_hr),
        date(2026, 12, 1),
        date(2026, 12, 31),
        &page,
    )
    .await
    .unwrap();
    assert_eq!(seen.items.len(), 1);
    assert_eq!(seen.items[0].request_id, their_leave);
    assert_eq!(seen.items[0].employee.id, theirs);
    w.db.drop_database().await;
}

/// A private type: her manager reads `private` / "Leave" and nothing else of the type; she and HR read the type. Each
/// reader gets from the calendar the code the list gives him for the same request.
#[tokio::test]
async fn a_private_type_is_masked_as_the_list_masks_it() {
    let w = world().await;
    let iddah = approved(&w, w.her, "iddah", dec(7), 10).await;
    let annual = approved(&w, w.her, "annual", dec(20), 2).await;
    // HIM has a private leave too: masked for the manager, one answer for both people.
    approved(&w, w.him, "dialysis", dec(9), 1).await;
    let type_version: Uuid = {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let id = sqlx::query_scalar("SELECT leave_type_id FROM leave_requests WHERE id = $1")
            .bind(iddah)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        id
    };
    let (real_ar, real_en) = {
        let seen = december(&w, &w.hr).await;
        let entry = seen.iter().find(|e| e.request_id == iddah).unwrap();
        assert_eq!(entry.leave_type_code, "iddah");
        (
            entry.leave_type_name_ar.clone(),
            entry.leave_type_name_en.clone(),
        )
    };
    assert_ne!(real_en, "Leave");

    for (who, shown) in [
        (&w.hr, "iddah"),
        (&w.her_user, "iddah"),
        (&w.manager_one, "private"),
    ] {
        let seen = december(&w, who).await;
        let entry = seen.iter().find(|e| e.request_id == iddah).unwrap();
        assert_eq!(entry.leave_type_code, shown);
        // The list, asked for her by the same reader, gives the same code for the same request.
        let filter = RequestFilter {
            employee_id: Some(w.her),
            status: None,
        };
        let listed = leave::requests::list(
            &w.leave,
            &caller(who),
            &filter,
            &PageRequest::new(None, None).unwrap(),
        )
        .await
        .unwrap();
        for request in &listed.items {
            let entry = seen.iter().find(|e| e.request_id == request.id).unwrap();
            assert_eq!(entry.leave_type_code, request.leave_type_code);
        }
        assert_eq!(listed.items.len(), 2);
        if shown == "private" {
            assert_eq!(entry.leave_type_name_ar, "إجازة");
            assert_eq!(entry.leave_type_name_en, "Leave");
            // Nothing of the type is anywhere in what is sent for it.
            let sent = serde_json::to_string(entry).unwrap();
            assert!(!sent.contains("iddah"));
            assert!(!sent.contains(&real_ar));
            assert!(!sent.contains(&real_en));
            assert!(!sent.contains(&type_version.to_string()));
            // The dates and days are hers, as in the list.
            assert_eq!(entry.start_date.as_naive(), dec(7));
            assert_eq!(entry.end_date.as_naive(), dec(16));
            assert_eq!(entry.days_x100, 1000);
        } else {
            assert_eq!(entry.leave_type_name_ar, real_ar);
            assert_eq!(entry.leave_type_name_en, real_en);
        }
        // A type that is not private is real for everyone.
        let plain = seen.iter().find(|e| e.request_id == annual).unwrap();
        assert_eq!(plain.leave_type_code, "annual");
        assert_ne!(plain.leave_type_name_en, "Leave");
    }
    // The manager's whole answer: by start date, the private ones not moved aside or grouped.
    let seen = december(&w, &w.manager_one).await;
    let codes: Vec<(&str, NaiveDate)> = seen
        .iter()
        .map(|e| (e.leave_type_code.as_str(), e.start_date.as_naive()))
        .collect();
    assert_eq!(
        codes,
        [
            ("private", dec(7)),
            ("private", dec(9)),
            ("annual", dec(20))
        ]
    );
    w.db.drop_database().await;
}

/// Only what is PENDING or APPROVED, and only what touches the range: a leave that starts before it or ends after it
/// is there with its own dates; one that ends the day before or starts the day after is not.
#[tokio::test]
async fn the_range_takes_what_touches_it_and_only_open_or_approved_leave() {
    let w = world().await;
    let nov = |day| date(2026, 11, day).as_naive();
    let jan = |day| date(2027, 1, day).as_naive();
    let before = approved(&w, w.her, "annual", nov(20), 10).await; // ends 29 November
    let into = approved(&w, w.him, "annual", nov(28), 4).await; // ends 1 December
    let inside = leave_in(&w.db, &w.tenant, w.her, "annual", dec(10), 3, "PENDING").await;
    let out_of = approved(&w, w.him, "annual", dec(31), 5).await; // starts on the last day
    let after = approved(&w, w.her, "annual", jan(1), 2).await;
    let across = approved(&w, w.other, "unpaid", nov(15), 80).await; // over the whole month
    let rejected = leave_in(&w.db, &w.tenant, w.her, "annual", dec(14), 2, "REJECTED").await;
    let cancelled = leave_in(&w.db, &w.tenant, w.him, "annual", dec(15), 2, "CANCELLED").await;

    let seen = december(&w, &w.hr).await;
    let ids: Vec<Uuid> = seen.iter().map(|entry| entry.request_id).collect();
    // Earliest start first.
    assert_eq!(ids, [across, into, inside, out_of]);
    for absent in [before, after, rejected, cancelled] {
        assert!(!ids.contains(&absent));
    }
    let by_id = |id: Uuid| seen.iter().find(|entry| entry.request_id == id).unwrap();
    assert_eq!(by_id(into).start_date.as_naive(), nov(28));
    assert_eq!(by_id(into).end_date.as_naive(), dec(1));
    assert_eq!(by_id(out_of).end_date.as_naive(), jan(4));
    assert_eq!(by_id(across).start_date.as_naive(), nov(15));
    assert_eq!(by_id(inside).status, LeaveStatus::Pending);
    assert_eq!(by_id(into).status, LeaveStatus::Approved);
    assert_eq!(by_id(inside).days_x100, 300);
    assert_eq!(by_id(inside).employee.employee_code, "HER");
    assert_eq!(by_id(inside).employee.full_name_en, "Synthetic HER");

    // One day asked: the leave that ends on it and the one over the whole month.
    let one_day = calendar_by(&w, &w.hr, date(2026, 12, 1), date(2026, 12, 1), 200).await;
    let ids: Vec<Uuid> = one_day.iter().map(|entry| entry.request_id).collect();
    assert_eq!(ids, [across, into]);
    w.db.drop_database().await;
}

/// The two halves of one day are two entries with their part and clock times and 50 hundredths each; the dates a
/// request counted are sent when they were stored.
#[tokio::test]
async fn halves_and_counted_dates_are_sent() {
    let w = world().await;
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for (employee, part, from_minute, to_minute, status) in [
        (w.her, "FIRST_HALF", 480, 720, "APPROVED"),
        (w.her, "SECOND_HALF", 780, 1020, "PENDING"),
        // The second half of a night shift lies on the next day.
        (w.him, "SECOND_HALF", 1560, 1800, "APPROVED"),
    ] {
        sqlx::query(
            "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
             days, pay_breakdown, status, decided_at, day_part, part_start_minute, part_end_minute, counted_dates) \
             SELECT tenant_id, $2, id, code, $3, $3, 1, '[]', $4, CASE WHEN $4 = 'PENDING' THEN NULL ELSE now() END, \
                    $5, $6, $7, ARRAY[$3]::date[] \
             FROM leave_types WHERE tenant_id = $1 AND code = 'annual' ORDER BY effective_from DESC LIMIT 1",
        )
        .bind(t)
        .bind(employee)
        .bind(dec(8))
        .bind(status)
        .bind(part)
        .bind(from_minute)
        .bind(to_minute)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    let whole = approved(&w, w.other, "annual", dec(8), 3).await;

    let seen = december(&w, &w.hr).await;
    assert_eq!(seen.len(), 4);
    let sent = |employee: Uuid, part: &str| {
        let value = serde_json::to_value(&seen).unwrap();
        value
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| {
                entry["employee"]["id"] == employee.to_string()
                    && entry["half_day"]["day_part"] == part
            })
            .cloned()
            .unwrap()
    };
    let first = sent(w.her, "FIRST_HALF");
    assert_eq!(first["half_day"]["start_time"], "08:00");
    assert_eq!(first["half_day"]["end_time"], "12:00");
    assert_eq!(first["half_day"]["starts_next_day"], false);
    assert_eq!(first["days_x100"], 50);
    assert_eq!(first["status"], "APPROVED");
    assert_eq!(first["start_date"], "2026-12-08");
    assert_eq!(first["end_date"], "2026-12-08");
    assert_eq!(first["counted_dates"], serde_json::json!(["2026-12-08"]));
    let second = sent(w.her, "SECOND_HALF");
    assert_eq!(second["half_day"]["start_time"], "13:00");
    assert_eq!(second["half_day"]["end_time"], "17:00");
    assert_eq!(second["days_x100"], 50);
    assert_eq!(second["status"], "PENDING");
    let night = sent(w.him, "SECOND_HALF");
    assert_eq!(night["half_day"]["start_time"], "02:00");
    assert_eq!(night["half_day"]["starts_next_day"], true);
    assert_eq!(night["half_day"]["ends_next_day"], true);
    // A leave of whole days: no half, and no counted dates when none were stored. Only the calendar's fields.
    let value = serde_json::to_value(&seen).unwrap();
    let whole_sent = value
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["request_id"] == whole.to_string())
        .unwrap();
    let fields: BTreeSet<&str> = whole_sent
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        fields,
        BTreeSet::from([
            "request_id",
            "employee",
            "leave_type_code",
            "leave_type_name_ar",
            "leave_type_name_en",
            "start_date",
            "end_date",
            "days_x100",
            "status"
        ])
    );
    assert_eq!(whole_sent["days_x100"], 300);
    let employee_fields: BTreeSet<&str> = whole_sent["employee"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        employee_fields,
        BTreeSet::from(["id", "employee_code", "full_name_ar", "full_name_en"])
    );
    w.db.drop_database().await;
}

/// `to` before `from` and a range above the limit are refused before anything is read; the limit itself passes. The
/// pages of a small page size are, together, the whole answer once, in order.
#[tokio::test]
async fn the_range_is_bounded_and_the_pages_are_complete() {
    let w = world().await;
    let page = PageRequest::new(None, None).unwrap();
    let ask = async |from: CivilDate, to: CivilDate| {
        team_calendar::list(&w.leave, &caller(&w.hr), from, to, &page).await
    };
    let backwards = ask(date(2026, 12, 2), date(2026, 12, 1)).await.unwrap_err();
    assert_eq!(backwards.code, ErrorCode::ValidationFailed);
    assert_eq!(
        field_codes(&backwards),
        [("to".to_owned(), "BEFORE_FROM".to_owned())]
    );
    assert_eq!(MAX_RANGE_DAYS, 62);
    // 1 December to 31 January: 62 days.
    assert!(ask(date(2026, 12, 1), date(2027, 1, 31)).await.is_ok());
    let too_long = ask(date(2026, 12, 1), date(2027, 2, 1)).await.unwrap_err();
    assert_eq!(too_long.code, ErrorCode::ValidationFailed);
    assert_eq!(
        field_codes(&too_long),
        [("to".to_owned(), "RANGE_TOO_LONG".to_owned())]
    );
    // The bounds come before the permission is even read: the same refusal for a caller with no role.
    let no_role = team_calendar::list(
        &w.leave,
        &caller(&w.no_role),
        date(2026, 12, 2),
        date(2026, 12, 1),
        &page,
    )
    .await
    .unwrap_err();
    assert_eq!(no_role.code, ErrorCode::ValidationFailed);
    let bad_cursor = team_calendar::list(
        &w.leave,
        &caller(&w.hr),
        date(2026, 12, 1),
        date(2026, 12, 31),
        &PageRequest::new(None, Some("nonsense".to_owned())).unwrap(),
    )
    .await
    .unwrap_err();
    assert_eq!(
        field_codes(&bad_cursor),
        [("cursor".to_owned(), "INVALID_VALUE".to_owned())]
    );

    // Seven leaves, three of them starting the same day: pages of two give all seven, once, in the order of one read.
    for (employee, day) in [
        (w.her, 3),
        (w.him, 3),
        (w.other, 3),
        (w.deep, 5),
        (w.lead_one, 9),
        (w.her, 12),
        (w.him, 20),
    ] {
        approved(&w, employee, "annual", dec(day), 2).await;
    }
    let at_once = december(&w, &w.hr).await;
    assert_eq!(at_once.len(), 7);
    let in_pages = calendar_by(&w, &w.hr, date(2026, 12, 1), date(2026, 12, 31), 2).await;
    assert_eq!(in_pages, at_once);
    let first = team_calendar::list(
        &w.leave,
        &caller(&w.hr),
        date(2026, 12, 1),
        date(2026, 12, 31),
        &PageRequest::new(Some(2), None).unwrap(),
    )
    .await
    .unwrap();
    assert!(first.page.has_more());
    // A reader with a reach pages over his own people only: the same holds for him.
    let team_at_once = december(&w, &w.manager_one).await;
    assert_eq!(team_at_once.len(), 6);
    assert_eq!(
        calendar_by(&w, &w.manager_one, date(2026, 12, 1), date(2026, 12, 31), 2).await,
        team_at_once
    );
    w.db.drop_database().await;
}

/// An employee whose employment ended: his leave stays on the calendar of whoever reaches him, as it stays in the list
/// (neither reads the employment status; the reach follows his record as it stands: manager, unit, legal entity).
#[tokio::test]
async fn an_ended_employee_stays_as_in_the_list() {
    let w = world().await;
    let his = approved(&w, w.him, "annual", dec(3), 4).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE employees SET status = 'INACTIVE', end_date = DATE '2026-12-05' WHERE tenant_id = $1 AND id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.him)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    for (who, reaches) in [
        (&w.hr, true),
        (&w.manager_one, true),
        (&w.manager_two, false),
    ] {
        let on_calendar = december(&w, who)
            .await
            .iter()
            .any(|entry| entry.request_id == his);
        assert_eq!(on_calendar, reaches);
        let filter = RequestFilter {
            employee_id: Some(w.him),
            status: None,
        };
        let listed = leave::requests::list(
            &w.leave,
            &caller(who),
            &filter,
            &PageRequest::new(None, None).unwrap(),
        )
        .await
        .is_ok_and(|page| page.items.iter().any(|request| request.id == his));
        assert_eq!(listed, reaches);
    }
    w.db.drop_database().await;
}
