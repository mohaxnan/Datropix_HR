//! T-0126 employee self-service against a real PostgreSQL (TestDb): own payslips of LOCKED runs
//! only (list, JSON, PDF in Arabic + English, audited), never another employee's or another
//! tenant's; HR downloads any payslip (DRAFT banner before the lock); own violations only; the home
//! summary for a linked employee, an unlinked member and a member without any role. Synthetic data
//! only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use db::testing::TestDb;
use kernel::{CivilDate, ErrorCode, PageRequest, SystemClock, TenantContext};
use payroll::Payroll;
use payroll::payslip_pdf::PayslipLanguage;
use payroll::runs::PayrollRunInput;
use selfservice::SelfService;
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
const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    leave::PERMISSIONS,
    attendance::PERMISSIONS,
    payroll::PERMISSIONS,
    loans::PERMISSIONS,
    letters::PERMISSIONS,
    custody::PERMISSIONS,
    discipline::PERMISSIONS,
    selfservice::PERMISSIONS,
]);

fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

fn meta() -> RequestMeta {
    RequestMeta::default()
}

fn page() -> PageRequest {
    PageRequest::new(None, None).unwrap()
}

struct Company {
    tenant: TenantContext,
    owner: Principal,
    /// employee role (SELF), linked to `mine`.
    staff: Principal,
    /// employee role (SELF), linked to `theirs`.
    colleague: Principal,
    /// manager role (TEAM), not linked to any employee.
    manager: Principal,
    /// No role at all.
    no_role: Principal,
    mine: Uuid,
    theirs: Uuid,
    /// 2026-10: calculated, approved and LOCKED.
    locked: Uuid,
    /// 2026-11: calculated only.
    calculated: Uuid,
}

fn payroll_module(db: &TestDb) -> Payroll {
    Payroll::new(
        db.app_user().clone(),
        Arc::new(SystemClock),
        Arc::new(attendance::NoAbsences),
        None,
    )
}

async fn company(db: &TestDb) -> Company {
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let staff = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("employee", DataScope::OwnSelf)],
    )
    .await;
    let colleague = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("employee", DataScope::OwnSelf)],
    )
    .await;
    let manager = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("manager", DataScope::Team)],
    )
    .await;
    let no_role = member(db.migrator(), db.app_user(), tenant, &[]).await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let t = *tenant.tenant_id.as_uuid();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en, mhrsd_office_code, mhrsd_sequence, \
         payroll_bank_sarie_id) VALUES ($1, 'منشأة تجريبية', 'Synthetic Co', '1', '12345', 'RJHISARI') RETURNING id",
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
    let mut employees = Vec::new();
    for code in ["SELF01", "SELF02"] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', '2020-01-01', $3) RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
             housing_allowance, other_allowances) VALUES ($1, $2, 'INDEFINITE', '2020-01-01', 40, 1000000, 250000, 0)",
        )
        .bind(t)
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap();
        employees.push(id);
    }
    people::directory::seed_user_link(&mut tx, employees[0], staff.membership_id)
        .await
        .unwrap();
    people::directory::seed_user_link(&mut tx, employees[1], colleague.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let module = payroll_module(db);
    let as_owner = caller(&owner);
    let mut runs = Vec::new();
    for month in ["2026-10", "2026-11"] {
        let run = create_run(
            &module,
            &as_owner,
            &meta(),
            &PayrollRunInput {
                legal_entity_id: entity,
                month: month.to_owned(),
            },
        )
        .await
        .unwrap();
        payroll::runs::calculate_run(&module, &as_owner, &meta(), run.id)
            .await
            .unwrap();
        runs.push(run.id);
    }
    // October: approved (as the decision job would move it), then locked by a person.
    payroll::runs::review(&module, &as_owner, &meta(), runs[0])
        .await
        .unwrap();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    sqlx::query("UPDATE payroll_runs SET status = 'APPROVED', approved_at = now() WHERE id = $1")
        .bind(runs[0])
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    payroll::runs::lock(&module, &as_owner, &meta(), runs[0])
        .await
        .unwrap();

    // A violation of each employee (PENDING_APPROVAL).
    let discipline = discipline::Discipline::new(db.app_user().clone(), Arc::new(SystemClock));
    let today = discipline.today();
    for employee_id in [employees[0], employees[1]] {
        discipline::violations::record(
            &discipline,
            &as_owner,
            &meta(),
            &discipline::violations::ViolationInput {
                employee_id,
                violation_code: "late_15_no_impact".into(),
                occurred_on: CivilDate::from_naive(today - chrono::Duration::days(2)),
                discovered_on: None,
                investigation_notes: Some("Synthetic investigation".into()),
                occurred_time: None,
                severity: None,
                share_with_employee: None,
                attachment_file_ids: None,
            },
        )
        .await
        .unwrap();
    }

    Company {
        tenant,
        owner,
        staff,
        colleague,
        manager,
        no_role,
        mine: employees[0],
        theirs: employees[1],
        locked: runs[0],
        calculated: runs[1],
    }
}

#[tokio::test]
async fn own_payslips_are_locked_runs_of_the_caller_only() {
    let db = TestDb::create().await;
    let c = company(&db).await;
    let other = company(&db).await;
    let module = payroll_module(&db);
    let staff = caller(&c.staff);

    // The list: only the locked month, only my payslip.
    let mine = payroll::payslips::list_own(&module, &staff, &page())
        .await
        .unwrap();
    assert_eq!(mine.items.len(), 1);
    assert_eq!(mine.items[0].run_id, c.locked);
    assert_eq!(mine.items[0].month, "2026-10");
    let slip = payroll::payslips::get_own(&module, &staff, c.locked)
        .await
        .unwrap();
    assert_eq!(slip.employee_id, c.mine);
    assert_eq!(slip.id, mine.items[0].payslip_id);
    assert_eq!(slip.net_amount, mine.items[0].net_amount);

    // The colleague gets HIS payslip of the same run, never mine.
    let theirs = payroll::payslips::get_own(&module, &caller(&c.colleague), c.locked)
        .await
        .unwrap();
    assert_eq!(theirs.employee_id, c.theirs);
    assert_ne!(theirs.id, slip.id);

    // Not locked → 404 (JSON and PDF); unknown run → 404; another tenant's locked run → 404.
    for run in [c.calculated, Uuid::now_v7(), other.locked] {
        let error = payroll::payslips::get_own(&module, &staff, run)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound, "{run}");
        let error = payroll::payslips::pdf_own(&module, &staff, &meta(), run, PayslipLanguage::Ar)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound, "{run}");
    }

    // PDF in both languages, audited.
    for language in [PayslipLanguage::Ar, PayslipLanguage::En] {
        let pdf = payroll::payslips::pdf_own(&module, &staff, &meta(), c.locked, language)
            .await
            .unwrap();
        assert!(pdf.bytes.starts_with(b"%PDF-"));
        assert!(pdf.file_name.starts_with("payslip-2026-10-PS-"));
    }
    let mut tx = db.app_user().begin_tenant(&c.tenant).await.unwrap();
    let downloads: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE action = 'payroll.payslip.download' AND entity_id = $1",
    )
    .bind(slip.id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(downloads, 2);

    // An unlinked member: an empty list, 404 on a run; no role: 403.
    let manager = caller(&c.manager);
    assert!(
        payroll::payslips::list_own(&module, &manager, &page())
            .await
            .unwrap()
            .items
            .is_empty()
    );
    let error = payroll::payslips::get_own(&module, &manager, c.locked)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = payroll::payslips::list_own(&module, &caller(&c.no_role), &page())
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);

    // A bad cursor is refused before any read.
    let bad = PageRequest::new(None, Some("not-a-cursor".into())).unwrap();
    let error = payroll::payslips::list_own(&module, &staff, &bad)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    db.drop_database().await;
}

#[tokio::test]
async fn hr_downloads_any_payslip_and_staff_cannot() {
    let db = TestDb::create().await;
    let c = company(&db).await;
    let other = company(&db).await;
    let module = payroll_module(&db);
    let owner = caller(&c.owner);
    // Not locked yet: allowed for HR (DRAFT banner on the PDF).
    for (run, employee) in [(c.locked, c.theirs), (c.calculated, c.mine)] {
        let pdf =
            payroll::payslips::pdf(&module, &owner, &meta(), run, employee, PayslipLanguage::En)
                .await
                .unwrap();
        assert!(pdf.bytes.starts_with(b"%PDF-"));
    }
    // The employee: 403 on the HR endpoint, even for his own payslip.
    let error = payroll::payslips::pdf(
        &module,
        &caller(&c.staff),
        &meta(),
        c.locked,
        c.mine,
        PayslipLanguage::Ar,
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    // Another tenant's run / employee: 404.
    let error = payroll::payslips::pdf(
        &module,
        &owner,
        &meta(),
        other.locked,
        other.mine,
        PayslipLanguage::Ar,
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    db.drop_database().await;
}

#[tokio::test]
async fn own_violations_only() {
    let db = TestDb::create().await;
    let c = company(&db).await;
    let module = discipline::Discipline::new(db.app_user().clone(), Arc::new(SystemClock));
    let mine = discipline::violations::list_own(&module, &caller(&c.staff), None, &page())
        .await
        .unwrap();
    assert_eq!(mine.items.len(), 1);
    assert!(mine.items.iter().all(|v| v.employee_id == c.mine));
    // T-0131: the pending violation stays visible (type, date, status) so the employee can answer
    // it, but HR's investigation notes and the other internal fields are not in his JSON.
    let json = serde_json::to_value(&mine).unwrap();
    let item = &json["items"][0];
    assert_eq!(item["status"], "PENDING_APPROVAL");
    assert_eq!(item["violation_code"], "late_15_no_impact");
    assert!(item["occurred_on"].is_string());
    for internal in [
        "investigation_notes",
        "warnings",
        "approval_request_id",
        "payroll_run_id",
    ] {
        assert!(
            item.get(internal).is_none(),
            "{internal} leaks to the employee"
        );
    }
    assert!(!json.to_string().contains("Synthetic investigation"));
    let theirs = discipline::violations::list_own(&module, &caller(&c.colleague), None, &page())
        .await
        .unwrap();
    assert!(theirs.items.iter().all(|v| v.employee_id == c.theirs));
    // HR (scope ALL) still sees only his OWN on the self endpoint: the owner is not linked.
    assert!(
        discipline::violations::list_own(&module, &caller(&c.owner), None, &page())
            .await
            .unwrap()
            .items
            .is_empty()
    );
    let error = discipline::violations::list_own(&module, &caller(&c.no_role), None, &page())
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    db.drop_database().await;
}

#[tokio::test]
async fn the_home_summary() {
    let db = TestDb::create().await;
    let c = company(&db).await;
    let module = SelfService::new(db.app_user().clone(), Arc::new(SystemClock));

    let home = selfservice::summary(&module, &caller(&c.staff))
        .await
        .unwrap();
    assert_eq!(home.employee_id, Some(c.mine));
    assert_eq!(home.employee_code.as_deref(), Some("SELF01"));
    assert_eq!(home.full_name_en.as_deref(), Some("Synthetic Employee"));
    assert_eq!(
        home.latest_payslip.as_ref().map(|p| p.run_id),
        Some(c.locked)
    );
    assert_eq!(home.open_violations, Some(1));
    // T-0131: the summary only counts violations; no investigation notes in its JSON.
    let json = serde_json::to_value(&home).unwrap().to_string();
    assert!(!json.contains("investigation_notes"));
    assert!(!json.contains("Synthetic investigation"));
    assert_eq!(home.custody_open, Some(0));
    assert_eq!(home.custody_unacknowledged, Some(0));
    assert_eq!(home.pending_requests, Some(0));
    assert_eq!(home.recent_letters.as_ref().map(Vec::len), Some(0));
    let today = home.attendance_today.expect("own attendance is readable");
    assert_eq!(today.punch_count, 0);
    assert!(home.leave_balances.is_some());

    // Unlinked member: 200 with every section null.
    let unlinked = selfservice::summary(&module, &caller(&c.manager))
        .await
        .unwrap();
    assert_eq!(unlinked.employee_id, None);
    assert_eq!(unlinked.latest_payslip, None);
    assert_eq!(unlinked.leave_balances, None);
    // No role: 403.
    let error = selfservice::summary(&module, &caller(&c.no_role))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    db.drop_database().await;
}
