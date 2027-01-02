//! T-0261 slice 1: the salaries of a locked run by way of payment, and the transfers that pay them. Every salary is in exactly
//! one block and in one live transfer at most, the blocks add up to the net of the run, nobody pays himself, a transfer is
//! prepared, paid and cancelled with the rules of a single record, and what is recorded for people is a transfer too.

use payroll::carry::{self, SalaryCarryInput};
use payroll::payment_block_file::{BLOCK_EXPORTED, BlockFileDetails};
use payroll::payment_blocks::{
    PaymentBlockState, PaymentProblem, RunPaymentBlock, RunPaymentBlocks, SalaryPaymentWay,
};
use payroll::reopen::PayrollRunReopenInput;
use payroll::transfers::{
    self, PayrollTransferAction, PayrollTransferCancelInput, PayrollTransferDayInput,
    PayrollTransferInput, PayrollTransferPaid, PayrollTransferPayInput, PayrollTransferResult,
    PayrollTransferState, TransferFilter, TransferLeave,
};

use secrets::{FieldRef, Keyring, LocalKek};

use super::*;

/// An account in the Kingdom (synthetic bytes, never a real number), and whether he is registered in the insurance.
async fn bank(w: &World, index: usize, registered: Option<bool>) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE employees SET iban_enc = decode(repeat('00', 29), 'hex'), \
         iban_bidx = decode(md5(id::text) || md5(id::text), 'hex'), gosi_registered = $2 WHERE id = $1",
    )
    .bind(w.people[index])
    .bind(registered)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// Nobody has an account any more: this world has no keys, so a bank file can open none.
async fn no_accounts(w: &World) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET iban_enc = NULL, iban_bidx = NULL WHERE tenant_id = $1")
        .bind(w.tenant.tenant_id.as_uuid())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// E1 and HR1 are registered, E2 is not.
async fn banked() -> World {
    let w = world().await;
    bank(&w, E1, Some(true)).await;
    bank(&w, E2, Some(false)).await;
    bank(&w, HR1, Some(true)).await;
    w
}

async fn blocks(w: &World, who: &Principal, run: Uuid) -> RunPaymentBlocks {
    let page = transfers::blocks(&w.module, &caller(who), run)
        .await
        .unwrap();
    adds_up(&page);
    page
}

/// The rule of every page: each block by its parts, all of them to the net, and nobody twice.
fn adds_up(page: &RunPaymentBlocks) {
    let t = &page.totals;
    let (mut people, mut amount) = (0, 0);
    let mut seen = std::collections::BTreeSet::new();
    for block in &page.blocks {
        let parts = [block.paid, block.not_received, block.prepared, block.rest];
        assert_eq!(
            block.to_pay.people,
            parts.iter().map(|p| p.people).sum::<i64>()
        );
        assert_eq!(
            block.to_pay.amount.halalas(),
            parts.iter().map(|p| p.amount.halalas()).sum::<i64>()
        );
        let sum: i64 = block.people.iter().map(|p| p.amount.halalas()).sum();
        assert_eq!(block.to_pay.amount.halalas(), sum);
        people += block.to_pay.people;
        amount += sum;
        for person in &block.people {
            assert!(seen.insert(person.payslip_id), "a salary in two blocks");
        }
    }
    assert_eq!(
        (t.blocks.people, t.blocks.amount.halalas()),
        (people, amount)
    );
    assert_eq!(
        amount,
        t.net_total.halalas() - t.below_zero.amount.halalas() - t.with_later.amount.halalas()
            + t.earlier.amount.halalas()
    );
}

fn block(page: &RunPaymentBlocks, way: SalaryPaymentWay) -> &RunPaymentBlock {
    page.blocks.iter().find(|b| b.way == way).expect("block")
}

fn paid_on(month: u32, date: u32) -> PayrollTransferPaid {
    PayrollTransferPaid {
        paid_on: day(2026, month, date),
        reason: REASON.into(),
        reference: None,
    }
}

fn form(
    way: SalaryPaymentWay,
    payslips: Vec<SalaryPaymentTarget>,
    paid: Option<PayrollTransferPaid>,
) -> PayrollTransferInput {
    PayrollTransferInput {
        way,
        payslips,
        planned_on: None,
        paid,
        idempotency_key: Uuid::now_v7(),
    }
}

async fn create(
    w: &World,
    who: &Principal,
    run: Uuid,
    input: &PayrollTransferInput,
) -> Result<PayrollTransferResult, AppError> {
    transfers::create(&w.module, &caller(who), &meta(), run, input).await
}

async fn pay(
    w: &World,
    who: &Principal,
    id: Uuid,
    expected_version: i32,
) -> Result<PayrollTransferResult, AppError> {
    let input = PayrollTransferPayInput {
        expected_version,
        paid: paid_on(11, 1),
    };
    transfers::pay(&w.module, &caller(who), &meta(), id, &input).await
}

async fn cancel(
    w: &World,
    who: &Principal,
    id: Uuid,
    expected_version: i32,
) -> Result<PayrollTransferResult, AppError> {
    let input = PayrollTransferCancelInput {
        expected_version,
        reason: REASON.into(),
        acknowledge_bank_file: false,
    };
    transfers::cancel(&w.module, &caller(who), &meta(), id, &input).await
}

async fn log(
    w: &World,
    who: &Principal,
    filter: &TransferFilter,
) -> Vec<(i64, PayrollTransferState)> {
    let page = PageRequest::new(None, None).unwrap();
    transfers::list(&w.module, &caller(who), filter, &page)
        .await
        .unwrap()
        .items
        .iter()
        .map(|t| (t.number, t.state))
        .collect()
}

/// How many live transfers the database has for each salary: never more than one.
async fn at_most_once(w: &World) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let most: Option<i64> = sqlx::query_scalar(
        "SELECT max(n) FROM (SELECT count(*) AS n FROM payroll_transfer_people p JOIN payroll_transfers t ON t.id = p.transfer_id \
         WHERE p.closed_at IS NULL AND t.state <> 'CANCELLED' GROUP BY p.run_id, p.employee_id) AS held",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert!(most.unwrap_or(0) <= 1);
    // A paid salary and its place name one transfer.
    let apart: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM payroll_salary_places s LEFT JOIN payroll_transfer_people p ON p.transfer_id = s.transfer_id \
         AND p.run_id = s.run_id AND p.employee_id = s.employee_id AND p.closed_at IS NULL \
         WHERE s.closed_at IS NULL AND s.transfer_id IS NOT NULL AND p.id IS NULL",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(apart, 0);
    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn a_block_is_prepared_paid_and_cancelled() {
    use PayrollTransferAction::{Cancel, ChangeDay, Export, Pay};
    use SalaryPaymentWay::{Direct, WageFile};
    let w = banked().await;
    bank(&w, E2, None).await;
    let run = locked(&w, "2026-10").await;
    let start = blocks(&w, &w.hr, run).await;
    // Nobody recorded whether E2 is registered: he is in the file of wages, and it is said.
    assert_eq!(start.blocks.len(), 1);
    let problems = |page: &RunPaymentBlocks, code: &str| {
        let all = page.blocks.iter().flat_map(|b| &b.people);
        all.filter(|p| p.employee.employee_code == code)
            .flat_map(|p| p.problems.clone())
            .collect::<Vec<_>>()
    };
    let no_id = PaymentProblem::NoIdNumber;
    assert_eq!(
        problems(&start, "E2"),
        [no_id, PaymentProblem::RegistrationUnknown]
    );
    bank(&w, E2, Some(false)).await;
    let start = blocks(&w, &w.hr, run).await;
    let wages = block(&start, WageFile);
    assert_eq!(wages.state, PaymentBlockState::NotPaid);
    assert_eq!((wages.rest.people, wages.may_transfer), (2, true));
    assert_eq!(block(&start, Direct).rest.people, 1);
    // BELOW has nothing to get, and the sum says so; ZERO is nowhere.
    assert_eq!(start.totals.below_zero.people, 1);

    // HR1 makes it: his own salary stays out, and the answer says so by name.
    let rows = page(&w, &w.hr, run).await;
    let ask = PayrollTransferInput {
        planned_on: Some(day(2027, 1, 12)),
        ..form(WageFile, targets(&rows, &[E1, HR1]), None)
    };
    // Today is 11 January: nobody plans for yesterday, but what was paid already may say so.
    let late = PayrollTransferInput {
        planned_on: Some(day(2027, 1, 10)),
        ..ask.clone()
    };
    assert_eq!(
        refused(create(&w, &w.hr, run, &late).await),
        invalid("planned_on PAST_DATE")
    );
    let made = create(&w, &w.hr, run, &ask).await.unwrap();
    adds_up(&made.page);
    let left: Vec<Uuid> = made.left_out.iter().map(|one| one.id).collect();
    assert_eq!(left, [w.people[HR1]]);
    let first = made.transfer.clone();
    assert_eq!((first.number, first.people, first.version), (1, 1, 1));
    assert_eq!(first.state, PayrollTransferState::Prepared);
    assert_eq!(first.allowed_actions, [Pay, Cancel, ChangeDay, Export]);
    let wages = block(&made.page, WageFile);
    assert_eq!((wages.prepared.people, wages.rest.people), (1, 1));
    // Only his own is left for him; somebody else can pay it.
    assert!(!wages.may_transfer);
    assert!(block(&blocks(&w, &w.second_hr, run).await, WageFile).may_transfer);
    // The same form again gives the same answer; another one with its key does not.
    assert_eq!(create(&w, &w.hr, run, &ask).await.unwrap(), made);
    let other = PayrollTransferInput {
        planned_on: None,
        ..ask.clone()
    };
    assert_eq!(
        refused(create(&w, &w.hr, run, &other).await),
        conflict("idempotency_key KEY_REUSED")
    );

    // It holds him: nobody pays or moves him elsewhere, and the run is not reopened.
    let rows = page(&w, &w.second_hr, run).await;
    assert_eq!(rows.items[E1].transfer_id, Some(first.id));
    assert_eq!(rows.items[E1].allowed_actions, []);
    let held = conflict("payslips[0] IN_TRANSFER");
    let alone = transfer(targets(&rows, &[E1]));
    assert_eq!(refused(record(&w, &w.second_hr, run, &alone).await), held);
    let next = SalaryCarryInput {
        payslips: targets(&rows, &[E1]),
        reason: REASON.into(),
        idempotency_key: Uuid::now_v7(),
    };
    let carried = carry::carry(&w.module, &caller(&w.second_hr), &meta(), run, &next).await;
    assert_eq!(refused(carried), held);
    let again = form(WageFile, targets(&rows, &[E1]), None);
    assert_eq!(refused(create(&w, &w.second_hr, run, &again).await), held);
    let wrong = form(WageFile, targets(&rows, &[E2]), None);
    assert_eq!(
        refused(create(&w, &w.second_hr, run, &wrong).await),
        conflict("payslips[0] OTHER_WAY")
    );
    // His file says something else by now: the transfer keeps him, and it is said.
    bank(&w, E1, Some(false)).await;
    let now = blocks(&w, &w.hr, run).await;
    assert_eq!(block(&now, WageFile).prepared.people, 1);
    assert_eq!(problems(&now, "E1"), [no_id, PaymentProblem::OtherWayNow]);
    bank(&w, E1, Some(true)).await;

    // No bank file of a transfer without anybody in it; the file of the run leaves him out.
    no_accounts(&w).await;
    let reasons = async |input: WpsFileInput| {
        let file = payroll::wps::export(&w.module, &caller(&w.hr), &meta(), run, &input)
            .await
            .unwrap();
        file.skipped
            .iter()
            .map(|s| (s.employee_code.clone(), s.reason))
            .collect::<Vec<_>>()
    };
    let of_transfer = |id| WpsFileInput {
        transfer_id: Some(id),
        ..WpsFileInput::default()
    };
    let all = reasons(WpsFileInput::default()).await;
    assert!(all.contains(&("E1".to_owned(), SkipReason::InTransfer)));
    let both = WpsFileInput {
        employee_ids: Some(vec![w.people[E1]]),
        ..of_transfer(first.id)
    };
    for (input, answer) in [
        (both, invalid("transfer_id NOT_ALLOWED")),
        (
            of_transfer(first.id),
            conflict(&format!("people[{}] NO_IBAN", w.people[E1])),
        ),
        (of_transfer(run), invalid("transfer_id NOT_IN_RUN")),
    ] {
        let file = payroll::wps::export(&w.module, &caller(&w.hr), &meta(), run, &input).await;
        assert_eq!(refused(file), answer);
    }

    for (index, registered) in [(E1, true), (E2, false), (HR1, true)] {
        bank(&w, index, Some(registered)).await;
    }

    // The file of a block has the page's people in its order, says who took it, and is not for who may not export.
    let file = async |who: &Principal, way| {
        payroll::payment_block_file::rows(&w.module, &caller(who), &meta(), run, way).await
    };
    let of_wages = file(&w.hr, WageFile).await.unwrap();
    let found: Vec<_> = of_wages
        .rows
        .iter()
        .map(|row| (row.employee_code.clone(), row.transfer_number, row.amount))
        .collect();
    let wages = blocks(&w, &w.hr, run).await;
    let wages = block(&wages, WageFile);
    let shown: Vec<_> = wages
        .people
        .iter()
        .map(|p| {
            let number = p.transfer_id.map(|_| first.number);
            (p.employee.employee_code.clone(), number, p.amount)
        })
        .collect();
    assert_eq!(found, shown);
    assert_eq!(
        refused(file(&w.hr, SalaryPaymentWay::Cash).await),
        invalid("way EMPTY")
    );
    let officer = refused(file(&w.officer, WageFile).await);
    assert_eq!(officer.0, ErrorCode::Forbidden);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let told: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT after_data FROM audit_events WHERE tenant_id = $1 AND action = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(BLOCK_EXPORTED.code())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(told.len(), 1);
    assert_eq!(told[0]["row_count"].as_u64(), Some(shown.len() as u64));

    // Another day, then paid by the other HR.
    let another = |planned_on, expected_version| PayrollTransferDayInput {
        expected_version,
        planned_on,
    };
    let change = async |input: PayrollTransferDayInput| {
        transfers::change_day(&w.module, &caller(&w.hr), &meta(), first.id, &input).await
    };
    assert_eq!(
        refused(change(another(Some(day(2026, 9, 30)), 1)).await),
        invalid("planned_on OUT_OF_RANGE")
    );
    assert_eq!(
        refused(change(another(Some(day(2027, 1, 10)), 1)).await),
        invalid("planned_on PAST_DATE")
    );
    let moved = change(another(Some(day(2027, 1, 11)), 1)).await.unwrap();
    assert_eq!(moved.transfer.version, 2);
    assert_eq!(moved.transfer.file_exported_at, None);
    let stale = conflict("expected_version STALE");
    assert_eq!(refused(change(another(None, 1)).await), stale);
    assert_eq!(refused(pay(&w, &w.second_hr, first.id, 1).await), stale);
    let done = pay(&w, &w.second_hr, first.id, 2).await.unwrap();
    adds_up(&done.page);
    assert_eq!(done.transfer.state, PayrollTransferState::Paid);
    assert_eq!(done.transfer.paid_on, Some(day(2026, 11, 1)));
    assert_eq!(done.transfer.allowed_actions, [Cancel]);
    assert_eq!(done.left_out, []);
    assert_eq!(pay(&w, &w.second_hr, first.id, 2).await.unwrap(), done);
    assert_eq!(
        refused(pay(&w, &w.hr, first.id, 3).await),
        conflict("state NOT_PREPARED")
    );
    let rows = page(&w, &w.hr, run).await;
    let paid = rows.items[E1].payment.as_ref().unwrap();
    assert_eq!(
        (paid.method, paid.reference.clone()),
        (PayoutMethod::BankTransfer, None)
    );
    assert_eq!(paid.note.as_deref(), Some(REASON));
    at_most_once(&w).await;

    // Until he says that it arrived it can be cancelled, and then everything is as before.
    let back = cancel(&w, &w.hr, first.id, 3).await.unwrap();
    adds_up(&back.page);
    assert_eq!(back.transfer.state, PayrollTransferState::Cancelled);
    assert_eq!(
        (back.transfer.people, back.transfer.allowed_actions.len()),
        (1, 0)
    );
    assert_eq!(block(&back.page, WageFile).rest.people, 2);
    assert_eq!(block(&back.page, WageFile).transfers, []);
    assert_eq!(
        refused(cancel(&w, &w.hr, first.id, 4).await),
        conflict("state CANCELLED")
    );
    let kept = transfers::get(&w.module, &caller(&w.officer), first.id)
        .await
        .unwrap();
    assert_eq!(kept.people.len(), 1);
    assert_eq!(kept.people[0].left, Some(TransferLeave::Cancelled));
    assert_eq!(kept.people[0].status, None);

    // Paid at once; he confirms it: now it stays.
    let rows = page(&w, &w.second_hr, run).await;
    let mut now = form(WageFile, targets(&rows, &[E1, HR1]), Some(paid_on(11, 3)));
    now.planned_on = Some(day(2026, 11, 2));
    let second = create(&w, &w.second_hr, run, &now).await.unwrap();
    assert_eq!((second.transfer.number, second.transfer.people), (2, 2));
    assert_eq!(block(&second.page, WageFile).state, PaymentBlockState::Paid);
    let version = page(&w, &w.hr, run).await.items[E1].version;
    answer(&w, run, SalaryAnswer::Received, version)
        .await
        .unwrap();
    let his = format!("people[{}] RECEIVED_BY_EMPLOYEE", w.people[E1]);
    assert_eq!(
        refused(cancel(&w, &w.second_hr, second.transfer.id, 1).await),
        conflict(&his)
    );
    // HR1 is in it: he does not decide about his own.
    assert_eq!(
        refused(cancel(&w, &w.hr, second.transfer.id, 1).await),
        invalid("people OWN_SALARY")
    );
    use PayrollTransferState::{Cancelled, Paid};
    let all = log(&w, &w.hr, &TransferFilter::default()).await;
    assert_eq!(all, [(2, Paid), (1, Cancelled)]);
    let in_time = TransferFilter {
        from: Some(day(2026, 11, 2)),
        legal_entity_id: Some(w.entity),
        month: Some("2026-10".into()),
        way: Some(WageFile),
        ..TransferFilter::default()
    };
    assert_eq!(log(&w, &w.hr, &in_time).await, [(2, Paid)]);
    w.db.drop_database().await;
}

#[tokio::test]
async fn who_marks_a_transfer_paid_leaves_it() {
    use SalaryPaymentWay::WageFile;
    let w = banked().await;
    let run = locked(&w, "2026-10").await;
    let rows = page(&w, &w.second_hr, run).await;
    let ask = form(WageFile, targets(&rows, &[E1, HR1]), None);
    let made = create(&w, &w.second_hr, run, &ask).await.unwrap();
    assert_eq!((made.transfer.people, made.left_out.len()), (2, 0));
    let done = pay(&w, &w.hr, made.transfer.id, 1).await.unwrap();
    adds_up(&done.page);
    assert_eq!(done.left_out.len(), 1);
    assert_eq!(done.left_out[0].id, w.people[HR1]);
    assert_eq!(done.transfer.people, 1);
    let wages = block(&done.page, WageFile);
    assert_eq!((wages.paid.people, wages.rest.people), (1, 1));
    assert_eq!(wages.state, PaymentBlockState::Partly);
    assert_eq!(pay(&w, &w.hr, made.transfer.id, 1).await.unwrap(), done);
    let kept = transfers::get(&w.module, &caller(&w.hr), made.transfer.id)
        .await
        .unwrap();
    let left: Vec<_> = kept.people.iter().map(|p| p.left).collect();
    assert_eq!(left, [None, Some(TransferLeave::OwnSalary)]);

    // Only himself: he makes none, and he pays none that somebody else made.
    let rows = page(&w, &w.hr, run).await;
    let alone = form(WageFile, targets(&rows, &[HR1]), None);
    assert_eq!(
        refused(create(&w, &w.hr, run, &alone).await),
        invalid("payslips OWN_SALARY")
    );
    let his = create(&w, &w.second_hr, run, &alone).await.unwrap();
    assert_eq!(
        refused(pay(&w, &w.hr, his.transfer.id, 1).await),
        invalid("people OWN_SALARY")
    );
    assert_eq!(
        pay(&w, &w.second_hr, his.transfer.id, 1)
            .await
            .unwrap()
            .transfer
            .people,
        1
    );
    at_most_once(&w).await;
    w.db.drop_database().await;
}

/// HR1 is in the file that goes to the bank. If he marked it paid, he would be open again and in the next file.
#[tokio::test]
async fn who_is_in_the_bank_file_does_not_mark_it_paid() {
    use SalaryPaymentWay::WageFile;
    let mut w = banked().await;
    with_keys(&mut w).await;
    let run = locked(&w, "2026-10").await;
    let rows = page(&w, &w.second_hr, run).await;
    let ask = form(WageFile, targets(&rows, &[E1, HR1]), None);
    let id = create(&w, &w.second_hr, run, &ask)
        .await
        .unwrap()
        .transfer
        .id;
    let actions = async |who| {
        let found = transfers::get(&w.module, &caller(who), id).await.unwrap();
        found.transfer.allowed_actions
    };
    assert!(actions(&w.hr).await.contains(&PayrollTransferAction::Pay));
    bank_file(&w, &w.second_hr, run, id).await;
    assert!(!actions(&w.hr).await.contains(&PayrollTransferAction::Pay));
    assert_eq!(
        refused(pay(&w, &w.hr, id, 1).await),
        conflict("people OWN_SALARY_IN_FILE")
    );
    // Nothing moved: he is in it still, and somebody else marks both paid.
    let done = pay(&w, &w.second_hr, id, 1).await.unwrap();
    assert_eq!((done.transfer.people, done.left_out.len()), (2, 0));
    let wages = block(&done.page, WageFile);
    assert_eq!((wages.paid.people, wages.rest.people), (2, 0));
    at_most_once(&w).await;
    w.db.drop_database().await;
}

/// E2 has no account when the file is made: he is not in it, so paying the transfer does not pay him, and he is open again.
#[tokio::test]
async fn whom_the_bank_file_leaves_out_is_not_paid_with_it() {
    use SalaryPaymentWay::{NoWay, WageFile};
    let mut w = banked().await;
    with_keys(&mut w).await;
    bank_registered(&w, E2).await;
    let run = locked(&w, "2026-10").await;
    let rows = page(&w, &w.second_hr, run).await;
    let ask = form(WageFile, targets(&rows, &[E1, E2]), None);
    let made = create(&w, &w.second_hr, run, &ask).await.unwrap();
    let id = made.transfer.id;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET iban_enc = NULL, iban_bidx = NULL WHERE id = $1")
        .bind(w.people[E2])
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let input = WpsFileInput {
        transfer_id: Some(id),
        ..WpsFileInput::default()
    };
    let file = payroll::wps::export(&w.module, &caller(&w.hr), &meta(), run, &input)
        .await
        .unwrap();
    assert_eq!(file.record_count, 1);
    let skipped: Vec<_> = file
        .skipped
        .iter()
        .map(|s| (s.employee_id, s.reason))
        .collect();
    assert_eq!(skipped, [(w.people[E2], SkipReason::NoIban)]);
    // It is another transfer now: who read it with him reads it again.
    assert_eq!(
        refused(pay(&w, &w.second_hr, id, 1).await),
        conflict("expected_version STALE")
    );
    let done = pay(&w, &w.second_hr, id, 2).await.unwrap();
    adds_up(&done.page);
    assert_eq!(done.transfer.people, 1);
    let e2 = &block(&done.page, NoWay).people[0];
    assert_eq!(e2.employee.employee_id, w.people[E2]);
    assert_eq!(
        (e2.status, e2.transfer_id),
        (SalaryPaymentStatus::Due, None)
    );
    let left = async || {
        let found = transfers::get(&w.module, &caller(&w.hr), id).await.unwrap();
        let left: Vec<_> = found.people.iter().map(|p| p.left).collect();
        (found.transfer.people, left)
    };
    let not_in_file = Some(TransferLeave::NotInFile);
    assert_eq!(left().await, (1, vec![None, not_in_file]));
    // Cancelled later it still tells the two apart.
    cancel(&w, &w.second_hr, id, 3).await.unwrap();
    let cancelled = Some(TransferLeave::Cancelled);
    assert_eq!(left().await, (1, vec![cancelled, not_in_file]));
    at_most_once(&w).await;
    w.db.drop_database().await;
}

/// He is recorded as registered, so his salary goes into the file of wages.
async fn bank_registered(w: &World, index: usize) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET gosi_registered = true WHERE id = $1")
        .bind(w.people[index])
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// The bank may have the file already: cancelling says so first. Without a file nobody is asked.
#[tokio::test]
async fn a_transfer_whose_bank_file_was_made_is_cancelled_knowingly() {
    use SalaryPaymentWay::WageFile;
    let mut w = banked().await;
    with_keys(&mut w).await;
    let run = locked(&w, "2026-10").await;
    let rows = page(&w, &w.hr, run).await;
    let ask = form(WageFile, targets(&rows, &[E1]), None);
    let id = create(&w, &w.hr, run, &ask).await.unwrap().transfer.id;
    bank_file(&w, &w.hr, run, id).await;
    assert_eq!(
        refused(cancel(&w, &w.hr, id, 1).await),
        conflict("acknowledge_bank_file BANK_FILE_EXPORTED")
    );
    let input = PayrollTransferCancelInput {
        expected_version: 1,
        reason: REASON.into(),
        acknowledge_bank_file: true,
    };
    let done = transfers::cancel(&w.module, &caller(&w.hr), &meta(), id, &input)
        .await
        .unwrap();
    assert_eq!(done.transfer.state, PayrollTransferState::Cancelled);
    w.db.drop_database().await;
}

/// E2 was in the first file and has no account any more: a second file without him would leave him open, and the next one would pay him twice.
#[tokio::test]
async fn a_file_made_again_leaves_nobody_out_who_was_in_the_first() {
    use SalaryPaymentWay::WageFile;
    let mut w = banked().await;
    with_keys(&mut w).await;
    bank_registered(&w, E2).await;
    let run = locked(&w, "2026-10").await;
    let rows = page(&w, &w.second_hr, run).await;
    let ask = form(WageFile, targets(&rows, &[E1, E2]), None);
    let made = create(&w, &w.second_hr, run, &ask).await.unwrap();
    let id = made.transfer.id;
    bank_file(&w, &w.hr, run, id).await;
    // With the same people it is made as often as needed.
    bank_file(&w, &w.hr, run, id).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET iban_enc = NULL, iban_bidx = NULL WHERE id = $1")
        .bind(w.people[E2])
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let input = WpsFileInput {
        transfer_id: Some(id),
        ..WpsFileInput::default()
    };
    let error = payroll::wps::export(&w.module, &caller(&w.hr), &meta(), run, &input)
        .await
        .unwrap_err();
    let told: Vec<_> = error
        .details
        .iter()
        .map(|d| (d.field.clone(), d.code.clone()))
        .collect();
    let person = format!("people[{}]", w.people[E2]);
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(
        told,
        [
            ("transfer_id".to_owned(), "BANK_FILE_EXPORTED".to_owned()),
            (person, "NO_IBAN".to_owned()),
        ]
    );
    // Each file that was made names its transfer; the refused one is not told.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let files: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT after_data FROM audit_events WHERE tenant_id = $1 AND action = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(payroll::wps::WPS_EXPORTED.code())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(files.len(), 2);
    for file in &files {
        assert_eq!(file["transfer_id"], serde_json::json!(id));
    }
    // He is in the transfer still: the same version, and paid once with it.
    let done = pay(&w, &w.second_hr, id, 1).await.unwrap();
    adds_up(&done.page);
    assert_eq!((done.transfer.people, done.left_out.len()), (2, 0));
    at_most_once(&w).await;
    w.db.drop_database().await;
}

/// The same file again has the same day and reference. Another day or kind is another file for the bank, which would pay both.
#[tokio::test]
async fn a_file_made_again_keeps_its_day_unless_somebody_knows() {
    let mut w = banked().await;
    with_keys(&mut w).await;
    let run = locked(&w, "2026-10").await;
    let rows = page(&w, &w.hr, run).await;
    let ask = form(SalaryPaymentWay::WageFile, targets(&rows, &[E1]), None);
    let id = create(&w, &w.hr, run, &ask).await.unwrap().transfer.id;
    let (first_day, other_day) = (day(2030, 1, 10), day(2030, 1, 11));
    let of = |value_date, wage_type, acknowledge_bank_file| WpsFileInput {
        transfer_id: Some(id),
        value_date,
        wage_type,
        acknowledge_bank_file,
        ..WpsFileInput::default()
    };
    let file = async |input: WpsFileInput| {
        payroll::wps::export(&w.module, &caller(&w.hr), &meta(), run, &input).await
    };
    let shown = async || {
        let found = transfers::get(&w.module, &caller(&w.hr), id).await.unwrap();
        (found.transfer.file_value_date, found.transfer.version)
    };
    assert_eq!(shown().await, (None, 1));
    let first = file(of(Some(first_day), None, false)).await.unwrap();
    let again = file(of(None, None, false)).await.unwrap();
    assert_eq!(
        (again.value_date, &again.file_reference),
        (first_day, &first.file_reference)
    );
    let exported = || conflict("acknowledge_bank_file BANK_FILE_EXPORTED");
    let settlements = Some(payroll::wps::WageType::Settlements);
    assert_eq!(
        refused(file(of(Some(other_day), None, false)).await),
        exported()
    );
    assert_eq!(
        refused(file(of(None, settlements, false)).await),
        exported()
    );
    assert_eq!(shown().await, (Some(first_day), 1));
    let other = file(of(Some(other_day), None, true)).await.unwrap();
    assert_ne!(other.file_reference, first.file_reference);
    // From now on that one is the file of the transfer.
    let again = file(of(None, None, false)).await.unwrap();
    assert_eq!(
        (again.value_date, again.file_reference),
        (other_day, other.file_reference)
    );
    assert_eq!(shown().await, (Some(other_day), 1));
    assert_eq!(
        refused(file(of(Some(first_day), None, false)).await),
        exported()
    );
    w.db.drop_database().await;
}

/// The number, the name of the pay group and the reference; together with the other filters, and the page after.
#[tokio::test]
async fn the_log_is_searched() {
    use PayrollTransferState::{Paid, Prepared};
    use SalaryPaymentWay::{Direct, WageFile};
    let w = banked().await;
    let run = locked(&w, "2026-10").await;
    let rows = page(&w, &w.second_hr, run).await;
    let first = form(WageFile, targets(&rows, &[E1]), None);
    create(&w, &w.second_hr, run, &first).await.unwrap();
    let paid = PayrollTransferPaid {
        reference: Some("TRX-77_A".into()),
        ..paid_on(11, 1)
    };
    let second = form(Direct, targets(&rows, &[E2]), Some(paid));
    create(&w, &w.second_hr, run, &second).await.unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE payroll_pay_groups SET name_ar = 'رواتب الفرع', name_en = 'Branch pay'")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let (one, two) = ((1, Prepared), (2, Paid));
    for (q, found) in [
        ("1", vec![one]),
        ("#2", vec![two]),
        (" trx-77 ", vec![two]),
        ("الفرع", vec![two, one]),
        ("branch", vec![two, one]),
        // No sign of a pattern means anything.
        ("%", vec![]),
        ("77__", vec![]),
        ("#3", vec![]),
        (" ", vec![two, one]),
    ] {
        let filter = TransferFilter {
            q: Some(q.into()),
            ..TransferFilter::default()
        };
        assert_eq!(log(&w, &w.hr, &filter).await, found, "{q}");
    }
    let both = TransferFilter {
        q: Some("branch".into()),
        state: Some(Paid),
        ..TransferFilter::default()
    };
    assert_eq!(log(&w, &w.hr, &both).await, [two]);
    let all = TransferFilter {
        state: None,
        ..both
    };
    let list = async |cursor| {
        let page = PageRequest::new(Some(1), cursor).unwrap();
        transfers::list(&w.module, &caller(&w.hr), &all, &page)
            .await
            .unwrap()
    };
    let newest = list(None).await;
    assert_eq!(newest.items[0].number, 2);
    let next = newest.page.next_cursor().map(str::to_owned);
    let older = list(next).await;
    assert_eq!(older.items[0].number, 1);
    assert!(!older.page.has_more());
    let long = TransferFilter {
        q: Some("x".repeat(101)),
        ..TransferFilter::default()
    };
    let page = PageRequest::new(None, None).unwrap();
    let refusal = transfers::list(&w.module, &caller(&w.hr), &long, &page).await;
    assert_eq!(refused(refusal), invalid("q TOO_LONG"));
    w.db.drop_database().await;
}

/// A role counts in its pay group only, and for what it gives.
#[tokio::test]
async fn a_role_in_the_pay_group_is_enough_there_and_nowhere_else() {
    use SalaryPaymentWay::WageFile;
    let w = banked().await;
    let run = locked(&w, "2026-10").await;
    let (here, elsewhere) = {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let here: Uuid = sqlx::query_scalar("SELECT pay_group_id FROM payroll_runs WHERE id = $1")
            .bind(run)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        let elsewhere: Uuid = sqlx::query_scalar(
            "INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar) VALUES ($1, $2, 'مجموعة') RETURNING id",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(w.entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        (here, elsewhere)
    };
    let pays = with_role(&w, here, "PAYMENT_OFFICER").await;
    let views = with_role(&w, here, "RUN_VIEWER").await;
    let stranger = with_role(&w, elsewhere, "PAYROLL_ADMIN").await;
    let forbidden = ErrorCode::Forbidden;
    let file = async |who: &Principal| {
        payroll::payment_block_file::rows(&w.module, &caller(who), &meta(), run, WageFile).await
    };

    let rows = page(&w, &w.hr, run).await;
    let ask = form(WageFile, targets(&rows, &[E1, HR1]), None);
    for who in [&views, &stranger] {
        assert_eq!(refused(create(&w, who, run, &ask).await).0, forbidden);
    }
    let made = create(&w, &pays, run, &ask).await.unwrap();
    let id = made.transfer.id;
    let all = TransferFilter::default();
    for (who, seen) in [(&pays, 1), (&views, 1), (&stranger, 0)] {
        assert_eq!(log(&w, who, &all).await.len(), seen);
    }
    let found = transfers::get(&w.module, &caller(&views), id)
        .await
        .unwrap();
    let may = found.transfer.allowed_actions;
    assert_eq!(may, [PayrollTransferAction::Export]);
    assert_eq!(file(&views).await.unwrap().rows.len(), 2);
    assert_eq!(refused(file(&pays).await).0, forbidden);
    assert_eq!(refused(file(&stranger).await).0, forbidden);
    for who in [&views, &stranger] {
        assert_eq!(refused(pay(&w, who, id, 1).await).0, forbidden);
        assert_eq!(refused(cancel(&w, who, id, 1).await).0, forbidden);
    }
    let found = transfers::get(&w.module, &caller(&stranger), id).await;
    assert_eq!(refused(found).0, forbidden);
    let found = transfers::blocks(&w.module, &caller(&stranger), run).await;
    assert_eq!(refused(found).0, forbidden);
    assert_eq!(pay(&w, &pays, id, 1).await.unwrap().transfer.people, 2);
    w.db.drop_database().await;
}

/// The account and the identity number: the last four, for who reads every employee file, and each such read is recorded.
#[tokio::test]
async fn the_file_of_a_block_masks_the_account_and_the_identity() {
    use SalaryPaymentWay::WageFile;
    let mut w = world().await;
    with_keys(&mut w).await;
    let run = locked(&w, "2026-10").await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let group: Uuid = sqlx::query_scalar("SELECT pay_group_id FROM payroll_runs WHERE id = $1")
        .bind(run)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    let views = with_role(&w, group, "RUN_VIEWER").await;
    let details = async |who: &Principal| {
        let file =
            payroll::payment_block_file::rows(&w.module, &caller(who), &meta(), run, WageFile)
                .await
                .unwrap();
        assert_eq!(file.rows[0].employee_code, "E1");
        file.rows[0].details.clone()
    };
    let reads = async || {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_events WHERE action = 'people.personal.list_view'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        count
    };
    assert_eq!(details(&views).await, BlockFileDetails::Hidden);
    assert_eq!(reads().await, 0);
    let BlockFileDetails::Shown {
        account, id_number, ..
    } = details(&w.hr).await
    else {
        panic!("HR reads every employee file");
    };
    assert_eq!(account.unwrap(), format!("{}4321", "*".repeat(20)));
    assert_eq!(id_number.unwrap(), "******0001");
    assert_eq!(reads().await, 1);
    w.db.drop_database().await;
}

/// An employee who has only this role in one pay group.
async fn with_role(w: &World, group: Uuid, role: &str) -> Principal {
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let member = member_with_role(migrator, app, w.tenant, DefaultRole::Employee).await;
    let mut tx = app.begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_pay_group_managers (tenant_id, pay_group_id, membership_id, role, created_by_membership_id) \
         VALUES ($1, $2, $3, $4, $3)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(group)
    .bind(member.membership_id)
    .bind(role)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    member
}

/// Gives the company its keys, and E1, E2 and HR1 an account and an identity number that can be opened (synthetic).
async fn with_keys(w: &mut World) {
    let keyring = Arc::new(Keyring::new(Arc::new(LocalKek::for_tests(7))));
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for index in [E1, E2, HR1] {
        let person = w.people[index];
        let mut sealed = Vec::new();
        for (column, value) in [
            ("iban_enc", format!("SA000000000000000000432{index}")),
            ("national_id_enc", format!("100000000{index}")),
        ] {
            let field = FieldRef {
                table: "employees",
                column,
                row: person.as_bytes(),
            };
            let value = keyring.seal_field(&mut tx, field, value.as_bytes()).await;
            sealed.push(value.unwrap());
        }
        sqlx::query(
            "UPDATE employees SET iban_enc = $2, iban_bidx = $4, national_id_enc = $3, national_id_bidx = $4 WHERE id = $1",
        )
        .bind(person)
        .bind(&sealed[0])
        .bind(&sealed[1])
        .bind([person.as_bytes().as_slice(); 2].concat())
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    w.module.keyring = Some(keyring);
}

/// Makes the bank file of a transfer; needs [`with_keys`].
async fn bank_file(w: &World, who: &Principal, run: Uuid, transfer: Uuid) {
    let input = WpsFileInput {
        transfer_id: Some(transfer),
        ..WpsFileInput::default()
    };
    payroll::wps::export(&w.module, &caller(who), &meta(), run, &input)
        .await
        .unwrap();
}

#[tokio::test]
async fn what_is_recorded_for_people_is_a_transfer_too() {
    use PayrollTransferState::{Cancelled, Paid};
    use SalaryPaymentWay::{Direct, WageFile};
    let w = banked().await;
    let run = locked(&w, "2026-10").await;
    let start = page(&w, &w.second_hr, run).await;
    let all = transfer(targets(&start, &[E1, E2, HR1]));
    record(&w, &w.second_hr, run, &all).await.unwrap();
    // One per way; a repeat makes none.
    record(&w, &w.second_hr, run, &all).await.unwrap();
    let now = blocks(&w, &w.second_hr, run).await;
    let wages = &block(&now, WageFile).transfers;
    assert_eq!((wages.len(), wages[0].people), (1, 2));
    assert!(wages[0].recorded_singly);
    assert_eq!(wages[0].reference.as_deref(), Some("TRX-001"));
    assert_eq!(block(&now, Direct).transfers[0].people, 1);
    let everything = TransferFilter::default();
    assert_eq!(log(&w, &w.hr, &everything).await, [(2, Paid), (1, Paid)]);

    // One of two is taken back: the other stays in it. With the last one it ends, and keeps whom it had.
    let wages = wages[0].id;
    let rows = page(&w, &w.second_hr, run).await;
    undo(&w, &w.second_hr, run, targets(&rows, &[E1]))
        .await
        .unwrap();
    let left = transfers::get(&w.module, &caller(&w.hr), wages)
        .await
        .unwrap();
    assert_eq!((left.transfer.state, left.transfer.people), (Paid, 1));
    assert_eq!(left.people[0].left, Some(TransferLeave::Undone));
    undo(&w, &w.second_hr, run, targets(&rows, &[HR1]))
        .await
        .unwrap();
    let ended = transfers::get(&w.module, &caller(&w.hr), wages)
        .await
        .unwrap()
        .transfer;
    assert_eq!((ended.state, ended.people), (Cancelled, 1));
    assert_eq!(ended.cancel_reason.as_deref(), Some(REASON));
    at_most_once(&w).await;

    // A signed sheet keeps a transfer until it is taken back.
    let direct = block(&blocks(&w, &w.hr, run).await, Direct).transfers[0].id;
    let rows = page(&w, &w.hr, run).await;
    sheet(&w, run, targets(&rows, &[E2]), day(2026, 11, 5))
        .await
        .unwrap();
    let signed = format!("people[{}] RECEIPT_RECORDED", w.people[E2]);
    assert_eq!(
        refused(cancel(&w, &w.hr, direct, 1).await),
        conflict(&signed)
    );
    let rows = page(&w, &w.hr, run).await;
    undo_sheet(&w, run, targets(&rows, &[E2])).await.unwrap();
    cancel(&w, &w.hr, direct, 1).await.unwrap();
    assert_eq!(page(&w, &w.hr, run).await.summary.paid.people, 0);
    w.db.drop_database().await;
}

/// What the release before 0177 recorded has no transfer. Without special cases the blocks are the net of the run.
#[tokio::test]
async fn a_payment_recorded_before_stays_in_its_block_without_a_transfer() {
    use SalaryPaymentWay::{Direct, WageFile};
    let w = banked().await;
    let run = locked(&w, "2026-10").await;
    for person in [E1, E2] {
        let code = stored(
            &w,
            "INSERT INTO payroll_salary_places (tenant_id, run_id, employee_id, amount, state, paid_on, method, reference) \
             SELECT tenant_id, run_id, employee_id, net_amount, 'HANDED_OVER', DATE '2026-11-01', 'BANK_TRANSFER', 'TRX-1' \
             FROM payroll_payslips WHERE run_id = $1 AND employee_id = $2",
            run,
            w.people[person],
        )
        .await;
        assert_eq!(code, None);
    }
    for statement in [
        "INSERT INTO payroll_payment_events (tenant_id, place_id, run_id, employee_id, seq, kind, by_membership_id) \
         SELECT s.tenant_id, s.id, s.run_id, s.employee_id, 1, 'RECORDED', m.id FROM payroll_salary_places s, \
         (SELECT id FROM user_memberships LIMIT 1) m WHERE s.run_id = $1 AND s.employee_id <> $2",
    ] {
        assert_eq!(stored(&w, statement, run, w.people[BELOW]).await, None);
    }
    let now = blocks(&w, &w.hr, run).await;
    for way in [WageFile, Direct] {
        let block = block(&now, way);
        assert_eq!((block.paid.people, block.transfers.len()), (1, 0));
    }
    assert_eq!(log(&w, &w.hr, &TransferFilter::default()).await, []);
    w.db.drop_database().await;
}

/// The SQLSTATE of `statement` from the app role, kept when it works.
async fn stored(w: &World, statement: &'static str, run: Uuid, person: Uuid) -> Option<String> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let result = sqlx::query(statement)
        .bind(run)
        .bind(person)
        .execute(&mut *tx)
        .await;
    match result {
        Ok(_) => {
            tx.commit().await.unwrap();
            None
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            error
                .as_database_error()
                .and_then(|e| e.code().map(|c| c.into_owned()))
        }
    }
}

/// Sent as HR does it, which ties the salaries carried to this month to the run; [`locked`] only writes the status. Nobody is
/// deducted more than he earns here, so nothing stops the sending.
async fn sent_and_locked(w: &World, month: &str) -> Uuid {
    let hr = caller(&w.hr);
    let input = PayrollRunInput {
        legal_entity_id: w.entity,
        month: month.into(),
    };
    let run = create_run(&w.module, &hr, &meta(), &input)
        .await
        .unwrap()
        .id;
    payroll::runs::calculate_run(&w.module, &hr, &meta(), run)
        .await
        .unwrap();
    payroll::runs::review(&w.module, &hr, &meta(), run)
        .await
        .unwrap();
    // Approved as the decision job does it.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE payroll_runs SET status = 'APPROVED', approved_at = now() WHERE id = $1")
        .bind(run)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let locked = payroll::runs::lock(&w.module, &hr, &meta(), run)
        .await
        .unwrap();
    assert_eq!(locked.status, RunStatus::Locked);
    run
}

#[tokio::test]
async fn a_salary_of_an_earlier_month_is_paid_with_the_later_transfer() {
    use SalaryPaymentWay::{Direct, WageFile};
    let mut w = banked().await;
    with_keys(&mut w).await;
    let october = locked(&w, "2026-10").await;
    let rows = page(&w, &w.hr, october).await;
    let next = SalaryCarryInput {
        payslips: targets(&rows, &[E2]),
        reason: REASON.into(),
        idempotency_key: Uuid::now_v7(),
    };
    carry::carry(&w.module, &caller(&w.hr), &meta(), october, &next)
        .await
        .unwrap();
    let now = blocks(&w, &w.hr, october).await;
    assert_eq!(now.totals.with_later.people, 1);
    assert!(now.blocks.iter().all(|b| b.way == WageFile));

    let november = sent_and_locked(&w, "2026-11").await;
    let now = blocks(&w, &w.hr, november).await;
    assert_eq!(now.totals.earlier.people, 1);
    let direct = block(&now, Direct);
    assert_eq!(direct.rest.people, 2);
    let both: Vec<SalaryPaymentTarget> = direct
        .people
        .iter()
        .map(|p| SalaryPaymentTarget {
            payslip_id: p.payslip_id,
            expected_version: p.version,
        })
        .collect();
    let made = create(&w, &w.hr, november, &form(Direct, both, None))
        .await
        .unwrap();
    assert_eq!(made.transfer.people, 2);
    // Its bank file has both months, so both are marked.
    bank_file(&w, &w.second_hr, november, made.transfer.id).await;
    for run in [october, november] {
        let run = payroll::runs::get(&w.module, &caller(&w.hr), run)
            .await
            .unwrap();
        assert!(run.wps_exported_at.is_some(), "{}", run.month);
    }
    let input = PayrollTransferPayInput {
        expected_version: 1,
        paid: paid_on(12, 1),
    };
    let id = made.transfer.id;
    let done = transfers::pay(&w.module, &caller(&w.hr), &meta(), id, &input)
        .await
        .unwrap();
    adds_up(&done.page);
    assert_eq!(block(&done.page, Direct).state, PaymentBlockState::Paid);
    let old = page(&w, &w.hr, october).await;
    assert_eq!(old.items[E2].status, SalaryPaymentStatus::HandedOver);
    // Cancelled: the old one goes with November again, and is free there.
    let back = cancel(&w, &w.hr, id, 2).await.unwrap();
    adds_up(&back.page);
    assert_eq!(back.page.totals.earlier.people, 1);
    assert_eq!(block(&back.page, Direct).rest.people, 2);
    at_most_once(&w).await;
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_prepared_transfer_keeps_its_run_locked() {
    use SalaryPaymentWay::WageFile;
    let w = banked().await;
    let owner = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::Owner,
    )
    .await;
    let run = locked(&w, "2026-12").await;
    let rows = page(&w, &w.hr, run).await;
    let ask = form(WageFile, targets(&rows, &[E1]), None);
    let made = create(&w, &w.hr, run, &ask).await.unwrap();
    let input = PayrollRunReopenInput {
        reason: REASON.into(),
        expected_reopen_count: 0,
        acknowledge_bank_file: false,
    };
    let reopen =
        async || payroll::reopen::reopen(&w.module, &caller(&owner), &meta(), run, &input).await;
    assert_eq!(refused(reopen().await), conflict("run RUN_HAS_TRANSFER"));
    // The database says the same to a release that does not know the table.
    let by_hand = database_refuses(
        &w,
        "UPDATE payroll_runs SET status = 'CALCULATED', needs_recalculation = true, approved_at = NULL, locked_at = NULL, \
         locked_by_membership_id = NULL, reopen_count = reopen_count + 1 WHERE id = $1 AND $2::uuid IS NOT NULL",
        run,
        w.people[E1],
    )
    .await;
    assert_eq!(by_hand.as_deref(), Some("23514"));
    cancel(&w, &w.hr, made.transfer.id, 1).await.unwrap();
    reopen().await.unwrap();
    payroll::runs::calculate_run(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    // The log keeps it, with the amounts it had.
    let kept = transfers::get(&w.module, &caller(&w.hr), made.transfer.id)
        .await
        .unwrap();
    assert_eq!(kept.transfer.people, 1);
    w.db.drop_database().await;
}

#[tokio::test]
async fn two_at_once_make_one_transfer() {
    use SalaryPaymentWay::WageFile;
    let w = banked().await;
    let run = locked(&w, "2026-10").await;
    let rows = page(&w, &w.second_hr, run).await;
    let mine = form(WageFile, targets(&rows, &[E1]), None);
    let his = form(WageFile, targets(&rows, &[E1, HR1]), Some(paid_on(11, 1)));
    let (a, b) = tokio::join!(
        create(&w, &w.hr, run, &mine),
        create(&w, &w.second_hr, run, &his)
    );
    let lost = match (a, b) {
        (Ok(_), lost) | (lost, Ok(_)) => refused(lost),
        both => panic!("one of them must be stored: {both:?}"),
    };
    assert!(
        [
            conflict("payslips[0] IN_TRANSFER"),
            conflict("payslips[0] ALREADY_PAID")
        ]
        .contains(&lost),
        "{lost:?}"
    );
    at_most_once(&w).await;
    assert_eq!(log(&w, &w.hr, &TransferFilter::default()).await.len(), 1);

    // One press of a button sent twice.
    let run = locked(&w, "2026-11").await;
    let rows = page(&w, &w.second_hr, run).await;
    let press = form(WageFile, targets(&rows, &[E1]), Some(paid_on(12, 1)));
    let (a, b) = tokio::join!(
        create(&w, &w.hr, run, &press),
        create(&w, &w.hr, run, &press)
    );
    assert_eq!(a.unwrap(), b.unwrap());
    // Paid and cancelled at the same moment: both in one order.
    let rows = page(&w, &w.hr, run).await;
    let direct = form(SalaryPaymentWay::Direct, targets(&rows, &[E2]), None);
    let id = create(&w, &w.hr, run, &direct).await.unwrap().transfer.id;
    let input = PayrollTransferPayInput {
        expected_version: 1,
        paid: paid_on(12, 1),
    };
    let (first, meta) = (caller(&w.hr), meta());
    let (a, b) = tokio::join!(
        transfers::pay(&w.module, &first, &meta, id, &input),
        cancel(&w, &w.second_hr, id, 1)
    );
    assert!(a.is_ok() != b.is_ok(), "{a:?} {b:?}");
    at_most_once(&w).await;
    blocks(&w, &w.hr, run).await;
    w.db.drop_database().await;
}

#[tokio::test]
async fn who_may_and_what_is_refused() {
    use SalaryPaymentWay::{Cash, NoWay, WageFile};
    let w = banked().await;
    let run = locked(&w, "2026-10").await;
    let rows = page(&w, &w.hr, run).await;
    let ask = form(WageFile, targets(&rows, &[E1]), None);
    let id = create(&w, &w.hr, run, &ask).await.unwrap().transfer.id;
    // An officer reads and changes nothing; an employee does neither.
    let seen = blocks(&w, &w.officer, run).await;
    assert!(seen.blocks.iter().all(|b| !b.may_transfer));
    assert_eq!(block(&seen, WageFile).transfers[0].allowed_actions, []);
    let forbidden = ErrorCode::Forbidden;
    for who in [&w.officer, &w.employee] {
        assert_eq!(refused(create(&w, who, run, &ask).await).0, forbidden);
        assert_eq!(refused(pay(&w, who, id, 1).await).0, forbidden);
        assert_eq!(refused(cancel(&w, who, id, 1).await).0, forbidden);
    }
    let employee = caller(&w.employee);
    let found = transfers::blocks(&w.module, &employee, run).await;
    assert_eq!(refused(found).0, forbidden);
    let found = transfers::get(&w.module, &employee, id).await;
    assert_eq!(refused(found).0, forbidden);
    let first = PageRequest::new(None, None).unwrap();
    let filter = TransferFilter::default();
    let found = transfers::list(&w.module, &employee, &filter, &first).await;
    assert_eq!(refused(found).0, forbidden);
    // Another company finds nothing of it.
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::HrAdmin,
    )
    .await;
    let unknown = ErrorCode::NotFound;
    assert_eq!(refused(pay(&w, &stranger, id, 1).await).0, unknown);
    assert_eq!(refused(cancel(&w, &stranger, id, 1).await).0, unknown);
    assert_eq!(refused(create(&w, &stranger, run, &ask).await).0, unknown);
    let found = transfers::get(&w.module, &caller(&stranger), id).await;
    assert_eq!(refused(found).0, unknown);
    assert_eq!(log(&w, &stranger, &filter).await, []);

    let free = targets(&rows, &[HR1]);
    let second = &w.second_hr;
    let twice = [free.clone(), free.clone()].concat();
    let late = PayrollTransferPaid {
        reason: "short".into(),
        ..paid_on(9, 30)
    };
    for (input, answer) in [
        (form(NoWay, free.clone(), None), invalid("way NOT_ALLOWED")),
        (
            form(Cash, free.clone(), None),
            invalid("way CASH_NOT_EXEMPT"),
        ),
        (form(WageFile, vec![], None), invalid("payslips REQUIRED")),
        (
            form(WageFile, twice, None),
            invalid("payslips[1] DUPLICATE"),
        ),
        (
            form(WageFile, free.clone(), Some(late)),
            invalid("paid.paid_on DATE_BEFORE_MONTH, paid.reason LENGTH"),
        ),
        (
            form(WageFile, targets(&rows, &[BELOW]), None),
            conflict("payslips[0] NOTHING_TO_PAY"),
        ),
    ] {
        assert_eq!(refused(create(&w, second, run, &input).await), answer);
    }

    // The second layer: a salary of a transfer is not paid without it, and a transfer ends only when they are free.
    let refuses = async |statement| database_refuses(&w, statement, run, w.people[E1]).await;
    for statement in [
        "INSERT INTO payroll_salary_places (tenant_id, run_id, employee_id, amount, state, paid_on, method, reference) \
         SELECT tenant_id, run_id, employee_id, net_amount, 'HANDED_OVER', DATE '2026-11-01', 'BANK_TRANSFER', 'TRX-1' \
         FROM payroll_payslips WHERE run_id = $1 AND employee_id = $2",
        "INSERT INTO payroll_salary_places (tenant_id, run_id, employee_id, amount, state, paid_on, method, transfer_id) \
         SELECT p.tenant_id, p.run_id, p.employee_id, p.net_amount, 'HANDED_OVER', DATE '2026-11-01', 'BANK_TRANSFER', m.transfer_id \
         FROM payroll_payslips p JOIN payroll_transfer_people m ON m.payslip_id = p.id WHERE p.run_id = $1 AND p.employee_id = $2",
        "UPDATE payroll_transfers SET state = 'CANCELLED', version = version + 1, cancelled_at = now(), \
         cancelled_by_membership_id = created_by_membership_id, cancel_reason = 'Synthetic reason' \
         WHERE run_id = $1 AND $2::uuid IS NOT NULL",
        "UPDATE payroll_transfer_people SET closed_at = now(), closed_as = 'UNDONE' WHERE run_id = $1 AND employee_id = $2",
        "INSERT INTO payroll_transfer_people (tenant_id, transfer_id, run_id, employee_id, payslip_id, amount) \
         SELECT p.tenant_id, t.id, p.run_id, p.employee_id, p.id, p.net_amount FROM payroll_payslips p \
         JOIN payroll_transfers t ON t.run_id = p.run_id WHERE p.run_id = $1 AND p.employee_id <> $2 AND p.net_amount > 0",
    ] {
        assert_eq!(
            refuses(statement).await.as_deref(),
            Some("23514"),
            "{statement}"
        );
    }
    w.db.drop_database().await;
}
