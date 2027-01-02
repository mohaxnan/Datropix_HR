//! A loan request, an early payment or a forgiving that is sent twice is stored once (T-0279; migrations 0144, 0145).
//!
//! The client makes one key per opened form and sends it again with every retry. The same key with the same content from the same
//! person answers with what is stored, as it is now, and writes nothing. With other content, for another loan, or from somebody
//! else: 409 `idempotency_key` [`KEY_REUSED`]. The caller's rights are checked before the key is looked at, so a repeat tells
//! nothing to somebody who lost them.
//!
//! Two at the same moment: both wait for the same row (the employee of a request, the loan of the others), and the second finds
//! the first. Under different rows the unique index refuses the second.

use db::TenantTx;
use kernel::AppError;
use serde_json::json;
use uuid::Uuid;

use crate::forgive::ForgiveInput;
use crate::lifecycle::SettleInput;
use crate::loans::LoanInput;
use crate::{conflict, query_failed};

/// 409 detail code of `idempotency_key`.
pub const KEY_REUSED: &str = "KEY_REUSED";

/// What a key stands for.
#[derive(Debug)]
pub(crate) struct Keyed {
    pub key: Uuid,
    /// The content as one text, in a fixed order. It holds what people wrote: only its hash is stored.
    pub content: String,
}

fn text(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|text| !text.is_empty())
}

/// A request for `employee_id`, whether he was named or asked himself.
pub(crate) fn of_request(input: &LoanInput, employee_id: Uuid) -> Option<Keyed> {
    input.idempotency_key.map(|key| Keyed {
        key,
        content: json!([
            employee_id,
            input.kind,
            input.loan_type_id,
            input.principal,
            input.installment_count,
            input.monthly_amount,
            input.first_month,
            text(input.note.as_deref()),
            text(input.guarantor_names.as_deref()),
            input.consent,
            input.payout_way,
            input.payout_due_on,
            input.file_ids,
        ])
        .to_string(),
    })
}

/// A payment of `loan_id`. Not its `schedule_version`: that says what the sender had read, not what was paid, and it is another one
/// once the payment is stored.
pub(crate) fn of_payment(input: &SettleInput, loan_id: Uuid) -> Option<Keyed> {
    input.idempotency_key.map(|key| Keyed {
        key,
        content: json!([
            loan_id,
            input.amount,
            input.effect,
            input.paid_on,
            input.method,
            text(input.reference.as_deref()),
            text(input.note.as_deref()),
            input.change_request_id,
        ])
        .to_string(),
    })
}

/// The rest of `loan_id`, forgiven. Not its `schedule_version`, as for a payment.
pub(crate) fn of_forgiving(input: &ForgiveInput, loan_id: Uuid) -> Option<Keyed> {
    input.idempotency_key.map(|key| Keyed {
        key,
        content: json!([loan_id, input.reason.trim()]).to_string(),
    })
}

fn key_reused() -> AppError {
    conflict(
        "This key was already used for something else.",
        "idempotency_key",
        KEY_REUSED,
    )
}

fn same<T>(row: Option<(T, bool)>) -> Result<Option<T>, AppError> {
    match row {
        None => Ok(None),
        Some((stored, true)) => Ok(Some(stored)),
        Some((_, false)) => Err(key_reused()),
    }
}

/// The loan this request of `by` made before.
pub(crate) async fn earlier_request(
    tx: &mut TenantTx,
    keyed: &Keyed,
    by: Uuid,
) -> Result<Option<Uuid>, AppError> {
    let row: Option<(Uuid, bool)> = sqlx::query_as(
        "SELECT id, request_hash = sha256(convert_to($3, 'UTF8')) AND requested_by_membership_id = $4 FROM loans \
         WHERE tenant_id = $1 AND idempotency_key = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(keyed.key)
    .bind(&keyed.content)
    .bind(by)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the loan of a key"))?;
    same(row)
}

/// The payment (id, halalas) that `by` recorded with this key before.
pub(crate) async fn earlier_payment(
    tx: &mut TenantTx,
    keyed: &Keyed,
    by: Uuid,
) -> Result<Option<(Uuid, i64)>, AppError> {
    let row: Option<(Uuid, i64, bool)> = sqlx::query_as(
        "SELECT id, amount, request_hash = sha256(convert_to($3, 'UTF8')) AND recorded_by_membership_id = $4 \
         FROM loan_payments WHERE tenant_id = $1 AND idempotency_key = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(keyed.key)
    .bind(&keyed.content)
    .bind(by)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the payment of a key"))?;
    same(row.map(|(id, amount, same)| ((id, amount), same)))
}

/// The halalas that `by` forgave with this key before.
pub(crate) async fn earlier_forgiving(
    tx: &mut TenantTx,
    keyed: &Keyed,
    by: Uuid,
) -> Result<Option<i64>, AppError> {
    let row: Option<(i64, bool)> = sqlx::query_as(
        "SELECT amount, request_hash = sha256(convert_to($3, 'UTF8')) AND actor_membership_id = $4 \
         FROM loan_events WHERE tenant_id = $1 AND idempotency_key = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(keyed.key)
    .bind(&keyed.content)
    .bind(by)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the forgiving of a key"))?;
    same(row)
}

/// The error of an INSERT that carries a key: KEY_REUSED when another employee's request or another loan's payment took it at the
/// same moment.
pub(crate) fn insert_failed(what: &'static str) -> impl FnOnce(sqlx::Error) -> AppError {
    move |error| {
        let constraint = error.as_database_error().and_then(|e| e.constraint());
        if matches!(
            constraint,
            Some("loans_idempotency" | "loan_payments_idempotency" | "loan_events_idempotency")
        ) {
            key_reused()
        } else {
            query_failed(what)(error)
        }
    }
}
