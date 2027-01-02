//! A payroll month before and around its run (card T-0202).
//!
//! [`check`] names everyone whose salary would not be paid, or not rightly, with the place to repair
//! it. It has no rule of its own about pay: it runs the calculation itself in a transaction that is
//! always rolled back and reads the payslips, so it warns exactly as the calculation does. The bank
//! file's rule is [`crate::wps::skip_reasons`]. Nothing stays: no run, no payslip, no held
//! installment, no notification. While it runs it holds the rows a calculation holds. A run that was
//! sent is not calculated: its own payslips are read. What stops the sending is [`crate::sending`]'s word.
//!
//! [`state`] reads the steps of the month and whom each waits for; it calculates nothing.
//!
//! Both show the run of the DEFAULT pay group of the legal entity (T-0250). So that another group's month is not
//! forgotten behind it, both name the groups that have somebody placed for a month up to the asked one and never ran
//! it (`unrun_pay_group_months`, q852-6, [`crate::pay_groups::unrun_months`]).
//!
//! T-0150 stops the approval with the same [`check`]; it must not build a second one.

use std::collections::{BTreeSet, HashMap};

use access::Caller;
use alerts::recipients::Holders;
use attendance::sheet::SheetOf;
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, EmployeeRef, Timestamp};
use serde::Serialize;
use tenancy::settings::SheetAttendanceSource;
use uuid::Uuid;

use crate::attendance_difference;
use crate::attendance_month::{
    ATTENDANCE_LEFT_OUT, ATTENDANCE_NOT_CONFIRMED, ATTENDANCE_SOURCE_CHANGED, source_of_month,
};
use crate::deduction_limit::NEEDS_CONSENT;
use crate::group_rights::{GroupRight, GroupRole, managers_with};
use crate::late_unpaid_leave::{self, LateUnpaidLeaveSum};
use crate::open_differences::{self, OpenAttendanceDifference, OpenDifferenceSum};
use crate::pay_groups::PayGroupUnrunMonth;
use crate::payslips::{Payslip, payslips_of};
use crate::runs::{PayrollRun, RunStatus, calculate_in, insert_run, lock_status, run_of_month};
use crate::sending::{PayrollSendingStopCode, SAUDI, Stop, stops_of};
use crate::wps::{SkipReason, skip_reasons};
use crate::{Payroll, RUN_LOCK, RUN_MANAGE, RUN_READ, invalid, query_failed};
use people::payroll_details::SalaryDestination;

/// The calculation's warning for deductions above the pay; here it is also why nothing is paid.
const NET_NEGATIVE: &str = "NET_NEGATIVE";
/// The calculation's warning for typed deductions above half of the wage due.
const OVER_HALF: &str = "MANUAL_DEDUCTIONS_OVER_HALF_WAGE";
const CONTRACT_ENDED: &str = "CONTRACT_ENDED";
/// The most people named per step of [`state`].
const MAX_NAMED: usize = 10;

/// What a reason does to the salary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PayrollCheckEffect {
    /// He is not paid, or the bank file leaves him out.
    Stops,
    /// He is paid, but the amount may be wrong or still change.
    Changes,
}

/// Where a reason is repaired.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PayrollCheckPlace {
    /// The contracts of the employee.
    Contract,
    /// The bank account of the employee.
    BankAccount,
    /// The identity number of the employee.
    Identity,
    /// `record_id` = the leave request.
    LeaveRequest,
    /// `record_id` = the attendance correction.
    AttendanceCorrection,
    /// `record_id` = the loan.
    Loan,
    /// The employee's attendance of the month.
    Attendance,
    /// The payroll run: its entries and the payslip.
    Run,
}

/// One thing that stops or spoils a salary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollCheckReason {
    /// NO_CONTRACT (none covers the month), CONTRACT_ENDED (the last one ended before it, on `until`),
    /// NO_IBAN, MISSING_ACCOUNT (a payroll card or foreign account without its number or bank), CASH_NOT_EXEMPT (paid in
    /// cash without the company's recorded exemption), NO_ID_NUMBER, NET_NEGATIVE, NET_ZERO (nothing to pay), CONTRACT_ENDS_IN_MONTH (on `until`, he stays
    /// employed, and the calculation still pays the days after it), LEAVE_WAITING, CORRECTION_WAITING,
    /// LOAN_NOT_PAID_OUT (an installment is due, but the payment of the loan is not recorded, so nothing is
    /// deducted), LOAN_CHANGE_WAITING, CONSENT_MISSING (an amount typed as overpaid before has no date of written
    /// consent; `record_id` is null, the entries are in `/v1/payroll/runs/{run_id}/sending-stops`); and every other code of `Payslip.warnings` that is about one person.
    pub code: String,
    pub effect: PayrollCheckEffect,
    pub place: PayrollCheckPlace,
    /// The record to open; null when `place` is about the employee or the run.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub record_id: Option<Uuid>,
    /// The approval request that waits; null when nothing is waiting in approvals.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub approval_request_id: Option<Uuid>,
    /// First day of a waiting leave; the day of a waiting correction.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub from: Option<CivilDate>,
    /// Last day of a waiting leave; the day of a waiting correction; the last day of a contract.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub until: Option<CivilDate>,
    /// The run of the month cannot be sent for approval before this is repaired (T-0229): CONTRACT_ENDED,
    /// MANUAL_DEDUCTIONS_OVER_HALF_WAGE without a court decision, CONSENT_MISSING.
    #[serde(default)]
    pub blocks_sending: bool,
    /// CONTRACT_ENDED of somebody who is not a Saudi: Art. 37 applies to the renewal, and HR decides.
    #[serde(default)]
    pub article_37: bool,
}

/// One person with everything found about him.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollCheckPerson {
    pub employee: EmployeeRef,
    /// What stops the run first, then what stops the salary. Never empty.
    pub reasons: Vec<PayrollCheckReason>,
}

/// What stops or spoils a salary of one legal entity and month, as of now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollMonthCheck {
    pub legal_entity_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
    /// The run of the month; null when nobody created it yet.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub run_id: Option<Uuid>,
    /// From REVIEWED on, the calculation's warnings are those of the stored payslips.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub run_status: Option<RunStatus>,
    /// Everyone the run covers.
    pub employee_count: i64,
    /// People with at least one reason that STOPS the salary.
    pub stopped_count: i64,
    /// About the whole month, not a person: ATTENDANCE_PARTIAL (days of the month are not over),
    /// NO_ATTENDANCE_RECORDED (nobody has a punch, so attendance changes no pay).
    pub month_notes: Vec<String>,
    /// Those who stop the run from being sent first, then by employee code; empty = nothing found, the month can
    /// start.
    pub items: Vec<PayrollCheckPerson>,
    /// Attendance differences of earlier months that no locked salary has paid or taken, whatever month they wait
    /// for, also of people this run does not cover; the oldest day first. Left out: those that HR added to exactly
    /// this month and that its run has (T-0231).
    #[serde(default)]
    pub open_differences: Vec<OpenAttendanceDifference>,
    /// The sums of `open_differences`.
    #[serde(default)]
    pub open_differences_sum: OpenDifferenceSum,
    /// Locked payslips of earlier months of this legal entity that took another unpaid leave than is right today and that nobody answered
    /// (T-0294): `/v1/payroll/late-unpaid-leave`. They stop nothing. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub late_unpaid_leave: LateUnpaidLeaveSum,
    /// `run_id` is the run of the default pay group only. These are the pay groups of the legal entity that have
    /// somebody placed for a month up to this one and never ran it (T-0250, q852-6): nobody pays those people for it
    /// until the group runs or skips that month. Empty for a legal entity without placed people.
    #[serde(default)]
    pub unrun_pay_group_months: Vec<PayGroupUnrunMonth>,
}

/// Needs `payroll.run.read`. 400 bad month; 404 unknown legal entity. Says that a bank account or an
/// identity number is missing, never the number. Keeps nothing.
pub async fn check(
    module: &Payroll,
    caller: &Caller<'_>,
    legal_entity_id: Uuid,
    month: &str,
) -> Result<PayrollMonthCheck, AppError> {
    let (mut tx, (from, to)) = open(module, caller, legal_entity_id, month).await?;
    // Before the calculation below: it may make a run of this month that is rolled back again.
    let unrun_pay_group_months =
        crate::pay_groups::unrun_months(&mut tx, legal_entity_id, from).await?;
    let (run, payslips) =
        payslips_now(module, &mut tx, caller, legal_entity_id, (from, to)).await?;
    let ids: Vec<Uuid> = payslips.iter().map(|p| p.employee_id).collect();
    let mut found = salary_reasons(&mut tx, legal_entity_id, (from, to), &payslips).await?;
    if run.as_ref().is_none_or(|run| run.status.is_open()) {
        for stop in stops_of(&mut tx, from, &payslips).await? {
            block(found.entry(stop.employee).or_default(), &stop);
        }
    }
    for request in waiting_requests(module, &mut tx, &ids, from, to).await? {
        found
            .entry(request.employee_id)
            .or_default()
            .push(request.reason);
    }
    let unpaid = loans::payroll::due_not_paid_out(&mut tx, &ids, from).await?;
    let carriers: Vec<Uuid> = unpaid.iter().filter_map(|row| row.2).collect();
    let locked = locked_before(&mut tx, &carriers, from).await?;
    for (employee, loan, run) in unpaid {
        // A run that is not locked yet, or the run of this month, still pays it out.
        if run.is_some_and(|run| !locked.contains(&run)) {
            continue;
        }
        let mut reason = changes("LOAN_NOT_PAID_OUT", PayrollCheckPlace::Loan);
        reason.record_id = Some(loan);
        found.entry(employee).or_default().push(reason);
    }
    let of_month = (legal_entity_id, from);
    // Boxed: it prices days with the calculation.
    let open_differences = Box::pin(open_differences::before_run(
        module,
        &mut tx,
        of_month,
        run.is_some(),
    ))
    .await?;

    let late_unpaid_leave =
        Box::pin(late_unpaid_leave::before_run(module, &mut tx, of_month)).await?;

    let with_reasons: Vec<Uuid> = found.keys().copied().collect();
    let mut names = module
        .attendance
        .approvals
        .org
        .names(&mut tx, &with_reasons)
        .await?;
    tx.rollback().await?;

    let mut items = Vec::with_capacity(found.len());
    for id in &ids {
        let Some(mut reasons) = found.remove(id) else {
            continue;
        };
        reasons.sort_by_key(|reason| (!reason.blocks_sending, reason.effect));
        items.push(PayrollCheckPerson {
            employee: names.remove(id).ok_or_else(AppError::internal)?,
            reasons,
        });
    }
    items.sort_by_key(|person: &PayrollCheckPerson| !person.reasons[0].blocks_sending);
    let stops = |p: &&PayrollCheckPerson| p.reasons[0].effect == PayrollCheckEffect::Stops;
    let month_notes: BTreeSet<&String> = payslips
        .iter()
        .flat_map(|p| &p.warnings)
        .filter(|code| is_about_the_month(code))
        .collect();
    Ok(PayrollMonthCheck {
        legal_entity_id,
        month: month.to_owned(),
        run_id: run.as_ref().map(|run| run.id),
        run_status: run.as_ref().map(|run| run.status),
        employee_count: count(payslips.len()),
        stopped_count: count(items.iter().filter(stops).count()),
        month_notes: month_notes.into_iter().cloned().collect(),
        items,
        open_differences_sum: OpenDifferenceSum::of(&open_differences),
        open_differences,
        late_unpaid_leave,
        unrun_pay_group_months,
    })
}

/// The caller's transaction with the right checked, and the first and last day of the month.
async fn open(
    module: &Payroll,
    caller: &Caller<'_>,
    legal_entity_id: Uuid,
    month: &str,
) -> Result<(TenantTx, (NaiveDate, NaiveDate)), AppError> {
    let days =
        attendance::report::parse_month(month).ok_or_else(|| invalid("month", "INVALID_FORMAT"))?;
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_READ).await?;
    tenancy::legal_entities::payroll_header(&mut tx, legal_entity_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    Ok((tx, days))
}

/// The run as it is stored, and the payslips a calculation gives now. Writes: the caller rolls back.
async fn payslips_now(
    module: &Payroll,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    legal_entity_id: Uuid,
    days: (NaiveDate, NaiveDate),
) -> Result<(Option<PayrollRun>, Vec<Payslip>), AppError> {
    let mut stored = run_of_month(tx, legal_entity_id, days.0).await?;
    if stored.is_none() {
        let by = caller.principal.membership_id;
        let group = crate::pay_groups::default_group(tx, legal_entity_id).await?;
        if let Some(id) = insert_run(tx, legal_entity_id, group, days, Some(by)).await? {
            // Boxed: the calculation is a large future.
            Box::pin(calculate_in(module, tx, id)).await?;
            return Ok((None, payslips_of(tx, id, None).await?));
        }
        // Somebody created it in between.
        stored = run_of_month(tx, legal_entity_id, days.0).await?;
    }
    let mut run = stored.ok_or_else(AppError::internal)?;
    if run.status.is_open() {
        run = lock_status(tx, run.id).await?;
    }
    if run.status.is_open() {
        Box::pin(calculate_in(module, tx, run.id)).await?;
    }
    let payslips = payslips_of(tx, run.id, None).await?;
    Ok((Some(run), payslips))
}

/// What the payslips, the contracts and the bank file's rule say about each person.
async fn salary_reasons(
    tx: &mut TenantTx,
    legal_entity_id: Uuid,
    (from, to): (NaiveDate, NaiveDate),
    payslips: &[Payslip],
) -> Result<HashMap<Uuid, Vec<PayrollCheckReason>>, AppError> {
    let ids: Vec<Uuid> = payslips.iter().map(|p| p.employee_id).collect();
    let people: HashMap<Uuid, _> =
        people::payroll::employees_for_period(tx, legal_entity_id, from, to, None)
            .await?
            .into_iter()
            .map(|person| (person.id, person))
            .collect();
    let ended = people::payroll::contracts_ended_before(tx, &ids, to).await?;
    let bank = people::payroll::bank_facts(tx, &ids).await?;
    let cash_exempt = tenancy::settings::pays_wages_in_cash(tx).await?;
    let mut found: HashMap<Uuid, Vec<PayrollCheckReason>> = HashMap::new();
    for payslip in payslips {
        let mut reasons = Vec::new();
        let has_contract = !payslip.warnings.iter().any(|w| w == "NO_CONTRACT");
        if has_contract {
            let person = people.get(&payslip.employee_id);
            let paying = person.and_then(|p| p.contract).map(|c| c.contract_id);
            let last_day = person.and_then(|p| p.end_date).map_or(to, |d| d.min(to));
            let end = ended
                .iter()
                .find(|c| Some(c.contract_id) == paying && c.end_date < last_day);
            if let Some(end) = end {
                let mut reason = changes("CONTRACT_ENDS_IN_MONTH", PayrollCheckPlace::Contract);
                reason.until = Some(CivilDate::from_naive(end.end_date));
                reasons.push(reason);
            }
        } else {
            let last = ended_before(&ended, payslip.employee_id, from);
            let code = last.map_or("NO_CONTRACT", |_| CONTRACT_ENDED);
            let mut reason = stops(code, PayrollCheckPlace::Contract);
            let person = people.get(&payslip.employee_id);
            reason.article_37 = last.is_some() && person.is_some_and(|p| p.nationality != SAUDI);
            reason.until = last.map(|c| CivilDate::from_naive(c.end_date));
            reasons.push(reason);
        }
        let facts = bank.get(&payslip.employee_id);
        for skipped in skip_reasons(
            payslip.net_amount,
            facts.map_or(SalaryDestination::BankAccountKsa, |f| f.destination),
            facts.is_some_and(|f| f.account_complete),
            facts.is_some_and(|f| f.has_id_number),
        ) {
            reasons.extend(match skipped {
                SkipReason::NoIban => Some(stops("NO_IBAN", PayrollCheckPlace::BankAccount)),
                // A payroll card or a foreign account without its number or bank (T-0244 S8).
                SkipReason::MissingAccount => {
                    Some(stops("MISSING_ACCOUNT", PayrollCheckPlace::BankAccount))
                }
                SkipReason::NoIdNumber => Some(stops("NO_ID_NUMBER", PayrollCheckPlace::Identity)),
                // Paid in cash with the company's exemption: a way of paying, not a fault.
                // d788-3: cash only while the company's exemption is recorded.
                SkipReason::Cash => {
                    (!cash_exempt).then(|| stops("CASH_NOT_EXEMPT", PayrollCheckPlace::BankAccount))
                }
                // Only after the lock, or only from the payslip lines; [`skip_reasons`] never says them.
                SkipReason::AlreadyPaid
                | SkipReason::WithLaterSalary
                | SkipReason::InTransfer
                | SkipReason::SplitMismatch => None,
                // Without a contract there is nothing to pay anyway.
                SkipReason::NetNotPositive => has_contract
                    .then(|| stops(net_code(payslip.net_amount), PayrollCheckPlace::Run)),
            });
        }
        reasons.extend(payslip.warnings.iter().filter_map(|w| of_warning(w)));
        if !reasons.is_empty() {
            found.insert(payslip.employee_id, reasons);
        }
    }
    Ok(found)
}

/// The contract that ended last before the month `from` starts, of someone whom no contract covers in it: then the
/// reason is CONTRACT_ENDED, else NO_CONTRACT. Also what a calculated run stores ([`crate::exclusions`]).
pub(crate) fn ended_before(
    ended: &[people::payroll::ContractEnd],
    employee: Uuid,
    from: NaiveDate,
) -> Option<&people::payroll::ContractEnd> {
    ended
        .iter()
        .rfind(|c| c.employee_id == employee && c.end_date < from)
}

/// NET_NEGATIVE or NET_ZERO for a net pay that is not above zero ([`SkipReason::NetNotPositive`]).
pub(crate) fn net_code(net: kernel::Money) -> &'static str {
    if net.halalas() < 0 {
        NET_NEGATIVE
    } else {
        "NET_ZERO"
    }
}

/// Marks the reason that stops the run, or adds it (T-0229).
fn block(reasons: &mut Vec<PayrollCheckReason>, stop: &Stop) {
    let (code, place) = match stop.code {
        PayrollSendingStopCode::ContractEnded => (CONTRACT_ENDED, PayrollCheckPlace::Contract),
        PayrollSendingStopCode::DeductionsOverHalf => (OVER_HALF, PayrollCheckPlace::Run),
        PayrollSendingStopCode::ConsentMissing | PayrollSendingStopCode::FormulaStopped => {
            (stop.code.code(), PayrollCheckPlace::Run)
        }
    };
    match reasons.iter_mut().find(|reason| reason.code == code) {
        Some(reason) => {
            reason.effect = PayrollCheckEffect::Stops;
            reason.blocks_sending = true;
        }
        None => reasons.push(PayrollCheckReason {
            blocks_sending: true,
            article_37: stop.article_37,
            ..stops(code, place)
        }),
    }
}

/// A warning of the calculation as a reason. None: it is about the month, or it has its own reason above.
fn of_warning(code: &str) -> Option<PayrollCheckReason> {
    if matches!(code, "NO_CONTRACT" | NET_NEGATIVE) || is_about_the_month(code) {
        return None;
    }
    Some(match code {
        "ATTENDANCE_NOT_PRICED"
        | ATTENDANCE_LEFT_OUT
        | attendance_difference::NOT_PAID
        | crate::windows::DAYS_NOT_COUNTED
        | crate::windows::OVER_SALARY
        | NEEDS_CONSENT => changes(code, PayrollCheckPlace::Attendance),
        // A code this list does not know is shown, never dropped.
        _ => changes(code, PayrollCheckPlace::Run),
    })
}

fn is_about_the_month(code: &str) -> bool {
    matches!(
        code,
        "ATTENDANCE_PARTIAL"
            | "NO_ATTENDANCE_RECORDED"
            | ATTENDANCE_NOT_CONFIRMED
            | ATTENDANCE_SOURCE_CHANGED
    )
}

fn stops(code: &str, place: PayrollCheckPlace) -> PayrollCheckReason {
    PayrollCheckReason {
        effect: PayrollCheckEffect::Stops,
        ..changes(code, place)
    }
}

fn changes(code: &str, place: PayrollCheckPlace) -> PayrollCheckReason {
    PayrollCheckReason {
        code: code.to_owned(),
        effect: PayrollCheckEffect::Changes,
        place,
        record_id: None,
        approval_request_id: None,
        from: None,
        until: None,
        blocks_sending: false,
        article_37: false,
    }
}

/// A request whose decision can change the pay of the month.
pub(crate) struct WaitingRequest {
    pub(crate) employee_id: Uuid,
    reason: PayrollCheckReason,
}

/// Leave, attendance corrections and loan changes of `employees` that wait and touch the month.
pub(crate) async fn waiting_requests(
    module: &Payroll,
    tx: &mut TenantTx,
    employees: &[Uuid],
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<WaitingRequest>, AppError> {
    let calendar = module.attendance.calendar.clone();
    let leaves = calendar.pending_leave(tx, employees, from, to).await?;
    let corrections = attendance::corrections::waiting(tx, employees, from, to).await?;
    let loan_changes = loans::payroll::waiting_changes(tx, employees, from).await?;
    let day = |date| Some(CivilDate::from_naive(date));
    let leaves = leaves.into_iter().map(|leave| WaitingRequest {
        employee_id: leave.employee_id,
        reason: PayrollCheckReason {
            record_id: Some(leave.id),
            approval_request_id: leave.approval_request_id,
            from: day(leave.start),
            until: day(leave.end),
            ..changes("LEAVE_WAITING", PayrollCheckPlace::LeaveRequest)
        },
    });
    let corrections = corrections.into_iter().map(|correction| WaitingRequest {
        employee_id: correction.employee_id,
        reason: PayrollCheckReason {
            record_id: Some(correction.id),
            approval_request_id: correction.approval_request_id,
            from: day(correction.work_date),
            until: day(correction.work_date),
            ..changes(
                "CORRECTION_WAITING",
                PayrollCheckPlace::AttendanceCorrection,
            )
        },
    });
    let loan_changes = loan_changes.into_iter().map(|change| WaitingRequest {
        employee_id: change.employee_id,
        reason: PayrollCheckReason {
            record_id: Some(change.loan_id),
            approval_request_id: change.approval_request_id,
            ..changes("LOAN_CHANGE_WAITING", PayrollCheckPlace::Loan)
        },
    });
    Ok(leaves.chain(corrections).chain(loan_changes).collect())
}

fn count(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

// --- the state of the month -----------------------------------------------------------------------

/// The steps of a payroll month, in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PayrollMonthStepCode {
    /// The attendance sheet of the month is confirmed.
    Attendance,
    /// No leave, attendance correction or loan change that touches the month waits.
    Requests,
    /// The run is calculated and nothing asks for a new calculation.
    Calculate,
    /// The run was sent for approval.
    Send,
    Approve,
    Lock,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PayrollMonthStepState {
    Done,
    /// The one thing to do now.
    Now,
    /// Its turn comes later.
    Later,
    /// The run was sent without it.
    Passed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollMonthStep {
    pub step: PayrollMonthStepCode,
    pub state: PayrollMonthStepState,
    /// False: the server lets the run go on without this step.
    pub required: bool,
    /// Null when it is not done, and always for REQUESTS.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub done_at: Option<Timestamp>,
    /// REQUESTS: how many wait. 0 for the other steps.
    pub waiting_count: i64,
    /// Who can do it: the approvers of what waits, else those who hold the right. By employee code, at
    /// most 10. Empty when it is done or passed, when the approver is not known before the run is sent,
    /// and for users without an employee record.
    pub waits_for: Vec<EmployeeRef>,
    /// All of them, also those not named in `waits_for`.
    pub waits_for_count: i64,
    /// The caller is one of them.
    pub waits_for_you: bool,
}

/// Where the payroll month of one legal entity stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollMonthState {
    pub legal_entity_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
    /// The last day of the month is over.
    pub month_over: bool,
    /// Null when nobody created it yet.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub run: Option<PayrollRun>,
    /// The step with state NOW; null when the run is locked.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub next_step: Option<PayrollMonthStepCode>,
    /// All six, in order.
    pub steps: Vec<PayrollMonthStep>,
    /// `run` and the steps are of the default pay group only. These are the pay groups of the legal entity that have
    /// somebody placed for a month up to this one and never ran it (T-0250, q852-6). Empty for a legal entity without
    /// placed people.
    #[serde(default)]
    pub unrun_pay_group_months: Vec<PayGroupUnrunMonth>,
}

/// Needs `payroll.run.read`. 400 bad month; 404 unknown legal entity. Read only.
pub async fn state(
    module: &Payroll,
    caller: &Caller<'_>,
    legal_entity_id: Uuid,
    month: &str,
) -> Result<PayrollMonthState, AppError> {
    let (mut tx, (from, to)) = open(module, caller, legal_entity_id, month).await?;
    let run = run_of_month(&mut tx, legal_entity_id, from).await?;
    let employees: Vec<Uuid> =
        people::payroll::employees_for_period(&mut tx, legal_entity_id, from, to, None)
            .await?
            .into_iter()
            .map(|person| person.id)
            .collect();
    let requests = waiting_requests(module, &mut tx, &employees, from, to).await?;
    let group = crate::pay_groups::default_group(&mut tx, legal_entity_id).await?;
    let sheet = crate::sheet_places::sheet_of(&mut tx, (legal_entity_id, group), from).await?;
    let confirmed = attendance::sheet::confirmed_at(&mut tx, sheet, from).await?;
    let sheet_required =
        source_of_month(&mut tx, group, from).await? == SheetAttendanceSource::ConfirmedSheet;
    let mut steps = steps_of(
        run.as_ref(),
        sheet_required,
        confirmed,
        count(requests.len()),
    );

    let mut who = WhoCan::of(module, &mut tx, &[sheet]).await?;
    who.set_requests(&requests, |_| Some(group));
    let turns = [Turn {
        steps: &mut steps,
        sheet,
        pay_group_id: group,
        run: run.as_ref(),
    }];
    say_who(module, &mut tx, caller, &who, turns).await?;
    let unrun_pay_group_months =
        crate::pay_groups::unrun_months(&mut tx, legal_entity_id, from).await?;
    tx.commit().await?;

    Ok(PayrollMonthState {
        legal_entity_id,
        month: month.to_owned(),
        month_over: module.today() > to,
        run,
        next_step: steps
            .iter()
            .find(|step| step.state == PayrollMonthStepState::Now)
            .map(|step| step.step),
        steps,
        unrun_pay_group_months,
    })
}

/// The steps of one pay group's month, for [`say_who`] to name whom each waits for.
pub(crate) struct Turn<'a> {
    pub(crate) steps: &'a mut [PayrollMonthStep],
    /// The attendance sheet its people stand on.
    pub(crate) sheet: SheetOf,
    pub(crate) pay_group_id: Uuid,
    pub(crate) run: Option<&'a PayrollRun>,
}

/// Who can do the steps, read once however many pay groups there are.
pub(crate) struct WhoCan {
    /// Who can confirm each attendance sheet.
    confirm: HashMap<SheetOf, Vec<Uuid>>,
    /// Who calculates and sends, and who locks, the runs of the whole company.
    prepare: Vec<Uuid>,
    lock: Vec<Uuid>,
    /// The payroll managers of each group.
    managers: Vec<(Uuid, Uuid, GroupRole)>,
    /// (pay group, approval request) of what waits.
    requests: Vec<(Uuid, Uuid)>,
}

impl WhoCan {
    pub(crate) async fn of(
        module: &Payroll,
        tx: &mut TenantTx,
        sheets: &[SheetOf],
    ) -> Result<Self, AppError> {
        let time = &module.attendance;
        Ok(WhoCan {
            confirm: attendance::sheet::may_confirm_each(time, tx, sheets).await?,
            prepare: Holders::of(tx, RUN_MANAGE).await?.company_wide(),
            lock: Holders::of(tx, RUN_LOCK).await?.company_wide(),
            managers: managers_with(tx, &[GroupRight::Prepare, GroupRight::Lock]).await?,
            requests: Vec::new(),
        })
    }

    /// The requests that wait, each in the group `group_of` its person.
    pub(crate) fn set_requests(
        &mut self,
        requests: &[WaitingRequest],
        group_of: impl Fn(Uuid) -> Option<Uuid>,
    ) {
        self.requests = requests
            .iter()
            .filter_map(|request| {
                let id = request.reason.approval_request_id?;
                Some((group_of(request.employee_id)?, id))
            })
            .collect();
    }

    /// Whom one open step waits for; `deciders` by approval request.
    fn members(
        &self,
        step: PayrollMonthStepCode,
        turn: &Turn<'_>,
        deciders: &HashMap<Uuid, Vec<Uuid>>,
    ) -> BTreeSet<Uuid> {
        let with_managers = |company: &[Uuid], right: GroupRight| {
            let of_group = self
                .managers
                .iter()
                .filter(|(group, _, role)| *group == turn.pay_group_id && role.gives(right))
                .map(|(_, member, _)| *member);
            company.iter().copied().chain(of_group).collect()
        };
        match step {
            PayrollMonthStepCode::Attendance => self
                .confirm
                .get(&turn.sheet)
                .into_iter()
                .flatten()
                .copied()
                .collect(),
            PayrollMonthStepCode::Requests => self
                .requests
                .iter()
                .filter(|(group, _)| *group == turn.pay_group_id)
                .filter_map(|(_, request)| deciders.get(request))
                .flatten()
                .copied()
                .collect(),
            PayrollMonthStepCode::Calculate | PayrollMonthStepCode::Send => {
                with_managers(&self.prepare, GroupRight::Prepare)
            }
            PayrollMonthStepCode::Approve => sent_request(turn.run)
                .and_then(|id| deciders.get(&id))
                .into_iter()
                .flatten()
                .copied()
                .collect(),
            PayrollMonthStepCode::Lock => with_managers(&self.lock, GroupRight::Lock),
        }
    }
}

/// The approval request a sent run waits for.
fn sent_request(run: Option<&PayrollRun>) -> Option<Uuid> {
    run.filter(|run| run.status == RunStatus::Reviewed)
        .and_then(|run| run.approval_request_id)
}

/// Fills `waits_for` of every open step of `turns`. The number of statements does not grow with them.
pub(crate) async fn say_who<'a>(
    module: &Payroll,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    who: &WhoCan,
    turns: impl IntoIterator<Item = Turn<'a>>,
) -> Result<(), AppError> {
    let turns: Vec<Turn<'a>> = turns.into_iter().collect();
    let asked: Vec<Uuid> = who
        .requests
        .iter()
        .map(|(_, request)| *request)
        .chain(turns.iter().filter_map(|turn| sent_request(turn.run)))
        .collect();
    let deciders = approvals::requests::waiting_for(tx, &asked).await?;
    let members: Vec<Vec<BTreeSet<Uuid>>> = turns
        .iter()
        .map(|turn| {
            let of_step = |step: &PayrollMonthStep| match step.state {
                PayrollMonthStepState::Now | PayrollMonthStepState::Later => {
                    who.members(step.step, turn, &deciders)
                }
                PayrollMonthStepState::Done | PayrollMonthStepState::Passed => BTreeSet::new(),
            };
            turn.steps.iter().map(of_step).collect()
        })
        .collect();
    let everyone: BTreeSet<Uuid> = members.iter().flatten().flatten().copied().collect();
    let everyone: Vec<Uuid> = everyone.into_iter().collect();
    let org = &module.attendance.approvals.org;
    let names = org.names(tx, &everyone).await?;
    for (turn, members) in turns.into_iter().zip(members) {
        for (step, members) in turn.steps.iter_mut().zip(members) {
            step.waits_for_count = count(members.len());
            step.waits_for_you = members.contains(&caller.principal.membership_id);
            step.waits_for = members
                .iter()
                .filter_map(|id| names.get(id).cloned())
                .collect();
            step.waits_for
                .sort_by(|a, b| a.employee_code.cmp(&b.employee_code));
            step.waits_for.truncate(MAX_NAMED);
        }
    }
    Ok(())
}

/// The six steps, without the people.
pub(crate) fn steps_of(
    run: Option<&PayrollRun>,
    sheet_required: bool,
    attendance_confirmed: Option<DateTime<Utc>>,
    requests_waiting: i64,
) -> Vec<PayrollMonthStep> {
    use PayrollMonthStepCode::{Approve, Attendance, Calculate, Lock, Requests, Send};

    let status = run.map(|run| run.status);
    let sent = status.is_some_and(|status| !status.is_open());
    let calculated =
        sent || run.is_some_and(|r| r.status == RunStatus::Calculated && !r.needs_recalculation);
    let approved = matches!(status, Some(RunStatus::Approved | RunStatus::Locked));
    let at = |of: fn(&PayrollRun) -> Option<Timestamp>| run.and_then(of);
    let steps = [
        (
            Attendance,
            attendance_confirmed.is_some(),
            attendance_confirmed.map(Timestamp::from_datetime),
        ),
        (Requests, requests_waiting == 0, None),
        (Calculate, calculated, at(|run| run.calculated_at)),
        (Send, sent, at(|run| run.reviewed_at)),
        (Approve, approved, at(|run| run.approved_at)),
        (
            Lock,
            status == Some(RunStatus::Locked),
            at(|run| run.locked_at),
        ),
    ];
    let mut now_given = false;
    steps
        .into_iter()
        .map(|(step, done, done_at)| {
            // T-0149: the run is not sent before the sheet is confirmed, unless the company takes
            // attendance from elsewhere.
            let required = match step {
                Attendance => sheet_required,
                _ => step != Requests,
            };
            let state = if done {
                PayrollMonthStepState::Done
            } else if sent && matches!(step, Attendance | Requests) {
                PayrollMonthStepState::Passed
            } else if now_given {
                PayrollMonthStepState::Later
            } else {
                now_given = true;
                PayrollMonthStepState::Now
            };
            PayrollMonthStep {
                step,
                state,
                required,
                done_at: done_at.filter(|_| done),
                waiting_count: if step == Requests {
                    requests_waiting
                } else {
                    0
                },
                waits_for: Vec::new(),
                waits_for_count: 0,
                waits_for_you: false,
            }
        })
        .collect()
}

/// Those of `runs` that are locked and stand in a month before `from`: what they carry is only missing its payment.
async fn locked_before(
    tx: &mut TenantTx,
    runs: &[Uuid],
    from: NaiveDate,
) -> Result<Vec<Uuid>, AppError> {
    if runs.is_empty() {
        return Ok(Vec::new());
    }
    sqlx::query_scalar(
        "SELECT id FROM payroll_runs WHERE tenant_id = $1 AND id = ANY($2) AND status = 'LOCKED' AND period_start < $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(runs)
    .bind(from)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the locked runs that pay loans out"))
}

#[cfg(test)]
mod tests {
    use kernel::Money;

    use super::*;

    fn run(status: RunStatus, needs_recalculation: bool) -> PayrollRun {
        let at = Timestamp::from_datetime(DateTime::<Utc>::UNIX_EPOCH);
        PayrollRun {
            id: Uuid::nil(),
            legal_entity_id: Uuid::nil(),
            month: "2026-11".to_owned(),
            period_start: CivilDate::from_ymd(2026, 11, 1).unwrap(),
            period_end: CivilDate::from_ymd(2026, 11, 30).unwrap(),
            attendance_window: crate::windows::AttendanceWindow {
                from: CivilDate::from_ymd(2026, 11, 1).unwrap(),
                to: CivilDate::from_ymd(2026, 11, 30).unwrap(),
            },
            status,
            skipped_at: None,
            skip_reason: None,
            approval_request_id: None,
            employee_count: 1,
            gross_total: Money::from_halalas(0),
            deduction_total: Money::from_halalas(0),
            net_total: Money::from_halalas(0),
            employer_contribution_total: Money::from_halalas(0),
            warning_count: 0,
            needs_recalculation,
            recalculation: needs_recalculation.then_some(crate::runs::Recalculation::Needed),
            calculated_at: Some(at),
            reviewed_at: Some(at),
            approved_at: None,
            locked_at: None,
            created_at: at,
            reopen_count: 0,
            reopened_at: None,
            wps_exported_at: None,
            is_trial: false,
            payment: None,
            previous_month_skipped: None,
            pay_group_id: uuid::Uuid::nil(),
            pay_group: None,
            nobody_to_pay: false,
            day_rules: Default::default(),
            pay_date: None,
            payslips_shared_from: None,
            last_entry_file: None,
            attendance_source: None,
            unconfirmed_accepted: None,
        }
    }

    fn states(run: Option<PayrollRun>, confirmed: bool, waiting: i64) -> String {
        steps_of(
            run.as_ref(),
            true,
            confirmed.then_some(DateTime::<Utc>::UNIX_EPOCH),
            waiting,
        )
        .iter()
        .map(|step| match step.state {
            PayrollMonthStepState::Done => 'D',
            PayrollMonthStepState::Now => 'N',
            PayrollMonthStepState::Later => 'l',
            PayrollMonthStepState::Passed => 'p',
        })
        .collect()
    }

    #[test]
    fn one_step_is_next_until_the_run_is_locked() {
        use RunStatus::{Approved, Calculated, Draft, Locked, Reviewed};
        assert_eq!(states(None, false, 2), "Nlllll");
        assert_eq!(states(None, true, 2), "DNllll");
        assert_eq!(states(None, true, 0), "DDNlll");
        assert_eq!(states(Some(run(Draft, false)), true, 0), "DDNlll");
        assert_eq!(states(Some(run(Calculated, false)), true, 0), "DDDNll");
        // An entry changed: calculate again.
        assert_eq!(states(Some(run(Calculated, true)), true, 0), "DDNlll");
        // A request that came after the calculation is decided before the run is sent.
        assert_eq!(states(Some(run(Calculated, false)), true, 1), "DNDlll");
        // Sent without the attendance and with a waiting request: both are passed, not next.
        assert_eq!(states(Some(run(Reviewed, false)), false, 1), "ppDDNl");
        assert_eq!(states(Some(run(Approved, false)), true, 0), "DDDDDN");
        assert_eq!(states(Some(run(Locked, false)), false, 0), "pDDDDD");
    }

    #[test]
    fn a_step_that_is_not_done_has_no_time() {
        // Sent before and returned: the old time of sending is still on the run.
        let steps = steps_of(Some(&run(RunStatus::Calculated, false)), false, None, 0);
        assert!(steps[2].done_at.is_some());
        assert_eq!(steps[3].done_at, None);
        let required: Vec<bool> = steps.iter().map(|step| step.required).collect();
        assert_eq!(required, [false, false, true, true, true, true]);
        // T-0149: with the confirmed sheet as the source the run waits for it.
        assert!(steps_of(None, true, None, 0)[0].required);
    }

    #[test]
    fn every_warning_about_a_person_is_a_reason() {
        for code in [
            "NO_CONTRACT",
            NET_NEGATIVE,
            "ATTENDANCE_PARTIAL",
            "NO_ATTENDANCE_RECORDED",
            ATTENDANCE_NOT_CONFIRMED,
            ATTENDANCE_SOURCE_CHANGED,
        ] {
            assert_eq!(of_warning(code), None, "{code}");
        }
        let place = |code| of_warning(code).map(|reason| reason.place);
        assert_eq!(
            place("ATTENDANCE_NOT_PRICED"),
            Some(PayrollCheckPlace::Attendance)
        );
        // Also one that is added to the calculation later.
        assert_eq!(place("A_NEW_WARNING"), Some(PayrollCheckPlace::Run));
    }
}
