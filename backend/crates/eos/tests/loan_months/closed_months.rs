//! The loan rows of the check of 2026-12-29 and the review of #951 (T-0116 qa29-1, qa29-2, l951-1): a month with an early
//! payment is skipped and taken back, `can_undo` says what the undo answers, and a new plan leaves a sent month alone.

use super::*;
use loans::lifecycle::settle;

/// An early payment; not whole installments, so the rest gets a new plan.
async fn pays_early(
    w: &World,
    loan: &Loan,
    halalas: i64,
    effect: SettleEffect,
) -> Result<Loan, AppError> {
    let input = SettleInput {
        effect: Some(effect),
        ..payment(loan, halalas, None)
    };
    settle(&w.loans, &caller(&w.hr), &meta(), loan.id, Some(&input))
        .await
        .map(|done| done.loan)
}

/// What is still to come, in month order, SAR: open installments, and the skipped months as 0.
#[track_caller]
fn to_come(loan: &Loan) -> String {
    assert_balanced(loan);
    let rows = loan.installments.iter();
    let mut months: Vec<(&str, i64)> = rows
        .filter(|i| i.status == InstallmentStatus::Scheduled)
        .map(|i| (i.due_month.as_str(), i.amount.halalas() / 100))
        .chain(loan.skipped_months.iter().map(|s| (s.month.as_str(), 0)))
        .collect();
    months.sort_unstable();
    let text = months
        .iter()
        .map(|(month, sar)| format!("{}:{sar}", month.trim_start_matches("2027-")));
    text.collect::<Vec<_>>().join(" ")
}

async fn draft_run(w: &World, month: &str) -> Uuid {
    let input = PayrollRunInput {
        legal_entity_id: w.entity,
        month: month.to_owned(),
    };
    let run = create_run(&w.payroll, &caller(&w.hr), &meta(), &input).await;
    run.unwrap().id
}

async fn lock(w: &World, run: Uuid) -> Result<(), AppError> {
    payroll::runs::lock(&w.payroll, &caller(&w.hr), &meta(), run)
        .await
        .map(|_| ())
}

/// Everybody approves the run that was sent, or the first one sends it back.
async fn decided(w: &World, run: Uuid, decision: Decision) {
    let engine = &w.payroll.attendance.approvals;
    let sent = payroll::runs::get(&w.payroll, &caller(&w.hr), run).await;
    let request = sent.unwrap().approval_request_id.unwrap();
    if decision == Decision::Approve {
        decide_all(engine, w, request, &[&w.owner]).await;
    } else {
        let detail = approvals::requests::get(engine, &caller(&w.owner), request).await;
        let input = DecisionInput {
            decision,
            activation: detail.unwrap().request.activation,
            comment: Some("Synthetic comment".to_owned()),
        };
        approvals::requests::decide(engine, &caller(&w.owner), &meta(), request, &input)
            .await
            .unwrap();
    }
    drain(w).await;
}

/// qa29-1: the early payment is recorded in the first open month, beside its installment. That is no installment of the
/// month: skipped by the officer or by the company, the month reads 0, and the undo gives it back.
#[tokio::test]
async fn a_month_with_an_early_payment_is_skipped_and_taken_back() {
    let w = world().await;
    let loan = loan(&w, 4, "2027-01").await;
    let loan = pays_early(&w, &loan, 70_000, SettleEffect::FewerInstallments)
        .await
        .unwrap();
    let planned = "01:500 02:500 03:300";
    assert_eq!(to_come(&loan), planned);

    let skipped = "01:0 02:500 03:300 04:500";
    let loan = skip(&w, &loan, "2027-01").await.unwrap();
    assert_eq!(to_come(&loan), skipped);
    let read = loan_of(&w, loan.id).await;
    assert_eq!(to_come(&read), skipped);
    assert!(read.skipped_months[0].can_undo);
    let loan = undo(&w, &read, "2027-01").await.unwrap();
    assert_eq!(to_come(&loan), planned);
    assert!(loan.skipped_months.is_empty());

    // The company skips the month and opens it again: SKIP_MOVED_LOANS sends HR to this undo.
    let (january, _) = company_skips(&w, "2027-01").await;
    assert_eq!(to_come(&loan_of(&w, loan.id).await), skipped);
    payroll::month_order::unskip(&w.payroll, &caller(&w.hr), &meta(), january)
        .await
        .unwrap();
    let read = loan_of(&w, loan.id).await;
    assert!(read.skipped_months[0].can_undo);
    let loan = undo(&w, &read, "2027-01").await.unwrap();
    assert_eq!(to_come(&loan), planned);
    assert_eq!(recalculated(&w, january).await, Some(50_000));

    // An early payment is not the last month either: the added month follows the last installment directly.
    let later = paid(&w, 60_000, 2, "2027-05").await;
    let later = pays_early(&w, &later, 30_000, SettleEffect::SmallerInstallments)
        .await
        .unwrap();
    assert_eq!(to_come(&later), "05:150 06:150");
    let input = RescheduleInput {
        from_month: "2027-02".to_owned(),
        installment_count: Some(2),
        monthly_amount: None,
        reason: "Synthetic reason".to_owned(),
        schedule_version: later.schedule_version,
    };
    let later = loans::lifecycle::reschedule(&w.loans, &caller(&w.hr), &meta(), later.id, &input)
        .await
        .unwrap();
    let later = skip(&w, &later, "2027-02").await.unwrap();
    assert_eq!(to_come(&later), "02:0 03:150 04:150");
    w.db.drop_database().await;
}

/// qa29-2: the flag and the answer of the undo are the same, for this reader, in every state of the month's run.
#[tokio::test]
async fn can_undo_says_what_the_undo_answers() {
    let w = world().await;
    let loan = loan(&w, 3, "2027-03").await;
    let id = loan.id;
    skip(&w, &loan, "2027-03").await.unwrap();
    let flag = async |who: &Principal| {
        let read = loans::loans::get(&w.loans, &caller(who), id).await.unwrap();
        read.skipped_months[0].can_undo
    };
    assert!(flag(&w.hr).await);
    assert!(flag(&w.owner).await);
    // Those who may see the loan and not change it.
    assert!(!flag(&w.staff).await);
    let march = calculated_run(&w, "2027-03").await;
    assert!(flag(&w.hr).await);

    send(&w, march).await;
    let sent = loan_of(&w, id).await;
    assert!(!sent.skipped_months[0].can_undo);
    refused(undo(&w, &sent, "2027-03").await, "month", "MONTH_CLOSED");
    // The list and the answer of another change say the same.
    let filter = LoanFilter {
        employee_id: Some(w.senior),
        ..LoanFilter::default()
    };
    let page = kernel::PageRequest::new(None, None).unwrap();
    let list = loans::loans::list(&w.loans, &caller(&w.hr), filter, &page).await;
    assert!(!list.unwrap().items[0].skipped_months[0].can_undo);
    let changed = amount(&w, &sent, "2027-04", 40_000).await.unwrap();
    assert!(!changed.skipped_months[0].can_undo);

    decided(&w, march, Decision::Reject).await;
    assert!(flag(&w.hr).await);
    recalculated(&w, march).await;
    send(&w, march).await;
    decided(&w, march, Decision::Approve).await;
    assert!(!flag(&w.hr).await);
    lock(&w, march).await.unwrap();
    let locked = loan_of(&w, id).await;
    assert!(!locked.skipped_months[0].can_undo);
    refused(undo(&w, &locked, "2027-03").await, "month", "MONTH_CLOSED");

    // His own loan: the other person may take the skip back, he may not.
    let own = own_paid_loan(&w).await;
    let own = skip_as(&w, &w.owner, &own, "2027-04").await.unwrap();
    assert!(own.skipped_months[0].can_undo);
    assert!(!loan_of(&w, own.id).await.skipped_months[0].can_undo);
    w.db.drop_database().await;
}

/// qa29-2 with the consent rule (T-0228): the month that comes back would stand beside another loan, above the limit.
#[tokio::test]
async fn can_undo_knows_the_consent_rule() {
    let w = world().await;
    let first = paid(&w, 180_000, 2, "2027-03").await;
    let first = skip(&w, &first, "2027-03").await.unwrap();
    assert_eq!(to_come(&first), "03:0 04:900 05:900");
    assert!(first.skipped_months[0].can_undo);
    paid(&w, 90_000, 1, "2027-03").await;
    let first = loan_of(&w, first.id).await;
    needs_consent(&undo(&w, &first, "2027-03").await.unwrap_err());
    assert!(!first.skipped_months[0].can_undo);
    w.db.drop_database().await;
}

/// l951-1: February was sent and holds nothing of the loan. A reschedule does not start in it, a payout does not either,
/// and its lock is not refused because of a loan.
#[tokio::test]
async fn a_new_plan_never_starts_in_a_sent_month() {
    let w = world().await;
    let loan = loan(&w, 3, "2027-03").await;
    let waits = approved(&w, &w.staff, &input(None, 40_000, 2, "2027-02")).await;
    let february = calculated_run(&w, "2027-02").await;
    send(&w, february).await;
    let from_february = reschedule_from(&w, &loan, "2027-02").await;
    refused(from_february, "from_month", "LOCKED_MONTH");
    // January has no run and will not get one: the sent run would find the installment as left over.
    let from_january = reschedule_from(&w, &loan, "2027-01").await;
    refused(from_january, "from_month", "LOCKED_MONTH");
    let paid_out = pay(&w, waits.id).await.unwrap();
    assert_eq!(to_come(&paid_out), "03:200 04:200");
    decided(&w, february, Decision::Approve).await;
    lock(&w, february).await.unwrap();
    w.db.drop_database().await;
}

/// l951-1 inside a plan: March is open again beside a sent April. The new plan goes round April, and April locks.
#[tokio::test]
async fn a_new_plan_goes_round_a_sent_month() {
    let w = world().await;
    let loan = loan(&w, 4, "2027-03").await;
    let loan = skip(&w, &loan, "2027-03").await.unwrap();
    let march = draft_run(&w, "2027-03").await;
    let april = calculated_run(&w, "2027-04").await;
    send(&w, april).await;
    let loan = undo(&w, &loan_of(&w, loan.id).await, "2027-03")
        .await
        .unwrap();
    assert_eq!(to_come(&loan), "03:500 04:500 05:500 06:500");

    let plan = ReschedulePlanInput {
        from_month: "2027-03".to_owned(),
        installment_count: Some(3),
        monthly_amount: None,
    };
    let hr = caller(&w.hr);
    let preview = loans::lifecycle::preview_reschedule(&w.loans, &hr, loan.id, &plan).await;
    let preview = preview.unwrap();
    let months: Vec<&str> = preview
        .after
        .iter()
        .map(|row| row.due_month.as_str())
        .collect();
    assert_eq!(months, ["2027-03", "2027-05", "2027-06"]);
    let loan = reschedule_from(&w, &loan, "2027-03").await.unwrap();
    assert_eq!(to_come(&loan), "03:500 04:500 05:500 06:500");

    // The part payment: 1,500 are free, 700 are paid, the rest stays at 500 a month.
    let loan = pays_early(&w, &loan, 70_000, SettleEffect::FewerInstallments)
        .await
        .unwrap();
    assert_eq!(to_come(&loan), "03:500 04:500 05:300");
    let loan = pays_early(&w, &loan, 30_000, SettleEffect::SmallerInstallments)
        .await
        .unwrap();
    assert_eq!(to_come(&loan), "03:250 04:500 05:250");

    assert_eq!(recalculated(&w, march).await, Some(25_000));
    decided(&w, april, Decision::Approve).await;
    lock(&w, april).await.unwrap();
    assert_eq!(payslip_line(&w, april, w.senior, LINE).await, Some(50_000));
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_postponement_goes_behind_a_sent_month() {
    let w = world().await;
    let loan = approved(&w, &w.staff, &input(None, 100_000, 2, "2027-03")).await;
    for month in ["2027-03", "2027-04"] {
        draft_run(&w, month).await;
    }
    let may = calculated_run(&w, "2027-05").await;
    send(&w, may).await;
    let loan = pay(&w, loan.id).await.unwrap();
    let input = PostponeInput {
        installment_seqs: vec![seq_of(&loan, "2027-03")],
        reason: "Synthetic postpone reason".to_owned(),
        schedule_version: loan.schedule_version,
    };
    let loan = loans::lifecycle::postpone(&w.loans, &caller(&w.hr), &meta(), loan.id, &input)
        .await
        .unwrap();
    assert_eq!(to_come(&loan), "03:0 04:500 06:500");
    assert!(loan.skipped_months[0].can_undo);
    w.db.drop_database().await;
}
