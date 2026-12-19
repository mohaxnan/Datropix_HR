//! Papers and photos of a damage case (card T-0154): custody's answer to the `files` module, which asks it
//! before every access. The employee concerned and the holders of `custody.damage.manage` over him open
//! them: he sees what he is charged with. Only the holders add files, never to their own case, while the
//! case is open or charged; they remove files only before the decision, so what it rests on stays.

use access::{Caller, Target};
use db::TenantTx;
use files::{FileAction, FileOwner, OwnerFuture};
use kernel::AppError;
use uuid::Uuid;

use crate::{
    ASSIGNMENT_READ, DAMAGE_MANAGE, conflict, covers, own_employee, query_failed, refuse_own,
};

/// The `owner_type` of these files. Stored with every file: never changes.
pub const OWNER_TYPE: &str = "custody_damage_case";

/// Registered in `api::file_owners()`.
#[derive(Debug, Clone, Copy, Default)]
pub struct DamageFiles;

impl FileOwner for DamageFiles {
    fn owner_type(&self) -> &'static str {
        OWNER_TYPE
    }

    fn authorize<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        caller: &'a Caller<'a>,
        owner_id: Uuid,
        action: FileAction,
    ) -> OwnerFuture<'a> {
        Box::pin(authorize(tx, caller, owner_id, action))
    }
}

/// 404 for an unknown case and for everyone who may not read it.
async fn authorize(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    case_id: Uuid,
    action: FileAction,
) -> Result<(), AppError> {
    let employee: Option<Uuid> = sqlx::query_scalar(
        "SELECT employee_id FROM custody_damage_cases WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(case_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the case of a file"))?;
    let employee = employee.ok_or_else(AppError::not_found)?;
    let subject = people::directory::subject_of_employee(tx, employee)
        .await?
        .ok_or_else(AppError::internal)?;
    let target = Target::Subject(subject);
    let own = own_employee(tx, caller).await? == Some(employee);
    let manages = covers(tx, caller, DAMAGE_MANAGE, &target).await?;
    if !manages && !(own && covers(tx, caller, ASSIGNMENT_READ, &target).await?) {
        return Err(AppError::not_found());
    }
    if action == FileAction::Open {
        return Ok(());
    }
    if !manages {
        return Err(access::AccessDenied.into());
    }
    refuse_own(tx, caller, employee, "employee_id").await?;
    // The case is not decided or closed until the file's change is committed.
    let status: String = sqlx::query_scalar(
        "SELECT status FROM custody_damage_cases WHERE tenant_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(case_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("lock the case of a file"))?;
    let allowed = match action {
        FileAction::Remove => status == "OPEN",
        _ => status == "OPEN" || status == "CHARGED",
    };
    if allowed {
        Ok(())
    } else {
        Err(conflict(
            "The files of a decided case stay, and a closed case takes no more.",
            "status",
            "CASE_CLOSED",
        ))
    }
}
