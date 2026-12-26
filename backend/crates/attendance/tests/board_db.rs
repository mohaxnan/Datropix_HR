//! T-0256 S1 against a real PostgreSQL (TestDb): the daily issues board as each caller sees it, bulk
//! APPLY / WAIVE / UNDO written as decisions of the month sheet (one store, two views), a confirmed
//! month that refuses every action, "ready for payroll" marks, and another company's ids.
//! Synthetic data only; the company is the one of the month sheet tests (`sheet_world`).
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod sheet_world;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{DataScope, DefaultRole, Principal};
use attendance::sheet::{
    self, BoardFilter, ItemFilter, SheetBoard, SheetBoardAction, SheetBoardActionInput,
    SheetBoardActionResult, SheetBoardIssue, SheetBoardKind, SheetBoardOutcome,
    SheetBoardRefusalCode, SheetBoardRowInput, SheetBoardState, SheetDecisionCode,
    SheetDecisionInput, SheetItemState, SheetItemType, SheetReadyChange, SheetReadyDays,
    SheetReadyInput,
};
use audit::RequestMeta;
use kernel::{AppError, CivilDate, ErrorCode};
use uuid::Uuid;

use sheet_world::*;

// --- calls ----------------------------------------------------------------------------------------

async fn board_of(w: &World, who: &Principal, filter: BoardFilter) -> SheetBoard {
    sheet::board(
        &w.module,
        &caller(who),
        w.entity,
        MONTH,
        &filter,
        &page(200, None),
    )
    .await
    .unwrap()
}

async fn board(w: &World, who: &Principal) -> SheetBoard {
    board_of(w, who, BoardFilter::default()).await
}

fn days(from: u32, to: u32) -> BoardFilter {
    BoardFilter {
        from: Some(CivilDate::from_naive(nov(from))),
        to: Some(CivilDate::from_naive(nov(to))),
        ..BoardFilter::default()
    }
}

async fn act(
    w: &World,
    who: &Principal,
    action: SheetBoardAction,
    reason: Option<&str>,
    rows: Vec<SheetBoardRowInput>,
) -> Result<SheetBoardActionResult, AppError> {
    sheet::act_on_board(
        &w.module,
        &caller(who),
        &RequestMeta::default(),
        w.entity,
        MONTH,
        &SheetBoardActionInput {
            action,
            reason: reason.map(str::to_owned),
            rows,
        },
    )
    .await
}

fn row_of(issue: &SheetBoardIssue) -> SheetBoardRowInput {
    SheetBoardRowInput {
        employee_id: issue.employee.id,
        work_date: issue.work_date,
        kind: issue.kind,
        facts_key: Some(issue.facts_key.clone()),
    }
}

/// The issue of one person, day and kind.
fn issue(board: &SheetBoard, employee: Uuid, day: u32, kind: SheetBoardKind) -> SheetBoardIssue {
    board
        .items
        .iter()
        .find(|i| i.employee.id == employee && i.work_date.as_naive() == nov(day) && i.kind == kind)
        .cloned()
        .unwrap_or_else(|| panic!("no {kind:?} issue of {employee} on {day}"))
}

/// (open, applied, waived) of one kind.
fn counted(board: &SheetBoard, kind: SheetBoardKind) -> (i64, i64, i64) {
    let count = board.counts.iter().find(|c| c.kind == kind).unwrap();
    (count.open, count.applied, count.waived)
}

fn refusals(result: &SheetBoardActionResult) -> Vec<Option<SheetBoardRefusalCode>> {
    result.results.iter().map(|r| r.code).collect()
}

async fn readiness(w: &World, who: &Principal) -> SheetReadyDays {
    sheet::ready_days(&w.module, &caller(who), w.entity, MONTH)
        .await
        .unwrap()
}

fn range(from: u32, to: u32) -> SheetReadyInput {
    SheetReadyInput {
        from: CivilDate::from_naive(nov(from)),
        to: CivilDate::from_naive(nov(to)),
    }
}

async fn mark(
    w: &World,
    who: &Principal,
    input: SheetReadyInput,
) -> Result<SheetReadyChange, AppError> {
    sheet::mark_ready(
        &w.module,
        &caller(who),
        &RequestMeta::default(),
        w.entity,
        MONTH,
        &input,
    )
    .await
}

async fn clear(
    w: &World,
    who: &Principal,
    input: SheetReadyInput,
) -> Result<SheetReadyChange, AppError> {
    sheet::clear_ready(
        &w.module,
        &caller(who),
        &RequestMeta::default(),
        w.entity,
        MONTH,
        &input,
    )
    .await
}

fn dates(list: &[CivilDate]) -> Vec<u32> {
    use chrono::Datelike;
    list.iter().map(|d| d.as_naive().day()).collect()
}

/// The account owner decides every open row of the sheet, not only those that must be decided.
async fn settle_all(w: &World) {
    settle(w).await;
    let open = ItemFilter {
        state: Some(SheetItemState::Open),
        ..ItemFilter::default()
    };
    let decisions: Vec<SheetDecisionInput> = rows(w, &w.owner, open)
        .await
        .iter()
        .filter_map(|item| match item.item_type {
            SheetItemType::MissingPunch => Some(answer(item, SheetDecisionCode::Kept)),
            SheetItemType::Absence | SheetItemType::LeavePending => {
                Some(answer(item, SheetDecisionCode::Confirmed))
            }
            SheetItemType::Overtime => Some(SheetDecisionInput {
                accepted_minutes: item.overtime.map(|o| o.minutes),
                ..answer(item, SheetDecisionCode::Accepted)
            }),
            _ => None,
        })
        .collect();
    if !decisions.is_empty() {
        let result = decide(w, &w.owner, decisions).await.unwrap();
        assert_eq!(result.refused, 0, "{result:?}");
    }
}

/// An HR admin who reaches only the warehouse unit (UNIT1).
async fn unit_admin(w: &World) -> Principal {
    member(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        &[("hr_admin", DataScope::OrgUnit(w.unit))],
    )
    .await
}

// --- the list -------------------------------------------------------------------------------------

#[tokio::test]
async fn the_board_lists_the_issues_by_kind_within_reach() {
    use SheetBoardKind::{Absence, EarlyLeave, Late, MissingPunch, ShortHours};
    let w = world().await;

    let all = board(&w, &w.hr).await;
    assert_eq!(
        (all.from, all.to, all.confirmed),
        (
            CivilDate::from_naive(nov(1)),
            CivilDate::from_naive(nov(30)),
            false
        )
    );
    // Absent on the 1st: BOSS, HRE and STAFF; STAFF late on the 2nd and without a check-out on the 3rd.
    // His absence of the 5th waits for a leave request and his overtime of the 4th is not an issue.
    assert_eq!(counted(&all, Absence), (3, 0, 0));
    assert_eq!(counted(&all, Late), (0, 1, 0));
    assert_eq!(counted(&all, EarlyLeave), (0, 0, 0));
    assert_eq!(counted(&all, ShortHours), (0, 0, 0));
    assert_eq!(counted(&all, MissingPunch), (1, 0, 0));
    assert_eq!(all.total, 5);
    let order: Vec<(u32, SheetBoardKind, Uuid)> = all
        .items
        .iter()
        .map(|i| {
            use chrono::Datelike;
            (i.work_date.as_naive().day(), i.kind, i.employee.id)
        })
        .collect();
    assert_eq!(
        order,
        vec![
            (1, Absence, w.boss),
            (1, Absence, w.hr_employee),
            (1, Absence, w.staff_employee),
            (2, Late, w.staff_employee),
            (3, MissingPunch, w.staff_employee),
        ]
    );
    // What HR may do: never on his own day.
    let own = issue(&all, w.hr_employee, 1, Absence);
    assert!(own.own_record && own.actions.is_empty());
    let boss = issue(&all, w.boss, 1, Absence);
    assert_eq!(
        boss.actions,
        vec![SheetBoardAction::Apply, SheetBoardAction::Waive]
    );
    let late = issue(&all, w.staff_employee, 2, Late);
    assert_eq!(late.state, SheetBoardState::Applied);
    assert!(late.late_minutes > 0);
    assert_eq!(late.actions, vec![SheetBoardAction::Waive]);
    assert_eq!(
        issue(&all, w.staff_employee, 3, MissingPunch).actions,
        vec![SheetBoardAction::Waive]
    );

    // One day, one kind, one state: the counts stay those of the window.
    let one_day = board_of(&w, &w.hr, days(2, 2)).await;
    assert_eq!(one_day.total, 1);
    assert_eq!(one_day.items[0].kind, Late);
    assert_eq!(counted(&one_day, Absence), (0, 0, 0));
    let absences = board_of(
        &w,
        &w.hr,
        BoardFilter {
            kind: Some(Absence),
            ..BoardFilter::default()
        },
    )
    .await;
    assert_eq!(absences.total, 3);
    assert_eq!(counted(&absences, MissingPunch), (1, 0, 0));
    let open = board_of(
        &w,
        &w.hr,
        BoardFilter {
            state: Some(SheetBoardState::Open),
            ..BoardFilter::default()
        },
    )
    .await;
    assert_eq!(open.total, 4);

    // Pages: 2 + 2 + 1, in the same order.
    let mut cursor = None;
    let mut seen = Vec::new();
    loop {
        let page = sheet::board(
            &w.module,
            &caller(&w.hr),
            w.entity,
            MONTH,
            &BoardFilter::default(),
            &page(2, cursor),
        )
        .await
        .unwrap();
        assert_eq!(page.total, 5);
        seen.extend(
            page.items
                .iter()
                .map(|i| (i.work_date, i.kind, i.employee.id)),
        );
        if !page.page.has_more() {
            break;
        }
        cursor = page.page.next_cursor().map(str::to_owned);
    }
    let expected: Vec<_> = all
        .items
        .iter()
        .map(|i| (i.work_date, i.kind, i.employee.id))
        .collect();
    assert_eq!(seen, expected);

    // The manager reads his team and acts on nobody (no time.sheet.manage).
    let team = board(&w, &w.manager).await;
    assert_eq!(team.total, 3);
    assert!(team.items.iter().all(|i| i.employee.id == w.staff_employee));
    assert!(team.items.iter().all(|i| i.actions.is_empty()));
    // An HR admin of one unit reaches nobody with an issue.
    let unit = unit_admin(&w).await;
    assert_eq!(board(&w, &unit).await.total, 0);
    // An employee has his own page, not the board.
    let error = sheet::board(
        &w.module,
        &caller(&w.staff),
        w.entity,
        MONTH,
        &BoardFilter::default(),
        &page(50, None),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);

    // Days outside the month, a range backwards, an unknown legal entity.
    for (filter, field, detail) in [
        (
            BoardFilter {
                from: Some(CivilDate::from_naive(nov(1).pred_opt().unwrap())),
                ..BoardFilter::default()
            },
            "from",
            "OUT_OF_MONTH",
        ),
        (
            BoardFilter {
                to: Some(CivilDate::from_naive(nov(30).succ_opt().unwrap())),
                ..BoardFilter::default()
            },
            "to",
            "OUT_OF_MONTH",
        ),
        (days(5, 4), "to", "BEFORE_FROM"),
    ] {
        let error = sheet::board(
            &w.module,
            &caller(&w.hr),
            w.entity,
            MONTH,
            &filter,
            &page(50, None),
        )
        .await
        .unwrap_err();
        refused(&error, ErrorCode::ValidationFailed, detail);
        assert_eq!(error.details[0].field, field);
    }
    let error = sheet::board(
        &w.module,
        &caller(&w.hr),
        Uuid::now_v7(),
        MONTH,
        &BoardFilter::default(),
        &page(50, None),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    w.db.drop_database().await;
}

// --- one store, two views -------------------------------------------------------------------------

#[tokio::test]
async fn a_decision_on_the_board_is_the_decision_of_the_month_sheet_and_back() {
    use SheetBoardAction::{Apply, Undo, Waive};
    use SheetBoardKind::{Absence, EarlyLeave, Late, MissingPunch};
    let w = world().await;
    let all = board(&w, &w.hr).await;

    // Board -> sheet: excusing STAFF's absence is the EXCUSED decision of the sheet row.
    let staff = issue(&all, w.staff_employee, 1, Absence);
    let result = act(&w, &w.hr, Waive, Some(REASON), vec![row_of(&staff)])
        .await
        .unwrap();
    assert_eq!((result.done, result.refused), (1, 0));
    assert_eq!(result.results[0].outcome, SheetBoardOutcome::Done);
    let written = result.results[0].decision_id.unwrap();
    let on_sheet = row(&w, &w.hr, w.staff_employee, 1, SheetItemType::Absence)
        .await
        .unwrap();
    assert_eq!(on_sheet.state, SheetItemState::Decided);
    let decision = on_sheet.decision.unwrap();
    assert_eq!(
        (decision.id, decision.decision, decision.reason.as_deref()),
        (written, SheetDecisionCode::Excused, Some(REASON))
    );

    // Sheet -> board: counting BOSS's absence on the sheet shows APPLIED on the board, with UNDO.
    let boss_row = row(&w, &w.hr, w.boss, 1, SheetItemType::Absence)
        .await
        .unwrap();
    let saved = decide(
        &w,
        &w.hr,
        vec![answer(&boss_row, SheetDecisionCode::Confirmed)],
    )
    .await
    .unwrap();
    let confirmed = saved.results[0].decision_id.unwrap();
    let now = board(&w, &w.hr).await;
    let boss = issue(&now, w.boss, 1, Absence);
    assert_eq!(boss.state, SheetBoardState::Applied);
    assert_eq!(boss.decision.as_ref().unwrap().id, confirmed);
    assert_eq!(boss.actions, vec![Undo]);
    let staff = issue(&now, w.staff_employee, 1, Absence);
    assert_eq!(
        (staff.state, staff.actions.clone()),
        (SheetBoardState::Waived, vec![Undo])
    );
    assert_eq!(counted(&now, Absence), (1, 1, 1));

    // UNDO on the board opens the sheet row again; an undo on the sheet opens the issue again.
    let undone = act(&w, &w.hr, Undo, None, vec![row_of(&boss)])
        .await
        .unwrap();
    assert_eq!(undone.results[0].decision_id, Some(confirmed));
    let boss_row = row(&w, &w.hr, w.boss, 1, SheetItemType::Absence)
        .await
        .unwrap();
    assert_eq!(
        (boss_row.state, boss_row.decision),
        (SheetItemState::Open, None)
    );
    undo(&w, &w.hr, written).await.unwrap();
    let now = board(&w, &w.hr).await;
    assert_eq!(
        issue(&now, w.staff_employee, 1, Absence).state,
        SheetBoardState::Open
    );

    // Waived minutes cost nothing and count again after an undo; a kept missing punch is KEPT.
    let late = issue(&now, w.staff_employee, 2, Late);
    act(&w, &w.hr, Waive, Some(REASON), vec![row_of(&late)])
        .await
        .unwrap();
    let policy = row(&w, &w.hr, w.staff_employee, 2, SheetItemType::Policy)
        .await
        .unwrap();
    assert_eq!(
        policy.decision.map(|d| d.decision),
        Some(SheetDecisionCode::Waived)
    );
    let waived = issue(&board(&w, &w.hr).await, w.staff_employee, 2, Late);
    assert_eq!(
        (waived.state, waived.deducted_minutes),
        (SheetBoardState::Waived, 0)
    );
    act(&w, &w.hr, Undo, None, vec![row_of(&late)])
        .await
        .unwrap();
    assert_eq!(
        issue(&board(&w, &w.hr).await, w.staff_employee, 2, Late).state,
        SheetBoardState::Applied
    );
    let punch = issue(&now, w.staff_employee, 3, MissingPunch);
    act(&w, &w.hr, Waive, Some(REASON), vec![row_of(&punch)])
        .await
        .unwrap();
    let kept = row(&w, &w.hr, w.staff_employee, 3, SheetItemType::MissingPunch)
        .await
        .unwrap();
    assert_eq!(
        kept.decision.map(|d| d.decision),
        Some(SheetDecisionCode::Kept)
    );

    // Row by row: what does not fit is refused and the rest is kept.
    // Each refusal keeps its own row: a row once seen in the call is a duplicate afterwards.
    let now = board(&w, &w.hr).await;
    let boss = issue(&now, w.boss, 1, Absence);
    let stale = SheetBoardRowInput {
        facts_key: Some("Absent.x.x.0.0.0.9".into()),
        ..row_of(&issue(&now, w.staff_employee, 1, Absence))
    };
    let other_kind = SheetBoardRowInput {
        employee_id: w.staff_employee,
        work_date: CivilDate::from_naive(nov(3)),
        kind: EarlyLeave,
        facts_key: Some("Present.x.x.0.0.0.0".into()),
    };
    let own = row_of(&issue(&now, w.hr_employee, 1, Absence));
    let stranger = SheetBoardRowInput {
        employee_id: Uuid::now_v7(),
        ..row_of(&boss)
    };
    let result = act(
        &w,
        &w.hr,
        Apply,
        None,
        vec![
            stale,
            other_kind,
            row_of(&issue(&now, w.staff_employee, 2, Late)),
            own,
            stranger,
            row_of(&boss),
            row_of(&boss),
        ],
    )
    .await
    .unwrap();
    use SheetBoardRefusalCode::{
        DayChanged, Duplicate, NotApplicable, NotFound, NothingToUndo, OwnRecord,
    };
    assert_eq!(
        refusals(&result),
        vec![
            Some(DayChanged),
            Some(NotApplicable),
            Some(NotApplicable),
            Some(OwnRecord),
            Some(NotFound),
            None,
            Some(Duplicate),
        ]
    );
    assert_eq!((result.done, result.refused), (1, 6));
    let nothing = act(
        &w,
        &w.hr,
        Undo,
        None,
        vec![row_of(&issue(&now, w.staff_employee, 1, Absence))],
    )
    .await
    .unwrap();
    assert_eq!(refusals(&nothing), vec![Some(NothingToUndo)]);

    // Reach: an HR admin of one unit acts on nobody else; the manager has no right to act at all.
    let unit = unit_admin(&w).await;
    let staff_row = row_of(&issue(&now, w.staff_employee, 1, Absence));
    let result = act(&w, &unit, Waive, Some(REASON), vec![staff_row.clone()])
        .await
        .unwrap();
    assert_eq!(
        refusals(&result),
        vec![Some(SheetBoardRefusalCode::OutOfReach)]
    );
    let error = act(&w, &w.manager, Waive, Some(REASON), vec![staff_row.clone()])
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);

    // The call as a whole: a reason with WAIVE, none with UNDO, the facts with APPLY and WAIVE, 1-200 rows.
    let error = act(&w, &w.hr, Waive, None, vec![staff_row.clone()])
        .await
        .unwrap_err();
    refused(&error, ErrorCode::ValidationFailed, "REQUIRED");
    let error = act(&w, &w.hr, Undo, Some(REASON), vec![staff_row.clone()])
        .await
        .unwrap_err();
    refused(&error, ErrorCode::ValidationFailed, "NOT_ALLOWED");
    let error = act(&w, &w.hr, Waive, Some("ab"), vec![staff_row.clone()])
        .await
        .unwrap_err();
    refused(&error, ErrorCode::ValidationFailed, "INVALID_LENGTH");
    let without_facts = SheetBoardRowInput {
        facts_key: None,
        ..staff_row.clone()
    };
    let error = act(&w, &w.hr, Apply, None, vec![without_facts])
        .await
        .unwrap_err();
    refused(&error, ErrorCode::ValidationFailed, "REQUIRED");
    assert_eq!(error.details[0].field, "rows[0].facts_key");
    let error = act(&w, &w.hr, Apply, None, Vec::new()).await.unwrap_err();
    refused(&error, ErrorCode::ValidationFailed, "REQUIRED");
    let error = act(&w, &w.hr, Apply, None, vec![staff_row; 201])
        .await
        .unwrap_err();
    refused(&error, ErrorCode::ValidationFailed, "TOO_MANY");
    w.db.drop_database().await;
}

const DECIDED: &str =
    "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action = 'time.sheet.decide'";
const UNDONE: &str =
    "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action = 'time.sheet.undo'";

#[tokio::test]
async fn fifty_waivers_are_fifty_audited_decisions_and_undo_opens_them_again() {
    let w = world().await;
    // Ten more people, absent from Sunday 8 to Thursday 12 November: fifty absences.
    for n in 0..10 {
        hire(&w, &format!("BULK{n:02}"), w.entity, &[8, 9, 10, 11, 12]).await;
    }
    let filter = BoardFilter {
        kind: Some(SheetBoardKind::Absence),
        state: Some(SheetBoardState::Open),
        ..days(8, 12)
    };
    let open = board_of(&w, &w.hr, filter.clone()).await;
    assert_eq!(open.items.len(), 50);
    let rows: Vec<SheetBoardRowInput> = open.items.iter().map(row_of).collect();
    let decided_before = count(&w, DECIDED).await;

    let result = act(
        &w,
        &w.hr,
        SheetBoardAction::Waive,
        Some(REASON),
        rows.clone(),
    )
    .await
    .unwrap();
    assert_eq!((result.done, result.refused), (50, 0));
    assert_eq!(count(&w, DECIDED).await - decided_before, 50);
    let stored = count(
        &w,
        "SELECT count(*) FROM time_sheet_decisions WHERE tenant_id = $1 AND decision = 'EXCUSED' \
         AND reason = 'Synthetic reason text' AND ended_at IS NULL \
         AND work_date BETWEEN DATE '2026-11-08' AND DATE '2026-11-12'",
    )
    .await;
    assert_eq!(stored, 50);
    // The reason stays under RLS: never in the audit log.
    let leaked = count(
        &w,
        "SELECT count(*) FROM audit_events WHERE tenant_id = $1 \
         AND coalesce(after_data::text, '') || coalesce(before_data::text, '') LIKE '%Synthetic reason%'",
    )
    .await;
    assert_eq!(leaked, 0);
    let waived = board_of(&w, &w.hr, days(8, 12)).await;
    assert_eq!(counted(&waived, SheetBoardKind::Absence), (0, 0, 50));

    let undo_before = count(&w, UNDONE).await;
    let result = act(&w, &w.hr, SheetBoardAction::Undo, None, rows)
        .await
        .unwrap();
    assert_eq!((result.done, result.refused), (50, 0));
    assert_eq!(count(&w, UNDONE).await - undo_before, 50);
    assert_eq!(board_of(&w, &w.hr, filter).await.items.len(), 50);
    let in_force = count(
        &w,
        "SELECT count(*) FROM time_sheet_decisions WHERE tenant_id = $1 AND ended_at IS NULL \
         AND work_date BETWEEN DATE '2026-11-08' AND DATE '2026-11-12'",
    )
    .await;
    assert_eq!(in_force, 0);
    w.db.drop_database().await;
}

// --- a closed month -------------------------------------------------------------------------------

#[tokio::test]
async fn a_confirmed_month_refuses_every_action() {
    let w = world().await;
    let before = board(&w, &w.hr).await;
    let boss = issue(&before, w.boss, 1, SheetBoardKind::Absence);
    settle(&w).await;
    confirm(&w, &w.hr).await.unwrap();

    let closed = board(&w, &w.hr).await;
    assert!(closed.confirmed);
    assert!(closed.items.iter().all(|i| i.actions.is_empty()));
    for (action, reason) in [
        (SheetBoardAction::Apply, None),
        (SheetBoardAction::Waive, Some(REASON)),
        (SheetBoardAction::Undo, None),
    ] {
        let error = act(&w, &w.hr, action, reason, vec![row_of(&boss)])
            .await
            .unwrap_err();
        refused(&error, ErrorCode::Conflict, "SHEET_CONFIRMED");
    }
    let error = mark(&w, &w.hr, range(1, 30)).await.unwrap_err();
    refused(&error, ErrorCode::Conflict, "SHEET_CONFIRMED");
    let error = clear(&w, &w.hr, range(1, 30)).await.unwrap_err();
    refused(&error, ErrorCode::Conflict, "SHEET_CONFIRMED");

    // The table refuses a mark on a confirmed sheet by itself.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let error = sqlx::query(
        "INSERT INTO time_sheet_ready_days (tenant_id, sheet_id, work_date, marked_by_membership_id) \
         SELECT tenant_id, id, DATE '2026-11-02', $2 FROM time_sheets WHERE tenant_id = $1 AND legal_entity_id = $3",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.hr.membership_id)
    .bind(w.entity)
    .execute(&mut *tx)
    .await
    .unwrap_err();
    assert_eq!(
        error.as_database_error().unwrap().code().as_deref(),
        Some("23514")
    );
    // Close the failed transaction first: an open connection blocks dropping the test database.
    tx.rollback().await.unwrap();
    w.db.drop_database().await;
}

// --- ready for payroll ----------------------------------------------------------------------------

#[tokio::test]
async fn days_are_ready_once_marked_and_without_open_rows() {
    let w = world().await;
    let first = readiness(&w, &w.hr).await;
    assert_eq!(first.days.len(), 30);
    // Open rows: absences on the 1st, a missing punch on the 3rd, overtime on the 4th, a leave waiting on the 5th.
    let open: Vec<u32> = first
        .days
        .iter()
        .filter(|d| d.open_items > 0)
        .map(|d| {
            use chrono::Datelike;
            d.date.as_naive().day()
        })
        .collect();
    assert_eq!(open, vec![1, 3, 4, 5]);
    assert_eq!((first.ready_days, first.open_days), (0, 4));
    assert_eq!(first.days[0].open_items, 3);

    // Who: time.sheet.manage covering everybody on the sheet.
    let error = mark(&w, &w.manager, range(1, 30)).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let unit = unit_admin(&w).await;
    let error = mark(&w, &unit, range(1, 30)).await.unwrap_err();
    refused(&error, ErrorCode::Forbidden, "OUT_OF_REACH");
    let error = clear(&w, &unit, range(1, 30)).await.unwrap_err();
    refused(&error, ErrorCode::Forbidden, "OUT_OF_REACH");
    // The days: inside the month, forwards, and over.
    let error = mark(&w, &w.hr, range(5, 4)).await.unwrap_err();
    refused(&error, ErrorCode::ValidationFailed, "BEFORE_FROM");
    let december = SheetReadyInput {
        from: CivilDate::from_naive(nov(30).succ_opt().unwrap()),
        to: CivilDate::from_naive(chrono::NaiveDate::from_ymd_opt(2026, 12, 11).unwrap()),
    };
    let error = sheet::mark_ready(
        &w.module,
        &caller(&w.hr),
        &RequestMeta::default(),
        w.entity,
        "2026-12",
        &december,
    )
    .await
    .unwrap_err();
    refused(&error, ErrorCode::Conflict, "NOT_JUDGED");

    // The whole month: days with open rows are skipped.
    let change = mark(&w, &w.hr, range(1, 30)).await.unwrap();
    assert_eq!(change.changed, 26);
    assert_eq!(dates(&change.skipped), vec![1, 3, 4, 5]);
    assert_eq!(change.readiness.ready_days, 26);
    let second = &change.readiness.days[1];
    assert!(second.marked && second.ready);
    assert_eq!(
        second.marked_by.as_ref().map(|by| by.id),
        Some(w.hr_employee)
    );
    assert!(second.marked_at.is_some());
    let again = mark(&w, &w.hr, range(1, 30)).await.unwrap();
    assert_eq!(
        (again.changed, dates(&again.skipped)),
        (0, vec![1, 3, 4, 5])
    );
    let marks = count(
        &w,
        "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action = 'time.sheet.ready'",
    )
    .await;
    assert_eq!(marks, 1);

    // Everything decided: every day is ready and the month has no open row left.
    settle_all(&w).await;
    let change = mark(&w, &w.hr, range(1, 30)).await.unwrap();
    assert_eq!((change.changed, change.skipped.len()), (4, 0));
    assert_eq!(
        (change.readiness.ready_days, change.readiness.open_days),
        (30, 0)
    );
    let sheet = header(&w, &w.hr).await;
    assert_eq!((sheet.counts.open_items, sheet.counts.must_items), (0, 0));

    // A row that opens again makes its day not ready; the mark stays.
    let now = board(&w, &w.hr).await;
    let boss = issue(&now, w.boss, 1, SheetBoardKind::Absence);
    act(&w, &w.hr, SheetBoardAction::Undo, None, vec![row_of(&boss)])
        .await
        .unwrap();
    let after = readiness(&w, &w.hr).await;
    let day1 = &after.days[0];
    assert_eq!((day1.marked, day1.ready, day1.open_items), (true, false, 1));
    assert_eq!((after.ready_days, after.open_days), (29, 1));

    // Clearing ends the marks of the range.
    let cleared = clear(&w, &w.hr, range(2, 3)).await.unwrap();
    assert_eq!(cleared.changed, 2);
    assert!(!cleared.readiness.days[1].marked && !cleared.readiness.days[2].marked);
    let ended = count(
        &w,
        "SELECT count(*) FROM time_sheet_ready_days WHERE tenant_id = $1 AND ended_at IS NOT NULL",
    )
    .await;
    assert_eq!(ended, 2);

    // The table: one month per sheet, an ended mark never changes, nothing is deleted.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let code = |error: sqlx::Error| {
        error
            .as_database_error()
            .and_then(|e| e.code())
            .map(|c| c.into_owned())
    };
    let wrong_month = sqlx::query(
        "INSERT INTO time_sheet_ready_days (tenant_id, sheet_id, work_date, marked_by_membership_id) \
         SELECT tenant_id, id, DATE '2026-12-01', $2 FROM time_sheets WHERE tenant_id = $1 AND legal_entity_id = $3 \
         AND month = DATE '2026-11-01'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.hr.membership_id)
    .bind(w.entity)
    .execute(&mut *tx)
    .await
    .unwrap_err();
    assert_eq!(code(wrong_month).as_deref(), Some("23514"));
    tx.rollback().await.unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let reopen_ended = sqlx::query(
        "UPDATE time_sheet_ready_days SET ended_at = NULL, ended_by_membership_id = NULL \
         WHERE tenant_id = $1 AND ended_at IS NOT NULL",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap_err();
    assert_eq!(code(reopen_ended).as_deref(), Some("23514"));
    tx.rollback().await.unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let delete = sqlx::query("DELETE FROM time_sheet_ready_days WHERE tenant_id = $1")
        .bind(w.tenant.tenant_id.as_uuid())
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(code(delete).as_deref(), Some("42501"));
    tx.rollback().await.unwrap();
    w.db.drop_database().await;
}

// --- another company ------------------------------------------------------------------------------

#[tokio::test]
async fn another_company_finds_nothing() {
    let w = world().await;
    // The board and the marks of this company exist.
    mark(&w, &w.hr, range(2, 2)).await.unwrap();
    let boss = issue(&board(&w, &w.hr).await, w.boss, 1, SheetBoardKind::Absence);

    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let admin = member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    let them = caller(&admin);
    let meta = RequestMeta::default();
    let not_found = |error: AppError| assert_eq!(error.code, ErrorCode::NotFound, "{error:?}");
    not_found(
        sheet::board(
            &w.module,
            &them,
            w.entity,
            MONTH,
            &BoardFilter::default(),
            &page(50, None),
        )
        .await
        .unwrap_err(),
    );
    not_found(
        sheet::act_on_board(
            &w.module,
            &them,
            &meta,
            w.entity,
            MONTH,
            &SheetBoardActionInput {
                action: SheetBoardAction::Waive,
                reason: Some(REASON.into()),
                rows: vec![row_of(&boss)],
            },
        )
        .await
        .unwrap_err(),
    );
    not_found(
        sheet::ready_days(&w.module, &them, w.entity, MONTH)
            .await
            .unwrap_err(),
    );
    not_found(
        sheet::mark_ready(&w.module, &them, &meta, w.entity, MONTH, &range(2, 2))
            .await
            .unwrap_err(),
    );
    not_found(
        sheet::clear_ready(&w.module, &them, &meta, w.entity, MONTH, &range(2, 2))
            .await
            .unwrap_err(),
    );
    // Nothing changed here.
    let here = readiness(&w, &w.hr).await;
    assert!(here.days[1].marked);
    let boss_now = issue(&board(&w, &w.hr).await, w.boss, 1, SheetBoardKind::Absence);
    assert_eq!(boss_now.state, SheetBoardState::Open);
    w.db.drop_database().await;
}

/// Issue 2026-12-26 (T-0256 S2): the work-location filter keeps the people whose record names that place, and the
/// counts follow it like the other filters; a place nobody works at gives an empty board.
#[tokio::test]
async fn the_location_filter_keeps_the_people_of_that_place() {
    use SheetBoardKind::*;
    let w = world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let place = || {
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO work_locations (tenant_id, name_ar, name_en) VALUES ($1, 'فرع', 'Branch') RETURNING id",
        )
        .bind(w.tenant.tenant_id.as_uuid())
    };
    let branch = place().fetch_one(&mut *tx).await.unwrap();
    let empty = place().fetch_one(&mut *tx).await.unwrap();
    sqlx::query("UPDATE employees SET work_location_id = $2 WHERE tenant_id = $1 AND id = $3")
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(branch)
        .bind(w.staff_employee)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let at = |location| BoardFilter {
        work_location_id: Some(location),
        ..BoardFilter::default()
    };
    let branch_board = board_of(&w, &w.hr, at(branch)).await;
    assert_eq!(branch_board.total, 3);
    assert!(
        branch_board
            .items
            .iter()
            .all(|i| i.employee.id == w.staff_employee)
    );
    assert_eq!(counted(&branch_board, Absence), (1, 0, 0));
    assert_eq!(counted(&branch_board, Late), (0, 1, 0));
    assert_eq!(counted(&branch_board, MissingPunch), (1, 0, 0));
    let nobody = board_of(&w, &w.hr, at(empty)).await;
    assert_eq!(nobody.total, 0);
    assert_eq!(counted(&nobody, Absence), (0, 0, 0));
    // The filter never widens the reader's reach: the manager still sees only his team there.
    assert_eq!(board_of(&w, &w.manager, at(branch)).await.total, 3);
    assert_eq!(board_of(&w, &w.manager, at(empty)).await.total, 0);
}
