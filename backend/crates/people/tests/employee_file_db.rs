//! T-0200: the employee file on a real PostgreSQL (TestDb, RLS, real roles) with a synthetic key.
//! Private data: encrypted at rest, its own right, every opening audited without values. Dated
//! changes: at once or on their day, once, with a cause when they cannot be done. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{
    AccessControl, Caller, DataScope, DefaultRole, Grants, GrantsFuture, Permission, Principal,
    Registry, RoleAccess,
};
use audit::RequestMeta;
use chrono::{Days, NaiveDate};
use db::TenantTx;
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, PageRequest, TenantContext};
use people::Ctx;
use people::contact::{self, EmployeeContactInput};
use people::dependants::{self, DependantInput, DependantPurpose, DependantRelationship};
use people::emergency::{self, EmergencyContactInput, EmergencyRelationship};
use people::employment_changes::{
    self, EmploymentChange, EmploymentChangeFailure, EmploymentChangeInput, EmploymentChangeStatus,
    EmploymentField, EmploymentFieldRequest, Ran,
};
use people::events::{self, EmploymentEventType};
use people::home::{self, EmployeeHomeInput, HomeCountryAddress, NationalAddress};
use people::qualifications::{self, QualificationInput, QualificationLevel};
use people::work_locations::{self, WorkLocationInput, WorkLocationStatus};
use secrets::{Keyring, LocalKek};
use uuid::Uuid;

const REGISTRY: Registry = Registry::new(&[access::PERMISSIONS, people::PERMISSIONS]);
static ACCESS: RoleAccess = RoleAccess;

/// The ordinary file rights without the right on private data.
struct FileOnly;

impl AccessControl for FileOnly {
    fn grants<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _principal: &'a Principal,
        permission: Permission,
    ) -> GrantsFuture<'a> {
        let allowed = permission == people::EMPLOYEE_READ || permission == people::EMPLOYEE_WRITE;
        Box::pin(async move {
            Ok(if allowed {
                Grants::new([DataScope::All])
            } else {
                Grants::none()
            })
        })
    }
}

struct Company {
    tenant: TenantContext,
    hr: Principal,
    legal_entity: Uuid,
    unit: Uuid,
}

impl Company {
    async fn new(db: &TestDb) -> Company {
        let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
        let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
        let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
        let legal_entity = sqlx::query_scalar(
            "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Entity') RETURNING id",
        )
        .bind(tenant.tenant_id.as_uuid())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let unit = sqlx::query_scalar(
            "INSERT INTO org_units (tenant_id, name_ar, name_en) VALUES ($1, 'وحدة', 'Unit') RETURNING id",
        )
        .bind(tenant.tenant_id.as_uuid())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        Company {
            tenant,
            hr,
            legal_entity,
            unit,
        }
    }

    async fn employee(&self, db: &TestDb, code: &str) -> Uuid {
        let mut tx = db.app_user().begin_tenant(&self.tenant).await.unwrap();
        let id = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
               family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2025-01-01', $3) \
             RETURNING id",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .bind(code)
        .bind(self.legal_entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    async fn sql(&self, db: &TestDb, statement: &'static str, id: Uuid) {
        let mut tx = db.app_user().begin_tenant(&self.tenant).await.unwrap();
        sqlx::query(statement)
            .bind(self.tenant.tenant_id.as_uuid())
            .bind(id)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    /// The audit rows of the private data: (action, after) in order.
    async fn personal_audit(&self, db: &TestDb) -> Vec<(String, String)> {
        let mut tx = db.app_user().begin_tenant(&self.tenant).await.unwrap();
        sqlx::query_as(
            "SELECT action, concat(before_data, after_data) FROM audit_events \
             WHERE tenant_id = $1 AND action LIKE 'people.personal.%' ORDER BY occurred_at, id",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .fetch_all(&mut *tx)
        .await
        .unwrap()
    }

    /// One run of the job on `day`, as the worker.
    async fn run(&self, db: &TestDb, day: NaiveDate) -> Ran {
        let mut tx = db.app_worker().begin_tenant(&self.tenant).await.unwrap();
        let ran = employment_changes::apply_due(&mut tx, day).await.unwrap();
        tx.commit().await.unwrap();
        ran
    }
}

fn keyring() -> Keyring {
    Keyring::new(Arc::new(LocalKek::for_tests(7)))
}

fn meta() -> RequestMeta {
    RequestMeta {
        request_id: Some(Uuid::now_v7()),
        ip: None,
    }
}

/// `$ctx` = the services' context of `$principal` with the rights of `$access`.
macro_rules! context {
    ($ctx:ident, $db:expr, $keyring:expr, $principal:expr, $access:expr) => {
        let caller = Caller {
            principal: $principal,
            access: $access,
        };
        let $ctx = Ctx {
            database: $db.app_user(),
            keyring: Some(&$keyring),
            caller: &caller,
        };
    };
}

async fn today(db: &TestDb) -> NaiveDate {
    sqlx::query_scalar("SELECT (now() AT TIME ZONE 'Asia/Riyadh')::date")
        .fetch_one(db.migrator())
        .await
        .unwrap()
}

fn after(day: NaiveDate, days: u64) -> NaiveDate {
    day.checked_add_days(Days::new(days)).unwrap()
}

fn to(field: EmploymentField, value: Option<Uuid>) -> EmploymentFieldRequest {
    EmploymentFieldRequest { field, value }
}

fn moving(day: NaiveDate, changes: &[EmploymentFieldRequest]) -> EmploymentChangeInput {
    EmploymentChangeInput {
        effective_date: CivilDate::from_naive(day),
        reason: "Branch opening".to_owned(),
        changes: changes.to_vec(),
    }
}

fn location(code: &str) -> WorkLocationInput {
    WorkLocationInput {
        code: Some(code.to_owned()),
        name_ar: "فرع تجريبي".to_owned(),
        name_en: "Synthetic branch".to_owned(),
        city: Some("Jeddah".to_owned()),
        status: WorkLocationStatus::Active,
    }
}

fn sibling() -> EmergencyContactInput {
    EmergencyContactInput {
        name: "Synthetic Sibling".to_owned(),
        relationship: EmergencyRelationship::Sibling,
        phone: "+966 500 000 002".to_owned(),
        second_phone: None,
        call_order: 1,
    }
}

fn child() -> DependantInput {
    DependantInput {
        name: "Synthetic Child".to_owned(),
        relationship: DependantRelationship::Son,
        identity_number: Some("1000000009".to_owned()),
        birth_date: None,
        purposes: vec![DependantPurpose::MedicalInsurance],
    }
}

fn home_input() -> EmployeeHomeInput {
    EmployeeHomeInput {
        personal_email: Some("Private.Person@Example.test".to_owned()),
        national_address: Some(NationalAddress {
            street: Some("Secret Street".to_owned()),
            postal_code: Some("12345".to_owned()),
            ..NationalAddress::default()
        }),
        home_country_address: Some(HomeCountryAddress {
            country: "EGY".to_owned(),
            city: None,
            address: "Hidden House".to_owned(),
        }),
    }
}

#[track_caller]
fn refused(result: Result<EmploymentChange, AppError>, code: ErrorCode, detail: &str) {
    let error = result.expect_err(detail);
    assert_eq!(error.code, code, "{detail}");
    assert_eq!(error.details[0].code, detail);
}

#[tokio::test]
async fn private_data_is_encrypted_audited_without_values_and_readable_again() {
    let db = TestDb::create().await;
    let company = Company::new(&db).await;
    let employee = company.employee(&db, "E-1").await;
    let keyring = keyring();
    context!(ctx, db, keyring, company.hr, &ACCESS);

    let empty = home::get(&ctx, &meta(), employee).await.unwrap();
    assert!(empty.personal_email.is_none() && empty.national_address.is_none());
    let saved = home::update(&ctx, &meta(), employee, &home_input())
        .await
        .unwrap();
    assert_eq!(
        saved.personal_email.as_deref(),
        Some("private.person@example.test")
    );
    assert_eq!(home::get(&ctx, &meta(), employee).await.unwrap(), saved);
    // The same values again: nothing changes, nothing is recorded.
    home::update(&ctx, &meta(), employee, &home_input())
        .await
        .unwrap();

    let contact = emergency::create(&ctx, &meta(), employee, &sibling())
        .await
        .unwrap();
    assert_eq!(contact.phone, "+966500000002");
    let dependant = dependants::create(&ctx, &meta(), employee, &child())
        .await
        .unwrap();
    let contacts = emergency::list(&ctx, &meta(), employee).await.unwrap();
    assert_eq!(contacts.items, vec![contact.clone()]);
    let family = dependants::list(&ctx, &meta(), employee).await.unwrap();
    assert_eq!(family.items, vec![dependant.clone()]);
    let mut renamed = child();
    renamed.name = "Renamed Child".to_owned();
    dependants::update(&ctx, &meta(), employee, dependant.id, &renamed)
        .await
        .unwrap();
    let bytes: Vec<Vec<u8>> = {
        let mut tx = db.app_user().begin_tenant(&company.tenant).await.unwrap();
        sqlx::query_scalar(
            "SELECT personal_email_enc || national_address_enc || home_country_address_enc \
               FROM employee_private_details \
             UNION ALL SELECT name_enc || identity_number_enc FROM employee_dependants \
             UNION ALL SELECT name_enc || phone_enc FROM employee_emergency_contacts",
        )
        .fetch_all(&mut *tx)
        .await
        .unwrap()
    };
    assert_eq!(bytes.len(), 3);
    emergency::delete(&ctx, &meta(), employee, contact.id)
        .await
        .unwrap();

    let log = company.personal_audit(&db).await;
    let actions: Vec<&str> = log.iter().map(|(action, _)| action.as_str()).collect();
    assert_eq!(
        actions,
        [
            "people.personal.view",
            "people.personal.update",
            "people.personal.view",
            "people.personal.create",
            "people.personal.create",
            "people.personal.view",
            "people.personal.view",
            "people.personal.update",
            "people.personal.delete",
        ]
    );
    assert!(log[1].1.contains("HOME") && log[1].1.contains("national_address"));
    assert!(log[6].1.contains("DEPENDANTS"));

    // What the audit log and the encrypted columns hold.
    let mut stored: Vec<String> = log.into_iter().map(|(_, value)| value).collect();
    stored.extend(
        bytes
            .iter()
            .map(|bytes| String::from_utf8_lossy(bytes).into_owned()),
    );
    for secret in [
        "private.person",
        "Secret Street",
        "Hidden House",
        "Synthetic Sibling",
        "500000002",
        "Synthetic Child",
        "Renamed Child",
        "1000000009",
    ] {
        assert!(
            stored.iter().all(|text| !text.contains(secret)),
            "a private value is readable"
        );
    }
    db.drop_database().await;
}

#[tokio::test]
async fn file_rights_alone_do_not_open_private_data() {
    let db = TestDb::create().await;
    let company = Company::new(&db).await;
    let employee = company.employee(&db, "E-1").await;
    let keyring = keyring();
    context!(ctx, db, keyring, company.hr, &FileOnly);
    let meta = meta();
    let id = Uuid::now_v7();
    let refusals = [
        home::get(&ctx, &meta, employee).await.err(),
        home::update(&ctx, &meta, employee, &home_input())
            .await
            .err(),
        emergency::list(&ctx, &meta, employee).await.err(),
        emergency::create(&ctx, &meta, employee, &sibling())
            .await
            .err(),
        emergency::update(&ctx, &meta, employee, id, &sibling())
            .await
            .err(),
        emergency::delete(&ctx, &meta, employee, id).await.err(),
        dependants::list(&ctx, &meta, employee).await.err(),
        dependants::create(&ctx, &meta, employee, &child())
            .await
            .err(),
        dependants::update(&ctx, &meta, employee, id, &child())
            .await
            .err(),
        dependants::delete(&ctx, &meta, employee, id).await.err(),
    ];
    for (index, error) in refusals.into_iter().enumerate() {
        assert_eq!(error.unwrap().code, ErrorCode::Forbidden, "call {index}");
    }
    assert!(company.personal_audit(&db).await.is_empty());
    // The ordinary parts are open.
    contact::get(&ctx, employee).await.unwrap();
    qualifications::list(&ctx, employee).await.unwrap();
    employment_changes::list(&ctx, employee).await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn another_company_sees_and_changes_nothing() {
    let db = TestDb::create().await;
    let company = Company::new(&db).await;
    let employee = company.employee(&db, "E-1").await;
    let other = Company::new(&db).await;
    let stranger = other.employee(&db, "X-1").await;
    let keyring = keyring();
    let meta = meta();
    let day = today(&db).await;
    context!(ours, db, keyring, company.hr, &ACCESS);
    let contact = emergency::create(&ours, &meta, employee, &sibling())
        .await
        .unwrap();
    let dependant = dependants::create(&ours, &meta, employee, &child())
        .await
        .unwrap();
    let branch = work_locations::create(&ours, &meta, &location("JED"))
        .await
        .unwrap();
    let waiting = employment_changes::create(
        &ours,
        &meta,
        employee,
        &moving(
            after(day, 5),
            &[to(EmploymentField::WorkLocation, Some(branch.id))],
        ),
    )
    .await
    .unwrap();

    context!(theirs, db, keyring, other.hr, &ACCESS);
    let wanted = moving(day, &[to(EmploymentField::WorkLocation, Some(branch.id))]);
    let refusals = [
        home::get(&theirs, &meta, employee).await.err(),
        home::update(&theirs, &meta, employee, &home_input())
            .await
            .err(),
        contact::get(&theirs, employee).await.err(),
        emergency::list(&theirs, &meta, employee).await.err(),
        emergency::update(&theirs, &meta, employee, contact.id, &sibling())
            .await
            .err(),
        // His own employee with our row id.
        emergency::update(&theirs, &meta, stranger, contact.id, &sibling())
            .await
            .err(),
        emergency::delete(&theirs, &meta, stranger, contact.id)
            .await
            .err(),
        dependants::update(&theirs, &meta, stranger, dependant.id, &child())
            .await
            .err(),
        dependants::delete(&theirs, &meta, stranger, dependant.id)
            .await
            .err(),
        qualifications::list(&theirs, employee).await.err(),
        work_locations::update(&theirs, &meta, branch.id, &location("JED"))
            .await
            .err(),
        employment_changes::list(&theirs, employee).await.err(),
        employment_changes::create(&theirs, &meta, employee, &wanted)
            .await
            .err(),
        employment_changes::cancel(&theirs, &meta, stranger, waiting.id)
            .await
            .err(),
    ];
    for (index, error) in refusals.into_iter().enumerate() {
        assert_eq!(error.unwrap().code, ErrorCode::NotFound, "call {index}");
    }
    // Our work location is no work location of theirs.
    refused(
        employment_changes::create(&theirs, &meta, stranger, &wanted).await,
        ErrorCode::ValidationFailed,
        "INVALID_REFERENCE",
    );
    assert!(
        work_locations::list(&theirs)
            .await
            .unwrap()
            .items
            .is_empty()
    );
    let first = PageRequest::new(None, None).unwrap();
    let page = employment_changes::page(&theirs, None, &first)
        .await
        .unwrap();
    assert!(page.items.is_empty());
    // Their job does not touch our waiting change.
    assert_eq!(other.run(&db, after(day, 30)).await, Ran::default());
    db.drop_database().await;
}

#[tokio::test]
async fn contact_qualifications_and_limits() {
    let db = TestDb::create().await;
    let company = Company::new(&db).await;
    let first = company.employee(&db, "E-1").await;
    let second = company.employee(&db, "E-2").await;
    let keyring = keyring();
    let meta = meta();
    context!(ctx, db, keyring, company.hr, &ACCESS);
    let email = EmployeeContactInput {
        work_email: Some(" Staff@Example.test".to_owned()),
        ..EmployeeContactInput::default()
    };
    let saved = contact::update(&ctx, &meta, first, &email).await.unwrap();
    assert_eq!(saved.work_email.as_deref(), Some("staff@example.test"));
    let duplicate = contact::update(&ctx, &meta, second, &email)
        .await
        .unwrap_err();
    assert_eq!(duplicate.code, ErrorCode::Conflict);
    assert_eq!(duplicate.details[0].field, "work_email");
    // The address is free again when its owner left.
    company
        .sql(
            &db,
            "UPDATE employees SET status = 'INACTIVE', end_date = DATE '2026-01-31' WHERE tenant_id = $1 AND id = $2",
            first,
        )
        .await;
    contact::update(&ctx, &meta, second, &email).await.unwrap();
    let alone = EmployeeContactInput {
        work_phone_extension: Some("12".to_owned()),
        ..EmployeeContactInput::default()
    };
    assert!(contact::update(&ctx, &meta, second, &alone).await.is_err());

    let mut degree = QualificationInput {
        level: QualificationLevel::Bachelor,
        subject: "Accounting".to_owned(),
        institution: None,
        country: Some("SAU".to_owned()),
        obtained_on: Some("2020-06-01".parse().unwrap()),
        expires_on: None,
    };
    let saved = qualifications::create(&ctx, &meta, second, &degree)
        .await
        .unwrap();
    degree.expires_on = Some("2019-06-01".parse().unwrap());
    let error = qualifications::update(&ctx, &meta, second, saved.id, &degree)
        .await
        .unwrap_err();
    assert_eq!(error.details[0].code, "BEFORE_OBTAINED_ON");
    qualifications::delete(&ctx, &meta, second, saved.id)
        .await
        .unwrap();
    assert!(
        qualifications::list(&ctx, second)
            .await
            .unwrap()
            .items
            .is_empty()
    );

    let mut no_purpose = child();
    no_purpose.purposes.clear();
    let error = dependants::create(&ctx, &meta, second, &no_purpose)
        .await
        .unwrap_err();
    assert_eq!(error.details[0].field, "purposes");
    for _ in 0..emergency::MAX_CONTACTS {
        emergency::create(&ctx, &meta, second, &sibling())
            .await
            .unwrap();
    }
    let error = emergency::create(&ctx, &meta, second, &sibling())
        .await
        .unwrap_err();
    assert_eq!(error.details[0].code, "LIMIT_REACHED");
    db.drop_database().await;
}

#[tokio::test]
async fn a_change_up_to_today_is_done_at_once_with_its_reason() {
    let db = TestDb::create().await;
    let company = Company::new(&db).await;
    let employee = company.employee(&db, "E-1").await;
    let boss = company.employee(&db, "E-2").await;
    let keyring = keyring();
    let meta = meta();
    let day = today(&db).await;
    context!(ctx, db, keyring, company.hr, &ACCESS);
    let branch = work_locations::create(&ctx, &meta, &location("JED"))
        .await
        .unwrap();
    let done = employment_changes::create(
        &ctx,
        &meta,
        employee,
        &moving(
            day,
            &[
                to(EmploymentField::OrgUnit, Some(company.unit)),
                to(EmploymentField::WorkLocation, Some(branch.id)),
                to(EmploymentField::Manager, Some(boss)),
            ],
        ),
    )
    .await
    .unwrap();
    assert_eq!(done.status, EmploymentChangeStatus::Applied);
    assert_eq!(done.changes.len(), 3);
    let list = employment_changes::list(&ctx, employee).await.unwrap();
    assert_eq!(list.current.org_unit_id, Some(company.unit));
    assert_eq!(list.current.work_location_id, Some(branch.id));
    assert_eq!(list.current.manager_id, Some(boss));
    let history = events::list(&ctx, employee).await.unwrap().items;
    assert_eq!(history.len(), 2);
    for line in &history {
        assert_eq!(line.reason.as_deref(), Some("Branch opening"));
    }
    let transfer = history
        .iter()
        .find(|line| line.event_type == EmploymentEventType::Transfer)
        .unwrap();
    assert_eq!(transfer.changes.len(), 2);

    let unit = |value| [to(EmploymentField::OrgUnit, value)];
    // Earlier than the line just written: today's value is the later one.
    refused(
        employment_changes::create(
            &ctx,
            &meta,
            employee,
            &moving(NaiveDate::from_ymd_opt(2025, 2, 1).unwrap(), &unit(None)),
        )
        .await,
        ErrorCode::Conflict,
        "LATER_CHANGE",
    );
    refused(
        employment_changes::create(
            &ctx,
            &meta,
            employee,
            &moving(NaiveDate::from_ymd_opt(2024, 12, 31).unwrap(), &unit(None)),
        )
        .await,
        ErrorCode::ValidationFailed,
        "BEFORE_HIRE_DATE",
    );
    refused(
        employment_changes::create(
            &ctx,
            &meta,
            employee,
            &moving(day, &unit(Some(company.unit))),
        )
        .await,
        ErrorCode::ValidationFailed,
        "NO_CHANGE",
    );
    // The boss under his own employee, and an employee as his own manager.
    for (who, manager) in [(boss, employee), (boss, boss)] {
        refused(
            employment_changes::create(
                &ctx,
                &meta,
                who,
                &moving(day, &[to(EmploymentField::Manager, Some(manager))]),
            )
            .await,
            ErrorCode::Conflict,
            "MANAGER_CYCLE",
        );
    }
    // HR's own record.
    company
        .sql(
            &db,
            "UPDATE employees SET membership_id = (SELECT id FROM user_memberships WHERE tenant_id = $1) \
             WHERE tenant_id = $1 AND id = $2",
            boss,
        )
        .await;
    refused(
        employment_changes::create(&ctx, &meta, boss, &moving(day, &unit(Some(company.unit))))
            .await,
        ErrorCode::Conflict,
        "OWN_RECORD",
    );
    db.drop_database().await;
}

#[tokio::test]
async fn a_change_ahead_is_done_once_on_its_day() {
    let db = TestDb::create().await;
    let company = Company::new(&db).await;
    let employee = company.employee(&db, "E-1").await;
    let keyring = keyring();
    let meta = meta();
    let day = today(&db).await;
    let opening = after(day, 10);
    context!(ctx, db, keyring, company.hr, &ACCESS);
    let wanted = moving(opening, &[to(EmploymentField::OrgUnit, Some(company.unit))]);
    let waiting = employment_changes::create(&ctx, &meta, employee, &wanted)
        .await
        .unwrap();
    assert_eq!(waiting.status, EmploymentChangeStatus::Scheduled);
    refused(
        employment_changes::create(&ctx, &meta, employee, &wanted).await,
        ErrorCode::Conflict,
        "ALREADY_WAITING",
    );
    let list = employment_changes::list(&ctx, employee).await.unwrap();
    assert_eq!(list.current.org_unit_id, None);
    let mut tx = db.app_user().begin_tenant(&company.tenant).await.unwrap();
    assert!(
        jobs::schedule_exists(&mut tx, &employment_changes::SCHEDULE)
            .await
            .unwrap()
    );
    drop(tx);

    assert_eq!(company.run(&db, after(day, 9)).await, Ran::default());
    let once = Ran {
        applied: 1,
        failed: 0,
    };
    assert_eq!(company.run(&db, opening).await, once);
    assert_eq!(company.run(&db, opening).await, Ran::default());
    let list = employment_changes::list(&ctx, employee).await.unwrap();
    assert_eq!(list.current.org_unit_id, Some(company.unit));
    assert_eq!(list.items[0].status, EmploymentChangeStatus::Applied);
    let history = events::list(&ctx, employee).await.unwrap().items;
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].effective_date.as_naive(), opening);
    assert_eq!(history[0].reason.as_deref(), Some("Branch opening"));
    // Decided: it cannot be cancelled any more.
    refused(
        employment_changes::cancel(&ctx, &meta, employee, waiting.id).await,
        ErrorCode::Conflict,
        "NOT_SCHEDULED",
    );
    db.drop_database().await;
}

#[tokio::test]
async fn a_cancelled_change_is_not_done_and_a_failed_one_says_why() {
    let db = TestDb::create().await;
    let company = Company::new(&db).await;
    let cancelled = company.employee(&db, "E-1").await;
    let left = company.employee(&db, "E-2").await;
    let led = company.employee(&db, "E-3").await;
    let boss = company.employee(&db, "E-4").await;
    let keyring = keyring();
    let meta = meta();
    let opening = after(today(&db).await, 10);
    context!(ctx, db, keyring, company.hr, &ACCESS);
    let unit = to(EmploymentField::OrgUnit, Some(company.unit));
    let first = employment_changes::create(&ctx, &meta, cancelled, &moving(opening, &[unit]))
        .await
        .unwrap();
    employment_changes::cancel(&ctx, &meta, cancelled, first.id)
        .await
        .unwrap();
    employment_changes::create(&ctx, &meta, left, &moving(opening, &[unit]))
        .await
        .unwrap();
    employment_changes::create(
        &ctx,
        &meta,
        led,
        &moving(opening, &[unit, to(EmploymentField::Manager, Some(boss))]),
    )
    .await
    .unwrap();
    for person in [left, boss] {
        company
            .sql(
                &db,
                "UPDATE employees SET status = 'INACTIVE', end_date = DATE '2026-01-31' \
                 WHERE tenant_id = $1 AND id = $2",
                person,
            )
            .await;
    }
    let both_failed = Ran {
        applied: 0,
        failed: 2,
    };
    assert_eq!(company.run(&db, opening).await, both_failed);
    assert_eq!(company.run(&db, opening).await, Ran::default());

    let one = PageRequest::new(Some(1), None).unwrap();
    let failed = Some(EmploymentChangeStatus::Failed);
    let page = employment_changes::page(&ctx, failed, &one).await.unwrap();
    let cursor = page.page.next_cursor().map(str::to_owned);
    let rest = PageRequest::new(Some(1), cursor).unwrap();
    let next = employment_changes::page(&ctx, failed, &rest).await.unwrap();
    assert!(!next.page.has_more());
    let found: Vec<(Uuid, Option<EmploymentChangeFailure>)> = page
        .items
        .iter()
        .chain(&next.items)
        .map(|change| (change.employee.id, change.failure_code))
        .collect();
    assert_eq!(found.len(), 2);
    assert!(found.contains(&(left, Some(EmploymentChangeFailure::EmployeeInactive))));
    assert!(found.contains(&(led, Some(EmploymentChangeFailure::ManagerInactive))));
    // Nothing is half changed: the unit of the failed change was not moved either.
    for person in [cancelled, left, led] {
        let list = employment_changes::list(&ctx, person).await.unwrap();
        assert_eq!(list.current.org_unit_id, None);
        assert!(events::list(&ctx, person).await.unwrap().items.is_empty());
    }
    db.drop_database().await;
}

#[tokio::test]
async fn an_archived_location_takes_nobody_new() {
    let db = TestDb::create().await;
    let company = Company::new(&db).await;
    let employee = company.employee(&db, "E-1").await;
    let keyring = keyring();
    let meta = meta();
    let day = today(&db).await;
    context!(ctx, db, keyring, company.hr, &ACCESS);
    let branch = work_locations::create(&ctx, &meta, &location("JED"))
        .await
        .unwrap();
    let duplicate = work_locations::create(&ctx, &meta, &location("JED"))
        .await
        .unwrap_err();
    assert_eq!(duplicate.details[0].field, "code");
    let mut archived = location("JED");
    archived.status = WorkLocationStatus::Archived;
    work_locations::update(&ctx, &meta, branch.id, &archived)
        .await
        .unwrap();
    refused(
        employment_changes::create(
            &ctx,
            &meta,
            employee,
            &moving(day, &[to(EmploymentField::WorkLocation, Some(branch.id))]),
        )
        .await,
        ErrorCode::Conflict,
        "WORK_LOCATION_ARCHIVED",
    );
    db.drop_database().await;
}
