//! Custody assignments (card T-0124): HR hands an AVAILABLE asset to an employee (condition out, and
//! optionally the signed paper form) → the asset is ASSIGNED; the employee acknowledges receipt in
//! the app (or HR records the signed form later); HR records the return (condition in, LOST
//! included) → the asset is AVAILABLE again. An assignment is OPEN until returned; the OPEN ones are
//! the employee's outstanding custody.

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, Money, PageInfo, PageRequest, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::assets::{AssetCategory, AssetStatus};
use crate::{
    ASSIGNMENT_MANAGE, ASSIGNMENT_READ, Custody, clean_text, conflict, field_error, invalid,
    query_failed, require_on_employee,
};

pub const ASSIGNMENT_CREATED: Action = Action::new("custody.assignment.create");
pub const ASSIGNMENT_ACKNOWLEDGED: Action = Action::new("custody.assignment.acknowledge");
pub const ASSIGNMENT_RETURNED: Action = Action::new("custody.assignment.return");
const MAX_NOTE: usize = 500;
/// An assignment or return may be dated at most this many days back.
const MAX_BACKDATE_DAYS: i64 = 366;

macro_rules! assignment_columns {
    () => {
        "s.id, s.asset_id, s.employee_id, s.assigned_on, s.condition_out, s.acknowledged_at, s.acknowledged_via, \
         s.status, s.returned_on, s.condition_in, s.note, s.return_note, s.created_at, \
         a.asset_code, a.category, a.name AS asset_name, a.serial_number, a.value"
    };
}

macro_rules! asset_join {
    () => {
        " JOIN custody_assets a ON a.tenant_id = s.tenant_id AND a.id = s.asset_id"
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Condition {
    New,
    Good,
    Fair,
    Poor,
    Damaged,
    /// Only on return: the asset was not given back.
    Lost,
}

impl Condition {
    pub const fn db_value(self) -> &'static str {
        match self {
            Condition::New => "NEW",
            Condition::Good => "GOOD",
            Condition::Fair => "FAIR",
            Condition::Poor => "POOR",
            Condition::Damaged => "DAMAGED",
            Condition::Lost => "LOST",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Some(match value {
            "NEW" => Condition::New,
            "GOOD" => Condition::Good,
            "FAIR" => Condition::Fair,
            "POOR" => Condition::Poor,
            "DAMAGED" => Condition::Damaged,
            "LOST" => Condition::Lost,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AssignmentStatus {
    /// With the employee: outstanding custody.
    Open,
    Returned,
}

impl AssignmentStatus {
    pub const fn db_value(self) -> &'static str {
        match self {
            AssignmentStatus::Open => "OPEN",
            AssignmentStatus::Returned => "RETURNED",
        }
    }
}

/// How the receipt was acknowledged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AcknowledgedVia {
    /// The employee confirmed in the app.
    Employee,
    /// HR recorded the signed paper form.
    SignedForm,
}

impl AcknowledgedVia {
    const fn db_value(self) -> &'static str {
        match self {
            AcknowledgedVia::Employee => "EMPLOYEE",
            AcknowledgedVia::SignedForm => "SIGNED_FORM",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        match value {
            "EMPLOYEE" => Some(AcknowledgedVia::Employee),
            "SIGNED_FORM" => Some(AcknowledgedVia::SignedForm),
            _ => None,
        }
    }
}

/// An asset handed to an employee.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Assignment {
    pub id: Uuid,
    pub asset_id: Uuid,
    pub asset_code: String,
    pub asset_name: String,
    pub category: AssetCategory,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub serial_number: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub value: Option<Money>,
    pub employee_id: Uuid,
    pub assigned_on: CivilDate,
    pub condition_out: Condition,
    /// The signed acknowledgement of receipt.
    pub acknowledged: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub acknowledged_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub acknowledged_via: Option<AcknowledgedVia>,
    pub status: AssignmentStatus,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub returned_on: Option<CivilDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub condition_in: Option<Condition>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub note: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub return_note: Option<String>,
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AssignmentPage {
    pub items: Vec<Assignment>,
    pub page: PageInfo,
}

/// Hand an asset to an employee.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct AssignmentInput {
    pub asset_id: Uuid,
    pub employee_id: Uuid,
    /// Today or up to a year back; not after today.
    pub assigned_on: CivilDate,
    /// The condition handed over (not LOST).
    pub condition: Condition,
    /// The employee signed the paper acknowledgement form (otherwise he acknowledges in the app).
    #[serde(default)]
    pub signed_form: bool,
    /// Up to 500 characters.
    pub note: Option<String>,
}

/// Record the return of an assignment.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ReturnInput {
    /// On or after the assignment date, not after today.
    pub returned_on: CivilDate,
    /// LOST = not given back (the asset is then retired by HR).
    pub condition: Condition,
    /// Up to 500 characters.
    pub note: Option<String>,
}

/// The list filter.
#[derive(Debug, Clone, Copy, Default)]
pub struct AssignmentFilter {
    pub employee_id: Option<Uuid>,
    pub asset_id: Option<Uuid>,
    pub status: Option<AssignmentStatus>,
}

fn check_date(
    date: NaiveDate,
    today: NaiveDate,
    field: &str,
    problems: &mut Vec<kernel::FieldError>,
) {
    if date > today {
        problems.push(field_error(field, "IN_THE_FUTURE"));
    } else if (today - date).num_days() > MAX_BACKDATE_DAYS {
        problems.push(field_error(field, "TOO_FAR_BACK"));
    }
}

// --- assign -------------------------------------------------------------------------------------

/// Needs `custody.assignment.manage` on the employee. 404 unknown asset; 409 NOT_AVAILABLE (assigned
/// or retired); 422 inactive employee / bad dates. The asset becomes ASSIGNED in the same
/// transaction. Audited (no note text).
pub async fn assign(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &AssignmentInput,
) -> Result<Assignment, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee =
        require_on_employee(&mut tx, caller, ASSIGNMENT_MANAGE, input.employee_id).await?;
    let mut problems = Vec::new();
    let assigned_on = input.assigned_on.as_naive();
    check_date(assigned_on, module.today(), "assigned_on", &mut problems);
    if input.condition == Condition::Lost {
        problems.push(field_error("condition", "INVALID_VALUE"));
    }
    let note = clean_text(input.note.as_deref(), "note", MAX_NOTE, &mut problems);
    if !employee.active {
        problems.push(field_error("employee_id", "INACTIVE"));
    }
    if assigned_on < employee.hire_date {
        problems.push(field_error("assigned_on", "BEFORE_HIRE_DATE"));
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    let asset = crate::assets::lock(&mut tx, input.asset_id).await?;
    if asset.status != AssetStatus::Available {
        return Err(conflict(
            "The asset is not available (assigned or retired).",
            "asset_id",
            "NOT_AVAILABLE",
        ));
    }
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO custody_assignments (tenant_id, asset_id, employee_id, assigned_on, condition_out, \
         acknowledged_at, acknowledged_via, note) \
         VALUES ($1, $2, $3, $4, $5, CASE WHEN $6::boolean THEN now() END, CASE WHEN $6::boolean THEN $7::text END, $8) RETURNING id",
    )
    .bind(tenant)
    .bind(asset.id)
    .bind(employee.id)
    .bind(assigned_on)
    .bind(input.condition.db_value())
    .bind(input.signed_form)
    .bind(AcknowledgedVia::SignedForm.db_value())
    .bind(&note)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("insert assignment"))?;
    sqlx::query("UPDATE custody_assets SET status = 'ASSIGNED' WHERE tenant_id = $1 AND id = $2")
        .bind(tenant)
        .bind(asset.id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("mark asset assigned"))?;
    let created = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: ASSIGNMENT_CREATED,
            entity_type: "custody_assignment",
            entity_id: Some(id),
            before: None,
            after: Some(json!({
                "asset_id": asset.id, "employee_id": employee.id, "assigned_on": input.assigned_on,
                "condition_out": input.condition, "signed_form": input.signed_form,
            })),
        },
    )
    .await?;
    // CUSTODY_ASSIGNED to the employee's own user (T-0130).
    if let Some(membership) = employee.membership_id {
        let notice = alerts::Notice::new(
            alerts::NotificationKind::CustodyAssigned,
            alerts::EntityType::CustodyAssignment,
            id,
        )
        .about(Some(employee.id))
        .with(alerts::NotificationParams {
            due_date: Some(input.assigned_on),
            ..alerts::NotificationParams::default()
        });
        alerts::notify(&mut tx, &notice, &[membership]).await?;
    }
    tx.commit().await?;
    Ok(created)
}

/// An OPEN assignment nobody has acknowledged yet (daily alert scan, T-0130).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unacknowledged {
    pub assignment_id: Uuid,
    pub employee_id: Uuid,
    pub assigned_on: chrono::NaiveDate,
}

/// Every OPEN, unacknowledged assignment handed over on or before `assigned_on_or_before`, oldest
/// first (at most 1000). In the caller's transaction; no permission check (jobs).
pub async fn unacknowledged(
    tx: &mut db::TenantTx,
    assigned_on_or_before: chrono::NaiveDate,
) -> Result<Vec<Unacknowledged>, AppError> {
    let rows: Vec<(Uuid, Uuid, chrono::NaiveDate)> = sqlx::query_as(
        "SELECT id, employee_id, assigned_on FROM custody_assignments \
         WHERE tenant_id = $1 AND status = 'OPEN' AND acknowledged_at IS NULL AND assigned_on <= $2 \
         ORDER BY assigned_on, id LIMIT 1000",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(assigned_on_or_before)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list unacknowledged assignments"))?;
    Ok(rows
        .into_iter()
        .map(|(assignment_id, employee_id, assigned_on)| Unacknowledged {
            assignment_id,
            employee_id,
            assigned_on,
        })
        .collect())
}

// --- acknowledge --------------------------------------------------------------------------------

/// The employee himself (needs `custody.assignment.read`, any scope) acknowledges in the app; anyone
/// else needs `custody.assignment.manage` on the employee and records the signed paper form. 404
/// unknown; 409 ALREADY_ACKNOWLEDGED / NOT_OPEN. Audited.
pub async fn acknowledge(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<Assignment, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, ASSIGNMENT_READ).await?;
    let current = lock(&mut tx, id).await?;
    let own =
        people::directory::employee_of_membership(&mut tx, caller.principal.membership_id).await?;
    let via = if own == Some(current.employee_id) {
        AcknowledgedVia::Employee
    } else {
        require_on_employee(&mut tx, caller, ASSIGNMENT_MANAGE, current.employee_id).await?;
        AcknowledgedVia::SignedForm
    };
    if current.status != AssignmentStatus::Open {
        return Err(not_open());
    }
    if current.acknowledged {
        return Err(conflict(
            "The receipt is already acknowledged.",
            "acknowledged",
            "ALREADY_ACKNOWLEDGED",
        ));
    }
    sqlx::query(
        "UPDATE custody_assignments SET acknowledged_at = now(), acknowledged_via = $3 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(via.db_value())
    .execute(&mut *tx)
    .await
    .map_err(query_failed("acknowledge assignment"))?;
    let after = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: ASSIGNMENT_ACKNOWLEDGED,
            entity_type: "custody_assignment",
            entity_id: Some(id),
            before: Some(json!({ "acknowledged": false })),
            after: Some(json!({ "acknowledged": true, "acknowledged_via": via })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

// --- return -------------------------------------------------------------------------------------

/// Needs `custody.assignment.manage` on the employee. 404 unknown; 409 NOT_OPEN; 422 bad date. The
/// asset becomes AVAILABLE again in the same transaction (a LOST asset too: HR retires it). Audited.
pub async fn return_asset(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &ReturnInput,
) -> Result<Assignment, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, ASSIGNMENT_MANAGE).await?;
    let current = lock(&mut tx, id).await?;
    require_on_employee(&mut tx, caller, ASSIGNMENT_MANAGE, current.employee_id).await?;
    if current.status != AssignmentStatus::Open {
        return Err(not_open());
    }
    let mut problems = Vec::new();
    let returned_on = input.returned_on.as_naive();
    check_date(returned_on, module.today(), "returned_on", &mut problems);
    if returned_on < current.assigned_on.as_naive() {
        problems.push(field_error("returned_on", "BEFORE_ASSIGNED_ON"));
    }
    let note = clean_text(input.note.as_deref(), "note", MAX_NOTE, &mut problems);
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    let tenant = *tx.tenant().tenant_id.as_uuid();
    sqlx::query("SELECT id FROM custody_assets WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(tenant)
        .bind(current.asset_id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("lock asset"))?;
    sqlx::query(
        "UPDATE custody_assignments SET status = 'RETURNED', returned_on = $3, condition_in = $4, return_note = $5 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(id)
    .bind(returned_on)
    .bind(input.condition.db_value())
    .bind(&note)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("return assignment"))?;
    sqlx::query(
        "UPDATE custody_assets SET status = 'AVAILABLE' WHERE tenant_id = $1 AND id = $2 AND status = 'ASSIGNED'",
    )
    .bind(tenant)
    .bind(current.asset_id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("mark asset available"))?;
    let after = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: ASSIGNMENT_RETURNED,
            entity_type: "custody_assignment",
            entity_id: Some(id),
            before: Some(json!({ "status": current.status })),
            after: Some(json!({
                "status": after.status, "returned_on": input.returned_on, "condition_in": input.condition,
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

fn not_open() -> AppError {
    conflict("The assignment is already returned.", "status", "NOT_OPEN")
}

// --- read ---------------------------------------------------------------------------------------

/// Needs `custody.assignment.read` on the assignment's employee. 404 unknown.
pub async fn get(module: &Custody, caller: &Caller<'_>, id: Uuid) -> Result<Assignment, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, ASSIGNMENT_READ).await?;
    let found = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    require_on_employee(&mut tx, caller, ASSIGNMENT_READ, found.employee_id).await?;
    tx.commit().await?;
    Ok(found)
}

/// With `employee_id`: needs `custody.assignment.read` on that employee; without it: company-wide
/// read (scope ALL). Newest first.
pub async fn list(
    module: &Custody,
    caller: &Caller<'_>,
    filter: AssignmentFilter,
    page: &PageRequest,
) -> Result<AssignmentPage, AppError> {
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    match filter.employee_id {
        Some(employee) => {
            require_on_employee(&mut tx, caller, ASSIGNMENT_READ, employee).await?;
        }
        None => caller.require(&mut tx, ASSIGNMENT_READ).await?,
    }
    let (after_at, after_id) = after.unzip();
    let rows = sqlx::query(concat!(
        "SELECT ",
        assignment_columns!(),
        " FROM custody_assignments s",
        asset_join!(),
        " WHERE s.tenant_id = $1 \
           AND ($2::uuid IS NULL OR s.employee_id = $2) AND ($3::uuid IS NULL OR s.asset_id = $3) \
           AND ($4::text IS NULL OR s.status = $4) \
           AND ($5::timestamptz IS NULL OR (s.created_at, s.id) < ($5, $6)) \
         ORDER BY s.created_at DESC, s.id DESC LIMIT $7"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(filter.employee_id)
    .bind(filter.asset_id)
    .bind(filter.status.map(AssignmentStatus::db_value))
    .bind(after_at)
    .bind(after_id)
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list assignments"))?;
    let mut items = rows
        .iter()
        .map(to_assignment)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode assignment"))?;
    tx.commit().await?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let page = if items.len() > limit {
        items.truncate(limit);
        match items.last() {
            Some(last) => PageInfo::more(format!(
                "{}_{}",
                last.created_at.as_datetime().timestamp_micros(),
                last.id.simple()
            ))
            .map_err(|_| AppError::internal())?,
            None => PageInfo::last(),
        }
    } else {
        PageInfo::last()
    };
    Ok(AssignmentPage { items, page })
}

fn decode_cursor(cursor: &str) -> Result<(DateTime<Utc>, Uuid), AppError> {
    let bad = || invalid("cursor", "INVALID_VALUE");
    let (micros, id) = cursor.split_once('_').ok_or_else(bad)?;
    let at = DateTime::from_timestamp_micros(micros.parse().map_err(|_| bad())?).ok_or_else(bad)?;
    Ok((at, Uuid::try_parse(id).map_err(|_| bad())?))
}

/// The OPEN assignments of `employee_id`, oldest first (the clearance).
pub(crate) async fn open_of(
    tx: &mut TenantTx,
    employee_id: Uuid,
) -> Result<Vec<Assignment>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        assignment_columns!(),
        " FROM custody_assignments s",
        asset_join!(),
        " WHERE s.tenant_id = $1 AND s.employee_id = $2 \
           AND s.status = 'OPEN' ORDER BY s.assigned_on, a.asset_code"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list open assignments"))?;
    rows.iter()
        .map(to_assignment)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode assignment"))
}

pub(crate) async fn load(tx: &mut TenantTx, id: Uuid) -> Result<Option<Assignment>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        assignment_columns!(),
        " FROM custody_assignments s",
        asset_join!(),
        " WHERE s.tenant_id = $1 AND s.id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find assignment"))?;
    row.as_ref()
        .map(to_assignment)
        .transpose()
        .map_err(query_failed("decode assignment"))
}

/// The assignment, row-locked (404 unknown).
async fn lock(tx: &mut TenantTx, id: Uuid) -> Result<Assignment, AppError> {
    sqlx::query("SELECT id FROM custody_assignments WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("lock assignment"))?;
    load(tx, id).await?.ok_or_else(AppError::not_found)
}

fn to_assignment(row: &sqlx::postgres::PgRow) -> Result<Assignment, sqlx::Error> {
    let decode = |what: &'static str| sqlx::Error::Decode(what.into());
    let category: String = row.try_get("category")?;
    let condition_out: String = row.try_get("condition_out")?;
    let condition_in: Option<String> = row.try_get("condition_in")?;
    let status: String = row.try_get("status")?;
    let via: Option<String> = row.try_get("acknowledged_via")?;
    let acknowledged_at: Option<DateTime<Utc>> = row.try_get("acknowledged_at")?;
    let assigned_on: NaiveDate = row.try_get("assigned_on")?;
    let returned_on: Option<NaiveDate> = row.try_get("returned_on")?;
    let created: DateTime<Utc> = row.try_get("created_at")?;
    let value: Option<i64> = row.try_get("value")?;
    Ok(Assignment {
        id: row.try_get("id")?,
        asset_id: row.try_get("asset_id")?,
        asset_code: row.try_get("asset_code")?,
        asset_name: row.try_get("asset_name")?,
        category: AssetCategory::from_db(&category).ok_or_else(|| decode("unknown category"))?,
        serial_number: row.try_get("serial_number")?,
        value: value.map(Money::from_halalas),
        employee_id: row.try_get("employee_id")?,
        assigned_on: CivilDate::from_naive(assigned_on),
        condition_out: Condition::from_db(&condition_out)
            .ok_or_else(|| decode("unknown condition"))?,
        acknowledged: acknowledged_at.is_some(),
        acknowledged_at: acknowledged_at.map(Timestamp::from_datetime),
        acknowledged_via: via.as_deref().and_then(AcknowledgedVia::from_db),
        status: match status.as_str() {
            "OPEN" => AssignmentStatus::Open,
            "RETURNED" => AssignmentStatus::Returned,
            _ => return Err(decode("unknown status")),
        },
        returned_on: returned_on.map(CivilDate::from_naive),
        condition_in: condition_in.as_deref().and_then(Condition::from_db),
        note: row.try_get("note")?,
        return_note: row.try_get("return_note")?,
        created_at: Timestamp::from_datetime(created),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn dates_are_bounded() {
        let today = day(2026, 12, 12);
        let mut problems = Vec::new();
        check_date(today, today, "d", &mut problems);
        check_date(day(2025, 12, 12), today, "d", &mut problems);
        assert!(problems.is_empty());
        check_date(day(2026, 12, 13), today, "d", &mut problems);
        check_date(day(2025, 12, 10), today, "d", &mut problems);
        let codes: Vec<_> = problems.into_iter().map(|p| p.code).collect();
        assert_eq!(codes, vec!["IN_THE_FUTURE", "TOO_FAR_BACK"]);
    }

    #[test]
    fn conditions_round_trip() {
        for condition in [
            Condition::New,
            Condition::Good,
            Condition::Fair,
            Condition::Poor,
            Condition::Damaged,
            Condition::Lost,
        ] {
            assert_eq!(Condition::from_db(condition.db_value()), Some(condition));
        }
    }
}
