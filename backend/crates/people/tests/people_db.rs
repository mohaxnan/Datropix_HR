//! people services against a real PostgreSQL (db::testing harness, real `app_user` role + RLS) and
//! a real keyring (synthetic test KEK). Synthetic data only: invented names, sequential test numbers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::{
    AccessControl, Caller, DataScope, DenyAll, Grants, GrantsFuture, Permission, Principal,
};
use audit::RequestMeta;
use db::TenantTx;
use db::testing::TestDb;
use kernel::{
    CivilDate, ErrorCode, HijriDate, Money, PageRequest, RecordedDate, TenantContext, TenantId,
};
use people::Ctx;
use people::contracts::{self, ContractInput, ContractType};
use people::documents::{self, DocumentType, IdentityDocumentInput};
use people::employees::{
    self, DeactivateInput, EmployeeFilter, EmployeeInput, EmployeeStatus, Gender,
};
use people::employment_changes::{
    self, EmploymentChangeInput, EmploymentField, EmploymentFieldRequest,
};
use people::events::{self, EmploymentEventType};
use people::org_units::{self, OrgUnitInput};
use people::positions::{self, PositionInput};
use people::service_dates::NothingFollows;
use secrets::{Keyring, LocalKek};
use uuid::Uuid;

struct AllowAll;

impl AccessControl for AllowAll {
    fn grants<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _principal: &'a Principal,
        _permission: Permission,
    ) -> GrantsFuture<'a> {
        Box::pin(async { Ok(Grants::new([DataScope::All])) })
    }
}

/// Grants only `people.employee.read`.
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

struct Company {
    principal: Principal,
    legal_entity: Uuid,
}

async fn company(db: &TestDb, name: &str) -> Company {
    let tenant_id = TenantId::generate();
    sqlx::query("INSERT INTO tenants (id, name_ar, name_en) VALUES ($1, $2, $2)")
        .bind(tenant_id.as_uuid())
        .bind(name)
        .execute(db.migrator())
        .await
        .unwrap();
    let tenant = TenantContext { tenant_id };
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let legal_entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic entity') RETURNING id",
    )
    .bind(tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    Company {
        // A stored membership: a job change keeps who entered it (foreign key of migration 0046).
        principal: access::testing::member(db.migrator(), db.app_user(), tenant, &[]).await,
        legal_entity,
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

fn date(y: i32, m: u32, d: u32) -> CivilDate {
    CivilDate::from_ymd(y, m, d).unwrap()
}

fn employee(code: &str, legal_entity: Uuid) -> EmployeeInput {
    EmployeeInput {
        employee_code: code.to_owned(),
        first_name_ar: "سارة".to_owned(),
        second_name_ar: Some("أحمد".to_owned()),
        third_name_ar: None,
        family_name_ar: "التجريبي".to_owned(),
        first_name_en: "Sarah".to_owned(),
        second_name_en: Some("Ahmed".to_owned()),
        third_name_en: None,
        family_name_en: "Altajribi".to_owned(),
        national_id: Some("1000000001".to_owned()),
        iqama_number: None,
        passport_number: None,
        iban: Some("sa00 0000 0000 0000 0000 0001".to_owned()),
        nationality: "SAU".to_owned(),
        gender: Gender::Female,
        birth_date: Some(RecordedDate::hijri(
            date(1995, 3, 1),
            "1415-10-01".parse::<HijriDate>().unwrap(),
        )),
        mobile: Some("+966500000001".to_owned()),
        hire_date: date(2025, 1, 1),
        legal_entity_id: legal_entity,
        org_unit_id: None,
        position_id: None,
        manager_id: None,
        work_location_id: None,
        business_unit_id: None,
        grade_id: None,
    }
}

#[tokio::test]
async fn employee_lifecycle_encrypts_identity_numbers_and_keeps_history() {
    let db = TestDb::create().await;
    let a = company(&db, "A").await;
    let keys = keyring();
    let caller = Caller {
        principal: a.principal,
        access: &AllowAll,
    };
    let ctx = Ctx {
        database: db.app_user(),
        keyring: Some(&keys),
        caller: &caller,
    };

    let hq = org_units::create(
        &ctx,
        &meta(),
        &OrgUnitInput {
            code: Some("HQ".into()),
            name_ar: "الإدارة".into(),
            name_en: "Head office".into(),
            parent_id: None,
        },
    )
    .await
    .unwrap();
    let it = org_units::create(
        &ctx,
        &meta(),
        &OrgUnitInput {
            code: Some("IT".into()),
            name_ar: "التقنية".into(),
            name_en: "IT".into(),
            parent_id: Some(hq.id),
        },
    )
    .await
    .unwrap();
    // No cycles: HQ cannot move under its own child.
    let cycle = org_units::update(
        &ctx,
        &meta(),
        hq.id,
        &OrgUnitInput {
            code: Some("HQ".into()),
            name_ar: "الإدارة".into(),
            name_en: "Head office".into(),
            parent_id: Some(it.id),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(cycle.details[0].field, "parent_id");
    assert_eq!(cycle.details[0].code, "CYCLE");
    let engineer = positions::create(
        &ctx,
        &meta(),
        &PositionInput {
            title_ar: "مهندس".into(),
            title_en: "Engineer".into(),
            ssco_code: Some("2512".into()),
        },
    )
    .await
    .unwrap();

    let mut input = employee("EMP-0001", a.legal_entity);
    input.org_unit_id = Some(Some(it.id));
    let created = employees::create(&ctx, &meta(), &input).await.unwrap();
    // Masked on every read (T-0116 q818-1, s818-1).
    assert_eq!(created.national_id.as_deref(), Some("******0001"));
    assert_eq!(created.iban.as_deref(), Some("********************0001"));
    assert_eq!(created.full_name_en, "Sarah Ahmed Altajribi");
    assert_eq!(created.status, EmployeeStatus::Active);
    assert_eq!(
        created
            .birth_date
            .unwrap()
            .hijri_as_written()
            .unwrap()
            .to_string(),
        "1415-10-01"
    );

    // Nothing in the row (or the audit log) holds the plaintext numbers.
    let mut tx = db
        .app_user()
        .begin_tenant(&a.principal.tenant)
        .await
        .unwrap();
    let leaked: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM employees WHERE position('1000000001' IN encode(national_id_enc, 'escape')) > 0) \
             OR EXISTS (SELECT 1 FROM audit_events WHERE coalesce(after_data::text, '') LIKE '%1000000001%')",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert!(!leaked, "plaintext national ID stored");

    // Duplicate national ID in the same company → 409 on the field.
    let duplicate = employees::create(&ctx, &meta(), &employee("EMP-0002", a.legal_entity))
        .await
        .unwrap_err();
    assert_eq!(duplicate.code, ErrorCode::Conflict);
    assert_eq!(duplicate.details[0].field, "national_id");

    // Search: by name part, by code, by exact national ID (blind index), by unit subtree.
    let page = PageRequest::new(None, None).unwrap();
    for q in ["sarah", "سارة", "EMP-0001", "1000000001"] {
        let found = employees::list(
            &ctx,
            &EmployeeFilter {
                q: Some(q.into()),
                ..Default::default()
            },
            &page,
        )
        .await
        .unwrap();
        assert_eq!(found.items.len(), 1, "{q}");
    }
    let by_unit = employees::list(
        &ctx,
        &EmployeeFilter {
            org_unit_id: Some(hq.id),
            ..Default::default()
        },
        &page,
    )
    .await
    .unwrap();
    assert_eq!(by_unit.items.len(), 1);
    assert_eq!(by_unit.items[0].org_unit_name_en.as_deref(), Some("IT"));
    let bad = EmployeeFilter {
        nationality: Some("sa".into()),
        ..Default::default()
    };
    let refused = employees::list(&ctx, &bad, &page).await.unwrap_err();
    assert_eq!(refused.details[0].field, "nationality");

    // Transfer + position change → history events; the replace keeps what it leaves out.
    employment_changes::create(
        &ctx,
        &meta(),
        created.id,
        &EmploymentChangeInput {
            effective_date: CivilDate::from_naive(
                sqlx::query_scalar("SELECT (now() AT TIME ZONE 'Asia/Riyadh')::date")
                    .fetch_one(db.migrator())
                    .await
                    .unwrap(),
            ),
            reason: "New post".into(),
            changes: vec![
                EmploymentFieldRequest {
                    field: EmploymentField::OrgUnit,
                    value: Some(hq.id),
                },
                EmploymentFieldRequest {
                    field: EmploymentField::Position,
                    value: Some(engineer.id),
                },
            ],
        },
        &people::service_dates::NothingFollows,
    )
    .await
    .unwrap();
    let mut moved = input.clone();
    moved.org_unit_id = None;
    moved.national_id = Some("1000000009".into());
    // s818-1: the masked IBAN of a read, sent back, keeps the stored one.
    moved.iban = created.iban.clone();
    let updated = employees::update(&ctx, &meta(), created.id, &moved, &NothingFollows)
        .await
        .unwrap();
    assert_eq!(updated.national_id.as_deref(), Some("******0009"));
    assert_eq!(updated.iban, created.iban);
    // q818-1: the masked national ID sent back keeps the new whole number (the search still finds it).
    moved.national_id = updated.national_id.clone();
    let echoed = employees::update(&ctx, &meta(), created.id, &moved, &NothingFollows)
        .await
        .unwrap();
    assert_eq!(echoed.national_id.as_deref(), Some("******0009"));
    let found = employees::list(
        &ctx,
        &EmployeeFilter {
            q: Some("1000000009".into()),
            ..Default::default()
        },
        &page,
    )
    .await
    .unwrap();
    assert_eq!(found.items.len(), 1);
    let mut tx = db
        .app_user()
        .begin_tenant(&a.principal.tenant)
        .await
        .unwrap();
    let bank = people::payroll::bank_details(&mut tx, Some(&keys), &[created.id])
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(matches!(
        &bank[&created.id].account,
        Some(people::payroll::PayAccount::Iban(iban)) if iban == "SA0000000000000000000001"
    ));
    assert_eq!(updated.org_unit_id, Some(hq.id));
    assert_eq!(updated.position_id, Some(engineer.id));
    let history = events::list(&ctx, created.id).await.unwrap();
    let kinds: Vec<_> = history.items.iter().map(|e| e.event_type).collect();
    assert!(kinds.contains(&EmploymentEventType::Hire));
    assert!(kinds.contains(&EmploymentEventType::Transfer));
    assert!(kinds.contains(&EmploymentEventType::PositionChange));

    // A position in use cannot be deleted.
    let in_use = positions::delete(&ctx, &meta(), engineer.id)
        .await
        .unwrap_err();
    assert_eq!(in_use.code, ErrorCode::Conflict);

    // Contract: validation + salary change event.
    let contract_input = ContractInput {
        contract_type: ContractType::Indefinite,
        start_date: date(2025, 1, 1),
        end_date: None,
        probation_end_date: Some(date(2025, 3, 31)),
        weekly_hours: 48,
        basic_salary: Money::from_halalas(1_000_000),
        housing_allowance: Money::from_halalas(250_000),
        other_allowances: Money::from_halalas(0),
        employment_kind: None,
        work_days_per_week: None,
        eos_applies: None,
    };
    let mut too_long = contract_input.clone();
    too_long.probation_end_date = Some(date(2025, 9, 1));
    let error = contracts::create(&ctx, &meta(), created.id, &too_long)
        .await
        .unwrap_err();
    assert_eq!(error.details[0].code, "TOO_LONG");
    let contract = contracts::create(&ctx, &meta(), created.id, &contract_input)
        .await
        .unwrap();
    assert_eq!(contract.total_salary, Money::from_halalas(1_250_000));
    let mut raise = contract_input.clone();
    raise.basic_salary = Money::from_halalas(1_100_000);
    contracts::update(&ctx, &meta(), created.id, contract.id, &raise)
        .await
        .unwrap();
    let history = events::list(&ctx, created.id).await.unwrap();
    assert_eq!(
        history.items[0].event_type,
        EmploymentEventType::SalaryChange
    );

    // Documents: number encrypted and returned; expiry list includes it while ACTIVE.
    let document = documents::create(
        &ctx,
        &meta(),
        created.id,
        &IdentityDocumentInput {
            document_type: DocumentType::Passport,
            number: "a1234567".into(),
            issue_date: None,
            expiry_date: Some(RecordedDate::gregorian(date(2000, 1, 1))),
            issue_place: None,
        },
    )
    .await
    .unwrap();
    // Masked on every read (T-0116 q818-1).
    assert_eq!(document.number, "****4567");
    let expiring = documents::expiring(&ctx, None, &page).await.unwrap();
    assert_eq!(expiring.items.len(), 1);
    assert!(expiring.items[0].days_left < 0);
    assert_eq!(
        documents::list(&ctx, created.id).await.unwrap().items.len(),
        1
    );

    // Deactivate: INACTIVE + TERMINATION; the expiry list ignores inactive employees.
    let gone = employees::deactivate(
        &ctx,
        &meta(),
        created.id,
        &DeactivateInput {
            end_date: date(2026, 6, 30),
            reason: Some("End of contract".into()),
        },
        &NothingFollows,
    )
    .await
    .unwrap();
    assert_eq!(gone.status, EmployeeStatus::Inactive);
    let again = employees::deactivate(
        &ctx,
        &meta(),
        created.id,
        &DeactivateInput {
            end_date: date(2026, 6, 30),
            reason: None,
        },
        &NothingFollows,
    )
    .await
    .unwrap_err();
    assert_eq!(again.code, ErrorCode::Conflict);
    assert!(
        documents::expiring(&ctx, None, &page)
            .await
            .unwrap()
            .items
            .is_empty()
    );

    db.drop_database().await;
}

#[tokio::test]
async fn another_company_sees_nothing_and_permissions_are_checked_first() {
    let db = TestDb::create().await;
    let a = company(&db, "A").await;
    let b = company(&db, "B").await;
    let keys = keyring();
    let caller_a = Caller {
        principal: a.principal,
        access: &AllowAll,
    };
    let ctx_a = Ctx {
        database: db.app_user(),
        keyring: Some(&keys),
        caller: &caller_a,
    };
    let created = employees::create(&ctx_a, &meta(), &employee("EMP-0001", a.legal_entity))
        .await
        .unwrap();

    let caller_b = Caller {
        principal: b.principal,
        access: &AllowAll,
    };
    let ctx_b = Ctx {
        database: db.app_user(),
        keyring: Some(&keys),
        caller: &caller_b,
    };
    let page = PageRequest::new(None, None).unwrap();
    assert!(
        employees::list(&ctx_b, &EmployeeFilter::default(), &page)
            .await
            .unwrap()
            .items
            .is_empty()
    );
    assert_eq!(
        employees::get(&ctx_b, created.id).await.unwrap_err().code,
        ErrorCode::NotFound
    );
    assert_eq!(
        events::list(&ctx_b, created.id).await.unwrap_err().code,
        ErrorCode::NotFound
    );
    // B cannot hire into A's legal entity (composite FK) nor see A by national ID.
    let error = employees::create(&ctx_b, &meta(), &employee("EMP-0001", a.legal_entity))
        .await
        .unwrap_err();
    assert_eq!(error.details[0].field, "legal_entity_id");
    let search = employees::list(
        &ctx_b,
        &EmployeeFilter {
            q: Some("1000000001".into()),
            ..Default::default()
        },
        &page,
    )
    .await
    .unwrap();
    assert!(search.items.is_empty());
    // The same national ID may exist in another company.
    employees::create(&ctx_b, &meta(), &employee("EMP-0001", b.legal_entity))
        .await
        .unwrap();

    // Read-only and no-permission callers.
    let reader = Caller {
        principal: a.principal,
        access: &ReadOnly,
    };
    let ctx_reader = Ctx {
        database: db.app_user(),
        keyring: Some(&keys),
        caller: &reader,
    };
    employees::get(&ctx_reader, created.id).await.unwrap();
    assert_eq!(
        employees::update(
            &ctx_reader,
            &meta(),
            created.id,
            &employee("EMP-0001", a.legal_entity),
            &NothingFollows,
        )
        .await
        .unwrap_err()
        .code,
        ErrorCode::Forbidden
    );
    let nobody = Caller {
        principal: a.principal,
        access: &DenyAll,
    };
    let ctx_nobody = Ctx {
        database: db.app_user(),
        keyring: Some(&keys),
        caller: &nobody,
    };
    assert_eq!(
        org_units::list(&ctx_nobody).await.unwrap_err().code,
        ErrorCode::Forbidden
    );
    db.drop_database().await;
}

#[tokio::test]
async fn demo_seed_creates_forty_employees_once_and_pages_through_them() {
    let db = TestDb::create().await;
    let a = company(&db, "A").await;
    let keys = keyring();
    let created = people::demo::seed_tenant(db.app_user(), &keys, &a.principal.tenant)
        .await
        .unwrap();
    assert_eq!(created, people::demo::DEMO_EMPLOYEES);
    assert_eq!(
        people::demo::seed_tenant(db.app_user(), &keys, &a.principal.tenant)
            .await
            .unwrap(),
        0
    );
    let caller = Caller {
        principal: a.principal,
        access: &AllowAll,
    };
    let ctx = Ctx {
        database: db.app_user(),
        keyring: Some(&keys),
        caller: &caller,
    };
    let mut seen = 0;
    let mut cursor = None;
    loop {
        let page = PageRequest::new(Some(15), cursor.take()).unwrap();
        let result = employees::list(&ctx, &EmployeeFilter::default(), &page)
            .await
            .unwrap();
        seen += result.items.len();
        match result.page.next_cursor() {
            Some(next) => cursor = Some(next.to_owned()),
            None => break,
        }
    }
    assert_eq!(seen, 40);
    let expiring = documents::expiring(&ctx, Some(60), &PageRequest::new(None, None).unwrap())
        .await
        .unwrap();
    assert_eq!(expiring.items.len(), 8);
    db.drop_database().await;
}

/// T-0149: a move to another legal entity counts from the day it is entered; the days before stay
/// with the one he left.
#[tokio::test]
async fn the_history_says_which_legal_entity_employed_him_on_a_day() {
    let db = TestDb::create().await;
    let a = company(&db, "A").await;
    let keys = keyring();
    let caller = Caller {
        principal: a.principal,
        access: &AllowAll,
    };
    let ctx = Ctx {
        database: db.app_user(),
        keyring: Some(&keys),
        caller: &caller,
    };
    let mut tx = db
        .app_user()
        .begin_tenant(&a.principal.tenant)
        .await
        .unwrap();
    let (second, today): (Uuid, chrono::NaiveDate) = sqlx::query_as(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic second') \
         RETURNING id, (now() AT TIME ZONE 'Asia/Riyadh')::date",
    )
    .bind(a.principal.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let mut input = employee("EMP-0001", a.legal_entity);
    let created = employees::create(&ctx, &meta(), &input).await.unwrap();
    input.legal_entity_id = second;
    employees::update(&ctx, &meta(), created.id, &input, &NothingFollows)
        .await
        .unwrap();

    let mut tx = db
        .app_user()
        .begin_tenant(&a.principal.tenant)
        .await
        .unwrap();
    let facts = people::directory::employee_facts_of(&mut tx, &[created.id])
        .await
        .unwrap();
    let histories = people::entities::entity_histories(&mut tx, &facts)
        .await
        .unwrap();
    let history = &histories[&created.id];
    assert_eq!(
        history.on(today - chrono::Duration::days(2)),
        a.legal_entity
    );
    assert_eq!(history.on(today + chrono::Duration::days(2)), second);
    tx.commit().await.unwrap();
    db.drop_database().await;
}
