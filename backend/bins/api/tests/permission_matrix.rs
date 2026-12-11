//! T-0094: every default role × every endpoint through the real router, the real permission check
//! (`access::RoleAccess`) and PostgreSQL. The expected table below IS the reviewed default policy:
//! change it only together with the `PERMISSIONS` declarations. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use access::testing::{member, member_with_role, set_membership_status, tenant_with_roles};
use access::{DataScope, DefaultRole, Principal};
use api::routes::PERMISSION_REGISTRY;
use common::matrix::{Case, assert_covers_every_operation, check};
use db::testing::TestDb;
use kernel::TenantContext;
use serde_json::json;
use uuid::Uuid;

const OWNER: &[&str] = &["owner"];
const ADMINS: &[&str] = &["owner", "hr_admin"];
const HR: &[&str] = &["owner", "hr_admin", "hr_officer"];

/// Endpoints with no permission code: no authentication (`/health`, `/openapi.json`), or the
/// session endpoints that start / end a session (T-0093; tested in `tests/auth_api.rs`).
const PUBLIC: [(&str, &str); 7] = [
    ("GET", "/health"),
    ("GET", "/openapi.json"),
    ("POST", "/v1/auth/login"),
    ("POST", "/v1/auth/callback"),
    ("GET", "/v1/auth/session"),
    ("POST", "/v1/auth/switch"),
    ("POST", "/v1/auth/logout"),
];

/// Ids inside one tenant that the requests point at.
struct Fixture {
    legal_entity_id: Uuid,
    /// A member holding `manager` (TEAM), target of assign / unassign.
    target: Principal,
}

fn cases(fixture: &Fixture) -> Vec<Case> {
    let entity = fixture.legal_entity_id;
    let target = fixture.target.membership_id;
    let legal_entity = json!({
        "name_ar": "منشأة تجريبية",
        "name_en": "Synthetic Branch",
        "status": "ACTIVE"
    });
    let case = |method, template, uri: String, body, allowed| Case {
        method,
        template,
        uri,
        body,
        allowed,
    };
    vec![
        case(
            "GET",
            "/v1/tenancy/company-profile",
            "/v1/tenancy/company-profile".into(),
            None,
            HR,
        ),
        case(
            "PUT",
            "/v1/tenancy/company-profile",
            "/v1/tenancy/company-profile".into(),
            Some(json!({"display_name_ar": "شركة", "display_name_en": "Co"})),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/tenancy/legal-entities",
            "/v1/tenancy/legal-entities".into(),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/tenancy/legal-entities",
            "/v1/tenancy/legal-entities".into(),
            Some(legal_entity.clone()),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/tenancy/legal-entities/{legal_entity_id}",
            format!("/v1/tenancy/legal-entities/{entity}"),
            None,
            HR,
        ),
        case(
            "PUT",
            "/v1/tenancy/legal-entities/{legal_entity_id}",
            format!("/v1/tenancy/legal-entities/{entity}"),
            Some(legal_entity),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/tenancy/settings",
            "/v1/tenancy/settings".into(),
            None,
            HR,
        ),
        case(
            "PATCH",
            "/v1/tenancy/settings",
            "/v1/tenancy/settings".into(),
            Some(json!({"changes": [{"key": "general.timezone", "value": "Asia/Riyadh"}]})),
            OWNER,
        ),
        case(
            "GET",
            "/v1/tenancy/feature-flags",
            "/v1/tenancy/feature-flags".into(),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/audit/events",
            "/v1/audit/events".into(),
            None,
            ADMINS,
        ),
        case(
            "GET",
            "/v1/access/permissions",
            "/v1/access/permissions".into(),
            None,
            ADMINS,
        ),
        case(
            "GET",
            "/v1/access/roles",
            "/v1/access/roles".into(),
            None,
            ADMINS,
        ),
        case(
            "GET",
            "/v1/access/users",
            "/v1/access/users".into(),
            None,
            ADMINS,
        ),
        case(
            "POST",
            "/v1/access/users/{membership_id}/roles",
            format!("/v1/access/users/{target}/roles"),
            Some(json!({"role_code": "employee", "scope": "SELF"})),
            OWNER,
        ),
        case(
            "DELETE",
            "/v1/access/users/{membership_id}/roles/{role_code}",
            format!("/v1/access/users/{target}/roles/manager"),
            None,
            OWNER,
        ),
    ]
}

/// A tenant with default roles, one legal entity and a target member.
async fn make_fixture(db: &TestDb) -> (TenantContext, Fixture) {
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &PERMISSION_REGISTRY).await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let legal_entity_id = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en, status) \
         VALUES ($1, 'منشأة', 'Synthetic', 'active') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let target = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("manager", DataScope::Team)],
    )
    .await;
    (
        tenant,
        Fixture {
            legal_entity_id,
            target,
        },
    )
}

#[test]
fn the_matrix_lists_every_documented_operation() {
    let fixture = Fixture {
        legal_entity_id: Uuid::nil(),
        target: Principal {
            tenant: TenantContext {
                tenant_id: kernel::TenantId::generate(),
            },
            user_id: kernel::UserId::generate(),
            membership_id: Uuid::nil(),
        },
    };
    assert_covers_every_operation(&cases(&fixture), &PUBLIC);
}

#[test]
fn the_registry_is_valid() {
    assert_eq!(PERMISSION_REGISTRY.problems(), Vec::<String>::new());
}

#[tokio::test]
async fn every_default_role_against_every_endpoint() {
    let db = TestDb::create().await;
    for role in DefaultRole::ALL {
        // A fresh tenant per role: one role's writes never change another role's outcome.
        let (tenant, fixture) = make_fixture(&db).await;
        let principal = member_with_role(db.migrator(), db.app_user(), tenant, role).await;
        for case in cases(&fixture) {
            let allowed = case.allowed.contains(&role.code());
            check(db.app_user(), role.code(), principal, &case, allowed).await;
        }
    }
    db.drop_database().await;
}

#[tokio::test]
async fn callers_without_a_usable_membership_are_refused_everywhere() {
    let db = TestDb::create().await;
    let (tenant, fixture) = make_fixture(&db).await;
    // A member without any role.
    let no_role = member(db.migrator(), db.app_user(), tenant, &[]).await;
    // An owner whose membership is suspended (T-0040 AC-S5: re-read on every request).
    let suspended =
        member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    set_membership_status(db.app_user(), &suspended, "suspended").await;
    // No membership in this tenant at all, e.g. a platform administrator (spec §2: never reads
    // tenant data by default) or an owner of ANOTHER tenant.
    let outsider = Principal {
        membership_id: Uuid::now_v7(),
        ..no_role
    };
    let (_, other_fixture) = make_fixture(&db).await;
    let other_tenant_owner = member_with_role(
        db.migrator(),
        db.app_user(),
        other_fixture.target.tenant,
        DefaultRole::Owner,
    )
    .await;
    let foreign_owner_here = Principal {
        tenant,
        ..other_tenant_owner
    };
    for (who, principal) in [
        ("member without role", no_role),
        ("suspended owner", suspended),
        ("platform admin / outsider", outsider),
        ("owner of another tenant", foreign_owner_here),
    ] {
        for case in cases(&fixture) {
            check(db.app_user(), who, principal, &case, false).await;
        }
    }
    db.drop_database().await;
}
