//! The company of the custody tests (T-0154 B2). Synthetic data only. Today is 2026-12-11.
#![allow(dead_code)] // Each test file uses a different subset.

use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use custody::Custody;
use custody::assets::{Asset, AssetCategory, AssetInput, AssetState};
use custody::assignments::{
    AcknowledgeInput, Assignment, AssignmentInput, Condition, CustodyDisputeInput,
    CustodyDisputeReason, ReturnInput,
};
use db::testing::TestDb;
use kernel::{AppError, CivilDate, FakeClock, PageRequest, TenantContext};
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
pub const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    custody::PERMISSIONS,
]);
/// What the employee writes when he objects: never in an audit row.
pub const OBJECTION: &str = "synthetic objection text";

pub struct World {
    pub db: TestDb,
    pub tenant: TenantContext,
    pub custody: Custody,
    pub owner: Principal,
    /// Hands custody out; has no employee file.
    pub hr: Principal,
    /// The direct manager of both employees.
    pub manager: Principal,
    pub staff: Principal,
    /// The employee file of `staff`.
    pub holder: Uuid,
    /// An employee without a user.
    pub other: Uuid,
}

pub fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

pub fn meta() -> RequestMeta {
    RequestMeta::default()
}

/// A day of December 2026.
pub fn day(d: u32) -> CivilDate {
    CivilDate::from_ymd(2026, 12, d).unwrap()
}

pub fn page() -> PageRequest {
    PageRequest::new(None, None).unwrap()
}

/// (field, code) of the first problem.
pub fn problem(error: &AppError) -> (&str, &str) {
    (&error.details[0].field, &error.details[0].code)
}

pub async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let manager = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("manager", DataScope::Team)],
    )
    .await;
    let staff = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("employee", DataScope::OwnSelf)],
    )
    .await;
    let t = *tenant.tenant_id.as_uuid();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة تجريبية', 'Synthetic Co') \
         RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let mut ids: Vec<Uuid> = Vec::new();
    for code in ["MGR01", "SAU01", "SAU02"] {
        let id = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $3) \
             RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        ids.push(id);
    }
    sqlx::query("UPDATE employees SET manager_id = $2 WHERE tenant_id = $1 AND id IN ($3, $4)")
        .bind(t)
        .bind(ids[0])
        .bind(ids[1])
        .bind(ids[2])
        .execute(&mut *tx)
        .await
        .unwrap();
    for (employee, user) in [(ids[0], &manager), (ids[1], &staff)] {
        people::directory::seed_user_link(&mut tx, employee, user.membership_id)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    // 12:00 Riyadh.
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    World {
        custody: Custody::new(db.app_user().clone(), clock),
        db,
        tenant,
        owner,
        hr,
        manager,
        staff,
        holder: ids[1],
        other: ids[2],
    }
}

pub async fn asset(w: &World, code: &str, type_id: Option<Uuid>) -> Asset {
    custody::assets::create(
        &w.custody,
        &caller(&w.hr),
        &meta(),
        &AssetInput {
            asset_code: code.into(),
            category: AssetCategory::Laptop,
            type_id,
            name: "Synthetic laptop".into(),
            serial_number: Some(format!("SN-{code}")),
            value: None,
            note: None,
        },
    )
    .await
    .unwrap()
}

/// The built-in type of laptops.
pub async fn laptop_type(w: &World) -> Uuid {
    custody::types::list(&w.custody, &caller(&w.staff))
        .await
        .unwrap()
        .items
        .into_iter()
        .find(|t| t.built_in && t.category == AssetCategory::Laptop)
        .unwrap()
        .id
}

pub fn hand_over(asset_id: Uuid, employee_id: Uuid) -> AssignmentInput {
    AssignmentInput {
        asset_id,
        employee_id,
        assigned_on: day(1),
        condition: Condition::Good,
        signed_form: false,
        note: None,
        expected_return_on: None,
        accessories: None,
        request_id: None,
    }
}

pub async fn assign(w: &World, input: &AssignmentInput) -> Assignment {
    custody::assignments::assign(&w.custody, &caller(&w.hr), &meta(), input)
        .await
        .unwrap()
}

/// `staff` confirms the receipt.
pub async fn confirm(
    w: &World,
    id: Uuid,
    undertaking_id: Option<Uuid>,
) -> Result<Assignment, AppError> {
    custody::assignments::acknowledge(
        &w.custody,
        &caller(&w.staff),
        &meta(),
        id,
        &AcknowledgeInput { undertaking_id },
    )
    .await
}

/// `staff` objects to the hand-over.
pub async fn object(w: &World, id: Uuid) -> Assignment {
    custody::assignments::dispute(
        &w.custody,
        &caller(&w.staff),
        &meta(),
        id,
        &CustodyDisputeInput {
            reason: CustodyDisputeReason::MissingAccessories,
            note: Some(OBJECTION.into()),
        },
    )
    .await
    .unwrap()
}

pub fn back(condition: Condition) -> ReturnInput {
    ReturnInput {
        returned_on: day(10),
        condition,
        note: None,
        accessories_missing: None,
    }
}

pub async fn state_of(w: &World, asset: Uuid) -> AssetState {
    custody::assets::get(&w.custody, &caller(&w.hr), asset)
        .await
        .unwrap()
        .state
}

/// The notification kinds of one member, oldest first.
pub async fn told(w: &World, who: &Principal) -> Vec<String> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let kinds = sqlx::query_scalar(
        "SELECT kind FROM notifications WHERE tenant_id = $1 AND recipient_membership_id = $2 \
         ORDER BY created_at, kind",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(who.membership_id)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    kinds
}
