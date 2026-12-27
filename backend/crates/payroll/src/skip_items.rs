//! What a skipped payroll month gives back to waiting, and how HR closes it (card T-0244 S5 safeguards, migration
//! 0105; knowledge/payroll-exports-and-part-time.md §13).
//!
//! A skip ([`crate::month_order::skip`]) first calculates the month, so the server knows two things before anything
//! is freed:
//! - how many people have a wage due that month (gross above zero). A month with wages due is skipped only with
//!   the confirmation that they were paid outside this system (409 `wages_paid_outside` [`WAGES_DUE_CONFIRM`]): our
//!   system never pays a skipped month later;
//! - which items the calculation held: penalties, unpaid suspension days, custody charges, attendance differences,
//!   and the loan installments due that month. The skip stores them ([`store`]); the penalties, charges and
//!   differences wait for the next run again and the installments move one month on.
//!
//! In a month paid outside, the same money may already have been taken there. Before the next run HR closes each
//! penalty, suspension or custody charge once ([`close`]): SETTLED_OUTSIDE adds the month's share to what was
//! deducted (as a locked run does), CANCELLED gives up the rest (the penalty is waived, the charge WAIVED). An
//! attendance difference is settled outside on its own sheet (`/v1/time/sheet-differences/{id}/move`, which knows
//! which salary holds it); a moved installment is rescheduled on its loan. [`preview`] lists the same before the
//! skip (a calculation that rolls back) and after it (the stored rows).
//!
//! Everything needs `payroll.run.manage`. Amounts and reasons stay under RLS; the audit rows keep counts and codes.

use std::collections::{BTreeMap, HashMap};

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Utc};
use db::TenantTx;
use discipline::rules::PenaltyKind;
use kernel::{AppError, EmployeeRef, Money, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::runs::{PayrollRun, RunStatus, calculate_in, load, lock_status, mark_stale, not_open};
use crate::{
    Payroll, RUN_MANAGE, attendance_difference, conflict, field_error, invalid, query_failed,
};

pub const ITEM_CLOSED: Action = Action::new("payroll.skip_item.close");

/// 409 detail code (field `wages_paid_outside`): people have a wage due in the month; confirm that it was paid
/// outside this system. Detail `wages_due_count:<n>`.
pub const WAGES_DUE_CONFIRM: &str = "WAGES_DUE_CONFIRM";
/// 409 detail code (field `kind`): a loan installment moved, an attendance difference is settled on its sheet.
pub const NO_ACTION: &str = "NO_ACTION";
/// 409 detail code (field `outcome`): the item is closed already.
pub const CLOSED_ALREADY: &str = "CLOSED_ALREADY";
/// 409 detail code (field `item`): the item changed since the skip (a run deducted of it, it was waived, paid
/// or closed elsewhere, or the skip was taken back), so nothing is left that the month held.
pub const NOT_WAITING: &str = "NOT_WAITING";
/// 409 detail code (field `item`): a run that was sent for approval holds the item. Detail `run_month:<YYYY-MM>`.
pub const IN_RUN: &str = "IN_RUN";
/// 409 detail code (field `item`): the employee's objection waits for a decision; it can only be cancelled.
pub const OBJECTION_OPEN: &str = "OBJECTION_OPEN";
/// 409 detail code (field `item`): a run took or gave back the item while this call waited. Try again.
pub const PAYROLL_BUSY: &str = "PAYROLL_BUSY";
/// [`PayrollSkipItems::next_run_note`]: the skipped month's wage is not added to the next run.
pub const SKIPPED_WAGE_NOT_ADDED: &str = "SKIPPED_WAGE_NOT_ADDED";

/// Characters of a reason (migration 0105 CHECK).
const REASON: std::ops::RangeInclusive<usize> = 10..=300;

/// What kind of item a skipped month gave back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PayrollSkipItemKind {
    /// A money penalty (`/v1/discipline/violations/{id}`).
    Penalty,
    /// Unpaid suspension days of a penalty (`/v1/discipline/violations/{id}`).
    Suspension,
    /// A charge for a damaged or lost custody item (`/v1/custody/damage-cases/{id}`).
    CustodyCharge,
    /// Changed attendance days added to the month's salary.
    AttendanceDifference,
    /// A loan or advance installment due in the month; it moved one month on.
    LoanInstallment,
}

impl PayrollSkipItemKind {
    const fn db_value(self) -> &'static str {
        match self {
            PayrollSkipItemKind::Penalty => "PENALTY",
            PayrollSkipItemKind::Suspension => "SUSPENSION",
            PayrollSkipItemKind::CustodyCharge => "CUSTODY_CHARGE",
            PayrollSkipItemKind::AttendanceDifference => "ATTENDANCE_DIFFERENCE",
            PayrollSkipItemKind::LoanInstallment => "LOAN_INSTALLMENT",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        match value {
            "PENALTY" => Some(PayrollSkipItemKind::Penalty),
            "SUSPENSION" => Some(PayrollSkipItemKind::Suspension),
            "CUSTODY_CHARGE" => Some(PayrollSkipItemKind::CustodyCharge),
            "ATTENDANCE_DIFFERENCE" => Some(PayrollSkipItemKind::AttendanceDifference),
            "LOAN_INSTALLMENT" => Some(PayrollSkipItemKind::LoanInstallment),
            _ => None,
        }
    }

    /// HR closes it here.
    const fn closable(self) -> bool {
        matches!(
            self,
            PayrollSkipItemKind::Penalty
                | PayrollSkipItemKind::Suspension
                | PayrollSkipItemKind::CustodyCharge
        )
    }
}

/// How HR closed an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PayrollSkipItemOutcome {
    /// The month's share was taken outside this system: it counts as deducted and is never taken again.
    SettledOutside,
    /// The company gives up what is left: a penalty is waived, a custody charge WAIVED (the employee is told).
    Cancelled,
}

impl PayrollSkipItemOutcome {
    const fn db_value(self) -> &'static str {
        match self {
            PayrollSkipItemOutcome::SettledOutside => "SETTLED_OUTSIDE",
            PayrollSkipItemOutcome::Cancelled => "CANCELLED",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        match value {
            "SETTLED_OUTSIDE" => Some(PayrollSkipItemOutcome::SettledOutside),
            "CANCELLED" => Some(PayrollSkipItemOutcome::Cancelled),
            _ => None,
        }
    }
}

/// One item a skipped month gave back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollSkipItem {
    /// The stored row (`/v1/payroll/runs/{run_id}/skip-items/{item_id}/close`); null in the list before a skip.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub id: Option<Uuid>,
    pub kind: PayrollSkipItemKind,
    /// The row in its own module: the violation, the damage case or the installment; for an attendance difference the
    /// first of `difference_ids`.
    pub item_id: Uuid,
    pub employee: EmployeeRef,
    /// What the month's calculation held. An attendance difference below zero is taken from the employee.
    pub amount: Money,
    /// ATTENDANCE_DIFFERENCE: the differences (`/v1/time/sheet-differences/{id}`), each settled outside with `.../move`.
    /// Empty for the other kinds.
    pub difference_ids: Vec<Uuid>,
    /// Null while it waits for the next run (a LOAN_INSTALLMENT moved one month on).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub outcome: Option<PayrollSkipItemOutcome>,
    /// Why HR closed it; stays under RLS, never logged.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub outcome_reason: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_at: Option<Timestamp>,
    /// HR may close it with `.../close` now: a stored PENALTY, SUSPENSION or CUSTODY_CHARGE of the skip in force,
    /// not closed yet. Whether a run took it since is checked when it is closed (409 `item` NOT_WAITING).
    pub closable: bool,
}

/// Count and sum of one kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollSkipTotal {
    pub kind: PayrollSkipItemKind,
    pub count: i64,
    pub amount: Money,
}

/// What skipping a month gives back to waiting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollSkipItems {
    pub run_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
    pub status: RunStatus,
    /// People whose month has a wage due (gross above zero) in the calculation. Above zero, the skip needs
    /// `wages_paid_outside: true`. Null for a SKIPPED run (its payslips are gone; the audit row of the skip keeps it).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub wages_due_count: Option<i64>,
    /// By kind, employee code and item.
    pub items: Vec<PayrollSkipItem>,
    /// One per kind that has items, in the order of `PayrollSkipItemKind`.
    pub totals: Vec<PayrollSkipTotal>,
    /// Always SKIPPED_WAGE_NOT_ADDED: the skipped month's wage is not added to the next run.
    pub next_run_note: String,
}

/// The skipped run and what it gave back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollRunSkipResult {
    pub run: PayrollRun,
    pub released: PayrollSkipItems,
}

/// How HR closes an item.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayrollSkipItemCloseInput {
    pub outcome: PayrollSkipItemOutcome,
    /// 10-300 characters; stays under RLS, never logged.
    pub reason: String,
}

/// An item the calculation of a month held, before the skip stores it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Held {
    kind: PayrollSkipItemKind,
    item_id: Uuid,
    employee: Uuid,
    amount: i64,
    deducted_before: i64,
    difference_ids: Vec<Uuid>,
}

/// What the calculation of a month says before it is skipped.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Found {
    pub wages_due: i64,
    items: Vec<Held>,
}

impl Found {
    /// Item counts by kind, for the audit row.
    pub(crate) fn counts(&self) -> serde_json::Value {
        let mut counts: BTreeMap<&str, i64> = BTreeMap::new();
        for item in &self.items {
            *counts.entry(item.kind.db_value()).or_default() += 1;
        }
        json!(counts)
    }
}

/// What the calculated `run` (still holding its items, payslips not deleted) holds, and who of it has a wage due.
/// `people` = the people of its month, whose installments due in it move.
pub(crate) async fn found_in(
    tx: &mut TenantTx,
    run: &PayrollRun,
    people: &[Uuid],
) -> Result<Found, AppError> {
    let wages_due: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM payroll_payslips WHERE tenant_id = $1 AND run_id = $2 AND gross_amount > 0",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run.id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("count the wages due of a run"))?;
    let mut items = Vec::new();
    for penalty in discipline::payroll::held_by_run(tx, run.id).await? {
        let kind = match penalty.kind {
            PenaltyKind::Suspension => PayrollSkipItemKind::Suspension,
            _ => PayrollSkipItemKind::Penalty,
        };
        items.push(Held {
            kind,
            item_id: penalty.id,
            employee: penalty.employee,
            amount: penalty.held,
            deducted_before: penalty.deducted_total,
            difference_ids: Vec::new(),
        });
    }
    for charge in custody::payroll::held_by_run(tx, run.id).await? {
        items.push(Held {
            kind: PayrollSkipItemKind::CustodyCharge,
            item_id: charge.id,
            employee: charge.employee,
            amount: charge.held,
            deducted_before: charge.deducted_total,
            difference_ids: Vec::new(),
        });
    }
    for (employee, paid) in attendance_difference::paid_by_run(tx, run.id).await? {
        let Some(&first) = paid.difference_ids.first() else {
            continue;
        };
        if paid.amount == 0 {
            continue;
        }
        items.push(Held {
            kind: PayrollSkipItemKind::AttendanceDifference,
            item_id: first,
            employee,
            amount: paid.amount,
            deducted_before: 0,
            difference_ids: paid.difference_ids,
        });
    }
    let month = run.period_start.as_naive();
    for installment in loans::payroll::due_in_month(tx, people, month, run.id).await? {
        items.push(Held {
            kind: PayrollSkipItemKind::LoanInstallment,
            item_id: installment.id,
            employee: installment.employee,
            amount: installment.amount,
            deducted_before: 0,
            difference_ids: Vec::new(),
        });
    }
    Ok(Found { wages_due, items })
}

/// Stores what the skip of `run` gave back, under the run's `skipped_at` (set by the database in this transaction).
pub(crate) async fn store(tx: &mut TenantTx, run: Uuid, found: &Found) -> Result<(), AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    for item in &found.items {
        sqlx::query(
            "INSERT INTO payroll_skip_items (tenant_id, run_id, skipped_at, kind, item_id, employee_id, amount, \
             deducted_before, difference_ids) \
             SELECT $1, id, skipped_at, $3, $4, $5, $6, $7, $8 FROM payroll_runs \
             WHERE tenant_id = $1 AND id = $2 AND status = 'SKIPPED'",
        )
        .bind(tenant)
        .bind(run)
        .bind(item.kind.db_value())
        .bind(item.item_id)
        .bind(item.employee)
        .bind(item.amount)
        .bind(item.deducted_before)
        .bind(&item.difference_ids)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("store an item a skipped month gave back"))?;
    }
    Ok(())
}

/// One stored row.
struct Row {
    id: Uuid,
    kind: PayrollSkipItemKind,
    item_id: Uuid,
    employee: Uuid,
    amount: i64,
    deducted_before: i64,
    difference_ids: Vec<Uuid>,
    outcome: Option<PayrollSkipItemOutcome>,
    outcome_reason: Option<String>,
    decided_at: Option<DateTime<Utc>>,
    /// Of the skip in force.
    current: bool,
}

type RawRow = (
    Uuid,
    String,
    Uuid,
    Uuid,
    i64,
    i64,
    Vec<Uuid>,
    Option<String>,
    Option<String>,
    Option<DateTime<Utc>>,
    bool,
);

macro_rules! item_select {
    () => {
        "SELECT i.id, i.kind, i.item_id, i.employee_id, i.amount, i.deducted_before, i.difference_ids, i.outcome, \
                i.outcome_reason, i.decided_at, coalesce(r.status = 'SKIPPED' AND r.skipped_at = i.skipped_at, false) \
         FROM payroll_skip_items i JOIN payroll_runs r ON r.tenant_id = i.tenant_id AND r.id = i.run_id \
         WHERE i.tenant_id = $1 AND i.run_id = $2"
    };
}

fn to_row(raw: RawRow) -> Result<Row, AppError> {
    let (
        id,
        kind,
        item_id,
        employee,
        amount,
        deducted_before,
        difference_ids,
        outcome,
        reason,
        decided_at,
        current,
    ) = raw;
    Ok(Row {
        id,
        kind: PayrollSkipItemKind::from_db(&kind).ok_or_else(AppError::internal)?,
        item_id,
        employee,
        amount,
        deducted_before,
        difference_ids,
        outcome: outcome
            .as_deref()
            .map(|value| PayrollSkipItemOutcome::from_db(value).ok_or_else(AppError::internal))
            .transpose()?,
        outcome_reason: reason,
        decided_at,
        current,
    })
}

/// The rows the skip in force of `run` stored.
async fn stored_rows(tx: &mut TenantTx, run: Uuid) -> Result<Vec<Row>, AppError> {
    let rows: Vec<RawRow> = sqlx::query_as(concat!(
        item_select!(),
        " AND r.status = 'SKIPPED' AND r.skipped_at = i.skipped_at ORDER BY i.kind, i.employee_id, i.item_id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read what a skipped month gave back"))?;
    rows.into_iter().map(to_row).collect()
}

/// A name to fill in later by [`shown`].
fn unnamed(employee: Uuid) -> EmployeeRef {
    EmployeeRef {
        id: employee,
        employee_code: String::new(),
        full_name_ar: String::new(),
        full_name_en: String::new(),
    }
}

fn item_of(row: Row) -> PayrollSkipItem {
    PayrollSkipItem {
        id: Some(row.id),
        kind: row.kind,
        item_id: row.item_id,
        employee: unnamed(row.employee),
        amount: Money::from_halalas(row.amount),
        difference_ids: row.difference_ids,
        closable: row.current && row.outcome.is_none() && row.kind.closable(),
        outcome: row.outcome,
        outcome_reason: row.outcome_reason,
        decided_at: row.decided_at.map(Timestamp::from_datetime),
    }
}

/// Fills in the names of `items` (made by [`item_of`] or a preview).
async fn named(
    module: &Payroll,
    tx: &mut TenantTx,
    items: &mut [PayrollSkipItem],
) -> Result<(), AppError> {
    let mut people: Vec<Uuid> = items.iter().map(|item| item.employee.id).collect();
    people.sort_unstable();
    people.dedup();
    let org = module.attendance.approvals.org.clone();
    let names: HashMap<Uuid, EmployeeRef> = org.names(tx, &people).await?;
    for item in items {
        item.employee = names
            .get(&item.employee.id)
            .cloned()
            .ok_or_else(AppError::internal)?;
    }
    Ok(())
}

/// The list as it is shown: names, order, totals.
async fn shown(
    module: &Payroll,
    tx: &mut TenantTx,
    run: &PayrollRun,
    wages_due_count: Option<i64>,
    mut items: Vec<PayrollSkipItem>,
) -> Result<PayrollSkipItems, AppError> {
    named(module, tx, &mut items).await?;
    items.sort_by(|a, b| {
        (a.kind, &a.employee.employee_code, a.item_id).cmp(&(
            b.kind,
            &b.employee.employee_code,
            b.item_id,
        ))
    });
    let mut totals: Vec<PayrollSkipTotal> = Vec::new();
    for item in &items {
        match totals.last_mut() {
            Some(total) if total.kind == item.kind => {
                total.count += 1;
                total.amount = Money::from_halalas(total.amount.halalas() + item.amount.halalas());
            }
            _ => totals.push(PayrollSkipTotal {
                kind: item.kind,
                count: 1,
                amount: item.amount,
            }),
        }
    }
    Ok(PayrollSkipItems {
        run_id: run.id,
        month: run.month.clone(),
        status: run.status,
        wages_due_count,
        items,
        totals,
        next_run_note: SKIPPED_WAGE_NOT_ADDED.to_owned(),
    })
}

/// The stored list of the skipped `run`.
pub(crate) async fn of_skipped(
    module: &Payroll,
    tx: &mut TenantTx,
    run: &PayrollRun,
    wages_due_count: Option<i64>,
) -> Result<PayrollSkipItems, AppError> {
    let items = stored_rows(tx, run.id)
        .await?
        .into_iter()
        .map(item_of)
        .collect();
    shown(module, tx, run, wages_due_count, items).await
}

/// The list of what a skip of the open `run` would give back (nothing is stored yet).
async fn of_found(
    module: &Payroll,
    tx: &mut TenantTx,
    run: &PayrollRun,
    found: Found,
) -> Result<PayrollSkipItems, AppError> {
    let items = found
        .items
        .into_iter()
        .map(|held| PayrollSkipItem {
            id: None,
            kind: held.kind,
            item_id: held.item_id,
            employee: unnamed(held.employee),
            amount: Money::from_halalas(held.amount),
            difference_ids: held.difference_ids,
            outcome: None,
            outcome_reason: None,
            decided_at: None,
            closable: false,
        })
        .collect();
    shown(module, tx, run, Some(found.wages_due), items).await
}

/// The people of the run's month (their installments due in it move).
pub(crate) async fn people_of(tx: &mut TenantTx, run: &PayrollRun) -> Result<Vec<Uuid>, AppError> {
    let (from, to) = (run.period_start.as_naive(), run.period_end.as_naive());
    Ok(
        people::payroll::employees_for_period(tx, run.legal_entity_id, from, to, None)
            .await?
            .into_iter()
            .map(|person| person.id)
            .collect(),
    )
}

/// What skipping the month of `run_id` gives back. Needs `payroll.run.manage`. An open run is calculated and rolled
/// back, so nothing changes; a SKIPPED run lists what its skip stored. 404 unknown run (also another company's); 409
/// `status` RUN_NOT_OPEN (sent, approved or locked).
pub async fn preview(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
) -> Result<PayrollSkipItems, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_MANAGE).await?;
    let run = load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    if run.status == RunStatus::Skipped {
        let list = of_skipped(module, &mut tx, &run, None).await?;
        tx.commit().await?;
        return Ok(list);
    }
    if !run.status.is_open() {
        return Err(not_open());
    }
    // Boxed: the calculation is a large future. Rolled back below.
    let calculated = Box::pin(calculate_in(module, &mut tx, run.id)).await?;
    let people = people_of(&mut tx, &calculated).await?;
    let found = found_in(&mut tx, &calculated, &people).await?;
    let list = of_found(module, &mut tx, &run, found).await?;
    tx.rollback().await?;
    Ok(list)
}

/// Closes item `item_id` of the skipped `run_id`. Needs `payroll.run.manage`. 400 `reason` LENGTH; 404 unknown run
/// or item; 409 `status` NOT_SKIPPED; 409 `outcome` [`CLOSED_ALREADY`]; 409 `kind` [`NO_ACTION`]; 409 `item`
/// [`NOT_WAITING`], [`IN_RUN`], [`OBJECTION_OPEN`] (only SETTLED_OUTSIDE), [`PAYROLL_BUSY`]. A calculated run that
/// held the item gives it up and asks for a new calculation. Audited (codes only).
pub async fn close(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    item_id: Uuid,
    input: &PayrollSkipItemCloseInput,
) -> Result<PayrollSkipItem, AppError> {
    let reason = input.reason.trim();
    if !REASON.contains(&reason.chars().count()) {
        return Err(invalid("reason", "LENGTH"));
    }
    let (mut tx, run) = crate::month_order::held(module, caller, run_id).await?;
    if run.status != RunStatus::Skipped {
        return Err(conflict(
            "This payroll run is not skipped.",
            "status",
            crate::month_order::NOT_SKIPPED,
        ));
    }
    let raw: Option<RawRow> =
        sqlx::query_as(concat!(item_select!(), " AND i.id = $3 FOR UPDATE OF i"))
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(run.id)
            .bind(item_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(query_failed("lock an item a skipped month gave back"))?;
    let row = to_row(raw.ok_or_else(AppError::not_found)?)?;
    if row.outcome.is_some() {
        return Err(conflict(
            "This item is closed already.",
            "outcome",
            CLOSED_ALREADY,
        ));
    }
    if !row.kind.closable() {
        return Err(conflict(
            "A moved loan installment is rescheduled on its loan; an attendance difference is settled on its sheet.",
            "kind",
            NO_ACTION,
        ));
    }
    if !row.current {
        return Err(not_waiting());
    }
    let penalty = row.kind != PayrollSkipItemKind::CustodyCharge;
    // The run that holds it now first, then the item: a calculation locks in that order too.
    let holder = if penalty {
        discipline::payroll::holder_of(&mut tx, row.item_id).await?
    } else {
        custody::payroll::holder_of(&mut tx, row.item_id).await?
    };
    let holder_run = match holder {
        Some(holder) => Some(lock_status(&mut tx, holder).await?),
        None => None,
    };
    let state = if penalty {
        discipline::payroll::lock_for_outside(&mut tx, row.item_id)
            .await?
            .map(|s| {
                (
                    s.held_by,
                    s.deducted_total,
                    s.remaining,
                    s.open,
                    s.objection_open,
                )
            })
    } else {
        custody::payroll::lock_for_outside(&mut tx, row.item_id)
            .await?
            .map(|s| {
                (
                    s.held_by,
                    s.deducted_total,
                    s.remaining,
                    s.open,
                    s.objection_open,
                )
            })
    };
    let (held_by, deducted_total, remaining, open, objection_open) =
        state.ok_or_else(AppError::internal)?;
    if !open || remaining <= 0 || deducted_total != row.deducted_before {
        return Err(not_waiting());
    }
    if held_by != holder {
        return Err(conflict(
            "A payroll run took or gave back this item just now. Try again.",
            "item",
            PAYROLL_BUSY,
        ));
    }
    if let Some(holding) = holder_run.as_ref().filter(|run| !run.status.is_open()) {
        let mut error = conflict(
            "A payroll run that was sent for approval holds this item.",
            "item",
            IN_RUN,
        );
        error.details.push(field_error(
            format!("run_month:{}", holding.month),
            holding.status.db_value(),
        ));
        return Err(error);
    }
    if input.outcome == PayrollSkipItemOutcome::SettledOutside && objection_open {
        return Err(conflict(
            "The employee's objection waits for a decision; the item can only be cancelled now.",
            "item",
            OBJECTION_OPEN,
        ));
    }
    let by = caller.principal.membership_id;
    match (penalty, input.outcome) {
        (true, PayrollSkipItemOutcome::SettledOutside) => {
            discipline::payroll::settle_outside(&mut tx, row.item_id, row.amount, run.id).await?;
        }
        (true, PayrollSkipItemOutcome::Cancelled) => {
            discipline::payroll::waive(&mut tx, row.item_id, reason).await?;
        }
        (false, PayrollSkipItemOutcome::SettledOutside) => {
            custody::payroll::settle_outside(&mut tx, row.item_id, row.amount, by, module.today())
                .await?;
        }
        (false, PayrollSkipItemOutcome::Cancelled) => {
            custody::payroll::waive(&mut tx, row.item_id, reason, by, module.today()).await?;
        }
    }
    if let Some(holding) = holder_run.as_ref() {
        mark_stale(&mut tx, holding).await?;
    }
    sqlx::query(
        "UPDATE payroll_skip_items SET outcome = $3, outcome_reason = $4, decided_at = now(), \
         decided_by_membership_id = $5 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(row.id)
    .bind(input.outcome.db_value())
    .bind(reason)
    .bind(by)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("close an item a skipped month gave back"))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: ITEM_CLOSED,
            entity_type: "payroll_skip_item",
            entity_id: Some(row.id),
            before: Some(json!({
                "run_id": run.id, "month": run.month, "kind": row.kind, "item_id": row.item_id,
                "employee_id": row.employee, "outcome": null,
            })),
            after: Some(json!({
                "outcome": input.outcome, "run_given_up": holder_run.as_ref().map(|run| run.id),
            })),
        },
    )
    .await?;
    let raw: RawRow = sqlx::query_as(concat!(item_select!(), " AND i.id = $3"))
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(run.id)
        .bind(row.id)
        .fetch_one(&mut *tx)
        .await
        .map_err(query_failed("read a closed item"))?;
    let mut closed = [item_of(to_row(raw)?)];
    named(module, &mut tx, &mut closed).await?;
    tx.commit().await?;
    let [closed] = closed;
    Ok(closed)
}

fn not_waiting() -> AppError {
    conflict(
        "This item changed since the month was skipped; nothing of what the month held is left to close.",
        "item",
        NOT_WAITING,
    )
}

/// Fills [`PayrollRun::previous_month_skipped`]: the month right before each run that is not skipped itself, when
/// its legal entity skipped it.
pub(crate) async fn fill_previous_skipped(
    tx: &mut TenantTx,
    runs: &mut [PayrollRun],
) -> Result<(), AppError> {
    let ids: Vec<Uuid> = runs
        .iter()
        .filter(|run| run.status != RunStatus::Skipped)
        .map(|run| run.id)
        .collect();
    if ids.is_empty() {
        return Ok(());
    }
    let found: Vec<(Uuid, chrono::NaiveDate)> = sqlx::query_as(
        "SELECT r.id, p.period_start FROM payroll_runs r \
         JOIN payroll_runs p ON p.tenant_id = r.tenant_id AND p.legal_entity_id = r.legal_entity_id \
          AND p.status = 'SKIPPED' AND p.period_start = (r.period_start - interval '1 month')::date \
         WHERE r.tenant_id = $1 AND r.id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find skipped months before runs"))?;
    let found: HashMap<Uuid, chrono::NaiveDate> = found.into_iter().collect();
    for run in runs {
        if let Some(start) = found.get(&run.id) {
            run.previous_month_skipped = Some(start.format("%Y-%m").to_string());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_and_outcomes_round_trip_their_database_values() {
        for kind in [
            PayrollSkipItemKind::Penalty,
            PayrollSkipItemKind::Suspension,
            PayrollSkipItemKind::CustodyCharge,
            PayrollSkipItemKind::AttendanceDifference,
            PayrollSkipItemKind::LoanInstallment,
        ] {
            assert_eq!(PayrollSkipItemKind::from_db(kind.db_value()), Some(kind));
            let wire = serde_json::to_value(kind).unwrap();
            assert_eq!(wire, json!(kind.db_value()));
        }
        for outcome in [
            PayrollSkipItemOutcome::SettledOutside,
            PayrollSkipItemOutcome::Cancelled,
        ] {
            assert_eq!(
                PayrollSkipItemOutcome::from_db(outcome.db_value()),
                Some(outcome)
            );
            let wire = serde_json::to_value(outcome).unwrap();
            assert_eq!(wire, json!(outcome.db_value()));
        }
    }

    #[test]
    fn only_penalties_suspensions_and_custody_charges_are_closed_here() {
        assert!(PayrollSkipItemKind::Penalty.closable());
        assert!(PayrollSkipItemKind::Suspension.closable());
        assert!(PayrollSkipItemKind::CustodyCharge.closable());
        assert!(!PayrollSkipItemKind::AttendanceDifference.closable());
        assert!(!PayrollSkipItemKind::LoanInstallment.closable());
    }
}
