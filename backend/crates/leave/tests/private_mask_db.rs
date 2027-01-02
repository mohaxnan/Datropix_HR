//! T-0247 against a real PostgreSQL (TestDb): a leave of a private type reads as `private` ("Leave") on every read path
//! outside its circle, the employee herself and the holders of `leave.paper.open` with her in scope. Three readers
//! throughout: HER (the employee), HR (`leave.paper.open` company-wide) and her MANAGER (`leave.request.read` and the
//! time rights, TEAM, no `leave.paper.open`). Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{
    AccessControl, Caller, DataScope, DefaultRole, Grants, GrantsFuture, Permission, Principal,
    Registry, RoleAccess,
};
use attendance::roster::RosterFilter;
use attendance::{AbsenceCalendar, Attendance, LeaveMask};
use audit::RequestMeta;
use chrono::{NaiveDate, TimeZone, Utc};
use db::TenantTx;
use db::testing::TestDb;
use kernel::{CivilDate, ErrorCode, FakeClock, PageRequest, TenantContext};
use leave::Leave;
use leave::balances::BalanceAdjustmentInput;
use leave::calendar::LeaveCalendar;
use leave::cancel::{LeaveDays, PayRuns, PayRunsFuture};
use leave::privacy::PrivateLeave;
use leave::requests::{LeaveRequestInput, RequestFilter};
use leave::types::LeaveTypeVersionInput;
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    alerts::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    attendance::PERMISSIONS,
    leave::PERMISSIONS,
]);

/// The default roles without `leave.paper.open`: an HR administrator who may take a leave back, adjust a balance and
/// ask on behalf of an employee, but is outside the circle of the paper. Counts the lookups of `leave.paper.open`.
#[derive(Default)]
struct WithoutPaper {
    paper_lookups: AtomicUsize,
}

impl AccessControl for WithoutPaper {
    fn grants<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        principal: &'a Principal,
        permission: Permission,
    ) -> GrantsFuture<'a> {
        if permission == leave::PAPER_OPEN {
            self.paper_lookups.fetch_add(1, Ordering::Relaxed);
            return Box::pin(async { Ok(Grants::none()) });
        }
        ACCESS.grants(tx, principal, permission)
    }
}

/// The default roles, counting the lookups of `leave.paper.open`.
#[derive(Default)]
struct Counting {
    paper_lookups: AtomicUsize,
}

impl AccessControl for Counting {
    fn grants<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        principal: &'a Principal,
        permission: Permission,
    ) -> GrantsFuture<'a> {
        if permission == leave::PAPER_OPEN {
            self.paper_lookups.fetch_add(1, Ordering::Relaxed);
        }
        ACCESS.grants(tx, principal, permission)
    }
}

struct World {
    db: TestDb,
    tenant: TenantContext,
    leave: Leave,
    attendance: Attendance,
    hr: Principal,
    manager: Principal,
    her: Principal,
    /// `hr_officer` with a TEAM reach and no team: holds `leave.paper.open`, but not with her in scope.
    team_hr: Principal,
    her_employee: Uuid,
    /// Her colleague (same manager), on annual leave.
    colleague: Uuid,
}

/// Payroll with no run yet over the leave's days (the real one is tested in payroll).
struct NoRuns;

impl attendance::PayrollLocks for NoRuns {
    fn locked<'a>(
        &'a self,
        _tx: &'a mut db::TenantTx,
        _legal_entities: &'a [Uuid],
        _from: NaiveDate,
        _to: NaiveDate,
    ) -> attendance::CalendarFuture<'a, bool> {
        Box::pin(async { Ok(false) })
    }
}

/// Nobody has a final settlement (the real ones are tested in eos).
struct NoSettlements;

impl leave::cancel::Settlements for NoSettlements {
    fn sent_to<'a>(
        &'a self,
        _: &'a mut db::TenantTx,
        _: Uuid,
        _: bool,
    ) -> leave::cancel::SettledFuture<'a> {
        Box::pin(async { Ok(None) })
    }
}

impl PayRuns for NoRuns {
    fn with_days_of<'a>(
        &'a self,
        _: &'a mut TenantTx,
        _: LeaveDays<'a>,
        _: bool,
    ) -> PayRunsFuture<'a> {
        Box::pin(async { Ok(Vec::new()) })
    }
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

fn dec(day: u32) -> NaiveDate {
    date(2026, 12, day).as_naive()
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
    let her = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("employee", DataScope::OwnSelf)],
    )
    .await;
    let team_hr = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("hr_officer", DataScope::Team)],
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
    let employee = |code: &'static str, gender: &'static str| {
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', $3, DATE '2019-01-01', $4) RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(gender)
        .bind(entity)
    };
    let manager_employee = employee("MGR", "MALE").fetch_one(&mut *tx).await.unwrap();
    let her_employee = employee("HER", "FEMALE").fetch_one(&mut *tx).await.unwrap();
    let colleague = employee("COL", "MALE").fetch_one(&mut *tx).await.unwrap();
    for (id, membership) in [
        (manager_employee, manager.membership_id),
        (her_employee, her.membership_id),
    ] {
        people::directory::seed_user_link(&mut tx, id, membership)
            .await
            .unwrap();
    }
    sqlx::query("UPDATE employees SET manager_id = $2 WHERE tenant_id = $1 AND id IN ($3, $4)")
        .bind(t)
        .bind(manager_employee)
        .bind(her_employee)
        .bind(colleague)
        .execute(&mut *tx)
        .await
        .unwrap();
    leave::ensure_setup(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    // 2026-12-11 12:00 Riyadh.
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    let leave = Leave::new(db.app_user().clone(), clock.clone())
        .with_pay_runs(Arc::new(NoRuns))
        .with_settlements(Arc::new(NoSettlements));
    let attendance = Attendance::new(db.app_user().clone(), clock, Arc::new(LeaveCalendar));
    World {
        db,
        tenant,
        leave,
        attendance,
        hr,
        manager,
        her,
        team_hr,
        her_employee,
        colleague,
    }
}

/// An APPROVED leave written as an import does (no approval chain): `days` days from `start`.
async fn approved(w: &World, employee: Uuid, code: &str, start: NaiveDate, days: i32) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let id = sqlx::query_scalar(
        "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
         days, pay_breakdown, status, decided_at) \
         SELECT tenant_id, $2, id, code, $4, $4 + $5 - 1, $5, '[]', 'APPROVED', now() \
         FROM leave_types WHERE tenant_id = $1 AND code = $3 ORDER BY effective_from DESC LIMIT 1 RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(code)
    .bind(start)
    .bind(days)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

/// A new version of a type from `from`, the same as the one in force but for `private`.
async fn version(w: &World, code: &str, from: CivilDate, private: bool) {
    let current = leave::types::list(&w.leave, &caller(&w.hr))
        .await
        .unwrap()
        .items
        .into_iter()
        .find(|one| one.code == code)
        .unwrap();
    let input = LeaveTypeVersionInput {
        half_day_allowed: None,
        request_max_past_days: None,
        request_max_future_days: None,
        effective_from: from,
        name_ar: current.name_ar.clone(),
        name_en: current.name_en.clone(),
        enabled: current.enabled,
        balance_rule: current.balance_rule,
        day_count: current.day_count,
        annual_days: current.annual_days,
        annual_days_after: current.annual_days_after,
        threshold_years: current.threshold_years,
        pay_tiers: current.pay_tiers.clone(),
        pay_bp: current.pay_bp,
        min_days: current.min_days,
        max_days: current.max_days,
        once_per_employment: current.once_per_employment,
        min_service_days: current.min_service_days,
        gender: current.gender.clone(),
        paper_after_days: None,
        event_rule: None,
        event_window_days: None,
        self_service: None,
        private: Some(private),
        min_notice_days: None,
        law_ref: None,
        max_days_per_year: None,
        audience: None,
    };
    leave::types::create_version(
        &w.leave,
        &caller(&w.hr),
        &RequestMeta::default(),
        code,
        &input,
    )
    .await
    .unwrap();
}

/// The code `who` sees for a leave of `employee` of type `code`, through the attendance port.
async fn shown(w: &World, who: Caller<'_>, employee: Uuid, code: &str) -> String {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let mask = LeaveCalendar
        .leave_mask(&mut tx, &who, &[(employee, code.to_owned())])
        .await
        .unwrap();
    tx.commit().await.unwrap();
    mask.shown(employee, code).to_owned()
}

/// The rule, on the helper and on the attendance port: her and HR see the type, the manager and a holder of
/// `leave.paper.open` whose reach does not cover her see `private`; a type private in an OLD version only, and a type
/// the company made private, are private; a type that never was private is real for everyone.
#[tokio::test]
async fn the_circle_sees_the_type_and_everyone_else_sees_leave() {
    let w = world().await;
    let e = w.her_employee;
    for (who, expected) in [
        (&w.her, "iddah"),
        (&w.hr, "iddah"),
        (&w.manager, "private"),
        (&w.team_hr, "private"),
    ] {
        assert_eq!(shown(&w, caller(who), e, "iddah").await, expected);
        assert_eq!(
            shown(&w, caller(who), e, "dialysis").await,
            expected.replace("iddah", "dialysis")
        );
        assert_eq!(shown(&w, caller(who), e, "annual").await, "annual");
    }
    // Marriage leave: private from June to September 2026 only. The version in force is not private; the code is.
    version(&w, "marriage", date(2026, 6, 1), true).await;
    version(&w, "marriage", date(2026, 9, 1), false).await;
    // Exam leave: made private by the company (no statutory private type).
    version(&w, "exam", date(2026, 12, 1), true).await;
    for code in ["marriage", "exam"] {
        assert_eq!(
            shown(&w, caller(&w.manager), e, code).await,
            "private",
            "{code}"
        );
        assert_eq!(shown(&w, caller(&w.her), e, code).await, code);
        assert_eq!(shown(&w, caller(&w.hr), e, code).await, code);
    }
    assert_eq!(LeaveMask::PRIVATE, leave::law::codes::PRIVATE);

    // The helper itself, as the leave paths use it.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let mut view = PrivateLeave::load(&mut tx).await.unwrap();
    assert!(view.is_private("iddah_unpaid") && view.is_private("newborn_care"));
    assert!(!view.is_private("sick"));
    let manager = caller(&w.manager);
    assert_eq!(
        view.shown(&mut tx, &manager, e, "iddah_short")
            .await
            .unwrap(),
        "private"
    );
    assert_eq!(
        view.shown(&mut tx, &manager, e, "sick").await.unwrap(),
        "sick"
    );
    assert!(!view.sees_everyone(&mut tx, &manager).await.unwrap());
    tx.commit().await.unwrap();
}

/// No lookup per day or per row: the private codes once per read, `leave.paper.open` once per employee.
#[tokio::test]
async fn the_circle_is_checked_once_per_employee() {
    let w = world().await;
    let counting = Counting::default();
    let manager = Caller {
        principal: w.manager,
        access: &counting,
    };
    // 31 days of leave of her and her colleague, private and not, as a month of a roster has them.
    let mut leaves = Vec::new();
    for _ in 1..=31 {
        leaves.push((w.her_employee, "iddah".to_owned()));
        leaves.push((w.her_employee, "iddah_unpaid".to_owned()));
        leaves.push((w.colleague, "dialysis".to_owned()));
        leaves.push((w.colleague, "annual".to_owned()));
    }
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let mask = PrivateLeave::load(&mut tx)
        .await
        .unwrap()
        .mask(&mut tx, &manager, &leaves)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        counting.paper_lookups.load(Ordering::Relaxed),
        2,
        "one per employee"
    );
    assert_eq!(mask.shown(w.colleague, "annual"), "annual");
    assert_eq!(mask.shown(w.colleague, "dialysis"), "private");
    assert_eq!(mask.shown(w.her_employee, "iddah_unpaid"), "private");
}

/// B1 roster, B7 the attendance of one employee: the manager sees `private`, she and HR the type. The calendar port
/// keeps the real code for payroll (D2), and the unpaid private type is still unpaid.
#[tokio::test]
async fn the_roster_and_the_attendance_of_a_person_mask_the_type() {
    let w = world().await;
    approved(&w, w.her_employee, "iddah_unpaid", dec(1), 5).await;
    approved(&w, w.colleague, "annual", dec(1), 2).await;
    let (from, to) = (date(2026, 12, 1), date(2026, 12, 7));
    let page = PageRequest::new(None, None).unwrap();
    for (who, expected) in [
        (&w.hr, "iddah_unpaid"),
        (&w.manager, "private"),
        (&w.team_hr, "private"),
    ] {
        let roster = attendance::roster::get(
            &w.attendance,
            &caller(who),
            from,
            to,
            &RosterFilter::default(),
            false,
            &page,
        )
        .await;
        if *who == w.team_hr {
            // No team: he reads nobody's roster, so nobody's leave.
            assert!(roster.map_or(true, |roster| roster.items.is_empty()));
            continue;
        }
        let roster = roster.unwrap();
        let hers = roster
            .items
            .iter()
            .find(|row| row.employee_id == w.her_employee)
            .unwrap();
        let codes: Vec<Option<&str>> = hers
            .days
            .iter()
            .map(|day| day.leave_type_code.as_deref())
            .collect();
        assert_eq!(codes[..5], [Some(expected); 5], "roster for {who:?}");
        assert_eq!(codes[5], None);
        let his = roster
            .items
            .iter()
            .find(|row| row.employee_id == w.colleague)
            .unwrap();
        assert_eq!(his.days[0].leave_type_code.as_deref(), Some("annual"));

        let days = attendance::report::employee_days(
            &w.attendance,
            &caller(who),
            w.her_employee,
            from,
            to,
        )
        .await
        .unwrap();
        assert_eq!(
            days.days[0].leave_type_code.as_deref(),
            Some(expected),
            "attendance for {who:?}"
        );
        assert_eq!(days.totals.leave_days, 5);
    }
    // C: she sees her own days with the type.
    let mine =
        attendance::report::employee_days(&w.attendance, &caller(&w.her), w.her_employee, from, to)
            .await
            .unwrap();
    assert_eq!(
        mine.days[0].leave_type_code.as_deref(),
        Some("iddah_unpaid")
    );
    let schedule = attendance::roster::my_schedule(&w.attendance, &caller(&w.her), from, to)
        .await
        .unwrap();
    assert_eq!(
        schedule.days[0].leave_type_code.as_deref(),
        Some("iddah_unpaid")
    );
    // D2: what payroll and the confirmed sheet read keeps the real type, and it is unpaid.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let spans = LeaveCalendar
        .approved_leave(&mut tx, &[w.her_employee], dec(1), dec(7))
        .await
        .unwrap();
    let unpaid = leave::payroll::unpaid_type_codes(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(spans[0].leave_type_code, "iddah_unpaid");
    assert!(unpaid.iter().any(|code| code == "iddah_unpaid"));
}

/// B10 balances, B11 the cancellation preview and answer, B13 the answers of an adjustment and of a request on
/// behalf, A1 the list: the rights to do these are not the circle of the type.
#[tokio::test]
async fn balances_and_cancellation_follow_the_circle() {
    let w = world().await;
    let meta = RequestMeta::default();
    // Annual leave made private by the company: a type with a balance.
    version(&w, "annual", date(2026, 12, 1), true).await;
    let codes = |items: &[leave::balances::LeaveBalance]| {
        items
            .iter()
            .map(|b| b.leave_type_code.clone())
            .collect::<Vec<_>>()
    };
    for who in [&w.her, &w.hr] {
        let list = leave::balances::get(&w.leave, &caller(who), w.her_employee, None)
            .await
            .unwrap();
        assert!(codes(&list.items).contains(&"annual".to_owned()));
    }
    let list = leave::balances::get(&w.leave, &caller(&w.manager), w.her_employee, None)
        .await
        .unwrap();
    assert!(
        !codes(&list.items)
            .iter()
            .any(|code| code == "annual" || code == "private"),
        "no row of a private type: {:?}",
        codes(&list.items)
    );
    assert!(codes(&list.items).contains(&"sick".to_owned()));

    let without_paper = WithoutPaper::default();
    let hr_outside = Caller {
        principal: w.hr,
        access: &without_paper,
    };
    // B13: an adjustment of the private balance answers `private` to an HR administrator outside the circle.
    let adjusted = leave::balances::adjust(
        &w.leave,
        &hr_outside,
        &meta,
        w.her_employee,
        &BalanceAdjustmentInput {
            leave_type_code: "annual".into(),
            days_x100: 100,
        },
    )
    .await
    .unwrap();
    assert_eq!(adjusted.leave_type_code, "private");
    let adjusted = leave::balances::adjust(
        &w.leave,
        &caller(&w.hr),
        &meta,
        w.her_employee,
        &BalanceAdjustmentInput {
            leave_type_code: "annual".into(),
            days_x100: -100,
        },
    )
    .await
    .unwrap();
    assert_eq!(adjusted.leave_type_code, "annual");

    // B13 (T-0248 s592-6): HR outside the circle may not ask for Iddah on her behalf at all; HR inside it may.
    let death = date(2026, 12, 1);
    let iddah = iddah_input(&w, death);
    let error = leave::requests::submit(&w.leave, &hr_outside, &meta, &iddah)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let requested = leave::requests::submit(&w.leave, &caller(&w.hr), &meta, &iddah)
        .await
        .unwrap();
    assert_eq!(requested.leave_type_code, "iddah");
    // A1: the list stays masked for the manager.
    let listed = leave::requests::list(
        &w.leave,
        &caller(&w.manager),
        &RequestFilter {
            employee_id: Some(w.her_employee),
            status: None,
        },
        &PageRequest::new(None, None).unwrap(),
    )
    .await
    .unwrap();
    assert!(
        listed
            .items
            .iter()
            .all(|request| request.leave_type_code == "private")
    );

    // B11: dialysis taken back by HR outside the circle: the preview and the answer say `private`.
    let taken = approved(&w, w.her_employee, "dialysis", dec(20), 1).await;
    let preview = leave::cancel::preview(&w.leave, &hr_outside, taken)
        .await
        .unwrap();
    assert_eq!(preview.leave_type_code, "private");
    let preview = leave::cancel::preview(&w.leave, &caller(&w.hr), taken)
        .await
        .unwrap();
    assert_eq!(preview.leave_type_code, "dialysis");
    let cancelled = leave::cancel::cancel(
        &w.leave,
        &hr_outside,
        &meta,
        taken,
        &leave::cancel::CancelLeaveInput {
            reason: "Synthetic reason for taking it back".into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(cancelled.leave_type_code, "private");
    // The audit log keeps the real type (D3).
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let logged: String = sqlx::query_scalar(
        "SELECT after_data ->> 'leave_type_code' FROM audit_events WHERE tenant_id = $1 AND entity_id = $2 \
         AND action = 'leave.request.cancel_approved'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(taken)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(logged, "dialysis");
    // D5: the notice to her carries the first day, never the type.
    let admin = w.db.admin_pool().await;
    let notices: Vec<(String, serde_json::Value)> = sqlx::query_as(
        "SELECT kind, params FROM notifications WHERE tenant_id = $1 AND entity_id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(taken)
    .fetch_all(&admin)
    .await
    .unwrap();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].0, "LEAVE_CANCELLED");
    let params = notices[0].1.to_string();
    assert!(
        !params.contains("dialysis") && !params.contains("leave_type"),
        "{params}"
    );
}

/// Iddah for her from the day of the death, 130 days.
fn iddah_input(w: &World, death: CivilDate) -> LeaveRequestInput {
    LeaveRequestInput {
        day_part: None,
        outside_window_reason: None,
        employee_id: Some(w.her_employee),
        leave_type_code: "iddah".into(),
        start_date: death,
        end_date: CivilDate::from_naive(death.as_naive() + chrono::Duration::days(129)),
        note: Some("synthetic private reason".into()),
        paper_file_ids: Vec::new(),
        event_date: Some(death),
    }
}

/// T-0248 s592-6: a role that may ask on behalf of an employee but is outside the circle of her paper (no
/// `leave.paper.open`) gets one and the same 403 for a private type, whether or not the leave it would follow exists;
/// so it cannot learn of her Iddah or her newborn's care from NO_PREVIOUS_LEAVE. The circle still gets the real rule.
#[tokio::test]
async fn a_private_type_on_behalf_needs_the_circle_and_tells_nothing() {
    let w = world().await;
    let meta = RequestMeta::default();
    let without_paper = WithoutPaper::default();
    let outside = Caller {
        principal: w.hr,
        access: &without_paper,
    };
    let death = date(2026, 12, 1);
    let after_iddah = CivilDate::from_naive(death.as_naive() + chrono::Duration::days(130));
    let follow_up = |code: &str, start: CivilDate, event: CivilDate| LeaveRequestInput {
        day_part: None,
        outside_window_reason: None,
        employee_id: Some(w.her_employee),
        leave_type_code: code.into(),
        start_date: start,
        end_date: start,
        note: None,
        paper_file_ids: Vec::new(),
        event_date: Some(event),
    };
    let unpaid = follow_up("iddah_unpaid", after_iddah, death);
    let error = leave::requests::submit(&w.leave, &caller(&w.hr), &meta, &unpaid)
        .await
        .unwrap_err();
    assert_eq!(
        error
            .details
            .iter()
            .map(|d| (d.field.as_str(), d.code.as_str()))
            .collect::<Vec<_>>(),
        [("event_date", "NO_PREVIOUS_LEAVE")]
    );
    let before = leave::requests::submit(&w.leave, &outside, &meta, &unpaid)
        .await
        .unwrap_err();
    leave::requests::submit(&w.leave, &caller(&w.hr), &meta, &iddah_input(&w, death))
        .await
        .unwrap();
    let after = leave::requests::submit(&w.leave, &outside, &meta, &unpaid)
        .await
        .unwrap_err();
    assert_eq!(before.code, ErrorCode::Forbidden);
    assert_eq!(before, after, "the same answer with and without her Iddah");
    let birth = date(2026, 11, 1);
    let care = follow_up("newborn_care_unpaid", date(2026, 12, 20), birth);
    let error = leave::requests::submit(&w.leave, &outside, &meta, &care)
        .await
        .unwrap_err();
    assert_eq!(error, before);
}

/// T-0188's operator check `ops/builtin_request_facts.sql`.
const FACT_CHECK: &str = include_str!("../../../bins/api/ops/builtin_request_facts.sql");

/// T-0248 s592-5: the approval request of a private leave carries `leave_type_code` = `private` (its approvers see
/// "Leave"), and the operator's fact check reads it so: the request is not listed as DIFFERENT_FACTS.
#[tokio::test]
async fn the_fact_check_reads_a_private_request_as_its_approvers_see_it() {
    use sqlx::Row;
    let w = world().await;
    let requested = leave::requests::submit(
        &w.leave,
        &caller(&w.hr),
        &RequestMeta::default(),
        &iddah_input(&w, date(2026, 12, 1)),
    )
    .await
    .unwrap();
    let approval = requested.approval_request_id.unwrap();
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    sqlx::query("SET TRANSACTION READ ONLY")
        .execute(&mut *tx)
        .await
        .unwrap();
    let fact: String = sqlx::query_scalar(
        "SELECT facts ->> 'leave_type_code' FROM approval_requests WHERE tenant_id = $1 AND id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(approval)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let listed: Vec<Uuid> = sqlx::query(FACT_CHECK)
        .fetch_all(&mut *tx)
        .await
        .unwrap()
        .iter()
        .map(|row| row.get("request_id"))
        .collect();
    tx.commit().await.unwrap();
    assert_eq!(fact, "private");
    assert!(!listed.contains(&approval), "listed: {listed:?}");
}

/// Another company's HR, with `leave.paper.open` company-wide, never reads this company's private leave: the helper
/// runs in his own company's transaction, where her leave and she do not exist.
#[tokio::test]
async fn another_company_never_sees_the_type() {
    let w = world().await;
    let request = approved(&w, w.her_employee, "iddah", dec(1), 5).await;
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let other_hr = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::HrAdmin,
    )
    .await;
    let theirs = caller(&other_hr);
    let error = leave::requests::get(&w.leave, &theirs, request)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let mut tx = w.db.app_user().begin_tenant(&other).await.unwrap();
    leave::ensure_setup(&mut tx).await.unwrap();
    let rows = leave::absences::overlapping_for(&mut tx, &theirs, None, dec(1), dec(31))
        .await
        .unwrap();
    assert!(rows.is_empty());
    let mut view = PrivateLeave::load(&mut tx).await.unwrap();
    assert!(
        !view.sees(&mut tx, &theirs, w.her_employee).await.unwrap(),
        "an employee of another company is never in the circle"
    );
    tx.commit().await.unwrap();
    // A permission check in the wrong company's transaction is a bug, never an answer.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let error = PrivateLeave::load(&mut tx)
        .await
        .unwrap()
        .sees_everyone(&mut tx, &theirs)
        .await
        .unwrap_err();
    tx.commit().await.unwrap();
    assert_eq!(error.code, ErrorCode::Internal);
}
