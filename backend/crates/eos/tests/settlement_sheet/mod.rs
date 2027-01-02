//! T-0290 S-SHEET (migration 0170), T-0326 (0190): the last days of a leaver, confirmed for his settlement or left out of it. What either
//! does to his last salary is in `last_salary_sheet`; the list and the job are in `settlement_sheet_list`. Today is 2026-12-11; the last working day is
//! 2026-12-10 unless a test says otherwise.

use access::DataScope;
use access::testing::member;
use eos::settlement_settings::{self, SettlementSettingsInput};
use eos::settlement_sheets::{
    self as sheets, SettlementAttendance, SettlementSheetConfirmInput, SettlementSheetDismissInput,
    SettlementSheetHandOverInput, SettlementSheetState,
};

use super::settlement_by_hand::became_employee;
use super::*;

const MISSING: &str = "ATTENDANCE_SHEET_MISSING";
const CHANGED: &str = "ATTENDANCE_SHEET_CHANGED";

pub(super) async fn need_sheet(w: &World, needed: bool, expected_version: i32) {
    let input = SettlementSettingsInput {
        final_needs_sheet: needed,
        leave_needs_sheet: false,
        advance_min_days: None,
        expected_version,
    };
    let saved = settlement_settings::set(&w.eos, &caller(&w.hr), &meta(), &input)
        .await
        .unwrap();
    assert_eq!(saved.final_needs_sheet, needed);
    // It has its effect now; the one of the leave settlement waits for that settlement.
    assert_eq!(
        serde_json::to_value(&saved.not_in_effect).unwrap(),
        serde_json::json!(["LEAVE_NEEDS_SHEET", "ADVANCE_MIN_DAYS", "LEAVE_PAY_BASIS"])
    );
}

pub(super) async fn run(w: &World, sql: &'static str, id: Uuid) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(sql)
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// He checked in on 9 December at 8:00 Saudi time.
async fn punch(w: &World, employee: Uuid) {
    let sql = "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source) \
               VALUES ($1, $2, '2026-12-09T08:00:00+03', 'IN', 'MANUAL')";
    run(w, sql, employee).await;
}

/// The sheet of the legal entity for `month`, confirmed without effect up to `through`.
async fn monthly_sheet(w: &World, month: CivilDate, through: CivilDate) {
    sheet_of(w, (month, through), None, &[]).await;
}

/// The same; `review`: it waits for that approval request. `people`: confirmed with effect, and these are written down, with their
/// days or without.
pub(super) async fn sheet_of(
    w: &World,
    (month, through): (CivilDate, CivilDate),
    review: Option<Uuid>,
    people: &[(Uuid, bool)],
) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let t = *w.tenant.tenant_id.as_uuid();
    let sheet: Uuid = sqlx::query_scalar(
        "INSERT INTO time_sheets (tenant_id, legal_entity_id, month) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(t)
    .bind(w.entity)
    .bind(month.as_naive())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let policy = tenancy::settings::sheet_policy(&mut tx).await.unwrap();
    let version: Uuid = sqlx::query_scalar(
        "INSERT INTO time_sheet_versions (tenant_id, sheet_id, version_no, closed_through, policy, without_effect, without_effect_reason, \
         confirmed_by_membership_id, review_request_id) \
         VALUES ($1, $2, 1, $3, $4, $6, CASE WHEN $6 THEN 'Synthetic reason' END, $5, $7) RETURNING id",
    )
    .bind(t)
    .bind(sheet)
    .bind(through.as_naive())
    .bind(serde_json::to_value(policy).unwrap())
    .bind(w.hr.membership_id)
    .bind(people.is_empty())
    .bind(review)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    for (employee, with_days) in people {
        sqlx::query(
            "INSERT INTO time_sheet_people (tenant_id, version_id, employee_id, first_day, last_day) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(t)
        .bind(version)
        .bind(employee)
        .bind(with_days.then(|| month.as_naive()))
        .bind(with_days.then(|| through.as_naive()))
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    sqlx::query(
        "UPDATE time_sheets SET current_version_id = $2, review_pending = $3 WHERE id = $1",
    )
    .bind(sheet)
    .bind(version)
    .bind(review.is_some())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    sheet
}

pub(super) async fn ask(w: &World, id: Uuid) -> Result<SettlementAttendance, AppError> {
    sheets::ask(&w.eos, &caller(&w.hr), &meta(), id).await
}

pub(super) async fn confirm(
    w: &World,
    who: &Principal,
    id: Uuid,
    days_key: &str,
) -> Result<SettlementAttendance, AppError> {
    let input = SettlementSheetConfirmInput {
        days_key: days_key.to_owned(),
    };
    sheets::confirm(&w.eos, &caller(who), &meta(), id, &input).await
}

pub(super) async fn dismiss(
    w: &World,
    who: &Principal,
    id: Uuid,
) -> Result<SettlementAttendance, AppError> {
    let input = SettlementSheetDismissInput {
        days_key: read(w, &w.owner, id).await.unwrap().days_key,
        reason: " synthetic private reason ".to_owned(),
        leave_overtime_unpaid: false,
    };
    sheets::dismiss(&w.eos, &caller(who), &meta(), id, &input).await
}

pub(super) async fn read(
    w: &World,
    who: &Principal,
    id: Uuid,
) -> Result<SettlementAttendance, AppError> {
    sheets::get(&w.eos, &caller(who), id).await
}

async fn settlement(w: &World, id: Uuid) -> Settlement {
    settlements::get(&w.eos, &caller(&w.hr), id).await.unwrap()
}

pub(super) async fn submit(w: &World, id: Uuid) -> Result<Settlement, AppError> {
    settlements::submit(&w.eos, &caller(&w.hr), &meta(), id).await
}

async fn listed(w: &World, states: &[SettlementSheetState]) -> Vec<Uuid> {
    let filter = SettlementFilter {
        attendance_sheet: states.to_vec(),
        ..SettlementFilter::default()
    };
    let page = kernel::PageRequest::new(None, None).unwrap();
    let found = settlement_list::list(&w.eos, &caller(&w.hr), &filter, &page)
        .await
        .unwrap();
    assert_eq!(
        usize::try_from(found.total).unwrap(),
        found.items.len(),
        "one page"
    );
    found.items.iter().map(|one| one.id).collect()
}

fn dates(shown: &SettlementAttendance) -> Vec<NaiveDate> {
    shown
        .days
        .iter()
        .map(|day| day.work_date.as_naive())
        .collect()
}

fn every_day(from: CivilDate, to: CivilDate) -> Vec<NaiveDate> {
    from.as_naive()
        .iter_days()
        .take_while(|day| *day <= to.as_naive())
        .collect()
}

/// q0170-1: a request that still waits when the settlement is decided or cancelled waits for nobody any more, in the list as well.
#[tokio::test]
async fn a_request_of_a_decided_settlement_waits_for_nobody() {
    let w = world().await;
    let mut asked = Vec::new();
    for code in ["S921", "S922"] {
        let worker = employee(&w, code, "INDEFINITE").await;
        let id = settle(&w, worker, TerminationType::ContractEnd).await.id;
        ask(&w, id).await.unwrap();
        asked.push(id);
    }
    let (paid, cancelled) = (asked[0], asked[1]);
    submit(&w, paid).await.unwrap();
    let pending = [SettlementSheetState::Pending];
    assert_eq!(listed(&w, &pending).await.len(), 2, "both can be decided");
    run(
        &w,
        "UPDATE eos_settlements SET status = 'CONFIRMED', confirmed_at = now() WHERE tenant_id = $1 AND id = $2",
        paid,
    )
    .await;
    assert_eq!(listed(&w, &pending).await, [cancelled]);
    run(
        &w,
        "UPDATE eos_settlements SET status = 'CANCELLED' WHERE tenant_id = $1 AND id = $2",
        cancelled,
    )
    .await;
    assert!(listed(&w, &pending).await.is_empty());
    let rest = listed(&w, &[SettlementSheetState::NotAsked]).await;
    for id in asked {
        assert!(rest.contains(&id));
        assert_eq!(
            settlement(&w, id).await.attendance_sheet.state,
            SettlementSheetState::NotAsked
        );
        let shown = read(&w, &w.owner, id).await.unwrap();
        assert_eq!(shown.state, SettlementSheetState::NotAsked);
        assert!(shown.waits_for.is_empty() && !shown.may_decide && !shown.no_reviewer);
        assert_eq!(shown.requests.len(), 1, "the history keeps it");
    }
}

/// Asked for, dismissed with a reason, asked for again, confirmed. The history, the list, the notices and the audit log say it.
#[tokio::test]
async fn it_is_asked_for_dismissed_asked_for_again_and_confirmed() {
    use SettlementSheetState::{Confirmed, Dismissed, NotAsked, Pending};
    let w = world().await;
    let worker = employee(&w, "S900", "INDEFINITE").await;
    let draft = settle(&w, worker, TerminationType::ContractEnd).await;
    let other = employee(&w, "S901", "INDEFINITE").await;
    let untouched = settle(&w, other, TerminationType::ContractEnd).await.id;
    let id = draft.id;

    let before = read(&w, &w.hr, id).await.unwrap();
    assert_eq!(
        (before.state, before.satisfied, before.required),
        (NotAsked, false, false)
    );
    assert!(before.may_ask && !before.may_decide && before.days_over);
    // From the month before the last working day on, every day once.
    let all = every_day(day(2026, 11, 1), day(2026, 12, 10));
    assert_eq!(dates(&before), all);
    assert!(warned(&settlement(&w, id).await, MISSING));

    let asked = ask(&w, id).await.unwrap();
    assert_eq!(asked.state, Pending);
    // Whoever asked prepared it: the owner decides (q1113-6).
    assert!(!asked.may_ask && !asked.may_decide && !asked.no_reviewer && !asked.may_hand_over);
    assert!(read(&w, &w.owner, id).await.unwrap().may_decide);
    refused(
        &ask(&w, id).await.unwrap_err(),
        ErrorCode::Conflict,
        "state",
        "SHEET_PENDING",
    );
    assert_eq!(listed(&w, &[Pending]).await, [id]);
    assert_eq!(listed(&w, &[NotAsked]).await, [untouched]);

    let error = sheets::dismiss(
        &w.eos,
        &caller(&w.owner),
        &meta(),
        id,
        &SettlementSheetDismissInput {
            days_key: String::new(),
            reason: " a ".to_owned(),
            leave_overtime_unpaid: false,
        },
    )
    .await
    .unwrap_err();
    refused(&error, ErrorCode::ValidationFailed, "reason", "LENGTH");
    let refused_once = dismiss(&w, &w.owner, id).await.unwrap();
    assert_eq!(refused_once.state, Dismissed);
    // The settlement goes on without these days, and the dismissal can be taken back while it is a draft.
    assert!(refused_once.may_ask && refused_once.satisfied && !refused_once.changed);
    let left = refused_once.left_out.unwrap();
    assert_eq!(
        (left.days, left.reason.as_str()),
        (
            i64::try_from(all.len()).unwrap(),
            "synthetic private reason"
        )
    );
    let shown = settlement(&w, id).await;
    assert!(warned(&shown, "ATTENDANCE_LEFT_OUT") && !warned(&shown, MISSING));
    assert_eq!(
        shown.attendance_sheet.left_out.map(|one| one.days),
        i64::try_from(all.len()).ok()
    );
    refused(
        &dismiss(&w, &w.owner, id).await.unwrap_err(),
        ErrorCode::Conflict,
        "state",
        "NOT_PENDING",
    );

    let again = ask(&w, id).await.unwrap();
    assert!(again.left_out.is_none() && !again.satisfied);
    let done = confirm(&w, &w.owner, id, &again.days_key).await.unwrap();
    assert_eq!(
        (done.state, done.changed, done.satisfied, done.may_ask),
        (Confirmed, false, true, false)
    );
    let told: Vec<_> = done
        .requests
        .iter()
        .map(|one| (one.state, one.day_count, one.reason.as_deref()))
        .collect();
    assert_eq!(
        told,
        [
            (Confirmed, i32::try_from(all.len()).ok(), None),
            (
                Dismissed,
                i32::try_from(all.len()).ok(),
                Some("synthetic private reason")
            ),
        ]
    );
    assert_eq!(done.requests[0].last_day, Some(day(2026, 12, 10)));
    assert!(!warned(&settlement(&w, id).await, MISSING));
    assert_eq!(listed(&w, &[Confirmed, Dismissed]).await, [id]);
    refused(
        &ask(&w, id).await.unwrap_err(),
        ErrorCode::Conflict,
        "state",
        "NOTHING_TO_REVIEW",
    );

    // The owner was told of both requests, whoever asked was not. The audit log has no reason.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for (who, count) in [(w.owner, 2), (w.hr, 0)] {
        let found: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM notifications WHERE kind = 'SETTLEMENT_SHEET_WAITING' AND entity_id = $1 \
             AND recipient_membership_id = $2",
        )
        .bind(id)
        .bind(who.membership_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(found, count);
    }
    let text: String = sqlx::query_scalar(
        "SELECT string_agg(to_jsonb(e)::text, ' ') FROM audit_events e WHERE action LIKE 'eos.settlement.sheet_%'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert!(text.contains("sheet_dismiss") && text.contains("sheet_confirm"));
    assert!(!text.contains("private reason"));
}

/// The condition of the company: the system asks for the sheet, and nothing is sent before it is decided, either way. Without the condition it
/// is sent and says so.
#[tokio::test]
async fn the_condition_stops_the_sending_until_the_days_are_decided() {
    let w = world().await;
    need_sheet(&w, true, 0).await;
    let worker = employee(&w, "S910", "INDEFINITE").await;
    let made = settle(&w, worker, TerminationType::ContractEnd).await;
    let id = made.id;
    let stopped = |error: AppError, code: &str| {
        refused(&error, ErrorCode::Conflict, "attendance_sheet", code);
    };
    // The system asked when it was made, because of whoever made it: he does not decide it.
    assert_eq!(made.attendance_sheet.state, SettlementSheetState::Pending);
    let asked = read(&w, &w.hr, id).await.unwrap();
    assert!(asked.required && asked.requests[0].by_system && !asked.may_decide);
    assert!(read(&w, &w.owner, id).await.unwrap().may_decide);
    stopped(submit(&w, id).await.unwrap_err(), MISSING);
    // Once: a recalculation does not ask again, nor can HR.
    let same = RecalculateInput::default();
    settlements::recalculate(&w.eos, &caller(&w.hr), &meta(), id, &same)
        .await
        .unwrap();
    assert_eq!(read(&w, &w.hr, id).await.unwrap().requests.len(), 1);
    refused(
        &ask(&w, id).await.unwrap_err(),
        ErrorCode::Conflict,
        "state",
        "SHEET_PENDING",
    );
    // Dismissed it stops nothing any more.
    let beside = employee(&w, "S912", "INDEFINITE").await;
    let beside = settle(&w, beside, TerminationType::ContractEnd).await.id;
    dismiss(&w, &w.owner, beside).await.unwrap();
    let sent = submit(&w, beside).await.unwrap();
    assert_eq!(sent.status, SettlementStatus::PendingApproval);
    assert!(warned(&settlement(&w, beside).await, "ATTENDANCE_LEFT_OUT"));

    dismiss(&w, &w.owner, id).await.unwrap();
    let asked = ask(&w, id).await.unwrap();
    confirm(&w, &w.owner, id, &asked.days_key).await.unwrap();
    // A day recorded otherwise since: the draft needs a new review.
    punch(&w, worker).await;
    let now = settlement(&w, id).await;
    assert!(warned(&now, CHANGED) && !warned(&now, MISSING));
    assert!(now.attendance_sheet.changed);
    stopped(submit(&w, id).await.unwrap_err(), CHANGED);
    let asked = ask(&w, id).await.unwrap();
    confirm(&w, &w.owner, id, &asked.days_key).await.unwrap();
    // Another last working day is another sheet.
    let earlier = RecalculateInput {
        termination_type: None,
        last_working_day: Some(day(2026, 12, 8)),
    };
    let moved = settlements::recalculate(&w.eos, &caller(&w.hr), &meta(), id, &earlier)
        .await
        .unwrap();
    // No decision fits these days, so the system asked again.
    assert_eq!(moved.attendance_sheet.state, SettlementSheetState::Pending);
    stopped(submit(&w, id).await.unwrap_err(), MISSING);
    let asked = read(&w, &w.hr, id).await.unwrap();
    confirm(&w, &w.owner, id, &asked.days_key).await.unwrap();
    let sent = submit(&w, id).await.unwrap();
    assert_eq!(sent.status, SettlementStatus::PendingApproval);

    // Off: it says what is missing and is sent.
    need_sheet(&w, false, 1).await;
    let other = employee(&w, "S911", "INDEFINITE").await;
    let free = settle(&w, other, TerminationType::ContractEnd).await.id;
    submit(&w, free).await.unwrap();
    assert!(warned(&settlement(&w, free).await, MISSING));
}

/// What changes after the sending takes nothing back: whoever decides it reads it, and a paid settlement says nothing any more.
#[tokio::test]
async fn a_change_after_the_sending_is_said_until_it_is_paid() {
    let w = world().await;
    need_sheet(&w, true, 0).await;
    let worker = employee(&w, "S920", "INDEFINITE").await;
    let id = settle(&w, worker, TerminationType::ContractEnd).await.id;
    let asked = read(&w, &w.hr, id).await.unwrap();
    confirm(&w, &w.owner, id, &asked.days_key).await.unwrap();
    submit(&w, id).await.unwrap();
    punch(&w, worker).await;
    let waiting = settlement(&w, id).await;
    assert_eq!(waiting.status, SettlementStatus::PendingApproval);
    assert_eq!(
        waiting.attendance_sheet.state,
        SettlementSheetState::Confirmed
    );
    assert!(warned(&waiting, CHANGED));
    // Asked for again only as a draft.
    refused(
        &ask(&w, id).await.unwrap_err(),
        ErrorCode::Conflict,
        "status",
        "NOT_DRAFT",
    );
    run(
        &w,
        "UPDATE eos_settlements SET status = 'CONFIRMED', confirmed_at = now() WHERE tenant_id = $1 AND id = $2",
        id,
    )
    .await;
    assert!(warned(&settlement(&w, id).await, CHANGED));
    let paid = SettlementPaymentInput {
        paid_on: day(2026, 12, 11),
        method: PayoutMethod::BankTransfer,
        reference: Some("TRF-9".to_owned()),
        method_reason: None,
        payee_note: None,
        idempotency_key: Uuid::now_v7(),
    };
    settlement_payments::record(&w.eos, &caller(&w.hr), &meta(), id, &paid)
        .await
        .unwrap();
    assert!(!warned(&settlement(&w, id).await, CHANGED));
}

/// Days of a confirmed monthly sheet are reviewed already, also of one without effect. What its closing day left out is not.
#[tokio::test]
async fn days_of_a_confirmed_monthly_sheet_need_no_review() {
    let w = world().await;
    need_sheet(&w, true, 0).await;
    monthly_sheet(&w, day(2026, 11, 1), day(2026, 11, 30)).await;
    let worker = employee(&w, "S930", "INDEFINITE").await;
    let id = settle(&w, worker, TerminationType::ContractEnd).await.id;
    let shown = read(&w, &w.hr, id).await.unwrap();
    assert_eq!(
        dates(&shown),
        every_day(day(2026, 12, 1), day(2026, 12, 10))
    );
    let asked = shown;
    confirm(&w, &w.owner, id, &asked.days_key).await.unwrap();

    // The month is confirmed up to the 5th: those days went to its sheet, and the review of the others stands.
    monthly_sheet(&w, day(2026, 12, 1), day(2026, 12, 5)).await;
    let shown = read(&w, &w.hr, id).await.unwrap();
    assert_eq!(
        dates(&shown),
        every_day(day(2026, 12, 6), day(2026, 12, 10))
    );
    assert!(shown.satisfied && !shown.changed);

    // Nobody has to ask when no day is left.
    let other = employee(&w, "S931", "INDEFINITE").await;
    let input = SettlementInput {
        employee_id: other,
        termination_type: TerminationType::ContractEnd,
        last_working_day: day(2026, 12, 5),
        note: None,
    };
    let none = settlements::create(&w.eos, &caller(&w.hr), &meta(), &input)
        .await
        .unwrap()
        .id;
    let shown = read(&w, &w.hr, none).await.unwrap();
    assert!(shown.days.is_empty() && shown.satisfied && !shown.may_ask);
    refused(
        &ask(&w, none).await.unwrap_err(),
        ErrorCode::Conflict,
        "state",
        "NOTHING_TO_REVIEW",
    );
    submit(&w, none).await.unwrap();
}

/// q1113-1: a monthly sheet that waits for its approval is not confirmed yet, as for pay. Approved it is, opened it is no more.
#[tokio::test]
async fn a_monthly_sheet_under_review_confirms_nothing() {
    let w = world().await;
    need_sheet(&w, true, 0).await;
    let worker = employee(&w, "S932", "INDEFINITE").await;
    let id = settle(&w, worker, TerminationType::ContractEnd).await.id;
    let beside = employee(&w, "S939", "INDEFINITE").await;
    let beside = settle(&w, beside, TerminationType::ContractEnd).await.id;
    let all = every_day(day(2026, 11, 1), day(2026, 12, 10));
    assert_eq!(dates(&read(&w, &w.hr, id).await.unwrap()), all);
    // Any request will do: only whether it still waits counts here.
    let other = employee(&w, "S933", "INDEFINITE").await;
    need_sheet(&w, false, 1).await;
    let sent = settle(&w, other, TerminationType::ContractEnd).await.id;
    let request = submit(&w, sent).await.unwrap().approval_request_id;
    need_sheet(&w, true, 2).await;
    let november = (day(2026, 11, 1), day(2026, 11, 30));
    let december = (day(2026, 12, 1), day(2026, 12, 31));
    let first = sheet_of(&w, november, request, &[]).await;
    sheet_of(&w, december, None, &[]).await;
    let shown = read(&w, &w.hr, id).await.unwrap();
    assert_eq!(
        dates(&shown),
        every_day(day(2026, 11, 1), day(2026, 11, 30))
    );
    assert!(!shown.satisfied);
    refused(
        &submit(&w, id).await.unwrap_err(),
        ErrorCode::Conflict,
        "attendance_sheet",
        MISSING,
    );
    // Approved.
    let set = async |sql: &'static str| run(&w, sql, first).await;
    set("UPDATE time_sheets SET review_pending = false WHERE tenant_id = $1 AND id = $2").await;
    assert!(read(&w, &w.hr, id).await.unwrap().satisfied);
    submit(&w, id).await.unwrap();
    // Rejected or opened again: no version is in force.
    set("UPDATE time_sheets SET current_version_id = NULL WHERE tenant_id = $1 AND id = $2").await;
    assert_eq!(
        dates(&read(&w, &w.hr, beside).await.unwrap()),
        dates(&shown)
    );
    refused(
        &submit(&w, beside).await.unwrap_err(),
        ErrorCode::Conflict,
        "attendance_sheet",
        MISSING,
    );
}

/// q1113-2: a sheet that was confirmed before he was entered looked at nothing of his.
#[tokio::test]
async fn a_confirmed_sheet_covers_only_those_it_knew() {
    let w = world().await;
    let known = employee(&w, "S934", "INDEFINITE").await;
    let later = employee(&w, "S935", "INDEFINITE").await;
    sheet_of(
        &w,
        (day(2026, 11, 1), day(2026, 11, 30)),
        None,
        &[(known, true)],
    )
    .await;
    let mut shown = Vec::new();
    for worker in [known, later] {
        let id = settle(&w, worker, TerminationType::ContractEnd).await.id;
        shown.push(dates(&read(&w, &w.hr, id).await.unwrap()));
    }
    assert_eq!(shown[0], every_day(day(2026, 12, 1), day(2026, 12, 10)));
    assert_eq!(shown[1], every_day(day(2026, 11, 1), day(2026, 12, 10)));
}

/// q1113-8: the sheet of the legal entity was confirmed while he stood on the one of a pay group, and he left that group before its
/// sheet was confirmed: his days stand on none.
#[tokio::test]
async fn whoever_left_a_pay_group_before_its_sheet_was_confirmed_is_reviewed() {
    let w = world().await;
    let worker = employee(&w, "S937", "INDEFINITE").await;
    let other = employee(&w, "S938", "INDEFINITE").await;
    let november = (day(2026, 11, 1), day(2026, 11, 30));
    sheet_of(&w, november, None, &[(other, true), (worker, false)]).await;
    let id = settle(&w, worker, TerminationType::ContractEnd).await.id;
    assert_eq!(
        dates(&read(&w, &w.hr, id).await.unwrap()),
        every_day(day(2026, 11, 1), day(2026, 12, 10))
    );
}

/// q1113-3: a run that was locked on 25 November paid the days after that before they had been.
#[tokio::test]
async fn days_paid_before_they_had_been_are_reviewed() {
    let w = world().await;
    let worker = employee(&w, "S936", "INDEFINITE").await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let run: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end, created_by_membership_id) \
         VALUES ($1, $2, DATE '2026-11-01', DATE '2026-11-30', $3) RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.entity)
    .bind(w.hr.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO payroll_payslips (tenant_id, run_id, employee_id, employee_code, days_in_period, employed_days, gross_amount, \
         deduction_amount, net_amount, employer_contribution, lines, facts) \
         VALUES ($1, $2, $3, 'S936', 30, 30, 100, 0, 100, 0, '[]', '{}')",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(run)
    .bind(worker)
    .execute(&mut *tx)
    .await
    .unwrap();
    for status in ["CALCULATED", "REVIEWED", "APPROVED", "LOCKED"] {
        sqlx::query(
            "UPDATE payroll_runs SET status = $2, \
             locked_at = CASE WHEN $2 = 'LOCKED' THEN TIMESTAMPTZ '2026-11-25T10:00:00+03' END WHERE id = $1",
        )
        .bind(run)
        .bind(status)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    let id = settle(&w, worker, TerminationType::ContractEnd).await.id;
    assert_eq!(
        dates(&read(&w, &w.hr, id).await.unwrap()),
        every_day(day(2026, 11, 25), day(2026, 12, 10))
    );
}

/// T-0288 S2d: a run was sent without a monthly sheet that is open to this day. The settlement says so, and once the sheet is confirmed what
/// it changed; nobody calculates the settlement again for it. It stops nothing.
#[tokio::test]
async fn a_sheet_that_is_open_after_its_run_was_sent_is_said() {
    use eos::open_attendance::{DIFFERENCES_OPEN, PAID_WITHOUT_SHEET, UnconfirmedSheet};
    let w = world().await;
    let worker = employee(&w, "S939", "INDEFINITE").await;
    let id = settle(&w, worker, TerminationType::ContractEnd).await.id;
    let before = settlement(&w, id).await;
    assert!(before.unconfirmed_sheets.is_empty() && !warned(&before, PAID_WITHOUT_SHEET));
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let run: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end, created_by_membership_id) \
         VALUES ($1, $2, DATE '2026-11-01', DATE '2026-11-30', $3) RETURNING id",
    )
    .bind(t)
    .bind(w.entity)
    .bind(w.hr.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO payroll_payslips (tenant_id, run_id, employee_id, employee_code, days_in_period, employed_days, gross_amount, \
         deduction_amount, net_amount, employer_contribution, lines, facts) \
         VALUES ($1, $2, $3, 'S939', 30, 30, 100, 0, 100, 0, '[]', $4)",
    )
    .bind(t)
    .bind(run)
    .bind(worker)
    .bind(serde_json::json!({ "attendance": { "sheets": [
        { "legal_entity_id": w.entity, "pay_group_id": null, "version_id": null },
    ] } }))
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE payroll_runs SET status = 'CALCULATED', attendance_accepted_at = now(), attendance_accepted_by_membership_id = $2, \
         attendance_accepted_people = 1, attendance_accepted_check = 'synthetic' WHERE id = $1",
    )
    .bind(run)
    .bind(w.hr.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE payroll_runs SET status = 'REVIEWED' WHERE id = $1")
        .bind(run)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let open = settlement(&w, id).await;
    assert!(warned(&open, PAID_WITHOUT_SHEET) && !warned(&open, DIFFERENCES_OPEN));
    let wanted = UnconfirmedSheet {
        month: "2026-11".to_owned(),
        legal_entity_id: w.entity,
        pay_group_id: None,
        run_id: run,
        from: day(2026, 11, 1),
        to: day(2026, 11, 30),
    };
    assert_eq!(open.unconfirmed_sheets, [wanted]);
    assert_eq!(open.attendance_differences, None);

    let november = (day(2026, 11, 1), day(2026, 11, 30));
    let sheet = sheet_of(&w, november, None, &[(worker, true)]).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO time_sheet_differences (tenant_id, version_id, employee_id, work_date, cause, day_before, day_after) \
         SELECT $1, current_version_id, $2, DATE '2026-11-08', 'PUNCH', NULL, $4 FROM time_sheets WHERE id = $3",
    )
    .bind(t)
    .bind(worker)
    .bind(sheet)
    .bind(super::settlement_attendance::absent())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let confirmed = settlement(&w, id).await;
    assert!(!warned(&confirmed, PAID_WITHOUT_SHEET) && warned(&confirmed, DIFFERENCES_OPEN));
    assert!(confirmed.unconfirmed_sheets.is_empty());
    // This payslip keeps no prices, so the day has no amount.
    let sum = confirmed.attendance_differences.unwrap();
    assert_eq!((sum.count, sum.without_amount), (1, 1));
    assert_eq!(confirmed.net_amount, before.net_amount);
}

/// A pay group that counts to the 25th: his days stand on two of its sheets, each of them here once. It had no run yet, so December
/// begins on the first and the last five days of November stand on no sheet: they are reviewed here all the same.
#[tokio::test]
async fn a_pay_group_with_a_cut_off_day_loses_no_day() {
    let mut w = world().await;
    let worker = employee(&w, "S940", "INDEFINITE").await;
    let id = settle(&w, worker, TerminationType::ContractEnd).await.id;
    let all = dates(&read(&w, &w.hr, id).await.unwrap());
    run(
        &w,
        "UPDATE payroll_pay_groups SET cutoff_day = 25 WHERE tenant_id = $1 AND $2::uuid IS NOT NULL",
        id,
    )
    .await;
    assert_eq!(dates(&read(&w, &w.hr, id).await.unwrap()), all);

    // q1113-9: its first run is the one of December, from the 1st to the 25th. What no run counted before it is here as well.
    w.eos = Eos::new(
        w.db.app_user().clone(),
        Arc::new(FakeClock::new(
            Utc.with_ymd_and_hms(2026, 12, 29, 9, 0, 0).unwrap(),
        )),
    );
    let worker = employee(&w, "S941", "INDEFINITE").await;
    // q1113-12: his payslip says nothing of attendance, so the days of the run are his.
    let silent = employee(&w, "S944", "INDEFINITE").await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let t = *w.tenant.tenant_id.as_uuid();
    let paid: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end, created_by_membership_id) \
         VALUES ($1, $2, DATE '2026-12-01', DATE '2026-12-31', $3) RETURNING id",
    )
    .bind(t)
    .bind(w.entity)
    .bind(w.hr.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    for (employee, code, facts) in [
        (
            worker,
            "S941",
            serde_json::json!({ "attendance": { "window": { "from": "2026-12-01", "to": "2026-12-25" } } }),
        ),
        (silent, "S944", serde_json::json!({})),
    ] {
        sqlx::query(
            "INSERT INTO payroll_payslips (tenant_id, run_id, employee_id, employee_code, days_in_period, employed_days, gross_amount, \
             deduction_amount, net_amount, employer_contribution, lines, facts) \
             VALUES ($1, $2, $3, $4, 31, 31, 100, 0, 100, 0, '[]', $5)",
        )
        .bind(t)
        .bind(paid)
        .bind(employee)
        .bind(code)
        .bind(facts)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    for step in [
        "UPDATE payroll_runs SET window_from = DATE '2026-12-01', window_to = DATE '2026-12-25' WHERE id = $1",
        "UPDATE payroll_runs SET status = 'CALCULATED' WHERE id = $1",
        "UPDATE payroll_runs SET status = 'REVIEWED' WHERE id = $1",
        "UPDATE payroll_runs SET status = 'APPROVED' WHERE id = $1",
        "UPDATE payroll_runs SET status = 'LOCKED', locked_at = TIMESTAMPTZ '2026-12-26T10:00:00+03' WHERE id = $1",
    ] {
        sqlx::query(step)
            .bind(paid)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    let mut wanted = every_day(day(2026, 11, 1), day(2026, 11, 30));
    wanted.extend(every_day(day(2026, 12, 26), day(2026, 12, 28)));
    for employee_id in [worker, silent] {
        let input = SettlementInput {
            employee_id,
            termination_type: TerminationType::ContractEnd,
            last_working_day: day(2026, 12, 28),
            note: None,
        };
        let id = settlements::create(&w.eos, &caller(&w.hr), &meta(), &input)
            .await
            .unwrap()
            .id;
        assert_eq!(dates(&read(&w, &w.hr, id).await.unwrap()), wanted);
    }
}

/// q1113-11: the sheet was confirmed to the 20th and its other days were judged later. He belongs to another sheet since; they stay looked at.
#[tokio::test]
async fn days_judged_after_the_closing_day_are_not_reviewed_again() {
    let w = world().await;
    let worker = employee(&w, "S945", "INDEFINITE").await;
    let id = settle(&w, worker, TerminationType::ContractEnd).await.id;
    let closed = (day(2026, 11, 1), day(2026, 11, 20));
    let sheet = sheet_of(&w, closed, None, &[(worker, true)]).await;
    run(
        &w,
        "UPDATE time_sheets SET later_days_version_id = current_version_id WHERE tenant_id = $1 AND id = $2",
        sheet,
    )
    .await;
    let december = every_day(day(2026, 12, 1), day(2026, 12, 10));
    assert_eq!(dates(&read(&w, &w.hr, id).await.unwrap()), december);
    run(
        &w,
        "UPDATE payroll_pay_groups SET cutoff_day = 25 WHERE tenant_id = $1 AND $2::uuid IS NOT NULL",
        id,
    )
    .await;
    assert_eq!(dates(&read(&w, &w.hr, id).await.unwrap()), december);
}

/// q1127-2: he moved to another legal entity on the 25th. The sheet of the first one was confirmed to the 20th and its other days were
/// judged later: those are his to the 24th, and nobody looked at the days of the second one.
#[tokio::test]
async fn days_judged_by_the_legal_entity_he_left_are_his_until_he_moved() {
    let w = world().await;
    let worker = employee(&w, "S946", "INDEFINITE").await;
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let other: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة أخرى', 'Other') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    // As `people::employees::update` writes a move.
    sqlx::query(
        "INSERT INTO employment_events (tenant_id, employee_id, event_type, effective_date, changes) \
         VALUES ($1, $2, 'TRANSFER', DATE '2026-11-25', jsonb_build_array(jsonb_build_object('field', 'legal_entity_id', \
         'before', $3::uuid, 'after', $4::uuid)))",
    )
    .bind(t)
    .bind(worker)
    .bind(w.entity)
    .bind(other)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE employees SET legal_entity_id = $2 WHERE id = $1")
        .bind(worker)
        .bind(other)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let closed = (day(2026, 11, 1), day(2026, 11, 20));
    let sheet = sheet_of(&w, closed, None, &[(worker, true)]).await;
    run(
        &w,
        "UPDATE time_sheets SET later_days_version_id = current_version_id WHERE tenant_id = $1 AND id = $2",
        sheet,
    )
    .await;
    let id = settle(&w, worker, TerminationType::ContractEnd).await.id;
    assert_eq!(
        dates(&read(&w, &w.hr, id).await.unwrap()),
        every_day(day(2026, 11, 25), day(2026, 12, 10))
    );
}

/// q1113-10: his days stand on a sheet that waits for its approval, and he belongs to another one meanwhile. Nobody confirmed them.
#[tokio::test]
async fn days_of_a_sheet_under_review_are_shown_when_he_is_on_it_no_more() {
    let w = world().await;
    let worker = employee(&w, "S942", "INDEFINITE").await;
    let other = employee(&w, "S943", "INDEFINITE").await;
    let sent = settle(&w, other, TerminationType::ContractEnd).await.id;
    let request = submit(&w, sent).await.unwrap().approval_request_id;
    let id = settle(&w, worker, TerminationType::ContractEnd).await.id;
    let november = (day(2026, 11, 1), day(2026, 11, 30));
    let sheet = sheet_of(&w, november, request, &[(worker, true)]).await;
    // From now on the sheets of his pay group are others than the one of the legal entity.
    run(
        &w,
        "UPDATE payroll_pay_groups SET cutoff_day = 25 WHERE tenant_id = $1 AND $2::uuid IS NOT NULL",
        id,
    )
    .await;
    assert_eq!(
        dates(&read(&w, &w.hr, id).await.unwrap()),
        every_day(day(2026, 11, 1), day(2026, 12, 10))
    );
    run(
        &w,
        "UPDATE time_sheets SET review_pending = false WHERE tenant_id = $1 AND id = $2",
        sheet,
    )
    .await;
    assert_eq!(
        dates(&read(&w, &w.hr, id).await.unwrap()),
        every_day(day(2026, 12, 1), day(2026, 12, 10))
    );
}

/// A last working day that is not over: it can be asked for, not confirmed.
#[tokio::test]
async fn nothing_is_confirmed_before_the_last_day_is_over() {
    let w = world().await;
    let worker = employee(&w, "S950", "INDEFINITE").await;
    let input = SettlementInput {
        employee_id: worker,
        termination_type: TerminationType::ContractEnd,
        last_working_day: day(2026, 12, 20),
        note: None,
    };
    let id = settlements::create(&w.eos, &caller(&w.hr), &meta(), &input)
        .await
        .unwrap()
        .id;
    let asked = ask(&w, id).await.unwrap();
    assert!(!asked.days_over);
    refused(
        &confirm(&w, &w.owner, id, &asked.days_key)
            .await
            .unwrap_err(),
        ErrorCode::Conflict,
        "days",
        "NOT_OVER",
    );
}

/// An old page confirms nothing, and of two who press at once one wins.
#[tokio::test]
async fn what_was_not_shown_is_not_confirmed_and_one_of_two_wins() {
    let w = world().await;
    let worker = employee(&w, "S960", "INDEFINITE").await;
    let id = settle(&w, worker, TerminationType::ContractEnd).await.id;
    let asked = ask(&w, id).await.unwrap();
    punch(&w, worker).await;
    refused(
        &confirm(&w, &w.owner, id, &asked.days_key)
            .await
            .unwrap_err(),
        ErrorCode::Conflict,
        "days_key",
        "DAYS_CHANGED",
    );
    let now = read(&w, &w.owner, id).await.unwrap();
    // q1113-6: HR asked for it, so somebody else confirms it.
    assert!(!read(&w, &w.hr, id).await.unwrap().may_decide && now.may_decide);
    for error in [
        confirm(&w, &w.hr, id, &now.days_key).await,
        dismiss(&w, &w.hr, id).await,
    ] {
        refused(
            &error.unwrap_err(),
            ErrorCode::Conflict,
            "member",
            "PREPARED_THE_SHEET",
        );
    }
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let second = member_with_role(migrator, app, w.tenant, DefaultRole::HrAdmin).await;
    let (one, two) = tokio::join!(
        confirm(&w, &w.owner, id, &now.days_key),
        confirm(&w, &second, id, &now.days_key)
    );
    let (won, lost) = if one.is_ok() { (one, two) } else { (two, one) };
    assert_eq!(won.unwrap().state, SettlementSheetState::Confirmed);
    assert_eq!(read(&w, &w.hr, id).await.unwrap().requests.len(), 1);
    refused(
        &lost.unwrap_err(),
        ErrorCode::Conflict,
        "state",
        "NOT_PENDING",
    );
    // The database keeps it: a decided one never changes, and two never wait at once.
    let sql = "UPDATE eos_settlement_sheets SET state = 'PENDING' WHERE tenant_id = $1 AND settlement_id = $2 AND $3::uuid IS NOT NULL";
    assert_eq!(sqlstate_of(&w, sql, id).await.as_deref(), Some("23514"));
}

/// Nobody confirms his own days, the account owner excepted. When nobody else can, one person who may read them gets the request.
#[tokio::test]
async fn nobody_reviews_himself_and_nothing_gets_stuck() {
    let w = world().await;
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let himself = employee(&w, "S970", "INDEFINITE").await;
    became_employee(&w, himself, &w.hr).await;
    let input = SettlementInput {
        employee_id: himself,
        termination_type: TerminationType::ContractEnd,
        last_working_day: day(2026, 12, 10),
        note: None,
    };
    let his = settlements::create(&w.eos, &caller(&w.owner), &meta(), &input)
        .await
        .unwrap()
        .id;
    let asked = sheets::ask(&w.eos, &caller(&w.owner), &meta(), his)
        .await
        .unwrap();
    let own = confirm(&w, &w.hr, his, &asked.days_key).await.unwrap_err();
    refused(
        &own,
        ErrorCode::ValidationFailed,
        "settlement_id",
        "OWN_SETTLEMENT",
    );
    assert!(!read(&w, &w.hr, his).await.unwrap().may_decide);
    let to = |employee_id| SettlementSheetHandOverInput { employee_id };
    let admin = member_with_role(migrator, app, w.tenant, DefaultRole::HrAdmin).await;
    let officer = employee(&w, "S971", "INDEFINITE").await;
    became_employee(&w, officer, &w.officer).await;
    let hand = async |who: &Principal, employee| {
        sheets::hand_over(&w.eos, &caller(who), &meta(), his, &to(employee)).await
    };
    // Somebody can: nothing to hand over.
    let error = hand(&admin, officer).await.unwrap_err();
    refused(&error, ErrorCode::Conflict, "state", "HAS_REVIEWER");

    // Now only the leaver may confirm attendance; somebody manages settlements and no attendance.
    let manager_role = "synthetic_settlements";
    role_with(
        &w,
        manager_role,
        &["eos.settlement.read", "eos.settlement.manage"],
    )
    .await;
    let manager = member(migrator, app, w.tenant, &[(manager_role, DataScope::All)]).await;
    for gone in [&w.owner, &admin] {
        access::testing::set_membership_status(app, gone, "suspended").await;
    }
    let stuck = read(&w, &manager, his).await.unwrap();
    assert!(stuck.no_reviewer && stuck.may_hand_over && !stuck.may_decide);
    let shown = settlements::get(&w.eos, &caller(&manager), his)
        .await
        .unwrap();
    assert!(warned(&shown, "NO_SHEET_REVIEWER"));
    let without_user = employee(&w, "S972", "INDEFINITE").await;
    for (employee, code) in [
        (himself, "IS_LEAVER"),
        (without_user, "NO_USER"),
        (Uuid::now_v7(), "NOT_FOUND"),
    ] {
        let error = hand(&manager, employee).await.unwrap_err();
        refused(&error, ErrorCode::ValidationFailed, "employee_id", code);
    }
    // The officer reads attendance and may not confirm it: this one he may now.
    let key = stuck.days_key;
    let error = confirm(&w, &w.officer, his, &key).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let handed = hand(&manager, officer).await.unwrap();
    assert!(!handed.no_reviewer);
    assert_eq!(
        handed.requests[0]
            .handed_to
            .as_ref()
            .map(|one| one.employee_code.as_str()),
        Some("S971")
    );
    let done = confirm(&w, &w.officer, his, &key).await.unwrap();
    assert_eq!(done.state, SettlementSheetState::Confirmed);
}

/// q1113-6: only whoever asked can confirm attendance: it is handed to somebody else, never to himself. The account owner asks and confirms.
#[tokio::test]
async fn whoever_asked_hands_it_to_another_person() {
    let w = world().await;
    let worker = employee(&w, "S973", "INDEFINITE").await;
    let id = settle(&w, worker, TerminationType::ContractEnd).await.id;
    let asker = employee(&w, "S974", "INDEFINITE").await;
    became_employee(&w, asker, &w.hr).await;
    let officer = employee(&w, "S975", "INDEFINITE").await;
    became_employee(&w, officer, &w.officer).await;
    let asked = ask(&w, id).await.unwrap();
    assert!(!asked.no_reviewer, "the owner can");
    let app = w.db.app_user();
    access::testing::set_membership_status(app, &w.owner, "suspended").await;
    let alone = read(&w, &w.hr, id).await.unwrap();
    assert!(alone.no_reviewer && alone.may_hand_over && !alone.may_decide);
    let hand = async |employee_id| {
        let input = SettlementSheetHandOverInput { employee_id };
        sheets::hand_over(&w.eos, &caller(&w.hr), &meta(), id, &input).await
    };
    refused(
        &hand(asker).await.unwrap_err(),
        ErrorCode::ValidationFailed,
        "employee_id",
        "PREPARED_THE_SHEET",
    );
    assert!(!hand(officer).await.unwrap().no_reviewer);
    confirm(&w, &w.officer, id, &asked.days_key).await.unwrap();

    access::testing::set_membership_status(app, &w.owner, "active").await;
    let other = employee(&w, "S976", "INDEFINITE").await;
    let own = settle(&w, other, TerminationType::ContractEnd).await.id;
    let asked = sheets::ask(&w.eos, &caller(&w.owner), &meta(), own)
        .await
        .unwrap();
    assert!(asked.may_decide);
    confirm(&w, &w.owner, own, &asked.days_key).await.unwrap();
}

/// Who may neither read settlements nor confirm this person's attendance learns nothing; another company finds nothing.
#[tokio::test]
async fn the_sheet_follows_the_rights() {
    let w = world().await;
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let worker = employee(&w, "S980", "INDEFINITE").await;
    let id = settle(&w, worker, TerminationType::ContractEnd).await.id;
    role_with(&w, "synthetic_reviewer", &["time.sheet.confirm"]).await;
    let all = [("synthetic_reviewer", DataScope::All)];
    let reviewer = member(migrator, app, w.tenant, &all).await;
    let plain = member_with_role(migrator, app, w.tenant, DefaultRole::Employee).await;
    // Before anybody asked, who confirms attendance does not learn who leaves.
    for id in [id, Uuid::now_v7()] {
        for who in [&reviewer, &plain] {
            let error = read(&w, who, id).await.unwrap_err();
            assert_eq!(error.code, ErrorCode::Forbidden);
        }
    }
    let error = read(&w, &w.stranger, id).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    for error in [
        sheets::ask(&w.eos, &caller(&w.officer), &meta(), id).await,
        sheets::ask(&w.eos, &caller(&reviewer), &meta(), id).await,
    ] {
        assert_eq!(error.unwrap_err().code, ErrorCode::Forbidden);
    }
    let asked = ask(&w, id).await.unwrap();
    assert!(read(&w, &reviewer, id).await.unwrap().may_decide);
    for who in [&plain, &w.officer] {
        let error = confirm(&w, who, id, &asked.days_key).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden);
    }
    let error = confirm(&w, &w.stranger, id, &asked.days_key).await;
    assert_eq!(error.unwrap_err().code, ErrorCode::NotFound);
    // q1113-5: that right does not open his own sheet.
    became_employee(&w, worker, &reviewer).await;
    let error = read(&w, &reviewer, id).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    became_employee(&w, worker, &plain).await;
    confirm(&w, &reviewer, id, &asked.days_key).await.unwrap();
}

/// One confirms and one dismisses at the same moment: one of them wins, and the settlement says that one.
#[tokio::test]
async fn of_a_confirmation_and_a_dismissal_at_once_one_stands() {
    let w = world().await;
    let worker = employee(&w, "S961", "INDEFINITE").await;
    let id = settle(&w, worker, TerminationType::ContractEnd).await.id;
    let asked = ask(&w, id).await.unwrap();
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let second = member_with_role(migrator, app, w.tenant, DefaultRole::HrAdmin).await;
    let (yes, no) = tokio::join!(
        confirm(&w, &w.owner, id, &asked.days_key),
        dismiss(&w, &second, id)
    );
    assert_ne!(yes.is_ok(), no.is_ok());
    let state = settlement(&w, id).await.attendance_sheet;
    assert_eq!(state.left_out.is_some(), no.is_ok());
    let lost = yes.err().or(no.err()).unwrap();
    refused(&lost, ErrorCode::Conflict, "state", "NOT_PENDING");
}

/// A dismissal from before 0190 kept no days and meant "not now": nothing is left out, it stops what it stopped, and it can be asked for
/// again. The history keeps it.
#[tokio::test]
async fn a_dismissal_from_before_leaves_nothing_out() {
    let w = world().await;
    let worker = employee(&w, "S962", "INDEFINITE").await;
    let id = settle(&w, worker, TerminationType::ContractEnd).await.id;
    ask(&w, id).await.unwrap();
    run(
        &w,
        "UPDATE eos_settlement_sheets SET state = 'DISMISSED', reason = 'Synthetic', decided_at = now(), \
                decided_by_membership_id = (SELECT id FROM user_memberships WHERE tenant_id = $1 ORDER BY id LIMIT 1) \
         WHERE tenant_id = $1 AND settlement_id = $2",
        id,
    )
    .await;
    let shown = settlement(&w, id).await;
    assert_eq!(
        shown.attendance_sheet,
        eos::settlement_sheets::SettlementSheet::default()
    );
    assert!(warned(&shown, MISSING) && !warned(&shown, "ATTENDANCE_LEFT_OUT"));
    assert_eq!(listed(&w, &[SettlementSheetState::NotAsked]).await, [id]);
    let sheet = read(&w, &w.hr, id).await.unwrap();
    assert!(sheet.may_ask && !sheet.satisfied && sheet.left_out.is_none());
    assert_eq!(
        (sheet.requests[0].state, sheet.requests[0].day_count),
        (SettlementSheetState::Dismissed, None)
    );
    // With the condition it still stops the sending; the next recalculation asks.
    need_sheet(&w, true, 0).await;
    refused(
        &submit(&w, id).await.unwrap_err(),
        ErrorCode::Conflict,
        "attendance_sheet",
        MISSING,
    );
    let after = settlements::recalculate(
        &w.eos,
        &caller(&w.hr),
        &meta(),
        id,
        &RecalculateInput::default(),
    )
    .await
    .unwrap();
    assert_eq!(after.attendance_sheet.state, SettlementSheetState::Pending);
}

/// Whoever left the attendance out does not approve the settlement. When nobody else can, the settlement says so.
#[tokio::test]
async fn whoever_dismissed_the_sheet_does_not_approve() {
    const NOBODY: &str = "NO_FREE_APPROVER";
    let w = world().await;
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let second = member_with_role(migrator, app, w.tenant, DefaultRole::HrAdmin).await;
    let third = member_with_role(migrator, app, w.tenant, DefaultRole::HrAdmin).await;
    let first = employee(&w, "S963", "INDEFINITE").await;
    let first = settle(&w, first, TerminationType::ContractEnd).await.id;
    let request = submit(&w, first).await.unwrap().approval_request_id;
    // The company lets its HR admins approve.
    run(
        &w,
        "UPDATE approval_chains SET steps = replace(steps::text, '\"owner\"', '\"hr_admin\"')::jsonb, version = version + 1 \
         WHERE tenant_id = $1 AND request_type_id = (SELECT request_type_id FROM approval_requests WHERE id = $2)",
        request.unwrap(),
    )
    .await;
    let worker = employee(&w, "S964", "INDEFINITE").await;
    let id = settle(&w, worker, TerminationType::ContractEnd).await.id;
    ask(&w, id).await.unwrap();
    dismiss(&w, &second, id).await.unwrap();
    let sent = submit(&w, id).await.unwrap();
    assert!(!warned(&sent, NOBODY), "the third one can");
    let engine = &w.eos.approvals;
    let request = sent.approval_request_id.unwrap();
    let seen = approvals::requests::get(engine, &caller(&second), request)
        .await
        .unwrap();
    assert!(!seen.can_approve);
    let why = seen.request.approve_refusal.unwrap();
    assert_eq!(why.code, "PREPARED_THE_SETTLEMENT");
    let other = approvals::requests::get(engine, &caller(&third), request)
        .await
        .unwrap();
    assert!(other.can_approve);
    // A confirmation is no hand in the amounts: it counts what was recorded.
    access::testing::set_membership_status(app, &third, "suspended").await;
    assert!(warned(&settlement(&w, id).await, NOBODY));
    let worker = employee(&w, "S965", "INDEFINITE").await;
    let id = settle(&w, worker, TerminationType::ContractEnd).await.id;
    let asked = ask(&w, id).await.unwrap();
    confirm(&w, &second, id, &asked.days_key).await.unwrap();
    let sent = submit(&w, id).await.unwrap();
    assert!(!warned(&sent, NOBODY));
}

/// A role of the company with these permissions.
pub(super) async fn role_with(w: &World, code: &str, permissions: &[&str]) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let t = *w.tenant.tenant_id.as_uuid();
    let role: Uuid = sqlx::query_scalar(
        "INSERT INTO roles (tenant_id, code, name_ar, name_en) VALUES ($1, $2, 'دور تجريبي', 'Synthetic role') RETURNING id",
    )
    .bind(t)
    .bind(code)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    for permission in permissions {
        sqlx::query(
            "INSERT INTO role_permissions (tenant_id, role_id, permission_code) VALUES ($1, $2, $3)",
        )
        .bind(t)
        .bind(role)
        .bind(*permission)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
}
