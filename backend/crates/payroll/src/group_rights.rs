//! What a payroll manager of ONE pay group may do (T-0250 S3, T-0280, migration 0127). The role stands in
//! `payroll_pay_group_managers`; what it gives is [`GroupRole::rights`], and nothing else.
//!
//! - Each right is a payroll right of the company ([`GroupRight::permission`]) narrowed to the runs of that group. A
//!   caller who holds the permission for the whole company passes as before; for everybody else [`on_run`] and
//!   [`on_group`] look for his role in the group of that run. Every other service of the crate (and every other
//!   module) still asks [`access::Caller::require`], which a role here never answers: a new service is closed to group
//!   managers until it asks this module.
//! - So a role reaches the runs of its group only: never another group, legal entity or company, and nothing that is
//!   about an employee outside a run of the group (holds, corrections, pay components, moves between groups).
//! - Deciding an approval is no right of a role: the approvals engine decides who may, and it keeps the sender out.

use access::{Caller, Permission};
use db::TenantTx;
use kernel::{AppError, ErrorCode};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    COMPONENT_MANAGE, RUN_EDIT_AMOUNTS, RUN_EXPORT, RUN_LOCK, RUN_MANAGE, RUN_PAY_OUTSIDE,
    RUN_READ, payments, query_failed,
};

/// One thing a role allows, on the runs of its pay group only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum GroupRight {
    /// See the group and its runs: the table, payslips, comparison, checks and payments.
    View,
    /// Open a run or a trial run of the group, calculate it and send it for approval.
    Prepare,
    /// Add, change and delete the additions, deductions and overtime of an open run.
    EditAmounts,
    /// Lock an approved run.
    Lock,
    /// The bank transfer file and the run summary PDF.
    Export,
    /// Record salaries as paid or received, and take it back.
    RecordPayments,
    /// Record what was paid by hand outside a locked run, and take it back.
    PayOutside,
    /// The calculation settings of the group.
    ChangeSettings,
}

impl GroupRight {
    /// The company-wide permission the right is a part of: who holds it needs no role in a group, and only who holds it
    /// may give a role with the right.
    pub(crate) const fn permission(self) -> Permission {
        match self {
            GroupRight::View => RUN_READ,
            GroupRight::Prepare => RUN_MANAGE,
            GroupRight::EditAmounts => RUN_EDIT_AMOUNTS,
            GroupRight::Lock => RUN_LOCK,
            GroupRight::Export => RUN_EXPORT,
            GroupRight::RecordPayments => payments::PAYMENT_RECORD,
            GroupRight::PayOutside => RUN_PAY_OUTSIDE,
            GroupRight::ChangeSettings => COMPONENT_MANAGE,
        }
    }
}

/// The role of a payroll manager in one pay group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum GroupRole {
    PayrollAdmin,
    RunExecutor,
    RunViewer,
    PayrollAccountant,
    PaymentOfficer,
}

impl GroupRole {
    /// In the order the page lists them.
    pub const ALL: [GroupRole; 5] = [
        GroupRole::PayrollAdmin,
        GroupRole::RunExecutor,
        GroupRole::RunViewer,
        GroupRole::PayrollAccountant,
        GroupRole::PaymentOfficer,
    ];

    /// As stored (migration 0127 CHECK) and sent.
    pub const fn as_db(self) -> &'static str {
        match self {
            GroupRole::PayrollAdmin => "PAYROLL_ADMIN",
            GroupRole::RunExecutor => "RUN_EXECUTOR",
            GroupRole::RunViewer => "RUN_VIEWER",
            GroupRole::PayrollAccountant => "PAYROLL_ACCOUNTANT",
            GroupRole::PaymentOfficer => "PAYMENT_OFFICER",
        }
    }

    pub(crate) fn from_db(value: &str) -> Option<Self> {
        GroupRole::ALL
            .into_iter()
            .find(|role| role.as_db() == value)
    }

    /// THE table of what each role gives: checked here and shown on the page ("about the roles").
    pub const fn rights(self) -> &'static [GroupRight] {
        match self {
            GroupRole::PayrollAdmin => &[
                GroupRight::View,
                GroupRight::Prepare,
                GroupRight::EditAmounts,
                GroupRight::Lock,
                GroupRight::Export,
                GroupRight::RecordPayments,
                GroupRight::PayOutside,
                GroupRight::ChangeSettings,
            ],
            GroupRole::RunExecutor => &[
                GroupRight::View,
                GroupRight::Prepare,
                GroupRight::EditAmounts,
                GroupRight::Lock,
                GroupRight::Export,
            ],
            GroupRole::RunViewer | GroupRole::PayrollAccountant => {
                &[GroupRight::View, GroupRight::Export]
            }
            GroupRole::PaymentOfficer => &[
                GroupRight::View,
                GroupRight::RecordPayments,
                GroupRight::PayOutside,
            ],
        }
    }

    pub fn gives(self, right: GroupRight) -> bool {
        self.rights().contains(&right)
    }
}

/// 403 unless the caller holds the right for the whole company or by his role in the pay group of run `run_id`. An
/// unknown run answers 403 to whoever lacks the company right, so the answer never tells whether a run exists.
pub(crate) async fn on_run(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    right: GroupRight,
    run_id: Uuid,
) -> Result<(), AppError> {
    let Some(refusal) = refused_for_company(tx, caller, right).await? else {
        return Ok(());
    };
    let group: Option<Uuid> = sqlx::query_scalar(
        "SELECT pay_group_id FROM payroll_runs WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the pay group of a run"))?;
    match group {
        Some(group) if by_role(tx, caller, right, group).await? => Ok(()),
        _ => Err(refusal),
    }
}

/// As [`on_run`], for the pay group itself.
pub(crate) async fn on_group(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    right: GroupRight,
    pay_group_id: Uuid,
) -> Result<(), AppError> {
    match refused_for_company(tx, caller, right).await? {
        None => Ok(()),
        Some(_) if by_role(tx, caller, right, pay_group_id).await? => Ok(()),
        Some(refusal) => Err(refusal),
    }
}

/// [`on_run`] as a question.
pub(crate) async fn may_on_run(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    right: GroupRight,
    run_id: Uuid,
) -> Result<bool, AppError> {
    allowed(on_run(tx, caller, right, run_id).await)
}

/// [`on_group`] as a question.
pub(crate) async fn may_on_group(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    right: GroupRight,
    pay_group_id: Uuid,
) -> Result<bool, AppError> {
    allowed(on_group(tx, caller, right, pay_group_id).await)
}

/// The caller holds the permission for the whole company.
pub(crate) async fn holds(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    permission: Permission,
) -> Result<bool, AppError> {
    allowed(caller.require(tx, permission).await)
}

/// [`groups_with`] as a question: an empty list when there is none.
pub(crate) async fn groups_of(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    right: GroupRight,
) -> Result<Option<Vec<Uuid>>, AppError> {
    match groups_with(tx, caller, right).await {
        Err(error) if error.code == ErrorCode::Forbidden => Ok(Some(Vec::new())),
        answer => answer,
    }
}

/// The pay groups in which the caller has the right: `None` = every one (company-wide). 403 when there is none.
pub(crate) async fn groups_with(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    right: GroupRight,
) -> Result<Option<Vec<Uuid>>, AppError> {
    let Some(refusal) = refused_for_company(tx, caller, right).await? else {
        return Ok(None);
    };
    let groups: Vec<Uuid> = roles_of(tx, caller)
        .await?
        .into_iter()
        .filter(|(_, role)| role.gives(right))
        .map(|(group, _)| group)
        .collect();
    if groups.is_empty() {
        return Err(refusal);
    }
    Ok(Some(groups))
}

/// The caller's role in each pay group he is a manager of.
pub(crate) async fn roles_of(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
) -> Result<Vec<(Uuid, GroupRole)>, AppError> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT g.pay_group_id, g.role FROM payroll_pay_group_managers g \
           JOIN user_memberships m ON m.tenant_id = g.tenant_id AND m.id = g.membership_id \
         WHERE g.tenant_id = $1 AND g.membership_id = $2 AND m.status = 'active'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(caller.principal.membership_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the pay groups of a manager"))?;
    // A role this release does not know gives nothing.
    Ok(rows
        .into_iter()
        .filter_map(|(group, role)| Some((group, GroupRole::from_db(&role)?)))
        .collect())
}

/// (pay group, membership, role) of every active payroll manager whose role gives one of `rights` in that group. One statement.
pub(crate) async fn managers_with(
    tx: &mut TenantTx,
    rights: &[GroupRight],
) -> Result<Vec<(Uuid, Uuid, GroupRole)>, AppError> {
    let rows: Vec<(Uuid, Uuid, String)> = sqlx::query_as(
        "SELECT g.pay_group_id, g.membership_id, g.role FROM payroll_pay_group_managers g \
           JOIN user_memberships m ON m.tenant_id = g.tenant_id AND m.id = g.membership_id \
         WHERE g.tenant_id = $1 AND m.status = 'active'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the managers of pay groups"))?;
    Ok(rows
        .into_iter()
        .filter_map(|(group, member, role)| Some((group, member, GroupRole::from_db(&role)?)))
        .filter(|(_, _, role)| rights.iter().any(|right| role.gives(*right)))
        .collect())
}

async fn by_role(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    right: GroupRight,
    pay_group_id: Uuid,
) -> Result<bool, AppError> {
    Ok(roles_of(tx, caller)
        .await?
        .into_iter()
        .any(|(group, role)| group == pay_group_id && role.gives(right)))
}

/// The 403 of the company-wide check; `None` = he holds the right everywhere.
async fn refused_for_company(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    right: GroupRight,
) -> Result<Option<AppError>, AppError> {
    match caller.require(tx, right.permission()).await {
        Ok(()) => Ok(None),
        Err(error) if error.code == ErrorCode::Forbidden => Ok(Some(error)),
        Err(error) => Err(error),
    }
}

fn allowed(answer: Result<(), AppError>) -> Result<bool, AppError> {
    match answer {
        Ok(()) => Ok(true),
        Err(error) if error.code == ErrorCode::Forbidden => Ok(false),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_role_reads_and_gives_more_than_reading() {
        for role in GroupRole::ALL {
            assert_eq!(GroupRole::from_db(role.as_db()), Some(role));
            assert_eq!(serde_json::to_value(role).unwrap(), role.as_db());
            assert!(role.gives(GroupRight::View), "{role:?}");
            assert!(role.rights().len() > 1, "{role:?}");
        }
        assert_eq!(GroupRole::from_db("OWNER"), None);
    }

    #[test]
    fn who_pays_does_not_prepare_and_who_reads_changes_nothing() {
        let changing = [
            GroupRight::Prepare,
            GroupRight::EditAmounts,
            GroupRight::Lock,
            GroupRight::ChangeSettings,
        ];
        for role in [
            GroupRole::PaymentOfficer,
            GroupRole::RunViewer,
            GroupRole::PayrollAccountant,
        ] {
            assert!(changing.iter().all(|right| !role.gives(*right)), "{role:?}");
        }
        assert!(!GroupRole::RunExecutor.gives(GroupRight::RecordPayments));
        assert!(!GroupRole::RunExecutor.gives(GroupRight::PayOutside));
        assert!(!GroupRole::RunExecutor.gives(GroupRight::ChangeSettings));
        assert!(!GroupRole::RunViewer.gives(GroupRight::RecordPayments));
    }
}
