//! The wage of a full month on one day, for the modules above (T-0280 S4a: the end of service): the contract's three amounts
//! and every recurring allowance of the person, each one that has a formula with what the formula gives for a full month. The
//! same items and the same formulas as a run that is calculated now for the month of that day. A formula changed later
//! changes what this answers; whoever keeps the amount keeps it himself.

use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, NaiveDate};
use db::TenantTx;
use kernel::AppError;
use people::payroll::PayrollEmployee;
use tenancy::settings::OvertimeDayRule;
use uuid::Uuid;

use crate::calc::{
    AttendanceMinutes, ByFormula, DayRules, EmployeeMonth, HOUSING, LEGAL_OVERTIME_PREMIUM_BP,
    LateRule,
};
use crate::components::{current_names, last_paid_days, recurring_on};
use crate::item_rules::{RunRules, in_force, names_of, stated};
use crate::query_failed;

/// One item of the wage.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WageItem {
    /// Halalas a month.
    pub amount: i64,
    /// A formula gives it.
    pub by_formula: bool,
    /// Its formula cannot be worked out for him, so `amount` is only the amount entered: not to be paid on.
    pub stopped: bool,
}

/// One recurring allowance of the company's list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WageAllowance {
    pub code: String,
    /// The names the list has now.
    pub name_ar: String,
    pub name_en: String,
    pub item: WageItem,
}

/// The wage of a full month.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FullWage {
    pub basic: i64,
    /// Never below the contract's amount.
    pub housing: WageItem,
    pub other: i64,
    pub allowances: Vec<WageAllowance>,
}

/// The full wage on `on` of those of `employees`, all of `legal_entity_id`, who have a contract. No permission check; only
/// reads.
pub async fn full_wages(
    tx: &mut TenantTx,
    legal_entity_id: Uuid,
    employees: &[PayrollEmployee],
    on: NaiveDate,
) -> Result<HashMap<Uuid, FullWage>, AppError> {
    let mut recurring = recurring_on(tx, &last_paid_days(employees, on)).await?;
    let names = current_names(tx).await?;
    let rules = Rules::load(tx, legal_entity_id, employees, on).await?;
    let words = names_of(&names);
    let spoken: HashMap<_, _> = rules
        .by_group
        .iter()
        .map(|(group, rules)| (*group, rules.in_words(words.clone())))
        .collect();
    let days = days_in_month(on)?;
    let mut out = HashMap::new();
    for employee in employees {
        let Some(contract) = employee.contract else {
            continue;
        };
        let mut month = EmployeeMonth {
            days_in_period: days,
            employed_days: days,
            days_before_joining: 0,
            basic: contract.basic_salary,
            housing: contract.housing_allowance,
            other: contract.other_allowances,
            recurring: recurring.remove(&employee.id).unwrap_or_default(),
            by_formula: BTreeMap::new(),
            days_wage: None,
            weekly_hours: i64::from(contract.weekly_hours),
            work_days_per_week: rules.work_days(employee.id),
            absent_days: 0,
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
            overtime_day: OvertimeDayRule::default(),
            overtime_premium_bp: LEGAL_OVERTIME_PREMIUM_BP,
            minutes: AttendanceMinutes::default(),
            rules: DayRules::default(),
        };
        if let Some(rules) = spoken.get(&rules.groups.get(&employee.id).copied()) {
            rules.apply(&mut month);
        }
        let item = |code: &str, amount: i64| match month.by_formula.get(code) {
            None => WageItem {
                amount,
                ..WageItem::default()
            },
            Some(ByFormula::Pays { full, .. }) => WageItem {
                amount: *full,
                by_formula: true,
                stopped: false,
            },
            Some(ByFormula::Stopped) => WageItem {
                amount,
                by_formula: true,
                stopped: true,
            },
        };
        let allowances = month.recurring.iter().map(|(code, amount)| {
            let (name_ar, name_en) = names.get(code).map_or_else(
                || (code.clone(), code.clone()),
                |name| (name.name_ar.clone(), name.name_en.clone()),
            );
            WageAllowance {
                code: code.clone(),
                name_ar,
                name_en,
                item: item(code, *amount),
            }
        });
        let wage = FullWage {
            basic: month.basic,
            housing: item(HOUSING, month.housing),
            other: month.other,
            allowances: allowances.collect(),
        };
        out.insert(employee.id, wage);
    }
    Ok(out)
}

fn days_in_month(on: NaiveDate) -> Result<i64, AppError> {
    let first = on.with_day(1).ok_or_else(AppError::internal)?;
    let next = first
        .checked_add_months(chrono::Months::new(1))
        .ok_or_else(AppError::internal)?;
    Ok((next - first).num_days())
}

/// The formulas in force, by pay group, and what only they need to know of the people.
#[derive(Default)]
struct Rules {
    /// None: the company's, for who is placed in no group that states its own.
    by_group: HashMap<Option<Uuid>, RunRules>,
    groups: HashMap<Uuid, Uuid>,
    work_days: HashMap<Uuid, i64>,
    company_work_days: i64,
}

impl Rules {
    async fn load(
        tx: &mut TenantTx,
        legal_entity_id: Uuid,
        employees: &[PayrollEmployee],
        on: NaiveDate,
    ) -> Result<Self, AppError> {
        let stated = stated(tx).await?;
        if stated.is_empty() {
            return Ok(Rules::default());
        }
        // Not `default_group`, which makes a missing one: this only reads.
        let default: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM payroll_pay_groups WHERE tenant_id = $1 AND legal_entity_id = $2 AND is_default",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(legal_entity_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("find the default pay group"))?;
        let people: Vec<(Uuid, Uuid)> = employees.iter().map(|e| (e.id, legal_entity_id)).collect();
        let defaults = default.map(|group| (legal_entity_id, group)).into_iter();
        let month = on.with_day(1).ok_or_else(AppError::internal)?;
        let groups =
            crate::pay_groups::groups_of_people(tx, month, &people, &defaults.collect()).await?;
        let mut by_group = HashMap::new();
        for group in groups.values().copied().map(Some).chain([None]) {
            if let std::collections::hash_map::Entry::Vacant(free) = by_group.entry(group) {
                free.insert(RunRules::of(in_force(&stated, group))?);
            }
        }
        let settings = tenancy::current_settings(tx).await?;
        let weekend = i64::try_from(settings.weekend_days.len()).unwrap_or(2);
        let facts: Vec<_> = people::directory::employees_employed_between(tx, on, on)
            .await?
            .into_iter()
            .filter(|facts| employees.iter().any(|e| e.id == facts.id))
            .collect();
        Ok(Rules {
            by_group,
            groups,
            work_days: attendance::book::work_days_per_week(tx, &facts, on).await?,
            company_work_days: (7 - weekend).max(1),
        })
    }

    fn work_days(&self, employee: Uuid) -> i64 {
        let own = self.work_days.get(&employee).copied();
        own.unwrap_or(self.company_work_days)
    }
}
