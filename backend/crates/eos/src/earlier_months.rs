//! What is still owed to a leaver of months before (T-0280 S7, q1086-1, -7, -8): he joined in a month whose payroll run was locked
//! without him. [`payroll::late_joiners::owed_to`] names the months.
//!
//! - **Sending** is refused while nobody decided about such a month. One that a run is to pay and no sent run has paid is only said.
//! - **Confirming and paying** are refused for both: after the settlement nobody asks for it any more.
//! - **The way out** is an answer with a reason, for a month of any age: he was paid outside, or an addition of this settlement pays
//!   it. Payroll keeps it with who and when ([`payroll::late_joiners::answer_for_settlement`]); no run pays the month then.
//! - **Open again** when the addition is deleted or the settlement is cancelled ([`released`]), in the same transaction. One month stands
//!   in one settlement only.
//! - The reason is free text: never logged, never in the audit log.

use access::Caller;
use approvals::requests::Decision;
use approvals::{DecideAttempt, DecideGuard, GuardFuture};
use audit::{Action, Actor, RequestMeta};
use db::TenantTx;
use kernel::{AppError, EmployeeRef, ErrorCode, Timestamp};
use payroll::late_joiners::{
    self, OwedEarlierMonth, OwedEarlierMonthState, SettlementAnswer, answered_by, owed_to,
};
use payroll::runs::EntryKind;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::settlement_amounts::{entry_in, record, refuse_own};
use crate::settlements::{Settlement, SettlementStatus};
use crate::{
    APPROVAL_TYPE_CODE, Eos, SETTLEMENT_MANAGE, conflict, field_error, invalid, query_failed,
    settlement_payments,
};

pub const MONTH_ANSWERED: Action = Action::new("eos.settlement.month_answer");

/// Warning: [`Settlement::owed_months`] is not empty.
pub const EARLIER_MONTH_OWED: &str = "EARLIER_MONTH_OWED";

/// How a month is settled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EarlierMonthAnswer {
    /// He was paid in another way, or nothing is owed.
    PaidOutside,
    /// An addition of this settlement pays it.
    InSettlement,
}

/// A month that was answered in this settlement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AnsweredEarlierMonth {
    /// `YYYY-MM`.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^\d{4}-\d{2}$"))]
    pub month: String,
    pub answer: EarlierMonthAnswer,
    /// Of IN_SETTLEMENT: the addition in `entries` that pays it; else null. One addition can pay several months.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub entry_id: Option<Uuid>,
    pub reason: String,
    /// Null for a user without an employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub answered_by: Option<EmployeeRef>,
    pub answered_at: Timestamp,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct EarlierMonthAnswerInput {
    pub answer: EarlierMonthAnswer,
    /// Of IN_SETTLEMENT: an ADDITION of this settlement (400 REQUIRED, NOT_FOUND, NOT_AN_ADDITION). With PAID_OUTSIDE: 400 NOT_ALLOWED.
    pub entry_id: Option<Uuid>,
    /// 10–300 characters after trimming (400 LENGTH).
    pub reason: String,
}

/// Is there anything left to ask? A cancelled and a paid settlement say nothing.
fn asks(s: &Settlement) -> bool {
    s.status != SettlementStatus::Cancelled && s.payment.is_none()
}

/// Fills `owed_months` and `answered_months` of a settlement that is read on its own, and says [`EARLIER_MONTH_OWED`].
pub(crate) async fn say(tx: &mut TenantTx, s: &mut Settlement) -> Result<(), AppError> {
    let answered = answered_by(tx, s.id).await?;
    let who: Vec<Uuid> = answered
        .iter()
        .map(|one| one.decided_by_membership_id)
        .collect();
    let people = people::insights::refs_by_employee_or_membership(tx, &who).await?;
    s.answered_months = answered
        .into_iter()
        .map(|one| AnsweredEarlierMonth {
            month: one.month,
            answer: match one.entry_id {
                Some(_) => EarlierMonthAnswer::InSettlement,
                None => EarlierMonthAnswer::PaidOutside,
            },
            entry_id: one.entry_id,
            reason: one.reason,
            answered_by: people.get(&one.decided_by_membership_id).cloned(),
            answered_at: one.decided_at,
        })
        .collect();
    s.owed_months = if asks(s) {
        owed_to(tx, s.employee_id).await?
    } else {
        Vec::new()
    };
    s.warnings.retain(|w| w != EARLIER_MONTH_OWED);
    if !s.owed_months.is_empty() {
        s.warnings.push(EARLIER_MONTH_OWED.to_owned());
    }
    Ok(())
}

/// A step of the settlement that a month still owed can stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    Send,
    Confirm,
    Pay,
}

fn stops(step: Step, one: &OwedEarlierMonth) -> bool {
    step != Step::Send || one.state == OwedEarlierMonthState::Undecided
}

/// 409 with one detail for each month: field `owed_months.YYYY-MM`, code EARLIER_MONTH_UNDECIDED or EARLIER_MONTH_NOT_PAID.
pub(crate) async fn refuse_owed(
    tx: &mut TenantTx,
    employee_id: Uuid,
    step: Step,
) -> Result<(), AppError> {
    let owed = owed_to(tx, employee_id).await?;
    refusal(&owed, step).map_or(Ok(()), Err)
}

fn refusal(owed: &[OwedEarlierMonth], step: Step) -> Option<AppError> {
    let stopping: Vec<&OwedEarlierMonth> = owed.iter().filter(|one| stops(step, one)).collect();
    if stopping.is_empty() {
        return None;
    }
    let months: Vec<&str> = stopping.iter().map(|one| one.month.as_str()).collect();
    Some(AppError {
        code: ErrorCode::Conflict,
        message: format!(
            "He joined in a month whose payroll run was locked without him, and no run has paid him these months: {}. Say on the \
             settlement how each is settled: paid outside, or with an addition of this settlement.",
            months.join(", ")
        ),
        details: stopping
            .iter()
            .map(|one| {
                let code = match one.state {
                    OwedEarlierMonthState::Undecided => "EARLIER_MONTH_UNDECIDED",
                    OwedEarlierMonthState::DecidedNotPaid => "EARLIER_MONTH_NOT_PAID",
                };
                field_error(format!("owed_months.{}", one.month), code)
            })
            .collect(),
    })
}

/// Refuses the approval that would confirm a settlement while a month is owed (wired in bins/api and in [`Eos::new`]). Rejecting and
/// sending back stay possible. The decision job looks again ([`crate::decision`]).
#[derive(Debug, Clone, Copy, Default)]
pub struct EarlierMonthsGuard;

impl DecideGuard for EarlierMonthsGuard {
    fn check<'a>(&'a self, tx: &'a mut TenantTx, attempt: DecideAttempt<'a>) -> GuardFuture<'a> {
        Box::pin(async move {
            let confirms = attempt.request_type_code == APPROVAL_TYPE_CODE
                && attempt.decision == Decision::Approve
                && attempt.last_step;
            let Some(id) = attempt.entity_ref.filter(|_| confirms) else {
                return Ok(());
            };
            let employee: Option<Uuid> = sqlx::query_scalar(
                "SELECT employee_id FROM eos_settlements WHERE tenant_id = $1 AND id = $2",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(query_failed("read whose settlement is approved"))?;
            match employee {
                Some(employee) => refuse_owed(tx, employee, Step::Confirm).await,
                None => Ok(()),
            }
        })
    }
}

/// Needs `eos.settlement.manage`. Says how one month of `owed_months` is settled, or changes the answer this settlement gave. PAID_OUTSIDE
/// until the settlement is paid; IN_SETTLEMENT while it is a draft, after its addition was added (`POST …/entries`). 404 unknown; 409
/// `status` NOT_DRAFT / CANCELLED, `payment` ALREADY_PAID, `month` NOT_OWED, `check` CHANGED (read it again); 400 `settlement_id`
/// OWN_SETTLEMENT, `month` INVALID_FORMAT and those of [`EarlierMonthAnswerInput`]. Whoever answers does not approve the settlement.
/// Audited without the reason.
pub async fn answer(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    (id, month): (Uuid, &str),
    input: &EarlierMonthAnswerInput,
) -> Result<Settlement, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SETTLEMENT_MANAGE).await?;
    let mut settlement = settlement_payments::lock(&mut tx, id).await?;
    refuse_own(&mut tx, caller, settlement.employee_id, "settlement_id").await?;
    let paid_by = paid_by(&settlement, input)?;
    let actor = Actor::from_principal(&caller.principal);
    late_joiners::answer_for_settlement(
        &mut tx,
        (&actor, caller.principal.membership_id),
        meta,
        SettlementAnswer {
            settlement_id: id,
            employee_id: settlement.employee_id,
            month,
            paid_by,
            reason: &input.reason,
        },
    )
    .await?;
    let facts = json!({ "month": month, "answer": input.answer, "entry_id": input.entry_id });
    record(
        &mut tx,
        caller,
        meta,
        (MONTH_ANSWERED, id),
        None,
        Some(facts),
    )
    .await?;
    say(&mut tx, &mut settlement).await?;
    tx.commit().await?;
    Ok(settlement)
}

/// The addition that pays the month; `None` = paid outside.
fn paid_by(
    settlement: &Settlement,
    input: &EarlierMonthAnswerInput,
) -> Result<Option<(Uuid, kernel::Money)>, AppError> {
    if settlement.status == SettlementStatus::Cancelled {
        return Err(conflict(
            "A cancelled settlement answers nothing.",
            "status",
            "CANCELLED",
        ));
    }
    if settlement.payment.is_some() {
        return Err(conflict(
            "This settlement is paid already.",
            "payment",
            "ALREADY_PAID",
        ));
    }
    match (input.answer, input.entry_id) {
        (EarlierMonthAnswer::PaidOutside, None) => Ok(None),
        (EarlierMonthAnswer::PaidOutside, Some(_)) => Err(invalid("entry_id", "NOT_ALLOWED")),
        (EarlierMonthAnswer::InSettlement, _) if settlement.status != SettlementStatus::Draft => {
            Err(conflict(
                "Only a draft settlement can change.",
                "status",
                "NOT_DRAFT",
            ))
        }
        (EarlierMonthAnswer::InSettlement, None) => Err(invalid("entry_id", "REQUIRED")),
        (EarlierMonthAnswer::InSettlement, Some(entry_id)) => {
            let entry =
                entry_in(settlement, entry_id).ok_or_else(|| invalid("entry_id", "NOT_FOUND"))?;
            if entry.kind != EntryKind::Addition {
                return Err(invalid("entry_id", "NOT_AN_ADDITION"));
            }
            Ok(Some((entry.id, entry.amount)))
        }
    }
}

/// `entry_id` of the settlement is deleted, or (`None`) the settlement is cancelled: the months it paid are open again. In the same
/// transaction, under the row lock of the settlement.
pub(crate) async fn released(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    place: (Uuid, Option<Uuid>),
) -> Result<(), AppError> {
    let actor = Actor::from_principal(&caller.principal);
    let by = (&actor, caller.principal.membership_id);
    late_joiners::released_by_settlement(tx, by, meta, place).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn month(month: &str, state: OwedEarlierMonthState) -> OwedEarlierMonth {
        OwedEarlierMonth {
            month: month.to_owned(),
            closed_run_id: Uuid::nil(),
            state,
            amount: None,
            run_id: None,
        }
    }

    #[test]
    fn each_step_names_the_months_that_stop_it() {
        use OwedEarlierMonthState::{DecidedNotPaid, Undecided};
        let owed = [
            month("2026-01", Undecided),
            month("2026-02", DecidedNotPaid),
        ];
        let named = |owed: &[OwedEarlierMonth], step| {
            refusal(owed, step).map(|error| {
                assert_eq!(error.code, ErrorCode::Conflict);
                let details = error.details.into_iter();
                details.map(|one| (one.field, one.code)).collect::<Vec<_>>()
            })
        };
        let first = (
            "owed_months.2026-01".to_owned(),
            "EARLIER_MONTH_UNDECIDED".to_owned(),
        );
        let second = (
            "owed_months.2026-02".to_owned(),
            "EARLIER_MONTH_NOT_PAID".to_owned(),
        );
        assert_eq!(named(&owed, Step::Send), Some(vec![first.clone()]));
        for step in [Step::Confirm, Step::Pay] {
            assert_eq!(
                named(&owed, step),
                Some(vec![first.clone(), second.clone()])
            );
            assert_eq!(named(&[], step), None);
        }
        assert_eq!(named(&owed[1..], Step::Send), None);
    }
}
