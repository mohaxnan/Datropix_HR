//! T-0111 F1: `/v1/files/*` through the real router (middleware, extractors, error format) on a
//! real PostgreSQL and an in-memory object store. The rules themselves are tested in crates/files
//! tests/files_db.rs; here: the HTTP side, and that missing storage stops nothing else. Invented
//! files only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{
    AccessControl, Caller, DataScope, DefaultRole, Grants, GrantsFuture, Permission, Principal,
};
use axum::Router;
use axum::body::Body;
use axum::extract::Request;
use axum::http::{Method, StatusCode, header};
use axum::middleware::Next;
use common::{json_body, send};
use db::TenantTx;
use db::testing::TestDb;
use files::content::sha256_of;
use files::scan::SAMPLE_PDF;
use files::{Backend, FileAction, FileOwner, Files, OwnerFuture, Owners, Storage};
use http_body_util::BodyExt;
use secrets::{Keyring, LocalKek};
use serde_json::{Value, json};
use uuid::Uuid;

const RECORD: &str = "synthetic_record";

/// An invented owning module that lets every member of the company do everything.
struct OpenToAll;

impl FileOwner for OpenToAll {
    fn owner_type(&self) -> &'static str {
        RECORD
    }

    fn authorize<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _caller: &'a Caller<'a>,
        _owner_id: Uuid,
        _action: FileAction,
    ) -> OwnerFuture<'a> {
        Box::pin(async { Ok(()) })
    }
}

fn app_as(db: &TestDb, principal: Principal, files: Files) -> Router {
    api::build_app_with_files(
        db.app_user().clone(),
        None,
        api::throttle::SignInThrottle::new(0),
        None,
        files,
    )
    .layer(axum::middleware::from_fn(
        move |mut request: Request, next: Next| async move {
            request.extensions_mut().insert(principal);
            next.run(request).await
        },
    ))
}

fn request(method: Method, uri: &str, body: Option<Value>) -> Request<Body> {
    let builder = Request::builder().method(method).uri(uri);
    match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    }
}

fn content(file_id: &str, bytes: Vec<u8>) -> Request<Body> {
    Request::builder()
        .method(Method::PUT)
        .uri(format!("/v1/files/{file_id}/content"))
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .body(Body::from(bytes))
        .unwrap()
}

fn declaration(owner_id: Uuid) -> Value {
    let sha256: String = sha256_of(SAMPLE_PDF)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    json!({
        "owner_type": RECORD,
        "owner_id": owner_id,
        "file_name": "synthetic-receipt.pdf",
        "content_type": "application/pdf",
        "size_bytes": SAMPLE_PDF.len(),
        "sha256": sha256,
    })
}

async fn member(db: &TestDb) -> Principal {
    let tenant = tenant_with_roles(
        db.migrator(),
        db.app_user(),
        &api::routes::PERMISSION_REGISTRY,
    )
    .await;
    member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrOfficer).await
}

#[tokio::test(flavor = "current_thread")]
async fn a_file_goes_in_and_comes_back_and_the_logs_stay_clean() {
    let (logs, _guard) = common::capture_logs();
    let db = TestDb::create().await;
    let principal = member(&db).await;
    let files = Files::new(
        db.app_user().clone(),
        Owners::none().with(Arc::new(OpenToAll)),
        Some(Backend {
            storage: Storage::in_memory(),
            keyring: Arc::new(Keyring::new(Arc::new(LocalKek::for_tests(7)))),
        }),
    );
    let app = app_as(&db, principal, files);
    let owner_id = Uuid::now_v7();

    let register = request(Method::POST, "/v1/files", Some(declaration(owner_id)));
    let response = send(app.clone(), register).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let record = json_body(response).await;
    assert_eq!(record["status"], "AWAITING_UPLOAD");
    assert_eq!(record["uploaded_at"], Value::Null);
    let id = record["id"].as_str().unwrap().to_owned();

    // One byte more than declared is cut off while it arrives.
    let mut longer = SAMPLE_PDF.to_vec();
    longer.push(b'\n');
    let response = send(app.clone(), content(&id, longer)).await;
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let error = json_body(response).await;
    assert_eq!(error["error"]["details"][0]["code"], "FILE_TOO_LARGE");

    // The right bytes still go in afterwards.
    let response = send(app.clone(), content(&id, SAMPLE_PDF.to_vec())).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(json_body(response).await["status"], "QUARANTINED");
    let link = request(Method::POST, &format!("/v1/files/{id}/links"), None);
    let response = send(app.clone(), link).await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let error = json_body(response).await;
    assert_eq!(error["error"]["details"][0]["code"], "BEING_CHECKED");

    // What the worker's scan job writes (tested in crates/files).
    let mut tx = db.app_user().begin_tenant(&principal.tenant).await.unwrap();
    sqlx::query(
        "UPDATE files SET status = 'CLEAN', scanned_at = now(), scanner = 'test' \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(principal.tenant.tenant_id.as_uuid())
    .bind(Uuid::parse_str(&id).unwrap())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let list = format!("/v1/files?owner_type={RECORD}&owner_id={owner_id}");
    let response = send(app.clone(), common::get(&list)).await;
    assert_eq!(json_body(response).await["items"][0]["status"], "CLEAN");
    let link = request(Method::POST, &format!("/v1/files/{id}/links"), None);
    let response = send(app.clone(), link).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let url = json_body(response).await["url"]
        .as_str()
        .unwrap()
        .to_owned();

    let response = send(app.clone(), common::get(&url)).await;
    assert_eq!(response.status(), StatusCode::OK);
    for (name, expected) in [
        (header::CONTENT_TYPE, "application/pdf"),
        (header::CACHE_CONTROL, "private, no-store"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; sandbox",
        ),
    ] {
        assert_eq!(response.headers()[&name], expected, "{name}");
    }
    let disposition = response.headers()[header::CONTENT_DISPOSITION]
        .to_str()
        .unwrap();
    assert!(disposition.starts_with("attachment; "), "{disposition}");
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(&bytes[..], SAMPLE_PDF);

    let remove = request(Method::DELETE, &format!("/v1/files/{id}"), None);
    let response = send(app.clone(), remove).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    // The link dies with the file, inside its 60 seconds.
    let response = send(app, common::get(&url)).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    let logged = logs.text();
    let token = url.rsplit('/').next().unwrap();
    for secret in ["synthetic-receipt", token] {
        assert!(!logged.contains(secret), "a log line carries {secret}");
    }
    db.drop_database().await;
}

#[tokio::test]
async fn without_storage_only_the_file_endpoints_are_unavailable() {
    let db = TestDb::create().await;
    let principal = member(&db).await;
    let off = Files::new(db.app_user().clone(), Owners::none(), None);
    let app = app_as(&db, principal, off);
    let id = Uuid::now_v7();

    for request in [
        common::get(&format!("/v1/files?owner_type={RECORD}&owner_id={id}")),
        request(Method::POST, "/v1/files", Some(declaration(id))),
        common::get(&format!("/v1/files/{id}")),
        request(Method::DELETE, &format!("/v1/files/{id}"), None),
        content(&id.to_string(), SAMPLE_PDF.to_vec()),
        request(Method::POST, &format!("/v1/files/{id}/check"), None),
        request(Method::POST, &format!("/v1/files/{id}/links"), None),
        common::get("/v1/files/links/synthetic-token"),
    ] {
        let what = format!("{} {}", request.method(), request.uri().path());
        let response = send(app.clone(), request).await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE, "{what}");
        let error = json_body(response).await;
        assert_eq!(error["error"]["code"], "SERVICE_UNAVAILABLE", "{what}");
    }
    for uri in ["/health", "/v1/me/summary"] {
        let response = send(app.clone(), common::get(uri)).await;
        assert!(!response.status().is_server_error(), "{uri}");
    }
    db.drop_database().await;
}

/// T-0111 F3, T-0208: what `main` serves knows the payroll entries, the requests, and the files sent
/// before a request. The rules themselves are tested in crates/payroll tests/entry_files_db.rs,
/// crates/approvals tests/designer_db.rs and crates/leave tests/leave_db.rs.
#[tokio::test]
async fn the_modules_are_registered_as_owners_of_files() {
    let db = TestDb::create().await;
    let principal = member(&db).await;
    let files = Files::new(
        db.app_user().clone(),
        api::file_owners(db.app_user()),
        Some(Backend {
            storage: Storage::in_memory(),
            keyring: Arc::new(Keyring::new(Arc::new(LocalKek::for_tests(7)))),
        }),
    );
    let app = app_as(&db, principal, files);
    let id = Uuid::now_v7();
    // The module answers: there is no such record. An officer may prepare a request: nothing there
    // yet. Nobody answers for an unknown type: not allowed.
    for (owner_type, status) in [
        ("payroll_run_entry", StatusCode::NOT_FOUND),
        ("approval_request", StatusCode::NOT_FOUND),
        ("leave_request_paper", StatusCode::NOT_FOUND),
        ("loan_paper", StatusCode::NOT_FOUND),
        ("loan_request_file", StatusCode::NOT_FOUND),
        ("loan_settlement", StatusCode::NOT_FOUND),
        ("eos_settlement_entry", StatusCode::NOT_FOUND),
        ("eos_settlement_remark", StatusCode::NOT_FOUND),
        ("employment_change_paper", StatusCode::NOT_FOUND),
        ("employment_event_paper", StatusCode::NOT_FOUND),
        ("prehire_paper", StatusCode::NOT_FOUND),
        ("unsent", StatusCode::OK),
        (RECORD, StatusCode::FORBIDDEN),
    ] {
        let list = common::get(&format!("/v1/files?owner_type={owner_type}&owner_id={id}"));
        assert_eq!(send(app.clone(), list).await.status(), status);
    }
    db.drop_database().await;
}

/// Holds one permission only.
struct Only(Permission);

impl AccessControl for Only {
    fn grants<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _principal: &'a Principal,
        permission: Permission,
    ) -> GrantsFuture<'a> {
        let held = permission == self.0;
        Box::pin(async move {
            Ok(if held {
                Grants::new([DataScope::OwnSelf])
            } else {
                Grants::none()
            })
        })
    }
}

/// q1030-7: who may only ask for a loan sends its files before the request too; seeing loans is not enough.
#[tokio::test]
async fn a_right_to_ask_for_a_loan_is_enough_to_send_its_files_first() {
    let db = TestDb::create().await;
    let principal = member(&db).await;
    let files = Files::new(
        db.app_user().clone(),
        api::file_owners(db.app_user()),
        Some(Backend {
            storage: Storage::in_memory(),
            keyring: Arc::new(Keyring::new(Arc::new(LocalKek::for_tests(7)))),
        }),
    );
    for (right, allowed) in [
        (loans::LOAN_REQUEST, true),
        (loans::LOAN_REQUEST_ON_BEHALF, true),
        (loans::LOAN_READ, false),
    ] {
        let access = Only(right);
        let caller = Caller {
            principal,
            access: &access,
        };
        let mut file = declaration(Uuid::now_v7());
        file["owner_type"] = json!(files::UNSENT);
        let file = serde_json::from_value(file).unwrap();
        let sent = files
            .register(&caller, &audit::RequestMeta::default(), &file)
            .await;
        assert_eq!(sent.is_ok(), allowed, "{right:?}");
    }
    db.drop_database().await;
}
