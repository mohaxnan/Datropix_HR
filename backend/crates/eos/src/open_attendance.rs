//! What attendance, and his approved business trips and flight tickets, still hold about a leaver when his settlement is read (T-0288 S2d, q1106-6): he may never
//! be in a run again.
//!
//! - **An open sheet**: a run was sent without a monthly sheet nobody had confirmed, and it is open to this day. What it will say about him
//!   is not known, so it has no amount ([`PAID_WITHOUT_SHEET`], `unconfirmed_sheets`).
//! - **Differences**: changed days that neither a run nor the settlement has ([`DIFFERENCES_OPEN`], `attendance_differences`): those the
//!   settlement cannot price or that wait for an answer, and those that became known later. HR settles them; the overtime that waits is said
//!   in minutes, for it is in no amount.
//! - **Trips and flight tickets** that are approved and that no run pays any more, with their sum ([`TRIPS_UNPAID`], `unpaid_trips`, q1128-3;
//!   [`TICKETS_UNPAID`], `unpaid_tickets`, q1151-3). The settlement does not pay them by itself yet. Somebody who adds the item of one to it
//!   while one of his is not paid is warned ([`TRIP_BY_HAND`], [`TICKET_BY_HAND`]).
//! - All are worked out anew at each reading, in every state of the settlement: a sheet can be confirmed, and a day can change, after he was
//!   paid (q1139-1). They stop nothing and change no amount.

use db::TenantTx;
use kernel::{AppError, CivilDate, Money};
use payroll::open_differences::{self, InSettlement};
use payroll::runs::EntryKind;
use payroll::settlement_differences::SettlementDifferenceState;
use payroll::trip_pay::{self, Unpaid};
use payroll::unconfirmed;
use serde::Serialize;
use uuid::Uuid;

use crate::settlement_amounts::SettlementEntry;
use crate::settlement_differences;
use crate::settlements::{Settlement, SettlementStatus};

/// Warning: changed attendance days of his that neither a run nor the settlement has.
pub const DIFFERENCES_OPEN: &str = "ATTENDANCE_DIFFERENCES_OPEN";

/// Warning: a monthly sheet of his is open although his run was sent without it.
pub const PAID_WITHOUT_SHEET: &str = "PAID_WITHOUT_SHEET";

/// Warning: approved business trips of his that no payroll run pays any more.
pub const TRIPS_UNPAID: &str = "BUSINESS_TRIPS_UNPAID";

/// Warning: an addition of the settlement is the item of business trips, and an approved trip of his is not paid yet.
pub const TRIP_BY_HAND: &str = "BUSINESS_TRIP_BY_HAND";

/// Warning: approved flight tickets of his that no payroll run pays any more.
pub const TICKETS_UNPAID: &str = "FLIGHT_TICKETS_UNPAID";

/// Warning: an addition of the settlement is the item of flight tickets, and an approved ticket request of his is not paid yet.
pub const TICKET_BY_HAND: &str = "FLIGHT_TICKET_BY_HAND";

/// Approved business trips, or approved ticket requests, that no payroll run pays any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementUnpaidRequests {
    /// 1 or more.
    pub count: i64,
    /// Their sum.
    pub amount: Money,
}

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

/// Fills `unconfirmed_sheets`, `attendance_differences`, `unpaid_trips` and `unpaid_tickets` of a settlement that is read on its own, and says the warnings.
pub(crate) async fn say(tx: &mut TenantTx, s: &mut Settlement) -> Result<(), AppError> {
    let last_day = s.last_working_day.as_naive();
    let handled = settlement_differences::handled(&s.attendance_lines);
    let lines = s.attendance_lines.iter();
    let not_taken: Vec<Uuid> = lines
        .filter(|line| line.state != SettlementDifferenceState::Taken)
        .map(|line| line.difference_id)
        .collect();
    // A cancelled settlement settles nothing.
    let cancelled = s.status == SettlementStatus::Cancelled;
    let answered = (!cancelled).then_some(InSettlement {
        handled: &handled,
        not_taken: &not_taken,
    });
    s.attendance_differences = open_differences::sum_beside(tx, s.employee_id, answered).await?;
    let unpaid = trip_pay::unpaid_of(tx, s.employee_id).await?;
    let named = |kind: Unpaid| {
        (!cancelled && kind.count > 0).then_some(SettlementUnpaidRequests {
            count: kind.count,
            amount: kind.amount,
        })
    };
    s.unpaid_trips = named(unpaid.trips);
    s.unpaid_tickets = named(unpaid.tickets);
    let typed = |kind: Unpaid, code: &str| {
        let is_item =
            |entry: &SettlementEntry| entry.kind == EntryKind::Addition && entry.code == code;
        !cancelled && kind.any && s.entries.iter().any(is_item)
    };
    let trip_by_hand = typed(unpaid.trips, trip_pay::BUSINESS_TRIP);
    let ticket_by_hand = typed(unpaid.tickets, trip_pay::FLIGHT_TICKET);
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
    let said = [
        DIFFERENCES_OPEN,
        PAID_WITHOUT_SHEET,
        TRIPS_UNPAID,
        TRIP_BY_HAND,
        TICKETS_UNPAID,
        TICKET_BY_HAND,
    ];
    s.warnings.retain(|w| !said.contains(&w.as_str()));
    if s.attendance_differences.is_some() {
        s.warnings.push(DIFFERENCES_OPEN.to_owned());
    }
    if !s.unconfirmed_sheets.is_empty() {
        s.warnings.push(PAID_WITHOUT_SHEET.to_owned());
    }
    if s.unpaid_trips.is_some() {
        s.warnings.push(TRIPS_UNPAID.to_owned());
    }
    if trip_by_hand {
        s.warnings.push(TRIP_BY_HAND.to_owned());
    }
    if s.unpaid_tickets.is_some() {
        s.warnings.push(TICKETS_UNPAID.to_owned());
    }
    if ticket_by_hand {
        s.warnings.push(TICKET_BY_HAND.to_owned());
    }
    Ok(())
}
