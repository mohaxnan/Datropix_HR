//! T-0170: the Excel file of a run's entries through the real router. Who may send one, whose run it is,
//! and the size limit while the bytes arrive; the rows themselves are tested in crates/payroll
//! tests/entry_import_db.rs. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{DefaultRole, Principal};
use axum::body::Body;
use axum::extract::Request;
use axum::http::{StatusCode, header};
use axum::response::Response;
use common::matrix::{app_as, request};
use common::{json_body, send};
use db::testing::TestDb;
use kernel::TenantContext;
use serde_json::json;
use uuid::Uuid;

const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

async fn tenant(db: &TestDb) -> TenantContext {
    tenant_with_roles(
        db.migrator(),
        db.app_user(),
        &api::routes::PERMISSION_REGISTRY,
    )
    .await
}

/// A DRAFT run of a new legal entity without employees.
async fn draft_run(db: &TestDb, admin: Principal) -> Uuid {
    let mut tx = db.app_user().begin_tenant(&admin.tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en, mhrsd_office_code, mhrsd_sequence) \
         VALUES ($1, 'منشأة', 'Synthetic', '1', '12345') RETURNING id",
    )
    .bind(admin.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let body = json!({"legal_entity_id": entity, "month": "2026-07"});
    let response = send(
        app_as(db.app_user().clone(), admin),
        request("POST", "/v1/payroll/runs", Some(&body)),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    json_body(response).await["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

async fn upload(db: &TestDb, who: Principal, uri: &str, bytes: Vec<u8>) -> Response {
    let request = Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .body(Body::from(bytes))
        .unwrap();
    send(app_as(db.app_user().clone(), who), request).await
}

fn uploads(run: Uuid) -> [String; 3] {
    [
        format!("/v1/payroll/runs/{run}/entries-excel/check"),
        format!("/v1/payroll/runs/{run}/entries-excel?check=0"),
        format!("/v1/payroll/runs/{run}/entries-excel/refused"),
    ]
}

async fn refusal(response: Response) -> (StatusCode, String) {
    let status = response.status();
    let body = json_body(response).await;
    let detail = &body["error"]["details"][0];
    (
        status,
        format!(
            "{}:{}",
            detail["field"].as_str().unwrap_or_default(),
            detail["code"].as_str().unwrap_or_default()
        ),
    )
}

#[tokio::test]
async fn only_those_who_run_payroll_may_send_a_file() {
    let db = TestDb::create().await;
    let tenant = tenant(&db).await;
    let admin = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let run = draft_run(&db, admin).await;
    for role in DefaultRole::ALL {
        let who = member_with_role(db.migrator(), db.app_user(), tenant, role).await;
        let allowed = [DefaultRole::Owner, DefaultRole::HrAdmin].contains(&role);
        for uri in uploads(run) {
            let (status, detail) = refusal(upload(&db, who, &uri, Vec::new()).await).await;
            if allowed {
                // Past the permission: the empty file itself is refused.
                assert_eq!(status, StatusCode::BAD_REQUEST, "{} {uri}", role.code());
                assert_eq!(detail, "file:EMPTY_FILE");
            } else {
                assert_eq!(status, StatusCode::FORBIDDEN, "{} {uri}", role.code());
            }
        }
    }
    let nobody = member(db.migrator(), db.app_user(), tenant, &[]).await;
    for uri in uploads(run) {
        // Refused before the file is looked at, whatever its size.
        let too_long = vec![0; payroll::entry_import::MAX_FILE + 1];
        let response = upload(&db, nobody, &uri, too_long).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{uri}");
    }
    db.drop_database().await;
}

#[tokio::test]
async fn another_companys_run_is_not_found() {
    let db = TestDb::create().await;
    let (ours, theirs) = (tenant(&db).await, tenant(&db).await);
    let admin = member_with_role(db.migrator(), db.app_user(), ours, DefaultRole::HrAdmin).await;
    let stranger = member_with_role(db.migrator(), db.app_user(), theirs, DefaultRole::Owner).await;
    let run = draft_run(&db, admin).await;
    for uri in uploads(run) {
        let response = upload(&db, stranger, &uri, Vec::new()).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{uri}");
    }
    let template = format!("/v1/payroll/runs/{run}/entries-excel/template");
    let response = send(
        app_as(db.app_user().clone(), stranger),
        request("GET", &template, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    db.drop_database().await;
}

#[tokio::test]
async fn a_file_is_limited_while_it_arrives_and_the_template_is_not_cached() {
    let db = TestDb::create().await;
    let tenant = tenant(&db).await;
    let admin = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let run = draft_run(&db, admin).await;
    for uri in uploads(run) {
        let too_long = vec![0; payroll::entry_import::MAX_FILE + 1];
        let (status, detail) = refusal(upload(&db, admin, &uri, too_long).await).await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{uri}");
        assert_eq!(detail, "file:TOO_LARGE");
        let (status, detail) = refusal(upload(&db, admin, &uri, b"a,b\n".to_vec()).await).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
        assert_eq!(detail, "file:NOT_XLSX");
    }
    // Saving needs the fingerprint of the check.
    let without = format!("/v1/payroll/runs/{run}/entries-excel");
    let response = upload(&db, admin, &without, Vec::new()).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    let template = format!("/v1/payroll/runs/{run}/entries-excel/template");
    let response = send(
        app_as(db.app_user().clone(), admin),
        request("GET", &template, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let headers = response.headers();
    assert_eq!(headers[header::CONTENT_TYPE], XLSX);
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(
        headers[header::CONTENT_DISPOSITION],
        "attachment; filename=\"payroll-entries-2026-07-template.xlsx\""
    );
    db.drop_database().await;
}
