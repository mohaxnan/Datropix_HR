//! T-0244 S6 against a real PostgreSQL (TestDb): the monthly sheet confirmed through the company's approval
//! chain. Off by default nothing changes; on, a confirmation holds the numbers and waits for the chain, pay
//! does not read the sheet as confirmed meanwhile, the chain is the company's own (two steps here), and a
//! request that is returned, rejected or cancelled opens the sheet again. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod sheet_world;

use std::collections::BTreeSet;

use access::Principal;
use approvals::chain::{OnTimeout, StepActor, StepSpec};
use approvals::config::ChainInput;
use approvals::requests::{CancelInput, Decision, DecisionInput};
use attendance::compute::PunchDirection;
use attendance::sheet::{
    self, SheetDifference, SheetDifferenceAction, SheetDifferenceStatus, SheetEventKind,
    SheetPayRunState, SheetStatus,
};
use audit::RequestMeta;
use chrono::NaiveDate;
use jobs::{Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::ErrorCode;
use serde_json::json;
use tenancy::settings::SHEET_REVIEW_BY_CHAIN;
use uuid::Uuid;

use sheet_world::*;

const CONFIRMED_NOTICES: &str =
    "SELECT count(*) FROM notifications WHERE tenant_id = $1 AND kind = 'ATTENDANCE_CONFIRMED'";
const REVIEW_REQUESTS: &str = "SELECT count(*) FROM approval_requests r \
     JOIN approval_request_types t ON t.tenant_id = r.tenant_id AND t.id = r.request_type_id \
     WHERE r.tenant_id = $1 AND t.code = 'attendance_review'";
const REVIEW_AUDITS: &str = "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action = 'time.sheet.review_decide'";

fn step(actor: StepActor, role: Option<&str>, member: Option<Uuid>) -> StepSpec {
    StepSpec {
        actor,
        membership_id: member,
        role_code: role.map(str::to_owned),
        manager_level: None,
        sla_days: 2,
        on_timeout: OnTimeout::Escalate,
        if_no_actor: None,
        reassign_to_membership_id: None,
    }
}

/// The company's own chain for sheet reviews: the HR administrators, then one named person.
async fn two_step_chain(w: &World) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    approvals::config::ensure_builtin_type(&mut tx, &sheet::review_type())
        .await
        .unwrap();
    let type_id: Uuid = sqlx::query_scalar(
        "SELECT id FROM approval_request_types WHERE tenant_id = $1 AND code = 'attendance_review'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    approvals::config::create_chain(
        &w.module.approvals,
        &caller(&w.owner),
        &RequestMeta::default(),
        type_id,
        &ChainInput {
            after_actions: None,
            name: "HR, then the operations lead".into(),
            priority: 10,
            condition: None,
            steps: vec![
                step(StepActor::Role, Some("hr_admin"), None),
                step(StepActor::Person, None, Some(w.manager.membership_id)),
            ],
            active: true,
        },
    )
    .await
    .unwrap();
}

async fn answer(w: &World, who: &Principal, request: Uuid, decision: Decision) {
    let engine = &w.module.approvals;
    let seen = approvals::requests::get(engine, &caller(&w.owner), request)
        .await
        .unwrap();
    let input = DecisionInput {
        decision,
        activation: seen.request.activation,
        comment: (decision != Decision::Approve).then(|| REASON.to_owned()),
    };
    approvals::requests::decide(
        engine,
        &caller(who),
        &RequestMeta::default(),
        request,
        &input,
    )
    .await
    .unwrap();
}

/// The attendance decision job as the worker wires it, until the queue is empty.
async fn drain(w: &World) {
    let mut registry = JobRegistry::new();
    let job = || attendance::decision::DECISION_JOB;
    let handler = sheet::ReviewDecisionHandler {
        decisions: attendance::decision::DecisionHandler {
            calendar: w.calendar.clone(),
        },
        payroll_locks: w.runs.clone(),
    };
    registry
        .register_job(job(), handler, jobs::JobOptions::default())
        .unwrap();
    for event in [
        approvals::REQUEST_APPROVED,
        approvals::REQUEST_REJECTED,
        approvals::REQUEST_CANCELLED,
        approvals::REQUEST_RETURNED,
    ] {
        registry.subscribe(event, job(), Retry::UpTo(3)).unwrap();
    }
    let worker = Worker::new(
        w.db.app_worker().clone(),
        registry,
        WorkerConfig::new("sheet-review-test"),
    )
    .unwrap();
    for _ in 0..20 {
        if worker.run_once().await.unwrap() == 0 {
            return;
        }
    }
    panic!("the queue did not drain");
}

/// Whether pay reads November of the entity as confirmed.
async fn confirmed_for_pay(w: &World) -> bool {
    let month = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let wanted = BTreeSet::from([sheet::SheetKey::of_entity(w.entity, month)]);
    let in_force = sheet::versions_in_force(&mut tx, &wanted).await.unwrap();
    let at = sheet::confirmed_at(&mut tx, w.entity, month).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(!in_force.is_empty(), at.is_some());
    at.is_some()
}

/// The last entry of the history: its kind and reason.
async fn last_event(w: &World) -> (SheetEventKind, Option<String>) {
    let history = sheet::history(&w.module, &caller(&w.owner), w.entity, MONTH)
        .await
        .unwrap();
    let newest = &history.items[0];
    (newest.kind, newest.reason.clone())
}

/// The setting is off unless the company turns it on: one confirmation, no request, as before this slice.
#[tokio::test]
async fn without_the_setting_a_sheet_is_confirmed_in_one_step() {
    let w = world().await;
    settle(&w).await;
    let change = confirm(&w, &w.hr).await.unwrap();
    assert_eq!(change.status, SheetStatus::Confirmed);
    assert_eq!(change.review_request_id, None);
    let read = header(&w, &w.owner).await;
    assert_eq!(read.status, SheetStatus::Confirmed);
    assert_eq!(read.review_request_id, None);
    assert!(confirmed_for_pay(&w).await);
    assert_eq!(count(&w, REVIEW_REQUESTS).await, 0);
    assert!(count(&w, CONFIRMED_NOTICES).await > 0);
    // It opens as before.
    assert_eq!(reopen(&w, &w.hr).await.unwrap().status, SheetStatus::Open);
    w.db.drop_database().await;
}

/// The company's own chain of two steps: the sheet holds its numbers from the confirmation on, and pay reads
/// it as confirmed only after the last step.
#[tokio::test]
async fn a_two_step_chain_confirms_the_sheet_at_its_last_step() {
    let w = world().await;
    set(&w, SHEET_REVIEW_BY_CHAIN, json!(true)).await;
    two_step_chain(&w).await;
    settle(&w).await;

    let change = confirm(&w, &w.owner).await.unwrap();
    let request = change.review_request_id.expect("sent for review");
    assert_eq!(
        (change.status, change.version_no),
        (SheetStatus::Confirmed, 1)
    );
    let read = header(&w, &w.owner).await;
    assert_eq!(read.status, SheetStatus::Confirmed);
    assert_eq!(read.review_request_id, Some(request));
    assert_eq!(count(&w, REVIEW_REQUESTS).await, 1);
    // The request names the month and the legal entity, and nobody.
    let seen = approvals::requests::get(&w.module.approvals, &caller(&w.owner), request)
        .await
        .unwrap();
    assert_eq!(seen.request.facts["month"], json!(MONTH));
    assert_eq!(
        seen.request.facts["legal_entity_name_en"],
        json!("Synthetic one")
    );
    assert!(seen.request.facts["employee_count"].as_i64().unwrap() > 0);

    // Not confirmed for pay, nobody is told yet, and the sheet is the chain's to decide.
    assert!(!confirmed_for_pay(&w).await);
    assert_eq!(count(&w, CONFIRMED_NOTICES).await, 0);
    let error = reopen(&w, &w.owner).await.unwrap_err();
    refused(&error, ErrorCode::Conflict, "IN_REVIEW");
    let error = confirm(&w, &w.owner).await.unwrap_err();
    refused(&error, ErrorCode::Conflict, "ALREADY_CONFIRMED");

    // The first step alone changes nothing.
    answer(&w, &w.hr, request, Decision::Approve).await;
    drain(&w).await;
    assert!(!confirmed_for_pay(&w).await);
    assert_eq!(header(&w, &w.owner).await.review_request_id, Some(request));

    answer(&w, &w.manager, request, Decision::Approve).await;
    drain(&w).await;
    assert!(confirmed_for_pay(&w).await);
    let read = header(&w, &w.owner).await;
    assert_eq!(read.status, SheetStatus::Confirmed);
    assert_eq!(read.review_request_id, None);
    assert!(count(&w, CONFIRMED_NOTICES).await > 0);
    assert_eq!(count(&w, REVIEW_AUDITS).await, 1);
    assert_eq!(last_event(&w).await.0, SheetEventKind::Confirmed);
    w.db.drop_database().await;
}

/// Returned, cancelled or rejected: the sheet is open again each time, and the next confirmation sends a new
/// request; an old request is never sent again.
#[tokio::test]
async fn a_review_that_is_not_approved_opens_the_sheet_again() {
    let w = world().await;
    set(&w, SHEET_REVIEW_BY_CHAIN, json!(true)).await;
    settle(&w).await;

    // Returned by the default chain (the HR administrators).
    let first = confirm(&w, &w.owner).await.unwrap();
    let returned = first.review_request_id.unwrap();
    answer(&w, &w.hr, returned, Decision::Return).await;
    drain(&w).await;
    let read = header(&w, &w.owner).await;
    assert_eq!(read.status, SheetStatus::Open);
    assert!(read.reopened);
    assert_eq!(read.review_request_id, None);
    assert!(!confirmed_for_pay(&w).await);
    assert_eq!(
        last_event(&w).await,
        (SheetEventKind::Reopened, Some("REVIEW_RETURNED".to_owned()))
    );
    assert_eq!(count(&w, CONFIRMED_NOTICES).await, 0);
    let again = approvals::requests::resubmit(
        &w.module.approvals,
        &caller(&w.owner),
        &RequestMeta::default(),
        returned,
        &approvals::requests::ResubmitInput {
            facts: None,
            comment: None,
            answers: None,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(again.details[0].code, "SENT_FROM_RECORD");

    // Confirmed again = a new version and a new request; the requester cancels it.
    let second = confirm(&w, &w.owner).await.unwrap();
    let cancelled = second.review_request_id.unwrap();
    assert_ne!(cancelled, returned);
    assert_eq!(second.version_no, 2);
    approvals::requests::cancel(
        &w.module.approvals,
        &caller(&w.owner),
        &RequestMeta::default(),
        cancelled,
        &CancelInput { comment: None },
    )
    .await
    .unwrap();
    drain(&w).await;
    assert_eq!(header(&w, &w.owner).await.status, SheetStatus::Open);
    assert_eq!(
        last_event(&w).await,
        (
            SheetEventKind::Reopened,
            Some("REVIEW_CANCELLED".to_owned())
        )
    );

    // Rejected.
    let third = confirm(&w, &w.owner).await.unwrap();
    let rejected = third.review_request_id.unwrap();
    answer(&w, &w.hr, rejected, Decision::Reject).await;
    drain(&w).await;
    assert_eq!(header(&w, &w.owner).await.status, SheetStatus::Open);
    assert_eq!(
        last_event(&w).await,
        (SheetEventKind::Reopened, Some("REVIEW_REJECTED".to_owned()))
    );
    assert!(!confirmed_for_pay(&w).await);

    // Approved at last: confirmed with the fourth version, one request per version.
    let fourth = confirm(&w, &w.owner).await.unwrap();
    let approved = fourth.review_request_id.unwrap();
    answer(&w, &w.hr, approved, Decision::Approve).await;
    drain(&w).await;
    assert!(confirmed_for_pay(&w).await);
    assert_eq!(header(&w, &w.owner).await.version_no, Some(4));
    assert_eq!(count(&w, REVIEW_REQUESTS).await, 4);
    assert_eq!(count(&w, REVIEW_AUDITS).await, 4);
    w.db.drop_database().await;
}

/// The pay run of the month was sent while the sheet waited (possible only when pay does not read the confirmed
/// sheet): a sheet that is then rejected cannot be opened, because its days would count twice. It keeps its
/// numbers and its mark: only an approval confirms, so pay never reads it as confirmed and nobody is told that it
/// is. Once the run is back, HR opens it by hand.
#[tokio::test]
async fn a_review_that_ends_after_the_pay_run_was_sent_never_confirms_the_sheet() {
    let w = world().await;
    set(&w, SHEET_REVIEW_BY_CHAIN, json!(true)).await;
    settle(&w).await;
    let change = confirm(&w, &w.owner).await.unwrap();
    let request = change.review_request_id.unwrap();
    *w.runs.state.lock().unwrap() = SheetPayRunState::Sent;

    answer(&w, &w.hr, request, Decision::Reject).await;
    drain(&w).await;
    let read = header(&w, &w.owner).await;
    assert_eq!(read.status, SheetStatus::Confirmed);
    assert_eq!(read.review_request_id, Some(request));
    assert!(!confirmed_for_pay(&w).await);
    assert_eq!(count(&w, CONFIRMED_NOTICES).await, 0);
    assert_eq!(last_event(&w).await.0, SheetEventKind::Confirmed);
    assert_eq!(count(&w, REVIEW_AUDITS).await, 1);
    // While the run is with its approver the sheet stays as it is.
    let error = reopen(&w, &w.owner).await.unwrap_err();
    refused(&error, ErrorCode::Conflict, "PAYROLL_SENT");

    // The run came back: the request is decided and holds the sheet no more.
    *w.runs.state.lock().unwrap() = SheetPayRunState::Calculated;
    assert_eq!(
        reopen(&w, &w.owner).await.unwrap().status,
        SheetStatus::Open
    );
    let read = header(&w, &w.owner).await;
    assert_eq!(read.status, SheetStatus::Open);
    assert_eq!(read.review_request_id, None);
    assert!(!confirmed_for_pay(&w).await);
    w.db.drop_database().await;
}

/// The staff member was absent on the 1st; his punches of that day arrive after the confirmation.
async fn late_punch(w: &World, employee: Uuid) -> SheetDifference {
    manual_punch(w, employee, PunchDirection::In, instant(1, 8, 0)).await;
    manual_punch(w, employee, PunchDirection::Out, instant(1, 17, 0)).await;
    let found = waiting(w).await;
    assert_eq!(found.len(), 1, "{found:?}");
    found.into_iter().next().unwrap()
}

/// Nothing about the differences of November is decided.
async fn nothing_settled(w: &World) {
    const SETTLED: &str = "SELECT count(*) FROM time_sheet_differences \
         WHERE tenant_id = $1 AND status NOT IN ('PENDING', 'VOID')";
    assert_eq!(count(w, SETTLED).await, 0);
}

/// PR #879 review, blocking point: while the sheet waits for its chain no difference against it is settled, in
/// any of the three ways. So a rejected sheet has no settled difference, is opened, and pay does not read it.
/// After it is confirmed and approved again, a late day is a difference that is settled once.
#[tokio::test]
async fn a_difference_is_not_settled_while_its_sheet_is_in_review_and_a_reject_opens_it() {
    use SheetDifferenceAction::{Add, Ignore, SettleOutside};
    let w = world().await;
    set(&w, SHEET_REVIEW_BY_CHAIN, json!(true)).await;
    settle(&w).await;
    let request = confirm(&w, &w.owner)
        .await
        .unwrap()
        .review_request_id
        .unwrap();
    let difference = late_punch(&w, w.staff_employee).await;
    for way in [Add, Ignore, SettleOutside] {
        let error = settle_difference(&w, &w.owner, difference.id, &action(&difference, way))
            .await
            .unwrap_err();
        refused(&error, ErrorCode::Conflict, "IN_REVIEW");
        assert_eq!(error.details[0].field, "difference_id");
    }
    nothing_settled(&w).await;
    assert_eq!(waiting(&w).await.len(), 1);

    answer(&w, &w.hr, request, Decision::Reject).await;
    drain(&w).await;
    let read = header(&w, &w.owner).await;
    assert_eq!(read.status, SheetStatus::Open);
    assert_eq!(read.review_request_id, None);
    assert!(!confirmed_for_pay(&w).await);
    assert_eq!(count(&w, CONFIRMED_NOTICES).await, 0);
    // The day counts in the open sheet again: nothing waits about it.
    assert!(waiting(&w).await.is_empty());
    nothing_settled(&w).await;

    // Confirmed and approved again; the next late day is settled, once.
    settle(&w).await;
    let again = confirm(&w, &w.owner)
        .await
        .unwrap()
        .review_request_id
        .unwrap();
    answer(&w, &w.hr, again, Decision::Approve).await;
    drain(&w).await;
    assert!(confirmed_for_pay(&w).await);
    let later = late_punch(&w, w.hr_employee).await;
    let settled = settle_difference(&w, &w.owner, later.id, &action(&later, Ignore))
        .await
        .unwrap();
    assert_eq!(settled.status, SheetDifferenceStatus::Ignored);
    let error = settle_difference(&w, &w.owner, later.id, &action(&later, Ignore))
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "ALREADY_DECIDED");
    w.db.drop_database().await;
}

/// The same when the person who sent the sheet takes the request back before anybody looked: alone, he cannot
/// make pay read the sheet.
#[tokio::test]
async fn the_sender_cannot_confirm_a_sheet_by_settling_a_difference_and_cancelling() {
    let w = world().await;
    set(&w, SHEET_REVIEW_BY_CHAIN, json!(true)).await;
    settle(&w).await;
    let request = confirm(&w, &w.owner)
        .await
        .unwrap()
        .review_request_id
        .unwrap();
    let difference = late_punch(&w, w.staff_employee).await;
    let outside = action(&difference, SheetDifferenceAction::SettleOutside);
    let error = settle_difference(&w, &w.owner, difference.id, &outside)
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "IN_REVIEW");
    approvals::requests::cancel(
        &w.module.approvals,
        &caller(&w.owner),
        &RequestMeta::default(),
        request,
        &CancelInput { comment: None },
    )
    .await
    .unwrap();
    drain(&w).await;
    let read = header(&w, &w.owner).await;
    assert_eq!(read.status, SheetStatus::Open);
    assert_eq!(read.review_request_id, None);
    assert!(!confirmed_for_pay(&w).await);
    assert_eq!(count(&w, CONFIRMED_NOTICES).await, 0);
    assert!(waiting(&w).await.is_empty());
    nothing_settled(&w).await;
    w.db.drop_database().await;
}

/// A difference settled around the rule (written by hand here) never confirms a sheet that was not approved:
/// the sheet keeps its mark and pay does not read it.
#[tokio::test]
async fn a_settled_difference_never_confirms_a_sheet_that_was_not_approved() {
    let w = world().await;
    set(&w, SHEET_REVIEW_BY_CHAIN, json!(true)).await;
    settle(&w).await;
    let request = confirm(&w, &w.owner)
        .await
        .unwrap()
        .review_request_id
        .unwrap();
    let difference = late_punch(&w, w.staff_employee).await;
    let mut tx = w.db.migrator().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(w.tenant.tenant_id.as_uuid().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let written = sqlx::query(
        "UPDATE time_sheet_differences SET status = 'SETTLED_OUTSIDE', reason = 'Synthetic reason', \
         decided_by_membership_id = $3, decided_at = now() WHERE tenant_id = $1 AND id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(difference.id)
    .bind(w.owner.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(written.rows_affected(), 1);
    tx.commit().await.unwrap();

    answer(&w, &w.hr, request, Decision::Reject).await;
    drain(&w).await;
    let read = header(&w, &w.owner).await;
    assert_eq!(read.review_request_id, Some(request));
    assert!(!confirmed_for_pay(&w).await);
    assert_eq!(count(&w, CONFIRMED_NOTICES).await, 0);
    assert_eq!(count(&w, REVIEW_AUDITS).await, 1);
    w.db.drop_database().await;
}
