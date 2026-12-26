//! Where employees work, as other modules read it (T-0254 S4: a public holiday may apply to chosen work locations,
//! areas or org units only). Read-only ports in the caller's tenant transaction; the org-unit chain of an employee
//! comes from [`crate::directory::subjects_of`].

use std::collections::HashMap;

use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::common::query_failed;

/// The work location on an employee's record and the area of that location.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkPlace {
    pub work_location_id: Uuid,
    pub area_id: Option<Uuid>,
}

/// The work place of each of `employees` that has a work location on his record (others are left out).
pub async fn work_places(
    tx: &mut TenantTx,
    employees: &[Uuid],
) -> Result<HashMap<Uuid, WorkPlace>, AppError> {
    if employees.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<(Uuid, Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT e.id, l.id, l.area_id FROM employees e \
         JOIN work_locations l ON l.tenant_id = e.tenant_id AND l.id = e.work_location_id \
         WHERE e.tenant_id = $1 AND e.id = ANY ($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read work places"))?;
    Ok(rows
        .into_iter()
        .map(|(employee, work_location_id, area_id)| {
            (
                employee,
                WorkPlace {
                    work_location_id,
                    area_id,
                },
            )
        })
        .collect())
}

/// Those of `ids` that are areas of this company (any status).
pub async fn known_areas(tx: &mut TenantTx, ids: &[Uuid]) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar("SELECT id FROM areas WHERE tenant_id = $1 AND id = ANY($2) ORDER BY id")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(ids)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("check areas"))
}

/// Those of `ids` that are org units of this company (any status).
pub async fn known_org_units(tx: &mut TenantTx, ids: &[Uuid]) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar("SELECT id FROM org_units WHERE tenant_id = $1 AND id = ANY($2) ORDER BY id")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(ids)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("check org units"))
}
