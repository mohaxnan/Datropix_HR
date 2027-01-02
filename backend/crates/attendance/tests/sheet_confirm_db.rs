//! T-0149 part 2b (spec ux/15 §6.4, §6.5, §7, §11) against a real PostgreSQL (TestDb): confirming and
//! reopening, also at the same moment; a late fact on a confirmed day as ONE difference that is paid
//! once; schedule changes refused; the days after an early closing day judged exactly once; the own
//! month; the sheets in reach. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod sheet_world;

use std::time::Duration;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{DataScope, DefaultRole, Principal};
use approvals::requests::{Decision, DecisionInput};
use attendance::LeaveSpan;
use attendance::compute::{DayStatus, OpenMode, OvertimeMode, PatternKind, PunchDirection};
use attendance::corrections::CorrectionInput;
use attendance::patterns::WorkPatternInput;
use attendance::rules::{EmployeeRuleInput, RuleReason};
use attendance::sheet::{
    self, FactDays, ItemFilter, PeopleFilter, SheetConfirmInput, SheetDecisionCode,
    SheetDecisionInput, SheetDifferenceAction, SheetDifferenceCause, SheetDifferenceInput,
    SheetDifferenceStatus, SheetEventKind, SheetItemType, SheetPayRunState, SheetReopenInput,
    SheetStatus, TimeSheet,
};
use attendance::shifts::ShiftAssignmentInput;
use audit::RequestMeta;
use chrono::{NaiveDate, TimeZone, Utc};
use jobs::{Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{AppError, CivilDate, ErrorCode, Timestamp};
use tenancy::settings::{self, SheetAttendanceSource, SheetDeductionRule};
use uuid::Uuid;

use sheet_world::*;

const ADDED: SheetDifferenceStatus = SheetDifferenceStatus::Added;
const VOID: SheetDifferenceStatus = SheetDifferenceStatus::Void;

async fn sheet_of(w: &World, entity: Uuid, month: &str) -> TimeSheet {
    sheet::sheet(&w.module, &caller(&w.owner), entity, month)
        .await
        .unwrap()
}

/// November is confirmed with every decision made.
async fn confirmed() -> World {
    let w = world().await;
    settle(&w).await;
    confirm(&w, &w.hr).await.unwrap();
    w
}

fn detail(error: &AppError) -> (ErrorCode, &str, &str) {
    let detail = &error.details[0];
    (error.code, &detail.field, &detail.code)
}

/// The job of the company in the night before `day` of `month`, as the worker role runs it.
async fn month_end(w: &World, month: u32, day: u32) -> sheet::Ran {
    let now = Utc.with_ymd_and_hms(2026, month, day, 0, 20, 0).unwrap();
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    let entities = sheet::month_end_entities(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    let mut ran = sheet::Ran::default();
    for entity in entities {
        let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
        let one =
            sheet::run_month_end((w.calendar.as_ref(), w.runs.as_ref()), &mut tx, entity, now)
                .await
                .unwrap();
        tx.commit().await.unwrap();
        ran.differences += one.differences;
        ran.notices += one.notices;
    }
    ran
}

/// One good and one refused result.
fn split<T: std::fmt::Debug>(one: Result<T, AppError>, two: Result<T, AppError>) -> (T, AppError) {
    match (one, two) {
        (Ok(good), Err(bad)) | (Err(bad), Ok(good)) => (good, bad),
        both => panic!("exactly one succeeds: {both:?}"),
    }
}

// --- confirm --------------------------------------------------------------------------------------

#[tokio::test]
async fn a_confirmed_sheet_says_where_payroll_takes_attendance_from_now() {
    let w = confirmed().await;
    set(&w, settings::ATTENDANCE_SOURCE, "LIVE".into()).await;
    set(&w, settings::EARLY_LEAVE_DEDUCTION, "MINUTE_RATE".into()).await;
    let policy = header(&w, &w.hr).await.policy;
    assert_eq!(policy.attendance_source, SheetAttendanceSource::Live);
    // What the minutes cost stays as it was confirmed.
    assert_eq!(policy.early_leave_deduction, SheetDeductionRule::Unset);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_sheet_is_confirmed_once_everything_is_decided() {
    use ErrorCode::{Conflict, Forbidden, ValidationFailed};
    let w = world().await;
    let key = header(&w, &w.owner).await.facts_key.unwrap();
    let confirm_as = async |who: &Principal| {
        confirm_input(&w, who, w.entity, MONTH, &with_key(key.clone()))
            .await
            .unwrap_err()
    };
    // Who: `time.sheet.confirm` (the HR officer has it not), and every person of the sheet.
    let officer = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::HrOfficer,
    )
    .await;
    for who in [&officer, &w.manager, &w.staff] {
        assert_eq!(confirm_as(who).await.code, Forbidden);
    }
    let of_unit = member(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        &[("hr_admin", DataScope::OrgUnit(w.unit))],
    )
    .await;
    let part = header(&w, &of_unit).await;
    assert_eq!((part.counts.employees, part.facts_key), (1, None));
    assert_eq!(
        detail(&confirm_as(&of_unit).await),
        (Forbidden, "employees", "OUT_OF_REACH")
    );

    // In the order of the contract.
    let error = confirm_input(&w, &w.hr, w.entity, "2026-12", &with_key(String::new()))
        .await
        .unwrap_err();
    assert_eq!(detail(&error), (Conflict, "month", "NOT_OVER"));
    let no_effect = async |who: &Principal, reason: Option<&str>| {
        let input = SheetConfirmInput {
            facts_key: key.clone(),
            without_effect: true,
            left_out: false,
            reason: reason.map(str::to_owned),
        };
        confirm_input(&w, who, w.entity, MONTH, &input)
            .await
            .unwrap_err()
    };
    assert_eq!(
        detail(&no_effect(&w.hr, None).await),
        (ValidationFailed, "reason", "REQUIRED")
    );
    // HR stands on the sheet, and nobody takes his own days out of pay: told before anything about the punches.
    assert_eq!(
        detail(&no_effect(&w.hr, Some(REASON)).await),
        (Forbidden, "without_effect", "OWN_RECORD")
    );
    assert_eq!(
        detail(&no_effect(&w.owner, Some(REASON)).await),
        (Conflict, "without_effect", "HAS_PUNCHES")
    );
    assert_eq!(
        detail(&confirm_as(&w.hr).await),
        (Conflict, "items", "ITEMS_OPEN")
    );
    settle(&w).await;
    assert_eq!(
        detail(&confirm_as(&w.hr).await),
        (Conflict, "facts_key", "SHEET_CHANGED")
    );

    // Confirmed: the same numbers, now stored.
    let before = person(&w, &w.owner, w.staff_employee).await;
    let change = confirm(&w, &w.hr).await.unwrap();
    assert_eq!(
        (change.status, change.version_no),
        (SheetStatus::Confirmed, 1)
    );
    assert_eq!(
        detail(&confirm_as(&w.hr).await),
        (Conflict, "month", "ALREADY_CONFIRMED")
    );
    let sheet = header(&w, &w.hr).await;
    assert_eq!(sheet.status, SheetStatus::Confirmed);
    assert_eq!((sheet.version_no, sheet.facts_key), (Some(1), None));
    assert_eq!(sheet.confirmed_by.unwrap().id, w.hr_employee);
    let after = person(&w, &w.owner, w.staff_employee).await;
    assert_eq!(after.totals, before.totals);
    assert_eq!(before.totals.overtime_accepted_minutes, 60);
    let days = count(
        &w,
        "SELECT count(*) FROM time_sheet_days WHERE tenant_id = $1",
    )
    .await;
    assert_eq!(days, 150, "five people, thirty days");

    // One event, one audit event, one notice for each person with a user.
    let history = sheet::history(&w.module, &caller(&w.hr), w.entity, MONTH)
        .await
        .unwrap()
        .items;
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].kind, SheetEventKind::Confirmed);
    assert_eq!(history[0].actor.as_ref().unwrap().id, w.hr_employee);
    let audited = count(
        &w,
        "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action = 'time.sheet.confirm'",
    )
    .await;
    assert_eq!(audited, 1);
    let told = count(
        &w,
        "SELECT count(*) FROM notifications WHERE tenant_id = $1 AND kind = 'ATTENDANCE_CONFIRMED'",
    )
    .await;
    assert_eq!(told, 4);
    w.db.drop_database().await;
}

#[tokio::test]
async fn two_confirmations_at_once_make_one_version() {
    let w = world().await;
    settle(&w).await;
    let input = with_key(header(&w, &w.owner).await.facts_key.unwrap());
    let (one, two) = tokio::join!(
        confirm_input(&w, &w.owner, w.entity, MONTH, &input),
        confirm_input(&w, &w.hr, w.entity, MONTH, &input)
    );
    let (_, error) = split(one, two);
    assert_eq!(
        detail(&error),
        (ErrorCode::Conflict, "month", "ALREADY_CONFIRMED")
    );
    let versions = count(
        &w,
        "SELECT count(*) FROM time_sheet_versions WHERE tenant_id = $1",
    )
    .await;
    assert_eq!(versions, 1);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_fact_during_a_confirmation_is_in_it_or_a_difference() {
    let w = world().await;
    settle(&w).await;
    let input = with_key(header(&w, &w.owner).await.facts_key.unwrap());
    // The punch was written first: the confirmation waits for it and then sees other numbers.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let at = instant(1, 8, 0);
    punch(&mut tx, w.staff_employee, PunchDirection::In, vec![at]).await;
    sheet::fact_changed(
        w.module.ports(),
        &mut tx,
        &[FactDays::of_punch(
            w.staff_employee,
            attendance::compute::local_date(at),
        )],
        SheetDifferenceCause::Punch,
    )
    .await
    .unwrap();
    let mut running = Box::pin(confirm_input(&w, &w.hr, w.entity, MONTH, &input));
    let early = tokio::time::timeout(Duration::from_millis(500), &mut running).await;
    assert!(early.is_err(), "it waits for the fact");
    tx.commit().await.unwrap();
    let error = running.await.unwrap_err();
    assert_eq!(
        detail(&error),
        (ErrorCode::Conflict, "facts_key", "SHEET_CHANGED")
    );

    // At the same moment, on his absence of the 5th: in the version or a difference.
    let input = with_key(header(&w, &w.owner).await.facts_key.unwrap());
    let (result, ()) = tokio::join!(
        confirm_input(&w, &w.hr, w.entity, MONTH, &input),
        manual_punch(&w, w.staff_employee, PunchDirection::In, instant(5, 8, 0))
    );
    let found = waiting(&w).await;
    match result {
        Ok(_) => {
            assert_eq!(found.len(), 1, "the version was first");
            assert_eq!(found[0].work_date.as_naive(), nov(5));
        }
        Err(error) => {
            assert_eq!(
                detail(&error),
                (ErrorCode::Conflict, "facts_key", "SHEET_CHANGED")
            );
            assert!(found.is_empty(), "the punch was first");
            confirm(&w, &w.hr).await.unwrap();
            assert!(waiting(&w).await.is_empty());
        }
    }
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_month_without_punches_is_confirmed_with_no_effect() {
    let w = world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic three') RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let everyday: Vec<u32> = (1..=30).collect();
    let employee = hire(&w, "THREE1", entity, &everyday).await;
    let open = sheet_of(&w, entity, MONTH).await;
    assert!(open.no_punches && open.counts.must_items > 0);
    let input = SheetConfirmInput {
        facts_key: open.facts_key.unwrap(),
        without_effect: true,
        left_out: false,
        reason: Some(REASON.into()),
    };
    confirm_input(&w, &w.hr, entity, MONTH, &input)
        .await
        .unwrap();
    let sheet = sheet_of(&w, entity, MONTH).await;
    assert!(sheet.without_effect);
    assert_eq!((sheet.counts.employees, sheet.counts.open_items), (1, 0));
    let history = sheet::history(&w.module, &caller(&w.hr), entity, MONTH)
        .await
        .unwrap()
        .items;
    assert!(history[0].without_effect);
    assert_eq!(history[0].reason.as_deref(), Some(REASON));
    // Paid in full: a day with a punch pays the same, so there is no difference.
    manual_punch(&w, employee, PunchDirection::In, instant(8, 8, 0)).await;
    manual_punch(&w, employee, PunchDirection::Out, instant(8, 17, 0)).await;
    let sheet = sheet_of(&w, entity, MONTH).await;
    assert_eq!(sheet.differences.since_confirmed, 0);
    w.db.drop_database().await;
}

// --- differences ----------------------------------------------------------------------------------

#[tokio::test]
async fn a_late_punch_becomes_one_difference_that_is_paid_once() {
    use SheetDifferenceAction::{Add, Ignore};
    let w = confirmed().await;
    let totals = person(&w, &w.owner, w.staff_employee).await.totals;
    manual_punch(&w, w.staff_employee, PunchDirection::In, instant(1, 8, 0)).await;
    let first = waiting(&w).await;
    assert_eq!(first.len(), 1);
    manual_punch(&w, w.staff_employee, PunchDirection::Out, instant(1, 17, 0)).await;
    let found = waiting(&w).await;
    assert_eq!(found.len(), 1, "one a day, kept up to date");
    let difference = &found[0];
    assert_eq!(difference.id, first[0].id);
    assert_eq!(difference.cause, SheetDifferenceCause::Punch);
    let before = difference.before.as_ref().unwrap();
    assert_eq!(before.status, DayStatus::Absent);
    assert_eq!(difference.after.status, DayStatus::Present);
    assert!(!difference.after.missing_punch && !difference.against_employee);
    assert_eq!(difference.target_month.as_deref(), Some("2026-12"));
    // The confirmed numbers stay.
    let sheet = header(&w, &w.hr).await;
    assert_eq!(sheet.differences.since_confirmed, 1);
    let now = person(&w, &w.owner, w.staff_employee).await.totals;
    assert_eq!(now, totals);

    // Who may settle it. Nobody is told whether an id he does not reach exists.
    let officer = member(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        &[("hr_officer", DataScope::OrgUnit(w.unit))],
    )
    .await;
    let add = action(difference, Add);
    for (who, code) in [
        (&w.manager, ErrorCode::Forbidden),
        (&w.staff, ErrorCode::Forbidden),
        (&officer, ErrorCode::NotFound),
    ] {
        for id in [difference.id, Uuid::now_v7()] {
            let error = settle_difference(&w, who, id, &add).await.unwrap_err();
            assert_eq!(error.code, code);
            assert!(error.details.is_empty(), "{error:?}");
        }
    }
    let error = settle_difference(&w, &w.hr, Uuid::now_v7(), &add)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let stale = SheetDifferenceInput {
        facts_key: first[0].facts_key.clone(),
        ..add.clone()
    };
    let error = settle_difference(&w, &w.hr, difference.id, &stale)
        .await
        .unwrap_err();
    assert_eq!(
        detail(&error),
        (ErrorCode::Conflict, "facts_key", "DAY_CHANGED")
    );

    // Two at once: settled once.
    let (one, two) = tokio::join!(
        settle_difference(&w, &w.hr, difference.id, &add),
        settle_difference(&w, &w.owner, difference.id, &add)
    );
    let (settled, error) = split(one, two);
    assert_eq!(settled.status, ADDED);
    assert_eq!(settled.added_to_month.as_deref(), Some("2026-12"));
    assert_eq!(
        detail(&error),
        (ErrorCode::Conflict, "difference_id", "ALREADY_DECIDED")
    );
    let december = sheet_of(&w, w.entity, "2026-12").await;
    assert_eq!(december.differences.added, 1);

    // The day changes again: measured against what was settled, not against the sheet.
    manual_punch(
        &w,
        w.staff_employee,
        PunchDirection::Out,
        instant(1, 18, 30),
    )
    .await;
    let again = waiting(&w).await;
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].before.as_ref(), Some(&settled.after));
    assert_eq!(again[0].after.overtime_waiting_minutes, 90);
    let no_minutes = SheetDifferenceInput {
        accepted_minutes: None,
        ..action(&again[0], Add)
    };
    let error = settle_difference(&w, &w.hr, again[0].id, &no_minutes)
        .await
        .unwrap_err();
    assert_eq!(
        detail(&error),
        (ErrorCode::ValidationFailed, "accepted_minutes", "REQUIRED")
    );
    settle_difference(&w, &w.hr, again[0].id, &action(&again[0], Ignore))
        .await
        .unwrap();
    // What HR left as it is does not come back with a punch that changes nothing.
    manual_punch(&w, w.staff_employee, PunchDirection::In, instant(1, 12, 0)).await;
    assert!(waiting(&w).await.is_empty());

    // The same money would count twice.
    let error = reopen(&w, &w.owner).await.unwrap_err();
    assert_eq!(
        detail(&error),
        (ErrorCode::Conflict, "differences", "DIFFERENCE_SETTLED")
    );
    w.db.drop_database().await;
}

/// One difference by id follows the list: the same people reach it, with the same values, in every
/// status. The list finds it by the sheet it was added to.
#[tokio::test]
async fn one_difference_is_read_by_whoever_lists_it() {
    let w = confirmed().await;
    manual_punch(&w, w.staff_employee, PunchDirection::In, instant(1, 8, 0)).await;
    let difference = waiting(&w).await.remove(0);
    let read =
        async |who: &Principal, id: Uuid| sheet::difference(&w.module, &caller(who), id).await;
    let officer = member(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        &[("hr_officer", DataScope::OrgUnit(w.unit))],
    )
    .await;
    for who in [&w.owner, &w.hr, &w.manager, &officer] {
        match differences(&w, who, SheetDifferenceStatus::Pending)
            .await
            .pop()
        {
            Some(listed) => assert_eq!(read(who, difference.id).await.unwrap(), listed),
            None => assert_eq!(
                read(who, difference.id).await.unwrap_err().code,
                ErrorCode::NotFound
            ),
        }
        let unknown = read(who, Uuid::now_v7()).await.unwrap_err();
        assert_eq!(unknown.code, ErrorCode::NotFound);
        assert!(unknown.details.is_empty());
    }
    assert_eq!(read(&w.owner, difference.id).await.unwrap(), difference);
    let outside = read(&officer, difference.id).await.unwrap_err();
    assert_eq!(outside.code, ErrorCode::NotFound);
    assert!(outside.details.is_empty());
    // Only his own record: the list is closed to him, so this is too.
    for id in [difference.id, Uuid::now_v7()] {
        assert_eq!(
            read(&w.staff, id).await.unwrap_err().code,
            ErrorCode::Forbidden
        );
    }

    let add = action(&difference, SheetDifferenceAction::Add);
    let settled = settle_difference(&w, &w.hr, difference.id, &add)
        .await
        .unwrap();
    assert_eq!(read(&w.owner, difference.id).await.unwrap(), settled);
    let added_to = async |month: &str| {
        let filter = sheet::DifferenceFilter {
            legal_entity_id: w.entity,
            status: ADDED,
            month: None,
            added_to_month: Some(month.into()),
        };
        sheet::differences(&w.module, &caller(&w.owner), &filter, &page(50, None)).await
    };
    assert_eq!(added_to("2026-12").await.unwrap().items, [settled]);
    assert_eq!(added_to(MONTH).await.unwrap().total, 0);
    assert_eq!(
        detail(&added_to("2026-13").await.unwrap_err()),
        (
            ErrorCode::ValidationFailed,
            "added_to_month",
            "INVALID_FORMAT"
        )
    );
    w.db.drop_database().await;
}

/// d415c-4: who may not settle a difference is refused at once, also while the legal entity is held.
#[tokio::test]
async fn settling_checks_the_right_before_it_waits() {
    let w = confirmed().await;
    manual_punch(&w, w.staff_employee, PunchDirection::In, instant(1, 8, 0)).await;
    let difference = waiting(&w).await.remove(0);
    let add = action(&difference, SheetDifferenceAction::Add);
    let officer = member(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        &[("hr_officer", DataScope::OrgUnit(w.unit))],
    )
    .await;
    // A fact of another person that is not committed yet holds the legal entity.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let at = instant(2, 8, 0);
    sheet::fact_changed(
        w.module.ports(),
        &mut tx,
        &[FactDays::of_punch(
            w.hr_employee,
            attendance::compute::local_date(at),
        )],
        SheetDifferenceCause::Punch,
    )
    .await
    .unwrap();
    for (who, code) in [
        (&w.manager, ErrorCode::Forbidden),
        (&w.staff, ErrorCode::Forbidden),
        (&officer, ErrorCode::NotFound),
    ] {
        let answer = tokio::time::timeout(
            Duration::from_secs(5),
            settle_difference(&w, who, difference.id, &add),
        )
        .await
        .expect("refused without waiting");
        assert_eq!(answer.unwrap_err().code, code);
    }
    let mut settling = Box::pin(settle_difference(&w, &w.hr, difference.id, &add));
    let early = tokio::time::timeout(Duration::from_millis(500), &mut settling).await;
    assert!(early.is_err(), "the one who may settle it waits");
    tx.commit().await.unwrap();
    assert_eq!(settling.await.unwrap().status, ADDED);
    w.db.drop_database().await;
}

#[tokio::test]
async fn nobody_settles_a_difference_about_himself() {
    let w = confirmed().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let at = instant(1, 8, 0);
    punch(&mut tx, w.hr_employee, PunchDirection::In, vec![at]).await;
    sheet::fact_changed(
        w.module.ports(),
        &mut tx,
        &[FactDays::of_punch(
            w.hr_employee,
            attendance::compute::local_date(at),
        )],
        SheetDifferenceCause::Punch,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let own = differences(&w, &w.hr, SheetDifferenceStatus::Pending).await;
    assert!(own[0].own_record);
    let input = action(&own[0], SheetDifferenceAction::Add);
    let error = settle_difference(&w, &w.hr, own[0].id, &input)
        .await
        .unwrap_err();
    assert_eq!(
        detail(&error),
        (ErrorCode::Forbidden, "difference_id", "OWN_RECORD")
    );
    settle_difference(&w, &w.owner, own[0].id, &input)
        .await
        .unwrap();
    w.db.drop_database().await;
}

#[tokio::test]
async fn leave_holidays_and_corrections_reach_a_confirmed_day() {
    let w = confirmed().await;
    // An approved leave of a day he was present; the leave module calls this in its transaction.
    w.calendar.approved.lock().unwrap().push(LeaveSpan {
        employee_id: w.unit_employee,
        start: nov(10),
        end: nov(10),
        leave_type_code: "annual".into(),
        half: None,
    });
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let fact = FactDays {
        employee_id: w.unit_employee,
        from: nov(10),
        to: nov(10),
    };
    sheet::fact_changed(
        w.module.ports(),
        &mut tx,
        &[fact],
        SheetDifferenceCause::Leave,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let found = waiting(&w).await;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].after.status, DayStatus::OnLeave);
    assert_eq!(found[0].after.leave_type_code.as_deref(), Some("annual"));

    // A holiday on the 1st: three people are not absent any more, the two who came worked on a
    // holiday; and back.
    for holiday in [true, false] {
        {
            let mut holidays = w.calendar.holidays.lock().unwrap();
            holidays.clear();
            if holiday {
                holidays.insert(nov(1));
            }
        }
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        sheet::holiday_changed(w.module.ports(), &mut tx, nov(1), nov(1))
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let of_holiday = waiting(&w)
            .await
            .into_iter()
            .filter(|d| d.cause == SheetDifferenceCause::Holiday)
            .count();
        assert_eq!(of_holiday, if holiday { 5 } else { 0 });
    }
    assert_eq!(differences(&w, &w.owner, VOID).await.len(), 5);

    // A correction approved by the manager and HR: the worker applies it and judges the day.
    let correction = attendance::corrections::submit(
        &w.module,
        &caller(&w.staff),
        &RequestMeta::default(),
        &CorrectionInput {
            employee_id: None,
            work_date: CivilDate::from_naive(nov(1)),
            check_in_at: Some(Timestamp::from_datetime(instant(1, 8, 0))),
            check_out_at: Some(Timestamp::from_datetime(instant(1, 17, 0))),
            reason: REASON.into(),
        },
    )
    .await
    .unwrap();
    let request = correction.approval_request_id.unwrap();
    for who in [&w.manager, &w.hr] {
        approve(&w, who, request).await;
        drain(&w).await;
    }
    let found: Vec<_> = waiting(&w)
        .await
        .into_iter()
        .filter(|d| d.cause == SheetDifferenceCause::Correction)
        .collect();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].employee.id, w.staff_employee);
    assert_eq!(found[0].after.status, DayStatus::Present);
    w.db.drop_database().await;
}

async fn approve(w: &World, who: &Principal, request: Uuid) {
    let engine = &w.module.approvals;
    let detail = approvals::requests::get(engine, &caller(&w.owner), request)
        .await
        .unwrap();
    approvals::requests::decide(
        engine,
        &caller(who),
        &RequestMeta::default(),
        request,
        &DecisionInput {
            decision: Decision::Approve,
            activation: detail.request.activation,
            comment: None,
        },
    )
    .await
    .unwrap();
}

async fn drain(w: &World) {
    let mut registry = JobRegistry::new();
    registry
        .register_job(
            attendance::decision::DECISION_JOB,
            attendance::decision::DecisionHandler {
                calendar: w.calendar.clone(),
            },
            jobs::JobOptions::default(),
        )
        .unwrap();
    registry
        .subscribe(
            approvals::REQUEST_APPROVED,
            attendance::decision::DECISION_JOB,
            Retry::UpTo(3),
        )
        .unwrap();
    let worker = Worker::new(
        w.db.app_worker().clone(),
        registry,
        WorkerConfig::new("sheet-test"),
    )
    .unwrap();
    for _ in 0..20 {
        if worker.run_once().await.unwrap() == 0 {
            return;
        }
    }
    panic!("the queue did not drain");
}

#[tokio::test]
async fn a_person_left_out_gets_his_days_as_differences() {
    use SheetDifferenceAction::{Add, Ignore};
    let w = world().await;
    exclude(&w, &w.hr, w.staff_employee, REASON).await.unwrap();
    settle(&w).await;
    confirm(&w, &w.hr).await.unwrap();
    let days = count(
        &w,
        "SELECT count(*) FROM time_sheet_days WHERE tenant_id = $1",
    )
    .await;
    assert_eq!(days, 120);
    // Paid with no effect: the two absences and the hour of overtime wait. His lateness and the missing
    // punch pay nothing by the company's policy.
    let found = waiting(&w).await;
    let days: Vec<_> = found.iter().map(|d| d.work_date.as_naive()).collect();
    assert_eq!(days, [nov(1), nov(4), nov(5)]);
    for difference in &found {
        assert_eq!(difference.before, None);
        assert_eq!(difference.cause, SheetDifferenceCause::Exclusion);
    }
    assert!(found[0].against_employee && !found[1].against_employee);

    let recovery = settings::ATTENDANCE_DIFFERENCE_RECOVERY;
    set(&w, recovery, "OFF".into()).await;
    let error = settle_difference(&w, &w.hr, found[0].id, &action(&found[0], Add))
        .await
        .unwrap_err();
    assert_eq!(
        detail(&error),
        (ErrorCode::Conflict, "action", "RECOVERY_OFF")
    );
    settle_difference(&w, &w.hr, found[0].id, &action(&found[0], Ignore))
        .await
        .unwrap();
    // Every later month was sent already: there is no salary to add it to.
    *w.runs.state.lock().unwrap() = SheetPayRunState::Sent;
    assert_eq!(waiting(&w).await[0].target_month, None);
    let overtime = action(&found[1], Add);
    let error = settle_difference(&w, &w.hr, found[1].id, &overtime)
        .await
        .unwrap_err();
    assert_eq!(
        detail(&error),
        (ErrorCode::Conflict, "action", "NO_OPEN_SHEET")
    );
    *w.runs.state.lock().unwrap() = SheetPayRunState::Calculated;
    let added = settle_difference(&w, &w.hr, found[1].id, &overtime)
        .await
        .unwrap();
    assert_eq!(added.after.overtime_accepted_minutes, 60);

    // December cannot be confirmed while one of November waits.
    w.clock
        .set(Utc.with_ymd_and_hms(2027, 1, 4, 9, 0, 0).unwrap());
    let key = sheet_of(&w, w.entity, "2026-12").await.facts_key.unwrap();
    let error = confirm_input(&w, &w.hr, w.entity, "2026-12", &with_key(key))
        .await
        .unwrap_err();
    assert_eq!(
        detail(&error),
        (ErrorCode::Conflict, "differences", "ITEMS_OPEN")
    );
    // It names every one that waits (T-0293).
    let mut named: Vec<String> = error
        .details
        .iter()
        .filter_map(|one| one.field.strip_prefix("difference:").map(str::to_owned))
        .collect();
    let mut expected: Vec<String> = waiting(&w).await.iter().map(|d| d.id.to_string()).collect();
    named.sort();
    expected.sort();
    assert!(!expected.is_empty());
    assert_eq!(named, expected);
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_days_after_an_early_closing_day_are_judged_once() {
    let w = world().await;
    set(&w, settings::SHEET_CLOSE_DAY, "25".into()).await;
    set(&w, settings::SHORT_HOURS_DEDUCTION, "MINUTE_RATE".into()).await;
    // Absent on Sun 29 November, after the closing day.
    let absent = hire(&w, "AFTER1", w.entity, &[29]).await;
    // 40 hours a week; the week of 22-28 November has 36, and ends after the closing day.
    let weekly = weekly_pattern(&w).await;
    let short = hire(&w, "WEEK1", w.entity, &[26]).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO time_shift_assignments (tenant_id, shift_id, employee_id, effective_from) \
         VALUES ($1, $2, $3, DATE '2026-01-01')",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(weekly)
    .bind(short)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    // Thu 26 November: the closing day is over, the month is not.
    w.clock
        .set(Utc.with_ymd_and_hms(2026, 11, 26, 9, 0, 0).unwrap());
    settle(&w).await;
    confirm(&w, &w.hr).await.unwrap();
    assert_eq!(person(&w, &w.owner, short).await.totals.short_minutes, 0);
    assert!(waiting(&w).await.is_empty());
    assert_eq!(month_end(&w, 11, 30).await.differences, 0, "not over yet");
    // A punch of a day nobody judged yet is no difference.
    manual_punch(&w, absent, PunchDirection::In, instant(26, 7, 55)).await;
    assert!(waiting(&w).await.is_empty());

    w.clock
        .set(Utc.with_ymd_and_hms(2026, 12, 2, 9, 0, 0).unwrap());
    assert_eq!(month_end(&w, 12, 2).await.differences, 2);
    assert_eq!(month_end(&w, 12, 3).await.differences, 0, "exactly once");
    let found = waiting(&w).await;
    for difference in &found {
        assert_eq!(difference.cause, SheetDifferenceCause::AfterClose);
    }
    let of = |employee: Uuid| found.iter().find(|d| d.employee.id == employee).unwrap();
    assert_eq!(of(absent).work_date.as_naive(), nov(29));
    assert_eq!(of(absent).after.status, DayStatus::Absent);
    assert_eq!(of(short).after.short_minutes, 240);
    // Once judged, a late punch on such a day closes or changes that difference.
    manual_punch(&w, absent, PunchDirection::In, instant(29, 8, 0)).await;
    manual_punch(&w, absent, PunchDirection::Out, instant(29, 17, 0)).await;
    assert!(waiting(&w).await.iter().all(|d| d.employee.id != absent));
    // December does not judge that week again.
    let december = sheet::employees(
        &w.module,
        &caller(&w.owner),
        w.entity,
        "2026-12",
        &PeopleFilter::default(),
        &page(200, None),
    )
    .await
    .unwrap()
    .items;
    assert!(december.iter().all(|p| p.totals.short_minutes == 0));
    w.db.drop_database().await;
}

/// The job judges each legal entity in its own transaction: one that must wait holds up nobody else.
#[tokio::test]
async fn the_month_end_job_stops_one_legal_entity_at_a_time() {
    const WAITING: &str =
        "SELECT count(*) FROM time_sheet_differences WHERE tenant_id = $1 AND status = 'PENDING'";
    let w = world().await;
    set(&w, settings::SHEET_CLOSE_DAY, "25".into()).await;
    let first = hire(&w, "AFTER1", w.entity, &[29]).await;
    hire(&w, "AFTER2", w.other_entity, &[29]).await;
    w.clock
        .set(Utc.with_ymd_and_hms(2026, 11, 26, 9, 0, 0).unwrap());
    settle(&w).await;
    confirm(&w, &w.hr).await.unwrap();
    let key = sheet_of(&w, w.other_entity, MONTH).await.facts_key.unwrap();
    confirm_input(&w, &w.hr, w.other_entity, MONTH, &with_key(key))
        .await
        .unwrap();
    w.clock
        .set(Utc.with_ymd_and_hms(2026, 12, 2, 9, 0, 0).unwrap());

    // A fact of the second legal entity is being written.
    let mut fact = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock_shared(hashtextextended($1, 0))")
        .bind(format!("time_sheet:{}", w.other_entity))
        .execute(&mut *fact)
        .await
        .unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let job = jobs::NewJob::new(sheet::MONTH_END_JOB, serde_json::json!({}));
    jobs::enqueue(&mut tx, job).await.unwrap();
    tx.commit().await.unwrap();
    let mut registry = JobRegistry::new();
    registry
        .register_job(
            sheet::MONTH_END_JOB,
            sheet::MonthEndHandler {
                calendar: w.calendar.clone(),
                clock: w.clock.clone(),
                payroll_locks: w.runs.clone(),
            },
            jobs::JobOptions::default(),
        )
        .unwrap();
    let worker = Worker::new(
        w.db.app_worker().clone(),
        registry,
        WorkerConfig::new("sheet-month-end"),
    )
    .unwrap();
    let mut running = Box::pin(worker.run_once());
    let early = tokio::time::timeout(Duration::from_secs(3), &mut running).await;
    assert!(early.is_err(), "it waits for the second legal entity");
    // The first one is done and takes punches.
    assert_eq!(count(&w, WAITING).await, 1);
    let punches = async {
        manual_punch(&w, first, PunchDirection::In, instant(29, 8, 0)).await;
        manual_punch(&w, first, PunchDirection::Out, instant(29, 17, 0)).await;
    };
    tokio::time::timeout(Duration::from_secs(10), punches)
        .await
        .expect("the first legal entity is free");
    assert_eq!(count(&w, WAITING).await, 0);
    fact.commit().await.unwrap();
    running.await.unwrap();
    assert_eq!(count(&w, WAITING).await, 1, "the second one followed");
    assert_eq!(month_end(&w, 12, 3).await.differences, 0, "exactly once");
    w.db.drop_database().await;
}

// --- people who move to another legal entity ------------------------------------------------------

/// He moves on `day`, as `people::employees::update` writes it (there the day is always today).
async fn moved(w: &World, employee: Uuid, entity: Uuid, day: NaiveDate) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO employment_events (tenant_id, employee_id, event_type, effective_date, changes) \
         SELECT tenant_id, id, 'TRANSFER', $4, jsonb_build_array(jsonb_build_object('field', 'legal_entity_id', \
         'before', legal_entity_id, 'after', $3::uuid)) FROM employees WHERE tenant_id = $1 AND id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(entity)
    .bind(day)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE employees SET legal_entity_id = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(employee)
        .bind(entity)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn confirm_sheet(w: &World, entity: Uuid) {
    let key = sheet_of(w, entity, MONTH).await.facts_key.unwrap();
    confirm_input(w, &w.hr, entity, MONTH, &with_key(key))
        .await
        .unwrap();
}

/// The confirmed days of MOVER in force: (on the sheet of the first legal entity, of the second).
async fn mover_days(w: &World) -> (i64, i64) {
    const FIRST: &str = "SELECT count(*) FROM time_sheets s \
         JOIN time_sheet_days d ON d.tenant_id = s.tenant_id AND d.version_id = s.current_version_id \
         JOIN employees e ON e.tenant_id = d.tenant_id AND e.id = d.employee_id AND e.employee_code = 'MOVER' \
         JOIN legal_entities l ON l.tenant_id = s.tenant_id AND l.id = s.legal_entity_id \
         WHERE s.tenant_id = $1 AND l.name_en = 'Synthetic one'";
    const SECOND: &str = "SELECT count(*) FROM time_sheets s \
         JOIN time_sheet_days d ON d.tenant_id = s.tenant_id AND d.version_id = s.current_version_id \
         JOIN employees e ON e.tenant_id = d.tenant_id AND e.id = d.employee_id AND e.employee_code = 'MOVER' \
         JOIN legal_entities l ON l.tenant_id = s.tenant_id AND l.id = s.legal_entity_id \
         WHERE s.tenant_id = $1 AND l.name_en = 'Synthetic two'";
    (count(w, FIRST).await, count(w, SECOND).await)
}

/// The days that wait on the sheet of `entity`.
async fn waiting_days(w: &World, entity: Uuid) -> Vec<NaiveDate> {
    let filter = sheet::DifferenceFilter {
        legal_entity_id: entity,
        status: SheetDifferenceStatus::Pending,
        month: None,
        added_to_month: None,
    };
    sheet::differences(&w.module, &caller(&w.owner), &filter, &page(50, None))
        .await
        .unwrap()
        .items
        .iter()
        .map(|difference| difference.work_date.as_naive())
        .collect()
}

/// q415-1, q415-2, q415-7: both sheets hold him, each with the days he worked there, whichever is
/// confirmed first. A late fact waits on the sheet of its own day, and he reads one month.
#[tokio::test]
async fn a_move_inside_the_month_splits_its_days_between_two_sheets() {
    for new_first in [true, false] {
        let w = world().await;
        let mover = hire(&w, "MOVER", w.other_entity, &[]).await;
        let own = [("employee", DataScope::OwnSelf)];
        let user = member(w.db.migrator(), w.db.app_user(), w.tenant, &own).await;
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        people::directory::seed_user_link(&mut tx, mover, user.membership_id)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        moved(&w, mover, w.entity, nov(15)).await;

        // The HR user of the entity he left still closes his days there.
        let officer = member(
            w.db.migrator(),
            w.db.app_user(),
            w.tenant,
            &[("hr_officer", DataScope::LegalEntity(w.other_entity))],
        )
        .await;
        let listed = sheet::sheets(&w.module, &caller(&officer), MONTH)
            .await
            .unwrap()
            .items;
        assert_eq!(listed.len(), 1);
        assert_eq!(
            (listed[0].legal_entity_id, listed[0].employees),
            (w.other_entity, 2)
        );

        settle(&w).await;
        let here = person(&w, &w.owner, mover).await;
        assert_eq!(
            here.employed_from.map(|day| day.as_naive()),
            Some(nov(15)),
            "his days here begin with the move"
        );
        assert_eq!(here.totals.present_days, 12);
        let (first, second) = if new_first {
            (w.entity, w.other_entity)
        } else {
            (w.other_entity, w.entity)
        };
        let mine = async || {
            sheet::my_month(&w.module, &caller(&user), MONTH)
                .await
                .unwrap()
        };
        confirm_sheet(&w, first).await;
        assert_eq!(mine().await.status, SheetStatus::Open, "one part is open");
        confirm_sheet(&w, second).await;
        assert_eq!(mover_days(&w).await, (16, 14));
        let month = mine().await;
        assert_eq!(month.status, SheetStatus::Confirmed);
        assert_eq!(month.totals.present_days, 22);

        manual_punch(&w, mover, PunchDirection::Out, instant(8, 19, 0)).await;
        manual_punch(&w, mover, PunchDirection::Out, instant(17, 19, 0)).await;
        assert_eq!(waiting_days(&w, w.other_entity).await, [nov(8)]);
        assert_eq!(waiting_days(&w, w.entity).await, [nov(17)]);
        w.db.drop_database().await;
    }
}

/// d415c-6: the two legal entities of somebody who moved confirm at the same moment; neither fails and
/// each sheet holds its own days.
#[tokio::test]
async fn two_legal_entities_confirm_the_same_month_at_once() {
    let w = world().await;
    let mover = hire(&w, "MOVER", w.other_entity, &[]).await;
    moved(&w, mover, w.entity, nov(15)).await;
    settle(&w).await;
    let here = with_key(sheet_of(&w, w.entity, MONTH).await.facts_key.unwrap());
    let there = with_key(sheet_of(&w, w.other_entity, MONTH).await.facts_key.unwrap());
    let (one, two) = tokio::join!(
        confirm_input(&w, &w.hr, w.entity, MONTH, &here),
        confirm_input(&w, &w.owner, w.other_entity, MONTH, &there)
    );
    one.unwrap();
    two.unwrap();
    assert_eq!(mover_days(&w).await, (16, 14));
    w.db.drop_database().await;
}

/// q415-1, q415-2: a move after the month, between the two confirmations, changes nothing about the
/// month: every day stays with the entity of that day, none twice and none left out.
#[tokio::test]
async fn a_move_between_two_confirmations_leaves_no_day_out() {
    let december = NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
    for new_first in [true, false] {
        let w = world().await;
        let mover = hire(&w, "MOVER", w.other_entity, &[]).await;
        settle(&w).await;
        let (first, second) = if new_first {
            (w.entity, w.other_entity)
        } else {
            (w.other_entity, w.entity)
        };
        confirm_sheet(&w, first).await;
        moved(&w, mover, w.entity, december).await;
        confirm_sheet(&w, second).await;
        assert_eq!(mover_days(&w).await, (0, 30));
        manual_punch(&w, mover, PunchDirection::Out, instant(8, 19, 0)).await;
        // Back on the same day: still the same sheet.
        moved(&w, mover, w.other_entity, december).await;
        manual_punch(&w, mover, PunchDirection::Out, instant(9, 19, 0)).await;
        assert_eq!(waiting_days(&w, w.other_entity).await, [nov(8), nov(9)]);
        assert!(waiting_days(&w, w.entity).await.is_empty());
        w.db.drop_database().await;
    }
}

// --- dates of service -----------------------------------------------------------------------------

fn dates(w: &World) -> sheet::SheetDates {
    sheet::SheetDates {
        calendar: w.calendar.clone(),
        payroll_locks: w.runs.clone(),
    }
}

/// Changes the hire date as the people module does.
async fn hired_on(w: &World, employee: Uuid, day: NaiveDate) {
    let who = caller(&w.owner);
    let ctx = people::Ctx {
        database: w.db.app_user(),
        keyring: None,
        caller: &who,
    };
    let now = people::employees::get(&ctx, employee).await.unwrap();
    let input = people::employees::EmployeeInput {
        employee_code: now.employee_code,
        first_name_ar: now.first_name_ar,
        second_name_ar: None,
        third_name_ar: None,
        family_name_ar: now.family_name_ar,
        first_name_en: now.first_name_en,
        second_name_en: None,
        third_name_en: None,
        family_name_en: now.family_name_en,
        national_id: None,
        iqama_number: None,
        passport_number: None,
        iban: None,
        nationality: now.nationality,
        gender: now.gender,
        birth_date: None,
        mobile: None,
        hire_date: CivilDate::from_naive(day),
        legal_entity_id: now.legal_entity_id,
        org_unit_id: None,
        position_id: None,
        manager_id: None,
        work_location_id: None,
        business_unit_id: None,
        grade_id: None,
    };
    people::employees::update(&ctx, &RequestMeta::default(), employee, &input, &dates(w))
        .await
        .unwrap();
}

/// q415-3: an absence of a day that is no longer in his service comes back, and an absence of a day
/// that now is in it counts.
#[tokio::test]
async fn changed_dates_of_service_reach_a_confirmed_month() {
    let long_ago = NaiveDate::from_ymd_opt(2020, 1, 1).unwrap();
    let w = world().await;
    let late = hire(&w, "LATE1", w.entity, &[1, 2, 3, 4, 5, 8, 9]).await;
    hired_on(&w, late, nov(10)).await;
    settle(&w).await;
    confirm(&w, &w.hr).await.unwrap();

    // STAFF was absent on the 1st, and on the 5th.
    hired_on(&w, w.staff_employee, nov(2)).await;
    let found = waiting(&w).await;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].cause, SheetDifferenceCause::Employment);
    assert_eq!(found[0].work_date.as_naive(), nov(1));
    assert_eq!(
        found[0].before.as_ref().map(|day| day.status),
        Some(DayStatus::Absent)
    );
    assert_eq!(found[0].after.status, DayStatus::NotEmployed);
    assert!(!found[0].against_employee);
    hired_on(&w, w.staff_employee, long_ago).await;
    assert!(waiting(&w).await.is_empty(), "it was a mistake");

    let who = caller(&w.owner);
    let ctx = people::Ctx {
        database: w.db.app_user(),
        keyring: None,
        caller: &who,
    };
    let end = people::employees::DeactivateInput {
        end_date: CivilDate::from_naive(nov(4)),
        reason: None,
    };
    people::employees::deactivate(
        &ctx,
        &RequestMeta::default(),
        w.staff_employee,
        &end,
        &dates(&w),
    )
    .await
    .unwrap();
    let days: Vec<_> = waiting(&w)
        .await
        .iter()
        .map(|d| (d.work_date.as_naive(), d.after.status))
        .collect();
    assert_eq!(days, [(nov(5), DayStatus::NotEmployed)]);

    // Employed earlier than the sheet knew, and not there on those seven work days.
    hired_on(&w, late, nov(1)).await;
    let found = waiting(&w).await;
    let of_late: Vec<_> = found.iter().filter(|d| d.employee.id == late).collect();
    assert_eq!(of_late.len(), 7);
    assert!(of_late.iter().all(|d| {
        d.against_employee && d.before.is_none() && d.after.status == DayStatus::Absent
    }));
    w.db.drop_database().await;
}

/// A changed hire date and a confirmation at the same moment: the confirmation waits and then sees
/// other numbers.
#[tokio::test]
async fn a_confirmation_waits_for_a_changed_date_of_service() {
    use people::service_dates::{ServiceDates, ServiceDaysChanged};
    let w = world().await;
    settle(&w).await;
    let key = header(&w, &w.owner).await.facts_key.unwrap();
    let dates = dates(&w);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    dates.before_change(&mut tx).await.unwrap();
    sqlx::query("UPDATE employees SET hire_date = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(w.staff_employee)
        .bind(nov(2))
        .execute(&mut *tx)
        .await
        .unwrap();
    let input = with_key(key);
    let mut confirming = Box::pin(confirm_input(&w, &w.hr, w.entity, MONTH, &input));
    let early = tokio::time::timeout(Duration::from_millis(500), &mut confirming).await;
    assert!(early.is_err(), "it waits for the change");
    let days = ServiceDaysChanged {
        employee_id: w.staff_employee,
        from: NaiveDate::from_ymd_opt(2020, 1, 1).unwrap(),
        to: Some(nov(1)),
    };
    dates.changed(&mut tx, days).await.unwrap();
    tx.commit().await.unwrap();
    let error = confirming.await.unwrap_err();
    assert_eq!(
        detail(&error),
        (ErrorCode::Conflict, "facts_key", "SHEET_CHANGED")
    );
    confirm(&w, &w.hr).await.unwrap();
    assert!(waiting(&w).await.is_empty());
    w.db.drop_database().await;
}

/// d415b-1: a difference left behind on a version that is no longer in force is refused, not a failure.
#[tokio::test]
async fn a_difference_of_a_reopened_sheet_is_not_settled() {
    let w = confirmed().await;
    manual_punch(&w, w.staff_employee, PunchDirection::In, instant(1, 8, 0)).await;
    let difference = waiting(&w).await.remove(0);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE time_sheets SET current_version_id = NULL WHERE tenant_id = $1 AND legal_entity_id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.entity)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    for kind in [
        SheetDifferenceAction::Add,
        SheetDifferenceAction::Ignore,
        SheetDifferenceAction::SettleOutside,
    ] {
        let error = settle_difference(&w, &w.hr, difference.id, &action(&difference, kind))
            .await
            .unwrap_err();
        assert_eq!(
            detail(&error),
            (ErrorCode::Conflict, "difference_id", "SHEET_REOPENED")
        );
    }
    w.db.drop_database().await;
}

async fn weekly_pattern(w: &World) -> Uuid {
    attendance::patterns::create(
        &w.module,
        &caller(&w.owner),
        &RequestMeta::default(),
        &WorkPatternInput {
            name_ar: "ساعات أسبوعية".into(),
            name_en: "Weekly hours".into(),
            kind: PatternKind::Open,
            color: None,
            note: None,
            work_days: Some(vec![7, 1, 2, 3, 4]),
            periods: None,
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
            open_mode: Some(OpenMode::Weekly),
            open_required_minutes: Some(2400),
            open_earliest: None,
            open_latest: None,
            ot_mode: Some(OvertimeMode::None),
            ot_min_minutes: None,
            ot_needs_assignment: None,
            daily_cap_minutes: None,
            is_default: None,
            apply_from: None,
        },
    )
    .await
    .unwrap()
    .id
}

// --- reopen ---------------------------------------------------------------------------------------

#[tokio::test]
async fn a_sheet_is_reopened_only_before_its_money_moved() {
    use ErrorCode::{Conflict, Forbidden, ValidationFailed};
    let w = world().await;
    let error = reopen(&w, &w.owner).await.unwrap_err();
    assert_eq!(detail(&error), (Conflict, "month", "NOT_CONFIRMED"));
    settle(&w).await;
    confirm(&w, &w.hr).await.unwrap();
    for who in [&w.manager, &w.staff] {
        assert_eq!(reopen(&w, who).await.unwrap_err().code, Forbidden);
    }
    let error = sheet::reopen(
        &w.module,
        &caller(&w.hr),
        &RequestMeta::default(),
        w.entity,
        MONTH,
        &SheetReopenInput {
            reason: "too short".into(),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(
        detail(&error),
        (ValidationFailed, "reason", "INVALID_LENGTH")
    );
    for state in [
        SheetPayRunState::Sent,
        SheetPayRunState::Approved,
        SheetPayRunState::Locked,
    ] {
        *w.runs.state.lock().unwrap() = state;
        let error = reopen(&w, &w.hr).await.unwrap_err();
        assert_eq!(detail(&error), (Conflict, "month", "PAYROLL_SENT"));
    }
    *w.runs.state.lock().unwrap() = SheetPayRunState::Calculated;
    let sheet = header(&w, &w.hr).await;
    assert_eq!(sheet.pay_run_state, SheetPayRunState::Calculated);

    // A waiting difference ends: its day counts in the sheet again.
    manual_punch(&w, w.staff_employee, PunchDirection::In, instant(1, 8, 0)).await;
    manual_punch(&w, w.staff_employee, PunchDirection::Out, instant(1, 17, 0)).await;
    assert_eq!(waiting(&w).await.len(), 1);
    let change = reopen(&w, &w.hr).await.unwrap();
    assert_eq!((change.status, change.version_no), (SheetStatus::Open, 1));
    assert!(waiting(&w).await.is_empty());
    assert_eq!(differences(&w, &w.owner, VOID).await.len(), 1);
    let sheet = header(&w, &w.hr).await;
    assert!(sheet.reopened && sheet.status == SheetStatus::Open);
    let totals = person(&w, &w.owner, w.staff_employee).await.totals;
    assert_eq!(totals.absent_days, 1, "he was present on the 1st now");
    // The decisions stayed.
    assert_eq!(sheet.counts.must_items, 0);
    assert_eq!(confirm(&w, &w.owner).await.unwrap().version_no, 2);
    let kinds: Vec<_> = sheet::history(&w.module, &caller(&w.hr), w.entity, MONTH)
        .await
        .unwrap()
        .items
        .iter()
        .map(|event| (event.kind, event.version_no))
        .collect();
    assert_eq!(
        kinds,
        [
            (SheetEventKind::Confirmed, Some(2)),
            (SheetEventKind::Reopened, Some(1)),
            (SheetEventKind::Confirmed, Some(1)),
        ]
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn reopening_and_settling_never_both_happen() {
    let w = confirmed().await;
    manual_punch(&w, w.staff_employee, PunchDirection::In, instant(1, 8, 0)).await;
    let difference = waiting(&w).await.remove(0);
    let input = action(&difference, SheetDifferenceAction::Add);
    let (opened, added) = tokio::join!(
        reopen(&w, &w.owner),
        settle_difference(&w, &w.hr, difference.id, &input)
    );
    match (opened, added) {
        (Ok(_), Err(error)) => assert_eq!(
            detail(&error),
            (ErrorCode::Conflict, "difference_id", "ALREADY_DECIDED")
        ),
        (Err(error), Ok(_)) => assert_eq!(
            detail(&error),
            (ErrorCode::Conflict, "differences", "DIFFERENCE_SETTLED")
        ),
        both => panic!("the same money twice, or nothing: {both:?}"),
    }
    w.db.drop_database().await;
}

// --- schedule -------------------------------------------------------------------------------------

#[tokio::test]
async fn the_schedule_of_a_confirmed_day_does_not_change() {
    let w = confirmed().await;
    let civil = CivilDate::from_naive;
    let weekly = weekly_pattern(&w).await;
    let assign = async |employee: Option<Uuid>, unit: Option<Uuid>, from: NaiveDate| {
        attendance::shifts::create_assignment(
            &w.module,
            &caller(&w.owner),
            &RequestMeta::default(),
            &ShiftAssignmentInput {
                shift_id: weekly,
                employee_id: employee,
                org_unit_id: unit,
                effective_from: civil(from),
                effective_to: None,
            },
        )
        .await
    };
    for (employee, unit) in [(Some(w.staff_employee), None), (None, Some(w.unit))] {
        let error = assign(employee, unit, nov(30)).await.unwrap_err();
        refused(&error, ErrorCode::Conflict, "SHEET_CONFIRMED");
    }
    // The other legal entity is open, and so are the days after the sheet.
    assign(Some(w.elsewhere), None, nov(30)).await.unwrap();
    let december = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
    assign(Some(w.staff_employee), None, december)
        .await
        .unwrap();

    let rule = async |from: NaiveDate, to: NaiveDate| {
        attendance::rules::create(
            &w.module,
            &caller(&w.owner),
            &RequestMeta::default(),
            &EmployeeRuleInput {
                employee_id: w.unit_employee,
                punch_exempt: true,
                deduction_exempt: false,
                ramadan_reduced: false,
                effective_from: civil(from),
                effective_to: Some(civil(to)),
                reason_code: RuleReason::Field,
                reason_text: None,
            },
        )
        .await
    };
    let error = rule(nov(29), december).await.unwrap_err();
    refused(&error, ErrorCode::Conflict, "SHEET_CONFIRMED");
    rule(december, december).await.unwrap();
    w.db.drop_database().await;
}

// --- the own month, the notice of open days, the sheets in reach ----------------------------------

#[tokio::test]
async fn everybody_reads_his_own_month() {
    let w = world().await;
    let month =
        async |who: &Principal, month: &str| sheet::my_month(&w.module, &caller(who), month).await;
    let mine = month(&w.staff, MONTH).await.unwrap();
    assert_eq!(mine.status, SheetStatus::Open);
    assert_eq!(mine.days.len(), 5);
    assert_eq!(
        (mine.days[0].work_date.as_naive(), mine.days[0].item_type),
        (nov(1), SheetItemType::Absence)
    );
    let as_hr_reads = person(&w, &w.owner, w.staff_employee).await.totals;
    assert_eq!(mine.totals, as_hr_reads);
    settle(&w).await;
    confirm(&w, &w.owner).await.unwrap();
    manual_punch(&w, w.staff_employee, PunchDirection::In, instant(1, 8, 0)).await;
    let mine = month(&w.staff, MONTH).await.unwrap();
    assert_eq!(mine.status, SheetStatus::Confirmed);
    assert!(mine.confirmed_at.is_some() && !mine.left_out);
    assert!(mine.differences.is_empty(), "nothing before it is added");
    let difference = waiting(&w).await.remove(0);
    let input = action(&difference, SheetDifferenceAction::Add);
    settle_difference(&w, &w.hr, difference.id, &input)
        .await
        .unwrap();
    let mine = month(&w.staff, MONTH).await.unwrap();
    assert_eq!(mine.differences.len(), 1);
    assert_eq!(mine.differences[0].added_to_month, "2026-12");
    let told = count(
        &w,
        "SELECT count(*) FROM notifications WHERE tenant_id = $1 AND kind = 'ATTENDANCE_DIFFERENCE_ADDED'",
    )
    .await;
    assert_eq!(told, 0, "payroll tells him when the salary is locked");

    let unlinked = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::Employee,
    )
    .await;
    let error = month(&unlinked, MONTH).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    for (text, code) in [("2026-13", "INVALID_FORMAT"), ("2027-01", "IN_THE_FUTURE")] {
        let error = month(&w.staff, text).await.unwrap_err();
        refused(&error, ErrorCode::ValidationFailed, code);
    }
    w.db.drop_database().await;
}

#[tokio::test]
async fn people_with_open_days_are_told_once_after_the_month() {
    let w = world().await;
    assert_eq!(month_end(&w, 11, 30).await.notices, 0);
    // The owner, the HR user and STAFF have an absence or a missing punch.
    assert_eq!(month_end(&w, 12, 2).await.notices, 3);
    assert_eq!(month_end(&w, 12, 3).await.notices, 0);
    assert_eq!(month_end(&w, 12, 11).await.notices, 0, "too late to ask");
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_list_names_only_the_sheets_in_reach() {
    let w = world().await;
    let list = async |who: &Principal| {
        sheet::sheets(&w.module, &caller(who), MONTH)
            .await
            .map(|list| {
                list.items
                    .into_iter()
                    .map(|item| (item.legal_entity_id, item.status, item.employees))
                    .collect::<Vec<_>>()
            })
    };
    let open = SheetStatus::Open;
    assert_eq!(
        list(&w.owner).await.unwrap(),
        [(w.entity, open, 5), (w.other_entity, open, 1)]
    );
    // The manager of one person; the HR user of the other legal entity; the HR user of one unit.
    assert_eq!(list(&w.manager).await.unwrap(), [(w.entity, open, 1)]);
    for (scope, entity) in [
        (DataScope::LegalEntity(w.other_entity), w.other_entity),
        (DataScope::OrgUnit(w.unit), w.entity),
    ] {
        let officer = member(
            w.db.migrator(),
            w.db.app_user(),
            w.tenant,
            &[("hr_officer", scope)],
        )
        .await;
        assert_eq!(list(&officer).await.unwrap(), [(entity, open, 1)]);
    }
    let error = list(&w.staff).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    // Another company sees nothing of this one.
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    assert!(list(&stranger).await.unwrap().is_empty());
    // Confirmed: the same people.
    settle(&w).await;
    confirm(&w, &w.owner).await.unwrap();
    assert_eq!(
        list(&w.manager).await.unwrap(),
        [(w.entity, SheetStatus::Confirmed, 1)]
    );
    for (month, code) in [("11-2026", "INVALID_FORMAT"), ("2027-01", "IN_THE_FUTURE")] {
        let error = sheet::sheets(&w.module, &caller(&w.owner), month)
            .await
            .unwrap_err();
        refused(&error, ErrorCode::ValidationFailed, code);
    }
    w.db.drop_database().await;
}

#[tokio::test]
async fn overtime_accepted_before_the_day_changed_does_not_count_in_the_year() {
    let w = world().await;
    settle(&w).await;
    let this_year = async || {
        row(&w, &w.owner, w.staff_employee, 4, SheetItemType::Overtime)
            .await
            .unwrap()
            .overtime
            .unwrap()
            .accepted_this_year_minutes
    };
    assert_eq!(this_year().await, 60);
    manual_punch(&w, w.staff_employee, PunchDirection::Out, instant(4, 19, 0)).await;
    assert_eq!(this_year().await, 0, "q410-3: the answer ended");
    w.db.drop_database().await;
}

/// T-0284: a month confirmed while he was exempt from punching keeps what was decided on it, and counts none of it until the
/// exemption is taken back.
#[tokio::test]
async fn decisions_wait_while_he_is_exempt_from_punching() {
    let w = world().await;
    let he = w.staff_employee;
    settle(&w).await;
    for (day, item, decision) in [
        (2, SheetItemType::Policy, SheetDecisionCode::Waived),
        (3, SheetItemType::MissingPunch, SheetDecisionCode::NotWorked),
    ] {
        let item = row(&w, &w.owner, he, day, item).await.unwrap();
        let decision = SheetDecisionInput {
            reason: Some(REASON.into()),
            ..answer(&item, decision)
        };
        decide(&w, &w.owner, vec![decision]).await.unwrap();
    }
    let before = person(&w, &w.owner, he).await.totals;
    // An hour over on Sunday 6 December, whose row says what was accepted in the year: the hour of November.
    let december = |hour| instant(30, hour, 0) + chrono::Duration::days(6);
    manual_punch(&w, he, PunchDirection::In, december(8)).await;
    manual_punch(&w, he, PunchDirection::Out, december(18)).await;
    let this_year = async || {
        let filter = ItemFilter {
            employee_id: Some(he),
            item_type: Some(SheetItemType::Overtime),
            ..ItemFilter::default()
        };
        let owner = caller(&w.owner);
        sheet::items(
            &w.module,
            &owner,
            w.entity,
            "2026-12",
            &filter,
            &page(10, None),
        )
        .await
        .unwrap()
        .items
        .remove(0)
        .overtime
        .unwrap()
        .accepted_this_year_minutes
    };
    assert_eq!(this_year().await, 60);

    let rule = EmployeeRuleInput {
        employee_id: he,
        punch_exempt: true,
        deduction_exempt: false,
        ramadan_reduced: false,
        effective_from: CivilDate::from_naive(nov(1)),
        effective_to: Some(CivilDate::from_naive(nov(30))),
        reason_code: RuleReason::Field,
        reason_text: None,
    };
    let (owner, meta) = (caller(&w.owner), RequestMeta::default());
    let rule = attendance::rules::create(&w.module, &owner, &meta, &rule)
        .await
        .unwrap();
    let exempt = person(&w, &w.owner, he).await.totals;
    assert_ne!(exempt, before);
    assert_eq!(this_year().await, 0);
    confirm(&w, &w.owner).await.unwrap();
    assert_eq!(person(&w, &w.owner, he).await.totals, exempt);
    assert_eq!(this_year().await, 0);

    // q1034-7: it is never taken back under a confirmed month, so the decisions always come back by a new confirmation.
    let error = attendance::rules::delete(&w.module, &owner, &meta, rule.id)
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "SHEET_CONFIRMED");
    reopen(&w, &w.owner).await.unwrap();
    attendance::rules::delete(&w.module, &owner, &meta, rule.id)
        .await
        .unwrap();
    assert_eq!(person(&w, &w.owner, he).await.totals, before);
    confirm(&w, &w.owner).await.unwrap();
    assert_eq!(person(&w, &w.owner, he).await.totals, before);
    assert_eq!(this_year().await, 60);
    w.db.drop_database().await;
}

#[tokio::test]
async fn another_company_reaches_no_confirmed_sheet() {
    let w = confirmed().await;
    manual_punch(&w, w.staff_employee, PunchDirection::In, instant(1, 8, 0)).await;
    let difference = waiting(&w).await.remove(0);
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    let add = action(&difference, SheetDifferenceAction::Add);
    for error in [
        confirm_input(&w, &stranger, w.entity, MONTH, &with_key("x".into()))
            .await
            .unwrap_err(),
        reopen(&w, &stranger).await.unwrap_err(),
        sheet::history(&w.module, &caller(&stranger), w.entity, MONTH)
            .await
            .unwrap_err(),
        settle_difference(&w, &stranger, difference.id, &add)
            .await
            .unwrap_err(),
        sheet::difference(&w.module, &caller(&stranger), difference.id)
            .await
            .unwrap_err(),
    ] {
        assert_eq!(error.code, ErrorCode::NotFound, "{error:?}");
    }
    w.db.drop_database().await;
}
