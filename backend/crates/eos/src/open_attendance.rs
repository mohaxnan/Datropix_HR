//! What attendance still holds about a leaver when his settlement is read (T-0288 S2d, q1106-6): he may never be in a run again.
//!
//! - **An open sheet**: a run was sent without a monthly sheet nobody had confirmed, and it is open to this day. What it will say about him
//!   is not known, so it has no amount ([`PAID_WITHOUT_SHEET`], `unconfirmed_sheets`).
//! - **Differences**: changed days that no run has, with what they are worth now ([`DIFFERENCES_OPEN`], `attendance_differences`). Nobody
//!   pays or takes them by himself: HR settles them by hand.
//! - Both are worked out anew at each reading until the settlement is paid. They stop nothing and change no amount.

use db::TenantTx;
use kernel::{AppError, CivilDate};
use payroll::{open_differences, unconfirmed};
use serde::Serialize;
use uuid::Uuid;

use crate::earlier_months::asks;
use crate::settlements::Settlement;

/// Warning: changed attendance days of his that no run has.
pub const DIFFERENCES_OPEN: &str = "ATTENDANCE_DIFFERENCES_OPEN";

/// Warning: a monthly sheet of his is open although his run was sent without it.
pub const PAID_WITHOUT_SHEET: &str = "PAID_WITHOUT_SHEET";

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

/// Fills `unconfirmed_sheets` and `attendance_differences` of a settlement that is read on its own, and says both warnings.
pub(crate) async fn say(tx: &mut TenantTx, s: &mut Settlement) -> Result<(), AppError> {
    if !asks(s) {
        return Ok(());
    }
    let last_day = s.last_working_day.as_naive();
    s.attendance_differences = open_differences::sum_of_person(tx, s.employee_id).await?;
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
    s.warnings
        .retain(|w| w != DIFFERENCES_OPEN && w != PAID_WITHOUT_SHEET);
    if s.attendance_differences.is_some() {
        s.warnings.push(DIFFERENCES_OPEN.to_owned());
    }
    if !s.unconfirmed_sheets.is_empty() {
        s.warnings.push(PAID_WITHOUT_SHEET.to_owned());
    }
    Ok(())
}
