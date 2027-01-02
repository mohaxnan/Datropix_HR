//! Payslips of a run and the comparison with the previous month (card T-0121). A payslip carries
//! self-describing lines (code, kind, amount, quantity + unit, rate) and the facts it was calculated
//! from; it never contains names or identity numbers (the employee is referenced by id + code).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use access::{Caller, Principal};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{Datelike, Months, NaiveDate};
use db::TenantTx;
use kernel::people::EmployeeRef;
use kernel::{AppError, CivilDate, Money, PageInfo, PageRequest, Timestamp};
use loans::loans::LoanKind;
use people::contracts::EmploymentKind;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::attendance_month::PayslipAttendance;
use crate::calc::{
    DayBasis, DaysX100, GosiTerms, LineKind, PayLine, is_paid_leave, is_salary_change, mul_div,
};
use crate::deduction_limit::PayslipDeductionLimit;
use crate::entry_ways::OutsideRunAmount;
use crate::gosi::{
    GosiBasis, GosiBranch, GosiBranchRate, GosiReduction, GosiRegime, split_share, terms_on,
};
use crate::group_rights::{GroupRight, groups_with, holds, on_run};
use crate::one_calculation::{Attempts, stands};
use crate::pay_group_settings::shown_to_employees;
use crate::payments::{self, PayslipPayment};
use crate::payslip_pdf::{self, PayslipLanguage, PayslipPdf};
use crate::runs::{PayrollRun, load};
use crate::work_days::{Employment, WorkDays, work_days};
use crate::{PAYSLIP_READ_OWN, Payroll, invalid, query_failed};

macro_rules! payslip_columns {
    () => {
        "id, run_id, employee_id, employee_code, gosi_regime, days_in_period, employed_days, gross_amount, \
         deduction_amount, net_amount, employer_contribution, lines, facts, warnings, \
         (SELECT r.day_basis FROM payroll_runs r \
            WHERE r.tenant_id = payroll_payslips.tenant_id AND r.id = payroll_payslips.run_id) AS day_basis"
    };
}

/// What a payslip was calculated from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayslipFacts {
    /// Absent work days of the month (attendance). Whole days: see `days_x100`.
    pub absent_days: i64,
    /// Late minutes of the month (attendance).
    pub late_minutes: i64,
    /// Approved unpaid leave days in the month (leave). Whole days: see `days_x100`.
    pub unpaid_leave_days: i64,
    /// T-0253 S2: the absent days and the unpaid leave days in hundredths of a day, when a half-day leave made
    /// one of them not a whole number of days (50 = half a day); `absent_days` and `unpaid_leave_days` are then
    /// these figures rounded down. Not sent when both are whole days, and for payslips calculated before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days_x100: Option<DaysX100>,
    /// Early-leave minutes of the month (attendance). Deducted only by the line EARLY_LEAVE, when the sheet's
    /// policy says so (T-0149); 0 for payslips calculated before T-0169.
    #[serde(default)]
    pub early_leave_minutes: i64,
    /// Scheduled minutes not worked: missing hours of an open day, a missed period (attendance).
    /// Deducted only by the line SHORT_HOURS, when the sheet's policy says so (T-0149); 0 for payslips
    /// calculated before T-0169.
    #[serde(default)]
    pub short_minutes: i64,
    /// Days with only one of check-in / check-out (attendance). Counted, NOT deducted (T-0169); 0 for
    /// payslips calculated before.
    #[serde(default)]
    pub missing_punch_days: i64,
    /// Overtime minutes entered on the run. Those of the attendance sheet are in `attendance`.
    pub overtime_minutes: i64,
    /// The last day attendance was counted for (yesterday for a running month); null when none.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub attendance_computed_to: Option<CivilDate>,
    /// Loan installments and disciplinary penalties due this month but NOT deducted because of the
    /// legal caps (T-0125): they carry to the next run. Empty for payslips calculated before.
    #[serde(default)]
    pub carried_forward: Vec<CarriedLine>,
    /// The employment inside the month and the full wage (T-0198d). Not sent for payslips calculated
    /// before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub employment: Option<Employment>,
    /// Where the attendance came from and what of it counted (T-0149). Not sent for payslips calculated
    /// before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attendance: Option<PayslipAttendance>,
    /// What is deducted of the wage due, beside half of it (Art. 93, T-0229). Not sent for payslips calculated
    /// before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deduction_limit: Option<PayslipDeductionLimit>,
    /// The records behind the amounts that the calculation took from other modules (T-0278): written with the
    /// payslip, so they stay when the record is closed later. For the page of a run only; no amount follows from them.
    /// Not sent when there are none, and for payslips calculated before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<PayslipSource>,
    /// The names the company gave its allowances on this payslip when it was calculated (T-0280 S2): a later change of a name
    /// never changes them. Not sent when there are none, and for payslips calculated before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub component_names: Vec<PayComponentName>,
    /// Allowances whose formula could not be worked out for this person (T-0280): they are not paid here, and the run cannot be
    /// sent (FORMULA_STOPPED). Not sent when there are none, and for payslips calculated before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub formula_stops: Vec<crate::item_rules::FormulaStop>,
    /// The wage the social insurance shares were counted on, in halalas (T-0278 S10). Read `social_insurance` of the payslip
    /// instead. Not sent for payslips calculated before, and without GOSI terms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insurable_wage: Option<i64>,
    /// The fixed monthly commission in that wage, in halalas, as entered for a full month: before the lowest and the highest wage and
    /// the days employed (T-0291). Not sent when none counted, and for payslips calculated before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insurable_commission: Option<i64>,
    /// Whether the social insurance shares rest on what HR recorded about him (T-0291). Not sent without a contract, and for
    /// payslips calculated before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gosi_basis: Option<GosiBasis>,
    /// What of the usual shares he does not have: NOT_REGISTERED = none at all, HAZARDS_ONLY = a pensioner, only the employer's
    /// hazards share (T-0291). Not sent when he has the usual ones, and for payslips calculated before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gosi_reduction: Option<GosiReduction>,
    /// The rates of each insurance branch his shares were counted with (T-0291). Read `social_insurance.branches` of the payslip
    /// for the amounts. Not sent when his rate was entered without a split, without a share, and for payslips calculated before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gosi_branches: Vec<GosiBranchRate>,
    /// Additions recorded in the run and paid by hand outside it (T-0280), one per entry, and overtime that is: for information only. They are in no
    /// line and no total of this payslip, are printed apart on its PDF. Whether they were handed over is in [`crate::outside_payments`]. Not sent when there
    /// are none, and for payslips calculated before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outside_run: Vec<OutsideRunAmount>,
    /// The changes of his pay inside the month, oldest first, where the run pays a change from its day (T-0280 S7): what the
    /// SALARY_CHANGE_* lines come from. Not sent when there are none, when the run pays the whole month by the last pay, and for
    /// payslips calculated before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub salary_changes: Vec<PayslipSalaryChange>,
    /// Which words of ours the payslip is printed with: 0 (not sent) = «حسم», as payslips calculated before T-0278 S10 were
    /// printed and stay; 1 = «خصم»; 2 = also the names of basic, housing and transport since T-0280 S3c; 3 = also
    /// those of the attendance items and of the ready additions and deductions since T-0280 S3q; 4 = also the one of ADD_READY_KPI
    /// (ML-1066).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub words: u8,
}

/// [`PayslipFacts::words`] of a payslip calculated now.
pub(crate) const PRINTED_WORDS: u8 = 4;

/// The words the lines of `payslips` are named with together: the oldest of theirs, those of today without a payslip (q1009-2).
pub fn words_of(payslips: &[Payslip]) -> u8 {
    let words = payslips.iter().map(|payslip| payslip.facts.words);
    words.min().unwrap_or(PRINTED_WORDS)
}

const fn is_zero(value: &u8) -> bool {
    *value == 0
}

/// What kind of record an amount came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PayslipSourceKind {
    /// A disciplinary violation: its penalty, or money of it given back.
    Violation,
    Loan,
    /// A charge for a custody item.
    CustodyCharge,
    LeaveRequest,
}

/// One record behind a line of a payslip (T-0278).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayslipSource {
    /// The code of the line: DISCIPLINARY_DEDUCTION, SUSPENSION_UNPAID, DISCIPLINARY_REFUND, LOAN_INSTALLMENT,
    /// ADVANCE_RECOVERY, LOAN_PAYOUT, CUSTODY_DAMAGE, UNPAID_LEAVE, SICK_LEAVE_REDUCED.
    pub code: String,
    pub record_kind: PayslipSourceKind,
    pub record_id: Uuid,
    /// Its part of the line (halalas). Null when several leave requests share one line: the month is priced in days,
    /// not request by request.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub amount: Option<i64>,
    /// Only with LOAN: the rule its type follows and the name the type had when the payslip was calculated (T-0279 S5); a later
    /// rename never changes it. Payslips calculated before have the name of the rule, read from the line code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loan_type: Option<PayslipLoanType>,
}

/// The type of a loan and what it is called.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayslipLoanType {
    pub kind: LoanKind,
    pub name_ar: String,
    pub name_en: String,
}

impl PayslipSource {
    fn with_loan_type(mut self) -> Self {
        if self.record_kind == PayslipSourceKind::Loan && self.loan_type.is_none() {
            self.loan_type = LoanKind::of_line_code(&self.code).map(|kind| {
                let (name_ar, name_en) = kind.names();
                PayslipLoanType {
                    kind,
                    name_ar: name_ar.to_owned(),
                    name_en: name_en.to_owned(),
                }
            });
        }
        self
    }
}

/// The social insurance of one payslip (T-0278 S10), from what its calculation kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayslipSocialInsurance {
    /// The wage both shares are counted on: basic + housing, and the fixed monthly commission when the rate version counts it, within the bounds, for the days employed. Null when a payslip
    /// calculated before T-0278 S10 does not show it (a part month, a wage outside the bounds, or one whose rate is no
    /// longer on file).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub insurable_wage: Option<Money>,
    /// The line GOSI_EMPLOYEE; 0 without one.
    pub employee_share: Money,
    /// The line GOSI_EMPLOYER; 0 without one.
    pub employer_share: Money,
    /// Both shares together.
    pub total: Money,
    /// Both shares by insurance branch (T-0291), adding up to them exactly: every amount is rounded down to the halala, and the
    /// branch with the highest rate of that side (the annuities in every ready Saudi rate) takes the rest. Not sent when the rate
    /// was entered without a split, and for payslips calculated before.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub branches: Vec<PayslipInsuranceBranch>,
}

/// What both shares of one payslip hold for one insurance branch (T-0291).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayslipInsuranceBranch {
    pub branch: GosiBranch,
    pub employee_share: Money,
    pub employer_share: Money,
}

impl PayslipSocialInsurance {
    /// `None` for a payslip without social insurance. What its calculation did not keep stays null here: see
    /// [`show_old_insurable_wages`].
    fn of(lines: &[PayLine], kept_wage: Option<i64>, rates: &[GosiBranchRate]) -> Option<Self> {
        let is_share = |line: &&PayLine| {
            matches!(
                (line.kind, line.code.as_str()),
                (LineKind::Deduction, "GOSI_EMPLOYEE") | (LineKind::Employer, "GOSI_EMPLOYER")
            )
        };
        let shares: Vec<&PayLine> = lines.iter().filter(is_share).collect();
        if shares.is_empty() && kept_wage.is_none() {
            return None;
        }
        let of = |kind: LineKind| -> i64 {
            let of_kind = shares.iter().filter(|line| line.kind == kind);
            of_kind.map(|line| line.amount).sum()
        };
        let (employee, employer) = (of(LineKind::Deduction), of(LineKind::Employer));
        let split = |share, rate: fn(&GosiBranchRate) -> i32| {
            let rates: Vec<i32> = rates.iter().map(rate).collect();
            split_share(share, &rates)
        };
        let of_employee = split(employee, |one| one.employee_rate_bp);
        let of_employer = split(employer, |one| one.employer_rate_bp);
        let branches = rates
            .iter()
            .zip(of_employee.into_iter().zip(of_employer))
            .map(|(one, (employee, employer))| PayslipInsuranceBranch {
                branch: one.branch,
                employee_share: Money::from_halalas(employee),
                employer_share: Money::from_halalas(employer),
            })
            .collect();
        Some(PayslipSocialInsurance {
            insurable_wage: kept_wage.map(Money::from_halalas),
            employee_share: Money::from_halalas(employee),
            employer_share: Money::from_halalas(employer),
            total: Money::from_halalas(employee + employer),
            branches,
        })
    }
}

/// The insurable wage of a payslip calculated before it was kept: basic + housing of a full month, only when it lies within
/// the bounds of `terms`, so that no bound replaced it, and every stored share follows from it and from them.
fn old_insurable_wage(payslip: &Payslip, terms: Option<GosiTerms>) -> Option<i64> {
    let terms = terms?;
    if payslip.employed_days < payslip.days_in_period {
        return None;
    }
    let wage: i64 = payslip
        .lines
        .iter()
        .filter(|line| line.kind == LineKind::Earning && !line.is_of_another_month())
        .filter(|line| ["BASIC", "HOUSING"].contains(&line.component()))
        .map(|line| line.amount)
        .sum();
    let share_of = |kind: LineKind, code: &str, rate: i32| {
        let stored: Vec<&PayLine> = payslip
            .lines
            .iter()
            .filter(|line| line.kind == kind && line.code == code)
            .collect();
        let expected = mul_div(i128::from(wage), i128::from(rate), 10_000);
        match stored.as_slice() {
            [] => expected == 0,
            [line] => line.rate_bp == Some(rate) && line.amount == expected,
            _ => false,
        }
    };
    let follows = share_of(LineKind::Deduction, "GOSI_EMPLOYEE", terms.employee_rate_bp)
        && share_of(LineKind::Employer, "GOSI_EMPLOYER", terms.employer_rate_bp);
    (follows && (terms.min_wage..=terms.max_wage).contains(&wage)).then_some(wage)
}

/// Fills in the insurable wages that the calculation did not keep, as far as the payslips show them. Reads the rates only
/// when there is such a payslip.
async fn show_old_insurable_wages(
    tx: &mut TenantTx,
    payslips: &mut [Payslip],
) -> Result<(), AppError> {
    let is_old = |payslip: &Payslip| {
        payslip
            .social_insurance
            .as_ref()
            .is_some_and(|insurance| insurance.insurable_wage.is_none())
    };
    let Some(run_id) = payslips
        .iter()
        .find(|one| is_old(one))
        .map(|one| one.run_id)
    else {
        return Ok(());
    };
    let period_end = crate::runs::load(tx, run_id)
        .await?
        .ok_or_else(AppError::internal)?
        .period_end
        .as_naive();
    let rates = crate::gosi::load_all(tx).await?;
    for payslip in payslips.iter_mut().filter(|one| is_old(one)) {
        let terms = payslip
            .gosi_regime
            .and_then(|regime| terms_on(&rates, regime, period_end));
        let wage = old_insurable_wage(payslip, terms).map(Money::from_halalas);
        if let Some(insurance) = &mut payslip.social_insurance {
            insurance.insurable_wage = wage;
        }
    }
    Ok(())
}

impl PayslipFacts {
    /// Attendance counted something that changed no pay and that the company chose nothing for (T-0169):
    /// early leave, short hours, a missing punch, overtime. HR sees it as the warning ATTENDANCE_NOT_PRICED
    /// before approval.
    pub fn has_unpriced_attendance(&self) -> bool {
        if let Some(attendance) = &self.attendance {
            return !attendance.not_priced.is_empty();
        }
        self.early_leave_minutes > 0 || self.short_minutes > 0 || self.missing_punch_days > 0
    }
}

/// Another pay from a day inside the month (T-0280 S7). The amounts and days are those the payslip was calculated with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayslipSalaryChange {
    /// The first day with the new pay.
    pub effective_from: CivilDate,
    /// His days of the month before it, since the change before it: paid by `monthly_wage_before`.
    pub days: i64,
    /// Halalas: basic, housing and every allowance of a full month.
    pub monthly_wage_before: i64,
    /// Halalas.
    pub monthly_wage_now: i64,
    /// What moved, by code.
    pub items: Vec<PayslipSalaryChangeItem>,
    /// His days without a contract between `days` and `effective_from`, in neither of them: paid by the pay of the last day of the
    /// month.
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub days_without_contract: i64,
    /// Who entered what moved, in the order of `items`: two people can have entered parts of it for the same day. A code that is in none
    /// was entered by no salary change (another contract, an allowance added on its own). Only when ONE payslip of a run is read;
    /// empty in a list and for the employee himself, also when he reads the run. Never stored.
    #[serde(default, deserialize_with = "nobody")]
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub recorded: Vec<PayslipSalaryChangeRecord>,
}

/// The stored facts name nobody: whatever stands there is passed over.
fn nobody<'de, D: serde::Deserializer<'de>>(
    stored: D,
) -> Result<Vec<PayslipSalaryChangeRecord>, D::Error> {
    serde::de::IgnoredAny::deserialize(stored)?;
    Ok(Vec::new())
}

/// One salary change behind a [`PayslipSalaryChange`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayslipSalaryChangeRecord {
    /// What he entered last for that day, of `items`.
    pub codes: Vec<String>,
    /// Null when he has no employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub changed_by: Option<EmployeeRef>,
    pub changed_at: Timestamp,
    /// Null without `people.employee.read`, which the employment history needs as well.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason: Option<String>,
    /// Its line in the employment history, where the paper of the decision is. As `reason`.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub history_event_id: Option<Uuid>,
}

/// One part of the pay that moved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayslipSalaryChangeItem {
    /// BASIC, HOUSING, OTHER or the code of an allowance: `of_code` of the lines.
    pub code: String,
    /// The company's name of the allowance; null for the three of the contract.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
    /// Halalas a month; 0 = the allowance starts.
    pub before: i64,
    /// Halalas a month; 0 = it ends.
    pub now: i64,
}

/// An amount due this month that a legal cap moved to a later month (T-0125).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CarriedLine {
    /// The payslip line code it would have been: LOAN_INSTALLMENT, SALARY_ADVANCE,
    /// DISCIPLINARY_DEDUCTION, SUSPENSION_UNPAID, CUSTODY_DAMAGE.
    pub code: String,
    /// Halalas, > 0.
    pub amount: i64,
    /// Which cap: ART_70_MONTHLY_PENALTY_CAP (penalties ≤ 5 days' wage a month),
    /// ART_91_MONTHLY_DAMAGE_CAP (charges for custody items ≤ 5 days' wage a month, T-0154) or
    /// ART_93_HALF_WAGE_CAP (deductions, the GOSI employee share included, ≤ half the wage due);
    /// OBJECTION_PENDING: a penalty held back while the employee's objection is open (T-0142);
    /// OBJECTION_WINDOW: a charge for a custody item he may still object to until `until`, or was not
    /// told of yet (no `until`, T-0154);
    /// NO_CONTRACT: nothing is paid or taken without a contract in this run, so it stays owed (T-0140);
    /// CONSENT_MISSING: an attendance difference against him without the date of his written consent (T-0229).
    pub reason: CarryReason,
    /// OBJECTION_WINDOW: the last day to object inside the company; nothing is deducted before it has passed.
    /// Absent = the employee was not told of the charge yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<CivilDate>,
}

/// The legal cap that carried an amount forward.
// T-0128 fixed the article numbers (Labour Law Art. 70 / Art. 93); payslips stored before read
// their old values (ART_66_… / ART_92_…) through the aliases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CarryReason {
    #[serde(
        rename = "ART_70_MONTHLY_PENALTY_CAP",
        alias = "ART_66_MONTHLY_PENALTY_CAP"
    )]
    Art70MonthlyPenaltyCap,
    #[serde(rename = "ART_93_HALF_WAGE_CAP", alias = "ART_92_HALF_WAGE_CAP")]
    Art93HalfWageCap,
    /// Charges for damaged or lost custody items (T-0154).
    #[serde(rename = "ART_91_MONTHLY_DAMAGE_CAP")]
    Art91MonthlyDamageCap,
    /// Not a cap: the employee's objection to the penalty is still open (T-0142).
    ObjectionPending,
    /// Not a cap: he may still object to the charge for a custody item (T-0154).
    ObjectionWindow,
    /// Not a cap: a refund owed to an employee without a contract in this run; it stays owed and
    /// the next run that covers him pays it (T-0140).
    NoContract,
    /// Not a cap: an attendance difference against the employee waits for the date of his written consent
    /// (T-0229).
    ConsentMissing,
}

/// One employee's payslip in a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Payslip {
    pub id: Uuid,
    pub run_id: Uuid,
    pub employee_id: Uuid,
    /// The employee code when the run was calculated.
    pub employee_code: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub gosi_regime: Option<GosiRegime>,
    pub days_in_period: i32,
    /// Days of the month inside the employment.
    pub employed_days: i32,
    pub gross_amount: Money,
    pub deduction_amount: Money,
    /// gross − deductions (may be negative: warning NET_NEGATIVE).
    pub net_amount: Money,
    /// GOSI employer share (not paid to the employee).
    pub employer_contribution: Money,
    pub lines: Vec<PayLine>,
    pub facts: PayslipFacts,
    /// Days paid and not paid, why, and the amount each reason moved (T-0198d). Read from `lines` and
    /// `facts`: also for payslips calculated before.
    pub work_days: WorkDays,
    /// NO_CONTRACT, NET_NEGATIVE, ATTENDANCE_PARTIAL, PENALTIES_OVER_MONTHLY_CAP (Art. 70),
    /// DEDUCTIONS_OVER_HALF_WAGE (Art. 93: loans / penalties carried forward),
    /// MANUAL_DEDUCTIONS_OVER_HALF_WAGE (the run's own deduction entries alone exceed what half the
    /// wage leaves after the GOSI employee share; not cut — HR entered them. Without a recorded court decision the
    /// run cannot be sent, T-0229),
    /// ATTENDANCE_DIFFERENCE_NEEDS_CONSENT (a difference against him is not taken: the date of his written consent
    /// is not recorded, T-0229),
    /// SALARY_HOLD_LIMITED (a court hold orders more than the half of the wage due leaves this month; only what fits
    /// is kept back, T-0244),
    /// ATTENDANCE_NOT_PRICED (early leave, short hours, missing punches or overtime were counted but changed no
    /// pay; which ones is in `facts.attendance.not_priced`, T-0169),
    /// NO_ATTENDANCE_RECORDED (nobody in the run has a punch in the month, so attendance changed no
    /// pay, T-0182),
    /// DEDUCTED_DAYS_MAY_REPEAT (days taken off by hand have no date, and the month also has absence, unpaid
    /// leave or unpaid sick days: the same day may be deducted twice; the counts are in `work_days`, T-0216),
    /// UNPAID_DAYS_OVER_EMPLOYMENT (those days together are more than `employed_days`, T-0216),
    /// ATTENDANCE_NOT_CONFIRMED (the attendance sheet is open: these numbers are a trial, T-0149),
    /// ATTENDANCE_SOURCE_CHANGED (the last locked run took attendance from another place, so compare),
    /// ATTENDANCE_LEFT_OUT (the sheet does not count this employee, so attendance changed nothing),
    /// OVERTIME_TWICE (overtime entered by hand beside overtime accepted on the sheet: both are paid),
    /// ADDED_DAYS_MAY_REPEAT (days added by hand beside an attendance difference that pays a day back),
    /// ATTENDANCE_DIFFERENCE_NOT_PAID (a difference was added to this salary, but its month was not paid from
    /// the sheet, so nothing was paid or taken for it: settle it by hand),
    /// CUSTODY_CHARGE_WAITS (a charge for a custody item is not taken: the employee was not told of it, or may
    /// still object until the day in `facts.carried_forward`; nothing is deducted before, T-0154),
    /// LOAN_PAYOUT_WAITS (an approved loan that is to be paid with a payroll run is not on this payslip: he leaves, has no
    /// contract, his consent is missing or the salary is below zero. The next run tries again, T-0279 S5).
    /// FORMULA_STOPPED (the formula of an allowance cannot be worked out for this employee: `facts.formula_stops` says which
    /// and why; the run cannot be sent, T-0280).
    /// JOINED_IN_CLOSED_MONTH (a month since he joined was locked without him, and nobody decided whether it is paid, or it
    /// changed since somebody did; said in
    /// every run until somebody does: `GET /v1/payroll/runs/{run_id}/late-joiners`, T-0280 S7).
    pub warnings: Vec<String>,
    /// The company's names of the line codes that are this employee's own pay components or free names
    /// (the names the PDF prints). Filled when ONE payslip is read; always empty in the list of a run.
    pub component_names: Vec<PayComponentName>,
    /// Whether this salary was paid, and when (T-0150). Sent when ONE payslip of a LOCKED run is read; left out
    /// in the list of a run, and for a month locked before payments were recorded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payment: Option<PayslipPayment>,
    /// Halalas a court hold kept back of this payslip: what this run kept (its SALARY_HELD deduction lines, T-0244), also
    /// after the release of a cancelled order gave it back as a correction. Left out when no hold kept anything.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub held_amount: Option<Money>,
    /// The insurable wage and both shares (T-0278 S10). Left out when the payslip has no social insurance.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub social_insurance: Option<PayslipSocialInsurance>,
}

/// The company's name of a pay component code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayComponentName {
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
}

/// Fills [`Payslip::component_names`]: the codes of this payslip only.
pub(crate) async fn name_components(
    tx: &mut TenantTx,
    payslip: &mut Payslip,
) -> Result<(), AppError> {
    let names = payslip_pdf::component_names(tx, payslip.employee_id).await?;
    // An allowance that is not in the company's list has the name of his own record.
    let changes = payslip.facts.salary_changes.iter_mut();
    for item in changes.flat_map(|change| &mut change.items) {
        if item.name_ar.is_none()
            && let Some((_, name_ar, name_en)) = names.iter().find(|(code, ..)| *code == item.code)
        {
            item.name_ar = Some(name_ar.clone());
            item.name_en = Some(name_en.clone());
        }
    }
    let free = free_names(std::slice::from_ref(payslip));
    payslip.component_names = names
        .into_iter()
        .filter(|(code, _, _)| {
            !free.contains_key(code) && payslip.lines.iter().any(|line| line.code == *code)
        })
        .map(|(code, name_ar, name_en)| PayComponentName {
            code,
            name_ar,
            name_en,
        })
        .collect();
    payslip.component_names.extend(free.into_values());
    Ok(())
}

/// The names frozen on `payslips`, by code: the free names on the lines (T-0180; the Arabic name stands in for a missing
/// English one) and those of the company's allowances (T-0280 S2).
pub fn free_names(payslips: &[Payslip]) -> BTreeMap<String, PayComponentName> {
    let mut names = free_names_of_lines(payslips.iter().flat_map(|p| &p.lines));
    for name in payslips.iter().flat_map(|p| &p.facts.component_names) {
        names
            .entry(name.code.clone())
            .or_insert_with(|| name.clone());
    }
    names
}

/// [`free_names`] for the heads of a table of `payslips`, with the name of a salary cut where one of them has it (q1145-2).
pub fn column_names(payslips: &[Payslip]) -> BTreeMap<String, PayComponentName> {
    let mut names = free_names(payslips);
    let cuts = payslip_pdf::cut_names(payslips.iter().flat_map(|p| &p.lines));
    names.extend(cuts.into_iter().map(|name| (name.code.clone(), name)));
    names
}

/// [`free_names`] of single lines. The name of a line that pays an earlier month carries the month (T-0203): it is the name of
/// that line, not of its code.
pub(crate) fn free_names_of_lines<'a>(
    lines: impl Iterator<Item = &'a PayLine>,
) -> BTreeMap<String, PayComponentName> {
    let mut names: BTreeMap<String, PayComponentName> = BTreeMap::new();
    for line in lines.filter(|line| !line.is_of_another_month()) {
        let Some(name_ar) = &line.name_ar else {
            continue;
        };
        names
            .entry(line.code.clone())
            .or_insert_with(|| PayComponentName {
                code: line.code.clone(),
                name_ar: name_ar.clone(),
                name_en: line.name_en.as_ref().unwrap_or(name_ar).clone(),
            });
    }
    names
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayslipPage {
    /// By employee code.
    pub items: Vec<Payslip>,
    pub page: PageInfo,
    /// The people of `items`, by employee code: what the payroll table shows next to the amounts.
    #[serde(default)]
    pub employees: Vec<PayslipEmployee>,
    /// When the payslips were calculated (T-0278), as in getPayrollRunColumns; null before the first calculation. The page
    /// is of this one calculation; another page with another value (compare for equality) is of another one: read from the
    /// first page again. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub calculated_at: Option<Timestamp>,
    /// The establishment the people of this run are registered under (T-0278 S10): the legal entity of the run. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub establishment: RunEstablishment,
}

/// The legal entity of a run, as recorded today.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunEstablishment {
    pub legal_entity_id: Uuid,
    pub name_ar: String,
    pub name_en: String,
    /// Its registration number at GOSI. Left out when none is recorded, and for a reader without `platform.company.read`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gosi_registration_no: Option<String>,
}

impl RunEstablishment {
    async fn read(
        tx: &mut TenantTx,
        caller: &Caller<'_>,
        legal_entity_id: Uuid,
    ) -> Result<Self, AppError> {
        let (name_ar, name_en, number) =
            tenancy::legal_entities::gosi_registration(tx, legal_entity_id)
                .await?
                .ok_or_else(AppError::internal)?;
        let may_see = holds(tx, caller, tenancy::COMPANY_READ).await?;
        Ok(RunEstablishment {
            legal_entity_id,
            name_ar,
            name_en,
            gosi_registration_no: number.filter(|_| may_see),
        })
    }
}

/// How a person can be paid, as far as the system knows it (T-0198).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PaymentMethod {
    /// A bank account is on file.
    BankTransfer,
    /// No bank account is on file: the bank file cannot pay this person.
    NoBankAccount,
}

/// Where a person's salary goes as the payroll reads it (T-0244 S8, knowledge/payroll-exports-and-part-time.md D9):
/// his recorded destination, or MISSING_ACCOUNT when a bank destination lacks what the bank file needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PaymentDestination {
    BankAccountKsa,
    PayrollCard,
    ForeignBankAccount,
    /// Paid outside the bank file (the company's recorded exemption, Art. 90).
    Cash,
    /// A bank account, payroll card or foreign account without its number (or a foreign one without its bank).
    MissingAccount,
}

impl PaymentDestination {
    /// Every destination, in the order of the run summary.
    pub const ALL: [PaymentDestination; 5] = [
        PaymentDestination::BankAccountKsa,
        PaymentDestination::PayrollCard,
        PaymentDestination::ForeignBankAccount,
        PaymentDestination::Cash,
        PaymentDestination::MissingAccount,
    ];

    pub fn of(
        destination: people::payroll_details::SalaryDestination,
        account_complete: bool,
    ) -> Self {
        use people::payroll_details::SalaryDestination as Recorded;
        match destination {
            Recorded::Cash => PaymentDestination::Cash,
            _ if !account_complete => PaymentDestination::MissingAccount,
            Recorded::BankAccountKsa => PaymentDestination::BankAccountKsa,
            Recorded::PayrollCard => PaymentDestination::PayrollCard,
            Recorded::ForeignBankAccount => PaymentDestination::ForeignBankAccount,
        }
    }

    /// The payroll table's reading: the bank file can pay him, or not.
    pub const fn method(self) -> PaymentMethod {
        match self {
            PaymentDestination::Cash | PaymentDestination::MissingAccount => {
                PaymentMethod::NoBankAccount
            }
            _ => PaymentMethod::BankTransfer,
        }
    }
}

/// A person of the payroll table as recorded today, not when the run was calculated. Match it to a payslip
/// by `employee_id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayslipEmployee {
    pub employee_id: Uuid,
    /// The employee number today.
    pub employee_code: String,
    /// His name: the list of employees is read in pages, so a larger run must not depend on it.
    #[serde(default)]
    pub full_name_ar: String,
    #[serde(default)]
    pub full_name_en: String,
    /// The department, for `department_id` of the run's summary (T-0280 S5). Always sent, as the two below.
    pub org_unit_id: Option<Uuid>,
    /// The job title; two of them may have one name.
    pub job_title_id: Option<Uuid>,
    /// The work location.
    pub work_location_id: Option<Uuid>,
    /// Only in the payslips of a run, only when asked for (`with_bank`), and only for a reader with company-wide
    /// `people.employee.read`; left out for everybody else. Null: cash, a payroll card, a foreign account, no account, or a bank
    /// that is not known from the number. The number is not sent, so the read is not recorded.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "openapi", schema(value_type = Option<PayslipEmployeeBank>))]
    pub bank: Option<Option<PayslipEmployeeBank>>,
    /// The department (org unit); null when none is set.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub org_unit_name_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub org_unit_name_en: Option<String>,
    /// The job title; null when none is set.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub job_title_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub job_title_en: Option<String>,
    /// ISO 3166-1 alpha-3 (card T-0201).
    pub nationality: String,
    /// Never with a bank number. BANK_TRANSFER when the bank file can pay him (any destination but CASH with its
    /// account complete).
    pub payment_method: PaymentMethod,
    /// T-0244 S8: where his salary goes. Always sent (not required in the contract so that older clients and mocks
    /// stay valid).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub salary_destination: PaymentDestination,
    /// The first day of his employment (T-0278). Always sent, as the three below (not required in the contract, for
    /// older mocks).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub hire_date: CivilDate,
    /// His work location; null when none is set.
    pub work_location_name_ar: Option<String>,
    pub work_location_name_en: Option<String>,
    /// Full time or part time, by his latest contract that has started; null without one.
    pub employment_kind: Option<EmploymentKind>,
    /// The last day of his employment, when it is recorded (T-0278 S10); null without one. Only in the payslips of a run;
    /// every other list sends null. One after the end of the run's month is sent only to a reader with company-wide
    /// `people.employee.read`; for others it is null as well.
    pub end_date: Option<CivilDate>,
    /// His business unit (T-0278 S10); null when none is set.
    pub business_unit_name_ar: Option<String>,
    pub business_unit_name_en: Option<String>,
    /// The pay group of his latest payslip in an earlier locked run, when it is another one than this run's (T-0280 S5): he was moved.
    /// Only locked months count. An earlier month that is still open, or was reopened, does not, so until it is locked (again) this can
    /// name an older group, or be null. Null for everybody else, also when no earlier payslip of him is here. Only in the payslips of a
    /// run; every other list sends null.
    pub moved_from_group: Option<PayslipMovedFrom>,
    /// Only in the payslips of a run, only when asked for (`with_identity`), and only for a reader with company-wide
    /// `people.employee.read`, who sees the same in the employee file (T-0278 S10); left out for everybody else, managers of a
    /// pay group included. Every such answer is recorded in the audit log, without the values.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identity: Option<PayslipEmployeeIdentity>,
    /// true: `identity` was asked for and may be seen, but what is stored could not be read, so it is left out. Else not sent.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub identity_unreadable: bool,
}

/// The pay group somebody was moved from. All three are null for a reader who may not see that group: he learns only that the person
/// was moved.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayslipMovedFrom {
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_ar: Option<String>,
    /// Null also when the group has no English name.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
}

impl PayslipMovedFrom {
    /// `seen`: the groups the reader may see; None = every one.
    pub(crate) fn of(group: &crate::pay_groups::NamedGroup, seen: Option<&[Uuid]>) -> Self {
        if seen.is_some_and(|seen| !seen.contains(&group.id)) {
            return PayslipMovedFrom::default();
        }
        PayslipMovedFrom {
            id: Some(group.id),
            name_ar: Some(group.name_ar.clone()),
            name_en: group.name_en.clone(),
        }
    }
}

/// The bank of an account at a bank in the Kingdom, without the number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayslipEmployeeBank {
    /// The two digits of the bank in its account numbers; one value for a bank that has two.
    pub code: &'static str,
    /// Null when only its English name is confirmed.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_ar: Option<&'static str>,
    pub name_en: &'static str,
}

/// Where a salary goes and the identity number, masked: `*` for every character but the last 4. Never a whole number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayslipEmployeeIdentity {
    /// The IBAN, payroll card or foreign account of `salary_destination`; null for CASH or when it is missing.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub account_masked: Option<String>,
    /// The name (else the BIC) of the bank of a foreign account, as it was typed; null for the others, whose bank is not
    /// recorded.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub bank_name: Option<String>,
    /// The bank of a Saudi IBAN, read from the number (T-0278 S12); null for every other account, when the bank is not known
    /// from the number, and when only its English name is confirmed. Always sent (not required in the contract, for older
    /// mocks).
    pub bank_name_ar: Option<String>,
    /// As `bank_name_ar`; null only when the bank is not known from the number, or for another kind of account.
    pub bank_name_en: Option<String>,
    /// The national ID, else the iqama number; null when none is recorded.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub id_number_masked: Option<String>,
}

/// Adds [`PayslipEmployee::identity`]. The caller has checked the right to see it. Audited.
async fn add_identity(
    module: &Payroll,
    tx: &mut TenantTx,
    reader: (&Principal, &RequestMeta),
    run_id: Uuid,
    employees: &mut [PayslipEmployee],
) -> Result<(), AppError> {
    // Without a keyring (a worker) nothing can be opened.
    let Some(keyring) = module.keyring.as_deref() else {
        return Ok(());
    };
    let ids: Vec<Uuid> = employees.iter().map(|person| person.employee_id).collect();
    let mut details =
        people::payroll::masked_details(tx, Some(keyring), reader, run_id, &ids).await?;
    for person in employees {
        let Some(details) = details.remove(&person.employee_id) else {
            continue;
        };
        person.identity_unreadable = details.is_none();
        person.identity = details.map(|details| PayslipEmployeeIdentity {
            account_masked: details.account,
            bank_name: details.bank_name,
            bank_name_ar: details
                .saudi_bank
                .and_then(|bank| bank.name_ar)
                .map(str::to_owned),
            bank_name_en: details.saudi_bank.map(|bank| bank.name_en.to_owned()),
            id_number_masked: details.id_number,
        });
    }
    Ok(())
}

impl From<people::payroll::PayrollRowFacts> for PayslipEmployee {
    fn from(facts: people::payroll::PayrollRowFacts) -> Self {
        let destination = PaymentDestination::of(facts.salary_destination, facts.account_complete);
        let (org_unit_name_ar, org_unit_name_en) = facts.org_unit.unzip();
        let (job_title_ar, job_title_en) = facts.job_title.unzip();
        let (work_location_name_ar, work_location_name_en) = facts.work_location.unzip();
        let (business_unit_name_ar, business_unit_name_en) = facts.business_unit.unzip();
        PayslipEmployee {
            employee_id: facts.employee_id,
            employee_code: facts.employee_code,
            org_unit_id: facts.org_unit_id,
            job_title_id: facts.job_title_id,
            work_location_id: facts.work_location_id,
            // As `end_date`: only `list_as` checks who may know it.
            bank: None,
            full_name_ar: facts.full_name_ar,
            full_name_en: facts.full_name_en,
            org_unit_name_ar,
            org_unit_name_en,
            job_title_ar,
            job_title_en,
            nationality: facts.nationality,
            payment_method: destination.method(),
            salary_destination: destination,
            hire_date: CivilDate::from_naive(facts.hire_date),
            work_location_name_ar,
            work_location_name_en,
            employment_kind: facts.employment_kind,
            // Not every reader may know it: only `list_as` checks that and fills it in.
            end_date: None,
            business_unit_name_ar,
            business_unit_name_en,
            // As `end_date`.
            moved_from_group: None,
            identity: None,
            identity_unreadable: false,
        }
    }
}

/// What a page of payslips holds beside the amounts, and of whom.
#[derive(Debug, Clone, Copy, Default)]
pub struct PayslipListing {
    /// Also [`PayslipEmployee::identity`], for a reader who may see it. Audited.
    pub with_identity: bool,
    /// Also [`PayslipEmployee::bank`], for a reader who may see it.
    pub with_bank: bool,
    /// Only this person; an empty page when he has no payslip in the run.
    pub employee_id: Option<Uuid>,
}

/// Needs `payroll.run.read`. 404 unknown run. Paged by employee code.
pub async fn list(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
    page: &PageRequest,
) -> Result<PayslipPage, AppError> {
    let listing = PayslipListing::default();
    list_as(
        module,
        caller,
        &RequestMeta::default(),
        run_id,
        page,
        listing,
    )
    .await
}

/// [`list`] with what `listing` asks for.
pub async fn list_as(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    page: &PageRequest,
    listing: PayslipListing,
) -> Result<PayslipPage, AppError> {
    let after = page.cursor.clone();
    if after
        .as_deref()
        .is_some_and(|c| c.is_empty() || c.len() > 30)
    {
        return Err(invalid("cursor", "INVALID_VALUE"));
    }
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::View, run_id).await?;
    let mut attempts = Attempts::new();
    let (run, rows) = loop {
        let run = attempts.run(&mut tx, run_id).await?;
        let rows = page_rows(
            &mut tx,
            run_id,
            listing.employee_id,
            after.as_deref(),
            page.limit,
        )
        .await?;
        if stands(&mut tx, &run).await? {
            break (run, rows);
        }
    };
    let mut items = rows
        .iter()
        .map(to_payslip)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode payslip"))?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let page = if items.len() > limit {
        items.truncate(limit);
        match items.last() {
            Some(last) => {
                PageInfo::more(last.employee_code.clone()).map_err(|_| AppError::internal())?
            }
            None => PageInfo::last(),
        }
    } else {
        PageInfo::last()
    };
    let ids: Vec<Uuid> = items.iter().map(|payslip| payslip.employee_id).collect();
    let reads_people = holds(&mut tx, caller, people::EMPLOYEE_READ).await?;
    let month_end = run.period_end.as_naive();
    let mut employees: Vec<PayslipEmployee> = people::payroll::row_facts(&mut tx, &ids)
        .await?
        .into_iter()
        .map(|facts| {
            // Who leaves later is not for every reader of a run.
            let last_day = facts
                .end_date
                .filter(|day| reads_people || *day <= month_end);
            PayslipEmployee {
                end_date: last_day.map(CivilDate::from_naive),
                ..PayslipEmployee::from(facts)
            }
        })
        .collect();
    let moved = crate::pay_groups::moved_into(&mut tx, &run, &ids).await?;
    if !moved.is_empty() {
        // None: every group of the company.
        let seen = groups_with(&mut tx, caller, GroupRight::View).await?;
        for person in &mut employees {
            person.moved_from_group = moved
                .get(&person.employee_id)
                .map(|group| PayslipMovedFrom::of(group, seen.as_deref()));
        }
    }
    if reads_people && listing.with_identity {
        let reader = (&caller.principal, meta);
        add_identity(module, &mut tx, reader, run_id, &mut employees).await?;
    }
    // Without a keyring (a worker) nothing can be opened.
    if reads_people
        && listing.with_bank
        && let Some(keyring) = module.keyring.as_deref()
    {
        let banks = people::payroll::saudi_banks(&mut tx, Some(keyring), &ids).await?;
        for person in &mut employees {
            let bank = banks.get(&person.employee_id);
            person.bank = Some(bank.map(|bank| PayslipEmployeeBank {
                code: bank.code,
                name_ar: bank.name_ar,
                name_en: bank.name_en,
            }));
        }
    }
    show_old_insurable_wages(&mut tx, &mut items).await?;
    let establishment = RunEstablishment::read(&mut tx, caller, run.legal_entity_id).await?;
    tx.commit().await?;
    Ok(PayslipPage {
        items,
        page,
        employees,
        calculated_at: run.calculated_at,
        establishment,
    })
}

/// The payslips after the employee code `after`, one more than `limit`.
async fn page_rows(
    tx: &mut TenantTx,
    run_id: Uuid,
    employee_id: Option<Uuid>,
    after: Option<&str>,
    limit: u32,
) -> Result<Vec<sqlx::postgres::PgRow>, AppError> {
    sqlx::query(concat!(
        "SELECT ",
        payslip_columns!(),
        " FROM payroll_payslips WHERE tenant_id = $1 AND run_id = $2 \
           AND ($3::text IS NULL OR employee_code > $3) AND ($5::uuid IS NULL OR employee_id = $5) \
         ORDER BY employee_code LIMIT $4"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(after)
    .bind(i64::from(limit) + 1)
    .bind(employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list payslips"))
}

/// Fills who recorded each change of the pay inside the month, and why. Only what was recorded before the run was calculated: a later
/// change of the same day is not what this payslip shows. Nobody is told who changed his own pay.
async fn name_salary_changes(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    payslip: &mut Payslip,
) -> Result<(), AppError> {
    let changes = &mut payslip.facts.salary_changes;
    if changes.is_empty() {
        return Ok(());
    }
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    if own == Some(payslip.employee_id) {
        return Ok(());
    }
    let run = load(tx, payslip.run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let until = run.calculated_at.map(|at| at.as_datetime());
    let days: Vec<NaiveDate> = changes
        .iter()
        .map(|change| change.effective_from.as_naive())
        .collect();
    let recorded = people::pay_changes::recorded_on(tx, payslip.employee_id, &days, until).await?;
    let authors = recorded.values().map(|one| one.membership_id).collect();
    let names = payments::names_of(tx, authors).await?;
    let reads_history = holds(tx, caller, people::EMPLOYEE_READ).await?;
    for change in changes {
        let day = change.effective_from.as_naive();
        // (the line of the history, what it says)
        let mut found: Vec<(Uuid, PayslipSalaryChangeRecord)> = Vec::new();
        for item in &change.items {
            let field = match item.code.as_str() {
                "BASIC" => "basic_salary".to_owned(),
                "HOUSING" => "housing_allowance".to_owned(),
                "OTHER" => "other_allowances".to_owned(),
                code => people::pay_changes::allowance_field(code),
            };
            let Some(one) = recorded.get(&(day, field)) else {
                continue;
            };
            let same = found.iter_mut().find(|(id, _)| *id == one.history_event_id);
            if let Some((_, record)) = same {
                record.codes.push(item.code.clone());
                continue;
            }
            let record = PayslipSalaryChangeRecord {
                codes: vec![item.code.clone()],
                changed_by: names.get(&one.membership_id).cloned(),
                changed_at: Timestamp::from_datetime(one.at),
                reason: reads_history.then(|| one.reason.clone()),
                history_event_id: reads_history.then_some(one.history_event_id),
            };
            found.push((one.history_event_id, record));
        }
        change.recorded = found.into_iter().map(|(_, record)| record).collect();
    }
    Ok(())
}

/// Needs `payroll.run.read`. 404 unknown run or no payslip of that employee. Who changed the pay inside the month is named here
/// and nowhere else, and not to the employee himself; the reason only with `people.employee.read`.
pub async fn get(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
    employee_id: Uuid,
) -> Result<Payslip, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::View, run_id).await?;
    let mut payslip = payslips_of(&mut tx, run_id, Some(employee_id))
        .await?
        .into_iter()
        .next()
        .ok_or_else(AppError::not_found)?;
    name_components(&mut tx, &mut payslip).await?;
    name_salary_changes(&mut tx, caller, &mut payslip).await?;
    show_old_insurable_wages(&mut tx, std::slice::from_mut(&mut payslip)).await?;
    payslip.payment = payments::of_employee(&mut tx, payslip.employee_id, &[run_id])
        .await?
        .remove(&run_id);
    tx.commit().await?;
    Ok(payslip)
}

pub(crate) async fn payslips_of(
    tx: &mut TenantTx,
    run_id: Uuid,
    employee_id: Option<Uuid>,
) -> Result<Vec<Payslip>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        payslip_columns!(),
        " FROM payroll_payslips WHERE tenant_id = $1 AND run_id = $2 \
           AND ($3::uuid IS NULL OR employee_id = $3) ORDER BY employee_code"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read payslips"))?;
    rows.iter()
        .map(to_payslip)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode payslip"))
}

/// [`payslips_of`] for several employees, by employee code.
async fn payslips_of_people(
    tx: &mut TenantTx,
    run_id: Uuid,
    employee_ids: &[Uuid],
) -> Result<Vec<Payslip>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        payslip_columns!(),
        " FROM payroll_payslips WHERE tenant_id = $1 AND run_id = $2 AND employee_id = ANY($3) \
         ORDER BY employee_code"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(employee_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read payslips of people"))?;
    rows.iter()
        .map(to_payslip)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode payslip"))
}

fn to_payslip(row: &sqlx::postgres::PgRow) -> Result<Payslip, sqlx::Error> {
    let decode = |what: &str| sqlx::Error::Decode(format!("bad {what}").into());
    let regime: Option<String> = row.try_get("gosi_regime")?;
    let lines: serde_json::Value = row.try_get("lines")?;
    let facts: serde_json::Value = row.try_get("facts")?;
    let money = |column: &str| -> Result<Money, sqlx::Error> {
        Ok(Money::from_halalas(row.try_get(column)?))
    };
    let lines: Vec<PayLine> = serde_json::from_value(lines).map_err(|_| decode("lines"))?;
    let mut facts: PayslipFacts = serde_json::from_value(facts).map_err(|_| decode("facts"))?;
    facts.sources = facts
        .sources
        .into_iter()
        .map(PayslipSource::with_loan_type)
        .collect();
    let warnings: Vec<String> = row.try_get("warnings")?;
    let days_in_period: i32 = row.try_get("days_in_period")?;
    let employed_days: i32 = row.try_get("employed_days")?;
    let work_days = work_days(
        days_in_period,
        employed_days,
        !warnings.iter().any(|w| w == "NO_CONTRACT"),
        &lines,
        facts.employment.as_ref(),
        DayBasis::from_db(row.try_get("day_basis")?).ok_or_else(|| decode("day basis"))?,
    );
    let held: i64 = lines
        .iter()
        .filter(|l| l.code == crate::holds::LINE_CODE && l.kind == LineKind::Deduction)
        .map(|l| l.amount)
        .sum();
    let social_insurance =
        PayslipSocialInsurance::of(&lines, facts.insurable_wage, &facts.gosi_branches);
    let held_amount = (held > 0).then(|| Money::from_halalas(held));
    Ok(Payslip {
        id: row.try_get("id")?,
        run_id: row.try_get("run_id")?,
        employee_id: row.try_get("employee_id")?,
        employee_code: row.try_get("employee_code")?,
        gosi_regime: regime.as_deref().and_then(GosiRegime::from_db),
        days_in_period,
        employed_days,
        gross_amount: money("gross_amount")?,
        deduction_amount: money("deduction_amount")?,
        net_amount: money("net_amount")?,
        employer_contribution: money("employer_contribution")?,
        lines,
        facts,
        work_days,
        warnings,
        component_names: Vec::new(),
        payment: None,
        held_amount,
        social_insurance,
    })
}

// --- the employee's own payslips (T-0126) ---------------------------------------------------------

/// Audited on every PDF download (who downloaded which payslip; never its content).
pub const PAYSLIP_DOWNLOADED: Action = Action::new("payroll.payslip.download");

/// One of the caller's own payslips (a LOCKED run): the list row of the self-service screens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MyPayslipItem {
    pub payslip_id: Uuid,
    pub run_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
    pub period_start: CivilDate,
    pub period_end: CivilDate,
    pub gross_amount: Money,
    pub deduction_amount: Money,
    pub net_amount: Money,
    pub locked_at: Timestamp,
    /// Whether this salary was paid, and when (T-0150). Left out for a month locked before payments were
    /// recorded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payment: Option<PayslipPayment>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MyPayslipPage {
    /// Newest month first.
    pub items: Vec<MyPayslipItem>,
    pub page: PageInfo,
}

/// `payroll.payslip.read_own` held (any scope) → the caller's own employee id (`None` = the
/// membership is not linked to an employee).
async fn own_employee(tx: &mut TenantTx, caller: &Caller<'_>) -> Result<Option<Uuid>, AppError> {
    caller.grants(tx, PAYSLIP_READ_OWN).await?;
    people::directory::employee_of_membership(tx, caller.principal.membership_id).await
}

/// Needs `payroll.payslip.read_own`. The caller's payslips of LOCKED runs (never of a trial run, T-0244 S9) whose pay
/// group shares them, from the day it shares them on (T-0280, the rule of [`shown_to_employees`]), newest month first; an empty page when the caller is not linked to an employee. Never another employee's.
pub async fn list_own(
    module: &Payroll,
    caller: &Caller<'_>,
    page: &PageRequest,
) -> Result<MyPayslipPage, AppError> {
    let after = page.cursor.as_deref().map(decode_own_cursor).transpose()?;
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let Some(employee) = own_employee(&mut tx, caller).await? else {
        tx.commit().await?;
        return Ok(MyPayslipPage {
            items: Vec::new(),
            page: PageInfo::last(),
        });
    };
    let (after_start, after_id) = after.unzip();
    let rows = sqlx::query(
        "SELECT p.id, p.run_id, r.period_start, r.period_end, p.gross_amount, \
                p.deduction_amount, p.net_amount, r.locked_at \
         FROM payroll_payslips p \
         JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id \
         JOIN payroll_pay_groups g ON g.tenant_id = r.tenant_id AND g.id = r.pay_group_id AND g.payslip_sharing \
         WHERE p.tenant_id = $1 AND p.employee_id = $2 AND r.status = 'LOCKED' AND NOT r.is_trial \
           AND r.locked_at IS NOT NULL AND (r.payslips_shared_from IS NULL OR r.payslips_shared_from <= $6) \
           AND ($3::date IS NULL OR (r.period_start, p.id) < ($3, $4)) \
         ORDER BY r.period_start DESC, p.id DESC LIMIT $5",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(after_start)
    .bind(after_id)
    .bind(i64::from(page.limit) + 1)
    .bind(module.today())
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list own payslips"))?;
    let mut items = rows
        .iter()
        .map(to_my_item)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode own payslip"))?;
    let runs: Vec<Uuid> = items.iter().map(|item| item.run_id).collect();
    let mut paid = payments::of_employee(&mut tx, employee, &runs).await?;
    for item in &mut items {
        item.payment = paid.remove(&item.run_id);
    }
    tx.commit().await?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let page = if items.len() > limit {
        items.truncate(limit);
        match items.last() {
            Some(last) => PageInfo::more(format!(
                "{}_{}",
                last.period_start,
                last.payslip_id.simple()
            ))
            .map_err(|_| AppError::internal())?,
            None => PageInfo::last(),
        }
    } else {
        PageInfo::last()
    };
    Ok(MyPayslipPage { items, page })
}

fn decode_own_cursor(cursor: &str) -> Result<(NaiveDate, Uuid), AppError> {
    let bad = || invalid("cursor", "INVALID_VALUE");
    let (date, id) = cursor.split_once('_').ok_or_else(bad)?;
    let date: CivilDate = date.parse().map_err(|_| bad())?;
    Ok((date.as_naive(), Uuid::try_parse(id).map_err(|_| bad())?))
}

fn to_my_item(row: &sqlx::postgres::PgRow) -> Result<MyPayslipItem, sqlx::Error> {
    let start: NaiveDate = row.try_get("period_start")?;
    let end: NaiveDate = row.try_get("period_end")?;
    let locked_at: chrono::DateTime<chrono::Utc> = row.try_get("locked_at")?;
    Ok(MyPayslipItem {
        payslip_id: row.try_get("id")?,
        run_id: row.try_get("run_id")?,
        // payroll_runs has no month column: the month is derived from the period start, as in
        // runs::to_run.
        month: format!("{:04}-{:02}", start.year(), start.month()),
        period_start: CivilDate::from_naive(start),
        period_end: CivilDate::from_naive(end),
        gross_amount: Money::from_halalas(row.try_get("gross_amount")?),
        deduction_amount: Money::from_halalas(row.try_get("deduction_amount")?),
        net_amount: Money::from_halalas(row.try_get("net_amount")?),
        locked_at: Timestamp::from_datetime(locked_at),
        payment: None,
    })
}

/// The caller's own payslip of a LOCKED run with its run, or 404 (unknown run, not locked, not shared (yet), or no
/// payslip of the caller in it — the same answer, so nothing leaks about other runs).
pub(crate) async fn own_payslip(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    run_id: Uuid,
    today: NaiveDate,
) -> Result<(Payslip, PayrollRun), AppError> {
    let employee = own_employee(tx, caller)
        .await?
        .ok_or_else(AppError::not_found)?;
    let run = load(tx, run_id).await?.ok_or_else(AppError::not_found)?;
    if !shown_to_employees(tx, &run, today).await? {
        return Err(AppError::not_found());
    }
    let payslip = payslips_of(tx, run_id, Some(employee))
        .await?
        .into_iter()
        .next()
        .ok_or_else(AppError::not_found)?;
    Ok((payslip, run))
}

/// Needs `payroll.payslip.read_own`. The caller's payslip of a LOCKED run. 404 otherwise.
pub async fn get_own(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
) -> Result<Payslip, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let (mut payslip, _) = own_payslip(&mut tx, caller, run_id, module.today()).await?;
    name_components(&mut tx, &mut payslip).await?;
    payslip.payment = payments::of_employee(&mut tx, payslip.employee_id, &[run_id])
        .await?
        .remove(&run_id);
    tx.commit().await?;
    Ok(payslip)
}

/// Needs `payroll.payslip.read_own`. The PDF of the caller's payslip of a LOCKED run. 404
/// otherwise. Audited.
pub async fn pdf_own(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    language: PayslipLanguage,
) -> Result<PayslipPdf, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let (payslip, run) = own_payslip(&mut tx, caller, run_id, module.today()).await?;
    finish_pdf(module, tx, caller, meta, &payslip, &run, language).await
}

/// Needs `payroll.run.read` (company-wide). The PDF of any payslip of the tenant, in any state
/// after calculation (not locked → a DRAFT banner). 404 unknown run or no payslip of that
/// employee. Audited.
pub async fn pdf(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    employee_id: Uuid,
    language: PayslipLanguage,
) -> Result<PayslipPdf, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::View, run_id).await?;
    let run = load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let payslip = payslips_of(&mut tx, run_id, Some(employee_id))
        .await?
        .into_iter()
        .next()
        .ok_or_else(AppError::not_found)?;
    finish_pdf(module, tx, caller, meta, &payslip, &run, language).await
}

async fn finish_pdf(
    module: &Payroll,
    mut tx: TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    payslip: &Payslip,
    run: &PayrollRun,
    language: PayslipLanguage,
) -> Result<PayslipPdf, AppError> {
    // T-0156: read everything, close the read transaction, render without holding a connection,
    // then audit in a short second transaction. As before, the download is audited only when the
    // PDF was produced (a failed render writes no audit row).
    let prepared = payslip_pdf::prepare(&mut tx, payslip, run, language, module.today()).await?;
    tx.commit().await?;
    let rendered = prepared.render().await?;
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: PAYSLIP_DOWNLOADED,
            entity_type: "payroll_payslip",
            entity_id: Some(payslip.id),
            before: None,
            after: Some(json!({ "run_id": run.id, "language": language })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(rendered)
}

/// One file with the payslips of chosen employees or of the whole run was downloaded (T-0198): the
/// run, how many and whose; never their content.
pub const PAYSLIPS_DOWNLOADED: Action = Action::new("payroll.payslip.download_many");

/// Whose payslips go into one PDF (card T-0198). One file holds at most 200 people: 400 `employee_ids`
/// TOO_MANY above it (also when the whole run is asked for and has more): ask again in parts. 400
/// `employee_ids` REQUIRED (an empty list); `employee_ids[n]` NOT_IN_RUN for every chosen person without a
/// payslip in this run. Nothing is printed then.
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayslipsPdfInput {
    /// 1–200 employees of the run; omit for everyone.
    pub employee_ids: Option<Vec<Uuid>>,
    /// Default AR.
    pub language: Option<PayslipLanguage>,
}

/// Needs `payroll.run.read` (company-wide), as [`pdf`] for one person. The payslips of the chosen
/// employees, or of the whole run, as one PDF by employee code: all of them or none. 404 unknown run;
/// 409 `status` NOT_CALCULATED; 400 see [`PayslipsPdfInput`]; 429 see [`payslip_pdf::place`]. Audited once, with the employees' ids.
pub async fn pdf_many(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    input: &PayslipsPdfInput,
) -> Result<PayslipPdf, AppError> {
    let language = input.language.unwrap_or_default();
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::View, run_id).await?;
    if let Some(chosen) = &input.employee_ids {
        if chosen.is_empty() {
            return Err(invalid("employee_ids", "REQUIRED"));
        }
        if chosen.len() > payslip_pdf::MAX_PAYSLIPS {
            return Err(payslip_pdf::too_many());
        }
    }
    let run = load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    // The people first, without the payslips themselves: a refusal reads no amounts (q440-2).
    let in_run: BTreeSet<Uuid> = sqlx::query_scalar(
        "SELECT employee_id FROM payroll_payslips WHERE tenant_id = $1 AND run_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list the people of a run"))?
    .into_iter()
    .collect();
    if in_run.is_empty() {
        return Err(crate::conflict(
            "The run has no payslips yet: calculate it first.",
            "status",
            "NOT_CALCULATED",
        ));
    }
    let wanted: BTreeSet<Uuid> = match &input.employee_ids {
        None => in_run,
        Some(chosen) => {
            let missing: Vec<_> = chosen
                .iter()
                .enumerate()
                .filter(|(_, id)| !in_run.contains(*id))
                .map(|(index, _)| {
                    crate::field_error(format!("employee_ids[{index}]"), "NOT_IN_RUN")
                })
                .collect();
            if !missing.is_empty() {
                return Err(AppError::validation(missing));
            }
            chosen.iter().copied().collect()
        }
    };
    if wanted.len() > payslip_pdf::MAX_PAYSLIPS {
        return Err(payslip_pdf::too_many());
    }
    // Held until the file is made (q440-1); the single payslip needs none.
    let place = payslip_pdf::place(caller.principal.tenant.tenant_id.as_uuid())?;
    let wanted: Vec<Uuid> = wanted.into_iter().collect();
    let payslips = payslips_of_people(&mut tx, run_id, &wanted).await?;
    if payslips.len() != wanted.len() {
        // Calculated again in between.
        return Err(payslip_pdf::busy());
    }
    // As for one payslip (T-0156): no connection is held while the file is rendered, and only a
    // file that was produced is audited.
    let prepared =
        payslip_pdf::prepare_file(&mut tx, &payslips, &run, language, module.today()).await?;
    tx.commit().await?;
    let rendered = prepared.render_holding(Some(place)).await?;
    let employee_ids: Vec<Uuid> = payslips.iter().map(|p| p.employee_id).collect();
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: PAYSLIPS_DOWNLOADED,
            entity_type: "payroll_run",
            entity_id: Some(run.id),
            before: None,
            after: Some(json!({
                "language": language, "whole_run": input.employee_ids.is_none(),
                "payslip_count": employee_ids.len(), "employee_ids": employee_ids,
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(rendered)
}

// --- comparison ---------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ComparisonChange {
    /// Paid this month, not in the previous run.
    New,
    /// In the previous run, not this month.
    Removed,
    Changed,
    Same,
}

/// One employee in the comparison.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ComparisonItem {
    pub employee_id: Uuid,
    pub employee_code: String,
    pub change: ComparisonChange,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub previous_net: Option<Money>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub current_net: Option<Money>,
    /// current − previous (a missing side counts 0).
    pub net_difference: Money,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub previous_gross: Option<Money>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub current_gross: Option<Money>,
    /// The line codes whose amount differs, sorted. A name that was joined into another one counts as that
    /// one, also in a month that still carries it. PAID_LEAVE_BASIC and PAID_LEAVE_ALLOWANCE count as the component they are a
    /// part of: leave shown apart changes nothing (T-0280 S7). SALARY_CHANGE_BASIC and SALARY_CHANGE_ALLOWANCE too.
    pub changed_codes: Vec<String>,
}

/// This run against the same legal entity's run of the previous month.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunComparison {
    pub run_id: Uuid,
    /// Null when the previous month has no run (every employee is NEW).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub previous_run_id: Option<Uuid>,
    /// `YYYY-MM` of the previous month.
    pub previous_month: String,
    pub previous_net_total: Money,
    pub current_net_total: Money,
    pub net_difference: Money,
    /// Every employee of either run, changed ones first (largest absolute difference), then by code.
    pub items: Vec<ComparisonItem>,
    /// The printed name of every code in `changed_codes`, by code. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub names: Vec<PayComponentName>,
}

/// Needs `payroll.run.read`. 404 unknown run.
pub async fn comparison(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
) -> Result<RunComparison, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::View, run_id).await?;
    let run = load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let previous_start = previous_month(run.period_start.as_naive());
    let previous_id = previous_run_id(&mut tx, &run).await?;
    let mut current = payslips_of(&mut tx, run_id, None).await?;
    let mut previous = match previous_id {
        Some(id) => payslips_of(&mut tx, id, None).await?,
        None => Vec::new(),
    };
    // A name that was joined into another one after one of the months was locked is no difference (T-0170).
    let joined = crate::name_join::joined_codes(&mut tx).await?;
    for line in previous
        .iter_mut()
        .chain(&mut current)
        .flat_map(|payslip| &mut payslip.lines)
    {
        if let Some(code) = joined.get(&line.code) {
            line.code.clone_from(code);
        }
    }
    let mut result = compare(&run, previous_id, previous_start, &previous, &current);
    let codes: BTreeSet<String> = result
        .items
        .iter()
        .flat_map(|i| i.changed_codes.iter().cloned())
        .collect();
    let codes: Vec<String> = codes.into_iter().collect();
    // A name that differs between the two months is shown as this month's payslips have it.
    let mut free = free_names(&previous);
    free.extend(free_names(&current));
    result.names =
        crate::reporting::printed_names(&mut tx, &codes, &free, words_of(&current)).await?;
    tx.commit().await?;
    Ok(result)
}

/// The run of the same legal entity and pay group (T-0250 S1) in the month before `run`.
pub(crate) async fn previous_run_id(
    tx: &mut TenantTx,
    run: &PayrollRun,
) -> Result<Option<Uuid>, AppError> {
    sqlx::query_scalar(
        "SELECT id FROM payroll_runs WHERE tenant_id = $1 AND legal_entity_id = $2 AND period_start = $3 \
           AND pay_group_id = $4",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run.legal_entity_id)
    .bind(previous_month(run.period_start.as_naive()))
    .bind(run.pay_group_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find previous run"))
}

fn previous_month(start: NaiveDate) -> NaiveDate {
    start.checked_sub_months(Months::new(1)).unwrap_or(start)
}

/// The pure comparison of two payslip sets.
pub fn compare(
    run: &PayrollRun,
    previous_run_id: Option<Uuid>,
    previous_start: NaiveDate,
    previous: &[Payslip],
    current: &[Payslip],
) -> RunComparison {
    let before: HashMap<Uuid, &Payslip> = previous.iter().map(|p| (p.employee_id, p)).collect();
    let now: HashMap<Uuid, &Payslip> = current.iter().map(|p| (p.employee_id, p)).collect();
    let ids: BTreeSet<Uuid> = before.keys().chain(now.keys()).copied().collect();
    let mut items: Vec<ComparisonItem> = ids
        .into_iter()
        .map(|id| {
            let (old, new) = (before.get(&id).copied(), now.get(&id).copied());
            let net = |p: Option<&Payslip>| p.map_or(0, |p| p.net_amount.halalas());
            let difference = net(new) - net(old);
            let changed_codes = changed_codes(old, new);
            let change = match (old, new) {
                (None, _) => ComparisonChange::New,
                (_, None) => ComparisonChange::Removed,
                _ if difference != 0 || !changed_codes.is_empty() => ComparisonChange::Changed,
                _ => ComparisonChange::Same,
            };
            let code = new
                .or(old)
                .map_or_else(String::new, |p| p.employee_code.clone());
            ComparisonItem {
                employee_id: id,
                employee_code: code,
                change,
                previous_net: old.map(|p| p.net_amount),
                current_net: new.map(|p| p.net_amount),
                net_difference: Money::from_halalas(difference),
                previous_gross: old.map(|p| p.gross_amount),
                current_gross: new.map(|p| p.gross_amount),
                changed_codes,
            }
        })
        .collect();
    items.sort_by(|a, b| {
        let rank = |i: &ComparisonItem| i.change == ComparisonChange::Same;
        rank(a)
            .cmp(&rank(b))
            .then(
                b.net_difference
                    .halalas()
                    .abs()
                    .cmp(&a.net_difference.halalas().abs()),
            )
            .then(a.employee_code.cmp(&b.employee_code))
    });
    let total = |set: &[Payslip]| set.iter().map(|p| p.net_amount.halalas()).sum::<i64>();
    let (previous_total, current_total) = (total(previous), total(current));
    RunComparison {
        run_id: run.id,
        previous_run_id,
        previous_month: previous_start.format("%Y-%m").to_string(),
        previous_net_total: Money::from_halalas(previous_total),
        current_net_total: Money::from_halalas(current_total),
        net_difference: Money::from_halalas(current_total - previous_total),
        items,
        // Filled by the caller: the names are read from the database.
        names: Vec::new(),
    }
}

fn changed_codes(old: Option<&Payslip>, new: Option<&Payslip>) -> Vec<String> {
    let sums = |p: Option<&Payslip>| -> HashMap<(String, LineKind), i64> {
        let mut map = HashMap::new();
        for line in p.map_or(&[][..], |p| p.lines.as_slice()) {
            // The days of annual leave shown apart are still that pay (T-0280 S7): a month of leave is no cut of it.
            // The days before a salary change belong to it in the same way.
            let code = if is_paid_leave(&line.code) || is_salary_change(&line.code) {
                line.component()
            } else {
                &line.code
            };
            *map.entry((code.to_owned(), line.kind)).or_default() += line.amount;
        }
        map
    };
    let (a, b) = (sums(old), sums(new));
    let mut codes: BTreeSet<String> = BTreeSet::new();
    for key in a.keys().chain(b.keys()) {
        if a.get(key) != b.get(key) {
            codes.insert(key.0.clone());
        }
    }
    codes.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runs::RunStatus;
    use kernel::Timestamp;

    /// T-0253 S2: the facts of a payslip stored before half days read as they were, and are sent as they were.
    #[test]
    fn facts_stored_before_half_days_keep_reading() {
        let stored = serde_json::json!({
            "absent_days": 2, "late_minutes": 15, "unpaid_leave_days": 3, "overtime_minutes": 0,
            "attendance_computed_to": "2026-11-30"
        });
        let facts: PayslipFacts = serde_json::from_value(stored).unwrap();
        assert_eq!((facts.absent_days, facts.unpaid_leave_days), (2, 3));
        assert_eq!(facts.days_x100, None);
        assert!(
            serde_json::to_value(&facts)
                .unwrap()
                .get("days_x100")
                .is_none()
        );

        // With a half the exact figures travel beside the whole days.
        let half = PayslipFacts {
            absent_days: 0,
            unpaid_leave_days: 1,
            days_x100: crate::calc::DaysX100::when_not_whole(50, 150),
            ..facts
        };
        let sent = serde_json::to_value(&half).unwrap();
        assert_eq!(
            sent["days_x100"],
            serde_json::json!({ "absent": 50, "unpaid_leave": 150 })
        );
        assert_eq!(serde_json::from_value::<PayslipFacts>(sent).unwrap(), half);
    }

    #[test]
    fn leave_shown_apart_is_no_change_of_pay() {
        use crate::calc::{PaidLeaveDifference, leave_lines};
        let with = |way: PaidLeaveDifference| Payslip {
            lines: leave_lines(way),
            ..slip(1, "E-1", 1_320_000, 0)
        };
        let month = with(PaidLeaveDifference::InPay);
        let apart = with(PaidLeaveDifference::OwnLines);
        assert_ne!(month.lines, apart.lines);
        assert!(changed_codes(Some(&month), Some(&apart)).is_empty());
        // A cut of the basic wage is one, and named as the basic wage.
        let mut less = apart.clone();
        let leave = less.lines.iter_mut().find(|l| l.code == "PAID_LEAVE_BASIC");
        leave.unwrap().amount -= 1;
        assert_eq!(changed_codes(Some(&apart), Some(&less)), ["BASIC"]);
    }

    fn run() -> PayrollRun {
        let start = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
        PayrollRun {
            id: Uuid::from_u128(1),
            legal_entity_id: Uuid::from_u128(2),
            month: "2026-11".to_owned(),
            period_start: CivilDate::from_naive(start),
            period_end: CivilDate::from_naive(NaiveDate::from_ymd_opt(2026, 11, 30).unwrap()),
            attendance_window: crate::windows::AttendanceWindow {
                from: CivilDate::from_naive(start),
                to: CivilDate::from_naive(NaiveDate::from_ymd_opt(2026, 11, 30).unwrap()),
            },
            status: RunStatus::Calculated,
            skipped_at: None,
            skip_reason: None,
            approval_request_id: None,
            employee_count: 0,
            gross_total: Money::from_halalas(0),
            deduction_total: Money::from_halalas(0),
            net_total: Money::from_halalas(0),
            employer_contribution_total: Money::from_halalas(0),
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
            is_trial: false,
            payment: None,
            previous_month_skipped: None,
            pay_group_id: uuid::Uuid::nil(),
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

    fn slip(employee: u128, code: &str, basic: i64, absence: i64) -> Payslip {
        let mut lines = vec![PayLine {
            code: "BASIC".to_owned(),
            kind: LineKind::Earning,
            amount: basic,
            quantity: None,
            quantity_x100: None,
            unit: None,
            rate_bp: None,
            name_ar: None,
            name_en: None,
            overtime: None,
            correction: None,
            earlier_month: None,
            column_part: None,
            of_code: None,
            formula: None,
        }];
        if absence > 0 {
            lines.push(PayLine {
                code: "ABSENCE".to_owned(),
                kind: LineKind::Deduction,
                amount: absence,
                quantity: None,
                quantity_x100: None,
                unit: None,
                rate_bp: None,
                name_ar: None,
                name_en: None,
                overtime: None,
                correction: None,
                earlier_month: None,
                column_part: None,
                of_code: None,
                formula: None,
            });
        }
        Payslip {
            work_days: crate::work_days::work_days(30, 30, true, &[], None, Default::default()),
            id: Uuid::from_u128(employee + 100),
            run_id: Uuid::nil(),
            employee_id: Uuid::from_u128(employee),
            employee_code: code.to_owned(),
            gosi_regime: None,
            days_in_period: 30,
            employed_days: 30,
            gross_amount: Money::from_halalas(basic),
            deduction_amount: Money::from_halalas(absence),
            net_amount: Money::from_halalas(basic - absence),
            employer_contribution: Money::from_halalas(0),
            lines,
            facts: PayslipFacts {
                outside_run: Vec::new(),
                salary_changes: Vec::new(),
                employment: None,
                attendance: None,
                deduction_limit: None,
                absent_days: 0,
                late_minutes: 0,
                unpaid_leave_days: 0,
                days_x100: None,
                early_leave_minutes: 0,
                short_minutes: 0,
                missing_punch_days: 0,
                overtime_minutes: 0,
                attendance_computed_to: None,
                carried_forward: vec![],
                sources: Vec::new(),
                component_names: Vec::new(),
                formula_stops: Vec::new(),
                insurable_wage: None,
                insurable_commission: None,
                gosi_basis: None,
                gosi_reduction: None,
                gosi_branches: Vec::new(),
                words: 1,
            },
            warnings: vec![],
            component_names: vec![],
            payment: None,
            held_amount: None,
            social_insurance: None,
        }
    }

    #[test]
    fn the_comparison_lists_new_removed_changed_and_same() {
        let previous = vec![
            slip(1, "E001", 500_000, 0),
            slip(2, "E002", 400_000, 0),
            slip(3, "E003", 300_000, 0),
        ];
        let current = vec![
            slip(1, "E001", 500_000, 0),
            slip(2, "E002", 400_000, 20_000),
            slip(4, "E004", 600_000, 0),
        ];
        let start = NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
        let result = compare(&run(), Some(Uuid::from_u128(9)), start, &previous, &current);
        assert_eq!(result.previous_month, "2026-10");
        assert_eq!(result.previous_net_total.halalas(), 1_200_000);
        assert_eq!(result.current_net_total.halalas(), 1_480_000);
        assert_eq!(result.net_difference.halalas(), 280_000);
        let by_code: Vec<(&str, ComparisonChange, i64)> = result
            .items
            .iter()
            .map(|i| {
                (
                    i.employee_code.as_str(),
                    i.change,
                    i.net_difference.halalas(),
                )
            })
            .collect();
        assert_eq!(
            by_code,
            vec![
                ("E004", ComparisonChange::New, 600_000),
                ("E003", ComparisonChange::Removed, -300_000),
                ("E002", ComparisonChange::Changed, -20_000),
                ("E001", ComparisonChange::Same, 0),
            ]
        );
        assert_eq!(result.items[2].changed_codes, vec!["ABSENCE".to_owned()]);
    }

    #[test]
    fn previous_month_of_january_is_december() {
        let jan = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
        assert_eq!(
            previous_month(jan),
            NaiveDate::from_ymd_opt(2026, 12, 1).unwrap()
        );
    }
}
