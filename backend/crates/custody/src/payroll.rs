//! Charges for custody items as payroll sees them (card T-0154 B3; payroll depends on custody), always
//! in the caller's tenant transaction:
//! - [`release_run`]: a run that is calculated again or deleted gives its charges back;
//! - [`hold_for_run`]: while a run is calculated, release what this run held, then hold the due part
//!   of the PAYROLL charges within the employee's limits of the month: at most five days' wage (Labour
//!   Law Art. 91) and what is left of the half-wage budget of all deductions (Art. 93). The rest is
//!   carried. A charge under an open objection is never held; it is shown as carried;
//! - [`lock_held`]: before a run is checked for the lock, keep its charges from changing;
//! - [`confirm_run`]: when the run is locked, what it held is deducted; a charge with nothing left is
//!   RECOVERED;
//! - a skipped payroll month (T-0244 S5) gives back what its calculation held: [`held_by_run`] names it first; HR
//!   may then say the month's share was taken outside this system ([`settle_outside`], deducted as a lock does) or
//!   give up the rest ([`waive`], WAIVED as the custody screen does).
//!
//! The first month is fixed when the case is decided or answered. A run of that month may be calculated
//! before it begins, so the last day to object must ALSO have passed on the day of the calculation (then it
//! has passed at the lock too, s530-B1): a charge he may still object to is left out and reported as
//! waiting, with that day, and a later calculation takes it. A charge held by a run that is never locked stays held, as penalties do.

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::query_failed;

/// The payslip line code of a charge.
pub const LINE_CODE: &str = "CUSTODY_DAMAGE";

/// The limits of one employee's charges in one payroll month (halalas).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DamageLimits {
    /// Art. 91: at most five days' wage.
    pub monthly_cap: i64,
    /// Art. 93: what the other deductions left of half the wage.
    pub budget: i64,
}

/// What a run takes of one employee's charges, and why the rest waits.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Held {
    /// Deducted by this run.
    pub taken: i64,
    /// Carried: above the monthly cap.
    pub over_cap: i64,
    /// Carried: the half-wage budget is used up.
    pub over_budget: i64,
    /// Carried: his objection is open.
    pub objected: i64,
    /// Not taken yet: he may still object up to and including that day; without a day he was not told of the
    /// charge yet. One per charge.
    pub waiting: Vec<(i64, Option<NaiveDate>)>,
    /// The charges behind `taken`: (charge, amount) (T-0278).
    pub charges: Vec<(Uuid, i64)>,
}

/// Splits one employee's due charges (oldest first) between this month and later (pure). Returns the
/// (case, amount held) pairs and the sums.
fn allocate(due: &[(Uuid, i64)], limits: DamageLimits) -> (Vec<(Uuid, i64)>, Held) {
    let mut cap = limits.monthly_cap.max(0);
    let mut budget = limits.budget.max(0);
    let mut taken = Vec::new();
    let mut held = Held::default();
    for &(id, remaining) in due {
        let within_cap = remaining.min(cap);
        let take = within_cap.min(budget);
        cap -= take;
        budget -= take;
        if take > 0 {
            taken.push((id, take));
        }
        held.taken += take;
        held.over_cap += remaining - within_cap;
        held.over_budget += within_cap - take;
    }
    (taken, held)
}

/// Sets free what `run_id` holds and returns whose charges they are, one entry per charge.
pub async fn release_run(tx: &mut TenantTx, run_id: Uuid) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "UPDATE custody_damage_cases SET payroll_run_id = NULL, held_amount = 0 \
         WHERE tenant_id = $1 AND payroll_run_id = $2 RETURNING employee_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("release custody charges"))
}

/// Who settled the amount of a charge that `run_id` holds: the one who decided it, and the one who
/// answered the objection. They prepared that run and do not approve it in somebody's place.
pub async fn deciders_of_run(tx: &mut TenantTx, run_id: Uuid) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "SELECT DISTINCT d.membership_id FROM custody_damage_cases c \
         CROSS JOIN LATERAL (VALUES (c.decided_by_membership_id), (c.answered_by_membership_id)) AS d (membership_id) \
         WHERE c.tenant_id = $1 AND c.payroll_run_id = $2 AND d.membership_id IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read who decided the charges of a run"))
}

/// Each charge for a custody item that was decided, objected to, answered or closed by a person since `since`: (employee, when, the first
/// day whose pay it may move). Only for saying that a calculated run is out of date; a calculation says what the pay is.
pub async fn changed_since(
    tx: &mut TenantTx,
    since: DateTime<Utc>,
) -> Result<Vec<(Uuid, DateTime<Utc>, NaiveDate)>, AppError> {
    sqlx::query_as(
        "SELECT employee_id, c.at, COALESCE(deduct_month, decided_at::date) FROM custody_damage_cases \
         CROSS JOIN LATERAL (SELECT GREATEST(decided_at, objected_at, answered_at, \
             CASE WHEN closed_by_membership_id IS NOT NULL THEN closed_at END) AS at) c \
         WHERE tenant_id = $1 AND recovery = 'PAYROLL' AND decided_at IS NOT NULL AND c.at > $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(since)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read what changed for a run"))
}

/// Holds for `run_id` (month starting `month_start`) the due charges of the employees in `limits`. Nothing
/// of a charge he was not told of, or may still object to on `today`, is held, unless his objection was
/// already answered. The charges in `settled_outside` are left out: their share of this month was taken outside this
/// system when the month was skipped before (T-0244 S5, q828-5).
pub async fn hold_for_run(
    tx: &mut TenantTx,
    run_id: Uuid,
    month_start: NaiveDate,
    today: NaiveDate,
    limits: &HashMap<Uuid, DamageLimits>,
    settled_outside: &[Uuid],
) -> Result<HashMap<Uuid, Held>, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    release_run(tx, run_id).await?;
    let employees: Vec<Uuid> = limits.keys().copied().collect();
    // (case, employee, remaining, objection open, waits, last day to object when he was told)
    let rows: Vec<(Uuid, Uuid, i64, bool, bool, Option<NaiveDate>)> = sqlx::query_as(
        "SELECT id, employee_id, due_amount - deducted_total, coalesce(objection_status = 'SUBMITTED', false), \
                answered_at IS NULL AND (told_on IS NULL OR objection_deadline >= $4), \
                CASE WHEN told_on IS NOT NULL THEN objection_deadline END \
         FROM custody_damage_cases \
         WHERE tenant_id = $1 AND status = 'CHARGED' AND recovery = 'PAYROLL' AND payroll_run_id IS NULL \
           AND due_amount > deducted_total AND employee_id = ANY($3) AND NOT (id = ANY($5)) \
           AND CASE WHEN told_on IS NULL THEN date_trunc('month', decided_at AT TIME ZONE 'Asia/Riyadh')::date \
                    ELSE deduct_month END <= $2 \
         ORDER BY employee_id, deduct_month, created_at, id FOR UPDATE",
    )
    .bind(tenant)
    .bind(month_start)
    .bind(&employees)
    .bind(today)
    .bind(settled_outside)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read due custody charges"))?;
    let mut due: HashMap<Uuid, Vec<(Uuid, i64)>> = HashMap::new();
    let mut out: HashMap<Uuid, Held> = HashMap::new();
    for (id, employee, remaining, open, waits, until) in rows {
        if open {
            out.entry(employee).or_default().objected += remaining;
        } else if waits {
            let waiting = &mut out.entry(employee).or_default().waiting;
            waiting.push((remaining, until));
        } else {
            due.entry(employee).or_default().push((id, remaining));
        }
    }
    let (mut ids, mut amounts) = (Vec::new(), Vec::new());
    for (employee, list) in due {
        let (taken, held) = allocate(&list, limits.get(&employee).copied().unwrap_or_default());
        let all = out.entry(employee).or_default();
        for (id, amount) in taken {
            ids.push(id);
            amounts.push(amount);
            all.charges.push((id, amount));
        }
        all.taken = held.taken;
        all.over_cap = held.over_cap;
        all.over_budget = held.over_budget;
    }
    if !ids.is_empty() {
        sqlx::query(
            "UPDATE custody_damage_cases c SET payroll_run_id = $2, held_amount = u.amount \
             FROM UNNEST($3::uuid[], $4::bigint[]) AS u(id, amount) WHERE c.tenant_id = $1 AND c.id = u.id",
        )
        .bind(tenant)
        .bind(run_id)
        .bind(&ids)
        .bind(&amounts)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("hold custody charges"))?;
    }
    Ok(out)
}

/// Locks the charges `run_id` holds, before the run is compared with its inputs for the lock: a waiver
/// or a payment waits until the run is locked or refused, so nothing is deducted for a closed case.
pub async fn lock_held(tx: &mut TenantTx, run_id: Uuid) -> Result<(), AppError> {
    sqlx::query(
        "SELECT id FROM custody_damage_cases WHERE tenant_id = $1 AND payroll_run_id = $2 ORDER BY id FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("lock held custody charges"))?;
    Ok(())
}

/// Adds what `run_id` held to what was deducted; a charge with nothing left is RECOVERED, the others
/// are free for the next run. Returns how many charges were (partly) deducted.
pub async fn confirm_run(tx: &mut TenantTx, run_id: Uuid) -> Result<u64, AppError> {
    let done = sqlx::query(
        "UPDATE custody_damage_cases SET deducted_total = deducted_total + held_amount, held_amount = 0, \
         payroll_run_id = NULL, \
         status = CASE WHEN deducted_total + held_amount >= due_amount THEN 'RECOVERED' ELSE status END, \
         closed_at = CASE WHEN deducted_total + held_amount >= due_amount THEN now() END \
         WHERE tenant_id = $1 AND payroll_run_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("deduct custody charges"))?;
    Ok(done.rows_affected())
}

/// A charge a run holds: what of it, and what locked runs deducted before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeldCharge {
    pub id: Uuid,
    pub employee: Uuid,
    /// Halalas the run holds.
    pub held: i64,
    pub deducted_total: i64,
}

/// The charges `run_id` holds, by employee and id. Read before [`release_run`].
pub async fn held_by_run(tx: &mut TenantTx, run_id: Uuid) -> Result<Vec<HeldCharge>, AppError> {
    let rows: Vec<(Uuid, Uuid, i64, i64)> = sqlx::query_as(
        "SELECT id, employee_id, held_amount, deducted_total FROM custody_damage_cases \
         WHERE tenant_id = $1 AND payroll_run_id = $2 AND held_amount > 0 ORDER BY employee_id, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read custody charges a run holds"))?;
    Ok(rows
        .into_iter()
        .map(|(id, employee, held, deducted_total)| HeldCharge {
            id,
            employee,
            held,
            deducted_total,
        })
        .collect())
}

/// A charge as a payroll step outside a run sees it, row-locked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutsideState {
    /// The run that holds it now.
    pub held_by: Option<Uuid>,
    pub deducted_total: i64,
    /// What is still to be paid or taken.
    pub remaining: i64,
    /// CHARGED, to be taken by payroll.
    pub open: bool,
    /// His objection waits for an answer.
    pub objection_open: bool,
}

/// What is still to be taken of each of the charges `ids` of `employee` that [`deduct_in_settlement`] would take now: open, and without an
/// objection that waits. Read without a lock.
pub async fn open_amounts(
    tx: &mut TenantTx,
    employee: Uuid,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, i64>, AppError> {
    let rows: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT id, coalesce(due_amount, 0) - deducted_total - coalesce(paid_amount, 0) FROM custody_damage_cases \
         WHERE tenant_id = $1 AND employee_id = $2 AND id = ANY($3) AND status = 'CHARGED' AND recovery = 'PAYROLL' \
           AND objection_status IS DISTINCT FROM 'SUBMITTED'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read what is open of the custody charges of a last salary"))?;
    Ok(rows.into_iter().collect())
}

/// The run that holds charge `id` now, read without a lock (the caller locks that run first). None: unknown or
/// held by none.
pub async fn holder_of(tx: &mut TenantTx, id: Uuid) -> Result<Option<Uuid>, AppError> {
    let held: Option<Option<Uuid>> = sqlx::query_scalar(
        "SELECT payroll_run_id FROM custody_damage_cases WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the run that holds a custody charge"))?;
    Ok(held.flatten())
}

/// Charge `id`, row-locked for the rest of the transaction. None: unknown.
pub async fn lock_for_outside(
    tx: &mut TenantTx,
    id: Uuid,
) -> Result<Option<OutsideState>, AppError> {
    let row: Option<(Option<Uuid>, i64, i64, bool, bool)> = sqlx::query_as(
        "SELECT payroll_run_id, deducted_total, coalesce(due_amount, 0) - deducted_total - coalesce(paid_amount, 0), \
                coalesce(status = 'CHARGED' AND recovery = 'PAYROLL', false), coalesce(objection_status = 'SUBMITTED', false) \
         FROM custody_damage_cases WHERE tenant_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("lock a custody charge"))?;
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

/// `amount` of charge `id` was taken outside this system: it counts as deducted, as a locked run's share does
/// ([`confirm_run`]); a charge with nothing left is RECOVERED, closed by `by`. A hold of another run is given up
/// first. The caller locked the row ([`lock_for_outside`]) and checked it is open.
pub async fn settle_outside(
    tx: &mut TenantTx,
    id: Uuid,
    amount: i64,
    by: Uuid,
    today: NaiveDate,
) -> Result<(), AppError> {
    let closed: bool = sqlx::query_scalar(
        "UPDATE custody_damage_cases SET held_amount = 0, payroll_run_id = NULL, \
         deducted_total = deducted_total + GREATEST(0, LEAST($3, due_amount - deducted_total - coalesce(paid_amount, 0))), \
         status = CASE WHEN deducted_total + coalesce(paid_amount, 0) + $3 >= due_amount THEN 'RECOVERED' ELSE status END, \
         closed_at = CASE WHEN deducted_total + coalesce(paid_amount, 0) + $3 >= due_amount THEN now() END, \
         closed_by_membership_id = CASE WHEN deducted_total + coalesce(paid_amount, 0) + $3 >= due_amount THEN $4::uuid END \
         WHERE tenant_id = $1 AND id = $2 RETURNING status = 'RECOVERED'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(amount)
    .bind(by)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("settle a custody charge outside payroll"))?;
    if closed {
        let case = crate::damage::load(tx, id, today)
            .await?
            .ok_or_else(AppError::internal)?;
        crate::damage::publish(tx, &case).await?;
    }
    Ok(())
}

/// Frees what the runs `runs` hold of `employee`: inside a calculation that is undone (T-0290).
pub async fn release_of(tx: &mut TenantTx, employee: Uuid, runs: &[Uuid]) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE custody_damage_cases SET payroll_run_id = NULL, held_amount = 0 \
         WHERE tenant_id = $1 AND employee_id = $2 AND payroll_run_id = ANY($3)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(runs)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("release the custody charges of one person"))?;
    Ok(())
}

/// The confirmed final settlement of `employee` took `amount` of his charge `id` with his last salary (T-0290): it counts as deducted, as a
/// locked run's share does ([`confirm_run`]). Returns the run that held it, which has to be calculated again. None: it is not open for
/// that amount any more, and nothing changed.
pub async fn deduct_in_settlement(
    tx: &mut TenantTx,
    employee: Uuid,
    id: Uuid,
    amount: i64,
) -> Result<Option<Option<Uuid>>, AppError> {
    let Some(now) = lock_for_outside(tx, id).await? else {
        return Ok(None);
    };
    if !now.open || now.objection_open || amount <= 0 || now.remaining < amount {
        return Ok(None);
    }
    let done = sqlx::query(
        "UPDATE custody_damage_cases SET deducted_total = deducted_total + $3, held_amount = 0, payroll_run_id = NULL, \
         status = CASE WHEN deducted_total + $3 >= due_amount THEN 'RECOVERED' ELSE status END, \
         closed_at = CASE WHEN deducted_total + $3 >= due_amount THEN now() END \
         WHERE tenant_id = $1 AND id = $2 AND employee_id = $4",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(amount)
    .bind(employee)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("deduct a custody charge in a settlement"))?;
    Ok((done.rows_affected() == 1).then_some(now.held_by))
}

/// The company gives up what is left of charge `id`: WAIVED with `reason`, closed by `by`, and the employee is told,
/// as [`crate::damage::waive`] does. A hold of another run is given up with it. The caller locked the row
/// ([`lock_for_outside`]) and checked it is open.
pub async fn waive(
    tx: &mut TenantTx,
    id: Uuid,
    reason: &str,
    by: Uuid,
    today: NaiveDate,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE custody_damage_cases SET status = 'WAIVED', waive_reason = $3, held_amount = 0, payroll_run_id = NULL, \
         closed_at = now(), closed_by_membership_id = $4 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(reason)
    .bind(by)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("waive a custody charge"))?;
    let case = crate::damage::load(tx, id, today)
        .await?
        .ok_or_else(AppError::internal)?;
    crate::damage::tell_decision(tx, &case, case.status.db_value()).await?;
    crate::damage::publish(tx, &case).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits(monthly_cap: i64, budget: i64) -> DamageLimits {
        DamageLimits {
            monthly_cap,
            budget,
        }
    }

    const A: Uuid = Uuid::from_u128(1);
    const B: Uuid = Uuid::from_u128(2);

    #[test]
    fn the_monthly_cap_carries_the_rest() {
        // Spec 13 §23 check 10: 1,200 with a daily wage of 150 → 750 this month, 450 later.
        let (taken, held) = allocate(&[(A, 120_000)], limits(75_000, 500_000));
        assert_eq!(taken, [(A, 75_000)]);
        assert_eq!(
            (held.taken, held.over_cap, held.over_budget),
            (75_000, 45_000, 0)
        );
    }

    #[test]
    fn two_charges_share_one_cap_and_one_budget() {
        let (taken, held) = allocate(&[(A, 300), (B, 400)], limits(500, 350));
        assert_eq!(taken, [(A, 300), (B, 50)]);
        assert_eq!(
            (held.taken, held.over_cap, held.over_budget),
            (350, 200, 150)
        );
    }

    #[test]
    fn without_room_nothing_is_taken() {
        let (taken, held) = allocate(&[(A, 300)], DamageLimits::default());
        assert!(taken.is_empty());
        assert_eq!(held.over_cap, 300);
    }
}
