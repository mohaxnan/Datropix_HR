//! The event a leave belongs to (card T-0178 R1–R6): the date of a death, a birth (expected or real), a marriage or an
//! exam, sent with the request as `event_date`. [`check_dates`] holds the rules of one request alone; [`check_related`]
//! the rules that read the employee's other leaves of the same birth or death (the maternity limit and the mandatory
//! weeks after the birth, the unpaid extensions that follow a leave, newborn care right after maternity).
//!
//! The numbers and the product readings of the open legal questions are the constants of [`crate::law`].

use chrono::{Days, NaiveDate};
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::law::{
    self, EventRule, MATERNITY_DAYS, MATERNITY_EARLIEST_BEFORE_DAYS,
    MATERNITY_MANDATORY_AFTER_DAYS, SAME_BIRTH_DAYS, codes,
};
use crate::{invalid, query_failed};

/// The latest event date a request may carry: one year after its start (the DB check of `leave_requests`).
const LATEST_EVENT_AFTER_START: u64 = 366;

/// A refused request: the field and the code of the error.
pub type Refusal = (&'static str, &'static str);

/// The rules of one request alone (R1, R2, the earliest start of R3):
/// - an event date missing where the type needs it: `event_date` REQUIRED; more than a year after the start:
///   OUT_OF_RANGE. A type without an event rule keeps a date sent with it and checks nothing else: the version in
///   force on an earlier start date may be one from before the type had a rule (`ensure_setup`);
/// - a type that needs the date starts on or after it (`start_date` BEFORE_EVENT); maternity at the earliest 4 weeks
///   before the expected birth (`start_date` TOO_EARLY); an Iddah leave on the day of the death
///   (`start_date` NOT_EVENT_DATE, Art. 160 counts from the death);
/// - a type with a window ends within it (`end_date` OUTSIDE_EVENT_WINDOW; paternity: the 7 days from the birth).
pub fn check_dates(
    code: &str,
    rule: EventRule,
    window_days: Option<i32>,
    event: Option<NaiveDate>,
    start: NaiveDate,
    end: NaiveDate,
) -> Result<(), Refusal> {
    let Some(event) = event else {
        return match rule {
            EventRule::Required => Err(("event_date", "REQUIRED")),
            EventRule::Optional | EventRule::None => Ok(()),
        };
    };
    if start
        .checked_add_days(Days::new(LATEST_EVENT_AFTER_START))
        .is_some_and(|latest| event > latest)
    {
        return Err(("event_date", "OUT_OF_RANGE"));
    }
    if rule == EventRule::Required {
        match code {
            codes::MATERNITY => {
                if (event - start).num_days() > MATERNITY_EARLIEST_BEFORE_DAYS {
                    return Err(("start_date", "TOO_EARLY"));
                }
            }
            codes::IDDAH | codes::IDDAH_SHORT => {
                if start != event {
                    return Err(("start_date", "NOT_EVENT_DATE"));
                }
            }
            _ => {
                if start < event {
                    return Err(("start_date", "BEFORE_EVENT"));
                }
            }
        }
    }
    if let Some(window) = window_days
        && (end - event).num_days() >= i64::from(window)
    {
        return Err(("end_date", "OUTSIDE_EVENT_WINDOW"));
    }
    Ok(())
}

/// One PENDING or APPROVED leave of the employee that belongs to a birth or a death.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Related {
    pub code: String,
    pub event: NaiveDate,
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub days: i64,
}

/// The codes [`related_refusal`] reads.
const FAMILY: &[&str] = &[
    codes::MATERNITY,
    codes::MATERNITY_UNPAID,
    codes::NEWBORN_CARE,
    codes::NEWBORN_CARE_UNPAID,
    codes::IDDAH,
];

/// The rules that read the employee's other leaves (R3 limit and mandatory weeks, R4, R5, `iddah_unpaid`). `others`
/// are her PENDING and APPROVED leaves with an event date; `days` the counted days of the new request.
pub fn related_refusal(
    code: &str,
    event: NaiveDate,
    start: NaiveDate,
    end: NaiveDate,
    days: i64,
    others: &[Related],
) -> Option<Refusal> {
    let same_birth = |one: &&Related| (one.event - event).num_days().abs() <= SAME_BIRTH_DAYS;
    let of = |wanted: &'static str| others.iter().filter(move |one| one.code == wanted);
    // The day after the last of `previous`, or the refusal when there is none.
    let follows = |previous: Vec<&Related>, missing: &'static str| -> Option<Refusal> {
        let Some(last) = previous.iter().map(|one| one.end).max() else {
            return Some(("event_date", missing));
        };
        (last.succ_opt() != Some(start)).then_some(("start_date", "NOT_AFTER_PREVIOUS"))
    };
    match code {
        codes::MATERNITY => {
            // Per birth, not per exact date: the expected date is replaced by the real one later (T-0248 q592-1).
            let same: Vec<&Related> = of(codes::MATERNITY).filter(same_birth).collect();
            if same.iter().map(|one| one.days).sum::<i64>() + days > i64::from(MATERNITY_DAYS) {
                return Some(("end_date", "ABOVE_MAX_DAYS"));
            }
            let last = same.iter().map(|one| one.end).fold(end, NaiveDate::max);
            ((last - event).num_days() < MATERNITY_MANDATORY_AFTER_DAYS - 1)
                .then_some(("end_date", "MANDATORY_AFTER_BIRTH"))
        }
        codes::MATERNITY_UNPAID => {
            let maternity: Vec<&Related> = of(codes::MATERNITY).filter(same_birth).collect();
            if maternity.is_empty() {
                return Some(("event_date", "NO_MATERNITY"));
            }
            let paid: i64 = maternity
                .iter()
                .map(|one| law::days_from(event, one.start, one.end))
                .sum();
            let held: i64 = of(codes::MATERNITY_UNPAID)
                .filter(same_birth)
                .map(|one| one.days)
                .sum();
            (held + days > law::maternity_extension_cap(paid))
                .then_some(("end_date", "ABOVE_MAX_DAYS"))
        }
        codes::NEWBORN_CARE => {
            let maternity: Vec<&Related> = of(codes::MATERNITY).filter(same_birth).collect();
            if maternity.is_empty() {
                return Some(("event_date", "NO_MATERNITY"));
            }
            let mut previous = maternity;
            previous.extend(of(codes::MATERNITY_UNPAID).filter(same_birth));
            follows(previous, "NO_MATERNITY")
        }
        codes::NEWBORN_CARE_UNPAID => follows(
            of(codes::NEWBORN_CARE).filter(same_birth).collect(),
            "NO_PREVIOUS_LEAVE",
        ),
        codes::IDDAH_UNPAID => follows(
            of(codes::IDDAH).filter(|one| one.event == event).collect(),
            "NO_PREVIOUS_LEAVE",
        ),
        _ => None,
    }
}

/// [`related_refusal`] with the employee's leaves read from the database (inside the submit lock of the employee),
/// without `except`: the leave that is changed (T-0153).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn check_related(
    tx: &mut TenantTx,
    employee_id: Uuid,
    code: &str,
    event: NaiveDate,
    start: NaiveDate,
    end: NaiveDate,
    days: i64,
    except: Option<Uuid>,
) -> Result<(), AppError> {
    if !matches!(
        code,
        codes::MATERNITY
            | codes::MATERNITY_UNPAID
            | codes::NEWBORN_CARE
            | codes::NEWBORN_CARE_UNPAID
            | codes::IDDAH_UNPAID
    ) {
        return Ok(());
    }
    let rows: Vec<(String, NaiveDate, NaiveDate, NaiveDate, i32)> = sqlx::query_as(
        "SELECT leave_type_code, event_date, start_date, end_date, days FROM leave_requests \
         WHERE tenant_id = $1 AND employee_id = $2 AND status IN ('PENDING', 'APPROVED') \
           AND event_date IS NOT NULL AND leave_type_code = ANY($3) AND id IS DISTINCT FROM $4",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(FAMILY)
    .bind(except)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the leaves of one event"))?;
    let others: Vec<Related> = rows
        .into_iter()
        .map(|(code, event, start, end, days)| Related {
            code,
            event,
            start,
            end,
            days: i64::from(days),
        })
        .collect();
    match related_refusal(code, event, start, end, days, &others) {
        Some((field, error)) => Err(invalid(field, error)),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn plus(day: NaiveDate, days: i64) -> NaiveDate {
        day + chrono::Duration::days(days)
    }

    fn leave(code: &str, event: NaiveDate, start: NaiveDate, end: NaiveDate) -> Related {
        Related {
            code: code.into(),
            event,
            start,
            end,
            days: law::calendar_days(start, end),
        }
    }

    #[test]
    fn a_required_event_date_is_asked_for_and_an_unexpected_one_refused() {
        let day = date(2026, 9, 1);
        let check = |code, rule, event| check_dates(code, rule, None, event, day, day);
        assert_eq!(
            check("bereavement", EventRule::Required, None),
            Err(("event_date", "REQUIRED"))
        );
        assert_eq!(check("marriage", EventRule::Optional, None), Ok(()));
        assert_eq!(check("annual", EventRule::None, Some(plus(day, 3))), Ok(()));
        assert_eq!(
            check("exam", EventRule::Optional, Some(plus(day, 367))),
            Err(("event_date", "OUT_OF_RANGE"))
        );
        // An optional date only describes the leave: the start may lie before it (a wedding after the first day off).
        assert_eq!(
            check("marriage", EventRule::Optional, Some(plus(day, 3))),
            Ok(())
        );
    }

    #[test]
    fn a_leave_of_a_death_starts_on_or_after_it() {
        let death = date(2026, 9, 1);
        assert_eq!(
            check_dates(
                "bereavement",
                EventRule::Required,
                None,
                Some(death),
                plus(death, -1),
                death
            ),
            Err(("start_date", "BEFORE_EVENT"))
        );
        // Q-L2: a late start is not lost (no window).
        assert_eq!(
            check_dates(
                "bereavement",
                EventRule::Required,
                None,
                Some(death),
                plus(death, 20),
                plus(death, 24)
            ),
            Ok(())
        );
    }

    #[test]
    fn tc_ol_02_a_brother_dies_on_a_tuesday() {
        // Brother dies Tue 2026-09-01: 3 paid days from the event, 09-01 to 09-03 (Fri / Sat weekend).
        let death = date(2026, 9, 1);
        let end = date(2026, 9, 3);
        assert_eq!(
            check_dates(
                "bereavement_sibling",
                EventRule::Required,
                None,
                Some(death),
                death,
                end
            ),
            Ok(())
        );
        let days = law::working_days(death, end, &[5, 6], &std::collections::BTreeSet::new());
        assert_eq!(days, 3);
        let sibling = law::statutory("bereavement_sibling").unwrap();
        assert_eq!(
            (sibling.max_days, sibling.pay_bp),
            (Some(3), law::FULL_PAY_BP)
        );
    }

    #[test]
    fn paternity_lies_within_the_seven_days_from_the_birth() {
        let birth = date(2026, 3, 10);
        let check = |start, end| {
            check_dates(
                "paternity",
                EventRule::Required,
                Some(7),
                Some(birth),
                start,
                end,
            )
        };
        assert_eq!(check(birth, plus(birth, 6)), Ok(()));
        assert_eq!(check(plus(birth, 4), plus(birth, 6)), Ok(()));
        assert_eq!(
            check(plus(birth, 5), plus(birth, 7)),
            Err(("end_date", "OUTSIDE_EVENT_WINDOW"))
        );
        assert_eq!(
            check(plus(birth, -1), plus(birth, 1)),
            Err(("start_date", "BEFORE_EVENT"))
        );
    }

    #[test]
    fn maternity_starts_at_the_earliest_four_weeks_before_the_expected_birth() {
        let expected = date(2026, 6, 1);
        let check = |start| {
            check_dates(
                "maternity",
                EventRule::Required,
                None,
                Some(expected),
                start,
                plus(start, 83),
            )
        };
        assert_eq!(check(plus(expected, -28)), Ok(()));
        assert_eq!(check(plus(expected, -29)), Err(("start_date", "TOO_EARLY")));
        // A birth before the planned start: the leave starts after the birth.
        assert_eq!(check(plus(expected, 3)), Ok(()));
    }

    #[test]
    fn maternity_covers_the_six_weeks_after_the_birth_and_84_days_at_most() {
        let expected = date(2026, 6, 1);
        let start = plus(expected, -28);
        let refusal = |end, others: &[Related]| {
            let days = law::calendar_days(start, end);
            related_refusal("maternity", expected, start, end, days, others)
        };
        assert_eq!(refusal(plus(expected, 41), &[]), None);
        assert_eq!(
            refusal(plus(expected, 40), &[]),
            Some(("end_date", "MANDATORY_AFTER_BIRTH"))
        );
        // A second request of the same birth: the days of both count.
        let first = leave("maternity", expected, start, plus(expected, 41));
        let second_start = plus(expected, 42);
        let days = law::calendar_days(second_start, plus(expected, 56));
        assert_eq!(
            related_refusal(
                "maternity",
                expected,
                second_start,
                plus(expected, 56),
                days,
                &[first]
            ),
            Some(("end_date", "ABOVE_MAX_DAYS"))
        );
    }

    /// T-0248 q592-1: a first request on the expected date, a second one on the real date 10 days later. Both belong
    /// to the same birth, so the 84 days are counted over both.
    #[test]
    fn the_maternity_limit_counts_per_birth_not_per_exact_date() {
        let expected = date(2026, 6, 1);
        let first = leave(
            "maternity",
            expected,
            plus(expected, -28),
            plus(expected, 55),
        );
        let real = plus(expected, 10);
        let (start, end) = (plus(expected, 56), plus(expected, 60));
        let days = law::calendar_days(start, end);
        assert_eq!(
            related_refusal(
                "maternity",
                real,
                start,
                end,
                days,
                std::slice::from_ref(&first)
            ),
            Some(("end_date", "ABOVE_MAX_DAYS"))
        );
        // A birth far from the first one (another pregnancy) counts alone.
        let next_birth = plus(expected, 300);
        let (start, end) = (plus(next_birth, -28), plus(next_birth, 55));
        let days = law::calendar_days(start, end);
        assert_eq!(
            related_refusal("maternity", next_birth, start, end, days, &[first]),
            None
        );
    }

    #[test]
    fn tc_ml_01_birth_ten_days_late_gives_no_top_up() {
        // Expected E, leave from E-28 for 84 days (to E+55), birth at E+10: 46 paid days from the birth >= 42.
        let expected = date(2026, 6, 1);
        let maternity = leave(
            "maternity",
            expected,
            plus(expected, -28),
            plus(expected, 55),
        );
        let birth = plus(expected, 10);
        assert_eq!(law::days_from(birth, maternity.start, maternity.end), 46);
        assert_eq!(law::maternity_extension_cap(46), 30);
        let start = plus(expected, 56);
        let ok = related_refusal(
            "maternity_unpaid",
            birth,
            start,
            plus(start, 29),
            30,
            std::slice::from_ref(&maternity),
        );
        assert_eq!(ok, None);
        let over = related_refusal(
            "maternity_unpaid",
            birth,
            start,
            plus(start, 30),
            31,
            &[maternity],
        );
        assert_eq!(over, Some(("end_date", "ABOVE_MAX_DAYS")));
    }

    #[test]
    fn tc_ml_02_birth_three_weeks_late_adds_seven_unpaid_days() {
        // Birth at E+21: 35 paid days left < 42 -> 7 unpaid days, on top of the month of extension.
        let expected = date(2026, 6, 1);
        let maternity = leave(
            "maternity",
            expected,
            plus(expected, -28),
            plus(expected, 55),
        );
        let birth = plus(expected, 21);
        assert_eq!(law::days_from(birth, maternity.start, maternity.end), 35);
        assert_eq!(law::maternity_extension_cap(35), 37);
        let start = plus(expected, 56);
        let top_up_only = related_refusal(
            "maternity_unpaid",
            birth,
            start,
            plus(start, 6),
            7,
            std::slice::from_ref(&maternity),
        );
        assert_eq!(top_up_only, None);
        let held = leave("maternity_unpaid", birth, start, plus(start, 6));
        let next = plus(start, 7);
        assert_eq!(
            related_refusal(
                "maternity_unpaid",
                birth,
                next,
                plus(next, 29),
                30,
                &[maternity.clone(), held.clone()]
            ),
            None
        );
        assert_eq!(
            related_refusal(
                "maternity_unpaid",
                birth,
                next,
                plus(next, 30),
                31,
                &[maternity, held]
            ),
            Some(("end_date", "ABOVE_MAX_DAYS"))
        );
    }

    #[test]
    fn the_unpaid_extension_and_newborn_care_need_a_maternity_leave() {
        let birth = date(2026, 6, 1);
        for code in ["maternity_unpaid", "newborn_care"] {
            assert_eq!(
                related_refusal(code, birth, birth, birth, 1, &[]),
                Some(("event_date", "NO_MATERNITY")),
                "{code}"
            );
        }
        // Another birth, far away, does not count.
        let old = leave(
            "maternity",
            plus(birth, -400),
            plus(birth, -428),
            plus(birth, -345),
        );
        assert_eq!(
            related_refusal("newborn_care", birth, birth, birth, 1, &[old]),
            Some(("event_date", "NO_MATERNITY"))
        );
    }

    #[test]
    fn newborn_care_follows_maternity_and_its_extension_the_next_day() {
        let birth = date(2026, 6, 1);
        let maternity = leave("maternity", birth, plus(birth, -28), plus(birth, 55));
        let day_after = plus(birth, 56);
        let care = |start, others: &[Related]| {
            related_refusal("newborn_care", birth, start, plus(start, 29), 30, others)
        };
        assert_eq!(care(day_after, std::slice::from_ref(&maternity)), None);
        assert_eq!(
            care(plus(day_after, 1), std::slice::from_ref(&maternity)),
            Some(("start_date", "NOT_AFTER_PREVIOUS"))
        );
        let extension = leave("maternity_unpaid", birth, day_after, plus(day_after, 29));
        assert_eq!(
            care(day_after, &[maternity.clone(), extension.clone()]),
            Some(("start_date", "NOT_AFTER_PREVIOUS"))
        );
        assert_eq!(
            care(plus(day_after, 30), &[maternity.clone(), extension]),
            None
        );
        // The unpaid care month follows the paid one.
        let paid_care = leave("newborn_care", birth, day_after, plus(day_after, 29));
        let next = plus(day_after, 30);
        assert_eq!(
            related_refusal(
                "newborn_care_unpaid",
                birth,
                next,
                plus(next, 29),
                30,
                &[maternity, paid_care]
            ),
            None
        );
        assert_eq!(
            related_refusal("newborn_care_unpaid", birth, next, next, 1, &[]),
            Some(("event_date", "NO_PREVIOUS_LEAVE"))
        );
    }

    #[test]
    fn iddah_starts_on_the_death_and_its_extension_follows_it() {
        let death = date(2026, 2, 1);
        for code in ["iddah", "iddah_short"] {
            assert_eq!(
                check_dates(
                    code,
                    EventRule::Required,
                    None,
                    Some(death),
                    plus(death, 1),
                    plus(death, 10)
                ),
                Err(("start_date", "NOT_EVENT_DATE")),
                "{code}"
            );
            assert_eq!(
                check_dates(
                    code,
                    EventRule::Required,
                    None,
                    Some(death),
                    death,
                    plus(death, 14)
                ),
                Ok(()),
                "{code}"
            );
        }
        let iddah = leave("iddah", death, death, plus(death, 129));
        let next = plus(death, 130);
        assert_eq!(
            related_refusal(
                "iddah_unpaid",
                death,
                next,
                plus(next, 20),
                21,
                std::slice::from_ref(&iddah)
            ),
            None
        );
        assert_eq!(
            related_refusal("iddah_unpaid", death, next, plus(next, 20), 21, &[]),
            Some(("event_date", "NO_PREVIOUS_LEAVE"))
        );
        // An Iddah of another death is not this one.
        let other = leave("iddah", plus(death, -1), plus(death, -1), plus(death, 128));
        assert_eq!(
            related_refusal("iddah_unpaid", death, next, next, 1, &[other]),
            Some(("event_date", "NO_PREVIOUS_LEAVE"))
        );
    }
}
