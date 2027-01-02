//! The changed attendance days that a final settlement takes (T-0290). [`payroll::settlement_differences`] says which, what each is worth, and
//! keeps the choices and the claim; this module has the choice of HR, what stops the sending, and what the approver reads.
//!
//! - Each day is a line with its date, cause and amount (`attendance_lines`); the net has one sum for each direction. Without a choice it is
//!   taken. Nobody sends a line against him that he has not seen in the draft.
//! - Whoever chooses does not approve the settlement ([`crate::settlement_makers`]).

use access::Caller;
use audit::{Action, RequestMeta};
use db::TenantTx;
use kernel::{AppError, Money};
use payroll::open_differences::MonthAndDay;
use payroll::settlement_differences::{
    self, SettlementDifferenceInput, SettlementDifferenceLine, SettlementDifferenceState,
};
use serde_json::json;
use uuid::Uuid;

use crate::rules::{EosLine, EosLineKind};
use crate::settlement_amounts::{draft_for, recalculated, record};
use crate::settlements::Settlement;
use crate::{Eos, conflict};

/// HR took one into a settlement or left it out.
pub const DIFFERENCE_CHOSEN: Action = Action::new("eos.settlement.difference_choose");

/// Warning, and 409 `attendance_lines` at the sending: a day changed after the choice about it.
pub const CHOICE_OUTDATED: &str = "ATTENDANCE_CHOICE_OUTDATED";

/// 409 `attendance_lines` at the sending: a line against him is new, or takes more than in the draft.
pub const LINES_CHANGED: &str = "ATTENDANCE_LINES_CHANGED";

/// Warning: at the approval a line was another one than at the sending, so the settlement went back to DRAFT.
pub const DIFFERENCES_CHANGED: &str = "ATTENDANCE_DIFFERENCES_CHANGED";

/// Warning: a day that is taken has overtime that its month paid by hand, or one that is not taken back has such overtime in his favour. It is
/// in no amount: HR settles it by hand.
pub const OVERTIME_BY_HAND: &str = "ATTENDANCE_OVERTIME_BY_HAND";

/// The differences nobody has to settle beside the settlement: taken, left out, or not taken back by the company.
pub(crate) fn handled(lines: &[SettlementDifferenceLine]) -> Vec<Uuid> {
    lines
        .iter()
        .filter(|line| {
            line.state.is_settled() || line.state == SettlementDifferenceState::NotTakenBack
        })
        .map(|line| line.difference_id)
        .collect()
}

/// Without the lines that have no amount of the days in `left_out`: nobody has to settle them (q1200-4). One that is worth something was paid
/// by a run, so it stays.
pub(crate) fn drop_left_out(lines: &mut Vec<SettlementDifferenceLine>, left_out: &[MonthAndDay]) {
    lines.retain(|line| {
        let of_them = left_out.iter().any(|(month, day)| {
            *day == line.work_date.as_naive() && month.format("%Y-%m").to_string() == line.month
        });
        !of_them || line.amount.is_some()
    });
}

pub(crate) fn warnings_of(lines: &[SettlementDifferenceLine]) -> Vec<&'static str> {
    let any = |state| lines.iter().any(|line| line.state == state);
    let by_hand = lines.iter().any(|line| match (line.state, line.by_hand) {
        (SettlementDifferenceState::Taken, Some(_)) => true,
        (SettlementDifferenceState::NotTakenBack, Some(by_hand)) => by_hand.halalas() > 0,
        _ => false,
    });
    [
        (CHOICE_OUTDATED, any(SettlementDifferenceState::Changed)),
        (OVERTIME_BY_HAND, by_hand),
    ]
    .into_iter()
    .filter_map(|(code, yes)| yes.then_some(code))
    .collect()
}

/// The lines of the net for (to pay, to take), each only when it is not 0.
pub(crate) fn net_lines((to_pay, to_take): (i64, i64)) -> Vec<EosLine> {
    [
        ("ATTENDANCE_TO_PAY", EosLineKind::Earning, to_pay),
        ("ATTENDANCE_TO_TAKE", EosLineKind::Deduction, to_take),
    ]
    .into_iter()
    .filter(|(_, _, amount)| *amount > 0)
    .map(|(code, kind, amount)| EosLine {
        code: code.to_owned(),
        kind,
        amount,
        quantity: None,
        unit: None,
        rate: None,
        wage_base: None,
    })
    .collect()
}

/// Fills `choice` of the lines of `settlements`.
pub(crate) async fn fill(
    tx: &mut TenantTx,
    settlements: &mut [Settlement],
) -> Result<(), AppError> {
    let mut lines: Vec<_> = settlements
        .iter_mut()
        .map(|settlement| (settlement.id, &mut settlement.attendance_lines))
        .collect();
    settlement_differences::fill_choices(tx, &mut lines).await
}

/// 409 `attendance_lines` [`CHOICE_OUTDATED`] and [`LINES_CHANGED`]: `fresh` is `draft` calculated again to be sent.
pub(crate) fn refuse_unseen(draft: &Settlement, fresh: &Settlement) -> Result<(), AppError> {
    let changed =
        |line: &SettlementDifferenceLine| line.state == SettlementDifferenceState::Changed;
    if fresh.attendance_lines.iter().any(changed) {
        return Err(conflict(
            "An attendance day changed after somebody chose about its difference: read the line again and choose.",
            "attendance_lines",
            CHOICE_OUTDATED,
        ));
    }
    let (seen, now) = (&draft.attendance_lines, &fresh.attendance_lines);
    if settlement_differences::taken_unseen(seen, now).is_some() {
        return Err(conflict(
            "An attendance difference that takes money from the employee is new or takes more than in this draft: recalculate the settlement and read its lines.",
            "attendance_lines",
            LINES_CHANGED,
        ));
    }
    Ok(())
}

/// What the request of the approver says of them, each only when it is not 0: what is paid and taken, and what HR left out.
pub(crate) fn facts_of(s: &Settlement) -> Vec<(&'static str, i64)> {
    let left_out = s
        .attendance_lines
        .iter()
        .filter(|line| line.state == SettlementDifferenceState::LeftOut);
    let (mut count, mut to_pay, mut to_take) = (0, 0, 0);
    for line in left_out {
        let amount = line.amount.map_or(0, Money::halalas);
        count += 1;
        to_pay += amount.max(0);
        to_take -= amount.min(0);
    }
    let mut facts = vec![
        ("attendance_to_pay", s.attendance_to_pay.halalas()),
        ("attendance_to_take", s.attendance_to_take.halalas()),
        ("attendance_days_left_out", count),
        ("attendance_left_out_to_pay", to_pay),
        ("attendance_left_out_to_take", to_take),
    ];
    facts.retain(|(_, value)| *value != 0);
    facts
}

/// Needs `eos.settlement.manage`. Takes one of `attendance_lines` of a DRAFT or leaves it out, and recalculates. 404 unknown settlement or
/// difference; 409 `status` NOT_DRAFT, `difference_id` NOT_HERE / IN_REVIEW / NOT_TAKEN_BACK, `facts_key` DAY_CHANGED; 400 `settlement_id`
/// OWN_SETTLEMENT and those of [`SettlementDifferenceInput`]. The same again changes nothing. Audited without the reason.
pub async fn choose(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    (id, difference): (Uuid, Uuid),
    input: &SettlementDifferenceInput,
) -> Result<Settlement, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let before = draft_for(&mut tx, caller, id).await?;
    let by = caller.principal.membership_id;
    let whose = (id, before.employee_id);
    if !settlement_differences::choose(&mut tx, by, whose, difference, input).await? {
        return Ok(before);
    }
    let after = recalculated(module, &mut tx, &before).await?;
    let facts = |s: &Settlement| {
        let line = s
            .attendance_lines
            .iter()
            .find(|line| line.difference_id == difference);
        json!({
            "difference_id": difference, "state": line.map(|line| line.state), "amount": line.map(|line| line.amount),
            "net_amount": s.net_amount,
        })
    };
    let mut chosen = facts(&after);
    chosen["choice"] = json!(input.choice);
    chosen["accepted_minutes"] = json!(input.accepted_minutes);
    record(
        &mut tx,
        caller,
        meta,
        (DIFFERENCE_CHOSEN, id),
        Some(facts(&before)),
        Some(chosen),
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}
