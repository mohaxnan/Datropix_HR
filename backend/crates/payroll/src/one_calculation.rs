//! The stored figures of one calculation of a run, read together (T-0278 S0).
//!
//! A transaction here sees what others commit between two of its statements, and a calculation replaces every payslip
//! of the run. So the payslips of one calculation could meet the left-out people of the next one, and the two would
//! not add up. Each calculation writes its own `calculated_at`: it is read before and after the figures, and when it
//! moved the figures are read again. Nothing is locked, so a reader never holds up a calculation.

use std::collections::HashMap;

use db::TenantTx;
use kernel::{AppError, Timestamp};
use uuid::Uuid;

use crate::columns::RunRowTotals;
use crate::exclusions::{PayrollExclusionReason, reasons_of};
use crate::payslips::{Payslip, payslips_of};
use crate::runs::{PayrollRun, load};
use crate::{conflict, query_failed};

/// How often the figures are read before the reader is told to come back.
const ATTEMPTS: u8 = 5;

/// A run with the payslips of its last calculation and why some of them are not paid.
#[derive(Debug, Clone)]
pub(crate) struct Calculation {
    pub run: PayrollRun,
    /// By employee code.
    pub payslips: Vec<Payslip>,
    /// The people of `payslips` the run does not pay.
    pub left_out: HashMap<Uuid, PayrollExclusionReason>,
}

impl Calculation {
    /// 404 unknown run; 409 `run` PAYROLL_BUSY when it was calculated again at every attempt.
    pub(crate) async fn read(tx: &mut TenantTx, run_id: Uuid) -> Result<Self, AppError> {
        let mut attempts = Attempts::new();
        loop {
            let run = attempts.run(tx, run_id).await?;
            let payslips = payslips_of(tx, run_id, None).await?;
            let left_out = reasons_of(tx, run_id).await?;
            if stands(tx, &run).await? {
                return Ok(Calculation {
                    run,
                    payslips,
                    left_out,
                });
            }
        }
    }

    /// `rows` of people the run pays.
    pub(crate) fn pays(&self, row: &RunRowTotals) -> bool {
        !self.left_out.contains_key(&row.employee_id)
    }
}

/// Counts the attempts of one read.
pub(crate) struct Attempts(u8);

impl Attempts {
    pub(crate) const fn new() -> Self {
        Attempts(ATTEMPTS)
    }

    /// The run as the next attempt starts from it: its `calculated_at` is read before its figures. 404 unknown run,
    /// 409 `run` PAYROLL_BUSY after the last attempt.
    pub(crate) async fn run(
        &mut self,
        tx: &mut TenantTx,
        run_id: Uuid,
    ) -> Result<PayrollRun, AppError> {
        self.0 = self.0.checked_sub(1).ok_or_else(being_calculated)?;
        load(tx, run_id).await?.ok_or_else(AppError::not_found)
    }
}

/// 409 `run` PAYROLL_BUSY.
pub(crate) fn being_calculated() -> AppError {
    conflict(
        "This payroll run is being calculated again right now. Try again in a moment.",
        "run",
        loans::PAYROLL_BUSY,
    )
}

/// Is the calculation `run` was loaded with still the stored one? Asked after its figures were read. False for a run
/// deleted meanwhile, which the next attempt finds.
pub(crate) async fn stands(tx: &mut TenantTx, run: &PayrollRun) -> Result<bool, AppError> {
    let now: Option<Option<chrono::DateTime<chrono::Utc>>> = sqlx::query_scalar(
        "SELECT calculated_at FROM payroll_runs WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run.id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read when a run was calculated"))?;
    Ok(now.map(|at| at.map(Timestamp::from_datetime)) == Some(run.calculated_at))
}
