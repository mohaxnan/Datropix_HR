//! "Ready for payroll" (T-0256 S1, migration 0084): HR marks a day or a range of days of an open
//! sheet as reviewed. A day is READY while it is marked and holds no open row of the month sheet; a
//! row that opens again later (an undone decision, a new punch) makes it not ready without a write.
//!
//! - Reading needs `time.attendance.read` beyond one's own record; the open rows count the people
//!   in reach.
//! - Marking and clearing need `time.sheet.manage` covering everybody on the sheet: a mark speaks for
//!   the whole day. A day with open rows is skipped, never marked. A confirmed sheet refuses both
//!   (`SHEET_CONFIRMED`), and the table's trigger refuses them too.
//! - A mark is ended, never deleted; marking and clearing are audited (dates only).

use std::collections::HashMap;

use access::Caller;
use audit::{Action, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, ErrorCode, Timestamp};
use serde_json::json;
use uuid::Uuid;

use super::board::window;
use super::confirm::require_everyone;
use super::read::{count, in_reach, lines_of};
use super::write::{lock_scope, record};
use super::{
    Person, Records, Scope, SheetOf, SheetReadyChange, SheetReadyDay, SheetReadyDays,
    SheetReadyInput, month_of, month_text, names_of, open_for_write, open_scope, people_of,
    read_grants, records_of, refusal,
};
use crate::{Attendance, SHEET_MANAGE, query_failed};

pub const SHEET_READY: Action = Action::new("time.sheet.ready");
pub const SHEET_UNREADY: Action = Action::new("time.sheet.unready");

/// A mark in force: who and when.
type Marks = HashMap<NaiveDate, (Uuid, DateTime<Utc>)>;

async fn marks_of(tx: &mut TenantTx, scope: &Scope) -> Result<Marks, AppError> {
    let Some(stored) = scope.stored else {
        return Ok(Marks::new());
    };
    let rows: Vec<(NaiveDate, Uuid, DateTime<Utc>)> = sqlx::query_as(
        "SELECT work_date, marked_by_membership_id, marked_at FROM time_sheet_ready_days \
         WHERE tenant_id = $1 AND sheet_id = $2 AND ended_at IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(stored.id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read ready days"))?;
    Ok(rows
        .into_iter()
        .map(|(date, by, at)| (date, (by, at)))
        .collect())
}

/// Open rows of `people` per day.
fn open_per_day(people: &[Person], records: &Records) -> HashMap<NaiveDate, i64> {
    let mut open: HashMap<NaiveDate, i64> = HashMap::new();
    for person in people {
        for line in lines_of(person, records) {
            if line.state == super::SheetItemState::Open {
                *open.entry(line.day.date).or_default() += 1;
            }
        }
    }
    open
}

/// The judged days of the sheet, oldest first.
fn judged_days(scope: &Scope) -> Vec<NaiveDate> {
    scope
        .from
        .iter_days()
        .take_while(|day| *day <= scope.last)
        .collect()
}

async fn readiness(
    tx: &mut TenantTx,
    scope: &Scope,
    people: &[Person],
    records: &Records,
) -> Result<SheetReadyDays, AppError> {
    let marks = marks_of(tx, scope).await?;
    let by: Vec<Uuid> = marks.values().map(|(by, _)| *by).collect();
    let names = names_of(tx, &by).await?;
    let open = open_per_day(people, records);
    let days: Vec<SheetReadyDay> = judged_days(scope)
        .into_iter()
        .map(|date| {
            let open_items = open.get(&date).copied().unwrap_or(0);
            let mark = marks.get(&date);
            SheetReadyDay {
                date: CivilDate::from_naive(date),
                marked: mark.is_some(),
                ready: mark.is_some() && open_items == 0,
                open_items,
                marked_by: mark.and_then(|(by, _)| names.get(by).cloned()),
                marked_at: mark.map(|(_, at)| Timestamp::from_datetime(*at)),
            }
        })
        .collect();
    Ok(SheetReadyDays {
        legal_entity_id: scope.entity,
        month: month_text(scope.month),
        ready_days: count(days.iter().filter(|day| day.ready).count()),
        open_days: count(days.iter().filter(|day| day.open_items > 0).count()),
        days,
    })
}

/// The judged days of the sheet and whether each is ready, for the people in reach.
pub async fn ready_days(
    module: &Attendance,
    caller: &Caller<'_>,
    of: impl Into<SheetOf>,
    month: &str,
) -> Result<SheetReadyDays, AppError> {
    let of = of.into();
    let range = month_of(month)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let grants = read_grants(module, &mut tx, caller, of).await?;
    let scope = open_scope(module, &mut tx, of, range).await?;
    let people = in_reach(&mut tx, caller, &scope, &grants, None).await?;
    let records = records_of(module, &mut tx, &scope, &people).await?;
    let readiness = readiness(&mut tx, &scope, &people, &records).await?;
    tx.commit().await?;
    Ok(readiness)
}

/// The days of `input` inside the month; 409 `NOT_JUDGED` for a day that is not over yet.
fn days_of(scope: &Scope, input: &SheetReadyInput) -> Result<Vec<NaiveDate>, AppError> {
    let (from, to) = window(scope, Some(input.from), Some(input.to))?;
    if to > scope.last {
        return Err(refusal(
            ErrorCode::Conflict,
            "to",
            "NOT_JUDGED",
            "These days are not over yet.",
        ));
    }
    Ok(from.iter_days().take_while(|day| *day <= to).collect())
}

/// The days to skip (open rows) and the days to mark; days already marked are in neither.
fn split(
    days: Vec<NaiveDate>,
    open: &HashMap<NaiveDate, i64>,
    marks: &Marks,
) -> (Vec<NaiveDate>, Vec<NaiveDate>) {
    days.into_iter()
        .filter(|day| !marks.contains_key(day))
        .partition(|day| open.get(day).is_some_and(|n| *n > 0))
}

/// Marks the days of `input` that hold no open row as ready; days already marked stay as they are.
pub async fn mark_ready(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    of: impl Into<SheetOf>,
    month: &str,
    input: &SheetReadyInput,
) -> Result<SheetReadyChange, AppError> {
    let of = of.into();
    let range = month_of(month)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let (grants, mut scope) =
        open_for_write(module, &mut tx, caller, SHEET_MANAGE, of, range).await?;
    require_everyone(&mut tx, caller, &grants, &scope).await?;
    let days = days_of(&scope, input)?;
    let sheet = lock_scope(&mut tx, &mut scope).await?;
    let people = people_of(&mut tx, caller, &scope, None).await?;
    let records = records_of(module, &mut tx, &scope, &people).await?;
    let open = open_per_day(&people, &records);
    let marks = marks_of(&mut tx, &scope).await?;
    let (skipped, wanted) = split(days, &open, &marks);
    if !wanted.is_empty() {
        sqlx::query(
            "INSERT INTO time_sheet_ready_days (tenant_id, sheet_id, work_date, marked_by_membership_id) \
             SELECT $1, $2, day, $3 FROM unnest($4::date[]) AS day",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(sheet)
        .bind(caller.principal.membership_id)
        .bind(&wanted)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("mark ready days"))?;
        record(
            &mut tx,
            caller,
            meta,
            SHEET_READY,
            ("time_sheet", sheet),
            (None, Some(json!({ "dates": wanted }))),
        )
        .await?;
    }
    let readiness = readiness(&mut tx, &scope, &people, &records).await?;
    tx.commit().await?;
    Ok(SheetReadyChange {
        changed: count(wanted.len()),
        skipped: skipped.into_iter().map(CivilDate::from_naive).collect(),
        readiness,
    })
}

/// Ends the marks in force on the days of `input`.
pub async fn clear_ready(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    of: impl Into<SheetOf>,
    month: &str,
    input: &SheetReadyInput,
) -> Result<SheetReadyChange, AppError> {
    let of = of.into();
    let range = month_of(month)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let (grants, mut scope) =
        open_for_write(module, &mut tx, caller, SHEET_MANAGE, of, range).await?;
    require_everyone(&mut tx, caller, &grants, &scope).await?;
    let (from, to) = window(&scope, Some(input.from), Some(input.to))?;
    let sheet = lock_scope(&mut tx, &mut scope).await?;
    let cleared: Vec<NaiveDate> = sqlx::query_scalar(
        "UPDATE time_sheet_ready_days SET ended_at = now(), ended_by_membership_id = $3 \
         WHERE tenant_id = $1 AND sheet_id = $2 AND work_date BETWEEN $4 AND $5 AND ended_at IS NULL \
         RETURNING work_date",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(sheet)
    .bind(caller.principal.membership_id)
    .bind(from)
    .bind(to)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("clear ready days"))?;
    if !cleared.is_empty() {
        record(
            &mut tx,
            caller,
            meta,
            SHEET_UNREADY,
            ("time_sheet", sheet),
            (Some(json!({ "dates": cleared })), None),
        )
        .await?;
    }
    let people = people_of(&mut tx, caller, &scope, None).await?;
    let records = records_of(module, &mut tx, &scope, &people).await?;
    let readiness = readiness(&mut tx, &scope, &people, &records).await?;
    tx.commit().await?;
    Ok(SheetReadyChange {
        changed: count(cleared.len()),
        skipped: Vec::new(),
        readiness,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_days_are_skipped_and_marked_days_left_alone() {
        let day = |d| NaiveDate::from_ymd_opt(2026, 11, d).unwrap();
        let open: HashMap<NaiveDate, i64> = HashMap::from([(day(1), 2), (day(3), 0)]);
        let marks: Marks = HashMap::from([(day(2), (Uuid::nil(), Utc::now()))]);
        let (skipped, wanted) = split(vec![day(1), day(2), day(3), day(4)], &open, &marks);
        assert_eq!(skipped, vec![day(1)]);
        assert_eq!(wanted, vec![day(3), day(4)]);
    }
}
