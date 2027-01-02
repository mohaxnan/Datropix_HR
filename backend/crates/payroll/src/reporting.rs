//! Read-only payroll views for the reports module (card T-0129). No permission check: the caller
//! (the `reports` crate) checks `payroll.run.read` together with its own permission.

use std::collections::BTreeMap;

use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::payslip_pdf::{PayslipLanguage, label_with, name_then};
use crate::payslips::{PayComponentName, Payslip, payslips_of};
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

/// People and the sum of the unpaid salaries of earlier months that are handed over with `run_id` to `employees`
/// (T-0150). Zero until the run is locked.
pub async fn earlier_salaries(
    tx: &mut TenantTx,
    run_id: Uuid,
    employees: &[Uuid],
) -> Result<(usize, i64), AppError> {
    let found = crate::carry::paid_with(tx, &[run_id], employees).await?;
    let sum = found
        .values()
        .flatten()
        .map(|one| one.amount.halalas())
        .sum();
    Ok((found.len(), sum))
}

/// The printed name of a line code, as on the payslip PDF.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentLabel {
    pub name_ar: String,
    pub name_en: String,
}

/// The names of `codes` for a company-wide report (T-0168), in the payslip's order: the system's
/// own line, the company's pay component, the one-off entry type, else the code made readable.
/// Employees may carry the same component code under different names: the newest name is used.
/// `words` = [`crate::payslips::words_of`] the payslips the names stand beside: what was printed then keeps its name (q1009-2).
pub async fn component_labels(
    tx: &mut TenantTx,
    codes: &[String],
    words: u8,
) -> Result<BTreeMap<String, ComponentLabel>, AppError> {
    let names: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT DISTINCT ON (code) code, name_ar, name_en FROM payroll_pay_components \
         WHERE tenant_id = $1 AND code = ANY($2) \
         ORDER BY code, effective_from DESC, created_at DESC, id DESC",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(codes)
    .fetch_all(&mut **tx)
    .await
    .map_err(crate::query_failed(
        "read pay component names of the company",
    ))?;
    Ok(codes
        .iter()
        .map(|code| {
            let today = (
                label_with(code, &names, PayslipLanguage::Ar),
                label_with(code, &names, PayslipLanguage::En),
            );
            let (name_ar, name_en) = name_then(code, words, today);
            let label = ComponentLabel { name_ar, name_en };
            (code.clone(), label)
        })
        .collect())
}

/// The printed name of each of `codes`, in their order: the free name frozen on the payslips
/// (`free`), else [`component_labels`].
pub(crate) async fn printed_names(
    tx: &mut TenantTx,
    codes: &[String],
    free: &BTreeMap<String, PayComponentName>,
    words: u8,
) -> Result<Vec<PayComponentName>, AppError> {
    let labels = component_labels(tx, codes, words).await?;
    Ok(codes
        .iter()
        .filter_map(|code| {
            free.get(code).cloned().or_else(|| {
                labels.get(code).map(|label| PayComponentName {
                    code: code.clone(),
                    name_ar: label.name_ar.clone(),
                    name_en: label.name_en.clone(),
                })
            })
        })
        .collect())
}
