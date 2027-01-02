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
use files::{FileAction, FileOwner};
use kernel::{AppError, CivilDate, ErrorCode, Money, PageRequest, TenantContext};
use people::Ctx;
use people::contact::{self, EmployeeContactInput};
use people::contracts::{self, ContractInput, ContractType};
use people::dependants::{self, DependantInput, DependantPurpose, DependantRelationship};
use people::emergency::{self, EmergencyContactInput, EmergencyRelationship};
use people::employees::{self, Employee, EmployeeInput};
use people::employment_changes::{
    self, EmploymentChange, EmploymentChangeFailure, EmploymentChangeInput, EmploymentChangeStatus,
    EmploymentField, EmploymentFieldRequest, Ran,
};
use people::events::{self, EmploymentEventType};
use people::home::{self, EmployeeHomeInput, HomeCountryAddress, NationalAddress};
use people::papers::{CHANGE_PAPER, ChangePapers, EVENT_PAPER, EventPapers};
use people::positions::{self, PositionInput};
use people::qualifications::{self, QualificationInput, QualificationLevel};
use people::service_dates::NothingFollows;
use people::work_locations::{self, WorkLocationInput, WorkLocationStatus};
use secrets::{Keyring, LocalKek};
use uuid::Uuid;

const REGISTRY: Registry = Registry::new(&[access::PERMISSIONS, people::PERMISSIONS]);
static ACCESS: RoleAccess = RoleAccess;

/// May change employees, may not view them.
struct WriteOnly;

impl AccessControl for WriteOnly {
    fn grants<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _principal: &'a Principal,
        permission: Permission,
    ) -> GrantsFuture<'a> {
        let allowed = permission == people::EMPLOYEE_WRITE;
        Box::pin(async move {
            Ok(if allowed {
                Grants::new([DataScope::All])
            } else {
                Grants::none()
            })
        })
    }
}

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
        let ran =
            employment_changes::apply_due(&mut tx, day, &people::service_dates::NothingFollows)
                .await
                .unwrap();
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
        area_id: None,
        time_zone: None,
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
        &people::service_dates::NothingFollows,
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
        work_locations::update(
            &theirs,
            &meta,
            branch.id,
            &location("JED"),
            &people::service_dates::NothingFollows,
        )
        .await
        .err(),
        employment_changes::list(&theirs, employee).await.err(),
        employment_changes::create(
            &theirs,
            &meta,
            employee,
            &wanted,
            &people::service_dates::NothingFollows,
        )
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
        employment_changes::create(
            &theirs,
            &meta,
            stranger,
            &wanted,
            &people::service_dates::NothingFollows,
        )
        .await,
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
        &people::service_dates::NothingFollows,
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
            &people::service_dates::NothingFollows,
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
            &people::service_dates::NothingFollows,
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
            &people::service_dates::NothingFollows,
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
                &people::service_dates::NothingFollows,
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
        employment_changes::create(
            &ctx,
            &meta,
            boss,
            &moving(day, &unit(Some(company.unit))),
            &people::service_dates::NothingFollows,
        )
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
    let waiting = employment_changes::create(
        &ctx,
        &meta,
        employee,
        &wanted,
        &people::service_dates::NothingFollows,
    )
    .await
    .unwrap();
    assert_eq!(waiting.status, EmploymentChangeStatus::Scheduled);
    refused(
        employment_changes::create(
            &ctx,
            &meta,
            employee,
            &wanted,
            &people::service_dates::NothingFollows,
        )
        .await,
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
    let first = employment_changes::create(
        &ctx,
        &meta,
        cancelled,
        &moving(opening, &[unit]),
        &people::service_dates::NothingFollows,
    )
    .await
    .unwrap();
    employment_changes::cancel(&ctx, &meta, cancelled, first.id)
        .await
        .unwrap();
    employment_changes::create(
        &ctx,
        &meta,
        left,
        &moving(opening, &[unit]),
        &people::service_dates::NothingFollows,
    )
    .await
    .unwrap();
    employment_changes::create(
        &ctx,
        &meta,
        led,
        &moving(opening, &[unit, to(EmploymentField::Manager, Some(boss))]),
        &people::service_dates::NothingFollows,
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
    work_locations::update(
        &ctx,
        &meta,
        branch.id,
        &archived,
        &people::service_dates::NothingFollows,
    )
    .await
    .unwrap();
    refused(
        employment_changes::create(
            &ctx,
            &meta,
            employee,
            &moving(day, &[to(EmploymentField::WorkLocation, Some(branch.id))]),
            &people::service_dates::NothingFollows,
        )
        .await,
        ErrorCode::Conflict,
        "WORK_LOCATION_ARCHIVED",
    );
    db.drop_database().await;
}

/// The body that replaces `now` with the same values and says nothing about the placement.
fn same(now: &Employee) -> EmployeeInput {
    EmployeeInput {
        employee_code: now.employee_code.clone(),
        first_name_ar: now.first_name_ar.clone(),
        second_name_ar: None,
        third_name_ar: None,
        family_name_ar: now.family_name_ar.clone(),
        first_name_en: now.first_name_en.clone(),
        second_name_en: None,
        third_name_en: None,
        family_name_en: now.family_name_en.clone(),
        national_id: None,
        iqama_number: None,
        passport_number: None,
        iban: None,
        nationality: now.nationality.clone(),
        gender: now.gender,
        birth_date: None,
        mobile: None,
        hire_date: now.hire_date,
        legal_entity_id: now.legal_entity_id,
        org_unit_id: None,
        position_id: None,
        manager_id: None,
        work_location_id: None,
        business_unit_id: None,
        grade_id: None,
    }
}

/// T-0220: a replace keeps unit, position, manager and work location, and moves none of them.
#[tokio::test]
async fn a_replace_keeps_the_placement_and_refuses_to_move_anybody() {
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
    let post = PositionInput {
        title_ar: "محاسب".to_owned(),
        title_en: "Accountant".to_owned(),
        ssco_code: None,
    };
    let post = positions::create(&ctx, &meta, &post).await.unwrap();
    let placed = [
        to(EmploymentField::OrgUnit, Some(company.unit)),
        to(EmploymentField::Position, Some(post.id)),
        to(EmploymentField::Manager, Some(boss)),
        to(EmploymentField::WorkLocation, Some(branch.id)),
    ];
    // HR read the employee before this change was made.
    let mut input = same(&employees::get(&ctx, employee).await.unwrap());
    employment_changes::create(
        &ctx,
        &meta,
        employee,
        &moving(day, &placed),
        &people::service_dates::NothingFollows,
    )
    .await
    .unwrap();
    let wanted = employment_changes::list(&ctx, employee)
        .await
        .unwrap()
        .current;
    let history = events::list(&ctx, employee).await.unwrap().items.len();

    // Left out: kept, and the rest is saved.
    input.mobile = Some("+966500000001".to_owned());
    let saved = employees::update(&ctx, &meta, employee, &input, &NothingFollows)
        .await
        .unwrap();
    assert_eq!(saved.mobile.as_deref(), Some("+966500000001"));
    assert_eq!(saved.manager_id, Some(boss));

    // The present values: accepted.
    input.org_unit_id = Some(Some(company.unit));
    input.position_id = Some(Some(post.id));
    input.manager_id = Some(Some(boss));
    input.work_location_id = Some(Some(branch.id));
    employees::update(&ctx, &meta, employee, &input, &NothingFollows)
        .await
        .unwrap();

    // What the employee looked like before the change, null: every field refused, nothing saved.
    let mut stale = input.clone();
    stale.mobile = Some("+966500000002".to_owned());
    stale.org_unit_id = Some(None);
    stale.position_id = Some(None);
    stale.manager_id = Some(None);
    stale.work_location_id = Some(None);
    let error = employees::update(&ctx, &meta, employee, &stale, &NothingFollows)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    let details: Vec<(&str, &str)> = error
        .details
        .iter()
        .map(|d| (d.field.as_str(), d.code.as_str()))
        .collect();
    assert_eq!(
        details,
        [
            ("org_unit_id", "USE_EMPLOYMENT_CHANGE"),
            ("position_id", "USE_EMPLOYMENT_CHANGE"),
            ("manager_id", "USE_EMPLOYMENT_CHANGE"),
            ("work_location_id", "USE_EMPLOYMENT_CHANGE"),
        ]
    );
    // Another value is refused as well, and only its own field is named.
    let mut moved = input.clone();
    moved.manager_id = Some(Some(employee));
    let error = employees::update(&ctx, &meta, employee, &moved, &NothingFollows)
        .await
        .unwrap_err();
    assert_eq!(error.details.len(), 1);
    assert_eq!(error.details[0].field, "manager_id");

    let now = employees::get(&ctx, employee).await.unwrap();
    assert_eq!(now.mobile.as_deref(), Some("+966500000001"));
    let list = employment_changes::list(&ctx, employee).await.unwrap();
    assert_eq!(list.current, wanted);
    assert_eq!(
        events::list(&ctx, employee).await.unwrap().items.len(),
        history
    );

    // A new employee takes unit and manager at once, the work location with a change.
    let mut hired = same(&now);
    hired.employee_code = "E-3".to_owned();
    hired.manager_id = Some(Some(boss));
    hired.work_location_id = Some(Some(branch.id));
    let error = employees::create(&ctx, &meta, &hired).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(error.details[0].field, "work_location_id");
    hired.work_location_id = None;
    let hired = employees::create(&ctx, &meta, &hired).await.unwrap();
    assert_eq!(hired.manager_id, Some(boss));
    db.drop_database().await;
}

/// T-0220: a change names its old and new values, only for those who may view employees, and the
/// names stay out of the audit log.
#[tokio::test]
async fn a_change_names_its_values_for_those_who_may_see_them() {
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
    let post = PositionInput {
        title_ar: "محاسب".to_owned(),
        title_en: "Accountant".to_owned(),
        ssco_code: None,
    };
    let post = positions::create(&ctx, &meta, &post).await.unwrap();
    let placed = [
        to(EmploymentField::OrgUnit, Some(company.unit)),
        to(EmploymentField::Position, Some(post.id)),
        to(EmploymentField::Manager, Some(boss)),
        to(EmploymentField::WorkLocation, Some(branch.id)),
    ];
    let names = |change: &EmploymentChange| -> Vec<(Option<String>, Option<String>)> {
        change
            .changes
            .iter()
            .map(|c| {
                (
                    c.before_name.as_ref().map(|n| n.name_en.clone()),
                    c.after_name.as_ref().map(|n| n.name_en.clone()),
                )
            })
            .collect()
    };
    let some = |name: &str| Some(name.to_owned());
    let done = employment_changes::create(
        &ctx,
        &meta,
        employee,
        &moving(day, &placed),
        &people::service_dates::NothingFollows,
    )
    .await
    .unwrap();
    assert_eq!(
        names(&done),
        [
            (None, some("Unit")),
            (None, some("Accountant")),
            (None, some("Synthetic Employee")),
            (None, some("Synthetic branch")),
        ]
    );
    assert_eq!(done.changes[0].after_name.as_ref().unwrap().name_ar, "وحدة");

    // Without the read right: the ids he sent, no names. The same change is named for HR.
    let leave_unit = moving(after(day, 5), &[to(EmploymentField::OrgUnit, None)]);
    let leave_boss = moving(after(day, 6), &[to(EmploymentField::Manager, None)]);
    {
        context!(blind, db, keyring, company.hr, &WriteOnly);
        let waiting = employment_changes::create(
            &blind,
            &meta,
            employee,
            &leave_unit,
            &people::service_dates::NothingFollows,
        )
        .await
        .unwrap();
        assert_eq!(waiting.changes[0].before, Some(company.unit));
        assert_eq!(names(&waiting), [(None, None)]);
        let cancelled = employment_changes::cancel(&blind, &meta, employee, waiting.id)
            .await
            .unwrap();
        assert_eq!(names(&cancelled), [(None, None)]);
    }
    employment_changes::create(
        &ctx,
        &meta,
        employee,
        &leave_boss,
        &people::service_dates::NothingFollows,
    )
    .await
    .unwrap();
    let list = employment_changes::list(&ctx, employee).await.unwrap();
    assert_eq!(names(&list.items[0]), [(some("Synthetic Employee"), None)]);
    assert_eq!(names(&list.items[1]), [(some("Unit"), None)]);
    assert_eq!(names(&list.items[2]), names(&done));
    let first = PageRequest::new(None, None).unwrap();
    let page = employment_changes::page(&ctx, None, &first).await.unwrap();
    assert_eq!(names(&page.items[0]), names(&done));

    // Neither the audit log nor the stored change keeps a name.
    let mut tx = db.app_user().begin_tenant(&company.tenant).await.unwrap();
    let audited: Vec<String> = sqlx::query_scalar(
        "SELECT after_data::text FROM audit_events \
         WHERE tenant_id = $1 AND action LIKE 'people.employment_change.%'",
    )
    .bind(company.tenant.tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    let stored: Vec<String> = sqlx::query_scalar(
        "SELECT applied_changes::text FROM employment_changes \
         WHERE tenant_id = $1 AND applied_changes IS NOT NULL",
    )
    .bind(company.tenant.tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    drop(tx);
    assert_eq!((audited.len(), stored.len()), (4, 1));
    for text in audited.iter().chain(&stored) {
        assert!(text.contains("after") && !text.contains("name"), "{text}");
    }
    db.drop_database().await;
}

/// The answers of the files module's question for: open, check again, add, remove.
async fn paper_rights(
    db: &TestDb,
    owner: &dyn FileOwner,
    who: Principal,
    access: &dyn AccessControl,
    record: Uuid,
) -> [Result<(), ErrorCode>; 4] {
    let caller = Caller {
        principal: who,
        access,
    };
    let mut answers = [Ok(()); 4];
    for (answer, action) in answers.iter_mut().zip([
        FileAction::Open,
        FileAction::CheckAgain,
        FileAction::Attach,
        FileAction::Remove,
    ]) {
        let mut tx = db.app_user().begin_tenant(&who.tenant).await.unwrap();
        *answer = owner
            .authorize(&mut tx, &caller, record, action)
            .await
            .map_err(|error| error.code);
    }
    answers
}

/// T-0280 S7: a raise is told to chosen people, once, in the app and without an amount; the notice gives nobody a right.
async fn a_raise_is_told(
    db: &TestDb,
    company: &Company,
    staff: Principal,
    (employee, line): (Uuid, Uuid),
    other_line: Uuid,
) {
    use people::pay_change_notices::{
        PayChangeNotifyInput, PayChangeToldList, PayChangeToldState, notify,
    };

    let keyring = keyring();
    let link = async |who: Uuid, user: Principal| {
        let mut tx = db.app_user().begin_tenant(&company.tenant).await.unwrap();
        sqlx::query("UPDATE employees SET membership_id = $2 WHERE id = $1")
            .bind(who)
            .bind(user.membership_id)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    };
    let role = |role| member_with_role(db.migrator(), db.app_user(), company.tenant, role);
    let second = role(DefaultRole::HrAdmin).await;
    let reader = company.employee(db, "N-1").await;
    let nobody = company.employee(db, "N-2").await;
    link(employee, staff).await;
    link(reader, second).await;
    let tell =
        async |who: Principal, access: &dyn AccessControl, about: (Uuid, Uuid), ids: Vec<Uuid>| {
            context!(ctx, db, keyring, who, access);
            notify(
                &ctx,
                &meta(),
                about,
                &PayChangeNotifyInput { employee_ids: ids },
            )
            .await
        };
    let about = (employee, line);
    let code = |answer: Result<PayChangeToldList, AppError>| {
        let error = answer.unwrap_err();
        (
            error.code,
            error.details.first().map(|one| one.code.clone()),
        )
    };
    let hr = company.hr;
    let too_many = vec![reader; 51];
    for ids in [vec![], too_many] {
        let refused = code(tell(hr, &ACCESS, about, ids).await);
        assert_eq!(refused.1.as_deref(), Some("LENGTH"));
    }
    let unknown = code(tell(hr, &ACCESS, about, vec![reader, Uuid::now_v7()]).await);
    assert_eq!(unknown.1.as_deref(), Some("NOT_FOUND"));
    for about in [(employee, other_line), (reader, line)] {
        let missing = code(tell(hr, &ACCESS, about, vec![reader]).await);
        assert_eq!(missing.0, ErrorCode::NotFound);
    }
    for who in [
        (staff, &ACCESS as &dyn AccessControl),
        (hr, &WriteOnly as &dyn AccessControl),
    ] {
        let refused = code(tell(who.0, who.1, about, vec![reader]).await);
        assert_eq!(refused.0, ErrorCode::Forbidden);
    }
    let own = code(tell(staff, &FileOnly, about, vec![reader]).await);
    assert_eq!(own.1.as_deref(), Some("OWN_RECORD"));

    let everybody = vec![nobody, employee, reader, reader];
    let told = async || {
        let list = tell(hr, &ACCESS, about, everybody.clone()).await.unwrap();
        let items = list.items.into_iter();
        items
            .map(|one| (one.employee.id, one.state, one.opens_paper))
            .collect::<Vec<_>>()
    };
    use PayChangeToldState::{NoUser, Told, ToldBefore};
    assert_eq!(
        told().await,
        [
            (employee, Told, false),
            (reader, Told, true),
            (nobody, NoUser, false)
        ]
    );
    assert_eq!(
        told().await,
        [
            (employee, ToldBefore, false),
            (reader, ToldBefore, true),
            (nobody, NoUser, false)
        ]
    );

    // The day and nothing else, in the app only.
    let mut tx = db.app_user().begin_tenant(&company.tenant).await.unwrap();
    let rows: Vec<(Uuid, serde_json::Value, bool)> = sqlx::query_as(
        "SELECT recipient_membership_id, params, in_app_only FROM notifications \
         WHERE kind = 'SALARY_CHANGED' AND entity_type = 'EMPLOYEE' AND entity_id = $1 ORDER BY params ? 'state'",
    )
    .bind(employee)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    let day: NaiveDate =
        sqlx::query_scalar("SELECT effective_date FROM employment_events WHERE id = $1")
            .bind(line)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE action = 'people.pay_change.notify' AND entity_id = $1 \
         AND jsonb_array_length(after_data->'told_employee_ids') = 2",
    )
    .bind(line)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(audited, 1);
    drop(tx);
    assert_eq!(
        rows,
        [
            (
                second.membership_id,
                serde_json::json!({"due_date": day}),
                true
            ),
            (
                staff.membership_id,
                serde_json::json!({"due_date": day, "state": "OWN"}),
                true
            )
        ]
    );
}

/// T-0208: the paper of a move and of a raise has the rights of the employee file, is closed with a
/// move that was cancelled, and is never put on one's own record.
#[tokio::test]
async fn the_paper_of_a_decision_follows_the_employee_file() {
    let db = TestDb::create().await;
    let company = Company::new(&db).await;
    let other = Company::new(&db).await;
    let staff = member_with_role(
        db.migrator(),
        db.app_user(),
        company.tenant,
        DefaultRole::Employee,
    )
    .await;
    let employee = company.employee(&db, "E-1").await;
    let keyring = keyring();
    let meta = meta();
    let day = today(&db).await;
    context!(ctx, db, keyring, company.hr, &ACCESS);
    let unit = [to(EmploymentField::OrgUnit, Some(company.unit))];
    let moved = employment_changes::create(
        &ctx,
        &meta,
        employee,
        &moving(day, &unit),
        &people::service_dates::NothingFollows,
    )
    .await
    .unwrap();
    assert_eq!((moved.file_count, moved.unusable_file_count), (0, 0));

    let (yes, no, nothing) = (Ok(()), Err(ErrorCode::Forbidden), Err(ErrorCode::NotFound));
    let rights = |who, access, id| paper_rights(&db, &ChangePapers, who, access, id);
    assert_eq!(rights(company.hr, &ACCESS, moved.id).await, [yes; 4]);
    for (who, access) in [
        (staff, &ACCESS as &dyn AccessControl),
        (other.hr, &ACCESS as &dyn AccessControl),
        // He may change employees, but does not see them.
        (company.hr, &WriteOnly as &dyn AccessControl),
    ] {
        assert_eq!(rights(who, access, moved.id).await, [nothing; 4]);
    }

    // A raise: the save names its line in the history, and the paper belongs to that line.
    let input = |basic| ContractInput {
        contract_type: ContractType::Indefinite,
        start_date: CivilDate::from_naive(day),
        end_date: None,
        probation_end_date: None,
        weekly_hours: 48,
        basic_salary: Money::from_halalas(basic),
        housing_allowance: Money::from_halalas(0),
        other_allowances: Money::from_halalas(0),
        employment_kind: None,
        work_days_per_week: None,
        eos_applies: None,
    };
    let contract = contracts::create(&ctx, &meta, employee, &input(500_000))
        .await
        .unwrap();
    let raised = contracts::update(&ctx, &meta, employee, contract.id, &input(600_000))
        .await
        .unwrap();
    let line = raised.history_event_id.unwrap();
    assert_ne!(contract.history_event_id, Some(line));
    let again = contracts::update(&ctx, &meta, employee, contract.id, &input(600_000))
        .await
        .unwrap();
    assert_eq!(again.history_event_id, None, "nothing changed");
    let event_rights = |id| paper_rights(&db, &EventPapers, company.hr, &ACCESS, id);
    assert_eq!(event_rights(line).await, [yes; 4]);
    assert_eq!(event_rights(moved.id).await, [nothing; 4]);

    a_raise_is_told(&db, &company, staff, (employee, line), moved.id).await;

    // The history shows the papers of both, and says where they are.
    for (owner_type, record) in [(CHANGE_PAPER, moved.id), (EVENT_PAPER, line)] {
        let mut tx = db.app_user().begin_tenant(&company.tenant).await.unwrap();
        sqlx::query(
            "INSERT INTO files (tenant_id, owner_type, owner_id, file_name, content_type, size_bytes, sha256, \
             uploaded_by_membership_id) VALUES ($1, $2, $3, 'synthetic-decision.pdf', 'application/pdf', 10, \
             sha256('synthetic'::bytea), $4)",
        )
        .bind(company.tenant.tenant_id.as_uuid())
        .bind(owner_type)
        .bind(record)
        .bind(company.hr.membership_id)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        company
            .sql(
                &db,
                "UPDATE files SET status = 'QUARANTINED', uploaded_at = now() WHERE tenant_id = $1 AND owner_id = $2",
                record,
            )
            .await;
    }
    let history = events::list(&ctx, employee).await.unwrap().items;
    let shown = |kind| {
        let line = history.iter().find(|one| one.event_type == kind).unwrap();
        (line.employment_change_id, line.file_count)
    };
    assert_eq!(shown(EmploymentEventType::Transfer), (Some(moved.id), 1));
    assert_eq!(shown(EmploymentEventType::SalaryChange), (None, 1));
    assert_eq!(shown(EmploymentEventType::ContractChange), (None, 0));
    // The line of a move has no papers of its own.
    let transfer = history
        .iter()
        .find(|one| one.event_type == EmploymentEventType::Transfer)
        .unwrap();
    assert_eq!(event_rights(transfer.id).await, [nothing; 4]);
    let listed = employment_changes::list(&ctx, employee).await.unwrap();
    assert_eq!(listed.items[0].file_count, 1);

    // Cancelled: what is there stays readable, nothing is added or removed.
    let none = [to(EmploymentField::OrgUnit, None)];
    let waiting = employment_changes::create(
        &ctx,
        &meta,
        employee,
        &moving(after(day, 5), &none),
        &people::service_dates::NothingFollows,
    )
    .await
    .unwrap();
    assert_eq!(rights(company.hr, &ACCESS, waiting.id).await, [yes; 4]);
    employment_changes::cancel(&ctx, &meta, employee, waiting.id)
        .await
        .unwrap();
    let closed = Err(ErrorCode::Conflict);
    assert_eq!(
        rights(company.hr, &ACCESS, waiting.id).await,
        [yes, yes, closed, closed]
    );

    // Not on his own record, as the change itself.
    let mut tx = db.app_user().begin_tenant(&company.tenant).await.unwrap();
    people::directory::seed_user_link(&mut tx, employee, company.hr.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        rights(company.hr, &ACCESS, moved.id).await,
        [yes, yes, closed, closed]
    );
    assert_eq!(event_rights(line).await, [yes, yes, closed, closed]);
    // Without the right to change employees he only opens.
    assert_eq!(
        rights(company.hr, &ReadOnly, moved.id).await,
        [yes, yes, no, no]
    );
    db.drop_database().await;
}

/// May view employees, may not change them.
struct ReadOnly;

impl AccessControl for ReadOnly {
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
