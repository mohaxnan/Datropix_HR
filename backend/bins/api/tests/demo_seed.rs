//! T-0132: the local demo stays complete. Against the real permission catalog (every migration,
//! plus the registry's own rows exactly as infra/docker/demo/seed.sql adds the platform codes that
//! no migration holds), the demo's role plan (`api::demo`) must give every catalog code to at least
//! one demo user, so no screen of the demo answers 403 to everybody. A module that adds codes to
//! the catalog without registering them fails here. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use access::testing::{member, seed_catalog};
use api::demo::{DEMO_USERS, PAYROLL_OFFICER_ROLE};
use api::routes::PERMISSION_REGISTRY;
use db::testing::TestDb;
use kernel::{TenantContext, TenantId};

#[tokio::test]
async fn every_catalog_permission_reaches_a_demo_user() {
    // Statement failures log their SQLSTATE; show them in the test output.
    let _ = tracing_subscriber::fmt().with_test_writer().try_init();
    let db = TestDb::create().await;
    seed_catalog(db.migrator(), &PERMISSION_REGISTRY).await;
    let tenant = TenantContext {
        tenant_id: TenantId::generate(),
    };
    sqlx::query(
        "INSERT INTO tenants (id, name_ar, name_en) VALUES ($1, 'شركة تجريبية', 'Synthetic Co')",
    )
    .bind(tenant.tenant_id.as_uuid())
    .execute(db.migrator())
    .await
    .unwrap();
    // One membership per demo user, without roles (the plan assigns them).
    let mut memberships = Vec::new();
    for demo in DEMO_USERS {
        let principal = member(db.migrator(), db.app_user(), tenant, &[]).await;
        memberships.push((demo.user_id, principal.membership_id));
    }

    // The whole global catalog (every migration + the registry rows), read as the migrator: the
    // runtime role has no grant on it.
    let catalog: Vec<String> = sqlx::query_scalar("SELECT code FROM permissions ORDER BY code")
        .fetch_all(db.migrator())
        .await
        .unwrap();
    assert!(catalog.len() >= api::demo::registry_codes().len());

    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let first = api::demo::seed_roles(&mut tx, &memberships).await.unwrap();
    let missing = api::demo::unreachable_codes(&mut tx, &catalog)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(
        missing.is_empty(),
        "catalog permissions no demo user holds (add them to a role in api::demo): {missing:?}"
    );
    assert!(first.assignments >= DEMO_USERS.len());

    // Idempotent: a second run (re-running scripts/demo-up) changes nothing.
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let second = api::demo::seed_roles(&mut tx, &memberships).await.unwrap();
    let payroll_codes: Vec<String> = sqlx::query_scalar(
        "SELECT rp.permission_code FROM role_permissions AS rp JOIN roles AS r \
           ON r.tenant_id = rp.tenant_id AND r.id = rp.role_id \
         WHERE rp.tenant_id = $1 AND r.code = $2 ORDER BY 1",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(PAYROLL_OFFICER_ROLE)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(first.roles, second.roles);
    assert_eq!(first.grants, second.grants);
    assert!(
        payroll_codes
            .iter()
            .all(|code| code.starts_with("payroll."))
            && !payroll_codes.is_empty(),
        "{payroll_codes:?}"
    );
    db.drop_database().await;
}
