//! What a business trip pays (T-0270): from the trip policy of the employee, his city, the days and the allowances that were chosen.
//!
//! **Open.** The policy has an amount per allowance, its days of travel and whether the stay is counted by day or by night. How the
//! amount of a trip follows from them is not settled: whether an allowance is paid once or for each day, whether the days of travel
//! are added to the days of stay, and what "by night" takes off. Until that is known nobody is paid a guessed amount: [`part`]
//! answers `None`, and the last approval of such a trip is refused ([`TripProblem::TripAmountRuleOpen`]). An allowance for which the
//! policy pays 0 is 0 whatever the rule is.

use kernel::{AppError, CivilDate};
use serde::{Deserialize, Serialize};

use crate::field_error;
use crate::trip_policies::{TripDestination, TripPolicyRef, TripPolicySummary, TripStayBasis};
use uuid::Uuid;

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

    const fn words(self) -> &'static str {
        match self {
            TripAllowance::Accommodation => "accommodation",
            TripAllowance::Transport => "transport",
            TripAllowance::Food => "food",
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

/// Why no amount can be said.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = PayrollTripProblem))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TripProblem {
    /// No trip policy has him.
    NoTripPolicy,
    /// His policy does not have the city.
    CityNotInPolicy,
    /// See the module.
    TripAmountRuleOpen,
}

impl TripProblem {
    pub const ALL: [TripProblem; 3] = [
        TripProblem::NoTripPolicy,
        TripProblem::CityNotInPolicy,
        TripProblem::TripAmountRuleOpen,
    ];

    pub const fn code(self) -> &'static str {
        match self {
            TripProblem::NoTripPolicy => "NO_TRIP_POLICY",
            TripProblem::CityNotInPolicy => "CITY_NOT_IN_POLICY",
            TripProblem::TripAmountRuleOpen => "TRIP_AMOUNT_RULE_OPEN",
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

/// What the policy says today of one trip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Offer {
    /// `None`: no policy has him, or it does not have the city.
    pub terms: Option<TripTerms>,
    /// Halalas, or why there is no amount.
    pub amount: Result<i64, Refusal>,
}

/// Why, and with an open rule of which allowances.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Refusal {
    pub problem: TripProblem,
    pub open: Vec<TripAllowance>,
}

impl Refusal {
    const fn of(problem: TripProblem) -> Self {
        Refusal {
            problem,
            open: Vec::new(),
        }
    }

    /// 409 on the last approval: field `trip` with the code, and one `allowance` for each that is open.
    pub(crate) fn as_error(&self) -> AppError {
        let message = match self.problem {
            TripProblem::NoTripPolicy => "No business trip policy has this employee any more, so the trip has no amount. Put him into a \
                 policy and approve then. The request can stay as it is meanwhile."
                .to_owned(),
            TripProblem::CityNotInPolicy => "The business trip policy of this employee no longer has the city of the trip, so the trip has no \
                 amount. Add the city to his policy and approve then. The request can stay as it is meanwhile."
                .to_owned(),
            TripProblem::TripAmountRuleOpen => {
                let open: Vec<&str> = self.open.iter().map(|one| one.words()).collect();
                format!(
                    "The rule for the amount of {} over the days of a trip is not set yet, so this trip cannot be approved with an \
                     amount. The request can stay as it is meanwhile, and nobody has to do anything: it can be approved as soon as \
                     the rule is set. An approver can still refuse it or send it back, and who asked for it can cancel it and ask \
                     again without these allowances; such a trip can be approved today.",
                    open.join(", ")
                )
            }
        };
        let mut details = vec![field_error("trip", self.problem.code())];
        details.extend(
            self.open
                .iter()
                .map(|one| field_error("allowance", one.code())),
        );
        AppError {
            code: kernel::ErrorCode::Conflict,
            message,
            details,
        }
    }
}

/// What one allowance of the trip pays when the policy has `amount` for it, which is not 0. `None`: the rule is open, see the module.
///
/// Each allowance has its line, so its answer changes this line and its test. `terms` has the days of travel and the way to count the
/// stay, `days` the days of the trip.
fn part(
    allowance: TripAllowance,
    _amount: i64,
    _terms: &TripTerms,
    _days: TripDays,
) -> Option<i64> {
    match allowance {
        TripAllowance::Accommodation => None,
        TripAllowance::Transport => None,
        TripAllowance::Food => None,
    }
}

/// What the trip pays by `terms`, or which allowances stop it.
fn amount_of(
    terms: &TripTerms,
    allowances: TripAllowances,
    days: TripDays,
) -> Result<i64, Refusal> {
    let place = &terms.destination;
    let (mut total, mut open) = (0i64, Vec::new());
    for one in TripAllowance::ALL {
        let amount = match one {
            _ if !allowances.has(one) => 0,
            TripAllowance::Accommodation => place.accommodation.halalas(),
            TripAllowance::Transport => place.transport.halalas(),
            TripAllowance::Food => place.food.halalas(),
        };
        if amount == 0 {
            continue;
        }
        match part(one, amount, terms, days) {
            Some(pays) => total += pays,
            None => open.push(one),
        }
    }
    if open.is_empty() {
        return Ok(total);
    }
    Err(Refusal {
        problem: TripProblem::TripAmountRuleOpen,
        open,
    })
}

/// What `policy`, the one he has today, says of a trip to `city`.
pub(crate) fn offer(
    policy: Option<&TripPolicySummary>,
    city: Uuid,
    allowances: TripAllowances,
    days: TripDays,
) -> Offer {
    let none = |problem| Offer {
        terms: None,
        amount: Err(Refusal::of(problem)),
    };
    let Some(policy) = policy else {
        return none(TripProblem::NoTripPolicy);
    };
    let Some(place) = policy.destinations.iter().find(|one| one.city_id == city) else {
        return none(TripProblem::CityNotInPolicy);
    };
    let terms = TripTerms {
        policy: TripPolicyRef {
            id: policy.id,
            name: policy.name.clone(),
        },
        stay_basis: policy.stay_basis,
        destination: place.clone(),
    };
    Offer {
        amount: amount_of(&terms, allowances, days),
        terms: Some(terms),
    }
}

/// The allowances whose rule is open, whatever the policy says: for the form of a new trip.
pub(crate) fn open_allowances(policy: &TripPolicySummary) -> Vec<TripAllowance> {
    let today = CivilDate::from_naive(chrono::NaiveDate::default());
    let days = TripDays {
        first: today,
        last: today,
    };
    let Some(place) = policy.destinations.first() else {
        return Vec::new();
    };
    let terms = TripTerms {
        policy: TripPolicyRef {
            id: policy.id,
            name: policy.name.clone(),
        },
        stay_basis: policy.stay_basis,
        destination: place.clone(),
    };
    TripAllowance::ALL
        .into_iter()
        .filter(|one| part(*one, 1, &terms, days).is_none())
        .collect()
}

#[cfg(test)]
mod tests {
    use kernel::Money;

    use super::*;

    const CITY: Uuid = Uuid::from_u128(7);

    fn policy(amounts: [i64; 3]) -> TripPolicySummary {
        let [accommodation, transport, food] = amounts.map(Money::from_halalas);
        TripPolicySummary {
            id: Uuid::from_u128(1),
            name: "Synthetic policy".to_owned(),
            stay_basis: TripStayBasis::PerDay,
            version: 1,
            destinations: vec![TripDestination {
                city_id: CITY,
                city_name: "Synthetic city".to_owned(),
                travel_days: 1,
                accommodation,
                transport,
                food,
                total: Money::from_halalas(amounts.iter().sum()),
            }],
            employee_count: 1,
        }
    }

    fn of(amounts: [i64; 3], chosen: [bool; 3]) -> Result<i64, Refusal> {
        let [accommodation, transport, food] = chosen;
        let chosen = TripAllowances {
            accommodation,
            transport,
            food,
        };
        let days = TripDays {
            first: CivilDate::from_ymd(2027, 1, 10).unwrap(),
            last: CivilDate::from_ymd(2027, 1, 12).unwrap(),
        };
        assert_eq!(days.calendar(), 3);
        offer(Some(&policy(amounts)), CITY, chosen, days).amount
    }

    fn open(one: TripAllowance) -> Result<i64, Refusal> {
        Err(Refusal {
            problem: TripProblem::TripAmountRuleOpen,
            open: vec![one],
        })
    }

    /// When the rule is known: the amount of three days takes the place of `open(..)` here.
    #[test]
    fn accommodation_of_three_days() {
        let amount = of([40_000, 0, 0], [true, false, false]);
        assert_eq!(amount, open(TripAllowance::Accommodation));
    }

    /// As above.
    #[test]
    fn transport_of_three_days() {
        let amount = of([0, 15_000, 0], [false, true, false]);
        assert_eq!(amount, open(TripAllowance::Transport));
    }

    /// As above.
    #[test]
    fn food_of_three_days() {
        let amount = of([0, 0, 9_000], [false, false, true]);
        assert_eq!(amount, open(TripAllowance::Food));
    }

    #[test]
    fn what_the_policy_pays_nothing_for_or_the_trip_does_not_have_is_no_question() {
        assert_eq!(of([0, 0, 0], [true, true, true]), Ok(0));
        assert_eq!(of([40_000, 15_000, 9_000], [false, false, false]), Ok(0));
        let all = of([40_000, 0, 9_000], [true, true, true]).unwrap_err();
        assert_eq!(
            all.open,
            [TripAllowance::Accommodation, TripAllowance::Food]
        );
        let error = all.as_error();
        assert!(error.message.contains("accommodation, food"));
        assert!(error.message.contains("can stay as it is"));
        let details: Vec<(&str, &str)> = error
            .details
            .iter()
            .map(|one| (one.field.as_str(), one.code.as_str()))
            .collect();
        assert_eq!(
            details,
            [
                ("trip", "TRIP_AMOUNT_RULE_OPEN"),
                ("allowance", "ACCOMMODATION"),
                ("allowance", "FOOD")
            ]
        );
    }

    #[test]
    fn without_a_policy_or_its_city_there_are_no_terms() {
        let days = TripDays {
            first: CivilDate::from_ymd(2027, 1, 10).unwrap(),
            last: CivilDate::from_ymd(2027, 1, 10).unwrap(),
        };
        let none = TripAllowances {
            accommodation: false,
            transport: false,
            food: false,
        };
        for (policy, city, problem) in [
            (None, CITY, TripProblem::NoTripPolicy),
            (
                Some(policy([1, 1, 1])),
                Uuid::nil(),
                TripProblem::CityNotInPolicy,
            ),
        ] {
            let offer = offer(policy.as_ref(), city, none, days);
            assert_eq!(offer.terms, None);
            assert_eq!(offer.amount, Err(Refusal::of(problem)));
        }
        for problem in TripProblem::ALL {
            assert_eq!(TripProblem::from_code(problem.code()), Some(problem));
        }
    }
}
