//! T-0207 slice 2 against a real PostgreSQL (TestDb): overtime asked for on one day, from the request to HR's
//! answer on the monthly sheet. The smaller of the approved and the worked minutes is offered; an answer ends
//! when its request comes or goes; on a confirmed month that is a difference. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod sheet_world;

use access::testing::{member_with_role, tenant_with_roles};
use access::{DefaultRole, Principal};
use approvals::requests::{CancelInput, Decision, DecisionInput};
use attendance::LeaveSpan;
use attendance::overtime_request::{
    self, OvertimePreviewQuery, OvertimeRequest, OvertimeRequestEffect, OvertimeRequestFilter,
    OvertimeRequestInput, OvertimeRequestPreview, OvertimeRequestProblem, OvertimeRequestStatus,
    OvertimeRequestWithdrawInput,
};
use attendance::sheet::{
    SheetDecisionCode, SheetDecisionInput, SheetDifferenceAction, SheetDifferenceCause,
    SheetDifferenceInput, SheetItem, SheetItemState, SheetItemType,
};
use audit::RequestMeta;
use chrono::NaiveDate;
use jobs::{Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{AppError, CivilDate, ErrorCode};
use serde_json::json;
use tenancy::settings;
use uuid::Uuid;

use sheet_world::*;

fn input(employee: Option<Uuid>, day: u32, minutes: i64) -> OvertimeRequestInput {
    OvertimeRequestInput {
        employee_id: employee,
        work_date: CivilDate::from_naive(nov(day)),
        minutes,
        reason: "  Synthetic stocktaking  ".into(),
    }
}

async fn send(
    w: &World,
    who: &Principal,
    input: &OvertimeRequestInput,
) -> Result<OvertimeRequest, AppError> {
    overtime_request::submit(&w.module, &caller(who), &RequestMeta::default(), input).await
}

async fn preview(
    w: &World,
    who: &Principal,
    employee: Option<Uuid>,
    day: u32,
    minutes: Option<i64>,
) -> OvertimeRequestPreview {
    let query = OvertimePreviewQuery {
        employee_id: employee,
        work_date: CivilDate::from_naive(nov(day)),
        minutes,
    };
    overtime_request::preview(&w.module, &caller(who), &query)
        .await
        .unwrap()
}

async fn read(w: &World, id: Uuid) -> OvertimeRequest {
    overtime_request::get(&w.module, &caller(&w.hr), id)
        .await
        .unwrap()
}

async fn take_back(w: &World, who: &Principal, id: Uuid) -> Result<OvertimeRequest, AppError> {
    let input = OvertimeRequestWithdrawInput {
        reason: REASON.into(),
    };
    overtime_request::withdraw(&w.module, &caller(who), &RequestMeta::default(), id, &input).await
}

/// `who` answers the request; the worker applies it.
async fn answer_as(
    w: &World,
    who: &Principal,
    request: &OvertimeRequest,
    decision: Decision,
) -> Result<(), AppError> {
    let engine = &w.module.approvals;
    let approval = request.approval_request_id.unwrap();
    let detail = approvals::requests::get(engine, &caller(&w.owner), approval)
        .await
        .unwrap();
    let decision = DecisionInput {
        decision,
        activation: detail.request.activation,
        comment: (decision != Decision::Approve).then(|| REASON.to_owned()),
    };
    let meta = RequestMeta::default();
    approvals::requests::decide(engine, &caller(who), &meta, approval, &decision).await?;
    drain(w).await;
    Ok(())
}

async fn approve(w: &World, request: &OvertimeRequest) {
    answer_as(w, &w.manager, request, Decision::Approve)
        .await
        .unwrap();
    assert_eq!(
        read(w, request.id).await.status,
        OvertimeRequestStatus::Approved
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
    for event in [
        approvals::REQUEST_APPROVED,
        approvals::REQUEST_REJECTED,
        approvals::REQUEST_CANCELLED,
    ] {
        registry.subscribe(event, job(), Retry::UpTo(3)).unwrap();
    }
    let config = WorkerConfig::new("overtime-request-test");
    let worker = Worker::new(w.db.app_worker().clone(), registry, config).unwrap();
    for _ in 0..20 {
        if worker.run_once().await.unwrap() == 0 {
            return;
        }
    }
    panic!("the queue did not drain");
}

/// The overtime row of the 4th: he left one hour after the shift.
async fn the_hour(w: &World) -> SheetItem {
    row(w, &w.hr, w.staff_employee, 4, SheetItemType::Overtime)
        .await
        .unwrap()
}

fn accept(item: &SheetItem, minutes: i64, reason: Option<&str>) -> SheetDecisionInput {
    SheetDecisionInput {
        accepted_minutes: Some(minutes),
        reason: reason.map(str::to_owned),
        ..answer(item, SheetDecisionCode::Accepted)
    }
}

/// (accepted, waiting) overtime minutes of his month.
async fn month(w: &World) -> (i64, i64) {
    let totals = person(w, &w.hr, w.staff_employee).await.totals;
    (
        totals.overtime_accepted_minutes,
        totals.overtime_waiting_minutes,
    )
}

#[tokio::test]
async fn hr_is_offered_the_smaller_of_approved_and_worked() {
    let w = world().await;
    // He looks first: an hour was counted, the month is open.
    let seen = preview(&w, &w.staff, None, 4, Some(180)).await;
    assert_eq!(
        (seen.worked_minutes, seen.min_minutes),
        (Some(60), Some(30))
    );
    assert!(!seen.counted_without_request);
    assert_eq!(
        (seen.problem, seen.effect),
        (None, OvertimeRequestEffect::Sheet)
    );

    let asked = send(&w, &w.staff, &input(None, 4, 180)).await.unwrap();
    assert_eq!(asked.employee_id, w.staff_employee);
    assert_eq!(asked.status, OvertimeRequestStatus::Pending);
    assert_eq!((asked.minutes, asked.worked_minutes), (180, Some(60)));
    assert_eq!(asked.reason, "Synthetic stocktaking");
    // It waits: HR sees it beside the hour, and nothing is offered because of it.
    let before = the_hour(&w).await;
    let overtime = before.overtime.unwrap();
    assert_eq!(
        (overtime.minutes, overtime.requested_minutes),
        (60, None::<i64>)
    );
    assert_eq!(before.overtime_requests.len(), 1);
    assert_eq!(
        before.overtime_requests[0].status,
        OvertimeRequestStatus::Pending
    );

    // Nobody approves his own.
    assert!(
        answer_as(&w, &w.staff, &asked, Decision::Approve)
            .await
            .is_err()
    );
    assert_eq!(
        read(&w, asked.id).await.status,
        OvertimeRequestStatus::Pending
    );
    approve(&w, &asked).await;
    // Three hours approved, one worked: one is offered. The approval alone accepts nothing.
    let hour = the_hour(&w).await;
    assert_eq!(hour.state, SheetItemState::Open);
    let overtime = hour.overtime.unwrap();
    assert_eq!(
        (overtime.requested_minutes, overtime.offered_minutes),
        (Some(180), 60)
    );
    assert_eq!(month(&w).await, (0, 60));
    // A page from before the approval is refused.
    let error = decide(&w, &w.hr, vec![accept(&before, 60, None)])
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "DAY_CHANGED");
    decide(&w, &w.hr, vec![accept(&hour, 60, None)])
        .await
        .unwrap();
    assert_eq!(month(&w).await, (60, 0));

    // Taken back: not by his manager, not by himself once the day has come, by HR once.
    let error = take_back(&w, &w.manager, asked.id).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let error = take_back(&w, &w.staff, asked.id).await.unwrap_err();
    refused(&error, ErrorCode::Forbidden, "OWN_RECORD");
    let gone = take_back(&w, &w.hr, asked.id).await.unwrap();
    assert_eq!(gone.status, OvertimeRequestStatus::Withdrawn);
    assert_eq!(gone.withdrawal.clone().unwrap().reason, REASON);
    assert_eq!(take_back(&w, &w.owner, asked.id).await.unwrap(), gone);
    // What HR accepted because of it is not accepted any more.
    assert_eq!(month(&w).await, (0, 60));
    let open = the_hour(&w).await;
    assert_eq!((open.state, open.day_changed), (SheetItemState::Open, true));
    assert!(open.overtime_requests.is_empty());

    // Asked again for less than he worked: the rest needs a reason of HR.
    let less = send(&w, &w.staff, &input(None, 4, 45)).await.unwrap();
    approve(&w, &less).await;
    let hour = the_hour(&w).await;
    assert_eq!(hour.overtime.unwrap().offered_minutes, 45);
    let error = decide(&w, &w.hr, vec![accept(&hour, 60, None)])
        .await
        .unwrap_err();
    refused(&error, ErrorCode::ValidationFailed, "REASON_REQUIRED");
    decide(&w, &w.hr, vec![accept(&hour, 45, None)])
        .await
        .unwrap();
    let totals = person(&w, &w.hr, w.staff_employee).await.totals;
    assert_eq!(
        (
            totals.overtime_accepted_minutes,
            totals.overtime_refused_minutes,
            totals.overtime_waiting_minutes
        ),
        (45, 15, 0)
    );
    for (query, expected) in [
        (
            "SELECT count(*) FROM notifications WHERE tenant_id = $1 AND kind = 'OVERTIME_REQUEST_WITHDRAWN'",
            1,
        ),
        // Two sent, two approved, one taken back.
        (
            "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action LIKE 'time.overtime_request.%'",
            5,
        ),
        // No reason is in the audit log.
        (
            "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action LIKE 'time.overtime_request.%' \
             AND concat(before_data, after_data) ~ 'reason|stocktaking'",
            0,
        ),
    ] {
        assert_eq!(count(&w, query).await, expected, "{query}");
    }
    w.db.drop_database().await;
}

#[tokio::test]
async fn on_a_confirmed_month_it_is_a_difference_only_where_the_answer_could_change() {
    let w = world().await;
    let hour = the_hour(&w).await;
    let no = SheetDecisionInput {
        reason: Some(REASON.into()),
        ..answer(&hour, SheetDecisionCode::Refused)
    };
    decide(&w, &w.hr, vec![no]).await.unwrap();
    settle(&w).await;
    confirm(&w, &w.hr).await.unwrap();

    // A refused hour, asked for and approved after the confirmation.
    let him = Some(w.staff_employee);
    let seen = preview(&w, &w.hr, him, 4, Some(45)).await;
    assert_eq!(seen.effect, OvertimeRequestEffect::LaterDifference);
    let asked = send(&w, &w.hr, &input(him, 4, 45)).await.unwrap();
    assert!(waiting(&w).await.is_empty(), "nothing before the approval");
    approve(&w, &asked).await;
    let found = waiting(&w).await;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].cause, SheetDifferenceCause::OvertimeRequest);
    let after = &found[0].after;
    assert_eq!(
        (
            after.overtime_waiting_minutes,
            after.overtime_requested_minutes
        ),
        (60, Some(45))
    );
    let add = |minutes: i64, facts_key: &str, reason: Option<&str>| SheetDifferenceInput {
        action: SheetDifferenceAction::Add,
        accepted_minutes: Some(minutes),
        reason: reason.map(str::to_owned),
        facts_key: facts_key.to_owned(),
        salary_month: None,
    };
    let key = &found[0].facts_key;
    let error = settle_difference(&w, &w.hr, found[0].id, &add(60, key, None))
        .await
        .unwrap_err();
    refused(&error, ErrorCode::ValidationFailed, "REQUIRED");
    let settled = settle_difference(&w, &w.hr, found[0].id, &add(45, key, None))
        .await
        .unwrap();
    assert_eq!(settled.after.overtime_accepted_minutes, 45);
    assert!(!settled.against_employee);
    assert!(waiting(&w).await.is_empty());

    // Taken back after that: the minutes wait again, measured against what was settled.
    take_back(&w, &w.hr, asked.id).await.unwrap();
    let found = waiting(&w).await;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].before.as_ref(), Some(&settled.after));
    assert_eq!(found[0].after.overtime_accepted_minutes, 0);
    let none = add(0, &found[0].facts_key, Some(REASON));
    let settled = settle_difference(&w, &w.hr, found[0].id, &none)
        .await
        .unwrap();
    assert!(settled.against_employee);
    assert!(waiting(&w).await.is_empty());

    // Refused by the manager: nothing happens.
    let again = send(&w, &w.hr, &input(him, 4, 60)).await.unwrap();
    answer_as(&w, &w.manager, &again, Decision::Reject)
        .await
        .unwrap();
    assert_eq!(
        read(&w, again.id).await.status,
        OvertimeRequestStatus::Rejected
    );
    assert!(waiting(&w).await.is_empty());
    w.db.drop_database().await;
}

/// HR had accepted the whole hour: neither an approval that comes later nor its withdrawal pays or takes anything.
#[tokio::test]
async fn a_request_for_an_hour_already_accepted_changes_nothing() {
    let w = world().await;
    settle(&w).await;
    confirm(&w, &w.hr).await.unwrap();
    let asked = send(&w, &w.staff, &input(None, 4, 120)).await.unwrap();
    approve(&w, &asked).await;
    assert!(waiting(&w).await.is_empty());
    assert_eq!(month(&w).await, (60, 0));
    take_back(&w, &w.hr, asked.id).await.unwrap();
    assert!(waiting(&w).await.is_empty());
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_request_must_fit_the_day_and_the_person() {
    use ErrorCode::{Conflict, Forbidden, NotFound, ValidationFailed};
    let w = world().await;
    w.calendar.approved.lock().unwrap().push(LeaveSpan {
        employee_id: w.staff_employee,
        start: nov(8),
        end: nov(8),
        leave_type_code: "annual".into(),
        half: None,
    });
    for (day, minutes, code) in [
        (8, 60, "ON_LEAVE"),
        (10, 29, "BELOW_MINIMUM"),
        (10, 0, "INVALID_VALUE"),
        (10, 1_441, "INVALID_VALUE"),
    ] {
        let error = send(&w, &w.staff, &input(None, day, minutes))
            .await
            .unwrap_err();
        refused(&error, ValidationFailed, code);
    }
    let on = |year, month, day| OvertimeRequestInput {
        work_date: CivilDate::from_naive(NaiveDate::from_ymd_opt(year, month, day).unwrap()),
        ..input(None, 10, 60)
    };
    for (request, code) in [
        (on(2019, 12, 31), "NOT_COUNTED"),
        (on(2027, 3, 1), "TOO_FAR_AHEAD"),
    ] {
        let error = send(&w, &w.staff, &request).await.unwrap_err();
        refused(&error, ValidationFailed, code);
    }

    // Before the work, on a rest day: nothing was counted yet. He may take it back while the day is ahead.
    let ahead = send(&w, &w.staff, &on(2026, 12, 18)).await.unwrap();
    assert_eq!(ahead.worked_minutes, None);
    approve(&w, &ahead).await;
    assert_eq!(
        take_back(&w, &w.staff, ahead.id).await.unwrap().status,
        OvertimeRequestStatus::Withdrawn
    );

    // One a day, also for two calls at once.
    let (one, two) = (input(None, 10, 60), input(None, 10, 90));
    let (one, two) = tokio::join!(send(&w, &w.staff, &one), send(&w, &w.staff, &two));
    assert!(one.is_ok() != two.is_ok(), "{one:?} {two:?}");
    let first = one.as_ref().or(two.as_ref()).unwrap().clone();
    let error = one.and(two).unwrap_err();
    refused(&error, Conflict, "ALREADY_ASKED");
    let seen = preview(&w, &w.staff, None, 10, None).await;
    assert_eq!(seen.problem, Some(OvertimeRequestProblem::AlreadyAsked));
    // One that waits is cancelled in its request, not taken back; then the day is free again.
    let error = take_back(&w, &w.hr, first.id).await.unwrap_err();
    refused(&error, Conflict, "NOT_APPROVED");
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
        OvertimeRequestStatus::Cancelled
    );
    send(&w, &w.staff, &input(None, 10, 60)).await.unwrap();

    // Whom: himself, or anybody in reach for HR.
    let manager = Some(w.manager_employee);
    let error = send(&w, &w.staff, &input(manager, 10, 60))
        .await
        .unwrap_err();
    assert_eq!(error.code, Forbidden);
    let of_manager = send(&w, &w.hr, &input(manager, 10, 60)).await.unwrap();
    let error = overtime_request::get(&w.module, &caller(&w.staff), of_manager.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, Forbidden);
    let seen_by = async |who: &Principal| {
        let filter = OvertimeRequestFilter::default();
        overtime_request::list(&w.module, &caller(who), filter, &page(50, None))
            .await
            .unwrap()
            .items
            .len()
    };
    assert_eq!((seen_by(&w.hr).await, seen_by(&w.staff).await), (4, 3));

    // A company whose salaries do not read the sheet is told so.
    set(&w, settings::ATTENDANCE_SOURCE, json!("LIVE")).await;
    let seen = preview(&w, &w.staff, None, 11, Some(60)).await;
    assert_eq!(seen.effect, OvertimeRequestEffect::EnteredByHand);

    // Another company finds nothing.
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::HrAdmin,
    )
    .await;
    let error = overtime_request::get(&w.module, &caller(&stranger), first.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, NotFound);
    let error = take_back(&w, &stranger, first.id).await.unwrap_err();
    assert_eq!(error.code, NotFound);
    assert_eq!(seen_by(&stranger).await, 0);
    w.db.drop_database().await;
}
