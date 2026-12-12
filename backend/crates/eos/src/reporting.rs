//! End-of-service liability for the reports module (card T-0129): what the company would owe each
//! employee if the employment ended on `as_of`. It reuses the settlement calculation
//! ([`crate::rules::calculate`] with the rules version in force on `as_of`, the contract wage and
//! the unused annual leave exactly as a settlement reads them) — nothing is recalculated by hand.
//!
//! Basis (recorded in card T-0129): the full Art. 84 award — the employer ends the contract
//! (`EMPLOYER_TERMINATION`), no resignation reduction — plus the encashment of the unused annual
//! leave; outstanding loans and custody are NOT deducted (they are receivables, not a reduction of
//! the liability). No permission check: the caller checks `eos.settlement.read` together with its
//! own permission. Nothing is written.

use std::collections::{BTreeSet, HashMap};

use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use people::reporting::RosterEmployee;
use uuid::Uuid;

use crate::ensure_setup;
use crate::rules::{ContractWage, EosInput, TerminationType, calculate};
use crate::settlements::{ServicePeriod, rules_on, service_period};

/// The liability of one employee on a date (halalas).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Liability {
    pub employee_id: Uuid,
    pub service_days: i64,
    pub service: ServicePeriod,
    /// The monthly wage the award is based on.
    pub wage_base: i64,
    /// The Art. 84 award.
    pub award: i64,
    /// Unused annual leave on `as_of`, hundredths of a day (≥ 0).
    pub leave_days_x100: i64,
    pub leave_encashment: i64,
    /// award + leave encashment.
    pub total: i64,
    /// NO_CONTRACT (no contract covers `as_of`: wage 0), NO_ANNUAL_LEAVE_TYPE.
    pub warnings: Vec<&'static str>,
}

/// The liabilities of a group of employees and the rules version used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Liabilities {
    pub rules_effective_from: NaiveDate,
    /// The rules version is seeded data not yet verified against the law.
    pub rules_need_verification: bool,
    pub items: Vec<Liability>,
}

/// The liability on `as_of` of every employee of `employees` employed on that day (others are left
/// out), in the given order.
pub async fn liabilities(
    tx: &mut TenantTx,
    employees: &[RosterEmployee],
    as_of: NaiveDate,
) -> Result<Liabilities, AppError> {
    ensure_setup(tx).await?;
    let (rules_effective_from, rules, rules_need_verification) = rules_on(tx, as_of).await?;
    let entities: BTreeSet<Uuid> = employees.iter().map(|e| e.legal_entity_id).collect();
    let mut wages: HashMap<Uuid, ContractWage> = HashMap::new();
    for entity in entities {
        for paid in people::payroll::employees_for_period(tx, entity, as_of, as_of, None).await? {
            if let Some(contract) = paid.contract {
                wages.insert(
                    paid.id,
                    ContractWage {
                        basic: contract.basic_salary,
                        housing: contract.housing_allowance,
                        other: contract.other_allowances,
                    },
                );
            }
        }
    }
    let mut items = Vec::new();
    for employee in employees.iter().filter(|e| e.employed_on(as_of)) {
        let mut warnings = Vec::new();
        let wage = wages.get(&employee.id).copied().unwrap_or_else(|| {
            warnings.push("NO_CONTRACT");
            ContractWage::default()
        });
        let leave = leave::payroll::annual_available_x100(tx, employee.id, as_of).await?;
        if leave.is_none() {
            warnings.push("NO_ANNUAL_LEAVE_TYPE");
        }
        let service_days = (as_of - employee.hire_date).num_days() + 1;
        let result = calculate(
            &rules,
            &EosInput {
                service_days,
                termination: TerminationType::EmployerTermination,
                wage,
                leave_available_x100: leave.unwrap_or(0),
                loan_outstanding: 0,
            },
        );
        items.push(Liability {
            employee_id: employee.id,
            service_days,
            service: service_period(employee.hire_date, as_of),
            wage_base: result.wage_base,
            award: result.award,
            leave_days_x100: leave.unwrap_or(0).max(0),
            leave_encashment: result.leave_encashment,
            total: result.award + result.leave_encashment,
            warnings,
        });
    }
    Ok(Liabilities {
        rules_effective_from,
        rules_need_verification,
        items,
    })
}
