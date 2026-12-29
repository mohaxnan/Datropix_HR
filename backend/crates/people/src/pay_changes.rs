//! The pay of a contract on a day (T-0278 S0, migration 0125). A contract row keeps the pay of its FIRST day; every later
//! salary change is a row of `contract_pay_changes` with the day it starts, so a past month reads the pay it had, and the
//! contract stays one contract: its type, dates, probation, renewals and reviews do not notice the change.
//!
//! THE RULE, in one place ([`join_pay_on`]): the change with the latest `effective_from` on or before the day, among
//! changes of the same date the last one written; without one, the amounts of the contract row. Every reader of contract
//! pay goes through these macros.
//!
//! A change holds all three amounts, also the ones it did not move. A change entered afterwards for an EARLIER date is
//! therefore carried on ([`carried`]): an amount that a later change left as it was follows the new one, by a new row of that
//! later date. An amount the later change did move stays.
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

/// The pay from a day on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DatedPay {
    pub from: NaiveDate,
    pub pay: PayAmounts,
}

/// What is recorded already and starts after a day, by date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaterPay {
    /// Salary changes of the same contract that start while it runs.
    pub changes: Vec<DatedPay>,
    /// Other contracts, for example a renewal, with the pay of their first day.
    pub contracts: Vec<DatedPay>,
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

/// What is recorded to be paid after `day` instead of the pay of `contract`.
pub async fn later_pay(
    tx: &mut TenantTx,
    employee_id: Uuid,
    contract: &PayingContract,
    day: NaiveDate,
) -> Result<LaterPay, AppError> {
    let mut changes = changes_after(tx, contract.contract_id, day).await?;
    // Never paid by this contract: it ends before (its end was moved after the change was recorded).
    changes.retain(|change| contract.end_date.is_none_or(|end| change.from <= end));
    let rows: Vec<(NaiveDate, i64, i64, i64)> = sqlx::query_as(concat!(
        "SELECT c.start_date, ",
        pay_columns!("c", "pay"),
        " FROM contracts c ",
        join_pay_on!("c.tenant_id", "c.id", "c.start_date", "pay"),
        " WHERE c.tenant_id = $1 AND c.employee_id = $2 AND c.id <> $3 AND c.start_date > $4 \
         ORDER BY c.start_date, c.created_at"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(contract.contract_id)
    .bind(day)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read later contracts"))?;
    Ok(LaterPay {
        changes,
        contracts: rows.into_iter().map(dated).collect(),
    })
}

fn dated(
    (from, basic_salary, housing_allowance, other_allowances): (NaiveDate, i64, i64, i64),
) -> DatedPay {
    DatedPay {
        from,
        pay: PayAmounts {
            basic_salary,
            housing_allowance,
            other_allowances,
        },
    }
}

/// The changes of a contract that start after `day`, by date, the one that counts for each.
async fn changes_after(
    tx: &mut TenantTx,
    contract_id: Uuid,
    day: NaiveDate,
) -> Result<Vec<DatedPay>, AppError> {
    let rows: Vec<(NaiveDate, i64, i64, i64)> = sqlx::query_as(
        "SELECT DISTINCT ON (effective_from) effective_from, basic_salary, housing_allowance, other_allowances \
         FROM contract_pay_changes WHERE tenant_id = $1 AND contract_id = $2 AND effective_from > $3 \
         ORDER BY effective_from, change_no DESC",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(contract_id)
    .bind(day)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read later pay"))?;
    Ok(rows.into_iter().map(dated).collect())
}

/// The later dates whose pay moves when the pay before them goes from `before` to `after`: on each date an amount that was
/// the same as just before it follows, one that differed stays.
fn carried(before: PayAmounts, after: PayAmounts, later: &[DatedPay]) -> Vec<DatedPay> {
    let (mut old, mut new) = (before, after);
    let mut moved = Vec::new();
    for change in later {
        let follow =
            |recorded: i64, old: i64, new: i64| if recorded == old { new } else { recorded };
        let pay = PayAmounts {
            basic_salary: follow(change.pay.basic_salary, old.basic_salary, new.basic_salary),
            housing_allowance: follow(
                change.pay.housing_allowance,
                old.housing_allowance,
                new.housing_allowance,
            ),
            other_allowances: follow(
                change.pay.other_allowances,
                old.other_allowances,
                new.other_allowances,
            ),
        };
        if pay != change.pay {
            moved.push(DatedPay {
                from: change.from,
                pay,
            });
        }
        (old, new) = (change.pay, pay);
    }
    moved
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

/// What [`record`] wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recorded {
    pub id: Uuid,
    /// The line in the employment history.
    pub history_event_id: Uuid,
    /// The later dates that pay another amount now, because it follows this change.
    pub carried: Vec<DatedPay>,
}

/// Writes the change and its SALARY_CHANGE line in the employment history; and carries it on to the later changes of the
/// contract ([`carried`]). The caller called [`hold`] in this transaction and audits.
pub async fn record(
    tx: &mut TenantTx,
    principal: &Principal,
    new: &NewPay<'_>,
) -> Result<Recorded, AppError> {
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
            &format!("{}{code}", events::ALLOWANCE_FIELD),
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
    let later = changes_after(tx, new.contract.contract_id, new.effective_from).await?;
    let own = DatedPay {
        from: new.effective_from,
        pay: new.pay,
    };
    let id = insert(tx, principal, new, own, line).await?;
    let carried = carried(before, new.pay, &later);
    for change in &carried {
        insert(tx, principal, new, *change, line).await?;
    }
    Ok(Recorded {
        id,
        history_event_id: line,
        carried,
    })
}

/// One row, with the next number of the contract.
async fn insert(
    tx: &mut TenantTx,
    principal: &Principal,
    new: &NewPay<'_>,
    change: DatedPay,
    line: Uuid,
) -> Result<Uuid, AppError> {
    sqlx::query_scalar(
        "INSERT INTO contract_pay_changes (tenant_id, contract_id, change_no, effective_from, basic_salary, \
           housing_allowance, other_allowances, reason, history_event_id, created_by_membership_id) \
         SELECT $1, $2, COALESCE(max(change_no), 0) + 1, $3, $4, $5, $6, $7, $8, $9 \
         FROM contract_pay_changes WHERE tenant_id = $1 AND contract_id = $2 RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(new.contract.contract_id)
    .bind(change.from)
    .bind(change.pay.basic_salary)
    .bind(change.pay.housing_allowance)
    .bind(change.pay.other_allowances)
    .bind(new.reason)
    .bind(line)
    .bind(principal.membership_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(write_failed("record a salary change", &[]))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn pay(basic_salary: i64, housing_allowance: i64) -> PayAmounts {
        PayAmounts {
            basic_salary,
            housing_allowance,
            other_allowances: 0,
        }
    }

    fn on(month: u32, basic: i64, housing: i64) -> DatedPay {
        DatedPay {
            from: NaiveDate::from_ymd_opt(2027, month, 1).unwrap(),
            pay: pay(basic, housing),
        }
    }

    #[test]
    fn what_a_later_change_left_alone_follows_and_what_it_moved_stays() {
        // May moved housing only, June nothing of the contract, July the basic.
        let later = [on(5, 600, 200), on(6, 600, 200), on(7, 800, 200)];
        assert_eq!(
            carried(pay(600, 150), pay(650, 170), &later),
            vec![on(5, 650, 200), on(6, 650, 200)]
        );
        assert_eq!(carried(pay(600, 150), pay(600, 150), &later), vec![]);
        assert_eq!(carried(pay(600, 150), pay(650, 150), &[]), vec![]);
    }
}
