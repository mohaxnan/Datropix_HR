//! The team leave calendar (T-0254 S5): who is off between two dates, for everyone the reader reaches.
//!
//! [`crate::requests::list`] answers one employee, the whole company (to a company-wide `leave.request.read`) or the
//! caller's own requests, newest first. A manager needs his team for one month: this read gives the PENDING and
//! APPROVED requests that touch a date range, of every employee the caller's `leave.request.read` covers, plus his own.
//!
//! - **Reach**: the same decision as a read of one employee ([`crate::require_on_employee`]): the employee's
//!   [`access::Subject`] from the people directory against the caller's grants ([`access::Grants::covers`]). The
//!   subjects of the employees with a leave in the range are read together (`people::directory::subjects_of`), never
//!   one by one. A company-wide grant reads no subject at all.
//! - **Privacy**: the requests pass through [`crate::requests::hide_private`], the masking of the list, BEFORE the
//!   names of their types are read: a masked request has lost its type version by then, so nothing of the type can
//!   follow it into the answer. Order and paging use the start date and the request id only.
//! - **Complete**: the range is at most [`MAX_RANGE_DAYS`] days and the answer is paged like every list (`page`), so a
//!   reader always knows whether more follows.
//!
//! Only what a calendar shows is sent: no note, no event date, no paper, no pay, no balance.

use std::collections::HashMap;

use access::{Caller, DataScope, Grants, Target};
use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, CivilDate, EmployeeRef, PageInfo, PageRequest};
use serde::Serialize;
use uuid::Uuid;

use crate::half_day::HalfDay;
use crate::privacy;
use crate::requests::{self, LeaveRequest, LeaveStatus};
use crate::{LEAVE_READ, Leave, invalid, query_failed};

/// Longest range of one read, first and last day included: two months.
pub const MAX_RANGE_DAYS: i64 = 62;

/// One leave on the calendar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveCalendarEntry {
    /// The leave request.
    pub request_id: Uuid,
    pub employee: EmployeeRef,
    /// `private` for a private type the reader may not see (then the names are "Leave").
    pub leave_type_code: String,
    pub leave_type_name_ar: String,
    pub leave_type_name_en: String,
    /// May lie before `from`.
    pub start_date: CivilDate,
    /// Inclusive; may lie after `to`.
    pub end_date: CivilDate,
    /// The dates the request counts, in order, as stored at submit. Left out for requests sent before it was kept.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counted_dates: Option<Vec<CivilDate>>,
    /// The half of the day and its clock times. Left out for a request of whole days.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub half_day: Option<HalfDay>,
    /// Hundredths of a day the request takes: 50 for a half day.
    pub days_x100: i64,
    /// PENDING or APPROVED; refused and cancelled requests are never listed.
    pub status: LeaveStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveCalendarPage {
    pub items: Vec<LeaveCalendarEntry>,
    pub page: PageInfo,
}

/// Needs `leave.request.read` (any scope). The PENDING and APPROVED requests that touch `from..=to` of every employee
/// the caller's grants cover, and his own; earliest start first. 400 `to` BEFORE_FROM, RANGE_TOO_LONG (more than
/// [`MAX_RANGE_DAYS`] days).
pub async fn list(
    leave: &Leave,
    caller: &Caller<'_>,
    from: CivilDate,
    to: CivilDate,
    page: &PageRequest,
) -> Result<LeaveCalendarPage, AppError> {
    let (from, to) = (from.as_naive(), to.as_naive());
    if to < from {
        return Err(invalid("to", "BEFORE_FROM"));
    }
    if (to - from).num_days() >= MAX_RANGE_DAYS {
        return Err(invalid("to", "RANGE_TOO_LONG"));
    }
    let after = page
        .cursor
        .as_deref()
        .map(requests::decode_cursor)
        .transpose()?;
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let grants = caller.grants(&mut tx, LEAVE_READ).await?;
    let employees = reach(&mut tx, caller, &grants, from, to).await?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let mut found = requests::touching(
        &mut tx,
        employees.as_deref(),
        from,
        to,
        after,
        i64::from(page.limit) + 1,
    )
    .await?;
    let page = if found.len() > limit {
        found.truncate(limit);
        match found.last() {
            Some(last) => PageInfo::more(format!("{}_{}", last.start_date, last.id.simple()))
                .map_err(|_| AppError::internal())?,
            None => PageInfo::last(),
        }
    } else {
        PageInfo::last()
    };
    // The masking of the list, before anything of a type is read for the answer.
    requests::hide_private(&mut tx, caller, &mut found).await?;
    let items = entries(&mut tx, found).await?;
    tx.commit().await?;
    Ok(LeaveCalendarPage { items, page })
}

/// The employees whose leave the caller may see: `None` = the whole company. Otherwise his own employee (as in
/// [`requests::list`]) and, of the employees with a leave in the range, those his grants cover.
async fn reach(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    grants: &Grants,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Option<Vec<Uuid>>, AppError> {
    if grants.has_all() {
        return Ok(None);
    }
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    let mut employees: Vec<Uuid> = own.into_iter().collect();
    if beyond_self(grants) {
        let on_leave: Vec<Uuid> = sqlx::query_scalar(
            "SELECT DISTINCT employee_id FROM leave_requests \
             WHERE tenant_id = $1 AND status IN ('PENDING', 'APPROVED') \
               AND start_date BETWEEN $4 AND $3 AND end_date >= $2",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(from)
        .bind(to)
        .bind(requests::earliest_start(from))
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("read the employees on leave in a date range"))?;
        employees.extend(covered(tx, caller, grants, &on_leave).await?);
    }
    employees.sort_unstable();
    employees.dedup();
    Ok(Some(employees))
}

/// A grant on the holder himself covers nobody but his own employee, whom every list adds anyway: nobody else is looked
/// at then (the usual case of an employee).
pub(crate) fn beyond_self(grants: &Grants) -> bool {
    grants
        .scopes()
        .iter()
        .any(|scope| !matches!(scope, DataScope::OwnSelf | DataScope::OwnSelfIn(_)))
}

/// Those of `candidates` whom the grants cover, as a read of one employee decides it.
pub(crate) async fn covered(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    grants: &Grants,
    candidates: &[Uuid],
) -> Result<Vec<Uuid>, AppError> {
    let subjects = people::directory::subjects_of(tx, candidates).await?;
    Ok(subjects
        .into_iter()
        .filter(|(_, subject)| grants.covers(&caller.principal, &Target::Subject(subject.clone())))
        .map(|(employee, _)| employee)
        .collect())
}

/// The calendar entries of requests ALREADY masked ([`requests::hide_private`]): a masked request carries the nil type
/// version, so its names are never read; it gets the names of `private`.
async fn entries(
    tx: &mut TenantTx,
    found: Vec<LeaveRequest>,
) -> Result<Vec<LeaveCalendarEntry>, AppError> {
    if found.is_empty() {
        return Ok(Vec::new());
    }
    let mut people: Vec<Uuid> = found.iter().map(|request| request.employee_id).collect();
    people.sort_unstable();
    people.dedup();
    let people: HashMap<Uuid, EmployeeRef> = people::insights::employee_refs(tx, &people)
        .await?
        .into_iter()
        .map(|employee| (employee.id, employee))
        .collect();
    let mut versions: Vec<Uuid> = found
        .iter()
        .map(|request| request.leave_type_id)
        .filter(|id| !id.is_nil())
        .collect();
    versions.sort_unstable();
    versions.dedup();
    let names: Vec<(Uuid, String, String)> = sqlx::query_as(
        "SELECT id, name_ar, name_en FROM leave_types WHERE tenant_id = $1 AND id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&versions)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the names of leave types"))?;
    let names: HashMap<Uuid, (String, String)> = names
        .into_iter()
        .map(|(id, ar, en)| (id, (ar, en)))
        .collect();
    found
        .into_iter()
        .map(|request| {
            let (name_ar, name_en) = if request.leave_type_id.is_nil() {
                (privacy::NAME_AR.to_owned(), privacy::NAME_EN.to_owned())
            } else {
                names
                    .get(&request.leave_type_id)
                    .cloned()
                    .ok_or_else(AppError::internal)?
            };
            Ok(LeaveCalendarEntry {
                request_id: request.id,
                employee: people
                    .get(&request.employee_id)
                    .cloned()
                    .ok_or_else(AppError::internal)?,
                leave_type_code: request.leave_type_code,
                leave_type_name_ar: name_ar,
                leave_type_name_en: name_en,
                start_date: request.start_date,
                end_date: request.end_date,
                counted_dates: request.counted_dates,
                half_day: request.half_day,
                days_x100: request.days_x100,
                status: request.status,
            })
        })
        .collect()
}
