//! Trial payroll runs (card T-0244 S9): a run made before a company's first live month, to see what the system
//! calculates. It is calculated and exported (run table, payslip PDFs, run summary PDF) like any open run, but it is
//! never sent for approval, so never approved, locked or paid, and it can always be deleted ([`crate::run_delete`]:
//! it was never sent). Employees never see its payslips: they read payslips of LOCKED runs only
//! ([`crate::payslips::list_own`]), and a trial run is never locked.
//!
//! A trial run is made, and calculated, only while its pay group has no run that was ever locked (LOCKED now, or
//! reopened after a lock). It takes the month like any run (one run per pay group and month): to pay that month
//! for real, HR deletes the trial run and makes the live one.
//!
//! Every rule here holds per pay group (T-0250 S1): a trial run of one group is judged by the runs of that group.
//!
//! The database checks the same again (migration 0104, trigger `payroll_runs_check_trial`): the flag never changes,
//! a trial run never passes CALCULATED, and it is inserted only before the first lock.
//!
//! While it exists it is an open run like any other for the rest of payroll: what its calculation holds for itself
//! (penalties, custody charges, corrections) is free again when it is deleted. Loan installments it only reads: it
//! holds none, so it never stands in the way of a change of the loan (T-0279). So no run of its
//! pay group is locked while a trial run of it exists (q821-2, decided by claude-orch): HR deletes the trial run
//! first, and a forgotten one never keeps an installment or a charge from the live months. The month order of S5
//! ([`crate::month_order`]) never counts a trial run.

use access::Caller;
use audit::{Actor, AuditEvent, RequestMeta};
use chrono::{Datelike, NaiveDate};
use db::TenantTx;
use kernel::AppError;
use serde_json::json;
use uuid::Uuid;

use crate::pay_groups::RunTarget;
use crate::runs::{PayrollRun, PayrollRunInput, RUN_CREATED, load};
use crate::{Payroll, conflict, ensure_setup, field_error, invalid, query_failed};

/// 409 detail code: the legal entity has (or had) a locked run, so it pays for real now.
pub const LIVE_RUN_LOCKED: &str = "LIVE_RUN_LOCKED";
/// 409 detail code: a trial run is never sent for approval.
pub const TRIAL_RUN: &str = "TRIAL_RUN";
/// 409 detail code (field `run`): a trial run of the run's pay group exists; delete it before the lock. Detail
/// `trial_month:<YYYY-MM>` = its status.
pub const TRIAL_RUN_EXISTS: &str = "TRIAL_RUN_EXISTS";

/// No run is locked while a trial run of its pay group exists (T-0250 S1, d852-4): 409 `run` [`TRIAL_RUN_EXISTS`] with the trial
/// month as the detail `trial_month:<YYYY-MM>`. Under the run's row lock, in the lock's transaction.
pub(crate) async fn refuse_lock(tx: &mut TenantTx, run: &PayrollRun) -> Result<(), AppError> {
    let trial: Option<(NaiveDate, String)> = sqlx::query_as(
        "SELECT period_start, status FROM payroll_runs \
         WHERE tenant_id = $1 AND legal_entity_id = $2 AND pay_group_id = $3 AND is_trial \
         ORDER BY period_start LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run.legal_entity_id)
    .bind(run.pay_group_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find a trial run of the legal entity"))?;
    let Some((start, status)) = trial else {
        return Ok(());
    };
    let mut error = conflict(
        "A trial payroll run of this legal entity exists: delete it before the first run is locked.",
        "run",
        TRIAL_RUN_EXISTS,
    );
    error.details.push(field_error(
        format!("trial_month:{:04}-{:02}", start.year(), start.month()),
        &status,
    ));
    Err(error)
}

/// Needs `payroll.run.manage`. 400 unknown legal entity or bad month; 409 `legal_entity_id` [`LIVE_RUN_LOCKED`] when
/// a run of the legal entity was ever locked; 409 `month` DUPLICATE when the legal entity has a run (trial or live)
/// for that month. A DRAFT trial run. Audited (`payroll.run.create` with `is_trial`).
pub async fn create(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &PayrollRunInput,
) -> Result<PayrollRun, AppError> {
    let target = RunTarget::Entity(input.legal_entity_id);
    create_for(module, caller, meta, target, &input.month).await
}

/// [`create`] for the default group of a legal entity or for a chosen pay group (T-0250 S1): "ever locked" and
/// DUPLICATE are about the runs of that group.
pub(crate) async fn create_for(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    target: RunTarget,
    month: &str,
) -> Result<PayrollRun, AppError> {
    let (from, to) =
        attendance::report::parse_month(month).ok_or_else(|| invalid("month", "INVALID_FORMAT"))?;
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    crate::pay_groups::may_open_run(&mut tx, caller, target).await?;
    let (legal_entity_id, group) = crate::pay_groups::resolve(&mut tx, target).await?;
    if ever_locked(&mut tx, group).await? {
        return Err(live_run_locked());
    }
    ensure_setup(&mut tx).await?;
    // As a live run: a placement in a pay group holds the same lock (s852-2).
    crate::month_order::hold_month_order(&mut tx, legal_entity_id).await?;
    // q852-5: decided under the lock, as for a live run.
    crate::pay_groups::refuse_turned_off(&mut tx, group).await?;
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end, created_by_membership_id, \
         is_trial, pay_group_id) VALUES ($1, $2, $3, $4, $5, true, $6) \
         ON CONFLICT (tenant_id, legal_entity_id, pay_group_id, period_start) DO NOTHING RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(legal_entity_id)
    .bind(from)
    .bind(to)
    .bind(caller.principal.membership_id)
    .bind(group)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("insert trial payroll run"))?;
    let Some(id) = id else {
        return Err(conflict(
            "This legal entity already has a payroll run for that month.",
            "month",
            "DUPLICATE",
        ));
    };
    crate::windows::store(&mut tx, id, group, from, true).await?;
    let mut after = json!({ "legal_entity_id": legal_entity_id, "month": month, "is_trial": true });
    if matches!(target, RunTarget::Group(_)) {
        after["pay_group_id"] = json!(group);
    }
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: RUN_CREATED,
            entity_type: "payroll_run",
            entity_id: Some(id),
            before: None,
            after: Some(after),
        },
    )
    .await?;
    let created = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(created)
}

/// The calculation of a trial run is refused once its legal entity had a locked run: 409 `legal_entity_id`
/// [`LIVE_RUN_LOCKED`]. Any other run (and an unknown one: the calculation answers 404) passes.
pub(crate) async fn refuse_calculation(tx: &mut TenantTx, run_id: Uuid) -> Result<(), AppError> {
    let refused: Option<bool> = sqlx::query_scalar(
        "SELECT r.is_trial AND EXISTS (SELECT 1 FROM payroll_runs l WHERE l.tenant_id = r.tenant_id \
           AND l.legal_entity_id = r.legal_entity_id AND l.pay_group_id = r.pay_group_id \
           AND (l.status = 'LOCKED' OR l.reopen_count > 0)) \
         FROM payroll_runs r WHERE r.tenant_id = $1 AND r.id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("check a trial run"))?;
    if refused == Some(true) {
        return Err(live_run_locked());
    }
    Ok(())
}

/// A trial run takes no entries (#829 B1, decided by claude-orch): its entries are stored on the run and go with it
/// when it is deleted, so an addition or deduction typed into it would never be paid. 409 `status` [`TRIAL_RUN`].
/// Called by [`crate::runs::insert_entry`], the one door of every entry write (one entry, bulk, Excel file).
pub(crate) async fn refuse_entries(tx: &mut TenantTx, run_id: Uuid) -> Result<(), AppError> {
    let trial: Option<bool> =
        sqlx::query_scalar("SELECT is_trial FROM payroll_runs WHERE tenant_id = $1 AND id = $2")
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(run_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(query_failed("check a trial run"))?;
    if trial == Some(true) {
        return Err(conflict(
            "A trial payroll run takes no additions, deductions or overtime: they would be lost when it is deleted. \
             Enter them in the live run of the month.",
            "status",
            TRIAL_RUN,
        ));
    }
    Ok(())
}

/// A trial run is never sent for approval: 409 `status` [`TRIAL_RUN`].
pub(crate) fn refuse_sending(run: &PayrollRun) -> Result<(), AppError> {
    if run.is_trial {
        return Err(conflict(
            "A trial payroll run is never sent for approval. Delete it and make the live run of the month.",
            "status",
            TRIAL_RUN,
        ));
    }
    Ok(())
}

/// Was a run of the pay group ever locked (LOCKED now, or reopened after a lock)? (T-0250 S1: per group.)
async fn ever_locked(tx: &mut TenantTx, pay_group_id: Uuid) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_runs WHERE tenant_id = $1 AND pay_group_id = $2 \
           AND (status = 'LOCKED' OR reopen_count > 0))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(pay_group_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check the locked runs of a legal entity"))
}

fn live_run_locked() -> AppError {
    conflict(
        "A trial run is only for a legal entity that has no locked payroll run yet.",
        "legal_entity_id",
        LIVE_RUN_LOCKED,
    )
}

#[cfg(test)]
mod tests {
    use kernel::{CivilDate, ErrorCode, Money, Timestamp};

    use super::*;
    use crate::runs::RunStatus;

    fn run(is_trial: bool) -> PayrollRun {
        let zero = Money::from_halalas(0);
        PayrollRun {
            id: Uuid::nil(),
            legal_entity_id: Uuid::nil(),
            month: "2027-01".to_owned(),
            period_start: CivilDate::from_ymd(2027, 1, 1).unwrap(),
            period_end: CivilDate::from_ymd(2027, 1, 31).unwrap(),
            attendance_window: crate::windows::AttendanceWindow {
                from: CivilDate::from_ymd(2027, 1, 1).unwrap(),
                to: CivilDate::from_ymd(2027, 1, 31).unwrap(),
            },
            status: RunStatus::Calculated,
            skipped_at: None,
            skip_reason: None,
            approval_request_id: None,
            employee_count: 0,
            gross_total: zero,
            deduction_total: zero,
            net_total: zero,
            employer_contribution_total: zero,
            warning_count: 0,
            needs_recalculation: false,
            recalculation: None,
            calculated_at: None,
            reviewed_at: None,
            approved_at: None,
            locked_at: None,
            created_at: Timestamp::from_datetime(chrono::DateTime::UNIX_EPOCH),
            reopen_count: 0,
            reopened_at: None,
            wps_exported_at: None,
            is_trial,
            payment: None,
            previous_month_skipped: None,
            pay_group_id: Uuid::nil(),
            pay_group: None,
            nobody_to_pay: false,
            day_rules: Default::default(),
            pay_date: None,
            payslips_shared_from: None,
            last_entry_file: None,
            attendance_source: None,
            unconfirmed_accepted: None,
        }
    }

    #[test]
    fn only_a_trial_run_is_refused_the_sending() {
        assert!(refuse_sending(&run(false)).is_ok());
        let refused = refuse_sending(&run(true)).unwrap_err();
        assert_eq!(refused.code, ErrorCode::Conflict);
        assert_eq!(refused.details[0].field, "status");
        assert_eq!(refused.details[0].code, TRIAL_RUN);
        assert_eq!(live_run_locked().details[0].code, LIVE_RUN_LOCKED);
    }
}
