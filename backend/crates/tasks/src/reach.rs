//! Who may see and act on a task, and to whom a caller may give one (spec 11 §3.2, D5, D6). Every
//! check reads the caller's grants through the access port and the people directory; nothing here
//! writes.

use access::{Caller, DataScope, Grants, Permission, Target};
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::store::TaskRow;
use crate::{TASK_CREATE_ANY, TASK_MANAGE, TASK_READ, invalid};

/// The caller's grants of `permission` (empty when not held — never an error).
pub(crate) async fn grants(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    permission: Permission,
) -> Result<Grants, AppError> {
    caller
        .access
        .grants(tx, &caller.principal, permission)
        .await
}

/// Whether `grants` cover the subject employee of a task. A task without a subject is covered only
/// by a company-wide grant.
pub(crate) async fn covers_subject(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    grants: &Grants,
    subject_employee_id: Option<Uuid>,
) -> Result<bool, AppError> {
    if grants.is_empty() {
        return Ok(false);
    }
    let Some(employee) = subject_employee_id else {
        return Ok(grants.has_all());
    };
    let Some(subject) = people::directory::subject_of_employee(tx, employee).await? else {
        return Ok(false);
    };
    Ok(grants.covers(&caller.principal, &Target::Subject(subject)))
}

/// What the caller is to a task.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Relation {
    pub assignee: bool,
    pub creator: bool,
    /// Holds the pool role of the task (whether or not someone took it).
    pub pool_member: bool,
    /// `tasks.task.read` covers the subject.
    pub reader: bool,
    /// `tasks.task.manage` covers the subject.
    pub manager: bool,
    /// Was sent the result (T-0199): sees the result and nothing else of the task.
    pub receiver: bool,
}

impl Relation {
    /// Reads the whole task (a receiver alone does not).
    pub fn can_read(&self) -> bool {
        self.assignee || self.creator || self.pool_member || self.reader || self.manager
    }
}

/// The caller's [`Relation`] to `row`.
pub(crate) async fn relation(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    row: &TaskRow,
    my_roles: &[Uuid],
) -> Result<Relation, AppError> {
    let me = caller.principal.membership_id;
    let read = grants(tx, caller, TASK_READ).await?;
    let manage = grants(tx, caller, TASK_MANAGE).await?;
    Ok(Relation {
        assignee: row.assignee_membership_id == Some(me),
        creator: row.creator_membership_id == Some(me),
        pool_member: row
            .pool_role_id
            .is_some_and(|role| my_roles.contains(&role)),
        reader: covers_subject(tx, caller, &read, row.subject_employee_id).await?,
        manager: covers_subject(tx, caller, &manage, row.subject_employee_id).await?,
        receiver: row.result_receiver_ids.contains(&me),
    })
}

/// The records the caller must not know of because they are about himself: no task of one of them is shown to him.
pub(crate) async fn kept_from(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
) -> Result<Vec<Uuid>, AppError> {
    let me = caller.principal.membership_id;
    approvals::requests::untold_about(tx, &people::directory::PeopleDirectory, me).await
}

/// 404 when `row` is a task of one of those records.
async fn forbid_kept(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    row: &TaskRow,
) -> Result<(), AppError> {
    let records = row.records();
    if !records.is_empty()
        && kept_from(tx, caller)
            .await?
            .iter()
            .any(|id| records.contains(id))
    {
        return Err(AppError::not_found());
    }
    Ok(())
}

/// The caller's relation, or 404 when he may neither read the task nor was sent its result. The
/// caller of this function hides everything but the result from a receiver ([`Relation::can_read`]).
pub(crate) async fn visible(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    row: &TaskRow,
) -> Result<Relation, AppError> {
    crate::gate(tx, caller).await?;
    forbid_kept(tx, caller, row).await?;
    let my_roles = access::pools::roles_of(tx, caller.principal.membership_id).await?;
    let relation = relation(tx, caller, row, &my_roles).await?;
    if relation.can_read() || relation.receiver {
        Ok(relation)
    } else {
        Err(AppError::not_found())
    }
}

/// The caller's relation, or 404 when he may not read the task (no hint it exists).
pub(crate) async fn readable(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    row: &TaskRow,
) -> Result<(Relation, Vec<Uuid>), AppError> {
    crate::gate(tx, caller).await?;
    forbid_kept(tx, caller, row).await?;
    let my_roles = access::pools::roles_of(tx, caller.principal.membership_id).await?;
    let relation = relation(tx, caller, row, &my_roles).await?;
    if relation.can_read() {
        Ok((relation, my_roles))
    } else {
        Err(AppError::not_found())
    }
}

/// The employees of the caller's own team (manager chain under him) and his direct manager's
/// membership.
pub(crate) async fn team_and_manager(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
) -> Result<(Vec<Uuid>, Option<Uuid>), AppError> {
    let team =
        people::insights::scope_of(tx, &caller.principal, &Grants::new(vec![DataScope::Team]))
            .await?
            .ids()
            .unwrap_or_default();
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    let manager = match own {
        Some(own) => people::directory::subject_of_employee(tx, own)
            .await?
            .and_then(|subject| subject.managers.first().copied()),
        None => None,
    };
    Ok((team, manager))
}

/// D6 for a person: anyone may assign to himself; with `tasks.task.create_any` to anyone its scope
/// covers; otherwise only to his own team and his direct manager. 422 `field` OUT_OF_REACH else.
pub(crate) async fn check_assignee(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    membership_id: Uuid,
    field: &str,
) -> Result<(), AppError> {
    if !access::pools::is_active_member(tx, membership_id).await? {
        return Err(invalid(field, "NOT_FOUND"));
    }
    if membership_id == caller.principal.membership_id {
        return Ok(());
    }
    let employee = people::directory::employee_of_membership(tx, membership_id).await?;
    let any = grants(tx, caller, TASK_CREATE_ANY).await?;
    if !any.is_empty() && (any.has_all() || covers_subject(tx, caller, &any, employee).await?) {
        return Ok(());
    }
    let (team, manager) = team_and_manager(tx, caller).await?;
    if manager == Some(membership_id) || employee.is_some_and(|id| team.contains(&id)) {
        return Ok(());
    }
    Err(invalid(field, "OUT_OF_REACH"))
}

/// D6 for a role pool: needs `tasks.task.create_any` or `tasks.task.manage` (any scope), and the
/// role must exist. 422 `field` OUT_OF_REACH / NOT_FOUND.
pub(crate) async fn check_pool(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    role_id: Uuid,
    field: &str,
) -> Result<(), AppError> {
    if access::pools::names(tx, &[role_id]).await?.is_empty() {
        return Err(invalid(field, "NOT_FOUND"));
    }
    let any = grants(tx, caller, TASK_CREATE_ANY).await?;
    let manage = grants(tx, caller, TASK_MANAGE).await?;
    if any.is_empty() && manage.is_empty() {
        return Err(invalid(field, "OUT_OF_REACH"));
    }
    Ok(())
}

/// The subject of a manual task: the caller himself, someone of his team, or someone covered by his
/// `tasks.task.create_any` / `tasks.task.read` scope. 422 `subject_employee_id` else.
pub(crate) async fn check_subject(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    employee_id: Uuid,
) -> Result<(), AppError> {
    const FIELD: &str = "subject_employee_id";
    if people::directory::employee_facts(tx, employee_id)
        .await?
        .is_none()
    {
        return Err(invalid(FIELD, "NOT_FOUND"));
    }
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    if own == Some(employee_id) {
        return Ok(());
    }
    for permission in [TASK_CREATE_ANY, TASK_READ] {
        let held = grants(tx, caller, permission).await?;
        if covers_subject(tx, caller, &held, Some(employee_id)).await? {
            return Ok(());
        }
    }
    let (team, _) = team_and_manager(tx, caller).await?;
    if team.contains(&employee_id) {
        return Ok(());
    }
    Err(invalid(FIELD, "OUT_OF_REACH"))
}
