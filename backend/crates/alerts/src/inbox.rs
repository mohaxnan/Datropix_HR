//! The reader side: YOUR notifications only. Every call first checks `alerts.notification.read_own`
//! (every default role holds it; a member without a role or a suspended one is refused), then
//! every query filters by the caller's own membership (`recipient_membership_id =
//! principal.membership_id`) inside his tenant transaction (RLS): another user's notification is
//! indistinguishable from an unknown id (404). Order: unread first, then newest first; cursor
//! `<u|r>_<created micros>_<id>`.

use std::collections::{BTreeMap, HashMap};

use access::Caller;
use chrono::{DateTime, Utc};
use db::TenantTx;
use kernel::{AppError, PageInfo, PageRequest, Timestamp};
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

use crate::kinds::{EntityType, NotificationKind, NotificationParams};
use crate::{
    Alerts, NOTIFICATION_READ_OWN, NotificationEmployee, NotificationLegalEntity,
    NotificationMessage, invalid, query_failed,
};

/// One notification as its recipient sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Notification {
    pub id: Uuid,
    pub kind: NotificationKind,
    pub entity_type: EntityType,
    /// The record the notification is about (opening it checks your permission again).
    pub entity_id: Uuid,
    /// The employee it is about; null when there is none (or he no longer exists).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee: Option<NotificationEmployee>,
    /// The legal entity it is about (a payroll run, T-0191); left out when there is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legal_entity: Option<NotificationLegalEntity>,
    /// Who did it (APPROVAL_STEP_TAKEN, T-0206); left out when he has no employee record or the
    /// notification does not say.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor: Option<NotificationEmployee>,
    /// Who got the step instead (APPROVAL_STEP_TAKEN with HANDED_OVER); left out as `actor`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub given_to: Option<NotificationEmployee>,
    /// What the company wrote for it (REQUEST_APPROVED from an action of the approval path, T-0236): show it under the
    /// sentence. Left out when it wrote nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<NotificationMessage>,
    pub params: NotificationParams,
    pub read: bool,
    pub created_at: Timestamp,
}

/// A page of notifications, unread first, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct NotificationPage {
    pub items: Vec<Notification>,
    pub page: PageInfo,
}

/// The bell badge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct NotificationUnreadCount {
    #[cfg_attr(feature = "openapi", schema(minimum = 0))]
    pub unread: i64,
}

/// List filter.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NotificationFilter {
    /// Only notifications the reader has not read yet.
    pub unread_only: bool,
}

/// The position after which the next page starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Cursor {
    unread: bool,
    created_at: DateTime<Utc>,
    id: Uuid,
}

type Row = (
    Uuid,
    String,
    String,
    Uuid,
    Option<Uuid>,
    Value,
    bool,
    DateTime<Utc>,
);

/// Your notifications, unread first, then newest first.
pub async fn list(
    alerts: &Alerts,
    caller: &Caller<'_>,
    filter: NotificationFilter,
    page: &PageRequest,
) -> Result<NotificationPage, AppError> {
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let mut tx = alerts
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, NOTIFICATION_READ_OWN).await?;
    // Sort key: (unread DESC, created_at DESC, id DESC). "After the cursor" = a smaller key.
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, kind, entity_type, entity_id, employee_id, params, (read_at IS NULL) AS unread, created_at \
         FROM notifications \
         WHERE tenant_id = $1 AND recipient_membership_id = $2 \
           AND (NOT $3 OR read_at IS NULL) \
           AND ($4::boolean IS NULL OR ((read_at IS NULL), created_at, id) < ($4, $5, $6)) \
         ORDER BY (read_at IS NULL) DESC, created_at DESC, id DESC LIMIT $7",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(caller.principal.membership_id)
    .bind(filter.unread_only)
    .bind(after.map(|cursor| cursor.unread))
    .bind(after.map(|cursor| cursor.created_at))
    .bind(after.map(|cursor| cursor.id))
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list notifications"))?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let has_more = rows.len() > limit;
    let rows: Vec<Row> = rows.into_iter().take(limit).collect();
    let employee_ids: Vec<Uuid> = rows
        .iter()
        .flat_map(|row| {
            let named = |key: &str| {
                let id = row.5.get(key)?.as_str()?;
                Uuid::try_parse(id).ok()
            };
            [
                row.4,
                named("actor_employee_id"),
                named("given_to_employee_id"),
            ]
        })
        .flatten()
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let employees: BTreeMap<Uuid, NotificationEmployee> = if employee_ids.is_empty() {
        BTreeMap::new()
    } else {
        alerts
            .names
            .names(&mut tx, &employee_ids)
            .await?
            .into_iter()
            .map(|employee| (employee.id, employee))
            .collect()
    };
    let about_entity = |row: &Row| row.5.get("legal_entity_id").is_some();
    let entities: BTreeMap<Uuid, NotificationLegalEntity> = if rows.iter().any(about_entity) {
        tenancy::legal_entities::names(&mut tx)
            .await?
            .into_iter()
            .map(|(id, name_ar, name_en)| {
                let entity = NotificationLegalEntity {
                    id,
                    name_ar,
                    name_en,
                };
                (id, entity)
            })
            .collect()
    } else {
        BTreeMap::new()
    };
    let message_of = |entity_id: Uuid, params: &Value| {
        let no = params.get("message_no")?.as_i64()?;
        Some((entity_id, i32::try_from(no).ok()?))
    };
    let wanted: Vec<(Uuid, i32)> = rows
        .iter()
        .filter_map(|row| message_of(row.3, &row.5))
        .collect();
    let messages = if wanted.is_empty() {
        HashMap::new()
    } else {
        alerts.texts.texts(&mut tx, &wanted).await?
    };
    tx.commit().await?;

    let mut items = Vec::with_capacity(rows.len());
    let mut last = None;
    for (id, kind, entity_type, entity_id, employee_id, params, unread, created_at) in rows {
        let (Some(kind), Some(entity_type)) = (
            NotificationKind::from_db(&kind),
            EntityType::from_db(&entity_type),
        ) else {
            tracing::error!("unknown notification kind or entity type in the database");
            return Err(AppError::internal());
        };
        last = Some(Cursor {
            unread,
            created_at,
            id,
        });
        let message = message_of(entity_id, &params).and_then(|key| messages.get(&key).cloned());
        let params = NotificationParams::from_db(params);
        items.push(Notification {
            id,
            kind,
            entity_type,
            entity_id,
            employee: employee_id.and_then(|id| employees.get(&id).cloned()),
            legal_entity: params
                .legal_entity_id
                .and_then(|id| entities.get(&id).cloned()),
            actor: params
                .actor_employee_id
                .and_then(|id| employees.get(&id).cloned()),
            given_to: params
                .given_to_employee_id
                .and_then(|id| employees.get(&id).cloned()),
            message,
            params,
            read: !unread,
            created_at: Timestamp::from(created_at),
        });
    }
    let page = match last {
        Some(cursor) if has_more => {
            PageInfo::more(encode_cursor(&cursor)).map_err(|_| AppError::internal())?
        }
        _ => PageInfo::last(),
    };
    Ok(NotificationPage { items, page })
}

/// How many of your notifications are unread.
pub async fn unread_count(
    alerts: &Alerts,
    caller: &Caller<'_>,
) -> Result<NotificationUnreadCount, AppError> {
    let mut tx = alerts
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, NOTIFICATION_READ_OWN).await?;
    let unread: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications \
         WHERE tenant_id = $1 AND recipient_membership_id = $2 AND read_at IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(caller.principal.membership_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("count unread notifications"))?;
    tx.commit().await?;
    Ok(NotificationUnreadCount { unread })
}

/// The unread count of `membership_id` in the caller's transaction (the Today board shows the
/// bell's number, card T-0140; no permission check: a user may always count his own).
pub async fn unread_of(tx: &mut TenantTx, membership_id: Uuid) -> Result<i64, AppError> {
    sqlx::query_scalar(
        "SELECT count(*) FROM notifications \
         WHERE tenant_id = $1 AND recipient_membership_id = $2 AND read_at IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(membership_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("count unread notifications"))
}

/// Marks one of your notifications read. 404 when it is unknown OR not yours. Idempotent.
pub async fn mark_read(
    alerts: &Alerts,
    caller: &Caller<'_>,
    notification_id: Uuid,
) -> Result<(), AppError> {
    let mut tx = alerts
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, NOTIFICATION_READ_OWN).await?;
    let found: Option<Uuid> = sqlx::query_scalar(
        "UPDATE notifications SET read_at = coalesce(read_at, $4) \
         WHERE tenant_id = $1 AND recipient_membership_id = $2 AND id = $3 RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(caller.principal.membership_id)
    .bind(notification_id)
    .bind(alerts.now())
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("mark notification read"))?;
    if found.is_none() {
        return Err(AppError::not_found());
    }
    tx.commit().await?;
    Ok(())
}

/// Marks every one of your unread notifications read. Returns how many changed. Idempotent.
pub async fn mark_all_read(alerts: &Alerts, caller: &Caller<'_>) -> Result<u64, AppError> {
    let mut tx = alerts
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, NOTIFICATION_READ_OWN).await?;
    let changed = sqlx::query(
        "UPDATE notifications SET read_at = $3 \
         WHERE tenant_id = $1 AND recipient_membership_id = $2 AND read_at IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(caller.principal.membership_id)
    .bind(alerts.now())
    .execute(&mut *tx)
    .await
    .map_err(query_failed("mark all notifications read"))?
    .rows_affected();
    tx.commit().await?;
    Ok(changed)
}

fn encode_cursor(cursor: &Cursor) -> String {
    format!(
        "{}_{}_{}",
        if cursor.unread { 'u' } else { 'r' },
        cursor.created_at.timestamp_micros(),
        cursor.id.simple()
    )
}

fn decode_cursor(cursor: &str) -> Result<Cursor, AppError> {
    let bad = || invalid("cursor", "INVALID_VALUE");
    let mut parts = cursor.splitn(3, '_');
    let (Some(state), Some(micros), Some(id)) = (parts.next(), parts.next(), parts.next()) else {
        return Err(bad());
    };
    let unread = match state {
        "u" => true,
        "r" => false,
        _ => return Err(bad()),
    };
    let micros: i64 = micros.parse().map_err(|_| bad())?;
    let created_at = DateTime::<Utc>::from_timestamp_micros(micros).ok_or_else(bad)?;
    Ok(Cursor {
        unread,
        created_at,
        id: Uuid::try_parse(id).map_err(|_| bad())?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursors_round_trip_and_reject_garbage() {
        let cursor = Cursor {
            unread: true,
            created_at: DateTime::<Utc>::from_timestamp_micros(1_765_000_000_123_456).unwrap(),
            id: Uuid::now_v7(),
        };
        let encoded = encode_cursor(&cursor);
        // Fits the kernel cursor alphabet.
        assert!(PageInfo::more(encoded.clone()).is_ok());
        assert_eq!(decode_cursor(&encoded).unwrap(), cursor);
        let read = Cursor {
            unread: false,
            ..cursor
        };
        assert_eq!(decode_cursor(&encode_cursor(&read)).unwrap(), read);
        for bad in [
            "",
            "u",
            "x_1_abc",
            "u_notanumber_abc",
            "u_1_notauuid",
            "u_1",
        ] {
            assert!(decode_cursor(bad).is_err(), "{bad}");
        }
    }
}
