//! A loan paid out with the employee's payroll run (T-0279 S5, migration 0132).
//!
//! **The way.** A request starts with the default way of its type or the one its sender states ([`start_of`]). Whoever pays out or manages loans changes it to
//! another way the type allows until the loan is paid ([`set_way`]). Loans from before 0132 are paid by hand.
//!
//! **Once.** `loans.payout_run_id` is the one run whose payslip carries the loan. Every calculation of a run reads the loans it
//! may carry ([`for_run`]) and says at its end which it really carries ([`hold`]): what it no longer carries is free for the
//! next run. So a new calculation, a reopened or returned run, a person who left the run or its group never pay a loan twice or
//! lose it. A run that is deleted or whose month is skipped gives its loans back ([`release`]). The database refuses any
//! change of it once the run was sent, approved or locked.
//!
//! **Paid** is a loan only when the payment of that payslip is recorded ([`paid`]): then it runs, from the month after the run
//! on. The payment taken back ([`unpaid`]) makes it wait again, still on the same payslip, so that payslip pays it.
//!
//! Who leaves gets none: a run leaves the loan out, and once the company knows that he leaves (an exit case confirmed, a
//! settlement sent) his loans come off an open run and are to be paid by hand ([`leaves`]), where HR pays or cancels them.
//! A run that was sent or locked, or whose bank file was exported, keeps the one it carries: the money may be on its way.

use std::collections::{BTreeSet, HashMap, HashSet};

use access::{AccessDenied, Caller};
use alerts::{NotificationKind, NotificationParams};
use audit::{Action, Actor, RequestMeta};
use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, CivilDate};
use people::directory::EmployeeFacts;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::consent;
use crate::lifecycle::{
    Event, LOAN_DISBURSED, answer, audit_change, lock_with_schedule, record_event, shift_open,
};
use crate::loans::{
    InstallmentStatus, Loan, LoanInput, LoanKind, LoanStage, PayoutMethod, parse_month,
};
use crate::paper::holds_on;
use crate::schedule::{add_months, month_start, months_between};
use crate::types::LoanPayoutWay;
use crate::{
    LOAN_DISBURSE, LOAN_DISBURSED_EVENT, LOAN_MANAGE, Loans, PayRun, PayrollMonths, conflict,
    invalid, notices, query_failed, require_on_employee,
};

pub const LOAN_PAYOUT_WAY_CHANGED: Action = Action::new("loans.loan.change_payout_way");
pub const LOAN_PAYOUT_UNDONE: Action = Action::new("loans.loan.undo_payout");

/// The payslip line of a loan paid out with the run: an addition that is no wage.
pub const LINE_CODE: &str = "LOAN_PAYOUT";
/// 409 `status`: the loan is paid with the payroll run, never by hand.
pub const PAID_IN_RUN: &str = "PAID_IN_RUN";
/// 409 `status`: the run that carries the loan was reopened after its bank file was exported.
pub const BANK_FILE_EXPORTED: &str = "BANK_FILE_EXPORTED";

// --- the way ------------------------------------------------------------------------------------

/// How the loan is paid out.
#[derive(Debug, Clone, Copy, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct LoanPayoutWayInput {
    /// One of the loan's `payout_ways`.
    pub payout_way: LoanPayoutWay,
    /// Only with OUTSIDE: the day it is to be paid by hand, at most two years before or after today, so it may be past (T-0279 S3).
    /// Left out: stays as it is; null: none.
    #[serde(default, deserialize_with = "present")]
    #[cfg_attr(feature = "openapi", schema(value_type = Option<CivilDate>))]
    pub payout_due_on: Option<Option<CivilDate>>,
}

/// Tells a value that was sent, null too, from one that was left out.
fn present<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::deserialize(deserializer).map(Some)
}

/// A due date: with the payout by hand only, at most two years from today. 400 `payout_due_on` NOT_ALLOWED / OUT_OF_RANGE.
fn check_due(way: LoanPayoutWay, day: CivilDate, today: NaiveDate) -> Result<(), AppError> {
    if way == LoanPayoutWay::InRun {
        return Err(invalid("payout_due_on", "NOT_ALLOWED"));
    }
    let (today, day) = (month_start(today), day.as_naive());
    if months_between(day, today) > 24 || months_between(today, day) > 24 {
        return Err(invalid("payout_due_on", "OUT_OF_RANGE"));
    }
    Ok(())
}

/// The due date after the change: none with the run.
fn due_after(
    loan: &Loan,
    input: LoanPayoutWayInput,
    today: NaiveDate,
) -> Result<Option<CivilDate>, AppError> {
    if let Some(stated) = input.payout_due_on.flatten() {
        check_due(input.payout_way, stated, today)?;
        return Ok(Some(stated));
    }
    // Left out: as it is. Null: none.
    let kept = loan.payout_due_on.filter(|_| input.payout_due_on.is_none());
    Ok(kept.filter(|_| input.payout_way == LoanPayoutWay::Outside))
}

/// What the sender of a request may say about the payout (T-0279 S3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanPayoutChoice {
    /// What `payout_way` takes: the ways of the type, and OUTSIDE for an employee who is known to leave.
    pub payout_ways: Vec<LoanPayoutWay>,
    /// The way when the request states none.
    pub default_payout: LoanPayoutWay,
}

/// How a request starts: what it states, or what its type says.
pub(crate) struct Start {
    pub way: LoanPayoutWay,
    pub due_on: Option<CivilDate>,
    /// `None` for who may not say it: the employee for himself, and who may neither pay out nor manage the loans of the employee.
    pub choice: Option<LoanPayoutChoice>,
}

/// The way and the due date of a request for `employee`, by the rules of [`set_way`]: what it states only from who may change it
/// later. 400 `payout_way` / `payout_due_on` OWN_LOAN for one's own request, `payout_way` NOT_ALLOWED, `payout_due_on` NOT_ALLOWED /
/// OUT_OF_RANGE; 403 without the right.
pub(crate) async fn start_of(
    module: &Loans,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    employee: &EmployeeFacts,
    loan_type: Uuid,
    input: &LoanInput,
) -> Result<Start, AppError> {
    let (in_run, outside, default): (bool, bool, String) = sqlx::query_as(
        "SELECT COALESCE(e.pays_in_run, t.pays_in_run), COALESCE(e.pays_outside, t.pays_outside), \
           COALESCE(e.default_payout, t.default_payout) \
         FROM loan_types t LEFT JOIN loan_type_entities e \
           ON e.tenant_id = t.tenant_id AND e.loan_type_id = t.id AND e.legal_entity_id = $3 \
         WHERE t.tenant_id = $1 AND t.id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(loan_type)
    .bind(employee.legal_entity_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read the payout way of a type"))?;
    let default = LoanPayoutWay::from_db(&default).ok_or_else(AppError::internal)?;
    let me = caller.principal.membership_id;
    let own = people::directory::employee_of_membership(tx, me).await? == Some(employee.id);
    let may = !own
        && (holds_on(tx, caller, LOAN_DISBURSE, employee.id).await?
            || holds_on(tx, caller, LOAN_MANAGE, employee.id).await?);
    if !may {
        let stated = [
            ("payout_way", input.payout_way.is_some()),
            ("payout_due_on", input.payout_due_on.is_some()),
        ];
        return match stated.iter().find(|(_, stated)| *stated) {
            Some((field, _)) if own => Err(invalid(field, crate::OWN_LOAN)),
            Some(_) => Err(AccessDenied.into()),
            None => Ok(Start {
                way: default,
                due_on: None,
                choice: None,
            }),
        };
    }
    let mut ways = Vec::new();
    if in_run {
        ways.push(LoanPayoutWay::InRun);
    }
    if outside
        || leaving(module, tx, &[employee.id])
            .await?
            .contains(&employee.id)
    {
        ways.push(LoanPayoutWay::Outside);
    }
    let way = input.payout_way.unwrap_or(default);
    if input.payout_way.is_some() && !ways.contains(&way) {
        return Err(invalid("payout_way", "NOT_ALLOWED"));
    }
    if let Some(day) = input.payout_due_on {
        check_due(way, day, module.today())?;
    }
    Ok(Start {
        way,
        due_on: input.payout_due_on,
        choice: Some(LoanPayoutChoice {
            payout_ways: ways,
            default_payout: default,
        }),
    })
}

/// Changes how a loan that is not paid out yet reaches the employee. Needs `loans.loan.disburse` or `loans.loan.manage` on the
/// employee; never one's own loan. 400 `payout_way` NOT_ALLOWED (the type does not allow it; by hand is always allowed for who is known to leave); 409 `status` NOT_AWAITING_PAYOUT
/// (paid, closed or needs no payment), IN_PAYROLL (a run that was sent, approved or locked carries the loan),
/// BANK_FILE_EXPORTED (it was reopened after its bank file was exported), `month`
/// PAYROLL_BUSY. A run that is only calculated lets the loan go and asks for a new calculation. The way of today again with the same due date changes
/// nothing. Audited.
pub async fn set_way(
    module: &Loans,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: LoanPayoutWayInput,
) -> Result<Loan, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let pays = caller
        .access
        .grants(&mut tx, &caller.principal, LOAN_DISBURSE)
        .await?;
    let right = if pays.is_empty() {
        LOAN_MANAGE
    } else {
        LOAN_DISBURSE
    };
    caller.grants(&mut tx, right).await?;
    let loan = lock_with_schedule(&mut tx, id).await?;
    let allowed = require_on_employee(&mut tx, caller, right, loan.employee_id).await;
    if allowed.is_err() && right == LOAN_DISBURSE {
        // He pays out elsewhere and may manage the loans here.
        require_on_employee(&mut tx, caller, LOAN_MANAGE, loan.employee_id).await?;
    } else {
        allowed?;
    }
    crate::forbid_own_loan(&mut tx, caller, loan.employee_id).await?;
    if !matches!(
        loan.stage,
        LoanStage::AwaitingApproval | LoanStage::AwaitingPayout
    ) {
        return Err(conflict(
            "Only the way of a loan that is not paid out yet can change.",
            "status",
            "NOT_AWAITING_PAYOUT",
        ));
    }
    let way = input.payout_way;
    let due = due_after(&loan, input, module.today())?;
    if way == loan.payout_way && due == loan.payout_due_on {
        return answer(module, &mut tx, caller, id).await;
    }
    // No run pays a leaver, so by hand is open to him whatever the type allows (q1004-11).
    if way != loan.payout_way
        && !loan.payout_ways.contains(&way)
        && !(way == LoanPayoutWay::Outside
            && leaving(module, &mut tx, &[loan.employee_id])
                .await?
                .contains(&loan.employee_id))
    {
        return Err(invalid("payout_way", "NOT_ALLOWED"));
    }
    let left = let_go(&mut tx, module.payroll_months.as_ref(), &loan).await?;
    sqlx::query(
        "UPDATE loans SET payout_way = $3, payout_due_on = $4 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(way.db_value())
    .bind(due.map(|day| day.as_naive()))
    .execute(&mut *tx)
    .await
    .map_err(query_failed("change the payout way"))?;
    let actor = Some(caller.principal.membership_id);
    if way != loan.payout_way {
        record_event(&mut tx, id, way_event(way, actor)).await?;
    }
    if due != loan.payout_due_on {
        let day = |due: Option<CivilDate>| due.map(|day| day.as_naive());
        let event = Event {
            kind: "PAYOUT_DUE_CHANGED",
            due: (day(loan.payout_due_on), day(due)),
            actor,
            ..Event::default()
        };
        record_event(&mut tx, id, event).await?;
    }
    audit_change(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        LOAN_PAYOUT_WAY_CHANGED,
        id,
        json!({ "payout_way": loan.payout_way, "payroll_run_id": left, "payout_due_on": loan.payout_due_on }),
        json!({ "payout_way": way, "payout_due_on": due }),
    )
    .await?;
    let after = answer(module, &mut tx, caller, id).await?;
    tx.commit().await?;
    Ok(after)
}

/// Those of `employees` who are known to leave; nobody without the port.
async fn leaving(
    module: &Loans,
    tx: &mut TenantTx,
    employees: &[Uuid],
) -> Result<HashSet<Uuid>, AppError> {
    match &module.leavers {
        Some(leavers) if !employees.is_empty() => leavers.among(tx, employees).await,
        _ => Ok(HashSet::new()),
    }
}

/// Adds "by hand" to the ways of an unpaid loan of a leaver, as [`set_way`] takes it. Only for who may change the way
/// somewhere and never on his own loan: nobody else learns from it that a colleague, or he himself, leaves.
pub(crate) async fn fill_leaver_ways(
    module: &Loans,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    loans: &mut [Loan],
) -> Result<(), AppError> {
    let mut open: Vec<&mut Loan> = loans
        .iter_mut()
        .filter(|loan| {
            matches!(
                loan.stage,
                LoanStage::AwaitingApproval | LoanStage::AwaitingPayout
            ) && !loan.payout_ways.contains(&LoanPayoutWay::Outside)
        })
        .collect();
    if open.is_empty() {
        return Ok(());
    }
    let mut may_change = false;
    for right in [LOAN_DISBURSE, LOAN_MANAGE] {
        let held = caller.access.grants(tx, &caller.principal, right).await?;
        may_change |= !held.is_empty();
    }
    if !may_change {
        return Ok(());
    }
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    open.retain(|loan| own != Some(loan.employee_id));
    let employees: BTreeSet<Uuid> = open.iter().map(|loan| loan.employee_id).collect();
    let employees: Vec<Uuid> = employees.into_iter().collect();
    let leaving = leaving(module, tx, &employees).await?;
    for loan in open {
        if leaving.contains(&loan.employee_id) {
            loan.payout_ways.push(LoanPayoutWay::Outside);
        }
    }
    Ok(())
}

fn way_event(way: LoanPayoutWay, actor: Option<Uuid>) -> Event<'static> {
    Event {
        kind: match way {
            LoanPayoutWay::InRun => "PAYOUT_SET_IN_RUN",
            LoanPayoutWay::Outside => "PAYOUT_SET_OUTSIDE",
        },
        actor,
        ..Event::default()
    }
}

/// Takes the locked, unpaid `loan` off the run that carries it, which asks for a new calculation. 409 `status` IN_PAYROLL when
/// that run was sent, approved or locked, BANK_FILE_EXPORTED when it was reopened after its bank file was exported. Returns
/// the run.
pub(crate) async fn let_go(
    tx: &mut TenantTx,
    months: &dyn PayrollMonths,
    loan: &Loan,
) -> Result<Option<Uuid>, AppError> {
    off_its_run(tx, months, loan).await?.map_err(|code| {
        let message = if code == BANK_FILE_EXPORTED {
            "The bank file of the payroll run that pays this loan out was exported, so the bank may have paid it."
        } else {
            "A payroll run that was sent for approval pays this loan out."
        };
        conflict(message, "status", code)
    })
}

/// The run `loan` was taken off, or the code why it stays on it.
async fn off_its_run(
    tx: &mut TenantTx,
    months: &dyn PayrollMonths,
    loan: &Loan,
) -> Result<Result<Option<Uuid>, &'static str>, AppError> {
    let Some(run_id) = loan.payout_run_id else {
        return Ok(Ok(None));
    };
    // No run stands so late: only the one that carries the loan is held.
    let never = NaiveDate::from_ymd_opt(9999, 12, 1).ok_or_else(AppError::internal)?;
    let runs = months
        .hold_runs(tx, loan.employee_id, never, &[run_id])
        .await?;
    let run = runs.iter().find(|run| run.id == run_id);
    let Some(run) = run.filter(|run| run.open) else {
        return Ok(Err(crate::month_plan::IN_PAYROLL));
    };
    if run.bank_file {
        return Ok(Err(BANK_FILE_EXPORTED));
    }
    sqlx::query("UPDATE loans SET payout_run_id = NULL WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(loan.id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("take a loan off its run"))?;
    months
        .recalculate(tx, loan.employee_id, run.month, std::slice::from_ref(run))
        .await?;
    Ok(Ok(Some(run_id)))
}

// --- the run ------------------------------------------------------------------------------------

/// A loan that waits to be paid out with the run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Payout {
    pub loan_id: Uuid,
    pub kind: LoanKind,
    /// Halalas: the whole loan.
    pub amount: i64,
    /// The type, by the names it has now.
    pub name_ar: String,
    pub name_en: String,
    /// His loans would take more than the limit without his consent, or he said no: it waits.
    pub needs_consent: bool,
    /// The run carries it already, from its last calculation.
    pub carried: bool,
}

/// The run that asks for its loans.
#[derive(Debug, Clone, Copy)]
pub struct PayingRun {
    pub id: Uuid,
    /// The first day of its month.
    pub month: NaiveDate,
    /// It was sent for approval: only the loans it carries already, so that a loan approved since never changes it.
    pub sent: bool,
    /// Only read: a trial run carries nothing.
    pub trial: bool,
}

macro_rules! waiting {
    () => {
        "SELECT l.id, l.employee_id, l.kind, l.principal, t.name_ar, t.name_en, l.created_at, \
                l.payout_run_id IS NOT NULL FROM loans l \
         JOIN loan_types t ON t.tenant_id = l.tenant_id AND t.id = l.loan_type_id \
         WHERE l.tenant_id = $1 AND l.employee_id = ANY($2) AND l.status = 'ACTIVE' AND l.payout_way = 'IN_RUN' \
           AND l.payout_required AND l.disbursed_on IS NULL \
           AND (l.payout_run_id = $3 OR (l.payout_run_id IS NULL AND NOT $4)) ORDER BY l.id"
    };
}
/// $1 tenant, $2 employees, $3 the run, $4 it was sent.
const WAITING: &str = waiting!();
const WAITING_FOR_UPDATE: &str = concat!(waiting!(), " FOR UPDATE OF l");

/// The approved loans of `employees` that are to be paid with a run and that no other run carries, oldest first. They stay
/// locked until the transaction ends; [`hold`] says at the end which of them the run carries.
pub async fn for_run(
    tx: &mut TenantTx,
    run: PayingRun,
    employees: &[Uuid],
    today: NaiveDate,
) -> Result<HashMap<Uuid, Vec<Payout>>, AppError> {
    type Row = (
        Uuid,
        Uuid,
        String,
        i64,
        String,
        String,
        chrono::DateTime<chrono::Utc>,
        bool,
    );
    let read = if run.trial {
        sqlx::query_as(WAITING)
    } else {
        sqlx::query_as(WAITING_FOR_UPDATE)
    };
    let mut rows: Vec<Row> = read
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(employees)
        .bind(run.id)
        .bind(run.sent)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("read loans to pay out"))?;
    let mut out: HashMap<Uuid, Vec<Payout>> = HashMap::new();
    if rows.is_empty() {
        return Ok(out);
    }
    rows.sort_by_key(|row| (row.6, row.0));
    let people: BTreeSet<Uuid> = rows.iter().map(|row| row.1).collect();
    let people: Vec<Uuid> = people.into_iter().collect();
    let mut consents = consent::read(tx, &people, today).await?;
    let after = add_months(run.month, 1);
    for (loan_id, employee, kind, amount, name_ar, name_en, _, carried) in rows {
        out.entry(employee).or_default().push(Payout {
            loan_id,
            kind: LoanKind::from_db(&kind).ok_or_else(AppError::internal)?,
            amount,
            name_ar,
            name_en,
            needs_consent: consents.stops_from(employee, loan_id, after),
            carried,
        });
    }
    Ok(out)
}

/// `run_id` carries exactly the loans `carried`, each one that [`for_run`] gave it; what it carried before is free again.
/// `exported`: not when its bank file was exported before it was reopened. The bank may have paid such a loan, so it stays on
/// this run also when the person is no longer in it or has no contract, and no other run pays it again (q1004-8).
pub async fn hold(
    tx: &mut TenantTx,
    run_id: Uuid,
    carried: &[Uuid],
    exported: bool,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE loans SET payout_run_id = CASE WHEN id = ANY($3) THEN $2::uuid END \
         WHERE tenant_id = $1 AND disbursed_on IS NULL \
           AND ((payout_run_id = $2 AND NOT id = ANY($3) AND NOT $4) OR (payout_run_id IS NULL AND id = ANY($3)))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(carried)
    .bind(exported)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("put loans on a run"))?;
    Ok(())
}

/// The run pays nobody any more (deleted, or its month skipped): its loans wait for the next one. Returns the employee of each.
pub async fn release(tx: &mut TenantTx, run_id: Uuid) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "UPDATE loans SET payout_run_id = NULL WHERE tenant_id = $1 AND payout_run_id = $2 AND disbursed_on IS NULL \
         RETURNING employee_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("take the loans off a run"))
}

// --- the payment --------------------------------------------------------------------------------

/// A payslip whose payment is recorded or taken back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaidPayslip {
    pub run_id: Uuid,
    /// The first day of the run's month.
    pub month: NaiveDate,
    pub employee_id: Uuid,
}

/// The payment of the salary as it was recorded.
#[derive(Debug, Clone, Copy)]
pub struct SalaryPaid<'a> {
    pub paid_on: NaiveDate,
    pub method: PayoutMethod,
    pub reference: Option<&'a str>,
}

/// The loans the payslips carry, locked with their schedule, `paid` ones or those that wait.
async fn carried_by(
    tx: &mut TenantTx,
    payslips: &[PaidPayslip],
    paid: bool,
) -> Result<Vec<(Loan, PaidPayslip)>, AppError> {
    let runs: Vec<Uuid> = payslips.iter().map(|slip| slip.run_id).collect();
    let people: Vec<Uuid> = payslips.iter().map(|slip| slip.employee_id).collect();
    let found: Vec<(Uuid, Uuid, Uuid)> = sqlx::query_as(
        "SELECT l.id, l.payout_run_id, l.employee_id FROM loans l \
         JOIN unnest($2::uuid[], $3::uuid[]) AS s (run_id, employee_id) \
           ON s.run_id = l.payout_run_id AND s.employee_id = l.employee_id \
         WHERE l.tenant_id = $1 AND (l.disbursed_on IS NOT NULL) = $4 ORDER BY l.id FOR UPDATE OF l",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&runs)
    .bind(&people)
    .bind(paid)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find the loans of payslips"))?;
    let mut loans = Vec::with_capacity(found.len());
    for (loan, run, employee) in found {
        let slip = payslips
            .iter()
            .find(|slip| (slip.run_id, slip.employee_id) == (run, employee))
            .ok_or_else(AppError::internal)?;
        loans.push((lock_with_schedule(tx, loan).await?, *slip));
    }
    Ok(loans)
}

/// The payment of `payslips` is recorded: the loans on them are paid out. Each runs from the first open month after its run;
/// an installment of an earlier month moves with its whole schedule. The caller holds the runs of the payslips and checked the
/// rights; whoever records the salary records the loan. 409 `month` PAYROLL_BUSY. Audited per loan; the employee is told.
pub async fn paid(
    tx: &mut TenantTx,
    months: &dyn PayrollMonths,
    (caller, meta): (&Caller<'_>, &RequestMeta),
    payslips: &[PaidPayslip],
    payment: SalaryPaid<'_>,
) -> Result<(), AppError> {
    let actor = Some(caller.principal.membership_id);
    for (loan, slip) in carried_by(tx, payslips, false).await? {
        sqlx::query(
            "UPDATE loans SET disbursed_on = $3, disbursement_method = $4, disbursement_ref = $5, \
             disbursed_by_membership_id = $6, disbursement_recorded_at = now() WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(loan.id)
        .bind(payment.paid_on)
        .bind(payment.method.db_value())
        .bind(payment.reference)
        .bind(actor)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("record a loan paid with a run"))?;
        let event = Event {
            kind: "DISBURSED",
            month: Some(month_start(payment.paid_on)),
            amount: Some(loan.principal.halalas()),
            actor,
            ..Event::default()
        };
        record_event(tx, loan.id, event).await?;
        let from = add_months(slip.month, 1).max(month_start(payment.paid_on));
        let runs = months.hold_runs(tx, loan.employee_id, from, &[]).await?;
        let shifted = shift_open(tx, &loan, from, &runs, actor).await?;
        months
            .recalculate(tx, loan.employee_id, from, &runs)
            .await?;
        audit_change(
            tx,
            &Actor::from_principal(&caller.principal),
            meta,
            LOAN_DISBURSED,
            loan.id,
            json!({ "stage": loan.stage }),
            json!({
                "paid_on": payment.paid_on.to_string(), "method": payment.method,
                "has_reference": payment.reference.is_some(), "shifted_months": shifted,
                "payroll_run_id": slip.run_id,
            }),
        )
        .await?;
        notices::to_employee(
            tx,
            NotificationKind::LoanDisbursed,
            loan.id,
            loan.employee_id,
            NotificationParams::default(),
            None,
        )
        .await?;
        notices::publish(tx, LOAN_DISBURSED_EVENT, loan.id, loan.employee_id, None).await?;
    }
    Ok(())
}

/// The payment of `payslips` is taken back: the loans on them wait for it again, on the same payslips. Returns the employees
/// whose loan is repaid or forgiven already, or stands in a run that was sent or locked: then nothing may be taken back, and the caller
/// drops the transaction. An installment in a run that is only calculated is free again and that run asks for a new
/// calculation. Audited per loan.
pub async fn unpaid(
    tx: &mut TenantTx,
    months: &dyn PayrollMonths,
    (caller, meta): (&Caller<'_>, &RequestMeta),
    payslips: &[PaidPayslip],
) -> Result<BTreeSet<Uuid>, AppError> {
    let mut refused = BTreeSet::new();
    for (loan, slip) in carried_by(tx, payslips, true).await? {
        let repaid = loan.stage != LoanStage::Repaying
            || loan.installments.iter().any(|row| {
                matches!(
                    row.status,
                    InstallmentStatus::Deducted
                        | InstallmentStatus::Settled
                        | InstallmentStatus::Forgiven
                )
            });
        let open = || {
            let rows = loan.installments.iter();
            rows.filter(|row| row.status == InstallmentStatus::Scheduled)
        };
        let holders: BTreeSet<Uuid> = open().filter_map(|row| row.payroll_run_id).collect();
        let holders: Vec<Uuid> = holders.into_iter().collect();
        let first = open().filter_map(|row| parse_month(&row.due_month)).min();
        let from = first.unwrap_or(slip.month);
        let runs = months
            .hold_runs(tx, loan.employee_id, from, &holders)
            .await?;
        let is_open = |id: &Uuid| runs.iter().any(|run: &PayRun| run.id == *id && run.open);
        if repaid || !holders.iter().all(is_open) {
            refused.insert(loan.employee_id);
            continue;
        }
        let tenant = *tx.tenant().tenant_id.as_uuid();
        sqlx::query(
            "UPDATE loan_installments SET payroll_run_id = NULL \
             WHERE tenant_id = $1 AND loan_id = $2 AND status = 'SCHEDULED' AND payroll_run_id IS NOT NULL",
        )
        .bind(tenant)
        .bind(loan.id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("free the installments of an unpaid loan"))?;
        sqlx::query(
            "UPDATE loans SET disbursed_on = NULL, disbursement_method = NULL, disbursement_ref = NULL, \
             disbursement_note = NULL, disbursed_by_membership_id = NULL, disbursement_recorded_at = NULL \
             WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tenant)
        .bind(loan.id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("take back the payment of a loan"))?;
        // A run may hold an installment of an earlier month than its own.
        let from = runs.iter().map(|run| run.month).min().unwrap_or(from);
        months
            .recalculate(tx, loan.employee_id, from, &runs)
            .await?;
        let actor = Some(caller.principal.membership_id);
        let event = Event {
            kind: "PAYOUT_UNDONE",
            month: Some(slip.month),
            amount: Some(loan.principal.halalas()),
            actor,
            ..Event::default()
        };
        record_event(tx, loan.id, event).await?;
        audit_change(
            tx,
            &Actor::from_principal(&caller.principal),
            meta,
            LOAN_PAYOUT_UNDONE,
            loan.id,
            json!({ "stage": loan.stage, "payroll_run_id": slip.run_id }),
            json!({ "stage": LoanStage::AwaitingPayout }),
        )
        .await?;
    }
    Ok(refused)
}

// --- the final settlement -----------------------------------------------------------------------

/// Does a payslip that is not paid yet carry a loan of his? Then his debt is not final and he is not settled. His unpaid loans
/// stay locked until the transaction ends, so that no run takes one meanwhile.
pub async fn on_unpaid_payslip(tx: &mut TenantTx, employee_id: Uuid) -> Result<bool, AppError> {
    let runs: Vec<Option<Uuid>> = sqlx::query_scalar(
        "SELECT payout_run_id FROM loans WHERE tenant_id = $1 AND employee_id = $2 AND status = 'ACTIVE' \
         AND payout_way = 'IN_RUN' AND disbursed_on IS NULL ORDER BY id FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read loans on unpaid payslips"))?;
    Ok(runs.iter().any(Option::is_some))
}

/// Is a loan of his on a payslip that is not paid yet? Only read.
pub async fn carried_for(tx: &mut TenantTx, employee_id: Uuid) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM loans WHERE tenant_id = $1 AND employee_id = $2 AND status = 'ACTIVE' \
         AND payout_run_id IS NOT NULL AND disbursed_on IS NULL)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read whether a payslip carries a loan"))
}

/// The company knows that he leaves: his unpaid loans come off the open runs, which ask for a new calculation, and are to be
/// paid by hand. One that a sent or locked run carries, or a run whose bank file was exported, stays as it is
/// ([`on_unpaid_payslip`] then says so). Later loans are kept out of the runs by payroll. 409 `month` PAYROLL_BUSY. Audited per
/// loan. If he stays after all, the way can be chosen again ([`set_way`]).
pub async fn leaves(
    tx: &mut TenantTx,
    months: &dyn PayrollMonths,
    (actor, meta): (&Actor, &RequestMeta),
    employee_id: Uuid,
) -> Result<(), AppError> {
    let waiting: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM loans WHERE tenant_id = $1 AND employee_id = $2 AND status IN ('PENDING', 'ACTIVE') \
         AND payout_way = 'IN_RUN' AND disbursed_on IS NULL ORDER BY id FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the unpaid loans of a leaver"))?;
    for id in waiting {
        let loan = lock_with_schedule(tx, id).await?;
        let Ok(left) = off_its_run(tx, months, &loan).await? else {
            continue;
        };
        sqlx::query("UPDATE loans SET payout_way = 'OUTSIDE' WHERE tenant_id = $1 AND id = $2")
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(query_failed("pay a loan of a leaver by hand"))?;
        record_event(tx, id, way_event(LoanPayoutWay::Outside, None)).await?;
        audit_change(
            tx,
            actor,
            meta,
            LOAN_PAYOUT_WAY_CHANGED,
            id,
            json!({ "payout_way": loan.payout_way, "payroll_run_id": left }),
            json!({ "payout_way": LoanPayoutWay::Outside, "reason": "LEAVES" }),
        )
        .await?;
    }
    Ok(())
}

/// He is settled: no run pays him a loan any more. Those that wait for one are to be paid by hand, or cancelled.
pub(crate) async fn by_hand_for_leaver(
    tx: &mut TenantTx,
    employee_id: Uuid,
) -> Result<(), AppError> {
    let loans: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE loans SET payout_way = 'OUTSIDE' WHERE tenant_id = $1 AND employee_id = $2 \
         AND status IN ('PENDING', 'ACTIVE') AND payout_way = 'IN_RUN' AND payout_run_id IS NULL RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("pay the loans of a leaver by hand"))?;
    for loan in loans {
        record_event(tx, loan, way_event(LoanPayoutWay::Outside, None)).await?;
    }
    Ok(())
}
