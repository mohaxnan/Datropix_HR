//! T-0252 S1 against a real PostgreSQL (TestDb): the company's annual entitlements, the dated entitlement per
//! employee, the legal floor (21 / 30 days, Art. 109), the upgrade by service for an audience, the recalculate action
//! with its preview, the balance that follows, permissions and tenant isolation. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use approvals::audience::Audience;
use audit::RequestMeta;
use chrono::{NaiveDate, TimeZone, Utc};
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, FakeClock};
use leave::Leave;
use leave::cancel::{LeaveDays, LeavePayRun, LeavePayRunStatus, PayRuns, PayRunsFuture};
use leave::entitlements::{
    EmployeeEntitlementInput, EntitlementSource, LeaveEntitlementInput,
    LeaveEntitlementRecalculationInput, LeaveEntitlementUpgrade,
};
use leave::law::{self, HeldEntitlement, RateSchedule};
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    alerts::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    leave::PERMISSIONS,
]);

struct World {
    db: TestDb,
    leave: Leave,
    hr: Principal,
    staff: Principal,
    /// Hired 2015-01-01 (almost 12 years on the clock's day).
    senior_employee: Uuid,
    /// Hired 2019-01-01, linked to `staff` (almost 8 years).
    staff_employee: Uuid,
    /// Hired 2026-11-01.
    newbie_employee: Uuid,
}

/// The clock's day: 2026-12-11 (Riyadh).
fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 11).unwrap()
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

fn field_codes(error: &AppError) -> Vec<(String, String)> {
    error
        .details
        .iter()
        .map(|d| (d.field.clone(), d.code.clone()))
        .collect()
}

/// Payroll with every month up to the day given LOCKED (one run from the first day asked); none without a day.
struct LockedThrough(Option<NaiveDate>);

impl attendance::PayrollLocks for LockedThrough {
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

impl PayRuns for LockedThrough {
    fn with_days_of<'a>(
        &'a self,
        _: &'a mut db::TenantTx,
        days: LeaveDays<'a>,
        _: bool,
    ) -> PayRunsFuture<'a> {
        let runs = match self.0 {
            Some(end) if days.from <= end => vec![LeavePayRun {
                run_id: Uuid::nil(),
                legal_entity_id: days.legal_entities[0],
                period_start: CivilDate::from_naive(days.from),
                period_end: CivilDate::from_naive(end),
                status: LeavePayRunStatus::Locked,
            }],
            _ => Vec::new(),
        };
        Box::pin(async move { Ok(runs) })
    }
}

fn locked_through(w: &World, end: NaiveDate) -> Leave {
    w.leave
        .clone()
        .with_pay_runs(Arc::new(LockedThrough(Some(end))))
}

fn entitlement(name: &str, days: i32) -> LeaveEntitlementInput {
    LeaveEntitlementInput {
        name_ar: format!("استحقاق {days}"),
        name_en: name.into(),
        days_per_year: days,
        upgrade: None,
        is_default: false,
        active: true,
    }
}

async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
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
    let mut ids = Vec::new();
    for (code, hire) in [
        ("SENIOR", "2015-01-01"),
        ("STAFF", "2019-01-01"),
        ("NEW", "2026-11-01"),
    ] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', $3::date, $4) RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(hire)
        .bind(entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        ids.push(id);
    }
    people::directory::seed_user_link(&mut tx, ids[1], staff.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // 2026-12-11 12:00 Riyadh.
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    World {
        leave: Leave::new(db.app_user().clone(), clock)
            .with_pay_runs(Arc::new(LockedThrough(None))),
        db,
        hr,
        staff,
        senior_employee: ids[0],
        staff_employee: ids[1],
        newbie_employee: ids[2],
    }
}

async fn annual_entitled(w: &World, employee: Uuid, as_of: CivilDate) -> i64 {
    let list = leave::balances::get(&w.leave, &caller(&w.hr), employee, Some(as_of))
        .await
        .unwrap();
    list.items
        .iter()
        .find(|one| one.leave_type_code == "annual")
        .unwrap()
        .entitled_x100
}

#[tokio::test]
async fn the_list_never_goes_below_the_law_and_keeps_one_default() {
    let w = world().await;
    let hr = caller(&w.hr);
    let meta = RequestMeta::default();

    // Below 21 days, and an upgrade from the fifth year on below 30, are refused.
    let error = leave::entitlements::create(&w.leave, &hr, &meta, &entitlement("Twenty", 20))
        .await
        .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("days_per_year".into(), "BELOW_STATUTORY_MINIMUM".into())]
    );
    let mut low_upgrade = entitlement("Low upgrade", 21);
    low_upgrade.upgrade = Some(LeaveEntitlementUpgrade {
        after_years: 5,
        days_per_year: 28,
        audience: None,
    });
    let error = leave::entitlements::create(&w.leave, &hr, &meta, &low_upgrade)
        .await
        .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [(
            "upgrade.days_per_year".into(),
            "BELOW_STATUTORY_MINIMUM".into()
        )]
    );
    let mut inactive_default = entitlement("Off", 30);
    inactive_default.is_default = true;
    inactive_default.active = false;
    let error = leave::entitlements::create(&w.leave, &hr, &meta, &inactive_default)
        .await
        .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("is_default".into(), "INACTIVE".into())]
    );

    // One default: the second takes it from the first.
    let mut first = entitlement("Standard", 21);
    first.is_default = true;
    let first = leave::entitlements::create(&w.leave, &hr, &meta, &first)
        .await
        .unwrap();
    assert!(first.is_default);
    let mut second = entitlement("Generous", 26);
    second.is_default = true;
    let second = leave::entitlements::create(&w.leave, &hr, &meta, &second)
        .await
        .unwrap();
    let list = leave::entitlements::list(&w.leave, &hr).await.unwrap();
    let defaults: Vec<Uuid> = list
        .items
        .iter()
        .filter(|one| one.is_default)
        .map(|one| one.id)
        .collect();
    assert_eq!(defaults, [second.id]);
    assert_eq!(list.items[0].days_per_year, 21, "ordered by days a year");

    // A change is audited with the old and the new value.
    let mut renamed = entitlement("Standard plus", 22);
    renamed.is_default = false;
    let changed = leave::entitlements::update(&w.leave, &hr, &meta, first.id, &renamed)
        .await
        .unwrap();
    assert_eq!(changed.days_per_year, 22);
    let admin = w.db.admin_pool().await;
    let audit: (serde_json::Value, serde_json::Value) = sqlx::query_as(
        "SELECT before_data, after_data FROM audit_events WHERE action = 'leave.entitlement.update' AND entity_id = $1",
    )
    .bind(first.id)
    .fetch_one(&admin)
    .await
    .unwrap();
    assert_eq!(audit.0["days_per_year"], 21);
    assert_eq!(audit.1["days_per_year"], 22);
    let unknown = leave::entitlements::update(&w.leave, &hr, &meta, Uuid::now_v7(), &renamed)
        .await
        .unwrap_err();
    assert_eq!(unknown.code, ErrorCode::NotFound);

    // Only `leave.type.manage` sees and changes the list.
    let staff = caller(&w.staff);
    let refused = leave::entitlements::list(&w.leave, &staff)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    let refused = leave::entitlements::create(&w.leave, &staff, &meta, &entitlement("Mine", 40))
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    w.db.drop_database().await;
}

#[tokio::test]
async fn an_assigned_entitlement_changes_the_balance_from_its_date_and_never_undercuts_the_law() {
    let w = world().await;
    let hr = caller(&w.hr);
    let meta = RequestMeta::default();
    let as_of = date(2026, 12, 11);
    let before = annual_entitled(&w, w.newbie_employee, as_of).await;
    let generous = leave::entitlements::create(&w.leave, &hr, &meta, &entitlement("Generous", 26))
        .await
        .unwrap();

    // The newcomer: 26 days a year from his hire date.
    let list = leave::entitlements::assign(
        &w.leave,
        &hr,
        &meta,
        w.newbie_employee,
        &EmployeeEntitlementInput {
            entitlement_id: generous.id,
            effective_from: date(2026, 11, 1),
        },
    )
    .await
    .unwrap();
    assert_eq!(list.days_per_year_today, Some(26));
    let current = list.current.unwrap();
    assert_eq!(current.entitlement_id, generous.id);
    assert_eq!(current.source, EntitlementSource::Assigned);
    let hire = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
    let expected = RateSchedule::of_entitlements(
        hire,
        law::annual_floor(),
        &[HeldEntitlement {
            from: hire,
            days_per_year: 26,
            upgrade: None,
        }],
    )
    .accrued_x100(hire, today());
    assert_eq!(expected, (today() - hire).num_days() * 2600 / 365);
    assert_eq!(
        annual_entitled(&w, w.newbie_employee, as_of).await,
        expected
    );
    assert!(expected > before);

    // 26 days for someone with almost 8 years is below the law's 30: refused, nothing written.
    let error = leave::entitlements::assign(
        &w.leave,
        &hr,
        &meta,
        w.staff_employee,
        &EmployeeEntitlementInput {
            entitlement_id: generous.id,
            effective_from: date(2026, 12, 1),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("entitlement_id".into(), "BELOW_STATUTORY_MINIMUM".into())]
    );
    // Before the hire date: refused.
    let error = leave::entitlements::assign(
        &w.leave,
        &hr,
        &meta,
        w.newbie_employee,
        &EmployeeEntitlementInput {
            entitlement_id: generous.id,
            effective_from: date(2026, 10, 1),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("effective_from".into(), "BEFORE_HIRE_DATE".into())]
    );
    // 35 days for the same person from 2026-12-01: his days before that date stay as they were.
    let thirty_five = leave::entitlements::create(&w.leave, &hr, &meta, &entitlement("Senior", 35))
        .await
        .unwrap();
    let staff_before = annual_entitled(&w, w.staff_employee, date(2026, 12, 1)).await;
    leave::entitlements::assign(
        &w.leave,
        &hr,
        &meta,
        w.staff_employee,
        &EmployeeEntitlementInput {
            entitlement_id: thirty_five.id,
            effective_from: date(2026, 12, 1),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        annual_entitled(&w, w.staff_employee, date(2026, 12, 1)).await,
        staff_before
    );
    let ten_days = NaiveDate::from_ymd_opt(2026, 12, 11).unwrap()
        - NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
    let staff_hire = NaiveDate::from_ymd_opt(2019, 1, 1).unwrap();
    let five_years = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
    let expected = ((five_years - staff_hire).num_days() * 2100
        + (NaiveDate::from_ymd_opt(2026, 12, 1).unwrap() - five_years).num_days() * 3000
        + ten_days.num_days() * 3500)
        / 365;
    assert_eq!(annual_entitled(&w, w.staff_employee, as_of).await, expected);

    // The employee reads his own entitlement; a switched-off entitlement is not assigned any more.
    let own = leave::entitlements::of_employee(&w.leave, &caller(&w.staff), w.staff_employee)
        .await
        .unwrap();
    assert_eq!(own.days_per_year_today, Some(35));
    assert_eq!(own.items.len(), 1);
    let mut off = entitlement("Generous", 26);
    off.active = false;
    leave::entitlements::update(&w.leave, &hr, &meta, generous.id, &off)
        .await
        .unwrap();
    let error = leave::entitlements::assign(
        &w.leave,
        &hr,
        &meta,
        w.newbie_employee,
        &EmployeeEntitlementInput {
            entitlement_id: generous.id,
            effective_from: date(2026, 12, 1),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("entitlement_id".into(), "INACTIVE".into())]
    );
    // Someone else's entitlement is out of an employee's reach.
    let refused = leave::entitlements::of_employee(&w.leave, &caller(&w.staff), w.senior_employee)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    w.db.drop_database().await;
}

#[tokio::test]
async fn recalculation_previews_then_writes_one_history_line_per_change() {
    let w = world().await;
    let hr = caller(&w.hr);
    let meta = RequestMeta::default();
    // The default: 21 days, upgraded to 35 after one year for everyone but the senior and the newcomer.
    let mut standard = entitlement("Standard", 21);
    standard.is_default = true;
    standard.upgrade = Some(LeaveEntitlementUpgrade {
        after_years: 1,
        days_per_year: 35,
        audience: Some(Audience {
            exclude: vec![w.senior_employee, w.newbie_employee],
            ..Audience::default()
        }),
    });
    let standard = leave::entitlements::create(&w.leave, &hr, &meta, &standard)
        .await
        .unwrap();
    let everyone = LeaveEntitlementRecalculationInput {
        employee_id: None,
        effective_from: Some(date(2026, 12, 1)),
        as_of: Some(date(2026, 12, 31)),
    };

    let preview = leave::entitlements::preview(&w.leave, &hr, &everyone)
        .await
        .unwrap();
    assert!(!preview.written);
    // The senior gets no upgrade: 21 days at almost 12 years is below the law.
    assert_eq!(preview.refused.len(), 1);
    assert_eq!(preview.refused[0].employee_id, w.senior_employee);
    assert_eq!(preview.refused[0].code, "BELOW_STATUTORY_MINIMUM");
    assert_eq!(preview.changes.len(), 2);
    let staff = preview
        .changes
        .iter()
        .find(|one| one.employee_id == w.staff_employee)
        .unwrap();
    assert_eq!(staff.before, None);
    assert_eq!(staff.after.entitlement_id, standard.id);
    assert_eq!(staff.after.upgrade_days, Some(35));
    // 30 (the law) → 35 for the 30 days from 2026-12-01 to 2026-12-31 (no service-year end in between).
    let hire = NaiveDate::from_ymd_opt(2019, 1, 1).unwrap();
    let end = NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
    let law_only = RateSchedule::of_accrual(hire, law::annual_floor()).accrued_x100(hire, end);
    let upgraded = RateSchedule::of_entitlements(
        hire,
        law::annual_floor(),
        &[HeldEntitlement {
            from: NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
            days_per_year: 21,
            upgrade: Some((1, 35)),
        }],
    )
    .accrued_x100(hire, end);
    assert_eq!(
        staff.available_after_x100 - staff.available_before_x100,
        upgraded - law_only
    );
    assert!(upgraded > law_only);
    let newbie = preview
        .changes
        .iter()
        .find(|one| one.employee_id == w.newbie_employee)
        .unwrap();
    assert_eq!(newbie.after.upgrade_days, None);
    assert_eq!(newbie.available_after_x100, newbie.available_before_x100);
    let admin = w.db.admin_pool().await;
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM leave_employee_entitlements")
        .fetch_one(&admin)
        .await
        .unwrap();
    assert_eq!(rows, 0, "a preview writes nothing");

    let written = leave::entitlements::recalculate(&w.leave, &hr, &meta, &everyone)
        .await
        .unwrap();
    assert!(written.written);
    assert_eq!(written.changes, preview.changes);
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT employee_id, source FROM leave_employee_entitlements ORDER BY employee_id",
    )
    .fetch_all(&admin)
    .await
    .unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|(_, source)| source == "RECALCULATED"));
    let audits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE action = 'leave.entitlement.recalculate'",
    )
    .fetch_one(&admin)
    .await
    .unwrap();
    assert_eq!(audits, 2);
    let staff_list = leave::entitlements::of_employee(&w.leave, &hr, w.staff_employee)
        .await
        .unwrap();
    assert_eq!(staff_list.days_per_year_today, Some(35));
    assert_eq!(
        staff_list.current.unwrap().source,
        EntitlementSource::Recalculated
    );

    // Again: nothing to change.
    let again = leave::entitlements::preview(&w.leave, &hr, &everyone)
        .await
        .unwrap();
    assert!(again.changes.is_empty());
    assert_eq!(again.unchanged_count, 2);

    // One employee needs the right on him; everyone needs it over the whole company.
    let refused = leave::entitlements::preview(
        &w.leave,
        &caller(&w.staff),
        &LeaveEntitlementRecalculationInput {
            employee_id: Some(w.staff_employee),
            ..LeaveEntitlementRecalculationInput::default()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    let refused = leave::entitlements::recalculate(&w.leave, &caller(&w.staff), &meta, &everyone)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    w.db.drop_database().await;
}

#[tokio::test]
async fn paid_months_own_records_and_ended_employees_are_not_changed() {
    let w = world().await;
    let hr = caller(&w.hr);
    let meta = RequestMeta::default();
    let generous = leave::entitlements::create(&w.leave, &hr, &meta, &entitlement("Generous", 26))
        .await
        .unwrap();
    let assign_from = |day: CivilDate| EmployeeEntitlementInput {
        entitlement_id: generous.id,
        effective_from: day,
    };

    // q651-2: November 2026 is paid and locked. A recalculation from a paid day starts the day after the locked run.
    let mut standard = entitlement("Standard", 21);
    standard.is_default = true;
    leave::entitlements::create(&w.leave, &hr, &meta, &standard)
        .await
        .unwrap();
    let paid = locked_through(&w, NaiveDate::from_ymd_opt(2026, 11, 30).unwrap());
    let preview = leave::entitlements::preview(
        &paid,
        &hr,
        &LeaveEntitlementRecalculationInput {
            employee_id: None,
            effective_from: Some(date(2026, 10, 1)),
            as_of: Some(date(2026, 12, 31)),
        },
    )
    .await
    .unwrap();
    assert!(!preview.changes.is_empty());
    assert!(
        preview
            .changes
            .iter()
            .all(|one| one.effective_from == date(2026, 12, 1)),
        "{:?}",
        preview.changes
    );

    // An assignment from a day in it is refused, nothing written.
    let error = leave::entitlements::assign(
        &paid,
        &hr,
        &meta,
        w.newbie_employee,
        &assign_from(date(2026, 11, 1)),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(
        field_codes(&error),
        [("effective_from".into(), "PAYROLL_LOCKED".into())]
    );
    // From the first open day it is taken.
    let list = leave::entitlements::assign(
        &paid,
        &hr,
        &meta,
        w.newbie_employee,
        &assign_from(date(2026, 12, 1)),
    )
    .await
    .unwrap();
    assert_eq!(list.items.len(), 1);
    // q651-6: an HR administrator linked to an employee never assigns or recalculates his own entitlement.
    let mut tx = w.db.app_user().begin_tenant(&w.hr.tenant).await.unwrap();
    people::directory::seed_user_link(&mut tx, w.senior_employee, w.hr.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let thirty_five = leave::entitlements::create(&w.leave, &hr, &meta, &entitlement("Senior", 35))
        .await
        .unwrap();
    let error = leave::entitlements::assign(
        &w.leave,
        &hr,
        &meta,
        w.senior_employee,
        &EmployeeEntitlementInput {
            entitlement_id: thirty_five.id,
            effective_from: date(2026, 12, 1),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("employee_id".into(), "OWN_ENTITLEMENT".into())]
    );
    let error = leave::entitlements::recalculate(
        &w.leave,
        &hr,
        &meta,
        &LeaveEntitlementRecalculationInput {
            employee_id: Some(w.senior_employee),
            ..LeaveEntitlementRecalculationInput::default()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("employee_id".into(), "OWN_ENTITLEMENT".into())]
    );
    let everyone = leave::entitlements::recalculate(
        &w.leave,
        &hr,
        &meta,
        &LeaveEntitlementRecalculationInput::default(),
    )
    .await
    .unwrap();
    assert!(
        everyone
            .refused
            .iter()
            .any(|one| one.employee_id == w.senior_employee && one.code == "OWN_ENTITLEMENT")
    );
    assert!(
        everyone
            .changes
            .iter()
            .all(|one| one.employee_id != w.senior_employee)
    );

    // An employee who is no longer active is not changed.
    let admin = w.db.admin_pool().await;
    sqlx::query(
        "UPDATE employees SET status = 'INACTIVE', end_date = DATE '2026-12-05' WHERE id = $1",
    )
    .bind(w.staff_employee)
    .execute(&admin)
    .await
    .unwrap();
    let error = leave::entitlements::assign(
        &w.leave,
        &hr,
        &meta,
        w.staff_employee,
        &EmployeeEntitlementInput {
            entitlement_id: thirty_five.id,
            effective_from: date(2026, 12, 1),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(
        field_codes(&error),
        [("employee_id".into(), "EMPLOYEE_INACTIVE".into())]
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn an_employee_whose_type_version_gives_more_keeps_it() {
    let w = world().await;
    let hr = caller(&w.hr);
    let meta = RequestMeta::default();
    // The company's annual type gives 30 days from day one.
    let mut tx = w.db.app_user().begin_tenant(&w.hr.tenant).await.unwrap();
    leave::ensure_setup(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    let admin = w.db.admin_pool().await;
    sqlx::query("UPDATE leave_types SET annual_days = 30, annual_days_after = 30 WHERE tenant_id = $1 AND code = 'annual'")
        .bind(w.hr.tenant.tenant_id.as_uuid())
        .execute(&admin)
        .await
        .unwrap();
    // The default: 21 days, 30 from the fifth year on (the law).
    let mut standard = entitlement("Standard", 21);
    standard.is_default = true;
    standard.upgrade = Some(LeaveEntitlementUpgrade {
        after_years: 5,
        days_per_year: 30,
        audience: None,
    });
    leave::entitlements::create(&w.leave, &hr, &meta, &standard)
        .await
        .unwrap();
    let as_of = date(2026, 12, 31);
    let newbie_before = annual_entitled(&w, w.newbie_employee, as_of).await;

    let written = leave::entitlements::recalculate(
        &w.leave,
        &hr,
        &meta,
        &LeaveEntitlementRecalculationInput {
            employee_id: None,
            effective_from: Some(date(2026, 12, 1)),
            as_of: Some(as_of),
        },
    )
    .await
    .unwrap();
    // The newcomer would drop from 30 to 21: he keeps the type version, nothing written for him.
    assert!(
        written
            .refused
            .iter()
            .any(|one| one.employee_id == w.newbie_employee && one.code == "KEEPS_HIGHER_RATE"),
        "{written:?}"
    );
    assert!(
        written
            .changes
            .iter()
            .all(|one| one.employee_id != w.newbie_employee)
    );
    assert_eq!(
        annual_entitled(&w, w.newbie_employee, as_of).await,
        newbie_before
    );
    // Past five years the default gives 30 too: never less, so it is written.
    assert!(
        written
            .changes
            .iter()
            .any(|one| one.employee_id == w.staff_employee)
    );
    assert!(
        written
            .refused
            .iter()
            .all(|one| one.employee_id == w.newbie_employee)
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn entitlements_stay_inside_their_company() {
    let w = world().await;
    let meta = RequestMeta::default();
    let mine =
        leave::entitlements::create(&w.leave, &caller(&w.hr), &meta, &entitlement("Mine", 26))
            .await
            .unwrap();
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let other_hr = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::HrAdmin,
    )
    .await;
    let theirs = leave::entitlements::list(&w.leave, &caller(&other_hr))
        .await
        .unwrap();
    assert!(theirs.items.is_empty());
    let error = leave::entitlements::update(
        &w.leave,
        &caller(&other_hr),
        &meta,
        mine.id,
        &entitlement("Taken", 30),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    // Their employee cannot be given our entitlement, and ours is unknown to them.
    let mut tx = w.db.app_user().begin_tenant(&other).await.unwrap();
    let t = *other.tenant_id.as_uuid();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Other') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let employee: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, 'OTHER', 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2026-01-01', $2) \
         RETURNING id",
    )
    .bind(t)
    .bind(entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let error = leave::entitlements::assign(
        &w.leave,
        &caller(&other_hr),
        &meta,
        employee,
        &EmployeeEntitlementInput {
            entitlement_id: mine.id,
            effective_from: date(2026, 6, 1),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(
        field_codes(&error),
        [("entitlement_id".into(), "NOT_FOUND".into())]
    );
    // Our employee is unknown to their HR.
    let error = leave::entitlements::of_employee(&w.leave, &caller(&other_hr), w.staff_employee)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    w.db.drop_database().await;
}
