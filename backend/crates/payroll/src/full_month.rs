//! What an employee's fixed pay is for a full month with the formulas of the company (T-0280 S3b): the amounts that "the full
//! wage" consists of besides the basic salary and the contract's other amount. For whoever needs the last actual wage outside
//! a payroll run, such as the end of service.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::{Datelike, Months, NaiveDate};
use db::TenantTx;
use kernel::AppError;
use people::payroll::PayrollEmployee;
use uuid::Uuid;

use crate::calc::{AttendanceMinutes, BASIC, EmployeeMonth, LEGAL_OVERTIME_PREMIUM_BP, LateRule};
use crate::formula::{Part, Variable};
use crate::item_base::{PENALTY, base_in};
use crate::item_rules::{self, FormulaStop, RunRules, StatedFormulas};
use crate::pay_groups::of_people_on;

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
/// run that was sent keeps the one it used. The group is the one he was in on `on`, in his legal entity of that day,
/// wherever he is now. Somebody without a contract is left out. No permission check; the caller decides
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

/// The pay group of each employee on `on`, in his legal entity of that day.
async fn groups_then(
    tx: &mut TenantTx,
    employees: &[PayrollEmployee],
    on: NaiveDate,
) -> Result<HashMap<Uuid, Uuid>, AppError> {
    let now: Vec<(Uuid, Uuid)> = employees
        .iter()
        .map(|employee| (employee.id, employee.legal_entity_id))
        .collect();
    let then = people::entities::entities_on(tx, &now, on).await?;
    of_people_on(tx, on, &then.into_iter().collect::<Vec<_>>()).await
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

    let group_of = groups_then(tx, employees, on).await?;
    // Each pay group once.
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
/// employee's pay group on the day of the violation, in force now, with his amounts on that day. The discipline module keeps the amount
/// when it records the penalty, so a later move or formula changes no recorded one.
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
            let group = groups_then(tx, people, on).await?.remove(&employee.id);
            let whole = item_rules::in_force(&stated, group).remove(PENALTY);
            let named = whole
                .as_deref()
                .and_then(|whole| base_in(PENALTY, whole))
                .unwrap_or_default();
            // A stopped allowance stands in the full wage with the amount entered for him, which is not what he is paid; a penalty is
            // fixed for good, so the full wage is not known then.
            let full = Variable::FullPackage.key();
            let of_all =
                |part: &Part| matches!(part, Part::Variable { key } if key.as_str() == full);
            let unknown = !stops.is_empty()
                && (stops.iter().any(|stop| stop.code == PENALTY) || named.iter().any(of_all));
            if unknown {
                return Ok(discipline::MonthlyWage::NotWorkedOut);
            }
            // A day never costs more than a day of the full wage.
            let wage = base.monthly.to_halalas().ok_or_else(AppError::internal)?;
            Ok(discipline::MonthlyWage::Of {
                monthly: wage.min(month.monthly_wage()),
                items: items_of(named, &month.parts_of_a_full_month()),
            })
        })
    }
}

/// The codes of the pay items the base `named` is worked out from, of those with an amount in `parts`, his full month: of the full wage
/// all of them. The basic salary first, the others by their code.
fn items_of(named: &[Part], parts: &BTreeMap<String, i64>) -> Vec<String> {
    let mut codes = BTreeSet::new();
    for part in named {
        match part {
            Part::Variable { key } if key == Variable::FullPackage.key() => {
                codes.extend(parts.keys().map(String::as_str));
            }
            Part::Variable { key } if key == Variable::BasicSalary.key() => {
                codes.insert(BASIC);
            }
            Part::Item { code } => {
                codes.insert(code.as_str());
            }
            _ => {}
        }
    }
    let has = |code: &str| parts.get(code).is_some_and(|amount| *amount > 0);
    let basic = codes.remove(BASIC).then_some(BASIC);
    basic
        .into_iter()
        .chain(codes.into_iter().filter(|code| has(code)))
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formula::Operator;

    #[test]
    fn the_items_of_a_base_are_those_he_has() {
        let parts: BTreeMap<String, i64> = [
            ("BASIC", 800_000),
            ("HOUSING", 200_000),
            ("OTHER", 0),
            ("FOOD", 30_000),
            ("PAY_X", 50_000),
        ]
        .into_iter()
        .map(|(code, amount)| (code.to_owned(), amount))
        .collect();
        let var = |variable: Variable| Part::Variable {
            key: variable.key().to_owned(),
        };
        let item = |code: &str| Part::Item {
            code: code.to_owned(),
        };
        let plus = Part::Operator {
            name: Operator::Plus,
        };
        assert_eq!(
            items_of(&[var(Variable::FullPackage)], &parts),
            ["BASIC", "FOOD", "HOUSING", "PAY_X"]
        );
        let base = [
            item("PAY_X"),
            plus.clone(),
            var(Variable::BasicSalary),
            plus,
            item("PAY_Y"),
        ];
        assert_eq!(items_of(&base, &parts), ["BASIC", "PAY_X"]);
    }
}
