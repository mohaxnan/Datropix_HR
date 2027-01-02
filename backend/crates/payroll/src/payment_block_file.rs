//! What the workbook of one block of the payment page is made of (card T-0261, slice 1): the people of the block as the page has
//! them, with where the money goes and the identity number, both masked. The workbook itself is in the crate `reports`.

use std::collections::HashMap;

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use kernel::{AppError, CivilDate, Money};
use serde_json::json;
use uuid::Uuid;

use crate::group_rights::{GroupRight, holds, on_run};
use crate::payment_blocks::{self, PaymentProblem, SalaryPaymentWay};
use crate::payments::SalaryPaymentStatus;
use crate::runs::load;
use crate::transfers::{PayrollTransfer, Rights};
use crate::{Payroll, invalid};

pub const BLOCK_EXPORTED: Action = Action::new("payroll.transfer.export");

/// The masked details of one person, for a reader of every employee file only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockFileDetails {
    /// The reader may not see them.
    Hidden,
    /// What is stored cannot be opened.
    Unreadable,
    Shown {
        /// `*` for every character but the last 4, as the identity number.
        account: Option<String>,
        bank_name: Option<String>,
        id_number: Option<String>,
    },
}

/// One salary of the block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockFileRow {
    pub employee_code: String,
    pub full_name_ar: String,
    pub full_name_en: String,
    /// Of the payslip, `YYYY-MM`.
    pub month: String,
    pub amount: Money,
    pub status: SalaryPaymentStatus,
    /// Of the live transfer that has it, as the two below.
    pub transfer_number: Option<i64>,
    pub planned_on: Option<CivilDate>,
    pub paid_on: Option<CivilDate>,
    pub details: BlockFileDetails,
    pub problems: Vec<PaymentProblem>,
}

/// A block for its file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockFile {
    /// Of the run, `YYYY-MM`.
    pub month: String,
    pub way: SalaryPaymentWay,
    /// In the order of the page.
    pub rows: Vec<BlockFileRow>,
}

/// Needs `payroll.run.read` and `payroll.run.export`, or a role in the pay group that exports. 404 unknown run; 409 `status`
/// RUN_NOT_LOCKED; 400 `way` EMPTY: nobody is in that block. Audited here, in one transaction with the read: the way, how many
/// people and their sum, never a name or a number.
pub async fn rows(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    way: SalaryPaymentWay,
) -> Result<BlockFile, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::View, run_id).await?;
    on_run(&mut tx, caller, GroupRight::Export, run_id).await?;
    let run = load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let rights = Rights::of(&mut tx, caller).await?;
    let page = payment_blocks::build(&mut tx, &rights, &run).await?;
    let block = page
        .blocks
        .into_iter()
        .find(|block| block.way == way)
        .ok_or_else(|| invalid("way", "EMPTY"))?;
    let ids: Vec<Uuid> = block
        .people
        .iter()
        .map(|person| person.employee.employee_id)
        .collect();
    // As the identity columns of the payslips of a run: for who reads every employee file, and audited there.
    let details = match module.keyring.as_deref() {
        Some(keyring) if holds(&mut tx, caller, people::EMPLOYEE_READ).await? => {
            let reader = (&caller.principal, meta);
            people::payroll::masked_details(&mut tx, Some(keyring), reader, run_id, &ids).await?
        }
        _ => HashMap::new(),
    };
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: BLOCK_EXPORTED,
            entity_type: "payroll_run",
            entity_id: Some(run_id),
            before: None,
            after: Some(json!({
                "format": "XLSX", "way": way, "row_count": ids.len(), "total_amount": block.to_pay.amount,
            })),
        },
    )
    .await?;
    tx.commit().await?;
    let transfers: HashMap<Uuid, PayrollTransfer> =
        block.transfers.into_iter().map(|t| (t.id, t)).collect();
    let rows = block
        .people
        .into_iter()
        .map(|person| {
            let transfer = person.transfer_id.and_then(|id| transfers.get(&id));
            BlockFileRow {
                details: shown(details.get(&person.employee.employee_id)),
                employee_code: person.employee.employee_code,
                full_name_ar: person.employee.full_name_ar,
                full_name_en: person.employee.full_name_en,
                month: person.month,
                amount: person.amount,
                status: person.status,
                transfer_number: transfer.map(|t| t.number),
                planned_on: transfer.and_then(|t| t.planned_on),
                paid_on: transfer.and_then(|t| t.paid_on),
                problems: person.problems,
            }
        })
        .collect();
    Ok(BlockFile {
        month: page.month,
        way,
        rows,
    })
}

fn shown(details: Option<&Option<people::payroll::MaskedDetails>>) -> BlockFileDetails {
    match details {
        None => BlockFileDetails::Hidden,
        Some(None) => BlockFileDetails::Unreadable,
        Some(Some(details)) => BlockFileDetails::Shown {
            account: details.account.clone(),
            bank_name: details.bank_name.clone().or_else(|| {
                details
                    .saudi_bank
                    .map(|bank| bank.name_ar.unwrap_or(bank.name_en).to_owned())
            }),
            id_number: details.id_number.clone(),
        },
    }
}
