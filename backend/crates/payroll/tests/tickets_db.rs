//! Flight tickets (T-0297, migration 0175): what refuses a request and what only its approval, the amount, how it reaches a payroll run
//! once, cancelling, the switch of its item, rights and tenant isolation. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod group_world;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use access::testing::{member_with_role, tenant_with_roles};
use access::{DefaultRole, Principal};
use approvals::chain::{OnTimeout, StepActor, StepSpec};
use approvals::requests::{CancelInput, Decision, DecisionInput};
use chrono::NaiveDate;
use db::TenantTx;
use group_world::{
    REGISTRY, World, caller, drain, forbidden, locked, member, meta, refused, world,
};
use kernel::{AppError, ErrorCode, Money, PageRequest};
use payroll::entry_ways::EntryPaymentWay::{InRun, OutsideRun};
use payroll::item_settings::{self, PayItemSettingInput, PaymentWay};
use payroll::pay_items::PayItemKind;
use payroll::payslips::Payslip;
use payroll::runs::{EntryKind, RunEntryInput};
use payroll::ticket_policy::{self, TicketCostInput, TicketPayment, TicketPolicyInput};
use payroll::tickets::{
    self, AmountGuard, Ticket, TicketFilter, TicketForm, TicketInput, TicketProblem,
};
use payroll::trips::{TripStatus, TripWithdrawInput};
use uuid::Uuid;

const TICKET: &str = "ADD_READY_FLIGHT_TICKET";
const WHY: &str = "Synthetic reason";
const CONFLICT: ErrorCode = ErrorCode::Conflict;

async fn version(w: &World) -> i32 {
    ticket_policy::get(&w.module, &caller(&w.hr))
        .await
        .unwrap()
        .version
}

/// `family`: how many of his family at most, None without family.
async fn policy(w: &World, pays: TicketPayment, family: Option<i32>) {
    let input = TicketPolicyInput {
        pays,
        includes_family: family.is_some(),
        max_family_members: family.unwrap_or(0),
        expected_version: version(w).await,
    };
    ticket_policy::set(&w.module, &caller(&w.hr), &meta(), &input)
        .await
        .unwrap();
}

/// What a ticket costs for Saudis, as everybody in the test world is.
async fn cost(w: &World, amount: i64) {
    cost_is(w, Some(amount)).await;
}

async fn cost_is(w: &World, amount: Option<i64>) {
    let input = TicketCostInput {
        amount: amount.map(Money::from_halalas),
        expected_version: version(w).await,
    };
    ticket_policy::set_cost(&w.module, &caller(&w.hr), &meta(), "SAU", &input)
        .await
        .unwrap();
}

/// Family members in his file, each kept for these purposes.
async fn family(w: &World, person: usize, kept_for: &[&[&str]]) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for purposes in kept_for {
        sqlx::query(
            "INSERT INTO employee_dependants (tenant_id, employee_id, relationship, purposes) VALUES ($1, $2, 'SON', $3)",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(w.people[person])
        .bind(*purposes)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
}

fn for_person(w: &World, person: usize, family_members: i32) -> TicketInput {
    TicketInput {
        employee_id: Some(w.people[person]),
        year: 2027,
        family_members,
    }
}

async fn ask(w: &World, who: &Principal, input: &TicketInput) -> Result<Ticket, AppError> {
    tickets::submit(&w.module, &caller(who), &meta(), input).await
}

async fn form(w: &World, person: usize) -> TicketForm {
    tickets::form(&w.module, &caller(&w.hr), Some(w.people[person]))
        .await
        .unwrap()
}

async fn read(w: &World, id: Uuid) -> Ticket {
    tickets::get(&w.module, &caller(&w.hr), id).await.unwrap()
}

async fn withdraw(w: &World, who: &Principal, id: Uuid) -> Result<Ticket, AppError> {
    let input = TripWithdrawInput { reason: WHY.into() };
    tickets::withdraw(&w.module, &caller(who), &meta(), id, &input).await
}

/// The decision of `who`, who sees the request as it is now.
async fn answers(
    w: &World,
    who: &Principal,
    ticket: &Ticket,
    decision: Decision,
) -> Result<(), AppError> {
    let amount = read(w, ticket.id).await.amount;
    answers_seeing(w, who, ticket, decision, amount.map(Money::halalas)).await
}

/// The decision of `who`, who saw this amount, as the api wires it, without the job that applies it.
async fn answers_seeing(
    w: &World,
    who: &Principal,
    ticket: &Ticket,
    decision: Decision,
    amount: Option<i64>,
) -> Result<(), AppError> {
    let seen = payroll::agreed::SeenAmount(amount.map(Money::from_halalas));
    let engine = w.module.attendance.approvals.clone();
    let engine = engine
        .with_decide_guard(Arc::new(AmountGuard))
        .with_last_approval(Arc::new(seen));
    let id = ticket.approval_request_id.unwrap();
    let seen = approvals::requests::get(&engine, &caller(who), id)
        .await
        .unwrap();
    let input = DecisionInput {
        decision,
        activation: seen.request.activation,
        comment: (decision != Decision::Approve).then(|| WHY.to_owned()),
    };
    approvals::requests::decide(&engine, &caller(who), &meta(), id, &input)
        .await
        .map(|_| ())
}

/// His own ticket of 2027, asked for by HR and approved by `other`.
async fn approved(w: &World, other: &Principal, person: usize) -> Uuid {
    let ticket = ask(w, &w.hr, &for_person(w, person, 0)).await.unwrap();
    answers(w, other, &ticket, Decision::Approve).await.unwrap();
    drain(w).await;
    ticket.id
}

async fn payslip(w: &World, run: Uuid, person: usize) -> Payslip {
    payroll::payslips::get(&w.module, &caller(&w.hr), run, w.people[person])
        .await
        .unwrap()
}

/// The amounts of the ticket item on a payslip: in the salary, and by hand outside it.
fn amounts(slip: &Payslip) -> (Vec<i64>, Vec<i64>) {
    let inside = slip.lines.iter().filter(|line| line.code == TICKET);
    let outside = slip
        .facts
        .outside_run
        .iter()
        .filter(|one| one.code == TICKET);
    (
        inside.map(|line| line.amount).collect(),
        outside.map(|one| one.amount).collect(),
    )
}

async fn carrier(w: &World, ticket: Uuid) -> Option<Uuid> {
    read(w, ticket).await.payment.map(|payment| payment.run_id)
}

async fn setting(w: &World, input: PayItemSettingInput) -> Result<(), AppError> {
    let (by, kind) = (caller(&w.hr), PayItemKind::Addition);
    let now = item_settings::get(&w.module, &by, kind, TICKET, None)
        .await
        .unwrap();
    let input = PayItemSettingInput {
        expected_version: now.version,
        ..input
    };
    item_settings::set(&w.module, &by, &meta(), (kind, TICKET), None, &input)
        .await
        .map(|_| ())
}

async fn switch(w: &World, on: bool) -> Result<(), AppError> {
    let input = PayItemSettingInput {
        enabled: Some(Some(on)),
        ..Default::default()
    };
    setting(w, input).await
}

#[tokio::test]
async fn the_policy_and_his_file_say_what_can_be_asked_for() {
    let w = world().await;
    let him = for_person(&w, 0, 0);
    let refuses = async |input: TicketInput, field: &str, why: &str| {
        refused(ask(&w, &w.hr, &input).await, CONFLICT, field, why);
    };

    // No policy, then one by the contract: nobody knows what a ticket pays.
    assert_eq!(
        form(&w, 0).await.problem,
        Some(TicketProblem::NoTicketPolicy)
    );
    refuses(him, "employee_id", "NO_TICKET_POLICY").await;
    policy(&w, TicketPayment::ByContract, None).await;
    assert_eq!(
        form(&w, 0).await.problem,
        Some(TicketProblem::TicketByContractOpen)
    );
    refuses(him, "employee_id", "TICKET_BY_CONTRACT_OPEN").await;

    // Two of his family are kept for travel tickets; the policy allows one, then five.
    family(
        &w,
        0,
        &[
            &["TRAVEL_TICKET"],
            &["MEDICAL_INSURANCE", "TRAVEL_TICKET"],
            &["MEDICAL_INSURANCE"],
        ],
    )
    .await;
    policy(&w, TicketPayment::Yearly, None).await;
    assert_eq!(form(&w, 0).await.max_family_members, 0);
    policy(&w, TicketPayment::Yearly, Some(1)).await;
    assert_eq!(form(&w, 0).await.max_family_members, 1);
    policy(&w, TicketPayment::Yearly, Some(5)).await;
    cost(&w, 90_000).await;
    let offered = form(&w, 0).await;
    assert_eq!(
        (offered.year, offered.max_family_members, offered.problem),
        (2027, 2, None)
    );
    assert_eq!(offered.cost, Some(Money::from_halalas(90_000)));
    assert!(offered.amounts_shown && !offered.stopped && !offered.already_requested);
    assert_eq!(form(&w, 1).await.max_family_members, 0);
    let three = TicketInput {
        family_members: 3,
        ..him
    };
    refuses(three, "family_members", "TOO_MANY_FAMILY_MEMBERS").await;

    let broken = ErrorCode::ValidationFailed;
    for (input, field, why) in [
        (TicketInput { year: 2026, ..him }, "year", "NOT_THIS_YEAR"),
        (TicketInput { year: 2028, ..him }, "year", "NOT_THIS_YEAR"),
        (
            TicketInput {
                family_members: 11,
                ..him
            },
            "family_members",
            "OUT_OF_RANGE",
        ),
        (
            TicketInput {
                employee_id: None,
                ..him
            },
            "employee_id",
            "NOT_LINKED",
        ),
    ] {
        refused(ask(&w, &w.hr, &input).await, broken, field, why);
    }

    let two = TicketInput {
        family_members: 2,
        ..him
    };
    let ticket = ask(&w, &w.hr, &two).await.unwrap();
    assert_eq!(
        (ticket.status, ticket.tickets, ticket.problem),
        (TripStatus::Pending, 3, None)
    );
    assert_eq!(ticket.amount, Some(Money::from_halalas(270_000)));
    assert_eq!(ticket.terms.as_ref().unwrap().nationality, "SAU");
    assert_eq!(ticket.paid_in_month, None);
    // The form counts to today, which is April 2027 here; the request to the moment the database stored it.
    assert_eq!(ticket.hire_date, offered.hire_date);
    assert_eq!(offered.service_months, 87);
    assert!(ticket.service_months >= 84);
    assert!(
        !ticket.may_withdraw,
        "one that waits is cancelled in its request"
    );
    let request = approvals::requests::get(
        &w.module.attendance.approvals,
        &caller(&w.hr),
        ticket.approval_request_id.unwrap(),
    )
    .await
    .unwrap();
    let facts = serde_json::to_value(&request.request.facts).unwrap();
    assert_eq!(
        facts,
        serde_json::json!({
            "ticket_year": 2027, "ticket_count": 3, "family_members": 2,
            "hire_date": ticket.hire_date.to_string(), "ticket_paid_this_year": false,
        }),
        "no amount"
    );
    // One a year; of another employee it is free.
    refuses(him, "year", "ONE_A_YEAR").await;
    assert!(form(&w, 0).await.already_requested);
    ask(&w, &w.hr, &for_person(&w, 1, 0)).await.unwrap();

    // Who has left asks for nothing.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE employees SET status = 'INACTIVE', end_date = DATE '2027-03-31' WHERE id = $1",
    )
    .bind(w.people[2])
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    refuses(for_person(&w, 2, 0), "employee_id", "NOT_EMPLOYED").await;
    w.db.drop_database().await;
}

#[tokio::test]
async fn without_a_cost_only_the_last_approval_waits_and_a_refusal_frees_the_year() {
    let w = world().await;
    let other = member(&w, DefaultRole::HrAdmin).await;
    policy(&w, TicketPayment::Yearly, Some(2)).await;
    family(&w, 0, &[&["TRAVEL_TICKET"]]).await;
    let new = async || ask(&w, &w.hr, &for_person(&w, 0, 1)).await.unwrap();
    let refuses = async |ticket: &Ticket, why: &str| {
        let answer = answers(&w, &other, ticket, Decision::Approve).await;
        refused(answer, CONFLICT, "ticket", why);
    };

    let first = new().await;
    assert_eq!(first.problem, Some(TicketProblem::NoTicketCost));
    assert!(first.terms.is_none() && first.amount.is_none());
    refuses(&first, "NO_TICKET_COST").await;
    answers(&w, &other, &first, Decision::Reject).await.unwrap();
    drain(&w).await;
    assert_eq!(read(&w, first.id).await.status, TripStatus::Rejected);
    refused(
        withdraw(&w, &w.hr, first.id).await,
        CONFLICT,
        "status",
        "NOT_APPROVED",
    );

    // The year is free again. Cancelled by who asked: free once more.
    let second = new().await;
    approvals::requests::cancel(
        &w.module.attendance.approvals,
        &caller(&w.hr),
        &meta(),
        second.approval_request_id.unwrap(),
        &CancelInput { comment: None },
    )
    .await
    .unwrap();
    drain(&w).await;
    assert_eq!(read(&w, second.id).await.status, TripStatus::Cancelled);

    // The policy takes no family any more, then it does, and a cost is written: what it pays is what the policy says at the approval.
    let third = new().await;
    policy(&w, TicketPayment::Yearly, None).await;
    refuses(&third, "TOO_MANY_FAMILY_MEMBERS").await;
    policy(&w, TicketPayment::ByContract, None).await;
    refuses(&third, "TICKET_BY_CONTRACT_OPEN").await;
    policy(&w, TicketPayment::Yearly, Some(1)).await;
    cost(&w, 80_000).await;
    assert_eq!(
        read(&w, third.id).await.amount,
        Some(Money::from_halalas(160_000))
    );
    // He approves what he saw (q1151-2).
    for seen in [None, Some(80_000)] {
        refused(
            answers_seeing(&w, &other, &third, Decision::Approve, seen).await,
            CONFLICT,
            "seen_amount",
            "AMOUNT_CHANGED",
        );
    }
    answers_seeing(&w, &other, &third, Decision::Approve, Some(160_000))
        .await
        .unwrap();
    drain(&w).await;
    // Emptied after the approval: it keeps what it was approved with.
    cost_is(&w, None).await;
    assert_eq!(
        read(&w, third.id).await.amount,
        Some(Money::from_halalas(160_000))
    );
    cost(&w, 1).await;
    let done = read(&w, third.id).await;
    assert_eq!(
        (done.status, done.amount, done.problem),
        (
            TripStatus::Approved,
            Some(Money::from_halalas(160_000)),
            None
        )
    );
    let terms = done.terms.unwrap();
    assert_eq!((terms.cost.halalas(), terms.tickets), (80_000, 2));

    // The policy changed between the last approval and the job that applies it: it pays what he saw.
    withdraw(&w, &w.hr, third.id).await.unwrap();
    let fourth = new().await;
    answers(&w, &other, &fourth, Decision::Approve)
        .await
        .unwrap();
    policy(&w, TicketPayment::ByContract, None).await;
    drain(&w).await;
    let kept = read(&w, fourth.id).await;
    assert_eq!(
        (kept.status, kept.amount, kept.problem),
        (TripStatus::Approved, Some(Money::from_halalas(2)), None)
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn an_approved_ticket_is_paid_once_and_stays_in_the_run_that_was_locked() {
    let w = world().await;
    let other = member(&w, DefaultRole::HrAdmin).await;
    let group = w.default_group().await;
    policy(&w, TicketPayment::Yearly, None).await;
    cost(&w, 90_000).await;
    let run = w.open(group, "2027-01").await;
    let before = w.calculate(run).await.net_total.halalas();
    let ticket = approved(&w, &other, 0).await;
    assert!(w.run(run).await.needs_recalculation);
    // By hand outside the run until the company says otherwise.
    assert_eq!(w.calculate(run).await.net_total.halalas(), before);
    assert_eq!(amounts(&payslip(&w, run, 0).await), (vec![], vec![90_000]));
    assert_eq!(read(&w, ticket).await.payment.unwrap().way, OutsideRun);
    let in_salary = PayItemSettingInput {
        enabled: Some(Some(true)),
        payment_way: Some(PaymentWay::InRun),
        ..Default::default()
    };
    setting(&w, in_salary).await.unwrap();
    for _ in 0..2 {
        assert_eq!(w.calculate(run).await.net_total.halalas(), before + 90_000);
    }
    assert_eq!(amounts(&payslip(&w, run, 0).await), (vec![90_000], vec![]));
    assert_eq!(amounts(&payslip(&w, run, 1).await), (vec![], vec![]));
    assert_eq!(read(&w, ticket).await.payment.unwrap().way, InRun);

    // Cancelled while the run is open: it pays nothing for it, and the year is free for another one.
    let gone = withdraw(&w, &w.hr, ticket).await.unwrap();
    assert_eq!(gone.status, TripStatus::Withdrawn);
    assert!(gone.payment.is_none() && !gone.may_withdraw);
    assert!(w.run(run).await.needs_recalculation);
    assert_eq!(w.calculate(run).await.net_total.halalas(), before);
    assert_eq!(
        withdraw(&w, &w.hr, ticket).await.unwrap(),
        gone,
        "sent twice"
    );
    let second = approved(&w, &other, 0).await;
    w.calculate(run).await;
    assert_eq!(
        read(&w, second).await.paid_in_month,
        None,
        "the run is open"
    );
    locked(&w, run).await;
    let paid = read(&w, second).await;
    assert_eq!(paid.paid_in_month.as_deref(), Some("2027-01"));
    assert_eq!(form(&w, 0).await.paid_in_month.as_deref(), Some("2027-01"));
    refused(
        withdraw(&w, &w.hr, second).await,
        CONFLICT,
        "status",
        "IN_PAYROLL",
    );

    // The next month does not pay it again, and takes one that was approved late. A deleted run gives it back.
    let late = approved(&w, &other, 1).await;
    let february = w.open(group, "2027-02").await;
    w.calculate(february).await;
    assert_eq!(amounts(&payslip(&w, february, 0).await).0, [0; 0]);
    assert_eq!(amounts(&payslip(&w, february, 1).await).0, [90_000]);
    assert_eq!(carrier(&w, second).await, Some(run));
    assert_eq!(carrier(&w, late).await, Some(february));
    payroll::run_delete::delete(&w.module, &caller(&w.hr), &meta(), february)
        .await
        .unwrap();
    assert_eq!(carrier(&w, late).await, None);
    w.db.drop_database().await;
}

/// A ticket HR types into a run is warned about while an approved one waits, and who approves the next one sees that it was paid.
#[tokio::test]
async fn a_ticket_typed_by_hand_is_seen() {
    let w = world().await;
    let other = member(&w, DefaultRole::HrAdmin).await;
    policy(&w, TicketPayment::Yearly, None).await;
    cost(&w, 90_000).await;
    let run = w.open(w.default_group().await, "2027-01").await;
    approved(&w, &other, 0).await;
    for (person, warned) in [(0, Some(TICKET)), (1, None)] {
        let input = RunEntryInput {
            days: None,
            employee_id: w.people[person],
            kind: EntryKind::Addition,
            code: Some(TICKET.to_owned()),
            name_ar: None,
            name_en: None,
            amount: Some(Money::from_halalas(50_000)),
            overtime_minutes: None,
            note: None,
            idempotency_key: None,
            consent_on: None,
            reason: None,
            payment_way: None,
        };
        let typed = payroll::runs::add_entry(&w.module, &caller(&w.hr), &meta(), run, &input)
            .await
            .unwrap();
        assert_eq!(typed.also_taken_by_system.as_deref(), warned);
    }
    w.calculate(run).await;
    locked(&w, run).await;
    let ticket = ask(&w, &w.hr, &for_person(&w, 1, 0)).await.unwrap();
    assert_eq!(ticket.paid_in_month.as_deref(), Some("2027-01"));
    w.db.drop_database().await;
}

/// Approved in December, paid in January: it was the ticket of the old year, and the new year's is still unpaid (q1151-1).
#[tokio::test]
async fn a_ticket_of_last_year_paid_this_year_is_not_this_years() {
    let w = world().await;
    policy(&w, TicketPayment::Yearly, None).await;
    cost(&w, 90_000).await;
    let him = for_person(&w, 0, 0);
    let first = ask(&w, &w.hr, &him).await.unwrap();
    // Nobody can ask for last year today, so its request is written as the decision job left it in December.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let old: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_ticket_requests (tenant_id, employee_id, year, family_members, requested_by_membership_id) \
         VALUES ($1, $2, 2026, 0, $3) RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.people[0])
    .bind(w.hr.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE payroll_ticket_requests SET status = 'APPROVED', decided_at = '2026-12-28T09:00:00Z', terms = $2, amount = 90000 \
         WHERE id = $1",
    )
    .bind(old)
    .bind(serde_json::to_value(first.terms.unwrap()).unwrap())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let run = w.open(w.default_group().await, "2027-01").await;
    w.calculate(run).await;
    locked(&w, run).await;
    assert_eq!(carrier(&w, old).await, Some(run));
    assert_eq!(
        read(&w, old).await.paid_in_month.as_deref(),
        Some("2027-01")
    );
    assert_eq!(read(&w, first.id).await.paid_in_month, None);
    assert_eq!(form(&w, 0).await.paid_in_month, None);

    // The fact a chain can have a condition on says the same.
    approvals::requests::cancel(
        &w.module.attendance.approvals,
        &caller(&w.hr),
        &meta(),
        first.approval_request_id.unwrap(),
        &CancelInput { comment: None },
    )
    .await
    .unwrap();
    drain(&w).await;
    let again = ask(&w, &w.hr, &him).await.unwrap();
    let request = approvals::requests::get(
        &w.module.attendance.approvals,
        &caller(&w.hr),
        again.approval_request_id.unwrap(),
    )
    .await
    .unwrap();
    let facts = serde_json::to_value(&request.request.facts).unwrap();
    assert_eq!(facts["ticket_paid_this_year"], serde_json::json!(false));
    w.db.drop_database().await;
}

/// The settlements with the ticket item, as eos would tell them: whose, and up to which last working day; and the requests that an
/// addition names.
#[derive(Default)]
struct Settlements(Mutex<HashMap<Uuid, NaiveDate>>, Mutex<HashSet<Uuid>>);

impl payroll::Leavers for Settlements {
    fn among<'a>(
        &'a self,
        _: &'a mut TenantTx,
        _: &'a [Uuid],
    ) -> loans::MonthsFuture<'a, HashSet<Uuid>> {
        Box::pin(async { Ok(HashSet::new()) })
    }

    fn settled_to<'a>(
        &'a self,
        _: &'a mut TenantTx,
        _: &'a [Uuid],
    ) -> loans::MonthsFuture<'a, HashMap<Uuid, NaiveDate>> {
        Box::pin(async { Ok(HashMap::new()) })
    }

    fn settled_by_hand<'a>(
        &'a self,
        _: &'a mut TenantTx,
        _: &'a [Uuid],
        code: &'a str,
    ) -> loans::MonthsFuture<'a, HashMap<Uuid, NaiveDate>> {
        Box::pin(async move {
            assert_eq!(code, TICKET);
            Ok(self.0.lock().unwrap().clone())
        })
    }

    fn requests_in_settlement<'a>(
        &'a self,
        _: &'a mut TenantTx,
        code: &'a str,
        requests: &'a [Uuid],
    ) -> loans::MonthsFuture<'a, HashSet<Uuid>> {
        Box::pin(async move {
            assert_eq!(code, TICKET);
            let taken = self.1.lock().unwrap();
            Ok(requests
                .iter()
                .copied()
                .filter(|id| taken.contains(id))
                .collect())
        })
    }
}

/// q1150-1 for tickets: what a settlement pays by hand is in no run. One he asked for after the last working day of that settlement is, also
/// when it is of the same year.
#[tokio::test]
async fn a_ticket_settled_by_hand_is_in_no_run() {
    let mut w = world().await;
    let settlements = Arc::new(Settlements::default());
    w.module = w.module.clone().with_leavers(settlements.clone());
    let other = member(&w, DefaultRole::HrAdmin).await;
    policy(&w, TicketPayment::Yearly, None).await;
    cost(&w, 90_000).await;
    let ticket = approved(&w, &other, 0).await;
    let asked_on: NaiveDate = {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        sqlx::query_scalar(
            "SELECT GREATEST(DATE '2027-01-01', (created_at AT TIME ZONE 'Asia/Riyadh')::date) \
             FROM payroll_ticket_requests WHERE id = $1",
        )
        .bind(ticket)
        .fetch_one(&mut *tx)
        .await
        .unwrap()
    };
    let run = w.open(w.default_group().await, "2027-01").await;
    for (settled, carried) in [
        (None, Some(run)),
        (Some(asked_on), None),
        (asked_on.pred_opt(), Some(run)),
    ] {
        *settlements.0.lock().unwrap() = settled.map(|to| (w.people[0], to)).into_iter().collect();
        w.calculate(run).await;
        assert_eq!(carrier(&w, ticket).await, carried, "{settled:?}");
    }

    // Typed after the calculation: the run is not sent, and says why. HR reads that a settlement pays it; he does not.
    *settlements.0.lock().unwrap() = [(w.people[0], asked_on)].into();
    let sent = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run).await;
    let error = sent.unwrap_err();
    let codes: Vec<&str> = error.details.iter().map(|one| one.code.as_str()).collect();
    assert_eq!(codes, ["INPUTS_CHANGED", "SETTLED_BY_HAND"]);
    w.calculate(run).await;
    let himself = member(&w, DefaultRole::Employee).await;
    w.link(w.people[0], &himself).await;
    assert!(read(&w, ticket).await.in_settlement);
    let his = tickets::get(&w.module, &caller(&himself), ticket)
        .await
        .unwrap();
    assert!(his.amount.is_some() && !his.in_settlement);
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_item_stays_on_while_tickets_need_it_and_off_nobody_asks_for_one() {
    let w = world().await;
    let other = member(&w, DefaultRole::HrAdmin).await;
    policy(&w, TicketPayment::Yearly, None).await;
    cost(&w, 90_000).await;
    switch(&w, false).await.unwrap();
    assert!(form(&w, 0).await.stopped);
    refused(
        ask(&w, &w.hr, &for_person(&w, 0, 0)).await,
        CONFLICT,
        "employee_id",
        "TICKETS_STOPPED",
    );
    switch(&w, true).await.unwrap();
    let ticket = ask(&w, &w.hr, &for_person(&w, 0, 0)).await.unwrap();
    let error = switch(&w, false).await.unwrap_err();
    let details: Vec<(&str, &str)> = error
        .details
        .iter()
        .map(|one| (one.field.as_str(), one.code.as_str()))
        .collect();
    assert_eq!(
        details,
        [("stopped", "IN_OPEN_TICKETS"), ("ticket_count", "1")]
    );
    answers(&w, &other, &ticket, Decision::Approve)
        .await
        .unwrap();
    drain(&w).await;
    refused(
        switch(&w, false).await,
        CONFLICT,
        "stopped",
        "IN_OPEN_TICKETS",
    );
    let run = w.open(w.default_group().await, "2027-01").await;
    w.calculate(run).await;
    assert_eq!(carrier(&w, ticket.id).await, Some(run));
    refused(switch(&w, false).await, CONFLICT, "stopped", "IN_OPEN_RUN");
    locked(&w, run).await;
    switch(&w, false).await.unwrap();
    w.db.drop_database().await;
}

#[tokio::test]
async fn everybody_sees_his_own_and_hr_everybodys() {
    let w = world().await;
    // Before the requests: what the only HR admin asks for goes to the owner.
    let other = member(&w, DefaultRole::HrAdmin).await;
    let him = member(&w, DefaultRole::Employee).await;
    let stranger = member(&w, DefaultRole::Employee).await;
    w.link(w.people[0], &him).await;
    w.link(w.people[1], &stranger).await;
    policy(&w, TicketPayment::Yearly, None).await;
    cost(&w, 90_000).await;

    let his = TicketInput {
        employee_id: None,
        ..for_person(&w, 0, 0)
    };
    let own = ask(&w, &him, &his).await.unwrap();
    assert!(own.amounts_shown && own.amount.is_some());
    forbidden(
        ask(&w, &him, &for_person(&w, 1, 0)).await,
        "for somebody else",
    );
    forbidden(
        tickets::form(&w.module, &caller(&him), Some(w.people[1])).await,
        "the form of somebody else",
    );
    let second = ask(&w, &w.hr, &for_person(&w, 1, 0)).await.unwrap();
    let third = ask(&w, &w.hr, &for_person(&w, 2, 0)).await.unwrap();

    let list = async |who: &Principal, filter: TicketFilter, page: (u32, Option<String>)| {
        let page = PageRequest::new(Some(page.0), page.1).unwrap();
        tickets::list(&w.module, &caller(who), &filter, &page).await
    };
    let ids = |tickets: &[Ticket]| tickets.iter().map(|one| one.id).collect::<Vec<_>>();
    let all = TicketFilter::default();
    let first = list(&w.hr, all.clone(), (2, None)).await.unwrap();
    assert_eq!(first.total, 3);
    assert_eq!(ids(&first.items), [third.id, second.id]);
    let next = first.page.next_cursor().map(str::to_owned);
    let rest = list(&w.hr, all.clone(), (2, next)).await.unwrap();
    assert_eq!(ids(&rest.items), [own.id]);
    assert!(rest.page.next_cursor().is_none());
    let found = TicketFilter {
        q: Some("e3".into()),
        ..all.clone()
    };
    assert_eq!(
        ids(&list(&w.hr, found, (50, None)).await.unwrap().items),
        [third.id]
    );
    let decided = TicketFilter {
        status: Some(TripStatus::Approved),
        ..all.clone()
    };
    assert_eq!(list(&w.hr, decided, (50, None)).await.unwrap().total, 0);
    let mine = list(&him, all.clone(), (50, None)).await.unwrap();
    assert_eq!((ids(&mine.items), mine.total), (vec![own.id], 1));
    assert!(mine.may_request && !mine.may_request_for_others);
    let of_other = TicketFilter {
        employee_id: Some(w.people[1]),
        ..all.clone()
    };
    forbidden(
        list(&him, of_other, (50, None)).await,
        "the list of another",
    );
    forbidden(
        tickets::get(&w.module, &caller(&him), second.id).await,
        "the request of another",
    );

    for ticket in [&own, &second] {
        answers(&w, &other, ticket, Decision::Approve)
            .await
            .unwrap();
    }
    drain(&w).await;
    forbidden(withdraw(&w, &him, second.id).await, "of another");
    assert_eq!(
        withdraw(&w, &him, own.id).await.unwrap().status,
        TripStatus::Withdrawn
    );
    withdraw(&w, &w.hr, second.id).await.unwrap();
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let told: Vec<(Uuid, serde_json::Value)> = sqlx::query_as(
        "SELECT recipient_membership_id, params FROM notifications WHERE kind = 'FLIGHT_TICKET_WITHDRAWN'",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(
        told,
        [(
            stranger.membership_id,
            serde_json::json!({"period": "2027"})
        )],
        "not for his own"
    );
    // The audit log does not say why it was cancelled.
    let audited: Vec<(String, serde_json::Value)> = sqlx::query_as(
        "SELECT action, after_data FROM audit_events WHERE action LIKE 'payroll.ticket.%'",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    for action in ["submit", "decide", "withdraw"] {
        let name = format!("payroll.ticket.{action}");
        assert!(audited.iter().any(|(one, _)| *one == name), "{name}");
    }
    assert!(
        audited
            .iter()
            .all(|(_, after)| !after.to_string().contains(WHY))
    );
    drop(tx);
    w.db.drop_database().await;
}

/// The chain is the company's own: whoever it names opens the request and decides it, without any right on the file, tickets or runs.
#[tokio::test]
async fn who_decides_sees_service_and_amount_without_a_right() {
    let w = world().await;
    policy(&w, TicketPayment::Yearly, None).await;
    cost(&w, 90_000).await;
    let named = member(&w, DefaultRole::Employee).await;
    let steps = vec![StepSpec {
        actor: StepActor::Person,
        membership_id: Some(named.membership_id),
        role_code: None,
        manager_level: None,
        sla_days: 3,
        on_timeout: OnTimeout::Escalate,
        if_no_actor: None,
        reassign_to_membership_id: None,
    }];
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    approvals::config::ensure_builtin_type(&mut tx, &tickets::approval_type())
        .await
        .unwrap();
    let changed = sqlx::query(
        "UPDATE approval_chains c SET steps = $1 FROM approval_request_types t \
         WHERE t.tenant_id = c.tenant_id AND t.id = c.request_type_id AND t.code = 'flight_ticket'",
    )
    .bind(serde_json::to_value(&steps).unwrap())
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(changed.rows_affected(), 1);
    tx.commit().await.unwrap();

    let ticket = ask(&w, &w.hr, &for_person(&w, 0, 0)).await.unwrap();
    let seen = tickets::get(&w.module, &caller(&named), ticket.id)
        .await
        .unwrap();
    assert!(seen.amounts_shown);
    assert_eq!(seen.amount, Some(Money::from_halalas(90_000)));
    assert_eq!(
        (seen.hire_date, seen.service_months, &seen.paid_in_month),
        (ticket.hire_date, ticket.service_months, &None)
    );
    let other = member(&w, DefaultRole::Employee).await;
    forbidden(
        tickets::get(&w.module, &caller(&other), ticket.id).await,
        "no step, no right",
    );
    answers(&w, &named, &ticket, Decision::Approve)
        .await
        .unwrap();
    drain(&w).await;
    assert_eq!(read(&w, ticket.id).await.status, TripStatus::Approved);

    // Another company finds nothing.
    let elsewhere = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let hers = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        elsewhere,
        DefaultRole::Owner,
    )
    .await;
    let unknown = tickets::get(&w.module, &caller(&hers), ticket.id).await;
    assert_eq!(unknown.unwrap_err().code, ErrorCode::NotFound);
    let unknown = withdraw(&w, &hers, ticket.id).await;
    assert_eq!(unknown.unwrap_err().code, ErrorCode::NotFound);
    w.db.drop_database().await;
}

/// What the database itself refuses, whatever the code does.
#[tokio::test]
async fn the_database_keeps_what_was_decided() {
    let w = world().await;
    let other = member(&w, DefaultRole::HrAdmin).await;
    policy(&w, TicketPayment::Yearly, None).await;
    cost(&w, 90_000).await;
    let run = w.open(w.default_group().await, "2027-01").await;
    let ticket = approved(&w, &other, 0).await;
    w.calculate(run).await;
    locked(&w, run).await;
    for (worker, statement, expected) in [
        (
            true,
            "UPDATE payroll_ticket_requests SET amount = amount + 1 WHERE id = $1",
            "23514",
        ),
        (
            true,
            "UPDATE payroll_ticket_requests SET pay_run_id = NULL, pay_way = NULL WHERE id = $1",
            "23514",
        ),
        (
            false,
            "DELETE FROM payroll_ticket_requests WHERE id = $1",
            "42501",
        ),
        (
            false,
            "UPDATE payroll_ticket_requests SET amount = 1 WHERE id = $1",
            "42501",
        ),
        (
            false,
            "INSERT INTO payroll_ticket_requests (tenant_id, employee_id, year, family_members, requested_by_membership_id) \
             SELECT tenant_id, employee_id, year, 0, requested_by_membership_id FROM payroll_ticket_requests WHERE id = $1",
            "23505",
        ),
    ] {
        let role = if worker {
            w.db.app_worker()
        } else {
            w.db.app_user()
        };
        let mut tx = role.begin_tenant(&w.tenant).await.unwrap();
        let error = sqlx::query(statement)
            .bind(ticket)
            .execute(&mut *tx)
            .await
            .unwrap_err();
        let code = error.as_database_error().and_then(|one| one.code());
        assert_eq!(code.as_deref(), Some(expected), "{statement}");
    }
    w.db.drop_database().await;
}

/// A role of the company's own with these rights, each with its reach.
async fn own_role(w: &World, code: &str, rights: &[(&str, &str)]) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let role: Uuid = sqlx::query_scalar(
        "INSERT INTO roles (tenant_id, code, name_ar, name_en) VALUES ($1, $2, 'دور', 'Custom') RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(code)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    for (right, reach) in rights {
        sqlx::query(
            "INSERT INTO role_permissions (tenant_id, role_id, permission_code, reach) VALUES ($1, $2, $3, $4)",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(role)
        .bind(*right)
        .bind(*reach)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    role
}

/// Who reads the requests without a right on payroll runs: no amount, and not when a ticket was paid either (q1151-4, q1151-5).
#[tokio::test]
async fn a_reader_without_the_right_on_runs_sees_no_payment() {
    let w = world().await;
    let other = member(&w, DefaultRole::HrAdmin).await;
    policy(&w, TicketPayment::Yearly, None).await;
    cost(&w, 90_000).await;
    let run = w.open(w.default_group().await, "2027-01").await;
    let ticket = approved(&w, &other, 0).await;
    w.calculate(run).await;
    locked(&w, run).await;
    let rights = [
        ("payroll.ticket.read", "ASSIGNED"),
        ("payroll.ticket.request_on_behalf", "ASSIGNED"),
    ];
    own_role(&w, "ticket_reader", &rights).await;
    let reader = access::testing::member(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        &[("ticket_reader", access::DataScope::All)],
    )
    .await;
    let full = read(&w, ticket).await;
    assert!(full.amount.is_some() && full.payment.is_some() && full.paid_in_month.is_some());

    let seen = tickets::get(&w.module, &caller(&reader), ticket)
        .await
        .unwrap();
    let page = PageRequest::new(Some(10), None).unwrap();
    let listed = tickets::list(&w.module, &caller(&reader), &TicketFilter::default(), &page)
        .await
        .unwrap();
    assert_eq!(listed.items, std::slice::from_ref(&seen));
    assert_eq!(seen.status, TripStatus::Approved);
    assert!(!seen.amounts_shown && !seen.may_withdraw);
    assert!(seen.terms.is_none() && seen.amount.is_none() && seen.payment.is_none());
    assert_eq!(seen.paid_in_month, None);
    let offered = tickets::form(&w.module, &caller(&reader), Some(w.people[0]))
        .await
        .unwrap();
    assert!(!offered.amounts_shown && offered.already_requested);
    assert!(offered.cost.is_none() && offered.paid_in_month.is_none());
    w.db.drop_database().await;
}

/// 0175: a role of the company's own gets on tickets what it has on trips, with the same reach, and nothing else (q1151-5).
#[tokio::test]
async fn the_rights_on_trips_become_the_same_rights_on_tickets() {
    let db = db::testing::TestDb::create_empty().await;
    db::migrations::MIGRATOR
        .run_to(174, db.migrator())
        .await
        .unwrap();
    let w = group_world::world_in(db).await;
    let some = [
        ("payroll.trip.read", "TEAM"),
        ("payroll.trip.manage", "ASSIGNED"),
        ("payroll.run.read", "ASSIGNED"),
    ];
    let with = own_role(&w, "trips_of_my_team", &some).await;
    let without = own_role(&w, "no_trips", &some[2..]).await;
    db::migrations::MIGRATOR.run(w.db.migrator()).await.unwrap();

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let held: Vec<(Uuid, String, String)> = sqlx::query_as(
        "SELECT role_id, permission_code, reach FROM role_permissions \
         WHERE role_id IN ($1, $2) AND permission_code LIKE 'payroll.ticket.%' ORDER BY permission_code",
    )
    .bind(with)
    .bind(without)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(
        held,
        [
            (with, "payroll.ticket.manage".into(), "ASSIGNED".into()),
            (with, "payroll.ticket.read".into(), "TEAM".into()),
        ]
    );
    drop(tx);
    w.db.drop_database().await;
}
