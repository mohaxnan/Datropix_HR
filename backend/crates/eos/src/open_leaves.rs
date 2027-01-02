//! Leaves that are still open when somebody is settled (T-0153 q1190-3, q1190-5, q1190-6).
//!
//! Once a settlement was sent, a leave it counted is neither approved nor changed any more (`leave::cancel::SETTLED`): one that is
//! still open could only be refused, and its days or its pay would be lost. So nothing is sent while there is one (409
//! `open_leaves`), whatever its type: one that waits is decided or withdrawn first ([`WAITING`]), one that is decided is applied
//! first ([`NOT_APPLIED`]). [`Settlement::open_leaves`] names them (q1190-9, q1190-10).
//!
//! At the approval both are asked again: an open leave, of a settlement sent before this rule, sends it back to DRAFT with
//! [`LEAVE_WAITING`], and a leave balance that moved, for it can be corrected by hand, with [`BALANCE_CHANGED`] (q1190-7).
//!
//! Locks: the sending has the settlement's row and then tries [`crate::leavers`]' lock of the person alone. Leave tries the same lock shared, after
//! its own row, and then the settlement's row. Nobody waits for it, so it is in no deadlock.

use db::TenantTx;
use kernel::{AppError, CivilDate};
use leave::changes::LeaveChangeKind;
use serde::Serialize;
use uuid::Uuid;

use crate::conflict;
use crate::settlements::{Settlement, SettlementStatus};

/// Warning: [`Settlement::open_leaves`] is not empty. The approval of a settlement sends it back to DRAFT with this.
pub const LEAVE_WAITING: &str = "LEAVE_WAITING";
/// Warning: the annual leave balance of the last working day is not the one the settlement pays. Recalculate; its approval sends it back to
/// DRAFT with this.
pub const BALANCE_CHANGED: &str = "LEAVE_BALANCE_CHANGED";
/// 409 `open_leaves` at the sending: one is decided and not applied yet.
pub const NOT_APPLIED: &str = "LEAVE_NOT_APPLIED";
/// 409 `open_leaves` at the sending: one waits for an answer.
pub const WAITING: &str = "OPEN_LEAVES_WAITING";

/// A leave request, or a change of an approved leave, that is still open. Its type is not said: it can be private.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementOpenLeave {
    /// The leave request, or the change.
    pub id: Uuid,
    /// The leave: the same as `id` unless `change` is there.
    pub leave_request_id: Uuid,
    /// The change of an approved leave that waits. Not sent for a leave request.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub change: Option<LeaveChangeKind>,
    /// Where it is decided. Not sent for one that is in no approval.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval_request_id: Option<Uuid>,
    /// The leave as it stands.
    pub start_date: CivilDate,
    pub end_date: CivilDate,
    /// Hundredths of a day of the leave; for a change, how many it adds (below 0 = takes away).
    pub days_x100: i64,
    /// Hundredths of a day that his annual balance has less now because this is open (0 = none): they are off the balance already.
    /// `leave_days_x100` of this settlement lacks them too, unless this was asked for after the last calculation. Then `warnings` has
    /// LEAVE_BALANCE_CHANGED, and the next calculation takes them off.
    pub held_x100: i64,
    /// Hundredths of a day that his annual balance has more when this is approved than when it is refused. Below 0: a request or an
    /// extension, whose days (`held_x100`) come back when it is refused. Above 0: a cancellation or an early return, whose days come
    /// back when it is approved. 0: the answer does not move that balance.
    pub moves_x100: i64,
    /// It is decided, and the answer is applied in a moment: the sending is refused until then. `false` = it waits for an answer.
    pub decided: bool,
}

/// What is open of the person of `s` that it counts. A cancelled settlement counts nothing.
async fn of(tx: &mut TenantTx, s: &Settlement) -> Result<Vec<SettlementOpenLeave>, AppError> {
    if s.status == SettlementStatus::Cancelled {
        return Ok(Vec::new());
    }
    let last_day = s.last_working_day.as_naive();
    let found = leave::open::open_leaves(tx, s.employee_id, last_day).await?;
    Ok(found
        .into_iter()
        .map(|one| SettlementOpenLeave {
            id: one.id,
            leave_request_id: one.leave_request_id,
            change: one.change,
            approval_request_id: one.approval_request_id,
            start_date: CivilDate::from_naive(one.start_date),
            end_date: CivilDate::from_naive(one.end_date),
            days_x100: one.days_x100,
            held_x100: one.held_x100,
            moves_x100: one.moves_x100,
            decided: one.decided,
        })
        .collect())
}

/// Is the balance another one than `s` pays?
async fn balance_differs(tx: &mut TenantTx, s: &Settlement) -> Result<bool, AppError> {
    let last_day = s.last_working_day.as_naive();
    let now = leave::payroll::annual_days(tx, s.employee_id, last_day).await?;
    Ok(match s.leave_days_exact {
        Some(paid) => now.map_or(0, |days| days.exact).max(0) != paid,
        // From before the exact days were kept, or without annual leave.
        None => now.map_or(0, |days| days.x100).max(0) != s.leave_days_x100,
    })
}

/// The warning with which the approval of `s` sends it back: a leave is open, or the balance moved since the sending.
pub(crate) async fn stops_confirming(
    tx: &mut TenantTx,
    s: &Settlement,
) -> Result<Option<&'static str>, AppError> {
    if !of(tx, s).await?.is_empty() {
        return Ok(Some(LEAVE_WAITING));
    }
    Ok(balance_differs(tx, s).await?.then_some(BALANCE_CHANGED))
}

/// Fills `open_leaves` of a settlement that is read on its own and says [`LEAVE_WAITING`], and [`BALANCE_CHANGED`] until it is
/// confirmed.
pub(crate) async fn say(tx: &mut TenantTx, s: &mut Settlement) -> Result<(), AppError> {
    let open = matches!(
        s.status,
        SettlementStatus::Draft | SettlementStatus::PendingApproval
    );
    if open && !s.warnings.iter().any(|w| w == BALANCE_CHANGED) && balance_differs(tx, s).await? {
        s.warnings.push(BALANCE_CHANGED.to_owned());
    }
    s.open_leaves = of(tx, s).await?;
    // Kept by an approval that sent it back: true only while one is open.
    s.warnings.retain(|w| w != LEAVE_WAITING);
    if !s.open_leaves.is_empty() {
        s.warnings.push(LEAVE_WAITING.to_owned());
    }
    Ok(())
}

/// The draft `s` is being sent: 409 while a leave it counts is open. The caller has the person's lock
/// ([`crate::leavers::hold_against_leave`]).
pub(crate) async fn refuse_open(tx: &mut TenantTx, s: &Settlement) -> Result<(), AppError> {
    let open = of(tx, s).await?;
    let (message, code) = if open.iter().any(|one| one.decided) {
        (
            "A leave of the employee was decided a moment ago and is being applied; try again in a moment.",
            NOT_APPLIED,
        )
    } else if open.is_empty() {
        return Ok(());
    } else {
        (
            "A leave of the employee still waits for an answer. Decide or withdraw it first: once the settlement is sent it can only be refused.",
            WAITING,
        )
    };
    Err(conflict(message, "open_leaves", code))
}
