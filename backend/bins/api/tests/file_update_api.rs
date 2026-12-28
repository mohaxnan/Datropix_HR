//! T-0151 S1: one Excel file that updates many employee files, through the real router. Who may send one (403
//! before the body is read), the size limit while the bytes arrive, a wrong type, the export's headers, and
//! one file from export to commit with another company and a caller who only reads; the rows themselves are
//! tested in crates/people tests/file_update_db.rs. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::io::Cursor;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{DefaultRole, Principal};
use axum::body::Body;
use axum::extract::Request;
use axum::http::{StatusCode, header};
use axum::response::Response;
use calamine::{Data, Reader, Xlsx};
use common::matrix::{app_as, request};
use common::{json_body, send};
use db::testing::TestDb;
use http_body_util::BodyExt;
use kernel::TenantContext;
use people::file_update::FileUpdateColumn;
use rust_xlsxwriter::Workbook;
use serde_json::{Value, json};
use uuid::Uuid;

const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
const EXPORT: &str = "/v1/people/employees/file-update/export";
const CHECK: &str = "/v1/people/employees/file-update/check";
const COMMIT: &str = "/v1/people/employees/file-update/commit";
const REJECTED: &str = "/v1/people/employees/file-update/rejected";
const UPLOADS: [&str; 3] = [CHECK, COMMIT, REJECTED];
const CODE_HEADER: &str = "الرقم الوظيفي";
const IBAN: &str = "SA0380000000608010167519";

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

/// The first sheet of a workbook as text.
fn rows_of(bytes: &[u8]) -> Vec<Vec<String>> {
    let mut xlsx: Xlsx<_> = Xlsx::new(Cursor::new(bytes.to_vec())).unwrap();
    let range = xlsx.worksheet_range_at(0).unwrap().unwrap();
    range
        .rows()
        .map(|row| {
            row.iter()
                .map(|cell| match cell {
                    Data::Empty => String::new(),
                    Data::String(text) => text.clone(),
                    other => other.to_string(),
                })
                .collect()
        })
        .collect()
}

fn workbook_of(rows: &[Vec<String>]) -> Vec<u8> {
    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    for (line, row) in rows.iter().enumerate() {
        for (col, value) in row.iter().enumerate() {
            if !value.is_empty() {
                sheet
                    .write_string(
                        u32::try_from(line).unwrap(),
                        u16::try_from(col).unwrap(),
                        value,
                    )
                    .unwrap();
            }
        }
    }
    workbook.save_to_buffer().unwrap()
}

fn col(rows: &[Vec<String>], header: &str) -> usize {
    rows[0]
        .iter()
        .position(|title| title == header)
        .unwrap_or_else(|| panic!("no column {header}"))
}

async fn bytes_of(response: Response) -> Vec<u8> {
    response
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec()
}

/// The employee E1 of `tenant` with an IBAN, created by `admin` on the screen's endpoint; his id.
async fn hire(db: &TestDb, tenant: TenantContext, admin: Principal) -> String {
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
        "iban": IBAN
    });
    let response = send(
        app_as(db.app_user().clone(), admin),
        request("POST", "/v1/people/employees", Some(&body)),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    json_body(response).await["id"].as_str().unwrap().to_owned()
}

async fn work_email(db: &TestDb, who: Principal, employee: &str) -> Value {
    let response = send(
        app_as(db.app_user().clone(), who),
        request(
            "GET",
            &format!("/v1/people/employees/{employee}/contact"),
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    json_body(response).await["work_email"].clone()
}

#[tokio::test]
async fn only_those_who_change_employee_files_may_send_a_file() {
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
        let response = send(
            app_as(db.app_user().clone(), who),
            request("GET", EXPORT, None),
        )
        .await;
        let wanted = if allowed {
            StatusCode::OK
        } else {
            StatusCode::FORBIDDEN
        };
        assert_eq!(response.status(), wanted, "{} export", role.code());
    }
    let nobody = member(db.migrator(), db.app_user(), tenant, &[]).await;
    for uri in UPLOADS {
        // Refused before the file is looked at, whatever its size.
        let too_long = vec![0; people::file_update::max_file() + 1];
        let response = upload(&db, nobody, uri, too_long).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{uri}");
    }
    db.drop_database().await;
}

#[tokio::test]
async fn a_file_is_limited_while_it_arrives_and_the_export_is_not_cached() {
    let db = TestDb::create().await;
    let tenant = tenant(&db).await;
    let admin = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    for uri in UPLOADS {
        let too_long = vec![0; people::file_update::max_file() + 1];
        let (status, detail) = refusal(upload(&db, admin, uri, too_long).await).await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{uri}");
        assert_eq!(detail, "file:TOO_LARGE");
        let (status, detail) = refusal(upload(&db, admin, uri, b"a,b\n".to_vec()).await).await;
        assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{uri}");
        assert_eq!(detail, "file:NOT_XLSX");
    }
    let response = send(
        app_as(db.app_user().clone(), admin),
        request("GET", EXPORT, None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let headers = response.headers();
    assert_eq!(headers[header::CONTENT_TYPE], XLSX);
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    let name = headers[header::CONTENT_DISPOSITION].to_str().unwrap();
    assert!(
        name.starts_with("attachment; filename=\"employee-file-update-20")
            && name.ends_with(".xlsx\""),
        "{name}"
    );
    // An unknown column is refused by its name, a repeated one too.
    for columns in ["WORK_EMAIL,SALARY", "WORK_EMAIL,WORK_EMAIL"] {
        let response = send(
            app_as(db.app_user().clone(), admin),
            request("GET", &format!("{EXPORT}?columns={columns}"), None),
        )
        .await;
        let (status, detail) = refusal(response).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{columns}");
        assert_eq!(detail, "columns:INVALID_VALUE", "{columns}");
    }
    db.drop_database().await;
}

#[tokio::test]
async fn one_file_from_export_to_commit_stays_inside_its_company() {
    let db = TestDb::create().await;
    let tenant_a = tenant(&db).await;
    let admin =
        member_with_role(db.migrator(), db.app_user(), tenant_a, DefaultRole::HrAdmin).await;
    let employee = hire(&db, tenant_a, admin).await;

    // The export shows the account number masked, never whole.
    let response = send(
        app_as(db.app_user().clone(), admin),
        request("GET", &format!("{EXPORT}?columns=WORK_EMAIL,IBAN"), None),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let mut rows = rows_of(&bytes_of(response).await);
    assert_eq!(rows.len(), 2);
    let (code, email, iban) = (
        col(&rows, CODE_HEADER),
        col(&rows, FileUpdateColumn::WorkEmail.header_ar()),
        col(&rows, FileUpdateColumn::Iban.header_ar()),
    );
    assert_eq!(rows[1][code], "E1");
    assert_eq!(rows[1][iban], "********************7519");
    assert!(!rows.iter().flatten().any(|cell| cell.contains(IBAN)));

    // The check saves nothing; no answer carries the whole account number.
    rows[1][email] = "e1@example.test".to_owned();
    let file = workbook_of(&rows);
    let response = upload(&db, admin, CHECK, file.clone()).await;
    assert_eq!(response.status(), StatusCode::OK);
    let checked = json_body(response).await;
    assert_eq!(checked["committed"], json!(false));
    assert_eq!(checked["changed"], json!(1));
    assert_eq!(checked["rows"][0]["status"], json!("CHANGED"));
    assert_eq!(
        checked["rows"][0]["changes"],
        json!([{"column": "WORK_EMAIL", "old_value": null, "new_value": "e1@example.test", "sensitive": false}])
    );
    assert!(!checked.to_string().contains(IBAN));
    assert_eq!(work_email(&db, admin, &employee).await, Value::Null);

    // Another company's HR sends the same file: the number is unknown there, nothing is saved anywhere.
    let tenant_b = tenant(&db).await;
    let admin_b =
        member_with_role(db.migrator(), db.app_user(), tenant_b, DefaultRole::HrAdmin).await;
    let response = upload(&db, admin_b, COMMIT, file.clone()).await;
    assert_eq!(response.status(), StatusCode::OK);
    let foreign = json_body(response).await;
    assert_eq!(
        (&foreign["changed"], &foreign["rejected"]),
        (&json!(0), &json!(1))
    );
    assert_eq!(foreign["rows"][0]["employee_id"], Value::Null);
    assert_eq!(
        foreign["rows"][0]["problems"],
        json!([{"field": "employee_code", "code": "NOT_FOUND"}])
    );
    assert_eq!(work_email(&db, admin, &employee).await, Value::Null);
    // His rejected rows come back as a file, with nothing of company A but what he typed.
    let response = upload(&db, admin_b, REJECTED, file.clone()).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], XLSX);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(rows_of(&bytes_of(response).await).len(), 2);

    // The commit saves it; the same file once more changes nothing.
    let response = upload(&db, admin, COMMIT, file.clone()).await;
    assert_eq!(response.status(), StatusCode::OK);
    let saved = json_body(response).await;
    assert_eq!(saved["committed"], json!(true));
    assert_eq!(saved["changed"], json!(1));
    assert_eq!(saved["rows"][0]["employee_id"], json!(employee));
    assert_eq!(
        work_email(&db, admin, &employee).await,
        json!("e1@example.test")
    );
    let again = json_body(upload(&db, admin, COMMIT, file).await).await;
    assert_eq!(
        (&again["changed"], &again["unchanged"]),
        (&json!(0), &json!(1))
    );

    // A row over values that changed after its export is refused, not written over.
    rows[1][email] = "other@example.test".to_owned();
    let stale = json_body(upload(&db, admin, COMMIT, workbook_of(&rows)).await).await;
    assert_eq!(
        stale["rows"][0]["problems"],
        json!([{"field": "row", "code": "OUTDATED"}])
    );
    assert_eq!(
        work_email(&db, admin, &employee).await,
        json!("e1@example.test")
    );
    db.drop_database().await;
}
