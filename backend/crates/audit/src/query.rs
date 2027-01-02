//! Reading the audit log: filters actor / entity / action / time range (spec §4), newest first,
//! cursor-paginated (ADR-0005 rule 2). Reads run in the caller's tenant transaction (RLS) and
//! filter on `tenant_id` too (ADR-0002 §6).

use access::{Caller, DefaultRole, Permission, PermissionDef};
use chrono::{DateTime, TimeZone, Utc};
use db::Database;
use kernel::{AppError, FieldError, PageInfo, PageRequest, Timestamp};
use serde::Serialize;
use serde_json::Value;
use sqlx::Row;
use uuid::Uuid;

/// Read the audit log (OWNER and HR_ADMIN by default, spec §2 / UX 02 §5).
pub const AUDIT_READ: Permission = Permission::new("platform.audit.read");

/// Every permission this crate checks, with its default roles (OWNER holds every permission).
pub const PERMISSIONS: &[PermissionDef] = &[PermissionDef {
    permission: AUDIT_READ,
    description: "View the company's audit log",
    roles: &[DefaultRole::HrAdmin],
}];

/// Who performed an audited action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ActorKind {
    User,
    System,
    Platform,
}

impl ActorKind {
    pub(crate) fn from_db(value: &str) -> Self {
        match value {
            "USER" => ActorKind::User,
            "SYSTEM" => ActorKind::System,
            _ => ActorKind::Platform,
        }
    }
}

/// One audit event as shown in the audit log viewer.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AuditEventView {
    pub id: Uuid,
    pub occurred_at: Timestamp,
    pub actor_kind: ActorKind,
    /// The user for `USER` actors; null for `SYSTEM` and `PLATFORM`.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub actor_user_id: Option<Uuid>,
    /// `module.resource.verb`, e.g. `tenancy.setting.update`.
    pub action: String,
    /// e.g. `legal_entity`, `tenant_setting`.
    pub entity_type: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub entity_id: Option<Uuid>,
    /// Changed fields before the change (null for a creation). Credential fields show `[REDACTED]`.
    #[cfg_attr(feature = "openapi", schema(required = true, value_type = Option<Object>))]
    pub before: Option<Value>,
    /// Changed fields after the change. Credential fields show `[CHANGED]`.
    #[cfg_attr(feature = "openapi", schema(required = true, value_type = Option<Object>))]
    pub after: Option<Value>,
    /// True when the event also holds encrypted personal values (not returned by this endpoint).
    pub has_encrypted_values: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub request_id: Option<Uuid>,
    /// Client IP address of the request, if known.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub ip: Option<String>,
    /// The acting user's employee record (T-0140): filled by the api for callers who also hold
    /// `platform.role.read`; null otherwise.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub actor_employee: Option<kernel::EmployeeRef>,
    /// For a `membership_role` change: the employee whose roles changed (same rule).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub subject_employee: Option<kernel::EmployeeRef>,
}

/// A page of audit events.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AuditEventPage {
    pub items: Vec<AuditEventView>,
    pub page: PageInfo,
}

/// Filters of the audit log; every one is optional. `to` is exclusive.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AuditFilter {
    pub actor_user_id: Option<Uuid>,
    pub entity_type: Option<String>,
    pub entity_id: Option<Uuid>,
    pub action: Option<String>,
    pub from: Option<Timestamp>,
    pub to: Option<Timestamp>,
}

/// One page of the tenant's audit log, newest first. Needs [`AUDIT_READ`]. Every event about one of the records `hidden`, or
/// that names one in its data, is left out as if it did not exist: the log remembers it for everybody else. Which records the
/// reader must not know of is not known here, so the api asks `approvals::audit_view`, never this.
pub async fn list(
    database: &Database,
    caller: &Caller<'_>,
    filter: &AuditFilter,
    page: &PageRequest,
    hidden: &[Uuid],
) -> Result<AuditEventPage, AppError> {
    validate(filter)?;
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    caller.require(&mut tx, AUDIT_READ).await?;

    let rows = sqlx::query(
        "SELECT id, occurred_at, actor_kind, actor_user_id, action, entity_type, entity_id, \
                before_data, after_data, \
                (before_pii_enc IS NOT NULL OR after_pii_enc IS NOT NULL) AS has_encrypted_values, \
                request_id, host(ip) AS ip \
         FROM audit_events \
         WHERE tenant_id = $1 \
           AND ($2::uuid IS NULL OR actor_user_id = $2) \
           AND ($3::text IS NULL OR entity_type = $3) \
           AND ($4::uuid IS NULL OR entity_id = $4) \
           AND ($5::text IS NULL OR action = $5) \
           AND ($6::timestamptz IS NULL OR occurred_at >= $6) \
           AND ($7::timestamptz IS NULL OR occurred_at < $7) \
           AND ($8::timestamptz IS NULL OR (occurred_at, id) < ($8, $9)) \
           AND (cardinality($11::uuid[]) = 0 OR NOT ( \
                COALESCE(entity_id = ANY($11), false) \
                OR EXISTS (SELECT 1 FROM unnest($11::uuid[]) AS h (id) \
                           WHERE position(h.id::text IN concat(before_data::text, after_data::text)) > 0))) \
         ORDER BY occurred_at DESC, id DESC \
         LIMIT $10",
    )
    .bind(caller.principal.tenant.tenant_id.as_uuid())
    .bind(filter.actor_user_id)
    .bind(filter.entity_type.as_deref())
    .bind(filter.entity_id)
    .bind(filter.action.as_deref())
    .bind(filter.from.map(|t| t.as_datetime()))
    .bind(filter.to.map(|t| t.as_datetime()))
    .bind(after.map(|(at, _)| at))
    .bind(after.map(|(_, id)| id))
    .bind(i64::from(page.limit) + 1)
    .bind(hidden)
    .fetch_all(&mut *tx)
    .await
    .map_err(read_failed)?;
    tx.commit().await?;

    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let has_more = rows.len() > limit;
    let mut items = Vec::with_capacity(rows.len().min(limit));
    let mut last_key = None;
    for row in rows.iter().take(limit) {
        let (view, key) = to_view(row).map_err(read_failed)?;
        last_key = Some(key);
        items.push(view);
    }
    let page = match (has_more, last_key) {
        (true, Some((at, id))) => PageInfo::more(encode_cursor(at, id)).map_err(|_| {
            tracing::error!("audit cursor is not URL-safe");
            AppError::internal()
        })?,
        _ => PageInfo::last(),
    };
    Ok(AuditEventPage { items, page })
}

type CursorKey = (DateTime<Utc>, Uuid);

fn to_view(row: &sqlx::postgres::PgRow) -> Result<(AuditEventView, CursorKey), sqlx::Error> {
    let id: Uuid = row.try_get("id")?;
    let occurred_at: DateTime<Utc> = row.try_get("occurred_at")?;
    let actor_kind = ActorKind::from_db(&row.try_get::<String, _>("actor_kind")?);
    let view = AuditEventView {
        id,
        occurred_at: Timestamp::from(occurred_at),
        actor_kind,
        actor_user_id: row.try_get("actor_user_id")?,
        action: row.try_get("action")?,
        entity_type: row.try_get("entity_type")?,
        entity_id: row.try_get("entity_id")?,
        before: row.try_get("before_data")?,
        after: row.try_get("after_data")?,
        has_encrypted_values: row.try_get("has_encrypted_values")?,
        request_id: row.try_get("request_id")?,
        ip: row.try_get("ip")?,
        actor_employee: None,
        subject_employee: None,
    };
    Ok((view, (occurred_at, id)))
}

fn read_failed(error: sqlx::Error) -> AppError {
    let error = db::DbError::from(error);
    tracing::error!(
        sqlstate = error.sqlstate().as_deref().unwrap_or("none"),
        "audit read failed"
    );
    AppError::from(error)
}

fn validate(filter: &AuditFilter) -> Result<(), AppError> {
    let mut problems = Vec::new();
    if let Some(entity_type) = &filter.entity_type
        && !crate::is_entity_type(entity_type)
    {
        problems.push(field("entity_type", "INVALID_VALUE"));
    }
    if let Some(action) = &filter.action
        && !crate::is_action_code(action)
    {
        problems.push(field("action", "INVALID_VALUE"));
    }
    if let (Some(from), Some(to)) = (filter.from, filter.to)
        && from >= to
    {
        problems.push(field("to", "MUST_BE_AFTER_FROM"));
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(AppError::validation(problems))
    }
}

fn field(name: &str, code: &str) -> FieldError {
    FieldError {
        field: name.to_owned(),
        code: code.to_owned(),
    }
}

/// `<microseconds since epoch>_<uuid hex>`: URL-safe, exact (no millisecond rounding).
fn encode_cursor(at: DateTime<Utc>, id: Uuid) -> String {
    format!("{}_{}", at.timestamp_micros(), id.simple())
}

fn decode_cursor(cursor: &str) -> Result<CursorKey, AppError> {
    let invalid = || AppError::validation(vec![field("cursor", "INVALID_VALUE")]);
    let (micros, id) = cursor.split_once('_').ok_or_else(invalid)?;
    let micros: i64 = micros.parse().map_err(|_| invalid())?;
    let at = Utc.timestamp_micros(micros).single().ok_or_else(invalid)?;
    let id = Uuid::try_parse(id).map_err(|_| invalid())?;
    Ok((at, id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_round_trips_with_microseconds() {
        let at = Utc
            .timestamp_micros(1_796_000_000_123_456)
            .single()
            .unwrap();
        let id = Uuid::now_v7();
        let cursor = encode_cursor(at, id);
        assert!(PageInfo::more(cursor.clone()).is_ok(), "{cursor}");
        assert_eq!(decode_cursor(&cursor).unwrap(), (at, id));
    }

    #[test]
    fn bad_cursors_are_validation_errors() {
        for bad in ["", "x", "1_", "_abc", "abc_def", "1_not-a-uuid"] {
            let error = decode_cursor(bad).unwrap_err();
            assert_eq!(error.code, kernel::ErrorCode::ValidationFailed, "{bad}");
        }
    }

    #[test]
    fn filters_are_checked() {
        let ok = AuditFilter {
            entity_type: Some("legal_entity".into()),
            action: Some("tenancy.legal_entity.update".into()),
            ..AuditFilter::default()
        };
        assert!(validate(&ok).is_ok());
        let bad = AuditFilter {
            entity_type: Some("Bad Type".into()),
            action: Some("x".into()),
            from: Some(Timestamp::from(Utc.timestamp_micros(2).single().unwrap())),
            to: Some(Timestamp::from(Utc.timestamp_micros(1).single().unwrap())),
            ..AuditFilter::default()
        };
        let fields: Vec<String> = validate(&bad)
            .unwrap_err()
            .details
            .into_iter()
            .map(|d| d.field)
            .collect();
        assert_eq!(fields, ["entity_type", "action", "to"]);
    }
}
