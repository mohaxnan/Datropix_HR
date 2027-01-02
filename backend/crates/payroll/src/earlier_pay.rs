//! What a person was paid by before his pay changed inside a month (T-0280 S7), for a run that pays a change from its day
//! ([`crate::calc::SalaryChangeInMonth::FromItsDay`]).
//!
//! A change is any day on which another pay starts to be in force: a salary change, another contract, a recurring allowance
//! that starts or ends. Each stretch of days before the last change is read at the pay of its last day, by the same rules as
//! the month itself. Days without a contract between two contracts are a stretch of their own and are left to the month: they are paid
//! at the pay of its last day, as in a run that pays the whole month by it.

use std::collections::{BTreeSet, HashMap};

use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use people::pay_changes::PayAmounts;
use people::payroll::PayrollEmployee;
use uuid::Uuid;

use crate::components::{last_paid_days, recurring_on};
use crate::query_failed;

/// The pay of some days of the month, in their order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Stretch {
    pub days: i64,
    pub pay: PayAmounts,
    pub recurring: Vec<(String, i64)>,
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
    let mut starts: HashMap<Uuid, BTreeSet<NaiveDate>> = HashMap::new();
    let of_contracts = people::payroll::pay_starts(tx, &spans).await?;
    let of_allowances = allowance_starts(tx, &spans).await?;
    for (employee, day) in of_contracts.into_iter().chain(of_allowances) {
        starts.entry(employee).or_default().insert(day);
    }
    // (person, days, last day) of each stretch: the n-th of everybody is read together.
    let mut rounds: Vec<Vec<(Uuid, i64, NaiveDate)>> = Vec::new();
    for (employee, first, _) in &spans {
        let mut begins = *first;
        for (round, next) in starts.remove(employee).into_iter().flatten().enumerate() {
            let Some(last) = next.pred_opt() else {
                continue;
            };
            if rounds.len() == round {
                rounds.push(Vec::new());
            }
            if let Some(of_round) = rounds.get_mut(round) {
                of_round.push((*employee, (next - begins).num_days(), last));
            }
            begins = next;
        }
    }
    let mut found: HashMap<Uuid, Vec<Stretch>> = HashMap::new();
    for round in rounds {
        let days: Vec<(Uuid, NaiveDate)> = round.iter().map(|(id, _, last)| (*id, *last)).collect();
        let pays = people::payroll::pay_on(tx, &days).await?;
        let mut recurring = recurring_on(tx, &days).await?;
        for (employee, days, _) in round {
            let Some(pay) = pays.get(&employee) else {
                continue;
            };
            found.entry(employee).or_default().push(Stretch {
                days,
                pay: *pay,
                recurring: recurring.remove(&employee).unwrap_or_default(),
            });
        }
    }
    Ok(found)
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
