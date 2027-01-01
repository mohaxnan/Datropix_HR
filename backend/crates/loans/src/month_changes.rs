//! One month of a loan (card T-0279 S1): skip it, take the skip back, change its amount.
//!
//! A skipped month takes 0: its installment is cancelled (RESCHEDULED) and written again, with exactly its amount,
//! after the last month. `loan_skipped_months` (0124) keeps the month, so the schedule shows it and the skip can be
//! undone. The schedule trigger of 0036 is not loosened: every change is a new schedule version of the rows it
//! touches, every other month keeps its installment, and the installments always sum to the principal. A postponement
//! and a payroll month the company skips ([`crate::postpone_month`]) move their row in place and keep the same record.
//!
//! Lock order: one advisory lock per loan (two people on one loan: the second waits and reads 409 STALE), then the
//! payroll runs that pay the employee ([`crate::PayrollMonths::hold_runs`], never waited for: 409 PAYROLL_BUSY), then
//! the loan, then its open installments. Payroll locks a run before its loans too.
//!
//! What a run that was sent, approved or locked holds is never touched, and no installment is put into the month of
//! such a run (409, nothing saved). A run that is only calculated lets the installment go and asks for a new
//! calculation. Nobody changes his own loan; the consent rule holds (T-0228). Reasons stay under RLS, never logged.
//! The rules themselves are in [`crate::month_plan`].

use std::collections::BTreeSet;

use access::{Caller, Target};
use audit::{Action, Actor, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, Money, Timestamp};
use people::directory::EmployeeFacts;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::consent;
use crate::lifecycle::{
    Event, audit_change, check_version, lock_with_schedule, record_event, rewrite,
};
use crate::loans::{
    InstallmentStatus, Loan, LoanInstallment, LoanMonthChange, LoanSkippedMonth, format_month,
    load, parse_month, require_manage, require_repaying,
};
use crate::month_plan::{Change, Schedule, Skip};
use crate::timeline::LoanEventKind;
use crate::{LOAN_MANAGE, Loans, conflict, invalid, query_failed};

pub const LOAN_MONTH_SKIPPED: Action = Action::new("loans.loan.skip_month");
pub const LOAN_SKIP_UNDONE: Action = Action::new("loans.loan.undo_skip");
pub const LOAN_AMOUNT_CHANGED: Action = Action::new("loans.loan.change_amount");

const MAX_REASON: usize = 300;

/// Skip one open month of a loan.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SkipLoanMonthInput {
    /// The SCHEDULED installment whose month is skipped.
    pub installment_seq: i32,
    /// Up to 300 characters; stays under RLS, never logged.
    pub reason: Option<String>,
    /// The loan's `schedule_version` the caller saw (409 STALE otherwise; makes a retry safe).
    pub schedule_version: i32,
}

/// Take a skip back.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct UndoLoanSkipInput {
    /// Up to 300 characters; stays under RLS, never logged.
    pub reason: Option<String>,
    pub schedule_version: i32,
}

/// Another amount for one month; the last open installment takes the difference.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ChangeLoanMonthAmountInput {
    pub installment_seq: i32,
    /// At least 1 halala (0 is a skip) and not above the open balance.
    pub amount: Money,
    /// Up to 300 characters; stays under RLS, never logged.
    pub reason: Option<String>,
    pub schedule_version: i32,
}

/// Everything a change works on, locked.
struct Held {
    tx: TenantTx,
    loan: Loan,
    employee: EmployeeFacts,
    schedule: Schedule,
    /// For [`consent::refuse_heavier`].
    before: i64,
}

/// Permission, own loan, repaying, the locks in their order (see the module), the version. `skip` = the skip whose
/// month comes back, so its runs are held too.
async fn hold(
    module: &Loans,
    caller: &Caller<'_>,
    id: Uuid,
    version: i32,
    skip: Option<Uuid>,
) -> Result<Held, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, LOAN_MANAGE).await?;
    let loan = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    require_manage(&mut tx, caller, &loan).await?;
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('loans.month_change:' || $1::text, 0))",
    )
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("lock the months of a loan"))?;
    let loan = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    require_repaying(&loan)?;
    check_version(&loan, version)?;
    let mut open: Vec<&LoanInstallment> = loan.installments.iter().collect();
    open.retain(|i| i.status == InstallmentStatus::Scheduled);
    let mut from = open
        .iter()
        .filter_map(|i| parse_month(&i.due_month))
        .min()
        .ok_or_else(AppError::internal)?;
    if let Some(skip) = skip {
        from = from.min(active_skip(&mut tx, id, skip).await?.month);
    }
    let holders: BTreeSet<Uuid> = open.iter().filter_map(|i| i.payroll_run_id).collect();
    let holders: Vec<Uuid> = holders.into_iter().collect();
    let runs = module
        .payroll_months
        .hold_runs(&mut tx, loan.employee_id, from, &holders)
        .await?;
    let loan = lock_with_schedule(&mut tx, id).await?;
    let employee = require_manage(&mut tx, caller, &loan).await?;
    require_repaying(&loan)?;
    check_version(&loan, version)?;
    let before = consent::before_change(&mut tx, &loan, module.today()).await?;
    let schedule = Schedule::of(&loan, runs)?;
    Ok(Held {
        tx,
        loan,
        employee,
        schedule,
        before,
    })
}

impl Held {
    /// Writes the change, the event and the audit row, marks the calculated runs it touches, and commits.
    async fn save(
        mut self,
        module: &Loans,
        caller: &Caller<'_>,
        meta: &RequestMeta,
        change: &Change,
        event: Event<'_>,
        audited: (Action, serde_json::Value, serde_json::Value),
    ) -> Result<Loan, AppError> {
        let tx = &mut self.tx;
        rewrite(tx, &self.loan, &change.cancel, &change.write).await?;
        consent::refuse_heavier(tx, &self.loan, self.before, module.today()).await?;
        record_event(tx, self.loan.id, event).await?;
        let (action, before, after) = audited;
        audit_change(
            tx,
            &Actor::from_principal(&caller.principal),
            meta,
            action,
            self.loan.id,
            before,
            after,
        )
        .await?;
        let cancelled = self.schedule.open.iter();
        let first = cancelled
            .filter(|row| change.cancel.contains(&row.seq))
            .map(|row| row.month)
            .chain(change.write.iter().map(|row| row.month))
            .min();
        if let Some(from) = first {
            module
                .payroll_months
                .recalculate(tx, self.loan.employee_id, from, &self.schedule.runs)
                .await?;
        }
        let mut after = load(tx, self.loan.id)
            .await?
            .ok_or_else(AppError::internal)?;
        fill_for_reader(module, tx, caller, std::slice::from_mut(&mut after)).await?;
        self.tx.commit().await?;
        Ok(after)
    }
}

fn reason_of(reason: Option<&str>) -> Result<Option<&str>, AppError> {
    let reason = reason.map(str::trim).filter(|r| !r.is_empty());
    if reason.is_some_and(|r| r.chars().count() > MAX_REASON) {
        return Err(invalid("reason", "TOO_LONG"));
    }
    Ok(reason)
}

/// Skips one open month (see the module). Needs `loans.loan.manage` on the employee, never one's own loan. No yearly
/// limit. 409 `installment_seq` NOT_OPEN / IN_PAYROLL / AFTER_EXIT, `month` MONTH_CLOSED / PAYROLL_BUSY,
/// `schedule_version` STALE, `consent` CONSENT_REQUIRED. Audited.
pub async fn skip_month(
    module: &Loans,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &SkipLoanMonthInput,
) -> Result<Loan, AppError> {
    let reason = reason_of(input.reason.as_deref())?;
    let mut held = hold(module, caller, id, input.schedule_version, None).await?;
    let row = held.schedule.row(input.installment_seq)?;
    let actor = caller.principal.membership_id;
    let skip = store_skip(
        &mut held.tx,
        id,
        &NewSkip {
            month: row.month,
            amount: row.amount,
            counted: false,
            source: row.skip,
            change_request_id: None,
            actor: Some(actor),
        },
    )
    .await?;
    let change = held.schedule.skip(row.seq, skip, held.employee.end_date)?;
    let to = change.write.first().map(|row| row.month);
    let event = Event {
        kind: "MONTH_SKIPPED",
        month: Some(row.month),
        to_month: to,
        amount: Some(row.amount),
        reason,
        actor: Some(actor),
        ..Event::default()
    };
    let audited = (
        LOAN_MONTH_SKIPPED,
        json!({ "schedule_version": input.schedule_version, "month": format_month(row.month), "amount": row.amount }),
        json!({ "skip_id": skip, "amount": 0, "added_month": to.map(format_month) }),
    );
    held.save(module, caller, meta, &change, event, audited)
        .await
}

/// Takes the skip `skip` back, also one of a postponement or of a payroll month the company skipped and opened
/// again. As [`skip_month`]; 409 `skip_id` ALREADY_UNDONE / UNDO_LATER_FIRST / UNDO_TOO_LATE, `month` MONTH_CLOSED /
/// MONTH_PASSED / MONTH_HAS_INSTALLMENT. A counted postponement gives its count back.
pub async fn undo_skip(
    module: &Loans,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    skip: Uuid,
    input: &UndoLoanSkipInput,
) -> Result<Loan, AppError> {
    let reason = reason_of(input.reason.as_deref())?;
    let mut held = hold(module, caller, id, input.schedule_version, Some(skip)).await?;
    let stored = active_skip(&mut held.tx, id, skip).await?;
    let (change, added) = held.schedule.undo(&stored, module.today())?;
    let actor = caller.principal.membership_id;
    let tenant = *held.tx.tenant().tenant_id.as_uuid();
    sqlx::query(
        "UPDATE loan_skipped_months SET undone_at = now(), undone_by_membership_id = $3 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(skip)
    .bind(actor)
    .execute(&mut *held.tx)
    .await
    .map_err(query_failed("undo a skipped loan month"))?;
    let event = Event {
        kind: "SKIP_UNDONE",
        month: Some(stored.month),
        to_month: Some(added),
        amount: Some(stored.amount),
        reason,
        actor: Some(actor),
        ..Event::default()
    };
    let audited = (
        LOAN_SKIP_UNDONE,
        json!({ "schedule_version": input.schedule_version, "month": format_month(stored.month), "amount": 0 }),
        json!({
            "skip_id": skip, "amount": stored.amount, "removed_month": format_month(added),
            "count_given_back": stored.counted,
        }),
    );
    held.save(module, caller, meta, &change, event, audited)
        .await
}

/// Another amount for one open month; the last open installment takes the difference. As [`skip_month`]; 400
/// `amount` ZERO_IS_SKIP / NOTHING_CHANGED / ABOVE_BALANCE / OUT_OF_RANGE, 409 `installment_seq` MONTH_SKIPPED /
/// LAST_INSTALLMENT, `amount` LAST_INSTALLMENT_TOO_SMALL.
pub async fn change_amount(
    module: &Loans,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &ChangeLoanMonthAmountInput,
) -> Result<Loan, AppError> {
    let reason = reason_of(input.reason.as_deref())?;
    let held = hold(module, caller, id, input.schedule_version, None).await?;
    let amount = input.amount.halalas();
    let (change, row, last) = held.schedule.amount(input.installment_seq, amount)?;
    let event = Event {
        kind: "AMOUNT_CHANGED",
        month: Some(row.month),
        to_month: Some(last),
        amount: Some(amount),
        amount_before: Some(row.amount),
        reason,
        actor: Some(caller.principal.membership_id),
        ..Event::default()
    };
    let audited = (
        LOAN_AMOUNT_CHANGED,
        json!({ "schedule_version": input.schedule_version, "month": format_month(row.month), "amount": row.amount }),
        json!({
            "amount": amount, "last_month": format_month(last),
            "last_amount": change.write.last().map(|row| row.amount),
        }),
    );
    held.save(module, caller, meta, &change, event, audited)
        .await
}

// --- the stored skips ---------------------------------------------------------------------------

pub(crate) struct NewSkip {
    pub month: NaiveDate,
    pub amount: i64,
    /// Used the yearly postponement limit.
    pub counted: bool,
    /// The skip the installment had been added for.
    pub source: Option<Uuid>,
    pub change_request_id: Option<Uuid>,
    pub actor: Option<Uuid>,
}

pub(crate) async fn store_skip(
    tx: &mut TenantTx,
    loan: Uuid,
    skip: &NewSkip,
) -> Result<Uuid, AppError> {
    sqlx::query_scalar(
        "INSERT INTO loan_skipped_months (tenant_id, loan_id, month, amount, counted, source_skip_id, change_request_id, \
         skipped_by_membership_id) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(loan)
    .bind(skip.month)
    .bind(skip.amount)
    .bind(skip.counted)
    .bind(skip.source)
    .bind(skip.change_request_id)
    .bind(skip.actor)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("store a skipped loan month"))
}

/// 404 for a skip of another loan, 409 ALREADY_UNDONE.
async fn active_skip(tx: &mut TenantTx, loan: Uuid, id: Uuid) -> Result<Skip, AppError> {
    type Row = (NaiveDate, i64, Option<Uuid>, bool, bool, bool);
    let row: Option<Row> = sqlx::query_as(
        "SELECT s.month, s.amount, s.source_skip_id, s.counted, s.undone_at IS NOT NULL, \
                EXISTS (SELECT 1 FROM loan_skipped_months n WHERE n.tenant_id = s.tenant_id AND n.loan_id = s.loan_id \
                        AND n.source_skip_id = s.id AND n.undone_at IS NULL) \
         FROM loan_skipped_months s WHERE s.tenant_id = $1 AND s.loan_id = $2 AND s.id = $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(loan)
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find a skipped loan month"))?;
    let (month, amount, source, counted, undone, skipped_again) =
        row.ok_or_else(AppError::not_found)?;
    if undone {
        return Err(conflict(
            "This skip was already undone.",
            "skip_id",
            "ALREADY_UNDONE",
        ));
    }
    Ok(Skip {
        id,
        month,
        amount,
        source,
        counted,
        skipped_again,
    })
}

/// The counted postponements of the loan made since `from` that were undone: they give their count back (q948-3).
pub(crate) async fn given_back(
    tx: &mut TenantTx,
    loan: Uuid,
    from: NaiveDate,
) -> Result<i64, AppError> {
    sqlx::query_scalar(
        "SELECT count(*) FROM loan_skipped_months WHERE tenant_id = $1 AND loan_id = $2 AND counted \
         AND undone_at IS NOT NULL AND (created_at AT TIME ZONE 'Asia/Riyadh')::date >= $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(loan)
    .bind(from)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("count undone postponements"))
}

/// A late payout moves every open installment `months` on ([`crate::lifecycle::disburse`]): the months the company
/// skipped before it, between those installments (after `first`), move with them.
pub(crate) async fn shift_with_payout(
    tx: &mut TenantTx,
    loan: Uuid,
    first: NaiveDate,
    months: i32,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE loan_skipped_months SET month = (month + make_interval(months => $4))::date \
         WHERE tenant_id = $1 AND loan_id = $2 AND month > $3 AND undone_at IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(loan)
    .bind(first)
    .bind(months)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("move skipped loan months"))?;
    Ok(())
}

/// Fills [`Loan::skipped_months`], the months that read 0, and [`Loan::last_month_change`], both without names
/// ([`fill_people`]) and with `can_undo` false ([`fill_undo`]). A month that has an installment again (a reschedule put
/// one there) shows the installment, never a 0 beside it, and nothing is shown after the last month. The money of an early
/// payment is no installment of the month it stands in (T-0116 qa29-1).
pub(crate) async fn fill_skipped(tx: &mut TenantTx, loans: &mut [Loan]) -> Result<(), AppError> {
    type SkipRow = (
        Uuid,
        Uuid,
        NaiveDate,
        i64,
        bool,
        DateTime<Utc>,
        Option<Uuid>,
    );
    type ChangeRow = (Uuid, String, Option<NaiveDate>, DateTime<Utc>, Option<Uuid>);
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let ids: Vec<Uuid> = loans.iter().map(|loan| loan.id).collect();
    let skips: Vec<SkipRow> = sqlx::query_as(
        "SELECT DISTINCT ON (loan_id, month) loan_id, id, month, amount, counted, created_at, skipped_by_membership_id \
         FROM loan_skipped_months WHERE tenant_id = $1 AND loan_id = ANY($2) AND undone_at IS NULL \
         ORDER BY loan_id, month, created_at DESC, id",
    )
    .bind(tenant)
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list skipped loan months"))?;
    let changes: Vec<ChangeRow> = sqlx::query_as(
        "SELECT DISTINCT ON (loan_id) loan_id, kind, month, at, actor_membership_id FROM loan_events \
         WHERE tenant_id = $1 AND loan_id = ANY($2) AND kind IN ('MONTH_SKIPPED', 'SKIP_UNDONE', 'AMOUNT_CHANGED') \
         ORDER BY loan_id, at DESC, id",
    )
    .bind(tenant)
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list the last month changes of loans"))?;
    for loan in loans {
        let stands: Vec<&LoanInstallment> = loan
            .installments
            .iter()
            .filter(|i| i.status != InstallmentStatus::Cancelled && !i.early_payment)
            .collect();
        let of_loan = skips.iter().filter(|row| row.0 == loan.id);
        let skipped = of_loan
            .map(|(_, id, month, amount, counted, at, by)| LoanSkippedMonth {
                id: *id,
                month: format_month(*month),
                skipped_amount: Money::from_halalas(*amount),
                counted: *counted,
                can_undo: false,
                skipped_at: Timestamp::from_datetime(*at),
                skipped_by: None,
                skipped_by_membership_id: *by,
            })
            .filter(|skip| {
                stands.iter().all(|i| i.due_month != skip.month)
                    && stands.iter().any(|i| i.due_month > skip.month)
            })
            .collect();
        loan.skipped_months = skipped;
        let last = changes.iter().find(|row| row.0 == loan.id);
        loan.last_month_change = match last {
            Some((_, kind, month, at, by)) => Some(LoanMonthChange {
                kind: LoanEventKind::from_db(kind).ok_or_else(AppError::internal)?,
                month: month.map(format_month).ok_or_else(AppError::internal)?,
                at: Timestamp::from_datetime(*at),
                by: None,
                by_membership_id: *by,
            }),
            None => None,
        };
    }
    Ok(())
}

/// What [`load`] leaves open because it depends on who reads: the names, the additions, `can_undo` and the way by hand
/// for a leaver. For every answer that holds loans.
pub(crate) async fn fill_for_reader(
    module: &Loans,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    loans: &mut [Loan],
) -> Result<(), AppError> {
    fill_people(tx, caller, loans).await?;
    crate::additions::fill(tx, caller, loans).await?;
    crate::run_payout::fill_leaver_ways(module, tx, caller, loans).await?;
    fill_undo(module, tx, caller, loans).await
}

/// Fills [`LoanSkippedMonth::can_undo`]: the rules of [`undo_skip`] on what is there now, without a lock. Two queries for
/// each loan that has a skipped month whose added one is open, none for the others.
async fn fill_undo(
    module: &Loans,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    loans: &mut [Loan],
) -> Result<(), AppError> {
    let added = |loan: &Loan, skip: Uuid| {
        let mut rows = loan.installments.iter();
        rows.any(|i| i.status == InstallmentStatus::Scheduled && i.added_by_skip_id == Some(skip))
    };
    let mut open: Vec<&mut Loan> = loans
        .iter_mut()
        .filter(|loan| require_repaying(loan).is_ok())
        .filter(|loan| loan.skipped_months.iter().any(|skip| added(loan, skip.id)))
        .collect();
    if open.is_empty() {
        return Ok(());
    }
    // Not `Caller::grants`: holding it nowhere is an answer here, not a 403.
    let manage = caller
        .access
        .grants(tx, &caller.principal, LOAN_MANAGE)
        .await?;
    if manage.is_empty() {
        return Ok(());
    }
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    open.retain(|loan| own != Some(loan.employee_id));
    let employees: BTreeSet<Uuid> = open.iter().map(|loan| loan.employee_id).collect();
    let employees: Vec<Uuid> = employees.into_iter().collect();
    let today = module.today();
    let mut consents = consent::read(tx, &employees, today).await?;
    let pay_seen = consent::PayView::of(tx, caller)
        .await?
        .sees_each(tx, caller, &employees)
        .await?;
    for loan in open {
        let Some(subject) = people::directory::subject_of_employee(tx, loan.employee_id).await?
        else {
            continue;
        };
        if !manage.covers(&caller.principal, &Target::Subject(subject)) {
            continue;
        }
        let skipped = loan.skipped_months.iter();
        let months = skipped.map(|skip| &skip.month);
        let rows = loan.installments.iter();
        let rows = rows.filter(|i| i.status == InstallmentStatus::Scheduled);
        let holders: BTreeSet<Uuid> = rows.clone().filter_map(|i| i.payroll_run_id).collect();
        let holders: Vec<Uuid> = holders.into_iter().collect();
        let months = months.chain(rows.map(|i| &i.due_month));
        let from = months.filter_map(|month| parse_month(month)).min();
        let from = from.ok_or_else(AppError::internal)?;
        let runs = module
            .payroll_months
            .read_runs(tx, loan.employee_id, from, &holders)
            .await?;
        let schedule = Schedule::of(loan, runs)?;
        let mut can_undo = Vec::new();
        for skip in &loan.skipped_months {
            let stored = Skip {
                id: skip.id,
                month: parse_month(&skip.month).ok_or_else(AppError::internal)?,
                amount: skip.skipped_amount.halalas(),
                counted: skip.counted,
                // These two change what is written or which refusal is given, not whether it is one.
                source: None,
                skipped_again: false,
            };
            let undone = schedule.undo(&stored, today).ok();
            can_undo.push(undone.is_some_and(|(change, _)| {
                let after = schedule.open_after(&change);
                // T-0233c: nothing that turns on the wage for a reader who may not see it.
                !pay_seen.contains(&loan.employee_id) || !consents.with_open(loan, after).1
            }));
        }
        for (skip, can_undo) in loan.skipped_months.iter_mut().zip(can_undo) {
            skip.can_undo = can_undo;
        }
    }
    Ok(())
}

/// The names of who skipped and changed months, for readers with loan rights. In the employee's view of his own loan
/// they stay out (T-0279); so does a user without an employee record.
async fn fill_people(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    loans: &mut [Loan],
) -> Result<(), AppError> {
    let mut wanted = BTreeSet::new();
    for loan in &*loans {
        let skips = loan.skipped_months.iter();
        wanted.extend(skips.filter_map(|skip| skip.skipped_by_membership_id));
        wanted.extend(
            loan.last_month_change
                .iter()
                .filter_map(|c| c.by_membership_id),
        );
    }
    if wanted.is_empty() {
        return Ok(());
    }
    let reader =
        people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    let wanted: Vec<Uuid> = wanted.into_iter().collect();
    let people = people::insights::refs_by_employee_or_membership(tx, &wanted).await?;
    let name = |id: Option<Uuid>| id.and_then(|id| people.get(&id).cloned());
    for loan in loans.iter_mut().filter(|l| reader != Some(l.employee_id)) {
        for skip in &mut loan.skipped_months {
            skip.skipped_by = name(skip.skipped_by_membership_id);
        }
        if let Some(change) = &mut loan.last_month_change {
            change.by = name(change.by_membership_id);
        }
    }
    Ok(())
}
