//! T-0135: the permission catalog of a database built ONLY from migrations (no
//! `access::testing::seed_catalog`) equals the complete [`PERMISSION_REGISTRY`], and a new company's
//! default roles can be created on it. A code registered by a crate but missing from every migration
//! fails here, not on the first real company in staging / production. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use access::roles;
use access::testing::CollectingLog;
use access::{DefaultRole, Registry};
use api::routes::PERMISSION_REGISTRY;
use db::testing::TestDb;
use kernel::{TenantContext, TenantId};

/// (module, description) per code.
type Catalog = BTreeMap<String, (String, String)>;

fn registry_catalog(registry: &Registry) -> Catalog {
    registry
        .catalog_rows()
        .into_iter()
        .map(|(code, module, description)| {
            (code.to_owned(), (module.to_owned(), description.to_owned()))
        })
        .collect()
}

async fn migrated_catalog(db: &TestDb) -> Catalog {
    let rows: Vec<(String, String, String)> =
        sqlx::query_as("SELECT code, module, description FROM permissions ORDER BY code")
            .fetch_all(db.migrator())
            .await
            .expect("read permission catalog");
    rows.into_iter()
        .map(|(code, module, description)| (code, (module, description)))
        .collect()
}

/// Names every difference, so a failing run says which migration row to add or fix.
fn differences(registry: &Catalog, migrated: &Catalog) -> Vec<String> {
    let mut problems = Vec::new();
    for (code, row) in registry {
        match migrated.get(code) {
            None => problems.push(format!("{code}: registered but in no migration")),
            Some(found) if found != row => problems.push(format!(
                "{code}: migration has {found:?}, the crate's PermissionDef has {row:?}"
            )),
            Some(_) => {}
        }
    }
    for code in migrated.keys() {
        if !registry.contains_key(code) {
            problems.push(format!("{code}: in a migration but no crate registers it"));
        }
    }
    problems
}

#[tokio::test]
async fn migrated_catalog_equals_the_complete_registry() {
    assert_eq!(PERMISSION_REGISTRY.problems(), Vec::<String>::new());
    let db = TestDb::create().await;
    let registry = registry_catalog(&PERMISSION_REGISTRY);
    let migrated = migrated_catalog(&db).await;
    assert_eq!(differences(&registry, &migrated), Vec::<String>::new());
    assert_eq!(migrated.len(), PERMISSION_REGISTRY.iter().count());
    db.drop_database().await;
}

#[test]
fn the_comparison_names_missing_changed_and_stale_codes() {
    // Negative control: the check above can fail.
    let row = |module: &str, description: &str| (module.to_owned(), description.to_owned());
    let registry: Catalog = [
        ("a.b.read".to_owned(), row("a", "Read")),
        ("a.b.write".to_owned(), row("a", "Write")),
    ]
    .into();
    let migrated: Catalog = [
        ("a.b.read".to_owned(), row("a", "Read it")),
        ("a.c.read".to_owned(), row("a", "Old")),
    ]
    .into();
    let problems = differences(&registry, &migrated);
    assert_eq!(problems.len(), 3, "{problems:?}");
    assert!(problems[0].starts_with("a.b.read: migration has"));
    assert_eq!(problems[1], "a.b.write: registered but in no migration");
    assert_eq!(
        problems[2],
        "a.c.read: in a migration but no crate registers it"
    );
}

#[tokio::test]
async fn default_roles_of_a_new_company_sync_on_a_migrations_only_database() {
    let db = TestDb::create().await;
    let tenant = TenantContext {
        tenant_id: TenantId::generate(),
    };
    sqlx::query(
        "INSERT INTO tenants (id, name_ar, name_en) VALUES ($1, 'شركة تجريبية', 'Synthetic Co')",
    )
    .bind(tenant.tenant_id.as_uuid())
    .execute(db.migrator())
    .await
    .expect("insert tenant");

    let mut tx = db.app_user().begin_tenant(&tenant).await.expect("begin");
    roles::sync_system_roles(&mut tx, &PERMISSION_REGISTRY, &CollectingLog::default())
        .await
        .expect("default roles sync without seeding the catalog");
    tx.commit().await.expect("commit");

    // OWNER holds every registered code; each default role holds exactly its registry defaults.
    // Read under the tenant's RLS context, like production code.
    let mut tx = db.app_user().begin_tenant(&tenant).await.expect("begin");
    for role in DefaultRole::ALL {
        let mut held: Vec<String> = sqlx::query_scalar(
            "SELECT rp.permission_code FROM role_permissions rp \
             JOIN roles r ON r.tenant_id = rp.tenant_id AND r.id = rp.role_id \
             WHERE r.tenant_id = $1 AND r.code = $2",
        )
        .bind(tenant.tenant_id.as_uuid())
        .bind(role.code())
        .fetch_all(&mut *tx)
        .await
        .expect("read role permissions");
        held.sort_unstable();
        assert_eq!(
            held,
            PERMISSION_REGISTRY.defaults_of(role),
            "{}",
            role.code()
        );
    }
    assert_eq!(
        PERMISSION_REGISTRY.defaults_of(DefaultRole::Owner).len(),
        PERMISSION_REGISTRY.iter().count()
    );
    tx.commit().await.expect("commit");
    db.drop_database().await;
}
