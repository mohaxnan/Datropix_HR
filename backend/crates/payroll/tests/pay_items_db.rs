//! The pay items of the company (T-0280 S2, migration 0129): the list, adding, changing, switching off, deleting; what a
//! change does to open and to locked runs; rights, audit and tenant isolation. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod group_world;

use PayItemKind::{Addition, Allowance, Deduction};
use access::DefaultRole;
use group_world::{World, caller, forbidden, group, locked, member, meta, refused, world};
use kernel::{AppError, CivilDate, ErrorCode, Money};
use payroll::company_names::DeductionBasis;
use payroll::components::{PayComponent, PayComponentInput};
use payroll::item_settings::{self, PayItemSetting, PayItemSettingInput};
use payroll::pay_items::{
    self, PayItem, PayItemInput, PayItemKind, PayItemPatch, PayItemSection, PayItemSource,
};
use payroll::runs::{EntryKind, RunEntry, RunEntryInput};
use payroll::salary::{EmployeeSalaryChangeInput, SalaryAllowanceInput};
use people::contracts::{self, ContractInput, ContractType};
use uuid::Uuid;

fn new_item(kind: PayItemKind, name_ar: &str) -> PayItemInput {
    PayItemInput {
        kind,
        name_ar: name_ar.into(),
        name_en: None,
        description: None,
        legal_basis: (kind == Deduction).then_some(DeductionBasis::WrittenConsent),
        legal_basis_note: None,
    }
}

async fn create(w: &World, input: &PayItemInput) -> Result<PayItem, AppError> {
    pay_items::create(&w.module, &caller(&w.hr), &meta(), input).await
}

async fn items(w: &World, kind: PayItemKind) -> Vec<PayItem> {
    pay_items::list(&w.module, &caller(&w.hr), Some(kind), None)
        .await
        .unwrap()
        .items
}

async fn read(w: &World, kind: PayItemKind, code: &str) -> PayItem {
    let found = items(w, kind).await;
    found.into_iter().find(|item| item.code == code).unwrap()
}

/// A change of the item as it stands now.
async fn change(w: &World, item: &PayItem, patch: PayItemPatch) -> Result<PayItem, AppError> {
    let now = read(w, item.kind, &item.code).await;
    let patch = PayItemPatch {
        expected_version: now.version,
        ..patch
    };
    pay_items::update(
        &w.module,
        &caller(&w.hr),
        &meta(),
        item.kind,
        &item.code,
        &patch,
    )
    .await
}

fn off(stopped: bool) -> PayItemPatch {
    PayItemPatch {
        stopped: Some(stopped),
        ..Default::default()
    }
}

fn rename(name_ar: &str) -> PayItemPatch {
    PayItemPatch {
        name_ar: Some(name_ar.into()),
        ..Default::default()
    }
}

async fn delete(w: &World, item: &PayItem) -> Result<(), AppError> {
    let by = caller(&w.hr);
    pay_items::delete(&w.module, &by, &meta(), item.kind, &item.code, item.version).await
}

async fn give(w: &World, who: Uuid, name_ar: &str, amount: i64) -> Result<PayComponent, AppError> {
    let input = PayComponentInput {
        code: None,
        name_ar: name_ar.into(),
        name_en: None,
        amount: Money::from_halalas(amount),
        effective_from: CivilDate::from_ymd(2027, 1, 1).unwrap(),
        effective_to: None,
    };
    payroll::components::create(&w.module, &caller(&w.hr), &meta(), who, &input).await
}

async fn enter(
    w: &World,
    run: Uuid,
    kind: EntryKind,
    code: Option<&str>,
    name_ar: Option<&str>,
) -> Result<RunEntry, AppError> {
    let input = RunEntryInput {
        employee_id: w.people[0],
        kind,
        code: code.map(str::to_owned),
        name_ar: name_ar.map(str::to_owned),
        name_en: None,
        amount: Some(Money::from_halalas(10_000)),
        overtime_minutes: None,
        days: None,
        note: None,
        idempotency_key: None,
        consent_on: None,
        reason: None,
        payment_way: None,
    };
    payroll::runs::add_entry(&w.module, &caller(&w.hr), &meta(), run, &input).await
}

/// The names the payslip of the first employee shows for `code`.
async fn printed(w: &World, run: Uuid, code: &str) -> Vec<String> {
    let slip = payroll::payslips::get(&w.module, &caller(&w.hr), run, w.people[0])
        .await
        .unwrap();
    slip.component_names
        .into_iter()
        .filter(|name| name.code == code)
        .map(|name| name.name_ar)
        .collect()
}

#[tokio::test]
async fn a_new_company_finds_the_contract_and_the_ready_items() {
    let w = world().await;
    let found: Vec<_> = items(&w, Allowance)
        .await
        .into_iter()
        .map(|item| (item.code, item.source, item.section, item.version))
        .collect();
    let (contract, ready) = (PayItemSource::Contract, PayItemSource::Ready);
    let (fixed, remaining) = (PayItemSection::Fixed, PayItemSection::Remaining);
    assert_eq!(
        found,
        [
            ("BASIC".to_owned(), contract, fixed, 0),
            ("TRANSPORT".to_owned(), ready, fixed, 0),
            ("HOUSING".to_owned(), contract, fixed, 0),
            ("COMMISSION_ALLOWANCE".to_owned(), ready, fixed, 0),
            ("OTHER".to_owned(), contract, remaining, 0),
            ("PAY_READY_REMOTE_WORK".to_owned(), ready, remaining, 0),
            ("PAY_READY_MOBILE".to_owned(), ready, remaining, 0),
            ("PAY_READY_FOOD".to_owned(), ready, remaining, 0),
            ("PAY_READY_EDUCATION".to_owned(), ready, remaining, 0),
            ("PAY_READY_COST_OF_LIVING".to_owned(), ready, remaining, 0),
        ]
    );
    for (kind, count) in [(Addition, 15), (Deduction, 8)] {
        let found = items(&w, kind).await;
        assert_eq!(found.len(), count);
        assert!(
            found
                .iter()
                .all(|i| i.source == ready && i.stopped_at.is_none())
        );
    }
    // The ready allowance takes its code when somebody gets it, also when it is written with another spelling.
    assert_eq!(
        give(&w, w.people[0], "بدل نقل", 1_000).await.unwrap().code,
        "TRANSPORT"
    );
    // Commission is off until the company switches it on; the others are on, with a description of ours.
    for item in items(&w, Allowance).await {
        let off = item.code == "COMMISSION_ALLOWANCE";
        assert_eq!(item.stopped_at.is_some(), off, "{}", item.code);
        let described = item.code != "BASIC";
        assert_eq!(item.ready_description_ar.is_some(), described);
        assert_eq!(item.ready_description_en.is_some(), described);
        assert_eq!(item.description, None);
    }
    refused(
        give(&w, w.people[0], "العمولة", 1_000).await,
        ErrorCode::ValidationFailed,
        "name_ar",
        "NAME_STOPPED",
    );
    w.commission_on().await;
    assert_eq!(
        give(&w, w.people[0], "العمولة", 1_000).await.unwrap().code,
        "COMMISSION_ALLOWANCE"
    );
    let basic = read(&w, Allowance, "BASIC").await;
    refused(
        change(&w, &basic, off(true)).await,
        ErrorCode::Conflict,
        "code",
        "CONTRACT_ITEM",
    );
    refused(
        delete(&w, &basic).await,
        ErrorCode::Conflict,
        "code",
        "CONTRACT_ITEM",
    );
    w.db.drop_database().await;
}

/// The first use of a ready allowance stores its own names, not the spelling that was sent: later nobody can correct them
/// (q1007-2). Through the employee's pay and through a salary change.
#[tokio::test]
async fn the_first_use_of_a_ready_allowance_keeps_its_names() {
    let w = world().await;
    let who = w.people[0];
    w.commission_on().await;
    let input = PayComponentInput {
        code: None,
        name_ar: "العمولة".into(),
        name_en: Some("Sales money".into()),
        amount: Money::from_halalas(1_000),
        effective_from: CivilDate::from_ymd(2027, 1, 1).unwrap(),
        effective_to: None,
    };
    let given =
        payroll::components::create(&w.module, &caller(&w.hr), &meta(), w.people[1], &input)
            .await
            .unwrap();
    assert_eq!(
        (given.name_ar.as_str(), given.name_en.as_str()),
        ("عمولة", "Commission")
    );
    let on = CivilDate::from_ymd(2027, 1, 1).unwrap();
    let by = caller(&w.hr);
    let pay = payroll::salary::salary_on(&w.module, &by, who, Some(on))
        .await
        .unwrap();
    let food = EmployeeSalaryChangeInput {
        effective_from: on,
        basic_salary: pay.basic_salary,
        housing_allowance: pay.housing_allowance,
        other_allowances: pay.other_allowances,
        allowances: vec![SalaryAllowanceInput {
            name_ar: Some("بدل طعام".into()),
            name_en: Some("Lunch".into()),
            amount: Money::from_halalas(2_000),
            ..Default::default()
        }],
        reason: "synthetic".into(),
        expected_version: pay.version,
        keep_later_changes: false,
        check: None,
        kind: None,
        past_not_paid: None,
    };
    payroll::salary::change(&w.module, &by, &meta(), who, &food)
        .await
        .unwrap();
    for (code, ar, en) in [
        ("COMMISSION_ALLOWANCE", "عمولة", "Commission"),
        ("PAY_READY_FOOD", "بدل الطعام", "Food allowance"),
    ] {
        let item = read(&w, Allowance, code).await;
        assert_eq!(
            (item.name_ar.as_str(), item.name_en.as_deref()),
            (ar, Some(en))
        );
        assert_eq!((item.use_count, item.source), (1, PayItemSource::Ready));
    }
    w.db.drop_database().await;
}

/// s3w-7: who types the name transport had in earlier releases means the same allowance, also when somebody has it already.
#[tokio::test]
async fn the_older_name_of_transport_makes_no_second_allowance() {
    let w = world().await;
    for (who, name) in [(0, "بدل النقل"), (1, "بدل نقل"), (2, "بدل المواصلات")]
    {
        let given = give(&w, w.people[who], name, 1_000).await.unwrap();
        assert_eq!(
            (
                given.code.as_str(),
                given.name_ar.as_str(),
                given.name_en.as_str()
            ),
            ("TRANSPORT", "بدل مواصلات", "Transportation")
        );
    }
    refused(
        create(&w, &new_item(Allowance, "بدل النقل")).await,
        ErrorCode::Conflict,
        "name_ar",
        "NAME_TAKEN",
    );
    w.db.drop_database().await;
}

/// s3w-10: the company describes housing; nothing else of it changes here, another company does not see it, and no run has to
/// be calculated again.
#[tokio::test]
async fn housing_has_a_description_of_the_company() {
    let w = world().await;
    let group = w.default_group().await;
    let run = w.open(group, "2027-01").await;
    let before = w.calculate(run).await;
    let housing = read(&w, Allowance, "HOUSING").await;
    let words = |text: &str| PayItemPatch {
        // What a page sends that saves every field.
        name_ar: Some(housing.name_ar.clone()),
        name_en: housing.name_en.clone(),
        description: Some(text.into()),
        stopped: Some(false),
        ..Default::default()
    };
    let now = change(&w, &housing, words(" وصف تجريبي ")).await.unwrap();
    assert_eq!(
        (now.description.as_deref(), now.version),
        (Some("وصف تجريبي"), 1)
    );
    assert_eq!(read(&w, Allowance, "HOUSING").await, now);
    let by = caller(&w.hr);
    let stale = words("آخر");
    refused(
        pay_items::update(&w.module, &by, &meta(), Allowance, "HOUSING", &stale).await,
        ErrorCode::Conflict,
        "expected_version",
        "STALE_VERSION",
    );
    refused(
        change(&w, &now, rename("سكن")).await,
        ErrorCode::Conflict,
        "code",
        "CONTRACT_ITEM",
    );
    let after = w.run(run).await;
    assert!(!after.needs_recalculation);
    assert_eq!(after.net_total, before.net_total);

    let other = access::testing::tenant_with_roles(
        w.db.migrator(),
        w.db.app_user(),
        &group_world::REGISTRY,
    )
    .await;
    let mut tx = w.db.app_user().begin_tenant(&other).await.unwrap();
    let seen: i64 = sqlx::query_scalar("SELECT count(description) FROM payroll_item_settings")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(seen, 0);
    let moved = sqlx::query("UPDATE payroll_item_settings SET description = 'x'")
        .execute(&mut *tx)
        .await
        .unwrap();
    assert_eq!(moved.rows_affected(), 0);
    drop(tx);
    let gone = change(&w, &now, words("")).await.unwrap();
    assert_eq!((gone.description, gone.version), (None, 2));
    w.db.drop_database().await;
}

#[tokio::test]
async fn an_item_exists_before_its_first_entry_and_the_entry_finds_it() {
    let w = world().await;
    let run = {
        let group = w.default_group().await;
        w.open(group, "2027-01").await
    };
    for (kind, entry) in [
        (Addition, EntryKind::Addition),
        (Deduction, EntryKind::Deduction),
    ] {
        let input = PayItemInput {
            name_en: Some("Synthetic item".into()),
            description: Some("  وصف  ".into()),
            ..new_item(kind, "بند تجريبي")
        };
        let made = create(&w, &input).await.unwrap();
        assert_eq!(
            (made.use_count, made.description.as_deref(), made.source),
            (0, Some("وصف"), PayItemSource::Company)
        );
        // Typed in another spelling, it is the same item.
        let typed = enter(&w, run, entry, None, Some("بَند  تجريبي"))
            .await
            .unwrap();
        assert_eq!(typed.code, made.code);
        let now = read(&w, kind, &made.code).await;
        assert_eq!(
            (now.use_count, now.last_month.as_deref()),
            (1, Some("2027-01"))
        );
        assert_eq!(now.open_runs.len(), 1);
        assert_eq!(
            (now.open_runs[0].run_id, now.open_runs[0].employee_count),
            (run, 1)
        );
        refused(
            create(&w, &new_item(kind, "بند تجريبي")).await,
            ErrorCode::Conflict,
            "name_ar",
            "NAME_TAKEN",
        );
    }
    let made = create(&w, &new_item(Allowance, "بدل الجوال"))
        .await
        .unwrap();
    assert_eq!(
        give(&w, w.people[1], "بدل جوال", 5_000).await.unwrap().code,
        made.code
    );
    let now = read(&w, Allowance, &made.code).await;
    assert_eq!(
        (now.use_count, now.employee_count, now.open_runs.len()),
        (1, Some(1), 1)
    );
    // With and without the article it is one allowance; so is the ready one.
    for taken in ["بدل جوال", "بدل نقل"] {
        refused(
            create(&w, &new_item(Allowance, taken)).await,
            ErrorCode::Conflict,
            "name_ar",
            "NAME_TAKEN",
        );
    }
    w.db.drop_database().await;
}

#[tokio::test]
async fn what_a_new_item_must_say() {
    let w = world().await;
    let bad = ErrorCode::ValidationFailed;
    let basis = |basis| PayItemInput {
        legal_basis: basis,
        ..new_item(Deduction, "خصم تجريبي")
    };
    refused(
        create(&w, &basis(None)).await,
        bad,
        "legal_basis",
        "REQUIRED",
    );
    let on_allowance = PayItemInput {
        legal_basis: Some(DeductionBasis::CourtOrder),
        ..new_item(Allowance, "بدل تجريبي")
    };
    refused(
        create(&w, &on_allowance).await,
        bad,
        "legal_basis",
        "NOT_ALLOWED",
    );
    for kind in [Allowance, Addition, Deduction] {
        refused(
            create(&w, &new_item(kind, " ")).await,
            bad,
            "name_ar",
            "REQUIRED",
        );
        refused(
            create(&w, &new_item(kind, "تأخير")).await,
            bad,
            "name_ar",
            "RESERVED_NAME",
        );
        refused(
            create(&w, &new_item(kind, &"ب".repeat(101))).await,
            bad,
            "name_ar",
            "TOO_LONG",
        );
        let long = PayItemInput {
            description: Some("و".repeat(501)),
            ..new_item(kind, "بند")
        };
        refused(create(&w, &long).await, bad, "description", "TOO_LONG");
    }
    refused(
        create(&w, &new_item(Addition, "مكافأة")).await,
        ErrorCode::Conflict,
        "name_ar",
        "LISTED_NAME",
    );
    // The basis of a deduction can be changed, a ready type has none to state and no name to change.
    let made = create(&w, &basis(Some(DeductionBasis::CourtOrder)))
        .await
        .unwrap();
    let patch = PayItemPatch {
        legal_basis: Some(DeductionBasis::SavingsFund),
        ..Default::default()
    };
    let after = change(&w, &made, patch.clone()).await.unwrap();
    assert_eq!(after.legal_basis, Some(DeductionBasis::SavingsFund));
    let fine = read(&w, Deduction, "TRAFFIC_FINE").await;
    refused(
        change(&w, &fine, patch).await,
        bad,
        "legal_basis",
        "NOT_ALLOWED",
    );
    refused(
        change(&w, &fine, rename("اسم")).await,
        bad,
        "name_ar",
        "NOT_ALLOWED",
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn an_item_with_an_amount_in_an_open_run_is_not_switched_off() {
    let w = world().await;
    let group = w.default_group().await;
    let run = w.open(group, "2027-01").await;
    let own = create(&w, &new_item(Addition, "حافز الفرع")).await.unwrap();
    enter(&w, run, EntryKind::Addition, Some(&own.code), None)
        .await
        .unwrap();
    enter(&w, run, EntryKind::Addition, Some("BONUS"), None)
        .await
        .unwrap();
    let phone = give(&w, w.people[0], "بدل الجوال", 5_000).await.unwrap();
    let bonus = read(&w, Addition, "BONUS").await;
    let phone = read(&w, Allowance, &phone.code).await;
    let used = [&own, &bonus, &phone];
    for item in used {
        let error = change(&w, item, off(true)).await.unwrap_err();
        let said: Vec<_> = error
            .details
            .iter()
            .map(|d| (d.field.clone(), d.code.clone()))
            .collect();
        assert_eq!(
            said,
            [
                ("stopped".to_owned(), "IN_OPEN_RUN".to_owned()),
                (format!("open_run:{run}"), "2027-01".to_owned()),
            ]
        );
    }
    // Locked: they can go off, and the payslips stay as they are.
    let before = locked(&w, run).await;
    let slip = async || {
        payroll::payslips::get(&w.module, &caller(&w.hr), run, w.people[0])
            .await
            .unwrap()
    };
    let paid = slip().await;
    for item in used {
        assert!(
            change(&w, item, off(true))
                .await
                .unwrap()
                .stopped_at
                .is_some()
        );
    }
    assert_eq!(slip().await, paid);
    assert_eq!(w.run(run).await, before);

    // Off: no new entry by code or by name, no offer, nobody else gets the allowance, by either way.
    let next = w.open(group, "2027-02").await;
    let bad = ErrorCode::ValidationFailed;
    refused(
        enter(&w, next, EntryKind::Addition, Some("BONUS"), None).await,
        bad,
        "code",
        "NAME_STOPPED",
    );
    refused(
        enter(&w, next, EntryKind::Addition, None, Some("مكافأة")).await,
        bad,
        "code",
        "NAME_STOPPED",
    );
    refused(
        enter(&w, next, EntryKind::Addition, Some(&own.code), None).await,
        bad,
        "code",
        "NAME_STOPPED",
    );
    let offered =
        payroll::entry_names::suggest(&w.module, &caller(&w.hr), EntryKind::Addition, None, None)
            .await
            .unwrap();
    assert!(
        offered
            .items
            .iter()
            .all(|name| name.code != "BONUS" && name.code != own.code)
    );
    refused(
        give(&w, w.people[1], "بدل جوال", 5_000).await,
        bad,
        "name_ar",
        "NAME_STOPPED",
    );
    let on = CivilDate::from_ymd(2027, 2, 1).unwrap();
    let by = caller(&w.hr);
    let pay = payroll::salary::salary_on(&w.module, &by, w.people[1], Some(on))
        .await
        .unwrap();
    let raise = EmployeeSalaryChangeInput {
        effective_from: on,
        basic_salary: pay.basic_salary,
        housing_allowance: pay.housing_allowance,
        other_allowances: pay.other_allowances,
        allowances: vec![SalaryAllowanceInput {
            name_ar: Some("بدل جوال".into()),
            amount: Money::from_halalas(5_000),
            ..Default::default()
        }],
        reason: "synthetic".into(),
        expected_version: pay.version,
        keep_later_changes: false,
        check: None,
        kind: None,
        past_not_paid: None,
    };
    let answer = payroll::salary::change(&w.module, &by, &meta(), w.people[1], &raise).await;
    refused(answer, bad, "allowances[0].name_ar", "NAME_STOPPED");

    // Who has the allowance keeps it: the next month pays it.
    w.calculate(next).await;
    let slip = payroll::payslips::get(&w.module, &by, next, w.people[0])
        .await
        .unwrap();
    let line = slip
        .lines
        .iter()
        .find(|line| line.code == phone.code)
        .unwrap();
    assert_eq!(line.amount, 5_000);
    // On again, all three.
    for item in used {
        assert_eq!(change(&w, item, off(false)).await.unwrap().stopped_at, None);
    }
    enter(&w, next, EntryKind::Addition, Some("BONUS"), None)
        .await
        .unwrap();
    give(&w, w.people[1], "بدل جوال", 5_000).await.unwrap();
    w.db.drop_database().await;
}

/// s3w-6: both names of a ready allowance stay; its description and its switch do not. A name a company gave it earlier stays.
#[tokio::test]
async fn a_ready_allowance_keeps_its_names() {
    let w = world().await;
    let code = "COMMISSION_ALLOWANCE";
    let item = read(&w, Allowance, code).await;
    let english = PayItemPatch {
        name_en: Some("Sales pay".into()),
        ..Default::default()
    };
    let none = PayItemPatch {
        name_en: Some(String::new()),
        ..Default::default()
    };
    for patch in [rename("عمولة المبيعات"), english, none] {
        refused(
            change(&w, &item, patch).await,
            ErrorCode::ValidationFailed,
            "name_ar",
            "NOT_ALLOWED",
        );
    }
    // What a page sends that saves every field.
    let same = PayItemPatch {
        name_ar: Some(item.name_ar.clone()),
        name_en: item.name_en.clone(),
        description: Some("شرح".into()),
        ..Default::default()
    };
    let now = change(&w, &item, same).await.unwrap();
    assert_eq!(
        (&now.name_ar, &now.name_en, now.description.as_deref()),
        (&item.name_ar, &item.name_en, Some("شرح"))
    );

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE payroll_allowances SET name_ar = 'عمولة شهرية', name_en = NULL WHERE code = $1",
    )
    .bind(code)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let older = read(&w, Allowance, code).await;
    let off = change(&w, &older, off(true)).await.unwrap();
    assert_eq!((off.name_ar.as_str(), off.name_en), ("عمولة شهرية", None));
    assert!(off.stopped_at.is_some());
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_rename_reaches_open_runs_and_never_a_locked_one() {
    let w = world().await;
    let group = w.default_group().await;
    let phone = give(&w, w.people[0], "بدل الجوال", 5_000).await.unwrap();
    let item = read(&w, Allowance, &phone.code).await;
    let january = w.open(group, "2027-01").await;
    locked(&w, january).await;
    let february = w.open(group, "2027-02").await;
    let before = w.calculate(february).await;
    assert_eq!(printed(&w, january, &phone.code).await, ["بدل الجوال"]);

    change(&w, &item, rename("بدل اتصالات")).await.unwrap();
    let marked = w.run(february).await;
    assert!(marked.needs_recalculation);
    let after = w.calculate(february).await;
    assert_eq!(
        (after.gross_total, after.net_total),
        (before.gross_total, before.net_total)
    );
    assert_eq!(printed(&w, february, &phone.code).await, ["بدل اتصالات"]);
    assert_eq!(printed(&w, january, &phone.code).await, ["بدل الجوال"]);
    // The employee's salary shows the new name; so do the columns of the open run, and those of the locked one stay.
    let pay = payroll::components::employee_pay(&w.module, &caller(&w.hr), w.people[0])
        .await
        .unwrap();
    assert_eq!(pay.components[0].name_ar, "بدل اتصالات");
    for (run, name) in [(january, "بدل الجوال"), (february, "بدل اتصالات")] {
        let table = payroll::columns::run_columns(&w.module, &caller(&w.hr), run)
            .await
            .unwrap();
        let column = table.columns.iter().find(|c| c.code == phone.code).unwrap();
        assert_eq!(column.name_ar, name);
    }
    // The old name is free again, for another allowance with a code of its own.
    let other = create(&w, &new_item(Allowance, "بدل الجوال"))
        .await
        .unwrap();
    assert_ne!(other.code, phone.code);
    refused(
        change(&w, &other, rename("بدل الاتصالات")).await,
        ErrorCode::Conflict,
        "name_ar",
        "NAME_TAKEN",
    );
    w.db.drop_database().await;
}

/// B1 of the review of #990, with a code: an allowance is never paid under the name of another one.
#[tokio::test]
async fn a_sent_code_with_the_name_of_another_allowance_is_refused() {
    let w = world().await;
    let send = async |code: &str, name_ar: &str| {
        let input = PayComponentInput {
            code: Some(code.into()),
            name_ar: name_ar.into(),
            name_en: None,
            amount: Money::from_halalas(5_000),
            effective_from: CivilDate::from_ymd(2027, 1, 1).unwrap(),
            effective_to: None,
        };
        let by = caller(&w.hr);
        payroll::components::create(&w.module, &by, &meta(), w.people[1], &input).await
    };
    let mobile = give(&w, w.people[0], "بدل الجوال", 5_000).await.unwrap();
    let other = |answer| refused(answer, ErrorCode::Conflict, "code", "CODE_HAS_OTHER_NAME");
    other(send(&mobile.code, "بدل طعام").await);
    // Also a ready allowance that nobody has yet.
    other(send("COMMISSION_ALLOWANCE", "بدل طعام").await);
    assert_eq!(read(&w, Allowance, &mobile.code).await.use_count, 1);
    // Its own name, in any spelling, is fine. A code the company has no allowance for is given to nothing.
    let made = send(&mobile.code, "بدل جوال").await.unwrap();
    assert_eq!(
        (made.code, made.name_ar),
        (mobile.code, "بدل الجوال".into())
    );
    for code in ["FOOD", "PAY_0123456789ABCDEF"] {
        let answer = send(code, "بدل طعام").await;
        refused(answer, ErrorCode::ValidationFailed, "code", "UNKNOWN_CODE");
    }
    w.db.drop_database().await;
}

/// B1 of the review of #990, without a code: the older name of a renamed item, still on the first employee's row, is a new
/// allowance for the next one, on the page of allowances and in a salary change.
#[tokio::test]
async fn the_older_name_of_a_renamed_allowance_makes_a_new_one() {
    let w = world().await;
    let phone = give(&w, w.people[0], "بدل الجوال", 5_000).await.unwrap();
    let item = read(&w, Allowance, &phone.code).await;
    change(&w, &item, rename("بدل السيارة")).await.unwrap();

    let on = CivilDate::from_ymd(2027, 1, 1).unwrap();
    let by = caller(&w.hr);
    let read_pay = async || {
        payroll::salary::salary_on(&w.module, &by, w.people[1], Some(on))
            .await
            .unwrap()
    };
    let pay = read_pay().await;
    let raise = EmployeeSalaryChangeInput {
        effective_from: on,
        basic_salary: pay.basic_salary,
        housing_allowance: pay.housing_allowance,
        other_allowances: pay.other_allowances,
        allowances: vec![SalaryAllowanceInput {
            name_ar: Some("بدل الجوال".into()),
            amount: Money::from_halalas(7_000),
            ..Default::default()
        }],
        reason: "synthetic".into(),
        expected_version: pay.version,
        keep_later_changes: false,
        check: None,
        kind: None,
        past_not_paid: None,
    };
    payroll::salary::change(&w.module, &by, &meta(), w.people[1], &raise)
        .await
        .unwrap();
    let made = read_pay().await.allowances.remove(0);
    assert_eq!(made.name_ar, "بدل الجوال");
    assert_ne!(made.code, phone.code);
    let again = give(&w, w.people[0], "بدل الجوال", 1_000).await.unwrap();
    assert_eq!((again.code, again.name_ar), (made.code, made.name_ar));
    let car = read(&w, Allowance, &phone.code).await;
    assert_eq!((car.name_ar.as_str(), car.use_count), ("بدل السيارة", 1));
    w.db.drop_database().await;
}

#[tokio::test]
async fn only_an_unused_item_is_deleted() {
    let w = world().await;
    let run = {
        let group = w.default_group().await;
        w.open(group, "2027-01").await
    };
    let conflict = ErrorCode::Conflict;
    for (kind, entry) in [
        (Addition, EntryKind::Addition),
        (Deduction, EntryKind::Deduction),
    ] {
        let (free, used) = (
            create(&w, &new_item(kind, "بند أول")).await.unwrap(),
            create(&w, &new_item(kind, "بند ثان")).await.unwrap(),
        );
        enter(&w, run, entry, Some(&used.code), None).await.unwrap();
        refused(delete(&w, &used).await, conflict, "code", "ITEM_USED");
        delete(&w, &free).await.unwrap();
        assert_eq!(
            delete(&w, &free).await.unwrap_err().code,
            ErrorCode::NotFound
        );
        // The database says the same without the service.
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let error = sqlx::query("DELETE FROM payroll_entry_names WHERE code = $1")
            .bind(&used.code)
            .execute(&mut *tx)
            .await
            .unwrap_err();
        assert_eq!(
            error.as_database_error().unwrap().code().as_deref(),
            Some("23503")
        );
    }
    for code in ["TRANSPORT", "COMMISSION_ALLOWANCE"] {
        let item = read(&w, Allowance, code).await;
        refused(delete(&w, &item).await, conflict, "code", "READY_ITEM");
    }
    let free = create(&w, &new_item(Allowance, "بدل سكن إضافي"))
        .await
        .unwrap();
    delete(&w, &free).await.unwrap();
    // The database says the same without the service.
    let outdoor = give(&w, w.people[1], "بدل طبيعة عمل", 5_000).await.unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let error = sqlx::query("DELETE FROM payroll_allowances WHERE code = $1")
        .bind(&outdoor.code)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(
        error.as_database_error().unwrap().code().as_deref(),
        Some("23503")
    );
    drop(tx);
    // Used: also when the employee's row is gone and only a payslip still has it.
    let phone = give(&w, w.people[0], "بدل الجوال", 5_000).await.unwrap();
    let item = read(&w, Allowance, &phone.code).await;
    assert_eq!(
        why(delete(&w, &item).await),
        ["code ITEM_USED", "employee_count 1", "instead SWITCH_OFF"]
    );
    w.calculate(run).await;
    payroll::components::delete(&w.module, &caller(&w.hr), &meta(), phone.id)
        .await
        .unwrap();
    let used = ["code ITEM_USED", "employee_count 1", "run_count 1"];
    assert_eq!(why(delete(&w, &item).await)[..3], used);
    // Switched off already: nothing is offered instead.
    let item = change(&w, &item, off(true)).await.unwrap();
    assert_eq!(why(delete(&w, &item).await), used);
    w.db.drop_database().await;
}

/// Every detail of a refusal, `field code`.
#[track_caller]
fn why<T: std::fmt::Debug>(answer: Result<T, AppError>) -> Vec<String> {
    let details = answer.unwrap_err().details.into_iter();
    details.map(|d| format!("{} {}", d.field, d.code)).collect()
}

async fn restore(w: &World, kind: PayItemKind, code: &str) -> Result<PayItem, AppError> {
    pay_items::restore(&w.module, &caller(&w.hr), &meta(), kind, code).await
}

/// The codes of the ready items the company took off its list.
async fn removed(w: &World, kind: Option<PayItemKind>) -> Vec<String> {
    let list = pay_items::list(&w.module, &caller(&w.hr), kind, None).await;
    let removed = list.unwrap().removed_items.into_iter();
    removed.map(|item| item.code).collect()
}

async fn set(
    w: &World,
    item: (PayItemKind, &str),
    scope: Option<Uuid>,
    input: &PayItemSettingInput,
) -> Result<PayItemSetting, AppError> {
    item_settings::set(&w.module, &caller(&w.hr), &meta(), item, scope, input).await
}

/// T-0280 S3q: a ready item nobody used leaves the list, is refused like one that is off, and comes back switched on.
#[tokio::test]
async fn a_ready_item_nobody_used_leaves_the_list_and_comes_back() {
    let w = world().await;
    let conflict = ErrorCode::Conflict;
    let a = group(&w, "مجموعة أ").await;
    // A pay group that had switched it on, and a description of the company.
    let on = PayItemSettingInput {
        enabled: Some(Some(true)),
        ..Default::default()
    };
    set(&w, (Addition, "BONUS"), Some(a), &on).await.unwrap();
    let words = PayItemPatch {
        description: Some("وصف تجريبي".into()),
        ..Default::default()
    };
    let bonus = read(&w, Addition, "BONUS").await;
    let bonus = change(&w, &bonus, words).await.unwrap();
    delete(&w, &bonus).await.unwrap();
    let mobile = read(&w, Allowance, "PAY_READY_MOBILE").await;
    delete(&w, &mobile).await.unwrap();

    assert_eq!(removed(&w, None).await, ["PAY_READY_MOBILE", "BONUS"]);
    assert_eq!(removed(&w, Some(Addition)).await, ["BONUS"]);
    assert!(items(&w, Addition).await.iter().all(|i| i.code != "BONUS"));
    assert_eq!(
        delete(&w, &bonus).await.unwrap_err().code,
        ErrorCode::NotFound
    );
    // Nobody gets it, in the group neither.
    let by = caller(&w.hr);
    let offered =
        payroll::entry_names::suggest(&w.module, &by, EntryKind::Addition, None, Some(a)).await;
    assert!(offered.unwrap().items.iter().all(|i| i.code != "BONUS"));
    refused(
        give(&w, w.people[0], "بدل هاتف", 1_000).await,
        ErrorCode::ValidationFailed,
        "name_ar",
        "NAME_STOPPED",
    );
    // Its name makes no second item; the answer says which one to put back.
    for (kind, name, code) in [
        (Addition, bonus.name_ar.as_str(), "BONUS"),
        (Allowance, "بدل الهاتف", "PAY_READY_MOBILE"),
    ] {
        let wanted = [
            "name_ar LISTED_NAME".to_owned(),
            format!("removed_item {code}"),
        ];
        assert_eq!(why(create(&w, &new_item(kind, name)).await), wanted);
    }
    let own = create(&w, &new_item(Allowance, "بدل تجريبي"))
        .await
        .unwrap();
    assert_eq!(
        why(change(&w, &own, rename("بدل الهاتف")).await)[0],
        "name_ar LISTED_NAME"
    );

    let back = restore(&w, Addition, "BONUS").await.unwrap();
    assert!(back.stopped_at.is_none());
    assert_eq!(back.description.as_deref(), Some("وصف تجريبي"));
    for (kind, code) in [(Addition, "BONUS"), (Allowance, "TRANSPORT")] {
        let answer = restore(&w, kind, code).await;
        assert_eq!(answer.unwrap_err().code, ErrorCode::NotFound);
    }
    assert_eq!(removed(&w, None).await, ["PAY_READY_MOBILE"]);
    // Used in an open run: it stays.
    let run = w.open(w.default_group().await, "2027-01").await;
    enter(&w, run, EntryKind::Addition, Some("BONUS"), None)
        .await
        .unwrap();
    let wanted = [
        "code ITEM_USED",
        "employee_count 1",
        "run_count 1",
        "instead SWITCH_OFF",
    ];
    assert_eq!(why(delete(&w, &back).await), wanted);

    // The formula of another item names it.
    let food = read(&w, Allowance, "PAY_READY_FOOD").await;
    let parts = serde_json::json!([{"type": "ITEM", "code": "PAY_READY_FOOD"},
        {"type": "OPERATOR", "name": "PLUS"}, {"type": "NUMBER", "value": "0"}]);
    let formula = PayItemSettingInput {
        calculation: Some(pay_items::PayItemCalculation::Formula),
        formula: Some(serde_json::from_value(parts).unwrap()),
        ..on
    };
    set(&w, (Allowance, "TRANSPORT"), None, &formula)
        .await
        .unwrap();
    refused(delete(&w, &food).await, conflict, "code", "IN_FORMULA");

    // Another company still has both.
    let b = world().await;
    assert!(removed(&b, None).await.is_empty());
    b.db.drop_database().await;
    w.db.drop_database().await;
}

/// T-0280 S3q: nothing fills the expense claim yet: on, it stays on; off, it can be switched on. Business trips are paid since T-0270,
/// flight tickets since T-0297, and both are switched like any other item.
#[tokio::test]
async fn an_item_nothing_fills_yet_is_locked_while_it_is_on() {
    let w = world().await;
    let (conflict, by) = (ErrorCode::Conflict, caller(&w.hr));
    let a = group(&w, "مجموعة أ").await;
    let not_filled = Some(pay_items::SwitchLock::NotFilled);
    let code = "ADD_READY_EXPENSE_CLAIM";
    let item = read(&w, Addition, code).await;
    assert_eq!(item.switch_lock, not_filled);
    let answer = change(&w, &item, off(true)).await;
    refused(answer, conflict, "stopped", "SWITCH_LOCKED");
    refused(delete(&w, &item).await, conflict, "code", "SWITCH_LOCKED");
    for scope in [None, Some(a)] {
        let now = item_settings::get(&w.module, &by, Addition, code, scope)
            .await
            .unwrap();
        assert!(now.enabled && !now.may_switch);
        assert_eq!(now.switch_lock, not_filled);
        let input = PayItemSettingInput {
            expected_version: now.version,
            enabled: Some(Some(false)),
            ..Default::default()
        };
        let answer = set(&w, (Addition, code), scope, &input).await;
        refused(answer, conflict, "stopped", "SWITCH_LOCKED");
    }
    for free in [
        "BONUS",
        "ADD_READY_BUSINESS_TRIP",
        "ADD_READY_FLIGHT_TICKET",
    ] {
        assert_eq!(read(&w, Addition, free).await.switch_lock, None);
    }
    let trips = read(&w, Addition, "ADD_READY_BUSINESS_TRIP").await;
    let trips = change(&w, &trips, off(true)).await.unwrap();
    assert!(trips.stopped_at.is_some());
    change(&w, &trips, off(false)).await.unwrap();
    // Switched off before the lock was there.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_ready_entry_types (tenant_id, kind, code, stopped_at) \
         VALUES ($1, 'ADDITION', 'ADD_READY_EXPENSE_CLAIM', now())",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let item = read(&w, Addition, "ADD_READY_EXPENSE_CLAIM").await;
    assert_eq!(item.switch_lock, None);
    let on = change(&w, &item, off(false)).await.unwrap();
    assert_eq!((on.stopped_at, on.switch_lock), (None, not_filled));
    w.db.drop_database().await;
}

/// The salary of `who` from `on` with this housing.
async fn with_housing(w: &World, who: Uuid, on: CivilDate, housing: i64) -> Result<(), AppError> {
    let by = caller(&w.hr);
    let pay = payroll::salary::salary_on(&w.module, &by, who, Some(on))
        .await
        .unwrap();
    let input = EmployeeSalaryChangeInput {
        effective_from: on,
        basic_salary: pay.basic_salary,
        housing_allowance: Money::from_halalas(housing),
        other_allowances: pay.other_allowances,
        allowances: Vec::new(),
        reason: "synthetic".into(),
        expected_version: pay.version,
        keep_later_changes: false,
        check: None,
        kind: None,
        past_not_paid: None,
    };
    payroll::salary::change(&w.module, &by, &meta(), who, &input)
        .await
        .map(|_| ())
}

/// The release before puts a removed item back by switching it on and does not know the mark. Switched off here later, it is off and
/// stays in the list (q0162h-2).
#[tokio::test]
async fn an_item_the_release_before_put_back_is_switched_off_and_not_removed() {
    let w = world().await;
    for (kind, code, switched_on) in [
        (
            Allowance,
            "PAY_READY_MOBILE",
            "UPDATE payroll_allowances SET stopped_at = NULL WHERE tenant_id = $1 AND code = $2",
        ),
        (
            Addition,
            "BONUS",
            "UPDATE payroll_ready_entry_types SET stopped_at = NULL WHERE tenant_id = $1 AND code = $2",
        ),
    ] {
        delete(&w, &read(&w, kind, code).await).await.unwrap();
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        sqlx::query(switched_on)
            .bind(w.tenant.tenant_id.as_uuid())
            .bind(code)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let item = read(&w, kind, code).await;
        assert!(item.stopped_at.is_none());
        change(&w, &item, off(true)).await.unwrap();
        assert!(read(&w, kind, code).await.stopped_at.is_some());
        assert!(removed(&w, None).await.is_empty());
    }
    w.db.drop_database().await;
}

/// An open-ended contract from June 2026, or one with an end.
fn contract_with(housing: i64, end_date: Option<CivilDate>) -> ContractInput {
    ContractInput {
        contract_type: match end_date {
            Some(_) => ContractType::Fixed,
            None => ContractType::Indefinite,
        },
        start_date: CivilDate::from_ymd(2026, 6, 1).unwrap(),
        end_date,
        probation_end_date: None,
        weekly_hours: 48,
        basic_salary: Money::from_halalas(500_000),
        housing_allowance: Money::from_halalas(housing),
        other_allowances: Money::ZERO,
        employment_kind: None,
        work_days_per_week: None,
        eos_applies: None,
    }
}

/// T-0280 S3q: housing is switched off only while nobody has it in a contract, now or planned, and then no contract gets it: not by
/// the form, not by a salary change, not beside the service.
#[tokio::test]
async fn housing_is_switched_off_only_while_no_contract_has_it() {
    let w = world().await;
    let (conflict, by) = (ErrorCode::Conflict, caller(&w.hr));
    let housing = read(&w, Allowance, "HOUSING").await;
    // Later than any day this test runs on.
    let later = CivilDate::from_ymd(2090, 1, 1).unwrap();
    let first = CivilDate::from_ymd(2026, 1, 1).unwrap();
    with_housing(&w, w.people[0], first, 100_000).await.unwrap();
    with_housing(&w, w.people[1], later, 50_000).await.unwrap();
    let why_not = ["stopped IN_CONTRACTS", "employee_count 2"];
    assert_eq!(why(change(&w, &housing, off(true)).await), why_not);
    let state = item_settings::get(&w.module, &by, Allowance, "HOUSING", None)
        .await
        .unwrap();
    assert!(state.may_switch && state.enabled);
    let input = PayItemSettingInput {
        expected_version: state.version,
        enabled: Some(Some(false)),
        ..Default::default()
    };
    let company = (Allowance, "HOUSING");
    assert_eq!(why(set(&w, company, None, &input).await), why_not);

    // Nobody has it any more: one gets none from the same day on, the other left.
    with_housing(&w, w.people[0], first, 0).await.unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET status = 'INACTIVE', end_date = DATE '2026-01-31' WHERE tenant_id = $1 AND id = $2")
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(w.people[1])
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let now = set(&w, company, None, &input).await.unwrap();
    assert!(!now.enabled && now.may_switch);
    let item = read(&w, Allowance, "HOUSING").await;
    assert!(item.stopped_at.is_some());
    // What else is set about it leaves the switch alone.
    let described = PayItemPatch {
        description: Some("وصف".into()),
        ..Default::default()
    };
    let item = change(&w, &item, described).await.unwrap();
    assert!(item.stopped_at.is_some());
    let fixed = PayItemSettingInput {
        expected_version: item.version,
        calculation: Some(pay_items::PayItemCalculation::FixedAmount),
        ..input
    };
    assert!(!set(&w, company, None, &fixed).await.unwrap().enabled);

    let ctx = people::Ctx {
        database: w.db.app_user(),
        caller: &by,
        keyring: None,
    };
    let contract = |housing: i64| contract_with(housing, None);
    let who = w.people[2];
    let item_off = |answer: Result<(), AppError>| {
        refused(answer, conflict, "housing_allowance", "ITEM_OFF");
    };
    item_off(with_housing(&w, who, first, 1).await);
    let created = contracts::create(&ctx, &meta(), who, &contract(1)).await;
    item_off(created.map(|_| ()));
    let made = contracts::create(&ctx, &meta(), who, &contract(0))
        .await
        .unwrap();
    let updated = contracts::update(&ctx, &meta(), who, made.id, &contract(1)).await;
    item_off(updated.map(|_| ()));
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let beside =
        sqlx::query("UPDATE contracts SET housing_allowance = 1 WHERE tenant_id = $1 AND id = $2")
            .bind(w.tenant.tenant_id.as_uuid())
            .bind(made.id)
            .execute(&mut *tx)
            .await
            .unwrap_err();
    let beside = beside.into_database_error().unwrap();
    assert_eq!(beside.constraint(), Some("contracts_housing_item_on"));
    drop(tx);

    let item = read(&w, Allowance, "HOUSING").await;
    let item = change(&w, &item, off(false)).await.unwrap();
    assert!(item.stopped_at.is_none());
    let updated = contracts::update(&ctx, &meta(), who, made.id, &contract(1)).await;
    assert_eq!(updated.unwrap().housing_allowance.halalas(), 1);
    w.db.drop_database().await;
}

/// A contract with housing that is being written is counted: whoever switches housing off waits for it.
#[tokio::test]
async fn a_contract_and_the_switch_of_housing_at_the_same_moment() {
    let w = world().await;
    let housing = read(&w, Allowance, "HOUSING").await;
    let mut writing = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE contracts SET housing_allowance = 1 WHERE tenant_id = $1 AND employee_id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.people[0])
    .execute(&mut *writing)
    .await
    .unwrap();
    let commit = async {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        writing.commit().await.unwrap();
    };
    let both = async { tokio::join!(change(&w, &housing, off(true)), commit) };
    let limit = std::time::Duration::from_secs(20);
    let (answer, ()) = tokio::time::timeout(limit, both).await.unwrap();
    assert_eq!(why(answer), ["stopped IN_CONTRACTS", "employee_count 1"]);
    w.db.drop_database().await;
}

/// A contract is being saved (its person is held), a run is being calculated (the run is held and the payslip needs the person) and
/// housing is switched off: nobody waits in a circle (q0162h-1).
#[tokio::test]
async fn a_contract_a_calculation_and_the_switch_of_housing_never_wait_in_a_circle() {
    let w = world().await;
    let housing = read(&w, Allowance, "HOUSING").await;
    let run = w.open(w.default_group().await, "2027-01").await;
    let (tenant, who) = (*w.tenant.tenant_id.as_uuid(), w.people[0]);
    let pause = || tokio::time::sleep(std::time::Duration::from_millis(500));

    let mut calculating = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("SELECT id FROM payroll_runs WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(tenant)
        .bind(run)
        .execute(&mut *calculating)
        .await
        .unwrap();
    let mut saving = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("SELECT id FROM employees WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(tenant)
        .bind(who)
        .execute(&mut *saving)
        .await
        .unwrap();
    // The switch waits for the run by now.
    let calculation = async {
        pause().await;
        // What the foreign key of a payslip does.
        sqlx::query("SELECT id FROM employees WHERE tenant_id = $1 AND id = $2 FOR KEY SHARE")
            .bind(tenant)
            .bind(who)
            .execute(&mut *calculating)
            .await
            .unwrap();
        calculating.commit().await.unwrap();
    };
    let contract = async {
        pause().await;
        pause().await;
        sqlx::query(
            "UPDATE contracts SET housing_allowance = 1 WHERE tenant_id = $1 AND employee_id = $2",
        )
        .bind(tenant)
        .bind(who)
        .execute(&mut *saving)
        .await
        .unwrap();
        saving.commit().await.unwrap();
    };
    let all = async { tokio::join!(change(&w, &housing, off(true)), calculation, contract) };
    let limit = std::time::Duration::from_secs(20);
    let (answer, (), ()) = tokio::time::timeout(limit, all).await.unwrap();
    assert_eq!(why(answer), ["stopped IN_CONTRACTS", "employee_count 1"]);
    w.db.drop_database().await;
}

/// The two services at once: one of them wins, the other says why not.
#[tokio::test]
async fn a_contract_is_saved_while_housing_is_switched_off() {
    let w = world().await;
    let by = caller(&w.hr);
    let ctx = people::Ctx {
        database: w.db.app_user(),
        caller: &by,
        keyring: None,
    };
    let who = w.people[0];
    let made = contracts::create(&ctx, &meta(), who, &contract_with(0, None))
        .await
        .unwrap();
    let housing = read(&w, Allowance, "HOUSING").await;
    let (none, one) = (contract_with(0, None), contract_with(1, None));
    let m = meta();
    for _ in 0..5 {
        let (saved, switched) = tokio::join!(
            contracts::update(&ctx, &m, who, made.id, &one),
            change(&w, &housing, off(true)),
        );
        match (saved, switched) {
            (Ok(_), refused) => assert_eq!(why(refused)[0], "stopped IN_CONTRACTS"),
            (Err(error), Ok(_)) => {
                assert_eq!(why::<()>(Err(error)), ["housing_allowance ITEM_OFF"])
            }
            (Err(error), Err(other)) => panic!("{error:?} {other:?}"),
        }
        contracts::update(&ctx, &meta(), who, made.id, &none)
            .await
            .unwrap();
        change(&w, &housing, off(false)).await.unwrap();
    }
    w.db.drop_database().await;
}

/// The same with a salary change, which takes other locks first than a contract does (q1088-6).
#[tokio::test]
async fn a_salary_change_is_saved_while_housing_is_switched_off() {
    let w = world().await;
    let housing = read(&w, Allowance, "HOUSING").await;
    let (who, first) = (w.people[0], CivilDate::from_ymd(2026, 1, 1).unwrap());
    let limit = std::time::Duration::from_secs(20);
    for _ in 0..3 {
        let both = async {
            tokio::join!(
                with_housing(&w, who, first, 1),
                change(&w, &housing, off(true))
            )
        };
        match tokio::time::timeout(limit, both).await.unwrap() {
            (Ok(()), refused) => {
                assert_eq!(why(refused)[0], "stopped IN_CONTRACTS");
                // Only a saved change is taken back: without one it would be refused as NO_CHANGE.
                with_housing(&w, who, first, 0).await.unwrap();
            }
            (Err(error), Ok(_)) => {
                assert_eq!(why::<()>(Err(error)), ["housing_allowance ITEM_OFF"])
            }
            (Err(error), Err(other)) => panic!("{error:?} {other:?}"),
        }
        change(&w, &housing, off(false)).await.unwrap();
    }
    w.db.drop_database().await;
}

/// q1088-3: a contract that ended has a salary change with housing after its end, which nobody is paid, so housing can be switched
/// off. Made longer up to that change, the contract would bring it into force: refused, however the amounts are sent back.
#[tokio::test]
async fn an_ended_contract_made_longer_brings_no_planned_housing_back() {
    let w = world().await;
    let by = caller(&w.hr);
    let ctx = people::Ctx {
        database: w.db.app_user(),
        caller: &by,
        keyring: None,
    };
    let who = w.people[0];
    let day = |month, day| CivilDate::from_ymd(2026, month, day).unwrap();
    let made = contracts::create(&ctx, &meta(), who, &contract_with(0, None))
        .await
        .unwrap();
    with_housing(&w, who, day(9, 1), 1).await.unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE contracts SET contract_type = 'FIXED', end_date = DATE '2026-07-31' WHERE tenant_id = $1 AND id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(made.id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let housing = read(&w, Allowance, "HOUSING").await;
    change(&w, &housing, off(true)).await.unwrap();

    let until =
        async |end| contracts::update(&ctx, &meta(), who, made.id, &contract_with(0, end)).await;
    for later in [None, CivilDate::from_ymd(2090, 1, 1)] {
        let answer = until(later).await;
        refused(answer, ErrorCode::Conflict, "housing_allowance", "ITEM_OFF");
    }
    // An end before the change brings nothing back.
    until(Some(day(8, 31))).await.unwrap();
    change(&w, &housing, off(false)).await.unwrap();
    until(None).await.unwrap();
    w.db.drop_database().await;
}

/// While housing is off, nothing old brings it back: an ended contract is not made longer with it, a person who left stays away on
/// his old file, and the new file he gets gets none (q0162h-3).
#[tokio::test]
async fn an_ended_contract_and_a_person_who_left_bring_no_housing_back() {
    let w = world().await;
    let by = caller(&w.hr);
    let ctx = people::Ctx {
        database: w.db.app_user(),
        caller: &by,
        keyring: None,
    };
    let ended = CivilDate::from_ymd(2026, 7, 31).unwrap();
    let (who, left) = (w.people[0], w.people[1]);
    let old = contracts::create(&ctx, &meta(), who, &contract_with(1, Some(ended)))
        .await
        .unwrap();
    let his = contracts::create(&ctx, &meta(), left, &contract_with(1, None))
        .await
        .unwrap();
    let leaves = |on| people::employees::DeactivateInput {
        end_date: on,
        reason: None,
    };
    let away = async |on| {
        let follows = people::service_dates::NothingFollows;
        people::employees::deactivate(&ctx, &meta(), left, &leaves(on), &follows).await
    };
    away(ended).await.unwrap();
    let housing = read(&w, Allowance, "HOUSING").await;
    change(&w, &housing, off(true)).await.unwrap();

    let conflict = ErrorCode::Conflict;
    for later in [None, CivilDate::from_ymd(2090, 1, 1)] {
        let longer = contracts::update(&ctx, &meta(), who, old.id, &contract_with(1, later)).await;
        refused(longer, conflict, "housing_allowance", "ITEM_OFF");
    }
    // His old file is corrected as before, and his end is never moved: who comes back gets a file of his own.
    contracts::update(&ctx, &meta(), left, his.id, &contract_with(2, None))
        .await
        .unwrap();
    let again = away(CivilDate::from_ymd(2090, 1, 1).unwrap()).await;
    refused(again, conflict, "status", "ALREADY_INACTIVE");
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let back: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, family_name_en, \
         nationality, gender, hire_date, legal_entity_id) SELECT tenant_id, 'E2-2', first_name_ar, family_name_ar, \
         first_name_en, family_name_en, nationality, gender, DATE '2026-09-01', legal_entity_id \
         FROM employees WHERE tenant_id = $1 AND id = $2 RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(left)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let new = contracts::create(&ctx, &meta(), back, &contract_with(1, None)).await;
    refused(new, conflict, "housing_allowance", "ITEM_OFF");
    w.db.drop_database().await;
}

#[tokio::test]
async fn two_people_rights_audit_and_another_company() {
    let w = world().await;
    let input = PayItemInput {
        legal_basis_note: Some("ملاحظة داخلية".into()),
        ..new_item(Deduction, "خصم تجريبي")
    };
    let made = create(&w, &input).await.unwrap();
    let by = caller(&w.hr);
    let patch = PayItemPatch {
        expected_version: made.version,
        name_ar: Some("خصم معدل".into()),
        description: Some("وصف".into()),
        legal_basis_note: Some("ملاحظة أخرى".into()),
        ..Default::default()
    };
    let update = async |kind, code: &str, patch: &PayItemPatch| {
        pay_items::update(&w.module, &by, &meta(), kind, code, patch).await
    };
    let after = update(Deduction, &made.code, &patch).await.unwrap();
    assert!(after.version > made.version);
    let stale = |answer| {
        refused(
            answer,
            ErrorCode::Conflict,
            "expected_version",
            "STALE_VERSION",
        )
    };
    stale(update(Deduction, &made.code, &patch).await);
    // A ready item that nobody changed has version 0, and two people cannot both change that.
    update(Deduction, "TRAFFIC_FINE", &off(true)).await.unwrap();
    stale(update(Deduction, "TRAFFIC_FINE", &off(false)).await);
    let described = PayItemPatch {
        description: Some("شرح".into()),
        ..Default::default()
    };
    update(Allowance, "TRANSPORT", &described).await.unwrap();
    stale(update(Allowance, "TRANSPORT", &off(true)).await);

    // The audit has the old and the new value, and never HR's note.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows: Vec<(String, serde_json::Value)> = sqlx::query_as(
        "SELECT action, jsonb_build_object('before', before_data, 'after', after_data) FROM audit_events \
         WHERE action LIKE 'payroll.pay_item.%' ORDER BY occurred_at",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    drop(tx);
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[1].0, "payroll.pay_item.update");
    assert_eq!(rows[1].1["before"]["name_ar"], "خصم تجريبي");
    assert_eq!(rows[1].1["after"]["name_ar"], "خصم معدل");
    assert_eq!(rows[1].1["after"]["legal_basis_note_changed"], true);
    assert!(
        rows.iter()
            .all(|(_, row)| !row.to_string().contains("ملاحظة"))
    );

    // An HR officer reads, without the note, and changes nothing; an employee reads nothing.
    let officer = member(&w, DefaultRole::HrOfficer).await;
    let page = pay_items::list(&w.module, &caller(&officer), None, None)
        .await
        .unwrap();
    assert!(!page.may_change);
    let seen = page
        .items
        .iter()
        .find(|item| item.code == made.code)
        .unwrap();
    assert_eq!(
        (seen.legal_basis, seen.legal_basis_note.as_ref()),
        (made.legal_basis, None)
    );
    let officer = caller(&officer);
    forbidden(
        pay_items::create(&w.module, &officer, &meta(), &new_item(Addition, "بند")).await,
        "create",
    );
    let answer =
        pay_items::update(&w.module, &officer, &meta(), Deduction, &made.code, &patch).await;
    forbidden(answer, "update");
    let answer = pay_items::delete(
        &w.module,
        &officer,
        &meta(),
        Deduction,
        &made.code,
        after.version,
    )
    .await;
    forbidden(answer, "delete");
    let employee = member(&w, DefaultRole::Employee).await;
    forbidden(
        pay_items::list(&w.module, &caller(&employee), None, None).await,
        "list",
    );

    // Every default role, for the three calls the api's permission matrix leaves to this test.
    for (role, may) in [
        (DefaultRole::Owner, true),
        (DefaultRole::HrAdmin, true),
        (DefaultRole::HrOfficer, false),
        (DefaultRole::Manager, false),
        (DefaultRole::Employee, false),
    ] {
        let who = member(&w, role).await;
        let who = caller(&who);
        let made =
            pay_items::create(&w.module, &who, &meta(), &new_item(Addition, "بند الدور")).await;
        if may {
            let made = made.unwrap();
            pay_items::delete(&w.module, &who, &meta(), Addition, &made.code, made.version)
                .await
                .unwrap();
            let fine = read(&w, Deduction, "PHONE_BILL").await;
            pay_items::delete(
                &w.module,
                &who,
                &meta(),
                Deduction,
                &fine.code,
                fine.version,
            )
            .await
            .unwrap();
            pay_items::restore(&w.module, &who, &meta(), Deduction, &fine.code)
                .await
                .unwrap();
        } else {
            forbidden(made, "create");
            forbidden(
                pay_items::restore(&w.module, &who, &meta(), Deduction, "PHONE_BILL").await,
                "restore",
            );
            forbidden(
                pay_items::delete(&w.module, &who, &meta(), Addition, "BONUS", 0).await,
                "delete",
            );
        }
    }

    // Another company sees and reaches none of it, and its own ready items are untouched.
    let other = access::testing::tenant_with_roles(
        w.db.migrator(),
        w.db.app_user(),
        &group_world::REGISTRY,
    )
    .await;
    let stranger = access::testing::member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::Owner,
    )
    .await;
    let stranger = caller(&stranger);
    let theirs = pay_items::list(&w.module, &stranger, None, None)
        .await
        .unwrap()
        .items;
    assert!(theirs.iter().all(|i| i.source != PayItemSource::Company
            && i.version == 0
            // As every new company finds it.
            && i.stopped_at.is_some() == (i.code == "COMMISSION_ALLOWANCE")));
    let answer =
        pay_items::update(&w.module, &stranger, &meta(), Deduction, &made.code, &patch).await;
    assert_eq!(answer.unwrap_err().code, ErrorCode::NotFound);
    let answer = pay_items::delete(
        &w.module,
        &stranger,
        &meta(),
        Deduction,
        &made.code,
        after.version,
    )
    .await;
    assert_eq!(answer.unwrap_err().code, ErrorCode::NotFound);
    // What this company took off its list is not theirs to put back (q1088-7).
    let gone = read(&w, Addition, "BONUS").await;
    delete(&w, &gone).await.unwrap();
    assert!(removed(&w, None).await.contains(&"BONUS".to_owned()));
    let answer = pay_items::restore(&w.module, &stranger, &meta(), Addition, "BONUS").await;
    assert_eq!(answer.unwrap_err().code, ErrorCode::NotFound);
    w.db.drop_database().await;
}

/// T-0280 S3l: the other allowances of the contract are described here, and nothing else of them is changed.
#[tokio::test]
async fn the_other_allowances_have_a_description_of_the_company() {
    let w = world().await;
    let other = read(&w, Allowance, "OTHER").await;
    let text = |text: &str| PayItemPatch {
        description: Some(text.into()),
        ..Default::default()
    };
    let now = change(&w, &other, text("synthetic words")).await.unwrap();
    assert_eq!(now.description.as_deref(), Some("synthetic words"));
    assert_eq!(now.version, 1);
    assert_eq!(read(&w, Allowance, "HOUSING").await.description, None);
    let conflict = ErrorCode::Conflict;
    for patch in [off(true), rename("بدل آخر")] {
        refused(
            change(&w, &other, patch).await,
            conflict,
            "code",
            "CONTRACT_ITEM",
        );
    }
    refused(delete(&w, &now).await, conflict, "code", "CONTRACT_ITEM");
    assert_eq!(
        change(&w, &other, text("")).await.unwrap().description,
        None
    );
    w.db.drop_database().await;
}

/// T-0280 S3l: absence and social insurance are names a company may give a deduction of its own. Nothing is refused and nothing is
/// silent: every answer says that the system takes it too, and the run takes the entry on a line of its own.
#[tokio::test]
async fn a_deduction_with_the_name_of_what_the_system_takes_says_so() {
    let w = world().await;
    let insurance = create(&w, &new_item(Deduction, "تأمينات اجتماعية"))
        .await
        .unwrap();
    assert_eq!(
        insurance.also_taken_by_system.as_deref(),
        Some("GOSI_EMPLOYEE")
    );
    let plain = create(&w, &new_item(Deduction, "بند تجريبي"))
        .await
        .unwrap();
    assert_eq!(plain.also_taken_by_system, None);
    let renamed = change(&w, &plain, rename("الغياب")).await.unwrap();
    assert_eq!(renamed.also_taken_by_system.as_deref(), Some("ABSENCE"));
    let bad = ErrorCode::ValidationFailed;
    for kind in [Allowance, Addition] {
        let answer = create(&w, &new_item(kind, "غياب")).await;
        refused(answer, bad, "name_ar", "RESERVED_NAME");
    }

    let run = w.open(w.default_group().await, "2027-01").await;
    let (deduction, by) = (EntryKind::Deduction, caller(&w.hr));
    let absence = enter(&w, run, deduction, None, Some("الغياب"))
        .await
        .unwrap();
    assert_eq!(absence.code, renamed.code);
    assert_eq!(absence.also_taken_by_system.as_deref(), Some("ABSENCE"));
    // Typed in the run for the first time, in English.
    let other = enter(&w, run, deduction, None, Some("GOSI")).await.unwrap();
    assert_eq!(other.also_taken_by_system.as_deref(), Some("GOSI_EMPLOYEE"));
    let fine = enter(&w, run, deduction, Some("TRAFFIC_FINE"), None)
        .await
        .unwrap();
    assert_eq!(fine.also_taken_by_system, None);
    let listed = payroll::runs::list_entries(&w.module, &by, run)
        .await
        .unwrap();
    assert_eq!(listed.items, [absence, other.clone(), fine]);
    let offered = payroll::entry_names::suggest(&w.module, &by, deduction, Some("غياب"), None)
        .await
        .unwrap();
    assert_eq!(offered.items.len(), 1);
    assert_eq!(
        offered.items[0].also_taken_by_system.as_deref(),
        Some("ABSENCE")
    );
    w.calculate(run).await;
    let slip = payroll::payslips::get(&w.module, &by, run, w.people[0])
        .await
        .unwrap();
    // The printed name is not the one of the system's line.
    for (code, name) in [
        (&renamed.code, "الغياب (يدوي)"),
        (&other.code, "GOSI (يدوي)"),
    ] {
        let line = slip.lines.iter().find(|line| line.code == *code).unwrap();
        assert_eq!((line.amount, line.name_ar.as_deref()), (10_000, Some(name)));
    }
    w.db.drop_database().await;
}

/// T-0280 S3l: the two ready deductions, and a company that has one of its own under the name, with either word for a deduction.
#[tokio::test]
async fn the_ready_deductions_and_an_own_one_of_the_same_name() {
    let w = world().await;
    let conflict = ErrorCode::Conflict;
    for (code, name_ar, name_en, system) in [
        (
            "DED_READY_PENALTY",
            "خصم جزائي",
            "Penalty deduction",
            Some("DISCIPLINARY_DEDUCTION"),
        ),
        (
            "DED_READY_ADJUSTMENT",
            "تعديل استثنائي",
            "Manual adjustment",
            None,
        ),
    ] {
        let item = read(&w, Deduction, code).await;
        assert_eq!(
            (item.name_ar.as_str(), item.name_en.as_deref()),
            (name_ar, Some(name_en))
        );
        assert!(item.ready_description_ar.is_some() && item.ready_description_en.is_some());
        assert_eq!(item.also_taken_by_system.as_deref(), system);
        refused(
            create(&w, &new_item(Deduction, name_ar)).await,
            conflict,
            "name_ar",
            "LISTED_NAME",
        );
    }
    let run = w.open(w.default_group().await, "2027-01").await;
    for name in ["خصم جزائي", "حسم جزائي", "penalty deduction"] {
        let entry = enter(&w, run, EntryKind::Deduction, None, Some(name))
            .await
            .unwrap();
        assert_eq!(entry.code, "DED_READY_PENALTY");
        assert_eq!(
            entry.also_taken_by_system.as_deref(),
            Some("DISCIPLINARY_DEDUCTION")
        );
    }

    // Another company, with its own from before this release and the older word.
    let b = world().await;
    let mut tx = b.db.app_user().begin_tenant(&b.tenant).await.unwrap();
    let own: String = sqlx::query_scalar(
        "INSERT INTO payroll_entry_names (tenant_id, kind, name_ar, match_key) VALUES ($1, 'DEDUCTION', $2, $3) \
         RETURNING code",
    )
    .bind(b.tenant.tenant_id.as_uuid())
    .bind("حسم جزائي")
    .bind(payroll::entry_names::match_key("حسم جزائي"))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let theirs = items(&b, Deduction).await;
    assert_eq!(theirs.len(), 8);
    assert!(theirs.iter().any(|item| item.code == own));
    assert!(theirs.iter().all(|item| item.code != "DED_READY_PENALTY"));
    let run = b.open(b.default_group().await, "2027-01").await;
    for name in ["حسم جزائي", "خصم جزائي"] {
        let entry = enter(&b, run, EntryKind::Deduction, None, Some(name))
            .await
            .unwrap();
        assert_eq!(entry.code, own, "{name}");
    }
    refused(
        create(&b, &new_item(Deduction, "خصم جزائي")).await,
        conflict,
        "name_ar",
        "NAME_TAKEN",
    );
    // q1035-5: their own item may take today's word, and nobody else's may.
    let item = read(&b, Deduction, &own).await;
    let renamed = change(&b, &item, rename("خصم جزائي")).await.unwrap();
    assert_eq!(
        (&renamed.code, renamed.name_ar.as_str()),
        (&own, "خصم جزائي")
    );
    let plain = create(&b, &new_item(Deduction, "بند تجريبي"))
        .await
        .unwrap();
    for name in ["خصم آخر", "أخرى", "تسوية يدوية"] {
        refused(
            change(&b, &plain, rename(name)).await,
            conflict,
            "name_ar",
            "LISTED_NAME",
        );
    }
    b.db.drop_database().await;
    w.db.drop_database().await;
}

/// s3k-1 and s3k-2: the list says how each item stands for a pay group, and whose run stands in the way.
#[tokio::test]
async fn the_list_says_the_state_for_a_pay_group_and_names_the_group_of_a_run() {
    let w = world().await;
    let default = w.default_group().await;
    let a = group_world::group(&w, "مجموعة أ").await;
    let run = w.open(default, "2027-01").await;
    enter(&w, run, EntryKind::Addition, Some("BONUS"), None)
        .await
        .unwrap();
    let fine = read(&w, Deduction, "TRAFFIC_FINE").await;
    change(&w, &fine, off(true)).await.unwrap();
    // What a group states, as the release with the group's switch stores it.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_item_settings (tenant_id, pay_group_id, item_kind, item_code, enabled) \
         VALUES ($1, $2, 'DEDUCTION', 'TRAFFIC_FINE', true), ($1, $2, 'ADDITION', 'BONUS', false)",
    )
    .bind(*w.tenant.tenant_id.as_uuid())
    .bind(a)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let by = caller(&w.hr);
    let of = async |group: Uuid, code: &str| {
        let list = pay_items::list(&w.module, &by, None, Some(group))
            .await
            .unwrap();
        assert!(
            list.items
                .iter()
                .all(|item| item.pay_group_setting.is_some())
        );
        let item = list
            .items
            .into_iter()
            .find(|item| item.code == code)
            .unwrap();
        let state = item.pay_group_setting.unwrap();
        (state.enabled, state.enabled_inherited, state.version)
    };
    assert_eq!(of(a, "TRAFFIC_FINE").await, (true, false, 1));
    assert_eq!(of(a, "BONUS").await, (false, false, 1));
    assert_eq!(of(default, "TRAFFIC_FINE").await, (false, true, 0));
    assert_eq!(of(default, "BONUS").await, (true, true, 0));
    let bonus = read(&w, Addition, "BONUS").await;
    assert!(bonus.pay_group_setting.is_none());
    assert_eq!(
        (bonus.open_runs[0].run_id, bonus.open_runs[0].pay_group_id),
        (run, default)
    );
    assert!(!bonus.open_runs[0].pay_group_name_ar.is_empty());
    let unknown = pay_items::list(&w.module, &by, None, Some(Uuid::now_v7())).await;
    assert_eq!(unknown.unwrap_err().code, ErrorCode::NotFound);
    w.db.drop_database().await;
}
