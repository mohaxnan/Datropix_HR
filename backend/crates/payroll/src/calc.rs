//! The pure payroll arithmetic of one employee in one month (card T-0121). No I/O: the run service
//! gathers the inputs, this module turns them into payslip lines. Money is integer halalas; every
//! ratio is computed as an exact fraction in `i128` and rounded ONCE per line, half away from zero
//! (D3). The rules (decisions D2–D8 of the card):
//! - fixed components (contract basic / housing / other + recurring components) are paid in full
//!   for a full month and pro rata `employed days / days in the month` otherwise;
//! - the daily wage is the full monthly wage / 30 (Saudi practice); absence days and unpaid leave
//!   days are deducted at the daily wage;
//! - somebody who joins inside the month: his fixed components may be shown in full with the difference for the days
//!   before joining as lines of their own ([`JoinerDifference`], T-0278 S7). Those lines are EARNINGS below zero, so the
//!   gross, the wage due and everything measured on them are the same as when the difference is inside the pay;
//! - both rules above are the built-in values of [`DayRules`] (T-0251 S1): the run carries what the company
//!   chose when it was opened, the days of the month as the divisor of the daily wage and the daily wage
//!   for a month worked in part. What the law says holds beside it ([`DayPrice`], T-0286): a day taken off never costs more than
//!   1 / 30, a day added and an overtime hour never give less, and the Art. 70 penalty cap keeps 30 days;
//! - a half-day leave (T-0253 S2): unpaid leave and absence are counted in hundredths of a day when a month has
//!   a half ([`DaysX100`]: 50 for an unpaid half, 50 for an absence of the other half of a leave day). The line is
//!   the hundredths at the same daily wage, as ONE fraction with ONE rounding, so two halves are a whole day to the
//!   halala; a month of whole days is calculated exactly as before;
//! - sick days below full pay (Art. 117) lose the unpaid share of the same daily wage (T-0169);
//! - the minute wage is the monthly wage / (30 × daily minutes), daily minutes = contract weekly
//!   hours × 60 / work days per week; late minutes above the monthly allowance are deducted at it
//!   when the company chose `MINUTE_RATE`, never more than the wage of the day for one day; early leave and
//!   short hours the same way, from the attendance sheet only (T-0149, [`AttendanceMinutes`]);
//! - days HR adds or takes off by hand are worth the same daily wage (T-0198d);
//! - overtime (Labour Law Art. 107): per hour the hourly wage PLUS 50 % of the hourly BASIC wage. The
//!   hourly wage is the monthly wage / 30 / 8, or / the contract's day when that is shorter; the
//!   company may choose the contract's day also when it is longer (T-0218, [`OvertimeDayRule`]);
//! - GOSI: contribution wage = basic + housing of the contract (also when a formula pays more housing), and the fixed monthly
//!   commission when the rate version counts it (T-0291), bounded by the regime's minimum / maximum, pro rata
//!   for a part month; employee share deducted, employer share reported (not paid to the employee).

use std::cmp::Ordering;
use std::collections::BTreeMap;

use chrono::NaiveDate;
use kernel::CivilDate;
use serde::{Deserialize, Serialize};
use tenancy::settings::OvertimeDayRule;
use uuid::Uuid;

use crate::components::MAX_AMOUNT;
use crate::formula::exact::Rounding;
use crate::formula::{
    Exact, Formula, Limits, LineProblem, Part, Value, Values, Variable, work_out_line,
};
use crate::item_base::{
    self, ABSENCE, ItemBase, MISSING_PUNCH, OVERTIME, OwnFormula, UNPAID_LEAVE, at_its_base,
    value_of,
};

/// The longest day the default overtime rule divides by (the ministry's guide, T-0218).
const EIGHT_HOURS: i128 = 8 * 60;
/// Art. 107: the part of the basic wage paid on top for an overtime hour, in basis points: the least an
/// overtime policy pays (T-0237).
pub const LEGAL_OVERTIME_PREMIUM_BP: i32 = attendance::policies::LEGAL_PREMIUM_BP;
/// A whole wage in basis points.
const WHOLE_BP: i128 = 10_000;

/// Days of the month the daily wage divides by (Saudi practice, D2): the built-in day basis, and what the least of an overtime
/// hour and the Art. 70 cap always divide by.
pub const DAYS_PER_MONTH_BASIS: i128 = 30;

/// The line of the contract's housing allowance.
pub(crate) const HOUSING: &str = "HOUSING";

/// What the monthly wage is divided by for the wage of a day (T-0251 S1, T-0286): of absence, unpaid leave, the unpaid share of sick
/// days, days added or taken off by hand, the minute wage of late, early-leave and short minutes, and the hour of overtime. The law
/// holds beside it: a day or a minute taken off never costs more than 1 / 30 of the full wage a day, a day added and an hour of
/// overtime never give less than by 30 days. That overtime follows the choice is a decision of this system; what the reference pays
/// for it is not confirmed yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub enum DayBasis {
    /// 30 days, whatever the month (Labour Law Art. 2; the built-in value).
    #[default]
    #[serde(rename = "DAYS_30")]
    Days30,
    /// The days of the month: 28 to 31.
    #[serde(rename = "CALENDAR_DAYS")]
    CalendarDays,
    /// 24 working days, whatever the month.
    #[serde(rename = "DAYS_24")]
    Days24,
    /// 26 working days, whatever the month.
    #[serde(rename = "DAYS_26")]
    Days26,
}

impl DayBasis {
    pub const fn as_db(self) -> &'static str {
        match self {
            DayBasis::Days30 => "DAYS_30",
            DayBasis::CalendarDays => "CALENDAR_DAYS",
            DayBasis::Days24 => "DAYS_24",
            DayBasis::Days26 => "DAYS_26",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "DAYS_30" => Some(DayBasis::Days30),
            "CALENDAR_DAYS" => Some(DayBasis::CalendarDays),
            "DAYS_24" => Some(DayBasis::Days24),
            "DAYS_26" => Some(DayBasis::Days26),
            _ => None,
        }
    }
}

/// How the fixed components of a month worked in part (joined or left inside it) are paid (T-0251 S1). A full
/// month is always paid in full, and no value pays less than the employed days over the days of the month (ADR-0018, T-0286).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Proration {
    /// Employed days over the days of the month (the built-in value).
    #[default]
    CalendarDays,
    /// Employed days at the wage of a day of the [`DayBasis`], never more than the full amount: with 30 days,
    /// 16 employed days pay 16 / 30 in every month.
    DayBasis,
    /// A joiner loses 1 / 30 of the amount for each day before he joined, in every month, also one of 31 days; a
    /// leaver is paid as DAY_BASIS with 30 days. The whole rule is [`days_of_thirty`] (T-0278 S7).
    DaysBeforeJoining,
    /// The worked days, counted as [`WorkedDays`] says, at the wage of a day of the [`DayBasis`] (T-0287).
    ByParts,
}

impl Proration {
    pub const fn as_db(self) -> &'static str {
        match self {
            Proration::CalendarDays => "CALENDAR_DAYS",
            Proration::DayBasis => "DAY_BASIS",
            Proration::DaysBeforeJoining => "DAYS_BEFORE_JOINING",
            Proration::ByParts => "BY_PARTS",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "CALENDAR_DAYS" => Some(Proration::CalendarDays),
            "DAY_BASIS" => Some(Proration::DayBasis),
            "DAYS_BEFORE_JOINING" => Some(Proration::DaysBeforeJoining),
            "BY_PARTS" => Some(Proration::ByParts),
            _ => None,
        }
    }
}

/// How a number of days is counted (T-0287).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CountedBy {
    /// The days of the calendar.
    #[default]
    Calendar,
    /// A fixed number of days a month.
    Fixed,
}

/// How many days somebody worked in a part month, with [`Proration::ByParts`] (T-0287): the days of the calendar, or a month of a
/// fixed number of days. Of 30: 30 less the days before he joined, for a leaver his days ([`days_of_thirty`]). Of 24 or 26: his days,
/// at most that number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct WorkedDays {
    pub by: CountedBy,
    /// 24, 26 or 30 with FIXED, null with CALENDAR.
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub days: Option<i32>,
}

impl WorkedDays {
    pub const CALENDAR: Self = WorkedDays {
        by: CountedBy::Calendar,
        days: None,
    };

    pub const fn fixed(days: i32) -> Self {
        WorkedDays {
            by: CountedBy::Fixed,
            days: Some(days),
        }
    }

    /// The fixed number as the database keeps it; NULL = the calendar.
    pub(crate) const fn as_db(self) -> Option<i32> {
        match self.by {
            CountedBy::Calendar => None,
            CountedBy::Fixed => self.days,
        }
    }

    pub(crate) fn from_db(days: Option<i32>) -> Self {
        days.map_or(Self::CALENDAR, Self::fixed)
    }

    /// Of `employed` days in the employment, `before` days after the month began.
    fn counted(self, before: i64, employed: i64, days_in_month: i64) -> i64 {
        match self.as_db() {
            None => employed,
            Some(30) => days_of_thirty(before, employed, days_in_month).paid,
            Some(days) => employed.min(i64::from(days)),
        }
    }
}

/// How the payslip shows what somebody who joins inside the month is not paid for the days before (T-0278 S7). It
/// never changes what he is paid, only the lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum JoinerDifference {
    /// Each fixed component is the amount paid (the built-in value).
    #[default]
    InPay,
    /// Each fixed component is shown as if he had been there from the first day, and the difference is a line of its
    /// own below zero: JOINER_DIFFERENCE_BASIC, and JOINER_DIFFERENCE_ALLOWANCE for each allowance.
    OwnLines,
}

impl JoinerDifference {
    pub const fn as_db(self) -> &'static str {
        match self {
            JoinerDifference::InPay => "IN_PAY",
            JoinerDifference::OwnLines => "OWN_LINES",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "IN_PAY" => Some(JoinerDifference::InPay),
            "OWN_LINES" => Some(JoinerDifference::OwnLines),
            _ => None,
        }
    }
}

/// How the payslip shows what somebody is paid for the days of his annual leave (T-0280 S7). It never changes what he is paid,
/// only the lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PaidLeaveDifference {
    /// The leave is inside each fixed component (the built-in value).
    #[default]
    InPay,
    /// Each fixed component is shown without those days, and they are a line of their own beside it: PAID_LEAVE_BASIC, and
    /// PAID_LEAVE_ALLOWANCE for each allowance. The two lines add up to the component to the halala.
    OwnLines,
}

impl PaidLeaveDifference {
    pub const fn as_db(self) -> &'static str {
        match self {
            PaidLeaveDifference::InPay => "IN_PAY",
            PaidLeaveDifference::OwnLines => "OWN_LINES",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "IN_PAY" => Some(PaidLeaveDifference::InPay),
            "OWN_LINES" => Some(PaidLeaveDifference::OwnLines),
            _ => None,
        }
    }
}

/// A month worked in part, counted as 30 days ([`Proration::DaysBeforeJoining`]). The three add up to 30.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DaysOfThirty {
    /// Days of the 30 that are paid.
    pub paid: i64,
    /// Days of the 30 taken for the days before he joined.
    pub before_joining: i64,
    /// Days of the 30 taken for the days after he left.
    pub after_leaving: i64,
}

/// THE RULE of [`Proration::DaysBeforeJoining`], here and nowhere else (T-0278 S7): how many of 30 days a month worked in
/// part pays. `before` = calendar days of the month before he joined, `employed` = days inside the employment.
/// - Joined and still there at the end of the month: 30 less the days before he joined, whatever the month's length.
/// - Left without joining in the month: his days, at most 30.
/// - Joined and left in one month: the smaller of the two.
/// - Whoever worked a day is paid at least one day (somebody who joins on the 31st), and never more than 30.
///
/// Confirmed for a month of 31 days; for months of 28 and 30 days the rule is our choice until there is evidence.
pub fn days_of_thirty(before: i64, employed: i64, days_in_month: i64) -> DaysOfThirty {
    const MONTH: i64 = 30;
    if employed <= 0 {
        return DaysOfThirty {
            paid: 0,
            before_joining: 0,
            after_leaving: MONTH,
        };
    }
    let before = before.max(0);
    let stays = before + employed >= days_in_month;
    // What he would be paid had he been there from the first day.
    let from_the_first = if stays {
        MONTH
    } else {
        (before + employed).min(MONTH)
    };
    let after_joining = MONTH - before;
    let paid = match (before, stays) {
        (0, _) => from_the_first,
        (_, true) => after_joining,
        (_, false) => employed.min(after_joining),
    }
    .clamp(1, MONTH);
    DaysOfThirty {
        paid,
        before_joining: from_the_first - paid,
        after_leaving: MONTH - from_the_first,
    }
}

/// What a salary that changes inside the month pays for the days before the change (T-0280 S7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SalaryChangeInMonth {
    /// The whole month is paid by what is in force on his last paid day of it (the built-in value).
    #[default]
    WholeMonth,
    /// The days before the change are paid at the pay of those days: the new pay of the whole month, and the difference on
    /// lines of its own, SALARY_CHANGE_BASIC and SALARY_CHANGE_ALLOWANCE for each allowance.
    FromItsDay,
}

impl SalaryChangeInMonth {
    pub const fn as_db(self) -> &'static str {
        match self {
            SalaryChangeInMonth::WholeMonth => "WHOLE_MONTH",
            SalaryChangeInMonth::FromItsDay => "FROM_ITS_DAY",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "WHOLE_MONTH" => Some(SalaryChangeInMonth::WholeMonth),
            "FROM_ITS_DAY" => Some(SalaryChangeInMonth::FromItsDay),
            _ => None,
        }
    }
}

/// The day rules a run is calculated with (T-0251 S1): taken from the payroll calculation settings when the run
/// was opened and kept. The default is the behaviour before the settings existed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DayRules {
    pub day_basis: DayBasis,
    pub proration: Proration,
    /// Always sent (T-0278 S7).
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub joiner_difference: JoinerDifference,
    /// Always sent (T-0280 S7).
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub paid_leave_difference: PaidLeaveDifference,
    /// Always sent (T-0280 S7).
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub salary_change_in_month: SalaryChangeInMonth,
    /// With the proration BY_PARTS: how the worked days of a part month are counted; the calendar otherwise. Always sent (T-0287).
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub worked_days: WorkedDays,
}

impl DayRules {
    /// The company divides its months otherwise than before there was a choice.
    fn chosen(self) -> bool {
        self.day_basis != DayBasis::default() || self.proration != Proration::default()
    }

    /// How a day of a month of `days_in_month` days is priced.
    pub fn day_price(self, days_in_month: i64) -> DayPrice {
        DayPrice {
            day_basis: self.day_basis,
            days_in_month,
        }
    }
}

impl Default for DayPrice {
    /// The built-in basis, for which every month has 30 days.
    fn default() -> Self {
        DayRules::default().day_price(30)
    }
}

/// What a day of one month costs and gives (T-0286). The law has one day, 1 / 30 of the full wage (ADR-0018): a day taken off never
/// costs more and a day paid on top never gives less, whatever the company divides its months by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DayPrice {
    pub day_basis: DayBasis,
    /// Days of the calendar month.
    pub days_in_month: i64,
}

impl DayPrice {
    const LAW: i64 = 30;

    /// The days the company divides a month by. A base of an item's own is divided by them, and [`at_its_base`] keeps the result
    /// within the law.
    pub fn chosen(self) -> i64 {
        match self.day_basis {
            DayBasis::Days30 => 30,
            DayBasis::CalendarDays => self.days_in_month.max(1),
            DayBasis::Days24 => 24,
            DayBasis::Days26 => 26,
        }
    }

    /// What the full wage is divided by for a day, or the minutes of a day, taken off.
    pub fn taken_off(self) -> i64 {
        self.chosen().max(Self::LAW)
    }

    /// What the full wage is divided by for a day added and for the day of an overtime hour. Should overtime have to keep 30 days
    /// (T-0286, not confirmed against the reference), it is [`EmployeeMonth::added_divisor`] and the frames beside it that change.
    pub fn added(self) -> i64 {
        self.chosen().min(Self::LAW)
    }
}

/// Hundredths of one day.
pub const DAY_X100: i64 = 100;
/// Hundredths of half a day.
const HALF_X100: i64 = 50;

/// The absence and the unpaid leave of a month in hundredths of a day (T-0253 S2): what the month is calculated
/// with when one of them is not a whole number of days, because of a half-day leave. 150 = a day and a half.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DaysX100 {
    /// Absent days: 100 for a work day without a punch, 50 for the other half of a half-day leave.
    pub absent: i64,
    /// Unpaid leave days: 100 for a day, 50 for a half day.
    pub unpaid_leave: i64,
    /// Days on which one half was unpaid leave AND he was absent for the other half: 50 of `absent` and 50 of
    /// `unpaid_leave` each. Those days never cost more than their wage ([`calculate`] takes the halala that two
    /// roundings may add off the ABSENCE line). Not sent when 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub same_day_halves: i64,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(value: &i64) -> bool {
    *value == 0
}

impl DaysX100 {
    /// The figures to keep beside the whole days `absent / 100` and `unpaid_leave / 100`: None when both are
    /// whole days, so a month without a half is stored and calculated exactly as before.
    pub fn when_not_whole(absent: i64, unpaid_leave: i64) -> Option<Self> {
        Self::kept(absent, unpaid_leave, 0)
    }

    /// [`Self::when_not_whole`] with the days on which an unpaid half met an absent half. Such a day is kept even
    /// when the totals are whole days (two of them are 100 and 100): its cap needs it.
    pub fn kept(absent: i64, unpaid_leave: i64, same_day_halves: i64) -> Option<Self> {
        // No more such days than both figures have halves for.
        let same_day_halves = same_day_halves.clamp(0, absent.min(unpaid_leave).max(0) / HALF_X100);
        let whole = absent % DAY_X100 == 0 && unpaid_leave % DAY_X100 == 0;
        (!whole || same_day_halves > 0).then_some(DaysX100 {
            absent,
            unpaid_leave,
            same_day_halves,
        })
    }
}

/// Kind of a payslip line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LineKind {
    /// Paid to the employee (part of gross).
    Earning,
    /// Taken from the employee's pay.
    Deduction,
    /// Paid by the employer on top (GOSI employer share): not part of gross or net.
    Employer,
}

/// The unit of a line's `quantity`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LineUnit {
    Days,
    Minutes,
}

/// One self-describing payslip line (ADR-0005).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayLine {
    /// Stable English code: BASIC, HOUSING, OTHER, a recurring component code, JOINER_DIFFERENCE_BASIC and
    /// JOINER_DIFFERENCE_ALLOWANCE (the days before joining, one line per component, see `of_code`; T-0278 S7),
    /// PAID_LEAVE_BASIC and PAID_LEAVE_ALLOWANCE (the days of annual leave, in the same way; T-0280 S7),
    /// SALARY_CHANGE_BASIC and SALARY_CHANGE_ALLOWANCE (the days before a salary change, in the same way; T-0280 S7),
    /// OVERTIME, ABSENCE,
    /// UNPAID_LEAVE, SICK_LEAVE_REDUCED, LATE, EARLY_LEAVE, SHORT_HOURS, ATTENDANCE_DIFFERENCE_yyyy_mm (a day of
    /// that month changed after its sheet was confirmed; its name carries the month, T-0149), GOSI_EMPLOYEE,
    /// GOSI_EMPLOYER, WORK_DAYS_ADDED, WORK_DAYS_DEDUCTED (days entered by hand, T-0198d), CORRECTION_ADDED,
    /// CORRECTION_DEDUCTED (the difference of a corrected earlier payslip, one line per correction, T-0203),
    /// SALARY_HELD (what a court hold keeps back, T-0244), LOAN_PAYOUT (a loan paid out with the run, one line per loan
    /// with the name of its type; no wage, T-0279 S5), EARLIER_MONTH_PAY (the pay of a month since he joined, whose run was locked
    /// without him; see `earlier_month`; T-0280 S7), or the code of a one-off
    /// entry. SICK_LEAVE_REDUCED comes once per sick-pay tier of the month (T-0169).
    pub code: String,
    pub kind: LineKind,
    /// Halalas, ≥ 0: the kind gives the direction. Only JOINER_DIFFERENCE_BASIC and JOINER_DIFFERENCE_ALLOWANCE are
    /// below zero, and SALARY_CHANGE_BASIC and SALARY_CHANGE_ALLOWANCE can be: an earning that takes back what the full month's
    /// pay shows too much.
    pub amount: i64,
    /// Days or minutes the amount is for, when it is counted. Whole days: for an amount that is for a part of a
    /// day too, `quantity_x100` has the exact figure and this one is rounded down.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub quantity: Option<i64>,
    /// Only in a month with a half-day leave, with ABSENCE and UNPAID_LEAVE (T-0253 S2), with PAID_LEAVE_BASIC and
    /// PAID_LEAVE_ALLOWANCE and the components they belong to (T-0280 S7): the days in hundredths, 50 = half a day, 150 = a day
    /// and a half. Not sent for whole days and for any other line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quantity_x100: Option<i64>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub unit: Option<LineUnit>,
    /// The rate applied, in basis points: the GOSI rate, or for SICK_LEAVE_REDUCED the share of the
    /// daily wage deducted (2500 = the day is paid at 75 %).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub rate_bp: Option<i32>,
    /// The free name of a one-off entry when the run was calculated (T-0180): it stays when the name
    /// changes later. With «(يدوي)» / "(manual)" behind it when a line of the system has that name (T-0280). Not sent for any
    /// other line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_ar: Option<String>,
    /// The English name of `name_ar`. Not sent when there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_en: Option<String>,
    /// Only with OVERTIME: how the hour was priced. Not sent for payslips calculated before T-0218.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overtime: Option<OvertimeBasis>,
    /// Only with CORRECTION_ADDED and CORRECTION_DEDUCTED: whose difference this is (T-0203). Not sent for any
    /// other line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub correction: Option<CorrectedPayslip>,
    /// Only with EARLIER_MONTH_PAY: which month this is the pay of (T-0280 S7). Not sent for any other line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub earlier_month: Option<EarlierMonthPay>,
    /// Only with JOINER_DIFFERENCE_BASIC and JOINER_DIFFERENCE_ALLOWANCE (T-0278 S7), PAID_LEAVE_BASIC and PAID_LEAVE_ALLOWANCE
    /// SALARY_CHANGE_BASIC and SALARY_CHANGE_ALLOWANCE (T-0280 S7): the code of the earning the line belongs to. All lines of
    /// one earning together are what is paid of it. Not
    /// sent for any other line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of_code: Option<String>,
    /// Only with an allowance that a formula works out, and with overtime, absence, unpaid leave, sick days and minutes taken
    /// off that are not priced from the full wage (T-0280): the rule and the values of this person when the run was
    /// calculated. Not sent for any other line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formula: Option<crate::item_rules::LineFormula>,
}

impl PayLine {
    /// The earning this line is part of: `of_code`, else its own code. Whoever asks what is paid as basic salary or as
    /// housing asks this, not `code`.
    pub fn component(&self) -> &str {
        self.of_code.as_deref().unwrap_or(&self.code)
    }

    /// The money belongs to an earlier month, which the line names: it is pay of that month, not of this one, and its name is
    /// that of the line, not of its code.
    pub fn is_of_another_month(&self) -> bool {
        self.correction.is_some() || self.earlier_month.is_some()
    }
}

/// The month an EARLIER_MONTH_PAY line pays (T-0280 S7): he had joined, and its run was locked without him.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EarlierMonthPay {
    /// The decision to pay it (`PayrollLateJoiner.decision.id`).
    pub id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
    /// The code of the basic salary or of the allowance this line is for, in a run whose `day_rules.joiner_difference` is OWN_LINES.
    /// Not sent when one line pays the whole month.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
}

/// The corrected payslip whose difference a line pays or takes (T-0203).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CorrectedPayslip {
    /// The correction (`/v1/payroll/payslip-corrections/{id}/pdf`).
    pub id: Uuid,
    /// `YYYY-MM`: the month the money belongs to.
    pub month: String,
    /// Only when a salary change dated in that closed month left the difference, which is then paid by part (T-0280 S7): the code
    /// of the basic salary or of the allowance, or DAYS_AND_HOURS for overtime, added days and whatever else is priced from
    /// the wage. Not sent for a correction by hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub salary_part: Option<String>,
}

/// How the amount of an OVERTIME line was calculated (T-0218). All money in halalas:
/// `hourly_wage = monthly_wage / month_days / day hours`, `hourly_basic` the same from the basic wage,
/// `hour_amount = hourly_wage + hourly_basic × premium_bp / 10000`, and the line = hours × the hour
/// amount. Every figure here is rounded for reading; the line itself is rounded once, at the end, so
/// it can differ by a few halalas from the product of the rounded figures.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OvertimeBasis {
    /// The company's rule when the run was calculated.
    pub day_rule: OvertimeDayRule,
    /// Days the month was divided by: 30.
    pub month_days: i64,
    /// Minutes of the day the hour was priced with: 480 for 8 hours, 576 for 9.6.
    pub day_minutes: i64,
    /// Every fixed component of a full month; with `formula` on the line, what its base gives for a full month (T-0280). In a month
    /// whose pay changed inside it, this and the basic wage are those of the days that give the most for an hour.
    pub monthly_wage: i64,
    /// The basic wage of a full month.
    pub monthly_basic: i64,
    pub hourly_wage: i64,
    pub hourly_basic: i64,
    /// The part of the hourly basic wage paid on top, in basis points: 5000 = 50 %.
    pub premium_bp: i32,
    /// What one hour of overtime pays. With `whole_formula` an average: the amount of the line over its hours. The formula can pay
    /// one hour more than another.
    pub hour_amount: i64,
    /// The hours of his hour policy when the run was calculated, 3 to 12 (T-0285); `day_minutes` counts at most 8 of them, and
    /// `day_rule` did not matter. Not sent when he had none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy_hours: Option<i64>,
    /// Halalas: the hours of the policy gave less than the law, so the line is this amount (T-0285). Not sent otherwise; with
    /// `formula` on the line, its `raised_to` says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raised_to: Option<i64>,
    /// The company wrote the whole formula (T-0280): `formula` on the line says how the hours were priced, and the wages here
    /// are those of the full and the basic wage, which it may use or not. Not sent otherwise.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub whole_formula: bool,
}

/// One GOSI rate version as the calculation needs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GosiTerms {
    pub employee_rate_bp: i32,
    pub employer_rate_bp: i32,
    pub min_wage: i64,
    pub max_wage: i64,
    /// The monthly commission that counts in the contribution wage beside basic and housing (halalas): 0 when the rate version does
    /// not count it, or he has none (T-0291). Filled by [`crate::gosi::in_month`].
    pub commission: i64,
}

/// What social insurance takes of one month, in halalas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Contribution {
    /// The wage both shares are counted from.
    pub wage: i64,
    pub employee: i64,
    pub employer: i64,
}

impl GosiTerms {
    /// THE rule for the contribution of a month, for the calculation and for every list that says what it will take: `contract_wage`
    /// (basic + housing of the contract) and the commission that counts, within the bounds, for the `employed` days over the `days` of the month whatever the run's
    /// proration is, for the contribution wage of a part month is not a company choice.
    pub(crate) fn contribution(
        &self,
        contract_wage: i64,
        employed: i64,
        days: i64,
    ) -> Contribution {
        let full = (contract_wage + self.commission)
            .clamp(self.min_wage, self.max_wage.max(self.min_wage));
        let wage = if employed >= days {
            full
        } else {
            mul_div(
                i128::from(full),
                i128::from(employed.max(0)),
                i128::from(days),
            )
        };
        let share = |rate_bp: i32| mul_div(i128::from(wage), i128::from(rate_bp), 10_000);
        Contribution {
            wage,
            employee: share(self.employee_rate_bp),
            employer: share(self.employer_rate_bp),
        }
    }
}

/// Everything the calculation needs about one employee in one month.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmployeeMonth {
    pub days_in_period: i64,
    /// Days of the month inside the employment (hire date … end date).
    pub employed_days: i64,
    /// Days of the month before the hire date: 0 for whoever did not join in it.
    pub days_before_joining: i64,
    pub basic: i64,
    /// The housing of the contract. Social insurance counts this one, also when a formula pays more
    /// (ADR-0018, amendment 2); the full wage has what the formula gives for a full month.
    pub housing: i64,
    pub other: i64,
    /// (code, monthly amount) of the recurring components valid in the month. Of one in `by_formula`: what its formula
    /// gives for a full month, so that the full wage is the wage he really has.
    pub recurring: Vec<(String, i64)>,
    /// The components of `recurring`, and HOUSING, that a formula works out (T-0280): what each pays this month.
    pub by_formula: BTreeMap<String, ByFormula>,
    /// The monthly wage a day or a minute that is TAKEN OFF this month is priced from; None = `monthly_wage()`. Less than that
    /// only in a month worked in part whose formulas pay less for a day than in a full month: an absent day then costs no
    /// more of an allowance than a paid one gives (T-0280). Overtime and days added by hand keep the full wage: a deducted
    /// day is never more than it, a paid day never less (ADR-0018, amendment 1, row 7).
    pub days_wage: Option<i64>,
    /// What a day or an hour of an item is priced from when it is not that wage, by the code of the line (T-0280 S3d).
    pub bases: BTreeMap<String, ItemBase>,
    pub weekly_hours: i64,
    pub work_days_per_week: i64,
    /// Hours of a day of his hour policy (T-0285); None = he has none, and the contract decides everywhere, as in the two
    /// fields above. See [`EmployeeMonth::overtime_day_of_his`] and [`EmployeeMonth::hours_taken_off`].
    pub policy_hours: Option<i64>,
    /// Whole days; see `days_x100`.
    pub absent_days: i64,
    /// Whole days with a missing punch that somebody settled as not worked, where the company or the pay group takes them
    /// (T-0280); never also in `absent_days`, and their minutes are in no other field.
    pub not_worked_days: i64,
    pub late_minutes: i64,
    /// Whole days; see `days_x100`.
    pub unpaid_leave_days: i64,
    /// T-0253 S2: the absence and the unpaid leave in hundredths, when a half-day leave made one of them not a
    /// whole number of days; `absent_days` and `unpaid_leave_days` are then those figures rounded down. None =
    /// whole days, as in the two fields.
    pub days_x100: Option<DaysX100>,
    /// Days of approved annual leave at full pay inside the employment, in hundredths: they are in the pay already and only
    /// move to lines of their own when `rules` say so (T-0280 S7).
    pub paid_leave_x100: i64,
    /// The days of his employment in the month before his pay changed, with the pay of those days; only when `rules` pay a
    /// change from its day. What is above is the pay after the last change (T-0280 S7).
    pub earlier_pay: Vec<EarlierPay>,
    /// Days of the month before that this month counts and that had another pay (T-0288). Every count of this month has them too.
    pub days_before: Vec<DaysBefore>,
    /// Sick days paid below the full wage (Art. 117), one entry per tier; never also in
    /// `absent_days` or `unpaid_leave_days`.
    pub sick_reduced: Vec<SickReduction>,
    pub overtime_minutes: i64,
    /// Days HR added by hand, paid at the daily wage (T-0198d).
    pub days_added: i64,
    /// Days HR took off by hand, deducted at the daily wage (T-0198d).
    pub days_deducted: i64,
    /// (code, amount) one-off additions.
    pub additions: Vec<(String, i64)>,
    /// (code, amount) one-off deductions.
    pub deductions: Vec<(String, i64)>,
    pub gosi: Option<GosiTerms>,
    pub late_rule: LateRule,
    pub overtime_day: OvertimeDayRule,
    /// The part of the hourly basic wage paid on top of the hourly wage for overtime, from his overtime policy
    /// (T-0237); never below [`LEGAL_OVERTIME_PREMIUM_BP`].
    pub overtime_premium_bp: i32,
    /// Minutes of the attendance sheet that the company's policy deducts beside the late ones (T-0149).
    pub minutes: AttendanceMinutes,
    /// The day rules of the run (T-0251 S1).
    pub rules: DayRules,
    /// His days are not those of the month (T-0288): what absence, leave and lateness take together is held to the salary of the
    /// month, and [`Calculated::not_taken`] has the rest.
    pub within_the_salary: bool,
}

/// What some days of a month pay before the pay changed in it (T-0280 S7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EarlierPay {
    pub days: i64,
    /// The full monthly wage then ([`EmployeeMonth::monthly_wage`]).
    pub monthly_wage: i64,
    /// What a day taken off then is priced from ([`EmployeeMonth::wage_of_days`]).
    pub days_wage: i64,
    /// The basic wage then: overtime of those days is priced from it.
    pub basic: i64,
    /// [`EmployeeMonth::bases`] then.
    pub bases: BTreeMap<String, ItemBase>,
    /// BASIC, HOUSING, OTHER and the code of each recurring component of those days.
    pub components: BTreeMap<String, EarlierAmount>,
}

/// Days of the month before with the pay in force on them, which is another one than this month pays (T-0288).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayBefore {
    pub from: CivilDate,
    pub to: CivilDate,
    /// Halalas: the full monthly wage then.
    pub monthly_wage: i64,
    /// Halalas: the monthly wage a day or a minute taken off then is priced from.
    pub days_wage: i64,
    /// Halalas.
    pub monthly_basic: i64,
    /// What a day or an hour of an item was priced from then when it is not `days_wage`, by the code of its line. Not sent when
    /// there is none.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub bases: BTreeMap<String, ItemBase>,
}

impl PayBefore {
    /// The pay of `month`, which was read for these days.
    pub fn of(month: &EmployeeMonth, (from, to): (NaiveDate, NaiveDate)) -> Self {
        PayBefore {
            from: CivilDate::from_naive(from),
            to: CivilDate::from_naive(to),
            monthly_wage: month.monthly_wage(),
            days_wage: month.wage_of_days(),
            monthly_basic: month.basic,
            bases: month.bases.clone(),
        }
    }

    pub(crate) fn has(&self, day: NaiveDate) -> bool {
        (self.from.as_naive()..=self.to.as_naive()).contains(&day)
    }
}

/// What was not worked on the days of a [`PayBefore`]: each is priced from the pay of its own day (T-0288). The day rules, the
/// divisor and the hours of his day are those of the month that counts them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaysBefore {
    pub pay: PayBefore,
    pub absent_x100: i64,
    pub unpaid_leave_x100: i64,
    pub same_day_halves: i64,
    pub not_worked_days: i64,
    pub sick_reduced: Vec<SickReduction>,
    pub late_minutes: i64,
    pub minutes: AttendanceMinutes,
    pub overtime_minutes: i64,
}

/// Days of a month in their order with the pay that was in force on them (T-0280 S7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct WageStretch {
    pub days: i64,
    /// Halalas: the full monthly wage then.
    pub monthly_wage: i64,
    /// Halalas: the monthly wage a day or a minute taken off then is priced from.
    pub days_wage: i64,
    /// Halalas.
    pub monthly_basic: i64,
}

impl WageStretch {
    /// The same days for [`EmployeeMonth::earlier_pay`], the wage in two parts.
    pub(crate) fn as_earlier_pay(self, bases: &BTreeMap<String, ItemBase>) -> EarlierPay {
        let other = self.monthly_wage - self.monthly_basic;
        EarlierPay {
            days: self.days,
            monthly_wage: self.monthly_wage,
            days_wage: self.days_wage,
            basic: self.monthly_basic,
            bases: bases.clone(),
            components: BTreeMap::from([
                (
                    "BASIC".to_owned(),
                    EarlierAmount::Monthly(self.monthly_basic),
                ),
                ("OTHER".to_owned(), EarlierAmount::Monthly(other)),
            ]),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EarlierAmount {
    /// Halalas a month.
    Monthly(i64),
    /// What a formula gives for all the days he is paid in the month.
    OfFormula(i64),
}

impl EarlierPay {
    /// The pay of `month`, which was read for `days` of its days.
    pub fn of(month: &EmployeeMonth, days: i64) -> Self {
        let mut components: BTreeMap<String, EarlierAmount> = BTreeMap::new();
        for (code, amount) in month.components() {
            let amount = match (month.by_formula.get(code), components.get(code)) {
                (Some(ByFormula::Pays { now, .. }), _) => EarlierAmount::OfFormula(*now),
                // Worked out nowhere: the formula is a stop of the month.
                (Some(ByFormula::Stopped), _) => continue,
                // Two rows of one code are one allowance.
                (None, Some(EarlierAmount::Monthly(more))) => EarlierAmount::Monthly(more + amount),
                (None, _) => EarlierAmount::Monthly(amount),
            };
            components.insert(code.to_owned(), amount);
        }
        EarlierPay {
            days,
            monthly_wage: month.monthly_wage(),
            days_wage: month.wage_of_days(),
            basic: month.basic,
            bases: month.bases.clone(),
            components,
        }
    }
}

/// What a formula gives for an allowance of one person in the month (T-0280, [`crate::item_rules`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ByFormula {
    Pays {
        /// This month, rounded once.
        now: i64,
        /// In a full month: its part of the full wage.
        full: i64,
        /// In words.
        rule: crate::item_rules::LineFormula,
    },
    /// It cannot be worked out: no line, and the run cannot be sent.
    Stopped,
}

/// Early-leave and short minutes to deduct at the minute wage; 0 unless the company chose it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AttendanceMinutes {
    pub early_leave: i64,
    pub short: i64,
    pub days: MinuteDays,
}

/// On how many days there were minutes to deduct: what a fixed amount per occurrence is counted with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MinuteDays {
    pub late: i64,
    pub early_leave: i64,
    pub short: i64,
}

/// Sick days of one pay tier and the share of the daily wage they lose (Art. 117, T-0169).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SickReduction {
    pub days: i64,
    /// Basis points of the daily wage not paid: 2500 for a day paid at 75 %, 10000 for an unpaid day.
    pub deducted_bp: i32,
}

/// How late minutes are deducted (company settings `payroll.late_deduction` +
/// `payroll.late_allowance_minutes`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LateRule {
    pub by_minute: bool,
    pub allowance_minutes: i64,
}

/// Basis points of a day that is not paid at all.
pub const WHOLE_DAY_BP: i32 = 10_000;

/// Warning: days taken off by hand beside absence, unpaid leave or unpaid sick days (T-0216).
pub const DEDUCTED_DAYS_MAY_REPEAT: &str = "DEDUCTED_DAYS_MAY_REPEAT";
/// Warning: all those days together are more than the days of the employment in the month (T-0216).
pub const UNPAID_DAYS_OVER_EMPLOYMENT: &str = "UNPAID_DAYS_OVER_EMPLOYMENT";

/// A calculated payslip body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Calculated {
    pub lines: Vec<PayLine>,
    pub gross: i64,
    pub deductions: i64,
    pub net: i64,
    pub employer: i64,
    /// The wage both GOSI shares are counted on, within its bounds and for the days employed; `None` without GOSI terms.
    pub insurable_wage: Option<i64>,
    /// What absence, leave and lateness would have taken above the salary of the month; 0 unless `within_the_salary`.
    pub not_taken: i64,
    /// NET_NEGATIVE when the deductions exceed the gross pay, then those of `day_warnings`.
    pub warnings: Vec<&'static str>,
}

impl Calculated {
    /// Adds a line the month itself did not calculate (T-0203), behind those of its kind. It is no wage of
    /// this month: whoever adds it has read the caps before.
    pub fn add(&mut self, line: PayLine) {
        match line.kind {
            LineKind::Earning => self.gross += line.amount,
            LineKind::Deduction => self.deductions += line.amount,
            LineKind::Employer => self.employer += line.amount,
        }
        self.net = self.gross - self.deductions;
        if self.net >= 0 {
            self.warnings.retain(|code| *code != "NET_NEGATIVE");
        }
        let place = self.lines.partition_point(|l| l.kind <= line.kind);
        self.lines.insert(place, line);
    }
}

/// Lines that are pay not earned (no work, no pay) rather than deductions from the wage due. Sick
/// days belong here: Art. 117 itself sets the wage of the day at 75 % or zero, so the rest was never
/// due and is not an Art. 92 deduction from a wage (T-0169). In the order of a payslip.
const NOT_EARNED: [&str; 7] = [
    "ABSENCE",
    MISSING_PUNCH,
    "UNPAID_LEAVE",
    SICK_LEAVE_REDUCED,
    "LATE",
    EARLY_LEAVE,
    SHORT_HOURS,
];

/// The line codes of minutes the attendance sheet deducts (T-0149).
pub const EARLY_LEAVE: &str = "EARLY_LEAVE";
pub const SHORT_HOURS: &str = "SHORT_HOURS";

/// The line codes of the days HR adds or takes off by hand (T-0198d). Taking days off is a deduction
/// HR entered, like the other entries: it is not in [`NOT_EARNED`].
pub const WORK_DAYS_ADDED: &str = "WORK_DAYS_ADDED";
pub const WORK_DAYS_DEDUCTED: &str = "WORK_DAYS_DEDUCTED";

/// The line codes of the days before joining (T-0278 S7), of the basic salary and of an allowance.
pub const JOINER_DIFFERENCE_BASIC: &str = "JOINER_DIFFERENCE_BASIC";
pub const JOINER_DIFFERENCE_ALLOWANCE: &str = "JOINER_DIFFERENCE_ALLOWANCE";

/// A line of the days before joining: part of the fixed pay, below zero.
pub fn is_joiner_difference(code: &str) -> bool {
    code == JOINER_DIFFERENCE_BASIC || code == JOINER_DIFFERENCE_ALLOWANCE
}

/// The line codes of the days of annual leave (T-0280 S7), of the basic salary and of an allowance.
pub const PAID_LEAVE_BASIC: &str = "PAID_LEAVE_BASIC";
pub const PAID_LEAVE_ALLOWANCE: &str = "PAID_LEAVE_ALLOWANCE";

/// A line of the days of annual leave: part of the fixed pay.
pub fn is_paid_leave(code: &str) -> bool {
    code == PAID_LEAVE_BASIC || code == PAID_LEAVE_ALLOWANCE
}

/// The line codes of the days before a salary change inside the month (T-0280 S7), of the basic salary and of an allowance.
pub const SALARY_CHANGE_BASIC: &str = "SALARY_CHANGE_BASIC";
pub const SALARY_CHANGE_ALLOWANCE: &str = "SALARY_CHANGE_ALLOWANCE";

/// Is it the difference that the days before a salary change make?
pub fn is_salary_change(code: &str) -> bool {
    code == SALARY_CHANGE_BASIC || code == SALARY_CHANGE_ALLOWANCE
}

/// The days before a change for the worse: they bring more than the new pay, so the line is above zero. It is never called an increase
/// (q1145-2).
pub(crate) fn is_salary_cut(line: &PayLine) -> bool {
    is_salary_change(&line.code) && line.amount > 0
}

/// A line that is a part of the fixed component in its `of_code`: no pay of its own.
pub fn is_part_of_component(code: &str) -> bool {
    is_joiner_difference(code) || is_paid_leave(code) || is_salary_change(code)
}

/// The days of annual leave a payslip shows on lines of their own, in hundredths; 0 = none. Every component has the same days.
pub(crate) fn shown_leave_x100(lines: &[PayLine]) -> i64 {
    lines
        .iter()
        .filter(|line| is_paid_leave(&line.code))
        .filter_map(days_x100_of)
        .max()
        .unwrap_or(0)
}

/// The quantity of a line counted in days, in hundredths.
pub(crate) fn days_x100_of(line: &PayLine) -> Option<i64> {
    line.quantity_x100
        .or_else(|| line.quantity.map(|days| days * DAY_X100))
}

/// The line codes of a corrected earlier payslip (T-0203): what was paid too little, what is taken back.
pub const CORRECTION_ADDED: &str = "CORRECTION_ADDED";
pub const CORRECTION_DEDUCTED: &str = "CORRECTION_DEDUCTED";

/// What the run's own deduction entries take, the days taken off by hand included.
pub fn manual_deductions(month: &EmployeeMonth) -> i64 {
    let entered: i64 = month.deductions.iter().map(|(_, amount)| amount).sum();
    entered + month.days_taken_off(month.days_deducted)
}

/// The line code of the unpaid share of sick days.
pub const SICK_LEAVE_REDUCED: &str = "SICK_LEAVE_REDUCED";

/// The wage due for the month (Labour Law Art. 93, T-0125): the earnings minus the pay not earned
/// (absence, unpaid leave, the unpaid share of sick days, late minutes). Never negative.
pub fn wage_due(result: &Calculated) -> i64 {
    wage_due_of(result.gross, &result.lines)
}

/// [`wage_due`] of a stored payslip. What a corrected earlier payslip brings is wage of that month, not of
/// this one (T-0203), so is an earlier month since he joined, and a loan paid out with the run is no wage (T-0279 S5).
pub(crate) fn wage_due_of(gross: i64, lines: &[PayLine]) -> i64 {
    let of_other_months_or_not_earned: i64 = lines
        .iter()
        .filter(|l| match l.kind {
            LineKind::Earning => {
                let codes = [
                    CORRECTION_ADDED,
                    crate::late_joiners::LINE_CODE,
                    loans::run_payout::LINE_CODE,
                ];
                codes.contains(&l.code.as_str())
            }
            LineKind::Deduction => NOT_EARNED.contains(&l.code.as_str()),
            LineKind::Employer => false,
        })
        .map(|l| l.amount)
        .sum();
    (gross - of_other_months_or_not_earned).max(0)
}

/// Art. 93: the deductions from the wage (the Art. 92 list: loans, penalties, the run's deduction
/// entries AND the GOSI employee share, T-0128) stay at or below half the wage due, rounded down.
pub fn half_wage_cap(wage_due: i64) -> i64 {
    wage_due.max(0) / 2
}

/// The statutory contributions taken from the wage (the GOSI employee share). Art. 92 lists them
/// among the deductions allowed without consent and Art. 93 caps ALL of them at half the wage due,
/// so they use up the half-wage budget first (T-0128; LEGAL-CONFIRM with counsel, T-0116 L127-11).
pub fn statutory_deductions(result: &Calculated) -> i64 {
    result
        .lines
        .iter()
        .filter(|l| l.kind == LineKind::Deduction && l.code == "GOSI_EMPLOYEE")
        .map(|l| l.amount)
        .sum()
}

/// Everything taken from the wage due: every deduction that is not pay not earned, the statutory
/// contributions included (T-0229).
pub(crate) fn of_the_wage(result: &Calculated) -> i64 {
    result
        .lines
        .iter()
        .filter(|l| l.kind == LineKind::Deduction && !NOT_EARNED.contains(&l.code.as_str()))
        .map(|l| l.amount)
        .sum()
}

/// What the Art. 93 half-wage budget leaves for loans, penalties and the run's deduction entries
/// after the statutory contributions. Never negative.
pub fn deduction_budget(result: &Calculated) -> i64 {
    (half_wage_cap(wage_due(result)) - statutory_deductions(result)).max(0)
}

/// Art. 70: the penalties of one kind in one month stay at or below 5 days' wage; the daily wage
/// is basic / 30 (the discipline module's basis, T-0124 D6), rounded down.
pub fn monthly_penalty_cap(basic: i64) -> i64 {
    i64::try_from(i128::from(basic.max(0)) * 5 / DAYS_PER_MONTH_BASIS).unwrap_or(i64::MAX)
}

/// `value × numerator / denominator`, rounded half away from zero. A zero denominator gives 0.
pub fn mul_div(value: i128, numerator: i128, denominator: i128) -> i64 {
    if denominator == 0 {
        return 0;
    }
    let product = value * numerator;
    let half = denominator.abs() / 2;
    let rounded = if (product >= 0) == (denominator > 0) {
        (product.abs() + half) / denominator.abs()
    } else {
        -((product.abs() + half) / denominator.abs())
    };
    i64::try_from(rounded).unwrap_or(if rounded > 0 { i64::MAX } else { i64::MIN })
}

pub(crate) fn line(code: &str, kind: LineKind, amount: i64) -> PayLine {
    PayLine {
        code: code.to_owned(),
        kind,
        amount,
        quantity: None,
        quantity_x100: None,
        unit: None,
        rate_bp: None,
        name_ar: None,
        name_en: None,
        overtime: None,
        correction: None,
        earlier_month: None,
        of_code: None,
        formula: None,
    }
}

/// Minutes of the contract's day: the weekly hours over the work days.
pub(crate) fn day_minutes(weekly_hours: i64, work_days_per_week: i64) -> i64 {
    weekly_hours.max(1) * 60 / work_days_per_week.max(1)
}

/// The late minutes of a month, those of one day counted up to the length of his day (contract
/// weekly hours / work days): being late never costs more than the wage of the day (T-0218).
pub fn late_within_the_day(
    late_by_day: impl Iterator<Item = i64>,
    weekly_hours: i64,
    work_days_per_week: i64,
) -> i64 {
    let day = day_minutes(weekly_hours, work_days_per_week);
    late_by_day.map(|minutes| minutes.min(day)).sum()
}

/// `days` at the daily wage of `monthly_wage`: the full monthly wage / `divisor` (D2: 30 unless the run's
/// day basis says the days of the month, T-0251), rounded once.
fn days_of_wage(monthly_wage: i64, days: i64, divisor: i128) -> i64 {
    mul_div(i128::from(monthly_wage), i128::from(days.max(0)), divisor)
}

/// The line of `days` whole days at the daily wage, as [`calculate`] writes it in a month of this `price` (T-0203).
pub(crate) fn days_line(
    code: &str,
    kind: LineKind,
    monthly_wage: i64,
    days: i64,
    price: DayPrice,
) -> PayLine {
    let divisor = match kind {
        LineKind::Deduction => price.taken_off(),
        LineKind::Earning | LineKind::Employer => price.added(),
    };
    let amount = days_of_wage(monthly_wage, days, i128::from(divisor));
    counted(code, kind, amount, days, LineUnit::Days)
}

pub(crate) fn counted(
    code: &str,
    kind: LineKind,
    amount: i64,
    quantity: i64,
    unit: LineUnit,
) -> PayLine {
    PayLine {
        quantity: Some(quantity),
        unit: Some(unit),
        ..line(code, kind, amount)
    }
}

/// The share of a fixed component that a month pays: `paid / whole` of it, and `shown / whole` as if he had been there
/// from the first day; with the days that stand on the lines.
struct PaidPart {
    paid_days: i64,
    shown_days: i64,
    paid: i64,
    shown: i64,
    whole: i64,
}

impl PaidPart {
    /// What the proration of `rules` pays of a fixed component in a month of `days_in_month` days with `employed` of them
    /// inside the employment, `before` days after the month began: never less than those days of the calendar (ADR-0018).
    fn of(rules: DayRules, days_in_month: i64, before: i64, employed: i64) -> Self {
        let counted = Self::counted(rules, days_in_month, before, employed);
        let by_calendar = Self::counted(DayRules::default(), days_in_month, before, employed);
        if counted.paid * by_calendar.whole < by_calendar.paid * counted.whole {
            by_calendar
        } else {
            counted
        }
    }

    fn counted(rules: DayRules, days_in_month: i64, before: i64, employed: i64) -> Self {
        let from_the_first = employed + before.max(0);
        let whole = match rules.proration {
            Proration::DaysBeforeJoining if employed < days_in_month => {
                let days = days_of_thirty(before, employed, days_in_month);
                let shown = days.paid + days.before_joining;
                return PaidPart {
                    paid_days: days.paid,
                    shown_days: shown,
                    paid: days.paid,
                    shown,
                    whole: shown + days.after_leaving,
                };
            }
            Proration::ByParts if employed < days_in_month => {
                let whole = rules.day_price(days_in_month).chosen();
                let days = |before, employed| {
                    let days = rules.worked_days.counted(before, employed, days_in_month);
                    days.clamp(0, whole)
                };
                // As if he had been there from the first day: a month to its end is the whole of it.
                let shown = if from_the_first >= days_in_month {
                    whole
                } else {
                    days(0, from_the_first)
                };
                return PaidPart {
                    paid_days: employed,
                    shown_days: from_the_first,
                    paid: days(before, employed),
                    shown,
                    whole,
                };
            }
            Proration::CalendarDays | Proration::DaysBeforeJoining | Proration::ByParts => {
                days_in_month
            }
            Proration::DayBasis => rules.day_price(days_in_month).chosen(),
        };
        // A full month is paid in full whatever it is divided by, and nothing pays more than that.
        let part = |days: i64| {
            if days >= days_in_month {
                whole
            } else {
                days.max(0).min(whole)
            }
        };
        PaidPart {
            paid_days: employed,
            shown_days: from_the_first,
            paid: part(employed),
            shown: part(from_the_first),
            whole,
        }
    }
}

/// (days paid, of how many) of every fixed component of a month worked in part, as [`calculate`] pays it: for the
/// settings, which say what a proration means (T-0278 S7).
pub(crate) fn paid_share(
    rules: DayRules,
    days_in_month: i64,
    before: i64,
    employed: i64,
) -> (i64, i64) {
    let part = PaidPart::of(rules, days_in_month, before, employed);
    (part.paid, part.whole)
}

/// [`paid_share`] as the count alone gives it, before it is raised to the days of the calendar (T-0287).
pub(crate) fn counted_share(
    rules: DayRules,
    days_in_month: i64,
    before: i64,
    employed: i64,
) -> (i64, i64) {
    let part = PaidPart::counted(rules, days_in_month, before, employed);
    (part.paid, part.whole)
}

/// `amount` x `days` / `of`, rounded once as every fixed component is.
pub(crate) fn share_of(amount: i64, (days, of): (i64, i64)) -> i64 {
    if days == of {
        amount
    } else {
        mul_div(i128::from(amount), i128::from(days), i128::from(of.max(1)))
    }
}

impl EmployeeMonth {
    /// Absent days in hundredths: 100 a day, 50 for the other half of a half-day leave.
    pub fn absent_x100(&self) -> i64 {
        self.days_x100
            .map_or(self.absent_days * DAY_X100, |days| days.absent)
    }

    /// Unpaid leave days in hundredths: 100 a day, 50 a half day.
    pub fn unpaid_leave_x100(&self) -> i64 {
        self.days_x100
            .map_or(self.unpaid_leave_days * DAY_X100, |days| days.unpaid_leave)
    }

    /// Sets the absence and the unpaid leave from hundredths, the whole days and the exact figures in step.
    pub fn set_days_x100(&mut self, absent: i64, unpaid_leave: i64) {
        self.set_days(absent, unpaid_leave, self.same_day_halves());
    }

    /// [`Self::set_days_x100`] with the days on which an unpaid half met an absent half.
    pub fn set_days(&mut self, absent: i64, unpaid_leave: i64, same_day_halves: i64) {
        self.absent_days = absent / DAY_X100;
        self.unpaid_leave_days = unpaid_leave / DAY_X100;
        self.days_x100 = DaysX100::kept(absent, unpaid_leave, same_day_halves);
    }

    /// Days on which one half was unpaid leave and he was absent for the other half.
    pub fn same_day_halves(&self) -> i64 {
        self.days_x100.map_or(0, |days| days.same_day_halves)
    }

    /// The halalas that two roundings add to the days on which an unpaid half met an absent half (T-0253 S2): such
    /// a day has half a day on the ABSENCE line and half a day on the UNPAID_LEAVE line, each rounded on its own,
    /// and the two may be one halala more than the wage of the day (13 000.00 SAR: 21 667 + 21 667 = 43 334 for
    /// a day of 43 333). THE RULE: the halves of those `n` days cost together at most `n` days at the daily wage,
    /// rounded once; what they would cost above it (0 or 1 halala a month) comes off the ABSENCE line, never off
    /// the leave line. Halves of different days are not such a day and are left as each line rounds them.
    fn same_day_excess(&self) -> i64 {
        let days = self.same_day_halves();
        if days <= 0 {
            return 0;
        }
        let (wage, divisor) = (i128::from(self.wage_of_days()), self.day_divisor());
        let halves = mul_div(
            wage,
            i128::from(days * HALF_X100),
            divisor * i128::from(DAY_X100),
        );
        let whole = mul_div(wage, i128::from(days), divisor);
        (2 * halves - whole).max(0)
    }

    /// The line of `days_x100` hundredths of a day at the daily wage: whole days exactly as before T-0253, a
    /// part of a day as one fraction of the same daily wage with one rounding.
    fn unpaid_days_line(&self, code: &str, days_x100: i64) -> Option<PayLine> {
        if days_x100 <= 0 {
            return None;
        }
        let wage = i128::from(self.wage_of_days());
        let whole_days = days_x100 / DAY_X100;
        if days_x100 % DAY_X100 == 0 {
            let amount = mul_div(wage, i128::from(whole_days), self.day_divisor());
            return Some(counted(
                code,
                LineKind::Deduction,
                amount,
                whole_days,
                LineUnit::Days,
            ));
        }
        let amount = mul_div(
            wage,
            i128::from(days_x100),
            self.day_divisor() * i128::from(DAY_X100),
        );
        Some(PayLine {
            quantity_x100: Some(days_x100),
            ..counted(
                code,
                LineKind::Deduction,
                amount,
                whole_days,
                LineUnit::Days,
            )
        })
    }

    /// The fixed components by code, as they are entered or, with a formula, what it gives in a full month.
    pub(crate) fn components(&self) -> impl Iterator<Item = (&str, i64)> {
        let fixed = [
            ("BASIC", self.basic),
            (HOUSING, self.housing),
            ("OTHER", self.other),
        ];
        let recurring = self.recurring.iter().map(|(c, a)| (c.as_str(), *a));
        fixed.into_iter().chain(recurring)
    }

    /// Puts in what the days before the last change of his pay paid. An item with a base of its own is then priced from the
    /// lowest of them: nobody says on which day it fell (T-0280 S7).
    pub fn set_earlier_pay(&mut self, earlier: Vec<EarlierPay>) {
        for then in &earlier {
            for (code, base) in &then.bases {
                // Overtime has a floor instead, and a penalty is no day of the month.
                if [OVERTIME, item_base::PENALTY].contains(&code.as_str()) {
                    continue;
                }
                if let Some(now) = self.bases.get_mut(code)
                    && now.problem.is_none()
                    && base.problem.is_none()
                    && base.monthly.compared(now.monthly) == Some(Ordering::Less)
                {
                    *now = base.clone();
                }
            }
        }
        self.earlier_pay = earlier;
    }

    /// The month with what fell on its own days alone, and one month for each of [`Self::days_before`] with its pay. A count that was
    /// corrected since is never split into more than it is. The late minutes that are free are used in the order of the days.
    fn by_pay(&self) -> (EmployeeMonth, Vec<EmployeeMonth>) {
        let mut own = EmployeeMonth {
            days_before: Vec::new(),
            ..self.clone()
        };
        let mut before = Vec::with_capacity(self.days_before.len());
        for days in &self.days_before {
            let part = |wanted: i64, left: i64| wanted.clamp(0, left.max(0));
            let absent = part(days.absent_x100, own.absent_x100());
            let unpaid = part(days.unpaid_leave_x100, own.unpaid_leave_x100());
            let halves = part(days.same_day_halves, own.same_day_halves());
            let not_worked_days = part(days.not_worked_days, own.not_worked_days);
            let late_minutes = part(days.late_minutes, own.late_minutes);
            let minutes = AttendanceMinutes {
                early_leave: part(days.minutes.early_leave, own.minutes.early_leave),
                short: part(days.minutes.short, own.minutes.short),
                days: MinuteDays {
                    late: part(days.minutes.days.late, own.minutes.days.late),
                    early_leave: part(days.minutes.days.early_leave, own.minutes.days.early_leave),
                    short: part(days.minutes.days.short, own.minutes.days.short),
                },
            };
            let mut sick_reduced = Vec::new();
            for sick in &days.sick_reduced {
                let same = |one: &&mut SickReduction| one.deducted_bp == sick.deducted_bp;
                for left in own.sick_reduced.iter_mut().filter(same).take(1) {
                    let days = part(sick.days, left.days);
                    left.days -= days;
                    sick_reduced.push(SickReduction { days, ..*sick });
                }
            }
            let mut then = EmployeeMonth {
                earlier_pay: Vec::new(),
                basic: days.pay.monthly_basic,
                housing: 0,
                other: days.pay.monthly_wage - days.pay.monthly_basic,
                recurring: Vec::new(),
                by_formula: BTreeMap::new(),
                bases: days.pay.bases.clone(),
                days_wage: Some(days.pay.days_wage),
                not_worked_days,
                late_minutes,
                minutes,
                sick_reduced,
                days_deducted: 0,
                ..own.clone()
            };
            then.set_days(absent, unpaid, halves);
            own.set_days(
                own.absent_x100() - absent,
                own.unpaid_leave_x100() - unpaid,
                own.same_day_halves() - halves,
            );
            own.not_worked_days -= not_worked_days;
            own.late_minutes -= late_minutes;
            own.minutes.early_leave -= minutes.early_leave;
            own.minutes.short -= minutes.short;
            own.minutes.days.late -= minutes.days.late;
            own.minutes.days.early_leave -= minutes.days.early_leave;
            own.minutes.days.short -= minutes.days.short;
            let free = own.late_rule.allowance_minutes.max(0);
            own.late_rule.allowance_minutes = free - free.min(late_minutes);
            before.push(then);
        }
        (own, before)
    }

    /// The pay of the days before the month, for a payslip to keep: a day that changes later is priced as this month priced it.
    pub(crate) fn pay_before(&self) -> Vec<PayBefore> {
        self.days_before.iter().map(|one| one.pay.clone()).collect()
    }

    /// What attendance and leave take off, each at the pay of its day: two days of other pay are still one line, which then has no
    /// printed steps.
    fn not_earned_lines(&self) -> Vec<PayLine> {
        if self.days_before.is_empty() {
            return self.lines_of_days();
        }
        let (own, before) = self.by_pay();
        let mut lines = own.lines_of_days();
        for more in before.iter().flat_map(EmployeeMonth::lines_of_days) {
            let same = |line: &&mut PayLine| line.code == more.code && line.rate_bp == more.rate_bp;
            let Some(line) = lines.iter_mut().find(same) else {
                lines.push(more);
                continue;
            };
            line.amount += more.amount;
            line.quantity = line.quantity.zip(more.quantity).map(|(one, two)| one + two);
            if let Some((one, two)) = days_x100_of(line).zip(days_x100_of(&more))
                && (line.quantity_x100.is_some() || more.quantity_x100.is_some())
            {
                let both = one + two;
                line.quantity = Some(both / DAY_X100);
                line.quantity_x100 = (both % DAY_X100 != 0).then_some(both);
            }
            line.formula = None;
        }
        lines.sort_by_key(|line| NOT_EARNED.iter().position(|code| *code == line.code));
        lines
    }

    /// [`Self::not_earned_lines`] of a month with one pay.
    fn lines_of_days(&self) -> Vec<PayLine> {
        // What minutes, and sick days paid in part, are priced from.
        let wage = i128::from(self.wage_of_minutes());
        let mut lines: Vec<PayLine> = Vec::new();
        lines.extend(
            self.unpaid_days_line("ABSENCE", self.absent_x100())
                .map(|absence| PayLine {
                    // A day never costs more than its wage: see `same_day_excess`.
                    amount: (absence.amount - self.same_day_excess()).max(0),
                    ..absence
                }),
        );
        lines.extend(self.unpaid_days_line(MISSING_PUNCH, self.not_worked_days * DAY_X100));
        lines.extend(self.unpaid_days_line("UNPAID_LEAVE", self.unpaid_leave_x100()));
        for sick in &self.sick_reduced {
            if sick.days <= 0 || sick.deducted_bp <= 0 {
                continue;
            }
            let wage = if sick.deducted_bp == WHOLE_DAY_BP {
                i128::from(self.wage_of_days())
            } else {
                wage
            };
            let amount = mul_div(
                wage,
                i128::from(sick.days) * i128::from(sick.deducted_bp),
                self.day_divisor() * 10_000,
            );
            lines.push(PayLine {
                rate_bp: Some(sick.deducted_bp),
                ..counted(
                    SICK_LEAVE_REDUCED,
                    LineKind::Deduction,
                    amount,
                    sick.days,
                    LineUnit::Days,
                )
            });
        }
        let chargeable = (self.late_minutes - self.late_rule.allowance_minutes.max(0)).max(0);
        if self.late_rule.by_minute && chargeable > 0 {
            lines.push(counted(
                "LATE",
                LineKind::Deduction,
                self.minutes_at(wage, chargeable),
                chargeable,
                LineUnit::Minutes,
            ));
        }
        for (code, minutes) in [
            (EARLY_LEAVE, self.minutes.early_leave),
            (SHORT_HOURS, self.minutes.short),
        ] {
            if minutes > 0 {
                let amount = self.minutes_at(wage, minutes);
                lines.push(counted(
                    code,
                    LineKind::Deduction,
                    amount,
                    minutes,
                    LineUnit::Minutes,
                ));
            }
        }
        lines
            .into_iter()
            .map(|line| self.at_own_base(line))
            .collect()
    }

    /// So far at the full wage, which is the most the law allows. Overtime has a floor in place of a limit.
    fn at_own_base(&self, line: PayLine) -> PayLine {
        match self.bases.get(&line.code) {
            Some(base) if line.kind == LineKind::Deduction => {
                let times = match line.code.as_str() {
                    EARLY_LEAVE => self.minutes.days.early_leave,
                    SHORT_HOURS => self.minutes.days.short,
                    _ => self.minutes.days.late,
                };
                let (divisor, hours) = (self.day_price().chosen(), self.hours_taken_off());
                at_its_base(line, base, divisor, hours, times)
            }
            _ => line,
        }
    }

    /// (wage a day taken off is priced from, days) of each stretch of his employment in the month, the lowest wage first; the
    /// days in hundredths.
    fn stretches(&self) -> Vec<(i64, i64)> {
        let before: i64 = self.earlier_pay.iter().map(|then| then.days).sum();
        let last = self.days_wage.unwrap_or_else(|| self.monthly_wage());
        let mut stretches: Vec<(i64, i64)> = self
            .earlier_pay
            .iter()
            .map(|then| (then.days_wage, then.days))
            .chain([(last, self.employed_days - before)])
            .filter(|(_, days)| *days > 0)
            .map(|(wage, days)| (wage, days * DAY_X100))
            .collect();
        stretches.sort_unstable();
        stretches
    }

    /// Days of the month that pay nothing, in hundredths: absence, unpaid leave, a missing punch, sick days without pay and days
    /// taken off by hand.
    fn unpaid_x100(&self) -> i64 {
        self.absent_x100()
            + self.unpaid_leave_x100()
            + (self.unpaid_sick_days() + self.not_worked_days + self.days_deducted) * DAY_X100
    }

    /// Sick days that pay nothing.
    pub(crate) fn unpaid_sick_days(&self) -> i64 {
        let whole = |sick: &&SickReduction| sick.deducted_bp == WHOLE_DAY_BP;
        self.sick_reduced
            .iter()
            .filter(whole)
            .map(|sick| sick.days)
            .sum()
    }

    /// Of a month with a limit of its own for them, for its payslip to keep beside [`Self::kept_fixed_pay`]: the unpaid days that come
    /// from no attendance sheet. 0 without a limit.
    pub(crate) fn unpaid_beside_the_sheet(&self) -> i64 {
        if !self.days_off_are_limited() {
            return 0;
        }
        let sick_before: i64 = self
            .days_before
            .iter()
            .flat_map(|one| &one.sick_reduced)
            .filter(|sick| sick.deducted_bp == WHOLE_DAY_BP)
            .map(|sick| sick.days)
            .sum();
        self.days_deducted + (self.unpaid_sick_days() - sick_before).max(0)
    }

    /// What the fixed components of the month pay, for its payslip to keep: the most its unpaid days take together
    /// ([`at_most_all_of`]). None for a month without that limit.
    pub(crate) fn kept_fixed_pay(&self) -> Option<i64> {
        self.days_off_are_limited()
            .then(|| self.fixed_lines().iter().map(|line| line.amount).sum())
    }

    /// How many days without pay take everything the month pays, for its payslip to keep: all the days somebody worked in a month he
    /// was there for in part, where the parts of a month decide its pay (q1134-1). Counted from 30 days or raised to the calendar,
    /// that pay can be more than his days cost, and nothing stays of it without a day worked. None for every other month.
    pub(crate) fn days_that_take_all(&self) -> Option<i64> {
        let in_part = (1..self.days_in_period).contains(&self.employed_days);
        (self.rules.proration == Proration::ByParts && in_part).then_some(self.employed_days)
    }

    /// The unpaid days of this month never take more together than its fixed components pay: after a change of pay inside it, and with a
    /// day basis or a part month that somebody chose (T-0286).
    pub(crate) fn days_off_are_limited(&self) -> bool {
        !self.earlier_pay.is_empty() || self.rules.chosen()
    }

    /// What the days before the change move: for each component the pay of those days less what the new pay counts for them, by
    /// the same share of the month as the component itself. Below zero for a raise.
    fn salary_change_lines(&self, part: &PaidPart) -> Vec<PayLine> {
        let mut now: BTreeMap<&str, EarlierAmount> = BTreeMap::new();
        let after = EarlierPay::of(self, 0).components;
        now.extend(after.iter().map(|(code, amount)| (code.as_str(), *amount)));
        // In the order of the components, then those he has no more.
        let mut codes: Vec<&str> = Vec::new();
        let of_then = self
            .earlier_pay
            .iter()
            .flat_map(|then| then.components.keys());
        for code in self
            .components()
            .map(|(code, _)| code)
            .chain(of_then.map(String::as_str))
        {
            if !codes.contains(&code)
                && !matches!(self.by_formula.get(code), Some(ByFormula::Stopped))
            {
                codes.push(code);
            }
        }
        let mut lines = Vec::new();
        for code in codes {
            let (mut amount, mut days) = (0, 0);
            for then in &self.earlier_pay {
                // What the month pays belongs to all his days alike: where it counts 30 days, or 24, the days before the change
                // are still no more of it than they are of the calendar (q1056-1).
                let (days_then, employed) = (i128::from(then.days), i128::from(self.employed_days));
                let worth = |amount: EarlierAmount| match amount {
                    EarlierAmount::Monthly(monthly) => mul_div(
                        i128::from(monthly),
                        i128::from(part.paid) * days_then,
                        i128::from(part.whole) * employed,
                    ),
                    EarlierAmount::OfFormula(pays) => {
                        mul_div(i128::from(pays), days_then, employed)
                    }
                };
                let none = EarlierAmount::Monthly(0);
                let before = then.components.get(code).copied().unwrap_or(none);
                let after = now.get(code).copied().unwrap_or(none);
                let moved = match (before, after) {
                    // One fraction, one rounding.
                    (EarlierAmount::Monthly(before), EarlierAmount::Monthly(after)) => {
                        worth(EarlierAmount::Monthly(before - after))
                    }
                    (before, after) => worth(before) - worth(after),
                };
                if moved != 0 {
                    amount += moved;
                    days += then.days;
                }
            }
            if amount != 0 {
                let name = if code == "BASIC" {
                    SALARY_CHANGE_BASIC
                } else {
                    SALARY_CHANGE_ALLOWANCE
                };
                lines.push(PayLine {
                    of_code: Some(code.to_owned()),
                    ..counted(name, LineKind::Earning, amount, days, LineUnit::Days)
                });
            }
        }
        lines
    }

    /// The full monthly wage: every fixed component.
    pub fn monthly_wage(&self) -> i64 {
        self.basic
            + self.housing_of_a_full_month()
            + self.other
            + self.recurring.iter().map(|(_, amount)| amount).sum::<i64>()
    }

    /// [`EmployeeMonth::monthly_wage`] by code: what each part is in a full month. Two rows of one code are one part.
    pub(crate) fn parts_of_a_full_month(&self) -> BTreeMap<String, i64> {
        let mut parts = BTreeMap::new();
        let fixed = [
            ("BASIC", self.basic),
            (HOUSING, self.housing_of_a_full_month()),
            ("OTHER", self.other),
        ];
        let recurring = self.recurring.iter().map(|(code, a)| (code.as_str(), *a));
        for (code, amount) in fixed.into_iter().chain(recurring) {
            *parts.entry(code.to_owned()).or_insert(0) += amount;
        }
        parts
    }

    /// The monthly wage that days added by hand are priced from: the full one. After a change of pay inside the month nobody says
    /// here on which days they were worked, so it is the highest of the month, as overtime is paid (T-0280 S7).
    pub(crate) fn wage_of_added_days(&self) -> i64 {
        let earlier = self.earlier_pay.iter().map(|then| then.monthly_wage);
        earlier.fold(self.monthly_wage(), i64::max)
    }

    pub(crate) fn housing_of_a_full_month(&self) -> i64 {
        match self.by_formula.get(HOUSING) {
            Some(ByFormula::Pays { full, .. }) => *full,
            _ => self.housing,
        }
    }

    /// The monthly wage that whole days taken off are priced from: `days_wage`, else the full one. After a change of pay inside
    /// the month nobody says here on which days they fell, so all of them together are laid on the days of the lowest wage
    /// first, and each costs the average of that: together never more than those days were paid (T-0280 S7).
    pub(crate) fn wage_of_days(&self) -> i64 {
        if !self.days_before.is_empty() {
            return self.by_pay().0.wage_of_days();
        }
        let last = self.days_wage.unwrap_or_else(|| self.monthly_wage());
        if self.earlier_pay.is_empty() {
            return last;
        }
        let stretches = self.stretches();
        let (Some((lowest, _)), Some((highest, _))) = (stretches.first(), stretches.last()) else {
            return last;
        };
        let all = self.unpaid_x100();
        if all <= 0 {
            return *lowest;
        }
        let (mut left, mut worth) = (all, 0);
        for (wage, days) in &stretches {
            let of_these = left.min(*days);
            worth += i128::from(*wage) * i128::from(of_these);
            left -= of_these;
        }
        // More days than he was employed: a warning of its own says so.
        worth += i128::from(*highest) * i128::from(left);
        mul_div(worth, 1, i128::from(all))
    }

    /// The monthly wage that minutes, and sick days paid in part, are priced from: the lowest of the month.
    fn wage_of_minutes(&self) -> i64 {
        let stretches = self.stretches();
        match stretches.first() {
            Some((lowest, _)) if !self.earlier_pay.is_empty() => *lowest,
            _ => self.wage_of_days(),
        }
    }

    /// [`Self::wage_of_days`] when it is not the full wage: what a payslip keeps.
    pub(crate) fn kept_days_wage(&self) -> Option<i64> {
        Some(self.wage_of_days()).filter(|wage| *wage != self.monthly_wage())
    }

    /// The stretches of a month whose pay changed inside it, in their order, for a payslip to keep: a day that changes later is
    /// priced as this month priced it. Empty without a change.
    pub(crate) fn wage_stretches(&self) -> Vec<WageStretch> {
        if self.earlier_pay.is_empty() {
            return Vec::new();
        }
        let before: i64 = self.earlier_pay.iter().map(|then| then.days).sum();
        let last = WageStretch {
            days: (self.employed_days - before).max(0),
            monthly_wage: self.monthly_wage(),
            days_wage: self.days_wage.unwrap_or_else(|| self.monthly_wage()),
            monthly_basic: self.basic,
        };
        self.earlier_pay
            .iter()
            .map(|then| WageStretch {
                days: then.days,
                monthly_wage: then.monthly_wage,
                days_wage: then.days_wage,
                monthly_basic: then.basic,
            })
            .chain([last])
            .collect()
    }

    /// The (full, basic) wage overtime with `premium_bp` is priced from: of the days of the month that give the most for an hour,
    /// because nobody says here on which day it was worked. So no hour is paid below the law of its day (T-0280 S7).
    fn overtime_wages(&self, premium_bp: i32) -> (i64, i64) {
        let now = (self.monthly_wage(), self.basic);
        self.earlier_pay
            .iter()
            .map(|then| (then.monthly_wage, then.basic))
            .chain(
                self.days_before
                    .iter()
                    .filter(|one| one.overtime_minutes > 0)
                    .map(|one| (one.pay.monthly_wage, one.pay.monthly_basic)),
            )
            .chain([now])
            .max_by_key(|(wage, basic)| {
                i128::from(*wage) * WHOLE_BP + i128::from(*basic) * i128::from(premium_bp)
            })
            .unwrap_or(now)
    }

    pub(crate) fn day_price(&self) -> DayPrice {
        self.rules.day_price(self.days_in_period)
    }

    /// Days the wage of a day taken off divides the monthly wage by.
    fn day_divisor(&self) -> i128 {
        i128::from(self.day_price().taken_off())
    }

    /// Days an overtime hour and a day added divide the monthly wage by.
    fn added_divisor(&self) -> i128 {
        i128::from(self.day_price().added())
    }

    /// Hours of his day, as a formula reads them: of his hour policy, else of the contract. A contract without hours or days
    /// counts as one, as in [`day_minutes`].
    pub(crate) fn hours_in_day(&self) -> Exact {
        match self.policy_hours {
            Some(hours) => Exact::whole(hours.max(1)),
            None => item_base::hours_in_day(self.weekly_hours, self.work_days_per_week),
        }
    }

    /// Hours of the day that a minute taken off is priced from: of his hour policy or of his real day, whichever is longer. A
    /// shorter policy would take more for an hour than he earns in one (ADR-0018, T-0285).
    pub(crate) fn hours_taken_off(&self) -> Exact {
        let (day, days) = self.day_taken_off();
        Exact::new(day, days * 60).unwrap_or(Exact::ZERO)
    }

    /// [`Self::hours_taken_off`] in minutes, as a fraction (numerator, denominator).
    fn day_taken_off(&self) -> (i128, i128) {
        let week = i128::from(self.weekly_hours.max(1)) * 60;
        let days = i128::from(self.work_days_per_week.max(1));
        match self.policy_hours.map(|hours| i128::from(hours) * 60) {
            Some(day) if day * days > week => (day, 1),
            _ => (week, days),
        }
    }

    /// `days` taken off by hand.
    fn days_taken_off(&self, days: i64) -> i64 {
        days_of_wage(self.wage_of_days(), days, self.day_divisor())
    }

    /// Days taken off by hand have no date, so one can be a day that absence or leave already took
    /// (T-0216). Nothing is refused or cut: HR decides. Sick days paid in part are paid days and are
    /// not counted.
    fn day_warnings(&self) -> impl Iterator<Item = &'static str> + use<> {
        let unpaid_sick: i64 = self
            .sick_reduced
            .iter()
            .filter(|s| s.deducted_bp == WHOLE_DAY_BP)
            .map(|s| s.days)
            .sum();
        // In hundredths: half a day of leave or absence counts as it is (T-0253 S2).
        let not_paid = self.absent_x100()
            + self.unpaid_leave_x100()
            + (unpaid_sick + self.not_worked_days) * DAY_X100;
        let repeat = self.days_deducted > 0 && not_paid > 0;
        let over = not_paid + self.days_deducted * DAY_X100 > self.employed_days * DAY_X100;
        [
            repeat.then_some(DEDUCTED_DAYS_MAY_REPEAT),
            over.then_some(UNPAID_DAYS_OVER_EMPLOYMENT),
        ]
        .into_iter()
        .flatten()
    }

    /// The month as 30 days, when the run counts it so and it was worked in part.
    pub fn days_of_thirty(&self) -> Option<DaysOfThirty> {
        let part = self.employed_days < self.days_in_period;
        // Paid by the calendar where 30 days gave less.
        let by_thirty = self.paid_part().whole == 30;
        (part && by_thirty && self.rules.proration == Proration::DaysBeforeJoining).then(|| {
            days_of_thirty(
                self.days_before_joining,
                self.employed_days,
                self.days_in_period,
            )
        })
    }

    /// (days paid, of how many): what a fixed component of this month is multiplied by and divided by.
    pub(crate) fn paid_share(&self) -> (i64, i64) {
        let part = self.paid_part();
        (part.paid, part.whole)
    }

    fn paid_part(&self) -> PaidPart {
        PaidPart::of(
            self.rules,
            self.days_in_period,
            self.days_before_joining,
            self.employed_days,
        )
    }
    /// What of `paid`, this month's pay of a fixed component of `amount` a month, is for the days of annual leave (T-0280 S7):
    /// those days at the wage of a day, as an absent or an unpaid day is priced, never more than `paid`; all of it when he
    /// was on leave all the days of his employment in the month.
    fn paid_leave_of(&self, amount: i64, paid: i64) -> i64 {
        if self.rules.paid_leave_difference == PaidLeaveDifference::InPay
            || self.paid_leave_x100 <= 0
        {
            return 0;
        }
        if self.paid_leave_x100 >= self.employed_days * DAY_X100 {
            return paid;
        }
        mul_div(
            i128::from(amount),
            i128::from(self.paid_leave_x100),
            self.day_divisor() * i128::from(DAY_X100),
        )
        .clamp(0, paid.max(0))
    }

    /// The lines of the fixed components. What is paid of each is rounded once and is the same whichever way it is shown;
    /// the difference of a joiner is the rest of what is shown, so the two lines add up to it to the halala.
    fn fixed_lines(&self) -> Vec<PayLine> {
        let part = self.paid_part();
        let of = |amount: i64, days: i64| {
            if days == part.whole {
                amount
            } else {
                mul_div(i128::from(amount), i128::from(days), i128::from(part.whole))
            }
        };
        let own_lines = self.rules.joiner_difference == JoinerDifference::OwnLines
            && self.days_before_joining > 0
            && self.employed_days > 0;
        let (mut lines, mut leave_lines, mut differences) = (Vec::new(), Vec::new(), Vec::new());
        for (code, amount) in self.components() {
            match self.by_formula.get(code) {
                // The formula says itself what a month worked in part pays.
                Some(ByFormula::Pays { now, rule, .. }) => {
                    if *now > 0 {
                        let (kind, days) = (LineKind::Earning, part.paid_days);
                        lines.push(PayLine {
                            formula: Some(rule.clone()),
                            ..counted(code, kind, *now, days, LineUnit::Days)
                        });
                    }
                    continue;
                }
                Some(ByFormula::Stopped) => continue,
                None => {}
            }
            let paid = of(amount, part.paid);
            let difference = if own_lines {
                of(amount, part.shown) - paid
            } else {
                0
            };
            let (shown, days) = if difference > 0 {
                (paid + difference, part.shown_days)
            } else {
                (paid, part.paid_days)
            };
            let leave = self.paid_leave_of(amount, paid);
            if leave > 0 {
                let leave_days = self.paid_leave_x100.min(part.paid_days * DAY_X100);
                let of_days = |line: PayLine, x100: i64| PayLine {
                    quantity: Some(x100 / DAY_X100),
                    quantity_x100: (x100 % DAY_X100 != 0).then_some(x100),
                    unit: Some(LineUnit::Days),
                    ..line
                };
                let without = line(code, LineKind::Earning, shown - leave);
                lines.push(of_days(without, days * DAY_X100 - leave_days));
                let name = if code == "BASIC" {
                    PAID_LEAVE_BASIC
                } else {
                    PAID_LEAVE_ALLOWANCE
                };
                leave_lines.push(PayLine {
                    of_code: Some(code.to_owned()),
                    ..of_days(line(name, LineKind::Earning, leave), leave_days)
                });
            } else if shown > 0 || code == "BASIC" {
                lines.push(counted(
                    code,
                    LineKind::Earning,
                    shown,
                    days,
                    LineUnit::Days,
                ));
            }
            if difference > 0 {
                let name = if code == "BASIC" {
                    JOINER_DIFFERENCE_BASIC
                } else {
                    JOINER_DIFFERENCE_ALLOWANCE
                };
                differences.push(PayLine {
                    of_code: Some(code.to_owned()),
                    ..counted(
                        name,
                        LineKind::Earning,
                        -difference,
                        part.shown_days - part.paid_days,
                        LineUnit::Days,
                    )
                });
            }
        }
        lines.extend(leave_lines);
        lines.extend(differences);
        if part.paid > 0 && self.employed_days > 0 {
            lines.extend(self.salary_change_lines(&part));
        }
        lines
    }

    /// Minutes of the day an overtime hour is priced with, as a fraction (numerator, denominator).
    fn overtime_day(&self, rule: OvertimeDayRule) -> (i128, i128) {
        let week = i128::from(self.weekly_hours.max(1)) * 60;
        let days = i128::from(self.work_days_per_week.max(1));
        match rule {
            OvertimeDayRule::EightOrContract if week > EIGHT_HOURS * days => (EIGHT_HOURS, 1),
            OvertimeDayRule::EightOrContract | OvertimeDayRule::Contract => (week, days),
        }
    }

    /// Minutes of the day his overtime hour is priced with, as a fraction: the hours of his policy, at most 8 (T-0285), else
    /// what the company chose for the contract's day.
    fn overtime_day_of_his(&self) -> (i128, i128) {
        match self.policy_hours {
            Some(hours) => ((i128::from(hours.max(1)) * 60).min(EIGHT_HOURS), 1),
            None => self.overtime_day(self.overtime_day),
        }
    }

    /// The OVERTIME line. Art. 107: the hourly wage + at least 50 % of the hourly basic wage; the policy may
    /// give more (T-0237).
    fn overtime_line(&self) -> PayLine {
        let premium = self.overtime_premium_bp.max(LEGAL_OVERTIME_PREMIUM_BP);
        // The company's own formula reads the pay of his last day, with the law of every day of the month as its floor.
        let (monthly_wage, monthly_basic) = if self.bases.contains_key(OVERTIME) {
            (self.monthly_wage(), self.basic)
        } else {
            self.overtime_wages(premium)
        };
        let (wage, basic) = (i128::from(monthly_wage), i128::from(monthly_basic));
        let (day, days) = self.overtime_day_of_his();
        // A monthly amount in basis points for `minutes`: one exact fraction, one rounding.
        let priced = |amount_bp: i128, minutes: i64| {
            mul_div(
                amount_bp,
                i128::from(minutes) * days,
                self.added_divisor() * day * WHOLE_BP,
            )
        };
        let with_premium = wage * WHOLE_BP + basic * i128::from(premium);
        let basis = OvertimeBasis {
            day_rule: self.overtime_day,
            month_days: self.day_price().added(),
            day_minutes: mul_div(day, 1, days),
            monthly_wage,
            monthly_basic,
            hourly_wage: priced(wage * WHOLE_BP, 60),
            hourly_basic: priced(basic * WHOLE_BP, 60),
            premium_bp: premium,
            hour_amount: priced(with_premium, 60),
            policy_hours: self.policy_hours,
            raised_to: None,
            whole_formula: false,
        };
        let amount = priced(with_premium, self.overtime_minutes);
        let line = PayLine {
            overtime: Some(basis),
            ..counted(
                OVERTIME,
                LineKind::Earning,
                amount,
                self.overtime_minutes,
                LineUnit::Minutes,
            )
        };
        if let Some(base) = self.bases.get(OVERTIME) {
            return match &base.own {
                Some(own) => self.overtime_by(line, base, own),
                None => self.overtime_at(line, base),
            };
        }
        // A policy longer than his real day may give less than the law.
        let least = self.least_overtime(self.overtime_minutes);
        if self.policy_hours.is_none() || amount >= least {
            return line;
        }
        PayLine {
            amount: least,
            overtime: line.overtime.map(|basis| OvertimeBasis {
                raised_to: Some(least),
                ..basis
            }),
            ..line
        }
    }

    /// What a formula of overtime may ask about the hour, beside the wages.
    fn overtime_values(&self, minutes: i64) -> [(Variable, Exact); 4] {
        let exact = |over: i128, under: i128| Exact::new(over, under).unwrap_or(Exact::ZERO);
        let (day, days) = self.overtime_day_of_his();
        let premium = self.overtime_premium_bp.max(LEGAL_OVERTIME_PREMIUM_BP);
        [
            (Variable::HoursInDay, exact(day, days * 60)),
            (
                Variable::Rate,
                exact(WHOLE_BP + i128::from(premium), WHOLE_BP),
            ),
            (Variable::BasicSalary, Exact::from_halalas(self.basic)),
            (Variable::Hours, exact(i128::from(minutes), 60)),
        ]
    }

    /// The values of a whole formula of overtime for `minutes`. The month has the days of the frame.
    fn own_overtime_values(&self, minutes: i64) -> BTreeMap<Variable, Exact> {
        let month = self.day_price().added();
        self.overtime_values(minutes)
            .into_iter()
            .chain([
                (
                    Variable::FullPackage,
                    Exact::from_halalas(self.monthly_wage()),
                ),
                (Variable::DaysInMonth, Exact::whole(month)),
            ])
            .collect()
    }

    /// What the company's whole formula gives for `minutes` of overtime, before the floor.
    fn own_overtime(&self, own: &OwnFormula, minutes: i64) -> Result<i64, LineProblem> {
        let formula = Formula::read(&own.parts, Limits::WHOLE, None)
            .map_err(|_| LineProblem::ValueMissing)?;
        let values = Values {
            variables: self
                .own_overtime_values(minutes)
                .into_iter()
                .map(|(variable, value)| (variable, Value::Number(value)))
                .collect(),
            items: own.items.clone(),
        };
        let (_, amount) = work_out_line(&formula, &values)?;
        if amount > MAX_AMOUNT {
            return Err(LineProblem::AboveMaximum);
        }
        Ok(amount)
    }

    /// What `minutes` of overtime beside those of the run are worth that are paid by hand (T-0280 S3o): what all hours of the month
    /// pay, less what the hours in the run pay. A line in form only, it is never one of the payslip. None without such minutes.
    pub(crate) fn overtime_by_hand(&self, minutes: i64) -> Option<PayLine> {
        if minutes <= 0 {
            return None;
        }
        let in_run = if self.overtime_minutes > 0 {
            self.overtime_line().amount
        } else {
            0
        };
        let all = EmployeeMonth {
            overtime_minutes: self.overtime_minutes + minutes,
            ..self.clone()
        }
        .overtime_line();
        Some(PayLine {
            amount: (all.amount - in_run).max(0),
            quantity: Some(minutes),
            ..all
        })
    }

    /// Why `minutes` of overtime cannot be priced for him. A whole formula can work for some hours and not for others.
    pub(crate) fn overtime_problem(&self, minutes: i64) -> Option<LineProblem> {
        let base = self.bases.get(OVERTIME).filter(|_| minutes > 0)?;
        base.problem.or_else(|| {
            let own = base.own.as_ref()?;
            self.own_overtime(own, minutes).err()
        })
    }

    /// `line` by the company's whole formula, never below [`Self::least_overtime`] (T-0280 S3n). Where the formula cannot be
    /// worked out the line is the least and the caller stops it ([`Self::overtime_problem`]).
    fn overtime_by(&self, line: PayLine, base: &ItemBase, own: &OwnFormula) -> PayLine {
        let least = self.least_overtime(self.overtime_minutes);
        let amount = self
            .own_overtime(own, self.overtime_minutes)
            .unwrap_or(least);
        let paid = amount.max(least);
        let mut rule = base.rule.clone();
        let mut values = self.own_overtime_values(self.overtime_minutes);
        for part in &own.parts {
            // Each once.
            if let Part::Variable { key } = part
                && let Some(variable) = Variable::from_key(key)
                && let Some(value) = values.remove(&variable)
            {
                rule.values.push(value_of(variable, value));
            }
        }
        rule.raised_to = (amount < least).then_some(least);
        let hours = i128::from(self.overtime_minutes.max(1));
        PayLine {
            amount: paid,
            overtime: line.overtime.map(|basis| OvertimeBasis {
                hour_amount: mul_div(i128::from(paid), 60, hours),
                whole_formula: true,
                ..basis
            }),
            formula: Some(rule),
            ..line
        }
    }

    /// The least Art. 107 gives for `minutes`: the hour of the full wage and 50 % of the hour of the basic salary, with a day of
    /// at most 8 hours, whatever the company's day for overtime is. After a change of pay in the month, of the better days.
    fn least_overtime(&self, minutes: i64) -> i64 {
        let (day, days) = self.overtime_day(OvertimeDayRule::EightOrContract);
        let (wage, basic) = self.overtime_wages(LEGAL_OVERTIME_PREMIUM_BP);
        let amount =
            i128::from(wage) * WHOLE_BP + i128::from(basic) * i128::from(LEGAL_OVERTIME_PREMIUM_BP);
        let divisor = DAYS_PER_MONTH_BASIS * day * WHOLE_BP;
        mul_div(amount, i128::from(minutes) * days, divisor)
    }

    /// `line` priced from the base the company or the pay group chose, never below [`Self::least_overtime`] (T-0280 S3h). The
    /// basis says how the base prices the hour; `raised_to` of the rule says when the law gave more.
    fn overtime_at(&self, line: PayLine, base: &ItemBase) -> PayLine {
        let (day, days) = self.overtime_day_of_his();
        let premium = self.overtime_premium_bp.max(LEGAL_OVERTIME_PREMIUM_BP);
        let least = self.least_overtime(self.overtime_minutes);
        let exact = |over: i128, under: i128| Exact::new(over, under).unwrap_or(Exact::ZERO);
        // `amount` riyals a month for `minutes`.
        let for_minutes = |amount: Exact, minutes: i64| {
            let share = exact(i128::from(minutes) * days, self.added_divisor() * day);
            amount.times(share)
        };
        let on_top = Exact::from_halalas(self.basic).times(exact(i128::from(premium), WHOLE_BP));
        let priced = |monthly: Exact, minutes: i64| {
            for_minutes(monthly.plus(on_top?)?, minutes)?.to_halalas()
        };
        // A fraction too long to go on with: cut to six decimals of a riyal. Then what cannot be worked out is the least.
        let monthly = match priced(base.monthly, self.overtime_minutes) {
            Some(_) => Some(base.monthly),
            None => base.monthly.rounded(6, Rounding::Down),
        };
        let at = |minutes: i64| monthly.and_then(|monthly| priced(monthly, minutes));
        let amount = at(self.overtime_minutes).unwrap_or(least);
        let mut rule = base.rule.clone();
        for (variable, value) in self.overtime_values(self.overtime_minutes) {
            let value = value_of(variable, value);
            // The base may have named the basic salary already.
            if rule
                .values
                .iter()
                .all(|known| known.name_en != value.name_en)
            {
                rule.values.push(value);
            }
        }
        rule.raised_to = (amount < least).then_some(least);
        let overtime = line.overtime.map(|basis| OvertimeBasis {
            monthly_wage: monthly.and_then(Exact::to_halalas).unwrap_or(0),
            hourly_wage: monthly
                .and_then(|monthly| for_minutes(monthly, 60)?.to_halalas())
                .unwrap_or(0),
            hour_amount: at(60).unwrap_or(0),
            ..basis
        });
        PayLine {
            amount: amount.max(least),
            overtime,
            formula: Some(rule),
            ..line
        }
    }

    /// The amount of `minutes` at the minute wage of `wage` (exact fraction, one rounding).
    fn minutes_at(&self, wage: i128, minutes: i64) -> i64 {
        // 30 days × the minutes of the day, which are a fraction; the days of the month instead of 30 when the run's day
        // basis says so (T-0251).
        let (day, days) = self.day_taken_off();
        mul_div(wage, i128::from(minutes) * days, self.day_divisor() * day)
    }
}

/// Lowers the lines of pay not earned, the last one first, until they take no more than `salary`; what was taken off them.
fn hold_to(lines: &mut [PayLine], salary: i64) -> i64 {
    let not_earned = |line: &&mut PayLine| {
        line.kind == LineKind::Deduction && NOT_EARNED.contains(&line.code.as_str())
    };
    let all: i64 = lines.iter_mut().filter(not_earned).map(|l| l.amount).sum();
    let over = (all - salary.max(0)).max(0);
    let mut left = over;
    for line in lines.iter_mut().rev().filter(not_earned) {
        let less = left.min(line.amount);
        if less > 0 {
            line.amount -= less;
            left -= less;
            // The printed steps end at what is taken.
            if let Some(rule) = &mut line.formula {
                rule.lowered_to = Some(line.amount);
            }
        }
    }
    over
}

/// A line of days without any pay.
fn takes_whole_days(line: &PayLine) -> bool {
    let code = line.code.as_str();
    line.kind == LineKind::Deduction
        && ([ABSENCE, MISSING_PUNCH, UNPAID_LEAVE, WORK_DAYS_DEDUCTED].contains(&code)
            || (code == SICK_LEAVE_REDUCED && line.rate_bp == Some(WHOLE_DAY_BP)))
}

/// What the unpaid days take together, and the largest of their lines that is no deduction by hand.
fn taken_by_days(lines: &mut [PayLine]) -> (i64, Option<&mut PayLine>) {
    let days = || |line: &&mut PayLine| takes_whole_days(line);
    let taken = lines
        .iter_mut()
        .filter(days())
        .map(|line| line.amount)
        .sum();
    let largest = lines
        .iter_mut()
        .filter(days())
        .max_by_key(|line| (line.code != WORK_DAYS_DEDUCTED, line.amount));
    (taken, largest)
}

/// The unpaid days take all of `fixed`, for a month without a day worked ([`EmployeeMonth::days_that_take_all`]). What is missing goes
/// on the largest line.
fn at_least_all_of(fixed: i64, lines: &mut [PayLine]) {
    if let (taken, Some(line)) = taken_by_days(lines)
        && taken < fixed
    {
        line.amount += fixed - taken;
        // Its printed steps end at less than what is taken.
        line.formula = None;
    }
}

/// The unpaid days of a month never take more together than `fixed`, what its fixed components pay (ADR-0018: 31 days at a
/// thirtieth). What is above comes off the largest line that is no deduction by hand. Less stays less: a month of 28 days keeps
/// the same rest as one without a change of pay.
fn at_most_all_of(fixed: i64, lines: &mut [PayLine]) {
    if let (taken, Some(line)) = taken_by_days(lines) {
        let amount = (line.amount - (taken - fixed).max(0)).max(0);
        if amount < line.amount {
            line.amount = amount;
            // The printed steps end at what is taken.
            if let Some(rule) = &mut line.formula {
                rule.lowered_to = Some(amount);
            }
        }
    }
}

/// Calculates one employee's month.
pub fn calculate(input: &EmployeeMonth) -> Calculated {
    calculate_up_to(input, KeptPay::default())
}

/// What a payslip kept of the pay of its month, for the days that change later. Both None where it kept nothing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct KeptPay {
    /// [`EmployeeMonth::kept_fixed_pay`].
    pub(crate) fixed: Option<i64>,
    /// [`EmployeeMonth::days_that_take_all`].
    pub(crate) all_at: Option<i64>,
}

/// [`calculate`] of a month that was built again from what its payslip kept: its unpaid days take together at most `kept.fixed`, what
/// that month really paid, where a payslip kept it (q1094-1), and all of it from `kept.all_at` days on (q1134-1). A formula decides itself what a part month pays, so it is not worked out
/// again from the wages.
pub(crate) fn calculate_up_to(input: &EmployeeMonth, kept: KeptPay) -> Calculated {
    // Earnings: fixed components (pro rata), overtime, one-off additions.
    let mut lines = input.fixed_lines();
    let fixed: i64 = lines.iter().map(|line| line.amount).sum();
    if input.overtime_minutes > 0 {
        lines.push(input.overtime_line());
    }
    if input.days_added > 0 {
        lines.push(counted(
            WORK_DAYS_ADDED,
            LineKind::Earning,
            days_of_wage(
                input.wage_of_added_days(),
                input.days_added,
                input.added_divisor(),
            ),
            input.days_added,
            LineUnit::Days,
        ));
    }
    for (code, amount) in &input.additions {
        lines.push(line(code, LineKind::Earning, *amount));
    }

    // Deductions: absence, unpaid leave, sick days below full pay, late, one-off deductions, GOSI
    // employee share.
    lines.extend(input.not_earned_lines());
    let first_by_hand = lines.len();
    if input.days_deducted > 0 {
        lines.push(counted(
            WORK_DAYS_DEDUCTED,
            LineKind::Deduction,
            input.days_taken_off(input.days_deducted),
            input.days_deducted,
            LineUnit::Days,
        ));
    }
    for (code, amount) in &input.deductions {
        lines.push(line(code, LineKind::Deduction, *amount));
    }
    let by_hand = lines.split_off(first_by_hand);
    lines.extend(by_hand.into_iter().map(|line| input.at_own_base(line)));
    let to_take = kept.fixed.unwrap_or(fixed);
    let all_at = kept.all_at.or_else(|| input.days_that_take_all());
    if all_at.is_some_and(|days| input.unpaid_x100() >= days * DAY_X100) {
        at_least_all_of(to_take, &mut lines);
    }
    let not_taken = if input.within_the_salary {
        // Holds what the next one holds, and says what it left out.
        hold_to(&mut lines, fixed)
    } else {
        0
    };
    // For everybody else it is row q953-2, which waits for its own decision.
    if kept.fixed.is_some() || input.days_off_are_limited() {
        at_most_all_of(to_take, &mut lines);
    }
    let mut insurable_wage = None;
    if let Some(gosi) = input.gosi {
        let Contribution {
            wage,
            employee,
            employer,
        } = gosi.contribution(
            input.basic + input.housing,
            input.employed_days,
            input.days_in_period,
        );
        insurable_wage = Some(wage);
        if employee > 0 {
            lines.push(PayLine {
                rate_bp: Some(gosi.employee_rate_bp),
                ..line("GOSI_EMPLOYEE", LineKind::Deduction, employee)
            });
        }
        if employer > 0 {
            lines.push(PayLine {
                rate_bp: Some(gosi.employer_rate_bp),
                ..line("GOSI_EMPLOYER", LineKind::Employer, employer)
            });
        }
    }

    let sum = |kind: LineKind| -> i64 {
        lines
            .iter()
            .filter(|l| l.kind == kind)
            .map(|l| l.amount)
            .sum()
    };
    let gross = sum(LineKind::Earning);
    let deductions = sum(LineKind::Deduction);
    let employer = sum(LineKind::Employer);
    let net = gross - deductions;
    let mut warnings = Vec::new();
    if net < 0 {
        warnings.push("NET_NEGATIVE");
    }
    warnings.extend(input.day_warnings());
    Calculated {
        lines,
        gross,
        deductions,
        net,
        employer,
        insurable_wage,
        not_taken,
        warnings,
    }
}

/// The lines of somebody who joined on the 16th of a month of 31 days, shown in full with the days before as lines:
/// basic 10 000.00, housing 2 500.00, transport 600.00. For the tests of everything that reads lines (T-0278 S7).
#[cfg(test)]
pub(crate) fn joiner_lines(joiner_difference: JoinerDifference) -> Vec<PayLine> {
    calculate(&EmployeeMonth {
        days_in_period: 31,
        employed_days: 16,
        days_before_joining: 15,
        paid_leave_x100: 0,
        earlier_pay: Vec::new(),
        days_before: Vec::new(),
        basic: 1_000_000,
        housing: 250_000,
        other: 0,
        recurring: vec![("TRANSPORT".to_owned(), 60_000)],
        by_formula: Default::default(),
        bases: Default::default(),
        days_wage: None,
        weekly_hours: 48,
        work_days_per_week: 6,
        policy_hours: None,
        absent_days: 0,
        not_worked_days: 0,
        late_minutes: 0,
        unpaid_leave_days: 0,
        days_x100: None,
        sick_reduced: vec![],
        overtime_minutes: 0,
        days_added: 0,
        days_deducted: 0,
        additions: vec![("BONUS".to_owned(), 10_000)],
        deductions: vec![],
        gosi: None,
        late_rule: LateRule::default(),
        overtime_day: OvertimeDayRule::default(),
        overtime_premium_bp: LEGAL_OVERTIME_PREMIUM_BP,
        minutes: AttendanceMinutes::default(),
        rules: DayRules {
            joiner_difference,
            ..DayRules::default()
        },
        within_the_salary: false,
    })
    .lines
}

/// The lines of somebody with ten days of annual leave in a month of 30 days, on lines of their own: basic 10 000.00, housing
/// 2 500.00, transport 600.00. For the tests of everything that reads lines (T-0280 S7).
#[cfg(test)]
pub(crate) fn leave_lines(paid_leave_difference: PaidLeaveDifference) -> Vec<PayLine> {
    calculate(&EmployeeMonth {
        days_in_period: 30,
        employed_days: 30,
        days_before_joining: 0,
        basic: 1_000_000,
        housing: 250_000,
        other: 0,
        recurring: vec![("TRANSPORT".to_owned(), 60_000)],
        by_formula: Default::default(),
        bases: Default::default(),
        days_wage: None,
        weekly_hours: 48,
        work_days_per_week: 6,
        policy_hours: None,
        absent_days: 0,
        not_worked_days: 0,
        late_minutes: 0,
        unpaid_leave_days: 0,
        days_x100: None,
        sick_reduced: vec![],
        overtime_minutes: 0,
        days_added: 0,
        days_deducted: 0,
        additions: vec![("BONUS".to_owned(), 10_000)],
        deductions: vec![],
        gosi: None,
        late_rule: LateRule::default(),
        overtime_day: OvertimeDayRule::default(),
        overtime_premium_bp: LEGAL_OVERTIME_PREMIUM_BP,
        minutes: AttendanceMinutes::default(),
        paid_leave_x100: 10 * DAY_X100,
        earlier_pay: Vec::new(),
        days_before: Vec::new(),
        rules: DayRules {
            paid_leave_difference,
            ..DayRules::default()
        },
        within_the_salary: false,
    })
    .lines
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 10 000 SAR basic, 2 500 housing, 500 other, 48 h over 6 days, 31-day month, no GOSI.
    fn month() -> EmployeeMonth {
        EmployeeMonth {
            days_in_period: 31,
            employed_days: 31,
            days_before_joining: 0,
            paid_leave_x100: 0,
            earlier_pay: Vec::new(),
            days_before: Vec::new(),
            basic: 1_000_000,
            housing: 250_000,
            other: 50_000,
            recurring: vec![],
            by_formula: Default::default(),
            bases: Default::default(),
            days_wage: None,
            weekly_hours: 48,
            work_days_per_week: 6,
            policy_hours: None,
            absent_days: 0,
            not_worked_days: 0,
            late_minutes: 0,
            unpaid_leave_days: 0,
            days_x100: None,
            sick_reduced: vec![],
            overtime_minutes: 0,
            days_added: 0,
            days_deducted: 0,
            additions: vec![],
            deductions: vec![],
            gosi: None,
            late_rule: LateRule::default(),
            overtime_day: OvertimeDayRule::default(),
            overtime_premium_bp: LEGAL_OVERTIME_PREMIUM_BP,
            minutes: AttendanceMinutes::default(),
            rules: DayRules::default(),
            within_the_salary: false,
        }
    }

    /// T-0288: 34 days of a window in a month of 31, and a fine HR entered. The last lines give way first; the fine is no pay not earned.
    #[test]
    fn a_window_takes_at_most_the_salary_of_the_month() {
        let amount = |result: &Calculated, code: &str| {
            let line = result.lines.iter().find(|line| line.code == code);
            line.map(|line| line.amount)
        };
        let mut input = EmployeeMonth {
            absent_days: 20,
            unpaid_leave_days: 14,
            deductions: vec![("TRAFFIC_FINE".to_owned(), 10_000)],
            ..month()
        };
        // The calendar month: as it always was, and nothing is held back.
        let free = calculate(&input);
        assert_eq!((free.deductions, free.not_taken), (1_483_334, 0));
        input.within_the_salary = true;
        let held = calculate(&input);
        assert_eq!(amount(&held, "ABSENCE"), Some(866_667));
        assert_eq!(amount(&held, "UNPAID_LEAVE"), Some(433_333));
        assert_eq!(amount(&held, "TRAFFIC_FINE"), Some(10_000));
        assert_eq!((held.not_taken, held.net), (173_334, -10_000));
        // Within the salary nothing changes.
        input.unpaid_leave_days = 3;
        let fits = calculate(&input);
        input.within_the_salary = false;
        assert_eq!(fits, calculate(&input));
    }

    /// T-0149: at the minute wage, as late minutes, and not earned: outside the half of Art. 93.
    #[test]
    fn early_leave_and_short_hours_are_pay_not_earned() {
        let mut input = month();
        input.minutes = AttendanceMinutes {
            early_leave: 60,
            short: 480,
            ..AttendanceMinutes::default()
        };
        let result = calculate(&input);
        // 1 300 000 / 30 days / 8 hours = 5 416.67 an hour.
        assert_eq!(amount(&result, EARLY_LEAVE), Some(5_417));
        assert_eq!(amount(&result, SHORT_HOURS), Some(43_333));
        assert_eq!(wage_due(&result), 1_300_000 - 5_417 - 43_333);
        assert_eq!(manual_deductions(&input), 0);
    }

    fn amount(result: &Calculated, code: &str) -> Option<i64> {
        result
            .lines
            .iter()
            .find(|l| l.code == code)
            .map(|l| l.amount)
    }

    #[test]
    fn rounding_is_half_away_from_zero() {
        assert_eq!(mul_div(5, 1, 2), 3);
        assert_eq!(mul_div(4, 1, 2), 2);
        assert_eq!(mul_div(-5, 1, 2), -3);
        assert_eq!(mul_div(1, 1, 3), 0);
        assert_eq!(mul_div(2, 1, 3), 1);
        assert_eq!(mul_div(7, 3, 0), 0);
    }

    #[test]
    fn a_full_month_pays_every_component_in_full() {
        let result = calculate(&month());
        assert_eq!(amount(&result, "BASIC"), Some(1_000_000));
        assert_eq!(amount(&result, "HOUSING"), Some(250_000));
        assert_eq!(amount(&result, "OTHER"), Some(50_000));
        assert_eq!(result.gross, 1_300_000);
        assert_eq!(result.deductions, 0);
        assert_eq!(result.net, 1_300_000);
        assert!(result.warnings.is_empty());
    }

    /// T-0198d: 1 300 000 / 30 a day, the same as a day of absence, whatever the month's length.
    #[test]
    fn days_by_hand_are_worth_the_daily_wage() {
        let mut input = month();
        input.days_added = 3;
        input.days_deducted = 1;
        let result = calculate(&input);
        assert_eq!(amount(&result, WORK_DAYS_ADDED), Some(130_000));
        assert_eq!(amount(&result, WORK_DAYS_DEDUCTED), Some(43_333));
        assert_eq!(result.net, 1_300_000 + 130_000 - 43_333);
        let mut absent = month();
        absent.absent_days = 1;
        assert_eq!(amount(&calculate(&absent), "ABSENCE"), Some(43_333));
        // HR's deduction, not pay that was never earned: it uses up the room of the half wage.
        assert_eq!(wage_due(&result), 1_430_000);
        assert_eq!(manual_deductions(&input), 43_333);
    }

    #[test]
    fn zero_components_are_left_out_but_basic_stays() {
        let mut input = month();
        input.basic = 0;
        input.other = 0;
        let result = calculate(&input);
        assert_eq!(amount(&result, "BASIC"), Some(0));
        assert_eq!(amount(&result, "OTHER"), None);
    }

    #[test]
    fn a_part_month_is_paid_pro_rata_by_calendar_days() {
        let mut input = month();
        input.employed_days = 10;
        let result = calculate(&input);
        // 1 000 000 × 10 / 31 = 322 580.645… → 322 581
        assert_eq!(amount(&result, "BASIC"), Some(322_581));
        // 250 000 × 10 / 31 = 80 645.16… → 80 645
        assert_eq!(amount(&result, "HOUSING"), Some(80_645));
        assert_eq!(result.lines[0].quantity, Some(10));
    }

    #[test]
    fn recurring_components_are_paid_and_count_in_the_daily_wage() {
        let mut input = month();
        input.recurring = vec![("TRANSPORT".to_owned(), 60_000)];
        input.absent_days = 1;
        let result = calculate(&input);
        assert_eq!(amount(&result, "TRANSPORT"), Some(60_000));
        // (1 300 000 + 60 000) / 30 = 45 333.33 → 45 333
        assert_eq!(amount(&result, "ABSENCE"), Some(45_333));
    }

    #[test]
    fn absence_and_unpaid_leave_are_deducted_at_the_daily_wage() {
        let mut input = month();
        input.absent_days = 2;
        input.unpaid_leave_days = 3;
        let result = calculate(&input);
        // daily wage 1 300 000 / 30 = 43 333.33
        assert_eq!(amount(&result, "ABSENCE"), Some(86_667));
        assert_eq!(amount(&result, "UNPAID_LEAVE"), Some(130_000));
        assert_eq!(result.deductions, 216_667);
        assert_eq!(result.net, 1_300_000 - 216_667);
    }

    #[test]
    fn sick_days_lose_the_unpaid_share_of_the_same_daily_wage() {
        let mut input = month();
        input.sick_reduced = vec![
            SickReduction {
                days: 5,
                deducted_bp: 2_500,
            },
            SickReduction {
                days: 3,
                deducted_bp: 10_000,
            },
        ];
        input.unpaid_leave_days = 3;
        let result = calculate(&input);
        let sick: Vec<_> = result
            .lines
            .iter()
            .filter(|l| l.code == SICK_LEAVE_REDUCED)
            .map(|l| (l.kind, l.quantity, l.unit, l.rate_bp, l.amount))
            .collect();
        let days = Some(LineUnit::Days);
        assert_eq!(
            sick,
            vec![
                // 1 300 000 / 30 × 5 × 25 % = 54 166.67 → 54 167
                (LineKind::Deduction, Some(5), days, Some(2_500), 54_167),
                (LineKind::Deduction, Some(3), days, Some(10_000), 130_000),
            ]
        );
        // An unpaid sick day costs exactly what an unpaid leave day costs.
        assert_eq!(amount(&result, "UNPAID_LEAVE"), Some(130_000));
        assert_eq!(result.net, 1_300_000 - 54_167 - 130_000 - 130_000);
        // Art. 93: the share not paid was never due, so it lowers the wage the caps are measured on.
        assert_eq!(wage_due(&result), result.net);
        // Nothing to reduce: no line at all.
        input.sick_reduced = vec![SickReduction {
            days: 4,
            deducted_bp: 0,
        }];
        assert_eq!(amount(&calculate(&input), SICK_LEAVE_REDUCED), None);
    }

    #[test]
    fn late_minutes_follow_the_company_rule() {
        let mut input = month();
        input.late_minutes = 90;
        // NONE (default): nothing deducted.
        assert_eq!(amount(&calculate(&input), "LATE"), None);
        // MINUTE_RATE with 30 minutes allowance: 60 minutes at the minute wage.
        input.late_rule = LateRule {
            by_minute: true,
            allowance_minutes: 30,
        };
        let result = calculate(&input);
        // minute wage = 1 300 000 × 6 / (30 × 48 × 60) = 90.277…; × 60 = 5 416.67 → 5 417
        assert_eq!(amount(&result, "LATE"), Some(5_417));
        assert_eq!(result.lines.last().map(|l| l.quantity), Some(Some(60)));
        // Within the allowance: nothing.
        input.late_minutes = 30;
        assert_eq!(amount(&calculate(&input), "LATE"), None);
    }

    #[test]
    fn overtime_is_the_hourly_wage_plus_half_the_hourly_basic() {
        let mut input = month();
        input.overtime_minutes = 120;
        let result = calculate(&input);
        // daily hours 8 → hourly wage 1 300 000 / 240 = 5 416.67; half hourly basic 1 000 000 / 480
        // = 2 083.33; per hour 7 500.00; 2 hours = 15 000.
        assert_eq!(amount(&result, "OVERTIME"), Some(15_000));
        assert_eq!(result.gross, 1_315_000);
    }

    #[test]
    fn the_overtime_policy_pays_more_but_never_less_than_the_law() {
        let mut input = month();
        input.overtime_minutes = 120;
        // (premium of the policy, the amount of two hours, the premium kept on the line)
        for (premium, expected, kept) in [
            // The default policy: today's line, to the halala.
            (5_000, 15_000, 5_000),
            // Double: the hourly wage + the whole hourly basic = (13 000 + 10 000) / 240 × 2 = 191.67.
            (10_000, 19_167, 10_000),
            // 2.5: + 1.5 × the hourly basic = (13 000 + 15 000) / 240 × 2 = 233.33.
            (15_000, 23_333, 15_000),
            // Below the law is paid at the law.
            (2_000, 15_000, 5_000),
        ] {
            input.overtime_premium_bp = premium;
            let result = calculate(&input);
            assert_eq!(amount(&result, "OVERTIME"), Some(expected), "{premium}");
            let basis = result
                .lines
                .iter()
                .find_map(|l| l.overtime.clone())
                .unwrap();
            assert_eq!(basis.premium_bp, kept, "{premium}");
        }
    }

    /// T-0218, the example of the card: basic 12 000, full wage 16 850, 48 hours over five days.
    fn long_day() -> EmployeeMonth {
        EmployeeMonth {
            basic: 1_200_000,
            housing: 400_000,
            other: 85_000,
            work_days_per_week: 5,
            overtime_minutes: 120,
            ..month()
        }
    }

    #[test]
    fn a_day_longer_than_eight_hours_is_priced_as_eight() {
        let mut input = long_day();
        let result = calculate(&input);
        // (16 850 + 6 000) / 240 × 2 = 190.4167
        assert_eq!(amount(&result, "OVERTIME"), Some(19_042));
        let line = result.lines.iter().find(|l| l.code == "OVERTIME").unwrap();
        assert_eq!(
            line.overtime,
            Some(OvertimeBasis {
                day_rule: OvertimeDayRule::EightOrContract,
                month_days: 30,
                day_minutes: 480,
                monthly_wage: 1_685_000,
                monthly_basic: 1_200_000,
                hourly_wage: 7_021,
                hourly_basic: 5_000,
                premium_bp: 5_000,
                hour_amount: 9_521,
                policy_hours: None,
                raised_to: None,
                whole_formula: false,
            })
        );
        assert!(
            result
                .lines
                .iter()
                .all(|l| (l.code == "OVERTIME") == l.overtime.is_some())
        );
        // The contract's own day: / 288.
        input.overtime_day = OvertimeDayRule::Contract;
        let result = calculate(&input);
        assert_eq!(amount(&result, "OVERTIME"), Some(15_868));
        let basis = result
            .lines
            .iter()
            .find_map(|l| l.overtime.clone())
            .unwrap();
        assert_eq!((basis.day_minutes, basis.hourly_wage), (576, 5_851));
    }

    #[test]
    fn the_overtime_hour_follows_the_ministry_example_and_shorter_days() {
        let overtime = |input: &EmployeeMonth| amount(&calculate(input), "OVERTIME").unwrap();
        // Total 6 000, basic 4 000, 3 hours: 33.33 an hour.
        let ministry = EmployeeMonth {
            basic: 400_000,
            housing: 200_000,
            other: 0,
            work_days_per_week: 6,
            policy_hours: None,
            overtime_minutes: 180,
            ..month()
        };
        assert_eq!(overtime(&ministry), 10_000);
        // (hours, days, the amount of two hours): 8, 8 and 7 hours a day, the same under both rules.
        for (weekly_hours, work_days_per_week, expected) in
            [(48, 6, 19_042), (40, 5, 19_042), (35, 5, 21_762)]
        {
            for overtime_day in [OvertimeDayRule::EightOrContract, OvertimeDayRule::Contract] {
                let input = EmployeeMonth {
                    weekly_hours,
                    work_days_per_week,
                    overtime_day,
                    ..long_day()
                };
                assert_eq!(
                    overtime(&input),
                    expected,
                    "{weekly_hours} h, {overtime_day:?}"
                );
            }
        }
    }

    /// T-0285: 7 200.00 a month, all of it basic salary, so an hour of a day of 8 hours is 30.00. Worked out by hand.
    #[test]
    fn the_hours_of_a_policy_price_overtime_and_lateness_within_the_law() {
        let priced = |policy_hours, (weekly_hours, work_days_per_week)| {
            let input = EmployeeMonth {
                basic: 720_000,
                housing: 0,
                other: 0,
                weekly_hours,
                work_days_per_week,
                policy_hours,
                overtime_minutes: 120,
                late_minutes: 60,
                late_rule: LateRule {
                    by_minute: true,
                    allowance_minutes: 0,
                },
                ..month()
            };
            let result = calculate(&input);
            let of = |code: &str| result.lines.iter().find(|l| l.code == code).unwrap();
            let basis = of("OVERTIME").overtime.clone().unwrap();
            assert_eq!(basis.policy_hours, policy_hours);
            (
                of("OVERTIME").amount,
                of("LATE").amount,
                basis.day_minutes,
                basis.raised_to,
            )
        };
        let eight = (48, 6);
        // Two hours at 30.00 + 50 %; one hour late 30.00.
        assert_eq!(priced(None, eight), (9_000, 3_000, 480, None));
        assert_eq!(priced(Some(8), eight), (9_000, 3_000, 480, None));
        // 7 200 / 30 / 6 = 40.00 an hour. Lateness keeps his real day of 8 hours.
        assert_eq!(priced(Some(6), eight), (12_000, 3_000, 360, None));
        // Overtime counts 8 of the 12 hours; lateness 7 200 / 30 / 12 = 20.00.
        assert_eq!(priced(Some(12), eight), (9_000, 2_000, 480, None));
        // His real day is 6 hours: the law gives 40.00 + 50 % whatever the policy says.
        let six = (36, 6);
        assert_eq!(priced(None, six), (12_000, 4_000, 360, None));
        assert_eq!(priced(Some(12), six), (12_000, 2_000, 480, Some(12_000)));
        // A day of 9.6 hours: 25.00 an hour late without a policy, and with one of 9 hours no more than that.
        let long = (48, 5);
        assert_eq!(priced(None, long), (9_000, 2_500, 480, None));
        assert_eq!(priced(Some(9), long), (9_000, 2_500, 480, None));
    }

    /// T-0285: a base of its own is priced with the same hours, overtime never below the law and lateness never above it.
    #[test]
    fn a_base_is_priced_with_the_hours_of_the_policy() {
        let base = ItemBase {
            own: None,
            fixed: None,
            monthly: Exact::whole(3_600),
            rule: crate::item_rules::LineFormula {
                sentence: crate::formula::Sentence {
                    ar: String::new(),
                    en: String::new(),
                },
                values: Vec::new(),
                raised_to: None,
                lowered_to: None,
            },
            problem: None,
        };
        let mut input = EmployeeMonth {
            basic: 720_000,
            housing: 0,
            other: 0,
            weekly_hours: 48,
            work_days_per_week: 6,
            policy_hours: Some(12),
            late_minutes: 60,
            late_rule: LateRule {
                by_minute: true,
                allowance_minutes: 0,
            },
            ..month()
        };
        input.bases.insert("LATE".to_owned(), base);
        // 3 600 / 30 / 12.
        assert_eq!(amount(&calculate(&input), "LATE"), Some(1_000));
        // 3 600 / 30 / 8: the policy is shorter than his real day.
        input.policy_hours = Some(6);
        assert_eq!(amount(&calculate(&input), "LATE"), Some(1_500));
    }

    #[test]
    fn late_minutes_keep_the_real_day_under_both_overtime_rules() {
        for overtime_day in [OvertimeDayRule::EightOrContract, OvertimeDayRule::Contract] {
            let mut input = EmployeeMonth {
                late_minutes: 30,
                late_rule: LateRule {
                    by_minute: true,
                    allowance_minutes: 0,
                },
                overtime_day,
                ..long_day()
            };
            // 16 850 / 288 / 2 = 29.25
            assert_eq!(amount(&calculate(&input), "LATE"), Some(2_925));
            // Late for the whole day of 9.6 hours: the wage of the day, 561.67.
            input.late_minutes = late_within_the_day([700].into_iter(), 48, 5);
            assert_eq!(input.late_minutes, 576);
            assert_eq!(amount(&calculate(&input), "LATE"), Some(56_167));
        }
        // The limit is per day, not on the sum of the month.
        assert_eq!(
            late_within_the_day([500, 0, 20, 90].into_iter(), 40, 5),
            590
        );
    }

    #[test]
    fn one_off_entries_are_added_and_deducted() {
        let mut input = month();
        input.additions = vec![("BONUS".to_owned(), 100_000)];
        input.deductions = vec![("ADVANCE".to_owned(), 30_000)];
        let result = calculate(&input);
        assert_eq!(result.gross, 1_400_000);
        assert_eq!(result.deductions, 30_000);
        assert_eq!(result.net, 1_370_000);
    }

    #[test]
    fn gosi_uses_basic_plus_housing_within_the_bounds() {
        let mut input = month();
        input.gosi = Some(GosiTerms {
            employee_rate_bp: 975,
            employer_rate_bp: 1175,
            min_wage: 150_000,
            max_wage: 4_500_000,
            commission: 0,
        });
        let result = calculate(&input);
        // base 1 250 000 × 9.75 % = 121 875; × 11.75 % = 146 875
        assert_eq!(amount(&result, "GOSI_EMPLOYEE"), Some(121_875));
        assert_eq!(amount(&result, "GOSI_EMPLOYER"), Some(146_875));
        assert_eq!(result.employer, 146_875);
        assert_eq!(result.net, 1_300_000 - 121_875);
        // Capped at the maximum contribution wage.
        input.basic = 5_000_000;
        let result = calculate(&input);
        assert_eq!(amount(&result, "GOSI_EMPLOYEE"), Some(438_750));
        // Raised to the minimum.
        input.basic = 50_000;
        input.housing = 0;
        let result = calculate(&input);
        assert_eq!(amount(&result, "GOSI_EMPLOYEE"), Some(14_625));
    }

    /// T-0291: the commission that counts stands beside basic and housing before the bounds and the days; the pay itself does not move.
    #[test]
    fn a_commission_that_counts_is_in_the_contribution_wage() {
        let terms = |commission| GosiTerms {
            employee_rate_bp: 975,
            employer_rate_bp: 1175,
            min_wage: 150_000,
            max_wage: 4_500_000,
            commission,
        };
        for (wage, commission, employed, expected) in [
            (600_000, 150_000, 30, 750_000),
            (600_000, 150_000, 15, 375_000),
            (4_400_000, 100_000, 30, 4_500_000),
            (4_400_000, 100_001, 30, 4_500_000),
            (100_000, 20_000, 30, 150_000),
            (600_000, 0, 30, 600_000),
        ] {
            let taken = terms(commission).contribution(wage, employed, 30);
            assert_eq!(
                taken.wage, expected,
                "{wage} + {commission}, {employed} days"
            );
        }
        let taken = terms(150_000).contribution(600_000, 30, 30);
        assert_eq!((taken.employee, taken.employer), (73_125, 88_125));
    }

    #[test]
    fn non_saudi_gosi_is_employer_only() {
        let mut input = month();
        input.gosi = Some(GosiTerms {
            employee_rate_bp: 0,
            employer_rate_bp: 200,
            min_wage: 40_000,
            max_wage: 4_500_000,
            commission: 0,
        });
        let result = calculate(&input);
        assert_eq!(amount(&result, "GOSI_EMPLOYEE"), None);
        assert_eq!(amount(&result, "GOSI_EMPLOYER"), Some(25_000));
        assert_eq!(result.net, 1_300_000);
    }

    #[test]
    fn the_wage_due_leaves_out_unearned_pay_but_not_deductions() {
        let mut input = month();
        input.absent_days = 3;
        input.deductions = vec![("ADVANCE".to_owned(), 30_000)];
        input.gosi = Some(GosiTerms {
            employee_rate_bp: 975,
            employer_rate_bp: 1175,
            min_wage: 150_000,
            max_wage: 4_500_000,
            commission: 0,
        });
        let result = calculate(&input);
        // 1 300 000 − absence 130 000; the ADVANCE entry and GOSI do not lower the wage due.
        assert_eq!(wage_due(&result), 1_170_000);
        assert_eq!(half_wage_cap(1_170_000), 585_000);
        // Art. 93 (T-0128): the GOSI employee share (1 250 000 × 9.75 % = 121 875) uses up the
        // half-wage budget first.
        assert_eq!(statutory_deductions(&result), 121_875);
        assert_eq!(deduction_budget(&result), 585_000 - 121_875);
        assert_eq!(half_wage_cap(1_170_001), 585_000);
        assert_eq!(half_wage_cap(-5), 0);
        input.employed_days = 0;
        input.absent_days = 30;
        assert_eq!(wage_due(&calculate(&input)), 0);
    }

    /// T-0203 with T-0170: the hints about special limits read the wage due of a stored payslip.
    #[test]
    fn the_difference_of_another_month_is_no_wage_of_this_one() {
        let mut input = month();
        input.absent_days = 3;
        let mut result = calculate(&input);
        let due = wage_due(&result);
        result.add(line(CORRECTION_ADDED, LineKind::Earning, 500_000));
        assert_eq!(wage_due(&result), due);
        result.add(line(CORRECTION_DEDUCTED, LineKind::Deduction, 200_000));
        assert_eq!(wage_due(&result), due);
        // Nor is a loan paid out with the run (T-0279 S5).
        let code = loans::run_payout::LINE_CODE;
        result.add(line(code, LineKind::Earning, 900_000));
        assert_eq!(wage_due(&result), due);
    }

    #[test]
    fn the_gosi_share_pushes_a_loan_installment_that_fits_half_the_wage_to_next_month() {
        // T-0128 (Art. 93, QA): a Saudi with the 9.75 % GOSI share. Half the wage due is
        // 650 000; after GOSI (121 875) 528 125 is left, so a 600 000 installment that fits half
        // the wage on its own waits for the next run (the budget runs.rs passes to the loans).
        let mut input = month();
        input.gosi = Some(GosiTerms {
            employee_rate_bp: 975,
            employer_rate_bp: 1175,
            min_wage: 150_000,
            max_wage: 4_500_000,
            commission: 0,
        });
        let result = calculate(&input);
        assert_eq!(half_wage_cap(wage_due(&result)), 650_000);
        assert_eq!(deduction_budget(&result), 528_125);
        let installment = uuid::Uuid::from_u128(1);
        let due = [(installment, "LOAN_INSTALLMENT", 600_000)];
        // Without GOSI in the cap it would have been deducted this month.
        let (taken, _) = loans::payroll::allocate(&due, half_wage_cap(wage_due(&result)));
        assert_eq!(taken, vec![installment]);
        let (taken, held) = loans::payroll::allocate(&due, deduction_budget(&result));
        assert!(taken.is_empty());
        assert_eq!(held.total(), 0);
        assert_eq!(held.carried, vec![("LOAN_INSTALLMENT".to_owned(), 600_000)]);
        // A non-Saudi (no employee share) keeps the whole half wage for the same installment.
        input.gosi = Some(GosiTerms {
            employee_rate_bp: 0,
            employer_rate_bp: 200,
            min_wage: 40_000,
            max_wage: 4_500_000,
            commission: 0,
        });
        let (taken, _) = loans::payroll::allocate(&due, deduction_budget(&calculate(&input)));
        assert_eq!(taken, vec![installment]);
    }

    #[test]
    fn the_monthly_penalty_cap_is_five_days_of_basic() {
        // 1 000 000 / 30 × 5 = 166 666.67 → 166 666 (down).
        assert_eq!(monthly_penalty_cap(1_000_000), 166_666);
        assert_eq!(monthly_penalty_cap(600_000), 100_000);
        assert_eq!(monthly_penalty_cap(-1), 0);
    }

    #[test]
    fn deductions_above_the_pay_are_flagged() {
        let mut input = month();
        input.employed_days = 5;
        input.absent_days = 20;
        let result = calculate(&input);
        assert!(result.net < 0);
        assert_eq!(
            result.warnings,
            vec!["NET_NEGATIVE", UNPAID_DAYS_OVER_EMPLOYMENT]
        );
    }

    /// T-0216: the days change no amount, they only warn.
    #[test]
    fn days_by_hand_beside_unpaid_days_are_flagged() {
        let warned = |change: fn(&mut EmployeeMonth)| {
            let mut input = month();
            change(&mut input);
            calculate(&input).warnings
        };
        assert!(warned(|m| m.days_deducted = 3).is_empty());
        assert!(warned(|m| m.absent_days = 3).is_empty());
        // Days given back for an absence are no second deduction.
        let given_back = warned(|m| {
            m.absent_days = 3;
            m.days_added = 3;
        });
        assert!(given_back.is_empty());
        let partly_paid = warned(|m| {
            m.sick_reduced = vec![SickReduction {
                days: 4,
                deducted_bp: 2_500,
            }];
            m.days_deducted = 1;
        });
        assert!(partly_paid.is_empty());

        let absent: fn(&mut EmployeeMonth) = |m| m.absent_days = 1;
        let on_leave: fn(&mut EmployeeMonth) = |m| m.unpaid_leave_days = 1;
        let sick: fn(&mut EmployeeMonth) = |m| {
            m.sick_reduced = vec![SickReduction {
                days: 1,
                deducted_bp: WHOLE_DAY_BP,
            }];
        };
        for other in [absent, on_leave, sick] {
            let mut input = month();
            other(&mut input);
            input.days_deducted = 1;
            assert_eq!(calculate(&input).warnings, [DEDUCTED_DAYS_MAY_REPEAT]);
            // Ten days of employment: nine by hand and the other one fit, ten do not.
            input.employed_days = 10;
            input.days_deducted = 9;
            let fits = calculate(&input).warnings;
            assert!(!fits.contains(&UNPAID_DAYS_OVER_EMPLOYMENT));
            input.days_deducted = 10;
            let over = calculate(&input).warnings;
            assert!(over.contains(&UNPAID_DAYS_OVER_EMPLOYMENT));
        }
        // By hand alone, in a full month of 31 days.
        assert!(!warned(|m| m.days_deducted = 31).contains(&UNPAID_DAYS_OVER_EMPLOYMENT));
        assert!(warned(|m| m.days_deducted = 32).contains(&UNPAID_DAYS_OVER_EMPLOYMENT));
    }

    // ---- T-0253 S2: half a day of unpaid leave or absence, in hundredths of a day ----

    /// The month with `absent` and `unpaid_leave` hundredths of a day, as the run sets them.
    fn with_days_x100(mut input: EmployeeMonth, absent: i64, unpaid_leave: i64) -> EmployeeMonth {
        input.set_days_x100(absent, unpaid_leave);
        input
    }

    fn line_of<'a>(result: &'a Calculated, code: &str) -> &'a PayLine {
        result.lines.iter().find(|l| l.code == code).unwrap()
    }

    #[test]
    fn an_unpaid_half_day_costs_exactly_half_the_daily_wage() {
        // Monthly wage 13 000.00 SAR = 1 300 000 halalas; a day = 1 300 000 / 30 = 43 333.33 halalas.
        // Half a day = 1 300 000 x 50 / (30 x 100) = 21 666.67 -> 21 667 halalas (216.67 SAR), rounded once.
        let input = with_days_x100(month(), 0, 50);
        let result = calculate(&input);
        assert_eq!(amount(&result, "UNPAID_LEAVE"), Some(21_667));
        assert_eq!(amount(&result, "ABSENCE"), None);
        assert_eq!(result.net, 1_300_000 - 21_667);
        // The line says half a day: 0 whole days and 50 hundredths.
        let line = line_of(&result, "UNPAID_LEAVE");
        assert_eq!((line.quantity, line.quantity_x100), (Some(0), Some(50)));
        assert_eq!(line.unit, Some(LineUnit::Days));
        // Pay never earned, as a whole day of unpaid leave is: outside the wage due of Art. 93.
        assert_eq!(wage_due(&result), 1_300_000 - 21_667);
        assert_eq!(manual_deductions(&input), 0);
        // The whole days of the month are 0: readers of the old figures see no unpaid day.
        assert_eq!((input.unpaid_leave_days, input.absent_days), (0, 0));
    }

    #[test]
    fn a_paid_half_day_changes_nothing() {
        // A paid half is no unpaid leave and, worked on the other half, no absence: 0 and 0 hundredths.
        let input = with_days_x100(month(), 0, 0);
        assert_eq!(input.days_x100, None);
        assert_eq!(calculate(&input), calculate(&month()));
    }

    #[test]
    fn two_unpaid_halves_are_one_whole_unpaid_day_to_the_halala() {
        // Two halves of a month are added BEFORE the one rounding: 50 + 50 = 100 hundredths = 1 day.
        // 1 300 000 / 30 = 43 333.33 -> 43 333, and not 21 667 + 21 667 = 43 334.
        let halves = with_days_x100(month(), 0, 100);
        let mut whole = month();
        whole.unpaid_leave_days = 1;
        // Not only the amount: the stored month and every line are those of a whole day.
        assert_eq!(halves, whole);
        assert_eq!(calculate(&halves), calculate(&whole));
        assert_eq!(amount(&calculate(&halves), "UNPAID_LEAVE"), Some(43_333));
        assert_eq!(
            line_of(&calculate(&halves), "UNPAID_LEAVE").quantity_x100,
            None
        );

        // The same with a wage whose half day rounds up: 10 000.00 SAR. A day = 33 333.33 -> 33 333; a half =
        // 16 666.67 -> 16 667; two halves = one day = 33 333.
        let mut ten = month();
        (ten.housing, ten.other) = (0, 0);
        let result = |x100| calculate(&with_days_x100(ten.clone(), 0, x100));
        assert_eq!(amount(&result(50), "UNPAID_LEAVE"), Some(16_667));
        assert_eq!(amount(&result(100), "UNPAID_LEAVE"), Some(33_333));
    }

    #[test]
    fn whole_days_and_a_half_are_one_line_rounded_once() {
        // 1.5 days: 1 300 000 x 150 / 3000 = 65 000 exactly (a day 43 333 + a half 21 667 would be the same
        // here); 2.5 days: 1 300 000 x 250 / 3000 = 108 333.33 -> 108 333, while 2 days (86 667) + a half
        // (21 667) rounded apart would be 108 334.
        let result = calculate(&with_days_x100(month(), 0, 150));
        assert_eq!(amount(&result, "UNPAID_LEAVE"), Some(65_000));
        let line = line_of(&result, "UNPAID_LEAVE");
        assert_eq!((line.quantity, line.quantity_x100), (Some(1), Some(150)));
        let result = calculate(&with_days_x100(month(), 0, 250));
        assert_eq!(amount(&result, "UNPAID_LEAVE"), Some(108_333));
        assert_eq!(
            result
                .lines
                .iter()
                .filter(|l| l.code == "UNPAID_LEAVE")
                .count(),
            1
        );
    }

    #[test]
    fn the_absent_half_of_a_leave_day_costs_half_a_day_and_never_a_whole_one() {
        // Paid first half, he did not come for the second: absent 50 hundredths = 21 667, not a day (43 333).
        let paid_half = calculate(&with_days_x100(month(), 50, 0));
        assert_eq!(amount(&paid_half, "ABSENCE"), Some(21_667));
        assert_eq!(amount(&paid_half, "UNPAID_LEAVE"), None);
        assert_eq!(paid_half.net, 1_300_000 - 21_667);

        // An unpaid half on one day and the absent half of a PAID leave on another day: two halves of different
        // days, each on its own line, each rounded once: 21 667 and 21 667. They are not one day, so nothing caps
        // them (as a day of absence beside a day of unpaid leave always was 43 333 + 43 333 for 86 666.67).
        let apart = calculate(&with_days_x100(month(), 50, 50));
        assert_eq!(amount(&apart, "ABSENCE"), Some(21_667));
        assert_eq!(amount(&apart, "UNPAID_LEAVE"), Some(21_667));
        assert_eq!(apart.net, 1_300_000 - 43_334);

        // A day of absence and, on another day, the absent half of a leave: 1.5 days = 65 000 on one line.
        let more = calculate(&with_days_x100(month(), 150, 0));
        assert_eq!(amount(&more, "ABSENCE"), Some(65_000));
    }

    /// The month with `absent` and `unpaid_leave` hundredths, `same_day` days of them an unpaid half with the
    /// other half absent.
    fn with_same_day(
        mut input: EmployeeMonth,
        absent: i64,
        unpaid_leave: i64,
        same_day: i64,
    ) -> EmployeeMonth {
        input.set_days(absent, unpaid_leave, same_day);
        input
    }

    /// (ABSENCE, UNPAID_LEAVE) of the result.
    fn day_lines(input: &EmployeeMonth) -> (i64, i64) {
        let result = calculate(input);
        (
            amount_of(&result, "ABSENCE"),
            amount_of(&result, "UNPAID_LEAVE"),
        )
    }

    #[test]
    fn an_unpaid_half_and_the_absent_other_half_never_cost_more_than_the_day() {
        // 13 000.00 SAR: the day is 1 300 000 / 30 = 43 333.33 -> 43 333. Its two halves are 21 667 + 21 667 =
        // 43 334 when each line is rounded on its own. The halala comes off the ABSENCE line: 21 666 + 21 667.
        let input = with_same_day(month(), 50, 50, 1);
        assert_eq!(day_lines(&input), (21_666, 21_667));
        let result = calculate(&input);
        assert_eq!(result.net, 1_300_000 - 43_333);
        // The lines still say half a day each.
        assert_eq!(line_of(&result, "ABSENCE").quantity_x100, Some(50));
        assert_eq!(line_of(&result, "UNPAID_LEAVE").quantity_x100, Some(50));
        // The same day as one whole unpaid day costs the same 43 333.
        let mut whole = month();
        whole.unpaid_leave_days = 1;
        assert_eq!(calculate(&whole).net, result.net);

        // 10 000.00 SAR: the day is 33 333.33 -> 33 333; the halves 16 667 + 16 667 = 33 334 -> 16 666 + 16 667.
        let mut ten = month();
        (ten.housing, ten.other) = (0, 0);
        assert_eq!(
            day_lines(&with_same_day(ten.clone(), 50, 50, 1)),
            (16_666, 16_667)
        );
    }

    #[test]
    fn the_cap_of_a_day_follows_the_day_basis() {
        // 13 000.00 SAR by the days of the month.
        // 31 days: day 41 935.48 -> 41 935; half 20 967.74 -> 20 968; two halves 41 936 -> 20 967 + 20 968.
        // 30 days: day 43 333; half 21 667 -> 21 666 + 21 667.
        // 28 days: a day taken off never costs more than 1 / 30, so as in 30 days (T-0286).
        for (days, absence, leave, day) in [
            (31, 20_967, 20_968, 41_935),
            (30, 21_666, 21_667, 43_333),
            (28, 21_666, 21_667, 43_333),
        ] {
            for rules in [CALENDAR, CALENDAR_BY_THE_DAY] {
                let input = with_same_day(month_of(days, days, rules), 50, 50, 1);
                assert_eq!(day_lines(&input), (absence, leave), "{days} days");
                assert!(absence + leave <= day);
            }
        }
    }

    #[test]
    fn several_such_days_in_a_month_cost_at_most_their_days() {
        // 13 000.00 SAR. Two days: 100 + 100 hundredths, 43 333 + 43 333 = 86 666, under two days (86 666.67 ->
        // 86 667): untouched. Three days: 65 000 + 65 000 = 130 000 = three days exactly.
        assert_eq!(
            day_lines(&with_same_day(month(), 100, 100, 2)),
            (43_333, 43_333)
        );
        assert_eq!(
            day_lines(&with_same_day(month(), 150, 150, 3)),
            (65_000, 65_000)
        );
        // 10 000.10 SAR (1 000 010 halalas): a day is 33 333.67. Two such days: each line 1 000 010 x 100 / 3000 =
        // 33 333.67 -> 33 334, together 66 668; two days are 66 667.33 -> 66 667. One halala off the absence.
        let mut odd = month();
        (odd.basic, odd.housing, odd.other) = (1_000_010, 0, 0);
        assert_eq!(
            day_lines(&with_same_day(odd.clone(), 100, 100, 2)),
            (33_333, 33_334)
        );
        // The totals are whole days there, and the days are still known to the month.
        assert_eq!(with_same_day(odd.clone(), 100, 100, 2).same_day_halves(), 2);
        // Without such a day the same wage and the same whole days are what they always were.
        let mut whole = odd;
        (whole.absent_days, whole.unpaid_leave_days) = (1, 1);
        assert_eq!(day_lines(&whole), (33_334, 33_334));
        assert_eq!(whole.days_x100, None);
    }

    #[test]
    fn halves_of_different_days_are_not_capped_together() {
        // An absent half on one day (beside a PAID leave half) and an unpaid half on another day he worked: no day
        // has both, so each line is its own rounding: 21 667 + 21 667.
        assert_eq!(
            day_lines(&with_same_day(month(), 50, 50, 0)),
            (21_667, 21_667)
        );
        // One such day and, on another day, one more unpaid half: only the day with both is capped. The leave
        // line is 100 hundredths = 43 333; the absence 21 667 less the halala of that day.
        assert_eq!(
            day_lines(&with_same_day(month(), 50, 100, 1)),
            (21_666, 43_333)
        );
        // More such days claimed than there are halves for: counted down to what the figures hold.
        assert_eq!(with_same_day(month(), 0, 50, 3).same_day_halves(), 0);
        assert_eq!(with_same_day(month(), 50, 150, 3).same_day_halves(), 1);
        // A month of whole days has none, keeps no hundredths and is calculated as before.
        assert_eq!(DaysX100::kept(200, 300, 0), None);
        // HR types whole days on a correction: the days with both halves that still fit stay.
        let mut typed = with_same_day(month(), 50, 50, 1);
        typed.set_days_x100(0, 50);
        assert_eq!(typed.same_day_halves(), 0);
    }

    #[test]
    fn the_days_with_both_halves_are_stored_only_when_there_are_some() {
        let none = serde_json::to_value(DaysX100::kept(50, 0, 0).unwrap()).unwrap();
        assert_eq!(none, serde_json::json!({ "absent": 50, "unpaid_leave": 0 }));
        let one = DaysX100::kept(50, 50, 1).unwrap();
        let sent = serde_json::to_value(one).unwrap();
        assert_eq!(sent["same_day_halves"], 1);
        assert_eq!(serde_json::from_value::<DaysX100>(sent).unwrap(), one);
        // Stored without the key: none.
        let old: DaysX100 = serde_json::from_value(none).unwrap();
        assert_eq!(old.same_day_halves, 0);
    }

    #[test]
    fn half_a_day_follows_the_day_basis_of_the_run() {
        // (days of the month, half of 1/30, half of 1/the days of the month)
        // 1 300 000 x 50 / 3000 = 21 666.67; / 3100 = 20 967.74; / 2800 would be 23 214.29: never above 1 / 30.
        for (days, thirty, calendar) in [
            (31, 21_667, 20_968),
            (30, 21_667, 21_667),
            (28, 21_667, 21_667),
        ] {
            for (rules, half) in [
                (THIRTY, thirty),
                (THIRTY_BY_THE_DAY, thirty),
                (CALENDAR, calendar),
                (CALENDAR_BY_THE_DAY, calendar),
            ] {
                let result = calculate(&with_days_x100(month_of(days, days, rules), 50, 50));
                assert_eq!(amount_of(&result, "UNPAID_LEAVE"), half, "{days} days");
                assert_eq!(amount_of(&result, "ABSENCE"), half, "{days} days");
            }
        }
    }

    #[test]
    fn half_a_day_in_a_first_or_last_month_is_half_of_the_full_daily_wage() {
        // Joined on the 22nd of a 31-day month: 10 employed days. The fixed pay is prorated as before, and the
        // unpaid half costs half a day of the FULL monthly wage, as a whole unpaid day does: 21 667.
        let part = month_of(31, 10, THIRTY);
        let without = calculate(&part);
        let with = calculate(&with_days_x100(part.clone(), 0, 50));
        assert_eq!(with.gross, without.gross);
        assert_eq!(with.net, without.net - 21_667);
        let mut whole = part;
        whole.unpaid_leave_days = 1;
        assert_eq!(amount(&calculate(&whole), "UNPAID_LEAVE"), Some(43_333));
    }

    #[test]
    fn half_a_day_moves_no_other_line() {
        // Late minutes, overtime and GOSI of a month are priced from the wage, not from the days worked: with
        // and without the half every line but the two day lines is the same.
        let mut busy = month();
        busy.late_minutes = 45;
        busy.overtime_minutes = 120;
        busy.days_added = 1;
        busy.gosi = Some(GosiTerms {
            employee_rate_bp: 975,
            employer_rate_bp: 1_175,
            min_wage: 150_000,
            max_wage: 4_500_000,
            commission: 0,
        });
        let plain = calculate(&busy);
        let half = calculate(&with_days_x100(busy, 50, 50));
        let others = |result: &Calculated| -> Vec<PayLine> {
            let day_line = |l: &&PayLine| l.code != "ABSENCE" && l.code != "UNPAID_LEAVE";
            result.lines.iter().filter(day_line).cloned().collect()
        };
        assert_eq!(others(&half), others(&plain));
        assert_eq!(half.gross, plain.gross);
        assert_eq!(half.net, plain.net - 21_667 - 21_667);
    }

    #[test]
    fn the_warnings_of_days_by_hand_count_half_a_day() {
        // Half a day not paid beside a day taken off by hand may be the same day: flagged, as a whole day is.
        let mut input = with_days_x100(month(), 0, 50);
        input.days_deducted = 1;
        assert_eq!(calculate(&input).warnings, [DEDUCTED_DAYS_MAY_REPEAT]);
        // Ten days of employment: 9 by hand and half a day fit (9.5), 10 and a half do not (10.5).
        input.employed_days = 10;
        input.days_deducted = 9;
        assert!(
            !calculate(&input)
                .warnings
                .contains(&UNPAID_DAYS_OVER_EMPLOYMENT)
        );
        input.days_deducted = 10;
        assert!(
            calculate(&input)
                .warnings
                .contains(&UNPAID_DAYS_OVER_EMPLOYMENT)
        );
    }

    #[test]
    fn the_hundredths_are_kept_only_when_a_half_is_there() {
        assert_eq!(DaysX100::when_not_whole(0, 0), None);
        assert_eq!(DaysX100::when_not_whole(200, 300), None);
        let half = DaysX100::when_not_whole(150, 300).unwrap();
        assert_eq!((half.absent, half.unpaid_leave), (150, 300));
        // Whole days without the hundredths read as hundredths; with them the exact figures win.
        let mut input = month();
        (input.absent_days, input.unpaid_leave_days) = (2, 3);
        assert_eq!((input.absent_x100(), input.unpaid_leave_x100()), (200, 300));
        input.set_days_x100(150, 50);
        assert_eq!((input.absent_days, input.unpaid_leave_days), (1, 0));
        assert_eq!((input.absent_x100(), input.unpaid_leave_x100()), (150, 50));
    }

    #[test]
    fn a_line_stored_before_half_days_reads_as_it_was() {
        // A stored line of an old payslip has no `quantity_x100`: it reads as whole days and is written back
        // without the field.
        let stored = serde_json::json!({
            "code": "UNPAID_LEAVE", "kind": "DEDUCTION", "amount": 130_000, "quantity": 3, "unit": "DAYS"
        });
        let line: PayLine = serde_json::from_value(stored).unwrap();
        assert_eq!((line.quantity, line.quantity_x100), (Some(3), None));
        let mut whole = month();
        whole.unpaid_leave_days = 3;
        let now = calculate(&whole);
        assert_eq!(line_of(&now, "UNPAID_LEAVE"), &line);
        let written = serde_json::to_value(&line).unwrap();
        assert!(written.get("quantity_x100").is_none());
        // And a line with a half keeps it through storage.
        let half = calculate(&with_days_x100(month(), 0, 50));
        let line = line_of(&half, "UNPAID_LEAVE");
        let back: PayLine = serde_json::from_value(serde_json::to_value(line).unwrap()).unwrap();
        assert_eq!(&back, line);
        assert_eq!(serde_json::to_value(line).unwrap()["quantity_x100"], 50);
    }

    const THIRTY: DayRules = DayRules {
        day_basis: DayBasis::Days30,
        proration: Proration::CalendarDays,
        joiner_difference: JoinerDifference::InPay,
        paid_leave_difference: PaidLeaveDifference::InPay,
        salary_change_in_month: SalaryChangeInMonth::WholeMonth,
        worked_days: WorkedDays::CALENDAR,
    };
    const THIRTY_BY_THE_DAY: DayRules = DayRules {
        day_basis: DayBasis::Days30,
        proration: Proration::DayBasis,
        joiner_difference: JoinerDifference::InPay,
        paid_leave_difference: PaidLeaveDifference::InPay,
        salary_change_in_month: SalaryChangeInMonth::WholeMonth,
        worked_days: WorkedDays::CALENDAR,
    };
    const CALENDAR: DayRules = DayRules {
        day_basis: DayBasis::CalendarDays,
        proration: Proration::CalendarDays,
        joiner_difference: JoinerDifference::InPay,
        paid_leave_difference: PaidLeaveDifference::InPay,
        salary_change_in_month: SalaryChangeInMonth::WholeMonth,
        worked_days: WorkedDays::CALENDAR,
    };
    const CALENDAR_BY_THE_DAY: DayRules = DayRules {
        day_basis: DayBasis::CalendarDays,
        proration: Proration::DayBasis,
        joiner_difference: JoinerDifference::InPay,
        paid_leave_difference: PaidLeaveDifference::InPay,
        salary_change_in_month: SalaryChangeInMonth::WholeMonth,
        worked_days: WorkedDays::CALENDAR,
    };

    /// The fixture in a month of `days` days with `employed` of them inside the employment.
    fn month_of(days: i64, employed: i64, rules: DayRules) -> EmployeeMonth {
        EmployeeMonth {
            days_in_period: days,
            employed_days: employed,
            rules,
            ..month()
        }
    }

    fn amount_of(result: &Calculated, code: &str) -> i64 {
        result
            .lines
            .iter()
            .filter(|l| l.code == code)
            .map(|l| l.amount)
            .sum()
    }

    /// T-0251 S1: the built-in rules are what every run had before the settings existed.
    #[test]
    fn the_built_in_day_rules_are_thirty_days_and_calendar_proration() {
        assert_eq!(DayRules::default(), THIRTY);
        for days in [28, 29, 30, 31] {
            let all = |rules: DayRules| {
                let price = rules.day_price(days);
                (price.chosen(), price.taken_off(), price.added())
            };
            assert_eq!(all(THIRTY), (30, 30, 30));
            assert_eq!(all(CALENDAR), (days, days.max(30), days.min(30)));
        }
        assert_eq!(
            DayBasis::from_db(DayBasis::Days30.as_db()),
            Some(DayBasis::Days30)
        );
        assert_eq!(
            DayBasis::from_db(DayBasis::CalendarDays.as_db()),
            Some(DayBasis::CalendarDays)
        );
        assert_eq!(
            Proration::from_db(Proration::CalendarDays.as_db()),
            Some(Proration::CalendarDays)
        );
        assert_eq!(
            Proration::from_db(Proration::DayBasis.as_db()),
            Some(Proration::DayBasis)
        );
        assert_eq!(DayBasis::from_db("WORKING_DAYS"), None);
        assert_eq!(Proration::from_db("DAYS_30"), None);
    }

    /// T-0251 S1: somebody who joins on the 16th, in a month of 31, 30 and 28 days. Basic 10 000.00.
    #[test]
    fn a_joiner_on_the_16th_is_paid_as_the_day_rules_say() {
        // (days of the month, employed days, by the days of the month, 30 days by the day)
        let months = [
            // 16 / 31 = 5 161.29; 16 / 30 = 5 333.33
            (31, 16, 516_129, 533_333),
            // 15 / 30 either way
            (30, 15, 500_000, 500_000),
            // 13 / 28 = 4 642.86; 13 / 30 = 4 333.33 is less, so the calendar counts (ADR-0018)
            (28, 13, 464_286, 464_286),
        ];
        for (days, employed, by_calendar, by_thirty) in months {
            let basic = |rules| amount_of(&calculate(&month_of(days, employed, rules)), "BASIC");
            assert_eq!(basic(THIRTY), by_calendar, "{days} days, built in");
            assert_eq!(basic(CALENDAR), by_calendar, "{days} days, calendar");
            // With the days of the month as the day basis, the wage of a day gives the same.
            assert_eq!(basic(CALENDAR_BY_THE_DAY), by_calendar, "{days} days");
            assert_eq!(
                basic(THIRTY_BY_THE_DAY),
                by_thirty,
                "{days} days, 30 by the day"
            );
        }
    }

    /// T-0251 S1: a full month is paid in full whatever the rules, and employed days at the wage of a day never
    /// pay more than the month.
    #[test]
    fn a_month_by_the_day_never_pays_more_or_less_than_a_full_month() {
        for rules in [THIRTY, THIRTY_BY_THE_DAY, CALENDAR, CALENDAR_BY_THE_DAY] {
            for days in [28, 29, 30, 31] {
                let full = calculate(&month_of(days, days, rules));
                assert_eq!(amount_of(&full, "BASIC"), 1_000_000, "{days} days");
                assert_eq!(full.gross, 1_300_000, "{days} days");
            }
        }
        // Joined on the 2nd of a month of 31 days: 30 employed days at 1 / 30 are the whole wage.
        let thirty_of_31 = calculate(&month_of(31, 30, THIRTY_BY_THE_DAY));
        assert_eq!(amount_of(&thirty_of_31, "BASIC"), 1_000_000);
        // The same by the days of the month: 30 / 31 = 9 677.42.
        let by_calendar = calculate(&month_of(31, 30, THIRTY));
        assert_eq!(amount_of(&by_calendar, "BASIC"), 967_742);
    }

    /// T-0251 S1: the day of absence, unpaid leave and a day taken off by hand cost the wage of a day of the
    /// run's day basis, never more than 1 / 30; a day added gives never less. Wage 13 000.00.
    #[test]
    fn a_day_not_paid_costs_the_wage_of_a_day_of_the_day_basis() {
        // (days of the month, by the calendar: a day taken off, a day added)
        // 13 000 / 30 = 433.33; / 31 = 419.35; / 29 = 448.28; / 28 = 464.29
        for (days, taken_off, added) in [
            (31, 41_935, 43_333),
            (30, 43_333, 43_333),
            (29, 43_333, 44_828),
            (28, 43_333, 46_429),
        ] {
            for (rules, day, added) in [(THIRTY, 43_333, 43_333), (CALENDAR, taken_off, added)] {
                let mut input = month_of(days, days, rules);
                input.absent_days = 1;
                input.unpaid_leave_days = 1;
                input.days_deducted = 1;
                input.days_added = 1;
                input.sick_reduced = vec![SickReduction {
                    days: 1,
                    deducted_bp: WHOLE_DAY_BP,
                }];
                let result = calculate(&input);
                for code in [
                    "ABSENCE",
                    "UNPAID_LEAVE",
                    SICK_LEAVE_REDUCED,
                    WORK_DAYS_DEDUCTED,
                ] {
                    assert_eq!(amount_of(&result, code), day, "{code} in {days} days");
                }
                assert_eq!(amount_of(&result, WORK_DAYS_ADDED), added, "{days} days");
                assert_eq!(manual_deductions(&input), day);
            }
        }
    }

    /// T-0286, acceptance: by 24 or 26 days one day of absence, one of unpaid leave and two hours of overtime in any month. Basic
    /// 12 000.00: a day off is lowered to 400.00, a day added gives 500.00 or 461.54, two hours of eight a day at 150 % give
    /// 12 000 / 24 / 8 x 3 = 187.50 or 12 000 / 26 / 8 x 3 = 173.08.
    #[test]
    fn a_fixed_number_of_days_gives_more_and_never_takes_more() {
        for (day_basis, added, overtime) in [
            (DayBasis::Days24, 50_000, 18_750),
            (DayBasis::Days26, 46_154, 17_308),
        ] {
            assert_eq!(DayBasis::from_db(day_basis.as_db()), Some(day_basis));
            for days in [28, 29, 30, 31] {
                let rules = DayRules {
                    day_basis,
                    ..THIRTY
                };
                let mut input = EmployeeMonth {
                    basic: 1_200_000,
                    housing: 0,
                    other: 0,
                    recurring: Vec::new(),
                    weekly_hours: 48,
                    work_days_per_week: 6,
                    ..month_of(days, days, rules)
                };
                input.absent_days = 1;
                input.unpaid_leave_days = 1;
                input.days_added = 1;
                input.overtime_minutes = 120;
                let result = calculate(&input);
                assert_eq!(amount_of(&result, "ABSENCE"), 40_000);
                assert_eq!(amount_of(&result, "UNPAID_LEAVE"), 40_000);
                assert_eq!(amount_of(&result, WORK_DAYS_ADDED), added);
                assert_eq!(amount_of(&result, "OVERTIME"), overtime);
            }
        }
    }

    /// T-0286, acceptance: all unpaid days of a month together never cost more than its fixed pay, for each basis that somebody chose,
    /// a full month and a part of one. By 30 the days of a month of 31 still cost a day more (q953-2).
    #[test]
    fn all_days_off_never_cost_more_than_the_month() {
        for day_basis in [DayBasis::CalendarDays, DayBasis::Days24, DayBasis::Days26] {
            let rules = DayRules {
                day_basis,
                ..THIRTY
            };
            for days in 28..=31 {
                for employed in [1, 13, 16, days - 1, days] {
                    let mut input = month_of(days, employed, rules);
                    input.absent_days = employed - employed / 2;
                    input.unpaid_leave_days = employed / 2;
                    let result = calculate(&input);
                    let fixed = result.gross;
                    let taken = amount_of(&result, "ABSENCE") + amount_of(&result, "UNPAID_LEAVE");
                    assert!(
                        taken <= fixed,
                        "{day_basis:?} {employed} of {days}: {taken} > {fixed}"
                    );
                }
            }
        }
        let mut thirty = month_of(31, 31, THIRTY);
        thirty.absent_days = 31;
        assert_eq!(amount_of(&calculate(&thirty), "ABSENCE"), 1_343_333);
    }

    /// T-0286: the hour of overtime is an hour of the day the company chose, and of 1 / 30 where that gives more. 12 000.00 basic,
    /// two hours of eight a day at 150 %.
    #[test]
    fn overtime_follows_the_day_basis_and_never_pays_less_than_by_thirty() {
        // 12 000 / 30 / 8 = 50.00, x 3 = 150.00; / 29: 155.17; / 28: 160.71; / 31 would be 145.16.
        for (days, calendar, divisor) in [
            (28, 16_071, 28),
            (29, 15_517, 29),
            (30, 15_000, 30),
            (31, 15_000, 30),
        ] {
            for (rules, paid, divisor) in [(THIRTY, 15_000, 30), (CALENDAR, calendar, divisor)] {
                let mut input = month_of(days, days, rules);
                (input.basic, input.housing, input.other) = (1_200_000, 0, 0);
                input.overtime_minutes = 120;
                let result = calculate(&input);
                assert_eq!(amount_of(&result, "OVERTIME"), paid, "{days} {rules:?}");
                let basis = line_of(&result, "OVERTIME").overtime.as_ref().unwrap();
                assert_eq!(basis.month_days, divisor);
            }
        }
    }

    /// q1056-1, 9 000.00 after raises from 6 000.00 and 7 500.00: whatever the month is counted as, the days before a raise are
    /// the same part of what is paid, and a raise on the last day moves the rest.
    #[test]
    fn the_days_before_a_raise_are_their_part_of_a_month_counted_otherwise() {
        let month = |days: i64, before: i64, rules: DayRules, then: &[(i64, i64)]| {
            let mut input = joiner(days, before, 0, rules);
            (input.basic, input.housing, input.other) = (900_000, 0, 0);
            let earlier = then.iter().map(|&(days, basic)| {
                let pay = EmployeeMonth {
                    basic,
                    ..input.clone()
                };
                EarlierPay::of(&pay, days)
            });
            let earlier = earlier.collect();
            input.set_earlier_pay(earlier);
            calculate(&input).gross
        };
        let every = [
            THIRTY,
            THIRTY_BY_THE_DAY,
            CALENDAR,
            CALENDAR_BY_THE_DAY,
            BEFORE_JOINING,
        ];
        for rules in every {
            // A whole month, raised on the 31st: 30 days of 6 000 and one of 9 000 = 6 096.77.
            assert_eq!(month(31, 0, rules, &[(30, 600_000)]), 609_677, "{rules:?}");
            // Two raises, on the 11th and the 21st: 10 x 6 000, 10 x 7 500 and 11 x 9 000 of 31 = 7 548.39.
            let two = month(31, 0, rules, &[(10, 600_000), (10, 750_000)]);
            assert!((two - 754_839).abs() <= 1, "{rules:?} {two}");
        }
        // Joined on the 2nd, raised on the last day: 29 days of 6 000 and one of 9 000, which is 6 100.00 a month.
        // 30 of 30 days: 6 100.00. By the calendar, and where 29 of 30 gave less: x 30 / 31 = 5 903.23.
        let late = |rules| month(31, 1, rules, &[(29, 600_000)]);
        assert_eq!(late(THIRTY_BY_THE_DAY), 610_000);
        for rules in [THIRTY, CALENDAR, CALENDAR_BY_THE_DAY, BEFORE_JOINING] {
            assert!((late(rules) - 590_323).abs() <= 1, "{rules:?}");
        }
        // Joined on the 16th of February, raised on the 21st: 5 of 13 days at 6 000, 8 at 9 000 = 7 846.15 a month.
        // By the calendar x 13 / 28 = 3 642.86; 15 of 30 days = 3 923.08.
        let february = |rules| month(28, 15, rules, &[(5, 600_000)]);
        assert!((february(THIRTY) - 364_286).abs() <= 1);
        assert!((february(THIRTY_BY_THE_DAY) - 364_286).abs() <= 1);
        assert!((february(BEFORE_JOINING) - 392_308).abs() <= 1);
    }

    /// Everybody who joins, leaves or does both, in every month: no proration pays less than the days of the calendar (ADR-0018)
    /// or more than the month.
    #[test]
    fn no_part_month_is_paid_less_than_its_days_of_the_calendar() {
        let by_parts = [
            DayBasis::Days30,
            DayBasis::CalendarDays,
            DayBasis::Days24,
            DayBasis::Days26,
        ]
        .into_iter()
        .flat_map(|day_basis| {
            [None, Some(24), Some(26), Some(30)].map(|days| DayRules {
                day_basis,
                proration: Proration::ByParts,
                worked_days: WorkedDays::from_db(days),
                ..THIRTY
            })
        });
        for rules in [
            THIRTY,
            THIRTY_BY_THE_DAY,
            CALENDAR_BY_THE_DAY,
            BEFORE_JOINING,
        ]
        .into_iter()
        .chain(by_parts)
        {
            for days in 28..=31 {
                for before in 0..days {
                    for employed in 1..=(days - before) {
                        let (paid, whole) = paid_share(rules, days, before, employed);
                        let at = format!("{rules:?} {before} {employed} of {days}");
                        assert!(paid * days >= employed * whole, "{at}");
                        assert!(paid <= whole, "{at}");
                    }
                }
            }
        }
    }

    /// BASIC alone, `basic` of a month of `days` days, joined after `before` days.
    fn by_parts(
        days: i64,
        before: i64,
        basic: i64,
        day_basis: DayBasis,
        worked: WorkedDays,
    ) -> EmployeeMonth {
        let rules = DayRules {
            day_basis,
            proration: Proration::ByParts,
            worked_days: worked,
            ..THIRTY
        };
        EmployeeMonth {
            basic,
            housing: 0,
            other: 0,
            recurring: Vec::new(),
            ..joiner(days, before, 0, rules)
        }
    }

    /// q1134-4, worked out by hand: 9 300.00, then 12 400.00 from the 16th of a month of 31 days or the 15th of one of 28. A month he was
    /// there for whole is its days of the calendar at each pay, whatever a part month is counted by.
    #[test]
    fn a_raise_in_a_month_by_parts_pays_each_day_its_own_pay() {
        let (calendar, thirty) = (WorkedDays::CALENDAR, WorkedDays::fixed(30));
        let (d30, by_month) = (DayBasis::Days30, DayBasis::CalendarDays);
        let pays = |days: i64, before: i64, then: i64, day_basis, worked| {
            let mut month = by_parts(days, before, 1_240_000, day_basis, worked);
            let old = EmployeeMonth {
                basic: 930_000,
                ..month.clone()
            };
            month.set_earlier_pay(vec![EarlierPay::of(&old, then)]);
            calculate(&month).gross
        };
        for (day_basis, worked) in [
            (d30, calendar),
            (d30, thirty),
            (by_month, calendar),
            (by_month, thirty),
        ] {
            // 15 / 31 of 9 300 and 16 / 31 of 12 400; the halves of February.
            assert_eq!(pays(31, 0, 15, day_basis, worked), 1_090_000);
            assert_eq!(pays(28, 0, 14, day_basis, worked), 1_085_000);
        }
        // Joined on the 2nd: 14 and 16 of 31 days; by 30 his 30 days are the whole month, 14 / 30 and 16 / 30.
        assert_eq!(pays(31, 1, 14, by_month, calendar), 1_060_000);
        assert_eq!(pays(31, 1, 14, d30, calendar), 1_095_333);
    }

    /// q1134-1: paid 16 days of 30 for 14 days of February, or 3 for one, he keeps nothing of it without a day worked; with one day
    /// worked each day takes its own wage. No other month moves.
    #[test]
    fn no_day_worked_in_a_part_month_by_parts_leaves_nothing() {
        let (d30, thirty) = (DayBasis::Days30, WorkedDays::fixed(30));
        let result = |before: i64, change: &dyn Fn(&mut EmployeeMonth)| {
            let mut month = by_parts(28, before, 930_000, d30, thirty);
            change(&mut month);
            calculate(&month)
        };
        let absent = |before, days| result(before, &|month| month.absent_days = days);
        let all = absent(14, 14);
        assert_eq!((all.gross, all.deductions, all.net), (496_000, 496_000, 0));
        let one_worked = absent(14, 13);
        assert_eq!((one_worked.deductions, one_worked.net), (403_000, 93_000));
        let last_day = absent(27, 1);
        assert_eq!((last_day.gross, last_day.deductions), (93_000, 93_000));
        // Ten days of leave and four of absence: the rest goes on the larger line, by hand or not.
        for by_hand in [false, true] {
            let both = result(14, &|month| {
                month.unpaid_leave_days = 10;
                if by_hand {
                    month.days_deducted = 4;
                } else {
                    month.absent_days = 4;
                }
            });
            let other = if by_hand { WORK_DAYS_DEDUCTED } else { ABSENCE };
            assert_eq!(amount_of(&both, UNPAID_LEAVE), 372_000);
            assert_eq!(amount_of(&both, other), 124_000);
            assert_eq!(both.net, 0);
        }
        // Inside a deduction that is held to the salary too, and never above it.
        let held = result(14, &|month| {
            month.absent_days = 14;
            month.within_the_salary = true;
        });
        assert_eq!((held.net, held.not_taken), (0, 0));
        // By the days of the calendar, and a whole February by parts: what they were.
        let plain = |before: i64, proration| {
            let mut month = by_parts(28, before, 930_000, d30, WorkedDays::CALENDAR);
            month.rules.proration = proration;
            month.absent_days = 28 - before;
            calculate(&month).net
        };
        assert_eq!(plain(14, Proration::CalendarDays), 465_000 - 434_000);
        assert_eq!(plain(0, Proration::ByParts), 930_000 - 868_000);
    }

    /// T-0251 S1: the minute wage follows the day basis; the GOSI wage of a part month does not. Overtime in 31 days keeps 1 / 30.
    #[test]
    fn minutes_follow_the_day_basis_and_gosi_does_not() {
        let with = |rules: DayRules| {
            let mut input = month_of(31, 16, rules);
            input.late_rule = LateRule {
                by_minute: true,
                allowance_minutes: 0,
            };
            input.late_minutes = 60;
            input.overtime_minutes = 120;
            input.gosi = Some(GosiTerms {
                employee_rate_bp: 975,
                employer_rate_bp: 1_175,
                min_wage: 150_000,
                max_wage: 4_500_000,
                commission: 0,
            });
            calculate(&input)
        };
        let built_in = with(THIRTY);
        // 1 300 000 × 6 / (30 × 48 × 60) × 60 = 5 416.67
        assert_eq!(amount_of(&built_in, "LATE"), 5_417);
        let calendar = with(CALENDAR);
        // 1 300 000 × 6 / (31 × 48 × 60) × 60 = 5 241.94
        assert_eq!(amount_of(&calendar, "LATE"), 5_242);
        let by_the_day = with(THIRTY_BY_THE_DAY);
        for other in [&calendar, &by_the_day] {
            for code in ["OVERTIME", "GOSI_EMPLOYEE", "GOSI_EMPLOYER"] {
                assert_eq!(amount_of(other, code), amount_of(&built_in, code), "{code}");
            }
            let overtime = other.lines.iter().find_map(|l| l.overtime.as_ref());
            assert_eq!(overtime.map(|basis| basis.month_days), Some(30));
        }
        // (10 000 + 2 500) × 16 / 31 = 6 451.61; × 9.75 % = 629.03
        assert_eq!(amount_of(&built_in, "GOSI_EMPLOYEE"), 62_903);
    }

    // ---- T-0278 S7: the days before joining ----

    /// A month of `days` days, joined after `before` of them and left `after` days before its end.
    fn joiner(days: i64, before: i64, after: i64, rules: DayRules) -> EmployeeMonth {
        EmployeeMonth {
            days_before_joining: before,
            ..month_of(days, days - before - after, rules)
        }
    }

    fn own_lines(rules: DayRules) -> DayRules {
        DayRules {
            joiner_difference: JoinerDifference::OwnLines,
            ..rules
        }
    }

    const BEFORE_JOINING: DayRules = DayRules {
        day_basis: DayBasis::Days30,
        proration: Proration::DaysBeforeJoining,
        joiner_difference: JoinerDifference::InPay,
        paid_leave_difference: PaidLeaveDifference::InPay,
        salary_change_in_month: SalaryChangeInMonth::WholeMonth,
        worked_days: WorkedDays::CALENDAR,
    };

    /// What `calculate` paid of a fixed component before this change (main at 340303dff), written out again: the pay of the
    /// two proration values must not move by a halala, but for what the calendar share raises (T-0286).
    fn paid_before_the_change(input: &EmployeeMonth, amount: i64) -> i64 {
        let days = match input.rules.proration {
            Proration::CalendarDays => i128::from(input.days_in_period),
            Proration::DayBasis => i128::from(input.day_price().chosen()),
            Proration::DaysBeforeJoining | Proration::ByParts => unreachable!("new"),
        };
        let employed = i128::from(input.employed_days.max(0));
        if input.employed_days >= input.days_in_period || employed >= days {
            amount
        } else {
            let by_calendar = mul_div(
                i128::from(amount),
                employed,
                i128::from(input.days_in_period),
            );
            mul_div(i128::from(amount), employed, days).max(by_calendar)
        }
    }

    /// splitmix64: small, seeded, the same everywhere.
    struct Dice(u64);

    impl Dice {
        fn below(&mut self, n: i64) -> i64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            i64::try_from((z ^ (z >> 31)) % n.unsigned_abs()).unwrap()
        }
    }

    /// Generated months, old against new: with today's proration values nothing that is paid, deducted or measured moves,
    /// and with own lines only the lines do.
    #[test]
    fn generated_months_pay_to_the_halala_what_they_paid_before() {
        let mut dice = Dice(7);
        let mut with_difference = 0;
        for round in 0..20_000 {
            let days = 28 + dice.below(4);
            let before = if dice.below(4) == 0 {
                0
            } else {
                dice.below(days)
            };
            let after = if dice.below(2) == 0 {
                0
            } else {
                dice.below(days - before)
            };
            let base = [
                THIRTY,
                THIRTY_BY_THE_DAY,
                CALENDAR,
                CALENDAR_BY_THE_DAY,
                BEFORE_JOINING,
            ][usize::try_from(dice.below(5)).unwrap()];
            let mut input = joiner(days, before, after, base);
            input.basic = dice.below(3_000_000);
            input.housing = dice.below(2) * dice.below(900_000);
            input.other = dice.below(2) * dice.below(90_000);
            input.recurring = vec![
                ("TRANSPORT".to_owned(), dice.below(70_000)),
                ("PAY_X".to_owned(), dice.below(3)),
            ];
            input.absent_days = dice.below(3);
            input.late_minutes = dice.below(90);
            input.late_rule.by_minute = true;
            input.overtime_minutes = dice.below(300);
            input.deductions = vec![("ADVANCE".to_owned(), dice.below(100_000))];
            input.gosi = Some(GosiTerms {
                employee_rate_bp: 975,
                employer_rate_bp: 1_175,
                min_wage: 150_000,
                max_wage: 4_500_000,
                commission: 0,
            });
            let in_pay = calculate(&input);
            let components = [
                ("BASIC", input.basic),
                ("HOUSING", input.housing),
                ("OTHER", input.other),
                ("TRANSPORT", input.recurring[0].1),
                ("PAY_X", input.recurring[1].1),
            ];
            if base != BEFORE_JOINING {
                for (code, amount) in components {
                    let before = paid_before_the_change(&input, amount);
                    assert_eq!(amount_of(&in_pay, code), before, "{round} {code}");
                }
            }
            input.rules = own_lines(base);
            let own = calculate(&input);
            // Everything that is paid or measured.
            assert_eq!(
                (own.net, own.gross, own.deductions, own.employer),
                (in_pay.net, in_pay.gross, in_pay.deductions, in_pay.employer),
                "{round} {input:?}"
            );
            assert_eq!(own.warnings, in_pay.warnings);
            assert_eq!(wage_due(&own), wage_due(&in_pay));
            assert_eq!(deduction_budget(&own), deduction_budget(&in_pay));
            assert_eq!(of_the_wage(&own), of_the_wage(&in_pay));
            // Every line that is no fixed pay is the same line.
            let fixed = |l: &&PayLine| components.iter().any(|(code, _)| *code == l.component());
            let others = |result: &Calculated| -> Vec<PayLine> {
                let lines = result.lines.iter().filter(|l| !fixed(l));
                lines.cloned().collect()
            };
            assert_eq!(others(&own), others(&in_pay));
            for (code, amount) in components {
                let of: Vec<_> = own.lines.iter().filter(|l| l.component() == code).collect();
                let paid: i64 = of.iter().map(|l| l.amount).sum();
                assert_eq!(paid, amount_of(&in_pay, code), "{round} {code}");
                assert!((0..=amount).contains(&paid));
                for line in of.iter().filter(|l| l.code != code) {
                    with_difference += 1;
                    assert!(before > 0 && line.amount < 0, "{round} {line:?}");
                    assert_eq!(line.kind, LineKind::Earning);
                    assert_eq!(line.code == JOINER_DIFFERENCE_BASIC, code == "BASIC");
                    if after == 0 {
                        // Stays to the end: the full month's pay is shown.
                        assert_eq!(amount_of(&own, code), amount);
                    }
                }
            }
        }
        assert!(with_difference > 10_000);
    }

    /// T-0280 S7, generated months: with annual leave on lines of its own nothing that is paid, deducted or measured moves, and
    /// the lines of each component add up to what it paid before, each of them at or above zero.
    #[test]
    fn generated_months_with_annual_leave_pay_the_same_to_the_halala() {
        let mut dice = Dice(11);
        let mut with_leave = 0;
        for round in 0..20_000 {
            let days = 28 + dice.below(4);
            let before = dice.below(2) * dice.below(days);
            let after = dice.below(2) * dice.below(days - before);
            let base = [
                THIRTY,
                THIRTY_BY_THE_DAY,
                CALENDAR,
                CALENDAR_BY_THE_DAY,
                BEFORE_JOINING,
            ][usize::try_from(dice.below(5)).unwrap()];
            let base = if dice.below(2) == 0 {
                base
            } else {
                own_lines(base)
            };
            let mut input = joiner(days, before, after, base);
            input.basic = dice.below(3_000_000);
            input.housing = dice.below(2) * dice.below(900_000);
            input.other = dice.below(2) * dice.below(90_000);
            input.recurring = vec![("PAY_X".to_owned(), dice.below(3))];
            input.absent_days = dice.below(3);
            input.overtime_minutes = dice.below(300);
            input.deductions = vec![("ADVANCE".to_owned(), dice.below(100_000))];
            let employed = input.employed_days;
            input.paid_leave_x100 = dice.below(2 * employed + 1) * 50;
            let in_pay = calculate(&input);
            input.rules.paid_leave_difference = PaidLeaveDifference::OwnLines;
            let own = calculate(&input);
            assert_eq!(
                (own.net, own.gross, own.deductions, own.employer),
                (in_pay.net, in_pay.gross, in_pay.deductions, in_pay.employer),
                "{round} {input:?}"
            );
            assert_eq!(own.warnings, in_pay.warnings);
            assert_eq!(wage_due(&own), wage_due(&in_pay));
            assert_eq!(deduction_budget(&own), deduction_budget(&in_pay));
            let all_leave = input.paid_leave_x100 == employed * DAY_X100;
            for code in ["BASIC", "HOUSING", "OTHER", "PAY_X"] {
                let of = |result: &Calculated| -> Vec<PayLine> {
                    let lines = result.lines.iter().filter(|l| l.component() == code);
                    lines.cloned().collect()
                };
                let (own, in_pay) = (of(&own), of(&in_pay));
                let sum = |lines: &[PayLine]| lines.iter().map(|l| l.amount).sum::<i64>();
                assert_eq!(sum(&own), sum(&in_pay), "{round} {code}");
                let days = |lines: &[PayLine]| -> i64 {
                    let counted = lines.iter().filter(|l| !is_joiner_difference(&l.code));
                    counted.filter_map(days_x100_of).sum()
                };
                assert_eq!(days(&own), days(&in_pay), "{round} {code}");
                let leave = own.iter().find(|l| is_paid_leave(&l.code));
                assert_eq!(own.len(), in_pay.len() + usize::from(leave.is_some()));
                if let Some(leave) = leave {
                    with_leave += 1;
                    assert!(leave.amount > 0 && own[0].amount >= 0, "{round} {own:?}");
                    assert_eq!(leave.code == PAID_LEAVE_BASIC, code == "BASIC");
                    if all_leave {
                        assert_eq!(leave.amount, sum(&in_pay), "{round} {code}");
                    }
                }
            }
        }
        assert!(with_leave > 10_000);
    }

    /// Ten days of annual leave in a month of 31 days, half a day, a whole month, and a formula, which keeps its one line.
    #[test]
    fn annual_leave_stands_beside_each_component() {
        let lines = |result: &Calculated| -> Vec<(String, String, i64, Option<i64>)> {
            let of = result.lines.iter();
            of.map(|l| {
                (
                    l.code.clone(),
                    l.component().to_owned(),
                    l.amount,
                    days_x100_of(l),
                )
            })
            .collect()
        };
        let is = |code: &str, of: &str, amount: i64, days: i64| {
            (code.to_owned(), of.to_owned(), amount, Some(days))
        };
        let mut input = month_of(31, 31, THIRTY);
        input.rules.paid_leave_difference = PaidLeaveDifference::OwnLines;
        assert_eq!(calculate(&input), calculate(&month_of(31, 31, THIRTY)));
        input.paid_leave_x100 = 1_000;
        // 1 000 000 x 10 / 30, as ten absent days would cost; the rest stays.
        assert_eq!(
            lines(&calculate(&input)),
            [
                is("BASIC", "BASIC", 666_667, 2_100),
                is("HOUSING", "HOUSING", 166_667, 2_100),
                is("OTHER", "OTHER", 33_333, 2_100),
                is(PAID_LEAVE_BASIC, "BASIC", 333_333, 1_000),
                is(PAID_LEAVE_ALLOWANCE, "HOUSING", 83_333, 1_000),
                is(PAID_LEAVE_ALLOWANCE, "OTHER", 16_667, 1_000),
            ]
        );
        input.paid_leave_x100 = 50;
        let half = calculate(&input);
        let line = line_of(&half, PAID_LEAVE_BASIC);
        assert_eq!(
            (line.amount, line.quantity, line.quantity_x100),
            (16_667, Some(0), Some(50))
        );
        let line = line_of(&half, "BASIC");
        assert_eq!((line.quantity, line.quantity_x100), (Some(30), Some(3_050)));
        // The whole month, also one of 28 days.
        for days in [28, 31] {
            let mut input = month_of(days, days, THIRTY);
            input.rules.paid_leave_difference = PaidLeaveDifference::OwnLines;
            input.paid_leave_x100 = days * DAY_X100;
            let result = calculate(&input);
            assert_eq!(amount_of(&result, "BASIC"), 0);
            assert_eq!(amount_of(&result, PAID_LEAVE_BASIC), 1_000_000);
        }
    }

    /// A raise and a cut on the 16th of a month of 31 days, and a joiner whose pay goes up after he joined.
    #[test]
    fn the_days_before_a_salary_change_keep_their_pay() {
        let then = |month: &EmployeeMonth, days: i64, basic: i64| {
            EarlierPay::of(
                &EmployeeMonth {
                    basic,
                    ..month.clone()
                },
                days,
            )
        };
        for (before, difference) in [(690_000, -150_000), (1_310_000, 150_000)] {
            let mut input = month_of(31, 31, DayRules::default());
            let whole = calculate(&input);
            let earlier = vec![then(&input, 15, before)];
            input.set_earlier_pay(earlier);
            let result = calculate(&input);
            let line = line_of(&result, SALARY_CHANGE_BASIC);
            assert_eq!(
                (line.amount, line.quantity, line.component()),
                (difference, Some(15), "BASIC")
            );
            assert_eq!(result.gross, whole.gross + difference);
            assert_eq!(result.employer, whole.employer);
            // A day taken off costs what a day of the lower pay is paid.
            let wage = input.monthly_wage();
            assert_eq!(input.wage_of_days(), wage.min(wage - 1_000_000 + before));
        }

        // He joined on the 11th, and his pay changed on the 21st: ten of thirty-one days at the old pay.
        let mut input = month_of(31, 21, DayRules::default());
        input.days_before_joining = 10;
        let paid = amount_of(&calculate(&input), "BASIC");
        let earlier = vec![then(&input, 10, 690_000)];
        input.set_earlier_pay(earlier);
        let result = calculate(&input);
        assert_eq!(amount_of(&result, "BASIC"), paid);
        assert_eq!(amount_of(&result, SALARY_CHANGE_BASIC), -100_000);
    }

    /// A month of `days` days whose pay, (basic, other), changed after the `first` ones.
    fn changed_month(
        days: i64,
        before: (i64, i64),
        after: (i64, i64),
        first: i64,
    ) -> EmployeeMonth {
        let mut month = EmployeeMonth {
            basic: after.0,
            housing: 0,
            other: after.1,
            ..month_of(days, days, DayRules::default())
        };
        let then = EmployeeMonth {
            basic: before.0,
            other: before.1,
            ..month.clone()
        };
        month.set_earlier_pay(vec![EarlierPay::of(&then, first)]);
        month
    }

    /// 6 000.00 a month and 9 000.00 from the 16th, or the other way round: a day of absence costs 200.00, not the 250.00 of
    /// the average. The dearer days come last.
    #[test]
    fn days_taken_off_are_taken_from_the_lower_pay_first() {
        let raise = changed_month(30, (600_000, 0), (900_000, 0), 15);
        let cut = changed_month(30, (900_000, 0), (600_000, 0), 15);
        for month in [&raise, &cut] {
            let absent = |days: i64| {
                let mut input = month.clone();
                input.absent_days = days;
                amount_of(&calculate(&input), "ABSENCE")
            };
            assert_eq!(absent(1), 20_000);
            assert_eq!(absent(15), 300_000);
            assert_eq!(absent(16), 330_000);
            assert_eq!(absent(30), 750_000);

            // Absence and unpaid leave share the days: ten and ten are fifteen of the lower pay and five of the higher.
            let mut input = month.clone();
            (input.absent_days, input.unpaid_leave_days) = (10, 10);
            let result = calculate(&input);
            let taken = amount_of(&result, "ABSENCE") + amount_of(&result, "UNPAID_LEAVE");
            assert_eq!(taken, 15 * 20_000 + 5 * 30_000);

            let mut input = month.clone();
            input.minutes.early_leave = 60;
            input.sick_reduced = vec![SickReduction {
                days: 2,
                deducted_bp: 2_500,
            }];
            let result = calculate(&input);
            // 6 000.00 / 30 / 8, and a quarter of two days at 200.00.
            assert_eq!(amount_of(&result, EARLY_LEAVE), 2_500);
            assert_eq!(amount_of(&result, SICK_LEAVE_REDUCED), 10_000);
        }
    }

    /// Nobody worked a day. A thirtieth of the wage a day is the most the law allows, so 28 days leave the rest that they leave
    /// without a change; 30 and 31 days leave nothing, and never less than nothing.
    #[test]
    fn a_month_without_a_paid_day_takes_all_but_never_more() {
        for (days, before, after, left) in [
            (28, 600_000, 900_000, 50_000),
            (30, 600_000, 900_000, 0),
            (31, 620_000, 930_000, 0),
            (31, 930_000, 620_000, 0),
        ] {
            let first = if days == 31 { 15 } else { days / 2 };
            let mut input = changed_month(days, (before, 0), (after, 0), first);
            input.absent_days = 9;
            input.unpaid_leave_days = 7;
            input.not_worked_days = 2;
            input.sick_reduced = vec![SickReduction {
                days: days - 18,
                deducted_bp: WHOLE_DAY_BP,
            }];
            let result = calculate(&input);
            assert_eq!(result.net, left, "{days} days, {before} then {after}");
            assert!(result.warnings.is_empty());
        }
    }

    /// 10 000.00 with an allowance of 3 000.00 that ends on the 15th, ten hours of overtime: they can be from the days with the
    /// allowance, and then 75.00 an hour is the least. By hand the same, and the steps show the wages that were used.
    #[test]
    fn overtime_is_never_below_the_law_of_an_earlier_day() {
        let month = changed_month(30, (1_000_000, 300_000), (1_000_000, 0), 15);
        let mut input = month.clone();
        input.overtime_minutes = 600;
        let result = calculate(&input);
        let line = line_of(&result, OVERTIME);
        assert_eq!(line.amount, 75_000);
        let basis = line.overtime.as_ref().unwrap();
        assert_eq!((basis.monthly_wage, basis.hour_amount), (1_300_000, 7_500));
        assert_eq!(month.overtime_by_hand(600).unwrap().amount, 75_000);
        // A cut of the basic wage; after a raise the new wage gives the most.
        for (before, after) in [(1_200_000, 600_000), (600_000, 1_200_000)] {
            let mut input = changed_month(31, (before, 0), (after, 0), 15);
            input.overtime_minutes = 60;
            assert_eq!(amount_of(&calculate(&input), OVERTIME), 7_500);
        }
        // By the amount of the hour, not by the wage: the higher basic wage wins over a full wage that is a little lower.
        let mut input = changed_month(30, (1_000_000, 0), (500_000, 510_000), 15);
        input.overtime_minutes = 60;
        let result = calculate(&input);
        let basis = line_of(&result, OVERTIME).overtime.as_ref().unwrap();
        assert_eq!(
            (basis.monthly_wage, basis.monthly_basic),
            (1_000_000, 1_000_000)
        );
    }

    /// A policy of 12 hours over a real day of 6, and a change of pay: the law is counted from the better days and the real day,
    /// 9 000.00 / 30 / 6 and half of it; an hour late costs the lower pay and the longer day, 6 000.00 / 30 / 12 (T-0285).
    #[test]
    fn an_hour_policy_in_a_changed_month_keeps_to_the_law() {
        for (before, after) in [(600_000, 900_000), (900_000, 600_000)] {
            let mut input = changed_month(30, (before, 0), (after, 0), 15);
            (input.weekly_hours, input.work_days_per_week) = (36, 6);
            input.policy_hours = Some(12);
            input.overtime_minutes = 60;
            input.minutes.early_leave = 60;
            let result = calculate(&input);
            let line = line_of(&result, OVERTIME);
            assert_eq!(line.amount, 7_500);
            let basis = line.overtime.as_ref().unwrap();
            assert_eq!(
                (basis.monthly_wage, basis.hour_amount, basis.raised_to),
                (900_000, 5_625, Some(7_500))
            );
            assert_eq!(amount_of(&result, EARLY_LEAVE), 1_667);
        }
    }

    /// After a raise and after a cut, days added by hand are paid at the higher pay.
    #[test]
    fn days_added_by_hand_are_paid_at_the_highest_pay() {
        for (before, after) in [(600_000, 900_000), (900_000, 600_000)] {
            let mut input = changed_month(30, (before, 0), (after, 0), 15);
            input.days_added = 2;
            assert_eq!(amount_of(&calculate(&input), WORK_DAYS_ADDED), 60_000);
        }
    }

    /// The pay changes on the last day: thirty days stay at the old pay, one is at the new.
    #[test]
    fn a_change_on_the_last_day_moves_one_day() {
        let mut input = changed_month(31, (620_000, 0), (930_000, 0), 30);
        assert_eq!(calculate(&input).gross, 620_000 + 10_000);
        input.absent_days = 1;
        assert_eq!(amount_of(&calculate(&input), "ABSENCE"), 20_667);
    }

    /// An allowance by formula and an absence priced from a base: each stretch has its own, and the day takes the lower one.
    #[test]
    fn a_formula_follows_the_pay_of_each_stretch() {
        use crate::formula::Sentence;
        use crate::item_rules::LineFormula;
        let rule = || LineFormula {
            sentence: Sentence {
                ar: String::new(),
                en: String::new(),
            },
            values: Vec::new(),
            raised_to: None,
            lowered_to: None,
        };
        // Transport is a tenth of the basic wage; absence is priced from the basic wage alone.
        let priced = |basic: i64, of_days: i64| {
            let mut month = EmployeeMonth {
                basic,
                housing: 0,
                other: 0,
                recurring: vec![("TRANSPORT".to_owned(), basic / 10)],
                ..month_of(30, 30, DayRules::default())
            };
            month.by_formula.insert(
                "TRANSPORT".to_owned(),
                ByFormula::Pays {
                    now: basic / 10,
                    full: basic / 10,
                    rule: rule(),
                },
            );
            month.bases.insert(
                ABSENCE.to_owned(),
                ItemBase {
                    monthly: Exact::from_halalas(of_days),
                    rule: rule(),
                    problem: None,
                    own: None,
                    fixed: None,
                },
            );
            month
        };
        let at = |basic: i64| priced(basic, basic);
        let mut input = at(900_000);
        input.set_earlier_pay(vec![EarlierPay::of(&at(600_000), 10)]);
        input.absent_days = 1;
        let result = calculate(&input);
        let line = line_of(&result, SALARY_CHANGE_ALLOWANCE);
        assert_eq!((line.amount, line.component()), (-10_000, "TRANSPORT"));
        assert_eq!(amount_of(&result, SALARY_CHANGE_BASIC), -100_000);
        assert_eq!(amount_of(&result, ABSENCE), 20_000);
        assert_eq!(steps_end_at(&result), None, "nothing was lowered");

        // A month of 31 days without a paid one: the cap takes the line down, and the printed steps end there too (q1056-8).
        let whole = |basic: i64| EmployeeMonth {
            days_in_period: 31,
            employed_days: 31,
            absent_days: 31,
            ..priced(basic, basic + basic / 10)
        };
        let mut input = whole(900_000);
        input.set_earlier_pay(vec![EarlierPay::of(&whole(900_000), 10)]);
        let result = calculate(&input);
        let amount = amount_of(&result, ABSENCE);
        assert_eq!(result.net, 0);
        assert_eq!(steps_end_at(&result), Some(amount));
    }

    fn before(monthly_wage: i64) -> DaysBefore {
        let day = |day| CivilDate::from_ymd(2027, 2, day).unwrap();
        DaysBefore {
            pay: PayBefore {
                from: day(26),
                to: day(28),
                monthly_wage,
                days_wage: monthly_wage,
                monthly_basic: monthly_wage,
                bases: BTreeMap::new(),
            },
            absent_x100: 0,
            unpaid_leave_x100: 0,
            same_day_halves: 0,
            not_worked_days: 0,
            sick_reduced: Vec::new(),
            late_minutes: 0,
            minutes: AttendanceMinutes::default(),
            overtime_minutes: 0,
        }
    }

    /// 10 000 until February, 13 000 from March; the month counts three days of February (q1082-3).
    #[test]
    fn each_day_costs_the_pay_of_its_own_month() {
        let march = EmployeeMonth {
            basic: 1_300_000,
            housing: 0,
            other: 0,
            within_the_salary: true,
            ..month_of(31, 31, DayRules::default())
        };
        let absent = |now: i64, then: i64| {
            let mut month = march.clone();
            month.absent_days = now + then;
            month.days_before = vec![DaysBefore {
                absent_x100: then * DAY_X100,
                ..before(1_000_000)
            }];
            calculate(&month)
        };
        assert_eq!(amount_of(&absent(0, 1), ABSENCE), 33_333);
        assert_eq!(amount_of(&absent(1, 0), ABSENCE), 43_333);
        let both = absent(1, 1);
        let line = line_of(&both, ABSENCE);
        assert_eq!((line.amount, line.quantity), (76_666, Some(2)));

        // A day corrected since is never taken from more days than are left.
        let mut month = march.clone();
        month.absent_days = 1;
        month.days_before = vec![DaysBefore {
            absent_x100: 2 * DAY_X100,
            ..before(1_000_000)
        }];
        assert_eq!(amount_of(&calculate(&month), ABSENCE), 33_333);

        // The free minutes go to the days in their order: 20 of the 30 to February, 10 to the 40 minutes of March.
        let mut month = march.clone();
        month.late_minutes = 60;
        month.late_rule = LateRule {
            by_minute: true,
            allowance_minutes: 30,
        };
        let same_pay = calculate(&month);
        month.days_before = vec![DaysBefore {
            late_minutes: 20,
            ..before(1_000_000)
        }];
        let result = calculate(&month);
        assert_eq!(line_of(&result, "LATE"), line_of(&same_pay, "LATE"));

        // Overtime of a day is never below the law of its day, as in a month whose pay changed.
        let mut month = march.clone();
        month.overtime_minutes = 60;
        let now = amount_of(&calculate(&month), OVERTIME);
        month.days_before = vec![DaysBefore {
            overtime_minutes: 60,
            ..before(2_600_000)
        }];
        assert_eq!(amount_of(&calculate(&month), OVERTIME), 2 * now);
    }

    /// Where the printed steps of the absence end when they give more than the line.
    fn steps_end_at(result: &Calculated) -> Option<i64> {
        let rule = line_of(result, ABSENCE).formula.as_ref();
        rule.unwrap().lowered_to
    }

    /// An allowance that ended has only the line of its days; two changes are one line.
    #[test]
    fn an_allowance_that_ended_is_paid_for_its_days() {
        let mut input = month_of(30, 30, DayRules::default());
        let stretch = |days: i64, amount: i64| {
            let mut month = input.clone();
            month.recurring.push(("FUEL".to_owned(), amount));
            EarlierPay::of(&month, days)
        };
        let earlier = vec![stretch(10, 30_000), stretch(5, 60_000)];
        input.set_earlier_pay(earlier);
        let result = calculate(&input);
        let line = line_of(&result, SALARY_CHANGE_ALLOWANCE);
        assert_eq!(
            (line.amount, line.quantity, line.component()),
            (20_000, Some(15), "FUEL")
        );
        assert!(!result.lines.iter().any(|l| l.code == "FUEL"));
    }

    /// The payslip of a joiner on the 16th of a month of 31 days.
    #[test]
    fn a_joiner_sees_the_full_month_and_the_days_before_as_lines() {
        let mut input = joiner(31, 15, 0, own_lines(THIRTY));
        input.recurring = vec![("TRANSPORT".to_owned(), 60_000)];
        let result = calculate(&input);
        let lines: Vec<_> = result
            .lines
            .iter()
            .map(|l| (l.code.as_str(), l.component(), l.amount, l.quantity))
            .collect();
        assert_eq!(
            lines,
            [
                ("BASIC", "BASIC", 1_000_000, Some(31)),
                ("HOUSING", "HOUSING", 250_000, Some(31)),
                ("OTHER", "OTHER", 50_000, Some(31)),
                ("TRANSPORT", "TRANSPORT", 60_000, Some(31)),
                // 1 000 000 less 1 000 000 x 16 / 31 = 516 129
                (JOINER_DIFFERENCE_BASIC, "BASIC", -483_871, Some(15)),
                (JOINER_DIFFERENCE_ALLOWANCE, "HOUSING", -120_968, Some(15)),
                (JOINER_DIFFERENCE_ALLOWANCE, "OTHER", -24_194, Some(15)),
                (JOINER_DIFFERENCE_ALLOWANCE, "TRANSPORT", -29_032, Some(15)),
            ]
        );
        assert_eq!(result.gross, 516_129 + 129_032 + 25_806 + 30_968);
        // The third value: in the same month 15 of 30 days are less than 16 of 31, so he is paid and shown as by the calendar.
        input.rules = own_lines(BEFORE_JOINING);
        assert_eq!(calculate(&input), result);
        assert_eq!(input.days_of_thirty(), None);
        // In February, 15 of 30 days for 15 days before joining.
        input = EmployeeMonth {
            recurring: input.recurring,
            ..joiner(28, 15, 0, own_lines(BEFORE_JOINING))
        };
        let result = calculate(&input);
        assert_eq!(result.lines[0].quantity, Some(30));
        assert_eq!(amount_of(&result, JOINER_DIFFERENCE_BASIC), -500_000);
        assert_eq!(result.gross, 680_000);
        // Nobody else sees such a line: a full month, a leaver.
        for (before, after) in [(0, 0), (0, 10)] {
            let result = calculate(&joiner(31, before, after, own_lines(THIRTY)));
            assert!(!result.lines.iter().any(|l| is_joiner_difference(&l.code)));
            assert_eq!(
                result,
                calculate(&joiner(31, before, after, THIRTY)),
                "{after}"
            );
        }
        // Joined on the 8th and left on the 17th: shown as if he had been there from the 1st to the 17th.
        let both = calculate(&joiner(31, 7, 14, own_lines(THIRTY)));
        assert_eq!(amount_of(&both, "BASIC"), 548_387);
        assert_eq!(amount_of(&both, JOINER_DIFFERENCE_BASIC), 322_581 - 548_387);
        // Without these lines the payslip is stored as before.
        let stored = serde_json::to_value(&calculate(&month()).lines).unwrap();
        assert!(stored[0].get("of_code").is_none());
    }

    /// What somebody who joins on the 1st, 2nd, 16th and last day is paid of 30 000.00, under each value: never less than by the
    /// calendar.
    #[test]
    fn the_worked_example_of_the_three_values() {
        // (days, joined on, by the calendar, DAY_BASIS with 30, DAYS_BEFORE_JOINING, its paid days)
        for (days, on, calendar, by_the_day, before_joining, paid_days) in [
            (28, 1, 3_000_000, 3_000_000, 3_000_000, 28),
            (28, 2, 2_892_857, 2_892_857, 2_900_000, 29),
            (28, 16, 1_392_857, 1_392_857, 1_500_000, 15),
            (28, 28, 107_143, 107_143, 300_000, 3),
            (30, 1, 3_000_000, 3_000_000, 3_000_000, 30),
            (30, 2, 2_900_000, 2_900_000, 2_900_000, 29),
            (30, 16, 1_500_000, 1_500_000, 1_500_000, 15),
            (30, 30, 100_000, 100_000, 100_000, 1),
            (31, 1, 3_000_000, 3_000_000, 3_000_000, 31),
            (31, 2, 2_903_226, 3_000_000, 2_903_226, 30),
            (31, 16, 1_548_387, 1_600_000, 1_548_387, 16),
            (31, 31, 96_774, 100_000, 100_000, 1),
        ] {
            for rules in [THIRTY, THIRTY_BY_THE_DAY, BEFORE_JOINING] {
                let mut input = joiner(days, on - 1, 0, rules);
                input.basic = 3_000_000;
                let result = calculate(&input);
                let expected = match rules.proration {
                    Proration::CalendarDays => calendar,
                    Proration::DayBasis => by_the_day,
                    Proration::DaysBeforeJoining => before_joining,
                    Proration::ByParts => unreachable!("T-0287"),
                };
                assert_eq!(
                    amount_of(&result, "BASIC"),
                    expected,
                    "{rules:?} {on} of {days}"
                );
                if rules == BEFORE_JOINING {
                    assert_eq!(result.lines[0].quantity, Some(paid_days));
                }
            }
        }
    }

    /// T-0287, acceptance, worked out by hand on a wage of 9 300.00. A day is 310.00 by 30, 300.00 by the calendar of 31 days. Joined on
    /// the 2nd, the 16th and the last day; then left on the 1st, the 15th and the last but one.
    #[test]
    fn a_part_month_by_parts_pays_the_counted_days_and_never_below_the_calendar() {
        let rules = |day_basis, worked_days| DayRules {
            day_basis,
            proration: Proration::ByParts,
            worked_days,
            ..THIRTY
        };
        let paid = |rules, days: i64, before: i64, employed: i64| {
            let mut input = month_of(days, employed, rules);
            input.days_before_joining = before;
            input.basic = 930_000;
            amount_of(&calculate(&input), "BASIC")
        };
        let (calendar, thirty) = (WorkedDays::CALENDAR, WorkedDays::fixed(30));
        let (of_24, of_26) = (WorkedDays::fixed(24), WorkedDays::fixed(26));
        let (d30, by_month) = (DayBasis::Days30, DayBasis::CalendarDays);
        for (rules, days, joined, left) in [
            // 30 days at 310 are the whole wage; 16 at 310; 1 at 310. Left: 1, 15 and 30 at 310.
            (
                rules(d30, calendar),
                31,
                [930_000, 496_000, 31_000],
                [31_000, 465_000, 930_000],
            ),
            // 30 less 1 and 15 days: 29 at 310 is 8 990.00 and 15 at 310 is 4 650.00, both below the calendar (9 000.00, 4 800.00).
            (
                rules(d30, thirty),
                31,
                [900_000, 480_000, 31_000],
                [31_000, 465_000, 930_000],
            ),
            // At 300 a day: 30 - 1 = 29 days are less than his 30, so the calendar.
            (
                rules(by_month, thirty),
                31,
                [900_000, 480_000, 30_000],
                [30_000, 450_000, 900_000],
            ),
            (
                rules(by_month, calendar),
                31,
                [900_000, 480_000, 30_000],
                [30_000, 450_000, 900_000],
            ),
            // At most 26 days at 310: 8 060.00 is below the calendar.
            (
                rules(d30, of_26),
                31,
                [900_000, 496_000, 31_000],
                [31_000, 465_000, 900_000],
            ),
            (
                rules(d30, of_24),
                31,
                [900_000, 496_000, 31_000],
                [31_000, 465_000, 900_000],
            ),
            // 30 days: every way is the same but the limit of 24, and the calendar raises that.
            (
                rules(d30, calendar),
                30,
                [899_000, 465_000, 31_000],
                [31_000, 465_000, 899_000],
            ),
            (
                rules(d30, thirty),
                30,
                [899_000, 465_000, 31_000],
                [31_000, 465_000, 899_000],
            ),
            (
                rules(d30, of_24),
                30,
                [899_000, 465_000, 31_000],
                [31_000, 465_000, 899_000],
            ),
            // 28 days: 29 and 15 days at 310, and 30 - 27 = 3 days; the leaver of the 1st, the 15th and the 27th by 28.
            (
                rules(d30, thirty),
                28,
                [899_000, 465_000, 93_000],
                [33_214, 498_214, 896_786],
            ),
            (
                rules(d30, calendar),
                28,
                [896_786, 431_786, 33_214],
                [33_214, 498_214, 896_786],
            ),
        ] {
            let of_joiner =
                [1, 15, days - 1].map(|before| paid(rules, days, before, days - before));
            let of_leaver = [1, 15, days - 1].map(|employed| paid(rules, days, 0, employed));
            assert_eq!(
                (of_joiner, of_leaver),
                (joined, left),
                "{rules:?} of {days}"
            );
            assert_eq!(
                paid(rules, days, 0, days),
                930_000,
                "a full month, {rules:?}"
            );
        }
    }

    /// The rule of 30 days in every month, for everybody who joins, leaves or does both.
    #[test]
    fn the_rule_of_thirty_days_keeps_its_limits() {
        for days in 28..=31 {
            for before in 0..days {
                for employed in 1..=(days - before) {
                    let rule = days_of_thirty(before, employed, days);
                    let at = format!("{before} before, {employed} of {days}: {rule:?}");
                    assert_eq!(
                        rule.paid + rule.before_joining + rule.after_leaving,
                        30,
                        "{at}"
                    );
                    assert!((1..=30).contains(&rule.paid), "{at}");
                    assert!(rule.before_joining >= 0 && rule.after_leaving >= 0, "{at}");
                    if before == 0 && employed < days {
                        // A leaver, as DAY_BASIS with 30 days.
                        assert_eq!(rule.paid, employed.min(30), "{at}");
                    }
                    if before > 0 && before + employed == days {
                        assert_eq!(rule.paid, (30 - before).max(1), "{at}");
                        assert_eq!(rule.after_leaving, 0, "{at}");
                    }
                    // A day more in the company never pays less.
                    if before + employed < days {
                        let more = days_of_thirty(before, employed + 1, days);
                        assert!(more.paid >= rule.paid, "{at}");
                    }
                }
            }
        }
        assert_eq!(days_of_thirty(0, 0, 31).paid, 0);
        assert_eq!(
            Proration::from_db(Proration::DaysBeforeJoining.as_db()),
            Some(Proration::DaysBeforeJoining)
        );
        for value in [JoinerDifference::InPay, JoinerDifference::OwnLines] {
            assert_eq!(JoinerDifference::from_db(value.as_db()), Some(value));
        }
        assert_eq!(JoinerDifference::from_db("MERGED"), None);
    }
}
