//! T-0278 S10 against a real PostgreSQL: what the run table reads beside the amounts, and who may see it; either word for a
//! deduction finds the same item. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod group_world;

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{DataScope, DefaultRole, Principal};
use group_world::{World, approve, caller, locked, member, meta, queued, world};
use kernel::{ErrorCode, Money, PageRequest};
use payroll::calc::LineKind;
use payroll::columns::RunColumns;
use payroll::corrections::{
    self, PayslipCorrectedLine, PayslipCorrectionDraft, PayslipCorrectionInput,
};
use payroll::entry_names::match_key;
use payroll::group_rights::GroupRole;
use payroll::pay_items::{self, PayItemKind, PayItemPatch};
use payroll::payslips::{PayslipListing, PayslipMovedFrom, PayslipPage};
use payroll::run_operations::{OperationStatus, RunAction};
use payroll::run_people::{RunPeople, RunPeopleText};
use payroll::runs::{EntryKind, RunEntryInput, RunStatus};
use secrets::{FieldRef, Keyring, LocalKek};
use uuid::Uuid;

const IBAN: &str = "SA0380000000608010167519";
const NATIONAL_ID: &str = "1000000001";
const IQAMA: &str = "2000000002";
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
        "iqama_number_enc" => sqlx::query(
            "UPDATE employees SET iqama_number_enc = $2, iqama_number_bidx = $3 WHERE id = $1",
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

async fn run_sql(w: &World, sql: &'static str, id: Uuid) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let done = sqlx::query(sql).bind(id).execute(&mut *tx).await.unwrap();
    assert_eq!(done.rows_affected(), 1, "{sql}");
    tx.commit().await.unwrap();
}

/// [`world`] with a keyring; E1 has an IBAN, an identity number, a business unit and a last day; E2 an iqama and a last day
/// after the month.
async fn filled() -> World {
    let mut w = world().await;
    let keyring = Arc::new(Keyring::new(Arc::new(LocalKek::for_tests(7))));
    w.module.keyring = Some(keyring.clone());
    seal(&w, &keyring, w.people[0], "iban_enc", IBAN).await;
    seal(&w, &keyring, w.people[0], "national_id_enc", NATIONAL_ID).await;
    seal(&w, &keyring, w.people[1], "iqama_number_enc", IQAMA).await;
    let later = "UPDATE employees SET end_date = '2027-03-15', status = 'INACTIVE' WHERE id = $1";
    run_sql(&w, later, w.people[1]).await;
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

/// With the masked numbers, as the page asks when one of their columns is on.
async fn list(w: &World, who: &Principal, run: Uuid) -> PayslipPage {
    let listing = PayslipListing {
        with_identity: true,
        ..Default::default()
    };
    list_as(w, who, run, listing).await
}

async fn list_as(w: &World, who: &Principal, run: Uuid, listing: PayslipListing) -> PayslipPage {
    let page = PageRequest::new(None, None).unwrap();
    payroll::payslips::list_as(&w.module, &caller(who), &meta(), run, &page, listing)
        .await
        .unwrap()
}

/// What the audit log says about openings of the masked numbers, the first one first.
async fn openings(w: &World) -> Vec<serde_json::Value> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT after_data FROM audit_events WHERE tenant_id = $1 AND action = 'people.personal.list_view' \
         ORDER BY occurred_at, id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    rows
}

async fn columns(w: &World, who: &Principal, run: Uuid) -> RunColumns {
    payroll::columns::run_columns(&w.module, &caller(who), run)
        .await
        .unwrap()
}

/// A manager of the pay group with this role, and no other right.
async fn group_member(w: &World, group: Uuid, role: GroupRole) -> Principal {
    let who = member(w, DefaultRole::Manager).await;
    join_group(w, group, &who, role).await;
    who
}

async fn join_group(w: &World, group: Uuid, who: &Principal, role: GroupRole) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_pay_group_managers (tenant_id, pay_group_id, membership_id, role, created_by_membership_id) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(group)
    .bind(who.membership_id)
    .bind(role.as_db())
    .bind(w.owner.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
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
        IQAMA,
        "identity_unreadable",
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

    // Nobody asked: nothing is opened, and nothing recorded.
    let unasked = list_as(&w, &w.hr, run, PayslipListing::default()).await;
    assert_without_identity(&unasked);
    assert!(openings(&w).await.is_empty());

    let page = list(&w, &w.hr, run).await;
    let expected = serde_json::json!({
        "columns": ["ID_NUMBER", "SALARY_ACCOUNT"], "row_count": 3, "payroll_run_id": run,
    });
    assert_eq!(openings(&w).await, [expected]);
    let first = &page.employees[0];
    let identity = first.identity.as_ref().unwrap();
    assert_eq!(
        identity.account_masked.as_deref(),
        Some("********************7519")
    );
    assert_eq!(identity.id_number_masked.as_deref(), Some("******0001"));
    // Nothing was typed; the bank is read from the number.
    assert_eq!(identity.bank_name, None);
    assert_eq!(
        (
            identity.bank_name_ar.as_deref(),
            identity.bank_name_en.as_deref()
        ),
        (Some("مصرف الراجحي"), Some("Al Rajhi Bank"))
    );
    let second = page.employees[1].identity.as_ref().unwrap();
    assert_eq!(second.id_number_masked.as_deref(), Some("******0002"));
    let none = page.employees[2].identity.as_ref().unwrap();
    assert_eq!(
        (&none.account_masked, &none.id_number_masked),
        (&None, &None)
    );
    let text = serde_json::to_string(&page).unwrap();
    assert!(!text.contains(IBAN) && !text.contains(NATIONAL_ID) && !text.contains(IQAMA));
    assert_eq!(first.end_date.unwrap().to_string(), "2027-01-31");
    assert_eq!(
        first.business_unit_name_en.as_deref(),
        Some("Synthetic Unit")
    );
    // He leaves after the month: known to who reads the employee file.
    assert_eq!(
        page.employees[1].end_date.unwrap().to_string(),
        "2027-03-15"
    );
    assert_eq!(page.employees[2].end_date, None);
    assert_eq!(page.establishment.legal_entity_id, w.entity);
    assert_eq!(
        page.establishment.gosi_registration_no.as_deref(),
        Some(REGISTRATION)
    );

    // One person, as his drawer asks: one row is recorded for one person.
    let one = PayslipListing {
        with_identity: true,
        employee_id: Some(w.people[1]),
        ..Default::default()
    };
    let page = list_as(&w, &w.hr, run, one).await;
    let ids: Vec<Uuid> = page.employees.iter().map(|one| one.employee_id).collect();
    assert_eq!((page.items.len(), ids), (1, vec![w.people[1]]));
    assert_eq!(openings(&w).await[1]["row_count"], 1);

    // Every role of a pay group sees the run without them, and so does somebody whose right to the employee file holds only
    // for a department.
    let department: Uuid = {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let id = sqlx::query_scalar(
            "INSERT INTO org_units (tenant_id, name_ar, name_en) VALUES ($1, 'قسم', 'Synthetic Unit') RETURNING id",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    };
    let scoped = access::testing::member(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        &[(DefaultRole::HrAdmin.code(), DataScope::OrgUnit(department))],
    )
    .await;
    join_group(&w, group, &scoped, GroupRole::RunViewer).await;
    let mut readers = vec![scoped];
    for role in GroupRole::ALL {
        readers.push(group_member(&w, group, role).await);
    }
    for who in readers {
        let page = list(&w, &who, run).await;
        assert_eq!(page.items.len(), 3);
        assert_without_identity(&page);
        let last_days: Vec<Option<String>> = page
            .employees
            .iter()
            .map(|one| one.end_date.map(|day| day.to_string()))
            .collect();
        assert_eq!(last_days, [Some("2027-01-31".to_owned()), None, None]);
        let text = serde_json::to_string(&page).unwrap();
        assert!(!text.contains(REGISTRATION) && !text.contains("gosi_registration_no"));
        assert_eq!(page.establishment.name_en, "Synthetic Main");
        assert!(!columns(&w, &who, run).await.items_nobody_has.is_empty());
    }
    assert_eq!(
        openings(&w).await.len(),
        2,
        "nothing was opened for them, so nothing is recorded"
    );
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

/// Review of #997, B1: a last day after the month is in no other list of people either, whoever reads.
#[tokio::test]
async fn other_lists_of_people_never_have_the_last_day() {
    let w = filled().await;
    let group = w.default_group().await;
    // He leaves later too, and has no contract in the month: this run does not pay him.
    let later = "UPDATE employees SET end_date = '2027-03-15', status = 'INACTIVE' WHERE id = $1";
    run_sql(&w, later, w.people[2]).await;
    let none = "UPDATE contracts SET start_date = '2027-03-01' WHERE employee_id = $1";
    run_sql(&w, none, w.people[2]).await;
    let run = w.open(group, "2027-01").await;
    locked(&w, run).await;

    let viewer = group_member(&w, group, GroupRole::RunViewer).await;
    for who in [&viewer, &w.hr] {
        let me = caller(who);
        let payments = payroll::payments::list(&w.module, &me, run).await.unwrap();
        let him = payments
            .items
            .iter()
            .find(|item| item.employee.employee_id == w.people[1])
            .unwrap();
        let history = payroll::payments::history(&w.module, &me, him.payslip_id)
            .await
            .unwrap();
        let excluded = payroll::exclusions::of_run(&w.module, &me, run)
            .await
            .unwrap();
        assert_eq!(excluded.total, 1);
        assert_eq!(
            excluded.groups[0].people[0].employee.employee_id,
            w.people[2]
        );
        let filter = payroll::open_payments::OpenSalaryFilter::default();
        let page = PageRequest::new(None, None).unwrap();
        let open = payroll::open_payments::list(&w.module, &me, &filter, &page).await;
        // The salaries still due of the whole company are not for a viewer of one group.
        let open = if who == &w.hr {
            serde_json::to_string(&open.unwrap()).unwrap()
        } else {
            assert_eq!(open.unwrap_err().code, ErrorCode::Forbidden);
            String::new()
        };
        for (what, text) in [
            ("payments", serde_json::to_string(&payments).unwrap()),
            ("history", serde_json::to_string(&history).unwrap()),
            ("exclusions", serde_json::to_string(&excluded).unwrap()),
            ("open payments", open),
        ] {
            assert!(!text.contains("2027-03-15"), "{what}");
            assert!(!text.contains("2027-01-31"), "{what}");
        }
    }
    w.db.drop_database().await;
}

/// q994-3: one damaged value leaves out one identity, never the list or an amount.
#[tokio::test]
async fn a_damaged_number_does_not_hide_the_payslips() {
    let w = filled().await;
    let run = w.open(w.default_group().await, "2027-01").await;
    w.calculate(run).await;
    let whole = list(&w, &w.hr, run).await;
    let damage = "UPDATE employees SET iban_enc = set_byte(iban_enc, octet_length(iban_enc) - 1, \
                  get_byte(iban_enc, octet_length(iban_enc) - 1) # 1) WHERE id = $1";
    run_sql(&w, damage, w.people[0]).await;

    let page = list(&w, &w.hr, run).await;
    assert_eq!(page.items, whole.items);
    assert_eq!(page.employees[0].identity, None);
    assert!(page.employees[0].identity_unreadable);
    assert_eq!(page.employees[1..], whole.employees[1..]);
    assert!(!page.employees[1].identity_unreadable);
    w.db.drop_database().await;
}

/// What the page of a run shows as the insurable wage of E1, E2 and E3.
fn insurable(page: &PayslipPage) -> Vec<Option<i64>> {
    page.items
        .iter()
        .map(|slip| slip.social_insurance.clone().unwrap().insurable_wage)
        .map(|wage| wage.map(Money::halalas))
        .collect()
}

/// Makes the payslips of `run` look like those calculated before S10.
async fn forget_what_s10_keeps(w: &World, run: Uuid) {
    let forget =
        "UPDATE payroll_payslips SET facts = facts - 'words' - 'insurable_wage' WHERE run_id = $1";
    change_payslips(w, run, forget).await;
}

/// `change` ($1 the run) on payslips that no longer change.
async fn change_payslips(w: &World, run: Uuid, change: &'static str) {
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
    sqlx::query(change)
        .bind(run)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("ALTER TABLE payroll_payslips ENABLE TRIGGER USER")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// q994-7, q994-8: a part of a month, a wage outside the bounds, and the difference of a corrected month.
#[tokio::test]
async fn the_insurable_wage_is_the_one_the_shares_were_counted_on() {
    let w = world().await;
    let (full, above, joiner) = (w.people[0], w.people[1], w.people[2]);
    // Three halalas above the highest insurable wage: the shares are the same, so they do not tell it.
    let high = "UPDATE contracts SET basic_salary = 4500003 WHERE employee_id = $1";
    run_sql(&w, high, above).await;
    let joined = "UPDATE employees SET hire_date = '2027-01-17' WHERE id = $1";
    run_sql(&w, joined, joiner).await;
    let started = "UPDATE contracts SET start_date = '2027-01-17' WHERE employee_id = $1";
    run_sql(&w, started, joiner).await;
    let group = w.default_group().await;
    let run = locked(&w, w.open(group, "2027-01").await).await.id;

    let now = list(&w, &w.hr, run).await;
    let wages = insurable(&now);
    assert_eq!(wages[..2], [Some(600_000), Some(4_500_000)]);
    let part = wages[2].unwrap();
    assert!(part > 0 && part < 450_000, "{part}");
    let shares = now.items[2].social_insurance.clone().unwrap();
    assert_eq!(
        shares.total,
        shares
            .employee_share
            .checked_add(shares.employer_share)
            .unwrap()
    );

    forget_what_s10_keeps(&w, run).await;
    let old = list(&w, &w.hr, run).await;
    assert_eq!(insurable(&old), [Some(600_000), None, None]);
    for (old, now) in old.items.iter().zip(&now.items) {
        let (old, now) = (
            old.social_insurance.clone().unwrap(),
            now.social_insurance.clone().unwrap(),
        );
        assert_eq!(
            (old.employee_share, old.employer_share, old.total),
            (now.employee_share, now.employer_share, now.total)
        );
    }
    let one = payroll::payslips::get(&w.module, &caller(&w.hr), run, full)
        .await
        .unwrap();
    assert_eq!(one.social_insurance, old.items[0].social_insurance);

    // A correction of January is paid in February: it is no part of the wage of February.
    let draft = PayslipCorrectionDraft {
        start_from: None,
        keep: None,
        lines: Some(vec![PayslipCorrectedLine {
            code: "BONUS".to_owned(),
            days: None,
            minutes: None,
            amount: Some(Money::from_halalas(50_000)),
        }]),
    };
    let me = caller(&w.hr);
    let shown = corrections::preview(&w.module, &me, run, full, &draft)
        .await
        .unwrap();
    let input = PayslipCorrectionInput {
        draft,
        check: shown.check,
        reason: "synthetic correction".to_owned(),
        consent_on: None,
    };
    corrections::create(&w.module, &me, &meta(), run, full, &input)
        .await
        .unwrap();
    let february = locked(&w, w.open(group, "2027-02").await).await.id;
    for keeps in [true, false] {
        if !keeps {
            forget_what_s10_keeps(&w, february).await;
        }
        let page = list(&w, &w.hr, february).await;
        let slip = &page.items[0];
        assert!(
            slip.lines
                .iter()
                .any(|line| line.code == "CORRECTION_ADDED")
        );
        assert_eq!(insurable(&page)[0], Some(600_000));
    }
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
        payment_way: None,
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
    let fine = pay_items::list(
        &w.module,
        &caller(&w.hr),
        Some(PayItemKind::Deduction),
        None,
    )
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
        let insurance = slip.social_insurance.clone().unwrap();
        let share = sum(|l| l.code == "GOSI_EMPLOYEE");
        assert!(share > 0);
        assert_eq!(insurance.employee_share.halalas(), share);
        assert_eq!(insurance.total.halalas(), share + employer);
        assert_eq!(
            insurance.insurable_wage.unwrap().halalas(),
            sum(|l| l.kind == LineKind::Earning && ["BASIC", "HOUSING"].contains(&l.code.as_str()))
        );
        assert_eq!(slip.facts.words, 4);
    }
    assert_eq!(read.totals.allowances.halalas(), allowances);
    assert_eq!(read.totals.cost.halalas(), cost);
    assert_eq!(allowances, 3 * 128_003);

    // A payslip calculated before S10: the wage follows from its lines, else it is not claimed. Its words stay.
    let run = locked(&w, run).await.id;
    forget_what_s10_keeps(&w, run).await;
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
            None,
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

/// q994-5: the company's own name from before the ready type was called so comes first, in every way in.
#[tokio::test]
async fn the_own_name_of_the_company_comes_before_the_ready_type() {
    let w = world().await;
    let run = w.open(w.default_group().await, "2027-01").await;
    let (name, me) = ("خصم آخر", caller(&w.hr));
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let code: String = sqlx::query_scalar(
        "INSERT INTO payroll_entry_names (tenant_id, kind, name_ar, match_key) VALUES ($1, 'DEDUCTION', $2, $3) \
         RETURNING code",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(name)
    .bind(match_key(name))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let saved = entry(&w, run, name, 100).await;
    assert_eq!(saved.code, code);
    // The other word is still the ready type.
    assert_eq!(entry(&w, run, "حسم آخر", 100).await.code, "OTHER_DEDUCTION");

    // An edit that sends the name as it is.
    let item = async || {
        let all = pay_items::list(&w.module, &me, Some(PayItemKind::Deduction), None).await;
        let all = all.unwrap().items;
        all.into_iter().find(|item| item.code == code).unwrap()
    };
    let change = PayItemPatch {
        expected_version: item().await.version,
        name_ar: Some(name.to_owned()),
        name_en: Some("Own other".to_owned()),
        ..Default::default()
    };
    let kind = PayItemKind::Deduction;
    let changed = pay_items::update(&w.module, &me, &meta(), kind, &code, &change)
        .await
        .unwrap();
    assert_eq!(
        (changed.name_ar.as_str(), changed.name_en.as_deref()),
        (name, Some("Own other"))
    );

    // Stopped: it is refused, and never becomes the ready type. The entry that has it may still be edited.
    let off = PayItemPatch {
        expected_version: changed.version,
        stopped: Some(true),
        ..Default::default()
    };
    let refused = pay_items::update(&w.module, &me, &meta(), kind, &code, &off).await;
    assert_eq!(refused.unwrap_err().details[0].code, "IN_OPEN_RUN");
    let stop = "UPDATE payroll_entry_names SET stopped_at = now() WHERE tenant_id = $1";
    run_sql(&w, stop, *w.tenant.tenant_id.as_uuid()).await;
    let input = RunEntryInput {
        days: None,
        employee_id: w.people[1],
        kind: EntryKind::Deduction,
        code: None,
        name_ar: Some(name.to_owned()),
        name_en: None,
        amount: Some(Money::from_halalas(100)),
        overtime_minutes: None,
        note: Some("synthetic".to_owned()),
        idempotency_key: None,
        consent_on: None,
        reason: None,
        payment_way: None,
    };
    let error = payroll::runs::add_entry(&w.module, &me, &meta(), run, &input)
        .await
        .unwrap_err();
    assert_eq!(
        (
            error.details[0].field.as_str(),
            error.details[0].code.as_str()
        ),
        ("name_ar", "NAME_STOPPED")
    );
    let edit = payroll::runs::RunEntryUpdate {
        expected_version: saved.version,
        name_ar: Some(name.to_owned()),
        amount: Some(Money::from_halalas(200)),
        ..Default::default()
    };
    let edited = payroll::runs::update_entry(&w.module, &me, &meta(), run, saved.id, &edit)
        .await
        .unwrap();
    assert_eq!(
        (edited.code, edited.amount),
        (code, Some(Money::from_halalas(200)))
    );
    w.db.drop_database().await;
}

async fn summary(w: &World, run: Uuid, text: RunPeopleText) -> payroll::summary::RunSummary {
    let people = RunPeople::read(&text).unwrap();
    payroll::summary::summary(&w.module, &caller(&w.hr), run, &people)
        .await
        .unwrap()
}

/// T-0280 S5: the figures of some of the people are the sums of their payslips, in the run before too.
#[tokio::test]
async fn the_summary_of_some_people_is_the_sum_of_their_payslips() {
    let w = filled().await;
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let department: Uuid = sqlx::query_scalar(
        "INSERT INTO org_units (tenant_id, name_ar, name_en) VALUES ($1, 'قسم', 'Synthetic Unit') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    for (person, sql) in [
        (1, "UPDATE employees SET nationality = 'EGY' WHERE id = $1"),
        (
            2,
            "UPDATE employees SET salary_destination = 'CASH' WHERE id = $1",
        ),
    ] {
        sqlx::query(sql)
            .bind(w.people[person])
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    sqlx::query("UPDATE employees SET org_unit_id = $2 WHERE id = $1")
        .bind(w.people[0])
        .bind(department)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let group = w.default_group().await;
    let january = locked(&w, w.open(group, "2027-01").await).await.id;
    // E1 left in January: he is in the run before only.
    let run = w.open(group, "2027-02").await;
    w.calculate(run).await;
    let page = list_as(&w, &w.hr, run, PayslipListing::default()).await;
    let before = list_as(&w, &w.hr, january, PayslipListing::default()).await;

    let all = summary(&w, run, RunPeopleText::default()).await;
    assert_eq!(all.counts.included, page.items.len() as i64);
    let one = |field: &str, value: String| {
        let mut text = RunPeopleText::default();
        *match field {
            "department_id" => &mut text.department_id,
            "nationality" => &mut text.nationality,
            "payment" => &mut text.payment,
            other => panic!("{other}"),
        } = Some(value);
        text
    };
    let (e1, e2, e3) = (w.people[0], w.people[1], w.people[2]);
    let cases = [
        (one("department_id", department.to_string()), vec![e1]),
        (one("department_id", "NONE".into()), vec![e2, e3]),
        (one("nationality", "EGY".into()), vec![e2]),
        (one("nationality", "NON_SAUDI".into()), vec![e2]),
        (one("nationality", "SAU".into()), vec![e1, e3]),
        (one("nationality", "SAU,EGY".into()), vec![e1, e2, e3]),
        (one("payment", "BANK_TRANSFER".into()), vec![e1]),
        (one("payment", "NO_BANK_ACCOUNT".into()), vec![e2]),
        (one("payment", "CASH".into()), vec![e3]),
        (one("payment", "CASH,NO_BANK_ACCOUNT".into()), vec![e2, e3]),
    ];
    for (text, people) in cases {
        let found = summary(&w, run, text.clone()).await;
        let sum = |page: &PayslipPage| -> (i64, i64, i64) {
            let of = page
                .items
                .iter()
                .filter(|s| people.contains(&s.employee_id));
            of.fold((0, 0, 0), |(n, gross, net), slip| {
                (
                    n + 1,
                    gross + slip.gross_amount.halalas(),
                    net + slip.net_amount.halalas(),
                )
            })
        };
        let got = |included: i64, totals: &payroll::columns::RunGroupTotals| {
            (included, totals.gross.halalas(), totals.net.halalas())
        };
        assert_eq!(
            got(found.counts.included, &found.totals),
            sum(&page),
            "{text:?}"
        );
        let previous = found.previous.as_ref().unwrap();
        assert_eq!(previous.run_id, january);
        assert_eq!(
            got(previous.included, &previous.totals),
            sum(&before),
            "{text:?}"
        );
        let change = found.change.as_ref().unwrap();
        assert_eq!(
            change.net.halalas(),
            sum(&page).2 - sum(&before).2,
            "{text:?}"
        );
        let items: i64 = found
            .by_item
            .iter()
            .filter(|item| item.kind == LineKind::Earning)
            .map(|item| item.amount.halalas())
            .sum();
        assert_eq!(items, sum(&page).1, "{text:?}");
    }
    // Two filters hold together, and nobody is a whole answer too.
    let both = RunPeopleText {
        payment: Some("CASH".into()),
        ..one("nationality", "EGY".into())
    };
    let nobody = summary(&w, run, both).await;
    assert_eq!(
        (nobody.counts.included, nobody.totals.net.halalas()),
        (0, 0)
    );
    assert!(nobody.by_item.is_empty());
    w.db.drop_database().await;
}

/// T-0280 S5: the bank is a name and a code for who reads every employee file, and never a number.
#[tokio::test]
async fn the_bank_is_told_without_the_number_and_only_to_who_reads_the_employee_file() {
    let w = filled().await;
    let group = w.default_group().await;
    let run = w.open(group, "2027-01").await;
    w.calculate(run).await;
    let asked = || PayslipListing {
        with_bank: true,
        ..Default::default()
    };
    let page = list_as(&w, &w.hr, run, asked()).await;
    let bank = page.employees[0].bank.unwrap().unwrap();
    assert_eq!(
        (bank.code, bank.name_ar, bank.name_en),
        ("80", Some("مصرف الراجحي"), "Al Rajhi Bank")
    );
    assert_eq!(
        page.employees[1].bank,
        Some(None),
        "asked, and there is none"
    );
    let text = serde_json::to_string(&page).unwrap();
    for hidden in [IBAN, "7519", "***", NATIONAL_ID, "\"identity\""] {
        assert!(!text.contains(hidden), "{hidden}");
    }
    assert!(
        openings(&w).await.is_empty(),
        "no number was opened for him"
    );

    let has_bank = |page: &PayslipPage| serde_json::to_string(page).unwrap().contains("\"bank\"");
    assert!(has_bank(&page));
    assert!(!has_bank(&list(&w, &w.hr, run).await), "nobody asked");
    for role in GroupRole::ALL {
        let who = group_member(&w, group, role).await;
        assert!(
            !has_bank(&list_as(&w, &who, run, asked()).await),
            "{role:?}"
        );
    }
    take(&w, "people.employee.read").await;
    assert!(!has_bank(&list_as(&w, &w.hr, run, asked()).await));
    w.db.drop_database().await;
}

/// q1009-2: the table and the summary of an old month call its lines what its payslips call them.
#[tokio::test]
async fn an_old_month_keeps_its_words_in_the_table_and_the_summary() {
    let w = world().await;
    let run = w.open(w.default_group().await, "2027-01").await;
    let run = locked(&w, run).await.id;
    let basic = async || {
        let table = columns(&w, &w.hr, run).await.columns;
        let summary = summary(&w, run, RunPeopleText::default()).await.by_item;
        let name = |items: Vec<payroll::columns::RunColumn>| {
            let item = items.into_iter().find(|item| item.code == "BASIC").unwrap();
            (item.name_ar, item.name_en)
        };
        let (table, summary) = (name(table), name(summary));
        assert_eq!(table, summary);
        table
    };
    let now = basic().await;
    assert_eq!(now.1, "Basic Salary");
    forget_what_s10_keeps(&w, run).await;
    let old = basic().await;
    assert_eq!(old, ("الراتب الأساسي".to_owned(), "Basic salary".to_owned()));
    w.db.drop_database().await;
}

/// A payslip that was stored with the words before S3q (`words` 2) stays as it is and keeps the old names of the items renamed
/// then, in the table and in the summary; the names of S3c are its own already. With `words` 3 only ADD_READY_KPI keeps its old one (ML-1066).
#[tokio::test]
async fn a_month_stored_before_the_items_were_renamed_keeps_their_old_names() {
    let w = world().await;
    let run = w.open(w.default_group().await, "2027-01").await;
    let addition = |code: &str| RunEntryInput {
        employee_id: w.people[0],
        kind: EntryKind::Addition,
        code: Some(code.to_owned()),
        name_ar: None,
        name_en: None,
        amount: Some(Money::from_halalas(10_000)),
        overtime_minutes: None,
        note: Some("synthetic".to_owned()),
        idempotency_key: None,
        consent_on: None,
        days: None,
        reason: None,
        payment_way: None,
    };
    for code in ["ADD_READY_EID", "ADD_READY_KPI"] {
        let entry = addition(code);
        payroll::runs::add_entry(&w.module, &caller(&w.hr), &meta(), run, &entry)
            .await
            .unwrap();
    }
    let run = locked(&w, run).await.id;
    let names = async || {
        let table = columns(&w, &w.hr, run).await.columns;
        let summary = summary(&w, run, RunPeopleText::default()).await.by_item;
        let of = |items: &[payroll::columns::RunColumn], code: &str| {
            let item = items.iter().find(|item| item.code == code).unwrap();
            (item.name_ar.clone(), item.name_en.clone())
        };
        ["ADD_READY_EID", "ADD_READY_KPI", "BASIC"].map(|code| {
            assert_eq!(of(&table, code), of(&summary, code));
            of(&table, code)
        })
    };
    let [now, kpi, basic] = names().await;
    assert_eq!(now.0, "بدل العيد");
    assert_eq!(kpi.0, "حوافز مؤشرات قياس الأداء الرئيسية (KPIs)");
    let old_kpi = ("مكافأة مؤشرات الأداء".to_owned(), "KPI bonus".to_owned());
    let before = list(&w, &w.hr, run).await;
    let stored_before =
        "UPDATE payroll_payslips SET facts = jsonb_set(facts, '{words}', '3') WHERE run_id = $1";
    change_payslips(&w, run, stored_before).await;
    let then = names().await;
    assert_eq!(then, [now, old_kpi.clone(), basic.clone()]);
    let stored_before =
        "UPDATE payroll_payslips SET facts = jsonb_set(facts, '{words}', '2') WHERE run_id = $1";
    change_payslips(&w, run, stored_before).await;
    let [then, kpi, still] = names().await;
    assert_eq!(kpi, old_kpi);
    assert_eq!(then, ("مكافأة العيد".to_owned(), "Eid bonus".to_owned()));
    assert_eq!(still, basic);
    let after = list(&w, &w.hr, run).await;
    for (slip, same) in after.items.iter().zip(&before.items) {
        assert_eq!((slip.facts.words, same.facts.words), (2, 4));
        assert_eq!(
            (&slip.lines, slip.net_amount),
            (&same.lines, same.net_amount)
        );
    }
    w.db.drop_database().await;
}

/// (employee, the group he came from) of everybody with the sign.
async fn moved(w: &World, who: &Principal, run: Uuid) -> Vec<(Uuid, PayslipMovedFrom)> {
    let people = list_as(w, who, run, PayslipListing::default()).await;
    let signs = people.employees.into_iter();
    signs
        .filter_map(|one| Some((one.employee_id, one.moved_from_group?)))
        .collect()
}

async fn place(w: &World, group: Uuid, person: Uuid, month: &str) {
    let input = payroll::pay_groups::PayGroupMemberInput {
        employee_id: person,
        from_month: month.into(),
        expected_pay_group_id: None,
    };
    payroll::pay_groups::place(&w.module, &caller(&w.hr), &meta(), group, &input)
        .await
        .unwrap();
}

/// T-0280 S5: who was moved into the group carries the group of his last payslip, until the new one has paid him; a manager of the
/// new group alone learns that he was moved, not from where.
#[tokio::test]
async fn who_was_moved_says_from_which_group_to_who_may_see_it() {
    let w = world().await;
    let default = w.default_group().await;
    let to = group_world::group(&w, "Synthetic Moved").await;
    let january = w.open(default, "2027-01").await;
    locked(&w, january).await;
    place(&w, to, w.people[1], "2027-02").await;
    let both = member(&w, DefaultRole::Manager).await;
    join_group(&w, to, &both, GroupRole::RunViewer).await;
    join_group(&w, default, &both, GroupRole::RunViewer).await;
    let only_new = group_member(&w, to, GroupRole::RunViewer).await;

    let february = w.open(to, "2027-02").await;
    w.calculate(february).await;
    for who in [&w.hr, &both] {
        let signs = moved(&w, who, february).await;
        assert_eq!(signs.len(), 1);
        assert_eq!((signs[0].0, signs[0].1.id), (w.people[1], Some(default)));
        assert!(signs[0].1.name_ar.is_some());
    }
    let hidden = vec![(w.people[1], PayslipMovedFrom::default())];
    assert_eq!(moved(&w, &only_new, february).await, hidden);

    // The group he left says nothing, nor does the month after his first one in the new group.
    assert!(moved(&w, &w.hr, january).await.is_empty());
    locked(&w, february).await;
    let march = w.open(to, "2027-03").await;
    w.calculate(march).await;
    assert!(moved(&w, &w.hr, march).await.is_empty());
    w.db.drop_database().await;
}

/// Who changed his legal entity comes from the group that paid him last, whatever the placements of the old one say.
#[tokio::test]
async fn a_change_of_legal_entity_names_the_group_that_paid_him_last() {
    let w = world().await;
    let default = w.default_group().await;
    let (never_placed, placed) = (w.people[0], w.people[1]);
    let old = group_world::group(&w, "Synthetic Old").await;
    place(&w, old, placed, "2027-01").await;
    for group in [default, old] {
        let january = w.open(group, "2027-01").await;
        locked(&w, january).await;
    }
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let second: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en, mhrsd_office_code, mhrsd_sequence) \
         VALUES ($1, 'منشأة ثانية', 'Synthetic Second', '1', '54321') RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    for person in [never_placed, placed] {
        sqlx::query("UPDATE employees SET legal_entity_id = $2 WHERE id = $1")
            .bind(person)
            .bind(second)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    let groups = payroll::pay_groups::list(&w.module, &caller(&w.hr), Some(second))
        .await
        .unwrap();
    let second_default = groups.items[0].id;

    let february = w.open(second_default, "2027-02").await;
    w.calculate(february).await;
    let from = |signs: Vec<(Uuid, PayslipMovedFrom)>| {
        let mut signs: Vec<_> = signs
            .into_iter()
            .map(|(who, from)| (who, from.id))
            .collect();
        signs.sort_unstable();
        signs
    };
    let mut expected = vec![(never_placed, Some(default)), (placed, Some(old))];
    expected.sort_unstable();
    assert_eq!(from(moved(&w, &w.hr, february).await), expected);
    locked(&w, february).await;

    // Then placed: the default group of the new legal entity paid him in between, not the one of his last placement.
    let input = payroll::pay_groups::PayGroupInput {
        legal_entity_id: second,
        name_ar: "Synthetic New".into(),
        name_en: None,
    };
    let new = payroll::pay_groups::create(&w.module, &caller(&w.owner), &meta(), &input)
        .await
        .unwrap()
        .id;
    place(&w, new, placed, "2027-03").await;
    let march = w.open(new, "2027-03").await;
    w.calculate(march).await;
    let signs = from(moved(&w, &w.hr, march).await);
    assert_eq!(signs, [(placed, Some(second_default))]);
    w.db.drop_database().await;
}

/// No payslip before, no sign: in the first month here nobody knows who paid him until then.
#[tokio::test]
async fn the_first_month_in_the_system_has_no_sign() {
    let w = world().await;
    let to = group_world::group(&w, "Synthetic First").await;
    place(&w, to, w.people[1], "2027-01").await;
    let january = w.open(to, "2027-01").await;
    w.calculate(january).await;
    assert!(moved(&w, &w.hr, january).await.is_empty());
    w.db.drop_database().await;
}

/// T-0280 S5: the lock empties the refused rows of the last file and keeps what it did, asked for directly or through the
/// queue, where the worker does it with its own database role.
#[tokio::test]
async fn the_lock_empties_the_refused_rows_of_the_last_file() {
    rows_are_emptied_by(false).await;
    rows_are_emptied_by(true).await;
}

async fn rows_are_emptied_by(the_queue: bool) {
    let w = world().await;
    let run = w.open(w.default_group().await, "2027-01").await;
    w.calculate(run).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_run_entry_files (tenant_id, run_id, saved_by_membership_id, saved, already_saved, refused, \
           refused_rows) VALUES ($1, $2, $3, 4, 2, 1, \
           '[{\"row\": 3, \"employee_code\": \"E9\", \"problems\": [{\"field\": \"row\", \"code\": \"X\"}]}]')",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(run)
    .bind(w.hr.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    if the_queue {
        payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
            .await
            .unwrap();
        approve(&w, run).await;
        let operation = queued(&w, RunAction::Lock, run).await;
        assert_eq!(
            operation.status,
            OperationStatus::Succeeded,
            "{operation:?}"
        );
    } else {
        locked(&w, run).await;
    }
    let now = w.run(run).await;
    assert_eq!(now.status, RunStatus::Locked);
    let file = now.last_entry_file.unwrap();
    assert_eq!((file.saved, file.already_saved, file.refused), (4, 2, 1));
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows: serde_json::Value =
        sqlx::query_scalar("SELECT refused_rows FROM payroll_run_entry_files WHERE run_id = $1")
            .bind(run)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(rows, serde_json::json!([]));
    w.db.drop_database().await;
}
