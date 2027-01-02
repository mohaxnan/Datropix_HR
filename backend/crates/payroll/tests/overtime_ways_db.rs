//! T-0280 S3o: overtime that was entered is paid in the run or by hand outside it. That of the attendance sheets is in
//! `sheet_pay_db.rs`. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod group_world;

use EntryPaymentWay::{InRun, OutsideRun};
use access::DefaultRole;
use group_world::{
    World, approve, caller, forbidden, group, locked, member, meta, queued, refused, world,
};
use kernel::{AppError, ErrorCode, Money};
use payroll::attendance_items::{self, AttendanceItem, AttendanceItemInput};
use payroll::corrections::{
    self, PayslipCorrectedLine, PayslipCorrectionDraft, PayslipCorrectionStart,
};
use payroll::entry_names::{self, EntryWays};
use payroll::entry_ways::EntryPaymentWay;
use payroll::group_rights::GroupRole;
use payroll::item_settings::PaymentWay;
use payroll::pay_group_people::{PayGroupManagerInput, PayGroupManagersInput, set_managers};
use payroll::payslips::Payslip;
use payroll::run_operations::{OperationStatus, RunAction};
use payroll::runs::{EntryKind, RunEntry, RunEntryInput, RunEntryUpdate, RunStatus};
use uuid::Uuid;

const MONTH: &str = "2027-01";
const NOT_ALLOWED: &str = "PAYMENT_WAY_NOT_ALLOWED";
const OVERTIME: &str = "OVERTIME";

async fn item(w: &World, scope: Option<Uuid>) -> AttendanceItem {
    let list = attendance_items::list(&w.module, &caller(&w.hr), scope)
        .await
        .unwrap();
    let mut items = list.items.into_iter();
    items.find(|item| item.code == OVERTIME).unwrap()
}

/// What the company, or the pay group, states about the way of overtime from now on.
async fn set_ways(
    w: &World,
    scope: Option<Uuid>,
    way: Option<PaymentWay>,
    default: Option<EntryPaymentWay>,
) -> Result<AttendanceItem, AppError> {
    let input = AttendanceItemInput {
        expected_version: item(w, scope).await.version,
        payment_way: Some(way),
        default_payment_way: default,
        ..Default::default()
    };
    let by = caller(&w.hr);
    attendance_items::set(&w.module, &by, &meta(), OVERTIME, scope, &input).await
}

/// Overtime of E1: 6 000.00 in 48 hours a week, so an hour is 25.00 and 12.50 on top.
async fn add(
    w: &World,
    run: Uuid,
    minutes: i32,
    way: Option<EntryPaymentWay>,
) -> Result<RunEntry, AppError> {
    let input = RunEntryInput {
        employee_id: w.people[0],
        kind: EntryKind::Overtime,
        code: None,
        name_ar: None,
        name_en: None,
        amount: None,
        overtime_minutes: Some(minutes),
        days: None,
        note: None,
        idempotency_key: None,
        consent_on: None,
        payment_way: way,
        reason: None,
    };
    payroll::runs::add_entry(&w.module, &caller(&w.hr), &meta(), run, &input).await
}

async fn slip(w: &World, run: Uuid) -> Payslip {
    payroll::payslips::get(&w.module, &caller(&w.hr), run, w.people[0])
        .await
        .unwrap()
}

/// (minutes, halalas) of the line, and of what is paid by hand.
type Paid = (Option<(i64, i64)>, Option<(i64, i64)>);

async fn paid(w: &World, run: Uuid) -> Paid {
    let slip = slip(w, run).await;
    let line = slip.lines.iter().find(|line| line.code == OVERTIME);
    let by_hand = &slip.facts.outside_run;
    assert!(by_hand.len() <= 1, "{by_hand:?}");
    (
        line.map(|line| (line.quantity.unwrap(), line.amount)),
        by_hand.first().map(|one| {
            assert_eq!(one.code, OVERTIME);
            assert_eq!(one.overtime.as_ref().unwrap().premium_bp, 5_000);
            (one.minutes.unwrap(), one.amount)
        }),
    )
}

#[tokio::test]
async fn overtime_is_paid_in_the_run_until_somebody_says_otherwise() {
    let w = world().await;
    let default = w.default_group().await;
    let run = w.open(default, MONTH).await;
    let at_first = item(&w, None).await;
    assert_eq!(
        (at_first.payment_way, at_first.default_payment_way),
        (PaymentWay::InRun, InRun)
    );
    assert!(at_first.payment_way_inherited);
    assert_eq!(at_first.offered_payment_ways.len(), 3);
    refused(
        add(&w, run, 180, Some(OutsideRun)).await,
        ErrorCode::Conflict,
        "payment_way",
        NOT_ALLOWED,
    );
    let entry = add(&w, run, 180, None).await.unwrap();
    assert_eq!(entry.payment_way, InRun);
    let before = w.calculate(run).await;
    assert_eq!(paid(&w, run).await, (Some((180, 11_250)), None));

    // The setting moves no entry that exists, so the next calculation gives the same.
    let stated = set_ways(&w, None, Some(PaymentWay::OutsideRun), None)
        .await
        .unwrap();
    assert_eq!(stated.default_payment_way, OutsideRun);
    assert!(!stated.payment_way_inherited);
    let after = w.calculate(run).await;
    assert_eq!(after.net_total, before.net_total);
    assert_eq!(paid(&w, run).await, (Some((180, 11_250)), None));

    // Somebody who says nothing of it leaves it as it is.
    let unsaid = AttendanceItemInput {
        expected_version: stated.version,
        base: Some(
            serde_json::from_value(
                serde_json::json!([{"type": "VARIABLE", "key": "FULL_PACKAGE"}]),
            )
            .unwrap(),
        ),
        ..Default::default()
    };
    let kept = attendance_items::set(&w.module, &caller(&w.hr), &meta(), OVERTIME, None, &unsaid)
        .await
        .unwrap();
    assert!(!kept.base_inherited);
    assert_eq!(kept.payment_way, PaymentWay::OutsideRun);
    let back = set_ways(&w, None, None, None).await.unwrap();
    assert!(back.payment_way_inherited && back.base_inherited);
    set_ways(&w, None, Some(PaymentWay::OutsideRun), None)
        .await
        .unwrap();

    // The pay group wins; nothing stated there is the company again.
    let of_group = set_ways(&w, Some(default), Some(PaymentWay::InRun), None)
        .await
        .unwrap();
    assert_eq!(of_group.default_payment_way, InRun);
    let other = group(&w, "Synthetic").await;
    assert_eq!(item(&w, Some(other)).await.default_payment_way, OutsideRun);
    let back = set_ways(&w, Some(default), None, None).await.unwrap();
    assert!(back.payment_way_inherited);
    assert_eq!(back.default_payment_way, OutsideRun);

    // A default that is none of the ways, and another item.
    let invalid = ErrorCode::ValidationFailed;
    let field = "default_payment_way";
    for (way, default) in [(Some(PaymentWay::InRun), OutsideRun), (None, InRun)] {
        refused(
            set_ways(&w, None, way, Some(default)).await,
            invalid,
            field,
            "NOT_ALLOWED",
        );
    }
    let absence = AttendanceItemInput {
        payment_way: Some(Some(PaymentWay::OutsideRun)),
        ..Default::default()
    };
    let by = caller(&w.hr);
    refused(
        attendance_items::set(&w.module, &by, &meta(), "ABSENCE", None, &absence).await,
        invalid,
        "payment_way",
        "NOT_OFFERED",
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn overtime_by_hand_is_shown_with_its_hours_and_is_in_no_total() {
    let w = world().await;
    let run = w.open(w.default_group().await, MONTH).await;
    let without = w.calculate(run).await;
    let plain = slip(&w, run).await;
    set_ways(&w, None, Some(PaymentWay::Both), Some(OutsideRun))
        .await
        .unwrap();
    let entry = add(&w, run, 180, None).await.unwrap();
    assert_eq!(entry.payment_way, OutsideRun);
    let with = w.calculate(run).await;
    assert_eq!(
        (with.gross_total, with.net_total, with.deduction_total),
        (
            without.gross_total,
            without.net_total,
            without.deduction_total
        )
    );
    assert_eq!(paid(&w, run).await, (None, Some((180, 11_250))));
    let now = slip(&w, run).await;
    assert_eq!(now.lines, plain.lines);
    assert_eq!(now.social_insurance, plain.social_insurance);
    assert_eq!(now.facts.employment, plain.facts.employment);
    assert_eq!(now.facts.overtime_minutes, 180, "the hours stay on record");
    let sheet = payroll::columns::run_columns(&w.module, &caller(&w.hr), run)
        .await
        .unwrap();
    assert_eq!(sheet.outside_run_total.halalas(), 11_250);

    // Some hours in the run as well: together the five hours are paid once.
    let in_run = add(&w, run, 120, Some(InRun)).await.unwrap();
    w.calculate(run).await;
    assert_eq!(
        paid(&w, run).await,
        (Some((120, 7_500)), Some((180, 11_250)))
    );

    // Each entry can change its way.
    let to = RunEntryUpdate {
        expected_version: in_run.version,
        payment_way: Some(OutsideRun),
        ..Default::default()
    };
    let by = caller(&w.hr);
    payroll::runs::update_entry(&w.module, &by, &meta(), run, in_run.id, &to)
        .await
        .unwrap();
    w.calculate(run).await;
    assert_eq!(paid(&w, run).await, (None, Some((300, 18_750))));

    // Locked. Typing hours in a correction would pay them with a salary as well.
    locked(&w, run).await;
    assert_eq!(paid(&w, run).await, (None, Some((300, 18_750))));
    let typed = |code: &str, minutes, amount: Option<i64>| PayslipCorrectionDraft {
        lines: Some(vec![PayslipCorrectedLine {
            code: code.into(),
            days: None,
            minutes,
            amount: amount.map(Money::from_halalas),
        }]),
        ..Default::default()
    };
    let hours = typed(OVERTIME, Some(360), None);
    refused(
        corrections::preview(&w.module, &by, run, w.people[0], &hours).await,
        ErrorCode::Conflict,
        "draft.lines",
        NOT_ALLOWED,
    );
    let bonus = typed("BONUS", None, Some(5_000));
    let seen = corrections::preview(&w.module, &by, run, w.people[0], &bonus)
        .await
        .unwrap();
    assert_eq!(seen.figures.net_difference.halalas(), 5_000);

    // The hours by hand are shown beside it. With the data of today they can be worth something else: said, not settled.
    let from_data = PayslipCorrectionDraft {
        start_from: Some(PayslipCorrectionStart::Data),
        ..Default::default()
    };
    let by_hand = async |draft: &PayslipCorrectionDraft| {
        let seen = corrections::preview(&w.module, &by, run, w.people[0], draft).await;
        let seen = seen.unwrap();
        let shown = seen.overtime_by_hand.unwrap();
        let hours = (shown.minutes, shown.amount);
        assert_eq!(hours, (Some(300), 18_750));
        seen.overtime_by_hand_changed
    };
    assert!(!by_hand(&bonus).await);
    assert!(!by_hand(&from_data).await);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE contracts SET basic_salary = 700000 WHERE employee_id = $1")
        .bind(w.people[0])
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(by_hand(&from_data).await);
    w.db.drop_database().await;
}

/// Calculated, sent and locked by the queue: the worker has its own database role and writes the way of the sheets' overtime.
#[tokio::test]
async fn a_run_with_overtime_by_hand_goes_through_the_queue() {
    let w = world().await;
    let run = w.open(w.default_group().await, MONTH).await;
    set_ways(&w, None, Some(PaymentWay::OutsideRun), None)
        .await
        .unwrap();
    add(&w, run, 180, None).await.unwrap();
    let by_hand = (None, Some((180, 11_250)));
    let done = async |action, status| {
        let operation = queued(&w, action, run).await;
        assert_eq!(
            operation.status,
            OperationStatus::Succeeded,
            "{operation:?}"
        );
        assert_eq!(w.run(run).await.status, status);
        assert_eq!(paid(&w, run).await, by_hand);
    };
    done(RunAction::Calculate, RunStatus::Calculated).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let kept: String =
        sqlx::query_scalar("SELECT sheet_overtime_way FROM payroll_runs WHERE id = $1")
            .bind(run)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(kept, "OUTSIDE_RUN");
    done(RunAction::Review, RunStatus::Reviewed).await;
    approve(&w, run).await;
    done(RunAction::Lock, RunStatus::Locked).await;
    w.db.drop_database().await;
}

/// q1042-10: the company's words and the way of overtime stand on one row; each is changed alone and the other stays.
#[tokio::test]
async fn overtime_keeps_its_words_and_its_way_apart() {
    let w = world().await;
    let run = w.open(w.default_group().await, MONTH).await;
    add(&w, run, 180, None).await.unwrap();
    w.calculate(run).await;
    let set = async |way: Option<Option<PaymentWay>>, words: Option<&str>| {
        let input = AttendanceItemInput {
            expected_version: item(&w, None).await.version,
            payment_way: way,
            description: words.map(str::to_owned),
            ..Default::default()
        };
        let by = caller(&w.hr);
        let now = attendance_items::set(&w.module, &by, &meta(), OVERTIME, None, &input)
            .await
            .unwrap();
        assert_eq!(item(&w, None).await, now);
        (now.payment_way, now.description)
    };
    let (by_hand, both) = (PaymentWay::OutsideRun, PaymentWay::Both);
    let said = |text: &str| Some(text.to_owned());
    assert_eq!(
        set(Some(Some(by_hand)), Some("synthetic words")).await,
        (by_hand, said("synthetic words"))
    );
    w.calculate(run).await;

    // The words alone: the way stays, and no run is asked to calculate again.
    assert_eq!(
        set(None, Some("other words")).await,
        (by_hand, said("other words"))
    );
    assert!(!w.run(run).await.needs_recalculation);
    // The way alone: the words stay, and the run is asked.
    assert_eq!(
        set(Some(Some(both)), None).await,
        (both, said("other words"))
    );
    assert!(w.run(run).await.needs_recalculation);
    // One of them goes, the other stays.
    assert_eq!(set(None, Some("")).await, (both, None));
    set(None, Some("words again")).await;
    assert_eq!(
        set(Some(None), None).await,
        (PaymentWay::InRun, said("words again"))
    );
    w.db.drop_database().await;
}

/// s3o-9: somebody with the rights of one pay group only reads how overtime is paid there, beside the names, and may choose.
#[tokio::test]
async fn who_enters_hours_in_one_group_reads_how_they_are_paid() {
    let w = world().await;
    let a = group(&w, "أ").await;
    let other = group(&w, "ب").await;
    set_ways(&w, None, Some(PaymentWay::OutsideRun), None)
        .await
        .unwrap();
    set_ways(&w, Some(a), Some(PaymentWay::Both), Some(OutsideRun))
        .await
        .unwrap();
    let clerk = member(&w, DefaultRole::Employee).await;
    let input = PayGroupManagersInput {
        managers: vec![PayGroupManagerInput {
            membership_id: clerk.membership_id,
            role: GroupRole::PayrollAdmin,
        }],
        expected_version: 1,
    };
    set_managers(&w.module, &caller(&w.owner), &meta(), a, &input)
        .await
        .unwrap();
    forbidden(
        attendance_items::list(&w.module, &caller(&clerk), None).await,
        "the items of the company",
    );
    for (scope, way) in [(Some(a), PaymentWay::Both), (None, PaymentWay::OutsideRun)] {
        for kind in [EntryKind::Addition, EntryKind::Deduction] {
            let names = entry_names::suggest(&w.module, &caller(&clerk), kind, None, scope)
                .await
                .unwrap();
            let expected = EntryWays {
                payment_way: way,
                default_payment_way: OutsideRun,
            };
            assert_eq!(names.overtime_ways, expected, "{scope:?}");
        }
    }
    // A group he has no role in is not there for him (q1069-1); whoever has the right for the company reads it.
    let addition = EntryKind::Addition;
    let hidden =
        entry_names::suggest(&w.module, &caller(&clerk), addition, None, Some(other)).await;
    assert_eq!(hidden.unwrap_err().code, ErrorCode::NotFound);
    entry_names::suggest(&w.module, &caller(&w.owner), addition, None, Some(other))
        .await
        .unwrap();
    w.db.drop_database().await;
}
