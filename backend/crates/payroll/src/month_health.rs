//! How many salaries of a calculated run are in order (T-0280): the share on the page of a month, known without a new calculation.
//!
//! It follows [`crate::month::check`] for what STOPS a salary or the sending, from the payslips as they are stored: no contract, the
//! reasons of the bank file ([`crate::wps::skip_reasons`]), and while the run is open what [`crate::sending`] refuses. Nothing is
//! stored for it, so a check of a month without a run leaves no share behind.

use std::collections::{HashMap, HashSet};

use db::TenantTx;
use kernel::{AppError, Money};
use sqlx::types::Json;
use uuid::Uuid;

use crate::deduction_limit::{PayslipDeductionLimit, allowances};
use crate::month_overview::PayrollMonthHealth;
use crate::query_failed;
use crate::runs::{PRIOR_OVERPAYMENT, PayrollRun, RunStatus};
use crate::wps::{SkipReason, skip_reasons};
use people::payroll_details::SalaryDestination;

/// What is read of a payslip.
#[derive(Debug, sqlx::FromRow)]
struct Slip {
    run_id: Uuid,
    employee_id: Uuid,
    net_amount: i64,
    no_contract: bool,
    formula_stopped: bool,
    consent_missing: bool,
    deduction_limit: Option<Json<PayslipDeductionLimit>>,
}

/// The health of those of `runs` that are calculated and not locked, by run. The number of statements does not grow with them.
pub(crate) async fn of_runs(
    tx: &mut TenantTx,
    runs: &[&PayrollRun],
) -> Result<HashMap<Uuid, PayrollMonthHealth>, AppError> {
    let calculated = |run: &&&PayrollRun| {
        matches!(
            run.status,
            RunStatus::Calculated | RunStatus::Reviewed | RunStatus::Approved
        )
    };
    let mut found: HashMap<Uuid, PayrollMonthHealth> = runs
        .iter()
        .filter(calculated)
        .filter_map(|run| {
            let health = PayrollMonthHealth {
                people_count: 0,
                stopped_count: 0,
                calculated_at: run.calculated_at?,
            };
            Some((run.id, health))
        })
        .collect();
    if found.is_empty() {
        return Ok(found);
    }
    let open: HashSet<Uuid> = runs
        .iter()
        .filter(|run| run.status.is_open())
        .map(|run| run.id)
        .collect();
    let ids: Vec<Uuid> = found.keys().copied().collect();
    let slips: Vec<Slip> = sqlx::query_as(
        "SELECT p.run_id, p.employee_id, p.net_amount, 'NO_CONTRACT' = ANY(p.warnings) AS no_contract, \
                COALESCE(p.facts->'formula_stops', '[]'::jsonb) <> '[]'::jsonb AS formula_stopped, \
                EXISTS (SELECT 1 FROM payroll_run_entries e WHERE e.tenant_id = p.tenant_id AND e.run_id = p.run_id \
                          AND e.employee_id = p.employee_id AND e.kind = 'DEDUCTION' AND e.code = $3 \
                          AND e.consent_on IS NULL) AS consent_missing, \
                NULLIF(p.facts->'deduction_limit', 'null'::jsonb) AS deduction_limit \
         FROM payroll_payslips p WHERE p.tenant_id = $1 AND p.run_id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(ids)
    .bind(PRIOR_OVERPAYMENT)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the health of runs"))?;
    let people: Vec<Uuid> = slips.iter().map(|slip| slip.employee_id).collect();
    let bank = people::payroll::bank_facts(tx, &people).await?;
    let decisions = allowances(tx, &people).await?;
    let cash_exempt = tenancy::settings::pays_wages_in_cash(tx).await?;
    for slip in slips {
        let Some(health) = found.get_mut(&slip.run_id) else {
            continue;
        };
        let facts = bank.get(&slip.employee_id);
        let unpaid = skip_reasons(
            Money::from_halalas(slip.net_amount),
            facts.map_or(SalaryDestination::BankAccountKsa, |f| f.destination),
            facts.is_some_and(|f| f.account_complete),
            facts.is_some_and(|f| f.has_id_number),
        )
        .into_iter()
        // Paid in cash with the company's exemption: a way of paying, not a fault.
        .any(|reason| !(matches!(reason, SkipReason::Cash) && cash_exempt));
        let over = slip
            .deduction_limit
            .is_some_and(|limit| limit.is_over(decisions.get(&slip.employee_id)));
        let refused =
            open.contains(&slip.run_id) && (slip.formula_stopped || slip.consent_missing || over);
        health.people_count += 1;
        health.stopped_count += i64::from(slip.no_contract || unpaid || refused);
    }
    Ok(found)
}
