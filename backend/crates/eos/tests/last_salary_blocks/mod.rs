//! The last salary of a settlement (0176) beside the payment blocks of a payroll run (0177): the days of his are paid by one of
//! them, and by one only. In each case the blocks add up to the net of the run, and he is in them or in the settlement.

use payroll::payment_blocks::{RunPaymentBlocks, SalaryPaymentWay};
use payroll::transfers::{
    self, PayrollTransferCancelInput, PayrollTransferInput, PayrollTransferPaid,
    PayrollTransferPayInput, PayrollTransferState,
};

use super::*;

const WAGES: SalaryPaymentWay = SalaryPaymentWay::WageFile;

/// Everybody is paid with the file of wages: an account in the Kingdom (synthetic bytes) and registered in the insurance.
async fn banked() -> World {
    let w = world().await;
    for one in &w.people {
        const BANK: &str = "UPDATE employees SET iban_enc = decode(repeat('00', 29), 'hex'), \
             iban_bidx = decode(md5(id::text) || md5(id::text), 'hex'), gosi_registered = true WHERE tenant_id = $1 AND id = $2";
        sql(&w, BANK, *one).await.unwrap();
    }
    w
}

/// The blocks of `run`: each salary once, and their sum is the net of its payslips (nobody is below zero or carried here).
pub(crate) async fn blocks(w: &World, run: Uuid) -> RunPaymentBlocks {
    let page = transfers::blocks(&w.payroll, &caller(&w.hr), run)
        .await
        .unwrap();
    let all: Vec<_> = page.blocks.iter().flat_map(|b| &b.people).collect();
    let once: std::collections::BTreeSet<Uuid> = all.iter().map(|p| p.payslip_id).collect();
    assert_eq!(once.len(), all.len(), "a salary in two blocks");
    page
}

async fn net_of(w: &World, run: Uuid) -> i64 {
    const NET: &str =
        "SELECT COALESCE(sum(net_amount), 0)::bigint FROM payroll_payslips WHERE run_id = $1";
    number(w, NET, run).await
}

fn adds_up(page: &RunPaymentBlocks, net: i64) {
    let of_blocks: i64 = page.blocks.iter().map(|b| b.to_pay.amount.halalas()).sum();
    let totals = (
        page.totals.blocks.amount.halalas(),
        page.totals.net_total.halalas(),
    );
    assert_eq!((of_blocks, totals), (net, (net, net)));
}

/// What the blocks say of him: (amount, is he in a transfer). None: he is in no block.
pub(crate) fn of_him(page: &RunPaymentBlocks, employee: Uuid) -> Option<(i64, bool)> {
    let mut people = page.blocks.iter().flat_map(|b| &b.people);
    people
        .find(|p| p.employee.employee_id == employee)
        .map(|p| (p.amount.halalas(), p.transfer_id.is_some()))
}

fn of_his(page: &RunPaymentBlocks, employee: Uuid) -> PayrollTransferInput {
    let mut people = page.blocks.iter().flat_map(|b| &b.people);
    let him = people
        .find(|p| p.employee.employee_id == employee)
        .expect("in a block");
    PayrollTransferInput {
        way: WAGES,
        payslips: vec![SalaryPaymentTarget {
            payslip_id: him.payslip_id,
            expected_version: him.version,
        }],
        planned_on: None,
        paid: None,
        idempotency_key: Uuid::now_v7(),
    }
}

/// The settlement claims the days while the open run still has his payslip. That run is not locked with him; calculated again he is in no block.
/// Whose settlement is cancelled or sent back is in his block again, once.
#[tokio::test]
async fn the_days_of_a_settlement_are_in_no_block() {
    let w = banked().await;
    let [one, two, three] = [w.people[0], w.people[1], w.people[2]];
    let february = open(&w, "2027-02").await;
    calculate(&w, february).await;
    let whole = payslip(&w, february, two).await.unwrap().0;
    let s = draft(&w, one, day(2, 20)).await;
    assert!(paid(&s).0 > 0);
    let back = draft(&w, two, day(2, 28)).await;
    let gone = draft(&w, three, day(2, 28)).await;
    let sent = submit(&w, s.id).await.unwrap();
    for other in [&back, &gone] {
        let sent = submit(&w, other.id).await.unwrap();
        answer(&w, sent.approval_request_id.unwrap(), Decision::Reject).await;
    }
    settlements::cancel(&w.eos, &caller(&w.hr), &meta(), gone.id)
        .await
        .unwrap();
    assert!(payslip(&w, february, one).await.is_some());
    // It was calculated before the sending: nobody sends or locks it so.
    let early = payroll::runs::review(&w.payroll, &caller(&w.hr), &meta(), february).await;
    assert!(early.is_err(), "{early:?}");

    locked(&w, february).await;
    let page = blocks(&w, february).await;
    adds_up(&page, net_of(&w, february).await);
    assert_eq!(of_him(&page, one), None);
    assert_eq!(of_him(&page, two), Some((whole, false)));
    assert!(of_him(&page, three).is_some());
    answer(&w, sent.approval_request_id.unwrap(), Decision::Approve).await;
    assert_eq!(
        read(&w, s.id).await.status,
        SettlementStatus::Confirmed,
        "and the settlement pays him"
    );
    // The locked run has the month of the one whose settlement came back.
    assert_eq!(paid(&again(&w, back.id).await), (0, 0));
    w.db.drop_database().await;
}

/// The run was sent first: his whole net is in his block, and the settlement takes the month in none of the states of his payment. Reopened with
/// his unpaid transfer cancelled, the settlement may take it; the cancelled transfer still says his name and his amount. A run that paid
/// somebody once stays locked, and his settlement takes nothing, also when that payment was undone.
#[tokio::test]
async fn a_salary_of_a_block_is_in_no_settlement() {
    let w = banked().await;
    let (one, two) = (w.people[0], w.people[1]);
    let hr = caller(&w.hr);
    let february = open(&w, "2027-02").await;
    let sent = send(&w, february).await;
    let net = payslip(&w, february, one).await.unwrap().0;
    let s = draft(&w, one, day(2, 28)).await;
    assert_eq!(month(&s, "2027-02").state, State::RunNotLocked);
    let takes_nothing = async |settlement: Uuid, when: &str| {
        let now = again(&w, settlement).await;
        assert_eq!(paid(&now), (0, 0), "{when}");
        assert_eq!(held_days(&w, settlement).await, 0, "{when}");
    };
    takes_nothing(s.id, "sent").await;
    answer(&w, sent.approval_request_id.unwrap(), Decision::Approve).await;
    takes_nothing(s.id, "approved").await;
    payroll::runs::lock(&w.payroll, &hr, &meta(), february)
        .await
        .unwrap();
    takes_nothing(s.id, "locked").await;
    let page = blocks(&w, february).await;
    adds_up(&page, net_of(&w, february).await);
    assert_eq!(of_him(&page, one), Some((net, false)));

    let made = transfers::create(&w.payroll, &hr, &meta(), february, &of_his(&page, one))
        .await
        .unwrap();
    let id = made.transfer.id;
    assert_eq!(of_him(&made.page, one), Some((net, true)));
    takes_nothing(s.id, "prepared").await;
    let stop = |version| PayrollTransferCancelInput {
        expected_version: version,
        reason: REASON.into(),
        acknowledge_bank_file: false,
    };
    let back = transfers::cancel(&w.payroll, &hr, &meta(), id, &stop(made.transfer.version))
        .await
        .unwrap();
    adds_up(&back.page, net_of(&w, february).await);
    assert_eq!(of_him(&back.page, one), Some((net, false)));
    takes_nothing(s.id, "cancelled").await;

    let reopen = PayrollRunReopenInput {
        reason: "synthetic: opened again".into(),
        expected_reopen_count: 0,
        acknowledge_bank_file: false,
    };
    payroll::reopen::reopen(&w.payroll, &caller(&w.owner), &meta(), february, &reopen)
        .await
        .unwrap();
    assert_eq!(paid(&again(&w, s.id).await), (net, 0));
    submit(&w, s.id).await.unwrap();
    locked(&w, february).await;
    assert!(payslip(&w, february, one).await.is_none());
    let page = blocks(&w, february).await;
    adds_up(&page, net_of(&w, february).await);
    assert_eq!(of_him(&page, one), None);
    let kept = transfers::get(&w.payroll, &hr, id).await.unwrap();
    assert_eq!(kept.transfer.state, PayrollTransferState::Cancelled);
    let [him] = kept.people.as_slice() else {
        panic!("one person: {:?}", kept.people);
    };
    assert_eq!(
        (him.employee.employee_id, him.amount.halalas()),
        (one, net),
        "his payslip is gone, the transfer still says it"
    );

    // Another one is paid with this run.
    let other = draft(&w, two, day(2, 28)).await;
    let made = transfers::create(&w.payroll, &hr, &meta(), february, &of_his(&page, two))
        .await
        .unwrap();
    let pay = PayrollTransferPayInput {
        expected_version: made.transfer.version,
        paid: PayrollTransferPaid {
            paid_on: CivilDate::from_naive(day(3, 1)),
            reason: REASON.into(),
            reference: None,
        },
    };
    let id = made.transfer.id;
    let done = transfers::pay(&w.payroll, &hr, &meta(), id, &pay)
        .await
        .unwrap();
    takes_nothing(other.id, "paid").await;
    transfers::cancel(&w.payroll, &hr, &meta(), id, &stop(done.transfer.version))
        .await
        .unwrap();
    takes_nothing(other.id, "undone").await;
    let once_more = PayrollRunReopenInput {
        expected_reopen_count: 1,
        ..reopen
    };
    let kept =
        payroll::reopen::reopen(&w.payroll, &caller(&w.owner), &meta(), february, &once_more).await;
    refused(kept, ErrorCode::Conflict, "run", "RUN_HAS_PAYMENTS");
    w.db.drop_database().await;
}

/// Sending the run or locking it, and the settlement claiming the days, at the same moment: one of them has him, never both.
#[tokio::test]
async fn a_run_and_a_settlement_at_once_pay_him_once() {
    let w = banked().await;
    let [one, two] = [w.people[0], w.people[1]];
    let (hr, about) = (caller(&w.hr), meta());
    let february = open(&w, "2027-02").await;
    calculate(&w, february).await;
    let s = draft(&w, one, day(2, 20)).await;
    let late = draft(&w, two, day(2, 20)).await;
    let (run, claimed) = tokio::join!(
        payroll::runs::review(&w.payroll, &hr, &about, february),
        submit(&w, s.id),
    );
    assert!(run.is_ok() != claimed.is_ok(), "{run:?} {claimed:?}");
    let by_settlement = claimed.is_ok();
    let sent = match run {
        Ok(sent) => sent,
        Err(_) => send(&w, february).await,
    };
    answer(&w, sent.approval_request_id.unwrap(), Decision::Approve).await;
    let (run, claimed) = tokio::join!(
        payroll::runs::lock(&w.payroll, &hr, &about, february),
        submit(&w, late.id),
    );
    run.unwrap();
    assert!(claimed.is_err(), "the run has his month: {claimed:?}");
    assert_eq!(held_days(&w, late.id).await, 0);
    let page = blocks(&w, february).await;
    adds_up(&page, net_of(&w, february).await);
    assert!(of_him(&page, two).is_some());
    assert_eq!(of_him(&page, one).is_none(), by_settlement);
    assert_eq!(held_days(&w, s.id).await == 20, by_settlement);
    w.db.drop_database().await;
}
