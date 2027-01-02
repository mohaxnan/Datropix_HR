//! The leave module as payroll sees it (card T-0121; payroll depends on leave,
//! architecture/module-boundaries.md): the UNPAID leave days of employees in a period, read in the
//! caller's tenant transaction.
//!
//! [`unpaid_days_x100`] counts the calendar days of APPROVED requests whose type pays nothing (`pay_bp` 0,
//! no sick tiers) that fall inside the period, in hundredths of a day: 100 a day, 50 for a half-day request
//! (T-0253 S2). [`sick_reduced_days`] gives the sick days paid below the
//! full wage (Art. 117 tiers, card T-0169). A type is read by exactly one of the two. [`annual_paid_days_x100`] counts the days of
//! annual leave that are paid in full, which change no pay: a payslip may show them apart (T-0280 S7).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::AppError;
use sqlx::Row;
use uuid::Uuid;

use crate::law::{DayCount, FULL_PAY_BP, PayTier, TieredLeave, tier_days_in};
use crate::query_failed;
use crate::requests::LeaveStatus;
use crate::tiers::{self, DaysOff, StoredLeave};

/// Each leave that was approved, changed or taken back since `since`: (employee, when, the first
/// day whose pay it may move). Only for saying that a calculated run is out of date; a calculation says what the pay is.
pub async fn changed_since(
    tx: &mut TenantTx,
    since: DateTime<Utc>,
) -> Result<Vec<(Uuid, DateTime<Utc>, NaiveDate)>, AppError> {
    sqlx::query_as(
        "SELECT employee_id, GREATEST(decided_at, cancelled_at), start_date FROM leave_requests \
         WHERE tenant_id = $1 AND (status = 'APPROVED' OR cancelled_at IS NOT NULL) \
           AND GREATEST(decided_at, cancelled_at) > $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(since)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read what changed for a run"))
}

/// Unpaid leave days per employee inside `from..=to`, in HUNDREDTHS of a day (employees without any are
/// missing). A request of whole days counts 100 for each of its calendar days inside the period, as it always
/// did. A half-day request is one date and counts what it takes from a balance (`days_x100`, 50): two unpaid
/// halves of one date are one whole day, and no reader has to round.
pub async fn unpaid_days_x100(
    tx: &mut TenantTx,
    employees: &[Uuid],
    from: NaiveDate,
    to: NaiveDate,
) -> Result<HashMap<Uuid, i64>, AppError> {
    let rows: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT r.employee_id, SUM(CASE WHEN r.day_part IS NULL \
             THEN (LEAST(r.end_date, $4) - GREATEST(r.start_date, $3) + 1) * 100 \
             ELSE r.days_x100 END)::bigint \
         FROM leave_requests r JOIN leave_types t ON t.tenant_id = r.tenant_id AND t.id = r.leave_type_id \
         WHERE r.tenant_id = $1 AND r.employee_id = ANY($2) AND r.status = 'APPROVED' \
           AND r.start_date <= $4 AND r.end_date >= $3 AND t.pay_bp = 0 AND t.pay_tiers IS NULL \
         GROUP BY r.employee_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(from)
    .bind(to)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read unpaid leave days"))?;
    Ok(rows.into_iter().collect())
}

/// Days of approved ANNUAL leave at full pay inside each (employee, first day, last day), in hundredths of a day (T-0280 S7): 100
/// for each calendar day of a request of whole days, 50 for a half-day request. Employees without any are missing. It moves no
/// money: these days are paid as the days he worked.
pub async fn annual_paid_days_x100(
    tx: &mut TenantTx,
    spans: &[(Uuid, NaiveDate, NaiveDate)],
) -> Result<HashMap<Uuid, i64>, AppError> {
    let people: Vec<Uuid> = spans.iter().map(|(employee, ..)| *employee).collect();
    let first: Vec<NaiveDate> = spans.iter().map(|(_, first, _)| *first).collect();
    let last: Vec<NaiveDate> = spans.iter().map(|(.., last)| *last).collect();
    let rows: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT r.employee_id, SUM(CASE WHEN r.day_part IS NULL \
             THEN (LEAST(r.end_date, s.last) - GREATEST(r.start_date, s.first) + 1) * 100 \
             ELSE r.days_x100 END)::bigint \
         FROM UNNEST($2::uuid[], $3::date[], $4::date[]) AS s (employee_id, first, last) \
         JOIN leave_requests r ON r.tenant_id = $1 AND r.employee_id = s.employee_id \
         JOIN leave_types t ON t.tenant_id = r.tenant_id AND t.id = r.leave_type_id \
         WHERE r.status = 'APPROVED' AND r.start_date <= s.last AND r.end_date >= s.first \
           AND r.leave_type_code = $5 AND t.pay_bp = $6 AND t.pay_tiers IS NULL \
         GROUP BY r.employee_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(people)
    .bind(first)
    .bind(last)
    .bind(ANNUAL_TYPE_CODE)
    .bind(FULL_PAY_BP)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read paid annual leave days"))?;
    Ok(rows.into_iter().collect())
}

/// Hundredths of the day `date` that an unpaid leave of type `code` took as the leaves were in force at `at`: 100
/// for a request of whole days, 50 for each half-day request (two halves = 100). A leave that was taken back
/// since still counts there, as in [`lost_share_on`]. 100 when no request covers the date: a day of a confirmed
/// sheet keeps the whole day it was confirmed with.
pub async fn unpaid_day_x100_at(
    tx: &mut TenantTx,
    employee: Uuid,
    date: NaiveDate,
    code: &str,
    at: DateTime<Utc>,
) -> Result<i64, AppError> {
    const WHOLE: i64 = 100;
    type Row = (i64, DateTime<Utc>, Option<DateTime<Utc>>);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT (CASE WHEN r.day_part IS NULL THEN 100 ELSE r.days_x100 END)::bigint, r.decided_at, r.cancelled_at \
         FROM leave_requests r \
         WHERE r.tenant_id = $1 AND r.employee_id = $2 AND r.leave_type_code = $3 \
           AND (r.status = 'APPROVED' OR r.cancelled_at IS NOT NULL) AND r.decided_at IS NOT NULL \
           AND r.start_date <= $4 AND r.end_date >= $4 \
         ORDER BY r.decided_at, r.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(code)
    .bind(date)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the unpaid leave behind a day"))?;
    let in_force = |row: &&Row| row.1 <= at && row.2.is_none_or(|back| back > at);
    let then: i64 = rows.iter().filter(in_force).map(|row| row.0).sum();
    Ok(match (then, rows.last()) {
        (0, None) => WHOLE,
        // Decided while the sheet was being confirmed: the last one that was.
        (0, Some(last)) => last.0.min(WHOLE),
        (then, _) => then.min(WHOLE),
    })
}

/// A leave without pay that was approved, also one that was taken back later (T-0294).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnpaidLeave {
    pub employee_id: Uuid,
    pub start: NaiveDate,
    pub end: NaiveDate,
    /// What each of its days takes, in hundredths: 100, or 50 for a half-day request.
    pub day_x100: i64,
    /// It counts today.
    pub approved: bool,
    pub decided_at: DateTime<Utc>,
    pub cancelled_at: Option<DateTime<Utc>>,
}

impl UnpaidLeave {
    pub fn in_force(&self, at: DateTime<Utc>) -> bool {
        self.decided_at <= at && self.cancelled_at.is_none_or(|taken_back| taken_back > at)
    }

    /// The last time it began or stopped to count.
    pub fn changed_at(&self) -> DateTime<Utc> {
        self.cancelled_at.map_or(self.decided_at, |taken_back| {
            taken_back.max(self.decided_at)
        })
    }
}

/// The leaves without pay of the company, or of one person, as [`unpaid_days_x100`] counts them: what counts today and what once did.
pub async fn unpaid_leaves(
    tx: &mut TenantTx,
    employee: Option<Uuid>,
) -> Result<Vec<UnpaidLeave>, AppError> {
    type Row = (
        Uuid,
        NaiveDate,
        NaiveDate,
        i64,
        bool,
        DateTime<Utc>,
        Option<DateTime<Utc>>,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT r.employee_id, r.start_date, r.end_date, (CASE WHEN r.day_part IS NULL THEN 100 ELSE r.days_x100 END)::bigint, \
                r.status = 'APPROVED', r.decided_at, r.cancelled_at \
         FROM leave_requests r JOIN leave_types t ON t.tenant_id = r.tenant_id AND t.id = r.leave_type_id \
         WHERE r.tenant_id = $1 AND ($2::uuid IS NULL OR r.employee_id = $2) AND r.decided_at IS NOT NULL \
           AND (r.status = 'APPROVED' OR r.cancelled_at IS NOT NULL) AND t.pay_bp = 0 AND t.pay_tiers IS NULL \
         ORDER BY r.employee_id, r.start_date, r.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the leaves without pay"))?;
    Ok(rows
        .into_iter()
        .map(
            |(employee_id, start, end, day_x100, approved, decided_at, cancelled_at)| UnpaidLeave {
                employee_id,
                start,
                end,
                day_x100,
                approved,
                decided_at,
                cancelled_at,
            },
        )
        .collect())
}

/// A paid leave, sick leave too, that began or stopped to count after a run with one of its days was locked (T-0153, q1176-2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaidLeave {
    /// Whose, which days and when, as for a leave without pay.
    pub leave: UnpaidLeave,
    /// Its type has pay tiers: a day of it can be paid in part.
    pub tiered: bool,
}

/// The paid leaves of the company, or of one person, that changed after one of `runs` was locked: (first day, last day, lock). A leave that
/// was taken back is among them.
pub async fn paid_leaves_changed(
    tx: &mut TenantTx,
    employee: Option<Uuid>,
    runs: &[(NaiveDate, NaiveDate, DateTime<Utc>)],
) -> Result<Vec<PaidLeave>, AppError> {
    type Row = (
        Uuid,
        NaiveDate,
        NaiveDate,
        i64,
        bool,
        DateTime<Utc>,
        Option<DateTime<Utc>>,
        bool,
    );
    if runs.is_empty() {
        return Ok(Vec::new());
    }
    let firsts: Vec<NaiveDate> = runs.iter().map(|run| run.0).collect();
    let lasts: Vec<NaiveDate> = runs.iter().map(|run| run.1).collect();
    let locks: Vec<DateTime<Utc>> = runs.iter().map(|run| run.2).collect();
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT r.employee_id, r.start_date, r.end_date, (CASE WHEN r.day_part IS NULL THEN 100 ELSE r.days_x100 END)::bigint, \
                r.status = 'APPROVED', r.decided_at, r.cancelled_at, t.pay_tiers IS NOT NULL \
         FROM leave_requests r JOIN leave_types t ON t.tenant_id = r.tenant_id AND t.id = r.leave_type_id \
         WHERE r.tenant_id = $1 AND ($2::uuid IS NULL OR r.employee_id = $2) AND r.decided_at IS NOT NULL \
           AND (r.status = 'APPROVED' OR r.cancelled_at IS NOT NULL) AND NOT (t.pay_bp = 0 AND t.pay_tiers IS NULL) \
           AND EXISTS (SELECT 1 FROM UNNEST($3::date[], $4::date[], $5::timestamptz[]) AS run (first, last, locked) \
                       WHERE r.start_date <= run.last AND r.end_date >= run.first \
                         AND GREATEST(r.decided_at, r.cancelled_at) > run.locked) \
         ORDER BY r.employee_id, r.start_date, r.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(firsts)
    .bind(lasts)
    .bind(locks)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the paid leaves that changed after a lock"))?;
    Ok(rows
        .into_iter()
        .map(
            |(employee_id, start, end, day_x100, approved, decided_at, cancelled_at, tiered)| {
                PaidLeave {
                    leave: UnpaidLeave {
                        employee_id,
                        start,
                        end,
                        day_x100,
                        approved,
                        decided_at,
                        cancelled_at,
                    },
                    tiered,
                }
            },
        )
        .collect())
}

/// The codes of the leave types that pay nothing, as [`unpaid_days_x100`] counts them (T-0149).
pub async fn unpaid_type_codes(tx: &mut TenantTx) -> Result<HashSet<String>, AppError> {
    let codes: Vec<String> = sqlx::query_scalar(
        "SELECT code FROM (SELECT DISTINCT ON (code) code, pay_bp, pay_tiers FROM leave_types \
         WHERE tenant_id = $1 ORDER BY code, effective_from DESC) t WHERE pay_bp = 0 AND pay_tiers IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read unpaid leave types"))?;
    Ok(codes.into_iter().collect())
}

/// Approved sick days paid below the full wage (Art. 117, card T-0169), per employee, inside each
/// employee's own `(employee, first, last)` span: one [`PayTier`] per rate with the days of the
/// span at that rate. Employees without any are missing.
///
/// The tiers are worked out again from the APPROVED requests of the sick year ([`crate::law::tier_days`],
/// T-0228), not read from the request's `pay_breakdown`: that one also counted requests that were
/// still pending when it was submitted.
pub async fn sick_reduced_days(
    tx: &mut TenantTx,
    spans: &[(Uuid, NaiveDate, NaiveDate)],
) -> Result<HashMap<Uuid, Vec<PayTier>>, AppError> {
    let spans: Vec<SickSpan> = spans
        .iter()
        .map(|(employee_id, first, last)| SickSpan {
            employee_id: *employee_id,
            first: *first,
            last: *last,
            closed_at: None,
        })
        .collect();
    let tiers = sick_reduced_in(tx, &spans).await?;
    Ok(spans
        .iter()
        .map(|span| span.employee_id)
        .zip(tiers)
        .filter(|(_, tiers)| !tiers.is_empty())
        .collect())
}

/// Days of one employee whose sick tiers are asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SickSpan {
    pub employee_id: Uuid,
    pub first: NaiveDate,
    pub last: NaiveDate,
    /// When the payslip of these days was closed. The leaves INSIDE the span are then those that counted at
    /// that time; what came before the span is as it is known today. None = everything as of today.
    pub closed_at: Option<DateTime<Utc>>,
}

/// The sick days below the full wage of each span, in the order of `spans` (empty = none).
pub async fn sick_reduced_in(
    tx: &mut TenantTx,
    spans: &[SickSpan],
) -> Result<Vec<Vec<PayTier>>, AppError> {
    let mut people: Vec<Uuid> = spans.iter().map(|span| span.employee_id).collect();
    people.sort_unstable();
    people.dedup();
    let stored = tiers::stored(tx, &people).await?;
    if stored.is_empty() {
        return Ok(vec![Vec::new(); spans.len()]);
    }
    let off = DaysOff::of(tx, &stored).await?;
    let mut of_person: HashMap<Uuid, BTreeMap<&str, Vec<&StoredLeave>>> = HashMap::new();
    for one in &stored {
        let types = of_person.entry(one.employee_id).or_default();
        types.entry(one.code.as_str()).or_default().push(one);
    }
    Ok(spans
        .iter()
        .map(|span| {
            of_person
                .get(&span.employee_id)
                .into_iter()
                .flat_map(BTreeMap::values)
                .flat_map(|of_type| {
                    let leaves: Vec<TieredLeave> = of_type
                        .iter()
                        .filter(|one| counted_in(one, span))
                        .map(|one| one.leave.clone())
                        .collect();
                    off.tier_days_in(&leaves, span.first, span.last)
                })
                .filter(|tier| tier.pay_bp < FULL_PAY_BP)
                .collect()
        })
        .collect())
}

/// A leave that can cost pay in a month: of a type that pays nothing, or of one with pay tiers (T-0278).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PricedLeave {
    pub id: Uuid,
    pub employee_id: Uuid,
    pub code: String,
    pub start: NaiveDate,
    pub end: NaiveDate,
    /// The type pays nothing ([`unpaid_days_x100`]); else it has tiers ([`sick_reduced_days`]).
    pub unpaid: bool,
    /// It counts today; else it was taken back after its approval.
    pub approved: bool,
    pub decided_at: Option<DateTime<Utc>>,
    pub cancelled_at: Option<DateTime<Utc>>,
    /// The days with tiers that are paid below the full wage today; empty for an unpaid type.
    pub reduced_on: BTreeSet<NaiveDate>,
}

impl PricedLeave {
    pub fn covers(&self, date: NaiveDate) -> bool {
        self.start <= date && date <= self.end
    }

    pub fn in_force(&self, at: DateTime<Utc>) -> bool {
        self.decided_at.is_some_and(|decided| decided <= at)
            && self.cancelled_at.is_none_or(|taken_back| taken_back > at)
    }
}

/// The leaves of `employees` that touch `from..=to` and can cost pay, by employee and start: those that are approved
/// and those that were taken back after it. Which of them a payslip deducted, the caller decides.
pub async fn priced_leaves(
    tx: &mut TenantTx,
    employees: &[Uuid],
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<PricedLeave>, AppError> {
    let rows = sqlx::query(
        "SELECT r.id, r.employee_id, r.leave_type_code, r.start_date, r.end_date, t.pay_tiers IS NULL AS unpaid, \
                r.status = 'APPROVED' AS approved, r.decided_at, r.cancelled_at \
         FROM leave_requests r JOIN leave_types t ON t.tenant_id = r.tenant_id AND t.id = r.leave_type_id \
         WHERE r.tenant_id = $1 AND r.employee_id = ANY($2) AND r.start_date <= $4 AND r.end_date >= $3 \
           AND (r.status = 'APPROVED' OR (r.cancelled_at IS NOT NULL AND r.decided_at IS NOT NULL)) \
           AND (t.pay_tiers IS NOT NULL OR t.pay_bp = 0) \
         ORDER BY r.employee_id, r.start_date, r.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(from)
    .bind(to)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read leaves that cost pay"))?;
    let mut found = rows
        .iter()
        .map(|row| {
            Ok(PricedLeave {
                id: row.try_get("id")?,
                employee_id: row.try_get("employee_id")?,
                code: row.try_get("leave_type_code")?,
                start: row.try_get("start_date")?,
                end: row.try_get("end_date")?,
                unpaid: row.try_get("unpaid")?,
                approved: row.try_get("approved")?,
                decided_at: row.try_get("decided_at")?,
                cancelled_at: row.try_get("cancelled_at")?,
                reduced_on: BTreeSet::new(),
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(query_failed("decode leaves that cost pay"))?;
    let mut tiered: Vec<Uuid> = found
        .iter()
        .filter(|leave| !leave.unpaid && leave.approved)
        .map(|leave| leave.employee_id)
        .collect();
    tiered.dedup();
    if tiered.is_empty() {
        return Ok(found);
    }
    // The tier of a day follows from all leaves of the sick year, not from its own (T-0228).
    let stored = tiers::stored(tx, &tiered).await?;
    let off = DaysOff::of(tx, &stored).await?;
    let mut of_type: BTreeMap<(Uuid, &str), Vec<&StoredLeave>> = BTreeMap::new();
    for one in stored
        .iter()
        .filter(|one| one.status == LeaveStatus::Approved)
    {
        let key = (one.employee_id, one.code.as_str());
        of_type.entry(key).or_default().push(one);
    }
    let mut reduced: HashMap<Uuid, BTreeSet<NaiveDate>> = HashMap::new();
    for of_type in of_type.values() {
        let leaves: Vec<TieredLeave> = of_type.iter().map(|one| one.leave.clone()).collect();
        for day in off.tier_days(&leaves) {
            let paid = off.per_rate(&leaves, &[day]);
            if from <= day.date && day.date <= to && paid.iter().any(|t| t.pay_bp < FULL_PAY_BP) {
                reduced
                    .entry(of_type[day.leave].id)
                    .or_default()
                    .insert(day.date);
            }
        }
    }
    for leave in &mut found {
        leave.reduced_on = reduced.remove(&leave.id).unwrap_or_default();
    }
    Ok(found)
}

/// Does this leave count for the span (see [`SickSpan::closed_at`])?
fn counted_in(one: &StoredLeave, span: &SickSpan) -> bool {
    let inside = one.leave.start <= span.last && one.leave.end >= span.first;
    match span.closed_at.filter(|_| inside) {
        Some(closed) => {
            one.decided_at.is_some_and(|decided| decided <= closed)
                && one
                    .cancelled_at
                    .is_none_or(|taken_back| taken_back > closed)
        }
        None => one.status == LeaveStatus::Approved,
    }
}

/// The leave of `employee` that overlaps `from..=to`, of every type, half days too: in force at `at`, or today (T-0288 S2d: what a salary
/// that was locked then counted).
pub async fn leave_counted(
    tx: &mut TenantTx,
    employee: Uuid,
    days: (NaiveDate, NaiveDate),
    at: Option<DateTime<Utc>>,
) -> Result<Vec<attendance::LeaveSpan>, AppError> {
    crate::calendar::leave_spans(tx, &[employee], days, at).await
}

/// (start, end, day count, tiers, decided at, taken back at, pays nothing) of a request that
/// was approved.
type OnceApproved = (
    NaiveDate,
    NaiveDate,
    String,
    Option<serde_json::Value>,
    DateTime<Utc>,
    Option<DateTime<Utc>>,
    bool,
);

/// The share of the daily wage (basis points) that `date` loses as a day of a leave of type `code`, with the
/// leaves as they were in force at `at`; None = now (q525-1). A leave that was taken back since still counts
/// there: a confirmed attendance sheet keeps its day until the difference is settled. The day itself is no
/// holiday, whatever was entered later. 10000 for an unpaid type ([`unpaid_days_x100`]), 0 for one paid in full.
/// A half-day request is not told apart here (the confirmed sheet stores no half yet, T-0253 part B).
pub async fn lost_share_on(
    tx: &mut TenantTx,
    employee: Uuid,
    date: NaiveDate,
    code: &str,
    at: Option<DateTime<Utc>>,
) -> Result<i32, AppError> {
    // All of them since the first one: a date limit would start the sick year on a wrong day (T-0228).
    let rows: Vec<OnceApproved> = sqlx::query_as(
        "SELECT r.start_date, r.end_date, t.day_count, t.pay_tiers, r.decided_at, r.cancelled_at, \
         t.pay_bp = 0 AND t.pay_tiers IS NULL \
         FROM leave_requests r JOIN leave_types t ON t.tenant_id = r.tenant_id AND t.id = r.leave_type_id \
         WHERE r.tenant_id = $1 AND r.employee_id = $2 AND r.leave_type_code = $3 \
           AND (r.status = 'APPROVED' OR r.cancelled_at IS NOT NULL) AND r.start_date <= $4 \
         ORDER BY r.decided_at, r.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(code)
    .bind(date)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the leaves behind a day"))?;
    let in_force = |row: &OnceApproved| match at {
        Some(at) => row.4 <= at && row.5.is_none_or(|back| back > at),
        None => row.5.is_none(),
    };
    let covers = |row: &OnceApproved| row.0 <= date && date <= row.1;
    // The one in force; else the last one that was (decided while the sheet was being confirmed).
    let found = rows
        .iter()
        .position(|row| covers(row) && in_force(row))
        .or_else(|| rows.iter().rposition(covers));
    let Some(found) = found else {
        // Requests are never deleted, so the day has one. Better no salary than a wrong one.
        tracing::error!("a leave day of a confirmed sheet has no leave request");
        return Err(AppError::internal());
    };
    if rows[found].6 {
        return Ok(FULL_PAY_BP);
    }
    let mut leaves = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        if index != found && (!in_force(row) || covers(row)) {
            continue;
        }
        let (start, end, day_count, tiers, ..) = row;
        leaves.push(TieredLeave {
            start: *start,
            end: *end,
            day_count: DayCount::from_db(day_count).ok_or_else(AppError::internal)?,
            tiers: match tiers {
                Some(value) => {
                    serde_json::from_value(value.clone()).map_err(|_| AppError::internal())?
                }
                None => Vec::new(),
            },
        });
    }
    let weekend = tenancy::current_settings(tx).await?.weekend_days;
    let first = rows.iter().map(|row| row.0).min().unwrap_or(date);
    let mut holidays = crate::holidays::company_dates(tx, first, date).await?;
    holidays.remove(&date);
    let tiers = tier_days_in(&leaves, date, date, &weekend, &holidays);
    Ok(tiers.first().map_or(0, |tier| FULL_PAY_BP - tier.pay_bp))
}

/// The ANNUAL leave balance still available to an employee on `as_of` (hundredths of a day; may
/// be negative after a correction), for the leave encashment of the end-of-service settlement
/// (card T-0122; eos depends on leave). `None` for an unknown employee or a company without an
/// annual (ACCRUAL) leave type. Seeds the leave setup on first use.
pub async fn annual_available_x100(
    tx: &mut TenantTx,
    employee_id: Uuid,
    as_of: NaiveDate,
) -> Result<Option<i64>, AppError> {
    let Some(employee) = people::directory::employee_facts(tx, employee_id).await? else {
        return Ok(None);
    };
    crate::ensure_setup(tx).await?;
    let annual = crate::types::current_versions(tx, as_of)
        .await?
        .into_iter()
        .find(|t| t.code == ANNUAL_TYPE_CODE && t.balance_rule == crate::law::BalanceRule::Accrual);
    let Some(annual) = annual else {
        return Ok(None);
    };
    let balance = crate::balances::balance_of(tx, &employee, &annual, as_of).await?;
    Ok(Some(balance.available_x100))
}

/// [`annual_available_x100`] of many employees in a fixed number of statements (card T-0156: the
/// end-of-service liability report called it once per employee, about 8 statements each). Same
/// rules; an unknown employee or a company without an annual (ACCRUAL) type maps to `None`, as
/// does an id missing from the result. Seeds the leave setup on first use (when at least one
/// employee exists, as the single call does).
pub async fn annual_available_for(
    tx: &mut TenantTx,
    employee_ids: &[Uuid],
    as_of: NaiveDate,
) -> Result<HashMap<Uuid, Option<i64>>, AppError> {
    let employees = people::directory::employee_facts_of(tx, employee_ids).await?;
    let mut out: HashMap<Uuid, Option<i64>> = employee_ids.iter().map(|id| (*id, None)).collect();
    if employees.is_empty() {
        return Ok(out);
    }
    crate::ensure_setup(tx).await?;
    let annual = crate::types::current_versions(tx, as_of)
        .await?
        .into_iter()
        .find(|t| t.code == ANNUAL_TYPE_CODE && t.balance_rule == crate::law::BalanceRule::Accrual);
    let Some(annual) = annual else {
        return Ok(out);
    };
    let balances =
        crate::balances::balances_of(tx, &employees, std::slice::from_ref(&annual), as_of).await?;
    for (employee, items) in balances {
        out.insert(employee, items.first().map(|b| b.available_x100));
    }
    Ok(out)
}

/// The unused annual leave of an employee, counted twice from the same rows in one pass (T-0152 S2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnnualDays {
    /// Hundredths of a day: exactly what [`annual_available_x100`] and the balance screens give.
    pub x100: i64,
    /// The same balance before the accrual is floored to a hundredth, in 1/[`EXACT_UNITS_PER_DAY`] of a day. Money
    /// paid for these days is calculated from this and rounded once, on the money.
    pub exact: i64,
}

/// One day in the unit of [`AnnualDays::exact`]: a hundredth of a day / 365 ([`crate::law::DayUnit::Exact`]).
pub const EXACT_UNITS_PER_DAY: i64 = crate::law::DayUnit::Exact.per_day();

/// [`annual_available_for`] with the exact days beside the hundredths. Same rules, same statements, same `None`s.
pub async fn annual_days_for(
    tx: &mut TenantTx,
    employee_ids: &[Uuid],
    as_of: NaiveDate,
) -> Result<HashMap<Uuid, Option<AnnualDays>>, AppError> {
    let employees = people::directory::employee_facts_of(tx, employee_ids).await?;
    let mut out: HashMap<Uuid, Option<AnnualDays>> =
        employee_ids.iter().map(|id| (*id, None)).collect();
    if employees.is_empty() {
        return Ok(out);
    }
    crate::ensure_setup(tx).await?;
    let annual = crate::types::current_versions(tx, as_of)
        .await?
        .into_iter()
        .find(|t| t.code == ANNUAL_TYPE_CODE && t.balance_rule == crate::law::BalanceRule::Accrual);
    let Some(annual) = annual else {
        return Ok(out);
    };
    let days = crate::balances::available_exact_of(tx, &employees, &annual, as_of).await?;
    for (employee, (x100, exact)) in days {
        out.insert(employee, Some(AnnualDays { x100, exact }));
    }
    Ok(out)
}

/// [`annual_days_for`] of one employee (`None` as [`annual_available_x100`]: unknown employee, or no annual
/// ACCRUAL type).
pub async fn annual_days(
    tx: &mut TenantTx,
    employee_id: Uuid,
    as_of: NaiveDate,
) -> Result<Option<AnnualDays>, AppError> {
    Ok(annual_days_for(tx, &[employee_id], as_of)
        .await?
        .remove(&employee_id)
        .flatten())
}

/// The code of the annual leave type (leave::law defaults).
pub const ANNUAL_TYPE_CODE: &str = "annual";
