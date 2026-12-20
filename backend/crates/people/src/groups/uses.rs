//! Where an employee group is used (T-0172): THE registry of uses. A setting that names a group
//! (who may submit a request type today; later: roles, attendance and leave rules, pay groups,
//! announcements) is listed here, and a group with any use is not deleted.
//!
//! Adding a use = one [`GroupUseKind`] value + one block in [`uses_of`] that reads that module's
//! public interface. The module that stores the setting also locks the group while it saves it
//! (`approvals::org::OrgDirectory::lock_groups`), so a delete never races a new use.

use db::TenantTx;
use kernel::AppError;
use serde::Serialize;
use uuid::Uuid;

/// What kind of setting names the group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum GroupUseKind {
    /// Who may submit a request type (`/v1/approvals/request-types/{id}/audience`).
    RequestTypeAudience,
}

/// One setting that names the group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct GroupUse {
    pub kind: GroupUseKind,
    /// The id of the thing that holds the setting (for REQUEST_TYPE_AUDIENCE: the request type).
    pub id: Uuid,
    /// Its code, when it has one.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub code: Option<String>,
    pub name_ar: String,
    pub name_en: String,
}

/// Every use of `group_id`, kind by kind. No permission check: the caller has checked its own.
pub async fn uses_of(tx: &mut TenantTx, group_id: Uuid) -> Result<Vec<GroupUse>, AppError> {
    let mut uses = Vec::new();
    for request_type in approvals::config::types_using_group(tx, group_id).await? {
        uses.push(GroupUse {
            kind: GroupUseKind::RequestTypeAudience,
            id: request_type.id,
            code: Some(request_type.code),
            name_ar: request_type.name_ar,
            name_en: request_type.name_en,
        });
    }
    Ok(uses)
}
