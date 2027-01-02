//! T-0207 against a real PostgreSQL (TestDb): hours away inside a work day, from the request to the
//! monthly sheet. Approved hours are not counted as late, also on a confirmed month; payroll's own days
//! stay as they were; the company's limit warns or stops; taking back. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod sheet_world;

use access::testing::{member_with_role, tenant_with_roles};
use access::{DefaultRole, Principal};
use approvals::requests::{CancelInput, Decision, DecisionInput};
use attendance::policies::manage::{self, TimePolicyInput, TimePolicyOrderInput};
use attendance::policies::{
    ExcuseKind, ExcusePolicyProblem, ExcuseReasonKind, ExcuseReasonLimits, ExcuseReasons,
    ExcuseRemaining, ExcuseRules, TimePolicyKind,
};
use attendance::sheet::{
    SheetDifferenceCause, SheetDifferenceStatus, SheetItem, SheetItemState, SheetItemType,
};
use attendance::short_absence::{
    self, PreviewQuery, ShortAbsence, ShortAbsenceEffect, ShortAbsenceFilter, ShortAbsenceInput,
    ShortAbsencePreview, ShortAbsenceProblem, ShortAbsenceStatus, ShortAbsenceWithdrawInput,
};
use audit::RequestMeta;
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use jobs::{Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{AppError, CivilDate, ErrorCode, Timestamp};
use serde_json::json;
use tenancy::settings;
use uuid::Uuid;

use sheet_world::*;

fn at(day: u32, hour: u32) -> Timestamp {
    Timestamp::from_datetime(instant(day, hour, 0))
}

fn input(employee: Option<Uuid>, day: u32, from: u32, to: u32) -> ShortAbsenceInput {
    ShortAbsenceInput {
        employee_id: employee,
        work_date: CivilDate::from_naive(nov(day)),
        starts_at: Some(at(day, from)),
        ends_at: Some(at(day, to)),
        whole_day: false,
        reason: "  Synthetic appointment  ".into(),
        reason_kind: None,
    }
}

async fn send(
    w: &World,
    who: &Principal,
    input: &ShortAbsenceInput,
) -> Result<ShortAbsence, AppError> {
    short_absence::submit(&w.module, &caller(who), &RequestMeta::default(), input).await
}

async fn preview(
    w: &World,
    who: &Principal,
    employee: Option<Uuid>,
    day: u32,
    hours: Option<(u32, u32)>,
) -> ShortAbsencePreview {
    let query = PreviewQuery {
        employee_id: employee,
        work_date: CivilDate::from_naive(nov(day)),
        hours: hours.map(|(from, to)| (at(day, from), at(day, to))),
        whole_day: false,
        reason_kind: ExcuseReasonKind::Personal,
    };
    short_absence::preview(&w.module, &caller(who), &query)
        .await
        .unwrap()
}

async fn read(w: &World, id: Uuid) -> ShortAbsence {
    short_absence::get(&w.module, &caller(&w.hr), id)
        .await
        .unwrap()
}

async fn take_back(w: &World, who: &Principal, id: Uuid) -> Result<ShortAbsence, AppError> {
    let input = ShortAbsenceWithdrawInput {
        reason: REASON.into(),
    };
    short_absence::withdraw(&w.module, &caller(who), &RequestMeta::default(), id, &input).await
}

/// The manager approves; the worker applies it.
async fn approve(w: &World, absence: &ShortAbsence) {
    let engine = &w.module.approvals;
    let request = absence.approval_request_id.unwrap();
    let detail = approvals::requests::get(engine, &caller(&w.owner), request)
        .await
        .unwrap();
    let decision = DecisionInput {
        decision: Decision::Approve,
        activation: detail.request.activation,
        comment: None,
    };
    let meta = RequestMeta::default();
    approvals::requests::decide(engine, &caller(&w.manager), &meta, request, &decision)
        .await
        .unwrap();
    drain(w).await;
    assert_eq!(
        read(w, absence.id).await.status,
        ShortAbsenceStatus::Approved
    );
}

async fn drain(w: &World) {
    let mut registry = JobRegistry::new();
    let job = || attendance::decision::DECISION_JOB;
    let handler = attendance::decision::DecisionHandler {
        calendar: w.calendar.clone(),
    };
    registry
        .register_job(job(), handler, jobs::JobOptions::default())
        .unwrap();
    for event in [approvals::REQUEST_APPROVED, approvals::REQUEST_CANCELLED] {
        registry.subscribe(event, job(), Retry::UpTo(3)).unwrap();
    }
    let config = WorkerConfig::new("short-absence-test");
    let worker = Worker::new(w.db.app_worker().clone(), registry, config).unwrap();
    for _ in 0..20 {
        if worker.run_once().await.unwrap() == 0 {
            return;
        }
    }
    panic!("the queue did not drain");
}

/// The row of the 2nd, when he came 40 minutes late.
async fn late_day(w: &World) -> SheetItem {
    row(w, &w.hr, w.staff_employee, 2, SheetItemType::Policy)
        .await
        .unwrap()
}

#[tokio::test]
async fn approved_hours_settle_the_day_until_they_are_taken_back() {
    let w = world().await;
    set(&w, settings::LATE_DEDUCTION, json!("MINUTE_RATE")).await;

    // He looks first: the day, no limit, the month is open.
    let seen = preview(&w, &w.staff, None, 2, Some((8, 9))).await;
    assert_eq!((seen.minutes, seen.month_minutes), (Some(60), 0));
    assert_eq!((seen.limit_minutes, seen.over_limit), (None, false));
    assert!(!seen.limit_stops, "no limit stops nothing");
    assert_eq!(
        (seen.problem, seen.effect),
        (None, ShortAbsenceEffect::Sheet)
    );
    assert_eq!(seen.periods.len(), 1);
    assert_eq!(
        (seen.periods[0].starts_at, seen.periods[0].ends_at),
        (at(2, 8), at(2, 17))
    );

    let asked = send(&w, &w.staff, &input(None, 2, 8, 9)).await.unwrap();
    assert_eq!(asked.employee_id, w.staff_employee);
    assert_eq!(asked.status, ShortAbsenceStatus::Pending);
    assert_eq!((asked.minutes, asked.month_minutes), (60, 60));
    assert_eq!(asked.reason, "Synthetic appointment");
    // While it waits the minutes count, and HR sees that something waits.
    let before = late_day(&w).await;
    assert_eq!((before.late_minutes, before.deducted_minutes), (40, 40));
    assert_eq!(before.excused_minutes, 0);
    assert_eq!(before.short_absences.len(), 1);
    assert_eq!(before.short_absences[0].status, ShortAbsenceStatus::Pending);

    approve(&w, &asked).await;
    let after = late_day(&w).await;
    assert_eq!(after.state, SheetItemState::Settled);
    assert_eq!((after.late_minutes, after.deducted_minutes), (0, 0));
    assert_eq!(after.excused_minutes, 40);
    assert_eq!(after.short_absences[0].id, asked.id);
    let totals = person(&w, &w.hr, w.staff_employee).await.totals;
    assert_eq!((totals.late_minutes, totals.excused_minutes), (0, 40));
    // His own days still show the punches as they were, with what the absence covers beside them.
    let second = CivilDate::from_naive(nov(2));
    let live = attendance::report::employee_days(
        &w.module,
        &caller(&w.hr),
        w.staff_employee,
        second,
        second,
    )
    .await
    .unwrap();
    assert_eq!(live.totals.late_minutes, 40);
    assert_eq!(live.days[0].excused_minutes, Some(40));

    // Taken back: not by his manager, not by himself once it began, by HR once.
    let error = take_back(&w, &w.manager, asked.id).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let error = take_back(&w, &w.staff, asked.id).await.unwrap_err();
    refused(&error, ErrorCode::Forbidden, "OWN_RECORD");
    let gone = take_back(&w, &w.hr, asked.id).await.unwrap();
    assert_eq!(gone.status, ShortAbsenceStatus::Withdrawn);
    let withdrawal = gone.withdrawal.clone().unwrap();
    assert_eq!(withdrawal.withdrawn_by_membership_id, w.hr.membership_id);
    assert_eq!(withdrawal.reason, REASON);
    assert_eq!(take_back(&w, &w.owner, asked.id).await.unwrap(), gone);
    let counted = late_day(&w).await;
    assert_eq!((counted.late_minutes, counted.excused_minutes), (40, 0));
    assert!(counted.short_absences.is_empty());
    for (query, expected) in [
        (
            "SELECT count(*) FROM notifications WHERE tenant_id = $1 AND kind = 'SHORT_ABSENCE_WITHDRAWN'",
            1,
        ),
        (
            "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action LIKE 'time.short_absence.%'",
            3,
        ),
        // Neither reason is in the audit log.
        (
            "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action LIKE 'time.short_absence.%' \
             AND concat(before_data, after_data) ~ 'reason|appointment'",
            0,
        ),
    ] {
        assert_eq!(count(&w, query).await, expected, "{query}");
    }
    w.db.drop_database().await;
}

#[tokio::test]
async fn on_a_confirmed_month_it_is_a_difference() {
    let w = world().await;
    set(&w, settings::LATE_DEDUCTION, json!("MINUTE_RATE")).await;
    settle(&w).await;
    confirm(&w, &w.hr).await.unwrap();

    // HR asks for him after the month was confirmed.
    let him = Some(w.staff_employee);
    let seen = preview(&w, &w.hr, him, 2, Some((8, 9))).await;
    assert_eq!(seen.effect, ShortAbsenceEffect::LaterDifference);
    let asked = send(&w, &w.hr, &input(him, 2, 8, 9)).await.unwrap();
    assert!(waiting(&w).await.is_empty(), "nothing before the approval");
    approve(&w, &asked).await;
    let found = waiting(&w).await;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].cause, SheetDifferenceCause::ShortAbsence);
    assert_eq!(found[0].before.as_ref().unwrap().late_minutes, 40);
    assert_eq!(
        (found[0].after.late_minutes, found[0].after.excused_minutes),
        (0, 40)
    );
    assert!(!found[0].against_employee);
    // Taken back: the day pays what was confirmed, so nothing is left to decide.
    take_back(&w, &w.hr, asked.id).await.unwrap();
    assert!(waiting(&w).await.is_empty());
    let void = differences(&w, &w.owner, SheetDifferenceStatus::Void).await;
    assert_eq!(void.len(), 1);

    // Approved before the confirmation: stored with the day.
    reopen(&w, &w.hr).await.unwrap();
    let asked = send(&w, &w.hr, &input(him, 2, 8, 9)).await.unwrap();
    approve(&w, &asked).await;
    settle(&w).await;
    confirm(&w, &w.hr).await.unwrap();
    let totals = person(&w, &w.hr, w.staff_employee).await.totals;
    assert_eq!((totals.late_minutes, totals.excused_minutes), (0, 40));
    assert_eq!(late_day(&w).await.excused_minutes, 40);
    take_back(&w, &w.hr, asked.id).await.unwrap();
    let found = waiting(&w).await;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].after.late_minutes, 40);
    assert!(found[0].against_employee);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_request_must_fit_the_day_and_the_person() {
    use ErrorCode::{Conflict, Forbidden, ValidationFailed};
    let w = world().await;
    w.calendar.holidays.lock().unwrap().insert(nov(9));
    for (day, from, to, code) in [
        (6, 8, 9, "NOT_A_WORK_DAY"),
        (9, 8, 9, "NOT_A_WORK_DAY"),
        (8, 18, 19, "OUTSIDE_WORK_HOURS"),
        (8, 8, 17, "WHOLE_DAY"),
        (8, 10, 9, "BEFORE_START"),
    ] {
        let error = send(&w, &w.staff, &input(None, day, from, to))
            .await
            .unwrap_err();
        refused(&error, ValidationFailed, code);
    }
    let seen = preview(&w, &w.staff, None, 6, None).await;
    assert!(seen.periods.is_empty());
    assert_eq!(seen.problem, Some(ShortAbsenceProblem::NotAWorkDay));
    let wrong_day = ShortAbsenceInput {
        work_date: CivilDate::from_naive(nov(5)),
        ..input(None, 8, 8, 9)
    };
    let error = send(&w, &w.staff, &wrong_day).await.unwrap_err();
    refused(&error, ValidationFailed, "OUTSIDE_WORK_DATE");
    let march = |hour| {
        let at: DateTime<Utc> = Utc.with_ymd_and_hms(2027, 3, 1, hour, 0, 0).unwrap();
        Timestamp::from_datetime(at)
    };
    let far = ShortAbsenceInput {
        work_date: CivilDate::from_naive(NaiveDate::from_ymd_opt(2027, 3, 1).unwrap()),
        starts_at: Some(march(5)),
        ends_at: Some(march(6)),
        ..input(None, 8, 8, 9)
    };
    let error = send(&w, &w.staff, &far).await.unwrap_err();
    refused(&error, ValidationFailed, "TOO_FAR_AHEAD");

    // Only the part inside the work hours counts; two of one day must not meet or fill it.
    let first = send(&w, &w.staff, &input(None, 8, 6, 10)).await.unwrap();
    assert_eq!(first.minutes, 120);
    let error = send(&w, &w.staff, &input(None, 8, 9, 11))
        .await
        .unwrap_err();
    refused(&error, Conflict, "OVERLAPS");
    let error = send(&w, &w.staff, &input(None, 8, 10, 17))
        .await
        .unwrap_err();
    refused(&error, ValidationFailed, "WHOLE_DAY");

    // Whom: himself, or anybody in reach for HR. Reading: the manager his team, the employee himself.
    let manager = Some(w.manager_employee);
    let error = send(&w, &w.staff, &input(manager, 10, 8, 9))
        .await
        .unwrap_err();
    assert_eq!(error.code, Forbidden);
    let of_manager = send(&w, &w.hr, &input(manager, 10, 8, 9)).await.unwrap();
    let error = short_absence::get(&w.module, &caller(&w.staff), of_manager.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, Forbidden);
    let seen_by = async |who: &Principal| {
        let filter = ShortAbsenceFilter::default();
        short_absence::list(&w.module, &caller(who), filter, &page(50, None))
            .await
            .unwrap()
            .items
            .len()
    };
    assert_eq!((seen_by(&w.hr).await, seen_by(&w.staff).await), (2, 1));
    assert!(
        short_absence::get(&w.module, &caller(&w.manager), first.id)
            .await
            .is_ok()
    );
    // One that waits is cancelled in its request, not taken back.
    let error = take_back(&w, &w.hr, first.id).await.unwrap_err();
    refused(&error, Conflict, "NOT_APPROVED");

    // Another company finds nothing.
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::HrAdmin,
    )
    .await;
    let error = short_absence::get(&w.module, &caller(&stranger), first.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = take_back(&w, &stranger, first.id).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    assert_eq!(seen_by(&stranger).await, 0);
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_monthly_limit_warns_or_stops() {
    let w = world().await;
    set(&w, settings::SHORT_ABSENCE_MONTH_MINUTES, json!(180)).await;
    let first = send(&w, &w.staff, &input(None, 8, 8, 10)).await.unwrap();
    assert_eq!((first.limit_minutes, first.over_limit), (Some(180), false));
    // The default warns: he and his approver see it.
    let second = send(&w, &w.staff, &input(None, 10, 8, 10)).await.unwrap();
    assert_eq!((second.month_minutes, second.over_limit), (240, true));

    set(&w, settings::SHORT_ABSENCE_OVER_LIMIT, json!("STOP")).await;
    let third = input(None, 11, 8, 9);
    let seen = preview(&w, &w.staff, None, 11, Some((8, 9))).await;
    assert_eq!(seen.problem, Some(ShortAbsenceProblem::MonthlyLimit));
    assert_eq!((seen.month_minutes, seen.over_limit), (240, true));
    // He is told before he fills in the hours (T-0230).
    assert!(preview(&w, &w.staff, None, 11, None).await.limit_stops);
    let error = send(&w, &w.staff, &third).await.unwrap_err();
    refused(&error, ErrorCode::Conflict, "MONTHLY_LIMIT");

    // He cancels the first one: its minutes are free again. The limit itself is allowed.
    approvals::requests::cancel(
        &w.module.approvals,
        &caller(&w.staff),
        &RequestMeta::default(),
        first.approval_request_id.unwrap(),
        &CancelInput { comment: None },
    )
    .await
    .unwrap();
    drain(&w).await;
    assert_eq!(
        read(&w, first.id).await.status,
        ShortAbsenceStatus::Cancelled
    );
    let third = send(&w, &w.staff, &third).await.unwrap();
    assert_eq!((third.month_minutes, third.over_limit), (180, false));

    // Two at once for the last hour: one of them gets it.
    set(&w, settings::SHORT_ABSENCE_MONTH_MINUTES, json!(240)).await;
    let (one, two) = (input(None, 12, 8, 9), input(None, 15, 8, 9));
    let (one, two) = tokio::join!(send(&w, &w.staff, &one), send(&w, &w.staff, &two));
    assert!(one.is_ok() != two.is_ok(), "{one:?} {two:?}");
    let error = one.and(two).unwrap_err();
    refused(&error, ErrorCode::Conflict, "MONTHLY_LIMIT");
    w.db.drop_database().await;
}

// --- T-0237 slice 2: the excuse policy and the figures before the decision ---------------------------

/// An excuse policy for STAFF alone, above the default one.
async fn excuse_policy(w: &World, rules: ExcuseRules) -> Uuid {
    let input = TimePolicyInput {
        kind: TimePolicyKind::Excuse,
        name: "Synthetic excuses".into(),
        applies_to_all: false,
        org_unit_ids: Vec::new(),
        employee_ids: vec![w.staff_employee],
        group_ids: Vec::new(),
        overtime: None,
        excuse: Some(rules),
        punch_correction: None,
        punch_location: None,
        is_default: None,
        expected_version: None,
    };
    let meta = RequestMeta::default();
    let policy = manage::create(&w.module, &caller(&w.owner), &meta, &input)
        .await
        .unwrap();
    let listed = manage::list(&w.module, &caller(&w.hr), TimePolicyKind::Excuse)
        .await
        .unwrap();
    let mut ids: Vec<Uuid> = vec![policy.id];
    ids.extend(
        listed
            .items
            .iter()
            .map(|item| item.id)
            .filter(|id| *id != policy.id),
    );
    let order = TimePolicyOrderInput {
        kind: TimePolicyKind::Excuse,
        policy_ids: ids,
    };
    manage::order(&w.module, &caller(&w.owner), &meta, &order)
        .await
        .unwrap();
    policy.id
}

fn of_kind(mut input: ShortAbsenceInput, reason: ExcuseReasonKind) -> ShortAbsenceInput {
    input.reason_kind = Some(reason);
    input
}

#[tokio::test]
async fn the_excuse_policy_limits_each_reason_kind_alone_and_says_what_is_left() {
    let w = world().await;
    let policy = excuse_policy(
        &w,
        ExcuseRules {
            kinds: vec![ExcuseKind::LateArrival, ExcuseKind::MidDay],
            reasons: ExcuseReasons::PersonalAndWork,
            personal: Some(ExcuseReasonLimits {
                monthly_requests: Some(1),
                monthly_minutes: Some(120),
                daily_minutes: None,
                past_days: None,
            }),
            work: None,
            ..ExcuseRules::builtin()
        },
    )
    .await;

    // Before asking: the kind the hours make, his policy and what is left of personal requests.
    let seen = preview(&w, &w.staff, None, 2, Some((8, 9))).await;
    assert_eq!(seen.kind, Some(ExcuseKind::LateArrival));
    assert_eq!(seen.reason_kind, ExcuseReasonKind::Personal);
    assert_eq!((seen.problem, seen.policy_problem), (None, None));
    let his = seen.policy.unwrap();
    assert_eq!(his.policy_id, Some(policy));
    assert_eq!(his.name.as_deref(), Some("Synthetic excuses"));
    assert_eq!(
        his.remaining,
        ExcuseRemaining {
            monthly_requests: Some(1),
            monthly_minutes: Some(120),
            daily_minutes: None,
        }
    );

    let personal = of_kind(input(None, 2, 8, 9), ExcuseReasonKind::Personal);
    let first = send(&w, &w.staff, &personal).await.unwrap();
    assert_eq!(first.kind, Some(ExcuseKind::LateArrival));
    assert_eq!(first.reason_kind, Some(ExcuseReasonKind::Personal));
    assert_eq!(first.policy_id, Some(policy));

    // A second personal request in the month is one too many, and the refusal says what is left.
    let second = of_kind(input(None, 3, 8, 9), ExcuseReasonKind::Personal);
    let error = send(&w, &w.staff, &second).await.unwrap_err();
    refused(&error, ErrorCode::Conflict, "OVER_MONTHLY_REQUESTS");
    assert!(
        error.message.contains("0 requests of the month are left"),
        "{error:?}"
    );
    let seen = preview(&w, &w.staff, None, 3, Some((8, 9))).await;
    assert_eq!(
        seen.policy_problem,
        Some(ExcusePolicyProblem::OverMonthlyRequests)
    );
    assert_eq!(seen.policy.unwrap().remaining.monthly_minutes, Some(60));

    // A work reason has its own count: the personal request does not use it up.
    let work = of_kind(input(None, 3, 8, 9), ExcuseReasonKind::Work);
    let for_work = send(&w, &w.staff, &work).await.unwrap();
    assert_eq!(for_work.reason_kind, Some(ExcuseReasonKind::Work));
    // And the personal count is still what it was.
    let seen = preview(&w, &w.staff, None, 4, Some((8, 9))).await;
    assert_eq!(seen.policy.unwrap().remaining.monthly_requests, Some(0));

    // Leaving early is a kind this policy does not allow.
    let early = of_kind(input(None, 4, 16, 17), ExcuseReasonKind::Work);
    let error = send(&w, &w.staff, &early).await.unwrap_err();
    refused(&error, ErrorCode::ValidationFailed, "KIND_NOT_ALLOWED");

    // A refused request changes nothing: two rows, the two that were accepted.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let stored: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM time_short_absences WHERE tenant_id = $1 AND employee_id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.staff_employee)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(stored, 2);

    // Somebody the policy does not name keeps the default one: no limit.
    let other = manage::effective(&w.module, &caller(&w.hr), w.manager_employee)
        .await
        .unwrap()
        .excuse
        .unwrap();
    assert_ne!(other.policy_id, Some(policy));
    assert_eq!(other.rules, ExcuseRules::builtin());
}

#[tokio::test]
async fn the_figures_shown_before_the_decision_are_the_figures_after_it() {
    let w = world().await;
    set(&w, settings::LATE_DEDUCTION, json!("MINUTE_RATE")).await;

    // The 2nd: 40 minutes late, all of them deducted. Approving 08:00-09:00 allows them.
    let seen = preview(&w, &w.staff, None, 2, Some((8, 9))).await;
    let shown = seen.day_effect.unwrap();
    let (before, after) = (shown.before.unwrap(), shown.after.unwrap());
    assert!(!before.absent && !after.absent);
    assert_eq!((before.late_minutes, before.allowed_minutes), (40, 0));
    assert_eq!(before.deducted_minutes, 40);
    assert_eq!((after.late_minutes, after.allowed_minutes), (0, 40));
    assert_eq!(after.deducted_minutes, 0);
    assert_eq!(shown.month_excuse_minutes, 0);
    assert_eq!(shown.month_late_minutes, 40);

    // The request keeps what was shown; whoever decides reads the same, counted again.
    let asked = send(&w, &w.staff, &input(None, 2, 8, 9)).await.unwrap();
    let kept = asked.effect.unwrap();
    assert_eq!((kept.before, kept.after), (shown.before, shown.after));
    let waiting = read(&w, asked.id).await.effect.unwrap();
    assert_eq!((waiting.before, waiting.after), (shown.before, shown.after));
    assert_eq!(
        waiting.month_excuse_minutes, 0,
        "its own minutes are not other excuses"
    );

    // Approved: the decision keeps the same figures, and the day is counted as the preview said.
    approve(&w, &asked).await;
    let decided = read(&w, asked.id).await.effect.unwrap();
    assert_eq!((decided.before, decided.after), (shown.before, shown.after));
    // Decided: the kept figures are fixed. The database refuses to write them again (d864-1, trigger of 0111).
    {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let again = sqlx::query(
            "UPDATE time_short_absences SET effect = '{}'::jsonb WHERE tenant_id = $1 AND id = $2",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(asked.id)
        .execute(&mut *tx)
        .await;
        assert!(
            again.is_err(),
            "the figures of a decided request do not change"
        );
    }
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let staff = people::directory::employee_facts(&mut tx, w.staff_employee)
        .await
        .unwrap()
        .unwrap();
    let days = attendance::report::compute(&w.module, &mut tx, &[staff], nov(1), nov(30))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let days = &days[&w.staff_employee];
    let day = days
        .iter()
        .find(|day| day.date == nov(2))
        .unwrap()
        .settled();
    assert_eq!(
        (
            day.late_minutes,
            day.early_leave_minutes,
            day.short_minutes,
            day.excused_minutes
        ),
        (
            after.late_minutes,
            after.early_leave_minutes,
            after.short_minutes,
            after.allowed_minutes
        )
    );
    // The month after the approval: the late minutes shown before, less what the approval allowed.
    let month_late: i64 = days.iter().map(|day| day.settled().late_minutes).sum();
    assert_eq!(
        month_late,
        shown.month_late_minutes - before.late_minutes + after.late_minutes
    );

    // A day that is not over has nothing counted yet: the month so far is still shown.
    w.clock.set(instant(2, 7, 0));
    let ahead = preview(&w, &w.staff, None, 3, Some((8, 9))).await;
    let ahead = ahead.day_effect.unwrap();
    assert_eq!((ahead.before, ahead.after), (None, None));
}

// --- T-0237: the whole day, and the whole lateness ------------------------------------------------------

fn whole_day(employee: Option<Uuid>, day: u32) -> ShortAbsenceInput {
    ShortAbsenceInput {
        starts_at: None,
        ends_at: None,
        whole_day: true,
        ..input(employee, day, 8, 9)
    }
}

/// The absence row of STAFF on the 1st: none when nothing of it has to be answered or costs anything.
async fn absence_row(w: &World) -> Option<SheetItem> {
    row(w, &w.hr, w.staff_employee, 1, SheetItemType::Absence).await
}

/// The live day of STAFF as his own list shows it, with the absences in hundredths of the whole month.
async fn live(w: &World, day: u32) -> (attendance::report::AttendanceDay, i64) {
    let list = async |from: u32, to: u32| {
        let (from, to) = (
            CivilDate::from_naive(nov(from)),
            CivilDate::from_naive(nov(to)),
        );
        attendance::report::employee_days(&w.module, &caller(&w.hr), w.staff_employee, from, to)
            .await
            .unwrap()
    };
    let month = list(1, 30).await;
    let one = list(day, day).await.days.remove(0);
    (one, month.totals.absent_x100)
}

#[tokio::test]
async fn an_approved_whole_day_is_an_absence_that_costs_nothing() {
    let w = world().await;
    let (_, before) = live(&w, 1).await;
    assert!(absence_row(&w).await.is_some());

    // Looked at first: the day goes, nothing is taken. The 1st is a day without a punch.
    let query = PreviewQuery {
        employee_id: None,
        work_date: CivilDate::from_naive(nov(1)),
        hours: None,
        whole_day: true,
        reason_kind: ExcuseReasonKind::Personal,
    };
    let seen = short_absence::preview(&w.module, &caller(&w.staff), &query)
        .await
        .unwrap();
    assert_eq!((seen.problem, seen.policy_problem), (None, None));
    assert_eq!(seen.kind, Some(ExcuseKind::FullDay));
    assert_eq!(seen.minutes, Some(540));
    let effect = seen.day_effect.unwrap();
    assert!(effect.before.unwrap().absent && !effect.after.unwrap().absent);

    let asked = send(&w, &w.staff, &whole_day(None, 1)).await.unwrap();
    assert_eq!(asked.kind, Some(ExcuseKind::FullDay));
    assert_eq!((asked.starts_at, asked.ends_at), (at(1, 8), at(1, 17)));
    // While it waits the day counts as an absence, as before.
    assert!(absence_row(&w).await.is_some());
    assert_eq!(live(&w, 1).await.1, before);
    // The whole day is asked for once, and no hours beside it.
    for again in [whole_day(None, 1), input(None, 1, 8, 9)] {
        let error = send(&w, &w.staff, &again).await.unwrap_err();
        refused(&error, ErrorCode::Conflict, "OVERLAPS");
    }

    approve(&w, &asked).await;
    let (day, after) = live(&w, 1).await;
    assert_eq!(day.status, attendance::compute::DayStatus::Absent);
    assert_eq!(day.absence_excused, Some(true));
    assert_eq!(after, before - 100, "one absence less to pay for");
    assert!(absence_row(&w).await.is_none());

    // Confirmed with it; taken back later: a difference for HR, the confirmed month itself stays.
    settle(&w).await;
    confirm(&w, &w.hr).await.unwrap();
    let confirmed = person(&w, &w.hr, w.staff_employee).await.totals;
    take_back(&w, &w.hr, asked.id).await.unwrap();
    let found = waiting(&w).await;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].cause, SheetDifferenceCause::ShortAbsence);
    assert!(found[0].against_employee);
    let totals = person(&w, &w.hr, w.staff_employee).await.totals;
    assert_eq!(totals, confirmed);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_whole_day_allowed_after_the_confirmation_waits_for_hr() {
    let w = world().await;
    settle(&w).await;
    confirm(&w, &w.hr).await.unwrap();
    let asked = send(&w, &w.hr, &whole_day(Some(w.staff_employee), 1))
        .await
        .unwrap();
    assert!(waiting(&w).await.is_empty());
    approve(&w, &asked).await;
    let found = waiting(&w).await;
    assert_eq!(found.len(), 1);
    assert!(!found[0].against_employee);
    // Taken back before HR decided: nothing is left to decide.
    take_back(&w, &w.hr, asked.id).await.unwrap();
    assert!(waiting(&w).await.is_empty());
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_whole_day_needs_a_work_day_and_a_policy_that_allows_it() {
    use ErrorCode::ValidationFailed;
    let w = world().await;
    let error = send(&w, &w.staff, &whole_day(None, 6)).await.unwrap_err();
    refused(&error, ValidationFailed, "NOT_A_WORK_DAY");
    let both = ShortAbsenceInput {
        whole_day: true,
        ..input(None, 8, 8, 9)
    };
    let error = send(&w, &w.staff, &both).await.unwrap_err();
    refused(&error, ValidationFailed, "NOT_WITH_WHOLE_DAY");
    let neither = ShortAbsenceInput {
        whole_day: false,
        ..whole_day(None, 8)
    };
    let error = send(&w, &w.staff, &neither).await.unwrap_err();
    refused(&error, ValidationFailed, "REQUIRED");

    let rules = ExcuseRules {
        kinds: vec![ExcuseKind::LateArrival],
        ..ExcuseRules::builtin()
    };
    excuse_policy(&w, rules).await;
    let error = send(&w, &w.staff, &whole_day(None, 8)).await.unwrap_err();
    refused(&error, ValidationFailed, "KIND_NOT_ALLOWED");
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_whole_lateness_counts_from_its_day_and_never_moves_a_confirmed_month() {
    let w = world().await;
    // The pattern counts only what is beyond the 15 minutes of grace: 25 of the 40.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE time_shifts SET late_counts_from = 'AFTER_GRACE' WHERE tenant_id = $1")
        .bind(w.tenant.tenant_id.as_uuid())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(live(&w, 2).await.0.late_minutes, 25);

    // Switched on today (11 December): November stays as it was.
    let on = ExcuseRules {
        whole_lateness_over_grace: true,
        ..ExcuseRules::builtin()
    };
    let id = excuse_policy(&w, on.clone()).await;
    let get = async || manage::get(&w.module, &caller(&w.owner), id).await.unwrap();
    let today = CivilDate::from_ymd(2026, 12, 11).unwrap();
    assert_eq!(get().await.excuse.unwrap().whole_lateness_from, Some(today));
    assert_eq!(live(&w, 2).await.0.late_minutes, 25);

    let save = async |rules: ExcuseRules| {
        let stored = get().await;
        let input = TimePolicyInput {
            kind: TimePolicyKind::Excuse,
            name: stored.name,
            applies_to_all: false,
            org_unit_ids: Vec::new(),
            employee_ids: vec![w.staff_employee],
            group_ids: Vec::new(),
            overtime: None,
            excuse: Some(rules),
            punch_correction: None,
            punch_location: None,
            is_default: None,
            expected_version: Some(stored.version),
        };
        let meta = RequestMeta::default();
        manage::update(&w.module, &caller(&w.owner), &meta, id, &input).await
    };
    // From the first of November: the whole 40.
    let back = ExcuseRules {
        whole_lateness_from: Some(CivilDate::from_naive(nov(1))),
        ..on.clone()
    };
    save(back.clone()).await.unwrap();
    assert_eq!(live(&w, 2).await.0.late_minutes, 40);

    // Switched off: the days it counted keep their number.
    save(ExcuseRules::builtin()).await.unwrap();
    assert_eq!(live(&w, 2).await.0.late_minutes, 40);

    // With the month confirmed no day back is taken.
    settle(&w).await;
    confirm(&w, &w.hr).await.unwrap();
    let error = save(back).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(error.details[0].field, "excuse.whole_lateness_from");
    assert_eq!(error.details[0].code, "SHEET_CONFIRMED");
    save(on).await.unwrap();
    assert!(waiting(&w).await.is_empty());
    w.db.drop_database().await;
}
