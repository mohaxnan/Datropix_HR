//! T-0263 slice 1: the structure overview, its gaps and assigning in place, on PostgreSQL
//! (TestDb, RLS). Synthetic data only.
//!
//! The seeded company: units company ← sales, one ACTIVE work location, and
//!   BOSS    in company, no manager, at the location
//!   A1      in sales, manager BOSS, at the location
//!   A2      in sales, manager LEFT (inactive), no location
//!   A3      no unit, manager BOSS, no location
//!   LEFT    INACTIVE (never counted)
//! Known gaps: without manager = BOSS + A2 (2), without unit = A3 (1), without location = A2 + A3 (2);
//! units 2 (both without a head), positions 0, work locations 1.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, PageRequest, TenantContext};
use people::Ctx;
use people::employment_changes::{EmploymentChangeStatus, EmploymentField};
use people::structure::{
    self, StructureAssignInput, StructureAssignOutcome, StructureGap, StructureOverview,
};
use uuid::Uuid;

const REGISTRY: Registry = Registry::new(&[access::PERMISSIONS, people::PERMISSIONS]);
static ACCESS: RoleAccess = RoleAccess;

struct World {
    db: TestDb,
    tenant: TenantContext,
    hr: Principal,
    company: Uuid,
    sales: Uuid,
    boss: Uuid,
    a1: Uuid,
    a2: Uuid,
    a3: Uuid,
    gone: Uuid,
}

impl World {
    async fn new() -> World {
        let db = TestDb::create().await;
        let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
        let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
        let entity = insert_legal_entity(&db, tenant).await;
        let company = insert_unit(&db, tenant, "Company", None).await;
        let sales = insert_unit(&db, tenant, "Sales", Some(company)).await;
        let location = insert_location(&db, tenant).await;
        let boss = insert_employee(
            &db,
            tenant,
            entity,
            "BOSS",
            Some(company),
            None,
            Some(location),
        )
        .await;
        let gone = insert_employee(&db, tenant, entity, "LEFT", Some(sales), None, None).await;
        let a1 = insert_employee(
            &db,
            tenant,
            entity,
            "A1",
            Some(sales),
            Some(boss),
            Some(location),
        )
        .await;
        let a2 = insert_employee(&db, tenant, entity, "A2", Some(sales), Some(gone), None).await;
        let a3 = insert_employee(&db, tenant, entity, "A3", None, Some(boss), None).await;
        run(
            &db,
            tenant,
            "UPDATE employees SET status = 'INACTIVE', end_date = DATE '2024-01-31' \
             WHERE tenant_id = $1 AND id = $2",
            gone,
        )
        .await;
        World {
            db,
            tenant,
            hr,
            company,
            sales,
            boss,
            a1,
            a2,
            a3,
            gone,
        }
    }

    async fn overview(&self, by: Principal) -> Result<StructureOverview, AppError> {
        let caller = caller(by);
        structure::overview(&ctx(&self.db, &caller)).await
    }

    /// The employee ids of one gap, by code.
    async fn gap(&self, by: Principal, gap: StructureGap) -> Result<Vec<Uuid>, AppError> {
        let caller = caller(by);
        let page = PageRequest::new(Some(200), None).unwrap();
        Ok(structure::gap(&ctx(&self.db, &caller), gap, &page)
            .await?
            .items
            .into_iter()
            .map(|row| row.employee.id)
            .collect())
    }

    async fn assign(
        &self,
        by: Principal,
        field: EmploymentField,
        value: Uuid,
        employee_ids: Vec<Uuid>,
    ) -> Result<structure::StructureAssignResult, AppError> {
        let caller = caller(by);
        structure::assign(
            &ctx(&self.db, &caller),
            &RequestMeta::default(),
            &StructureAssignInput {
                field,
                value,
                effective_date: CivilDate::from_ymd(2024, 6, 1).unwrap(),
                reason: "Synthetic structure fix".into(),
                employee_ids,
            },
            &people::service_dates::NothingFollows,
        )
        .await
    }

    async fn change_audits(&self) -> i64 {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_events WHERE tenant_id = $1 \
             AND action = 'people.employment_change.create'",
        )
        .bind(self.tenant.tenant_id.as_uuid())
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
                 VALUES ($1, $2, $3, $4)",
            )
            .bind(self.tenant.tenant_id.as_uuid())
            .bind(role)
            .bind(permission.code())
            .bind("ASSIGNED")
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

async fn run(db: &TestDb, tenant: TenantContext, statement: &'static str, id: Uuid) {
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    sqlx::query(statement)
        .bind(tenant.tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn insert_legal_entity(db: &TestDb, tenant: TenantContext) -> Uuid {
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let id = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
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

async fn insert_location(db: &TestDb, tenant: TenantContext) -> Uuid {
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let id = sqlx::query_scalar(
        "INSERT INTO work_locations (tenant_id, name_ar, name_en) VALUES ($1, 'فرع', 'Branch') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

/// An ACTIVE employee hired 2020-01-01.
async fn insert_employee(
    db: &TestDb,
    tenant: TenantContext,
    entity: Uuid,
    code: &str,
    unit: Option<Uuid>,
    manager: Option<Uuid>,
    location: Option<Uuid>,
) -> Uuid {
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id, org_unit_id, manager_id) \
         VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', \
         $3, $4, $5) RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(code)
    .bind(entity)
    .bind(unit)
    .bind(manager)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    // app_user may set the work location only by UPDATE (migrations 0015 / 0046).
    sqlx::query("UPDATE employees SET work_location_id = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(tenant.tenant_id.as_uuid())
        .bind(id)
        .bind(location)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    id
}

#[tokio::test]
async fn the_numbers_and_gap_lists_match_a_company_with_known_gaps() {
    let w = World::new().await;
    let overview = w.overview(w.hr).await.unwrap();
    assert_eq!(
        overview,
        StructureOverview {
            employees: 4,
            without_manager: 2,
            without_manager_top: 0,
            without_org_unit: 1,
            without_work_location: 2,
            org_units: Some(2),
            org_units_without_head: Some(2),
            work_locations: Some(1),
            positions: Some(0),
            limited: false,
        }
    );
    // By employee code: A2 < BOSS; the inactive one is never listed.
    assert_eq!(
        w.gap(w.hr, StructureGap::WithoutManager).await.unwrap(),
        vec![w.a2, w.boss]
    );
    assert_eq!(
        w.gap(w.hr, StructureGap::WithoutOrgUnit).await.unwrap(),
        vec![w.a3]
    );
    assert_eq!(
        w.gap(w.hr, StructureGap::WithoutWorkLocation)
            .await
            .unwrap(),
        vec![w.a2, w.a3]
    );
    // A2's recorded manager is shown: he is the one who left.
    let caller = caller(w.hr);
    let page = structure::gap(
        &ctx(&w.db, &caller),
        StructureGap::WithoutManager,
        &PageRequest::new(Some(1), None).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].manager.as_ref().map(|m| m.id), Some(w.gone));
    assert_eq!(page.items[0].org_unit.as_ref().map(|u| u.id), Some(w.sales));
    // The next page starts after A2.
    let next = structure::gap(
        &ctx(&w.db, &caller),
        StructureGap::WithoutManager,
        &PageRequest::new(Some(1), page.page.next_cursor().map(str::to_owned)).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(
        next.items.iter().map(|r| r.employee.id).collect::<Vec<_>>(),
        vec![w.boss]
    );

    // Without an active work location nobody lacks one.
    run(
        &w.db,
        w.tenant,
        "UPDATE work_locations SET status = 'ARCHIVED' WHERE tenant_id = $1 AND $2::uuid IS NOT NULL",
        w.company,
    )
    .await;
    assert_eq!(w.overview(w.hr).await.unwrap().without_work_location, 0);
    assert!(
        w.gap(w.hr, StructureGap::WithoutWorkLocation)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn a_reader_sees_only_the_people_in_his_reach_and_no_company_numbers() {
    let w = World::new().await;
    let sales_reader = w
        .narrow("sales_reader", DataScope::OrgUnit(w.sales), false)
        .await;
    let overview = w.overview(sales_reader).await.unwrap();
    // Sales holds A1 and A2 (LEFT is inactive).
    assert_eq!(
        overview,
        StructureOverview {
            employees: 2,
            without_manager: 1,
            without_manager_top: 0,
            without_org_unit: 0,
            without_work_location: 1,
            org_units: None,
            org_units_without_head: None,
            work_locations: None,
            positions: None,
            limited: true,
        }
    );
    assert_eq!(
        w.gap(sales_reader, StructureGap::WithoutManager)
            .await
            .unwrap(),
        vec![w.a2]
    );
    assert!(
        w.gap(sales_reader, StructureGap::WithoutOrgUnit)
            .await
            .unwrap()
            .is_empty()
    );

    // Somebody without the read right at all: 403.
    let nobody = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::Employee,
    )
    .await;
    assert_eq!(
        w.overview(nobody).await.unwrap_err().code,
        ErrorCode::Forbidden
    );
    assert_eq!(
        w.gap(nobody, StructureGap::WithoutManager)
            .await
            .unwrap_err()
            .code,
        ErrorCode::Forbidden
    );

    // Another company sees none of ours.
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let their_hr = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::HrAdmin,
    )
    .await;
    let theirs = w.overview(their_hr).await.unwrap();
    assert_eq!((theirs.employees, theirs.org_units), (0, Some(0)));
    assert!(
        w.gap(their_hr, StructureGap::WithoutManager)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn assigning_in_place_removes_the_row_and_writes_the_audit_line() {
    let w = World::new().await;
    let audits = w.change_audits().await;
    let done = w
        .assign(w.hr, EmploymentField::OrgUnit, w.sales, vec![w.a3])
        .await
        .unwrap();
    assert_eq!((done.done, done.refused), (1, 0));
    assert_eq!(done.items[0].outcome, StructureAssignOutcome::Done);
    assert_eq!(
        done.items[0].change_status,
        Some(EmploymentChangeStatus::Applied)
    );
    assert!(
        w.gap(w.hr, StructureGap::WithoutOrgUnit)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(w.change_audits().await, audits + 1);
    // The change is in the employee's own dated history, as if made on his file.
    let caller = caller(w.hr);
    let history = people::employment_changes::list(&ctx(&w.db, &caller), w.a3)
        .await
        .unwrap();
    assert_eq!(history.current.org_unit_id, Some(w.sales));
    assert_eq!(history.items.len(), 1);
    assert_eq!(history.items[0].reason, "Synthetic structure fix");
}

#[tokio::test]
async fn chosen_rows_are_decided_one_by_one() {
    let w = World::new().await;
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let their_entity = insert_legal_entity(&w.db, other).await;
    let stranger = insert_employee(&w.db, other, their_entity, "X1", None, None, None).await;
    let audits = w.change_audits().await;

    // A2 gets BOSS; BOSS himself would report to BOSS (a loop); A1 already has him; LEFT is
    // inactive; the stranger is another company's.
    let result = w
        .assign(
            w.hr,
            EmploymentField::Manager,
            w.boss,
            vec![w.a2, w.boss, w.a1, w.gone, stranger],
        )
        .await
        .unwrap();
    assert_eq!((result.done, result.refused), (1, 4));
    let codes: Vec<(Uuid, StructureAssignOutcome, Option<&str>)> = result
        .items
        .iter()
        .map(|row| (row.employee_id, row.outcome, row.error_code.as_deref()))
        .collect();
    assert_eq!(codes[0], (w.a2, StructureAssignOutcome::Done, None));
    assert_eq!(codes[1].1, StructureAssignOutcome::Refused);
    assert_eq!(codes[1].2, Some("MANAGER_CYCLE"));
    assert_eq!(codes[2].2, Some("NO_CHANGE"));
    assert_eq!(result.items[2].error_field.as_deref(), Some("value"));
    assert_eq!(codes[3].2, Some("INACTIVE"));
    assert_eq!(codes[4].2, Some("NOT_FOUND"));
    assert_eq!(w.change_audits().await, audits + 1);
    assert_eq!(
        w.gap(w.hr, StructureGap::WithoutManager).await.unwrap(),
        vec![w.boss]
    );

    // An HR person never changes his own record, here either.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    people::directory::seed_user_link(&mut tx, w.a3, w.hr.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let own = w
        .assign(w.hr, EmploymentField::OrgUnit, w.sales, vec![w.a3])
        .await
        .unwrap();
    assert_eq!(own.items[0].error_code.as_deref(), Some("OWN_RECORD"));
}

#[tokio::test]
async fn the_whole_request_is_refused_before_any_row() {
    let w = World::new().await;
    let audits = w.change_audits().await;
    let refused = |result: Result<structure::StructureAssignResult, AppError>| {
        let error = result.unwrap_err();
        assert_eq!(error.code, ErrorCode::ValidationFailed);
        error
            .details
            .into_iter()
            .map(|d| (d.field, d.code))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        refused(
            w.assign(w.hr, EmploymentField::OrgUnit, w.sales, vec![])
                .await
        ),
        vec![("employee_ids".to_owned(), "REQUIRED".to_owned())]
    );
    assert_eq!(
        refused(
            w.assign(w.hr, EmploymentField::OrgUnit, w.sales, vec![w.a1, w.a1])
                .await
        ),
        vec![("employee_ids".to_owned(), "DUPLICATE".to_owned())]
    );
    assert_eq!(
        refused(
            w.assign(
                w.hr,
                EmploymentField::OrgUnit,
                w.sales,
                vec![Uuid::now_v7(); 101]
            )
            .await
        ),
        vec![("employee_ids".to_owned(), "TOO_MANY".to_owned())]
    );
    // Another company's unit is no unit of ours.
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let their_unit = insert_unit(&w.db, other, "Theirs", None).await;
    assert_eq!(
        refused(
            w.assign(w.hr, EmploymentField::OrgUnit, their_unit, vec![w.a3])
                .await
        ),
        vec![("value".to_owned(), "INVALID_REFERENCE".to_owned())]
    );

    // A writer limited to a unit: 403, nothing changes.
    let narrow = w
        .narrow("sales_writer", DataScope::OrgUnit(w.sales), true)
        .await;
    assert_eq!(
        w.assign(narrow, EmploymentField::Manager, w.boss, vec![w.a2])
            .await
            .unwrap_err()
            .code,
        ErrorCode::Forbidden
    );
    // A company-wide reader without the write right: 403 as well.
    let reader = w.narrow("all_reader", DataScope::All, false).await;
    assert_eq!(
        w.assign(reader, EmploymentField::Manager, w.boss, vec![w.a2])
            .await
            .unwrap_err()
            .code,
        ErrorCode::Forbidden
    );
    assert_eq!(w.change_audits().await, audits);
    assert_eq!(
        w.gap(w.hr, StructureGap::WithoutManager).await.unwrap(),
        vec![w.a2, w.boss]
    );
}
