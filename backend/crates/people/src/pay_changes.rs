//! The pay of a contract on a day (T-0278 S0, migration 0125). A contract row keeps the pay of its FIRST day; every later
//! salary change is a row of `contract_pay_changes` with the day it starts, so a past month reads the pay it had, and the
//! contract stays one contract: its type, dates, probation, renewals and reviews do not notice the change.
//!
//! THE RULE, in one place ([`join_pay_on`]): the change with the latest `effective_from` on or before the day, among
//! changes of the same date the last one written; without one, the amounts of the contract row. Every reader of contract
//! pay goes through these macros.
//!
//! The write is one piece of `payroll::salary`, which also moves the recurring allowances and the open runs: only that
//! module calls [`hold`] and [`record`]. Nothing here checks a permission: the caller does.

use access::{Caller, Principal};
use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use sqlx::Row;
use uuid::Uuid;

use crate::common::{conflict, query_failed, write_failed};
use crate::directory::employee_facts;
use crate::employees::lock;
use crate::employment_changes::refuse_own_record;
use crate::events::{self, EmploymentEventType, FieldChange, change};

/// `LEFT JOIN` of the change in force on `$day` for the contract `$contract` (an SQL expression for its id) as `$pay`.
/// Only literals are joined: no value ever enters the query text.
macro_rules! join_pay_on {
    ($tenant:literal, $contract:literal, $day:literal, $pay:literal) => {
        concat!(
            "LEFT JOIN LATERAL (SELECT cpc.basic_salary, cpc.housing_allowance, cpc.other_allowances \
               FROM contract_pay_changes cpc WHERE cpc.tenant_id = ",
            $tenant,
            " AND cpc.contract_id = ",
            $contract,
            " AND cpc.effective_from <= ",
            $day,
            " ORDER BY cpc.effective_from DESC, cpc.change_no DESC LIMIT 1) ",
            $pay,
            " ON true"
        )
    };
}

/// The three amounts of the contract `$contract` joined with [`join_pay_on`] as `$pay`, under their own names.
macro_rules! pay_columns {
    ($contract:literal, $pay:literal) => {
        concat!(
            "COALESCE(",
            $pay,
            ".basic_salary, ",
            $contract,
            ".basic_salary) AS basic_salary, COALESCE(",
            $pay,
            ".housing_allowance, ",
            $contract,
            ".housing_allowance) AS housing_allowance, COALESCE(",
            $pay,
            ".other_allowances, ",
            $contract,
            ".other_allowances) AS other_allowances"
        )
    };
}

/// The sum of the three amounts, as [`pay_columns`].
macro_rules! pay_total {
    ($contract:literal, $pay:literal) => {
        concat!(
            "(COALESCE(",
            $pay,
            ".basic_salary, ",
            $contract,
            ".basic_salary) + COALESCE(",
            $pay,
            ".housing_allowance, ",
            $contract,
            ".housing_allowance) + COALESCE(",
            $pay,
            ".other_allowances, ",
            $contract,
            ".other_allowances))"
        )
    };
}

pub(crate) use {join_pay_on, pay_columns, pay_total};

/// 409 detail codes (field `effective_from`): no contract pays the person on the day.
pub const NO_CONTRACT: &str = "NO_CONTRACT";
pub const BEFORE_CONTRACT_START: &str = "BEFORE_CONTRACT_START";
pub const CONTRACT_ENDED: &str = "CONTRACT_ENDED";
/// The person's last working day is before the day.
pub const AFTER_LAST_WORKING_DAY: &str = "AFTER_LAST_WORKING_DAY";

/// The three monthly amounts of a contract, in halalas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PayAmounts {
    pub basic_salary: i64,
    pub housing_allowance: i64,
    pub other_allowances: i64,
}

/// The contract that pays a person on a day, with its pay on that day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PayingContract {
    pub contract_id: Uuid,
    pub start_date: NaiveDate,
    pub end_date: Option<NaiveDate>,
    pub pay: PayAmounts,
}

/// A salary that is recorded already and starts after a day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LaterPay {
    /// Another salary change of the same contract.
    Change(NaiveDate),
    /// Another contract, for example a renewal: it has its own pay.
    Contract(NaiveDate),
}

/// Holds the person and his contracts until the transaction ends, so that a contract, a decision on it and a salary
/// change never pass each other. 409 `employee_id` OWN_RECORD for the caller's own record, 404 unknown.
pub async fn hold(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    employee_id: Uuid,
) -> Result<(), AppError> {
    refuse_own_record(tx, caller, employee_id).await?;
    lock(tx, employee_id).await?;
    sqlx::query(
        "SELECT id FROM contracts WHERE tenant_id = $1 AND employee_id = $2 ORDER BY id FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("hold the contracts of a person"))?;
    Ok(())
}

/// The contract that pays `employee_id` on `day`: the one [`crate::payroll::employees_for_period`] takes for a period of
/// that one day. 404 unknown person; 409 `effective_from` with the reason when nothing pays him then.
pub async fn paying_contract_on(
    tx: &mut TenantTx,
    employee_id: Uuid,
    day: NaiveDate,
) -> Result<PayingContract, AppError> {
    let facts = employee_facts(tx, employee_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    if facts.end_date.is_some_and(|last| last < day) {
        return Err(conflict(
            "effective_from",
            AFTER_LAST_WORKING_DAY,
            "This is after the person's last working day.",
        ));
    }
    let row = sqlx::query(concat!(
        "SELECT c.id, c.start_date, c.end_date, ",
        pay_columns!("c", "pay"),
        " FROM contracts c ",
        join_pay_on!("c.tenant_id", "c.id", "$3", "pay"),
        " WHERE c.tenant_id = $1 AND c.employee_id = $2 AND c.start_date <= $3 \
           AND (c.end_date IS NULL OR c.end_date >= $3) \
         ORDER BY c.start_date DESC, c.created_at DESC LIMIT 1"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(day)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read the paying contract"))?;
    let Some(row) = row else {
        return Err(no_contract(tx, employee_id, day).await?);
    };
    let decode = || -> Result<PayingContract, sqlx::Error> {
        Ok(PayingContract {
            contract_id: row.try_get("id")?,
            start_date: row.try_get("start_date")?,
            end_date: row.try_get("end_date")?,
            pay: PayAmounts {
                basic_salary: row.try_get("basic_salary")?,
                housing_allowance: row.try_get("housing_allowance")?,
                other_allowances: row.try_get("other_allowances")?,
            },
        })
    };
    decode().map_err(query_failed("decode the paying contract"))
}

/// Why no contract pays on `day`.
async fn no_contract(
    tx: &mut TenantTx,
    employee_id: Uuid,
    day: NaiveDate,
) -> Result<AppError, AppError> {
    let first: Option<NaiveDate> = sqlx::query_scalar(
        "SELECT min(start_date) FROM contracts WHERE tenant_id = $1 AND employee_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read the first contract day"))?;
    let (code, message) = match first {
        None => (NO_CONTRACT, "This person has no contract."),
        Some(first) if day < first => (
            BEFORE_CONTRACT_START,
            "This is before the person's contract starts.",
        ),
        Some(_) => (CONTRACT_ENDED, "The person's contract has ended by then."),
    };
    Ok(conflict("effective_from", code, message))
}

/// What is recorded to be paid after `day` instead of the pay of `contract_id`, by date.
pub async fn later_pay(
    tx: &mut TenantTx,
    employee_id: Uuid,
    contract_id: Uuid,
    day: NaiveDate,
) -> Result<Vec<LaterPay>, AppError> {
    let rows: Vec<(NaiveDate, bool)> = sqlx::query_as(
        "SELECT effective_from, false FROM contract_pay_changes \
         WHERE tenant_id = $1 AND contract_id = $3 AND effective_from > $4 \
         UNION SELECT start_date, true FROM contracts \
         WHERE tenant_id = $1 AND employee_id = $2 AND id <> $3 AND start_date > $4 \
         ORDER BY 1, 2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(contract_id)
    .bind(day)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read later pay"))?;
    Ok(rows
        .into_iter()
        .map(|(date, contract)| {
            if contract {
                LaterPay::Contract(date)
            } else {
                LaterPay::Change(date)
            }
        })
        .collect())
}

/// Everything recorded that decides the contract pay of a person, as one text: two reads give the same text only when
/// nothing of it changed in between. For a version, never shown.
pub async fn fingerprint(tx: &mut TenantTx, employee_id: Uuid) -> Result<String, AppError> {
    sqlx::query_scalar(
        "SELECT COALESCE(string_agg(concat_ws(',', c.id, c.start_date, c.end_date, c.basic_salary, c.housing_allowance, \
                c.other_allowances, (SELECT max(p.change_no) FROM contract_pay_changes p \
                                     WHERE p.tenant_id = c.tenant_id AND p.contract_id = c.id)), ';' ORDER BY c.id), '') \
         FROM contracts c WHERE c.tenant_id = $1 AND c.employee_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read the pay of a person"))
}

/// One salary change to write.
#[derive(Debug, Clone, Copy)]
pub struct NewPay<'a> {
    pub employee_id: Uuid,
    pub contract: &'a PayingContract,
    pub effective_from: NaiveDate,
    pub pay: PayAmounts,
    pub reason: &'a str,
    /// (code, monthly amount before, after) of the recurring allowances that change with it; `None` = not paid.
    pub allowances: &'a [(String, Option<i64>, Option<i64>)],
}

/// Writes the change and its SALARY_CHANGE line in the employment history; (change id, history line id). The caller
/// called [`hold`] in this transaction and audits.
pub async fn record(
    tx: &mut TenantTx,
    principal: &Principal,
    new: &NewPay<'_>,
) -> Result<(Uuid, Uuid), AppError> {
    let before = new.contract.pay;
    let money = |amount: i64| Some(amount.to_string());
    let contract_fields = [
        ("basic_salary", before.basic_salary, new.pay.basic_salary),
        (
            "housing_allowance",
            before.housing_allowance,
            new.pay.housing_allowance,
        ),
        (
            "other_allowances",
            before.other_allowances,
            new.pay.other_allowances,
        ),
    ];
    let mut changes: Vec<FieldChange> = contract_fields
        .into_iter()
        .filter_map(|(field, old, now)| change(field, money(old), money(now)))
        .collect();
    changes.extend(new.allowances.iter().filter_map(|(code, old, now)| {
        change(
            &format!("allowance:{code}"),
            old.and_then(money),
            now.and_then(money),
        )
    }));
    let line = events::append_with_reason(
        tx,
        new.employee_id,
        EmploymentEventType::SalaryChange,
        new.effective_from,
        &changes,
        new.reason,
    )
    .await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO contract_pay_changes (tenant_id, contract_id, change_no, effective_from, basic_salary, \
           housing_allowance, other_allowances, reason, history_event_id, created_by_membership_id) \
         SELECT $1, $2, COALESCE(max(change_no), 0) + 1, $3, $4, $5, $6, $7, $8, $9 \
         FROM contract_pay_changes WHERE tenant_id = $1 AND contract_id = $2 RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(new.contract.contract_id)
    .bind(new.effective_from)
    .bind(new.pay.basic_salary)
    .bind(new.pay.housing_allowance)
    .bind(new.pay.other_allowances)
    .bind(new.reason)
    .bind(line)
    .bind(principal.membership_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(write_failed("record a salary change", &[]))?;
    Ok((id, line))
}
