//! What stops a calculated run from being sent for approval, person by person (card T-0229):
//!
//! - DEDUCTIONS_OVER_HALF: more than half of the wage due is taken (Art. 93) and no court decision allows it;
//! - CONSENT_MISSING: an amount typed as "overpaid in an earlier month" has no date of written consent (Art. 92);
//! - CONTRACT_ENDED: his last contract ended before the month and he still works. Work that goes on is a renewed
//!   contract and the wage is due (Art. 55), so leaving him out without pay is never right: HR records the renewal or
//!   his last day. For non-Saudis Art. 37 applies too; HR decides;
//! - FORMULA_STOPPED: the formula of an allowance cannot be worked out for him (T-0280), so he would not get it.
//!
//! [`of_run`] shows them with names and amounts; sending answers 409 with the codes. A run that was sent
//! before this rule is locked as it was approved: its payslips carry no `deduction_limit`.

use std::collections::{HashMap, HashSet};

use access::Caller;
use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, CivilDate, EmployeeRef, Money};
use serde::Serialize;
use uuid::Uuid;

use crate::calc::{LineKind, WORK_DAYS_DEDUCTED};
use crate::deduction_limit::{PayslipDeductionLimit, allowances, decision_dates};
use crate::group_rights::{GroupRight, on_run};
use crate::item_rules::FormulaStop;
use crate::payslips::{Payslip, payslips_of};
use crate::runs::{
    EntryKind, PRIOR_OVERPAYMENT, PayrollRun, RunEntry, RunStatus, entries_of, load,
    use_current_names,
};
use crate::{Payroll, conflict, field_error};

/// 409 of sending: at least one [`PayrollSendingStop`].
const SENDING_STOPPED: &str = "SENDING_STOPPED";
pub(crate) const SAUDI: &str = "SAU";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PayrollSendingStopCode {
    /// More than half of the wage due is deducted (Art. 93). Split or move entries, or record the court decision.
    DeductionsOverHalf,
    /// Money paid too much before is taken back without the date of his written consent (Art. 92). Record the date
    /// on each entry, or delete the entry.
    ConsentMissing,
    /// His contract ended before the month and he still works, so no pay is calculated (Art. 55). Record the renewal
    /// (without an end date, or a new contract) or his last day.
    ContractEnded,
    /// The formula of an allowance cannot be worked out for him, or gives less than zero (T-0280): `formula_stops` says which
    /// and why. Change the formula or his data, and calculate again. A run that was opened again after it was locked keeps the
    /// formulas it was approved with: there only a change of his data helps.
    FormulaStopped,
}

impl PayrollSendingStopCode {
    pub(crate) const fn code(self) -> &'static str {
        match self {
            PayrollSendingStopCode::DeductionsOverHalf => "DEDUCTIONS_OVER_HALF",
            PayrollSendingStopCode::ConsentMissing => "CONSENT_MISSING",
            PayrollSendingStopCode::ContractEnded => "CONTRACT_ENDED",
            PayrollSendingStopCode::FormulaStopped => crate::item_rules::FORMULA_STOPPED,
        }
    }
}

/// An entry typed by hand that HR can change. The system never does it by itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollStopEntry {
    pub entry_id: Uuid,
    pub code: String,
    /// The free name. Not sent for a listed type.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name_ar: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name_en: Option<String>,
    /// What it takes this month.
    pub amount: Money,
    /// Work days, for an entry in days.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub days: Option<i32>,
    /// A part can stay in this month and the rest be entered in a later one.
    pub can_split: bool,
    /// All of it can be entered in a later month.
    pub can_move: bool,
}

/// One reason why the run cannot be sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollSendingStop {
    pub employee: EmployeeRef,
    pub code: PayrollSendingStopCode,
    /// DEDUCTIONS_OVER_HALF: everything deducted of the wage due; CONSENT_MISSING: what is taken back without
    /// consent. Null for CONTRACT_ENDED.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub amount: Option<Money>,
    /// DEDUCTIONS_OVER_HALF: the most that may be deducted, by law or by the court decision. Otherwise null.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub limit: Option<Money>,
    /// DEDUCTIONS_OVER_HALF: `amount` less `limit`, what has to wait for another month. Otherwise null.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub over_by: Option<Money>,
    /// DEDUCTIONS_OVER_HALF: the entries that can be split or moved. CONSENT_MISSING: those without a date.
    pub entries: Vec<PayrollStopEntry>,
    /// CONTRACT_ENDED: the last day of his last contract. Otherwise null.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub contract_ended_on: Option<CivilDate>,
    /// CONTRACT_ENDED: he is not a Saudi, so Art. 37 applies (the contract is written and has an end date); what it
    /// means here is HR's decision.
    pub article_37: bool,
    /// FORMULA_STOPPED: the allowances and why. Sent only then.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub formula_stops: Vec<FormulaStop>,
}

/// Somebody from whom a run takes more than half of the wage due, because a recorded court decision allows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollAllowedByCourt {
    pub employee: EmployeeRef,
    /// Everything deducted of the wage due.
    pub amount: Money,
    /// Half of the wage due.
    pub half: Money,
    /// `amount` less `half`.
    pub over_by: Money,
    /// The date of the decision. Null when it was ended since: the lock then refuses the run.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_on: Option<CivilDate>,
}

/// Who stops a run from being sent, and from whom it takes more than half with a court decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollSendingStops {
    /// By employee code. From the last calculation with the entries and contracts of now; empty when nobody stops
    /// it, before the first calculation and when the run was sent.
    pub items: Vec<PayrollSendingStop>,
    /// By employee code, in every status of the run, so whoever approves it sees them too. The number of the
    /// judgment is not here. Empty for a run sent before T-0229.
    pub allowed_by_court: Vec<PayrollAllowedByCourt>,
}

/// [`PayrollSendingStop`] before the names.
#[derive(Debug, Clone)]
pub(crate) struct Stop {
    pub employee: Uuid,
    pub employee_code: String,
    pub code: PayrollSendingStopCode,
    amount: Option<i64>,
    limit: Option<i64>,
    entries: Vec<PayrollStopEntry>,
    contract_ended_on: Option<NaiveDate>,
    pub article_37: bool,
    formula_stops: Vec<FormulaStop>,
}

impl Stop {
    fn new(payslip: &Payslip, code: PayrollSendingStopCode) -> Self {
        Stop {
            employee: payslip.employee_id,
            employee_code: payslip.employee_code.clone(),
            code,
            amount: None,
            limit: None,
            entries: Vec::new(),
            contract_ended_on: None,
            article_37: false,
            formula_stops: Vec::new(),
        }
    }
}

/// Needs `payroll.run.read`. 404 unknown run. Reads only.
pub async fn of_run(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
) -> Result<PayrollSendingStops, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::View, run_id).await?;
    let run = load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let payslips = payslips_of(&mut tx, run_id, None).await?;
    let stops = if run.status == RunStatus::Calculated {
        stops_of(&mut tx, run.period_start.as_naive(), &payslips).await?
    } else {
        Vec::new()
    };
    let stopped: HashSet<Uuid> = stops
        .iter()
        .filter(|stop| stop.code == PayrollSendingStopCode::DeductionsOverHalf)
        .map(|stop| stop.employee)
        .collect();
    let mut allowed = above_half(&payslips);
    allowed.retain(|(payslip, _)| !stopped.contains(&payslip.employee_id));
    let allowed_ids: Vec<Uuid> = allowed.iter().map(|(p, _)| p.employee_id).collect();
    let dates = decision_dates(&mut tx, &allowed_ids).await?;
    let people: Vec<Uuid> = stops
        .iter()
        .map(|stop| stop.employee)
        .chain(allowed_ids)
        .collect();
    let org = module.attendance.approvals.org.clone();
    let names = org.names(&mut tx, &people).await?;
    tx.commit().await?;
    let items = stops
        .into_iter()
        .map(|stop| {
            let employee = names.get(&stop.employee).cloned();
            Ok(PayrollSendingStop {
                employee: employee.ok_or_else(AppError::internal)?,
                code: stop.code,
                amount: stop.amount.map(Money::from_halalas),
                limit: stop.limit.map(Money::from_halalas),
                over_by: stop
                    .amount
                    .zip(stop.limit)
                    .map(|(amount, limit)| Money::from_halalas(amount - limit)),
                entries: stop.entries,
                contract_ended_on: stop.contract_ended_on.map(CivilDate::from_naive),
                article_37: stop.article_37,
                formula_stops: stop.formula_stops,
            })
        })
        .collect::<Result<Vec<_>, AppError>>()?;
    let allowed_by_court = allowed
        .into_iter()
        .map(|(payslip, limit)| {
            let id = payslip.employee_id;
            Ok(PayrollAllowedByCourt {
                employee: names.get(&id).cloned().ok_or_else(AppError::internal)?,
                amount: Money::from_halalas(limit.taken),
                half: Money::from_halalas(limit.half),
                over_by: Money::from_halalas(limit.taken - limit.half),
                decided_on: dates.get(&id).copied().map(CivilDate::from_naive),
            })
        })
        .collect::<Result<Vec<_>, AppError>>()?;
    Ok(PayrollSendingStops {
        items,
        allowed_by_court,
    })
}

/// The payslips that take more than half of the wage due.
fn above_half(payslips: &[Payslip]) -> Vec<(&Payslip, PayslipDeductionLimit)> {
    payslips
        .iter()
        .filter_map(|payslip| Some((payslip, payslip.facts.deduction_limit?)))
        .filter(|(_, limit)| limit.is_over(None))
        .collect()
}

/// (people, halalas above the half) of a run that is sent: what its approver is told in the request. Nobody
/// stops it, so each of them has a court decision.
pub(crate) async fn above_half_of_run(
    tx: &mut TenantTx,
    run_id: Uuid,
) -> Result<(usize, i64), AppError> {
    let payslips = payslips_of(tx, run_id, None).await?;
    let found = above_half(&payslips);
    let total = found
        .iter()
        .map(|(_, limit)| limit.taken - limit.half)
        .sum();
    Ok((found.len(), total))
}

/// Who among `payslips` (of one run whose month starts on `from`) stops it, in their order.
pub(crate) async fn stops_of(
    tx: &mut TenantTx,
    from: NaiveDate,
    payslips: &[Payslip],
) -> Result<Vec<Stop>, AppError> {
    let Some(run_id) = payslips.first().map(|payslip| payslip.run_id) else {
        return Ok(Vec::new());
    };
    let ids: Vec<Uuid> = payslips.iter().map(|payslip| payslip.employee_id).collect();
    let decisions = allowances(tx, &ids).await?;
    let mut entries = entries_of(tx, run_id).await?;
    entries.retain(|entry| entry.kind == EntryKind::Deduction);
    use_current_names(tx, entries.iter_mut()).await?;
    let mut by_person: HashMap<Uuid, Vec<&RunEntry>> = HashMap::new();
    for entry in &entries {
        by_person.entry(entry.employee_id).or_default().push(entry);
    }
    let unpaid: Vec<Uuid> = payslips
        .iter()
        .filter(|payslip| without_contract(payslip))
        .map(|payslip| payslip.employee_id)
        .collect();
    let ended = contracts_over(tx, &unpaid, from).await?;

    let mut stops = Vec::new();
    for payslip in payslips {
        let id = payslip.employee_id;
        if without_contract(payslip) {
            if let Some((last_day, article_37)) = ended.get(&id) {
                stops.push(Stop {
                    contract_ended_on: Some(*last_day),
                    article_37: *article_37,
                    ..Stop::new(payslip, PayrollSendingStopCode::ContractEnded)
                });
            }
            // Nothing is paid, so nothing is taken.
            continue;
        }
        if !payslip.facts.formula_stops.is_empty() {
            stops.push(Stop {
                formula_stops: payslip.facts.formula_stops.clone(),
                ..Stop::new(payslip, PayrollSendingStopCode::FormulaStopped)
            });
        }
        let mine = by_person.get(&id).map_or(&[][..], Vec::as_slice);
        let decision = decisions.get(&id);
        let limit = payslip.facts.deduction_limit;
        if let Some(limit) = limit.filter(|limit| limit.is_over(decision)) {
            stops.push(Stop {
                amount: Some(limit.taken),
                limit: Some(limit.most(decision)),
                entries: mine.iter().map(|entry| shown(entry, payslip)).collect(),
                ..Stop::new(payslip, PayrollSendingStopCode::DeductionsOverHalf)
            });
        }
        let without: Vec<PayrollStopEntry> = mine
            .iter()
            .filter(|entry| entry.code == PRIOR_OVERPAYMENT && entry.consent_on.is_none())
            .map(|entry| shown(entry, payslip))
            .collect();
        if !without.is_empty() {
            stops.push(Stop {
                amount: Some(without.iter().map(|entry| entry.amount.halalas()).sum()),
                entries: without,
                ..Stop::new(payslip, PayrollSendingStopCode::ConsentMissing)
            });
        }
    }
    Ok(stops)
}

fn without_contract(payslip: &Payslip) -> bool {
    payslip.warnings.iter().any(|code| code == "NO_CONTRACT")
}

/// (the last day of the last contract, not a Saudi) of everybody among `employees` whose contracts all ended
/// before `from`.
async fn contracts_over(
    tx: &mut TenantTx,
    employees: &[Uuid],
    from: NaiveDate,
) -> Result<HashMap<Uuid, (NaiveDate, bool)>, AppError> {
    if employees.is_empty() {
        return Ok(HashMap::new());
    }
    let ended = people::payroll::contracts_ended_before(tx, employees, from).await?;
    let people = people::payroll::row_facts(tx, employees).await?;
    let foreign: HashSet<Uuid> = people
        .iter()
        .filter(|person| person.nationality != SAUDI)
        .map(|person| person.employee_id)
        .collect();
    // By last day: the last one stays.
    Ok(ended
        .into_iter()
        .map(|contract| {
            let id = contract.employee_id;
            (id, (contract.end_date, foreign.contains(&id)))
        })
        .collect())
}

fn shown(entry: &RunEntry, payslip: &Payslip) -> PayrollStopEntry {
    let amount = match (entry.amount, entry.days) {
        (Some(amount), _) => amount.halalas(),
        (None, Some(days)) => part_of_the_days(payslip, days),
        (None, None) => 0,
    };
    PayrollStopEntry {
        entry_id: entry.id,
        code: entry.code.clone(),
        name_ar: entry.name_ar.clone(),
        name_en: entry.name_en.clone(),
        amount: Money::from_halalas(amount),
        days: entry.days,
        can_split: entry.days.map_or(amount > 1, |days| days > 1),
        can_move: true,
    }
}

/// The share of `days` in the one line of all days taken off by hand.
fn part_of_the_days(payslip: &Payslip, days: i32) -> i64 {
    let line = payslip
        .lines
        .iter()
        .find(|line| line.kind == LineKind::Deduction && line.code == WORK_DAYS_DEDUCTED);
    line.map_or(0, |line| {
        let all = line.quantity.unwrap_or(0);
        crate::calc::mul_div(
            i128::from(line.amount),
            i128::from(days),
            i128::from(all.max(i64::from(days))),
        )
    })
}

/// 409 `run: SENDING_STOPPED` with one `employee:<code>` detail per reason while somebody stops `run`.
pub(crate) async fn refuse_stopped(tx: &mut TenantTx, run: &PayrollRun) -> Result<(), AppError> {
    let payslips = payslips_of(tx, run.id, None).await?;
    let stops = stops_of(tx, run.period_start.as_naive(), &payslips).await?;
    if stops.is_empty() {
        return Ok(());
    }
    let mut error = conflict(
        "This run cannot be sent yet: the law does not allow what it does to some employees. See who and why, and repair it first.",
        "run",
        SENDING_STOPPED,
    );
    error.details.extend(details(&stops));
    Err(error)
}

fn details(stops: &[Stop]) -> impl Iterator<Item = kernel::FieldError> {
    stops
        .iter()
        .map(|stop| field_error(format!("employee:{}", stop.employee_code), stop.code.code()))
}

/// 409 `run: DEDUCTIONS_OVER_HALF` when an approved run takes more from somebody than is allowed now: a court
/// decision was ended since. A run sent before T-0229 carries no limit and is left as it was approved.
pub(crate) async fn over_half_at_the_lock(
    tx: &mut TenantTx,
    run: &PayrollRun,
) -> Result<Option<AppError>, AppError> {
    let payslips = payslips_of(tx, run.id, None).await?;
    let mut stops = stops_of(tx, run.period_start.as_naive(), &payslips).await?;
    stops.retain(|stop| stop.code == PayrollSendingStopCode::DeductionsOverHalf);
    if stops.is_empty() {
        return Ok(None);
    }
    let mut error = conflict(
        "More than half of the wage due is deducted from some employees, and no court decision allows it any more. The run is back to CALCULATED.",
        "run",
        PayrollSendingStopCode::DeductionsOverHalf.code(),
    );
    error.details.extend(details(&stops));
    Ok(Some(error))
}
