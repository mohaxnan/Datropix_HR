//! An addition paid in the run or outside it, and the ready additions (T-0280 S3f, migration 0138): what exists stays in the run
//! to the halala, what is paid outside is recorded and in no figure, the two levels, what is refused. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod group_world;

use EntryPaymentWay::{InRun, OutsideRun};
use PayItemKind::{Addition, Allowance, Deduction};
use access::DefaultRole;
use access::testing::{member_with_role, tenant_with_roles};
use group_world::{REGISTRY, World, caller, group, locked, meta, refused, world};
use kernel::{AppError, ErrorCode, Money};
use payroll::columns::RunColumns;
use payroll::entry_names::EntryName;
use payroll::entry_ways::EntryPaymentWay;
use payroll::item_settings::{self, PayItemSetting, PayItemSettingInput, PaymentWay};
use payroll::pay_items::{self, PayItem, PayItemInput, PayItemKind};
use payroll::payslips::Payslip;
use payroll::runs::{EntryKind, RunEntriesInput, RunEntry, RunEntryInput, RunEntryUpdate};
use uuid::Uuid;

const MONTH: &str = "2027-01";
const NOT_ALLOWED: &str = "PAYMENT_WAY_NOT_ALLOWED";

/// States the ways of an addition on the version that stands.
async fn set_ways(
    w: &World,
    code: &str,
    scope: Option<Uuid>,
    way: Option<PaymentWay>,
    default: Option<EntryPaymentWay>,
) -> Result<PayItemSetting, AppError> {
    let by = caller(&w.hr);
    let now = item_settings::get(&w.module, &by, Addition, code, scope)
        .await
        .unwrap();
    let input = PayItemSettingInput {
        expected_version: now.version,
        enabled: Some(scope.is_none().then_some(now.enabled)),
        payment_way: way,
        default_payment_way: default,
        ..Default::default()
    };
    item_settings::set(&w.module, &by, &meta(), (Addition, code), scope, &input).await
}

fn bonus(employee_id: Uuid, amount: i64, way: Option<EntryPaymentWay>) -> RunEntryInput {
    RunEntryInput {
        employee_id,
        kind: EntryKind::Addition,
        code: Some("BONUS".into()),
        name_ar: None,
        name_en: None,
        amount: Some(Money::from_halalas(amount)),
        overtime_minutes: None,
        days: None,
        note: None,
        idempotency_key: None,
        consent_on: None,
        payment_way: way,
        reason: None,
    }
}

async fn add(w: &World, run: Uuid, input: &RunEntryInput) -> Result<RunEntry, AppError> {
    payroll::runs::add_entry(&w.module, &caller(&w.hr), &meta(), run, input).await
}

async fn change(w: &World, entry: &RunEntry, to: RunEntryUpdate) -> Result<RunEntry, AppError> {
    let to = RunEntryUpdate {
        expected_version: entry.version,
        ..to
    };
    let by = caller(&w.hr);
    payroll::runs::update_entry(&w.module, &by, &meta(), entry.run_id, entry.id, &to).await
}

async fn slips(w: &World, run: Uuid) -> Vec<Payslip> {
    let mut slips = Vec::new();
    for person in &w.people {
        let slip = payroll::payslips::get(&w.module, &caller(&w.hr), run, *person).await;
        slips.push(slip.unwrap());
    }
    slips
}

/// Everything of a payslip but its id, which every calculation gives anew.
fn content(slips: &[Payslip]) -> Vec<serde_json::Value> {
    slips
        .iter()
        .map(|slip| {
            let mut slip = serde_json::to_value(slip).unwrap();
            slip.as_object_mut().unwrap().remove("id");
            slip
        })
        .collect()
}

async fn columns(w: &World, run: Uuid) -> RunColumns {
    payroll::columns::run_columns(&w.module, &caller(&w.hr), run)
        .await
        .unwrap()
}

/// A run that was calculated before anybody stated a way is the same after the company chose «outside»: its entries keep their
/// way, it does not ask for a calculation, and a new one gives the same to the halala.
#[tokio::test]
async fn a_run_that_exists_is_unchanged_to_the_halala() {
    let w = world().await;
    let run = w.open(w.default_group().await, MONTH).await;
    for (person, amount) in [(0, 123_457), (1, 99)] {
        let entry = add(&w, run, &bonus(w.people[person], amount, None)).await;
        assert_eq!(entry.unwrap().payment_way, InRun);
    }
    let before = w.calculate(run).await;
    let slips_before = slips(&w, run).await;
    assert!(
        slips_before
            .iter()
            .all(|slip| slip.facts.outside_run.is_empty())
    );

    set_ways(&w, "BONUS", None, Some(PaymentWay::OutsideRun), None)
        .await
        .unwrap();
    assert!(!w.run(run).await.needs_recalculation);
    let after = w.calculate(run).await;
    assert_eq!(content(&slips(&w, run).await), content(&slips_before));
    assert_eq!(
        (after.gross_total, after.net_total, after.deduction_total),
        (before.gross_total, before.net_total, before.deduction_total)
    );
    assert_eq!(
        after.employer_contribution_total,
        before.employer_contribution_total
    );
    let columns = columns(&w, run).await;
    assert!(columns.outside_run.is_empty());
    assert_eq!(columns.outside_run_total.halalas(), 0);
    w.db.drop_database().await;
}

/// What is paid outside is on the record and on the sheet of the month; every figure of the run is the one without it.
#[tokio::test]
async fn an_addition_outside_the_run_is_shown_and_counted_nowhere() {
    let w = world().await;
    let run = w.open(w.default_group().await, MONTH).await;
    let without = w.calculate(run).await;
    let slips_without = slips(&w, run).await;
    let columns_without = columns(&w, run).await;

    set_ways(&w, "BONUS", None, Some(PaymentWay::Both), Some(OutsideRun))
        .await
        .unwrap();
    for (person, amount) in [(0, 50_000), (0, 1), (1, 20_000)] {
        let entry = add(&w, run, &bonus(w.people[person], amount, None)).await;
        assert_eq!(entry.unwrap().payment_way, OutsideRun);
    }
    assert!(w.run(run).await.needs_recalculation);
    let with = w.calculate(run).await;
    assert_eq!(
        (with.gross_total, with.net_total, with.deduction_total),
        (
            without.gross_total,
            without.net_total,
            without.deduction_total
        )
    );
    let now = slips(&w, run).await;
    for (slip, old) in now.iter().zip(&slips_without) {
        assert_eq!(slip.lines, old.lines);
        assert_eq!(
            (slip.gross_amount, slip.net_amount, slip.deduction_amount),
            (old.gross_amount, old.net_amount, old.deduction_amount)
        );
        assert_eq!(slip.social_insurance, old.social_insurance);
        assert_eq!(slip.facts.deduction_limit, old.facts.deduction_limit);
        assert_eq!(slip.facts.employment, old.facts.employment);
    }
    let outside: Vec<Vec<i64>> = now
        .iter()
        .map(|slip| slip.facts.outside_run.iter().map(|o| o.amount).collect())
        .collect();
    assert_eq!(outside, [vec![50_000, 1], vec![20_000], vec![]]);
    assert_eq!(now[0].facts.outside_run[0].name_ar, "مكافأة");

    let sheet = columns(&w, run).await;
    assert_eq!(sheet.columns, columns_without.columns);
    assert_eq!(sheet.totals, columns_without.totals);
    assert_eq!(sheet.outside_run.len(), 1);
    let item = &sheet.outside_run[0];
    assert_eq!(
        (
            item.code.as_str(),
            item.amount.halalas(),
            item.employee_count
        ),
        ("BONUS", 70_001, 2)
    );
    assert_eq!(sheet.outside_run_total.halalas(), 70_001);
    assert_eq!(sheet.outside_run_left_out.halalas(), 0);
    // Somebody has it, so it is not one of the items nobody has (q1017-2).
    let nobody = |sheet: &RunColumns| -> Vec<String> {
        let items = sheet.items_nobody_has.iter();
        items.map(|item| item.code.clone()).collect()
    };
    assert!(nobody(&columns_without).contains(&"BONUS".to_owned()));
    assert!(!nobody(&sheet).contains(&"BONUS".to_owned()));
    assert!(nobody(&sheet).contains(&"ADD_READY_EID".to_owned()));
    let of_people: i64 = sheet.rows.iter().map(|row| row.outside_run.halalas()).sum();
    assert_eq!(of_people, 70_001);
    let summary = payroll::summary::summary(&w.module, &caller(&w.hr), run, &Default::default())
        .await
        .unwrap();
    assert_eq!(summary.outside_run.unwrap().halalas(), 70_001);
    assert_eq!(summary.totals, columns_without.totals);

    // Moved into the run it is paid there, once.
    let entries = payroll::runs::list_entries(&w.module, &caller(&w.hr), run)
        .await
        .unwrap();
    let to = RunEntryUpdate {
        payment_way: Some(InRun),
        ..Default::default()
    };
    let moved = change(&w, &entries.items[0], to.clone()).await.unwrap();
    assert_eq!((moved.payment_way, moved.version), (InRun, 2));
    assert!(w.run(run).await.needs_recalculation);
    // The same change again finds it done.
    assert_eq!(change(&w, &entries.items[0], to).await.unwrap(), moved);
    // Locked with what is left outside: the totals hold, and the entry is still on the record.
    let last = locked(&w, run).await;
    assert_eq!(
        last.gross_total.halalas(),
        without.gross_total.halalas() + 50_000
    );
    let slip = &slips(&w, run).await[0];
    assert_eq!(slip.facts.outside_run.len(), 1);
    // Who approved it was told of what is left outside (q1017-5), apart from the net.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let facts: serde_json::Value =
        sqlx::query_scalar("SELECT facts FROM approval_requests WHERE id = $1")
            .bind(last.approval_request_id.unwrap())
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(facts["outside_run_people"], 2);
    assert_eq!(facts["outside_run_total"], 20_001);
    // Only when there is an excess.
    assert!(facts.get("outside_run_excess").is_none());
    assert!(facts.get("outside_run_excess_people").is_none());
    assert_eq!(facts["net_total"], last.net_total.halalas());
    assert_eq!(
        slip.lines
            .iter()
            .filter(|line| line.code == "BONUS")
            .count(),
        1
    );
    w.db.drop_database().await;
}

/// The run leaves somebody out, what he gets by hand outside it stays: it is in the sum, and told apart (q1017-3).
#[tokio::test]
async fn what_left_out_people_get_outside_the_run_is_told_apart() {
    let w = world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let no_contract: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, 'E4', 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', '2020-01-01', $2) RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    set_ways(&w, "BONUS", None, Some(PaymentWay::OutsideRun), None)
        .await
        .unwrap();
    let run = w.open(w.default_group().await, MONTH).await;
    for (person, amount) in [(w.people[0], 50_000), (no_contract, 30_000)] {
        add(&w, run, &bonus(person, amount, None)).await.unwrap();
    }
    w.calculate(run).await;
    let sheet = columns(&w, run).await;
    let out: Vec<(Uuid, i64)> = sheet
        .rows
        .iter()
        .filter(|row| row.left_out.is_some())
        .map(|row| (row.employee_id, row.outside_run.halalas()))
        .collect();
    assert_eq!(out, [(no_contract, 30_000)]);
    assert_eq!(
        (
            sheet.outside_run_total.halalas(),
            sheet.outside_run_left_out.halalas()
        ),
        (80_000, 30_000)
    );
    let summary = payroll::summary::summary(&w.module, &caller(&w.hr), run, &Default::default())
        .await
        .unwrap();
    assert_eq!(
        (summary.outside_run, summary.outside_run_left_out),
        (
            Some(sheet.outside_run_total),
            Some(sheet.outside_run_left_out)
        )
    );
    w.db.drop_database().await;
}

/// The group wins over the company, the way and its default together; nobody else follows it, and no other company.
#[tokio::test]
async fn the_group_wins_over_the_company() {
    let w = world().await;
    let a = group(&w, "مجموعة أ").await;
    let default = w.default_group().await;
    let company = set_ways(&w, "BONUS", None, Some(PaymentWay::OutsideRun), None)
        .await
        .unwrap();
    assert_eq!(
        (
            company.payment_way,
            company.default_payment_way,
            company.version
        ),
        (PaymentWay::OutsideRun, OutsideRun, 1)
    );
    assert_eq!(
        company.offered_payment_ways,
        [PaymentWay::InRun, PaymentWay::OutsideRun, PaymentWay::Both]
    );
    let own = set_ways(&w, "BONUS", Some(default), Some(PaymentWay::Both), None)
        .await
        .unwrap();
    assert_eq!(
        (
            own.payment_way,
            own.default_payment_way,
            own.payment_way_inherited
        ),
        (PaymentWay::Both, InRun, false)
    );
    let by = caller(&w.hr);
    let other = item_settings::get(&w.module, &by, Addition, "BONUS", Some(a))
        .await
        .unwrap();
    assert_eq!(
        (other.payment_way, other.payment_way_inherited),
        (PaymentWay::OutsideRun, true)
    );
    for (scope, way, default) in [
        (None, PaymentWay::OutsideRun, OutsideRun),
        (Some(a), PaymentWay::OutsideRun, OutsideRun),
        (Some(default), PaymentWay::Both, InRun),
    ] {
        let name = offered(&w, scope).await;
        let name = name.iter().find(|name| name.code == "BONUS").unwrap();
        assert_eq!((name.payment_way, name.default_payment_way), (way, default));
    }
    let run = w.open(default, MONTH).await;
    let kept = add(&w, run, &bonus(w.people[0], 100, None)).await.unwrap();
    assert_eq!(kept.payment_way, InRun);
    // Nothing stated in the group again: the company's way, for what is entered from now on.
    let back = set_ways(&w, "BONUS", Some(default), None, None)
        .await
        .unwrap();
    assert!(back.payment_way_inherited);
    assert_eq!(
        add(&w, run, &bonus(w.people[0], 200, None))
            .await
            .unwrap()
            .payment_way,
        OutsideRun
    );

    // Another company in the same database: as built.
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let other = tenant_with_roles(migrator, app, &REGISTRY).await;
    let stranger = member_with_role(migrator, app, other, DefaultRole::HrAdmin).await;
    let them = caller(&stranger);
    let theirs = item_settings::get(&w.module, &them, Addition, "BONUS", None)
        .await
        .unwrap();
    assert_eq!((theirs.payment_way, theirs.version), (PaymentWay::InRun, 0));
    let group_of_a = item_settings::get(&w.module, &them, Addition, "BONUS", Some(a)).await;
    assert_eq!(group_of_a.unwrap_err().code, ErrorCode::NotFound);
    let suggested =
        payroll::entry_names::suggest(&w.module, &them, EntryKind::Addition, None, Some(a)).await;
    assert_eq!(suggested.unwrap_err().code, ErrorCode::NotFound);
    w.db.drop_database().await;
}

async fn offered(w: &World, scope: Option<Uuid>) -> Vec<EntryName> {
    let by = caller(&w.hr);
    payroll::entry_names::suggest(&w.module, &by, EntryKind::Addition, None, scope)
        .await
        .unwrap()
        .items
}

#[tokio::test]
async fn a_way_the_item_does_not_have_is_refused() {
    let w = world().await;
    let run = w.open(w.default_group().await, MONTH).await;
    let who = w.people[0];
    let (bad, conflict) = (ErrorCode::ValidationFailed, ErrorCode::Conflict);
    // Nothing stated: in the run only.
    refused(
        add(&w, run, &bonus(who, 100, Some(OutsideRun))).await,
        conflict,
        "payment_way",
        NOT_ALLOWED,
    );
    // A default that is none of the ways, and one without a way.
    for (way, default) in [
        (Some(PaymentWay::InRun), OutsideRun),
        (Some(PaymentWay::OutsideRun), InRun),
        (None, InRun),
    ] {
        refused(
            set_ways(&w, "BONUS", None, way, Some(default)).await,
            bad,
            "default_payment_way",
            "NOT_ALLOWED",
        );
    }
    // Allowances and deductions are always paid in the run.
    for (kind, code) in [(Allowance, "TRANSPORT"), (Deduction, "TRAFFIC_FINE")] {
        for way in [PaymentWay::OutsideRun, PaymentWay::Both] {
            let input = PayItemSettingInput {
                enabled: Some(Some(true)),
                payment_way: Some(way),
                ..Default::default()
            };
            let by = caller(&w.hr);
            let answer =
                item_settings::set(&w.module, &by, &meta(), (kind, code), None, &input).await;
            refused(answer, bad, "payment_way", "NOT_OFFERED");
        }
    }
    set_ways(&w, "BONUS", None, Some(PaymentWay::OutsideRun), None)
        .await
        .unwrap();
    refused(
        add(&w, run, &bonus(who, 100, Some(InRun))).await,
        conflict,
        "payment_way",
        NOT_ALLOWED,
    );
    // A deduction, and days, are a part of the run.
    let fine = RunEntryInput {
        kind: EntryKind::Deduction,
        code: Some("TRAFFIC_FINE".into()),
        ..bonus(who, 100, Some(OutsideRun))
    };
    let days = RunEntryInput {
        code: None,
        amount: None,
        days: Some(1),
        note: Some("Synthetic".into()),
        ..bonus(who, 100, Some(OutsideRun))
    };
    for input in [fine, days.clone()] {
        refused(
            add(&w, run, &input).await,
            bad,
            "payment_way",
            "NOT_ALLOWED",
        );
    }
    let days = RunEntryInput {
        payment_way: None,
        ..days
    };
    assert_eq!(add(&w, run, &days).await.unwrap().payment_way, InRun);

    // The entry keeps its way when the item loses it; only the other way, or another item, is checked again.
    let entry = add(&w, run, &bonus(who, 100, None)).await.unwrap();
    set_ways(&w, "BONUS", None, Some(PaymentWay::InRun), None)
        .await
        .unwrap();
    let more = RunEntryUpdate {
        amount: Some(Money::from_halalas(300)),
        ..Default::default()
    };
    let entry = change(&w, &entry, more).await.unwrap();
    assert_eq!(
        (entry.payment_way, entry.amount.unwrap().halalas()),
        (OutsideRun, 300)
    );
    let commission = RunEntryUpdate {
        code: Some("COMMISSION".into()),
        ..Default::default()
    };
    refused(
        change(&w, &entry, commission.clone()).await,
        conflict,
        "payment_way",
        NOT_ALLOWED,
    );
    let in_days = RunEntryUpdate {
        days: Some(1),
        note: Some("Synthetic".into()),
        ..Default::default()
    };
    refused(
        change(&w, &entry, in_days).await,
        bad,
        "payment_way",
        "NOT_ALLOWED",
    );
    let into_the_run = RunEntryUpdate {
        payment_way: Some(InRun),
        ..commission
    };
    let moved = change(&w, &entry, into_the_run).await.unwrap();
    assert_eq!(
        (moved.code.as_str(), moved.payment_way),
        ("COMMISSION", InRun)
    );
    // The database says so too.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let forced = sqlx::query(
        "UPDATE payroll_run_entries SET payment_way = 'OUTSIDE_RUN' WHERE run_id = $1 AND days IS NOT NULL",
    )
    .bind(run)
    .execute(&mut *tx)
    .await
    .unwrap_err();
    let code = forced.as_database_error().unwrap().code().unwrap();
    assert_eq!(code, "23514");
    tx.rollback().await.unwrap();
    w.db.drop_database().await;
}

/// A save that is sent again is the same save, also when the default changed in between; another way is another save.
#[tokio::test]
async fn a_repeat_finds_its_entry_and_many_people_get_one_way() {
    let w = world().await;
    let run = w.open(w.default_group().await, MONTH).await;
    set_ways(&w, "BONUS", None, Some(PaymentWay::Both), Some(OutsideRun))
        .await
        .unwrap();
    let input = RunEntryInput {
        idempotency_key: Some(Uuid::now_v7()),
        ..bonus(w.people[0], 100, None)
    };
    let first = add(&w, run, &input).await.unwrap();
    set_ways(&w, "BONUS", None, Some(PaymentWay::Both), Some(InRun))
        .await
        .unwrap();
    assert_eq!(add(&w, run, &input).await.unwrap(), first);
    let other = RunEntryInput {
        payment_way: Some(InRun),
        ..input
    };
    refused(
        add(&w, run, &other).await,
        ErrorCode::Conflict,
        "idempotency_key",
        "KEY_REUSED",
    );
    let many = RunEntriesInput {
        employee_ids: w.people.clone(),
        kind: EntryKind::Addition,
        code: Some("BONUS".into()),
        name_ar: None,
        name_en: None,
        amount: Some(Money::from_halalas(700)),
        overtime_minutes: None,
        days: None,
        note: None,
        idempotency_key: None,
        payment_way: Some(OutsideRun),
        reason: None,
    };
    let by = caller(&w.hr);
    let saved = payroll::runs::add_entries(&w.module, &by, &meta(), run, &many)
        .await
        .unwrap();
    assert_eq!(saved.items.len(), 3);
    assert!(saved.items.iter().all(|one| one.payment_way == OutsideRun));

    // The history says which way, before and after.
    let to = RunEntryUpdate {
        payment_way: Some(InRun),
        ..Default::default()
    };
    change(&w, &first, to).await.unwrap();
    let history = payroll::entry_history::of_person(&w.module, &by, run, w.people[0])
        .await
        .unwrap();
    let record = history
        .entries
        .iter()
        .find(|record| record.entry_id == first.id)
        .unwrap();
    let ways: Vec<_> = record
        .events
        .iter()
        .map(|event| {
            let way = |values: &Option<payroll::entry_history::EntryValues>| {
                values.as_ref().map(|values| values.payment_way)
            };
            (way(&event.before), way(&event.after))
        })
        .collect();
    assert_eq!(
        ways,
        [(None, Some(OutsideRun)), (Some(OutsideRun), Some(InRun))]
    );
    w.db.drop_database().await;
}

async fn additions(w: &World) -> Vec<PayItem> {
    pay_items::list(&w.module, &caller(&w.hr), Some(Addition), None)
        .await
        .unwrap()
        .items
}

/// The ready additions come first, in one order, described; a company that has one under a name of its own keeps that one and is
/// not offered a second.
#[tokio::test]
async fn the_ready_additions_and_an_own_one_of_the_same_name() {
    let w = world().await;
    let found = additions(&w).await;
    let codes: Vec<&str> = found.iter().map(|item| item.code.as_str()).collect();
    assert_eq!(
        codes,
        [
            "BONUS",
            "COMMISSION",
            "ADD_READY_SPECIAL_ALLOWANCE",
            "ADD_READY_SALES_INCENTIVE",
            "ADD_READY_PERFORMANCE",
            "ADD_READY_KPI",
            "ADD_READY_RETENTION",
            "ADD_READY_RAMADAN",
            "ADD_READY_EID",
            "ADD_READY_TRIP_EXPENSES",
            "ADD_READY_BUSINESS_TRIP",
            "ADD_READY_FLIGHT_TICKET",
            "ADD_READY_EXPENSE_CLAIM",
            "ALLOWANCE_DIFFERENCE",
            "PRIOR_UNDERPAYMENT",
            "OTHER_ADDITION",
        ]
    );
    assert!(found.iter().all(|item| item.stopped_at.is_none()
        && item.name_en.is_some()
        && item.ready_description_ar.is_some()
        && item.ready_description_en.is_some()));
    // Nobody makes a second one of the name, and a typed name finds it.
    let eid = PayItemInput {
        kind: Addition,
        name_ar: "مكافأه  العيد".into(),
        name_en: None,
        description: None,
        legal_basis: None,
        legal_basis_note: None,
    };
    let by = caller(&w.hr);
    refused(
        pay_items::create(&w.module, &by, &meta(), &eid).await,
        ErrorCode::Conflict,
        "name_ar",
        "LISTED_NAME",
    );
    let run = w.open(w.default_group().await, MONTH).await;
    let typed = RunEntryInput {
        code: None,
        name_ar: Some("مكافأة العيد".into()),
        ..bonus(w.people[0], 5_000, None)
    };
    assert_eq!(add(&w, run, &typed).await.unwrap().code, "ADD_READY_EID");
    w.calculate(run).await;
    let sheet = columns(&w, run).await;
    let column = sheet
        .columns
        .iter()
        .find(|column| column.code == "ADD_READY_EID")
        .unwrap();
    assert_eq!(
        (column.name_ar.as_str(), column.name_en.as_str()),
        ("بدل العيد", "Eid bonus")
    );

    // Another company, with the name from before this release.
    let b = world().await;
    let name = "مكافأة رمضان";
    let mut tx = b.db.app_user().begin_tenant(&b.tenant).await.unwrap();
    let own: String = sqlx::query_scalar(
        "INSERT INTO payroll_entry_names (tenant_id, kind, name_ar, match_key) VALUES ($1, 'ADDITION', $2, $3) \
         RETURNING code",
    )
    .bind(b.tenant.tenant_id.as_uuid())
    .bind(name)
    .bind(payroll::entry_names::match_key(name))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let theirs = additions(&b).await;
    let named: Vec<&str> = theirs
        .iter()
        .filter(|item| item.name_ar == name)
        .map(|item| item.code.as_str())
        .collect();
    assert_eq!(named, [own.as_str()]);
    assert_eq!(theirs.len(), 16);
    let offered = offered(&b, None).await;
    assert!(offered.iter().all(|one| one.code != "ADD_READY_RAMADAN"));
    let run = b.open(b.default_group().await, MONTH).await;
    let typed = RunEntryInput {
        name_ar: Some(name.into()),
        employee_id: b.people[0],
        ..typed
    };
    assert_eq!(add(&b, run, &typed).await.unwrap().code, own);

    // Its item can have the name in English only (q1017-1): typed in English it is that item too, and no second one is offered.
    let (arabic, english) = ("عيدية الموظفين", "Eid bonus");
    let mut tx = b.db.app_user().begin_tenant(&b.tenant).await.unwrap();
    let eid: String = sqlx::query_scalar(
        "INSERT INTO payroll_entry_names (tenant_id, kind, name_ar, name_en, match_key, match_key_en) \
         VALUES ($1, 'ADDITION', $2, $3, $4, $5) RETURNING code",
    )
    .bind(b.tenant.tenant_id.as_uuid())
    .bind(arabic)
    .bind(english)
    .bind(payroll::entry_names::match_key(arabic))
    .bind(payroll::entry_names::match_key(english))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let theirs = additions(&b).await;
    assert_eq!(theirs.len(), 16);
    assert!(theirs.iter().any(|item| item.code == eid));
    assert!(theirs.iter().all(|item| item.code != "ADD_READY_EID"));
    let typed = RunEntryInput {
        name_ar: Some("eid  BONUS".into()),
        ..typed
    };
    assert_eq!(add(&b, run, &typed).await.unwrap().code, eid);
    // The older listed types are found before such a name, as they always were.
    let mut tx = b.db.app_user().begin_tenant(&b.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_entry_names (tenant_id, kind, name_ar, name_en, match_key, match_key_en) \
         VALUES ($1, 'ADDITION', 'تكريم', 'Bonus', $2, $3)",
    )
    .bind(b.tenant.tenant_id.as_uuid())
    .bind(payroll::entry_names::match_key("تكريم"))
    .bind(payroll::entry_names::match_key("Bonus"))
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let typed = RunEntryInput {
        name_ar: Some("Bonus".into()),
        ..typed
    };
    assert_eq!(add(&b, run, &typed).await.unwrap().code, "BONUS");
    b.db.drop_database().await;
    w.db.drop_database().await;
}
