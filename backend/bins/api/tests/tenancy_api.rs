//! T-0092: `/v1/tenancy/*` and `/v1/audit/events` through the real router (middleware, extractors,
//! error format) on a real PostgreSQL. Until identity (T-0093) exists, a test layer plays the
//! session middleware: it inserts the [`access::Principal`] that authentication will insert.
//! Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::Arc;

use access::{AccessControl, DataScope, Grants, GrantsFuture, Permission, Principal};
use axum::Router;
use axum::body::Body;
use axum::extract::Request;
use axum::http::{Method, StatusCode, header};
use axum::middleware::Next;
use common::{json_body, send};
use db::TenantTx;
use db::testing::TestDb;
use kernel::{TenantContext, TenantId, UserId};
use serde_json::{Value, json};
use uuid::Uuid;

/// Every new operation: (method, path) with a syntactically valid id.
const OPERATIONS: [(&str, &str); 10] = [
    ("GET", "/v1/tenancy/company-profile"),
    ("PUT", "/v1/tenancy/company-profile"),
    ("GET", "/v1/tenancy/legal-entities"),
    ("POST", "/v1/tenancy/legal-entities"),
    (
        "GET",
        "/v1/tenancy/legal-entities/0190a0b0-0000-7000-8000-000000000001",
    ),
    (
        "PUT",
        "/v1/tenancy/legal-entities/0190a0b0-0000-7000-8000-000000000001",
    ),
    ("GET", "/v1/tenancy/settings"),
    ("PATCH", "/v1/tenancy/settings"),
    ("GET", "/v1/tenancy/feature-flags"),
    ("GET", "/v1/audit/events"),
];

struct AllowAll;

impl AccessControl for AllowAll {
    fn grants<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _principal: &'a Principal,
        _permission: Permission,
    ) -> GrantsFuture<'a> {
        Box::pin(async { Ok(Grants::new([DataScope::All])) })
    }
}

fn request(method: &str, uri: &str, body: Option<Value>) -> Request<Body> {
    let builder = Request::builder()
        .method(Method::from_bytes(method.as_bytes()).unwrap())
        .uri(uri);
    match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    }
}

/// A body that passes every extractor, so the request reaches the service.
fn valid_body(method: &str, path: &str) -> Option<Value> {
    match (method, path) {
        ("PUT", "/v1/tenancy/company-profile") => {
            Some(json!({"display_name_ar": "شركة", "display_name_en": "Co"}))
        }
        ("PATCH", _) => {
            Some(json!({"changes": [{"key": "general.timezone", "value": "Asia/Riyadh"}]}))
        }
        ("POST" | "PUT", _) => Some(entity("7000000001")),
        _ => None,
    }
}

fn entity(unified: &str) -> Value {
    json!({
        "name_ar": "شركة تجريبية",
        "name_en": "Synthetic Trading Co.",
        "status": "ACTIVE",
        "unified_number": unified,
        "cr_number": "1010000001",
        "cr_confirmed_on": "2026-03-01",
        "address_city": "Riyadh",
        "address_postal_code": "12345"
    })
}

async fn tenant(db: &TestDb) -> Principal {
    let tenant_id = TenantId::generate();
    sqlx::query("INSERT INTO tenants (id, name_ar, name_en) VALUES ($1, 'Synthetic', 'Synthetic')")
        .bind(tenant_id.as_uuid())
        .execute(db.migrator())
        .await
        .unwrap();
    Principal {
        tenant: TenantContext { tenant_id },
        user_id: UserId::generate(),
        membership_id: Uuid::now_v7(),
    }
}

/// The full app as `principal`, with `access` as the permission check.
fn app_as(db: &TestDb, principal: Principal, access: Arc<dyn AccessControl>) -> Router {
    api::build_router_with_access(db.app_user().clone(), access).layer(axum::middleware::from_fn(
        move |mut request: Request, next: Next| async move {
            request.extensions_mut().insert(principal);
            next.run(request).await
        },
    ))
}

#[tokio::test]
async fn every_endpoint_needs_authentication() {
    // No session middleware yet: nothing can reach a service, whatever the request carries.
    for (method, path) in OPERATIONS {
        let mut request = request(method, path, valid_body(method, path));
        // A client cannot pose as a principal through headers.
        request.headers_mut().insert(
            "x-tenant-id",
            "0190a0b0-0000-7000-8000-000000000001".parse().unwrap(),
        );
        let response = send(common::app(), request).await;
        assert_eq!(
            response.status(),
            StatusCode::UNAUTHORIZED,
            "{method} {path}"
        );
        let body = json_body(response).await;
        assert_eq!(body["error"]["code"], "UNAUTHENTICATED", "{method} {path}");
    }
}

#[tokio::test]
async fn the_deny_all_default_forbids_every_endpoint() {
    let db = TestDb::create().await;
    let principal = tenant(&db).await;
    let app = app_as(&db, principal, Arc::new(access::DenyAll));
    for (method, path) in OPERATIONS {
        let response = send(app.clone(), request(method, path, valid_body(method, path))).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{method} {path}");
        assert_eq!(json_body(response).await["error"]["code"], "FORBIDDEN");
    }
    db.drop_database().await;
}

#[tokio::test(flavor = "current_thread")]
async fn company_admin_flow_is_audited_isolated_and_logs_no_values() {
    let (logs, _guard) = common::capture_logs();
    let db = TestDb::create().await;
    let a = tenant(&db).await;
    let b = tenant(&db).await;
    let app_a = app_as(&db, a, Arc::new(AllowAll));
    let app_b = app_as(&db, b, Arc::new(AllowAll));

    // Company profile.
    let response = send(
        app_a.clone(),
        request(
            "PUT",
            "/v1/tenancy/company-profile",
            valid_body("PUT", "/v1/tenancy/company-profile"),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json_body(response).await["display_name_en"], "Co");

    // Legal entity: create 201, conflict 409, validation 400, read, replace.
    let response = send(
        app_a.clone(),
        request(
            "POST",
            "/v1/tenancy/legal-entities",
            Some(entity("7000000001")),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let created = json_body(response).await;
    let id = created["id"].as_str().unwrap().to_owned();
    assert_eq!(created["cr_confirmed_on"], "2026-03-01");
    assert_eq!(created["payroll_iban_last4"], Value::Null);

    let response = send(
        app_a.clone(),
        request(
            "POST",
            "/v1/tenancy/legal-entities",
            Some(entity("7000000001")),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let body = json_body(response).await;
    assert_eq!(
        body["error"]["details"],
        json!([{"field": "unified_number", "code": "DUPLICATE"}])
    );

    let mut bad = entity("6000000001");
    bad["payroll_iban"] = json!("SA0000000000000000000001");
    let response = send(
        app_a.clone(),
        request("POST", "/v1/tenancy/legal-entities", Some(bad)),
    )
    .await;
    assert_eq!(
        response.status(),
        StatusCode::BAD_REQUEST,
        "unknown field (the IBAN is not writable)"
    );
    let text = json_body(response).await.to_string();
    assert!(
        !text.contains("SA0000") && !text.contains("payroll_iban"),
        "{text}"
    );
    let response = send(
        app_a.clone(),
        request(
            "POST",
            "/v1/tenancy/legal-entities",
            Some(entity("6000000001")),
        ),
    )
    .await;
    let body = json_body(response).await;
    assert_eq!(
        body["error"]["details"],
        json!([{"field": "unified_number", "code": "INVALID_VALUE"}])
    );

    let path = format!("/v1/tenancy/legal-entities/{id}");
    let mut changed = entity("7000000001");
    changed["status"] = json!("INACTIVE");
    let response = send(app_a.clone(), request("PUT", &path, Some(changed))).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json_body(response).await["status"], "INACTIVE");

    // Tenant B: A's entity is a 404 for read and write, and B's list is empty.
    for method in ["GET", "PUT"] {
        let body = (method == "PUT").then(|| entity("7000000002"));
        let response = send(app_b.clone(), request(method, &path, body)).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{method}");
    }
    let response = send(
        app_b.clone(),
        request("GET", "/v1/tenancy/legal-entities", None),
    )
    .await;
    assert_eq!(json_body(response).await["items"], json!([]));

    // Pagination contract.
    send(
        app_a.clone(),
        request(
            "POST",
            "/v1/tenancy/legal-entities",
            Some(entity("7000000003")),
        ),
    )
    .await;
    let response = send(
        app_a.clone(),
        request("GET", "/v1/tenancy/legal-entities?limit=1", None),
    )
    .await;
    let page = json_body(response).await;
    assert_eq!(page["items"].as_array().unwrap().len(), 1);
    assert_eq!(page["page"]["has_more"], true);
    let cursor = page["page"]["next_cursor"].as_str().unwrap().to_owned();
    let response = send(
        app_a.clone(),
        request(
            "GET",
            &format!("/v1/tenancy/legal-entities?limit=1&cursor={cursor}"),
            None,
        ),
    )
    .await;
    let page = json_body(response).await;
    assert_eq!(
        page["page"],
        json!({"has_more": false, "next_cursor": null})
    );
    let response = send(
        app_a.clone(),
        request("GET", "/v1/tenancy/legal-entities?limit=0", None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    // Settings: read, change, validation error format.
    let response = send(
        app_a.clone(),
        request(
            "PATCH",
            "/v1/tenancy/settings",
            Some(json!({"changes": [{"key": "work.weekend_days", "value": [5]}]})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let settings = json_body(response).await;
    let weekend = settings["settings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["key"] == "work.weekend_days")
        .unwrap()
        .clone();
    // T-0146 meta: the change just made, by this caller (no employee linked → names null).
    assert!(weekend["changed_at"].is_string());
    let mut expected = json!({
        "key": "work.weekend_days", "group": "WORK_DAYS", "value_type": "INTEGER_LIST",
        "value": [5], "default_value": [5, 6], "is_default": false, "can_change": true,
        "changed_by": {
            "membership_id": weekend["changed_by"]["membership_id"].clone(),
            "display_name_ar": null, "display_name_en": null
        }
    });
    expected["changed_at"] = weekend["changed_at"].clone();
    assert!(weekend["changed_by"]["membership_id"].is_string());
    assert_eq!(weekend, expected);
    let response = send(
        app_a.clone(),
        request(
            "PATCH",
            "/v1/tenancy/settings",
            Some(json!({"changes": [{"key": "Synthetic Secret Key", "value": 1}]})),
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let text = json_body(response).await.to_string();
    assert!(
        text.contains("changes[0].key") && !text.contains("Synthetic Secret Key"),
        "{text}"
    );
    let response = send(app_b.clone(), request("GET", "/v1/tenancy/settings", None)).await;
    let settings_b = json_body(response).await;
    assert!(
        settings_b["settings"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["is_default"] == true)
    );

    let response = send(
        app_a.clone(),
        request("GET", "/v1/tenancy/feature-flags", None),
    )
    .await;
    assert_eq!(json_body(response).await, json!({"flags": []}));

    // Audit log: every change above, newest first, filters work, B sees none of A's events.
    let response = send(app_a.clone(), request("GET", "/v1/audit/events", None)).await;
    let events = json_body(response).await;
    let actions: Vec<&str> = events["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["action"].as_str().unwrap())
        .collect();
    assert_eq!(
        actions,
        [
            "tenancy.setting.update",
            "tenancy.legal_entity.create",
            "tenancy.legal_entity.update",
            "tenancy.legal_entity.create",
            "tenancy.company_profile.update",
        ]
    );
    let first = &events["items"][0];
    assert_eq!(first["actor_kind"], "USER");
    assert_eq!(first["actor_user_id"], a.user_id.to_string());
    assert!(
        first["request_id"].is_string(),
        "server-generated request id is stored"
    );
    let response = send(
        app_a.clone(),
        request(
            "GET",
            &format!("/v1/audit/events?entity_type=legal_entity&entity_id={id}"),
            None,
        ),
    )
    .await;
    assert_eq!(
        json_body(response).await["items"].as_array().unwrap().len(),
        2
    );
    let response = send(
        app_a.clone(),
        request(
            "GET",
            "/v1/audit/events?from=2026-12-10T00:00:00Z&to=2026-12-09T00:00:00Z",
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let response = send(
        app_a.clone(),
        request("GET", "/v1/audit/events?from=yesterday", None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let response = send(app_b.clone(), request("GET", "/v1/audit/events", None)).await;
    assert_eq!(json_body(response).await["items"], json!([]));

    // Logs carry no request values (T-0040 TM-52 / AC-A7 for these endpoints).
    let text = logs.text();
    for value in [
        "7000000001",
        "Synthetic Trading",
        "1010000001",
        "SA0000",
        "Synthetic Secret Key",
        "شركة",
    ] {
        assert!(!text.contains(value), "log contains {value}");
    }
    db.drop_database().await;
}

/// T-0116 q681-3: the PATCH route calls the leave hook: another key registers nothing, a `leave.*` key registers the
/// leave year-end schedule with the day it starts writing (q669-2).
#[tokio::test]
async fn a_leave_setting_change_registers_the_leave_year_end_schedule() {
    let db = TestDb::create().await;
    let a = tenant(&db).await;
    let app = app_as(&db, a, Arc::new(AllowAll));
    let schedules = || async {
        let mut tx = db.app_user().begin_tenant(&a.tenant).await.unwrap();
        let rows: Vec<Value> = sqlx::query_scalar(
            "SELECT payload FROM job_schedules WHERE tenant_id = $1 AND name = 'leave.year_end'",
        )
        .bind(a.tenant.tenant_id.as_uuid())
        .fetch_all(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        rows
    };
    let patch = |key: &str, value: Value| {
        request(
            "PATCH",
            "/v1/tenancy/settings",
            Some(json!({"changes": [{"key": key, "value": value}]})),
        )
    };
    let response = send(app.clone(), patch("work.weekend_days", json!([5]))).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(schedules().await.is_empty());
    let response = send(app.clone(), patch("leave.annual_year_end", json!("RESET"))).await;
    assert_eq!(response.status(), StatusCode::OK);
    let rows = schedules().await;
    assert_eq!(rows.len(), 1);
    assert!(rows[0]["from"].as_str().is_some_and(|day| day.len() == 10));
    db.drop_database().await;
}
