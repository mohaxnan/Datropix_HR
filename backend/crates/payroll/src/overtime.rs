//! Is the overtime of a calculated run still priced with the company's rule? (card T-0218). Every
//! OVERTIME line keeps the rule it was priced with ([`crate::calc::OvertimeBasis`]), so nothing has to
//! be told about a change of the setting. A line from before T-0218 has none: its run is out of date
//! too, whatever the result of a new calculation is. Since T-0237 the line also keeps the premium of the
//! employee's overtime policy; a policy that pays another one now makes the run out of date as well.

use std::collections::HashSet;

use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::query_failed;

/// The runs among `runs` with an OVERTIME line priced with another rule, or another premium, than the company
/// has now. The caller passes open runs only.
pub(crate) async fn outdated(tx: &mut TenantTx, runs: &[Uuid]) -> Result<HashSet<Uuid>, AppError> {
    if runs.is_empty() {
        return Ok(HashSet::new());
    }
    let rule = tenancy::current_settings(tx).await?.overtime_day;
    // The unit leaves out a one-off entry that was given the code before it was reserved.
    let lines: Vec<(Uuid, Uuid, Option<String>, Option<i32>)> = sqlx::query_as(
        "SELECT DISTINCT p.run_id, p.employee_id, l.line->'overtime'->>'day_rule', \
                (l.line->'overtime'->>'premium_bp')::int \
         FROM payroll_payslips p \
         CROSS JOIN LATERAL jsonb_array_elements(p.lines) AS l(line) \
         WHERE p.tenant_id = $1 AND p.run_id = ANY($2) AND l.line->>'code' = 'OVERTIME' \
           AND l.line->>'unit' = 'MINUTES'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(runs)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the overtime rules of runs"))?;
    if lines.is_empty() {
        return Ok(HashSet::new());
    }
    let employees: Vec<Uuid> = lines
        .iter()
        .map(|(_, employee, _, _)| *employee)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let facts: Vec<_> = people::directory::facts_of(tx, Some(employees.as_slice()), None, None)
        .await?
        .into_values()
        .collect();
    let premiums = attendance::policies::overtime_premiums(tx, &facts).await?;
    Ok(lines
        .into_iter()
        .filter(|(_, employee, day_rule, premium)| {
            let now = premiums
                .get(employee)
                .copied()
                .unwrap_or(crate::calc::LEGAL_OVERTIME_PREMIUM_BP);
            day_rule.as_deref() != Some(rule.code()) || *premium != Some(now)
        })
        .map(|(run, _, _, _)| run)
        .collect())
}
