//! What a day or an hour taken off is priced from, chosen per item (T-0280 S3d, ADR-0018 amendment 1, rows 4, 7 and 10).
//!
//! Absence, unpaid leave, sick days below full pay, lateness, early leave, short hours and the day of a missing punch are each worked out by a formula of
//! two parts: the FRAME, which says how a monthly amount becomes days or hours and belongs to the program ([`whole`]), and the
//! BASE inside it, which the company or one pay group chooses: the full wage, the basic salary, or allowances by name. The whole
//! formula is stored and shown.
//!
//! **Built in:** the full wage. It is what [`crate::calc`] works out itself, so an item without a base of its own, and one whose
//! base is the full wage, is paid and shown as before.
//!
//! **The law holds over every base.** A line never takes more than the same days or minutes at the full wage (for sick days: of the
//! share Art. 117 leaves unpaid). A result above it is lowered to it, and the line says so
//! ([`LineFormula::lowered_to`]). A lower base only ever takes less.
//!
//! **Overtime** is the one item that is paid. Its floor is Art. 107: the hour of the full wage and half the hour of the basic
//! salary on top, with a day of at most 8 hours. What a base gives below it is raised to it ([`LineFormula::raised_to`],
//! [`crate::calc`]).
//!
//! **The whole formula of overtime** can be the company's own too, where the setting
//! [`tenancy::settings::OVERTIME_WHOLE_FORMULA`] allows it (T-0280 S3n). It stands in the same place, without the frame
//! ([`RunFormula::Whole`]), and has the same floor.
//!
//! **A fixed amount.** A deduction of attendance can take one amount per day or per occurrence in place of a base
//! ([`FixedPrice`]): `50 * days`. It is a formula like the others, so it is stored, shown and kept like them, and the limit of the
//! law above holds over it: lateness never costs more than its own minutes at the full wage. Something happens once a day at
//! the most, and every day with minutes that are deducted counts, also where the free minutes of the month cover a part of them.
//!
//! **Kept.** The base of a run is kept with its formulas ([`crate::item_rules`]), and what it is for one person with the rates of
//! his attendance, so that a later difference or correction of the month is priced the same way.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::calc::{
    DayPrice, EARLY_LEAVE, LineUnit, PayLine, SHORT_HOURS, SICK_LEAVE_REDUCED, WHOLE_DAY_BP,
};
use crate::formula::exact::Rounding;
use crate::formula::{Exact, Formula, Limits, LineProblem, Operator, Part, Variable, in_frame};
use crate::item_rules::{LineFormula, LineFormulaValue};
use crate::pay_items::PayItemKind;

pub const ABSENCE: &str = "ABSENCE";
pub const UNPAID_LEAVE: &str = "UNPAID_LEAVE";
pub const LATE: &str = "LATE";
/// A day with a missing punch that somebody settled as not worked.
pub const MISSING_PUNCH: &str = "MISSING_PUNCH";
pub const OVERTIME: &str = "OVERTIME";
/// A disciplinary penalty. Its base is read by the discipline module when a violation is recorded, never by a run
/// ([`crate::full_month::PenaltyWages`]).
pub const PENALTY: &str = "DISCIPLINARY_DEDUCTION";

/// What a base may name beside the allowances.
pub(crate) const OF_A_BASE: [Variable; 2] = [Variable::FullPackage, Variable::BasicSalary];

/// The items that have a base, in the order they are shown.
pub const BASE_ITEMS: [&str; 9] = [
    UNPAID_LEAVE,
    SICK_LEAVE_REDUCED,
    ABSENCE,
    LATE,
    EARLY_LEAVE,
    SHORT_HOURS,
    MISSING_PUNCH,
    PENALTY,
    OVERTIME,
];

/// Whether an item adds to the pay or takes from it: how its setting is stored.
pub fn kind_of(code: &str) -> PayItemKind {
    if code == OVERTIME {
        PayItemKind::Addition
    } else {
        PayItemKind::Deduction
    }
}

/// What one person's day or hour of an item is priced from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ItemBase {
    /// The base for a full month, in riyals and exact: a whole number, or a fraction such as `10000/3`.
    #[cfg_attr(feature = "openapi", schema(value_type = String))]
    pub monthly: Exact,
    /// The whole formula in words, with the values that do not depend on how many days or hours are taken off.
    pub rule: LineFormula,
    /// The base could not be worked out for this person: `monthly` is 0 and means nothing. A later change of such a day or hour
    /// is not priced. Not sent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<LineProblem>,
    /// Only with OVERTIME, where the whole formula is the company's own: `monthly` is 0 and means nothing. Not sent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own: Option<OwnFormula>,
    /// A fixed amount in place of a base: `monthly` is 0 and means nothing. Not sent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed: Option<FixedPrice>,
}

/// A whole formula of overtime with what it needs of one person beside the full wage, the basic salary, the hours and the rate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OwnFormula {
    pub parts: Vec<Part>,
    /// Code of an allowance it names → its amount for a full month, in riyals and exact, as `monthly`.
    #[cfg_attr(feature = "openapi", schema(value_type = BTreeMap<String, String>))]
    pub items: BTreeMap<String, Exact>,
}

/// What a fixed amount is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FixedUnit {
    /// Each day; half of it for half a day.
    Day,
    /// Each time, once a day at the most.
    Occurrence,
}

impl FixedUnit {
    /// (Arabic, English), to stand behind the amount.
    pub const fn names(self) -> (&'static str, &'static str) {
        match self {
            FixedUnit::Day => ("لكل يوم", "per day"),
            FixedUnit::Occurrence => ("لكل مرة", "per occurrence"),
        }
    }

    const fn counted(self) -> Variable {
        match self {
            FixedUnit::Day => Variable::Days,
            FixedUnit::Occurrence => Variable::Occurrences,
        }
    }
}

/// What a fixed amount of `code` can be for, the first one to start with. Empty: it has none. Another unit for an item is only
/// another entry here.
pub const fn fixed_units(code: &str) -> &'static [FixedUnit] {
    match code.as_bytes() {
        b"ABSENCE" => &[FixedUnit::Day],
        b"LATE" | b"EARLY_LEAVE" | b"SHORT_HOURS" | b"MISSING_PUNCH" => &[FixedUnit::Occurrence],
        _ => &[],
    }
}

/// An amount for each day or each time, whatever the wage is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FixedPrice {
    /// In riyals and exact, as `monthly`.
    #[cfg_attr(feature = "openapi", schema(value_type = String))]
    pub amount: Exact,
    pub per: FixedUnit,
}

impl FixedPrice {
    /// As it is stored: `50 * days`.
    pub fn parts(self) -> Vec<Part> {
        vec![
            Part::Number {
                value: self.amount.shown(),
            },
            Part::Operator {
                name: Operator::Times,
            },
            Part::Variable {
                key: self.per.counted().key().to_owned(),
            },
        ]
    }

    /// None: `parts` is no fixed amount of `code`.
    fn read(code: &str, parts: &[Part]) -> Option<Self> {
        let [
            Part::Number { value },
            Part::Operator {
                name: Operator::Times,
            },
            Part::Variable { key },
        ] = parts
        else {
            return None;
        };
        let per = fixed_units(code)
            .iter()
            .find(|unit| unit.counted().key() == key)?;
        Some(FixedPrice {
            amount: Exact::parse(value)?,
            per: *per,
        })
    }
}

/// The frame of an item; None stands for the base. None for an item without one.
fn frame(code: &str) -> Option<Vec<Option<Part>>> {
    let var = |variable: Variable| {
        Some(Part::Variable {
            key: variable.key().to_owned(),
        })
    };
    let op = |name| Some(Part::Operator { name });
    let (open, close) = (Some(Part::Open), Some(Part::Close));
    let (by, times) = (op(Operator::DividedBy), op(Operator::Times));
    let days = var(Variable::DaysInMonth);
    Some(match code {
        ABSENCE | UNPAID_LEAVE | MISSING_PUNCH | PENALTY => {
            vec![open, None, by, days, close, times, var(Variable::Days)]
        }
        SICK_LEAVE_REDUCED => vec![
            open.clone(),
            open,
            None,
            by,
            days,
            close.clone(),
            times.clone(),
            var(Variable::Value),
            close,
            times,
            var(Variable::Multiplier),
        ],
        LATE | EARLY_LEAVE | SHORT_HOURS => vec![
            open.clone(),
            open,
            None,
            by.clone(),
            days,
            close.clone(),
            by,
            var(Variable::HoursInDay),
            close,
            times,
            var(Variable::Hours),
        ],
        // ((base / days / hours) + (rate - 1) * (basic / days) / hours) * hours of overtime.
        OVERTIME => vec![
            open.clone(),
            open.clone(),
            None,
            by.clone(),
            days.clone(),
            by.clone(),
            var(Variable::HoursInDay),
            close.clone(),
            op(Operator::Plus),
            open.clone(),
            var(Variable::Rate),
            op(Operator::Minus),
            Some(Part::Number { value: "1".into() }),
            close.clone(),
            times.clone(),
            open,
            var(Variable::BasicSalary),
            by.clone(),
            days,
            close.clone(),
            by,
            var(Variable::HoursInDay),
            close,
            times,
            var(Variable::Hours),
        ],
        _ => return None,
    })
}

/// The whole formula of `code` with `base`. None for an item without a base.
pub fn whole(code: &str, base: &[Part]) -> Option<Vec<Part>> {
    frame(code).map(|frame| in_frame(&frame, base))
}

/// The base that is built in: the full wage; of a penalty the basic salary, as it always was.
pub fn built_in(code: &str) -> Vec<Part> {
    let base = if code == PENALTY {
        Variable::BasicSalary
    } else {
        Variable::FullPackage
    };
    vec![Part::Variable {
        key: base.key().to_owned(),
    }]
}

/// The base inside a stored formula of `code`. None when it does not stand in the frame of the item.
pub fn base_in<'a>(code: &str, whole: &'a [Part]) -> Option<&'a [Part]> {
    let frame = in_frame(&frame(code)?, &[]);
    // `( )`: where the base stands.
    let at = frame
        .windows(2)
        .position(|pair| matches!(pair, [Part::Open, Part::Close]))?
        + 1;
    whole
        .strip_prefix(&frame[..at])?
        .strip_suffix(&frame[at..])
        .filter(|base| !base.is_empty())
}

/// What the company wrote of a stored formula.
#[derive(Debug, Clone)]
pub(crate) enum RunFormula {
    /// The base in the frame of the item.
    Base(Formula),
    /// All of it: overtime only.
    Whole(Formula),
    /// An amount per day or per occurrence.
    Fixed(FixedPrice),
}

/// The base of a run for one item.
#[derive(Debug, Clone)]
pub(crate) struct RunBase {
    pub code: String,
    /// As stored: with the frame.
    pub whole: Vec<Part>,
    pub written: RunFormula,
}

/// Which of the two a stored formula of `code` is. None: it does not read. A whole formula can look like the frame around
/// something that is no base, such as `1) + (2` or a base that names the hours; then it is read as it stands.
pub(crate) fn written(code: &str, whole: &[Part]) -> Option<RunFormula> {
    if let Some(fixed) = FixedPrice::read(code, whole) {
        return Some(RunFormula::Fixed(fixed));
    }
    if let Some(base) = base_in(code, whole)
        && let Ok(base) = Formula::read(base, Limits::BASE, None)
        && base.variables().iter().all(|one| OF_A_BASE.contains(one))
    {
        return Some(RunFormula::Base(base));
    }
    if code != OVERTIME {
        return None;
    }
    let whole = Formula::read(whole, Limits::WHOLE, None).ok()?;
    Some(RunFormula::Whole(whole))
}

impl RunBase {
    /// None: the stored formula does not read.
    pub(crate) fn of(code: &str, whole: Vec<Part>) -> Option<Self> {
        let written = written(code, &whole)?;
        Some(RunBase {
            code: code.to_owned(),
            whole,
            written,
        })
    }

    /// The allowances it names.
    pub(crate) fn items(&self) -> BTreeSet<&str> {
        match &self.written {
            RunFormula::Base(formula) | RunFormula::Whole(formula) => formula.items(),
            RunFormula::Fixed(_) => BTreeSet::new(),
        }
    }

    /// Priced by the hour, so the length of his day counts.
    pub(crate) fn by_the_hour(&self) -> bool {
        matches!(self.code.as_str(), LATE | EARLY_LEAVE | SHORT_HOURS)
    }
}

/// `line`, whose amount is what the law allows, at `base`: never more than it was. `day_divisor`: what the month is divided by
/// for a day. `times`: on how many days the minutes of the line were; of a line of days nobody asks.
pub(crate) fn at_its_base(
    line: PayLine,
    base: &ItemBase,
    day_divisor: i64,
    hours_in_day: Exact,
    times: i64,
) -> PayLine {
    let Some((unit, quantity)) = line.unit.zip(line.quantity) else {
        return line;
    };
    let (quantity, scale, of) = match unit {
        LineUnit::Minutes => (quantity, 60, Variable::Hours),
        LineUnit::Days => (
            line.quantity_x100.unwrap_or(quantity * 100),
            100,
            if line.rate_bp.is_some() {
                Variable::Value
            } else {
                Variable::Days
            },
        ),
    };
    let counted = Exact::new(i128::from(quantity), scale).unwrap_or(Exact::ZERO);
    if let Some(fixed) = &base.fixed {
        let counted = match unit {
            LineUnit::Days => counted,
            LineUnit::Minutes => Exact::whole(times),
        };
        let amount = fixed.amount.times(counted).and_then(Exact::to_halalas);
        let value = value_of(fixed.per.counted(), counted);
        return within_the_law(line, amount, base, [value]);
    }
    let share = line
        .rate_bp
        .and_then(|bp| Exact::new(i128::from(bp), i128::from(WHOLE_DAY_BP)));
    let priced = |monthly: Exact| {
        let mut amount = monthly.divided_by(Exact::whole(day_divisor))?;
        if unit == LineUnit::Minutes {
            amount = amount.divided_by(hours_in_day)?;
        }
        amount = amount.times(counted)?;
        if let Some(share) = share {
            amount = amount.times(share)?;
        }
        amount.to_halalas()
    };
    // A fraction too long to go on with: cut to six decimals of a riyal.
    let amount = priced(base.monthly)
        .or_else(|| priced(base.monthly.rounded(6, Rounding::Down)?))
        .or(Some(line.amount));
    let multiplier = share.map(|share| (Variable::Multiplier, share));
    let values = [(of, counted)]
        .into_iter()
        .chain(multiplier)
        .map(|(variable, value)| value_of(variable, value));
    within_the_law(line, amount, base, values)
}

/// `line` at `amount`, but never more than it was; None: too large to say. `values`: what it was counted with.
fn within_the_law(
    line: PayLine,
    amount: Option<i64>,
    base: &ItemBase,
    values: impl IntoIterator<Item = LineFormulaValue>,
) -> PayLine {
    let amount = amount.unwrap_or(i64::MAX);
    let mut rule = base.rule.clone();
    rule.values.extend(values);
    rule.lowered_to = (amount > line.amount).then_some(line.amount);
    PayLine {
        amount: amount.min(line.amount),
        formula: Some(rule),
        ..line
    }
}

/// [`at_its_base`] for a line of days in a month of this `price` ([`crate::calc::days_line`]).
pub(crate) fn days_at_their_base(line: PayLine, base: &ItemBase, price: DayPrice) -> PayLine {
    // Days, so the hours of his day say nothing here.
    at_its_base(line, base, price.chosen(), Exact::whole(1), 1)
}

pub(crate) fn value_of(variable: Variable, value: Exact) -> LineFormulaValue {
    let (ar, en) = variable.names();
    LineFormulaValue {
        name_ar: ar.to_owned(),
        name_en: en.to_owned(),
        value: value.shown(),
    }
}

/// Hours of a contract's day as the lines count them: the weekly hours over the work days, each at least one.
pub(crate) fn hours_in_day(weekly_hours: i64, work_days_per_week: i64) -> Exact {
    Exact::new(
        i128::from(weekly_hours.max(1)),
        i128::from(work_days_per_week.max(1)),
    )
    .unwrap_or(Exact::ZERO)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::formula::Sentence;

    #[test]
    fn the_base_is_found_in_its_frame_again() {
        let base = vec![
            Part::Open,
            Part::Number { value: "1".into() },
            Part::Close,
            Part::Operator {
                name: Operator::Plus,
            },
            Part::Item {
                code: "HOUSING".into(),
            },
        ];
        for code in BASE_ITEMS {
            let stored = whole(code, &base).unwrap();
            assert_eq!(base_in(code, &stored), Some(base.as_slice()), "{code}");
            assert!(Formula::read(&stored, Limits::WHOLE, None).is_ok());
            assert_eq!(base_in(code, &whole(code, &[]).unwrap()), None);
            assert_eq!(base_in(code, &base), None);
        }
        assert!(whole("TRANSPORT", &base).is_none());
    }

    #[test]
    fn only_overtime_can_be_written_as_a_whole() {
        let number = |value: &str| Part::Number {
            value: value.into(),
        };
        let plus = Part::Operator {
            name: Operator::Plus,
        };
        let plain = vec![number("7"), plus.clone(), number("1")];
        assert!(matches!(
            written(OVERTIME, &plain),
            Some(RunFormula::Whole(_))
        ));
        assert!(written(ABSENCE, &plain).is_none());
        // `1) + (2` in the frame of overtime: a formula, and no base.
        let odd = vec![number("1"), Part::Close, plus, Part::Open, number("2")];
        let stored = whole(OVERTIME, &odd).unwrap();
        assert!(base_in(OVERTIME, &stored).is_some());
        assert!(matches!(
            written(OVERTIME, &stored),
            Some(RunFormula::Whole(_))
        ));
        // The hours are no base either.
        let hours = [Part::Variable {
            key: Variable::Hours.key().into(),
        }];
        assert!(matches!(
            written(OVERTIME, &whole(OVERTIME, &hours).unwrap()),
            Some(RunFormula::Whole(_))
        ));
        for code in BASE_ITEMS {
            let stored = whole(code, &built_in(code)).unwrap();
            assert!(matches!(written(code, &stored), Some(RunFormula::Base(_))));
        }
    }

    #[test]
    fn a_fraction_is_kept_exact() {
        let third = Exact::new(10_000, 3).unwrap();
        let base = ItemBase {
            monthly: third,
            rule: LineFormula {
                sentence: Sentence {
                    ar: String::new(),
                    en: String::new(),
                },
                values: Vec::new(),
                raised_to: None,
                lowered_to: None,
            },
            problem: None,
            own: None,
            fixed: None,
        };
        let json = serde_json::to_value(&base).unwrap();
        assert_eq!(json["monthly"], "10000/3");
        assert_eq!(serde_json::from_value::<ItemBase>(json).unwrap(), base);
        for (text, value) in [("7", Exact::new(7, 1)), ("-1/2", Exact::new(-1, 2))] {
            let read: Exact = serde_json::from_value(text.into()).unwrap();
            assert_eq!(Some(read), value);
        }
        for wrong in ["", "1/0", "a", "1/2/3"] {
            assert!(serde_json::from_value::<Exact>(wrong.into()).is_err());
        }
    }

    #[test]
    fn a_fixed_amount_is_read_only_for_the_items_that_have_one() {
        let price = |per| FixedPrice {
            amount: Exact::from_halalas(5_050),
            per,
        };
        for code in BASE_ITEMS {
            for per in [FixedUnit::Day, FixedUnit::Occurrence] {
                let parts = price(per).parts();
                assert!(Formula::read(&parts, Limits::WHOLE, None).is_ok());
                let read = match written(code, &parts) {
                    Some(RunFormula::Fixed(read)) => Some(read),
                    _ => None,
                };
                let offered = fixed_units(code).contains(&per);
                assert_eq!(read, offered.then(|| price(per)), "{code}");
            }
        }
        assert_eq!(
            price(FixedUnit::Day).parts()[0],
            Part::Number {
                value: "50.5".into()
            }
        );
    }
}
