//! From when the insurance facts of a person apply (T-0291 S-A2, 0162).
//!
//! Registered or not and his case belong to months: who was taken off the register in March had his January share rightly. The
//! record of the employee holds the facts of today with the first month they apply to, and beside them the earlier facts, so
//! that a month is always counted with the facts of that month, also when it is corrected or opened again.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::payroll_details::GosiCase;

/// The facts that hold from `from` (`None` = from the beginning) until the next ones.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct DatedFacts {
    pub from: Option<NaiveDate>,
    pub registered: Option<bool>,
    pub case: Option<GosiCase>,
}

impl DatedFacts {
    fn says_the_same(&self, other: &Self) -> bool {
        (self.registered, self.case) == (other.registered, other.case)
    }
}

/// What holds today or from its day on, and what held before, oldest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Timeline {
    pub earlier: Vec<DatedFacts>,
    pub now: DatedFacts,
}

impl Timeline {
    /// The facts of the month that starts on `month`; before everything recorded: nothing recorded.
    pub fn on(&self, month: NaiveDate) -> DatedFacts {
        let held = |one: &&DatedFacts| one.from.is_none_or(|from| from <= month);
        let all = self.earlier.iter().chain(std::iter::once(&self.now));
        all.rev().find(held).copied().unwrap_or_default()
    }

    /// The timeline after somebody recorded `new`, and the first month that reads otherwise (`None` = all of them):
    /// - the facts of today with another date: the date is corrected, nothing held in between;
    /// - other facts: they hold from their date, and what was recorded before it stays for the months before it;
    /// - without a date they hold for every month.
    pub fn record(mut self, new: DatedFacts) -> (Self, Option<NaiveDate>) {
        if new == self.now {
            return (self, new.from);
        }
        let was = self.now;
        let moved = was.says_the_same(&new);
        if !moved {
            self.earlier.push(was);
        }
        let nothing = DatedFacts::default();
        self.earlier.retain(|one| {
            *one != nothing
                && new
                    .from
                    .is_some_and(|new| one.from.is_none_or(|from| from < new))
        });
        self.now = new;
        let first = match (moved, was.from, new.from) {
            (false, _, from) => from,
            (true, Some(was), Some(new)) => Some(was.min(new)),
            (true, ..) => None,
        };
        (self, first)
    }

    /// Without the case, in every month.
    pub fn without_case(mut self) -> Self {
        let all = self
            .earlier
            .iter_mut()
            .chain(std::iter::once(&mut self.now));
        for one in all {
            one.case = None;
        }
        self
    }

    /// As `employees.gosi_earlier` keeps it.
    pub fn earlier_json(&self) -> Option<serde_json::Value> {
        (!self.earlier.is_empty()).then(|| serde_json::json!(self.earlier))
    }

    /// From the two columns and the facts of today.
    pub fn of(
        now: DatedFacts,
        earlier: Option<serde_json::Value>,
    ) -> Result<Self, serde_json::Error> {
        let earlier = earlier.map(serde_json::from_value).transpose()?;
        Ok(Timeline {
            earlier: earlier.unwrap_or_default(),
            now,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn month(m: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2027, m, 1).unwrap()
    }

    fn facts(from: Option<u32>, registered: bool) -> DatedFacts {
        DatedFacts {
            from: from.map(month),
            registered: Some(registered),
            case: None,
        }
    }

    fn registered(timeline: &Timeline) -> Vec<Option<bool>> {
        let months = 1..=6;
        months.map(|m| timeline.on(month(m)).registered).collect()
    }

    const YES: Option<bool> = Some(true);
    const NO: Option<bool> = Some(false);

    #[test]
    fn without_a_date_the_facts_hold_for_every_month() {
        let (one, first) = Timeline::default().record(facts(None, false));
        assert_eq!((registered(&one), first), (vec![NO; 6], None));
        assert_eq!(one.earlier_json(), None);
    }

    #[test]
    fn a_month_before_the_date_keeps_what_it_had() {
        // Nothing recorded before March: those months stay as if nothing was.
        let (one, first) = Timeline::default().record(facts(Some(3), false));
        assert_eq!(registered(&one), [None, None, NO, NO, NO, NO]);
        assert_eq!(first, Some(month(3)));
        // Registered again from May: March and April stay without.
        let (two, first) = one.record(facts(Some(5), true));
        assert_eq!(registered(&two), [None, None, NO, NO, YES, YES]);
        assert_eq!(first, Some(month(5)));
        // Not registered from the beginning, then from March.
        let (three, _) = Timeline::default().record(facts(None, false));
        let (three, _) = three.record(facts(Some(3), true));
        assert_eq!(registered(&three), [NO, NO, YES, YES, YES, YES]);
        let kept = Timeline::of(three.now, three.earlier_json()).unwrap();
        assert_eq!(kept, three);
    }

    #[test]
    fn another_date_for_the_same_facts_moves_them() {
        let (one, _) = Timeline::default().record(facts(None, true));
        let (one, _) = one.record(facts(Some(3), false));
        let (later, first) = one.clone().record(facts(Some(5), false));
        assert_eq!(registered(&later), [YES, YES, YES, YES, NO, NO]);
        assert_eq!(first, Some(month(3)), "March reads otherwise");
        let (sooner, first) = one.clone().record(facts(Some(2), false));
        assert_eq!(registered(&sooner), [YES, NO, NO, NO, NO, NO]);
        assert_eq!(first, Some(month(2)));
        let (always, first) = one.record(facts(None, false));
        assert_eq!((registered(&always), first), (vec![NO; 6], None));
    }

    #[test]
    fn other_facts_from_the_same_or_an_earlier_date_replace_what_came_after() {
        let (one, _) = Timeline::default().record(facts(None, true));
        let (one, _) = one.record(facts(Some(4), false));
        let pensioner = DatedFacts {
            case: Some(GosiCase::Pensioner),
            ..facts(Some(4), true)
        };
        let (same, first) = one.clone().record(pensioner);
        assert_eq!(registered(&same), [YES; 6]);
        assert_eq!(same.on(month(3)).case, None);
        assert_eq!(same.on(month(4)).case, Some(GosiCase::Pensioner));
        assert_eq!(first, Some(month(4)));
        let pensioner = DatedFacts {
            from: Some(month(2)),
            ..pensioner
        };
        let (sooner, first) = one.record(pensioner);
        assert_eq!(sooner.earlier.len(), 1);
        assert_eq!(sooner.on(month(1)).case, None);
        assert_eq!(sooner.on(month(2)).case, Some(GosiCase::Pensioner));
        assert_eq!(first, Some(month(2)));
        let none = sooner.without_case();
        assert!((1..=6).all(|m| none.on(month(m)).case.is_none()));
    }

    #[test]
    fn the_same_again_changes_nothing() {
        let (one, _) = Timeline::default().record(facts(Some(3), false));
        assert_eq!(one.clone().record(facts(Some(3), false)).0, one);
    }
}
