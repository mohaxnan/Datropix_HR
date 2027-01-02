//! What a person was paid by before his pay changed inside a month (T-0280 S7), for a run that pays a change from its day
//! ([`crate::calc::SalaryChangeInMonth::FromItsDay`]).
//!
//! A change is any day on which another pay starts to be in force: a salary change, another contract, a recurring allowance
//! that starts or ends. Each stretch of days before the last change is read at the pay of its last day, by the same rules as
//! the month itself. Days without a contract between two contracts are left to the month: they are paid at the pay of its last day, as
//! in a run that pays the whole month by it. The payslip counts them beside the days before the change.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, CivilDate};
use people::pay_changes::PayAmounts;
use people::payroll::PayrollEmployee;
use uuid::Uuid;

use crate::calc::EmployeeMonth;
use crate::components::{last_paid_days, recurring_on};
use crate::payslips::{PayComponentName, PayslipSalaryChange, PayslipSalaryChangeItem};
use crate::query_failed;

/// The pay of some days of the month, in their order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Stretch {
    pub days: i64,
    /// Days without a contract beside them: after them, or before them when there is no stretch before.
    pub without_contract: i64,
    /// The day on which the next pay starts.
    pub until: NaiveDate,
    pub pay: PayAmounts,
    pub recurring: Vec<(String, i64)>,
}

impl Stretch {
    /// `basis` with this pay, before its formulas are worked out.
    pub(crate) fn month(self, basis: &EmployeeMonth) -> EmployeeMonth {
        EmployeeMonth {
            basic: self.pay.basic_salary,
            housing: self.pay.housing_allowance,
            other: self.pay.other_allowances,
            recurring: self.recurring,
            ..basis.clone()
        }
    }
}

/// By employee; nobody without a change inside `from..=to`.
pub(crate) async fn stretches(
    tx: &mut TenantTx,
    employees: &[PayrollEmployee],
    from: NaiveDate,
    to: NaiveDate,
) -> Result<HashMap<Uuid, Vec<Stretch>>, AppError> {
    let last_days: HashMap<Uuid, NaiveDate> = last_paid_days(employees, to).into_iter().collect();
    let spans: Vec<(Uuid, NaiveDate, NaiveDate)> = employees
        .iter()
        .filter(|e| e.contract.is_some())
        .filter_map(|e| Some((e.id, e.hire_date.max(from), *last_days.get(&e.id)?)))
        .collect();
    let found = of_spans(tx, &spans, false).await?;
    Ok(found
        .into_iter()
        .map(|(employee, stretches)| {
            (
                employee,
                stretches.into_iter().map(|(_, one)| one).collect(),
            )
        })
        .collect())
}

/// The pay of every day of `spans`, which end before the month that counts them begins (T-0288), with the days of each stretch.
pub(crate) async fn of_days_before(
    tx: &mut TenantTx,
    spans: &[(Uuid, NaiveDate, NaiveDate)],
) -> Result<HashMap<Uuid, Vec<DatedStretch>>, AppError> {
    of_spans(tx, spans, true).await
}

/// (first day, last day) of a stretch with its pay.
pub(crate) type DatedStretch = ((NaiveDate, NaiveDate), Stretch);

/// The stretches of each span in their order, without the one after the last change unless `to_the_end`.
async fn of_spans(
    tx: &mut TenantTx,
    spans: &[(Uuid, NaiveDate, NaiveDate)],
    to_the_end: bool,
) -> Result<HashMap<Uuid, Vec<DatedStretch>>, AppError> {
    let mut starts: HashMap<Uuid, BTreeSet<NaiveDate>> = HashMap::new();
    let of_contracts = people::payroll::pay_starts(tx, spans).await?;
    let of_allowances = allowance_starts(tx, spans).await?;
    for (employee, day) in of_contracts.into_iter().chain(of_allowances) {
        starts.entry(employee).or_default().insert(day);
    }
    // (person, first day, last day) of each stretch: the n-th of everybody is read together.
    let mut rounds: Vec<Vec<(Uuid, NaiveDate, NaiveDate)>> = Vec::new();
    for (employee, first, last) in spans {
        let mut begins = *first;
        let starts = starts.remove(employee).into_iter().flatten();
        let end = last.succ_opt().filter(|_| to_the_end);
        for (round, next) in starts.chain(end).enumerate() {
            let Some(last) = next.pred_opt() else {
                continue;
            };
            if rounds.len() == round {
                rounds.push(Vec::new());
            }
            if let Some(of_round) = rounds.get_mut(round) {
                of_round.push((*employee, begins, last));
            }
            begins = next;
        }
    }
    let mut found: HashMap<Uuid, Vec<DatedStretch>> = HashMap::new();
    let mut without: HashMap<Uuid, i64> = HashMap::new();
    for round in rounds {
        let days: Vec<(Uuid, NaiveDate)> = round.iter().map(|(id, _, last)| (*id, *last)).collect();
        let pays = people::payroll::pay_on(tx, &days).await?;
        let mut recurring = recurring_on(tx, &days).await?;
        for (employee, first, last) in round {
            let days = (last - first).num_days() + 1;
            let until = last.succ_opt().unwrap_or(last);
            let Some(pay) = pays.get(&employee) else {
                match found
                    .get_mut(&employee)
                    .and_then(|of_his| of_his.last_mut())
                {
                    Some((_, before)) => {
                        before.without_contract += days;
                        before.until = until;
                    }
                    None => *without.entry(employee).or_default() += days,
                }
                continue;
            };
            let stretch = Stretch {
                days,
                without_contract: without.remove(&employee).unwrap_or(0),
                until,
                pay: *pay,
                recurring: recurring.remove(&employee).unwrap_or_default(),
            };
            found
                .entry(employee)
                .or_default()
                .push(((first, last), stretch));
        }
    }
    Ok(found)
}

/// The full monthly pay by code of some days of the month; else as [`Stretch`].
pub(crate) struct PaidThen {
    pub days: i64,
    pub without_contract: i64,
    pub until: NaiveDate,
    pub parts: BTreeMap<String, i64>,
}

/// What changed on each of the days on which another pay starts, for the payslip (T-0280 S7); who changed it is read with the
/// payslip ([`crate::payslips::get`]). A day on which no amount moved (the same pay in another contract) is none: its days
/// belong to the next change.
pub(crate) fn changes(
    before: &[PaidThen],
    now: &EmployeeMonth,
    names: &HashMap<String, PayComponentName>,
) -> Vec<PayslipSalaryChange> {
    let last = now.parts_of_a_full_month();
    let after = before.iter().skip(1).map(|then| &then.parts).chain([&last]);
    let (mut days, mut without_contract) = (0, 0);
    let mut found = Vec::new();
    for (then, next) in before.iter().zip(after) {
        days += then.days;
        without_contract += then.without_contract;
        let codes: BTreeSet<&String> = then.parts.keys().chain(next.keys()).collect();
        let items: Vec<PayslipSalaryChangeItem> = codes
            .into_iter()
            .filter_map(|code| {
                let of = |parts: &BTreeMap<String, i64>| parts.get(code).copied().unwrap_or(0);
                let (before, now) = (of(&then.parts), of(next));
                let name = names.get(code);
                (before != now).then(|| PayslipSalaryChangeItem {
                    code: code.clone(),
                    name_ar: name.map(|name| name.name_ar.clone()),
                    name_en: name.map(|name| name.name_en.clone()),
                    before,
                    now,
                })
            })
            .collect();
        if items.is_empty() {
            continue;
        }
        found.push(PayslipSalaryChange {
            effective_from: CivilDate::from_naive(then.until),
            days: std::mem::take(&mut days),
            days_without_contract: std::mem::take(&mut without_contract),
            monthly_wage_before: then.parts.values().sum(),
            monthly_wage_now: next.values().sum(),
            items,
            recorded: Vec::new(),
        });
    }
    found
}

/// The days inside each span, after its first, on which a recurring allowance starts or is no longer paid.
async fn allowance_starts(
    tx: &mut TenantTx,
    spans: &[(Uuid, NaiveDate, NaiveDate)],
) -> Result<Vec<(Uuid, NaiveDate)>, AppError> {
    let ids: Vec<Uuid> = spans.iter().map(|(id, ..)| *id).collect();
    let firsts: Vec<NaiveDate> = spans.iter().map(|(_, first, _)| *first).collect();
    let lasts: Vec<NaiveDate> = spans.iter().map(|(.., last)| *last).collect();
    sqlx::query_as(
        "SELECT DISTINCT s.employee_id, d.day \
         FROM UNNEST($2::uuid[], $3::date[], $4::date[]) AS s (employee_id, first, last) \
         JOIN payroll_pay_components c ON c.tenant_id = $1 AND c.employee_id = s.employee_id \
         CROSS JOIN LATERAL (VALUES (c.effective_from), (c.effective_to + 1)) AS d (day) \
         WHERE d.day > s.first AND d.day <= s.last",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&ids)
    .bind(&firsts)
    .bind(&lasts)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read when allowances change in a month"))
}
