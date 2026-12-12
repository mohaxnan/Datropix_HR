//! The discipline module as payroll sees it (card T-0124; payroll depends on discipline,
//! architecture/module-boundaries.md), always in the caller's tenant transaction:
//! - [`hold_for_run`] — while a run is calculated: release what this run held before, then hold
//!   the APPROVED, not yet deducted money penalties due in or before the run's month that no other
//!   run holds, WITHIN the employee's limits of the month (T-0125): Labour Law Art. 70 — the
//!   deduction penalties of one month at most 5 days' wage, the unpaid suspensions at most 5
//!   days' wage — and the Art. 93 budget payroll passes in (deductions ≤ half the wage). A penalty
//!   may be held in part: the rest carries to the next run;
//! - [`confirm_run`] — when the run is locked: the held amounts are added to `deducted_total`; a
//!   penalty is DEDUCTED once its whole amount is.
//!
//! A penalty held by a run that is never locked stays held (same trade-off as loan installments,
//! hardening backlog).

use std::collections::HashMap;

use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::query_failed;
use crate::rules::PenaltyKind;

/// One deduction line for a payslip: (line code, amount in halalas).
pub type Deduction = (String, i64);

/// The limits of one employee's penalties in one payroll month (halalas).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PenaltyLimits {
    /// Art. 70: DEDUCTION penalties of the month, at most 5 days' wage.
    pub deduction_cap: i64,
    /// Art. 70: SUSPENSION (unpaid days) of the month, at most 5 days' wage.
    pub suspension_cap: i64,
    /// Art. 93: what is left of half the wage after the other deductions.
    pub budget: i64,
}

/// Which limit kept (part of) a penalty for a later month.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapReason {
    /// Art. 70 monthly cap of the penalty kind.
    MonthlyCap,
    /// Art. 93 half-wage budget.
    HalfWage,
}

/// What a run holds of one employee's penalties.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Held {
    /// Deducted by this run: one line per line code, summed.
    pub lines: Vec<Deduction>,
    /// Due but carried to a later run: (line code, amount, why), one per code and reason.
    pub carried: Vec<(String, i64, CapReason)>,
}

/// One payable penalty: (violation id, kind, amount still to deduct).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Payable {
    pub id: Uuid,
    pub kind: PenaltyKind,
    pub remaining: i64,
}

fn add(list: &mut Vec<Deduction>, code: &str, amount: i64) {
    match list.iter_mut().find(|(c, _)| c == code) {
        Some((_, sum)) => *sum += amount,
        None => list.push((code.to_owned(), amount)),
    }
}

fn add_carried(list: &mut Vec<(String, i64, CapReason)>, code: &str, amount: i64, why: CapReason) {
    match list.iter_mut().find(|(c, _, r)| c == code && *r == why) {
        Some((_, sum, _)) => *sum += amount,
        None => list.push((code.to_owned(), amount, why)),
    }
}

/// Splits one employee's payable penalties (oldest first) between this month and later (pure).
/// Returns the (violation, amount held) pairs and the [`Held`] summary.
pub fn allocate(payable: &[Payable], limits: PenaltyLimits) -> (Vec<(Uuid, i64)>, Held) {
    let mut deduction_left = limits.deduction_cap.max(0);
    let mut suspension_left = limits.suspension_cap.max(0);
    let mut budget = limits.budget.max(0);
    let mut taken = Vec::new();
    let mut held = Held::default();
    for p in payable.iter().filter(|p| p.remaining > 0) {
        let kind_left = match p.kind {
            PenaltyKind::Suspension => &mut suspension_left,
            _ => &mut deduction_left,
        };
        let by_kind = p.remaining.min(*kind_left);
        let take = by_kind.min(budget);
        *kind_left -= take;
        budget -= take;
        let code = p.kind.line_code();
        if take > 0 {
            taken.push((p.id, take));
            add(&mut held.lines, code, take);
        }
        // The rest carries; the binding limit gives the reason (the monthly cap first).
        let over_cap = p.remaining - by_kind;
        let over_budget = by_kind - take;
        if over_cap > 0 {
            add_carried(&mut held.carried, code, over_cap, CapReason::MonthlyCap);
        }
        if over_budget > 0 {
            add_carried(&mut held.carried, code, over_budget, CapReason::HalfWage);
        }
    }
    (taken, held)
}

/// Holds the due penalties of the employees in `limits` for `run_id` (month starting
/// `month_start`) within their limits, and returns what is held / carried per employee.
pub async fn hold_for_run(
    tx: &mut TenantTx,
    run_id: Uuid,
    month_start: NaiveDate,
    limits: &HashMap<Uuid, PenaltyLimits>,
) -> Result<HashMap<Uuid, Held>, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    sqlx::query(
        "UPDATE discipline_violations SET payroll_run_id = NULL, held_amount = 0 \
         WHERE tenant_id = $1 AND payroll_run_id = $2 AND deducted_at IS NULL",
    )
    .bind(tenant)
    .bind(run_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("release penalties"))?;
    let employees: Vec<Uuid> = limits.keys().copied().collect();
    let rows: Vec<(Uuid, Uuid, String, i64)> = sqlx::query_as(
        "SELECT id, employee_id, penalty_kind, deduction_amount - deducted_total FROM discipline_violations \
         WHERE tenant_id = $1 AND status = 'APPROVED' AND deducted_at IS NULL AND payroll_run_id IS NULL \
           AND deduction_amount > deducted_total AND deduct_month <= $2 AND employee_id = ANY($3) \
         ORDER BY employee_id, deduct_month, occurred_on, created_at, id FOR UPDATE",
    )
    .bind(tenant)
    .bind(month_start)
    .bind(&employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read payable penalties"))?;
    let mut payable: HashMap<Uuid, Vec<Payable>> = HashMap::new();
    for (id, employee, kind, remaining) in rows {
        let kind = PenaltyKind::from_db(&kind).unwrap_or(PenaltyKind::Deduction);
        payable.entry(employee).or_default().push(Payable {
            id,
            kind,
            remaining,
        });
    }
    let (mut ids, mut amounts) = (Vec::new(), Vec::new());
    let mut out = HashMap::new();
    for (employee, list) in payable {
        let (taken, held) = allocate(&list, limits.get(&employee).copied().unwrap_or_default());
        for (id, amount) in taken {
            ids.push(id);
            amounts.push(amount);
        }
        out.insert(employee, held);
    }
    if !ids.is_empty() {
        sqlx::query(
            "UPDATE discipline_violations v SET payroll_run_id = $2, held_amount = u.amount \
             FROM UNNEST($3::uuid[], $4::bigint[]) AS u(id, amount) WHERE v.tenant_id = $1 AND v.id = u.id",
        )
        .bind(tenant)
        .bind(run_id)
        .bind(&ids)
        .bind(&amounts)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("hold penalties"))?;
    }
    Ok(out)
}

/// Adds the amounts held by `run_id` to what was deducted; a penalty whose whole amount is now
/// deducted is DEDUCTED, the others are released for the next run. Returns how many penalties
/// were (partly) deducted.
pub async fn confirm_run(tx: &mut TenantTx, run_id: Uuid) -> Result<u64, AppError> {
    let done = sqlx::query(
        "UPDATE discipline_violations SET deducted_total = deducted_total + held_amount, held_amount = 0, \
         deducted_at = CASE WHEN deducted_total + held_amount = deduction_amount THEN now() END, \
         payroll_run_id = CASE WHEN deducted_total + held_amount = deduction_amount THEN payroll_run_id END \
         WHERE tenant_id = $1 AND payroll_run_id = $2 AND deducted_at IS NULL AND held_amount > 0",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("deduct penalties"))?;
    Ok(done.rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(n: u128, kind: PenaltyKind, remaining: i64) -> Payable {
        Payable {
            id: Uuid::from_u128(n),
            kind,
            remaining,
        }
    }

    const D: PenaltyKind = PenaltyKind::Deduction;
    const S: PenaltyKind = PenaltyKind::Suspension;

    fn limits(cap: i64, budget: i64) -> PenaltyLimits {
        PenaltyLimits {
            deduction_cap: cap,
            suspension_cap: cap,
            budget,
        }
    }

    #[test]
    fn within_the_limits_everything_is_held() {
        let (taken, held) = allocate(&[p(1, D, 300), p(2, S, 200)], limits(1_000, 10_000));
        assert_eq!(
            taken,
            vec![(Uuid::from_u128(1), 300), (Uuid::from_u128(2), 200)]
        );
        assert_eq!(
            held.lines,
            vec![
                ("DISCIPLINARY_DEDUCTION".to_owned(), 300),
                ("SUSPENSION_UNPAID".to_owned(), 200)
            ]
        );
        assert!(held.carried.is_empty());
    }

    #[test]
    fn the_monthly_cap_splits_a_penalty_and_carries_the_rest() {
        // Cap 500 (5 days' wage): 300 + 400 → 300 + 200 held, 200 carried.
        let (taken, held) = allocate(
            &[p(1, D, 300), p(2, D, 400), p(3, D, 50)],
            limits(500, 10_000),
        );
        assert_eq!(
            taken,
            vec![(Uuid::from_u128(1), 300), (Uuid::from_u128(2), 200)]
        );
        assert_eq!(held.lines, vec![("DISCIPLINARY_DEDUCTION".to_owned(), 500)]);
        assert_eq!(
            held.carried,
            vec![(
                "DISCIPLINARY_DEDUCTION".to_owned(),
                250,
                CapReason::MonthlyCap
            )]
        );
    }

    #[test]
    fn deductions_and_suspensions_have_separate_caps() {
        let (_, held) = allocate(&[p(1, D, 600), p(2, S, 600)], limits(500, 10_000));
        assert_eq!(
            held.lines,
            vec![
                ("DISCIPLINARY_DEDUCTION".to_owned(), 500),
                ("SUSPENSION_UNPAID".to_owned(), 500)
            ]
        );
        assert_eq!(held.carried.len(), 2);
    }

    #[test]
    fn the_half_wage_budget_binds_after_the_cap() {
        let (taken, held) = allocate(&[p(1, D, 700), p(2, S, 100)], limits(500, 450));
        assert_eq!(taken, vec![(Uuid::from_u128(1), 450)]);
        assert_eq!(
            held.carried,
            vec![
                (
                    "DISCIPLINARY_DEDUCTION".to_owned(),
                    200,
                    CapReason::MonthlyCap
                ),
                ("DISCIPLINARY_DEDUCTION".to_owned(), 50, CapReason::HalfWage),
                ("SUSPENSION_UNPAID".to_owned(), 100, CapReason::HalfWage),
            ]
        );
    }

    #[test]
    fn no_limits_hold_nothing() {
        let (taken, held) = allocate(&[p(1, D, 700)], PenaltyLimits::default());
        assert!(taken.is_empty() && held.lines.is_empty());
        assert_eq!(held.carried[0].1, 700);
        let (taken, _) = allocate(&[p(1, D, 0)], limits(500, 500));
        assert!(taken.is_empty());
    }
}
