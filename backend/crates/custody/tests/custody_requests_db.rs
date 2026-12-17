//! T-0154 B2: the employee's own custody requests against a real PostgreSQL (TestDb): an item is asked
//! for, decided through approvals, and the request lives until the hand-over; giving an item back needs
//! no decision and lives until the return; a refused request stays in the list; another company sees
//! nothing. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use access::DefaultRole;
use access::testing::{member_with_role, tenant_with_roles};
use approvals::requests::{Decision, DecisionInput};
use common::{REGISTRY, World, asset, assign, back, caller, confirm, day, hand_over, laptop_type};
use common::{meta, object, page, problem, state_of, told, world};
use custody::assets::{AssetState, AssetStatus};
use custody::assignments::{Condition, CustodyStage};
use custody::receipts::{CustodyPrintLanguage, CustodyReceiptKind};
use custody::requests::{
    CustodyRequest, CustodyRequestCloseInput, CustodyRequestFilter, CustodyRequestInput,
    CustodyRequestKind, CustodyRequestStatus,
};
use jobs::{Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{AppError, ErrorCode};
use uuid::Uuid;

const CLOSED: &str = "CUSTODY_REQUEST_CLOSED";

async fn drain(w: &World) {
    let mut registry = JobRegistry::new();
    registry
        .register_job(
            custody::decision::DECISION_JOB,
            custody::decision::DecisionHandler,
            jobs::JobOptions::default(),
        )
        .unwrap();
    for event in [
        approvals::REQUEST_APPROVED,
        approvals::REQUEST_REJECTED,
        approvals::REQUEST_CANCELLED,
    ] {
        registry
            .subscribe(event, custody::decision::DECISION_JOB, Retry::UpTo(3))
            .unwrap();
    }
    let worker = Worker::new(
        w.db.app_worker().clone(),
        registry,
        WorkerConfig::new("custody-requests-test"),
    )
    .unwrap();
    for _ in 0..30 {
        if worker.run_once().await.unwrap() == 0 {
            break;
        }
    }
}

/// The direct manager decides the request, and the worker applies it.
async fn decide(w: &World, request: &CustodyRequest, decision: Decision) {
    let engine = &w.custody.approvals;
    let approval = request.approval_request_id.unwrap();
    let detail = approvals::requests::get(engine, &caller(&w.owner), approval)
        .await
        .unwrap();
    approvals::requests::decide(
        engine,
        &caller(&w.manager),
        &meta(),
        approval,
        &DecisionInput {
            decision,
            activation: detail.request.activation,
            comment: None,
        },
    )
    .await
    .unwrap();
    drain(w).await;
}

fn ask_for(type_id: Uuid) -> CustodyRequestInput {
    CustodyRequestInput {
        kind: CustodyRequestKind::Issue,
        type_id: Some(type_id),
        assignment_id: None,
        wanted_on: day(15),
        expected_return_on: None,
        reason: Some("synthetic reason".into()),
    }
}

fn give_back(assignment_id: Uuid) -> CustodyRequestInput {
    CustodyRequestInput {
        kind: CustodyRequestKind::Return,
        type_id: None,
        assignment_id: Some(assignment_id),
        wanted_on: day(12),
        expected_return_on: None,
        reason: None,
    }
}

/// `staff` sends a request.
async fn request(w: &World, input: &CustodyRequestInput) -> Result<CustodyRequest, AppError> {
    custody::requests::create(&w.custody, &caller(&w.staff), &meta(), input).await
}

async fn status_of(w: &World, id: Uuid) -> CustodyRequestStatus {
    custody::requests::get(&w.custody, &caller(&w.hr), id)
        .await
        .unwrap()
        .status
}

#[tokio::test]
async fn a_refused_request_stays_in_the_list() {
    let w = world().await;
    let (hr, staff) = (caller(&w.hr), caller(&w.staff));
    let kind = laptop_type(&w).await;
    // HR has no employee file here, so it has nothing to ask for.
    let error = custody::requests::create(&w.custody, &hr, &meta(), &ask_for(kind))
        .await
        .unwrap_err();
    assert_eq!(problem(&error), ("employee_id", "NOT_LINKED"));
    let refused = request(&w, &ask_for(kind)).await.unwrap();
    assert_eq!(refused.status, CustodyRequestStatus::Pending);
    let error = custody::requests::cancel(
        &w.custody,
        &staff,
        &meta(),
        refused.id,
        &CustodyRequestCloseInput::default(),
    )
    .await
    .unwrap_err();
    assert_eq!(problem(&error), ("status", "NOT_WAITING"));
    decide(&w, &refused, Decision::Reject).await;
    let listed = custody::requests::list(
        &w.custody,
        &hr,
        CustodyRequestFilter {
            status: Some(CustodyRequestStatus::Rejected),
            ..CustodyRequestFilter::default()
        },
        &page(),
    )
    .await
    .unwrap();
    assert_eq!(listed.items.len(), 1);
    assert_eq!(listed.items[0].id, refused.id);
    // The whole company's list is not the employee's.
    let error =
        custody::requests::list(&w.custody, &staff, CustodyRequestFilter::default(), &page())
            .await
            .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
}

#[tokio::test]
async fn an_approved_request_waits_for_the_hand_over() {
    let w = world().await;
    let hr = caller(&w.hr);
    let wanted = request(&w, &ask_for(laptop_type(&w).await)).await.unwrap();
    let item = asset(&w, "LT-1", None).await;
    let mut input = hand_over(item.id, w.holder);
    input.request_id = Some(wanted.id);
    let error = custody::assignments::assign(&w.custody, &hr, &meta(), &input)
        .await
        .unwrap_err();
    assert_eq!(problem(&error), ("request_id", "NOT_APPROVED"));

    // Approved: nothing is handed over by itself, the officers are told.
    decide(&w, &wanted, Decision::Approve).await;
    assert_eq!(
        status_of(&w, wanted.id).await,
        CustodyRequestStatus::Approved
    );
    assert!(
        told(&w, &w.hr)
            .await
            .iter()
            .any(|kind| kind == "CUSTODY_REQUEST_WAITING")
    );
    let summary = custody::assignments::summary(&w.custody, &hr)
        .await
        .unwrap();
    assert_eq!((summary.requests_to_hand_over, summary.open), (1, 0));

    // A hand-over to somebody else does not answer it.
    let mut wrong = input.clone();
    wrong.employee_id = w.other;
    let error = custody::assignments::assign(&w.custody, &hr, &meta(), &wrong)
        .await
        .unwrap_err();
    assert_eq!(problem(&error), ("request_id", "NOT_APPROVED"));
    assert_eq!(state_of(&w, item.id).await, AssetState::Available);
    let given = assign(&w, &input).await;
    assert_eq!(given.request_id, Some(wanted.id));
    assert_eq!(
        status_of(&w, wanted.id).await,
        CustodyRequestStatus::Completed
    );

    // The hand-over did not take place: the request waits again, and the next one answers it.
    object(&w, given.id).await;
    custody::assignments::cancel(&w.custody, &hr, &meta(), given.id)
        .await
        .unwrap();
    assert_eq!(
        status_of(&w, wanted.id).await,
        CustodyRequestStatus::Approved
    );
    assign(&w, &input).await;
    assert_eq!(
        status_of(&w, wanted.id).await,
        CustodyRequestStatus::Completed
    );

    // One that is not needed any more is withdrawn by the employee.
    let second = request(&w, &ask_for(laptop_type(&w).await)).await.unwrap();
    decide(&w, &second, Decision::Approve).await;
    let withdrawn = custody::requests::cancel(
        &w.custody,
        &caller(&w.staff),
        &meta(),
        second.id,
        &CustodyRequestCloseInput::default(),
    )
    .await
    .unwrap();
    assert_eq!(withdrawn.status, CustodyRequestStatus::Cancelled);
    assert!(!told(&w, &w.staff).await.contains(&CLOSED.to_owned()));

    // HR closes one with a reason: he is told, and reads it on his request, not in the notice.
    let third = request(&w, &ask_for(laptop_type(&w).await)).await.unwrap();
    decide(&w, &third, Decision::Approve).await;
    let input = CustodyRequestCloseInput {
        reason: Some("synthetic close reason".into()),
    };
    custody::requests::cancel(&w.custody, &hr, &meta(), third.id, &input)
        .await
        .unwrap();
    let read = custody::requests::get(&w.custody, &caller(&w.staff), third.id)
        .await
        .unwrap();
    assert_eq!(read.close_reason, input.reason);
    assert!(told(&w, &w.staff).await.contains(&CLOSED.to_owned()));
}

#[tokio::test]
async fn a_request_to_give_back_lives_until_the_return() {
    let w = world().await;
    let hr = caller(&w.hr);
    let item = asset(&w, "LT-1", None).await;
    let given = assign(&w, &hand_over(item.id, w.holder)).await;
    assert_eq!(
        confirm(&w, given.id, None).await.unwrap().stage,
        CustodyStage::Held
    );
    let returning = request(&w, &give_back(given.id)).await.unwrap();
    assert_eq!(returning.status, CustodyRequestStatus::Approved);
    assert_eq!(returning.asset_code.as_deref(), Some("LT-1"));
    let error = request(&w, &give_back(given.id)).await.unwrap_err();
    assert_eq!(problem(&error), ("assignment_id", "ALREADY_REQUESTED"));
    let now = custody::assignments::get(&w.custody, &caller(&w.staff), given.id)
        .await
        .unwrap();
    assert_eq!(now.stage, CustodyStage::ReturnDue);
    custody::assignments::return_asset(&w.custody, &hr, &meta(), given.id, &back(Condition::Lost))
        .await
        .unwrap();
    assert_eq!(
        status_of(&w, returning.id).await,
        CustodyRequestStatus::Completed
    );

    // A lost item does not return to the pool; it does when it is found.
    let lost = custody::assets::get(&w.custody, &hr, item.id)
        .await
        .unwrap();
    assert_eq!(lost.state, AssetState::Lost);
    assert_eq!(lost.status, AssetStatus::Retired);
    let found = custody::assets::set_maintenance(&w.custody, &hr, &meta(), item.id, false)
        .await
        .unwrap();
    assert_eq!(found.state, AssetState::Available);
    // What somebody else holds answers like an unknown item.
    let theirs = assign(&w, &hand_over(item.id, w.other)).await;
    let error = request(&w, &give_back(theirs.id)).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
}

#[tokio::test]
async fn another_company_sees_nothing() {
    let w = world().await;
    let item = asset(&w, "LT-1", None).await;
    let given = assign(&w, &hand_over(item.id, w.holder)).await;
    let wanted = request(&w, &ask_for(laptop_type(&w).await)).await.unwrap();
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::HrAdmin,
    )
    .await;
    let stranger = caller(&stranger);
    let error = custody::requests::get(&w.custody, &stranger, wanted.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = custody::assignments::return_asset(
        &w.custody,
        &stranger,
        &meta(),
        given.id,
        &back(Condition::Good),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = custody::receipts::receipt(
        &w.custody,
        &stranger,
        &meta(),
        given.id,
        CustodyReceiptKind::Handover,
        CustodyPrintLanguage::Ar,
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let empty = custody::requests::list(
        &w.custody,
        &stranger,
        CustodyRequestFilter::default(),
        &page(),
    )
    .await
    .unwrap();
    assert!(empty.items.is_empty());
}
