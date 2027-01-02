//! The last actual wage of an employee (Arts. 2, 84, 109, 111; T-0280 S4a): basic salary, housing and the other allowances
//! of the contract in force on the day, plus every recurring allowance of his valid on it, exactly as the payroll run of
//! that day counts them: an amount with a formula, housing too, is what the formula gives for a full month
//! ([`payroll::full_month`]), housing never less than the contract. The one place the settlement (award, leave balance, notice, Art. 77) and the liability report read it.
//!
//! An allowance of the company's list is never the same money as a contract amount: BASIC, HOUSING and OTHER cannot be
//! codes of the list, and the run pays both. It always counts: the law's base has no fixed allowance left out, and the
//! exception of Art. 86 (items that vary, by agreement) has no place to record the agreement yet, so a commission counts too.

use std::collections::{BTreeMap, HashMap};

use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, Money};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::rules::{ContractWage, EosRules, WageComponent};

/// One part of the monthly wage on the last working day, as calculated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementWagePart {
    /// BASIC, HOUSING or OTHER of the contract, else the code of an allowance of the company's list.
    pub code: String,
    /// The names of the allowance when calculated; null for the three parts of the contract.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
    /// A month. Of an item with a formula what it gives for a full month; of housing never less than the contract.
    pub amount: Money,
    /// What the contract or the allowance says, before its formula.
    pub entered: Money,
    /// The formula could not be worked out for him: the amount is only what was entered, and the settlement is not sent.
    #[serde(default)]
    pub formula_stopped: bool,
    /// It counts in `wage_base`, the wage of the award.
    pub in_award: bool,
    /// It counts in the wage of the leave balance.
    pub in_leave: bool,
}

/// An allowance of the company's list: its code, the names the list has now, and what it gives a month.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Allowance {
    code: String,
    names: Option<(String, String)>,
    amount: i64,
    entered: i64,
}

/// The wage of one employee on a day.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct LastWage {
    pub wage: ContractWage,
    /// The housing of the contract, before its formula.
    housing_entered: i64,
    allowances: Vec<Allowance>,
    /// The codes whose formula cannot be worked out for him, HOUSING among them.
    stopped: Vec<String>,
}

impl LastWage {
    /// Is there an item whose formula cannot be worked out for him? Then the wage is not known.
    pub fn stopped(&self) -> bool {
        !self.stopped.is_empty()
    }

    /// Code → what each allowance gives him a month on the day, as it counts in the wage: what a formula that names it reads (ML-1206).
    /// HOUSING and OTHER are those of the contract. One he does not have is not here.
    pub fn items(&self) -> BTreeMap<String, i64> {
        let mut items = BTreeMap::from([
            ("HOUSING".to_owned(), self.wage.housing),
            ("OTHER".to_owned(), self.wage.other),
        ]);
        for allowance in &self.allowances {
            *items.entry(allowance.code.clone()).or_default() += allowance.amount;
        }
        items
    }

    /// Its parts above zero, as entered or as worked out, and those whose formula stopped. Those `in_award` add up to the wage of the award, those
    /// `in_leave` to that of the leave balance.
    pub fn parts(&self, rules: &EosRules) -> Vec<SettlementWagePart> {
        let part = |code: &str, names: Option<(String, String)>, amount: i64, entered: i64| {
            let (name_ar, name_en) = names.unzip();
            SettlementWagePart {
                code: code.to_owned(),
                name_ar,
                name_en,
                amount: Money::from_halalas(amount),
                entered: Money::from_halalas(entered),
                formula_stopped: self.stopped.iter().any(|stopped| stopped == code),
                in_award: true,
                in_leave: true,
            }
        };
        let contract = [
            (
                "BASIC",
                WageComponent::Basic,
                self.wage.basic,
                self.wage.basic,
            ),
            (
                "HOUSING",
                WageComponent::Housing,
                self.wage.housing,
                self.housing_entered,
            ),
            (
                "OTHER",
                WageComponent::Other,
                self.wage.other,
                self.wage.other,
            ),
        ];
        let contract = contract.map(|(code, component, amount, entered)| SettlementWagePart {
            in_award: rules.wage_components.contains(&component),
            in_leave: rules.leave_wage_components.contains(&component),
            ..part(code, None, amount, entered)
        });
        let own = self.allowances.iter();
        let own = own.map(|a| part(&a.code, a.names.clone(), a.amount, a.entered));
        contract
            .into_iter()
            .chain(own)
            .filter(|part| {
                part.amount.halalas() > 0 || part.entered.halalas() > 0 || part.formula_stopped
            })
            .collect()
    }
}

/// The last wage on `on` of everybody who is now of the legal entity, or of `only` one. Who has no contract on that day is left out.
/// The formulas are those of the group he was in on `on`, of his legal entity of that day: a move since changes no wage.
pub(crate) async fn last_wages(
    tx: &mut TenantTx,
    legal_entity_id: Uuid,
    on: NaiveDate,
    only: Option<Uuid>,
) -> Result<HashMap<Uuid, LastWage>, AppError> {
    let paid = people::payroll::employees_for_period(tx, legal_entity_id, on, on, only).await?;
    let mut full = payroll::full_month::full_month_pay(tx, &paid, on).await?;
    let days = payroll::components::last_paid_days(&paid, on);
    let entered = payroll::components::recurring_on(tx, &days).await?;
    let names = payroll::components::current_names(tx).await?;
    Ok(paid
        .into_iter()
        .filter_map(|employee| {
            let contract = employee.contract?;
            let pay = full.remove(&employee.id)?;
            let wage = ContractWage {
                basic: contract.basic_salary,
                housing: pay.housing,
                other: contract.other_allowances,
                allowances: pay.allowances.iter().map(|(_, amount)| amount).sum(),
            };
            // Rows of one code whose dates overlap are all paid: one part with their sum.
            let sums = |rows: &[(String, i64)]| {
                let mut of = BTreeMap::<String, i64>::new();
                for (code, amount) in rows {
                    *of.entry(code.clone()).or_default() += amount;
                }
                of
            };
            let own = sums(entered.get(&employee.id).map_or(&[], Vec::as_slice));
            let allowances = sums(&pay.allowances)
                .into_iter()
                .map(|(code, amount)| Allowance {
                    names: names
                        .get(&code)
                        .map(|name| (name.name_ar.clone(), name.name_en.clone())),
                    entered: own.get(&code).copied().unwrap_or(amount),
                    code,
                    amount,
                });
            let last = LastWage {
                wage,
                housing_entered: contract.housing_allowance,
                allowances: allowances.collect(),
                stopped: pay.stopped,
            };
            Some((employee.id, last))
        })
        .collect())
}
