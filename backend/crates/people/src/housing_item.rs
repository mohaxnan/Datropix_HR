//! Housing can be switched off for the company (T-0280 S3q, migration 0162): then no contract that still counts gets a housing
//! allowance. The switch belongs to payroll (`payroll::pay_items`) and stands in its settings; the contracts are here, so the two
//! questions about them are too: may this one have housing ([`refuse_when_off`]), and who has it ([`people_with_housing`]).
//!
//! A contract counts while it did not end and the person did not leave. Every writer of a housing amount asks before it writes:
//! `contracts::insert_with`, `contracts::update` and the one insert of [`crate::pay_changes`]. Everything else goes through
//! them: the form, a file, a renewal, an approved request, a raise, a change from a later day. A trigger asks the same again.
//!
//! The lock `housing_item:<tenant>`: shared for who writes housing, alone for who switches it, both until the transaction ends.

use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::common::{conflict, query_failed, today};

/// 409 detail code (field `housing_allowance`): the company switched housing off.
pub const ITEM_OFF: &str = "ITEM_OFF";

/// 409 [`ITEM_OFF`] for a housing amount above zero while housing is off and the contract counts. Nothing is asked for zero.
pub(crate) async fn refuse_when_off(
    tx: &mut TenantTx,
    employee_id: Uuid,
    contract_end: Option<NaiveDate>,
    housing: i64,
) -> Result<(), AppError> {
    if housing <= 0 {
        return Ok(());
    }
    let tenant = *tx.tenant().tenant_id.as_uuid();
    sqlx::query(
        "SELECT pg_advisory_xact_lock_shared(hashtextextended('housing_item:' || $1::text, 0))",
    )
    .bind(tenant)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("hold the switch of housing"))?;
    let today = today(tx).await?;
    let refused: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_item_settings WHERE tenant_id = $1 AND pay_group_id IS NULL \
             AND item_kind = 'ALLOWANCE' AND item_code = 'HOUSING' AND NOT enabled) \
           AND ($3::date IS NULL OR $3 >= $4) \
           AND NOT EXISTS (SELECT 1 FROM employees WHERE tenant_id = $1 AND id = $2 AND end_date < $4)",
    )
    .bind(tenant)
    .bind(employee_id)
    .bind(contract_end)
    .bind(today)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read the switch of housing"))?;
    if refused {
        Err(conflict(
            "housing_allowance",
            ITEM_OFF,
            "The company switched the housing allowance off. Switch it on in the pay items first, or leave it at zero.",
        ))
    } else {
        Ok(())
    }
}

/// The highest housing amount of the salary changes that start after `after` and, when given, not after `until`: what comes into
/// force when a contract that ended on `after` is made longer (q1088-3). 0 without one. The caller holds the person.
pub(crate) async fn planned_housing(
    tx: &mut TenantTx,
    contract_id: Uuid,
    after: NaiveDate,
    until: Option<NaiveDate>,
) -> Result<i64, AppError> {
    sqlx::query_scalar(
        "SELECT COALESCE(max(p.housing_allowance), 0) FROM contract_pay_changes p \
         WHERE p.tenant_id = $1 AND p.contract_id = $2 AND p.effective_from > $3 \
           AND ($4::date IS NULL OR p.effective_from <= $4) \
           AND NOT EXISTS (SELECT 1 FROM contract_pay_changes l WHERE l.tenant_id = p.tenant_id \
                 AND l.contract_id = p.contract_id AND l.effective_from = p.effective_from AND l.change_no > p.change_no)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(contract_id)
    .bind(after)
    .bind(until)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read the planned housing of a contract"))
}

/// How many people have housing today or from a later day on, in a contract that counts. Holds the switch alone until the
/// transaction ends, so the number stays true. Taken after the open runs ([`hold`]).
pub async fn people_with_housing(tx: &mut TenantTx) -> Result<i64, AppError> {
    hold(tx).await?;
    let today = today(tx).await?;
    // The pay of today, or of the first day of a contract that starts later, and every change after it that is still in force
    // on its own day (`pay_changes`: of one date the highest number). A contract another one replaced no longer pays.
    sqlx::query_scalar(
        "SELECT count(DISTINCT c.employee_id) FROM contracts c \
         JOIN employees e ON e.tenant_id = c.tenant_id AND e.id = c.employee_id \
         WHERE c.tenant_id = $1 AND (c.end_date IS NULL OR c.end_date >= $2) AND (e.end_date IS NULL OR e.end_date >= $2) \
           AND NOT EXISTS (SELECT 1 FROM contracts n WHERE n.tenant_id = c.tenant_id AND n.employee_id = c.employee_id \
                 AND n.start_date <= $2 AND (n.end_date IS NULL OR n.end_date >= COALESCE(c.end_date, 'infinity')) \
                 AND (n.start_date, n.created_at) > (c.start_date, c.created_at)) \
           AND (COALESCE((SELECT p.housing_allowance FROM contract_pay_changes p \
                          WHERE p.tenant_id = c.tenant_id AND p.contract_id = c.id \
                            AND p.effective_from <= GREATEST($2, c.start_date) \
                          ORDER BY p.effective_from DESC, p.change_no DESC LIMIT 1), c.housing_allowance) > 0 \
                OR EXISTS (SELECT 1 FROM contract_pay_changes p \
                           WHERE p.tenant_id = c.tenant_id AND p.contract_id = c.id AND p.housing_allowance > 0 \
                             AND p.effective_from > GREATEST($2, c.start_date) \
                             AND NOT EXISTS (SELECT 1 FROM contract_pay_changes l WHERE l.tenant_id = p.tenant_id \
                                   AND l.contract_id = p.contract_id AND l.effective_from = p.effective_from \
                                   AND l.change_no > p.change_no)))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(today)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("count the people with housing"))
}

/// The switch of housing, alone, until the transaction ends. Whoever needs the open runs too locks them first: a contract
/// is written with its person held, and a calculation waits for that person with its run held.
pub async fn hold(tx: &mut TenantTx) -> Result<(), AppError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('housing_item:' || $1::text, 0))")
        .bind(tx.tenant().tenant_id.as_uuid())
        .execute(&mut **tx)
        .await
        .map_err(query_failed("lock the switch of housing"))?;
    Ok(())
}
