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
    let items = loan_items(&items);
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
