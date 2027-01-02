//! T-0119 Today board against a real PostgreSQL (TestDb): live sections per scope (company-wide HR,
//! a manager's team, an employee without the permission), the birthdays opt-in, the daily alert
//! run (idempotent, stale and lower-bucket replacement), per-user read / dismiss and tenant
//! isolation. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use chrono::{DateTime, TimeZone, Utc};
use db::testing::TestDb;
use kernel::{CivilDate, ErrorCode, FakeClock, PageRequest, TenantContext};
use people::documents::DocumentType;
use today::Today;
use today::alerts::{AlertFilter, AlertKind};
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    leave::PERMISSIONS,
    today::PERMISSIONS,
]);

struct World {
    db: TestDb,
    tenant: TenantContext,
    today: Today,
    hr: Principal,
    manager: Principal,
    staff: Principal,
    staff_employee: Uuid,
    newbie_employee: Uuid,
    iqama: Uuid,
}

fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

fn date(y: i32, m: u32, d: u32) -> CivilDate {
    CivilDate::from_ymd(y, m, d).unwrap()
}

/// 2026-12-11 12:00 Riyadh (a Friday; the Saudi week is 6–12 December).
fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap()
}

async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let manager = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("manager", DataScope::Team)],
    )
    .await;
    let staff = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("employee", DataScope::OwnSelf)],
    )
    .await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let t = *tenant.tenant_id.as_uuid();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let employee = |code: &'static str, hire: &'static str, birth: Option<&'static str>| {
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, birth_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', $3::date, $4::date, $5) \
             RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(hire)
        .bind(birth)
        .bind(entity)
    };
    let manager_employee = employee("MGR", "2015-01-01", None)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let staff_employee = employee("STAFF", "2019-01-01", Some("1990-12-08"))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let newbie_employee = employee("NEW", "2026-12-07", None)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    for (id, membership) in [
        (manager_employee, manager.membership_id),
        (staff_employee, staff.membership_id),
    ] {
        people::directory::seed_user_link(&mut tx, id, membership)
            .await
            .unwrap();
    }
    sqlx::query("UPDATE employees SET manager_id = $2 WHERE tenant_id = $1 AND id = $3")
        .bind(t)
        .bind(manager_employee)
        .bind(staff_employee)
        .execute(&mut *tx)
        .await
        .unwrap();
    let document = |employee: Uuid, kind: &'static str, expiry: &'static str| {
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO identity_documents (tenant_id, employee_id, document_type, expiry_date) \
             VALUES ($1, $2, $3, $4::date) RETURNING id",
        )
        .bind(t)
        .bind(employee)
        .bind(kind)
        .bind(expiry)
    };
    // 25 days → bucket 30; expired 10 days ago → bucket 0; 141 days → no alert.
    let iqama = document(staff_employee, "IQAMA", "2027-01-05")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    document(newbie_employee, "PASSPORT", "2026-12-01")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    document(manager_employee, "PASSPORT", "2027-05-01")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    // A fixed-term contract ending in 66 days (bucket 90); probation ending in 9 days (bucket 30).
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, end_date, probation_end_date, \
         weekly_hours, basic_salary) VALUES \
         ($1, $2, 'FIXED', DATE '2025-01-01', DATE '2027-02-15', NULL, 48, 800000), \
         ($1, $3, 'INDEFINITE', DATE '2026-12-07', NULL, DATE '2026-12-20', 48, 600000)",
    )
    .bind(t)
    .bind(staff_employee)
    .bind(newbie_employee)
    .execute(&mut *tx)
    .await
    .unwrap();
    // Approved leave of the staff member over today.
    sqlx::query(
        "WITH ty AS (INSERT INTO leave_types (tenant_id, code, effective_from, name_ar, name_en, balance_rule, day_count) \
                     VALUES ($1, 'annual', DATE '2005-01-01', 'سنوية', 'Annual', 'NONE', 'CALENDAR') RETURNING id, code) \
         INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
           days, pay_breakdown, status, decided_at) \
         SELECT $1, $2, ty.id, ty.code, DATE '2026-12-10', DATE '2026-12-14', 5, '[]', 'APPROVED', now() FROM ty",
    )
    .bind(t)
    .bind(staff_employee)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let today = Today::new(db.app_user().clone(), Arc::new(FakeClock::new(now())));
    World {
        db,
        tenant,
        today,
        hr,
        manager,
        staff,
        staff_employee,
        newbie_employee,
        iqama,
    }
}

async fn generate(w: &World, at: DateTime<Utc>) -> today::generate::Generated {
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    let generated = today::generate::generate(&mut tx, at).await.unwrap();
    tx.commit().await.unwrap();
    generated
}

async fn alerts(w: &World, who: &Principal, unread_only: bool) -> Vec<today::alerts::Alert> {
    today::alerts::list(
        &w.today,
        &caller(who),
        AlertFilter { unread_only },
        &PageRequest::new(None, None).unwrap(),
    )
    .await
    .unwrap()
    .items
}

#[tokio::test]
async fn the_board_shows_each_reader_his_scope() {
    let w = world().await;

    // An employee holds no `today.board.read`.
    let denied = today::board::summary(&w.today, &caller(&w.staff))
        .await
        .unwrap_err();
    assert_eq!(denied.code, ErrorCode::Forbidden);

    // HR: the whole company.
    let summary = today::board::summary(&w.today, &caller(&w.hr))
        .await
        .unwrap();
    assert_eq!(
        (summary.as_of, summary.week_start, summary.week_end),
        (date(2026, 12, 11), date(2026, 12, 6), date(2026, 12, 12))
    );
    let documents = &summary.documents;
    assert_eq!(
        (
            documents.expired,
            documents.within_30_days,
            documents.within_60_days,
            documents.within_90_days
        ),
        (1, 1, 1, 1)
    );
    assert_eq!(documents.by_type.len(), 2);
    assert!(
        documents
            .by_type
            .iter()
            .any(|t| t.document_type == DocumentType::Iqama && t.count == 1)
    );
    assert_eq!(
        (
            summary.contracts_ending_90_days,
            summary.probation_ending_30_days
        ),
        (1, 1)
    );
    assert_eq!(
        (
            summary.approvals.pending_for_me,
            summary.approvals.overdue_for_me
        ),
        (0, 0)
    );
    assert_eq!((summary.on_leave_today, summary.on_leave_this_week), (1, 1));
    assert_eq!(summary.new_hires_this_week, 1);
    // Birthdays are opt-in.
    assert_eq!(summary.birthdays_this_week, None);
    assert_eq!((summary.unread_alerts, summary.headcount), (0, 3));

    // The first use registered the company's daily alert schedule.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    assert!(
        jobs::schedule_exists(&mut tx, &today::generate::SCHEDULE)
            .await
            .unwrap()
    );
    // Enable birthdays (company setting).
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) \
         VALUES ($1, 'today.show_birthdays', 'boolean', 'true')",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let summary = today::board::summary(&w.today, &caller(&w.hr))
        .await
        .unwrap();
    assert_eq!(summary.birthdays_this_week, Some(1));
    let events = today::board::people_events(&w.today, &caller(&w.hr))
        .await
        .unwrap();
    assert!(events.birthdays_enabled);
    assert_eq!(events.birthdays[0].date, date(2026, 12, 8));
    assert_eq!(events.birthdays[0].employee.id, w.staff_employee);
    assert_eq!(events.new_hires[0].employee.id, w.newbie_employee);

    // Lists.
    let documents = today::board::documents(&w.today, &caller(&w.hr), Some(30), None)
        .await
        .unwrap();
    assert_eq!(documents.items.len(), 2);
    assert_eq!(documents.items[0].days_left, -10);
    let iqamas = today::board::documents(&w.today, &caller(&w.hr), None, Some(DocumentType::Iqama))
        .await
        .unwrap();
    assert_eq!(iqamas.items.len(), 1);
    assert!(
        today::board::documents(&w.today, &caller(&w.hr), Some(0), None)
            .await
            .is_err()
    );
    let contracts = today::board::contracts(&w.today, &caller(&w.hr), None)
        .await
        .unwrap();
    assert_eq!(contracts.items.len(), 2);
    assert_eq!(contracts.items[0].days_left, 9);
    let absences = today::board::absences(&w.today, &caller(&w.hr))
        .await
        .unwrap();
    assert_eq!((absences.today.len(), absences.this_week.len()), (1, 1));
    assert_eq!(absences.today[0].employee.id, w.staff_employee);
    let headcount = today::board::headcount(&w.today, &caller(&w.hr))
        .await
        .unwrap();
    assert_eq!(headcount.total, 3);
    assert_eq!(headcount.by_legal_entity[0].name_en, "Synthetic");
    assert_eq!(headcount.by_org_unit[0].org_unit_id, None);

    // The manager sees his team only (the staff member reports to him; the new hire does not).
    let team = today::board::summary(&w.today, &caller(&w.manager))
        .await
        .unwrap();
    assert_eq!(team.headcount, 1);
    assert_eq!(
        (team.documents.expired, team.documents.within_30_days),
        (0, 1)
    );
    assert_eq!(
        (team.contracts_ending_90_days, team.probation_ending_30_days),
        (1, 0)
    );
    assert_eq!(team.new_hires_this_week, 0);
    assert_eq!(team.on_leave_today, 1);
}

#[tokio::test]
async fn the_daily_run_writes_alerts_once_and_each_user_reads_his_own() {
    let w = world().await;

    let first = generate(&w, now()).await;
    assert_eq!((first.current, first.created, first.removed), (4, 4, 0));
    let again = generate(&w, now()).await;
    assert_eq!((again.created, again.removed), (0, 0));

    // HR sees all four, soonest due first; the manager only his team's two.
    let all = alerts(&w, &w.hr, false).await;
    let kinds: Vec<(AlertKind, i32)> = all.iter().map(|a| (a.kind, a.threshold_days)).collect();
    assert_eq!(
        kinds,
        [
            (AlertKind::DocumentExpiring, 0),
            (AlertKind::ProbationEnding, 30),
            (AlertKind::DocumentExpiring, 30),
            (AlertKind::ContractEnding, 90),
        ]
    );
    assert_eq!(all[0].detail_code.as_deref(), Some("PASSPORT"));
    assert_eq!(all[0].days_left, -10);
    assert!(all.iter().all(|a| !a.read && a.employee.is_some()));
    let team = alerts(&w, &w.manager, false).await;
    assert_eq!(team.len(), 2);
    let iqama_alert = team.iter().find(|a| a.subject_id == w.iqama).unwrap().id;
    let contract_alert = team
        .iter()
        .find(|a| a.kind == AlertKind::ContractEnding)
        .unwrap()
        .id;

    // Read and dismiss are per user.
    today::alerts::mark_read(&w.today, &caller(&w.manager), iqama_alert)
        .await
        .unwrap();
    today::alerts::mark_read(&w.today, &caller(&w.manager), iqama_alert)
        .await
        .unwrap();
    today::alerts::dismiss(&w.today, &caller(&w.manager), contract_alert)
        .await
        .unwrap();
    let team = alerts(&w, &w.manager, false).await;
    assert_eq!(team.len(), 1);
    assert!(team[0].read);
    assert!(alerts(&w, &w.manager, true).await.is_empty());
    assert_eq!(alerts(&w, &w.hr, true).await.len(), 4);
    // T-0140 (UAT L8): the board's unread number is the bell's (notifications), not the alert rows.
    let summary = today::board::summary(&w.today, &caller(&w.hr))
        .await
        .unwrap();
    assert_eq!(summary.unread_alerts, 0);
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    today::notify::scan(&mut tx, &[], now()).await.unwrap();
    let bell = alerts::inbox::unread_of(&mut tx, w.hr.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let summary = today::board::summary(&w.today, &caller(&w.hr))
        .await
        .unwrap();
    assert_eq!(summary.unread_alerts, bell);

    // An alert outside the manager's scope is refused; an unknown one is not found; an employee
    // may not even ask.
    let outside = all[0].id;
    let error = today::alerts::mark_read(&w.today, &caller(&w.manager), outside)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let error = today::alerts::mark_read(&w.today, &caller(&w.manager), Uuid::now_v7())
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = today::alerts::dismiss(&w.today, &caller(&w.staff), outside)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);

    // Another company cannot see or touch the alerts.
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let other_hr = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::HrAdmin,
    )
    .await;
    assert!(alerts(&w, &other_hr, false).await.is_empty());
    let error = today::alerts::mark_read(&w.today, &caller(&other_hr), outside)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);

    // The iqama is renewed: its alert is removed with the manager's receipt.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE identity_documents SET expiry_date = DATE '2029-01-05' WHERE tenant_id = $1 AND id = $2")
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(w.iqama)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let renewed = generate(&w, now()).await;
    assert_eq!(
        (renewed.current, renewed.created, renewed.removed),
        (3, 0, 1)
    );
    assert!(alerts(&w, &w.manager, false).await.is_empty());

    // Weeks later the contract reaches the 30-day bucket: the 90-day alert the manager dismissed
    // is replaced by a new one he sees again.
    let later = Utc.with_ymd_and_hms(2027, 1, 20, 9, 0, 0).unwrap();
    generate(&w, later).await;
    let team = alerts(&w, &w.manager, false).await;
    assert_eq!(team.len(), 1);
    assert_eq!(
        (team[0].kind, team[0].threshold_days),
        (AlertKind::ContractEnding, 30)
    );
    assert!(!team[0].read);
}
