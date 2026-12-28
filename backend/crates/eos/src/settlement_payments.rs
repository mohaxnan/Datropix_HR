//! The recorded payment of a settlement (card T-0152 slice S2, migration 0118): HR records that the
//! net amount of a CONFIRMED settlement was given or sent, so a leaver's money can be followed
//! until it is paid.
//!
//! The system RECORDS the payment; it never sends money.
//! - One payment per settlement, of its whole net amount (UNIQUE and a trigger in the database).
//! - Only a CONFIRMED settlement is paid (the same trigger refuses any other state).
//! - The method, reference and reason rules are those of a salary payment
//!   (`payroll::payments`): the money goes through a bank unless the company recorded its cash
//!   exemption.
//! - Nobody records the payment of his own settlement.
//! - A payment is not taken back here: a CONFIRMED settlement never changes and cannot be
//!   cancelled, so a paid one blocks cancelling it and its exit case by its state.
//! - The reference, the reason and the note are never logged and never audited.

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, Money, Timestamp};
use loans::loans::PayoutMethod;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::settlements::{self, Settlement, SettlementStatus};
use crate::{Eos, SETTLEMENT_MANAGE, conflict, field_error, invalid, query_failed};

pub const PAYMENT_RECORDED: Action = Action::new("eos.settlement.payment_record");

const MAX_REFERENCE: usize = 60;
const MAX_NOTE: usize = 300;
const REASON: std::ops::RangeInclusive<usize> = 10..=300;

/// The payment of a settlement, as HR recorded it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementPayment {
    pub id: Uuid,
    /// The net amount of the settlement.
    pub amount: Money,
    pub paid_on: CivilDate,
    pub method: PayoutMethod,
    /// The transfer or cheque number.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reference: Option<String>,
    /// Why not through a bank (CASH, CHEQUE).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub method_reason: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub payee_note: Option<String>,
    pub recorded_by_membership_id: Uuid,
    pub recorded_at: Timestamp,
}

/// The payment HR made. The money was given or sent BEFORE this is saved; the system sends nothing.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SettlementPaymentInput {
    /// Not after today in Saudi Arabia (FUTURE_DATE).
    pub paid_on: CivilDate,
    /// BANK_TRANSFER; CASH only while the company recorded its exemption from paying wages through
    /// a bank (else 400 `method` CASH_NOT_EXEMPT); CHEQUE is NOT_OFFERED.
    pub method: PayoutMethod,
    /// The transfer or cheque number, up to 60 characters (TOO_LONG). Required unless CASH
    /// (REFERENCE_REQUIRED).
    pub reference: Option<String>,
    /// Why not through a bank, 10–300 characters (LENGTH). Required for CASH and CHEQUE
    /// (METHOD_REASON_REQUIRED), refused for BANK_TRANSFER (NOT_ALLOWED).
    pub method_reason: Option<String>,
    /// Up to 300 characters (TOO_LONG).
    pub payee_note: Option<String>,
    /// A UUID made once per opened form and sent again with every retry: the payment is stored
    /// once, and a repeat answers with the settlement as it is. With other content: 409
    /// `idempotency_key` KEY_REUSED.
    pub idempotency_key: Uuid,
}

/// The checked content of a payment.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Fields {
    paid_on: NaiveDate,
    method: PayoutMethod,
    reference: Option<String>,
    method_reason: Option<String>,
    payee_note: Option<String>,
}

fn trimmed(text: Option<&str>) -> Option<String> {
    text.map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// The field rules of a salary payment (`payroll::payments`), for a settlement.
fn check(input: &SettlementPaymentInput, today: NaiveDate) -> Result<Fields, AppError> {
    let mut problems = Vec::new();
    let paid_on = input.paid_on.as_naive();
    if paid_on > today {
        problems.push(field_error("paid_on", "FUTURE_DATE"));
    }
    let reference = trimmed(input.reference.as_deref());
    match &reference {
        Some(text) if text.chars().count() > MAX_REFERENCE => {
            problems.push(field_error("reference", "TOO_LONG"));
        }
        None if input.method != PayoutMethod::Cash => {
            problems.push(field_error("reference", "REFERENCE_REQUIRED"));
        }
        _ => {}
    }
    let method_reason = trimmed(input.method_reason.as_deref());
    match (&method_reason, input.method) {
        (Some(_), PayoutMethod::BankTransfer) => {
            problems.push(field_error("method_reason", "NOT_ALLOWED"));
        }
        (None, PayoutMethod::Cash | PayoutMethod::Cheque) => {
            problems.push(field_error("method_reason", "METHOD_REASON_REQUIRED"));
        }
        (Some(text), _) if !REASON.contains(&text.chars().count()) => {
            problems.push(field_error("method_reason", "LENGTH"));
        }
        _ => {}
    }
    let payee_note = trimmed(input.payee_note.as_deref());
    if payee_note
        .as_ref()
        .is_some_and(|note| note.chars().count() > MAX_NOTE)
    {
        problems.push(field_error("payee_note", "TOO_LONG"));
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    Ok(Fields {
        paid_on,
        method: input.method,
        reference,
        method_reason,
        payee_note,
    })
}

/// 400 `method` for a way the company may not pay wages in (as for salaries).
async fn check_method(tx: &mut TenantTx, method: PayoutMethod) -> Result<(), AppError> {
    match method {
        PayoutMethod::BankTransfer => Ok(()),
        PayoutMethod::Cash => {
            if tenancy::settings::pays_wages_in_cash(tx).await? {
                Ok(())
            } else {
                Err(invalid("method", "CASH_NOT_EXEMPT"))
            }
        }
        PayoutMethod::Cheque => Err(invalid("method", "NOT_OFFERED")),
    }
}

/// The payment stored under `key`: its settlement and its content.
async fn stored_under(tx: &mut TenantTx, key: Uuid) -> Result<Option<(Uuid, Fields)>, AppError> {
    let row = sqlx::query(
        "SELECT settlement_id, paid_on, method, reference, method_reason, payee_note \
         FROM eos_settlement_payments WHERE tenant_id = $1 AND idempotency_key = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(key)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read settlement payment by key"))?;
    row.map(|row| {
        let method: String = row.try_get("method")?;
        Ok((
            row.try_get("settlement_id")?,
            Fields {
                paid_on: row.try_get("paid_on")?,
                method: PayoutMethod::from_db(&method)
                    .ok_or_else(|| sqlx::Error::Decode("unknown payout method".into()))?,
                reference: row.try_get("reference")?,
                method_reason: row.try_get("method_reason")?,
                payee_note: row.try_get("payee_note")?,
            },
        ))
    })
    .transpose()
    .map_err(query_failed("decode settlement payment"))
}

fn key_reused() -> AppError {
    conflict(
        "This key was already used for something else.",
        "idempotency_key",
        "KEY_REUSED",
    )
}

/// Needs `eos.settlement.manage`. Records the one payment of a CONFIRMED settlement: its whole net
/// amount. The same `idempotency_key` with the same content answers with the settlement as it is,
/// and stores nothing again.
///
/// 404 unknown; 400 bad fields (see [`SettlementPaymentInput`]), `settlement_id` OWN_SETTLEMENT
/// (nobody records his own payment), `method` CASH_NOT_EXEMPT / NOT_OFFERED; 409 `status`
/// NOT_CONFIRMED, `payment` ALREADY_PAID, `net_amount` NOTHING_TO_PAY (nothing is owed to the
/// employee), `idempotency_key` KEY_REUSED. Audited (amount, date, method — never the reference,
/// the reason or the note).
pub async fn record(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    settlement_id: Uuid,
    input: &SettlementPaymentInput,
) -> Result<Settlement, AppError> {
    let key = input.idempotency_key;
    let fields = check(input, module.today())?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SETTLEMENT_MANAGE).await?;
    // The row lock: two people recording the same settlement wait for each other.
    sqlx::query("SELECT id FROM eos_settlements WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(settlement_id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("lock settlement"))?;
    let settlement = settlements::load(&mut tx, settlement_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    if let Some((of, stored)) = stored_under(&mut tx, key).await? {
        return if of == settlement_id && stored == fields {
            tx.commit().await?;
            Ok(settlement)
        } else {
            Err(key_reused())
        };
    }
    let own =
        people::directory::employee_of_membership(&mut tx, caller.principal.membership_id).await?;
    if own == Some(settlement.employee_id) {
        return Err(invalid("settlement_id", "OWN_SETTLEMENT"));
    }
    if settlement.status != SettlementStatus::Confirmed {
        return Err(conflict(
            "Only a confirmed settlement is paid.",
            "status",
            "NOT_CONFIRMED",
        ));
    }
    if settlement.payment.is_some() {
        return Err(conflict(
            "The payment of this settlement is recorded already.",
            "payment",
            "ALREADY_PAID",
        ));
    }
    let amount = settlement.net_amount.halalas();
    if amount <= 0 {
        return Err(conflict(
            "Nothing is owed to the employee by this settlement.",
            "net_amount",
            "NOTHING_TO_PAY",
        ));
    }
    check_method(&mut tx, fields.method).await?;
    let stored: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO eos_settlement_payments (tenant_id, settlement_id, amount, paid_on, method, reference, \
         method_reason, payee_note, idempotency_key, recorded_by_membership_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) ON CONFLICT DO NOTHING RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(settlement_id)
    .bind(amount)
    .bind(fields.paid_on)
    .bind(fields.method.db_value())
    .bind(&fields.reference)
    .bind(&fields.method_reason)
    .bind(&fields.payee_note)
    .bind(key)
    .bind(caller.principal.membership_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("record settlement payment"))?;
    // The settlement is locked and unpaid, so only the key can be taken (by another settlement).
    let payment_id = stored.ok_or_else(key_reused)?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: PAYMENT_RECORDED,
            entity_type: "eos_settlement",
            entity_id: Some(settlement_id),
            before: None,
            after: Some(json!({
                "payment_id": payment_id,
                "amount": amount,
                "paid_on": fields.paid_on,
                "method": fields.method.db_value(),
            })),
        },
    )
    .await?;
    let paid = settlements::load(&mut tx, settlement_id)
        .await?
        .ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(paid)
}

/// Puts the recorded payment on each of `settlements` that has one.
pub(crate) async fn fill(
    tx: &mut TenantTx,
    settlements: &mut [Settlement],
) -> Result<(), AppError> {
    if settlements.is_empty() {
        return Ok(());
    }
    let ids: Vec<Uuid> = settlements.iter().map(|s| s.id).collect();
    let rows = sqlx::query(
        "SELECT id, settlement_id, amount, paid_on, method, reference, method_reason, payee_note, \
         recorded_by_membership_id, recorded_at \
         FROM eos_settlement_payments WHERE tenant_id = $1 AND settlement_id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read settlement payments"))?;
    for row in &rows {
        let (of, payment) = to_payment(row).map_err(query_failed("decode settlement payment"))?;
        if let Some(settlement) = settlements.iter_mut().find(|s| s.id == of) {
            settlement.payment = Some(payment);
        }
    }
    Ok(())
}

fn to_payment(row: &sqlx::postgres::PgRow) -> Result<(Uuid, SettlementPayment), sqlx::Error> {
    let method: String = row.try_get("method")?;
    let paid_on: NaiveDate = row.try_get("paid_on")?;
    let recorded_at: DateTime<Utc> = row.try_get("recorded_at")?;
    Ok((
        row.try_get("settlement_id")?,
        SettlementPayment {
            id: row.try_get("id")?,
            amount: Money::from_halalas(row.try_get("amount")?),
            paid_on: CivilDate::from_naive(paid_on),
            method: PayoutMethod::from_db(&method)
                .ok_or_else(|| sqlx::Error::Decode("unknown payout method".into()))?,
            reference: row.try_get("reference")?,
            method_reason: row.try_get("method_reason")?,
            payee_note: row.try_get("payee_note")?,
            recorded_by_membership_id: row.try_get("recorded_by_membership_id")?,
            recorded_at: Timestamp::from_datetime(recorded_at),
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> NaiveDate {
        text.parse().expect("date")
    }

    fn input(method: PayoutMethod) -> SettlementPaymentInput {
        SettlementPaymentInput {
            paid_on: CivilDate::from_naive(day("2026-03-10")),
            method,
            reference: Some("TRF-1".to_owned()),
            method_reason: None,
            payee_note: None,
            idempotency_key: Uuid::nil(),
        }
    }

    fn codes(result: Result<Fields, AppError>) -> Vec<(String, String)> {
        result
            .expect_err("refused")
            .details
            .into_iter()
            .map(|d| (d.field, d.code))
            .collect()
    }

    fn code(field: &str, code: &str) -> (String, String) {
        (field.to_owned(), code.to_owned())
    }

    #[test]
    fn a_bank_transfer_needs_its_reference_and_no_reason() {
        let today = day("2026-03-10");
        let ok = check(&input(PayoutMethod::BankTransfer), today).expect("accepted");
        assert_eq!(ok.reference.as_deref(), Some("TRF-1"));
        let mut bare = input(PayoutMethod::BankTransfer);
        bare.reference = Some("   ".to_owned());
        bare.method_reason = Some("because of something".to_owned());
        assert_eq!(
            codes(check(&bare, today)),
            vec![
                code("reference", "REFERENCE_REQUIRED"),
                code("method_reason", "NOT_ALLOWED"),
            ]
        );
    }

    #[test]
    fn cash_needs_a_reason_of_ten_to_three_hundred_characters() {
        let today = day("2026-03-10");
        let mut cash = input(PayoutMethod::Cash);
        cash.reference = None;
        assert_eq!(
            codes(check(&cash, today)),
            vec![code("method_reason", "METHOD_REASON_REQUIRED")]
        );
        cash.method_reason = Some("too short".to_owned());
        assert_eq!(
            codes(check(&cash, today)),
            vec![code("method_reason", "LENGTH")]
        );
        cash.method_reason = Some("x".repeat(301));
        assert_eq!(
            codes(check(&cash, today)),
            vec![code("method_reason", "LENGTH")]
        );
        cash.method_reason = Some("no bank account yet".to_owned());
        assert!(check(&cash, today).is_ok());
    }

    #[test]
    fn a_future_date_a_long_reference_and_a_long_note_are_refused() {
        let mut wrong = input(PayoutMethod::BankTransfer);
        wrong.reference = Some("r".repeat(61));
        wrong.payee_note = Some("n".repeat(301));
        assert_eq!(
            codes(check(&wrong, day("2026-03-09"))),
            vec![
                code("paid_on", "FUTURE_DATE"),
                code("reference", "TOO_LONG"),
                code("payee_note", "TOO_LONG"),
            ]
        );
    }

    #[test]
    fn texts_are_trimmed_and_empty_ones_are_absent() {
        let mut spaced = input(PayoutMethod::BankTransfer);
        spaced.reference = Some("  TRF-9 ".to_owned());
        spaced.payee_note = Some("  ".to_owned());
        let fields = check(&spaced, day("2026-03-10")).expect("accepted");
        assert_eq!(fields.reference.as_deref(), Some("TRF-9"));
        assert_eq!(fields.payee_note, None);
    }
}
