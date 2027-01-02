//! Is a calculated run still what its inputs say? (cards T-0217: when it is sent, T-0219: when it is
//! locked). Loans, contracts, employment dates,
//! leave, punches, penalties, custody charges, GOSI rates and company settings belong to other modules, and none of them
//! tells payroll about a change. So nothing here lists them: the run is calculated once more inside a
//! savepoint, its payslips are compared with the stored ones, and the savepoint is rolled back. What
//! the calculation reads is what is checked, also an input added later.
//!
//! A change that commits WHILE the second calculation reads would be missed by it. So whoever calls it
//! takes an [`audit::trail::mark`] before it, asks [`pay_moved_since`] as the last thing of the
//! transaction, and starts again when that says yes (T-0223).
//!
//! A run that was sent or approved is read the way it was calculated, whatever source of attendance the
//! company chose since (T-0149, [`Basis::of`]). That its attendance sheet is still the confirmed one is
//! checked before ([`crate::attendance_month`]).
//!
//! Time passing is no change: live attendance counts up to the day the stored payslips counted (a run of
//! an unfinished month already says ATTENDANCE_PARTIAL). Names and counts that move no pay are left
//! out of the comparison.

use std::collections::{BTreeMap, HashMap};

use access::Caller;
use audit::trail::{Mark, Moved};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use discipline::rules::PenaltyKind;
use kernel::{AppError, FieldError, Timestamp};
use serde_json::Value;
use uuid::Uuid;

use crate::attendance_difference;
use crate::attendance_month::Basis;
use crate::calc::{
    DAY_X100, EARLY_LEAVE, LineKind, LineUnit, SHORT_HOURS, WORK_DAYS_ADDED, days_x100_of,
    is_paid_leave,
};
use crate::item_base::MISSING_PUNCH;
use crate::payslips::{CarryReason, Payslip, payslips_of};
use crate::runs::{PayrollRun, calculate_up_to};
use crate::{Payroll, field_error, query_failed};

/// Modules whose changes never reach a payslip. Approvals: the job that applies a decision to a leave,
/// loan, correction or penalty writes the row that counts.
const NO_INPUT: [&str; 7] = [
    "approvals",
    "custody",
    "files",
    "identity",
    "letters",
    "reports",
    "tasks",
];

/// Changes inside the other modules that the calculation never reads: contact data, documents, what
/// still waits for a decision, downloads. Only a name in this list is left out, so a change nobody
/// thought of counts and costs a second look, never a wrong payslip. Whoever makes the calculation
/// read more takes its name out. The attendance sheet is missing on purpose: payroll will read it
/// (T-0149 part 3).
const NO_INPUT_ACTIONS: [&str; 75] = [
    "discipline.category.create",
    "discipline.category.delete",
    "discipline.category.update",
    "discipline.report.create",
    "discipline.report.decide",
    "discipline.report.update",
    "discipline.severity.create",
    "discipline.severity.update",
    "discipline.violation.acknowledge",
    "discipline.violation.record",
    "discipline.violation.statement",
    "discipline.violation.tell",
    "leave.request.submit",
    "loans.loan.change_request",
    "loans.loan.request",
    "loans.loan.statement",
    "payroll.calculation_setting.update",
    "payroll.entry_file.template",
    "payroll.hour_policy.create",
    "payroll.hour_policy.delete",
    "payroll.hour_policy.update",
    "payroll.outside_payment.record",
    "payroll.outside_payment.take_back",
    "payroll.pay_group.create",
    "payroll.pay_group.update",
    "payroll.pay_group.update_approval",
    "payroll.pay_group.update_managers",
    "payroll.pay_group.update_settings",
    "payroll.pay_item.create",
    "payroll.pay_item.delete",
    "payroll.pay_item.restore",
    "payroll.pay_item.update",
    "payroll.payslip.download",
    "payroll.payslip.download_many",
    "payroll.payslip.files_made",
    "payroll.payslip_correction.download",
    "payroll.run.export_summary",
    "payroll.run.export_wps",
    "payroll.run.remind_attendance",
    "payroll.run.reopen_requested",
    "payroll.ticket.submit",
    "payroll.transfer.cancel",
    "payroll.transfer.create",
    "payroll.transfer.export",
    "payroll.transfer.pay",
    "payroll.transfer.update_day",
    "payroll.trip.submit",
    "people.employee.identity_number.reveal",
    "people.employee.link_user",
    "people.employee.payroll_details.reveal",
    "people.employee_contact.update",
    "people.employee_file_update.check",
    "people.employee_file_update.export",
    "people.identity_document.create",
    "people.identity_document.delete",
    "people.identity_document.update",
    "people.org_unit.set_head",
    "people.personal.create",
    "people.personal.delete",
    "people.personal.update",
    "people.personal.view",
    "people.position.create",
    "people.position.delete",
    "people.position.update",
    "people.qualification.create",
    "people.qualification.delete",
    "people.qualification.update",
    "people.work_location.create",
    "people.work_location.set_head",
    "people.work_location.update",
    "tenancy.company_profile.update",
    "tenancy.legal_entity.payroll_iban.update",
    "time.correction.submit",
    "time.roster.export",
    "time.sheet.export",
];

/// The instants whose punches belong to a day the run counts, per employee.
type PunchSpans = HashMap<Uuid, (DateTime<Utc>, DateTime<Utc>)>;

/// Somebody typed the item of what the run carries into his settlement after the calculation: paid there, so not here too.
const SETTLED_BY_HAND: &str = "SETTLED_BY_HAND";

/// What one audited change can do to the pay of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reach {
    Nothing,
    Pay,
    /// Punches: pay only when one of them may be of a day the run counts.
    Punches {
        /// None = of several people (a file).
        employee: Option<Uuid>,
        first: DateTime<Utc>,
        last: DateTime<Utc>,
    },
}

fn reach(moved: &Moved, run: Uuid) -> Reach {
    let action = moved.action.as_str();
    // The run's own row lock keeps everybody else from changing it: what is about it, this transaction wrote.
    let own = action.starts_with("payroll.run.") && moved.entity_id == Some(run);
    if own || NO_INPUT_ACTIONS.contains(&action) {
        return Reach::Nothing;
    }
    let read = |field: &str| moved.after.as_ref().and_then(|after| after.get(field));
    let at = |field: &str| -> Option<DateTime<Utc>> {
        let at: Timestamp = serde_json::from_value(read(field)?.clone()).ok()?;
        Some(at.as_datetime())
    };
    match action {
        "time.punch.create" => {
            let employee = read("employee_id").and_then(|id| id.as_str()?.parse().ok());
            match (employee, at("punched_at")) {
                (Some(employee), Some(at)) => Reach::Punches {
                    employee: Some(employee),
                    first: at,
                    last: at,
                },
                _ => Reach::Pay,
            }
        }
        "time.punch.import" if read("imported").and_then(Value::as_i64) == Some(0) => {
            Reach::Nothing
        }
        "time.punch.import" => match (at("first_punched_at"), at("last_punched_at")) {
            (Some(first), Some(last)) => Reach::Punches {
                employee: None,
                first,
                last,
            },
            _ => Reach::Pay,
        },
        _ => Reach::Pay,
    }
}

/// Somebody who is not in the run has no span: he cannot come into it without another change that counts.
fn touches(spans: &PunchSpans, reach: Reach) -> bool {
    let Reach::Punches {
        employee,
        first,
        last,
    } = reach
    else {
        return reach == Reach::Pay;
    };
    let meets = |(from, to): &(DateTime<Utc>, DateTime<Utc>)| first < *to && last >= *from;
    match employee {
        Some(employee) => spans.get(&employee).is_some_and(meets),
        None => spans.values().any(meets),
    }
}

/// Did anybody commit a change since `mark` that may move the pay of `run`? Nothing is locked: the
/// other modules go on working while a run is checked. The last statement it runs is the look at the
/// trail, so nothing that was committed before it is missed.
pub(crate) async fn pay_moved_since(
    tx: &mut TenantTx,
    mark: &Mark,
    run: &PayrollRun,
) -> Result<bool, AppError> {
    let mut spans: Option<PunchSpans> = None;
    loop {
        let moved = audit::trail::since(tx, mark, &NO_INPUT).await?;
        let reaches: Vec<Reach> = moved
            .iter()
            .map(|moved| reach(moved, run.id))
            .filter(|reach| *reach != Reach::Nothing)
            .collect();
        if reaches.contains(&Reach::Pay) {
            return Ok(true);
        }
        if reaches.is_empty() {
            return Ok(false);
        }
        match &spans {
            Some(spans) => return Ok(reaches.iter().any(|reach| touches(spans, *reach))),
            // Reading them takes time, so the trail is read again after it. A schedule changed
            // meanwhile is a change that counts.
            None => spans = Some(punch_spans(tx, run).await?),
        }
    }
}

async fn punch_spans(tx: &mut TenantTx, run: &PayrollRun) -> Result<PunchSpans, AppError> {
    let stored = payslips_of(tx, run.id, None).await?;
    let (from, end) = run.attendance_window.days();
    // Somebody who came from a group with a cut-off is counted from an earlier day (T-0288).
    let earlier = stored.iter().filter_map(|p| {
        let window = p.facts.attendance.as_ref()?.window.as_ref()?;
        Some(window.from.as_naive())
    });
    let from = earlier.min().map_or(from, |first| first.min(from));
    let counted_to = attendance_counted_to(&stored, end).map_or(end, |day| day.min(end));
    let ids: Vec<Uuid> = stored.iter().map(|p| p.employee_id).collect();
    let people = people::directory::employee_facts_of(tx, &ids).await?;
    let mut spans = attendance::report::punch_spans(tx, &people, from, counted_to).await?;
    if stored
        .iter()
        .all(|p| p.facts.attendance_computed_to.is_none())
    {
        // Nobody had punched: the first punch of the month, on any day, brings attendance back (T-0182).
        let (first, after) = attendance::report::days_span(from, end);
        for (from, to) in spans.values_mut() {
            (*from, *to) = ((*from).min(first), (*to).max(after));
        }
    }
    Ok(spans)
}

/// Who would be paid differently by a calculation now, as `employee:<code>` details with the reason;
/// empty = the stored payslips still hold. The caller holds the run's row lock; the run is not locked.
/// Of `caller` himself it never says that a settlement pays him: he may know nothing of a draft.
/// Nothing of the second calculation stays: no payslip, no held installment, no notification.
pub(crate) async fn changed_since_calculation(
    module: &Payroll,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    run: &PayrollRun,
) -> Result<Vec<FieldError>, AppError> {
    let stored = payslips_of(tx, run.id, None).await?;
    let counted_to = attendance_counted_to(&stored, run.attendance_window.days().1);
    let basis = Basis {
        objections_on: Some(crate::custody_damage::compared_on(
            &stored,
            run.calculated_at
                .map(|at| approvals::saudi_date(at.as_datetime())),
            module.today(),
        )),
        ..Basis::of(run, &stored, counted_to)
    };
    // Before the savepoint: undoing it would let go of a lock that was taken after it, and a rate version could pass the run that is
    // sent or locked with this answer (q1116-1).
    crate::gosi::hold_rates(tx).await?;
    sqlx::query("SAVEPOINT payroll_inputs")
        .execute(&mut **tx)
        .await
        .map_err(query_failed("open the input check"))?;
    if !run.status.is_open() {
        // Only an open run takes payslips (triggers of 0020). Undone below with everything else: the
        // run stays sent or approved.
        sqlx::query(
            "UPDATE payroll_runs SET status = 'CALCULATED' WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(run.id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("open the run for the input check"))?;
    }
    // An error leaves the transaction to its caller, who drops it: that rolls everything back.
    // Boxed: the calculation is a large future inside the one that sends the run.
    Box::pin(calculate_up_to(module, tx, run.id, basis)).await?;
    let now = payslips_of(tx, run.id, None).await?;
    sqlx::query("ROLLBACK TO SAVEPOINT payroll_inputs")
        .execute(&mut **tx)
        .await
        .map_err(query_failed("undo the input check"))?;
    sqlx::query("RELEASE SAVEPOINT payroll_inputs")
        .execute(&mut **tx)
        .await
        .map_err(query_failed("close the input check"))?;
    let mut details = compare(&stored, &now);
    if !details.is_empty() {
        // The plain reason for what only another pay would be said of (q1150-1).
        let settled =
            crate::trip_pay::settled_meanwhile(tx, module.leavers.as_deref(), run).await?;
        let member = caller.principal.membership_id;
        let own = people::directory::employee_of_membership(tx, member).await?;
        let said = |p: &&Payslip| settled.contains(&p.employee_id) && own != Some(p.employee_id);
        for slip in stored.iter().filter(said) {
            let field = format!("employee:{}", slip.employee_code);
            details.retain(|one| one.field != field || one.code != "PAY_CHANGED");
            details.push(field_error(field, SETTLED_BY_HAND));
        }
    }
    Ok(details)
}

/// The last day whose attendance the stored payslips counted. None = not known (nobody had a punch
/// in an unfinished month): up to yesterday, as a new calculation does.
fn attendance_counted_to(stored: &[Payslip], period_end: NaiveDate) -> Option<NaiveDate> {
    let counted = stored
        .iter()
        .filter_map(|p| p.facts.attendance_computed_to)
        .map(|day| day.as_naive())
        .max();
    let partial = |p: &Payslip| p.warnings.iter().any(|w| w == "ATTENDANCE_PARTIAL");
    counted.or_else(|| (!stored.is_empty() && !stored.iter().any(partial)).then_some(period_end))
}

fn compare(stored: &[Payslip], now: &[Payslip]) -> Vec<FieldError> {
    let before: BTreeMap<_, _> = stored.iter().map(|p| (p.employee_id, p)).collect();
    let after: BTreeMap<_, _> = now.iter().map(|p| (p.employee_id, p)).collect();
    let detail =
        |p: &Payslip, code: &str| field_error(format!("employee:{}", p.employee_code), code);
    let mut details = Vec::new();
    for old in stored {
        match after.get(&old.employee_id) {
            Some(new) => {
                details.extend(reasons(old, new).into_iter().map(|code| detail(old, code)))
            }
            None => details.push(detail(old, "EMPLOYEE_REMOVED")),
        }
    }
    let added = now
        .iter()
        .filter(|p| !before.contains_key(&p.employee_id))
        .map(|p| detail(p, "EMPLOYEE_ADDED"));
    details.extend(added);
    details
}

/// Why the pay differs; empty when it does not. The causes are named, not what follows from them: a
/// new wage also moves the amount of an absence, the GOSI share and the room for a loan.
fn reasons(old: &Payslip, new: &Payslip) -> Vec<&'static str> {
    if pay(old) == pay(new) {
        return Vec::new();
    }
    let dates = old.employed_days != new.employed_days;
    let wage = full_wage(old)
        .zip(full_wage(new))
        .is_some_and(|(old, new)| old != new)
        || (!dates && fixed_pay(old) != fixed_pay(new));
    let days = |codes: &[&str]| quantities(old, codes) != quantities(new, codes);
    let attendance = days(&["ABSENCE", MISSING_PUNCH, "LATE", EARLY_LEAVE, SHORT_HOURS])
        || due(old, attendance_difference::is_line_code)
            != due(new, attendance_difference::is_line_code);
    let gosi = gosi_rates(old) != gosi_rates(new)
        || (!dates && !wage && due(old, is_gosi) != due(new, is_gosi));
    let mut found: Vec<&'static str> = [
        (dates, "EMPLOYMENT_DATES_CHANGED"),
        (wage, "WAGE_CHANGED"),
        (attendance, "ATTENDANCE_CHANGED"),
        (
            days(&["UNPAID_LEAVE", crate::calc::SICK_LEAVE_REDUCED]),
            "LEAVE_CHANGED",
        ),
        (due(old, is_loan) != due(new, is_loan), "LOAN_CHANGED"),
        (
            due(old, is_penalty) != due(new, is_penalty),
            "PENALTY_CHANGED",
        ),
        (
            due(old, crate::custody_damage::is_line_code)
                != due(new, crate::custody_damage::is_line_code),
            "CUSTODY_DAMAGE_CHANGED",
        ),
        (gosi, "GOSI_CHANGED"),
    ]
    .into_iter()
    .filter_map(|(changed, code)| changed.then_some(code))
    .collect();
    if found.is_empty() {
        found.push("PAY_CHANGED");
    }
    found
}

/// (kind, code, amount, quantity, rate) of a line.
type Priced<'a> = (LineKind, &'a str, i64, Option<i64>, Option<i32>);

/// (code, minutes, amount) of what is paid by hand, outside the run.
type ByHand<'a> = (&'a str, Option<i64>, i64);

/// Everything of a payslip that is pay, is to be paid by hand, or is carried to a later month; without names, in one order. The days of
/// annual leave are put back into the component they are of: a leave approved after the calculation moves no money, so a run
/// that was sent or approved stays as it is (T-0280 S7).
fn pay(p: &Payslip) -> (i32, Vec<Priced<'_>>, BTreeMap<&str, i64>, Vec<ByHand<'_>>) {
    let mut lines: Vec<Priced<'_>> = p
        .lines
        .iter()
        .filter(|l| !is_paid_leave(&l.code))
        .map(|l| {
            let leave = p.lines.iter().find(|leave| {
                is_paid_leave(&leave.code) && leave.component() == l.code && leave.kind == l.kind
            });
            let (amount, quantity) = match leave {
                Some(leave) => {
                    let days = days_x100_of(l).unwrap_or(0) + days_x100_of(leave).unwrap_or(0);
                    (l.amount + leave.amount, Some(days / DAY_X100))
                }
                None => (l.amount, l.quantity),
            };
            (l.kind, l.code.as_str(), amount, quantity, l.rate_bp)
        })
        .collect();
    lines.sort_unstable();
    let mut carried = BTreeMap::new();
    let notes = crate::custody_damage::only_waits;
    for line in p.facts.carried_forward.iter().filter(|line| !notes(line)) {
        *carried.entry(line.code.as_str()).or_default() += line.amount;
    }
    let by_hand = p.facts.outside_run.iter();
    let mut by_hand: Vec<ByHand<'_>> = by_hand
        .map(|one| (one.code.as_str(), one.minutes, one.amount))
        .collect();
    by_hand.sort_unstable();
    (p.employed_days, lines, carried, by_hand)
}

fn full_wage(p: &Payslip) -> Option<i64> {
    p.facts.employment.as_ref().map(|e| e.monthly_wage)
}

/// The wage components of the month: the earnings counted in days, beside the days by hand.
///
/// What is paid of each: a joiner's days before joining are taken off the component they belong to (T-0278 S7).
fn fixed_pay(p: &Payslip) -> BTreeMap<&str, i64> {
    let mut paid = BTreeMap::new();
    for line in p.lines.iter().filter(|l| {
        l.kind == LineKind::Earning && l.unit == Some(LineUnit::Days) && l.code != WORK_DAYS_ADDED
    }) {
        *paid.entry(line.component()).or_default() += line.amount;
    }
    paid
}

/// (code, days or minutes, the days in hundredths of a line with a half day, rate) of a counted line.
type Counted<'a> = (&'a str, Option<i64>, Option<i64>, Option<i32>);

/// Days or minutes counted for `codes`. Half a day more or less is a change too (T-0253 S2).
fn quantities<'a>(p: &'a Payslip, codes: &[&str]) -> Vec<Counted<'a>> {
    p.lines
        .iter()
        .filter(|l| codes.contains(&l.code.as_str()))
        .map(|l| (l.code.as_str(), l.quantity, l.quantity_x100, l.rate_bp))
        .collect()
}

/// What is due this month for the codes `of`, deducted or carried: a cap that moves an amount from
/// one to the other is no change of the loan or penalty itself; a penalty held back is one.
fn due(p: &Payslip, of: fn(&str) -> bool) -> BTreeMap<(&str, bool), i64> {
    let deducted = p.lines.iter().map(|l| (l.code.as_str(), false, l.amount));
    let notes = crate::custody_damage::only_waits;
    let waiting = p.facts.carried_forward.iter().filter(|line| !notes(line));
    let carried = waiting.map(|c| {
        let held_back = c.reason == CarryReason::ObjectionPending;
        (c.code.as_str(), held_back, c.amount)
    });
    let mut sums = BTreeMap::new();
    for (code, held_back, amount) in deducted.chain(carried).filter(|(code, ..)| of(code)) {
        *sums.entry((code, held_back)).or_default() += amount;
    }
    sums
}

pub(crate) fn is_penalty(code: &str) -> bool {
    code == PenaltyKind::Deduction.line_code()
        || code == PenaltyKind::Suspension.line_code()
        || code == discipline::payroll::REFUND_LINE
}

/// An installment, or the loan itself paid out with the run.
fn is_loan(code: &str) -> bool {
    loans::payroll::is_line_code(code) || code == loans::run_payout::LINE_CODE
}

fn is_gosi(code: &str) -> bool {
    code == "GOSI_EMPLOYEE" || code == "GOSI_EMPLOYER"
}

fn gosi_rates(p: &Payslip) -> Vec<(&str, Option<i32>)> {
    let lines = p.lines.iter().filter(|l| is_gosi(&l.code));
    lines.map(|l| (l.code.as_str(), l.rate_bp)).collect()
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use kernel::{CivilDate, Money};
    use serde_json::json;
    use tenancy::settings::OvertimeDayRule;

    use super::*;
    use crate::calc::{EmployeeMonth, GosiTerms, LateRule, calculate};
    use crate::payslips::{CarriedLine, PayslipFacts};
    use crate::work_days::{Employment, work_days};

    fn month() -> EmployeeMonth {
        EmployeeMonth {
            days_in_period: 30,
            employed_days: 30,
            days_before_joining: 0,
            paid_leave_x100: 0,
            earlier_pay: Vec::new(),
            days_before: Vec::new(),
            basic: 1_000_000,
            housing: 250_000,
            other: 0,
            recurring: vec![],
            by_formula: Default::default(),
            bases: Default::default(),
            days_wage: None,
            weekly_hours: 48,
            work_days_per_week: 6,
            policy_hours: None,
            absent_days: 1,
            not_worked_days: 0,
            late_minutes: 0,
            unpaid_leave_days: 0,
            days_x100: None,
            sick_reduced: vec![],
            overtime_minutes: 0,
            days_added: 0,
            days_deducted: 0,
            additions: vec![],
            deductions: vec![("LOAN_INSTALLMENT".to_owned(), 30_000)],
            gosi: Some(GosiTerms {
                employee_rate_bp: 975,
                employer_rate_bp: 1_175,
                min_wage: 150_000,
                max_wage: 4_500_000,
                commission: 0,
            }),
            late_rule: LateRule::default(),
            overtime_day: Default::default(),
            overtime_premium_bp: crate::calc::LEGAL_OVERTIME_PREMIUM_BP,
            minutes: Default::default(),
            rules: Default::default(),
            within_the_salary: false,
        }
    }

    fn slip(person: u128, month: &EmployeeMonth) -> Payslip {
        let body = calculate(month);
        let days = i32::try_from(month.employed_days).unwrap();
        let employment = Employment {
            first_day: CivilDate::from_ymd(2026, 11, 1).unwrap(),
            last_day: CivilDate::from_ymd(2026, 11, 30).unwrap(),
            monthly_wage: month.monthly_wage(),
            days_wage: month.days_wage,
            days_of_thirty: month.days_of_thirty(),
        };
        Payslip {
            id: Uuid::nil(),
            run_id: Uuid::nil(),
            employee_id: Uuid::from_u128(person),
            employee_code: format!("E{person}"),
            gosi_regime: None,
            days_in_period: 30,
            employed_days: days,
            gross_amount: Money::from_halalas(body.gross),
            deduction_amount: Money::from_halalas(body.deductions),
            net_amount: Money::from_halalas(body.net),
            employer_contribution: Money::from_halalas(body.employer),
            work_days: work_days(
                30,
                days,
                true,
                &body.lines,
                Some(&employment),
                Default::default(),
            ),
            lines: body.lines,
            facts: PayslipFacts {
                absent_days: month.absent_days,
                late_minutes: 0,
                unpaid_leave_days: 0,
                days_x100: None,
                early_leave_minutes: 0,
                short_minutes: 0,
                missing_punch_days: 0,
                overtime_minutes: 0,
                attendance_computed_to: None,
                carried_forward: vec![],
                employment: Some(employment),
                attendance: None,
                deduction_limit: None,
                sources: Vec::new(),
                component_names: Vec::new(),
                formula_stops: Vec::new(),
                insurable_wage: None,
                insurable_commission: None,
                gosi_basis: None,
                gosi_reduction: None,
                gosi_branches: Vec::new(),
                outside_run: Vec::new(),
                salary_changes: Vec::new(),
                words: 1,
            },
            warnings: vec![],
            component_names: vec![],
            payment: None,
            held_amount: None,
            social_insurance: None,
        }
    }

    fn why(change: fn(&mut EmployeeMonth)) -> Vec<&'static str> {
        let mut now = month();
        change(&mut now);
        reasons(&slip(1, &month()), &slip(1, &now))
    }

    #[test]
    fn the_cause_is_named_and_not_what_follows_from_it() {
        assert!(why(|_| {}).is_empty());
        // The GOSI share and the amount of the absence move with the wage.
        assert_eq!(why(|m| m.basic = 1_100_000), ["WAGE_CHANGED"]);
        assert_eq!(
            why(|m| m.recurring = vec![("TRANSPORT".to_owned(), 50_000)]),
            ["WAGE_CHANGED"]
        );
        assert_eq!(why(|m| m.employed_days = 20), ["EMPLOYMENT_DATES_CHANGED"]);
        assert_eq!(why(|m| m.absent_days = 0), ["ATTENDANCE_CHANGED"]);
        assert_eq!(why(|m| m.unpaid_leave_days = 2), ["LEAVE_CHANGED"]);
        assert_eq!(why(|m| m.deductions.clear()), ["LOAN_CHANGED"]);
        let penalty: fn(&mut EmployeeMonth) =
            |m| m.deductions.push(("SUSPENSION_UNPAID".to_owned(), 100));
        assert_eq!(why(penalty), ["PENALTY_CHANGED"]);
        assert_eq!(
            why(|m| m.deductions.push(("CUSTODY_DAMAGE".to_owned(), 100))),
            ["CUSTODY_DAMAGE_CHANGED"]
        );
        assert_eq!(why(|m| m.gosi = None), ["GOSI_CHANGED"]);
        // Another overtime hour (T-0218): same minutes, another amount.
        let overtime = |day| {
            let mut m = month();
            (m.weekly_hours, m.work_days_per_week) = (48, 5);
            (m.overtime_minutes, m.overtime_day) = (120, day);
            slip(1, &m)
        };
        assert_eq!(
            reasons(
                &overtime(OvertimeDayRule::Contract),
                &overtime(OvertimeDayRule::EightOrContract)
            ),
            ["PAY_CHANGED"]
        );
        assert_eq!(
            why(|m| m.additions = vec![("BONUS".to_owned(), 100)]),
            ["PAY_CHANGED"]
        );
        assert_eq!(
            why(|m| {
                m.absent_days = 0;
                m.unpaid_leave_days = 1;
            }),
            ["ATTENDANCE_CHANGED", "LEAVE_CHANGED"]
        );
    }

    /// T-0278 S7: a raise of somebody who joined in the month is a raise, whichever way the days before are shown, and the
    /// same pay is no change.
    #[test]
    fn the_days_before_joining_are_compared_with_the_pay_they_belong_to() {
        use crate::calc::{DayRules, JoinerDifference};
        for joiner_difference in [JoinerDifference::InPay, JoinerDifference::OwnLines] {
            let joined = |housing| {
                let mut input = month();
                (input.employed_days, input.days_before_joining) = (20, 10);
                input.housing = housing;
                input.recurring = vec![("TRANSPORT".to_owned(), 60_000)];
                input.rules = DayRules {
                    joiner_difference,
                    ..DayRules::default()
                };
                slip(1, &input)
            };
            let (old, raised) = (joined(250_000), joined(260_000));
            assert!(reasons(&old, &old).is_empty());
            assert_eq!(reasons(&old, &raised), ["WAGE_CHANGED"]);
            // What is paid: two thirds.
            assert_eq!(
                fixed_pay(&old),
                BTreeMap::from([
                    ("BASIC", 666_667),
                    ("HOUSING", 166_667),
                    ("TRANSPORT", 40_000)
                ])
            );
        }
    }

    /// T-0280 S7: days of annual leave shown apart move no money, so they are no change; a raise beside them is one.
    #[test]
    fn annual_leave_shown_apart_is_no_change_of_the_pay() {
        use crate::calc::{DayRules, PaidLeaveDifference};
        let with = |leave_x100, basic| {
            let mut input = month();
            (input.paid_leave_x100, input.basic) = (leave_x100, basic);
            input.rules = DayRules {
                paid_leave_difference: PaidLeaveDifference::OwnLines,
                ..DayRules::default()
            };
            slip(1, &input)
        };
        let before = with(0, 1_000_000);
        for leave_x100 in [50, 150, 1_000, 3_000] {
            let after = with(leave_x100, 1_000_000);
            assert_ne!(before.lines, after.lines);
            assert!(reasons(&before, &after).is_empty(), "{leave_x100}");
            assert!(reasons(&after, &before).is_empty(), "{leave_x100}");
            assert_eq!(fixed_pay(&before), fixed_pay(&after));
            let raised = with(leave_x100, 1_100_000);
            assert_eq!(reasons(&after, &raised), ["WAGE_CHANGED"]);
        }
    }

    /// T-0253 S2: half a day more or less is a change of the leave or of the attendance.
    #[test]
    fn half_a_day_is_a_change_too() {
        // One absent day before; now one and a half: the whole days are the same, the hundredths are not.
        assert_eq!(why(|m| m.set_days_x100(150, 0)), ["ATTENDANCE_CHANGED"]);
        assert_eq!(why(|m| m.set_days_x100(100, 50)), ["LEAVE_CHANGED"]);
        // Two halves that make the same whole day are no change.
        assert!(why(|m| m.set_days_x100(100, 0)).is_empty());
    }

    /// T-0223: what can move the pay of the run counts, and everything nobody listed.
    #[test]
    fn only_a_change_that_may_move_the_pay_counts() {
        let (run, person, stranger) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        let moved = |action: &str, entity_id: Option<Uuid>, after: Value| Moved {
            action: action.to_owned(),
            entity_id,
            after: Some(after),
        };
        for (action, entity, expected) in [
            ("people.contract.update", None, Reach::Pay),
            ("people.employee.update", None, Reach::Pay),
            ("something.new.happened", None, Reach::Pay),
            ("payroll.run.lock", Some(stranger), Reach::Pay),
            ("payroll.run.lock", Some(run), Reach::Nothing),
            ("people.personal.update", None, Reach::Nothing),
            ("leave.request.submit", None, Reach::Nothing),
            ("leave.request.decide", None, Reach::Pay),
            // The bulk employee file (T-0151): making it and checking it write nothing; saving it can change pay inputs.
            ("people.employee_file_update.export", None, Reach::Nothing),
            ("people.employee_file_update.check", None, Reach::Nothing),
            ("people.employee_file_update.commit", None, Reach::Pay),
        ] {
            assert_eq!(
                reach(&moved(action, entity, json!({})), run),
                expected,
                "{action}"
            );
        }

        let at = |day, hour| Utc.with_ymd_and_hms(2026, 12, day, hour, 0, 0).unwrap();
        let november = (
            Utc.with_ymd_and_hms(2026, 10, 31, 21, 0, 0).unwrap(),
            at(1, 1),
        );
        let spans = PunchSpans::from([(person, november)]);
        let counts =
            |action: &str, after: Value| touches(&spans, reach(&moved(action, None, after), run));
        let punch = |who: Uuid, at: DateTime<Utc>| json!({ "employee_id": who, "punched_at": Timestamp::from_datetime(at), "direction": "IN" });
        let one = "time.punch.create";
        // The device goes on recording the new month; a punch of the old one counts.
        assert!(!counts(one, punch(person, at(1, 5))));
        assert!(counts(one, punch(person, at(1, 0))));
        assert!(!counts(one, punch(stranger, at(1, 0))));
        assert!(
            counts(one, json!({ "employee_id": person })),
            "not readable"
        );
        let file = |imported: i64, first: DateTime<Utc>, last: DateTime<Utc>| {
            json!({ "imported": imported, "first_punched_at": Timestamp::from_datetime(first),
                "last_punched_at": Timestamp::from_datetime(last) })
        };
        let many = "time.punch.import";
        assert!(!counts(many, file(9, at(1, 5), at(2, 14))));
        assert!(counts(many, file(9, at(1, 0), at(2, 14))));
        assert!(
            !counts(many, file(0, at(1, 0), at(2, 14))),
            "nothing new in it"
        );
        assert!(
            counts(many, json!({ "imported": 9 })),
            "an older row without its times"
        );
    }

    /// What is paid by hand is in no line: an approved run with the old amount of it is outdated all the same.
    #[test]
    fn an_amount_outside_the_run_is_compared_too() {
        let by_hand = |code: &str, minutes, amount| crate::entry_ways::OutsideRunAmount {
            correction: None,
            code: code.to_owned(),
            name_ar: "قديم".to_owned(),
            name_en: "Old".to_owned(),
            amount,
            minutes,
            overtime: None,
            formula: None,
        };
        let with = |outside: Vec<_>| {
            let mut slip = slip(1, &month());
            slip.facts.outside_run = outside;
            slip
        };
        let overtime = by_hand("OVERTIME", Some(120), 15_868);
        let bonus = by_hand("BONUS", None, 50_000);
        let old = with(vec![overtime.clone(), bonus.clone()]);
        let found = |new: &Payslip| {
            compare(std::slice::from_ref(&old), std::slice::from_ref(new))
                .into_iter()
                .map(|changed| changed.code)
                .collect::<Vec<_>>()
        };
        // Another name or another order is no change.
        let mut named = overtime.clone();
        named.name_en = "New".to_owned();
        assert!(found(&with(vec![bonus.clone(), named])).is_empty());
        for outside in [
            vec![by_hand("OVERTIME", Some(120), 19_042), bonus.clone()],
            vec![by_hand("OVERTIME", Some(180), 15_868), bonus.clone()],
            vec![overtime.clone(), by_hand("BONUS", None, 50_001)],
            vec![overtime.clone()],
            vec![
                overtime.clone(),
                bonus.clone(),
                by_hand("ATTENDANCE_DIFFERENCE_2026_10", None, -7_083),
            ],
        ] {
            assert_eq!(found(&with(outside)), ["PAY_CHANGED"]);
        }
    }

    #[test]
    fn a_carried_amount_is_compared_too() {
        let old = slip(1, &month());
        let mut now = old.clone();
        let carried = |reason| CarriedLine {
            code: "LOAN_INSTALLMENT".to_owned(),
            amount: 30_000,
            reason,
            until: None,
        };
        now.facts.carried_forward = vec![carried(CarryReason::Art93HalfWageCap)];
        assert_eq!(reasons(&old, &now), ["LOAN_CHANGED"]);
        // A charge he may still object to, or did, is a note: nothing of it is taken by this run.
        let mut noted = old.clone();
        noted.facts.carried_forward = [CarryReason::ObjectionWindow, CarryReason::ObjectionPending]
            .map(|reason| CarriedLine {
                code: "CUSTODY_DAMAGE".to_owned(),
                ..carried(reason)
            })
            .to_vec();
        assert!(reasons(&old, &noted).is_empty());
        // Names and warnings are no pay.
        let mut named = old.clone();
        named.lines[0].name_ar = Some("اسم".to_owned());
        named.warnings = vec!["ATTENDANCE_PARTIAL".to_owned()];
        assert!(reasons(&old, &named).is_empty());
    }

    #[test]
    fn people_who_came_or_went_are_named() {
        let (one, two, three) = (slip(1, &month()), slip(2, &month()), slip(3, &month()));
        let found = compare(&[one.clone(), two.clone()], &[two, three]);
        let found: Vec<(&str, &str)> = found
            .iter()
            .map(|d| (d.field.as_str(), d.code.as_str()))
            .collect();
        assert_eq!(
            found,
            [
                ("employee:E1", "EMPLOYEE_REMOVED"),
                ("employee:E3", "EMPLOYEE_ADDED")
            ]
        );
        assert!(compare(std::slice::from_ref(&one), std::slice::from_ref(&one)).is_empty());
    }

    #[test]
    fn attendance_is_counted_to_the_same_day() {
        let end = CivilDate::from_ymd(2026, 11, 30).unwrap();
        let mut whole = slip(1, &month());
        assert_eq!(attendance_counted_to(&[], end.as_naive()), None);
        let counted = attendance_counted_to(std::slice::from_ref(&whole), end.as_naive());
        assert_eq!(counted, Some(end.as_naive()));
        whole.warnings = vec!["ATTENDANCE_PARTIAL".to_owned()];
        let counted = attendance_counted_to(std::slice::from_ref(&whole), end.as_naive());
        assert_eq!(counted, None);
        let day = CivilDate::from_ymd(2026, 11, 20).unwrap();
        whole.facts.attendance_computed_to = Some(day);
        let counted = attendance_counted_to(&[whole], end.as_naive());
        assert_eq!(counted, Some(day.as_naive()));
    }
}
