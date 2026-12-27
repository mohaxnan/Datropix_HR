//! T-0210: half-entered people on a real PostgreSQL (TestDb, RLS, real roles) with a synthetic key:
//! encrypted at rest, counted nowhere, finished all or nothing, ended after 30 days. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, Money, PageRequest, TenantContext};
use people::Ctx;
use people::contracts::{self, ContractType};
use people::drafts::{
    self, EmployeeDraftContract, EmployeeDraftData, EmployeeDraftFinish, EmployeeDraftUpdate,
};
use people::employees::{self, EmployeeFilter, Gender};
use people::insights::{self, EmployeeScope};
use secrets::{Keyring, LocalKek};
use uuid::Uuid;

const REGISTRY: Registry = Registry::new(&[access::PERMISSIONS, people::PERMISSIONS]);
static ACCESS: RoleAccess = RoleAccess;

struct Company {
    tenant: TenantContext,
    hr: Principal,
    legal_entity: Uuid,
}

async fn company(db: &TestDb) -> Company {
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
    tx.commit().await.unwrap();
    Company {
        tenant,
        hr,
        legal_entity,
    }
}

fn keyring() -> Keyring {
    Keyring::new(Arc::new(LocalKek::for_tests(7)))
}

fn meta() -> RequestMeta {
    RequestMeta::default()
}

/// `$ctx` = the services' context of `$principal`.
macro_rules! context {
    ($ctx:ident, $db:expr, $keyring:expr, $principal:expr) => {
        let caller = Caller {
            principal: $principal,
            access: &ACCESS,
        };
        let $ctx = Ctx {
            database: $db.app_user(),
            keyring: Some(&$keyring),
            caller: &caller,
        };
    };
}

/// The first step: names and an identity number, nothing else.
fn first_step() -> EmployeeDraftData {
    EmployeeDraftData {
        step: Some("identity".into()),
        first_name_ar: Some("موظف".into()),
        first_name_en: Some("Halfway".into()),
        national_id: Some("1000000001".into()),
        ..EmployeeDraftData::default()
    }
}

/// `data` as a read shows it: the national ID masked to its last 4 (T-0116 q818-1).
fn as_read(data: EmployeeDraftData) -> EmployeeDraftData {
    EmployeeDraftData {
        national_id: Some("******0001".into()),
        ..data
    }
}

fn complete(company: &Company) -> EmployeeDraftData {
    EmployeeDraftData {
        employee_code: Some("NEW-1".into()),
        family_name_ar: Some("تجريبي".into()),
        family_name_en: Some("Person".into()),
        nationality: Some("SAU".into()),
        gender: Some(Gender::Female),
        hire_date: CivilDate::from_ymd(2026, 12, 1),
        legal_entity_id: Some(company.legal_entity),
        contract: Some(EmployeeDraftContract {
            contract_type: Some(ContractType::Indefinite),
            start_date: CivilDate::from_ymd(2026, 12, 1),
            weekly_hours: Some(48),
            basic_salary: Some(Money::from_halalas(612_345)),
            ..EmployeeDraftContract::default()
        }),
        ..first_step()
    }
}

fn detail(error: &AppError) -> (ErrorCode, &str, &str) {
    let first = &error.details[0];
    (error.code, first.field.as_str(), first.code.as_str())
}

/// Moves the end of the draft into the past.
async fn let_it_end(db: &TestDb, company: &Company, id: Uuid) {
    let mut tx = db.app_user().begin_tenant(&company.tenant).await.unwrap();
    sqlx::query(
        "UPDATE employee_drafts SET expires_at = now() - interval '1 second' WHERE tenant_id = $1 AND id = $2",
    )
    .bind(company.tenant.tenant_id.as_uuid())
    .bind(id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn a_half_entered_person_counts_nowhere_until_he_is_finished() {
    let db = TestDb::create().await;
    let company = company(&db).await;
    let keyring = keyring();
    context!(ctx, db, keyring, company.hr);
    let page = PageRequest::new(None, None).unwrap();

    let draft = drafts::create(&ctx, &meta(), &first_step()).await.unwrap();
    assert_eq!((draft.version, &draft.data), (1, &as_read(first_step())));
    let listed = drafts::list(&ctx).await.unwrap().items;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name_en.as_deref(), Some("Halfway"));
    assert_eq!(listed[0].employee_code, None);

    // Not an employee: not in the list, not found by his number, not in the headcount.
    let everybody = employees::list(&ctx, &EmployeeFilter::default(), &page)
        .await
        .unwrap();
    assert!(everybody.items.is_empty());
    let by_number = EmployeeFilter {
        q: Some("1000000001".into()),
        ..EmployeeFilter::default()
    };
    let found = employees::list(&ctx, &by_number, &page).await.unwrap();
    assert!(found.items.is_empty());
    let mut tx = db.app_user().begin_tenant(&company.tenant).await.unwrap();
    let headcount = insights::headcount(&mut tx, &EmployeeScope::All)
        .await
        .unwrap();
    assert_eq!(headcount.total, 0);
    let active = people::directory::active_employees(&mut tx).await.unwrap();
    assert!(active.is_empty());

    // At rest there is only ciphertext, also of the name.
    let stored: Vec<u8> = sqlx::query_scalar("SELECT payload_enc FROM employee_drafts")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for secret in ["1000000001", "Halfway"] {
        let secret = secret.as_bytes();
        assert!(!stored.windows(secret.len()).any(|part| part == secret));
    }

    // Finishing too early names what is missing and keeps the draft.
    let early = EmployeeDraftFinish { version: 1 };
    let error = drafts::finish(&ctx, &meta(), draft.id, &early)
        .await
        .unwrap_err();
    assert_eq!(
        detail(&error),
        (ErrorCode::ValidationFailed, "employee_code", "REQUIRED")
    );

    // The next day: the rest, then the employee with his contract, and the draft is gone.
    let next = EmployeeDraftUpdate {
        version: 1,
        data: complete(&company),
    };
    let saved = drafts::update(&ctx, &meta(), draft.id, &next)
        .await
        .unwrap();
    assert_eq!(saved.version, 2);
    let stale = drafts::update(&ctx, &meta(), draft.id, &next)
        .await
        .unwrap_err();
    assert_eq!(
        detail(&stale),
        (ErrorCode::Conflict, "version", "DRAFT_CHANGED")
    );
    let finish = EmployeeDraftFinish { version: 2 };
    let employee = drafts::finish(&ctx, &meta(), draft.id, &finish)
        .await
        .unwrap();
    // Masked on every read (T-0116 q818-1).
    assert_eq!(employee.national_id.as_deref(), Some("******0001"));
    assert_eq!(employee.full_name_en, "Halfway Person");
    let contract = contracts::list(&ctx, employee.id).await.unwrap().items;
    assert_eq!(contract.len(), 1);
    assert_eq!(contract[0].total_salary, Money::from_halalas(612_345));
    assert!(drafts::list(&ctx).await.unwrap().items.is_empty());
    let again = drafts::finish(&ctx, &meta(), draft.id, &finish)
        .await
        .unwrap_err();
    assert_eq!(again.code, ErrorCode::NotFound);

    // The audit log names the draft, the fields and the employee, never a value.
    let mut tx = db.app_user().begin_tenant(&company.tenant).await.unwrap();
    let log: Vec<(String, String)> = sqlx::query_as(
        "SELECT action, coalesce(after_data::text, '') FROM audit_events \
         WHERE tenant_id = $1 AND entity_type = 'employee_draft' ORDER BY occurred_at, id",
    )
    .bind(company.tenant.tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let actions: Vec<&str> = log.iter().map(|(action, _)| action.as_str()).collect();
    assert_eq!(
        actions,
        [
            "people.employee_draft.create",
            "people.employee_draft.update",
            "people.employee_draft.finish",
        ]
    );
    assert!(log[0].1.contains("national_id") && log[1].1.contains("contract"));
    for (_, after) in &log {
        for secret in ["1000000001", "Halfway", "612345"] {
            assert!(!after.contains(secret), "{secret} in {after}");
        }
    }
}

#[tokio::test]
async fn a_refused_employee_leaves_no_half_made_person() {
    let db = TestDb::create().await;
    let company = company(&db).await;
    let keyring = keyring();
    context!(ctx, db, keyring, company.hr);

    let first = drafts::create(&ctx, &meta(), &complete(&company))
        .await
        .unwrap();
    let second = drafts::create(&ctx, &meta(), &complete(&company))
        .await
        .unwrap();
    let finish = EmployeeDraftFinish { version: 1 };
    drafts::finish(&ctx, &meta(), first.id, &finish)
        .await
        .unwrap();
    // The same code and number again: refused, and the second draft is still there to correct.
    let error = drafts::finish(&ctx, &meta(), second.id, &finish)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(error.details[0].code, "DUPLICATE");
    let kept = drafts::get(&ctx, second.id).await.unwrap();
    assert_eq!(kept.data, as_read(complete(&company)));
    let page = PageRequest::new(None, None).unwrap();
    let everybody = employees::list(&ctx, &EmployeeFilter::default(), &page)
        .await
        .unwrap();
    assert_eq!(everybody.items.len(), 1);
}

#[tokio::test]
async fn an_abandoned_draft_ends_and_is_deleted() {
    let db = TestDb::create().await;
    let company = company(&db).await;
    let keyring = keyring();
    context!(ctx, db, keyring, company.hr);

    let left = drafts::create(&ctx, &meta(), &first_step()).await.unwrap();
    let kept = drafts::create(&ctx, &meta(), &first_step()).await.unwrap();
    let days = kept.expires_at.as_datetime() - kept.updated_at.as_datetime();
    assert_eq!(days.num_days(), i64::from(drafts::KEEP_DAYS));
    let_it_end(&db, &company, left.id).await;

    // Ended: nobody opens, saves, finishes or lists it, even before the job ran.
    let missing = drafts::get(&ctx, left.id).await.unwrap_err();
    assert_eq!(missing.code, ErrorCode::NotFound);
    let finish = EmployeeDraftFinish { version: 1 };
    let missing = drafts::finish(&ctx, &meta(), left.id, &finish)
        .await
        .unwrap_err();
    assert_eq!(missing.code, ErrorCode::NotFound);
    assert_eq!(drafts::list(&ctx).await.unwrap().items.len(), 1);

    // The first draft registered the nightly job; it deletes the ended one only, once.
    let mut tx = db.app_worker().begin_tenant(&company.tenant).await.unwrap();
    assert!(
        jobs::schedule_exists(&mut tx, &drafts::SCHEDULE)
            .await
            .unwrap()
    );
    assert_eq!(drafts::clean(&mut tx).await.unwrap(), 1);
    assert_eq!(drafts::clean(&mut tx).await.unwrap(), 0);
    let rows: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM employee_drafts")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(rows, [kept.id]);

    drafts::discard(&ctx, &meta(), kept.id).await.unwrap();
    let gone = drafts::discard(&ctx, &meta(), kept.id).await.unwrap_err();
    assert_eq!(gone.code, ErrorCode::NotFound);
}

#[tokio::test]
async fn only_who_may_enter_employees_of_this_company_reaches_a_draft() {
    let db = TestDb::create().await;
    let company = company(&db).await;
    let keyring = keyring();
    context!(hr, db, keyring, company.hr);
    let draft = drafts::create(&hr, &meta(), &first_step()).await.unwrap();

    // A colleague of HR continues it; a manager and an employee do not know of it.
    let officer = member_with_role(
        db.migrator(),
        db.app_user(),
        company.tenant,
        DefaultRole::HrOfficer,
    )
    .await;
    context!(officer, db, keyring, officer);
    assert_eq!(drafts::get(&officer, draft.id).await.unwrap().id, draft.id);
    let finish = EmployeeDraftFinish { version: 1 };
    let update = EmployeeDraftUpdate {
        version: 1,
        data: first_step(),
    };
    for role in [DefaultRole::Manager, DefaultRole::Employee] {
        let other = member_with_role(db.migrator(), db.app_user(), company.tenant, role).await;
        context!(ctx, db, keyring, other);
        let answers = [
            drafts::list(&ctx).await.map(|_| ()),
            drafts::get(&ctx, draft.id).await.map(|_| ()),
            drafts::create(&ctx, &meta(), &first_step())
                .await
                .map(|_| ()),
            drafts::update(&ctx, &meta(), draft.id, &update)
                .await
                .map(|_| ()),
            drafts::finish(&ctx, &meta(), draft.id, &finish)
                .await
                .map(|_| ()),
            drafts::discard(&ctx, &meta(), draft.id).await,
        ];
        for answer in answers {
            assert_eq!(answer.unwrap_err().code, ErrorCode::Forbidden);
        }
    }

    // HR of another company: unknown.
    let elsewhere = self::company(&db).await;
    context!(foreign, db, keyring, elsewhere.hr);
    assert!(drafts::list(&foreign).await.unwrap().items.is_empty());
    let unknown = [
        drafts::get(&foreign, draft.id).await.map(|_| ()),
        drafts::update(&foreign, &meta(), draft.id, &update)
            .await
            .map(|_| ()),
        drafts::finish(&foreign, &meta(), draft.id, &finish)
            .await
            .map(|_| ()),
        drafts::discard(&foreign, &meta(), draft.id).await,
    ];
    for answer in unknown {
        assert_eq!(answer.unwrap_err().code, ErrorCode::NotFound);
    }
}

/// T-0116 s818-1 / q818-1: a draft shows its IBAN and identity numbers masked; the masks sent back keep them and the
/// employee gets the whole ones.
#[tokio::test]
async fn a_draft_shows_its_iban_masked_and_keeps_it_when_the_mask_comes_back() {
    let db = TestDb::create().await;
    let company = company(&db).await;
    let keyring = keyring();
    context!(ctx, db, keyring, company.hr);

    let data = EmployeeDraftData {
        iban: Some("SA0380000000608010167519".into()),
        passport_number: Some("A1234567".into()),
        ..complete(&company)
    };
    let draft = drafts::create(&ctx, &meta(), &data).await.unwrap();
    assert_eq!(draft.data.iban.as_deref(), Some("********************7519"));
    assert_eq!(draft.data.national_id.as_deref(), Some("******0001"));
    assert_eq!(draft.data.passport_number.as_deref(), Some("****4567"));
    let read = drafts::get(&ctx, draft.id).await.unwrap();
    assert_eq!(read.data, draft.data);
    // The form sends what it read: nothing changes.
    let echo = EmployeeDraftUpdate {
        version: read.version,
        data: read.data.clone(),
    };
    let saved = drafts::update(&ctx, &meta(), draft.id, &echo)
        .await
        .unwrap();
    assert_eq!(saved.data, read.data);
    // Nothing changed, so no update is audited.
    let mut tx = db.app_user().begin_tenant(&company.tenant).await.unwrap();
    let updates: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE entity_id = $1 AND action = 'people.employee_draft.update'",
    )
    .bind(draft.id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(updates, 0);
    let employee = drafts::finish(
        &ctx,
        &meta(),
        draft.id,
        &EmployeeDraftFinish {
            version: saved.version,
        },
    )
    .await
    .unwrap();
    assert_eq!(employee.national_id.as_deref(), Some("******0001"));
    // The whole numbers reached the employee: the search by the whole national ID finds him.
    let found = employees::list(
        &ctx,
        &EmployeeFilter {
            q: Some("1000000001".into()),
            ..EmployeeFilter::default()
        },
        &PageRequest::new(None, None).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(found.items.len(), 1);
    let mut tx = db.app_user().begin_tenant(&company.tenant).await.unwrap();
    let id: Uuid = sqlx::query_scalar("SELECT id FROM employees WHERE employee_code = 'NEW-1'")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let bank = people::payroll::bank_details(&mut tx, Some(&keyring), &[id])
        .await
        .unwrap();
    assert!(matches!(
        &bank[&id].account,
        Some(people::payroll::PayAccount::Iban(iban)) if iban == "SA0380000000608010167519"
    ));
    tx.rollback().await.unwrap();
}
