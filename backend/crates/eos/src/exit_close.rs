//! When an exit case closes (T-0290 S-H, migration 0159).
//!
//! - **By itself**, in the transaction that settles it: its settlement is confirmed, and its payment is recorded or there is nothing to
//!   pay (net 0). IN_PROGRESS → COMPLETED.
//! - **It opens again** when that payment is undone. COMPLETED → IN_PROGRESS.
//! - **By hand** when the net is below 0: the employee owes the company, no payment will ever close the case, and the case is where
//!   that shows ([`ExitCase::employee_owes`]). Somebody with `eos.exit.manage` closes it and says what became of it. So he does when a
//!   settled case is still open: the release before this one settles without closing (q0161-1).
//!
//! Each writes one history row and one audit row; the note is in neither. Lock order: the case, then its settlement
//! ([`lock_case_of`]), as `exit_cases` does.

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::TenantTx;
use kernel::AppError;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::exit_cases::{
    ExitCase, ExitCaseEventKind, ExitCaseStatus, add_event, load, lock_open, refuse_self, reread,
    text,
};
use crate::settlements::{self, Settlement, SettlementStatus};
use crate::{EXIT_MANAGE, Eos, conflict, invalid, query_failed};

pub const EXIT_CASE_COMPLETED: Action = Action::new("eos.exit_case.complete");
pub const EXIT_CASE_REOPENED: Action = Action::new("eos.exit_case.reopen");

const MIN_NOTE: usize = 10;
const MAX_NOTE: usize = 500;

/// What became of the amount the employee owed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExitCloseReason {
    /// The company received it.
    Received,
    /// The company let it go.
    Waived,
    Other,
}

impl ExitCloseReason {
    pub const fn db_value(self) -> &'static str {
        match self {
            ExitCloseReason::Received => "RECEIVED",
            ExitCloseReason::Waived => "WAIVED",
            ExitCloseReason::Other => "OTHER",
        }
    }

    pub(crate) fn from_db(value: &str) -> Option<Self> {
        [Self::Received, Self::Waived, Self::Other]
            .into_iter()
            .find(|reason| reason.db_value() == value)
    }
}

/// Close a case whose employee owes the company.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ExitCloseInput {
    /// The version read.
    pub version: i32,
    pub reason: ExitCloseReason,
    /// 10–500 characters (LENGTH): what was received, waived or agreed.
    pub note: String,
}

/// Locks the case of settlement `settlement_id`, if it has one. Call it before the settlement itself is locked.
pub(crate) async fn lock_case_of(tx: &mut TenantTx, settlement_id: Uuid) -> Result<(), AppError> {
    sqlx::query(
        "SELECT c.id FROM exit_cases c JOIN eos_settlements s ON s.tenant_id = c.tenant_id AND s.exit_case_id = c.id \
         WHERE s.tenant_id = $1 AND s.id = $2 FOR UPDATE OF c",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(settlement_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("lock the case of a settlement"))?;
    Ok(())
}

/// Nothing is left between the two: confirmed, and paid or with nothing to pay.
fn is_settled(settlement: &Settlement) -> bool {
    settlement.status == SettlementStatus::Confirmed
        && (settlement.payment.is_some() || settlement.net_amount.halalas() == 0)
}

fn moved(from: ExitCaseStatus, to: ExitCaseStatus) -> Value {
    json!({ "status": { "from": from, "to": to } })
}

async fn note_move(
    tx: &mut TenantTx,
    (actor, meta): (&Actor, &RequestMeta),
    case_id: Uuid,
    (kind, action): (ExitCaseEventKind, Action),
    changes: Value,
) -> Result<(), AppError> {
    let by = match actor {
        Actor::User { membership_id, .. } => *membership_id,
        Actor::System | Actor::Platform => None,
    };
    add_event(tx, case_id, kind, changes.clone(), by).await?;
    audit::record(
        tx,
        actor,
        meta,
        AuditEvent {
            action,
            entity_type: "exit_case",
            entity_id: Some(case_id),
            before: None,
            after: Some(changes),
        },
    )
    .await?;
    Ok(())
}

/// Closes the case of `settlement` when that is settled now. Nothing without a case, and nothing when the case is not under way.
pub(crate) async fn settled(
    tx: &mut TenantTx,
    by: (&Actor, &RequestMeta),
    settlement: &Settlement,
) -> Result<(), AppError> {
    let Some(case_id) = settlement.exit_case_id.filter(|_| is_settled(settlement)) else {
        return Ok(());
    };
    let case = load(tx, case_id, true)
        .await?
        .ok_or_else(AppError::internal)?;
    if case.status != ExitCaseStatus::InProgress {
        return Ok(());
    }
    sqlx::query(
        "UPDATE exit_cases SET status = 'COMPLETED', completed_at = now(), version = version + 1 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(case_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("complete exit case"))?;
    let kind = (ExitCaseEventKind::Completed, EXIT_CASE_COMPLETED);
    let changes = moved(ExitCaseStatus::InProgress, ExitCaseStatus::Completed);
    note_move(tx, by, case_id, kind, changes).await
}

/// Opens the case of `settlement` again: its payment was undone. 409 `payment_id` OTHER_OPEN_CASE while the employee has another open
/// case (one per employee).
pub(crate) async fn unsettled(
    tx: &mut TenantTx,
    by: (&Actor, &RequestMeta),
    settlement: &Settlement,
) -> Result<(), AppError> {
    let Some(case_id) = settlement.exit_case_id.filter(|_| !is_settled(settlement)) else {
        return Ok(());
    };
    let case = load(tx, case_id, true)
        .await?
        .ok_or_else(AppError::internal)?;
    if case.status != ExitCaseStatus::Completed {
        return Ok(());
    }
    let another: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM exit_cases WHERE tenant_id = $1 AND employee_id = $2 \
         AND status IN ('DRAFT', 'IN_PROGRESS'))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(case.employee_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("look for another open exit case"))?;
    if another {
        return Err(conflict(
            "The employee has another open exit case, so the case of this payment cannot be opened again.",
            "payment_id",
            "OTHER_OPEN_CASE",
        ));
    }
    sqlx::query(
        "UPDATE exit_cases SET status = 'IN_PROGRESS', completed_at = NULL, close_reason = NULL, close_note = NULL, \
         version = version + 1 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(case_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("open exit case again"))?;
    let kind = (ExitCaseEventKind::Reopened, EXIT_CASE_REOPENED);
    let changes = moved(ExitCaseStatus::Completed, ExitCaseStatus::InProgress);
    note_move(tx, by, case_id, kind, changes).await
}

/// Needs `eos.exit.manage`. Closes a case by hand, usually because the employee owes the company after its settlement was confirmed. 404; 403 his own case;
/// 409 STALE_VERSION, NOT_OPEN, `settlement` NOTHING_OWED (its settlement is not confirmed, or its payment is still to come: such a case
/// closes by itself); 400 `note` LENGTH. A settled case that is still open is taken too. History + audit, without the note.
pub async fn close(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &ExitCloseInput,
) -> Result<ExitCase, AppError> {
    let note = text(Some(&input.note), "note", MAX_NOTE)
        .ok()
        .flatten()
        .filter(|note| note.chars().count() >= MIN_NOTE)
        .ok_or_else(|| invalid("note", "LENGTH"))?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, EXIT_MANAGE).await?;
    let stored = lock_open(&mut tx, id, input.version).await?;
    refuse_self(&mut tx, caller, stored.employee_id).await?;
    let closable = match settlements::of_exit_case(&mut tx, id).await? {
        Some(found) if found.owed_by_employee().is_some() => true,
        Some(found) => settlements::load(&mut tx, found.id)
            .await?
            .is_some_and(|settlement| is_settled(&settlement)),
        None => false,
    };
    if stored.status != ExitCaseStatus::InProgress || !closable {
        return Err(conflict(
            "This case closes by itself when its settlement is paid: only one whose employee owes the company, or whose \
             settlement is settled already, is closed by hand.",
            "settlement",
            "NOTHING_OWED",
        ));
    }
    sqlx::query(
        "UPDATE exit_cases SET status = 'COMPLETED', completed_at = now(), close_reason = $3, close_note = $4, \
         version = version + 1 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(input.reason.db_value())
    .bind(&note)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("close exit case"))?;
    let changes = json!({
        "status": { "from": ExitCaseStatus::InProgress, "to": ExitCaseStatus::Completed },
        "close_reason": { "from": null, "to": input.reason },
        "close_note": { "changed": true },
    });
    let actor = Actor::from_principal(&caller.principal);
    let kind = (ExitCaseEventKind::Completed, EXIT_CASE_COMPLETED);
    note_move(&mut tx, (&actor, meta), id, kind, changes).await?;
    let closed = reread(&mut tx, caller, id, module.today()).await?;
    tx.commit().await?;
    Ok(closed)
}
