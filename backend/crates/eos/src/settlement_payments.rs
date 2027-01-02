//! The recorded payment of a settlement (card T-0152 slice S2, migration 0118): HR records that the
//! net amount of a CONFIRMED settlement was given or sent, so a leaver's money can be followed
//! until it is paid.
//!
//! The system RECORDS the payment; it never sends money.
//! - One live payment per settlement, of its whole net amount (keys and a trigger in the database).
//! - Only a CONFIRMED settlement is paid (the same trigger refuses any other state).
//! - The method, reference and reason rules are those of a salary payment
//!   (`payroll::payments`): the money goes through a bank unless the company recorded its cash
//!   exemption.
//! - Nobody records the payment of his own settlement.
//! - A wrong record is reversed with a reason ([`reverse`], migration 0123) and the right one is
//!   recorded after it. Both rows stay for ever. A reversal corrects the record only: no money
//!   moves, the settlement stays CONFIRMED (it never changes and cannot be cancelled), and loans
//!   and custody are untouched (they were settled by the confirmation, not by the payment).
//! - The reference, the reasons and the note are never logged and never audited.

use std::collections::BTreeSet;

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, EmployeeRef, Money, Timestamp};
use loans::loans::PayoutMethod;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::earlier_months::{Step, refuse_owed};
use crate::exit_close;
use crate::settlements::{self, Settlement, SettlementStatus};
use crate::{Eos, SETTLEMENT_MANAGE, conflict, field_error, invalid, query_failed};

pub const PAYMENT_RECORDED: Action = Action::new("eos.settlement.payment_record");
pub const PAYMENT_REVERSED: Action = Action::new("eos.settlement.payment_reverse");
/// Warning on a settlement whose live payment is dated before its last working day. Not refused: dues
/// may lawfully be paid early (Art. 88 only sets the latest day), so HR is told and decides.
pub const PAID_BEFORE_LAST_DAY: &str = "PAID_BEFORE_LAST_DAY";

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
    /// Who recorded it. Absent for a user without an employee record.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recorded_by: Option<EmployeeRef>,
    pub recorded_at: Timestamp,
}

/// A payment record that was wrong and was taken back. The payment is shown as it was recorded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementPaymentReversal {
    pub id: Uuid,
    pub payment: SettlementPayment,
    /// Why the record was wrong, as HR typed it.
    pub reason: String,
    pub reversed_by_membership_id: Uuid,
    /// Who took it back. Absent for a user without an employee record.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reversed_by: Option<EmployeeRef>,
    pub reversed_at: Timestamp,
}

/// Takes back a wrong payment record. It moves no money.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SettlementPaymentReversalInput {
    /// The payment HR saw as wrong (`payment.id` of the settlement): a newer one is never reversed
    /// by mistake. 400 NOT_FOUND when it is no payment of this settlement.
    pub payment_id: Uuid,
    /// Why the record is wrong, 10–300 characters (REQUIRED, LENGTH).
    pub reason: String,
    /// A UUID made once per opened form and sent again with every retry: the reversal is stored
    /// once, and a repeat answers with the settlement as it is. With other content: 409
    /// `idempotency_key` KEY_REUSED.
    pub idempotency_key: Uuid,
}

/// The payment HR made. The money was given or sent BEFORE this is saved; the system sends nothing.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SettlementPaymentInput {
    /// Not after today in Saudi Arabia (FUTURE_DATE). Before the last working day it is accepted, and
    /// the settlement carries the warning PAID_BEFORE_LAST_DAY.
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

/// The ways [`check_method`] accepts today.
async fn offered_methods(tx: &mut TenantTx) -> Result<Vec<PayoutMethod>, AppError> {
    let mut methods = vec![PayoutMethod::BankTransfer];
    if tenancy::settings::pays_wages_in_cash(tx).await? {
        methods.push(PayoutMethod::Cash);
    }
    Ok(methods)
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

/// The payment stored under `key`: its id, its settlement and its content.
async fn stored_under(
    tx: &mut TenantTx,
    key: Uuid,
) -> Result<Option<(Uuid, Uuid, Fields)>, AppError> {
    let row = sqlx::query(
        "SELECT id, settlement_id, paid_on, method, reference, method_reason, payee_note \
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
            row.try_get("id")?,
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

/// The settlement, row-locked (404): two people paying or reversing the same one wait for each other.
pub(crate) async fn lock(tx: &mut TenantTx, settlement_id: Uuid) -> Result<Settlement, AppError> {
    sqlx::query("SELECT id FROM eos_settlements WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(settlement_id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("lock settlement"))?;
    settlements::load(tx, settlement_id)
        .await?
        .ok_or_else(AppError::not_found)
}

/// 400 `settlement_id` OWN_SETTLEMENT: nobody touches the payment record of his own settlement.
async fn refuse_own(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    settlement: &Settlement,
) -> Result<(), AppError> {
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    if own == Some(settlement.employee_id) {
        return Err(invalid("settlement_id", "OWN_SETTLEMENT"));
    }
    Ok(())
}

/// Needs `eos.settlement.manage`. Records the payment of a CONFIRMED settlement: its whole net
/// amount. One at a time: after a wrong one was reversed ([`reverse`]) the right one is recorded.
/// The same `idempotency_key` with the same content answers with the settlement as it is, and stores
/// nothing again; the key of a payment reversed since is KEY_REUSED, so an old retry never passes for
/// a payment.
///
/// 404 unknown; 400 bad fields (see [`SettlementPaymentInput`]), `settlement_id` OWN_SETTLEMENT
/// (nobody records his own payment), `method` CASH_NOT_EXEMPT / NOT_OFFERED; 409 `status`
/// NOT_CONFIRMED, `payment` ALREADY_PAID, `net_amount` NOTHING_TO_PAY (nothing is owed to the
/// employee), `owed_months.YYYY-MM` EARLIER_MONTH_UNDECIDED / EARLIER_MONTH_NOT_PAID, `idempotency_key` KEY_REUSED. Audited (amount,
/// date, method — never the reference, the reason or the note).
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
    exit_close::lock_case_of(&mut tx, settlement_id).await?;
    let settlement = lock(&mut tx, settlement_id).await?;
    if let Some((id, of, stored)) = stored_under(&mut tx, key).await? {
        let live = settlement.payment.as_ref().is_some_and(|p| p.id == id);
        return if live && of == settlement_id && stored == fields {
            tx.commit().await?;
            Ok(settlement)
        } else {
            Err(key_reused())
        };
    }
    refuse_own(&mut tx, caller, &settlement).await?;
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
    refuse_owed(&mut tx, settlement.employee_id, Step::Pay).await?;
    // After a reversal the payment names it: the database lets in one payment per reversal (0123).
    let stored: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO eos_settlement_payments (tenant_id, settlement_id, amount, paid_on, method, reference, \
         method_reason, payee_note, idempotency_key, recorded_by_membership_id, replaces_reversal_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, \
           (SELECT r.id FROM eos_settlement_payment_reversals r WHERE r.tenant_id = $1 AND r.settlement_id = $2 \
             AND NOT EXISTS (SELECT 1 FROM eos_settlement_payments p WHERE p.tenant_id = r.tenant_id \
               AND p.settlement_id = r.settlement_id AND p.replaces_reversal_id = r.id))) \
         ON CONFLICT DO NOTHING RETURNING id",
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
    let actor = Actor::from_principal(&caller.principal);
    exit_close::settled(&mut tx, (&actor, meta), &paid).await?;
    tx.commit().await?;
    Ok(paid)
}

/// The trimmed reason; 400 `reason` REQUIRED / LENGTH.
fn check_reason(reason: &str) -> Result<&str, AppError> {
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(invalid("reason", "REQUIRED"));
    }
    if !REASON.contains(&reason.chars().count()) {
        return Err(invalid("reason", "LENGTH"));
    }
    Ok(reason)
}

/// Needs `eos.settlement.manage`. Takes back a wrong payment record: the payment row stays, the
/// reversal is stored with who, when and why, and the settlement is unpaid again until the right
/// payment is recorded. Whoever recorded the payment may reverse it. The same `idempotency_key` with
/// the same content answers with the settlement as it is, and stores nothing again.
///
/// 404 unknown; 400 `reason` REQUIRED / LENGTH, `settlement_id` OWN_SETTLEMENT, `payment_id`
/// NOT_FOUND (no payment of this settlement); 409 `payment_id` ALREADY_REVERSED,
/// OTHER_OPEN_CASE (his exit case cannot open again beside another open one), `idempotency_key` KEY_REUSED. Audited (payment, amount, date, method — never the reason, the reference or the note).
pub async fn reverse(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    settlement_id: Uuid,
    input: &SettlementPaymentReversalInput,
) -> Result<Settlement, AppError> {
    let reason = check_reason(&input.reason)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SETTLEMENT_MANAGE).await?;
    exit_close::lock_case_of(&mut tx, settlement_id).await?;
    let settlement = lock(&mut tx, settlement_id).await?;
    let repeated: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT payment_id, reason FROM eos_settlement_payment_reversals \
         WHERE tenant_id = $1 AND idempotency_key = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(input.idempotency_key)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("read settlement payment reversal by key"))?;
    let reversed = settlement
        .payment_reversals
        .iter()
        .any(|r| r.payment.id == input.payment_id);
    if let Some((payment_id, stored)) = repeated {
        return if reversed && payment_id == input.payment_id && stored == reason {
            tx.commit().await?;
            Ok(settlement)
        } else {
            Err(key_reused())
        };
    }
    refuse_own(&mut tx, caller, &settlement).await?;
    if reversed {
        return Err(conflict(
            "This payment record is reversed already.",
            "payment_id",
            "ALREADY_REVERSED",
        ));
    }
    let payment = settlement
        .payment
        .filter(|p| p.id == input.payment_id)
        .ok_or_else(|| invalid("payment_id", "NOT_FOUND"))?;
    let stored: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO eos_settlement_payment_reversals (tenant_id, settlement_id, payment_id, reason, \
         idempotency_key, reversed_by_membership_id) \
         VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT DO NOTHING RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(settlement_id)
    .bind(payment.id)
    .bind(reason)
    .bind(input.idempotency_key)
    .bind(caller.principal.membership_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("reverse settlement payment"))?;
    // The settlement is locked and the payment is live, so only the key can be taken.
    let reversal_id = stored.ok_or_else(key_reused)?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: PAYMENT_REVERSED,
            entity_type: "eos_settlement",
            entity_id: Some(settlement_id),
            before: Some(json!({
                "payment_id": payment.id,
                "amount": payment.amount,
                "paid_on": payment.paid_on,
                "method": payment.method.db_value(),
            })),
            after: Some(json!({ "reversal_id": reversal_id })),
        },
    )
    .await?;
    let unpaid = settlements::load(&mut tx, settlement_id)
        .await?
        .ok_or_else(AppError::internal)?;
    let actor = Actor::from_principal(&caller.principal);
    exit_close::unsettled(&mut tx, (&actor, meta), &unpaid).await?;
    tx.commit().await?;
    Ok(unpaid)
}

/// Puts on each of `settlements` its live payment and its reversed ones (oldest first), and warns of a
/// live payment dated before the last working day.
pub(crate) async fn fill(
    tx: &mut TenantTx,
    settlements: &mut [Settlement],
) -> Result<(), AppError> {
    if settlements.is_empty() {
        return Ok(());
    }
    let methods = offered_methods(tx).await?;
    for settlement in settlements.iter_mut() {
        settlement.payment_methods.clone_from(&methods);
    }
    let ids: Vec<Uuid> = settlements.iter().map(|s| s.id).collect();
    let rows = sqlx::query(
        "SELECT p.id, p.settlement_id, p.amount, p.paid_on, p.method, p.reference, p.method_reason, p.payee_note, \
         p.recorded_by_membership_id, p.recorded_at, \
         r.id AS reversal_id, r.reason, r.reversed_by_membership_id, r.reversed_at \
         FROM eos_settlement_payments p LEFT JOIN eos_settlement_payment_reversals r \
           ON r.tenant_id = p.tenant_id AND r.settlement_id = p.settlement_id AND r.payment_id = p.id \
         WHERE p.tenant_id = $1 AND p.settlement_id = ANY($2) ORDER BY r.reversed_at, r.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read settlement payments"))?;
    for row in &rows {
        let (of, payment) = to_payment(row).map_err(query_failed("decode settlement payment"))?;
        let reversed = to_reversal(row, &payment)
            .map_err(query_failed("decode settlement payment reversal"))?;
        let Some(settlement) = settlements.iter_mut().find(|s| s.id == of) else {
            continue;
        };
        if let Some(reversal) = reversed {
            settlement.payment_reversals.push(reversal);
            continue;
        }
        if payment.paid_on < settlement.last_working_day {
            settlement.warnings.push(PAID_BEFORE_LAST_DAY.to_owned());
        }
        settlement.payment = Some(payment);
    }
    name_people(tx, settlements).await
}

/// The employee of each settlement, and who recorded and took back its payments.
async fn name_people(tx: &mut TenantTx, settlements: &mut [Settlement]) -> Result<(), AppError> {
    let wanted: BTreeSet<Uuid> = settlements
        .iter()
        .flat_map(|one| {
            let live = one.payment.iter().map(|p| p.recorded_by_membership_id);
            let back = one.payment_reversals.iter().flat_map(|r| {
                [
                    r.reversed_by_membership_id,
                    r.payment.recorded_by_membership_id,
                ]
            });
            std::iter::once(one.employee_id).chain(live).chain(back)
        })
        .collect();
    let wanted: Vec<Uuid> = wanted.into_iter().collect();
    let people = people::insights::refs_by_employee_or_membership(tx, &wanted).await?;
    let named = |id: Uuid| people.get(&id).cloned();
    for one in settlements {
        one.employee = named(one.employee_id);
        if let Some(payment) = one.payment.as_mut() {
            payment.recorded_by = named(payment.recorded_by_membership_id);
        }
        for reversal in &mut one.payment_reversals {
            reversal.reversed_by = named(reversal.reversed_by_membership_id);
            reversal.payment.recorded_by = named(reversal.payment.recorded_by_membership_id);
        }
    }
    Ok(())
}

/// The reversal of `payment` on the same row; `None` while the payment is live.
fn to_reversal(
    row: &sqlx::postgres::PgRow,
    payment: &SettlementPayment,
) -> Result<Option<SettlementPaymentReversal>, sqlx::Error> {
    let Some(id) = row.try_get::<Option<Uuid>, _>("reversal_id")? else {
        return Ok(None);
    };
    let reversed_at: DateTime<Utc> = row.try_get("reversed_at")?;
    Ok(Some(SettlementPaymentReversal {
        id,
        payment: payment.clone(),
        reason: row.try_get("reason")?,
        reversed_by_membership_id: row.try_get("reversed_by_membership_id")?,
        reversed_by: None,
        reversed_at: Timestamp::from_datetime(reversed_at),
    }))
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
            recorded_by: None,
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
    fn a_reversal_needs_a_reason_of_ten_to_three_hundred_characters() {
        let refusal = |text: &str| {
            let error = check_reason(text).expect_err("refused");
            (
                error.details[0].field.clone(),
                error.details[0].code.clone(),
            )
        };
        assert_eq!(refusal("   "), code("reason", "REQUIRED"));
        assert_eq!(refusal(" too short "), code("reason", "LENGTH"));
        assert_eq!(refusal(&"x".repeat(301)), code("reason", "LENGTH"));
        assert_eq!(
            check_reason("  wrong date typed ").expect("kept"),
            "wrong date typed"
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
