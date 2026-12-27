//! What may be taken from a salary at all (card T-0229; `ai-workspace/knowledge/saudi-labor-rules.md` §14):
//!
//! - **Half of the wage due** (Art. 93, "in all cases"): everything deducted in a month together. Loans,
//!   penalties and payslip corrections always kept to it. What HR types is never cut or moved by the system, so
//!   a run in which somebody is above it cannot be sent or locked ([`crate::sending`]). The only way past it is a
//!   recorded [`CourtDecision`] for that person.
//! - **Written consent** to take money back (Art. 92): an attendance difference against the employee waits, whole
//!   and visible on every payslip, until the date of his consent is recorded. It waits too while it does not fit
//!   into the half. Nothing is taken in silence and nothing is lost: [`crate::attendance_difference`] finds
//!   it again for the next run.
//!
//! Not covered: social insurance alone above half of a very small wage due (a month that is nearly all unpaid).
//! Nobody can split or move it, so it stops nothing. A reading, with the question to the lawyer.

use std::collections::{HashMap, HashSet};

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, EmployeeRef, Money, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::attendance_difference::{PaidDifference, WaitingDifference, line_code};
use crate::calc::{
    Calculated, EmployeeMonth, half_wage_cap, manual_deductions, of_the_wage, statutory_deductions,
    wage_due,
};
use crate::corrections::refuse_own;
use crate::payslips::{CarriedLine, CarryReason, PayslipFacts, payslips_of};
use crate::runs::{PayrollRun, lock_status, mark_stale, not_open};
use crate::{
    Payroll, RUN_EDIT_AMOUNTS, RUN_MANAGE, RUN_READ, conflict, field_error, invalid, query_failed,
};

pub const COURT_DECISION_CREATED: Action = Action::new("payroll.court_decision.create");
pub const COURT_DECISION_ENDED: Action = Action::new("payroll.court_decision.end");
pub const DIFFERENCE_CONSENT: Action = Action::new("payroll.difference_consent.record");

/// Warning: an attendance difference against the employee waits for the date of his written consent.
pub const NEEDS_CONSENT: &str = "ATTENDANCE_DIFFERENCE_NEEDS_CONSENT";

const MAX_REFERENCE: usize = 120;
const MAX_AMOUNT: i64 = 100_000_000_000;
const WHOLE_BP: i32 = 10_000;

// --- half of the wage due --------------------------------------------------------------------------

/// What a payslip takes of the wage due (Art. 93, T-0229). Halalas.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayslipDeductionLimit {
    /// The pay of the month less what was not earned (absence, unpaid leave, unpaid sick days, minutes). What an
    /// earlier month brings is not in it.
    pub wage_due: i64,
    /// Half of it: the most that may be deducted without a court.
    pub half: i64,
    /// Everything deducted from it, social insurance included.
    pub taken: i64,
    /// Of `taken`: the employee's share of social insurance.
    pub statutory: i64,
}

impl PayslipDeductionLimit {
    /// `month` = the calculation with the run's own entries only, `result` = the whole payslip.
    pub(crate) fn of(month: &Calculated, result: &Calculated) -> Self {
        let wage_due = wage_due(month);
        PayslipDeductionLimit {
            wage_due,
            half: half_wage_cap(wage_due),
            taken: of_the_wage(result),
            statutory: statutory_deductions(result),
        }
    }

    /// The most that may be deducted from him.
    pub(crate) fn most(&self, decision: Option<&Allowance>) -> i64 {
        let court = decision.map_or(0, |allowed| allowed.of(self.wage_due));
        self.half.max(court)
    }

    /// More is taken than allowed, and not by social insurance alone.
    pub(crate) fn is_over(&self, decision: Option<&Allowance>) -> bool {
        self.taken > self.statutory && self.taken > self.most(decision)
    }
}

/// What a court allowed to deduct in a month.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Allowance {
    /// Halalas.
    Amount(i64),
    /// Basis points of the wage due.
    Share(i32),
}

impl Allowance {
    pub(crate) fn new(month_amount: Option<i64>, share_bp: Option<i32>) -> Self {
        match share_bp {
            Some(share) => Allowance::Share(share),
            None => Allowance::Amount(month_amount.unwrap_or(0)),
        }
    }

    /// In halalas, rounded down, never above the wage due.
    pub(crate) fn of(self, wage_due: i64) -> i64 {
        let wage_due = wage_due.max(0);
        match self {
            Allowance::Amount(amount) => amount.min(wage_due),
            Allowance::Share(bp) => {
                let share = i128::from(wage_due) * i128::from(bp) / i128::from(WHOLE_BP);
                i64::try_from(share).unwrap_or(wage_due).min(wage_due)
            }
        }
    }
}

/// The court decisions in force of `employees`.
pub(crate) async fn allowances(
    tx: &mut TenantTx,
    employees: &[Uuid],
) -> Result<HashMap<Uuid, Allowance>, AppError> {
    let rows: Vec<(Uuid, Option<i64>, Option<i32>)> = sqlx::query_as(
        "SELECT employee_id, month_amount, share_bp FROM payroll_court_decisions \
         WHERE tenant_id = $1 AND employee_id = ANY($2) AND ended_at IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read court decisions"))?;
    Ok(rows
        .into_iter()
        .map(|(employee, amount, share)| (employee, Allowance::new(amount, share)))
        .collect())
}

/// The dates of the court decisions in force of `employees`.
pub(crate) async fn decision_dates(
    tx: &mut TenantTx,
    employees: &[Uuid],
) -> Result<HashMap<Uuid, NaiveDate>, AppError> {
    let rows: Vec<(Uuid, NaiveDate)> = sqlx::query_as(
        "SELECT employee_id, decided_on FROM payroll_court_decisions \
         WHERE tenant_id = $1 AND employee_id = ANY($2) AND ended_at IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the dates of court decisions"))?;
    Ok(rows.into_iter().collect())
}

/// Runs among `calculated` from the release before T-0229: their payslips do not say what is taken of the
/// wage due, so they are calculated again before they are sent.
pub(crate) async fn outdated(
    tx: &mut TenantTx,
    calculated: &[Uuid],
) -> Result<HashSet<Uuid>, AppError> {
    if calculated.is_empty() {
        return Ok(HashSet::new());
    }
    let runs: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT run_id FROM payroll_payslips \
         WHERE tenant_id = $1 AND run_id = ANY($2) AND facts->'deduction_limit' IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(calculated)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find runs without the deduction limit"))?;
    Ok(runs.into_iter().collect())
}

// --- differences against the employee --------------------------------------------------------------

/// Person, month of the changed days, amount, the changed days themselves.
type ConsentKey = (Uuid, String, i64, Vec<Uuid>);

fn key_of(employee: Uuid, difference: &PaidDifference) -> ConsentKey {
    let mut ids = difference.difference_ids.clone();
    ids.sort_unstable();
    (employee, difference.month.clone(), difference.amount, ids)
}

/// The written consents that are recorded, each for one exact difference.
#[derive(Debug, Default)]
pub(crate) struct Consents(HashMap<ConsentKey, CivilDate>);

impl Consents {
    pub(crate) async fn read(tx: &mut TenantTx, employees: &[Uuid]) -> Result<Self, AppError> {
        type Row = (Uuid, NaiveDate, i64, Vec<Uuid>, Option<NaiveDate>);
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT employee_id, month, amount, difference_ids, consent_on FROM payroll_difference_consents \
             WHERE tenant_id = $1 AND employee_id = ANY($2) ORDER BY created_at, id",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(employees)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("read consents to attendance differences"))?;
        let mut kept = HashMap::new();
        for (employee, month, amount, ids, consent_on) in rows {
            let key = (employee, month.format("%Y-%m").to_string(), amount, ids);
            // The newest row counts.
            match consent_on {
                Some(day) => kept.insert(key, CivilDate::from_naive(day)),
                None => kept.remove(&key),
            };
        }
        Ok(Consents(kept))
    }

    fn of(&self, employee: Uuid, difference: &PaidDifference) -> Option<CivilDate> {
        self.0.get(&key_of(employee, difference)).copied()
    }
}

/// Who recorded a court decision or a consent that `run_id` uses: without it the run would take less, so they
/// prepared that run and do not approve it in somebody's place.
pub(crate) async fn makers_of_run(tx: &mut TenantTx, run_id: Uuid) -> Result<Vec<Uuid>, AppError> {
    let payslips = payslips_of(tx, run_id, None).await?;
    let over_half: Vec<Uuid> = payslips
        .iter()
        .filter(|payslip| {
            let limit = payslip.facts.deduction_limit;
            limit.is_some_and(|limit| limit.is_over(None))
        })
        .map(|payslip| payslip.employee_id)
        .collect();
    let mut makers: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT d.created_by_membership_id FROM payroll_court_decisions d \
         JOIN payroll_runs r ON r.tenant_id = d.tenant_id AND r.id = $2 \
         WHERE d.tenant_id = $1 AND d.employee_id = ANY($3) AND (d.ended_at IS NULL OR d.ended_at >= r.reviewed_at)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(&over_half)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read who recorded the court decisions of a run"))?;
    for payslip in &payslips {
        let attendance = payslip.facts.attendance.iter();
        let taken = attendance.flat_map(|kept| &kept.differences);
        for difference in taken.filter(|difference| difference.consent_on.is_some()) {
            let (employee, _, amount, ids) = key_of(payslip.employee_id, difference);
            let by: Vec<Uuid> = sqlx::query_scalar(
                "SELECT DISTINCT created_by_membership_id FROM payroll_difference_consents \
                 WHERE tenant_id = $1 AND employee_id = $2 AND amount = $3 AND difference_ids = $4 \
                   AND consent_on IS NOT NULL",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(employee)
            .bind(amount)
            .bind(&ids)
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("read who recorded the consents of a run"))?;
            makers.extend(by);
        }
    }
    Ok(makers)
}

/// Takes out of `month` every difference against `employee` that has no consent or does not fit into what may be
/// deducted beside social insurance and the typed entries, the oldest month first. It is shown as carried and
/// stays owed. A difference is never split: it is settled once. `base` = `month` as it was calculated.
pub(crate) fn hold_differences(
    employee: Uuid,
    month: &mut EmployeeMonth,
    facts: &mut PayslipFacts,
    consents: &Consents,
    decision: Option<&Allowance>,
    base: &Calculated,
) {
    let Some(attendance) = facts.attendance.as_mut() else {
        return;
    };
    let against: i64 = attendance
        .differences
        .iter()
        .map(|difference| (-difference.amount).max(0))
        .sum();
    let typed = manual_deductions(month) - against;
    let most = PayslipDeductionLimit::of(base, base).most(decision);
    let mut room = most - statutory_deductions(base) - typed;
    let mut settled = Vec::with_capacity(attendance.differences.len());
    for mut difference in std::mem::take(&mut attendance.differences) {
        let due = -difference.amount;
        if due <= 0 {
            settled.push(difference);
            continue;
        }
        difference.consent_on = consents.of(employee, &difference);
        let reason = if difference.consent_on.is_none() {
            CarryReason::ConsentMissing
        } else if due > room {
            CarryReason::Art93HalfWageCap
        } else {
            room -= due;
            settled.push(difference);
            continue;
        };
        let code = line_code(&difference.month);
        let line = |(line, amount): &(String, i64)| *line == code && *amount == due;
        if let Some(at) = month.deductions.iter().position(line) {
            month.deductions.remove(at);
        }
        facts.carried_forward.push(CarriedLine {
            code,
            amount: due,
            reason,
            until: None,
        });
        attendance
            .waiting
            .push(WaitingDifference { difference, reason });
    }
    attendance.differences = settled;
}

/// The employee's written consent to take back one attendance difference.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayrollDifferenceConsentInput {
    pub employee_id: Uuid,
    /// `YYYY-MM`: the month of the changed days, as in `waiting_differences` of the run's attendance.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^\d{4}-\d{2}$"))]
    pub month: String,
    /// The amount the person saw, below zero: the consent is for this amount only.
    pub amount: Money,
    /// The date on the paper he signed, not in the future. Null or left out takes back a consent recorded by
    /// mistake.
    pub consent_on: Option<CivilDate>,
}

/// Needs `payroll.run.manage` and `payroll.run.edit_amounts`. Records the consent to a difference of the last calculation of an open run, which
/// must then be calculated again. 404 unknown run; 403 `employee_id` OWN_PAYSLIP; 409 RUN_NOT_OPEN; 409 `amount`
/// CHANGED when the run has no such difference with that amount; 400 `consent_on` IN_THE_FUTURE. The same date again
/// changes nothing. Audited.
pub async fn record_consent(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    input: &PayrollDifferenceConsentInput,
) -> Result<PayrollRun, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_MANAGE).await?;
    // s775-1: it moves money, so the right to change amounts too (T-0244 S3).
    caller.require(&mut tx, RUN_EDIT_AMOUNTS).await?;
    let (month, _) = attendance::report::parse_month(&input.month)
        .ok_or_else(|| invalid("month", "INVALID_FORMAT"))?;
    if input
        .consent_on
        .is_some_and(|day| day.as_naive() > module.today())
    {
        return Err(invalid("consent_on", "IN_THE_FUTURE"));
    }
    let run = lock_status(&mut tx, run_id).await?;
    refuse_own(&mut tx, caller, input.employee_id).await?;
    if !run.status.is_open() {
        return Err(not_open());
    }
    let payslips = payslips_of(&mut tx, run_id, Some(input.employee_id)).await?;
    let attendance = payslips.first().and_then(|p| p.facts.attendance.as_ref());
    let found = attendance.and_then(|kept| {
        let waiting = kept.waiting.iter().map(|waiting| &waiting.difference);
        waiting.chain(&kept.differences).find(|difference| {
            difference.amount < 0
                && difference.month == input.month
                && difference.amount == input.amount.halalas()
        })
    });
    let Some(difference) = found else {
        return Err(conflict(
            "This attendance difference changed since you looked. Read it again.",
            "amount",
            "CHANGED",
        ));
    };
    let before = Consents::read(&mut tx, &[input.employee_id])
        .await?
        .of(input.employee_id, difference);
    if before == input.consent_on {
        return Ok(run);
    }
    let (_, _, amount, ids) = key_of(input.employee_id, difference);
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_difference_consents (tenant_id, employee_id, month, amount, difference_ids, consent_on, \
         created_by_membership_id) VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(input.employee_id)
    .bind(month)
    .bind(amount)
    .bind(&ids)
    .bind(input.consent_on.map(|day| day.as_naive()))
    .bind(caller.principal.membership_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("record consent to an attendance difference"))?;
    mark_stale(&mut tx, &run).await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: DIFFERENCE_CONSENT,
            entity_type: "payroll_difference_consent",
            entity_id: Some(id),
            before: None,
            after: Some(json!({
                "run_id": run_id, "employee_id": input.employee_id, "month": input.month, "amount": amount,
                "consent_on": input.consent_on,
            })),
        },
    )
    .await?;
    let updated = crate::runs::load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(updated)
}

// --- court decisions -------------------------------------------------------------------------------

/// A court allowed more than half of the wage due to be deducted from one employee (Art. 93). Recorded by HR from
/// the judgment; it is ended, never changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CourtDecision {
    pub id: Uuid,
    /// The number of the judgment. For payroll staff only: in no notice and no audit row.
    pub reference: String,
    pub decided_on: CivilDate,
    /// The most that may be deducted in one month, everything together; null when it is a share.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub month_amount: Option<Money>,
    /// The same as a share of the wage due, in basis points; null when it is an amount.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub share_bp: Option<i32>,
    pub created_at: Timestamp,
    /// Null for a user without an employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub created_by: Option<EmployeeRef>,
    /// Since when it no longer counts; null while it does.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub ended_at: Option<Timestamp>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CourtDecisionList {
    /// The newest first; at most one is in force.
    pub items: Vec<CourtDecision>,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CourtDecisionInput {
    /// The number of the judgment, 1–120 characters (REQUIRED, TOO_LONG).
    pub reference: String,
    /// Its date, not in the future (IN_THE_FUTURE).
    pub decided_on: CivilDate,
    /// Halalas, > 0: the most that may be deducted in one month, everything together. Either this or `share_bp`
    /// (`month_amount` ONE_OF_TWO).
    pub month_amount: Option<Money>,
    /// 5001–10000 basis points of the wage due (OUT_OF_RANGE): half is allowed without a court.
    #[cfg_attr(feature = "openapi", schema(minimum = 5001, maximum = 10000))]
    pub share_bp: Option<i32>,
}

/// The trimmed reference of a valid decision.
fn check_decision(input: &CourtDecisionInput, today: NaiveDate) -> Result<&str, AppError> {
    let mut problems = Vec::new();
    let reference = input.reference.trim();
    if reference.is_empty() {
        problems.push(field_error("reference", "REQUIRED"));
    } else if reference.chars().count() > MAX_REFERENCE {
        problems.push(field_error("reference", "TOO_LONG"));
    }
    if input.decided_on.as_naive() > today {
        problems.push(field_error("decided_on", "IN_THE_FUTURE"));
    }
    match (input.month_amount, input.share_bp) {
        (Some(amount), None) if !(1..=MAX_AMOUNT).contains(&amount.halalas()) => {
            problems.push(field_error("month_amount", "OUT_OF_RANGE"));
        }
        (None, Some(share)) if !(5_001..=WHOLE_BP).contains(&share) => {
            problems.push(field_error("share_bp", "OUT_OF_RANGE"));
        }
        (Some(_), None) | (None, Some(_)) => {}
        _ => problems.push(field_error("month_amount", "ONE_OF_TWO")),
    }
    if problems.is_empty() {
        Ok(reference)
    } else {
        Err(AppError::validation(problems))
    }
}

async fn ensure_employee(tx: &mut TenantTx, employee_id: Uuid) -> Result<(), AppError> {
    let found = people::payroll::row_facts(tx, &[employee_id]).await?;
    if found.is_empty() {
        return Err(AppError::not_found());
    }
    Ok(())
}

/// Needs `payroll.run.read`. 404 unknown employee.
pub async fn court_decisions(
    module: &Payroll,
    caller: &Caller<'_>,
    employee_id: Uuid,
) -> Result<CourtDecisionList, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_READ).await?;
    ensure_employee(&mut tx, employee_id).await?;
    let items = decisions_of(module, &mut tx, employee_id, None).await?;
    tx.commit().await?;
    Ok(CourtDecisionList { items })
}

async fn decisions_of(
    module: &Payroll,
    tx: &mut TenantTx,
    employee_id: Uuid,
    only: Option<Uuid>,
) -> Result<Vec<CourtDecision>, AppError> {
    type Row = (
        Uuid,
        String,
        NaiveDate,
        Option<i64>,
        Option<i32>,
        DateTime<Utc>,
        Uuid,
        Option<DateTime<Utc>>,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, reference, decided_on, month_amount, share_bp, created_at, created_by_membership_id, ended_at \
         FROM payroll_court_decisions \
         WHERE tenant_id = $1 AND employee_id = $2 AND ($3::uuid IS NULL OR id = $3) ORDER BY created_at DESC, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(only)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list court decisions"))?;
    let makers: Vec<Uuid> = rows.iter().map(|row| row.6).collect();
    let org = module.attendance.approvals.org.clone();
    let names = org.names(tx, &makers).await?;
    Ok(rows
        .into_iter()
        .map(
            |(id, reference, decided_on, amount, share_bp, created_at, by, ended_at)| {
                CourtDecision {
                    id,
                    reference,
                    decided_on: CivilDate::from_naive(decided_on),
                    month_amount: amount.map(Money::from_halalas),
                    share_bp,
                    created_at: Timestamp::from_datetime(created_at),
                    created_by: names.get(&by).cloned(),
                    ended_at: ended_at.map(Timestamp::from_datetime),
                }
            },
        )
        .collect())
}

async fn one_decision(
    module: &Payroll,
    tx: &mut TenantTx,
    employee_id: Uuid,
    id: Uuid,
) -> Result<CourtDecision, AppError> {
    decisions_of(module, tx, employee_id, Some(id))
        .await?
        .into_iter()
        .next()
        .ok_or_else(AppError::not_found)
}

/// What the audit row says: never the reference.
fn audited(employee_id: Uuid, decision: &CourtDecision) -> serde_json::Value {
    json!({
        "employee_id": employee_id, "decided_on": decision.decided_on,
        "month_amount": decision.month_amount, "share_bp": decision.share_bp,
        "in_force": decision.ended_at.is_none(),
    })
}

/// Needs `payroll.run.manage` and `payroll.run.edit_amounts`. 404 unknown employee; 403 `employee_id` OWN_PAYSLIP; 409 `employee_id`
/// DECISION_IN_FORCE: end that one first. Counts from the next time a run is sent or locked. Audited.
pub async fn create_court_decision(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &CourtDecisionInput,
) -> Result<CourtDecision, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_MANAGE).await?;
    // s775-1: it moves money, so the right to change amounts too (T-0244 S3).
    caller.require(&mut tx, RUN_EDIT_AMOUNTS).await?;
    let reference = check_decision(input, module.today())?;
    ensure_employee(&mut tx, employee_id).await?;
    refuse_own(&mut tx, caller, employee_id).await?;
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO payroll_court_decisions (tenant_id, employee_id, reference, decided_on, month_amount, share_bp, \
         created_by_membership_id) VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT DO NOTHING RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(reference)
    .bind(input.decided_on.as_naive())
    .bind(input.month_amount.map(Money::halalas))
    .bind(input.share_bp)
    .bind(caller.principal.membership_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("record court decision"))?;
    let Some(id) = id else {
        return Err(conflict(
            "This employee already has a court decision in force. End it first.",
            "employee_id",
            "DECISION_IN_FORCE",
        ));
    };
    let created = one_decision(module, &mut tx, employee_id, id).await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: COURT_DECISION_CREATED,
            entity_type: "payroll_court_decision",
            entity_id: Some(id),
            before: None,
            after: Some(audited(employee_id, &created)),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(created)
}

/// Needs `payroll.run.manage` and `payroll.run.edit_amounts`. Ends a decision for good; runs that are not locked yet keep to half the wage again.
/// 404 unknown decision; 403 `employee_id` OWN_PAYSLIP. Ended already: nothing changes. Audited.
pub async fn end_court_decision(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    decision_id: Uuid,
) -> Result<CourtDecision, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_MANAGE).await?;
    // s775-1: it moves money, so the right to change amounts too (T-0244 S3).
    caller.require(&mut tx, RUN_EDIT_AMOUNTS).await?;
    let employee_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT employee_id FROM payroll_court_decisions WHERE tenant_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(decision_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("find court decision"))?;
    let employee_id = employee_id.ok_or_else(AppError::not_found)?;
    refuse_own(&mut tx, caller, employee_id).await?;
    let before = one_decision(module, &mut tx, employee_id, decision_id).await?;
    if before.ended_at.is_some() {
        return Ok(before);
    }
    sqlx::query(
        "UPDATE payroll_court_decisions SET ended_at = now(), ended_by_membership_id = $3 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(decision_id)
    .bind(caller.principal.membership_id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("end court decision"))?;
    let ended = one_decision(module, &mut tx, employee_id, decision_id).await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: COURT_DECISION_ENDED,
            entity_type: "payroll_court_decision",
            entity_id: Some(decision_id),
            before: Some(audited(employee_id, &before)),
            after: Some(audited(employee_id, &ended)),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(ended)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limit(wage_due: i64, taken: i64, statutory: i64) -> PayslipDeductionLimit {
        PayslipDeductionLimit {
            wage_due,
            half: half_wage_cap(wage_due),
            taken,
            statutory,
        }
    }

    #[test]
    fn half_of_the_wage_due_is_the_most_without_a_court() {
        assert!(!limit(1_000_001, 500_000, 97_500).is_over(None));
        assert!(limit(1_000_001, 500_001, 97_500).is_over(None));
        // Social insurance alone, in a month that is nearly all unpaid: nothing to split or move.
        assert!(!limit(100_000, 97_500, 97_500).is_over(None));
        assert!(limit(100_000, 97_600, 97_500).is_over(None));
        assert!(limit(0, 1, 0).is_over(None));
    }

    #[test]
    fn a_court_decision_allows_its_amount_or_share_and_never_less_than_half() {
        let over = limit(1_000_000, 700_000, 0);
        for (decision, most, refused) in [
            (Allowance::Share(7_000), 700_000, false),
            (Allowance::Share(6_999), 699_900, true),
            (Allowance::Amount(700_000), 700_000, false),
            (Allowance::Amount(699_999), 699_999, true),
            // Below half changes nothing, above the wage due is the wage due.
            (Allowance::Amount(1), 500_000, true),
            (Allowance::Amount(5_000_000), 1_000_000, false),
        ] {
            assert_eq!(over.most(Some(&decision)), most, "{decision:?}");
            assert_eq!(over.is_over(Some(&decision)), refused, "{decision:?}");
        }
    }

    fn input(reference: &str, amount: Option<i64>, share_bp: Option<i32>) -> CourtDecisionInput {
        CourtDecisionInput {
            reference: reference.to_owned(),
            decided_on: CivilDate::from_ymd(2026, 12, 1).unwrap(),
            month_amount: amount.map(Money::from_halalas),
            share_bp,
        }
    }

    #[test]
    fn a_decision_has_a_reference_a_date_and_one_limit() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let problems = |input: &CourtDecisionInput, today: NaiveDate| -> Vec<String> {
            let error = check_decision(input, today).unwrap_err();
            let details = error.details.iter();
            details.map(|d| format!("{} {}", d.field, d.code)).collect()
        };
        let valid = input(" J-1 ", Some(1), None);
        assert_eq!(check_decision(&valid, today).unwrap(), "J-1");
        assert!(check_decision(&input("J-1", None, Some(7_500)), today).is_ok());
        for (amount, share) in [(None, None), (Some(1), Some(7_500))] {
            assert_eq!(
                problems(&input("J-1", amount, share), today),
                ["month_amount ONE_OF_TWO"]
            );
        }
        assert_eq!(
            problems(&input(" ", None, Some(5_000)), today.pred_opt().unwrap()),
            [
                "reference REQUIRED",
                "decided_on IN_THE_FUTURE",
                "share_bp OUT_OF_RANGE"
            ]
        );
        assert_eq!(
            problems(&input("J-1", Some(0), None), today),
            ["month_amount OUT_OF_RANGE"]
        );
    }
}
