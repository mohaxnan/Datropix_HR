//! T-0249 S2: the company's areas above its work locations, and the time zone of a location, on
//! PostgreSQL (TestDb, RLS, real roles): defined by HR, a location put under an area, the people
//! of the area found in the employee list, the area manager read as an org role, switched off
//! instead of deleted, read within the reader's reach, invisible to another company; another time
//! zone of somebody's days heard by the attendance sheets (q709-3). Synthetic data only.
//!
//! The seeded company: units company ← sales, and ACTIVE employees hired 2020-01-01
//!   BOSS  in company
//!   A1    in sales
//!   A2    in sales
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Mutex;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::NaiveDate;
use db::TenantTx;
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, PageRequest, TenantContext};
use people::Ctx;
use people::areas::{self, Area, AreaInput};
use people::employee_list::{ColumnValue, EmployeeColumn, EmployeeSort};
use people::employees::{self, EmployeeFilter};
use people::employment_changes::{
    self, EmploymentChangeInput, EmploymentField, EmploymentFieldRequest,
};
use people::service_dates::{DatesFuture, ServiceDates, ServiceDaysChanged};
use people::work_locations::{self, WorkLocation, WorkLocationInput, WorkLocationStatus};
use uuid::Uuid;

const REGISTRY: Registry = Registry::new(&[access::PERMISSIONS, people::PERMISSIONS]);
static ACCESS: RoleAccess = RoleAccess;

struct World {
    db: TestDb,
    tenant: TenantContext,
    hr: Principal,
    sales: Uuid,
    boss: Uuid,
    a1: Uuid,
    a2: Uuid,
}

impl World {
    async fn new() -> World {
        let db = TestDb::create().await;
        let (tenant, hr, entity) = company(&db).await;
        let top = insert_unit(&db, tenant, "Company", None).await;
        let sales = insert_unit(&db, tenant, "Sales", Some(top)).await;
        let boss = insert_employee(&db, tenant, entity, "BOSS", top).await;
        let a1 = insert_employee(&db, tenant, entity, "A1", sales).await;
        let a2 = insert_employee(&db, tenant, entity, "A2", sales).await;
        World {
            db,
            tenant,
            hr,
            sales,
            boss,
            a1,
            a2,
        }
    }

    async fn area(&self, by: Principal, input: &AreaInput) -> Result<Area, AppError> {
        let caller = caller(by);
        areas::create(&ctx(&self.db, &caller), &meta(), input).await
    }

    async fn location(&self, input: &WorkLocationInput) -> Result<WorkLocation, AppError> {
        let caller = caller(self.hr);
        work_locations::create(&ctx(&self.db, &caller), &meta(), input).await
    }

    async fn relocate(
        &self,
        id: Uuid,
        input: &WorkLocationInput,
    ) -> Result<WorkLocation, AppError> {
        let caller = caller(self.hr);
        work_locations::update(
            &ctx(&self.db, &caller),
            &meta(),
            id,
            input,
            &people::service_dates::NothingFollows,
        )
        .await
    }

    /// Puts the employees at a work location (the dated change is tested elsewhere).
    async fn work_at(&self, location: Uuid, employees: &[Uuid]) {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        sqlx::query(
            "UPDATE employees SET work_location_id = $2 WHERE tenant_id = $1 AND id = ANY ($3)",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .bind(location)
        .bind(employees)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// The codes of the employees `filter` finds, in its order.
    async fn codes(&self, filter: &EmployeeFilter) -> Vec<String> {
        let caller = caller(self.hr);
        let page = PageRequest::new(Some(50), None).unwrap();
        employees::list(&ctx(&self.db, &caller), filter, &page)
            .await
            .unwrap()
            .items
            .into_iter()
            .map(|row| row.employee_code)
            .collect()
    }

    async fn manager_for(&self, tenant: TenantContext, employee: Uuid) -> Option<Uuid> {
        let mut tx = self.db.app_user().begin_tenant(&tenant).await.unwrap();
        let manager = areas::manager_for(&mut tx, employee).await.unwrap();
        tx.commit().await.unwrap();
        manager
    }

    async fn audits(&self, action: &str) -> i64 {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action = $2",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .bind(action)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        count
    }

    /// A user whose role reads (and with `write`, also changes) employees only at `scope`.
    async fn narrow(&self, code: &str, scope: DataScope, write: bool) -> Principal {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        let role: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (tenant_id, code, name_ar, name_en) VALUES ($1, $2, $2, $2) RETURNING id",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .bind(code)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let mut permissions = vec![people::EMPLOYEE_READ];
        if write {
            permissions.push(people::EMPLOYEE_WRITE);
        }
        for permission in permissions {
            sqlx::query(
                "INSERT INTO role_permissions (tenant_id, role_id, permission_code, reach) \
                 VALUES ($1, $2, $3, 'ASSIGNED')",
            )
            .bind(self.tenant.tenant_id.as_uuid())
            .bind(role)
            .bind(permission.code())
            .execute(&mut *tx)
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();
        member(
            self.db.migrator(),
            self.db.app_user(),
            self.tenant,
            &[(code, scope)],
        )
        .await
    }
}

fn caller(principal: Principal) -> Caller<'static> {
    Caller {
        principal,
        access: &ACCESS,
    }
}

fn ctx<'a>(db: &'a TestDb, caller: &'a Caller<'a>) -> Ctx<'a> {
    Ctx {
        database: db.app_user(),
        keyring: None,
        caller,
    }
}

fn meta() -> RequestMeta {
    RequestMeta::default()
}

fn area_input(code: &str, country: &str, manager: Option<Uuid>, active: bool) -> AreaInput {
    AreaInput {
        code: Some(code.to_owned()),
        name_ar: format!("منطقة {code}"),
        name_en: format!("Area {code}"),
        country: country.to_owned(),
        manager_employee_id: manager,
        active,
    }
}

/// A location; `area` / `time_zone` None = left out of the request (unchanged).
fn location_input(
    code: &str,
    area: Option<Option<Uuid>>,
    time_zone: Option<Option<&str>>,
) -> WorkLocationInput {
    WorkLocationInput {
        code: Some(code.to_owned()),
        name_ar: format!("موقع {code}"),
        name_en: format!("Site {code}"),
        city: None,
        status: WorkLocationStatus::Active,
        area_id: area,
        time_zone: time_zone.map(|zone| zone.map(str::to_owned)),
    }
}

fn first_problem(error: &AppError) -> (ErrorCode, &str, &str) {
    let detail = error.details.first().expect("a field detail");
    (error.code, detail.field.as_str(), detail.code.as_str())
}

/// A tenant with an HR admin and a legal entity.
async fn company(db: &TestDb) -> (TenantContext, Principal, Uuid) {
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    (tenant, hr, entity)
}

async fn insert_unit(db: &TestDb, tenant: TenantContext, name: &str, parent: Option<Uuid>) -> Uuid {
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let id = sqlx::query_scalar(
        "INSERT INTO org_units (tenant_id, name_ar, name_en, parent_id) VALUES ($1, 'وحدة', $2, $3) RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(name)
    .bind(parent)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

/// An ACTIVE employee hired 2020-01-01 in `unit`.
async fn insert_employee(
    db: &TestDb,
    tenant: TenantContext,
    entity: Uuid,
    code: &str,
    unit: Uuid,
) -> Uuid {
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let id = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id, org_unit_id) \
         VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $3, $4) \
         RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(code)
    .bind(entity)
    .bind(unit)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

#[tokio::test]
async fn hr_puts_locations_under_areas_and_finds_the_people_of_an_area() {
    let w = World::new().await;
    let west = w
        .area(w.hr, &area_input("WEST", "SAU", Some(w.boss), true))
        .await
        .unwrap();
    assert_eq!(west.country, "SAU");
    assert_eq!(west.manager.as_ref().map(|m| m.id), Some(w.boss));
    assert_eq!(
        (west.work_location_count, west.active_employee_count),
        (0, 0)
    );
    let gulf = w
        .area(w.hr, &area_input("GULF", "ARE", None, true))
        .await
        .unwrap();

    // A location under an area, with its own time zone.
    let jeddah = w
        .location(&location_input("JED", Some(Some(west.id)), None))
        .await
        .unwrap();
    assert_eq!(jeddah.area.as_ref().map(|a| a.id), Some(west.id));
    assert_eq!(jeddah.time_zone, None, "none = the company's");
    let dubai = w
        .location(&location_input(
            "DXB",
            Some(Some(gulf.id)),
            Some(Some(" Asia/Dubai ")),
        ))
        .await
        .unwrap();
    assert_eq!(dubai.time_zone.as_deref(), Some("Asia/Dubai"));
    assert_eq!(dubai.area.as_ref().map(|a| a.country.as_str()), Some("ARE"));
    // Left out = unchanged (an older client keeps area and zone); nothing changed = same version.
    let same = w
        .relocate(dubai.id, &location_input("DXB", None, None))
        .await
        .unwrap();
    assert_eq!(same.area.as_ref().map(|a| a.id), Some(gulf.id));
    assert_eq!(same.time_zone.as_deref(), Some("Asia/Dubai"));
    assert_eq!(same.version, dubai.version);
    assert_eq!(w.audits("people.work_location.update").await, 0);
    let moved = w
        .relocate(
            dubai.id,
            &location_input("DXB", Some(Some(west.id)), Some(None)),
        )
        .await
        .unwrap();
    assert_eq!(moved.area.as_ref().map(|a| a.id), Some(west.id));
    assert_eq!(moved.time_zone, None);
    assert_eq!(moved.version, dubai.version + 1);
    assert_eq!(w.audits("people.work_location.update").await, 1);
    w.relocate(
        dubai.id,
        &location_input("DXB", Some(Some(gulf.id)), Some(Some("Asia/Dubai"))),
    )
    .await
    .unwrap();

    // A zone the database does not know, a country that is not one.
    let refused = w
        .location(&location_input("MARS", None, Some(Some("Mars/Olympus"))))
        .await
        .unwrap_err();
    assert_eq!(
        first_problem(&refused),
        (ErrorCode::ValidationFailed, "time_zone", "INVALID_FORMAT")
    );
    let refused = w
        .area(w.hr, &area_input("NOWHERE", "XYZ", None, true))
        .await
        .unwrap_err();
    assert_eq!(
        first_problem(&refused),
        (ErrorCode::ValidationFailed, "country", "INVALID_VALUE")
    );

    // People of an area: column, filter and order of the list.
    w.work_at(jeddah.id, &[w.boss, w.a1]).await;
    w.work_at(dubai.id, &[w.a2]).await;
    let by_area = |area: Uuid| EmployeeFilter {
        area_id: Some(area),
        ..EmployeeFilter::default()
    };
    assert_eq!(w.codes(&by_area(west.id)).await, ["A1", "BOSS"]);
    assert_eq!(w.codes(&by_area(gulf.id)).await, ["A2"]);
    let hr = caller(w.hr);
    let page = employees::list(
        &ctx(&w.db, &hr),
        &by_area(gulf.id),
        &PageRequest::new(Some(50), None).unwrap(),
    )
    .await
    .unwrap();
    let row = &page.items[0];
    assert_eq!(row.area_id, Some(gulf.id));
    assert_eq!(row.area_name_en.as_deref(), Some("Area GULF"));
    assert_eq!(
        EmployeeColumn::Area.value(row),
        ColumnValue::Text("منطقة GULF".to_owned())
    );
    let by_name = EmployeeFilter {
        sort: EmployeeSort::parse("sort", Some("AREA"), true).unwrap(),
        ..EmployeeFilter::default()
    };
    let sorted = w.codes(&by_name).await;
    assert_eq!(sorted.len(), 3);
    assert_eq!(
        sorted[0], "A1",
        "منطقة WEST after منطقة GULF, largest first"
    );

    // Counts, and the area manager as an org role.
    let list = areas::list(&ctx(&w.db, &hr)).await.unwrap();
    assert!(!list.limited);
    let counts: Vec<_> = list
        .items
        .iter()
        .map(|a| {
            (
                a.code.clone().unwrap(),
                a.work_location_count,
                a.active_employee_count,
            )
        })
        .collect();
    assert_eq!(counts, [("GULF".into(), 1, 1), ("WEST".into(), 1, 2)]);
    assert_eq!(w.manager_for(w.tenant, w.a1).await, Some(w.boss));
    assert_eq!(w.manager_for(w.tenant, w.boss).await, Some(w.boss));
    assert_eq!(
        w.manager_for(w.tenant, w.a2).await,
        None,
        "GULF has no manager"
    );
    assert_eq!(w.audits("people.area.create").await, 2);
    w.db.drop_database().await;
}

#[tokio::test]
async fn an_area_in_use_is_switched_off_never_deleted_and_not_offered_again() {
    let w = World::new().await;
    let west = w
        .area(w.hr, &area_input("WEST", "SAU", None, true))
        .await
        .unwrap();
    let site = w
        .location(&location_input("JED", Some(Some(west.id)), None))
        .await
        .unwrap();
    let hr = caller(w.hr);
    let refused = areas::delete(&ctx(&w.db, &hr), &meta(), west.id)
        .await
        .unwrap_err();
    assert_eq!(
        first_problem(&refused),
        (ErrorCode::Conflict, "id", "IN_USE")
    );
    let off = areas::update(
        &ctx(&w.db, &hr),
        &meta(),
        west.id,
        &area_input("WEST", "SAU", None, false),
    )
    .await
    .unwrap();
    assert!(!off.active);
    assert_eq!(w.audits("people.area.update").await, 1);
    // Not offered for a new location; the location that has it keeps it.
    let refused = w
        .location(&location_input("MED", Some(Some(west.id)), None))
        .await
        .unwrap_err();
    assert_eq!(
        first_problem(&refused),
        (ErrorCode::ValidationFailed, "area_id", "INACTIVE")
    );
    let kept = w
        .relocate(site.id, &location_input("JED", Some(Some(west.id)), None))
        .await
        .unwrap();
    assert_eq!(
        kept.area.as_ref().map(|a| (a.id, a.active)),
        Some((west.id, false))
    );
    // Taken off the location, it can go.
    w.relocate(site.id, &location_input("JED", Some(None), None))
        .await
        .unwrap();
    areas::delete(&ctx(&w.db, &hr), &meta(), west.id)
        .await
        .unwrap();
    assert!(
        areas::list(&ctx(&w.db, &hr))
            .await
            .unwrap()
            .items
            .is_empty()
    );
    assert_eq!(w.audits("people.area.delete").await, 1);
    let refused = areas::delete(&ctx(&w.db, &hr), &meta(), west.id)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::NotFound);
    // A manager is an ACTIVE employee of the company; a code is unique.
    let refused = w
        .area(w.hr, &area_input("EAST", "SAU", Some(Uuid::now_v7()), true))
        .await
        .unwrap_err();
    assert_eq!(
        first_problem(&refused),
        (
            ErrorCode::ValidationFailed,
            "manager_employee_id",
            "INVALID_REFERENCE"
        )
    );
    w.area(w.hr, &area_input("EAST", "SAU", None, true))
        .await
        .unwrap();
    let refused = w
        .area(w.hr, &area_input("EAST", "SAU", None, true))
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Conflict);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_narrow_reader_sees_the_manager_and_counts_only_within_his_reach() {
    let w = World::new().await;
    let west = w
        .area(w.hr, &area_input("WEST", "SAU", Some(w.boss), true))
        .await
        .unwrap();
    let site = w
        .location(&location_input("JED", Some(Some(west.id)), None))
        .await
        .unwrap();
    w.work_at(site.id, &[w.boss, w.a1]).await;
    let reader = w
        .narrow("sales_reader", DataScope::OrgUnit(w.sales), false)
        .await;
    let as_reader = caller(reader);
    let list = areas::list(&ctx(&w.db, &as_reader)).await.unwrap();
    assert!(list.limited);
    let seen = &list.items[0];
    assert_eq!(seen.manager, None, "BOSS is outside the sales unit");
    assert_eq!(seen.active_employee_count, 1, "only A1 is within reach");
    assert_eq!(seen.work_location_count, 1);

    let writer = w
        .narrow("sales_writer", DataScope::OrgUnit(w.sales), true)
        .await;
    let as_writer = caller(writer);
    let refusals = [
        areas::create(
            &ctx(&w.db, &as_writer),
            &meta(),
            &area_input("X", "SAU", None, true),
        )
        .await
        .err(),
        areas::update(
            &ctx(&w.db, &as_writer),
            &meta(),
            west.id,
            &area_input("WEST", "SAU", None, false),
        )
        .await
        .err(),
        areas::delete(&ctx(&w.db, &as_writer), &meta(), west.id)
            .await
            .err(),
    ];
    for (index, error) in refusals.into_iter().enumerate() {
        assert_eq!(error.unwrap().code, ErrorCode::Forbidden, "call {index}");
    }
    w.db.drop_database().await;
}

#[tokio::test]
async fn another_company_sees_and_changes_nothing() {
    let w = World::new().await;
    let west = w
        .area(w.hr, &area_input("WEST", "SAU", Some(w.boss), true))
        .await
        .unwrap();
    let site = w
        .location(&location_input("JED", Some(Some(west.id)), None))
        .await
        .unwrap();
    w.work_at(site.id, &[w.a1]).await;
    let (other, other_hr, _) = company(&w.db).await;
    let theirs = caller(other_hr);
    let their_ctx = ctx(&w.db, &theirs);

    assert!(areas::list(&their_ctx).await.unwrap().items.is_empty());
    let not_found = [
        areas::update(
            &their_ctx,
            &meta(),
            west.id,
            &area_input("W", "SAU", None, true),
        )
        .await
        .err(),
        areas::delete(&their_ctx, &meta(), west.id).await.err(),
    ];
    for (index, error) in not_found.into_iter().enumerate() {
        assert_eq!(error.unwrap().code, ErrorCode::NotFound, "call {index}");
    }
    // Our ids are unknown values on their side.
    let refused = work_locations::create(
        &their_ctx,
        &meta(),
        &location_input("X", Some(Some(west.id)), None),
    )
    .await
    .unwrap_err();
    assert_eq!(
        first_problem(&refused),
        (ErrorCode::ValidationFailed, "area_id", "INVALID_REFERENCE")
    );
    let refused = areas::create(
        &their_ctx,
        &meta(),
        &area_input("W", "SAU", Some(w.boss), true),
    )
    .await
    .unwrap_err();
    assert_eq!(
        first_problem(&refused),
        (
            ErrorCode::ValidationFailed,
            "manager_employee_id",
            "INVALID_REFERENCE"
        )
    );
    assert_eq!(w.manager_for(other, w.a1).await, None);
    // Nothing of ours moved.
    assert_eq!(w.manager_for(w.tenant, w.a1).await, Some(w.boss));
    let hr = caller(w.hr);
    let ours = areas::list(&ctx(&w.db, &hr)).await.unwrap();
    assert_eq!(ours.items.len(), 1);
    assert!(ours.items[0].active);
    w.db.drop_database().await;
}

/// Records what the attendance sheets would hear (q709-3).
#[derive(Default)]
struct Heard {
    days: Mutex<Vec<ServiceDaysChanged>>,
}

impl Heard {
    /// What was heard since the last call: (employee, first day), sorted; always up to every later day.
    fn heard(&self) -> Vec<(Uuid, NaiveDate)> {
        let days = std::mem::take(&mut *self.days.lock().unwrap());
        assert!(days.iter().all(|day| day.to.is_none()));
        let mut heard: Vec<(Uuid, NaiveDate)> =
            days.iter().map(|day| (day.employee_id, day.from)).collect();
        heard.sort();
        heard
    }
}

impl ServiceDates for Heard {
    fn before_change<'a>(&'a self, _tx: &'a mut TenantTx) -> DatesFuture<'a> {
        Box::pin(async { Ok(()) })
    }

    fn changed<'a>(&'a self, _tx: &'a mut TenantTx, days: ServiceDaysChanged) -> DatesFuture<'a> {
        self.days.lock().unwrap().push(days);
        Box::pin(async { Ok(()) })
    }
}

/// q709-3: attendance reads a person's days in the zone of his work location, so another zone of
/// the location tells the confirmed attendance sheets about every day of each person there, a move
/// to a location in another zone about his days from the effective date (q722-2); a change that
/// keeps the zone tells nothing.
#[tokio::test]
async fn another_time_zone_of_somebodys_days_is_heard_by_the_attendance_sheets() {
    let w = World::new().await;
    let dubai = w
        .location(&location_input("DXB", None, Some(Some("Asia/Dubai"))))
        .await
        .unwrap();
    let riyadh = w
        .location(&location_input("RUH", None, None))
        .await
        .unwrap();
    w.work_at(dubai.id, &[w.a1, w.a2]).await;
    let heard = Heard::default();
    let hr = caller(w.hr);
    let ctx = ctx(&w.db, &hr);

    let mut renamed = location_input("DXB", None, None);
    renamed.name_en = "Site Dubai".to_owned();
    work_locations::update(&ctx, &meta(), dubai.id, &renamed, &heard)
        .await
        .unwrap();
    assert!(heard.heard().is_empty(), "the zone stays");
    let karachi = location_input("DXB", None, Some(Some("Asia/Karachi")));
    work_locations::update(&ctx, &meta(), dubai.id, &karachi, &heard)
        .await
        .unwrap();
    // The location's own zone: every day of each person there.
    let mut both = vec![(w.a1, NaiveDate::MIN), (w.a2, NaiveDate::MIN)];
    both.sort();
    assert_eq!(heard.heard(), both);

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let today: NaiveDate = sqlx::query_scalar("SELECT (now() AT TIME ZONE 'Asia/Riyadh')::date")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let to_riyadh = |day: NaiveDate| EmploymentChangeInput {
        effective_date: CivilDate::from_naive(day),
        reason: "Synthetic move".to_owned(),
        changes: vec![EmploymentFieldRequest {
            field: EmploymentField::WorkLocation,
            value: Some(riyadh.id),
        }],
    };
    // A1 leaves Karachi time at once; BOSS had no location (Saudi time) and keeps Saudi time.
    for employee in [w.a1, w.boss] {
        employment_changes::create(&ctx, &meta(), employee, &to_riyadh(today), &heard)
            .await
            .unwrap();
    }
    // A move (q722-2): only his days from the effective date, never the months before it.
    assert_eq!(heard.heard(), vec![(w.a1, today)]);
    // A2 waits for tomorrow: heard when the job applies it.
    let tomorrow = today.succ_opt().unwrap();
    employment_changes::create(&ctx, &meta(), w.a2, &to_riyadh(tomorrow), &heard)
        .await
        .unwrap();
    assert!(heard.heard().is_empty());
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    let ran = employment_changes::apply_due(&mut tx, tomorrow, &heard)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(ran.applied, 1);
    assert_eq!(heard.heard(), vec![(w.a2, tomorrow)]);
}
