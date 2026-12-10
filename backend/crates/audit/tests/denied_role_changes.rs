//! T-0107: refused role changes leave a `security_alert.role_assignment.denied` row that commits
//! although the request fails, and a flood of refusals collapses into counted rows. Real access
//! services + real AccessChangeLog against PostgreSQL (app_user + RLS). Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use access::roles::{self, RoleAssignmentInput};
use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess, ScopeKind};
use audit::{AccessChangeLog, Actor, DenialLimiter, RequestMeta};
use db::testing::TestDb;
use kernel::{ErrorCode, TenantContext};
use serde_json::Value;
use uuid::Uuid;

const REGISTRY: Registry = Registry::new(&[access::PERMISSIONS]);

fn caller(principal: Principal) -> Caller<'static> {
    Caller {
        principal,
        access: &RoleAccess,
    }
}

/// A limiter of its own per test (the global one is shared by the whole process).
fn log_for(principal: &Principal) -> AccessChangeLog {
    let limiter: &'static DenialLimiter =
        Box::leak(Box::new(DenialLimiter::new(Duration::from_secs(600))));
    AccessChangeLog::with_limiter(
        Actor::from_principal(principal),
        RequestMeta::default(),
        limiter,
    )
}

fn input(role: &str, scope: ScopeKind) -> RoleAssignmentInput {
    RoleAssignmentInput {
        role_code: role.to_owned(),
        scope,
        legal_entity_id: None,
        org_unit_id: None,
    }
}

/// (action, actor_user_id, entity_id, after_data) of every row of the tenant, oldest first.
/// Read under RLS as the runtime role (RLS is forced, even for the table owner).
async fn rows(
    db: &TestDb,
    tenant: TenantContext,
) -> Vec<(String, Option<Uuid>, Option<Uuid>, Value)> {
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let rows = sqlx::query_as(
        "SELECT action, actor_user_id, entity_id, COALESCE(after_data, '{}'::jsonb) \
         FROM audit_events WHERE tenant_id = $1 ORDER BY occurred_at, id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    rows
}

#[tokio::test]
async fn every_kind_of_refusal_is_recorded_in_its_own_transaction() {
    let db = TestDb::create().await;
    let app = db.app_user();
    let tenant = tenant_with_roles(db.migrator(), app, &REGISTRY).await;
    let owner = member_with_role(db.migrator(), app, tenant, DefaultRole::Owner).await;
    let hr_admin = member_with_role(db.migrator(), app, tenant, DefaultRole::HrAdmin).await;
    let target = member(db.migrator(), app, tenant, &[]).await;

    // 1. No platform.role.assign → 403 MISSING_PERMISSION.
    let error = roles::assign_role(
        app,
        &caller(hr_admin),
        &log_for(&hr_admin),
        target.membership_id,
        &input("hr_officer", ScopeKind::All),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);

    // 2. LAST_OWNER → 409, and the alert row still commits.
    let error = roles::unassign_role(
        app,
        &caller(owner),
        &log_for(&owner),
        owner.membership_id,
        "owner",
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);

    let rows = rows(&db, tenant).await;
    let denied: Vec<_> = rows
        .iter()
        .filter(|(action, ..)| action == "security_alert.role_assignment.denied")
        .collect();
    assert_eq!(denied.len(), 2, "{rows:?}");
    // Nothing else was written by the refused requests (no change row, no change alert).
    assert!(
        rows.iter()
            .all(|(action, ..)| !action.starts_with("access.role_assignment")),
        "{rows:?}"
    );

    let (_, actor, entity, data) = denied[0];
    assert_eq!(*actor, Some(*hr_admin.user_id.as_uuid()));
    assert_eq!(*entity, Some(target.membership_id));
    assert_eq!(data["outcome"], "denied");
    assert_eq!(data["reason"], "MISSING_PERMISSION");
    assert_eq!(data["attempted"], "access.role_assignment.create");
    assert_eq!(data["role_code"], "hr_officer");
    assert_eq!(data["scope"], "ALL");
    assert_eq!(data["attempts_in_window"], 1);

    let (_, actor, entity, data) = denied[1];
    assert_eq!(*actor, Some(*owner.user_id.as_uuid()));
    assert_eq!(*entity, Some(owner.membership_id));
    assert_eq!(data["reason"], "LAST_OWNER");
    assert_eq!(data["attempted"], "access.role_assignment.delete");
    assert_eq!(data["role_code"], "owner");

    // The owner role is still there.
    let mut tx = app.begin_tenant(&tenant).await.unwrap();
    let held: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM membership_roles WHERE tenant_id = $1 AND membership_id = $2",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(owner.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(held, 1);
    db.drop_database().await;
}

#[tokio::test]
async fn a_flood_of_refusals_collapses_into_counted_rows() {
    let db = TestDb::create().await;
    let app = db.app_user();
    let tenant = tenant_with_roles(db.migrator(), app, &REGISTRY).await;
    let _owner = member_with_role(db.migrator(), app, tenant, DefaultRole::Owner).await;
    let attacker = member_with_role(db.migrator(), app, tenant, DefaultRole::Employee).await;
    let other = member_with_role(db.migrator(), app, tenant, DefaultRole::Manager).await;
    let target = member(db.migrator(), app, tenant, &[]).await;
    let log = log_for(&attacker);

    for _ in 0..25 {
        let error = roles::assign_role(
            app,
            &caller(attacker),
            &log,
            target.membership_id,
            &input("owner", ScopeKind::All),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden);
    }
    // Another actor sharing the same limiter is counted separately.
    let log_other = AccessChangeLog::with_limiter(
        Actor::from_principal(&other),
        RequestMeta::default(),
        log.limiter,
    );
    roles::unassign_role(
        app,
        &caller(other),
        &log_other,
        target.membership_id,
        "employee",
    )
    .await
    .unwrap_err();

    let rows = rows(&db, tenant).await;
    let counts: Vec<(Option<Uuid>, Value)> = rows
        .iter()
        .filter(|(action, ..)| action == "security_alert.role_assignment.denied")
        .map(|(_, actor, _, data)| (*actor, data["attempts_in_window"].clone()))
        .collect();
    assert_eq!(
        counts,
        [
            (Some(*attacker.user_id.as_uuid()), 1.into()),
            (Some(*attacker.user_id.as_uuid()), 10.into()),
            (Some(*other.user_id.as_uuid()), 1.into()),
        ],
        "25 refusals → rows at the 1st and 10th; the other actor has its own counter"
    );
    db.drop_database().await;
}
