//! T-0228: the employee's answer about a loan HR requested for him, through the real router, the real
//! permission check and PostgreSQL. The right to answer is his alone: every other caller is refused,
//! whatever his role. (The main matrix lists both operations in `SELF_LINKED`.) Synthetic data only.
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

/// A company whose people all have an account and an employee record with a wage of 5,000.00. The
/// manager is the manager of `employee`.
struct Company {
    owner: Principal,
    hr: Principal,
    officer: Principal,
    manager: Principal,
    employee: Principal,
    colleague: Principal,
    employee_id: Uuid,
}

async fn company(db: &TestDb) -> Company {
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &PERMISSION_REGISTRY).await;
    let t = *tenant.tenant_id.as_uuid();
    let mut people = Vec::new();
    for role in [
        DefaultRole::Owner,
        DefaultRole::HrAdmin,
        DefaultRole::HrOfficer,
        DefaultRole::Manager,
        DefaultRole::Employee,
        DefaultRole::Employee,
    ] {
        people.push(member_with_role(db.migrator(), db.app_user(), tenant, role).await);
    }
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en, status) \
         VALUES ($1, 'منشأة', 'Synthetic', 'active') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let mut ids = Vec::new();
    for (index, person) in people.iter().enumerate() {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2026-01-01', $3) \
             RETURNING id",
        )
        .bind(t)
        .bind(format!("LC-{index}"))
        .bind(entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary) \
             VALUES ($1, $2, 'INDEFINITE', DATE '2026-01-01', 48, 500000)",
        )
        .bind(t)
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap();
        people::directory::seed_user_link(&mut tx, id, person.membership_id)
            .await
            .unwrap();
        ids.push(id);
    }
    sqlx::query("UPDATE employees SET manager_id = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(t)
        .bind(ids[4])
        .bind(ids[3])
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    Company {
        owner: people[0],
        hr: people[1],
        officer: people[2],
        manager: people[3],
        employee: people[4],
        colleague: people[5],
        employee_id: ids[4],
    }
}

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

/// How often the employee was asked.
async fn asked(db: &TestDb, who: Principal) -> i64 {
    let mut tx = db.app_user().begin_tenant(&who.tenant).await.unwrap();
    let count = sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE tenant_id = $1 AND recipient_membership_id = $2 \
         AND kind = 'LOAN_CONSENT_ASKED'",
    )
    .bind(who.tenant.tenant_id.as_uuid())
    .bind(who.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    count
}

#[tokio::test]
async fn only_the_employee_answers_for_himself() {
    let db = TestDb::create().await;
    let c = company(&db).await;
    let elsewhere = company(&db).await;
    // 1,000.00 a month of 5,000.00, far in the future: the api runs on the real clock.
    let wanted = json!({
        "employee_id": c.employee_id, "kind": "LOAN", "principal": 200_000, "installment_count": 2,
        "first_month": "2099-01", "consent": true,
    });
    let (status, loan) = call(&db, c.hr, "POST", "/v1/loans", Some(&wanted)).await;
    assert_eq!(status, StatusCode::CREATED, "{loan}");
    assert_eq!(loan["consent_check"]["state"], "MISSING");
    let uri = format!("/v1/loans/{}/consent", loan["id"].as_str().unwrap());
    let ask = format!("{uri}/ask");

    // Who sees the loan sees the question, and only the employee can answer it.
    for (who, reader, status, can_answer) in [
        ("employee", c.employee, StatusCode::OK, true),
        ("owner", c.owner, StatusCode::OK, false),
        ("HR administrator", c.hr, StatusCode::OK, false),
        ("HR officer", c.officer, StatusCode::OK, false),
        ("his manager", c.manager, StatusCode::OK, false),
    ] {
        let (got, question) = call(&db, reader, "GET", &uri, None).await;
        assert_eq!(got, status, "{who}");
        assert_eq!(question["can_answer"], can_answer, "{who}");
    }
    let (status, _) = call(&db, c.colleague, "GET", &uri, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (_, question) = call(&db, c.employee, "GET", &uri, None).await;
    let figures = &question["figures"];
    assert_eq!(figures["installment"], 100_000);
    assert_eq!(figures["share_bp"], 2_000);
    let answer = |kind: &str| {
        json!({
            "answer": kind, "installment": figures["installment"], "together": figures["together"],
            "share_bp": figures["share_bp"],
        })
    };

    // HR's question: HR and the owner, nobody else.
    for (who, person, expected) in [
        ("owner", c.owner, StatusCode::OK),
        ("HR administrator", c.hr, StatusCode::OK),
        ("HR officer", c.officer, StatusCode::OK),
        ("his manager", c.manager, StatusCode::FORBIDDEN),
        ("employee", c.employee, StatusCode::FORBIDDEN),
        ("colleague", c.colleague, StatusCode::FORBIDDEN),
    ] {
        let (status, body) = call(&db, person, "POST", &ask, None).await;
        assert_eq!(status, expected, "{who}: {body}");
    }
    // The request and three questions on one day: one notice.
    assert_eq!(asked(&db, c.employee).await, 1);

    // The answer: refused for everybody else, a yes and a no alike.
    for (who, person) in [
        ("owner", c.owner),
        ("HR administrator", c.hr),
        ("HR officer", c.officer),
        ("his manager", c.manager),
        ("colleague", c.colleague),
    ] {
        for kind in ["AGREED", "REFUSED"] {
            let (status, body) = call(&db, person, "POST", &uri, Some(&answer(kind))).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{who} {kind}");
            assert_eq!(body["error"]["code"], "FORBIDDEN", "{who} {kind}");
        }
    }
    // In another company the loan does not exist.
    for (who, person) in [
        ("owner", elsewhere.owner),
        ("HR administrator", elsewhere.hr),
        ("employee", elsewhere.employee),
    ] {
        let yes = answer("AGREED");
        for (method, uri, body) in [("GET", &uri, None), ("POST", &uri, Some(&yes))] {
            let (status, _) = call(&db, person, method, uri, body).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{who} elsewhere, {method}");
        }
    }
    let (status, _) = call(&db, elsewhere.hr, "POST", &ask, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // None of it left an answer, and the employee's own one counts.
    let (_, question) = call(&db, c.employee, "GET", &uri, None).await;
    assert_eq!(question["answers"], json!([]));
    assert_eq!(question["can_answer"], true);
    let (status, after) = call(&db, c.employee, "POST", &uri, Some(&answer("AGREED"))).await;
    assert_eq!(status, StatusCode::OK, "{after}");
    assert_eq!(after["check"]["state"], "GIVEN");
    assert_eq!(after["answers"][0]["answer"], "AGREED");
    assert_eq!(after["can_answer"], false);
    db.drop_database().await;
}
