//! T-0254 S4 against a real PostgreSQL (TestDb): public holidays are date ranges for the whole company or chosen
//! work locations, areas and org units; the leave count and attendance read only the CONFIRMED holidays of the
//! employee; an edit counts the PENDING requests on its days again and lists the APPROVED ones; the one-day rows of
//! before become one-day company ranges; another company never sees or changes them. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use attendance::AbsenceCalendar;
use audit::RequestMeta;
use chrono::{NaiveDate, TimeZone, Utc};
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, TenantContext, TenantId};
use leave::Leave;
use leave::holidays::{Holiday, HolidayEdit, HolidayInput, HolidayScope, HolidayStatus};
use leave::requests::{LeaveRequest, LeaveRequestInput, LeaveStatus};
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
    tenant: TenantContext,
    leave: Leave,
    hr: Principal,
    entity: Uuid,
    manager_employee: Uuid,
    /// Riyadh, in the North area.
    riyadh: Uuid,
    north: Uuid,
    /// Jeddah, in no area.
    jeddah: Uuid,
    /// A sub-unit of `sales`.
    sales_team: Uuid,
    sales: Uuid,
    /// Works in Riyadh, in no org unit.
    in_riyadh: Uuid,
    /// Works in Jeddah, in the sales team.
    in_jeddah: Uuid,
}

fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

/// December 2026: Sunday 20 to Thursday 24 are work days of the default weekend (Friday + Saturday).
fn dec(d: u32) -> CivilDate {
    CivilDate::from_ymd(2026, 12, d).unwrap()
}

fn days(list: &[u32]) -> Option<Vec<CivilDate>> {
    Some(list.iter().map(|d| dec(*d)).collect())
}

fn naive(d: u32) -> NaiveDate {
    dec(d).as_naive()
}

fn annual(employee: Uuid, start: CivilDate, end: CivilDate) -> LeaveRequestInput {
    LeaveRequestInput {
        day_part: None,
        outside_window_reason: None,
        employee_id: Some(employee),
        leave_type_code: "annual".into(),
        start_date: start,
        end_date: end,
        note: None,
        paper_file_ids: Vec::new(),
        event_date: None,
    }
}

fn holiday(code: &str, start: u32, end: u32) -> HolidayInput {
    HolidayInput {
        end_date: Some(dec(end)),
        ..HolidayInput::one_day(dec(start), code, "عطلة", "Synthetic holiday")
    }
}

async fn insert_id(w: &World, sql: &'static str, binds: &[Option<Uuid>]) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let mut query = sqlx::query_scalar(sql).bind(w.tenant.tenant_id.as_uuid());
    for bind in binds {
        query = query.bind(*bind);
    }
    let id: Uuid = query.fetch_one(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    id
}

async fn new_tenant(db: &TestDb) -> (TenantContext, Principal) {
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    (tenant, hr)
}

async fn world() -> World {
    let db = TestDb::create().await;
    let (tenant, hr) = new_tenant(&db).await;
    // 2026-12-11 12:00 Riyadh.
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    let leave = Leave::new(db.app_user().clone(), clock)
        .with_settlements(Arc::new(leave::demo::NoSettlements));
    let mut w = World {
        db,
        tenant,
        leave,
        hr,
        entity: Uuid::nil(),
        manager_employee: Uuid::nil(),
        riyadh: Uuid::nil(),
        north: Uuid::nil(),
        jeddah: Uuid::nil(),
        sales_team: Uuid::nil(),
        sales: Uuid::nil(),
        in_riyadh: Uuid::nil(),
        in_jeddah: Uuid::nil(),
    };
    w.entity = insert_id(
        &w,
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
        &[],
    )
    .await;
    w.north = insert_id(
        &w,
        "INSERT INTO areas (tenant_id, name_ar, name_en, country) VALUES ($1, 'الشمال', 'North', 'SAU') RETURNING id",
        &[],
    )
    .await;
    w.riyadh = insert_id(
        &w,
        "INSERT INTO work_locations (tenant_id, name_ar, name_en, area_id) VALUES ($1, 'الرياض', 'Riyadh', $2) \
         RETURNING id",
        &[Some(w.north)],
    )
    .await;
    w.jeddah = insert_id(
        &w,
        "INSERT INTO work_locations (tenant_id, name_ar, name_en) VALUES ($1, 'جدة', 'Jeddah') RETURNING id",
        &[],
    )
    .await;
    w.sales = insert_id(
        &w,
        "INSERT INTO org_units (tenant_id, name_ar, name_en) VALUES ($1, 'المبيعات', 'Sales') RETURNING id",
        &[],
    )
    .await;
    w.sales_team = insert_id(
        &w,
        "INSERT INTO org_units (tenant_id, name_ar, name_en, parent_id) VALUES ($1, 'فريق', 'Sales team', $2) \
         RETURNING id",
        &[Some(w.sales)],
    )
    .await;
    w.manager_employee = employee(&w, "MGR", None, None, None).await;
    w.in_riyadh = employee(&w, "RUH", Some(w.manager_employee), Some(w.riyadh), None).await;
    w.in_jeddah = employee(
        &w,
        "JED",
        Some(w.manager_employee),
        Some(w.jeddah),
        Some(w.sales_team),
    )
    .await;
    w
}

/// A synthetic employee hired 2019-01-01 (enough annual balance). Written as the table owner: the runtime roles may
/// not write a work location or an org unit in the INSERT.
async fn employee(
    w: &World,
    code: &str,
    manager: Option<Uuid>,
    location: Option<Uuid>,
    unit: Option<Uuid>,
) -> Uuid {
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id, work_location_id, org_unit_id) \
         VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2019-01-01', $3, $4, $5) \
         RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(code)
    .bind(w.entity)
    .bind(location)
    .bind(unit)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE employees SET manager_id = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(id)
        .bind(manager)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn create(w: &World, input: &HolidayInput) -> Holiday {
    leave::holidays::create(&w.leave, &caller(&w.hr), &RequestMeta::default(), input)
        .await
        .unwrap()
}

async fn update(w: &World, id: Uuid, input: &HolidayInput) -> HolidayEdit {
    leave::holidays::update(&w.leave, &caller(&w.hr), &RequestMeta::default(), id, input)
        .await
        .unwrap()
}

async fn preview(w: &World, employee: Uuid) -> i64 {
    leave::requests::day_count_for(
        &w.leave,
        &caller(&w.hr),
        "annual",
        dec(20),
        dec(24),
        None,
        Some(employee),
    )
    .await
    .unwrap()
    .days
}

async fn submit(w: &World, input: &LeaveRequestInput) -> LeaveRequest {
    leave::requests::submit(&w.leave, &caller(&w.hr), &RequestMeta::default(), input)
        .await
        .unwrap()
}

async fn reload(w: &World, request: &LeaveRequest) -> LeaveRequest {
    leave::requests::get(&w.leave, &caller(&w.hr), request.id)
        .await
        .unwrap()
}

fn field_codes(error: &AppError) -> Vec<(String, String)> {
    error
        .details
        .iter()
        .map(|detail| (detail.field.clone(), detail.code.clone()))
        .collect()
}

#[tokio::test]
async fn a_holiday_of_one_location_shortens_the_count_only_there() {
    let w = world().await;
    assert_eq!(
        (
            preview(&w, w.in_riyadh).await,
            preview(&w, w.in_jeddah).await
        ),
        (5, 5)
    );

    // Tuesday 22: Riyadh only.
    let riyadh_day = create(
        &w,
        &HolidayInput {
            work_location_ids: vec![w.riyadh],
            ..holiday("RIYADH_DAY", 22, 22)
        },
    )
    .await;
    assert_eq!(riyadh_day.applies_to, HolidayScope::Chosen);
    assert_eq!(riyadh_day.status, HolidayStatus::Confirmed);
    assert_eq!(
        (
            preview(&w, w.in_riyadh).await,
            preview(&w, w.in_jeddah).await
        ),
        (4, 5)
    );

    // Wednesday 23: the North area (Riyadh is in it). Thursday 24: the sales unit (Jeddah's team is under it).
    create(
        &w,
        &HolidayInput {
            area_ids: vec![w.north],
            ..holiday("NORTH_DAY", 23, 23)
        },
    )
    .await;
    create(
        &w,
        &HolidayInput {
            org_unit_ids: vec![w.sales],
            ..holiday("SALES_DAY", 24, 24)
        },
    )
    .await;
    assert_eq!(
        (
            preview(&w, w.in_riyadh).await,
            preview(&w, w.in_jeddah).await
        ),
        (3, 4)
    );

    // A proposed holiday of the whole company applies to nobody.
    create(
        &w,
        &HolidayInput {
            status: Some(HolidayStatus::Proposed),
            ..holiday("PROPOSED_DAY", 20, 21)
        },
    )
    .await;
    assert_eq!(
        (
            preview(&w, w.in_riyadh).await,
            preview(&w, w.in_jeddah).await
        ),
        (3, 4)
    );

    // The stored request follows the same holidays.
    let request = submit(&w, &annual(w.in_riyadh, dec(20), dec(24))).await;
    assert_eq!(
        (request.days, request.counted_dates),
        (3, days(&[20, 21, 24]))
    );

    // Attendance reads the same, per employee; the company list has none of them.
    let calendar = leave::calendar::LeaveCalendar;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let people = [w.in_riyadh, w.in_jeddah];
    let of = calendar
        .holidays_of(&mut tx, &people, naive(20), naive(26))
        .await
        .unwrap();
    assert!(of.on(w.in_riyadh, naive(22)) && of.on(w.in_riyadh, naive(23)));
    assert!(!of.on(w.in_riyadh, naive(24)) && !of.on(w.in_riyadh, naive(21)));
    assert!(!of.on(w.in_jeddah, naive(22)) && !of.on(w.in_jeddah, naive(23)));
    assert!(of.on(w.in_jeddah, naive(24)));
    let company = calendar
        .holidays(&mut tx, naive(20), naive(26))
        .await
        .unwrap();
    assert!(company.is_empty(), "{company:?}");
    tx.commit().await.unwrap();

    // A place of another kind than asked, or unknown, is refused.
    let error = leave::holidays::create(
        &w.leave,
        &caller(&w.hr),
        &RequestMeta::default(),
        &HolidayInput {
            work_location_ids: vec![w.riyadh, Uuid::now_v7()],
            area_ids: vec![w.riyadh],
            ..holiday("UNKNOWN_PLACE", 27, 27)
        },
    )
    .await
    .unwrap_err();
    assert_eq!(
        field_codes(&error),
        vec![
            ("work_location_ids[1]".to_owned(), "NOT_FOUND".to_owned()),
            ("area_ids[0]".to_owned(), "NOT_FOUND".to_owned()),
        ]
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn editing_a_range_recounts_pending_requests_and_lists_the_approved_ones() {
    let w = world().await;
    let company_day = create(&w, &holiday("COMPANY_DAY", 21, 21)).await;
    let approved = submit(&w, &annual(w.in_riyadh, dec(20), dec(24))).await;
    let pending = submit(&w, &annual(w.in_jeddah, dec(20), dec(24))).await;
    assert_eq!((approved.days, pending.days), (4, 4));
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE leave_requests SET status = 'APPROVED', decided_at = now() WHERE tenant_id = $1 AND id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(approved.id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    // The holiday moves to Tuesday 22 – Wednesday 23.
    let edit = update(&w, company_day.id, &holiday("COMPANY_DAY", 22, 23)).await;
    assert_eq!(
        (edit.holiday.holiday_date, edit.holiday.end_date),
        (dec(22), dec(23))
    );
    let ids = |list: &[leave::holidays::HolidayTouchedLeave]| {
        list.iter()
            .map(|one| (one.request_id, one.status, one.days_before, one.days_after))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        ids(&edit.recounted),
        vec![(pending.id, LeaveStatus::Pending, 4, 3)]
    );
    assert_eq!(
        ids(&edit.approved),
        vec![(approved.id, LeaveStatus::Approved, 4, 3)]
    );
    assert!(edit.pending_without_days.is_empty());
    let pending_now = reload(&w, &pending).await;
    assert_eq!(
        (pending_now.days, pending_now.counted_dates),
        (3, days(&[20, 21, 24]))
    );
    assert_eq!(pending_now.pay_breakdown[0].days, 3);
    let approved_now = reload(&w, &approved).await;
    assert_eq!(
        (approved_now.days, approved_now.counted_dates),
        (4, days(&[20, 22, 23, 24])),
        "an approved request is never changed"
    );
    let admin = w.db.admin_pool().await;
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action = 'leave.request.recount' \
         AND entity_id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(pending.id)
    .fetch_one(&admin)
    .await
    .unwrap();
    assert_eq!(audited, 1);

    // Only Jeddah now: the Jeddah request keeps its count, the Riyadh one is told it would count 5.
    let edit = update(
        &w,
        company_day.id,
        &HolidayInput {
            work_location_ids: vec![w.jeddah],
            ..holiday("COMPANY_DAY", 22, 23)
        },
    )
    .await;
    assert!(edit.recounted.is_empty());
    assert_eq!(
        ids(&edit.approved),
        vec![(approved.id, LeaveStatus::Approved, 4, 5)]
    );

    // A pending request that would count no day is left and told.
    let monday = submit(&w, &annual(w.in_jeddah, dec(27), dec(27))).await;
    let later = create(&w, &holiday("LATER_DAY", 28, 28)).await;
    let edit = update(&w, later.id, &holiday("LATER_DAY", 27, 27)).await;
    assert_eq!(
        ids(&edit.pending_without_days),
        vec![(monday.id, LeaveStatus::Pending, 1, 0)]
    );
    assert_eq!(reload(&w, &monday).await.days, 1);

    // Deleting the first holiday counts the Jeddah request back to 5.
    leave::holidays::delete(
        &w.leave,
        &caller(&w.hr),
        &RequestMeta::default(),
        company_day.id,
    )
    .await
    .unwrap();
    assert_eq!(reload(&w, &pending).await.days, 5);
    assert_eq!(reload(&w, &approved).await.days, 4);
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_one_day_holidays_of_before_become_confirmed_company_ranges() {
    let db = TestDb::create_empty().await;
    let migrator = db.migrator();
    // Everything before T-0254 S4's 0093.
    db::migrations::MIGRATOR.run_to(92, migrator).await.unwrap();
    let t = Uuid::now_v7();
    sqlx::query("INSERT INTO tenants (id, name_ar, name_en) VALUES ($1, 'شركة', 'Synthetic Co')")
        .bind(t)
        .execute(migrator)
        .await
        .unwrap();
    let tenant = TenantContext {
        tenant_id: TenantId::from_uuid(t),
    };
    let mut tx = db::testing::owner_tenant_tx(migrator, &tenant)
        .await
        .unwrap();
    let old: Vec<Uuid> = sqlx::query_scalar(
        "INSERT INTO leave_holidays (tenant_id, holiday_date, code, name_ar, name_en) \
         VALUES ($1, DATE '2026-03-19', 'EID_AL_FITR', 'عيد الفطر', 'Eid al-Fitr'), \
                ($1, DATE '2026-03-20', 'EID_AL_FITR', 'عيد الفطر', 'Eid al-Fitr'), \
                ($1, DATE '2026-09-23', 'NATIONAL_DAY', 'اليوم الوطني', 'National Day') RETURNING id",
    )
    .bind(t)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    db::migrations::MIGRATOR.run(migrator).await.unwrap();

    let mut tx = db::testing::owner_tenant_tx(migrator, &tenant)
        .await
        .unwrap();
    type Row = (Uuid, NaiveDate, NaiveDate, String, String, i32, bool);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, holiday_date, end_date, status, applies_to, \
           cardinality(work_location_ids) + cardinality(area_ids) + cardinality(org_unit_ids), extends_probation \
         FROM leave_holidays WHERE tenant_id = $1 ORDER BY holiday_date",
    )
    .bind(t)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    let ymd = |m, d| NaiveDate::from_ymd_opt(2026, m, d).unwrap();
    let expected: Vec<Row> = [(3, 19), (3, 20), (9, 23)]
        .into_iter()
        .zip(&old)
        .map(|((m, d), id)| {
            let day = ymd(m, d);
            (
                *id,
                day,
                day,
                "CONFIRMED".to_owned(),
                "COMPANY".to_owned(),
                0,
                false,
            )
        })
        .collect();
    assert_eq!(
        rows, expected,
        "every row kept: one day, confirmed, company"
    );
    // The release before writes no end date: the trigger gives it the first day.
    let end: NaiveDate = sqlx::query_scalar(
        "INSERT INTO leave_holidays (tenant_id, holiday_date, code, name_ar, name_en) \
         VALUES ($1, DATE '2026-02-22', 'FOUNDING_DAY', 'يوم التأسيس', 'Founding Day') RETURNING end_date",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(end, ymd(2, 22));
    let official = leave::holidays::official_between(&mut tx, ymd(1, 1), ymd(12, 31))
        .await
        .unwrap();
    assert_eq!(
        official.into_iter().collect::<Vec<_>>(),
        vec![ymd(2, 22), ymd(3, 19), ymd(3, 20), ymd(9, 23)]
    );
    tx.commit().await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn another_company_never_sees_or_changes_a_holiday() {
    let w = world().await;
    let ours = create(
        &w,
        &HolidayInput {
            work_location_ids: vec![w.riyadh],
            ..holiday("RIYADH_DAY", 22, 23)
        },
    )
    .await;
    let (other, other_hr) = new_tenant(&w.db).await;
    let theirs = caller(&other_hr);
    let meta = RequestMeta::default();
    let listed = leave::holidays::list(&w.leave, &theirs, 2026)
        .await
        .unwrap();
    assert!(listed.items.iter().all(|h| h.id != ours.id));
    let error = leave::holidays::update(&w.leave, &theirs, &meta, ours.id, &holiday("TAKEN", 1, 1))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = leave::holidays::delete(&w.leave, &theirs, &meta, ours.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    // Our places are unknown there.
    let error = leave::holidays::create(
        &w.leave,
        &theirs,
        &meta,
        &HolidayInput {
            work_location_ids: vec![w.riyadh],
            ..holiday("BORROWED", 22, 22)
        },
    )
    .await
    .unwrap_err();
    assert_eq!(
        field_codes(&error),
        vec![("work_location_ids[0]".to_owned(), "NOT_FOUND".to_owned())]
    );
    // Their calendar does not know our holiday; ours is unchanged.
    let mut tx = w.db.app_user().begin_tenant(&other).await.unwrap();
    let of = leave::calendar::LeaveCalendar
        .holidays_of(&mut tx, &[w.in_riyadh], naive(22), naive(23))
        .await
        .unwrap();
    assert!(!of.on(w.in_riyadh, naive(22)));
    tx.commit().await.unwrap();
    let still = leave::holidays::list(&w.leave, &caller(&w.hr), 2026)
        .await
        .unwrap()
        .items
        .into_iter()
        .find(|h| h.id == ours.id)
        .unwrap();
    assert_eq!(still, ours);
    w.db.drop_database().await;
}

/// What [`leave::approval_check::BalanceGuard`] says about the APPROVE of `request` (last step or not).
async fn approve_check(w: &World, request: &LeaveRequest, last_step: bool) -> Result<(), AppError> {
    use approvals::DecideGuard;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let attempt = approvals::DecideAttempt {
        request_type_code: leave::APPROVAL_TYPE_CODE,
        module: Some(leave::MODULE),
        entity_ref: Some(request.id),
        decision: approvals::requests::Decision::Approve,
        last_step,
        decider: None,
    };
    let answer = leave::approval_check::BalanceGuard
        .check(&mut tx, attempt)
        .await;
    tx.rollback().await.unwrap();
    answer
}

async fn left_x100(w: &World, request: &LeaveRequest) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let left = leave::approval_check::left_with(&mut tx, request.id)
        .await
        .unwrap()
        .expect("a pending annual request keeps a balance");
    tx.rollback().await.unwrap();
    left
}

/// T-0116 q736-1: a holiday edit gives a PENDING request more days than the balance covers; its last approval is
/// refused, an earlier step and a rejection are not.
#[tokio::test]
async fn the_last_approval_is_refused_when_a_recount_outgrows_the_balance() {
    let w = world().await;
    let company_day = create(&w, &holiday("COMPANY_DAY", 22, 22)).await;
    let pending = submit(&w, &annual(w.in_jeddah, dec(20), dec(24))).await;
    assert_eq!(pending.days, 4);

    // Adjustments leave exactly nothing beyond this request: it still fits. A lower adjustment also lowers the days
    // that lapse at the carry-over cap (hired 2019), so it takes a few steps; each step never goes below zero.
    for _ in 0..30 {
        let left = left_x100(&w, &pending).await;
        if left == 0 {
            break;
        }
        let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO leave_balances (tenant_id, employee_id, leave_type_code, adjustment_x100) \
             VALUES ($1, $2, 'annual', $3) ON CONFLICT (tenant_id, employee_id, leave_type_code) \
             DO UPDATE SET adjustment_x100 = leave_balances.adjustment_x100 + EXCLUDED.adjustment_x100",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(w.in_jeddah)
        .bind(-left)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    assert_eq!(left_x100(&w, &pending).await, 0);
    approve_check(&w, &pending, true).await.unwrap();

    // The holiday moves to the weekend: the request now counts 5 days, one more than the balance holds.
    let edit = update(&w, company_day.id, &holiday("COMPANY_DAY", 25, 25)).await;
    assert_eq!(edit.recounted.len(), 1);
    assert_eq!(reload(&w, &pending).await.days, 5);
    assert!(
        left_x100(&w, &pending).await < 0,
        "one day more than the balance holds"
    );
    let refused = approve_check(&w, &pending, true).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::Conflict);
    assert_eq!(
        field_codes(&refused),
        vec![("request_id".to_owned(), "INSUFFICIENT_BALANCE".to_owned())]
    );
    // The manager's step does not deduct anything; rejecting is always possible.
    approve_check(&w, &pending, false).await.unwrap();
    {
        use approvals::DecideGuard;
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        leave::approval_check::BalanceGuard
            .check(
                &mut tx,
                approvals::DecideAttempt {
                    request_type_code: leave::APPROVAL_TYPE_CODE,
                    module: Some(leave::MODULE),
                    entity_ref: Some(pending.id),
                    decision: approvals::requests::Decision::Reject,
                    last_step: true,
                    decider: None,
                },
            )
            .await
            .unwrap();
        tx.rollback().await.unwrap();
    }
    w.db.drop_database().await;
}
