//! The pure part of the differences (T-0149 part 2b, spec ux/15 §7): what a closed day is worth to
//! payroll, whether a late fact changed that, and which earlier answers still hold. No database.

use chrono::NaiveDate;
use kernel::Timestamp;
use tenancy::settings::{SheetDeductionRule, SheetPolicy};

use uuid::Uuid;

use super::SheetDayValue;
use super::days::SheetDay;
use crate::compute::DayStatus;
use crate::overtime_request::{answer_holds, offered};
use crate::{LeaveMask, LeaveSpan};

/// A whole day's wage in basis points.
const WHOLE_DAY: i32 = 10_000;

/// What payroll reads of a day. Two days with the same effect pay the same, so a late fact that
/// keeps it (a better check-in on a punctual day) is no difference.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Effect {
    /// A day to deduct.
    pub absent: bool,
    /// Settled as not worked, whatever the policy takes for it: a pay group may take the day where the company does not, and
    /// the sheet does not know pay groups (T-0280).
    pub not_worked: bool,
    pub leave: Option<String>,
    /// Late, early-leave and short minutes that the policy deducts and nobody waived.
    pub deducted: [i64; 3],
    pub accepted: i64,
    /// Overtime nobody decided yet.
    pub waiting: i64,
}

impl Effect {
    /// More is deducted, or less overtime is paid, than `before`. `leave` = the share of the wage (basis points)
    /// the leave on the day costs, `before` and now; 0 without one.
    pub fn against(&self, before: &Effect, leave: (i32, i32)) -> bool {
        let lost = |effect: &Effect, leave: i32| {
            if effect.absent || effect.not_worked {
                WHOLE_DAY
            } else {
                leave
            }
        };
        let (was, is) = (lost(before, leave.0), lost(self, leave.1));
        let minutes = |effect: &Effect| effect.deducted.iter().sum::<i64>();
        is > was
            || (is == was && minutes(self) > minutes(before))
            || self.accepted + self.waiting < before.accepted
    }
}

impl SheetDayValue {
    /// The whole day is taken for its missing punch, so its minutes are not (T-0280).
    pub fn takes_the_day(&self, policy: &SheetPolicy) -> bool {
        self.missing_punch_not_worked
            && !self.deduction_exempt
            && policy.missing_punch_deduction == SheetDeductionRule::DayRate
    }

    pub fn effect(&self, policy: &SheetPolicy) -> Effect {
        let free = self.minutes_waived || self.deduction_exempt || self.takes_the_day(policy);
        let counted = |rule: SheetDeductionRule, minutes: i64| {
            if rule == SheetDeductionRule::MinuteRate && !free {
                minutes
            } else {
                0
            }
        };
        Effect {
            absent: self.status == DayStatus::Absent
                && !self.absence_excused
                && !self.deduction_exempt,
            not_worked: self.missing_punch_not_worked && !self.deduction_exempt,
            leave: (self.status == DayStatus::OnLeave)
                .then(|| self.leave_type_code.clone())
                .flatten(),
            deducted: [
                counted(policy.late_deduction, self.late_minutes),
                counted(policy.early_leave_deduction, self.early_leave_minutes),
                counted(policy.short_hours_deduction, self.short_minutes),
            ],
            accepted: self.overtime_accepted_minutes,
            waiting: self.overtime_waiting_minutes,
        }
    }

    /// A day of leave of type `code` and nothing else.
    pub fn on_leave(code: &str) -> SheetDayValue {
        SheetDayValue {
            status: DayStatus::OnLeave,
            leave_type_code: Some(code.to_owned()),
            check_in: None,
            check_out: None,
            missing_punch: false,
            missing_punch_not_worked: false,
            deduction_exempt: false,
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
        }
    }

    /// What a salary that took nothing of attendance took for this day: the leave of `leaves` (one person's) on it, None = it paid the day
    /// in full. A holiday and a day outside the employment are no day of a leave (T-0288 S2d).
    pub fn leave_alone(&self, date: NaiveDate, leaves: &[LeaveSpan]) -> Option<SheetDayValue> {
        if matches!(self.status, DayStatus::Holiday | DayStatus::NotEmployed) {
            return None;
        }
        let on = leaves
            .iter()
            .filter(|leave| leave.start <= date && date <= leave.end);
        // Two halves of one date: the one the sheet names, when it names one.
        let mut codes: Vec<&str> = on.map(|leave| leave.leave_type_code.as_str()).collect();
        codes.sort_by_key(|code| self.leave_type_code.as_deref() != Some(*code));
        codes.first().map(|code| SheetDayValue::on_leave(code))
    }

    fn minutes(&self) -> [i64; 3] {
        [
            self.late_minutes,
            self.early_leave_minutes,
            self.short_minutes,
        ]
    }

    /// The text a client sends back with a decision on the difference.
    pub fn key(&self) -> String {
        let side =
            |at: Option<Timestamp>| at.map_or(0, |at| at.as_datetime().timestamp()).to_string();
        let mut key = format!(
            "{:?}.{}.{}.{}.{}{}{}.{}.{}.{}.{}.{}.{}",
            self.status,
            self.leave_type_code.as_deref().unwrap_or(""),
            side(self.check_in),
            side(self.check_out),
            u8::from(self.missing_punch),
            u8::from(self.absence_excused),
            u8::from(self.minutes_waived),
            self.late_minutes,
            self.early_leave_minutes,
            self.short_minutes,
            self.overtime_accepted_minutes,
            self.overtime_refused_minutes,
            self.overtime_waiting_minutes
        );
        if let Some(requested) = self.overtime_requested_minutes {
            key.push_str(&format!(".r{requested}"));
        }
        if self.missing_punch_not_worked {
            key.push_str(".n");
        }
        if self.deduction_exempt {
            key.push_str(".d");
        }
        key
    }

    /// The value as a reader sees it (T-0247): a leave of a type he may not see shows as `private`.
    pub fn masked(&self, employee: Uuid, mask: &LeaveMask) -> SheetDayValue {
        SheetDayValue {
            leave_type_code: mask.shown_owned(employee, self.leave_type_code.as_deref()),
            ..self.clone()
        }
    }

    /// The answer on the overtime that waited: `minutes` of it are accepted and the rest is refused.
    pub fn accept_overtime(&mut self, minutes: i64) {
        self.overtime_accepted_minutes += minutes;
        self.overtime_refused_minutes += self.overtime_waiting_minutes - minutes;
        self.overtime_waiting_minutes = 0;
    }

    /// [`Self::key`] for a reader who may not learn the kind of a leave. [`Self::key_matches`] takes it back.
    pub fn key_without_leave(&self) -> String {
        SheetDayValue {
            leave_type_code: self
                .leave_type_code
                .as_ref()
                .map(|_| LeaveMask::PRIVATE.to_owned()),
            ..self.clone()
        }
        .key()
    }

    /// A key a client sent back is this value's: the real one, or the one a reader outside the circle of a
    /// private leave type got ([`Self::masked`]).
    pub fn key_matches(&self, key: &str) -> bool {
        self.key() == key || self.key_without_leave() == key
    }

    /// The waiting overtime HR is offered to accept: the smaller of the approved and the worked minutes (T-0207).
    pub fn offered_minutes(&self) -> i64 {
        offered(
            self.overtime_requested_minutes,
            self.overtime_waiting_minutes,
        )
    }
}

impl SheetDay {
    /// The day without any decision: overtime waits unless the pattern accepts it.
    pub fn value(&self) -> SheetDayValue {
        let by_pattern = self.overtime_accepted_by_pattern;
        SheetDayValue {
            status: self.status,
            leave_type_code: self.leave_type_code.clone(),
            check_in: self.check_in.map(Timestamp::from_datetime),
            check_out: self.check_out.map(Timestamp::from_datetime),
            missing_punch: self.missing_punch,
            missing_punch_not_worked: false,
            absence_excused: self.absence_excused,
            minutes_waived: false,
            late_minutes: self.late_minutes,
            early_leave_minutes: self.early_leave_minutes,
            short_minutes: self.short_minutes,
            overtime_accepted_minutes: if by_pattern { self.overtime_minutes } else { 0 },
            overtime_refused_minutes: 0,
            overtime_waiting_minutes: if by_pattern { 0 } else { self.overtime_minutes },
            excused_minutes: self.excused_minutes,
            overtime_requested_minutes: self.overtime_requested_minutes,
            deduction_exempt: self.deduction_exempt,
        }
    }

    /// The day as it is now, judged with the policy of the confirmed sheet. An answer given on the
    /// day `before` still holds while what it was about is the same.
    pub fn value_after(
        &self,
        policy: &SheetPolicy,
        before: Option<&SheetDayValue>,
    ) -> SheetDayValue {
        let mut value = self.value();
        if policy.late_rounding_minutes > 0 {
            value.late_minutes =
                self.exact_late_minutes - self.exact_late_minutes % policy.late_rounding_minutes;
        } else {
            value.late_minutes = self.exact_late_minutes;
        }
        let Some(before) = before else {
            return value;
        };
        value.absence_excused |=
            value.status == DayStatus::Absent && before.absence_excused && !self.excuse_taken_back;
        value.minutes_waived = before.minutes_waived && before.minutes() == value.minutes();
        value.missing_punch_not_worked = before.missing_punch_not_worked
            && self.may_be_not_worked()
            && (before.check_in, before.check_out) == (value.check_in, value.check_out);
        let decided = before.overtime_accepted_minutes + before.overtime_refused_minutes;
        let requested = (
            before.overtime_requested_minutes,
            self.overtime_requested_minutes,
        );
        let holds = answer_holds(
            requested,
            before.overtime_accepted_minutes,
            self.overtime_minutes,
        );
        if self.overtime_minutes > 0 && decided == self.overtime_minutes && holds {
            value.overtime_accepted_minutes = before.overtime_accepted_minutes;
            value.overtime_refused_minutes = before.overtime_refused_minutes;
            value.overtime_waiting_minutes = 0;
        }
        value
    }
}

/// `value` with the short minutes of a week that was judged again, and nothing else changed.
pub fn with_short(value: &SheetDayValue, short_minutes: i64) -> SheetDayValue {
    let mut value = value.clone();
    let short_minutes = if value.status == DayStatus::Absent {
        0
    } else {
        short_minutes
    };
    if value.short_minutes != short_minutes {
        value.short_minutes = short_minutes;
        value.minutes_waived = false;
    }
    value
}

#[cfg(test)]
pub(super) mod tests {
    use chrono::{NaiveDate, TimeZone, Utc};
    use tenancy::settings::{
        SheetAttendanceSource, SheetDifferenceRecovery, SheetOpenExceptionsRule,
    };

    use super::*;

    pub(in crate::sheet) fn policy(rule: SheetDeductionRule, rounding: i64) -> SheetPolicy {
        SheetPolicy {
            attendance_source: SheetAttendanceSource::ConfirmedSheet,
            late_deduction: rule,
            late_allowance_minutes: 0,
            late_rounding_minutes: rounding,
            early_leave_deduction: rule,
            short_hours_deduction: rule,
            missing_punch_deduction: SheetDeductionRule::Unset,
            open_exceptions: SheetOpenExceptionsRule::Warn,
            close_day: None,
            difference_recovery: SheetDifferenceRecovery::OneByOne,
        }
    }

    fn day(status: DayStatus) -> SheetDay {
        SheetDay {
            date: NaiveDate::from_ymd_opt(2026, 11, 8).unwrap(),
            status,
            shift_id: None,
            leave_type_code: None,
            check_in: None,
            check_out: None,
            missing_punch: false,
            no_pattern: false,
            worked_minutes: 0,
            planned_minutes: 0,
            late_minutes: 0,
            exact_late_minutes: 0,
            early_leave_minutes: 0,
            short_minutes: 0,
            overtime_minutes: 0,
            overtime_accepted_by_pattern: false,
            over_cap_minutes: 0,
            excused_minutes: 0,
            overtime_requested_minutes: None,
            deduction_exempt: false,
            punch_exempt: false,
            absence_excused: false,
            excuse_taken_back: false,
        }
    }

    /// T-0280: the answer "not worked" holds while the punches are the same, and is worth a day.
    #[test]
    fn a_missing_punch_settled_as_not_worked_is_a_day_until_the_punch_comes() {
        let mut policy = policy(SheetDeductionRule::MinuteRate, 0);
        policy.missing_punch_deduction = SheetDeductionRule::DayRate;
        let mut open = day(DayStatus::Present);
        (
            open.missing_punch,
            open.late_minutes,
            open.exact_late_minutes,
        ) = (true, 20, 20);
        open.check_in = Some(chrono::DateTime::UNIX_EPOCH);
        let mut settled = open.value();
        settled.missing_punch_not_worked = true;
        assert_ne!(settled.key(), open.value().key());
        let (before, was_open) = (settled.effect(&policy), open.value().effect(&policy));
        assert_eq!((before.deducted, was_open.deducted), ([0; 3], [20, 0, 0]));
        assert!(before.against(&was_open, (0, 0)));
        assert_eq!(open.value_after(&policy, Some(&settled)), settled);
        let mut complete = open.clone();
        complete.missing_punch = false;
        complete.check_out = Some(chrono::DateTime::UNIX_EPOCH + chrono::Duration::hours(8));
        let after = complete.value_after(&policy, Some(&settled));
        assert!(!after.missing_punch_not_worked);
        assert!(!after.effect(&policy).against(&before, (0, 0)));
        open.status = DayStatus::Absent;
        assert!(!open.may_be_not_worked());
    }

    /// T-0247: a reader outside the circle gets the day with `private`, and the key he got decides it as the real one.
    #[test]
    fn a_masked_day_hides_the_type_and_keeps_its_key_valid() {
        let employee = Uuid::nil();
        let mut leave = day(DayStatus::OnLeave);
        leave.leave_type_code = Some("iddah".into());
        let real = leave.value();
        let mask = LeaveMask::hiding([(employee, "iddah".to_owned())]);
        let shown = real.masked(employee, &mask);
        assert_eq!(shown.leave_type_code.as_deref(), Some("private"));
        assert!(!shown.key().contains("iddah"));
        assert!(real.key_matches(&shown.key()) && real.key_matches(&real.key()));
        let other = Uuid::from_u128(1);
        assert_eq!(
            real.masked(other, &mask),
            real,
            "another person's iddah is not hidden by this mask"
        );
        let mut annual = real.clone();
        annual.leave_type_code = Some("annual".into());
        assert!(
            !annual.key_matches(&real.key()),
            "a changed type is a changed day"
        );
        let present = day(DayStatus::Present).value();
        assert!(!present.key_matches(&shown.key()));
    }

    #[test]
    fn only_what_pays_is_a_difference() {
        let rate = policy(SheetDeductionRule::MinuteRate, 0);
        let mut on_time = day(DayStatus::Present);
        on_time.check_in = Some(Utc.with_ymd_and_hms(2026, 11, 8, 5, 0, 0).unwrap());
        let before = on_time.value();
        let mut earlier = on_time.clone();
        earlier.check_in = Some(Utc.with_ymd_and_hms(2026, 11, 8, 4, 50, 0).unwrap());
        let after = earlier.value_after(&rate, Some(&before));
        assert_ne!(after.key(), before.key());
        assert_eq!(after.effect(&rate), before.effect(&rate));
        // Present, weekend, holiday and an excused absence all pay the day.
        for status in [
            DayStatus::Weekend,
            DayStatus::Holiday,
            DayStatus::NotScheduled,
        ] {
            assert_eq!(day(status).value().effect(&rate), Effect::default());
        }
        let absent = day(DayStatus::Absent).value();
        assert!(absent.effect(&rate).absent);
        assert!(absent.effect(&rate).against(&before.effect(&rate), (0, 0)));
        // A leave on a day that was paid: what it costs decides. One in place of an absence never costs more.
        let mut leave = day(DayStatus::OnLeave);
        leave.leave_type_code = Some("unpaid".into());
        let leave = leave.value().effect(&rate);
        for (share, against) in [(0, false), (2_500, true), (10_000, true)] {
            assert_eq!(leave.against(&before.effect(&rate), (0, share)), against);
            assert!(!leave.against(&absent.effect(&rate), (0, share)));
            assert!(!before.effect(&rate).against(&leave, (share, 0)));
        }
        assert!(!before.effect(&rate).against(&absent.effect(&rate), (0, 0)));
    }

    #[test]
    fn minutes_count_only_where_the_policy_deducts_them() {
        let mut late = day(DayStatus::Present);
        late.late_minutes = 45;
        late.exact_late_minutes = 47;
        let value = late.value_after(&policy(SheetDeductionRule::MinuteRate, 15), None);
        assert_eq!(value.late_minutes, 45, "the policy of the sheet rounds");
        let exact = late.value_after(&policy(SheetDeductionRule::None, 0), None);
        assert_eq!(exact.late_minutes, 47);
        assert_eq!(
            exact.effect(&policy(SheetDeductionRule::None, 0)),
            Effect::default()
        );
        assert_eq!(
            exact
                .effect(&policy(SheetDeductionRule::MinuteRate, 0))
                .deducted,
            [47, 0, 0]
        );
    }

    #[test]
    fn an_earlier_answer_holds_while_its_facts_hold() {
        let rate = policy(SheetDeductionRule::MinuteRate, 0);
        let mut absent = day(DayStatus::Absent).value();
        absent.absence_excused = true;
        assert!(
            day(DayStatus::Absent)
                .value_after(&rate, Some(&absent))
                .absence_excused
        );
        assert!(
            !day(DayStatus::Present)
                .value_after(&rate, Some(&absent))
                .absence_excused
        );

        let mut worked = day(DayStatus::Present);
        worked.overtime_minutes = 90;
        worked.exact_late_minutes = 20;
        worked.late_minutes = 20;
        let mut before = worked.value();
        assert_eq!(before.overtime_waiting_minutes, 90);
        before.overtime_waiting_minutes = 0;
        before.overtime_accepted_minutes = 60;
        before.overtime_refused_minutes = 30;
        before.minutes_waived = true;
        let same = worked.value_after(&rate, Some(&before));
        assert_eq!(same, before);
        // Another total or another lateness asks again.
        worked.overtime_minutes = 120;
        worked.exact_late_minutes = 30;
        let after = worked.value_after(&rate, Some(&before));
        assert_eq!(
            (
                after.overtime_accepted_minutes,
                after.overtime_waiting_minutes
            ),
            (0, 120)
        );
        assert!(!after.minutes_waived);
        assert_eq!(after.effect(&rate).deducted, [30, 0, 0]);
    }

    /// T-0207: an answer on overtime is asked again when its request came or went, and only then.
    #[test]
    fn an_answer_on_overtime_follows_its_request() {
        let rule = policy(SheetDeductionRule::None, 0);
        let mut worked = day(DayStatus::Present);
        worked.overtime_minutes = 120;
        worked.overtime_requested_minutes = Some(60);
        let mut before = worked.value();
        assert_eq!(before.offered_minutes(), 60);
        before.overtime_waiting_minutes = 0;
        before.overtime_accepted_minutes = 60;
        before.overtime_refused_minutes = 60;
        assert_eq!(worked.value_after(&rule, Some(&before)), before);
        // Taken back: the hour waits for HR again.
        worked.overtime_requested_minutes = None;
        let after = worked.value_after(&rule, Some(&before));
        assert_eq!(
            (
                after.overtime_accepted_minutes,
                after.overtime_waiting_minutes
            ),
            (0, 120)
        );
        assert_ne!(after.effect(&rule), before.effect(&rule));
        // A pattern that accepts by itself pays the same either way.
        let mut paid = day(DayStatus::Present);
        paid.overtime_minutes = 120;
        paid.overtime_accepted_by_pattern = true;
        paid.overtime_requested_minutes = Some(60);
        let before = paid.value();
        paid.overtime_requested_minutes = None;
        let after = paid.value_after(&rule, Some(&before));
        assert_eq!(after.effect(&rule), before.effect(&rule));
        // A day stored before there were requests reads without one.
        let mut stored = serde_json::to_value(&after).unwrap();
        stored
            .as_object_mut()
            .unwrap()
            .remove("overtime_requested_minutes");
        assert_eq!(
            serde_json::from_value::<SheetDayValue>(stored).unwrap(),
            after
        );
    }

    #[test]
    fn less_accepted_overtime_is_against_the_employee() {
        let rule = policy(SheetDeductionRule::None, 0);
        let mut before = day(DayStatus::Present).value();
        before.overtime_accepted_minutes = 60;
        let after = day(DayStatus::Present).value();
        assert!(after.effect(&rule).against(&before.effect(&rule), (0, 0)));
        // It still waits: nobody took it away yet.
        let mut waits = after.clone();
        waits.overtime_waiting_minutes = 90;
        assert!(!waits.effect(&rule).against(&before.effect(&rule), (0, 0)));
    }

    #[test]
    fn a_week_judged_again_changes_the_short_minutes_only() {
        let value = day(DayStatus::Present).value();
        let short = with_short(&value, 120);
        assert_eq!(short.short_minutes, 120);
        assert_eq!(with_short(&short, 0), value);
        assert_eq!(
            with_short(&day(DayStatus::Absent).value(), 120).short_minutes,
            0
        );
    }

    #[test]
    fn the_stored_day_reads_back_and_fits() {
        let mut full = day(DayStatus::OnLeave);
        full.leave_type_code = Some("a".repeat(64));
        full.check_in = Some(Utc.with_ymd_and_hms(2026, 11, 8, 5, 0, 0).unwrap());
        full.check_out = full.check_in;
        let value = full.value();
        let stored = serde_json::to_value(&value).unwrap();
        assert!(stored.to_string().len() + 50 < 1024);
        assert_eq!(
            serde_json::from_value::<SheetDayValue>(stored).unwrap(),
            value
        );
    }
}
