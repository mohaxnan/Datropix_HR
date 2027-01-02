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
//! hardening backlog), until a run that was never sent is deleted ([`release_run`], T-0226).
//!
//! A skipped payroll month (T-0244 S5) gives back what its calculation held. [`held_by_run`] names it first;
//! when HR says the month's share was taken outside this system, [`settle_outside`] adds it to what was deducted,
//! and [`waive`] gives up the rest of a penalty (migration 0105): it is never held again.
//!
//! Objections (T-0142): a penalty whose objection is open (SUBMITTED) is not held by a new
//! calculation — it is reported as carried with [`CapReason::Objection`]. A decided objection sets
//! the amount the penalty takes (ACCEPTED 0, AMENDED lower); money already deducted above it is
//! refunded: the next calculated run holds the refund (an ADDITION line DISCIPLINARY_REFUND) and its
//! manual lock confirms it.
//!
//! Exemptions (T-0299): what was still to be taken is given up with [`waive`]; money that was taken and is to be given
//! back goes the way of the refunds above ([`hold_refunds`]).

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};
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
    /// The employee's objection to the penalty is still open (T-0142).
    Objection,
}

/// What a run holds of one employee's penalties.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Held {
    /// Deducted by this run: one line per line code, summed.
    pub lines: Vec<Deduction>,
    /// Due but carried to a later run: (line code, amount, why), one per code and reason.
    pub carried: Vec<(String, i64, CapReason)>,
    /// Refunds of penalty money deducted above an objection decision: ADDITION lines (T-0142).
    pub refunds: Vec<Deduction>,
    /// The violations behind `lines` and `refunds`: (violation, line code, amount) (T-0278).
    pub violations: Vec<(Uuid, String, i64)>,
}

/// The payslip line code of a refunded penalty amount.
pub const REFUND_LINE: &str = "DISCIPLINARY_REFUND";

/// The money a penalty takes after its objection decision (SQL, alias `v`).
macro_rules! effective_amount {
    () => {
        "COALESCE((SELECT LEAST(o.outcome_amount, v.deduction_amount) FROM discipline_objections o \n          WHERE o.tenant_id = v.tenant_id AND o.violation_id = v.id AND o.status IN ('ACCEPTED', 'AMENDED')), \n          v.deduction_amount)"
    };
}

/// Whether the penalty's objection is open (SQL, alias `v`).
macro_rules! objection_open {
    () => {
        "EXISTS (SELECT 1 FROM discipline_objections o WHERE o.tenant_id = v.tenant_id \n          AND o.violation_id = v.id AND o.status = 'SUBMITTED')"
    };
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

/// Each penalty that was approved, objected to, decided about or given back since `since`: (employee, when, the first
/// day whose pay it may move). Only for saying that a calculated run is out of date; a calculation says what the pay is.
pub async fn changed_since(
    tx: &mut TenantTx,
    since: DateTime<Utc>,
) -> Result<Vec<(Uuid, DateTime<Utc>, NaiveDate)>, AppError> {
    sqlx::query_as(
        "SELECT v.employee_id, c.at, v.deduct_month FROM discipline_violations v \
         CROSS JOIN LATERAL ( \
             SELECT v.decided_at AS at WHERE v.deducted_at IS NULL AND v.waived_at IS NULL \
             UNION ALL \
             SELECT GREATEST(o.submitted_at, o.withdrawn_at, o.decided_at) FROM discipline_objections o \
             WHERE o.tenant_id = v.tenant_id AND o.violation_id = v.id \
               AND (v.waived_at IS NULL AND v.deducted_at IS NULL OR o.status IN ('ACCEPTED', 'AMENDED')) \
             UNION ALL \
             SELECT e.exempted_at FROM discipline_exemptions e \
             WHERE e.tenant_id = v.tenant_id AND e.violation_id = v.id AND e.taken_money = 'REFUND' \
               AND e.taken_amount > e.refunded_total) c \
         WHERE v.tenant_id = $1 AND v.status = 'APPROVED' AND v.deduct_month IS NOT NULL AND c.at > $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(since)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read what changed for a run"))
}

/// What [`release_run`] freed: the employee of each one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Released {
    pub penalties: Vec<Uuid>,
    /// Refunds of decided objections: still owed, the next run holds them.
    pub refunds: Vec<Uuid>,
}

/// Frees the penalties and refunds `run_id` holds: the run is calculated again, or deleted (T-0226).
pub async fn release_run(tx: &mut TenantTx, run_id: Uuid) -> Result<Released, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let penalties = sqlx::query_scalar(
        "UPDATE discipline_violations SET payroll_run_id = NULL, held_amount = 0 \
         WHERE tenant_id = $1 AND payroll_run_id = $2 AND deducted_at IS NULL RETURNING employee_id",
    )
    .bind(tenant)
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("release penalties"))?;
    let refunds: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE discipline_objections SET refund_run_id = NULL, refund_held = 0 \
         WHERE tenant_id = $1 AND refund_run_id = $2 RETURNING employee_id",
    )
    .bind(tenant)
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("release refunds"))?;
    let exempted: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE discipline_exemptions SET refund_run_id = NULL, refund_held = 0 \
         WHERE tenant_id = $1 AND refund_run_id = $2 RETURNING employee_id",
    )
    .bind(tenant)
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("release refunds of exemptions"))?;
    let refunds = [refunds, exempted].concat();
    Ok(Released { penalties, refunds })
}

/// Holds the due penalties of the employees in `limits` for `run_id` (month starting
/// `month_start`) within their limits, and the refunds they are owed, and returns what is held /
/// carried / refunded per employee. A penalty under an open objection is carried, never held. The penalties in
/// `settled_outside` are left out: their share of this month was taken outside this system when the month was
/// skipped before (T-0244 S5, q828-5), so the month never takes it again.
pub async fn hold_for_run(
    tx: &mut TenantTx,
    run_id: Uuid,
    month_start: NaiveDate,
    limits: &HashMap<Uuid, PenaltyLimits>,
    settled_outside: &[Uuid],
) -> Result<HashMap<Uuid, Held>, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    release_run(tx, run_id).await?;
    let employees: Vec<Uuid> = limits.keys().copied().collect();
    let rows: Vec<(Uuid, Uuid, String, i64, bool)> = sqlx::query_as(concat!(
        "SELECT v.id, v.employee_id, v.penalty_kind, ",
        effective_amount!(),
        " - v.deducted_total, ",
        objection_open!(),
        " FROM discipline_violations v \
         WHERE v.tenant_id = $1 AND v.status = 'APPROVED' AND v.deducted_at IS NULL AND v.payroll_run_id IS NULL \
           AND v.waived_at IS NULL \
           AND v.deduction_amount > v.deducted_total AND v.deduct_month <= $2 AND v.employee_id = ANY($3) \
           AND NOT (v.id = ANY($4)) \
         ORDER BY v.employee_id, v.deduct_month, v.occurred_on, v.created_at, v.id FOR UPDATE OF v"
    ))
    .bind(tenant)
    .bind(month_start)
    .bind(&employees)
    .bind(settled_outside)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read payable penalties"))?;
    let mut payable: HashMap<Uuid, Vec<Payable>> = HashMap::new();
    let mut on_hold: HashMap<Uuid, Vec<(String, i64, CapReason)>> = HashMap::new();
    for (id, employee, kind, remaining, objected) in rows {
        let kind = PenaltyKind::from_db(&kind).unwrap_or(PenaltyKind::Deduction);
        if remaining <= 0 {
            // Voided or reduced by an objection below what was already deducted.
            continue;
        }
        if objected {
            add_carried(
                on_hold.entry(employee).or_default(),
                kind.line_code(),
                remaining,
                CapReason::Objection,
            );
            continue;
        }
        payable.entry(employee).or_default().push(Payable {
            id,
            kind,
            remaining,
        });
    }
    let (mut ids, mut amounts) = (Vec::new(), Vec::new());
    let mut out: HashMap<Uuid, Held> = HashMap::new();
    for (employee, list) in payable {
        let (taken, mut held) = allocate(&list, limits.get(&employee).copied().unwrap_or_default());
        for (id, amount) in taken {
            if let Some(penalty) = list.iter().find(|penalty| penalty.id == id) {
                let code = penalty.kind.line_code().to_owned();
                held.violations.push((id, code, amount));
            }
            ids.push(id);
            amounts.push(amount);
        }
        out.insert(employee, held);
    }
    for (employee, carried) in on_hold {
        out.entry(employee).or_default().carried.extend(carried);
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
    for (employee, violation, refund) in hold_refunds(tx, run_id, &employees).await? {
        let held = out.entry(employee).or_default();
        add(&mut held.refunds, REFUND_LINE, refund);
        let source = (violation, REFUND_LINE.to_owned(), refund);
        held.violations.push(source);
    }
    Ok(out)
}

/// T-0140: releases the refunds `run_id` held for `employee_id` (he has no contract in the run, so
/// it pays nothing): they stay owed and the next run that covers him holds them again.
pub async fn release_refunds_of(
    tx: &mut TenantTx,
    run_id: Uuid,
    employee_id: Uuid,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE discipline_objections SET refund_run_id = NULL, refund_held = 0 \
         WHERE tenant_id = $1 AND refund_run_id = $2 AND employee_id = $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(employee_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("release refunds of an employee"))?;
    sqlx::query(
        "UPDATE discipline_exemptions SET refund_run_id = NULL, refund_held = 0 \
         WHERE tenant_id = $1 AND refund_run_id = $2 AND employee_id = $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(employee_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("release refunds of an exempted employee"))?;
    Ok(())
}

/// Holds for `run_id` the refunds the employees are owed: money deducted above an ACCEPTED /
/// AMENDED objection decision, not yet refunded and not held by another run (lazy: a run locked
/// after the decision only raises what is owed), and money an exemption gives back. Returns (employee, violation, amount)
/// per objection and exemption.
async fn hold_refunds(
    tx: &mut TenantTx,
    run_id: Uuid,
    employees: &[Uuid],
) -> Result<Vec<(Uuid, Uuid, i64)>, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    // A row deducted before migration 0024 took its whole amount at once (deducted_at set,
    // deducted_total 0); every later row counts deducted_total (a penalty fully deducted at an
    // AMENDED amount has deducted_at set with deducted_total below deduction_amount).
    let owed: Vec<(Uuid, Uuid, Uuid, i64)> = sqlx::query_as(
        "SELECT o.id, o.employee_id, o.violation_id, \
                CASE WHEN v.deducted_at IS NOT NULL AND v.deducted_total = 0 THEN v.deduction_amount ELSE v.deducted_total END \
                - o.outcome_amount - o.refunded_total \
         FROM discipline_objections o \
         JOIN discipline_violations v ON v.tenant_id = o.tenant_id AND v.id = o.violation_id \
         WHERE o.tenant_id = $1 AND o.status IN ('ACCEPTED', 'AMENDED') AND o.refund_run_id IS NULL \
           AND o.employee_id = ANY($2) \
         ORDER BY o.employee_id, o.decided_at, o.id FOR UPDATE OF o",
    )
    .bind(tenant)
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read owed refunds"))?;
    let mut held = hold_exemption_refunds(tx, run_id, employees).await?;
    let owed: Vec<_> = owed.into_iter().filter(|(.., a)| *a > 0).collect();
    if owed.is_empty() {
        return Ok(held);
    }
    let ids: Vec<Uuid> = owed.iter().map(|(id, ..)| *id).collect();
    let amounts: Vec<i64> = owed.iter().map(|(.., a)| *a).collect();
    sqlx::query(
        "UPDATE discipline_objections o SET refund_run_id = $2, refund_held = u.amount \
         FROM UNNEST($3::uuid[], $4::bigint[]) AS u(id, amount) WHERE o.tenant_id = $1 AND o.id = u.id",
    )
    .bind(tenant)
    .bind(run_id)
    .bind(&ids)
    .bind(&amounts)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("hold refunds"))?;
    held.extend(owed.into_iter().map(|(_, e, v, a)| (e, v, a)));
    Ok(held)
}

/// Holds for `run_id` what exemptions give back to `employees` and no run paid or holds yet (T-0299). The amount was fixed
/// when he was exempted, without what an objection gives back, so the two never pay the same halala twice.
async fn hold_exemption_refunds(
    tx: &mut TenantTx,
    run_id: Uuid,
    employees: &[Uuid],
) -> Result<Vec<(Uuid, Uuid, i64)>, AppError> {
    sqlx::query_as(
        "UPDATE discipline_exemptions SET refund_run_id = $2, refund_held = taken_amount - refunded_total \
         WHERE tenant_id = $1 AND taken_money = 'REFUND' AND refund_run_id IS NULL AND taken_amount > refunded_total \
           AND employee_id = ANY($3) RETURNING employee_id, violation_id, refund_held",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("hold refunds of exemptions"))
}

/// Adds the amounts held by `run_id` to what was deducted; a penalty whose whole (objection-
/// decided) amount is now deducted is DEDUCTED, the others are released for the next run; the
/// refunds the run held are confirmed. Returns how many penalties were (partly) deducted.
pub async fn confirm_run(tx: &mut TenantTx, run_id: Uuid) -> Result<u64, AppError> {
    let done = sqlx::query(concat!(
        "UPDATE discipline_violations v SET deducted_total = v.deducted_total + v.held_amount, held_amount = 0, \
         deducted_at = CASE WHEN v.deducted_total + v.held_amount >= ",
        effective_amount!(),
        " THEN now() END, \
         payroll_run_id = CASE WHEN v.deducted_total + v.held_amount >= ",
        effective_amount!(),
        " THEN v.payroll_run_id END \
         WHERE v.tenant_id = $1 AND v.payroll_run_id = $2 AND v.deducted_at IS NULL AND v.held_amount > 0"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("deduct penalties"))?;
    sqlx::query(
        "UPDATE discipline_objections SET refunded_total = refunded_total + refund_held, refund_held = 0, \
         refund_run_id = NULL WHERE tenant_id = $1 AND refund_run_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("confirm refunds"))?;
    sqlx::query(
        "UPDATE discipline_exemptions SET refunded_total = refunded_total + refund_held, refund_held = 0, \
         refund_run_id = NULL WHERE tenant_id = $1 AND refund_run_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("confirm refunds of exemptions"))?;
    Ok(done.rows_affected())
}

/// A penalty a run holds: what of it, and what locked runs deducted before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeldPenalty {
    pub id: Uuid,
    pub employee: Uuid,
    pub kind: PenaltyKind,
    /// Halalas the run holds.
    pub held: i64,
    pub deducted_total: i64,
}

/// The penalties `run_id` holds, by employee and id. Read before [`release_run`].
pub async fn held_by_run(tx: &mut TenantTx, run_id: Uuid) -> Result<Vec<HeldPenalty>, AppError> {
    let rows: Vec<(Uuid, Uuid, String, i64, i64)> = sqlx::query_as(
        "SELECT id, employee_id, penalty_kind, held_amount, deducted_total FROM discipline_violations \
         WHERE tenant_id = $1 AND payroll_run_id = $2 AND deducted_at IS NULL AND held_amount > 0 \
         ORDER BY employee_id, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read penalties a run holds"))?;
    Ok(rows
        .into_iter()
        .map(|(id, employee, kind, held, deducted_total)| HeldPenalty {
            id,
            employee,
            kind: PenaltyKind::from_db(&kind).unwrap_or(PenaltyKind::Deduction),
            held,
            deducted_total,
        })
        .collect())
}

/// A penalty as a payroll step outside a run sees it, row-locked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutsideState {
    /// The run that holds it now.
    pub held_by: Option<Uuid>,
    pub deducted_total: i64,
    /// What is still to be taken after its objection decision; 0 or less = nothing.
    pub remaining: i64,
    /// APPROVED, not deducted whole and not waived.
    pub open: bool,
    /// His objection waits for a decision.
    pub objection_open: bool,
}

/// What is still to be taken of each of the penalties `ids` of `employee` that [`deduct_in_settlement`] would take now: open, and without an
/// objection that waits. Read without a lock.
pub async fn open_amounts(
    tx: &mut TenantTx,
    employee: Uuid,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, i64>, AppError> {
    let rows: Vec<(Uuid, i64)> = sqlx::query_as(concat!(
        "SELECT v.id, ",
        effective_amount!(),
        " - v.deducted_total FROM discipline_violations v WHERE v.tenant_id = $1 AND v.employee_id = $2 AND v.id = ANY($3) \
         AND v.status = 'APPROVED' AND v.deducted_at IS NULL AND v.waived_at IS NULL AND NOT ",
        objection_open!()
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read what is open of the penalties of a last salary"))?;
    Ok(rows.into_iter().collect())
}

/// The run that holds penalty `id` now, read without a lock (the caller locks that run first). None: unknown or
/// held by none.
pub async fn holder_of(tx: &mut TenantTx, id: Uuid) -> Result<Option<Uuid>, AppError> {
    let held: Option<Option<Uuid>> = sqlx::query_scalar(
        "SELECT payroll_run_id FROM discipline_violations WHERE tenant_id = $1 AND id = $2 AND deducted_at IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the run that holds a penalty"))?;
    Ok(held.flatten())
}

/// Penalty `id`, row-locked for the rest of the transaction. None: unknown.
pub async fn lock_for_outside(
    tx: &mut TenantTx,
    id: Uuid,
) -> Result<Option<OutsideState>, AppError> {
    let row: Option<(Option<Uuid>, i64, i64, bool, bool)> = sqlx::query_as(concat!(
        "SELECT v.payroll_run_id, v.deducted_total, ",
        effective_amount!(),
        " - v.deducted_total, v.status = 'APPROVED' AND v.deducted_at IS NULL AND v.waived_at IS NULL, ",
        objection_open!(),
        " FROM discipline_violations v WHERE v.tenant_id = $1 AND v.id = $2 FOR UPDATE OF v"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("lock a penalty"))?;
    Ok(row.map(
        |(held_by, deducted_total, remaining, open, objection_open)| OutsideState {
            held_by,
            deducted_total,
            remaining,
            open,
            objection_open,
        },
    ))
}

/// `amount` of penalty `id` was taken outside this system for the month of the skipped run `run_id`: it counts as
/// deducted, as a locked run's share does ([`confirm_run`]); once nothing is left the penalty is DEDUCTED with that
/// run. A hold of another run is given up first. The caller locked the row ([`lock_for_outside`]) and checked it is
/// open.
pub async fn settle_outside(
    tx: &mut TenantTx,
    id: Uuid,
    amount: i64,
    run_id: Uuid,
) -> Result<(), AppError> {
    sqlx::query(concat!(
        "UPDATE discipline_violations v SET held_amount = 0, \
         deducted_total = v.deducted_total + GREATEST(0, LEAST($3, ",
        effective_amount!(),
        " - v.deducted_total)), \
         deducted_at = CASE WHEN v.deducted_total + $3 >= ",
        effective_amount!(),
        " THEN now() END, \
         payroll_run_id = CASE WHEN v.deducted_total + $3 >= ",
        effective_amount!(),
        " THEN $4::uuid END \
         WHERE v.tenant_id = $1 AND v.id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(amount)
    .bind(run_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("settle a penalty outside payroll"))?;
    Ok(())
}

/// Frees what the runs `runs` hold of `employee`: inside a calculation that is undone (T-0290).
pub async fn release_of(tx: &mut TenantTx, employee: Uuid, runs: &[Uuid]) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE discipline_violations SET payroll_run_id = NULL, held_amount = 0 \
         WHERE tenant_id = $1 AND employee_id = $2 AND payroll_run_id = ANY($3) AND deducted_at IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(runs)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("release the penalties of one person"))?;
    Ok(())
}

/// The confirmed final `settlement` of `employee` took `amount` of his penalty `id` with his last salary (T-0290): it counts as deducted, as a
/// locked run's share does ([`confirm_run`]). Returns the run that held it, which has to be calculated again. None: it is not open for
/// that amount any more, and nothing changed.
pub async fn deduct_in_settlement(
    tx: &mut TenantTx,
    (settlement, employee): (Uuid, Uuid),
    id: Uuid,
    amount: i64,
) -> Result<Option<Option<Uuid>>, AppError> {
    let Some(now) = lock_for_outside(tx, id).await? else {
        return Ok(None);
    };
    if !now.open || now.objection_open || amount <= 0 || now.remaining < amount {
        return Ok(None);
    }
    let done = sqlx::query(concat!(
        "UPDATE discipline_violations v SET held_amount = 0, payroll_run_id = NULL, deducted_total = v.deducted_total + $3, \
         deducted_at = CASE WHEN v.deducted_total + $3 >= ",
        effective_amount!(),
        " THEN now() END, deducted_by_settlement_id = $4 \
         WHERE v.tenant_id = $1 AND v.id = $2 AND v.employee_id = $5"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(amount)
    .bind(settlement)
    .bind(employee)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("deduct a penalty in a settlement"))?;
    Ok((done.rows_affected() == 1).then_some(now.held_by))
}

/// The company gives up what is left of penalty `id` (migration 0105): it is never held again. A hold of another
/// run is given up with it. The caller locked the row ([`lock_for_outside`]) and checked it is open; `reason` is
/// 10-300 characters, stays under RLS and is never logged.
pub async fn waive(tx: &mut TenantTx, id: Uuid, reason: &str) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE discipline_violations SET held_amount = 0, payroll_run_id = NULL, waived_at = now(), \
         waive_reason = $3 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(reason)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("waive a penalty"))?;
    Ok(())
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
