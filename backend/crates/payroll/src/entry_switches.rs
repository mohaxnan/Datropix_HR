//! The switch of an entered addition or deduction in one pay group (T-0280, s3a-5), for a ready type and for a name of the
//! company alike.
//!
//! The company's switch is the item's own ([`crate::pay_items`]). A pay group can state its own in its row of
//! `payroll_item_settings`; it wins over the company both ways, as the payment way does ([`crate::entry_ways`]). Without one the
//! group follows the company. Off: the item is not offered for the runs of the group and a new entry of it is refused
//! (`NAME_STOPPED`), typed, chosen or from a file. Entries that exist are not touched: an item cannot be switched off while an
//! open run it reaches has an amount of it ([`crate::pay_items::IN_OPEN_RUN`]), so no amount changes by a switch.

use std::collections::{HashMap, HashSet};

use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::pay_items::{PayItem, PayItemKind};
use crate::query_failed;
use crate::runs::EntryKind;

/// What one pay group states itself: (kind, code) → on or off.
#[derive(Debug, Clone, Default)]
pub(crate) struct EntrySwitches(HashMap<(String, String), bool>);

impl EntrySwitches {
    /// `pay_group_id` None: nothing, so the company's switch counts.
    pub(crate) async fn read(
        tx: &mut TenantTx,
        pay_group_id: Option<Uuid>,
    ) -> Result<Self, AppError> {
        let Some(group) = pay_group_id else {
            return Ok(EntrySwitches::default());
        };
        let rows: Vec<(String, String, bool)> = sqlx::query_as(
            "SELECT item_kind, item_code, enabled FROM payroll_item_settings \
             WHERE tenant_id = $1 AND pay_group_id = $2 AND item_kind IN ('ADDITION', 'DEDUCTION') AND enabled IS NOT NULL",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(group)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("read the switches of entered items"))?;
        let rows = rows.into_iter();
        Ok(EntrySwitches(
            rows.map(|(kind, code, on)| ((kind, code), on)).collect(),
        ))
    }

    /// The item takes no new entry here. `of_company`: the company switched it off.
    pub(crate) fn is_off(&self, kind: EntryKind, code: &str, of_company: bool) -> bool {
        let place = (kind.db_value().to_owned(), code.to_owned());
        self.0.get(&place).map_or(of_company, |on| !on)
    }
}

/// Which of the open runs with an amount of `item` a switch reaches: of a pay group its own runs, of the company those of the
/// groups that follow it.
pub(crate) async fn reached(
    tx: &mut TenantTx,
    item: &PayItem,
    pay_group_id: Option<Uuid>,
) -> Result<HashSet<Uuid>, AppError> {
    let all: Vec<Uuid> = item.open_runs.iter().map(|run| run.run_id).collect();
    if all.is_empty() || item.kind == PayItemKind::Allowance {
        return Ok(all.into_iter().collect());
    }
    let runs: Vec<Uuid> = sqlx::query_scalar(
        "SELECT r.id FROM payroll_runs r LEFT JOIN payroll_item_settings s ON s.tenant_id = r.tenant_id \
             AND s.pay_group_id = r.pay_group_id AND s.item_kind = $3 AND s.item_code = $4 \
         WHERE r.tenant_id = $1 AND r.id = ANY($2) \
           AND CASE WHEN $5::uuid IS NULL THEN s.enabled IS NULL ELSE r.pay_group_id = $5 END",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&all)
    .bind(item.kind.as_db())
    .bind(&item.code)
    .bind(pay_group_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find the open runs a switch reaches"))?;
    Ok(runs.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use EntryKind::{Addition, Deduction};

    #[test]
    fn what_the_group_states_wins_over_the_company_both_ways() {
        let stated = |code: &str, on| (("ADDITION".to_owned(), code.to_owned()), on);
        let group = EntrySwitches(HashMap::from([
            stated("BONUS", false),
            stated("COMMISSION", true),
        ]));
        assert!(group.is_off(Addition, "BONUS", false));
        assert!(!group.is_off(Addition, "COMMISSION", true));
        // Nothing stated, or stated for the other kind: as the company.
        for of_company in [true, false] {
            assert_eq!(
                group.is_off(Addition, "ADD_READY_EID", of_company),
                of_company
            );
            assert_eq!(group.is_off(Deduction, "BONUS", of_company), of_company);
        }
    }
}
