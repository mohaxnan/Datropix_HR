//! The custody clearance of an employee (card T-0124): his outstanding (OPEN) assignments. The
//! end-of-service module calls [`outstanding_of`] in its own tenant transaction (eos depends on
//! custody, architecture/module-boundaries.md; it never reads the custody tables); people / HR call
//! the endpoint ([`clearance`]).

use access::Caller;
use db::TenantTx;
use kernel::{AppError, Money};
use serde::Serialize;
use uuid::Uuid;

use crate::assignments::{Assignment, AssignmentStatus, all_of};
use crate::{ASSIGNMENT_READ, Custody, require_on_employee};

/// One un-returned item, as the end-of-service module sees it (no free text).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutstandingItem {
    pub assignment_id: Uuid,
    pub asset_id: Uuid,
    pub asset_code: String,
    /// `LAPTOP`, `VEHICLE` …
    pub category: &'static str,
    pub assigned_on: chrono::NaiveDate,
    /// Book value in halalas (0 when unknown).
    pub value: i64,
}

/// The un-returned custody of `employee_id`, oldest first, in the caller's transaction. No
/// permission check: the calling module checked its own (e.g. `eos.settlement.read`).
pub async fn outstanding_of(
    tx: &mut TenantTx,
    employee_id: Uuid,
) -> Result<Vec<OutstandingItem>, AppError> {
    let today = approvals::saudi_date(chrono::Utc::now());
    Ok(all_of(tx, employee_id, &[AssignmentStatus::Open], today)
        .await?
        .into_iter()
        .map(|a| OutstandingItem {
            assignment_id: a.id,
            asset_id: a.asset_id,
            asset_code: a.asset_code,
            category: a.category.db_value(),
            assigned_on: a.assigned_on.as_naive(),
            value: a.value.map_or(0, Money::halalas),
        })
        .collect())
}

/// The clearance of one employee.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Clearance {
    pub employee_id: Uuid,
    /// No outstanding custody: the employee may be cleared.
    pub cleared: bool,
    /// The OPEN assignments, oldest first.
    pub outstanding: Vec<Assignment>,
    /// Sum of the book values of the outstanding items (items without a value count 0).
    pub outstanding_value: Money,
}

/// Needs `custody.assignment.read` on the employee (the employee may read his own). 404 unknown.
pub async fn clearance(
    module: &Custody,
    caller: &Caller<'_>,
    employee_id: Uuid,
) -> Result<Clearance, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    require_on_employee(&mut tx, caller, ASSIGNMENT_READ, employee_id).await?;
    let outstanding = all_of(
        &mut tx,
        employee_id,
        &[AssignmentStatus::Open],
        module.today(),
    )
    .await?;
    tx.commit().await?;
    let value = outstanding
        .iter()
        .map(|a| a.value.map_or(0, Money::halalas))
        .sum();
    Ok(Clearance {
        employee_id,
        cleared: outstanding.is_empty(),
        outstanding,
        outstanding_value: Money::from_halalas(value),
    })
}
