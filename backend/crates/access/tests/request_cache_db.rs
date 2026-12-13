//! T-0156: the per-request grant cache against a real PostgreSQL (TestDb, app_user + RLS).
//! Synthetic data only.
//!
//! - Inside a request scope, every permission check answers exactly what the uncached check
//!   answers (owner, a narrowed HR admin, an employee, a suspended member, a member of another
//!   tenant), for every permission code of the registry.
//! - A role change applies on the next request; a role change made inside a request through this
//!   crate applies to the next check of that same request.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use access::roles::{self, RoleAssignmentInput};
use access::testing::{
    CollectingLog, member, member_with_role, set_membership_status, tenant_with_roles,
};
use access::{
    AccessControl, Caller, DataScope, DefaultRole, Permission, Principal, Registry, RoleAccess,
    ScopeKind, request_cache,
};
use db::Database;
use db::testing::TestDb;
use kernel::TenantContext;
use uuid::Uuid;

const REGISTRY: Registry = Registry::new(&[access::PERMISSIONS]);

async fn grants_of(app: &Database, principal: Principal, codes: &[Permission]) -> Vec<String> {
    let mut tx = app.begin_tenant(&principal.tenant).await.unwrap();
    let mut out = Vec::new();
    for permission in codes {
        let grants = RoleAccess
            .grants(&mut tx, &principal, *permission)
            .await
            .unwrap();
        out.push(format!("{permission}: {:?}", grants.scopes()));
    }
    tx.commit().await.unwrap();
    out
}

async fn legal_entity(app: &Database, tenant: TenantContext) -> Uuid {
    let mut tx = app.begin_tenant(&tenant).await.unwrap();
    let id = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en, status) \
         VALUES ($1, 'منشأة', 'Synthetic Branch', 'active') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

#[tokio::test]
async fn cached_checks_answer_exactly_what_uncached_checks_answer() {
    let db = TestDb::create().await;
    let app = db.app_user();
    let tenant = tenant_with_roles(db.migrator(), app, &REGISTRY).await;
    let other_tenant = tenant_with_roles(db.migrator(), app, &REGISTRY).await;
    let entity = legal_entity(app, tenant).await;
    let owner = member_with_role(db.migrator(), app, tenant, DefaultRole::Owner).await;
    let narrowed = member(
        db.migrator(),
        app,
        tenant,
        &[
            ("hr_admin", DataScope::LegalEntity(entity)),
            ("employee", DataScope::OwnSelf),
        ],
    )
    .await;
    let staff = member(
        db.migrator(),
        app,
        tenant,
        &[("employee", DataScope::OwnSelf)],
    )
    .await;
    let suspended = member_with_role(db.migrator(), app, tenant, DefaultRole::HrAdmin).await;
    set_membership_status(app, &suspended, "suspended").await;
    let foreign = member_with_role(db.migrator(), app, other_tenant, DefaultRole::Owner).await;
    let codes: Vec<Permission> = REGISTRY.iter().map(|def| def.permission).collect();
    assert!(!codes.is_empty());

    for principal in [owner, narrowed, staff, suspended, foreign] {
        let uncached = grants_of(app, principal, &codes).await;
        // The same checks twice inside one request (the second round comes from the cache).
        let cached = request_cache::scope(async {
            let first = grants_of(app, principal, &codes).await;
            let second = grants_of(app, principal, &codes).await;
            assert_eq!(first, second);
            first
        })
        .await;
        assert_eq!(cached, uncached, "{principal:?}");
    }

    // Two principals in one request: the second is never answered from the first one's cache.
    request_cache::scope(async {
        let as_owner = grants_of(app, owner, &codes).await;
        let as_staff = grants_of(app, staff, &codes).await;
        assert_ne!(as_owner, as_staff);
        assert_eq!(as_staff, grants_of(app, staff, &codes).await);
    })
    .await;
}

#[tokio::test]
async fn a_role_change_applies_on_the_next_request_and_after_a_write_in_the_same_request() {
    let db = TestDb::create().await;
    let app = db.app_user();
    let tenant = tenant_with_roles(db.migrator(), app, &REGISTRY).await;
    let owner = member_with_role(db.migrator(), app, tenant, DefaultRole::Owner).await;
    let staff = member(
        db.migrator(),
        app,
        tenant,
        &[("employee", DataScope::OwnSelf)],
    )
    .await;
    let held = |principal: Principal| async move {
        let mut tx = app.begin_tenant(&tenant).await.unwrap();
        let grants = RoleAccess
            .grants(&mut tx, &principal, access::USER_READ)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        !grants.is_empty()
    };
    let log = CollectingLog::default();
    let owner_caller = Caller {
        principal: owner,
        access: &RoleAccess,
    };

    // Request 1: staff does not hold user.read; the owner gives him hr_admin in the same request;
    // the next check of the request sees it (the write cleared the cache).
    let assignment = request_cache::scope(async {
        assert!(!held(staff).await);
        let assignment = roles::assign_role(
            app,
            &owner_caller,
            &log,
            staff.membership_id,
            &RoleAssignmentInput {
                role_code: "hr_admin".to_owned(),
                scope: ScopeKind::All,
                legal_entity_id: None,
                org_unit_id: None,
            },
        )
        .await
        .unwrap();
        assert!(held(staff).await);
        assignment
    })
    .await;

    // Request 2: the role is removed outside any request (another session); the next request
    // reads the grants fresh.
    request_cache::scope(async {
        assert!(held(staff).await);
    })
    .await;
    let mut tx = app.begin_tenant(&tenant).await.unwrap();
    sqlx::query("DELETE FROM membership_roles WHERE tenant_id = $1 AND id = $2")
        .bind(tenant.tenant_id.as_uuid())
        .bind(assignment.id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    request_cache::scope(async {
        assert!(!held(staff).await);
    })
    .await;

    // A suspended membership loses everything on the next request.
    let hr = member_with_role(db.migrator(), app, tenant, DefaultRole::HrAdmin).await;
    request_cache::scope(async {
        assert!(held(hr).await);
    })
    .await;
    set_membership_status(app, &hr, "suspended").await;
    request_cache::scope(async {
        assert!(!held(hr).await);
    })
    .await;
}
