//! T-0125 end-of-service custody clearance against a real PostgreSQL (TestDb), end to end: the
//! employee holds two un-returned assets; the draft lists them and cannot be sent (409
//! CUSTODY_OUTSTANDING) until each is charged (a settlement deduction at the value HR enters) or
//! waived with an audited override reason; the resolution is frozen once sent; an approval that
//! finds the custody changed sends the settlement back to DRAFT (CUSTODY_CHANGED); the
//! recalculated draft keeps the charge and is confirmed. Permissions and tenant isolation.
//! Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use approvals::requests::{Decision, DecisionInput, RequestStatus};
use audit::RequestMeta;
use chrono::{NaiveDate, TimeZone, Utc};
use custody::Custody;
use custody::assets::{AssetCategory, AssetInput, AssetState};
use custody::assignments::{
    AssignmentInput, AssignmentStatus, Condition, CustodySettledAs, ReturnInput,
};
use db::testing::TestDb;
use eos::Eos;
use eos::rules::TerminationType;
use eos::settlements::{
    CustodyCharge, RecalculateInput, SettlementCustodyInput, SettlementInput, SettlementStatus,
};
use jobs::{Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{CivilDate, ErrorCode, FakeClock, Money, TenantContext};
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    leave::PERMISSIONS,
    loans::PERMISSIONS,
    custody::PERMISSIONS,
    eos::PERMISSIONS,
]);

struct World {
    db: TestDb,
    tenant: TenantContext,
    eos: Eos,
    custody: Custody,
    owner: Principal,
    hr: Principal,
    officer: Principal,
    /// HR admin of another company.
    stranger: Principal,
    /// Hired 2020-01-01, basic 10 000 SAR.
    senior: Uuid,
}

fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

fn meta() -> RequestMeta {
    RequestMeta::default()
}

fn day(y: i32, m: u32, d: u32) -> CivilDate {
    CivilDate::from_naive(NaiveDate::from_ymd_opt(y, m, d).unwrap())
}

async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let other = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let officer =
        member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrOfficer).await;
    let stranger =
        member_with_role(db.migrator(), db.app_user(), other, DefaultRole::HrAdmin).await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let t = *tenant.tenant_id.as_uuid();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة تجريبية', 'Synthetic Co') \
         RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let senior: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, 'SAU01', 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $2) \
         RETURNING id",
    )
    .bind(t)
    .bind(entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary) \
         VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', 40, 1000000)",
    )
    .bind(t)
    .bind(senior)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    // 2026-12-11 12:00 Riyadh.
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    World {
        eos: Eos::new(db.app_user().clone(), clock.clone()),
        custody: Custody::new(db.app_user().clone(), clock),
        db,
        tenant,
        owner,
        hr,
        officer,
        stranger,
        senior,
    }
}

async fn drain(w: &World) {
    let mut registry = JobRegistry::new();
    registry
        .register_job(
            eos::decision::DECISION_JOB,
            eos::decision::DecisionHandler {
                module: w.eos.clone(),
            },
            jobs::JobOptions::default(),
        )
        .unwrap();
    for event in [
        approvals::REQUEST_APPROVED,
        approvals::REQUEST_REJECTED,
        approvals::REQUEST_CANCELLED,
    ] {
        registry
            .subscribe(event, eos::decision::DECISION_JOB, Retry::UpTo(3))
            .unwrap();
    }
    let worker = Worker::new(
        w.db.app_worker().clone(),
        registry,
        WorkerConfig::new("eos-custody-test"),
    )
    .unwrap();
    for _ in 0..30 {
        if worker.run_once().await.unwrap() == 0 {
            break;
        }
    }
}

/// The owner approves `request` (the default chain is one OWNER step).
async fn approve(w: &World, request: Uuid) {
    let engine = &w.eos.approvals;
    let detail = approvals::requests::get(engine, &caller(&w.owner), request)
        .await
        .unwrap();
    assert_eq!(detail.request.status, RequestStatus::InApproval);
    approvals::requests::decide(
        engine,
        &caller(&w.owner),
        &meta(),
        request,
        &DecisionInput {
            decision: Decision::Approve,
            activation: detail.request.activation,
            comment: None,
        },
    )
    .await
    .unwrap();
    drain(w).await;
}

async fn assign(w: &World, code: &str, value: Option<i64>) -> Uuid {
    let hr = caller(&w.hr);
    let asset = custody::assets::create(
        &w.custody,
        &hr,
        &meta(),
        &AssetInput {
            asset_code: code.into(),
            category: AssetCategory::Laptop,
            type_id: None,
            name: "Synthetic laptop".into(),
            serial_number: None,
            value: value.map(Money::from_halalas),
            note: None,
        },
    )
    .await
    .unwrap();
    custody::assignments::assign(
        &w.custody,
        &hr,
        &meta(),
        &AssignmentInput {
            asset_id: asset.id,
            employee_id: w.senior,
            assigned_on: day(2026, 12, 1),
            condition: Condition::Good,
            signed_form: true,
            note: None,
            expected_return_on: None,
            accessories: None,
            request_id: None,
        },
    )
    .await
    .unwrap()
    .id
}

fn codes(error: &kernel::AppError) -> Vec<(String, String)> {
    error
        .details
        .iter()
        .map(|d| (d.field.clone(), d.code.clone()))
        .collect()
}

async fn sqlstate_of(w: &World, sql: &'static str, id: Uuid) -> Option<String> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    match sqlx::query(sql).bind(id).execute(&mut *tx).await {
        Ok(_) => None,
        Err(sqlx::Error::Database(error)) => error.code().map(|c| c.into_owned()),
        Err(other) => panic!("unexpected error {other}"),
    }
}

#[tokio::test]
async fn un_returned_custody_must_be_charged_or_waived_before_confirmation() {
    let w = world().await;
    let hr = caller(&w.hr);
    let laptop = assign(&w, "LT-1", Some(450_000)).await;
    let phone = assign(&w, "PH-1", None).await;

    // --- the draft lists the custody and cannot be sent ------------------------------------------
    let draft = eos::settlements::create(
        &w.eos,
        &hr,
        &meta(),
        &SettlementInput {
            employee_id: w.senior,
            termination_type: TerminationType::ContractEnd,
            last_working_day: day(2026, 12, 31),
            note: None,
        },
    )
    .await
    .unwrap();
    let base_net = draft.net_amount.halalas();
    assert_eq!(draft.custody.len(), 2);
    assert_eq!(draft.custody[0].assignment_id, laptop);
    assert_eq!(draft.custody[0].book_value, Money::from_halalas(450_000));
    assert_eq!(draft.custody[1].book_value, Money::from_halalas(0));
    assert!(draft.custody.iter().all(|i| i.charge.is_none()));
    assert_eq!(draft.custody_deduction, Money::from_halalas(0));
    assert!(draft.warnings.contains(&"CUSTODY_OUTSTANDING".to_owned()));
    let error = eos::settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(
        codes(&error),
        vec![("custody".to_owned(), "CUSTODY_OUTSTANDING".to_owned())]
    );
    let still = eos::settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert_eq!(still.status, SettlementStatus::Draft);

    // --- validation and permissions -----------------------------------------------------------------
    let charge = |id, amount| CustodyCharge {
        assignment_id: id,
        amount: Money::from_halalas(amount),
    };
    let error = eos::settlements::resolve_custody_of(
        &w.eos,
        &hr,
        &meta(),
        draft.id,
        &SettlementCustodyInput {
            charges: vec![charge(Uuid::from_u128(0xdead_beef), 1_000)],
            override_reason: None,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(
        codes(&error),
        vec![(
            "charges[0].assignment_id".to_owned(),
            "NOT_OUTSTANDING".to_owned()
        )]
    );
    let error = eos::settlements::resolve_custody_of(
        &w.eos,
        &hr,
        &meta(),
        draft.id,
        &SettlementCustodyInput {
            charges: vec![],
            override_reason: Some("too short".to_owned()),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    let partial = SettlementCustodyInput {
        charges: vec![charge(laptop, 300_000)],
        override_reason: None,
    };
    let error = eos::settlements::resolve_custody_of(
        &w.eos,
        &caller(&w.officer),
        &meta(),
        draft.id,
        &partial,
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let error = eos::settlements::resolve_custody_of(
        &w.eos,
        &caller(&w.stranger),
        &meta(),
        draft.id,
        &partial,
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);

    // --- charge one item: deducted, the other still blocks ------------------------------------------
    let charged = eos::settlements::resolve_custody_of(&w.eos, &hr, &meta(), draft.id, &partial)
        .await
        .unwrap();
    assert_eq!(charged.custody_deduction, Money::from_halalas(300_000));
    assert_eq!(charged.net_amount.halalas(), base_net - 300_000);
    assert_eq!(
        charged.custody[0].charge,
        Some(Money::from_halalas(300_000))
    );
    let line = charged
        .lines
        .iter()
        .find(|l| l.code == "CUSTODY_CHARGE")
        .unwrap();
    assert_eq!((line.amount, line.quantity), (300_000, Some(1)));
    assert!(charged.warnings.contains(&"CUSTODY_OUTSTANDING".to_owned()));
    let error = eos::settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);

    // --- waive the rest with a reason: audited, sendable ---------------------------------------------
    let reason = "Phone written off: lost on a field visit, see incident report";
    let waived = eos::settlements::resolve_custody_of(
        &w.eos,
        &hr,
        &meta(),
        draft.id,
        &SettlementCustodyInput {
            charges: vec![charge(laptop, 300_000)],
            override_reason: Some(format!("  {reason} ")),
        },
    )
    .await
    .unwrap();
    assert_eq!(waived.custody_override_reason.as_deref(), Some(reason));
    assert!(waived.warnings.contains(&"CUSTODY_WAIVED".to_owned()));
    assert!(!waived.warnings.contains(&"CUSTODY_OUTSTANDING".to_owned()));
    {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let after: serde_json::Value = sqlx::query_scalar(
            "SELECT after_data FROM audit_events WHERE tenant_id = $1 AND action = 'eos.settlement.custody_resolve' \
             AND entity_id = $2 ORDER BY occurred_at DESC LIMIT 1",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(draft.id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(after["override_reason"], reason);
        // audit::record stores only changed fields; the charges did not change in this step.
        assert!(after.get("charges").is_none());
    }
    let pending = eos::settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    assert_eq!(pending.status, SettlementStatus::PendingApproval);
    assert_eq!(pending.custody_deduction, Money::from_halalas(300_000));

    // Frozen once sent: the resolution cannot change, in the API or the database.
    let error = eos::settlements::resolve_custody_of(&w.eos, &hr, &meta(), draft.id, &partial)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(
        sqlstate_of(
            &w,
            "UPDATE eos_settlements SET custody_override_reason = NULL WHERE id = $1",
            draft.id
        )
        .await
        .as_deref(),
        Some("23514")
    );
    assert_eq!(
        sqlstate_of(
            &w,
            "UPDATE eos_settlements SET custody_deduction = 0, net_amount = net_amount + custody_deduction \
             WHERE id = $1",
            draft.id
        )
        .await
        .as_deref(),
        Some("23514")
    );

    // --- the custody changes before the approval: back to DRAFT --------------------------------------
    custody::assignments::return_asset(
        &w.custody,
        &hr,
        &meta(),
        phone,
        &ReturnInput {
            returned_on: day(2026, 12, 10),
            condition: Condition::Good,
            note: None,
            accessories_missing: None,
        },
    )
    .await
    .unwrap();
    approve(&w, pending.approval_request_id.unwrap()).await;
    let back = eos::settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert_eq!(back.status, SettlementStatus::Draft);
    assert!(back.warnings.contains(&"CUSTODY_CHANGED".to_owned()));

    // Recalculated: only the laptop is left, still charged; nothing blocks.
    let fresh =
        eos::settlements::recalculate(&w.eos, &hr, &meta(), draft.id, &RecalculateInput::default())
            .await
            .unwrap();
    assert_eq!(fresh.custody.len(), 1);
    assert_eq!(fresh.custody[0].charge, Some(Money::from_halalas(300_000)));
    assert_eq!(fresh.net_amount.halalas(), base_net - 300_000);
    assert!(
        !fresh
            .warnings
            .iter()
            .any(|w| w.starts_with("CUSTODY_") && w != "CUSTODY_CHANGED")
    );
    let pending = eos::settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    approve(&w, pending.approval_request_id.unwrap()).await;
    let confirmed = eos::settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert_eq!(confirmed.status, SettlementStatus::Confirmed);
    assert_eq!(confirmed.custody_deduction, Money::from_halalas(300_000));
    assert_eq!(confirmed.net_amount.halalas(), base_net - 300_000);

    // T-0154 B3: the charged laptop is closed with the settlement, and the clearance is printed.
    let closed = custody::assignments::get(&w.custody, &hr, laptop)
        .await
        .unwrap();
    assert_eq!(closed.status, AssignmentStatus::Settled);
    assert_eq!(closed.settled_as, Some(CustodySettledAs::Charged));
    let asset = custody::assets::get(&w.custody, &hr, closed.asset_id)
        .await
        .unwrap();
    assert_eq!(asset.state, AssetState::Lost);
    let pdf = custody::receipts::clearance(
        &w.custody,
        &hr,
        &meta(),
        w.senior,
        custody::receipts::CustodyPrintLanguage::Ar,
    )
    .await
    .unwrap();
    assert!(pdf.bytes.starts_with(b"%PDF"));
}

/// T-0231: a changed attendance day that no run has is said on the settlement. A later run can still cover him, for no end of his service is
/// recorded, so the settlement does not take it (T-0290): it changes no amount and stops nothing.
#[tokio::test]
async fn an_open_attendance_difference_is_told_on_the_settlement() {
    const CODE: &str = "ATTENDANCE_DIFFERENCES_OPEN";
    let w = world().await;
    let hr = caller(&w.hr);
    let before = eos::settlements::create(
        &w.eos,
        &hr,
        &meta(),
        &SettlementInput {
            employee_id: w.senior,
            termination_type: TerminationType::ContractEnd,
            last_working_day: day(2026, 12, 31),
            note: None,
        },
    )
    .await
    .unwrap();
    assert!(!before.warnings.iter().any(|code| code == CODE));

    let absent = attendance::sheet::SheetDayValue {
        status: attendance::compute::DayStatus::Absent,
        leave_type_code: None,
        ..attendance::sheet::SheetDayValue::on_leave("")
    };
    let absent = serde_json::to_value(&absent).unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for statement in [
        "INSERT INTO time_sheets (tenant_id, legal_entity_id, month) \
         SELECT $1, legal_entity_id, DATE '2026-11-01' FROM employees WHERE id = $2 AND $3::uuid IS NOT NULL AND $4::jsonb IS NOT NULL",
        "INSERT INTO time_sheet_versions (tenant_id, sheet_id, version_no, closed_through, policy, \
         confirmed_by_membership_id) SELECT $1, id, 1, DATE '2026-11-30', '{}', $3 FROM time_sheets \
         WHERE $2::uuid IS NOT NULL AND $4::jsonb IS NOT NULL",
        "UPDATE time_sheets SET current_version_id = (SELECT id FROM time_sheet_versions) \
         WHERE tenant_id = $1 AND $2::uuid IS NOT NULL AND $3::uuid IS NOT NULL AND $4::jsonb IS NOT NULL",
        "INSERT INTO time_sheet_differences (tenant_id, version_id, employee_id, work_date, cause, day_before, day_after) \
         SELECT $1, id, $2, DATE '2026-11-08', 'PUNCH', NULL, $4 FROM time_sheet_versions \
         WHERE $3::uuid IS NOT NULL",
    ] {
        let done = sqlx::query(statement)
            .bind(w.tenant.tenant_id.as_uuid())
            .bind(w.senior)
            .bind(w.owner.membership_id)
            .bind(&absent)
            .execute(&mut *tx)
            .await
            .unwrap();
        assert_eq!(done.rows_affected(), 1, "{statement}");
    }
    tx.commit().await.unwrap();
    let again = RecalculateInput {
        termination_type: None,
        last_working_day: None,
    };
    let after = eos::settlements::recalculate(&w.eos, &hr, &meta(), before.id, &again)
        .await
        .unwrap();
    assert!(after.warnings.iter().any(|code| code == CODE));
    assert_eq!(after.net_amount, before.net_amount);
    w.db.drop_database().await;
}
