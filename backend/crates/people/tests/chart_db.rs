//! T-0263 slice 2: the people chart, level by level, within the reader's reach, and the
//! top-of-company mark of the structure overview (q667-4), on PostgreSQL (TestDb, RLS).
//! Synthetic data only.
//!
//! The seeded company: units company (top, head BOSS) ← sales, and
//!   BOSS    in company, no manager (the top of the company)
//!   A1      in sales, manager BOSS
//!   A3      no unit, manager BOSS
//!   B1      in sales, manager A1
//!   A2      in sales, manager LEFT (inactive)
//!   LEFT    INACTIVE (never on the chart)
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::{Duration, Instant};

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, PageRequest, TenantContext};
use people::Ctx;
use people::chart::{self, ChartLevel, ChartNode, ChartPerson};
use people::employment_changes::EmploymentField;
use people::structure::{self, StructureAssignInput, StructureGap};
use uuid::Uuid;

const REGISTRY: Registry = Registry::new(&[access::PERMISSIONS, people::PERMISSIONS]);
static ACCESS: RoleAccess = RoleAccess;

struct World {
    db: TestDb,
    tenant: TenantContext,
    entity: Uuid,
    hr: Principal,
    sales: Uuid,
    boss: Uuid,
    a1: Uuid,
    a2: Uuid,
    a3: Uuid,
    b1: Uuid,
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
        let boss = insert_employee(&db, tenant, entity, "BOSS", Some(company), None).await;
        let gone = insert_employee(&db, tenant, entity, "LEFT", Some(sales), None).await;
        let a1 = insert_employee(&db, tenant, entity, "A1", Some(sales), Some(boss)).await;
        let a2 = insert_employee(&db, tenant, entity, "A2", Some(sales), Some(gone)).await;
        let a3 = insert_employee(&db, tenant, entity, "A3", None, Some(boss)).await;
        let b1 = insert_employee(&db, tenant, entity, "B1", Some(sales), Some(a1)).await;
        let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
        sqlx::query(
            "UPDATE employees SET status = 'INACTIVE', end_date = DATE '2024-01-31' \
             WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tenant.tenant_id.as_uuid())
        .bind(gone)
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE org_units SET head_employee_id = $3, head_since = DATE '2020-01-01' \
             WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tenant.tenant_id.as_uuid())
        .bind(company)
        .bind(boss)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        World {
            db,
            tenant,
            entity,
            hr,
            sales,
            boss,
            a1,
            a2,
            a3,
            b1,
            gone,
        }
    }

    async fn top(&self, by: Principal) -> Result<ChartLevel, AppError> {
        let caller = caller(by);
        chart::top(&ctx(&self.db, &caller), &page(200)).await
    }

    async fn reports(&self, by: Principal, of: Uuid) -> Result<ChartLevel, AppError> {
        let caller = caller(by);
        chart::reports(&ctx(&self.db, &caller), of, &page(200)).await
    }

    async fn person(&self, by: Principal, of: Uuid) -> Result<ChartPerson, AppError> {
        let caller = caller(by);
        chart::person(&ctx(&self.db, &caller), of).await
    }

    /// A user whose role reads employees only at `scope`.
    async fn narrow(&self, code: &str, scope: DataScope) -> Principal {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        let role: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (tenant_id, code, name_ar, name_en) VALUES ($1, $2, $2, $2) RETURNING id",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .bind(code)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO role_permissions (tenant_id, role_id, permission_code, reach) \
             VALUES ($1, $2, $3, 'ASSIGNED')",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .bind(role)
        .bind(people::EMPLOYEE_READ.code())
        .execute(&mut *tx)
        .await
        .unwrap();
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

fn page(limit: u32) -> PageRequest {
    PageRequest::new(Some(limit), None).unwrap()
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

/// (id, direct reports, top of company) of each node.
fn shape(nodes: &[ChartNode]) -> Vec<(Uuid, i64, bool)> {
    nodes
        .iter()
        .map(|node| (node.employee.id, node.direct_reports, node.top_of_company))
        .collect()
}

fn ids(people: &[kernel::EmployeeRef]) -> Vec<Uuid> {
    people.iter().map(|person| person.id).collect()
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

/// An ACTIVE employee hired 2020-01-01.
async fn insert_employee(
    db: &TestDb,
    tenant: TenantContext,
    entity: Uuid,
    code: &str,
    unit: Option<Uuid>,
    manager: Option<Uuid>,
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
    tx.commit().await.unwrap();
    id
}

#[tokio::test]
async fn the_chart_opens_level_by_level_from_the_top_or_from_anyone() {
    let w = World::new().await;
    // The top: A2 (his manager left) and BOSS, by code; only BOSS is the top of the company.
    let top = w.top(w.hr).await.unwrap();
    assert!(!top.limited);
    assert_eq!(shape(&top.items), vec![(w.a2, 0, false), (w.boss, 2, true)]);
    // Each node opens only its direct reports.
    let under_boss = w.reports(w.hr, w.boss).await.unwrap();
    assert_eq!(
        shape(&under_boss.items),
        vec![(w.a1, 1, false), (w.a3, 0, false)]
    );
    assert_eq!(
        under_boss.items[0].org_unit.as_ref().map(|u| u.id),
        Some(w.sales)
    );
    assert_eq!(
        shape(&w.reports(w.hr, w.a1).await.unwrap().items),
        vec![(w.b1, 0, false)]
    );
    assert!(w.reports(w.hr, w.b1).await.unwrap().items.is_empty());

    // From anyone: the path above, from the top down to his direct manager.
    let b1 = w.person(w.hr, w.b1).await.unwrap();
    assert_eq!(b1.node.employee.id, w.b1);
    assert_eq!(ids(&b1.above), vec![w.boss, w.a1]);
    assert!(w.person(w.hr, w.boss).await.unwrap().above.is_empty());
    // A manager who left ends the path.
    assert!(w.person(w.hr, w.a2).await.unwrap().above.is_empty());

    // Paging by employee code.
    let caller = caller(w.hr);
    let first = chart::reports(&ctx(&w.db, &caller), w.boss, &page(1))
        .await
        .unwrap();
    assert_eq!(shape(&first.items), vec![(w.a1, 1, false)]);
    let next = PageRequest::new(Some(1), first.page.next_cursor().map(str::to_owned)).unwrap();
    let second = chart::reports(&ctx(&w.db, &caller), w.boss, &next)
        .await
        .unwrap();
    assert_eq!(shape(&second.items), vec![(w.a3, 0, false)]);
    assert!(second.page.next_cursor().is_none());
}

#[tokio::test]
async fn a_reader_sees_only_his_reach_and_the_names_above_it() {
    let w = World::new().await;
    // Sales holds A1, A2 and B1 (LEFT is inactive). C1 reports to A1 but has no unit: out of
    // reach, so not counted for the narrow reader (s680-2).
    let c1 = insert_employee(&w.db, w.tenant, w.entity, "C1", None, Some(w.a1)).await;
    assert_eq!(
        shape(&w.reports(w.hr, w.a1).await.unwrap().items),
        vec![(w.b1, 0, false), (c1, 0, false)]
    );
    let narrow = w.narrow("sales_reader", DataScope::OrgUnit(w.sales)).await;
    let top = w.top(narrow).await.unwrap();
    assert!(top.limited);
    // A1's manager (BOSS) is out of reach; A2's left.
    assert_eq!(shape(&top.items), vec![(w.a1, 1, false), (w.a2, 0, false)]);
    assert_eq!(
        shape(&w.reports(narrow, w.a1).await.unwrap().items),
        vec![(w.b1, 0, false)]
    );
    // The path above B1 names BOSS, who is out of reach (names and code only, q667-8).
    let b1 = w.person(narrow, w.b1).await.unwrap();
    assert_eq!(ids(&b1.above), vec![w.boss, w.a1]);
    assert!(b1.limited);

    // Out of reach, inactive, unknown or another company's: 404.
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let their_entity = insert_legal_entity(&w.db, other).await;
    let stranger = insert_employee(&w.db, other, their_entity, "X1", None, None).await;
    for (by, who) in [
        (narrow, w.boss),
        (narrow, w.a3),
        (w.hr, w.gone),
        (w.hr, Uuid::now_v7()),
        (w.hr, stranger),
    ] {
        assert_eq!(
            w.person(by, who).await.unwrap_err().code,
            ErrorCode::NotFound
        );
        assert_eq!(
            w.reports(by, who).await.unwrap_err().code,
            ErrorCode::NotFound
        );
    }

    // Without the read right at all: 403.
    let employee = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::Employee,
    )
    .await;
    assert_eq!(
        w.top(employee).await.unwrap_err().code,
        ErrorCode::Forbidden
    );
    assert_eq!(
        w.person(employee, w.b1).await.unwrap_err().code,
        ErrorCode::Forbidden
    );
}

#[tokio::test]
async fn a_reporting_loop_is_refused_when_assigning_a_manager() {
    let w = World::new().await;
    let caller = caller(w.hr);
    // BOSS → B1 would close BOSS → B1 → A1 → BOSS.
    let result = structure::assign(
        &ctx(&w.db, &caller),
        &RequestMeta::default(),
        &StructureAssignInput {
            field: EmploymentField::Manager,
            value: w.b1,
            effective_date: CivilDate::from_ymd(2024, 6, 1).unwrap(),
            reason: "Synthetic loop".into(),
            employee_ids: vec![w.boss],
        },
        &people::service_dates::NothingFollows,
    )
    .await
    .unwrap();
    assert_eq!(result.refused, 1);
    assert_eq!(result.items[0].error_code.as_deref(), Some("MANAGER_CYCLE"));
    assert!(w.person(w.hr, w.boss).await.unwrap().above.is_empty());
}

#[tokio::test]
async fn the_top_of_the_company_completes_the_without_manager_gap() {
    let w = World::new().await;
    let caller = caller(w.hr);
    let overview = structure::overview(&ctx(&w.db, &caller)).await.unwrap();
    assert_eq!(
        (overview.without_manager, overview.without_manager_top),
        (2, 1)
    );
    let gap = structure::gap(
        &ctx(&w.db, &caller),
        StructureGap::WithoutManager,
        &page(50),
    )
    .await
    .unwrap();
    let marks: Vec<(Uuid, bool)> = gap
        .items
        .iter()
        .map(|row| (row.employee.id, row.top_of_company))
        .collect();
    assert_eq!(marks, vec![(w.a2, false), (w.boss, true)]);

    // A2 gets BOSS: only the top is left, and the gap is complete.
    let done = structure::assign(
        &ctx(&w.db, &caller),
        &RequestMeta::default(),
        &StructureAssignInput {
            field: EmploymentField::Manager,
            value: w.boss,
            effective_date: CivilDate::from_ymd(2024, 6, 1).unwrap(),
            reason: "Synthetic structure fix".into(),
            employee_ids: vec![w.a2],
        },
        &people::service_dates::NothingFollows,
    )
    .await
    .unwrap();
    assert_eq!(done.done, 1);
    let overview = structure::overview(&ctx(&w.db, &caller)).await.unwrap();
    assert_eq!(
        (overview.without_manager, overview.without_manager_top),
        (1, 1)
    );
    // A narrow reader counts only his reach: the top is not in sales.
    let narrow = w.narrow("sales_reader", DataScope::OrgUnit(w.sales)).await;
    let caller = self::caller(narrow);
    let limited = structure::overview(&ctx(&w.db, &caller)).await.unwrap();
    assert_eq!(
        (limited.without_manager, limited.without_manager_top),
        (0, 0)
    );
}

/// 2 000 people, ten under each manager: every level is one bounded query and opens fast.
#[tokio::test]
async fn a_large_company_opens_level_by_level_within_the_list_budget() {
    let w = World::new().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         SELECT $1, 'P' || lpad(i::text, 4, '0'), 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', \
           'MALE', DATE '2020-01-01', $2 FROM generate_series(0, 1999) AS i",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.entity)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE employees e SET manager_id = m.id FROM employees m \
         WHERE e.tenant_id = $1 AND m.tenant_id = $1 AND e.employee_code LIKE 'P%' \
           AND e.employee_code <> 'P0000' \
           AND m.employee_code = 'P' || lpad(((substr(e.employee_code, 2)::int - 1) / 10)::text, 4, '0')",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap();
    let code = |c: &str| {
        sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM employees WHERE tenant_id = $1 AND employee_code = $2",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(c.to_owned())
    };
    let root = code("P0000").fetch_one(&mut *tx).await.unwrap();
    let deep = code("P1999").fetch_one(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();

    // Generous for a shared CI runner; a full-tree load would not fit the shape checks below anyway.
    let budget = Duration::from_secs(2);
    let started = Instant::now();
    let top = w.top(w.hr).await.unwrap();
    assert!(
        started.elapsed() < budget,
        "top took {:?}",
        started.elapsed()
    );
    assert!(
        top.items
            .iter()
            .any(|n| n.employee.id == root && n.direct_reports == 10)
    );

    let started = Instant::now();
    let level = w.reports(w.hr, root).await.unwrap();
    assert!(
        started.elapsed() < budget,
        "level took {:?}",
        started.elapsed()
    );
    assert_eq!(level.items.len(), 10);
    assert!(level.items.iter().all(|n| n.direct_reports == 10));

    let started = Instant::now();
    let person = w.person(w.hr, deep).await.unwrap();
    assert!(
        started.elapsed() < budget,
        "person took {:?}",
        started.elapsed()
    );
    let codes: Vec<&str> = person
        .above
        .iter()
        .map(|p| p.employee_code.as_str())
        .collect();
    assert_eq!(codes, vec!["P0000", "P0001", "P0019", "P0199"]);
}
