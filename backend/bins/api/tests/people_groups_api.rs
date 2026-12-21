//! T-0240: employee groups through the real router, the real permission check and PostgreSQL: extra
//! managers and the UNDER_EMPLOYEE criterion on the wire. (The main matrix covers who may call each
//! operation.) Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use access::testing::{member_with_role, tenant_with_roles};
use access::{DefaultRole, Principal};
use api::routes::PERMISSION_REGISTRY;
use axum::http::StatusCode;
use common::matrix::{app_as, request};
use common::{json_body, send};
use db::testing::TestDb;
use serde_json::{Value, json};
use uuid::Uuid;

async fn call(
    db: &TestDb,
    who: Principal,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (StatusCode, Value) {
    let response = send(
        app_as(db.app_user().clone(), who),
        request(method, uri, body),
    )
    .await;
    (response.status(), json_body(response).await)
}

/// HR of a company with a line boss <- lead <- worker, plus one employee outside the line.
/// Returns (hr, [boss, lead, worker, aside]).
async fn company(db: &TestDb) -> (Principal, Vec<Uuid>) {
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &PERMISSION_REGISTRY).await;
    let t = *tenant.tenant_id.as_uuid();
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en, status) \
         VALUES ($1, 'منشأة', 'Synthetic', 'active') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let mut ids: Vec<Uuid> = Vec::new();
    for (index, code) in ["G-BOSS", "G-LEAD", "G-WORKER", "G-ASIDE"]
        .iter()
        .enumerate()
    {
        let manager = match index {
            1 => Some(ids[0]),
            2 => Some(ids[1]),
            _ => None,
        };
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id, manager_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2026-01-01', $3, $4) \
             RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(entity)
        .bind(manager)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        ids.push(id);
    }
    tx.commit().await.unwrap();
    (hr, ids)
}

#[tokio::test]
async fn extra_managers_and_under_employee_on_the_wire() {
    let db = TestDb::create().await;
    let (hr, ids) = company(&db).await;
    let (boss, lead, worker, aside) = (ids[0], ids[1], ids[2], ids[3]);
    let rules = json!({"include": [{"conditions": [{"field": "UNDER_EMPLOYEE", "ids": [boss]}]}]});

    // Extra managers need a main manager.
    let body = json!({"name_ar": "تحت المدير", "name_en": "Under boss", "kind": "DYNAMIC",
        "rules": rules, "extra_manager_ids": [lead]});
    let (status, error) = call(&db, hr, "POST", "/v1/people/groups", Some(&body)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{error}");
    assert!(error.to_string().contains("manager_employee_id"), "{error}");

    // Main + extras: saved; everybody below the boss at any depth is a member.
    let body = json!({"name_ar": "تحت المدير", "name_en": "Under boss", "kind": "DYNAMIC",
        "rules": rules, "manager_employee_id": boss, "extra_manager_ids": [aside, lead]});
    let (status, group) = call(&db, hr, "POST", "/v1/people/groups", Some(&body)).await;
    assert_eq!(status, StatusCode::CREATED, "{group}");
    assert_eq!(group["manager"]["id"], json!(boss));
    let extras: Vec<&str> = group["extra_managers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["employee_code"].as_str().unwrap())
        .collect();
    assert_eq!(extras, ["G-ASIDE", "G-LEAD"]);
    assert_eq!(group["member_count"], json!(2));
    assert_eq!(
        group["rules"]["include"][0]["conditions"][0]["field"],
        json!("UNDER_EMPLOYEE")
    );

    let id = group["id"].as_str().unwrap();
    let (status, members) = call(
        &db,
        hr,
        "GET",
        &format!("/v1/people/groups/{id}/members"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{members}");
    let mut listed: Vec<Uuid> = members["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["employee"]["id"].as_str().unwrap().parse().unwrap())
        .collect();
    listed.sort_unstable();
    let mut expected = vec![lead, worker];
    expected.sort_unstable();
    assert_eq!(listed, expected);

    // The list carries the extra managers too.
    let (status, list) = call(&db, hr, "GET", "/v1/people/groups", None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(
        list["items"][0]["extra_managers"].as_array().unwrap().len(),
        2
    );
}
