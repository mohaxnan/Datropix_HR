//! Display names on approval views (card T-0140, UAT finding L5): the requester, the subject, the
//! assignee, the history actors and the delegation parties, read through the org port. Only the
//! functions that already decided the caller may see the request (or delegation) call these, so a
//! name is never shown to someone who could not open the record. Names and employee codes only.

use std::collections::{BTreeSet, HashMap};

use db::TenantTx;
use kernel::{AppError, EmployeeRef};
use uuid::Uuid;

use crate::Approvals;
use crate::delegations::Delegation;
use crate::requests::{ApprovalRequest, HistoryEntry};

/// Fills the names of `requests` and `history` in the caller's transaction.
pub(crate) async fn fill(
    engine: &Approvals,
    tx: &mut TenantTx,
    requests: &mut [ApprovalRequest],
    history: &mut [HistoryEntry],
) -> Result<(), AppError> {
    let mut refs: BTreeSet<Uuid> = BTreeSet::new();
    for request in requests.iter() {
        refs.insert(request.requester_membership_id);
        refs.insert(request.subject_ref);
        refs.extend(request.assignee_membership_id);
    }
    for entry in history.iter() {
        refs.extend(entry.actor_membership_id);
        refs.extend(entry.on_behalf_of_membership_id);
        refs.extend(entry.to_membership_id);
    }
    let names = lookup(engine, tx, refs).await?;
    let name = |id: Option<Uuid>| id.and_then(|id| names.get(&id).cloned());
    for request in requests.iter_mut() {
        request.requester = name(Some(request.requester_membership_id));
        request.subject = name(Some(request.subject_ref));
        request.assignee = name(request.assignee_membership_id);
    }
    for entry in history.iter_mut() {
        entry.actor = name(entry.actor_membership_id);
        entry.on_behalf_of = name(entry.on_behalf_of_membership_id);
        entry.to = name(entry.to_membership_id);
    }
    Ok(())
}

/// Fills the names of the two parties of `delegations`.
pub(crate) async fn fill_delegations(
    engine: &Approvals,
    tx: &mut TenantTx,
    delegations: &mut [Delegation],
) -> Result<(), AppError> {
    let refs: BTreeSet<Uuid> = delegations
        .iter()
        .flat_map(|d| [d.from_membership_id, d.to_membership_id])
        .collect();
    let names = lookup(engine, tx, refs).await?;
    for delegation in delegations.iter_mut() {
        delegation.from_employee = names.get(&delegation.from_membership_id).cloned();
        delegation.to_employee = names.get(&delegation.to_membership_id).cloned();
    }
    Ok(())
}

async fn lookup(
    engine: &Approvals,
    tx: &mut TenantTx,
    refs: BTreeSet<Uuid>,
) -> Result<HashMap<Uuid, EmployeeRef>, AppError> {
    if refs.is_empty() {
        return Ok(HashMap::new());
    }
    let refs: Vec<Uuid> = refs.into_iter().collect();
    engine.org.names(tx, &refs).await
}
