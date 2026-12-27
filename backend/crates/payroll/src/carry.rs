//! An unpaid salary goes with the next one (card T-0150 slice 3, specs/ux/16-pay-the-month.md §6). HR chooses it for
//! one person or a group, with a reason; the system never does it by itself.
//!
//! - The amount stands BESIDE the net pay of the later month, never inside it: the later run is calculated as if it
//!   did not exist, so insurance, limits, absence and every total stay right.
//! - Until the later run is sent for approval the amount goes with "the next open run of the legal entity", which is
//!   looked up and not stored: that run can be calculated again, deleted or created at any time.
//! - Sending the run ties the amounts to it ([`attach`]); one whose employee has no payslip there is due in its own
//!   month again, and HR is told. From the lock on it is paid with that run, like any other salary
//!   ([`crate::payments`]).
//! - One open row per payslip (migration 0056) is the one place where an amount is: due, paid, or carried.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use access::Caller;
use alerts::NotificationKind;
use alerts::recipients::Holders;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Days, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, Money, Timestamp};
use people::insights::EmployeeRef;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::payments::{
    Amount, PAYMENT_RECORD, PayslipEarlierSalary, REASON, RunPaymentSummary, RunPayments,
    SalaryPaymentAction, SalaryPaymentTarget, SalaryPaymentUndoInput, Step, add_steps, announce,
    check_targets, home_join, key_reused, lock_runs, month_of, names_of, pick, require_tracked,
};
use crate::payslips::PayslipEmployee;
use crate::receipts;
use crate::runs::{PayrollRun, RunStatus, load, lock_later_open};
use crate::{Payroll, RUN_READ, conflict, field_error, invalid, query_failed};

pub const SALARY_CARRIED: Action = Action::new("payroll.payment.carry");
pub const SALARY_CARRY_UNDONE: Action = Action::new("payroll.payment.carry_undo");
/// Sending a run tied unpaid salaries to it, or sent some back.
pub const RUN_TOOK_UNPAID: Action = Action::new("payroll.run.unpaid_salaries");

const CARRIED: &str = "CARRIED";
const CARRY_UNDONE: &str = "CARRY_UNDONE";
const NOT_IN_RUN: &str = "NOT_IN_RUN";

// --- what is sent and shown ---------------------------------------------------------------------

/// These unpaid salaries are paid together with the next one. Paying later means paying late: offer "pay now" first.
/// Refusals name the person as `payslips[n]`, and then nothing is stored: 400 OWN_SALARY, NOT_IN_RUN, DUPLICATE; 409
/// ALREADY_PAID, CARRIED (it already goes with a later salary), NOTHING_TO_PAY, LEAVES_BEFORE (his last day is before
/// the next month: pay it alone), STALE. 400 `payslips` REQUIRED or TOO_MANY.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SalaryCarryInput {
    /// 1–500 people who are not paid yet.
    pub payslips: Vec<SalaryPaymentTarget>,
    /// 10–300 characters (LENGTH). HR only.
    pub reason: String,
    /// As in SalaryPaymentInput.
    pub idempotency_key: Uuid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SalaryCarryStepKind {
    /// HR put it with the next salary.
    Carried,
    /// HR took that back: due in its own month again.
    Undone,
    /// The later run was sent and he had no payslip in it: due in its own month again. Nobody pressed it.
    NotInRun,
}

impl SalaryCarryStepKind {
    fn from_db(value: &str) -> Result<Self, sqlx::Error> {
        match value {
            CARRIED => Ok(SalaryCarryStepKind::Carried),
            CARRY_UNDONE => Ok(SalaryCarryStepKind::Undone),
            NOT_IN_RUN => Ok(SalaryCarryStepKind::NotInRun),
            _ => Err(sqlx::Error::Decode("unknown carry step".into())),
        }
    }
}

/// One step of an unpaid salary to a later one, or back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SalaryCarryStep {
    pub kind: SalaryCarryStepKind,
    pub at: Timestamp,
    /// Null for NOT_IN_RUN, and for a user without an employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub by: Option<EmployeeRef>,
    /// CARRIED, UNDONE: why.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason: Option<String>,
    /// The month of the later salary, `YYYY-MM`; null when it was never tied to one.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub month: Option<String>,
}

/// An unpaid salary of an earlier month, as the later run shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CarriedSalary {
    pub payslip_id: Uuid,
    /// Its own run: `POST /v1/payroll/runs/{run_id}/payments/carry/undo` is sent there.
    pub run_id: Uuid,
    /// Its own month, `YYYY-MM`.
    pub month: String,
    pub employee: PayslipEmployee,
    pub amount: Money,
    /// Sent back as `expected_version`.
    pub version: i32,
    /// False: he has no payslip in this run, so sending it makes this salary due in its own month again. Null while
    /// this run is not calculated.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub in_run: Option<bool>,
    /// The caller may take it back now (an open run, not his own salary).
    pub can_undo: bool,
}

/// The unpaid salaries of earlier months that are paid with a run. They are in none of its totals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunCarriedSalaries {
    pub run_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
    /// People of `items`, without those who are not in the run (`in_run` false).
    pub people: i64,
    /// The sum of their amounts.
    pub amount: Money,
    /// By employee code, then month. For a LOCKED run only those not paid yet: its payments page has them all.
    pub items: Vec<CarriedSalary>,
}

// --- put with the next salary, and back ---------------------------------------------------------

/// Needs `payroll.run.manage`. All of these people or nobody. 404 unknown run; 409 `status` RUN_NOT_LOCKED,
/// NOT_TRACKED, NO_OPEN_RUN (the next runs were all sent for approval or locked: pay it alone now); the others see
/// [`SalaryCarryInput`]. Audited.
pub async fn carry(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    input: &SalaryCarryInput,
) -> Result<RunPayments, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, PAYMENT_RECORD).await?;
    check_targets(&input.payslips)?;
    let reason = checked_reason(&input.reason)?;
    let run = lock_runs(&mut tx, run_id, &input.payslips).await?;
    require_tracked(&run)?;
    // Held until the end: nobody sends one of them for approval meanwhile.
    let open = lock_later_open(&mut tx, run.period_start.as_naive()).await?;
    let chosen: BTreeSet<Uuid> = input.payslips.iter().map(|t| t.payslip_id).collect();
    let key = input.idempotency_key;
    if !is_repeat(&mut tx, key, CARRIED, reason, &chosen).await? {
        let action = SalaryPaymentAction::Carry;
        let amounts = pick(&mut tx, caller, run_id, &input.payslips, action).await?;
        let next = next_start(&mut tx, &run, &open).await?;
        refuse_leavers(&mut tx, &amounts, next).await?;
        close(&mut tx, &amounts, "MOVED").await?;
        let places = place(&mut tx, &amounts).await?;
        let by = caller.principal.membership_id;
        add_steps(&mut tx, &places, step(CARRIED, Some((reason, key, by)))).await?;
        audit_save(&mut tx, caller, meta, SALARY_CARRIED, run_id, &amounts).await?;
    }
    receipts::finish(tx, caller, &run, &chosen).await
}

/// Needs `payroll.run.manage`. The salaries are due in their own month again: all of them or none. `run_id` is the run
/// of these payslips. 409 `payslips[n]` CARRY_FIXED when the later run was sent or locked, STALE when it does not go
/// with a later salary. The other refusals as for [`carry`]. Audited.
pub async fn undo(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    input: &SalaryPaymentUndoInput,
) -> Result<RunPayments, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, PAYMENT_RECORD).await?;
    check_targets(&input.payslips)?;
    let reason = checked_reason(&input.reason)?;
    let run = lock_runs(&mut tx, run_id, &input.payslips).await?;
    require_tracked(&run)?;
    // A later run that is being sent right now is waited for, and then it is no longer open.
    lock_later_open(&mut tx, run.period_start.as_naive()).await?;
    let chosen: BTreeSet<Uuid> = input.payslips.iter().map(|t| t.payslip_id).collect();
    let key = input.idempotency_key;
    if !is_repeat(&mut tx, key, CARRY_UNDONE, reason, &chosen).await? {
        let action = SalaryPaymentAction::UndoCarry;
        let amounts = pick(&mut tx, caller, run_id, &input.payslips, action).await?;
        let places = close(&mut tx, &amounts, CARRY_UNDONE).await?;
        let by = caller.principal.membership_id;
        add_steps(
            &mut tx,
            &places,
            step(CARRY_UNDONE, Some((reason, key, by))),
        )
        .await?;
        audit_save(&mut tx, caller, meta, SALARY_CARRY_UNDONE, run_id, &amounts).await?;
    }
    receipts::finish(tx, caller, &run, &chosen).await
}

fn checked_reason(reason: &str) -> Result<&str, AppError> {
    let reason = reason.trim();
    if REASON.contains(&reason.chars().count()) {
        Ok(reason)
    } else {
        Err(invalid("reason", "LENGTH"))
    }
}

/// `by_person`: why, the key of the save, who.
fn step<'a>(kind: &'a str, by_person: Option<(&'a str, Uuid, Uuid)>) -> Step<'a> {
    Step {
        kind,
        reason: by_person.map(|(reason, _, _)| reason),
        key: by_person.map(|(_, key, _)| key),
        by: by_person.map(|(_, _, by)| by),
        received_on: None,
        note: None,
    }
}

/// True when this very save is stored already; 409 KEY_REUSED when its key was used for another one.
async fn is_repeat(
    tx: &mut TenantTx,
    key: Uuid,
    kind: &str,
    reason: &str,
    payslips: &BTreeSet<Uuid>,
) -> Result<bool, AppError> {
    let rows: Vec<(Uuid, bool)> = sqlx::query_as(
        "SELECT p.id, e.kind = $3 AND e.reason IS NOT DISTINCT FROM $4 FROM payroll_payment_events e \
         JOIN payroll_payslips p ON p.tenant_id = e.tenant_id AND p.run_id = e.run_id AND p.employee_id = e.employee_id \
         WHERE e.tenant_id = $1 AND e.idempotency_key = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(key)
    .bind(kind)
    .bind(reason)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find the carry of a key"))?;
    if rows.is_empty() {
        return Ok(false);
    }
    let stored: BTreeSet<Uuid> = rows.iter().map(|(payslip, _)| *payslip).collect();
    if rows.iter().all(|(_, same)| *same) && stored == *payslips {
        Ok(true)
    } else {
        Err(key_reused())
    }
}

/// The first day of the month these salaries go with: the earliest of `open` of this legal entity, else the month after
/// `run`, when no run follows it yet.
async fn next_start(
    tx: &mut TenantTx,
    run: &PayrollRun,
    open: &[PayrollRun],
) -> Result<NaiveDate, AppError> {
    let next = open
        .iter()
        .filter(|later| later.legal_entity_id == run.legal_entity_id)
        .map(|later| later.period_start.as_naive())
        .min();
    if let Some(next) = next {
        return Ok(next);
    }
    let follows: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_runs WHERE tenant_id = $1 AND legal_entity_id = $2 AND period_start > $3)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run.legal_entity_id)
    .bind(run.period_start.as_naive())
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("look for a later run"))?;
    if follows {
        return Err(conflict(
            "The next payroll run was sent for approval or locked. Pay this amount on its own now.",
            "status",
            "NO_OPEN_RUN",
        ));
    }
    run.period_end
        .as_naive()
        .checked_add_days(Days::new(1))
        .ok_or_else(AppError::internal)
}

/// Who leaves before the next month has no next salary.
async fn refuse_leavers(
    tx: &mut TenantTx,
    amounts: &[Amount],
    next: NaiveDate,
) -> Result<(), AppError> {
    let employees: Vec<Uuid> = amounts.iter().map(|a| a.employee_id).collect();
    let gone: HashSet<Uuid> = people::directory::employee_facts_of(tx, &employees)
        .await?
        .into_iter()
        .filter(|facts| facts.end_date.is_some_and(|last| last < next))
        .map(|facts| facts.id)
        .collect();
    // In the order of the targets: all of them were picked.
    let refused: Vec<_> = amounts
        .iter()
        .enumerate()
        .filter(|(_, amount)| gone.contains(&amount.employee_id))
        .map(|(index, _)| field_error(format!("payslips[{index}]"), "LEAVES_BEFORE"))
        .collect();
    if refused.is_empty() {
        return Ok(());
    }
    let mut error = conflict(
        "Nothing was saved: some of these employees leave before the next month. Pay them on their own.",
        "payslips",
        "LEAVES_BEFORE",
    );
    error.details = refused;
    Err(error)
}

/// New carried places of `amounts`. With which run they go is found out when it is sent.
async fn place(tx: &mut TenantTx, amounts: &[Amount]) -> Result<Vec<Uuid>, AppError> {
    let payslips: Vec<Uuid> = amounts.iter().map(|a| a.payslip_id).collect();
    place_payslips(tx, &payslips).await
}

/// T-0244: the held salaries of `payslips` go with the next one, because their hold was released by `by` for
/// `reason`. Each is a payslip of a locked, tracked run with a net pay above zero and no open place; the caller holds
/// the rows of those runs and of the later open ones, as [`carry`] does. Answers the new places.
pub(crate) async fn carry_released(
    tx: &mut TenantTx,
    payslips: &[Uuid],
    reason: &str,
    by: Uuid,
) -> Result<Vec<Uuid>, AppError> {
    if payslips.is_empty() {
        return Ok(Vec::new());
    }
    let places = place_payslips(tx, payslips).await?;
    // A key of its own: a later carry of HR never matches it.
    let key = Uuid::now_v7();
    add_steps(tx, &places, step(CARRIED, Some((reason, key, by)))).await?;
    Ok(places)
}

async fn place_payslips(tx: &mut TenantTx, payslips: &[Uuid]) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "INSERT INTO payroll_salary_places (tenant_id, run_id, employee_id, amount, state) \
         SELECT tenant_id, run_id, employee_id, net_amount, 'CARRIED' \
         FROM payroll_payslips WHERE tenant_id = $1 AND id = ANY($2) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(payslips)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("carry salaries"))
}

/// Closes the carried places among `amounts`; the others have none. Answers the closed ones.
pub(crate) async fn close(
    tx: &mut TenantTx,
    amounts: &[Amount],
    closed_as: &str,
) -> Result<Vec<Uuid>, AppError> {
    let places: Vec<Uuid> = amounts
        .iter()
        .filter(|amount| amount.waits)
        .filter_map(|amount| amount.place_id)
        .collect();
    if !places.is_empty() {
        close_places(tx, &places, closed_as).await?;
    }
    Ok(places)
}

async fn close_places(tx: &mut TenantTx, places: &[Uuid], closed_as: &str) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE payroll_salary_places SET closed_at = clock_timestamp(), closed_as = $3 \
         WHERE tenant_id = $1 AND id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(places)
    .bind(closed_as)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("close carried salaries"))?;
    Ok(())
}

/// After payments were undone: those that were paid with a later run go with that run again.
pub(crate) async fn reopen(tx: &mut TenantTx, undone: &[Uuid]) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO payroll_salary_places (tenant_id, run_id, employee_id, amount, state, home_run_id) \
         SELECT tenant_id, run_id, employee_id, amount, 'CARRIED', home_run_id FROM payroll_salary_places \
         WHERE tenant_id = $1 AND id = ANY($2) AND home_run_id IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(undone)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("carry salaries again"))?;
    Ok(())
}

/// Ids and the sum only, as for a payment.
async fn audit_save(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    action: Action,
    run_id: Uuid,
    amounts: &[Amount],
) -> Result<(), AppError> {
    let employees: Vec<Uuid> = amounts.iter().map(|a| a.employee_id).collect();
    let total: i64 = amounts.iter().map(Amount::net).sum();
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: "payroll_run",
            entity_id: Some(run_id),
            before: None,
            after: Some(json!({
                "people": employees.len(), "total_amount": total, "employee_ids": employees,
            })),
        },
    )
    .await?;
    Ok(())
}

// --- the later run ------------------------------------------------------------------------------

/// One carried amount that goes with a run.
struct Going {
    place_id: Uuid,
    payslip_id: Uuid,
    run_id: Uuid,
    month: String,
    employee_id: Uuid,
    amount: i64,
    version: i32,
    /// He has a payslip in the later run.
    in_run: bool,
}

/// The carried amounts that go with `run`, by employee code and month: those tied to it, and while it is open also those
/// for which it is the next open run.
async fn going_with(tx: &mut TenantTx, run: &PayrollRun) -> Result<Vec<Going>, AppError> {
    type Row = (Uuid, Uuid, Uuid, NaiveDate, Uuid, i64, i32, bool);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT s.id, p.id, s.run_id, o.period_start, s.employee_id, s.amount, \
                COALESCE((SELECT max(e.seq) FROM payroll_payment_events e WHERE e.tenant_id = s.tenant_id \
                            AND e.run_id = s.run_id AND e.employee_id = s.employee_id), 0), \
                EXISTS (SELECT 1 FROM payroll_payslips n WHERE n.tenant_id = s.tenant_id AND n.run_id = $2 \
                          AND n.employee_id = s.employee_id) \
         FROM payroll_salary_places s \
         JOIN payroll_runs o ON o.tenant_id = s.tenant_id AND o.id = s.run_id \
         JOIN payroll_payslips p ON p.tenant_id = s.tenant_id AND p.run_id = s.run_id AND p.employee_id = s.employee_id \
         WHERE s.tenant_id = $1 AND s.closed_at IS NULL AND s.state = 'CARRIED' \
           AND (s.home_run_id = $2 OR ($5 AND s.home_run_id IS NULL AND o.legal_entity_id = $3 AND o.period_start < $4 \
             AND NOT EXISTS (SELECT 1 FROM payroll_runs m WHERE m.tenant_id = o.tenant_id \
               AND m.legal_entity_id = o.legal_entity_id AND m.period_start > o.period_start AND m.period_start < $4 \
               AND m.status IN ('DRAFT', 'CALCULATED')))) \
         ORDER BY p.employee_code, o.period_start, s.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run.id)
    .bind(run.legal_entity_id)
    .bind(run.period_start.as_naive())
    .bind(run.status.is_open())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the carried salaries of a run"))?;
    Ok(rows
        .into_iter()
        .map(
            |(place_id, payslip_id, run_id, start, employee_id, amount, version, in_run)| Going {
                place_id,
                payslip_id,
                run_id,
                month: month_of(start),
                employee_id,
                amount,
                version,
                in_run,
            },
        )
        .collect())
}

/// People and the sum of those who are in the run.
fn sum_in_run(going: &[Going]) -> (i64, i64) {
    let there = || going.iter().filter(|one| one.in_run);
    let people: HashSet<Uuid> = there().map(|one| one.employee_id).collect();
    let count = i64::try_from(people.len()).unwrap_or(i64::MAX);
    (count, there().map(|one| one.amount).sum())
}

/// Needs `payroll.run.read`. What is paid with this run beside its own salaries, in any status of the run. 404 unknown
/// run.
pub async fn of_run(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
) -> Result<RunCarriedSalaries, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_READ).await?;
    let run = load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let principal = &caller.principal;
    let own = people::directory::employee_of_membership(&mut tx, principal.membership_id).await?;
    let grants = caller
        .access
        .grants(&mut tx, principal, PAYMENT_RECORD)
        .await?;
    let may_change = run.status.is_open() && grants.covers(principal, &access::Target::Tenant);
    let mut going = going_with(&mut tx, &run).await?;
    let calculated = run.status != RunStatus::Draft;
    if !calculated {
        // Nobody is in a run that was not calculated; who will be is not known yet.
        going.iter_mut().for_each(|one| one.in_run = true);
    }
    let (people, amount) = sum_in_run(&going);
    let employees: Vec<Uuid> = going.iter().map(|one| one.employee_id).collect();
    let facts: HashMap<Uuid, PayslipEmployee> = people::payroll::row_facts(&mut tx, &employees)
        .await?
        .into_iter()
        .map(|facts| (facts.employee_id, PayslipEmployee::from(facts)))
        .collect();
    tx.commit().await?;
    let items = going
        .into_iter()
        .map(|one| {
            Some(CarriedSalary {
                payslip_id: one.payslip_id,
                run_id: one.run_id,
                month: one.month,
                employee: facts.get(&one.employee_id)?.clone(),
                amount: Money::from_halalas(one.amount),
                version: one.version,
                in_run: calculated.then_some(one.in_run),
                can_undo: may_change && own != Some(one.employee_id),
            })
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(AppError::internal)?;
    Ok(RunCarriedSalaries {
        run_id,
        month: run.month,
        people,
        amount: Money::from_halalas(amount),
        items,
    })
}

/// People and amount that the approver reads beside the totals of the run.
pub(crate) struct Attached {
    pub(crate) people: i64,
    pub(crate) amount: i64,
}

/// Sending `run` for approval: the carried salaries that go with it are tied to it. One whose employee has no payslip
/// in it is due in its own month again, and everybody who can record payments is told. In the transaction of the
/// sending, under the row lock of `run`, while it is still CALCULATED. None = nothing goes with it.
pub(crate) async fn attach(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run: &PayrollRun,
) -> Result<Option<Attached>, AppError> {
    let going = going_with(tx, run).await?;
    if going.is_empty() {
        return Ok(None);
    }
    let places: Vec<Uuid> = going.iter().map(|one| one.place_id).collect();
    // A place closed since it was read (taken back, paid) is left as it is (d0063-3).
    sqlx::query(
        "UPDATE payroll_salary_places SET home_run_id = $3 \
         WHERE tenant_id = $1 AND id = ANY($2) AND home_run_id IS NULL AND closed_at IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&places)
    .bind(run.id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("tie carried salaries to a run"))?;
    let back: Vec<&Going> = going.iter().filter(|one| !one.in_run).collect();
    send_back(tx, &back).await?;
    let (people, amount) = sum_in_run(&going);
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: RUN_TOOK_UNPAID,
            entity_type: "payroll_run",
            entity_id: Some(run.id),
            before: None,
            after: Some(json!({
                "people": people, "total_amount": amount,
                "not_in_run": back.iter().map(|one| one.employee_id).collect::<Vec<_>>(),
            })),
        },
    )
    .await?;
    Ok((people > 0).then_some(Attached { people, amount }))
}

/// These salaries are due in their own month again: the employee is not in the run they were to go with.
async fn send_back(tx: &mut TenantTx, back: &[&Going]) -> Result<(), AppError> {
    if back.is_empty() {
        return Ok(());
    }
    let mut months: BTreeMap<Uuid, Vec<Uuid>> = BTreeMap::new();
    for one in back {
        months.entry(one.run_id).or_default().push(one.employee_id);
    }
    let mut before = Vec::with_capacity(months.len());
    for run_id in months.keys() {
        before.push(load(tx, *run_id).await?.ok_or_else(AppError::internal)?);
    }
    let places: Vec<Uuid> = back.iter().map(|one| one.place_id).collect();
    close_places(tx, &places, NOT_IN_RUN).await?;
    add_steps(tx, &places, step(NOT_IN_RUN, None)).await?;
    for (run, people) in before.iter().zip(months.values()) {
        let now: RunPaymentSummary = load(tx, run.id)
            .await?
            .and_then(|run| run.payment)
            .ok_or_else(AppError::internal)?;
        announce(tx, run, &now, people).await?;
    }
    let hr = Holders::of(tx, PAYMENT_RECORD).await?.company_wide();
    for one in back {
        let notice = receipts::notice(
            NotificationKind::SalaryCarryFailed,
            (one.run_id, &one.month),
            (one.payslip_id, one.employee_id),
        )
        .once_per(one.place_id.simple().to_string());
        alerts::notify(tx, &notice, &hr).await?;
    }
    Ok(())
}

// --- payslips and history -----------------------------------------------------------------------

/// What was handed over with the salaries of `runs` (locked ones), by run and employee, oldest month first: as it was
/// when the run was locked. A salary that was moved on or paid since still stands on the paper.
pub(crate) async fn paid_with(
    tx: &mut TenantTx,
    runs: &[Uuid],
    employees: &[Uuid],
) -> Result<HashMap<(Uuid, Uuid), Vec<PayslipEarlierSalary>>, AppError> {
    let rows: Vec<(Uuid, Uuid, Uuid, NaiveDate, i64)> = sqlx::query_as(
        "SELECT DISTINCT s.home_run_id, s.employee_id, s.run_id, o.period_start, s.amount FROM payroll_salary_places s \
         JOIN payroll_runs h ON h.tenant_id = s.tenant_id AND h.id = s.home_run_id AND h.status = 'LOCKED' \
         JOIN payroll_runs o ON o.tenant_id = s.tenant_id AND o.id = s.run_id \
         WHERE s.tenant_id = $1 AND s.home_run_id = ANY($2) AND s.employee_id = ANY($3) \
           AND (s.closed_as IS NULL OR s.closed_as NOT IN ('CARRY_UNDONE', 'NOT_IN_RUN')) \
         ORDER BY o.period_start, s.run_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(runs)
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the salaries paid with a run"))?;
    let mut found: HashMap<(Uuid, Uuid), Vec<PayslipEarlierSalary>> = HashMap::new();
    for (home, employee, run_id, start, amount) in rows {
        found
            .entry((home, employee))
            .or_default()
            .push(PayslipEarlierSalary {
                run_id,
                month: month_of(start),
                amount: Money::from_halalas(amount),
            });
    }
    Ok(found)
}

/// The carry steps of one payslip, newest first.
pub(crate) async fn steps_of(
    tx: &mut TenantTx,
    run_id: Uuid,
    employee_id: Uuid,
) -> Result<Vec<SalaryCarryStep>, AppError> {
    type Row = (
        String,
        DateTime<Utc>,
        Option<Uuid>,
        Option<String>,
        Option<NaiveDate>,
    );
    let rows: Vec<Row> = sqlx::query_as(concat!(
        "SELECT e.kind, e.at, e.by_membership_id, e.reason, \
                CASE WHEN s.closed_at IS NULL OR s.home_run_id IS NOT NULL THEN h.period_start END \
         FROM payroll_payment_events e \
         JOIN payroll_runs r ON r.tenant_id = e.tenant_id AND r.id = e.run_id \
         JOIN payroll_salary_places s ON s.tenant_id = e.tenant_id AND s.id = e.place_id",
        home_join!(),
        "WHERE e.tenant_id = $1 AND e.run_id = $2 AND e.employee_id = $3 \
           AND e.kind IN ('CARRIED', 'CARRY_UNDONE', 'NOT_IN_RUN') ORDER BY e.seq DESC"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the carry steps of a payslip"))?;
    let people: BTreeSet<Uuid> = rows.iter().filter_map(|row| row.2).collect();
    let names = names_of(tx, people).await?;
    rows.into_iter()
        .map(|(kind, at, by, reason, start)| {
            Ok(SalaryCarryStep {
                kind: SalaryCarryStepKind::from_db(&kind)?,
                at: Timestamp::from_datetime(at),
                by: by.and_then(|by| names.get(&by).cloned()),
                reason,
                month: start.map(month_of),
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(query_failed("decode the carry steps of a payslip"))
}
