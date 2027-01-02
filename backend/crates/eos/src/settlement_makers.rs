//! Who may not approve a settlement (T-0290 S-G, q1076-2): whoever had a hand in its amounts. That is everybody who set an amount by
//! hand or took it back (the compensation on the exit lines too), and whoever added, changed or deleted an addition or a deduction, answered
//! a month that was owed, chose about an attendance difference, decided about a month of the last salary (T-0290), or dismissed the
//! attendance sheet, for that leaves its days out (T-0326). Confirming the sheet is no hand in the amounts: it counts what was recorded.
//! The engine already keeps out the sender and the employee himself. Asked on every approval: on the ordinary path, in somebody's
//! place, and before a step is given away.
//!
//! The account owner is excepted: he is the approver when there is nobody else. So no request is stuck: when nobody of a step may
//! approve it, it can be handed to another person or decided in their place, and the settlement says so ([`NO_FREE_APPROVER`]).

use access::DefaultRole;
use approvals::requests::Decision;
use approvals::{DecideAttempt, DecideGuard, GuardFuture, StandInAttempt, StandInGuard};
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::earlier_months::MONTH_ANSWERED;
use crate::last_salary::MONTH_DECIDED;
use crate::settlement_amounts::{ENTRY_ADDED, ENTRY_CHANGED, ENTRY_DELETED};
use crate::settlement_differences::DIFFERENCE_CHOSEN;
use crate::{APPROVAL_TYPE_CODE, conflict, query_failed, settlement_sheets};

/// 409 `member`: he had a hand in the amounts of this settlement.
pub const PREPARED_THE_SETTLEMENT: &str = "PREPARED_THE_SETTLEMENT";

/// Warning on a settlement that waits for people who all had a hand in its amounts.
pub const NO_FREE_APPROVER: &str = "NO_FREE_APPROVER";

/// The guard of `eos_settlement` requests (wired in bins/api and in [`crate::Eos::new`]).
#[derive(Debug, Clone, Copy, Default)]
pub struct MakersGuard;

impl DecideGuard for MakersGuard {
    fn check<'a>(&'a self, tx: &'a mut TenantTx, attempt: DecideAttempt<'a>) -> GuardFuture<'a> {
        Box::pin(async move {
            match (attempt.request_type_code, attempt.decision, attempt.decider) {
                (APPROVAL_TYPE_CODE, Decision::Approve, Some(member)) => {
                    refuse_maker(tx, attempt.entity_ref, member).await
                }
                _ => Ok(()),
            }
        })
    }

    fn judges_people(&self) -> bool {
        true
    }
}

impl StandInGuard for MakersGuard {
    fn request_type_code(&self) -> &'static str {
        APPROVAL_TYPE_CODE
    }

    fn check<'a>(&'a self, tx: &'a mut TenantTx, attempt: StandInAttempt<'a>) -> GuardFuture<'a> {
        Box::pin(refuse_maker(tx, attempt.entity_ref, attempt.membership_id))
    }
}

async fn refuse_maker(
    tx: &mut TenantTx,
    settlement: Option<Uuid>,
    member: Uuid,
) -> Result<(), AppError> {
    // A settlement nobody can name has makers nobody can name.
    let maker = match settlement {
        Some(id) => makers(tx, id).await?.contains(&member),
        None => true,
    };
    if !maker || is_account_owner(tx, member).await? {
        return Ok(());
    }
    Err(conflict(
        "Whoever set an amount of a settlement, changed its additions and deductions or left its attendance out cannot approve it. Another approver of this \
         step decides it. Is there none, somebody who may act for approvers hands the step to another person, or the account owner \
         decides it in the approver's place.",
        "member",
        PREPARED_THE_SETTLEMENT,
    ))
}

/// The memberships that had a hand in the amounts of settlement `id`. An entry that is gone is only in the audit log.
async fn makers(tx: &mut TenantTx, id: Uuid) -> Result<Vec<Uuid>, AppError> {
    let mut people: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT edited_by_membership_id FROM eos_settlement_edits WHERE tenant_id = $1 AND settlement_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read who set the amounts of a settlement"))?;
    let acts = [
        ENTRY_ADDED,
        ENTRY_CHANGED,
        ENTRY_DELETED,
        MONTH_ANSWERED,
        DIFFERENCE_CHOSEN,
        MONTH_DECIDED,
    ];
    people.extend(audit::actors::of(tx, "eos_settlement", &[id], &acts).await?);
    people.extend(settlement_sheets::left_out_by(tx, id).await?);
    Ok(people)
}

/// Does `member` hold the owner role? He may do for himself what nobody else may: there may be nobody else.
pub(crate) async fn is_account_owner(tx: &mut TenantTx, member: Uuid) -> Result<bool, AppError> {
    let owner = access::roles::find_role(tx, DefaultRole::Owner.code()).await?;
    let roles = access::pools::roles_of(tx, member).await?;
    Ok(owner.is_some_and(|role| roles.contains(&role.id)))
}
