//! T-0265 slice 1 against a real PostgreSQL (TestDb): the four punch reminders of an employee who checks in
//! himself. The world's default shift is 08:00-17:00 with 15 minutes of grace, Sunday to Thursday. Synthetic data.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod sheet_world;

use access::testing::member;
use access::{DataScope, Principal};
use attendance::LeaveSpan;
use attendance::compute::{PunchDirection, local_instant};
use attendance::half_leave::{LeaveDayPart, LeaveHalf};
use attendance::policies::TimePolicyKind;
use attendance::policies::manage::{self, TimePolicyInput};
use attendance::punch_location::{PunchChannel, PunchLocationMode, PunchLocationRules};
use attendance::punch_reminders::{self, PunchReminderMutes, SCHEDULE};
use attendance::shifts::ShiftInput;
use audit::RequestMeta;
use chrono::{DateTime, NaiveDate, NaiveTime, Utc};
use kernel::ErrorCode;
use serde_json::json;
use tenancy::settings::{PUNCH_REMINDER_KEYS, SELF_PUNCH_ENABLED};
use uuid::Uuid;

use sheet_world::*;

/// December 2026: the 14th is a Monday (a work day), the 18th a Friday (a rest day).
fn dec(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, day).unwrap()
}

/// Saudi clock time on a December day.
fn at(day: u32, hour: u32, minute: u32) -> DateTime<Utc> {
    local_instant(dec(day), NaiveTime::from_hms_opt(hour, minute, 0).unwrap())
}

/// A location policy for everybody (`employees` empty) or for the listed employees.
async fn policy(w: &World, name: &str, employees: &[Uuid], mode: PunchLocationMode) {
    manage::create(
        &w.module,
        &caller(&w.owner),
        &RequestMeta::default(),
        &TimePolicyInput {
            kind: TimePolicyKind::PunchLocation,
            name: name.into(),
            applies_to_all: employees.is_empty(),
            org_unit_ids: Vec::new(),
            employee_ids: employees.to_vec(),
            group_ids: Vec::new(),
            overtime: None,
            excuse: None,
            punch_correction: None,
            punch_location: Some(PunchLocationRules {
                mode,
                channels: vec![PunchChannel::Web],
                location_group_id: None,
                keep_outside_position: false,
            }),
            is_default: None,
            expected_version: None,
        },
    )
    .await
    .unwrap();
}

/// The four reminders: before start, before late, before end, after end (0 = off).
async fn minutes(w: &World, values: [i64; 4]) {
    for (key, value) in PUNCH_REMINDER_KEYS.iter().zip(values) {
        set(w, key, json!(value)).await;
    }
}

/// Self check-in on from anywhere for everybody, reminders 10 / 5 / 5 / 5.
async fn ready(w: &World) {
    set(w, SELF_PUNCH_ENABLED, json!(true)).await;
    policy(w, "Everybody", &[], PunchLocationMode::Anywhere).await;
    minutes(w, [10, 5, 5, 5]).await;
}

/// One run of the job at `now`; the number of new notifications.
async fn run(w: &World, now: DateTime<Utc>) -> u64 {
    w.clock.set(now);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let sent = punch_reminders::send_due(&mut tx, w.calendar.as_ref(), now)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    sent
}

/// The reminders `who` has, as `day.STATE`, oldest first.
async fn reminders(w: &World, who: &Principal) -> Vec<String> {
    let tenant = w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.migrator().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query_scalar(
        "SELECT (params->>'due_date') || '.' || (params->>'state') FROM notifications \
         WHERE tenant_id = $1 AND recipient_membership_id = $2 AND kind = 'PUNCH_REMINDER' \
           AND entity_type = 'EMPLOYEE' ORDER BY created_at, id",
    )
    .bind(tenant)
    .bind(who.membership_id)
    .fetch_all(&mut *tx)
    .await
    .unwrap()
}

async fn as_migrator(w: &World, sql: &'static str, binds: &[Uuid]) {
    let mut tx = w.db.migrator().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(w.tenant.tenant_id.as_uuid().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let mut query = sqlx::query(sql).bind(w.tenant.tenant_id.as_uuid());
    for value in binds {
        query = query.bind(*value);
    }
    query.execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn each_reminder_comes_once_at_its_minute_and_not_when_the_punch_exists() {
    let w = world().await;
    ready(&w).await;

    // 07:49: one minute early. 07:50: before the start, to the four employees with a user.
    assert_eq!(run(&w, at(14, 7, 49)).await, 0);
    assert_eq!(run(&w, at(14, 7, 50)).await, 4);
    assert_eq!(reminders(&w, &w.staff).await, ["2026-12-14.BEFORE_START"]);
    // The same minute again (a retry), and the next minutes (the look-back overlaps): nothing new.
    assert_eq!(run(&w, at(14, 7, 50)).await, 0);
    assert_eq!(run(&w, at(14, 7, 51)).await, 0);

    // The staff member checks in at 08:05; the manager does not.
    w.clock.set(at(14, 8, 5));
    manual_punch(&w, w.staff_employee, PunchDirection::In, at(14, 8, 5)).await;
    // 08:10 = 5 minutes before the grace ends (08:15): only to those who have not checked in.
    assert_eq!(run(&w, at(14, 8, 10)).await, 3);
    assert_eq!(reminders(&w, &w.staff).await, ["2026-12-14.BEFORE_START"]);
    assert_eq!(
        reminders(&w, &w.manager).await,
        ["2026-12-14.BEFORE_START", "2026-12-14.BEFORE_LATE"]
    );

    // 16:55 = 5 minutes before the end: only to who is in.
    assert_eq!(run(&w, at(14, 16, 54)).await, 0);
    assert_eq!(run(&w, at(14, 16, 55)).await, 1);
    // 17:05 = 5 minutes after the end without a check-out.
    assert_eq!(run(&w, at(14, 17, 5)).await, 1);
    assert_eq!(run(&w, at(14, 17, 6)).await, 0);
    assert_eq!(
        reminders(&w, &w.staff).await,
        [
            "2026-12-14.BEFORE_START",
            "2026-12-14.BEFORE_END",
            "2026-12-14.AFTER_END"
        ]
    );
    // The manager never came: nothing to check out of.
    assert_eq!(reminders(&w, &w.manager).await.len(), 2);

    // The next day, he checks out on time: no reminder after the end.
    w.clock.set(at(15, 8, 0));
    manual_punch(&w, w.staff_employee, PunchDirection::In, at(15, 8, 0)).await;
    w.clock.set(at(15, 17, 0));
    manual_punch(&w, w.staff_employee, PunchDirection::Out, at(15, 17, 0)).await;
    assert_eq!(run(&w, at(15, 17, 5)).await, 0);
    w.db.drop_database().await;
}

/// The world's shift becomes `start`-`end` (Saudi clock, every period of it) with a start that may move two
/// hours later; the 15 minutes of grace stay.
async fn flexible_shift(w: &World, shift: &'static str, periods: &'static str) {
    as_migrator(w, shift, &[]).await;
    as_migrator(w, periods, &[]).await;
}

#[tokio::test]
async fn a_flexible_day_is_reminded_at_the_latest_start_and_at_the_moved_end() {
    let w = world().await;
    ready(&w).await;
    flexible_shift(
        &w,
        "UPDATE time_shifts SET start_time = '07:00', end_time = '15:00', flexible_start_minutes = 120 \
         WHERE tenant_id = $1 AND code = 'DAY'",
        "UPDATE time_shift_periods SET start_time = '07:00', end_time = '15:00' WHERE tenant_id = $1",
    )
    .await;

    // "Before start" stays at the earliest start (07:00).
    assert_eq!(run(&w, at(14, 6, 50)).await, 4);
    // 07:10 would be "before late" of a start at 07:00: the grace is counted from 09:00, so nothing yet.
    assert_eq!(run(&w, at(14, 7, 10)).await, 0);
    // The staff member checks in at 08:30: his end is 16:30.
    w.clock.set(at(14, 8, 30));
    manual_punch(&w, w.staff_employee, PunchDirection::In, at(14, 8, 30)).await;
    // 09:10 = 5 minutes before the grace after the latest start ends (09:15): the three without a punch.
    assert_eq!(run(&w, at(14, 9, 9)).await, 0);
    assert_eq!(run(&w, at(14, 9, 10)).await, 3);
    assert_eq!(reminders(&w, &w.staff).await, ["2026-12-14.BEFORE_START"]);

    // Nothing at the plain end (15:00), before or after it, nor on the way to the moved end.
    for (hour, minute) in [(14, 55), (15, 0), (15, 5), (15, 14), (16, 24)] {
        assert_eq!(run(&w, at(14, hour, minute)).await, 0, "{hour}:{minute}");
    }
    // 16:25 = 5 minutes before his end, 16:35 = 5 minutes after it; each once.
    assert_eq!(run(&w, at(14, 16, 25)).await, 1);
    assert_eq!(run(&w, at(14, 16, 26)).await, 0);
    assert_eq!(run(&w, at(14, 16, 34)).await, 0);
    assert_eq!(run(&w, at(14, 16, 35)).await, 1);
    assert_eq!(run(&w, at(14, 16, 36)).await, 0);
    assert_eq!(
        reminders(&w, &w.staff).await,
        [
            "2026-12-14.BEFORE_START",
            "2026-12-14.BEFORE_END",
            "2026-12-14.AFTER_END"
        ]
    );

    // Tuesday: in at the earliest start, so the end is the plain one.
    w.clock.set(at(15, 7, 0));
    manual_punch(&w, w.staff_employee, PunchDirection::In, at(15, 7, 0)).await;
    assert_eq!(run(&w, at(15, 14, 54)).await, 0);
    assert_eq!(run(&w, at(15, 14, 55)).await, 1);
    assert_eq!(run(&w, at(15, 15, 5)).await, 1);

    // Wednesday: 07:00-08:30 approved away (04:00Z-05:30Z), in at 08:30. The approved minutes are not owed at
    // the end, so the end stays 15:00 and nothing comes at 16:25.
    as_migrator(
        &w,
        "INSERT INTO time_short_absences (tenant_id, employee_id, work_date, starts_at, ends_at, minutes, \
         month_minutes, reason, status, decided_at) \
         VALUES ($1, $2, DATE '2026-12-16', TIMESTAMPTZ '2026-12-16 04:00Z', TIMESTAMPTZ '2026-12-16 05:30Z', 90, \
                 90, 'Synthetic reason text', 'APPROVED', now())",
        &[w.staff_employee],
    )
    .await;
    w.clock.set(at(16, 8, 30));
    manual_punch(&w, w.staff_employee, PunchDirection::In, at(16, 8, 30)).await;
    assert_eq!(run(&w, at(16, 14, 55)).await, 1);
    assert_eq!(run(&w, at(16, 15, 5)).await, 1);
    assert_eq!(run(&w, at(16, 16, 25)).await, 0);
    assert_eq!(run(&w, at(16, 16, 35)).await, 0);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_flexible_night_shift_is_reminded_at_its_moved_end_on_the_next_day() {
    let w = world().await;
    ready(&w).await;
    flexible_shift(
        &w,
        "UPDATE time_shifts SET start_time = '22:00', end_time = '06:00', flexible_start_minutes = 120 \
         WHERE tenant_id = $1 AND code = 'DAY'",
        "UPDATE time_shift_periods SET start_time = '22:00', end_time = '06:00', ends_next_day = true \
         WHERE tenant_id = $1",
    )
    .await;
    // Monday's shift: in at 23:00, so it ends at 07:00 on Tuesday.
    w.clock.set(at(14, 23, 0));
    manual_punch(&w, w.staff_employee, PunchDirection::In, at(14, 23, 0)).await;
    // Nothing around the plain end (06:00).
    for (hour, minute) in [(5, 55), (6, 5), (6, 54)] {
        assert_eq!(run(&w, at(15, hour, minute)).await, 0, "{hour}:{minute}");
    }
    assert_eq!(run(&w, at(15, 6, 55)).await, 1);
    assert_eq!(run(&w, at(15, 7, 5)).await, 1);
    assert_eq!(run(&w, at(15, 7, 6)).await, 0);
    // Both belong to the work day the shift started on.
    assert_eq!(
        reminders(&w, &w.staff).await,
        ["2026-12-14.BEFORE_END", "2026-12-14.AFTER_END"]
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_late_run_still_sends_within_the_look_back_and_never_a_stale_reminder() {
    let w = world().await;
    ready(&w).await;
    // The worker was away until 08:00: "before start" (07:50) is 10 minutes old and is dropped.
    assert_eq!(run(&w, at(14, 8, 0)).await, 0);
    // Away until 08:14: "before late" (08:10) is 4 minutes old and still comes.
    assert_eq!(run(&w, at(14, 8, 14)).await, 4);
    assert_eq!(reminders(&w, &w.staff).await, ["2026-12-14.BEFORE_LATE"]);
    w.db.drop_database().await;
}

#[tokio::test]
async fn no_reminder_on_leave_a_holiday_a_rest_day_or_without_self_check_in() {
    let w = world().await;
    ready(&w).await;

    // Friday: a rest day of the pattern.
    assert_eq!(run(&w, at(18, 7, 50)).await, 0);

    // Approved leave of the staff member on Monday: the three others only.
    w.calendar.approved.lock().unwrap().push(LeaveSpan {
        employee_id: w.staff_employee,
        start: dec(14),
        end: dec(14),
        leave_type_code: "annual".into(),
        half: None,
    });
    assert_eq!(run(&w, at(14, 7, 50)).await, 3);
    assert!(reminders(&w, &w.staff).await.is_empty());

    // A public holiday on Tuesday: nobody.
    w.calendar.holidays.lock().unwrap().insert(dec(15));
    assert_eq!(run(&w, at(15, 7, 50)).await, 0);

    // A policy that blocks the manager's own check-in (HR enters his punches): not him.
    policy(
        &w,
        "No self check-in",
        &[w.manager_employee],
        PunchLocationMode::Blocked,
    )
    .await;
    as_migrator(
        &w,
        "UPDATE time_policies SET position = CASE WHEN name = 'No self check-in' THEN 1 ELSE position + 1 END \
         WHERE tenant_id = $1 AND kind = 'PUNCH_LOCATION'",
        &[],
    )
    .await;
    assert_eq!(run(&w, at(16, 7, 50)).await, 3);
    assert_eq!(reminders(&w, &w.manager).await, ["2026-12-14.BEFORE_START"]);

    // Self check-in switched off for the company: nobody.
    set(&w, SELF_PUNCH_ENABLED, json!(false)).await;
    assert_eq!(run(&w, at(17, 7, 50)).await, 0);

    // On again, but only "after end" kept on: the morning has nothing.
    set(&w, SELF_PUNCH_ENABLED, json!(true)).await;
    minutes(&w, [0, 0, 0, 5]).await;
    assert_eq!(run(&w, at(17, 8, 10)).await, 0);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_site_in_another_time_zone_is_reminded_at_its_local_time() {
    let w = world().await;
    ready(&w).await;
    // The staff member works at a site one hour ahead of Saudi time: his 08:00 is 07:00 in Riyadh.
    as_migrator(
        &w,
        "WITH site AS (INSERT INTO work_locations (tenant_id, code, name_ar, name_en, time_zone) \
           VALUES ($1, 'DXB', 'موقع', 'Site ahead', 'Asia/Dubai') RETURNING id) \
         UPDATE employees SET work_location_id = (SELECT id FROM site) WHERE tenant_id = $1 AND id = $2",
        &[w.staff_employee],
    )
    .await;
    assert_eq!(run(&w, at(14, 6, 50)).await, 1);
    assert_eq!(reminders(&w, &w.staff).await, ["2026-12-14.BEFORE_START"]);
    assert!(reminders(&w, &w.manager).await.is_empty());
    // The others at 07:50 Saudi time; he is not reminded a second time.
    assert_eq!(run(&w, at(14, 7, 50)).await, 3);
    assert_eq!(reminders(&w, &w.staff).await.len(), 1);
    w.db.drop_database().await;
}

/// q883-1: a shift that starts at midnight has its "before start" on the evening before.
#[tokio::test]
async fn a_shift_starting_just_after_midnight_is_reminded_the_evening_before() {
    let w = world().await;
    // The world's clock stands on Friday 11 December: a new default pattern applies from the next day.
    attendance::shifts::create(
        &w.module,
        &caller(&w.owner),
        &RequestMeta::default(),
        &ShiftInput {
            code: "NIGHT".into(),
            name_ar: "وردية ليلية".into(),
            name_en: "Night shift".into(),
            start_time: "00:00".into(),
            end_time: "08:00".into(),
            grace_minutes: 15,
            work_days: vec![7, 1, 2, 3, 4],
            is_default: true,
            active: true,
        },
    )
    .await
    .unwrap();
    set(&w, SELF_PUNCH_ENABLED, json!(true)).await;
    policy(&w, "Everybody", &[], PunchLocationMode::Anywhere).await;
    minutes(&w, [30, 0, 0, 0]).await;

    // Monday's shift starts at 00:00: the reminder comes on Sunday at 23:30, for Monday.
    assert_eq!(run(&w, at(13, 23, 29)).await, 0);
    assert_eq!(run(&w, at(13, 23, 30)).await, 4);
    assert_eq!(reminders(&w, &w.staff).await, ["2026-12-14.BEFORE_START"]);
    // After midnight the same reminder is not sent a second time.
    assert_eq!(run(&w, at(14, 0, 0)).await, 0);
    assert_eq!(run(&w, at(14, 0, 5)).await, 0);
    w.db.drop_database().await;
}

#[tokio::test]
async fn an_employee_mutes_before_start_and_before_end_for_himself_only() {
    let w = world().await;
    ready(&w).await;
    let staff = caller(&w.staff);

    // Nothing muted at first; the company's minutes are shown.
    let mine = punch_reminders::mine(&w.module, &staff).await.unwrap();
    assert_eq!(
        (
            mine.before_start_minutes,
            mine.before_late_minutes,
            mine.before_end_minutes,
            mine.after_end_minutes
        ),
        (Some(10), Some(5), Some(5), Some(5))
    );
    assert_eq!(mine.muted, PunchReminderMutes::default());

    let both = PunchReminderMutes {
        before_start: true,
        before_end: true,
    };
    let stored = punch_reminders::set_mine(&w.module, &staff, &RequestMeta::default(), &both)
        .await
        .unwrap();
    assert_eq!(stored.muted, both);
    // The same choice again writes nothing new.
    punch_reminders::set_mine(&w.module, &staff, &RequestMeta::default(), &both)
        .await
        .unwrap();
    let audited = "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action = 'time.punch_reminder.mute'";
    assert_eq!(count(&w, audited).await, 1);
    assert_eq!(
        count(
            &w,
            "SELECT count(*) FROM time_punch_reminder_mutes WHERE tenant_id = $1"
        )
        .await,
        1
    );
    // Somebody else's own choices are untouched.
    let other = punch_reminders::mine(&w.module, &caller(&w.hr))
        .await
        .unwrap();
    assert_eq!(other.muted, PunchReminderMutes::default());

    // Before start: the three others only. Before late cannot be muted: he gets it.
    assert_eq!(run(&w, at(14, 7, 50)).await, 3);
    assert!(reminders(&w, &w.staff).await.is_empty());
    assert_eq!(run(&w, at(14, 8, 10)).await, 4);
    assert_eq!(reminders(&w, &w.staff).await, ["2026-12-14.BEFORE_LATE"]);
    // He checks in: before end is muted, after end is not.
    w.clock.set(at(14, 8, 12));
    manual_punch(&w, w.staff_employee, PunchDirection::In, at(14, 8, 12)).await;
    assert_eq!(run(&w, at(14, 16, 55)).await, 0);
    assert_eq!(run(&w, at(14, 17, 5)).await, 1);
    assert_eq!(
        reminders(&w, &w.staff).await,
        ["2026-12-14.BEFORE_LATE", "2026-12-14.AFTER_END"]
    );

    // He takes one mute back: the next day's "before start" comes again; "before end" stays muted.
    let one = PunchReminderMutes {
        before_start: false,
        before_end: true,
    };
    punch_reminders::set_mine(&w.module, &staff, &RequestMeta::default(), &one)
        .await
        .unwrap();
    assert_eq!(count(&w, audited).await, 2);
    assert_eq!(run(&w, at(15, 7, 50)).await, 4);

    // A member without an employee has nothing to mute: 404, nothing written.
    let own = [("employee", DataScope::OwnSelf)];
    let unlinked = member(w.db.migrator(), w.db.app_user(), w.tenant, &own).await;
    let error = punch_reminders::mine(&w.module, &caller(&unlinked))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = punch_reminders::set_mine(
        &w.module,
        &caller(&unlinked),
        &RequestMeta::default(),
        &both,
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    assert_eq!(count(&w, audited).await, 2);
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_schedule_follows_the_settings() {
    let w = world().await;
    let schedule = || async {
        let state: Option<(bool, String)> = {
            let tenant = w.tenant.tenant_id.as_uuid();
            let mut tx = w.db.migrator().begin().await.unwrap();
            sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
                .bind(tenant.to_string())
                .execute(&mut *tx)
                .await
                .unwrap();
            sqlx::query_as(
                "SELECT enabled, cron FROM job_schedules WHERE tenant_id = $1 AND name = $2",
            )
            .bind(tenant)
            .bind(SCHEDULE.as_str())
            .fetch_optional(&mut *tx)
            .await
            .unwrap()
        };
        state
    };
    let changed = |keys: &'static [&'static str]| {
        punch_reminders::settings_changed(&w.module, &w.tenant, keys.iter().copied())
    };

    // Another key: nothing is registered.
    minutes(&w, [10, 0, 0, 0]).await;
    changed(&["work.week_start"]).await;
    assert_eq!(schedule().await, None);
    // A reminder key: every minute.
    changed(&[PUNCH_REMINDER_KEYS[0]]).await;
    assert_eq!(schedule().await, Some((true, "* * * * *".to_owned())));
    // The last reminder off: the schedule is switched off; on again: back.
    minutes(&w, [0, 0, 0, 0]).await;
    changed(&[PUNCH_REMINDER_KEYS[0]]).await;
    assert_eq!(schedule().await.map(|(enabled, _)| enabled), Some(false));
    minutes(&w, [0, 0, 0, 5]).await;
    changed(&[PUNCH_REMINDER_KEYS[3]]).await;
    assert_eq!(schedule().await.map(|(enabled, _)| enabled), Some(true));
    w.db.drop_database().await;
}

/// A half-day leave of `who` on `day`; the default shift 08:00-17:00 halves at 12:30 (minute 750).
fn half_leave(w: &World, who: Uuid, day: u32, part: LeaveDayPart) {
    let (start_minute, end_minute) = match part {
        LeaveDayPart::FirstHalf => (480, 750),
        LeaveDayPart::SecondHalf => (750, 1020),
    };
    w.calendar.approved.lock().unwrap().push(LeaveSpan {
        employee_id: who,
        start: dec(day),
        end: dec(day),
        leave_type_code: "annual".into(),
        half: Some(LeaveHalf {
            part,
            start_minute,
            end_minute,
        }),
    });
}

#[tokio::test]
async fn a_half_day_leave_is_reminded_for_the_half_he_works_only() {
    // T-0253 S2: a half must not silence the whole day, and no reminder comes inside the leave half.
    let w = world().await;
    ready(&w).await;
    // Monday: the staff member has the first half (08:00-12:30), the manager the second (12:30-17:00).
    half_leave(&w, w.staff_employee, 14, LeaveDayPart::FirstHalf);
    half_leave(&w, w.manager_employee, 14, LeaveDayPart::SecondHalf);

    // 07:50 "before start": everybody but the one whose morning is leave.
    assert_eq!(run(&w, at(14, 7, 50)).await, 3);
    assert!(reminders(&w, &w.staff).await.is_empty());
    assert_eq!(reminders(&w, &w.manager).await, ["2026-12-14.BEFORE_START"]);
    // 08:10 "before late": the same three.
    assert_eq!(run(&w, at(14, 8, 10)).await, 3);
    assert!(reminders(&w, &w.staff).await.is_empty());

    // The manager came at 08:00. 12:25 = 5 minutes before the end of the half he works: him alone.
    manual_punch(&w, w.manager_employee, PunchDirection::In, at(14, 8, 0)).await;
    // 12:20 = 10 minutes before the staff member is expected (12:30): him alone.
    assert_eq!(run(&w, at(14, 12, 20)).await, 1);
    assert_eq!(reminders(&w, &w.staff).await, ["2026-12-14.BEFORE_START"]);
    assert_eq!(run(&w, at(14, 12, 25)).await, 1);
    assert_eq!(run(&w, at(14, 12, 35)).await, 1);
    assert_eq!(
        reminders(&w, &w.manager).await,
        [
            "2026-12-14.BEFORE_START",
            "2026-12-14.BEFORE_LATE",
            "2026-12-14.BEFORE_END",
            "2026-12-14.AFTER_END"
        ]
    );
    // 12:40 = 5 minutes before his grace ends (12:45): the staff member, who has not checked in.
    assert_eq!(run(&w, at(14, 12, 40)).await, 1);
    assert_eq!(
        reminders(&w, &w.staff).await,
        ["2026-12-14.BEFORE_START", "2026-12-14.BEFORE_LATE"]
    );

    // He comes at 12:45. The end of the day: he is reminded as on any day; the manager, still checked in from
    // the morning, is not reminded again inside his leave.
    w.clock.set(at(14, 12, 45));
    manual_punch(&w, w.staff_employee, PunchDirection::In, at(14, 12, 45)).await;
    assert_eq!(run(&w, at(14, 16, 55)).await, 1);
    assert_eq!(run(&w, at(14, 17, 5)).await, 1);
    assert_eq!(
        reminders(&w, &w.staff).await,
        [
            "2026-12-14.BEFORE_START",
            "2026-12-14.BEFORE_LATE",
            "2026-12-14.BEFORE_END",
            "2026-12-14.AFTER_END"
        ]
    );
    assert_eq!(reminders(&w, &w.manager).await.len(), 4);

    // A stored window that no longer fits the day (the shift changed after approval): the day is not judged,
    // so it stays a leave day and gets no reminder at all.
    w.calendar.approved.lock().unwrap().push(LeaveSpan {
        employee_id: w.staff_employee,
        start: dec(15),
        end: dec(15),
        leave_type_code: "annual".into(),
        half: Some(LeaveHalf {
            part: LeaveDayPart::FirstHalf,
            start_minute: 540,
            end_minute: 780,
        }),
    });
    assert_eq!(run(&w, at(15, 7, 50)).await, 3);
    assert_eq!(run(&w, at(15, 12, 20)).await, 0);
    assert_eq!(reminders(&w, &w.staff).await.len(), 4);
    w.db.drop_database().await;
}
