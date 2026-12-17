//! The attendance block of a run page (card T-0149 part 3, spec ux/15 §9): where the run takes attendance
//! from, whether its sheet is confirmed and still the one it used, and what the sheet pays by itself.
//! Reads only: the last calculation and the sheets.

use std::collections::{BTreeSet, HashMap};

use access::Caller;
use attendance::sheet::SheetStatus;
use kernel::{AppError, CivilDate, EmployeeRef, Timestamp};
use serde::Serialize;
use tenancy::settings::SheetAttendanceSource;
use uuid::Uuid;

use crate::attendance_month::{
    PayslipAttendance, SheetKey, Used, chosen, repeats_check, used_by_run,
};
use crate::payslips::{CarryReason, Payslip, payslips_of};
use crate::runs::load;
use crate::{Payroll, RUN_READ};

/// How a run and the attendance of its month stand to each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RunAttendanceState {
    /// The run takes attendance as it is at the calculation, without a confirmed sheet.
    Live,
    /// By company setting attendance does not affect pay.
    None,
    /// A sheet is open: calculating is a trial, sending is refused.
    Open,
    /// The sheet is confirmed and the run is not calculated yet.
    Ready,
    /// The run uses the confirmed sheet.
    Used,
    /// The sheet or the company's choice changed after the calculation: calculate again.
    Changed,
}

/// A sheet of the run's month.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunAttendanceSheet {
    pub legal_entity_id: Uuid,
    pub status: SheetStatus,
    /// Null while it is open.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub version_no: Option<i32>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub confirmed_at: Option<Timestamp>,
    /// Null while it is open, and for a user without an employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub confirmed_by: Option<EmployeeRef>,
    /// Confirmed for a month without any punch: attendance changes no pay.
    pub without_effect: bool,
}

/// Overtime of one person in the last calculation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunAttendanceOvertime {
    pub employee: EmployeeRef,
    /// Accepted on the sheet; paid without an entry.
    pub accepted_minutes: i64,
    /// Entered by hand in this run; paid on top.
    pub entered_minutes: i64,
}

/// A difference of an earlier month in the last calculation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunAttendanceDifference {
    pub employee: EmployeeRef,
    /// `YYYY-MM`: the month of the changed days.
    pub month: String,
    /// Halalas; below zero = taken from the salary.
    pub amount: i64,
    /// Below zero: the date of the employee's written consent to this amount. Not sent without one (T-0229).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub consent_on: Option<CivilDate>,
}

/// A difference against an employee that the last calculation did not take. It stays owed (T-0229).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunWaitingDifference {
    pub employee: EmployeeRef,
    /// `YYYY-MM`: the month of the changed days.
    pub month: String,
    /// Halalas, below zero: what would be taken.
    pub amount: i64,
    /// CONSENT_MISSING (record the date of his written consent with
    /// `/v1/payroll/runs/{run_id}/attendance-differences/consent`) or ART_93_HALF_WAGE_CAP (it does not fit into half of
    /// the wage due this month).
    pub reason: CarryReason,
}

/// The attendance of a payroll run (T-0149).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunAttendance {
    /// What the company chose; for a run that was sent, approved or locked: what it was calculated from.
    pub source: SheetAttendanceSource,
    pub state: RunAttendanceState,
    /// The sheet of the run's legal entity, and those of people who moved to it in the month. Empty unless the
    /// source is CONFIRMED_SHEET.
    pub sheets: Vec<RunAttendanceSheet>,
    /// Overtime from the sheet, by employee code: show it read-only beside the entries, and warn before another
    /// overtime entry of the same person. Empty before the first calculation.
    pub overtime: Vec<RunAttendanceOvertime>,
    /// People the sheet does not count: paid without any effect of attendance.
    pub left_out: Vec<EmployeeRef>,
    /// Differences of earlier months, by employee code.
    pub differences: Vec<RunAttendanceDifference>,
    /// Differences against employees that this run does not take yet, by employee code (T-0229).
    #[serde(default)]
    pub waiting_differences: Vec<RunWaitingDifference>,
    /// The mark of who may be paid twice in the last calculation, for what and how much: sent back as
    /// `accept_repeats` when HR finds this list right. Null when nobody is.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub repeats_check: Option<String>,
}

/// Needs `payroll.run.read`. 404 unknown run.
pub async fn of_run(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
) -> Result<RunAttendance, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_READ).await?;
    let run = load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let used = used_by_run(&mut tx, run_id).await?;
    let open = run.status.is_open();
    let source = match used.sources.first() {
        Some(source) if !open => *source,
        _ => chosen(&mut tx).await?,
    };
    let mut wanted: BTreeSet<SheetKey> = used.sheets.keys().copied().collect();
    wanted.insert((run.legal_entity_id, run.period_start.as_naive()));
    let in_force: HashMap<SheetKey, Uuid> = if open {
        attendance::sheet::versions_in_force(&mut tx, &wanted).await?
    } else {
        // What it used stays what it shows.
        let used = used.sheets.iter();
        used.filter_map(|(sheet, version)| Some((*sheet, (*version)?)))
            .collect()
    };
    let state = state_of(source, &used, &wanted, &in_force);

    let payslips = payslips_of(&mut tx, run_id, None).await?;
    let kept: Vec<(&Payslip, &PayslipAttendance)> = payslips
        .iter()
        .filter_map(|payslip| Some((payslip, payslip.facts.attendance.as_ref()?)))
        .filter(|(_, kept)| {
            kept.left_out
                || kept.overtime_minutes > 0
                || !kept.differences.is_empty()
                || !kept.waiting.is_empty()
        })
        .collect();
    let versions: Vec<Uuid> = in_force.values().copied().collect();
    let confirmations = attendance::sheet::confirmations(&mut tx, &versions).await?;
    let people: Vec<Uuid> = kept
        .iter()
        .map(|(payslip, _)| payslip.employee_id)
        .chain(confirmations.values().map(|version| version.confirmed_by))
        .collect();
    let org = module.attendance.approvals.org.clone();
    let names = org.names(&mut tx, &people).await?;
    tx.commit().await?;

    if source != SheetAttendanceSource::ConfirmedSheet {
        wanted.clear();
    }
    let sheets = wanted.into_iter().map(|sheet| {
        let version = in_force.get(&sheet).and_then(|id| confirmations.get(id));
        RunAttendanceSheet {
            legal_entity_id: sheet.0,
            status: if version.is_some() {
                SheetStatus::Confirmed
            } else {
                SheetStatus::Open
            },
            version_no: version.map(|version| version.number),
            confirmed_at: version.map(|version| Timestamp::from_datetime(version.confirmed_at)),
            confirmed_by: version.and_then(|version| names.get(&version.confirmed_by).cloned()),
            without_effect: version.is_some_and(|version| version.without_effect),
        }
    });
    let mut out = RunAttendance {
        source,
        state,
        sheets: sheets.collect(),
        overtime: Vec::new(),
        left_out: Vec::new(),
        differences: Vec::new(),
        waiting_differences: Vec::new(),
        repeats_check: repeats_check(&payslips)?,
    };
    for (payslip, kept) in kept {
        let employee = names
            .get(&payslip.employee_id)
            .ok_or_else(AppError::internal)?;
        if kept.overtime_minutes > 0 {
            out.overtime.push(RunAttendanceOvertime {
                employee: employee.clone(),
                accepted_minutes: kept.overtime_minutes,
                entered_minutes: payslip.facts.overtime_minutes,
            });
        }
        if kept.left_out {
            out.left_out.push(employee.clone());
        }
        for waiting in &kept.waiting {
            out.waiting_differences.push(RunWaitingDifference {
                employee: employee.clone(),
                month: waiting.difference.month.clone(),
                amount: waiting.difference.amount,
                reason: waiting.reason,
            });
        }
        for difference in &kept.differences {
            out.differences.push(RunAttendanceDifference {
                employee: employee.clone(),
                month: difference.month.clone(),
                amount: difference.amount,
                consent_on: difference.consent_on,
            });
        }
    }
    Ok(out)
}

fn state_of(
    source: SheetAttendanceSource,
    used: &Used,
    wanted: &BTreeSet<SheetKey>,
    in_force: &HashMap<SheetKey, Uuid>,
) -> RunAttendanceState {
    let sheet = source == SheetAttendanceSource::ConfirmedSheet;
    if sheet && wanted.iter().any(|sheet| !in_force.contains_key(sheet)) {
        return RunAttendanceState::Open;
    }
    if !used.only(source) || (sheet && used.moved(in_force)) {
        return RunAttendanceState::Changed;
    }
    match source {
        SheetAttendanceSource::Live => RunAttendanceState::Live,
        SheetAttendanceSource::None => RunAttendanceState::None,
        SheetAttendanceSource::ConfirmedSheet if used.sources.is_empty() => {
            RunAttendanceState::Ready
        }
        SheetAttendanceSource::ConfirmedSheet => RunAttendanceState::Used,
    }
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;

    #[test]
    fn the_state_says_what_to_do_next() {
        use SheetAttendanceSource::{ConfirmedSheet, Live, None as Nothing};
        let key = (Uuid::nil(), NaiveDate::from_ymd_opt(2026, 11, 1).unwrap());
        let version = Uuid::from_u128(1);
        let wanted = BTreeSet::from([key]);
        let used = |source: Option<SheetAttendanceSource>, version: Option<Uuid>| Used {
            sources: source.into_iter().collect(),
            sheets: if source == Some(ConfirmedSheet) {
                HashMap::from([(key, version)])
            } else {
                HashMap::new()
            },
        };
        let open = HashMap::new();
        let confirmed = HashMap::from([(key, version)]);
        let sheet = Some(ConfirmedSheet);
        for (source, used, in_force, expected) in [
            (
                Live,
                used(Some(Live), None),
                &open,
                RunAttendanceState::Live,
            ),
            (Live, used(sheet, None), &open, RunAttendanceState::Changed),
            (Nothing, used(None, None), &open, RunAttendanceState::None),
            (
                ConfirmedSheet,
                used(sheet, None),
                &open,
                RunAttendanceState::Open,
            ),
            (
                ConfirmedSheet,
                used(sheet, Some(version)),
                &open,
                RunAttendanceState::Open,
            ),
            (
                ConfirmedSheet,
                used(None, None),
                &confirmed,
                RunAttendanceState::Ready,
            ),
            (
                ConfirmedSheet,
                used(sheet, None),
                &confirmed,
                RunAttendanceState::Changed,
            ),
            (
                ConfirmedSheet,
                used(Some(Live), None),
                &confirmed,
                RunAttendanceState::Changed,
            ),
            (
                ConfirmedSheet,
                used(sheet, Some(version)),
                &confirmed,
                RunAttendanceState::Used,
            ),
        ] {
            assert_eq!(state_of(source, &used, &wanted, in_force), expected);
        }
    }
}
