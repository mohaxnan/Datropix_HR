//! T-0126: the self-service operations that need the caller to be linked to an employee with a
//! payslip of a LOCKED run — every default role × each operation through the real router, the real
//! permission check and PostgreSQL (the main matrix lists them in `SELF_LINKED`), the callers that
//! must be refused everywhere, and the HTTP shape of the PDF. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::Arc;

use access::testing::{member, member_with_role, set_membership_status, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, RoleAccess};
use api::routes::PERMISSION_REGISTRY;
use axum::http::{StatusCode, header};
use common::matrix::{Case, app_as, check, request};
use common::send;
use db::testing::TestDb;
use kernel::TenantContext;
use uuid::Uuid;

/// T-0244 S5: `payroll::runs::create`, also behind an earlier month that is still open (409 PREVIOUS_UNCLOSED) or
/// before the latest month (409 EARLIER_THAN_LATEST). These tests need several open months at once, or build months
/// newest first, as a reopened month or the release before S5 leaves them; such a run is written as `runs::create`
/// writes it. Every other answer is passed on.
async fn create_run(
    module: &payroll::Payroll,
    by: &access::Caller<'_>,
    meta: &audit::RequestMeta,
    input: &payroll::runs::PayrollRunInput,
) -> Result<payroll::runs::PayrollRun, kernel::AppError> {
    match payroll::runs::create(module, by, meta, input).await {
        Err(error)
            if error.details.first().is_some_and(|detail| {
                detail.code == "PREVIOUS_UNCLOSED" || detail.code == "EARLIER_THAN_LATEST"
            }) =>
        {
            let tenant = by.principal.tenant;
            let mut tx = module.database().begin_tenant(&tenant).await.unwrap();
            let id: uuid::Uuid = sqlx::query_scalar(
                "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end, created_by_membership_id) \
                 SELECT $1, $2, m.d, (m.d + interval '1 month - 1 day')::date, $4 FROM (SELECT $3::date AS d) m RETURNING id",
            )
            .bind(*tenant.tenant_id.as_uuid())
            .bind(input.legal_entity_id)
            .bind(format!("{}-01", input.month))
            .bind(by.principal.membership_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            tx.commit().await.unwrap();
            payroll::runs::get(module, by, id).await
        }
        other => other,
    }
}

static ACCESS: RoleAccess = RoleAccess;

/// A tenant with one member per default role, each linked to his own employee, and one LOCKED run
/// (2026-10) with a payslip for every employee, each recorded as paid (T-0150).
async fn company(db: &TestDb) -> (TenantContext, Vec<(DefaultRole, Principal)>, Uuid) {
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &PERMISSION_REGISTRY).await;
    let mut members = Vec::new();
    for role in DefaultRole::ALL {
        members.push((
            role,
            member_with_role(db.migrator(), db.app_user(), tenant, role).await,
        ));
    }
    let t = *tenant.tenant_id.as_uuid();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en, status) \
         VALUES ($1, 'منشأة', 'Synthetic', 'active') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    // The month is paid from live attendance: the confirmed sheet has its own tests (T-0149).
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) \
         VALUES ($1, 'payroll.attendance_source', 'string', '\"LIVE\"')",
    )
    .bind(t)
    .execute(&mut *tx)
    .await
    .unwrap();
    for (index, (_, principal)) in members.iter().enumerate() {
        let employee: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'FEMALE', DATE '2026-01-01', $3) \
             RETURNING id",
        )
        .bind(t)
        .bind(format!("ME-{index}"))
        .bind(entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary) \
             VALUES ($1, $2, 'INDEFINITE', DATE '2026-01-01', 48, 500000)",
        )
        .bind(t)
        .bind(employee)
        .execute(&mut *tx)
        .await
        .unwrap();
        people::directory::seed_user_link(&mut tx, employee, principal.membership_id)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();

    let owner = members[0].1;
    let as_owner = Caller {
        principal: owner,
        access: &ACCESS,
    };
    let module = payroll::Payroll::new(
        db.app_user().clone(),
        Arc::new(kernel::SystemClock),
        Arc::new(attendance::NoAbsences),
        None,
    );
    let meta = audit::RequestMeta::default();
    let run = create_run(
        &module,
        &as_owner,
        &meta,
        &payroll::runs::PayrollRunInput {
            legal_entity_id: entity,
            month: "2026-10".to_owned(),
        },
    )
    .await
    .unwrap();
    payroll::runs::calculate_run(&module, &as_owner, &meta, run.id)
        .await
        .unwrap();
    payroll::runs::review(&module, &as_owner, &meta, run.id)
        .await
        .unwrap();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    sqlx::query("UPDATE payroll_runs SET status = 'APPROVED', approved_at = now() WHERE id = $1")
        .bind(run.id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    payroll::runs::lock(&module, &as_owner, &meta, run.id)
        .await
        .unwrap();
    // Nobody records his own salary: the owner records the others, HR the owner.
    let as_hr = Caller {
        principal: members[1].1,
        access: &ACCESS,
    };
    for caller in [as_owner, as_hr] {
        let page = payroll::payments::list(&module, &caller, run.id)
            .await
            .unwrap();
        let payslips = page
            .items
            .iter()
            .filter(|item| !item.allowed_actions.is_empty() && item.version == 0)
            .map(|item| payroll::payments::SalaryPaymentTarget {
                payslip_id: item.payslip_id,
                expected_version: 0,
            })
            .collect();
        let input = payroll::payments::SalaryPaymentInput {
            payslips,
            paid_on: kernel::CivilDate::from_ymd(2026, 10, 28).unwrap(),
            method: loans::loans::PayoutMethod::BankTransfer,
            reference: Some("TRX-1".into()),
            method_reason: None,
            note: None,
            idempotency_key: Uuid::now_v7(),
        };
        payroll::payments::record(&module, &caller, &meta, run.id, &input)
            .await
            .unwrap();
    }
    (tenant, members, run.id)
}

fn cases(run: Uuid) -> Vec<Case> {
    const EVERYONE: &[&str] = &["owner", "hr_admin", "hr_officer", "manager", "employee"];
    vec![
        Case {
            method: "GET",
            template: "/v1/me/payslips/{run_id}",
            uri: format!("/v1/me/payslips/{run}"),
            body: None,
            allowed: EVERYONE,
        },
        Case {
            method: "GET",
            template: "/v1/me/payslips/{run_id}/pdf",
            uri: format!("/v1/me/payslips/{run}/pdf?language=AR"),
            body: None,
            allowed: EVERYONE,
        },
        Case {
            method: "POST",
            template: "/v1/me/payslips/{run_id}/receipt",
            uri: format!("/v1/me/payslips/{run}/receipt"),
            body: Some(serde_json::json!({"answer": "RECEIVED", "expected_version": 1})),
            allowed: EVERYONE,
        },
    ]
}

#[tokio::test]
async fn every_linked_role_reads_its_own_payslip() {
    let db = TestDb::create().await;
    let (_, members, run) = company(&db).await;
    for (role, principal) in &members {
        for case in cases(run) {
            let allowed = case.allowed.contains(&role.code());
            check(db.app_user(), role.code(), *principal, &case, allowed).await;
        }
        // Exactly the caller's own payslip.
        let response = send(
            app_as(db.app_user().clone(), *principal),
            request("GET", &format!("/v1/me/payslips/{run}"), None),
        )
        .await;
        let body = common::json_body(response).await;
        let mut tx = db.app_user().begin_tenant(&principal.tenant).await.unwrap();
        let own: Uuid = sqlx::query_scalar(
            "SELECT id FROM employees WHERE tenant_id = $1 AND membership_id = $2",
        )
        .bind(principal.tenant.tenant_id.as_uuid())
        .bind(principal.membership_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(body["employee_id"], own.to_string(), "{}", role.code());
    }
    db.drop_database().await;
}

#[tokio::test]
async fn the_pdf_is_an_uncached_attachment() {
    let db = TestDb::create().await;
    let (_, members, run) = company(&db).await;
    let employee = members
        .iter()
        .find(|(role, _)| *role == DefaultRole::Employee)
        .unwrap()
        .1;
    let response = send(
        app_as(db.app_user().clone(), employee),
        request(
            "GET",
            &format!("/v1/me/payslips/{run}/pdf?language=EN"),
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let headers = response.headers();
    assert_eq!(headers[header::CONTENT_TYPE], "application/pdf");
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    assert!(
        headers[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .starts_with("attachment; filename=\"payslip-2026-10-PS-")
    );
    // A language outside AR / EN is a validation error, not a PDF.
    let response = send(
        app_as(db.app_user().clone(), employee),
        request(
            "GET",
            &format!("/v1/me/payslips/{run}/pdf?language=fr"),
            None,
        ),
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    db.drop_database().await;
}

#[tokio::test]
async fn callers_without_a_usable_membership_are_refused() {
    let db = TestDb::create().await;
    let (tenant, members, run) = company(&db).await;
    let no_role = member(db.migrator(), db.app_user(), tenant, &[]).await;
    let suspended = members[4].1;
    set_membership_status(db.app_user(), &suspended, "suspended").await;
    let outsider = Principal {
        membership_id: Uuid::now_v7(),
        ..no_role
    };
    // The owner of ANOTHER company presenting this company (cross-tenant).
    let (_, other_members, _) = company(&db).await;
    let foreign_owner_here = Principal {
        tenant,
        ..other_members[0].1
    };
    for (who, principal) in [
        ("member without role", no_role),
        ("suspended employee", suspended),
        ("outsider", outsider),
        ("owner of another tenant", foreign_owner_here),
    ] {
        for case in cases(run) {
            check(db.app_user(), who, principal, &case, false).await;
        }
    }
    db.drop_database().await;
}
