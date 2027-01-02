//! The pure part of the monthly sheet (T-0149, spec ux/15 §5): one computed day → what the sheet
//! shows, which rows it raises, and the facts a decision on it was based on. No database.

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use tenancy::settings::{SheetDeductionRule, SheetPolicy};
use uuid::Uuid;

use super::{SheetDecisionCode, SheetItemGroup, SheetItemType, SheetOpinionCode};
use crate::compute::DayStatus;
use crate::overtime_request::offered;
use crate::report::ComputedDay;

/// What can be decided on a day; the `item` column of `time_sheet_decisions`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Decidable {
    Absence,
    MissingPunch,
    Overtime,
    NoPattern,
    /// The late, early-leave and short minutes company policy settles by itself.
    Policy,
}

impl Decidable {
    pub const ALL: [Decidable; 5] = [
        Decidable::Absence,
        Decidable::MissingPunch,
        Decidable::Overtime,
        Decidable::NoPattern,
        Decidable::Policy,
    ];

    pub const fn db_value(self) -> &'static str {
        match self {
            Decidable::Absence => "ABSENCE",
            Decidable::MissingPunch => "MISSING_PUNCH",
            Decidable::Overtime => "OVERTIME",
            Decidable::NoPattern => "NO_PATTERN",
            Decidable::Policy => "POLICY",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|item| item.db_value() == value)
    }
}

impl SheetDecisionCode {
    /// The row this decision belongs to: no two rows share a decision.
    pub const fn item(self) -> Decidable {
        match self {
            SheetDecisionCode::Confirmed | SheetDecisionCode::Excused => Decidable::Absence,
            SheetDecisionCode::Kept | SheetDecisionCode::NotWorked => Decidable::MissingPunch,
            SheetDecisionCode::Accepted | SheetDecisionCode::Refused => Decidable::Overtime,
            SheetDecisionCode::NotAWorkDay => Decidable::NoPattern,
            SheetDecisionCode::Waived => Decidable::Policy,
        }
    }

    /// Always needs a reason (accepting a part of the overtime does too).
    pub const fn needs_reason(self) -> bool {
        matches!(
            self,
            SheetDecisionCode::Excused
                | SheetDecisionCode::NotWorked
                | SheetDecisionCode::Refused
                | SheetDecisionCode::NotAWorkDay
                | SheetDecisionCode::Waived
        )
    }
}

impl SheetOpinionCode {
    pub const fn item(self) -> Decidable {
        match self {
            SheetOpinionCode::DidNotAttend | SheetOpinionCode::WorkedOrExcused => {
                Decidable::Absence
            }
            SheetOpinionCode::Assigned | SheetOpinionCode::NotAssigned => Decidable::Overtime,
        }
    }
}

impl SheetItemType {
    pub const ALL: [SheetItemType; 7] = [
        SheetItemType::Absence,
        SheetItemType::LeavePending,
        SheetItemType::MissingPunch,
        SheetItemType::Overtime,
        SheetItemType::CorrectionPending,
        SheetItemType::NoPattern,
        SheetItemType::Policy,
    ];

    /// The place of the type in the list (and in the cursor).
    pub fn order(self) -> usize {
        Self::ALL
            .iter()
            .position(|t| *t == self)
            .unwrap_or_default()
    }

    pub const fn group(self) -> SheetItemGroup {
        match self {
            SheetItemType::Policy => SheetItemGroup::Policy,
            _ => SheetItemGroup::Decide,
        }
    }

    /// Either answer moves money and no company policy gives it (decision D2).
    pub const fn must_decide(self) -> bool {
        matches!(
            self,
            SheetItemType::Absence | SheetItemType::LeavePending | SheetItemType::Overtime
        )
    }
}

/// The facts a decision was based on, kept with it. Two days with equal facts are the same to the
/// decision; anything else ends it. Only what the row is about is filled in, so a later change of
/// something else does not end a decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Facts {
    pub status: DayStatus,
    /// Seconds since 1970.
    #[serde(rename = "in")]
    pub check_in: Option<i64>,
    #[serde(rename = "out")]
    pub check_out: Option<i64>,
    /// Late minutes BEFORE the company's rounding: a new rounding step changes no fact.
    pub late: i64,
    pub early: i64,
    pub short: i64,
    pub overtime: i64,
    /// The minutes of an approved overtime request (T-0207). Left out without one, as in the decisions made
    /// before there were such requests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested: Option<i64>,
}

impl Facts {
    /// The text a client sends back with a decision.
    pub fn key(&self) -> String {
        let side = |value: Option<i64>| value.map_or_else(|| "x".to_owned(), |v| v.to_string());
        let mut key = format!(
            "{:?}.{}.{}.{}.{}.{}.{}",
            self.status,
            side(self.check_in),
            side(self.check_out),
            self.late,
            self.early,
            self.short,
            self.overtime
        );
        if let Some(requested) = self.requested {
            key.push_str(&format!(".r{requested}"));
        }
        key
    }
}

/// One judged day as the sheet counts it. Every minute is counted once: an absent day carries the
/// absence only, and a day with a missing punch waits for the time, so it has no early leave and no
/// short hours.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetDay {
    pub date: NaiveDate,
    pub status: DayStatus,
    pub shift_id: Option<Uuid>,
    /// ON_LEAVE only.
    pub leave_type_code: Option<String>,
    pub check_in: Option<DateTime<Utc>>,
    pub check_out: Option<DateTime<Utc>>,
    pub missing_punch: bool,
    /// No pattern applies, and he is not exempt from punching.
    pub no_pattern: bool,
    pub worked_minutes: i64,
    /// As [`ComputedDay::planned_minutes`]. Not known (0) of a confirmed day.
    pub planned_minutes: i64,
    pub late_minutes: i64,
    /// Before rounding.
    pub exact_late_minutes: i64,
    pub early_leave_minutes: i64,
    pub short_minutes: i64,
    pub overtime_minutes: i64,
    /// The pattern accepts the overtime without a decision.
    pub overtime_accepted_by_pattern: bool,
    pub over_cap_minutes: i64,
    /// Minutes an approved short absence covers (T-0207): not in the minutes above.
    pub excused_minutes: i64,
    /// Overtime minutes an approved request asks for (T-0207), worked or not.
    pub overtime_requested_minutes: Option<i64>,
    /// Attendance deducts nothing for it (T-0284); the minutes and the status above are as found.
    pub deduction_exempt: bool,
    /// He need not punch on it, so it is not judged and has no row. Not known of a confirmed day.
    pub punch_exempt: bool,
    /// ABSENT, and an approved short absence allows the whole day (T-0237): excused without an answer, so no row.
    pub absence_excused: bool,
    /// Such an approval was taken back: what it excused counts again. Not known of a confirmed day.
    pub excuse_taken_back: bool,
}

impl From<&ComputedDay> for SheetDay {
    fn from(day: &ComputedDay) -> Self {
        let (result, exact_late_minutes) = match &day.with_absence {
            Some(judged) => (&judged.result, judged.exact_late_minutes),
            None => (&day.result, day.exact_late_minutes),
        };
        let absent = result.status == DayStatus::Absent;
        let waits = absent || result.missing_punch;
        let (overtime_minutes, accepted) = if absent {
            (0, false)
        } else if result.unapproved_overtime_minutes > 0 {
            (result.unapproved_overtime_minutes, false)
        } else {
            (result.overtime_minutes, result.overtime_minutes > 0)
        };
        SheetDay {
            date: day.date,
            status: result.status,
            shift_id: day.shift_id,
            leave_type_code: (result.status == DayStatus::OnLeave)
                .then(|| day.leave_type_code.clone())
                .flatten(),
            check_in: result.check_in,
            check_out: result.check_out,
            missing_punch: result.missing_punch,
            no_pattern: result.status == DayStatus::NotScheduled
                && day.shift_id.is_none()
                && !result.exempt,
            worked_minutes: result.worked_minutes,
            planned_minutes: day.planned_minutes,
            late_minutes: if absent { 0 } else { result.late_minutes },
            exact_late_minutes: if absent { 0 } else { exact_late_minutes },
            early_leave_minutes: if waits { 0 } else { result.early_leave_minutes },
            short_minutes: if waits { 0 } else { result.short_minutes },
            overtime_minutes,
            overtime_accepted_by_pattern: accepted,
            over_cap_minutes: result.over_cap_minutes,
            excused_minutes: if absent { 0 } else { result.excused_minutes },
            overtime_requested_minutes: day.overtime_requested_minutes,
            deduction_exempt: day.deduction_exempt,
            punch_exempt: result.exempt,
            absence_excused: result.absence_excused,
            excuse_taken_back: day.excuse_taken_back,
        }
    }
}

impl SheetDay {
    /// The sheet has this row on this day.
    pub fn has(&self, item: Decidable) -> bool {
        match item {
            Decidable::Absence => self.status == DayStatus::Absent && !self.absence_excused,
            Decidable::MissingPunch => self.missing_punch,
            Decidable::Overtime => self.overtime_minutes > 0,
            Decidable::NoPattern => self.no_pattern,
            Decidable::Policy => {
                self.late_minutes + self.early_leave_minutes + self.short_minutes > 0
            }
        }
    }

    /// Somebody may say that he did not work the day of a missing punch (T-0280): a work day on which nothing else is taken
    /// for the whole day, and no leave stands. Nothing is taken on an exempt day (T-0284).
    pub fn may_be_not_worked(&self) -> bool {
        self.missing_punch
            && self.status == DayStatus::Present
            && self.leave_type_code.is_none()
            && !self.deduction_exempt
    }

    pub fn facts(&self, item: Decidable) -> Facts {
        let policy = item == Decidable::Policy;
        let only = |wanted: bool, minutes: i64| if wanted { minutes } else { 0 };
        Facts {
            status: self.status,
            check_in: self.check_in.map(|at| at.timestamp()),
            check_out: self.check_out.map(|at| at.timestamp()),
            late: only(policy, self.exact_late_minutes),
            early: only(policy, self.early_leave_minutes),
            short: only(policy, self.short_minutes),
            overtime: only(item == Decidable::Overtime, self.overtime_minutes),
            requested: self
                .overtime_requested_minutes
                .filter(|_| item == Decidable::Overtime),
        }
    }

    /// The overtime HR is offered to accept: the smaller of the approved and the worked minutes (T-0207).
    pub fn offered_minutes(&self) -> i64 {
        offered(self.overtime_requested_minutes, self.overtime_minutes)
    }

    /// The minutes company policy deducts (before the monthly late allowance).
    pub fn deducted_minutes(&self, policy: &SheetPolicy) -> i64 {
        if self.deduction_exempt {
            return 0;
        }
        [
            (policy.late_deduction, self.late_minutes),
            (policy.early_leave_deduction, self.early_leave_minutes),
            (policy.short_hours_deduction, self.short_minutes),
        ]
        .into_iter()
        .filter(|(rule, _)| *rule == SheetDeductionRule::MinuteRate)
        .map(|(_, minutes)| minutes)
        .sum()
    }

    pub fn scheduled(&self) -> bool {
        matches!(self.status, DayStatus::Present | DayStatus::Absent)
    }

    pub fn has_punch(&self) -> bool {
        self.check_in.is_some() || self.check_out.is_some()
    }
}

/// `reason` trimmed and checked: 3-300 characters; an empty one is none.
pub fn check_text(text: Option<&str>, min: usize, max: usize) -> Result<Option<&str>, ()> {
    match text.map(str::trim) {
        None | Some("") => Ok(None),
        Some(text) if (min..=max).contains(&text.chars().count()) => Ok(Some(text)),
        Some(_) => Err(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compute::{DayResult, local_instant};

    fn date() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 11, 8).unwrap()
    }

    fn at(hour: u32) -> DateTime<Utc> {
        local_instant(date(), chrono::NaiveTime::from_hms_opt(hour, 0, 0).unwrap())
    }

    fn result(status: DayStatus) -> DayResult {
        DayResult {
            status,
            check_in: None,
            check_out: None,
            late_minutes: 0,
            early_leave_minutes: 0,
            worked_minutes: 0,
            missing_punch: false,
            corrected: false,
            short_minutes: 0,
            overtime_minutes: 0,
            unapproved_overtime_minutes: 0,
            over_cap_minutes: 0,
            exempt: false,
            excused_minutes: 0,
            absence_excused: false,
        }
    }

    fn day(result: DayResult) -> SheetDay {
        SheetDay::from(&ComputedDay {
            date: date(),
            shift_id: Some(Uuid::nil()),
            leave_type_code: None,
            exact_late_minutes: result.late_minutes,
            result,
            with_absence: None,
            overtime_requested_minutes: None,
            planned_minutes: 0,
            deduction_exempt: false,
            excuse_taken_back: false,
        })
    }

    fn rows(day: &SheetDay) -> Vec<Decidable> {
        Decidable::ALL
            .into_iter()
            .filter(|item| day.has(*item))
            .collect()
    }

    fn policy(rule: SheetDeductionRule) -> SheetPolicy {
        use tenancy::settings::{
            SheetAttendanceSource, SheetDifferenceRecovery, SheetOpenExceptionsRule,
        };
        SheetPolicy {
            attendance_source: SheetAttendanceSource::ConfirmedSheet,
            late_deduction: SheetDeductionRule::None,
            late_allowance_minutes: 0,
            late_rounding_minutes: 0,
            early_leave_deduction: rule,
            short_hours_deduction: rule,
            missing_punch_deduction: SheetDeductionRule::Unset,
            open_exceptions: SheetOpenExceptionsRule::Warn,
            close_day: None,
            difference_recovery: SheetDifferenceRecovery::OneByOne,
        }
    }

    #[test]
    fn an_absent_day_has_only_the_absence() {
        let absent = day(DayResult {
            check_in: Some(at(10)),
            late_minutes: 120,
            short_minutes: 480,
            unapproved_overtime_minutes: 30,
            ..result(DayStatus::Absent)
        });
        assert_eq!(rows(&absent), vec![Decidable::Absence]);
        assert!(
            absent.has_punch(),
            "the punch outside the allowed time is shown"
        );
    }

    /// T-0237: a day he was allowed to be away is an absence nobody has to answer.
    #[test]
    fn an_absence_allowed_for_the_whole_day_has_no_row_and_is_excused() {
        let allowed = day(DayResult {
            absence_excused: true,
            excused_minutes: 480,
            ..result(DayStatus::Absent)
        });
        assert_eq!(rows(&allowed), vec![]);
        assert_eq!(
            allowed.excused_minutes, 0,
            "the sheet counts days of it, not minutes"
        );
        assert!(allowed.value().absence_excused);
        // Taken back after the month was confirmed: the excuse it gave is gone, an excuse of HR stays.
        let policy = policy(SheetDeductionRule::None);
        let mut back = day(result(DayStatus::Absent));
        assert!(
            back.value_after(&policy, Some(&allowed.value()))
                .absence_excused
        );
        back.excuse_taken_back = true;
        assert!(
            !back
                .value_after(&policy, Some(&allowed.value()))
                .absence_excused
        );
    }

    #[test]
    fn a_missing_punch_hides_early_leave_and_short_hours_but_not_lateness() {
        let one = day(DayResult {
            check_in: Some(at(9)),
            missing_punch: true,
            late_minutes: 60,
            early_leave_minutes: 30,
            short_minutes: 240,
            ..result(DayStatus::Present)
        });
        assert_eq!(rows(&one), vec![Decidable::MissingPunch, Decidable::Policy]);
        assert_eq!(
            (one.late_minutes, one.early_leave_minutes, one.short_minutes),
            (60, 0, 0)
        );
    }

    /// T-0207: the request stands in the facts of the overtime row and of no other; without one the facts read
    /// and write as before.
    #[test]
    fn an_approved_request_is_a_fact_of_the_overtime_row_only() {
        let without = day(DayResult {
            unapproved_overtime_minutes: 120,
            ..result(DayStatus::Present)
        });
        assert_eq!(without.offered_minutes(), 120);
        let mut with = without.clone();
        with.overtime_requested_minutes = Some(90);
        assert_eq!(with.offered_minutes(), 90);
        let (before, after) = (
            without.facts(Decidable::Overtime),
            with.facts(Decidable::Overtime),
        );
        assert_ne!(before, after);
        assert_eq!(after.key(), format!("{}.r90", before.key()));
        assert_eq!(
            without.facts(Decidable::Policy),
            with.facts(Decidable::Policy)
        );
        let stored = serde_json::to_value(&before).unwrap();
        assert!(stored.get("requested").is_none());
        assert_eq!(serde_json::from_value::<Facts>(stored).unwrap(), before);
    }

    #[test]
    fn overtime_waits_unless_the_pattern_accepts_it() {
        let waiting = day(DayResult {
            unapproved_overtime_minutes: 90,
            ..result(DayStatus::Present)
        });
        assert_eq!(
            (
                waiting.overtime_minutes,
                waiting.overtime_accepted_by_pattern
            ),
            (90, false)
        );
        let accepted = day(DayResult {
            overtime_minutes: 45,
            ..result(DayStatus::Holiday)
        });
        assert_eq!(
            (
                accepted.overtime_minutes,
                accepted.overtime_accepted_by_pattern
            ),
            (45, true)
        );
        assert_eq!(rows(&accepted), vec![Decidable::Overtime]);
    }

    #[test]
    fn no_pattern_is_not_an_exempt_day_nor_a_day_of_an_hours_per_week_pattern() {
        let unscheduled = |shift_id: Option<Uuid>, exempt: bool| {
            SheetDay::from(&ComputedDay {
                date: date(),
                shift_id,
                leave_type_code: None,
                exact_late_minutes: 0,
                result: DayResult {
                    exempt,
                    ..result(DayStatus::NotScheduled)
                },
                with_absence: None,
                overtime_requested_minutes: None,
                planned_minutes: 0,
                deduction_exempt: false,
                excuse_taken_back: false,
            })
        };
        assert_eq!(rows(&unscheduled(None, false)), vec![Decidable::NoPattern]);
        assert_eq!(rows(&unscheduled(None, true)), vec![]);
        assert_eq!(rows(&unscheduled(Some(Uuid::nil()), false)), vec![]);
        for status in [
            DayStatus::Weekend,
            DayStatus::OnLeave,
            DayStatus::NotEmployed,
        ] {
            assert_eq!(rows(&day(result(status))), vec![]);
        }
    }

    #[test]
    fn facts_hold_what_the_row_is_about_and_nothing_else() {
        let before = day(DayResult {
            check_in: Some(at(9)),
            check_out: Some(at(19)),
            late_minutes: 60,
            unapproved_overtime_minutes: 120,
            ..result(DayStatus::Present)
        });
        // The overtime changed, the lateness did not.
        let mut after = before.clone();
        after.overtime_minutes = 60;
        assert_eq!(
            before.facts(Decidable::Policy).key(),
            after.facts(Decidable::Policy).key()
        );
        assert_ne!(
            before.facts(Decidable::Overtime).key(),
            after.facts(Decidable::Overtime).key()
        );
        // A new rounding step is not a new fact; another check-in is.
        let mut rounded = before.clone();
        rounded.late_minutes = 45;
        assert_eq!(
            before.facts(Decidable::Policy),
            rounded.facts(Decidable::Policy)
        );
        let mut moved = before.clone();
        moved.check_in = Some(at(10));
        for item in Decidable::ALL {
            assert_ne!(before.facts(item).key(), moved.facts(item).key());
        }
    }

    #[test]
    fn stored_facts_read_back_equal() {
        let facts = day(DayResult {
            check_in: Some(at(9)),
            missing_punch: true,
            ..result(DayStatus::Present)
        })
        .facts(Decidable::MissingPunch);
        let stored = serde_json::to_value(&facts).unwrap();
        assert!(stored.to_string().len() < 1024);
        assert_eq!(serde_json::from_value::<Facts>(stored).unwrap(), facts);
    }

    #[test]
    fn unset_and_none_deduct_nothing() {
        let short = day(DayResult {
            late_minutes: 20,
            early_leave_minutes: 30,
            short_minutes: 60,
            ..result(DayStatus::Present)
        });
        assert_eq!(
            short.deducted_minutes(&policy(SheetDeductionRule::Unset)),
            0
        );
        assert_eq!(short.deducted_minutes(&policy(SheetDeductionRule::None)), 0);
        assert_eq!(
            short.deducted_minutes(&policy(SheetDeductionRule::MinuteRate)),
            90
        );
    }

    #[test]
    fn every_decision_has_one_row_and_the_table_accepts_it() {
        use SheetDecisionCode::{
            Accepted, Confirmed, Excused, Kept, NotAWorkDay, NotWorked, Refused, Waived,
        };
        for (code, item, reason) in [
            (Confirmed, "ABSENCE", false),
            (Excused, "ABSENCE", true),
            (Kept, "MISSING_PUNCH", false),
            (NotWorked, "MISSING_PUNCH", true),
            (Accepted, "OVERTIME", false),
            (Refused, "OVERTIME", true),
            (NotAWorkDay, "NO_PATTERN", true),
            (Waived, "POLICY", true),
        ] {
            assert_eq!(code.item().db_value(), item);
            assert_eq!(code.needs_reason(), reason, "{code:?}");
            assert_eq!(Decidable::from_db(item), Some(code.item()));
        }
        assert_eq!(Decidable::from_db("OTHER"), None);
    }

    #[test]
    fn texts_are_trimmed_and_counted_in_characters() {
        assert_eq!(check_text(None, 3, 300), Ok(None));
        assert_eq!(check_text(Some("  "), 3, 300), Ok(None));
        assert_eq!(check_text(Some(" سبب "), 3, 300), Ok(Some("سبب")));
        assert_eq!(check_text(Some("ab"), 3, 300), Err(()));
        assert_eq!(check_text(Some(&"س".repeat(301)), 3, 300), Err(()));
    }
}
