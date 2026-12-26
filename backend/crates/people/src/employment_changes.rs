//! Changes of unit, position, manager, work location, business unit or grade with an effective date
//! and a reason (T-0200; business unit and grade T-0249).
//!
//! A date up to today is applied at once; a later one waits (SCHEDULED) and the per-company job
//! ([`apply_due`], every hour at :10) applies it on its day, Riyadh time. The same checks run when
//! the change is entered and when it is applied; a change that can no longer be done becomes FAILED
//! with its cause and nothing is half changed. Every step is idempotent: a decided change is never
//! decided again (row lock + trigger in migration 0046).
//!
//! Not done here: pay and attendance that were already calculated do not move (card T-0200, P3),
//! and nobody is notified (P5). One exception: a move to a work location in another time zone
//! tells `follows` ([`ServiceDates`]) that his days from the effective date on are read in another
//! zone (T-0249 S2, q709-3, q722-2), so a confirmed attendance sheet gets differences instead of
//! moving silently; days before the move are not judged again.

use std::collections::HashMap;

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Days, NaiveDate, Utc};
use db::TenantTx;
use jobs::{
    BoxFuture, CronSchedule, JobContext, JobFailure, JobHandler, JobKind, Retry, ScheduleName,
    ScheduleSpec,
};
use kernel::{AppError, CivilDate, EmployeeRef, PageInfo, PageRequest, Timestamp};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::common::{
    Check, conflict, db_text, decode_cursor, encode_cursor, field_error, page_of, query_failed,
    required_nullable, today, write_failed,
};
use crate::employees::ensure_exists;
use crate::events::{self, EmploymentEventType, FieldChange, change};
use crate::papers::CHANGE_PAPER;
use crate::service_dates::{ServiceDates, days_from};
use crate::{Ctx, EMPLOYEE_READ, EMPLOYEE_WRITE};

pub const CHANGE_CREATE: Action = Action::new("people.employment_change.create");
pub const CHANGE_CANCEL: Action = Action::new("people.employment_change.cancel");
pub const CHANGE_APPLY: Action = Action::new("people.employment_change.apply");
pub const CHANGE_FAIL: Action = Action::new("people.employment_change.fail");
/// How far ahead a change may be entered.
pub const MAX_DAYS_AHEAD: u64 = 366;
/// Changes one run of the job decides; the rest waits for the next hour.
const MAX_DUE: i64 = 500;
/// The newest changes shown in one employee's file.
const MAX_LISTED: i64 = 200;

pub const APPLY_JOB: JobKind = JobKind::from_static("people.employment_changes.apply");
pub const SCHEDULE: ScheduleName = ScheduleName::from_static("people.employment_changes");
/// Every hour at :10: the first run of a day is just after midnight, and a missed run is made up
/// by the next one.
pub const CRON: &str = "10 * * * *";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EmploymentField {
    OrgUnit,
    Position,
    Manager,
    WorkLocation,
    /// One of the company's business units (T-0249).
    BusinessUnit,
    /// One of the company's grades (T-0249).
    Grade,
}

db_text!(EmploymentField {
    OrgUnit => "ORG_UNIT",
    Position => "POSITION",
    Manager => "MANAGER",
    WorkLocation => "WORK_LOCATION",
    BusinessUnit => "BUSINESS_UNIT",
    Grade => "GRADE",
});

impl EmploymentField {
    /// The field name of the history lines (`employment_events.changes`).
    fn history_name(self) -> &'static str {
        match self {
            EmploymentField::OrgUnit => "org_unit_id",
            EmploymentField::Position => "position_id",
            EmploymentField::Manager => "manager_id",
            EmploymentField::WorkLocation => "work_location_id",
            EmploymentField::BusinessUnit => "business_unit_id",
            EmploymentField::Grade => "grade_id",
        }
    }

    fn event_type(self) -> EmploymentEventType {
        match self {
            EmploymentField::OrgUnit
            | EmploymentField::WorkLocation
            | EmploymentField::BusinessUnit => EmploymentEventType::Transfer,
            EmploymentField::Position | EmploymentField::Grade => {
                EmploymentEventType::PositionChange
            }
            EmploymentField::Manager => EmploymentEventType::ManagerChange,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EmploymentChangeStatus {
    /// Waits for its date.
    Scheduled,
    Applied,
    Cancelled,
    /// Could not be done on its date; see `failure_code`.
    Failed,
}

db_text!(EmploymentChangeStatus {
    Scheduled => "SCHEDULED",
    Applied => "APPLIED",
    Cancelled => "CANCELLED",
    Failed => "FAILED",
});

/// Why a waiting change could not be done on its date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EmploymentChangeFailure {
    EmployeeInactive,
    BeforeHireDate,
    ManagerInactive,
    ManagerCycle,
    WorkLocationArchived,
    LaterChange,
    /// The business unit or grade was switched off (T-0249).
    ValueInactive,
}

db_text!(EmploymentChangeFailure {
    EmployeeInactive => "EMPLOYEE_INACTIVE",
    BeforeHireDate => "BEFORE_HIRE_DATE",
    ManagerInactive => "MANAGER_INACTIVE",
    ManagerCycle => "MANAGER_CYCLE",
    WorkLocationArchived => "WORK_LOCATION_ARCHIVED",
    LaterChange => "LATER_CHANGE",
    ValueInactive => "VALUE_INACTIVE",
});

/// One field to change and its new value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct EmploymentFieldRequest {
    pub field: EmploymentField,
    /// The id of the unit, position, manager (employee), work location, business unit or grade;
    /// null = none.
    #[serde(deserialize_with = "required_nullable")]
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub value: Option<Uuid>,
}

/// A change of one or more fields from a date, with a reason.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct EmploymentChangeInput {
    /// From the hire date to 366 days ahead. Up to today = done at once.
    pub effective_date: CivilDate,
    /// 3–500 characters; shown in the employee's history.
    pub reason: String,
    /// 1–6 different fields, each with a value that differs from the present one. A business unit
    /// or grade that is switched off is refused (409 VALUE_INACTIVE) unless the employee has it.
    pub changes: Vec<EmploymentFieldRequest>,
}

/// Where an employee is placed today.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmploymentPlacement {
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub org_unit_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub position_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub manager_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub work_location_id: Option<Uuid>,
    /// T-0249. Always sent (not required in the contract so that older clients and mocks stay valid).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub business_unit_id: Option<Uuid>,
    /// T-0249. Always sent (see `business_unit_id`).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub grade_id: Option<Uuid>,
}

impl EmploymentPlacement {
    fn get(&self, field: EmploymentField) -> Option<Uuid> {
        match field {
            EmploymentField::OrgUnit => self.org_unit_id,
            EmploymentField::Position => self.position_id,
            EmploymentField::Manager => self.manager_id,
            EmploymentField::WorkLocation => self.work_location_id,
            EmploymentField::BusinessUnit => self.business_unit_id,
            EmploymentField::Grade => self.grade_id,
        }
    }

    fn set(&mut self, field: EmploymentField, value: Option<Uuid>) {
        match field {
            EmploymentField::OrgUnit => self.org_unit_id = value,
            EmploymentField::Position => self.position_id = value,
            EmploymentField::Manager => self.manager_id = value,
            EmploymentField::WorkLocation => self.work_location_id = value,
            EmploymentField::BusinessUnit => self.business_unit_id = value,
            EmploymentField::Grade => self.grade_id = value,
        }
    }
}

/// The present name of a unit, position, manager, work location, business unit or grade.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmploymentValueName {
    pub name_ar: String,
    pub name_en: String,
}

/// One field of a change. `before` = the value it replaced (APPLIED) or today's value. A name is
/// null when there is no value, when the record was deleted since, or when the caller may not view
/// employees (`people.employee.read`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmploymentFieldChange {
    pub field: EmploymentField,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub before: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub before_name: Option<EmploymentValueName>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub after: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub after_name: Option<EmploymentValueName>,
}

/// The same without names: what `applied_changes` and the audit log keep.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct FieldIds {
    field: EmploymentField,
    before: Option<Uuid>,
    after: Option<Uuid>,
}

/// A change of an employee's placement with its date, reason and state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmploymentChange {
    pub id: Uuid,
    pub employee: EmployeeRef,
    pub effective_date: CivilDate,
    pub reason: String,
    pub status: EmploymentChangeStatus,
    /// Empty when nothing was left to change on its date.
    pub changes: Vec<EmploymentFieldChange>,
    /// Who entered it; null when that user has no employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub requested_by: Option<EmployeeRef>,
    pub created_at: Timestamp,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub applied_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub cancelled_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub failure_code: Option<EmploymentChangeFailure>,
    /// Papers of the decision that can be opened or are still being checked (T-0208): `/v1/files`,
    /// owner type `employment_change_paper`.
    #[serde(default)]
    pub file_count: i64,
    /// Papers nobody can open: harmful, or the check could not be done.
    #[serde(default)]
    pub unusable_file_count: i64,
}

/// An employee's present placement and his changes, latest date first (at most 200).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmploymentChangeList {
    pub current: EmploymentPlacement,
    pub items: Vec<EmploymentChange>,
}

/// A page of the company's changes, earliest date first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmploymentChangePage {
    pub items: Vec<EmploymentChange>,
    pub page: PageInfo,
}

/// The start of every read of a change: `… WHERE c.tenant_id = $1 AND `.
macro_rules! select_changes {
    () => {
        "SELECT c.id, c.employee_id, c.effective_date, c.reason, c.fields, c.org_unit_id, c.position_id, \
           c.manager_id, c.work_location_id, c.business_unit_id, c.grade_id, c.status, \
           c.requested_by_membership_id, c.applied_at, c.applied_changes, c.cancelled_at, c.failure_code, \
           c.created_at, e.org_unit_id AS now_org_unit_id, e.position_id AS now_position_id, \
           e.manager_id AS now_manager_id, e.work_location_id AS now_work_location_id, \
           e.business_unit_id AS now_business_unit_id, e.grade_id AS now_grade_id \
         FROM employment_changes c \
         JOIN employees e ON e.tenant_id = c.tenant_id AND e.id = c.employee_id \
         WHERE c.tenant_id = $1 AND "
    };
}

/// Needs `people.employee.read`. 404 when the employee is not one of the company's.
pub async fn list(ctx: &Ctx<'_>, employee_id: Uuid) -> Result<EmploymentChangeList, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_READ).await?;
    ensure_exists(&mut tx, employee_id).await?;
    let current = placement_of(&mut tx, employee_id).await?;
    let rows = sqlx::query(concat!(
        select_changes!(),
        "c.employee_id = $2 ORDER BY c.effective_date DESC, c.created_at DESC, c.id DESC LIMIT $3"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(MAX_LISTED)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list employment changes"))?;
    let items = present(&mut tx, &rows, true).await?;
    tx.commit().await?;
    Ok(EmploymentChangeList { current, items })
}

/// The company's changes, earliest date first, optionally of one status. Needs
/// `people.employee.read`.
pub async fn page(
    ctx: &Ctx<'_>,
    status: Option<EmploymentChangeStatus>,
    page: &PageRequest,
) -> Result<EmploymentChangePage, AppError> {
    let invalid = || AppError::validation(vec![field_error("cursor", "INVALID_VALUE")]);
    let after = match page.cursor.as_deref().map(decode_cursor).transpose()? {
        Some((key, id)) => {
            let date = NaiveDate::parse_from_str(&key, "%Y%m%d").map_err(|_| invalid())?;
            Some((date, id))
        }
        None => None,
    };
    let mut tx = ctx.begin(EMPLOYEE_READ).await?;
    let rows = sqlx::query(concat!(
        select_changes!(),
        "($2::text IS NULL OR c.status = $2) \
         AND ($3::date IS NULL OR (c.effective_date, c.id) > ($3, $4)) \
         ORDER BY c.effective_date, c.id LIMIT $5"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(status.map(EmploymentChangeStatus::db_value))
    .bind(after.map(|(date, _)| date))
    .bind(after.map(|(_, id)| id))
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("page employment changes"))?;
    let items = present(&mut tx, &rows, true).await?;
    tx.commit().await?;
    let (items, page) = page_of(items, page.limit, |last| {
        let key = last.effective_date.as_naive().format("%Y%m%d").to_string();
        encode_cursor(&key, last.id)
    })?;
    Ok(EmploymentChangePage { items, page })
}

/// Enters a change: done at once (date up to today) or waiting. Needs `people.employee.write`;
/// not on the caller's own record (409 OWN_RECORD, card P8). Audited. `follows` hears of a move
/// to a work location in another time zone in the same transaction.
pub async fn create(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &EmploymentChangeInput,
    follows: &dyn ServiceDates,
) -> Result<EmploymentChange, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let today = today(&mut tx).await?;
    let effective = input.effective_date.as_naive();
    let reason = validate(input, today)?;
    if effective <= today && moves_location(&input.changes) {
        // Before any row lock, as the port asks.
        follows.before_change(&mut tx).await?;
    }
    if input
        .changes
        .iter()
        .any(|change| change.field == EmploymentField::Manager)
    {
        lock_reporting_lines(&mut tx).await?;
    }
    let state = lock_state(&mut tx, employee_id).await?;
    refuse_own_record(&mut tx, ctx.caller, employee_id).await?;
    if !state.active {
        return Err(conflict(
            "status",
            "INACTIVE",
            "The employee is not active.",
        ));
    }
    if effective < state.hire_date {
        return Err(AppError::validation(vec![field_error(
            "effective_date",
            "BEFORE_HIRE_DATE",
        )]));
    }
    check_references(&mut tx, &input.changes).await?;
    check_waiting(&mut tx, employee_id, effective, today, &input.changes).await?;
    if let Some((field, failure)) =
        refusal(&mut tx, employee_id, effective, &state, &input.changes).await?
    {
        return Err(conflict(
            &field_path(&input.changes, field),
            failure.db_value(),
            "The change cannot be made.",
        ));
    }
    let placement = if effective <= today {
        state.placement
    } else {
        expected_placement(&mut tx, employee_id, effective, state.placement).await?
    };
    let mut check = Check::default();
    for (index, change) in input.changes.iter().enumerate() {
        if placement.get(change.field) == change.value {
            check.fail(&format!("changes[{index}].value"), "NO_CHANGE");
        }
    }
    check.finish()?;

    let id = insert(
        &mut tx,
        ctx,
        employee_id,
        effective,
        &reason,
        &input.changes,
    )
    .await?;
    if effective <= today {
        let wanted = Wanted {
            id,
            employee_id,
            effective_date: effective,
            reason,
            changes: input.changes.clone(),
        };
        apply(&mut tx, &wanted, &state, follows).await?;
    } else {
        let now: DateTime<Utc> = sqlx::query_scalar("SELECT now()")
            .fetch_one(&mut *tx)
            .await
            .map_err(query_failed("read now"))?;
        ensure_schedule(&mut tx, now).await?;
    }
    let names = may_read(&mut tx, ctx).await?;
    let after = find(&mut tx, employee_id, id, names).await?;
    let actor = Actor::from_principal(&ctx.caller.principal);
    record(&mut tx, &actor, meta, CHANGE_CREATE, &after).await?;
    tx.commit().await?;
    Ok(after)
}

/// Cancels a waiting change. Needs `people.employee.write`; not on the caller's own record. 409
/// NOT_SCHEDULED when it is already decided. Audited.
pub async fn cancel(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    id: Uuid,
) -> Result<EmploymentChange, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    lock_state(&mut tx, employee_id).await?;
    refuse_own_record(&mut tx, ctx.caller, employee_id).await?;
    let before = find(&mut tx, employee_id, id, false).await?;
    let cancelled = sqlx::query(
        "UPDATE employment_changes SET status = 'CANCELLED', cancelled_at = now(), \
           cancelled_by_membership_id = $4 \
         WHERE tenant_id = $1 AND employee_id = $2 AND id = $3 AND status = 'SCHEDULED'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(id)
    .bind(ctx.caller.principal.membership_id)
    .execute(&mut *tx)
    .await
    .map_err(write_failed("cancel employment change", &[]))?;
    if cancelled.rows_affected() == 0 {
        tracing::debug!(status = before.status.db_value(), "change already decided");
        return Err(conflict(
            "status",
            "NOT_SCHEDULED",
            "Only a waiting change can be cancelled.",
        ));
    }
    let names = may_read(&mut tx, ctx).await?;
    let after = find(&mut tx, employee_id, id, names).await?;
    let actor = Actor::from_principal(&ctx.caller.principal);
    record(&mut tx, &actor, meta, CHANGE_CANCEL, &after).await?;
    tx.commit().await?;
    Ok(after)
}

// --- the job ----------------------------------------------------------------------------------------

/// What one run did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Ran {
    pub applied: u64,
    pub failed: u64,
}

/// Applies the waiting changes of the transaction's company that are due on `today`, earliest
/// first. A second run finds nothing to do. `follows` hears of a move to a work location in another
/// time zone.
pub async fn apply_due(
    tx: &mut TenantTx,
    today: NaiveDate,
    follows: &dyn ServiceDates,
) -> Result<Ran, AppError> {
    let due: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT id, employee_id FROM employment_changes \
         WHERE tenant_id = $1 AND status = 'SCHEDULED' AND effective_date <= $2 \
         ORDER BY effective_date, created_at, id LIMIT $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(today)
    .bind(MAX_DUE)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("due employment changes"))?;
    let mut ran = Ran::default();
    if due.is_empty() {
        return Ok(ran);
    }
    // Before any row lock, as the port asks (a due change may move somebody's work location).
    follows.before_change(tx).await?;
    lock_reporting_lines(tx).await?;
    for (id, employee_id) in due {
        let state = lock_state(tx, employee_id).await?;
        // Read again under the lock: it may have been cancelled meanwhile.
        let Some(wanted) = waiting(tx, employee_id, id).await? else {
            continue;
        };
        let failure = if !state.active {
            Some(EmploymentChangeFailure::EmployeeInactive)
        } else if wanted.effective_date < state.hire_date {
            Some(EmploymentChangeFailure::BeforeHireDate)
        } else {
            refusal(
                tx,
                employee_id,
                wanted.effective_date,
                &state,
                &wanted.changes,
            )
            .await?
            .map(|(_, failure)| failure)
        };
        let action = if let Some(failure) = failure {
            sqlx::query(
                "UPDATE employment_changes SET status = 'FAILED', failed_at = now(), failure_code = $3 \
                 WHERE tenant_id = $1 AND id = $2",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(id)
            .bind(failure.db_value())
            .execute(&mut **tx)
            .await
            .map_err(query_failed("fail employment change"))?;
            ran.failed += 1;
            CHANGE_FAIL
        } else {
            apply(tx, &wanted, &state, follows).await?;
            ran.applied += 1;
            CHANGE_APPLY
        };
        let after = find(tx, employee_id, id, false).await?;
        record(tx, &Actor::System, &RequestMeta::default(), action, &after).await?;
    }
    Ok(ran)
}

/// Registers the company's schedule if it does not exist yet (in the caller's transaction).
async fn ensure_schedule(tx: &mut TenantTx, now: DateTime<Utc>) -> Result<(), AppError> {
    if jobs::schedule_exists(tx, &SCHEDULE).await? {
        return Ok(());
    }
    let spec = ScheduleSpec {
        name: SCHEDULE,
        kind: APPLY_JOB,
        payload: serde_json::json!({}),
        cron: CronSchedule::saudi(CRON)?,
        retry: Retry::UpTo(3),
    };
    jobs::upsert_schedule(tx, &spec, now).await?;
    Ok(())
}

/// The [`APPLY_JOB`] handler. `follows` hears of moves to a work location in another time zone (the
/// worker passes `attendance::sheet::SheetDates`).
#[derive(Clone)]
pub struct ApplyHandler {
    pub follows: std::sync::Arc<dyn ServiceDates>,
}

impl JobHandler for ApplyHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(async move {
            let mut tx = job.begin().await?;
            let ran = run_today(&mut tx, self.follows.as_ref())
                .await
                .map_err(|error| {
                    tracing::error!(code = ?error.code, "employment changes job failed");
                    JobFailure::retry("employment changes job failed")
                })?;
            tx.commit().await?;
            tracing::info!(
                applied = ran.applied,
                failed = ran.failed,
                "employment changes job done"
            );
            Ok(())
        })
    }
}

async fn run_today(tx: &mut TenantTx, follows: &dyn ServiceDates) -> Result<Ran, AppError> {
    let today = today(tx).await?;
    apply_due(tx, today, follows).await
}

/// One of the changes is a work location.
fn moves_location(changes: &[EmploymentFieldRequest]) -> bool {
    changes
        .iter()
        .any(|change| change.field == EmploymentField::WorkLocation)
}

// --- checks -----------------------------------------------------------------------------------------

/// The trimmed reason; 400 for a bad reason, date or list of fields.
pub(crate) fn validate(
    input: &EmploymentChangeInput,
    today: NaiveDate,
) -> Result<String, AppError> {
    let mut check = Check::default();
    let reason = check.text("reason", &input.reason, 500);
    if !reason.is_empty() && reason.chars().count() < 3 {
        check.fail("reason", "INVALID_VALUE");
    }
    let latest = today.checked_add_days(Days::new(MAX_DAYS_AHEAD));
    if latest.is_none_or(|latest| input.effective_date.as_naive() > latest) {
        check.fail("effective_date", "TOO_FAR_AHEAD");
    }
    if input.changes.is_empty() {
        check.fail("changes", "REQUIRED");
    }
    for (index, change) in input.changes.iter().enumerate() {
        if input.changes[..index]
            .iter()
            .any(|earlier| earlier.field == change.field)
        {
            check.fail(&format!("changes[{index}].field"), "DUPLICATE");
        }
    }
    check.finish()?;
    Ok(reason)
}

fn field_path(changes: &[EmploymentFieldRequest], field: EmploymentField) -> String {
    let index = changes.iter().position(|change| change.field == field);
    format!("changes[{}].value", index.unwrap_or_default())
}

/// An HR person does not change his own unit or manager: it decides who approves his requests.
pub(crate) async fn refuse_own_record(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    employee_id: Uuid,
) -> Result<(), AppError> {
    let own = crate::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    if own == Some(employee_id) {
        return Err(conflict(
            "employee_id",
            "OWN_RECORD",
            "A colleague has to make this change on your own record.",
        ));
    }
    Ok(())
}

/// 400 INVALID_REFERENCE for an id that is not one of this company's records.
pub(crate) async fn check_references(
    tx: &mut TenantTx,
    changes: &[EmploymentFieldRequest],
) -> Result<(), AppError> {
    let mut check = Check::default();
    for (index, change) in changes.iter().enumerate() {
        let Some(id) = change.value else {
            continue;
        };
        let query = match change.field {
            EmploymentField::OrgUnit => sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM org_units WHERE tenant_id = $1 AND id = $2)",
            ),
            EmploymentField::Position => sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM positions WHERE tenant_id = $1 AND id = $2)",
            ),
            EmploymentField::Manager => sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM employees WHERE tenant_id = $1 AND id = $2)",
            ),
            EmploymentField::WorkLocation => sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM work_locations WHERE tenant_id = $1 AND id = $2)",
            ),
            EmploymentField::BusinessUnit => sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM business_units WHERE tenant_id = $1 AND id = $2)",
            ),
            EmploymentField::Grade => sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM grades WHERE tenant_id = $1 AND id = $2)",
            ),
        };
        let exists: bool = query
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(id)
            .fetch_one(&mut **tx)
            .await
            .map_err(query_failed("check reference"))?;
        if !exists {
            check.fail(&format!("changes[{index}].value"), "INVALID_REFERENCE");
        }
    }
    check.finish()
}

/// 409 ALREADY_WAITING when a waiting change of the same field has the same date, or is due but
/// not applied yet while this one would be applied at once (the older would overwrite it).
async fn check_waiting(
    tx: &mut TenantTx,
    employee_id: Uuid,
    effective: NaiveDate,
    today: NaiveDate,
    changes: &[EmploymentFieldRequest],
) -> Result<(), AppError> {
    for change in changes {
        let waiting: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM employment_changes \
             WHERE tenant_id = $1 AND employee_id = $2 AND status = 'SCHEDULED' AND $3 = ANY (fields) \
               AND (effective_date = $4 OR ($4 <= $5 AND effective_date <= $5)))",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(employee_id)
        .bind(change.field.db_value())
        .bind(effective)
        .bind(today)
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("check waiting changes"))?;
        if waiting {
            return Err(conflict(
                &field_path(changes, change.field),
                "ALREADY_WAITING",
                "A change of the same field is already waiting for this date.",
            ));
        }
    }
    Ok(())
}

/// The first reason why this change cannot be made now, if any. Run when it is entered and again
/// when it is applied.
async fn refusal(
    tx: &mut TenantTx,
    employee_id: Uuid,
    effective: NaiveDate,
    state: &State,
    changes: &[EmploymentFieldRequest],
) -> Result<Option<(EmploymentField, EmploymentChangeFailure)>, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    for change in changes {
        let field = change.field;
        // What was decided for a later day stays: today's value is the later one.
        let later: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM employment_events \
             WHERE tenant_id = $1 AND employee_id = $2 AND effective_date > $3 \
               AND changes @> jsonb_build_array(jsonb_build_object('field', $4::text)))",
        )
        .bind(tenant)
        .bind(employee_id)
        .bind(effective)
        .bind(field.history_name())
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("check later changes"))?;
        if later {
            return Ok(Some((field, EmploymentChangeFailure::LaterChange)));
        }
        let Some(value) = change.value else {
            continue;
        };
        if state.placement.get(field) == Some(value) {
            continue;
        }
        match field {
            EmploymentField::Manager => {
                let active: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM employees \
                     WHERE tenant_id = $1 AND id = $2 AND status = 'ACTIVE')",
                )
                .bind(tenant)
                .bind(value)
                .fetch_one(&mut **tx)
                .await
                .map_err(query_failed("check manager"))?;
                if !active {
                    return Ok(Some((field, EmploymentChangeFailure::ManagerInactive)));
                }
                // UNION (not UNION ALL) ends also when the old data already has a circle.
                let circle: bool = sqlx::query_scalar(
                    "WITH RECURSIVE above (id) AS ( \
                       SELECT $2::uuid \
                       UNION \
                       SELECT e.manager_id FROM employees e JOIN above ON above.id = e.id \
                       WHERE e.tenant_id = $1 AND e.manager_id IS NOT NULL) \
                     SELECT EXISTS (SELECT 1 FROM above WHERE id = $3)",
                )
                .bind(tenant)
                .bind(value)
                .bind(employee_id)
                .fetch_one(&mut **tx)
                .await
                .map_err(query_failed("check reporting line"))?;
                if circle {
                    return Ok(Some((field, EmploymentChangeFailure::ManagerCycle)));
                }
            }
            EmploymentField::WorkLocation => {
                let active: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM work_locations \
                     WHERE tenant_id = $1 AND id = $2 AND status = 'ACTIVE')",
                )
                .bind(tenant)
                .bind(value)
                .fetch_one(&mut **tx)
                .await
                .map_err(query_failed("check work location"))?;
                if !active {
                    return Ok(Some((field, EmploymentChangeFailure::WorkLocationArchived)));
                }
            }
            EmploymentField::BusinessUnit | EmploymentField::Grade => {
                let query = if field == EmploymentField::BusinessUnit {
                    sqlx::query_scalar(
                        "SELECT EXISTS (SELECT 1 FROM business_units \
                         WHERE tenant_id = $1 AND id = $2 AND active)",
                    )
                } else {
                    sqlx::query_scalar(
                        "SELECT EXISTS (SELECT 1 FROM grades WHERE tenant_id = $1 AND id = $2 AND active)",
                    )
                };
                let active: bool = query
                    .bind(tenant)
                    .bind(value)
                    .fetch_one(&mut **tx)
                    .await
                    .map_err(query_failed("check catalogue value"))?;
                if !active {
                    return Ok(Some((field, EmploymentChangeFailure::ValueInactive)));
                }
            }
            EmploymentField::OrgUnit | EmploymentField::Position => {}
        }
    }
    Ok(None)
}

/// Today's placement with the waiting changes up to `effective` done.
async fn expected_placement(
    tx: &mut TenantTx,
    employee_id: Uuid,
    effective: NaiveDate,
    mut placement: EmploymentPlacement,
) -> Result<EmploymentPlacement, AppError> {
    let rows = sqlx::query(
        "SELECT id, effective_date, reason, fields, org_unit_id, position_id, manager_id, work_location_id, \
           business_unit_id, grade_id \
         FROM employment_changes \
         WHERE tenant_id = $1 AND employee_id = $2 AND status = 'SCHEDULED' AND effective_date <= $3 \
         ORDER BY effective_date, created_at, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(effective)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read waiting changes"))?;
    for row in &rows {
        let wanted = requested(row).map_err(query_failed("decode waiting change"))?;
        for change in wanted {
            placement.set(change.field, change.value);
        }
    }
    Ok(placement)
}

// --- rows -------------------------------------------------------------------------------------------

/// The facts of the employee row the checks need (the row is locked).
struct State {
    active: bool,
    hire_date: NaiveDate,
    placement: EmploymentPlacement,
}

/// A change to be applied.
struct Wanted {
    id: Uuid,
    employee_id: Uuid,
    effective_date: NaiveDate,
    reason: String,
    changes: Vec<EmploymentFieldRequest>,
}

/// One manager change at a time in a company, so that two together cannot close a circle. Taken
/// before any employee row.
async fn lock_reporting_lines(tx: &mut TenantTx) -> Result<(), AppError> {
    let key = format!("people.managers.{}", tx.tenant().tenant_id.as_uuid());
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(key)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("lock reporting lines"))?;
    Ok(())
}

async fn lock_state(tx: &mut TenantTx, employee_id: Uuid) -> Result<State, AppError> {
    let row = sqlx::query(
        "SELECT status, hire_date, org_unit_id, position_id, manager_id, work_location_id, business_unit_id, \
           grade_id \
         FROM employees WHERE tenant_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("lock employee"))?
    .ok_or_else(AppError::not_found)?;
    let read = || -> Result<State, sqlx::Error> {
        let status: String = row.try_get("status")?;
        Ok(State {
            active: status == "ACTIVE",
            hire_date: row.try_get("hire_date")?,
            placement: placement(&row)?,
        })
    };
    read().map_err(query_failed("decode employee state"))
}

/// Where the employee is placed now. He is one of the tenant's employees.
pub(crate) async fn placement_of(
    tx: &mut TenantTx,
    employee_id: Uuid,
) -> Result<EmploymentPlacement, AppError> {
    let row = sqlx::query(
        "SELECT org_unit_id, position_id, manager_id, work_location_id, business_unit_id, grade_id \
         FROM employees WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read placement"))?;
    placement(&row).map_err(query_failed("decode placement"))
}

fn placement(row: &sqlx::postgres::PgRow) -> Result<EmploymentPlacement, sqlx::Error> {
    Ok(EmploymentPlacement {
        org_unit_id: row.try_get("org_unit_id")?,
        position_id: row.try_get("position_id")?,
        manager_id: row.try_get("manager_id")?,
        work_location_id: row.try_get("work_location_id")?,
        business_unit_id: row.try_get("business_unit_id")?,
        grade_id: row.try_get("grade_id")?,
    })
}

/// The fields (and new values) a stored change asks for.
fn requested(row: &sqlx::postgres::PgRow) -> Result<Vec<EmploymentFieldRequest>, sqlx::Error> {
    let fields: Vec<String> = row.try_get("fields")?;
    let values = placement(row)?;
    fields
        .iter()
        .map(|field| {
            let field = EmploymentField::from_db(field)?;
            Ok(EmploymentFieldRequest {
                field,
                value: values.get(field),
            })
        })
        .collect()
}

async fn insert(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    employee_id: Uuid,
    effective: NaiveDate,
    reason: &str,
    changes: &[EmploymentFieldRequest],
) -> Result<Uuid, AppError> {
    let mut values = EmploymentPlacement::default();
    for change in changes {
        values.set(change.field, change.value);
    }
    let fields: Vec<&str> = changes
        .iter()
        .map(|change| change.field.db_value())
        .collect();
    sqlx::query_scalar(
        "INSERT INTO employment_changes (tenant_id, employee_id, effective_date, reason, fields, \
           org_unit_id, position_id, manager_id, work_location_id, requested_by_membership_id, \
           business_unit_id, grade_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(effective)
    .bind(reason)
    .bind(fields)
    .bind(values.org_unit_id)
    .bind(values.position_id)
    .bind(values.manager_id)
    .bind(values.work_location_id)
    .bind(ctx.caller.principal.membership_id)
    .bind(values.business_unit_id)
    .bind(values.grade_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(write_failed("create employment change", &[]))
}

/// The change if it still waits.
async fn waiting(
    tx: &mut TenantTx,
    employee_id: Uuid,
    id: Uuid,
) -> Result<Option<Wanted>, AppError> {
    let row = sqlx::query(
        "SELECT effective_date, reason, fields, org_unit_id, position_id, manager_id, work_location_id, \
           business_unit_id, grade_id \
         FROM employment_changes WHERE tenant_id = $1 AND id = $2 AND status = 'SCHEDULED' FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read waiting change"))?;
    let Some(row) = row else {
        return Ok(None);
    };
    let read = || -> Result<Wanted, sqlx::Error> {
        Ok(Wanted {
            id,
            employee_id,
            effective_date: row.try_get("effective_date")?,
            reason: row.try_get("reason")?,
            changes: requested(&row)?,
        })
    };
    read()
        .map(Some)
        .map_err(query_failed("decode waiting change"))
}

/// Writes the employee row, the history lines and the APPLIED state. Values that are already in
/// place are left out; when none is left the change is APPLIED with no line in the history. A new
/// work location in another time zone: `follows` hears of his days from the effective date
/// (q709-3, q722-2).
async fn apply(
    tx: &mut TenantTx,
    wanted: &Wanted,
    state: &State,
    follows: &dyn ServiceDates,
) -> Result<(), AppError> {
    let mut after = state.placement;
    let mut done: Vec<FieldIds> = Vec::with_capacity(wanted.changes.len());
    for change in &wanted.changes {
        let before = state.placement.get(change.field);
        if before != change.value {
            after.set(change.field, change.value);
            done.push(FieldIds {
                field: change.field,
                before,
                after: change.value,
            });
        }
    }
    if !done.is_empty() {
        sqlx::query(
            "UPDATE employees SET org_unit_id = $3, position_id = $4, manager_id = $5, \
               work_location_id = $6, business_unit_id = $7, grade_id = $8 \
             WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(wanted.employee_id)
        .bind(after.org_unit_id)
        .bind(after.position_id)
        .bind(after.manager_id)
        .bind(after.work_location_id)
        .bind(after.business_unit_id)
        .bind(after.grade_id)
        .execute(&mut **tx)
        .await
        .map_err(write_failed("apply employment change", &[]))?;
    }
    if after.work_location_id != state.placement.work_location_id {
        let was = crate::work_locations::zone_of(tx, state.placement.work_location_id).await?;
        let now = crate::work_locations::zone_of(tx, after.work_location_id).await?;
        if was != now {
            let days = days_from(wanted.employee_id, wanted.effective_date);
            follows.changed(tx, days).await?;
        }
    }
    for kind in [
        EmploymentEventType::Transfer,
        EmploymentEventType::PositionChange,
        EmploymentEventType::ManagerChange,
    ] {
        let lines: Vec<FieldChange> = done
            .iter()
            .filter(|change| change.field.event_type() == kind)
            .filter_map(|done| {
                change(
                    done.field.history_name(),
                    done.before.map(|id| id.to_string()),
                    done.after.map(|id| id.to_string()),
                )
            })
            .collect();
        if !lines.is_empty() {
            events::append_for(
                tx,
                wanted.employee_id,
                kind,
                wanted.effective_date,
                &lines,
                Some((&wanted.reason, wanted.id)),
            )
            .await?;
        }
    }
    let done = serde_json::to_value(&done).map_err(|_| AppError::internal())?;
    sqlx::query(
        "UPDATE employment_changes SET status = 'APPLIED', applied_at = now(), applied_changes = $3 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(wanted.id)
    .bind(done)
    .execute(&mut **tx)
    .await
    .map_err(write_failed("mark employment change applied", &[]))?;
    Ok(())
}

/// Whether the caller may see the names behind the ids: entering a change needs the write right
/// only, and the lists of units, positions, employees, work locations, business units and grades
/// need the read right.
async fn may_read(tx: &mut TenantTx, ctx: &Ctx<'_>) -> Result<bool, AppError> {
    let caller = ctx.caller;
    let grants = caller
        .access
        .grants(tx, &caller.principal, EMPLOYEE_READ)
        .await?;
    Ok(grants.has_all())
}

async fn find(
    tx: &mut TenantTx,
    employee_id: Uuid,
    id: Uuid,
    names: bool,
) -> Result<EmploymentChange, AppError> {
    let rows = sqlx::query(concat!(
        select_changes!(),
        "c.employee_id = $2 AND c.id = $3"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find employment change"))?;
    present(tx, &rows, names)
        .await?
        .pop()
        .ok_or_else(AppError::not_found)
}

/// The rows of `select_changes!` with the names of the people in them and, with `names`, those of
/// the values.
async fn present(
    tx: &mut TenantTx,
    rows: &[sqlx::postgres::PgRow],
    names: bool,
) -> Result<Vec<EmploymentChange>, AppError> {
    let mut refs: Vec<Uuid> = Vec::with_capacity(rows.len() * 2);
    for row in rows {
        for column in ["employee_id", "requested_by_membership_id"] {
            refs.push(
                row.try_get(column)
                    .map_err(query_failed("decode employment change"))?,
            );
        }
    }
    let changes = rows
        .iter()
        .map(field_ids)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode employment change"))?;
    let mut values: Vec<(EmploymentField, Uuid)> = Vec::new();
    if names {
        values = changes
            .iter()
            .flatten()
            .flat_map(|c| {
                [c.before, c.after]
                    .into_iter()
                    .flatten()
                    .map(move |id| (c.field, id))
            })
            .collect();
        refs.extend(
            values
                .iter()
                .filter(|(field, _)| *field == EmploymentField::Manager)
                .map(|(_, id)| *id),
        );
    }
    refs.sort_unstable();
    refs.dedup();
    let people = crate::insights::refs_by_employee_or_membership(tx, &refs).await?;
    let names = value_names(tx, values, &people).await?;
    let mut items = rows
        .iter()
        .zip(changes)
        .map(|(row, changes)| to_change(row, changes, &people, &names))
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode employment change"))?;
    let ids: Vec<Uuid> = items.iter().map(|change| change.id).collect();
    let papers = crate::papers::counts(tx, CHANGE_PAPER, &ids).await?;
    for change in &mut items {
        (change.file_count, change.unusable_file_count) =
            papers.get(&change.id).copied().unwrap_or_default();
    }
    Ok(items)
}

/// The names of `values` by id; managers come from `people`. A deleted record has none.
async fn value_names(
    tx: &mut TenantTx,
    values: Vec<(EmploymentField, Uuid)>,
    people: &HashMap<Uuid, EmployeeRef>,
) -> Result<HashMap<Uuid, EmploymentValueName>, AppError> {
    let (managers, places): (Vec<_>, Vec<_>) = values
        .into_iter()
        .partition(|(field, _)| *field == EmploymentField::Manager);
    let mut names: HashMap<Uuid, EmploymentValueName> = managers
        .into_iter()
        .filter_map(|(_, id)| {
            let person = people.get(&id)?;
            let name = EmploymentValueName {
                name_ar: person.full_name_ar.clone(),
                name_en: person.full_name_en.clone(),
            };
            Some((id, name))
        })
        .collect();
    let places: Vec<Uuid> = places.into_iter().map(|(_, id)| id).collect();
    if places.is_empty() {
        return Ok(names);
    }
    let found: Vec<(Uuid, String, String)> = sqlx::query_as(
        "SELECT id, name_ar, name_en FROM org_units WHERE tenant_id = $1 AND id = ANY($2) \
         UNION ALL \
         SELECT id, title_ar, title_en FROM positions WHERE tenant_id = $1 AND id = ANY($2) \
         UNION ALL \
         SELECT id, name_ar, name_en FROM work_locations WHERE tenant_id = $1 AND id = ANY($2) \
         UNION ALL \
         SELECT id, name_ar, name_en FROM business_units WHERE tenant_id = $1 AND id = ANY($2) \
         UNION ALL \
         SELECT id, name_ar, name_en FROM grades WHERE tenant_id = $1 AND id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(places)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read names of employment changes"))?;
    names.extend(
        found
            .into_iter()
            .map(|(id, name_ar, name_en)| (id, EmploymentValueName { name_ar, name_en })),
    );
    Ok(names)
}

/// The fields of a change: as applied, else what is asked for beside today's values.
fn field_ids(row: &sqlx::postgres::PgRow) -> Result<Vec<FieldIds>, sqlx::Error> {
    let applied: Option<serde_json::Value> = row.try_get("applied_changes")?;
    if let Some(applied) = applied {
        return serde_json::from_value(applied)
            .map_err(|error| sqlx::Error::Decode(Box::new(error)));
    }
    let now = EmploymentPlacement {
        org_unit_id: row.try_get("now_org_unit_id")?,
        position_id: row.try_get("now_position_id")?,
        manager_id: row.try_get("now_manager_id")?,
        work_location_id: row.try_get("now_work_location_id")?,
        business_unit_id: row.try_get("now_business_unit_id")?,
        grade_id: row.try_get("now_grade_id")?,
    };
    Ok(requested(row)?
        .into_iter()
        .map(|change| FieldIds {
            field: change.field,
            before: now.get(change.field),
            after: change.value,
        })
        .collect())
}

/// Without its papers: [`present`] fills them.
fn to_change(
    row: &sqlx::postgres::PgRow,
    changes: Vec<FieldIds>,
    people: &HashMap<Uuid, EmployeeRef>,
    names: &HashMap<Uuid, EmploymentValueName>,
) -> Result<EmploymentChange, sqlx::Error> {
    let name = |id: Option<Uuid>| id.and_then(|id| names.get(&id).cloned());
    let employee_id: Uuid = row.try_get("employee_id")?;
    let requested_by: Uuid = row.try_get("requested_by_membership_id")?;
    let effective_date: NaiveDate = row.try_get("effective_date")?;
    let status: String = row.try_get("status")?;
    let created_at: DateTime<Utc> = row.try_get("created_at")?;
    let applied_at: Option<DateTime<Utc>> = row.try_get("applied_at")?;
    let cancelled_at: Option<DateTime<Utc>> = row.try_get("cancelled_at")?;
    let failure: Option<String> = row.try_get("failure_code")?;
    let changes = changes
        .into_iter()
        .map(|c| EmploymentFieldChange {
            field: c.field,
            before: c.before,
            before_name: name(c.before),
            after: c.after,
            after_name: name(c.after),
        })
        .collect();
    Ok(EmploymentChange {
        id: row.try_get("id")?,
        employee: people
            .get(&employee_id)
            .cloned()
            .ok_or_else(|| sqlx::Error::Decode("employee of the change is missing".into()))?,
        effective_date: CivilDate::from_naive(effective_date),
        reason: row.try_get("reason")?,
        status: EmploymentChangeStatus::from_db(&status)?,
        changes,
        requested_by: people.get(&requested_by).cloned(),
        created_at: Timestamp::from(created_at),
        applied_at: applied_at.map(Timestamp::from),
        cancelled_at: cancelled_at.map(Timestamp::from),
        failure_code: failure
            .as_deref()
            .map(EmploymentChangeFailure::from_db)
            .transpose()?,
        file_count: 0,
        unusable_file_count: 0,
    })
}

/// The reason and the names stay out of the audit log.
async fn record(
    tx: &mut TenantTx,
    actor: &Actor,
    meta: &RequestMeta,
    action: Action,
    change: &EmploymentChange,
) -> Result<(), AppError> {
    let changes: Vec<FieldIds> = change
        .changes
        .iter()
        .map(|c| FieldIds {
            field: c.field,
            before: c.before,
            after: c.after,
        })
        .collect();
    let event = AuditEvent {
        action,
        entity_type: "employment_change",
        entity_id: Some(change.id),
        before: None,
        after: Some(serde_json::json!({
            "employee_id": change.employee.id,
            "effective_date": change.effective_date,
            "status": change.status,
            "changes": changes,
            "failure_code": change.failure_code,
        })),
    };
    audit::record(tx, actor, meta, event).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(date: &str, reason: &str, fields: &[EmploymentField]) -> EmploymentChangeInput {
        EmploymentChangeInput {
            effective_date: date.parse().unwrap(),
            reason: reason.to_owned(),
            changes: fields
                .iter()
                .map(|field| EmploymentFieldRequest {
                    field: *field,
                    value: None,
                })
                .collect(),
        }
    }

    #[test]
    fn the_input_needs_a_reason_a_near_date_and_different_fields() {
        let today = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        let unit = EmploymentField::OrgUnit;
        assert_eq!(
            validate(&input("2027-06-02", " Branch opening ", &[unit]), today).unwrap(),
            "Branch opening"
        );
        assert!(validate(&input("2027-06-03", "Branch opening", &[unit]), today).is_err());
        assert!(validate(&input("2026-06-01", "ab", &[unit]), today).is_err());
        assert!(validate(&input("2026-06-01", "Branch opening", &[]), today).is_err());
        assert!(validate(&input("2026-06-01", "Branch opening", &[unit, unit]), today).is_err());
    }

    #[test]
    fn the_value_key_is_needed_and_may_be_null() {
        let parse = serde_json::from_str::<EmploymentFieldRequest>;
        assert!(parse(r#"{"field":"MANAGER","value":null}"#).is_ok());
        assert!(parse(r#"{"field":"MANAGER"}"#).is_err());
    }
}
