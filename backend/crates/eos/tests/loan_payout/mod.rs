//! T-0279 S5, migration 0132: a loan paid out with the payroll run against a real PostgreSQL. In every case the loan is either
//! still to be paid or paid: never both, never lost, and on one payslip at most. Synthetic data only.

use super::*;
use kernel::{AppError, PageRequest};
use loans::run_payout::{self, LoanPayoutWayInput};
use loans::types::{self, LoanPayoutWay, LoanType, LoanTypeInput, LoanTypePatch};
use payroll::pay_groups::{PayGroupInput, PayGroupMemberInput, PayGroupRunInput};
use payroll::payments::{SalaryPaymentInput, SalaryPaymentTarget, SalaryPaymentUndoInput};
use payroll::payslips::Payslip;
use payroll::reopen::PayrollRunReopenInput;

const LINE: &str = "LOAN_PAYOUT";
const TAKEN: &str = "LOAN_INSTALLMENT";

async fn car_type(w: &World, ways: &[LoanPayoutWay]) -> LoanType {
    let input = LoanTypeInput {
        kind: None,
        name_ar: "سلفة سيارة".into(),
        name_en: "Car loan".into(),
        description: None,
        payout_ways: Some(ways.to_vec()),
        default_payout: None,
    };
    types::create(&w.loans, &caller(&w.hr), &meta(), &input)
        .await
        .unwrap()
}

const BOTH: [LoanPayoutWay; 2] = [LoanPayoutWay::InRun, LoanPayoutWay::Outside];

fn of(item: &LoanType, principal: i64, count: i32, first: &str) -> LoanInput {
    LoanInput {
        kind: item.kind,
        loan_type_id: Some(item.id),
        ..input(None, principal, count, first)
    }
}

async fn way(w: &World, who: &Principal, loan: Uuid, way: LoanPayoutWay) -> Result<Loan, AppError> {
    let input = LoanPayoutWayInput {
        payout_way: way,
        payout_due_on: None,
    };
    run_payout::set_way(&w.loans, &caller(who), &meta(), loan, input).await
}

#[track_caller]
fn refused<T: std::fmt::Debug>(result: Result<T, AppError>, field: &str, wanted: &str) {
    let error = result.unwrap_err();
    let found = error
        .details
        .iter()
        .any(|d| (d.field.as_str(), d.code.as_str()) == (field, wanted));
    assert!(found, "{field} {wanted}: {:?}", error.details);
}

async fn calculate(w: &World, run: Uuid) {
    payroll::runs::calculate_run(&w.payroll, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
}

async fn slip(w: &World, run: Uuid, employee: Uuid) -> Payslip {
    let page = PageRequest::new(None, None).unwrap();
    let all = payroll::payslips::list(&w.payroll, &caller(&w.owner), run, &page).await;
    let mut all = all.unwrap().items.into_iter();
    all.find(|slip| slip.employee_id == employee).unwrap()
}

async fn stale(w: &World, run: Uuid) -> bool {
    let run = payroll::runs::get(&w.payroll, &caller(&w.hr), run).await;
    run.unwrap().needs_recalculation
}

async fn lock(w: &World, run: Uuid) -> Result<RunStatus, AppError> {
    payroll::runs::lock(&w.payroll, &caller(&w.hr), &meta(), run)
        .await
        .map(|run| run.status)
}

async fn target(w: &World, run: Uuid, employee: Uuid) -> SalaryPaymentTarget {
    let list = payroll::payments::list(&w.payroll, &caller(&w.hr), run).await;
    let mut items = list.unwrap().items.into_iter();
    let item = items.find(|i| i.employee.employee_id == employee).unwrap();
    SalaryPaymentTarget {
        payslip_id: item.payslip_id,
        expected_version: item.version,
    }
}

async fn pay_salary_with(w: &World, run: Uuid, key: Uuid) -> Result<(), AppError> {
    let input = SalaryPaymentInput {
        payslips: vec![target(w, run, w.senior).await],
        paid_on: civil(2026, 12, 11),
        method: PayoutMethod::BankTransfer,
        reference: Some("SYN-77".into()),
        method_reason: None,
        note: None,
        idempotency_key: key,
    };
    payroll::payments::record(&w.payroll, &caller(&w.hr), &meta(), run, &input)
        .await
        .map(|_| ())
}

async fn pay_salary(w: &World, run: Uuid) -> Result<(), AppError> {
    pay_salary_with(w, run, Uuid::now_v7()).await
}

async fn undo_salary(w: &World, run: Uuid) -> Result<(), AppError> {
    let input = SalaryPaymentUndoInput {
        payslips: vec![target(w, run, w.senior).await],
        reason: "The bank sent it back.".into(),
        idempotency_key: Uuid::now_v7(),
    };
    payroll::payments::undo(&w.payroll, &caller(&w.hr), &meta(), run, &input)
        .await
        .map(|_| ())
}

/// The loan is what `stage` says, its schedule is whole, and at most one payslip carries it: none, or that of its run.
async fn is(w: &World, loan: Uuid, stage: LoanStage, run: Option<Uuid>) -> Loan {
    let now = loan_of(w, loan).await;
    if !matches!(stage, LoanStage::Cancelled | LoanStage::Rejected) {
        assert_balanced(&now);
    }
    assert_eq!((now.stage, now.payout_run_id), (stage, run));
    let paid = matches!(stage, LoanStage::Repaying | LoanStage::Repaid);
    assert_eq!(now.disbursement.is_some(), paid);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let on: Vec<Uuid> = sqlx::query_scalar(
        "SELECT p.run_id FROM payroll_payslips p JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id \
         WHERE NOT r.is_trial AND NOT r.needs_recalculation AND p.facts->'sources' @> \
           jsonb_build_array(jsonb_build_object('record_id', $1::text, 'code', 'LOAN_PAYOUT'))",
    )
    .bind(loan)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(
        on,
        run.into_iter().collect::<Vec<_>>(),
        "payslips with the loan"
    );
    now
}

fn months(loan: &Loan) -> Vec<&str> {
    let open = loan.installments.iter();
    open.map(|i| i.due_month.as_str()).collect()
}

#[tokio::test]
async fn the_way_comes_from_the_type_and_changes_until_the_loan_is_paid() {
    let w = world().await;
    // The ready type: by hand, and nothing else.
    let by_hand = approved(&w, &w.staff, &input(None, 20_000, 1, "2027-01")).await;
    assert_eq!(by_hand.payout_way, LoanPayoutWay::Outside);
    assert_eq!(by_hand.payout_ways, [LoanPayoutWay::Outside]);
    let in_run = LoanPayoutWay::InRun;
    refused(
        way(&w, &w.hr, by_hand.id, in_run).await,
        "payout_way",
        "NOT_ALLOWED",
    );

    // The type takes another way: the loan that was there stays as it was (q998-4), a new one starts with it.
    let ready = types::list(&w.loans, &caller(&w.hr), Default::default())
        .await
        .unwrap()
        .items[0]
        .clone();
    let patch = LoanTypePatch {
        expected_version: ready.version,
        payout_ways: Some(BOTH.to_vec()),
        default_payout: Some(in_run),
        ..Default::default()
    };
    types::update(&w.loans, &caller(&w.hr), &meta(), ready.id, &patch)
        .await
        .unwrap();
    let december = calculated_run(&w, "2026-12").await;
    let old = is(&w, by_hand.id, LoanStage::AwaitingPayout, None).await;
    assert_eq!(old.payout_way, LoanPayoutWay::Outside);
    assert_eq!(payslip_line(&w, december, w.senior, LINE).await, None);
    pay(&w, by_hand.id).await.unwrap();
    refused(
        way(&w, &w.hr, by_hand.id, in_run).await,
        "status",
        "NOT_AWAITING_PAYOUT",
    );

    // Changed while it waits for the approval, there and back; nobody without the right, nobody for himself.
    let asked = loans::loans::request(
        &w.loans,
        &caller(&w.staff),
        &meta(),
        &input(None, 30_000, 1, "2027-02"),
    )
    .await
    .unwrap();
    assert_eq!(
        (asked.payout_way, asked.payout_ways.as_slice()),
        (in_run, &BOTH[..])
    );
    for outsider in [&w.staff, &w.officer] {
        let result = way(&w, outsider, asked.id, LoanPayoutWay::Outside).await;
        assert_eq!(result.unwrap_err().code, ErrorCode::Forbidden);
    }
    let changed = way(&w, &w.hr, asked.id, LoanPayoutWay::Outside)
        .await
        .unwrap();
    assert_eq!(changed.payout_way, LoanPayoutWay::Outside);
    way(&w, &w.hr, asked.id, LoanPayoutWay::Outside)
        .await
        .unwrap();
    way(&w, &w.hr, asked.id, in_run).await.unwrap();
    let own = LoanInput {
        employee_id: Some(w.junior),
        ..input(None, 10_000, 1, "2027-02")
    };
    let own = loans::loans::request(&w.loans, &caller(&w.owner), &meta(), &own)
        .await
        .unwrap();
    refused(
        way(&w, &w.hr, own.id, LoanPayoutWay::Outside).await,
        "loan_id",
        "OWN_LOAN",
    );

    // By hand is refused while the run is its way. The history and the trail know each change once.
    let engine = &w.loans.approvals;
    decide_all(
        engine,
        &w,
        asked.approval_request_id.unwrap(),
        &[&w.hr, &w.owner],
    )
    .await;
    drain(&w).await;
    refused(pay(&w, asked.id).await, "status", "PAID_IN_RUN");
    let story = loans::timeline::timeline(&w.loans, &caller(&w.hr), asked.id)
        .await
        .unwrap();
    let kinds: Vec<_> = story.items.iter().map(|i| i.kind).collect();
    let (out, back) = (
        LoanEventKind::PayoutSetOutside,
        LoanEventKind::PayoutSetInRun,
    );
    assert_eq!(kinds.iter().filter(|k| **k == out).count(), 1);
    assert_eq!(kinds.iter().filter(|k| **k == back).count(), 1);
    let sql = "SELECT count(*) FROM audit_events WHERE action = 'loans.loan.change_payout_way' AND entity_id = $1";
    assert_eq!(number(&w, sql, asked.id).await, 2);
    w.db.drop_database().await;
}

async fn number(w: &World, sql: &'static str, id: Uuid) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let found = sqlx::query_scalar(sql).bind(id).fetch_one(&mut *tx).await;
    found.unwrap()
}

/// The whole way: calculated, calculated again, sent, returned by a reopening, locked, paid, taken back, paid, repaid.
#[tokio::test]
async fn a_loan_is_paid_once_with_its_run_and_repaid_from_the_next_month() {
    let w = world().await;
    let car = car_type(&w, &BOTH).await;
    let december = calculated_run(&w, "2026-12").await;
    let (before, other_before) = (
        slip(&w, december, w.senior).await,
        slip(&w, december, w.junior).await,
    );
    let loan = approved(&w, &w.staff, &of(&car, 100_000, 2, "2026-12"))
        .await
        .id;
    is(&w, loan, LoanStage::AwaitingPayout, None).await;
    // The stored payslips do not show the loan, so the run cannot be sent like this.
    let sent = payroll::runs::review(&w.payroll, &caller(&w.hr), &meta(), december).await;
    assert_inputs_changed(&sent.unwrap_err());

    calculate(&w, december).await;
    calculate(&w, december).await;
    is(&w, loan, LoanStage::AwaitingPayout, Some(december)).await;
    let after = slip(&w, december, w.senior).await;
    // One more line, and nothing else of the pay moved: the insurance, its base, the limits, the net of everybody else.
    let mut lines = after.lines.clone();
    let at = lines.iter().position(|l| l.code == LINE).unwrap();
    let line = lines.remove(at);
    assert_eq!(lines, before.lines);
    assert_eq!(line.amount, 100_000);
    assert_eq!(line.name_ar.as_deref(), Some("صرف سلفة سيارة"));
    assert_eq!(line.name_en.as_deref(), Some("Car loan paid out"));
    assert_eq!(after.facts.insurable_wage, before.facts.insurable_wage);
    assert_eq!(after.facts.deduction_limit, before.facts.deduction_limit);
    assert_eq!(after.facts.employment, before.facts.employment);
    assert_eq!(after.work_days, before.work_days);
    assert_eq!(after.warnings, before.warnings);
    assert_eq!(after.employer_contribution, before.employer_contribution);
    assert_eq!(after.deduction_amount, before.deduction_amount);
    assert_eq!(
        after.net_amount.halalas(),
        before.net_amount.halalas() + 100_000
    );
    let source = &after.facts.sources[0];
    assert_eq!((source.code.as_str(), source.record_id), (LINE, loan));
    assert_eq!(source.loan_type.as_ref().unwrap().name_en, "Car loan");
    let other = slip(&w, december, w.junior).await;
    assert_eq!(
        (other.lines, other.net_amount, other.facts),
        (
            other_before.lines,
            other_before.net_amount,
            other_before.facts
        )
    );

    // Sent: the loan stays on it, and one approved since does not send it back.
    approve_run(&w, december).await;
    refused(
        way(&w, &w.hr, loan, LoanPayoutWay::Outside).await,
        "status",
        "IN_PAYROLL",
    );
    let cancel = || CancelLoanInput {
        reason: "Synthetic cancel reason".into(),
    };
    let cancelled =
        loans::lifecycle::cancel(&w.loans, &caller(&w.hr), &meta(), loan, &cancel()).await;
    refused(cancelled, "status", "IN_PAYROLL");
    let later = approved(&w, &w.staff, &of(&car, 30_000, 1, "2027-03"))
        .await
        .id;
    assert_eq!(lock(&w, december).await.unwrap(), RunStatus::Locked);
    is(&w, loan, LoanStage::AwaitingPayout, Some(december)).await;
    is(&w, later, LoanStage::AwaitingPayout, None).await;

    // Reopened before anything was paid: the other one comes with it now.
    let input = PayrollRunReopenInput {
        reason: "Synthetic reopen reason".into(),
        expected_reopen_count: 0,
        acknowledge_bank_file: false,
    };
    payroll::reopen::reopen(&w.payroll, &caller(&w.owner), &meta(), december, &input)
        .await
        .unwrap();
    calculate(&w, december).await;
    assert_eq!(slip(&w, december, w.senior).await.facts.sources.len(), 2);
    loans::lifecycle::cancel(&w.loans, &caller(&w.hr), &meta(), later, &cancel())
        .await
        .unwrap();
    assert!(stale(&w, december).await);
    calculate(&w, december).await;
    approve_run(&w, december).await;
    assert_eq!(lock(&w, december).await.unwrap(), RunStatus::Locked);
    is(&w, later, LoanStage::Cancelled, None).await;
    is(&w, loan, LoanStage::AwaitingPayout, Some(december)).await;

    // The next run neither pays it again nor deducts from it: the salary is not paid yet.
    let january = calculated_run(&w, "2027-01").await;
    let lines = async |run| {
        (
            payslip_line(&w, run, w.senior, LINE).await,
            payslip_line(&w, run, w.senior, TAKEN).await,
        )
    };
    assert_eq!(lines(january).await, (None, None));

    // Paid, and the same save again: one payment. It starts in the month after its run, which asks for a new calculation.
    let key = Uuid::now_v7();
    pay_salary_with(&w, december, key).await.unwrap();
    let paid = is(&w, loan, LoanStage::Repaying, Some(december)).await;
    assert_eq!(months(&paid), ["2027-01", "2027-02"]);
    let payout = paid.disbursement.unwrap();
    assert_eq!(payout.reference.as_deref(), Some("SYN-77"));
    assert_eq!(payout.paid_on, civil(2026, 12, 11));
    assert!(stale(&w, january).await);
    assert_eq!(notices(&w, &w.staff, "LOAN_DISBURSED").await, 1);
    refused(
        pay_salary(&w, december).await,
        "payslips[0]",
        "ALREADY_PAID",
    );
    let fixed = CorrectDisbursementInput {
        paid_on: civil(2026, 12, 10),
        method: PayoutMethod::Cash,
        reference: None,
        reason: "Synthetic correction".into(),
        corrections_seen: 0,
    };
    let fixed =
        loans::lifecycle::correct_disbursement(&w.loans, &caller(&w.hr), &meta(), loan, &fixed)
            .await;
    refused(fixed, "status", "PAID_IN_RUN");

    // The bank returned it: it waits on the same payslip, and the next run lets its installment go.
    calculate(&w, january).await;
    assert_eq!(lines(january).await, (None, Some(50_000)));
    undo_salary(&w, december).await.unwrap();
    let waits = is(&w, loan, LoanStage::AwaitingPayout, Some(december)).await;
    assert!(
        waits
            .installments
            .iter()
            .all(|i| i.payroll_run_id.is_none())
    );
    assert!(stale(&w, january).await);
    calculate(&w, january).await;
    assert_eq!(lines(january).await, (None, None));
    refused(
        way(&w, &w.hr, loan, LoanPayoutWay::Outside).await,
        "status",
        "IN_PAYROLL",
    );

    // Paid again and repaid from January on: then the payment cannot be taken back.
    pay_salary(&w, december).await.unwrap();
    calculate(&w, january).await;
    approve_run(&w, january).await;
    refused(
        undo_salary(&w, december).await,
        "payslips[0]",
        "LOAN_REPAID",
    );
    assert_eq!(lock(&w, january).await.unwrap(), RunStatus::Locked);
    refused(
        undo_salary(&w, december).await,
        "payslips[0]",
        "LOAN_REPAID",
    );
    // Nor can the transfer that paid him be cancelled (T-0261).
    let blocks = payroll::transfers::blocks(&w.payroll, &caller(&w.hr), december)
        .await
        .unwrap();
    let person = blocks
        .blocks
        .iter()
        .flat_map(|block| &block.people)
        .find(|person| person.transfer_id.is_some())
        .unwrap();
    let transfer = blocks
        .blocks
        .iter()
        .flat_map(|block| &block.transfers)
        .find(|transfer| Some(transfer.id) == person.transfer_id)
        .unwrap();
    let input = payroll::transfers::PayrollTransferCancelInput {
        expected_version: transfer.version,
        reason: "Synthetic reason".into(),
        acknowledge_bank_file: false,
    };
    let ended =
        payroll::transfers::cancel(&w.payroll, &caller(&w.hr), &meta(), transfer.id, &input).await;
    let his = format!("people[{}]", person.employee.employee_id);
    refused(ended, &his, "LOAN_REPAID");
    let paid = is(&w, loan, LoanStage::Repaying, Some(december)).await;
    assert_eq!(paid.repaid.halalas(), 50_000);
    let story = loans::timeline::timeline(&w.loans, &caller(&w.hr), loan)
        .await
        .unwrap();
    let count = |kind| story.items.iter().filter(|i| i.kind == kind).count();
    assert_eq!(count(LoanEventKind::Disbursed), 2);
    assert_eq!(count(LoanEventKind::PayoutUndone), 1);
    w.db.drop_database().await;
}

/// Whatever takes the person or the loan off an open run frees the loan for the next one, once.
#[tokio::test]
async fn an_open_run_that_no_longer_pays_it_gives_the_loan_back() {
    let w = world().await;
    let car = car_type(&w, &BOTH).await;
    let hr = caller(&w.hr);
    let loan = approved(&w, &w.staff, &of(&car, 100_000, 2, "2027-03"))
        .await
        .id;
    let waits = LoanStage::AwaitingPayout;

    // A trial run shows it and carries nothing; with two open runs the first one calculated has it.
    let trial = PayrollRunInput {
        legal_entity_id: w.entity,
        month: "2027-05".into(),
    };
    let trial = payroll::trial::create(&w.payroll, &hr, &meta(), &trial)
        .await
        .unwrap()
        .id;
    calculate(&w, trial).await;
    assert_eq!(payslip_line(&w, trial, w.senior, LINE).await, Some(100_000));
    is(&w, loan, waits, None).await;
    let december = calculated_run(&w, "2026-12").await;
    let january = calculated_run(&w, "2027-01").await;
    is(&w, loan, waits, Some(december)).await;
    calculate(&w, trial).await;
    assert_eq!(payslip_line(&w, trial, w.senior, LINE).await, None);
    payroll::run_delete::delete(&w.payroll, &hr, &meta(), trial)
        .await
        .unwrap();

    // By hand after all, and back.
    way(&w, &w.hr, loan, LoanPayoutWay::Outside).await.unwrap();
    assert!(stale(&w, december).await);
    calculate(&w, december).await;
    is(&w, loan, waits, None).await;
    way(&w, &w.hr, loan, LoanPayoutWay::InRun).await.unwrap();
    calculate(&w, december).await;
    is(&w, loan, waits, Some(december)).await;

    // The run is deleted; the next one takes it.
    payroll::run_delete::delete(&w.payroll, &hr, &meta(), january)
        .await
        .unwrap();
    let gone = payroll::run_delete::preview(&w.payroll, &hr, december)
        .await
        .unwrap();
    assert_eq!(gone.loan_payouts, 1);
    is(&w, loan, waits, Some(december)).await;
    payroll::run_delete::delete(&w.payroll, &hr, &meta(), december)
        .await
        .unwrap();
    is(&w, loan, waits, None).await;

    let december = calculated_run(&w, "2026-12").await;
    // He moves to another pay group from January on: December is his old group's and still pays it.
    let group = PayGroupInput {
        legal_entity_id: w.entity,
        name_ar: "فرع تجريبي".into(),
        name_en: None,
    };
    let group = payroll::pay_groups::create(&w.payroll, &hr, &meta(), &group)
        .await
        .unwrap()
        .id;
    let placed = PayGroupMemberInput {
        employee_id: w.senior,
        from_month: "2027-01".into(),
        expected_pay_group_id: None,
    };
    payroll::pay_groups::place(&w.payroll, &hr, &meta(), group, &placed)
        .await
        .unwrap();
    calculate(&w, december).await;
    is(&w, loan, waits, Some(december)).await;

    // December is skipped: the loan waits for the next run of his new group, and pays there.
    let skip = payroll::month_order::PayrollRunSkipInput {
        reason: "Paid by the system beside this one.".into(),
        wages_paid_outside: true,
    };
    payroll::month_order::skip(&w.payroll, &hr, &meta(), december, &skip)
        .await
        .unwrap();
    is(&w, loan, waits, None).await;
    let of_group = PayGroupRunInput {
        month: "2027-01".into(),
        is_trial: false,
    };
    let theirs = payroll::pay_groups::create_run(&w.payroll, &hr, &meta(), group, &of_group)
        .await
        .unwrap()
        .id;
    calculate(&w, theirs).await;
    is(&w, loan, waits, Some(theirs)).await;

    // Sent back by the approver: still on the run, and calculated again still once.
    let sent = payroll::runs::review(&w.payroll, &hr, &meta(), theirs)
        .await
        .unwrap();
    let engine = &w.payroll.attendance.approvals;
    let request = sent.approval_request_id.unwrap();
    let detail = approvals::requests::get(engine, &caller(&w.owner), request)
        .await
        .unwrap();
    let no = DecisionInput {
        decision: Decision::Reject,
        activation: detail.request.activation,
        comment: Some("Synthetic comment".into()),
    };
    approvals::requests::decide(engine, &caller(&w.owner), &meta(), request, &no)
        .await
        .unwrap();
    drain(&w).await;
    assert_eq!(run_status(&w, theirs).await, RunStatus::Calculated);
    is(&w, loan, waits, Some(theirs)).await;
    calculate(&w, theirs).await;
    is(&w, loan, waits, Some(theirs)).await;
    w.db.drop_database().await;
}

async fn sql(w: &World, statement: &'static str) -> Result<(), sqlx::Error> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(statement)
        .bind(w.senior)
        .execute(&mut *tx)
        .await?;
    tx.commit().await.unwrap();
    Ok(())
}

/// Nobody who leaves, has no consent or no contract gets a loan with a run; the payslip says that it waits.
#[tokio::test]
async fn a_loan_waits_while_it_cannot_be_paid_and_a_leaver_is_settled_without_it() {
    let w = world().await;
    let car = car_type(&w, &[LoanPayoutWay::InRun]).await;
    let loan = approved(&w, &w.staff, &of(&car, 100_000, 1, "2027-01"))
        .await
        .id;
    let waits = LoanStage::AwaitingPayout;
    let december = calculated_run(&w, "2026-12").await;
    is(&w, loan, waits, Some(december)).await;
    let waiting = async || {
        calculate(&w, december).await;
        is(&w, loan, waits, None).await;
        let slip = slip(&w, december, w.senior).await;
        assert!(slip.warnings.contains(&"LOAN_PAYOUT_WAITS".to_owned()));
    };

    // His wage fell, so the loan takes more than a tenth of it and nobody asked him.
    sql(
        &w,
        "UPDATE contracts SET basic_salary = 300000 WHERE employee_id = $1",
    )
    .await
    .unwrap();
    waiting().await;
    sql(
        &w,
        "UPDATE contracts SET basic_salary = 1000000 WHERE employee_id = $1",
    )
    .await
    .unwrap();
    calculate(&w, december).await;
    is(&w, loan, waits, Some(december)).await;

    // His settlement waits while an unpaid payslip carries the loan.
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    let eos = eos::Eos::new(w.db.app_user().clone(), clock);
    let terms = eos::settlements::SettlementInput {
        employee_id: w.senior,
        termination_type: eos::rules::TerminationType::Resignation,
        last_working_day: civil(2026, 12, 31),
        note: None,
    };
    let hr = caller(&w.hr);
    let draft = eos::settlements::create(&eos, &hr, &meta(), &terms)
        .await
        .unwrap();
    let code = "LOAN_PAYOUT_IN_PAYROLL";
    assert!(draft.warnings.contains(&code.to_owned()));
    assert_eq!(draft.loan_deduction.halalas(), 0);

    // His last day is known: the run leaves it out, and the settlement turns it to the payment by hand.
    sql(
        &w,
        "UPDATE employees SET status = 'INACTIVE', end_date = DATE '2026-12-31' WHERE id = $1",
    )
    .await
    .unwrap();
    waiting().await;
    eos::settlements::submit(&eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    assert!(
        !run_payout::on_unpaid_payslip(&mut tx, w.senior)
            .await
            .unwrap()
    );
    let settled = loans::settlement::settle_for_eos(&mut tx, w.senior, draft.id)
        .await
        .unwrap();
    assert_eq!(settled, 0);
    tx.commit().await.unwrap();
    let now = is(&w, loan, waits, None).await;
    assert_eq!(now.payout_way, LoanPayoutWay::Outside);
    // The settlement pays his December as well (0176), so the run has no payslip of his.
    calculate(&w, december).await;
    is(&w, loan, waits, None).await;
    let page = PageRequest::new(None, None).unwrap();
    let slips = payroll::payslips::list(&w.payroll, &caller(&w.owner), december, &page).await;
    let mut slips = slips.unwrap().items.into_iter();
    assert!(slips.all(|slip| slip.employee_id != w.senior));
    w.db.drop_database().await;
}

/// The settlement is sent before a run took the loan: the loan is to be paid by hand, no run takes it, and he is settled.
#[tokio::test]
async fn no_run_pays_a_loan_once_the_settlement_is_sent() {
    let w = world().await;
    let car = car_type(&w, &BOTH).await;
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    let eos = eos::Eos::new(w.db.app_user().clone(), clock);
    let terms = eos::settlements::SettlementInput {
        employee_id: w.senior,
        termination_type: eos::rules::TerminationType::Resignation,
        last_working_day: civil(2026, 12, 31),
        note: None,
    };
    let hr = caller(&w.hr);
    let loan = approved(&w, &w.staff, &of(&car, 100_000, 1, "2027-01"))
        .await
        .id;
    let draft = eos::settlements::create(&eos, &hr, &meta(), &terms)
        .await
        .unwrap();
    let sent = eos::settlements::submit(&eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    let december = calculated_run(&w, "2026-12").await;
    let now = is(&w, loan, LoanStage::AwaitingPayout, None).await;
    assert_eq!(now.payout_way, LoanPayoutWay::Outside);
    // Chosen for the run again, it waits all the same.
    way(&w, &w.hr, loan, LoanPayoutWay::InRun).await.unwrap();
    calculate(&w, december).await;
    is(&w, loan, LoanStage::AwaitingPayout, None).await;
    assert!(waits_on(&w, december).await);
    let request = sent.approval_request_id.unwrap();
    decide_all(&eos.approvals, &w, request, &[&w.owner]).await;

    let mut registry = JobRegistry::new();
    let job = eos::decision::DECISION_JOB;
    registry
        .register_job(
            job.clone(),
            eos::decision::DecisionHandler {
                module: eos.clone(),
            },
            jobs::JobOptions::default(),
        )
        .unwrap();
    registry
        .subscribe(approvals::REQUEST_APPROVED, job, Retry::UpTo(3))
        .unwrap();
    let config = WorkerConfig::new("loan-payout-test");
    let worker = Worker::new(w.db.app_worker().clone(), registry, config).unwrap();
    while worker.run_once().await.unwrap() > 0 {}
    let back = eos::settlements::get(&eos, &hr, draft.id).await.unwrap();
    assert_eq!(back.status, eos::settlements::SettlementStatus::Confirmed);
    is(&w, loan, LoanStage::AwaitingPayout, None).await;
    w.db.drop_database().await;
}

/// A calculation and a cancellation, and two payments, at the same moment: one of them wins, and the other one knows it.
#[tokio::test]
async fn two_at_the_same_moment_never_pay_it_twice_or_lose_it() {
    let w = world().await;
    let car = car_type(&w, &BOTH).await;
    let december = calculated_run(&w, "2026-12").await;
    let (hr, m) = (caller(&w.hr), meta());
    for round in 0..4 {
        let loan = approved(&w, &w.staff, &of(&car, 10_000, 1, "2027-06"))
            .await
            .id;
        let why = CancelLoanInput {
            reason: "Synthetic cancel reason".into(),
        };
        let (calculated, cancelled) =
            tokio::time::timeout(std::time::Duration::from_secs(30), async {
                tokio::join!(
                    payroll::runs::calculate_run(&w.payroll, &hr, &m, december),
                    loans::lifecycle::cancel(&w.loans, &hr, &m, loan, &why)
                )
            })
            .await
            .unwrap();
        calculated.unwrap();
        if let Err(error) = cancelled {
            assert_eq!(code(&error), "PAYROLL_BUSY", "round {round}");
            is(&w, loan, LoanStage::AwaitingPayout, Some(december)).await;
            loans::lifecycle::cancel(&w.loans, &hr, &m, loan, &why)
                .await
                .unwrap();
        }
        is(&w, loan, LoanStage::Cancelled, None).await;
        calculate(&w, december).await;
        assert_eq!(payslip_line(&w, december, w.senior, LINE).await, None);
    }

    let loan = approved(&w, &w.staff, &of(&car, 100_000, 2, "2026-12"))
        .await
        .id;
    calculate(&w, december).await;
    approve_run(&w, december).await;
    lock(&w, december).await.unwrap();
    let (one, two) = tokio::join!(pay_salary(&w, december), pay_salary(&w, december));
    assert!(one.is_ok() != two.is_ok());
    is(&w, loan, LoanStage::Repaying, Some(december)).await;
    let sql = "SELECT count(*) FROM loan_events WHERE loan_id = $1 AND kind = 'DISBURSED'";
    assert_eq!(number(&w, sql, loan).await, 1);
    w.db.drop_database().await;
}

/// The database itself: what a sent or locked run carries stays, and only a payment with a run can be taken back.
#[tokio::test]
async fn the_database_keeps_a_loan_on_its_run() {
    let w = world().await;
    let car = car_type(&w, &BOTH).await;
    let by_hand = approved(&w, &w.staff, &input(None, 20_000, 1, "2027-04"))
        .await
        .id;
    pay(&w, by_hand).await.unwrap();
    let loan = approved(&w, &w.staff, &of(&car, 30_000, 1, "2027-04"))
        .await
        .id;
    let december = calculated_run(&w, "2026-12").await;
    is(&w, loan, LoanStage::AwaitingPayout, Some(december)).await;
    const PAID: &str = "UPDATE loans SET disbursed_on = DATE '2026-12-11', disbursement_method = 'CASH', \
                        disbursement_recorded_at = now() WHERE id = $1";
    const EMPTY: &str = "UPDATE loans SET disbursed_on = NULL, disbursement_method = NULL, disbursement_ref = NULL, \
                         disbursement_note = NULL, disbursed_by_membership_id = NULL, disbursement_recorded_at = NULL \
                         WHERE id = $1";
    const FREE: &str = "UPDATE loans SET payout_run_id = NULL WHERE id = $1";
    const TURN: &str = "UPDATE loans SET payout_way = 'OUTSIDE' WHERE id = $1";
    let refuses = async |sql: &'static str, id: Uuid| {
        let state = refused_by_the_database(&w, sql, id).await;
        assert_eq!(state, "23514", "{sql}");
    };
    // Calculated only: not paid with it yet, and not by hand beside it.
    refuses(PAID, loan).await;
    refuses(TURN, loan).await;
    approve_run(&w, december).await;
    refuses(FREE, loan).await;
    lock(&w, december).await.unwrap();
    refuses(FREE, loan).await;
    pay_salary(&w, december).await.unwrap();
    refuses(FREE, loan).await;
    refuses(EMPTY, by_hand).await;
    refuses(
        "UPDATE loans SET payout_way = 'IN_RUN' WHERE id = $1",
        by_hand,
    )
    .await;
    refuses(
        "UPDATE loans SET disbursement_ref = 'SYN-9' WHERE id = $1",
        loan,
    )
    .await;
    w.db.drop_database().await;
}

async fn waits_on(w: &World, run: Uuid) -> bool {
    let slip = slip(w, run, w.senior).await;
    slip.warnings.contains(&"LOAN_PAYOUT_WAITS".to_owned())
}

fn eos_of(w: &World) -> eos::Eos {
    let now = Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap();
    eos::Eos::new(w.db.app_user().clone(), Arc::new(FakeClock::new(now)))
}

/// A draft exit case of the senior: the company ends it on 2026-12-01 for 2026-12-31.
async fn exit_draft(w: &World) -> Uuid {
    let input = eos::exit_cases::ExitCaseInput {
        employee_id: w.senior,
        initiated_by: eos::exit_rules::ExitInitiatedBy::Employer,
        legal_reason: eos::exit_rules::ExitLegalReason::EmployerWithNotice,
        notice_date: civil(2026, 12, 1),
        last_working_day: civil(2026, 12, 31),
        internal_reason: None,
        rehire_eligible: None,
        resignation_submitted_on: None,
        deferred_until: None,
        deferral_reason: None,
        objection_heard_on: None,
        consent_on: None,
        art87_case: None,
        art87_date: None,
        notice_days: None,
        takeover_employee_id: None,
        access_ends: None,
    };
    eos::exit_cases::create(&eos_of(w), &caller(&w.hr), &meta(), &input)
        .await
        .unwrap()
        .id
}

async fn confirm_exit(w: &World, case: Uuid) -> Result<eos::exit_cases::ExitCase, AppError> {
    let version = eos::exit_cases::ExitConfirmInput { version: 1 };
    eos::exit_cases::confirm(&eos_of(w), &caller(&w.hr), &meta(), case, &version).await
}

/// Review of #1004, B1: his last day is in no employee record yet, but the company knows that he leaves.
#[tokio::test]
async fn no_run_pays_a_loan_to_who_is_known_to_leave() {
    let w = world().await;
    let hr = caller(&w.hr);
    let car = car_type(&w, &BOTH).await;
    let waits = LoanStage::AwaitingPayout;
    let wanted = |first| of(&car, 100_000, 1, first);
    let loan = approved(&w, &w.staff, &wanted("2027-01")).await.id;
    let december = calculated_run(&w, "2026-12").await;
    is(&w, loan, waits, Some(december)).await;

    // A draft case says nothing yet. Confirmed: the loan comes off the calculated run, to be paid by hand.
    let case = exit_draft(&w).await;
    calculate(&w, december).await;
    is(&w, loan, waits, Some(december)).await;
    let confirmed = confirm_exit(&w, case).await.unwrap();
    let code = "LOAN_PAYOUT_IN_PAYROLL".to_owned();
    assert!(!confirmed.warnings.contains(&code));
    assert!(stale(&w, december).await);
    let now = is(&w, loan, waits, None).await;
    assert_eq!(now.payout_way, LoanPayoutWay::Outside);
    calculate(&w, december).await;
    assert_eq!(payslip_line(&w, december, w.senior, LINE).await, None);
    is(&w, loan, waits, None).await;
    let settlement = confirmed.settlement_id.unwrap();
    let draft = eos::settlements::get(&eos_of(&w), &hr, settlement)
        .await
        .unwrap();
    assert!(!draft.warnings.contains(&code));
    assert_eq!(draft.loan_deduction.halalas(), 0);

    // One that is approved after the exit, with the way of its type: the run says that it waits.
    let later = approved(&w, &w.staff, &wanted("2027-02")).await;
    assert_eq!(later.payout_way, LoanPayoutWay::InRun);
    calculate(&w, december).await;
    is(&w, later.id, waits, None).await;
    assert_eq!(payslip_line(&w, december, w.senior, LINE).await, None);
    assert!(waits_on(&w, december).await);
    // He may still get the money by hand.
    way(&w, &w.hr, later.id, LoanPayoutWay::Outside)
        .await
        .unwrap();

    // He stays after all: the way is chosen again, and the run pays.
    let cancel = eos::exit_cases::ExitCancelInput {
        version: confirmed.version,
        reason: eos::exit_cases::ExitCancelReason::DecidedOtherwise,
        note: None,
    };
    eos::exit_cases::cancel(&eos_of(&w), &hr, &meta(), case, &cancel)
        .await
        .unwrap();
    way(&w, &w.hr, loan, LoanPayoutWay::InRun).await.unwrap();
    calculate(&w, december).await;
    is(&w, loan, waits, Some(december)).await;
    assert_eq!(
        payslip_line(&w, december, w.senior, LINE).await,
        Some(100_000)
    );
    w.db.drop_database().await;
}

/// The run was sent before: it keeps the loan, HR reads it on the case and the settlement, and the debt is settled once paid.
#[tokio::test]
async fn a_sent_run_keeps_the_loan_of_a_leaver_and_hr_is_told() {
    let w = world().await;
    let hr = caller(&w.hr);
    let car = car_type(&w, &BOTH).await;
    let loan = approved(&w, &w.staff, &of(&car, 100_000, 1, "2027-01"))
        .await
        .id;
    let december = calculated_run(&w, "2026-12").await;
    approve_run(&w, december).await;
    let case = exit_draft(&w).await;
    let confirmed = confirm_exit(&w, case).await.unwrap();
    let code = "LOAN_PAYOUT_IN_PAYROLL";
    assert!(confirmed.warnings.contains(&code.to_owned()));
    let now = is(&w, loan, LoanStage::AwaitingPayout, Some(december)).await;
    assert_eq!(now.payout_way, LoanPayoutWay::InRun);
    let eos = eos_of(&w);
    let settlement = confirmed.settlement_id.unwrap();
    let draft = eos::settlements::get(&eos, &hr, settlement).await.unwrap();
    assert!(draft.warnings.contains(&code.to_owned()));
    let sent = eos::settlements::submit(&eos, &hr, &meta(), settlement).await;
    refused(sent, "loans", code);

    // January's check speaks of it only when December is locked and its payment is missing (q1004-2).
    let january = |text: &str| text.contains("LOAN_NOT_PAID_OUT");
    assert!(!january(&check_of(&w, "2027-01").await));
    assert_eq!(lock(&w, december).await.unwrap(), RunStatus::Locked);
    assert!(january(&check_of(&w, "2027-01").await));
    assert!(!january(&check_of(&w, "2026-12").await));
    pay_salary(&w, december).await.unwrap();
    assert!(!january(&check_of(&w, "2027-01").await));
    is(&w, loan, LoanStage::Repaying, Some(december)).await;
    let sent = eos::settlements::submit(&eos, &hr, &meta(), settlement)
        .await
        .unwrap();
    assert_eq!(sent.loan_deduction.halalas(), 100_000);
    w.db.drop_database().await;
}

/// What the month check says, as text.
async fn check_of(w: &World, month: &str) -> String {
    let check = payroll::month::check(&w.payroll, &caller(&w.hr), w.entity, month)
        .await
        .unwrap();
    serde_json::to_string(&check).unwrap()
}

/// q1004-3: the run was reopened after its bank file was exported, so the bank may have paid the loan.
#[tokio::test]
async fn what_an_exported_bank_file_carries_is_not_paid_by_hand() {
    let w = world().await;
    let car = car_type(&w, &BOTH).await;
    let loan = approved(&w, &w.staff, &of(&car, 100_000, 1, "2027-01"))
        .await
        .id;
    let waits = LoanStage::AwaitingPayout;
    let december = calculated_run(&w, "2026-12").await;
    approve_run(&w, december).await;
    assert_eq!(lock(&w, december).await.unwrap(), RunStatus::Locked);
    sql(
        &w,
        "UPDATE payroll_runs SET wps_exported_at = now() WHERE $1::uuid IS NOT NULL",
    )
    .await
    .unwrap();
    let input = PayrollRunReopenInput {
        reason: "Synthetic reopen reason".into(),
        expected_reopen_count: 0,
        acknowledge_bank_file: true,
    };
    payroll::reopen::reopen(&w.payroll, &caller(&w.owner), &meta(), december, &input)
        .await
        .unwrap();
    let code = "BANK_FILE_EXPORTED";
    let by_hand = way(&w, &w.hr, loan, LoanPayoutWay::Outside).await;
    refused(by_hand, "status", code);
    let why = CancelLoanInput {
        reason: "Synthetic cancel reason".into(),
    };
    let cancelled = loans::lifecycle::cancel(&w.loans, &caller(&w.hr), &meta(), loan, &why).await;
    refused(cancelled, "status", code);
    // Not even his exit takes it off: the payslip keeps saying what the bank was told.
    let confirmed = confirm_exit(&w, exit_draft(&w).await).await.unwrap();
    assert!(
        confirmed
            .warnings
            .contains(&"LOAN_PAYOUT_IN_PAYROLL".to_owned())
    );
    calculate(&w, december).await;
    is(&w, loan, waits, Some(december)).await;
    // q1004-8: nor a calculation in which he has no contract, or is not in the run at all.
    for statement in [
        "UPDATE contracts SET start_date = DATE '2027-01-01' WHERE employee_id = $1",
        "UPDATE employees SET hire_date = DATE '2027-01-01' WHERE id = $1",
    ] {
        sql(&w, statement).await.unwrap();
        calculate(&w, december).await;
        let kept = loans::loans::get(&w.loans, &caller(&w.hr), loan)
            .await
            .unwrap();
        assert_eq!((kept.stage, kept.payout_run_id), (waits, Some(december)));
    }
    // Back with a contract, the run shows it again.
    sql(
        &w,
        "UPDATE employees SET hire_date = DATE '2020-01-01' WHERE id = $1",
    )
    .await
    .unwrap();
    sql(
        &w,
        "UPDATE contracts SET start_date = DATE '2020-01-01' WHERE employee_id = $1",
    )
    .await
    .unwrap();
    calculate(&w, december).await;
    is(&w, loan, waits, Some(december)).await;
    w.db.drop_database().await;
}

/// The senior asks to resign. Returns the approval request.
async fn asks_to_resign(w: &World) -> Uuid {
    let (eos, hr) = (eos_of(w), caller(&w.hr));
    let kind = eos::resignations::settings(&eos, &hr)
        .await
        .unwrap()
        .request_type_id;
    let chain = approvals::config::ChainInput {
        after_actions: None,
        name: "Company chain".into(),
        priority: 0,
        condition: None,
        steps: eos::approval_type().default_steps,
        active: true,
    };
    approvals::config::create_chain(&eos.approvals, &hr, &meta(), kind, &chain)
        .await
        .unwrap();
    // Nobody may switch the kind on through the api yet (s938-1).
    sql(
        w,
        "UPDATE approval_request_types SET enabled = true WHERE code = 'resignation' AND $1::uuid IS NOT NULL",
    )
    .await
    .unwrap();
    let input = eos::resignations::ResignationRequestInput {
        last_working_day: civil(2027, 1, 31),
        reason_code: eos::resignations::ResignationReason::Other,
        reason_note: Some("Synthetic words".into()),
    };
    let asked = eos::resignations::create(&eos, &caller(&w.staff), &meta(), &input)
        .await
        .unwrap();
    asked.approval_request_id.unwrap()
}

/// His company approves, and the worker applies it: with a new draft case, or the one that is open.
async fn resigns(w: &World, request: Uuid) {
    decide_all(&eos_of(w).approvals, w, request, &[&w.owner]).await;
    let mut registry = JobRegistry::new();
    let job = eos::resignation_decision::DECISION_JOB;
    let handler = eos::resignation_decision::DecisionHandler;
    registry
        .register_job(job.clone(), handler, jobs::JobOptions::default())
        .unwrap();
    registry
        .subscribe(approvals::REQUEST_APPROVED, job, Retry::UpTo(3))
        .unwrap();
    let config = WorkerConfig::new("loan-payout-resignation");
    let worker = Worker::new(w.db.app_worker().clone(), registry, config).unwrap();
    while worker.run_once().await.unwrap() > 0 {}
}

/// B1b: the resignation is approved, and HR has not confirmed the draft case it opened. The type allows only the run, and
/// still HR can pay him by hand (q1004-11): the loan offers it to who may change it, in every read and answer.
#[tokio::test]
async fn no_run_pays_a_loan_after_an_approved_resignation() {
    let w = world().await;
    let hr = caller(&w.hr);
    let waits = LoanStage::AwaitingPayout;
    let by_hand = LoanPayoutWay::Outside;
    let car = car_type(&w, &[LoanPayoutWay::InRun]).await;
    let loan = approved(&w, &w.staff, &of(&car, 100_000, 1, "2027-01"))
        .await
        .id;
    let december = calculated_run(&w, "2026-12").await;
    is(&w, loan, waits, Some(december)).await;
    let seen = loans::loans::get(&w.loans, &hr, loan).await.unwrap();
    assert!(!seen.payout_ways.contains(&by_hand));
    refused(
        way(&w, &w.hr, loan, by_hand).await,
        "payout_way",
        "NOT_ALLOWED",
    );

    let request = asks_to_resign(&w).await;
    resigns(&w, request).await;
    let case = eos::exit_cases::open_of_employee(&eos_of(&w), &hr, w.senior)
        .await
        .unwrap();
    assert_eq!(case.status, eos::exit_cases::ExitCaseStatus::Draft);
    // The run that was calculated before is not sent as it is.
    let sent = payroll::runs::review(&w.payroll, &hr, &meta(), december).await;
    let text = format!("{:?}", sent.unwrap_err().details);
    assert!(text.contains("INPUTS_CHANGED"), "{text}");
    calculate(&w, december).await;
    is(&w, loan, waits, None).await;
    assert_eq!(payslip_line(&w, december, w.senior, LINE).await, None);
    assert!(waits_on(&w, december).await);

    let seen = loans::loans::get(&w.loans, &hr, loan).await.unwrap();
    assert!(seen.payout_ways.contains(&by_hand));
    let filter = loans::loans::LoanFilter {
        employee_id: Some(w.senior),
        ..Default::default()
    };
    let page = PageRequest {
        cursor: None,
        limit: 50,
    };
    let listed = loans::loans::list(&w.loans, &hr, filter, &page)
        .await
        .unwrap();
    assert!(listed.items[0].payout_ways.contains(&by_hand));
    // The way of today again changes nothing, and its answer says the same.
    let same = way(&w, &w.hr, loan, LoanPayoutWay::InRun).await.unwrap();
    assert!(same.payout_ways.contains(&by_hand));
    // He himself does not learn it from his loan.
    let own = loans::loans::get(&w.loans, &caller(&w.staff), loan)
        .await
        .unwrap();
    assert!(!own.payout_ways.contains(&by_hand));
    let now = way(&w, &w.hr, loan, by_hand).await.unwrap();
    assert_eq!(now.payout_way, by_hand);
    calculate(&w, december).await;
    assert!(!waits_on(&w, december).await);
    w.db.drop_database().await;
}

/// A draft case HR opened itself says nothing, until the exit is decided elsewhere: an approved resignation that found it
/// open, or the recorded end of his contract.
#[tokio::test]
async fn a_draft_case_counts_once_the_exit_is_decided() {
    for by_review in [false, true] {
        let w = world().await;
        let waits = LoanStage::AwaitingPayout;
        let car = car_type(&w, &BOTH).await;
        let loan = approved(&w, &w.staff, &of(&car, 100_000, 1, "2027-01"))
            .await
            .id;
        let request = asks_to_resign(&w).await;
        exit_draft(&w).await;
        let december = calculated_run(&w, "2026-12").await;
        is(&w, loan, waits, Some(december)).await;
        if by_review {
            sql(
                &w,
                "INSERT INTO contract_reviews (tenant_id, employee_id, contract_id, subject, stage, due_date, decision, \
                 reason, decided_on, decided_at, last_working_day, exit_case_id) \
                 SELECT c.tenant_id, c.employee_id, c.id, 'CONTRACT_END', 0, DATE '2026-12-31', 'NOT_RENEW', 'Synthetic', \
                        DATE '2026-12-11', now(), DATE '2026-12-31', e.id \
                 FROM contracts c JOIN exit_cases e ON e.employee_id = c.employee_id WHERE c.employee_id = $1",
            )
            .await
            .unwrap();
        } else {
            resigns(&w, request).await;
        }
        calculate(&w, december).await;
        is(&w, loan, waits, None).await;
        assert_eq!(payslip_line(&w, december, w.senior, LINE).await, None);
        assert!(waits_on(&w, december).await);
        w.db.drop_database().await;
    }
}

/// A calculation and the exit at the same moment: the loan is never left on the run of somebody who leaves.
#[tokio::test]
async fn an_exit_and_a_calculation_at_the_same_moment_leave_no_loan_on_the_run() {
    let w = world().await;
    let car = car_type(&w, &BOTH).await;
    let loan = approved(&w, &w.staff, &of(&car, 100_000, 1, "2027-01"))
        .await
        .id;
    let december = calculated_run(&w, "2026-12").await;
    let case = exit_draft(&w).await;
    let (hr, m) = (caller(&w.hr), meta());
    let (calculated, confirmed) = tokio::time::timeout(std::time::Duration::from_secs(30), async {
        tokio::join!(
            payroll::runs::calculate_run(&w.payroll, &hr, &m, december),
            confirm_exit(&w, case)
        )
    })
    .await
    .unwrap();
    calculated.unwrap();
    if let Err(error) = confirmed {
        assert_eq!(code(&error), "PAYROLL_BUSY");
        confirm_exit(&w, case).await.unwrap();
    }
    let now = is(&w, loan, LoanStage::AwaitingPayout, None).await;
    assert_eq!(now.payout_way, LoanPayoutWay::Outside);
    calculate(&w, december).await;
    assert_eq!(payslip_line(&w, december, w.senior, LINE).await, None);
    w.db.drop_database().await;
}
