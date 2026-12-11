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
    employee_id: Uuid,
    org_unit_id: Uuid,
    position_id: Uuid,
    document_id: Uuid,
    contract_id: Uuid,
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
    let mut cases = vec![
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
    ];
    cases.extend(people_cases(fixture));
    cases
}

/// T-0117: `/v1/people/*`. Reads and writes: owner, hr_admin, hr_officer. Order matters inside one
/// tenant: updates before deactivate / deletes.
fn people_cases(fixture: &Fixture) -> Vec<Case> {
    let entity = fixture.legal_entity_id;
    let employee = fixture.employee_id;
    let unit = fixture.org_unit_id;
    let position = fixture.position_id;
    let document = fixture.document_id;
    let contract = fixture.contract_id;
    let employee_body = |code: &str| {
        json!({
            "employee_code": code,
            "first_name_ar": "موظف",
            "family_name_ar": "تجريبي",
            "first_name_en": "Synthetic",
            "family_name_en": "Employee",
            "nationality": "SAU",
            "gender": "MALE",
            "hire_date": "2026-01-01",
            "legal_entity_id": entity
        })
    };
    let contract_body = json!({
        "contract_type": "INDEFINITE",
        "start_date": "2026-01-01",
        "weekly_hours": 48,
        "basic_salary": 500000,
        "housing_allowance": 125000,
        "other_allowances": 0
    });
    let document_body = json!({
        "document_type": "PASSPORT",
        "number": "X0000001",
        "expiry_date": {"gregorian": "2030-01-01", "hijri": null, "calendar_source": "GREGORIAN"}
    });
    let unit_body = json!({"name_ar": "وحدة", "name_en": "Unit"});
    let position_body = json!({"title_ar": "وظيفة", "title_en": "Position"});
    let case = |method, template, uri: String, body| Case {
        method,
        template,
        uri,
        body,
        allowed: HR,
    };
    vec![
        case(
            "GET",
            "/v1/people/employees",
            "/v1/people/employees?q=synth&status=ACTIVE".into(),
            None,
        ),
        case(
            "POST",
            "/v1/people/employees",
            "/v1/people/employees".into(),
            Some(employee_body("NEW-1")),
        ),
        case(
            "GET",
            "/v1/people/employees/{employee_id}",
            format!("/v1/people/employees/{employee}"),
            None,
        ),
        case(
            "PUT",
            "/v1/people/employees/{employee_id}",
            format!("/v1/people/employees/{employee}"),
            Some(employee_body("SEED-1")),
        ),
        case(
            "GET",
            "/v1/people/employees/{employee_id}/events",
            format!("/v1/people/employees/{employee}/events"),
            None,
        ),
        case(
            "GET",
            "/v1/people/employees/{employee_id}/documents",
            format!("/v1/people/employees/{employee}/documents"),
            None,
        ),
        case(
            "POST",
            "/v1/people/employees/{employee_id}/documents",
            format!("/v1/people/employees/{employee}/documents"),
            Some(document_body.clone()),
        ),
        case(
            "PUT",
            "/v1/people/employees/{employee_id}/documents/{document_id}",
            format!("/v1/people/employees/{employee}/documents/{document}"),
            Some(document_body),
        ),
        case(
            "DELETE",
            "/v1/people/employees/{employee_id}/documents/{document_id}",
            format!("/v1/people/employees/{employee}/documents/{document}"),
            None,
        ),
        case(
            "GET",
            "/v1/people/documents/expiring",
            "/v1/people/documents/expiring?within_days=60".into(),
            None,
        ),
        case(
            "GET",
            "/v1/people/employees/{employee_id}/contracts",
            format!("/v1/people/employees/{employee}/contracts"),
            None,
        ),
        case(
            "POST",
            "/v1/people/employees/{employee_id}/contracts",
            format!("/v1/people/employees/{employee}/contracts"),
            Some(contract_body.clone()),
        ),
        case(
            "PUT",
            "/v1/people/employees/{employee_id}/contracts/{contract_id}",
            format!("/v1/people/employees/{employee}/contracts/{contract}"),
            Some(contract_body),
        ),
        case(
            "POST",
            "/v1/people/employees/{employee_id}/deactivate",
            format!("/v1/people/employees/{employee}/deactivate"),
            Some(json!({"end_date": "2026-12-31"})),
        ),
        case(
            "GET",
            "/v1/people/org-units",
            "/v1/people/org-units".into(),
            None,
        ),
        case(
            "POST",
            "/v1/people/org-units",
            "/v1/people/org-units".into(),
            Some(unit_body.clone()),
        ),
        case(
            "GET",
            "/v1/people/org-units/{org_unit_id}",
            format!("/v1/people/org-units/{unit}"),
            None,
        ),
        case(
            "PUT",
            "/v1/people/org-units/{org_unit_id}",
            format!("/v1/people/org-units/{unit}"),
            Some(unit_body),
        ),
        case(
            "DELETE",
            "/v1/people/org-units/{org_unit_id}",
            format!("/v1/people/org-units/{unit}"),
            None,
        ),
        case(
            "GET",
            "/v1/people/positions",
            "/v1/people/positions".into(),
            None,
        ),
        case(
            "POST",
            "/v1/people/positions",
            "/v1/people/positions".into(),
            Some(position_body.clone()),
        ),
        case(
            "GET",
            "/v1/people/positions/{position_id}",
            format!("/v1/people/positions/{position}"),
            None,
        ),
        case(
            "PUT",
            "/v1/people/positions/{position_id}",
            format!("/v1/people/positions/{position}"),
            Some(position_body),
        ),
        case(
            "DELETE",
            "/v1/people/positions/{position_id}",
            format!("/v1/people/positions/{position}"),
            None,
        ),
    ]
}

/// A tenant with default roles, one legal entity, a target member and one row of each people table
/// (the document without a number, written directly; unit and position unused, so deletable).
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
    let tenant_uuid = *tenant.tenant_id.as_uuid();
    let one = |sql: &'static str| sqlx::query_scalar::<_, Uuid>(sql).bind(tenant_uuid);
    let org_unit_id = one("INSERT INTO org_units (tenant_id, name_ar, name_en) VALUES ($1, 'وحدة', 'Unit') RETURNING id")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let position_id = one("INSERT INTO positions (tenant_id, title_ar, title_en) VALUES ($1, 'وظيفة', 'Position') RETURNING id")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let employee_id = one(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, family_name_en, \
           nationality, gender, hire_date, legal_entity_id) \
         SELECT $1, 'SEED-1', 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2026-01-01', id \
         FROM legal_entities WHERE tenant_id = $1 RETURNING id",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let document_id = one(
        "INSERT INTO identity_documents (tenant_id, employee_id, document_type, expiry_date) \
         SELECT $1, id, 'NATIONAL_ID', DATE '2026-12-31' FROM employees WHERE tenant_id = $1 RETURNING id",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let contract_id = one(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary) \
         SELECT $1, id, 'INDEFINITE', DATE '2026-01-01', 48, 500000 FROM employees WHERE tenant_id = $1 RETURNING id",
    )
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
            employee_id,
            org_unit_id,
            position_id,
            document_id,
            contract_id,
        },
    )
}

#[test]
fn the_matrix_lists_every_documented_operation() {
    let fixture = Fixture {
        legal_entity_id: Uuid::nil(),
        employee_id: Uuid::nil(),
        org_unit_id: Uuid::nil(),
        position_id: Uuid::nil(),
        document_id: Uuid::nil(),
        contract_id: Uuid::nil(),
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
