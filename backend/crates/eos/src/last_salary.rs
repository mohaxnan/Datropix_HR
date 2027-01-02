//! The last salary on the settlement (T-0290 S-F1): [`payroll::last_salary`] works the months out, this module keeps them on the settlement,
//! takes HR's decision about one of them and says what stops the sending.
//!
//! The warnings are those of the last calculation, as for the wage and the differences. SALARY_CHANGED is found only when the settlement is sent
//! or approved: reading it calculates no payroll month. SALARY_RUN_CLOSED is said of now while the settlement waits for its approval, and kept
//! when it is confirmed.

use access::Caller;
use audit::{Action, RequestMeta};
use db::TenantTx;
use kernel::AppError;
use payroll::last_salary::{
    self, KeptSalaryMonth, SettlementSalaryDecision, SettlementSalaryMonthInput,
    SettlementSalaryMonthState,
};
use serde_json::json;
use uuid::Uuid;

use crate::rules::{EosLine, EosLineKind};
use crate::settlement_amounts::{draft_for, recalculated, record};
use crate::settlement_sheets;
use crate::settlements::{Settlement, SettlementStatus};
use crate::{Eos, conflict};

/// Somebody decided about a month.
pub const MONTH_DECIDED: Action = Action::new("eos.settlement.salary_month_decide");

/// Warning: a run that was sent or approved has him and pays a month. It stops nothing.
pub const IN_SENT_RUN: &str = "SALARY_IN_SENT_RUN";
/// Warning: a month that nobody left out cannot be paid as it stands. Blocks sending.
pub const NOT_CALCULATED: &str = "SALARY_NOT_CALCULATED";
/// Warning: a run paid days after the last working day. It stops nothing.
pub const PAID_TOO_LONG: &str = "SALARY_PAID_TOO_LONG";
/// Warning: a run that was sent or approved has days after the last working day. Nothing is paid yet: return it. It stops nothing.
pub const SENT_RUN_TOO_LONG: &str = "SALARY_SENT_RUN_TOO_LONG";
/// Warning: a part of a month that is paid here is paid by hand, and no run lists it any more. It stops nothing.
pub const PART_BY_HAND: &str = "SALARY_PART_BY_HAND";
/// Warning: penalties or custody charges found no room in a month that is paid here; they stay open. It stops nothing.
pub const DEDUCTIONS_LEFT: &str = "SALARY_DEDUCTIONS_LEFT";
/// Warning: the bank file of a run that was reopened had the month. It stops nothing.
pub const BANK_FILE_EXPORTED: &str = "SALARY_BANK_FILE_EXPORTED";
/// Warning and 409 `salary_months`: a month is not worth what it was calculated with. Recalculate and read it again.
pub const CHANGED: &str = "SALARY_CHANGED";

/// Warning: the run of a month that counts was sent or locked after the settlement was sent, so the month stands as it was sent and was not
/// calculated again: see whether his pay, leave or attendance of that month changed since. It stops nothing (q1138-13).
pub const RUN_CLOSED: &str = "SALARY_RUN_CLOSED";

/// Says [`RUN_CLOSED`] on a settlement that waits for its approval, so that whoever decides reads it before.
pub(crate) async fn say_run_closed(tx: &mut TenantTx, s: &mut Settlement) -> Result<(), AppError> {
    if s.status == SettlementStatus::PendingApproval
        && last_salary::closed_since(tx, s.employee_id, &s.salary_kept).await?
    {
        s.warnings.push(RUN_CLOSED.to_owned());
    }
    Ok(())
}

/// The months of `employee` until `last_day`, with what they took from the attendance sheet of the settlement. `current`: the settlement they
/// are for, when it is stored, with the decisions it has.
pub(crate) async fn months_of(
    module: &Eos,
    tx: &mut TenantTx,
    (employee, last_day): (Uuid, chrono::NaiveDate),
    current: Option<&Settlement>,
) -> Result<(Vec<KeptSalaryMonth>, settlement_sheets::ForSalary), AppError> {
    let sheet = match current {
        Some(s) if s.last_working_day.as_naive() == last_day => {
            settlement_sheets::for_salary(module, tx, s).await?
        }
        _ => settlement_sheets::ForSalary::default(),
    };
    let asked = last_salary::Asked {
        employee,
        last_day,
        reviewed: sheet.reviewed,
        left_out: &sheet.left_out,
        before: current.map_or(&[], |s| &s.salary_kept),
        sent: current
            .filter(|s| s.status == SettlementStatus::PendingApproval)
            .map(|s| s.id),
    };
    let months = last_salary::months(&module.payroll, tx, &asked).await?;
    Ok((months, sheet))
}

pub(crate) fn warnings_of(months: &[KeptSalaryMonth]) -> Vec<&'static str> {
    let any = |state| months.iter().any(|one| one.month.state == state);
    let counting = || months.iter().map(|one| &one.month).filter(|one| one.counts);
    [
        (any(SettlementSalaryMonthState::RunNotLocked), IN_SENT_RUN),
        (
            months.iter().any(|one| one.month.is_stuck()),
            NOT_CALCULATED,
        ),
        (any(SettlementSalaryMonthState::PaidTooLong), PAID_TOO_LONG),
        (
            any(SettlementSalaryMonthState::SentRunTooLong),
            SENT_RUN_TOO_LONG,
        ),
        (
            counting().any(|one| one.outside_amount.halalas() > 0),
            PART_BY_HAND,
        ),
        (
            counting().any(|one| one.kept_back.halalas() > 0),
            DEDUCTIONS_LEFT,
        ),
        (
            counting().any(|one| one.bank_file_exported),
            BANK_FILE_EXPORTED,
        ),
    ]
    .into_iter()
    .filter_map(|(yes, warning)| yes.then_some(warning))
    .collect()
}

/// The two sums as lines of the settlement, each only when it is not 0.
pub(crate) fn net_lines((to_pay, to_take): (i64, i64)) -> Vec<EosLine> {
    [
        ("SALARY_TO_PAY", EosLineKind::Earning, to_pay),
        ("SALARY_TO_TAKE", EosLineKind::Deduction, to_take),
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

/// 409 `salary_months` [`NOT_CALCULATED`] and [`CHANGED`]: `fresh` is `draft` calculated again to be sent.
pub(crate) fn refuse_unready(draft: &Settlement, fresh: &Settlement) -> Result<(), AppError> {
    if fresh.salary_kept.iter().any(|one| one.month.is_stuck()) {
        return Err(conflict(
            "A month of the last salary cannot be calculated: repair what it names, or leave the month out with a reason.",
            "salary_months",
            NOT_CALCULATED,
        ));
    }
    if last_salary::moved(&draft.salary_kept, &fresh.salary_kept) {
        return Err(conflict(
            "The last salary is not what this draft says: recalculate the settlement and read it again.",
            "salary_months",
            CHANGED,
        ));
    }
    Ok(())
}

/// What the request of the approver says of them, each only when it is not 0.
pub(crate) fn facts_of(s: &Settlement) -> Vec<(&'static str, i64)> {
    let left_out = s
        .salary_kept
        .iter()
        .filter(|one| one.month.decision == Some(SettlementSalaryDecision::LeaveOut));
    let skipped = s.salary_kept.iter().filter(|one| {
        one.month.state == SettlementSalaryMonthState::Skipped && one.month.decision.is_none()
    });
    let number = |count: usize| i64::try_from(count).unwrap_or(i64::MAX);
    let mut facts = vec![
        ("salary_to_pay", s.salary_to_pay.halalas()),
        ("salary_to_take", s.salary_to_take.halalas()),
        ("salary_months_left_out", number(left_out.count())),
        ("salary_months_skipped", number(skipped.count())),
    ];
    facts.retain(|(_, value)| *value != 0);
    facts
}

/// Needs `eos.settlement.manage`. Pays one of `salary_months` of a DRAFT or leaves it out, and recalculates. 404 unknown settlement; 409 `status`
/// NOT_DRAFT, `month` NOT_IN_SETTLEMENT, `seen_amount` AMOUNTS_CHANGED; 400 `settlement_id` OWN_SETTLEMENT, `month` INVALID_FORMAT, `reason`
/// LENGTH / NOT_ALLOWED. The same again changes nothing. Audited without the reason.
pub async fn decide(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    (id, month): (Uuid, &str),
    input: &SettlementSalaryMonthInput,
) -> Result<Settlement, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let before = draft_for(&mut tx, caller, id).await?;
    let Some(decided) = last_salary::decide(&before.salary_kept, month, input)? else {
        return Ok(before);
    };
    let mut draft = before.clone();
    draft.salary_kept = decided;
    let after = recalculated(module, &mut tx, &draft).await?;
    let now = after
        .salary_kept
        .iter()
        .find(|one| one.month.month == month);
    if now.is_none_or(|one| one.month.amount != input.seen_amount) {
        // It changed since the draft was calculated: nothing is stored, the draft shows it after the next calculation.
        return Err(last_salary::amounts_changed());
    }
    let facts = |s: &Settlement| {
        let one = s.salary_kept.iter().find(|one| one.month.month == month);
        json!({
            "month": month, "decision": one.and_then(|one| one.month.decision),
            "amount": one.map(|one| one.month.amount), "counts": one.map(|one| one.month.counts),
            "net_amount": s.net_amount,
        })
    };
    record(
        &mut tx,
        caller,
        meta,
        (MONTH_DECIDED, id),
        Some(facts(&before)),
        Some(facts(&after)),
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

/// Is a sent settlement still worth what its months say? Works them out again.
pub(crate) async fn changed_since_sent(
    module: &Eos,
    tx: &mut TenantTx,
    sent: &Settlement,
) -> Result<bool, AppError> {
    debug_assert!(sent.status == SettlementStatus::PendingApproval);
    if !sent.salary_kept.iter().any(|one| one.month.counts) {
        return Ok(false);
    }
    let whose = (sent.employee_id, sent.last_working_day.as_naive());
    let (now, _) = months_of(module, tx, whose, Some(sent)).await?;
    Ok(last_salary::moved(&sent.salary_kept, &now))
}
