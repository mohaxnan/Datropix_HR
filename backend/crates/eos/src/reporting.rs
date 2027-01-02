//! End-of-service liability for the reports module (card T-0129): what the company would owe each
//! employee if the employment ended on `as_of`. It reuses the settlement calculation
//! ([`crate::rules::calculate`] with the rules version in force on `as_of`, the last wage and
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
use crate::formula_rules::{Person, SettlementFormulaUse};
use crate::rule_versions::{InForce, rules_on};
use crate::rules::{ContractWage, EosInput, EosRuleBelowLaw, TerminationType, calculate};
use crate::settlement_formulas::{any_stated, stated_on};
use crate::settlements::{
    GROUP_FORMULA_RAISED, GROUP_FORMULA_STOPPED, ServicePeriod, service_period,
};
use crate::wage::{LastWage, last_wages};

/// The liability of one employee on a date (halalas).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Liability {
    pub employee_id: Uuid,
    pub service_days: i64,
    pub service: ServicePeriod,
    /// The monthly wage the award is based on.
    pub wage_base: i64,
    /// The Art. 84 award, or the formula of his pay group on `as_of` when that is more.
    pub award: i64,
    /// Unused annual leave on `as_of`, hundredths of a day (≥ 0). The leave encashment is paid on these days before they are cut to a hundredth (the leave line can be a few halalas above days x rate) and rounded once, on the money.
    pub leave_days_x100: i64,
    pub leave_encashment: i64,
    /// award + leave encashment.
    pub total: i64,
    /// NO_CONTRACT (no contract covers `as_of`: wage 0), NO_ANNUAL_LEAVE_TYPE, FORMULA_STOPPED (a formula of his wage cannot be
    /// worked out for him: counted with the amount entered), GROUP_FORMULA_RAISED and GROUP_FORMULA_STOPPED (a formula of his pay
    /// group gives less than the rules, or cannot be worked out for him: counted by the rules).
    pub warnings: Vec<&'static str>,
}

/// The liabilities of a group of employees and the rules version used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Liabilities {
    pub rules_effective_from: NaiveDate,
    /// That version, or its newest correction.
    pub rules_version_id: Uuid,
    pub rules_corrected: bool,
    /// The rules version is seeded data not yet verified against the law.
    pub rules_need_verification: bool,
    /// The values in that version below the legal minimum (T-0290).
    pub below_law: Vec<EosRuleBelowLaw>,
    pub items: Vec<Liability>,
}

/// The liability on `as_of` of every employee of `employees` employed on that day (others are left
/// out), in the given order.
pub async fn liabilities(
    tx: &mut TenantTx,
    employees: &[RosterEmployee],
    as_of: NaiveDate,
) -> Result<Liabilities, AppError> {
    // T-0156: a read must not write on every call. The setup (rules + approvals type) is only
    // seeded when the company has no rules yet — the only case in which ensure_setup changed
    // anything (both of its statements are insert-if-missing). Settlements still call it.
    if !rules_exist(tx).await? {
        ensure_setup(tx).await?;
    }
    let InForce {
        from: rules_effective_from,
        rules,
        needs_verification: rules_need_verification,
        id: rules_version_id,
        corrected: rules_corrected,
    } = rules_on(tx, as_of).await?;
    let entities: BTreeSet<Uuid> = employees.iter().map(|e| e.legal_entity_id).collect();
    let mut wages: HashMap<Uuid, LastWage> = HashMap::new();
    for entity in entities {
        wages.extend(last_wages(tx, entity, as_of, None).await?);
    }
    let employed: Vec<&RosterEmployee> =
        employees.iter().filter(|e| e.employed_on(as_of)).collect();
    // T-0156: one batched read instead of annual_available_x100 per employee (same rules).
    let ids: Vec<Uuid> = employed.iter().map(|e| e.id).collect();
    // T-0152 S2: the same exact days a settlement pays, so the report and the settlement agree to the halala.
    let available = leave::payroll::annual_days_for(tx, &ids, as_of).await?;
    // The formulas of each pay group, by the same functions a settlement uses. Nothing more is read while no group states one.
    let (groups, stated) = if any_stated(tx).await? {
        let now: Vec<(Uuid, Uuid)> = employed.iter().map(|e| (e.id, e.legal_entity_id)).collect();
        let people: Vec<(Uuid, Uuid)> = people::entities::entities_on(tx, &now, as_of)
            .await?
            .into_iter()
            .collect();
        let groups = payroll::pay_groups::of_people_on(tx, as_of, &people).await?;
        let mut ids: Vec<Uuid> = groups.values().copied().collect();
        ids.sort_unstable();
        ids.dedup();
        let stated = stated_on(tx, &ids, as_of).await?;
        (groups, stated)
    } else {
        (HashMap::new(), HashMap::new())
    };
    let mut items = Vec::new();
    for employee in employed {
        let mut warnings = Vec::new();
        let last = wages.get(&employee.id);
        match last {
            None => warnings.push("NO_CONTRACT"),
            Some(last) if last.stopped() => warnings.push(crate::settlements::FORMULA_STOPPED),
            Some(_) => {}
        }
        let wage = last.map_or_else(ContractWage::default, |last| last.wage);
        let leave = available.get(&employee.id).copied().flatten();
        if leave.is_none() {
            warnings.push("NO_ANNUAL_LEAVE_TYPE");
        }
        let service_days = (as_of - employee.hire_date).num_days() + 1;
        let input = EosInput {
            service_days,
            termination: TerminationType::EmployerTermination,
            wage,
            leave_available_x100: leave.map_or(0, |days| days.x100),
            leave_available_exact: leave.map(|days| days.exact),
            loan_outstanding: 0,
        };
        let result = calculate(&rules, &input);
        let group = groups.get(&employee.id);
        let person = Person {
            termination: input.termination,
            basic: wage.basic,
            items: last.map(LastWage::items).unwrap_or_default(),
            service_days,
            leave_exact: input.leave_exact(),
            // Only the compensation of Art. 77 asks for the contract.
            term_days: None,
            days_per_year: rules.days_per_year,
            stated: &|kind| stated.get(&(*group?, kind)),
        };
        let (award_formula, leave_formula) = person.of_result(&rules, &result);
        for used in [&award_formula, &leave_formula].into_iter().flatten() {
            let code = if used.raised {
                GROUP_FORMULA_RAISED
            } else if used.problem.is_some() {
                GROUP_FORMULA_STOPPED
            } else {
                continue;
            };
            if !warnings.contains(&code) {
                warnings.push(code);
            }
        }
        let calculated = |used: Option<SettlementFormulaUse>, by_rules: i64| {
            used.map_or(by_rules, |used| used.calculated.halalas())
        };
        let award = calculated(award_formula, result.award);
        let leave_encashment = calculated(leave_formula, result.leave_encashment);
        items.push(Liability {
            employee_id: employee.id,
            service_days,
            service: service_period(employee.hire_date, as_of),
            wage_base: result.wage_base,
            award,
            leave_days_x100: leave.map_or(0, |days| days.x100).max(0),
            leave_encashment,
            total: award + leave_encashment,
            warnings,
        });
    }
    Ok(Liabilities {
        rules_effective_from,
        rules_version_id,
        rules_corrected,
        rules_need_verification,
        below_law: rules.below_legal_minimum(),
        items,
    })
}

async fn rules_exist(tx: &mut TenantTx) -> Result<bool, AppError> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM eos_rules WHERE tenant_id = $1)")
        .bind(tx.tenant().tenant_id.as_uuid())
        .fetch_one(&mut **tx)
        .await
        .map_err(crate::query_failed("check eos rules"))
}
