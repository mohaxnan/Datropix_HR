//! Months close in order (card T-0244 slice 5, migration 0101).
//!
//! - [`refuse_unclosed`] — a new run comes after the latest run of its legal entity (409 `month`
//!   EARLIER_THAN_LATEST, detail `latest_month:<YYYY-MM>`, q799-2) and waits until every earlier run is LOCKED
//!   or SKIPPED: 409 `month` PREVIOUS_UNCLOSED, with the oldest such month as the detail
//!   `previous_month:<YYYY-MM>` (code = its status). A company's first run may be any month. A trial run
//!   (T-0244 S9, [`crate::trial`]) never counts here, neither as the latest nor as an earlier open month.
//! - [`skip`] — a month gets no salary run: a DRAFT or CALCULATED run that was never sent and has no
//!   entry becomes SKIPPED with a reason, while the entity has no run of a later month. What a
//!   calculation held for it (loan installments, penalties, refunds, custody charges) is free again and
//!   its payslips go, as when a run is deleted ([`crate::run_delete`]). Each loan of its people with an
//!   installment due in that month moves that one to a month added at the end of the loan and keeps every other
//!   ([`loans::postpone_month`], the Owner's rule of T-0279), so the next month deducts only its own
//!   installment; a loan with nothing due that month is untouched, so a second skip never moves it twice.
//!   Before anything is freed the month is calculated: when people have a wage due, the skip needs the
//!   confirmation that it was paid outside this system (409 `wages_paid_outside` WAGES_DUE_CONFIRM), and what the
//!   calculation held is stored, so HR sees it and may close it before the next run ([`crate::skip_items`], migration
//!   0105; decided by claude-orch 2026-12-27: warn, never refuse).
//! - [`unskip`] — the skip is taken back (SKIPPED -> DRAFT), again only while no later run exists. The
//!   moved installments stay in their added month at the end; on the loan itself HR may take its skip of the month
//!   back once the month is open again ([`loans::month_changes::undo_skip`]).
//!
//! Every rule here holds per pay group (T-0250 S1, [`crate::pay_groups`]): the runs of another group of the same
//! legal entity neither block nor are blocked.
//!
//! The three take one transaction-level lock per legal entity, so a new run and a skip or its undo of
//! the same entity never pass each other. The database checks the same moves again (trigger
//! `payroll_runs_check_skip`, migration 0101). Both writes need `payroll.run.manage` and are audited; the
//! reason stays under RLS and is never logged.

use std::collections::HashMap;

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{Datelike, NaiveDate};
use db::TenantTx;
use kernel::AppError;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::run_delete::WAS_SENT;
use crate::runs::{PayrollRun, RunStatus, load, lock_status, not_open};
use crate::skip_items::{self, PayrollRunSkipResult, WAGES_DUE_CONFIRM};
use crate::{Payroll, RUN_MANAGE, conflict, field_error, invalid, query_failed};

pub const RUN_SKIPPED: Action = Action::new("payroll.run.skip");
pub const RUN_UNSKIPPED: Action = Action::new("payroll.run.unskip");

/// 409 detail code (field `month`): an earlier month of the legal entity is neither LOCKED nor SKIPPED.
pub const PREVIOUS_UNCLOSED: &str = "PREVIOUS_UNCLOSED";
/// 409 detail code (field `run`): the run has entries; delete them first.
pub const HAS_ENTRIES: &str = "HAS_ENTRIES";
/// 409 detail code (field `month`): the legal entity has a run of a later month already (q799-2, decided by
/// claude-orch); detail `latest_month:<YYYY-MM>` = that run's status.
pub const EARLIER_THAN_LATEST: &str = "EARLIER_THAN_LATEST";
/// 409 detail code (field `month`): the legal entity has a run of a later month.
pub const LATER_RUN_EXISTS: &str = "LATER_RUN_EXISTS";
/// 409 detail code (field `status`): the run is not SKIPPED.
pub const NOT_SKIPPED: &str = "NOT_SKIPPED";

/// Characters of a skip reason (migration 0101 CHECK).
const REASON: std::ops::RangeInclusive<usize> = 10..=300;

/// Why a month is skipped.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayrollRunSkipInput {
    /// 10-300 characters; shown on the run, stays under RLS, never logged.
    pub reason: String,
    /// The wages of this month were paid outside this system (before go-live, by the HR system run beside it, or
    /// history entered as records). Needed when the month's calculation has people with a wage due: this system never
    /// pays a skipped month later. Kept in the audit row.
    #[serde(default)]
    pub wages_paid_outside: bool,
}

/// One lock per legal entity for the order of its months, held until the transaction ends.
pub(crate) async fn hold_month_order(
    tx: &mut TenantTx,
    legal_entity_id: Uuid,
) -> Result<(), AppError> {
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('payroll.month_order:' || $1::text, 0))",
    )
    .bind(legal_entity_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("hold the month order"))?;
    Ok(())
}

fn month_of(start: NaiveDate) -> String {
    format!("{:04}-{:02}", start.year(), start.month())
}

/// The oldest earlier month of a pay group that is neither LOCKED nor SKIPPED: a new run waits for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollUnclosedMonth {
    /// `YYYY-MM`.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^\d{4}-\d{2}$"))]
    pub month: String,
    pub run_id: Uuid,
    pub status: RunStatus,
}

/// For each of `pay_groups`, its oldest live run before the month starting `month_start` that is neither LOCKED nor
/// SKIPPED; a group without one is not in the map. THE rule behind [`PREVIOUS_UNCLOSED`]: [`refuse_unclosed`] refuses
/// with it and the month overview shows it ([`crate::month_overview`]). A trial run never counts.
pub(crate) async fn oldest_unclosed(
    tx: &mut TenantTx,
    pay_groups: &[Uuid],
    month_start: NaiveDate,
) -> Result<HashMap<Uuid, PayrollUnclosedMonth>, AppError> {
    let rows: Vec<(Uuid, Uuid, NaiveDate, String)> = sqlx::query_as(
        "SELECT DISTINCT ON (pay_group_id) pay_group_id, id, period_start, status FROM payroll_runs \
         WHERE tenant_id = $1 AND pay_group_id = ANY($2) AND period_start < $3 \
           AND status NOT IN ('LOCKED', 'SKIPPED') AND NOT is_trial \
         ORDER BY pay_group_id, period_start",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(pay_groups)
    .bind(month_start)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find the earlier open payroll months"))?;
    rows.into_iter()
        .map(|(group, run_id, start, status)| {
            let status = RunStatus::from_db(&status).ok_or_else(AppError::internal)?;
            let month = month_of(start);
            Ok((
                group,
                PayrollUnclosedMonth {
                    month,
                    run_id,
                    status,
                },
            ))
        })
        .collect()
}

/// Per pay group (T-0250 S1): only the runs of `pay_group_id` count.
/// 409 `month` [`EARLIER_THAN_LATEST`] when `legal_entity_id` has a run after the month starting `month_start`,
/// and 409 `month` PREVIOUS_UNCLOSED while a run of it before that month is neither LOCKED nor SKIPPED. Called by [`crate::runs::create`] in its transaction; the lock it takes
/// keeps a skip being taken back at the same moment from passing it.
pub(crate) async fn refuse_unclosed(
    tx: &mut TenantTx,
    legal_entity_id: Uuid,
    pay_group_id: Uuid,
    month_start: NaiveDate,
) -> Result<(), AppError> {
    hold_month_order(tx, legal_entity_id).await?;
    let latest: Option<(NaiveDate, String)> = sqlx::query_as(
        "SELECT period_start, status FROM payroll_runs \
         WHERE tenant_id = $1 AND legal_entity_id = $2 AND period_start > $3 AND NOT is_trial \
           AND pay_group_id = $4 \
         ORDER BY period_start DESC LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(legal_entity_id)
    .bind(month_start)
    .bind(pay_group_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the latest payroll month"))?;
    if let Some((start, status)) = latest {
        let mut error = conflict(
            "This legal entity has a payroll run of a later month; a new run must come after it.",
            "month",
            EARLIER_THAN_LATEST,
        );
        error.details.push(field_error(
            format!("latest_month:{}", month_of(start)),
            &status,
        ));
        return Err(error);
    }
    let open = oldest_unclosed(tx, &[pay_group_id], month_start)
        .await?
        .remove(&pay_group_id);
    match open {
        None => Ok(()),
        Some(open) => {
            let mut error = conflict(
                "An earlier payroll month of this legal entity is not locked or skipped yet; close it first.",
                "month",
                PREVIOUS_UNCLOSED,
            );
            error.details.push(field_error(
                format!("previous_month:{}", open.month),
                open.status.db_value(),
            ));
            Err(error)
        }
    }
}

/// 409 `month` LATER_RUN_EXISTS when the legal entity has a run of a month after `run`'s.
async fn refuse_later(tx: &mut TenantTx, run: &PayrollRun) -> Result<(), AppError> {
    let later: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_runs WHERE tenant_id = $1 AND legal_entity_id = $2 \
         AND period_start > $3 AND pay_group_id = $4)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run.legal_entity_id)
    .bind(run.period_start.as_naive())
    .bind(run.pay_group_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find a later payroll run"))?;
    if later {
        return Err(conflict(
            "This legal entity has a payroll run of a later month.",
            "month",
            LATER_RUN_EXISTS,
        ));
    }
    Ok(())
}

/// The run held for a caller who may skip or take back: right first, 404 unknown, then the month lock
/// before the run's row lock (the order [`refuse_unclosed`] and a calculation keep too).
pub(crate) async fn held(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
) -> Result<(TenantTx, PayrollRun), AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_MANAGE).await?;
    let found = load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    hold_month_order(&mut tx, found.legal_entity_id).await?;
    let run = lock_status(&mut tx, run_id).await?;
    Ok((tx, run))
}

/// Skips the run's month. Needs `payroll.run.manage`. 400 `reason` LENGTH; 404 unknown run (also another
/// company's); 409 `status` RUN_NOT_OPEN (sent, approved, locked or skipped already) or [`WAS_SENT`];
/// 409 `run` [`HAS_ENTRIES`]; 409 `month` [`LATER_RUN_EXISTS`]; 409 `wages_paid_outside` [`WAGES_DUE_CONFIRM`]
/// (detail `wages_due_count:<n>`, or `wages_due_count:unknown` when the calculation refuses the month; a server error
/// or PAYROLL_BUSY of the calculation is answered as it is). The month's calculation is undone inside the skip
/// (q828-1). Audited with the reason, the confirmation, the count (`"unknown"` when not known) and what moved (no amount).
pub async fn skip(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    input: &PayrollRunSkipInput,
) -> Result<PayrollRunSkipResult, AppError> {
    let reason = input.reason.trim();
    if !REASON.contains(&reason.chars().count()) {
        return Err(invalid("reason", "LENGTH"));
    }
    let (mut tx, run) = held(module, caller, run_id).await?;
    if !run.status.is_open() {
        return Err(not_open());
    }
    // T-0244 S9: a trial run is no month of the payroll; it is deleted, never skipped.
    if run.is_trial {
        return Err(conflict(
            "A trial payroll run is never skipped: delete it instead.",
            "status",
            crate::trial::TRIAL_RUN,
        ));
    }
    if run.reviewed_at.is_some() || run.approval_request_id.is_some() {
        return Err(conflict(
            "This payroll run was sent for approval before, so its month cannot be skipped.",
            "status",
            WAS_SENT,
        ));
    }
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let entries: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM payroll_run_entries WHERE tenant_id = $1 AND run_id = $2",
    )
    .bind(tenant)
    .bind(run.id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("count the entries of a run"))?;
    if entries > 0 {
        return Err(conflict(
            "This payroll run has entries; delete them before skipping its month.",
            "run",
            HAS_ENTRIES,
        ));
    }
    refuse_later(&mut tx, &run).await?;
    // The month as it would be paid now: who has a wage due, and what the calculation holds (undone again).
    let (found, people) = skip_items::month_now(module, &mut tx, &run).await?;
    let wages_due = found
        .wages_due
        .map_or_else(|| json!("unknown"), |count| json!(count));
    if found.wages_due != Some(0) && !input.wages_paid_outside {
        let mut error = conflict(
            "People may have a wage due in this month. Skip it only when their wages were paid outside this system.",
            "wages_paid_outside",
            WAGES_DUE_CONFIRM,
        );
        let count = found
            .wages_due
            .map_or_else(|| "unknown".to_owned(), |count| count.to_string());
        error
            .details
            .push(field_error(format!("wages_due_count:{count}"), "WAGES_DUE"));
        return Err(error);
    }
    // What a calculation held is free again, and its payslips go (as a deletion does).
    let installments = loans::payroll::release_run(&mut tx, run.id).await?;
    // A loan that run was to pay out waits for the next one (T-0279 S5).
    let payouts = loans::run_payout::release(&mut tx, run.id).await?;
    // So do a business trip (T-0270) and flight tickets (T-0297).
    let freed = crate::trip_pay::release(&mut tx, run.id).await?;
    let penalties = discipline::payroll::release_run(&mut tx, run.id).await?;
    let charges = custody::payroll::release_run(&mut tx, run.id).await?;
    let payslips = sqlx::query("DELETE FROM payroll_payslips WHERE tenant_id = $1 AND run_id = $2")
        .bind(tenant)
        .bind(run.id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("delete the payslips of a skipped run"))?
        .rows_affected();
    let notes = crate::run_notes::delete_of_run(&mut tx, run.id).await?;
    crate::entry_file_record::delete_of_run(&mut tx, run.id).await?;
    let from = run.period_start.as_naive();
    let moved =
        loans::postpone_month(&mut tx, &people, from, Some(caller.principal.membership_id)).await?;
    sqlx::query(
        "UPDATE payroll_runs SET status = 'SKIPPED', skip_reason = $3, employee_count = 0, gross_total = 0, \
         deduction_total = 0, net_total = 0, employer_contribution_total = 0, warning_count = 0, \
         needs_recalculation = false, calculated_at = NULL WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(run.id)
    .bind(reason)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("skip payroll run"))?;
    skip_items::store(&mut tx, run.id, &found).await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: RUN_SKIPPED,
            entity_type: "payroll_run",
            entity_id: Some(run.id),
            before: Some(json!({
                "month": run.month, "legal_entity_id": run.legal_entity_id, "status": run.status,
                "employee_count": run.employee_count, "net_total": run.net_total,
            })),
            after: Some(json!({
                "status": RunStatus::Skipped, "reason": reason, "payslips_removed": payslips, "notes_removed": notes,
                "loan_installments_released": installments.len(), "loan_payouts_released": payouts.len(),
                "business_trips_released": freed.trips.len(), "flight_tickets_released": freed.tickets.len(),
                "disciplinary_penalties_released": penalties.penalties.len(),
                "refunds_released": penalties.refunds.len(), "custody_charges_released": charges.len(),
                "loans_moved": moved.loans, "loan_installments_moved": moved.installments,
                "wages_due_count": wages_due, "wages_paid_outside": input.wages_paid_outside,
                "items_given_back": found.counts(),
            })),
        },
    )
    .await?;
    let after = load(&mut tx, run.id)
        .await?
        .ok_or_else(AppError::internal)?;
    let released = skip_items::of_skipped(module, &mut tx, &after, found.wages_due).await?;
    tx.commit().await?;
    Ok(PayrollRunSkipResult {
        run: after,
        released,
    })
}

/// Takes the skip back: the run is DRAFT again. Needs `payroll.run.manage`. 404 unknown run; 409 `status`
/// [`NOT_SKIPPED`]; 409 `month` [`LATER_RUN_EXISTS`]. Moved loan installments stay moved. What HR closed of the skip
/// stays closed: a penalty or a charge settled outside is never taken again by this month's new calculation, and a
/// re-skip never lists it again (q828-5). Audited with the reason the skip had.
pub async fn unskip(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
) -> Result<PayrollRun, AppError> {
    let (mut tx, run) = held(module, caller, run_id).await?;
    if run.status != RunStatus::Skipped {
        return Err(conflict(
            "This payroll run is not skipped.",
            "status",
            NOT_SKIPPED,
        ));
    }
    refuse_later(&mut tx, &run).await?;
    sqlx::query(
        "UPDATE payroll_runs SET status = 'DRAFT', skipped_at = NULL, skip_reason = NULL \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run.id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("take back a skipped payroll run"))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: RUN_UNSKIPPED,
            entity_type: "payroll_run",
            entity_id: Some(run.id),
            before: Some(json!({
                "month": run.month, "legal_entity_id": run.legal_entity_id, "status": run.status,
                "skipped_at": run.skipped_at, "reason": run.skip_reason,
            })),
            after: Some(json!({ "status": RunStatus::Draft })),
        },
    )
    .await?;
    let after = load(&mut tx, run.id)
        .await?
        .ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(after)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_month_is_named_by_year_and_month() {
        let start = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
        assert_eq!(month_of(start), "2027-01");
    }
}
