//! Money as an integer number of halalas (1 SAR = 100 halalas). Never floating point
//! (CONSTRAINTS §6). All arithmetic is checked: overflow is an error, never a wrap.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Halalas per Saudi riyal.
pub const HALALAS_PER_RIYAL: i64 = 100;

/// An amount of money in halalas. Serialized as a plain JSON integer of halalas.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Money(i64);

impl Money {
    pub const ZERO: Money = Money(0);

    pub const fn from_halalas(halalas: i64) -> Self {
        Money(halalas)
    }

    /// Builds an amount from its sign and magnitude: `from_parts(true, 0, 50)` is −0.50 SAR,
    /// `from_parts(false, 12, 34)` is 12.34 SAR. The sign is separate so amounts between
    /// −1 and 0 riyal are expressible. Returns `None` on overflow or if `halalas` > 99.
    pub fn from_parts(negative: bool, riyals: u64, halalas: u8) -> Option<Self> {
        let halalas = i64::from(halalas);
        if halalas >= HALALAS_PER_RIYAL {
            return None;
        }
        let magnitude = i64::try_from(riyals)
            .ok()?
            .checked_mul(HALALAS_PER_RIYAL)?
            .checked_add(halalas)?;
        Some(Money(if negative { -magnitude } else { magnitude }))
    }

    pub const fn halalas(self) -> i64 {
        self.0
    }

    pub const fn is_negative(self) -> bool {
        self.0 < 0
    }

    pub fn checked_add(self, other: Money) -> Option<Money> {
        self.0.checked_add(other.0).map(Money)
    }

    pub fn checked_sub(self, other: Money) -> Option<Money> {
        self.0.checked_sub(other.0).map(Money)
    }

    /// Multiplies by a whole quantity (e.g. days, units). Fractional rates belong to the
    /// calculating module, which must define its own rounding rule explicitly.
    pub fn checked_mul(self, quantity: i64) -> Option<Money> {
        self.0.checked_mul(quantity).map(Money)
    }

    pub fn checked_neg(self) -> Option<Money> {
        self.0.checked_neg().map(Money)
    }
}

/// Formats as riyals with exactly two decimals, e.g. `1234.05` or `-0.50`. No currency
/// symbol and no digit grouping: display formatting is the UI's job.
impl fmt::Display for Money {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.0 < 0 { "-" } else { "" };
        let abs = self.0.unsigned_abs();
        let per = HALALAS_PER_RIYAL.unsigned_abs();
        write!(f, "{sign}{}.{:02}", abs / per, abs % per)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_cases() {
        let cases = [
            (0, "0.00"),
            (5, "0.05"),
            (-5, "-0.05"),
            (-50, "-0.50"),
            (123_405, "1234.05"),
            (i64::MIN, "-92233720368547758.08"),
            (i64::MAX, "92233720368547758.07"),
        ];
        for (halalas, expected) in cases {
            assert_eq!(
                Money::from_halalas(halalas).to_string(),
                expected,
                "halalas={halalas}"
            );
        }
    }

    #[test]
    fn from_parts_cases() {
        // (negative, riyals, halalas) → expected halalas, expected display
        let cases: [(bool, u64, u8, i64, &str); 7] = [
            (false, 12, 34, 1234, "12.34"),
            (true, 12, 34, -1234, "-12.34"),
            (true, 0, 50, -50, "-0.50"),
            (true, 0, 1, -1, "-0.01"),
            (true, 0, 99, -99, "-0.99"),
            (false, 0, 0, 0, "0.00"),
            (true, 0, 0, 0, "0.00"),
        ];
        for (negative, riyals, halalas, expected, display) in cases {
            let money = Money::from_parts(negative, riyals, halalas).unwrap();
            assert_eq!(money.halalas(), expected, "{negative} {riyals} {halalas}");
            assert_eq!(money.to_string(), display);
        }
        assert_eq!(Money::from_parts(false, 0, 100), None);
        assert_eq!(Money::from_parts(false, u64::MAX, 0), None);
        assert_eq!(
            Money::from_parts(true, (i64::MAX / 100) as u64 + 1, 0),
            None
        );
    }

    #[test]
    fn arithmetic_is_checked() {
        let max = Money::from_halalas(i64::MAX);
        assert_eq!(max.checked_add(Money::from_halalas(1)), None);
        assert_eq!(
            Money::from_halalas(i64::MIN).checked_sub(Money::from_halalas(1)),
            None
        );
        assert_eq!(Money::from_halalas(i64::MIN).checked_neg(), None);
        assert_eq!(max.checked_mul(2), None);
        assert_eq!(
            Money::from_halalas(150).checked_add(Money::from_halalas(-200)),
            Some(Money::from_halalas(-50))
        );
        assert_eq!(
            Money::from_halalas(250).checked_mul(3),
            Some(Money::from_halalas(750))
        );
    }

    #[test]
    fn serializes_as_integer_halalas() {
        assert_eq!(
            serde_json::to_string(&Money::from_halalas(1234)).unwrap(),
            "1234"
        );
        let parsed: Money = serde_json::from_str("-99").unwrap();
        assert_eq!(parsed, Money::from_halalas(-99));
        assert!(
            serde_json::from_str::<Money>("12.5").is_err(),
            "fractions must be rejected"
        );
    }
}
