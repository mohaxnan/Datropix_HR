//! What an employee's fixed pay is for a full month with the formulas of the company (T-0280 S3b): the amounts that "the full
//! wage" consists of besides the basic salary and the contract's other amount. For whoever needs the last actual wage outside
//! a payroll run, such as the end of service.

use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, Months, NaiveDate};
use db::TenantTx;
use kernel::AppError;
use people::payroll::PayrollEmployee;
use uuid::Uuid;

use crate::calc::{AttendanceMinutes, EmployeeMonth, LEGAL_OVERTIME_PREMIUM_BP, LateRule};
use crate::formula::{Part, Variable};
use crate::item_base::{PENALTY, base_in};
use crate::item_rules::{self, FormulaStop, RunRules, StatedFormulas};
use crate::pay_groups::employee_group_at;

/// The housing and the allowances of one employee for a full month, in halalas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FullMonthPay {
    /// Never less than the contract's housing (ADR-0018, amendment 2).
    pub housing: i64,
    /// (code, amount) of each allowance he has on the day.
    pub allowances: Vec<(String, i64)>,
    /// Codes whose formula cannot be worked out for him, HOUSING among them. Their amount above is the one entered for him; a
    /// run stops on them, so whoever pays by these figures must not pay in silence.
    pub stopped: Vec<String>,
}

/// Has the company, or a pay group of it, a formula for housing or an allowance? A formula keeps no dates, so
/// [`full_month_pay`] of a past day then reads the ones in force now.
pub async fn formulas_set(tx: &mut TenantTx) -> Result<bool, AppError> {
    Ok(item_rules::stated(tx).await?.values().any(Option::is_some))
}

/// The full-month pay of `employees` in the month of `on`, for the allowances valid on that day, or on his last paid day when
/// that is earlier. It is what a run of the month adds up as the full wage, also for somebody who worked a part of the month.
///
/// The formulas, and the group that pays him, are those in force now and in the month of `on`: a formula keeps no dates, only a
/// run that was sent keeps the one it used. Somebody without a contract is left out. No permission check; the caller decides
/// who may see it.
pub async fn full_month_pay(
    tx: &mut TenantTx,
    employees: &[PayrollEmployee],
    on: NaiveDate,
) -> Result<HashMap<Uuid, FullMonthPay>, AppError> {
    let mut entered =
        crate::components::recurring_on(tx, &crate::components::last_paid_days(employees, on))
            .await?;
    let stated = item_rules::stated(tx).await?;
    if stated.values().all(Option::is_none) {
        return Ok(employees
            .iter()
            .filter_map(|employee| {
                let pay = FullMonthPay {
                    housing: employee.contract?.housing_allowance,
                    allowances: entered.remove(&employee.id).unwrap_or_default(),
                    stopped: Vec::new(),
                };
                Some((employee.id, pay))
            })
            .collect());
    }

    Ok(full_months(tx, employees, on, &stated, entered)
        .await?
        .into_iter()
        .map(|(employee, (month, stops))| {
            let pay = FullMonthPay {
                housing: month.housing_of_a_full_month(),
                allowances: month.recurring,
                stopped: stops.into_iter().map(|stop| stop.code).collect(),
            };
            (employee, pay)
        })
        .collect())
}

/// The month of `on` of each employee as if he was in service for all of it, with the formulas `stated` worked out.
async fn full_months(
    tx: &mut TenantTx,
    employees: &[PayrollEmployee],
    on: NaiveDate,
    stated: &StatedFormulas,
    mut entered: HashMap<Uuid, Vec<(String, i64)>>,
) -> Result<HashMap<Uuid, (EmployeeMonth, Vec<FormulaStop>)>, AppError> {
    let first = on.with_day(1).unwrap_or(on);
    let days = (first + Months::new(1) - first).num_days();
    let settings = tenancy::current_settings(tx).await?;
    let company_work_days = (7 - i64::try_from(settings.weekend_days.len()).unwrap_or(2)).max(1);
    let ids: Vec<Uuid> = employees.iter().map(|e| e.id).collect();
    let mut facts = people::directory::employees_employed_between(tx, first, on).await?;
    facts.retain(|e| ids.contains(&e.id));
    let work_days = attendance::book::work_days_per_week(tx, &facts, on).await?;
    let policy_hours = crate::hour_policies::in_force(tx, &ids).await?;

    // Each legal entity, then each pay group of it, once.
    let mut by_entity: BTreeMap<Uuid, Vec<Uuid>> = BTreeMap::new();
    for employee in employees {
        by_entity
            .entry(employee.legal_entity_id)
            .or_default()
            .push(employee.id);
    }
    let mut group_of: HashMap<Uuid, Uuid> = HashMap::new();
    for (entity, people) in &by_entity {
        group_of.extend(crate::pay_groups::employee_groups_at(tx, *entity, first, people).await?);
    }
    let mut of_group: HashMap<Option<Uuid>, _> = HashMap::new();
    let mut out = HashMap::new();
    for employee in employees {
        let Some(contract) = employee.contract else {
            continue;
        };
        let group = group_of.get(&employee.id).copied();
        let (day_rules, rules) = match of_group.entry(group) {
            std::collections::hash_map::Entry::Occupied(known) => known.into_mut(),
            std::collections::hash_map::Entry::Vacant(new) => new.insert((
                crate::calculation_settings::day_rules(tx, group).await?,
                RunRules::of(item_rules::in_force(stated, group))?,
            )),
        };
        let mut month = EmployeeMonth {
            days_in_period: days,
            employed_days: days,
            days_before_joining: 0,
            paid_leave_x100: 0,
            earlier_pay: Vec::new(),
            days_before: Vec::new(),
            basic: contract.basic_salary,
            housing: contract.housing_allowance,
            other: contract.other_allowances,
            recurring: entered.remove(&employee.id).unwrap_or_default(),
            by_formula: BTreeMap::new(),
            bases: BTreeMap::new(),
            days_wage: None,
            weekly_hours: i64::from(contract.weekly_hours),
            work_days_per_week: work_days
                .get(&employee.id)
                .copied()
                .unwrap_or(company_work_days),
            policy_hours: policy_hours.get(&employee.id).copied(),
            absent_days: 0,
            not_worked_days: 0,
            late_minutes: 0,
            unpaid_leave_days: 0,
            days_x100: None,
            sick_reduced: Vec::new(),
            overtime_minutes: 0,
            days_added: 0,
            days_deducted: 0,
            additions: Vec::new(),
            deductions: Vec::new(),
            gosi: None,
            late_rule: LateRule::default(),
            overtime_day: Default::default(),
            overtime_premium_bp: LEGAL_OVERTIME_PREMIUM_BP,
            minutes: AttendanceMinutes::default(),
            rules: *day_rules,
            within_the_salary: false,
        };
        // Nobody reads the words here.
        let stops = rules.in_words(BTreeMap::new()).apply(&mut month);
        out.insert(employee.id, (month, stops));
    }
    Ok(out)
}

/// What a day of a disciplinary penalty is priced from, for the discipline module (T-0280 S3h): the base of the company or of the
/// employee's pay group, in force now, with his amounts on the day of the violation.
#[derive(Debug, Clone, Copy, Default)]
pub struct PenaltyWages;

impl discipline::PenaltyWage for PenaltyWages {
    fn monthly<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        employee: &'a PayrollEmployee,
        on: NaiveDate,
    ) -> discipline::PenaltyWageFuture<'a> {
        Box::pin(async move {
            let mut stated = item_rules::stated_bases(tx).await?;
            stated.retain(|(_, code), formula| code == PENALTY && formula.is_some());
            if stated.is_empty() {
                return Ok(discipline::MonthlyWage::Basic);
            }
            stated.extend(item_rules::stated(tx).await?);
            let people = std::slice::from_ref(employee);
            let days = crate::components::last_paid_days(people, on);
            let entered = crate::components::recurring_on(tx, &days).await?;
            let mut months = full_months(tx, people, on, &stated, entered).await?;
            let Some((month, stops)) = months.remove(&employee.id) else {
                return Ok(discipline::MonthlyWage::Basic);
            };
            // Nobody in his group states one, or the one that is built in.
            let Some(base) = month.bases.get(PENALTY) else {
                return Ok(discipline::MonthlyWage::Basic);
            };
            // A stopped allowance stands in the full wage with the amount entered for him, which is not what he is paid; a penalty is
            // fixed for good, so the full wage is not known then.
            let unknown = if stops.is_empty() {
                false
            } else {
                let first = on.with_day(1).unwrap_or(on);
                let entity = employee.legal_entity_id;
                let group = employee_group_at(tx, employee.id, entity, first).await?;
                let whole = item_rules::in_force(&stated, Some(group)).remove(PENALTY);
                let full = Variable::FullPackage.key();
                let names_it = |part: &Part| matches!(part, Part::Variable { key } if key == full);
                stops.iter().any(|stop| stop.code == PENALTY)
                    || whole.is_some_and(|whole| {
                        base_in(PENALTY, &whole).is_some_and(|base| base.iter().any(names_it))
                    })
            };
            if unknown {
                return Ok(discipline::MonthlyWage::NotWorkedOut);
            }
            // A day never costs more than a day of the full wage.
            let wage = base.monthly.to_halalas().ok_or_else(AppError::internal)?;
            Ok(discipline::MonthlyWage::Of(wage.min(month.monthly_wage())))
        })
    }
}
