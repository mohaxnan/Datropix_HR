//! T-0255 slice 1 against a real PostgreSQL (TestDb): a punch outside every punch window is kept, listed for
//! HR and used for a day only after HR accepts it; taking the acceptance back; who may do what; a confirmed
//! month; a pattern with a flexible start and a check-out window through the whole stack; the guards of
//! migration 0117. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod sheet_world;

use access::testing::{member_with_role, tenant_with_roles};
use access::{DefaultRole, Principal};
use attendance::compute::{DayStatus, PatternKind, PunchDirection};
use attendance::outside::{
    self, OutsidePunch, OutsidePunchAcceptInput, OutsidePunchFilter, OutsidePunchReason,
    OutsidePunchState,
};
use attendance::patterns::{self, PatternPeriodInput, WorkPatternInput};
use attendance::report::{self, AttendanceDay};
use attendance::sheet::{SheetDifferenceCause, SheetDifferenceStatus};
use audit::RequestMeta;
use chrono::{DateTime, Utc};
use kernel::{AppError, CivilDate, ErrorCode};
use uuid::Uuid;

use sheet_world::*;

fn civil(day: u32) -> CivilDate {
    CivilDate::from_naive(nov(day))
}

/// The outside punches shown on `from..=to` of November.
async fn listed(
    w: &World,
    who: &Principal,
    employee: Option<Uuid>,
    (from, to): (u32, u32),
    state: Option<OutsidePunchState>,
) -> Result<Vec<OutsidePunch>, AppError> {
    let filter = OutsidePunchFilter {
        employee_id: employee,
        from: civil(from),
        to: civil(to),
        state,
    };
    Ok(
        outside::list(&w.module, &caller(who), &filter, &page(200, None))
            .await?
            .items,
    )
}

async fn accept(
    w: &World,
    who: &Principal,
    punch: Uuid,
    day: Option<u32>,
) -> Result<OutsidePunch, AppError> {
    let input = OutsidePunchAcceptInput {
        work_date: day.map(civil),
    };
    outside::accept(
        &w.module,
        &caller(who),
        &RequestMeta::default(),
        punch,
        &input,
    )
    .await
}

async fn take_back(w: &World, who: &Principal, punch: Uuid) -> Result<(), AppError> {
    outside::unaccept(&w.module, &caller(who), &RequestMeta::default(), punch).await
}

/// One day of November, as HR reads it.
async fn day_of(w: &World, employee: Uuid, day: u32) -> AttendanceDay {
    report::employee_days(&w.module, &caller(&w.hr), employee, civil(day), civil(day))
        .await
        .unwrap()
        .days
        .remove(0)
}

/// One statement of the company as the owner of the tables (`$1` = the company).
async fn raw(w: &World, statement: &'static str) -> Result<u64, sqlx::Error> {
    let tenant = w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.migrator().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let done = sqlx::query(statement)
        .bind(tenant)
        .execute(&mut *tx)
        .await?;
    tx.commit().await.unwrap();
    Ok(done.rows_affected())
}

async fn punch_id(w: &World, employee: Uuid, at: DateTime<Utc>) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let id = sqlx::query_scalar(
        "SELECT id FROM time_punches WHERE tenant_id = $1 AND employee_id = $2 AND punched_at = $3",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(at)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

fn refused_with(error: &AppError, code: ErrorCode, field: &str, detail: &str) {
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

const ACCEPTED_AUDITS: &str = "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action = 'time.punch.accept_outside'";
const TAKEN_BACK_AUDITS: &str = "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action = 'time.punch.unaccept_outside'";
const ACCEPTANCES: &str = "SELECT count(*) FROM time_punch_acceptances WHERE tenant_id = $1";

/// STAFF came at 08:00 on Tuesday the 3rd and has no check-out. The day's window is 04:00 to 01:00 of the 4th,
/// and the 4th opens at 04:00: a punch at 02:30 of the 4th is in no window.
#[tokio::test]
async fn an_outside_punch_is_kept_listed_and_used_only_after_hr_accepts_it() {
    let w = world().await;
    let late_out = instant(4, 2, 30);
    manual_punch(&w, w.staff_employee, PunchDirection::Out, late_out).await;
    let punch = punch_id(&w, w.staff_employee, late_out).await;

    // Kept and flagged, shown on its own date; the day before can take it.
    let found = listed(&w, &w.hr, Some(w.staff_employee), (4, 4), None)
        .await
        .unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    let open = &found[0];
    assert_eq!(
        (open.punch_id, open.employee_id, open.direction),
        (punch, w.staff_employee, PunchDirection::Out)
    );
    assert_eq!(open.punched_at.as_datetime(), late_out);
    assert_eq!(
        (open.reason, open.state, open.work_date),
        (
            Some(OutsidePunchReason::OutsideDay),
            OutsidePunchState::Open,
            civil(4)
        )
    );
    assert_eq!(open.accept_for, vec![civil(3), civil(4)]);
    assert_eq!(
        (open.accepted_at, open.accepted_by_membership_id),
        (None, None)
    );
    // Not shown on another day, and no punch inside a window is listed.
    assert!(
        listed(&w, &w.hr, Some(w.staff_employee), (1, 3), None)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        listed(&w, &w.hr, None, (1, 30), None).await.unwrap().len(),
        1,
        "the whole company has this one"
    );
    // Not used: the 3rd still has no check-out, the 4th is as it was.
    let third = day_of(&w, w.staff_employee, 3).await;
    assert!(third.missing_punch && third.check_out.is_none());
    let fourth = day_of(&w, w.staff_employee, 4).await;

    // Who may accept. An employee holds no `time.punch.manage`; another company never learns the id exists.
    let error = accept(&w, &w.staff, punch, Some(3)).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    for id in [punch, Uuid::now_v7()] {
        let error = accept(&w, &stranger, id, Some(3)).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound);
        assert!(error.details.is_empty(), "{error:?}");
        let error = take_back(&w, &stranger, id).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound);
    }
    let error = accept(&w, &w.hr, Uuid::now_v7(), None).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    // Only its own date or the day before.
    for day in [2, 5] {
        let error = accept(&w, &w.hr, punch, Some(day)).await.unwrap_err();
        refused_with(
            &error,
            ErrorCode::ValidationFailed,
            "work_date",
            "NOT_A_DAY_OF_THE_PUNCH",
        );
    }
    // A punch inside a window has nothing to accept.
    let inside = punch_id(&w, w.staff_employee, instant(4, 8, 0)).await;
    let error = accept(&w, &w.hr, inside, None).await.unwrap_err();
    refused_with(&error, ErrorCode::Conflict, "punch_id", "INSIDE_WINDOW");
    assert_eq!(count(&w, ACCEPTANCES).await, 0);
    assert_eq!(count(&w, ACCEPTED_AUDITS).await, 0);

    // Accepted for the 3rd: that day has its check-out, the 4th does not change.
    let accepted = accept(&w, &w.hr, punch, Some(3)).await.unwrap();
    assert_eq!(
        (accepted.state, accepted.work_date, accepted.reason),
        (
            OutsidePunchState::Accepted,
            civil(3),
            Some(OutsidePunchReason::OutsideDay)
        )
    );
    assert_eq!(accepted.accepted_by_membership_id, Some(w.hr.membership_id));
    assert!(accepted.accepted_at.is_some());
    let third = day_of(&w, w.staff_employee, 3).await;
    assert_eq!(third.status, DayStatus::Present);
    assert!(!third.missing_punch);
    assert_eq!(third.check_out.map(|at| at.as_datetime()), Some(late_out));
    assert_eq!(day_of(&w, w.staff_employee, 4).await, fourth);
    // Listed on the day it counts for, as accepted.
    let on_third = listed(
        &w,
        &w.hr,
        Some(w.staff_employee),
        (3, 3),
        Some(OutsidePunchState::Accepted),
    )
    .await
    .unwrap();
    assert_eq!(on_third, vec![accepted.clone()]);
    assert!(
        listed(&w, &w.hr, None, (1, 30), Some(OutsidePunchState::Open))
            .await
            .unwrap()
            .is_empty()
    );
    // Once.
    for day in [3, 4] {
        let error = accept(&w, &w.owner, punch, Some(day)).await.unwrap_err();
        refused_with(&error, ErrorCode::Conflict, "punch_id", "ALREADY_ACCEPTED");
    }
    assert_eq!(count(&w, ACCEPTANCES).await, 1);
    assert_eq!(count(&w, ACCEPTED_AUDITS).await, 1);

    // Taken back: the punch waits again and the 3rd is open again.
    let error = take_back(&w, &w.staff, punch).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    take_back(&w, &w.hr, punch).await.unwrap();
    let third = day_of(&w, w.staff_employee, 3).await;
    assert!(third.missing_punch && third.check_out.is_none());
    let again = listed(&w, &w.hr, Some(w.staff_employee), (1, 30), None)
        .await
        .unwrap();
    assert_eq!(again, found);
    let error = take_back(&w, &w.hr, punch).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    assert_eq!(count(&w, ACCEPTANCES).await, 0);
    assert_eq!(count(&w, TAKEN_BACK_AUDITS).await, 1);
    // The audit entry holds ids, the instant and the day: no text of a person.
    let entity: Uuid = {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let id = sqlx::query_scalar(
            "SELECT entity_id FROM audit_events WHERE tenant_id = $1 AND action = 'time.punch.accept_outside'",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    };
    assert_eq!(entity, punch);
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_list_follows_the_reader_and_is_paged() {
    let w = world().await;
    // Three people punched in the night between the 3rd and the 4th.
    for (employee, minute) in [(w.staff_employee, 30), (w.boss, 40), (w.elsewhere, 50)] {
        manual_punch(&w, employee, PunchDirection::Out, instant(4, 2, minute)).await;
    }
    let company = listed(&w, &w.hr, None, (4, 4), None).await.unwrap();
    let who: Vec<Uuid> = company.iter().map(|item| item.employee_id).collect();
    assert_eq!(
        who,
        vec![w.staff_employee, w.boss, w.elsewhere],
        "oldest first"
    );
    // A manager reads his team; an employee himself; nobody a person out of his reach.
    let team = listed(&w, &w.manager, None, (4, 4), None).await.unwrap();
    assert_eq!(team.len(), 1);
    assert_eq!(team[0].employee_id, w.staff_employee);
    let own = listed(&w, &w.staff, None, (4, 4), None).await.unwrap();
    assert_eq!(own, team);
    let error = listed(&w, &w.staff, Some(w.boss), (4, 4), None)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let error = listed(&w, &w.hr, Some(Uuid::now_v7()), (4, 4), None)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);

    // One at a time.
    let filter = OutsidePunchFilter {
        employee_id: None,
        from: civil(1),
        to: civil(30),
        state: None,
    };
    let mut cursor = None;
    let mut paged = Vec::new();
    for _ in 0..3 {
        let one = outside::list(&w.module, &caller(&w.hr), &filter, &page(1, cursor.take()))
            .await
            .unwrap();
        assert_eq!(one.items.len(), 1);
        paged.extend(one.items);
        cursor = one.page.next_cursor().map(str::to_owned);
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(paged, company);
    assert!(cursor.is_none(), "the third page is the last");

    // The range is checked before anything is read.
    let error = listed(&w, &w.hr, None, (5, 4), None).await.unwrap_err();
    refused_with(&error, ErrorCode::ValidationFailed, "to", "BEFORE_FROM");
    let long = OutsidePunchFilter {
        from: CivilDate::from_ymd(2026, 10, 1).unwrap(),
        ..filter
    };
    let error = outside::list(&w.module, &caller(&w.hr), &long, &page(50, None))
        .await
        .unwrap_err();
    refused_with(&error, ErrorCode::ValidationFailed, "to", "RANGE_TOO_LONG");
    let error = outside::list(
        &w.module,
        &caller(&w.hr),
        &filter,
        &page(50, Some("nonsense".into())),
    )
    .await
    .unwrap_err();
    refused_with(
        &error,
        ErrorCode::ValidationFailed,
        "cursor",
        "INVALID_VALUE",
    );
    w.db.drop_database().await;
}

/// With a check-in cut-off (10:00) and a check-out opening (15:00), a punch between them belongs to neither.
#[tokio::test]
async fn a_punch_between_the_two_windows_waits_for_hr() {
    let w = world().await;
    raw(
        &w,
        "UPDATE time_shifts SET check_in_closes_after = 120, check_out_opens_before = 120 \
         WHERE tenant_id = $1 AND code = 'DAY'",
    )
    .await
    .unwrap();
    // STAFF has only a check-in on the 3rd; a check-out at noon is between the windows.
    let noon = instant(3, 12, 0);
    manual_punch(&w, w.staff_employee, PunchDirection::Out, noon).await;
    let punch = punch_id(&w, w.staff_employee, noon).await;
    let found = listed(&w, &w.hr, Some(w.staff_employee), (1, 30), None)
        .await
        .unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(
        (found[0].punch_id, found[0].reason, found[0].work_date),
        (punch, Some(OutsidePunchReason::BetweenWindows), civil(3))
    );
    assert_eq!(found[0].accept_for, vec![civil(2), civil(3)]);
    let third = day_of(&w, w.staff_employee, 3).await;
    assert!(third.missing_punch && third.check_out.is_none(), "not used");
    // The edges of the gap are inside a window: 10:00 closes the check-in, 15:00 opens the check-out.
    for (hour, employee) in [(10, w.boss), (15, w.hr_employee)] {
        manual_punch(&w, employee, PunchDirection::Out, instant(3, hour, 0)).await;
    }
    assert_eq!(
        listed(&w, &w.hr, None, (1, 30), None).await.unwrap().len(),
        1
    );

    // Accepted without naming a day: the day it is shown on.
    let accepted = accept(&w, &w.hr, punch, None).await.unwrap();
    assert_eq!(accepted.work_date, civil(3));
    let third = day_of(&w, w.staff_employee, 3).await;
    assert!(!third.missing_punch);
    assert_eq!(third.check_out.map(|at| at.as_datetime()), Some(noon));
    assert_eq!(third.early_leave_minutes, 300);

    // q877-2: a wider window clears the flag by itself, but the accepted punch stays listed (no reason any
    // more), so HR can find it and take it back. The day is as before.
    raw(
        &w,
        "UPDATE time_shifts SET check_out_opens_before = NULL WHERE tenant_id = $1 AND code = 'DAY'",
    )
    .await
    .unwrap();
    let kept = listed(&w, &w.hr, None, (1, 30), None).await.unwrap();
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(
        (
            kept[0].punch_id,
            kept[0].reason,
            kept[0].state,
            kept[0].work_date
        ),
        (punch, None, OutsidePunchState::Accepted, civil(3))
    );
    assert!(
        listed(&w, &w.hr, None, (1, 30), Some(OutsidePunchState::Open))
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(day_of(&w, w.staff_employee, 3).await, third);
    // Taken back: gone from the list, and the day's own window has the punch now.
    take_back(&w, &w.hr, punch).await.unwrap();
    assert!(
        listed(&w, &w.hr, None, (1, 30), None)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(day_of(&w, w.staff_employee, 3).await, third);
    w.db.drop_database().await;
}

/// The review of #877: an approved short absence moves the two windows with it. Check-in until 10:00,
/// check-out from 15:00 (the DAY shift 08:00-17:00 with 120 / 120).
#[tokio::test]
async fn an_approved_absence_moves_the_windows_for_the_day_and_for_the_list() {
    let w = world().await;
    raw(
        &w,
        "UPDATE time_shifts SET check_in_closes_after = 120, check_out_opens_before = 120 \
         WHERE tenant_id = $1 AND code = 'DAY'",
    )
    .await
    .unwrap();
    let everyday: Vec<u32> = (1..=30).collect();
    let employee = hire(&w, "AWAY1", w.entity, &everyday).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    // Sunday the 1st: away 08:00-13:00, back at 13:00. Monday the 2nd: away 13:00-17:00, left at 13:00.
    // Tuesday the 3rd: the same punches as Sunday without an absence.
    punch(
        &mut tx,
        employee,
        PunchDirection::In,
        vec![instant(1, 13, 0), instant(2, 8, 0), instant(3, 13, 0)],
    )
    .await;
    punch(
        &mut tx,
        employee,
        PunchDirection::Out,
        vec![instant(1, 17, 0), instant(2, 13, 0), instant(3, 17, 0)],
    )
    .await;
    tx.commit().await.unwrap();
    // Approved as the worker leaves them: 08:00-13:00 of the 1st and 13:00-17:00 of the 2nd, Saudi time.
    raw(
        &w,
        "INSERT INTO time_short_absences (tenant_id, employee_id, work_date, starts_at, ends_at, minutes, \
         month_minutes, reason, status, decided_at) \
         SELECT e.tenant_id, e.id, t.day, t.starts, t.ends, t.minutes, t.minutes, 'Synthetic reason text', \
                'APPROVED', now() \
         FROM employees e, (VALUES \
             (DATE '2026-11-01', TIMESTAMPTZ '2026-11-01 05:00Z', TIMESTAMPTZ '2026-11-01 10:00Z', 300), \
             (DATE '2026-11-02', TIMESTAMPTZ '2026-11-02 10:00Z', TIMESTAMPTZ '2026-11-02 14:00Z', 240) \
         ) AS t (day, starts, ends, minutes) \
         WHERE e.tenant_id = $1 AND e.employee_code = 'AWAY1'",
    )
    .await
    .unwrap();

    // Only the punch of the day without an absence is between the windows.
    let found = listed(&w, &w.hr, Some(employee), (1, 30), None)
        .await
        .unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].punched_at.as_datetime(), instant(3, 13, 0));
    assert_eq!(found[0].reason, Some(OutsidePunchReason::BetweenWindows));
    // And the two punches at the edge of an absence have nothing to accept.
    for at in [instant(1, 13, 0), instant(2, 13, 0)] {
        let id = punch_id(&w, employee, at).await;
        let error = accept(&w, &w.hr, id, None).await.unwrap_err();
        refused_with(&error, ErrorCode::Conflict, "punch_id", "INSIDE_WINDOW");
    }
    // The sheet judges the days with the absence: both punches are used, nothing is missing.
    let computed = {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let employees = people::directory::employees_employed_between(&mut tx, nov(1), nov(3))
            .await
            .unwrap();
        let one: Vec<_> = employees.into_iter().filter(|e| e.id == employee).collect();
        let mut days = report::compute(&w.module, &mut tx, &one, nov(1), nov(3))
            .await
            .unwrap();
        tx.commit().await.unwrap();
        days.remove(&employee).unwrap()
    };
    let figures: Vec<_> = computed
        .iter()
        .map(|day| {
            let judged = day.settled();
            (
                judged.missing_punch,
                judged.worked_minutes,
                judged.late_minutes,
                judged.early_leave_minutes,
            )
        })
        .collect();
    assert_eq!(
        figures,
        vec![
            (false, 240, 0, 0),
            (false, 300, 0, 0),
            // No absence: the 13:00 punch waits for HR, the day has a check-out only.
            (true, 0, 0, 0),
        ]
    );

    // The running day reads the same windows. Sunday the 1st at 13:30: back from the approved absence at 13:00,
    // after the check-in cut-off of the clock (10:00): 13:00 is his check-in.
    w.clock.set(instant(1, 13, 30));
    let now = attendance::now::of_employee(&w.module, &caller(&w.hr), employee)
        .await
        .unwrap();
    assert_eq!(
        now.check_in.map(|at| at.as_datetime()),
        Some(instant(1, 13, 0))
    );
    // Tuesday the 3rd at 13:30, no absence: the 13:00 punch is between the windows and is not his check-in.
    w.clock.set(instant(3, 13, 30));
    let now = attendance::now::of_employee(&w.module, &caller(&w.hr), employee)
        .await
        .unwrap();
    assert_eq!(now.check_in, None);
    w.db.drop_database().await;
}

/// d877-1: a take-back whose DELETE finds no row answers 404 and writes no audit entry. Made certain: another
/// transaction deletes the acceptance and stays open, so the take-back reads the row, waits on it, and after the
/// other commit deletes nothing.
#[tokio::test]
async fn a_take_back_that_deletes_nothing_is_not_found_and_not_audited() {
    let w = world().await;
    let late_out = instant(4, 2, 30);
    manual_punch(&w, w.staff_employee, PunchDirection::Out, late_out).await;
    let punch = punch_id(&w, w.staff_employee, late_out).await;
    accept(&w, &w.hr, punch, Some(3)).await.unwrap();

    let tenant = w.tenant.tenant_id.as_uuid();
    let mut first = w.db.migrator().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant.to_string())
        .execute(&mut *first)
        .await
        .unwrap();
    let gone =
        sqlx::query("DELETE FROM time_punch_acceptances WHERE tenant_id = $1 AND punch_id = $2")
            .bind(tenant)
            .bind(punch)
            .execute(&mut *first)
            .await
            .unwrap();
    assert_eq!(gone.rows_affected(), 1);

    let mut second = Box::pin(take_back(&w, &w.hr, punch));
    let early = tokio::time::timeout(std::time::Duration::from_millis(700), &mut second).await;
    assert!(
        early.is_err(),
        "it read the acceptance and waits for the row"
    );
    first.commit().await.unwrap();
    let error = second.await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    assert_eq!(count(&w, ACCEPTANCES).await, 0);
    assert_eq!(
        count(&w, TAKEN_BACK_AUDITS).await,
        0,
        "nothing was taken back by this call"
    );
    w.db.drop_database().await;
}

/// q877-1 through the stored pattern: a night shift 22:00-06:00 (check-in until 00:00, check-out from 04:00).
/// A check-out at 02:00 of Friday belongs to Thursday's shift and is between its windows: it is listed for
/// Thursday and accepted for it, although Friday is a rest day whose calendar-day window has it (the review's case).
#[tokio::test]
async fn a_night_shift_punch_between_the_windows_is_accepted_for_the_day_of_its_shift() {
    let w = world().await;
    raw(
        &w,
        "UPDATE time_shifts SET start_time = '22:00', end_time = '06:00', check_in_closes_after = 120, \
         check_out_opens_before = 120 WHERE tenant_id = $1 AND code = 'DAY'",
    )
    .await
    .unwrap();
    raw(
        &w,
        "UPDATE time_shift_periods SET start_time = '22:00', end_time = '06:00', ends_next_day = true \
         WHERE tenant_id = $1",
    )
    .await
    .unwrap();
    let everyday: Vec<u32> = (1..=30).collect();
    let employee = hire(&w, "NIGHT1", w.entity, &everyday).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    punch(
        &mut tx,
        employee,
        PunchDirection::In,
        vec![instant(5, 22, 0)],
    )
    .await;
    punch(
        &mut tx,
        employee,
        PunchDirection::Out,
        vec![instant(6, 2, 0)],
    )
    .await;
    tx.commit().await.unwrap();
    let out = punch_id(&w, employee, instant(6, 2, 0)).await;
    // Friday the 6th is a published rest day of the roster: such a day has no pattern, so its punch window is
    // its calendar day, and 02:00 is inside it. The shift's day still asks for the punch.
    raw(
        &w,
        "INSERT INTO time_shift_assignments (tenant_id, employee_id, effective_from, effective_to, kind, status, \
         rest_day) SELECT tenant_id, id, DATE '2026-11-06', DATE '2026-11-06', 'TEMPORARY', 'PUBLISHED', true \
         FROM employees WHERE tenant_id = $1 AND employee_code = 'NIGHT1'",
    )
    .await
    .unwrap();

    let found = listed(&w, &w.hr, Some(employee), (1, 30), None)
        .await
        .unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(
        (found[0].punch_id, found[0].reason, found[0].work_date),
        (out, Some(OutsidePunchReason::BetweenWindows), civil(5))
    );
    assert_eq!(found[0].accept_for, vec![civil(5), civil(6)]);
    let thursday = day_of(&w, employee, 5).await;
    assert!(thursday.missing_punch && thursday.check_out.is_none());

    let accepted = accept(&w, &w.hr, out, None).await.unwrap();
    assert_eq!(accepted.work_date, civil(5));
    let thursday = day_of(&w, employee, 5).await;
    assert!(!thursday.missing_punch);
    assert_eq!(
        thursday.check_out.map(|at| at.as_datetime()),
        Some(instant(6, 2, 0))
    );
    assert_eq!(thursday.worked_minutes, 240);
    w.db.drop_database().await;
}

/// The card: accepting a punch for a day of a confirmed month behaves like every other fact that changes
/// after the confirmation: the confirmed numbers stay and the day becomes ONE difference.
#[tokio::test]
async fn accepting_for_a_day_of_a_confirmed_month_is_a_difference() {
    let w = world().await;
    settle(&w).await;
    confirm(&w, &w.hr).await.unwrap();
    let totals = person(&w, &w.owner, w.staff_employee).await.totals;
    let late_out = instant(4, 2, 30);
    manual_punch(&w, w.staff_employee, PunchDirection::Out, late_out).await;
    let punch = punch_id(&w, w.staff_employee, late_out).await;
    assert!(
        waiting(&w).await.is_empty(),
        "kept, but no day uses it: nothing changed"
    );

    accept(&w, &w.hr, punch, Some(3)).await.unwrap();
    let found = waiting(&w).await;
    assert_eq!(found.len(), 1, "{found:?}");
    let difference = &found[0];
    assert_eq!(difference.work_date, civil(3));
    assert_eq!(difference.employee.id, w.staff_employee);
    assert_eq!(difference.cause, SheetDifferenceCause::Punch);
    assert!(difference.before.as_ref().unwrap().missing_punch);
    assert!(!difference.after.missing_punch);
    // The confirmed numbers stay.
    assert_eq!(header(&w, &w.hr).await.differences.since_confirmed, 1);
    assert_eq!(person(&w, &w.owner, w.staff_employee).await.totals, totals);

    // Taken back: the day is as it was confirmed, so nothing waits.
    take_back(&w, &w.hr, punch).await.unwrap();
    // The waiting difference is not deleted: `sheet::reconcile` closes it as VOID (the day pays the same again as
    // when it was confirmed), so exactly that one row is VOID and nothing can be added to a salary from it.
    assert!(waiting(&w).await.is_empty());
    let void = differences(&w, &w.owner, SheetDifferenceStatus::Void).await;
    assert_eq!(void.len(), 1, "{void:?}");
    assert_eq!((void[0].id, void[0].work_date), (difference.id, civil(3)));
    assert_eq!(person(&w, &w.owner, w.staff_employee).await.totals, totals);
    w.db.drop_database().await;
}

/// The card's cases through the stored pattern: flexible 07:00-09:00, 8 hours.
#[tokio::test]
async fn a_flexible_start_is_read_from_the_stored_pattern() {
    let w = world().await;
    raw(
        &w,
        "UPDATE time_shifts SET start_time = '07:00', end_time = '15:00', flexible_start_minutes = 120, \
         late_grace_minutes = 0, early_leave_grace_minutes = 0 WHERE tenant_id = $1 AND code = 'DAY'",
    )
    .await
    .unwrap();
    raw(
        &w,
        "UPDATE time_shift_periods SET start_time = '07:00', end_time = '15:00' WHERE tenant_id = $1",
    )
    .await
    .unwrap();
    let everyday: Vec<u32> = (1..=30).collect();
    let employee = hire(&w, "FLEX1", w.entity, &everyday).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    punch(
        &mut tx,
        employee,
        PunchDirection::In,
        vec![instant(1, 8, 30), instant(2, 8, 30), instant(3, 9, 10)],
    )
    .await;
    punch(
        &mut tx,
        employee,
        PunchDirection::Out,
        vec![instant(1, 16, 30), instant(2, 16, 0), instant(3, 17, 0)],
    )
    .await;
    tx.commit().await.unwrap();
    // (day, late, left early, worked): in 08:30 / out 16:30 = nothing; out 16:00 = 30 minutes short of the moved
    // end; in 09:10 = 10 minutes after the latest start, and the end moves by the two flexible hours only.
    for (day, late, early, worked) in [(1, 0, 0, 480), (2, 0, 30, 450), (3, 10, 0, 470)] {
        let result = day_of(&w, employee, day).await;
        assert_eq!(result.status, DayStatus::Present, "day {day}");
        assert_eq!(
            (
                result.late_minutes,
                result.early_leave_minutes,
                result.worked_minutes,
                result.short_minutes,
                result.missing_punch
            ),
            (late, early, worked, Some(0), false),
            "day {day}"
        );
    }
    w.db.drop_database().await;
}

fn pattern_input(periods: Vec<PatternPeriodInput>) -> WorkPatternInput {
    WorkPatternInput {
        name_ar: "دوام مرن".into(),
        name_en: "Flexible day".into(),
        kind: PatternKind::Fixed,
        color: None,
        note: None,
        work_days: None,
        periods: Some(periods),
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

fn period(weekday: u8, start: &str, end: &str) -> PatternPeriodInput {
    PatternPeriodInput {
        weekday,
        start_time: start.into(),
        end_time: end.into(),
        unpaid_break_minutes: None,
    }
}

#[tokio::test]
async fn a_pattern_keeps_its_flexible_start_and_check_out_opening() {
    let w = world().await;
    let meta = RequestMeta::default();
    let owner = caller(&w.owner);
    let week = || -> Vec<PatternPeriodInput> {
        [7, 1, 2, 3, 4]
            .into_iter()
            .map(|day| period(day, "07:00", "15:00"))
            .collect()
    };
    // Left out: a fixed start and no opening, as every pattern before.
    let plain = patterns::create(&w.module, &owner, &meta, &pattern_input(week()))
        .await
        .unwrap();
    assert_eq!(
        (plain.flexible_start_minutes, plain.check_out_opens_before),
        (0, None)
    );

    let mut input = pattern_input(week());
    input.name_en = "Flexible day two".into();
    input.flexible_start_minutes = Some(120);
    input.check_out_opens_before = Some(60);
    let created = patterns::create(&w.module, &owner, &meta, &input)
        .await
        .unwrap();
    assert_eq!(
        (
            created.flexible_start_minutes,
            created.check_out_opens_before
        ),
        (120, Some(60))
    );
    let read = patterns::get(&w.module, &owner, created.id).await.unwrap();
    assert_eq!(
        (read.flexible_start_minutes, read.check_out_opens_before),
        (120, Some(60))
    );
    assert_eq!(
        count(
            &w,
            "SELECT count(*) FROM time_shifts WHERE tenant_id = $1 AND flexible_start_minutes = 120 \
             AND check_out_opens_before = 60"
        )
        .await,
        1
    );

    // Refused whole: out of range, and a day with two periods keeps its clock times.
    input.name_en = "Flexible day three".into();
    input.flexible_start_minutes = Some(361);
    let error = patterns::create(&w.module, &owner, &meta, &input)
        .await
        .unwrap_err();
    refused_with(
        &error,
        ErrorCode::ValidationFailed,
        "flexible_start_minutes",
        "OUT_OF_RANGE",
    );
    let mut split = pattern_input(vec![
        period(7, "07:00", "11:00"),
        period(7, "16:00", "20:00"),
    ]);
    split.flexible_start_minutes = Some(60);
    let error = patterns::create(&w.module, &owner, &meta, &split)
        .await
        .unwrap_err();
    refused_with(
        &error,
        ErrorCode::ValidationFailed,
        "flexible_start_minutes",
        "ONE_PERIOD_ONLY",
    );
    w.db.drop_database().await;
}

/// Migration 0117: the three CHECKs of `time_shifts`, one acceptance per punch, and a punch that is deleted
/// takes its acceptance with it.
#[tokio::test]
async fn the_database_guards_the_pattern_options_and_the_acceptances() {
    let w = world().await;
    for (statement, constraint) in [
        (
            "UPDATE time_shifts SET flexible_start_minutes = 361 WHERE tenant_id = $1 AND code = 'DAY'",
            "time_shifts_flexible_start",
        ),
        (
            "UPDATE time_shifts SET flexible_start_minutes = -1 WHERE tenant_id = $1 AND code = 'DAY'",
            "time_shifts_flexible_start",
        ),
        (
            "UPDATE time_shifts SET check_out_opens_before = 721 WHERE tenant_id = $1 AND code = 'DAY'",
            "time_shifts_check_out_opens_before",
        ),
        (
            "UPDATE time_shifts SET kind = 'OPEN', open_mode = 'DAILY', open_required_minutes = 480, \
             flexible_start_minutes = 60 WHERE tenant_id = $1 AND code = 'DAY'",
            "time_shifts_flexible_fixed_only",
        ),
        (
            "UPDATE time_shifts SET kind = 'OPEN', open_mode = 'DAILY', open_required_minutes = 480, \
             check_out_opens_before = 60 WHERE tenant_id = $1 AND code = 'DAY'",
            "time_shifts_flexible_fixed_only",
        ),
    ] {
        let error = raw(&w, statement).await.unwrap_err();
        let database = error.as_database_error().unwrap();
        assert_eq!(database.constraint(), Some(constraint), "{statement}");
    }

    let late_out = instant(4, 2, 30);
    manual_punch(&w, w.staff_employee, PunchDirection::Out, late_out).await;
    let punch = punch_id(&w, w.staff_employee, late_out).await;
    accept(&w, &w.hr, punch, Some(3)).await.unwrap();
    // A second row for the same punch, whatever the day.
    let error = raw(
        &w,
        "INSERT INTO time_punch_acceptances (tenant_id, punch_id, work_date, accepted_by_membership_id) \
         SELECT tenant_id, punch_id, work_date + 1, accepted_by_membership_id FROM time_punch_acceptances \
         WHERE tenant_id = $1",
    )
    .await
    .unwrap_err();
    assert_eq!(
        error.as_database_error().unwrap().constraint(),
        Some("time_punch_acceptances_punch_key")
    );
    // Both runtime roles read it; neither may change a row.
    for pool in [w.db.app_user(), w.db.app_worker()] {
        let mut tx = pool.begin_tenant(&w.tenant).await.unwrap();
        let seen: i64 =
            sqlx::query_scalar("SELECT count(*) FROM time_punch_acceptances WHERE tenant_id = $1")
                .bind(w.tenant.tenant_id.as_uuid())
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_eq!(seen, 1);
        let error = sqlx::query(
            "UPDATE time_punch_acceptances SET work_date = work_date + 1 WHERE tenant_id = $1",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .execute(&mut *tx)
        .await
        .unwrap_err();
        assert_eq!(
            error.as_database_error().unwrap().code().as_deref(),
            Some("42501"),
            "no UPDATE grant"
        );
    }
    // The retention job deletes old punches: the acceptance goes with its punch.
    assert_eq!(
        raw(
            &w,
            "DELETE FROM time_punches p USING time_punch_acceptances a \
             WHERE p.tenant_id = $1 AND a.tenant_id = p.tenant_id AND a.punch_id = p.id"
        )
        .await
        .unwrap(),
        1
    );
    assert_eq!(count(&w, ACCEPTANCES).await, 0);
    w.db.drop_database().await;
}
