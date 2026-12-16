//! What the custody module tells people and other modules, in the caller's transaction: in-app
//! notices (ids, codes and dates only) and outbox events with ids only.

use alerts::recipients::Holders;
use alerts::{EntityType, Notice, NotificationKind, NotificationParams};
use db::TenantTx;
use jobs::{DomainEvent, EventType};
use kernel::AppError;
use serde_json::Value;
use uuid::Uuid;

use crate::{ASSIGNMENT_MANAGE, DAMAGE_MANAGE};

fn notice(
    kind: NotificationKind,
    entity: EntityType,
    id: Uuid,
    employee_id: Uuid,
    params: NotificationParams,
    once_per: Option<String>,
) -> Notice {
    let notice = Notice::new(kind, entity, id)
        .about(Some(employee_id))
        .with(params);
    match once_per {
        Some(discriminator) => notice.once_per(discriminator),
        None => notice,
    }
}

/// Notifies the employee's own user about an assignment (no user = nobody to tell).
pub(crate) async fn to_employee(
    tx: &mut TenantTx,
    kind: NotificationKind,
    assignment_id: Uuid,
    employee_id: Uuid,
    params: NotificationParams,
    once_per: Option<String>,
) -> Result<(), AppError> {
    to_employee_about(
        tx,
        kind,
        EntityType::CustodyAssignment,
        assignment_id,
        employee_id,
        params,
        once_per,
    )
    .await
}

/// Notifies the employee's own user about a custody record.
pub(crate) async fn to_employee_about(
    tx: &mut TenantTx,
    kind: NotificationKind,
    entity: EntityType,
    id: Uuid,
    employee_id: Uuid,
    params: NotificationParams,
    once_per: Option<String>,
) -> Result<(), AppError> {
    let Some(membership) = people::directory::employee_facts(tx, employee_id)
        .await?
        .and_then(|facts| facts.membership_id)
    else {
        return Ok(());
    };
    let notice = notice(kind, entity, id, employee_id, params, once_per);
    alerts::notify(tx, &notice, &[membership]).await?;
    Ok(())
}

/// Notifies whoever may answer an objection of the employee: the holders of `custody.damage.manage`
/// whose scope covers him, except himself and `except` (who decided the charge).
pub(crate) async fn to_damage_managers(
    tx: &mut TenantTx,
    kind: NotificationKind,
    case_id: Uuid,
    employee_id: Uuid,
    params: NotificationParams,
    except: Option<Uuid>,
) -> Result<(), AppError> {
    let Some(subject) = people::directory::subject_of_employee(tx, employee_id).await? else {
        return Ok(());
    };
    let mut managers = Holders::of(tx, DAMAGE_MANAGE).await?.covering(&subject);
    managers.retain(|membership| {
        Some(*membership) != subject.membership_id && Some(*membership) != except
    });
    let notice = notice(
        kind,
        EntityType::CustodyDamageCase,
        case_id,
        employee_id,
        params,
        None,
    );
    alerts::notify(tx, &notice, &managers).await?;
    Ok(())
}

/// Notifies whoever handles the employee's custody: the holders of `custody.assignment.manage`
/// whose scope covers him, except himself.
pub(crate) async fn to_custody_officers(
    tx: &mut TenantTx,
    kind: NotificationKind,
    entity: EntityType,
    id: Uuid,
    employee_id: Uuid,
    params: NotificationParams,
    once_per: Option<String>,
) -> Result<(), AppError> {
    let Some(subject) = people::directory::subject_of_employee(tx, employee_id).await? else {
        return Ok(());
    };
    let mut officers = Holders::of(tx, ASSIGNMENT_MANAGE).await?.covering(&subject);
    officers.retain(|membership| Some(*membership) != subject.membership_id);
    let notice = notice(kind, entity, id, employee_id, params, once_per);
    alerts::notify(tx, &notice, &officers).await?;
    Ok(())
}

/// Publishes a custody outbox event (ids only).
pub(crate) async fn publish(
    tx: &mut TenantTx,
    event: EventType,
    payload: Value,
) -> Result<(), AppError> {
    jobs::publish(tx, DomainEvent::new(event, payload))
        .await
        .map_err(|_| AppError::internal())?;
    Ok(())
}
