//! The date window of a leave request (T-0254 S1): how many days before and after today its start date may lie.
//!
//! The company sets it (`leave.request_max_past_days`, `leave.request_max_future_days`; `-1` = no limit, the default);
//! a leave type version may replace either value (`request_max_past_days`, `request_max_future_days`: NULL = the
//! company's, `-1` = no limit for the type). The minimum notice of a type ([`crate::types::LeaveType::min_notice_days`])
//! is a separate rule and stays.
//!
//! A start outside the window is refused (400 `start_date` BEFORE_REQUEST_WINDOW / AFTER_REQUEST_WINDOW, the allowed
//! range in the message) unless the sender holds `leave.request.outside_window` with the employee in scope and gives a
//! reason; the reason goes into the request's audit entry. Nobody is assumed to hold that right: it follows the
//! company's roles.

use chrono::{Days, NaiveDate};
use kernel::{AppError, ErrorCode};
use tenancy::settings::{LeaveRequestWindow, REQUEST_WINDOW_NO_LIMIT};

use crate::field_error;
use crate::types::LeaveType;

/// The days a request of one type may start on, from a given today. `None` = no limit on that side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StartWindow {
    pub earliest: Option<NaiveDate>,
    pub latest: Option<NaiveDate>,
}

/// On which side a start date missed the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Miss {
    Before,
    After,
}

/// A type's own value replaces the company's: `None` = the company's, `-1` = no limit, `n >= 0` = n days.
fn days_of(own: Option<i32>, company: Option<i64>) -> Option<i64> {
    match own {
        None => company,
        Some(days) if i64::from(days) == REQUEST_WINDOW_NO_LIMIT => None,
        Some(days) => Some(i64::from(days)),
    }
}

/// The window of `leave_type` on `today` under the company's setting.
pub fn of(company: LeaveRequestWindow, leave_type: &LeaveType, today: NaiveDate) -> StartWindow {
    let shift = |days: Option<i64>, before: bool| {
        days.and_then(|days| u64::try_from(days).ok())
            .and_then(|days| {
                if before {
                    today.checked_sub_days(Days::new(days))
                } else {
                    today.checked_add_days(Days::new(days))
                }
            })
    };
    StartWindow {
        earliest: shift(
            days_of(leave_type.request_max_past_days, company.max_past_days),
            true,
        ),
        latest: shift(
            days_of(leave_type.request_max_future_days, company.max_future_days),
            false,
        ),
    }
}

impl StartWindow {
    /// `None` when `start` lies inside.
    pub fn miss(&self, start: NaiveDate) -> Option<Miss> {
        if self.earliest.is_some_and(|first| start < first) {
            Some(Miss::Before)
        } else if self.latest.is_some_and(|last| start > last) {
            Some(Miss::After)
        } else {
            None
        }
    }

    /// The 400 of a start that missed, with the allowed range in the message (dates only, no personal data).
    pub fn refusal(&self, miss: Miss) -> AppError {
        let bound =
            |day: Option<NaiveDate>, open: &str| day.map_or(open.to_owned(), |day| day.to_string());
        AppError {
            code: ErrorCode::ValidationFailed,
            message: format!(
                "The start date must be from {} to {}.",
                bound(self.earliest, "any earlier day"),
                bound(self.latest, "any later day"),
            ),
            details: vec![field_error(
                "start_date",
                match miss {
                    Miss::Before => "BEFORE_REQUEST_WINDOW",
                    Miss::After => "AFTER_REQUEST_WINDOW",
                },
            )],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn a_type_value_replaces_the_company_value() {
        assert_eq!(days_of(None, Some(30)), Some(30));
        assert_eq!(days_of(None, None), None);
        assert_eq!(days_of(Some(-1), Some(30)), None);
        assert_eq!(days_of(Some(0), None), Some(0));
        assert_eq!(days_of(Some(7), Some(30)), Some(7));
    }

    #[test]
    fn the_window_includes_both_ends() {
        let today = day(2026, 12, 26);
        let window = StartWindow {
            earliest: today.checked_sub_days(Days::new(5)),
            latest: today.checked_add_days(Days::new(60)),
        };
        assert_eq!(window.miss(day(2026, 12, 21)), None);
        assert_eq!(window.miss(day(2026, 12, 20)), Some(Miss::Before));
        assert_eq!(window.miss(day(2027, 2, 24)), None);
        assert_eq!(window.miss(day(2027, 2, 25)), Some(Miss::After));
        assert_eq!(StartWindow::default().miss(day(2000, 1, 1)), None);
    }

    #[test]
    fn the_refusal_names_the_range_and_the_side() {
        let window = StartWindow {
            earliest: Some(day(2026, 12, 21)),
            latest: None,
        };
        let error = window.refusal(Miss::Before);
        assert_eq!(error.code, ErrorCode::ValidationFailed);
        assert_eq!(
            error.message,
            "The start date must be from 2026-12-21 to any later day."
        );
        assert_eq!(error.details[0].field, "start_date");
        assert_eq!(error.details[0].code, "BEFORE_REQUEST_WINDOW");
    }
}
