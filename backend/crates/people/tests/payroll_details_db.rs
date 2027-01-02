//! T-0244 S8: where a salary goes, the GOSI facts of a person and part-time contracts, against a real PostgreSQL
//! (`app_user` + RLS) and a real keyring (synthetic test KEK). Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::{AccessControl, Caller, DataScope, Grants, GrantsFuture, Permission, Principal};
use audit::RequestMeta;
use db::TenantTx;
use db::testing::TestDb;
use kernel::{CivilDate, ErrorCode, Money, TenantContext, TenantId};
use people::Ctx;
use people::contracts::{self, ContractInput, ContractType, EmploymentKind, HoursWarning};
use people::employees::{self, EmployeeInput, Gender};
use people::payroll::PayAccount;
use people::payroll_details::{
    self, GosiCase, GosiDatedFacts, GosiLaterFacts, PayrollDetailsInput, PayrollNumberField,
    PayrollNumberRevealInput, SalaryDestination,
};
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

/// Grants everything but `people.payroll_details.reveal`.
struct NoReveal;

impl AccessControl for NoReveal {
    fn grants<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _principal: &'a Principal,
        permission: Permission,
    ) -> GrantsFuture<'a> {
        let allowed = permission != people::PAYROLL_DETAILS_REVEAL;
        Box::pin(async move {
            Ok(if allowed {
                Grants::new([DataScope::All])
            } else {
                Grants::none()
            })
        })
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
    tenant: TenantContext,
    principal: Principal,
    legal_entity: Uuid,
}

async fn company(db: &TestDb, name: &str, usual_daily_hours: i16) -> Company {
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
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en, usual_daily_hours) \
         VALUES ($1, 'منشأة', 'Synthetic entity', $2) RETURNING id",
    )
    .bind(tenant_id.as_uuid())
    .bind(usual_daily_hours)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    Company {
        tenant,
        principal: access::testing::member(db.migrator(), db.app_user(), tenant, &[]).await,
        legal_entity,
    }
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
        second_name_ar: None,
        third_name_ar: None,
        family_name_ar: "التجريبي".to_owned(),
        first_name_en: "Sarah".to_owned(),
        second_name_en: None,
        third_name_en: None,
        family_name_en: "Altajribi".to_owned(),
        national_id: Some("1000000001".to_owned()),
        iqama_number: None,
        passport_number: None,
        iban: Some("SA0380000000608010167519".to_owned()),
        nationality: "SAU".to_owned(),
        gender: Gender::Female,
        birth_date: None,
        mobile: None,
        hire_date: date(2025, 3, 1),
        legal_entity_id: legal_entity,
        org_unit_id: None,
        position_id: None,
        manager_id: None,
        work_location_id: None,
        business_unit_id: None,
        grade_id: None,
    }
}

fn details(destination: SalaryDestination) -> PayrollDetailsInput {
    PayrollDetailsInput {
        salary_destination: destination,
        payroll_card_number: None,
        foreign_account: None,
        foreign_bank_bic: None,
        foreign_bank_name: None,
        gosi_prior_periods: None,
        gosi_registered_basic: None,
        gosi_registered_housing: None,
        gosi_registered_commission: None,
        gosi_registered_wage: None,
        gosi_registered_wage_on: None,
        gosi_registered: None,
        gosi_number: None,
        gosi_registered_on: None,
        gosi_case: None,
        gosi_applies_from: None,
        gosi_later_facts: None,
        gosi_change_reason: None,
    }
}

fn reveal_of(field: PayrollNumberField) -> PayrollNumberRevealInput {
    PayrollNumberRevealInput { field }
}

fn field_code(error: &kernel::AppError) -> (String, String) {
    let detail = &error.details[0];
    (detail.field.clone(), detail.code.clone())
}

#[tokio::test]
async fn the_salary_destination_is_sealed_checked_audited_and_read_by_payroll() {
    let db = TestDb::create().await;
    let a = company(&db, "A", 8).await;
    let keys = Keyring::new(Arc::new(LocalKek::for_tests(7)));
    let caller = Caller {
        principal: a.principal,
        access: &AllowAll,
    };
    let ctx = Ctx {
        database: db.app_user(),
        keyring: Some(&keys),
        caller: &caller,
    };
    let person = employees::create(&ctx, &meta(), &employee("E1", a.legal_entity))
        .await
        .unwrap();

    // A new employee is paid into his IBAN, his GOSI history unknown; the IBAN is shown masked.
    let start = payroll_details::get(&ctx, person.id).await.unwrap();
    assert_eq!(start.salary_destination, SalaryDestination::BankAccountKsa);
    assert!(start.has_iban && start.account_complete);
    assert_eq!(
        start.iban_masked.as_deref(),
        Some("********************7519")
    );
    assert_eq!(start.gosi_prior_periods, None);

    // A payroll card: sealed, shown masked, never in clear in the row; the GOSI wage by part.
    let card = PayrollDetailsInput {
        payroll_card_number: Some(Some("1234 5678 9012 3456 7890".into())),
        gosi_prior_periods: Some(true),
        gosi_change_reason: Some("As GOSI shows it".into()),
        gosi_registered_basic: Some(Money::from_halalas(600_000)),
        gosi_registered_housing: Some(Money::from_halalas(100_000)),
        gosi_registered_wage_on: Some(date(2026, 1, 1)),
        ..details(SalaryDestination::PayrollCard)
    };
    let saved = payroll_details::update(&ctx, &meta(), person.id, &card)
        .await
        .unwrap();
    assert_eq!(
        saved.payroll_card_number_masked.as_deref(),
        Some("****************7890")
    );
    assert!(saved.account_complete);
    assert_eq!(
        (
            saved.gosi_registered_basic,
            saved.gosi_registered_housing,
            saved.gosi_registered_commission,
            saved.gosi_registered_wage,
        ),
        (
            Some(Money::from_halalas(600_000)),
            Some(Money::from_halalas(100_000)),
            None,
            Some(Money::from_halalas(700_000)),
        )
    );
    // The same details again with the number omitted: it is kept, no change is audited.
    let again = PayrollDetailsInput {
        payroll_card_number: None,
        ..card.clone()
    };
    let kept = payroll_details::update(&ctx, &meta(), person.id, &again)
        .await
        .unwrap();
    assert_eq!(
        kept.payroll_card_number_masked,
        saved.payroll_card_number_masked
    );
    // The masked number of the read sent back (what a form echoes): kept as well, no change audited; the bank file
    // below still reads the whole number.
    let echoed = PayrollDetailsInput {
        payroll_card_number: Some(kept.payroll_card_number_masked.clone()),
        ..card.clone()
    };
    let kept = payroll_details::update(&ctx, &meta(), person.id, &echoed)
        .await
        .unwrap();
    assert_eq!(
        kept.payroll_card_number_masked,
        saved.payroll_card_number_masked
    );
    let mut tx = db.app_user().begin_tenant(&a.tenant).await.unwrap();
    let sealed: Vec<u8> =
        sqlx::query_scalar("SELECT payroll_card_number_enc FROM employees WHERE id = $1")
            .bind(person.id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert!(
        !sealed
            .windows(20)
            .any(|part| part == b"12345678901234567890")
    );
    // The audit names the changed fields, never a number.
    let audit: serde_json::Value = sqlx::query_scalar(
        "SELECT after_data FROM audit_events WHERE entity_id = $1 AND action = 'people.employee.payroll_details.update'",
    )
    .bind(person.id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert!(!audit.to_string().contains("1234567890"));
    assert_eq!(
        audit["changed_fields"],
        serde_json::json!([
            "salary_destination",
            "payroll_card_number",
            "gosi_prior_periods",
            "gosi_registered_wage"
        ])
    );
    // Payroll reads the card for the bank file, the facts without numbers, the GOSI history for the regime.
    let bank = people::payroll::bank_details(&mut tx, Some(&keys), &[person.id])
        .await
        .unwrap();
    assert!(matches!(
        &bank[&person.id].account,
        Some(PayAccount::PayrollCard(number)) if number == "12345678901234567890"
    ));
    let facts = people::payroll::bank_facts(&mut tx, &[person.id])
        .await
        .unwrap();
    assert_eq!(
        facts[&person.id].destination,
        SalaryDestination::PayrollCard
    );
    assert!(facts[&person.id].account_complete);
    let month = people::payroll::employees_for_period(
        &mut tx,
        a.legal_entity,
        date(2026, 11, 1).as_naive(),
        date(2026, 11, 30).as_naive(),
        None,
    )
    .await
    .unwrap();
    assert_eq!(month[0].gosi_prior_periods, Some(true));
    let facts = people::payroll::pay_facts(&mut tx, &[person.id], date(2026, 11, 30).as_naive())
        .await
        .unwrap();
    assert_eq!(
        (
            facts[&person.id].gosi_registered_basic,
            facts[&person.id].gosi_registered_wage
        ),
        (Some(600_000), Some(700_000))
    );
    // The table keeps the total equal to the parts and the parts together (23514).
    for broken in [
        "UPDATE employees SET gosi_registered_wage = 650000 WHERE id = $1",
        "UPDATE employees SET gosi_registered_housing = NULL WHERE id = $1",
        "UPDATE employees SET gosi_registered_basic = NULL, gosi_registered_housing = NULL, \
         gosi_registered_commission = 5 WHERE id = $1",
    ] {
        sqlx::query("SAVEPOINT attempt")
            .execute(&mut *tx)
            .await
            .unwrap();
        let refused = sqlx::query(broken)
            .bind(person.id)
            .execute(&mut *tx)
            .await
            .unwrap_err();
        assert_eq!(
            refused
                .as_database_error()
                .and_then(|e| e.code())
                .as_deref(),
            Some("23514"),
            "{broken}"
        );
        sqlx::query("ROLLBACK TO SAVEPOINT attempt")
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.rollback().await.unwrap();

    // The whole number: only with its own right, audited with who, whom and which field, never the value.
    let revealed = payroll_details::reveal(
        &ctx,
        &meta(),
        person.id,
        &reveal_of(PayrollNumberField::PayrollCardNumber),
    )
    .await
    .unwrap();
    assert_eq!(revealed.value.as_deref(), Some("12345678901234567890"));
    let iban = payroll_details::reveal(
        &ctx,
        &meta(),
        person.id,
        &reveal_of(PayrollNumberField::Iban),
    )
    .await
    .unwrap();
    assert_eq!(iban.value.as_deref(), Some("SA0380000000608010167519"));
    let none = payroll_details::reveal(
        &ctx,
        &meta(),
        person.id,
        &reveal_of(PayrollNumberField::ForeignAccount),
    )
    .await
    .unwrap();
    assert_eq!(none.value, None);
    let mut tx = db.app_user().begin_tenant(&a.tenant).await.unwrap();
    let reveals: Vec<(Option<Uuid>, serde_json::Value)> = sqlx::query_as(
        "SELECT actor_membership_id, after_data FROM audit_events \
         WHERE entity_id = $1 AND action = 'people.employee.payroll_details.reveal' ORDER BY occurred_at, id",
    )
    .bind(person.id)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(reveals.len(), 3);
    assert_eq!(reveals[0].0, Some(a.principal.membership_id));
    assert_eq!(
        reveals
            .iter()
            .map(|(_, after)| after["field"].clone())
            .collect::<Vec<_>>(),
        [
            serde_json::json!("PAYROLL_CARD_NUMBER"),
            serde_json::json!("IBAN"),
            serde_json::json!("FOREIGN_ACCOUNT")
        ]
    );
    for (_, after) in &reveals {
        let text = after.to_string();
        assert!(
            !text.contains("1234567890") && !text.contains("SA038"),
            "{text}"
        );
    }
    tx.rollback().await.unwrap();
    // Without the right: 403, also when every other right is held; nothing audited.
    let no_reveal = Caller {
        principal: a.principal,
        access: &NoReveal,
    };
    let no_reveal_ctx = Ctx {
        database: db.app_user(),
        keyring: Some(&keys),
        caller: &no_reveal,
    };
    let error = payroll_details::reveal(
        &no_reveal_ctx,
        &meta(),
        person.id,
        &reveal_of(PayrollNumberField::Iban),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);

    // Fields of another destination, a Saudi IBAN as a foreign account: refused.
    let mixed = PayrollDetailsInput {
        payroll_card_number: Some(Some("12345678901234567890".into())),
        ..details(SalaryDestination::ForeignBankAccount)
    };
    let error = payroll_details::update(&ctx, &meta(), person.id, &mixed)
        .await
        .unwrap_err();
    assert_eq!(
        field_code(&error),
        ("payroll_card_number".into(), "NOT_FOR_DESTINATION".into())
    );

    // A foreign account without its bank is incomplete: the bank file has no account for him.
    let foreign = PayrollDetailsInput {
        foreign_account: Some(Some("GB82WEST12345698765432".into())),
        // Left out, his GOSI history is cleared: a change, so with a reason.
        gosi_change_reason: Some("Entered for the wrong person".into()),
        ..details(SalaryDestination::ForeignBankAccount)
    };
    let saved = payroll_details::update(&ctx, &meta(), person.id, &foreign)
        .await
        .unwrap();
    assert!(!saved.account_complete);
    assert_eq!(saved.payroll_card_number_masked, None);
    assert_eq!(
        saved.foreign_account_masked.as_deref(),
        Some("******************5432")
    );
    let mut tx = db.app_user().begin_tenant(&a.tenant).await.unwrap();
    let bank = people::payroll::bank_details(&mut tx, Some(&keys), &[person.id])
        .await
        .unwrap();
    assert!(bank[&person.id].account.is_none());
    tx.rollback().await.unwrap();
    // The bank added with the masked account sent back: the whole account is kept.
    let with_bank = PayrollDetailsInput {
        foreign_account: Some(saved.foreign_account_masked.clone()),
        foreign_bank_bic: Some("WESTGB2L".into()),
        ..foreign.clone()
    };
    assert!(
        payroll_details::update(&ctx, &meta(), person.id, &with_bank)
            .await
            .unwrap()
            .account_complete
    );
    let mut tx = db.app_user().begin_tenant(&a.tenant).await.unwrap();
    let bank = people::payroll::bank_details(&mut tx, Some(&keys), &[person.id])
        .await
        .unwrap();
    assert!(matches!(
        &bank[&person.id].account,
        Some(PayAccount::Foreign { account, .. }) if account == "GB82WEST12345698765432"
    ));
    tx.rollback().await.unwrap();

    // Cash only with the company's recorded exemption (Art. 90).
    let cash = details(SalaryDestination::Cash);
    let error = payroll_details::update(&ctx, &meta(), person.id, &cash)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(
        field_code(&error),
        ("salary_destination".into(), "CASH_NOT_EXEMPT".into())
    );
    let mut tx = db.app_user().begin_tenant(&a.tenant).await.unwrap();
    for (key, value) in [
        ("payroll.cash_exemption_reference", "\"SYN-1\""),
        ("payroll.cash_exemption_date", "\"2026-01-01\""),
    ] {
        sqlx::query(
            "INSERT INTO tenant_settings (tenant_id, key, value_type, value) VALUES ($1, $2, 'string', $3::jsonb)",
        )
        .bind(a.tenant.tenant_id.as_uuid())
        .bind(key)
        .bind(value)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    let saved = payroll_details::update(&ctx, &meta(), person.id, &cash)
        .await
        .unwrap();
    assert_eq!(saved.salary_destination, SalaryDestination::Cash);
    assert!(!saved.account_complete);
    assert_eq!(saved.foreign_account_masked, None);

    // A reader may read and not change.
    let reader = Caller {
        principal: a.principal,
        access: &ReadOnly,
    };
    let read_ctx = Ctx {
        database: db.app_user(),
        keyring: Some(&keys),
        caller: &reader,
    };
    payroll_details::get(&read_ctx, person.id).await.unwrap();
    let error = payroll_details::update(&read_ctx, &meta(), person.id, &cash)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);

    // Another company never sees him.
    let b = company(&db, "B", 8).await;
    let other = Caller {
        principal: b.principal,
        access: &AllowAll,
    };
    let other_ctx = Ctx {
        database: db.app_user(),
        keyring: Some(&keys),
        caller: &other,
    };
    let error = payroll_details::get(&other_ctx, person.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = payroll_details::update(&other_ctx, &meta(), person.id, &cash)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = payroll_details::reveal(
        &other_ctx,
        &meta(),
        person.id,
        &reveal_of(PayrollNumberField::Iban),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
}

fn contract(kind: Option<EmploymentKind>, weekly_hours: i32, days: Option<i16>) -> ContractInput {
    ContractInput {
        contract_type: ContractType::Fixed,
        start_date: date(2026, 1, 1),
        end_date: Some(date(2026, 12, 31)),
        probation_end_date: None,
        weekly_hours,
        basic_salary: Money::from_halalas(300_000),
        housing_allowance: Money::ZERO,
        other_allowances: Money::ZERO,
        employment_kind: kind,
        work_days_per_week: Some(days),
        eos_applies: None,
    }
}

#[tokio::test]
async fn a_part_time_contract_is_fixed_term_without_the_award_and_its_hours_only_warn() {
    let db = TestDb::create().await;
    // A 6-hour usual day: part time = fewer than 3 hours a day.
    let a = company(&db, "A", 6).await;
    let keys = Keyring::new(Arc::new(LocalKek::for_tests(7)));
    let caller = Caller {
        principal: a.principal,
        access: &AllowAll,
    };
    let ctx = Ctx {
        database: db.app_user(),
        keyring: Some(&keys),
        caller: &caller,
    };
    let person = employees::create(&ctx, &meta(), &employee("P1", a.legal_entity))
        .await
        .unwrap();

    // Part time is a fixed term (Implementing Regulation Art. 27 first (1)).
    let open_ended = ContractInput {
        contract_type: ContractType::Indefinite,
        end_date: None,
        ..contract(Some(EmploymentKind::PartTime), 10, Some(5))
    };
    let error = contracts::create(&ctx, &meta(), person.id, &open_ended)
        .await
        .unwrap_err();
    assert_eq!(
        field_code(&error),
        ("contract_type".into(), "PART_TIME_FIXED_ONLY".into())
    );
    // And the table refuses it by SQL too.
    let mut tx = db.app_user().begin_tenant(&a.tenant).await.unwrap();
    let refused = sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
         employment_kind) VALUES ($1, $2, 'INDEFINITE', '2026-01-01', 10, 100000, 'PART_TIME')",
    )
    .bind(a.tenant.tenant_id.as_uuid())
    .bind(person.id)
    .execute(&mut *tx)
    .await
    .unwrap_err();
    assert_eq!(
        refused
            .as_database_error()
            .and_then(|e| e.code())
            .as_deref(),
        Some("23514")
    );
    tx.rollback().await.unwrap();

    // 5 days x 2 hours: part time, no award by default, no warning.
    let made = contracts::create(
        &ctx,
        &meta(),
        person.id,
        &contract(Some(EmploymentKind::PartTime), 10, Some(5)),
    )
    .await
    .unwrap();
    assert_eq!(made.employment_kind, EmploymentKind::PartTime);
    assert!(!made.eos_applies);
    assert_eq!(made.work_days_per_week, Some(5));
    assert_eq!(made.hours_warning, None);
    // 5 days x 3 hours is half of the usual day: a warning, never a refusal; the kind stays when not sent.
    let longer = contracts::update(
        &ctx,
        &meta(),
        person.id,
        made.id,
        &ContractInput {
            work_days_per_week: None,
            ..contract(None, 15, None)
        },
    )
    .await
    .unwrap();
    assert_eq!(longer.employment_kind, EmploymentKind::PartTime);
    assert_eq!(longer.work_days_per_week, Some(5));
    assert!(!longer.eos_applies);
    assert_eq!(
        longer.hours_warning,
        Some(HoursWarning::PartTimeHoursNotBelowHalf)
    );
    // A part-time contract left part time cannot become open-ended.
    let error = contracts::update(
        &ctx,
        &meta(),
        person.id,
        made.id,
        &ContractInput {
            contract_type: ContractType::Indefinite,
            end_date: None,
            ..contract(None, 10, Some(5))
        },
    )
    .await
    .unwrap_err();
    assert_eq!(
        field_code(&error),
        ("contract_type".into(), "PART_TIME_FIXED_ONLY".into())
    );
    // Back to full time: the award follows the kind unless HR says otherwise.
    let full = contracts::update(
        &ctx,
        &meta(),
        person.id,
        made.id,
        &contract(Some(EmploymentKind::FullTime), 40, Some(5)),
    )
    .await
    .unwrap();
    assert!(full.eos_applies);
    assert_eq!(full.hours_warning, None);
    let granted = contracts::update(
        &ctx,
        &meta(),
        person.id,
        made.id,
        &ContractInput {
            eos_applies: Some(false),
            ..contract(Some(EmploymentKind::PartTime), 10, Some(5))
        },
    )
    .await
    .unwrap();
    assert!(!granted.eos_applies);

    // Payroll reads the kind of the contract on a day.
    let mut tx = db.app_user().begin_tenant(&a.tenant).await.unwrap();
    let facts = people::payroll::pay_facts(&mut tx, &[person.id], date(2026, 6, 30).as_naive())
        .await
        .unwrap();
    assert_eq!(facts[&person.id].employment_kind, EmploymentKind::PartTime);
    let after = people::payroll::pay_facts(&mut tx, &[person.id], date(2027, 6, 30).as_naive())
        .await
        .unwrap();
    assert_eq!(after[&person.id].employment_kind, EmploymentKind::FullTime);
    tx.rollback().await.unwrap();
}

fn ctx_of<'a>(db: &'a TestDb, keys: &'a Keyring, caller: &'a Caller<'a>) -> Ctx<'a> {
    Ctx {
        database: db.app_user(),
        keyring: Some(keys),
        caller,
    }
}

fn check_violation(error: &sqlx::Error) -> Option<String> {
    error
        .as_database_error()
        .and_then(|e| e.code())
        .map(|code| code.into_owned())
}

/// u822-21: a FULL_TIME contract always grants the end-of-service award (Labor Law Arts. 84 and 8): 400 `eos_applies`
/// EOS_REQUIRED_FULL_TIME on create and update, the table CHECK of 0106 behind it. PART_TIME keeps the choice.
#[tokio::test]
async fn a_full_time_contract_always_grants_the_award() {
    let db = TestDb::create().await;
    let a = company(&db, "A", 8).await;
    let keys = Keyring::new(Arc::new(LocalKek::for_tests(7)));
    let caller = Caller {
        principal: a.principal,
        access: &AllowAll,
    };
    let ctx = ctx_of(&db, &keys, &caller);
    let person = employees::create(&ctx, &meta(), &employee("F1", a.legal_entity))
        .await
        .unwrap();
    let refused = (
        "eos_applies".to_owned(),
        contracts::EOS_REQUIRED_FULL_TIME.to_owned(),
    );
    let without_award = |kind| ContractInput {
        eos_applies: Some(false),
        ..contract(kind, 40, Some(5))
    };

    // Create: FULL_TIME named or omitted (the default kind), with the award switched off.
    for kind in [Some(EmploymentKind::FullTime), None] {
        let error = contracts::create(&ctx, &meta(), person.id, &without_award(kind))
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::ValidationFailed);
        assert_eq!(field_code(&error), refused);
    }
    assert!(
        contracts::list(&ctx, person.id)
            .await
            .unwrap()
            .items
            .is_empty()
    );

    // Update of a full-time contract: refused when the kind is named and when it is kept from the row.
    let full = contracts::create(
        &ctx,
        &meta(),
        person.id,
        &contract(Some(EmploymentKind::FullTime), 40, Some(5)),
    )
    .await
    .unwrap();
    assert!(full.eos_applies);
    for kind in [Some(EmploymentKind::FullTime), None] {
        let error = contracts::update(&ctx, &meta(), person.id, full.id, &without_award(kind))
            .await
            .unwrap_err();
        assert_eq!(field_code(&error), refused);
    }

    // PART_TIME: false by default, HR may switch it on and off again.
    let part = contracts::create(
        &ctx,
        &meta(),
        person.id,
        &contract(Some(EmploymentKind::PartTime), 10, Some(5)),
    )
    .await
    .unwrap();
    assert!(!part.eos_applies);
    let granted = contracts::update(
        &ctx,
        &meta(),
        person.id,
        part.id,
        &ContractInput {
            eos_applies: Some(true),
            ..contract(None, 10, Some(5))
        },
    )
    .await
    .unwrap();
    assert!(granted.eos_applies);
    let taken_back = contracts::update(&ctx, &meta(), person.id, part.id, &without_award(None))
        .await
        .unwrap();
    assert_eq!(taken_back.employment_kind, EmploymentKind::PartTime);
    assert!(!taken_back.eos_applies);
    // ... but a part-time contract turned full time takes the award with it.
    let error = contracts::update(
        &ctx,
        &meta(),
        person.id,
        part.id,
        &without_award(Some(EmploymentKind::FullTime)),
    )
    .await
    .unwrap_err();
    assert_eq!(field_code(&error), refused);

    // The table refuses it by SQL too (CHECK contracts_full_time_eos_applies), on insert and on update.
    let mut tx = db.app_user().begin_tenant(&a.tenant).await.unwrap();
    let error = sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
         employment_kind, eos_applies) VALUES ($1, $2, 'INDEFINITE', '2026-01-01', 40, 100000, 'FULL_TIME', false)",
    )
    .bind(a.tenant.tenant_id.as_uuid())
    .bind(person.id)
    .execute(&mut *tx)
    .await
    .unwrap_err();
    assert_eq!(check_violation(&error).as_deref(), Some("23514"));
    tx.rollback().await.unwrap();
    let mut tx = db.app_user().begin_tenant(&a.tenant).await.unwrap();
    let error =
        sqlx::query("UPDATE contracts SET eos_applies = false WHERE tenant_id = $1 AND id = $2")
            .bind(a.tenant.tenant_id.as_uuid())
            .bind(full.id)
            .execute(&mut *tx)
            .await
            .unwrap_err();
    assert_eq!(check_violation(&error).as_deref(), Some("23514"));
    tx.rollback().await.unwrap();
    // A part-time row without the award passes the CHECK.
    let mut tx = db.app_user().begin_tenant(&a.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, end_date, weekly_hours, \
         basic_salary, employment_kind, eos_applies) \
         VALUES ($1, $2, 'FIXED', '2027-01-01', '2027-12-31', 10, 100000, 'PART_TIME', false)",
    )
    .bind(a.tenant.tenant_id.as_uuid())
    .bind(person.id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
}

/// Migration 0106: a full-time contract saved without the award before it gets the award; a part-time one keeps its
/// choice.
#[tokio::test]
async fn the_migration_gives_the_award_back_to_full_time_contracts() {
    let db = TestDb::create_empty().await;
    // Everything before u822-21's 0106.
    db::migrations::MIGRATOR
        .run_to(105, db.migrator())
        .await
        .unwrap();
    let a = company(&db, "A", 8).await;
    let keys = Keyring::new(Arc::new(LocalKek::for_tests(7)));
    let caller = Caller {
        principal: a.principal,
        access: &AllowAll,
    };
    let ctx = ctx_of(&db, &keys, &caller);
    let person = employees::create(&ctx, &meta(), &employee("M1", a.legal_entity))
        .await
        .unwrap();
    // Written by SQL: the service of today reads tables that are younger than 0105. The first one has the void clause saved
    // before the rule existed.
    let mut tx = db.app_user().begin_tenant(&a.tenant).await.unwrap();
    let mut ids = Vec::new();
    for (kind, start, end, hours) in [
        ("FULL_TIME", date(2026, 1, 1), date(2026, 12, 31), 40),
        ("PART_TIME", date(2027, 1, 1), date(2027, 12, 31), 10),
    ] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, end_date, weekly_hours, \
               basic_salary, employment_kind, work_days_per_week, eos_applies) \
             VALUES ($1, $2, 'FIXED', $3, $4, $5, 300000, $6, 5, false) RETURNING id",
        )
        .bind(a.tenant.tenant_id.as_uuid())
        .bind(person.id)
        .bind(start.as_naive())
        .bind(end.as_naive())
        .bind(hours)
        .bind(kind)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        ids.push(id);
    }
    tx.commit().await.unwrap();

    db::migrations::MIGRATOR.run(db.migrator()).await.unwrap();

    let after = contracts::list(&ctx, person.id).await.unwrap().items;
    let flag = |id| after.iter().find(|c| c.id == id).unwrap().eos_applies;
    assert!(flag(ids[0]));
    assert!(!flag(ids[1]));
}

/// T-0116 s845-2: neither reveal of an identity number answers for another company's employee, nor for a
/// document under an employee it does not belong to: 404, and nothing is audited.
#[tokio::test]
async fn an_identity_reveal_never_crosses_a_company_or_an_employee() {
    use people::documents::{self, DocumentType, IdentityDocumentInput};
    use people::identity_numbers::{self, IdentityNumberField, IdentityNumberRevealInput};

    let db = TestDb::create().await;
    let a = company(&db, "A", 8).await;
    let b = company(&db, "B", 8).await;
    let keys = Keyring::new(Arc::new(LocalKek::for_tests(7)));
    let caller = Caller {
        principal: a.principal,
        access: &AllowAll,
    };
    let ctx = ctx_of(&db, &keys, &caller);
    let other = Caller {
        principal: b.principal,
        access: &AllowAll,
    };
    let other_ctx = ctx_of(&db, &keys, &other);
    let person = employees::create(&ctx, &meta(), &employee("E1", a.legal_entity))
        .await
        .unwrap();
    let colleague = employees::create(
        &ctx,
        &meta(),
        &EmployeeInput {
            national_id: Some("1000000002".to_owned()),
            iban: None,
            ..employee("E2", a.legal_entity)
        },
    )
    .await
    .unwrap();
    let document = documents::create(
        &ctx,
        &meta(),
        person.id,
        &IdentityDocumentInput {
            document_type: DocumentType::Passport,
            number: "A1234567".into(),
            issue_date: None,
            expiry_date: None,
            issue_place: None,
        },
    )
    .await
    .unwrap();
    let national_id = IdentityNumberRevealInput {
        field: IdentityNumberField::NationalId,
    };

    // The owner company reads both whole.
    let shown = identity_numbers::reveal(&ctx, &meta(), person.id, &national_id)
        .await
        .unwrap();
    assert_eq!(shown.value.as_deref(), Some("1000000001"));
    let shown = identity_numbers::reveal_document(&ctx, &meta(), person.id, document.id)
        .await
        .unwrap();
    assert_eq!(shown.number, "A1234567");

    // Another company, with every right of its own: 404 for both.
    let error = identity_numbers::reveal(&other_ctx, &meta(), person.id, &national_id)
        .await
        .err()
        .unwrap();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = identity_numbers::reveal_document(&other_ctx, &meta(), person.id, document.id)
        .await
        .err()
        .unwrap();
    assert_eq!(error.code, ErrorCode::NotFound);
    // The document under a colleague of the same company, and an unknown employee: 404.
    let error = identity_numbers::reveal_document(&ctx, &meta(), colleague.id, document.id)
        .await
        .err()
        .unwrap();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = identity_numbers::reveal(&ctx, &meta(), Uuid::now_v7(), &national_id)
        .await
        .err()
        .unwrap();
    assert_eq!(error.code, ErrorCode::NotFound);

    // Only the two answered reveals were audited; the refused ones left nothing in either company.
    for (tenant, expected) in [(&a.tenant, 2_i64), (&b.tenant, 0)] {
        let mut tx = db.app_user().begin_tenant(tenant).await.unwrap();
        let audited: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_events WHERE action = 'people.employee.identity_number.reveal'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(audited, expected);
    }
    db.drop_database().await;
}

/// T-0116 u822-17: the day a GOSI wage was registered is never after today (Saudi date); a date already stored
/// may be sent back as it is.
#[tokio::test]
async fn the_gosi_wage_date_is_never_in_the_future() {
    let db = TestDb::create().await;
    let a = company(&db, "A", 8).await;
    let keys = Keyring::new(Arc::new(LocalKek::for_tests(7)));
    let caller = Caller {
        principal: a.principal,
        access: &AllowAll,
    };
    let ctx = ctx_of(&db, &keys, &caller);
    let person = employees::create(&ctx, &meta(), &employee("E1", a.legal_entity))
        .await
        .unwrap();
    let today: chrono::NaiveDate =
        sqlx::query_scalar("SELECT (now() AT TIME ZONE 'Asia/Riyadh')::date")
            .fetch_one(db.migrator())
            .await
            .unwrap();
    let on = |day: chrono::NaiveDate| PayrollDetailsInput {
        gosi_registered_wage: Some(Money::from_halalas(700_000)),
        gosi_registered_wage_on: Some(CivilDate::from_naive(day)),
        ..details(SalaryDestination::BankAccountKsa)
    };
    let tomorrow = today.succ_opt().unwrap();
    let error = payroll_details::update(&ctx, &meta(), person.id, &on(tomorrow))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    assert_eq!(
        field_code(&error),
        ("gosi_registered_wage_on".to_owned(), "IN_FUTURE".to_owned())
    );
    let saved = payroll_details::update(&ctx, &meta(), person.id, &on(today))
        .await
        .unwrap();
    assert_eq!(
        saved.gosi_registered_wage_on,
        Some(CivilDate::from_naive(today))
    );

    // A future date written before this rule does not block the next save of the same record.
    let mut tx = db.app_user().begin_tenant(&a.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET gosi_registered_wage_on = $2 WHERE id = $1")
        .bind(person.id)
        .bind(tomorrow)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let kept = PayrollDetailsInput {
        gosi_prior_periods: Some(true),
        gosi_change_reason: Some("As GOSI shows it".into()),
        ..on(tomorrow)
    };
    let saved = payroll_details::update(&ctx, &meta(), person.id, &kept)
        .await
        .unwrap();
    assert_eq!(saved.gosi_prior_periods, Some(true));
    db.drop_database().await;
}

/// q1064-4: with another nationality the case goes, audited, and does not come back with the old nationality. Another field of
/// the record leaves it alone.
#[tokio::test]
async fn another_nationality_clears_the_insurance_case() {
    let db = TestDb::create().await;
    let a = company(&db, "A", 8).await;
    let keys = Keyring::new(Arc::new(LocalKek::for_tests(7)));
    let caller = Caller {
        principal: a.principal,
        access: &AllowAll,
    };
    let ctx = ctx_of(&db, &keys, &caller);
    let saudi = employee("E1", a.legal_entity);
    assert_eq!(saudi.nationality, "SAU");
    let person = employees::create(&ctx, &meta(), &saudi).await.unwrap();
    let facts = PayrollDetailsInput {
        gosi_registered: Some(Some(true)),
        gosi_case: Some(Some(GosiCase::Pensioner)),
        gosi_change_reason: Some("As GOSI shows it".into()),
        ..details(SalaryDestination::BankAccountKsa)
    };
    payroll_details::update(&ctx, &meta(), person.id, &facts)
        .await
        .unwrap();

    let moved = employees::EmployeeInput {
        mobile: Some("+966500000077".into()),
        ..saudi.clone()
    };
    let foreigner = employees::EmployeeInput {
        nationality: "EGY".into(),
        ..saudi.clone()
    };
    for (input, case) in [
        (&moved, Some(GosiCase::Pensioner)),
        (&foreigner, None),
        (&saudi, None),
    ] {
        employees::update(&ctx, &meta(), person.id, input, &NothingFollows)
            .await
            .unwrap();
        let now = payroll_details::get(&ctx, person.id).await.unwrap();
        assert_eq!(now.gosi_case, case);
        assert_eq!(now.gosi_registered, Some(true));
        // q1064-9: the reason was that of the case.
        assert_eq!(now.gosi_change_reason.is_some(), case.is_some());
    }

    let mut tx = db.app_user().begin_tenant(&a.tenant).await.unwrap();
    let audited: Vec<(serde_json::Value, serde_json::Value)> = sqlx::query_as(
        "SELECT before_data, after_data FROM audit_events \
         WHERE entity_id = $1 AND action = 'people.employee.payroll_details.update' ORDER BY occurred_at, id",
    )
    .bind(person.id)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(audited.len(), 2);
    let (before, after) = &audited[1];
    assert_eq!(before["insurance"]["case"], "PENSIONER");
    assert_eq!(after["insurance"]["case"], serde_json::Value::Null);
    assert_eq!(after["insurance"]["reason"], "NATIONALITY_CHANGED");
    assert_eq!(after["changed_fields"], serde_json::json!(["gosi_case"]));
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

/// T-0291 (migration 0153): the facts of a person at GOSI. The number is sealed, shown masked, whole only through the reveal;
/// the audit log has the facts before and after with the reason, never the number; nobody of another company reaches them.
#[tokio::test]
async fn the_insurance_facts_are_kept_sealed_audited_and_read_by_payroll() {
    let db = TestDb::create().await;
    let a = company(&db, "A", 8).await;
    let keys = Keyring::new(Arc::new(LocalKek::for_tests(7)));
    let caller = Caller {
        principal: a.principal,
        access: &AllowAll,
    };
    let ctx = ctx_of(&db, &keys, &caller);
    let person = employees::create(&ctx, &meta(), &employee("E1", a.legal_entity))
        .await
        .unwrap();
    let start = payroll_details::get(&ctx, person.id).await.unwrap();
    assert_eq!(
        (start.gosi_registered, start.gosi_case),
        (None, None),
        "nothing is recorded for anybody at first"
    );

    let facts = PayrollDetailsInput {
        gosi_registered: Some(Some(true)),
        gosi_number: Some(Some("123 456 789".into())),
        gosi_registered_on: Some(Some(date(2025, 3, 1))),
        gosi_case: Some(Some(GosiCase::Pensioner)),
        gosi_change_reason: Some("As GOSI shows it".into()),
        ..details(SalaryDestination::BankAccountKsa)
    };
    let saved = payroll_details::update(&ctx, &meta(), person.id, &facts)
        .await
        .unwrap();
    assert_eq!(saved.gosi_registered, Some(true));
    assert_eq!(saved.gosi_number_masked.as_deref(), Some("*****6789"));
    assert_eq!(saved.gosi_registered_on, Some(date(2025, 3, 1)));
    assert_eq!(saved.gosi_case, Some(GosiCase::Pensioner));
    assert_eq!(
        saved.gosi_change_reason.as_deref(),
        Some("As GOSI shows it")
    );

    // A client that does not know these facts saves another field: they stay, and so does the reason.
    let other = PayrollDetailsInput {
        gosi_registered_wage: Some(Money::from_halalas(700_000)),
        gosi_registered_wage_on: Some(date(2026, 1, 1)),
        ..details(SalaryDestination::BankAccountKsa)
    };
    let kept = payroll_details::update(&ctx, &meta(), person.id, &other)
        .await
        .unwrap();
    assert_eq!(kept.gosi_registered, Some(true));
    assert_eq!(kept.gosi_number_masked, saved.gosi_number_masked);
    assert_eq!(kept.gosi_case, saved.gosi_case);
    assert_eq!(kept.gosi_change_reason, saved.gosi_change_reason);

    // Without a reason nothing is stored.
    let silent = PayrollDetailsInput {
        gosi_registered: Some(Some(false)),
        ..other.clone()
    };
    let error = payroll_details::update(&ctx, &meta(), person.id, &silent)
        .await
        .unwrap_err();
    assert_eq!(
        field_code(&error),
        ("gosi_change_reason".to_owned(), "REQUIRED".to_owned())
    );

    let whole = payroll_details::reveal(
        &ctx,
        &meta(),
        person.id,
        &reveal_of(PayrollNumberField::GosiNumber),
    )
    .await
    .unwrap();
    assert_eq!(whole.value.as_deref(), Some("123456789"));

    let mut tx = db.app_user().begin_tenant(&a.tenant).await.unwrap();
    let sealed: Vec<u8> = sqlx::query_scalar("SELECT gosi_number_enc FROM employees WHERE id = $1")
        .bind(person.id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert!(!sealed.windows(9).any(|part| part == b"123456789"));
    let audited: Vec<(serde_json::Value, serde_json::Value)> = sqlx::query_as(
        "SELECT before_data, after_data FROM audit_events \
         WHERE entity_id = $1 AND action = 'people.employee.payroll_details.update' ORDER BY occurred_at, id",
    )
    .bind(person.id)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(audited.len(), 2);
    let (before, after) = &audited[0];
    assert_eq!(
        after["changed_fields"],
        serde_json::json!([
            "gosi_registered",
            "gosi_number",
            "gosi_registered_on",
            "gosi_case"
        ])
    );
    assert_eq!(before["insurance"]["registered"], serde_json::Value::Null);
    assert_eq!(
        after["insurance"],
        serde_json::json!({
            "prior_periods": null, "registered": true, "number_recorded": true,
            "registered_on": "2025-03-01", "case": "PENSIONER", "applies_from": null,
            "earlier": [], "reason": "As GOSI shows it"
        })
    );
    assert!(audited[1].1.get("insurance").is_none());
    for (before, after) in &audited {
        assert!(!format!("{before}{after}").contains("123456789"));
    }
    let month = people::payroll::employees_for_period(
        &mut tx,
        a.legal_entity,
        date(2026, 11, 1).as_naive(),
        date(2026, 11, 30).as_naive(),
        None,
    )
    .await
    .unwrap();
    assert_eq!(
        (month[0].gosi_registered, month[0].gosi_case),
        (Some(true), Some(GosiCase::Pensioner))
    );
    // The table takes no other case and no empty reason (23514).
    for broken in [
        "UPDATE employees SET gosi_case = 'RETIRED' WHERE id = $1",
        "UPDATE employees SET gosi_change_reason = '' WHERE id = $1",
        "UPDATE employees SET gosi_number_enc = '\\x00' WHERE id = $1",
    ] {
        sqlx::query("SAVEPOINT attempt")
            .execute(&mut *tx)
            .await
            .unwrap();
        let refused = sqlx::query(broken)
            .bind(person.id)
            .execute(&mut *tx)
            .await
            .unwrap_err();
        assert_eq!(
            check_violation(&refused).as_deref(),
            Some("23514"),
            "{broken}"
        );
        sqlx::query("ROLLBACK TO SAVEPOINT attempt")
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.rollback().await.unwrap();

    // Another company: not through the api, and no row through the database.
    let b = company(&db, "B", 8).await;
    let stranger = Caller {
        principal: b.principal,
        access: &AllowAll,
    };
    let error = payroll_details::update(&ctx_of(&db, &keys, &stranger), &meta(), person.id, &facts)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let mut tx = db.app_user().begin_tenant(&b.tenant).await.unwrap();
    let touched =
        sqlx::query("UPDATE employees SET gosi_registered = false, gosi_case = NULL WHERE id = $1")
            .bind(person.id)
            .execute(&mut *tx)
            .await
            .unwrap();
    assert_eq!(touched.rows_affected(), 0);
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

/// T-0291 S-A2 (migration 0162, q1064-5): a fact holds from its month; the months before keep what was recorded for them, and payroll
/// reads each month with its own facts.
#[tokio::test]
async fn an_insurance_fact_holds_from_its_month() {
    let db = TestDb::create().await;
    let a = company(&db, "A", 8).await;
    let keys = Keyring::new(Arc::new(LocalKek::for_tests(7)));
    let caller = Caller {
        principal: a.principal,
        access: &AllowAll,
    };
    let ctx = ctx_of(&db, &keys, &caller);
    let saudi = employee("E1", a.legal_entity);
    let person = employees::create(&ctx, &meta(), &saudi).await.unwrap();
    let recorded = |registered, case, from: Option<Option<CivilDate>>| PayrollDetailsInput {
        gosi_registered: Some(Some(registered)),
        gosi_case: Some(case),
        gosi_applies_from: from,
        gosi_change_reason: Some("As GOSI shows it".into()),
        ..details(SalaryDestination::BankAccountKsa)
    };
    let pensioner = Some(GosiCase::Pensioner);
    for input in [
        recorded(true, pensioner, None),
        recorded(false, None, Some(Some(date(2026, 3, 1)))),
    ] {
        payroll_details::update(&ctx, &meta(), person.id, &input)
            .await
            .unwrap();
    }
    let now = payroll_details::get(&ctx, person.id).await.unwrap();
    assert_eq!(now.gosi_applies_from, Some(date(2026, 3, 1)));
    let months = async || {
        let mut tx = db.app_user().begin_tenant(&a.tenant).await.unwrap();
        let mut facts = Vec::new();
        for month in [1, 2, 3, 4] {
            let (from, to) = (date(2026, month, 1), date(2026, month, 28));
            let read = people::payroll::employees_for_period(
                &mut tx,
                a.legal_entity,
                from.as_naive(),
                to.as_naive(),
                None,
            );
            let people = read.await.unwrap();
            facts.push((people[0].gosi_registered, people[0].gosi_case));
        }
        tx.rollback().await.unwrap();
        facts
    };
    let (before, after) = ((Some(true), pensioner), (Some(false), None));
    assert_eq!(months().await, [before, before, after, after]);

    // The same facts a month earlier: only the date was wrong. It needs a reason as every change.
    let silent = PayrollDetailsInput {
        gosi_change_reason: None,
        ..recorded(false, None, Some(Some(date(2026, 2, 1))))
    };
    let error = payroll_details::update(&ctx, &meta(), person.id, &silent)
        .await
        .unwrap_err();
    assert_eq!(
        field_code(&error),
        ("gosi_change_reason".to_owned(), "REQUIRED".to_owned())
    );
    let earlier = recorded(false, None, Some(Some(date(2026, 2, 1))));
    payroll_details::update(&ctx, &meta(), person.id, &earlier)
        .await
        .unwrap();
    assert_eq!(months().await, [before, after, after, after]);

    // Another nationality takes the case out of the earlier months too; the rest of them stays.
    let foreigner = EmployeeInput {
        nationality: "EGY".into(),
        ..saudi.clone()
    };
    employees::update(&ctx, &meta(), person.id, &foreigner, &NothingFollows)
        .await
        .unwrap();
    assert_eq!(months().await, [(Some(true), None), after, after, after]);

    // Without a date the facts hold for every month.
    let always = recorded(false, None, Some(None));
    let saved = payroll_details::update(&ctx, &meta(), person.id, &always)
        .await
        .unwrap();
    assert_eq!(saved.gosi_applies_from, None);
    assert_eq!(months().await, [after; 4]);
    db.drop_database().await;
}

/// q1078-1, -2, -3: registered from May 2099, then not registered from January 2026. May is asked about, kept or dropped as told, and the
/// record shows every entry with its month and the one of today.
#[tokio::test]
async fn facts_that_begin_later_are_never_lost_in_silence() {
    let db = TestDb::create().await;
    let a = company(&db, "A", 8).await;
    let keys = Keyring::new(Arc::new(LocalKek::for_tests(7)));
    let caller = Caller {
        principal: a.principal,
        access: &AllowAll,
    };
    let ctx = ctx_of(&db, &keys, &caller);
    let person = employees::create(&ctx, &meta(), &employee("E1", a.legal_entity))
        .await
        .unwrap();
    let recorded = |registered, from: Option<CivilDate>, later| PayrollDetailsInput {
        gosi_registered: Some(Some(registered)),
        gosi_applies_from: from.map(Some),
        gosi_later_facts: later,
        gosi_change_reason: Some("As GOSI shows it".into()),
        ..details(SalaryDestination::BankAccountKsa)
    };
    let save = async |input: PayrollDetailsInput| {
        payroll_details::update(&ctx, &meta(), person.id, &input).await
    };
    let (past, ahead) = (date(2026, 1, 1), date(2099, 5, 1));
    let entry = |registered, from, holds_today| GosiDatedFacts {
        applies_from: Some(from),
        gosi_registered: Some(registered),
        gosi_case: None,
        holds_today,
    };
    let first = save(recorded(true, Some(ahead), None)).await.unwrap();
    assert_eq!(first.gosi_timeline, [entry(true, ahead, false)]);

    let asked = save(recorded(false, Some(past), None)).await.unwrap_err();
    assert_eq!(asked.code, ErrorCode::Conflict);
    let named: Vec<(&str, &str)> = asked
        .details
        .iter()
        .map(|d| (d.field.as_str(), d.code.as_str()))
        .collect();
    assert_eq!(
        named,
        [
            ("gosi_later_facts", "LATER_FACTS"),
            ("gosi_timeline:2099-05-01", "LATER_FACTS"),
        ]
    );
    let silent = save(recorded(false, None, None)).await.unwrap_err();
    assert_eq!(
        field_code(&silent),
        ("gosi_applies_from".to_owned(), "REQUIRED".to_owned())
    );
    let still = payroll_details::get(&ctx, person.id).await.unwrap();
    assert_eq!(still.gosi_timeline, first.gosi_timeline, "nothing was kept");

    let kept = save(recorded(false, Some(past), Some(GosiLaterFacts::Keep)))
        .await
        .unwrap();
    assert_eq!(
        kept.gosi_timeline,
        [entry(false, past, true), entry(true, ahead, false)]
    );
    assert_eq!(
        (kept.gosi_registered, kept.gosi_applies_from),
        (Some(true), Some(ahead)),
        "the latest recorded"
    );
    let dropped = save(recorded(
        false,
        Some(date(2026, 2, 1)),
        Some(GosiLaterFacts::Drop),
    ))
    .await
    .unwrap();
    assert_eq!(
        dropped.gosi_timeline,
        [
            entry(false, past, false),
            entry(false, date(2026, 2, 1), true)
        ]
    );

    let mut tx = db.app_user().begin_tenant(&a.tenant).await.unwrap();
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE entity_id = $1 AND after_data->'insurance' IS NOT NULL",
    )
    .bind(person.id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(
        audited, 3,
        "each of the three saves, also the one that only added an earlier month"
    );
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

/// q0162-3: the record holds 100 earlier entries; the next one is a refusal of the field, never a failed statement.
#[tokio::test]
async fn more_changes_than_the_record_holds_are_refused() {
    let db = TestDb::create().await;
    let a = company(&db, "A", 8).await;
    let keys = Keyring::new(Arc::new(LocalKek::for_tests(7)));
    let caller = Caller {
        principal: a.principal,
        access: &AllowAll,
    };
    let ctx = ctx_of(&db, &keys, &caller);
    let person = employees::create(&ctx, &meta(), &employee("E1", a.legal_entity))
        .await
        .unwrap();
    let mut tx = db.app_user().begin_tenant(&a.tenant).await.unwrap();
    sqlx::query(
        "UPDATE employees SET gosi_registered = true, gosi_applies_from = DATE '2026-01-01', gosi_earlier = \
         (SELECT jsonb_agg(jsonb_build_object('from', (DATE '2010-01-01' + make_interval(months => n))::date, \
                 'registered', n % 2 = 0, 'case', NULL) ORDER BY n) FROM generate_series(0, 99) n) WHERE id = $1",
    )
    .bind(person.id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let next = PayrollDetailsInput {
        gosi_registered: Some(Some(false)),
        gosi_applies_from: Some(Some(date(2026, 2, 1))),
        gosi_change_reason: Some("As GOSI shows it".into()),
        ..details(SalaryDestination::BankAccountKsa)
    };
    let error = payroll_details::update(&ctx, &meta(), person.id, &next)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    assert_eq!(
        field_code(&error),
        ("gosi_applies_from".to_owned(), "TOO_MANY".to_owned())
    );
    db.drop_database().await;
}
