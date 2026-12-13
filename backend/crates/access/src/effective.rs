//! What a user can really do, and who can do something (T-0145, spec 06 §4–§6). The effective
//! scope of a grant is `assignment.narrow(reach)` ([`DataScope::narrow`]), the same rule as the
//! permission check ([`crate::RoleAccess`]), so the screens and the API never disagree.
//!
//! People counts and "covers this employee" need the people module (layer 2), which this crate
//! cannot call: the functions here return [`Grants`] and the composition root (api) resolves them.

use std::collections::BTreeMap;

use db::{Database, TenantTx};
use kernel::{AppError, UserId};
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

use crate::check::{GrantRow, grant_rows};
use crate::roles::{RoleAssignmentInput, find_role, is_role_code, validate_assignment};
use crate::{
    AccessAction, AccessChange, Caller, ChangeLog, DataScope, EffectiveScope, GrantReach, Grants,
    Principal, ROLE_ASSIGN, ROLE_READ, Registry, ScopeKind, Subject, Target, USER_READ, catalog,
    query_failed,
};

/// One role that gives a permission ("why?").
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct GrantSource {
    pub role_code: String,
    pub grant_reach: GrantReach,
    pub assignment_scope: ScopeKind,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub legal_entity_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub org_unit_id: Option<Uuid>,
    /// The overlap; null when it is empty.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub effective: Option<EffectiveScope>,
}

impl From<&GrantRow> for GrantSource {
    fn from(row: &GrantRow) -> Self {
        GrantSource {
            role_code: row.role_code.clone(),
            grant_reach: row.reach,
            assignment_scope: row.assignment.kind(),
            legal_entity_id: row.assignment.legal_entity_id(),
            org_unit_id: row.assignment.org_unit_id(),
            effective: row.effective().map(EffectiveScope::from),
        }
    }
}

/// One permission a user holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EffectivePermission {
    pub code: String,
    pub scoped: bool,
    /// The union of the non-empty overlaps.
    pub scopes: Vec<EffectiveScope>,
    pub via: Vec<GrantSource>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EffectivePermissionList {
    pub membership_id: Uuid,
    /// Sorted by code; codes whose every overlap is empty are left out.
    pub items: Vec<EffectivePermission>,
}

/// One holder of a permission.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PermissionHolder {
    pub membership_id: Uuid,
    pub user_id: Uuid,
    pub scopes: Vec<EffectiveScope>,
    pub via: Vec<GrantSource>,
    /// The holder's employee record (T-0140; filled by the api from the people module).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee: Option<kernel::EmployeeRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PermissionHolderList {
    pub code: String,
    pub items: Vec<PermissionHolder>,
}

/// The "who can" CSV.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct HoldersExport {
    pub file_name: String,
    pub content_type: String,
    /// The file text (CRLF line ends).
    pub content: String,
}

/// A holder with the grants a filter needs.
#[derive(Debug, Clone)]
pub struct Holder {
    pub view: PermissionHolder,
    pub principal: Principal,
    pub grants: Grants,
}

impl Holder {
    /// Whether the holder's effective reach covers a person.
    pub fn covers(&self, subject: &Subject) -> bool {
        self.grants
            .covers(&self.principal, &Target::Subject(subject.clone()))
    }
}

/// Groups grant rows (ordered by membership, code, role) per (membership, code).
fn grouped(rows: &[GrantRow]) -> BTreeMap<(Uuid, &str), Vec<&GrantRow>> {
    let mut groups: BTreeMap<(Uuid, &str), Vec<&GrantRow>> = BTreeMap::new();
    for row in rows {
        groups
            .entry((row.membership_id, row.code.as_str()))
            .or_default()
            .push(row);
    }
    groups
}

fn scopes_of(rows: &[&GrantRow]) -> Vec<DataScope> {
    let mut scopes: Vec<DataScope> = Vec::new();
    for scope in rows.iter().filter_map(|row| row.effective()) {
        if !scopes.contains(&scope) {
            scopes.push(scope);
        }
    }
    scopes
}

async fn membership_exists(tx: &mut TenantTx, membership_id: Uuid) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM user_memberships WHERE tenant_id = $1 AND id = $2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(membership_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find membership"))
}

/// Everything `membership_id` can do and why. Needs `platform.user.read` + `platform.role.read`,
/// or nothing for the caller's own membership (spec 06 D4). 404 unknown membership.
pub async fn effective_permissions(
    database: &Database,
    caller: &Caller<'_>,
    membership_id: Uuid,
) -> Result<EffectivePermissionList, AppError> {
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    if membership_id != caller.principal.membership_id {
        caller.require(&mut tx, USER_READ).await?;
        caller.require(&mut tx, ROLE_READ).await?;
        if !membership_exists(&mut tx, membership_id).await? {
            return Err(AppError::not_found());
        }
    }
    let rows = grant_rows(&mut tx, Some(membership_id), None).await?;
    tx.commit().await?;
    let items = grouped(&rows)
        .into_iter()
        .filter_map(|((_, code), rows)| {
            let scopes = scopes_of(&rows);
            (!scopes.is_empty()).then(|| EffectivePermission {
                code: code.to_owned(),
                scoped: catalog::meta(code).scoped,
                scopes: scopes.into_iter().map(EffectiveScope::from).collect(),
                via: rows.iter().map(|row| GrantSource::from(*row)).collect(),
            })
        })
        .collect();
    Ok(EffectivePermissionList {
        membership_id,
        items,
    })
}

/// Every active holder of `code` with his effective reach. Needs `platform.role.read` +
/// `platform.user.read`; 404 for a code the registry does not know.
pub async fn holders(
    database: &Database,
    caller: &Caller<'_>,
    registry: &Registry,
    code: &str,
) -> Result<Vec<Holder>, AppError> {
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    caller.require(&mut tx, ROLE_READ).await?;
    caller.require(&mut tx, USER_READ).await?;
    let def = registry.get(code).ok_or_else(AppError::not_found)?;
    let rows = grant_rows(&mut tx, None, Some(def.permission.code())).await?;
    tx.commit().await?;
    let tenant = caller.principal.tenant;
    Ok(grouped(&rows)
        .into_values()
        .filter_map(|rows| {
            let first = rows.first()?;
            let scopes = scopes_of(&rows);
            if scopes.is_empty() {
                return None;
            }
            Some(Holder {
                view: PermissionHolder {
                    membership_id: first.membership_id,
                    user_id: first.user_id,
                    scopes: scopes.iter().copied().map(EffectiveScope::from).collect(),
                    via: rows.iter().map(|row| GrantSource::from(*row)).collect(),
                    employee: None,
                },
                principal: Principal {
                    tenant,
                    user_id: UserId::from_uuid(first.user_id),
                    membership_id: first.membership_id,
                },
                grants: Grants::new(scopes),
            })
        })
        .collect())
}

/// The CSV of a holders list, audited (`access.lookup.export`) in its own transaction.
pub async fn export_holders(
    database: &Database,
    caller: &Caller<'_>,
    log: &dyn ChangeLog,
    code: &str,
    about_employee: Option<Uuid>,
    holders: &[PermissionHolder],
) -> Result<HoldersExport, AppError> {
    let mut content = String::from(
        "membership_id,user_id,role_code,grant_reach,assignment_scope,legal_entity_id,org_unit_id,effective_scope\r\n",
    );
    let id = |value: Option<Uuid>| value.map(|id| id.to_string()).unwrap_or_default();
    for holder in holders {
        for via in &holder.via {
            let effective = via
                .effective
                .map(|scope| {
                    serde_json::to_value(scope.kind)
                        .ok()
                        .and_then(|value| value.as_str().map(str::to_owned))
                        .unwrap_or_default()
                })
                .unwrap_or_default();
            let line = [
                holder.membership_id.to_string(),
                holder.user_id.to_string(),
                via.role_code.clone(),
                via.grant_reach.db_value().to_owned(),
                via.assignment_scope.db_value().to_owned(),
                id(via.legal_entity_id),
                id(via.org_unit_id),
                effective,
            ];
            content.push_str(&line.join(","));
            content.push_str("\r\n");
        }
    }
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    log.record(
        &mut tx,
        AccessChange {
            action: AccessAction::LookupExport,
            entity_id: None,
            before: None,
            after: Some(json!({
                "permission_code": code,
                "employee_id": about_employee,
                "rows": holders.len(),
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(HoldersExport {
        file_name: format!("holders_{code}.csv"),
        content_type: "text/csv".to_owned(),
        content,
    })
}

/// The dry run of an assignment: per code of the role, the grants the membership WOULD hold from
/// it (`None` for a code that is not about people). Needs `platform.role.assign`; writes nothing.
pub async fn preview_assignment(
    database: &Database,
    caller: &Caller<'_>,
    membership_id: Uuid,
    input: &RoleAssignmentInput,
) -> Result<(Principal, Vec<(String, Option<Grants>)>), AppError> {
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    caller.require(&mut tx, ROLE_ASSIGN).await?;
    let scope = validate_assignment(input)?;
    let user_id: Uuid =
        sqlx::query_scalar("SELECT user_id FROM user_memberships WHERE tenant_id = $1 AND id = $2")
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(membership_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(query_failed("find membership"))?
            .ok_or_else(AppError::not_found)?;
    if !is_role_code(&input.role_code) {
        return Err(AppError::not_found());
    }
    let role = find_role(&mut tx, &input.role_code).await?.ok_or_else(|| {
        AppError::validation(vec![crate::field_error("role_code", "UNKNOWN_ROLE")])
    })?;
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT permission_code, reach FROM role_permissions WHERE tenant_id = $1 AND role_id = $2 \
         ORDER BY permission_code",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(role.id)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("read role grants"))?;
    tx.commit().await?;
    let principal = Principal {
        tenant: caller.principal.tenant,
        user_id: UserId::from_uuid(user_id),
        membership_id,
    };
    let counts = rows
        .into_iter()
        .map(|(code, reach)| {
            let grants = (catalog::meta(&code).scoped).then(|| {
                GrantReach::from_db(&reach)
                    .and_then(|reach| scope.narrow(reach))
                    .map(|scope| Grants::new([scope]))
                    .unwrap_or_else(Grants::none)
            });
            (code, grants)
        })
        .collect();
    Ok((principal, counts))
}
