//! Is the overtime of a calculated run still priced with the company's rule? (card T-0218). Every
//! OVERTIME line keeps the rule it was priced with ([`crate::calc::OvertimeBasis`]), so nothing has to
//! be told about a change of the setting. A line from before T-0218 has none: its run is out of date
//! too, whatever the result of a new calculation is.

use std::collections::HashSet;

use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::query_failed;

/// The runs among `runs` with an OVERTIME line priced with another rule than the company has now. The
/// caller passes open runs only.
pub(crate) async fn outdated(tx: &mut TenantTx, runs: &[Uuid]) -> Result<HashSet<Uuid>, AppError> {
    if runs.is_empty() {
        return Ok(HashSet::new());
    }
    let rule = tenancy::current_settings(tx).await?.overtime_day;
    // The unit leaves out a one-off entry that was given the code before it was reserved.
    let found: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT p.run_id FROM payroll_payslips p \
         CROSS JOIN LATERAL jsonb_array_elements(p.lines) AS l(line) \
         WHERE p.tenant_id = $1 AND p.run_id = ANY($2) AND l.line->>'code' = 'OVERTIME' \
           AND l.line->>'unit' = 'MINUTES' AND l.line->'overtime'->>'day_rule' IS DISTINCT FROM $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(runs)
    .bind(rule.code())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find runs with another overtime rule"))?;
    Ok(found.into_iter().collect())
}
