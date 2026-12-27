//! T-0116 q818-1: the identity numbers of an employee through the real router. The national ID, iqama and passport
//! numbers and the identity document numbers are masked on every read, a masked value sent back keeps the stored
//! number, the search still finds the whole number, and one is shown whole only with the reveal right, audited and
//! never cached. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use access::DefaultRole;
use access::testing::{member_with_role, tenant_with_roles};
use axum::http::{StatusCode, header};
use common::matrix::{app_as, request};
use common::{json_body, send};
use db::testing::TestDb;
use serde_json::{Value, json};
use uuid::Uuid;

const NATIONAL_ID: &str = "1000000001";
const PASSPORT: &str = "A1234567";

#[tokio::test]
async fn identity_numbers_are_masked_kept_on_echo_found_and_revealed_with_the_right() {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(
        db.migrator(),
        db.app_user(),
        &api::routes::PERMISSION_REGISTRY,
    )
    .await;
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
    let as_admin = || app_as(db.app_user().clone(), admin);
    let mut body = json!({
        "employee_code": "E1",
        "first_name_ar": "موظف",
        "family_name_ar": "تجريبي",
        "first_name_en": "Synthetic",
        "family_name_en": "Employee",
        "nationality": "SAU",
        "gender": "MALE",
        "hire_date": "2026-01-01",
        "legal_entity_id": entity,
        "national_id": NATIONAL_ID,
        "passport_number": PASSPORT
    });
    let response = send(
        as_admin(),
        request("POST", "/v1/people/employees", Some(&body)),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let created = json_body(response).await;
    let employee = created["id"].as_str().unwrap().to_owned();
    // Masked on create and on every read.
    assert_masked(&created);
    let uri = format!("/v1/people/employees/{employee}");
    let response = send(as_admin(), request("GET", &uri, None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let record = json_body(response).await;
    assert_masked(&record);

    // The read sent back as it came (masks included) keeps the stored numbers and passes every check.
    body["national_id"] = record["national_id"].clone();
    body["passport_number"] = record["passport_number"].clone();
    body["first_name_en"] = json!("Changed");
    let response = send(as_admin(), request("PUT", &uri, Some(&body))).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_masked(&json_body(response).await);
    assert_eq!(
        reveal(&db, admin, &employee, "NATIONAL_ID").await,
        json!(NATIONAL_ID)
    );
    assert_eq!(
        reveal(&db, admin, &employee, "PASSPORT_NUMBER").await,
        json!(PASSPORT)
    );
    assert_eq!(
        reveal(&db, admin, &employee, "IQAMA_NUMBER").await,
        Value::Null
    );

    // The search runs on the whole number; the list column shows it masked.
    let response = send(
        as_admin(),
        request(
            "GET",
            &format!("/v1/people/employees?q={NATIONAL_ID}&columns=ID_NUMBER,PASSPORT_NUMBER"),
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let page = json_body(response).await;
    assert_eq!(page["items"].as_array().unwrap().len(), 1);
    assert_eq!(page["items"][0]["id_number"], json!("******0001"));
    assert_eq!(page["items"][0]["passport_number"], json!("****4567"));
    assert!(!page.to_string().contains(NATIONAL_ID));
    // A second employee with the same national ID is still refused (the duplicate check sees the whole number).
    body["employee_code"] = json!("E2");
    body["national_id"] = json!(NATIONAL_ID);
    body["passport_number"] = Value::Null;
    let response = send(
        as_admin(),
        request("POST", "/v1/people/employees", Some(&body)),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);

    // Identity documents: masked on create, list and update; the mask sent back keeps the number.
    let documents = format!("{uri}/documents");
    let document_body = json!({"document_type": "PASSPORT", "number": PASSPORT});
    let response = send(
        as_admin(),
        request("POST", &documents, Some(&document_body)),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let document = json_body(response).await;
    assert_eq!(document["number"], json!("****4567"));
    let document_id = document["id"].as_str().unwrap().to_owned();
    let response = send(as_admin(), request("GET", &documents, None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    let list = json_body(response).await;
    assert_eq!(list["items"][0]["number"], json!("****4567"));
    assert!(!list.to_string().contains(PASSPORT));
    let response = send(
        as_admin(),
        request(
            "PUT",
            &format!("{documents}/{document_id}"),
            Some(&json!({"document_type": "PASSPORT", "number": "****4567", "issue_place": "Riyadh"})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json_body(response).await["number"], json!("****4567"));

    // The document reveal: 403 without the right, the whole number with it, never cached.
    let reveal_document = format!("{documents}/{document_id}/reveal");
    let response = send(
        app_as(db.app_user().clone(), officer),
        request("POST", &reveal_document, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert!(!json_body(response).await.to_string().contains(PASSPORT));
    let response = send(as_admin(), request("POST", &reveal_document, None)).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(
        json_body(response).await,
        json!({
            "employee_id": employee,
            "document_id": document_id,
            "document_type": "PASSPORT",
            "number": PASSPORT
        })
    );

    // HR officer has no reveal right by default: 403, and nothing in the answer.
    let response = send(
        app_as(db.app_user().clone(), officer),
        request(
            "POST",
            &format!("{uri}/identity-numbers/reveal"),
            Some(&json!({"field": "NATIONAL_ID"})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert!(!json_body(response).await.to_string().contains(NATIONAL_ID));
    // An account field is not an identity number.
    let response = send(
        as_admin(),
        request(
            "POST",
            &format!("{uri}/identity-numbers/reveal"),
            Some(&json!({"field": "IBAN"})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    // Every reveal is audited with the field, never the number.
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let audited: Vec<Value> = sqlx::query_scalar(
        "SELECT after_data FROM audit_events \
         WHERE action = 'people.employee.identity_number.reveal' ORDER BY occurred_at, id",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    let leaked: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM audit_events \
         WHERE coalesce(after_data::text, '') LIKE '%' || $1 || '%' OR coalesce(after_data::text, '') LIKE '%' || $2 || '%')",
    )
    .bind(NATIONAL_ID)
    .bind(PASSPORT)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert!(!leaked, "a whole number in the audit log");
    let fields: Vec<&str> = audited
        .iter()
        .map(|after| after["field"].as_str().unwrap())
        .collect();
    assert_eq!(
        fields,
        [
            "NATIONAL_ID",
            "PASSPORT_NUMBER",
            "IQAMA_NUMBER",
            "DOCUMENT_NUMBER"
        ]
    );
    assert_eq!(audited[2]["recorded"], json!(false));
    db.drop_database().await;
}

fn assert_masked(employee: &Value) {
    assert_eq!(employee["national_id"], json!("******0001"));
    assert_eq!(employee["passport_number"], json!("****4567"));
    assert_eq!(employee["iqama_number"], Value::Null);
    let text = employee.to_string();
    assert!(!text.contains(NATIONAL_ID) && !text.contains(PASSPORT));
}

async fn reveal(db: &TestDb, member: access::Principal, employee: &str, field: &str) -> Value {
    let response = send(
        app_as(db.app_user().clone(), member),
        request(
            "POST",
            &format!("/v1/people/employees/{employee}/identity-numbers/reveal"),
            Some(&json!({ "field": field })),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let shown = json_body(response).await;
    assert_eq!(shown["field"], json!(field));
    shown["value"].clone()
}
