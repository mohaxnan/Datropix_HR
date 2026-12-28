//! What a roster change does to the requests of a day whose published shift it removes or replaces (card
//! T-0262 slice 3). Nothing vanishes silently:
//!
//! - a request that WAITS (overtime or short absence) is closed: its approval request is cancelled with the
//!   history reason [`SHIFT_REMOVED`] in the same transaction, the request becomes CANCELLED, the change is
//!   audited with the reason, and the requester and the employee are told
//!   (`REQUEST_CLOSED_SHIFT_REMOVED`, ids and the day only);
//! - an APPROVED one is never changed here: it is listed in the answer of the roster action, for HR to decide
//!   (take it back, or leave it).
//!
//! "Removed or replaced": the day had a work plan from the published schedule (whatever gave it: his own
//! assignment, his unit's, the company default) and after the change the pattern or the plan of the day is
//! another one (a rest day, no schedule, other hours, another pattern). Both kinds of request were judged
//! against the plan that is gone (the hours of an absence lie inside it; the overtime conditions and what was
//! counted were read from it), so a replacement closes them like a removal. A change that leaves the pattern
//! and the plan of the day as they were (the place only, the same pattern again) touches nothing. A day that
//! had no work plan before is not looked at (overtime asked for on a rest day stays).
//!
//! Reach: the caller's right is the roster change itself (`time.roster.publish` on the employee); every
//! waiting request on a changed day is closed. The LIST he gets back holds only the employees his
//! `time.attendance.read` covers; `closed` counts them all.

use std::collections::{BTreeSet, HashMap};

use access::Caller;
use audit::{Actor, RequestMeta};
use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, CivilDate};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::book::{ShiftBook, load_book, unit_chains};
use crate::shifts::ShiftAssignment;
use crate::{
    ATTENDANCE_READ, Attendance, MODULE, employee_target, overtime_request, short_absence,
};

/// The reason code on the CANCEL history row of the approval request (`approval_history.reason`).
pub const SHIFT_REMOVED: &str = "shift_removed";
/// The reason in the audit entries of the closed requests.
const AUDIT_REASON: &str = "SHIFT_REMOVED";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RosterRequestKind {
    /// An overtime request (`/v1/time/overtime-requests/{id}`).
    Overtime,
    /// A short absence (`/v1/time/short-absences/{id}`).
    ShortAbsence,
}

impl RosterRequestKind {
    /// The approvals request type, as the notice names it.
    const fn type_code(self) -> &'static str {
        match self {
            RosterRequestKind::Overtime => overtime_request::APPROVAL_TYPE_CODE,
            RosterRequestKind::ShortAbsence => short_absence::APPROVAL_TYPE_CODE,
        }
    }
}

/// Where the request stood before the roster change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RosterRequestStatus {
    /// It waited: the publish (or unpublish) closes it. In an answer: it was closed.
    Pending,
    /// Approved: never changed by the roster, HR decides.
    Approved,
}

/// One request on a day whose published shift a roster change removes or replaces.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RosterAffectedRequest {
    pub request_id: Uuid,
    pub kind: RosterRequestKind,
    pub status: RosterRequestStatus,
    pub employee_id: Uuid,
    pub work_date: CivilDate,
    /// Its approval request (history at `/v1/approvals/requests/{id}`).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub approval_request_id: Option<Uuid>,
}

/// A waiting or approved request, as its own module reads it for the roster.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OpenRequest {
    pub id: Uuid,
    pub kind: RosterRequestKind,
    pub employee_id: Uuid,
    pub work_date: NaiveDate,
    pub pending: bool,
    pub approval_request_id: Option<Uuid>,
    pub requested_by: Option<Uuid>,
}

impl OpenRequest {
    fn wire(&self, status: RosterRequestStatus) -> RosterAffectedRequest {
        RosterAffectedRequest {
            request_id: self.id,
            kind: self.kind,
            status,
            employee_id: self.employee_id,
            work_date: CivilDate::from_naive(self.work_date),
            approval_request_id: self.approval_request_id,
        }
    }
}

/// The days a roster change can reach: of `employees` (`None` = everybody, an org-unit change) from `from`
/// until `to` (`None` = open-ended).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Window {
    pub employees: Option<Vec<Uuid>>,
    pub from: NaiveDate,
    pub to: Option<NaiveDate>,
}

/// The schedule after the change: a book and whether its drafts count as published (a preview, or a publish
/// judged before its rows are written).
pub(crate) type After<'a> = (&'a ShiftBook, bool);

/// The published shift of `date` is removed or replaced (see the module docs).
pub(crate) fn shift_removed(
    before: &ShiftBook,
    (after, with_drafts): After<'_>,
    (employee, units): (Uuid, &[Uuid]),
    date: NaiveDate,
) -> bool {
    let ramadan = before.ramadan(employee, date);
    let was = before.resolve(employee, units, date, false);
    let Some(plan) = before
        .plan(&was, date, ramadan)
        .filter(|plan| plan.work_day)
    else {
        return false;
    };
    let now = after.resolve(employee, units, date, with_drafts);
    was.shift_id != now.shift_id || after.plan(&now, date, ramadan).as_ref() != Some(&plan)
}

/// The waiting and approved requests of the window that stand on a day whose shift the change removes or
/// replaces, by day, employee and kind. Reads only.
pub(crate) async fn on_removed_shifts(
    tx: &mut TenantTx,
    window: &Window,
    before: &ShiftBook,
    after: After<'_>,
) -> Result<Vec<OpenRequest>, AppError> {
    let employees = window.employees.as_deref();
    let mut open = overtime_request::open_between(tx, employees, window.from, window.to).await?;
    open.extend(short_absence::open_between(tx, employees, window.from, window.to).await?);
    if open.is_empty() {
        return Ok(open);
    }
    let ids: BTreeSet<Uuid> = open.iter().map(|r| r.employee_id).collect();
    let mut facts = Vec::new();
    for id in ids {
        if let Some(employee) = people::directory::employee_facts(tx, id).await? {
            facts.push(employee);
        }
    }
    let chains = unit_chains(tx, &facts).await?;
    let no_units = Vec::new();
    open.retain(|request| {
        let units = chains.get(&request.employee_id).unwrap_or(&no_units);
        let who = (request.employee_id, units.as_slice());
        shift_removed(before, after, who, request.work_date)
    });
    open.sort_by_key(|r| (r.work_date, r.employee_id, r.kind, r.id));
    Ok(open)
}

/// What [`close`] did.
#[derive(Debug, Default)]
pub(crate) struct Outcome {
    /// The requests that waited and are closed now.
    pub closed: Vec<OpenRequest>,
    /// The approved ones, left as they are.
    pub approved: Vec<OpenRequest>,
}

impl Outcome {
    /// For the audit entry of the roster action: ids only.
    pub fn audit(&self) -> Value {
        let ids =
            |requests: &[OpenRequest]| -> Vec<Uuid> { requests.iter().map(|r| r.id).collect() };
        json!({
            "reason": AUDIT_REASON,
            "closed_request_ids": ids(&self.closed),
            "approved_request_ids_left": ids(&self.approved),
        })
    }

    /// The list for the caller: closed first as PENDING, then the approved ones.
    pub fn list(&self) -> Vec<(&OpenRequest, RosterRequestStatus)> {
        let closed = self
            .closed
            .iter()
            .map(|r| (r, RosterRequestStatus::Pending));
        let approved = self
            .approved
            .iter()
            .map(|r| (r, RosterRequestStatus::Approved));
        closed.chain(approved).collect()
    }
}

/// As a preview shows them: nothing is changed.
pub(crate) fn as_found(found: &[OpenRequest]) -> Vec<(&OpenRequest, RosterRequestStatus)> {
    found
        .iter()
        .map(|r| {
            let status = if r.pending {
                RosterRequestStatus::Pending
            } else {
                RosterRequestStatus::Approved
            };
            (r, status)
        })
        .collect()
}

/// Closes the waiting requests of `found` and leaves the approved ones (see the module docs). In the
/// transaction of the roster change.
pub(crate) async fn close(
    module: &Attendance,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    found: Vec<OpenRequest>,
) -> Result<Outcome, AppError> {
    let actor = Actor::from_principal(&caller.principal);
    let mut outcome = Outcome::default();
    let mut members: HashMap<Uuid, Option<Uuid>> = HashMap::new();
    for request in found {
        if !request.pending {
            outcome.approved.push(request);
            continue;
        }
        if let Some(approval) = request.approval_request_id {
            let cancelled = approvals::requests::cancel_by_module(
                &module.approvals,
                tx,
                (&actor, meta),
                MODULE,
                approval,
                SHIFT_REMOVED,
            )
            .await?;
            if !cancelled {
                // Decided a moment ago; the decision job has not written it yet. It is applied as decided:
                // an approval is listed for HR, a refusal needs nothing.
                let status = approvals::requests::status_of(tx, approval).await?;
                if status == Some(approvals::requests::RequestStatus::Approved) {
                    outcome.approved.push(request);
                }
                continue;
            }
        }
        let closed = match request.kind {
            RosterRequestKind::Overtime => {
                overtime_request::close_removed(tx, (&actor, meta), &request, AUDIT_REASON).await?
            }
            RosterRequestKind::ShortAbsence => {
                short_absence::close_removed(tx, (&actor, meta), &request, AUDIT_REASON).await?
            }
        };
        if !closed {
            continue;
        }
        if let Some(approval) = request.approval_request_id {
            let member = match members.get(&request.employee_id) {
                Some(member) => *member,
                None => {
                    let member = people::directory::employee_facts(tx, request.employee_id)
                        .await?
                        .and_then(|employee| employee.membership_id);
                    members.insert(request.employee_id, member);
                    member
                }
            };
            // Whoever asked and whom it is about; never the one who is changing the roster himself.
            let recipients: Vec<Uuid> = [request.requested_by, member]
                .into_iter()
                .flatten()
                .filter(|member| *member != caller.principal.membership_id)
                .collect();
            let notice = alerts::Notice::new(
                alerts::NotificationKind::RequestClosedShiftRemoved,
                alerts::EntityType::ApprovalRequest,
                approval,
            )
            .about(Some(request.employee_id))
            .with(alerts::NotificationParams {
                request_type_code: Some(request.kind.type_code().to_owned()),
                due_date: Some(CivilDate::from_naive(request.work_date)),
                ..alerts::NotificationParams::default()
            });
            alerts::notify(tx, &notice, &recipients).await?;
        }
        outcome.closed.push(request);
    }
    Ok(outcome)
}

/// The direct assignment routes (`/v1/time/shift-assignments`, T-0120) write and delete published rows with no
/// draft: `assignment` was just written or deleted and `before` is the book from before it. Closes like a
/// publish; the answer of those routes has no list, so what was closed and what was left approved stands in
/// their audit entry (the value returned).
pub(crate) async fn after_direct_change(
    module: &Attendance,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    before: &ShiftBook,
    assignment: &ShiftAssignment,
) -> Result<Value, AppError> {
    let window = Window {
        employees: assignment.employee_id.map(|employee| vec![employee]),
        from: assignment.effective_from.as_naive(),
        to: assignment.effective_to.map(|day| day.as_naive()),
    };
    let now = load_book(tx).await?;
    let found = on_removed_shifts(tx, &window, before, (&now, false)).await?;
    Ok(close(module, tx, caller, meta, found).await?.audit())
}

/// The requests of the employees the caller may read attendance of (`time.attendance.read`), in order.
pub(crate) async fn visible(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    requests: Vec<(&OpenRequest, RosterRequestStatus)>,
) -> Result<Vec<RosterAffectedRequest>, AppError> {
    if requests.is_empty() {
        return Ok(Vec::new());
    }
    let Ok(grants) = caller.grants(tx, ATTENDANCE_READ).await else {
        return Ok(Vec::new());
    };
    let mut seen: HashMap<Uuid, bool> = HashMap::new();
    let mut out = Vec::new();
    for (request, status) in requests {
        let covered = match seen.get(&request.employee_id) {
            Some(covered) => *covered,
            None => {
                let covered = grants.has_all()
                    || match employee_target(tx, request.employee_id).await? {
                        Some((_, target)) => grants.covers(&caller.principal, &target),
                        None => false,
                    };
                seen.insert(request.employee_id, covered);
                covered
            }
        };
        if covered {
            out.push(request.wire(status));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use chrono::Utc;

    use super::*;
    use crate::book::{AssignmentKind, AssignmentRow, AssignmentStatus};
    use crate::patterns::tests::record;

    /// Monday.
    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 14).unwrap()
    }

    fn temporary(shift: Option<Uuid>, employee: Uuid, status: AssignmentStatus) -> AssignmentRow {
        AssignmentRow {
            id: Uuid::now_v7(),
            shift_id: shift,
            employee_id: Some(employee),
            org_unit_id: None,
            from: day(),
            to: Some(day()),
            kind: AssignmentKind::Temporary,
            status,
            weekdays: None,
            rest_day: shift.is_none(),
            note: None,
            published_at: (status == AssignmentStatus::Published).then(Utc::now),
        }
    }

    #[test]
    fn a_shift_is_removed_when_the_pattern_or_the_plan_of_the_day_is_another_one() {
        use AssignmentStatus::{Draft, Published};
        let employee = Uuid::now_v7();
        let default = record(8, true);
        let evening = record(14, false);
        let patterns = || vec![default.clone(), evening.clone()];
        let book = |rows| ShiftBook::for_test(patterns(), rows, vec![], vec![]);
        let before = book(vec![]);
        let who = (employee, &[][..]);
        let removed =
            |after: &ShiftBook, drafts| shift_removed(&before, (after, drafts), who, day());

        // Nothing changed; a draft does not count until it is judged as published.
        assert!(!removed(&before, false));
        let rest = book(vec![temporary(None, employee, Draft)]);
        assert!(!removed(&rest, false));
        // A rest day, another pattern: the shift is gone.
        assert!(removed(&rest, true));
        assert!(removed(
            &book(vec![temporary(Some(evening.id), employee, Published)]),
            false
        ));
        // The same pattern again leaves the day as it was.
        assert!(!removed(
            &book(vec![temporary(Some(default.id), employee, Published)]),
            false
        ));

        // A day without a work plan has no shift to lose: a rest day that gets one, a Friday of the pattern.
        let was_rest = book(vec![temporary(None, employee, Published)]);
        let now_work = book(vec![temporary(Some(evening.id), employee, Published)]);
        assert!(!shift_removed(&was_rest, (&now_work, false), who, day()));
        let friday = NaiveDate::from_ymd_opt(2026, 12, 18).unwrap();
        assert!(!shift_removed(&before, (&rest, true), who, friday));
        // Taking the evening shift back to draft falls back to the company pattern: removed as well.
        assert!(shift_removed(&now_work, (&before, false), who, day()));
    }
}
