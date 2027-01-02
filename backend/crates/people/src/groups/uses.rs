//! Where an employee group is used (T-0172): THE registry of uses. A setting that names a group
//! (who may submit a request type today; later: roles, attendance and leave rules, pay groups,
//! announcements) is listed here, and a group with any use is not deleted.
//!
//! Adding a use = one [`GroupUseKind`] value + one block in [`uses_of`] that reads that module's
//! public interface. The module that stores the setting also locks the group while it saves it
//! (`approvals::org::OrgDirectory::lock_groups`), so a delete never races a new use.
//!
//! A module that depends on `people` (so `people` cannot call it) brings its uses through the port
//! [`GroupUseSource`], registered once at start-up by the composition root ([`register`]; leave
//! types, T-0248).

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, PoisonError, RwLock};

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
    /// A condition of an approval path of a request type (`employee.group_ids`, T-0236 slice 6);
    /// `id` / `code` are the request type's.
    ApprovalPathCondition,
    /// Who may ask for a company leave type (`/v1/leave/types`, T-0248).
    LeaveTypeAudience,
    /// Whom an attendance policy covers (`/v1/time/policies`, T-0237 slice 2); `code` is the policy's kind.
    TimePolicyTarget,
    /// Whom a rule of the violation table applies to (`/v1/discipline/violation-types`, T-0299).
    ViolationRuleAudience,
}

pub type GroupUseFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Vec<GroupUse>, AppError>> + Send + 'a>>;

/// The uses of a group that a module depending on `people` keeps (the port of [`uses_of`]).
pub trait GroupUseSource: Send + Sync {
    /// The kind of every use it lists (one source per kind).
    fn kind(&self) -> GroupUseKind;
    /// Its uses of `group_id`, in the caller's transaction. No permission check.
    fn uses_of<'a>(&'a self, tx: &'a mut TenantTx, group_id: Uuid) -> GroupUseFuture<'a>;
}

static SOURCES: RwLock<Vec<Arc<dyn GroupUseSource>>> = RwLock::new(Vec::new());

/// Adds a source of uses (the composition root, once at start-up; a second source of the same
/// kind is ignored, so registering again is harmless).
pub fn register(source: Arc<dyn GroupUseSource>) {
    let mut sources = SOURCES.write().unwrap_or_else(PoisonError::into_inner);
    if !sources.iter().any(|one| one.kind() == source.kind()) {
        sources.push(source);
    }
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
    for request_type in approvals::config::types_with_path_on_group(tx, group_id).await? {
        uses.push(GroupUse {
            kind: GroupUseKind::ApprovalPathCondition,
            id: request_type.id,
            code: Some(request_type.code),
            name_ar: request_type.name_ar,
            name_en: request_type.name_en,
        });
    }
    let sources: Vec<Arc<dyn GroupUseSource>> = SOURCES
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    for source in sources {
        uses.extend(source.uses_of(tx, group_id).await?);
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
