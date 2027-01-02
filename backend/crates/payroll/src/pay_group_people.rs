//! The page "collaborators and roles" of a pay group (T-0250 S3, T-0280, migration 0127): who approves its runs, and who
//! works on them.
//!
//! - **Approval.** On: the runs of the group are approved by its own people, one after the other. They stand as PERSON
//!   steps in ONE chain of the approvals engine that belongs to the group ([`approvals::config::save_bound_chain`]);
//!   [`crate::runs::review`] names that chain when it sends a run. The engine does the rest as for every payroll run: the
//!   steps are copied into the request (a run already sent keeps the chain it was sent with, a returned run is sent as a
//!   new request on the chain of that moment), the sender never decides, no step is approved by the clock, and a person
//!   who left or who sent the run himself hands his step to HR admin, else the owner, with a line in the history.
//!   Off: the company's payroll approval path, as for a group nobody ever touched; the list is kept for the next time.
//! - **Managers.** A member with one role in the group; what a role gives is [`crate::group_rights`].
//! - **Attendance reviewer** (T-0288 S2b, migration 0168). One member who reads, decides and confirms the attendance sheets of the group,
//!   beside whoever has the permissions. He counts only for a month in which the group has a sheet of its own, so with a cut-off day.
//! - Each is saved whole against one `version`: whoever saves second on an old one is refused and reads again.

use std::collections::{HashMap, HashSet};

use access::Caller;
use approvals::chain::{OnTimeout, StepActor, StepSpec};
use attendance::sheet::SheetOf;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::TenantTx;
use kernel::{AppError, EmployeeRef, PageInfo, PageRequest};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::group_rights::{self, GroupRight, GroupRole};
use crate::open_payments::{matches, needle};
use crate::pay_group_members::page_of;
use crate::{APPROVAL_TYPE_CODE, Payroll, conflict, field_error, invalid, query_failed};

pub const APPROVAL_UPDATED: Action = Action::new("payroll.pay_group.update_approval");
pub const MANAGERS_UPDATED: Action = Action::new("payroll.pay_group.update_managers");
pub const REVIEWER_UPDATED: Action = Action::new("payroll.pay_group.update_attendance_reviewer");

/// What the named attendance reviewer of a group may do on its sheets. Whoever names him holds them for the whole company.
const REVIEWER_GIVES: [access::Permission; 4] = [
    attendance::ATTENDANCE_READ,
    attendance::SHEET_REVIEW,
    attendance::SHEET_MANAGE,
    attendance::SHEET_CONFIRM,
];

/// 409 detail code (field `expected_version`): somebody changed the approvers or the managers since they were read.
pub const STALE_VERSION: &str = "STALE_VERSION";
/// 400 detail code: the person may not decide requests (no `approvals.type.read`), as when a step is handed over.
pub const CANNOT_DECIDE: &str = "CANNOT_DECIDE";
/// Managers of one group.
const MAX_MANAGERS: usize = 100;
/// The name of the group's chain, as the history and the audit log show it.
const CHAIN_NAME: &str = "Pay group";

/// One approver of the runs of the group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayGroupApprover {
    /// 1, 2, 3 …: the order in which they decide.
    pub position: i32,
    pub membership_id: Uuid,
    /// Null for a user without an employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee: Option<EmployeeRef>,
    /// false: he left or lost his access. A run sent now hands his step to HR admin, else the owner.
    pub active: bool,
    /// false: he may not open approval requests (`approvals.type.read`), so his step would wait for somebody else. Nobody
    /// is saved like that; it shows whoever lost the right since. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub can_decide: bool,
}

/// One payroll manager of the group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayGroupManager {
    pub membership_id: Uuid,
    /// Null for a user without an employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee: Option<EmployeeRef>,
    /// false: he left or lost his access, so the role gives nothing.
    pub active: bool,
    pub role: GroupRole,
}

/// Who reviews the attendance sheets of the group (T-0288 S2b).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayGroupAttendanceReviewer {
    pub membership_id: Uuid,
    /// Null for a user without an employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee: Option<EmployeeRef>,
    /// false: he left or lost his access, so somebody with the permission confirms the sheet.
    pub active: bool,
}

/// A role and everything it gives, on the runs of the group only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayGroupRole {
    pub role: GroupRole,
    pub rights: Vec<GroupRight>,
    /// This reader may give and take this role: he may assign roles and holds every right of it for the company.
    pub may_assign: bool,
}

/// Who approves the runs of a pay group and who works on them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayGroupPeople {
    pub pay_group_id: Uuid,
    /// One more with every change of the approvers or the managers; sent back as `expected_version`.
    pub version: i32,
    /// true: `approvers` decide the runs of this group. false: the company's payroll approval path applies.
    pub approval_required: bool,
    /// In their order; kept while `approval_required` is false.
    pub approvers: Vec<PayGroupApprover>,
    /// By role in the order of `roles`, then as they were added.
    pub managers: Vec<PayGroupManager>,
    /// Every role there is.
    pub roles: Vec<PayGroupRole>,
    /// This reader may change the switch and the approvers.
    pub may_change_approval: bool,
    /// The one member named to review and confirm the attendance sheets of this group, beside whoever has the permission; null =
    /// nobody is named. He counts only while the group has a sheet of its own (`cutoff_day`). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub attendance_reviewer: Option<PayGroupAttendanceReviewer>,
    /// This reader may name and take away the attendance reviewer. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub may_change_attendance_reviewer: bool,
}

/// The attendance reviewer of a pay group.
#[derive(Debug, Clone, Copy, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayGroupAttendanceReviewerInput {
    /// An active member; null = nobody is named.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    #[serde(deserialize_with = "crate::pay_group_settings::stated")]
    pub membership_id: Option<Uuid>,
    /// The `version` that was read.
    pub expected_version: i32,
}

/// The switch and the approvers of a pay group.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayGroupApprovalInput {
    pub approval_required: bool,
    /// Active members in the order they decide, at most 20, nobody twice. At least one when `approval_required`.
    pub approver_membership_ids: Vec<Uuid>,
    /// The `version` that was read.
    pub expected_version: i32,
}

/// A manager as saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayGroupManagerInput {
    pub membership_id: Uuid,
    pub role: GroupRole,
}

/// All managers of a pay group.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayGroupManagersInput {
    /// Whoever is not in the list is a manager no longer. At most 100, nobody twice.
    pub managers: Vec<PayGroupManagerInput>,
    /// The `version` that was read.
    pub expected_version: i32,
}

/// Somebody who can be chosen as an approver or a payroll manager.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayGroupCandidate {
    pub membership_id: Uuid,
    /// Null when the user is not linked to an employee: no name is known of him here.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee: Option<EmployeeRef>,
    /// He has access to the company now. Only these can be chosen, so it is always true today.
    pub active: bool,
    /// false: he may not open approval requests (`approvals.type.read`), so he cannot be saved as an approver (400
    /// CANNOT_DECIDE); as a manager he can. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub can_decide: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayGroupCandidatePage {
    /// By employee number; users without an employee last.
    pub items: Vec<PayGroupCandidate>,
    pub page: PageInfo,
}

/// A pay group in which the caller is a payroll manager.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MyPayGroup {
    pub pay_group_id: Uuid,
    pub legal_entity_id: Uuid,
    pub name_ar: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
    pub role: GroupRole,
    pub rights: Vec<GroupRight>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MyPayGroupList {
    /// By legal entity, then by Arabic name.
    pub items: Vec<MyPayGroup>,
}

/// What stands on the group's row.
struct Stored {
    own_approval: bool,
    has_chain: bool,
    version: i32,
    reviewer: Option<Uuid>,
}

/// 404 unknown group. `lock`: held until the end of the transaction, so two people saving wait for each other and a run
/// being sent reads the approvers before or after a change, never in between.
async fn stored(tx: &mut TenantTx, group: Uuid, lock: bool) -> Result<Stored, AppError> {
    const READ: &str = "SELECT own_approval, approval_chain_id IS NOT NULL AS has_chain, people_version, \
         attendance_reviewer_membership_id \
         FROM payroll_pay_groups WHERE tenant_id = $1 AND id = $2";
    const HOLD: &str = "SELECT own_approval, approval_chain_id IS NOT NULL AS has_chain, people_version, \
         attendance_reviewer_membership_id \
         FROM payroll_pay_groups WHERE tenant_id = $1 AND id = $2 FOR NO KEY UPDATE";
    let query = if lock {
        sqlx::query(HOLD)
    } else {
        sqlx::query(READ)
    };
    let row = query
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(group)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("read the approval of a pay group"))?
        .ok_or_else(AppError::not_found)?;
    let read = || -> Result<Stored, sqlx::Error> {
        Ok(Stored {
            own_approval: row.try_get("own_approval")?,
            has_chain: row.try_get("has_chain")?,
            version: row.try_get("people_version")?,
            reviewer: row.try_get("attendance_reviewer_membership_id")?,
        })
    };
    read().map_err(query_failed("decode the approval of a pay group"))
}

/// Does the group have approvers of its own? Asked when a run is sent: true = the chain that belongs to the group.
pub(crate) async fn has_own_approval(tx: &mut TenantTx, group: Uuid) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT own_approval FROM payroll_pay_groups WHERE tenant_id = $1 AND id = $2 FOR SHARE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(group)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read the approval switch of a pay group"))
}

async fn approvers_of(
    tx: &mut TenantTx,
    group: Uuid,
    stored: &Stored,
) -> Result<Vec<Uuid>, AppError> {
    if !stored.has_chain {
        return Ok(Vec::new());
    }
    let chain = approvals::config::bound_chain(tx, APPROVAL_TYPE_CODE, group)
        .await?
        .ok_or_else(AppError::internal)?;
    Ok(chain
        .steps
        .iter()
        .filter_map(|step| step.membership_id)
        .collect())
}

async fn managers_of(
    tx: &mut TenantTx,
    group: Uuid,
) -> Result<Vec<PayGroupManagerInput>, AppError> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT membership_id, role FROM payroll_pay_group_managers WHERE tenant_id = $1 AND pay_group_id = $2 \
         ORDER BY position, created_at, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(group)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the managers of a pay group"))?;
    rows.into_iter()
        .map(|(membership_id, role)| {
            let role = GroupRole::from_db(&role).ok_or_else(AppError::internal)?;
            Ok(PayGroupManagerInput {
                membership_id,
                role,
            })
        })
        .collect()
}

/// Who may open and decide approval requests: the active members with `approvals.type.read`.
async fn deciders(tx: &mut TenantTx) -> Result<HashSet<Uuid>, AppError> {
    let holders = access::permission_holders(tx, approvals::TYPE_READ).await?;
    Ok(holders
        .into_iter()
        .map(|(holder, _)| holder.membership_id)
        .collect())
}

/// Those of `members` that are active members of the company; never a new hire who only fills his file (`prehire`).
async fn active_among(tx: &mut TenantTx, members: &[Uuid]) -> Result<HashSet<Uuid>, AppError> {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM user_memberships WHERE tenant_id = $1 AND id = ANY($2) AND status = 'active' \
         AND kind = 'member'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(members)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read which members are active"))?;
    Ok(ids.into_iter().collect())
}

/// May the caller give and take `role`? He may assign roles, and holds every right of it for the whole company.
async fn may_assign(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    role: GroupRole,
) -> Result<bool, AppError> {
    if !group_rights::holds(tx, caller, access::ROLE_ASSIGN).await? {
        return Ok(false);
    }
    for right in role.rights() {
        if !group_rights::holds(tx, caller, right.permission()).await? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// May the caller name the attendance reviewer? He may assign roles, and holds for the whole company what the reviewer gets.
async fn may_name_reviewer(tx: &mut TenantTx, caller: &Caller<'_>) -> Result<bool, AppError> {
    for permission in std::iter::once(access::ROLE_ASSIGN).chain(REVIEWER_GIVES) {
        if !group_rights::holds(tx, caller, permission).await? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The sheets of the pay groups that name `member` as their reviewer.
pub(crate) async fn sheets_reviewed_by(
    tx: &mut TenantTx,
    member: Uuid,
) -> Result<Vec<SheetOf>, AppError> {
    let groups: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT legal_entity_id, id FROM payroll_pay_groups WHERE tenant_id = $1 AND attendance_reviewer_membership_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(member)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read whose attendance sheets a member reviews"))?;
    Ok(groups
        .into_iter()
        .map(|(entity, group)| SheetOf {
            entity,
            group: Some(group),
        })
        .collect())
}

/// The named reviewer of the sheets of `group`, while he is an active member.
pub(crate) async fn active_reviewer_of(
    tx: &mut TenantTx,
    group: Uuid,
) -> Result<Option<Uuid>, AppError> {
    sqlx::query_scalar(
        "SELECT m.id FROM payroll_pay_groups g \
         JOIN user_memberships m ON m.tenant_id = g.tenant_id AND m.id = g.attendance_reviewer_membership_id \
         WHERE g.tenant_id = $1 AND g.id = $2 AND m.status = 'active' AND m.kind = 'member'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(group)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read the attendance reviewer of a pay group"))
}

async fn read(
    module: &Payroll,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    group: Uuid,
) -> Result<PayGroupPeople, AppError> {
    let stored = stored(tx, group, false).await?;
    let approvers = approvers_of(tx, group, &stored).await?;
    let managers = managers_of(tx, group).await?;
    let members: Vec<Uuid> = approvers
        .iter()
        .copied()
        .chain(managers.iter().map(|manager| manager.membership_id))
        .chain(stored.reviewer)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let active = active_among(tx, &members).await?;
    let able = deciders(tx).await?;
    let names: HashMap<Uuid, EmployeeRef> = if members.is_empty() {
        HashMap::new()
    } else {
        module.attendance.approvals.org.names(tx, &members).await?
    };
    let mut roles = Vec::with_capacity(GroupRole::ALL.len());
    for role in GroupRole::ALL {
        roles.push(PayGroupRole {
            role,
            rights: role.rights().to_vec(),
            may_assign: may_assign(tx, caller, role).await?,
        });
    }
    Ok(PayGroupPeople {
        pay_group_id: group,
        version: stored.version,
        approval_required: stored.own_approval,
        approvers: (1..)
            .zip(approvers)
            .map(|(position, membership_id)| PayGroupApprover {
                position,
                membership_id,
                employee: names.get(&membership_id).cloned(),
                active: active.contains(&membership_id),
                can_decide: able.contains(&membership_id),
            })
            .collect(),
        managers: managers
            .into_iter()
            .map(|manager| PayGroupManager {
                membership_id: manager.membership_id,
                employee: names.get(&manager.membership_id).cloned(),
                active: active.contains(&manager.membership_id),
                role: manager.role,
            })
            .collect(),
        roles,
        may_change_approval: group_rights::holds(tx, caller, approvals::TYPE_MANAGE).await?,
        attendance_reviewer: stored
            .reviewer
            .map(|membership_id| PayGroupAttendanceReviewer {
                membership_id,
                employee: names.get(&membership_id).cloned(),
                active: active.contains(&membership_id),
            }),
        may_change_attendance_reviewer: may_name_reviewer(tx, caller).await?,
    })
}

/// Needs `payroll.run.read`, or a role in this group. 404 unknown group (403 for whoever lacks the company right).
pub async fn get(
    module: &Payroll,
    caller: &Caller<'_>,
    pay_group_id: Uuid,
) -> Result<PayGroupPeople, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    group_rights::on_group(&mut tx, caller, GroupRight::View, pay_group_id).await?;
    let people = read(module, &mut tx, caller, pay_group_id).await?;
    tx.commit().await?;
    Ok(people)
}

/// Who can be chosen on the page of this group: the active members of the company, by name and employee number and nothing
/// else. For whoever may change the approvers (`approvals.type.manage`) or give roles (`platform.role.assign`) and sees the
/// group; he needs no right to read users. 404 unknown group; 400 `q` TOO_LONG.
pub async fn candidates(
    module: &Payroll,
    caller: &Caller<'_>,
    pay_group_id: Uuid,
    q: Option<&str>,
    page: &PageRequest,
) -> Result<PayGroupCandidatePage, AppError> {
    let wanted = needle(q)?;
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    if !group_rights::holds(&mut tx, caller, approvals::TYPE_MANAGE).await? {
        caller.require(&mut tx, access::ROLE_ASSIGN).await?;
    }
    group_rights::on_group(&mut tx, caller, GroupRight::View, pay_group_id).await?;
    stored(&mut tx, pay_group_id, false).await?;
    let members: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM user_memberships WHERE tenant_id = $1 AND status = 'active' AND kind = 'member' ORDER BY id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list who can be chosen"))?;
    let able = deciders(&mut tx).await?;
    let mut names = module
        .attendance
        .approvals
        .org
        .names(&mut tx, &members)
        .await?;
    tx.commit().await?;
    let mut found: Vec<PayGroupCandidate> = members
        .into_iter()
        .map(|membership_id| PayGroupCandidate {
            membership_id,
            employee: names.remove(&membership_id),
            active: true,
            can_decide: able.contains(&membership_id),
        })
        .filter(|one| match &one.employee {
            Some(name) => matches(
                wanted.as_deref(),
                [&name.employee_code, &name.full_name_ar, &name.full_name_en],
            ),
            None => wanted.is_none(),
        })
        .collect();
    // Stable, so users without an employee stay in the order of their ids.
    found.sort_by(|a, b| {
        let key = |one: &PayGroupCandidate| {
            let code = one.employee.as_ref().map(|name| name.employee_code.clone());
            (code.is_none(), code)
        };
        key(a).cmp(&key(b))
    });
    let (items, page) = page_of(found, page, |one| one.membership_id)?;
    Ok(PayGroupCandidatePage { items, page })
}

/// 409 `expected_version` [`STALE_VERSION`] when somebody changed the page since it was read.
fn refuse_stale(stored: &Stored, expected: i32) -> Result<(), AppError> {
    if stored.version == expected {
        return Ok(());
    }
    Err(conflict(
        "Somebody changed the approvers or the managers of this pay group since you read them. Read them again.",
        "expected_version",
        STALE_VERSION,
    ))
}

/// 400 `<field>[n]` DUPLICATE for whoever stands twice in the list.
fn refuse_twice(field: &str, members: impl Iterator<Item = Uuid>) -> Result<(), AppError> {
    let mut seen = HashSet::new();
    let twice: Vec<_> = members
        .enumerate()
        .filter(|(_, member)| !seen.insert(*member))
        .map(|(n, _)| field_error(format!("{field}[{n}]"), "DUPLICATE"))
        .collect();
    if twice.is_empty() {
        Ok(())
    } else {
        Err(AppError::validation(twice))
    }
}

/// The step of a named approver: it waits for him (no time limit), and goes to HR admin, else the owner, when he cannot
/// decide.
const fn step_of(membership_id: Uuid) -> StepSpec {
    StepSpec {
        actor: StepActor::Person,
        membership_id: Some(membership_id),
        role_code: None,
        manager_level: None,
        sla_days: 0,
        on_timeout: OnTimeout::Escalate,
        if_no_actor: None,
        reassign_to_membership_id: None,
    }
}

/// Changes the switch and the approvers. Needs `approvals.type.manage` (the right to change any approval path) and to
/// see the group. 404 unknown group; 409 `expected_version` [`STALE_VERSION`]; 400 `approver_membership_ids` REQUIRED (on
/// with nobody) or TOO_MANY, `approver_membership_ids[n]` DUPLICATE or NOT_FOUND (not an active member; asked of the
/// whole list when the list changes or the switch is on). A run already sent is not touched. Audited; the same again
/// changes nothing.
pub async fn set_approval(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    pay_group_id: Uuid,
    input: &PayGroupApprovalInput,
) -> Result<PayGroupPeople, AppError> {
    let wanted = &input.approver_membership_ids;
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, approvals::TYPE_MANAGE).await?;
    group_rights::on_group(&mut tx, caller, GroupRight::View, pay_group_id).await?;
    if wanted.len() > approvals::chain::MAX_STEPS {
        return Err(invalid("approver_membership_ids", "TOO_MANY"));
    }
    refuse_twice("approver_membership_ids", wanted.iter().copied())?;
    if input.approval_required && wanted.is_empty() {
        return Err(invalid("approver_membership_ids", "REQUIRED"));
    }
    // The type before the group's row: sending a run makes it first too.
    crate::ensure_setup(&mut tx).await?;
    let before = stored(&mut tx, pay_group_id, true).await?;
    refuse_stale(&before, input.expected_version)?;
    let approvers = approvers_of(&mut tx, pay_group_id, &before).await?;
    if approvers == *wanted && before.own_approval == input.approval_required {
        let people = read(module, &mut tx, caller, pay_group_id).await?;
        tx.commit().await?;
        return Ok(people);
    }
    if input.approval_required || approvers != *wanted {
        let active = active_among(&mut tx, wanted).await?;
        let gone: Vec<_> = wanted
            .iter()
            .enumerate()
            .filter(|(_, member)| !active.contains(member))
            .map(|(n, _)| field_error(format!("approver_membership_ids[{n}]"), "NOT_FOUND"))
            .collect();
        if !gone.is_empty() {
            return Err(AppError::validation(gone));
        }
        let able = deciders(&mut tx).await?;
        let unable: Vec<_> = wanted
            .iter()
            .enumerate()
            .filter(|(_, member)| !able.contains(member))
            .map(|(n, _)| field_error(format!("approver_membership_ids[{n}]"), CANNOT_DECIDE))
            .collect();
        if !unable.is_empty() {
            return Err(AppError::validation(unable));
        }
    }
    let chain: Option<Uuid> = if wanted.is_empty() {
        None
    } else if approvers == *wanted {
        approvals::config::bound_chain(&mut tx, APPROVAL_TYPE_CODE, pay_group_id)
            .await?
            .map(|chain| chain.id)
    } else {
        let steps = wanted.iter().copied().map(step_of).collect();
        let engine = &module.attendance.approvals;
        let code = APPROVAL_TYPE_CODE;
        let saved = approvals::config::save_bound_chain(
            engine,
            &mut tx,
            caller,
            meta,
            code,
            pay_group_id,
            CHAIN_NAME,
            steps,
        );
        Some(saved.await?.id)
    };
    sqlx::query(
        "UPDATE payroll_pay_groups SET own_approval = $3, approval_chain_id = $4, people_version = people_version + 1 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(pay_group_id)
    .bind(input.approval_required)
    .bind(chain)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("save the approval of a pay group"))?;
    let snapshot = |on: bool, people: &[Uuid]| json!({ "approval_required": on, "approver_membership_ids": people });
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: APPROVAL_UPDATED,
            entity_type: "payroll_pay_group",
            entity_id: Some(pay_group_id),
            before: Some(snapshot(before.own_approval, &approvers)),
            after: Some(snapshot(input.approval_required, wanted)),
        },
    )
    .await?;
    let people = read(module, &mut tx, caller, pay_group_id).await?;
    tx.commit().await?;
    Ok(people)
}

/// Saves the managers of the group: who is new, whose role changed and who is out. Needs `platform.role.assign`, and to
/// hold for the whole company every right of each role that is given or taken (403): nobody gives what he does not have.
/// What stays as it was is not judged. 404 unknown group; 409 `expected_version` [`STALE_VERSION`]; 400 `managers`
/// TOO_MANY, `managers[n]` DUPLICATE or NOT_FOUND (a new one who is not an active member). Read in the order saved here. A role counts from the next
/// request on. Audited; the same again changes nothing.
pub async fn set_managers(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    pay_group_id: Uuid,
    input: &PayGroupManagersInput,
) -> Result<PayGroupPeople, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, access::ROLE_ASSIGN).await?;
    group_rights::on_group(&mut tx, caller, GroupRight::View, pay_group_id).await?;
    if input.managers.len() > MAX_MANAGERS {
        return Err(invalid("managers", "TOO_MANY"));
    }
    refuse_twice("managers", input.managers.iter().map(|m| m.membership_id))?;
    let before = stored(&mut tx, pay_group_id, true).await?;
    refuse_stale(&before, input.expected_version)?;
    let now = managers_of(&mut tx, pay_group_id).await?;
    let out: Vec<PayGroupManagerInput> = now
        .iter()
        .filter(|one| !input.managers.contains(one))
        .copied()
        .collect();
    let new: Vec<(usize, PayGroupManagerInput)> = input
        .managers
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, one)| !now.contains(one))
        .collect();
    if now == input.managers {
        let people = read(module, &mut tx, caller, pay_group_id).await?;
        tx.commit().await?;
        return Ok(people);
    }
    let touched: HashSet<GroupRole> = out
        .iter()
        .chain(new.iter().map(|(_, one)| one))
        .map(|one| one.role)
        .collect();
    for role in touched {
        if !may_assign(&mut tx, caller, role).await? {
            tracing::info!("access denied: the pay group role gives more than the caller holds");
            return Err(access::AccessDenied.into());
        }
    }
    let members: Vec<Uuid> = new.iter().map(|(_, one)| one.membership_id).collect();
    let active = active_among(&mut tx, &members).await?;
    let gone: Vec<_> = new
        .iter()
        .filter(|(_, one)| !active.contains(&one.membership_id))
        .map(|(n, _)| field_error(format!("managers[{n}]"), "NOT_FOUND"))
        .collect();
    if !gone.is_empty() {
        return Err(AppError::validation(gone));
    }
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let leaving: Vec<Uuid> = out.iter().map(|one| one.membership_id).collect();
    sqlx::query(
        "DELETE FROM payroll_pay_group_managers WHERE tenant_id = $1 AND pay_group_id = $2 AND membership_id = ANY($3)",
    )
    .bind(tenant)
    .bind(pay_group_id)
    .bind(&leaving)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("take the role of a manager"))?;
    let roles: Vec<&str> = new.iter().map(|(_, one)| one.role.as_db()).collect();
    sqlx::query(
        "INSERT INTO payroll_pay_group_managers (tenant_id, pay_group_id, membership_id, role, created_by_membership_id) \
         SELECT $1, $2, n.membership_id, n.role, $5 FROM unnest($3::uuid[], $4::text[]) AS n(membership_id, role)",
    )
    .bind(tenant)
    .bind(pay_group_id)
    .bind(&members)
    .bind(&roles)
    .bind(caller.principal.membership_id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("give a role to a manager"))?;
    let order: Vec<Uuid> = input.managers.iter().map(|one| one.membership_id).collect();
    sqlx::query(
        "UPDATE payroll_pay_group_managers m SET position = n.position \
         FROM unnest($3::uuid[]) WITH ORDINALITY AS n(membership_id, position) \
         WHERE m.tenant_id = $1 AND m.pay_group_id = $2 AND m.membership_id = n.membership_id",
    )
    .bind(tenant)
    .bind(pay_group_id)
    .bind(&order)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("keep the order of the managers"))?;
    sqlx::query(
        "UPDATE payroll_pay_groups SET people_version = people_version + 1 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(pay_group_id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("count a change of the managers"))?;
    let list = |people: &[PayGroupManagerInput]| {
        let rows = people
            .iter()
            .map(|one| json!({ "membership_id": one.membership_id, "role": one.role }));
        json!({ "managers": rows.collect::<Vec<_>>() })
    };
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: MANAGERS_UPDATED,
            entity_type: "payroll_pay_group",
            entity_id: Some(pay_group_id),
            before: Some(list(&now)),
            after: Some(list(&input.managers)),
        },
    )
    .await?;
    let people = read(module, &mut tx, caller, pay_group_id).await?;
    tx.commit().await?;
    Ok(people)
}

/// Names who reviews the attendance sheets of the group, or nobody. Needs `platform.role.assign`, `payroll.run.read` for the group, whose people the
/// answer shows, and to hold for the whole company everything he gets ([`REVIEWER_GIVES`], 403): nobody gives what he does not have. 404 unknown group; 409 `expected_version`
/// [`STALE_VERSION`]; 400 `membership_id` NOT_FOUND (not an active member). He counts from the next request on. Audited; the same
/// again changes nothing.
pub async fn set_attendance_reviewer(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    pay_group_id: Uuid,
    input: &PayGroupAttendanceReviewerInput,
) -> Result<PayGroupPeople, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, access::ROLE_ASSIGN).await?;
    if !may_name_reviewer(&mut tx, caller).await? {
        tracing::info!("access denied: the attendance reviewer gets more than the caller holds");
        return Err(access::AccessDenied.into());
    }
    group_rights::on_group(&mut tx, caller, GroupRight::View, pay_group_id).await?;
    let before = stored(&mut tx, pay_group_id, true).await?;
    refuse_stale(&before, input.expected_version)?;
    if before.reviewer != input.membership_id {
        if let Some(member) = input.membership_id
            && !active_among(&mut tx, &[member]).await?.contains(&member)
        {
            return Err(invalid("membership_id", "NOT_FOUND"));
        }
        sqlx::query(
            "UPDATE payroll_pay_groups SET attendance_reviewer_membership_id = $3, people_version = people_version + 1 \
             WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(pay_group_id)
        .bind(input.membership_id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("save the attendance reviewer of a pay group"))?;
        let snapshot =
            |member: Option<Uuid>| json!({ "attendance_reviewer_membership_id": member });
        audit::record(
            &mut tx,
            &Actor::from_principal(&caller.principal),
            meta,
            AuditEvent {
                action: REVIEWER_UPDATED,
                entity_type: "payroll_pay_group",
                entity_id: Some(pay_group_id),
                before: Some(snapshot(before.reviewer)),
                after: Some(snapshot(input.membership_id)),
            },
        )
        .await?;
    }
    let people = read(module, &mut tx, caller, pay_group_id).await?;
    tx.commit().await?;
    Ok(people)
}

/// The pay groups in which the caller himself is a payroll manager, with what his role gives. Empty for whoever is none
/// but may read his own payslips, also for whoever holds the payroll rights of the company; 403 for anybody else.
pub async fn mine(module: &Payroll, caller: &Caller<'_>) -> Result<MyPayGroupList, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let roles: HashMap<Uuid, GroupRole> = group_rights::roles_of(&mut tx, caller)
        .await?
        .into_iter()
        .collect();
    let groups = if roles.is_empty() {
        caller.grants(&mut tx, crate::PAYSLIP_READ_OWN).await?;
        Vec::new()
    } else {
        crate::pay_groups::all(&mut tx, None).await?
    };
    tx.commit().await?;
    let items = groups
        .into_iter()
        .filter_map(|group| {
            let role = *roles.get(&group.id)?;
            Some(MyPayGroup {
                pay_group_id: group.id,
                legal_entity_id: group.legal_entity_id,
                name_ar: group.name_ar,
                name_en: group.name_en,
                role,
                rights: role.rights().to_vec(),
            })
        })
        .collect();
    Ok(MyPayGroupList { items })
}
