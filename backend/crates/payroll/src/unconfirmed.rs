//! A run that is sent while an attendance sheet it reads is not confirmed (T-0288 S2d, migration 0172).
//!
//! - **One yes for the whole run**, given when it is calculated: `accept_unconfirmed` is the mark of exactly these people and sheets
//!   ([`Unconfirmed`]), so the amounts on the screen are the ones that are paid. Sending it repeats the mark. Other people or sheets have
//!   another mark and need another yes; a calculation without it takes the yes back.
//! - **Nothing of attendance** is taken or paid for them: no absence, no lateness, no overtime of the sheet. Overtime entered by hand, leave
//!   and everything else is paid as in every run.
//! - **A sheet confirmed after the yes and before the run is sent** is read: the run is calculated again first.
//! - **A sheet confirmed after the run was sent** changes nothing in it. What it says about them becomes differences against "paid in full"
//!   ([`attendance::sheet`], `unpaid`), which HR settles with a later month. Until then the run and the month keep naming the open sheet.

use std::collections::BTreeSet;

use attendance::sheet::{PaidWithout, SheetKey, SheetOf};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::AppError;
use ring::digest;
use tenancy::settings::SheetAttendanceSource;
use uuid::Uuid;

use crate::attendance_month::{ATTENDANCE_NOT_CONFIRMED, sheet_of_run};
use crate::payslips::{Payslip, payslips_of};
use crate::runs::PayrollRun;
use crate::time_locks::{HOLD_RUNS_OF_SHEET, busy, is_lock_not_available};
use crate::{conflict, field_error, invalid, query_failed};

/// The query field with the mark.
const FIELD: &str = "accept_unconfirmed";
/// The longest mark that is kept.
pub(crate) const MAX_MARK_CHARS: usize = 200;

/// The people of a run who stand on a sheet that is not confirmed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Unconfirmed {
    /// By employee code.
    pub people: Vec<Uuid>,
    /// How many sheets.
    pub sheets: usize,
    /// The mark of these people and sheets; the same after every calculation with the same ones.
    pub check: String,
    /// The overtime of theirs that the sheets show until now and that is not paid.
    pub overtime_minutes: i64,
}

/// Of the last calculation; None = every sheet it read was confirmed, or it reads none.
pub(crate) fn of_payslips(payslips: &[Payslip]) -> Result<Option<Unconfirmed>, AppError> {
    let mut list = BTreeSet::new();
    let mut sheets = BTreeSet::new();
    let (mut people, mut overtime_minutes) = (Vec::new(), 0);
    for payslip in payslips {
        let Some(read) = payslip.facts.attendance.as_ref() else {
            continue;
        };
        if read.source != SheetAttendanceSource::ConfirmedSheet {
            continue;
        }
        let open = read.sheets.iter().filter(|one| one.version_id.is_none());
        let open: BTreeSet<_> = open
            .map(|one| (one.legal_entity_id, one.pay_group_id))
            .collect();
        if open.is_empty() {
            continue;
        }
        people.push(payslip.employee_id);
        overtime_minutes += read.overtime_minutes + read.overtime_waiting_minutes;
        list.extend(open.iter().map(|sheet| (payslip.employee_id, *sheet)));
        sheets.extend(open);
    }
    if people.is_empty() {
        return Ok(None);
    }
    let text = serde_json::to_vec(&list).map_err(|_| AppError::internal())?;
    let hash = digest::digest(&digest::SHA256, &text);
    Ok(Some(Unconfirmed {
        people,
        sheets: sheets.len(),
        check: hash
            .as_ref()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
        overtime_minutes,
    }))
}

pub(crate) async fn of_run(
    tx: &mut TenantTx,
    run: &PayrollRun,
) -> Result<Option<Unconfirmed>, AppError> {
    of_payslips(&payslips_of(tx, run.id, None).await?)
}

/// Keeps the yes of `by` with the run before it is calculated, or takes an earlier one back. [`check`] follows the calculation in the same
/// transaction.
pub(crate) async fn choose(
    tx: &mut TenantTx,
    run: Uuid,
    accepted: Option<&str>,
    by: Uuid,
) -> Result<(), AppError> {
    if accepted.is_some_and(|mark| mark.is_empty() || mark.chars().count() > MAX_MARK_CHARS) {
        return Err(invalid(FIELD, "OUT_OF_RANGE"));
    }
    sqlx::query(
        "UPDATE payroll_runs SET attendance_accepted_check = $3, attendance_accepted_at = CASE WHEN $3::text IS NULL THEN NULL ELSE now() END, \
           attendance_accepted_by_membership_id = CASE WHEN $3::text IS NULL THEN NULL ELSE $4::uuid END, \
           attendance_accepted_people = CASE WHEN $3::text IS NULL THEN NULL ELSE 1 END \
         WHERE tenant_id = $1 AND id = $2 AND status IN ('DRAFT', 'CALCULATED') \
           AND ($3::text IS NOT NULL OR attendance_accepted_check IS NOT NULL)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run)
    .bind(accepted)
    .bind(by)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("keep whom a run pays without attendance"))?;
    Ok(())
}

/// 409 [`FIELD`] CHANGED when the yes is about other people or sheets than the ones just calculated.
pub(crate) async fn check(
    tx: &mut TenantTx,
    run: &PayrollRun,
    accepted: Option<&str>,
) -> Result<Option<Unconfirmed>, AppError> {
    let Some(accepted) = accepted else {
        return Ok(None);
    };
    let found = of_run(tx, run).await?;
    let Some(found) = found.as_ref().filter(|found| found.check == accepted) else {
        return Err(changed(run, found.as_ref()));
    };
    let people = i32::try_from(found.people.len()).unwrap_or(i32::MAX);
    sqlx::query(
        "UPDATE payroll_runs SET attendance_accepted_people = $3 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run.id)
    .bind(people)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("count whom a run pays without attendance"))?;
    Ok(Some(found.clone()))
}

/// Before a run with an open sheet is sent: it was calculated with the yes, and whoever sends it repeats it for the same people; else the 409.
pub(crate) async fn allowed(
    tx: &mut TenantTx,
    run: &PayrollRun,
    accepted: Option<&str>,
) -> Result<Unconfirmed, AppError> {
    let found = of_run(tx, run).await?;
    match (found, accepted, run.unconfirmed_accepted.as_deref()) {
        (Some(found), Some(mark), Some(kept)) if mark == kept && found.check == kept => Ok(found),
        (found, Some(mark), _) if found.as_ref().is_none_or(|found| found.check != mark) => {
            Err(changed(run, found.as_ref()))
        }
        (found, _, _) => Err(refused(run, found.as_ref())),
    }
}

fn refused(run: &PayrollRun, found: Option<&Unconfirmed>) -> AppError {
    let error = conflict(
        "The attendance sheet of this month is not confirmed. Confirm it, calculate the run again, then send it; or calculate and send it without the attendance of these people.",
        "run",
        ATTENDANCE_NOT_CONFIRMED,
    );
    named(error, run, found)
}

fn changed(run: &PayrollRun, found: Option<&Unconfirmed>) -> AppError {
    let error = conflict(
        "Whose attendance is not confirmed changed since you looked. Look at the list again.",
        FIELD,
        "CHANGED",
    );
    named(error, run, found)
}

/// With how many people it is about, their mark, and the days when they are not those of the month.
fn named(mut error: AppError, run: &PayrollRun, found: Option<&Unconfirmed>) -> AppError {
    let mut add = |field: String| {
        let detail = field_error(field, ATTENDANCE_NOT_CONFIRMED);
        error.details.push(detail);
    };
    if sheet_of_run(run).of.group.is_some() {
        let (from, to) = run.attendance_window.days();
        add(format!("days:{from}/{to}"));
    }
    if let Some(found) = found {
        add(format!("unconfirmed_people:{}", found.people.len()));
        add(format!("unconfirmed_check:{}", found.check));
    }
    error
}

/// Who said yes for `run`, when, for how many people, and with which mark.
pub(crate) type Accepted = (DateTime<Utc>, Uuid, i32, String);

pub(crate) async fn accepted_of(
    tx: &mut TenantTx,
    run: Uuid,
) -> Result<Option<Accepted>, AppError> {
    sqlx::query_as(
        "SELECT attendance_accepted_at, attendance_accepted_by_membership_id, attendance_accepted_people, attendance_accepted_check \
         FROM payroll_runs WHERE tenant_id = $1 AND id = $2 AND attendance_accepted_at IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read whom a run pays without attendance"))
}

/// The sheets without a version that the payslips of a run name.
pub(crate) fn open_sheets(used: &crate::attendance_month::Used) -> BTreeSet<SheetKey> {
    let open = used.sheets.iter().filter(|(_, version)| version.is_none());
    open.map(|(sheet, _)| *sheet).collect()
}

/// [`attendance::PayrollLocks::paid_without`].
pub(crate) async fn paid_without(
    tx: &mut TenantTx,
    of: SheetOf,
    month: NaiveDate,
) -> Result<PaidWithout, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    // Held first: a run that is being sent is either sent now or finds the sheet confirmed.
    let held: Vec<String> = sqlx::query_scalar(HOLD_RUNS_OF_SHEET)
        .bind(tenant)
        .bind(of.entity)
        .bind(month)
        .bind(of.group)
        .fetch_all(&mut **tx)
        .await
        .map_err(|error| {
            if is_lock_not_available(&error) {
                busy()
            } else {
                query_failed("hold the payroll runs of a sheet")(error)
            }
        })?;
    let sent = held
        .iter()
        .filter(|status| ["REVIEWED", "APPROVED", "LOCKED"].contains(&status.as_str()));
    if sent.count() == 0 {
        return Ok(PaidWithout {
            people: Vec::new(),
            nothing_taken: true,
        });
    }
    // Everybody a sent run of the month paid who stands on this sheet: with the version he was paid from, or none.
    let rows: Vec<(Uuid, bool)> = sqlx::query_as(
        "SELECT p.employee_id, used.sheet->>'version_id' IS NULL AND r.attendance_accepted_at IS NOT NULL \
         FROM payroll_runs r JOIN payroll_payslips p ON p.tenant_id = r.tenant_id AND p.run_id = r.id \
         CROSS JOIN LATERAL jsonb_array_elements(p.facts->'attendance'->'sheets') AS used(sheet) \
         WHERE r.tenant_id = $1 AND r.period_start = $3 AND NOT r.is_trial AND r.status IN ('REVIEWED', 'APPROVED', 'LOCKED') \
           AND (used.sheet->>'legal_entity_id')::uuid = $2 \
           AND (used.sheet->>'pay_group_id')::uuid IS NOT DISTINCT FROM $4 \
         ORDER BY p.employee_id",
    )
    .bind(tenant)
    .bind(of.entity)
    .bind(month)
    .bind(of.group)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read who was paid without a sheet"))?;
    let people: Vec<Uuid> = rows
        .iter()
        .filter(|(_, without)| *without)
        .map(|(employee, _)| *employee)
        .collect();
    Ok(PaidWithout {
        nothing_taken: !rows.is_empty() && people.len() == rows.len(),
        people,
    })
}
