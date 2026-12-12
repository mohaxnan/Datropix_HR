//! The legal deadlines of a violation case (card T-0142; ai-workspace/knowledge/saudi-labor-rules.md):
//! - the employee's statement window (R-DP-03, Art. 71): the company setting
//!   `discipline.statement_window_days` (default 5) calendar days after the recording day;
//! - the objection deadline (R-DP-06, Art. 72 as amended 2025): **30 days** after the day the
//!   employee was notified of the decision, official holidays not counted;
//! - the company's answer deadline (R-DP-06): **15 days** after the objection was submitted.
//!
//! "Official holidays" are the company's holiday list of the leave module (seeded with the Saudi
//! official holidays). Days are Asia/Riyadh civil days. The last day is allowed; the next is not.

use std::collections::BTreeSet;

use chrono::{DateTime, Days, NaiveDate, Utc};
use db::TenantTx;
use kernel::AppError;

/// Art. 72: days the employee has to object, official holidays not counted.
pub const OBJECTION_DAYS: u32 = 30;
/// Art. 72: days the company has to answer an objection in writing.
pub const ANSWER_DAYS: u64 = 15;
/// Upper bound of the calendar days the objection window can span (30 working days + holidays).
const OBJECTION_SPAN_DAYS: u64 = 120;

/// The Asia/Riyadh civil day of an instant.
pub fn riyadh_day(at: DateTime<Utc>) -> NaiveDate {
    approvals::saudi_date(at)
}

/// The last day of the statement window of a violation recorded on `recorded_on`.
pub fn statement_due_on(recorded_on: NaiveDate, window_days: u16) -> NaiveDate {
    recorded_on
        .checked_add_days(Days::new(u64::from(window_days)))
        .unwrap_or(recorded_on)
}

/// The last day the employee may object: `OBJECTION_DAYS` days after `notified_on` that are not in
/// `holidays` (pure).
pub fn objection_deadline(notified_on: NaiveDate, holidays: &BTreeSet<NaiveDate>) -> NaiveDate {
    let mut day = notified_on;
    let mut left = OBJECTION_DAYS;
    while left > 0 {
        let Some(next) = day.succ_opt() else {
            return day;
        };
        day = next;
        if !holidays.contains(&day) {
            left -= 1;
        }
    }
    day
}

/// Art. 69 (R-DP-04): days after the investigation ends within which the penalty must be imposed.
pub const DECISION_DAYS: u64 = 30;

/// The last day the penalty may be imposed: `DECISION_DAYS` after the investigation ends, i.e. the
/// later of the statement window end and the day the statement came (T-0142).
pub fn decision_due_on(statement_due_on: NaiveDate, statement_on: Option<NaiveDate>) -> NaiveDate {
    let ended = statement_on.map_or(statement_due_on, |s| s.max(statement_due_on));
    ended
        .checked_add_days(Days::new(DECISION_DAYS))
        .unwrap_or(ended)
}

/// The company's answer deadline of an objection submitted on `submitted_on`.
pub fn answer_due_on(submitted_on: NaiveDate) -> NaiveDate {
    submitted_on
        .checked_add_days(Days::new(ANSWER_DAYS))
        .unwrap_or(submitted_on)
}

/// The company's official holidays from `from` over the longest objection window.
pub async fn holidays_from(
    tx: &mut TenantTx,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<BTreeSet<NaiveDate>, AppError> {
    let end = to
        .checked_add_days(Days::new(OBJECTION_SPAN_DAYS))
        .unwrap_or(to);
    leave::holidays::official_between(tx, from, end).await
}

/// The objection deadline of a decision notified at `notified_at`, reading the holidays.
pub async fn objection_deadline_of(
    tx: &mut TenantTx,
    notified_at: DateTime<Utc>,
) -> Result<NaiveDate, AppError> {
    let day = riyadh_day(notified_at);
    let holidays = holidays_from(tx, day, day).await?;
    Ok(objection_deadline(day, &holidays))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn thirty_days_without_holidays() {
        assert_eq!(
            objection_deadline(day(2026, 12, 1), &BTreeSet::new()),
            day(2026, 12, 31)
        );
        // Weekends count: only official holidays are skipped.
        assert_eq!(
            objection_deadline(day(2027, 1, 31), &BTreeSet::new()),
            day(2027, 3, 2)
        );
    }

    #[test]
    fn official_holidays_are_not_counted() {
        // Three holidays inside the window push the deadline three days later.
        let holidays: BTreeSet<NaiveDate> = [day(2026, 12, 5), day(2026, 12, 6), day(2026, 12, 20)]
            .into_iter()
            .collect();
        assert_eq!(
            objection_deadline(day(2026, 12, 1), &holidays),
            day(2027, 1, 3)
        );
        // A holiday on the notification day itself changes nothing (counting starts the next day).
        let on_notice: BTreeSet<NaiveDate> = [day(2026, 12, 1)].into_iter().collect();
        assert_eq!(
            objection_deadline(day(2026, 12, 1), &on_notice),
            day(2026, 12, 31)
        );
        // A holiday on what would be the last day moves the deadline past it.
        let on_last: BTreeSet<NaiveDate> = [day(2026, 12, 31)].into_iter().collect();
        assert_eq!(
            objection_deadline(day(2026, 12, 1), &on_last),
            day(2027, 1, 1)
        );
    }

    #[test]
    fn answer_and_statement_windows() {
        assert_eq!(answer_due_on(day(2026, 12, 20)), day(2027, 1, 4));
        assert_eq!(statement_due_on(day(2026, 12, 12), 5), day(2026, 12, 17));
        assert_eq!(statement_due_on(day(2026, 12, 12), 1), day(2026, 12, 13));
        // 30 days after the window end, or after a statement that came later.
        assert_eq!(decision_due_on(day(2026, 12, 16), None), day(2027, 1, 15));
        assert_eq!(
            decision_due_on(day(2026, 12, 16), Some(day(2026, 12, 12))),
            day(2027, 1, 15)
        );
        assert_eq!(
            decision_due_on(day(2026, 12, 16), Some(day(2026, 12, 20))),
            day(2027, 1, 19)
        );
    }

    #[test]
    fn riyadh_day_is_utc_plus_three() {
        let late = DateTime::parse_from_rfc3339("2026-12-12T21:30:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(riyadh_day(late), day(2026, 12, 13));
    }
}
