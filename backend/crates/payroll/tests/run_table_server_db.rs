//! T-0278 S10 against a real PostgreSQL: what the run table reads beside the amounts, and who may see it; either word for a
//! deduction finds the same item. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod group_world;

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{DefaultRole, Principal};
use group_world::{World, caller, locked, member, meta, world};
use kernel::{ErrorCode, Money, PageRequest};
use payroll::calc::LineKind;
use payroll::columns::RunColumns;
use payroll::entry_names::match_key;
use payroll::pay_items::{self, PayItemKind, PayItemPatch};
use payroll::payslips::PayslipPage;
use payroll::runs::{EntryKind, RunEntryInput};
use secrets::{FieldRef, Keyring, LocalKek};
use uuid::Uuid;

const IBAN: &str = "SA0380000000608010167519";
const NATIONAL_ID: &str = "1000000001";
const REGISTRATION: &str = "990001112";

async fn seal(w: &World, keyring: &Keyring, person: Uuid, column: &'static str, value: &str) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let field = FieldRef {
        table: "employees",
        column,
        row: person.as_bytes(),
    };
    let sealed = keyring
        .seal_field(&mut tx, field, value.as_bytes())
        .await
        .unwrap();
    let query = match column {
        "iban_enc" => {
            sqlx::query("UPDATE employees SET iban_enc = $2, iban_bidx = $3 WHERE id = $1")
        }
        "national_id_enc" => sqlx::query(
            "UPDATE employees SET national_id_enc = $2, national_id_bidx = $3 WHERE id = $1",
        ),
        other => panic!("{other}"),
    };
    query
        .bind(person)
        .bind(sealed)
        .bind(vec![7u8; 32])
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// [`world`] with a keyring; E1 has an IBAN, an identity number, a business unit and a last day.
async fn filled() -> World {
    let mut w = world().await;
    let keyring = Arc::new(Keyring::new(Arc::new(LocalKek::for_tests(7))));
    w.module.keyring = Some(keyring.clone());
    seal(&w, &keyring, w.people[0], "iban_enc", IBAN).await;
    seal(&w, &keyring, w.people[0], "national_id_enc", NATIONAL_ID).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let t = *w.tenant.tenant_id.as_uuid();
    sqlx::query("UPDATE legal_entities SET gosi_registration_no = $2 WHERE tenant_id = $1")
        .bind(t)
        .bind(REGISTRATION)
        .execute(&mut *tx)
        .await
        .unwrap();
    let unit: Uuid = sqlx::query_scalar(
        "INSERT INTO business_units (tenant_id, name_ar, name_en) VALUES ($1, 'وحدة', 'Synthetic Unit') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE employees SET business_unit_id = $2, end_date = '2027-01-31', status = 'INACTIVE' WHERE id = $1",
    )
    .bind(w.people[0])
    .bind(unit)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    w
}

async fn list(w: &World, who: &Principal, run: Uuid) -> PayslipPage {
    let page = PageRequest::new(None, None).unwrap();
    payroll::payslips::list(&w.module, &caller(who), run, &page)
        .await
        .unwrap()
}

async fn columns(w: &World, who: &Principal, run: Uuid) -> RunColumns {
    payroll::columns::run_columns(&w.module, &caller(who), run)
        .await
        .unwrap()
}

/// A manager of the pay group with this role, and no other right.
async fn group_member(w: &World, group: Uuid, role: &str) -> Principal {
    let who = member(w, DefaultRole::Manager).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_pay_group_managers (tenant_id, pay_group_id, membership_id, role, created_by_membership_id) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(group)
    .bind(who.membership_id)
    .bind(role)
    .bind(w.owner.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    who
}

/// Takes a permission from the roles the HR admin holds.
async fn take(w: &World, permission: &str) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let taken = sqlx::query(
        "DELETE FROM role_permissions WHERE tenant_id = $1 AND permission_code = $2 \
         AND role_id IN (SELECT r.id FROM roles r JOIN membership_roles m \
             ON m.tenant_id = r.tenant_id AND (m.role_id = r.id OR lower(r.code) = m.role_code) WHERE m.membership_id = $3)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(permission)
    .bind(w.hr.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(taken.rows_affected(), 1, "{permission}");
    tx.commit().await.unwrap();
}

/// Nothing personal, not even a key with null, and no whole or masked number anywhere in the answer.
fn assert_without_identity(page: &PayslipPage) {
    let text = serde_json::to_string(page).unwrap();
    for hidden in [
        "\"identity\"",
        "account_masked",
        "id_number",
        "bank_name",
        "***",
        IBAN,
        NATIONAL_ID,
    ] {
        assert!(!text.contains(hidden), "{hidden}");
    }
}

#[tokio::test]
async fn masked_numbers_only_for_who_reads_the_employee_file() {
    let w = filled().await;
    let group = w.default_group().await;
    let run = w.open(group, "2027-01").await;
    w.calculate(run).await;

    let page = list(&w, &w.hr, run).await;
    let first = &page.employees[0];
    let identity = first.identity.as_ref().unwrap();
    assert_eq!(
        identity.account_masked.as_deref(),
        Some("********************7519")
    );
    assert_eq!(identity.id_number_masked.as_deref(), Some("******0001"));
    assert_eq!(identity.bank_name, None);
    let none = page.employees[1].identity.as_ref().unwrap();
    assert_eq!(
        (&none.account_masked, &none.id_number_masked),
        (&None, &None)
    );
    let text = serde_json::to_string(&page).unwrap();
    assert!(!text.contains(IBAN) && !text.contains(NATIONAL_ID));
    assert_eq!(first.end_date.unwrap().to_string(), "2027-01-31");
    assert_eq!(
        first.business_unit_name_en.as_deref(),
        Some("Synthetic Unit")
    );
    assert_eq!(page.employees[1].end_date, None);
    assert_eq!(page.establishment.legal_entity_id, w.entity);
    assert_eq!(
        page.establishment.gosi_registration_no.as_deref(),
        Some(REGISTRATION)
    );

    // Every role of a pay group sees the run without them.
    for role in ["PAYROLL_ADMIN", "RUN_VIEWER", "PAYMENT_OFFICER"] {
        let who = group_member(&w, group, role).await;
        let page = list(&w, &who, run).await;
        assert_eq!(page.items.len(), 3, "{role}");
        assert_without_identity(&page);
        let text = serde_json::to_string(&page).unwrap();
        assert!(!text.contains(REGISTRATION) && !text.contains("gosi_registration_no"));
        assert_eq!(page.establishment.name_en, "Synthetic Main");
        assert!(!columns(&w, &who, run).await.items_nobody_has.is_empty());
    }
    // One payslip and the lists of people elsewhere never carry them, whoever reads.
    let one = payroll::payslips::get(&w.module, &caller(&w.hr), run, w.people[0])
        .await
        .unwrap();
    assert!(!serde_json::to_string(&one).unwrap().contains("***"));

    // A payroll reader of the whole company who lost the employee file, then the company profile.
    take(&w, "people.employee.read").await;
    let page = list(&w, &w.hr, run).await;
    assert_without_identity(&page);
    assert!(page.establishment.gosi_registration_no.is_some());
    take(&w, "platform.company.read").await;
    let page = list(&w, &w.hr, run).await;
    assert_eq!(page.establishment.gosi_registration_no, None);

    // Another company: no run, and nothing of ours among its own items.
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &group_world::REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    let everything = PageRequest::new(None, None).unwrap();
    let error = payroll::payslips::list(&w.module, &caller(&stranger), run, &everything)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = payroll::columns::run_columns(&w.module, &caller(&stranger), run)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    w.db.drop_database().await;
}

async fn entry(w: &World, run: Uuid, name: &str, amount: i64) -> payroll::runs::RunEntry {
    let input = RunEntryInput {
        days: None,
        employee_id: w.people[0],
        kind: EntryKind::Deduction,
        code: None,
        name_ar: Some(name.to_owned()),
        name_en: None,
        amount: Some(Money::from_halalas(amount)),
        overtime_minutes: None,
        note: Some("synthetic".to_owned()),
        idempotency_key: None,
        consent_on: None,
        reason: None,
    };
    payroll::runs::add_entry(&w.module, &caller(&w.hr), &meta(), run, &input)
        .await
        .unwrap()
}

#[tokio::test]
async fn every_item_in_use_and_the_totals_are_the_sums_of_the_parts() {
    let w = filled().await;
    let group = w.default_group().await;
    let run = w.open(group, "2027-01").await;
    assert!(columns(&w, &w.hr, run).await.items_nobody_has.is_empty());
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE contracts SET housing_allowance = 125000, other_allowances = 3003")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let typed = entry(&w, run, "خصم الجوال", 1_001).await;
    w.calculate(run).await;
    let fine = pay_items::list(&w.module, &caller(&w.hr), Some(PayItemKind::Deduction))
        .await
        .unwrap();
    let fine = fine
        .items
        .iter()
        .find(|i| i.code == "TRAFFIC_FINE")
        .unwrap();
    let off = PayItemPatch {
        expected_version: fine.version,
        stopped: Some(true),
        ..Default::default()
    };
    pay_items::update(
        &w.module,
        &caller(&w.hr),
        &meta(),
        fine.kind,
        &fine.code,
        &off,
    )
    .await
    .unwrap();

    let read = columns(&w, &w.hr, run).await;
    let has = |code: &str| read.items_nobody_has.iter().any(|c| c.code == code);
    assert!(has("BONUS") && has("TRANSPORT") && has("OTHER_DEDUCTION"));
    assert!(!has("TRAFFIC_FINE"), "it is off");
    assert!(!has("BASIC") && !has(&typed.code), "they have an amount");
    for column in &read.items_nobody_has {
        assert_eq!((column.amount.halalas(), column.employee_count), (0, 0));
        assert!(!column.name_ar.is_empty() && !column.name_en.is_empty());
        assert!(
            !read
                .columns
                .iter()
                .any(|c| (&c.code, c.kind) == (&column.code, column.kind))
        );
    }

    // Totals: equal to the lines, per person and for the run.
    let page = list(&w, &w.hr, run).await;
    let (mut allowances, mut cost) = (0, 0);
    for (slip, row) in page.items.iter().zip(&read.rows) {
        assert_eq!(slip.employee_id, row.employee_id);
        let sum = |keep: fn(&payroll::calc::PayLine) -> bool| -> i64 {
            slip.lines
                .iter()
                .filter(|l| keep(l))
                .map(|l| l.amount)
                .sum()
        };
        assert_eq!(
            row.totals.allowances.halalas(),
            sum(|l| ["HOUSING", "OTHER"].contains(&l.code.as_str()))
        );
        let (net, employer) = (
            slip.net_amount.halalas(),
            slip.employer_contribution.halalas(),
        );
        assert_eq!(row.totals.cost.halalas(), net + employer);
        allowances += row.totals.allowances.halalas();
        cost += row.totals.cost.halalas();

        // Social insurance: as the lines say, on basic + housing.
        let insurance = slip.social_insurance.unwrap();
        let share = sum(|l| l.code == "GOSI_EMPLOYEE");
        assert!(share > 0);
        assert_eq!(insurance.employee_share.halalas(), share);
        assert_eq!(insurance.total.halalas(), share + employer);
        assert_eq!(
            insurance.insurable_wage.unwrap().halalas(),
            sum(|l| l.kind == LineKind::Earning && ["BASIC", "HOUSING"].contains(&l.code.as_str()))
        );
        assert_eq!(slip.facts.words, 1);
    }
    assert_eq!(read.totals.allowances.halalas(), allowances);
    assert_eq!(read.totals.cost.halalas(), cost);
    assert_eq!(allowances, 3 * 128_003);

    // A payslip calculated before S10: the wage follows from its lines, else it is not claimed. Its words stay.
    let run = locked(&w, run).await.id;
    let mut tx = w.db.migrator().begin().await.unwrap();
    sqlx::query("ALTER TABLE payroll_payslips DISABLE TRIGGER USER")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(w.tenant.tenant_id.as_uuid().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let changed = sqlx::query(
        "UPDATE payroll_payslips SET facts = facts - 'words' - 'insurable_wage' WHERE run_id = $1",
    )
    .bind(run)
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(changed.rows_affected(), 3);
    sqlx::query("ALTER TABLE payroll_payslips ENABLE TRIGGER USER")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let old = list(&w, &w.hr, run).await;
    for (slip, before) in old.items.iter().zip(&page.items) {
        assert_eq!(slip.social_insurance, before.social_insurance);
        assert_eq!((slip.facts.words, &slip.lines), (0, &before.lines));
    }
    w.db.drop_database().await;
}

#[tokio::test]
async fn either_word_for_a_deduction_finds_the_same_item() {
    let w = world().await;
    let run = w.open(w.default_group().await, "2027-01").await;
    // The company's name from before, with the old word.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let code: String = sqlx::query_scalar(
        "INSERT INTO payroll_entry_names (tenant_id, kind, name_ar, match_key) \
         VALUES ($1, 'DEDUCTION', 'حسم الجوال', $2) RETURNING code",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(match_key("حسم الجوال"))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    for typed in ["خصم الجوال", "حسم الجوال"] {
        let suggested = payroll::entry_names::suggest(
            &w.module,
            &caller(&w.hr),
            EntryKind::Deduction,
            Some(typed),
        )
        .await
        .unwrap();
        assert_eq!(suggested.items.len(), 1, "{typed}");
        assert_eq!(suggested.items[0].code, code);
        let saved = entry(&w, run, typed, 100).await;
        assert_eq!(saved.code, code);
        assert_eq!(saved.name_ar.as_deref(), Some("حسم الجوال"));
    }
    for typed in ["خصم آخر", "حسم آخر"] {
        assert_eq!(entry(&w, run, typed, 100).await.code, "OTHER_DEDUCTION");
    }
    let new = pay_items::PayItemInput {
        kind: PayItemKind::Deduction,
        name_ar: "خصم الجوال".into(),
        name_en: None,
        description: None,
        legal_basis: Some(payroll::company_names::DeductionBasis::WrittenConsent),
        legal_basis_note: None,
    };
    let error = pay_items::create(&w.module, &caller(&w.hr), &meta(), &new)
        .await
        .unwrap_err();
    assert_eq!(error.details[0].code, "NAME_TAKEN");
    w.db.drop_database().await;
}
