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
    // s547-2: out of his reach the loan does not exist for him.
    let (status, _) = call(&db, c.colleague, "GET", &uri, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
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

    // The answer: refused for everybody else, a yes and a no alike; out of reach the loan is unknown.
    for (who, person, expected) in [
        ("owner", c.owner, StatusCode::FORBIDDEN),
        ("HR administrator", c.hr, StatusCode::FORBIDDEN),
        ("HR officer", c.officer, StatusCode::FORBIDDEN),
        ("his manager", c.manager, StatusCode::FORBIDDEN),
        ("colleague", c.colleague, StatusCode::NOT_FOUND),
    ] {
        for kind in ["AGREED", "REFUSED"] {
            let (status, _) = call(&db, person, "POST", &uri, Some(&answer(kind))).await;
            assert_eq!(status, expected, "{who} {kind}");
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

/// A role of the company's own with `permissions` (no default role holds exactly these).
async fn custom_role(db: &TestDb, who: Principal, code: &str, permissions: &[&str]) {
    let mut tx = db.app_user().begin_tenant(&who.tenant).await.unwrap();
    let t = *who.tenant.tenant_id.as_uuid();
    let role: Uuid = sqlx::query_scalar(
        "INSERT INTO roles (tenant_id, code, name_ar, name_en) VALUES ($1, $2, $2, $2) RETURNING id",
    )
    .bind(t)
    .bind(code)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    for permission in permissions {
        sqlx::query(
            "INSERT INTO role_permissions (tenant_id, role_id, permission_code) VALUES ($1, $2, $3)",
        )
        .bind(t)
        .bind(role)
        .bind(permission)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
}

/// Gives `who` the role `code` for the whole company.
async fn give(db: &TestDb, who: Principal, code: &str) {
    exec(
        db,
        who,
        "INSERT INTO membership_roles (tenant_id, membership_id, role_code, scope) VALUES ($1, $2::uuid, $3, 'ALL')",
        &[&who.membership_id.to_string(), code],
    )
    .await;
}

/// An employee record with a wage of 5,000.00 linked to `who`.
async fn employee_record(db: &TestDb, who: Principal, code: &str) -> Uuid {
    employee_with_wage(db, who, code, 500_000).await
}

/// An employee record with a monthly wage of `wage` halalas linked to `who`.
async fn employee_with_wage(db: &TestDb, who: Principal, code: &str, wage: i64) -> Uuid {
    let mut tx = db.app_user().begin_tenant(&who.tenant).await.unwrap();
    let t = *who.tenant.tenant_id.as_uuid();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         SELECT $1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2026-01-01', id \
         FROM legal_entities WHERE tenant_id = $1 LIMIT 1 RETURNING id",
    )
    .bind(t)
    .bind(code)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary) \
         VALUES ($1, $2, 'INDEFINITE', DATE '2026-01-01', 48, $3)",
    )
    .bind(t)
    .bind(id)
    .bind(wage)
    .execute(&mut *tx)
    .await
    .unwrap();
    people::directory::seed_user_link(&mut tx, id, who.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    id
}

/// Runs `sql` in the company's transaction: `$1` the tenant, then `binds` as text (cast in the SQL).
async fn exec(db: &TestDb, who: Principal, sql: &str, binds: &[&str]) {
    let mut tx = db.app_user().begin_tenant(&who.tenant).await.unwrap();
    // Audited: every caller passes a string literal; all values go as bind parameters.
    let mut query =
        sqlx::query(sqlx::AssertSqlSafe(sql.to_owned())).bind(who.tenant.tenant_id.as_uuid());
    for bind in binds {
        query = query.bind(*bind);
    }
    query.execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
}

/// The current activation of approval request `id`.
async fn activation(db: &TestDb, who: Principal, id: Uuid) -> i32 {
    let mut tx = db.app_user().begin_tenant(&who.tenant).await.unwrap();
    let activation = sqlx::query_scalar(
        "SELECT activation FROM approval_requests WHERE tenant_id = $1 AND id = $2",
    )
    .bind(who.tenant.tenant_id.as_uuid())
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    activation
}

/// The money a reader sees: all of it, or the share only.
fn sees_all(who: &str, question: &Value) {
    let f = &question["figures"];
    assert_eq!(f["monthly_wage"], 500_000, "{who}: {question}");
    assert_eq!(f["together"], 200_000, "{who}");
    assert_eq!(f["loans"].as_array().unwrap().len(), 2, "{who}");
    assert_eq!(f["other_loans"], 1, "{who}");
    assert_eq!(f["share_bp"], 4_000, "{who}");
    assert_eq!(f["share_band"], "ABOVE_A_THIRD", "{who}");
    assert_eq!(question["check"]["together"], 200_000, "{who}");
    assert_eq!(question["check"]["share_bp"], 4_000, "{who}");
}

/// T-0233b: the share only as its band (2,000.00 of 5,000.00 = 40 %: more than a third).
fn sees_share_only(who: &str, question: &Value, loan_id: &str) {
    let f = &question["figures"];
    assert_eq!(f["monthly_wage"], Value::Null, "{who}: {question}");
    assert_eq!(f["together"], Value::Null, "{who}");
    let parts = f["loans"].as_array().unwrap();
    assert_eq!(parts.len(), 1, "{who}");
    assert_eq!(parts[0]["loan_id"], loan_id, "{who}");
    assert_eq!(f["other_loans"], 1, "{who}");
    assert_eq!(f["share_bp"], Value::Null, "{who}");
    assert_eq!(f["share_band"], "ABOVE_A_THIRD", "{who}");
    assert_eq!(f["limit_bp"], 1_000, "{who}");
    assert_eq!(question["check"]["together"], Value::Null, "{who}");
    assert_eq!(question["check"]["share_bp"], Value::Null, "{who}");
    assert_eq!(question["check"]["share_band"], "ABOVE_A_THIRD", "{who}");
    assert_eq!(question["check"]["state"], "MISSING", "{who}");
}

/// The facts of the loan's approval request as `who` reads them: the instalment of 1,000.00 is 20 % of 5,000.00,
/// above the limit; exact only with `exact`.
async fn request_facts(db: &TestDb, who: Principal, request: Uuid, exact: bool, label: &str) {
    let (status, body) = call(
        db,
        who,
        "GET",
        &format!("/v1/approvals/requests/{request}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{label}: {body}");
    let facts = &body["request"]["facts"];
    assert_eq!(
        facts["installment_share_band"], "ABOVE_LIMIT",
        "{label}: {facts}"
    );
    let expected = if exact { json!(2_000) } else { Value::Null };
    assert_eq!(facts["installment_share_bp"], expected, "{label}: {facts}");
    assert_eq!(facts["monthly_amount"], 100_000, "{label}: {facts}");
}

/// T-0233: what a reader of the consent question sees depends ONLY on his own rights, never on the kind of
/// step he holds. The wage, the sum and the amount of his other loan: the employee himself and a reader with
/// `payroll.run.read` on him. Anyone else who may read the loan or decides its request, whatever the step
/// (direct manager, head of department, a role such as finance, a named person): the share, the limit and the
/// number of his other loans. Out of reach: 404.
#[tokio::test]
async fn who_sees_the_wage_depends_on_his_rights_not_on_his_step() {
    let db = TestDb::create().await;
    let c = company(&db).await;
    let tenant = c.hr.tenant;
    let head = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Employee).await;
    let named = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Employee).await;
    let finance = access::testing::member(db.migrator(), db.app_user(), tenant, &[]).await;
    let loan_reader = access::testing::member(db.migrator(), db.app_user(), tenant, &[]).await;
    custom_role(&db, c.hr, "finance", &["approvals.type.read"]).await;
    custom_role(&db, c.hr, "loan_reader", &["loans.loan.read"]).await;
    custom_role(&db, c.hr, "payroll_reader", &["payroll.run.read"]).await;
    give(&db, finance, "finance").await;
    give(&db, loan_reader, "loan_reader").await;
    let head_id = employee_record(&db, head, "LC-HEAD").await;
    employee_record(&db, named, "LC-NAMED").await;
    // The employee's department is headed by `head`.
    exec(
        &db,
        c.hr,
        "INSERT INTO org_units (tenant_id, name_ar, name_en) VALUES ($1, 'وحدة', 'Unit')",
        &[],
    )
    .await;
    exec(
        &db,
        c.hr,
        "UPDATE org_units SET head_employee_id = $2::uuid, head_since = DATE '2026-01-01' \
         WHERE tenant_id = $1 AND name_en = 'Unit'",
        &[&head_id.to_string()],
    )
    .await;
    exec(
        &db,
        c.hr,
        "UPDATE employees SET org_unit_id = \
         (SELECT id FROM org_units WHERE tenant_id = $1 AND name_en = 'Unit') \
         WHERE tenant_id = $1 AND id = $2::uuid",
        &[&c.employee_id.to_string()],
    )
    .await;

    // His other loan runs: 1,000.00 in January and February.
    let wanted = json!({
        "employee_id": c.employee_id, "kind": "LOAN", "principal": 200_000, "installment_count": 2,
        "first_month": "2099-01",
    });
    let (status, other) = call(&db, c.hr, "POST", "/v1/loans", Some(&wanted)).await;
    assert_eq!(status, StatusCode::CREATED, "{other}");
    exec(
        &db,
        c.hr,
        "UPDATE loans SET status = 'ACTIVE', decided_at = now() WHERE tenant_id = $1 AND id = $2::uuid",
        &[other["id"].as_str().unwrap()],
    )
    .await;
    // The company routes loans through four steps of four kinds; the manager is only one of them.
    let steps = json!([
        {"actor": "DIRECT_MANAGER", "manager_level": 1, "sla_days": 0, "on_timeout": "ESCALATE"},
        {"actor": "DEPARTMENT_HEAD", "sla_days": 0, "on_timeout": "ESCALATE"},
        {"actor": "ROLE", "role_code": "finance", "sla_days": 0, "on_timeout": "ESCALATE"},
        {"actor": "PERSON", "membership_id": named.membership_id, "sla_days": 0, "on_timeout": "ESCALATE"},
    ])
    .to_string();
    exec(
        &db,
        c.hr,
        "UPDATE approval_chains SET active = false WHERE tenant_id = $1 AND request_type_id = \
         (SELECT id FROM approval_request_types WHERE tenant_id = $1 AND code = 'loan')",
        &[],
    )
    .await;
    exec(
        &db,
        c.hr,
        "INSERT INTO approval_chains (tenant_id, request_type_id, name, priority, steps) \
         VALUES ($1, (SELECT id FROM approval_request_types WHERE tenant_id = $1 AND code = 'loan'), \
         'Four kinds', 1, $2::jsonb)",
        &[&steps],
    )
    .await;

    // This loan: 1,000.00 in the same months, 2,000.00 of 5,000.00 together.
    let (status, loan) = call(&db, c.hr, "POST", "/v1/loans", Some(&wanted)).await;
    assert_eq!(status, StatusCode::CREATED, "{loan}");
    let loan_id = loan["id"].as_str().unwrap().to_owned();
    let request: Uuid = loan["approval_request_id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let uri = format!("/v1/loans/{loan_id}/consent");

    // Readers outside the chain.
    let (status, q) = call(&db, c.employee, "GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK);
    sees_all("employee", &q);
    let (status, q) = call(&db, c.hr, "GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK);
    sees_all("HR with payroll read", &q);
    let (status, q) = call(&db, loan_reader, "GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK);
    sees_share_only("HR without payroll read", &q, &loan_id);
    let detail = format!("/v1/loans/{loan_id}");
    let (_, body) = call(&db, loan_reader, "GET", &detail, None).await;
    assert_eq!(body["consent_check"]["together"], Value::Null);
    assert_eq!(body["consent_check"]["share_bp"], Value::Null);
    assert_eq!(body["consent_check"]["share_band"], "ABOVE_A_THIRD");
    let (_, body) = call(&db, c.hr, "GET", &detail, None).await;
    assert_eq!(body["consent_check"]["together"], 200_000);
    assert_eq!(body["consent_check"]["share_bp"], 4_000);
    // The approval request: exact for the employee and HR with the payroll right (here the requester).
    request_facts(&db, c.employee, request, true, "employee").await;
    request_facts(&db, c.hr, request, true, "HR with payroll read").await;
    // Out of reach: unknown. Without any loan right and before his step: 403, as for every loan read (it says
    // nothing about the id: an unknown one answers the same).
    let (status, _) = call(&db, c.colleague, "GET", &uri, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "colleague");
    let (status, _) = call(&db, finance, "GET", &uri, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "finance before its step");
    let unknown = format!("/v1/loans/{}/consent", Uuid::now_v7());
    let (status, _) = call(&db, finance, "GET", &unknown, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "finance, unknown loan");

    // Each step: without the payroll right the share only, with it the money; then he approves.
    let approvers = [
        ("direct manager", c.manager),
        ("head of department", head),
        ("role step (finance)", finance),
        ("named person", named),
    ];
    for (step, (who, approver)) in approvers.into_iter().enumerate() {
        let (status, q) = call(&db, approver, "GET", &uri, None).await;
        assert_eq!(status, StatusCode::OK, "{who}: {q}");
        sees_share_only(who, &q, &loan_id);
        request_facts(&db, approver, request, false, who).await;
        // His inbox row too.
        let (status, inbox) = call(&db, approver, "GET", "/v1/approvals/inbox", None).await;
        assert_eq!(status, StatusCode::OK, "{who}: {inbox}");
        let row = inbox["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == request.to_string())
            .unwrap_or_else(|| panic!("{who}: not in his inbox: {inbox}"));
        assert_eq!(row["facts"]["installment_share_bp"], Value::Null, "{who}");
        assert_eq!(
            row["facts"]["installment_share_band"], "ABOVE_LIMIT",
            "{who}"
        );
        give(&db, approver, "payroll_reader").await;
        let (status, q) = call(&db, approver, "GET", &uri, None).await;
        assert_eq!(status, StatusCode::OK, "{who} with payroll read");
        sees_all(&format!("{who} with payroll read"), &q);
        request_facts(
            &db,
            approver,
            request,
            true,
            &format!("{who} with payroll read"),
        )
        .await;
        // The last approval waits for his consent.
        if step + 1 < approvers.len() {
            let decision = json!({
                "decision": "APPROVE", "activation": activation(&db, c.hr, request).await,
            });
            let decide = format!("/v1/approvals/requests/{request}/decision");
            let (status, body) = call(&db, approver, "POST", &decide, Some(&decision)).await;
            assert_eq!(status, StatusCode::OK, "{who} approves: {body}");
        }
    }
    // Who decided a step still reads it, by his rights.
    let (status, q) = call(&db, c.manager, "GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK);
    sees_all("direct manager after his step", &q);
    db.drop_database().await;
}

/// `value` without the keys that only name records (`loan_id`, `id`), at any depth.
fn without_ids(mut value: Value) -> Value {
    match &mut value {
        Value::Object(map) => {
            map.remove("loan_id");
            map.remove("id");
            for item in map.values_mut() {
                *item = without_ids(item.take());
            }
        }
        Value::Array(items) => {
            for item in items.iter_mut() {
                *item = without_ids(item.take());
            }
        }
        _ => {}
    }
    value
}

/// T-0233b: two wages whose share falls in one band look the same to a reader without the payroll right: the
/// same loan of 1,000.00 a month is 20 % of 5,000.00 and 16.67 % of 6,000.00, both "above the limit, up to
/// 20 %". With the payroll right they differ.
#[tokio::test]
async fn two_wages_in_one_band_look_the_same_without_the_payroll_right() {
    let db = TestDb::create().await;
    let c = company(&db).await;
    let tenant = c.hr.tenant;
    let second =
        member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Employee).await;
    let second_id = employee_with_wage(&db, second, "LC-SECOND", 600_000).await;
    let reader = access::testing::member(db.migrator(), db.app_user(), tenant, &[]).await;
    custom_role(
        &db,
        c.hr,
        "loan_reader",
        &[
            "loans.loan.read",
            "approvals.type.read",
            "approvals.request.read",
        ],
    )
    .await;
    give(&db, reader, "loan_reader").await;

    let mut seen = Vec::new();
    for employee in [c.employee_id, second_id] {
        let wanted = json!({
            "employee_id": employee, "kind": "LOAN", "principal": 200_000, "installment_count": 2,
            "first_month": "2099-01",
        });
        let (status, loan) = call(&db, c.hr, "POST", "/v1/loans", Some(&wanted)).await;
        assert_eq!(status, StatusCode::CREATED, "{loan}");
        let id = loan["id"].as_str().unwrap().to_owned();
        let request = loan["approval_request_id"].as_str().unwrap().to_owned();
        let read = |who: Principal, uri: String| {
            let db = &db;
            async move {
                let (status, body) = call(db, who, "GET", &uri, None).await;
                assert_eq!(status, StatusCode::OK, "{uri}: {body}");
                body
            }
        };
        let question = read(reader, format!("/v1/loans/{id}/consent")).await;
        let detail = read(reader, format!("/v1/loans/{id}")).await;
        let facts = read(reader, format!("/v1/approvals/requests/{request}")).await;
        let exact = read(c.hr, format!("/v1/loans/{id}/consent")).await;
        seen.push((
            without_ids(question),
            detail["consent_check"].clone(),
            facts["request"]["facts"].clone(),
            exact["figures"]["share_bp"].clone(),
        ));
    }
    let (first, second) = (&seen[0], &seen[1]);
    assert_eq!(
        first.0["figures"]["share_band"], "ABOVE_LIMIT",
        "{}",
        first.0
    );
    assert_eq!(first.0["figures"]["share_bp"], Value::Null);
    assert_eq!(
        first.2["installment_share_band"], "ABOVE_LIMIT",
        "{}",
        first.2
    );
    assert_eq!(first.2["installment_share_bp"], Value::Null);
    // Nothing he reads tells the two wages apart.
    assert_eq!(first.0, second.0, "the consent question");
    assert_eq!(first.1, second.1, "the consent check on the loan");
    assert_eq!(first.2, second.2, "the facts of the approval request");
    // With the payroll right: 20 % and 16.67 %.
    assert_eq!((&first.3, &second.3), (&json!(2_000), &json!(1_667)));
    db.drop_database().await;
}

/// T-0233c (s558-1): the loan preview answers for an amount the caller chooses, so a reader who may request a loan
/// for the employee but has no payroll right on him gets nothing that turns on the wage, at any amount: no share, no
/// band, no consent flag, no INSTALLMENT_SHARE or MAX_WAGE_MULTIPLE line. With the payroll right, and the employee
/// himself: exact.
#[tokio::test]
async fn the_preview_tells_a_reader_without_the_payroll_right_nothing_about_the_wage() {
    let db = TestDb::create().await;
    let c = company(&db).await;
    let tenant = c.hr.tenant;
    // The company limits a loan to one monthly wage, so a wage-multiple line exists.
    exec(
        &db,
        c.hr,
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) \
         VALUES ($1, 'loans.max_wage_multiple', 'integer', '1'::jsonb)",
        &[],
    )
    .await;
    let on_behalf = access::testing::member(db.migrator(), db.app_user(), tenant, &[]).await;
    custom_role(
        &db,
        c.hr,
        "loan_clerk",
        &["loans.loan.read", "loans.loan.request_on_behalf"],
    )
    .await;
    give(&db, on_behalf, "loan_clerk").await;
    let wage_lines = |preview: &Value| -> Vec<String> {
        preview["checks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|check| check["code"].as_str().unwrap().to_owned())
            .filter(|code| code == "INSTALLMENT_SHARE" || code == "MAX_WAGE_MULTIPLE")
            .collect()
    };
    // 1 % to 300 % of the wage of 5,000.00, one instalment: far below, at and far above every edge.
    for principal in [
        5_000_i64, 50_000, 50_100, 100_000, 166_700, 500_000, 1_500_000,
    ] {
        let wanted = |employee: Option<Uuid>| {
            json!({
                "employee_id": employee, "kind": "LOAN", "principal": principal, "installment_count": 1,
                "first_month": "2099-01",
            })
        };
        let (status, preview) = call(
            &db,
            on_behalf,
            "POST",
            "/v1/loans/preview",
            Some(&wanted(Some(c.employee_id))),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{principal}: {preview}");
        for field in [
            "installment_share_bp",
            "installment_share_band",
            "consent_required",
        ] {
            assert_eq!(
                preview[field],
                Value::Null,
                "{principal} {field}: {preview}"
            );
        }
        assert!(wage_lines(&preview).is_empty(), "{principal}: {preview}");
        assert_eq!(preview["eligible"], true, "{principal}: {preview}");

        // HR with the payroll right, and the employee himself: the exact figures.
        let (_, exact) = call(
            &db,
            c.hr,
            "POST",
            "/v1/loans/preview",
            Some(&wanted(Some(c.employee_id))),
        )
        .await;
        let (_, own) = call(
            &db,
            c.employee,
            "POST",
            "/v1/loans/preview",
            Some(&wanted(None)),
        )
        .await;
        // Basis points of 5,000.00, rounded up as the server does.
        let share = (principal * 10_000 + 499_999) / 500_000;
        for (who, preview) in [("HR with payroll read", &exact), ("employee", &own)] {
            assert_eq!(
                preview["installment_share_bp"], share,
                "{who} {principal}: {preview}"
            );
            assert!(preview["consent_required"].is_boolean(), "{who}");
            assert_eq!(
                wage_lines(preview),
                ["MAX_WAGE_MULTIPLE", "INSTALLMENT_SHARE"],
                "{who} {principal}"
            );
        }
    }
    db.drop_database().await;
}
