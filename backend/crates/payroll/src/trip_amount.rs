//! What a business trip pays (T-0270): from the trip policy of the employee, his city, the days and the allowances that were chosen.
//!
//! - **The policy has an amount for a day.** Transport and food are paid for every day of the trip, from the first to the last, both counted;
//!   accommodation by the day, or by the night, which is one less ([`TripStayBasis`]).
//! - **The travel days of a city are a limit** ([`counted_days`]): a longer trip is paid for that many days; 0 = no limit.
//! - Whole halalas by whole days: nothing is rounded here. Somebody who wants a round sum types it.
//! - **It is a proposal.** HR may type another amount with a note, or say that the trip was paid outside payroll ([`crate::trips::set_amount`]).
//!   Without a policy, or a city the policy does not have, there is no proposal ([`TripProblem`]): the trip is approved all the same, and
//!   somebody types the amount, before the approval or after it.

use kernel::{AppError, CivilDate, Money};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::trip_policies::{TripDestination, TripPolicyRef, TripPolicySummary, TripStayBasis};

/// One allowance of a trip policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = PayrollTripAllowance))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TripAllowance {
    Accommodation,
    Transport,
    Food,
}

impl TripAllowance {
    pub const ALL: [TripAllowance; 3] = [
        TripAllowance::Accommodation,
        TripAllowance::Transport,
        TripAllowance::Food,
    ];

    pub const fn code(self) -> &'static str {
        match self {
            TripAllowance::Accommodation => "ACCOMMODATION",
            TripAllowance::Transport => "TRANSPORT",
            TripAllowance::Food => "FOOD",
        }
    }
}

/// Which allowances of the policy the trip has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = PayrollTripAllowances))]
#[serde(deny_unknown_fields)]
pub struct TripAllowances {
    pub accommodation: bool,
    pub transport: bool,
    pub food: bool,
}

impl TripAllowances {
    pub(crate) const fn has(self, one: TripAllowance) -> bool {
        match one {
            TripAllowance::Accommodation => self.accommodation,
            TripAllowance::Transport => self.transport,
            TripAllowance::Food => self.food,
        }
    }

    /// The codes of those it has, joined by commas; `None` when it has none.
    pub(crate) fn codes(self) -> Option<String> {
        let codes: Vec<&str> = TripAllowance::ALL
            .into_iter()
            .filter(|one| self.has(*one))
            .map(TripAllowance::code)
            .collect();
        (!codes.is_empty()).then(|| codes.join(","))
    }
}

/// Why the policy gives no amount.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = PayrollTripProblem))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TripProblem {
    /// No trip policy has him.
    NoTripPolicy,
    /// His policy does not have the city.
    CityNotInPolicy,
}

impl TripProblem {
    pub const ALL: [TripProblem; 2] = [TripProblem::NoTripPolicy, TripProblem::CityNotInPolicy];

    pub const fn code(self) -> &'static str {
        match self {
            TripProblem::NoTripPolicy => "NO_TRIP_POLICY",
            TripProblem::CityNotInPolicy => "CITY_NOT_IN_POLICY",
        }
    }

    pub(crate) fn from_code(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.code() == value)
    }
}

/// What the trip policy says of the city.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = PayrollTripTerms))]
pub struct TripTerms {
    pub policy: TripPolicyRef,
    pub stay_basis: TripStayBasis,
    pub destination: TripDestination,
}

/// The days of a trip; the last one is never before the first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TripDays {
    pub first: CivilDate,
    pub last: CivilDate,
}

impl TripDays {
    /// From the first to the last, both counted.
    pub(crate) fn calendar(self) -> i64 {
        (self.last.as_naive() - self.first.as_naive()).num_days() + 1
    }
}

/// One allowance of a trip: what the policy has for a day or a night, how many of them, and what that makes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = PayrollTripPart))]
pub struct TripPart {
    pub allowance: TripAllowance,
    /// Of the policy, for one day or one night.
    pub rate: Money,
    /// Days, or nights for accommodation that is paid by the night.
    pub units: i32,
    /// `rate` × `units`.
    pub amount: Money,
}

/// How the policy's amount of a trip is worked out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = PayrollTripWorking))]
pub struct TripWorking {
    /// The days that are paid: those of the trip, at most the travel days of the city in the policy (`terms.destination.travel_days`; 0 = no limit).
    pub counted_days: i32,
    /// The chosen allowances, in a fixed order.
    pub parts: Vec<TripPart>,
    /// The parts added.
    pub total: Money,
}

/// The days that are paid: a longer trip than the policy's travel days is paid for those; 0 = no limit.
fn counted_days(days: TripDays, travel_days: i32) -> i64 {
    match i64::from(travel_days) {
        0 => days.calendar(),
        limit => days.calendar().min(limit),
    }
}

/// What the trip pays by `terms`.
pub(crate) fn working(
    terms: &TripTerms,
    allowances: TripAllowances,
    days: TripDays,
) -> Result<TripWorking, AppError> {
    let place = &terms.destination;
    let counted = counted_days(days, place.travel_days);
    let nights = match terms.stay_basis {
        TripStayBasis::PerDay => counted,
        TripStayBasis::PerNight => counted - 1,
    };
    let mut total = 0i64;
    let mut parts = Vec::new();
    for allowance in TripAllowance::ALL {
        let (rate, units) = match allowance {
            TripAllowance::Accommodation => (place.accommodation, nights),
            TripAllowance::Transport => (place.transport, counted),
            TripAllowance::Food => (place.food, counted),
        };
        if !allowances.has(allowance) {
            continue;
        }
        let amount = rate
            .halalas()
            .checked_mul(units)
            .ok_or_else(AppError::internal)?;
        total = total.checked_add(amount).ok_or_else(AppError::internal)?;
        parts.push(TripPart {
            allowance,
            rate,
            units: i32::try_from(units).map_err(|_| AppError::internal())?,
            amount: Money::from_halalas(amount),
        });
    }
    Ok(TripWorking {
        counted_days: i32::try_from(counted).map_err(|_| AppError::internal())?,
        parts,
        total: Money::from_halalas(total),
    })
}

/// What `policy`, the one he has today, says of `city`.
pub(crate) fn terms_of(
    policy: Option<&TripPolicySummary>,
    city: Uuid,
) -> Result<TripTerms, TripProblem> {
    let policy = policy.ok_or(TripProblem::NoTripPolicy)?;
    let place = policy
        .destinations
        .iter()
        .find(|one| one.city_id == city)
        .ok_or(TripProblem::CityNotInPolicy)?;
    Ok(TripTerms {
        policy: TripPolicyRef {
            id: policy.id,
            name: policy.name.clone(),
        },
        stay_basis: policy.stay_basis,
        destination: place.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CITY: Uuid = Uuid::from_u128(7);

    fn policy(stay_basis: TripStayBasis, travel_days: i32) -> TripPolicySummary {
        TripPolicySummary {
            id: Uuid::from_u128(1),
            name: "Synthetic policy".to_owned(),
            stay_basis,
            version: 1,
            destinations: vec![TripDestination {
                city_id: CITY,
                city_name: "Synthetic city".to_owned(),
                travel_days,
                accommodation: Money::from_halalas(40_000),
                transport: Money::from_halalas(15_000),
                food: Money::from_halalas(9_050),
                total: Money::from_halalas(64_050),
            }],
            employee_count: 1,
        }
    }

    /// (days that count, what each part pays, the sum) of a trip from 10 January on.
    fn of(policy: &TripPolicySummary, last: u32, chosen: [bool; 3]) -> (i32, Vec<i64>, i64) {
        let [accommodation, transport, food] = chosen;
        let chosen = TripAllowances {
            accommodation,
            transport,
            food,
        };
        let days = TripDays {
            first: CivilDate::from_ymd(2027, 1, 10).unwrap(),
            last: CivilDate::from_ymd(2027, 1, last).unwrap(),
        };
        let found = working(&terms_of(Some(policy), CITY).unwrap(), chosen, days).unwrap();
        let parts = found
            .parts
            .iter()
            .map(|part| part.amount.halalas())
            .collect();
        (found.counted_days, parts, found.total.halalas())
    }

    #[test]
    fn every_day_counts_and_a_night_less_by_the_night() {
        let all = [true; 3];
        let day = policy(TripStayBasis::PerDay, 0);
        // Three days: 3 x 400, 3 x 150, 3 x 90.50.
        assert_eq!(
            of(&day, 12, all),
            (3, vec![120_000, 45_000, 27_150], 192_150)
        );
        let night = policy(TripStayBasis::PerNight, 0);
        assert_eq!(
            of(&night, 12, all),
            (3, vec![80_000, 45_000, 27_150], 152_150)
        );
        // There and back on one day: no night.
        assert_eq!(of(&night, 10, all), (1, vec![0, 15_000, 9_050], 24_050));
        assert_eq!(
            of(&day, 12, [false, true, false]),
            (3, vec![45_000], 45_000)
        );
        assert_eq!(of(&day, 12, [false; 3]), (3, vec![], 0));
    }

    #[test]
    fn a_longer_trip_is_paid_up_to_the_travel_days() {
        let chosen = [true, true, false];
        let day = policy(TripStayBasis::PerDay, 2);
        assert_eq!(of(&day, 10, chosen).0, 1);
        assert_eq!(of(&day, 11, chosen).0, 2);
        assert_eq!(of(&day, 14, chosen), (2, vec![80_000, 30_000], 110_000));
        let night = policy(TripStayBasis::PerNight, 2);
        assert_eq!(of(&night, 14, chosen), (2, vec![40_000, 30_000], 70_000));
    }

    #[test]
    fn without_a_policy_or_its_city_there_are_no_terms() {
        let has = policy(TripStayBasis::PerDay, 0);
        assert_eq!(terms_of(None, CITY), Err(TripProblem::NoTripPolicy));
        assert_eq!(
            terms_of(Some(&has), Uuid::nil()),
            Err(TripProblem::CityNotInPolicy)
        );
        for problem in TripProblem::ALL {
            assert_eq!(TripProblem::from_code(problem.code()), Some(problem));
        }
    }
}
