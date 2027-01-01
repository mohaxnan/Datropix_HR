//! The last actual wage of an employee (Arts. 2, 84, 109, 111; T-0280 S4a): basic salary, housing and the other allowances
//! of the contract in force on the day, plus every recurring allowance of his valid on it, exactly as the payroll run of
//! that day counts them. The one place the settlement (award, leave balance, notice, Art. 77) and the liability report read it.
//!
//! An allowance of the company's list is never the same money as a contract amount: BASIC, HOUSING and OTHER cannot be
//! codes of the list, and the run pays both. It always counts: the law's base has no fixed allowance left out, and the
//! exception of Art. 86 (items that vary, by agreement) has no place to record the agreement yet, so a commission counts too.

use std::collections::HashMap;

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
    /// A month.
    pub amount: Money,
    /// It counts in `wage_base`, the wage of the award.
    pub in_award: bool,
    /// It counts in the wage of the leave balance.
    pub in_leave: bool,
}

/// The wage of one employee on a day.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct LastWage {
    pub wage: ContractWage,
    allowances: Vec<payroll::components::WageAllowance>,
}

impl LastWage {
    /// Its parts above zero. Those `in_award` add up to the wage of the award, those `in_leave` to that of the leave balance.
    pub fn parts(&self, rules: &EosRules) -> Vec<SettlementWagePart> {
        let contract = [
            ("BASIC", WageComponent::Basic, self.wage.basic),
            ("HOUSING", WageComponent::Housing, self.wage.housing),
            ("OTHER", WageComponent::Other, self.wage.other),
        ];
        let contract = contract
            .into_iter()
            .map(|(code, component, amount)| SettlementWagePart {
                code: code.to_owned(),
                name_ar: None,
                name_en: None,
                amount: Money::from_halalas(amount),
                in_award: rules.wage_components.contains(&component),
                in_leave: rules.leave_wage_components.contains(&component),
            });
        let own = self.allowances.iter().map(|a| SettlementWagePart {
            code: a.code.clone(),
            name_ar: Some(a.name_ar.clone()),
            name_en: Some(a.name_en.clone()),
            amount: Money::from_halalas(a.amount),
            in_award: true,
            in_leave: true,
        });
        contract
            .chain(own)
            .filter(|part| part.amount.halalas() > 0)
            .collect()
    }
}

/// The last wage on `on` of everybody of the legal entity, or of `only` one. Who has no contract on that day is left out.
pub(crate) async fn last_wages(
    tx: &mut TenantTx,
    legal_entity_id: Uuid,
    on: NaiveDate,
    only: Option<Uuid>,
) -> Result<HashMap<Uuid, LastWage>, AppError> {
    let mut paid = people::payroll::employees_for_period(tx, legal_entity_id, on, on, only).await?;
    paid.retain(|employee| employee.contract.is_some());
    let mut allowances = payroll::components::wage_allowances(tx, &paid, on).await?;
    Ok(paid
        .into_iter()
        .filter_map(|employee| {
            let contract = employee.contract?;
            let allowances = allowances.remove(&employee.id).unwrap_or_default();
            let wage = ContractWage {
                basic: contract.basic_salary,
                housing: contract.housing_allowance,
                other: contract.other_allowances,
                allowances: allowances.iter().map(|a| a.amount).sum(),
            };
            Some((employee.id, LastWage { wage, allowances }))
        })
        .collect())
}
