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

use std::collections::{BTreeSet, HashMap, HashSet};

use attendance::sheet::{AnsweredDay, LeaveTaken, PaidPerson, PaidWithout, SheetKey, SheetOf};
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
use crate::{Payroll, conflict, field_error, invalid, query_failed};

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

/// Whom a run that is sent pays without attendance, for the approver: those of open sheets (`open`), and those of a sheet that was confirmed
/// after an earlier sending of the same run, whose days are differences all the same (q1106-3). People, sheets, and the overtime that is
/// not paid: what the open sheets show until now and what the others accepted.
pub(crate) async fn told_to_approver(
    tx: &mut TenantTx,
    payslips: &[Payslip],
    open: Option<&Unconfirmed>,
) -> Result<Option<(usize, usize, i64)>, AppError> {
    let used: Vec<(Uuid, Uuid)> = payslips
        .iter()
        .filter_map(|payslip| Some((payslip.employee_id, payslip.facts.attendance.as_ref()?)))
        .flat_map(|(employee, read)| {
            let versions = read.sheets.iter().filter_map(|sheet| sheet.version_id);
            versions.map(move |version| (version, employee))
        })
        .collect();
    let versions: BTreeSet<Uuid> = used.iter().map(|(version, _)| *version).collect();
    let versions: Vec<Uuid> = versions.into_iter().collect();
    let beside = attendance::sheet::paid_without_of(tx, &versions).await?;
    let later: Vec<_> = used.iter().filter(|one| beside.contains_key(one)).collect();
    let later_sheets: BTreeSet<Uuid> = later.iter().map(|(version, _)| *version).collect();
    let mut people: BTreeSet<Uuid> = later.iter().map(|(_, employee)| *employee).collect();
    people.extend(open.into_iter().flat_map(|open| &open.people));
    let sheets = later_sheets.len() + open.map_or(0, |open| open.sheets);
    let accepted: i64 = later.iter().filter_map(|one| beside.get(one)).sum();
    let overtime = accepted + open.map_or(0, |open| open.overtime_minutes);
    Ok((!people.is_empty()).then_some((people.len(), sheets, overtime)))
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

/// The runs of the month `$3` whose payslips name the sheet of the legal entity `$2` and the pay group `$4`, held until the transaction ends.
/// Somebody who changed his legal entity inside the month is paid by the run of the new one and stands on a sheet of each (q1106-2).
const HOLD_RUNS_NAMING_SHEET: &str = "SELECT r.status FROM payroll_runs r \
     WHERE r.tenant_id = $1 AND r.period_start = $3 AND NOT r.is_trial AND EXISTS ( \
         SELECT 1 FROM payroll_payslips p CROSS JOIN LATERAL jsonb_array_elements(p.facts->'attendance'->'sheets') AS used(sheet) \
         WHERE p.tenant_id = r.tenant_id AND p.run_id = r.id AND (used.sheet->>'legal_entity_id')::uuid = $2 \
           AND (used.sheet->>'pay_group_id')::uuid IS NOT DISTINCT FROM $4) \
     ORDER BY r.id FOR SHARE OF r NOWAIT";

/// Everybody a sent run of the month paid who stands on this sheet: was it without a version, with the yes for it, and when that run was
/// locked.
const PAID_ON_SHEET: &str = "SELECT p.employee_id, used.sheet->>'version_id' IS NULL AND r.attendance_accepted_at IS NOT NULL, \
            CASE WHEN r.status = 'LOCKED' THEN r.locked_at END \
     FROM payroll_runs r JOIN payroll_payslips p ON p.tenant_id = r.tenant_id AND p.run_id = r.id \
     CROSS JOIN LATERAL jsonb_array_elements(p.facts->'attendance'->'sheets') AS used(sheet) \
     WHERE r.tenant_id = $1 AND r.period_start = $3 AND NOT r.is_trial AND r.status IN ('REVIEWED', 'APPROVED', 'LOCKED') \
       AND (used.sheet->>'legal_entity_id')::uuid = $2 \
       AND (used.sheet->>'pay_group_id')::uuid IS NOT DISTINCT FROM $4 \
     ORDER BY p.employee_id";

/// Holds every run of the month that reads the sheet `of`, or whose payslips name it, until the transaction ends: their status. 409
/// PAYROLL_BUSY while one is being processed.
async fn hold(tx: &mut TenantTx, of: SheetOf, month: NaiveDate) -> Result<Vec<String>, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let failed = |error: sqlx::Error| {
        if is_lock_not_available(&error) {
            busy()
        } else {
            query_failed("hold the payroll runs of a sheet")(error)
        }
    };
    let mut held: Vec<String> = sqlx::query_scalar(HOLD_RUNS_OF_SHEET)
        .bind(tenant)
        .bind(of.entity)
        .bind(month)
        .bind(of.group)
        .fetch_all(&mut **tx)
        .await
        .map_err(failed)?;
    let naming: Vec<String> = sqlx::query_scalar(HOLD_RUNS_NAMING_SHEET)
        .bind(tenant)
        .bind(of.entity)
        .bind(month)
        .bind(of.group)
        .fetch_all(&mut **tx)
        .await
        .map_err(failed)?;
    held.extend(naming);
    Ok(held)
}

/// (employee, opened again, when unpaid leave was taken, when reduced sick leave was, one of them is later than this transaction) of the
/// payslip `p` of the run `r`, for [`LeaveTaken`]. A correction took the leave of a line when its days are not those it found: only one from
/// the data of today can do that, and not for a line it keeps as it was paid (q1137-6).
macro_rules! leave_taken_of {
    () => {
        "SELECT p.employee_id, r.reopen_count > 0, taken.unpaid, taken.reduced, COALESCE(taken.latest > now(), false) \
         FROM payroll_runs r JOIN payroll_payslips p ON p.tenant_id = r.tenant_id AND p.run_id = r.id \
         CROSS JOIN LATERAL (SELECT COALESCE(array_agg(one.moment ORDER BY one.moment) FILTER (WHERE one.unpaid), '{}') AS unpaid, \
                                    COALESCE(array_agg(one.moment ORDER BY one.moment) FILTER (WHERE one.reduced), '{}') AS reduced, \
                                    max(one.moment) AS latest FROM ( \
           SELECT r.locked_at AS moment, true AS unpaid, true AS reduced WHERE r.status = 'LOCKED' AND r.locked_at IS NOT NULL \
           UNION ALL \
           SELECT c.created_at, wrong.unpaid IS DISTINCT FROM fixed.unpaid, wrong.reduced IS DISTINCT FROM fixed.reduced \
           FROM payroll_payslip_corrections c \
           CROSS JOIN LATERAL (SELECT "
    };
}
macro_rules! leave_days_of {
    () => {
        "string_agg(concat_ws('/', line->>'quantity', line->>'quantity_x100', line->>'rate_bp'), ',' ORDER BY line->>'rate_bp', line->>'quantity') \
           FILTER (WHERE line->>'code' = 'UNPAID_LEAVE') AS unpaid, \
         string_agg(concat_ws('/', line->>'quantity', line->>'quantity_x100', line->>'rate_bp'), ',' ORDER BY line->>'rate_bp', line->>'quantity') \
           FILTER (WHERE line->>'code' = 'SICK_LEAVE_REDUCED') AS reduced "
    };
}
macro_rules! leave_taken {
    () => {
        concat!(
            leave_taken_of!(),
            leave_days_of!(),
            "FROM jsonb_array_elements(c.wrong_lines) AS line) AS wrong CROSS JOIN LATERAL (SELECT ",
            leave_days_of!(),
            "FROM jsonb_array_elements(c.right_lines) AS line) AS fixed \
               WHERE r.status = 'LOCKED' AND c.tenant_id = p.tenant_id AND c.run_id = p.run_id AND c.employee_id = p.employee_id \
                 AND c.cancel_reason IS DISTINCT FROM 'MISTAKE' \
                 AND (wrong.unpaid, wrong.reduced) IS DISTINCT FROM (fixed.unpaid, fixed.reduced)) AS one) AS taken \
             WHERE r.tenant_id = $1 AND NOT r.is_trial AND (r.status = 'LOCKED' OR r.reopen_count > 0) "
        )
    };
}

type TakenRow = (Uuid, bool, Vec<DateTime<Utc>>, Vec<DateTime<Utc>>, bool);

/// Those of the month that paid each of `$5`: a run that reads the sheet, or whose payslip of him names it.
const TAKEN_ON_SHEET: &str = concat!(
    leave_taken!(),
    "AND r.period_start = $3 AND p.employee_id = ANY($5) \
       AND ((r.legal_entity_id = $2 AND CASE WHEN $4::uuid IS NULL THEN r.window_to IS NULL ELSE r.pay_group_id = $4 END) \
            OR EXISTS (SELECT 1 FROM jsonb_array_elements(p.facts->'attendance'->'sheets') AS used(sheet) \
                       WHERE (used.sheet->>'legal_entity_id')::uuid = $2 \
                         AND (used.sheet->>'pay_group_id')::uuid IS NOT DISTINCT FROM $4)) \
     ORDER BY r.created_at, r.id"
);

const TAKEN_IN_RUN: &str = concat!(leave_taken!(), "AND r.id = $2 AND p.employee_id = ANY($3)");

/// The same of the payslips of one run.
pub(crate) async fn leave_taken_in(
    tx: &mut TenantTx,
    run: Uuid,
    employees: &[Uuid],
) -> Result<HashMap<Uuid, LeaveTaken>, AppError> {
    let rows: Vec<TakenRow> = sqlx::query_as(TAKEN_IN_RUN)
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(run)
        .bind(employees)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("read when a run took the leave"))?;
    by_person(tx, rows).await
}

async fn by_person(
    tx: &mut TenantTx,
    rows: Vec<TakenRow>,
) -> Result<HashMap<Uuid, LeaveTaken>, AppError> {
    let mut found: HashMap<Uuid, LeaveTaken> = HashMap::new();
    if rows.is_empty() {
        return Ok(found);
    }
    let unpaid_types = leave::payroll::unpaid_type_codes(tx).await?;
    for (employee, reopened, unpaid, reduced, _) in rows {
        let his = found.entry(employee).or_default();
        his.reopened |= reopened;
        for (all, more) in [(&mut his.unpaid, unpaid), (&mut his.reduced, reduced)] {
            all.extend(more);
            all.sort_unstable();
        }
        his.unpaid_types.clone_from(&unpaid_types);
    }
    Ok(found)
}

/// The leave that was taken for a day before its difference. `taken`: of its payslip; None = its run was never locked.
pub(crate) async fn leave_before(
    tx: &mut TenantTx,
    day: &AnsweredDay,
    taken: Option<&LeaveTaken>,
) -> Result<Option<String>, AppError> {
    if day.before.is_some() || day.measured || taken.is_some_and(|taken| taken.reopened) {
        return Ok(day.leave_before().map(str::to_owned));
    }
    let at = taken.and_then(|taken| taken.before(day.opened_at, day.leave_after()));
    let on = (day.date, day.date);
    let leaves = leave::payroll::leave_counted(tx, day.employee, on, at).await?;
    let taken = day.after.leave_alone(day.date, &leaves);
    Ok(taken.and_then(|taken| taken.leave_type_code))
}

/// [`attendance::PayrollLocks::leave_taken`].
pub(crate) async fn leave_taken(
    tx: &mut TenantTx,
    (of, month): (SheetOf, NaiveDate),
    employees: &[Uuid],
    held: bool,
) -> Result<HashMap<Uuid, LeaveTaken>, AppError> {
    if held {
        hold(tx, of, month).await?;
    }
    let rows: Vec<TakenRow> = sqlx::query_as(TAKEN_ON_SHEET)
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(of.entity)
        .bind(month)
        .bind(of.group)
        .bind(employees)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("read when the runs of a sheet were locked"))?;
    // Corrected between the start of this transaction and the lock above: a leave it decides looks older than the correction, which did
    // not see it. The caller tries again.
    if held && rows.iter().any(|(_, _, _, _, later)| *later) {
        return Err(busy());
    }
    by_person(tx, rows).await
}

/// [`attendance::PayrollLocks::paid_without`].
pub(crate) async fn paid_without(
    tx: &mut TenantTx,
    of: SheetOf,
    month: NaiveDate,
) -> Result<PaidWithout, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    // Held first: a run that is being sent is either sent now or finds the sheet confirmed.
    let held = hold(tx, of, month).await?;
    let sent = held
        .iter()
        .any(|status| ["REVIEWED", "APPROVED", "LOCKED"].contains(&status.as_str()));
    let rows: Vec<(Uuid, bool, Option<DateTime<Utc>>)> = sqlx::query_as(PAID_ON_SHEET)
        .bind(tenant)
        .bind(of.entity)
        .bind(month)
        .bind(of.group)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("read who was paid without a sheet"))?;
    let people: Vec<PaidPerson> = rows
        .iter()
        .filter(|(_, without, _)| *without)
        .map(|&(employee, _, locked_at)| PaidPerson {
            employee,
            locked_at,
        })
        .collect();
    Ok(PaidWithout {
        nothing_taken: !sent || (!rows.is_empty() && people.len() == rows.len()),
        people,
    })
}

/// `run` was locked just now: what a sheet that took force since it was sent says is measured against the leave the run really counted.
/// A run that was opened again counted for a day with a difference what that difference is measured against, so nothing is measured again.
pub(crate) async fn locked(
    module: &Payroll,
    tx: &mut TenantTx,
    run: &PayrollRun,
) -> Result<(), AppError> {
    if run.reopen_count > 0 {
        return Ok(());
    }
    let people: Vec<Uuid> = sqlx::query_scalar(
        "SELECT employee_id FROM payroll_payslips WHERE tenant_id = $1 AND run_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run.id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read whom a locked run paid"))?;
    let calendar = module.attendance.calendar.as_ref();
    let month = run.period_start.as_naive();
    attendance::sheet::run_locked(calendar, tx, month, &people).await
}

/// A month of somebody that was paid without a sheet of his.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaidWithoutSheet {
    /// The first day of the month of the run.
    pub month: NaiveDate,
    pub run_id: Uuid,
    pub sheet: SheetOf,
    /// The days the run counted of him, up to the last day that was asked for. Who changed his legal entity inside the month stands on two
    /// sheets, and both have all of them here.
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// When the sheet in force was confirmed; None = it is open or its approval chain has not decided.
    pub confirmed_at: Option<DateTime<Utc>>,
}

/// The sheets `employee` was paid without by a run that was sent, of the days up to `last_day`, the oldest month first: those that are not
/// confirmed, and those confirmed since while a difference of his on them is not settled by a locked run. For his final settlement: he may
/// never be in a run again. It reads only. No permission check: the caller checks its own.
pub async fn paid_without_sheet(
    tx: &mut TenantTx,
    employee: Uuid,
    last_day: NaiveDate,
) -> Result<Vec<PaidWithoutSheet>, AppError> {
    type Row = (
        NaiveDate,
        Uuid,
        Uuid,
        Option<Uuid>,
        NaiveDate,
        NaiveDate,
        Option<Uuid>,
        Option<DateTime<Utc>>,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT r.period_start, r.id, used.entity, used.pay_group, \
                COALESCE((p.facts->'attendance'->'window'->>'from')::date, r.window_from, r.period_start), \
                LEAST(COALESCE((p.facts->'attendance'->'window'->>'to')::date, r.window_to, r.period_end), $3), v.id, v.confirmed_at \
         FROM payroll_runs r JOIN payroll_payslips p ON p.tenant_id = r.tenant_id AND p.run_id = r.id \
         CROSS JOIN LATERAL (SELECT (sheet->>'legal_entity_id')::uuid AS entity, (sheet->>'pay_group_id')::uuid AS pay_group, \
                                    (sheet->>'version_id')::uuid AS version \
                             FROM jsonb_array_elements(p.facts->'attendance'->'sheets') AS named(sheet)) AS used \
         LEFT JOIN time_sheets s ON s.tenant_id = r.tenant_id AND s.legal_entity_id = used.entity AND s.month = r.period_start \
           AND s.pay_group_id IS NOT DISTINCT FROM used.pay_group \
         LEFT JOIN time_sheet_versions v ON v.tenant_id = s.tenant_id AND v.id = s.current_version_id AND NOT s.review_pending \
         WHERE r.tenant_id = $1 AND p.employee_id = $2 AND NOT r.is_trial AND r.status IN ('REVIEWED', 'APPROVED', 'LOCKED') \
           AND ((used.version IS NULL AND r.attendance_accepted_at IS NOT NULL) \
                OR EXISTS (SELECT 1 FROM time_sheet_unpaid_people u WHERE u.tenant_id = r.tenant_id AND u.version_id = used.version \
                             AND u.employee_id = p.employee_id)) \
         ORDER BY r.period_start, r.created_at, used.entity, used.pay_group NULLS FIRST",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(last_day)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read which sheets somebody was paid without"))?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let settled = settled_by_locked(tx, employee).await?;
    let waits: HashSet<Uuid> = attendance::sheet::open_days(tx, None)
        .await?
        .into_iter()
        .filter(|day| day.employee == employee && !settled.contains(&day.id))
        .map(|day| day.version)
        .collect();
    Ok(rows
        .into_iter()
        .filter(|(_, _, _, _, from, to, version, _)| {
            from <= to && version.is_none_or(|version| waits.contains(&version))
        })
        .map(
            |(month, run_id, entity, group, from, to, _, confirmed_at)| PaidWithoutSheet {
                month,
                run_id,
                sheet: SheetOf { entity, group },
                from,
                to,
                confirmed_at,
            },
        )
        .collect())
}

/// The differences of `employee` that a locked run paid or took.
async fn settled_by_locked(tx: &mut TenantTx, employee: Uuid) -> Result<HashSet<Uuid>, AppError> {
    let held = crate::attendance_difference::holders(tx, &[employee]).await?;
    let runs: Vec<Uuid> = held.values().copied().collect();
    let locked: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM payroll_runs WHERE tenant_id = $1 AND id = ANY($2) AND status = 'LOCKED'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&runs)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read which runs of differences are locked"))?;
    Ok(held
        .into_iter()
        .filter(|(_, run)| locked.contains(run))
        .map(|(difference, _)| difference)
        .collect())
}
