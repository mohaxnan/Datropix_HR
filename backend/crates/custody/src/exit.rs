//! Custody at the end of service (card T-0154 B3, spec 13 §17): items that did not come back and were
//! charged or waived on the settlement are closed when the settlement is confirmed, so the printed
//! clearance can say so. Called by the end-of-service module in its own transaction, which a person's
//! approval started; no permission check here.

use audit::{Actor, AuditEvent, RequestMeta};
use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use serde_json::json;
use uuid::Uuid;

use crate::assignments::ASSIGNMENT_SETTLED;
use crate::query_failed;
use crate::requests::{self, CustodyRequestStatus};

/// One item of the settlement: charged to the employee, or waived.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExitItem {
    pub assignment_id: Uuid,
    pub charged: bool,
}

/// Closes the OPEN assignments `items` of `employee_id` as SETTLED on `on`. The item was not given
/// back, so the asset is LOST (HR puts it back into stock if it turns up) and an open request to give it
/// back ends. Returns how many were closed: fewer than `items` means that the custody changed and the
/// caller must not commit. Audited.
pub async fn settle(
    tx: &mut TenantTx,
    employee_id: Uuid,
    items: &[ExitItem],
    on: NaiveDate,
) -> Result<usize, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let ids: Vec<Uuid> = items.iter().map(|item| item.assignment_id).collect();
    let open: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT id, asset_id FROM custody_assignments WHERE tenant_id = $1 AND employee_id = $2 AND id = ANY($3) \
         AND status = 'OPEN' ORDER BY id FOR UPDATE",
    )
    .bind(tenant)
    .bind(employee_id)
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("lock custody of the exit"))?;
    for (id, asset) in &open {
        let charged = items
            .iter()
            .any(|item| item.assignment_id == *id && item.charged);
        let settled_as = if charged { "CHARGED" } else { "WAIVED" };
        sqlx::query(
            "UPDATE custody_assignments SET status = 'SETTLED', settled_as = $3, \
             settled_on = greatest($4::date, assigned_on) WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tenant)
        .bind(id)
        .bind(settled_as)
        .bind(on)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("settle custody"))?;
        sqlx::query(
            "UPDATE custody_assets SET status = 'LOST' \
             WHERE tenant_id = $1 AND id = $2 AND status = 'ASSIGNED'",
        )
        .bind(tenant)
        .bind(asset)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("move settled asset"))?;
        requests::close_returns(tx, *id, CustodyRequestStatus::Cancelled).await?;
        audit::record(
            tx,
            &Actor::System,
            &RequestMeta::default(),
            AuditEvent {
                action: ASSIGNMENT_SETTLED,
                entity_type: "custody_assignment",
                entity_id: Some(*id),
                before: Some(json!({ "status": "OPEN" })),
                after: Some(json!({ "status": "SETTLED", "settled_as": settled_as })),
            },
        )
        .await?;
    }
    Ok(open.len())
}
