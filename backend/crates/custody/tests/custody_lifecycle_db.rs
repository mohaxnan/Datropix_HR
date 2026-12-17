//! T-0154 B2: the whole life of a custody item against a real PostgreSQL (TestDb): the company's
//! types and the undertaking (versions are kept), receipt with the undertaking, objection →
//! correction or cancellation, lost and damaged items, transfer with its history, the expected
//! return, nobody closes his own custody, the printed papers, what the database freezes. The
//! employee's requests are in `custody_requests_db.rs`. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use chrono::NaiveDate;
use common::{World, asset, assign, back, caller, confirm, day, hand_over, laptop_type, meta};
use common::{object, page, problem, state_of, told, world};
use custody::assets::{AssetCategory, AssetFilter, AssetInput, AssetState};
use custody::assignments::{
    AssignmentFilter, AssignmentStatus, Condition, CustodyCorrectionInput, CustodyDisputeInput,
    CustodyDisputeReason, CustodyExpectedReturnInput, CustodyStage, CustodyTransferInput,
    ReturnInput,
};
use custody::receipts::{CustodyPrintLanguage, CustodyReceiptKind};
use custody::types::{
    AssetNumberKind, CustodyTypeInput, CustodyTypeUpdate, CustodyUndertakingInput,
};
use kernel::{CivilDate, ErrorCode};
use uuid::Uuid;

fn undertaking(text: &str) -> CustodyUndertakingInput {
    CustodyUndertakingInput {
        text_ar: format!("{text} (نص تجريبي)"),
        text_en: format!("{text} (synthetic)"),
    }
}

#[tokio::test]
async fn the_company_has_its_own_types_and_undertaking() {
    let w = world().await;
    let (hr, staff) = (caller(&w.hr), caller(&w.staff));
    // The built-in ones are written once; the employee reads them too (he asks for an item by type).
    let built_in = custody::types::list(&w.custody, &staff).await.unwrap();
    assert_eq!(built_in.items.len(), 9);
    assert!(built_in.items.iter().all(|t| t.built_in && t.active));
    let input = CustodyTypeInput {
        category: AssetCategory::Laptop,
        name_ar: "حاسب للتصميم".into(),
        name_en: "Design laptop".into(),
        number_kind: AssetNumberKind::Serial,
        undertaking_required: true,
        return_months: Some(24),
        accessories: vec!["شاحن".into(), "حقيبة".into()],
    };
    let error = custody::types::create(&w.custody, &staff, &meta(), &input)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let design = custody::types::create(&w.custody, &hr, &meta(), &input)
        .await
        .unwrap();
    assert!(!design.built_in);
    let error = custody::types::create(&w.custody, &hr, &meta(), &input)
        .await
        .unwrap_err();
    assert_eq!(problem(&error), ("name_ar", "DUPLICATE"));

    // An asset keeps its type when the type is archived; a new one cannot take it.
    let item = asset(&w, "LT-1", Some(design.id)).await;
    assert_eq!(item.custody_type.as_ref().unwrap().id, design.id);
    custody::types::update(
        &w.custody,
        &hr,
        &meta(),
        design.id,
        &CustodyTypeUpdate {
            name_ar: input.name_ar.clone(),
            name_en: input.name_en.clone(),
            number_kind: input.number_kind,
            undertaking_required: true,
            return_months: None,
            accessories: Vec::new(),
            active: false,
        },
    )
    .await
    .unwrap();
    let mut second = AssetInput {
        asset_code: "LT-2".into(),
        category: AssetCategory::Laptop,
        type_id: Some(design.id),
        name: "Synthetic laptop".into(),
        serial_number: None,
        value: None,
        note: None,
    };
    let error = custody::assets::create(&w.custody, &hr, &meta(), &second)
        .await
        .unwrap_err();
    assert_eq!(problem(&error), ("type_id", "ARCHIVED"));
    second.type_id = Some(laptop_type(&w).await);
    second.category = AssetCategory::Phone;
    let error = custody::assets::create(&w.custody, &hr, &meta(), &second)
        .await
        .unwrap_err();
    assert_eq!(problem(&error), ("type_id", "OTHER_CATEGORY"));
    let of_type = custody::assets::list(
        &w.custody,
        &hr,
        AssetFilter {
            type_id: Some(design.id),
            search: Some("sn-lt".into()),
            ..AssetFilter::default()
        },
        &page(),
    )
    .await
    .unwrap();
    assert_eq!(of_type.items.len(), 1);

    // Every edit of the undertaking is a new version.
    let first = custody::types::undertaking(&w.custody, &staff)
        .await
        .unwrap();
    assert_eq!(first.version, 1);
    let text = undertaking("A second wording");
    let next = custody::types::update_undertaking(&w.custody, &hr, &meta(), &text)
        .await
        .unwrap();
    assert_eq!(next.version, 2);
    assert_eq!(next.text_ar, text.text_ar);
}

#[tokio::test]
async fn the_employee_confirms_with_the_undertaking_he_read() {
    let w = world().await;
    let hr = caller(&w.hr);
    let kind = custody::types::create(
        &w.custody,
        &hr,
        &meta(),
        &CustodyTypeInput {
            category: AssetCategory::Laptop,
            name_ar: "حاسب بتعهد".into(),
            name_en: "Laptop with undertaking".into(),
            number_kind: AssetNumberKind::Serial,
            undertaking_required: true,
            return_months: None,
            accessories: Vec::new(),
        },
    )
    .await
    .unwrap();
    let item = asset(&w, "LT-1", Some(kind.id)).await;
    let mut input = hand_over(item.id, w.holder);
    input.accessories = Some(vec!["شاحن".into()]);
    input.expected_return_on = Some(day(17));
    let given = assign(&w, &input).await;
    assert_eq!(given.stage, CustodyStage::AwaitingReceipt);
    assert!(given.undertaking_required);
    assert!(!given.overdue);

    let read = custody::types::undertaking(&w.custody, &caller(&w.staff))
        .await
        .unwrap();
    let error = confirm(&w, given.id, None).await.unwrap_err();
    assert_eq!(problem(&error), ("undertaking_id", "REQUIRED"));
    // The text changes between reading and confirming: he reads the new one first.
    let current =
        custody::types::update_undertaking(&w.custody, &hr, &meta(), &undertaking("A new wording"))
            .await
            .unwrap();
    let error = confirm(&w, given.id, Some(read.id)).await.unwrap_err();
    assert_eq!(problem(&error), ("undertaking_id", "STALE"));
    let confirmed = confirm(&w, given.id, Some(current.id)).await.unwrap();
    assert_eq!(confirmed.undertaking_id, Some(current.id));
    // A later wording changes nothing about what he accepted, and he can still read it.
    custody::types::update_undertaking(&w.custody, &hr, &meta(), &undertaking("A third wording"))
        .await
        .unwrap();
    let accepted = custody::types::undertaking_by_id(&w.custody, &caller(&w.staff), current.id)
        .await
        .unwrap();
    assert_eq!(accepted, current);
    let all = custody::types::undertakings(&w.custody, &hr).await.unwrap();
    let versions: Vec<i32> = all.items.iter().map(|u| u.version).collect();
    assert_eq!(versions, [3, 2, 1]);
    // Expected back in six days.
    assert_eq!(confirmed.stage, CustodyStage::ReturnDue);

    // Both languages; the employee prints his own, and there is no return receipt yet.
    for language in [CustodyPrintLanguage::Ar, CustodyPrintLanguage::En] {
        let pdf = custody::receipts::receipt(
            &w.custody,
            &caller(&w.staff),
            &meta(),
            given.id,
            CustodyReceiptKind::Handover,
            language,
        )
        .await
        .unwrap();
        assert!(pdf.bytes.starts_with(b"%PDF"));
    }
    let error = custody::receipts::receipt(
        &w.custody,
        &hr,
        &meta(),
        given.id,
        CustodyReceiptKind::Return,
        CustodyPrintLanguage::Ar,
    )
    .await
    .unwrap_err();
    assert_eq!(problem(&error), ("status", "NOT_RETURNED"));
    let error =
        custody::receipts::clearance(&w.custody, &hr, &meta(), w.holder, CustodyPrintLanguage::Ar)
            .await
            .unwrap_err();
    assert_eq!(problem(&error), ("outstanding", "CUSTODY_OUTSTANDING"));

    // The return: what is missing must be something he received; a damaged item is not in stock.
    let mut damaged = back(Condition::Damaged);
    damaged.accessories_missing = Some(vec!["حقيبة".into()]);
    let error = custody::assignments::return_asset(&w.custody, &hr, &meta(), given.id, &damaged)
        .await
        .unwrap_err();
    assert_eq!(problem(&error), ("accessories_missing", "NOT_HANDED_OVER"));
    damaged.accessories_missing = Some(vec!["شاحن".into()]);
    let returned = custody::assignments::return_asset(&w.custody, &hr, &meta(), given.id, &damaged)
        .await
        .unwrap();
    assert_eq!(returned.accessories_missing, ["شاحن"]);
    assert_eq!(state_of(&w, item.id).await, AssetState::Maintenance);
    let error = custody::assignments::assign(&w.custody, &hr, &meta(), &input)
        .await
        .unwrap_err();
    assert_eq!(problem(&error), ("asset_id", "NOT_AVAILABLE"));
    custody::assets::set_maintenance(&w.custody, &hr, &meta(), item.id, false)
        .await
        .unwrap();
    assert_eq!(state_of(&w, item.id).await, AssetState::Available);
    let pdf = custody::receipts::clearance(
        &w.custody,
        &caller(&w.staff),
        &meta(),
        w.holder,
        CustodyPrintLanguage::En,
    )
    .await
    .unwrap();
    assert!(pdf.bytes.starts_with(b"%PDF"));
}

/// Audit rows of the company that hold `text`.
async fn audited(w: &World, text: &str) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let count = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE tenant_id = $1 \
         AND strpos(coalesce(before_data::text, '') || coalesce(after_data::text, ''), $2) > 0",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(text)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    count
}

#[tokio::test]
async fn an_objection_is_corrected_or_the_hand_over_is_cancelled() {
    let w = world().await;
    let (hr, manager) = (caller(&w.hr), caller(&w.manager));
    let item = asset(&w, "LT-1", None).await;
    let given = assign(&w, &hand_over(item.id, w.holder)).await;
    // Only the employee himself objects.
    let input = CustodyDisputeInput {
        reason: CustodyDisputeReason::NotReceived,
        note: None,
    };
    for other in [&hr, &manager] {
        let error = custody::assignments::dispute(&w.custody, other, &meta(), given.id, &input)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden);
    }
    let correction = CustodyCorrectionInput {
        condition: Condition::Fair,
        accessories: vec!["شاحن".into()],
    };
    let error = custody::assignments::correct(&w.custody, &hr, &meta(), given.id, &correction)
        .await
        .unwrap_err();
    assert_eq!(problem(&error), ("status", "NOT_DISPUTED"));

    let disputed = object(&w, given.id).await;
    assert_eq!(disputed.stage, CustodyStage::Disputed);
    assert_eq!(told(&w, &w.hr).await, ["CUSTODY_DISPUTED"]);
    assert_eq!(audited(&w, "MISSING_ACCESSORIES").await, 1);
    assert_eq!(audited(&w, common::OBJECTION).await, 0);
    let error = confirm(&w, given.id, None).await.unwrap_err();
    assert_eq!(problem(&error), ("status", "DISPUTED"));
    let corrected = custody::assignments::correct(&w.custody, &hr, &meta(), given.id, &correction)
        .await
        .unwrap();
    assert_eq!(corrected.stage, CustodyStage::AwaitingReceipt);
    assert_eq!(corrected.condition_out, Condition::Fair);
    assert!(corrected.dispute.unwrap().resolved_at.is_some());
    // Asked to confirm again.
    assert_eq!(
        told(&w, &w.staff).await,
        ["CUSTODY_ASSIGNED", "CUSTODY_ASSIGNED"]
    );

    // He objects again: it never reached him. HR cancels, and the item is in stock.
    object(&w, given.id).await;
    let cancelled = custody::assignments::cancel(&w.custody, &hr, &meta(), given.id)
        .await
        .unwrap();
    assert_eq!(cancelled.status, AssignmentStatus::Cancelled);
    assert_eq!(state_of(&w, item.id).await, AssetState::Available);
    let clearance = custody::clearance::clearance(&w.custody, &hr, w.holder)
        .await
        .unwrap();
    assert!(clearance.cleared);
    // A closed hand-over is frozen.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let error = sqlx::query("UPDATE custody_assignments SET condition_out = 'NEW' WHERE id = $1")
        .bind(given.id)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(
        error.as_database_error().unwrap().code().as_deref(),
        Some("23514")
    );
}

#[tokio::test]
async fn an_item_moves_to_another_employee_and_keeps_its_history() {
    let w = world().await;
    let hr = caller(&w.hr);
    let item = asset(&w, "LT-1", None).await;
    let mut input = hand_over(item.id, w.holder);
    input.accessories = Some(vec!["شاحن".into(), "حقيبة".into()]);
    let given = assign(&w, &input).await;
    let mut to = CustodyTransferInput {
        to_employee_id: w.holder,
        transferred_on: day(11),
        condition: Condition::Damaged,
        accessories_missing: Some(vec!["حقيبة".into()]),
        expected_return_on: None,
        note: None,
    };
    let error = custody::assignments::transfer(&w.custody, &hr, &meta(), given.id, &to)
        .await
        .unwrap_err();
    let codes: Vec<_> = error.details.iter().map(|d| d.code.as_str()).collect();
    assert_eq!(codes, ["RETURN_INSTEAD", "SAME_EMPLOYEE"]);
    to.to_employee_id = w.other;
    to.condition = Condition::Fair;
    let moved = custody::assignments::transfer(&w.custody, &hr, &meta(), given.id, &to)
        .await
        .unwrap();
    assert_eq!(moved.returned.status, AssignmentStatus::Returned);
    assert_eq!(moved.opened.employee_id, w.other);
    assert_eq!(moved.opened.accessories, ["شاحن"]);
    assert_eq!(moved.opened.stage, CustodyStage::AwaitingReceipt);
    let now = custody::assets::get(&w.custody, &hr, item.id)
        .await
        .unwrap();
    assert_eq!(now.state, AssetState::Assigned);
    assert_eq!(now.current_employee_id, Some(w.other));
    let history = custody::assignments::list(
        &w.custody,
        &hr,
        AssignmentFilter {
            asset_id: Some(item.id),
            ..AssignmentFilter::default()
        },
        &page(),
    )
    .await
    .unwrap();
    assert_eq!(history.items.len(), 2);

    // An officer with an employee file of his own does not take back from himself.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    people::directory::seed_user_link(&mut tx, w.other, w.hr.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let today = ReturnInput {
        returned_on: day(11),
        ..back(Condition::Good)
    };
    let opened: Uuid = moved.opened.id;
    let error = custody::assignments::return_asset(&w.custody, &hr, &meta(), opened, &today)
        .await
        .unwrap_err();
    assert_eq!(problem(&error), ("employee_id", "OWN_CUSTODY"));
    // Nor does he hand an item to himself, directly or by a transfer.
    let spare = asset(&w, "LT-2", None).await;
    let error =
        custody::assignments::assign(&w.custody, &hr, &meta(), &hand_over(spare.id, w.other))
            .await
            .unwrap_err();
    assert_eq!(problem(&error), ("employee_id", "OWN_CUSTODY"));
    assert_eq!(state_of(&w, spare.id).await, AssetState::Available);
    let theirs = assign(&w, &hand_over(spare.id, w.holder)).await;
    let error = custody::assignments::transfer(&w.custody, &hr, &meta(), theirs.id, &to)
        .await
        .unwrap_err();
    assert_eq!(problem(&error), ("to_employee_id", "OWN_CUSTODY"));
    custody::assignments::return_asset(&w.custody, &caller(&w.owner), &meta(), opened, &today)
        .await
        .unwrap();
}

/// s486-1: what is out of reach answers exactly like what does not exist.
#[tokio::test]
async fn an_item_out_of_reach_does_not_exist() {
    let w = world().await;
    let staff = caller(&w.staff);
    let item = asset(&w, "LT-1", None).await;
    let theirs = assign(&w, &hand_over(item.id, w.other)).await;
    let input = CustodyDisputeInput {
        reason: CustodyDisputeReason::NotReceived,
        note: None,
    };
    let mut answers = Vec::new();
    for id in [theirs.id, Uuid::now_v7()] {
        let read = custody::assignments::get(&w.custody, &staff, id)
            .await
            .unwrap_err();
        let confirmed = confirm(&w, id, None).await.unwrap_err();
        let disputed = custody::assignments::dispute(&w.custody, &staff, &meta(), id, &input)
            .await
            .unwrap_err();
        answers.push([read, confirmed, disputed]);
    }
    assert_eq!(answers[0], answers[1]);
    assert!(answers[0].iter().all(|e| e.code == ErrorCode::NotFound));
    // Who may read the item but not handle it is told so.
    let error = custody::assignments::cancel(&w.custody, &caller(&w.manager), &meta(), theirs.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
}

#[tokio::test]
async fn the_expected_return_moves_and_the_late_ones_are_found() {
    let w = world().await;
    let hr = caller(&w.hr);
    let item = asset(&w, "LT-1", None).await;
    let mut input = hand_over(item.id, w.holder);
    input.expected_return_on = Some(day(5));
    let given = assign(&w, &input).await;
    assert!(given.overdue);
    let late = custody::assignments::list(
        &w.custody,
        &hr,
        AssignmentFilter {
            expected_before: Some(day(10)),
            stage: Some(CustodyStage::AwaitingReceipt),
            ..AssignmentFilter::default()
        },
        &page(),
    )
    .await
    .unwrap();
    assert_eq!(late.items.len(), 1);
    let summary = custody::assignments::summary(&w.custody, &hr)
        .await
        .unwrap();
    assert_eq!(
        (summary.open, summary.awaiting_receipt, summary.overdue),
        (1, 1, 1)
    );
    let today = NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    let expected = custody::assignments::expected_returns(&mut tx, today)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(expected.len(), 1);
    assert_eq!(expected[0].assignment_id, given.id);

    let staff = caller(&w.staff);
    let m = meta();
    let to =
        |expected_return_on: Option<CivilDate>| CustodyExpectedReturnInput { expected_return_on };
    let error = custody::assignments::set_expected_return(
        &w.custody,
        &staff,
        &m,
        given.id,
        &to(Some(day(30))),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let error = custody::assignments::set_expected_return(
        &w.custody,
        &hr,
        &m,
        given.id,
        &to(Some(day(10))),
    )
    .await
    .unwrap_err();
    assert_eq!(problem(&error), ("expected_return_on", "IN_THE_PAST"));
    let moved = custody::assignments::set_expected_return(
        &w.custody,
        &hr,
        &m,
        given.id,
        &to(Some(day(30))),
    )
    .await
    .unwrap();
    assert!(!moved.overdue);
    assert_eq!(moved.expected_return_on, Some(day(30)));
    assert_eq!(
        told(&w, &w.staff).await,
        ["CUSTODY_ASSIGNED", "CUSTODY_RETURN_DUE"]
    );
    let open = custody::assignments::set_expected_return(&w.custody, &hr, &m, given.id, &to(None))
        .await
        .unwrap();
    assert_eq!(open.expected_return_on, None);
}
