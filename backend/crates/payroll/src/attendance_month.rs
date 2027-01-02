//! Where a run takes attendance from, and what it found there (card T-0149 part 3, spec ux/15 §9).
//!
//! The company chooses (`payroll.attendance_source`): the CONFIRMED sheet of the month (default), the
//! attendance as it is at the calculation (LIVE), or nothing (NONE).
//! - An open sheet is read as it stands: calculating is a trial, every payslip says so, and the run cannot
//!   be sent ([`gate`]). LIVE is how a company turns that rule off.
//! - Every payslip keeps its source, the versions of the sheets it used and the wages it priced with
//!   ([`PayslipAttendance`]). So a run that was sent or approved is checked the way it was calculated,
//!   whatever the company chose since, also one from before this part ([`Reading::Before`]).
//! - A day is counted once. The answers HR gave on the sheet count: an excused absence and waived minutes
//!   take nothing, accepted overtime is paid. Hours of an approved short absence are never deducted, from
//!   no source.
//! - A leave that came or went after the confirmation counts as it stood on the sheet; what changed is a
//!   difference ([`crate::attendance_difference`]). Otherwise one day would be taken twice.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use attendance::compute::{AttendanceTotals, DayStatus};
use attendance::report::JudgedDay;
use attendance::sheet::{PayDays, PayMonth, PaySheet, SheetDayValue, SheetKey, SheetOf};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, Timestamp};
use leave::law::PayTier;
use people::directory::EmployeeFacts;
use ring::digest;
use serde::{Deserialize, Serialize};
use tenancy::settings::{
    CompanySettings, OvertimeDayRule, SheetAttendanceSource, SheetDeductionRule, SheetPolicy,
};
use uuid::Uuid;

use crate::attendance_difference::{self, DueDifferences, PaidDifference, WaitingDifference};
use crate::calc::{
    AttendanceMinutes, DAY_X100, DEDUCTED_DAYS_MAY_REPEAT, EmployeeMonth, KeptPay, LateRule,
    PayBefore, SICK_LEAVE_REDUCED, WORK_DAYS_ADDED, WageStretch, day_minutes,
};
use crate::item_base::{ItemBase, LATE, UNPAID_LEAVE};
use crate::item_switches::Switches;
use crate::payslips::{CarriedLine, CarryReason, Payslip, payslips_of};
use crate::runs::{PayrollRun, RunStatus};
use crate::unconfirmed::Unconfirmed;
use crate::windows::{PayslipWindow, PeopleWindows, Span};
use crate::{Payroll, conflict, field_error, query_failed};

/// Warning: a sheet of the month is open, so these numbers are a trial. Also the 409 of sending.
pub const ATTENDANCE_NOT_CONFIRMED: &str = "ATTENDANCE_NOT_CONFIRMED";
/// 409 of sending and locking: the sheet changed after the calculation.
pub const ATTENDANCE_CHANGED: &str = "ATTENDANCE_CHANGED";
/// Warning: the last locked run of the legal entity took attendance from another place.
pub const ATTENDANCE_SOURCE_CHANGED: &str = "ATTENDANCE_SOURCE_CHANGED";
/// Warning: the sheet does not count this person, so attendance changed nothing.
pub const ATTENDANCE_LEFT_OUT: &str = "ATTENDANCE_LEFT_OUT";
/// Warning: overtime entered by hand beside overtime accepted on the sheet. Both are paid.
pub const OVERTIME_TWICE: &str = "OVERTIME_TWICE";
/// Warning: days added by hand beside a difference that pays a day back.
pub const ADDED_DAYS_MAY_REPEAT: &str = "ADDED_DAYS_MAY_REPEAT";

/// Warnings about pay that may be given twice: the run is sent only when HR says that it is right.
const MAY_PAY_TWICE: [&str; 2] = [OVERTIME_TWICE, ADDED_DAYS_MAY_REPEAT];

// --- what a payslip keeps -------------------------------------------------------------------------

/// Where the attendance of a payslip came from and what of it counted (T-0149).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayslipAttendance {
    pub source: SheetAttendanceSource,
    /// The sheets that hold his days of the month: one, or two when he moved between legal entities. Empty
    /// unless the source is CONFIRMED_SHEET.
    pub sheets: Vec<PayslipSheet>,
    /// The days that were counted, when they are not those of the month (T-0288); not sent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<PayslipWindow>,
    /// The sheet does not count him (HR left him out, or he was recorded after the confirmation):
    /// attendance changed nothing here.
    pub left_out: bool,
    /// What was counted on his days exempt from attendance deductions (T-0284): it costs nothing and is in none of the other
    /// numbers. Not sent when there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exempt: Option<ExemptAttendance>,
    /// Absences HR excused: paid, not in `absent_days`.
    pub excused_days: i64,
    /// Minutes an approved short absence covers: not in the late, early-leave and short minutes.
    pub excused_minutes: i64,
    /// Overtime accepted on the sheet, paid in the line OVERTIME together with `overtime_minutes` of the facts
    /// (entered by hand).
    pub overtime_minutes: i64,
    /// Overtime attendance found that this payslip does not pay: waiting on an open sheet, or with the source
    /// LIVE all of it (there it is entered by hand).
    pub overtime_waiting_minutes: i64,
    /// What was counted and changed no pay because the company chose nothing for it: the reasons of the
    /// warning ATTENDANCE_NOT_PRICED.
    pub not_priced: Vec<UnpricedAttendance>,
    /// The wages attendance was priced with. A later difference of this month uses them again. Not sent
    /// without a contract.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rates: Option<AttendanceRates>,
    /// Differences of earlier months this payslip settles.
    pub differences: Vec<PaidDifference>,
    /// Differences against him that this payslip does not take, and why (T-0229). Not sent when there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waiting: Vec<WaitingDifference>,
}

/// What attendance found on the days on which a person is exempt from attendance deductions (T-0284): the amount of each is 0.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ExemptAttendance {
    /// The days on which something was found.
    pub days: i64,
    /// Absence in hundredths of a day.
    pub absent_x100: i64,
    pub late_minutes: i64,
    pub early_leave_minutes: i64,
    pub short_minutes: i64,
    pub missing_punch_days: i64,
}

impl ExemptAttendance {
    fn add(&mut self, absent_x100: i64, [late, early, short]: DayMinutes, missing_punch: bool) {
        let found = absent_x100 + late + early + short > 0 || missing_punch;
        self.days += i64::from(found);
        self.absent_x100 += absent_x100;
        self.late_minutes += late;
        self.early_leave_minutes += early;
        self.short_minutes += short;
        self.missing_punch_days += i64::from(missing_punch);
    }

    fn found(self) -> Option<Self> {
        (self.days > 0).then_some(self)
    }
}

/// A sheet a payslip was calculated from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayslipSheet {
    pub legal_entity_id: Uuid,
    /// Set on the sheet of a pay group that counts other days than the month (T-0288); not sent for the one of the legal entity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pay_group_id: Option<Uuid>,
    /// The confirmed version; null = the sheet was open.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub version_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub version_no: Option<i32>,
}

/// The wages of a full month and the length of the day, as the calculation used them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AttendanceRates {
    /// Halalas.
    pub monthly_wage: i64,
    /// Halalas: the monthly wage a day or a minute taken off this month is priced from, when it is not `monthly_wage`: in a month worked in
    /// part in which the formula of an allowance pays less for a day than in a full month (T-0280), and in a month whose pay
    /// changed inside it, where the days taken off are laid on the days of the lower pay first and this is their average.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days_wage: Option<i64>,
    /// Halalas.
    pub monthly_basic: i64,
    pub weekly_hours: i64,
    pub work_days_per_week: i64,
    /// Hours of a day of his hour policy (T-0285): a later difference and a correction of the month price with them. Not sent when
    /// he had none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy_hours: Option<i64>,
    pub overtime_day: OvertimeDayRule,
    /// The part of the hourly basic wage paid on top for overtime, from his overtime policy (T-0237); 5000 = 50 %,
    /// also for payslips calculated before policies existed.
    #[serde(default = "legal_overtime_premium")]
    pub overtime_premium_bp: i32,
    /// What a day or an hour of an item is priced from when it is not `days_wage` or `monthly_wage`, by the code of its line:
    /// ABSENCE, UNPAID_LEAVE, SICK_LEAVE_REDUCED, LATE, EARLY_LEAVE, SHORT_HOURS, MISSING_PUNCH (T-0280). Not sent when there is none.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub bases: BTreeMap<String, ItemBase>,
    /// ABSENCE, LATE, EARLY_LEAVE, SHORT_HOURS or MISSING_PUNCH → taken or not, where payroll states it over the policy of the attendance sheet
    /// (T-0280). Of a sheet that kept what his pay group stated, that. Not sent when it states nothing.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub switches: BTreeMap<String, bool>,
    /// The days of the month with the pay in force on them, in their order, when the run paid a change of pay from its day (T-0280
    /// S7). A day that changes later is taken from the lower pay first, as the month itself did. Not sent without one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stretches: Vec<WageStretch>,
    /// Where `fixed_pay` is sent: days without pay that the attendance sheet does not count, taken off by hand or sick without pay. They took
    /// the lower pay first too, so a day that changes later is priced beside them. Not sent when there are none.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub days_beside: i64,
    /// The days of the month before that this month counted and that had another pay, with that pay (T-0288): such a day is taken
    /// off, and priced when it changes later, by it. Not sent when there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub before_month: Vec<PayBefore>,
    /// Halalas: what the fixed components of the month paid, the most its days without pay took together (q1094-1). So days that are given
    /// back later give back what they took. Sent when the run had that limit: with `stretches`, or with a day basis or a part month that somebody chose; a payslip from before this field has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed_pay: Option<i64>,
    /// So many days without pay take all of `fixed_pay`: the days he worked in a month he was there for in part, where the run paid it
    /// by parts (q1134-1). Not sent for any other month.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub all_taken_at: Option<i64>,
    /// The overtime of his attendance sheet was paid by hand (T-0280): a later change of it is too. Not sent when it was not.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub overtime_by_hand: bool,
}

/// What the days and hours of a closed month are priced from at the pay that a later raise, or a correction from the data of
/// today, gave it (T-0280 S7): kept with the correction of its payslip (migration 0155). Everything else of [`AttendanceRates`] stays as the payslip has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RaisedRates {
    pub monthly_wage: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days_wage: Option<i64>,
    pub monthly_basic: i64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub bases: BTreeMap<String, ItemBase>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stretches: Vec<WageStretch>,
    /// As in [`AttendanceRates`]: a raise that splits the month lays these days on the lower pay, which its payslip did not.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub days_beside: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub before_month: Vec<PayBefore>,
    /// As in [`AttendanceRates`]: what the fixed components of the month pay now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed_pay: Option<i64>,
    /// As in [`AttendanceRates`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub all_taken_at: Option<i64>,
    /// The differences of this month that salaries had settled before the raise. The correction pays what they are worth more
    /// now, so a run that prices them again keeps the pay from before it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub settled: Vec<Uuid>,
}

impl RaisedRates {
    /// `month` with the days its payslip counted.
    pub(crate) fn of(month: &EmployeeMonth) -> Self {
        RaisedRates {
            monthly_wage: month.monthly_wage(),
            days_wage: month.kept_days_wage(),
            monthly_basic: month.basic,
            bases: month.bases.clone(),
            stretches: month.wage_stretches(),
            days_beside: month.unpaid_beside_the_sheet(),
            before_month: month.pay_before(),
            fixed_pay: month.kept_fixed_pay(),
            all_taken_at: month.days_that_take_all(),
            settled: Vec::new(),
        }
    }

    /// What a day taken off is priced from.
    pub(crate) fn wage_of_days(&self) -> i64 {
        self.days_wage.unwrap_or(self.monthly_wage)
    }
}

impl AttendanceRates {
    /// For [`crate::calc::calculate_up_to`].
    pub(crate) fn kept_pay(&self) -> KeptPay {
        KeptPay {
            fixed: self.fixed_pay,
            all_at: self.all_taken_at,
        }
    }

    /// The days without pay of this month have a limit or a lower pay together, so what one of them costs depends on the others.
    pub(crate) fn days_count_together(&self) -> bool {
        self.fixed_pay.is_some() || !self.stretches.is_empty()
    }

    /// The same month at the pay of `raise`.
    pub(crate) fn at(self, raise: &RaisedRates) -> Self {
        AttendanceRates {
            monthly_wage: raise.monthly_wage,
            days_wage: raise.days_wage,
            monthly_basic: raise.monthly_basic,
            bases: raise.bases.clone(),
            stretches: raise.stretches.clone(),
            days_beside: raise.days_beside,
            before_month: raise.before_month.clone(),
            fixed_pay: raise.fixed_pay,
            all_taken_at: raise.all_taken_at,
            ..self
        }
    }

    /// A day or an hour costs the same with both. What a formula says in words is not compared: an allowance that got another name
    /// moves no price (q1077-12).
    pub(crate) fn prices_as(&self, other: &AttendanceRates) -> bool {
        let without_bases = |rates: &AttendanceRates| AttendanceRates {
            bases: BTreeMap::new(),
            ..rates.clone()
        };
        let same_base = |one: &ItemBase, other: &ItemBase| {
            (&one.monthly, &one.problem, &one.own) == (&other.monthly, &other.problem, &other.own)
        };
        self.bases.len() == other.bases.len()
            && self.bases.iter().all(|(code, base)| {
                let other = other.bases.get(code);
                other.is_some_and(|other| same_base(base, other))
            })
            && without_bases(self) == without_bases(other)
    }
}

fn is_zero(days: &i64) -> bool {
    *days == 0
}

fn legal_overtime_premium() -> i32 {
    crate::calc::LEGAL_OVERTIME_PREMIUM_BP
}

/// Something attendance counted that changed no pay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum UnpricedAttendance {
    EarlyLeave,
    ShortHours,
    MissingPunch,
    Overtime,
}

// --- reading --------------------------------------------------------------------------------------

/// How a calculation reads attendance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reading {
    /// As before T-0149 part 3: live, without short absences, differences and records. Only to check a run
    /// that was sent by that release.
    Before,
    From(SheetAttendanceSource),
}

/// How `run` is read: as `basis` keeps it, else as it chose.
pub(crate) async fn reading_of(
    tx: &mut TenantTx,
    run: &PayrollRun,
    basis: Basis,
) -> Result<Reading, AppError> {
    match basis.reading {
        Some(reading) => Ok(reading),
        None => Ok(Reading::From(source_of_run(tx, run).await?)),
    }
}

/// What a calculation that checks a stored one keeps from it.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Basis {
    /// Live attendance up to this day; None = up to yesterday.
    pub counted_to: Option<NaiveDate>,
    /// None = as the company chooses now.
    pub reading: Option<Reading>,
    /// When the run was sent for approval: a correction of an earlier payslip made after it belongs to the run
    /// after this one (T-0203). None = the run is open.
    pub sent_at: Option<Timestamp>,
    /// The run was sent by the release before T-0229: its differences were taken without a recorded consent,
    /// and it is locked as it was approved.
    pub before_limits: bool,
    /// The run was sent: its formulas are those it was calculated with (T-0280), not those in force now.
    pub keep_rules: bool,
    /// The day on which the last day to object to a custody charge must have passed (T-0154); None = today.
    pub objections_on: Option<NaiveDate>,
    /// Only this person's month is worked out, for his final settlement ([`crate::last_salary`], T-0290).
    pub leaver: Option<Leaver>,
}

/// Whose final settlement pays the month.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Leaver {
    pub employee: Uuid,
    /// His last working day, or the last day of the month when that is earlier.
    pub last_day: NaiveDate,
    /// It is the month of his last working day. Only that one counts attendance past its cut-off day: what is after the cut-off of an earlier
    /// month is counted by the next one, as in runs.
    pub is_last: bool,
    /// The attendance sheet of the settlement is confirmed for the days of today: an open monthly sheet counts as it stands, with the
    /// overtime the reviewer saw. Else nothing of an open sheet counts.
    pub reviewed: bool,
    /// The days of the attendance sheet of the settlement when it was dismissed: nothing of them counts, wherever attendance comes from.
    pub left_out: DaySet,
}

/// Some days within 128 days of each other: more than the two months the attendance sheet of a settlement can have.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct DaySet {
    first: NaiveDate,
    bits: u128,
}

impl DaySet {
    /// None: the days are too far apart.
    pub(crate) fn of(days: &[NaiveDate]) -> Option<Self> {
        let Some(first) = days.iter().min().copied() else {
            return Some(DaySet::default());
        };
        let mut bits = 0;
        for day in days {
            bits |= Self::bit(first, *day)?;
        }
        Some(DaySet { first, bits })
    }

    fn bit(first: NaiveDate, day: NaiveDate) -> Option<u128> {
        let place = u32::try_from((day - first).num_days()).ok()?;
        1u128.checked_shl(place)
    }

    pub(crate) fn has(self, day: NaiveDate) -> bool {
        Self::bit(self.first, day).is_some_and(|bit| self.bits & bit != 0)
    }

    /// Is one of them in `first..=last`?
    pub(crate) fn touches(self, (first, last): Span) -> bool {
        first
            .iter_days()
            .take_while(|day| *day <= last)
            .any(|day| self.has(day))
    }
}

impl Basis {
    /// A run that is not open any more is read as it was calculated.
    pub(crate) fn of(run: &PayrollRun, stored: &[Payslip], counted_to: Option<NaiveDate>) -> Self {
        let sent = stored.first().filter(|_| !run.status.is_open());
        Basis {
            counted_to,
            sent_at: run.reviewed_at.filter(|_| !run.status.is_open()),
            before_limits: sent.is_some_and(|p| p.facts.deduction_limit.is_none()),
            keep_rules: !run.status.is_open(),
            objections_on: None,
            leaver: None,
            reading: sent.map(|payslip| match &payslip.facts.attendance {
                Some(attendance) => Reading::From(attendance.source),
                None => Reading::Before,
            }),
        }
    }
}

/// The late, early-leave and short minutes of one day that are deducted.
pub(crate) type DayMinutes = [i64; 3];

/// A day of a confirmed sheet, as the leave of the day is compared with it.
#[derive(Debug, Clone)]
struct ConfirmedDay {
    date: NaiveDate,
    status: DayStatus,
    leave: Option<String>,
    confirmed_at: DateTime<Utc>,
}

/// Attendance of one person in the month of a run.
#[derive(Debug, Clone, Default)]
pub(crate) struct Attended {
    /// Whole days: `absent_x100` rounded down.
    pub absent_days: i64,
    /// The absence in hundredths of a day (T-0253 S2): 100 a day, 50 for the other half of a half-day leave.
    pub absent_x100: i64,
    /// Days on which he was absent for the other half of an UNPAID half-day leave: payroll caps such a day at its
    /// wage (`calc::DaysX100::same_day_halves`). Read live only; a confirmed sheet stores no half (part B).
    pub unpaid_half_absent_days: i64,
    pub late_minutes: i64,
    pub early_leave_minutes: i64,
    pub short_minutes: i64,
    pub missing_punch_days: i64,
    /// Those of them that somebody settled as not worked and that are deducted (T-0280).
    pub not_worked_days: i64,
    pub overtime_minutes: i64,
    pub late_rule: LateRule,
    deducted: Vec<DayMinutes>,
    waiting: i64,
    excused_days: i64,
    excused_minutes: i64,
    left_out: bool,
    exempt: ExemptAttendance,
    not_priced: Vec<UnpricedAttendance>,
    sheets: Vec<PayslipSheet>,
    confirmed: Vec<ConfirmedDay>,
    /// What is stated over the policy of his sheets; None: as for the whole run.
    switches: Option<Switches>,
    /// A sheet of his is not confirmed and the run pays him without it (T-0288 S2d).
    unconfirmed: bool,
    /// The same, or it was confirmed after his run was sent.
    paid_without: bool,
}

/// The minutes of all days, those of one day together counted up to the length of his day: the minutes
/// of a day never cost more than its wage (spec ux/15 §8). Late ones first, then early leave.
pub(crate) fn within_the_day(
    days: &[DayMinutes],
    weekly_hours: i64,
    work_days_per_week: i64,
) -> (i64, AttendanceMinutes) {
    let day = day_minutes(weekly_hours, work_days_per_week);
    let mut sum = [0i64; 3];
    for minutes in days {
        let mut left = day;
        for (total, wanted) in sum.iter_mut().zip(minutes) {
            let taken = (*wanted).clamp(0, left);
            *total += taken;
            left -= taken;
        }
    }
    let [late, early_leave, short] = sum;
    (late, AttendanceMinutes { early_leave, short })
}

/// The minutes of `day` that `policy` deducts and nobody waived. None of a day that is taken whole
/// or is exempt (T-0284).
pub(crate) fn deducted_minutes(policy: &SheetPolicy, day: &SheetDayValue) -> DayMinutes {
    let free = day.minutes_waived || day.deduction_exempt || day.takes_the_day(policy);
    let counted = |rule: SheetDeductionRule, minutes: i64| {
        if rule == SheetDeductionRule::MinuteRate && !free {
            minutes
        } else {
            0
        }
    };
    [
        counted(policy.late_deduction, day.late_minutes),
        counted(policy.early_leave_deduction, day.early_leave_minutes),
        counted(policy.short_hours_deduction, day.short_minutes),
    ]
}

pub(crate) fn late_rule_of(policy: &SheetPolicy) -> LateRule {
    LateRule {
        by_minute: policy.late_deduction == SheetDeductionRule::MinuteRate,
        allowance_minutes: policy.late_allowance_minutes,
    }
}

impl Attended {
    /// (late minutes, early-leave and short minutes) to deduct, see [`within_the_day`].
    pub(crate) fn to_deduct(
        &self,
        weekly_hours: i64,
        work_days_per_week: i64,
    ) -> (i64, AttendanceMinutes) {
        within_the_day(&self.deducted, weekly_hours, work_days_per_week)
    }

    /// Counts the days of one sheet by `policy`: the sheet's with what is stated over it.
    fn add(&mut self, sheet: &PaySheet, part: &PayDays, policy: &SheetPolicy) {
        self.left_out |= part.left_out;
        let rule = late_rule_of(policy);
        // Two sheets of one month (he moved): the larger allowance counts once.
        self.late_rule.by_minute |= rule.by_minute;
        self.late_rule.allowance_minutes =
            self.late_rule.allowance_minutes.max(rule.allowance_minutes);
        let (mut early, mut short, mut missing) = (0, 0, 0);
        for (date, day) in &part.days {
            if day.deduction_exempt {
                let absent = day.status == DayStatus::Absent && !day.absence_excused;
                let minutes = if day.minutes_waived {
                    [0; 3]
                } else {
                    [day.late_minutes, day.early_leave_minutes, day.short_minutes]
                };
                let absent = if absent { DAY_X100 } else { 0 };
                self.exempt.add(absent, minutes, day.missing_punch);
            }
            if day.status == DayStatus::Absent {
                if day.absence_excused {
                    self.excused_days += 1;
                } else if !day.deduction_exempt {
                    // A sheet stores whole days only (the half is part B of T-0253).
                    self.absent_x100 += DAY_X100;
                    self.absent_days = self.absent_x100 / DAY_X100;
                }
            }
            if !day.minutes_waived && !day.deduction_exempt {
                self.late_minutes += day.late_minutes;
                early += day.early_leave_minutes;
                short += day.short_minutes;
            }
            missing += i64::from(day.missing_punch && !day.deduction_exempt);
            self.not_worked_days += i64::from(day.takes_the_day(policy));
            self.excused_minutes += day.excused_minutes;
            self.overtime_minutes += day.overtime_accepted_minutes;
            self.waiting += day.overtime_waiting_minutes;
            self.deducted.push(deducted_minutes(policy, day));
            if let Some(version) = &sheet.version {
                self.confirmed.push(ConfirmedDay {
                    date: *date,
                    status: day.status,
                    leave: day.leave_type_code.clone(),
                    confirmed_at: version.confirmed_at,
                });
            }
        }
        self.early_leave_minutes += early;
        self.short_minutes += short;
        self.missing_punch_days += missing;
        use UnpricedAttendance::{EarlyLeave, MissingPunch, ShortHours};
        for (rule, counted, what) in [
            (policy.early_leave_deduction, early, EarlyLeave),
            (policy.short_hours_deduction, short, ShortHours),
            (policy.missing_punch_deduction, missing, MissingPunch),
        ] {
            let unset = rule == SheetDeductionRule::Unset && counted > 0;
            if unset && !self.not_priced.contains(&what) {
                self.not_priced.push(what);
            }
        }
    }
}

/// What HR entered by hand for one person.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Entered {
    pub overtime_minutes: i64,
    pub days_added: i64,
    pub days_deducted: i64,
    /// The run pays the overtime of the attendance sheets by hand ([`crate::entry_ways::sheet_overtime_way`]).
    pub sheet_by_hand: bool,
}

/// Some days of each person.
pub(crate) type DaysOf = HashMap<Uuid, Span>;

/// The attendance of everybody in a run.
pub(crate) struct RunMonth {
    reading: Reading,
    /// The last day whose attendance counts; None = none did.
    pub computed_to: Option<NaiveDate>,
    /// The month is not over, or its last days are not judged.
    pub partial: bool,
    /// Nobody of the run punched in the month, so attendance changes no pay.
    pub unrecorded: bool,
    month_warnings: Vec<&'static str>,
    people: HashMap<Uuid, Attended>,
    /// The days of the n-th `before` of [`read`] alone; they are in `people` too (T-0288).
    before: Vec<HashMap<Uuid, Attended>>,
    /// What payroll states over the policy of the sheet and the company's settings (T-0280 S3d).
    switches: Switches,
    differences: DueDifferences,
    warnings: HashMap<Uuid, Vec<&'static str>>,
}

/// Reads the days of `run` for `people`, each for his own (`windows`, T-0288). `crew` = everybody it pays: whether anybody
/// punched is asked about them all, also when only one person is read (T-0203). A group that counts other days than the calendar month
/// reads its own confirmed sheet ([`sheet_of_run`]). `before`: days that are also counted alone.
pub(crate) async fn read(
    module: &Payroll,
    tx: &mut TenantTx,
    run: &PayrollRun,
    (people, crew, windows, before): (&[EmployeeFacts], &[Uuid], &PeopleWindows, &[DaysOf]),
    settings: &CompanySettings,
    (basis, reading, switches): (Basis, Reading, Switches),
) -> Result<RunMonth, AppError> {
    let (from, to) = run.attendance_window.days();
    let to = match basis.leaver {
        Some(leaver) if leaver.is_last => leaver.last_day,
        _ => to,
    };
    let ids: Vec<Uuid> = people.iter().map(|person| person.id).collect();
    attendance::ensure_setup(tx).await?;
    let today = module.today();
    let yesterday = today.pred_opt().unwrap_or(today);
    let mut month = RunMonth {
        reading,
        computed_to: None,
        partial: false,
        unrecorded: false,
        month_warnings: Vec::new(),
        people: HashMap::new(),
        before: vec![HashMap::new(); before.len()],
        switches,
        differences: DueDifferences::default(),
        warnings: HashMap::new(),
    };
    // T-0182: when nobody in the run punched all month, the default shift would count every work day as
    // absent. Nobody loses pay because attendance was never recorded: it is left out, with the warning
    // NO_ATTENDANCE_RECORDED (the cause can also be a file nobody imported). A CONFIRMED sheet is what HR
    // says about the month, so it counts as it is.
    match reading {
        Reading::Before | Reading::From(SheetAttendanceSource::Live) => {
            let last = to.min(basis.counted_to.unwrap_or(yesterday));
            month.partial = last < to;
            month.unrecorded =
                last >= from && !attendance::punches::any_punch(tx, crew, from, to).await?;
            if last >= from && !month.unrecorded {
                month.computed_to = Some(last);
                let as_before = reading == Reading::Before;
                let late = month.switches.of(LATE);
                let late_rule = LateRule {
                    by_minute: late.unwrap_or(settings.late_deduction_by_minute),
                    allowance_minutes: i64::from(settings.late_allowance_minutes),
                };
                let unpaid_types = leave::payroll::unpaid_type_codes(tx).await?;
                for ((from, _), ids) in windows.groups(ids.iter().copied()) {
                    let his = people.iter().filter(|person| ids.contains(&person.id));
                    let his: Vec<EmployeeFacts> = his.cloned().collect();
                    let days = (from, last);
                    let computed = attendance::report::compute_judged(
                        &module.attendance,
                        tx,
                        &his,
                        days.0,
                        days.1,
                    )
                    .await?;
                    let left_out = basis.leaver.map(|leaver| leaver.left_out);
                    let left_out = left_out.unwrap_or_default();
                    let count = |days: &[JudgedDay], only: Option<Span>| {
                        let (left, counted): (Vec<JudgedDay>, Vec<JudgedDay>) = days
                            .iter()
                            .cloned()
                            .partition(|one| left_out.has(one.day.date));
                        let mut found = live(&counted, only, late_rule, as_before, &unpaid_types);
                        // Nothing of these counts, and their overtime is said as not paid.
                        found.waiting +=
                            live(&left, only, late_rule, as_before, &unpaid_types).waiting;
                        found
                    };
                    for (employee, days) in &computed {
                        month.people.insert(*employee, count(days, None));
                        for (alone, of) in month.before.iter_mut().zip(before) {
                            if let Some(only) = of.get(employee) {
                                alone.insert(*employee, count(days, Some(*only)));
                            }
                        }
                    }
                }
            }
        }
        Reading::From(SheetAttendanceSource::None) => {}
        Reading::From(SheetAttendanceSource::ConfirmedSheet) => {
            let SheetKey { of, month: first } = sheet_of_run(run);
            let accepted = match basis.leaver {
                Some(leaver) => !leaver.reviewed,
                None => run.unconfirmed_accepted.is_some(),
            };
            let mut sheets =
                attendance::sheet::pay_month(&module.attendance, tx, of, first, people).await?;
            if basis.leaver.is_some_and(|leaver| leaver.reviewed) {
                accept_overtime(&mut sheets);
            }
            let own = sheets.sheets.iter().find(|sheet| sheet.sheet == of);
            let last = own.map_or(yesterday, |sheet| sheet.last);
            let own_version = own.and_then(|sheet| sheet.version);
            month.unrecorded = match own_version {
                // Left out on purpose: everybody has ATTENDANCE_LEFT_OUT instead.
                Some(version) => version.without_effect && !version.left_out,
                // Paid without attendance, punched or not: each payslip says so.
                None if accepted => false,
                None => last >= from && !attendance::punches::any_punch(tx, crew, from, to).await?,
            };
            // After an early closing day the rest of the month becomes differences of the next one.
            month.partial = own_version.is_none() && last < to && !accepted;
            let counted =
                !month.unrecorded && own_version.map_or(!accepted, |version| !version.left_out);
            month.computed_to = (last >= from && counted).then_some(last);
            if !accepted && sheets.sheets.iter().any(|sheet| sheet.version.is_none()) {
                month.month_warnings.push(ATTENDANCE_NOT_CONFIRMED);
            }
            let silent = month.unrecorded && own_version.is_none();
            let not_paid = match basis.leaver {
                Some(leaver) => leave_out(&mut sheets, leaver),
                None => HashMap::new(),
            };
            month.people = from_sheets(&sheets, (silent, accepted), &month.switches, None);
            for (employee, minutes) in not_paid {
                month.people.entry(employee).or_default().waiting += minutes;
            }
            month.before = before
                .iter()
                .map(|of| from_sheets(&sheets, (silent, accepted), &month.switches, Some(of)))
                .collect();
            if let Some(at) = run.locked_at.filter(|_| run.status == RunStatus::Locked) {
                let at = at.as_datetime();
                leave_as_locked(module, tx, &mut month.people, at, |id| Some(windows.of(id)))
                    .await?;
                for (people, of) in month.before.iter_mut().zip(before) {
                    leave_as_locked(module, tx, people, at, |id| of.get(&id).copied()).await?;
                }
            }
            if run.status == RunStatus::Locked || run.reopen_count > 0 {
                leave_before_differences(tx, run.id, &sheets, &mut month, (windows, before))
                    .await?;
            }
        }
    }
    // The settlement takes his differences of earlier months itself (0174).
    if let (Reading::From(source), None) = (reading, basis.leaver) {
        month.differences = attendance_difference::due(tx, run, &ids).await?;
        let before = source_before(tx, run).await?;
        if before.is_some_and(|before| before != source) {
            month.month_warnings.push(ATTENDANCE_SOURCE_CHANGED);
        }
    }
    Ok(month)
}

/// Where `run` takes attendance from: what its pay group had chosen when the run was opened, else what the company
/// chooses now (T-0280 S1).
pub(crate) async fn source_of_run(
    tx: &mut TenantTx,
    run: &PayrollRun,
) -> Result<SheetAttendanceSource, AppError> {
    match run.attendance_source {
        Some(source) => Ok(source),
        None => company_source(tx).await,
    }
}

/// Where the pay group `group` takes attendance from in the month starting `month`: as its run of that month was opened,
/// before there is one what the group chooses now; else the company's setting.
pub(crate) async fn source_of_month(
    tx: &mut TenantTx,
    group: Uuid,
    month: NaiveDate,
) -> Result<SheetAttendanceSource, AppError> {
    let chosen: Option<Option<String>> = sqlx::query_scalar(
        "SELECT CASE WHEN r.id IS NULL THEN g.attendance_source ELSE r.attendance_source END \
         FROM payroll_pay_groups g LEFT JOIN payroll_runs r \
           ON r.tenant_id = g.tenant_id AND r.pay_group_id = g.id AND r.period_start = $3 \
         WHERE g.tenant_id = $1 AND g.id = $2 LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(group)
    .bind(month)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read the attendance source of a pay group"))?;
    let chosen = crate::pay_group_settings::source_from(chosen.flatten().as_deref())
        .map_err(query_failed("decode the attendance source of a pay group"))?;
    match chosen {
        Some(source) => Ok(source),
        None => company_source(tx).await,
    }
}

/// What the company chose.
pub(crate) async fn company_source(tx: &mut TenantTx) -> Result<SheetAttendanceSource, AppError> {
    Ok(tenancy::settings::sheet_policy(tx).await?.attendance_source)
}

/// The overtime of the open sheets that waits for an answer counts as accepted: whoever confirmed the sheet of a settlement saw it.
fn accept_overtime(month: &mut PayMonth) {
    let open: HashSet<SheetOf> = month
        .sheets
        .iter()
        .filter(|sheet| sheet.version.is_none())
        .map(|sheet| sheet.sheet)
        .collect();
    let parts = month.people.values_mut().flatten();
    for part in parts.filter(|part| open.contains(&part.sheet)) {
        for (_, day) in &mut part.days {
            day.overtime_accepted_minutes += day.overtime_waiting_minutes;
            day.overtime_waiting_minutes = 0;
        }
    }
}

/// Takes the days the settlement of `leaver` leaves out off the sheets, also off a confirmed one: a monthly confirmation moves nothing while
/// the dismissal of the sheet of the settlement stands (q1200-4). Returns their overtime by person: it is said as not paid. The days after his
/// last one go too: a sheet that was confirmed while he still was employed has them, as absences.
fn leave_out(month: &mut PayMonth, leaver: Leaver) -> HashMap<Uuid, i64> {
    let mut overtime: HashMap<Uuid, i64> = HashMap::new();
    for (employee, parts) in &mut month.people {
        for part in parts {
            if leaver.is_last {
                part.days.retain(|(date, _)| *date <= leaver.last_day);
            }
            part.days.retain(|(date, day)| {
                let left = leaver.left_out.has(*date);
                if left {
                    *overtime.entry(*employee).or_default() +=
                        day.overtime_accepted_minutes + day.overtime_waiting_minutes;
                }
                !left
            });
        }
    }
    overtime
}

/// The days of one person as they are now; only those of `only`, when it is given.
fn live(
    days: &[JudgedDay],
    only: Option<Span>,
    late_rule: LateRule,
    before: bool,
    unpaid_types: &HashSet<String>,
) -> Attended {
    let mut totals = AttendanceTotals::default();
    let mut found = Attended {
        late_rule,
        ..Attended::default()
    };
    let wanted =
        |day: &&JudgedDay| only.is_none_or(|(first, last)| (first..=last).contains(&day.day.date));
    for judged in days.iter().filter(wanted) {
        let day = &judged.day;
        let result = if before { &day.result } else { day.settled() };
        found.excused_minutes += result.excused_minutes;
        // T-0253 S2: an absence beside a half-day leave is the other half of the day. The leave half is
        // the leave module's (paid, or 50 of its unpaid days), so one day never costs more than a day.
        let absent = attendance::half_leave::absent_x100(result, judged.half_leave.as_ref());
        if day.deduction_exempt {
            let minutes = [
                result.late_minutes,
                result.early_leave_minutes,
                result.short_minutes,
            ];
            found.exempt.add(absent, minutes, result.missing_punch);
            found.waiting += result.overtime_minutes + result.unapproved_overtime_minutes;
            continue;
        }
        totals.add(result);
        found.deducted.push([result.late_minutes, 0, 0]);
        found.absent_x100 += absent;
        let unpaid = |code: &String| unpaid_types.contains(code);
        if absent == attendance::half_leave::HALF_DAY_X100
            && day.leave_type_code.as_ref().is_some_and(unpaid)
        {
            found.unpaid_half_absent_days += 1;
        }
    }
    found.absent_days = found.absent_x100 / DAY_X100;
    found.late_minutes = totals.late_minutes;
    found.early_leave_minutes = totals.early_leave_minutes;
    found.short_minutes = totals.short_minutes;
    found.missing_punch_days = totals.missing_punch_days;
    // Overtime is entered by hand here, as always.
    found.waiting += totals.overtime_minutes + totals.unapproved_overtime_minutes;
    for (counted, what) in [
        (found.early_leave_minutes, UnpricedAttendance::EarlyLeave),
        (found.short_minutes, UnpricedAttendance::ShortHours),
        (found.missing_punch_days, UnpricedAttendance::MissingPunch),
    ] {
        if counted > 0 {
            found.not_priced.push(what);
        }
    }
    found
}

/// The days of the sheets. `silent` = an open sheet of a month without any punch: no day counts. `stated`: by payroll, now or
/// for a run that was sent; `accepted`: nothing of an open sheet counts (T-0288 S2d); a sheet that kept what his pay group stated counts by that. `only`: these people and days alone.
fn from_sheets(
    month: &PayMonth,
    (silent, accepted): (bool, bool),
    stated: &Switches,
    only: Option<&DaysOf>,
) -> HashMap<Uuid, Attended> {
    let before_0140 = stated.before_0140();
    let sheets: HashMap<SheetOf, &PaySheet> = month
        .sheets
        .iter()
        .map(|sheet| (sheet.sheet, sheet))
        .collect();
    month
        .people
        .iter()
        .filter(|(employee, _)| only.is_none_or(|of| of.contains_key(*employee)))
        .map(|(employee, parts)| {
            let mut found = Attended::default();
            let days = only.and_then(|of| of.get(employee));
            for part in parts {
                let mut part = part.clone();
                if let Some((first, last)) = days {
                    part.days.retain(|(day, _)| (first..=last).contains(&day));
                }
                let Some(sheet) = sheets.get(&part.sheet) else {
                    continue;
                };
                found.sheets.push(PayslipSheet {
                    legal_entity_id: part.sheet.entity,
                    pay_group_id: part.sheet.group,
                    version_id: sheet.version.map(|version| version.id),
                    version_no: sheet.version.map(|version| version.number),
                });
                found.paid_without |= part.paid_without;
                let own = match (&part.switches, sheet.version) {
                    (Some(kept), _) => stated.with_kept(kept),
                    (None, Some(_)) => before_0140.clone(),
                    (None, None) => stated.clone(),
                };
                if accepted && sheet.version.is_none() {
                    (found.unconfirmed, found.paid_without) = (true, true);
                    let overtime = part.days.iter().map(|(_, day)| {
                        day.overtime_accepted_minutes + day.overtime_waiting_minutes
                    });
                    found.waiting += overtime.sum::<i64>();
                } else if !silent {
                    found.add(sheet, &part, &own.over(sheet.policy));
                }
                // Differences read it for a sheet that kept none, so such a sheet says it.
                if found.switches.is_none() || part.switches.is_none() {
                    found.switches = Some(own);
                }
            }
            (*employee, found)
        })
        .collect()
}

/// Who was paid without his sheet (T-0288 S2d) has no confirmed day to compare the leave of today with. A month that was locked so counted
/// the leave of that time `at`: a later one is a difference of the sheet, and a correction of the payslip does not take it too. `span`: the
/// days the run counts of a person.
async fn leave_as_locked(
    module: &Payroll,
    tx: &mut TenantTx,
    people: &mut HashMap<Uuid, Attended>,
    at: DateTime<Utc>,
    span: impl Fn(Uuid) -> Option<Span>,
) -> Result<(), AppError> {
    let calendar = module.attendance.calendar.clone();
    for (employee, found) in people.iter_mut().filter(|(_, found)| found.paid_without) {
        let Some((first, last)) = span(*employee) else {
            continue;
        };
        let id = [*employee];
        let leaves = calendar.leave_in_force(tx, &id, (first, last), at).await?;
        let holidays = calendar.holidays_of(tx, &id, first, last).await?;
        for date in first.iter_days().take_while(|date| *date <= last) {
            let on = leaves
                .iter()
                .find(|leave| leave.start <= date && date <= leave.end);
            let status = match on {
                _ if holidays.on(*employee, date) => DayStatus::Holiday,
                Some(_) => DayStatus::OnLeave,
                None => DayStatus::Present,
            };
            found.confirmed.push(ConfirmedDay {
                date,
                status,
                leave: on.map(|leave| leave.leave_type_code.clone()),
                confirmed_at: at,
            });
        }
    }
    Ok(())
}

/// A day with a difference that the sheet has no confirmed value for counts, in a run that was locked once, the leave its difference is
/// measured against: a correction from the data of today or a run that was opened again takes nothing that a difference takes, that HR left
/// or that was settled outside payroll (T-0293, q1137-1).
async fn leave_before_differences(
    tx: &mut TenantTx,
    run: Uuid,
    sheets: &PayMonth,
    month: &mut RunMonth,
    (windows, before): (&PeopleWindows, &[DaysOf]),
) -> Result<(), AppError> {
    let ids: Vec<Uuid> = month.people.keys().copied().collect();
    let taken = crate::unconfirmed::leave_taken_in(tx, run, &ids).await?;
    for version in sheets.sheets.iter().filter_map(|sheet| sheet.version) {
        for day in attendance::sheet::answered_days(tx, version.id, &ids).await? {
            let (first, last) = windows.of(day.employee);
            let Some(found) = month.people.get_mut(&day.employee) else {
                continue;
            };
            let his = taken.get(&day.employee);
            // Of who was paid without his sheet, the lock says it for every day ([`leave_as_locked`]) until the run is opened again.
            let by_lock = found.paid_without && his.is_none_or(|taken| !taken.reopened);
            if by_lock || day.date < first || last < day.date {
                continue;
            }
            let leave = crate::unconfirmed::leave_before(tx, &day, his).await?;
            let just_before = day.opened_at - Duration::microseconds(1);
            let moment = his.and_then(|taken| taken.until(just_before, leave.as_deref()));
            let counted = ConfirmedDay {
                date: day.date,
                status: match leave {
                    Some(_) => DayStatus::OnLeave,
                    None => DayStatus::Present,
                },
                leave,
                confirmed_at: moment.unwrap_or(just_before),
            };
            let replace = |found: &mut Attended| {
                found.confirmed.retain(|one| one.date != counted.date);
                found.confirmed.push(counted.clone());
            };
            replace(found);
            for (people, of) in month.before.iter_mut().zip(before) {
                let days = of.get(&day.employee);
                let alone = days.is_some_and(|(from, to)| (from..=to).contains(&&day.date));
                if let Some(found) = people.get_mut(&day.employee).filter(|_| alone) {
                    replace(found);
                }
            }
        }
    }
    Ok(())
}

/// Where the last locked run of the pay group before `run` took attendance from; None = there is none.
async fn source_before(
    tx: &mut TenantTx,
    run: &PayrollRun,
) -> Result<Option<SheetAttendanceSource>, AppError> {
    let source: Option<Option<String>> = sqlx::query_scalar(
        "SELECT p.facts->'attendance'->>'source' FROM payroll_runs r \
         JOIN payroll_payslips p ON p.tenant_id = r.tenant_id AND p.run_id = r.id \
         WHERE r.tenant_id = $1 AND r.pay_group_id = $2 AND r.status = 'LOCKED' AND r.period_start < $3 \
         ORDER BY r.period_start DESC, p.employee_code LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run.pay_group_id)
    .bind(run.period_start.as_naive())
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read the attendance source of the last run"))?;
    Ok(source.map(|text| source_of(text.as_deref())))
}

/// A payslip without a record is from before part 3, which read live.
fn source_of(text: Option<&str>) -> SheetAttendanceSource {
    match text {
        Some("CONFIRMED_SHEET") => SheetAttendanceSource::ConfirmedSheet,
        Some("NONE") => SheetAttendanceSource::None,
        _ => SheetAttendanceSource::Live,
    }
}

impl RunMonth {
    /// Absent days are deducted.
    pub(crate) fn takes_absence(&self) -> bool {
        self.switches.absence()
    }

    /// As [`crate::item_switches::of_run`] gave them, for the run to keep.
    pub(crate) fn switches(&self) -> &Switches {
        &self.switches
    }

    /// The attendance of one person; empty when there is nothing about him.
    pub(crate) fn person(&self, employee: Uuid) -> Attended {
        self.people.get(&employee).cloned().unwrap_or_default()
    }

    /// The same of the `round`-th days that were read alone.
    pub(crate) fn person_before(&self, round: usize, employee: Uuid) -> Attended {
        let of = self.before.get(round).and_then(|of| of.get(&employee));
        of.cloned().unwrap_or_default()
    }

    /// (line code, amount) differences of earlier months take from the salary, before loans and penalties. The
    /// calculation takes out those that have to wait ([`crate::deduction_limit::hold_differences`]).
    pub(crate) fn taken(&self, employee: Uuid) -> Vec<(String, i64)> {
        self.differences.lines(employee, |amount| amount < 0)
    }

    /// (line code, amount) differences of earlier months pay. No wage of this month: to be added after the
    /// legal caps were read.
    pub(crate) fn given(&self, employee: Uuid) -> Vec<(String, i64)> {
        self.differences.lines(employee, |amount| amount > 0)
    }

    /// What the payslip keeps. Without a contract nothing is paid, so the differences of earlier months are
    /// shown as `carried` and stay owed.
    pub(crate) fn record(
        &mut self,
        employee: Uuid,
        month: Option<&EmployeeMonth>,
        entered: Entered,
        carried: &mut Vec<CarriedLine>,
    ) -> Option<PayslipAttendance> {
        let Reading::From(source) = self.reading else {
            return None;
        };
        let found = self.person(employee);
        // With the source LIVE overtime is entered by hand: whoever entered as much has seen it.
        let expected = if found.sheets.is_empty() {
            entered.overtime_minutes
        } else {
            0
        };
        let mut not_priced = found.not_priced;
        if found.waiting > expected {
            not_priced.push(UnpricedAttendance::Overtime);
        }
        let due = self.differences.of(employee);
        if month.is_some() {
            let effect = self.differences.effect(employee);
            let mut warnings = self.month_warnings.clone();
            for (found, code) in [
                (found.left_out, ATTENDANCE_LEFT_OUT),
                (found.unconfirmed, ATTENDANCE_NOT_CONFIRMED),
                (effect.not_paid, attendance_difference::NOT_PAID),
                (
                    (entered.overtime_minutes > 0
                        && (found.overtime_minutes > 0 || effect.overtime))
                        || effect.overtime_typed_then,
                    OVERTIME_TWICE,
                ),
                (
                    entered.days_added > 0 && effect.day_given,
                    ADDED_DAYS_MAY_REPEAT,
                ),
                (
                    (entered.days_deducted > 0 && effect.day_taken) || effect.day_typed_then,
                    DEDUCTED_DAYS_MAY_REPEAT,
                ),
            ] {
                if found {
                    warnings.push(code);
                }
            }
            self.warnings.insert(employee, warnings);
        } else {
            let unpaid = due.iter().filter(|difference| difference.amount != 0);
            carried.extend(unpaid.map(|difference| CarriedLine {
                code: attendance_difference::line_code(&difference.month),
                amount: difference.amount.abs(),
                reason: CarryReason::NoContract,
                until: None,
            }));
        }
        Some(PayslipAttendance {
            source,
            sheets: found.sheets,
            window: None,
            left_out: found.left_out,
            exempt: found.exempt.found(),
            excused_days: found.excused_days,
            excused_minutes: found.excused_minutes,
            overtime_minutes: found.overtime_minutes,
            overtime_waiting_minutes: found.waiting,
            not_priced,
            rates: month.map(|month| AttendanceRates {
                monthly_wage: month.monthly_wage(),
                days_wage: month.kept_days_wage(),
                monthly_basic: month.basic,
                weekly_hours: month.weekly_hours,
                work_days_per_week: month.work_days_per_week,
                policy_hours: month.policy_hours,
                overtime_day: month.overtime_day,
                overtime_premium_bp: month.overtime_premium_bp,
                bases: month.bases.clone(),
                switches: found.switches.as_ref().unwrap_or(&self.switches).0.clone(),
                stretches: month.wage_stretches(),
                days_beside: month.unpaid_beside_the_sheet(),
                before_month: month.pay_before(),
                fixed_pay: month.kept_fixed_pay(),
                all_taken_at: month.days_that_take_all(),
                overtime_by_hand: entered.sheet_by_hand,
            }),
            differences: if month.is_some() { due } else { Vec::new() },
            waiting: Vec::new(),
        })
    }

    /// The warnings [`Self::record`] found, without those in `known`.
    pub(crate) fn warnings(&self, employee: Uuid, known: &[&str]) -> Vec<&'static str> {
        self.warnings
            .get(&employee)
            .into_iter()
            .flatten()
            .copied()
            .filter(|code| !known.contains(code))
            .collect()
    }

    /// `unpaid_x100`: the unpaid leave days of each person in hundredths of a day (50 = a half day, T-0253 S2).
    ///
    /// Leave is deducted by the leave module as it is NOW. On a confirmed day it counts as the sheet has it:
    /// a leave that came after the confirmation is not deducted (the sheet paid the day or took the
    /// absence), one that was taken back still is, also a sick leave with its unpaid share at the confirmation
    /// (q525-1). Both changes are differences of the sheet, so nothing is given back or taken before HR
    /// settles them: a difference HR leaves alone changes no pay.
    ///
    /// `round`: only the days that were read alone, None = all.
    pub(crate) async fn leave_as_confirmed(
        &self,
        module: &Payroll,
        tx: &mut TenantTx,
        round: Option<usize>,
        unpaid_x100: &mut HashMap<Uuid, i64>,
        sick: &mut HashMap<Uuid, Vec<PayTier>>,
    ) -> Result<(), AppError> {
        let people = match round {
            Some(round) => match self.before.get(round) {
                Some(people) => people,
                None => return Ok(()),
            },
            None => &self.people,
        };
        let dates = || {
            let confirmed = people.values().flat_map(|person| &person.confirmed);
            confirmed.map(|day| day.date)
        };
        let (Some(first), Some(last)) = (dates().min(), dates().max()) else {
            return Ok(());
        };
        let ids: Vec<Uuid> = people.keys().copied().collect();
        let calendar = module.attendance.calendar.clone();
        let leaves = calendar.approved_leave(tx, &ids, first, last).await?;
        let holidays = calendar.holidays_of(tx, &ids, first, last).await?;
        let unpaid_types = leave::payroll::unpaid_type_codes(tx).await?;
        for (employee, person) in people {
            for day in &person.confirmed {
                let date = &day.date;
                // A holiday inside a leave is the leave's in both places.
                if day.status == DayStatus::Holiday {
                    continue;
                }
                let now = leaves.iter().find(|leave| {
                    leave.employee_id == *employee && leave.start <= *date && *date <= leave.end
                });
                let now = now.map(|leave| leave.leave_type_code.as_str());
                let on_sheet = day.leave.as_deref();
                // A holiday entered since ends the unpaid share of a sick day, as taking the leave back does.
                if now == on_sheet && !(on_sheet.is_some() && holidays.on(*employee, *date)) {
                    continue;
                }
                if let Some(code) = on_sheet.filter(|code| !unpaid_types.contains(*code)) {
                    let at = Some(day.confirmed_at);
                    let lost =
                        leave::payroll::lost_share_on(tx, *employee, *date, code, at).await?;
                    if lost > 0 {
                        sick.entry(*employee).or_default().push(PayTier {
                            days: 1,
                            pay_bp: leave::law::FULL_PAY_BP - lost,
                        });
                    }
                }
                if now == on_sheet {
                    continue;
                }
                if now.is_some_and(|code| unpaid_types.contains(code)) {
                    // What the leave module counted for this date: 100, or 50 for each half (T-0253 S2).
                    let counted: i64 = leaves
                        .iter()
                        .filter(|leave| {
                            leave.employee_id == *employee
                                && leave.start <= *date
                                && *date <= leave.end
                                && unpaid_types.contains(&leave.leave_type_code)
                        })
                        .map(|leave| match leave.half {
                            Some(_) => attendance::half_leave::HALF_DAY_X100,
                            None => DAY_X100,
                        })
                        .sum();
                    let days = unpaid_x100.entry(*employee).or_default();
                    *days = (*days - counted.min(DAY_X100)).max(0);
                } else if now.is_some() {
                    let day = [(*employee, *date, *date)];
                    let tiers = leave::payroll::sick_reduced_days(tx, &day).await?;
                    for taken in tiers.get(employee).into_iter().flatten() {
                        take_off(sick.entry(*employee).or_default(), *taken);
                    }
                }
                if let Some(code) = on_sheet.filter(|code| unpaid_types.contains(*code)) {
                    // What the day lost when the sheet was confirmed: a whole day, or half of it when the
                    // leave of that time was a half day (the sheet itself stores no half yet).
                    let at = day.confirmed_at;
                    let lost =
                        leave::payroll::unpaid_day_x100_at(tx, *employee, *date, code, at).await?;
                    *unpaid_x100.entry(*employee).or_default() += lost;
                }
            }
            if let Some(tiers) = sick.get_mut(employee) {
                one_line_a_tier(tiers);
            }
        }
        Ok(())
    }

    /// The leaves behind the lines UNPAID_LEAVE and SICK_LEAVE_REDUCED of each person of `spans` (his first and last
    /// day in the month): (line code, leave request), by the rules of [`Self::leave_as_confirmed`]: on a confirmed
    /// day the leave the sheet has, on every other day the leave as it is now (T-0278).
    pub(crate) async fn leaves_behind(
        &self,
        tx: &mut TenantTx,
        spans: &HashMap<Uuid, (NaiveDate, NaiveDate)>,
    ) -> Result<HashMap<Uuid, Vec<(&'static str, Uuid)>>, AppError> {
        let from = spans.values().map(|(first, _)| *first).min();
        let to = spans.values().map(|(_, last)| *last).max();
        let (Some(from), Some(to)) = (from, to) else {
            return Ok(HashMap::new());
        };
        let ids: Vec<Uuid> = spans.keys().copied().collect();
        let leaves = leave::payroll::priced_leaves(tx, &ids, from, to).await?;
        let mut found: HashMap<Uuid, Vec<(&'static str, Uuid)>> = HashMap::new();
        for leave in &leaves {
            let Some(&(first, last)) = spans.get(&leave.employee_id) else {
                continue;
            };
            let confirmed: HashMap<NaiveDate, &ConfirmedDay> = self
                .people
                .get(&leave.employee_id)
                .into_iter()
                .flat_map(|person| &person.confirmed)
                .filter(|day| day.status != DayStatus::Holiday)
                .map(|day| (day.date, day))
                .collect();
            let mut behind = false;
            let days = first.max(leave.start).iter_days();
            for date in days.take_while(|date| *date <= last.min(leave.end)) {
                let on_sheet = confirmed.get(&date);
                let counts = match on_sheet {
                    None => leave.approved,
                    Some(day) if day.leave.as_deref() != Some(leave.code.as_str()) => false,
                    Some(day) => {
                        // Another leave of the type may have replaced one that was taken back since.
                        let replaced = leaves.iter().any(|other| {
                            other.approved
                                && other.employee_id == leave.employee_id
                                && other.code == leave.code
                                && other.covers(date)
                        });
                        leave.approved || (!replaced && leave.in_force(day.confirmed_at))
                    }
                };
                behind = counts
                    && (leave.unpaid
                        || match on_sheet.filter(|_| !leave.approved) {
                            None => leave.reduced_on.contains(&date),
                            Some(day) => {
                                let at = Some(day.confirmed_at);
                                let (who, code) = (leave.employee_id, &leave.code);
                                leave::payroll::lost_share_on(tx, who, date, code, at).await? > 0
                            }
                        });
                if behind {
                    break;
                }
            }
            if behind {
                let code = if leave.unpaid {
                    UNPAID_LEAVE
                } else {
                    SICK_LEAVE_REDUCED
                };
                let list = found.entry(leave.employee_id).or_default();
                list.push((code, leave.id));
            }
        }
        Ok(found)
    }
}

/// One entry per rate, best paid first, as the leave module gives them: each becomes one payslip line.
fn one_line_a_tier(tiers: &mut Vec<PayTier>) {
    tiers.sort_by_key(|tier| std::cmp::Reverse(tier.pay_bp));
    tiers.dedup_by(|next, kept| {
        let same = next.pay_bp == kept.pay_bp;
        if same {
            kept.days += next.days;
        }
        same
    });
}

/// Takes the days of `taken` out of the tier with the same pay.
fn take_off(tiers: &mut Vec<PayTier>, taken: PayTier) {
    let mut left = taken.days;
    for tier in tiers.iter_mut().filter(|tier| tier.pay_bp == taken.pay_bp) {
        let days = left.min(tier.days);
        tier.days -= days;
        left -= days;
    }
    tiers.retain(|tier| tier.days > 0);
}

// --- is the sheet still the one the run used ------------------------------------------------------

/// The sheet a run reads: that of its pay group when it counts other days than the calendar month (T-0288 S2), else the one of its
/// legal entity.
pub(crate) fn sheet_of_run(run: &PayrollRun) -> SheetKey {
    let whole = (run.period_start.as_naive(), run.period_end.as_naive());
    let own = run.attendance_window.days() != whole;
    SheetKey {
        of: SheetOf {
            entity: run.legal_entity_id,
            group: own.then_some(run.pay_group_id),
        },
        month: whole.0,
    }
}

/// What the payslips of a run were calculated from.
#[derive(Debug, Clone, Default)]
pub(crate) struct Used {
    pub sources: Vec<SheetAttendanceSource>,
    /// The version of each sheet; None = it was open.
    pub sheets: HashMap<SheetKey, Option<Uuid>>,
}

impl Used {
    /// A sheet was confirmed or opened since.
    pub(crate) fn moved(&self, in_force: &HashMap<SheetKey, Uuid>) -> bool {
        self.sheets
            .iter()
            .any(|(sheet, version)| in_force.get(sheet) != version.as_ref())
    }

    pub(crate) fn only(&self, source: SheetAttendanceSource) -> bool {
        self.sources.iter().all(|used| *used == source)
    }
}

async fn used_by(tx: &mut TenantTx, runs: &[Uuid]) -> Result<HashMap<Uuid, Used>, AppError> {
    type Line = (
        Uuid,
        NaiveDate,
        Option<String>,
        Option<Uuid>,
        Option<Uuid>,
        Option<Uuid>,
    );
    if runs.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<Line> = sqlx::query_as(
        "SELECT DISTINCT p.run_id, r.period_start, p.facts->'attendance'->>'source', \
         (used.sheet->>'legal_entity_id')::uuid, (used.sheet->>'pay_group_id')::uuid, (used.sheet->>'version_id')::uuid \
         FROM payroll_payslips p JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id \
         LEFT JOIN LATERAL jsonb_array_elements(p.facts->'attendance'->'sheets') AS used(sheet) ON true \
         WHERE p.tenant_id = $1 AND p.run_id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(runs)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the attendance a run used"))?;
    let mut used: HashMap<Uuid, Used> = HashMap::new();
    for (run, month, source, entity, group, version) in rows {
        let run = used.entry(run).or_default();
        let source = source_of(source.as_deref());
        if !run.sources.contains(&source) {
            run.sources.push(source);
        }
        if let Some(entity) = entity {
            let of = SheetOf { entity, group };
            run.sheets.insert(SheetKey { of, month }, version);
        }
    }
    Ok(used)
}

/// [`Used`] of one run; empty before its first calculation.
pub(crate) async fn used_by_run(tx: &mut TenantTx, run: Uuid) -> Result<Used, AppError> {
    let mut used = used_by(tx, &[run]).await?;
    Ok(used.remove(&run).unwrap_or_default())
}

/// The runs among `calculated` (open ones) whose attendance is out of date: the company chose another
/// source (for a run that follows it), or a sheet was confirmed or opened since.
pub(crate) async fn outdated(
    tx: &mut TenantTx,
    calculated: &[Uuid],
) -> Result<HashSet<Uuid>, AppError> {
    let used = used_by(tx, calculated).await?;
    if used.is_empty() {
        return Ok(HashSet::new());
    }
    let company = company_source(tx).await?;
    let runs: Vec<Uuid> = used.keys().copied().collect();
    let chosen: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, attendance_source FROM payroll_runs \
         WHERE tenant_id = $1 AND id = ANY($2) AND attendance_source IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&runs)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the attendance source of runs"))?;
    let mut sources: HashMap<Uuid, SheetAttendanceSource> = HashMap::new();
    for (run, source) in chosen {
        let source = crate::pay_group_settings::source_from(Some(&source))
            .map_err(query_failed("decode the attendance source of a run"))?;
        sources.insert(run, source.unwrap_or(company));
    }
    let sheets: BTreeSet<SheetKey> = used
        .values()
        .flat_map(|used| used.sheets.keys().copied())
        .collect();
    let in_force = attendance::sheet::versions_in_force(tx, &sheets).await?;
    Ok(used
        .into_iter()
        .filter(|(run, used)| {
            let source = sources.get(run).copied().unwrap_or(company);
            !used.only(source) || used.moved(&in_force)
        })
        .map(|(run, _)| run)
        .collect())
}

fn changed() -> AppError {
    conflict(
        "The attendance this payroll run uses changed after it was calculated. Calculate it again first.",
        "run",
        ATTENDANCE_CHANGED,
    )
}

/// Before a calculated run is sent: with the source CONFIRMED_SHEET its sheets are confirmed (409 `run`
/// ATTENDANCE_NOT_CONFIRMED), and it was calculated with exactly these numbers (409 `run`
/// ATTENDANCE_CHANGED). Under the run's row lock, which a reopening meets too. A run that was calculated without the attendance of the
/// people on open sheets is sent when `accepted` repeats their mark ([`crate::unconfirmed`], T-0288 S2d): then they are returned.
pub(crate) async fn gate(
    tx: &mut TenantTx,
    run: &PayrollRun,
    accepted: Option<&str>,
) -> Result<Option<Unconfirmed>, AppError> {
    let mut unconfirmed = None;
    let source = source_of_run(tx, run).await?;
    let used = used_by_run(tx, run.id).await?;
    if source == SheetAttendanceSource::ConfirmedSheet {
        let mut sheets: BTreeSet<SheetKey> = used.sheets.keys().copied().collect();
        let own = sheet_of_run(run);
        sheets.insert(own);
        let in_force = attendance::sheet::versions_in_force(tx, &sheets).await?;
        if sheets.iter().any(|sheet| !in_force.contains_key(sheet)) {
            unconfirmed = Some(crate::unconfirmed::allowed(tx, run, accepted).await?);
        }
        if used.moved(&in_force) {
            return Err(changed());
        }
        // The sheet of a pay group was confirmed before an earlier month had its run or its sheet: days of this run stand on none
        // (q1096-4).
        if let Some(version) = in_force.get(&own).filter(|_| own.of.group.is_some()) {
            let (first, last) = attendance::sheet::confirmed_days(tx, *version).await?;
            let (from, to) = run.attendance_window.days();
            // Nor one with a day of somebody this run pays before the first one it counts of him: it was confirmed while an earlier month
            // was not expected, and the day would be taken by a payslip that does not say so (q1103-1, q1103-3).
            // Nor while the sheet of the month before is confirmed without a run and ends earlier: the days between stand on no sheet.
            let month = run.period_start.as_naive();
            let early = begins_early(tx, run, *version).await?;
            let gap = crate::windows::unpaid_gap(tx, run.pay_group_id, month, from).await?;
            if first > from || last != to || early || gap {
                return Err(other_days(tx, run, (from, to), (early, gap)).await?);
            }
        }
    }
    if used.only(source) {
        Ok(unconfirmed)
    } else {
        Err(changed())
    }
}

/// Somebody `run` pays has a day on the sheet `version` before the days his payslip counts.
async fn begins_early(
    tx: &mut TenantTx,
    run: &PayrollRun,
    version: Uuid,
) -> Result<bool, AppError> {
    let on_sheet = attendance::sheet::first_days(tx, version).await?;
    // A payslip that names no days counted its calendar month, whatever the run counts of the others (q1103-6).
    let counted: Vec<(Uuid, NaiveDate)> = sqlx::query_as(
        "SELECT p.employee_id, COALESCE((p.facts->'attendance'->'window'->>'from')::date, r.period_start) \
         FROM payroll_payslips p JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id \
         WHERE p.tenant_id = $1 AND p.run_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run.id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the first day a run counts of each person"))?;
    Ok(counted
        .iter()
        .any(|(employee, from)| on_sheet.get(employee).is_some_and(|first| first < from)))
}

/// 409 `run` [`ATTENDANCE_CHANGED`] for a sheet with other days than `run`, with `days:<from>/<to>` of the run. When the sheet begins too
/// `early`, or days before it stand on none (`gap`), and an earlier month of the pay group has a confirmed sheet and no run,
/// `unpaid_month:<YYYY-MM>` names the first one: paying it is the way that loses no day (q1103-4). One before the latest run of the group is
/// not named: no run can be opened for it any more (q1103-7). With another last day only, confirming the sheet again is enough, and no month
/// is named (q1106-15).
async fn other_days(
    tx: &mut TenantTx,
    run: &PayrollRun,
    (from, to): Span,
    (early, gap): (bool, bool),
) -> Result<AppError, AppError> {
    let month = run.period_start.as_naive();
    let confirmed = attendance::sheet::months_confirmed(tx, run.pay_group_id, month).await?;
    let latest: Option<NaiveDate> = sqlx::query_scalar(
        "SELECT max(period_start) FROM payroll_runs WHERE tenant_id = $1 AND pay_group_id = $2 AND NOT is_trial AND period_start < $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run.pay_group_id)
    .bind(month)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read the latest earlier run of a pay group"))?;
    let unpaid = confirmed
        .iter()
        .find(|month| (early || gap) && latest.is_none_or(|latest| **month > latest));
    let message = if gap && unpaid.is_some() {
        // Confirmed again, the sheet of that month goes to its last day (q1106-17).
        "The attendance sheet of an earlier month of this pay group is confirmed only up to its cut-off day, that month has no payroll run, and the days after it are on no sheet. Open the sheet of that earlier month again and confirm it; or delete this run, pay or skip the earlier month, then open this month again."
    } else if unpaid.is_some() {
        "The attendance sheet of an earlier month of this pay group is confirmed, and that month has no payroll run. Delete this run, pay or skip the earlier month, then open this month again. Only when this run cannot be deleted any more: open the attendance sheet of this month again and confirm it, then calculate the run again."
    } else {
        "The attendance sheet of this pay group was confirmed with other days than this run counts. Open it again and confirm it, calculate the run again, then send it."
    };
    let mut error = conflict(message, "run", ATTENDANCE_CHANGED);
    let days = format!("days:{from}/{to}");
    error.details.push(field_error(days, ATTENDANCE_CHANGED));
    if let Some(month) = unpaid {
        let field = format!("unpaid_month:{}", month.format("%Y-%m"));
        error.details.push(field_error(field, ATTENDANCE_CHANGED));
    }
    Ok(error)
}

/// Before an approved run is locked: the sheets it was calculated from are still the confirmed ones, else
/// the 409. What the company chose since does not matter, and neither does a sheet confirmed since that it was sent without
/// (T-0288 S2d): its days become differences.
pub(crate) async fn moved_since_sent(
    tx: &mut TenantTx,
    run: &PayrollRun,
) -> Result<Option<AppError>, AppError> {
    let mut used = used_by_run(tx, run.id).await?;
    if run.unconfirmed_accepted.is_some() {
        used.sheets.retain(|_, version| version.is_some());
    }
    let sheets: BTreeSet<SheetKey> = used.sheets.keys().copied().collect();
    let in_force = attendance::sheet::versions_in_force(tx, &sheets).await?;
    Ok(used.moved(&in_force).then(changed))
}

/// While a payslip of `run` may pay the same overtime or days twice: 409 `run` MAY_PAY_TWICE, with the warning
/// of each person as an `employee:<code>` detail and the mark of this list as `repeats_check:<value>`. `accepted`
/// = the mark of the list HR saw and found right: another list now is 409 `accept_repeats` CHANGED with the new
/// one (q529-3). Returns whether an acceptance was needed and given.
pub(crate) async fn refuse_paying_twice(
    tx: &mut TenantTx,
    run: &PayrollRun,
    accepted: Option<&str>,
) -> Result<bool, AppError> {
    let payslips = payslips_of(tx, run.id, None).await?;
    let Some(check) = repeats_check(&payslips)? else {
        return Ok(false);
    };
    if accepted == Some(check.as_str()) {
        return Ok(true);
    }
    let mut error = match accepted {
        None => conflict(
            "Some employees may be paid twice for the same overtime or days: by an entry and by the attendance sheet. Remove the entry, or send the run again and accept this list when both are right.",
            "run",
            "MAY_PAY_TWICE",
        ),
        Some(_) => conflict(
            "Who may be paid twice changed since you looked. Look at the list again.",
            "accept_repeats",
            "CHANGED",
        ),
    };
    let mark = field_error(format!("repeats_check:{check}"), "REPEATS_CHECK");
    error.details.push(mark);
    for payslip in &payslips {
        let field = format!("employee:{}", payslip.employee_code);
        let codes = repeats_of(payslip).into_iter();
        error
            .details
            .extend(codes.map(|code| field_error(field.clone(), code)));
    }
    Err(error)
}

fn repeats_of(payslip: &Payslip) -> Vec<&'static str> {
    let warned = |code: &&str| payslip.warnings.iter().any(|warning| warning == code);
    MAY_PAY_TWICE.into_iter().filter(warned).collect()
}

/// A mark of who may be paid twice, for what and how much; None = nobody. The same list after another
/// calculation has the same mark.
pub(crate) fn repeats_check(payslips: &[Payslip]) -> Result<Option<String>, AppError> {
    let mut list = Vec::new();
    for payslip in payslips {
        let codes = repeats_of(payslip);
        if codes.is_empty() {
            continue;
        }
        let found = payslip.facts.attendance.as_ref();
        let differences = found.into_iter().flat_map(|found| &found.differences);
        let differences: Vec<_> = differences.map(|d| (&d.month, d.amount)).collect();
        let lines = payslip.lines.iter();
        let paid: Vec<_> = lines
            .filter(|line| ["OVERTIME", WORK_DAYS_ADDED].contains(&line.code.as_str()))
            .map(|line| (&line.code, line.quantity, line.amount))
            .collect();
        list.push(serde_json::json!([
            payslip.employee_id,
            codes,
            payslip.facts.overtime_minutes,
            found.map(|found| found.overtime_minutes),
            paid,
            differences,
        ]));
        // Apart, and only when there is any: the mark of every other list stays as it was.
        let by_hand: Vec<_> = payslip
            .facts
            .outside_run
            .iter()
            .filter(|one| one.overtime.is_some() || attendance_difference::is_line_code(&one.code))
            .map(|one| (&one.code, one.minutes, one.amount))
            .collect();
        if !by_hand.is_empty() {
            list.push(serde_json::json!([payslip.employee_id, by_hand]));
        }
    }
    if list.is_empty() {
        return Ok(None);
    }
    list.sort_by_cached_key(ToString::to_string);
    let text = serde_json::to_vec(&list).map_err(|_| AppError::internal())?;
    let hash = digest::digest(&digest::SHA256, &text);
    let hash = hash.as_ref().iter();
    Ok(Some(hash.map(|byte| format!("{byte:02x}")).collect()))
}

#[cfg(test)]
pub(crate) mod tests {
    use attendance::sheet::{PayVersion, SheetSwitches};
    use tenancy::settings::{SheetDifferenceRecovery, SheetOpenExceptionsRule};

    use super::*;

    pub(crate) fn policy(rule: SheetDeductionRule) -> SheetPolicy {
        SheetPolicy {
            attendance_source: SheetAttendanceSource::ConfirmedSheet,
            late_deduction: SheetDeductionRule::MinuteRate,
            late_allowance_minutes: 30,
            late_rounding_minutes: 0,
            early_leave_deduction: rule,
            short_hours_deduction: rule,
            missing_punch_deduction: SheetDeductionRule::Unset,
            open_exceptions: SheetOpenExceptionsRule::Warn,
            close_day: None,
            difference_recovery: SheetDifferenceRecovery::OneByOne,
        }
    }

    pub(crate) fn day(status: DayStatus) -> SheetDayValue {
        SheetDayValue {
            status,
            leave_type_code: None,
            check_in: None,
            check_out: None,
            missing_punch: false,
            missing_punch_not_worked: false,
            absence_excused: false,
            minutes_waived: false,
            late_minutes: 0,
            early_leave_minutes: 0,
            short_minutes: 0,
            overtime_accepted_minutes: 0,
            overtime_refused_minutes: 0,
            overtime_waiting_minutes: 0,
            excused_minutes: 0,
            overtime_requested_minutes: None,
            deduction_exempt: false,
        }
    }

    fn attended(rule: SheetDeductionRule, days: Vec<SheetDayValue>) -> Attended {
        of_sheet(policy(rule), (None, None), &Switches::default(), days)
    }

    /// `kept` and the version of the sheet, then what payroll states.
    fn of_sheet(
        policy: SheetPolicy,
        (kept, version): (Option<SheetSwitches>, Option<PayVersion>),
        stated: &Switches,
        days: Vec<SheetDayValue>,
    ) -> Attended {
        let sheet = SheetOf::from(Uuid::from_u128(1));
        let date = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        let month = PayMonth {
            sheets: vec![PaySheet {
                sheet,
                version,
                policy,
                from: date,
                to: date,
                last: date,
            }],
            people: HashMap::from([(
                Uuid::nil(),
                vec![PayDays {
                    sheet,
                    days: days.into_iter().map(|day| (date, day)).collect(),
                    left_out: false,
                    paid_without: false,
                    switches: kept,
                }],
            )]),
        };
        from_sheets(&month, (false, false), stated, None)
            .remove(&Uuid::nil())
            .unwrap()
    }

    #[test]
    fn the_answers_of_hr_count() {
        let mut excused = day(DayStatus::Absent);
        excused.absence_excused = true;
        let mut waived = day(DayStatus::Present);
        (waived.late_minutes, waived.minutes_waived) = (45, true);
        let mut late = day(DayStatus::Present);
        (late.late_minutes, late.overtime_accepted_minutes) = (40, 60);
        late.excused_minutes = 20;
        let found = attended(
            SheetDeductionRule::Unset,
            vec![day(DayStatus::Absent), excused, waived, late],
        );
        assert_eq!((found.absent_days, found.excused_days), (1, 1));
        assert_eq!((found.late_minutes, found.excused_minutes), (40, 20));
        assert_eq!(found.overtime_minutes, 60);
        assert_eq!(found.to_deduct(40, 5), (40, AttendanceMinutes::default()));
        assert_eq!(found.late_rule.allowance_minutes, 30);
        assert!(found.not_priced.is_empty());
    }

    #[test]
    fn minutes_cost_only_what_the_policy_says() {
        let mut short = day(DayStatus::Present);
        (short.early_leave_minutes, short.short_minutes) = (30, 60);
        let all = AttendanceMinutes {
            early_leave: 30,
            short: 60,
        };
        for (rule, minutes, unpriced) in [
            (SheetDeductionRule::Unset, AttendanceMinutes::default(), 2),
            (SheetDeductionRule::None, AttendanceMinutes::default(), 0),
            (SheetDeductionRule::MinuteRate, all, 0),
        ] {
            let found = attended(rule, vec![short.clone()]);
            assert_eq!(found.to_deduct(40, 5).1, minutes, "{rule:?}");
            assert_eq!(found.not_priced.len(), unpriced, "{rule:?}");
            assert_eq!((found.early_leave_minutes, found.short_minutes), (30, 60));
        }
    }

    /// What the group stated at the confirmation stands, whatever it states now; a sheet from before 0140 takes no minutes the
    /// company does not take.
    #[test]
    fn a_confirmed_sheet_counts_by_what_his_group_stated_then() {
        let mut short = day(DayStatus::Present);
        (short.late_minutes, short.short_minutes) = (40, 60);
        let version = PayVersion {
            id: Uuid::nil(),
            number: 1,
            confirmed_at: DateTime::<Utc>::UNIX_EPOCH,
            confirmed_by: Uuid::nil(),
            without_effect: false,
            left_out: false,
        };
        let on = |code: &str, on: bool| Switches(BTreeMap::from([(code.to_owned(), on)]));
        let now = on(crate::calc::SHORT_HOURS, true);
        let kept = SheetSwitches {
            late: Some(false),
            ..SheetSwitches::default()
        };
        for (kept, version, minutes, recorded) in [
            (Some(kept), Some(version), (0, 0), on(LATE, false)),
            (
                Some(SheetSwitches::default()),
                Some(version),
                (40, 0),
                Switches::default(),
            ),
            (None, Some(version), (40, 0), Switches::default()),
            (None, None, (40, 60), now.clone()),
        ] {
            let policy = policy(SheetDeductionRule::Unset);
            let found = of_sheet(policy, (kept, version), &now, vec![short.clone()]);
            let (late, others) = found.to_deduct(40, 5);
            assert_eq!((late, others.short), minutes);
            assert_eq!(found.switches, Some(recorded));
        }
    }

    /// An open case costs nothing; one settled as not worked costs the day where the policy takes it, and then not its minutes.
    #[test]
    fn a_missing_punch_costs_a_day_only_when_settled_as_not_worked() {
        let mut open = day(DayStatus::Present);
        (open.missing_punch, open.late_minutes) = (true, 40);
        let mut settled = open.clone();
        settled.missing_punch_not_worked = true;
        for (rule, days, late) in [
            (SheetDeductionRule::Unset, 0, 80),
            (SheetDeductionRule::None, 0, 80),
            (SheetDeductionRule::DayRate, 1, 40),
        ] {
            let policy = SheetPolicy {
                missing_punch_deduction: rule,
                ..policy(SheetDeductionRule::MinuteRate)
            };
            let taken = [&open, &settled].map(|day| i64::from(day.takes_the_day(&policy)));
            assert_eq!(taken, [0, days], "{rule:?}");
            let minutes = [&open, &settled].map(|day| deducted_minutes(&policy, day)[0]);
            assert_eq!(minutes.iter().sum::<i64>(), late, "{rule:?}");
        }
    }

    #[test]
    fn the_minutes_of_a_day_never_cost_more_than_the_day() {
        // A day of 8 hours: 300 late, 120 early, 200 short = 620 minutes.
        let (late, rest) = within_the_day(&[[300, 120, 200], [10, 0, 0]], 40, 5);
        assert_eq!(late, 310);
        assert_eq!((rest.early_leave, rest.short), (120, 60));
    }

    #[test]
    fn a_day_is_taken_out_of_its_own_tier() {
        let tier = |days, pay_bp| PayTier { days, pay_bp };
        let mut tiers = vec![tier(2, 7_500), tier(1, 0)];
        take_off(&mut tiers, tier(1, 0));
        assert_eq!(tiers, [tier(2, 7_500)]);
        take_off(&mut tiers, tier(1, 7_500));
        assert_eq!(tiers, [tier(1, 7_500)]);
        tiers.extend([tier(2, 0), tier(1, 7_500)]);
        one_line_a_tier(&mut tiers);
        assert_eq!(tiers, [tier(2, 7_500), tier(2, 0)]);
    }

    #[test]
    fn a_run_knows_the_sheet_it_used() {
        assert_eq!(source_of(None), SheetAttendanceSource::Live);
        let source = SheetAttendanceSource::ConfirmedSheet;
        assert_eq!(source_of(Some("CONFIRMED_SHEET")), source);
        assert!(Used::default().only(source));
        let month = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
        let sheet = SheetKey::of_entity(Uuid::nil(), month);
        let version = Uuid::from_u128(7);
        let with = |version| Used {
            sources: Vec::new(),
            sheets: HashMap::from([(sheet, version)]),
        };
        let confirmed = HashMap::from([(sheet, version)]);
        assert!(!with(Some(version)).moved(&confirmed));
        assert!(with(None).moved(&confirmed), "confirmed after a trial");
        assert!(with(Some(version)).moved(&HashMap::new()), "reopened");
        assert!(!with(None).moved(&HashMap::new()));
    }
}
