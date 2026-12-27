//! T-0116 s788-1 / q788-2: the payroll details of an employee through the real router. The account numbers are
//! masked on every read, one is shown whole only with its own right, and both answers are never cached. Synthetic
//! data only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use access::DefaultRole;
use access::testing::{member_with_role, tenant_with_roles};
use axum::http::{StatusCode, header};
use common::matrix::{app_as, request};
use common::{json_body, send};
use db::testing::TestDb;
use serde_json::json;
use uuid::Uuid;

#[tokio::test]
async fn numbers_are_masked_revealed_with_the_right_and_never_cached() {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(
        db.migrator(),
        db.app_user(),
        &api::routes::PERMISSION_REGISTRY,
    )
    .await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let admin = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let officer =
        member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrOfficer).await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let body = json!({
        "employee_code": "E1",
        "first_name_ar": "موظف",
        "family_name_ar": "تجريبي",
        "first_name_en": "Synthetic",
        "family_name_en": "Employee",
        "nationality": "SAU",
        "gender": "MALE",
        "hire_date": "2026-01-01",
        "legal_entity_id": entity,
        "iban": "SA0380000000608010167519"
    });
    let response = send(
        app_as(db.app_user().clone(), admin),
        request("POST", "/v1/people/employees", Some(&body)),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let created = json_body(response).await;
    let employee = created["id"].as_str().unwrap().to_owned();
    // s818-1: the employee record shows the IBAN masked too, on create and on every read.
    assert_eq!(created["iban"], json!("********************7519"));
    let response = send(
        app_as(db.app_user().clone(), admin),
        request("GET", &format!("/v1/people/employees/{employee}"), None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let record = json_body(response).await;
    assert_eq!(record["iban"], json!("********************7519"));
    assert!(!record.to_string().contains("SA038"));

    // HR reads the details masked, never cached.
    let uri = format!("/v1/people/employees/{employee}/payroll-details");
    let response = send(
        app_as(db.app_user().clone(), admin),
        request("GET", &uri, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let details = json_body(response).await;
    assert_eq!(details["iban_masked"], json!("********************7519"));
    assert!(!details.to_string().contains("SA038"));

    // HR officer has no reveal right by default: 403, and nothing in the answer.
    let reveal = format!("{uri}/reveal");
    let response = send(
        app_as(db.app_user().clone(), officer),
        request("POST", &reveal, Some(&json!({"field": "IBAN"}))),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert!(!json_body(response).await.to_string().contains("SA038"));

    // HR admin holds the reveal right by default: the whole number, never cached.
    let response = send(
        app_as(db.app_user().clone(), admin),
        request("POST", &reveal, Some(&json!({"field": "IBAN"}))),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let shown = json_body(response).await;
    assert_eq!(
        shown,
        json!({"employee_id": employee, "field": "IBAN", "value": "SA0380000000608010167519"})
    );

    // An unknown field is refused.
    let response = send(
        app_as(db.app_user().clone(), owner),
        request("POST", &reveal, Some(&json!({"field": "NATIONAL_ID"}))),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    db.drop_database().await;
}
