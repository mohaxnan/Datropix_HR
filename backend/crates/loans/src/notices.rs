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

/// LOAN_FORGIVEN. `part` = the new `schedule_version` of a forgiving that left something (a payroll run still deducts it): PART, once
/// per forgiving. None = nothing of the loan is left: CLOSED, once.
pub(crate) async fn forgiven(
    tx: &mut TenantTx,
    loan: Uuid,
    employee: Uuid,
    part: Option<i32>,
) -> Result<(), AppError> {
    let (decision, once) = match part {
        Some(version) => ("PART", format!("PART.{version}")),
        None => ("CLOSED", "CLOSED".to_owned()),
    };
    let params = NotificationParams {
        decision: Some(decision.to_owned()),
        ..NotificationParams::default()
    };
    let kind = NotificationKind::LoanForgiven;
    to_employee(tx, kind, loan, employee, params, Some(once)).await
}

/// LOAN_COMPLETED, or LOAN_FORGIVEN when it was not all repaid, + `loan.completed` for each of `loans` (id, employee, was a part of
/// it forgiven) that was just completed.
pub(crate) async fn completed(
    tx: &mut TenantTx,
    loans: &[(Uuid, Uuid, bool)],
) -> Result<(), AppError> {
    for (loan, employee, was_forgiven) in loans {
        if *was_forgiven {
            forgiven(tx, *loan, *employee, None).await?;
        } else {
            to_employee(
                tx,
                NotificationKind::LoanCompleted,
                *loan,
                *employee,
                NotificationParams::default(),
                None,
            )
            .await?;
        }
        publish(tx, crate::LOAN_COMPLETED_EVENT, *loan, *employee, None).await?;
    }
    Ok(())
}
