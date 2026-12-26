//! T-0262 S2: the roster Excel file through the real router. Who may send one, the size limit while the
//! bytes arrive, a wrong type, and the template download; the rows themselves are tested in
//! crates/attendance tests/roster_import_db.rs. Synthetic data only.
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

const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
const UPLOADS: [&str; 2] = ["/v1/time/roster/import", "/v1/time/roster/import/rejected"];

async fn tenant(db: &TestDb) -> TenantContext {
    tenant_with_roles(
        db.migrator(),
        db.app_user(),
        &api::routes::PERMISSION_REGISTRY,
    )
    .await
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
async fn only_those_who_draft_the_roster_may_send_a_file() {
    let db = TestDb::create().await;
    let tenant = tenant(&db).await;
    for role in DefaultRole::ALL {
        let who = member_with_role(db.migrator(), db.app_user(), tenant, role).await;
        let allowed = [
            DefaultRole::Owner,
            DefaultRole::HrAdmin,
            DefaultRole::HrOfficer,
        ]
        .contains(&role);
        for uri in UPLOADS {
            let (status, detail) = refusal(upload(&db, who, uri, Vec::new()).await).await;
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
    for uri in UPLOADS {
        // Refused before the file is looked at, whatever its size.
        let too_long = vec![0; attendance::roster_import::max_file() + 1];
        let response = upload(&db, nobody, uri, too_long).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{uri}");
    }
    db.drop_database().await;
}

#[tokio::test]
async fn a_file_is_limited_while_it_arrives_and_the_template_is_not_cached() {
    let db = TestDb::create().await;
    let tenant = tenant(&db).await;
    let admin = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    for uri in UPLOADS {
        let too_long = vec![0; attendance::roster_import::max_file() + 1];
        let (status, detail) = refusal(upload(&db, admin, uri, too_long).await).await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{uri}");
        assert_eq!(detail, "file:TOO_LARGE");
        let (status, detail) = refusal(upload(&db, admin, uri, b"a,b\n".to_vec()).await).await;
        assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{uri}");
        assert_eq!(detail, "file:NOT_XLSX");
    }
    let response = send(
        app_as(db.app_user().clone(), admin),
        request("GET", "/v1/time/roster/import/template", None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let headers = response.headers();
    assert_eq!(headers[header::CONTENT_TYPE], XLSX);
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(
        headers[header::CONTENT_DISPOSITION],
        "attachment; filename=\"roster-template.xlsx\""
    );
    db.drop_database().await;
}
