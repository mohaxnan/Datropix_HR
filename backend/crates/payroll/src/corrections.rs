//! The correction of one locked payslip (card T-0203, slice 1; the spec is in the card). The payslip and its
//! run never change. A correction stands beside them: the lines that were paid, the right lines, the
//! difference and the reason.
//!
//! **How "right" is found** ([`right_lines`]): the month calculated again with today's data (the default) or
//! the paid lines, then the values HR types. Loans, penalties and differences of other months are never
//! calculated again.
//!
//! **One day is settled once (T-0149):** attendance is read as the corrected payslip read it ([`Basis::of`]). A
//! payslip that used the confirmed sheet is calculated again from that sheet, so a day that changed after the
//! confirmation is no part of the correction: it is a difference of the sheet, and that one wins. For the same
//! reason HR does not type absence, unpaid leave, overtime or late minutes of such a payslip (USE_SHEET). A
//! payslip that read attendance live has no such difference (it would not be paid), so the correction takes it.
//!
//! **How the difference is settled:** a run of a later month takes it as a line of its payslip that carries
//! the correction's id ([`owed_for_run`], [`allocate`]). What is still owed is the difference less those lines
//! on the payslips of the other runs: there is no counter that could disagree with them. A run locks the
//! correction's row before it reads them, so two runs never take the same money.
//!
//! Lock order: the corrected run, the open later runs by id, the correction. A calculation holds its own
//! run and then the correction.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, EmployeeRef, ErrorCode, FieldError, Money, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use sqlx::types::Json;
use uuid::Uuid;

use crate::attendance_difference::{NotPriced, at_new_pay, days_off_by_hand};
use crate::attendance_month::{AttendanceRates, Basis, RaisedRates};
use crate::calc::{
    self, CORRECTION_ADDED, CORRECTION_DEDUCTED, CorrectedPayslip, DayPrice, EARLY_LEAVE,
    EmployeeMonth, LineKind, LineUnit, PayLine, SHORT_HOURS, SICK_LEAVE_REDUCED, WORK_DAYS_ADDED,
    WORK_DAYS_DEDUCTED, calculate,
};
use crate::correction_pdf;
use crate::entry_names::{is_remembered, is_reserved_code, listed};
use crate::entry_ways::OutsideRunAmount;
use crate::gosi::{GosiReduction, GosiRegime};
use crate::item_base::{
    ABSENCE, BASE_ITEMS, ItemBase, LATE, MISSING_PUNCH, UNPAID_LEAVE, days_at_their_base,
};

use crate::payslip_pdf::{PayslipLanguage, PayslipPdf, month_name, name_then};
use crate::payslips::{
    CarriedLine, CarryReason, PRINTED_WORDS, PayComponentName, Payslip, free_names_of_lines,
    payslips_of,
};
use crate::runs::{
    self, EntryKind, PayrollRun, RunStatus, entries_of, free_names_of, lock_later_open,
    lock_status, mark_stale, months_of, name_lines,
};
use crate::salary_preview::OutsideRunDifference;
use crate::work_days::Employment;
use crate::{
    Payroll, RUN_EDIT_AMOUNTS, RUN_MANAGE, RUN_READ, conflict, field_error, invalid, is_code,
    query_failed,
};

pub const CORRECTION_CREATED: Action = Action::new("payroll.payslip_correction.create");
pub const CORRECTION_CANCELLED: Action = Action::new("payroll.payslip_correction.cancel");
pub const CORRECTION_DOWNLOADED: Action = Action::new("payroll.payslip_correction.download");

const MAX_LINES: usize = 50;
const MAX_AMOUNT: i64 = 100_000_000_000;
const MAX_CORRECTIONS: i32 = 100;

macro_rules! correction_columns {
    () => {
        "c.id, c.run_id, c.employee_id, c.seq, c.wrong_lines, c.right_lines, c.by_hand, c.monthly_wage, \
         c.net_difference, c.reason, c.consent_on, c.created_by_membership_id, c.created_at, c.cancelled_at, \
         c.cancel_reason, c.contract_pay_change_id, c.insurable_wage_before, c.insurable_wage_now, \
         c.outside_run_minutes, c.outside_run_before, c.outside_run_now, \
         c.insurance_fact_changed, c.gosi_regime, c.gosi_reduction, \
         r.period_start \
         FROM payroll_payslip_corrections c \
         JOIN payroll_runs r ON r.tenant_id = c.tenant_id AND r.id = c.run_id "
    };
}

// --- what comes in --------------------------------------------------------------------------------

/// Where the right values start from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PayslipCorrectionStart {
    /// The month calculated again with today's data: contract, leave, punches, rates, the entries of the run.
    #[default]
    Data,
    /// What was paid (or the right values of the correction before).
    Paid,
}

/// The right value of one line; exactly one of `days`, `minutes`, `amount`. 0 = the line should not be there.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayslipCorrectedLine {
    /// `days`: ABSENCE, UNPAID_LEAVE, WORK_DAYS_ADDED, WORK_DAYS_DEDUCTED. `minutes`: OVERTIME. `amount`: LATE, an
    /// entry on the payslip, or a listed entry type. ABSENCE, UNPAID_LEAVE, OVERTIME and LATE only when the payslip
    /// did not use a confirmed attendance sheet.
    pub code: String,
    /// Whole days, 0–31.
    pub days: Option<i32>,
    /// 0–20000. Only with `start_from` DATA.
    pub minutes: Option<i32>,
    /// Halalas, 0–100000000000.
    pub amount: Option<Money>,
}

/// How the right values are found.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayslipCorrectionDraft {
    /// Default DATA.
    pub start_from: Option<PayslipCorrectionStart>,
    /// Codes of lines the new calculation must leave as they were paid. At most 50.
    pub keep: Option<Vec<String>>,
    /// The lines HR types, each code once. At most 50.
    pub lines: Option<Vec<PayslipCorrectedLine>>,
}

/// A new correction.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayslipCorrectionInput {
    /// The draft of the preview.
    pub draft: PayslipCorrectionDraft,
    /// `check` of the preview: what is saved is what was shown.
    pub check: String,
    /// 10–500 characters. Printed on the paper.
    pub reason: String,
    /// The date of the employee's written consent. Required when the difference is against him, else not allowed.
    pub consent_on: Option<CivilDate>,
}

/// Why a correction is closed without a run (T-0203).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PayslipCorrectionCancelReason {
    /// It should not have been made: it never counted.
    Mistake,
    /// It is right, and HR entered what was still owed in the final settlement of an employee who left. No run
    /// pays or takes it any more, also when he is in a later run again.
    FinalSettlement,
}

impl PayslipCorrectionCancelReason {
    const fn db_value(self) -> &'static str {
        match self {
            PayslipCorrectionCancelReason::Mistake => "MISTAKE",
            PayslipCorrectionCancelReason::FinalSettlement => "FINAL_SETTLEMENT",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        match value {
            "MISTAKE" => Some(PayslipCorrectionCancelReason::Mistake),
            "FINAL_SETTLEMENT" => Some(PayslipCorrectionCancelReason::FinalSettlement),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayslipCorrectionCancelInput {
    pub reason: PayslipCorrectionCancelReason,
}

// --- what goes out --------------------------------------------------------------------------------

/// One line code: paid, right, difference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayslipCorrectionLine {
    pub code: String,
    pub kind: LineKind,
    /// The printed name.
    pub name_ar: String,
    pub name_en: String,
    /// ≥ 0, as on the payslip; 0 = no such line.
    pub wrong_amount: Money,
    pub right_amount: Money,
    /// What it means for the employee: > 0 in his favour. For kind EMPLOYER: the company pays more.
    pub difference: Money,
    /// Days or minutes of the line, when it is counted.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub wrong_quantity: Option<i64>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub right_quantity: Option<i64>,
    /// The days of `wrong_quantity` in hundredths when they are not whole (50 = half a day); `wrong_quantity` is then rounded down,
    /// as on a payslip line (q1066-4). Not sent for whole days and for minutes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wrong_quantity_x100: Option<i64>,
    /// The same of `right_quantity`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right_quantity_x100: Option<i64>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub unit: Option<LineUnit>,
}

impl PayslipCorrectionLine {
    /// The two sides pay another amount, or count another number of days or minutes.
    pub(crate) fn changed(&self) -> bool {
        self.wrong_amount != self.right_amount
            || self.wrong_quantity != self.right_quantity
            || self.wrong_quantity_x100 != self.right_quantity_x100
    }
}

/// What was paid, what is right, the difference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayslipCorrectionFigures {
    /// Every line of both sides, also the unchanged ones.
    pub lines: Vec<PayslipCorrectionLine>,
    pub wrong_gross: Money,
    pub right_gross: Money,
    pub wrong_deductions: Money,
    pub right_deductions: Money,
    pub wrong_net: Money,
    pub right_net: Money,
    /// `right_net` − `wrong_net`: > 0 is owed to the employee, < 0 is taken back from him.
    pub net_difference: Money,
    /// The employer's social insurance share, right − wrong. HR reports it; it is in no run's totals.
    pub employer_difference: Money,
}

/// Who settles a difference that is still owed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PayslipCorrectionWaitsFor {
    /// The next calculation of an open run of a later month that covers him.
    NextRun,
    /// He left and no later run covers him: HR enters it in his final settlement and then closes the correction
    /// with FINAL_SETTLEMENT. Until it is closed, a later run that covers him again pays or takes it.
    FinalSettlement,
}

/// What the correction would be. Nothing is stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayslipCorrectionPreview {
    /// Send it back with the correction.
    pub check: String,
    /// False: paid and right are the same, there is nothing to save.
    pub changed: bool,
    /// The difference is against the employee: `consent_on` is required.
    pub consent_required: bool,
    /// Null when no money is owed.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub waits_for: Option<PayslipCorrectionWaitsFor>,
    /// How the payslip took attendance, and what is settled through the sheet instead.
    pub attendance: PayslipCorrectionAttendance,
    /// Late minutes counted today differ from those of the payslip. They are not priced here: type the right
    /// amount of LATE when it matters.
    pub late_minutes_changed: bool,
    /// The overtime of the payslip that is paid by hand (T-0280), with its hours. No correction changes it: the hours typed for
    /// OVERTIME are only those paid with the salary. Not sent when there is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overtime_by_hand: Option<OutsideRunAmount>,
    /// With `start_from` DATA: by the data of today the hours or the amount of `overtime_by_hand` are others. The correction does not
    /// settle it. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub overtime_by_hand_changed: bool,
    /// With `start_from` DATA: the social insurance shares differ from those that stand, and a fact about his insurance in that month
    /// is another one than they were calculated with, on the payslip or its last correction (registered or not, his case, his law, his nationality), not only the wage (T-0291). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub insurance_fact_changed: bool,
    pub figures: PayslipCorrectionFigures,
}

/// Attendance in a correction (T-0149).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayslipCorrectionAttendance {
    /// The payslip used a confirmed sheet, or was paid without it: a day with a difference of that sheet is settled there and is not part
    /// of the correction, whatever HR answered, also a day after the closing day or of somebody left out of the sheet. A leave on such a
    /// day that has no difference is part of it. False: the correction itself takes changed days.
    pub from_sheet: bool,
    /// Changed days of this person and month that wait for HR's decision on the sheet.
    pub differences_waiting: i64,
    /// Changed days HR added to a salary already.
    pub differences_added: i64,
    /// The days of this month whose change HR settled outside payroll, when a correction from the data of today moves what the
    /// days and hours of the month are priced from. It does not price them again: what they are worth more or less is settled outside payroll too. Else empty. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub days_settled_outside: Vec<CivilDate>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PayslipCorrectionStatus {
    /// Something is owed and no run that is not locked yet has it.
    Waiting,
    /// A run that is not locked yet has it, or a part of it.
    InRun,
    /// Nothing is owed: locked runs or the final settlement settled it, or it moved no money.
    Settled,
    /// Taken back as a mistake.
    Cancelled,
}

/// What one run pays or takes of a correction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayslipCorrectionSettlement {
    pub run_id: Uuid,
    /// `YYYY-MM` of that run.
    pub month: String,
    /// Final only when LOCKED.
    pub run_status: RunStatus,
    /// The direction is that of the correction. 0: this run only names the hours that are paid by hand.
    pub amount: Money,
}

/// The correction of a locked payslip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayslipCorrection {
    pub id: Uuid,
    /// The run of the corrected payslip.
    pub run_id: Uuid,
    /// `YYYY-MM` of that run.
    pub month: String,
    pub employee: EmployeeRef,
    /// 1, 2, …: each starts from the right values of the one before that still stands.
    pub seq: i32,
    pub status: PayslipCorrectionStatus,
    pub figures: PayslipCorrectionFigures,
    /// As in its preview when it was saved (T-0291). Always sent; false for a correction from before.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub insurance_fact_changed: bool,
    /// Not settled by a locked run yet, ≥ 0; 0 when cancelled.
    pub still_owed: Money,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub waits_for: Option<PayslipCorrectionWaitsFor>,
    pub settlements: Vec<PayslipCorrectionSettlement>,
    pub reason: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub consent_on: Option<CivilDate>,
    /// Null when he has no employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub created_by: Option<EmployeeRef>,
    pub created_at: Timestamp,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub cancelled_at: Option<Timestamp>,
    /// Null while it is not closed by hand.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub cancel_reason: Option<PayslipCorrectionCancelReason>,
    /// The salary change dated in this closed month that made the correction (T-0280 S7). Not sent for one made by hand.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub salary_change: Option<PayslipCorrectionSalaryChange>,
}

/// The salary change behind a correction. Social insurance is in none of its amounts: the wage it is counted on is reported by
/// hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayslipCorrectionSalaryChange {
    pub id: Uuid,
    /// The wage social insurance was counted on in that month. Null when he is not registered.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub insurable_wage_before: Option<Money>,
    /// At the new pay.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub insurable_wage_now: Option<Money>,
    /// His overtime of that month that was paid by hand. The run that pays the correction names the difference among the
    /// amounts outside it (`outside_run` of the payslip), and HR pays it by hand. In no amount of the correction. Not sent
    /// when nothing of it moved.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outside_run: Option<OutsideRunDifference>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayslipCorrectionList {
    pub items: Vec<PayslipCorrection>,
}

// --- stored ---------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct Stored {
    id: Uuid,
    run_id: Uuid,
    employee_id: Uuid,
    seq: i32,
    month_start: NaiveDate,
    wrong_lines: Vec<PayLine>,
    right_lines: Vec<PayLine>,
    by_hand: Vec<String>,
    monthly_wage: Option<i64>,
    net_difference: i64,
    reason: String,
    consent_on: Option<NaiveDate>,
    created_by: Uuid,
    created_at: DateTime<Utc>,
    cancelled_at: Option<DateTime<Utc>>,
    cancel_reason: Option<PayslipCorrectionCancelReason>,
    salary_change: Option<PayslipCorrectionSalaryChange>,
    insurance_fact_changed: bool,
    /// `None` = a correction from before they were kept.
    insured: Option<Insured>,
}

/// The insurance facts one side was calculated with (q1078-6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Insured {
    regime: GosiRegime,
    reduction: Option<GosiReduction>,
}

/// Those of the values that stand: of the standing correction, or of the payslip. `None` = a payslip that keeps no regime.
fn insured_of(payslip: &Payslip, standing: Option<&Stored>) -> Option<Insured> {
    standing.and_then(|c| c.insured).or_else(|| {
        payslip.gosi_regime.map(|regime| Insured {
            regime,
            reduction: payslip.facts.gosi_reduction,
        })
    })
}

impl Stored {
    /// Its right values hold: the next correction starts from them.
    fn stands(&self) -> bool {
        self.cancel_reason != Some(PayslipCorrectionCancelReason::Mistake)
    }

    /// It names hours that are paid by hand.
    fn by_hand_moves(&self) -> bool {
        self.salary_change
            .is_some_and(|change| change.outside_run.is_some())
    }
}

fn to_stored(row: &sqlx::postgres::PgRow) -> Result<Stored, sqlx::Error> {
    let lines = |column: &str| -> Result<Vec<PayLine>, sqlx::Error> {
        let stored: serde_json::Value = row.try_get(column)?;
        serde_json::from_value(stored)
            .map_err(|_| sqlx::Error::Decode("bad correction lines".into()))
    };
    let closed: Option<String> = row.try_get("cancel_reason")?;
    let cancel_reason = closed
        .map(|reason| {
            PayslipCorrectionCancelReason::from_db(&reason)
                .ok_or_else(|| sqlx::Error::Decode("unknown cancel reason".into()))
        })
        .transpose()?;
    let change: Option<Uuid> = row.try_get("contract_pay_change_id")?;
    let wage = |column: &str| -> Result<Option<Money>, sqlx::Error> {
        let wage: Option<i64> = row.try_get(column)?;
        Ok(wage.map(Money::from_halalas))
    };
    let salary_change = match change {
        None => None,
        Some(id) => Some(PayslipCorrectionSalaryChange {
            id,
            insurable_wage_before: wage("insurable_wage_before")?,
            insurable_wage_now: wage("insurable_wage_now")?,
            outside_run: OutsideRunDifference::stored(
                row.try_get("outside_run_minutes")?,
                row.try_get("outside_run_before")?,
                row.try_get("outside_run_now")?,
            ),
        }),
    };
    let regime: Option<String> = row.try_get("gosi_regime")?;
    let reduction: Option<String> = row.try_get("gosi_reduction")?;
    let unknown = || sqlx::Error::Decode("unknown insurance facts of a correction".into());
    let reduction = reduction
        .map(|value| GosiReduction::from_db(&value).ok_or_else(unknown))
        .transpose()?;
    let insured = regime
        .map(|value| {
            let regime = GosiRegime::from_db(&value).ok_or_else(unknown)?;
            Ok::<_, sqlx::Error>(Insured { regime, reduction })
        })
        .transpose()?;
    Ok(Stored {
        cancel_reason,
        salary_change,
        insured,
        id: row.try_get("id")?,
        run_id: row.try_get("run_id")?,
        employee_id: row.try_get("employee_id")?,
        seq: row.try_get("seq")?,
        month_start: row.try_get("period_start")?,
        wrong_lines: lines("wrong_lines")?,
        right_lines: lines("right_lines")?,
        by_hand: row.try_get("by_hand")?,
        monthly_wage: row.try_get("monthly_wage")?,
        net_difference: row.try_get("net_difference")?,
        reason: row.try_get("reason")?,
        consent_on: row.try_get("consent_on")?,
        created_by: row.try_get("created_by_membership_id")?,
        created_at: row.try_get("created_at")?,
        cancelled_at: row.try_get("cancelled_at")?,
        insurance_fact_changed: row.try_get("insurance_fact_changed")?,
    })
}

fn decoded(rows: &[sqlx::postgres::PgRow]) -> Result<Vec<Stored>, AppError> {
    rows.iter()
        .map(to_stored)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode payslip correction"))
}

/// The corrections of one payslip, the first one first, the cancelled ones too.
async fn of_payslip(
    tx: &mut TenantTx,
    run_id: Uuid,
    employee_id: Uuid,
) -> Result<Vec<Stored>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        correction_columns!(),
        "WHERE c.tenant_id = $1 AND c.run_id = $2 AND c.employee_id = $3 ORDER BY c.seq"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list payslip corrections"))?;
    decoded(&rows)
}

async fn by_id(tx: &mut TenantTx, id: Uuid) -> Result<Stored, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        correction_columns!(),
        "WHERE c.tenant_id = $1 AND c.id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find payslip correction"))?;
    decoded(&rows)?
        .into_iter()
        .next()
        .ok_or_else(AppError::not_found)
}

/// What each run has of the corrections `ids` of `employees`, by correction, oldest run first.
async fn settlements_of(
    tx: &mut TenantTx,
    ids: &[Uuid],
    employees: &[Uuid],
) -> Result<HashMap<Uuid, Vec<PayslipCorrectionSettlement>>, AppError> {
    let mut found: HashMap<Uuid, Vec<PayslipCorrectionSettlement>> = HashMap::new();
    if ids.is_empty() {
        return Ok(found);
    }
    let rows: Vec<(Uuid, Uuid, NaiveDate, String, i64)> = sqlx::query_as(
        "SELECT (l.line->'correction'->>'id')::uuid, r.id, r.period_start, r.status, \
                COALESCE(SUM((l.line->>'amount')::bigint) FILTER (WHERE l.line ? 'kind'), 0)::bigint \
         FROM payroll_payslips p JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id \
         CROSS JOIN LATERAL jsonb_array_elements(p.lines || COALESCE(p.facts->'outside_run', '[]'::jsonb)) AS l(line) \
         WHERE p.tenant_id = $1 AND p.employee_id = ANY($2) \
           AND l.line->'correction'->>'id' IN (SELECT unnest($3::uuid[])::text) \
         GROUP BY 1, r.id, r.period_start, r.status ORDER BY r.period_start, r.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read what runs have of corrections"))?;
    for (id, run_id, start, status, amount) in rows {
        found
            .entry(id)
            .or_default()
            .push(PayslipCorrectionSettlement {
                run_id,
                month: month_text(start),
                run_status: RunStatus::from_db(&status).ok_or_else(AppError::internal)?,
                amount: Money::from_halalas(amount),
            });
    }
    Ok(found)
}

pub(crate) fn month_text(start: NaiveDate) -> String {
    format!("{:04}-{:02}", start.year(), start.month())
}

// --- in a run -------------------------------------------------------------------------------------

/// What is still owed of one correction: > 0 to the employee, < 0 by him.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Owed {
    pub correction: CorrectedPayslip,
    pub amount: i64,
    /// Of a salary change: the lines it is paid on. Empty for a correction by hand.
    pub parts: Vec<SalaryPartOwed>,
    /// Of a salary change: what its month adds to overtime that was paid by hand, when no run named it yet.
    pub by_hand: Option<i64>,
}

/// One line of what a salary change owes for a closed month (T-0280 S7), as it was named when the change was saved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SalaryPartOwed {
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
    /// Halalas, above 0.
    pub amount: i64,
}

/// What is owed to or by `employees` from corrections of months before `month_start`, less what other runs
/// than `run_id` have already; the oldest correction first. The rows stay locked until the transaction
/// ends: another run that covers the same person waits, and then sees this run's payslips.
pub(crate) async fn owed_for_run(
    tx: &mut TenantTx,
    run_id: Uuid,
    employees: &[Uuid],
    month_start: NaiveDate,
    made_until: Option<Timestamp>,
) -> Result<HashMap<Uuid, Vec<Owed>>, AppError> {
    type Row = (
        Uuid,
        Uuid,
        NaiveDate,
        i64,
        Option<sqlx::types::Json<Vec<SalaryPartOwed>>>,
        Option<i64>,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT c.id, c.employee_id, r.period_start, c.net_difference, c.salary_parts, \
                c.outside_run_now - c.outside_run_before \
         FROM payroll_payslip_corrections c \
         JOIN payroll_runs r ON r.tenant_id = c.tenant_id AND r.id = c.run_id \
         WHERE c.tenant_id = $1 AND c.employee_id = ANY($2) AND c.cancelled_at IS NULL \
           AND (c.net_difference <> 0 OR c.outside_run_now IS NOT NULL) AND r.period_start < $3 AND ($4::timestamptz IS NULL OR c.created_at <= $4) \
         ORDER BY c.employee_id, c.created_at, c.id FOR UPDATE OF c",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(month_start)
    .bind(made_until.map(|at| at.as_datetime()))
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("lock payslip corrections"))?;
    // A statement of its own: only one that begins after the lock sees what the run before us wrote.
    let ids: Vec<Uuid> = rows.iter().map(|(id, ..)| *id).collect();
    let settled = settlements_of(tx, &ids, employees).await?;
    let mut owed: HashMap<Uuid, Vec<Owed>> = HashMap::new();
    for (id, employee, start, difference, parts, by_hand) in rows {
        let held = settled.get(&id).into_iter().flatten();
        let others: Vec<i64> = held
            .filter(|s| s.run_id != run_id)
            .map(|s| s.amount.halalas())
            .collect();
        let elsewhere: i64 = others.iter().sum();
        // It goes with the lines of the correction, so the run that has those names it too.
        let by_hand = by_hand.filter(|_| others.is_empty());
        let left = (difference.abs() - elsewhere).max(0);
        if left > 0 || by_hand.is_some() {
            owed.entry(employee).or_default().push(Owed {
                correction: CorrectedPayslip {
                    id,
                    month: month_text(start),
                    salary_part: None,
                },
                amount: left * difference.signum(),
                parts: parts.map(|parts| parts.0).unwrap_or_default(),
                by_hand,
            });
        }
    }
    Ok(owed)
}

/// The employee of each correction that `run_id` pays or takes a part of; a person with two corrections is
/// there twice. Deleting the run (T-0226) makes these parts owed again: nothing but its payslips has them.
pub(crate) async fn held_by_run(tx: &mut TenantTx, run_id: Uuid) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "SELECT p.employee_id FROM payroll_payslips p \
         CROSS JOIN LATERAL jsonb_array_elements(p.lines || COALESCE(p.facts->'outside_run', '[]'::jsonb)) AS l(line) \
         WHERE p.tenant_id = $1 AND p.run_id = $2 AND l.line->'correction'->>'id' IS NOT NULL \
         GROUP BY p.employee_id, l.line->'correction'->>'id'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the corrections of a run"))
}

/// Who made the corrections that `run_id` pays or takes a part of: they changed its amounts (T-0206).
pub(crate) async fn makers_of_run(tx: &mut TenantTx, run_id: Uuid) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "SELECT DISTINCT c.created_by_membership_id FROM payroll_payslips p \
         CROSS JOIN LATERAL jsonb_array_elements(p.lines || COALESCE(p.facts->'outside_run', '[]'::jsonb)) AS l(line) \
         JOIN payroll_payslip_corrections c ON c.tenant_id = p.tenant_id AND c.employee_id = p.employee_id \
              AND c.id::text = l.line->'correction'->>'id' \
         WHERE p.tenant_id = $1 AND p.run_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read who made the corrections of a run"))
}

/// What a run does with the corrections of one person.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Allocated {
    pub lines: Vec<PayLine>,
    pub carried: Vec<CarriedLine>,
    /// Paid by hand beside the run.
    pub outside_run: Vec<OutsideRunAmount>,
}

impl Allocated {
    fn carry(&mut self, code: &str, amount: i64, reason: CarryReason) {
        if amount <= 0 {
            return;
        }
        let mut carried = self.carried.iter_mut();
        match carried.find(|c| c.code == code && c.reason == reason) {
            Some(line) => line.amount += amount,
            None => self.carried.push(CarriedLine {
                code: code.to_owned(),
                amount,
                reason,
                until: None,
            }),
        }
    }
}

/// One line per correction. What is owed to him is paid in full; what is taken back fits into `room`, the
/// oldest first, and the rest waits for a later run. Without a contract in the run nothing is paid or
/// taken, and all of it stays owed.
pub(crate) fn allocate(owed: &[Owed], has_contract: bool, room: i64) -> Allocated {
    let mut room = room.max(0);
    let mut out = Allocated::default();
    for item in owed {
        let (code, kind) = if item.amount > 0 {
            (CORRECTION_ADDED, LineKind::Earning)
        } else {
            (CORRECTION_DEDUCTED, LineKind::Deduction)
        };
        let due = item.amount.abs();
        if !has_contract {
            out.carry(code, due, CarryReason::NoContract);
            continue;
        }
        if let Some(amount) = item.by_hand {
            out.outside_run
                .push(salary_by_hand(amount, &item.correction));
        }
        let now = if item.amount > 0 { due } else { due.min(room) };
        if item.amount < 0 {
            room -= now;
            out.carry(code, due - now, CarryReason::Art93HalfWageCap);
        }
        // It is paid whole, so its parts are the lines; anything else would not add up and goes on one line.
        if now > 0 && now == parts_total(&item.parts) {
            out.lines
                .extend(item.parts.iter().map(|part| salary_line(part, item)));
        } else if now > 0 {
            out.lines
                .push(correction_line(code, kind, now, &item.correction));
        }
    }
    out
}

fn parts_total(parts: &[SalaryPartOwed]) -> i64 {
    parts.iter().map(|part| part.amount).sum()
}

/// A part of what a salary change owes for a closed month, with the part and the month in its name.
fn salary_line(part: &SalaryPartOwed, owed: &Owed) -> PayLine {
    let ar = month_name(&owed.correction.month, PayslipLanguage::Ar);
    let en = month_name(&owed.correction.month, PayslipLanguage::En);
    PayLine {
        name_ar: Some(format!("فرق راتب {ar}: {}", part.name_ar)),
        name_en: Some(format!("Salary difference, {en}: {}", part.name_en)),
        correction: Some(CorrectedPayslip {
            salary_part: Some(part.code.clone()),
            ..owed.correction.clone()
        }),
        column_part: crate::columns::RunColumnPart::of(&part.code),
        ..calc::line(CORRECTION_ADDED, LineKind::Earning, part.amount)
    }
}

/// What a salary change adds to overtime of a closed month that was paid by hand: HR pays it by hand too.
fn salary_by_hand(amount: i64, correction: &CorrectedPayslip) -> OutsideRunAmount {
    let month = |language| month_name(&correction.month, language);
    OutsideRunAmount {
        code: format!("SALARY_DIFFERENCE_{}", correction.month.replace('-', "_")),
        name_ar: format!(
            "فرق العمل الإضافي بعد تغيير الراتب، {}",
            month(PayslipLanguage::Ar)
        ),
        name_en: format!(
            "Overtime difference after a salary change, {}",
            month(PayslipLanguage::En)
        ),
        amount,
        correction: Some(correction.clone()),
        minutes: None,
        overtime: None,
        formula: None,
    }
}

/// The line carries the month in its own name: everything that shows payslip lines shows it.
fn correction_line(
    code: &str,
    kind: LineKind,
    amount: i64,
    correction: &CorrectedPayslip,
) -> PayLine {
    let ar = month_name(&correction.month, PayslipLanguage::Ar);
    let en = month_name(&correction.month, PayslipLanguage::En);
    let (name_ar, name_en) = if kind == LineKind::Earning {
        (
            format!("فرق تصحيح قسيمة {ar}"),
            format!("Correction of the {en} payslip"),
        )
    } else {
        (
            format!("استرداد فرق تصحيح قسيمة {ar}"),
            format!("Taken back: correction of the {en} payslip"),
        )
    };
    PayLine {
        name_ar: Some(name_ar),
        name_en: Some(name_en),
        correction: Some(correction.clone()),
        ..calc::line(code, kind, amount)
    }
}

// --- the right values -----------------------------------------------------------------------------

const OVERTIME: &str = "OVERTIME";
const SOCIAL_INSURANCE: [&str; 2] = ["GOSI_EMPLOYEE", "GOSI_EMPLOYER"];

/// Lines other modules are the proof of. Late minutes too, unless the sheet keeps the rule of that time.
fn never_calculated_again(code: &str, from_sheet: bool) -> bool {
    loans::payroll::is_line_code(code)
        || crate::inputs::is_penalty(code)
        || crate::custody_damage::is_line_code(code)
        || crate::attendance_difference::is_line_code(code)
        || [
            CORRECTION_ADDED,
            CORRECTION_DEDUCTED,
            crate::holds::LINE_CODE,
            crate::late_joiners::LINE_CODE,
            loans::run_payout::LINE_CODE,
        ]
        .contains(&code)
        || (code == LATE && !from_sheet)
}

/// The kind of a line counted in days that HR may type.
fn days_kind(code: &str) -> Option<LineKind> {
    match code {
        WORK_DAYS_ADDED => Some(LineKind::Earning),
        ABSENCE | UNPAID_LEAVE | WORK_DAYS_DEDUCTED => Some(LineKind::Deduction),
        _ => None,
    }
}

/// The kind of a line whose amount HR may type: LATE, an entry of `base`, a listed entry type.
fn amount_kind(code: &str, base: &[PayLine]) -> Option<LineKind> {
    if code == LATE {
        return Some(LineKind::Deduction);
    }
    if never_calculated_again(code, false) || is_reserved_code(code) {
        return None;
    }
    // The wage components are counted in days, entries are not.
    if let Some(entry) = base.iter().find(|l| l.code == code && l.unit.is_none()) {
        return Some(entry.kind);
    }
    if listed(EntryKind::Addition).contains(&code) {
        return Some(LineKind::Earning);
    }
    listed(EntryKind::Deduction)
        .contains(&code)
        .then_some(LineKind::Deduction)
}

/// A typed value, checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Typed {
    Days(LineKind, i64),
    Minutes(i64),
    Amount(LineKind, i64),
}

type TypedLines = BTreeMap<String, Typed>;

/// The checked `lines` and `keep` of a draft.
fn read_draft(
    draft: &PayslipCorrectionDraft,
    base: &[PayLine],
    from_sheet: bool,
) -> Result<(TypedLines, BTreeSet<String>), AppError> {
    let lines = draft.lines.as_deref().unwrap_or_default();
    let keep = draft.keep.as_deref().unwrap_or_default();
    for (field, count) in [("draft.lines", lines.len()), ("draft.keep", keep.len())] {
        if count > MAX_LINES {
            return Err(invalid(field, "TOO_MANY"));
        }
    }
    let from_paid = draft.start_from.unwrap_or_default() == PayslipCorrectionStart::Paid;
    let mut problems: Vec<FieldError> = Vec::new();
    let mut typed = TypedLines::new();
    for (index, line) in lines.iter().enumerate() {
        let mut problem = |name: &str, code: &str| {
            problems.push(field_error(format!("draft.lines[{index}].{name}"), code))
        };
        let code = line.code.as_str();
        if from_sheet && [ABSENCE, UNPAID_LEAVE, OVERTIME, LATE].contains(&code) {
            problem("code", "USE_SHEET");
            continue;
        }
        let value = match (line.days, line.minutes, line.amount) {
            (Some(days), None, None) => {
                if !(0..=31).contains(&days) {
                    problem("days", "OUT_OF_RANGE");
                }
                days_kind(code).map(|kind| Typed::Days(kind, i64::from(days)))
            }
            (None, Some(minutes), None) => {
                if !(0..=20_000).contains(&minutes) {
                    problem("minutes", "OUT_OF_RANGE");
                }
                if from_paid {
                    // Only the month's own data say what an hour is worth.
                    problem("minutes", "NEEDS_DATA");
                }
                (code == OVERTIME).then(|| Typed::Minutes(i64::from(minutes)))
            }
            (None, None, Some(amount)) => {
                if !(0..=MAX_AMOUNT).contains(&amount.halalas()) {
                    problem("amount", "OUT_OF_RANGE");
                }
                amount_kind(code, base).map(|kind| Typed::Amount(kind, amount.halalas()))
            }
            _ => {
                problem("code", "ONE_VALUE");
                continue;
            }
        };
        match value {
            None => problem("code", "NOT_ALLOWED"),
            Some(value) => {
                if typed.insert(code.to_owned(), value).is_some() {
                    problem("code", "DUPLICATE");
                }
            }
        }
    }
    let mut kept = BTreeSet::new();
    for (index, code) in keep.iter().enumerate() {
        let problem = if !is_code(code) && !is_remembered(code) {
            "INVALID_FORMAT"
        } else if typed.contains_key(code) {
            "ALSO_IN_LINES"
        } else {
            kept.insert(code.clone());
            continue;
        };
        problems.push(field_error(format!("draft.keep[{index}]"), problem));
    }
    if problems.is_empty() {
        Ok((typed, kept))
    } else {
        Err(AppError::validation(problems))
    }
}

/// The days and minutes HR typed, as inputs of the month.
fn apply_to_month(month: &mut EmployeeMonth, typed: &TypedLines) {
    for (code, value) in typed {
        match (code.as_str(), *value) {
            // Whole days as HR typed them; the other figure keeps a half it may have (T-0253 S2).
            (ABSENCE, Typed::Days(_, days)) => {
                month.set_days_x100(days * calc::DAY_X100, month.unpaid_leave_x100());
            }
            (UNPAID_LEAVE, Typed::Days(_, days)) => {
                month.set_days_x100(month.absent_x100(), days * calc::DAY_X100);
            }
            (WORK_DAYS_ADDED, Typed::Days(_, days)) => month.days_added = days,
            (WORK_DAYS_DEDUCTED, Typed::Days(_, days)) => month.days_deducted = days,
            (_, Typed::Minutes(minutes)) => month.overtime_minutes = minutes,
            _ => {}
        }
    }
}

/// The monthly wages a day typed by hand is priced from. None: not known.
#[derive(Debug, Clone, Default)]
struct DayWages {
    /// Of a day taken off ([`Employment::wage_of_days`]).
    taken_off: Option<i64>,
    /// Of a day added: the full wage (ADR-0018, amendment 1, row 7).
    added: Option<i64>,
    /// What a day of an item is priced from instead of `taken_off`, by its code (T-0280 S3d). None: not known.
    bases: Option<BTreeMap<String, ItemBase>>,
    /// How the run of that month priced a day.
    price: DayPrice,
}

impl DayWages {
    /// The line of `days` whole days typed for `code`. None: a wage it needs is not known.
    fn line(&self, code: &str, kind: LineKind, days: i64) -> Option<PayLine> {
        if code == WORK_DAYS_ADDED {
            return Some(calc::days_line(code, kind, self.added?, days, self.price));
        }
        let line = calc::days_line(code, kind, self.taken_off?, days, self.price);
        if !BASE_ITEMS.contains(&code) {
            return Some(line);
        }
        Some(match self.bases.as_ref()?.get(code) {
            Some(base) if base.problem.is_some() => return None,
            Some(base) => days_at_their_base(line, base, self.price),
            None => line,
        })
    }
}

/// The right lines: `calculated` (None = start from what was paid) with the lines of `base` that stand
/// (`stands`, and those never calculated again), then what HR typed.
fn right_lines(
    base: &[PayLine],
    calculated: Option<Vec<PayLine>>,
    stands: &BTreeSet<String>,
    typed: &TypedLines,
    wages: &DayWages,
    from_sheet: bool,
) -> Result<Vec<PayLine>, AppError> {
    let from_data = calculated.is_some();
    // A fixed component and its lines of the days before joining (T-0278 S7) and of annual leave (T-0280 S7) stand together:
    // one without the other is no pay of anything.
    let stands: BTreeSet<&str> = stands
        .iter()
        .flat_map(|code| {
            let of: Vec<&str> = if calc::is_part_of_component(code) {
                base.iter()
                    .filter(|line| line.code == *code)
                    .map(PayLine::component)
                    .collect()
            } else {
                vec![code.as_str()]
            };
            of
        })
        .collect();
    let mut lines: Vec<PayLine> = match calculated {
        None => base.to_vec(),
        Some(calculated) => {
            let keeps = |line: &PayLine| {
                never_calculated_again(&line.code, from_sheet)
                    || (stands.contains(line.component()) && !typed.contains_key(&line.code))
            };
            let new = calculated.into_iter().filter(|line| !keeps(line));
            let old = base.iter().filter(|line| keeps(line)).cloned();
            new.chain(old).collect()
        }
    };
    for (code, value) in typed {
        let line = match *value {
            // Already inside the calculated month.
            Typed::Minutes(_) => continue,
            Typed::Days(..) if from_data => continue,
            Typed::Days(kind, days) => {
                wages.line(code, kind, days).ok_or_else(|| {
                    draft_conflict(
                        "WAGE_UNKNOWN",
                        "What a day of this month is worth is not recorded: calculate the month again instead of starting from what was paid.",
                    )
                })?
            }
            Typed::Amount(kind, amount) => {
                // The free name stays with the line.
                let named = base.iter().find(|l| l.code == *code && l.kind == kind);
                PayLine {
                    name_ar: named.and_then(|l| l.name_ar.clone()),
                    name_en: named.and_then(|l| l.name_en.clone()),
                    ..calc::line(code, kind, amount)
                }
            }
        };
        lines.retain(|l| l.code != *code);
        if line.amount > 0 {
            lines.push(line);
        }
    }
    lines.sort_by_key(|line| line.kind);
    Ok(lines)
}

/// 409 detail code (`draft.start_from`, with `sent_month:<YYYY-MM>`): see [`refuse_day_in_sent_run`].
pub const DAY_IN_SENT_RUN: &str = "DAY_IN_SENT_RUN";
/// 409 detail code (`status`, with `priced_month:<YYYY-MM>`): see [`runs_priced_by`].
pub const DAY_PRICED: &str = "DAY_PRICED";

/// 409 detail code (`draft.lines`, with `settled_month:<YYYY-MM>`): see [`refuse_settled_day`].
pub const DAYS_BESIDE_SETTLED_DAY: &str = "DAYS_BESIDE_SETTLED_DAY";

/// 400 detail code (`draft.keep[n]`): a line of days without pay is not kept while the days by hand change, in a month in which the price of
/// one depends on how many there are (q1094-6).
pub const MOVES_WITH_DAYS_BY_HAND: &str = "MOVES_WITH_DAYS_BY_HAND";

/// The lines of days without pay that are not typed by hand.
const UNPAID_DAYS: [&str; 4] = [ABSENCE, MISSING_PUNCH, UNPAID_LEAVE, SICK_LEAVE_REDUCED];

/// 409 about where the right values start from.
fn draft_conflict(code: &str, message: &str) -> AppError {
    conflict(message, "draft.start_from", code)
}

/// What `lines` pay of each fixed component: the contract's own and every allowance of the company.
fn fixed_pay(
    lines: &[PayLine],
    allowances: &HashMap<String, PayComponentName>,
) -> BTreeMap<String, i64> {
    let mut pay = BTreeMap::new();
    for line in lines {
        let code = line.component();
        let fixed = ["BASIC", "HOUSING", "OTHER"].contains(&code) || allowances.contains_key(code);
        if fixed && line.kind == LineKind::Earning && !line.is_of_another_month() {
            *pay.entry(code.to_owned()).or_default() += line.amount;
        }
    }
    pay.retain(|_, amount| *amount != 0);
    pay
}

/// `right` pays every fixed component as `pay`, the month worked out today, and none that he no longer has (q1077-9).
fn at_pay_of_today(
    pay: &[(String, i64)],
    right: &[PayLine],
    allowances: &HashMap<String, PayComponentName>,
) -> bool {
    pay.iter()
        .all(|(code, amount)| paid_as(right, code) == *amount)
        && fixed_pay(right, allowances)
            .keys()
            .all(|code| pay.iter().any(|(known, _)| known == code))
}

/// The days and hours of the month are priced from something else with `new` than what holds for it now: the last correction that
/// keeps its rates, else the payslip (q1077-10). Without the rates of the payslip the fixed pay decides.
async fn moves_prices(
    tx: &mut TenantTx,
    payslip: &Payslip,
    new: &RaisedRates,
    fixed_pay_moves: bool,
) -> Result<bool, AppError> {
    let attendance = payslip.facts.attendance.as_ref();
    let Some(paid) = attendance.and_then(|attendance| attendance.rates.clone()) else {
        return Ok(fixed_pay_moves);
    };
    let last: Option<Json<RaisedRates>> = sqlx::query_scalar(
        "SELECT attendance_rates FROM payroll_payslip_corrections \
         WHERE tenant_id = $1 AND run_id = $2 AND employee_id = $3 AND attendance_rates IS NOT NULL \
           AND cancel_reason IS DISTINCT FROM 'MISTAKE' ORDER BY seq DESC LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(payslip.run_id)
    .bind(payslip.employee_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read what the days of a month are priced from"))?;
    let now = match last {
        Some(Json(last)) => paid.at(&last),
        None => paid,
    };
    Ok(!now.clone().at(new).prices_as(&now))
}

/// A run with a changed day of a closed month on the payslip of one person.
#[derive(sqlx::FromRow)]
struct DayRun {
    id: Uuid,
    period_start: NaiveDate,
    status: String,
}

/// The runs that settle a changed day of `month` for him, except the differences in `settled`; of a run that is not locked also those
/// that wait for his consent or for room.
async fn runs_with_a_day_of(
    tx: &mut TenantTx,
    employee: Uuid,
    month: &str,
    settled: &[Uuid],
) -> Result<Vec<DayRun>, AppError> {
    sqlx::query_as(
        "SELECT r.id, r.period_start, r.status FROM payroll_payslips p \
         JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id \
         WHERE p.tenant_id = $1 AND p.employee_id = $2 \
           AND (EXISTS (SELECT 1 FROM jsonb_array_elements(p.facts->'attendance'->'differences') AS d(one) \
                        WHERE d.one->>'month' = $3 AND NOT (d.one->'difference_ids' ?| $4)) \
                OR (r.status <> 'LOCKED' AND p.facts->'attendance'->'waiting' @> $5)) \
         ORDER BY r.period_start, r.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(month)
    .bind(settled.iter().map(Uuid::to_string).collect::<Vec<_>>())
    .bind(json!([{ "difference": { "month": month } }]))
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("look for runs with a changed day of a month"))
}

/// A run that is sent or approved and has a changed day of `month` priced it at the pay before this correction. Its lock would work
/// the day out again and refuse (q1077-8).
async fn refuse_day_in_sent_run(
    tx: &mut TenantTx,
    employee: Uuid,
    month: &str,
) -> Result<(), AppError> {
    let runs = runs_with_a_day_of(tx, employee, month, &[]).await?;
    let sent = |run: &&DayRun| ["REVIEWED", "APPROVED"].contains(&run.status.as_str());
    let Some(run) = runs.iter().find(sent) else {
        return Ok(());
    };
    let sent = month_text(run.period_start);
    let mut error = draft_conflict(
        DAY_IN_SENT_RUN,
        &format!(
            "The payroll run of {sent} is sent or approved and settles a changed day of this month at the pay before this correction. Lock that run first, or send it back, and then correct this month."
        ),
    );
    let details = field_error(format!("sent_month:{sent}"), &run.status);
    error.details.push(details);
    Err(error)
}

/// The days taken off by hand are others in `right` than in `base`, in a month in which the price of a day without pay depends on how many
/// there are: its pay changed inside it, or they have a limit together.
fn moves_days_by_hand(payslip: &Payslip, base: &[PayLine], right: &[PayLine]) -> bool {
    let attendance = payslip.facts.attendance.as_ref();
    let rates = attendance.and_then(|attendance| attendance.rates.as_ref());
    let counted_together = rates.is_some_and(AttendanceRates::days_count_together)
        || base
            .iter()
            .chain(right)
            .any(|line| calc::is_salary_change(&line.code));
    counted_together && days_off_by_hand(base) != days_off_by_hand(right)
}

/// A run that is sent, approved or locked settled a changed day of `month` beside the days by hand of before, and nothing would price it
/// again (q1094-3).
async fn refuse_settled_day(
    tx: &mut TenantTx,
    employee: Uuid,
    month: &str,
) -> Result<(), AppError> {
    let runs = runs_with_a_day_of(tx, employee, month, &[]).await?;
    let open = |run: &DayRun| ["DRAFT", "CALCULATED", "SKIPPED"].contains(&run.status.as_str());
    let Some(run) = runs.iter().find(|run| !open(run)) else {
        return Ok(());
    };
    let settled = month_text(run.period_start);
    let mut error = conflict(
        &format!(
            "The payroll run of {settled} settled a changed day of this month beside the days that were taken off by hand, and what it is worth depends on them. Calculate the whole month at the pay of today, without keeping or typing a part of the pay: that prices the day again. Or leave those days as they are and type what is still owed as an amount. A run that is not locked can be sent back first."
        ),
        "draft.lines",
        DAYS_BESIDE_SETTLED_DAY,
    );
    let details = field_error(format!("settled_month:{settled}"), &run.status);
    error.details.push(details);
    Err(error)
}

/// What a correction that is taken back as a mistake leaves behind: a sent, approved or locked run that priced a changed day of the month
/// from it is refused, since nothing would settle that day again (q1077-11). The same with one that keeps no rates and changed the days
/// by hand beside that day (q1094-3). The open runs that did so are returned.
async fn runs_priced_by(
    tx: &mut TenantTx,
    payslip: &Payslip,
    correction: &Stored,
    month: &str,
) -> Result<Vec<Uuid>, AppError> {
    let rates: Option<Json<RaisedRates>> = sqlx::query_scalar(
        "SELECT attendance_rates FROM payroll_payslip_corrections WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(correction.id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read the rates of a correction"))?;
    // `settled`: what salaries had settled before it. Every other changed day was priced from it.
    let settled = match rates {
        Some(Json(rates)) => rates.settled,
        None if moves_days_by_hand(payslip, &correction.wrong_lines, &correction.right_lines) => {
            Vec::new()
        }
        None => return Ok(Vec::new()),
    };
    let runs = runs_with_a_day_of(tx, correction.employee_id, month, &settled).await?;
    let open = |run: &DayRun| ["DRAFT", "CALCULATED", "SKIPPED"].contains(&run.status.as_str());
    let Some(priced) = runs.iter().find(|run| !open(run)) else {
        return Ok(runs.into_iter().map(|run| run.id).collect());
    };
    let of_run = month_text(priced.period_start);
    let mut error = conflict(
        &format!(
            "The payroll run of {of_run} settled a changed day of this month at the pay of this correction. If that run is not locked, send it back first. If it is locked, make a new correction instead: it settles the day too."
        ),
        "status",
        DAY_PRICED,
    );
    let details = field_error(format!("priced_month:{of_run}"), &priced.status);
    error.details.push(details);
    Err(error)
}

/// What `lines` pay of the fixed component `code`, with its parts.
fn paid_as(lines: &[PayLine], code: &str) -> i64 {
    lines
        .iter()
        .filter(|line| line.kind == LineKind::Earning && line.component() == code)
        .map(|line| line.amount)
        .sum()
}

/// His share and the employer's share of the social insurance on one side.
fn insurance_of(lines: &[PayLine]) -> (i64, i64) {
    let of = |code: &str| {
        let lines = lines.iter().filter(|line| line.code == code);
        lines.map(|line| line.amount).sum::<i64>()
    };
    (of("GOSI_EMPLOYEE"), of("GOSI_EMPLOYER"))
}

fn sum(lines: &[PayLine], kind: LineKind) -> i64 {
    lines
        .iter()
        .filter(|l| l.kind == kind)
        .map(|l| l.amount)
        .sum()
}

/// (amount, quantity, unit) of a code on one side: several lines of it (sick tiers) are added up.
fn side(lines: &[PayLine], kind: LineKind, code: &str) -> (i64, Option<i64>, Option<LineUnit>) {
    let of: Vec<&PayLine> = lines
        .iter()
        .filter(|l| l.kind == kind && l.code == code)
        .collect();
    let unit = of.iter().find_map(|l| l.unit);
    let quantity = unit.map(|unit| match unit {
        // Two half days are a whole one.
        LineUnit::Days => days_x100(lines, kind, code) / calc::DAY_X100,
        LineUnit::Minutes => of.iter().filter_map(|l| l.quantity).sum(),
    });
    (of.iter().map(|l| l.amount).sum(), quantity, unit)
}

/// The days of a code on one side in hundredths; None when they are whole.
fn part_days(lines: &[PayLine], kind: LineKind, code: &str) -> Option<i64> {
    let days = days_x100(lines, kind, code);
    (days % calc::DAY_X100 != 0).then_some(days)
}

/// The days of a code on one side in hundredths: those of its lines added up. The days before joining, those of annual leave
/// and those before a salary change are the same days on the line of each allowance.
fn days_x100(lines: &[PayLine], kind: LineKind, code: &str) -> i64 {
    let of = lines
        .iter()
        .filter(|l| l.kind == kind && l.code == code && l.unit == Some(LineUnit::Days))
        .filter_map(calc::days_x100_of);
    if calc::is_part_of_component(code) {
        of.max().unwrap_or(0)
    } else {
        of.sum()
    }
}

/// The two sides beside each other, one row per code and kind.
fn figures(
    wrong: &[PayLine],
    right: &[PayLine],
    names: &HashMap<String, (String, String)>,
) -> PayslipCorrectionFigures {
    let mut keys: Vec<(LineKind, &str)> = Vec::new();
    for line in wrong.iter().chain(right) {
        let key = (line.kind, line.code.as_str());
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys.sort_by_key(|(kind, _)| *kind);
    let money = Money::from_halalas;
    let lines = keys
        .into_iter()
        .map(|(kind, code)| {
            let (wrong_amount, wrong_quantity, wrong_unit) = side(wrong, kind, code);
            let (right_amount, right_quantity, right_unit) = side(right, kind, code);
            let difference = match kind {
                LineKind::Deduction => wrong_amount - right_amount,
                LineKind::Earning | LineKind::Employer => right_amount - wrong_amount,
            };
            let (name_ar, name_en) = names
                .get(code)
                .cloned()
                .unwrap_or_else(|| (code.to_owned(), code.to_owned()));
            PayslipCorrectionLine {
                code: code.to_owned(),
                kind,
                name_ar,
                name_en,
                wrong_amount: money(wrong_amount),
                right_amount: money(right_amount),
                difference: money(difference),
                wrong_quantity,
                right_quantity,
                wrong_quantity_x100: part_days(wrong, kind, code),
                right_quantity_x100: part_days(right, kind, code),
                unit: wrong_unit.or(right_unit),
            }
        })
        .collect();
    let totals = |lines: &[PayLine]| {
        let gross = sum(lines, LineKind::Earning);
        let deductions = sum(lines, LineKind::Deduction);
        (gross, deductions, gross - deductions)
    };
    let (wrong_gross, wrong_deductions, wrong_net) = totals(wrong);
    let (right_gross, right_deductions, right_net) = totals(right);
    PayslipCorrectionFigures {
        lines,
        wrong_gross: money(wrong_gross),
        right_gross: money(right_gross),
        wrong_deductions: money(wrong_deductions),
        right_deductions: money(right_deductions),
        wrong_net: money(wrong_net),
        right_net: money(right_net),
        net_difference: money(right_net - wrong_net),
        employer_difference: money(sum(right, LineKind::Employer) - sum(wrong, LineKind::Employer)),
    }
}

/// The printed (Arabic, English) name of every code of `lines`.
async fn names_of(
    tx: &mut TenantTx,
    lines: &[PayLine],
) -> Result<HashMap<String, (String, String)>, AppError> {
    let codes: BTreeSet<String> = lines.iter().map(|l| l.code.clone()).collect();
    let codes: Vec<String> = codes.into_iter().collect();
    let mut free = free_names_of_lines(lines.iter());
    let cuts = crate::payslip_pdf::cut_names(lines.iter());
    free.extend(cuts.into_iter().map(|name| (name.code.clone(), name)));
    // By today's words: [`with_payslip_names`] puts those of each payslip in.
    Ok(
        crate::reporting::printed_names(tx, &codes, &free, PRINTED_WORDS)
            .await?
            .into_iter()
            .map(|name| (name.code, (name.name_ar, name.name_en)))
            .collect(),
    )
}

/// The (Arabic, English) name of every code of `lines`, as `payslip` prints it.
pub(crate) async fn names_on(
    tx: &mut TenantTx,
    payslip: &Payslip,
    lines: &[PayLine],
) -> Result<HashMap<String, (String, String)>, AppError> {
    let names = names_of(tx, lines).await?;
    let on_payslip = PayslipNames {
        codes: payslip.lines.iter().map(|l| l.code.clone()).collect(),
        frozen: payslip.facts.component_names.clone(),
        words: payslip.facts.words,
    };
    let list = crate::components::current_names(tx).await?;
    Ok(with_payslip_names(&names, &list, &on_payslip))
}

/// The lines that hold for a payslip now, after its corrections, and the codes somebody typed on them.
pub(crate) async fn standing_lines(
    tx: &mut TenantTx,
    payslip: &Payslip,
) -> Result<(Vec<PayLine>, BTreeSet<String>), AppError> {
    let corrections = of_payslip(tx, payslip.run_id, payslip.employee_id).await?;
    Ok(match corrections.into_iter().rfind(Stored::stands) {
        Some(correction) => (
            correction.right_lines,
            correction.by_hand.into_iter().collect(),
        ),
        None => (payslip.lines.clone(), BTreeSet::new()),
    })
}

/// `names_of` the lines of a correction with the names of its payslip (T-0280 S2): those frozen on it win, and an allowance
/// the payslip does not have takes the name the company's list has now.
fn with_payslip_names(
    names: &HashMap<String, (String, String)>,
    list: &HashMap<String, PayComponentName>,
    on_payslip: &PayslipNames,
) -> HashMap<String, (String, String)> {
    let mut names: HashMap<String, (String, String)> = names
        .iter()
        .map(|(code, today)| {
            let then = name_then(code, on_payslip.words, today.clone());
            (code.clone(), then)
        })
        .collect();
    let added = list
        .values()
        .filter(|name| !on_payslip.codes.contains(&name.code));
    names.extend(added.chain(&on_payslip.frozen).map(|name| {
        let both = (name.name_ar.clone(), name.name_en.clone());
        (name.code.clone(), both)
    }));
    names
}

/// The codes on the lines of a payslip, the allowance names frozen on it, and the words it is printed with.
struct PayslipNames {
    codes: Vec<String>,
    frozen: Vec<PayComponentName>,
    words: u8,
}

impl Default for PayslipNames {
    fn default() -> Self {
        PayslipNames {
            codes: Vec::new(),
            frozen: Vec::new(),
            words: PRINTED_WORDS,
        }
    }
}

/// [`PayslipNames`] of the corrected payslips, by run and employee.
async fn payslip_names(
    tx: &mut TenantTx,
    stored: &[Stored],
) -> Result<HashMap<(Uuid, Uuid), PayslipNames>, AppError> {
    let runs: Vec<Uuid> = stored.iter().map(|c| c.run_id).collect();
    let employees: Vec<Uuid> = stored.iter().map(|c| c.employee_id).collect();
    type Row = (
        Uuid,
        Uuid,
        Vec<String>,
        sqlx::types::Json<Vec<PayComponentName>>,
        i16,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT p.run_id, p.employee_id, ARRAY(SELECT line ->> 'code' FROM jsonb_array_elements(p.lines) AS line), \
                COALESCE(p.facts -> 'component_names', '[]'::jsonb), \
                COALESCE((p.facts ->> 'words')::smallint, 0::smallint) \
         FROM payroll_payslips p \
         WHERE p.tenant_id = $1 \
           AND (p.run_id, p.employee_id) IN (SELECT * FROM UNNEST($2::uuid[], $3::uuid[]))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&runs)
    .bind(&employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the names on corrected payslips"))?;
    Ok(rows
        .into_iter()
        .map(|(run, employee, codes, frozen, words)| {
            let names = PayslipNames {
                codes,
                frozen: frozen.0,
                words: u8::try_from(words).unwrap_or(PRINTED_WORDS),
            };
            ((run, employee), names)
        })
        .collect())
}

/// A correction before it is stored.
struct Built {
    seq: i32,
    wrong: Vec<PayLine>,
    right: Vec<PayLine>,
    by_hand: BTreeSet<String>,
    monthly_wage: Option<i64>,
    late_minutes_changed: bool,
    overtime_by_hand: Option<OutsideRunAmount>,
    overtime_by_hand_changed: bool,
    /// See [`PayslipCorrectionPreview::insurance_fact_changed`].
    insurance_fact_changed: bool,
    /// The facts of the right side.
    insured: Option<Insured>,
    attendance: PayslipCorrectionAttendance,
    figures: PayslipCorrectionFigures,
    /// What the days and hours of the month are priced from after it, when the month was worked out again.
    rates: Option<RaisedRates>,
    /// It keeps no rates and changes the days by hand beside which a changed day of the month is priced.
    moves_days_beside: bool,
}

impl Built {
    fn changed(&self) -> bool {
        self.figures
            .lines
            .iter()
            .any(PayslipCorrectionLine::changed)
    }

    /// One text for what is shown: the place in the row of corrections and every line of both sides.
    fn check(&self) -> Result<String, AppError> {
        let outside = &self.attendance.days_settled_outside;
        let shown = serde_json::to_vec(&(self.seq, &self.wrong, &self.right, outside))
            .map_err(|_| AppError::internal())?;
        let digest = ring::digest::digest(&ring::digest::SHA256, &shown);
        Ok(digest
            .as_ref()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect())
    }
}

/// The full monthly wage a correction that starts from what was paid adds days with. A correction keeps only the wage of the
/// days taken off, which a formula can make lower than the full one: then it is not known, unless nothing was reduced.
async fn full_wage_of(
    tx: &mut TenantTx,
    run_id: Uuid,
    payslip: &Payslip,
    standing: Option<&Stored>,
) -> Result<Option<i64>, AppError> {
    let employment = payslip.facts.employment.as_ref();
    let paid = employment.map(|e| e.monthly_wage);
    let wage = match standing {
        None => paid,
        Some(correction) => {
            let kept = correction.monthly_wage;
            let not_reduced = employment.is_some_and(|e| e.days_wage.is_none());
            if (not_reduced && kept == paid) || !has_formulas(tx, run_id).await? {
                kept
            } else {
                None
            }
        }
    };
    Ok(wage.filter(|wage| *wage > 0))
}

/// What a day is added with in a month whose pay changed inside it: the highest wage of its stretches. They are known from the
/// payslip alone; a correction keeps only the wage of the days taken off, so after one it is not known.
fn highest_wage_of(payslip: &Payslip, standing: Option<&Stored>) -> Option<i64> {
    let used = payslip.facts.attendance.as_ref();
    let rates = used.and_then(|used| used.rates.as_ref());
    let stretches = rates.filter(|_| standing.is_none())?.stretches.iter();
    stretches.map(|one| one.monthly_wage).max()
}

/// What a day of each item is priced from, as the payslip used it. Another correction may have read other amounts since: then it
/// is known only when nothing of the month is priced so, or when the wage is still the one of the payslip.
fn item_bases_of(
    payslip: &Payslip,
    standing: Option<&Stored>,
) -> Option<BTreeMap<String, ItemBase>> {
    let rates = payslip
        .facts
        .attendance
        .as_ref()
        .and_then(|used| used.rates.as_ref());
    let mut bases = rates.map(|rates| rates.bases.clone()).unwrap_or_default();
    // Nobody types days of overtime.
    bases.remove(OVERTIME);
    let wage = payslip
        .facts
        .employment
        .as_ref()
        .map(Employment::wage_of_days);
    let same = standing.is_none_or(|correction| correction.monthly_wage == wage);
    (bases.is_empty() || same).then_some(bases)
}

/// Was the run calculated with a formula of an allowance?
async fn has_formulas(tx: &mut TenantTx, run_id: Uuid) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT COALESCE(item_rules - $3::text[], '{}'::jsonb) <> '{}'::jsonb FROM payroll_runs \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(&BASE_ITEMS[..])
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read whether a run has formulas"))
}

/// The overtime of the month that is paid by hand.
fn overtime_by_hand(outside: &[OutsideRunAmount]) -> Option<&OutsideRunAmount> {
    outside.iter().find(|one| one.code == OVERTIME)
}

/// What a correction of this payslip from the data of today would move in the days and minutes that are taken off, halalas: below zero =
/// taken from him. None where it is refused. Nothing is stored, and no permission is checked.
pub(crate) async fn days_off_moved(
    module: &Payroll,
    tx: &mut TenantTx,
    run_id: Uuid,
    employee_id: Uuid,
) -> Result<Option<i64>, AppError> {
    let run = runs::load(tx, run_id)
        .await?
        .ok_or_else(AppError::internal)?;
    let payslip = payslip_of(tx, run_id, employee_id)
        .await?
        .ok_or_else(AppError::internal)?;
    let draft = PayslipCorrectionDraft::default();
    let built = match build(module, tx, &run, &payslip, &draft).await {
        Ok(built) => built,
        Err(error) if error.code == ErrorCode::Conflict => return Ok(None),
        Err(error) => return Err(error),
    };
    let taken_off = |line: &&PayslipCorrectionLine| {
        let code = line.code.as_str();
        line.kind == LineKind::Deduction
            && (UNPAID_DAYS.contains(&code) || [LATE, EARLY_LEAVE, SHORT_HOURS].contains(&code))
    };
    let lines = built.figures.lines.iter().filter(taken_off);
    Ok(Some(lines.map(|line| line.difference.halalas()).sum()))
}

async fn build(
    module: &Payroll,
    tx: &mut TenantTx,
    run: &PayrollRun,
    payslip: &Payslip,
    draft: &PayslipCorrectionDraft,
) -> Result<Built, AppError> {
    let before = of_payslip(tx, run.id, payslip.employee_id).await?;
    let seq = before.last().map_or(1, |c| c.seq + 1);
    let standing = before.iter().rfind(|c| c.stands());
    let base: &[PayLine] = standing.map_or(payslip.lines.as_slice(), |c| c.right_lines.as_slice());
    let used = payslip.facts.attendance.as_ref();
    let versions: Vec<Uuid> = used
        .into_iter()
        .flat_map(|attendance| &attendance.sheets)
        .filter_map(|sheet| sheet.version_id)
        .collect();
    // Also of a sheet that was not confirmed when the run was sent: what it says comes as differences (T-0288 S2d).
    let from_sheet = used.is_some_and(|attendance| !attendance.sheets.is_empty());
    let (typed, mut by_hand) = read_draft(draft, base, from_sheet)?;
    // All his overtime is paid by hand: an hour typed here would be paid again, with the salary.
    let hand = overtime_by_hand(&payslip.facts.outside_run);
    let all_by_hand = hand.is_some() && base.iter().all(|line| line.code != OVERTIME);
    if all_by_hand && typed.contains_key(OVERTIME) {
        return Err(conflict(
            "The overtime of this month is paid by hand, outside the payroll run. A correction changes only what was paid with the salary.",
            "draft.lines",
            crate::entry_ways::WAY_NOT_ALLOWED,
        ));
    }
    by_hand.extend(standing.into_iter().flat_map(|c| c.by_hand.iter().cloned()));

    let mut monthly_wage = match standing {
        Some(correction) => correction.monthly_wage,
        None => payslip
            .facts
            .employment
            .as_ref()
            .map(Employment::wage_of_days),
    }
    .filter(|wage| *wage > 0);
    // Days of a month whose pay changed inside it have no one price, whether its payslip or a correction paid the change: only
    // the month calculated again knows what a day taken off costs (T-0280 S7).
    let one_month_wage = !base.iter().any(|line| calc::is_salary_change(&line.code));
    // Nor has a day taken off where some of the days it counted are of the month before and had another pay (T-0288).
    let rates = used.and_then(|attendance| attendance.rates.as_ref());
    let one_wage = one_month_wage && rates.is_none_or(|rates| rates.before_month.is_empty());
    let mut full_wage = if one_month_wage {
        full_wage_of(tx, run.id, payslip, standing).await?
    } else {
        highest_wage_of(payslip, standing)
    };
    let mut late_minutes_changed = false;
    let mut overtime_by_hand_changed = false;
    let mut today = None;
    let mut stands = by_hand.clone();
    let stood = insured_of(payslip, standing);
    let mut insured = stood;
    let calculated = if draft.start_from.unwrap_or_default() == PayslipCorrectionStart::Data {
        let mut entries = entries_of(tx, run.id).await?;
        entries.extend(crate::trip_pay::carried_by(tx, run.id, payslip.employee_id).await?);
        // As the payslip read it, whatever the company chose since.
        let to = Some(run.period_end.as_naive());
        let basis = Basis::of(run, std::slice::from_ref(payslip), to);
        // Boxed: it is the reading half of a calculation.
        let only = Some(payslip.employee_id);
        let months = Box::pin(months_of(module, tx, run, &entries, basis, only)).await?;
        let person = months.people.into_iter().next().ok_or_else(|| {
            draft_conflict(
                "NOT_IN_RUN",
                "This employee no longer belongs to the legal entity of this run in that month. Start from what was paid.",
            )
        })?;
        if !person.facts.formula_stops.is_empty() {
            return Err(draft_conflict(
                crate::item_rules::FORMULA_STOPPED,
                "A formula cannot be worked out for that month with the data of today. Repair the data, or start from what was paid.",
            ));
        }
        late_minutes_changed = person.facts.late_minutes != payslip.facts.late_minutes;
        insured = Some(Insured {
            regime: person.regime,
            reduction: person.facts.gosi_reduction,
        });
        let mut month = person.month.ok_or_else(|| {
            draft_conflict(
                "NO_CONTRACT",
                "No contract covers that month today. Repair the contract, or start from what was paid.",
            )
        })?;
        // The overtime hour as it was priced, not as the company prices it today (T-0218).
        let of_lines = base.iter().find_map(|l| l.overtime.as_ref());
        if let Some(basis) = of_lines.or_else(|| hand?.overtime.as_ref()) {
            month.overtime_day = basis.day_rule;
            month.overtime_premium_bp = basis.premium_bp;
        }
        // The closed payslip's split stays: a leave approved since moves no money, so it is nothing to correct. One that was
        // taken back is no longer shown (T-0280 S7).
        month.paid_leave_x100 = month.paid_leave_x100.min(calc::shown_leave_x100(base));
        let minutes = overtime_by_hand(&person.facts.outside_run).and_then(|one| one.minutes);
        let now = month.overtime_by_hand(minutes.unwrap_or(0));
        overtime_by_hand_changed = now.map(|line| (line.quantity, line.amount))
            != hand.map(|one| (one.minutes, one.amount));
        apply_to_month(&mut month, &typed);
        // Days by hand that an earlier correction changed and this one leaves: the other days of the month are priced beside those.
        if month.days_off_are_limited()
            && by_hand.contains(WORK_DAYS_DEDUCTED)
            && !typed.contains_key(WORK_DAYS_DEDUCTED)
        {
            month.days_deducted = days_off_by_hand(base);
        }
        if month.days_off_are_limited() && month.days_deducted != days_off_by_hand(base) {
            let keep = draft.keep.as_deref().unwrap_or_default();
            if let Some(index) = keep
                .iter()
                .position(|code| UNPAID_DAYS.contains(&code.as_str()))
            {
                let field = format!("draft.keep[{index}]");
                return Err(invalid(&field, MOVES_WITH_DAYS_BY_HAND));
            }
            // What an earlier correction typed or kept holds as a number of days; their price moves with the days by hand.
            let counted = |code: &str| {
                let held = by_hand.contains(code) && !typed.contains_key(code);
                held.then(|| days_x100(base, LineKind::Deduction, code))
            };
            let absent = counted(ABSENCE).unwrap_or_else(|| month.absent_x100());
            let on_leave = counted(UNPAID_LEAVE).unwrap_or_else(|| month.unpaid_leave_x100());
            if (absent, on_leave) != (month.absent_x100(), month.unpaid_leave_x100()) {
                month.set_days_x100(absent, on_leave);
            }
            // q1100-3: so do the other two codes.
            if let Some(days) = counted(MISSING_PUNCH) {
                month.not_worked_days = days / calc::DAY_X100;
            }
            if by_hand.contains(SICK_LEAVE_REDUCED) && !typed.contains_key(SICK_LEAVE_REDUCED) {
                month.sick_reduced = base
                    .iter()
                    .filter(|line| line.code == SICK_LEAVE_REDUCED)
                    .filter_map(|line| {
                        Some(calc::SickReduction {
                            days: line.quantity?,
                            deducted_bp: line.rate_bp?,
                        })
                    })
                    .collect();
            }
            stands.retain(|code| !UNPAID_DAYS.contains(&code.as_str()));
        }
        if month.overtime_problem(month.overtime_minutes).is_some() {
            return Err(draft_conflict(
                crate::item_rules::FORMULA_STOPPED,
                "The formula of overtime cannot be worked out for these hours. Type other hours, or start from what was paid.",
            ));
        }
        monthly_wage = Some(month.wage_of_days());
        full_wage = Some(month.wage_of_added_days());
        let mut lines = calculate(&month).lines;
        name_lines(&mut lines, &free_names_of(&entries));
        let pay: Vec<(String, i64)> = month
            .components()
            .map(|(code, _)| (code.to_owned(), paid_as(&lines, code)))
            .collect();
        today = Some((RaisedRates::of(&month), pay));
        Some(lines)
    } else {
        None
    };
    let wages = DayWages {
        taken_off: monthly_wage.filter(|_| one_wage),
        added: full_wage,
        bases: item_bases_of(payslip, standing),
        price: run.day_rules.day_price(i64::from(payslip.days_in_period)),
    };
    let mut right = right_lines(base, calculated, &stands, &typed, &wages, from_sheet)?;
    let employee = payslip.employee_id;
    // Where a part of the pay stays as it was paid or was typed, the month is not at the pay of today: what its days were priced
    // from before this correction holds.
    let allowances = crate::components::current_names(tx).await?;
    let mut rates = today
        .filter(|(_, pay)| at_pay_of_today(pay, &right, &allowances))
        .map(|(rates, _)| rates);
    let mut days_settled_outside = Vec::new();
    if let Some(rates) = &mut rates {
        let of_month = run.period_start.as_naive();
        let pay_moves = fixed_pay(base, &allowances) != fixed_pay(&right, &allowances);
        if moves_prices(tx, payslip, rates, pay_moves).await? {
            refuse_day_in_sent_run(tx, employee, &run.month).await?;
            let outside = attendance::sheet::settled_outside(tx, employee, of_month).await?;
            days_settled_outside = outside.into_iter().map(CivilDate::from_naive).collect();
        }
        // What later salaries settled for changed days of the month, at the pay of today: the correction pays the difference, as a
        // salary change does.
        let settled = at_new_pay(tx, employee, of_month, rates)
            .await?
            .map_err(|why| match why {
                NotPriced::Formula => draft_conflict(
                    crate::item_rules::FORMULA_STOPPED,
                    "A formula cannot be worked out for a changed day of that month. Repair the data, or start from what was paid.",
                ),
                NotPriced::NoPayslip => draft_conflict(
                    crate::salary_preview::CHANGED_DAY_UNKNOWN,
                    "A later salary settled a changed day of this month, and the payslip does not name the attendance sheet the day was changed on, so its worth today is not known. Start from what was paid.",
                ),
            })?;
        let moved = crate::salary_preview::changed_days(&run.month, &settled);
        right.extend(moved.into_values().map(|(_, line)| line));
        right.sort_by_key(|line| line.kind);
        overtime_by_hand_changed |= settled
            .iter()
            .any(|one| one.by_hand_before != one.by_hand_now);
        rates.settled = settled
            .into_iter()
            .flat_map(|one| one.difference_ids)
            .collect();
    }
    // Without rates of its own the correction does not price a settled day again, so the days by hand beside it have to stay.
    let moves_days_beside = rates.is_none() && moves_days_by_hand(payslip, base, &right);
    if moves_days_beside {
        refuse_settled_day(tx, employee, &run.month).await?;
    }
    let changed_days = attendance::sheet::differences_of(tx, &versions, employee).await?;
    by_hand.extend(typed.into_keys());
    // Both shares stay, kept by HR or left by a salary change (nobody types a share): the facts behind them stay too.
    if SOCIAL_INSURANCE.iter().all(|code| by_hand.contains(*code)) {
        insured = stood;
    }
    let all: Vec<PayLine> = base.iter().chain(&right).cloned().collect();
    let names = names_on(tx, payslip, &all).await?;
    Ok(Built {
        seq,
        figures: figures(base, &right, &names),
        insurance_fact_changed: stood.is_some()
            && insured != stood
            && insurance_of(base) != insurance_of(&right),
        insured,
        wrong: base.to_vec(),
        right,
        by_hand,
        monthly_wage,
        rates,
        moves_days_beside,
        late_minutes_changed: late_minutes_changed && !from_sheet,
        overtime_by_hand: hand.cloned(),
        overtime_by_hand_changed,
        attendance: PayslipCorrectionAttendance {
            from_sheet,
            differences_waiting: changed_days.waiting,
            differences_added: changed_days.added,
            days_settled_outside,
        },
    })
}

/// A person whose service ended by the last day of the latest closed run with his payslip is in no later run.
pub(crate) async fn waits_for(
    tx: &mut TenantTx,
    employees: &[Uuid],
) -> Result<HashMap<Uuid, PayslipCorrectionWaitsFor>, AppError> {
    let closed: Vec<(Uuid, NaiveDate)> = sqlx::query_as(
        "SELECT p.employee_id, MAX(r.period_end) FROM payroll_payslips p \
         JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id \
         WHERE p.tenant_id = $1 AND p.employee_id = ANY($2) AND r.status NOT IN ('DRAFT', 'CALCULATED') \
         GROUP BY p.employee_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the last closed month of employees"))?;
    let closed: HashMap<Uuid, NaiveDate> = closed.into_iter().collect();
    let people = people::directory::employee_facts_of(tx, employees).await?;
    Ok(people
        .into_iter()
        .map(|person| {
            let left = person
                .end_date
                .zip(closed.get(&person.id))
                .is_some_and(|(end, closed)| end <= *closed);
            let waits = if left {
                PayslipCorrectionWaitsFor::FinalSettlement
            } else {
                PayslipCorrectionWaitsFor::NextRun
            };
            (person.id, waits)
        })
        .collect())
}

/// The run and the payslip to correct: 404 unknown, 409 while the run is not locked, 403 for one's own.
async fn locked_payslip(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    run_id: Uuid,
    employee_id: Uuid,
) -> Result<(PayrollRun, Payslip), AppError> {
    // Its row lock puts the corrections of one run one after the other.
    let run = lock_status(tx, run_id).await?;
    let payslip = payslip_of(tx, run_id, employee_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    if run.status != RunStatus::Locked {
        return Err(conflict(
            "This payroll run is not locked yet: change its entries and calculate it again.",
            "status",
            "NOT_LOCKED",
        ));
    }
    refuse_own(tx, caller, employee_id).await?;
    Ok((run, payslip))
}

pub(crate) async fn payslip_of(
    tx: &mut TenantTx,
    run_id: Uuid,
    employee_id: Uuid,
) -> Result<Option<Payslip>, AppError> {
    let found = payslips_of(tx, run_id, Some(employee_id)).await?;
    Ok(found.into_iter().next())
}

pub(crate) async fn refuse_own(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    employee_id: Uuid,
) -> Result<(), AppError> {
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    if own == Some(employee_id) {
        return Err(AppError {
            code: ErrorCode::Forbidden,
            message: "Somebody else has to do this for your own salary.".to_owned(),
            details: vec![field_error("employee_id", "OWN_PAYSLIP")],
        });
    }
    Ok(())
}

/// Needs `payroll.run.manage`. What [`create`] would store with the same draft. 404 unknown run or no payslip of
/// that employee; 409 `status` NOT_LOCKED, `draft.start_from` NOT_IN_RUN / NO_CONTRACT / WAGE_UNKNOWN, `draft.lines`
/// DAYS_BESIDE_SETTLED_DAY; 403 one's own.
pub async fn preview(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
    employee_id: Uuid,
    draft: &PayslipCorrectionDraft,
) -> Result<PayslipCorrectionPreview, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_MANAGE).await?;
    let (run, payslip) = locked_payslip(&mut tx, caller, run_id, employee_id).await?;
    let built = build(module, &mut tx, &run, &payslip, draft).await?;
    let waits = waits_for(&mut tx, &[employee_id]).await?;
    tx.rollback().await?;
    let difference = built.figures.net_difference.halalas();
    Ok(PayslipCorrectionPreview {
        check: built.check()?,
        changed: built.changed(),
        consent_required: difference < 0,
        waits_for: waits.get(&employee_id).copied().filter(|_| difference != 0),
        attendance: built.attendance,
        late_minutes_changed: built.late_minutes_changed,
        overtime_by_hand: built.overtime_by_hand,
        overtime_by_hand_changed: built.overtime_by_hand_changed,
        insurance_fact_changed: built.insurance_fact_changed,
        figures: built.figures,
    })
}

/// Needs `payroll.run.manage` and `payroll.run.edit_amounts`. Stores the correction the caller saw; later runs that are calculated and not sent
/// are marked `needs_recalculation`. As [`preview`], and: 409 `check` CHANGED (something moved since the preview),
/// `draft` NO_DIFFERENCE, `employee_id` TOO_MANY (100 corrections of one payslip); 400 `reason`, `consent_on`
/// (REQUIRED, NOT_ALLOWED, IN_THE_FUTURE). Sent twice it is stored once: the second finds another check. Audited.
pub async fn create(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    employee_id: Uuid,
    input: &PayslipCorrectionInput,
) -> Result<PayslipCorrection, AppError> {
    let reason = input.reason.trim();
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_MANAGE).await?;
    // s775-1: it moves money, so the right to change amounts too (T-0244 S3).
    caller.require(&mut tx, RUN_EDIT_AMOUNTS).await?;
    if !(10..=500).contains(&reason.chars().count()) {
        return Err(invalid("reason", "OUT_OF_RANGE"));
    }
    let (run, payslip) = locked_payslip(&mut tx, caller, run_id, employee_id).await?;
    // Held before anything is read: a run that is sent meanwhile is seen as sent, and one that was sent before the row is written
    // is sent before its time.
    let later_runs = lock_later_open(&mut tx, run.period_start.as_naive()).await?;
    let built = build(module, &mut tx, &run, &payslip, &input.draft).await?;
    if built.check()? != input.check {
        return Err(conflict(
            "Something changed since you looked: look at the figures again.",
            "check",
            "CHANGED",
        ));
    }
    if !built.changed() {
        return Err(conflict(
            "What was paid and what is right are the same.",
            "draft",
            "NO_DIFFERENCE",
        ));
    }
    if built.seq > MAX_CORRECTIONS {
        return Err(conflict(
            "This payslip has been corrected too often.",
            "employee_id",
            "TOO_MANY",
        ));
    }
    let difference = built.figures.net_difference.halalas();
    let consent_problem = match input.consent_on {
        None if difference < 0 => Some("REQUIRED"),
        Some(_) if difference >= 0 => Some("NOT_ALLOWED"),
        Some(day) if day.as_naive() > module.today() => Some("IN_THE_FUTURE"),
        _ => None,
    };
    if let Some(code) = consent_problem {
        return Err(invalid("consent_on", code));
    }
    let id = insert(&mut tx, caller, (run_id, employee_id), &built, input).await?;
    if difference != 0 || built.rates.is_some() || built.moves_days_beside {
        for later in later_runs {
            if covers(&mut tx, later.id, employee_id).await? {
                mark_stale(&mut tx, &later).await?;
            }
        }
    }
    let changed: Vec<&str> = built
        .figures
        .lines
        .iter()
        .filter(|l| l.difference.halalas() != 0)
        .map(|l| l.code.as_str())
        .collect();
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: CORRECTION_CREATED,
            entity_type: "payroll_payslip_correction",
            entity_id: Some(id),
            before: None,
            after: Some(json!({
                "run_id": run_id, "employee_id": employee_id, "seq": built.seq, "codes": changed,
                "net_difference": difference,
                "employer_difference": built.figures.employer_difference,
                "start_from": input.draft.start_from.unwrap_or_default(),
                "insurance_fact_changed": built.insurance_fact_changed,
                "consent_on": input.consent_on,
            })),
        },
    )
    .await?;
    let view = view_of(module, &mut tx, id).await?;
    tx.commit().await?;
    Ok(view)
}

async fn insert(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    (run_id, employee_id): (Uuid, Uuid),
    built: &Built,
    input: &PayslipCorrectionInput,
) -> Result<Uuid, AppError> {
    let json = |lines: &[PayLine]| serde_json::to_value(lines).map_err(|_| AppError::internal());
    let by_hand: Vec<String> = built.by_hand.iter().cloned().collect();
    sqlx::query_scalar(
        "INSERT INTO payroll_payslip_corrections (tenant_id, run_id, employee_id, seq, wrong_lines, right_lines, \
         by_hand, monthly_wage, net_difference, employer_difference, reason, consent_on, created_by_membership_id, \
         attendance_rates, insurance_fact_changed, gosi_regime, gosi_reduction) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(employee_id)
    .bind(built.seq)
    .bind(json(&built.wrong)?)
    .bind(json(&built.right)?)
    .bind(by_hand)
    .bind(built.monthly_wage)
    .bind(built.figures.net_difference.halalas())
    .bind(built.figures.employer_difference.halalas())
    .bind(input.reason.trim())
    .bind(input.consent_on.map(|day| day.as_naive()))
    .bind(caller.principal.membership_id)
    .bind(built.rates.as_ref().map(sqlx::types::Json))
    .bind(built.insurance_fact_changed)
    .bind(built.insured.map(|one| one.regime.db_value()))
    .bind(built.insured.and_then(|one| one.reduction).map(GosiReduction::db_value))
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("insert payslip correction"))
}

/// A released court hold ([`crate::holds`], T-0244): what it kept back of the LOCKED payslip of `run` comes back as a
/// correction of that payslip, its standing lines less the SALARY_HELD line. The next run pays it as any correction
/// (CORRECTION_ADDED naming the month), once. Returns what is given back: 0 when nothing was kept, or when a correction
/// gave it back already. The caller has held the later open runs ([`lock_later_open`]) and marks them afterwards.
pub(crate) async fn give_back_held(
    tx: &mut TenantTx,
    run: &PayrollRun,
    employee_id: Uuid,
    reason: &str,
    by: Uuid,
) -> Result<i64, AppError> {
    let Some(payslip) = payslip_of(tx, run.id, employee_id).await? else {
        return Ok(0);
    };
    let before = of_payslip(tx, run.id, employee_id).await?;
    let standing = before.iter().rfind(|c| c.stands());
    let base: &[PayLine] = standing.map_or(payslip.lines.as_slice(), |c| c.right_lines.as_slice());
    let held = held_in(base);
    if held <= 0 {
        return Ok(0);
    }
    let insured = insured_of(&payslip, standing);
    let Some(seq) = next_seq(&before) else {
        return Err(conflict(
            &format!("The payslip of {} has been corrected too often.", run.month),
            "status",
            "TOO_MANY_CORRECTIONS",
        ));
    };
    let right: Vec<PayLine> = base.iter().filter(|l| !is_held(l)).cloned().collect();
    let by_hand: Vec<String> = standing.map(|c| c.by_hand.clone()).unwrap_or_default();
    let monthly_wage = match standing {
        Some(correction) => correction.monthly_wage,
        None => payslip
            .facts
            .employment
            .as_ref()
            .map(Employment::wage_of_days),
    }
    .filter(|wage| *wage > 0);
    let json = |lines: &[PayLine]| serde_json::to_value(lines).map_err(|_| AppError::internal());
    sqlx::query(
        "INSERT INTO payroll_payslip_corrections (tenant_id, run_id, employee_id, seq, wrong_lines, right_lines, \
         by_hand, monthly_wage, net_difference, employer_difference, reason, created_by_membership_id, \
         gosi_regime, gosi_reduction) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 0, $10, $11, $12, $13)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run.id)
    .bind(employee_id)
    .bind(seq)
    .bind(json(base)?)
    .bind(json(&right)?)
    .bind(by_hand)
    .bind(monthly_wage)
    .bind(held)
    .bind(reason)
    .bind(by)
    .bind(insured.map(|one| one.regime.db_value()))
    .bind(insured.and_then(|one| one.reduction).map(GosiReduction::db_value))
    .execute(&mut **tx)
    .await
    .map_err(query_failed("give back a held salary"))?;
    Ok(held)
}

/// A SALARY_HELD deduction line of a court hold ([`crate::holds`]).
fn is_held(line: &PayLine) -> bool {
    line.code == crate::holds::LINE_CODE && line.kind == LineKind::Deduction
}

/// What a court hold kept back in `lines`.
fn held_in(lines: &[PayLine]) -> i64 {
    lines.iter().filter(|l| is_held(l)).map(|l| l.amount).sum()
}

/// The number of the next correction of a payslip that has `before`; None once it has [`MAX_CORRECTIONS`].
fn next_seq(before: &[Stored]) -> Option<i32> {
    let seq = before.last().map_or(1, |c| c.seq + 1);
    (seq <= MAX_CORRECTIONS).then_some(seq)
}

/// What a salary change (T-0280 S7) owes for the payslip of one LOCKED run.
pub(crate) struct RaisedPayslip<'a> {
    pub run: &'a PayrollRun,
    pub employee_id: Uuid,
    /// Its standing lines ([`standing_lines`]) and the same month at the new pay.
    pub wrong: &'a [PayLine],
    pub right: &'a [PayLine],
    /// What the days and hours of the month are priced from now, with the differences `parts` prices again.
    pub rates: &'a RaisedRates,
    /// Together the difference of the two sides, 0 or more.
    pub parts: &'a [SalaryPartOwed],
    pub insurable_wage_before: Option<Money>,
    pub insurable_wage_now: Option<Money>,
    /// His overtime that was paid by hand, when the new pay moves it.
    pub outside_run: Option<OutsideRunDifference>,
}

/// Stores what the salary change `change_id` from `from` on owes for a closed month as a correction of its payslip: the next
/// run pays it, and a later correction starts from the new pay. Social insurance stays as it was paid, here and in every
/// later correction: what the raise means for it is reported by hand. The caller holds the run. Returns the correction's id;
/// 409 `effective_from` TOO_MANY_CORRECTIONS.
pub(crate) async fn record_raise(
    tx: &mut TenantTx,
    month: &RaisedPayslip<'_>,
    (change_id, from): (Uuid, CivilDate),
    by: Uuid,
) -> Result<Uuid, AppError> {
    let before = of_payslip(tx, month.run.id, month.employee_id).await?;
    let Some(seq) = next_seq(&before) else {
        return Err(conflict(
            &format!(
                "The payslip of {} has been corrected too often.",
                month.run.month
            ),
            "effective_from",
            "TOO_MANY_CORRECTIONS",
        ));
    };
    let net = |lines: &[PayLine]| sum(lines, LineKind::Earning) - sum(lines, LineKind::Deduction);
    let difference = net(month.right) - net(month.wrong);
    // What was shown, what is stored and what a run will print are one amount, or nothing is saved.
    if difference != parts_total(month.parts) {
        return Err(AppError::internal());
    }
    let standing = before.iter().rfind(|c| c.stands());
    // The shares stay as they are, so the facts they were calculated with do too (q0162-4).
    let payslip = payslip_of(tx, month.run.id, month.employee_id).await?;
    let insured = payslip.and_then(|payslip| insured_of(&payslip, standing));
    let mut by_hand: BTreeSet<String> = standing
        .into_iter()
        .flat_map(|c| c.by_hand.iter().cloned())
        .collect();
    by_hand.extend(SOCIAL_INSURANCE.map(str::to_owned));
    let by_hand: Vec<String> = by_hand.into_iter().collect();
    let json = |lines: &[PayLine]| serde_json::to_value(lines).map_err(|_| AppError::internal());
    sqlx::query_scalar(
        "INSERT INTO payroll_payslip_corrections (tenant_id, run_id, employee_id, seq, wrong_lines, right_lines, \
         by_hand, monthly_wage, net_difference, employer_difference, reason, created_by_membership_id, \
         contract_pay_change_id, salary_parts, insurable_wage_before, insurable_wage_now, attendance_rates, \
         outside_run_minutes, outside_run_before, outside_run_now, gosi_regime, gosi_reduction) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 0, $10, $11, $12, $13, $14, $15, $16, \
                 $17, $18, $19, $20, $21) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(month.run.id)
    .bind(month.employee_id)
    .bind(seq)
    .bind(json(month.wrong)?)
    .bind(json(month.right)?)
    .bind(by_hand)
    .bind(Some(month.rates.wage_of_days()).filter(|wage| *wage > 0))
    .bind(difference)
    // The reason of the change itself is for the people of payroll; this text is printed for the employee.
    .bind(format!(
        "تغيير الراتب من {from} (Salary change from {from})"
    ))
    .bind(by)
    .bind(change_id)
    .bind(sqlx::types::Json(month.parts))
    .bind(month.insurable_wage_before.map(Money::halalas))
    .bind(month.insurable_wage_now.map(Money::halalas))
    .bind(sqlx::types::Json(month.rates))
    .bind(month.outside_run.map(|hours| hours.minutes))
    .bind(month.outside_run.map(|hours| hours.before.halalas()))
    .bind(month.outside_run.map(|hours| hours.now.halalas()))
    .bind(insured.map(|one| one.regime.db_value()))
    .bind(insured.and_then(|one| one.reduction).map(GosiReduction::db_value))
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("record what a salary change owes"))
}

/// The first days of the salary changes that left a difference for a payslip of `run_id`, and whether a locked run settled it
/// (or it was taken back, or there was nothing to pay).
pub(crate) async fn raises_of_run(
    tx: &mut TenantTx,
    run_id: Uuid,
) -> Result<Vec<(NaiveDate, bool)>, AppError> {
    sqlx::query_as(
        "SELECT ch.effective_from, bool_and(c.cancelled_at IS NOT NULL OR (c.net_difference = 0 AND c.outside_run_now IS NULL) OR EXISTS ( \
             SELECT 1 FROM payroll_payslips p JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id \
             CROSS JOIN LATERAL jsonb_array_elements(p.lines || COALESCE(p.facts->'outside_run', '[]'::jsonb)) AS l(line) \
             WHERE p.tenant_id = c.tenant_id AND p.employee_id = c.employee_id AND r.status = 'LOCKED' \
               AND l.line->'correction'->>'id' = c.id::text)) \
         FROM payroll_payslip_corrections c \
         JOIN contract_pay_changes ch ON ch.tenant_id = c.tenant_id AND ch.id = c.contract_pay_change_id \
         WHERE c.tenant_id = $1 AND c.run_id = $2 GROUP BY ch.effective_from ORDER BY ch.effective_from",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the salary changes behind corrections"))
}

/// What [`give_back_held`] would do with the payslip of `run_id` now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct HeldToGiveBack {
    /// What the hold kept back of its standing lines (the last correction that stands, else the payslip); 0 without a
    /// payslip, and once a give-back returned it.
    pub amount: i64,
    /// The payslip has [`MAX_CORRECTIONS`] corrections already: [`give_back_held`] would refuse it
    /// (TOO_MANY_CORRECTIONS) when `amount` > 0.
    pub too_many: bool,
}

/// [`give_back_held`] read only: what it would give back of the payslip of `run_id`, and whether it would refuse.
pub(crate) async fn held_to_give_back(
    tx: &mut TenantTx,
    run_id: Uuid,
    employee_id: Uuid,
) -> Result<HeldToGiveBack, AppError> {
    let Some(payslip) = payslip_of(tx, run_id, employee_id).await? else {
        return Ok(HeldToGiveBack {
            amount: 0,
            too_many: false,
        });
    };
    let before = of_payslip(tx, run_id, employee_id).await?;
    let standing = before.iter().rfind(|c| c.stands());
    let amount = held_in(standing.map_or(payslip.lines.as_slice(), |c| c.right_lines.as_slice()));
    Ok(HeldToGiveBack {
        amount,
        too_many: next_seq(&before).is_none(),
    })
}

/// The run `run_id` has a payslip of the employee.
pub(crate) async fn covers(
    tx: &mut TenantTx,
    run_id: Uuid,
    employee_id: Uuid,
) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_payslips WHERE tenant_id = $1 AND run_id = $2 AND employee_id = $3)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(employee_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check for a payslip in a run"))
}

/// Needs `payroll.run.manage` and `payroll.run.edit_amounts`. Closes a correction without a run. MISTAKE: only the last one of a payslip, and only
/// while no sent, approved or locked run has a part of it or settled a changed day of the month at its pay (409 `status` DAY_PRICED
/// with `priced_month:<YYYY-MM>`). FINAL_SETTLEMENT: only when he has left and something is
/// still owed, or hours that are paid by hand are not named by a locked run; what locked runs settled stays settled. 404 unknown; 403 one's own payslip; 409 `status` CANCELLED
/// (closed already) / IN_SENT_RUN, `seq` LATER_CORRECTION, `reason` NOT_LEFT / NOTHING_OWED. A calculated run that
/// has it is marked `needs_recalculation`. Audited.
pub async fn cancel(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    reason: PayslipCorrectionCancelReason,
) -> Result<PayslipCorrection, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_MANAGE).await?;
    // s775-1: it moves money, so the right to change amounts too (T-0244 S3).
    caller.require(&mut tx, RUN_EDIT_AMOUNTS).await?;
    let found = by_id(&mut tx, id).await?;
    refuse_own(&mut tx, caller, found.employee_id).await?;
    lock_status(&mut tx, found.run_id).await?;
    // No later run can be calculated or sent from here on: what they have of it is final for us.
    let later = lock_later_open(&mut tx, found.month_start).await?;
    let all = of_payslip(&mut tx, found.run_id, found.employee_id).await?;
    let now = all
        .iter()
        .find(|c| c.id == id)
        .ok_or_else(AppError::not_found)?;
    if now.cancelled_at.is_some() {
        return Err(conflict(
            "This correction is closed already.",
            "status",
            "CANCELLED",
        ));
    }
    let mistake = reason == PayslipCorrectionCancelReason::Mistake;
    let starts_from_it = |c: &Stored| c.seq > now.seq && c.stands();
    if mistake && all.iter().any(starts_from_it) {
        return Err(conflict(
            "A later correction starts from this one: take that one back first.",
            "seq",
            "LATER_CORRECTION",
        ));
    }
    let held = settlements_of(&mut tx, &[id], &[found.employee_id])
        .await?
        .remove(&id)
        .unwrap_or_default();
    // A locked run is final: a mistake cannot undo it, and a final settlement adds the rest to it.
    let in_the_way = |s: &PayslipCorrectionSettlement| match s.run_status {
        RunStatus::Draft | RunStatus::Calculated | RunStatus::Skipped => false,
        RunStatus::Reviewed | RunStatus::Approved => true,
        RunStatus::Locked => mistake,
    };
    if held.iter().any(in_the_way) {
        return Err(conflict(
            "A payroll run that was sent, approved or locked has a part of this correction. Make a new correction instead.",
            "status",
            "IN_SENT_RUN",
        ));
    }
    let priced = if mistake {
        let payslip = payslip_of(&mut tx, found.run_id, found.employee_id)
            .await?
            .ok_or_else(AppError::internal)?;
        runs_priced_by(&mut tx, &payslip, now, &month_text(found.month_start)).await?
    } else {
        Vec::new()
    };
    if !mistake {
        let waits = waits_for(&mut tx, &[found.employee_id]).await?;
        let left = waits.get(&found.employee_id);
        if left != Some(&PayslipCorrectionWaitsFor::FinalSettlement) {
            return Err(conflict(
                "This employee has not left: the next payroll run settles the difference.",
                "reason",
                "NOT_LEFT",
            ));
        }
        // Hours that are paid by hand are open until a locked run named them: the final settlement takes them over as well.
        let status = status_of(now.net_difference, now.by_hand_moves(), None, &held).0;
        if status == PayslipCorrectionStatus::Settled {
            return Err(conflict(
                "Nothing of this correction is owed any more.",
                "reason",
                "NOTHING_OWED",
            ));
        }
    }
    for run in &later {
        if held.iter().any(|s| s.run_id == run.id) || priced.contains(&run.id) {
            mark_stale(&mut tx, run).await?;
        }
    }
    sqlx::query(
        "UPDATE payroll_payslip_corrections SET cancelled_at = now(), cancel_reason = $3 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(reason.db_value())
    .execute(&mut *tx)
    .await
    .map_err(query_failed("cancel payslip correction"))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: CORRECTION_CANCELLED,
            entity_type: "payroll_payslip_correction",
            entity_id: Some(id),
            before: Some(json!({ "cancelled": false })),
            after: Some(json!({
                "cancelled": true, "reason": reason, "net_difference": found.net_difference,
            })),
        },
    )
    .await?;
    let view = view_of(module, &mut tx, id).await?;
    tx.commit().await?;
    Ok(view)
}

// --- reading --------------------------------------------------------------------------------------

/// Needs `payroll.run.read`. The corrections of one payslip, the first one first, the cancelled ones too. 404 unknown
/// run or no payslip of that employee.
pub async fn list(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
    employee_id: Uuid,
) -> Result<PayslipCorrectionList, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_READ).await?;
    if !covers(&mut tx, run_id, employee_id).await? {
        return Err(AppError::not_found());
    }
    let stored = of_payslip(&mut tx, run_id, employee_id).await?;
    let items = views(module, &mut tx, stored).await?;
    tx.commit().await?;
    Ok(PayslipCorrectionList { items })
}

/// Needs `payroll.run.read`. Every correction of the company that locked runs have not settled in full, the oldest month
/// first (at most 1000): nobody with a difference is forgotten, also when he has left.
pub async fn open(
    module: &Payroll,
    caller: &Caller<'_>,
) -> Result<PayslipCorrectionList, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_READ).await?;
    let rows = sqlx::query(concat!(
        "SELECT ",
        correction_columns!(),
        "WHERE c.tenant_id = $1 AND c.cancelled_at IS NULL AND (abs(c.net_difference) > COALESCE(( \
               SELECT SUM((l.line->>'amount')::bigint) FROM payroll_payslips p \
               JOIN payroll_runs s ON s.tenant_id = p.tenant_id AND s.id = p.run_id AND s.status = 'LOCKED' \
               CROSS JOIN LATERAL jsonb_array_elements(p.lines) AS l(line) \
               WHERE p.tenant_id = c.tenant_id AND p.employee_id = c.employee_id \
                 AND l.line->'correction'->>'id' = c.id::text), 0) \
             OR (c.outside_run_now IS NOT NULL AND NOT EXISTS ( \
               SELECT 1 FROM payroll_payslips p \
               JOIN payroll_runs s ON s.tenant_id = p.tenant_id AND s.id = p.run_id AND s.status = 'LOCKED' \
               CROSS JOIN LATERAL jsonb_array_elements(p.lines || COALESCE(p.facts->'outside_run', '[]'::jsonb)) AS l(line) \
               WHERE p.tenant_id = c.tenant_id AND p.employee_id = c.employee_id \
                 AND l.line->'correction'->>'id' = c.id::text))) \
         ORDER BY r.period_start, c.created_at, c.id LIMIT 1000"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list open payslip corrections"))?;
    let stored = decoded(&rows)?;
    let items = views(module, &mut tx, stored).await?;
    tx.commit().await?;
    Ok(PayslipCorrectionList { items })
}

async fn view_of(
    module: &Payroll,
    tx: &mut TenantTx,
    id: Uuid,
) -> Result<PayslipCorrection, AppError> {
    let stored = by_id(tx, id).await?;
    let mut views = views(module, tx, vec![stored]).await?;
    views.pop().ok_or_else(AppError::internal)
}

async fn views(
    module: &Payroll,
    tx: &mut TenantTx,
    stored: Vec<Stored>,
) -> Result<Vec<PayslipCorrection>, AppError> {
    let ids: Vec<Uuid> = stored.iter().map(|c| c.id).collect();
    let employees: BTreeSet<Uuid> = stored.iter().map(|c| c.employee_id).collect();
    let employees: Vec<Uuid> = employees.into_iter().collect();
    let mut settlements = settlements_of(tx, &ids, &employees).await?;
    let waits = waits_for(tx, &employees).await?;
    let refs: BTreeSet<Uuid> = stored
        .iter()
        .flat_map(|c| [c.employee_id, c.created_by])
        .collect();
    let refs: Vec<Uuid> = refs.into_iter().collect();
    let org = module.attendance.approvals.org.clone();
    let people = org.names(tx, &refs).await?;
    let all: Vec<PayLine> = stored
        .iter()
        .flat_map(|c| c.wrong_lines.iter().chain(&c.right_lines))
        .cloned()
        .collect();
    let names = names_of(tx, &all).await?;
    let list = crate::components::current_names(tx).await?;
    let on_payslips = payslip_names(tx, &stored).await?;
    let no_payslip = PayslipNames::default();
    stored
        .into_iter()
        .map(|c| {
            let settlements = settlements.remove(&c.id).unwrap_or_default();
            let (status, owed) = status_of(
                c.net_difference,
                c.by_hand_moves(),
                c.cancel_reason,
                &settlements,
            );
            let employee = people.get(&c.employee_id).cloned();
            let on_payslip = on_payslips.get(&(c.run_id, c.employee_id));
            let on_payslip = on_payslip.unwrap_or(&no_payslip);
            let names = with_payslip_names(&names, &list, on_payslip);
            Ok(PayslipCorrection {
                id: c.id,
                run_id: c.run_id,
                month: month_text(c.month_start),
                employee: employee.ok_or_else(AppError::internal)?,
                seq: c.seq,
                status,
                figures: figures(&c.wrong_lines, &c.right_lines, &names),
                insurance_fact_changed: c.insurance_fact_changed,
                still_owed: Money::from_halalas(owed),
                waits_for: waits.get(&c.employee_id).copied().filter(|_| {
                    use PayslipCorrectionStatus::{Cancelled, Settled};
                    !matches!(status, Cancelled | Settled)
                }),
                settlements,
                reason: c.reason,
                consent_on: c.consent_on.map(CivilDate::from_naive),
                created_by: people.get(&c.created_by).cloned(),
                created_at: Timestamp::from_datetime(c.created_at),
                cancelled_at: c.cancelled_at.map(Timestamp::from_datetime),
                cancel_reason: c.cancel_reason,
                salary_change: c.salary_change,
            })
        })
        .collect()
}

/// (status, what locked runs have not settled). `by_hand`: it names hours that are paid by hand.
fn status_of(
    net_difference: i64,
    by_hand: bool,
    closed: Option<PayslipCorrectionCancelReason>,
    settlements: &[PayslipCorrectionSettlement],
) -> (PayslipCorrectionStatus, i64) {
    match closed {
        Some(PayslipCorrectionCancelReason::Mistake) => {
            return (PayslipCorrectionStatus::Cancelled, 0);
        }
        Some(PayslipCorrectionCancelReason::FinalSettlement) => {
            return (PayslipCorrectionStatus::Settled, 0);
        }
        None => {}
    }
    let is_locked = |s: &PayslipCorrectionSettlement| s.run_status == RunStatus::Locked;
    let locked: i64 = settlements
        .iter()
        .filter(|s| is_locked(s))
        .map(|s| s.amount.halalas())
        .sum();
    let owed = (net_difference.abs() - locked).max(0);
    // Hours that are paid by hand wait for the run that names them, also when nothing else is owed.
    let named = !by_hand || settlements.iter().any(is_locked);
    let status = if owed == 0 && named {
        PayslipCorrectionStatus::Settled
    } else if settlements.iter().any(|s| !is_locked(s)) {
        PayslipCorrectionStatus::InRun
    } else {
        PayslipCorrectionStatus::Waiting
    };
    (status, owed)
}

/// Needs `payroll.run.read`. The paper of a correction (A4 PDF): paid, right, difference, reason, who settles it,
/// places to sign. 404 unknown. Audited, as a payslip.
pub async fn pdf(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    language: PayslipLanguage,
) -> Result<PayslipPdf, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_READ).await?;
    let correction = view_of(module, &mut tx, id).await?;
    let run = runs::load(&mut tx, correction.run_id)
        .await?
        .ok_or_else(AppError::internal)?;
    let payslip = payslip_of(&mut tx, run.id, correction.employee.id)
        .await?
        .ok_or_else(AppError::internal)?;
    let header = crate::payslip_pdf::full_header(&mut tx, &payslip, &run).await?;
    tx.commit().await?;
    // No connection is held while it is typeset, and only a paper that was made is audited (T-0156).
    let inputs = correction_pdf::inputs(&correction, &header, language, module.today());
    let bytes = correction_pdf::render(inputs).await?;
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: CORRECTION_DOWNLOADED,
            entity_type: "payroll_payslip_correction",
            entity_id: Some(id),
            before: None,
            after: Some(json!({ "run_id": run.id, "language": language })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(PayslipPdf {
        file_name: format!(
            "payslip-correction-{}-{}.pdf",
            correction.month,
            correction_pdf::reference(id)
        ),
        bytes,
    })
}

/// Days typed in a correction, for [`crate::saved_amounts`].
#[cfg(test)]
pub(crate) fn saved_examples() -> Vec<String> {
    use crate::saved_amounts::base_of;
    let mut rows = Vec::new();
    for (name, bases) in [
        ("full wage", BTreeMap::new()),
        (
            "base",
            BTreeMap::from([(ABSENCE.to_owned(), base_of(7_000))]),
        ),
    ] {
        let wages = DayWages {
            taken_off: Some(1_001_489),
            added: Some(1_043_189),
            bases: Some(bases),
            price: DayPrice::default(),
        };
        for (code, kind) in [
            (ABSENCE, LineKind::Deduction),
            (UNPAID_LEAVE, LineKind::Deduction),
            (WORK_DAYS_ADDED, LineKind::Earning),
            (WORK_DAYS_DEDUCTED, LineKind::Deduction),
        ] {
            for days in [1, 7, 31] {
                let amount = wages.line(code, kind, days).unwrap().amount;
                rows.push(format!("correction {name} {code} {days} = {amount}"));
            }
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counted(code: &str, kind: LineKind, amount: i64, quantity: i64) -> PayLine {
        PayLine {
            quantity: Some(quantity),
            unit: Some(LineUnit::Days),
            ..calc::line(code, kind, amount)
        }
    }

    fn paid() -> Vec<PayLine> {
        vec![
            counted("BASIC", LineKind::Earning, 600_000, 30),
            calc::line("BONUS", LineKind::Earning, 10_000),
            counted(ABSENCE, LineKind::Deduction, 40_000, 2),
            calc::line(LATE, LineKind::Deduction, 500),
            calc::line("LOAN_INSTALLMENT", LineKind::Deduction, 30_000),
            calc::line("GOSI_EMPLOYEE", LineKind::Deduction, 58_500),
            calc::line("GOSI_EMPLOYER", LineKind::Employer, 70_500),
        ]
    }

    fn typed(code: &str, value: Typed) -> TypedLines {
        BTreeMap::from([(code.to_owned(), value)])
    }

    fn net(lines: &[PayLine]) -> i64 {
        sum(lines, LineKind::Earning) - sum(lines, LineKind::Deduction)
    }

    /// q1077-9: an allowance typed before that he no longer has stays in the month, so the month is not at the pay of today.
    #[test]
    fn a_month_with_an_allowance_he_no_longer_has_is_not_at_the_pay_of_today() {
        let name = |code: &str| PayComponentName {
            code: code.to_owned(),
            name_ar: code.to_owned(),
            name_en: code.to_owned(),
        };
        let allowances = HashMap::from(["PHONE", "FOOD"].map(|code| (code.to_owned(), name(code))));
        let paid = |code: &str, amount| calc::line(code, LineKind::Earning, amount);
        let pay = [("BASIC".to_owned(), 500_000), ("PHONE".to_owned(), 20_000)];
        let today = vec![
            paid("BASIC", 500_000),
            paid("PHONE", 20_000),
            paid("BONUS", 10_000),
        ];
        assert!(at_pay_of_today(&pay, &today, &allowances));
        let more = [today.clone(), vec![paid("FOOD", 30_000)]].concat();
        assert!(!at_pay_of_today(&pay, &more, &allowances));
        let other = [vec![paid("BASIC", 480_000)], today[1..].to_vec()].concat();
        assert!(!at_pay_of_today(&pay, &other, &allowances));
        assert_ne!(
            fixed_pay(&today, &allowances),
            fixed_pay(&other, &allowances)
        );
    }

    #[test]
    fn loans_penalties_and_late_minutes_stay_as_they_were_paid() {
        // Today's data: no absence, another late amount, no loan (its own module deducts it).
        let calculated = || {
            Some(vec![
                counted("BASIC", LineKind::Earning, 600_000, 30),
                calc::line("BONUS", LineKind::Earning, 10_000),
                calc::line(LATE, LineKind::Deduction, 9_999),
                calc::line("GOSI_EMPLOYEE", LineKind::Deduction, 58_500),
                calc::line("GOSI_EMPLOYER", LineKind::Employer, 70_500),
            ])
        };
        let (base, nothing) = (paid(), TypedLines::new());
        let right = right_lines(
            &base,
            calculated(),
            &BTreeSet::new(),
            &nothing,
            &DayWages::default(),
            false,
        )
        .unwrap();
        assert_eq!(net(&right) - net(&base), 40_000);
        let amount = |code: &str| right.iter().find(|l| l.code == code).map(|l| l.amount);
        assert_eq!(amount("LOAN_INSTALLMENT"), Some(30_000));
        assert_eq!(amount(LATE), Some(500));
        // HR keeps the absence: nothing is left of the correction.
        let stands = BTreeSet::from([ABSENCE.to_owned()]);
        let right = right_lines(
            &base,
            calculated(),
            &stands,
            &nothing,
            &DayWages::default(),
            false,
        )
        .unwrap();
        assert_eq!(net(&right), net(&base));
    }

    /// T-0278 S7: a fixed component and its days before joining are kept, or calculated again, together.
    #[test]
    fn the_days_before_joining_stand_with_their_component() {
        use crate::calc::{
            JOINER_DIFFERENCE_ALLOWANCE, JOINER_DIFFERENCE_BASIC, JoinerDifference, joiner_lines,
        };
        let base = joiner_lines(JoinerDifference::OwnLines);
        // A day of joining later: the same full pay, more days before.
        let calculated = || {
            let mut lines = base.clone();
            for line in lines.iter_mut().filter(|l| l.amount < 0) {
                line.amount -= 1_000;
                line.quantity = Some(16);
            }
            Some(lines)
        };
        let nothing = TypedLines::new();
        let after = |keep: &[&str]| {
            let stands = keep.iter().map(|code| (*code).to_owned()).collect();
            let right = right_lines(
                &base,
                calculated(),
                &stands,
                &nothing,
                &DayWages::default(),
                false,
            )
            .unwrap();
            net(&right) - net(&base)
        };
        assert_eq!(after(&[]), -3_000);
        assert_eq!(after(&["BASIC"]), -2_000);
        assert_eq!(after(&[JOINER_DIFFERENCE_BASIC]), -2_000);
        assert_eq!(after(&["HOUSING"]), -2_000);
        assert_eq!(after(&[JOINER_DIFFERENCE_ALLOWANCE]), -1_000);
        // The days of the two allowances are the same 15 days, their money adds up.
        assert_eq!(
            side(&base, LineKind::Earning, JOINER_DIFFERENCE_ALLOWANCE),
            (-150_000, Some(15), Some(LineUnit::Days))
        );
        // Nobody types them.
        assert_eq!(amount_kind(JOINER_DIFFERENCE_BASIC, &base), None);
        assert_eq!(amount_kind(JOINER_DIFFERENCE_ALLOWANCE, &base), None);
    }

    /// T-0280 S7: a fixed component and its days of annual leave are kept, or calculated again, together.
    #[test]
    fn the_days_of_annual_leave_stand_with_their_component() {
        use crate::calc::{
            PAID_LEAVE_ALLOWANCE, PAID_LEAVE_BASIC, PaidLeaveDifference, leave_lines,
            shown_leave_x100,
        };
        let base = leave_lines(PaidLeaveDifference::OwnLines);
        assert_eq!(shown_leave_x100(&base), 1_000);
        // Calculated again without the leave: the same pay, in the components.
        let after = |keep: &[&str]| {
            let stands = keep.iter().map(|code| (*code).to_owned()).collect();
            let calculated = Some(leave_lines(PaidLeaveDifference::InPay));
            let (typed, wages) = (TypedLines::new(), DayWages::default());
            let right = right_lines(&base, calculated, &stands, &typed, &wages, false).unwrap();
            assert_eq!(net(&right), net(&base), "{keep:?}");
            right
                .iter()
                .filter(|l| calc::is_paid_leave(&l.code))
                .count()
        };
        assert_eq!(after(&[]), 0);
        assert_eq!(after(&["BASIC"]), 1);
        assert_eq!(after(&[PAID_LEAVE_BASIC]), 1);
        assert_eq!(after(&["HOUSING"]), 1);
        assert_eq!(after(&[PAID_LEAVE_ALLOWANCE]), 2);
        assert_eq!(
            side(&base, LineKind::Earning, PAID_LEAVE_ALLOWANCE),
            (103_333, Some(10), Some(LineUnit::Days))
        );
        assert_eq!(amount_kind(PAID_LEAVE_BASIC, &base), None);
    }

    /// T-0280 S7: 6 000.00 and 9 000.00 from the 16th. Nobody types an amount over the basic salary of a month, in such a month as in
    /// any other; kept as it was paid, it keeps the days before the change with it.
    #[test]
    fn the_basic_salary_stands_with_the_days_before_a_salary_change() {
        use crate::calc::SALARY_CHANGE_BASIC;
        let counted = |code: &str, amount: i64, days: i64| PayLine {
            quantity: Some(days),
            unit: Some(LineUnit::Days),
            ..calc::line(code, LineKind::Earning, amount)
        };
        let month = |wage: i64, before: i64| {
            let change = PayLine {
                of_code: Some("BASIC".to_owned()),
                ..counted(SALARY_CHANGE_BASIC, before, 15)
            };
            vec![counted("BASIC", wage, 30), change]
        };
        let base = month(900_000, -150_000);
        for code in ["BASIC", SALARY_CHANGE_BASIC] {
            assert_eq!(amount_kind(code, &base), None);
        }
        let (nothing, wages) = (TypedLines::new(), DayWages::default());
        for kept in ["BASIC", SALARY_CHANGE_BASIC] {
            let stands = BTreeSet::from([kept.to_owned()]);
            // The data of today say another raise.
            let now = Some(month(960_000, -180_000));
            let right = right_lines(&base, now, &stands, &nothing, &wages, false).unwrap();
            assert_eq!(right, base);
        }
    }

    /// Two half days of one code are one day, and a day and a half keeps its half (q1057-4).
    #[test]
    fn half_days_of_one_code_add_up() {
        let days_of = |x100: i64| PayLine {
            quantity: Some(x100 / calc::DAY_X100),
            quantity_x100: Some(x100),
            unit: Some(LineUnit::Days),
            ..calc::line(ABSENCE, LineKind::Deduction, 10_000)
        };
        let days = |lines: &[PayLine]| {
            let (_, whole, _) = side(lines, LineKind::Deduction, ABSENCE);
            (whole, part_days(lines, LineKind::Deduction, ABSENCE))
        };
        assert_eq!(days(&[days_of(50), days_of(50)]), (Some(1), None));
        assert_eq!(days(&[days_of(50), days_of(100)]), (Some(1), Some(150)));
    }

    #[test]
    fn typed_values_replace_their_line_and_nothing_else() {
        let (base, none) = (paid(), BTreeSet::new());
        let one_day = typed(ABSENCE, Typed::Days(LineKind::Deduction, 1));
        // A month whose formula pays less for a day: a day off at 200.00, an added one at the full 220.00.
        let full = DayWages {
            taken_off: Some(600_000),
            added: Some(660_000),
            bases: Some(BTreeMap::new()),
            price: DayPrice::default(),
        };
        let right = right_lines(&base, None, &none, &one_day, &full, false).unwrap();
        assert_eq!(net(&right) - net(&base), 20_000);
        let no_bonus = typed("BONUS", Typed::Amount(LineKind::Earning, 0));
        let right =
            right_lines(&base, None, &none, &no_bonus, &DayWages::default(), false).unwrap();
        assert!(!right.iter().any(|l| l.code == "BONUS"));
        assert_eq!(net(&right) - net(&base), -10_000);
        // The wage of an old payslip is not known: days have no price.
        let error =
            right_lines(&base, None, &none, &one_day, &DayWages::default(), false).unwrap_err();
        assert_eq!(error.details[0].code, "WAGE_UNKNOWN");
        // Kinds stay together: the payslip layout reads them in this order.
        let added = typed(WORK_DAYS_ADDED, Typed::Days(LineKind::Earning, 2));
        let right = right_lines(&base, None, &none, &added, &full, false).unwrap();
        assert!(right.is_sorted_by_key(|l| l.kind));
        let line = right.iter().find(|l| l.code == WORK_DAYS_ADDED).unwrap();
        assert_eq!(line.amount, 44_000);
        // Only the lower wage is known: a day is never added at it.
        let lower = DayWages {
            added: None,
            ..full.clone()
        };
        let error = right_lines(&base, None, &none, &added, &lower, false).unwrap_err();
        assert_eq!(error.details[0].code, "WAGE_UNKNOWN");
    }

    /// T-0286: 9 300.00 in a run by the days of the calendar. A day off: / 31 = 300.00, / 28 held to / 30 = 310.00. A day added:
    /// / 31 raised to / 30 = 310.00, / 28 = 332.14. An absence counted from 6 200.00: / 31 = 200.00, / 28 = 221.43.
    #[test]
    fn a_typed_day_is_priced_as_the_run_of_its_month_priced_it() {
        use crate::saved_amounts::base_of;
        for (days_in_month, off, added, of_base) in
            [(31, 30_000, 31_000, 20_000), (28, 31_000, 33_214, 22_143)]
        {
            let wages = DayWages {
                taken_off: Some(930_000),
                added: Some(930_000),
                bases: Some(BTreeMap::from([(ABSENCE.to_owned(), base_of(6_200))])),
                price: DayPrice {
                    day_basis: calc::DayBasis::CalendarDays,
                    days_in_month,
                },
            };
            for (code, kind, amount) in [
                (UNPAID_LEAVE, LineKind::Deduction, off),
                (WORK_DAYS_DEDUCTED, LineKind::Deduction, off),
                (WORK_DAYS_ADDED, LineKind::Earning, added),
                (ABSENCE, LineKind::Deduction, of_base),
            ] {
                let line = wages.line(code, kind, 1).unwrap();
                assert_eq!(line.amount, amount, "{code} {days_in_month}");
            }
        }
    }

    #[test]
    fn only_lines_nobody_else_is_the_proof_of_are_typed() {
        let line = |code: &str, days, minutes, amount: Option<i64>| PayslipCorrectedLine {
            code: code.to_owned(),
            days,
            minutes,
            amount: amount.map(Money::from_halalas),
        };
        let refused_as = |line: &PayslipCorrectedLine, from_sheet: bool| {
            let draft = PayslipCorrectionDraft {
                lines: Some(vec![line.clone()]),
                ..PayslipCorrectionDraft::default()
            };
            let error = read_draft(&draft, &paid(), from_sheet).err();
            error.map(|e| e.details[0].code.clone())
        };
        let refused = |line: &PayslipCorrectedLine| refused_as(line, false);
        for accepted in [
            line(ABSENCE, Some(0), None, None),
            line(OVERTIME, None, Some(90), None),
            line(LATE, None, None, Some(0)),
            line("BONUS", None, None, Some(5_000)),
            line("TRAFFIC_FINE", None, None, Some(5_000)),
        ] {
            assert_eq!(refused(&accepted), None, "{accepted:?}");
        }
        for wrong in [
            line("BASIC", None, None, Some(1)),
            line("GOSI_EMPLOYEE", None, None, Some(1)),
            line("LOAN_INSTALLMENT", None, None, Some(0)),
            line("ADVANCE_RECOVERY", None, None, Some(0)),
            line("DISCIPLINARY_DEDUCTION", None, None, Some(0)),
            line(CORRECTION_ADDED, None, None, Some(1)),
            line("SICK_LEAVE_REDUCED", Some(1), None, None),
            line(ABSENCE, None, None, Some(1)),
            line("UNKNOWN", None, None, Some(1)),
        ] {
            assert_eq!(refused(&wrong).as_deref(), Some("NOT_ALLOWED"), "{wrong:?}");
        }
        // T-0149: what a confirmed sheet holds is corrected on the sheet.
        for of_sheet in [
            line(ABSENCE, Some(0), None, None),
            line(UNPAID_LEAVE, Some(0), None, None),
            line(OVERTIME, None, Some(90), None),
            line(LATE, None, None, Some(0)),
        ] {
            assert_eq!(refused_as(&of_sheet, true).as_deref(), Some("USE_SHEET"));
        }
        assert_eq!(refused_as(&line("BONUS", None, None, Some(1)), true), None);
        let both = line(ABSENCE, Some(1), None, Some(1));
        assert_eq!(refused(&both).as_deref(), Some("ONE_VALUE"));
        let too_many = line(ABSENCE, Some(32), None, None);
        assert_eq!(refused(&too_many).as_deref(), Some("OUT_OF_RANGE"));
    }

    fn owed(id: u128, month: &str, amount: i64) -> Owed {
        Owed {
            correction: CorrectedPayslip {
                id: Uuid::from_u128(id),
                month: month.to_owned(),
                salary_part: None,
            },
            amount,
            parts: Vec::new(),
            by_hand: None,
        }
    }

    #[test]
    fn a_salary_change_is_paid_by_part() {
        let part = |code: &str, name: &str, amount| SalaryPartOwed {
            code: code.to_owned(),
            name_ar: name.to_owned(),
            name_en: name.to_owned(),
            amount,
        };
        let raise = Owed {
            parts: vec![
                part("BASIC", "Basic salary", 70_000),
                part("HOUSING", "Housing", 10_000),
            ],
            ..owed(1, "2026-10", 80_000)
        };
        let lines = allocate(std::slice::from_ref(&raise), true, 0).lines;
        let paid: Vec<_> = lines
            .iter()
            .map(|l| {
                let of = l.correction.as_ref().unwrap();
                (l.code.as_str(), l.amount, of.salary_part.as_deref())
            })
            .collect();
        assert_eq!(
            paid,
            [
                (CORRECTION_ADDED, 70_000, Some("BASIC")),
                (CORRECTION_ADDED, 10_000, Some("HOUSING"))
            ]
        );
        assert_eq!(
            lines[0].name_en.as_deref(),
            Some("Salary difference, October 2026: Basic salary")
        );
        use crate::columns::RunColumnPart::{Allowances, Basic};
        let parts: Vec<_> = lines.iter().map(|line| line.column_part).collect();
        assert_eq!(parts, [Some(Basic), Some(Allowances)]);
        // Parts that do not add up to what is left are never printed: the amount is right on one line.
        let rest = Owed {
            amount: 50_000,
            ..raise
        };
        let lines = allocate(&[rest], true, 0).lines;
        assert_eq!((lines.len(), lines[0].amount), (1, 50_000));
        assert_eq!(lines[0].column_part, None);
        // Hours paid by hand are named beside the lines, also alone, and never in them.
        let hours = Owed {
            by_hand: Some(1_500),
            ..owed(1, "2026-10", 0)
        };
        let named = allocate(std::slice::from_ref(&hours), true, 0);
        assert!(named.lines.is_empty());
        let [one] = &named.outside_run[..] else {
            panic!("one amount by hand");
        };
        assert_eq!(
            (one.code.as_str(), one.amount),
            ("SALARY_DIFFERENCE_2026_10", 1_500)
        );
        assert_eq!(
            one.correction.as_ref().map(|c| c.id),
            Some(Uuid::from_u128(1))
        );
        assert!(allocate(&[hours], false, 0).outside_run.is_empty());
    }

    #[test]
    fn what_is_owed_to_him_is_paid_in_full_and_what_he_owes_fits_the_room() {
        let list = [
            owed(1, "2026-09", -50_000),
            owed(2, "2026-10", 80_000),
            owed(3, "2026-10", -30_000),
        ];
        let out = allocate(&list, true, 60_000);
        let amounts: Vec<(&str, i64)> = out
            .lines
            .iter()
            .map(|l| (l.code.as_str(), l.amount))
            .collect();
        assert_eq!(
            amounts,
            [
                (CORRECTION_DEDUCTED, 50_000),
                (CORRECTION_ADDED, 80_000),
                (CORRECTION_DEDUCTED, 10_000)
            ]
        );
        assert_eq!(out.carried.len(), 1);
        assert_eq!(out.carried[0].amount, 20_000);
        assert_eq!(out.carried[0].reason, CarryReason::Art93HalfWageCap);
        assert_eq!(
            out.lines[1].name_ar.as_deref(),
            Some("فرق تصحيح قسيمة أكتوبر 2026")
        );
        // No room at all: no line of zero.
        let none = allocate(&list[..1], true, -5);
        assert!(none.lines.is_empty());
        assert_eq!(none.carried[0].amount, 50_000);
        // No contract in the run: nothing moves and nothing is lost.
        let none = allocate(&list, false, 60_000);
        assert!(none.lines.is_empty());
        let waiting: i64 = none.carried.iter().map(|c| c.amount).sum();
        assert_eq!(waiting, 160_000);
    }

    /// Half a day is shown as half a day (q1066-4).
    #[test]
    fn the_sides_of_a_correction_count_half_days() {
        let days = |x100: i64, amount: i64| PayLine {
            quantity_x100: (x100 % calc::DAY_X100 != 0).then_some(x100),
            ..calc::days_line(
                ABSENCE,
                LineKind::Deduction,
                amount * 30,
                x100 / calc::DAY_X100,
                DayPrice::default(),
            )
        };
        let shown = figures(&[days(350, 10_000)], &[days(300, 10_000)], &HashMap::new());
        let line = &shown.lines[0];
        assert_eq!(
            (line.wrong_quantity, line.right_quantity),
            (Some(3), Some(3))
        );
        assert_eq!(
            (line.wrong_quantity_x100, line.right_quantity_x100),
            (Some(350), None)
        );
        assert!(line.changed());
    }

    #[test]
    fn the_three_figures_add_up() {
        let wrong = paid();
        let mut right = wrong.clone();
        right[0].amount = 700_000;
        right[2].amount = 0;
        right[6].amount = 80_000;
        let figures = figures(&wrong, &right, &HashMap::new());
        let of = |kinds: &[LineKind]| -> i64 {
            let lines = figures.lines.iter().filter(|l| kinds.contains(&l.kind));
            lines.map(|l| l.difference.halalas()).sum()
        };
        assert_eq!(of(&[LineKind::Earning, LineKind::Deduction]), 140_000);
        assert_eq!(of(&[LineKind::Deduction]), 40_000);
        assert_eq!(figures.net_difference.halalas(), 140_000);
        assert_eq!(figures.employer_difference.halalas(), 9_500);
    }

    #[test]
    fn a_correction_is_settled_by_locked_runs_only() {
        let part = |run_status, amount| PayslipCorrectionSettlement {
            run_id: Uuid::nil(),
            month: "2026-12".to_owned(),
            run_status,
            amount: Money::from_halalas(amount),
        };
        use PayslipCorrectionStatus::{Cancelled, InRun, Settled, Waiting};
        assert_eq!(status_of(-100, false, None, &[]), (Waiting, 100));
        let calculated = part(RunStatus::Calculated, 100);
        assert_eq!(status_of(-100, false, None, &[calculated]), (InRun, 100));
        let locked = part(RunStatus::Locked, 60);
        assert_eq!(
            status_of(-100, false, None, std::slice::from_ref(&locked)),
            (Waiting, 40)
        );
        let rest = part(RunStatus::Locked, 40);
        assert_eq!(status_of(-100, false, None, &[locked, rest]), (Settled, 0));
        assert_eq!(status_of(0, false, None, &[]), (Settled, 0));
        // Only hours paid by hand: they wait for the run that names them, and a closed run is the end of it.
        assert_eq!(status_of(0, true, None, &[]), (Waiting, 0));
        let named = part(RunStatus::Calculated, 0);
        assert_eq!(status_of(0, true, None, &[named]), (InRun, 0));
        let named = part(RunStatus::Locked, 0);
        assert_eq!(status_of(0, true, None, &[named]), (Settled, 0));
        assert_eq!(
            status_of(
                100,
                false,
                Some(PayslipCorrectionCancelReason::Mistake),
                &[]
            ),
            (Cancelled, 0)
        );
        let settled_by_hand = Some(PayslipCorrectionCancelReason::FinalSettlement);
        assert_eq!(status_of(100, false, settled_by_hand, &[]), (Settled, 0));
    }
}
