//! `/v1/audit/events`: the audit log viewer (spec §4: filter by actor / entity / date), newest
//! first, cursor-paginated. Needs an authenticated caller and `platform.audit.read`.

use access::Caller;
use audit::{AuditEventPage, AuditFilter};
use axum::extract::State;
use kernel::{PageRequest, Timestamp};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::Authenticated;
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiQuery};
use crate::routes::AppState;

/// Filters and paging of the audit log. Every filter is optional.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct AuditEventQuery {
    /// Only events of this user.
    pub actor_user_id: Option<Uuid>,
    /// Only events about this kind of record, e.g. `legal_entity`.
    pub entity_type: Option<String>,
    /// Only events about this record.
    pub entity_id: Option<Uuid>,
    /// Only this action, e.g. `tenancy.setting.update`.
    pub action: Option<String>,
    /// Events at or after this instant.
    #[param(value_type = Option<Timestamp>)]
    pub from: Option<Timestamp>,
    /// Events before this instant.
    #[param(value_type = Option<Timestamp>)]
    pub to: Option<Timestamp>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/audit/events",
    tag = "audit",
    operation_id = "listAuditEvents",
    params(AuditEventQuery),
    responses(
        (status = 200, description = "A page of audit events, newest first.", body = AuditEventPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_audit_events(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<AuditEventQuery>,
) -> Result<ApiJson<AuditEventPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = AuditFilter {
        actor_user_id: query.actor_user_id,
        entity_type: query.entity_type,
        entity_id: query.entity_id,
        action: query.action,
        from: query.from,
        to: query.to,
    };
    let caller = Caller {
        principal,
        access: state.access.as_ref(),
    };
    let events = audit::list(&state.database, &caller, &filter, &page).await?;
    Ok(ApiJson(events))
}
