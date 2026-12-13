//! Delegations (spec §3, §10; design delta D7): member X lets member Y decide X's approval steps
//! between two civil dates (Saudi time, both inclusive), for one request type or all. Delegation
//! SHARES authority (X can still act), is not transitive, and never lets anyone decide his own
//! request. Create / revoke are audited; there is no delete.

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, EmployeeRef, PageInfo, PageRequest, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::{
    Approvals, DELEGATION_MANAGE, DELEGATION_MANAGE_OWN, conflict, cursor, field_error, org,
    query_failed,
};

pub const DELEGATION_CREATE: Action = Action::new("approvals.delegation.create");
pub const DELEGATION_REVOKE: Action = Action::new("approvals.delegation.revoke");
const ENTITY_TYPE: &str = "approval_delegation";
const MAX_DAYS: i64 = 366;

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct DelegationInput {
    /// Whose approvals are delegated; omit for yourself (anyone else needs
    /// `approvals.delegation.manage`).
    pub from_membership_id: Option<Uuid>,
    pub to_membership_id: Uuid,
    /// Omit for every request type.
    pub request_type_id: Option<Uuid>,
    pub starts_on: CivilDate,
    /// Inclusive; at most 366 days after `starts_on`.
    pub ends_on: CivilDate,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Delegation {
    pub id: Uuid,
    pub from_membership_id: Uuid,
    pub to_membership_id: Uuid,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub request_type_id: Option<Uuid>,
    pub starts_on: CivilDate,
    pub ends_on: CivilDate,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub revoked_at: Option<Timestamp>,
    pub created_by_membership_id: Uuid,
    pub created_at: Timestamp,
    /// The delegating person's employee record (T-0140); null when none.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub from_employee: Option<EmployeeRef>,
    /// The delegate's employee record (T-0140); null when none.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub to_employee: Option<EmployeeRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DelegationPage {
    pub items: Vec<Delegation>,
    pub page: PageInfo,
}

macro_rules! delegation_columns {
    () => {
        "id, from_membership_id, to_membership_id, request_type_id, starts_on, ends_on, revoked_at, \
         created_by_membership_id, created_at"
    };
}

/// Needs `approvals.delegation.manage_own` for yourself, `approvals.delegation.manage` for anyone.
pub async fn create(
    engine: &Approvals,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &DelegationInput,
) -> Result<Delegation, AppError> {
    let me = caller.principal.membership_id;
    let from = input.from_membership_id.unwrap_or(me);
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    crate::require_module_access(&mut tx, caller).await?;
    if from == me {
        caller.grants(&mut tx, DELEGATION_MANAGE_OWN).await?;
    } else {
        caller.require(&mut tx, DELEGATION_MANAGE).await?;
    }
    let (starts_on, ends_on) = (input.starts_on.as_naive(), input.ends_on.as_naive());
    let mut problems = Vec::new();
    if from == input.to_membership_id {
        problems.push(field_error("to_membership_id", "SAME_AS_FROM"));
    } else if !org::is_active_member(&mut tx, input.to_membership_id).await? {
        problems.push(field_error("to_membership_id", "NOT_FOUND"));
    }
    if from != me && !org::is_active_member(&mut tx, from).await? {
        problems.push(field_error("from_membership_id", "NOT_FOUND"));
    }
    if ends_on < starts_on || (ends_on - starts_on).num_days() > MAX_DAYS {
        problems.push(field_error("ends_on", "OUT_OF_RANGE"));
    }
    if let Some(type_id) = input.request_type_id
        && crate::config::find_type(&mut tx, type_id).await?.is_none()
    {
        problems.push(field_error("request_type_id", "NOT_FOUND"));
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    let row = sqlx::query(concat!(
        "INSERT INTO approval_delegations (tenant_id, from_membership_id, to_membership_id, request_type_id, \
         starts_on, ends_on, created_by_membership_id) VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING ",
        delegation_columns!()
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(from)
    .bind(input.to_membership_id)
    .bind(input.request_type_id)
    .bind(starts_on)
    .bind(ends_on)
    .bind(me)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("insert delegation"))?;
    let mut delegation = to_delegation(&row)?;
    record(&mut tx, caller, meta, DELEGATION_CREATE, &delegation).await?;
    crate::names::fill_delegations(engine, &mut tx, std::slice::from_mut(&mut delegation)).await?;
    tx.commit().await?;
    Ok(delegation)
}

/// Delegations from or to the caller, newest first.
pub async fn list_mine(
    engine: &Approvals,
    caller: &Caller<'_>,
    page: &PageRequest,
) -> Result<DelegationPage, AppError> {
    let after = page.cursor.as_deref().map(cursor::decode).transpose()?;
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    crate::require_module_access(&mut tx, caller).await?;
    let rows = sqlx::query(concat!(
        "SELECT ",
        delegation_columns!(),
        " FROM approval_delegations WHERE tenant_id = $1 \
            AND (from_membership_id = $2 OR to_membership_id = $2) \
            AND ($3::timestamptz IS NULL OR (created_at, id) < ($3, $4)) \
          ORDER BY created_at DESC, id DESC LIMIT $5"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(caller.principal.membership_id)
    .bind(after.map(|(at, _)| at))
    .bind(after.map(|(_, id)| id))
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list delegations"))?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let has_more = rows.len() > limit;
    let mut items = rows
        .iter()
        .take(limit)
        .map(to_delegation)
        .collect::<Result<Vec<_>, _>>()?;
    crate::names::fill_delegations(engine, &mut tx, &mut items).await?;
    tx.commit().await?;
    let last = items
        .last()
        .map(|item| (item.created_at.as_datetime(), item.id));
    Ok(DelegationPage {
        page: cursor::page_info(has_more, last)?,
        items,
    })
}

/// The delegator (or its creator) revokes with `manage_own`; anyone else needs `manage`.
pub async fn revoke(
    engine: &Approvals,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<Delegation, AppError> {
    let me = caller.principal.membership_id;
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    crate::require_module_access(&mut tx, caller).await?;
    let current = sqlx::query(concat!(
        "SELECT ",
        delegation_columns!(),
        " FROM approval_delegations WHERE tenant_id = $1 AND id = $2 FOR UPDATE"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("find delegation"))?
    .as_ref()
    .map(to_delegation)
    .transpose()?
    .ok_or_else(AppError::not_found)?;
    if current.from_membership_id == me || current.created_by_membership_id == me {
        caller.grants(&mut tx, DELEGATION_MANAGE_OWN).await?;
    } else {
        caller.require(&mut tx, DELEGATION_MANAGE).await?;
    }
    if current.revoked_at.is_some() {
        return Err(conflict("This delegation is already revoked."));
    }
    let row = sqlx::query(concat!(
        "UPDATE approval_delegations SET revoked_at = $3 WHERE tenant_id = $1 AND id = $2 RETURNING ",
        delegation_columns!()
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(engine.now())
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("revoke delegation"))?;
    let mut revoked = to_delegation(&row)?;
    record(&mut tx, caller, meta, DELEGATION_REVOKE, &revoked).await?;
    crate::names::fill_delegations(engine, &mut tx, std::slice::from_mut(&mut revoked)).await?;
    tx.commit().await?;
    Ok(revoked)
}

async fn record(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    action: Action,
    delegation: &Delegation,
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: ENTITY_TYPE,
            entity_id: Some(delegation.id),
            before: None,
            after: Some(json!({
                "from_membership_id": delegation.from_membership_id,
                "to_membership_id": delegation.to_membership_id,
                "request_type_id": delegation.request_type_id,
                "starts_on": delegation.starts_on,
                "ends_on": delegation.ends_on,
                "revoked": delegation.revoked_at.is_some(),
            })),
        },
    )
    .await
    .map(|_| ())
}

fn to_delegation(row: &sqlx::postgres::PgRow) -> Result<Delegation, AppError> {
    let read = || -> Result<Delegation, sqlx::Error> {
        let starts_on: NaiveDate = row.try_get("starts_on")?;
        let ends_on: NaiveDate = row.try_get("ends_on")?;
        let revoked_at: Option<DateTime<Utc>> = row.try_get("revoked_at")?;
        let created_at: DateTime<Utc> = row.try_get("created_at")?;
        Ok(Delegation {
            id: row.try_get("id")?,
            from_membership_id: row.try_get("from_membership_id")?,
            to_membership_id: row.try_get("to_membership_id")?,
            request_type_id: row.try_get("request_type_id")?,
            starts_on: CivilDate::from_naive(starts_on),
            ends_on: CivilDate::from_naive(ends_on),
            revoked_at: revoked_at.map(Timestamp::from),
            created_by_membership_id: row.try_get("created_by_membership_id")?,
            created_at: Timestamp::from(created_at),
            from_employee: None,
            to_employee: None,
        })
    };
    read().map_err(query_failed("read delegation"))
}
