//! The last actual wage of an employee (Arts. 2, 84, 109, 111; T-0280 S4a): basic salary, housing and the other allowances
//! of the contract in force on the day, plus every recurring allowance of his valid on it, exactly as the payroll run of
//! that day counts them: an amount with a formula, housing too, is what the formula gives for a full month
//! ([`payroll::full_wage`]), housing never less than the contract. The one place the settlement (award, leave balance, notice, Art. 77) and the liability report read it.
//!
//! An allowance of the company's list is never the same money as a contract amount: BASIC, HOUSING and OTHER cannot be
//! codes of the list, and the run pays both. It always counts: the law's base has no fixed allowance left out, and the
//! exception of Art. 86 (items that vary, by agreement) has no place to record the agreement yet, so a commission counts too.

use std::collections::HashMap;

use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, Money};
use payroll::full_wage::{FullWage, WageItem};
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
    /// A formula gives the amount.
    #[serde(default)]
    pub by_formula: bool,
    /// The formula could not be worked out for him: the amount is only what was entered, and the settlement is not sent.
    #[serde(default)]
    pub formula_stopped: bool,
    /// It counts in `wage_base`, the wage of the award.
    pub in_award: bool,
    /// It counts in the wage of the leave balance.
    pub in_leave: bool,
}

/// The wage of one employee on a day.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct LastWage {
    pub wage: ContractWage,
    full: FullWage,
}

impl LastWage {
    /// Is there an item whose formula cannot be worked out for him? Then the wage is not known.
    pub fn stopped(&self) -> bool {
        let allowances = self.full.allowances.iter().map(|a| a.item.stopped);
        self.full.housing.stopped || allowances.into_iter().any(|stopped| stopped)
    }

    /// Its parts above zero, and those without an amount because a formula stopped. Those `in_award` add up to the wage of the award, those `in_leave` to that of the leave balance.
    pub fn parts(&self, rules: &EosRules) -> Vec<SettlementWagePart> {
        let contract = [
            ("BASIC", WageComponent::Basic, fixed(self.full.basic)),
            ("HOUSING", WageComponent::Housing, self.full.housing),
            ("OTHER", WageComponent::Other, fixed(self.full.other)),
        ];
        let contract = contract
            .into_iter()
            .map(|(code, component, item)| SettlementWagePart {
                code: code.to_owned(),
                name_ar: None,
                name_en: None,
                amount: Money::from_halalas(item.amount),
                by_formula: item.by_formula,
                formula_stopped: item.stopped,
                in_award: rules.wage_components.contains(&component),
                in_leave: rules.leave_wage_components.contains(&component),
            });
        let own = self.full.allowances.iter().map(|a| SettlementWagePart {
            code: a.code.clone(),
            name_ar: Some(a.name_ar.clone()),
            name_en: Some(a.name_en.clone()),
            amount: Money::from_halalas(a.item.amount),
            by_formula: a.item.by_formula,
            formula_stopped: a.item.stopped,
            in_award: true,
            in_leave: true,
        });
        contract
            .chain(own)
            .filter(|part| part.amount.halalas() > 0 || part.formula_stopped)
            .collect()
    }
}

fn fixed(amount: i64) -> WageItem {
    WageItem {
        amount,
        ..WageItem::default()
    }
}

/// The last wage on `on` of everybody of the legal entity, or of `only` one. Who has no contract on that day is left out.
pub(crate) async fn last_wages(
    tx: &mut TenantTx,
    legal_entity_id: Uuid,
    on: NaiveDate,
    only: Option<Uuid>,
) -> Result<HashMap<Uuid, LastWage>, AppError> {
    let paid = people::payroll::employees_for_period(tx, legal_entity_id, on, on, only).await?;
    let full = payroll::full_wage::full_wages(tx, legal_entity_id, &paid, on).await?;
    Ok(full
        .into_iter()
        .map(|(employee, full)| {
            let wage = ContractWage {
                basic: full.basic,
                housing: full.housing.amount,
                other: full.other,
                allowances: full.allowances.iter().map(|a| a.item.amount).sum(),
            };
            (employee, LastWage { wage, full })
        })
        .collect())
}
