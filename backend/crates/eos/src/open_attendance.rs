//! What attendance, and his approved business trips, still hold about a leaver when his settlement is read (T-0288 S2d, q1106-6): he may never
//! be in a run again.
//!
//! - **An open sheet**: a run was sent without a monthly sheet nobody had confirmed, and it is open to this day. What it will say about him
//!   is not known, so it has no amount ([`PAID_WITHOUT_SHEET`], `unconfirmed_sheets`).
//! - **Differences**: changed days that neither a run nor the settlement has ([`DIFFERENCES_OPEN`], `attendance_differences`): those the
//!   settlement cannot price or that wait for an answer, and those that became known later. HR settles them; the overtime that waits is said
//!   in minutes, for it is in no amount.
//! - **Late unpaid leave** that no sheet settles and nobody answered ([`LATE_UNPAID_LEAVE`], `late_unpaid_leave`, T-0294): HR corrects that
//!   payslip, or leaves it.
//! - **Trips** that are approved and that no run pays any more, each with its days, and their sum (`unpaid_trips`, q1128-3). The settlement does
//!   not pay them by itself yet: somebody adds the trip item to it, and from then on no run takes them (q1150-1). [`TRIPS_UNPAID`] as long as
//!   that item is not exactly their sum; [`TRIP_BY_HAND`] when a run carries a trip too and may still pay it, or was locked after the item was
//!   typed, and when the item is more than they are: what is typed may be paid already (q1150-2).
//! - All are worked out anew at each reading, in every state of the settlement: a sheet can be confirmed, and a day can change, after he was
//!   paid (q1139-1). They stop nothing and change no amount.

use std::sync::Arc;

use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, CivilDate, Money};
use leave::calendar::LeaveCalendar;
use payroll::open_differences::{self, InSettlement};
use payroll::runs::EntryKind;
use payroll::settlement_differences::SettlementDifferenceState;
use payroll::{Payroll, late_unpaid_leave, trip_pay, unconfirmed};
use serde::Serialize;
use uuid::Uuid;

use crate::leavers::KnownLeavers;
use crate::settlement_differences;
use crate::settlements::{Settlement, SettlementStatus};
use crate::{Eos, query_failed};

/// Warning: changed attendance days of his that neither a run nor the settlement has.
pub const DIFFERENCES_OPEN: &str = "ATTENDANCE_DIFFERENCES_OPEN";

/// Warning: a monthly sheet of his is open although his run was sent without it.
pub const PAID_WITHOUT_SHEET: &str = "PAID_WITHOUT_SHEET";

/// Warning: locked payslips of his that took another unpaid leave than is right today.
pub const LATE_UNPAID_LEAVE: &str = "LATE_UNPAID_LEAVE";

/// Warning: approved business trips of his that no payroll run pays any more, and the trip item of the settlement is not exactly their sum.
pub const TRIPS_UNPAID: &str = "BUSINESS_TRIPS_UNPAID";

/// Warning: an addition of the settlement is the item of business trips, and a payroll run carries a trip of his too, or it is more than his unpaid trips.
pub const TRIP_BY_HAND: &str = "BUSINESS_TRIP_BY_HAND";

/// Approved business trips that no payroll run pays any more.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementUnpaidTrips {
    /// 1 or more.
    pub count: i64,
    /// Their sum.
    pub amount: Money,
    /// Sum of the additions of this settlement that are the item of business trips. Another sum than `amount`: BUSINESS_TRIPS_UNPAID;
    /// more: BUSINESS_TRIP_BY_HAND too. 0 = none.
    pub by_hand: Money,
    /// Each of them, by its first day. Nothing says which ones `by_hand` is for.
    pub trips: Vec<SettlementUnpaidTrip>,
}

/// One approved business trip that no payroll run pays any more.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementUnpaidTrip {
    pub trip_id: Uuid,
    pub first_day: CivilDate,
    pub last_day: CivilDate,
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

/// Fills `unconfirmed_sheets`, `attendance_differences`, `late_unpaid_leave` and `unpaid_trips` of a settlement that is read on its own, and
/// says their warnings.
pub(crate) async fn say(
    module: &Eos,
    tx: &mut TenantTx,
    s: &mut Settlement,
) -> Result<(), AppError> {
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
    let trip_by_hand = if cancelled {
        s.unpaid_trips = None;
        false
    } else {
        say_trips(tx, s).await?
    };
    // It asks the correction of a payslip what it would move.
    let payroll = Payroll::new(
        module.database.clone(),
        module.approvals.clock.clone(),
        Arc::new(LeaveCalendar),
        None,
    )
    .with_leavers(Arc::new(KnownLeavers));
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
    let said = [
        DIFFERENCES_OPEN,
        PAID_WITHOUT_SHEET,
        LATE_UNPAID_LEAVE,
        TRIPS_UNPAID,
        TRIP_BY_HAND,
    ];
    s.warnings.retain(|w| !said.contains(&w.as_str()));
    if s.attendance_differences.is_some() {
        s.warnings.push(DIFFERENCES_OPEN.to_owned());
    }
    if s.late_unpaid_leave.is_some() {
        s.warnings.push(LATE_UNPAID_LEAVE.to_owned());
    }
    if !s.unconfirmed_sheets.is_empty() {
        s.warnings.push(PAID_WITHOUT_SHEET.to_owned());
    }
    if s.unpaid_trips
        .as_ref()
        .is_some_and(|trips| trips.by_hand != trips.amount)
    {
        s.warnings.push(TRIPS_UNPAID.to_owned());
    }
    if trip_by_hand {
        s.warnings.push(TRIP_BY_HAND.to_owned());
    }
    Ok(())
}

/// Fills `unpaid_trips`. Returns whether what the trip item of this settlement pays may be paid by a run too.
async fn say_trips(tx: &mut TenantTx, s: &mut Settlement) -> Result<bool, AppError> {
    let typed: Vec<_> = s
        .entries
        .iter()
        .filter(|entry| entry.kind == EntryKind::Addition && entry.code == trip_pay::BUSINESS_TRIP)
        .collect();
    let since = typed
        .iter()
        .map(|entry| entry.created_at.as_datetime())
        .min();
    let by_hand: i64 = typed.iter().map(|entry| entry.amount.halalas()).sum();
    let found = trip_pay::unpaid_of(tx, s.employee_id, since).await?;
    let mut trips = found.free;
    if !trips.is_empty() {
        // Those up to the last day of an earlier settlement with the item are in that one.
        let last_day = s.last_working_day.as_naive();
        let before: Option<NaiveDate> = sqlx::query_scalar(
            "SELECT MAX(o.last_working_day) FROM eos_settlements o \
             JOIN eos_settlement_entries e ON e.tenant_id = o.tenant_id AND e.settlement_id = o.id \
             WHERE o.tenant_id = $1 AND o.employee_id = $2 AND o.status <> 'CANCELLED' AND o.last_working_day < $3 \
               AND e.kind = 'ADDITION' AND e.code = $4",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(s.employee_id)
        .bind(last_day)
        .bind(trip_pay::BUSINESS_TRIP)
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("read the trips of an earlier settlement"))?;
        let settled = since.is_some();
        trips.retain(|trip| {
            let first = trip.first_day.as_naive();
            before.is_none_or(|to| first > to) && (found.no_run || (settled && first <= last_day))
        });
    }
    let sum: i64 = trips.iter().map(|trip| trip.amount.halalas()).sum();
    s.unpaid_trips = (!trips.is_empty()).then(|| SettlementUnpaidTrips {
        count: i64::try_from(trips.len()).unwrap_or(i64::MAX),
        amount: Money::from_halalas(sum),
        by_hand: Money::from_halalas(by_hand),
        trips: trips
            .iter()
            .map(|trip| SettlementUnpaidTrip {
                trip_id: trip.id,
                first_day: trip.first_day,
                last_day: trip.last_day,
                amount: trip.amount,
            })
            .collect(),
    });
    Ok(since.is_some() && (found.carried || by_hand > sum))
}
