//! The daily issues board (T-0256 S1): the issues of a day or a range of days of one sheet, by kind,
//! and bulk APPLY / WAIVE / UNDO on chosen issues.
//!
//! - The board is another view of the month sheet, never a second store: an issue is a row of the
//!   sheet ([`super::read::lines_of`]), and every action writes or ends a `time_sheet_decisions` row
//!   through the same code and audit events as the sheet ([`super::write`]).
//! - Reading needs `time.attendance.read` beyond one's own record and shows the people in reach;
//!   acting needs `time.sheet.manage` covering each person. Nobody acts on his own record (the
//!   account owner may). A confirmed sheet refuses every action (`SHEET_CONFIRMED`).
//! - Reasons are free text under RLS: never logged, never in the audit log.

use std::collections::HashSet;

use access::{Caller, Grants};
use audit::RequestMeta;
use chrono::NaiveDate;
use kernel::{AppError, CivilDate, ErrorCode, PageInfo, PageRequest, Timestamp};
use serde_json::json;
use uuid::Uuid;

use super::days::{Decidable, check_text};
use super::read::{Line, count, in_reach, lines_of, pending_leave_on, position, searched};
use super::write::{
    SHEET_DECIDE, SHEET_UNDO, check_decision, end_decision, lock_scope, record, store,
};
use super::{
    MAX_DECISIONS, Person, Records, Scope, SheetBoard, SheetBoardAction, SheetBoardActionInput,
    SheetBoardActionResult, SheetBoardCount, SheetBoardIssue, SheetBoardKind, SheetBoardOutcome,
    SheetBoardRefusalCode, SheetBoardRowInput, SheetBoardRowResult, SheetBoardState, SheetDecision,
    SheetDecisionCode, SheetDecisionInput, SheetItemState, SheetItemType, SheetOf,
    SheetRefusalCode, covers, is_owner, month_of, month_text, names_of, open_for_write, open_scope,
    people_of, read_grants, records_of,
};
use crate::{Attendance, SHEET_MANAGE, invalid};

/// Which issues to list.
#[derive(Debug, Clone, Default)]
pub struct BoardFilter {
    /// First day; the first day of the month when absent.
    pub from: Option<CivilDate>,
    /// Last day; the last day of the month when absent.
    pub to: Option<CivilDate>,
    pub kind: Option<SheetBoardKind>,
    pub state: Option<SheetBoardState>,
    pub org_unit_id: Option<Uuid>,
    /// People whose work location on their record (now) is this one (issue 2026-12-26 T-0256 S2).
    pub work_location_id: Option<Uuid>,
    pub employee_id: Option<Uuid>,
    pub q: Option<String>,
}

/// `from..=to` inside the month of `scope`, or 400.
pub(super) fn window(
    scope: &Scope,
    from: Option<CivilDate>,
    to: Option<CivilDate>,
) -> Result<(NaiveDate, NaiveDate), AppError> {
    let from = from.map_or(scope.from, |day| day.as_naive());
    let to = to.map_or(scope.to, |day| day.as_naive());
    let inside = |day: NaiveDate| (scope.from..=scope.to).contains(&day);
    if !inside(from) {
        return Err(invalid("from", "OUT_OF_MONTH"));
    }
    if !inside(to) {
        return Err(invalid("to", "OUT_OF_MONTH"));
    }
    if to < from {
        return Err(invalid("to", "BEFORE_FROM"));
    }
    Ok((from, to))
}

/// The kind of a row of the sheet, when it is an issue of the board. An absence a leave request
/// covers is decided in that request, a correction in its approval request: neither is on the board.
pub(super) fn kind_of(line: &Line<'_>) -> Option<SheetBoardKind> {
    let day = line.day;
    match line.item_type {
        SheetItemType::Absence => Some(SheetBoardKind::Absence),
        SheetItemType::MissingPunch => Some(SheetBoardKind::MissingPunch),
        SheetItemType::Policy if day.late_minutes > 0 => Some(SheetBoardKind::Late),
        SheetItemType::Policy if day.early_leave_minutes > 0 => Some(SheetBoardKind::EarlyLeave),
        SheetItemType::Policy if day.short_minutes > 0 => Some(SheetBoardKind::ShortHours),
        _ => None,
    }
}

/// The state of an issue from the state of its sheet row and the decision in force.
fn state_of(
    kind: SheetBoardKind,
    state: SheetItemState,
    decision: Option<SheetDecisionCode>,
    exempt: bool,
) -> SheetBoardState {
    match (kind.item(), state, decision) {
        (_, SheetItemState::Open, _) => SheetBoardState::Open,
        // Nothing is deducted for it, whatever was decided (T-0284).
        _ if exempt => SheetBoardState::Waived,
        (Decidable::Absence, _, Some(SheetDecisionCode::Excused)) => SheetBoardState::Waived,
        (Decidable::Absence, _, _) => SheetBoardState::Applied,
        (Decidable::Policy, _, Some(_)) => SheetBoardState::Waived,
        (Decidable::Policy, _, None) => SheetBoardState::Applied,
        (Decidable::MissingPunch, _, Some(SheetDecisionCode::NotWorked)) => {
            SheetBoardState::Applied
        }
        // Any other missing punch costs nothing: kept, or settled on a confirmed sheet.
        _ => SheetBoardState::Waived,
    }
}

/// What a caller who may act on the person can do on an issue in `state`.
fn actions_of(
    kind: SheetBoardKind,
    state: SheetBoardState,
    decided: bool,
) -> Vec<SheetBoardAction> {
    match (kind, state) {
        (SheetBoardKind::Absence, SheetBoardState::Open) => {
            vec![SheetBoardAction::Apply, SheetBoardAction::Waive]
        }
        (_, SheetBoardState::Open) => vec![SheetBoardAction::Waive],
        (_, SheetBoardState::Applied) if !decided => vec![SheetBoardAction::Waive],
        _ if decided => vec![SheetBoardAction::Undo],
        _ => Vec::new(),
    }
}

/// One issue before it goes on the wire.
struct Issue<'a> {
    line: Line<'a>,
    kind: SheetBoardKind,
    state: SheetBoardState,
    /// The index of the person in the list.
    person: usize,
}

impl Issue<'_> {
    fn place(&self) -> (NaiveDate, usize, usize) {
        (self.line.day.date, self.kind.order(), self.person)
    }
}

/// The issues of `people` in `from..=to`, oldest day first, then by kind, then by person.
fn issues_of<'a>(
    people: &'a [Person],
    records: &'a Records,
    (from, to): (NaiveDate, NaiveDate),
) -> Vec<Issue<'a>> {
    let mut issues: Vec<Issue<'a>> = people
        .iter()
        .enumerate()
        .flat_map(|(index, person)| {
            lines_of(person, records)
                .into_iter()
                .filter(move |line| (from..=to).contains(&line.day.date))
                .filter_map(move |line| {
                    let kind = kind_of(&line)?;
                    let decision = records
                        .decision(person.facts.id, line.day, kind.item())
                        .map(|d| d.code);
                    Some(Issue {
                        state: state_of(kind, line.state, decision, line.day.deduction_exempt),
                        line,
                        kind,
                        person: index,
                    })
                })
        })
        .collect();
    issues.sort_by_key(Issue::place);
    issues
}

fn counts_of(issues: &[Issue<'_>]) -> Vec<SheetBoardCount> {
    SheetBoardKind::ALL
        .into_iter()
        .map(|kind| {
            let of = |state| {
                count(
                    issues
                        .iter()
                        .filter(|issue| issue.kind == kind && issue.state == state)
                        .count(),
                )
            };
            SheetBoardCount {
                kind,
                open: of(SheetBoardState::Open),
                applied: of(SheetBoardState::Applied),
                waived: of(SheetBoardState::Waived),
            }
        })
        .collect()
}

/// The grants of a permission the caller may not hold: none instead of 403.
async fn held(
    tx: &mut db::TenantTx,
    caller: &Caller<'_>,
    permission: access::Permission,
) -> Result<Grants, AppError> {
    match caller.grants(tx, permission).await {
        Ok(grants) => Ok(grants),
        Err(error) if error.code == ErrorCode::Forbidden => Ok(Grants::none()),
        Err(error) => Err(error),
    }
}

fn parse_cursor(cursor: &str, people: &[Person]) -> Result<(NaiveDate, usize, usize), AppError> {
    let bad = || invalid("cursor", "INVALID_VALUE");
    let mut parts = cursor.splitn(3, '_');
    let (Some(date), Some(kind), Some(employee)) = (parts.next(), parts.next(), parts.next())
    else {
        return Err(bad());
    };
    let date: NaiveDate = date.parse().map_err(|_| bad())?;
    let kind: usize = kind.parse().map_err(|_| bad())?;
    let employee = Uuid::try_parse(employee).map_err(|_| bad())?;
    Ok((date, kind, position(people, employee)?))
}

/// The board of `entity` for a day or a range of days of `month`, paged, with the counts per kind
/// and state.
pub async fn board(
    module: &Attendance,
    caller: &Caller<'_>,
    of: impl Into<SheetOf>,
    month: &str,
    filter: &BoardFilter,
    page: &PageRequest,
) -> Result<SheetBoard, AppError> {
    let of = of.into();
    let range = month_of(month)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let grants = read_grants(&mut tx, caller).await?;
    let scope = open_scope(module, &mut tx, of, range).await?;
    let days = window(&scope, filter.from, filter.to)?;
    let mut only = searched(&mut tx, filter.q.as_deref()).await?;
    if let Some(employee) = filter.employee_id {
        let matches = only.is_none_or(|ids| ids.contains(&employee));
        only = Some(matches.then_some(employee).into_iter().collect());
    }
    let mut people = in_reach(&mut tx, caller, &scope, &grants, only.as_ref()).await?;
    if let Some(unit) = filter.org_unit_id {
        people.retain(|p| p.subject.org_units.contains(&unit));
    }
    if let Some(location) = filter.work_location_id {
        let mut placed = Vec::with_capacity(people.len());
        for person in people {
            if ::people::fences::employee_work_location(&mut tx, person.facts.id).await?
                == Some(location)
            {
                placed.push(person);
            }
        }
        people = placed;
    }
    let after = page
        .cursor
        .as_deref()
        .map(|cursor| parse_cursor(cursor, &people))
        .transpose()?;
    let records = records_of(module, &mut tx, &scope, &people).await?;
    let confirmed = scope.version().is_some();
    let manage = held(&mut tx, caller, SHEET_MANAGE).await?;
    let owner = people.iter().any(|p| p.own) && is_owner(&mut tx, caller).await?;

    let all = issues_of(&people, &records, days);
    let counts = counts_of(&all);
    let mut issues: Vec<Issue<'_>> = all
        .into_iter()
        .filter(|issue| filter.kind.is_none_or(|kind| issue.kind == kind))
        .filter(|issue| filter.state.is_none_or(|state| issue.state == state))
        .collect();
    let total = count(issues.len());
    if let Some(after) = after {
        issues.retain(|issue| issue.place() > after);
    }
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let more = issues.len() > limit;
    issues.truncate(limit);
    let page = match (more, issues.last()) {
        (true, Some(last)) => {
            let (date, kind, _) = last.place();
            PageInfo::more(format!("{date}_{kind}_{}", last.line.person.facts.id))
                .map_err(|_| AppError::internal())?
        }
        _ => PageInfo::last(),
    };
    let users: Vec<Uuid> = issues
        .iter()
        .filter_map(|issue| {
            let person = issue.line.person;
            records.decision(person.facts.id, issue.line.day, issue.kind.item())
        })
        .map(|decision| decision.by)
        .collect();
    let names = names_of(&mut tx, &users).await?;
    tx.commit().await?;

    let items = issues
        .iter()
        .map(|issue| {
            let person = issue.line.person;
            let may = !confirmed
                && (!person.own || owner)
                && !manage.is_empty()
                && covers(&manage, caller, person);
            issue_wire(issue, &scope, &records, &names, may)
        })
        .collect();
    Ok(SheetBoard {
        legal_entity_id: scope.entity,
        month: month_text(scope.month),
        from: CivilDate::from_naive(days.0),
        to: CivilDate::from_naive(days.1),
        confirmed,
        counts,
        items,
        total,
        page,
    })
}

fn issue_wire(
    issue: &Issue<'_>,
    scope: &Scope,
    records: &Records,
    names: &std::collections::HashMap<Uuid, kernel::EmployeeRef>,
    may_act: bool,
) -> SheetBoardIssue {
    let (person, day) = (issue.line.person, issue.line.day);
    let item = issue.kind.item();
    let decision = records.decision(person.facts.id, day, item);
    let waived = item == Decidable::Policy && decision.is_some();
    // Settled as not worked: the day is taken whole, its minutes not again (T-0280).
    let policy = records.policy(scope, person.facts.id);
    let whole_day = records.value(person.facts.id, day).takes_the_day(&policy);
    SheetBoardIssue {
        kind: issue.kind,
        state: issue.state,
        employee: person.name.clone(),
        org_unit_id: person.facts.org_unit_id,
        work_date: CivilDate::from_naive(day.date),
        own_record: person.own,
        facts_key: day.facts(item).key(),
        day_status: day.status,
        check_in: day.check_in.map(Timestamp::from_datetime),
        check_out: day.check_out.map(Timestamp::from_datetime),
        late_minutes: day.late_minutes,
        early_leave_minutes: day.early_leave_minutes,
        short_minutes: day.short_minutes,
        deducted_minutes: if waived || item != Decidable::Policy || whole_day {
            0
        } else {
            day.deducted_minutes(&policy)
        },
        deduction_exempt: day.deduction_exempt,
        decision: decision.map(|d| SheetDecision {
            id: d.id,
            decision: d.code,
            accepted_minutes: d.accepted_minutes,
            reason: d.reason.clone(),
            decided_by: names.get(&d.by).cloned(),
            decided_at: Timestamp::from_datetime(d.at),
        }),
        day_changed: issue.line.day_changed,
        actions: if may_act {
            actions_of(issue.kind, issue.state, decision.is_some())
        } else {
            Vec::new()
        },
    }
}

// --- actions --------------------------------------------------------------------------------------

/// The month sheet decision an APPLY or a WAIVE writes on an issue of `kind`; none when the action
/// does not apply (late / early / short minutes count by themselves; that the day of a missing punch was not worked is said on
/// the month sheet, with a reason).
const fn decision_for(action: SheetBoardAction, kind: SheetBoardKind) -> Option<SheetDecisionCode> {
    match (action, kind.item()) {
        (SheetBoardAction::Apply, Decidable::Absence) => Some(SheetDecisionCode::Confirmed),
        (SheetBoardAction::Waive, Decidable::Absence) => Some(SheetDecisionCode::Excused),
        (SheetBoardAction::Waive, Decidable::Policy) => Some(SheetDecisionCode::Waived),
        (SheetBoardAction::Waive, Decidable::MissingPunch) => Some(SheetDecisionCode::Kept),
        _ => None,
    }
}

impl From<SheetRefusalCode> for SheetBoardRefusalCode {
    fn from(code: SheetRefusalCode) -> Self {
        match code {
            SheetRefusalCode::NotFound => SheetBoardRefusalCode::NotFound,
            SheetRefusalCode::OutOfReach => SheetBoardRefusalCode::OutOfReach,
            SheetRefusalCode::OwnRecord => SheetBoardRefusalCode::OwnRecord,
            SheetRefusalCode::DayChanged => SheetBoardRefusalCode::DayChanged,
            SheetRefusalCode::AlreadyDecided => SheetBoardRefusalCode::AlreadyDecided,
            SheetRefusalCode::Duplicate => SheetBoardRefusalCode::Duplicate,
            // The reason is checked for the whole call and no minutes are sent: these mean the
            // action does not fit the issue.
            SheetRefusalCode::NotApplicable
            | SheetRefusalCode::ReasonRequired
            | SheetRefusalCode::InvalidReason
            | SheetRefusalCode::InvalidMinutes => SheetBoardRefusalCode::NotApplicable,
        }
    }
}

/// The reason of the call: required with WAIVE, refused with UNDO, 3-300 characters.
fn reason_of(input: &SheetBoardActionInput) -> Result<Option<&str>, AppError> {
    let reason = check_text(input.reason.as_deref(), 3, 300)
        .map_err(|()| invalid("reason", "INVALID_LENGTH"))?;
    match (input.action, reason) {
        (SheetBoardAction::Waive, None) => Err(invalid("reason", "REQUIRED")),
        (SheetBoardAction::Undo, Some(_)) => Err(invalid("reason", "NOT_ALLOWED")),
        _ => Ok(reason),
    }
}

/// The issue still is of `kind` on that day: same sheet row and, for minutes, the same first kind.
fn is_kind(records: &Records, row: &SheetBoardRowInput) -> bool {
    let date = row.work_date.as_naive();
    let Some(day) = records.day(row.employee_id, date) else {
        return false;
    };
    let item = row.kind.item();
    if !day.has(item) {
        return false;
    }
    match row.kind {
        SheetBoardKind::Absence => pending_leave_on(records, row.employee_id, date).is_none(),
        SheetBoardKind::Late => day.late_minutes > 0,
        SheetBoardKind::EarlyLeave => day.late_minutes == 0 && day.early_leave_minutes > 0,
        SheetBoardKind::ShortHours => {
            day.late_minutes == 0 && day.early_leave_minutes == 0 && day.short_minutes > 0
        }
        SheetBoardKind::MissingPunch => true,
    }
}

/// APPLY, WAIVE or UNDO on 1-200 issues (`time.sheet.manage` covering each person), answered issue
/// by issue: the good ones are kept. Each writes or ends one month sheet decision, audited as the
/// sheet audits it. 409 `SHEET_CONFIRMED` for the whole call on a confirmed sheet.
pub async fn act(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    of: impl Into<SheetOf>,
    month: &str,
    input: &SheetBoardActionInput,
) -> Result<SheetBoardActionResult, AppError> {
    let of = of.into();
    let range = month_of(month)?;
    let rows = &input.rows;
    if rows.is_empty() {
        return Err(invalid("rows", "REQUIRED"));
    }
    if rows.len() > MAX_DECISIONS {
        return Err(invalid("rows", "TOO_MANY"));
    }
    let reason = reason_of(input)?;
    if input.action != SheetBoardAction::Undo
        && let Some(index) = rows.iter().position(|row| row.facts_key.is_none())
    {
        return Err(invalid(&format!("rows[{index}].facts_key"), "REQUIRED"));
    }
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let (grants, mut scope) =
        open_for_write(module, &mut tx, caller, SHEET_MANAGE, of, range).await?;
    let sheet = lock_scope(&mut tx, &mut scope).await?;
    let ids: HashSet<Uuid> = rows.iter().map(|row| row.employee_id).collect();
    let people = people_of(&mut tx, caller, &scope, Some(&ids)).await?;
    let records = records_of(module, &mut tx, &scope, &people).await?;
    let own_refused = people.iter().any(|person| person.own) && !is_owner(&mut tx, caller).await?;

    let mut seen: HashSet<(Uuid, NaiveDate, Decidable)> = HashSet::new();
    let mut results = Vec::with_capacity(rows.len());
    for row in rows {
        let key = (row.employee_id, row.work_date.as_naive(), row.kind.item());
        let person = people.iter().find(|p| p.facts.id == row.employee_id);
        let checked = match person {
            None if grants.has_all() => Err(SheetBoardRefusalCode::NotFound),
            None => Err(SheetBoardRefusalCode::OutOfReach),
            Some(person) if !covers(&grants, caller, person) => {
                Err(SheetBoardRefusalCode::OutOfReach)
            }
            Some(person) if person.own && own_refused => Err(SheetBoardRefusalCode::OwnRecord),
            Some(_) if !seen.insert(key) => Err(SheetBoardRefusalCode::Duplicate),
            Some(_) => match input.action {
                SheetBoardAction::Undo => {
                    undo_one(&mut tx, caller, meta, sheet, &records, key).await?
                }
                action => {
                    decide_one(&mut tx, caller, meta, sheet, &records, action, reason, row).await?
                }
            },
        };
        results.push(SheetBoardRowResult {
            employee_id: row.employee_id,
            work_date: row.work_date,
            kind: row.kind,
            outcome: if checked.is_ok() {
                SheetBoardOutcome::Done
            } else {
                SheetBoardOutcome::Refused
            },
            decision_id: checked.ok(),
            code: checked.err(),
        });
    }
    tx.commit().await?;
    let total = count(results.len());
    let done = count(results.iter().filter(|r| r.decision_id.is_some()).count());
    Ok(SheetBoardActionResult {
        done,
        refused: total - done,
        results,
    })
}

/// APPLY or WAIVE on one issue: the month sheet decision, checked and stored as the sheet does it.
#[allow(clippy::too_many_arguments)]
async fn decide_one(
    tx: &mut db::TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    sheet: Uuid,
    records: &Records,
    action: SheetBoardAction,
    reason: Option<&str>,
    row: &SheetBoardRowInput,
) -> Result<Result<Uuid, SheetBoardRefusalCode>, AppError> {
    let Some(code) = decision_for(action, row.kind) else {
        return Ok(Err(SheetBoardRefusalCode::NotApplicable));
    };
    // Checked for every row before the call began.
    let facts_key = row.facts_key.clone().unwrap_or_default();
    if !is_kind(records, row) {
        return Ok(Err(SheetBoardRefusalCode::NotApplicable));
    }
    let input = SheetDecisionInput {
        employee_id: row.employee_id,
        work_date: row.work_date,
        decision: code,
        accepted_minutes: None,
        reason: reason.map(str::to_owned),
        facts_key,
    };
    let checked = match check_decision(records, &input) {
        Ok(checked) => checked,
        Err(refusal) => return Ok(Err(refusal.into())),
    };
    let id = store(tx, caller, sheet, records, &input, &checked).await?;
    record(
        tx,
        caller,
        meta,
        SHEET_DECIDE,
        ("time_sheet_decision", id),
        (
            None,
            Some(json!({
                "sheet_id": sheet, "employee_id": input.employee_id,
                "work_date": input.work_date, "item": code.item().db_value(),
                "decision": code.db_value(),
                "accepted_minutes": checked.accepted_minutes,
            })),
        ),
    )
    .await?;
    Ok(Ok(id))
}

/// UNDO on one issue: ends the decision in force on that row, also one whose day changed since.
async fn undo_one(
    tx: &mut db::TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    sheet: Uuid,
    records: &Records,
    (employee, date, item): (Uuid, NaiveDate, Decidable),
) -> Result<Result<Uuid, SheetBoardRefusalCode>, AppError> {
    let Some(decision) = records.decisions.get(&(employee, date, item)) else {
        return Ok(Err(SheetBoardRefusalCode::NothingToUndo));
    };
    end_decision(tx, caller, decision.id).await?;
    record(
        tx,
        caller,
        meta,
        SHEET_UNDO,
        ("time_sheet_decision", decision.id),
        (
            Some(json!({
                "sheet_id": sheet, "employee_id": employee, "work_date": date,
                "item": item.db_value(), "decision": decision.code.db_value(),
            })),
            None,
        ),
    )
    .await?;
    Ok(Ok(decision.id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_action_writes_the_decision_of_the_sheet() {
        use SheetBoardAction::{Apply, Undo, Waive};
        use SheetBoardKind::{Absence, EarlyLeave, Late, MissingPunch, ShortHours};
        assert_eq!(
            decision_for(Apply, Absence),
            Some(SheetDecisionCode::Confirmed)
        );
        assert_eq!(
            decision_for(Waive, Absence),
            Some(SheetDecisionCode::Excused)
        );
        assert_eq!(
            decision_for(Waive, MissingPunch),
            Some(SheetDecisionCode::Kept)
        );
        for kind in [Late, EarlyLeave, ShortHours] {
            assert_eq!(decision_for(Waive, kind), Some(SheetDecisionCode::Waived));
            assert_eq!(decision_for(Apply, kind), None, "{kind:?}");
        }
        assert_eq!(decision_for(Apply, MissingPunch), None);
        for kind in SheetBoardKind::ALL {
            assert_eq!(decision_for(Undo, kind), None);
            // A board decision is a sheet decision of the same row.
            for action in [Apply, Waive] {
                if let Some(code) = decision_for(action, kind) {
                    assert_eq!(code.item(), kind.item());
                }
            }
        }
    }

    #[test]
    fn states_and_actions_follow_the_sheet_row() {
        use SheetBoardKind::{Absence, Late, MissingPunch};
        use SheetBoardState::{Applied, Open, Waived};
        use SheetItemState::{Decided, Settled};
        let open = SheetItemState::Open;
        assert_eq!(state_of(Absence, open, None, false), Open);
        assert_eq!(
            state_of(Absence, Decided, Some(SheetDecisionCode::Confirmed), false),
            Applied
        );
        assert_eq!(
            state_of(Absence, Decided, Some(SheetDecisionCode::Excused), false),
            Waived
        );
        assert_eq!(state_of(Absence, Settled, None, false), Applied);
        assert_eq!(state_of(Late, Settled, None, false), Applied);
        assert_eq!(
            state_of(Late, Decided, Some(SheetDecisionCode::Waived), false),
            Waived
        );
        assert_eq!(state_of(MissingPunch, open, None, false), Open);
        assert_eq!(
            state_of(MissingPunch, Decided, Some(SheetDecisionCode::Kept), false),
            Waived
        );
        assert_eq!(
            state_of(
                MissingPunch,
                Decided,
                Some(SheetDecisionCode::NotWorked),
                false
            ),
            Applied
        );
        assert_eq!(state_of(MissingPunch, Settled, None, false), Waived);
        // T-0284: nothing is deducted for an exempt day, and nothing is to be done about it.
        for kind in [Absence, Late, MissingPunch] {
            assert_eq!(state_of(kind, Settled, None, true), Waived, "{kind:?}");
        }
        assert!(actions_of(Absence, Waived, false).is_empty());

        use SheetBoardAction::{Apply, Undo, Waive};
        assert_eq!(actions_of(Absence, Open, false), vec![Apply, Waive]);
        assert_eq!(actions_of(MissingPunch, Open, false), vec![Waive]);
        assert_eq!(actions_of(Late, Applied, false), vec![Waive]);
        assert_eq!(actions_of(Late, Waived, true), vec![Undo]);
        assert_eq!(actions_of(Absence, Applied, true), vec![Undo]);
        assert_eq!(actions_of(Absence, Waived, true), vec![Undo]);
        // Settled on a confirmed sheet without a decision: nothing (and a confirmed sheet shows none).
        assert_eq!(actions_of(MissingPunch, Waived, false), Vec::new());
    }

    #[test]
    fn a_broken_cursor_is_refused() {
        for cursor in ["", "2026-11-02", "2026-11-02_0", "2026-11-02_x_0", "x_0_0"] {
            assert!(parse_cursor(cursor, &[]).is_err(), "{cursor}");
        }
    }
}
