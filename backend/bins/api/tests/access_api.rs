//! T-0094: `/v1/access/*` through the real router, `RoleAccess` and PostgreSQL: response shapes,
//! audit rows + security alerts of a role change, error format. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use access::DefaultRole;
use access::testing::{member, member_with_role, tenant_with_roles};
use api::routes::PERMISSION_REGISTRY;
use axum::http::StatusCode;
use common::matrix::{app_as, request};
use common::{json_body, send};
use db::testing::TestDb;
use serde_json::json;

#[tokio::test]
async fn owner_manages_roles_and_every_change_is_audited_with_an_alert() {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &PERMISSION_REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let target = member(db.migrator(), db.app_user(), tenant, &[]).await;
    let app = || app_as(db.app_user().clone(), owner);

    let response = send(app(), request("GET", "/v1/access/permissions", None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response).await;
    let codes: Vec<&str> = body["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["code"].as_str().unwrap())
        .collect();
    assert_eq!(codes.len(), PERMISSION_REGISTRY.iter().count());
    assert!(codes.contains(&"platform.role.assign") && codes.contains(&"platform.audit.read"));

    let response = send(app(), request("GET", "/v1/access/roles", None)).await;
    let body = json_body(response).await;
    assert_eq!(body["roles"][0]["code"], "owner");
    assert_eq!(body["roles"][0]["is_system"], true);
    assert_eq!(
        body["roles"][0]["permissions"].as_array().unwrap().len(),
        codes.len(),
        "owner holds every registered permission"
    );

    let assign = json!({"role_code": "hr_officer", "scope": "ALL"});
    let uri = format!("/v1/access/users/{}/roles", target.membership_id);
    let response = send(app(), request("POST", &uri, Some(&assign))).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let assignment = json_body(response).await;
    assert_eq!(assignment["role_code"], "hr_officer");
    assert_eq!(assignment["scope"], "ALL");
    assert_eq!(assignment["legal_entity_id"], json!(null));

    // Same again → 409 with a field code.
    let response = send(app(), request("POST", &uri, Some(&assign))).await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let body = json_body(response).await;
    assert_eq!(body["error"]["details"][0]["code"], "ALREADY_ASSIGNED");

    // Unknown fields are refused (deny_unknown_fields), without echoing input.
    let response = send(
        app(),
        request(
            "POST",
            &uri,
            Some(&json!({"role_code": "manager", "scope": "TEAM", "grant_all": true})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    let response = send(app(), request("DELETE", &format!("{uri}/hr_officer"), None)).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    let response = send(app(), request("GET", "/v1/access/users", None)).await;
    let body = json_body(response).await;
    assert_eq!(body["items"].as_array().unwrap().len(), 2);
    assert_eq!(body["page"]["has_more"], false);

    // Audit: each change has its event AND a security alert, actor = the owner.
    let response = send(app(), request("GET", "/v1/audit/events", None)).await;
    let body = json_body(response).await;
    let actions: Vec<&str> = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|event| event["action"].as_str().unwrap())
        .collect();
    for expected in [
        "access.role_assignment.create",
        "security_alert.role_assignment.create",
        "access.role_assignment.delete",
        "security_alert.role_assignment.delete",
    ] {
        assert!(actions.contains(&expected), "{expected} in {actions:?}");
    }
    for event in body["items"].as_array().unwrap() {
        assert_eq!(event["actor_user_id"], json!(owner.user_id.as_uuid()));
        assert_eq!(event["entity_type"], "membership_role");
    }
    db.drop_database().await;
}

#[tokio::test]
async fn escalation_is_refused_over_http() {
    // HR_ADMIN holds no `platform.role.assign`: it cannot make itself (or anyone) an owner.
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &PERMISSION_REGISTRY).await;
    let hr_admin =
        member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let uri = format!("/v1/access/users/{}/roles", hr_admin.membership_id);
    let response = send(
        app_as(db.app_user().clone(), hr_admin),
        request(
            "POST",
            &uri,
            Some(&json!({"role_code": "owner", "scope": "ALL"})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let body = json_body(response).await;
    assert!(
        !body.to_string().contains("platform."),
        "the denial names no permission"
    );
    db.drop_database().await;
}
