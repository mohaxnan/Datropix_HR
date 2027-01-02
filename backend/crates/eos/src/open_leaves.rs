//! Leaves that are still open when somebody is settled (T-0153 q1190-3, q1190-5, q1190-6).
//!
//! Once a settlement was sent, a leave it counted is neither approved nor changed any more (`leave::cancel::SETTLED`). So before:
//! - a leave whose approval is over but not applied yet stops the sending (409 [`NOT_APPLIED`]): the balance does not show its
//!   answer, and it would be applied after the settlement;
//! - one that still waits is named ([`Settlement::open_leaves`]). If its answer can move the paid balance, HR decides it first (409
//!   [`HOLDS_BALANCE`]). After the sending it can only be refused: the days of a request would be neither taken nor paid, and those
//!   of a cancellation or an early return not given back (q1190-9).
//! - with one that cannot move it HR may go on by naming it ([`SettlementSubmitInput::seen_open_leaves`], else 409 [`UNSEEN`]). The audit
//!   keeps who went on and with which.
//!
//! At the approval the leave balance is read again, for it can be corrected by hand since: another one sends the settlement back to
//! DRAFT with [`BALANCE_CHANGED`] (q1190-7). So does an open leave that can move it, of a settlement sent before this rule.
//!
//! Locks: the sending has the settlement's row and then tries [`crate::leavers`]' lock of the person alone. Leave tries the same lock shared, after
//! its own row, and then the settlement's row. Nobody waits for it, so it is in no deadlock.

use db::TenantTx;
use kernel::{AppError, CivilDate};
use leave::changes::LeaveChangeKind;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::conflict;
use crate::settlements::{Settlement, SettlementStatus};

/// Warning: [`Settlement::open_leaves`] is not empty.
pub const LEAVE_WAITING: &str = "LEAVE_WAITING";
/// Warning: the annual leave balance of the last working day is not the one the settlement pays. Recalculate; its approval sends it back to
/// DRAFT with this.
pub const BALANCE_CHANGED: &str = "LEAVE_BALANCE_CHANGED";
/// 409 `open_leaves` at the sending: one is decided and not applied yet.
pub const NOT_APPLIED: &str = "LEAVE_NOT_APPLIED";
/// 409 `open_leaves` at the sending: the answer to one that waits can move the balance this pays, up or down. Naming it does not help.
pub const HOLDS_BALANCE: &str = "OPEN_LEAVES_HOLD_BALANCE";
/// 409 `open_leaves` at the sending: one waits for an answer that the sender did not name.
pub const UNSEEN: &str = "OPEN_LEAVES_UNSEEN";

/// A leave request, or a change of an approved leave, that is still open. Its type is not said: it can be private.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementOpenLeave {
    /// Send it in `seen_open_leaves` to go on, when `moves_x100` is 0.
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
    /// LEAVE_BALANCE_CHANGED, and the next calculation takes them off; the sending calculates again as well.
    pub held_x100: i64,
    /// Hundredths of a day that his annual balance has more when this is approved than when it is refused. Below 0: a request or an
    /// extension, whose days (`held_x100`) come back when it is refused. Above 0: a cancellation or an early return, whose days come
    /// back when it is approved. Not 0: the settlement is not sent before this is decided (409 OPEN_LEAVES_HOLD_BALANCE). 0: the answer
    /// cannot move the balance, and HR may go on by naming this.
    pub moves_x100: i64,
    /// It is decided, and the answer is applied in a moment: the sending is refused until then. `false` = it waits for an answer.
    pub decided: bool,
}

/// Sending a settlement. Without a body: nothing was seen.
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SettlementSubmitInput {
    /// The `id` of each of `open_leaves` that the sender saw and goes on with. 409 `open_leaves` OPEN_LEAVES_UNSEEN when one that
    /// waits is missing. One that waits no longer is no error. One whose `moves_x100` is not 0 has to be decided all the same
    /// (OPEN_LEAVES_HOLD_BALANCE).
    #[serde(default)]
    pub seen_open_leaves: Vec<Uuid>,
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

/// At the approval of `s`: the balance moved since the sending, or an open leave can still move it. The sending lets no such leave
/// pass, so there is one only for a settlement that was sent before that rule.
pub(crate) async fn balance_moved(tx: &mut TenantTx, s: &Settlement) -> Result<bool, AppError> {
    let open = of(tx, s).await?;
    Ok(open.iter().any(|one| one.moves_x100 != 0) || balance_differs(tx, s).await?)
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
    if !s.open_leaves.is_empty() {
        s.warnings.push(LEAVE_WAITING.to_owned());
    }
    Ok(())
}

/// The draft `s` is being sent by somebody who saw `seen`: the leaves he goes on with. The caller has the person's lock
/// ([`crate::leavers::hold_against_leave`]).
pub(crate) async fn refuse_unseen(
    tx: &mut TenantTx,
    s: &Settlement,
    seen: &[Uuid],
) -> Result<Vec<SettlementOpenLeave>, AppError> {
    let open = of(tx, s).await?;
    match stops(&open, seen) {
        Some(NOT_APPLIED) => Err(conflict(
            "A leave of the employee was decided a moment ago and is being applied; try again in a moment.",
            "open_leaves",
            NOT_APPLIED,
        )),
        Some(HOLDS_BALANCE) => Err(conflict(
            "A leave of the employee still waits for an answer that changes the leave balance this settlement pays. Decide it first.",
            "open_leaves",
            HOLDS_BALANCE,
        )),
        Some(code) => Err(conflict(
            "A leave of the employee still waits for an answer. Decide it first, or go on with it: once the settlement is sent it can only be refused.",
            "open_leaves",
            code,
        )),
        None => Ok(open),
    }
}

/// Why the settlement is not sent (pure).
fn stops(open: &[SettlementOpenLeave], seen: &[Uuid]) -> Option<&'static str> {
    if open.iter().any(|one| one.decided) {
        Some(NOT_APPLIED)
    } else if open.iter().any(|one| one.moves_x100 != 0) {
        Some(HOLDS_BALANCE)
    } else if open.iter().any(|one| !seen.contains(&one.id)) {
        Some(UNSEEN)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(decided: bool, moves_x100: i64) -> SettlementOpenLeave {
        let day = CivilDate::from_ymd(2027, 2, 3).unwrap();
        let id = Uuid::now_v7();
        SettlementOpenLeave {
            id,
            leave_request_id: id,
            change: None,
            approval_request_id: None,
            start_date: day,
            end_date: day,
            days_x100: 100,
            held_x100: (-moves_x100).max(0),
            moves_x100,
            decided,
        }
    }

    #[test]
    fn each_that_waits_is_named_and_none_is_decided() {
        let (first, second, decided) = (one(false, 0), one(false, 0), one(true, -100));
        let open = [first.clone(), second.clone()];
        assert_eq!(stops(&[], &[]), None);
        assert_eq!(stops(&open, &[]), Some(UNSEEN));
        assert_eq!(stops(&open, &[first.id]), Some(UNSEEN));
        assert_eq!(stops(&open, &[second.id, Uuid::now_v7(), first.id]), None);
        assert_eq!(
            stops(std::slice::from_ref(&decided), &[decided.id]),
            Some(NOT_APPLIED)
        );
        for moves_x100 in [-100, 100] {
            let moves = one(false, moves_x100);
            let (all, seen) = ([first.clone(), moves.clone()], [first.id, moves.id]);
            assert_eq!(stops(&all, &seen), Some(HOLDS_BALANCE));
            assert_eq!(stops(&all, &[]), Some(HOLDS_BALANCE));
        }
    }
}
