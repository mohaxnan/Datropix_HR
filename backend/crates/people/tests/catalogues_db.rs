//! T-0249 S1: the company's business units and grades on PostgreSQL (TestDb, RLS, real roles):
//! defined by HR, put on an employee with a dated change, shown and filtered in the list, switched
//! off instead of deleted, read within the reader's reach, invisible to another company.
//! Synthetic data only.
//!
//! The seeded company: units company ← sales, and ACTIVE employees hired 2020-01-01
//!   BOSS  in company
//!   A1    in sales
//!   A2    in sales
#![allow(clippy::unwrap_used, clippy::expect_used)]

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::{Days, NaiveDate};
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, PageRequest, TenantContext};
use people::Ctx;
use people::business_units::{self, BusinessUnit, BusinessUnitInput};
use people::employee_list::{EmployeeColumn, EmployeeSort};
use people::employees::{self, EmployeeFilter, EmployeeInput, Gender};
use people::employment_changes::{
    self, EmploymentChangeFailure, EmploymentChangeInput, EmploymentChangeStatus, EmploymentField,
    EmploymentFieldRequest,
};
use people::events::{self, EmploymentEventType};
use people::grades::{self, Grade, GradeInput};
use uuid::Uuid;

const REGISTRY: Registry = Registry::new(&[access::PERMISSIONS, people::PERMISSIONS]);
static ACCESS: RoleAccess = RoleAccess;

struct World {
    db: TestDb,
    tenant: TenantContext,
    hr: Principal,
    entity: Uuid,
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
            entity,
            sales,
            boss,
            a1,
            a2,
        }
    }

    async fn unit(
        &self,
        by: Principal,
        input: &BusinessUnitInput,
    ) -> Result<BusinessUnit, AppError> {
        let caller = caller(by);
        business_units::create(&ctx(&self.db, &caller), &meta(), input).await
    }

    async fn grade(&self, by: Principal, input: &GradeInput) -> Result<Grade, AppError> {
        let caller = caller(by);
        grades::create(&ctx(&self.db, &caller), &meta(), input).await
    }

    async fn change(
        &self,
        by: Principal,
        employee: Uuid,
        day: NaiveDate,
        changes: &[(EmploymentField, Uuid)],
    ) -> Result<employment_changes::EmploymentChange, AppError> {
        let caller = caller(by);
        employment_changes::create(
            &ctx(&self.db, &caller),
            &meta(),
            employee,
            &EmploymentChangeInput {
                effective_date: CivilDate::from_naive(day),
                reason: "Synthetic catalogue move".into(),
                changes: changes
                    .iter()
                    .map(|(field, value)| EmploymentFieldRequest {
                        field: *field,
                        value: Some(*value),
                    })
                    .collect(),
            },
            &people::service_dates::NothingFollows,
        )
        .await
    }

    /// The codes of the employees `filter` finds, in its order.
    async fn codes(&self, by: Principal, filter: &EmployeeFilter) -> Vec<String> {
        let caller = caller(by);
        let page = PageRequest::new(Some(50), None).unwrap();
        employees::list(&ctx(&self.db, &caller), filter, &page)
            .await
            .unwrap()
            .items
            .into_iter()
            .map(|row| row.employee_code)
            .collect()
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

fn past() -> NaiveDate {
    NaiveDate::from_ymd_opt(2024, 6, 1).unwrap()
}

async fn today(db: &TestDb) -> NaiveDate {
    sqlx::query_scalar("SELECT (now() AT TIME ZONE 'Asia/Riyadh')::date")
        .fetch_one(db.migrator())
        .await
        .unwrap()
}

fn unit_input(code: &str, manager: Option<Uuid>, active: bool) -> BusinessUnitInput {
    BusinessUnitInput {
        code: Some(code.to_owned()),
        name_ar: format!("وحدة {code}"),
        name_en: format!("Unit {code}"),
        manager_employee_id: manager,
        active,
    }
}

fn grade_input(code: &str, sort_order: i32, active: bool) -> GradeInput {
    GradeInput {
        code: Some(code.to_owned()),
        name_ar: format!("درجة {code}"),
        name_en: format!("Grade {code}"),
        sort_order,
        active,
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

/// A new employee with only the fields a file needs, and the given business unit and grade.
fn new_employee(
    code: &str,
    entity: Uuid,
    business_unit: Option<Uuid>,
    grade: Option<Uuid>,
) -> EmployeeInput {
    EmployeeInput {
        employee_code: code.to_owned(),
        first_name_ar: "موظف".to_owned(),
        second_name_ar: None,
        third_name_ar: None,
        family_name_ar: "جديد".to_owned(),
        first_name_en: "Synthetic".to_owned(),
        second_name_en: None,
        third_name_en: None,
        family_name_en: "Hire".to_owned(),
        national_id: None,
        iqama_number: None,
        passport_number: None,
        iban: None,
        nationality: "SAU".to_owned(),
        gender: Gender::Female,
        birth_date: None,
        mobile: None,
        hire_date: CivilDate::from_ymd(2024, 1, 1).unwrap(),
        legal_entity_id: entity,
        org_unit_id: None,
        position_id: None,
        manager_id: None,
        work_location_id: None,
        business_unit_id: Some(business_unit),
        grade_id: Some(grade),
    }
}

#[tokio::test]
async fn hr_defines_units_and_grades_puts_them_on_employees_and_finds_them_in_the_list() {
    let w = World::new().await;
    let retail = w
        .unit(w.hr, &unit_input("RETAIL", Some(w.boss), true))
        .await
        .unwrap();
    assert_eq!(retail.manager.as_ref().map(|m| m.id), Some(w.boss));
    assert_eq!(retail.active_employee_count, 0);
    let senior = w.grade(w.hr, &grade_input("G-SR", 2, true)).await.unwrap();
    let junior = w.grade(w.hr, &grade_input("G-JR", 1, true)).await.unwrap();

    // Dated changes put them on the file, with a line each in the history.
    let done = w
        .change(
            w.hr,
            w.a1,
            past(),
            &[
                (EmploymentField::BusinessUnit, retail.id),
                (EmploymentField::Grade, junior.id),
            ],
        )
        .await
        .unwrap();
    assert_eq!(done.status, EmploymentChangeStatus::Applied);
    let names: Vec<_> = done
        .changes
        .iter()
        .map(|c| c.after_name.as_ref().map(|n| n.name_en.clone()))
        .collect();
    assert_eq!(
        names,
        [
            Some("Unit RETAIL".to_owned()),
            Some("Grade G-JR".to_owned())
        ]
    );
    w.change(w.hr, w.a2, past(), &[(EmploymentField::Grade, senior.id)])
        .await
        .unwrap();
    let hr = caller(w.hr);
    let a1 = employees::get(&ctx(&w.db, &hr), w.a1).await.unwrap();
    assert_eq!(
        (a1.business_unit_id, a1.grade_id),
        (Some(retail.id), Some(junior.id))
    );
    let history = events::list(&ctx(&w.db, &hr), w.a1).await.unwrap().items;
    let line = |kind: EmploymentEventType, field: &str| {
        history
            .iter()
            .any(|e| e.event_type == kind && e.changes.iter().any(|c| c.field == field))
    };
    assert!(line(EmploymentEventType::Transfer, "business_unit_id"));
    assert!(line(EmploymentEventType::PositionChange, "grade_id"));

    // Columns and filters of the list.
    let by_unit = EmployeeFilter {
        business_unit_id: Some(retail.id),
        ..EmployeeFilter::default()
    };
    assert_eq!(w.codes(w.hr, &by_unit).await, ["A1"]);
    let by_grade = EmployeeFilter {
        grade_id: Some(senior.id),
        ..EmployeeFilter::default()
    };
    assert_eq!(w.codes(w.hr, &by_grade).await, ["A2"]);
    let page = employees::list(
        &ctx(&w.db, &hr),
        &by_unit,
        &PageRequest::new(Some(50), None).unwrap(),
    )
    .await
    .unwrap();
    let row = &page.items[0];
    assert_eq!(row.business_unit_name_en.as_deref(), Some("Unit RETAIL"));
    assert_eq!(row.grade_name_en.as_deref(), Some("Grade G-JR"));
    assert_eq!(
        EmployeeColumn::Grade.value(row),
        people::employee_list::ColumnValue::Text("درجة G-JR".to_owned())
    );
    // By grade: the company's ladder (junior = 1 before senior = 2), people without one last.
    let by_ladder = EmployeeFilter {
        sort: EmployeeSort::parse("sort", Some("GRADE"), false).unwrap(),
        ..EmployeeFilter::default()
    };
    assert_eq!(w.codes(w.hr, &by_ladder).await, ["A1", "A2", "BOSS"]);

    // The catalogues count their people, in their own order.
    let list = grades::list(&ctx(&w.db, &hr)).await.unwrap();
    assert!(!list.limited);
    let ladder: Vec<_> = list
        .items
        .iter()
        .map(|g| (g.code.clone().unwrap(), g.active_employee_count))
        .collect();
    assert_eq!(ladder, [("G-JR".into(), 1), ("G-SR".into(), 1)]);
    let units = business_units::list(&ctx(&w.db, &hr)).await.unwrap();
    assert_eq!(units.items[0].active_employee_count, 1);
    assert_eq!(w.audits("people.business_unit.create").await, 1);
    assert_eq!(w.audits("people.grade.create").await, 2);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_value_in_use_is_switched_off_never_deleted_and_not_offered_again() {
    let w = World::new().await;
    let retail = w
        .unit(w.hr, &unit_input("RETAIL", None, true))
        .await
        .unwrap();
    let senior = w.grade(w.hr, &grade_input("G-SR", 1, true)).await.unwrap();
    w.change(
        w.hr,
        w.a1,
        past(),
        &[
            (EmploymentField::BusinessUnit, retail.id),
            (EmploymentField::Grade, senior.id),
        ],
    )
    .await
    .unwrap();
    // A waiting change of A2 to the unit, due in ten days.
    let soon = today(&w.db).await.checked_add_days(Days::new(10)).unwrap();
    let waiting = w
        .change(
            w.hr,
            w.a2,
            soon,
            &[(EmploymentField::BusinessUnit, retail.id)],
        )
        .await
        .unwrap();
    assert_eq!(waiting.status, EmploymentChangeStatus::Scheduled);

    let hr = caller(w.hr);
    let in_use = business_units::delete(&ctx(&w.db, &hr), &meta(), retail.id)
        .await
        .unwrap_err();
    assert_eq!(
        first_problem(&in_use),
        (ErrorCode::Conflict, "id", "IN_USE")
    );
    let in_use = grades::delete(&ctx(&w.db, &hr), &meta(), senior.id)
        .await
        .unwrap_err();
    assert_eq!(
        first_problem(&in_use),
        (ErrorCode::Conflict, "id", "IN_USE")
    );

    // Switched off: the file keeps it, a new move or a new file is refused.
    let off = business_units::update(
        &ctx(&w.db, &hr),
        &meta(),
        retail.id,
        &unit_input("RETAIL", None, false),
    )
    .await
    .unwrap();
    assert!(!off.active);
    grades::update(
        &ctx(&w.db, &hr),
        &meta(),
        senior.id,
        &grade_input("G-SR", 1, false),
    )
    .await
    .unwrap();
    let a1 = employees::get(&ctx(&w.db, &hr), w.a1).await.unwrap();
    assert_eq!(a1.business_unit_id, Some(retail.id));
    let refused = w
        .change(w.hr, w.a2, past(), &[(EmploymentField::Grade, senior.id)])
        .await
        .unwrap_err();
    assert_eq!(
        first_problem(&refused),
        (ErrorCode::Conflict, "changes[0].value", "VALUE_INACTIVE")
    );
    let refused = employees::create(
        &ctx(&w.db, &hr),
        &meta(),
        &new_employee("NEW-1", w.entity, Some(retail.id), Some(senior.id)),
    )
    .await
    .unwrap_err();
    let fields: Vec<_> = refused
        .details
        .iter()
        .map(|d| (d.field.as_str(), d.code.as_str()))
        .collect();
    assert_eq!(
        fields,
        [("business_unit_id", "INACTIVE"), ("grade_id", "INACTIVE")]
    );

    // The waiting change fails on its day with its cause; nothing is half done.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let ran = employment_changes::apply_due(&mut tx, soon, &people::service_dates::NothingFollows)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!((ran.applied, ran.failed), (0, 1));
    let a2 = employment_changes::list(&ctx(&w.db, &hr), w.a2)
        .await
        .unwrap();
    assert_eq!(a2.current.business_unit_id, None);
    assert_eq!(
        a2.items[0].failure_code,
        Some(EmploymentChangeFailure::ValueInactive)
    );

    // Switched on again it is offered again; an unused value is deleted.
    let unused = w.grade(w.hr, &grade_input("G-X", 9, true)).await.unwrap();
    grades::delete(&ctx(&w.db, &hr), &meta(), unused.id)
        .await
        .unwrap();
    grades::update(
        &ctx(&w.db, &hr),
        &meta(),
        senior.id,
        &grade_input("G-SR", 1, true),
    )
    .await
    .unwrap();
    w.change(w.hr, w.a2, past(), &[(EmploymentField::Grade, senior.id)])
        .await
        .unwrap();
    assert_eq!(w.audits("people.business_unit.update").await, 1);
    assert_eq!(w.audits("people.grade.update").await, 2);
    assert_eq!(w.audits("people.grade.delete").await, 1);
    w.db.drop_database().await;
}

#[tokio::test]
async fn codes_are_unique_and_a_manager_is_an_active_employee_of_the_company() {
    let w = World::new().await;
    w.unit(w.hr, &unit_input("RETAIL", None, true))
        .await
        .unwrap();
    let twice = w
        .unit(w.hr, &unit_input("RETAIL", None, true))
        .await
        .unwrap_err();
    assert_eq!(
        first_problem(&twice),
        (ErrorCode::Conflict, "code", "DUPLICATE")
    );
    w.grade(w.hr, &grade_input("G1", 1, true)).await.unwrap();
    let twice = w
        .grade(w.hr, &grade_input("G1", 2, true))
        .await
        .unwrap_err();
    assert_eq!(
        first_problem(&twice),
        (ErrorCode::Conflict, "code", "DUPLICATE")
    );

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE employees SET status = 'INACTIVE', end_date = DATE '2024-01-31' WHERE tenant_id = $1 AND id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.a2)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let gone = w
        .unit(w.hr, &unit_input("WHOLESALE", Some(w.a2), true))
        .await
        .unwrap_err();
    assert_eq!(
        first_problem(&gone),
        (
            ErrorCode::ValidationFailed,
            "manager_employee_id",
            "INACTIVE"
        )
    );
    let nobody = w
        .unit(w.hr, &unit_input("WHOLESALE", Some(Uuid::now_v7()), true))
        .await
        .unwrap_err();
    assert_eq!(
        first_problem(&nobody),
        (
            ErrorCode::ValidationFailed,
            "manager_employee_id",
            "INVALID_REFERENCE"
        )
    );
    w.db.drop_database().await;
}

/// The names are configuration every reader of the list needs; the people behind them follow the
/// reader's own reach. Changing them needs the write right for the whole company.
#[tokio::test]
async fn a_narrow_reader_sees_managers_and_counts_only_within_his_reach() {
    let w = World::new().await;
    let retail = w
        .unit(w.hr, &unit_input("RETAIL", Some(w.boss), true))
        .await
        .unwrap();
    for employee in [w.boss, w.a1] {
        w.change(
            w.hr,
            employee,
            past(),
            &[(EmploymentField::BusinessUnit, retail.id)],
        )
        .await
        .unwrap();
    }
    let reader = w
        .narrow("sales_reader", DataScope::OrgUnit(w.sales), false)
        .await;
    let as_reader = caller(reader);
    let units = business_units::list(&ctx(&w.db, &as_reader)).await.unwrap();
    assert!(units.limited);
    let seen = &units.items[0];
    assert_eq!(seen.manager, None, "BOSS is outside the sales unit");
    assert_eq!(seen.active_employee_count, 1, "only A1 is within reach");
    let hr = caller(w.hr);
    let full = business_units::list(&ctx(&w.db, &hr)).await.unwrap();
    assert_eq!(full.items[0].active_employee_count, 2);
    assert_eq!(full.items[0].manager.as_ref().map(|m| m.id), Some(w.boss));
    assert!(grades::list(&ctx(&w.db, &as_reader)).await.unwrap().limited);

    let writer = w
        .narrow("sales_writer", DataScope::OrgUnit(w.sales), true)
        .await;
    let as_writer = caller(writer);
    let refusals = [
        business_units::create(
            &ctx(&w.db, &as_writer),
            &meta(),
            &unit_input("X", None, true),
        )
        .await
        .err(),
        business_units::update(
            &ctx(&w.db, &as_writer),
            &meta(),
            retail.id,
            &unit_input("RETAIL", None, false),
        )
        .await
        .err(),
        business_units::delete(&ctx(&w.db, &as_writer), &meta(), retail.id)
            .await
            .err(),
        grades::create(&ctx(&w.db, &as_writer), &meta(), &grade_input("G", 1, true))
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
    let retail = w
        .unit(w.hr, &unit_input("RETAIL", Some(w.boss), true))
        .await
        .unwrap();
    let senior = w.grade(w.hr, &grade_input("G-SR", 1, true)).await.unwrap();
    let (other, other_hr, other_entity) = company(&w.db).await;
    let other_unit = insert_unit(&w.db, other, "Other", None).await;
    let stranger = insert_employee(&w.db, other, other_entity, "X-1", other_unit).await;
    let theirs = caller(other_hr);
    let their_ctx = ctx(&w.db, &theirs);

    assert!(
        business_units::list(&their_ctx)
            .await
            .unwrap()
            .items
            .is_empty()
    );
    assert!(grades::list(&their_ctx).await.unwrap().items.is_empty());
    let not_found = [
        business_units::update(&their_ctx, &meta(), retail.id, &unit_input("R", None, true))
            .await
            .err(),
        business_units::delete(&their_ctx, &meta(), retail.id)
            .await
            .err(),
        grades::update(&their_ctx, &meta(), senior.id, &grade_input("G", 1, true))
            .await
            .err(),
        grades::delete(&their_ctx, &meta(), senior.id).await.err(),
    ];
    for (index, error) in not_found.into_iter().enumerate() {
        assert_eq!(error.unwrap().code, ErrorCode::NotFound, "call {index}");
    }
    // Our ids are unknown values on their side.
    let refused = employment_changes::create(
        &their_ctx,
        &meta(),
        stranger,
        &EmploymentChangeInput {
            effective_date: CivilDate::from_naive(past()),
            reason: "Cross-company probe".into(),
            changes: vec![
                EmploymentFieldRequest {
                    field: EmploymentField::BusinessUnit,
                    value: Some(retail.id),
                },
                EmploymentFieldRequest {
                    field: EmploymentField::Grade,
                    value: Some(senior.id),
                },
            ],
        },
        &people::service_dates::NothingFollows,
    )
    .await
    .unwrap_err();
    let codes: Vec<_> = refused.details.iter().map(|d| d.code.as_str()).collect();
    assert_eq!(codes, ["INVALID_REFERENCE", "INVALID_REFERENCE"]);
    let refused = business_units::create(&their_ctx, &meta(), &unit_input("R", Some(w.boss), true))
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
    let refused = employees::create(
        &their_ctx,
        &meta(),
        &new_employee("X-2", other_entity, Some(retail.id), None),
    )
    .await
    .unwrap_err();
    assert_eq!(
        first_problem(&refused),
        (
            ErrorCode::ValidationFailed,
            "business_unit_id",
            "INVALID_REFERENCE"
        )
    );
    // Nothing of ours moved.
    let hr = caller(w.hr);
    let ours = business_units::list(&ctx(&w.db, &hr)).await.unwrap();
    assert_eq!(ours.items.len(), 1);
    assert!(ours.items[0].active);
    w.db.drop_database().await;
}
