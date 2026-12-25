//! Who may ask for a company leave type (T-0248 R11): the `approvals` audience ([`Audience`]: legal entities, org
//! units with their sub-units, months of service, roles, employee groups, include / exclude), stored per type version.
//! No own rule engine: [`Audience::validate`] and [`Audience::admits`], with the person read through the org port of
//! the approvals engine (the people directory) and group members through `people::groups::resolve` behind it.
//!
//! The audience applies to a request the employee sends herself AND to one HR sends on her behalf (`NOT_ELIGIBLE`),
//! and to her list of requestable types. On her behalf the sender must first be allowed to read the audience's groups
//! (`require_reader`), so the verdict tells no membership of a group on a personal field. Only a reader who may change
//! the types sees an audience in the type list ([`crate::types::list`]).
//!
//! A group an audience names is a use of that group ([`LeaveTypeGroupUses`]): the group is locked while the version is
//! saved and is not deleted while a version in force or to come names it.

use access::Caller;
use approvals::audience::Audience;
use approvals::org::GroupMembers;
use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, FieldError};
use people::groups::uses::{GroupUse, GroupUseFuture, GroupUseKind, GroupUseSource};
use uuid::Uuid;

use crate::{Leave, field_error, query_failed};

/// Does `audience` admit `employee` (an ACTIVE employee) on `today`?
pub(crate) async fn admits(
    leave: &Leave,
    tx: &mut TenantTx,
    audience: &Audience,
    employee: Uuid,
    today: NaiveDate,
) -> Result<bool, AppError> {
    if audience.is_everyone() {
        return Ok(true);
    }
    let org = leave.approvals.org.clone();
    let candidates = org.audience_candidates(tx, Some(employee)).await?;
    let candidate = candidates.iter().find(|one| one.subject_ref == employee);
    let roles: Vec<String> = match candidate.and_then(|one| one.membership_id) {
        Some(membership) => {
            let ids = access::pools::roles_of(tx, membership).await?;
            access::pools::names(tx, &ids)
                .await?
                .into_values()
                .map(|role| role.code)
                .collect()
        }
        None => Vec::new(),
    };
    let groups = if audience.group_ids.is_empty() {
        GroupMembers::new()
    } else {
        org.group_members(tx, &audience.group_ids, Some(employee), today)
            .await?
    };
    Ok(audience.admits(employee, candidate, &roles, &groups, today))
}

/// 403 unless `caller` may see who the groups of `audience` admit (a group on a personal field needs the personal-data
/// right). Asked before a verdict on someone else, so the verdict never tells a group membership the caller may not
/// read (hardening s631-1).
pub(crate) async fn require_reader(
    leave: &Leave,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    audience: &Audience,
) -> Result<(), AppError> {
    if audience.group_ids.is_empty() {
        return Ok(());
    }
    let org = leave.approvals.org.clone();
    org.require_group_reader(tx, caller, &audience.group_ids)
        .await
}

/// The checks of an audience being saved, every problem at once on `audience.<field>`: its shape, every role exists,
/// every group exists (and is locked until the commit, so it cannot be deleted while it is put to use), and the
/// caller may see who the groups admit (a group on a personal field needs the personal-data right: 403).
pub(crate) async fn check(
    leave: &Leave,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    audience: &Audience,
) -> Result<(), AppError> {
    audience.validate().map_err(|mut error| {
        for detail in &mut error.details {
            detail.field = format!("audience.{}", detail.field);
        }
        error
    })?;
    let mut problems: Vec<FieldError> = Vec::new();
    for (i, code) in audience.role_codes.iter().enumerate() {
        if access::roles::find_role(tx, code).await?.is_none() {
            problems.push(field_error(
                format!("audience.role_codes[{i}]"),
                "NOT_FOUND",
            ));
        }
    }
    let found = people::groups::lock_shared(tx, &audience.group_ids).await?;
    for (i, group) in audience.group_ids.iter().enumerate() {
        if !found.contains(group) {
            problems.push(field_error(format!("audience.group_ids[{i}]"), "NOT_FOUND"));
        }
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    require_reader(leave, tx, caller, audience).await
}

/// The leave types whose audience names a group: the port of `people::groups::uses` (registered by the composition
/// root). A version counts while it is in force or still to come; a version a later one replaced before today is
/// history and does not keep the group.
#[derive(Debug, Clone, Copy, Default)]
pub struct LeaveTypeGroupUses;

impl GroupUseSource for LeaveTypeGroupUses {
    fn kind(&self) -> GroupUseKind {
        GroupUseKind::LeaveTypeAudience
    }

    fn uses_of<'a>(&'a self, tx: &'a mut TenantTx, group_id: Uuid) -> GroupUseFuture<'a> {
        Box::pin(async move {
            let rows: Vec<(Uuid, String, String, String)> = sqlx::query_as(
                "SELECT DISTINCT ON (t.code) t.id, t.code, t.name_ar, t.name_en FROM leave_types t \
                 WHERE t.tenant_id = $1 AND t.audience -> 'group_ids' @> jsonb_build_array($2::text) \
                   AND NOT EXISTS (SELECT 1 FROM leave_types later \
                                   WHERE later.tenant_id = t.tenant_id AND later.code = t.code \
                                     AND later.effective_from > t.effective_from \
                                     AND later.effective_from <= (now() AT TIME ZONE 'Asia/Riyadh')::date) \
                 ORDER BY t.code, t.effective_from DESC",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(group_id.to_string())
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("list leave types using a group"))?;
            Ok(rows
                .into_iter()
                .map(|(id, code, name_ar, name_en)| GroupUse {
                    kind: GroupUseKind::LeaveTypeAudience,
                    id,
                    code: Some(code),
                    name_ar,
                    name_en,
                })
                .collect())
        })
    }
}
