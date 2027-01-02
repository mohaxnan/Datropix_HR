//! The employee's own month (T-0149 part 2b, spec ux/15 §11): the person comes from the session. He
//! sees his totals, the rows of his days, what was decided and why, and the differences added to a
//! later salary. Never a manager's opinion, another person, or the company's policy. In a month in
//! which he moved to another legal entity he reads both parts of it as one.

use std::collections::{BTreeSet, HashSet};

use access::Caller;
use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, CivilDate, ErrorCode, Timestamp};
use people::directory::EmployeeFacts;
use people::entities::entity_histories;
use uuid::Uuid;

use super::places::unknown_to;
use super::read::{lines_of, totals_of};
use super::{
    MyAttendanceDifference, MyAttendanceMonth, MyAttendanceMonthItem, Person, Records, Scope,
    SheetOf, SheetStatus, SheetTotals, month_of, month_text, open_scope, people_of, records_of,
};
use crate::{ATTENDANCE_READ, Attendance, query_failed, require_on_employee};

/// The caller's own month (`time.attendance.read`). 404 for a user without an employee record.
pub async fn my_month(
    module: &Attendance,
    caller: &Caller<'_>,
    month: &str,
) -> Result<MyAttendanceMonth, AppError> {
    let range = month_of(month)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, ATTENDANCE_READ).await?;
    let employee =
        people::directory::employee_of_membership(&mut tx, caller.principal.membership_id)
            .await?
            .ok_or_else(AppError::not_found)?;
    let facts = require_on_employee(&mut tx, caller, ATTENDANCE_READ, employee).await?;
    let mut parts: Vec<Part> = Vec::new();
    for sheet in sheets_of_month(module, &mut tx, &facts, range).await? {
        let scope = match open_scope(module, &mut tx, sheet, range).await {
            Ok(scope) => scope,
            // The sheet of his pay group for a month whose days have not begun.
            Err(error) if sheet.group.is_some() && error.code == ErrorCode::ValidationFailed => {
                continue;
            }
            Err(error) => return Err(error),
        };
        // Nobody when he was not employed in that month: an empty page.
        let people = people_of(&mut tx, caller, &scope, Some(&HashSet::from([employee]))).await?;
        let records = records_of(module, &mut tx, &scope, &people).await?;
        parts.push((scope, people.into_iter().next(), records));
    }
    let differences = added(&mut tx, employee, range.0).await?;
    tx.commit().await?;
    Ok(month_from(range, employee, &parts, differences))
}

/// What one legal entity's sheet says about him.
type Part = (Scope, Option<Person>, Records);

/// The parts of the month as one. It is confirmed when every part is.
fn month_from(
    (month, to): (NaiveDate, NaiveDate),
    employee: Uuid,
    parts: &[Part],
    differences: Vec<MyAttendanceDifference>,
) -> MyAttendanceMonth {
    let versions: Vec<_> = parts
        .iter()
        .filter_map(|(scope, _, _)| scope.version())
        .collect();
    let confirmed = !parts.is_empty() && versions.len() == parts.len();
    let last = parts.iter().map(|(scope, _, _)| scope.last).max();
    // The month of somebody whose pay group counts other days is those days.
    let own = parts.iter().filter(|(_, person, _)| person.is_some());
    let spans: Vec<_> = own.map(|(scope, _, _)| (scope.from, scope.to)).collect();
    let from = spans.iter().map(|(from, _)| *from).min().unwrap_or(month);
    let to = spans.iter().map(|(_, to)| *to).max().unwrap_or(to);
    let exclusion = parts
        .iter()
        .find_map(|(_, _, records)| records.exclusions.get(&employee));
    let mut totals = SheetTotals::default();
    let mut days = Vec::new();
    for (_, person, records) in parts {
        if let Some(person) = person {
            totals.add(&totals_of(person, records));
            days.extend(rows_of(person, records));
        }
    }
    days.sort_by_key(|row| row.work_date.as_naive());
    MyAttendanceMonth {
        month: month_text(month),
        from: CivilDate::from_naive(from),
        to: CivilDate::from_naive(to),
        computed_to: last.filter(|last| *last >= from).map(CivilDate::from_naive),
        status: if confirmed {
            SheetStatus::Confirmed
        } else {
            SheetStatus::Open
        },
        confirmed_at: versions
            .iter()
            .map(|version| version.at)
            .max()
            .filter(|_| confirmed)
            .map(Timestamp::from_datetime),
        without_effect: confirmed && versions.iter().all(|version| version.without_effect),
        left_out: exclusion.is_some(),
        left_out_reason: exclusion.map(|exclusion| exclusion.reason.clone()),
        totals,
        days,
        differences,
    }
}

/// The sheets of his month: the one of the pay group that counts other days for him, else those of the legal entities that employed
/// him in it; and every confirmed one that holds days of his (his dates of service may have changed since). The one of his present
/// legal entity when there is none.
async fn sheets_of_month(
    module: &Attendance,
    tx: &mut TenantTx,
    person: &EmployeeFacts,
    (from, to): (NaiveDate, NaiveDate),
) -> Result<BTreeSet<SheetOf>, AppError> {
    let confirmed: Vec<(Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT s.legal_entity_id, s.pay_group_id FROM time_sheets s WHERE s.tenant_id = $1 AND s.month = $3 \
         AND EXISTS (SELECT 1 FROM time_sheet_days d WHERE d.tenant_id = s.tenant_id \
                     AND d.version_id = s.current_version_id AND d.employee_id = $2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(person.id)
    .bind(from)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find the sheets of an employee"))?;
    let mut sheets: BTreeSet<SheetOf> = confirmed
        .into_iter()
        .map(|(entity, group)| SheetOf { entity, group })
        .collect();
    let places = module.payroll_locks.sheet_places(tx, from).await?;
    for group in &places.groups {
        if group.people.contains_key(&person.id)
            && !unknown_to(tx, group, from).await?.contains(&person.id)
        {
            sheets.insert(group.of());
            return Ok(sheets);
        }
    }
    let last = person.end_date.map_or(to, |end| end.min(to));
    for history in entity_histories(tx, std::slice::from_ref(person))
        .await?
        .values()
    {
        let entities = history.between(from.max(person.hire_date), last);
        sheets.extend(entities.into_iter().map(SheetOf::from));
    }
    if sheets.is_empty() {
        sheets.insert(person.legal_entity_id.into());
    }
    Ok(sheets)
}

fn rows_of(person: &Person, records: &Records) -> Vec<MyAttendanceMonthItem> {
    lines_of(person, records)
        .into_iter()
        .map(|line| {
            let day = line.day;
            let decision = line
                .decidable()
                .and_then(|item| records.decision(person.facts.id, day, item));
            MyAttendanceMonthItem {
                item_type: line.item_type,
                state: line.state,
                work_date: CivilDate::from_naive(day.date),
                day_status: day.status,
                check_in: day.check_in.map(Timestamp::from_datetime),
                check_out: day.check_out.map(Timestamp::from_datetime),
                late_minutes: day.late_minutes,
                early_leave_minutes: day.early_leave_minutes,
                short_minutes: day.short_minutes,
                deduction_exempt: day.deduction_exempt,
                excused_minutes: day.excused_minutes,
                overtime_minutes: day.overtime_minutes,
                decision: decision.map(|d| d.code),
                accepted_minutes: decision.and_then(|d| d.accepted_minutes),
                reason: decision.and_then(|d| d.reason.clone()),
            }
        })
        .collect()
}

async fn added(
    tx: &mut TenantTx,
    employee: Uuid,
    month: NaiveDate,
) -> Result<Vec<MyAttendanceDifference>, AppError> {
    type Line = (
        NaiveDate,
        Option<serde_json::Value>,
        serde_json::Value,
        NaiveDate,
    );
    let rows: Vec<Line> = sqlx::query_as(
        "SELECT d.work_date, d.day_before, d.day_after, t.month FROM time_sheet_differences d \
         JOIN time_sheets t ON t.tenant_id = d.tenant_id AND t.id = d.settled_sheet_id \
         WHERE d.tenant_id = $1 AND d.employee_id = $2 AND d.status = 'ADDED' \
           AND d.work_date >= $3 AND d.work_date < ($3 + interval '1 month')::date \
         ORDER BY d.work_date, d.decided_at, d.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(month)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read own differences"))?;
    let value = |json| serde_json::from_value(json).map_err(|_| AppError::internal());
    rows.into_iter()
        .map(|(date, before, after, to)| {
            Ok(MyAttendanceDifference {
                work_date: CivilDate::from_naive(date),
                before: before.map(value).transpose()?,
                after: value(after)?,
                added_to_month: month_text(to),
            })
        })
        .collect()
}
