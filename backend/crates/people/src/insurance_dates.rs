//! From when the insurance facts of a person apply (T-0291 S-A2, 0161).
//!
//! Registered or not and his case belong to months: who was taken off the register in March had his January share rightly. The
//! record of the employee holds the facts of today with the first month they apply to, and beside them the earlier facts, so
//! that a month is always counted with the facts of that month, also when it is corrected or opened again.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::payroll_details::{GosiCase, GosiLaterFacts};

/// What `employees.gosi_earlier` holds at most (its CHECK, 0161).
pub(crate) const MAX_EARLIER: usize = 100;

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

    /// Everything recorded, oldest first; empty when nothing is.
    pub fn all(&self) -> Vec<DatedFacts> {
        let all = self.earlier.iter().chain(std::iter::once(&self.now));
        let all: Vec<DatedFacts> = all.copied().collect();
        if all == [DatedFacts::default()] {
            return Vec::new();
        }
        all
    }

    /// The timeline after somebody recorded `new`:
    /// - the latest facts with another date, and nothing else begins after it: their date is corrected;
    /// - other facts: they hold from their date, in the place of what was recorded from the same day, and what was recorded before it
    ///   stays for the months before it. Without a date they hold from the beginning.
    ///
    /// Facts that begin later are never lost in silence (q1078-1): without `later` their days come back as the error, KEEP lets
    /// the new ones hold only until the first of them, DROP takes them away.
    pub fn record(
        &self,
        new: DatedFacts,
        later: Option<GosiLaterFacts>,
    ) -> Result<Self, Vec<NaiveDate>> {
        if new == self.now {
            return Ok(self.clone());
        }
        let mut all = self.earlier.clone();
        // Other facts in between (q1078-9): the latest ones are then no moved date, they begin again after those.
        let moved =
            self.now.says_the_same(&new) && self.earlier.iter().all(|one| one.from <= new.from);
        if !moved {
            all.push(self.now);
        }
        // No date comes before every date.
        let mut next: Vec<DatedFacts> = all
            .iter()
            .filter(|one| one.from < new.from)
            .copied()
            .collect();
        let after = all.iter().filter(|one| one.from > new.from).copied();
        next.push(new);
        match later {
            Some(GosiLaterFacts::Keep) => next.extend(after),
            Some(GosiLaterFacts::Drop) => {}
            None => {
                let days: Vec<NaiveDate> = after.filter_map(|one| one.from).collect();
                if !days.is_empty() {
                    return Err(days);
                }
            }
        }
        let now = next.pop().unwrap_or(new);
        next.retain(|one| *one != DatedFacts::default());
        Ok(Timeline { earlier: next, now })
    }

    /// From when `other` reads otherwise: `None` = nowhere, `Some(None)` = from the beginning.
    pub fn first_change(&self, other: &Self) -> Option<Option<NaiveDate>> {
        let all = self.earlier.iter().chain(std::iter::once(&self.now));
        let all = all.chain(&other.earlier).chain(std::iter::once(&other.now));
        let mut days: Vec<Option<NaiveDate>> = all.map(|one| one.from).collect();
        days.push(None);
        days.sort();
        days.into_iter().find(|day| {
            let month = day.unwrap_or(NaiveDate::MIN);
            !self.on(month).says_the_same(&other.on(month))
        })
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

    /// `new` recorded where nothing begins later, and from when that reads otherwise.
    fn then(one: &Timeline, new: DatedFacts) -> (Timeline, Option<Option<NaiveDate>>) {
        let next = one.record(new, None).unwrap();
        let first = one.first_change(&next);
        (next, first)
    }

    #[test]
    fn without_a_date_the_facts_hold_for_every_month() {
        let (one, first) = then(&Timeline::default(), facts(None, false));
        assert_eq!((registered(&one), first), (vec![NO; 6], Some(None)));
        assert_eq!(one.earlier_json(), None);
    }

    #[test]
    fn a_month_before_the_date_keeps_what_it_had() {
        // Nothing recorded before March: those months stay as if nothing was.
        let (one, first) = then(&Timeline::default(), facts(Some(3), false));
        assert_eq!(registered(&one), [None, None, NO, NO, NO, NO]);
        assert_eq!(first, Some(Some(month(3))));
        // Registered again from May: March and April stay without.
        let (two, first) = then(&one, facts(Some(5), true));
        assert_eq!(registered(&two), [None, None, NO, NO, YES, YES]);
        assert_eq!(first, Some(Some(month(5))));
        assert_eq!(two.all().len(), 2);
        // Not registered from the beginning, then from March.
        let (three, _) = then(&Timeline::default(), facts(None, false));
        let (three, _) = then(&three, facts(Some(3), true));
        assert_eq!(registered(&three), [NO, NO, YES, YES, YES, YES]);
        let kept = Timeline::of(three.now, three.earlier_json()).unwrap();
        assert_eq!(kept, three);
    }

    #[test]
    fn another_date_for_the_same_facts_moves_them() {
        let (one, _) = then(&Timeline::default(), facts(None, true));
        let (one, _) = then(&one, facts(Some(3), false));
        let (later, first) = then(&one, facts(Some(5), false));
        assert_eq!(registered(&later), [YES, YES, YES, YES, NO, NO]);
        assert_eq!(first, Some(Some(month(3))), "March reads otherwise");
        let (sooner, first) = then(&one, facts(Some(2), false));
        assert_eq!(registered(&sooner), [YES, NO, NO, NO, NO, NO]);
        assert_eq!(first, Some(Some(month(2))));
        let (always, first) = then(&one, facts(None, false));
        assert_eq!((registered(&always), first), (vec![NO; 6], Some(None)));
    }

    /// q1078-1: registered from May, then not registered from February: May is asked about, never lost in silence.
    #[test]
    fn facts_that_begin_later_are_kept_or_dropped_only_when_told() {
        let (one, _) = then(&Timeline::default(), facts(Some(5), true));
        let february = facts(Some(2), false);
        assert_eq!(one.record(february, None), Err(vec![month(5)]));
        let kept = one.record(february, Some(GosiLaterFacts::Keep)).unwrap();
        assert_eq!(registered(&kept), [None, NO, NO, NO, YES, YES]);
        assert_eq!(kept.now, one.now);
        assert_eq!(one.first_change(&kept), Some(Some(month(2))));
        let dropped = one.record(february, Some(GosiLaterFacts::Drop)).unwrap();
        assert_eq!(registered(&dropped), [None, NO, NO, NO, NO, NO]);
        // Without a date the same is asked.
        let always = facts(None, false);
        assert_eq!(one.record(always, None), Err(vec![month(5)]));
        let kept = one.record(always, Some(GosiLaterFacts::Keep)).unwrap();
        assert_eq!(registered(&kept), [NO, NO, NO, NO, YES, YES]);
        // Every later one is named, the one of the same day is replaced.
        let (two, _) = then(&kept, facts(Some(6), false));
        assert_eq!(
            two.record(facts(Some(2), true), None),
            Err(vec![month(5), month(6)])
        );
        let pensioner = DatedFacts {
            case: Some(GosiCase::Pensioner),
            ..facts(Some(6), true)
        };
        let (three, first) = then(&two, pensioner);
        assert_eq!(three.all().len(), 3);
        assert_eq!(three.on(month(5)).case, None);
        assert_eq!(three.on(month(6)).case, Some(GosiCase::Pensioner));
        assert_eq!(first, Some(Some(month(6))));
        let none = three.without_case();
        assert!((1..=6).all(|m| none.on(month(m)).case.is_none()));
    }

    /// q1078-9: the latest facts again, from before other facts: the latest are asked about and kept like the others.
    #[test]
    fn the_latest_facts_again_do_not_swallow_those_in_between() {
        // Not registered from March, registered from May; then registered from February.
        let (one, _) = then(&Timeline::default(), facts(Some(3), false));
        let (one, _) = then(&one, facts(Some(5), true));
        let new = facts(Some(2), true);
        assert_eq!(one.record(new, None), Err(vec![month(3), month(5)]));
        let kept = one.record(new, Some(GosiLaterFacts::Keep)).unwrap();
        assert_eq!(registered(&kept), [None, YES, NO, NO, YES, YES]);
        // Registered from January, not registered from March; then not registered from the beginning.
        let (two, _) = then(&Timeline::default(), facts(Some(1), true));
        let (two, _) = then(&two, facts(Some(3), false));
        let new = facts(None, false);
        assert_eq!(two.record(new, None), Err(vec![month(1), month(3)]));
        let kept = two.record(new, Some(GosiLaterFacts::Keep)).unwrap();
        assert_eq!(registered(&kept), [YES, YES, NO, NO, NO, NO]);
        assert_eq!(kept.on(NaiveDate::MIN).registered, NO);
    }

    /// Every timeline over five months and the beginning, and everything that can be recorded on it (q1078-9).
    #[test]
    fn no_record_changes_a_month_it_does_not_speak_of() {
        let pensioner = DatedFacts {
            case: Some(GosiCase::Pensioner),
            ..facts(None, true)
        };
        let states = [facts(None, true), facts(None, false), pensioner];
        let starts: Vec<Option<NaiveDate>> = std::iter::once(None)
            .chain((1..=5).map(|m| Some(month(m))))
            .collect();
        let months: Vec<NaiveDate> = std::iter::once(NaiveDate::MIN)
            .chain((1..=6).map(month))
            .collect();
        let mut seen = 0;
        for code in 0..4_usize.pow(6) {
            let mut all: Vec<DatedFacts> = Vec::new();
            for (at, from) in starts.iter().enumerate() {
                let state = code / 4_usize.pow(u32::try_from(at).unwrap()) % 4;
                all.extend(states.get(state).map(|one| DatedFacts {
                    from: *from,
                    ..*one
                }));
            }
            let Some(now) = all.pop() else { continue };
            let before = Timeline { earlier: all, now };
            for from in &starts {
                for state in &states {
                    let new = DatedFacts {
                        from: *from,
                        ..*state
                    };
                    let later: Vec<Option<NaiveDate>> = before
                        .all()
                        .iter()
                        .map(|one| one.from)
                        .filter(|start| *start > new.from)
                        .collect();
                    let kept = before.record(new, Some(GosiLaterFacts::Keep)).unwrap();
                    let reads = |line: &Timeline, day: NaiveDate| line.on(day);
                    // A later date for the latest facts: the months between the two read what came before.
                    let moved_on = before.now.from < new.from && before.now.says_the_same(&new);
                    for day in &months {
                        let same = reads(&kept, *day).says_the_same(&reads(&before, *day));
                        // From the next later fact on, every month reads as before.
                        if later.iter().flatten().any(|start| start <= day) {
                            assert!(same, "{before:?} + {new:?} on {day}");
                        } else if new.from.is_none_or(|start| start <= *day) {
                            assert!(reads(&kept, *day).says_the_same(&new));
                        } else if !moved_on {
                            assert!(same, "{before:?} + {new:?} on {day}");
                        }
                    }
                    // Whoever begins later is named, all but the latest facts when only their date moves.
                    let asked = before.record(new, None).err().unwrap_or_default();
                    let moved = later.len() == 1 && before.now.says_the_same(&new);
                    let named: Vec<NaiveDate> = later.iter().flatten().copied().collect();
                    assert_eq!(asked, if moved { Vec::new() } else { named });
                    seen += 1;
                }
            }
        }
        assert_eq!(seen, (4_usize.pow(6) - 1) * 18);
    }

    #[test]
    fn the_same_again_changes_nothing() {
        assert_eq!(Timeline::default().all(), []);
        let (one, _) = then(&Timeline::default(), facts(Some(3), false));
        assert_eq!(then(&one, facts(Some(3), false)), (one.clone(), None));
    }
}
