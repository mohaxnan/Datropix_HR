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
//! Locks: facts and rules share the legal entity's advisory lock, which a confirmation, a reopening
//! and a settlement hold alone. After it, the confirmed sheet row is locked, so two facts of one day
//! are judged one after the other and the second sees the first.
//!
//! Which legal entity? A person may move. So a fact, a rule and a confirmation first hold the rows of
//! their people (shared): a move waits for them, or they wait for it and see the new entity.

use std::collections::{BTreeSet, HashMap, HashSet};

use chrono::{DateTime, Duration, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, ErrorCode, Timestamp};
use people::directory::EmployeeFacts;
use sqlx::Row;
use uuid::Uuid;

use super::days::SheetDay;
use super::value::{Effect, with_short};
use super::{
    SheetDayValue, SheetDifferenceCause, Stored, Version, last_day, refusal, stored_columns,
    to_stored,
};
use crate::compute::{DayStatus, local_date};
use crate::report::{compute_days, week_start};
use crate::{AbsenceCalendar, query_failed};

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

// --- stored days ----------------------------------------------------------------------------------

/// The columns [`to_value`] reads from `time_sheet_days`.
macro_rules! value_columns {
    () => {
        "status, leave_type_code, check_in_at, check_out_at, missing_punch, absence_excused, minutes_waived, \
         late_minutes, early_leave_minutes, short_minutes, overtime_accepted_minutes, overtime_refused_minutes"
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
    Ok(SheetDayValue {
        status: serde_json::from_value(serde_json::Value::String(status))
            .map_err(|_| AppError::internal())?,
        leave_type_code: row.try_get("leave_type_code").map_err(read())?,
        check_in: check_in.map(Timestamp::from_datetime),
        check_out: check_out.map(Timestamp::from_datetime),
        missing_punch: row.try_get("missing_punch").map_err(read())?,
        absence_excused: row.try_get("absence_excused").map_err(read())?,
        minutes_waived: row.try_get("minutes_waived").map_err(read())?,
        late_minutes: minutes("late_minutes")?,
        early_leave_minutes: minutes("early_leave_minutes")?,
        short_minutes: minutes("short_minutes")?,
        overtime_accepted_minutes: minutes("overtime_accepted_minutes")?,
        overtime_refused_minutes: minutes("overtime_refused_minutes")?,
        overtime_waiting_minutes: 0,
    })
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

/// The confirmed sheets of `entities` whose month is in `from..=to`, locked against other writers.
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
         ORDER BY s.legal_entity_id, s.month FOR NO KEY UPDATE OF s"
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

/// Which of `employees` (everybody when `None`) each of the confirmed sheets holds: (sheet, employee).
async fn holders_of(
    tx: &mut TenantTx,
    sheets: &[Stored],
    employees: Option<&[Uuid]>,
) -> Result<HashSet<(Uuid, Uuid)>, AppError> {
    let ids: Vec<Uuid> = sheets.iter().map(|sheet| sheet.id).collect();
    let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT s.id, d.employee_id FROM time_sheets s \
         JOIN time_sheet_days d ON d.tenant_id = s.tenant_id AND d.version_id = s.current_version_id \
         WHERE s.tenant_id = $1 AND s.id = ANY($2) AND ($3::uuid[] IS NULL OR d.employee_id = ANY($3)) \
         UNION SELECT e.sheet_id, e.employee_id FROM time_sheet_exclusions e \
         WHERE e.tenant_id = $1 AND e.sheet_id = ANY($2) AND e.ended_at IS NULL \
           AND ($3::uuid[] IS NULL OR e.employee_id = ANY($3))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&ids)
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read who is on the confirmed sheets"))?;
    Ok(rows.into_iter().collect())
}

/// Whether `sheet` answers for a person among the sheets of its month: the one that holds him, else
/// the one of his legal entity (he joined after the closing day, or the month was confirmed without
/// effect). Never two of them.
fn answers_for(
    sheet: &Stored,
    sheets: &[Stored],
    holders: &HashSet<(Uuid, Uuid)>,
    person: &EmployeeFacts,
) -> bool {
    let holds = |other: &Stored| holders.contains(&(other.id, person.id));
    let mut same_month = sheets.iter().filter(|other| other.month == sheet.month);
    let current = sheet.entity == person.legal_entity_id;
    if holds(sheet) {
        // Held twice (he moved between two confirmations): his legal entity of today answers.
        current || !same_month.any(|other| other.entity == person.legal_entity_id && holds(other))
    } else {
        current && !same_month.any(holds)
    }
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
}

impl Known {
    /// What was paid for the day; none when attendance had no effect on it.
    fn paid(&self) -> Option<&SheetDayValue> {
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
        known.entry(day).or_default().confirmed = Some(to_value(row)?);
    }
    type Line = (Uuid, Uuid, NaiveDate, String, serde_json::Value);
    let rows: Vec<Line> = sqlx::query_as(
        "SELECT id, employee_id, work_date, status, day_after FROM time_sheet_differences \
         WHERE tenant_id = $1 AND version_id = $2 AND employee_id = ANY($3) AND work_date BETWEEN $4 AND $5 \
           AND status <> 'VOID' ORDER BY decided_at NULLS LAST, created_at, id",
    )
    .bind(tenant)
    .bind(version)
    .bind(employees)
    .bind(from)
    .bind(to)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read differences"))?;
    for (id, employee, date, status, after) in rows {
        let after: SheetDayValue =
            serde_json::from_value(after).map_err(|_| AppError::internal())?;
        let entry = known.entry((employee, date)).or_default();
        match status.as_str() {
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
    let after = match pending.map(|(_, value)| value).or(before) {
        Some(stored) if !whole => with_short(stored, now.short_minutes),
        _ => now.value_after(&version.policy, before),
    };
    let effect = after.effect(&version.policy);
    // With nothing stored the day was paid in full. Payroll deducts a leave from the leave module, so
    // a leave alone is no difference there.
    let paid = before.map_or_else(
        || Effect {
            leave: effect.leave.clone(),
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

/// Days to judge again on one confirmed sheet.
pub(super) struct Judged<'a> {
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
    calendar: &dyn AbsenceCalendar,
    tx: &mut TenantTx,
    version: &Version,
    judged: &Judged<'_>,
    whole: &(dyn Fn(Uuid, NaiveDate) -> bool + Sync),
) -> Result<u64, AppError> {
    let (from, to) = (judged.from, judged.to);
    if to < from || judged.people.is_empty() {
        return Ok(0);
    }
    let computed = compute_days(calendar, tx, judged.people, from, to).await?;
    let ids: Vec<Uuid> = judged.people.iter().map(|p| p.id).collect();
    let known = known_days(tx, version.id, &ids, (from, to)).await?;
    let unknown = Known::default();
    let mut waiting = 0;
    for employee in ids {
        for day in computed.get(&employee).into_iter().flatten() {
            if day.result.status == DayStatus::NotEmployed {
                continue;
            }
            let key = (employee, day.date);
            let stored = known.get(&key).unwrap_or(&unknown);
            let verdict = verdict(
                &SheetDay::from(day),
                version,
                stored,
                whole(employee, day.date),
            );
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
    if matches!(verdict, Verdict::Open(_)) {
        // He moved: one sheet answers for a day, so what waits on the sheet that answered before ends.
        sqlx::query(
            "UPDATE time_sheet_differences SET status = 'VOID', decided_at = now() \
             WHERE tenant_id = $1 AND employee_id = $2 AND work_date = $3 AND status = 'PENDING' \
               AND version_id <> $4",
        )
        .bind(tenant)
        .bind(employee)
        .bind(date)
        .bind(version.id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("close the difference of another sheet"))?;
    }
    let query = match verdict {
        Verdict::Nothing => return Ok(()),
        Verdict::Void(id) => sqlx::query(
            "UPDATE time_sheet_differences SET status = 'VOID', decided_at = now() \
             WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tenant)
        .bind(id),
        Verdict::Open(after) => sqlx::query(
            "INSERT INTO time_sheet_differences (tenant_id, version_id, employee_id, work_date, cause, \
             day_before, day_after) VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(tenant)
        .bind(version.id)
        .bind(employee)
        .bind(date)
        .bind(cause.db_value())
        .bind(known.paid().map(wire).transpose()?)
        .bind(wire(&after)?),
        // A day nobody judged before stays one, whatever changed in it since.
        Verdict::Change(id, after) => sqlx::query(
            "UPDATE time_sheet_differences SET day_after = $3, \
             cause = CASE WHEN cause IN ('AFTER_CLOSE', 'EXCLUSION') THEN cause ELSE $4 END \
             WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tenant)
        .bind(id)
        .bind(wire(&after)?)
        .bind(cause.db_value()),
    };
    query.execute(&mut **tx).await.map(|_| ()).map_err(|error| {
        let twice = error
            .as_database_error()
            .is_some_and(|db| db.is_unique_violation());
        if twice {
            // The sheet of another legal entity judged the same day at the same moment (d415-8).
            refusal(
                ErrorCode::Conflict,
                "facts_key",
                "SHEET_CHANGED",
                "This day was changed at the same moment. Read it again and repeat.",
            )
        } else {
            query_failed("store attendance difference")(error)
        }
    })
}

/// [`judge`] for days that nobody judged yet: all of each day counts.
pub(super) async fn judge_whole(
    calendar: &dyn AbsenceCalendar,
    tx: &mut TenantTx,
    version: &Version,
    judged: &Judged<'_>,
) -> Result<u64, AppError> {
    judge(calendar, tx, version, judged, &|_, _| true).await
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
    /// A punch belongs to the day of its shift, which may begin the day before or after.
    pub fn of_punch(employee_id: Uuid, at: DateTime<Utc>) -> Self {
        let day = local_date(at);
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
    calendar: &dyn AbsenceCalendar,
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
    // Before their legal entities are read: nobody moves until the fact is written (d415-1).
    let people = people::directory::hold_facts_of(tx, &ids).await?;
    let mut entities = entities_holding(tx, &ids, first, last).await?;
    entities.extend(people.iter().map(|p| p.legal_entity_id));
    share(tx, &entities).await?;
    let sheets = lock_confirmed(tx, &entities, first, last).await?;
    if sheets.is_empty() {
        return Ok(());
    }
    let holders = holders_of(tx, &sheets, Some(&ids)).await?;
    for sheet in &sheets {
        let Some(version) = sheet.version else {
            continue;
        };
        let mine: Vec<EmployeeFacts> = people
            .iter()
            .filter(|person| answers_for(sheet, &sheets, &holders, person))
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
            people: &mine,
            from: week_start(from).max(sheet.month),
            to: (week_start(to) + Duration::days(6)).min(sheet.judged_through(&version)),
            cause,
        };
        judge(calendar, tx, &version, &judged, &|employee, date| {
            days.get(&employee)
                .is_some_and(|spans| spans.iter().any(|(from, to)| *from <= date && date <= *to))
        })
        .await?;
    }
    Ok(())
}

/// A public holiday was added or removed: everybody who works or has a confirmed day on it.
pub async fn holiday_changed(
    calendar: &dyn AbsenceCalendar,
    tx: &mut TenantTx,
    date: NaiveDate,
) -> Result<(), AppError> {
    let employed = people::directory::employees_employed_between(tx, date, date).await?;
    let mut ids: BTreeSet<Uuid> = employed.iter().map(|p| p.id).collect();
    let confirmed: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT d.employee_id FROM time_sheets s \
         JOIN time_sheet_days d ON d.tenant_id = s.tenant_id AND d.version_id = s.current_version_id \
         WHERE s.tenant_id = $1 AND d.work_date = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(date)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read who has a confirmed day"))?;
    ids.extend(confirmed);
    let facts: Vec<FactDays> = ids
        .into_iter()
        .map(|employee_id| FactDays {
            employee_id,
            from: date,
            to: date,
        })
        .collect();
    fact_changed(calendar, tx, &facts, SheetDifferenceCause::Holiday).await
}

/// The legal entities whose confirmed sheets hold one of `employees` in months of `from..=to`: a
/// person may have moved to another legal entity since.
async fn entities_holding(
    tx: &mut TenantTx,
    employees: &[Uuid],
    from: NaiveDate,
    to: NaiveDate,
) -> Result<BTreeSet<Uuid>, AppError> {
    let rows: Vec<Uuid> = sqlx::query_scalar(
        "SELECT s.legal_entity_id FROM time_sheets s \
         WHERE s.tenant_id = $1 AND s.current_version_id IS NOT NULL \
           AND s.month BETWEEN date_trunc('month', $3::date)::date AND $4 \
           AND (EXISTS (SELECT 1 FROM time_sheet_days d WHERE d.tenant_id = s.tenant_id \
                        AND d.version_id = s.current_version_id AND d.employee_id = ANY($2)) \
             OR EXISTS (SELECT 1 FROM time_sheet_exclusions e WHERE e.tenant_id = s.tenant_id \
                        AND e.sheet_id = s.id AND e.employee_id = ANY($2) AND e.ended_at IS NULL))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(from)
    .bind(to)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the legal entities of confirmed days"))?;
    Ok(rows.into_iter().collect())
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
           AND v.closed_through < (s.month + interval '1 month')::date - 1 \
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
    calendar: &dyn AbsenceCalendar,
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
    if stored.later_days_judged || version.closed_through >= end {
        return Ok(0);
    }
    let from = week_start(version.closed_through).max(stored.month);
    let month = confirmed_in(tx, stored.month).await?;
    let holders = holders_of(tx, &month, None).await?;
    // Everybody employed in those days, and whoever the sheet holds.
    let mut people = people::directory::employees_employed_between(tx, from, end).await?;
    let employed: HashSet<Uuid> = people.iter().map(|p| p.id).collect();
    let missing: Vec<Uuid> = holders
        .iter()
        .filter(|(id, employee)| *id == stored.id && !employed.contains(employee))
        .map(|(_, employee)| *employee)
        .collect();
    people.extend(people::directory::employee_facts_of(tx, &missing).await?);
    people.retain(|person| answers_for(&stored, &month, &holders, person));
    let judged = Judged {
        people: &people,
        from,
        to: end,
        cause: SheetDifferenceCause::AfterClose,
    };
    let waiting = judge(calendar, tx, &version, &judged, &|_, date| {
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

/// The confirmed sheets of one month, of every legal entity, without locking them.
async fn confirmed_in(tx: &mut TenantTx, month: NaiveDate) -> Result<Vec<Stored>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        stored_columns!(),
        " FROM time_sheets s \
         JOIN time_sheet_versions v ON v.tenant_id = s.tenant_id AND v.id = s.current_version_id \
         WHERE s.tenant_id = $1 AND s.month = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(month)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read confirmed sheets of a month"))?;
    rows.iter().map(to_stored).collect()
}

// --- schedule changes -----------------------------------------------------------------------------

/// Whose schedule a change reaches.
#[derive(Clone, Copy)]
pub(crate) enum Affected<'a> {
    Employees(&'a [EmployeeFacts]),
    Company,
}

async fn lock_affected(
    tx: &mut TenantTx,
    affected: Affected<'_>,
) -> Result<BTreeSet<Uuid>, AppError> {
    let entities: BTreeSet<Uuid> = match affected {
        Affected::Employees(people) => {
            let ids: Vec<Uuid> = people.iter().map(|p| p.id).collect();
            let held = people::directory::hold_facts_of(tx, &ids).await?;
            held.iter().map(|p| p.legal_entity_id).collect()
        }
        Affected::Company => tenancy::legal_entities::names(tx)
            .await?
            .into_iter()
            .map(|(id, _, _)| id)
            .collect(),
    };
    share(tx, &entities).await?;
    Ok(entities)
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
    let entities: Vec<Uuid> = lock_affected(tx, affected).await?.into_iter().collect();
    let ids: Vec<Uuid> = match affected {
        Affected::Employees(people) => people.iter().map(|p| p.id).collect(),
        Affected::Company => Vec::new(),
    };
    let confirmed: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM time_sheets s \
           JOIN time_sheet_versions v ON v.tenant_id = s.tenant_id AND v.id = s.current_version_id \
           WHERE s.tenant_id = $1 AND s.legal_entity_id = ANY($2) AND ($5::date IS NULL OR s.month <= $5) \
             AND $4 <= CASE WHEN s.later_days_version_id = s.current_version_id \
                            THEN (s.month + interval '1 month')::date - 1 ELSE v.closed_through END) \
         OR EXISTS (SELECT 1 FROM time_sheets s \
           JOIN time_sheet_days d ON d.tenant_id = s.tenant_id AND d.version_id = s.current_version_id \
           WHERE s.tenant_id = $1 AND d.employee_id = ANY($3) AND d.work_date >= $4 \
             AND ($5::date IS NULL OR d.work_date <= $5))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(entities)
    .bind(ids)
    .bind(from)
    .bind(to)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check confirmed days"))?;
    if confirmed {
        return Err(refusal(
            ErrorCode::Conflict,
            "from",
            "SHEET_CONFIRMED",
            "The attendance sheet of a changed day is confirmed. Reopen it to change the schedule.",
        ));
    }
    Ok(())
}

/// Some sheet of the company is confirmed (after waiting for a running confirmation).
pub(crate) async fn any_confirmed(tx: &mut TenantTx) -> Result<bool, AppError> {
    lock_affected(tx, Affected::Company).await?;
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
            without_effect,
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
            late_minutes: late,
            exact_late_minutes: late,
            early_leave_minutes: 0,
            short_minutes: short,
            overtime_minutes: 0,
            overtime_accepted_by_pattern: false,
            over_cap_minutes: 0,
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

    #[test]
    fn one_sheet_answers_for_a_person() {
        let sheet = |id: u128, entity: u128| Stored {
            id: Uuid::from_u128(id),
            entity: Uuid::from_u128(entity),
            month: date(1),
            version_count: 1,
            version: Some(version(false)),
            later_days_judged: false,
        };
        let person = EmployeeFacts {
            id: Uuid::from_u128(50),
            membership_id: None,
            legal_entity_id: Uuid::from_u128(11),
            org_unit_id: None,
            manager_id: None,
            active: true,
            hire_date: date(1),
            end_date: None,
            gender: "MALE".to_owned(),
        };
        let sheets = [sheet(1, 11), sheet(2, 12)];
        let answer = |held: &[u128]| {
            let holders = held
                .iter()
                .map(|id| (Uuid::from_u128(*id), person.id))
                .collect();
            sheets
                .each_ref()
                .map(|sheet| answers_for(sheet, &sheets, &holders, &person))
        };
        assert_eq!(answer(&[]), [true, false], "his legal entity");
        assert_eq!(answer(&[2]), [false, true], "where his days are");
        assert_eq!(answer(&[1, 2]), [true, false], "never both");
    }
}
