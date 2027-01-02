//! Who a calculated run does not pay, and why (card T-0244 slice 7). The calculation stores one row per payslip it does
//! not pay ([`store`], migration 0098), with the first reason that applies:
//!
//! 1. SALARY_HELD: a court hold of this month or before ([`crate::holds`]) kept back his whole net. His payslip is
//!    calculated as for everybody, with the kept part as a deduction line; a hold that keeps only a part leaves him
//!    paid, so it is no reason here.
//! 2. NO_CONTRACT / CONTRACT_ENDED: no contract covers the month; the code is the one [`crate::month::check`] gives.
//! 3. NET_NEGATIVE / NET_ZERO: nothing to pay ([`crate::wps::SkipReason::NetNotPositive`]).
//!
//! There is no rule of its own here: the reasons are read from the payslips the calculation has just written and from
//! the same helpers the month check uses. Every excluded person still has his payslip; the rows go with it when the run
//! is calculated again or deleted. The bank file's own skips (no IBAN, no identity number) are not "left out": he is
//! paid, only not through the bank file.

use std::collections::{BTreeMap, HashMap, HashSet};

use access::Caller;
use db::TenantTx;
use kernel::{AppError, Money};
use serde::Serialize;
use uuid::Uuid;

use crate::corrections::held_to_give_back;
use crate::group_rights::{GroupRight, on_run};
use crate::month::{ended_before, net_code};
use crate::payslips::PayslipEmployee;
use crate::runs::{PayrollRun, RunStatus, load};
use crate::wps::{SkipReason, skip_reasons};
use crate::{Payroll, conflict, query_failed};
use people::payroll_details::SalaryDestination;

/// Why a run does not pay a person.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PayrollExclusionReason {
    /// A court hold (`hold_id`) kept back the whole net; it is given back once the hold is released.
    SalaryHeld,
    /// No contract covers the month.
    NoContract,
    /// His last contract ended before the month.
    ContractEnded,
    /// Deductions take the whole pay.
    NetZero,
    /// Deductions are above the pay.
    NetNegative,
}

impl PayrollExclusionReason {
    pub const fn code(self) -> &'static str {
        match self {
            PayrollExclusionReason::SalaryHeld => "SALARY_HELD",
            PayrollExclusionReason::NoContract => "NO_CONTRACT",
            PayrollExclusionReason::ContractEnded => "CONTRACT_ENDED",
            PayrollExclusionReason::NetZero => "NET_ZERO",
            PayrollExclusionReason::NetNegative => "NET_NEGATIVE",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        [
            PayrollExclusionReason::SalaryHeld,
            PayrollExclusionReason::NoContract,
            PayrollExclusionReason::ContractEnded,
            PayrollExclusionReason::NetZero,
            PayrollExclusionReason::NetNegative,
        ]
        .into_iter()
        .find(|reason| reason.code() == value)
    }
}

/// One person a run does not pay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollExcludedPerson {
    pub employee: PayslipEmployee,
    /// The net pay of his payslip in this run: zero or below (what a hold kept is a deduction line of the payslip).
    pub net_amount: Money,
    /// SALARY_HELD: the hold (`/v1/payroll/employees/{employee_id}/salary-holds`); null otherwise.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub hold_id: Option<Uuid>,
    /// Halalas a court hold kept back of his payslip in this run: what this run kept (its SALARY_HELD lines), also
    /// after a give-back returned it (then `given_back` is true). Null when it kept nothing.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub held_amount: Option<Money>,
    /// True when the release of a cancelled court order gave `held_amount` back (a payslip correction of this month
    /// that the next run pays); false otherwise.
    pub given_back: bool,
}

/// The people left out for one reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollExclusionGroup {
    pub reason: PayrollExclusionReason,
    /// = the number of `people`.
    pub count: i64,
    /// By employee code.
    pub people: Vec<PayrollExcludedPerson>,
}

/// Who a calculated run does not pay, grouped by reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollRunExclusions {
    pub run_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
    pub status: RunStatus,
    /// Everybody left out (= the summary's `counts.left_out`).
    pub total: i64,
    /// In the order of the reasons (SALARY_HELD first); a reason nobody has is not listed.
    pub groups: Vec<PayrollExclusionGroup>,
}

/// Writes who `run` does not pay, from its payslips as the calculation has just written them. In the calculation's
/// transaction, after the payslips (the rows of an earlier calculation went with its payslips).
pub(crate) async fn store(tx: &mut TenantTx, run: &PayrollRun) -> Result<(), AppError> {
    let from = run.period_start.as_naive();
    let rows: Vec<(Uuid, i64, bool, Option<Uuid>)> = sqlx::query_as(
        "SELECT p.employee_id, p.net_amount, 'NO_CONTRACT' = ANY(p.warnings), \
                (SELECT h.id FROM payroll_salary_holds h WHERE h.tenant_id = p.tenant_id \
                   AND h.employee_id = p.employee_id AND h.from_month <= $3 AND h.cancel_reference IS NULL \
                   AND (h.released_at IS NULL OR $3 <= h.to_month) \
                   AND EXISTS (SELECT 1 FROM jsonb_array_elements(p.lines) AS l(line) \
                               WHERE l.line->>'code' = $4)) \
         FROM payroll_payslips p WHERE p.tenant_id = $1 AND p.run_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run.id)
    .bind(from)
    .bind(crate::holds::LINE_CODE)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the payslips left out of a run"))?;
    let without_contract: Vec<Uuid> = rows
        .iter()
        .filter(|(_, _, no_contract, _)| *no_contract)
        .map(|(employee, ..)| *employee)
        .collect();
    let ended = if without_contract.is_empty() {
        Vec::new()
    } else {
        people::payroll::contracts_ended_before(tx, &without_contract, from).await?
    };
    let (mut held, mut holds) = (Vec::new(), Vec::new());
    let (mut others, mut codes) = (Vec::new(), Vec::new());
    for (employee, net, no_contract, hold) in rows {
        // Kept back whole: a part kept back leaves him paid.
        if let Some(hold) = hold.filter(|_| net <= 0) {
            held.push(employee);
            holds.push(hold);
            continue;
        }
        let code = if no_contract {
            Some(match ended_before(&ended, employee, from) {
                Some(_) => PayrollExclusionReason::ContractEnded.code(),
                None => PayrollExclusionReason::NoContract.code(),
            })
        } else {
            let net = Money::from_halalas(net);
            // The bank file's rule; a missing IBAN or identity number does not leave him out.
            skip_reasons(net, SalaryDestination::BankAccountKsa, true, true)
                .contains(&SkipReason::NetNotPositive)
                .then(|| net_code(net))
        };
        if let Some(code) = code {
            others.push(employee);
            codes.push(code.to_owned());
        }
    }
    if !held.is_empty() {
        sqlx::query(
            "INSERT INTO payroll_run_exclusions (tenant_id, run_id, employee_id, reason_code, hold_id) \
             SELECT $1, $2, employee_id, 'SALARY_HELD', hold_id FROM unnest($3::uuid[], $4::uuid[]) AS x (employee_id, hold_id)",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(run.id)
        .bind(&held)
        .bind(&holds)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("store held salaries of a run"))?;
    }
    if !others.is_empty() {
        sqlx::query(
            "INSERT INTO payroll_run_exclusions (tenant_id, run_id, employee_id, reason_code) \
             SELECT $1, $2, employee_id, reason_code FROM unnest($3::uuid[], $4::text[]) AS x (employee_id, reason_code)",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(run.id)
        .bind(&others)
        .bind(&codes)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("store people left out of a run"))?;
    }
    Ok(())
}

/// Whom `run_id` leaves out, and why.
pub(crate) async fn reasons_of(
    tx: &mut TenantTx,
    run_id: Uuid,
) -> Result<HashMap<Uuid, PayrollExclusionReason>, AppError> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT employee_id, reason_code FROM payroll_run_exclusions WHERE tenant_id = $1 AND run_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read why a run leaves people out"))?;
    rows.into_iter()
        .map(|(employee, code)| {
            PayrollExclusionReason::from_db(&code)
                .map(|reason| (employee, reason))
                .ok_or_else(AppError::internal)
        })
        .collect()
}

/// Of the calculated run `run_id` with these `payslips`: how many people it leaves out, and the net in halalas of those it pays (= the
/// summary's `counts.left_out` and `in_run.net`).
pub(crate) async fn paid_by_run(
    tx: &mut TenantTx,
    run_id: Uuid,
    payslips: &[crate::payslips::Payslip],
) -> Result<(usize, i64), AppError> {
    let left_out = reasons_of(tx, run_id).await?;
    let paid = payslips
        .iter()
        .filter(|slip| !left_out.contains_key(&slip.employee_id))
        .map(|slip| slip.net_amount.halalas())
        .sum();
    Ok((left_out.len(), paid))
}

/// How many people `run_id` leaves out for each reason, in the order of the reasons; a reason nobody has is not
/// listed (the run summary PDF, T-0244 S9).
pub(crate) async fn counts_by_reason(
    tx: &mut TenantTx,
    run_id: Uuid,
) -> Result<Vec<(PayrollExclusionReason, i64)>, AppError> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT reason_code, count(*) FROM payroll_run_exclusions WHERE tenant_id = $1 AND run_id = $2 \
         GROUP BY reason_code",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("count the people left out of a run by reason"))?;
    let mut counts = rows
        .into_iter()
        .map(|(code, people)| {
            PayrollExclusionReason::from_db(&code)
                .map(|reason| (reason, people))
                .ok_or_else(AppError::internal)
        })
        .collect::<Result<Vec<_>, _>>()?;
    counts.sort_by_key(|(reason, _)| *reason);
    Ok(counts)
}

/// Needs `payroll.run.read`. 404 unknown run (another company's too); 409 `status` NOT_CALCULATED for a DRAFT run.
/// Names and amounts are those of the payslips; nothing is calculated here.
pub async fn of_run(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
) -> Result<PayrollRunExclusions, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::View, run_id).await?;
    let run = load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    if run.status == RunStatus::Draft {
        return Err(conflict(
            "The run has no payslips yet: calculate it first.",
            "status",
            "NOT_CALCULATED",
        ));
    }
    let rows: Vec<(Uuid, String, Option<Uuid>, i64, i64)> = sqlx::query_as(
        "SELECT x.employee_id, x.reason_code, x.hold_id, p.net_amount, \
                (SELECT coalesce(sum((l.line->>'amount')::bigint), 0)::bigint FROM jsonb_array_elements(p.lines) AS l(line) \
                  WHERE l.line->>'code' = $3 AND l.line->>'kind' = 'DEDUCTION') \
         FROM payroll_run_exclusions x \
         JOIN payroll_payslips p ON p.tenant_id = x.tenant_id AND p.run_id = x.run_id AND p.employee_id = x.employee_id \
         WHERE x.tenant_id = $1 AND x.run_id = $2 ORDER BY p.employee_code, x.employee_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(crate::holds::LINE_CODE)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("read the people left out of a run"))?;
    let employees: Vec<Uuid> = rows.iter().map(|row| row.0).collect();
    // Given back = the standing lines of the payslip (its last correction that stands) keep nothing any more.
    let mut given_back = HashSet::new();
    for (employee, _, _, _, held) in &rows {
        if *held > 0 && held_to_give_back(&mut tx, run_id, *employee).await?.amount == 0 {
            given_back.insert(*employee);
        }
    }
    let facts: HashMap<Uuid, PayslipEmployee> = people::payroll::row_facts(&mut tx, &employees)
        .await?
        .into_iter()
        .map(|facts| (facts.employee_id, PayslipEmployee::from(facts)))
        .collect();
    tx.commit().await?;
    let total = i64::try_from(rows.len()).unwrap_or(i64::MAX);
    let mut groups: BTreeMap<PayrollExclusionReason, Vec<PayrollExcludedPerson>> = BTreeMap::new();
    for (employee, code, hold_id, net, held) in rows {
        let reason = PayrollExclusionReason::from_db(&code).ok_or_else(AppError::internal)?;
        let returned = given_back.contains(&employee);
        let employee = facts
            .get(&employee)
            .cloned()
            .ok_or_else(AppError::internal)?;
        groups
            .entry(reason)
            .or_default()
            .push(PayrollExcludedPerson {
                employee,
                net_amount: Money::from_halalas(net),
                hold_id,
                held_amount: (held > 0).then(|| Money::from_halalas(held)),
                given_back: returned,
            });
    }
    Ok(PayrollRunExclusions {
        run_id,
        month: run.month,
        status: run.status,
        total,
        groups: groups
            .into_iter()
            .map(|(reason, people)| PayrollExclusionGroup {
                reason,
                count: i64::try_from(people.len()).unwrap_or(i64::MAX),
                people,
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_reason_reads_back_from_its_code() {
        for reason in [
            PayrollExclusionReason::SalaryHeld,
            PayrollExclusionReason::NoContract,
            PayrollExclusionReason::ContractEnded,
            PayrollExclusionReason::NetZero,
            PayrollExclusionReason::NetNegative,
        ] {
            assert_eq!(PayrollExclusionReason::from_db(reason.code()), Some(reason));
        }
        assert_eq!(PayrollExclusionReason::from_db("NO_IBAN"), None);
    }
}
