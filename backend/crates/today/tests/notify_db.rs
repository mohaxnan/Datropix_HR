//! T-0130 proactive-alert scan against a real PostgreSQL (TestDb): who is told (HR holders by scope,
//! the DIRECT manager only, the employee for his own custody, the approvers of a waiting request),
//! idempotency (a re-run adds nothing), a lower threshold later is a new notification, the lead
//! days come from the company setting, and the daily job runs the scan. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use alerts::inbox::{Notification, NotificationFilter};
use alerts::{Alerts, NotificationKind};
use chrono::{DateTime, TimeDelta, TimeZone, Utc};
use db::testing::TestDb;
use kernel::{FakeClock, PageRequest, TenantContext};
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    leave::PERMISSIONS,
    custody::PERMISSIONS,
    alerts::PERMISSIONS,
    today::PERMISSIONS,
]);

/// 2026-12-12 12:00 Riyadh.
fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 12, 9, 0, 0).unwrap()
}

struct World {
    db: TestDb,
    tenant: TenantContext,
    hr: Principal,
    manager: Principal,
    boss: Principal,
    staff: Principal,
    iqama: Uuid,
}

async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let team = [("manager", DataScope::Team)];
    let manager = member(db.migrator(), db.app_user(), tenant, &team).await;
    let boss = member(db.migrator(), db.app_user(), tenant, &team).await;
    let staff = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("employee", DataScope::OwnSelf)],
    )
    .await;
    let t = *tenant.tenant_id.as_uuid();
    let mut tx = db::testing::owner_tenant_tx(db.migrator(), &tenant)
        .await
        .unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let employee = |code: &'static str, hire: &'static str, membership: Option<Uuid>| {
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id, membership_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', $3::date, $4, $5) RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(hire)
        .bind(entity)
        .bind(membership)
    };
    let boss_employee = employee("BOSS", "2010-01-01", Some(boss.membership_id))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let manager_employee = employee("MGR", "2015-01-01", Some(manager.membership_id))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let staff_employee = employee("STAFF", "2019-01-01", Some(staff.membership_id))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let newbie_employee = employee("NEW", "2026-12-01", None)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    for (id, manager_id) in [
        (manager_employee, boss_employee),
        (staff_employee, manager_employee),
    ] {
        sqlx::query("UPDATE employees SET manager_id = $2 WHERE tenant_id = $1 AND id = $3")
            .bind(t)
            .bind(manager_id)
            .bind(id)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    // Iqama in 25 days (lead 30); a passport in 200 days (no alert).
    let iqama: Uuid = sqlx::query_scalar(
        "INSERT INTO identity_documents (tenant_id, employee_id, document_type, expiry_date) \
         VALUES ($1, $2, 'IQAMA', DATE '2027-01-06') RETURNING id",
    )
    .bind(t)
    .bind(staff_employee)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO identity_documents (tenant_id, employee_id, document_type, expiry_date) \
         VALUES ($1, $2, 'PASSPORT', DATE '2027-06-30')",
    )
    .bind(t)
    .bind(manager_employee)
    .execute(&mut *tx)
    .await
    .unwrap();
    // Fixed-term contract ending in 50 days (lead 60); probation ending in 5 days (lead 7).
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, end_date, probation_end_date, \
         weekly_hours, basic_salary) VALUES \
         ($1, $2, 'FIXED', DATE '2025-01-31', DATE '2027-01-31', NULL, 48, 800000), \
         ($1, $3, 'INDEFINITE', DATE '2026-12-01', NULL, DATE '2026-12-17', 48, 600000)",
    )
    .bind(t)
    .bind(staff_employee)
    .bind(newbie_employee)
    .execute(&mut *tx)
    .await
    .unwrap();
    // Custody handed over 10 days ago (unacknowledged → alert) and yesterday (not yet).
    for (code, on) in [("LT-1", "2026-12-02"), ("PH-1", "2026-12-11")] {
        sqlx::query(
            "WITH a AS (INSERT INTO custody_assets (tenant_id, asset_code, category, name, status) \
                        VALUES ($1, $2, 'LAPTOP', 'Synthetic laptop', 'ASSIGNED') RETURNING tenant_id, id) \
             INSERT INTO custody_assignments (tenant_id, asset_id, employee_id, assigned_on, condition_out) \
             SELECT a.tenant_id, a.id, $3, $4::date, 'GOOD' FROM a",
        )
        .bind(t)
        .bind(code)
        .bind(staff_employee)
        .bind(on)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    // A request of the staff member waiting for HR_ADMIN since 5 days (pending days 3).
    sqlx::query(
        "WITH ty AS (INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en) \
                     VALUES ($1, 'leave_annual', 'إجازة', 'Leave') RETURNING tenant_id, id) \
         INSERT INTO approval_requests (tenant_id, request_type_id, requester_membership_id, subject_ref, \
           subject_membership_id, chain_id, chain_version, steps, current_step, assignee_role_code, submitted_at) \
         SELECT tenant_id, id, $2, $3, $2, gen_random_uuid(), 1, '[]', 1, 'hr_admin', TIMESTAMPTZ '2026-12-07 08:00Z' \
         FROM ty",
    )
    .bind(t)
    .bind(staff.membership_id)
    .bind(staff_employee)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    World {
        db,
        tenant,
        hr,
        manager,
        boss,
        staff,
        iqama,
    }
}

async fn scan(w: &World, at: DateTime<Utc>) -> today::notify::Scanned {
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    let scanned = today::notify::scan(&mut tx, &[], at).await.unwrap();
    tx.commit().await.unwrap();
    scanned
}

async fn inbox(w: &World, who: &Principal) -> Vec<Notification> {
    let module = Alerts::new(
        w.db.app_user().clone(),
        Arc::new(FakeClock::new(now())),
        Arc::new(people::directory::PeopleDirectory),
    );
    alerts::inbox::list(
        &module,
        &Caller {
            principal: *who,
            access: &ACCESS,
        },
        NotificationFilter::default(),
        &PageRequest::new(Some(200), None).unwrap(),
    )
    .await
    .unwrap()
    .items
}

fn kinds(items: &[Notification]) -> BTreeMap<NotificationKind, usize> {
    let mut counts = BTreeMap::new();
    for item in items {
        *counts.entry(item.kind).or_insert(0) += 1;
    }
    counts
}

#[tokio::test]
async fn the_scan_tells_hr_the_direct_manager_and_the_employee_once() {
    let w = world().await;
    let first = scan(&w, now()).await;
    assert_eq!(first.alerts, 5, "{first:?}");

    // HR (company-wide): every alert.
    let hr = inbox(&w, &w.hr).await;
    assert_eq!(
        kinds(&hr),
        BTreeMap::from([
            (NotificationKind::DocumentExpiring, 1),
            (NotificationKind::ContractEnding, 1),
            (NotificationKind::ProbationEnding, 1),
            (NotificationKind::CustodyUnacknowledged, 1),
            (NotificationKind::ApprovalPendingLong, 1),
        ])
    );
    let iqama = hr
        .iter()
        .find(|n| n.kind == NotificationKind::DocumentExpiring)
        .unwrap();
    assert_eq!(iqama.entity_id, w.iqama);
    assert_eq!(iqama.params.document_type.as_deref(), Some("IQAMA"));
    assert_eq!(iqama.params.threshold_days, Some(30));
    assert_eq!(iqama.params.due_date.unwrap().to_string(), "2027-01-06");
    // The name is read live (not stored).
    assert_eq!(iqama.employee.as_ref().unwrap().employee_code, "STAFF");
    let contract = hr
        .iter()
        .find(|n| n.kind == NotificationKind::ContractEnding)
        .unwrap();
    assert_eq!(contract.params.threshold_days, Some(60));
    let probation = hr
        .iter()
        .find(|n| n.kind == NotificationKind::ProbationEnding)
        .unwrap();
    assert_eq!(probation.params.threshold_days, Some(7));
    let pending = hr
        .iter()
        .find(|n| n.kind == NotificationKind::ApprovalPendingLong)
        .unwrap();
    assert_eq!(
        pending.params.request_type_code.as_deref(),
        Some("leave_annual")
    );
    assert_eq!(pending.params.pending_days, Some(3));

    // The DIRECT manager: his team member's document and contract (not the newbie, not custody).
    assert_eq!(
        kinds(&inbox(&w, &w.manager).await),
        BTreeMap::from([
            (NotificationKind::DocumentExpiring, 1),
            (NotificationKind::ContractEnding, 1),
            (NotificationKind::CustodyUnacknowledged, 1),
        ])
    );
    // The second-level manager: nothing (his TEAM scope covers the staff, but he is not direct).
    assert!(inbox(&w, &w.boss).await.is_empty());
    // The employee: only his own unacknowledged custody.
    assert_eq!(
        kinds(&inbox(&w, &w.staff).await),
        BTreeMap::from([(NotificationKind::CustodyUnacknowledged, 1)])
    );

    // A re-run the same day (or the next) adds nothing.
    assert_eq!(scan(&w, now()).await.created, 0);
    assert_eq!(scan(&w, now() + TimeDelta::days(1)).await.created, 0);

    // 20 days later the iqama is 5 days away: the 7-day threshold is a new notification.
    scan(&w, now() + TimeDelta::days(20)).await;
    let later: Vec<_> = inbox(&w, &w.hr)
        .await
        .into_iter()
        .filter(|n| n.kind == NotificationKind::DocumentExpiring)
        .map(|n| n.params.threshold_days)
        .collect();
    assert!(
        later.contains(&Some(30)) && later.contains(&Some(7)),
        "{later:?}"
    );
}

/// T-0299: HR hears of a violation report that waits long, except the HR person it is about, also when he became a user after it
/// was sent.
#[tokio::test]
async fn a_report_that_waits_long_is_not_told_to_the_person_it_is_about() {
    let w = world().await;
    let accused = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::HrAdmin,
    )
    .await;
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    sqlx::query(
        "WITH e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
                      family_name_en, nationality, gender, hire_date, legal_entity_id, membership_id) \
                    SELECT $1, 'HR2', 'موظف', 'تجريبي', 'Synthetic', 'Officer', 'SAU', 'MALE', DATE '2019-01-01', id, $3 \
                    FROM legal_entities WHERE tenant_id = $1 LIMIT 1 RETURNING id), \
              ty AS (INSERT INTO approval_request_types (tenant_id, code, name_ar, name_en) \
                     VALUES ($1, 'violation_report', 'بلاغ', 'Report') RETURNING tenant_id, id) \
         INSERT INTO approval_requests (tenant_id, request_type_id, requester_membership_id, subject_ref, \
           chain_id, chain_version, steps, current_step, assignee_role_code, submitted_at) \
         SELECT ty.tenant_id, ty.id, $2, e.id, gen_random_uuid(), 1, '[]', 1, 'hr_admin', TIMESTAMPTZ '2026-12-07 08:00Z' \
         FROM ty, e",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.manager.membership_id)
    .bind(accused.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    scan(&w, now()).await;
    let told = async |who: &Principal| {
        let mut codes: Vec<String> = inbox(&w, who)
            .await
            .into_iter()
            .filter(|n| n.kind == NotificationKind::ApprovalPendingLong)
            .filter_map(|n| n.params.request_type_code)
            .collect();
        codes.sort_unstable();
        codes
    };
    assert_eq!(told(&w.hr).await, ["leave_annual", "violation_report"]);
    assert_eq!(told(&accused).await, ["leave_annual"]);
}

#[tokio::test]
async fn the_lead_days_are_the_company_setting() {
    let w = world().await;
    // Only a 10-day lead: the iqama (25 days) and the contract (50 days) are not due yet.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) \
         VALUES ($1, 'alerts.lead_days', 'integer_list', '[10]'::jsonb)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    scan(&w, now()).await;
    let hr = kinds(&inbox(&w, &w.hr).await);
    assert_eq!(hr.get(&NotificationKind::DocumentExpiring), None);
    assert_eq!(hr.get(&NotificationKind::ContractEnding), None);
    // Probation in 5 days is within 10.
    assert_eq!(hr.get(&NotificationKind::ProbationEnding), Some(&1));
}

#[tokio::test]
async fn switched_off_kinds_are_not_scanned() {
    let w = world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) \
         VALUES ($1, 'alerts.disabled_kinds', 'string_list', '[\"DOCUMENT_EXPIRING\", \"APPROVAL_PENDING_LONG\"]'::jsonb)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(scan(&w, now()).await.alerts, 3);
    assert_eq!(
        kinds(&inbox(&w, &w.hr).await),
        BTreeMap::from([
            (NotificationKind::ContractEnding, 1),
            (NotificationKind::ProbationEnding, 1),
            (NotificationKind::CustodyUnacknowledged, 1),
        ])
    );
}

/// T-0154: the employee is told a week and a day before an item is expected back; once the day has
/// passed, who may take it back is: not the direct manager, who could do nothing about it.
#[tokio::test]
async fn an_expected_custody_return_is_told_before_and_after() {
    let w = world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for (code, expected) in [
        ("DUE-1", "2026-12-17"),
        ("LATE-1", "2026-12-10"),
        ("FAR-1", "2027-03-01"),
    ] {
        sqlx::query(
            "WITH a AS (INSERT INTO custody_assets (tenant_id, asset_code, category, name) \
                        VALUES ($1, $2, 'PHONE', 'Synthetic phone') RETURNING id) \
             INSERT INTO custody_assignments (tenant_id, asset_id, employee_id, assigned_on, condition_out, \
               acknowledged_at, acknowledged_via, expected_return_on) \
             SELECT $1, a.id, e.id, DATE '2026-12-01', 'GOOD', now(), 'EMPLOYEE', $3::date FROM a, employees e \
             WHERE e.tenant_id = $1 AND e.employee_code = 'STAFF'",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(code)
        .bind(expected)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    scan(&w, now()).await;
    let staff = inbox(&w, &w.staff).await;
    let due: Vec<_> = staff
        .iter()
        .filter(|n| n.kind == NotificationKind::CustodyReturnDue)
        .map(|n| {
            (
                n.params.due_date.unwrap().to_string(),
                n.params.threshold_days,
            )
        })
        .collect();
    assert_eq!(due, [("2026-12-17".to_owned(), Some(7))]);
    assert!(!kinds(&staff).contains_key(&NotificationKind::CustodyReturnOverdue));
    for (who, overdue) in [(&w.hr, Some(&1)), (&w.manager, None)] {
        let told = kinds(&inbox(&w, who).await);
        assert_eq!(told.get(&NotificationKind::CustodyReturnOverdue), overdue);
        assert_eq!(told.get(&NotificationKind::CustodyReturnDue), None);
    }
    assert_eq!(scan(&w, now()).await.created, 0);
    // The day before: a second reminder.
    scan(&w, now() + TimeDelta::days(4)).await;
    let staff = kinds(&inbox(&w, &w.staff).await);
    assert_eq!(staff.get(&NotificationKind::CustodyReturnDue), Some(&2));
}

/// T-0150: three days after his salary was recorded as paid, the employee who said nothing is reminded, once.
#[tokio::test]
async fn an_unanswered_salary_payment_is_reminded_once() {
    let w = world().await;
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    for statement in [
        "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
         SELECT tenant_id, legal_entity_id, DATE '2026-11-01', DATE '2026-11-30' FROM employees \
         WHERE tenant_id = $1 AND employee_code = 'STAFF'",
        "INSERT INTO payroll_payslips (tenant_id, run_id, employee_id, employee_code, days_in_period, employed_days, \
         gross_amount, deduction_amount, net_amount, employer_contribution, lines, facts) \
         SELECT r.tenant_id, r.id, e.id, e.employee_code, 30, 30, 100, 0, 100, 0, '[]', '{}' \
         FROM payroll_runs r JOIN employees e ON e.tenant_id = r.tenant_id \
         WHERE r.tenant_id = $1 AND e.employee_code = 'STAFF'",
        "UPDATE payroll_runs SET status = 'CALCULATED', calculated_at = now() WHERE tenant_id = $1",
        "UPDATE payroll_runs SET status = 'REVIEWED', reviewed_at = now() WHERE tenant_id = $1",
        "UPDATE payroll_runs SET status = 'APPROVED', approved_at = now() WHERE tenant_id = $1",
        "UPDATE payroll_runs SET status = 'LOCKED', locked_at = now() WHERE tenant_id = $1",
        "INSERT INTO payroll_salary_places (tenant_id, run_id, employee_id, amount, state, paid_on, method, reference) \
         SELECT tenant_id, run_id, employee_id, net_amount, 'HANDED_OVER', DATE '2026-12-10', 'BANK_TRANSFER', 'TRX-1' \
         FROM payroll_payslips WHERE tenant_id = $1",
        "INSERT INTO payroll_payment_events (tenant_id, place_id, run_id, employee_id, seq, kind, by_membership_id, at) \
         SELECT s.tenant_id, s.id, s.run_id, s.employee_id, 1, 'RECORDED', e.membership_id, \
           TIMESTAMPTZ '2026-12-10 09:00Z' \
         FROM payroll_salary_places s JOIN employees e ON e.tenant_id = s.tenant_id AND e.employee_code = 'MGR' \
         WHERE s.tenant_id = $1",
    ] {
        sqlx::query(statement)
            .bind(w.tenant.tenant_id.as_uuid())
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    let reminders = async || {
        kinds(&inbox(&w, &w.staff).await)
            .get(&NotificationKind::SalaryReceiptReminder)
            .copied()
    };
    scan(&w, now()).await;
    assert_eq!(reminders().await, None, "two days later");
    scan(&w, now() + TimeDelta::days(1)).await;
    assert_eq!(reminders().await, Some(1));
    scan(&w, now() + TimeDelta::days(2)).await;
    assert_eq!(reminders().await, Some(1), "no third message");
}
