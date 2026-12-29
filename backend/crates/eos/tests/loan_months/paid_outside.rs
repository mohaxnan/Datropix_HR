//! A company-skipped payroll month whose loan installment was taken outside this system (T-0279 S1, review of #951, B1):
//! HR can always record it, whatever changed on the loan since, and no later run takes that money again. Every case is
//! followed to and past the added month.

use super::*;
use loans::lifecycle::settle;

/// The loan installments a skip gave back, by the database's order.
fn loan_items(items: &PayrollSkipItems) -> Vec<Uuid> {
    let all = items.items.iter();
    all.filter(|i| i.kind == PayrollSkipItemKind::LoanInstallment)
        .map(|i| i.id.unwrap())
        .collect()
}

async fn record(w: &World, run: Uuid, item: Uuid) -> Result<(), AppError> {
    let input = PayrollSkipItemCloseInput {
        outcome: PayrollSkipItemOutcome::SettledOutside,
        reason: "Taken by the system beside this one.".to_owned(),
    };
    payroll::skip_items::close(&w.payroll, &caller(&w.hr), &meta(), run, item, &input)
        .await
        .map(|_| ())
}

/// The company skips `month`: the run and its one loan installment.
async fn skipped(w: &World, month: &str) -> (Uuid, Uuid) {
    let (run, items) = company_skips(w, month).await;
    let items = loan_items(&items);
    assert_eq!(items.len(), 1, "{month}");
    (run, items[0])
}

/// The schedule and what is left (SAR), then what every following run deducts (SAR, 0 = nothing).
async fn ends(w: &World, loan: Uuid, schedule: &str, left: i64, runs: &[(&str, i64)]) {
    let now = loan_of(w, loan).await;
    assert_eq!(show(&now), schedule);
    assert_eq!(now.outstanding.halalas(), left * 100);
    let mut left = left;
    for (month, sar) in runs {
        let run = lock_month(w, month).await;
        let line = payslip_line(w, run, w.senior, LINE).await.unwrap_or(0);
        assert_eq!(line, sar * 100, "{month}");
        left -= sar;
        assert_eq!(loan_of(w, loan).await.outstanding.halalas(), left * 100);
    }
    let done = loan_of(w, loan).await;
    show(&done);
    assert_eq!(left, 0, "the runs end before the loan does");
    assert_eq!(done.stage, LoanStage::Repaid);
}

/// Refused with `wanted`, and nothing of the loan changed.
async fn refuses(w: &World, loan: Uuid, run: Uuid, item: Uuid, wanted: &str) {
    let before = loan_of(w, loan).await;
    refused(record(w, run, item).await, "item", wanted);
    let after = loan_of(w, loan).await;
    assert_eq!(after.installments, before.installments);
    assert_eq!(after.schedule_version, before.schedule_version);
}

/// B1: January and February skipped, both taken outside, recorded in both orders.
#[tokio::test]
async fn two_skips_in_a_row_are_recorded_in_any_order() {
    for order in [[0, 1], [1, 0]] {
        let w = world().await;
        let loan = loan(&w, 3, "2027-01").await.id;
        let items = [skipped(&w, "2027-01").await, skipped(&w, "2027-02").await];
        for n in order {
            let (run, item) = items[n];
            record(&w, run, item).await.unwrap();
        }
        let runs = [("2027-03", 500), ("2027-04", 0), ("2027-05", 0)];
        let schedule = "01:0 02:0 03:500 04:500 05:500";
        ends(&w, loan, schedule, 500, &runs).await;
        w.db.drop_database().await;
    }
}

#[tokio::test]
async fn three_skips_in_a_row_and_two_apart_are_all_recorded() {
    let w = world().await;
    let three = loan(&w, 4, "2027-01").await.id;
    let mut items = Vec::new();
    for month in ["2027-01", "2027-02", "2027-03"] {
        items.push(skipped(&w, month).await);
    }
    for n in [1, 0, 2] {
        record(&w, items[n].0, items[n].1).await.unwrap();
    }
    let runs = [
        ("2027-04", 500),
        ("2027-05", 0),
        ("2027-06", 0),
        ("2027-07", 0),
    ];
    let schedule = "01:0 02:0 03:0 04:500 05:500 06:500 07:500";
    ends(&w, three, schedule, 500, &runs).await;
    w.db.drop_database().await;

    let w = world().await;
    let apart = loan(&w, 4, "2027-01").await.id;
    let january = skipped(&w, "2027-01").await;
    let february = lock_month(&w, "2027-02").await;
    let line = payslip_line(&w, february, w.senior, LINE).await;
    assert_eq!(line, Some(50_000));
    let march = skipped(&w, "2027-03").await;
    for (run, item) in [january, march] {
        record(&w, run, item).await.unwrap();
    }
    let runs = [("2027-04", 500), ("2027-05", 0), ("2027-06", 0)];
    let schedule = "01:0 02:500 03:0 04:500 05:500 06:500";
    ends(&w, apart, schedule, 500, &runs).await;
    w.db.drop_database().await;
}

/// The installment was written again under another id, or its added month was skipped too: found through its skip.
#[tokio::test]
async fn the_installment_is_found_through_its_skip_after_other_changes() {
    // Another skip is undone: January's added month moves from June to May.
    let w = world().await;
    let plan = loan(&w, 4, "2027-01").await;
    skip(&w, &plan, "2027-02").await.unwrap();
    let january = skipped(&w, "2027-01").await;
    let now = loan_of(&w, plan.id).await;
    let now = undo(&w, &now, "2027-02").await.unwrap();
    // An amount changed and changed back writes the rows once more.
    let now = amount(&w, &now, "2027-03", 60_000).await.unwrap();
    amount(&w, &now, "2027-03", 50_000).await.unwrap();
    record(&w, january.0, january.1).await.unwrap();
    let runs = [
        ("2027-02", 500),
        ("2027-03", 500),
        ("2027-04", 500),
        ("2027-05", 0),
        ("2027-06", 0),
    ];
    let schedule = "01:0 02:500 03:500 04:500 05:500";
    ends(&w, plan.id, schedule, 1500, &runs).await;
    w.db.drop_database().await;

    // The officer skips the added month twice. A calculated run holds it where it stands now: that run lets it go.
    let w = world().await;
    let plan = loan(&w, 2, "2027-01").await;
    let january = skipped(&w, "2027-01").await;
    let now = skip(&w, &loan_of(&w, plan.id).await, "2027-03").await;
    skip(&w, &now.unwrap(), "2027-04").await.unwrap();
    let february = lock_month(&w, "2027-02").await;
    let line = payslip_line(&w, february, w.senior, LINE).await;
    assert_eq!(line, Some(50_000));
    let may = calculated_run(&w, "2027-05").await;
    assert_eq!(payslip_line(&w, may, w.senior, LINE).await, Some(50_000));
    record(&w, january.0, january.1).await.unwrap();
    assert!(stale(&w, may).await);
    assert_eq!(recalculated(&w, may).await, None);
    payroll::run_delete::delete(&w.payroll, &caller(&w.hr), &meta(), may)
        .await
        .unwrap();
    let runs = [("2027-03", 0), ("2027-04", 0), ("2027-05", 0)];
    let schedule = "01:0 02:500 03:0 04:0 05:500";
    ends(&w, plan.id, schedule, 0, &runs).await;
    w.db.drop_database().await;
}

/// The company skips the added month too: one installment, two items. It is settled once.
#[tokio::test]
async fn an_added_month_the_company_skips_too_is_settled_once() {
    let w = world().await;
    let plan = loan(&w, 3, "2027-01").await.id;
    let january = skipped(&w, "2027-01").await;
    for month in ["2027-02", "2027-03"] {
        lock_month(&w, month).await;
    }
    let april = skipped(&w, "2027-04").await;
    // Held by a sent run: refused, whichever item asks.
    let may = calculated_run(&w, "2027-05").await;
    assert_eq!(payslip_line(&w, may, w.senior, LINE).await, Some(50_000));
    send(&w, may).await;
    refuses(&w, plan, january.0, january.1, "IN_RUN").await;
    refuses(&w, plan, april.0, april.1, "IN_RUN").await;
    w.db.drop_database().await;

    let w = world().await;
    let plan = loan(&w, 3, "2027-01").await.id;
    let january = skipped(&w, "2027-01").await;
    for month in ["2027-02", "2027-03"] {
        lock_month(&w, month).await;
    }
    let april = skipped(&w, "2027-04").await;
    record(&w, january.0, january.1).await.unwrap();
    refuses(&w, plan, april.0, april.1, "INSTALLMENT_SETTLED").await;
    let schedule = "01:0 02:500 03:500 04:0 05:500";
    ends(&w, plan, schedule, 0, &[("2027-05", 0), ("2027-06", 0)]).await;
    w.db.drop_database().await;
}

/// Only the amount that was taken is settled. After an amount change HR records it as an early payment of the loan.
#[tokio::test]
async fn another_amount_is_never_settled_and_the_early_payment_works() {
    let w = world().await;
    let plan = loan(&w, 3, "2027-01").await.id;
    let (run, item) = skipped(&w, "2027-01").await;
    let now = loan_of(&w, plan).await;
    let now = amount(&w, &now, "2027-02", 60_000).await.unwrap();
    assert_eq!(show(&now), "01:0 02:600 03:500 04:400");
    refuses(&w, plan, run, item, "INSTALLMENT_CHANGED").await;
    let paid = payment(&now, 50_000, None);
    settle(&w.loans, &caller(&w.hr), &meta(), plan, Some(&paid))
        .await
        .unwrap();
    refuses(&w, plan, run, item, "LOAN_REPLANNED").await;
    let now = loan_of(&w, plan).await;
    assert_balanced(&now);
    assert_eq!(now.outstanding.halalas(), 100_000);
    for (month, line) in [
        ("2027-02", Some(60_000)),
        ("2027-03", Some(40_000)),
        ("2027-04", None),
        ("2027-05", None),
    ] {
        let run = lock_month(&w, month).await;
        assert_eq!(payslip_line(&w, run, w.senior, LINE).await, line, "{month}");
    }
    assert_eq!(loan_of(&w, plan).await.stage, LoanStage::Repaid);
    w.db.drop_database().await;

    // The skipped amount is smaller than every open installment by now.
    let w = world().await;
    let plan = loan(&w, 3, "2027-01").await;
    amount(&w, &plan, "2027-01", 10_000).await.unwrap();
    let plan = plan.id;
    let (run, item) = skipped(&w, "2027-01").await;
    let now = loan_of(&w, plan).await;
    let now = amount(&w, &now, "2027-02", 40_000).await.unwrap();
    assert_eq!(show(&now), "01:0 02:400 03:900 04:200");
    refuses(&w, plan, run, item, "INSTALLMENT_CHANGED").await;
    let less = payment(&now, 9_999, None);
    let less = settle(&w.loans, &caller(&w.hr), &meta(), plan, Some(&less)).await;
    refused(less, "amount", "BELOW_ONE_INSTALLMENT");
    let paid = payment(&now, 10_000, None);
    settle(&w.loans, &caller(&w.hr), &meta(), plan, Some(&paid))
        .await
        .unwrap();
    let now = loan_of(&w, plan).await;
    assert_balanced(&now);
    assert_eq!(now.outstanding.halalas(), 140_000);
    let mut taken = 0;
    for month in ["2027-02", "2027-03", "2027-04", "2027-05", "2027-06"] {
        let run = lock_month(&w, month).await;
        taken += payslip_line(&w, run, w.senior, LINE).await.unwrap_or(0);
    }
    assert_eq!(taken, 140_000);
    w.db.drop_database().await;

    // A calculated run holds what is left, and less is left than was taken outside.
    let w = world().await;
    let plan = loan(&w, 2, "2027-01").await.id;
    let (run, item) = skipped(&w, "2027-01").await;
    let now = loan_of(&w, plan).await;
    amount(&w, &now, "2027-02", 60_000).await.unwrap();
    lock_month(&w, "2027-02").await;
    let march = calculated_run(&w, "2027-03").await;
    refuses(&w, plan, run, item, "INSTALLMENT_CHANGED").await;
    let now = loan_of(&w, plan).await;
    let held = payment(&now, 40_000, None);
    let held = settle(&w.loans, &caller(&w.hr), &meta(), plan, Some(&held)).await;
    refused(held, "status", "NOTHING_TO_SETTLE");
    payroll::run_delete::delete(&w.payroll, &caller(&w.hr), &meta(), march)
        .await
        .unwrap();
    let now = loan_of(&w, plan).await;
    let more = payment(&now, 50_000, None);
    let more = settle(&w.loans, &caller(&w.hr), &meta(), plan, Some(&more)).await;
    refused(more, "amount", "ABOVE_FREE_BALANCE");
    let rest = payment(&now, 40_000, None);
    settle(&w.loans, &caller(&w.hr), &meta(), plan, Some(&rest))
        .await
        .unwrap();
    ends(
        &w,
        plan,
        "01:0 02:600 03:400",
        0,
        &[("2027-03", 0), ("2027-04", 0)],
    )
    .await;
    w.db.drop_database().await;
}

#[tokio::test]
async fn one_item_is_settled_once_also_at_the_same_moment() {
    let w = world().await;
    let plan = loan(&w, 4, "2027-01").await.id;
    let (january, first) = skipped(&w, "2027-01").await;
    let (february, second) = skipped(&w, "2027-02").await;
    // The same item twice, and the other item of the loan, all at once.
    let (a, b, other) = tokio::time::timeout(std::time::Duration::from_secs(30), async {
        tokio::join!(
            record(&w, january, first),
            record(&w, january, first),
            record(&w, february, second)
        )
    })
    .await
    .unwrap();
    other.unwrap();
    assert!(a.is_ok() != b.is_ok(), "{a:?} {b:?}");
    let late = record(&w, january, first).await;
    refused(late, "outcome", "CLOSED_ALREADY");
    let runs = [
        ("2027-03", 500),
        ("2027-04", 500),
        ("2027-05", 0),
        ("2027-06", 0),
    ];
    let schedule = "01:0 02:0 03:500 04:500 05:500 06:500";
    ends(&w, plan, schedule, 1000, &runs).await;
    w.db.drop_database().await;
}

async fn as_admin(w: &World, loan: Uuid, statements: &[&'static str]) {
    let admin = w.db.admin_pool().await;
    let mut tx = admin.begin().await.unwrap();
    for sql in [
        "ALTER TABLE loan_installments DISABLE TRIGGER USER",
        "ALTER TABLE loan_events DISABLE TRIGGER USER",
    ] {
        sqlx::query(sql).execute(&mut *tx).await.unwrap();
    }
    for sql in statements {
        sqlx::query(*sql)
            .bind(loan)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    for sql in [
        "ALTER TABLE loan_installments ENABLE TRIGGER USER",
        "ALTER TABLE loan_events ENABLE TRIGGER USER",
    ] {
        sqlx::query(sql).execute(&mut *tx).await.unwrap();
    }
    tx.commit().await.unwrap();
}

/// l951-3: two installments of one loan stand in the skipped month (put there by hand; no action does it today).
#[tokio::test]
async fn two_installments_of_one_loan_in_one_month_are_both_recorded() {
    let w = world().await;
    let plan = loan(&w, 4, "2027-01").await.id;
    let both =
        "UPDATE loan_installments SET due_month = DATE '2027-01-01' WHERE loan_id = $1 AND seq = 2";
    as_admin(&w, plan, &[both]).await;
    let (january, items) = company_skips(&w, "2027-01").await;
    assert_eq!(loan_items(&items).len(), 2);
    // Opened and skipped again: both are listed once more, and each settles its own.
    open_again(&w, january).await;
    let items = loan_items(&skip_run(&w, january).await);
    assert_eq!(items.len(), 2);
    for item in items {
        record(&w, january, item).await.unwrap();
    }
    let runs = [
        ("2027-02", 0),
        ("2027-03", 500),
        ("2027-04", 500),
        ("2027-05", 0),
        ("2027-06", 0),
    ];
    let schedule = "01:0 03:500 04:500 05:500 06:500";
    ends(&w, plan, schedule, 1000, &runs).await;
    w.db.drop_database().await;
}

/// A skip from before 0124 moved every installment (SHIFTED): only while that is the loan's last change, as before.
#[tokio::test]
async fn a_loan_shifted_by_an_earlier_release_keeps_its_refusal() {
    let w = world().await;
    let plan = loan(&w, 3, "2027-01").await.id;
    let (run, item) = skipped(&w, "2027-01").await;
    let shifted = [
        "UPDATE loan_installments SET due_month = (due_month + interval '1 month')::date \
         WHERE loan_id = $1 AND added_by_skip_id IS NULL",
        "UPDATE loan_installments SET due_month = DATE '2027-02-01', added_by_skip_id = NULL \
         WHERE loan_id = $1 AND added_by_skip_id IS NOT NULL",
        "DELETE FROM loan_skipped_months WHERE loan_id = $1",
        "UPDATE loan_events SET kind = 'SHIFTED', to_month = DATE '2027-02-01', amount = NULL, count = 1 \
         WHERE kind = 'MONTH_SKIPPED' AND loan_id = $1",
    ];
    as_admin(&w, plan, &shifted).await;
    let now = loan_of(&w, plan).await;
    assert_eq!(show(&now), "02:500 03:500 04:500");
    amount(&w, &now, "2027-03", 60_000).await.unwrap();
    refuses(&w, plan, run, item, "NOT_WAITING").await;
    w.db.drop_database().await;
}

/// A neighbour was settled outside: an undo never puts two installments into one month.
#[tokio::test]
async fn an_undo_beside_a_settled_month_is_right_or_refused() {
    let w = world().await;
    let plan = loan(&w, 3, "2027-01").await.id;
    let january = skipped(&w, "2027-01").await;
    let february = skipped(&w, "2027-02").await;
    record(&w, january.0, january.1).await.unwrap();
    payroll::month_order::unskip(&w.payroll, &caller(&w.hr), &meta(), february.0)
        .await
        .unwrap();
    let now = loan_of(&w, plan).await;
    let now = undo(&w, &now, "2027-02").await.unwrap();
    assert_eq!(now.outstanding.halalas(), 100_000);
    assert_eq!(recalculate_and_lock(&w, february.0).await, Some(50_000));
    let runs = [("2027-03", 500), ("2027-04", 0), ("2027-05", 0)];
    let schedule = "01:0 02:500 03:500 04:500";
    ends(&w, plan, schedule, 500, &runs).await;
    w.db.drop_database().await;

    // March's added month is May, January's June (settled), April's July: July cannot move into June.
    let w = world().await;
    let plan = loan(&w, 4, "2027-01").await;
    skip(&w, &plan, "2027-03").await.unwrap();
    let january = skipped(&w, "2027-01").await;
    let now = loan_of(&w, plan.id).await;
    skip(&w, &now, "2027-04").await.unwrap();
    record(&w, january.0, january.1).await.unwrap();
    let now = loan_of(&w, plan.id).await;
    let schedule = "01:0 02:500 03:0 04:0 05:500 06:500 07:500";
    assert_eq!(show(&now), schedule);
    let blocked = undo(&w, &now, "2027-03").await;
    refused(blocked, "month", "MONTH_HAS_INSTALLMENT");
    // April's first, then March's.
    let now = undo(&w, &now, "2027-04").await.unwrap();
    undo(&w, &now, "2027-03").await.unwrap();
    let runs = [
        ("2027-02", 500),
        ("2027-03", 500),
        ("2027-04", 500),
        ("2027-05", 0),
        ("2027-06", 0),
    ];
    let schedule = "01:0 02:500 03:500 04:500 06:500";
    ends(&w, plan.id, schedule, 1500, &runs).await;
    w.db.drop_database().await;
}

/// The refusals that stay say what happened.
#[tokio::test]
async fn a_true_reason_when_nothing_can_be_recorded() {
    // A run deducted it.
    let w = world().await;
    let plan = loan(&w, 2, "2027-01").await.id;
    let (run, item) = skipped(&w, "2027-01").await;
    for month in ["2027-02", "2027-03"] {
        let run = lock_month(&w, month).await;
        assert_eq!(payslip_line(&w, run, w.senior, LINE).await, Some(50_000));
    }
    refuses(&w, plan, run, item, "INSTALLMENT_DEDUCTED").await;
    w.db.drop_database().await;

    // The payroll month was opened, the loan's skip undone, and the month skipped again: only the new item counts.
    let w = world().await;
    let plan = loan(&w, 3, "2027-01").await.id;
    let (run, old) = skipped(&w, "2027-01").await;
    payroll::month_order::unskip(&w.payroll, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    undo(&w, &loan_of(&w, plan).await, "2027-01").await.unwrap();
    let again = loan_items(&skip_run(&w, run).await);
    refuses(&w, plan, run, old, "SKIP_UNDONE").await;
    record(&w, run, again[0]).await.unwrap();
    let runs = [("2027-02", 500), ("2027-03", 500), ("2027-04", 0)];
    let schedule = "01:0 02:500 03:500 04:500";
    ends(&w, plan, schedule, 1000, &runs).await;
    w.db.drop_database().await;

    // The loan is not approved yet.
    let w = world().await;
    let wanted = input(None, 150_000, 3, "2027-01");
    let plan = loans::loans::request(&w.loans, &caller(&w.staff), &meta(), &wanted)
        .await
        .unwrap()
        .id;
    let (run, item) = skipped(&w, "2027-01").await;
    refuses(&w, plan, run, item, "LOAN_NOT_ACTIVE").await;
    w.db.drop_database().await;
}

async fn open_again(w: &World, run: Uuid) {
    payroll::month_order::unskip(&w.payroll, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
}

/// The company opens the month and skips it again, and the loan's skip stands: the installment is listed again (the
/// preview says so too), once, and nothing moves a second time.
#[tokio::test]
async fn a_month_skipped_again_lists_what_its_earlier_skip_moved() {
    for rounds in [1, 3] {
        let w = world().await;
        let plan = loan(&w, 3, "2027-01").await.id;
        let (run, _) = skipped(&w, "2027-01").await;
        let moved = loan_of(&w, plan).await;
        let mut item = None;
        for _ in 0..rounds {
            open_again(&w, run).await;
            let preview = payroll::skip_items::preview(&w.payroll, &caller(&w.hr), run).await;
            let preview = preview.unwrap();
            let again = skip_run(&w, run).await;
            for list in [&preview, &again] {
                let loans = list.items.iter();
                let loans = loans.filter(|i| i.kind == PayrollSkipItemKind::LoanInstallment);
                let amounts: Vec<i64> = loans.map(|i| i.amount.halalas()).collect();
                assert_eq!(amounts, [50_000]);
            }
            item = Some(loan_items(&again)[0]);
            let now = loan_of(&w, plan).await;
            assert_eq!(now.installments, moved.installments);
            assert_eq!(now.schedule_version, moved.schedule_version);
        }
        // The run of the added month holds it: found and marked, although a later skip listed it.
        for month in ["2027-02", "2027-03"] {
            lock_month(&w, month).await;
        }
        let april = calculated_run(&w, "2027-04").await;
        assert_eq!(payslip_line(&w, april, w.senior, LINE).await, Some(50_000));
        record(&w, run, item.unwrap()).await.unwrap();
        assert!(stale(&w, april).await);
        assert_eq!(recalculate_and_lock(&w, april).await, None);
        let schedule = "01:0 02:500 03:500 04:500";
        ends(&w, plan, schedule, 0, &[("2027-05", 0)]).await;
        w.db.drop_database().await;
    }
}

/// Listed again only while it waits: not after it was recorded, and not twice when the loan's skip was undone and the
/// installment is due in the month again.
#[tokio::test]
async fn a_month_skipped_again_lists_nothing_that_does_not_wait() {
    let w = world().await;
    let plan = loan(&w, 3, "2027-01").await.id;
    let (run, item) = skipped(&w, "2027-01").await;
    record(&w, run, item).await.unwrap();
    open_again(&w, run).await;
    assert!(loan_items(&skip_run(&w, run).await).is_empty());
    let runs = [("2027-02", 500), ("2027-03", 500), ("2027-04", 0)];
    let schedule = "01:0 02:500 03:500 04:500";
    ends(&w, plan, schedule, 1000, &runs).await;
    w.db.drop_database().await;

    let w = world().await;
    let plan = loan(&w, 3, "2027-01").await.id;
    let (run, _) = skipped(&w, "2027-01").await;
    open_again(&w, run).await;
    let now = loan_of(&w, plan).await;
    undo(&w, &now, "2027-01").await.unwrap();
    let once = loan_items(&skip_run(&w, run).await);
    assert_eq!(once.len(), 1);
    // Once more, now without the undo: the second move is the one that counts.
    open_again(&w, run).await;
    let once = loan_items(&skip_run(&w, run).await);
    assert_eq!(once.len(), 1);
    record(&w, run, once[0]).await.unwrap();
    ends(&w, plan, schedule, 1000, &runs).await;
    w.db.drop_database().await;
}

/// The officer skipped the month on one loan himself: this run never moved that installment, so it is not listed. The
/// other loan's is, and each item settles its own.
#[tokio::test]
async fn a_month_skipped_again_mixes_no_loans() {
    let w = world().await;
    let own = loan(&w, 3, "2027-01").await;
    let own = skip(&w, &own, "2027-01").await.unwrap();
    let first = paid(&w, 90_000, 3, "2027-01").await.id;
    let other = other_loan(&w).await;
    let (run, _) = company_skips(&w, "2027-01").await;
    open_again(&w, run).await;
    let again = skip_run(&w, run).await;
    let loans = again.items.iter();
    let loans = loans.filter(|i| i.kind == PayrollSkipItemKind::LoanInstallment);
    let mut listed: Vec<(Uuid, i64)> = loans.map(|i| (i.employee.id, i.amount.halalas())).collect();
    listed.sort_unstable();
    let mut wanted = vec![(w.senior, 30_000), (w.junior, 20_000)];
    wanted.sort_unstable();
    assert_eq!(listed, wanted);
    let item = again
        .items
        .iter()
        .find(|i| i.employee.id == w.senior && i.amount.halalas() == 30_000);
    record(&w, run, item.unwrap().id.unwrap()).await.unwrap();
    assert_eq!(loan_of(&w, first).await.outstanding.halalas(), 60_000);
    assert_eq!(loan_of(&w, other).await.outstanding.halalas(), 60_000);
    let same = loan_of(&w, own.id).await;
    assert_eq!(same.installments, own.installments);
    for month in ["2027-02", "2027-03", "2027-04", "2027-05"] {
        lock_month(&w, month).await;
    }
    const DEDUCTED: &str = "SELECT coalesce(sum(amount), 0)::bigint FROM loan_installments \
         WHERE loan_id = $1 AND status = 'DEDUCTED'";
    for (loan, taken) in [(own.id, 150_000), (first, 60_000), (other, 60_000)] {
        assert_eq!(number(&w, DEDUCTED, loan).await, taken);
        assert_eq!(loan_of(&w, loan).await.outstanding.halalas(), 0);
    }
    w.db.drop_database().await;
}

async fn delete(w: &World, run: Uuid) -> Result<(), AppError> {
    payroll::run_delete::delete(&w.payroll, &caller(&w.hr), &meta(), run).await
}

/// The run that skipped the month and was opened is kept while what it moved waits: nothing else would list it. Both
/// ways out work.
#[tokio::test]
async fn a_run_whose_skip_moved_installments_is_not_deleted_while_they_wait() {
    let w = world().await;
    let plan = loan(&w, 3, "2027-01").await.id;
    let (run, _) = skipped(&w, "2027-01").await;
    open_again(&w, run).await;
    refused(delete(&w, run).await, "run", "SKIP_MOVED_LOANS");
    let preview = payroll::run_delete::preview(&w.payroll, &caller(&w.hr), run).await;
    refused(preview, "run", "SKIP_MOVED_LOANS");
    // (a) The month is skipped again, and the installment recorded.
    let again = loan_items(&skip_run(&w, run).await);
    record(&w, run, again[0]).await.unwrap();
    let runs = [("2027-02", 500), ("2027-03", 500), ("2027-04", 0)];
    ends(&w, plan, "01:0 02:500 03:500 04:500", 1000, &runs).await;
    w.db.drop_database().await;

    // (b) The loan's skip is undone; a new run of the month deducts the installment.
    let w = world().await;
    let plan = loan(&w, 3, "2027-01").await.id;
    let (run, _) = skipped(&w, "2027-01").await;
    open_again(&w, run).await;
    let now = loan_of(&w, plan).await;
    undo(&w, &now, "2027-01").await.unwrap();
    delete(&w, run).await.unwrap();
    let runs = [("2027-01", 500), ("2027-02", 500), ("2027-03", 500)];
    ends(&w, plan, "01:500 02:500 03:500", 1500, &runs).await;
    lock_month(&w, "2027-04").await;
    w.db.drop_database().await;
}

/// The undo and the delete at the same moment: the run goes only when nothing waits any more.
#[tokio::test]
async fn an_undo_and_a_delete_at_the_same_moment_never_lose_an_installment() {
    let w = world().await;
    let plan = loan(&w, 3, "2027-01").await.id;
    for _ in 0..8 {
        let (run, _) = skipped(&w, "2027-01").await;
        open_again(&w, run).await;
        let now = loan_of(&w, plan).await;
        let (undone, deleted) = tokio::time::timeout(std::time::Duration::from_secs(30), async {
            tokio::join!(undo(&w, &now, "2027-01"), delete(&w, run))
        })
        .await
        .unwrap();
        if let Err(error) = &undone {
            assert_eq!(code(error), "PAYROLL_BUSY");
            refused(deleted, "run", "SKIP_MOVED_LOANS");
            undo(&w, &now, "2027-01").await.unwrap();
            delete(&w, run).await.unwrap();
        } else if let Err(error) = deleted {
            assert_eq!(code(&error), "SKIP_MOVED_LOANS");
            delete(&w, run).await.unwrap();
        }
        let schedule = "01:500 02:500 03:500";
        assert_eq!(show(&loan_of(&w, plan).await), schedule);
    }
    w.db.drop_database().await;
}

/// 500 SAR taken outside, recorded on the loan's page as an early payment.
async fn paid_early(w: &World, loan: Uuid) {
    let now = loan_of(w, loan).await;
    let paid = payment(&now, 50_000, None);
    settle(&w.loans, &caller(&w.hr), &meta(), loan, Some(&paid))
        .await
        .unwrap();
}

/// What the runs from `from` on deduct, SAR, until the loan is repaid.
async fn deducted(w: &World, loan: Uuid, from: &[&str]) -> Vec<i64> {
    let mut taken = Vec::new();
    for month in from {
        let run = lock_month(w, month).await;
        let line = payslip_line(w, run, w.senior, LINE).await.unwrap_or(0);
        taken.push(line / 100);
    }
    let done = loan_of(w, loan).await;
    assert_balanced(&done);
    assert_eq!(done.stage, LoanStage::Repaid);
    taken
}

/// The loan got a new plan while the month was open. Skipped again, the month still lists the installment and says so
/// with the next step, as it does when the month was never opened.
#[tokio::test]
async fn a_month_skipped_again_after_a_new_plan_still_lists_the_installment() {
    let w = world().await;
    let plan = loan(&w, 3, "2027-01").await.id;
    let (run, _) = skipped(&w, "2027-01").await;
    open_again(&w, run).await;
    let now = loan_of(&w, plan).await;
    reschedule_from(&w, &now, "2027-02").await.unwrap();
    let again = loan_items(&skip_run(&w, run).await);
    assert_eq!(again.len(), 1);
    refuses(&w, plan, run, again[0], "LOAN_REPLANNED").await;
    paid_early(&w, plan).await;
    assert_eq!(loan_of(&w, plan).await.outstanding.halalas(), 100_000);
    let months = ["2027-02", "2027-03", "2027-04", "2027-05"];
    assert_eq!(deducted(&w, plan, &months).await, [500, 500, 0, 0]);
    w.db.drop_database().await;
}

/// A new plan put an installment into the month that was skipped, and the month was skipped again: the loan shows only
/// the later skip. The smaller amount of the first one can still be recorded as an early payment.
#[tokio::test]
async fn the_amount_of_a_skip_that_a_new_plan_covers_can_be_paid_early() {
    let w = world().await;
    let plan = loan(&w, 3, "2027-01").await;
    amount(&w, &plan, "2027-01", 10_000).await.unwrap();
    let plan = plan.id;
    let (run, _) = skipped(&w, "2027-01").await;
    open_again(&w, run).await;
    let now = loan_of(&w, plan).await;
    reschedule_from(&w, &now, "2027-01").await.unwrap();
    let again = loan_items(&skip_run(&w, run).await);
    assert_eq!(again.len(), 2);
    let now = loan_of(&w, plan).await;
    let less = payment(&now, 9_999, None);
    let less = settle(&w.loans, &caller(&w.hr), &meta(), plan, Some(&less)).await;
    refused(less, "amount", "BELOW_ONE_INSTALLMENT");
    let paid = payment(&now, 10_000, None);
    settle(&w.loans, &caller(&w.hr), &meta(), plan, Some(&paid))
        .await
        .unwrap();
    let now = loan_of(&w, plan).await;
    assert_balanced(&now);
    assert_eq!(now.outstanding.halalas(), 140_000);
    w.db.drop_database().await;
}

/// The one path that lists nothing (T-0116, l951-6): a new plan, then the run deleted, made and skipped again. HR
/// records the early payment on the loan himself; the balance and the later runs are right.
#[tokio::test]
async fn after_a_new_plan_and_a_deleted_run_the_early_payment_keeps_the_loan_right() {
    let w = world().await;
    let plan = loan(&w, 3, "2027-01").await.id;
    let (run, _) = skipped(&w, "2027-01").await;
    open_again(&w, run).await;
    let now = loan_of(&w, plan).await;
    reschedule_from(&w, &now, "2027-02").await.unwrap();
    delete(&w, run).await.unwrap();
    let (_, items) = company_skips(&w, "2027-01").await;
    assert!(loan_items(&items).is_empty());
    paid_early(&w, plan).await;
    assert_eq!(loan_of(&w, plan).await.outstanding.halalas(), 100_000);
    let months = ["2027-02", "2027-03", "2027-04", "2027-05"];
    assert_eq!(deducted(&w, plan, &months).await, [500, 500, 0, 0]);
    w.db.drop_database().await;
}

/// The employee belongs to another legal entity by the time the month is skipped again: what this run moved of his
/// loan is listed on it all the same.
#[tokio::test]
async fn an_employee_who_left_the_legal_entity_keeps_his_moved_installment_listed() {
    let w = world().await;
    let plan = loan(&w, 3, "2027-01").await.id;
    let (run, _) = skipped(&w, "2027-01").await;
    open_again(&w, run).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "WITH other AS (INSERT INTO legal_entities (tenant_id, name_ar, name_en) \
         SELECT tenant_id, 'منشأة أخرى', 'Second Synthetic Co' FROM employees WHERE id = $1 RETURNING id) \
         UPDATE employees SET legal_entity_id = (SELECT id FROM other) WHERE id = $1",
    )
    .bind(w.senior)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    refused(delete(&w, run).await, "run", "SKIP_MOVED_LOANS");
    let again = loan_items(&skip_run(&w, run).await);
    assert_eq!(again.len(), 1);
    record(&w, run, again[0]).await.unwrap();
    assert_eq!(loan_of(&w, plan).await.outstanding.halalas(), 100_000);
    w.db.drop_database().await;
}

/// A run that is open again still covers its month: nobody is placed in another pay group from that month.
#[tokio::test]
async fn an_opened_month_still_keeps_its_people_in_their_pay_group() {
    let w = world().await;
    loan(&w, 3, "2027-01").await;
    let (run, _) = skipped(&w, "2027-01").await;
    open_again(&w, run).await;
    let input = PayGroupInput {
        legal_entity_id: w.entity,
        name_ar: "فرع تجريبي".to_owned(),
        name_en: None,
    };
    let group = payroll::pay_groups::create(&w.payroll, &caller(&w.hr), &meta(), &input).await;
    let group = group.unwrap().id;
    let member = PayGroupMemberInput {
        employee_id: w.senior,
        from_month: "2027-01".to_owned(),
    };
    let placed =
        payroll::pay_groups::place(&w.payroll, &caller(&w.hr), &meta(), group, &member).await;
    refused(placed, "from_month", "MONTH_OPENED");
    w.db.drop_database().await;
}

/// A reschedule can still put an installment into the month of a sent run (T-0116, l951-1). Nothing is lost or taken
/// twice: the lock is refused and says whose loan changed, the run goes back, and calculated and sent again it takes the
/// installment once.
#[tokio::test]
async fn a_reschedule_into_a_sent_month_is_calculated_again_and_taken_once() {
    let w = world().await;
    let hr = caller(&w.hr);
    let plan = loan(&w, 3, "2027-01").await;
    let now = skip(&w, &plan, "2027-01").await.unwrap();
    let run = calculated_run(&w, "2027-01").await;
    let sent = payroll::runs::review(&w.payroll, &hr, &meta(), run).await;
    let request = sent.unwrap().approval_request_id.unwrap();
    // What this slice adds is refused while the run is sent.
    refused(undo(&w, &now, "2027-01").await, "month", "MONTH_CLOSED");
    let now = reschedule_from(&w, &now, "2027-01").await.unwrap();
    assert_eq!(first_open(&now), "2027-01");
    decide_all(&w.payroll.attendance.approvals, &w, request, &[&w.owner]).await;
    drain(&w).await;
    let locked = payroll::runs::lock(&w.payroll, &hr, &meta(), run).await;
    assert_inputs_changed(&locked.unwrap_err());
    assert_eq!(run_status(&w, run).await, RunStatus::Calculated);
    assert_eq!(loan_of(&w, plan.id).await.outstanding.halalas(), 150_000);
    assert_eq!(recalculate_and_lock(&w, run).await, Some(50_000));
    assert_eq!(loan_of(&w, plan.id).await.outstanding.halalas(), 100_000);
    let months = ["2027-02", "2027-03", "2027-04"];
    assert_eq!(deducted(&w, plan.id, &months).await, [500, 500, 0]);
    w.db.drop_database().await;
}
