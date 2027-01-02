//! What happens to a confirmed day when something about it changes (T-0149 part 2b, spec ux/15 §7).
//!
//! - A FACT (punch, correction, leave, holiday) is accepted: [`fact_changed`] runs in the transaction
//!   that writes it, computes the day again and keeps one waiting difference per person and day. The
//!   difference is measured against the last settled value of the day, else the confirmed one; when
//!   the day pays the same again, the waiting difference is closed (VOID).
//! - A RULE (schedule, special case) is refused: [`refuse_confirmed_days`].
//! - The days after an early closing day, and the week that ends in them, are judged once when the
//!   month is over: [`judge_later_days`] writes them as differences and marks the version.
//!
//! - A LEAVE on a day without a confirmed value is the leave module's while his run is not locked. After that only the leave the run
//!   counted is, and every other one opens a difference ([`late_leave`], T-0293), which waits for HR like all of them.
//!
//! Locks: facts and rules share the legal entity's advisory lock, which a confirmation, a reopening
//! and a settlement hold alone. After it, the confirmed sheet row is locked, so two facts of one day
//! are judged one after the other and the second sees the first.
//!
//! Which sheet? Each day of a person belongs to the legal entity that employed him on THAT day
//! ([`people::entities`]). A move counts from the day it is entered and only finished days are ever
//! confirmed, so a closed day never changes its sheet: a fact is judged on exactly one.
//!
//! Dates of service: whoever changes a hire date or an end of service shares the locks of the whole
//! company first ([`super::SheetDates`]), so the change is in the version or it is judged here. A
//! fact holds the rows of its people, so it and such a change are judged one after the other.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::{DateTime, Duration, Months, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, ErrorCode, Timestamp};
use people::directory::EmployeeFacts;
use people::entities::entity_histories;
use sqlx::Row;
use uuid::Uuid;

use super::days::SheetDay;
use super::switches;
use super::value::{Effect, with_short};
use super::{
    Places, SheetDayValue, SheetDifferenceCause, SheetOf, Stored, Version, last_day, members_of,
    refusal, stored_columns, to_stored,
};
use crate::compute::DayStatus;
use crate::report::{compute_days, week_start};
use crate::{AbsenceCalendar, LeaveSpan, SheetPorts, query_failed};

/// The last day on which a sheet can begin its month and still hold `day`.
fn sheets_until(day: NaiveDate) -> NaiveDate {
    day.checked_add_months(Months::new(1)).unwrap_or(day)
}

// --- locks ----------------------------------------------------------------------------------------

/// The lock of a legal entity's sheets until the transaction ends: shared by facts and schedule
/// changes, alone for whoever confirms, reopens, settles or judges later days.
pub(super) async fn lock_entity(
    tx: &mut TenantTx,
    entity: Uuid,
    alone: bool,
) -> Result<(), AppError> {
    let lock = if alone {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
    } else {
        sqlx::query("SELECT pg_advisory_xact_lock_shared(hashtextextended($1, 0))")
    };
    lock.bind(format!("time_sheet:{entity}"))
        .execute(&mut **tx)
        .await
        .map(|_| ())
        .map_err(query_failed("lock the sheets of a legal entity"))
}

async fn share(tx: &mut TenantTx, entities: &BTreeSet<Uuid>) -> Result<(), AppError> {
    // Always in the same order, so two callers never wait for each other.
    for entity in entities {
        lock_entity(tx, *entity, false).await?;
    }
    Ok(())
}

/// [`share`] for every legal entity of the company.
pub(super) async fn share_company(tx: &mut TenantTx) -> Result<(), AppError> {
    let names = tenancy::legal_entities::names(tx).await?;
    share(tx, &names.into_iter().map(|(id, _, _)| id).collect()).await
}

// --- stored days ----------------------------------------------------------------------------------

/// The columns [`to_value`] reads from `time_sheet_days`.
macro_rules! value_columns {
    () => {
        "status, leave_type_code, check_in_at, check_out_at, missing_punch, absence_excused, minutes_waived, \
         late_minutes, early_leave_minutes, short_minutes, overtime_accepted_minutes, overtime_refused_minutes, \
         excused_minutes, overtime_requested_minutes, missing_punch_not_worked, deduction_exempt"
    };
}
pub(super) use value_columns;

pub(super) fn to_value(row: &sqlx::postgres::PgRow) -> Result<SheetDayValue, AppError> {
    let read = || query_failed("decode confirmed day");
    let minutes = |column: &str| -> Result<i64, AppError> {
        row.try_get::<i32, _>(column).map(i64::from).map_err(read())
    };
    let status: String = row.try_get("status").map_err(read())?;
    let check_in: Option<DateTime<Utc>> = row.try_get("check_in_at").map_err(read())?;
    let check_out: Option<DateTime<Utc>> = row.try_get("check_out_at").map_err(read())?;
    let requested: Option<i32> = row.try_get("overtime_requested_minutes").map_err(read())?;
    Ok(SheetDayValue {
        status: serde_json::from_value(serde_json::Value::String(status))
            .map_err(|_| AppError::internal())?,
        leave_type_code: row.try_get("leave_type_code").map_err(read())?,
        check_in: check_in.map(Timestamp::from_datetime),
        check_out: check_out.map(Timestamp::from_datetime),
        missing_punch: row.try_get("missing_punch").map_err(read())?,
        missing_punch_not_worked: row.try_get("missing_punch_not_worked").map_err(read())?,
        deduction_exempt: row.try_get("deduction_exempt").map_err(read())?,
        absence_excused: row.try_get("absence_excused").map_err(read())?,
        minutes_waived: row.try_get("minutes_waived").map_err(read())?,
        late_minutes: minutes("late_minutes")?,
        early_leave_minutes: minutes("early_leave_minutes")?,
        short_minutes: minutes("short_minutes")?,
        overtime_accepted_minutes: minutes("overtime_accepted_minutes")?,
        overtime_refused_minutes: minutes("overtime_refused_minutes")?,
        overtime_waiting_minutes: 0,
        excused_minutes: minutes("excused_minutes")?,
        overtime_requested_minutes: requested.map(i64::from),
    })
}

/// The stored days of one person in a version.
pub(super) async fn confirmed_days(
    tx: &mut TenantTx,
    version: Uuid,
    employee: Uuid,
) -> Result<HashMap<NaiveDate, SheetDayValue>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT work_date, ",
        value_columns!(),
        " FROM time_sheet_days WHERE tenant_id = $1 AND version_id = $2 AND employee_id = $3"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(version)
    .bind(employee)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the confirmed days of a person"))?;
    rows.iter()
        .map(|row| {
            let date: NaiveDate = row
                .try_get("work_date")
                .map_err(query_failed("decode confirmed day"))?;
            Ok((date, to_value(row)?))
        })
        .collect()
}

/// The people a version holds: those with confirmed days and those left out of it.
pub(super) async fn people_on(tx: &mut TenantTx, version: Uuid) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "SELECT employee_id FROM time_sheet_days WHERE tenant_id = $1 AND version_id = $2 \
         UNION SELECT e.employee_id FROM time_sheet_exclusions e \
         JOIN time_sheet_versions v ON v.tenant_id = e.tenant_id AND v.sheet_id = e.sheet_id \
         WHERE v.tenant_id = $1 AND v.id = $2 AND e.ended_at IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(version)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the people of a confirmed sheet"))
}

/// The confirmed sheets of `entities` whose month is in `from..=to`, locked against other writers. A day can stand on a sheet of the
/// month after its own (T-0288 S2): the caller asks until [`sheets_until`].
async fn lock_confirmed(
    tx: &mut TenantTx,
    entities: &BTreeSet<Uuid>,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<Stored>, AppError> {
    let entities: Vec<Uuid> = entities.iter().copied().collect();
    let rows = sqlx::query(concat!(
        "SELECT ",
        stored_columns!(),
        " FROM time_sheets s \
         JOIN time_sheet_versions v ON v.tenant_id = s.tenant_id AND v.id = s.current_version_id \
         WHERE s.tenant_id = $1 AND s.legal_entity_id = ANY($2) \
           AND s.month BETWEEN date_trunc('month', $3::date)::date AND $4 \
         ORDER BY s.legal_entity_id, s.month, s.pay_group_id NULLS FIRST FOR NO KEY UPDATE OF s"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(entities)
    .bind(from)
    .bind(to)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read confirmed sheets"))?;
    rows.iter().map(to_stored).collect()
}

// --- judging --------------------------------------------------------------------------------------

/// What is stored about one closed day.
#[derive(Default)]
struct Known {
    confirmed: Option<SheetDayValue>,
    /// The last value that was settled (added to a salary, or outside it).
    settled: Option<SheetDayValue>,
    /// What HR left as it is after that.
    ignored: Option<SheetDayValue>,
    pending: Option<(Uuid, SheetDayValue)>,
    /// His run was sent before the sheet was confirmed, and the day it paid is not the one HR found (T-0288 S2d): what it paid, None = in
    /// full. Without this the two pay the same.
    paid_before: Option<Option<SheetDayValue>>,
    /// Nothing of the day is stored, but his run is locked: the leave taken for the day, None = the day was paid in full (T-0293).
    at_lock: Option<Option<SheetDayValue>>,
    /// What its last difference before the settled one is measured against, and when that was opened.
    opened: Option<(Option<SheetDayValue>, DateTime<Utc>)>,
}

impl Known {
    /// What was paid for the day; none when attendance had no effect on it.
    fn paid(&self) -> Option<&SheetDayValue> {
        let in_month = match self.paid_before.as_ref().or(self.at_lock.as_ref()) {
            Some(paid) => paid.as_ref(),
            None => self.confirmed.as_ref(),
        };
        self.settled.as_ref().or(in_month)
    }

    /// His run paid the day in full before HR confirmed it.
    fn paid_in_full(&self) -> bool {
        self.settled.is_none() && self.paid_before == Some(None)
    }

    /// His run counted no leave on the day: a leave on it now is not taken yet.
    fn leave_not_taken(&self) -> bool {
        self.paid_in_full() || (self.settled.is_none() && self.at_lock == Some(None))
    }

    /// The sheet says nothing of what was paid for the day.
    fn unknown(&self) -> bool {
        self.confirmed.is_none() && self.settled.is_none() && self.paid_before.is_none()
    }

    /// The day whose answers still hold.
    fn answered(&self) -> Option<&SheetDayValue> {
        self.settled.as_ref().or(self.confirmed.as_ref())
    }
}

type Day = (Uuid, NaiveDate);

async fn known_days(
    tx: &mut TenantTx,
    version: Uuid,
    employees: &[Uuid],
    (from, to): (NaiveDate, NaiveDate),
) -> Result<HashMap<Day, Known>, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let mut known: HashMap<Day, Known> = HashMap::new();
    let rows = sqlx::query(concat!(
        "SELECT employee_id, work_date, ",
        value_columns!(),
        " FROM time_sheet_days \
         WHERE tenant_id = $1 AND version_id = $2 AND employee_id = ANY($3) AND work_date BETWEEN $4 AND $5"
    ))
    .bind(tenant)
    .bind(version)
    .bind(employees)
    .bind(from)
    .bind(to)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read confirmed days"))?;
    let read = || query_failed("decode confirmed day");
    for row in &rows {
        let day: Day = (
            row.try_get("employee_id").map_err(read())?,
            row.try_get("work_date").map_err(read())?,
        );
        let entry = known.entry(day).or_default();
        entry.confirmed = Some(to_value(row)?);
    }
    type Line = (
        Uuid,
        Uuid,
        NaiveDate,
        String,
        serde_json::Value,
        bool,
        Option<serde_json::Value>,
        DateTime<Utc>,
    );
    let rows: Vec<Line> = sqlx::query_as(
        "SELECT d.id, d.employee_id, d.work_date, d.status, d.day_after, \
                d.cause = 'PAID_BEFORE' AND NOT EXISTS (SELECT 1 FROM time_sheet_differences later WHERE later.tenant_id = d.tenant_id \
                  AND later.version_id = d.version_id AND later.employee_id = d.employee_id AND later.work_date = d.work_date \
                  AND later.cause = 'PAID_BEFORE' AND later.created_at > d.created_at), d.day_before, d.created_at \
         FROM time_sheet_differences d \
         WHERE d.tenant_id = $1 AND d.version_id = $2 AND d.employee_id = ANY($3) AND d.work_date BETWEEN $4 AND $5 \
           AND (d.status <> 'VOID' OR d.cause = 'PAID_BEFORE') ORDER BY d.decided_at NULLS LAST, d.created_at, d.id",
    )
    .bind(tenant)
    .bind(version)
    .bind(employees)
    .bind(from)
    .bind(to)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read differences"))?;
    // `opening`: what the run paid, as it was measured last (q1106-9).
    for (id, employee, date, status, after, opening, before, created) in rows {
        let after: SheetDayValue =
            serde_json::from_value(after).map_err(|_| AppError::internal())?;
        let entry = known.entry((employee, date)).or_default();
        let before: Option<SheetDayValue> = before
            .map(serde_json::from_value)
            .transpose()
            .map_err(|_| AppError::internal())?;
        if status != "VOID" && entry.settled.is_none() {
            entry.opened = Some((before.clone(), created));
        }
        if opening && entry.paid_before.is_none() {
            entry.paid_before = Some(before);
        }
        match status.as_str() {
            "VOID" => {}
            "PENDING" => entry.pending = Some((id, after)),
            "IGNORED" => entry.ignored = Some(after),
            _ => {
                entry.settled = Some(after);
                entry.ignored = None;
            }
        }
    }
    Ok(known)
}

/// What to do with the difference of one day.
#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    Nothing,
    /// The day pays what was paid (or what HR left): the waiting difference ends.
    Void(Uuid),
    Open(Box<SheetDayValue>),
    Change(Uuid, Box<SheetDayValue>),
}

/// The day as it is `now` against what is stored about it. `whole` = everything about the day may
/// have changed; otherwise only the short minutes of its week.
fn verdict(now: &SheetDay, version: &Version, known: &Known, whole: bool) -> Verdict {
    let before = known.paid();
    let pending = known.pending.as_ref();
    // HR left the whole sheet out: nothing that changes on it reaches pay (T-0288 S2c).
    if version.left_out {
        return pending.map_or(Verdict::Nothing, |(id, _)| Verdict::Void(*id));
    }
    let answered = known.answered();
    let after = match pending.map(|(_, value)| value).or(answered) {
        Some(stored) if !whole => with_short(stored, now.short_minutes),
        _ => now.value_after(&version.policy, answered),
    };
    let effect = after.effect(&version.policy);
    // With nothing stored the day was paid in full. Payroll deducts a leave from the leave module, so
    // a leave alone is no difference there.
    let paid = before.map_or_else(
        || Effect {
            leave: effect.leave.clone().filter(|_| !known.leave_not_taken()),
            ..Effect::default()
        },
        |b| b.effect(&version.policy),
    );
    let left = known
        .ignored
        .as_ref()
        .is_some_and(|value| value.effect(&version.policy) == effect);
    // A month confirmed without effect has no absence, also not later.
    let no_absence = version.without_effect && effect.absent;
    if effect == paid || left || no_absence {
        return pending.map_or(Verdict::Nothing, |(id, _)| Verdict::Void(*id));
    }
    match pending {
        None => Verdict::Open(Box::new(after)),
        Some((_, value)) if *value == after => Verdict::Nothing,
        Some((id, _)) => Verdict::Change(*id, Box::new(after)),
    }
}

/// The days of `computed` with a leave and nothing stored whose run is locked: what was taken for each, by that run or a correction of its
/// payslip, so that a leave neither knew is found (T-0293). A day that has a difference keeps what the difference is measured against, also
/// when its run was opened again. A run that was never locked takes the leave of today. The caller holds the locks of the sheet.
async fn late_leave(
    (calendar, locks): SheetPorts<'_>,
    tx: &mut TenantTx,
    (of, month): (SheetOf, NaiveDate),
    computed: &HashMap<Uuid, Vec<SheetDay>>,
    known: &mut HashMap<Day, Known>,
) -> Result<(), AppError> {
    let mut days: BTreeMap<Uuid, Vec<&SheetDay>> = BTreeMap::new();
    for (employee, his) in computed {
        for day in his {
            let stored = known.get(&(*employee, day.date));
            if day.status == DayStatus::OnLeave && stored.is_none_or(Known::unknown) {
                days.entry(*employee).or_default().push(day);
            }
        }
    }
    if days.is_empty() {
        return Ok(());
    }
    let people: Vec<Uuid> = days.keys().copied().collect();
    let taken = locks.leave_taken(tx, of, month, &people, true).await?;
    for (employee, days) in days {
        let Some(taken) = taken.get(&employee) else {
            continue;
        };
        for day in days {
            let opened = known
                .get(&(employee, day.date))
                .and_then(|known| known.opened.clone());
            let code = day.leave_type_code.as_deref();
            let at = match &opened {
                Some((None, created)) if !taken.reopened => taken.before(*created, code),
                Some(_) => None,
                None => taken.last(code),
            };
            let was = match (opened, at) {
                (_, Some(at)) => {
                    let on = (day.date, day.date);
                    let leaves = calendar.leave_in_force(tx, &[employee], on, at).await?;
                    day.value().leave_alone(day.date, &leaves)
                }
                (Some((before, _)), None) => before,
                // Opened again and not locked since: it takes the leave of today.
                (None, None) => day.leave_type_code.as_deref().map(SheetDayValue::on_leave),
            };
            // A leave that is paid in full takes nothing, so nobody has to decide it.
            let costs = match (&was, day.leave_type_code.as_deref()) {
                (None, Some(code)) => {
                    calendar
                        .lost_share(tx, employee, day.date, code, None)
                        .await?
                }
                _ => 1,
            };
            if costs > 0 {
                known.entry((employee, day.date)).or_default().at_lock = Some(was);
            }
        }
    }
    Ok(())
}

/// Days to judge again on one confirmed sheet.
pub(super) struct Judged<'a> {
    /// The sheet and who stands on it: only their days on it are judged.
    pub sheet: (Uuid, NaiveDate),
    /// The pay group whose sheet it is.
    pub group: Option<Uuid>,
    pub places: &'a Places,
    pub people: &'a [EmployeeFacts],
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub cause: SheetDifferenceCause,
}

fn wire(value: &SheetDayValue) -> Result<serde_json::Value, AppError> {
    serde_json::to_value(value).map_err(|_| AppError::internal())
}

/// Computes `judged` again and keeps the differences of `version` up to date. The caller holds the
/// locks. Returns the number of differences it opened or changed.
async fn judge(
    ports: SheetPorts<'_>,
    tx: &mut TenantTx,
    version: &Version,
    judged: &Judged<'_>,
    whole: &(dyn Fn(Uuid, NaiveDate) -> bool + Sync),
) -> Result<u64, AppError> {
    let (from, to) = (judged.from, judged.to);
    if to < from || judged.people.is_empty() {
        return Ok(0);
    }
    // Confirmed days only, all of them over: no clock.
    let mut computed: HashMap<Uuid, Vec<SheetDay>> =
        compute_days(ports.0, tx, judged.people, (from, to), None)
            .await?
            .into_iter()
            .map(|(employee, days)| (employee, days.iter().map(SheetDay::from).collect()))
            .collect();
    let histories = entity_histories(tx, judged.people).await?;
    let ids: Vec<Uuid> = judged.people.iter().map(|p| p.id).collect();
    for (employee, days) in &mut computed {
        let history = histories.get(employee);
        days.retain(|day| {
            history.is_some_and(|history| {
                judged
                    .places
                    .here(judged.sheet, *employee, history, day.date)
            })
        });
    }
    let mut known = known_days(tx, version.id, &ids, (from, to)).await?;
    if !version.left_out {
        let of = SheetOf {
            entity: judged.sheet.0,
            group: judged.group,
        };
        late_leave(ports, tx, (of, judged.sheet.1), &computed, &mut known).await?;
    }
    let unknown = Known::default();
    // As the month was confirmed, his pay group included (T-0280).
    let switches = switches::kept(tx, version.id).await?.unwrap_or_default();
    let mut waiting = 0;
    for employee in ids {
        let own = switches.get(&employee).copied().unwrap_or_default();
        let version = &Version {
            policy: own.over(version.policy),
            ..*version
        };
        for day in computed.get(&employee).into_iter().flatten() {
            let key = (employee, day.date);
            let stored = known.get(&key).unwrap_or(&unknown);
            let verdict = verdict(day, version, stored, whole(employee, day.date));
            if matches!(verdict, Verdict::Open(_) | Verdict::Change(..)) {
                waiting += 1;
            }
            store(tx, version, key, stored, verdict, judged.cause).await?;
        }
    }
    Ok(waiting)
}

async fn store(
    tx: &mut TenantTx,
    version: &Version,
    (employee, date): Day,
    known: &Known,
    verdict: Verdict,
    cause: SheetDifferenceCause,
) -> Result<(), AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let query = match verdict {
        Verdict::Nothing => return Ok(()),
        Verdict::Void(id) => sqlx::query(
            "UPDATE time_sheet_differences SET status = 'VOID', decided_at = now() \
             WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tenant)
        .bind(id),
        Verdict::Open(after) => {
            // The day before says only "in full": who reads the difference knows by the cause that a leave on it counts.
            let cause = if known.paid_in_full() {
                SheetDifferenceCause::PaidBefore
            } else {
                cause
            };
            return insert(tx, version.id, (employee, date), (known.paid(), &after), cause)
                .await
                .map(|_| ());
        }
        // A day nobody judged before stays one, whatever changed in it since.
        Verdict::Change(id, after) => sqlx::query(
            "UPDATE time_sheet_differences SET day_after = $3, \
             cause = CASE WHEN cause IN ('AFTER_CLOSE', 'EXCLUSION', 'PAID_BEFORE') THEN cause ELSE $4 END \
             WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tenant)
        .bind(id)
        .bind(wire(&after)?)
        .bind(cause.db_value()),
    };
    query
        .execute(&mut **tx)
        .await
        .map(|_| ())
        .map_err(query_failed("store attendance difference"))
}

async fn insert(
    tx: &mut TenantTx,
    version: Uuid,
    (employee, date): Day,
    (before, after): (Option<&SheetDayValue>, &SheetDayValue),
    cause: SheetDifferenceCause,
) -> Result<Uuid, AppError> {
    sqlx::query_scalar(
        "INSERT INTO time_sheet_differences (tenant_id, version_id, employee_id, work_date, cause, \
         day_before, day_after) VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(version)
    .bind(employee)
    .bind(date)
    .bind(cause.db_value())
    .bind(before.map(wire).transpose()?)
    .bind(wire(after)?)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("store attendance difference"))
}

/// The waiting differences of `employees` against `version`, by day: the row and the day as it is.
pub(super) async fn waiting_days(
    tx: &mut TenantTx,
    version: Uuid,
    employees: &[Uuid],
) -> Result<HashMap<Day, (Uuid, SheetDayValue)>, AppError> {
    let rows: Vec<(Uuid, Uuid, NaiveDate, serde_json::Value)> = sqlx::query_as(
        "SELECT id, employee_id, work_date, day_after FROM time_sheet_differences \
         WHERE tenant_id = $1 AND version_id = $2 AND employee_id = ANY($3) AND status = 'PENDING'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(version)
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the waiting differences of a sheet"))?;
    rows.into_iter()
        .map(|(id, employee, date, after)| {
            let after = serde_json::from_value(after).map_err(|_| AppError::internal())?;
            Ok(((employee, date), (id, after)))
        })
        .collect()
}

/// Ends the waiting difference `id`.
pub(super) async fn end(tx: &mut TenantTx, id: Uuid) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE time_sheet_differences SET status = 'VOID', decided_at = now() \
         WHERE tenant_id = $1 AND id = $2 AND status = 'PENDING'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .execute(&mut **tx)
    .await
    .map(|_| ())
    .map_err(query_failed("end an attendance difference"))
}

/// A difference of a day whose run was sent without the sheet: what it paid (None = in full) and what the day is. `same`: the two pay the
/// same, so nothing waits; the row only keeps what was paid, because the confirmed day says something else.
pub(super) async fn paid_before(
    tx: &mut TenantTx,
    version: Uuid,
    of: Day,
    days: (Option<&SheetDayValue>, &SheetDayValue),
    same: bool,
) -> Result<(), AppError> {
    let id = insert(tx, version, of, days, SheetDifferenceCause::PaidBefore).await?;
    if same {
        end(tx, id).await?;
    }
    Ok(())
}

/// The run of `people` is locked with the leave of today, and `version` took force between its sending and now: what it paid of each day is
/// measured again (q1106-9). A day HR ignored keeps that answer and only gets the measured row (q1106-13); one that was settled is paid as it
/// was settled. The caller holds the lock of the legal entity.
pub(super) async fn paid_at_lock(
    calendar: &dyn AbsenceCalendar,
    tx: &mut TenantTx,
    version: &Version,
    people: &[Uuid],
) -> Result<(), AppError> {
    let days: (Option<NaiveDate>, Option<NaiveDate>) = sqlx::query_as(
        "SELECT min(work_date), max(work_date) FROM time_sheet_days \
         WHERE tenant_id = $1 AND version_id = $2 AND employee_id = ANY($3)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(version.id)
    .bind(people)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read the days of a sheet whose run is locked"))?;
    let (Some(first), Some(last)) = days else {
        return Ok(());
    };
    let counted = calendar.approved_leave(tx, people, first, last).await?;
    let stated = switches::kept(tx, version.id).await?.unwrap_or_default();
    let mut known: Vec<(Day, Known)> = known_days(tx, version.id, people, (first, last))
        .await?
        .into_iter()
        .collect();
    known.sort_by_key(|(day, _)| *day);
    for ((employee, date), known) in known {
        let Some(confirmed) = known.confirmed.as_ref() else {
            continue;
        };
        if known.settled.is_some() {
            continue;
        }
        let waits = known.pending.as_ref().map(|(_, day)| day);
        let day = match (waits.or(known.ignored.as_ref()), &known.paid_before) {
            (Some(day), _) => day,
            (None, None) => confirmed,
            // Nothing waits: the day is what was paid.
            (None, Some(Some(day))) => day,
            (None, Some(None)) => continue,
        };
        let policy = stated
            .get(&employee)
            .copied()
            .unwrap_or_default()
            .over(version.policy);
        let his: Vec<LeaveSpan> = counted
            .iter()
            .filter(|leave| leave.employee_id == employee)
            .cloned()
            .collect();
        let paid = day.leave_alone(date, &his);
        let effect =
            |day: Option<&SheetDayValue>| day.map(|day| day.effect(&policy)).unwrap_or_default();
        if effect(paid.as_ref()) == effect(known.paid()) {
            continue;
        }
        // HR left the day as it is: the row keeps what was paid and waits for nobody.
        let left = known.pending.is_none() && known.ignored.is_some();
        let same = left || effect(paid.as_ref()) == effect(Some(day));
        if let Some((id, _)) = &known.pending {
            end(tx, *id).await?;
        }
        paid_before(tx, version.id, (employee, date), (paid.as_ref(), day), same).await?;
    }
    Ok(())
}

/// [`judge`] for days that nobody judged yet: all of each day counts.
pub(super) async fn judge_whole(
    ports: SheetPorts<'_>,
    tx: &mut TenantTx,
    version: &Version,
    judged: &Judged<'_>,
) -> Result<u64, AppError> {
    judge(ports, tx, version, judged, &|_, _| true).await
}

// --- facts ----------------------------------------------------------------------------------------

/// The days a new fact is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FactDays {
    pub employee_id: Uuid,
    pub from: NaiveDate,
    pub to: NaiveDate,
}

impl FactDays {
    /// A punch belongs to the day of its shift, which may begin the day before or after. `day` is
    /// the punch's local date for the employee (his work location's zone, else Saudi time:
    /// `crate::zones::LocationZones::local_date`).
    pub fn of_punch(employee_id: Uuid, day: NaiveDate) -> Self {
        FactDays {
            employee_id,
            from: day - Duration::days(1),
            to: day + Duration::days(1),
        }
    }
}

/// Called by whoever writes a fact, AFTER the write and in the same transaction: the confirmed days
/// it changes become differences. It waits for a running confirmation, so the fact is either in the
/// new version or a difference. Nothing happens on an open sheet.
pub async fn fact_changed(
    ports: SheetPorts<'_>,
    tx: &mut TenantTx,
    facts: &[FactDays],
    cause: SheetDifferenceCause,
) -> Result<(), AppError> {
    let mut days: HashMap<Uuid, Vec<(NaiveDate, NaiveDate)>> = HashMap::new();
    for fact in facts.iter().filter(|fact| fact.from <= fact.to) {
        days.entry(fact.employee_id)
            .or_default()
            .push((fact.from, fact.to));
    }
    let (Some(first), Some(last)) = (
        days.values().flatten().map(|(from, _)| *from).min(),
        days.values().flatten().map(|(_, to)| *to).max(),
    ) else {
        return Ok(());
    };
    // A week is judged on the sheet of the day it ends on.
    let (first, last) = (week_start(first), week_start(last) + Duration::days(6));
    let ids: Vec<Uuid> = days.keys().copied().collect();
    // Their dates of service do not change until the fact is written.
    let people = people::directory::hold_facts_of(tx, &ids).await?;
    let histories = entity_histories(tx, &people).await?;
    let entities: BTreeSet<Uuid> = histories
        .values()
        .flat_map(|history| history.between(first, sheets_until(last)))
        .collect();
    share(tx, &entities).await?;
    let sheets = lock_confirmed(tx, &entities, first, sheets_until(last)).await?;
    if sheets.is_empty() {
        return Ok(());
    }
    for sheet in &sheets {
        let Some(version) = sheet.version else {
            continue;
        };
        let places = Places::kept(tx, sheet, &version).await?;
        let on = (sheet.entity, sheet.month);
        let mine: Vec<EmployeeFacts> = people
            .iter()
            .filter(|person| {
                histories
                    .get(&person.id)
                    .is_some_and(|history| places.any(on, person.id, history, (first, last)))
            })
            .cloned()
            .collect();
        let spans: Vec<(NaiveDate, NaiveDate)> = mine
            .iter()
            .filter_map(|person| days.get(&person.id))
            .flatten()
            .copied()
            .collect();
        let (Some(from), Some(to)) = (
            spans.iter().map(|(from, _)| *from).min(),
            spans.iter().map(|(_, to)| *to).max(),
        ) else {
            continue;
        };
        let judged = Judged {
            sheet: on,
            group: sheet.group,
            places: &places,
            people: &mine,
            from: week_start(from).max(version.counted_from.unwrap_or(sheet.month)),
            to: (week_start(to) + Duration::days(6)).min(sheet.judged_through(&version)),
            cause,
        };
        judge(ports, tx, &version, &judged, &|employee, date| {
            days.get(&employee)
                .is_some_and(|spans| spans.iter().any(|(from, to)| *from <= date && date <= *to))
        })
        .await?;
    }
    Ok(())
}

/// A public holiday was added, changed or removed on the days `from..=to` (T-0254 S4: a range): everybody
/// who works or has a confirmed day on one of them. Whose holiday it is (the whole company or chosen
/// places) does not matter here: a day whose facts did not change makes no difference.
pub async fn holiday_changed(
    ports: SheetPorts<'_>,
    tx: &mut TenantTx,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<(), AppError> {
    let employed = people::directory::employees_employed_between(tx, from, to).await?;
    let mut ids: BTreeSet<Uuid> = employed.iter().map(|p| p.id).collect();
    let confirmed: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT d.employee_id FROM time_sheets s \
         JOIN time_sheet_days d ON d.tenant_id = s.tenant_id AND d.version_id = s.current_version_id \
         WHERE s.tenant_id = $1 AND d.work_date BETWEEN $2 AND $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(from)
    .bind(to)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read who has a confirmed day"))?;
    ids.extend(confirmed);
    let facts: Vec<FactDays> = ids
        .into_iter()
        .map(|employee_id| FactDays {
            employee_id,
            from,
            to,
        })
        .collect();
    fact_changed(ports, tx, &facts, SheetDifferenceCause::Holiday).await
}

// --- days after the closing day -------------------------------------------------------------------

/// The confirmed sheets of `entity` whose month ended before `today` and whose later days nobody
/// judged, oldest first. Only months before `before` when given.
pub(super) async fn sheets_with_later_days(
    tx: &mut TenantTx,
    entity: Uuid,
    before: Option<NaiveDate>,
    today: NaiveDate,
) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "SELECT s.id FROM time_sheets s \
         JOIN time_sheet_versions v ON v.tenant_id = s.tenant_id AND v.id = s.current_version_id \
         WHERE s.tenant_id = $1 AND s.legal_entity_id = $2 \
           AND ($3::date IS NULL OR s.month < $3) AND (s.month + interval '1 month')::date <= $4 \
           AND s.later_days_version_id IS DISTINCT FROM s.current_version_id \
           AND s.pay_group_id IS NULL AND v.closed_through < (s.month + interval '1 month')::date - 1 \
         ORDER BY s.month",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(entity)
    .bind(before)
    .bind(today)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read sheets with later days"))
}

/// Judges the days after the closing day of a confirmed sheet, and the week that ends in them, once:
/// they become differences and the version is marked. Call it only when the month is over, with the
/// legal entity locked alone. A second call does nothing.
pub(super) async fn judge_later_days(
    ports: SheetPorts<'_>,
    tx: &mut TenantTx,
    sheet: Uuid,
) -> Result<u64, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let row = sqlx::query(concat!(
        "SELECT ",
        stored_columns!(),
        " FROM time_sheets s \
         JOIN time_sheet_versions v ON v.tenant_id = s.tenant_id AND v.id = s.current_version_id \
         WHERE s.tenant_id = $1 AND s.id = $2 FOR NO KEY UPDATE OF s"
    ))
    .bind(tenant)
    .bind(sheet)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("lock sheet with later days"))?;
    let Some((stored, version)) = row
        .as_ref()
        .map(to_stored)
        .transpose()?
        .and_then(|s| Some((s, s.version?)))
    else {
        return Ok(0);
    };
    let end = last_day(stored.month);
    if stored.group.is_some() || stored.later_days_judged || version.closed_through >= end {
        return Ok(0);
    }
    let from = week_start(version.closed_through).max(stored.month);
    // Everybody employed here in those days, and whoever the sheet holds.
    let places = Places::kept(tx, &stored, &version).await?;
    let on = (stored.entity, stored.month);
    let mut people = members_of(tx, (on, &places), (from, end)).await?;
    let employed: HashSet<Uuid> = people.iter().map(|p| p.id).collect();
    let mut missing = people_on(tx, version.id).await?;
    missing.retain(|employee| !employed.contains(employee));
    people.extend(people::directory::employee_facts_of(tx, &missing).await?);
    let judged = Judged {
        sheet: on,
        group: stored.group,
        places: &places,
        people: &people,
        from,
        to: end,
        cause: SheetDifferenceCause::AfterClose,
    };
    let waiting = judge(ports, tx, &version, &judged, &|_, date| {
        date > version.closed_through
    })
    .await?;
    sqlx::query(
        "UPDATE time_sheets SET later_days_version_id = current_version_id WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(stored.id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("mark later days"))?;
    Ok(waiting)
}

// --- schedule changes -----------------------------------------------------------------------------

/// Whose schedule a change reaches.
#[derive(Clone, Copy)]
pub(crate) enum Affected<'a> {
    Employees(&'a [EmployeeFacts]),
    Company,
}

/// 409 `SHEET_CONFIRMED` when the rule of a confirmed day would change (spec ux/15 §7.2): past days
/// are never judged again by a new rule. `to` = the last changed day, `None` = open.
pub(crate) async fn refuse_confirmed_days(
    tx: &mut TenantTx,
    affected: Affected<'_>,
    from: NaiveDate,
    to: Option<NaiveDate>,
) -> Result<(), AppError> {
    if to.is_some_and(|to| to < from) {
        return Ok(());
    }
    let histories = match affected {
        Affected::Company => {
            share_company(tx).await?;
            None
        }
        Affected::Employees(people) => {
            let histories = entity_histories(tx, people).await?;
            let last = to.unwrap_or(NaiveDate::MAX);
            let entities = histories
                .values()
                .flat_map(|history| history.between(from, sheets_until(last)))
                .collect();
            share(tx, &entities).await?;
            Some(histories)
        }
    };
    let rows = sqlx::query(concat!(
        "SELECT ",
        stored_columns!(),
        " FROM time_sheets s \
         JOIN time_sheet_versions v ON v.tenant_id = s.tenant_id AND v.id = s.current_version_id \
         WHERE s.tenant_id = $1 AND s.month >= date_trunc('month', $2::date)::date \
           AND ($3::date IS NULL OR s.month <= ($3 + interval '1 month')::date)"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(from)
    .bind(to)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("check confirmed days"))?;
    for row in &rows {
        let sheet = to_stored(row)?;
        let Some(version) = sheet.version else {
            continue;
        };
        let closed = sheet.judged_through(&version);
        let last = to.map_or(closed, |to| to.min(closed));
        let first = from.max(version.counted_from.unwrap_or(sheet.month));
        let confirmed = first <= last
            && match histories.as_ref() {
                None => true,
                Some(histories) => {
                    let places = Places::kept(tx, &sheet, &version).await?;
                    let on = (sheet.entity, sheet.month);
                    histories.iter().any(|(employee, history)| {
                        places.any(on, *employee, history, (first, last))
                    })
                }
            };
        if confirmed {
            return Err(refusal(
                ErrorCode::Conflict,
                "from",
                "SHEET_CONFIRMED",
                "The attendance sheet of a changed day is confirmed. Reopen it to change the schedule.",
            ));
        }
    }
    Ok(())
}

/// Some sheet of the company is confirmed (after waiting for a running confirmation).
pub(crate) async fn any_confirmed(tx: &mut TenantTx) -> Result<bool, AppError> {
    share_company(tx).await?;
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM time_sheets WHERE tenant_id = $1 AND current_version_id IS NOT NULL)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check confirmed sheets"))
}

#[cfg(test)]
mod tests {
    use tenancy::settings::{
        SheetAttendanceSource, SheetDeductionRule, SheetDifferenceRecovery,
        SheetOpenExceptionsRule, SheetPolicy,
    };

    use super::*;

    fn date(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 11, day).unwrap()
    }

    fn version(without_effect: bool) -> Version {
        let rule = SheetDeductionRule::MinuteRate;
        Version {
            id: Uuid::from_u128(1),
            by: Uuid::from_u128(2),
            at: DateTime::UNIX_EPOCH,
            closed_through: date(30),
            counted_from: None,
            without_effect,
            left_out: false,
            policy: SheetPolicy {
                attendance_source: SheetAttendanceSource::ConfirmedSheet,
                late_deduction: rule,
                late_allowance_minutes: 0,
                late_rounding_minutes: 0,
                early_leave_deduction: rule,
                short_hours_deduction: rule,
                missing_punch_deduction: SheetDeductionRule::Unset,
                open_exceptions: SheetOpenExceptionsRule::Warn,
                close_day: None,
                difference_recovery: SheetDifferenceRecovery::OneByOne,
            },
        }
    }

    fn day(status: DayStatus, late: i64, short: i64) -> SheetDay {
        SheetDay {
            date: date(8),
            status,
            shift_id: None,
            leave_type_code: None,
            check_in: None,
            check_out: None,
            missing_punch: false,
            no_pattern: false,
            worked_minutes: 0,
            planned_minutes: 0,
            late_minutes: late,
            exact_late_minutes: late,
            early_leave_minutes: 0,
            short_minutes: short,
            overtime_minutes: 0,
            overtime_accepted_by_pattern: false,
            over_cap_minutes: 0,
            excused_minutes: 0,
            overtime_requested_minutes: None,
            deduction_exempt: false,
            punch_exempt: false,
            absence_excused: false,
            excuse_taken_back: false,
        }
    }

    fn known(confirmed: &SheetDay) -> Known {
        Known {
            confirmed: Some(confirmed.value()),
            ..Known::default()
        }
    }

    #[test]
    fn a_day_is_measured_against_the_last_settled_value() {
        let v = version(false);
        let absent = day(DayStatus::Absent, 0, 0);
        let present = day(DayStatus::Present, 0, 0);
        let late = day(DayStatus::Present, 30, 0);
        let mut stored = known(&absent);
        assert_eq!(verdict(&absent, &v, &stored, true), Verdict::Nothing);
        assert_eq!(
            verdict(&present, &v, &stored, true),
            Verdict::Open(Box::new(present.value()))
        );
        let id = Uuid::from_u128(9);
        stored.pending = Some((id, present.value()));
        assert_eq!(verdict(&present, &v, &stored, true), Verdict::Nothing);
        assert_eq!(
            verdict(&late, &v, &stored, true),
            Verdict::Change(id, Box::new(late.value()))
        );
        // Back to what was paid: nothing waits any more.
        assert_eq!(verdict(&absent, &v, &stored, true), Verdict::Void(id));
        // Settled as present: the same day is silent, an absence is a new difference.
        stored.pending = None;
        stored.settled = Some(present.value());
        assert_eq!(verdict(&present, &v, &stored, true), Verdict::Nothing);
        assert!(matches!(
            verdict(&absent, &v, &stored, true),
            Verdict::Open(_)
        ));
    }

    #[test]
    fn what_hr_left_as_it_is_does_not_come_back() {
        let v = version(false);
        let mut stored = known(&day(DayStatus::Present, 0, 0));
        let late = day(DayStatus::Present, 30, 0);
        stored.ignored = Some(late.value());
        assert_eq!(verdict(&late, &v, &stored, true), Verdict::Nothing);
        assert!(matches!(
            verdict(&day(DayStatus::Present, 31, 0), &v, &stored, true),
            Verdict::Open(_)
        ));
    }

    #[test]
    fn a_month_without_effect_never_gets_an_absence() {
        let v = version(true);
        let none = Known::default();
        assert_eq!(
            verdict(&day(DayStatus::Absent, 0, 0), &v, &none, true),
            Verdict::Nothing
        );
        assert!(matches!(
            verdict(&day(DayStatus::Present, 30, 0), &v, &none, true),
            Verdict::Open(_)
        ));
        assert_eq!(
            verdict(&day(DayStatus::OnLeave, 0, 0), &version(false), &none, true),
            Verdict::Nothing
        );
        // Left out of an ordinary sheet: the absence was never counted, so it is a difference.
        assert!(matches!(
            verdict(&day(DayStatus::Absent, 0, 0), &version(false), &none, true),
            Verdict::Open(_)
        ));
    }

    #[test]
    fn nothing_of_a_sheet_left_out_reaches_pay_later() {
        let mut v = version(true);
        v.left_out = true;
        let mut stored = known(&day(DayStatus::Present, 0, 0));
        let late = day(DayStatus::Present, 30, 0);
        for now in [&late, &day(DayStatus::Absent, 0, 0)] {
            assert_eq!(verdict(now, &v, &stored, true), Verdict::Nothing);
            assert_eq!(verdict(now, &v, &Known::default(), true), Verdict::Nothing);
        }
        let id = Uuid::from_u128(7);
        stored.pending = Some((id, late.value()));
        assert_eq!(verdict(&late, &v, &stored, true), Verdict::Void(id));
    }

    /// T-0288 S2d: what HR confirmed after his run was sent is not what was paid, but the answers on it hold.
    #[test]
    fn a_day_that_was_paid_before_it_was_confirmed_is_measured_against_the_full_pay() {
        let v = version(false);
        let mut absent = known(&day(DayStatus::Absent, 0, 0));
        absent.paid_before = Some(None);
        let found = verdict(&day(DayStatus::Absent, 0, 0), &v, &absent, true);
        assert!(matches!(found, Verdict::Open(_)), "{found:?}");
        // He was there after all: nothing is left of it.
        let id = Uuid::from_u128(7);
        absent.pending = Some((id, day(DayStatus::Absent, 0, 0).value()));
        let present = day(DayStatus::Present, 0, 0);
        assert_eq!(verdict(&present, &v, &absent, true), Verdict::Void(id));
        // HR excused the day when it confirmed the sheet.
        let mut excused = known(&day(DayStatus::Absent, 0, 0));
        if let Some(day) = excused.confirmed.as_mut() {
            day.absence_excused = true;
        }
        let found = verdict(&day(DayStatus::Absent, 0, 0), &v, &excused, true);
        assert_eq!(found, Verdict::Nothing);
        // A leave his run did not know costs what it costs; one it counted does not count twice, and comes back when it was taken back.
        let mut unpaid = day(DayStatus::OnLeave, 0, 0);
        unpaid.leave_type_code = Some("unpaid".into());
        absent.pending = None;
        assert!(matches!(
            verdict(&unpaid, &v, &absent, true),
            Verdict::Open(_)
        ));
        absent.paid_before = Some(Some(SheetDayValue::on_leave("unpaid")));
        assert_eq!(verdict(&unpaid, &v, &absent, true), Verdict::Nothing);
        assert!(matches!(
            verdict(&present, &v, &absent, true),
            Verdict::Open(_)
        ));
        // Nothing of the day is stored: the leave module took it, as for everybody.
        assert_eq!(
            verdict(&unpaid, &v, &Known::default(), true),
            Verdict::Nothing
        );
    }

    /// T-0293: after the lock only the leave the run knew is taken.
    #[test]
    fn a_leave_the_locked_run_did_not_know_is_a_difference() {
        let v = version(false);
        let mut unpaid = day(DayStatus::OnLeave, 0, 0);
        unpaid.leave_type_code = Some("unpaid".into());
        let id = Uuid::from_u128(7);
        let mut stored = Known {
            at_lock: Some(None),
            ..Known::default()
        };
        let found = verdict(&unpaid, &v, &stored, true);
        assert_eq!(found, Verdict::Open(Box::new(unpaid.value())));
        // It was found absent first: the day is one difference, and the leave takes its place.
        stored.pending = Some((id, day(DayStatus::Absent, 0, 0).value()));
        let found = verdict(&unpaid, &v, &stored, true);
        assert_eq!(found, Verdict::Change(id, Box::new(unpaid.value())));
        // The run knew it.
        stored.at_lock = Some(Some(SheetDayValue::on_leave("unpaid")));
        assert_eq!(verdict(&unpaid, &v, &stored, true), Verdict::Void(id));
        // HR left it, or a salary took it: it does not come back.
        let left = Known {
            ignored: Some(unpaid.value()),
            at_lock: Some(None),
            ..Known::default()
        };
        let settled = Known {
            settled: Some(unpaid.value()),
            ..Known::default()
        };
        for stored in [left, settled] {
            assert_eq!(verdict(&unpaid, &v, &stored, true), Verdict::Nothing);
        }
    }

    #[test]
    fn a_day_of_the_same_week_changes_only_its_short_minutes() {
        let v = version(false);
        let stored = known(&day(DayStatus::Present, 0, 0));
        // The lateness of the neighbour day drifted: not this fact, not a difference.
        assert_eq!(
            verdict(&day(DayStatus::Present, 30, 0), &v, &stored, false),
            Verdict::Nothing
        );
        match verdict(&day(DayStatus::Present, 30, 120), &v, &stored, false) {
            Verdict::Open(after) => {
                assert_eq!((after.late_minutes, after.short_minutes), (0, 120));
            }
            other => panic!("the week is short: {other:?}"),
        }
    }

    /// q415-3: an absence of somebody who was not employed is given back, and a day of service that
    /// was missing counts. A day that pays the same stays silent.
    #[test]
    fn a_day_outside_his_service_has_no_effect() {
        let v = version(false);
        let gone = day(DayStatus::NotEmployed, 0, 0);
        let absent = day(DayStatus::Absent, 0, 0);
        match verdict(&gone, &v, &known(&absent), true) {
            Verdict::Open(after) => assert_eq!(after.status, DayStatus::NotEmployed),
            other => panic!("the absence is given back: {other:?}"),
        }
        let present = known(&day(DayStatus::Present, 0, 0));
        assert_eq!(verdict(&gone, &v, &present, true), Verdict::Nothing);
        assert_eq!(
            verdict(&gone, &v, &Known::default(), true),
            Verdict::Nothing
        );
        assert!(matches!(
            verdict(&absent, &v, &Known::default(), true),
            Verdict::Open(_)
        ));
    }
}
