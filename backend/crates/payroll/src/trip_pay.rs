//! How the amount of an approved business trip (T-0270, migration 0173) and of an approved ticket request (T-0297, migration 0175)
//! reaches the employee: as a ready addition of his payslip, [`BUSINESS_TRIP`] or [`FLIGHT_TICKET`], in the salary or by hand outside
//! the run, as the item says in the pay group of the run ([`crate::entry_ways`]). Both go the same way ([`KINDS`]).
//!
//! **Once.** `pay_run_id` is the one run that carries the request. Every calculation reads those it may carry ([`for_run`]) and says at
//! its end which it really carries ([`hold`]); what it no longer carries is free for the next run. So a new calculation, a reopened run
//! or a person who left the run never pay one twice or lose it. A run that is deleted or whose month is skipped gives them back
//! ([`release`]). The database refuses any change of it once the run was sent, approved or locked.
//!
//! **Which month.** The first open run that is calculated after the approval and does not end before the trip, or the year of the
//! tickets, begins: that month, and a later one when it is closed.
//!
//! The switch of the item stops new requests ([`crate::trip_switch`]), never the payment of an approved one.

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
/// The ready addition flight tickets are paid as.
pub const FLIGHT_TICKET: &str = "ADD_READY_FLIGHT_TICKET";

/// (request, employee, amount, when it was decided, the run that carries it, its way there, the day it counts from for a settlement).
type Row = (
    Uuid,
    Uuid,
    i64,
    DateTime<Utc>,
    Option<Uuid>,
    Option<String>,
    NaiveDate,
);

fn entry(run_id: Uuid, code: &str, row: &Row, way: EntryPaymentWay) -> RunEntry {
    RunEntry {
        id: row.0,
        run_id,
        employee_id: row.1,
        kind: EntryKind::Addition,
        code: code.to_owned(),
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

/// One kind of request that a run pays: its item and the statements on its table.
struct Kind {
    code: &'static str,
    /// $2 the run, $3 it was sent, $4 its last day.
    read: &'static str,
    /// [`Kind::read`], and the rows stay locked.
    lock: &'static str,
    /// Approved and not in a locked run, of the employees $2.
    unpaid: &'static str,
    /// Of the employee $2, approved with an amount and on no run.
    free: &'static str,
    /// Of the employee $2, approved without an amount that somebody has to type.
    no_amount: &'static str,
    /// Does a run that is not locked, or was locked after $3, carry one of the employee $2?
    on_a_run: &'static str,
    /// Carried by the run $2, of the employee $3.
    carried: &'static str,
    /// The run $2 carries exactly $3 in the salary and $4 outside it; $5: it lets none go.
    hold: &'static str,
    release: &'static str,
    /// Who has one that the run $2 carries, and the earliest day one of his counts from.
    whose: &'static str,
}

/// `$from`: the first day a run has to reach. `$to`: the last one. `$began`: the day it counts from for a settlement that pays it by hand.
/// `$open`: what else keeps a run from paying it.
macro_rules! kind {
    (@to_pay $table:literal, $from:literal, $began:literal, $open:literal, $lock:literal) => {
        concat!(
            "SELECT id, employee_id, amount, decided_at, pay_run_id, pay_way, ", $began, " FROM ", $table, " \
             WHERE tenant_id = $1 AND status = 'APPROVED' AND amount > 0", $open, " \
               AND (pay_run_id = $2 OR (pay_run_id IS NULL AND NOT $3 AND ", $from, " <= $4)) \
             ORDER BY decided_at, id", $lock
        )
    };
    ($code:expr, $table:literal, $from:literal, $to:literal, $began:literal, $open:literal) => {
        Kind {
            code: $code,
            read: kind!(@to_pay $table, $from, $began, $open, ""),
            lock: kind!(@to_pay $table, $from, $began, $open, " FOR UPDATE"),
            unpaid: concat!(
                "SELECT DISTINCT t.employee_id FROM ", $table, " t \
                 LEFT JOIN payroll_runs r ON r.tenant_id = t.tenant_id AND r.id = t.pay_run_id \
                 WHERE t.tenant_id = $1 AND t.employee_id = ANY($2) AND t.status = 'APPROVED' AND t.amount > 0", $open, " \
                   AND (t.pay_run_id IS NULL OR r.status <> 'LOCKED')"
            ),
            free: concat!(
                "SELECT id, ", $from, ", ", $to, ", ", $began, ", amount FROM ", $table, " \
                 WHERE tenant_id = $1 AND employee_id = $2 AND status = 'APPROVED' AND amount > 0", $open, " AND pay_run_id IS NULL \
                 ORDER BY 2, id"
            ),
            no_amount: concat!(
                "SELECT count(*) FROM ", $table, " \
                 WHERE tenant_id = $1 AND employee_id = $2 AND status = 'APPROVED' AND amount IS NULL", $open
            ),
            on_a_run: concat!(
                "SELECT EXISTS (SELECT 1 FROM ", $table, " t \
                   JOIN payroll_runs r ON r.tenant_id = t.tenant_id AND r.id = t.pay_run_id \
                 WHERE t.tenant_id = $1 AND t.employee_id = $2 AND t.status = 'APPROVED' AND t.amount > 0", $open, " \
                   AND (r.status <> 'LOCKED' OR r.locked_at > $3))"
            ),
            carried: concat!(
                "SELECT id, employee_id, amount, decided_at, pay_run_id, pay_way, ", $began, " FROM ", $table, " \
                 WHERE tenant_id = $1 AND pay_run_id = $2 AND employee_id = $3 ORDER BY decided_at, id"
            ),
            hold: concat!(
                "WITH wanted AS ( \
                   SELECT t.id, CASE WHEN t.id = ANY($3) THEN 'IN_RUN' WHEN t.id = ANY($4) THEN 'OUTSIDE_RUN' END AS way \
                   FROM ", $table, " t WHERE t.tenant_id = $1 AND t.status = 'APPROVED' \
                     AND (t.pay_run_id = $2 OR (t.pay_run_id IS NULL AND (t.id = ANY($3) OR t.id = ANY($4))))) \
                 UPDATE ", $table, " AS t SET pay_run_id = CASE WHEN w.way IS NOT NULL THEN $2::uuid END, pay_way = w.way \
                 FROM wanted AS w WHERE t.tenant_id = $1 AND t.id = w.id AND t.pay_way IS DISTINCT FROM w.way \
                   AND NOT ($5 AND w.way IS NULL)"
            ),
            release: concat!(
                "UPDATE ", $table, " SET pay_run_id = NULL, pay_way = NULL WHERE tenant_id = $1 AND pay_run_id = $2 \
                 RETURNING employee_id"
            ),
            whose: concat!(
                "SELECT employee_id, MIN(", $began, ") FROM ", $table, " \
                 WHERE tenant_id = $1 AND pay_run_id = $2 AND status = 'APPROVED' GROUP BY employee_id"
            ),
        }
    };
}

const TRIPS: Kind = kind!(
    BUSINESS_TRIP,
    "payroll_trips",
    "first_day",
    "last_day",
    "first_day",
    " AND NOT paid_outside_run"
);
/// The year began before he asked: somebody who left, came back and asks for the same year is not paid by the settlement he had before.
const TICKETS: Kind = kind!(
    FLIGHT_TICKET,
    "payroll_ticket_requests",
    "make_date(year, 1, 1)",
    "make_date(year, 12, 31)",
    "GREATEST(make_date(year, 1, 1), (created_at AT TIME ZONE 'Asia/Riyadh')::date)",
    ""
);
/// Always in this order, so that two calculations lock the rows in the same one.
const KINDS: [Kind; 2] = [TRIPS, TICKETS];

/// Is `code` the item of a request that a run pays and holds ([`KINDS`])? A settlement does not pay such a line (q1138-9).
pub(crate) fn pays(code: &str) -> bool {
    KINDS.iter().any(|kind| kind.code == code)
}

/// The day a ticket request of `year` that was made at `created_at` counts from for a settlement, as [`TICKETS`] has it.
pub(crate) fn ticket_began(year: i32, created_at: DateTime<Utc>) -> Option<NaiveDate> {
    let first = NaiveDate::from_ymd_opt(year, 1, 1)?;
    Some(first.max(approvals::saudi_date(created_at)))
}

/// The requests `run` may carry, as entries of it (their id is the id of the request), oldest decision of a kind first. `sent`: it was
/// sent, so only those it carries. `kept`: it was sent or was ever locked, so those it carries keep their way. They stay locked until
/// the transaction ends; a trial run only reads them, and those another run carries are not its own.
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
    let mut found = Vec::new();
    for kind in &KINDS {
        let statement = if run.is_trial { kind.read } else { kind.lock };
        let mut rows: Vec<Row> = sqlx::query_as(statement)
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(run.id)
            .bind(sent)
            .bind(run.period_end.as_naive())
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("read approved requests to pay"))?;
        if let Some(leavers) = leavers.filter(|_| !rows.is_empty()) {
            let people: Vec<Uuid> = rows.iter().map(|row| row.1).collect();
            let settled = leavers.settled_by_hand(tx, &people, kind.code).await?;
            rows.retain(|row| {
                (run.reopen_count > 0 && row.4.is_some())
                    || settled.get(&row.1).is_none_or(|to| row.6 > *to)
            });
        }
        found.push((kind.code, rows));
    }
    if found.iter().all(|(_, rows)| rows.is_empty()) {
        return Ok(Vec::new());
    }
    let ways = Ways::read(tx, Some(run.pay_group_id)).await?;
    let mut entries = Vec::new();
    for (code, rows) in &found {
        let way = ways.of(EntryKind::Addition, code).default;
        for row in rows {
            let stored = row
                .5
                .as_deref()
                .filter(|_| kept)
                .map(|way| EntryPaymentWay::from_db(way).ok_or_else(AppError::internal))
                .transpose()?;
            entries.push(entry(run.id, code, row, stored.unwrap_or(way)));
        }
    }
    Ok(entries)
}

/// Whose trip or ticket `run` carries although a settlement pays it by hand since: the next calculation lets it go.
pub(crate) async fn settled_meanwhile(
    tx: &mut TenantTx,
    leavers: Option<&dyn Leavers>,
    run: &PayrollRun,
) -> Result<HashSet<Uuid>, AppError> {
    let mut found = HashSet::new();
    let Some(leavers) = leavers.filter(|_| run.reopen_count == 0) else {
        return Ok(found);
    };
    for kind in &KINDS {
        let carried: Vec<(Uuid, NaiveDate)> = sqlx::query_as(kind.whose)
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(run.id)
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("read whose requests a run carries"))?;
        if carried.is_empty() {
            continue;
        }
        let people: Vec<Uuid> = carried.iter().map(|(who, _)| *who).collect();
        let settled = leavers.settled_by_hand(tx, &people, kind.code).await?;
        found.extend(
            carried
                .into_iter()
                .filter(|(who, began)| settled.get(who).is_some_and(|to| began <= to))
                .map(|(who, _)| who),
        );
    }
    Ok(found)
}

/// Marks the entries typed by hand as one of these items for somebody whose approved request is not paid yet: that one comes into a run
/// by itself (q1128-4). A warning; nothing is refused.
pub(crate) async fn warn_by_hand(
    tx: &mut TenantTx,
    entries: &mut [RunEntry],
) -> Result<(), AppError> {
    for kind in &KINDS {
        let typed = |entry: &RunEntry| entry.kind == EntryKind::Addition && entry.code == kind.code;
        let people: Vec<Uuid> = entries
            .iter()
            .filter(|entry| typed(entry))
            .map(|entry| entry.employee_id)
            .collect();
        if people.is_empty() {
            continue;
        }
        let unpaid: Vec<Uuid> = sqlx::query_scalar(kind.unpaid)
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(&people)
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("find unpaid requests of typed entries"))?;
        for entry in entries.iter_mut().filter(|entry| typed(entry)) {
            if unpaid.contains(&entry.employee_id) {
                entry.also_taken_by_system = Some(kind.code.to_owned());
            }
        }
    }
    Ok(())
}

/// An approved request no run has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FreeRequest {
    pub id: Uuid,
    /// The days of the trip, or of the year of the tickets.
    pub first_day: CivilDate,
    pub last_day: CivilDate,
    /// The day it counts from for a settlement that pays it by hand ([`for_run`]).
    pub began: CivilDate,
    pub amount: Money,
}

/// The approved requests of one kind of an employee, as his final settlement names them (q1128-3, q1151-3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unpaid {
    /// No run has them, by their first day.
    pub free: Vec<FreeRequest>,
    /// How many more are approved without an amount: nobody pays them until somebody types it.
    pub no_amount: i64,
    /// He is in no later run, so none will take them.
    pub no_run: bool,
    /// A run carries one of his and may still pay it, or was locked after the `since` of the caller.
    pub carried: bool,
}

/// The [`Unpaid`] requests of `employee_id` that are paid as `code`, [`BUSINESS_TRIP`] or [`FLIGHT_TICKET`]. `since`: when somebody first
/// typed that item by hand. No permission check: the caller checks its own.
pub async fn unpaid_of(
    tx: &mut TenantTx,
    employee_id: Uuid,
    code: &str,
    since: Option<DateTime<Utc>>,
) -> Result<Unpaid, AppError> {
    let kind = KINDS
        .iter()
        .find(|kind| kind.code == code)
        .ok_or_else(AppError::internal)?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let free: Vec<(Uuid, NaiveDate, NaiveDate, NaiveDate, i64)> = sqlx::query_as(kind.free)
        .bind(tenant)
        .bind(employee_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("read the unpaid requests of a leaver"))?;
    let no_amount: i64 = sqlx::query_scalar(kind.no_amount)
        .bind(tenant)
        .bind(employee_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed(
            "count the requests of a leaver without an amount",
        ))?;
    let carried: bool = sqlx::query_scalar(kind.on_a_run)
        .bind(tenant)
        .bind(employee_id)
        .bind(since)
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("find the runs with requests of a leaver"))?;
    let no_run = !free.is_empty() && {
        let waits = corrections::waits_for(tx, &[employee_id]).await?;
        waits.get(&employee_id) == Some(&PayslipCorrectionWaitsFor::FinalSettlement)
    };
    Ok(Unpaid {
        free: free
            .into_iter()
            .map(|(id, first, last, began, amount)| FreeRequest {
                id,
                first_day: CivilDate::from_naive(first),
                last_day: CivilDate::from_naive(last),
                began: CivilDate::from_naive(began),
                amount: Money::from_halalas(amount),
            })
            .collect(),
        no_amount,
        no_run,
        carried,
    })
}

/// The requests of one employee a run carries, as entries of it: for the month of a payslip that is worked out again.
pub(crate) async fn carried_by(
    tx: &mut TenantTx,
    run_id: Uuid,
    employee_id: Uuid,
) -> Result<Vec<RunEntry>, AppError> {
    let mut entries = Vec::new();
    for kind in &KINDS {
        let rows: Vec<Row> = sqlx::query_as(kind.carried)
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(run_id)
            .bind(employee_id)
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("read the paid requests of a payslip"))?;
        for row in &rows {
            let way = row.5.as_deref().and_then(EntryPaymentWay::from_db);
            let way = way.ok_or_else(AppError::internal)?;
            entries.push(entry(run_id, kind.code, row, way));
        }
    }
    Ok(entries)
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

/// `run_id` carries exactly the requests `carried`, each one that [`for_run`] gave it; what it carried before is free again. `exported`:
/// not when its bank file was exported before it was reopened, since the bank may have paid it (as for loans, q1004-8).
pub(crate) async fn hold(
    tx: &mut TenantTx,
    run_id: Uuid,
    carried: &[RunEntry],
    exported: bool,
) -> Result<(), AppError> {
    for kind in &KINDS {
        let of = |way| -> Vec<Uuid> {
            carried
                .iter()
                .filter(|entry| entry.code == kind.code && entry.payment_way == way)
                .map(|entry| entry.id)
                .collect()
        };
        sqlx::query(kind.hold)
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(run_id)
            .bind(of(EntryPaymentWay::InRun))
            .bind(of(EntryPaymentWay::OutsideRun))
            .bind(exported)
            .execute(&mut **tx)
            .await
            .map_err(query_failed("put approved requests on a run"))?;
    }
    Ok(())
}

/// The employee of each request a run gave back.
#[derive(Debug, Default)]
pub(crate) struct Released {
    pub trips: Vec<Uuid>,
    pub tickets: Vec<Uuid>,
}

/// The run pays nobody any more (deleted, or its month skipped): its trips and tickets wait for the next one.
pub(crate) async fn release(tx: &mut TenantTx, run_id: Uuid) -> Result<Released, AppError> {
    Ok(Released {
        trips: release_of(tx, &TRIPS, run_id).await?,
        tickets: release_of(tx, &TICKETS, run_id).await?,
    })
}

async fn release_of(tx: &mut TenantTx, kind: &Kind, run_id: Uuid) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(kind.release)
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(run_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("take approved requests off a run"))
}

/// May the run that carries a request let it go? 409 `status` [`IN_PAYROLL`] when it was sent, approved or locked, BANK_FILE_EXPORTED
/// when it was reopened after its bank file was exported.
pub(crate) async fn may_let_go(tx: &mut TenantTx, run_id: Uuid) -> Result<(), AppError> {
    let (status, exported): (String, bool) = sqlx::query_as(
        "SELECT status, wps_exported_at IS NOT NULL FROM payroll_runs WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read the run of an approved request"))?;
    let open = [RunStatus::Draft, RunStatus::Calculated]
        .iter()
        .any(|one| one.db_value() == status);
    if !open {
        return Err(conflict(
            "A payroll run that was sent for approval, approved or locked carries this amount. Have the run returned or \
             reopened first.",
            "status",
            IN_PAYROLL,
        ));
    }
    if exported {
        return Err(conflict(
            "The bank file of the payroll run that carries this amount was exported, so it may be on its way.",
            "status",
            loans::run_payout::BANK_FILE_EXPORTED,
        ));
    }
    Ok(())
}

/// Why the calculated runs of an employee no longer say what would be paid.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Stale {
    /// Any run that reaches its first day could carry it.
    Approved,
    /// The run that carried it, if any did, and the trial runs, which show it too.
    Withdrawn(Option<Uuid>),
}

/// The calculated runs with a payslip of his that an approved request was added to or taken from ask for a new calculation. The caller holds the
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
    .map_err(query_failed("ask for a new calculation after a request"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_is_carried_by_the_payslip_it_is_on() {
        let run = Uuid::nil();
        let row = |person: u128| -> Row {
            let id = Uuid::from_u128(person);
            let began = NaiveDate::default();
            (id, id, 30_000, DateTime::UNIX_EPOCH, None, None, began)
        };
        let offered = [
            entry(run, FLIGHT_TICKET, &row(1), EntryPaymentWay::InRun),
            entry(run, FLIGHT_TICKET, &row(2), EntryPaymentWay::InRun),
            entry(run, FLIGHT_TICKET, &row(3), EntryPaymentWay::OutsideRun),
            entry(run, FLIGHT_TICKET, &row(4), EntryPaymentWay::OutsideRun),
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
