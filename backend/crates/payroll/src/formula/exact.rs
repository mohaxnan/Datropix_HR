//! Exact numbers for formulas: a reduced fraction of two `i128`. Nothing is rounded until somebody asks for it, and a
//! number that does not fit is an error, never a wrong amount.

use std::cmp::Ordering;

/// `numerator / denominator`, reduced, the denominator above zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Exact {
    numerator: i128,
    denominator: i128,
}

/// Written as `7` or `10000/3`: as exact as it is.
impl serde::Serialize for Exact {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        if self.denominator == 1 {
            to.collect_str(&self.numerator)
        } else {
            to.collect_str(&format_args!("{}/{}", self.numerator, self.denominator))
        }
    }
}

impl<'de> serde::Deserialize<'de> for Exact {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let text = <String as serde::Deserialize>::deserialize(from)?;
        let (numerator, denominator) = text.split_once('/').unwrap_or((&text, "1"));
        numerator
            .parse()
            .ok()
            .zip(denominator.parse().ok())
            .and_then(|(numerator, denominator)| Exact::new(numerator, denominator))
            .ok_or_else(|| serde::de::Error::custom("not an exact number"))
    }
}

/// How a number is brought to fewer decimals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rounding {
    /// To the nearest; a half away from zero.
    Nearest,
    TowardZero,
    AwayFromZero,
    /// To the next lower number.
    Down,
    /// To the next higher number.
    Up,
}

/// Digits a written number may have before the point, and after it.
const MAX_WHOLE_DIGITS: usize = 12;
const MAX_DECIMALS: usize = 6;
/// Decimals a square root is worked out to; the rest is cut off.
const ROOT_DECIMALS: u32 = 12;

fn gcd(a: i128, b: i128) -> i128 {
    let (mut a, mut b) = (a.unsigned_abs(), b.unsigned_abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    // Only `i128::MIN` twice has a divisor that does not fit; `new` refuses it before.
    i128::try_from(a).unwrap_or(1).max(1)
}

impl Exact {
    pub const ZERO: Exact = Exact {
        numerator: 0,
        denominator: 1,
    };

    /// None for a denominator of zero, or a number that does not fit.
    pub fn new(numerator: i128, denominator: i128) -> Option<Self> {
        if denominator == 0 || numerator == i128::MIN || denominator == i128::MIN {
            return None;
        }
        let by = gcd(numerator, denominator) * denominator.signum();
        Some(Exact {
            numerator: numerator / by,
            denominator: denominator / by,
        })
    }

    pub fn whole(number: i64) -> Self {
        Exact {
            numerator: i128::from(number),
            denominator: 1,
        }
    }

    /// An amount of money in riyals, from halalas.
    pub fn from_halalas(halalas: i64) -> Self {
        Exact::new(i128::from(halalas), 100).unwrap_or(Exact::ZERO)
    }

    /// The amount in halalas, rounded once, a half away from zero.
    pub fn to_halalas(self) -> Option<i64> {
        let halalas = self.times(Exact::whole(100))?;
        i64::try_from(halalas.rounded(0, Rounding::Nearest)?.numerator).ok()
    }

    /// A number as somebody writes it: digits, at most one point, no sign: `30`, `1.5`.
    pub fn parse(text: &str) -> Option<Self> {
        let (whole, decimals) = match text.split_once('.') {
            Some((_, "")) => return None,
            Some((whole, decimals)) => (whole, decimals),
            None => (text, ""),
        };
        let digits = |text: &str| text.bytes().all(|b| b.is_ascii_digit());
        let fits = (1..=MAX_WHOLE_DIGITS).contains(&whole.len()) && decimals.len() <= MAX_DECIMALS;
        if !fits || !digits(whole) || !digits(decimals) {
            return None;
        }
        let number = format!("{whole}{decimals}").parse().ok()?;
        Exact::new(number, 10i128.pow(u32::try_from(decimals.len()).ok()?))
    }

    /// None when it is not a whole number, or too large.
    pub fn to_whole(self) -> Option<i64> {
        (self.denominator == 1)
            .then(|| i64::try_from(self.numerator).ok())
            .flatten()
    }

    pub fn is_zero(self) -> bool {
        self.numerator == 0
    }

    pub fn is_negative(self) -> bool {
        self.numerator < 0
    }

    pub fn negated(self) -> Self {
        Exact {
            numerator: -self.numerator,
            denominator: self.denominator,
        }
    }

    pub fn plus(self, other: Exact) -> Option<Self> {
        let by = gcd(self.denominator, other.denominator);
        let (left, right) = (other.denominator / by, self.denominator / by);
        let numerator = self
            .numerator
            .checked_mul(left)?
            .checked_add(other.numerator.checked_mul(right)?)?;
        Exact::new(numerator, self.denominator.checked_mul(left)?)
    }

    pub fn minus(self, other: Exact) -> Option<Self> {
        self.plus(other.negated())
    }

    pub fn times(self, other: Exact) -> Option<Self> {
        let first = gcd(self.numerator, other.denominator);
        let second = gcd(other.numerator, self.denominator);
        Exact::new(
            (self.numerator / first).checked_mul(other.numerator / second)?,
            (self.denominator / second).checked_mul(other.denominator / first)?,
        )
    }

    /// None also for a division by zero: ask [`Exact::is_zero`] first.
    pub fn divided_by(self, other: Exact) -> Option<Self> {
        self.times(Exact::new(other.denominator, other.numerator)?)
    }

    pub fn compared(self, other: Exact) -> Option<Ordering> {
        self.minus(other)
            .map(|difference| difference.numerator.cmp(&0))
    }

    /// Rounded to `decimals` digits after the point.
    pub fn rounded(self, decimals: u32, how: Rounding) -> Option<Self> {
        let scale = 10i128.checked_pow(decimals)?;
        let scaled = self.times(Exact::new(scale, 1)?)?;
        let (down, rest) = (
            scaled.numerator.div_euclid(scaled.denominator),
            scaled.numerator.rem_euclid(scaled.denominator),
        );
        let negative = scaled.numerator < 0;
        let goes_up = rest != 0
            && match how {
                Rounding::Down => false,
                Rounding::Up => true,
                Rounding::TowardZero => negative,
                Rounding::AwayFromZero => !negative,
                Rounding::Nearest => {
                    // `rest` is how far it is above the lower number.
                    let left = scaled.denominator - rest;
                    rest > left || (rest == left && !negative)
                }
            };
        Exact::new(down + i128::from(goes_up), scale)
    }

    /// The rest of the division, with the sign of the divisor. None as for [`Exact::divided_by`].
    pub fn modulo(self, divisor: Exact) -> Option<Self> {
        let times = self.divided_by(divisor)?.rounded(0, Rounding::Down)?;
        self.minus(divisor.times(times)?)
    }

    /// The square root, cut after 12 decimals. None for a number below zero.
    pub fn root(self) -> Option<Self> {
        let mut number = u128::try_from(self.numerator).ok()?;
        let by = u128::try_from(self.denominator).ok()?;
        // number / by × 10^24 as a whole number, digit by digit, so that nothing overflows on the way.
        let mut scaled = number / by;
        number %= by;
        for _ in 0..2 * ROOT_DECIMALS {
            let ten = number.checked_mul(10)?;
            scaled = scaled.checked_mul(10)?.checked_add(ten / by)?;
            number = ten % by;
        }
        let root = i128::try_from(scaled.isqrt()).ok()?;
        Exact::new(root, 10i128.checked_pow(ROOT_DECIMALS)?)
    }

    /// For reading, at most six decimals: `1250`, `0.333333`.
    pub fn shown(self) -> String {
        let Some(short) = self.rounded(6, Rounding::Nearest) else {
            return format!("{}/{}", self.numerator, self.denominator);
        };
        let sign = if short.numerator < 0 { "-" } else { "" };
        let (number, by) = (short.numerator.abs(), short.denominator);
        let decimals = (number % by) * 1_000_000 / by;
        let text = format!("{sign}{}.{decimals:06}", number / by);
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn n(text: &str) -> Exact {
        match text.strip_prefix('-') {
            Some(text) => Exact::parse(text).unwrap().negated(),
            None => Exact::parse(text).unwrap(),
        }
    }

    #[test]
    fn numbers_are_read_as_written() {
        assert_eq!(n("1.50"), Exact::new(3, 2).unwrap());
        assert_eq!(n("007"), Exact::whole(7));
        for bad in [
            "",
            ".",
            "1.",
            ".5",
            "1.2.3",
            "-1",
            "+1",
            "1e3",
            "١",
            " 1",
            "1234567890123",
            "0.1234567",
        ] {
            assert_eq!(Exact::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn thirds_stay_exact() {
        let third = n("1").divided_by(n("3")).unwrap();
        assert_eq!(third.plus(third).unwrap().plus(third).unwrap(), n("1"));
        assert_eq!(third.times(n("3")).unwrap(), n("1"));
        assert_eq!(n("1").divided_by(Exact::ZERO), None);
        assert_eq!(third.compared(n("0.333333")), Some(Ordering::Greater));
    }

    #[test]
    fn every_way_to_round() {
        use Rounding::{AwayFromZero, Down, Nearest, TowardZero, Up};
        for (number, how, expected) in [
            ("2.5", Nearest, "3"),
            ("-2.5", Nearest, "-3"),
            ("2.4", Nearest, "2"),
            ("-2.6", Nearest, "-3"),
            ("2.9", TowardZero, "2"),
            ("-2.9", TowardZero, "-2"),
            ("2.1", AwayFromZero, "3"),
            ("-2.1", AwayFromZero, "-3"),
            ("-2.1", Down, "-3"),
            ("-2.9", Up, "-2"),
            ("2", Up, "2"),
            ("-2", AwayFromZero, "-2"),
        ] {
            assert_eq!(
                n(number).rounded(0, how).unwrap(),
                n(expected),
                "{number} {how:?}"
            );
        }
        assert_eq!(n("1.005").rounded(2, Nearest).unwrap(), n("1.01"));
        assert_eq!(Exact::new(1, 200).unwrap().to_halalas(), Some(1));
        assert_eq!(Exact::new(-1, 200).unwrap().to_halalas(), Some(-1));
    }

    #[test]
    fn rest_and_root() {
        assert_eq!(n("7").modulo(n("3")).unwrap(), n("1"));
        assert_eq!(n("-7").modulo(n("3")).unwrap(), n("2"));
        assert_eq!(n("7").modulo(n("-3")).unwrap(), n("-2"));
        assert_eq!(n("2.25").root().unwrap(), n("1.5"));
        assert_eq!(
            n("2").root().unwrap(),
            Exact::new(1_414_213_562_373, 1_000_000_000_000).unwrap()
        );
        assert_eq!(n("-1").root(), None);
    }

    #[test]
    fn what_does_not_fit_is_no_number() {
        let big = Exact::new(i128::MAX, 1).unwrap();
        assert_eq!(big.plus(big), None);
        assert_eq!(big.times(n("2")), None);
        assert_eq!(big.to_halalas(), None);
        assert_eq!(Exact::new(i128::MIN, 1), None);
    }

    #[test]
    fn shown_for_reading() {
        assert_eq!(n("1250.50").shown(), "1250.5");
        assert_eq!(Exact::new(-1, 3).unwrap().shown(), "-0.333333");
        assert_eq!(n("100").shown(), "100");
        assert_eq!(Exact::ZERO.shown(), "0");
    }
}
