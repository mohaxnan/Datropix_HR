//! Saved views of the employee list (card T-0239): a person keeps a set of columns, filters and a
//! sort under a name. A view is the person's own; one holding `people.employee.write` for the whole
//! company (the right that changes the company's people configuration: groups, fields) may share
//! it with the company. A view never widens what anyone reads: it is applied through the list with
//! the reader's own reach and rights.
//!
//! Rights: reading and keeping one's own views needs `people.employee.read` at any scope. Another
//! person's private view does not exist for the caller (404); a shared view of another person is
//! read-only (403 on a change). Every change names the version the person saw (409 STALE_VERSION).
//! Audited with codes and the names of the filters used, never their values. A search text is never
//! stored (`filters.q` NOT_ALLOWED): it may be a name or an identity number.

use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Utc};
use db::TenantTx;
use kernel::{AppError, ErrorCode, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::common::{Check, field_error, query_failed, write_failed};
use crate::employee_list::{EmployeeListParams, EmployeeSort, columns_of};
use crate::{Ctx, EMPLOYEE_READ, EMPLOYEE_WRITE};

pub const VIEW_CREATE: Action = Action::new("people.list_view.create");
pub const VIEW_UPDATE: Action = Action::new("people.list_view.update");
pub const VIEW_DELETE: Action = Action::new("people.list_view.delete");

/// Views one person keeps.
const MAX_VIEWS: i64 = 50;
/// Columns in one view.
const MAX_COLUMNS: usize = 60;
/// Constraint-name fragment → API field.
const FIELDS: &[(&str, &str)] = &[("employee_list_views_name", "name")];

/// The order a view asks for: a column code of the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct EmployeeViewSort {
    /// A column code of the list that can sort (as `sort` of `listEmployees`).
    pub column: String,
    #[serde(default)]
    pub descending: bool,
}

/// The writable fields of a view (create and full replace).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct EmployeeViewInput {
    /// 1–100 characters; unique among the person's own views.
    pub name: String,
    /// Shown to the whole company: needs `people.employee.write` for the whole company.
    #[serde(default)]
    pub shared: bool,
    /// Column codes of the list, in order (≤ 60, each once).
    #[serde(default)]
    pub columns: Vec<String>,
    /// The list's filters, with the names of its query parameters; never `q`.
    #[serde(default)]
    pub filters: EmployeeListParams,
    #[serde(default)]
    pub sort: Option<EmployeeViewSort>,
}

/// A saved view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeView {
    pub id: Uuid,
    pub name: String,
    pub shared: bool,
    pub columns: Vec<String>,
    pub filters: EmployeeListParams,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub sort: Option<EmployeeViewSort>,
    /// The caller's own view: he may change and delete it.
    pub mine: bool,
    /// +1 on every change; a change or a delete names the version the person saw.
    pub version: i32,
    pub updated_at: Timestamp,
}

/// The caller's own views, then those shared with the company, each by name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeViewList {
    pub items: Vec<EmployeeView>,
}

/// Needs `people.employee.read` at any scope.
pub async fn list(ctx: &Ctx<'_>) -> Result<EmployeeViewList, AppError> {
    let mut tx = begin_reader(ctx).await?;
    let items = read(&mut tx, ctx, None).await?;
    tx.commit().await?;
    Ok(EmployeeViewList { items })
}

/// Needs `people.employee.read` at any scope (a shared view: `people.employee.write` for the whole
/// company, 403 otherwise). 400 on the fields (`filters.<name>` as the list answers it, `filters.q`
/// NOT_ALLOWED, `columns` / `sort.column` INVALID_VALUE or DUPLICATE, `name` TOO_MANY above 50
/// views); 409 `name` DUPLICATE. Audited.
pub async fn create(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    input: &EmployeeViewInput,
) -> Result<EmployeeView, AppError> {
    let mut tx = begin_reader(ctx).await?;
    let input = checked(input)?;
    if input.shared {
        ctx.caller.require(&mut tx, EMPLOYEE_WRITE).await?;
    }
    let owner = ctx.caller.principal.membership_id;
    let kept: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM employee_list_views WHERE tenant_id = $1 AND owner_membership_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(owner)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("count list views"))?;
    if kept >= MAX_VIEWS {
        return Err(AppError::validation(vec![field_error("name", "TOO_MANY")]));
    }
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO employee_list_views (tenant_id, owner_membership_id, name, shared, columns, filters, \
           sort_column, sort_descending) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(owner)
    .bind(&input.name)
    .bind(input.shared)
    .bind(&input.columns)
    .bind(filters_json(&input.filters)?)
    .bind(input.sort.as_ref().map(|sort| sort.column.clone()))
    .bind(input.sort.as_ref().is_some_and(|sort| sort.descending))
    .fetch_one(&mut *tx)
    .await
    .map_err(write_failed("create list view", FIELDS))?;
    record(
        &mut tx,
        ctx,
        meta,
        VIEW_CREATE,
        id,
        (None, Some(snapshot(&input))),
    )
    .await?;
    let view = one(&mut tx, ctx, id).await?;
    tx.commit().await?;
    Ok(view)
}

/// Replaces every field of the caller's own view. Needs `people.employee.read` at any scope
/// (sharing as [`create`]). 404 unknown view (also another person's private one); 403 another
/// person's shared view; 409 `expected_version` STALE_VERSION; otherwise as [`create`]. The same
/// values again change nothing. Audited.
pub async fn update(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    id: Uuid,
    expected_version: i32,
    input: &EmployeeViewInput,
) -> Result<EmployeeView, AppError> {
    let mut tx = begin_reader(ctx).await?;
    let before = lock_own(&mut tx, ctx, id, expected_version).await?;
    let input = checked(input)?;
    if input.shared && !before.shared {
        ctx.caller.require(&mut tx, EMPLOYEE_WRITE).await?;
    }
    if snapshot(&before) != snapshot(&input) {
        sqlx::query(
            "UPDATE employee_list_views SET name = $3, shared = $4, columns = $5, filters = $6, \
               sort_column = $7, sort_descending = $8, version = version + 1 \
             WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .bind(&input.name)
        .bind(input.shared)
        .bind(&input.columns)
        .bind(filters_json(&input.filters)?)
        .bind(input.sort.as_ref().map(|sort| sort.column.clone()))
        .bind(input.sort.as_ref().is_some_and(|sort| sort.descending))
        .execute(&mut *tx)
        .await
        .map_err(write_failed("update list view", FIELDS))?;
        let values = (Some(snapshot(&before)), Some(snapshot(&input)));
        record(&mut tx, ctx, meta, VIEW_UPDATE, id, values).await?;
    }
    let view = one(&mut tx, ctx, id).await?;
    tx.commit().await?;
    Ok(view)
}

/// Deletes the caller's own view. 404 / 403 / 409 as [`update`]. Audited.
pub async fn delete(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    id: Uuid,
    expected_version: i32,
) -> Result<(), AppError> {
    let mut tx = begin_reader(ctx).await?;
    let before = lock_own(&mut tx, ctx, id, expected_version).await?;
    sqlx::query("DELETE FROM employee_list_views WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(write_failed("delete list view", &[]))?;
    record(
        &mut tx,
        ctx,
        meta,
        VIEW_DELETE,
        id,
        (Some(snapshot(&before)), None),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// The caller's tenant transaction after `people.employee.read` at any scope (403 without it).
async fn begin_reader(ctx: &Ctx<'_>) -> Result<TenantTx, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    ctx.caller.grants(&mut tx, EMPLOYEE_READ).await?;
    Ok(tx)
}

/// Trimmed input, or 400 with the problem.
fn checked(input: &EmployeeViewInput) -> Result<EmployeeViewInput, AppError> {
    let mut check = Check::default();
    let name = check.text("name", &input.name, 100);
    if input.columns.len() > MAX_COLUMNS {
        check.fail("columns", "TOO_MANY");
    }
    if input.filters.q.is_some() {
        check.fail("filters.q", "NOT_ALLOWED");
    }
    if let Some(sort) = &input.sort
        && EmployeeSort::parse("sort.column", Some(&sort.column), sort.descending).is_err()
    {
        check.fail("sort.column", "INVALID_VALUE");
    }
    check.finish()?;
    columns_of("columns", &input.columns)?;
    // The filters must be ones the list accepts: the same reading and checks, field paths under
    // `filters.`.
    let in_filters = |mut error: AppError| {
        for detail in &mut error.details {
            detail.field = format!("filters.{}", detail.field);
        }
        error
    };
    let filter = input
        .filters
        .clone()
        .into_filter(None)
        .map_err(in_filters)?;
    filter.validate().map_err(in_filters)?;
    Ok(EmployeeViewInput {
        name,
        shared: input.shared,
        columns: input.columns.clone(),
        filters: input.filters.clone(),
        // The code as the registry writes it (the input may carry spaces).
        sort: input.sort.as_ref().map(|sort| EmployeeViewSort {
            column: sort.column.trim().to_owned(),
            descending: sort.descending,
        }),
    })
}

fn filters_json(filters: &EmployeeListParams) -> Result<serde_json::Value, AppError> {
    serde_json::to_value(filters).map_err(|_| AppError::internal())
}

/// 404 unless the view is the caller's own or shared; 403 a shared view of another person; 409
/// STALE_VERSION. The row stays locked until the transaction ends. The stored view as input.
async fn lock_own(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    id: Uuid,
    expected_version: i32,
) -> Result<EmployeeViewInput, AppError> {
    let row = sqlx::query(
        "SELECT owner_membership_id, version FROM employee_list_views \
         WHERE tenant_id = $1 AND id = $2 AND (owner_membership_id = $3 OR shared) FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(ctx.caller.principal.membership_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("lock list view"))?
    .ok_or_else(AppError::not_found)?;
    let owner: Uuid = row
        .try_get("owner_membership_id")
        .map_err(query_failed("read list view"))?;
    let version: i32 = row
        .try_get("version")
        .map_err(query_failed("read list view"))?;
    if owner != ctx.caller.principal.membership_id {
        return Err(AppError::new(
            ErrorCode::Forbidden,
            "You do not have permission to do this.",
        ));
    }
    if version != expected_version {
        return Err(AppError {
            code: ErrorCode::Conflict,
            message: "This view was changed since you read it. Read it again.".to_owned(),
            details: vec![field_error("expected_version", "STALE_VERSION")],
        });
    }
    let view = one(tx, ctx, id).await?;
    Ok(EmployeeViewInput {
        name: view.name,
        shared: view.shared,
        columns: view.columns,
        filters: view.filters,
        sort: view.sort,
    })
}

async fn one(tx: &mut TenantTx, ctx: &Ctx<'_>, id: Uuid) -> Result<EmployeeView, AppError> {
    read(tx, ctx, Some(id))
        .await?
        .pop()
        .ok_or_else(AppError::not_found)
}

/// The caller's own views and the shared ones (or just `only`), own first, each by name.
async fn read(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    only: Option<Uuid>,
) -> Result<Vec<EmployeeView>, AppError> {
    let me = ctx.caller.principal.membership_id;
    let rows = sqlx::query(
        "SELECT id, owner_membership_id, name, shared, columns, filters, sort_column, sort_descending, \
           version, updated_at \
         FROM employee_list_views \
         WHERE tenant_id = $1 AND (owner_membership_id = $2 OR shared) AND ($3::uuid IS NULL OR id = $3) \
         ORDER BY owner_membership_id <> $2, lower(name), id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(me)
    .bind(only)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read list views"))?;
    rows.iter()
        .map(|row| -> Result<EmployeeView, AppError> {
            let read_failed = query_failed("read list view");
            let filters: serde_json::Value = row.try_get("filters").map_err(read_failed)?;
            let filters: EmployeeListParams = serde_json::from_value(filters).map_err(|_| {
                tracing::error!("stored employee list view filters do not parse");
                AppError::internal()
            })?;
            let get = |error| query_failed("read list view")(error);
            let owner: Uuid = row.try_get("owner_membership_id").map_err(get)?;
            let sort_column: Option<String> = row.try_get("sort_column").map_err(get)?;
            let descending: bool = row.try_get("sort_descending").map_err(get)?;
            let updated_at: DateTime<Utc> = row.try_get("updated_at").map_err(get)?;
            Ok(EmployeeView {
                id: row.try_get("id").map_err(get)?,
                name: row.try_get("name").map_err(get)?,
                shared: row.try_get("shared").map_err(get)?,
                columns: row.try_get("columns").map_err(get)?,
                filters,
                sort: sort_column.map(|column| EmployeeViewSort { column, descending }),
                mine: owner == me,
                version: row.try_get("version").map_err(get)?,
                updated_at: Timestamp::from(updated_at),
            })
        })
        .collect()
}

/// Codes and the names of the filters used, never their values (a filter may name a person).
fn snapshot(input: &EmployeeViewInput) -> serde_json::Value {
    let used: Vec<String> = match serde_json::to_value(&input.filters) {
        Ok(serde_json::Value::Object(map)) => map.keys().cloned().collect(),
        _ => Vec::new(),
    };
    json!({
        "name": input.name,
        "shared": input.shared,
        "columns": input.columns,
        "filters_used": used,
        "sort": input.sort.as_ref().map(|sort| json!({"column": sort.column, "descending": sort.descending})),
    })
}

async fn record(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    action: Action,
    id: Uuid,
    (before, after): (Option<serde_json::Value>, Option<serde_json::Value>),
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(&ctx.caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: "employee_list_view",
            entity_id: Some(id),
            before,
            after,
        },
    )
    .await?;
    Ok(())
}
