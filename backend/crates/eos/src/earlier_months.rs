//! What is still owed to a leaver of months before (T-0280 S7, q1086-1, -7, -8): he joined in a month whose payroll run was locked
//! without him. [`payroll::late_joiners::owed_to`] names the months.
//!
//! - **Sending** is refused while nobody decided about such a month. One that a run is to pay and no sent run has paid is only said.
//! - **Confirming and paying** are refused for both: after the settlement nobody asks for it any more. **Paying** also while the run
//!   that pays it is not locked, for it can still be sent back (q1111-1).
//! - **The way out** is an answer with a reason, for a month of any age: he was paid outside, or an addition of this settlement pays
//!   it. Payroll keeps it with who and when ([`payroll::late_joiners::answer_for_settlement`]); no run pays the month then.
//! - **Open again** when the addition is deleted or the settlement is cancelled ([`released`]), in the same transaction. One month stands
//!   in one settlement only. That he was paid outside stays true; his next settlement shows it and can answer anew (q1111-4).
//! - **Less than was known**: an addition lower than what runs were to pay for its months is said, to HR and to the approver (q1111-3).
//! - The reason is free text: never logged, never in the audit log.

use std::collections::BTreeMap;

use access::Caller;
use approvals::requests::Decision;
use approvals::{DecideAttempt, DecideGuard, GuardFuture};
use audit::{Action, Actor, RequestMeta};
use db::TenantTx;
use kernel::{AppError, EmployeeRef, ErrorCode, Money, Timestamp};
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

/// Warning: an addition is lower than what runs were to pay for the months it pays.
pub const EARLIER_MONTH_PAID_LESS: &str = "EARLIER_MONTH_PAID_LESS";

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
    /// Names this answer in `replaces` of another one for the month.
    pub id: Uuid,
    /// `YYYY-MM`.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^\d{4}-\d{2}$"))]
    pub month: String,
    pub answer: EarlierMonthAnswer,
    /// Of IN_SETTLEMENT: the addition in `entries` that pays it; else null. One addition can pay several months.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub entry_id: Option<Uuid>,
    /// The amount of that addition now, for all the months it pays.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub entry_amount: Option<Money>,
    /// What HR had last decided that a payroll run pays for this month; null when nobody did.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub run_amount: Option<Money>,
    /// It was answered in a settlement of his that was cancelled since. It counts until it is answered here.
    pub from_cancelled: bool,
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
    /// Of IN_SETTLEMENT: an ADDITION of this settlement (400 REQUIRED, NOT_FOUND, NOT_AN_ADDITION, PAYS_A_REQUEST: it has the
    /// amount of a trip or ticket request). With PAID_OUTSIDE: 400 NOT_ALLOWED.
    pub entry_id: Option<Uuid>,
    /// 10–300 characters after trimming (400 LENGTH).
    pub reason: String,
    /// What this answer replaces: the `id` of the month in `answered_months`, or its `decision_id` in `owed_months` (a run was to pay
    /// it); null when nobody decided. Something else stands by now: 409 ANSWERED_MEANWHILE.
    #[serde(default)]
    pub replaces: Option<Uuid>,
}

/// Is there anything left to ask? A cancelled and a paid settlement say nothing.
pub(crate) fn asks(s: &Settlement) -> bool {
    s.status != SettlementStatus::Cancelled && s.payment.is_none()
}

/// The settlements of this person that were cancelled.
async fn cancelled_of(tx: &mut TenantTx, employee_id: Uuid) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "SELECT id FROM eos_settlements WHERE tenant_id = $1 AND employee_id = $2 AND status = 'CANCELLED'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the cancelled settlements of a person"))
}

/// By how much the additions are lower than what runs were to pay for the months they pay; 0 = nowhere, as far as it is known.
fn paid_less(answered: &[AnsweredEarlierMonth]) -> i64 {
    let mut additions: BTreeMap<Uuid, (i64, i64)> = BTreeMap::new();
    for one in answered {
        if let (Some(id), Some(paid)) = (one.entry_id, one.entry_amount) {
            let sums = additions.entry(id).or_insert((paid.halalas(), 0));
            sums.1 += one.run_amount.map_or(0, Money::halalas);
        }
    }
    additions
        .values()
        .map(|(paid, known)| (known - paid).max(0))
        .sum()
}

/// What the request of the approver says about these months, each only when it is not 0. What changes while it waits is in the
/// settlement.
pub(crate) async fn facts_of(
    tx: &mut TenantTx,
    s: &Settlement,
) -> Result<Vec<(&'static str, i64)>, AppError> {
    let answered = answered_in(tx, s).await?;
    let count = |answer| {
        let same = answered.iter().filter(|one| one.answer == answer);
        i64::try_from(same.count()).unwrap_or(i64::MAX)
    };
    let mut facts = vec![
        ("earlier_months_paid_less", paid_less(&answered)),
        (
            "earlier_months_in_settlement",
            count(EarlierMonthAnswer::InSettlement),
        ),
        (
            "earlier_months_paid_outside",
            count(EarlierMonthAnswer::PaidOutside),
        ),
    ];
    facts.retain(|(_, value)| *value > 0);
    Ok(facts)
}

/// The answers of this settlement, and while it asks also those of a cancelled one of the same person.
async fn answered_in(
    tx: &mut TenantTx,
    s: &Settlement,
) -> Result<Vec<AnsweredEarlierMonth>, AppError> {
    let mut places = vec![s.id];
    if asks(s) {
        places.extend(cancelled_of(tx, s.employee_id).await?);
    }
    let answered = answered_by(tx, &places).await?;
    let who: Vec<Uuid> = answered
        .iter()
        .map(|one| one.decided_by_membership_id)
        .collect();
    let people = people::insights::refs_by_employee_or_membership(tx, &who).await?;
    Ok(answered
        .into_iter()
        .map(|one| AnsweredEarlierMonth {
            id: one.id,
            month: one.month,
            answer: match one.entry_id {
                Some(_) => EarlierMonthAnswer::InSettlement,
                None => EarlierMonthAnswer::PaidOutside,
            },
            entry_id: one.entry_id,
            entry_amount: one
                .entry_id
                .and_then(|id| entry_in(s, id))
                .map(|entry| entry.amount),
            run_amount: one.run_amount,
            from_cancelled: one.settlement_id != s.id,
            reason: one.reason,
            answered_by: people.get(&one.decided_by_membership_id).cloned(),
            answered_at: one.decided_at,
        })
        .collect())
}

/// Fills `owed_months` and `answered_months` of a settlement that is read on its own, and says [`EARLIER_MONTH_OWED`] and
/// [`EARLIER_MONTH_PAID_LESS`].
pub(crate) async fn say(tx: &mut TenantTx, s: &mut Settlement) -> Result<(), AppError> {
    s.answered_months = answered_in(tx, s).await?;
    s.owed_months = if asks(s) {
        owed_to(tx, s.employee_id).await?
    } else {
        Vec::new()
    };
    s.warnings
        .retain(|w| w != EARLIER_MONTH_OWED && w != EARLIER_MONTH_PAID_LESS);
    if !s.owed_months.is_empty() {
        s.warnings.push(EARLIER_MONTH_OWED.to_owned());
    }
    if asks(s) && paid_less(&s.answered_months) > 0 {
        s.warnings.push(EARLIER_MONTH_PAID_LESS.to_owned());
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
    match one.state {
        OwedEarlierMonthState::Undecided => true,
        OwedEarlierMonthState::DecidedNotPaid => step != Step::Send,
        OwedEarlierMonthState::RunNotLocked => step == Step::Pay,
    }
}

/// Does one of these months stop the confirming?
pub(crate) fn stops_confirming(owed: &[OwedEarlierMonth]) -> bool {
    owed.iter().any(|one| stops(Step::Confirm, one))
}

/// 409 with one detail for each month: field `owed_months.YYYY-MM`, code EARLIER_MONTH_UNDECIDED, EARLIER_MONTH_NOT_PAID or
/// EARLIER_MONTH_RUN_NOT_LOCKED.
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
    let named = |sent: bool| {
        let months = stopping
            .iter()
            .filter(|one| (one.state == OwedEarlierMonthState::RunNotLocked) == sent);
        let months: Vec<&str> = months.map(|one| one.month.as_str()).collect();
        months.join(", ")
    };
    let (open, sent) = (named(false), named(true));
    let mut message = Vec::new();
    if !open.is_empty() {
        message.push(format!(
            "He joined in a month whose payroll run was locked without him, and no run has paid him these months: {open}. Say on the \
             settlement how each is settled: paid outside, or with an addition of this settlement."
        ));
    }
    if !sent.is_empty() {
        message.push(format!(
            "The payroll run that pays him these months is not locked yet and can still be sent back: {sent}. Lock it first."
        ));
    }
    Some(AppError {
        code: ErrorCode::Conflict,
        message: message.join(" "),
        details: stopping
            .iter()
            .map(|one| {
                let code = match one.state {
                    OwedEarlierMonthState::Undecided => "EARLIER_MONTH_UNDECIDED",
                    OwedEarlierMonthState::DecidedNotPaid => "EARLIER_MONTH_NOT_PAID",
                    OwedEarlierMonthState::RunNotLocked => "EARLIER_MONTH_RUN_NOT_LOCKED",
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

/// Needs `eos.settlement.manage`. Says how one month of `owed_months` is settled, or changes an answer in `answered_months`. PAID_OUTSIDE
/// until the settlement is paid, but not in the place of IN_SETTLEMENT once it was sent, for the addition is paid with it;
/// IN_SETTLEMENT while it is a draft, after its addition was added (`POST …/entries`). 404 unknown; 409
/// `status` NOT_DRAFT / CANCELLED, `payment` ALREADY_PAID, `month` NOT_OWED, `check` CHANGED and `replaces`
/// ANSWERED_MEANWHILE (read it again); 400 `settlement_id`
/// OWN_SETTLEMENT, `month` INVALID_FORMAT and those of [`EarlierMonthAnswerInput`]. Whoever answers does not approve the settlement.
/// Audited without the reason. The same answer sent again by the same person changes nothing.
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
    if settlement.status != SettlementStatus::Draft {
        let here = answered_by(&mut tx, &[id]).await?;
        if here
            .iter()
            .any(|one| one.month == month && one.entry_id.is_some())
        {
            return Err(not_draft());
        }
    }
    let cancelled = cancelled_of(&mut tx, settlement.employee_id).await?;
    let actor = Actor::from_principal(&caller.principal);
    let stored = late_joiners::answer_for_settlement(
        &mut tx,
        (&actor, caller.principal.membership_id),
        meta,
        SettlementAnswer {
            settlement_id: id,
            cancelled: &cancelled,
            employee_id: settlement.employee_id,
            month,
            paid_by,
            reason: &input.reason,
            replaces: input.replaces,
        },
    )
    .await?;
    let facts = json!({ "month": month, "answer": input.answer, "entry_id": input.entry_id });
    if stored {
        let what = (MONTH_ANSWERED, id);
        record(&mut tx, caller, meta, what, None, Some(facts)).await?;
    }
    say(&mut tx, &mut settlement).await?;
    tx.commit().await?;
    Ok(settlement)
}

fn not_draft() -> AppError {
    conflict("Only a draft settlement can change.", "status", "NOT_DRAFT")
}

/// The addition that pays the month; `None` = paid outside.
fn paid_by(
    settlement: &Settlement,
    input: &EarlierMonthAnswerInput,
) -> Result<Option<(Uuid, Money)>, AppError> {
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
            Err(not_draft())
        }
        (EarlierMonthAnswer::InSettlement, None) => Err(invalid("entry_id", "REQUIRED")),
        (EarlierMonthAnswer::InSettlement, Some(entry_id)) => {
            let entry =
                entry_in(settlement, entry_id).ok_or_else(|| invalid("entry_id", "NOT_FOUND"))?;
            if entry.kind != EntryKind::Addition {
                return Err(invalid("entry_id", "NOT_AN_ADDITION"));
            }
            if entry.request.is_some() {
                return Err(invalid("entry_id", "PAYS_A_REQUEST"));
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
            decision_id: None,
        }
    }

    #[test]
    fn each_step_names_the_months_that_stop_it() {
        use OwedEarlierMonthState::{DecidedNotPaid, RunNotLocked, Undecided};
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
        // A run that was sent pays it: only the payment waits until it is locked.
        let sent = [month("2026-03", RunNotLocked)];
        assert_eq!(named(&sent, Step::Send), None);
        assert_eq!(named(&sent, Step::Confirm), None);
        assert!(!stops_confirming(&sent) && stops_confirming(&owed[1..]));
        let third = (
            "owed_months.2026-03".to_owned(),
            "EARLIER_MONTH_RUN_NOT_LOCKED".to_owned(),
        );
        assert_eq!(named(&sent, Step::Pay), Some(vec![third]));
    }

    #[test]
    fn an_addition_is_compared_with_all_the_months_it_pays() {
        let answered = |entry: u128, paid: i64, known: Option<i64>| AnsweredEarlierMonth {
            id: Uuid::from_u128(9),
            month: "2026-01".to_owned(),
            answer: EarlierMonthAnswer::InSettlement,
            entry_id: Some(Uuid::from_u128(entry)),
            entry_amount: Some(Money::from_halalas(paid)),
            run_amount: known.map(Money::from_halalas),
            from_cancelled: false,
            reason: String::new(),
            answered_by: None,
            answered_at: Timestamp::from_datetime(chrono::DateTime::UNIX_EPOCH),
        };
        assert_eq!(paid_less(&[]), 0);
        assert_eq!(paid_less(&[answered(1, 500, None)]), 0);
        assert_eq!(paid_less(&[answered(1, 500, Some(500))]), 0);
        let two = [answered(1, 700, Some(500)), answered(1, 700, Some(300))];
        assert_eq!(paid_less(&two), 100);
        // What one addition pays too much does not hide what another pays too little.
        let apart = [answered(1, 900, Some(500)), answered(2, 200, Some(300))];
        assert_eq!(paid_less(&apart), 100);
    }
}
