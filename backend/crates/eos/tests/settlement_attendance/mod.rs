//! T-0290 (migration 0174): the changed attendance days of a leaver in his settlement. His service ended on 2026-11-30 and the run of
//! November is locked, so no later run covers him. A day is 300.00 and an hour of overtime 50.00 of the wage of 9,000.00.

use approvals::requests::{Decision, DecisionInput};
use approvals::stand_in::{DecideForInput, decide_for};
use attendance::compute::DayStatus;
use attendance::sheet::SheetDayValue;
use eos::open_attendance::{
    DIFFERENCES_OPEN, LATE_UNPAID_LEAVE, TICKET_BY_HAND, TICKETS_UNPAID, TRIP_BY_HAND,
    TRIPS_NO_AMOUNT, TRIPS_UNPAID,
};
use eos::settlement_amounts::{self as amounts, SettlementEntryInput, SettlementEntryUpdate};
use eos::settlement_differences::{self as differences, CHOICE_OUTDATED, DIFFERENCES_CHANGED};
use eos::settlement_requests::{
    self as requests, SettlementRequestInput, SettlementRequestKind, SettlementRequestsInput,
};
use payroll::Leavers as _;
use payroll::entry_ways::EntryPaymentWay;
use payroll::open_differences::{self, OpenDifferenceFilter, OpenDifferenceState};
use payroll::runs::EntryKind;
use payroll::settlement_differences::{
    SettlementDifferenceChoice, SettlementDifferenceInput, SettlementDifferenceLine,
    SettlementDifferenceState as State,
};
use serde_json::{Value, json};

use super::*;

/// The operator's check: the facts of a request are those of its record.
const FACT_CHECK: &str = include_str!("../../../../bins/api/ops/builtin_request_facts.sql");
const REASON: &str = "synthetic: settled in cash";
const DAY: i64 = 30_000;
const HOUR: i64 = 5_000;

fn value(status: DayStatus, accepted: i64, waiting: i64) -> Value {
    let value = SheetDayValue {
        status,
        leave_type_code: None,
        overtime_accepted_minutes: accepted,
        overtime_waiting_minutes: waiting,
        ..SheetDayValue::on_leave("")
    };
    serde_json::to_value(value).unwrap()
}

pub(super) fn absent() -> Value {
    value(DayStatus::Absent, 0, 0)
}

fn overtime(minutes: i64) -> Value {
    value(DayStatus::Present, minutes, 0)
}

/// Somebody who left and was paid for November from its confirmed sheet.
struct Leaver {
    id: Uuid,
    version: Uuid,
}

async fn leavers<const N: usize>(w: &World, codes: [&str; N]) -> [Leaver; N] {
    let mut people = Vec::new();
    for code in codes {
        people.push(employee(w, code, "INDEFINITE").await);
    }
    let november = (day(2026, 11, 1), day(2026, 11, 30));
    let on_it: Vec<_> = people.iter().map(|id| (*id, true)).collect();
    let sheet = super::settlement_sheet::sheet_of(w, november, None, &on_it).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let version: Uuid =
        sqlx::query_scalar("SELECT current_version_id FROM time_sheets WHERE id = $1")
            .bind(sheet)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    for id in &people {
        sqlx::query(
            "UPDATE employees SET end_date = DATE '2026-11-30', status = 'INACTIVE' WHERE id = $1",
        )
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    let run = open_run(w, "2026-11-01").await;
    for (id, code) in people.iter().zip(codes) {
        let attendance = json!({
            "sheets": [{ "legal_entity_id": w.entity, "pay_group_id": null, "version_id": version }],
            "rates": {
                "monthly_wage": WAGE, "monthly_basic": 600_000, "weekly_hours": 40, "work_days_per_week": 5,
                "overtime_day": "EIGHT_OR_CONTRACT",
            },
        });
        payslip(w, run, (*id, code), attendance).await;
    }
    move_run(w, run, &["CALCULATED", "REVIEWED", "APPROVED", "LOCKED"])
        .await
        .unwrap();
    let all: Vec<Leaver> = people
        .into_iter()
        .map(|id| Leaver { id, version })
        .collect();
    all.try_into().ok().unwrap()
}

async fn open_run(w: &World, month: &str) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let run = sqlx::query_scalar(
        "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end, created_by_membership_id) \
         SELECT $1, $2, m.d, (m.d + interval '1 month - 1 day')::date, $4 FROM (SELECT $3::date AS d) m RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.entity)
    .bind(month)
    .bind(w.hr.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    run
}

async fn payslip(w: &World, run: Uuid, (employee, code): (Uuid, &str), attendance: Value) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_payslips (tenant_id, run_id, employee_id, employee_code, days_in_period, employed_days, gross_amount, \
         deduction_amount, net_amount, employer_contribution, lines, facts) \
         VALUES ($1, $2, $3, $4, 30, 30, 900000, 0, 900000, 0, '[]', $5)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(run)
    .bind(employee)
    .bind(code)
    .bind(json!({
        "absent_days": 0, "late_minutes": 0, "unpaid_leave_days": 0, "overtime_minutes": 0, "attendance_computed_to": null,
        "attendance": attendance
    }))
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// What a payslip says that settles `difference`.
fn settles(difference: Uuid) -> Value {
    json!({ "differences": [{ "month": "2026-11", "amount": -DAY, "difference_ids": [difference] }] })
}

async fn move_run(w: &World, run: Uuid, states: &[&str]) -> Result<(), sqlx::Error> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for status in states {
        sqlx::query(
            "UPDATE payroll_runs SET status = $2, locked_at = CASE WHEN $2 = 'LOCKED' THEN now() END WHERE id = $1",
        )
        .bind(run)
        .bind(status)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await.unwrap();
    Ok(())
}

/// The day changed after its sheet was confirmed and paid in full.
async fn changed(w: &World, who: &Leaver, date: u32, after: Value) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let id = sqlx::query_scalar(
        "INSERT INTO time_sheet_differences (tenant_id, version_id, employee_id, work_date, cause, day_before, day_after) \
         VALUES ($1, $2, $3, $4, 'PUNCH', NULL, $5) RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(who.version)
    .bind(who.id)
    .bind(day(2026, 11, date).as_naive())
    .bind(after)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn changed_again(w: &World, difference: Uuid, after: Value) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE time_sheet_differences SET day_after = $2 WHERE id = $1")
        .bind(difference)
        .bind(after)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// (status, reason, accepted, refused, waiting minutes) of the sheet's own decision.
async fn decided(w: &World, difference: Uuid) -> (String, Option<String>, [i64; 3]) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let (status, reason, after): (String, Option<String>, Value) = sqlx::query_as(
        "SELECT status, reason, day_after FROM time_sheet_differences WHERE id = $1",
    )
    .bind(difference)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let after: SheetDayValue = serde_json::from_value(after).unwrap();
    let minutes = [
        after.overtime_accepted_minutes,
        after.overtime_refused_minutes,
        after.overtime_waiting_minutes,
    ];
    (status, reason, minutes)
}

/// Of the rows of `settlement`: (standing, claimed).
async fn held(w: &World, settlement: Uuid) -> (i64, i64) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query_as(
        "SELECT count(*) FILTER (WHERE ended_at IS NULL), count(claimed_at) FROM payroll_settlement_differences \
         WHERE settlement_id = $1",
    )
    .bind(settlement)
    .fetch_one(&mut *tx)
    .await
    .unwrap()
}

async fn draft_of(w: &World, who: &Leaver) -> Settlement {
    let input = SettlementInput {
        employee_id: who.id,
        termination_type: TerminationType::ContractEnd,
        last_working_day: day(2026, 11, 30),
        note: None,
    };
    settlements::create(&w.eos, &caller(&w.hr), &meta(), &input)
        .await
        .unwrap()
}

async fn read(w: &World, id: Uuid) -> Settlement {
    let found = settlements::get(&w.eos, &caller(&w.hr), id).await.unwrap();
    assert!(net_adds_up(w, id).await);
    found
}

async fn recalculated(w: &World, id: Uuid) -> Settlement {
    let input = RecalculateInput {
        termination_type: None,
        last_working_day: None,
    };
    settlements::recalculate(&w.eos, &caller(&w.hr), &meta(), id, &input)
        .await
        .unwrap()
}

async fn submit(w: &World, id: Uuid) -> Result<Settlement, AppError> {
    settlements::submit(&w.eos, &caller(&w.hr), &meta(), id).await
}

fn of(s: &Settlement, difference: Uuid) -> &SettlementDifferenceLine {
    let mut lines = s.attendance_lines.iter();
    lines.find(|line| line.difference_id == difference).unwrap()
}

/// (state, amount) of each line.
fn states(s: &Settlement) -> Vec<(State, Option<i64>)> {
    let lines = s.attendance_lines.iter();
    lines
        .map(|line| (line.state, line.amount.map(Money::halalas)))
        .collect()
}

/// (to pay, to take, net beside both).
fn sums(s: &Settlement) -> (i64, i64, i64) {
    let (pay, take) = (s.attendance_to_pay, s.attendance_to_take);
    let (pay, take) = (pay.halalas(), take.halalas());
    (pay, take, s.net_amount.halalas() - pay + take)
}

fn take(accepted_minutes: Option<i64>, reason: Option<&str>) -> SettlementDifferenceInput {
    SettlementDifferenceInput {
        choice: SettlementDifferenceChoice::Take,
        reason: reason.map(str::to_owned),
        accepted_minutes,
        facts_key: String::new(),
    }
}

fn leave_out() -> SettlementDifferenceInput {
    SettlementDifferenceInput {
        choice: SettlementDifferenceChoice::LeaveOut,
        ..take(None, Some(REASON))
    }
}

/// `who` chooses about the line as it is shown in `s`.
async fn choose(
    w: &World,
    who: &Principal,
    (s, difference): (&Settlement, Uuid),
    input: SettlementDifferenceInput,
) -> Result<Settlement, AppError> {
    let input = SettlementDifferenceInput {
        facts_key: of(s, difference).facts_key.clone(),
        ..input
    };
    differences::choose(&w.eos, &caller(who), &meta(), (s.id, difference), &input).await
}

async fn drain(w: &World) {
    let mut registry = jobs::Registry::new();
    let job = eos::decision::DECISION_JOB;
    let options = jobs::JobOptions::default();
    registry
        .register_job(
            job.clone(),
            eos::decision::DecisionHandler {
                module: w.eos.clone(),
            },
            options,
        )
        .unwrap();
    for event in [
        approvals::REQUEST_APPROVED,
        approvals::REQUEST_REJECTED,
        approvals::REQUEST_CANCELLED,
    ] {
        registry
            .subscribe(event, job.clone(), jobs::Retry::UpTo(3))
            .unwrap();
    }
    let config = jobs::WorkerConfig::new("settlement-attendance-test");
    let worker = jobs::Worker::new(w.db.app_worker().clone(), registry, config).unwrap();
    for _ in 0..30 {
        if worker.run_once().await.unwrap() == 0 {
            break;
        }
    }
}

async fn activation(w: &World, request: Uuid) -> i32 {
    let seen = approvals::requests::get(&w.eos.approvals, &caller(&w.owner), request).await;
    seen.unwrap().request.activation
}

/// The owner decides the sent settlement and the worker applies it.
async fn decide(w: &World, sent: &Settlement, decision: Decision) -> Settlement {
    let request = sent.approval_request_id.unwrap();
    let input = DecisionInput {
        decision,
        activation: activation(w, request).await,
        comment: (decision == Decision::Reject).then(|| "synthetic reason".to_owned()),
    };
    let owner = caller(&w.owner);
    approvals::requests::decide(&w.eos.approvals, &owner, &meta(), request, &input)
        .await
        .unwrap();
    drain(w).await;
    read(w, sent.id).await
}

async fn facts_of(w: &World, sent: &Settlement) -> Value {
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let facts = sqlx::query_scalar("SELECT facts FROM approval_requests WHERE id = $1")
        .bind(sent.approval_request_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let differs = sqlx::query(FACT_CHECK).fetch_all(&mut *tx).await.unwrap();
    assert!(differs.is_empty(), "the facts are those of the record");
    facts
}

/// Each day is a line, both directions are in the net, one is left out with a reason, the approver reads the sums, and the confirmation
/// settles every one of them on its sheet. What changes after that, also after the payment, is said (q1139-1, q1139-3).
#[tokio::test]
async fn both_directions_are_taken_and_settled_once() {
    let w = world().await;
    let hr = caller(&w.hr);
    let [who] = leavers(&w, ["S950"]).await;
    let late = changed(&w, &who, 12, absent()).await;
    let gone = changed(&w, &who, 8, absent()).await;
    let worked = changed(&w, &who, 10, overtime(60)).await;
    let draft = draft_of(&w, &who).await;
    let lines = draft.attendance_lines.iter();
    let named: Vec<_> = lines
        .map(|line| (line.difference_id, line.work_date))
        .collect();
    assert_eq!(
        named,
        [
            (gone, day(2026, 11, 8)),
            (worked, day(2026, 11, 10)),
            (late, day(2026, 11, 12))
        ]
    );
    let all = [-DAY, HOUR, -DAY].map(|amount| (State::Taken, Some(amount)));
    assert_eq!(states(&draft), all);
    let (pay, taken, beside) = sums(&draft);
    assert_eq!((pay, taken), (HOUR, 2 * DAY));
    let of_line = |s: &Settlement, code: &str| line(s, code).map(|line| (line.kind, line.amount));
    assert_eq!(
        of_line(&draft, "ATTENDANCE_TO_PAY"),
        Some((EosLineKind::Earning, HOUR))
    );
    assert_eq!(
        of_line(&draft, "ATTENDANCE_TO_TAKE"),
        Some((EosLineKind::Deduction, 2 * DAY))
    );
    let shown = read(&w, draft.id).await;
    assert!(!warned(&shown, DIFFERENCES_OPEN) && shown.attendance_differences.is_none());
    assert_eq!(held(&w, draft.id).await, (0, 0));

    let without = choose(&w, &w.hr, (&draft, late), leave_out())
        .await
        .unwrap();
    assert_eq!(of(&without, late).state, State::LeftOut);
    assert_eq!(sums(&without), (HOUR, DAY, beside));
    let chosen = of(&without, late).choice.clone().unwrap();
    assert_eq!(chosen.choice, SettlementDifferenceChoice::LeaveOut);
    assert_eq!(chosen.reason.as_deref(), Some(REASON));
    // The same again stores nothing.
    choose(&w, &w.hr, (&draft, late), leave_out())
        .await
        .unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let audited: Vec<(Value, Value)> = sqlx::query_as(
        "SELECT before_data, after_data FROM audit_events \
         WHERE action = 'eos.settlement.difference_choose' AND entity_id = $1",
    )
    .bind(draft.id)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    drop(tx);
    assert_eq!(audited.len(), 1);
    assert_eq!(audited[0].0["state"], "TAKEN");
    assert_eq!(audited[0].1["state"], "LEFT_OUT");
    assert!(!format!("{audited:?}").contains(REASON));

    let sent = submit(&w, draft.id).await.unwrap();
    assert_eq!(held(&w, draft.id).await, (3, 3));
    let facts = facts_of(&w, &sent).await;
    assert_eq!(facts["attendance_to_pay"], HOUR);
    assert_eq!(facts["attendance_to_take"], DAY);
    assert_eq!(facts["attendance_days_left_out"], 1);
    assert_eq!(facts["attendance_left_out_to_take"], DAY);
    assert!(facts.get("attendance_left_out_to_pay").is_none());

    let confirmed = decide(&w, &sent, Decision::Approve).await;
    assert_eq!(confirmed.status, SettlementStatus::Confirmed);
    assert_eq!(states(&confirmed), states(&without));
    assert!(!warned(&confirmed, DIFFERENCES_OPEN));
    let outside = "المخالصة النهائية / Final settlement".to_owned();
    for difference in [gone, worked] {
        let (status, reason, _) = decided(&w, difference).await;
        assert_eq!(
            (status.as_str(), reason),
            ("SETTLED_OUTSIDE", Some(outside.clone()))
        );
    }
    let (status, reason, _) = decided(&w, late).await;
    assert_eq!(
        (status.as_str(), reason.as_deref()),
        ("IGNORED", Some(REASON))
    );

    let key = Uuid::now_v7();
    settlement_payments::record(&w.eos, &hr, &meta(), draft.id, &transfer(key, "TRF-50"))
        .await
        .unwrap();
    changed(&w, &who, 15, absent()).await;
    changed(&w, &who, 16, value(DayStatus::Present, 0, 90)).await;
    let paid = read(&w, draft.id).await;
    assert!(warned(&paid, DIFFERENCES_OPEN));
    let open = paid.attendance_differences.unwrap();
    assert_eq!((open.count, open.without_amount), (2, 0));
    assert_eq!(open.to_take.halalas(), -DAY);
    assert_eq!(open.overtime_waiting_minutes, 90);
    assert_eq!(
        sums(&paid),
        sums(&without),
        "a paid settlement stays as it is"
    );
    let printed = settlements::document(&w.eos, &hr, draft.id).await.unwrap();
    assert!(warned(&printed.settlement, DIFFERENCES_OPEN));
}

/// Overtime that nobody answered has no amount; the answer gives it one and goes to the sheet with the confirmation.
#[tokio::test]
async fn overtime_that_waits_needs_an_answer() {
    let w = world().await;
    let [who] = leavers(&w, ["S951"]).await;
    let worked = changed(&w, &who, 10, value(DayStatus::Present, 0, 90)).await;
    let draft = draft_of(&w, &who).await;
    assert_eq!(states(&draft), [(State::OvertimeOpen, None)]);
    let one = of(&draft, worked);
    assert_eq!(
        (one.overtime_waiting_minutes, one.overtime_offered_minutes),
        (90, 90)
    );
    let shown = read(&w, draft.id).await;
    assert!(warned(&shown, DIFFERENCES_OPEN));
    let open = shown.attendance_differences.unwrap();
    assert_eq!((open.count, open.overtime_waiting_minutes), (1, 90));
    for (input, field, code) in [
        (take(None, None), "accepted_minutes", "REQUIRED"),
        (
            take(Some(91), Some(REASON)),
            "accepted_minutes",
            "INVALID_VALUE",
        ),
        (take(Some(60), None), "reason", "REQUIRED"),
    ] {
        let error = choose(&w, &w.hr, (&draft, worked), input)
            .await
            .unwrap_err();
        refused(&error, ErrorCode::ValidationFailed, field, code);
    }
    let answered = choose(&w, &w.hr, (&draft, worked), take(Some(60), Some(REASON)))
        .await
        .unwrap();
    assert_eq!(states(&answered), [(State::Taken, Some(HOUR))]);
    assert!(!warned(&read(&w, draft.id).await, DIFFERENCES_OPEN));
    let sent = submit(&w, draft.id).await.unwrap();
    let confirmed = decide(&w, &sent, Decision::Approve).await;
    assert_eq!(confirmed.status, SettlementStatus::Confirmed);
    let (status, reason, minutes) = decided(&w, worked).await;
    assert_eq!(status, "SETTLED_OUTSIDE");
    assert_eq!(reason.as_deref(), Some(REASON));
    assert_eq!(minutes, [60, 30, 0]);
}

/// A company that takes nothing back: the line is shown and not taken, and HR cannot take it. What is his is paid all the same.
#[tokio::test]
async fn what_is_not_taken_back_stays_out() {
    let w = world().await;
    company_sets(
        &w,
        &[(
            tenancy::settings::ATTENDANCE_DIFFERENCE_RECOVERY,
            json!("OFF"),
        )],
    )
    .await;
    let [who] = leavers(&w, ["S952"]).await;
    let gone = changed(&w, &who, 8, absent()).await;
    changed(&w, &who, 10, overtime(60)).await;
    let draft = draft_of(&w, &who).await;
    assert_eq!(
        states(&draft),
        [
            (State::NotTakenBack, Some(-DAY)),
            (State::Taken, Some(HOUR))
        ]
    );
    assert_eq!((sums(&draft).0, sums(&draft).1), (HOUR, 0));
    let error = choose(&w, &w.hr, (&draft, gone), take(None, Some(REASON)))
        .await
        .unwrap_err();
    refused(
        &error,
        ErrorCode::Conflict,
        "difference_id",
        "NOT_TAKEN_BACK",
    );
    assert!(!warned(&read(&w, draft.id).await, DIFFERENCES_OPEN));
    let sent = submit(&w, draft.id).await.unwrap();
    let confirmed = decide(&w, &sent, Decision::Approve).await;
    assert_eq!(confirmed.status, SettlementStatus::Confirmed);
    assert_eq!(decided(&w, gone).await.0, "PENDING");
}

/// Who may choose, about whose day, and when; and whoever chose does not approve (q0175-3).
#[tokio::test]
async fn who_chooses_about_which_day() {
    let w = world().await;
    let [who, other] = leavers(&w, ["S953", "S954"]).await;
    let gone = changed(&w, &who, 8, absent()).await;
    let of_other = changed(&w, &other, 8, absent()).await;
    let ignored = changed(&w, &who, 9, absent()).await;
    let draft = draft_of(&w, &who).await;
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    for role in [
        DefaultRole::HrOfficer,
        DefaultRole::Manager,
        DefaultRole::Employee,
    ] {
        let reader = member_with_role(migrator, app, w.tenant, role).await;
        let error = choose(&w, &reader, (&draft, gone), leave_out())
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden);
    }
    let error = choose(&w, &w.stranger, (&draft, gone), leave_out())
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let with_key = |facts_key: &str| SettlementDifferenceInput {
        facts_key: facts_key.to_owned(),
        ..leave_out()
    };
    let hr = caller(&w.hr);
    let key = of(&draft, gone).facts_key.clone();
    for (difference, key, kind) in [
        // The same day of somebody else.
        (of_other, key.as_str(), ErrorCode::NotFound),
        (Uuid::now_v7(), key.as_str(), ErrorCode::NotFound),
        (gone, "another day", ErrorCode::Conflict),
    ] {
        let place = (draft.id, difference);
        let error = differences::choose(&w.eos, &hr, &meta(), place, &with_key(key))
            .await
            .unwrap_err();
        assert_eq!(error.code, kind, "{error:?}");
    }
    // HR decided it on its sheet meanwhile.
    let mut tx = app.begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE time_sheet_differences SET status = 'IGNORED', reason = 'synthetic', decided_at = now(), \
         decided_by_membership_id = $2 WHERE id = $1",
    )
    .bind(ignored)
    .bind(w.hr.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let error = choose(&w, &w.hr, (&draft, ignored), leave_out())
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "difference_id", "NOT_HERE");

    let himself = member_with_role(migrator, app, w.tenant, DefaultRole::HrAdmin).await;
    super::settlement_by_hand::became_employee(&w, who.id, &himself).await;
    let error = choose(&w, &himself, (&draft, gone), leave_out())
        .await
        .unwrap_err();
    refused(
        &error,
        ErrorCode::ValidationFailed,
        "settlement_id",
        "OWN_SETTLEMENT",
    );

    let maker = member_with_role(migrator, app, w.tenant, DefaultRole::HrAdmin).await;
    let seen = choose(&w, &maker, (&draft, gone), leave_out())
        .await
        .unwrap();
    let sent = submit(&w, draft.id).await.unwrap();
    let error = choose(&w, &w.hr, (&seen, gone), take(None, None))
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "status", "NOT_DRAFT");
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

/// A day that changes: after the choice about it nothing is sent before he chooses again; between the sending and the approval it sends the
/// settlement back; and what takes more than the draft showed is not sent unseen.
#[tokio::test]
async fn a_day_that_changes_is_seen_before_it_is_settled() {
    let w = world().await;
    let [who] = leavers(&w, ["S955"]).await;
    let gone = changed(&w, &who, 8, absent()).await;
    let draft = draft_of(&w, &who).await;
    choose(&w, &w.hr, (&draft, gone), leave_out())
        .await
        .unwrap();
    changed_again(&w, gone, overtime(60)).await;
    let error = submit(&w, draft.id).await.unwrap_err();
    refused(
        &error,
        ErrorCode::Conflict,
        "attendance_lines",
        CHOICE_OUTDATED,
    );
    let again = recalculated(&w, draft.id).await;
    assert_eq!(states(&again), [(State::Changed, Some(HOUR))]);
    assert!(warned(&again, CHOICE_OUTDATED));
    assert_eq!((sums(&again).0, sums(&again).1), (0, 0));
    let taken = choose(&w, &w.hr, (&again, gone), take(None, None))
        .await
        .unwrap();
    assert_eq!(states(&taken), [(State::Taken, Some(HOUR))]);
    assert!(!warned(&taken, CHOICE_OUTDATED));

    let sent = submit(&w, draft.id).await.unwrap();
    assert_eq!(held(&w, draft.id).await, (1, 1));
    changed_again(&w, gone, absent()).await;
    let back = decide(&w, &sent, Decision::Approve).await;
    assert_eq!(back.status, SettlementStatus::Draft);
    assert!(warned(&back, DIFFERENCES_CHANGED));
    assert_eq!(held(&w, draft.id).await.1, 0, "the run may have it again");
    assert_eq!(decided(&w, gone).await.0, "PENDING");
    let error = submit(&w, draft.id).await.unwrap_err();
    refused(
        &error,
        ErrorCode::Conflict,
        "attendance_lines",
        differences::LINES_CHANGED,
    );
    let seen = recalculated(&w, draft.id).await;
    assert_eq!(states(&seen), [(State::Taken, Some(-DAY))]);
    assert!(!warned(&seen, DIFFERENCES_CHANGED));
    let sent = submit(&w, draft.id).await.unwrap();
    let confirmed = decide(&w, &sent, Decision::Approve).await;
    assert_eq!(confirmed.status, SettlementStatus::Confirmed);
}

/// Sent, it holds them; sent back, it does not and keeps what was chosen; cancelled, the next settlement begins anew.
#[tokio::test]
async fn a_settlement_sent_back_or_cancelled_gives_them_back() {
    let w = world().await;
    let hr = caller(&w.hr);
    let [who] = leavers(&w, ["S956"]).await;
    let gone = changed(&w, &who, 8, absent()).await;
    changed(&w, &who, 9, absent()).await;
    let draft = draft_of(&w, &who).await;
    choose(&w, &w.hr, (&draft, gone), leave_out())
        .await
        .unwrap();
    let sent = submit(&w, draft.id).await.unwrap();
    assert_eq!(held(&w, draft.id).await, (2, 2));
    let back = decide(&w, &sent, Decision::Reject).await;
    assert_eq!(back.status, SettlementStatus::Draft);
    assert_eq!(held(&w, draft.id).await, (2, 0));
    assert_eq!(
        of(&recalculated(&w, draft.id).await, gone).state,
        State::LeftOut
    );

    settlements::cancel(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    assert_eq!(held(&w, draft.id).await, (0, 0));
    let cancelled = read(&w, draft.id).await;
    assert!(warned(&cancelled, DIFFERENCES_OPEN), "nobody settles them");
    let next = draft_of(&w, &who).await;
    let both = [(State::Taken, Some(-DAY)); 2];
    assert_eq!(states(&next), both);
    assert!(
        next.attendance_lines
            .iter()
            .all(|line| line.choice.is_none())
    );
}

/// One day is taken by a run or by the settlement (q0175-2). While the run is being locked on another connection nothing is sent; once it is
/// locked the day is the run's. And a run that names a day of a sent settlement is not locked until the settlement gives it back.
#[tokio::test]
async fn a_run_and_a_settlement_never_take_one_day_both() {
    let w = world().await;
    let [who] = leavers(&w, ["S957"]).await;
    let gone = changed(&w, &who, 8, absent()).await;
    let kept = changed(&w, &who, 9, absent()).await;
    let draft = draft_of(&w, &who).await;
    assert_eq!(states(&draft).len(), 2);
    let december = open_run(&w, "2026-12-01").await;
    payslip(&w, december, (who.id, "S957"), settles(gone)).await;
    move_run(&w, december, &["CALCULATED", "REVIEWED", "APPROVED"])
        .await
        .unwrap();
    let mut locking = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE payroll_runs SET status = 'LOCKED', locked_at = now() WHERE id = $1")
        .bind(december)
        .execute(&mut *locking)
        .await
        .unwrap();
    let error = submit(&w, draft.id).await.unwrap_err();
    refused(&error, ErrorCode::Conflict, "month", "PAYROLL_BUSY");
    locking.commit().await.unwrap();

    let sent = submit(&w, draft.id).await.unwrap();
    let lines: Vec<_> = sent.attendance_lines.iter().collect();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].difference_id, kept);
    assert_eq!(held(&w, draft.id).await, (1, 1));
    assert_eq!(sums(&sent).1, DAY);

    let january = open_run(&w, "2027-01-01").await;
    payslip(&w, january, (who.id, "S957"), settles(kept)).await;
    move_run(&w, january, &["CALCULATED", "REVIEWED", "APPROVED"])
        .await
        .unwrap();
    let error = move_run(&w, january, &["LOCKED"]).await.unwrap_err();
    let code = error.as_database_error().and_then(|error| error.code());
    assert_eq!(code.as_deref(), Some("23514"));
    decide(&w, &sent, Decision::Reject).await;
    move_run(&w, january, &["LOCKED"]).await.unwrap();
    assert!(recalculated(&w, draft.id).await.attendance_lines.is_empty());
}

/// A month that was not paid from its sheet: the day has no price, is a warning and can be left out with a reason.
#[tokio::test]
async fn a_day_without_a_price_stays_a_warning() {
    let w = world().await;
    let worker = employee(&w, "S958", "INDEFINITE").await;
    let [who] = leavers(&w, ["S959"]).await;
    let unpriced = Leaver {
        id: worker,
        version: who.version,
    };
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE employees SET end_date = DATE '2026-11-30', status = 'INACTIVE' WHERE id = $1",
    )
    .bind(worker)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    // His payslip says nothing of a sheet.
    let december = open_run(&w, "2026-12-01").await;
    payslip(&w, december, (worker, "S958"), json!({})).await;
    move_run(
        &w,
        december,
        &["CALCULATED", "REVIEWED", "APPROVED", "LOCKED"],
    )
    .await
    .unwrap();
    let gone = changed(&w, &unpriced, 8, absent()).await;
    let draft = draft_of(&w, &unpriced).await;
    assert_eq!(states(&draft), [(State::NotPriced, None)]);
    let shown = read(&w, draft.id).await;
    assert!(warned(&shown, DIFFERENCES_OPEN));
    let open = shown.attendance_differences.unwrap();
    assert_eq!((open.count, open.without_amount), (1, 1));
    choose(&w, &w.hr, (&draft, gone), leave_out())
        .await
        .unwrap();
    assert!(!warned(&read(&w, draft.id).await, DIFFERENCES_OPEN));
}

async fn company_sets(w: &World, settings: &[(&str, Value)]) {
    let changes: Vec<_> = settings
        .iter()
        .map(|(key, value)| tenancy::settings::SettingChange {
            key: (*key).to_owned(),
            value: Some(value.clone()),
        })
        .collect();
    tenancy::settings::update_settings(w.db.app_user(), &caller(&w.owner), &meta(), &changes)
        .await
        .unwrap();
}

/// q1142-3: twenty late minutes of each of two days are inside the allowance of the month, both together are not. A company that takes nothing
/// back does not take what they cost together either.
#[tokio::test]
async fn days_that_cost_something_only_together_are_not_taken_back() {
    use tenancy::settings::{
        ATTENDANCE_DIFFERENCE_RECOVERY, LATE_ALLOWANCE_MINUTES, LATE_DEDUCTION,
    };
    let w = world().await;
    let late = || {
        let mut late = overtime(0);
        late["late_minutes"] = json!(20);
        late
    };
    company_sets(
        &w,
        &[
            (LATE_DEDUCTION, json!("MINUTE_RATE")),
            (LATE_ALLOWANCE_MINUTES, json!(30)),
        ],
    )
    .await;
    let [who] = leavers(&w, ["S960"]).await;
    changed(&w, &who, 8, late()).await;
    changed(&w, &who, 9, late()).await;
    let draft = draft_of(&w, &who).await;
    let (pay, taken, _) = sums(&draft);
    assert!(pay == 0 && taken > 0, "taken back: {taken}");
    company_sets(&w, &[(ATTENDANCE_DIFFERENCE_RECOVERY, json!("OFF"))]).await;
    let again = recalculated(&w, draft.id).await;
    assert_eq!(
        states(&again),
        [(State::Taken, Some(0)), (State::NotTakenBack, Some(-taken))]
    );
    assert_eq!((sums(&again).0, sums(&again).1), (0, 0));
}

/// q1142-1: a day that was settled and changes again is measured against what was settled, also beside a day that HR had added to a salary
/// before that.
#[tokio::test]
async fn a_day_that_changes_twice_is_measured_against_what_was_settled() {
    let w = world().await;
    let [who] = leavers(&w, ["S961"]).await;
    let added = changed(&w, &who, 8, absent()).await;
    let settled = changed(&w, &who, 10, overtime(60)).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let december: Uuid = sqlx::query_scalar(
        "INSERT INTO time_sheets (tenant_id, legal_entity_id, month) VALUES ($1, $2, DATE '2026-12-01') RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    for (id, status, sheet, reason, ago) in [
        (added, "ADDED", Some(december), None, 2),
        (settled, "SETTLED_OUTSIDE", None, Some("synthetic"), 1),
    ] {
        sqlx::query(
            "UPDATE time_sheet_differences SET status = $2, settled_sheet_id = $3, reason = $4, decided_by_membership_id = $5, \
             decided_at = now() - make_interval(hours => $6) WHERE id = $1",
        )
        .bind(id)
        .bind(status)
        .bind(sheet)
        .bind(reason)
        .bind(w.hr.membership_id)
        .bind(ago)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    changed(&w, &who, 10, absent()).await;
    let draft = draft_of(&w, &who).await;
    assert_eq!(
        states(&draft),
        [
            (State::Taken, Some(-DAY)),
            (State::Taken, Some(-DAY - HOUR))
        ]
    );
}

/// q1142-2: HR answered the overtime, and then the day changed so that none waits. The sheet gets the day as it is.
#[tokio::test]
async fn an_answer_about_overtime_that_is_gone_is_not_written() {
    let w = world().await;
    let [who] = leavers(&w, ["S962"]).await;
    let worked = changed(&w, &who, 10, value(DayStatus::Present, 0, 90)).await;
    let draft = draft_of(&w, &who).await;
    choose(&w, &w.hr, (&draft, worked), take(Some(60), Some(REASON)))
        .await
        .unwrap();
    changed_again(&w, worked, overtime(60)).await;
    let again = recalculated(&w, draft.id).await;
    assert_eq!(states(&again), [(State::Taken, Some(HOUR))]);
    let sent = submit(&w, draft.id).await.unwrap();
    let confirmed = decide(&w, &sent, Decision::Approve).await;
    assert_eq!(confirmed.status, SettlementStatus::Confirmed);
    assert_eq!(decided(&w, worked).await.2, [60, 0, 0]);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let audited: Value = sqlx::query_scalar(
        "SELECT after_data FROM audit_events WHERE entity_type = 'time_sheet_difference' AND entity_id = $1",
    )
    .bind(worked)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(audited["accepted_minutes"], Value::Null);
}

/// T-0294: an unpaid leave that no salary of his took stands in a field of its own, beside the attendance differences. It stops nothing, and
/// the settlement takes nothing by itself.
#[tokio::test]
async fn a_late_unpaid_leave_is_named_beside_the_differences() {
    let w = world().await;
    let id = employee(&w, "S960", "INDEFINITE").await;
    let run = open_run(&w, "2026-11-01").await;
    // Paid without a sheet.
    payslip(&w, run, (id, "S960"), Value::Null).await;
    move_run(&w, run, &["CALCULATED", "REVIEWED", "APPROVED", "LOCKED"])
        .await
        .unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    leave::ensure_setup(&mut tx).await.unwrap();
    sqlx::query(
        "UPDATE employees SET end_date = DATE '2026-11-30', status = 'INACTIVE' WHERE id = $1",
    )
    .bind(id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let who = Leaver {
        id,
        version: Uuid::nil(),
    };
    let draft = draft_of(&w, &who).await;
    let before = read(&w, draft.id).await;
    assert!(!warned(&before, LATE_UNPAID_LEAVE) && before.late_unpaid_leave.is_none());

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let stored = sqlx::query(
        "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
         days, pay_breakdown, status, decided_at) \
         SELECT $1, $2, id, code, DATE '2026-11-29', DATE '2026-11-30', 2, '[]', 'APPROVED', now() \
         FROM leave_types WHERE tenant_id = $1 AND code = 'unpaid' ORDER BY effective_from DESC LIMIT 1",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(id)
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(stored.rows_affected(), 1);
    tx.commit().await.unwrap();

    let named = read(&w, draft.id).await;
    assert!(warned(&named, LATE_UNPAID_LEAVE) && !warned(&named, DIFFERENCES_OPEN));
    assert_eq!(named.attendance_differences, None);
    let sum = named.late_unpaid_leave.unwrap();
    // This payslip keeps no wage, so the payslip is counted and has no amount.
    assert_eq!((sum.count, sum.without_amount), (1, 1));
    assert_eq!(named.net_amount, before.net_amount);
    submit(&w, draft.id).await.unwrap();
    w.db.drop_database().await;
}

/// HR added them to the salary of December, `hours` ago.
async fn added(w: &World, difference: Uuid, hours: i32) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let t = *w.tenant.tenant_id.as_uuid();
    let december = "SELECT id FROM time_sheets WHERE tenant_id = $1 AND legal_entity_id = $2 AND month = DATE '2026-12-01' \
                    AND pay_group_id IS NULL";
    let found: Option<Uuid> = sqlx::query_scalar(december)
        .bind(t)
        .bind(w.entity)
        .fetch_optional(&mut *tx)
        .await
        .unwrap();
    let sheet: Uuid = match found {
        Some(sheet) => sheet,
        None => sqlx::query_scalar(
            "INSERT INTO time_sheets (tenant_id, legal_entity_id, month) VALUES ($1, $2, DATE '2026-12-01') RETURNING id",
        )
        .bind(t)
        .bind(w.entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap(),
    };
    sqlx::query(
        "UPDATE time_sheet_differences SET status = 'ADDED', settled_sheet_id = $2, decided_by_membership_id = $3, \
         decided_at = now() - make_interval(hours => $4) WHERE id = $1",
    )
    .bind(difference)
    .bind(sheet)
    .bind(w.hr.membership_id)
    .bind(hours)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn confirm(w: &World, draft: &Settlement) -> Settlement {
    let sent = submit(w, draft.id).await.unwrap();
    let confirmed = decide(w, &sent, Decision::Approve).await;
    assert_eq!(confirmed.status, SettlementStatus::Confirmed);
    confirmed
}

/// (count, to pay, to take) of what is open beside the settlement.
async fn open_beside(w: &World, settlement: Uuid) -> (i64, i64, i64) {
    let open = read(w, settlement).await.attendance_differences.unwrap();
    (open.count, open.to_pay.halalas(), open.to_take.halalas())
}

/// (day, state, amount) of his open differences, as the page of payroll lists them.
async fn listed(w: &World, who: &Leaver) -> Vec<(CivilDate, OpenDifferenceState, Option<i64>)> {
    let clock = FakeClock::new(Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap());
    let payroll = payroll::Payroll::new(
        w.db.app_user().clone(),
        Arc::new(clock),
        Arc::new(leave::calendar::LeaveCalendar),
        None,
    )
    .with_leavers(Arc::new(eos::leavers::KnownLeavers));
    let filter = OpenDifferenceFilter {
        employee_id: Some(who.id),
        ..OpenDifferenceFilter::default()
    };
    let page = kernel::PageRequest::new(None, None).unwrap();
    let found = open_differences::list(&payroll, &caller(&w.hr), &filter, &page)
        .await
        .unwrap();
    let items = found.items.iter();
    items
        .map(|one| {
            let amount = one.amount.map(Money::halalas);
            (one.work_date, one.state, amount)
        })
        .collect()
}

/// q1142-8: HR added an absence to a salary that never took it, leaves it out of the settlement, and the day is put right. Nothing was
/// taken, so nothing is given back: in the same settlement, and after one that is confirmed.
#[tokio::test]
async fn a_day_that_was_left_out_is_not_given_back() {
    let w = world().await;
    let [who, later] = leavers(&w, ["S963", "S964"]).await;
    let gone = changed(&w, &who, 8, absent()).await;
    added(&w, gone, 2).await;
    changed(&w, &who, 8, overtime(0)).await;
    let draft = draft_of(&w, &who).await;
    // Taken and given back.
    let both = [(State::Taken, Some(-DAY)), (State::Taken, Some(DAY))];
    assert_eq!(states(&draft), both);
    assert_eq!((sums(&draft).0, sums(&draft).1), (DAY, DAY));
    let without = choose(&w, &w.hr, (&draft, gone), leave_out())
        .await
        .unwrap();
    assert_eq!(
        states(&without),
        [(State::LeftOut, Some(-DAY)), (State::Taken, Some(0))]
    );
    assert_eq!((sums(&without).0, sums(&without).1), (0, 0));
    let confirmed = confirm(&w, &draft).await;
    assert_eq!(states(&confirmed), states(&without));

    let gone = changed(&w, &later, 8, absent()).await;
    added(&w, gone, 2).await;
    let draft = draft_of(&w, &later).await;
    choose(&w, &w.hr, (&draft, gone), leave_out())
        .await
        .unwrap();
    confirm(&w, &draft).await;
    assert_eq!(decided(&w, gone).await.0, "SETTLED_OUTSIDE");
    changed(&w, &later, 8, overtime(60)).await;
    assert_eq!(open_beside(&w, draft.id).await, (1, HOUR, 0));
    assert_eq!(
        listed(&w, &later).await,
        [(day(2026, 11, 8), OpenDifferenceState::Undecided, Some(HOUR))]
    );
}

/// q1142-8, the other way: the company takes nothing back any more. q1144-9: what was added and is in no confirmed settlement says so.
#[tokio::test]
async fn a_day_that_was_not_taken_back_is_not_given_back() {
    let w = world().await;
    company_sets(
        &w,
        &[(
            tenancy::settings::ATTENDANCE_DIFFERENCE_RECOVERY,
            json!("OFF"),
        )],
    )
    .await;
    let [who, later] = leavers(&w, ["S965", "S966"]).await;
    let gone = changed(&w, &who, 8, absent()).await;
    added(&w, gone, 2).await;
    changed(&w, &who, 8, overtime(0)).await;
    // Put right by a second answer of HR to the same salary.
    let absent_again = changed(&w, &who, 9, absent()).await;
    added(&w, absent_again, 2).await;
    let right = changed(&w, &who, 9, overtime(0)).await;
    added(&w, right, 1).await;
    let draft = draft_of(&w, &who).await;
    let never = [(State::NotTakenBack, Some(-DAY)), (State::Taken, Some(0))];
    assert_eq!(states(&draft), [never, never].concat());
    assert_eq!((sums(&draft).0, sums(&draft).1), (0, 0));
    confirm(&w, &draft).await;

    let gone = changed(&w, &later, 8, absent()).await;
    added(&w, gone, 2).await;
    let on_the_8th = day(2026, 11, 8);
    let waits = [(on_the_8th, OpenDifferenceState::FinalSettlement, Some(-DAY))];
    assert_eq!(listed(&w, &later).await, waits);
    let draft = draft_of(&w, &later).await;
    confirm(&w, &draft).await;
    changed(&w, &later, 8, overtime(0)).await;
    assert_eq!(open_beside(&w, draft.id).await, (1, 0, 0));
    // Two of one day stand in the order of their ids.
    let mut both = listed(&w, &later).await;
    both.sort_by_key(|one| one.2);
    assert_eq!(
        both,
        [
            (on_the_8th, OpenDifferenceState::AfterSettlement, Some(-DAY)),
            (on_the_8th, OpenDifferenceState::Undecided, Some(0)),
        ]
    );
}

/// s8c-1: a locked run took the absence before he left, so after the settlement the day that is put right is given back, on both pages.
#[tokio::test]
async fn a_day_that_a_run_took_is_given_back_after_the_settlement() {
    let w = world().await;
    let [who] = leavers(&w, ["S970"]).await;
    let gone = changed(&w, &who, 8, absent()).await;
    added(&w, gone, 2).await;
    let december = open_run(&w, "2026-12-01").await;
    payslip(&w, december, (who.id, "S970"), settles(gone)).await;
    let states = ["CALCULATED", "REVIEWED", "APPROVED", "LOCKED"];
    move_run(&w, december, &states).await.unwrap();
    let draft = draft_of(&w, &who).await;
    assert!(draft.attendance_lines.is_empty());
    confirm(&w, &draft).await;
    changed(&w, &who, 8, overtime(0)).await;
    assert_eq!(open_beside(&w, draft.id).await, (1, DAY, 0));
    assert_eq!(
        listed(&w, &who).await,
        [(day(2026, 11, 8), OpenDifferenceState::Undecided, Some(DAY))]
    );
}

/// An APPROVED trip of `amount`, or one that still waits, carried by `run`.
async fn trip(w: &World, who: &Leaver, amount: Option<i64>, run: Option<Uuid>) {
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let city = Uuid::now_v7().to_string();
    sqlx::query(
        "WITH c AS (INSERT INTO payroll_trip_cities (tenant_id, name, name_key) VALUES ($1, $5, $5) RETURNING id) \
         INSERT INTO payroll_trips (tenant_id, employee_id, city_id, first_day, last_day, purpose, accommodation, transport, food, \
           requested_by_membership_id, status, decided_at, terms, amount, pay_run_id, pay_way) \
         SELECT $1, $2, c.id, DATE '2026-11-02', DATE '2026-11-03', 'synthetic', true, true, true, $3, \
           CASE WHEN $4::bigint IS NULL THEN 'PENDING' ELSE 'APPROVED' END, CASE WHEN $4::bigint IS NOT NULL THEN now() END, \
           CASE WHEN $4::bigint IS NOT NULL THEN '{}'::jsonb END, $4::bigint, $6::uuid, CASE WHEN $6::uuid IS NOT NULL THEN 'IN_RUN' END \
         FROM c",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(who.id)
    .bind(w.hr.membership_id)
    .bind(amount)
    .bind(city)
    .bind(run)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// An APPROVED ticket request of that year, carried by `run` or by none.
async fn ticket(w: &World, who: &Leaver, (year, amount): (i32, i64), run: Option<Uuid>) {
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO payroll_ticket_requests (tenant_id, employee_id, year, family_members, requested_by_membership_id, status, \
           decided_at, terms, amount, pay_run_id, pay_way) \
         VALUES ($1, $2, $3, 0, $4, 'APPROVED', now(), '{}'::jsonb, $5, $6::uuid, CASE WHEN $6::uuid IS NOT NULL THEN 'IN_RUN' END)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(who.id)
    .bind(year)
    .bind(w.hr.membership_id)
    .bind(amount)
    .bind(run)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// (how many trips nobody pays, their sum, both warnings) of the settlement and of its document.
async fn trips_of(w: &World, id: Uuid) -> (Option<(i64, i64)>, bool, bool) {
    let said = |s: &Settlement| {
        let unpaid = s.unpaid_trips.as_ref();
        (
            unpaid.map(|unpaid| (unpaid.count, unpaid.amount.halalas())),
            warned(s, TRIPS_UNPAID),
            warned(s, TRIP_BY_HAND),
        )
    };
    let hr = caller(&w.hr);
    let printed = settlements::document(&w.eos, &hr, id).await.unwrap();
    let found = said(&read(w, id).await);
    assert_eq!(said(&printed.settlement), found);
    found
}

async fn types(w: &World, settlement: Uuid, item: &str, amount: i64) {
    let input = SettlementEntryInput {
        kind: EntryKind::Addition,
        code: item.to_owned(),
        amount: Money::from_halalas(amount),
        note: None,
        payment_way: None,
        idempotency_key: Uuid::now_v7(),
    };
    amounts::add_entry(&w.eos, &caller(&w.hr), &meta(), settlement, &input)
        .await
        .unwrap();
}

async fn types_a_trip(w: &World, settlement: Uuid, amount: i64) {
    types(w, settlement, payroll::trip_pay::BUSINESS_TRIP, amount).await;
}

/// Up to which day a settlement of his pays his trips by hand, as payroll asks it (q1150-1).
async fn settled_by_hand(w: &World, who: &Leaver) -> Option<CivilDate> {
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    let code = payroll::trip_pay::BUSINESS_TRIP;
    let found = eos::leavers::KnownLeavers
        .settled_by_hand(&mut tx, &[who.id], code)
        .await
        .unwrap();
    found.get(&who.id).map(|day| CivilDate::from_naive(*day))
}

/// q1128-3: approved trips that no run pays any more are named with their sum, and change no amount. The item typed by hand
/// is for them: the warning stays while it is another sum, and no run takes them (q1150-1). One that a run carries is not among them, but whoever
/// types the item meanwhile is warned, also once that run is locked.
#[tokio::test]
async fn approved_trips_that_no_run_pays_are_named() {
    let w = world().await;
    let [who, carried, paid] = leavers(&w, ["S967", "S968", "S969"]).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let november: Uuid =
        sqlx::query_scalar("SELECT id FROM payroll_runs WHERE period_start = DATE '2026-11-01'")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    tx.commit().await.unwrap();
    let draft = draft_of(&w, &who).await;
    assert_eq!(trips_of(&w, draft.id).await, (None, false, false));
    for amount in [Some(30_000), Some(5_000), Some(0), None] {
        trip(&w, &who, amount, None).await;
    }
    trip(&w, &who, Some(70_000), Some(november)).await;
    let unpaid = Some((2, 35_000));
    assert_eq!(trips_of(&w, draft.id).await, (unpaid, true, false));
    let again = recalculated(&w, draft.id).await;
    assert_eq!(again.net_amount, draft.net_amount);
    // Only a settlement that is read says them, not the answer of a change.
    let named = read(&w, draft.id).await.unpaid_trips.unwrap();
    assert_eq!(named.by_hand, Money::from_halalas(0));
    for one in &named.trips {
        assert_eq!(
            (one.first_day, one.last_day),
            (day(2026, 11, 2), day(2026, 11, 3))
        );
    }
    assert_eq!(named.trips.len(), 2);
    assert_eq!(settled_by_hand(&w, &who).await, None);
    types_a_trip(&w, draft.id, 20_000).await;
    assert_eq!(trips_of(&w, draft.id).await, (unpaid, true, false));
    assert_eq!(
        settled_by_hand(&w, &who).await,
        Some(draft.last_working_day)
    );
    types_a_trip(&w, draft.id, 15_000).await;
    assert_eq!(trips_of(&w, draft.id).await, (unpaid, false, false));
    confirm(&w, &draft).await;
    assert_eq!(trips_of(&w, draft.id).await, (unpaid, false, false));
    assert_eq!(
        settled_by_hand(&w, &who).await,
        Some(draft.last_working_day)
    );

    let december = open_run(&w, "2026-12-01").await;
    trip(&w, &carried, Some(30_000), Some(december)).await;
    let draft = draft_of(&w, &carried).await;
    assert_eq!(trips_of(&w, draft.id).await, (None, false, false));
    types_a_trip(&w, draft.id, 20_000).await;
    assert_eq!(trips_of(&w, draft.id).await, (None, false, true));
    move_run(
        &w,
        december,
        &["CALCULATED", "REVIEWED", "APPROVED", "LOCKED"],
    )
    .await
    .unwrap();
    assert_eq!(trips_of(&w, draft.id).await, (None, false, true));
    settlements::cancel(&w.eos, &caller(&w.hr), &meta(), draft.id)
        .await
        .unwrap();
    assert_eq!(settled_by_hand(&w, &carried).await, None);
    assert_eq!(trips_of(&w, draft.id).await, (None, false, false));

    trip(&w, &paid, Some(30_000), Some(november)).await;
    let draft = draft_of(&w, &paid).await;
    types_a_trip(&w, draft.id, 20_000).await;
    assert_eq!(
        trips_of(&w, draft.id).await,
        (None, false, true),
        "a locked run may have paid it"
    );
    assert!(settled_by_hand(&w, &paid).await.is_some());
    let typed = read(&w, draft.id).await.entries.pop().unwrap();
    let key = (draft.id, typed.id);
    amounts::delete_entry(&w.eos, &caller(&w.hr), &meta(), key, typed.version)
        .await
        .unwrap();
    assert_eq!(settled_by_hand(&w, &paid).await, None);

    // More by hand than the trip that waits: it may be meant for something else.
    trip(&w, &paid, Some(30_000), None).await;
    types_a_trip(&w, draft.id, 50_000).await;
    assert_eq!(
        trips_of(&w, draft.id).await,
        (Some((1, 30_000)), true, true)
    );
}

/// q1151-3: the same for flight tickets, and neither kind speaks for the other.
#[tokio::test]
async fn approved_tickets_that_no_run_pays_are_named() {
    let w = world().await;
    let [who, carried] = leavers(&w, ["S971", "S972"]).await;
    let tickets_of = async |id: Uuid| {
        let hr = caller(&w.hr);
        let printed = settlements::document(&w.eos, &hr, id).await.unwrap();
        let s = read(&w, id).await;
        assert_eq!(printed.settlement.unpaid_tickets, s.unpaid_tickets);
        (
            s.unpaid_tickets.as_ref().map(|one| {
                let years: Vec<i32> = one.tickets.iter().map(|ticket| ticket.year).collect();
                let sums = (one.amount.halalas(), one.by_hand.halalas());
                (one.count, sums, years)
            }),
            warned(&s, TICKETS_UNPAID),
            warned(&s, TICKET_BY_HAND),
        )
    };
    let item = payroll::trip_pay::FLIGHT_TICKET;
    let draft = draft_of(&w, &who).await;
    assert_eq!(tickets_of(draft.id).await, (None, false, false));
    ticket(&w, &who, (2026, 60_000), None).await;
    ticket(&w, &who, (2025, 90_000), None).await;
    let named = |by_hand| Some((2, (150_000, by_hand), vec![2025, 2026]));
    types_a_trip(&w, draft.id, 150_000).await;
    assert_eq!(tickets_of(draft.id).await, (named(0), true, false));
    assert_eq!(
        trips_of(&w, draft.id).await,
        (None, false, true),
        "the trip item is more than his trips"
    );
    types(&w, draft.id, item, 90_000).await;
    assert_eq!(tickets_of(draft.id).await, (named(90_000), true, false));
    types(&w, draft.id, item, 60_000).await;
    assert_eq!(tickets_of(draft.id).await, (named(150_000), false, false));
    let first = draft.id;

    let december = open_run(&w, "2026-12-01").await;
    ticket(&w, &carried, (2026, 90_000), Some(december)).await;
    let draft = draft_of(&w, &carried).await;
    assert_eq!(tickets_of(draft.id).await, (None, false, false));
    types(&w, draft.id, item, 90_000).await;
    assert_eq!(tickets_of(draft.id).await, (None, false, true));

    // More by hand than the tickets that wait.
    types(&w, first, item, 1).await;
    assert_eq!(tickets_of(first).await, (named(150_001), true, true));
}

const TRIP: SettlementRequestKind = SettlementRequestKind::BusinessTrip;
const TICKET: SettlementRequestKind = SettlementRequestKind::FlightTicket;

async fn takes(
    w: &World,
    settlement: Uuid,
    wanted: &[(SettlementRequestKind, Uuid)],
) -> Result<Settlement, AppError> {
    let input = SettlementRequestsInput {
        requests: wanted
            .iter()
            .map(|(kind, request_id)| SettlementRequestInput {
                kind: *kind,
                request_id: *request_id,
            })
            .collect(),
    };
    requests::add(&w.eos, &caller(&w.hr), &meta(), settlement, &input).await
}

/// The ids of his trips or ticket requests, by their amount; what has none yet is first.
async fn ids_of(w: &World, table: &str, who: &Leaver) -> Vec<Uuid> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    // Audited: a table name written in this file.
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT id FROM {table} WHERE employee_id = $1 ORDER BY amount NULLS FIRST"
    )))
    .bind(who.id)
    .fetch_all(&mut *tx)
    .await
    .unwrap()
}

/// Which of `ids` a settlement pays, as payroll asks it.
async fn paid_there(w: &World, ids: &[Uuid]) -> usize {
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    let code = payroll::trip_pay::BUSINESS_TRIP;
    eos::leavers::KnownLeavers
        .requests_in_settlement(&mut tx, code, ids)
        .await
        .unwrap()
        .len()
}

/// q1150-3: each approved trip and ticket request is an addition of its own with its amount, once. It is named no more, no run takes it, and
/// it is free again when the addition is deleted or the settlement is cancelled.
#[tokio::test]
async fn approved_requests_are_taken_into_the_settlement_once() {
    let w = world().await;
    let hr = caller(&w.hr);
    let [who] = leavers(&w, ["S973"]).await;
    for amount in [5_000, 30_000] {
        trip(&w, &who, Some(amount), None).await;
    }
    ticket(&w, &who, (2026, 60_000), None).await;
    let trips = ids_of(&w, "payroll_trips", &who).await;
    let tickets = ids_of(&w, "payroll_ticket_requests", &who).await;
    let draft = draft_of(&w, &who).await;
    assert_eq!(
        trips_of(&w, draft.id).await,
        (Some((2, 35_000)), true, false)
    );

    takes(&w, draft.id, &[(TRIP, trips[0])]).await.unwrap();
    assert_eq!(
        trips_of(&w, draft.id).await,
        (Some((1, 30_000)), true, false)
    );
    let all = [(TRIP, trips[0]), (TRIP, trips[1]), (TICKET, tickets[0])];
    for _ in 0..2 {
        let after = takes(&w, draft.id, &all).await.unwrap();
        assert_eq!(after.entries.len(), 3);
        // Both items are paid outside until the company states something else.
        assert_eq!(after.additions_outside_total, Money::from_halalas(95_000));
        assert_eq!(after.net_amount, draft.net_amount);
    }
    let now = read(&w, draft.id).await;
    assert!(now.unpaid_trips.is_none() && now.unpaid_tickets.is_none());
    assert!(!warned(&now, TRIPS_UNPAID) && !warned(&now, TRIP_BY_HAND));
    assert_eq!(paid_there(&w, &trips).await, 2);
    assert_eq!(settled_by_hand(&w, &who).await, None, "it was not typed");

    // The amount is the approved one; the way is for HR to say.
    let one = now
        .entries
        .iter()
        .find(|entry| {
            entry
                .request
                .as_ref()
                .is_some_and(|r| r.request_id == trips[1])
        })
        .unwrap();
    assert_eq!(one.request.as_ref().unwrap().first_day, day(2026, 11, 2));
    let key = (draft.id, one.id);
    let change = |amount| SettlementEntryUpdate {
        amount: Money::from_halalas(amount),
        note: Some("synthetic".to_owned()),
        payment_way: Some(EntryPaymentWay::InRun),
        expected_version: 1,
    };
    let error = amounts::change_entry(&w.eos, &hr, &meta(), key, &change(30_001))
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "amount", "FROM_REQUEST");
    let inside = amounts::change_entry(&w.eos, &hr, &meta(), key, &change(30_000))
        .await
        .unwrap();
    assert_eq!(
        inside.net_amount.halalas() - draft.net_amount.halalas(),
        30_000
    );
    let without = amounts::delete_entry(&w.eos, &hr, &meta(), key, 2)
        .await
        .unwrap();
    assert_eq!(without.net_amount, draft.net_amount);
    assert_eq!(
        trips_of(&w, draft.id).await,
        (Some((1, 30_000)), true, false)
    );
    assert_eq!(paid_there(&w, &trips).await, 1);

    settlements::cancel(&w.eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    assert_eq!(paid_there(&w, &trips).await, 0);
    let next = draft_of(&w, &who).await;
    takes(&w, next.id, &all).await.unwrap();
    confirm(&w, &next).await;
    assert_eq!(paid_there(&w, &trips).await, 2);
    let error = takes(&w, next.id, &all).await.unwrap_err();
    refused(&error, ErrorCode::Conflict, "status", "NOT_DRAFT");
}

/// What is not his, not approved, without an amount, of a later time or may be paid by a run is refused, and nothing of the same call is
/// stored. A run that was never locked lets the trip go and asks for a new calculation.
#[tokio::test]
async fn a_settlement_takes_only_what_nobody_else_may_pay() {
    let w = world().await;
    let [who, other] = leavers(&w, ["S974", "S975"]).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let november: Uuid =
        sqlx::query_scalar("SELECT id FROM payroll_runs WHERE period_start = DATE '2026-11-01'")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    drop(tx);
    let december = open_run(&w, "2026-12-01").await;
    trip(&w, &who, None, None).await;
    trip(&w, &who, Some(0), None).await;
    trip(&w, &who, Some(1_000), None).await;
    trip(&w, &who, Some(2_000), Some(november)).await;
    trip(&w, &who, Some(3_000), Some(december)).await;
    trip(&w, &other, Some(4_000), None).await;
    let mine = ids_of(&w, "payroll_trips", &who).await;
    let his = ids_of(&w, "payroll_trips", &other).await[0];
    let draft = draft_of(&w, &who).await;
    for (id, kind, why) in [
        (his, ErrorCode::ValidationFailed, "NOT_FOUND"),
        (mine[0], ErrorCode::Conflict, "NOT_APPROVED"),
        (mine[1], ErrorCode::Conflict, "NO_AMOUNT"),
        (mine[3], ErrorCode::Conflict, "IN_PAYROLL"),
    ] {
        let error = takes(&w, draft.id, &[(TRIP, mine[2]), (TRIP, id)])
            .await
            .unwrap_err();
        refused(&error, kind, &format!("requests.{id}"), why);
    }
    assert!(read(&w, draft.id).await.entries.is_empty());
    let error = takes(&w, draft.id, &[]).await.unwrap_err();
    refused(&error, ErrorCode::ValidationFailed, "requests", "REQUIRED");

    move_run(&w, december, &["CALCULATED"]).await.unwrap();
    takes(&w, draft.id, &[(TRIP, mine[4])]).await.unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let asks: bool =
        sqlx::query_scalar("SELECT needs_recalculation FROM payroll_runs WHERE id = $1")
            .bind(december)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert!(asks);
    drop(tx);

    // Somebody a run still pays: what he asked for after the last working day is not of this settlement.
    let staying = employee(&w, "S976", "INDEFINITE").await;
    let staying = Leaver {
        id: staying,
        version: who.version,
    };
    ticket(&w, &staying, (2027, 60_000), None).await;
    let later = ids_of(&w, "payroll_ticket_requests", &staying).await[0];
    let draft = draft_of(&w, &staying).await;
    let error = takes(&w, draft.id, &[(TICKET, later)]).await.unwrap_err();
    let field = format!("requests.{later}");
    refused(&error, ErrorCode::Conflict, &field, "AFTER_LAST_DAY");
}

/// A trip that HR marked as paid outside payroll is not for a settlement: it is neither named nor taken (q1181-5). One that was approved
/// without an amount is not named either, but the settlement says that there is one (q1156-4).
#[tokio::test]
async fn a_trip_paid_outside_payroll_is_not_for_the_settlement() {
    let w = world().await;
    let [who] = leavers(&w, ["S977"]).await;
    for amount in [5_000, 30_000] {
        trip(&w, &who, Some(amount), None).await;
    }
    let trips = ids_of(&w, "payroll_trips", &who).await;
    let draft = draft_of(&w, &who).await;
    let all = (Some((2, 35_000)), true, false);
    assert_eq!(trips_of(&w, draft.id).await, all);

    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE payroll_trips SET paid_outside_run = true, amount_note = 'synthetic', amount_set_at = now(), \
           amount_set_by_membership_id = $2 WHERE tenant_id = $1 AND id = $3",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.hr.membership_id)
    .bind(trips[1])
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let left = (Some((1, 5_000)), true, false);
    assert_eq!(trips_of(&w, draft.id).await, left);
    let error = takes(&w, draft.id, &[(TRIP, trips[0]), (TRIP, trips[1])])
        .await
        .unwrap_err();
    let field = format!("requests.{}", trips[1]);
    refused(&error, ErrorCode::Conflict, &field, "PAID_OUTSIDE");
    takes(&w, draft.id, &[(TRIP, trips[0])]).await.unwrap();
    assert!(!warned(&read(&w, draft.id).await, TRIPS_NO_AMOUNT));

    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO payroll_trips (tenant_id, employee_id, city_id, first_day, last_day, purpose, accommodation, transport, food, \
           requested_by_membership_id, status, decided_at, amount_problem) \
         SELECT tenant_id, employee_id, city_id, DATE '2026-11-09', DATE '2026-11-09', 'synthetic', true, true, true, \
           requested_by_membership_id, 'APPROVED', now(), 'NO_TRIP_POLICY' FROM payroll_trips WHERE tenant_id = $1 AND id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(trips[0])
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let now = read(&w, draft.id).await;
    assert!(now.unpaid_trips.is_none() && warned(&now, TRIPS_NO_AMOUNT));
}
