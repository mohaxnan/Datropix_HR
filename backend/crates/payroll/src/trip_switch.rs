//! The switches of the ready items "business trip" (T-0270) and "flight ticket" (T-0297): what they stop, and what keeps them on. Said
//! of trips here; a ticket request is the same with the first day of its year, [`TICKETS_STOPPED`] and [`IN_OPEN_TICKETS`].
//!
//! - **Off**, for the company or for the pay group of the employee: no new trip can be asked for (409 [`TRIPS_STOPPED`]).
//! - It **stays on** while an open run carries a trip (409 `IN_OPEN_RUN`, as for an entered amount), and while a trip it reaches waits
//!   for its decision, or is approved with an amount that neither a run nor a settlement has yet (409 [`IN_OPEN_TRIPS`]).
//! - It **never stops a payment**: an approved trip is paid by the next open run of the group the employee is in, also when he was moved
//!   into a group where the item is off.
//! - The **pay group** of a trip is the one that pays him in the month of its first day, or in this month when that is later.
//!
//! Lock order: the open runs, then the switch of trips. A request holds the switch shared and waits for no run.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{Datelike, NaiveDate};
use db::TenantTx;
use kernel::AppError;
use people::directory::{EmployeeFacts, employee_facts_of};
use uuid::Uuid;

use crate::entry_names::stopped_types;
use crate::entry_switches::EntrySwitches;
use crate::pay_groups::{default_group, employee_group_at, groups_of_people};
use crate::pay_items::{PayItem, PayItemKind};
use crate::runs::EntryKind;
use crate::trip_pay::{BUSINESS_TRIP, FLIGHT_TICKET, settled};
use crate::{Leavers, conflict, field_error, query_failed};

/// 409 detail code (field `stopped`, or `code` when the item is deleted): trips of people the switch reaches wait for their decision or for a run. One more detail: field
/// `trip_count`, code = how many.
pub const IN_OPEN_TRIPS: &str = "IN_OPEN_TRIPS";
/// 409 detail code (field `employee_id`): the item is off for him.
pub const TRIPS_STOPPED: &str = "TRIPS_STOPPED";
/// As [`IN_OPEN_TRIPS`], of ticket requests; the number is in `ticket_count`.
pub const IN_OPEN_TICKETS: &str = "IN_OPEN_TICKETS";
/// As [`TRIPS_STOPPED`], of flight tickets.
pub const TICKETS_STOPPED: &str = "TICKETS_STOPPED";

/// Whose trips a change of the item is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reach {
    /// The switch of the company: the pay groups that state none of their own.
    Company,
    /// The switch of one pay group.
    Group(Uuid),
    /// The item goes off the list, and the switches of the pay groups with it.
    Everybody,
}

/// Held until the transaction ends: nobody switches business trips or flight tickets off meanwhile.
pub(crate) async fn hold_on(tx: &mut TenantTx) -> Result<(), AppError> {
    sqlx::query(
        "SELECT pg_advisory_xact_lock_shared(hashtextextended('payroll.trip_switch:' || $1::text, 0))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .execute(&mut **tx)
    .await
    .map_err(query_failed("hold the switch of business trips"))?;
    Ok(())
}

/// The month whose pay group counts for a trip.
fn month_of_trip(first_day: NaiveDate, today: NaiveDate) -> NaiveDate {
    let day = first_day.max(today);
    day.with_day(1).unwrap_or(day)
}

/// The item `code` is off for this employee.
pub(crate) async fn is_off(
    tx: &mut TenantTx,
    code: &str,
    employee: &EmployeeFacts,
    first_day: NaiveDate,
    today: NaiveDate,
) -> Result<bool, AppError> {
    let kind = EntryKind::Addition;
    let company = stopped_types(tx)
        .await?
        .contains(&(kind.db_value().to_owned(), code.to_owned()));
    let month = month_of_trip(first_day, today);
    let group = employee_group_at(tx, employee.id, employee.legal_entity_id, month).await?;
    let stated = EntrySwitches::read(tx, Some(group)).await?;
    Ok(stated.is_off(kind, code, company))
}

/// The refusal of a new request while the item `code` is off.
pub(crate) fn stopped(code: &str) -> AppError {
    let (message, why) = if code == FLIGHT_TICKET {
        (
            "Flight tickets are switched off in the pay items for this employee, so none can be asked for.",
            TICKETS_STOPPED,
        )
    } else {
        (
            "Business trips are switched off in the pay items for this employee, so no new trip can be asked for.",
            TRIPS_STOPPED,
        )
    };
    conflict(message, "employee_id", why)
}

/// The open requests of each item: the request, employee, the day it counts from for a settlement, the day whose pay group counts, and
/// whether it is approved.
type Open = (Uuid, Uuid, NaiveDate, NaiveDate, bool);
const OPEN_TRIPS: &str = "SELECT id, employee_id, first_day, first_day, status = 'APPROVED' FROM payroll_trips WHERE tenant_id = $1 \
     AND (status = 'PENDING' OR (status = 'APPROVED' AND amount > 0 AND pay_run_id IS NULL))";
const OPEN_TICKETS: &str = "SELECT id, employee_id, \
     GREATEST(make_date(year, 1, 1), (created_at AT TIME ZONE 'Asia/Riyadh')::date), make_date(year, 1, 1), status = 'APPROVED' FROM payroll_ticket_requests WHERE tenant_id = $1 \
     AND (status = 'PENDING' OR (status = 'APPROVED' AND amount > 0 AND pay_run_id IS NULL))";

/// Does nothing for another item. 409 [`IN_OPEN_TRIPS`] or [`IN_OPEN_TICKETS`] while `reach` has an open request.
/// The caller holds the open runs; nothing is asked for from here until this transaction ends.
pub(crate) async fn refuse_in_open_trips(
    tx: &mut TenantTx,
    leavers: Option<&dyn Leavers>,
    item: &PayItem,
    reach: Reach,
    today: NaiveDate,
) -> Result<(), AppError> {
    if item.kind != PayItemKind::Addition {
        return Ok(());
    }
    let (statement, message, why, count) = match item.code.as_str() {
        BUSINESS_TRIP => (
            sqlx::query_as(OPEN_TRIPS),
            "Business trips that wait for a decision or for a payroll run need this item. Have them decided and paid, or cancelled, first.",
            IN_OPEN_TRIPS,
            "trip_count",
        ),
        FLIGHT_TICKET => (
            sqlx::query_as(OPEN_TICKETS),
            "Ticket requests that wait for a decision or for a payroll run need this item. Have them decided and paid, or cancelled, first.",
            IN_OPEN_TICKETS,
            "ticket_count",
        ),
        _ => return Ok(()),
    };
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('payroll.trip_switch:' || $1::text, 0))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .execute(&mut **tx)
    .await
    .map_err(query_failed("take the switch of business trips"))?;
    let open: Vec<Open> = statement
        .bind(tx.tenant().tenant_id.as_uuid())
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("read the open requests of a pay item"))?;
    let approved: Vec<_> = open
        .iter()
        .filter(|one| one.4)
        .map(|one| (one.0, one.1, one.2))
        .collect();
    let settled = settled(tx, leavers, &item.code, &approved).await?;
    let trips: Vec<(Uuid, NaiveDate)> = open
        .iter()
        .filter(|one| !settled.contains(&one.0))
        .map(|one| (one.1, one.3))
        .collect();
    if trips.is_empty() {
        return Ok(());
    }
    let stating: HashSet<Uuid> = sqlx::query_scalar::<_, Uuid>(
        "SELECT pay_group_id FROM payroll_item_settings WHERE tenant_id = $1 AND pay_group_id IS NOT NULL \
           AND item_kind = $2 AND item_code = $3 AND enabled IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(item.kind.as_db())
    .bind(&item.code)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read which pay groups switch the item themselves"))?
    .into_iter()
    .collect();
    let groups = groups_of_trips(tx, &trips, today).await?;
    let reached = groups
        .into_iter()
        .filter(|group| match reach {
            Reach::Company => !stating.contains(group),
            Reach::Group(one) => *group == one,
            Reach::Everybody => true,
        })
        .count();
    if reached == 0 {
        return Ok(());
    }
    let mut error = conflict(
        message,
        if reach == Reach::Everybody {
            "code"
        } else {
            "stopped"
        },
        why,
    );
    error.details.push(field_error(count, &reached.to_string()));
    Err(error)
}

/// The pay group of each request (employee, first day).
async fn groups_of_trips(
    tx: &mut TenantTx,
    trips: &[(Uuid, NaiveDate)],
    today: NaiveDate,
) -> Result<Vec<Uuid>, AppError> {
    let employees: Vec<Uuid> = trips.iter().map(|(employee, _)| *employee).collect();
    let entities: HashMap<Uuid, Uuid> = employee_facts_of(tx, &employees)
        .await?
        .iter()
        .map(|person| (person.id, person.legal_entity_id))
        .collect();
    let mut defaults = HashMap::new();
    for entity in entities.values() {
        if !defaults.contains_key(entity) {
            defaults.insert(*entity, default_group(tx, *entity).await?);
        }
    }
    let mut months: BTreeMap<NaiveDate, Vec<(Uuid, Uuid)>> = BTreeMap::new();
    for (employee, first_day) in trips {
        if let Some(entity) = entities.get(employee) {
            let month = month_of_trip(*first_day, today);
            months.entry(month).or_default().push((*employee, *entity));
        }
    }
    let mut found = Vec::with_capacity(trips.len());
    for (month, people) in months {
        let groups = groups_of_people(tx, month, &people, &defaults).await?;
        found.extend(
            people
                .iter()
                .filter_map(|(employee, _)| groups.get(employee))
                .copied(),
        );
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_group_of_this_month_counts_for_a_trip_of_the_past() {
        let day = |month, day| NaiveDate::from_ymd_opt(2027, month, day).unwrap();
        assert_eq!(month_of_trip(day(3, 30), day(5, 20)), day(5, 1));
        assert_eq!(month_of_trip(day(7, 2), day(5, 20)), day(7, 1));
    }
}
