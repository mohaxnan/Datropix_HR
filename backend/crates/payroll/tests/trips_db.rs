//! Business trips (T-0270, migrations 0173 and 0180): the request and its approval chain, the amount of the policy or of HR and who may
//! approve it, how an approved amount reaches a payroll run once, cancelling, rights and tenant isolation. What a trip does to attendance
//! is in tests/sheet_pay_db.rs. Synthetic data only.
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
use kernel::{AppError, CivilDate, ErrorCode, Money, PageRequest};
use payroll::entry_ways::EntryPaymentWay::{InRun, OutsideRun};
use payroll::item_settings::{self, PayItemSettingInput, PaymentWay};
use payroll::month_order::PayrollRunSkipInput;
use payroll::pay_groups::{PayGroupMemberInput, PayGroupRunInput};
use payroll::pay_items::PayItemKind;
use payroll::payslips::Payslip;
use payroll::runs::{EntryKind, RunEntryInput};
use payroll::trip_amount::{TripAllowances, TripProblem};
use payroll::trip_policies::{
    self, TripCityInput, TripDestinationInput, TripPolicy, TripPolicyInput, TripPolicyUpdate,
    TripStayBasis,
};
use payroll::trips::{
    self, AmountGuard, Trip, TripAmountInput, TripFilter, TripInput, TripStatus, TripWithdrawInput,
};
use uuid::Uuid;

const TRIP: &str = "ADD_READY_BUSINESS_TRIP";
const WHY: &str = "Synthetic reason";
const ALL: TripAllowances = TripAllowances {
    accommodation: true,
    transport: true,
    food: true,
};

fn day(month: u32, day: u32) -> CivilDate {
    CivilDate::from_ymd(2027, month, day).unwrap()
}

fn place(city: Uuid, [stay, transport, food]: [i64; 3]) -> TripDestinationInput {
    TripDestinationInput {
        city_id: city,
        travel_days: 1,
        accommodation: Money::from_halalas(stay),
        transport: Money::from_halalas(transport),
        food: Money::from_halalas(food),
    }
}

async fn city(w: &World, name: &str) -> Uuid {
    let input = TripCityInput { name: name.into() };
    trip_policies::add_city(&w.module, &caller(&w.hr), &meta(), &input)
        .await
        .unwrap()
        .id
}

/// A policy with these people that pays `amounts` in one city. Returns both.
async fn policy(w: &World, people: &[Uuid], amounts: [i64; 3]) -> (TripPolicy, Uuid) {
    let city = city(w, "Synthetic city").await;
    let input = TripPolicyInput {
        name: "Synthetic trips".into(),
        stay_basis: TripStayBasis::PerNight,
        destinations: vec![place(city, amounts)],
        employee_ids: people.to_vec(),
    };
    let made = trip_policies::create(&w.module, &caller(&w.hr), &meta(), &input)
        .await
        .unwrap();
    (made, city)
}

async fn pays(w: &World, policy: &TripPolicy, people: &[Uuid], places: &[TripDestinationInput]) {
    let now = trip_policies::get(&w.module, &caller(&w.hr), policy.id)
        .await
        .unwrap();
    let input = TripPolicyUpdate {
        name: now.name,
        stay_basis: now.stay_basis,
        destinations: places.to_vec(),
        employee_ids: people.to_vec(),
        expected_version: now.version,
    };
    trip_policies::replace(&w.module, &caller(&w.hr), &meta(), policy.id, &input)
        .await
        .unwrap();
}

fn form(employee: Option<Uuid>, city: Uuid, first: CivilDate, last: CivilDate) -> TripInput {
    TripInput {
        employee_id: employee,
        city_id: city,
        first_day: first,
        last_day: last,
        purpose: " Synthetic purpose ".into(),
        allowances: ALL,
    }
}

async fn ask(w: &World, who: &Principal, input: &TripInput) -> Result<Trip, AppError> {
    trips::submit(&w.module, &caller(who), &meta(), input).await
}

async fn read(w: &World, id: Uuid) -> Trip {
    trips::get(&w.module, &caller(&w.hr), id).await.unwrap()
}

async fn withdraw(w: &World, who: &Principal, id: Uuid) -> Result<Trip, AppError> {
    let input = TripWithdrawInput { reason: WHY.into() };
    trips::withdraw(&w.module, &caller(who), &meta(), id, &input).await
}

/// The decision of `who`, who sees the trip as it is now.
async fn answers(
    w: &World,
    who: &Principal,
    trip: &Trip,
    decision: Decision,
) -> Result<(), AppError> {
    let amount = read(w, trip.id).await.amount;
    answers_seeing(w, who, trip, decision, amount.map(Money::halalas)).await
}

/// The decision of `who`, who saw this amount, as the api wires it, without the job that applies it.
async fn answers_seeing(
    w: &World,
    who: &Principal,
    trip: &Trip,
    decision: Decision,
    amount: Option<i64>,
) -> Result<(), AppError> {
    let seen = payroll::agreed::SeenAmount(amount.map(Money::from_halalas));
    let engine = w.module.attendance.approvals.clone();
    let engine = engine
        .with_decide_guard(Arc::new(AmountGuard))
        .with_last_approval(Arc::new(seen));
    let id = trip.approval_request_id.unwrap();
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

/// What HR says about the amount; the note goes with an amount or "paid outside".
async fn sets(
    w: &World,
    who: &Principal,
    trip: Uuid,
    amount: Option<i64>,
    outside: bool,
) -> Result<Trip, AppError> {
    let input = TripAmountInput {
        amount: amount.map(Money::from_halalas),
        paid_outside_run: outside,
        note: (amount.is_some() || outside).then(|| WHY.to_owned()),
    };
    trips::set_amount(&w.module, &caller(who), &meta(), trip, &input).await
}

fn halalas(trip: &Trip) -> Option<i64> {
    trip.amount.map(Money::halalas)
}

/// A trip of that person, approved with `amount` as the decision job would write it.
async fn approved(
    w: &World,
    person: usize,
    city: Uuid,
    (first, last): (CivilDate, CivilDate),
    amount: i64,
) -> Uuid {
    let input = form(Some(w.people[person]), city, first, last);
    let trip = ask(w, &w.hr, &input).await.unwrap();
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE payroll_trips SET status = 'APPROVED', decided_at = now(), terms = $2, amount = $3 WHERE id = $1",
    )
    .bind(trip.id)
    .bind(serde_json::to_value(trip.terms.unwrap()).unwrap())
    .bind(amount)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO time_trip_days (tenant_id, employee_id, trip_id, first_day, last_day) \
         SELECT tenant_id, employee_id, id, first_day, last_day FROM payroll_trips WHERE id = $1",
    )
    .bind(trip.id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    trip.id
}

async fn payslip(w: &World, run: Uuid, person: usize) -> Payslip {
    payroll::payslips::get(&w.module, &caller(&w.hr), run, w.people[person])
        .await
        .unwrap()
}

/// The amounts of the trip item on a payslip: in the salary, and by hand outside it.
fn trip_amounts(slip: &Payslip) -> (Vec<i64>, Vec<i64>) {
    let inside = slip.lines.iter().filter(|line| line.code == TRIP);
    let outside = slip.facts.outside_run.iter().filter(|one| one.code == TRIP);
    (
        inside.map(|line| line.amount).collect(),
        outside.map(|one| one.amount).collect(),
    )
}

/// The run that carries the trip.
async fn carrier(w: &World, trip: Uuid) -> Option<Uuid> {
    read(w, trip).await.payment.map(|payment| payment.run_id)
}

async fn goes(w: &World, way: PaymentWay) {
    let input = PayItemSettingInput {
        enabled: Some(Some(true)),
        payment_way: Some(way),
        ..Default::default()
    };
    let key = (PayItemKind::Addition, TRIP);
    item_settings::set(&w.module, &caller(&w.hr), &meta(), key, None, &input)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_request_says_what_is_wrong_with_it_and_waits_in_the_chain() {
    let w = world().await;
    let hr = caller(&w.hr);
    let him = w.people[0];
    let nowhere = Uuid::now_v7();

    let none = trips::form(&w.module, &hr, Some(him)).await.unwrap();
    assert!(none.policy.is_none() && none.destinations.is_empty());
    let (_, city) = policy(&w, &w.people[..2], [50_000, 20_000, 0]).await;
    let without = form(Some(w.people[2]), city, day(5, 2), day(5, 4));
    let (broken, conflict) = (ErrorCode::ValidationFailed, ErrorCode::Conflict);
    // No policy has him: he can ask for any city of the company, and HR types what the trip pays.
    let form_of_third = trips::form(&w.module, &hr, Some(w.people[2])).await;
    let form_of_third = form_of_third.unwrap();
    assert!(form_of_third.policy.is_none() && !form_of_third.destinations[0].in_policy);
    let free = ask(&w, &w.hr, &without).await.unwrap();
    assert_eq!(free.problem, Some(TripProblem::NoTripPolicy));
    assert!(free.amount.is_none() && free.working.is_none() && free.may_change_amount);

    let farther = self::city(&w, "Another city").await;
    let form_of_him = trips::form(&w.module, &hr, Some(him)).await.unwrap();
    assert_eq!(form_of_him.policy.unwrap().name, "Synthetic trips");
    assert_eq!(form_of_him.stay_basis, Some(TripStayBasis::PerNight));
    let choice = &form_of_him.destinations[0];
    assert!(choice.city.id == city && choice.in_policy);
    let other = &form_of_him.destinations[1];
    assert!(other.city.id == farther && !other.in_policy && other.destination.is_none());
    let amounts = choice.destination.as_ref().unwrap();
    assert_eq!(amounts.total.halalas(), 70_000);

    let good = form(Some(him), city, day(5, 2), day(5, 4));
    for (input, code, field, why) in [
        (
            TripInput {
                last_day: day(5, 1),
                ..good.clone()
            },
            broken,
            "last_day",
            "BEFORE_FIRST_DAY",
        ),
        (
            TripInput {
                last_day: CivilDate::from_ymd(2028, 5, 3).unwrap(),
                ..good.clone()
            },
            broken,
            "last_day",
            "TOO_LONG",
        ),
        (
            TripInput {
                first_day: CivilDate::from_ymd(2025, 5, 2).unwrap(),
                ..good.clone()
            },
            broken,
            "first_day",
            "OUT_OF_RANGE",
        ),
        (
            TripInput {
                purpose: " x ".into(),
                ..good.clone()
            },
            broken,
            "purpose",
            "INVALID_LENGTH",
        ),
        (
            TripInput {
                employee_id: None,
                ..good.clone()
            },
            broken,
            "employee_id",
            "NOT_LINKED",
        ),
        (
            TripInput {
                city_id: nowhere,
                ..good.clone()
            },
            broken,
            "city_id",
            "NOT_FOUND",
        ),
    ] {
        refused(ask(&w, &w.hr, &input).await, code, field, why);
    }

    let trip = ask(&w, &w.hr, &good).await.unwrap();
    assert_eq!(
        (trip.status, trip.calendar_days, trip.purpose.as_str()),
        (TripStatus::Pending, 3, "Synthetic purpose")
    );
    // What it would pay and how that is worked out: the policy pays one travel day, so no night.
    assert!(trip.amounts_shown && trip.terms.is_some() && trip.problem.is_none());
    assert_eq!(halalas(&trip), Some(20_000));
    let working = trip.working.as_ref().unwrap();
    let parts: Vec<(i32, i64)> = working
        .parts
        .iter()
        .map(|part| (part.units, part.amount.halalas()))
        .collect();
    assert_eq!((working.counted_days, working.total.halalas()), (1, 20_000));
    assert_eq!(parts, [(0, 0), (1, 20_000), (1, 0)]);
    assert!(
        !trip.may_withdraw,
        "one that waits is cancelled in its request"
    );
    let request = approvals::requests::get(
        &w.module.attendance.approvals,
        &hr,
        trip.approval_request_id.unwrap(),
    )
    .await
    .unwrap();
    let facts = serde_json::to_value(&request.request.facts).unwrap();
    assert_eq!(
        facts,
        serde_json::json!({
            "city": "Synthetic city", "first_day": "2027-05-02", "last_day": "2027-05-04", "days": 3,
            "allowances": "ACCOMMODATION,TRANSPORT,FOOD"
        }),
        "neither the purpose nor an amount"
    );

    // The same days again, also by one day; another employee and the day after are free.
    let over = form(Some(him), city, day(5, 4), day(5, 9));
    refused(
        ask(&w, &w.hr, &over).await,
        conflict,
        "first_day",
        "TRIP_OVERLAPS",
    );
    ask(
        &w,
        &w.hr,
        &form(Some(w.people[1]), city, day(5, 4), day(5, 9)),
    )
    .await
    .unwrap();
    let next = form(Some(him), city, day(5, 5), day(5, 5));
    ask(&w, &w.hr, &next).await.unwrap();

    // He leaves in the middle of a trip.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE employees SET status = 'INACTIVE', end_date = DATE '2027-06-10' WHERE id = $1",
    )
    .bind(him)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    refused(
        ask(&w, &w.hr, &form(Some(him), city, day(6, 9), day(6, 11))).await,
        conflict,
        "first_day",
        "NOT_EMPLOYED",
    );
    w.db.drop_database().await;
}

/// q1151-2: until the approval the amount follows the policy; the approver says which one he saw, and that one is paid.
#[tokio::test]
async fn the_approver_approves_the_amount_he_saw() {
    let w = world().await;
    let other = member(&w, DefaultRole::HrAdmin).await;
    let him = w.people[0];
    let (stored, city) = policy(&w, &[him], [50_000, 20_000, 10_000]).await;
    let week = |amounts| TripDestinationInput {
        travel_days: 7,
        ..place(city, amounts)
    };
    pays(&w, &stored, &[him], &[week([50_000, 20_000, 10_000])]).await;
    let new = async |first, last| {
        ask(&w, &w.hr, &form(Some(him), city, first, last))
            .await
            .unwrap()
    };
    let changed = |answer| refused(answer, ErrorCode::Conflict, "seen_amount", "AMOUNT_CHANGED");

    // Two nights, three days of transport and food.
    let trip = new(day(5, 2), day(5, 4)).await;
    assert_eq!(halalas(&trip), Some(190_000));
    let approve = Decision::Approve;
    changed(answers_seeing(&w, &other, &trip, approve, None).await);
    pays(&w, &stored, &[him], &[week([50_000, 20_000, 0])]).await;
    changed(answers_seeing(&w, &other, &trip, approve, Some(190_000)).await);
    drain(&w).await;
    assert_eq!(read(&w, trip.id).await.status, TripStatus::Pending);

    // Sent back: it waits. Refused, and cancelled by who asked: both end it whatever he saw, and its days are free again.
    answers_seeing(&w, &other, &trip, Decision::Return, None)
        .await
        .unwrap();
    drain(&w).await;
    assert_eq!(read(&w, trip.id).await.status, TripStatus::Pending);
    let second = new(day(6, 2), day(6, 2)).await;
    answers_seeing(&w, &other, &second, Decision::Reject, None)
        .await
        .unwrap();
    drain(&w).await;
    let rejected = read(&w, second.id).await;
    assert_eq!(rejected.status, TripStatus::Rejected);
    assert!(rejected.problem.is_none() && rejected.decided_at.is_some());
    assert!(rejected.amount.is_none() && !rejected.may_change_amount);
    refused(
        sets(&w, &other, second.id, Some(1_000), false).await,
        ErrorCode::Conflict,
        "status",
        "NOT_OPEN",
    );
    refused(
        withdraw(&w, &w.hr, second.id).await,
        ErrorCode::Conflict,
        "status",
        "NOT_APPROVED",
    );
    let third = new(day(6, 2), day(6, 2)).await;
    approvals::requests::cancel(
        &w.module.attendance.approvals,
        &caller(&w.hr),
        &meta(),
        third.approval_request_id.unwrap(),
        &CancelInput { comment: None },
    )
    .await
    .unwrap();
    drain(&w).await;
    assert_eq!(read(&w, third.id).await.status, TripStatus::Cancelled);

    // What he saw is paid, whatever the policy says before the job has applied his approval. Nobody types in between.
    let fourth = new(day(6, 2), day(6, 3)).await;
    answers_seeing(&w, &other, &fourth, approve, Some(90_000))
        .await
        .unwrap();
    pays(&w, &stored, &[him], &[week([1, 1, 1])]).await;
    let between = read(&w, fourth.id).await;
    assert_eq!(
        (between.status, halalas(&between), between.may_change_amount),
        (TripStatus::Pending, Some(90_000), false)
    );
    refused(
        sets(&w, &other, fourth.id, Some(1_000), false).await,
        ErrorCode::Conflict,
        "status",
        "BEING_APPROVED",
    );
    drain(&w).await;
    let done = read(&w, fourth.id).await;
    assert_eq!(
        (done.status, halalas(&done), done.problem),
        (TripStatus::Approved, Some(90_000), None)
    );
    assert_eq!(done.working.unwrap().total.halalas(), 90_000);

    // A policy that pays nothing there: approved with 0, and no run ever carries it.
    pays(&w, &stored, &[him], &[week([0, 0, 0])]).await;
    let nothing = new(day(7, 2), day(7, 2)).await;
    answers(&w, &other, &nothing, approve).await.unwrap();
    drain(&w).await;
    assert_eq!(halalas(&read(&w, nothing.id).await), Some(0));
    w.db.drop_database().await;
}

/// HR may type another amount with a note. Whoever did does not give the last approval, the account owner excepted.
#[tokio::test]
async fn whoever_changed_the_amount_does_not_approve_it() {
    let w = world().await;
    let him = w.people[0];
    let (_, city) = policy(&w, &[him], [0, 20_000, 10_000]).await;
    let new = async |on| {
        ask(&w, &w.hr, &form(Some(him), city, on, on))
            .await
            .unwrap()
    };
    // What the only HR admin asks for goes to the owner, who may do both.
    let first = new(day(5, 2)).await;
    sets(&w, &w.owner, first.id, Some(45_000), false)
        .await
        .unwrap();
    answers(&w, &w.owner, &first, Decision::Approve)
        .await
        .unwrap();
    drain(&w).await;
    let done = read(&w, first.id).await;
    assert_eq!(
        (done.status, halalas(&done)),
        (TripStatus::Approved, Some(45_000))
    );
    assert!(done.terms.is_some(), "the policy's words stay beside it");

    let one = member(&w, DefaultRole::HrAdmin).await;
    let two = member(&w, DefaultRole::HrAdmin).await;
    let second = new(day(5, 3)).await;
    let (broken, input) = (
        ErrorCode::ValidationFailed,
        TripAmountInput {
            amount: Some(Money::from_halalas(45_000)),
            paid_outside_run: false,
            note: None,
        },
    );
    let wrong = [
        (input.clone(), "note", "INVALID_LENGTH"),
        (
            TripAmountInput {
                note: Some(" ab ".into()),
                ..input.clone()
            },
            "note",
            "INVALID_LENGTH",
        ),
        (
            TripAmountInput {
                amount: Some(Money::from_halalas(-1)),
                ..input.clone()
            },
            "amount",
            "OUT_OF_RANGE",
        ),
        (
            TripAmountInput {
                amount: Some(Money::from_halalas(1_000_000_001)),
                ..input
            },
            "amount",
            "OUT_OF_RANGE",
        ),
    ];
    for (input, field, why) in wrong {
        let answer = trips::set_amount(&w.module, &caller(&one), &meta(), second.id, &input).await;
        refused(answer, broken, field, why);
    }
    let typed = sets(&w, &one, second.id, Some(45_000), false)
        .await
        .unwrap();
    assert_eq!(
        (typed.status, halalas(&typed)),
        (TripStatus::Pending, Some(45_000))
    );
    assert_eq!(typed.working.as_ref().unwrap().total.halalas(), 30_000);
    let change = typed.amount_change.as_ref().unwrap();
    assert_eq!(
        (change.by_membership_id, change.note.as_str()),
        (one.membership_id, WHY)
    );
    let again = sets(&w, &one, second.id, Some(45_000), false).await;
    assert_eq!(again.unwrap(), typed, "sent twice");

    // Back to the policy's amount: he changed it all the same.
    let back = sets(&w, &one, second.id, None, false).await.unwrap();
    assert_eq!(halalas(&back), Some(30_000));
    assert!(back.amount_change.is_none());
    refused(
        answers(&w, &one, &second, Decision::Approve).await,
        ErrorCode::Conflict,
        "member",
        "CHANGED_THE_AMOUNT",
    );
    sets(&w, &one, second.id, Some(1_000), false).await.unwrap();
    refused(
        answers_seeing(&w, &two, &second, Decision::Approve, Some(30_000)).await,
        ErrorCode::Conflict,
        "seen_amount",
        "AMOUNT_CHANGED",
    );
    answers(&w, &two, &second, Decision::Approve).await.unwrap();
    drain(&w).await;
    assert_eq!(halalas(&read(&w, second.id).await), Some(1_000));
    refused(
        sets(&w, &w.owner, second.id, Some(2_000), false).await,
        ErrorCode::Conflict,
        "amount",
        "ALREADY_APPROVED",
    );

    // The amounts are audited, the note is not.
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let audited: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT after_data FROM audit_events WHERE action = 'payroll.trip.amount' AND entity_id = $1 ORDER BY occurred_at, id",
    )
    .bind(second.id)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(audited.len(), 3);
    assert_eq!(
        audited[0],
        serde_json::json!({ "typed_amount": 45_000 }),
        "what did not change is not in the event"
    );
    drop(tx);
    w.db.drop_database().await;
}

/// A trip never waits for a policy: it is approved without an amount, and somebody who had no part in it types what it pays, once.
#[tokio::test]
async fn a_trip_without_a_policy_is_approved_and_hr_types_what_it_pays() {
    let w = world().await;
    let other = member(&w, DefaultRole::HrAdmin).await;
    let third = member(&w, DefaultRole::HrAdmin).await;
    let him = w.people[0];
    let (stored, city) = policy(&w, &[him], [0, 20_000, 10_000]).await;
    let run = w.open(w.default_group().await, "2027-04").await;
    let input = form(Some(him), city, day(4, 2), day(4, 2));
    let trip = ask(&w, &w.hr, &input).await.unwrap();
    let elsewhere = place(self::city(&w, "Another city").await, [0, 0, 0]);
    pays(&w, &stored, &[him], &[elsewhere]).await;
    assert_eq!(
        read(&w, trip.id).await.problem,
        Some(TripProblem::CityNotInPolicy)
    );
    pays(&w, &stored, &[], &[elsewhere]).await;
    let waits = read(&w, trip.id).await;
    assert_eq!(waits.problem, Some(TripProblem::NoTripPolicy));
    assert!(waits.terms.is_none() && waits.amount.is_none());
    answers(&w, &other, &trip, Decision::Approve).await.unwrap();
    drain(&w).await;
    let without = read(&w, trip.id).await;
    assert_eq!(
        (without.status, without.amount, without.problem),
        (TripStatus::Approved, None, Some(TripProblem::NoTripPolicy))
    );
    let need_one = async || {
        let filter = TripFilter {
            needs_amount: true,
            ..TripFilter::default()
        };
        let page = PageRequest::new(None, None).unwrap();
        trips::list(&w.module, &caller(&w.hr), &filter, &page)
            .await
            .unwrap()
            .total
    };
    assert_eq!(need_one().await, 1);
    w.calculate(run).await;
    assert_eq!(carrier(&w, trip.id).await, None);

    // Nobody sees this amount before it is paid but who approves the run, so not who asked or decided.
    for party in [&w.hr, &other] {
        refused(
            sets(&w, party, trip.id, Some(40_000), false).await,
            ErrorCode::Conflict,
            "member",
            "PARTY_TO_THE_TRIP",
        );
    }
    let typed = sets(&w, &third, trip.id, Some(40_000), false)
        .await
        .unwrap();
    assert_eq!((halalas(&typed), typed.problem), (Some(40_000), None));
    assert_eq!(need_one().await, 0);
    assert!(w.run(run).await.needs_recalculation);
    w.calculate(run).await;
    assert_eq!(trip_amounts(&payslip(&w, run, 0).await).1, [40_000]);
    assert_eq!(carrier(&w, trip.id).await, Some(run));
    refused(
        sets(&w, &third, trip.id, Some(50_000), false).await,
        ErrorCode::Conflict,
        "amount",
        "ALREADY_APPROVED",
    );
    w.db.drop_database().await;
}

/// He got the money outside payroll: no run pays it. That can be said, and taken back, until a run with it was sent.
#[tokio::test]
async fn a_trip_that_was_paid_outside_payroll_is_in_no_run() {
    let w = world().await;
    let (_, city) = policy(&w, &w.people, [50_000, 20_000, 10_000]).await;
    let run = w.open(w.default_group().await, "2027-01").await;
    let trip = approved(&w, 0, city, (day(1, 10), day(1, 12)), 30_000).await;
    w.calculate(run).await;
    assert_eq!(carrier(&w, trip).await, Some(run));

    let outside = sets(&w, &w.hr, trip, None, true).await.unwrap();
    assert!(outside.payment.is_none());
    assert_eq!(halalas(&outside), Some(30_000), "what was approved stays");
    assert!(w.run(run).await.needs_recalculation);
    w.calculate(run).await;
    assert_eq!(trip_amounts(&payslip(&w, run, 0).await), (vec![], vec![]));
    assert_eq!(carrier(&w, trip).await, None);

    sets(&w, &w.hr, trip, None, false).await.unwrap();
    assert!(w.run(run).await.needs_recalculation);
    w.calculate(run).await;
    assert_eq!(carrier(&w, trip).await, Some(run));
    locked(&w, run).await;
    refused(
        sets(&w, &w.hr, trip, None, true).await,
        ErrorCode::Conflict,
        "status",
        "IN_PAYROLL",
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn nobody_sets_the_amount_of_his_own_trip_or_without_the_right() {
    let w = world().await;
    let (_, city) = policy(&w, &w.people, [50_000, 20_000, 10_000]).await;
    let him = member(&w, DefaultRole::HrAdmin).await;
    let employee = member(&w, DefaultRole::Employee).await;
    w.link(w.people[0], &him).await;
    w.link(w.people[1], &employee).await;
    let trip = ask(&w, &him, &form(None, city, day(5, 2), day(5, 3)))
        .await
        .unwrap();
    assert!(!trip.may_change_amount);
    refused(
        sets(&w, &him, trip.id, Some(1_000), false).await,
        ErrorCode::Forbidden,
        "trip_id",
        "OWN_RECORD",
    );
    forbidden(
        sets(&w, &employee, trip.id, Some(1_000), false).await,
        "without the right",
    );
    let unknown = sets(&w, &w.hr, Uuid::now_v7(), Some(1_000), false).await;
    assert_eq!(unknown.unwrap_err().code, ErrorCode::NotFound);
    w.db.drop_database().await;
}

#[tokio::test]
async fn an_amount_outside_the_run_is_due_once_when_the_run_is_locked() {
    let w = world().await;
    let (_, city) = policy(&w, &w.people, [50_000, 20_000, 10_000]).await;
    let run = w.open(w.default_group().await, "2027-01").await;
    let before = w.calculate(run).await.net_total;
    let trip = approved(&w, 0, city, (day(1, 10), day(1, 12)), 30_000).await;
    // A trial run shows it and takes nothing. Of another month, as a month has one run, and gone before the first lock.
    let trial = PayGroupRunInput {
        month: "2027-02".into(),
        is_trial: true,
    };
    let group = w.default_group().await;
    let trial = payroll::pay_groups::create_run(&w.module, &caller(&w.hr), &meta(), group, &trial)
        .await
        .unwrap()
        .id;
    w.calculate(trial).await;
    assert_eq!(trip_amounts(&payslip(&w, trial, 0).await).1, [30_000]);
    assert_eq!(carrier(&w, trip).await, None);
    payroll::run_delete::delete(&w.module, &caller(&w.hr), &meta(), trial)
        .await
        .unwrap();
    for _ in 0..2 {
        assert_eq!(w.calculate(run).await.net_total, before);
        let slip = payslip(&w, run, 0).await;
        assert_eq!(trip_amounts(&slip), (vec![], vec![30_000]));
    }
    let payment = read(&w, trip).await.payment.unwrap();
    assert_eq!(
        (payment.run_id, payment.month.as_str(), payment.way),
        (run, "2027-01", OutsideRun)
    );
    assert_eq!(
        trip_amounts(&payslip(&w, run, 1).await),
        (vec![], vec![]),
        "of nobody else"
    );

    // Sent, then locked: the item may change its way, the run keeps what it says, and the trip stays where it is.
    locked(&w, run).await;
    goes(&w, PaymentWay::InRun).await;
    let by_hand = payroll::outside_payments::list(&w.module, &caller(&w.hr), run)
        .await
        .unwrap();
    assert_eq!(
        (by_hand.due.items, by_hand.due.amount.halalas()),
        (1, 30_000)
    );
    refused(
        withdraw(&w, &w.hr, trip).await,
        ErrorCode::Conflict,
        "status",
        "IN_PAYROLL",
    );
    assert_eq!(carrier(&w, trip).await, Some(run));

    // The next month does not pay it again.
    let february = w.open(w.default_group().await, "2027-02").await;
    w.calculate(february).await;
    assert_eq!(
        trip_amounts(&payslip(&w, february, 0).await),
        (vec![], vec![])
    );
    assert_eq!(carrier(&w, trip).await, Some(run));
    w.db.drop_database().await;
}

#[tokio::test]
async fn an_amount_in_the_salary_comes_off_an_open_run_and_stays_in_a_sent_one() {
    let w = world().await;
    let (_, city) = policy(&w, &w.people, [50_000, 20_000, 10_000]).await;
    goes(&w, PaymentWay::InRun).await;
    let run = w.open(w.default_group().await, "2027-01").await;
    let before = w.calculate(run).await.net_total.halalas();
    let trip = approved(&w, 0, city, (day(1, 31), day(2, 2)), 30_000).await;
    assert_eq!(
        w.calculate(run).await.net_total.halalas(),
        before + 30_000,
        "a trip over the end of the month is paid with its first day"
    );
    assert_eq!(
        trip_amounts(&payslip(&w, run, 0).await),
        (vec![30_000], vec![])
    );
    assert_eq!(read(&w, trip).await.payment.unwrap().way, InRun);

    // Cancelled while the run is open: the run asks for a calculation, and that one pays nothing for it.
    let gone = withdraw(&w, &w.hr, trip).await.unwrap();
    assert_eq!(gone.status, TripStatus::Withdrawn);
    assert!(gone.payment.is_none() && !gone.may_withdraw);
    assert_eq!(gone.amount, Some(Money::from_halalas(30_000)));
    let by = gone.withdrawal.as_ref().unwrap();
    assert_eq!(
        (by.reason.as_str(), by.by_membership_id),
        (WHY, w.hr.membership_id)
    );
    assert!(w.run(run).await.needs_recalculation);
    assert_eq!(w.calculate(run).await.net_total.halalas(), before);
    assert_eq!(withdraw(&w, &w.hr, trip).await.unwrap(), gone, "sent twice");

    let second = approved(&w, 0, city, (day(1, 31), day(2, 2)), 7_000).await;
    w.calculate(run).await;
    payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    let in_payroll = async || {
        refused(
            withdraw(&w, &w.hr, second).await,
            ErrorCode::Conflict,
            "status",
            "IN_PAYROLL",
        );
    };
    in_payroll().await;
    // A trip that is approved now is not in the sent run; the run is approved and locked as it was sent.
    let late = approved(&w, 1, city, (day(1, 5), day(1, 5)), 9_000).await;
    group_world::approve(&w, run).await;
    in_payroll().await;
    let closed = payroll::runs::lock(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    assert_eq!(closed.net_total.halalas(), before + 7_000);
    in_payroll().await;
    assert_eq!(carrier(&w, late).await, None);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_closed_month_leaves_the_trip_to_the_next_open_run_and_a_run_that_goes_gives_it_back() {
    let w = world().await;
    let (_, city) = policy(&w, &w.people, [50_000, 20_000, 10_000]).await;
    let group = w.default_group().await;
    let january = w.open(group, "2027-01").await;
    locked(&w, january).await;
    let trip = approved(&w, 0, city, (day(1, 10), day(1, 12)), 30_000).await;
    let march = approved(&w, 0, city, (day(3, 1), day(3, 2)), 5_000).await;

    let february = w.open(group, "2027-02").await;
    w.calculate(february).await;
    assert_eq!(trip_amounts(&payslip(&w, february, 0).await).1, [30_000]);
    assert_eq!(carrier(&w, trip).await, Some(february));
    assert_eq!(
        carrier(&w, march).await,
        None,
        "its month has not come for this run"
    );

    // The run is deleted, made again, and its month is skipped: the trip waits for the next one each time.
    payroll::run_delete::delete(&w.module, &caller(&w.hr), &meta(), february)
        .await
        .unwrap();
    assert_eq!(carrier(&w, trip).await, None);
    let again = w.open(group, "2027-02").await;
    w.calculate(again).await;
    assert_eq!(carrier(&w, trip).await, Some(again));
    let skip = PayrollRunSkipInput {
        reason: "Synthetic reason text".into(),
        wages_paid_outside: true,
    };
    payroll::month_order::skip(&w.module, &caller(&w.hr), &meta(), again, &skip)
        .await
        .unwrap();
    assert_eq!(carrier(&w, trip).await, None);

    let last = w.open(group, "2027-03").await;
    w.calculate(last).await;
    let mut both = trip_amounts(&payslip(&w, last, 0).await).1;
    both.sort_unstable();
    assert_eq!(both, [5_000, 30_000]);
    assert_eq!(carrier(&w, trip).await, Some(last));
    assert_eq!(carrier(&w, march).await, Some(last));
    w.db.drop_database().await;
}

/// The settlements with the trip item, as eos would tell them: whose, and up to which last working day; and the requests that an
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
            assert_eq!(code, TRIP);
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
            assert_eq!(code, TRIP);
            let taken = self.1.lock().unwrap();
            Ok(requests
                .iter()
                .copied()
                .filter(|id| taken.contains(id))
                .collect())
        })
    }
}

/// q1150-1: a trip that a settlement pays by hand is in no run, also not in one that is reopened afterwards. One that began after the last
/// working day is, and so is each of them once the settlement no longer has the item.
#[tokio::test]
async fn a_trip_settled_by_hand_is_in_no_run() {
    let mut w = world().await;
    let settlements = Arc::new(Settlements::default());
    w.module = w.module.clone().with_leavers(settlements.clone());
    let says = |settled: &[(Uuid, CivilDate)]| {
        *settlements.0.lock().unwrap() = settled
            .iter()
            .map(|(who, to)| (*who, to.as_naive()))
            .collect();
    };
    let (_, city) = policy(&w, &w.people, [50_000, 20_000, 10_000]).await;
    let run = w.open(w.default_group().await, "2027-01").await;
    let both = [(w.people[0], day(1, 15)), (w.people[1], day(1, 31))];

    // A run that was never locked lets it go, and takes it back.
    let open = approved(&w, 1, city, (day(1, 5), day(1, 6)), 9_000).await;
    for (settled, carried) in [(&both[..0], Some(run)), (&both, None), (&[], Some(run))] {
        says(settled);
        w.calculate(run).await;
        assert_eq!(carrier(&w, open).await, carried);
    }
    says(&both);
    w.calculate(run).await;
    locked(&w, run).await;

    let first = approved(&w, 0, city, (day(1, 10), day(1, 12)), 30_000).await;
    let later = approved(&w, 0, city, (day(1, 20), day(1, 21)), 5_000).await;
    let input = payroll::reopen::PayrollRunReopenInput {
        reason: "Synthetic reason".into(),
        expected_reopen_count: 0,
        acknowledge_bank_file: false,
    };
    payroll::reopen::reopen(&w.module, &caller(&w.owner), &meta(), run, &input)
        .await
        .unwrap();
    w.calculate(run).await;
    for (trip, carried) in [(open, None), (first, None), (later, Some(run))] {
        assert_eq!(carrier(&w, trip).await, carried);
    }
    // What a run that was locked before carries stays on it: it may have been paid.
    for settled in [&both[..0], &both] {
        says(settled);
        w.calculate(run).await;
        for trip in [open, first, later] {
            assert_eq!(carrier(&w, trip).await, Some(run));
        }
    }
    w.db.drop_database().await;
}

/// A run that carries a trip is neither sent nor locked once a settlement pays that trip by hand; calculated again it is. One that comes
/// back from its approver lets the trip go too.
#[tokio::test]
async fn a_run_with_a_trip_settled_meanwhile_is_calculated_again_first() {
    let mut w = world().await;
    let settlements = Arc::new(Settlements::default());
    w.module = w.module.clone().with_leavers(settlements.clone());
    let him = w.people[1];
    let settle = |on: bool| {
        let to = on.then(|| (him, day(1, 31).as_naive()));
        *settlements.0.lock().unwrap() = to.into_iter().collect();
    };
    let (_, city) = policy(&w, &w.people, [50_000, 20_000, 10_000]).await;
    let run = w.open(w.default_group().await, "2027-01").await;
    let trip = approved(&w, 1, city, (day(1, 5), day(1, 6)), 9_000).await;
    let code = |slip: Payslip| format!("employee:{}", slip.employee_code);
    let calculated_with_it = async || {
        settle(false);
        w.calculate(run).await;
        assert_eq!(carrier(&w, trip).await, Some(run));
    };
    let hr = caller(&w.hr);
    let send = async || payroll::runs::review(&w.module, &hr, &meta(), run).await;
    let stopped = async |answer: Result<payroll::runs::PayrollRun, AppError>| {
        let error = answer.unwrap_err();
        let details: Vec<(&str, &str)> = error
            .details
            .iter()
            .map(|one| (one.field.as_str(), one.code.as_str()))
            .collect();
        let his = code(payslip(&w, run, 1).await);
        assert_eq!(
            details,
            [("run", "INPUTS_CHANGED"), (his.as_str(), "SETTLED_BY_HAND")]
        );
        assert!(w.run(run).await.needs_recalculation);
        w.calculate(run).await;
        assert_eq!(carrier(&w, trip).await, None);
    };

    // Typed after the calculation: the run is not sent.
    calculated_with_it().await;
    settle(true);
    stopped(send().await).await;

    // HR reads where it is paid. He does not: the settlement may be a draft he knows nothing of.
    let himself = member(&w, DefaultRole::Employee).await;
    w.link(him, &himself).await;
    assert!(read(&w, trip).await.in_settlement);
    let his = trips::get(&w.module, &caller(&himself), trip)
        .await
        .unwrap();
    assert!(his.amount.is_some() && !his.in_settlement);

    // Typed while it waits for its approver, who returns it.
    calculated_with_it().await;
    let sent = send().await.unwrap().approval_request_id.unwrap();
    settle(true);
    let (engine, owner) = (&w.module.attendance.approvals, caller(&w.owner));
    let seen = approvals::requests::get(engine, &owner, sent)
        .await
        .unwrap();
    let back = DecisionInput {
        decision: Decision::Return,
        activation: seen.request.activation,
        comment: Some(WHY.to_owned()),
    };
    approvals::requests::decide(engine, &owner, &meta(), sent, &back)
        .await
        .unwrap();
    drain(&w).await;
    w.calculate(run).await;
    assert_eq!(carrier(&w, trip).await, None);

    // Typed while it waits, and approved: it is not locked, comes back, and is locked without the trip.
    calculated_with_it().await;
    send().await.unwrap();
    settle(true);
    group_world::approve(&w, run).await;
    stopped(payroll::runs::lock(&w.module, &hr, &meta(), run).await).await;
    locked(&w, run).await;
    assert_eq!(carrier(&w, trip).await, None);
    w.db.drop_database().await;
}

/// On or off for the company, or for one pay group (None: as the company).
/// q1150-3: a trip that an addition of a settlement names is in no run and nobody cancels it. He himself is not told of the settlement. The
/// item can be switched off: nothing waits for it any more.
#[tokio::test]
async fn a_trip_named_by_a_settlement_is_paid_there_only() {
    let mut w = world().await;
    let settlements = Arc::new(Settlements::default());
    w.module = w.module.clone().with_leavers(settlements.clone());
    let (_, city) = policy(&w, &w.people, [50_000, 20_000, 10_000]).await;
    let run = w.open(w.default_group().await, "2027-01").await;
    let trip = approved(&w, 1, city, (day(1, 5), day(1, 6)), 9_000).await;
    let other = approved(&w, 1, city, (day(1, 10), day(1, 11)), 5_000).await;
    w.calculate(run).await;
    settlements.1.lock().unwrap().insert(trip);

    let sent = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run).await;
    let codes: Vec<String> = sent
        .unwrap_err()
        .details
        .into_iter()
        .map(|d| d.code)
        .collect();
    assert_eq!(codes, ["INPUTS_CHANGED", "SETTLED_BY_HAND"]);
    let conflict = ErrorCode::Conflict;
    refused(
        withdraw(&w, &w.hr, trip).await,
        conflict,
        "status",
        "IN_SETTLEMENT",
    );
    w.calculate(run).await;
    assert_eq!(carrier(&w, trip).await, None);
    assert_eq!(carrier(&w, other).await, Some(run));
    // Its amount stays, and nobody says that he got it elsewhere (q1181-5).
    for (amount, outside) in [(Some(8_000), false), (None, true)] {
        let answer = sets(&w, &w.owner, trip, amount, outside).await;
        refused(answer, conflict, "status", "IN_SETTLEMENT");
    }
    assert!(read(&w, trip).await.in_settlement);
    refused(
        withdraw(&w, &w.hr, trip).await,
        conflict,
        "status",
        "IN_SETTLEMENT",
    );
    let himself = member(&w, DefaultRole::Employee).await;
    w.link(w.people[1], &himself).await;
    let his = trips::get(&w.module, &caller(&himself), trip)
        .await
        .unwrap();
    assert!(!his.in_settlement);
    let error = withdraw(&w, &himself, trip).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    assert_eq!(error.details[0].code, "OWN_RECORD");

    withdraw(&w, &w.hr, other).await.unwrap();
    w.calculate(run).await;
    switch(&w, None, Some(false)).await.unwrap();
    settlements.1.lock().unwrap().clear();
    w.calculate(run).await;
    assert_eq!(carrier(&w, trip).await, Some(run), "free again, and paid");
    w.db.drop_database().await;
}

/// Whoever runs the payroll he is in himself reads that his pay changed, not that a settlement pays his trip: it may be a draft he knows
/// nothing of. His colleague reads why.
#[tokio::test]
async fn a_refused_run_does_not_tell_its_sender_of_his_own_settlement() {
    let mut w = world().await;
    let settlements = Arc::new(Settlements::default());
    w.module = w.module.clone().with_leavers(settlements.clone());
    let (_, city) = policy(&w, &w.people, [50_000, 20_000, 10_000]).await;
    let run = w.open(w.default_group().await, "2027-01").await;
    approved(&w, 1, city, (day(1, 5), day(1, 6)), 9_000).await;
    let himself = member(&w, DefaultRole::HrAdmin).await;
    w.link(w.people[1], &himself).await;
    for (who, why) in [(&himself, "PAY_CHANGED"), (&w.hr, "SETTLED_BY_HAND")] {
        let settle = |settled| *settlements.0.lock().unwrap() = settled;
        settle(HashMap::new());
        w.calculate(run).await;
        settle([(w.people[1], day(1, 31).as_naive())].into());
        let sent = payroll::runs::review(&w.module, &caller(who), &meta(), run).await;
        let codes: Vec<String> = sent
            .unwrap_err()
            .details
            .into_iter()
            .map(|one| one.code)
            .collect();
        assert_eq!(codes, ["INPUTS_CHANGED", why]);
    }
    w.db.drop_database().await;
}

async fn switch(w: &World, group: Option<Uuid>, on: Option<bool>) -> Result<(), AppError> {
    let (by, kind) = (caller(&w.hr), PayItemKind::Addition);
    let now = item_settings::get(&w.module, &by, kind, TRIP, group)
        .await
        .unwrap();
    let input = PayItemSettingInput {
        expected_version: now.version,
        enabled: Some(on),
        ..Default::default()
    };
    item_settings::set(&w.module, &by, &meta(), (kind, TRIP), group, &input)
        .await
        .map(|_| ())
}

#[tokio::test]
async fn the_item_stays_on_while_trips_need_it_and_off_nobody_asks_for_one() {
    let w = world().await;
    let (hr, conflict) = (caller(&w.hr), ErrorCode::Conflict);
    let (_, city) = policy(&w, &w.people, [50_000, 20_000, 10_000]).await;
    let a = group_world::group(&w, "مجموعة أ").await;
    let placed = PayGroupMemberInput {
        employee_id: w.people[1],
        from_month: "2027-01".into(),
        expected_pay_group_id: None,
    };
    payroll::pay_groups::place(&w.module, &hr, &meta(), a, &placed)
        .await
        .unwrap();
    let of_first = form(Some(w.people[0]), city, day(3, 2), day(3, 2));
    let of_second = form(Some(w.people[1]), city, day(3, 2), day(3, 2));
    let asks = async |input: &TripInput| ask(&w, &w.hr, input).await;
    let cancels = async |trip: Trip| {
        let engine = &w.module.attendance.approvals;
        let (id, input) = (
            trip.approval_request_id.unwrap(),
            CancelInput { comment: None },
        );
        approvals::requests::cancel(engine, &hr, &meta(), id, &input)
            .await
            .unwrap();
        drain(&w).await;
    };

    // One that waits keeps the item on for the company and for his group, not for the other group.
    let waits = asks(&of_first).await.unwrap();
    for group in [None, Some(w.default_group().await)] {
        let answer = switch(&w, group, Some(false)).await;
        refused(answer, conflict, "stopped", "IN_OPEN_TRIPS");
    }
    switch(&w, Some(a), Some(false)).await.unwrap();
    refused(
        asks(&of_second).await,
        conflict,
        "employee_id",
        "TRIPS_STOPPED",
    );
    let stopped = async |person: usize| {
        let him = Some(w.people[person]);
        trips::form(&w.module, &hr, him).await.unwrap().stopped
    };
    assert!(!stopped(0).await && stopped(1).await);

    // Off for the company; the group that says on goes on, and its trips do not keep the company's switch.
    cancels(waits).await;
    switch(&w, Some(a), Some(true)).await.unwrap();
    let his = asks(&of_second).await.unwrap();
    switch(&w, None, Some(false)).await.unwrap();
    refused(
        asks(&of_first).await,
        conflict,
        "employee_id",
        "TRIPS_STOPPED",
    );
    // As the company again would be off for him.
    let answer = switch(&w, Some(a), None).await;
    refused(answer, conflict, "stopped", "IN_OPEN_TRIPS");
    cancels(his).await;
    switch(&w, None, Some(true)).await.unwrap();

    // Approved: open until a run pays it, and an open run that carries it is named.
    let trip = approved(&w, 0, city, (day(1, 10), day(1, 10)), 30_000).await;
    let answer = switch(&w, None, Some(false)).await;
    refused(answer, conflict, "stopped", "IN_OPEN_TRIPS");
    let run = w.open(w.default_group().await, "2027-01").await;
    w.calculate(run).await;
    assert_eq!(carrier(&w, trip).await, Some(run));
    let answer = switch(&w, None, Some(false)).await;
    refused(answer, conflict, "stopped", "IN_OPEN_RUN");
    locked(&w, run).await;
    switch(&w, None, Some(false)).await.unwrap();
    assert_eq!(carrier(&w, trip).await, Some(run));
    w.db.drop_database().await;
}

/// q1128-4: HR types the amount of a trip that comes into the run by itself.
#[tokio::test]
async fn an_amount_typed_for_a_trip_that_waits_to_be_paid_is_warned_about() {
    let w = world().await;
    let (_, city) = policy(&w, &w.people, [50_000, 20_000, 10_000]).await;
    let run = w.open(w.default_group().await, "2027-01").await;
    approved(&w, 0, city, (day(1, 10), day(1, 10)), 30_000).await;
    let hr = caller(&w.hr);
    for (person, warned) in [(0, Some(TRIP)), (1, None)] {
        let input = RunEntryInput {
            days: None,
            employee_id: w.people[person],
            kind: EntryKind::Addition,
            code: Some(TRIP.to_owned()),
            name_ar: None,
            name_en: None,
            amount: Some(Money::from_halalas(30_000)),
            overtime_minutes: None,
            note: None,
            idempotency_key: None,
            consent_on: None,
            reason: None,
            payment_way: None,
        };
        let typed = payroll::runs::add_entry(&w.module, &hr, &meta(), run, &input)
            .await
            .unwrap();
        assert_eq!(typed.also_taken_by_system.as_deref(), warned);
        let listed = payroll::runs::list_entries(&w.module, &hr, run)
            .await
            .unwrap();
        let found = listed.items.iter().find(|one| one.id == typed.id).unwrap();
        assert_eq!(found.also_taken_by_system.as_deref(), warned);
    }
    w.db.drop_database().await;
}

/// An approved trip is a promise: the switch stops new requests, not its payment.
#[tokio::test]
async fn a_trip_is_paid_by_the_group_he_was_moved_into_also_where_the_item_is_off() {
    let w = world().await;
    let (_, city) = policy(&w, &w.people, [50_000, 20_000, 10_000]).await;
    let a = group_world::group(&w, "مجموعة أ").await;
    switch(&w, Some(a), Some(false)).await.unwrap();
    let trip = approved(&w, 1, city, (day(1, 10), day(1, 10)), 30_000).await;
    let placed = PayGroupMemberInput {
        employee_id: w.people[1],
        from_month: "2027-01".into(),
        expected_pay_group_id: None,
    };
    payroll::pay_groups::place(&w.module, &caller(&w.hr), &meta(), a, &placed)
        .await
        .unwrap();
    refused(
        ask(
            &w,
            &w.hr,
            &form(Some(w.people[1]), city, day(3, 2), day(3, 2)),
        )
        .await,
        ErrorCode::Conflict,
        "employee_id",
        "TRIPS_STOPPED",
    );
    let run = w.open(a, "2027-01").await;
    w.calculate(run).await;
    assert_eq!(
        trip_amounts(&payslip(&w, run, 1).await),
        (vec![], vec![30_000])
    );
    assert_eq!(carrier(&w, trip).await, Some(run));
    w.db.drop_database().await;
}

#[tokio::test]
async fn everybody_sees_his_own_and_hr_everybodys() {
    let w = world().await;
    let (_, city) = policy(&w, &w.people, [0, 0, 0]).await;
    // Before the requests: what the only HR admin asks for goes to the owner.
    let other = member(&w, DefaultRole::HrAdmin).await;
    let him = member(&w, DefaultRole::Employee).await;
    let stranger = member(&w, DefaultRole::Employee).await;
    w.link(w.people[0], &him).await;
    w.link(w.people[1], &stranger).await;
    let today = day(4, 11);

    // He asks for himself, and for nobody else.
    let own = ask(&w, &him, &form(None, city, day(5, 2), day(5, 3)))
        .await
        .unwrap();
    assert_eq!(own.requested_by_membership_id, him.membership_id);
    assert!(own.amounts_shown);
    forbidden(
        ask(
            &w,
            &him,
            &form(Some(w.people[1]), city, day(5, 2), day(5, 3)),
        )
        .await,
        "for somebody else",
    );
    forbidden(
        trips::form(&w.module, &caller(&him), Some(w.people[1])).await,
        "the form of somebody else",
    );
    let second = ask(&w, &w.hr, &form(Some(w.people[1]), city, today, day(4, 12)))
        .await
        .unwrap();
    let third = ask(
        &w,
        &w.hr,
        &form(Some(w.people[2]), city, day(6, 1), day(6, 1)),
    )
    .await
    .unwrap();

    let list = async |who: &Principal, filter: TripFilter, page: (u32, Option<String>)| {
        let page = PageRequest::new(Some(page.0), page.1).unwrap();
        trips::list(&w.module, &caller(who), &filter, &page).await
    };
    let ids = |trips: &[Trip]| trips.iter().map(|trip| trip.id).collect::<Vec<_>>();
    let all = TripFilter::default();
    let first = list(&w.hr, all.clone(), (2, None)).await.unwrap();
    assert_eq!(first.total, 3);
    assert_eq!(ids(&first.items), [third.id, own.id]);
    assert!(
        !first.may_request && first.may_request_for_others,
        "HR has no file"
    );
    let rest = list(
        &w.hr,
        all.clone(),
        (2, first.page.next_cursor().map(str::to_owned)),
    )
    .await
    .unwrap();
    assert_eq!(ids(&rest.items), [second.id]);
    assert!(rest.page.next_cursor().is_none());
    let found = TripFilter {
        q: Some("e3".into()),
        ..all.clone()
    };
    assert_eq!(
        ids(&list(&w.hr, found, (50, None)).await.unwrap().items),
        [third.id]
    );
    let decided = TripFilter {
        status: Some(TripStatus::Approved),
        ..all.clone()
    };
    assert_eq!(list(&w.hr, decided, (50, None)).await.unwrap().total, 0);

    let mine = list(&him, all.clone(), (50, None)).await.unwrap();
    assert_eq!((ids(&mine.items), mine.total), (vec![own.id], 1));
    assert!(mine.may_request && !mine.may_request_for_others);
    let of_other = TripFilter {
        employee_id: Some(w.people[1]),
        ..all.clone()
    };
    forbidden(
        list(&him, of_other, (50, None)).await,
        "the list of another",
    );
    forbidden(
        trips::get(&w.module, &caller(&him), second.id).await,
        "the trip of another",
    );

    // Approved: he cancels his own before it begins, and not once it has; HR can, and he is told. The run of those days reads
    // attendance, so it asks for a calculation each time, although the trip pays nothing.
    let april = w.open(w.default_group().await, "2027-04").await;
    w.calculate(april).await;
    for trip in [&own, &second] {
        answers(&w, &other, trip, Decision::Approve).await.unwrap();
    }
    drain(&w).await;
    assert!(w.run(april).await.needs_recalculation);
    assert!(!w.calculate(april).await.needs_recalculation);
    let own_now = trips::get(&w.module, &caller(&him), own.id).await.unwrap();
    assert_eq!(own_now.status, TripStatus::Approved);
    assert!(own_now.may_withdraw);
    forbidden(withdraw(&w, &him, second.id).await, "of another");
    assert_eq!(
        withdraw(&w, &him, own.id).await.unwrap().status,
        TripStatus::Withdrawn
    );
    refused(
        withdraw(&w, &stranger, second.id).await,
        ErrorCode::Forbidden,
        "trip_id",
        "OWN_RECORD",
    );
    assert!(!w.run(april).await.needs_recalculation);
    withdraw(&w, &w.hr, second.id).await.unwrap();
    assert!(w.run(april).await.needs_recalculation);
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let told: Vec<Uuid> = sqlx::query_scalar(
        "SELECT recipient_membership_id FROM notifications WHERE kind = 'BUSINESS_TRIP_WITHDRAWN'",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(told, [stranger.membership_id], "not for his own");
    // The audit log has neither what the trip was for nor why it was cancelled.
    let audited: Vec<(String, serde_json::Value)> = sqlx::query_as(
        "SELECT action, after_data FROM audit_events WHERE action LIKE 'payroll.trip.%'",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    for action in ["submit", "decide", "withdraw"] {
        let name = format!("payroll.trip.{action}");
        assert!(audited.iter().any(|(one, _)| *one == name), "{name}");
    }
    for (_, after) in &audited {
        let text = after.to_string();
        assert!(!text.contains(WHY) && !text.contains("Synthetic purpose"));
    }
    drop(tx);
    w.db.drop_database().await;
}

/// The chain is the company's own: whoever it names opens the trip and decides it, without any right on trips of others.
#[tokio::test]
async fn who_decides_reads_the_trip_without_a_right_on_it() {
    let w = world().await;
    let (_, city) = policy(&w, &w.people, [0, 0, 0]).await;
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
    approvals::config::ensure_builtin_type(&mut tx, &trips::approval_type())
        .await
        .unwrap();
    let changed = sqlx::query(
        "UPDATE approval_chains c SET steps = $1 FROM approval_request_types t \
         WHERE t.tenant_id = c.tenant_id AND t.id = c.request_type_id AND t.code = 'business_trip'",
    )
    .bind(serde_json::to_value(&steps).unwrap())
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(changed.rows_affected(), 1);
    tx.commit().await.unwrap();

    let input = form(Some(w.people[0]), city, day(5, 2), day(5, 3));
    let trip = ask(&w, &w.hr, &input).await.unwrap();
    let seen = trips::get(&w.module, &caller(&named), trip.id)
        .await
        .unwrap();
    // Nobody approves an amount he cannot see (q1128-5).
    assert!(seen.amounts_shown && seen.terms.is_some());
    assert_eq!(seen.amount, Some(Money::from_halalas(0)));
    let other = member(&w, DefaultRole::Employee).await;
    forbidden(
        trips::get(&w.module, &caller(&other), trip.id).await,
        "no step, no right",
    );
    answers(&w, &named, &trip, Decision::Approve).await.unwrap();
    drain(&w).await;
    assert_eq!(read(&w, trip.id).await.status, TripStatus::Approved);

    // Another company finds nothing.
    let elsewhere = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let hers = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        elsewhere,
        DefaultRole::Owner,
    )
    .await;
    let hers = caller(&hers);
    let unknown = trips::get(&w.module, &hers, trip.id).await.unwrap_err();
    assert_eq!(unknown.code, ErrorCode::NotFound);
    let input = TripWithdrawInput { reason: WHY.into() };
    let unknown = trips::withdraw(&w.module, &hers, &meta(), trip.id, &input)
        .await
        .unwrap_err();
    assert_eq!(unknown.code, ErrorCode::NotFound);
    w.db.drop_database().await;
}

/// What the database itself refuses, whatever the code does.
#[tokio::test]
async fn the_database_keeps_what_was_decided() {
    let w = world().await;
    let (_, city) = policy(&w, &w.people, [50_000, 20_000, 10_000]).await;
    let run = w.open(w.default_group().await, "2027-01").await;
    let trip = approved(&w, 0, city, (day(1, 10), day(1, 12)), 30_000).await;
    locked(&w, run).await;
    for (statement, what) in [
        (
            "UPDATE payroll_trips SET amount = amount + 1 WHERE id = $1",
            "the amount",
        ),
        (
            "UPDATE payroll_trips SET typed_amount = 1, amount = 1, amount_note = 'abc', amount_set_at = now(), \
             amount_set_by_membership_id = requested_by_membership_id WHERE id = $1",
            "another amount typed",
        ),
        (
            "UPDATE payroll_trips SET paid_outside_run = true, amount_note = 'abc', amount_set_at = now(), \
             amount_set_by_membership_id = requested_by_membership_id WHERE id = $1",
            "paid outside and in a run",
        ),
        (
            "UPDATE payroll_trips SET agreed = '{}' WHERE id = $1",
            "what the approver saw",
        ),
        (
            "UPDATE payroll_trips SET status = 'PENDING', decided_at = NULL, terms = NULL, amount = NULL, pay_run_id = NULL, \
             pay_way = NULL WHERE id = $1",
            "the decision",
        ),
        (
            "UPDATE payroll_trips SET pay_run_id = NULL, pay_way = NULL WHERE id = $1",
            "off a locked run",
        ),
        (
            "UPDATE payroll_trips SET pay_way = 'IN_RUN' WHERE id = $1",
            "the way in a locked run",
        ),
    ] {
        // Only the api says something about the amount, and what the approver agreed to (0180).
        let of_api = statement.contains("amount_note") || statement.contains("agreed");
        let role = if of_api {
            w.db.app_user()
        } else {
            w.db.app_worker()
        };
        let mut tx = role.begin_tenant(&w.tenant).await.unwrap();
        let error = sqlx::query(statement)
            .bind(trip)
            .execute(&mut *tx)
            .await
            .unwrap_err();
        let code = error.as_database_error().and_then(|one| one.code());
        assert_eq!(code.as_deref(), Some("23514"), "{what}");
    }
    // Neither role deletes a trip, the api does not decide, and it writes no approved amount anew.
    for (statement, expected) in [
        ("DELETE FROM payroll_trips WHERE id = $1", "42501"),
        (
            "UPDATE payroll_trips SET decided_at = now() WHERE id = $1",
            "42501",
        ),
        ("UPDATE payroll_trips SET amount = 1 WHERE id = $1", "23514"),
    ] {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let error = sqlx::query(statement)
            .bind(trip)
            .execute(&mut *tx)
            .await
            .unwrap_err();
        let code = error.as_database_error().and_then(|one| one.code());
        assert_eq!(code.as_deref(), Some(expected), "{statement}");
    }
    w.db.drop_database().await;
}
