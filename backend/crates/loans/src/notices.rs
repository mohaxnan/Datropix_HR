//! What the loans module tells people and other modules (card T-0154), in the caller's
//! transaction: in-app notices to the employee's own user (ids, codes and months only — never an
//! amount or a reason, spec 13 §19) and outbox events with ids only (spec 11 tasks subscribe).

use alerts::{EntityType, Notice, NotificationKind, NotificationParams};
use db::TenantTx;
use jobs::{DomainEvent, EventType};
use kernel::AppError;
use serde_json::json;
use uuid::Uuid;

/// Notifies the employee's own user (no user = nobody to tell).
pub(crate) async fn to_employee(
    tx: &mut TenantTx,
    kind: NotificationKind,
    loan_id: Uuid,
    employee_id: Uuid,
    params: NotificationParams,
    once_per: Option<String>,
) -> Result<(), AppError> {
    let Some(facts) = people::directory::employee_facts(tx, employee_id).await? else {
        return Ok(());
    };
    let Some(membership) = facts.membership_id else {
        return Ok(());
    };
    let mut notice = Notice::new(kind, EntityType::Loan, loan_id)
        .about(Some(employee_id))
        .with(params);
    if let Some(discriminator) = once_per {
        notice = notice.once_per(discriminator);
    }
    alerts::notify(tx, &notice, &[membership]).await?;
    Ok(())
}

/// Publishes a loans outbox event: `{loan_id, employee_id, change_request_id?}`.
pub(crate) async fn publish(
    tx: &mut TenantTx,
    event: EventType,
    loan_id: Uuid,
    employee_id: Uuid,
    change_request_id: Option<Uuid>,
) -> Result<(), AppError> {
    jobs::publish(
        tx,
        DomainEvent::new(
            event,
            json!({
                "loan_id": loan_id, "employee_id": employee_id,
                "change_request_id": change_request_id,
            }),
        ),
    )
    .await
    .map_err(|_| AppError::internal())?;
    Ok(())
}

/// `YYYY-MM` of a month's first day.
pub(crate) fn period(month: chrono::NaiveDate) -> String {
    use chrono::Datelike;
    format!("{:04}-{:02}", month.year(), month.month())
}

/// LOAN_COMPLETED + `loan.completed` for each of `loans` (id, employee) that was just completed.
pub(crate) async fn completed(tx: &mut TenantTx, loans: &[(Uuid, Uuid)]) -> Result<(), AppError> {
    for (loan, employee) in loans {
        to_employee(
            tx,
            NotificationKind::LoanCompleted,
            *loan,
            *employee,
            NotificationParams::default(),
            None,
        )
        .await?;
        publish(tx, crate::LOAN_COMPLETED_EVENT, *loan, *employee, None).await?;
    }
    Ok(())
}
