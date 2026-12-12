//! Read-only payroll views for the reports module (card T-0129). No permission check: the caller
//! (the `reports` crate) checks `payroll.run.read` together with its own permission.

use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::payslips::{Payslip, payslips_of};
use crate::runs::{PayrollRun, load};

/// The run and all its payslips (by employee code); `None` = no such run in this tenant.
pub async fn run_with_payslips(
    tx: &mut TenantTx,
    run_id: Uuid,
) -> Result<Option<(PayrollRun, Vec<Payslip>)>, AppError> {
    let Some(run) = load(tx, run_id).await? else {
        return Ok(None);
    };
    let payslips = payslips_of(tx, run_id, None).await?;
    Ok(Some((run, payslips)))
}
