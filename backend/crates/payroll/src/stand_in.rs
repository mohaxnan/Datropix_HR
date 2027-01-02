//! Who may not approve a payroll run in somebody's place (T-0206): whoever prepared or calculated it.
//! The engine already keeps the sender out; here also the one who opened the run, calculated it, sent
//! it, or wrote, changed, took out or uploaded one of its entries, and whoever made a correction of an
//! earlier payslip that the run pays or takes back (T-0203), and whoever decided a charge for a custody
//! item that the run takes, or answered the objection to it (T-0154), and whoever decided that the run pays the month
//! somebody joined in (T-0280), and whoever recorded a court decision
//! or a written consent that the run uses (T-0229). Whoever chose not to pay the closed months of a raise that the run pays first is
//! kept out too, the account owner excepted: he may decide any run, so no request is stuck by that choice (T-0280). Read from the run, its entries, its payslips
//! and the audit log, which nobody can edit.

use access::DefaultRole;
use approvals::{GuardFuture, StandInAttempt, StandInGuard};
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::entry_import::ENTRIES_IMPORTED;
use crate::runs::{
    ENTRY_CREATED, ENTRY_DELETED, ENTRY_UPDATED, RUN_CALCULATED, RUN_CREATED, RUN_REVIEWED,
};
use crate::{APPROVAL_TYPE_CODE, conflict, query_failed};

/// The guard of `payroll_run` requests (wired in bins/api).
#[derive(Debug, Clone, Copy, Default)]
pub struct PreparersGuard;

impl StandInGuard for PreparersGuard {
    fn request_type_code(&self) -> &'static str {
        APPROVAL_TYPE_CODE
    }

    fn check<'a>(&'a self, tx: &'a mut TenantTx, attempt: StandInAttempt<'a>) -> GuardFuture<'a> {
        Box::pin(async move {
            // A run nobody can name has preparers nobody can name.
            let member = attempt.membership_id;
            let prepared = match attempt.entity_ref {
                Some(run_id) => {
                    preparers(tx, run_id).await?.contains(&member)
                        || (crate::salary_kinds::choosers_of_run(tx, run_id)
                            .await?
                            .contains(&member)
                            && !is_account_owner(tx, member).await?)
                }
                None => true,
            };
            if prepared {
                return Err(conflict(
                    "Whoever prepared or calculated a payroll run cannot approve it.",
                    "member",
                    "PREPARED_THE_RUN",
                ));
            }
            Ok(())
        })
    }
}

/// Does `member` hold the owner role?
pub(crate) async fn is_account_owner(tx: &mut TenantTx, member: Uuid) -> Result<bool, AppError> {
    let owner = access::roles::find_role(tx, DefaultRole::Owner.code()).await?;
    let roles = access::pools::roles_of(tx, member).await?;
    Ok(owner.is_some_and(|role| roles.contains(&role.id)))
}

/// The memberships that had a hand in run `run_id`.
async fn preparers(tx: &mut TenantTx, run_id: Uuid) -> Result<Vec<Uuid>, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let created: Option<Uuid> = sqlx::query_scalar(
        "SELECT created_by_membership_id FROM payroll_runs WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(run_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read who opened the run"))?
    .flatten();
    let entries: Vec<(Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT id, created_by_membership_id FROM payroll_run_entries WHERE tenant_id = $1 AND run_id = $2",
    )
    .bind(tenant)
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read who wrote the entries"))?;
    let ids: Vec<Uuid> = entries.iter().map(|(id, _)| *id).collect();
    let mut people: Vec<Uuid> = entries.into_iter().filter_map(|(_, by)| by).collect();
    people.extend(created);
    let acts = [RUN_CREATED, RUN_CALCULATED, RUN_REVIEWED, ENTRIES_IMPORTED];
    people.extend(audit::actors::of(tx, "payroll_run", &[run_id], &acts).await?);
    let acts = [ENTRY_CREATED, ENTRY_UPDATED];
    people.extend(audit::actors::of(tx, "payroll_run_entry", &ids, &acts).await?);
    // An entry that is gone names its run only in its last event.
    people.extend(
        audit::actors::of_removed(tx, "payroll_run_entry", ENTRY_DELETED, "run_id", run_id).await?,
    );
    people.extend(crate::corrections::makers_of_run(tx, run_id).await?);
    let late = crate::late_joiners::paid_by_run(tx, run_id).await?;
    people.extend(late.into_iter().map(|(_, decided_by)| decided_by));
    people.extend(custody::payroll::deciders_of_run(tx, run_id).await?);
    people.extend(crate::deduction_limit::makers_of_run(tx, run_id).await?);
    Ok(people)
}
