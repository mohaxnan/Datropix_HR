//! T-0280 S7 (q1086-1, -7, -8): the months of a leaver whose payroll run was locked without him. Everybody here was hired in 2020, so no
//! run asks about these months any more: only the settlement does.

use approvals::requests::{Decision, DecisionInput};
use approvals::stand_in::{DecideForInput, decide_for};
use eos::earlier_months::{
    self, EARLIER_MONTH_OWED, EARLIER_MONTH_PAID_LESS, EarlierMonthAnswer, EarlierMonthAnswerInput,
};
use eos::settlement_amounts::{self as amounts, SettlementEntryInput, SettlementEntryUpdate};
use payroll::late_joiners::{OwedEarlierMonth, OwedEarlierMonthState, owed_to};
use payroll::runs::EntryKind;

use super::*;

/// The operator's check: the facts of a request are those of its record.
const FACT_CHECK: &str = include_str!("../../../../bins/api/ops/builtin_request_facts.sql");
const REASON: &str = "synthetic: paid in cash in those days";

/// A run of `month` that is locked and has no payslip of anybody.
async fn locked_run(w: &World, month: &str) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let run: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end, created_by_membership_id) \
         SELECT $1, $2, m.d, (m.d + interval '1 month - 1 day')::date, $4 FROM (SELECT $3::date AS d) m RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.entity)
    .bind(format!("{month}-01"))
    .bind(w.hr.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    for status in ["CALCULATED", "REVIEWED", "APPROVED", "LOCKED"] {
        sqlx::query(
            "UPDATE payroll_runs SET status = $2, locked_at = CASE WHEN $2 = 'LOCKED' THEN now() END WHERE id = $1",
        )
        .bind(run)
        .bind(status)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    run
}

/// HR decided in a run that the next one pays it, and none did.
async fn decided_to_pay(w: &World, (run, employee): (Uuid, Uuid), month: &str) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_late_joiners (tenant_id, run_id, employee_id, month_start, decided_in_month, joined_on, decision, \
         amount, items, employed_days, decided_by_membership_id) \
         VALUES ($1, $2, $3, $4::date, ($4::date + interval '1 month')::date, DATE '2020-01-01', 'PAY', 900000, '[]', 30, $5)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(run)
    .bind(employee)
    .bind(format!("{month}-01"))
    .bind(w.hr.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn owed(w: &World, employee: Uuid) -> Vec<(String, OwedEarlierMonthState)> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let owed = owed_to(&mut tx, employee).await.unwrap();
    tx.rollback().await.unwrap();
    named(&owed)
}

fn named(owed: &[OwedEarlierMonth]) -> Vec<(String, OwedEarlierMonthState)> {
    let owed = owed.iter();
    owed.map(|one| (one.month.clone(), one.state)).collect()
}

fn outside() -> EarlierMonthAnswerInput {
    EarlierMonthAnswerInput {
        answer: EarlierMonthAnswer::PaidOutside,
        entry_id: None,
        reason: REASON.to_owned(),
        replaces: None,
    }
}

fn by_entry(entry_id: Option<Uuid>) -> EarlierMonthAnswerInput {
    EarlierMonthAnswerInput {
        answer: EarlierMonthAnswer::InSettlement,
        entry_id,
        reason: REASON.to_owned(),
        replaces: None,
    }
}

async fn answer(
    w: &World,
    who: &Principal,
    place: (Uuid, &str),
    input: &EarlierMonthAnswerInput,
) -> Result<Settlement, AppError> {
    earlier_months::answer(&w.eos, &caller(who), &meta(), place, input).await
}

/// The same, for the answer that is shown now.
async fn answer_anew(
    w: &World,
    (id, month): (Uuid, &str),
    input: EarlierMonthAnswerInput,
) -> Settlement {
    let read = settlements::get(&w.eos, &caller(&w.hr), id).await.unwrap();
    let answered = read.answered_months.iter().find(|one| one.month == month);
    let owed = read.owed_months.iter().find(|one| one.month == month);
    let input = EarlierMonthAnswerInput {
        replaces: answered
            .map(|one| one.id)
            .or(owed.and_then(|one| one.decision_id)),
        ..input
    };
    answer(w, &w.hr, (id, month), &input).await.unwrap()
}

async fn admin(w: &World) -> Principal {
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    member_with_role(migrator, app, w.tenant, DefaultRole::HrAdmin).await
}

async fn activation(w: &World, request: Uuid) -> i32 {
    approvals::requests::get(&w.eos.approvals, &caller(&w.owner), request)
        .await
        .unwrap()
        .request
        .activation
}

async fn approve(w: &World, request: Uuid) -> Result<(), AppError> {
    let input = DecisionInput {
        decision: Decision::Approve,
        activation: activation(w, request).await,
        comment: None,
    };
    let (engine, owner) = (&w.eos.approvals, caller(&w.owner));
    approvals::requests::decide(engine, &owner, &meta(), request, &input)
        .await
        .map(|_| ())
}

async fn added(w: &World, settlement: Uuid, kind: EntryKind, amount: i64) -> Uuid {
    let hr = caller(&w.hr);
    let offered = amounts::offered(&w.eos, &hr, settlement, kind, None)
        .await
        .unwrap();
    let input = SettlementEntryInput {
        kind,
        code: offered.items[0].code.clone(),
        amount: Money::from_halalas(amount),
        note: None,
        payment_way: None,
        idempotency_key: Uuid::now_v7(),
    };
    let after = amounts::add_entry(&w.eos, &hr, &meta(), settlement, &input)
        .await
        .unwrap();
    after.entries.last().unwrap().id
}

/// The sending: refused while nobody decided; what a run is to pay is only said. The confirming: refused for that one too, until
/// somebody says that it was paid outside.
#[tokio::test]
async fn nothing_is_sent_or_confirmed_while_a_month_is_owed() {
    use OwedEarlierMonthState::{DecidedNotPaid, Undecided};
    let w = world().await;
    let hr = caller(&w.hr);
    let worker = employee(&w, "S901", "INDEFINITE").await;
    locked_run(&w, "2024-10").await;
    let november = locked_run(&w, "2024-11").await;
    decided_to_pay(&w, (november, worker), "2024-11").await;
    let draft = settle(&w, worker, TerminationType::ContractEnd).await;
    let open = [
        ("2024-10".to_owned(), Undecided),
        ("2024-11".to_owned(), DecidedNotPaid),
    ];
    let read = settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert_eq!(named(&read.owed_months), open);
    assert!(warned(&read, EARLIER_MONTH_OWED));
    let printed = settlements::document(&w.eos, &hr, draft.id).await.unwrap();
    assert_eq!(printed.settlement.owed_months, read.owed_months);

    let error = settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap_err();
    refused(
        &error,
        ErrorCode::Conflict,
        "owed_months.2024-10",
        "EARLIER_MONTH_UNDECIDED",
    );
    let after = answer(&w, &w.hr, (draft.id, "2024-10"), &outside())
        .await
        .unwrap();
    assert_eq!(named(&after.owed_months), open[1..]);
    let [one] = &after.answered_months[..] else {
        panic!("{:?}", after.answered_months)
    };
    assert_eq!(
        (one.month.as_str(), one.answer, one.entry_id),
        ("2024-10", EarlierMonthAnswer::PaidOutside, None)
    );
    assert_eq!(one.reason, REASON);

    let sent = settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    assert_eq!(sent.status, SettlementStatus::PendingApproval);
    assert!(warned(&sent, EARLIER_MONTH_OWED));
    let request = sent.approval_request_id.unwrap();
    let error = approve(&w, request).await.unwrap_err();
    refused(
        &error,
        ErrorCode::Conflict,
        "owed_months.2024-11",
        "EARLIER_MONTH_NOT_PAID",
    );
    // It is sent: no addition is added any more, and that he was paid outside can still be said.
    let late = by_entry(Some(Uuid::now_v7()));
    let error = answer(&w, &w.hr, (draft.id, "2024-11"), &late)
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "status", "NOT_DRAFT");
    // q1111-5: nobody takes back what a colleague decided without having seen it.
    let error = answer(&w, &w.hr, (draft.id, "2024-11"), &outside())
        .await
        .unwrap_err();
    refused(
        &error,
        ErrorCode::Conflict,
        "replaces",
        "ANSWERED_MEANWHILE",
    );
    let after = answer_anew(&w, (draft.id, "2024-11"), outside()).await;
    assert!(after.owed_months.is_empty() && !warned(&after, EARLIER_MONTH_OWED));
    approve(&w, request).await.unwrap();
}

/// The paying: a month that came up after the confirmation stops it, and has its way out.
#[tokio::test]
async fn nothing_is_paid_while_a_month_is_owed() {
    let w = world().await;
    let hr = caller(&w.hr);
    let worker = employee(&w, "S902", "INDEFINITE").await;
    let draft = settle(&w, worker, TerminationType::ContractEnd).await;
    confirm_row(&w, draft.id).await;
    locked_run(&w, "2026-10").await;
    let november = locked_run(&w, "2026-11").await;
    decided_to_pay(&w, (november, worker), "2026-11").await;
    let pay = async || {
        let input = transfer(Uuid::now_v7(), "TRF-901");
        settlement_payments::record(&w.eos, &hr, &meta(), draft.id, &input).await
    };
    let error = pay().await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    let expected = [
        ("owed_months.2026-10", "EARLIER_MONTH_UNDECIDED"),
        ("owed_months.2026-11", "EARLIER_MONTH_NOT_PAID"),
    ]
    .map(|(field, code)| (field.to_owned(), code.to_owned()));
    assert_eq!(codes(&error), expected);
    for month in ["2026-10", "2026-11"] {
        answer_anew(&w, (draft.id, month), outside()).await;
    }
    let paid = pay().await.unwrap();
    assert!(paid.payment.is_some());
    let error = answer(&w, &w.hr, (draft.id, "2026-10"), &outside())
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "payment", "ALREADY_PAID");
    let read = settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert_eq!(read.answered_months.len(), 2);
}

/// An addition of the settlement pays the month. Without it the month is open again: it was deleted, also after the settlement was sent
/// back, or the settlement was cancelled. One month stands in one settlement only.
#[tokio::test]
async fn a_month_is_open_again_without_the_addition_that_pays_it() {
    let w = world().await;
    let hr = caller(&w.hr);
    let worker = employee(&w, "S903", "INDEFINITE").await;
    locked_run(&w, "2024-10").await;
    let open = [("2024-10".to_owned(), OwedEarlierMonthState::Undecided)];
    let draft = settle(&w, worker, TerminationType::ContractEnd).await;
    let place = (draft.id, "2024-10");
    let bonus = added(&w, draft.id, EntryKind::Addition, 900_000).await;
    let fee = added(&w, draft.id, EntryKind::Deduction, 100).await;
    let both = EarlierMonthAnswerInput {
        entry_id: Some(bonus),
        ..outside()
    };
    for (input, code) in [
        (by_entry(None), "REQUIRED"),
        (by_entry(Some(Uuid::now_v7())), "NOT_FOUND"),
        (by_entry(Some(fee)), "NOT_AN_ADDITION"),
        (both, "NOT_ALLOWED"),
    ] {
        let error = answer(&w, &w.hr, place, &input).await.unwrap_err();
        refused(&error, ErrorCode::ValidationFailed, "entry_id", code);
    }
    let after = answer(&w, &w.hr, place, &by_entry(Some(bonus)))
        .await
        .unwrap();
    assert!(after.owed_months.is_empty());
    assert_eq!(after.answered_months[0].entry_id, Some(bonus));

    // The settlement of somebody else answers for that person only, and only what is owed.
    let other = employee(&w, "S904", "INDEFINITE").await;
    let others = settle(&w, other, TerminationType::ContractEnd).await;
    let after = answer(&w, &w.hr, (others.id, "2024-10"), &outside())
        .await
        .unwrap();
    assert!(after.owed_months.is_empty());
    // q0167-4: an addition of that settlement pays nothing here.
    let foreign = added(&w, others.id, EntryKind::Addition, 900_000).await;
    let error = answer(&w, &w.hr, place, &by_entry(Some(foreign)))
        .await
        .unwrap_err();
    refused(&error, ErrorCode::ValidationFailed, "entry_id", "NOT_FOUND");
    let error = answer(&w, &w.hr, (others.id, "2024-09"), &outside())
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "month", "NOT_OWED");

    // Sent, sent back, and then the addition is deleted.
    settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE eos_settlements SET status = 'DRAFT' WHERE id = $1")
        .bind(draft.id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(owed(&w, worker).await.is_empty());
    amounts::delete_entry(&w.eos, &hr, &meta(), (draft.id, bonus), 1)
        .await
        .unwrap();
    assert_eq!(owed(&w, worker).await, open);
    let error = settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap_err();
    assert_eq!(codes(&error)[0].1, "EARLIER_MONTH_UNDECIDED");

    // Answered again, changed to another answer and back, and then the settlement is cancelled.
    let bonus = added(&w, draft.id, EntryKind::Addition, 900_000).await;
    for input in [by_entry(Some(bonus)), outside(), by_entry(Some(bonus))] {
        let given = input.answer;
        let after = answer_anew(&w, place, input).await;
        assert_eq!(after.answered_months.len(), 1);
        assert_eq!(after.answered_months[0].answer, given);
    }
    settlements::cancel(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    assert_eq!(owed(&w, worker).await, open);
    let error = answer(&w, &w.hr, place, &outside()).await.unwrap_err();
    refused(&error, ErrorCode::Conflict, "status", "CANCELLED");

    // The next settlement asks again. That he was paid outside stays true when that one is cancelled too.
    let next = settle(&w, worker, TerminationType::ContractEnd).await;
    answer(&w, &w.hr, (next.id, "2024-10"), &outside())
        .await
        .unwrap();
    settlements::cancel(&w.eos, &hr, &meta(), next.id)
        .await
        .unwrap();
    assert!(owed(&w, worker).await.is_empty());
    // q1111-4: the settlement after that one shows the answer, and can give another one.
    let last = settle(&w, worker, TerminationType::ContractEnd).await;
    let read = settlements::get(&w.eos, &hr, last.id).await.unwrap();
    assert_eq!(read.answered_months.len(), 1);
    assert!(read.answered_months[0].from_cancelled);
    let bonus = added(&w, last.id, EntryKind::Addition, 900_000).await;
    let after = answer_anew(&w, (last.id, "2024-10"), by_entry(Some(bonus))).await;
    let [one] = &after.answered_months[..] else {
        panic!("{:?}", after.answered_months)
    };
    assert!(!one.from_cancelled && one.entry_id == Some(bonus));
    let cancelled = settlements::get(&w.eos, &hr, next.id).await.unwrap();
    assert!(cancelled.answered_months.is_empty());
}

/// q1111-3: an addition lower than what a run was to pay is said to HR and to the approver, with both amounts. q1111-2: once the
/// settlement is sent, nobody says of a month its addition pays that it was paid outside.
#[tokio::test]
async fn an_addition_below_what_was_known_is_said_and_stays_once_it_is_sent() {
    let w = world().await;
    let hr = caller(&w.hr);
    let worker = employee(&w, "S906", "INDEFINITE").await;
    let october = locked_run(&w, "2024-10").await;
    decided_to_pay(&w, (october, worker), "2024-10").await;
    locked_run(&w, "2024-11").await;
    let draft = settle(&w, worker, TerminationType::ContractEnd).await;
    let place = (draft.id, "2024-10");
    let bonus = added(&w, draft.id, EntryKind::Addition, 900_000).await;
    let after = answer_anew(&w, place, by_entry(Some(bonus))).await;
    assert!(!warned(&after, EARLIER_MONTH_PAID_LESS));
    answer(&w, &w.hr, (draft.id, "2024-11"), &outside())
        .await
        .unwrap();
    let less = SettlementEntryUpdate {
        amount: Money::from_halalas(850_000),
        note: None,
        payment_way: None,
        expected_version: 1,
    };
    amounts::change_entry(&w.eos, &hr, &meta(), (draft.id, bonus), &less)
        .await
        .unwrap();
    let read = settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert!(warned(&read, EARLIER_MONTH_PAID_LESS));
    let one = &read.answered_months[0];
    assert_eq!(
        (one.entry_amount, one.run_amount),
        (Some(less.amount), Some(Money::from_halalas(900_000)))
    );
    let other = &read.answered_months[1];
    assert_eq!((other.entry_amount, other.run_amount), (None, None));

    let sent = settlements::submit(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    assert!(warned(&sent, EARLIER_MONTH_PAID_LESS));
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let facts: serde_json::Value =
        sqlx::query_scalar("SELECT facts FROM approval_requests WHERE id = $1")
            .bind(sent.approval_request_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(facts["earlier_months_paid_less"], 50_000);
    assert_eq!(facts["earlier_months_in_settlement"], 1);
    assert_eq!(facts["earlier_months_paid_outside"], 1);
    let differs = sqlx::query(FACT_CHECK).fetch_all(&mut *tx).await.unwrap();
    assert!(differs.is_empty(), "the facts are those of the record");
    drop(tx);

    let error = answer(&w, &w.hr, place, &outside()).await.unwrap_err();
    refused(&error, ErrorCode::Conflict, "status", "NOT_DRAFT");
    let read = settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert_eq!(read.answered_months[0].entry_id, Some(bonus));
}

/// q1121-2, -7: two people answer one month at once. The first answer stands, the other person is told; he replaces it by naming it, and
/// nobody replaces what he has not seen. The same answer again stores nothing.
#[tokio::test]
async fn two_people_answer_one_month_at_once() {
    let w = world().await;
    let worker = employee(&w, "S907", "INDEFINITE").await;
    locked_run(&w, "2024-10").await;
    let draft = settle(&w, worker, TerminationType::ContractEnd).await;
    let place = (draft.id, "2024-10");
    let bonus = added(&w, draft.id, EntryKind::Addition, 900_000).await;
    let colleague = admin(&w).await;
    let (paid, added) = (outside(), by_entry(Some(bonus)));
    let (one, two) = tokio::join!(
        answer(&w, &w.hr, place, &paid),
        answer(&w, &colleague, place, &added),
    );
    // (who, what) of the first answer and of the refused one.
    let hr = (&w.hr, &paid);
    let other = (&colleague, &added);
    let (stored, error, first, second) = match (one, two) {
        (Ok(stored), Err(error)) => (stored, error, hr, other),
        (Err(error), Ok(stored)) => (stored, error, other, hr),
        both => panic!("one of the two: {both:?}"),
    };
    let meanwhile = |error: &AppError| {
        refused(error, ErrorCode::Conflict, "replaces", "ANSWERED_MEANWHILE");
    };
    let rows = async || {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let rows: i64 =
            sqlx::query_scalar("SELECT count(*) FROM payroll_late_joiners WHERE employee_id = $1")
                .bind(worker)
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        rows
    };
    meanwhile(&error);
    let [shown] = &stored.answered_months[..] else {
        panic!("{:?}", stored.answered_months)
    };
    assert_eq!(shown.answer, first.1.answer);
    let again = answer(&w, first.0, place, first.1).await.unwrap();
    assert_eq!(again.answered_months, stored.answered_months);
    assert_eq!(rows().await, 1);
    // The same answer of somebody else is another one.
    meanwhile(&answer(&w, second.0, place, first.1).await.unwrap_err());

    let replacing = EarlierMonthAnswerInput {
        replaces: Some(shown.id),
        ..second.1.clone()
    };
    let after = answer(&w, second.0, place, &replacing).await.unwrap();
    assert_eq!(after.answered_months.len(), 1);
    assert_eq!(after.answered_months[0].answer, second.1.answer);
    assert_eq!(rows().await, 2);
    // His own page still shows the first answer.
    let late = EarlierMonthAnswerInput {
        replaces: Some(shown.id),
        ..first.1.clone()
    };
    meanwhile(&answer(&w, first.0, place, &late).await.unwrap_err());
    let read = settlements::get(&w.eos, &caller(&w.hr), draft.id)
        .await
        .unwrap();
    assert_eq!(read.answered_months, after.answered_months);
}

/// Who may answer: HR, not for himself, and then he does not approve the settlement. Another company finds nothing.
#[tokio::test]
async fn who_answers_a_month() {
    let w = world().await;
    let worker = employee(&w, "S905", "INDEFINITE").await;
    locked_run(&w, "2024-10").await;
    let draft = settle(&w, worker, TerminationType::ContractEnd).await;
    let place = (draft.id, "2024-10");
    let error = answer(&w, &w.stranger, place, &outside())
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    for role in [
        DefaultRole::HrOfficer,
        DefaultRole::Manager,
        DefaultRole::Employee,
    ] {
        let (migrator, app) = (w.db.migrator(), w.db.app_user());
        let who = member_with_role(migrator, app, w.tenant, role).await;
        let error = answer(&w, &who, place, &outside()).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden);
    }
    for (month, reason, field, code) in [
        ("2024-1x", REASON, "month", "INVALID_FORMAT"),
        ("2024-10", "  short  ", "reason", "LENGTH"),
    ] {
        let input = EarlierMonthAnswerInput {
            reason: reason.to_owned(),
            ..outside()
        };
        let error = answer(&w, &w.hr, (draft.id, month), &input)
            .await
            .unwrap_err();
        refused(&error, ErrorCode::ValidationFailed, field, code);
    }
    let himself = admin(&w).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET membership_id = $2 WHERE id = $1")
        .bind(worker)
        .bind(himself.membership_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let error = answer(&w, &himself, place, &outside()).await.unwrap_err();
    refused(
        &error,
        ErrorCode::ValidationFailed,
        "settlement_id",
        "OWN_SETTLEMENT",
    );

    let maker = admin(&w).await;
    answer(&w, &maker, place, &outside()).await.unwrap();
    let sent = settlements::submit(&w.eos, &caller(&w.hr), &meta(), draft.id)
        .await
        .unwrap();
    let request = sent.approval_request_id.unwrap();
    let input = DecideForInput {
        decision: Decision::Approve,
        activation: activation(&w, request).await,
        reason: "synthetic: the owner is travelling".to_owned(),
    };
    let error = decide_for(&w.eos.approvals, &caller(&maker), &meta(), request, &input)
        .await
        .unwrap_err();
    refused(
        &error,
        ErrorCode::Conflict,
        "member",
        "PREPARED_THE_SETTLEMENT",
    );
}
