//! How the amount of an approved business trip reaches the employee (T-0270, migration 0173): as the ready addition
//! [`BUSINESS_TRIP`] of his payslip, in the salary or by hand outside the run, as the item says in the pay group of the run
//! ([`crate::entry_ways`]).
//!
//! **Once.** `payroll_trips.pay_run_id` is the one run that carries the trip. Every calculation reads the trips it may carry
//! ([`for_run`]) and says at its end which it really carries ([`hold`]); what it no longer carries is free for the next run. So a new
//! calculation, a reopened run or a person who left the run never pay a trip twice or lose it. A run that is deleted or whose month is
//! skipped gives its trips back ([`release`]). The database refuses any change of it once the run was sent, approved or locked.
//!
//! **Which month.** The first open run that is calculated after the approval and does not end before the trip begins: the month of
//! the trip, and a later one when that month is closed.
//!
//! The switch of the item stops new requests ([`crate::trip_switch`]), never the payment of an approved trip.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, Money, Timestamp};
use uuid::Uuid;

use crate::corrections::{self, PayslipCorrectionWaitsFor};
use crate::entry_ways::{EntryPaymentWay, Ways};
use crate::runs::{EntryKind, PayrollRun, RunEntry, RunStatus};
use crate::trips::IN_PAYROLL;
use crate::{Leavers, conflict, query_failed};

/// The ready addition a trip is paid as.
pub const BUSINESS_TRIP: &str = "ADD_READY_BUSINESS_TRIP";

/// (trip, employee, amount, when it was decided, the run that carries it, its way there, its first day).
type Row = (
    Uuid,
    Uuid,
    i64,
    DateTime<Utc>,
    Option<Uuid>,
    Option<String>,
    NaiveDate,
);

fn entry(run_id: Uuid, row: &Row, way: EntryPaymentWay) -> RunEntry {
    RunEntry {
        id: row.0,
        run_id,
        employee_id: row.1,
        kind: EntryKind::Addition,
        code: BUSINESS_TRIP.to_owned(),
        name_ar: None,
        name_en: None,
        amount: Some(Money::from_halalas(row.2)),
        overtime_minutes: None,
        days: None,
        note: None,
        file_count: 0,
        unusable_file_count: 0,
        created_at: Timestamp::from_datetime(row.3),
        version: 1,
        consent_on: None,
        payment_way: way,
        also_taken_by_system: None,
    }
}

/// $2 the run, $3 it was sent, $4 its last day.
macro_rules! trips_to_pay {
    () => {
        "SELECT id, employee_id, amount, decided_at, pay_run_id, pay_way, first_day FROM payroll_trips \
         WHERE tenant_id = $1 AND status = 'APPROVED' AND amount > 0 \
           AND (pay_run_id = $2 OR (pay_run_id IS NULL AND NOT $3 AND first_day <= $4)) \
         ORDER BY decided_at, id"
    };
}
const READ_TRIPS: &str = trips_to_pay!();
const HOLD_TRIPS: &str = concat!(trips_to_pay!(), " FOR UPDATE");

/// The trips `run` may carry, as entries of it (their id is the id of the trip), oldest decision first. `sent`: it was sent, so only
/// those it carries. `kept`: it was sent or was ever locked, so those it carries keep their way. They stay locked until the
/// transaction ends; a trial run only reads them, and those another run carries are not its own.
///
/// What a settlement pays by hand is in no run, also not in one that is returned or reopened (`Leavers::settled_by_hand`, q1150-1). Only a
/// run that was locked before holds on to what it carries: it may have paid it, and the settlement warns. Any other lets it go, so the
/// check of sending and locking ([`crate::inputs`]) refuses a run that still pays it; [`settled_meanwhile`] gives the reason.
pub(crate) async fn for_run(
    tx: &mut TenantTx,
    leavers: Option<&dyn Leavers>,
    run: &PayrollRun,
    sent: bool,
    kept: bool,
) -> Result<Vec<RunEntry>, AppError> {
    let read = if run.is_trial {
        sqlx::query_as::<_, Row>(READ_TRIPS)
    } else {
        sqlx::query_as::<_, Row>(HOLD_TRIPS)
    };
    let mut rows: Vec<Row> = read
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(run.id)
        .bind(sent)
        .bind(run.period_end.as_naive())
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("read business trips to pay"))?;
    if let Some(leavers) = leavers.filter(|_| !rows.is_empty()) {
        let people: Vec<Uuid> = rows.iter().map(|row| row.1).collect();
        let settled = leavers.settled_by_hand(tx, &people, BUSINESS_TRIP).await?;
        rows.retain(|row| {
            (run.reopen_count > 0 && row.4.is_some())
                || settled.get(&row.1).is_none_or(|to| row.6 > *to)
        });
    }
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let kind = EntryKind::Addition;
    let way = Ways::read(tx, Some(run.pay_group_id))
        .await?
        .of(kind, BUSINESS_TRIP)
        .default;
    rows.iter()
        .map(|row| {
            let stored = row
                .5
                .as_deref()
                .filter(|_| kept)
                .map(|way| EntryPaymentWay::from_db(way).ok_or_else(AppError::internal))
                .transpose()?;
            Ok(entry(run.id, row, stored.unwrap_or(way)))
        })
        .collect()
}

/// Whose trip `run` carries although a settlement pays it by hand since: the next calculation lets it go.
pub(crate) async fn settled_meanwhile(
    tx: &mut TenantTx,
    leavers: Option<&dyn Leavers>,
    run: &PayrollRun,
) -> Result<HashSet<Uuid>, AppError> {
    let Some(leavers) = leavers.filter(|_| run.reopen_count == 0) else {
        return Ok(HashSet::new());
    };
    let carried: Vec<(Uuid, NaiveDate)> = sqlx::query_as(
        "SELECT employee_id, MIN(first_day) FROM payroll_trips \
         WHERE tenant_id = $1 AND pay_run_id = $2 AND status = 'APPROVED' GROUP BY employee_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run.id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read whose trips a run carries"))?;
    if carried.is_empty() {
        return Ok(HashSet::new());
    }
    let people: Vec<Uuid> = carried.iter().map(|(who, _)| *who).collect();
    let settled = leavers.settled_by_hand(tx, &people, BUSINESS_TRIP).await?;
    Ok(carried
        .into_iter()
        .filter(|(who, first)| settled.get(who).is_some_and(|to| first <= to))
        .map(|(who, _)| who)
        .collect())
}

/// Marks the entries typed by hand as [`BUSINESS_TRIP`] for somebody whose approved trip is not paid yet: that one comes into a run by
/// itself (q1128-4). A warning; nothing is refused.
pub(crate) async fn warn_by_hand(
    tx: &mut TenantTx,
    entries: &mut [RunEntry],
) -> Result<(), AppError> {
    fn typed(entry: &RunEntry) -> bool {
        entry.kind == EntryKind::Addition && entry.code == BUSINESS_TRIP
    }
    let people: Vec<Uuid> = entries
        .iter()
        .filter(|entry| typed(entry))
        .map(|entry| entry.employee_id)
        .collect();
    if people.is_empty() {
        return Ok(());
    }
    let unpaid: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT t.employee_id FROM payroll_trips t \
         LEFT JOIN payroll_runs r ON r.tenant_id = t.tenant_id AND r.id = t.pay_run_id \
         WHERE t.tenant_id = $1 AND t.employee_id = ANY($2) AND t.status = 'APPROVED' AND t.amount > 0 \
           AND (t.pay_run_id IS NULL OR r.status <> 'LOCKED')",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&people)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find unpaid trips of typed entries"))?;
    for entry in entries.iter_mut().filter(|entry| typed(entry)) {
        if unpaid.contains(&entry.employee_id) {
            entry.also_taken_by_system = Some(BUSINESS_TRIP.to_owned());
        }
    }
    Ok(())
}

/// An approved trip no run has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FreeTrip {
    pub id: Uuid,
    pub first_day: CivilDate,
    pub last_day: CivilDate,
    pub amount: Money,
}

/// The approved trips of one employee, as his final settlement names them (q1128-3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnpaidTrips {
    /// No run has them, by their first day.
    pub free: Vec<FreeTrip>,
    /// He is in no later run, so none will take them.
    pub no_run: bool,
    /// A run carries a trip of his and may still pay it, or was locked after the `since` of the caller.
    pub carried: bool,
}

/// The [`UnpaidTrips`] of `employee_id`. `since`: when somebody first typed the item by hand. No permission check: the caller checks its
/// own.
pub async fn unpaid_of(
    tx: &mut TenantTx,
    employee_id: Uuid,
    since: Option<DateTime<Utc>>,
) -> Result<UnpaidTrips, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let free: Vec<(Uuid, NaiveDate, NaiveDate, i64)> = sqlx::query_as(
        "SELECT id, first_day, last_day, amount FROM payroll_trips \
         WHERE tenant_id = $1 AND employee_id = $2 AND status = 'APPROVED' AND amount > 0 AND pay_run_id IS NULL \
         ORDER BY first_day, id",
    )
    .bind(tenant)
    .bind(employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the unpaid trips of a leaver"))?;
    let carried: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_trips t JOIN payroll_runs r ON r.tenant_id = t.tenant_id AND r.id = t.pay_run_id \
         WHERE t.tenant_id = $1 AND t.employee_id = $2 AND t.status = 'APPROVED' AND t.amount > 0 \
           AND (r.status <> 'LOCKED' OR r.locked_at > $3))",
    )
    .bind(tenant)
    .bind(employee_id)
    .bind(since)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find the runs with trips of a leaver"))?;
    let no_run = !free.is_empty() && {
        let waits = corrections::waits_for(tx, &[employee_id]).await?;
        waits.get(&employee_id) == Some(&PayslipCorrectionWaitsFor::FinalSettlement)
    };
    Ok(UnpaidTrips {
        free: free
            .into_iter()
            .map(|(id, first, last, amount)| FreeTrip {
                id,
                first_day: CivilDate::from_naive(first),
                last_day: CivilDate::from_naive(last),
                amount: Money::from_halalas(amount),
            })
            .collect(),
        no_run,
        carried,
    })
}

/// The trips of one employee a run carries, as entries of it: for the month of a payslip that is worked out again.
pub(crate) async fn carried_by(
    tx: &mut TenantTx,
    run_id: Uuid,
    employee_id: Uuid,
) -> Result<Vec<RunEntry>, AppError> {
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, employee_id, amount, decided_at, pay_run_id, pay_way, first_day FROM payroll_trips \
         WHERE tenant_id = $1 AND pay_run_id = $2 AND employee_id = $3 ORDER BY decided_at, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the business trips of a payslip"))?;
    rows.iter()
        .map(|row| {
            let way = row.5.as_deref().and_then(EntryPaymentWay::from_db);
            Ok(entry(run_id, row, way.ok_or_else(AppError::internal)?))
        })
        .collect()
}

/// Which of `offered` reached a payslip: of a person of the run, and what is paid in the salary only where there is a salary.
/// `salaries`: the people of the run, and whether a contract pays them.
pub(crate) fn reached(offered: &[RunEntry], salaries: &HashMap<Uuid, bool>) -> Vec<RunEntry> {
    offered
        .iter()
        .filter(|entry| {
            salaries
                .get(&entry.employee_id)
                .is_some_and(|paid| *paid || entry.payment_way == EntryPaymentWay::OutsideRun)
        })
        .cloned()
        .collect()
}

/// `run_id` carries exactly the trips `carried`, each one that [`for_run`] gave it; what it carried before is free again. `exported`:
/// not when its bank file was exported before it was reopened, since the bank may have paid it (as for loans, q1004-8).
pub(crate) async fn hold(
    tx: &mut TenantTx,
    run_id: Uuid,
    carried: &[RunEntry],
    exported: bool,
) -> Result<(), AppError> {
    let of = |way| -> Vec<Uuid> {
        carried
            .iter()
            .filter(|entry| entry.payment_way == way)
            .map(|entry| entry.id)
            .collect()
    };
    sqlx::query(
        "WITH wanted AS ( \
           SELECT t.id, CASE WHEN t.id = ANY($3) THEN 'IN_RUN' WHEN t.id = ANY($4) THEN 'OUTSIDE_RUN' END AS way \
           FROM payroll_trips t WHERE t.tenant_id = $1 AND t.status = 'APPROVED' \
             AND (t.pay_run_id = $2 OR (t.pay_run_id IS NULL AND (t.id = ANY($3) OR t.id = ANY($4))))) \
         UPDATE payroll_trips AS t SET pay_run_id = CASE WHEN w.way IS NOT NULL THEN $2::uuid END, pay_way = w.way \
         FROM wanted AS w WHERE t.tenant_id = $1 AND t.id = w.id AND t.pay_way IS DISTINCT FROM w.way \
           AND NOT ($5 AND w.way IS NULL)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(of(EntryPaymentWay::InRun))
    .bind(of(EntryPaymentWay::OutsideRun))
    .bind(exported)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("put business trips on a run"))?;
    Ok(())
}

/// The run pays nobody any more (deleted, or its month skipped): its trips wait for the next one. Returns the employee of each.
pub(crate) async fn release(tx: &mut TenantTx, run_id: Uuid) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "UPDATE payroll_trips SET pay_run_id = NULL, pay_way = NULL WHERE tenant_id = $1 AND pay_run_id = $2 \
         RETURNING employee_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("take the business trips off a run"))
}

/// May the run that carries a trip let it go? 409 `status` [`IN_PAYROLL`] when it was sent, approved or locked, BANK_FILE_EXPORTED
/// when it was reopened after its bank file was exported.
pub(crate) async fn may_let_go(tx: &mut TenantTx, run_id: Uuid) -> Result<(), AppError> {
    let (status, exported): (String, bool) = sqlx::query_as(
        "SELECT status, wps_exported_at IS NOT NULL FROM payroll_runs WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read the run of a business trip"))?;
    let open = [RunStatus::Draft, RunStatus::Calculated]
        .iter()
        .any(|one| one.db_value() == status);
    if !open {
        return Err(conflict(
            "A payroll run that was sent for approval, approved or locked carries the amount of this trip. Have the run returned or \
             reopened first.",
            "status",
            IN_PAYROLL,
        ));
    }
    if exported {
        return Err(conflict(
            "The bank file of the payroll run that carries this trip was exported, so the amount may be on its way.",
            "status",
            loans::run_payout::BANK_FILE_EXPORTED,
        ));
    }
    Ok(())
}

/// Why the calculated runs of an employee no longer say what would be paid.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Stale {
    /// Any run that reaches the trip could carry it.
    Approved,
    /// The run that carried it, if any did, and the trial runs, which show it too.
    Withdrawn(Option<Uuid>),
}

/// The calculated runs with a payslip of his that a trip was added to or taken from ask for a new calculation. The caller holds the
/// open runs.
pub(crate) async fn ask_for_calculation(
    tx: &mut TenantTx,
    employee_id: Uuid,
    first_day: CivilDate,
    why: Stale,
) -> Result<(), AppError> {
    let (any, run) = match why {
        Stale::Approved => (true, None),
        Stale::Withdrawn(run) => (false, run),
    };
    let first: NaiveDate = first_day.as_naive();
    sqlx::query(
        "UPDATE payroll_runs AS r SET needs_recalculation = true WHERE r.tenant_id = $1 AND r.status = 'CALCULATED' \
           AND r.period_end >= $3 AND ($4 OR r.id = $5 OR r.is_trial) \
           AND EXISTS (SELECT 1 FROM payroll_payslips AS p \
                       WHERE p.tenant_id = r.tenant_id AND p.run_id = r.id AND p.employee_id = $2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(first)
    .bind(any)
    .bind(run)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("ask for a new calculation after a trip"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trip_is_carried_by_the_payslip_it_is_on() {
        let run = Uuid::nil();
        let row = |person: u128| -> Row {
            let id = Uuid::from_u128(person);
            (
                id,
                id,
                30_000,
                DateTime::UNIX_EPOCH,
                None,
                None,
                NaiveDate::MIN,
            )
        };
        let offered = [
            entry(run, &row(1), EntryPaymentWay::InRun),
            entry(run, &row(2), EntryPaymentWay::InRun),
            entry(run, &row(3), EntryPaymentWay::OutsideRun),
            entry(run, &row(4), EntryPaymentWay::OutsideRun),
        ];
        // The second and the third have no contract that month, the fourth is not in the run.
        let salaries = HashMap::from([
            (Uuid::from_u128(1), true),
            (Uuid::from_u128(2), false),
            (Uuid::from_u128(3), false),
        ]);
        assert_eq!(
            reached(&offered, &salaries)
                .iter()
                .map(|entry| entry.employee_id.as_u128())
                .collect::<Vec<_>>(),
            [1, 3]
        );
    }
}
