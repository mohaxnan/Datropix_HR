//! Is the overtime of a calculated run still priced with the company's rule? (card T-0218). Every
//! OVERTIME line keeps the rule it was priced with ([`crate::calc::OvertimeBasis`]), so nothing has to
//! be told about a change of the setting. A line from before T-0218 has none: its run is out of date
//! too, whatever the result of a new calculation is. Since T-0237 the line also keeps the premium of the
//! employee's overtime policy; a policy that pays another one now makes the run out of date as well. Overtime that is paid by hand
//! ([`crate::entry_ways`]) is priced the same way and read here too.

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::query_failed;

/// An OVERTIME line as it was priced: (run, employee, day rule, premium, last day of the run's month).
type PricedLine = (Uuid, Uuid, Option<String>, Option<i32>, NaiveDate);

/// The runs among `runs` with an OVERTIME line priced with another rule, or another premium, than the company
/// has now. The caller passes open runs only.
pub(crate) async fn outdated(tx: &mut TenantTx, runs: &[Uuid]) -> Result<HashSet<Uuid>, AppError> {
    if runs.is_empty() {
        return Ok(HashSet::new());
    }
    let rule = tenancy::current_settings(tx).await?.overtime_day;
    // The unit leaves out a one-off entry that was given the code before it was reserved.
    let lines: Vec<PricedLine> = sqlx::query_as(
        "SELECT DISTINCT p.run_id, p.employee_id, l.line->'overtime'->>'day_rule', \
                (l.line->'overtime'->>'premium_bp')::int, r.period_end \
         FROM payroll_payslips p \
         JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id \
         CROSS JOIN LATERAL ( \
             SELECT line FROM jsonb_array_elements(p.lines) AS lines(line) WHERE line->>'unit' = 'MINUTES' \
             UNION ALL \
             SELECT one FROM jsonb_array_elements(COALESCE(p.facts->'outside_run', '[]'::jsonb)) AS by_hand(one)) AS l(line) \
         WHERE p.tenant_id = $1 AND p.run_id = ANY($2) AND l.line->>'code' = 'OVERTIME'",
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
        .map(|(_, employee, _, _, _)| *employee)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let facts: Vec<_> = people::directory::facts_of(tx, Some(employees.as_slice()), None, None)
        .await?
        .into_values()
        .collect();
    // A calculation prices a month with the policy as judged at its last day (group members of that date), so
    // each run is compared with the premiums of its own last day.
    let mut ends: Vec<NaiveDate> = lines.iter().map(|line| line.4).collect();
    ends.sort_unstable();
    ends.dedup();
    let mut premiums: HashMap<NaiveDate, HashMap<Uuid, i32>> = HashMap::new();
    for end in ends {
        let of_month = attendance::policies::overtime_premiums(tx, &facts, end).await?;
        premiums.insert(end, of_month);
    }
    Ok(lines
        .into_iter()
        .filter(|(_, employee, day_rule, premium, end)| {
            let now = premiums
                .get(end)
                .and_then(|of_month| of_month.get(employee))
                .copied()
                .unwrap_or(crate::calc::LEGAL_OVERTIME_PREMIUM_BP);
            day_rule.as_deref() != Some(rule.code()) || *premium != Some(now)
        })
        .map(|(run, _, _, _, _)| run)
        .collect())
}
