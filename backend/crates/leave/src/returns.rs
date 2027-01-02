//! Who is back from leave (T-0153), with the company setting `leave.return_confirmation_required`.
//!
//! - [`not_back`]: the leaves that ended since the setting was switched on and whose return nobody confirmed, of the types in
//!   `leave.return_confirmation_types` (the annual leave until the company says otherwise). A list
//!   for HR and the manager, never an absence: attendance judges the days after a leave by itself, and pay reads attendance.
//! - [`FIRST_PUNCH_JOB`]: every hour, the first punch after such a leave sends the confirmation of the return for the
//!   employee, into the same approval. Once per leave: when it is rejected, he or HR sends the right day. An employee
//!   without a user (nobody to send it for) stays on the list.
//!
//! Both leave out a leave that runs into the next one without a work day between them: he comes back from the last one.

use std::collections::HashMap;
use std::sync::Arc;

use access::{AccessControl, Caller, Principal};
use audit::RequestMeta;
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use jobs::{
    BoxFuture, CronSchedule, JobContext, JobFailure, JobHandler, JobKind, Retry, ScheduleName,
    ScheduleSpec,
};
use kernel::{AppError, CivilDate, EmployeeRef, PageInfo, PageRequest, UserId};
use people::directory::EmployeeFacts;
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

use crate::changes::{self, LeaveChangeInput, LeaveChangeKind, LeaveOpenChange};
use crate::law::codes;
use crate::privacy::PrivateLeave;
use crate::requests::decode_cursor;
use crate::{LEAVE_READ, Leave, query_failed, team_calendar};

pub const FIRST_PUNCH_JOB: JobKind = JobKind::from_static("leave.return.first_punch");
pub const SCHEDULE: ScheduleName = ScheduleName::from_static("leave.return.first_punch");
/// Every hour, at 20 past.
pub const CRON: &str = "20 * * * *";
/// Leaves read in one step of the job.
const PER_STEP: i64 = 500;

/// A leave that ended and whose return nobody confirmed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveNotBack {
    pub leave_request_id: Uuid,
    pub employee_id: Uuid,
    pub employee: EmployeeRef,
    /// `private` for a private type the reader may not see (T-0178).
    pub leave_type_code: String,
    pub start_date: CivilDate,
    pub end_date: CivilDate,
    /// The first work day of the employee after the last day of the leave.
    pub expected_return_date: CivilDate,
    /// The day of his first punch after the leave; null = none yet.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub first_punch_on: Option<CivilDate>,
    /// A change that waits for approval.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub open_change: Option<LeaveOpenChange>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveNotBackPage {
    pub items: Vec<LeaveNotBack>,
    pub page: PageInfo,
}

/// A leave whose return is not confirmed.
struct Ended {
    id: Uuid,
    employee: EmployeeFacts,
    leave_type_code: String,
    start: NaiveDate,
    end: NaiveDate,
    open_change: Option<LeaveOpenChange>,
    /// His next approved leave starts here.
    next_start: Option<NaiveDate>,
    /// A punch sent a confirmation of it before.
    asked_by_punch: bool,
}

impl Ended {
    /// His next leave begins no later than the work day he was `expected` on: he was not expected back from this one.
    fn runs_on(&self, expected: NaiveDate) -> bool {
        self.next_start.is_some_and(|next| next <= expected)
    }
}

type Row = (
    Uuid,
    Uuid,
    NaiveDate,
    NaiveDate,
    Option<Uuid>,
    Option<String>,
    Option<NaiveDate>,
    bool,
    String,
);

/// The leaves without a confirmed return of `employees` (`None` = everyone), earliest end first, and the place after the
/// last row when more follow. Empty while the company does not ask for it. Nobody who left the company, and nobody who is
/// on another approved leave today.
async fn ended(
    tx: &mut TenantTx,
    employees: Option<&[Uuid]>,
    today: NaiveDate,
    after: Option<(NaiveDate, Uuid)>,
    limit: i64,
) -> Result<(Vec<Ended>, Option<(NaiveDate, Uuid)>), AppError> {
    let policy = tenancy::settings::leave_return_policy(tx).await?;
    let Some(since) = policy.required_since else {
        return Ok((Vec::new(), None));
    };
    let (after_end, after_id) = after.unzip();
    let mut rows: Vec<Row> = sqlx::query_as(
        "SELECT r.id, r.employee_id, r.start_date, r.end_date, c.id, c.kind, \
           (SELECT min(n.start_date) FROM leave_requests n WHERE n.tenant_id = r.tenant_id \
              AND n.employee_id = r.employee_id AND n.status = 'APPROVED' AND n.start_date > r.end_date), \
           EXISTS (SELECT 1 FROM leave_changes p WHERE p.tenant_id = r.tenant_id AND p.leave_request_id = r.id \
              AND p.opened_by_punch AND p.end_date_before = r.end_date), r.leave_type_code \
         FROM leave_requests r \
         LEFT JOIN leave_changes c ON c.tenant_id = r.tenant_id AND c.leave_request_id = r.id AND c.status = 'PENDING' \
         WHERE r.tenant_id = $1 AND r.status = 'APPROVED' AND r.leave_type_code = ANY($2) AND r.day_part IS NULL \
           AND r.approval_request_id IS NOT NULL AND r.returned_on IS NULL AND r.end_date < $3 AND r.end_date >= $4 \
           AND ($5::uuid[] IS NULL OR r.employee_id = ANY($5)) \
           AND ($6::date IS NULL OR (r.end_date, r.id) > ($6, $7)) \
           AND EXISTS (SELECT 1 FROM employees e WHERE e.tenant_id = r.tenant_id AND e.id = r.employee_id \
              AND e.status = 'ACTIVE') \
           AND NOT EXISTS (SELECT 1 FROM leave_requests o WHERE o.tenant_id = r.tenant_id \
              AND o.employee_id = r.employee_id AND o.status = 'APPROVED' AND o.start_date <= $3 AND o.end_date >= $3) \
         ORDER BY r.end_date, r.id LIMIT $8",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(policy.confirmed_types)
    .bind(today)
    .bind(approvals::saudi_date(since))
    .bind(employees)
    .bind(after_end)
    .bind(after_id)
    .bind(limit + 1)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the leaves without a confirmed return"))?;
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    let more = rows.len() > limit;
    rows.truncate(limit);
    let last = rows.last().filter(|_| more).map(|row| (row.3, row.0));
    let ids: Vec<Uuid> = rows.iter().map(|row| row.1).collect();
    let people: HashMap<Uuid, EmployeeFacts> = people::directory::employee_facts_of(tx, &ids)
        .await?
        .into_iter()
        .map(|employee| (employee.id, employee))
        .collect();
    let found = rows
        .into_iter()
        .map(
            |(
                id,
                employee_id,
                start,
                end,
                change_id,
                kind,
                next_start,
                asked_by_punch,
                leave_type_code,
            )| {
                let open_change = change_id
                    .zip(kind)
                    .map(|(id, kind)| {
                        LeaveChangeKind::from_db(&kind)
                            .map(|kind| LeaveOpenChange { id, kind })
                            .ok_or_else(AppError::internal)
                    })
                    .transpose()?;
                Ok(Ended {
                    id,
                    employee: people
                        .get(&employee_id)
                        .cloned()
                        .ok_or_else(AppError::internal)?,
                    leave_type_code,
                    start,
                    end,
                    open_change,
                    next_start,
                    asked_by_punch,
                })
            },
        )
        .collect::<Result<Vec<_>, AppError>>()?;
    Ok((found, last))
}

/// Needs `leave.request.read`: everyone it covers, and the caller himself. A private type is named only to who may see it. A leave that runs
/// into the next one without a work day between them is left out: he was not expected back.
pub async fn not_back(
    leave: &Leave,
    caller: &Caller<'_>,
    page: &PageRequest,
) -> Result<LeaveNotBackPage, AppError> {
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let today = leave.today();
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let grants = caller.grants(&mut tx, LEAVE_READ).await?;
    let employees: Option<Vec<Uuid>> = if grants.has_all() {
        None
    } else {
        let own =
            people::directory::employee_of_membership(&mut tx, caller.principal.membership_id)
                .await?;
        let mut employees: Vec<Uuid> = own.into_iter().collect();
        if team_calendar::beyond_self(&grants) {
            let ended: Vec<Uuid> = sqlx::query_scalar(
                "SELECT DISTINCT employee_id FROM leave_requests WHERE tenant_id = $1 AND status = 'APPROVED' \
                 AND returned_on IS NULL AND history_of_leave_id IS NULL AND end_date < $2",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(today)
            .fetch_all(&mut *tx)
            .await
            .map_err(query_failed("read the employees without a confirmed return"))?;
            employees.extend(team_calendar::covered(&mut tx, caller, &grants, &ended).await?);
        }
        Some(employees)
    };
    let (found, last) = ended(
        &mut tx,
        employees.as_deref(),
        today,
        after,
        i64::from(page.limit),
    )
    .await?;
    let wanted: Vec<(Uuid, NaiveDate)> =
        found.iter().map(|one| (one.employee.id, one.end)).collect();
    let punched = attendance::punches::first_days_after(&mut tx, &wanted).await?;
    let ids: Vec<Uuid> = wanted.iter().map(|(employee, _)| *employee).collect();
    let names: HashMap<Uuid, EmployeeRef> = people::insights::employee_refs(&mut tx, &ids)
        .await?
        .into_iter()
        .map(|employee| (employee.id, employee))
        .collect();
    let mut view = PrivateLeave::load(&mut tx).await?;
    let mut items = Vec::with_capacity(found.len());
    for (one, first_punch) in found.into_iter().zip(punched) {
        let expected = changes::expected_return(&mut tx, &one.employee, one.end).await?;
        if one.runs_on(expected) {
            continue;
        }
        let shown = view
            .shows(&mut tx, caller, one.employee.id, &one.leave_type_code)
            .await?;
        items.push(LeaveNotBack {
            leave_request_id: one.id,
            employee_id: one.employee.id,
            employee: names
                .get(&one.employee.id)
                .cloned()
                .ok_or_else(AppError::internal)?,
            leave_type_code: if shown {
                one.leave_type_code
            } else {
                codes::PRIVATE.to_owned()
            },
            start_date: CivilDate::from_naive(one.start),
            end_date: CivilDate::from_naive(one.end),
            expected_return_date: CivilDate::from_naive(expected),
            first_punch_on: first_punch.map(CivilDate::from_naive),
            open_change: one.open_change,
        });
    }
    tx.commit().await?;
    let page = match last {
        Some((end, id)) => {
            PageInfo::more(format!("{}_{}", CivilDate::from_naive(end), id.simple()))
                .map_err(|_| AppError::internal())?
        }
        None => PageInfo::last(),
    };
    Ok(LeaveNotBackPage { items, page })
}

// --- the first punch ------------------------------------------------------------------------------

/// Registers the company's hourly schedule once the company asks for the confirmation (in the caller's transaction). It
/// stays when the setting is switched off: the job then finds nothing.
pub(crate) async fn ensure_schedule(tx: &mut TenantTx) -> Result<(), AppError> {
    let policy = tenancy::settings::leave_return_policy(tx).await?;
    if !policy.confirmation_required || jobs::schedule_exists(tx, &SCHEDULE).await? {
        return Ok(());
    }
    let now: DateTime<Utc> = sqlx::query_scalar("SELECT now()")
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("read the database clock"))?;
    let spec = ScheduleSpec {
        name: SCHEDULE,
        kind: FIRST_PUNCH_JOB,
        payload: json!({}),
        cron: CronSchedule::saudi(CRON)?,
        retry: Retry::UpTo(3),
    };
    jobs::upsert_schedule(tx, &spec, now).await?;
    Ok(())
}

/// The [`FIRST_PUNCH_JOB`] handler.
#[derive(Clone)]
pub struct FirstPunchHandler {
    pub leave: Leave,
    /// Decides what the employee may do, as in the API.
    pub access: Arc<dyn AccessControl>,
}

impl JobHandler for FirstPunchHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(async move {
            let sent = confirm_first_punches(&self.leave, self.access.as_ref(), &job.tenant)
                .await
                .map_err(|error| {
                    tracing::error!(code = ?error.code, "returns from leave were not read");
                    JobFailure::retry("returns from leave were not read")
                })?;
            if sent > 0 {
                tracing::info!(sent, "returns from leave sent for approval after a punch");
            }
            Ok(())
        })
    }
}

/// Sends the confirmation of every return that a punch shows, each in a transaction of its own, so one that is refused
/// (an employee without the right, no approval path) stops no other. Returns how many were sent.
pub async fn confirm_first_punches(
    leave: &Leave,
    access: &dyn AccessControl,
    tenant: &kernel::TenantContext,
) -> Result<usize, AppError> {
    let mut sent = 0;
    let mut after = None;
    loop {
        let mut tx = leave.database.begin_tenant(tenant).await?;
        let (found, last) = ended(&mut tx, None, leave.today(), after, PER_STEP).await?;
        let mut waiting: Vec<(Ended, Uuid)> = Vec::new();
        for one in found {
            let Some(member) = one.employee.membership_id else {
                continue;
            };
            if one.open_change.is_some() || one.asked_by_punch {
                continue;
            }
            // The same rule as the list: of two leaves in a row only the last one has a return (q1176-3).
            if one.next_start.is_some() {
                let expected = changes::expected_return(&mut tx, &one.employee, one.end).await?;
                if one.runs_on(expected) {
                    continue;
                }
            }
            waiting.push((one, member));
        }
        let wanted: Vec<(Uuid, NaiveDate)> = waiting
            .iter()
            .map(|(one, _)| (one.employee.id, one.end))
            .collect();
        let punched = attendance::punches::first_days_after(&mut tx, &wanted).await?;
        let members: Vec<Uuid> = waiting.iter().map(|(_, member)| *member).collect();
        let users: Vec<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT id, user_id FROM user_memberships WHERE tenant_id = $1 AND id = ANY($2)",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(&members)
        .fetch_all(&mut *tx)
        .await
        .map_err(query_failed("read who is back from leave"))?;
        tx.commit().await?;
        let users: HashMap<Uuid, Uuid> = users.into_iter().collect();
        for ((one, membership_id), first_punch) in waiting.into_iter().zip(punched) {
            let (Some(day), Some(user)) = (first_punch, users.get(&membership_id)) else {
                continue;
            };
            let caller = Caller {
                principal: Principal {
                    tenant: *tenant,
                    user_id: UserId::from_uuid(*user),
                    membership_id,
                },
                access,
            };
            let input = LeaveChangeInput {
                kind: LeaveChangeKind::ConfirmReturn,
                return_date: Some(CivilDate::from_naive(day)),
                end_date: None,
                reason: None,
            };
            let meta = RequestMeta::default();
            match changes::send(leave, &caller, &meta, one.id, &input, true).await {
                Ok(_) => sent += 1,
                Err(error) => {
                    tracing::warn!(leave_request_id = %one.id, code = ?error.code,
                        "the return from a leave was not sent after a punch");
                }
            }
        }
        match last {
            Some(next) => after = Some(next),
            None => return Ok(sent),
        }
    }
}
