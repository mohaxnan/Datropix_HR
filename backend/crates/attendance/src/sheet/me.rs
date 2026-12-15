//! The employee's own month (T-0149 part 2b, spec ux/15 §11): the person comes from the session. He
//! sees his totals, the rows of his days, what was decided and why, and the differences added to a
//! later salary. Never a manager's opinion, another person, or the company's policy.

use std::collections::HashSet;

use access::Caller;
use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, CivilDate, Timestamp};
use uuid::Uuid;

use super::read::{lines_of, totals_of};
use super::{
    MyAttendanceDifference, MyAttendanceMonth, MyAttendanceMonthItem, Person, Records, SheetStatus,
    SheetTotals, month_of, month_text, open_scope, people_of, records_of,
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
    let entity = entity_of_month(&mut tx, employee, range.0)
        .await?
        .unwrap_or(facts.legal_entity_id);
    let scope = open_scope(module, &mut tx, entity, range).await?;
    // Nobody when he was not employed there in that month: an empty page.
    let people = people_of(&mut tx, caller, &scope, Some(&HashSet::from([employee]))).await?;
    let records = records_of(module, &mut tx, &scope, &people).await?;
    let differences = added(&mut tx, employee, range.0).await?;
    tx.commit().await?;

    let person = people.first();
    let version = scope.version();
    let exclusion = records.exclusions.get(&employee);
    Ok(MyAttendanceMonth {
        month: month_text(scope.from),
        from: CivilDate::from_naive(scope.from),
        to: CivilDate::from_naive(scope.to),
        computed_to: (scope.last >= scope.from).then(|| CivilDate::from_naive(scope.last)),
        status: if version.is_some() {
            SheetStatus::Confirmed
        } else {
            SheetStatus::Open
        },
        confirmed_at: version.map(|version| Timestamp::from_datetime(version.at)),
        without_effect: version.is_some_and(|version| version.without_effect),
        left_out: exclusion.is_some(),
        left_out_reason: exclusion.map(|exclusion| exclusion.reason.clone()),
        totals: person.map_or_else(SheetTotals::default, |person| totals_of(person, &records)),
        days: person.map_or_else(Vec::new, |person| rows_of(person, &records)),
        differences,
    })
}

/// The legal entity whose confirmed sheet holds his days of `month`: he may have moved since.
async fn entity_of_month(
    tx: &mut TenantTx,
    employee: Uuid,
    month: NaiveDate,
) -> Result<Option<Uuid>, AppError> {
    sqlx::query_scalar(
        "SELECT s.legal_entity_id FROM time_sheets s WHERE s.tenant_id = $1 AND s.month = $3 \
         AND EXISTS (SELECT 1 FROM time_sheet_days d WHERE d.tenant_id = s.tenant_id \
                     AND d.version_id = s.current_version_id AND d.employee_id = $2) \
         ORDER BY s.legal_entity_id LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(month)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the sheet of an employee"))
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
