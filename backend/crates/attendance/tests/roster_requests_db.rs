//! T-0262 slice 3 against a real PostgreSQL (TestDb): a roster change that removes or replaces the published
//! shift of a day closes the overtime requests and short absences that wait on it (approval cancelled with the
//! reason, requester told, audited) and lists the approved ones without changing them. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod sheet_world;

use access::Principal;
use approvals::requests::{Decision, DecisionInput, HistoryEvent, RequestStatus};
use attendance::book::AssignmentKind;
use attendance::compute::local_instant;
use attendance::overtime_request::{
    self, OvertimeRequest, OvertimeRequestInput, OvertimeRequestStatus,
};
use attendance::roster::{
    self, RosterChangeInput, RosterPublishInput, RosterPublishResult, RosterScopeInput,
    RosterUnpublishInput,
};
use attendance::roster_requests::{
    RosterAffectedRequest, RosterRequestKind, RosterRequestStatus, SHIFT_REMOVED,
};
use attendance::shifts::{self, ShiftAssignmentInput, ShiftInput};
use attendance::short_absence::{self, ShortAbsence, ShortAbsenceInput, ShortAbsenceStatus};
use audit::RequestMeta;
use chrono::{NaiveDate, NaiveTime};
use jobs::{Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{CivilDate, Timestamp};
use uuid::Uuid;

use sheet_world::*;

/// A day of December 2026; the clock of the world stands on Friday the 11th, so the 13th on is the future
/// (Sunday the 13th to Thursday the 17th are work days of the company pattern, 08:00 to 17:00).
fn dec(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, day).unwrap()
}

fn civil(day: u32) -> CivilDate {
    CivilDate::from_naive(dec(day))
}

async fn ask_overtime(w: &World, who: &Principal, day: u32) -> OvertimeRequest {
    let input = OvertimeRequestInput {
        employee_id: None,
        work_date: civil(day),
        minutes: 60,
        reason: "Synthetic stocktaking".into(),
    };
    overtime_request::submit(&w.module, &caller(who), &RequestMeta::default(), &input)
        .await
        .unwrap()
}

/// One hour away from `hour` (Saudi time).
async fn ask_absence(w: &World, who: &Principal, day: u32, hour: u32) -> ShortAbsence {
    let at = |hour| {
        let time = NaiveTime::from_hms_opt(hour, 0, 0).unwrap();
        Timestamp::from_datetime(local_instant(dec(day), time))
    };
    let input = ShortAbsenceInput {
        employee_id: None,
        work_date: civil(day),
        starts_at: Some(at(hour)),
        ends_at: Some(at(hour + 1)),
        whole_day: false,
        reason: "Synthetic appointment".into(),
        reason_kind: None,
    };
    short_absence::submit(&w.module, &caller(who), &RequestMeta::default(), &input)
        .await
        .unwrap()
}

async fn overtime(w: &World, id: Uuid) -> OvertimeRequestStatus {
    overtime_request::get(&w.module, &caller(&w.hr), id)
        .await
        .unwrap()
        .status
}

async fn absence(w: &World, id: Uuid) -> ShortAbsenceStatus {
    short_absence::get(&w.module, &caller(&w.hr), id)
        .await
        .unwrap()
        .status
}

/// The manager approves; the worker applies it.
async fn approve(w: &World, approval: Uuid) {
    let engine = &w.module.approvals;
    let detail = approvals::requests::get(engine, &caller(&w.owner), approval)
        .await
        .unwrap();
    let decision = DecisionInput {
        decision: Decision::Approve,
        activation: detail.request.activation,
        comment: None,
    };
    let meta = RequestMeta::default();
    approvals::requests::decide(engine, &caller(&w.manager), &meta, approval, &decision)
        .await
        .unwrap();
    drain(w).await;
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
    let config = WorkerConfig::new("roster-requests-test");
    let worker = Worker::new(w.db.app_worker().clone(), registry, config).unwrap();
    for _ in 0..20 {
        if worker.run_once().await.unwrap() == 0 {
            return;
        }
    }
    panic!("the queue did not drain");
}

/// A TEMPORARY draft of the staff employee: a rest day without a shift.
fn change(shift: Option<Uuid>, from: u32, to: u32, employee: Uuid) -> RosterChangeInput {
    RosterChangeInput {
        employee_ids: Some(vec![employee]),
        org_unit_id: None,
        kind: AssignmentKind::Temporary,
        shift_id: shift,
        custom_periods: None,
        rest_day: shift.is_none().then_some(true),
        from: civil(from),
        to: Some(civil(to)),
        weekdays: None,
        note: None,
        replace_overlaps: None,
        change_reason: None,
        work_location_id: None,
    }
}

async fn draft(w: &World, input: &RosterChangeInput) -> Uuid {
    roster::create_changes(&w.module, &caller(&w.hr), &RequestMeta::default(), input)
        .await
        .unwrap()
        .items[0]
        .id
}

fn scope(employee: Uuid) -> RosterScopeInput {
    RosterScopeInput {
        from: civil(13),
        to: civil(19),
        legal_entity_id: None,
        org_unit_id: None,
        shift_id: None,
        employee_ids: Some(vec![employee]),
        work_location_id: None,
        unassigned: None,
    }
}

async fn publish(w: &World, employee: Uuid) -> RosterPublishResult {
    let input = RosterPublishInput {
        from: civil(13),
        to: civil(19),
        legal_entity_id: None,
        org_unit_id: None,
        shift_id: None,
        employee_ids: Some(vec![employee]),
        work_location_id: None,
        unassigned: None,
        notify: Some(false),
        accept_legal_conflicts: None,
        legal_exception_reason: None,
    };
    roster::publish(&w.module, &caller(&w.hr), &RequestMeta::default(), &input)
        .await
        .unwrap()
}

fn listed(
    w: &World,
    id: Uuid,
    kind: RosterRequestKind,
    status: RosterRequestStatus,
    day: u32,
    approval: Option<Uuid>,
) -> RosterAffectedRequest {
    RosterAffectedRequest {
        request_id: id,
        kind,
        status,
        employee_id: w.staff_employee,
        work_date: civil(day),
        approval_request_id: approval,
    }
}

async fn evening(w: &World) -> Uuid {
    let input = ShiftInput {
        code: "EVE".into(),
        name_ar: "مسائية".into(),
        name_en: "Evening shift".into(),
        start_time: "14:00".into(),
        end_time: "22:00".into(),
        grace_minutes: 15,
        work_days: vec![7, 1, 2, 3, 4],
        is_default: false,
        active: true,
    };
    shifts::create(
        &w.module,
        &caller(&w.owner),
        &RequestMeta::default(),
        &input,
    )
    .await
    .unwrap()
    .id
}

/// How the approval request of a closed request ended: CANCELLED, by whom, with the reason on its last row.
async fn cancelled_for_the_shift(w: &World, approval: Uuid, by: &Principal) {
    let detail = approvals::requests::get(&w.module.approvals, &caller(&w.owner), approval)
        .await
        .unwrap();
    assert_eq!(detail.request.status, RequestStatus::Cancelled);
    let last = detail.history.last().unwrap();
    assert_eq!(last.event, HistoryEvent::Cancel);
    assert_eq!(last.reason.as_deref(), Some(SHIFT_REMOVED));
    assert_eq!(last.actor_membership_id, Some(by.membership_id));
}

#[tokio::test]
async fn a_published_rest_day_closes_what_waits_and_lists_what_was_approved() {
    let w = world().await;
    let waiting = ask_overtime(&w, &w.staff, 14).await;
    let approved = ask_overtime(&w, &w.staff, 15).await;
    approve(&w, approved.approval_request_id.unwrap()).await;
    assert_eq!(
        overtime(&w, approved.id).await,
        OvertimeRequestStatus::Approved
    );
    let away = ask_absence(&w, &w.staff, 16, 9).await;
    // Another day keeps its shift, so its request is not looked at.
    let untouched = ask_overtime(&w, &w.staff, 17).await;

    draft(&w, &change(None, 14, 16, w.staff_employee)).await;
    // A draft changes nothing, and the preview says what the publish will do.
    use RosterRequestKind::{Overtime, ShortAbsence};
    use RosterRequestStatus::{Approved, Pending};
    let expected = vec![
        listed(
            &w,
            waiting.id,
            Overtime,
            Pending,
            14,
            waiting.approval_request_id,
        ),
        listed(
            &w,
            away.id,
            ShortAbsence,
            Pending,
            16,
            away.approval_request_id,
        ),
        listed(
            &w,
            approved.id,
            Overtime,
            Approved,
            15,
            approved.approval_request_id,
        ),
    ];
    let preview = roster::preview(&w.module, &caller(&w.hr), &scope(w.staff_employee))
        .await
        .unwrap();
    let mut by_day = expected.clone();
    by_day.sort_by_key(|r| r.work_date.as_naive());
    assert_eq!(preview.affected_requests, by_day);
    assert_eq!(
        overtime(&w, waiting.id).await,
        OvertimeRequestStatus::Pending
    );
    assert_eq!(absence(&w, away.id).await, ShortAbsenceStatus::Pending);

    let done = publish(&w, w.staff_employee).await;
    assert_eq!((done.published, done.closed_requests), (1, 2));
    // Closed first (as PENDING: where they stood), then the approved one that was left.
    assert_eq!(done.affected_requests, expected);
    assert_eq!(
        overtime(&w, waiting.id).await,
        OvertimeRequestStatus::Cancelled
    );
    assert_eq!(absence(&w, away.id).await, ShortAbsenceStatus::Cancelled);
    assert_eq!(
        overtime(&w, approved.id).await,
        OvertimeRequestStatus::Approved
    );
    assert_eq!(
        overtime(&w, untouched.id).await,
        OvertimeRequestStatus::Pending
    );
    cancelled_for_the_shift(&w, waiting.approval_request_id.unwrap(), &w.hr).await;
    cancelled_for_the_shift(&w, away.approval_request_id.unwrap(), &w.hr).await;

    // He is told once per request, with the kind and the day only.
    let told = count(
        &w,
        "SELECT count(DISTINCT params ->> 'request_type_code') FROM notifications \
         WHERE tenant_id = $1 AND kind = 'REQUEST_CLOSED_SHIFT_REMOVED' \
           AND params ->> 'request_type_code' IN ('overtime_request', 'short_absence') \
           AND params ->> 'due_date' IN ('2026-12-14', '2026-12-16')",
    )
    .await;
    assert_eq!(told, 2);
    let everybody = count(
        &w,
        "SELECT count(*) FROM notifications WHERE tenant_id = $1 AND kind = 'REQUEST_CLOSED_SHIFT_REMOVED'",
    )
    .await;
    assert_eq!(everybody, 2);
    // Audited: each closed request with the reason, and the roster batch with both lists.
    let closed = count(
        &w,
        "SELECT count(*) FROM audit_events WHERE tenant_id = $1 \
           AND action IN ('time.overtime_request.close', 'time.short_absence.close') \
           AND after_data ->> 'reason' = 'SHIFT_REMOVED' AND after_data ->> 'status' = 'CANCELLED' \
           AND actor_membership_id IS NOT NULL",
    )
    .await;
    assert_eq!(closed, 2);
    let batch = count(
        &w,
        "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action = 'time.roster.publish' \
           AND jsonb_array_length(after_data -> 'requests_on_removed_shifts' -> 'closed_request_ids') = 2 \
           AND jsonb_array_length(after_data -> 'requests_on_removed_shifts' -> 'approved_request_ids_left') = 1",
    )
    .await;
    assert_eq!(batch, 1);

    // The event of the cancelled approvals comes later and finds nothing to do.
    drain(&w).await;
    assert_eq!(
        overtime(&w, waiting.id).await,
        OvertimeRequestStatus::Cancelled
    );
    assert_eq!(
        overtime(&w, approved.id).await,
        OvertimeRequestStatus::Approved
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn another_shift_closes_the_same_shift_does_not_and_unpublish_closes_again() {
    let w = world().await;
    let eve = evening(&w).await;
    let day = shifts::list(&w.module, &caller(&w.owner))
        .await
        .unwrap()
        .items
        .into_iter()
        .find(|shift| shift.code == "DAY")
        .unwrap()
        .id;
    let same = ask_overtime(&w, &w.staff, 14).await;
    let replaced = ask_overtime(&w, &w.staff, 15).await;

    // The 14th gets the pattern it already had, the 15th the evening one.
    draft(&w, &change(Some(day), 14, 14, w.staff_employee)).await;
    let evening_row = draft(&w, &change(Some(eve), 15, 15, w.staff_employee)).await;
    let done = publish(&w, w.staff_employee).await;
    assert_eq!((done.published, done.closed_requests), (2, 1));
    assert_eq!(done.affected_requests.len(), 1);
    assert_eq!(done.affected_requests[0].request_id, replaced.id);
    assert_eq!(overtime(&w, same.id).await, OvertimeRequestStatus::Pending);
    assert_eq!(
        overtime(&w, replaced.id).await,
        OvertimeRequestStatus::Cancelled
    );

    // He asks again on the evening shift; taking the change back to draft removes that shift too.
    let again = ask_overtime(&w, &w.staff, 15).await;
    let input = RosterUnpublishInput {
        assignment_ids: vec![evening_row],
    };
    let meta = RequestMeta::default();
    let back = roster::unpublish(&w.module, &caller(&w.hr), &meta, &input)
        .await
        .unwrap();
    assert_eq!((back.unpublished, back.closed_requests), (1, 1));
    assert_eq!(back.affected_requests.len(), 1);
    assert_eq!(back.affected_requests[0].request_id, again.id);
    assert_eq!(
        back.affected_requests[0].status,
        RosterRequestStatus::Pending
    );
    assert_eq!(
        overtime(&w, again.id).await,
        OvertimeRequestStatus::Cancelled
    );
    cancelled_for_the_shift(&w, again.approval_request_id.unwrap(), &w.hr).await;
    assert_eq!(overtime(&w, same.id).await, OvertimeRequestStatus::Pending);
    w.db.drop_database().await;
}

/// The direct assignment routes of T-0120 write and delete published rows: the same rule, the lists in their
/// audit entry.
#[tokio::test]
async fn a_direct_assignment_and_its_removal_close_what_waits() {
    let w = world().await;
    let eve = evening(&w).await;
    let meta = RequestMeta::default();
    let first = ask_overtime(&w, &w.staff, 14).await;
    let kept = ask_overtime(&w, &w.staff, 15).await;
    approve(&w, kept.approval_request_id.unwrap()).await;
    let other = ask_overtime(&w, &w.manager, 14).await;

    let input = ShiftAssignmentInput {
        shift_id: eve,
        employee_id: Some(w.staff_employee),
        org_unit_id: None,
        effective_from: civil(13),
        effective_to: None,
    };
    let assignment = shifts::create_assignment(&w.module, &caller(&w.owner), &meta, &input)
        .await
        .unwrap();
    assert_eq!(
        overtime(&w, first.id).await,
        OvertimeRequestStatus::Cancelled
    );
    cancelled_for_the_shift(&w, first.approval_request_id.unwrap(), &w.owner).await;
    assert_eq!(overtime(&w, kept.id).await, OvertimeRequestStatus::Approved);
    // Somebody else's day did not change.
    assert_eq!(overtime(&w, other.id).await, OvertimeRequestStatus::Pending);
    let written = count(
        &w,
        "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action = 'time.shift_assignment.create' \
           AND jsonb_array_length(after_data -> 'requests_on_removed_shifts' -> 'closed_request_ids') = 1 \
           AND jsonb_array_length(after_data -> 'requests_on_removed_shifts' -> 'approved_request_ids_left') = 1",
    )
    .await;
    assert_eq!(written, 1);

    // Inside the evening shift.
    let second = ask_absence(&w, &w.staff, 16, 15).await;
    shifts::delete_assignment(&w.module, &caller(&w.owner), &meta, assignment.id)
        .await
        .unwrap();
    assert_eq!(absence(&w, second.id).await, ShortAbsenceStatus::Cancelled);
    cancelled_for_the_shift(&w, second.approval_request_id.unwrap(), &w.owner).await;
    assert_eq!(overtime(&w, kept.id).await, OvertimeRequestStatus::Approved);
    w.db.drop_database().await;
}
