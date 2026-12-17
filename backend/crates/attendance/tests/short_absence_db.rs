//! T-0207 against a real PostgreSQL (TestDb): hours away inside a work day, from the request to the
//! monthly sheet. Approved hours are not counted as late, also on a confirmed month; payroll's own days
//! stay as they were; the company's limit warns or stops; taking back. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod sheet_world;

use access::testing::{member_with_role, tenant_with_roles};
use access::{DefaultRole, Principal};
use approvals::requests::{CancelInput, Decision, DecisionInput};
use attendance::sheet::{
    SheetDifferenceCause, SheetDifferenceStatus, SheetItem, SheetItemState, SheetItemType,
};
use attendance::short_absence::{
    self, PreviewQuery, ShortAbsence, ShortAbsenceEffect, ShortAbsenceFilter, ShortAbsenceInput,
    ShortAbsencePreview, ShortAbsenceProblem, ShortAbsenceStatus, ShortAbsenceWithdrawInput,
};
use audit::RequestMeta;
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use jobs::{Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{AppError, CivilDate, ErrorCode, Timestamp};
use serde_json::json;
use tenancy::settings;
use uuid::Uuid;

use sheet_world::*;

fn at(day: u32, hour: u32) -> Timestamp {
    Timestamp::from_datetime(instant(day, hour, 0))
}

fn input(employee: Option<Uuid>, day: u32, from: u32, to: u32) -> ShortAbsenceInput {
    ShortAbsenceInput {
        employee_id: employee,
        work_date: CivilDate::from_naive(nov(day)),
        starts_at: at(day, from),
        ends_at: at(day, to),
        reason: "  Synthetic appointment  ".into(),
    }
}

async fn send(
    w: &World,
    who: &Principal,
    input: &ShortAbsenceInput,
) -> Result<ShortAbsence, AppError> {
    short_absence::submit(&w.module, &caller(who), &RequestMeta::default(), input).await
}

async fn preview(
    w: &World,
    who: &Principal,
    employee: Option<Uuid>,
    day: u32,
    hours: Option<(u32, u32)>,
) -> ShortAbsencePreview {
    let query = PreviewQuery {
        employee_id: employee,
        work_date: CivilDate::from_naive(nov(day)),
        hours: hours.map(|(from, to)| (at(day, from), at(day, to))),
    };
    short_absence::preview(&w.module, &caller(who), &query)
        .await
        .unwrap()
}

async fn read(w: &World, id: Uuid) -> ShortAbsence {
    short_absence::get(&w.module, &caller(&w.hr), id)
        .await
        .unwrap()
}

async fn take_back(w: &World, who: &Principal, id: Uuid) -> Result<ShortAbsence, AppError> {
    let input = ShortAbsenceWithdrawInput {
        reason: REASON.into(),
    };
    short_absence::withdraw(&w.module, &caller(who), &RequestMeta::default(), id, &input).await
}

/// The manager approves; the worker applies it.
async fn approve(w: &World, absence: &ShortAbsence) {
    let engine = &w.module.approvals;
    let request = absence.approval_request_id.unwrap();
    let detail = approvals::requests::get(engine, &caller(&w.owner), request)
        .await
        .unwrap();
    let decision = DecisionInput {
        decision: Decision::Approve,
        activation: detail.request.activation,
        comment: None,
    };
    let meta = RequestMeta::default();
    approvals::requests::decide(engine, &caller(&w.manager), &meta, request, &decision)
        .await
        .unwrap();
    drain(w).await;
    assert_eq!(
        read(w, absence.id).await.status,
        ShortAbsenceStatus::Approved
    );
}

async fn drain(w: &World) {
    let mut registry = JobRegistry::new();
    let job = || attendance::decision::DECISION_JOB;
    let handler = attendance::decision::DecisionHandler {
        calendar: w.calendar.clone(),
    };
    registry
        .register_job(job(), handler, jobs::JobOptions::default())
        .unwrap();
    for event in [approvals::REQUEST_APPROVED, approvals::REQUEST_CANCELLED] {
        registry.subscribe(event, job(), Retry::UpTo(3)).unwrap();
    }
    let config = WorkerConfig::new("short-absence-test");
    let worker = Worker::new(w.db.app_worker().clone(), registry, config).unwrap();
    for _ in 0..20 {
        if worker.run_once().await.unwrap() == 0 {
            return;
        }
    }
    panic!("the queue did not drain");
}

/// The row of the 2nd, when he came 40 minutes late.
async fn late_day(w: &World) -> SheetItem {
    row(w, &w.hr, w.staff_employee, 2, SheetItemType::Policy)
        .await
        .unwrap()
}

#[tokio::test]
async fn approved_hours_settle_the_day_until_they_are_taken_back() {
    let w = world().await;
    set(&w, settings::LATE_DEDUCTION, json!("MINUTE_RATE")).await;

    // He looks first: the day, no limit, the month is open.
    let seen = preview(&w, &w.staff, None, 2, Some((8, 9))).await;
    assert_eq!((seen.minutes, seen.month_minutes), (Some(60), 0));
    assert_eq!((seen.limit_minutes, seen.over_limit), (None, false));
    assert!(!seen.limit_stops, "no limit stops nothing");
    assert_eq!(
        (seen.problem, seen.effect),
        (None, ShortAbsenceEffect::Sheet)
    );
    assert_eq!(seen.periods.len(), 1);
    assert_eq!(
        (seen.periods[0].starts_at, seen.periods[0].ends_at),
        (at(2, 8), at(2, 17))
    );

    let asked = send(&w, &w.staff, &input(None, 2, 8, 9)).await.unwrap();
    assert_eq!(asked.employee_id, w.staff_employee);
    assert_eq!(asked.status, ShortAbsenceStatus::Pending);
    assert_eq!((asked.minutes, asked.month_minutes), (60, 60));
    assert_eq!(asked.reason, "Synthetic appointment");
    // While it waits the minutes count, and HR sees that something waits.
    let before = late_day(&w).await;
    assert_eq!((before.late_minutes, before.deducted_minutes), (40, 40));
    assert_eq!(before.excused_minutes, 0);
    assert_eq!(before.short_absences.len(), 1);
    assert_eq!(before.short_absences[0].status, ShortAbsenceStatus::Pending);

    approve(&w, &asked).await;
    let after = late_day(&w).await;
    assert_eq!(after.state, SheetItemState::Settled);
    assert_eq!((after.late_minutes, after.deducted_minutes), (0, 0));
    assert_eq!(after.excused_minutes, 40);
    assert_eq!(after.short_absences[0].id, asked.id);
    let totals = person(&w, &w.hr, w.staff_employee).await.totals;
    assert_eq!((totals.late_minutes, totals.excused_minutes), (0, 40));
    // His own days still show the punches as they were, with what the absence covers beside them.
    let second = CivilDate::from_naive(nov(2));
    let live = attendance::report::employee_days(
        &w.module,
        &caller(&w.hr),
        w.staff_employee,
        second,
        second,
    )
    .await
    .unwrap();
    assert_eq!(live.totals.late_minutes, 40);
    assert_eq!(live.days[0].excused_minutes, Some(40));

    // Taken back: not by his manager, not by himself once it began, by HR once.
    let error = take_back(&w, &w.manager, asked.id).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let error = take_back(&w, &w.staff, asked.id).await.unwrap_err();
    refused(&error, ErrorCode::Forbidden, "OWN_RECORD");
    let gone = take_back(&w, &w.hr, asked.id).await.unwrap();
    assert_eq!(gone.status, ShortAbsenceStatus::Withdrawn);
    let withdrawal = gone.withdrawal.clone().unwrap();
    assert_eq!(withdrawal.withdrawn_by_membership_id, w.hr.membership_id);
    assert_eq!(withdrawal.reason, REASON);
    assert_eq!(take_back(&w, &w.owner, asked.id).await.unwrap(), gone);
    let counted = late_day(&w).await;
    assert_eq!((counted.late_minutes, counted.excused_minutes), (40, 0));
    assert!(counted.short_absences.is_empty());
    for (query, expected) in [
        (
            "SELECT count(*) FROM notifications WHERE tenant_id = $1 AND kind = 'SHORT_ABSENCE_WITHDRAWN'",
            1,
        ),
        (
            "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action LIKE 'time.short_absence.%'",
            3,
        ),
        // Neither reason is in the audit log.
        (
            "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action LIKE 'time.short_absence.%' \
             AND concat(before_data, after_data) ~ 'reason|appointment'",
            0,
        ),
    ] {
        assert_eq!(count(&w, query).await, expected, "{query}");
    }
    w.db.drop_database().await;
}

#[tokio::test]
async fn on_a_confirmed_month_it_is_a_difference() {
    let w = world().await;
    set(&w, settings::LATE_DEDUCTION, json!("MINUTE_RATE")).await;
    settle(&w).await;
    confirm(&w, &w.hr).await.unwrap();

    // HR asks for him after the month was confirmed.
    let him = Some(w.staff_employee);
    let seen = preview(&w, &w.hr, him, 2, Some((8, 9))).await;
    assert_eq!(seen.effect, ShortAbsenceEffect::LaterDifference);
    let asked = send(&w, &w.hr, &input(him, 2, 8, 9)).await.unwrap();
    assert!(waiting(&w).await.is_empty(), "nothing before the approval");
    approve(&w, &asked).await;
    let found = waiting(&w).await;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].cause, SheetDifferenceCause::ShortAbsence);
    assert_eq!(found[0].before.as_ref().unwrap().late_minutes, 40);
    assert_eq!(
        (found[0].after.late_minutes, found[0].after.excused_minutes),
        (0, 40)
    );
    assert!(!found[0].against_employee);
    // Taken back: the day pays what was confirmed, so nothing is left to decide.
    take_back(&w, &w.hr, asked.id).await.unwrap();
    assert!(waiting(&w).await.is_empty());
    let void = differences(&w, &w.owner, SheetDifferenceStatus::Void).await;
    assert_eq!(void.len(), 1);

    // Approved before the confirmation: stored with the day.
    reopen(&w, &w.hr).await.unwrap();
    let asked = send(&w, &w.hr, &input(him, 2, 8, 9)).await.unwrap();
    approve(&w, &asked).await;
    settle(&w).await;
    confirm(&w, &w.hr).await.unwrap();
    let totals = person(&w, &w.hr, w.staff_employee).await.totals;
    assert_eq!((totals.late_minutes, totals.excused_minutes), (0, 40));
    assert_eq!(late_day(&w).await.excused_minutes, 40);
    take_back(&w, &w.hr, asked.id).await.unwrap();
    let found = waiting(&w).await;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].after.late_minutes, 40);
    assert!(found[0].against_employee);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_request_must_fit_the_day_and_the_person() {
    use ErrorCode::{Conflict, Forbidden, ValidationFailed};
    let w = world().await;
    w.calendar.holidays.lock().unwrap().insert(nov(9));
    for (day, from, to, code) in [
        (6, 8, 9, "NOT_A_WORK_DAY"),
        (9, 8, 9, "NOT_A_WORK_DAY"),
        (8, 18, 19, "OUTSIDE_WORK_HOURS"),
        (8, 8, 17, "WHOLE_DAY"),
        (8, 10, 9, "BEFORE_START"),
    ] {
        let error = send(&w, &w.staff, &input(None, day, from, to))
            .await
            .unwrap_err();
        refused(&error, ValidationFailed, code);
    }
    let seen = preview(&w, &w.staff, None, 6, None).await;
    assert!(seen.periods.is_empty());
    assert_eq!(seen.problem, Some(ShortAbsenceProblem::NotAWorkDay));
    let wrong_day = ShortAbsenceInput {
        work_date: CivilDate::from_naive(nov(5)),
        ..input(None, 8, 8, 9)
    };
    let error = send(&w, &w.staff, &wrong_day).await.unwrap_err();
    refused(&error, ValidationFailed, "OUTSIDE_WORK_DATE");
    let march = |hour| {
        let at: DateTime<Utc> = Utc.with_ymd_and_hms(2027, 3, 1, hour, 0, 0).unwrap();
        Timestamp::from_datetime(at)
    };
    let far = ShortAbsenceInput {
        work_date: CivilDate::from_naive(NaiveDate::from_ymd_opt(2027, 3, 1).unwrap()),
        starts_at: march(5),
        ends_at: march(6),
        ..input(None, 8, 8, 9)
    };
    let error = send(&w, &w.staff, &far).await.unwrap_err();
    refused(&error, ValidationFailed, "TOO_FAR_AHEAD");

    // Only the part inside the work hours counts; two of one day must not meet or fill it.
    let first = send(&w, &w.staff, &input(None, 8, 6, 10)).await.unwrap();
    assert_eq!(first.minutes, 120);
    let error = send(&w, &w.staff, &input(None, 8, 9, 11))
        .await
        .unwrap_err();
    refused(&error, Conflict, "OVERLAPS");
    let error = send(&w, &w.staff, &input(None, 8, 10, 17))
        .await
        .unwrap_err();
    refused(&error, ValidationFailed, "WHOLE_DAY");

    // Whom: himself, or anybody in reach for HR. Reading: the manager his team, the employee himself.
    let manager = Some(w.manager_employee);
    let error = send(&w, &w.staff, &input(manager, 10, 8, 9))
        .await
        .unwrap_err();
    assert_eq!(error.code, Forbidden);
    let of_manager = send(&w, &w.hr, &input(manager, 10, 8, 9)).await.unwrap();
    let error = short_absence::get(&w.module, &caller(&w.staff), of_manager.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, Forbidden);
    let seen_by = async |who: &Principal| {
        let filter = ShortAbsenceFilter::default();
        short_absence::list(&w.module, &caller(who), filter, &page(50, None))
            .await
            .unwrap()
            .items
            .len()
    };
    assert_eq!((seen_by(&w.hr).await, seen_by(&w.staff).await), (2, 1));
    assert!(
        short_absence::get(&w.module, &caller(&w.manager), first.id)
            .await
            .is_ok()
    );
    // One that waits is cancelled in its request, not taken back.
    let error = take_back(&w, &w.hr, first.id).await.unwrap_err();
    refused(&error, Conflict, "NOT_APPROVED");

    // Another company finds nothing.
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::HrAdmin,
    )
    .await;
    let error = short_absence::get(&w.module, &caller(&stranger), first.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = take_back(&w, &stranger, first.id).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    assert_eq!(seen_by(&stranger).await, 0);
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_monthly_limit_warns_or_stops() {
    let w = world().await;
    set(&w, settings::SHORT_ABSENCE_MONTH_MINUTES, json!(180)).await;
    let first = send(&w, &w.staff, &input(None, 8, 8, 10)).await.unwrap();
    assert_eq!((first.limit_minutes, first.over_limit), (Some(180), false));
    // The default warns: he and his approver see it.
    let second = send(&w, &w.staff, &input(None, 10, 8, 10)).await.unwrap();
    assert_eq!((second.month_minutes, second.over_limit), (240, true));

    set(&w, settings::SHORT_ABSENCE_OVER_LIMIT, json!("STOP")).await;
    let third = input(None, 11, 8, 9);
    let seen = preview(&w, &w.staff, None, 11, Some((8, 9))).await;
    assert_eq!(seen.problem, Some(ShortAbsenceProblem::MonthlyLimit));
    assert_eq!((seen.month_minutes, seen.over_limit), (240, true));
    // He is told before he fills in the hours (T-0230).
    assert!(preview(&w, &w.staff, None, 11, None).await.limit_stops);
    let error = send(&w, &w.staff, &third).await.unwrap_err();
    refused(&error, ErrorCode::Conflict, "MONTHLY_LIMIT");

    // He cancels the first one: its minutes are free again. The limit itself is allowed.
    approvals::requests::cancel(
        &w.module.approvals,
        &caller(&w.staff),
        &RequestMeta::default(),
        first.approval_request_id.unwrap(),
        &CancelInput { comment: None },
    )
    .await
    .unwrap();
    drain(&w).await;
    assert_eq!(
        read(&w, first.id).await.status,
        ShortAbsenceStatus::Cancelled
    );
    let third = send(&w, &w.staff, &third).await.unwrap();
    assert_eq!((third.month_minutes, third.over_limit), (180, false));

    // Two at once for the last hour: one of them gets it.
    set(&w, settings::SHORT_ABSENCE_MONTH_MINUTES, json!(240)).await;
    let (one, two) = (input(None, 12, 8, 9), input(None, 15, 8, 9));
    let (one, two) = tokio::join!(send(&w, &w.staff, &one), send(&w, &w.staff, &two));
    assert!(one.is_ok() != two.is_ok(), "{one:?} {two:?}");
    let error = one.and(two).unwrap_err();
    refused(&error, ErrorCode::Conflict, "MONTHLY_LIMIT");
    w.db.drop_database().await;
}
