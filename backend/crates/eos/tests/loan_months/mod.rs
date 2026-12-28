//! T-0279 S1: skip one month of a loan, take the skip back, change one month's amount, against a real PostgreSQL with
//! payroll's own locked months: the schedule, what every run deducts, the refusals, who did it, and a payroll month the
//! company skips. The rules without payroll are unit tests of `loans::month_plan`.

use super::*;
use kernel::AppError;
use loans::month_changes::{
    ChangeLoanMonthAmountInput, SkipLoanMonthInput, UndoLoanSkipInput, change_amount, skip_month,
    undo_skip,
};
use payroll::month_order::PayrollRunSkipInput;
use payroll::pay_groups::{PayGroupInput, PayGroupMemberInput, PayGroupRunInput};
use payroll::skip_items::{
    PayrollSkipItemCloseInput, PayrollSkipItemKind, PayrollSkipItemOutcome, PayrollSkipItems,
};

const LINE: &str = "LOAN_INSTALLMENT";

/// A paid-out loan of the senior: `count` times 500 SAR from `first`.
async fn loan(w: &World, count: i32, first: &str) -> Loan {
    paid(w, 50_000 * i64::from(count), count, first).await
}

async fn paid(w: &World, principal: i64, count: i32, first: &str) -> Loan {
    let loan = approved(w, &w.staff, &input(None, principal, count, first)).await;
    pay(w, loan.id).await.unwrap()
}

/// The open installment of `month`.
fn seq_of(loan: &Loan, month: &str) -> i32 {
    let mut rows = loan.installments.iter();
    rows.find(|i| i.due_month == month && i.status == InstallmentStatus::Scheduled)
        .unwrap_or_else(|| panic!("no open installment in {month}"))
        .seq
}

async fn skip_as(w: &World, who: &Principal, loan: &Loan, month: &str) -> Result<Loan, AppError> {
    let input = SkipLoanMonthInput {
        installment_seq: seq_of(loan, month),
        reason: None,
        schedule_version: loan.schedule_version,
    };
    skip_month(&w.loans, &caller(who), &meta(), loan.id, &input).await
}

async fn skip(w: &World, loan: &Loan, month: &str) -> Result<Loan, AppError> {
    skip_as(w, &w.hr, loan, month).await
}

async fn undo(w: &World, loan: &Loan, month: &str) -> Result<Loan, AppError> {
    let mut skips = loan.skipped_months.iter();
    let skip = skips.find(|skip| skip.month == month).unwrap().id;
    undo_id(w, loan, skip).await
}

async fn undo_id(w: &World, loan: &Loan, skip: Uuid) -> Result<Loan, AppError> {
    let input = UndoLoanSkipInput {
        reason: None,
        schedule_version: loan.schedule_version,
    };
    undo_skip(&w.loans, &caller(&w.hr), &meta(), loan.id, skip, &input).await
}

async fn amount(w: &World, loan: &Loan, month: &str, halalas: i64) -> Result<Loan, AppError> {
    let input = ChangeLoanMonthAmountInput {
        installment_seq: seq_of(loan, month),
        amount: Money::from_halalas(halalas),
        reason: None,
        schedule_version: loan.schedule_version,
    };
    change_amount(&w.loans, &caller(&w.hr), &meta(), loan.id, &input).await
}

/// The whole schedule in month order, SAR: `03:500 04:0 05:500` (the year only when it is not 2027). Checks that the
/// installments sum to the principal and that no month stands twice, neither as two installments nor as one beside a 0.
#[track_caller]
fn show(loan: &Loan) -> String {
    assert_balanced(loan);
    let rows = loan.installments.iter();
    let mut months: Vec<(String, i64)> = rows
        .filter(|i| i.status != InstallmentStatus::Cancelled)
        .map(|i| (i.due_month.clone(), i.amount.halalas() / 100))
        .chain(loan.skipped_months.iter().map(|s| (s.month.clone(), 0)))
        .collect();
    months.sort();
    let twice = months.windows(2).any(|pair| pair[0].0 == pair[1].0);
    assert!(!twice, "a month stands twice: {months:?}");
    let text = months
        .iter()
        .map(|(month, sar)| format!("{}:{sar}", month.trim_start_matches("2027-")));
    text.collect::<Vec<_>>().join(" ")
}

#[track_caller]
fn refused<T: std::fmt::Debug>(result: Result<T, AppError>, field: &str, wanted: &str) {
    let error = result.unwrap_err();
    assert_eq!(
        (error.details[0].field.as_str(), code(&error)),
        (field, wanted)
    );
}

async fn recalculated(w: &World, run: Uuid) -> Option<i64> {
    payroll::runs::calculate_run(&w.payroll, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    payslip_line(w, run, w.senior, LINE).await
}

/// Whether the run asks for a new calculation.
async fn stale(w: &World, run: Uuid) -> bool {
    let run = payroll::runs::get(&w.payroll, &caller(&w.hr), run).await;
    run.unwrap().needs_recalculation
}

async fn send(w: &World, run: Uuid) {
    payroll::runs::review(&w.payroll, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
}

async fn number(w: &World, sql: &'static str, id: Uuid) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let read = sqlx::query_scalar(sql).bind(id).fetch_one(&mut *tx).await;
    tx.commit().await.unwrap();
    read.unwrap()
}

/// The company skips the payroll month `month`; the run, and what the month gave back.
async fn company_skips(w: &World, month: &str) -> (Uuid, PayrollSkipItems) {
    let input = PayrollRunInput {
        legal_entity_id: w.entity,
        month: month.to_owned(),
    };
    let run = create_run(&w.payroll, &caller(&w.hr), &meta(), &input).await;
    let run = run.unwrap().id;
    let released = skip_run(w, run).await;
    (run, released)
}

async fn skip_run(w: &World, run: Uuid) -> PayrollSkipItems {
    let input = PayrollRunSkipInput {
        reason: "Paid by the system beside this one.".to_owned(),
        wages_paid_outside: true,
    };
    payroll::month_order::skip(&w.payroll, &caller(&w.hr), &meta(), run, &input)
        .await
        .unwrap()
        .released
}

async fn paid_outside(w: &World, run: Uuid, items: &PayrollSkipItems) -> Result<(), AppError> {
    let mut found = items.items.iter();
    let item = found.find(|i| i.kind == PayrollSkipItemKind::LoanInstallment);
    let input = PayrollSkipItemCloseInput {
        outcome: PayrollSkipItemOutcome::SettledOutside,
        reason: "Taken by the system beside this one.".to_owned(),
    };
    let item = item.unwrap().id.unwrap();
    payroll::skip_items::close(&w.payroll, &caller(&w.hr), &meta(), run, item, &input)
        .await
        .map(|_| ())
}

#[tokio::test]
async fn months_are_skipped_ahead_and_taken_back_without_a_gap() {
    let w = world().await;
    let loan = loan(&w, 6, "2027-01").await;
    // Two months that are not next to each other, before any run exists (K9); a third one passes the yearly limit of 2.
    let loan = skip(&w, &loan, "2027-02").await.unwrap();
    let loan = skip(&w, &loan, "2027-05").await.unwrap();
    assert_eq!(
        show(&loan),
        "01:500 02:0 03:500 04:500 05:0 06:500 07:500 08:500"
    );
    let three = skip(&w, &loan, "2027-04").await.unwrap();
    assert_eq!(
        show(&three),
        "01:500 02:0 03:500 04:0 05:0 06:500 07:500 08:500 09:500"
    );
    let loan = undo(&w, &three, "2027-04").await.unwrap();

    // What the runs of these months deduct, one after the other.
    for (month, line) in [("2027-01", Some(50_000)), ("2027-02", None)] {
        let run = lock_month(&w, month).await;
        assert_eq!(payslip_line(&w, run, w.senior, LINE).await, line, "{month}");
    }
    // February is locked: its skip stays. May's goes, and the month added for February stands right behind June.
    let loan = loan_of(&w, loan.id).await;
    refused(undo(&w, &loan, "2027-02").await, "month", "MONTH_CLOSED");
    let loan = undo(&w, &loan, "2027-05").await.unwrap();
    assert_eq!(
        show(&loan),
        "01:500 02:0 03:500 04:500 05:500 06:500 07:500"
    );
    assert!(loan.skipped_months[0].can_undo);
    let march = calculated_run(&w, "2027-03").await;
    assert_eq!(payslip_line(&w, march, w.senior, LINE).await, Some(50_000));
    w.db.drop_database().await;
}

#[tokio::test]
async fn twelve_skips_in_one_loan_and_sixty_changes_of_a_long_one() {
    let w = world().await;
    let mut long = loan(&w, 24, "2027-01").await;
    let months = |from: i32, to: i32| {
        (from..=to).map(|n| format!("{}-{:02}", 2027 + (n - 1) / 12, (n - 1) % 12 + 1))
    };
    // Every second month of the first two years.
    for month in months(1, 24).step_by(2) {
        long = skip(&w, &long, &month).await.unwrap();
    }
    let read = loan_of(&w, long.id).await;
    show(&read);
    assert_eq!(read.skipped_months.len(), 12);
    let open: Vec<String> = months(1, 24)
        .skip(1)
        .step_by(2)
        .chain(months(25, 36))
        .collect();
    let due = |loan: &Loan| -> Vec<String> {
        let rows = loan.installments.iter();
        rows.filter(|i| i.status == InstallmentStatus::Scheduled)
            .map(|i| i.due_month.clone())
            .collect()
    };
    assert_eq!(due(&read), open);
    // One in the middle: it returns, the added months stay without a gap, the other eleven stay 0.
    let read = undo(&w, &read, "2028-01").await.unwrap();
    show(&read);
    assert_eq!(read.skipped_months.len(), 11);
    assert_eq!(due(&read).last().unwrap(), "2029-11");
    assert_eq!(due(&read).len(), 24);

    // q952-5: only the changed rows are written again, so 60 changes stay far from the limit of 2,000 rows.
    let mut sixty = paid(&w, 60 * 10_000, 60, "2027-01").await;
    for n in 0..60 {
        let month = format!("{}-{:02}", 2027 + n / 12, n % 12 + 1);
        let month = if n == 59 { "2027-01".to_owned() } else { month };
        sixty = amount(&w, &sixty, &month, 10_000 + 100 + i64::from(n))
            .await
            .unwrap();
        // Back again, so the last installment never runs out.
        if n % 2 == 1 {
            sixty = amount(&w, &sixty, &month, 10_000).await.unwrap();
        }
    }
    show(&sixty);
    let next = skip(&w, &sixty, "2027-06").await.unwrap();
    assert!(next.installments.iter().all(|i| i.seq < 300));
    w.db.drop_database().await;
}

#[tokio::test]
async fn one_amount_changes_and_the_last_installment_takes_the_difference() {
    let w = world().await;
    let loan = loan(&w, 4, "2027-03").await;
    let loan = amount(&w, &loan, "2027-04", 80_000).await.unwrap();
    assert_eq!(show(&loan), "03:500 04:800 05:500 06:200");
    let same = |field, wanted, result| refused::<Loan>(result, field, wanted);
    for (month, halalas, field, wanted) in [
        ("2027-03", 0, "amount", "ZERO_IS_SKIP"),
        ("2027-03", -1, "amount", "OUT_OF_RANGE"),
        ("2027-03", 50_000, "amount", "NOTHING_CHANGED"),
        ("2027-03", 200_001, "amount", "ABOVE_BALANCE"),
        ("2027-03", 70_000, "amount", "LAST_INSTALLMENT_TOO_SMALL"),
        ("2027-06", 30_000, "installment_seq", "LAST_INSTALLMENT"),
    ] {
        same(field, wanted, amount(&w, &loan, month, halalas).await);
    }
    // One halala stays for the last month: allowed.
    let least = amount(&w, &loan, "2027-03", 69_999).await.unwrap();
    assert_eq!(least.installments.last().unwrap().amount.halalas(), 1);
    let loan = amount(&w, &least, "2027-03", 50_000).await.unwrap();

    // A skipped month: the skip is undone first. The skip carries exactly the changed amount.
    let seq = seq_of(&loan, "2027-04");
    let skipped = skip(&w, &loan, "2027-04").await.unwrap();
    assert_eq!(show(&skipped), "03:500 04:0 05:500 06:200 07:800");
    let input = ChangeLoanMonthAmountInput {
        installment_seq: seq,
        amount: Money::from_halalas(10_000),
        reason: None,
        schedule_version: skipped.schedule_version,
    };
    let refusal = change_amount(&w.loans, &caller(&w.hr), &meta(), loan.id, &input).await;
    refused(refusal, "installment_seq", "MONTH_SKIPPED");
    let back = undo(&w, &skipped, "2027-04").await.unwrap();
    assert_eq!(show(&back), "03:500 04:800 05:500 06:200");
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_calculated_run_lets_the_installment_go_and_asks_for_a_new_calculation() {
    let w = world().await;
    let loan = loan(&w, 3, "2027-03").await;
    let march = calculated_run(&w, "2027-03").await;
    assert_eq!(payslip_line(&w, march, w.senior, LINE).await, Some(50_000));
    let loan = skip(&w, &loan_of(&w, loan.id).await, "2027-03")
        .await
        .unwrap();
    assert_eq!(show(&loan), "03:0 04:500 05:500 06:500");
    assert_eq!(loan.in_payroll.halalas(), 0);
    assert!(stale(&w, march).await);
    assert_eq!(recalculated(&w, march).await, None);

    // Taken back while March is only calculated: March deducts it again. April's run, calculated by the release before
    // S5 beside an open March, holds its own month and stays right.
    let april = calculated_run(&w, "2027-04").await;
    let loan = undo(&w, &loan, "2027-03").await.unwrap();
    assert_eq!(show(&loan), "03:500 04:500 05:500");
    assert!(stale(&w, march).await);
    assert_eq!(recalculated(&w, march).await, Some(50_000));
    assert_eq!(recalculated(&w, april).await, Some(50_000));

    // The amount changes in March; May, the last installment, is held by its own calculated run: it lets it go too.
    let may = calculated_run(&w, "2027-05").await;
    assert_eq!(payslip_line(&w, may, w.senior, LINE).await, Some(50_000));
    let loan = amount(&w, &loan_of(&w, loan.id).await, "2027-03", 60_000)
        .await
        .unwrap();
    assert_eq!(show(&loan), "03:600 04:500 05:400");
    for (run, line) in [(march, 60_000), (april, 50_000), (may, 40_000)] {
        assert_eq!(recalculated(&w, run).await, Some(line));
        assert!(!stale(&w, run).await);
    }
    // The loan, the payslip and the run show the same.
    let read = loan_of(&w, loan.id).await;
    assert_eq!(read.in_payroll.halalas(), 150_000);
    w.db.drop_database().await;
}

#[tokio::test]
async fn what_a_sent_run_holds_is_refused_and_later_months_are_free() {
    let w = world().await;
    let loan = loan(&w, 4, "2027-03").await;
    let march = calculated_run(&w, "2027-03").await;
    send(&w, march).await;
    let held = loan_of(&w, loan.id).await;
    let unchanged = async || {
        let now = loan_of(&w, held.id).await;
        assert_eq!(now.installments, held.installments);
        assert_eq!(now.schedule_version, held.schedule_version);
    };
    refused(
        skip(&w, &held, "2027-03").await,
        "installment_seq",
        "IN_PAYROLL",
    );
    let changed = amount(&w, &held, "2027-03", 40_000).await;
    refused(changed, "installment_seq", "IN_PAYROLL");
    unchanged().await;
    assert!(!stale(&w, march).await);

    // A later free month of the same loan, while March is sent (q950-1).
    let loan = skip(&w, &held, "2027-04").await.unwrap();
    let loan = amount(&w, &loan, "2027-05", 60_000).await.unwrap();
    assert_eq!(show(&loan), "03:500 04:0 05:600 06:500 07:400");
    let loan = undo(&w, &loan, "2027-04").await.unwrap();
    assert_eq!(show(&loan), "03:500 04:500 05:600 06:400");
    assert_eq!(run_status(&w, march).await, RunStatus::Reviewed);
    assert!(!stale(&w, march).await);

    // The last installment held by a sent run takes no difference: refused as a whole.
    let april = calculated_run(&w, "2027-04").await;
    calculated_run(&w, "2027-05").await;
    let june = calculated_run(&w, "2027-06").await;
    assert_eq!(payslip_line(&w, june, w.senior, LINE).await, Some(40_000));
    send(&w, june).await;
    let before = loan_of(&w, loan.id).await;
    let changed = amount(&w, &before, "2027-04", 45_000).await;
    refused(changed, "installment_seq", "IN_PAYROLL");
    assert!(!stale(&w, april).await);
    // Nor is an installment put into the month of a sent run without one: July follows June.
    let july = calculated_run(&w, "2027-07").await;
    send(&w, july).await;
    refused(skip(&w, &before, "2027-04").await, "month", "MONTH_CLOSED");
    let now = loan_of(&w, loan.id).await;
    assert_eq!(now.installments, before.installments);
    w.db.drop_database().await;
}

/// q950-1 with an undo: the months behind the added one move earlier, so none of them may be held by a sent run.
#[tokio::test]
async fn an_undo_that_would_move_what_a_sent_run_holds_is_refused() {
    let w = world().await;
    let loan = loan(&w, 3, "2027-03").await;
    let loan = skip(&w, &loan, "2027-03").await.unwrap();
    let loan = skip(&w, &loan, "2027-04").await.unwrap();
    assert_eq!(show(&loan), "03:0 04:0 05:500 06:500 07:500");
    let march = calculated_run(&w, "2027-03").await;
    calculated_run(&w, "2027-05").await;
    let june = calculated_run(&w, "2027-06").await;
    let july = calculated_run(&w, "2027-07").await;
    assert_eq!(payslip_line(&w, july, w.senior, LINE).await, Some(50_000));
    send(&w, july).await;
    let loan = loan_of(&w, loan.id).await;
    refused(
        undo(&w, &loan, "2027-03").await,
        "installment_seq",
        "IN_PAYROLL",
    );
    let same = loan_of(&w, loan.id).await;
    assert_eq!(same.installments, loan.installments);
    assert_eq!(same.skipped_months, loan.skipped_months);
    // March's added month is in a sent run too; April has no run, and later ones exist.
    send(&w, june).await;
    let loan = loan_of(&w, loan.id).await;
    refused(
        undo(&w, &loan, "2027-03").await,
        "installment_seq",
        "IN_PAYROLL",
    );
    refused(undo(&w, &loan, "2027-04").await, "month", "MONTH_PASSED");
    assert!(!stale(&w, march).await);
    w.db.drop_database().await;
}

/// Who may, who did it, two people at once, the consent, the end of service, a closed loan.
#[tokio::test]
async fn the_rules_of_every_action() {
    let w = world().await;
    let loan = loan(&w, 4, "2027-03").await;
    for who in [&w.staff, &w.officer] {
        let error = skip_as(&w, who, &loan, "2027-03").await.unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden);
    }
    let own = own_paid_loan(&w).await;
    refused(skip(&w, &own, "2027-03").await, "loan_id", "OWN_LOAN");
    refused(
        amount(&w, &own, "2027-03", 90_000).await,
        "loan_id",
        "OWN_LOAN",
    );

    // Two people at once: one is saved, the other reads STALE.
    let (one, two) = tokio::join!(
        skip(&w, &loan, "2027-03"),
        skip_as(&w, &w.owner, &loan, "2027-05")
    );
    assert!(one.is_ok() != two.is_ok(), "{one:?} {two:?}");
    let lost = one.as_ref().err().or(two.as_ref().err()).unwrap();
    assert_eq!(code(lost), "STALE");
    let saved = one.or(two).unwrap();
    let month = saved.skipped_months[0].month.clone();
    let loan = undo(&w, &saved, &month).await.unwrap();
    let loan = skip(&w, &loan, "2027-04").await.unwrap();
    let id = loan.skipped_months[0].id;
    let loan = undo(&w, &loan, "2027-04").await.unwrap();
    refused(undo_id(&w, &loan, id).await, "skip_id", "ALREADY_UNDONE");
    let none = undo_id(&w, &loan, Uuid::now_v7()).await.unwrap_err();
    assert_eq!(none.code, ErrorCode::NotFound);

    // K10: the answer and the read name the person; the employee himself sees the day, not the name.
    let loan = amount(&w, &loan, "2027-03", 60_000).await.unwrap();
    let loan = skip(&w, &loan, "2027-04").await.unwrap();
    let read = loan_of(&w, loan.id).await;
    for seen in [&loan, &read] {
        let skipped_by = seen.skipped_months[0].skipped_by.as_ref();
        assert_eq!(skipped_by.unwrap().id, w.junior);
        let last = seen.last_month_change.as_ref().unwrap();
        assert_eq!(last.kind, LoanEventKind::MonthSkipped);
        assert_eq!(last.by.as_ref().unwrap().id, w.junior);
    }
    let his = loans::loans::get(&w.loans, &caller(&w.staff), loan.id)
        .await
        .unwrap();
    assert_eq!(show(&his), show(&loan));
    let named = &his.skipped_months[0];
    assert_eq!(
        (named.month.as_str(), &named.skipped_by),
        ("2027-04", &None)
    );
    assert_eq!(his.last_month_change.unwrap().by, None);
    for (who, names) in [(&w.hr, true), (&w.staff, false)] {
        let timeline = loans::timeline::timeline(&w.loans, &caller(who), loan.id)
            .await
            .unwrap();
        for kind in [
            LoanEventKind::MonthSkipped,
            LoanEventKind::SkipUndone,
            LoanEventKind::AmountChanged,
        ] {
            let entry = timeline.items.iter().rfind(|e| e.kind == kind).unwrap();
            assert_eq!(entry.actor.is_some(), names, "{kind:?}");
        }
        let changed = timeline.items.iter().find(|e| e.amount_before.is_some());
        assert_eq!(
            changed.unwrap().amount_before,
            Some(Money::from_halalas(50_000))
        );
    }
    let audited = "SELECT count(*) FROM audit_events WHERE entity_id = $1 AND action IN \
                   ('loans.loan.skip_month', 'loans.loan.undo_skip', 'loans.loan.change_amount')";
    assert_eq!(number(&w, audited, loan.id).await, 6);
    let (hr, m) = (caller(&w.hr), meta());
    let pdf = loans::statement::pdf(&w.loans, &hr, &m, loan.id, StatementLanguage::Ar).await;
    assert!(pdf.unwrap().bytes.starts_with(b"%PDF"));

    // T-0228: a month above a tenth of the wage (1,300) needs his consent; nothing is saved.
    let loan = amount(&w, &loan, "2027-03", 10_000).await.unwrap();
    needs_consent(&amount(&w, &loan, "2027-05", 130_100).await.unwrap_err());
    assert_eq!(
        loan_of(&w, loan.id).await.schedule_version,
        loan.schedule_version
    );
    let loan = amount(&w, &loan, "2027-03", 60_000).await.unwrap();
    let long = SkipLoanMonthInput {
        installment_seq: seq_of(&loan, "2027-05"),
        reason: Some("x".repeat(301)),
        schedule_version: loan.schedule_version,
    };
    let refusal = skip_month(&w.loans, &caller(&w.hr), &meta(), loan.id, &long).await;
    refused(refusal, "reason", "TOO_LONG");

    // The added month would fall after the end of service.
    end_service(&w, "2027-07-20").await;
    let loan = loan_of(&w, loan.id).await;
    assert_eq!(show(&loan), "03:600 04:0 05:500 06:400 07:500");
    refused(
        skip(&w, &loan, "2027-05").await,
        "installment_seq",
        "AFTER_EXIT",
    );

    // A closed loan keeps its whole schedule and takes no change.
    loans::loans::settle_early(&w.loans, &caller(&w.hr), &meta(), loan.id)
        .await
        .unwrap();
    let done = loan_of(&w, loan.id).await;
    assert_eq!(done.stage, LoanStage::Repaid);
    assert_eq!(show(&done), "03:600 04:0 05:500 06:400 07:500");
    let seq = done.installments.last().unwrap().seq;
    let version = done.schedule_version;
    let wanted = SkipLoanMonthInput {
        installment_seq: seq,
        reason: None,
        schedule_version: version,
    };
    refused(
        skip_month(&w.loans, &hr, &m, loan.id, &wanted).await,
        "status",
        "NOT_ACTIVE",
    );
    refused(undo(&w, &done, "2027-04").await, "status", "NOT_ACTIVE");
    let wanted = ChangeLoanMonthAmountInput {
        installment_seq: seq,
        amount: Money::from_halalas(100),
        reason: None,
        schedule_version: version,
    };
    refused(
        change_amount(&w.loans, &hr, &m, loan.id, &wanted).await,
        "status",
        "NOT_ACTIVE",
    );
    w.db.drop_database().await;
}

async fn end_service(w: &World, day: &'static str) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET status = 'INACTIVE', end_date = $2::date WHERE id = $1")
        .bind(w.senior)
        .bind(day)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// A postponement is a skipped month that used the yearly limit; its undo gives the count back (q948-3). A skip by the
/// officer never counts.
#[tokio::test]
async fn an_undone_postponement_gives_its_count_back() {
    let w = world().await;
    let mut loan = loan(&w, 6, "2027-03").await;
    let postpone = async |loan: &Loan, month: &str| {
        let input = PostponeInput {
            installment_seqs: vec![seq_of(loan, month)],
            reason: "Synthetic postpone reason".to_owned(),
            schedule_version: loan.schedule_version,
        };
        loans::lifecycle::postpone(&w.loans, &caller(&w.hr), &meta(), loan.id, &input).await
    };
    for month in ["2027-03", "2027-04"] {
        loan = skip(&w, &loan, month).await.unwrap();
    }
    for month in ["2027-05", "2027-06"] {
        loan = postpone(&loan, month).await.unwrap();
    }
    loan = loan_of(&w, loan.id).await;
    let counted: Vec<bool> = loan.skipped_months.iter().map(|s| s.counted).collect();
    assert_eq!(counted, [false, false, true, true]);
    assert_eq!(
        show(&loan),
        "03:0 04:0 05:0 06:0 07:500 08:500 09:500 10:500 11:500 12:500"
    );
    let over = postpone(&loan, "2027-07").await;
    refused(over, "installment_seqs", "POSTPONE_LIMIT");
    // An officer's undo gives nothing back.
    loan = undo(&w, &loan, "2027-03").await.unwrap();
    let over = postpone(&loan, "2027-07").await;
    refused(over, "installment_seqs", "POSTPONE_LIMIT");
    loan = undo(&w, &loan, "2027-05").await.unwrap();
    assert_eq!(
        show(&loan),
        "03:500 04:0 05:500 06:0 07:500 08:500 09:500 10:500"
    );
    loan = postpone(&loan, "2027-07").await.unwrap();

    // A new plan puts an installment into a skipped month: it shows the installment, no 0 beside it.
    let loan = reschedule_from(&w, &loan, "2027-04").await.unwrap();
    assert_eq!(show(&loan), "04:1000 05:1000 06:1000");
    assert!(loan_of(&w, loan.id).await.skipped_months.is_empty());
    w.db.drop_database().await;
}

/// A calculation that runs now is never waited for; a trial run and the run of another pay group say nothing.
#[tokio::test]
async fn busy_trial_and_other_group_runs() {
    let w = world().await;
    let trial = PayrollRunInput {
        legal_entity_id: w.entity,
        month: "2027-05".to_owned(),
    };
    let trial = payroll::trial::create(&w.payroll, &caller(&w.hr), &meta(), &trial)
        .await
        .unwrap()
        .id;
    let loan = loan(&w, 4, "2027-03").await;
    // The trial shows the arrears and its own month, and holds nothing.
    assert_eq!(recalculated(&w, trial).await, Some(150_000));
    assert_eq!(loan_of(&w, loan.id).await.in_payroll.halalas(), 0);
    let loan = skip(&w, &loan, "2027-03").await.unwrap();
    assert!(stale(&w, trial).await);
    // Case C: March has no run and only a trial run stands in a later month, so the undo still works.
    let loan = undo(&w, &loan, "2027-03").await.unwrap();
    payroll::run_delete::delete(&w.payroll, &caller(&w.hr), &meta(), trial)
        .await
        .unwrap();

    // Case D: another pay group's sent run of April, and its busy one, are nothing to this loan.
    let group = PayGroupInput {
        legal_entity_id: w.entity,
        name_ar: "فرع تجريبي".to_owned(),
        name_en: None,
    };
    let hr = caller(&w.hr);
    let group = payroll::pay_groups::create(&w.payroll, &hr, &meta(), &group)
        .await
        .unwrap()
        .id;
    let placed = PayGroupMemberInput {
        employee_id: w.junior,
        from_month: "2027-04".to_owned(),
    };
    payroll::pay_groups::place(&w.payroll, &hr, &meta(), group, &placed)
        .await
        .unwrap();
    let april = PayGroupRunInput {
        month: "2027-04".to_owned(),
        is_trial: false,
    };
    let other = payroll::pay_groups::create_run(&w.payroll, &hr, &meta(), group, &april)
        .await
        .unwrap()
        .id;
    payroll::runs::calculate_run(&w.payroll, &hr, &meta(), other)
        .await
        .unwrap();
    send(&w, other).await;
    let busy = hold_run(&w, other).await;
    let loan = skip(&w, &loan, "2027-04").await.unwrap();
    let loan = undo(&w, &loan, "2027-04").await.unwrap();
    busy.commit().await.unwrap();

    // Case F: his own run is being worked on: an answer at once, nothing saved.
    let march = calculated_run(&w, "2027-03").await;
    let loan = loan_of(&w, loan.id).await;
    let busy = hold_run(&w, march).await;
    let answered = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        skip(&w, &loan, "2027-04"),
    );
    refused(answered.await.unwrap(), "month", "PAYROLL_BUSY");
    busy.commit().await.unwrap();
    assert_eq!(loan_of(&w, loan.id).await.installments, loan.installments);
    w.db.drop_database().await;
}

/// A calculation and a skip at the same moment: the run locks first in both, so nobody waits for ever, and the run
/// never keeps a deduction the loan does not have.
#[tokio::test]
async fn a_calculation_and_a_skip_at_the_same_moment() {
    let w = world().await;
    let mut loan = loan(&w, 3, "2027-03").await;
    let march = calculated_run(&w, "2027-03").await;
    for _ in 0..6 {
        loan = loan_of(&w, loan.id).await;
        let hr = caller(&w.hr);
        let m = meta();
        let calculate = payroll::runs::calculate_run(&w.payroll, &hr, &m, march);
        let (calculated, skipped) =
            tokio::time::timeout(std::time::Duration::from_secs(30), async {
                tokio::join!(calculate, skip(&w, &loan, "2027-03"))
            })
            .await
            .unwrap();
        calculated.unwrap();
        let now = loan_of(&w, loan.id).await;
        show(&now);
        let line = payslip_line(&w, march, w.senior, LINE).await;
        match skipped {
            Ok(_) => assert!(line.is_none() || stale(&w, march).await),
            Err(error) => assert_eq!(code(&error), "PAYROLL_BUSY"),
        }
        if !now.skipped_months.is_empty() {
            assert_eq!(recalculated(&w, march).await, None);
            undo(&w, &loan_of(&w, loan.id).await, "2027-03")
                .await
                .unwrap();
            assert_eq!(recalculated(&w, march).await, Some(50_000));
        }
    }
    w.db.drop_database().await;
}

/// The loan is paid out after its first month was locked: the whole open schedule moves later, and a month the company
/// skipped in it moves with it.
#[tokio::test]
async fn a_late_payout_moves_the_skipped_months_too() {
    let w = world().await;
    lock_december(&w).await;
    let loan = approved(&w, &w.staff, &input(None, 200_000, 4, "2027-01")).await;
    // As the company's skip of February leaves it.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    loans::postpone_month(&mut tx, &[w.senior], date(2027, 2, 1), None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        show(&loan_of(&w, loan.id).await),
        "01:500 02:0 03:500 04:500 05:500"
    );
    let january = calculated_run(&w, "2027-01").await;
    approve_run(&w, january).await;
    payroll::runs::lock(&w.payroll, &caller(&w.hr), &meta(), january)
        .await
        .unwrap();
    pay(&w, loan.id).await.unwrap();
    // February is the first open month now.
    let loan = loan_of(&w, loan.id).await;
    assert_eq!(show(&loan), "02:500 03:0 04:500 05:500 06:500");
    let loan = undo(&w, &loan, "2027-03").await.unwrap();
    assert_eq!(show(&loan), "02:500 03:500 04:500 05:500");
    w.db.drop_database().await;
}

/// K11: the company skips a payroll month. One installment moves to one added month; everything else stays.
#[tokio::test]
async fn a_payroll_month_the_company_skips_moves_one_installment() {
    let w = world().await;
    let loan = loan(&w, 5, "2027-01").await;
    let loan = skip(&w, &loan, "2027-03").await.unwrap();
    let loan = amount(&w, &loan, "2027-04", 70_000).await.unwrap();
    assert_eq!(show(&loan), "01:500 02:500 03:0 04:700 05:500 06:300");
    let (january, _) = company_skips(&w, "2027-01").await;
    let loan = loan_of(&w, loan.id).await;
    let after = "01:0 02:500 03:0 04:700 05:500 06:300 07:500";
    assert_eq!(show(&loan), after);
    // Who skipped the payroll month stands on the loan too.
    let by = loan.skipped_months[0].skipped_by.as_ref().unwrap();
    assert_eq!(by.id, w.junior);
    assert_eq!(notices(&w, &w.staff, "LOAN_CARRIED").await, 1);
    assert_eq!(notices(&w, &w.staff, "LOAN_SHIFTED").await, 0);

    // While the month is skipped the loan's skip stays. Opened again, nothing moves by itself.
    refused(undo(&w, &loan, "2027-01").await, "month", "MONTH_CLOSED");
    let open = async || {
        payroll::month_order::unskip(&w.payroll, &caller(&w.hr), &meta(), january)
            .await
            .unwrap()
    };
    open().await;
    assert_eq!(show(&loan_of(&w, loan.id).await), after);
    // Skipped again: the month is 0 already, so no second month is added.
    skip_run(&w, january).await;
    let again = loan_of(&w, loan.id).await;
    assert_eq!(show(&again), after);
    assert_eq!(again.schedule_version, loan.schedule_version);
    // Open again, the officer takes the loan's skip back, and January deducts.
    open().await;
    let loan = undo(&w, &again, "2027-01").await.unwrap();
    assert_eq!(show(&loan), "01:500 02:500 03:0 04:700 05:500 06:300");
    assert_eq!(recalculated(&w, january).await, Some(50_000));
    w.db.drop_database().await;
}

/// The company skips a month that is 0 on the loan already: nothing moves. Skipping the smaller last month adds the
/// same smaller amount.
#[tokio::test]
async fn a_month_that_is_zero_already_moves_nothing_when_the_company_skips_it() {
    let w = world().await;
    let loan = paid(&w, 100_100, 3, "2027-01").await;
    let last = loan.installments[2].amount.halalas();
    assert_ne!(last, loan.installments[0].amount.halalas());
    let loan = skip(&w, &loan, "2027-01").await.unwrap();
    company_skips(&w, "2027-01").await;
    let same = loan_of(&w, loan.id).await;
    assert_eq!(same.installments, loan.installments);
    assert_eq!(same.schedule_version, loan.schedule_version);
    // March is the smaller (or larger) last one of the first plan; April the month added for January.
    let loan = skip(&w, &same, "2027-03").await.unwrap();
    let added = loan.installments.iter().find(|i| i.due_month == "2027-05");
    assert_eq!(added.unwrap().amount.halalas(), last);
    show(&loan);
    w.db.drop_database().await;
}

/// q952-2, from the skip to the last run: the company skips January, its installment was taken outside, and no later run
/// takes it, not even the one of the added month.
#[tokio::test]
async fn an_installment_paid_outside_is_never_deducted_again() {
    let w = world().await;
    let loan = loan(&w, 3, "2027-01").await;
    let (january, items) = company_skips(&w, "2027-01").await;
    assert_eq!(
        show(&loan_of(&w, loan.id).await),
        "01:0 02:500 03:500 04:500"
    );
    // The run of the added month holds it already: it lets it go and is calculated again.
    let april = calculated_run(&w, "2027-04").await;
    paid_outside(&w, january, &items).await.unwrap();
    assert!(stale(&w, april).await);
    payroll::run_delete::delete(&w.payroll, &caller(&w.hr), &meta(), april)
        .await
        .unwrap();
    let settled = loan_of(&w, loan.id).await;
    assert_eq!(show(&settled), "01:0 02:500 03:500 04:500");
    assert_eq!(settled.outstanding.halalas(), 100_000);
    let late = undo(&w, &settled, "2027-01").await;
    refused(late, "skip_id", "UNDO_TOO_LATE");
    for (month, line) in [("2027-02", Some(50_000)), ("2027-03", Some(50_000))] {
        let run = lock_month(&w, month).await;
        assert_eq!(payslip_line(&w, run, w.senior, LINE).await, line, "{month}");
    }
    let done = loan_of(&w, loan.id).await;
    assert_eq!(done.stage, LoanStage::Repaid);
    assert_eq!(done.outstanding.halalas(), 0);
    let april = lock_month(&w, "2027-04").await;
    assert_eq!(payslip_line(&w, april, w.senior, LINE).await, None);
    w.db.drop_database().await;
}

/// q948-8: a change of the loan after the company's skip. "Paid outside" is refused and moves nothing.
#[tokio::test]
async fn paid_outside_is_refused_once_the_loan_changed_after_the_skip() {
    let w = world().await;
    let mut loan = loan(&w, 4, "2027-01").await;
    let (january, items) = company_skips(&w, "2027-01").await;
    loan = loan_of(&w, loan.id).await;
    let skipped = skip(&w, &loan, "2027-02").await.unwrap();
    let refusal = async |loan: &Loan| {
        let answer = paid_outside(&w, january, &items).await;
        refused(answer, "item", "NOT_WAITING");
        assert_eq!(loan_of(&w, loan.id).await.installments, loan.installments);
    };
    refusal(&skipped).await;
    let undone = undo(&w, &skipped, "2027-02").await.unwrap();
    refusal(&undone).await;
    let changed = amount(&w, &undone, "2027-02", 60_000).await.unwrap();
    refusal(&changed).await;
    w.db.drop_database().await;
}

/// q952-4: the month added by a company skip lies after the end of service; the final settlement takes it as today.
#[tokio::test]
async fn a_month_added_after_the_end_of_service_is_in_the_final_settlement() {
    let w = world().await;
    let loan = loan(&w, 2, "2027-01").await;
    end_service(&w, "2027-02-20").await;
    company_skips(&w, "2027-01").await;
    let loan = loan_of(&w, loan.id).await;
    assert_eq!(show(&loan), "01:0 02:500 03:500");
    assert!(loan.ends_after_exit);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let left = loans::settlement::outstanding_of(&mut tx, w.senior)
        .await
        .unwrap();
    assert_eq!((left.free, left.in_payroll), (100_000, 0));
    tx.commit().await.unwrap();
    w.db.drop_database().await;
}
