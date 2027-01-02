//! What was paid by hand outside a locked run (T-0280 S3m-3, migration 0148), and the two ready additions that start outside the
//! run: nothing is paid until somebody says so, one amount once, taken back with a reason, who may. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod group_world;

use access::testing::member_with_role;
use access::{DefaultRole, Principal};
use db::testing::TestDb;
use group_world::{World, caller, forbidden, locked, meta, refused, world};
use kernel::{AppError, CivilDate, ErrorCode, Money, TenantContext, TenantId};
use payroll::entry_ways::EntryPaymentWay::{self, InRun, OutsideRun};
use payroll::item_settings::{self, PayItemSettingInput, PaymentWay};
use payroll::outside_payments::{
    self, OutsidePaymentAction, OutsidePaymentInput, OutsidePaymentItem, OutsidePaymentStatus,
    OutsidePaymentTakeBackInput, OutsidePaymentTarget, OutsidePayments,
};
use payroll::pay_items::PayItemKind;
use payroll::reopen::PayrollRunReopenInput;
use payroll::runs::{EntryKind, RunEntry, RunEntryInput};
use uuid::Uuid;

const MONTH: &str = "2027-01";
const TRIP: &str = "ADD_READY_BUSINESS_TRIP";
const CLAIM: &str = "ADD_READY_EXPENSE_CLAIM";
const WHY: &str = "Synthetic reason";

async fn add(
    w: &World,
    run: Uuid,
    person: usize,
    code: &str,
    amount: i64,
    way: Option<EntryPaymentWay>,
) -> Result<RunEntry, AppError> {
    let input = RunEntryInput {
        employee_id: w.people[person],
        kind: EntryKind::Addition,
        code: Some(code.into()),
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
    };
    payroll::runs::add_entry(&w.module, &caller(&w.hr), &meta(), run, &input).await
}

/// E1: two trips of 300 and 200 riyals. E2: a claim of 50. E3: nothing outside the run.
async fn locked_run(w: &World) -> Uuid {
    let run = w.open(w.default_group().await, MONTH).await;
    for (person, code, amount) in [(0, TRIP, 30_000), (0, TRIP, 20_000), (1, CLAIM, 5_000)] {
        let entry = add(w, run, person, code, amount, None).await.unwrap();
        assert_eq!(entry.payment_way, OutsideRun);
    }
    add(w, run, 2, "BONUS", 1_000, None).await.unwrap();
    locked(w, run).await;
    run
}

fn form(w: &World, items: &[(usize, &str, i64)]) -> OutsidePaymentInput {
    OutsidePaymentInput {
        items: items
            .iter()
            .map(|(person, code, amount)| OutsidePaymentTarget {
                employee_id: w.people[*person],
                code: (*code).to_owned(),
                expected_amount: Money::from_halalas(*amount),
            })
            .collect(),
        // Before the month of the run: a trip is often paid before it.
        paid_on: CivilDate::from_ymd(2026, 12, 28).unwrap(),
        reference: Some(" SYN-7 ".into()),
        idempotency_key: Uuid::now_v7(),
    }
}

async fn record(
    w: &World,
    who: &Principal,
    run: Uuid,
    input: &OutsidePaymentInput,
) -> Result<OutsidePayments, AppError> {
    outside_payments::record(&w.module, &caller(who), &meta(), run, input).await
}

async fn take_back(
    w: &World,
    who: &Principal,
    run: Uuid,
    ids: &[Uuid],
    reason: &str,
) -> Result<OutsidePayments, AppError> {
    let input = OutsidePaymentTakeBackInput {
        payment_ids: ids.to_vec(),
        reason: reason.to_owned(),
    };
    outside_payments::take_back(&w.module, &caller(who), &meta(), run, &input).await
}

async fn list(w: &World, who: &Principal, run: Uuid) -> OutsidePayments {
    outside_payments::list(&w.module, &caller(who), run)
        .await
        .unwrap()
}

/// (items, halalas) due and paid.
fn sums(all: &OutsidePayments) -> [(i64, i64); 2] {
    [all.due, all.paid].map(|sum| (sum.items, sum.amount.halalas()))
}

fn of<'a>(all: &'a OutsidePayments, employee: Uuid, code: &str) -> &'a OutsidePaymentItem {
    all.items
        .iter()
        .find(|item| item.employee.employee_id == employee && item.code == code)
        .unwrap()
}

#[tokio::test]
async fn an_amount_is_paid_only_when_somebody_says_so_and_due_again_when_it_is_taken_back() {
    let w = world().await;
    let run = locked_run(&w).await;
    let before = serde_json::to_value(w.run(run).await).unwrap();

    let start = list(&w, &w.hr, run).await;
    assert_eq!(start.month, MONTH);
    assert_eq!(start.items.len(), 2, "the bonus is paid with the salary");
    assert_eq!(sums(&start), [(2, 55_000), (0, 0)]);
    let trip = of(&start, w.people[0], TRIP);
    assert_eq!(
        (trip.amount.halalas(), trip.status, trip.name_ar.as_str()),
        (50_000, OutsidePaymentStatus::Due, "رحلة عمل"),
        "two entries of one item are one amount"
    );
    assert!(trip.payment.is_none() && trip.taken_back.is_empty());
    assert_eq!(trip.allowed_actions, [OutsidePaymentAction::Record]);

    let input = form(&w, &[(0, TRIP, 50_000)]);
    let paid = record(&w, &w.hr, run, &input).await.unwrap();
    assert_eq!(sums(&paid), [(1, 5_000), (1, 50_000)]);
    let trip = of(&paid, w.people[0], TRIP);
    let payment = trip.payment.clone().unwrap();
    assert_eq!(trip.status, OutsidePaymentStatus::Paid);
    assert_eq!(trip.allowed_actions, [OutsidePaymentAction::TakeBack]);
    assert_eq!(
        (
            payment.amount.halalas(),
            payment.paid_on,
            payment.reference.as_deref(),
            payment.recorded_by_membership_id
        ),
        (50_000, input.paid_on, Some("SYN-7"), w.hr.membership_id)
    );
    // The same form again changes nothing; its key with other content is refused.
    assert_eq!(record(&w, &w.hr, run, &input).await.unwrap(), paid);
    let other = OutsidePaymentInput {
        reference: None,
        ..input.clone()
    };
    refused(
        record(&w, &w.hr, run, &other).await,
        ErrorCode::Conflict,
        "idempotency_key",
        "KEY_REUSED",
    );
    let again = form(&w, &[(1, CLAIM, 5_000), (0, TRIP, 50_000)]);
    refused(
        record(&w, &w.hr, run, &again).await,
        ErrorCode::Conflict,
        "items[1]",
        "ALREADY_PAID",
    );
    assert_eq!(list(&w, &w.hr, run).await, paid, "all of them or none");

    // While it stands the run stays locked, also for a statement of its own.
    let reopen = PayrollRunReopenInput {
        reason: WHY.into(),
        expected_reopen_count: 0,
        acknowledge_bank_file: false,
    };
    refused(
        payroll::reopen::reopen(&w.module, &caller(&w.owner), &meta(), run, &reopen).await,
        ErrorCode::Conflict,
        "run",
        "RUN_PAID_BY_HAND",
    );
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let error = sqlx::query(
        "UPDATE payroll_runs SET status = 'CALCULATED', needs_recalculation = true, approved_at = NULL, locked_at = NULL, \
         locked_by_membership_id = NULL, reopen_count = reopen_count + 1, reopened_at = now() WHERE id = $1",
    )
    .bind(run)
    .execute(&mut *tx)
    .await
    .unwrap_err();
    let code = error.as_database_error().and_then(|one| one.code());
    assert_eq!(code.as_deref(), Some("23514"));
    drop(tx);

    refused(
        take_back(&w, &w.hr, run, &[payment.id], "short").await,
        ErrorCode::ValidationFailed,
        "reason",
        "LENGTH",
    );
    let back = take_back(&w, &w.hr, run, &[payment.id], WHY).await.unwrap();
    assert_eq!(sums(&back), [(2, 55_000), (0, 0)]);
    let trip = of(&back, w.people[0], TRIP);
    assert!(trip.payment.is_none());
    let old = trip.taken_back[0].taken_back.as_ref().unwrap();
    assert_eq!(
        (old.reason.as_str(), old.by_membership_id),
        (WHY, w.hr.membership_id)
    );
    // Sent twice by the same member: nothing more. By somebody else: he looked at an old page.
    assert_eq!(
        take_back(&w, &w.hr, run, &[payment.id], WHY).await.unwrap(),
        back
    );
    refused(
        take_back(&w, &w.owner, run, &[payment.id], WHY).await,
        ErrorCode::Conflict,
        "payment_ids[0]",
        "STALE",
    );
    // A new record beside the old one.
    let second = record(&w, &w.owner, run, &form(&w, &[(0, TRIP, 50_000)])).await;
    let second = second.unwrap();
    let trip = of(&second, w.people[0], TRIP);
    assert_eq!(
        (trip.status, trip.taken_back.len()),
        (OutsidePaymentStatus::Paid, 1)
    );
    let standing = trip.payment.as_ref().unwrap().id;
    take_back(&w, &w.owner, run, &[standing], WHY)
        .await
        .unwrap();

    // Not one figure of the run moved, and now it can be reopened.
    assert_eq!(serde_json::to_value(w.run(run).await).unwrap(), before);
    payroll::reopen::reopen(&w.module, &caller(&w.owner), &meta(), run, &reopen)
        .await
        .unwrap();

    // The audit says who and how much, and neither the reference nor the reason.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let audited: Vec<(String, serde_json::Value)> = sqlx::query_as(
        "SELECT action, after_data FROM audit_events WHERE entity_id = $1 AND action LIKE 'payroll.outside_payment.%'",
    )
    .bind(run)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(audited.len(), 4);
    for (_, after) in &audited {
        assert_eq!(after["total_amount"], 50_000);
        let text = after.to_string();
        assert!(!text.contains("SYN-7") && !text.contains(WHY));
    }
    drop(tx);
    w.db.drop_database().await;
}

#[tokio::test]
async fn what_is_refused_stores_nothing() {
    let w = world().await;
    let group = w.default_group().await;
    let open = w.open(group, MONTH).await;
    add(&w, open, 0, TRIP, 1_000, None).await.unwrap();
    let one = form(&w, &[(0, TRIP, 1_000)]);
    for answer in [
        record(&w, &w.hr, open, &one).await,
        outside_payments::list(&w.module, &caller(&w.hr), open).await,
    ] {
        refused(answer, ErrorCode::Conflict, "status", "RUN_NOT_LOCKED");
    }
    locked(&w, open).await;
    let run = open;
    let cases = [
        (
            form(&w, &[]),
            ErrorCode::ValidationFailed,
            "items",
            "REQUIRED",
        ),
        (
            form(&w, &[(0, TRIP, 1_000), (0, TRIP, 1_000)]),
            ErrorCode::ValidationFailed,
            "items[1]",
            "DUPLICATE",
        ),
        (
            form(&w, &[(0, CLAIM, 1_000)]),
            ErrorCode::ValidationFailed,
            "items[0]",
            "NOT_IN_RUN",
        ),
        (
            form(&w, &[(0, TRIP, 999)]),
            ErrorCode::Conflict,
            "items[0]",
            "STALE",
        ),
        (
            OutsidePaymentInput {
                paid_on: CivilDate::from_ymd(2027, 4, 12).unwrap(),
                ..one.clone()
            },
            ErrorCode::ValidationFailed,
            "paid_on",
            "FUTURE_DATE",
        ),
        (
            OutsidePaymentInput {
                paid_on: CivilDate::from_ymd(2025, 12, 28).unwrap(),
                ..one.clone()
            },
            ErrorCode::ValidationFailed,
            "paid_on",
            "TOO_EARLY",
        ),
        (
            OutsidePaymentInput {
                reference: Some("x".repeat(61)),
                ..one.clone()
            },
            ErrorCode::ValidationFailed,
            "reference",
            "TOO_LONG",
        ),
    ];
    for (input, code, field, detail) in cases {
        refused(record(&w, &w.hr, run, &input).await, code, field, detail);
    }
    refused(
        take_back(&w, &w.hr, run, &[Uuid::now_v7()], WHY).await,
        ErrorCode::ValidationFailed,
        "payment_ids[0]",
        "NOT_IN_RUN",
    );

    // The right is one of its own: reading the run is not enough. Another company finds no run.
    let officer = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::HrOfficer,
    )
    .await;
    let seen = list(&w, &officer, run).await;
    assert!(
        seen.items
            .iter()
            .all(|item| item.allowed_actions.is_empty())
    );
    forbidden(record(&w, &officer, run, &one).await, "a reader");
    // Nobody records his own amount.
    w.link(w.people[0], &w.hr).await;
    refused(
        record(&w, &w.hr, run, &one).await,
        ErrorCode::ValidationFailed,
        "items[0]",
        "OWN_AMOUNT",
    );
    let mine = list(&w, &w.hr, run).await;
    assert!(mine.items[0].is_own && mine.items[0].allowed_actions.is_empty());
    assert_eq!(sums(&mine), [(1, 1_000), (0, 0)]);

    let b = world().await;
    assert_eq!(
        record(&b, &b.hr, run, &one).await.unwrap_err().code,
        ErrorCode::NotFound
    );
    b.db.drop_database().await;
    w.db.drop_database().await;
}

/// The rule of the attendance record: nobody his own, the account owner may.
#[tokio::test]
async fn the_account_owner_records_and_takes_back_his_own_amount() {
    let w = world().await;
    let run = locked_run(&w).await;
    w.link(w.people[0], &w.owner).await;
    let own = list(&w, &w.owner, run).await;
    let trip = of(&own, w.people[0], TRIP);
    assert!(trip.is_own);
    assert_eq!(trip.allowed_actions, [OutsidePaymentAction::Record]);

    let paid = record(&w, &w.owner, run, &form(&w, &[(0, TRIP, 50_000)]))
        .await
        .unwrap();
    let trip = of(&paid, w.people[0], TRIP);
    assert_eq!(trip.status, OutsidePaymentStatus::Paid);
    assert_eq!(trip.allowed_actions, [OutsidePaymentAction::TakeBack]);
    let id = trip.payment.as_ref().unwrap().id;
    let back = take_back(&w, &w.owner, run, &[id], WHY).await.unwrap();
    assert_eq!(
        of(&back, w.people[0], TRIP).status,
        OutsidePaymentStatus::Due
    );
    w.db.drop_database().await;
}

/// Taken back, the run reopened, the items removed and the run locked again: what was recorded is still told (q1047-2).
#[tokio::test]
async fn a_record_that_was_taken_back_stays_listed_without_its_item_and_without_a_payslip() {
    let w = world().await;
    let by = caller(&w.hr);
    let run = w.open(w.default_group().await, MONTH).await;
    add(&w, run, 0, TRIP, 50_000, None).await.unwrap();
    // An addition of the company, without an English name; its first entry is paid in the run and stays.
    let named = RunEntryInput {
        employee_id: w.people[1],
        kind: EntryKind::Addition,
        code: None,
        name_ar: Some("بند تجريبي".into()),
        name_en: None,
        amount: Some(Money::from_halalas(1_000)),
        overtime_minutes: None,
        days: None,
        note: None,
        idempotency_key: None,
        consent_on: None,
        payment_way: None,
        reason: None,
    };
    let own = payroll::runs::add_entry(&w.module, &by, &meta(), run, &named)
        .await
        .unwrap()
        .code;
    let outside = PayItemSettingInput {
        expected_version: 0,
        enabled: Some(Some(true)),
        payment_way: Some(PaymentWay::OutsideRun),
        ..Default::default()
    };
    let key = (PayItemKind::Addition, own.as_str());
    item_settings::set(&w.module, &by, &meta(), key, None, &outside)
        .await
        .unwrap();
    add(&w, run, 1, &own, 5_000, None).await.unwrap();
    locked(&w, run).await;

    let both = form(&w, &[(0, TRIP, 50_000), (1, &own, 5_000)]);
    let paid = record(&w, &w.hr, run, &both).await.unwrap();
    assert_eq!(sums(&paid), [(0, 0), (2, 55_000)]);
    let ids: Vec<Uuid> = paid
        .items
        .iter()
        .map(|item| item.payment.as_ref().unwrap().id)
        .collect();
    take_back(&w, &w.hr, run, &ids, WHY).await.unwrap();
    let reopen = PayrollRunReopenInput {
        reason: WHY.into(),
        expected_reopen_count: 0,
        acknowledge_bank_file: false,
    };
    payroll::reopen::reopen(&w.module, &caller(&w.owner), &meta(), run, &reopen)
        .await
        .unwrap();
    for entry in payroll::runs::list_entries(&w.module, &by, run)
        .await
        .unwrap()
        .items
    {
        if entry.payment_way == OutsideRun {
            let (id, version) = (entry.id, entry.version);
            payroll::runs::delete_entry(&w.module, &by, &meta(), run, id, version)
                .await
                .unwrap();
        }
    }
    // E1 was hired after the month, as it turns out: he has no payslip in this run any more.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET hire_date = DATE '2027-02-01' WHERE id = $1")
        .bind(w.people[0])
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(locked(&w, run).await.employee_count, 2);

    let left = list(&w, &w.hr, run).await;
    assert_eq!(sums(&left), [(0, 0), (0, 0)]);
    assert_eq!(left.items.len(), 2);
    for (person, code, amount, name_ar, name_en) in [
        (0, TRIP, 50_000, "رحلة عمل", "Business trip"),
        (1, own.as_str(), 5_000, "بند تجريبي", "بند تجريبي"),
    ] {
        let item = of(&left, w.people[person], code);
        assert_eq!(item.status, OutsidePaymentStatus::NothingToPay);
        assert_eq!(item.amount, Money::ZERO);
        assert!(item.payment.is_none() && item.allowed_actions.is_empty());
        assert_eq!(
            (item.name_ar.as_str(), item.name_en.as_str()),
            (name_ar, name_en)
        );
        assert_eq!(item.taken_back.len(), 1);
        assert_eq!(item.taken_back[0].amount.halalas(), amount);
    }
    // Nothing is left that could be recorded again.
    refused(
        record(&w, &w.hr, run, &form(&w, &[(0, TRIP, 50_000)])).await,
        ErrorCode::ValidationFailed,
        "items[0]",
        "NOT_IN_RUN",
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn two_at_once_record_one_payment() {
    let w = world().await;
    let run = locked_run(&w).await;
    let (first, second) = (
        form(&w, &[(0, TRIP, 50_000)]),
        form(&w, &[(0, TRIP, 50_000)]),
    );
    let (one, two) = tokio::join!(
        record(&w, &w.hr, run, &first),
        record(&w, &w.owner, run, &second)
    );
    assert!(one.is_ok() != two.is_ok());
    let error = one.and(two).unwrap_err();
    assert_eq!(error.details[0].code, "ALREADY_PAID");
    // One form sent twice at once: both hear the same.
    let claim = form(&w, &[(1, CLAIM, 5_000)]);
    let (one, two) = tokio::join!(
        record(&w, &w.hr, run, &claim),
        record(&w, &w.hr, run, &claim)
    );
    assert_eq!(one.unwrap(), two.unwrap());
    assert_eq!(sums(&list(&w, &w.hr, run).await), [(0, 0), (2, 55_000)]);
    w.db.drop_database().await;
}

/// Outside the run until the company says otherwise, and then as it says.
#[tokio::test]
async fn the_trip_and_the_expense_claim_start_outside_the_run() {
    let w = world().await;
    let by = caller(&w.hr);
    for code in [TRIP, CLAIM] {
        let setting = item_settings::get(&w.module, &by, PayItemKind::Addition, code, None)
            .await
            .unwrap();
        assert_eq!(
            (
                setting.payment_way,
                setting.default_payment_way,
                setting.version
            ),
            (PaymentWay::OutsideRun, OutsideRun, 0)
        );
        assert!(setting.payment_way_inherited && setting.enabled);
    }
    let run = w.open(w.default_group().await, MONTH).await;
    refused(
        add(&w, run, 0, TRIP, 1_000, Some(InRun)).await,
        ErrorCode::Conflict,
        "payment_way",
        "PAYMENT_WAY_NOT_ALLOWED",
    );
    let before = w.calculate(run).await;
    add(&w, run, 0, TRIP, 1_000, None).await.unwrap();
    assert_eq!(w.calculate(run).await.net_total, before.net_total);

    let input = PayItemSettingInput {
        expected_version: 0,
        enabled: Some(Some(true)),
        payment_way: Some(PaymentWay::InRun),
        ..Default::default()
    };
    let key = (PayItemKind::Addition, TRIP);
    item_settings::set(&w.module, &by, &meta(), key, None, &input)
        .await
        .unwrap();
    assert_eq!(
        add(&w, run, 1, TRIP, 2_000, None)
            .await
            .unwrap()
            .payment_way,
        InRun
    );
    let after = w.calculate(run).await;
    assert_eq!(
        after.net_total.halalas(),
        before.net_total.halalas() + 2_000,
        "the entry from before keeps its way"
    );
    w.db.drop_database().await;
}

/// Migration 0148: who may run the payroll may also record what was paid by hand; the two ready allowances take their new names
/// where the company did not choose another.
#[tokio::test]
async fn the_migration_gives_the_right_and_the_new_names() {
    let db = TestDb::create_empty().await;
    let migrator = db.migrator();
    db::migrations::MIGRATOR
        .run_to(147, migrator)
        .await
        .unwrap();
    let tenants: Vec<TenantContext> = (0..2)
        .map(|_| TenantContext {
            tenant_id: TenantId::generate(),
        })
        .collect();
    let ready = ("PAY_READY_MOBILE", "بدل الهاتف", "Mobile allowance");
    let school = ("PAY_READY_EDUCATION", "بدل التعليم", "Education allowance");
    let given = [
        vec![ready, school],
        // Here one has a name of the company, and the other would meet an allowance of its own.
        vec![
            ("PAY_READY_MOBILE", "بدل الهاتف", "Calls"),
            school,
            ("PAY_1", "بدلُ  تعليم", "Own"),
        ],
    ];
    let mut roles = Vec::new();
    for (tenant, allowances) in tenants.iter().zip(&given) {
        let t = *tenant.tenant_id.as_uuid();
        sqlx::query(
            "INSERT INTO tenants (id, name_ar, name_en) VALUES ($1, 'شركة', 'Synthetic Co')",
        )
        .bind(t)
        .execute(migrator)
        .await
        .unwrap();
        let mut tx = db::testing::owner_tenant_tx(migrator, tenant)
            .await
            .unwrap();
        for (code, permission, reach) in [
            ("maker", "payroll.run.manage", "TEAM"),
            ("reader", "payroll.run.read", "ASSIGNED"),
        ] {
            let role: Uuid = sqlx::query_scalar(
                "INSERT INTO roles (tenant_id, code, name_ar, name_en) VALUES ($1, $2, 'دور', 'Role') RETURNING id",
            )
            .bind(t)
            .bind(code)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO role_permissions (tenant_id, role_id, permission_code, reach) VALUES ($1, $2, $3, $4)",
            )
            .bind(t)
            .bind(role)
            .bind(permission)
            .bind(reach)
            .execute(&mut *tx)
            .await
            .unwrap();
            roles.push((role, code));
        }
        for (code, name_ar, name_en) in allowances {
            sqlx::query(
                "INSERT INTO payroll_allowances (tenant_id, code, name_ar, name_en) VALUES ($1, $2, $3, $4)",
            )
            .bind(t)
            .bind(code)
            .bind(name_ar)
            .bind(name_en)
            .execute(&mut *tx)
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();
    }

    db::migrations::MIGRATOR.run(migrator).await.unwrap();

    let expected = [
        vec![
            ("PAY_READY_EDUCATION", "بدل تعليم"),
            ("PAY_READY_MOBILE", "بدل هاتف"),
        ],
        vec![
            ("PAY_1", "بدلُ  تعليم"),
            ("PAY_READY_EDUCATION", "بدل التعليم"),
            ("PAY_READY_MOBILE", "بدل الهاتف"),
        ],
    ];
    for ((tenant, expected), roles) in tenants.iter().zip(expected).zip(roles.chunks(2)) {
        let mut tx = db::testing::owner_tenant_tx(migrator, tenant)
            .await
            .unwrap();
        let names: Vec<(String, String)> = sqlx::query_as(
            "SELECT code, name_ar FROM payroll_allowances WHERE code LIKE 'PAY%' ORDER BY code COLLATE \"C\"",
        )
        .fetch_all(&mut *tx)
        .await
        .unwrap();
        let names: Vec<(&str, &str)> = names
            .iter()
            .map(|(code, name)| (code.as_str(), name.as_str()))
            .collect();
        assert_eq!(names, expected);
        for (role, code) in roles {
            let reach: Option<String> = sqlx::query_scalar(
                "SELECT reach FROM role_permissions WHERE role_id = $1 AND permission_code = 'payroll.run.pay_outside'",
            )
            .bind(role)
            .fetch_optional(&mut *tx)
            .await
            .unwrap();
            assert_eq!(reach.as_deref(), (*code == "maker").then_some("TEAM"));
        }
    }
    let forced: bool = sqlx::query_scalar(
        "SELECT bool_and(relforcerowsecurity) FROM pg_class WHERE oid IN ('public.role_permissions'::regclass, \
         'public.payroll_allowances'::regclass, 'public.payroll_outside_payments'::regclass)",
    )
    .fetch_one(migrator)
    .await
    .unwrap();
    assert!(forced);
    db.drop_database().await;
}
