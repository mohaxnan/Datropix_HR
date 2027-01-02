//! T-0210: the first page of one person's file on a real PostgreSQL (TestDb, RLS, real roles): the
//! parts of somebody at work and of somebody on leave, parts closed by a missing right that tell
//! nothing, a part that fails alone, another company. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{
    AccessControl, Caller, DataScope, DefaultRole, Grants, GrantsFuture, Permission, Principal,
    Registry, RoleAccess,
};
use attendance::now::PresenceStatus;
use audit::RequestMeta;
use chrono::{DateTime, TimeZone, Utc};
use db::TenantTx;
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, FakeClock};
use leave::Leave;
use leave::requests::LeaveRequestInput;
use people::overview::{EndingKind, FileGap};
use today::Today;
use today::person::{
    EmployeeOverview, OverviewPartState, OverviewTask, OverviewTaskState, PersonTasks,
    PersonTasksFuture, overview,
};
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    alerts::PERMISSIONS,
    people::PERMISSIONS,
    leave::PERMISSIONS,
    attendance::PERMISSIONS,
    today::PERMISSIONS,
]);

/// The right to the file and to nothing beside it.
struct FileOnly;

impl AccessControl for FileOnly {
    fn grants<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _principal: &'a Principal,
        permission: Permission,
    ) -> GrantsFuture<'a> {
        let allowed = permission == people::EMPLOYEE_READ;
        Box::pin(async move {
            Ok(if allowed {
                Grants::new([DataScope::All])
            } else {
                Grants::none()
            })
        })
    }
}

/// One open task for everybody.
struct OneTask;

impl PersonTasks for OneTask {
    fn open_about<'a>(
        &'a self,
        _caller: Caller<'a>,
        _employee_id: Uuid,
        _limit: u32,
    ) -> PersonTasksFuture<'a> {
        Box::pin(async {
            let task = OverviewTask {
                id: Uuid::now_v7(),
                number: "TSK-2026-000001".into(),
                title: "Synthetic task".into(),
                title_key: None,
                state: OverviewTaskState::Open,
                due_on: None,
                overdue_days: None,
                assignee: None,
            };
            Ok((vec![task], false))
        })
    }
}

/// Tasks that answer with an error.
struct BadTasks(fn() -> AppError);

impl PersonTasks for BadTasks {
    fn open_about<'a>(
        &'a self,
        _caller: Caller<'a>,
        _employee_id: Uuid,
        _limit: u32,
    ) -> PersonTasksFuture<'a> {
        let error = (self.0)();
        Box::pin(async move { Err(error) })
    }
}

struct World {
    db: TestDb,
    today: Today,
    tenant: kernel::TenantContext,
    hr: Principal,
    manager: Principal,
    manager_employee: Uuid,
    staff: Uuid,
}

/// Sunday 2026-12-13, 12:00 in Riyadh: a work day of the default pattern (08:00 to 17:00).
fn noon() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 13, 9, 0, 0).unwrap()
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
    let t = *tenant.tenant_id.as_uuid();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let unit: Uuid = sqlx::query_scalar(
        "INSERT INTO org_units (tenant_id, name_ar, name_en) VALUES ($1, 'المستودع', 'Warehouse') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let employee = |code: &'static str, unit: Option<Uuid>, manager: Option<Uuid>| {
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id, org_unit_id, manager_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'EGY', 'MALE', DATE '2019-01-01', $3, $4, $5) \
             RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(entity)
        .bind(unit)
        .bind(manager)
    };
    let manager_employee = employee("MGR", None, None)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let staff = employee("STAFF", Some(unit), Some(manager_employee))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    people::directory::seed_user_link(&mut tx, manager_employee, manager.membership_id)
        .await
        .unwrap();
    // The old iqama ended and was renewed: only the new one counts. The passport has ended.
    sqlx::query(
        "INSERT INTO identity_documents (tenant_id, employee_id, document_type, expiry_date) VALUES \
         ($1, $2, 'IQAMA', DATE '2026-01-05'), ($1, $2, 'IQAMA', DATE '2027-01-05'), \
         ($1, $2, 'PASSPORT', DATE '2026-12-03')",
    )
    .bind(t)
    .bind(staff)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, end_date, probation_end_date, \
         weekly_hours, basic_salary) VALUES \
         ($1, $2, 'FIXED', DATE '2025-01-01', DATE '2026-12-31', DATE '2025-03-01', 48, 800000)",
    )
    .bind(t)
    .bind(staff)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source) \
         VALUES ($1, $2, TIMESTAMPTZ '2026-12-13 08:02+03', 'IN', 'IMPORT')",
    )
    .bind(t)
    .bind(staff)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let today = Today::new(db.app_user().clone(), Arc::new(FakeClock::new(noon())));
    World {
        db,
        today,
        tenant,
        hr,
        manager,
        manager_employee,
        staff,
    }
}

impl World {
    /// HR asks for leave of the employee; it waits for his direct manager.
    async fn request_leave(&self) -> Uuid {
        let module = Leave::new(self.db.app_user().clone(), Arc::new(FakeClock::new(noon())))
            .with_settlements(Arc::new(leave::demo::NoSettlements));
        leave::requests::submit(
            &module,
            &caller(&self.hr),
            &RequestMeta::default(),
            &LeaveRequestInput {
                day_part: None,
                outside_window_reason: None,
                employee_id: Some(self.staff),
                leave_type_code: "annual".into(),
                start_date: date(2026, 12, 20),
                end_date: date(2026, 12, 22),
                note: None,
                paper_file_ids: Vec::new(),
                event_date: None,
            },
        )
        .await
        .unwrap()
        .id
    }

    async fn page(&self, employee_id: Uuid) -> EmployeeOverview {
        overview(&self.today, &caller(&self.hr), employee_id, &OneTask)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn the_page_joins_what_hr_may_read_of_one_person() {
    let w = world().await;
    let leave_request = w.request_leave().await;
    let page = w.page(w.staff).await;

    assert_eq!(page.as_of, date(2026, 12, 13));
    assert_eq!(page.employee.employee_code, "STAFF");
    assert_eq!(page.job.legal_entity.name_en, "Synthetic");
    assert_eq!(page.job.org_unit.unwrap().name_en, "Warehouse");
    assert_eq!(page.job.position, None);
    assert_eq!(page.job.manager.unwrap().id, w.manager_employee);
    assert_eq!(
        page.job.contract.unwrap().end_date,
        Some(date(2026, 12, 31))
    );

    assert_eq!(page.today.status, Some(PresenceStatus::AtWork));
    assert_eq!(page.today.attendance.state, OverviewPartState::Open);
    assert!(page.today.attendance.check_in.is_some());
    assert_eq!(page.today.attendance.check_out, None);
    assert!(page.today.attendance.shift_end.is_some());
    assert_eq!(page.today.leave.state, OverviewPartState::Open);
    assert_eq!(
        (page.today.leave.current, page.today.leave.next),
        (None, None)
    );

    // Nationality EGY without a number; contract and unit are there; nobody uses work locations.
    assert_eq!(
        page.missing.items,
        [
            FileGap::IqamaNumber,
            FileGap::Iban,
            FileGap::Mobile,
            FileGap::BirthDate,
            FileGap::Position,
            FileGap::EmergencyContact,
            FileGap::NationalAddress,
        ]
    );
    assert_eq!(page.missing.personal, OverviewPartState::Open);

    let ending: Vec<(EndingKind, i32)> = page
        .ending
        .items
        .iter()
        .map(|item| (item.kind, item.days_left))
        .collect();
    assert_eq!(
        ending,
        [
            (EndingKind::IdentityDocument, -10),
            (EndingKind::ContractEnd, 18),
            (EndingKind::IdentityDocument, 23),
        ]
    );

    assert_eq!(page.requests.items.len(), 1);
    let request = &page.requests.items[0];
    assert_eq!(request.request_type_code, "leave");
    assert_eq!(request.waits_for.as_ref().unwrap().id, w.manager_employee);
    assert!(!request.returned && !request.overdue && !page.requests.more);
    assert_ne!(request.id, leave_request, "the approval request is named");
    assert_eq!(page.tasks.items.len(), 1);

    // The manager has no punch and the day is not over; nobody is above him.
    let page = w.page(w.manager_employee).await;
    assert_eq!(page.today.status, Some(PresenceStatus::NotCheckedIn));
    assert!(page.missing.items.contains(&FileGap::Manager));
    assert!(page.missing.items.contains(&FileGap::Contract));
    assert!(page.requests.items.is_empty() && page.ending.items.is_empty());
}

#[tokio::test]
async fn leave_comes_before_the_check_in() {
    let w = world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    leave::ensure_setup(&mut tx).await.unwrap();
    let t = *w.tenant.tenant_id.as_uuid();
    sqlx::query(
        "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
           days, pay_breakdown, status, decided_at) \
         SELECT $1, $2, ty.id, ty.code, d.starts, d.starts + 1, 2, '[]', 'APPROVED', now() \
         FROM (SELECT id, code FROM leave_types WHERE tenant_id = $1 AND code = 'annual' \
               ORDER BY effective_from DESC LIMIT 1) ty, \
              unnest(ARRAY[DATE '2026-12-12', DATE '2027-01-10']) AS d (starts)",
    )
    .bind(t)
    .bind(w.staff)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let page = w.page(w.staff).await;
    assert_eq!(page.today.status, Some(PresenceStatus::OnLeave));
    let (current, next) = (page.today.leave.current, page.today.leave.next);
    assert_eq!(current.unwrap().end_date, date(2026, 12, 13));
    assert_eq!(next.unwrap().start_date, date(2027, 1, 10));
}

#[tokio::test]
async fn a_closed_part_says_so_and_tells_nothing() {
    let w = world().await;
    w.request_leave().await;
    let file_only = Caller {
        principal: w.hr,
        access: &FileOnly,
    };
    let refused = BadTasks(|| access::AccessDenied.into());
    let page = overview(&w.today, &file_only, w.staff, &refused)
        .await
        .unwrap();
    let closed = OverviewPartState::Closed;

    assert_eq!(page.today.status, None);
    let attendance = page.today.attendance;
    assert_eq!(attendance.state, closed);
    assert_eq!((attendance.check_in, attendance.shift_end), (None, None));
    assert_eq!(page.today.leave.state, closed);
    assert_eq!(page.missing.personal, closed);
    assert!(!page.missing.items.contains(&FileGap::EmergencyContact));
    assert!(!page.missing.items.contains(&FileGap::NationalAddress));
    assert_eq!(page.requests.state, closed);
    assert!(page.requests.items.is_empty() && !page.requests.more);
    assert_eq!(page.tasks.state, closed);
    assert!(page.tasks.items.is_empty() && !page.tasks.more);
    // The file itself is open: these two belong to it.
    assert_eq!(page.missing.state, OverviewPartState::Open);
    assert_eq!(page.ending.items.len(), 3);
}

#[tokio::test]
async fn a_part_that_fails_leaves_the_rest() {
    let w = world().await;
    let broken = BadTasks(AppError::internal);
    let page = overview(&w.today, &caller(&w.hr), w.staff, &broken)
        .await
        .unwrap();
    assert_eq!(page.tasks.state, OverviewPartState::Failed);
    assert_eq!(page.today.status, Some(PresenceStatus::AtWork));
    assert_eq!(page.requests.state, OverviewPartState::Open);
}

#[tokio::test]
async fn the_page_opens_only_with_the_right_to_the_file_of_this_company() {
    let w = world().await;
    let refused = overview(&w.today, &caller(&w.manager), w.staff, &OneTask)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let other_hr = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::HrAdmin,
    )
    .await;
    let unknown = overview(&w.today, &caller(&other_hr), w.staff, &OneTask)
        .await
        .unwrap_err();
    assert_eq!(unknown.code, ErrorCode::NotFound);
}

/// The roles of HR without `leave.paper.open`: a reader of the file outside the circle of a private leave (T-0247).
struct WithoutPaper;

impl AccessControl for WithoutPaper {
    fn grants<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        principal: &'a Principal,
        permission: Permission,
    ) -> GrantsFuture<'a> {
        if permission == leave::PAPER_OPEN {
            return Box::pin(async { Ok(Grants::none()) });
        }
        ACCESS.grants(tx, principal, permission)
    }
}

/// B12 (T-0247): HR sees the type of a private leave on the first page; a reader of the file outside its circle sees
/// `private` with the dates.
#[tokio::test]
async fn a_private_leave_shows_as_leave_outside_its_circle() {
    let w = world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    leave::ensure_setup(&mut tx).await.unwrap();
    sqlx::query(
        "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
           days, pay_breakdown, status, decided_at) \
         SELECT $1, $2, id, code, DATE '2026-12-13', DATE '2026-12-13', 1, '[]', 'APPROVED', now() \
         FROM leave_types WHERE tenant_id = $1 AND code = 'dialysis' ORDER BY effective_from DESC LIMIT 1",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.staff)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let page = w.page(w.staff).await;
    let current = page.today.leave.current.unwrap();
    assert_eq!(current.leave_type_code, "dialysis");
    let outside = Caller {
        principal: w.hr,
        access: &WithoutPaper,
    };
    let page = overview(&w.today, &outside, w.staff, &OneTask)
        .await
        .unwrap();
    let current = page.today.leave.current.unwrap();
    assert_eq!(
        (current.leave_type_code.as_str(), current.start_date),
        ("private", date(2026, 12, 13))
    );
}
