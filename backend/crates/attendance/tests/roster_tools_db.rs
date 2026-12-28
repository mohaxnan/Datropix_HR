//! T-0262 S1 against a real PostgreSQL (TestDb). Synthetic data only.
//!
//! 1. Filters (work location, pattern, unassigned), grouping by org unit / work location with paging,
//!    and the day counters (planned, off, on leave, unassigned) equal a count of the grid's own days.
//! 2. The conflict check before publishing: each kind is listed by the preview; a legal conflict
//!    (weekly hours, Art. 98) refuses the publish with the article named, warnings never do, and an
//!    approved exception with a reason publishes and is audited.
//! 3. Publish, discard and export take the work-location and unassigned filters of the roster read.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use attendance::book::{AssignmentKind, ScheduleSource};
use attendance::compute::PatternKind;
use attendance::patterns::{PatternPeriodInput, WorkPatternInput};
use attendance::roster::{
    CustomPeriodInput, Roster, RosterChangeInput, RosterFilter, RosterPublishInput,
    RosterScopeInput,
};
use attendance::roster_check::{LEGAL_WEEKLY_MINUTES, RosterConflictCode};
use attendance::roster_view::RosterGroupBy;
use attendance::{AbsenceCalendar, Attendance, CalendarFuture, LeaveSpan};
use audit::RequestMeta;
use chrono::{NaiveDate, TimeZone, Utc};
use db::TenantTx;
use db::testing::TestDb;
use kernel::{CivilDate, ErrorCode, FakeClock, PageRequest, TenantContext};
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    attendance::PERMISSIONS,
]);

fn ymd(d: u32) -> NaiveDate {
    // December 2026: Sun 13 to Sat 19 is the week under test; today is Fri 11.
    NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
}

fn civil(d: u32) -> CivilDate {
    CivilDate::from_naive(ymd(d))
}

fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

/// Approved leave and public holidays given by the test.
struct TestCalendar {
    leave: Vec<LeaveSpan>,
    holidays: BTreeSet<NaiveDate>,
}

impl AbsenceCalendar for TestCalendar {
    fn holidays<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        from: NaiveDate,
        to: NaiveDate,
    ) -> CalendarFuture<'a, BTreeSet<NaiveDate>> {
        Box::pin(async move { Ok(self.holidays.range(from..=to).copied().collect()) })
    }

    fn approved_leave<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        employees: &'a [Uuid],
        from: NaiveDate,
        to: NaiveDate,
    ) -> CalendarFuture<'a, Vec<LeaveSpan>> {
        Box::pin(async move {
            Ok(self
                .leave
                .iter()
                .filter(|l| employees.contains(&l.employee_id) && l.start <= to && from <= l.end)
                .cloned()
                .collect())
        })
    }
}

fn leave_on(employee: Uuid, day: u32) -> LeaveSpan {
    LeaveSpan {
        employee_id: employee,
        start: ymd(day),
        end: ymd(day),
        leave_type_code: "annual".into(),
        half: None,
    }
}

struct World {
    db: TestDb,
    tenant: TenantContext,
    owner: Principal,
    unit: Uuid,
    place: Uuid,
    /// Codes A1 (unit, place), B1 (unit), C1 (place).
    a: Uuid,
    b: Uuid,
    c: Uuid,
}

async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let t = *tenant.tenant_id.as_uuid();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let unit: Uuid = sqlx::query_scalar(
        "INSERT INTO org_units (tenant_id, name_ar, name_en) VALUES ($1, 'المستودع', 'Warehouse') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let place: Uuid = sqlx::query_scalar(
        "INSERT INTO work_locations (tenant_id, code, name_ar, name_en) VALUES ($1, 'SITE', 'موقع', 'Site') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let employee = |code: &'static str, unit: Option<Uuid>| {
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id, org_unit_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $3, $4) \
             RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(entity)
        .bind(unit)
    };
    let a = employee("A1", Some(unit))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let b = employee("B1", Some(unit))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let c = employee("C1", None).fetch_one(&mut *tx).await.unwrap();
    for person in [a, c] {
        sqlx::query("UPDATE employees SET work_location_id = $3 WHERE tenant_id = $1 AND id = $2")
            .bind(t)
            .bind(person)
            .bind(place)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    attendance::ensure_setup(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    World {
        db,
        tenant,
        owner,
        unit,
        place,
        a,
        b,
        c,
    }
}

fn module(w: &World, calendar: TestCalendar) -> Attendance {
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    Attendance::new(w.db.app_user().clone(), clock, Arc::new(calendar))
}

/// A FIXED pattern, Sunday to Thursday, no unpaid break.
fn pattern(name: &str, start: &str, end: &str) -> WorkPatternInput {
    WorkPatternInput {
        name_ar: "نمط".into(),
        name_en: name.into(),
        kind: PatternKind::Fixed,
        color: None,
        note: None,
        work_days: None,
        periods: Some(
            [7, 1, 2, 3, 4]
                .iter()
                .map(|d| PatternPeriodInput {
                    weekday: *d,
                    start_time: start.into(),
                    end_time: end.into(),
                    unpaid_break_minutes: None,
                })
                .collect(),
        ),
        ramadan_periods: None,
        late_grace_minutes: None,
        early_leave_grace_minutes: None,
        late_counts_from: None,
        check_in_opens_before: None,
        check_in_closes_after: None,
        check_out_closes_after: None,
        check_out_opens_before: None,
        flexible_start_minutes: None,
        missing_out_rule: None,
        open_mode: None,
        open_required_minutes: None,
        open_earliest: None,
        open_latest: None,
        ot_mode: None,
        ot_min_minutes: None,
        ot_needs_assignment: None,
        daily_cap_minutes: None,
        is_default: None,
        apply_from: None,
    }
}

fn change(employee: Uuid, shift: Option<Uuid>, from: u32, to: Option<u32>) -> RosterChangeInput {
    RosterChangeInput {
        employee_ids: Some(vec![employee]),
        org_unit_id: None,
        kind: if to.is_some() {
            AssignmentKind::Temporary
        } else {
            AssignmentKind::Standing
        },
        shift_id: shift,
        custom_periods: None,
        rest_day: None,
        from: civil(from),
        to: to.map(civil),
        weekdays: None,
        note: None,
        replace_overlaps: None,
        change_reason: None,
        work_location_id: None,
    }
}

fn custom(employee: Uuid, day: u32, start: &str, end: &str) -> RosterChangeInput {
    let mut input = change(employee, None, day, Some(day));
    input.custom_periods = Some(vec![CustomPeriodInput {
        start_time: start.into(),
        end_time: end.into(),
        unpaid_break_minutes: None,
    }]);
    input
}

fn publish_input(employees: Option<Vec<Uuid>>) -> RosterPublishInput {
    RosterPublishInput {
        from: civil(13),
        to: civil(19),
        legal_entity_id: None,
        org_unit_id: None,
        shift_id: None,
        employee_ids: employees,
        work_location_id: None,
        unassigned: None,
        notify: Some(false),
        accept_legal_conflicts: None,
        legal_exception_reason: None,
    }
}

async fn roster(
    module: &Attendance,
    w: &World,
    filter: &RosterFilter,
    page: PageRequest,
) -> Roster {
    attendance::roster::get(
        module,
        &caller(&w.owner),
        civil(13),
        civil(19),
        filter,
        false,
        &page,
    )
    .await
    .unwrap()
}

fn codes(roster: &Roster) -> Vec<String> {
    roster
        .items
        .iter()
        .map(|r| r.employee_code.clone())
        .collect()
}

#[tokio::test]
async fn filters_groups_and_day_counters_follow_the_grid() {
    let w = world().await;
    let meta = RequestMeta::default();
    // No company default: an employee without his own or a unit schedule has none (C1).
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE time_shifts SET is_default = false WHERE tenant_id = $1")
        .bind(w.tenant.tenant_id.as_uuid())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let module = module(
        &w,
        TestCalendar {
            leave: vec![leave_on(w.b, 15)],
            holidays: BTreeSet::from([ymd(16)]),
        },
    );
    let office = attendance::patterns::create(
        &module,
        &caller(&w.owner),
        &meta,
        &pattern("Office", "08:00", "16:00"),
    )
    .await
    .unwrap();
    for person in [w.a, w.b] {
        attendance::roster::create_changes(
            &module,
            &caller(&w.owner),
            &meta,
            &change(person, Some(office.id), 13, None),
        )
        .await
        .unwrap();
    }
    attendance::roster::publish(&module, &caller(&w.owner), &meta, &publish_input(None))
        .await
        .unwrap();

    let all = roster(
        &module,
        &w,
        &RosterFilter::default(),
        PageRequest::new(None, None).unwrap(),
    )
    .await;
    assert_eq!(codes(&all), ["A1", "B1", "C1"]);
    assert!(all.groups.is_empty(), "no groups without group_by");
    let row_a = &all.items[0];
    assert_eq!(row_a.org_unit_id, Some(w.unit));
    assert_eq!(row_a.work_location_id, Some(w.place));
    assert_eq!(all.items[1].work_location_id, None);
    // The counters, one per date, each equal to a count of the grid's own cells.
    assert_eq!(all.day_counts.len(), 7);
    for count in &all.day_counts {
        let cells: Vec<_> = all
            .items
            .iter()
            .map(|row| row.days.iter().find(|d| d.date == count.date).unwrap())
            .collect();
        let leave = cells.iter().filter(|d| d.leave).count();
        let none = cells
            .iter()
            .filter(|d| !d.leave && d.source == ScheduleSource::None)
            .count();
        let off = cells
            .iter()
            .filter(|d| !d.leave && d.source != ScheduleSource::None && (d.rest_day || d.holiday))
            .count();
        let planned = cells.len() - leave - none - off;
        assert_eq!(
            (count.planned, count.off, count.on_leave, count.unassigned),
            (planned as i64, off as i64, leave as i64, none as i64),
            "{:?}",
            count.date
        );
    }
    let on = |d: u32| {
        let c = all.day_counts.iter().find(|c| c.date == civil(d)).unwrap();
        (c.planned, c.off, c.on_leave, c.unassigned)
    };
    assert_eq!(
        on(13),
        (2, 0, 0, 1),
        "Sunday: A1 and B1 work, C1 has no schedule"
    );
    assert_eq!(on(15), (1, 0, 1, 1), "Tuesday: B1 on leave");
    assert_eq!(on(16), (0, 2, 0, 1), "Wednesday: a public holiday");
    assert_eq!(on(18), (0, 2, 0, 1), "Friday: the weekly rest");

    // Filters.
    let unassigned = RosterFilter {
        unassigned: true,
        ..RosterFilter::default()
    };
    assert_eq!(
        codes(
            &roster(
                &module,
                &w,
                &unassigned,
                PageRequest::new(None, None).unwrap()
            )
            .await
        ),
        ["C1"]
    );
    let at_place = RosterFilter {
        work_location_id: Some(w.place),
        ..RosterFilter::default()
    };
    let placed = roster(
        &module,
        &w,
        &at_place,
        PageRequest::new(None, None).unwrap(),
    )
    .await;
    assert_eq!(codes(&placed), ["A1", "C1"]);
    assert_eq!(
        placed.day_counts[0].planned + placed.day_counts[0].unassigned,
        2,
        "counters follow the filter"
    );
    let in_unit = RosterFilter {
        org_unit_id: Some(w.unit),
        ..RosterFilter::default()
    };
    assert_eq!(
        codes(&roster(&module, &w, &in_unit, PageRequest::new(None, None).unwrap()).await),
        ["A1", "B1"]
    );
    let with_pattern = RosterFilter {
        shift_id: Some(office.id),
        ..RosterFilter::default()
    };
    assert_eq!(
        codes(
            &roster(
                &module,
                &w,
                &with_pattern,
                PageRequest::new(None, None).unwrap()
            )
            .await
        ),
        ["A1", "B1"]
    );

    // Grouping by work location, one row a page: the place's rows first, then those without one.
    let by_place = RosterFilter {
        group_by: Some(RosterGroupBy::WorkLocation),
        ..RosterFilter::default()
    };
    let mut seen = Vec::new();
    let mut cursor = None;
    loop {
        let page = roster(
            &module,
            &w,
            &by_place,
            PageRequest::new(Some(1), cursor.clone()).unwrap(),
        )
        .await;
        assert_eq!(page.groups.len(), 2);
        assert_eq!(
            (page.groups[0].id, page.groups[0].employees),
            (Some(w.place), 2)
        );
        assert_eq!((page.groups[1].id, page.groups[1].employees), (None, 1));
        assert_eq!(page.day_counts[0].planned, 2, "counters cover every page");
        seen.extend(codes(&page));
        match page.page.next_cursor() {
            Some(next) => cursor = Some(next.to_owned()),
            None => break,
        }
    }
    assert_eq!(seen, ["A1", "C1", "B1"]);
    let by_unit = RosterFilter {
        group_by: Some(RosterGroupBy::OrgUnit),
        ..RosterFilter::default()
    };
    let grouped = roster(&module, &w, &by_unit, PageRequest::new(None, None).unwrap()).await;
    assert_eq!(codes(&grouped), ["A1", "B1", "C1"]);
    assert_eq!(
        (grouped.groups[0].id, grouped.groups[0].employees),
        (Some(w.unit), 2)
    );
    assert_eq!(
        (grouped.groups[1].id, grouped.groups[1].employees),
        (None, 1)
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_legal_conflict_blocks_publish_warnings_do_not() {
    let w = world().await;
    let meta = RequestMeta::default();
    // A1: 50 hours a week. B1: a late Monday before a Tuesday morning (9 h of rest) and leave on
    // Thursday. C1: a night on Wednesday into a 05:00 start on Thursday. The company default is
    // 08:00-17:00, Sunday to Thursday (45 h).
    let module = module(
        &w,
        TestCalendar {
            leave: vec![leave_on(w.b, 17)],
            holidays: BTreeSet::new(),
        },
    );
    let owner = caller(&w.owner);
    let long =
        attendance::patterns::create(&module, &owner, &meta, &pattern("Long", "07:00", "17:00"))
            .await
            .unwrap();
    let late =
        attendance::patterns::create(&module, &owner, &meta, &pattern("Late", "14:00", "23:00"))
            .await
            .unwrap();
    for input in [
        change(w.a, Some(long.id), 13, None),
        change(w.b, Some(late.id), 14, Some(14)),
        custom(w.c, 16, "22:00", "06:00"),
        custom(w.c, 17, "05:00", "13:00"),
    ] {
        attendance::roster::create_changes(&module, &owner, &meta, &input)
            .await
            .unwrap();
    }
    let scope = RosterScopeInput {
        from: civil(13),
        to: civil(19),
        legal_entity_id: None,
        org_unit_id: None,
        shift_id: None,
        employee_ids: None,
        work_location_id: None,
        unassigned: None,
    };
    let preview = attendance::roster::preview(&module, &owner, &scope)
        .await
        .unwrap();
    assert!(preview.blocked);
    let found: Vec<(Uuid, CivilDate, RosterConflictCode, bool)> = preview
        .conflicts
        .iter()
        .map(|c| (c.employee_id, c.date, c.code, c.blocking))
        .collect();
    for expected in [
        (
            w.a,
            civil(13),
            RosterConflictCode::WeeklyHoursOverLegal,
            true,
        ),
        (w.b, civil(15), RosterConflictCode::ShortDailyRest, false),
        (w.b, civil(17), RosterConflictCode::ShiftOnLeave, false),
        (w.c, civil(17), RosterConflictCode::OverlappingShifts, false),
    ] {
        assert!(found.contains(&expected), "{expected:?} in {found:?}");
    }
    let weekly = preview
        .conflicts
        .iter()
        .find(|c| c.code == RosterConflictCode::WeeklyHoursOverLegal)
        .unwrap();
    assert_eq!(weekly.law_article, Some(98));
    assert_eq!(weekly.minutes, Some(50 * 60));
    assert_eq!(weekly.limit_minutes, Some(LEGAL_WEEKLY_MINUTES));
    assert!(
        preview
            .conflicts
            .iter()
            .filter(|c| c.blocking)
            .all(|c| c.employee_id == w.a),
        "only the weekly hours are legal"
    );
    let overlap = found
        .iter()
        .position(|c| c.2 == RosterConflictCode::OverlappingShifts)
        .unwrap();
    assert_eq!(preview.conflicts[overlap].minutes, Some(60));

    // The legal conflict refuses the whole publish and names the article; nothing is published.
    let refused = attendance::roster::publish(&module, &owner, &meta, &publish_input(None))
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Conflict);
    assert!(refused.message.contains("Art. 98"), "{}", refused.message);
    assert_eq!(refused.details.len(), 1);
    assert_eq!(refused.details[0].field, w.a.to_string());
    assert_eq!(refused.details[0].code, "WEEKLY_HOURS_OVER_LEGAL_20261213");
    let still = attendance::roster::preview(&module, &owner, &scope)
        .await
        .unwrap();
    assert_eq!(still.changes.len(), 4, "every draft is still a draft");

    // An exception needs both the switch and a reason.
    let mut no_reason = publish_input(None);
    no_reason.accept_legal_conflicts = Some(true);
    let refused = attendance::roster::publish(&module, &owner, &meta, &no_reason)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::ValidationFailed);
    let mut reason_only = publish_input(None);
    reason_only.legal_exception_reason = Some("Ministry approval".into());
    let refused = attendance::roster::publish(&module, &owner, &meta, &reason_only)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::ValidationFailed);

    // Warnings alone never block.
    let warned =
        attendance::roster::publish(&module, &owner, &meta, &publish_input(Some(vec![w.b, w.c])))
            .await
            .unwrap();
    assert_eq!(warned.published, 3);

    // An approved exception publishes the legal conflict and is audited with it.
    let mut accepted = publish_input(Some(vec![w.a]));
    accepted.accept_legal_conflicts = Some(true);
    accepted.legal_exception_reason =
        Some("Shift work averaged over three weeks (Art. 100)".into());
    let done = attendance::roster::publish(&module, &owner, &meta, &accepted)
        .await
        .unwrap();
    assert_eq!(done.published, 1);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let audits: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT after_data FROM audit_events WHERE tenant_id = $1 AND action = 'time.roster.publish' \
         ORDER BY occurred_at",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(audits.len(), 2);
    assert_eq!(audits[0]["legal_conflicts"], serde_json::json!([]));
    assert!(audits[0]["legal_exception_reason"].is_null());
    assert_eq!(
        audits[1]["legal_conflicts"][0]["code"],
        "WEEKLY_HOURS_OVER_LEGAL"
    );
    assert_eq!(audits[1]["legal_conflicts"][0]["law_article"], 98);
    assert_eq!(
        audits[1]["legal_exception_reason"],
        "Shift work averaged over three weeks (Art. 100)"
    );
    w.db.drop_database().await;
}

fn scope_of(employee: Uuid, from: u32, to: u32) -> RosterScopeInput {
    RosterScopeInput {
        from: civil(from),
        to: civil(to),
        legal_entity_id: None,
        org_unit_id: None,
        shift_id: None,
        employee_ids: Some(vec![employee]),
        work_location_id: None,
        unassigned: None,
    }
}

fn weekly_blocks(conflicts: &[attendance::roster_check::RosterConflict]) -> bool {
    conflicts
        .iter()
        .any(|c| c.code == RosterConflictCode::WeeklyHoursOverLegal && c.blocking)
}

/// q730-1: a shift planned on approved leave or on a public holiday is not worked; it never makes
/// a lawful week look over Art. 98.
#[tokio::test]
async fn leave_and_holidays_are_not_counted_in_the_weekly_hours() {
    let w = world().await;
    let meta = RequestMeta::default();
    let plain = module(
        &w,
        TestCalendar {
            leave: Vec::new(),
            holidays: BTreeSet::new(),
        },
    );
    // 06:00-17:00, Sunday to Thursday: 55 h. One day off the week leaves 44 h.
    let long = attendance::patterns::create(
        &plain,
        &caller(&w.owner),
        &meta,
        &pattern("Long", "06:00", "17:00"),
    )
    .await
    .unwrap();
    attendance::roster::create_changes(
        &plain,
        &caller(&w.owner),
        &meta,
        &change(w.a, Some(long.id), 13, None),
    )
    .await
    .unwrap();
    let scope = scope_of(w.a, 13, 19);
    let control = attendance::roster::preview(&plain, &caller(&w.owner), &scope)
        .await
        .unwrap();
    assert!(
        control.blocked && weekly_blocks(&control.conflicts),
        "55 h blocks"
    );
    let on_leave = module(
        &w,
        TestCalendar {
            leave: vec![leave_on(w.a, 15)],
            holidays: BTreeSet::new(),
        },
    );
    let preview = attendance::roster::preview(&on_leave, &caller(&w.owner), &scope)
        .await
        .unwrap();
    assert!(!preview.blocked, "{:?}", preview.conflicts);
    assert!(
        preview
            .conflicts
            .iter()
            .any(|c| c.code == RosterConflictCode::ShiftOnLeave && c.date == civil(15))
    );
    let on_holiday = module(
        &w,
        TestCalendar {
            leave: Vec::new(),
            holidays: BTreeSet::from([ymd(16)]),
        },
    );
    let preview = attendance::roster::preview(&on_holiday, &caller(&w.owner), &scope)
        .await
        .unwrap();
    assert!(!preview.blocked, "{:?}", preview.conflicts);
    let input = publish_input(Some(vec![w.a]));
    let done = attendance::roster::publish(&on_holiday, &caller(&w.owner), &meta, &input)
        .await
        .unwrap();
    assert_eq!(
        done.published, 1,
        "a lawful week publishes without an exception"
    );
    w.db.drop_database().await;
}

/// q730-2: only the drafts being published are judged; a draft outside the publish range stays a
/// draft for the check (the published schedule applies on its days).
#[tokio::test]
async fn drafts_outside_the_publish_are_not_judged_as_published() {
    let w = world().await;
    let meta = RequestMeta::default();
    let module = module(
        &w,
        TestCalendar {
            leave: Vec::new(),
            holidays: BTreeSet::new(),
        },
    );
    let owner = caller(&w.owner);
    // Published: 08:00-17:00, Sunday to Thursday (45 h).
    let nine =
        attendance::patterns::create(&module, &owner, &meta, &pattern("Nine", "08:00", "17:00"))
            .await
            .unwrap();
    attendance::roster::create_changes(
        &module,
        &owner,
        &meta,
        &change(w.a, Some(nine.id), 13, None),
    )
    .await
    .unwrap();
    attendance::roster::publish(&module, &owner, &meta, &publish_input(Some(vec![w.a])))
        .await
        .unwrap();
    // Drafts of 10 h days: Sun 13 - Mon 14 (inside the publish) and Wed 16 - Thu 17 (outside).
    let long =
        attendance::patterns::create(&module, &owner, &meta, &pattern("Long", "07:00", "17:00"))
            .await
            .unwrap();
    for (from, to) in [(13, 14), (16, 17)] {
        attendance::roster::create_changes(
            &module,
            &owner,
            &meta,
            &change(w.a, Some(long.id), from, Some(to)),
        )
        .await
        .unwrap();
    }
    // Publishing Sun 13 - Tue 15: 10 + 10 + 9 + 9 + 9 = 47 h, lawful.
    let first = scope_of(w.a, 13, 15);
    let preview = attendance::roster::preview(&module, &owner, &first)
        .await
        .unwrap();
    assert_eq!(preview.changes.len(), 1);
    assert!(
        !weekly_blocks(&preview.conflicts),
        "{:?}",
        preview.conflicts
    );
    let mut input = publish_input(Some(vec![w.a]));
    input.to = civil(15);
    let done = attendance::roster::publish(&module, &owner, &meta, &input)
        .await
        .unwrap();
    assert_eq!(done.published, 1);
    // Publishing the other draft too makes the week 49 h: now it is judged, and it blocks.
    let rest = attendance::roster::preview(&module, &owner, &scope_of(w.a, 13, 19))
        .await
        .unwrap();
    assert_eq!(rest.changes.len(), 1);
    let weekly = rest
        .conflicts
        .iter()
        .find(|c| c.code == RosterConflictCode::WeeklyHoursOverLegal)
        .unwrap();
    assert!(weekly.blocking);
    assert_eq!(weekly.minutes, Some(49 * 60));
    w.db.drop_database().await;
}

fn scope_all() -> RosterScopeInput {
    RosterScopeInput {
        from: civil(13),
        to: civil(19),
        legal_entity_id: None,
        org_unit_id: None,
        shift_id: None,
        employee_ids: None,
        work_location_id: None,
        unassigned: None,
    }
}

/// The employees (by id) whose drafts a preview of `scope` lists; `None` for org-unit drafts.
async fn drafted(module: &Attendance, w: &World, scope: &RosterScopeInput) -> Vec<Option<Uuid>> {
    let mut who: Vec<Option<Uuid>> = attendance::roster::preview(module, &caller(&w.owner), scope)
        .await
        .unwrap()
        .changes
        .iter()
        .map(|c| c.employee_id)
        .collect();
    who.sort();
    who
}

async fn export_of(
    module: &Attendance,
    w: &World,
    filter: RosterFilter,
) -> attendance::roster::RosterExport {
    attendance::roster::export(
        module,
        &caller(&w.owner),
        &RequestMeta::default(),
        civil(13),
        civil(19),
        &filter,
    )
    .await
    .unwrap()
}

fn export_codes(content: &str) -> BTreeSet<String> {
    content
        .lines()
        .skip(1)
        .filter_map(|line| line.split(',').next())
        .map(str::to_owned)
        .collect()
}

/// u737-9: publish, discard and export take the roster's work-location and unassigned filters,
/// with the roster read's meaning. Without them, the whole scope as before.
#[tokio::test]
async fn publish_discard_and_export_follow_the_view_filters() {
    let w = world().await;
    let meta = RequestMeta::default();
    // No company default: only what is published here is a schedule.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE time_shifts SET is_default = false WHERE tenant_id = $1")
        .bind(w.tenant.tenant_id.as_uuid())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let module = module(
        &w,
        TestCalendar {
            leave: Vec::new(),
            holidays: BTreeSet::new(),
        },
    );
    let owner = caller(&w.owner);
    let office =
        attendance::patterns::create(&module, &owner, &meta, &pattern("Office", "08:00", "16:00"))
            .await
            .unwrap();
    let late =
        attendance::patterns::create(&module, &owner, &meta, &pattern("Late", "10:00", "18:00"))
            .await
            .unwrap();
    // Published: A1 and C1 (the place) work Office; B1 has no schedule (unassigned).
    for person in [w.a, w.c] {
        attendance::roster::create_changes(
            &module,
            &owner,
            &meta,
            &change(person, Some(office.id), 13, None),
        )
        .await
        .unwrap();
    }
    attendance::roster::publish(&module, &owner, &meta, &publish_input(None))
        .await
        .unwrap();

    // Export: the filters pick the rows, as in the roster read.
    let every = export_of(&module, &w, RosterFilter::default()).await;
    assert_eq!(
        export_codes(&every.content),
        BTreeSet::from(["A1".to_owned(), "B1".to_owned(), "C1".to_owned()])
    );
    assert_eq!(every.row_count, 21);
    let placed = export_of(
        &module,
        &w,
        RosterFilter {
            work_location_id: Some(w.place),
            ..RosterFilter::default()
        },
    )
    .await;
    assert_eq!(
        export_codes(&placed.content),
        BTreeSet::from(["A1".to_owned(), "C1".to_owned()])
    );
    assert_eq!(placed.row_count, 14);
    let unassigned = export_of(
        &module,
        &w,
        RosterFilter {
            unassigned: true,
            ..RosterFilter::default()
        },
    )
    .await;
    assert_eq!(
        export_codes(&unassigned.content),
        BTreeSet::from(["B1".to_owned()])
    );

    // Drafts for all three, and a standing one for the whole unit.
    for person in [w.a, w.b, w.c] {
        attendance::roster::create_changes(
            &module,
            &owner,
            &meta,
            &change(person, Some(late.id), 14, Some(15)),
        )
        .await
        .unwrap();
    }
    let mut unit_change = change(w.a, Some(late.id), 17, None);
    unit_change.employee_ids = None;
    unit_change.org_unit_id = Some(w.unit);
    attendance::roster::create_changes(&module, &owner, &meta, &unit_change)
        .await
        .unwrap();
    let mut wanted = vec![None, Some(w.a), Some(w.b), Some(w.c)];
    wanted.sort();
    assert_eq!(
        drafted(&module, &w, &scope_all()).await,
        wanted,
        "no filter: all"
    );
    let mut at_place = scope_all();
    at_place.work_location_id = Some(w.place);
    let mut placed_drafts = vec![Some(w.a), Some(w.c)];
    placed_drafts.sort();
    assert_eq!(
        drafted(&module, &w, &at_place).await,
        placed_drafts,
        "the place: A1 and C1, never the unit's draft"
    );
    let mut without = scope_all();
    without.unassigned = Some(true);
    assert_eq!(drafted(&module, &w, &without).await, [Some(w.b)]);

    // Publish one location: only its drafts; the others stay drafts.
    let mut input = publish_input(None);
    input.work_location_id = Some(w.place);
    let done = attendance::roster::publish(&module, &owner, &meta, &input)
        .await
        .unwrap();
    assert_eq!(done.published, 2);
    let mut left = vec![None, Some(w.b)];
    left.sort();
    assert_eq!(drafted(&module, &w, &scope_all()).await, left);

    // Discard the unassigned: only B1's draft; the unit's draft stays.
    let gone = attendance::roster::discard(&module, &owner, &meta, &without)
        .await
        .unwrap();
    assert_eq!(gone.discarded, 1);
    assert_eq!(drafted(&module, &w, &scope_all()).await, [None]);

    // Without the filters: the whole scope, as before.
    attendance::roster::create_changes(
        &module,
        &owner,
        &meta,
        &change(w.b, Some(late.id), 16, Some(16)),
    )
    .await
    .unwrap();
    let gone = attendance::roster::discard(&module, &owner, &meta, &scope_all())
        .await
        .unwrap();
    assert_eq!(gone.discarded, 2);
    assert!(drafted(&module, &w, &scope_all()).await.is_empty());
    w.db.drop_database().await;
}
