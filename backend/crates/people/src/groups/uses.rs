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

use super::rules::{GroupConditionField, GroupRules};
use crate::common::{conflict, query_failed};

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

/// 409 FIELD_USED_BY_GROUP on `field` when a group's rule sets read company field `field_id`: any
/// of `choices`, or the field at all when `choices` is None (T-0240). A field or choice a group
/// reads is not archived or removed; the message names the groups (company configuration, readable
/// by whoever may change fields).
pub(crate) async fn refuse_if_groups_read(
    tx: &mut TenantTx,
    field: &str,
    field_id: Uuid,
    choices: Option<&[String]>,
) -> Result<(), AppError> {
    let rows: Vec<(String, serde_json::Value)> = sqlx::query_as(
        "SELECT name_en, rules FROM employee_groups \
         WHERE tenant_id = $1 AND strpos(rules::text, $2) > 0 ORDER BY name_en",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(field_id.to_string())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find groups reading a field"))?;
    let names: Vec<String> = rows
        .into_iter()
        .filter(|(_, rules)| {
            serde_json::from_value::<GroupRules>(rules.clone()).is_ok_and(|rules| {
                rules.conditions().any(|(_, condition)| {
                    condition.field == GroupConditionField::CustomField
                        && condition.field_id == Some(field_id)
                        && choices.is_none_or(|wanted| {
                            condition.values.iter().any(|value| wanted.contains(value))
                        })
                })
            })
        })
        .map(|(name, _)| name)
        .collect();
    if names.is_empty() {
        return Ok(());
    }
    Err(conflict(
        field,
        "FIELD_USED_BY_GROUP",
        &format!(
            "Employee groups read this: {}. Remove it from those groups first.",
            names.join(", ")
        ),
    ))
}
