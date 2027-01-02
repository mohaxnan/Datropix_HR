//! What attendance still holds about a leaver when his settlement is read (T-0288 S2d, q1106-6): he may never be in a run again.
//!
//! - **An open sheet**: a run was sent without a monthly sheet nobody had confirmed, and it is open to this day. What it will say about him
//!   is not known, so it has no amount ([`PAID_WITHOUT_SHEET`], `unconfirmed_sheets`).
//! - **Differences**: changed days that neither a run nor the settlement has ([`DIFFERENCES_OPEN`], `attendance_differences`): those the
//!   settlement cannot price or that wait for an answer, and those that became known later. HR settles them; the overtime that waits is said
//!   in minutes, for it is in no amount.
//! - **Late unpaid leave** that no sheet settles and nobody answered ([`LATE_UNPAID_LEAVE`], `late_unpaid_leave`, T-0294): HR corrects that
//!   payslip, or leaves it.
//! - All are worked out anew at each reading, in every state of the settlement: a sheet can be confirmed, and a day can change, after he was
//!   paid (q1139-1). They stop nothing and change no amount.

use std::sync::Arc;

use db::TenantTx;
use kernel::{AppError, CivilDate};
use leave::calendar::LeaveCalendar;
use payroll::{Payroll, late_unpaid_leave, open_differences, unconfirmed};
use serde::Serialize;
use uuid::Uuid;

use crate::Eos;
use crate::settlement_differences;
use crate::settlements::{Settlement, SettlementStatus};

/// Warning: changed attendance days of his that neither a run nor the settlement has.
pub const DIFFERENCES_OPEN: &str = "ATTENDANCE_DIFFERENCES_OPEN";

/// Warning: a monthly sheet of his is open although his run was sent without it.
pub const PAID_WITHOUT_SHEET: &str = "PAID_WITHOUT_SHEET";

/// Warning: locked payslips of his that took another unpaid leave than is right today.
pub const LATE_UNPAID_LEAVE: &str = "LATE_UNPAID_LEAVE";

/// A monthly sheet that is not confirmed, of days a sent run paid without it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct UnconfirmedSheet {
    /// `YYYY-MM`, of the run and the sheet.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^\d{4}-\d{2}$"))]
    pub month: String,
    pub legal_entity_id: Uuid,
    /// The pay group whose own sheet it is; null = the sheet of the legal entity.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub pay_group_id: Option<Uuid>,
    pub run_id: Uuid,
    /// His days that the run counted, at most up to the last working day.
    pub from: CivilDate,
    pub to: CivilDate,
}

/// Fills `unconfirmed_sheets`, `attendance_differences` and `late_unpaid_leave` of a settlement that is read on its own, and says their
/// warnings.
pub(crate) async fn say(
    module: &Eos,
    tx: &mut TenantTx,
    s: &mut Settlement,
) -> Result<(), AppError> {
    let last_day = s.last_working_day.as_naive();
    // A cancelled settlement settles nothing.
    let handled = match s.status {
        SettlementStatus::Cancelled => Vec::new(),
        _ => settlement_differences::handled(&s.attendance_lines),
    };
    s.attendance_differences = open_differences::sum_beside(tx, s.employee_id, &handled).await?;
    // It asks the correction of a payslip what it would move.
    let payroll = Payroll::new(
        module.database.clone(),
        module.approvals.clock.clone(),
        Arc::new(LeaveCalendar),
        None,
    );
    let late = late_unpaid_leave::sum_of_person(&payroll, tx, s.employee_id);
    s.late_unpaid_leave = Box::pin(late).await?;
    s.unconfirmed_sheets = unconfirmed::paid_without_sheet(tx, s.employee_id, last_day)
        .await?
        .into_iter()
        .filter(|one| one.confirmed_at.is_none())
        .map(|one| UnconfirmedSheet {
            month: one.month.format("%Y-%m").to_string(),
            legal_entity_id: one.sheet.entity,
            pay_group_id: one.sheet.group,
            run_id: one.run_id,
            from: CivilDate::from_naive(one.from),
            to: CivilDate::from_naive(one.to),
        })
        .collect();
    s.warnings.retain(|w| {
        ![DIFFERENCES_OPEN, PAID_WITHOUT_SHEET, LATE_UNPAID_LEAVE].contains(&w.as_str())
    });
    if s.attendance_differences.is_some() {
        s.warnings.push(DIFFERENCES_OPEN.to_owned());
    }
    if s.late_unpaid_leave.is_some() {
        s.warnings.push(LATE_UNPAID_LEAVE.to_owned());
    }
    if !s.unconfirmed_sheets.is_empty() {
        s.warnings.push(PAID_WITHOUT_SHEET.to_owned());
    }
    Ok(())
}
