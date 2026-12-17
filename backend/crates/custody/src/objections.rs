//! The employee's objection, inside the company, to a charge for a custody item (card T-0154 B3; rules
//! R-DD-08; the labour court is another way with its own last day, R-DD-03): once per case, on or before the
//! last day, which is counted from the day he was told, and withdrawn while nobody answered. Another
//! person than the one who decided the charge answers it: accepted (no charge), reduced or rejected,
//! always with a reason. An objection is never decided by time passing. The texts never enter the
//! audit, a log or a notification.

use access::Caller;
use alerts::{NotificationKind, NotificationParams};
use audit::{Action, RequestMeta};
use kernel::{AppError, Money};
use serde::Deserialize;
use uuid::Uuid;

use crate::damage::{
    CustodyDamageCase, CustodyObjectionStatus, CustodyToldVia, DAMAGE_TOLD, changed, lock_managed,
    lock_own, month_of, needs_telling, objection_open, publish, require_charged, required_text,
    tell_decision, write_told,
};
use crate::{Custody, conflict, field_error, notices, query_failed};

pub const OBJECTION_FILED: Action = Action::new("custody.damage.object");
pub const OBJECTION_WITHDRAWN: Action = Action::new("custody.damage.withdraw_objection");
pub const OBJECTION_ANSWERED: Action = Action::new("custody.damage.answer");

/// Object to a charge.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CustodyObjectionInput {
    /// 1–1000 characters.
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CustodyObjectionOutcome {
    /// The charge falls away.
    Accepted,
    /// He pays `amount` instead.
    Reduced,
    /// The charge stands.
    Rejected,
}

/// Answer an objection.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CustodyObjectionAnswerInput {
    pub outcome: CustodyObjectionOutcome,
    /// REDUCED only: in halalas, above 0 and below the charge.
    pub amount: Option<Money>,
    /// The written answer, 1–1000 characters. The employee reads it.
    pub reason: String,
}

fn not_open() -> AppError {
    conflict(
        "There is no objection waiting for an answer.",
        "status",
        "OBJECTION_NOT_OPEN",
    )
}

/// The caller's own CHARGED case (404 for anyone else's). 409 `status` NOT_CHARGED, OBJECTION_EXISTS
/// (a withdrawn one counts); 409 `objection_deadline` OBJECTION_DEADLINE_PASSED. From now on nothing is
/// deducted until it is answered. The holders of `custody.damage.manage` are told, except the one who
/// decided the charge. Audited without the text.
pub async fn file(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &CustodyObjectionInput,
) -> Result<CustodyDamageCase, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let today = module.today();
    let mut before = lock_own(&mut tx, caller, id, today).await?;
    // Read again behind the row lock: just after midnight the employee must not lose a day (d0062-4).
    let today = module.today();
    require_charged(&before)?;
    if needs_telling(&before) {
        // Who objects knows of the charge.
        write_told(&mut tx, &before, today, CustodyToldVia::Opened, None).await?;
        before = changed(&mut tx, caller, meta, DAMAGE_TOLD, &before, today).await?;
    }
    if before.objection.is_some() {
        return Err(conflict(
            "An objection to this charge was already filed.",
            "status",
            "OBJECTION_EXISTS",
        ));
    }
    // A run calculated just after midnight may have taken the charge (s530-14).
    let over = before
        .objection_deadline
        .is_some_and(|last| today > last.as_naive());
    if !before.may_object || over {
        return Err(conflict(
            "The last day to object has passed.",
            "objection_deadline",
            "OBJECTION_DEADLINE_PASSED",
        ));
    }
    let mut problems = Vec::new();
    let text = required_text(&input.text, "text", &mut problems);
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    sqlx::query(
        "UPDATE custody_damage_cases SET objection_status = 'SUBMITTED', objection_text = $3, objected_at = now(), \
         held_amount = 0, payroll_run_id = NULL WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(&text)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("file custody objection"))?;
    let after = changed(&mut tx, caller, meta, OBJECTION_FILED, &before, today).await?;
    notices::to_damage_managers(
        &mut tx,
        NotificationKind::CustodyChargeObjected,
        after.id,
        after.employee_id,
        NotificationParams::default(),
        after.decided_by,
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

/// The caller's own case: takes the open objection back; the charge stands as decided and there is no
/// second objection. 409 `status` OBJECTION_NOT_OPEN. Audited.
pub async fn withdraw(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<CustodyDamageCase, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let today = module.today();
    let before = lock_own(&mut tx, caller, id, today).await?;
    if !objection_open(&before) {
        return Err(not_open());
    }
    sqlx::query(
        "UPDATE custody_damage_cases SET objection_status = 'WITHDRAWN' WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("withdraw custody objection"))?;
    let after = changed(&mut tx, caller, meta, OBJECTION_WITHDRAWN, &before, today).await?;
    tx.commit().await?;
    Ok(after)
}

/// (stored status, what he pays now, the reason) of a valid answer to an objection against `due`
/// (pure).
fn check_answer(
    input: &CustodyObjectionAnswerInput,
    due: i64,
) -> Result<(CustodyObjectionStatus, i64, String), AppError> {
    let mut problems = Vec::new();
    let amount = input.amount.map(Money::halalas);
    let (status, now_due) = match (input.outcome, amount) {
        (CustodyObjectionOutcome::Reduced, Some(amount)) => {
            if amount < 1 {
                problems.push(field_error("amount", "OUT_OF_RANGE"));
            } else if amount >= due {
                problems.push(field_error("amount", "NOT_REDUCED"));
            }
            (CustodyObjectionStatus::Reduced, amount)
        }
        (CustodyObjectionOutcome::Reduced, None) => {
            problems.push(field_error("amount", "REQUIRED"));
            (CustodyObjectionStatus::Reduced, due)
        }
        (outcome, given) => {
            if given.is_some() {
                problems.push(field_error("amount", "NOT_ALLOWED"));
            }
            if outcome == CustodyObjectionOutcome::Accepted {
                (CustodyObjectionStatus::Accepted, 0)
            } else {
                (CustodyObjectionStatus::Rejected, due)
            }
        }
    };
    let reason = required_text(&input.reason, "reason", &mut problems);
    if problems.is_empty() {
        Ok((status, now_due, reason))
    } else {
        Err(AppError::validation(problems))
    }
}

/// Answers an open objection. Needs `custody.damage.manage` on the employee; never the employee
/// himself (400 OWN_CUSTODY) and never the person who decided the charge (403 `status`
/// DECIDER_CANNOT_ANSWER). 409 `status` OBJECTION_NOT_OPEN. What stays due is deducted from the run of
/// this month on; the employee is told. Audited without the reason.
pub async fn answer(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &CustodyObjectionAnswerInput,
) -> Result<CustodyDamageCase, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let today = module.today();
    let before = lock_managed(&mut tx, caller, id, today).await?;
    if !objection_open(&before) {
        return Err(not_open());
    }
    if before.decided_by == Some(caller.principal.membership_id) {
        return Err(AppError {
            code: kernel::ErrorCode::Forbidden,
            message: "Another person than the one who decided the charge answers the objection."
                .to_owned(),
            details: vec![field_error("status", "DECIDER_CANNOT_ANSWER")],
        });
    }
    let due = before.due_amount.map_or(0, Money::halalas);
    let (status, now_due, reason) = check_answer(input, due)?;
    // Nothing is taken while he may object (s530-B1), so this cannot happen; a clear answer, not a failed
    // constraint, if it ever does.
    if now_due < before.deducted_amount.halalas() {
        return Err(conflict(
            "More than this was already deducted.",
            "amount",
            "BELOW_DEDUCTED",
        ));
    }
    sqlx::query(
        "UPDATE custody_damage_cases SET objection_status = $3, answered_at = now(), answered_by_membership_id = $4, \
         answer_reason = $5, due_amount = $6::bigint, \
         deduct_month = CASE WHEN recovery = 'PAYROLL' THEN $7::date END, \
         status = CASE WHEN $6::bigint = 0 THEN 'NOT_CHARGED' ELSE status END, \
         closed_at = CASE WHEN $6::bigint = 0 THEN now() END, \
         closed_by_membership_id = CASE WHEN $6::bigint = 0 THEN $4 END WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(status.db_value())
    .bind(caller.principal.membership_id)
    .bind(&reason)
    .bind(now_due)
    .bind(month_of(today))
    .execute(&mut *tx)
    .await
    .map_err(query_failed("answer custody objection"))?;
    let after = changed(&mut tx, caller, meta, OBJECTION_ANSWERED, &before, today).await?;
    tell_decision(&mut tx, &after, status.db_value()).await?;
    publish(&mut tx, &after).await?;
    tx.commit().await?;
    Ok(after)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer_of(
        outcome: CustodyObjectionOutcome,
        amount: Option<i64>,
    ) -> Result<(CustodyObjectionStatus, i64), String> {
        check_answer(
            &CustodyObjectionAnswerInput {
                outcome,
                amount: amount.map(Money::from_halalas),
                reason: "synthetic".into(),
            },
            1_000,
        )
        .map(|(status, due, _)| (status, due))
        .map_err(|e| e.details[0].code.clone())
    }

    #[test]
    fn an_answer_only_lowers_the_charge() {
        use CustodyObjectionOutcome::{Accepted, Reduced, Rejected};
        assert_eq!(
            answer_of(Accepted, None),
            Ok((CustodyObjectionStatus::Accepted, 0))
        );
        assert_eq!(
            answer_of(Reduced, Some(400)),
            Ok((CustodyObjectionStatus::Reduced, 400))
        );
        assert_eq!(
            answer_of(Rejected, None),
            Ok((CustodyObjectionStatus::Rejected, 1_000))
        );
        assert_eq!(answer_of(Reduced, None), Err("REQUIRED".into()));
        assert_eq!(answer_of(Reduced, Some(1_000)), Err("NOT_REDUCED".into()));
        assert_eq!(answer_of(Reduced, Some(0)), Err("OUT_OF_RANGE".into()));
        assert_eq!(answer_of(Rejected, Some(5)), Err("NOT_ALLOWED".into()));
    }
}
