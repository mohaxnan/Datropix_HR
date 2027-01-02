//! The loans module as payroll sees it (card T-0122; payroll depends on loans,
//! architecture/module-boundaries.md), always in the caller's tenant transaction:
//! - [`hold_for_run`] — while a run is calculated: release what this run held before, then hold
//!   the SCHEDULED installments of ACTIVE loans due in or before the run's month that no other
//!   run holds, within the employee's Labour Law Art. 93 budget payroll passes in (T-0125: the
//!   deductions of a month stay ≤ half the wage; an installment that does not fit waits for the
//!   next run), and return the deduction lines per employee;
//! - [`confirm_run`] — when the run is locked: its held installments become DEDUCTED and loans
//!   without any open installment become COMPLETED (PAYROLL).
//!
//! An installment held by a run that is never locked stays held: early settlement and end of
//! service leave it to that run (documented trade-off, hardening backlog), until a run that was
//! never sent is deleted ([`release_run`], T-0226).
//!
//! T-0154: a run never holds an installment of a loan whose payment is not recorded (loans from
//! before migration 0036 need no record), and the employee hears once per loan and month when an
//! installment due in or before the run's month waits for a later run (LOAN_CARRIED).

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::lifecycle::{Event, record_event};
use crate::loans::{CompletedVia, LoanKind, complete_if_done};
use crate::month_changes::{NewSkip, store_skip};
use crate::query_failed;
use crate::schedule::add_months;

/// One deduction line for a payslip: (line code, amount in halalas).
pub type Deduction = (String, i64);

/// What a run holds of one employee's installments.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Held {
    /// Deducted by this run: one line per kind, summed.
    pub lines: Vec<Deduction>,
    /// Due but left for a later run (Labour Law Art. 93 budget): one line per kind, summed.
    pub carried: Vec<Deduction>,
    /// The loans behind `lines`: (loan, line code, amount), one per loan (T-0278).
    pub loans: Vec<(Uuid, String, i64)>,
}

impl Held {
    /// The total this run deducts.
    pub fn total(&self) -> i64 {
        self.lines.iter().map(|(_, amount)| amount).sum()
    }
}

fn add(list: &mut Vec<Deduction>, code: &str, amount: i64) {
    match list.iter_mut().find(|(c, _)| c == code) {
        Some((_, sum)) => *sum += amount,
        None => list.push((code.to_owned(), amount)),
    }
}

/// The payment of the loan is not recorded, so no run deducts it (T-0154; SQL, alias `l`).
macro_rules! not_paid_out {
    () => {
        "(l.payout_required AND l.disbursed_on IS NULL)"
    };
}

/// The free due installments of the employees `$3` up to the month `$2`, oldest first.
macro_rules! due_installments {
    () => {
        concat!(
            "SELECT i.id, l.id, l.employee_id, l.kind, i.amount FROM loan_installments i \
             JOIN loans l ON l.tenant_id = i.tenant_id AND l.id = i.loan_id \
             WHERE i.tenant_id = $1 AND i.status = 'SCHEDULED' AND i.payroll_run_id IS NULL AND i.due_month <= $2 \
               AND l.status = 'ACTIVE' AND l.employee_id = ANY($3) AND NOT ",
            not_paid_out!(),
            " ORDER BY l.employee_id, i.due_month, l.created_at, l.id, i.seq"
        )
    };
}

const DUE: &str = due_installments!();
/// The same, held until the transaction ends.
const HOLD_DUE: &str = concat!(due_installments!(), " FOR UPDATE OF i");

/// Each loan that was approved or paid out since `since`: (employee, when, the first
/// day whose pay it may move). Only for saying that a calculated run is out of date; a calculation says what the pay is.
pub async fn changed_since(
    tx: &mut TenantTx,
    since: DateTime<Utc>,
) -> Result<Vec<(Uuid, DateTime<Utc>, NaiveDate)>, AppError> {
    sqlx::query_as(
        "SELECT l.employee_id, GREATEST(l.decided_at, l.disbursement_recorded_at), d.first_day FROM loans l \
         CROSS JOIN LATERAL ( \
             SELECT min(i.due_month) AS first_day FROM loan_installments i \
             WHERE i.tenant_id = l.tenant_id AND i.loan_id = l.id AND i.status = 'SCHEDULED' \
               AND NOT (l.payout_required AND l.disbursed_on IS NULL) \
             UNION ALL \
             SELECT COALESCE(l.payout_due_on, l.decided_at::date) \
             WHERE l.payout_required AND l.disbursed_on IS NULL AND l.payout_way = 'IN_RUN') d \
         WHERE l.tenant_id = $1 AND l.status = 'ACTIVE' AND d.first_day IS NOT NULL \
           AND GREATEST(l.decided_at, l.disbursement_recorded_at) > $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(since)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read what changed for a run"))
}

/// Splits one employee's due installments (oldest first: (id, line code, amount)) between this
/// run and later runs within `budget` (pure, T-0125). Installments are never split, and the order
/// is kept: once one does not fit, it and every later one wait.
pub fn allocate(due: &[(Uuid, &'static str, i64)], budget: i64) -> (Vec<Uuid>, Held) {
    let mut left = budget.max(0);
    let mut fits = true;
    let mut taken = Vec::new();
    let mut held = Held::default();
    for (id, code, amount) in due {
        if fits && *amount <= left {
            left -= amount;
            taken.push(*id);
            add(&mut held.lines, code, *amount);
        } else {
            fits = false;
            add(&mut held.carried, code, *amount);
        }
    }
    (taken, held)
}

/// Frees the installments `run_id` holds: the run is calculated again, or deleted (T-0226). Returns the
/// employee of each one.
pub async fn release_run(tx: &mut TenantTx, run_id: Uuid) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "UPDATE loan_installments i SET payroll_run_id = NULL FROM loans l \
         WHERE i.tenant_id = $1 AND i.payroll_run_id = $2 AND i.status = 'SCHEDULED' \
           AND l.tenant_id = i.tenant_id AND l.id = i.loan_id RETURNING l.employee_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("release installments"))
}

/// Frees what the runs `runs` hold of `employee`: inside a calculation that is undone (T-0290).
pub async fn release_of(tx: &mut TenantTx, employee: Uuid, runs: &[Uuid]) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE loan_installments i SET payroll_run_id = NULL FROM loans l \
         WHERE i.tenant_id = $1 AND i.payroll_run_id = ANY($3) AND i.status = 'SCHEDULED' \
           AND l.tenant_id = i.tenant_id AND l.id = i.loan_id AND l.employee_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(runs)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("release the installments of one person"))?;
    Ok(())
}

/// Holds the due installments of the employees in `budgets` for `run_id` (month starting
/// `month_start`), each employee within his Art. 93 budget (halalas; T-0125), and returns what is
/// held / carried per employee. A `trial` run only reads (T-0279): it holds no installment and tells nobody, so it
/// never stands in the way of a change of the loan.
pub async fn hold_for_run(
    tx: &mut TenantTx,
    run_id: Uuid,
    month_start: NaiveDate,
    budgets: &HashMap<Uuid, i64>,
    trial: bool,
) -> Result<HashMap<Uuid, Held>, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    release_run(tx, run_id).await?;
    let employees: Vec<Uuid> = budgets.keys().copied().collect();
    let read = if trial {
        sqlx::query_as(DUE)
    } else {
        sqlx::query_as(HOLD_DUE)
    };
    let rows: Vec<(Uuid, Uuid, Uuid, String, i64)> = read
        .bind(tenant)
        .bind(month_start)
        .bind(&employees)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("read due installments"))?;
    let mut due: HashMap<Uuid, Vec<(Uuid, &'static str, i64)>> = HashMap::new();
    let mut loan_of: HashMap<Uuid, (Uuid, Uuid)> = HashMap::new();
    for (id, loan, employee, kind, amount) in rows {
        let code = LoanKind::from_db(&kind).map_or("LOAN_INSTALLMENT", LoanKind::line_code);
        due.entry(employee).or_default().push((id, code, amount));
        loan_of.insert(id, (loan, employee));
    }
    let mut chosen = Vec::new();
    let mut carried_loans: Vec<(Uuid, Uuid)> = Vec::new();
    let mut out = HashMap::new();
    for (employee, list) in due {
        let (taken, mut held) = allocate(&list, budgets.get(&employee).copied().unwrap_or(0));
        for (id, code, amount) in list.iter().filter(|(id, ..)| taken.contains(id)) {
            let Some(&(loan, _)) = loan_of.get(id) else {
                continue;
            };
            match held.loans.iter_mut().find(|(known, ..)| *known == loan) {
                Some((.., sum)) => *sum += amount,
                None => held.loans.push((loan, (*code).to_owned(), *amount)),
            }
        }
        for (id, _, _) in &list {
            let carried = loan_of.get(id).filter(|_| !taken.contains(id));
            if let Some(pair) = carried.filter(|pair| !carried_loans.contains(pair)) {
                carried_loans.push(*pair);
            }
        }
        chosen.extend(taken);
        out.insert(employee, held);
    }
    if trial {
        return Ok(out);
    }
    for (loan, employee) in carried_loans {
        let period = crate::notices::period(month_start);
        crate::notices::to_employee(
            tx,
            alerts::NotificationKind::LoanCarried,
            loan,
            employee,
            alerts::NotificationParams {
                period: Some(period.clone()),
                ..alerts::NotificationParams::default()
            },
            Some(period),
        )
        .await?;
    }
    if !chosen.is_empty() {
        sqlx::query(
            "UPDATE loan_installments SET payroll_run_id = $2 WHERE tenant_id = $1 AND id = ANY($3)",
        )
        .bind(tenant)
        .bind(run_id)
        .bind(&chosen)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("hold installments"))?;
    }
    Ok(out)
}

/// The loans of `employees` with an installment due in or before the month starting `month_start` that
/// [`hold_for_run`] leaves out because the payment is not recorded: (employee, loan, the run that pays it out) (T-0202).
/// Not those that still wait for a run ([`crate::run_payout`]). One that a run carries is missing only when that run is an
/// earlier, locked one: the caller knows the runs.
pub async fn due_not_paid_out(
    tx: &mut TenantTx,
    employees: &[Uuid],
    month_start: NaiveDate,
) -> Result<Vec<(Uuid, Uuid, Option<Uuid>)>, AppError> {
    sqlx::query_as(concat!(
        "SELECT DISTINCT l.employee_id, l.id, l.payout_run_id FROM loan_installments i \
         JOIN loans l ON l.tenant_id = i.tenant_id AND l.id = i.loan_id \
         WHERE i.tenant_id = $1 AND i.status = 'SCHEDULED' AND i.due_month <= $2 \
           AND l.status = 'ACTIVE' AND l.employee_id = ANY($3) \
           AND (l.payout_way = 'OUTSIDE' OR l.payout_run_id IS NOT NULL) AND ",
        not_paid_out!(),
        " ORDER BY l.employee_id, l.id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(month_start)
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read loans not paid out"))
}

/// A change of a loan's schedule that waits for a decision (T-0202).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WaitingChange {
    pub employee_id: Uuid,
    pub loan_id: Uuid,
    pub approval_request_id: Option<Uuid>,
}

/// The waiting changes of loans that have an installment due in or before the month starting
/// `month_start`: the decision can change what that month deducts.
pub async fn waiting_changes(
    tx: &mut TenantTx,
    employees: &[Uuid],
    month_start: NaiveDate,
) -> Result<Vec<WaitingChange>, AppError> {
    let rows: Vec<(Uuid, Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT c.employee_id, c.loan_id, c.approval_request_id FROM loan_change_requests c \
         JOIN loans l ON l.tenant_id = c.tenant_id AND l.id = c.loan_id \
         WHERE c.tenant_id = $1 AND c.status = 'PENDING' AND c.employee_id = ANY($3) AND l.status = 'ACTIVE' \
           AND EXISTS (SELECT 1 FROM loan_installments i WHERE i.tenant_id = l.tenant_id AND i.loan_id = l.id \
                       AND i.status = 'SCHEDULED' AND i.due_month <= $2) \
         ORDER BY c.employee_id, c.created_at, c.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(month_start)
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read waiting loan changes"))?;
    Ok(rows
        .into_iter()
        .map(
            |(employee_id, loan_id, approval_request_id)| WaitingChange {
                employee_id,
                loan_id,
                approval_request_id,
            },
        )
        .collect())
}

/// An installment of a skipped month: [`postpone_month`] moves it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DueInstallment {
    pub id: Uuid,
    pub employee: Uuid,
    /// Halalas.
    pub amount: i64,
}

/// The SCHEDULED installments of PENDING or ACTIVE loans of `employees` due in the month starting `month_start`
/// that no run holds, or that `run_id` holds: what [`postpone_month`] moves once that run gave them back (T-0244 S5).
pub async fn due_in_month(
    tx: &mut TenantTx,
    employees: &[Uuid],
    month_start: NaiveDate,
    run_id: Uuid,
) -> Result<Vec<DueInstallment>, AppError> {
    if employees.is_empty() {
        return Ok(Vec::new());
    }
    let rows: Vec<(Uuid, Uuid, i64)> = sqlx::query_as(
        "SELECT i.id, l.employee_id, i.amount FROM loan_installments i \
         JOIN loans l ON l.tenant_id = i.tenant_id AND l.id = i.loan_id \
         WHERE i.tenant_id = $1 AND l.employee_id = ANY($2) AND l.status IN ('PENDING', 'ACTIVE') \
           AND i.status = 'SCHEDULED' AND i.due_month = $3 AND (i.payroll_run_id IS NULL OR i.payroll_run_id = $4) \
         ORDER BY l.employee_id, i.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(month_start)
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read installments of a skipped month"))?;
    Ok(rows
        .into_iter()
        .map(|(id, employee, amount)| DueInstallment {
            id,
            employee,
            amount,
        })
        .collect())
}

/// An installment that a skip of a payroll month moved, when the month is opened and skipped again ([`still_moved`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StillMoved {
    /// What the skipped month had, halalas.
    pub amount: i64,
    /// It is still to be deducted. False: a new plan of the loan replaced it.
    pub waits: bool,
}

/// What a skip of the payroll month at one of `skipped_at` moved of installment `id`, while that skip stands: the month
/// skipped again lists it again, nothing moves twice. None once it was deducted or settled, or its skip undone.
pub async fn still_moved(
    tx: &mut TenantTx,
    id: Uuid,
    skipped_at: &[DateTime<Utc>],
) -> Result<Option<StillMoved>, AppError> {
    let moved = crate::lifecycle::moved_by_skip(tx, id, skipped_at).await?;
    Ok(moved.and_then(|moved| moved.listed_again()))
}

/// The run that holds now what the payroll month skipped at one of `skipped_at` moved as installment `id`, if any: the same
/// row [`crate::lifecycle::settle_after_skip`] settles, which payroll calls after it locked this run (T-0244 S5). Not
/// locked here.
pub async fn holder_of(
    tx: &mut TenantTx,
    id: Uuid,
    skipped_at: &[DateTime<Utc>],
) -> Result<Option<Uuid>, AppError> {
    if let Some(moved) = crate::lifecycle::moved_by_skip(tx, id, skipped_at).await? {
        return Ok(moved.holder());
    }
    let found: Option<Option<Uuid>> = sqlx::query_scalar(
        "SELECT payroll_run_id FROM loan_installments WHERE tenant_id = $1 AND id = $2 AND status = 'SCHEDULED'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the run holding an installment"))?;
    Ok(found.flatten())
}

/// What [`postpone_month`] moved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MonthPostponed {
    /// Loans with at least one installment moved.
    pub loans: u64,
    /// Installments moved to a month added at the end of their loan.
    pub installments: u64,
}

/// A payroll month of `employees` is skipped (T-0244 S5; the Owner's rule of T-0279): the free SCHEDULED installment
/// due IN the month starting `month_start` of each PENDING or ACTIVE loan of theirs moves to ONE month added after
/// the loan's last one, and the skipped month reads 0. Every other installment keeps its month and its amount.
/// A loan with nothing due in that month is untouched: one that starts later, one whose month was skipped before (so
/// skip, undo and skip again adds one month only, q799 B1). Installments due before it (left over by the Art. 93
/// budget) stay where they are; two installments of one loan in the month get a month each. Payroll calls this in
/// its transaction, after freeing what the skipped run held and while no run of a later month exists, so no target
/// month is closed. Not the employee's own act: the yearly limit and the consent check do not apply; an installment
/// that now falls after the end of service is settled by the final settlement as before.
/// Per loan: the schedule version goes up (a screen that read the old one gets 409 STALE), a MONTH_SKIPPED event per
/// installment, and the employee is told that an installment moved (LOAN_CARRIED, no amount). Once the month is open
/// again, [`crate::month_changes::undo_skip`] takes the loan's skip back; opening it alone moves nothing.
pub async fn postpone_month(
    tx: &mut TenantTx,
    employees: &[Uuid],
    month_start: NaiveDate,
    actor: Option<Uuid>,
) -> Result<MonthPostponed, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    if employees.is_empty() {
        return Ok(MonthPostponed::default());
    }
    // The loan rows first, by id, as every schedule change locks them (lifecycle).
    let loans: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT l.id, l.employee_id FROM loans l \
         WHERE l.tenant_id = $1 AND l.employee_id = ANY($2) AND l.status IN ('PENDING', 'ACTIVE') \
           AND EXISTS (SELECT 1 FROM loan_installments i WHERE i.tenant_id = l.tenant_id AND i.loan_id = l.id \
                       AND i.status = 'SCHEDULED' AND i.payroll_run_id IS NULL AND i.due_month = $3) \
         ORDER BY l.id FOR UPDATE OF l",
    )
    .bind(tenant)
    .bind(employees)
    .bind(month_start)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("lock loans of a skipped month"))?;
    let mut count = MonthPostponed::default();
    for (loan, employee) in loans {
        let moved = move_to_the_end(tx, loan, month_start, actor).await?;
        if moved == 0 {
            continue;
        }
        crate::lifecycle::bump_version(tx, loan).await?;
        crate::notices::to_employee(
            tx,
            alerts::NotificationKind::LoanCarried,
            loan,
            employee,
            alerts::NotificationParams {
                period: Some(crate::notices::period(month_start)),
                ..alerts::NotificationParams::default()
            },
            None,
        )
        .await?;
        count.loans += 1;
        count.installments += moved;
    }
    Ok(count)
}

/// Moves the free installments of the locked `loan` due in `month` behind its last month, one month each, in place
/// (payroll keeps their ids, `payroll_skip_items`), with their skip and event. Returns how many.
async fn move_to_the_end(
    tx: &mut TenantTx,
    loan: Uuid,
    month: NaiveDate,
    actor: Option<Uuid>,
) -> Result<u64, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let rows: Vec<(Uuid, i64, Option<Uuid>)> = sqlx::query_as(
        "SELECT id, amount, added_by_skip_id FROM loan_installments WHERE tenant_id = $1 AND loan_id = $2 \
         AND status = 'SCHEDULED' AND payroll_run_id IS NULL AND due_month = $3 ORDER BY seq FOR UPDATE",
    )
    .bind(tenant)
    .bind(loan)
    .bind(month)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("lock installments of a skipped month"))?;
    // Not the row of an early payment (`LoanInstallment::early_payment`): it is no installment of its month.
    let mut last: Option<NaiveDate> = sqlx::query_scalar(
        "SELECT max(due_month) FROM loan_installments WHERE tenant_id = $1 AND loan_id = $2 AND status <> 'CANCELLED' \
         AND NOT (payment_id IS NOT NULL AND created_at = closed_at)",
    )
    .bind(tenant)
    .bind(loan)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find the last month of a loan"))?;
    let mut moved = 0;
    for (id, amount, source) in rows {
        let to = add_months(last.ok_or_else(AppError::internal)?, 1);
        let skip = NewSkip {
            month,
            amount,
            counted: false,
            source,
            change_request_id: None,
            actor,
        };
        let skip = store_skip(tx, loan, &skip).await?;
        sqlx::query(
            "UPDATE loan_installments SET due_month = $3, added_by_skip_id = $4 WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tenant)
        .bind(id)
        .bind(to)
        .bind(skip)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("move an installment of a skipped month"))?;
        let event = Event {
            kind: "MONTH_SKIPPED",
            month: Some(month),
            to_month: Some(to),
            amount: Some(amount),
            actor,
            ..Event::default()
        };
        record_event(tx, loan, event).await?;
        last = Some(to);
        moved += 1;
    }
    Ok(moved)
}

/// The payslip line codes of loan deductions (held or carried). The payout is [`crate::run_payout::LINE_CODE`].
pub fn is_line_code(code: &str) -> bool {
    code == LoanKind::Loan.line_code() || code == LoanKind::Advance.line_code()
}

/// Marks the installments held by `run_id` DEDUCTED and completes the loans that are fully
/// repaid. Returns the number of installments deducted.
pub async fn confirm_run(tx: &mut TenantTx, run_id: Uuid) -> Result<u64, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let loans: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE loan_installments SET status = 'DEDUCTED', closed_at = now() \
         WHERE tenant_id = $1 AND payroll_run_id = $2 AND status = 'SCHEDULED' RETURNING loan_id",
    )
    .bind(tenant)
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("deduct installments"))?;
    let count = u64::try_from(loans.len()).unwrap_or(u64::MAX);
    if !loans.is_empty() {
        complete_if_done(tx, &loans, CompletedVia::Payroll).await?;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    #[test]
    fn installments_within_the_budget_are_held() {
        let due = [
            (id(1), "LOAN_INSTALLMENT", 100),
            (id(2), "SALARY_ADVANCE", 50),
        ];
        let (taken, held) = allocate(&due, 150);
        assert_eq!(taken, vec![id(1), id(2)]);
        assert_eq!(held.total(), 150);
        assert!(held.carried.is_empty());
    }

    #[test]
    fn installments_are_never_split_and_keep_their_order() {
        let due = [
            (id(1), "LOAN_INSTALLMENT", 100),
            (id(2), "LOAN_INSTALLMENT", 100),
            (id(3), "SALARY_ADVANCE", 10),
        ];
        // 150 fits the first; the second does not, so it and the (small) third wait.
        let (taken, held) = allocate(&due, 150);
        assert_eq!(taken, vec![id(1)]);
        assert_eq!(held.lines, vec![("LOAN_INSTALLMENT".to_owned(), 100)]);
        assert_eq!(
            held.carried,
            vec![
                ("LOAN_INSTALLMENT".to_owned(), 100),
                ("SALARY_ADVANCE".to_owned(), 10)
            ]
        );
        let (taken, held) = allocate(&due, -5);
        assert!(taken.is_empty());
        assert_eq!(held.total(), 0);
    }
}
