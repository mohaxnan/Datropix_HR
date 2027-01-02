//! Somebody joined in a month whose run was locked already (T-0280 S7, migration 0167). That run has no payslip of him, so the
//! first run that covers him proposes the month, and HR decides: it is paid with the next run, or he was paid otherwise.
//!
//! - **Who.** He joined in the month before the run, no run of that month has a payslip of him, and the run of the pay group and the
//!   legal entity he had then is LOCKED. One month back and no more. Another legal entity than today's owes him the month itself.
//! - **The amount** is what that run would have paid: its day rules, the formulas it kept, his days and his pay. The days of a
//!   confirmed attendance sheet count; without one nothing is taken off for attendance, and that is said
//!   ([`LateJoinerAttendance`]). Overtime and additions are entered by HR in the open run. No loan, penalty or limit, and no
//!   share of social insurance: the wage it is counted on is named.
//! - **Nothing is paid until somebody decides.** An open run with such a person says so on his payslip ([`WARNING`]).
//! - **PAY** carries the `check` of what was shown. The next run that covers him pays it on lines of its own ([`LINE_CODE`]): one
//!   for each part of his pay where that run shows the days before joining on lines of their own, else one. Once: a run that
//!   has it keeps it from every other.
//! - **PAID_OTHERWISE** has a reason, and no run pays it. It is also the answer for a month that cannot be worked out
//!   ([`LateJoinerProblem`]).
//! - **Taken back** with a reason while no sent, approved or locked run pays it; the month is proposed again.
//! - While a decision stands the locked run is not reopened ([`crate::reopen`], and a trigger): it would pay him as well.
//! - Nobody decides about his own pay. Who decided PAY does not approve the run that pays it ([`crate::stand_in`]).
//! - Lock order: the locked run, then the later open runs by id, as a correction does.

use std::collections::{HashMap, HashSet};

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Datelike, Months, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, EmployeeRef, Money, Timestamp};
use people::payroll::PayrollEmployee;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::types::Json;
use tenancy::settings::SheetAttendanceSource;
use uuid::Uuid;

use crate::attendance_month::{self, Basis, PayslipAttendance, Reading};
use crate::calc::{
    self, AttendanceMinutes, EarlierMonthPay, EmployeeMonth, JoinerDifference, LineKind, PayLine,
    calculate,
};
use crate::corrections::{SalaryPartOwed, covers, month_text, refuse_own};
use crate::group_rights::{GroupRight, on_run};
use crate::payslip_pdf::{PayslipLanguage, line_label, month_name};
use crate::payslips::{CarriedLine, CarryReason};
use crate::runs::{
    PayrollRun, RunStatus, load, lock_later_open, lock_status, mark_stale, months_of, not_open,
};
use crate::salary_preview::{SalaryDifferenceItem, parts_of};
use crate::{Payroll, conflict, field_error, invalid, query_failed};

pub const LATE_JOINER_DECIDED: Action = Action::new("payroll.late_joiner.decide");
pub const LATE_JOINER_TAKEN_BACK: Action = Action::new("payroll.late_joiner.take_back");

/// The line of a run that pays a month which was locked before the person joined.
pub const LINE_CODE: &str = "EARLIER_MONTH_PAY";
/// Warning of a payslip: he joined in the month before, whose run was locked already, and nobody decided about it.
pub const WARNING: &str = "JOINED_IN_CLOSED_MONTH";
const REASON: std::ops::RangeInclusive<usize> = 10..=300;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LateJoinerDecision {
    /// The next run that covers him pays it.
    Pay,
    /// He was paid in another way, or nothing is owed: no run pays it.
    PaidOtherwise,
}

impl LateJoinerDecision {
    fn as_db(self) -> &'static str {
        match self {
            LateJoinerDecision::Pay => "PAY",
            LateJoinerDecision::PaidOtherwise => "PAID_OTHERWISE",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        [LateJoinerDecision::Pay, LateJoinerDecision::PaidOtherwise]
            .into_iter()
            .find(|one| one.as_db() == value)
    }
}

/// What of his attendance is in the amount.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LateJoinerAttendance {
    /// The days of the confirmed attendance sheet of that month.
    Sheet,
    /// No confirmed sheet has his days: nothing is taken off for attendance.
    NoSheet,
    /// The locked run took no attendance at all.
    NotUsed,
}

impl LateJoinerAttendance {
    fn as_db(self) -> &'static str {
        match self {
            LateJoinerAttendance::Sheet => "SHEET",
            LateJoinerAttendance::NoSheet => "NO_SHEET",
            LateJoinerAttendance::NotUsed => "NOT_USED",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        use LateJoinerAttendance::{NoSheet, NotUsed, Sheet};
        [Sheet, NoSheet, NotUsed]
            .into_iter()
            .find(|one| one.as_db() == value)
    }

    fn of(source: SheetAttendanceSource, kept: Option<&PayslipAttendance>) -> Self {
        if source == SheetAttendanceSource::None {
            return LateJoinerAttendance::NotUsed;
        }
        let confirmed = kept.is_some_and(|kept| {
            !kept.left_out
                && !kept.sheets.is_empty()
                && kept.sheets.iter().all(|sheet| sheet.version_id.is_some())
        });
        if confirmed {
            LateJoinerAttendance::Sheet
        } else {
            LateJoinerAttendance::NoSheet
        }
    }
}

/// Why the month is not worked out. Only PAID_OTHERWISE can be decided then.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LateJoinerProblem {
    /// The locked run is of another legal entity: it owes him the month.
    OtherLegalEntity,
    /// No contract covers that month.
    NoContract,
    /// A formula of his pay cannot be worked out.
    FormulaStopped,
    /// Nothing is left to pay.
    NothingToPay,
}

/// A part of the amount.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LateJoinerItem {
    /// As on a payslip. BASIC and every allowance have the days before joining and the days of annual leave in them.
    pub code: String,
    /// EARNING adds to the amount, DEDUCTION takes off it.
    pub kind: LineKind,
    pub name_ar: String,
    pub name_en: String,
    /// Above 0.
    pub amount: Money,
}

/// What HR decided.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LateJoinerDecided {
    pub id: Uuid,
    pub decision: LateJoinerDecision,
    /// Of PAID_OTHERWISE; else null.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason: Option<String>,
    /// Null for a user without an employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_by: Option<EmployeeRef>,
    pub decided_at: Timestamp,
    /// The run whose payslip has it, also while it is open. Null before one is calculated, and for PAID_OTHERWISE.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub paid_in_run_id: Option<Uuid>,
    /// False once that run is sent, approved or locked.
    pub can_take_back: bool,
}

/// One person who joined in the month before the run, which was locked without him.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollLateJoiner {
    pub employee: EmployeeRef,
    pub joined_on: CivilDate,
    /// The locked run that would have paid him.
    pub closed_run_id: Uuid,
    /// `YYYY-MM`.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^\d{4}-\d{2}$"))]
    pub month: String,
    /// The days of that month he was employed. 0 with OTHER_LEGAL_ENTITY.
    pub employed_days: i64,
    /// Null when the month is not worked out.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub attendance: Option<LateJoinerAttendance>,
    /// Empty when the month is not worked out.
    pub items: Vec<LateJoinerItem>,
    /// What the locked run would have paid him, without social insurance. 0 when the month is not worked out.
    pub total: Money,
    /// The wage social insurance is counted on in that month; null without it. No share is taken: the company reports it by hand.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub insurable_wage: Option<Money>,
    /// Why PAY cannot be decided; null when it can, and once it is decided.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub problem: Option<LateJoinerProblem>,
    /// Send it back with PAY: what is paid is what is shown here. Null once it is decided, and with a `problem`.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub check: Option<String>,
    /// Null while nobody decided.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decision: Option<LateJoinerDecided>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollLateJoinerList {
    /// By the day they joined. Those nobody decided about only while the run is open; none for a trial run.
    pub items: Vec<PayrollLateJoiner>,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct LateJoinerDecisionInput {
    pub decision: LateJoinerDecision,
    /// Of PAY: the `check` that was shown (else 400 REQUIRED). Another one now: 409 `check` CHANGED.
    pub check: Option<String>,
    /// Of PAID_OTHERWISE, 10–300 characters after trimming (400 `reason` LENGTH); with PAY: 400 `reason` NOT_ALLOWED.
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct LateJoinerTakeBackInput {
    /// Why, 10–300 characters after trimming (400 `reason` LENGTH).
    pub reason: String,
}

// --- who ------------------------------------------------------------------------------------------

/// Somebody nobody decided about.
struct Candidate {
    employee: PayrollEmployee,
    closed: PayrollRun,
    other_entity: bool,
}

fn month_before(run: &PayrollRun) -> Result<NaiveDate, AppError> {
    run.period_start
        .as_naive()
        .checked_sub_months(Months::new(1))
        .ok_or_else(AppError::internal)
}

async fn candidates(tx: &mut TenantTx, run: &PayrollRun) -> Result<Vec<Candidate>, AppError> {
    if run.is_trial {
        return Ok(Vec::new());
    }
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let month = month_before(run)?;
    let joined = |day: NaiveDate| (day.year(), day.month()) == (month.year(), month.month());
    let mut people = crate::pay_groups::crew(tx, run, None).await?;
    people.retain(|one| joined(one.hire_date));
    if people.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<Uuid> = people.iter().map(|one| one.id).collect();
    let done: Vec<Uuid> = sqlx::query_scalar(
        "SELECT p.employee_id FROM payroll_payslips p \
         JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id \
         WHERE p.tenant_id = $1 AND p.employee_id = ANY($2) AND r.period_start = $3 AND NOT r.is_trial \
         UNION SELECT j.employee_id FROM payroll_late_joiners j \
         WHERE j.tenant_id = $1 AND j.employee_id = ANY($2) AND j.month_start = $3 AND j.taken_back_at IS NULL",
    )
    .bind(tenant)
    .bind(&ids)
    .bind(month)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read who has the month before"))?;
    people.retain(|one| !done.contains(&one.id));
    if people.is_empty() {
        return Ok(Vec::new());
    }
    // His legal entity and his group in that month, which may be others today.
    let end = run.period_start.as_naive().pred_opt();
    let end = end.ok_or_else(AppError::internal)?;
    let mut facts = people::directory::employees_employed_between(tx, month, end).await?;
    facts.retain(|one| people.iter().any(|person| person.id == one.id));
    let histories = people::entities::entity_histories(tx, &facts).await?;
    let homes: Vec<(Uuid, Uuid)> = histories
        .iter()
        .map(|(id, history)| (*id, history.on(end)))
        .collect();
    let defaults: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT legal_entity_id, id FROM payroll_pay_groups WHERE tenant_id = $1 AND is_default",
    )
    .bind(tenant)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the default pay groups"))?;
    let defaults = defaults.into_iter().collect();
    let groups = crate::pay_groups::groups_of_people(tx, month, &homes, &defaults).await?;
    let locked: Vec<(Uuid, Uuid, Uuid)> = sqlx::query_as(
        "SELECT id, legal_entity_id, pay_group_id FROM payroll_runs \
         WHERE tenant_id = $1 AND period_start = $2 AND status = 'LOCKED' AND NOT is_trial ORDER BY id",
    )
    .bind(tenant)
    .bind(month)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list the locked runs of the month before"))?;
    let homes: HashMap<Uuid, Uuid> = homes.into_iter().collect();
    let mut found = Vec::new();
    for employee in people {
        let (home, group) = (homes.get(&employee.id), groups.get(&employee.id));
        let his = locked
            .iter()
            .find(|(_, entity, of)| Some(entity) == home && Some(of) == group);
        let Some((id, entity, _)) = his else {
            continue;
        };
        found.push(Candidate {
            other_entity: *entity != run.legal_entity_id,
            closed: loaded(tx, *id).await?,
            employee,
        });
    }
    Ok(found)
}

/// For the calculation of `run`: those nobody decided about.
pub(crate) async fn undecided(
    tx: &mut TenantTx,
    run: &PayrollRun,
) -> Result<HashSet<Uuid>, AppError> {
    let found = candidates(tx, run).await?;
    Ok(found.into_iter().map(|one| one.employee.id).collect())
}

// --- how much -------------------------------------------------------------------------------------

/// The month as the locked run would have paid it.
#[derive(Default)]
struct Worked {
    employed_days: i64,
    attendance: Option<LateJoinerAttendance>,
    items: Vec<LateJoinerItem>,
    total: i64,
    insurable_wage: Option<i64>,
    problem: Option<LateJoinerProblem>,
}

impl Worked {
    fn not(problem: LateJoinerProblem, employed_days: i64) -> Self {
        Worked {
            employed_days,
            problem: Some(problem),
            ..Worked::default()
        }
    }
}

async fn work_out(
    module: &Payroll,
    tx: &mut TenantTx,
    one: &Candidate,
) -> Result<Worked, AppError> {
    if one.other_entity {
        return Ok(Worked::not(LateJoinerProblem::OtherLegalEntity, 0));
    }
    // A run that read attendance as it was on its day reads a confirmed sheet here: nothing else is settled.
    let source = match attendance_month::source_of_run(tx, &one.closed).await? {
        SheetAttendanceSource::None => SheetAttendanceSource::None,
        _ => SheetAttendanceSource::ConfirmedSheet,
    };
    let basis = Basis {
        counted_to: Some(one.closed.period_end.as_naive()),
        reading: Some(Reading::From(source)),
        keep_rules: true,
        ..Basis::default()
    };
    let only = Some(one.employee.id);
    // Boxed: it is the reading half of a calculation.
    let months = Box::pin(months_of(module, tx, &one.closed, &[], basis, only)).await?;
    let person = months.people.into_iter().next();
    let person = person.ok_or_else(AppError::internal)?;
    let employed_days = person.employed_days;
    let Some(month) = person.month else {
        return Ok(Worked::not(LateJoinerProblem::NoContract, employed_days));
    };
    if !person.facts.formula_stops.is_empty() {
        return Ok(Worked::not(
            LateJoinerProblem::FormulaStopped,
            employed_days,
        ));
    }
    let attendance = LateJoinerAttendance::of(source, person.facts.attendance.as_ref());
    let insurable_wage = calculate(&month).insurable_wage;
    let result = calculate(&alone(month, attendance));
    let names = crate::components::current_names(tx).await?;
    let items = items_of(&result.lines, |code| match names.get(code) {
        Some(name) => [name.name_ar.clone(), name.name_en.clone()],
        None => {
            [PayslipLanguage::Ar, PayslipLanguage::En].map(|language| line_label(code, language))
        }
    });
    Ok(Worked {
        employed_days,
        attendance: Some(attendance),
        items,
        total: result.net.max(0),
        insurable_wage,
        problem: (result.net <= 0).then_some(LateJoinerProblem::NothingToPay),
    })
}

/// The days and the pay of the month and nothing else. Without a confirmed sheet attendance takes nothing off; unpaid leave is no
/// attendance and stays.
fn alone(mut month: EmployeeMonth, attendance: LateJoinerAttendance) -> EmployeeMonth {
    month.additions.clear();
    month.deductions.clear();
    month.overtime_minutes = 0;
    month.gosi = None;
    if attendance != LateJoinerAttendance::Sheet {
        month.set_days(0, month.unpaid_leave_x100(), 0);
        month.not_worked_days = 0;
        month.late_minutes = 0;
        month.minutes = AttendanceMinutes::default();
    }
    month
}

/// One item for each part of his pay, with the lines that belong to it, and one for everything that is taken off.
fn items_of(lines: &[PayLine], name: impl Fn(&str) -> [String; 2]) -> Vec<LateJoinerItem> {
    let mut items: Vec<LateJoinerItem> = Vec::new();
    for line in lines.iter().filter(|line| line.kind != LineKind::Employer) {
        let code = line.component();
        let same = |item: &&mut LateJoinerItem| item.kind == line.kind && item.code == code;
        if let Some(item) = items.iter_mut().find(same) {
            item.amount = Money::from_halalas(item.amount.halalas() + line.amount);
            continue;
        }
        let [name_ar, name_en] = name(code);
        items.push(LateJoinerItem {
            code: code.to_owned(),
            kind: line.kind,
            name_ar,
            name_en,
            amount: Money::from_halalas(line.amount),
        });
    }
    items.retain(|item| item.amount.halalas() != 0);
    items
}

/// The parts a run pays on lines of their own. What is taken off comes off the largest.
fn parts(items: &[LateJoinerItem]) -> Vec<SalaryPartOwed> {
    let items: Vec<SalaryDifferenceItem> = items
        .iter()
        .map(|item| {
            let amount = item.amount.halalas();
            let signed = if item.kind == LineKind::Deduction {
                -amount
            } else {
                amount
            };
            SalaryDifferenceItem {
                code: item.code.clone(),
                kind: item.kind,
                name_ar: item.name_ar.clone(),
                name_en: item.name_en.clone(),
                before: Money::ZERO,
                now: item.amount,
                difference: Money::from_halalas(signed),
            }
        })
        .collect();
    parts_of(&items)
}

fn check_of(one: &Candidate, worked: &Worked) -> Result<String, AppError> {
    let shown = serde_json::to_vec(&(
        one.employee.id,
        one.employee.hire_date,
        one.closed.id,
        worked.employed_days,
        worked.attendance,
        &worked.items,
        worked.total,
        worked.insurable_wage,
    ))
    .map_err(|_| AppError::internal())?;
    let digest = ring::digest::digest(&ring::digest::SHA256, &shown);
    Ok(digest
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

// --- what a run pays ------------------------------------------------------------------------------

/// A decision PAY that no other run has.
pub(crate) struct LateJoinerPay {
    id: Uuid,
    month: String,
    amount: i64,
    parts: Vec<SalaryPartOwed>,
}

/// What `run_id` pays of it, by employee. `made_until`: when the run was sent; what was decided later belongs to the run after it. The
/// rows stay locked until the transaction ends: another run that covers the same person waits, and then sees this one's payslips.
pub(crate) async fn owed_for_run(
    tx: &mut TenantTx,
    run_id: Uuid,
    employees: &[Uuid],
    month_start: NaiveDate,
    made_until: Option<Timestamp>,
) -> Result<HashMap<Uuid, LateJoinerPay>, AppError> {
    type Row = (Uuid, Uuid, NaiveDate, i64, Json<Vec<LateJoinerItem>>);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, employee_id, month_start, amount, items FROM payroll_late_joiners \
         WHERE tenant_id = $1 AND employee_id = ANY($2) AND decision = 'PAY' AND taken_back_at IS NULL \
           AND month_start < $3 AND ($4::timestamptz IS NULL OR decided_at <= $4) \
         ORDER BY month_start DESC, id FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(month_start)
    .bind(made_until.map(|at| at.as_datetime()))
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("lock the decisions about late joiners"))?;
    if rows.is_empty() {
        return Ok(HashMap::new());
    }
    // A statement of its own: only one that begins after the lock sees what the run before us wrote.
    let ids: Vec<Uuid> = rows.iter().map(|(id, ..)| *id).collect();
    let held = holders(tx, &ids).await?;
    let mut owed = HashMap::new();
    for (id, employee, month, amount, items) in rows {
        let runs = held.get(&id).map_or(&[][..], Vec::as_slice);
        if runs.iter().any(|(run, _)| *run != run_id) {
            continue;
        }
        let pay = LateJoinerPay {
            id,
            month: month_text(month),
            amount,
            parts: parts(&items),
        };
        owed.insert(employee, pay);
    }
    Ok(owed)
}

/// The runs whose payslips have the decisions, without trial runs.
async fn holders(
    tx: &mut TenantTx,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<(Uuid, RunStatus)>>, AppError> {
    let rows: Vec<(Uuid, Uuid, String)> = sqlx::query_as(
        "SELECT DISTINCT j.id, r.id, r.status FROM payroll_late_joiners j \
         JOIN payroll_payslips p ON p.tenant_id = j.tenant_id AND p.employee_id = j.employee_id \
         JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id AND NOT r.is_trial \
         CROSS JOIN LATERAL jsonb_array_elements(p.lines) AS l(line) \
         WHERE j.tenant_id = $1 AND j.id = ANY($2) AND l.line->'earlier_month'->>'id' = j.id::text",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed(
        "read which runs pay a month before a person joined",
    ))?;
    let mut held: HashMap<Uuid, Vec<(Uuid, RunStatus)>> = HashMap::new();
    for (id, run, status) in rows {
        let status = RunStatus::from_db(&status).ok_or_else(AppError::internal)?;
        held.entry(id).or_default().push((run, status));
    }
    Ok(held)
}

impl LateJoinerPay {
    /// As the run shows the days before joining: a line for each part, or one.
    pub(crate) fn lines(&self, shown: JoinerDifference) -> Vec<PayLine> {
        let whole: i64 = self.parts.iter().map(|part| part.amount).sum();
        if shown == JoinerDifference::OwnLines && whole == self.amount {
            let parts = self.parts.iter();
            return parts
                .map(|part| self.line(Some(part), part.amount))
                .collect();
        }
        vec![self.line(None, self.amount)]
    }

    /// The line carries the month in its own name: everything that shows payslip lines shows it.
    fn line(&self, part: Option<&SalaryPartOwed>, amount: i64) -> PayLine {
        let ar = format!("أجر {}", month_name(&self.month, PayslipLanguage::Ar));
        let en = format!("Pay of {}", month_name(&self.month, PayslipLanguage::En));
        let (name_ar, name_en) = match part {
            Some(part) => (
                format!("{ar}: {}", part.name_ar),
                format!("{en}: {}", part.name_en),
            ),
            None => (ar, en),
        };
        PayLine {
            name_ar: Some(name_ar),
            name_en: Some(name_en),
            earlier_month: Some(EarlierMonthPay {
                id: self.id,
                month: self.month.clone(),
                part: part.map(|part| part.code.clone()),
            }),
            ..calc::line(LINE_CODE, LineKind::Earning, amount)
        }
    }

    /// Without a contract in the run nothing is paid, and it stays owed.
    pub(crate) fn carried(&self) -> CarriedLine {
        CarriedLine {
            code: LINE_CODE.to_owned(),
            amount: self.amount,
            reason: CarryReason::NoContract,
            until: None,
        }
    }
}

/// (employee, who decided) of every such month that `run_id` pays: it is owed again when the run is deleted (T-0226), and the
/// decider changed the amounts of the run (T-0206).
pub(crate) async fn paid_by_run(
    tx: &mut TenantTx,
    run_id: Uuid,
) -> Result<Vec<(Uuid, Uuid)>, AppError> {
    sqlx::query_as(
        "SELECT DISTINCT j.employee_id, j.decided_by_membership_id FROM payroll_payslips p \
         CROSS JOIN LATERAL jsonb_array_elements(p.lines) AS l(line) \
         JOIN payroll_late_joiners j ON j.tenant_id = p.tenant_id AND j.employee_id = p.employee_id \
              AND j.id::text = l.line->'earlier_month'->>'id' \
         WHERE p.tenant_id = $1 AND p.run_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read what a run pays of earlier months"))
}

// --- reading and deciding -------------------------------------------------------------------------

#[derive(sqlx::FromRow)]
struct Stored {
    id: Uuid,
    run_id: Uuid,
    employee_id: Uuid,
    joined_on: NaiveDate,
    decision: String,
    amount: i64,
    items: Json<Vec<LateJoinerItem>>,
    employed_days: i32,
    attendance: Option<String>,
    insurable_wage: Option<i64>,
    reason: Option<String>,
    decided_by_membership_id: Uuid,
    decided_at: DateTime<Utc>,
}

/// The standing decisions about `employees` and the month from `month`.
async fn standing(
    tx: &mut TenantTx,
    month: NaiveDate,
    employees: &[Uuid],
) -> Result<Vec<Stored>, AppError> {
    sqlx::query_as(
        "SELECT id, run_id, employee_id, joined_on, decision, amount, items, employed_days, attendance, insurable_wage, \
                reason, decided_by_membership_id, decided_at FROM payroll_late_joiners \
         WHERE tenant_id = $1 AND month_start = $2 AND employee_id = ANY($3) AND taken_back_at IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(month)
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the decisions about late joiners"))
}

async fn loaded(tx: &mut TenantTx, run_id: Uuid) -> Result<PayrollRun, AppError> {
    load(tx, run_id).await?.ok_or_else(AppError::not_found)
}

/// Needs `payroll.run.read`. Who joined in the month before the run, which was locked without him: what it would have paid, and what
/// was decided. 404 unknown run.
pub async fn list(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
) -> Result<PayrollLateJoinerList, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::View, run_id).await?;
    let run = loaded(&mut tx, run_id).await?;
    let items = list_in(module, &mut tx, &run, None).await?;
    tx.commit().await?;
    Ok(PayrollLateJoinerList { items })
}

async fn list_in(
    module: &Payroll,
    tx: &mut TenantTx,
    run: &PayrollRun,
    only: Option<Uuid>,
) -> Result<Vec<PayrollLateJoiner>, AppError> {
    if run.is_trial {
        return Ok(Vec::new());
    }
    let month_start = month_before(run)?;
    let crew = crate::pay_groups::crew(tx, run, only).await?;
    let crew: Vec<Uuid> = crew.into_iter().map(|one| one.id).collect();
    let decided = standing(tx, month_start, &crew).await?;
    let mut open = if run.status.is_open() {
        candidates(tx, run).await?
    } else {
        Vec::new()
    };
    open.retain(|one| only.is_none_or(|id| id == one.employee.id));
    let refs: Vec<Uuid> = decided
        .iter()
        .flat_map(|one| [one.employee_id, one.decided_by_membership_id])
        .chain(open.iter().map(|one| one.employee.id))
        .collect();
    let org = module.attendance.approvals.org.clone();
    let people = org.names(tx, &refs).await?;
    let person = |id: &Uuid| people.get(id).cloned().ok_or_else(AppError::internal);
    let ids: Vec<Uuid> = decided.iter().map(|one| one.id).collect();
    let held = holders(tx, &ids).await?;
    let mut items = Vec::with_capacity(decided.len() + open.len());
    for one in decided {
        let runs = held.get(&one.id).map_or(&[][..], Vec::as_slice);
        let decision = LateJoinerDecision::from_db(&one.decision).ok_or_else(AppError::internal)?;
        let attendance = one
            .attendance
            .as_deref()
            .map(|value| LateJoinerAttendance::from_db(value).ok_or_else(AppError::internal))
            .transpose()?;
        items.push(PayrollLateJoiner {
            employee: person(&one.employee_id)?,
            joined_on: CivilDate::from_naive(one.joined_on),
            closed_run_id: one.run_id,
            month: month_text(month_start),
            employed_days: i64::from(one.employed_days),
            attendance,
            items: one.items.0,
            total: Money::from_halalas(one.amount),
            insurable_wage: one.insurable_wage.map(Money::from_halalas),
            problem: None,
            check: None,
            decision: Some(LateJoinerDecided {
                id: one.id,
                decision,
                reason: one.reason,
                decided_by: people.get(&one.decided_by_membership_id).cloned(),
                decided_at: Timestamp::from_datetime(one.decided_at),
                paid_in_run_id: runs.first().map(|(run, _)| *run),
                can_take_back: runs.iter().all(|(_, status)| status.is_open()),
            }),
        });
    }
    for one in &open {
        let worked = work_out(module, tx, one).await?;
        let check = match worked.problem {
            Some(_) => None,
            None => Some(check_of(one, &worked)?),
        };
        items.push(PayrollLateJoiner {
            employee: person(&one.employee.id)?,
            joined_on: CivilDate::from_naive(one.employee.hire_date),
            closed_run_id: one.closed.id,
            month: month_text(month_start),
            employed_days: worked.employed_days,
            attendance: worked.attendance,
            items: worked.items,
            total: Money::from_halalas(worked.total),
            insurable_wage: worked.insurable_wage.map(Money::from_halalas),
            problem: worked.problem,
            check,
            decision: None,
        });
    }
    items.sort_by_key(|one| (one.joined_on.as_naive(), one.employee.employee_code.clone()));
    Ok(items)
}

fn checked_reason(reason: &str) -> Result<&str, AppError> {
    let reason = reason.trim();
    if !REASON.contains(&reason.chars().count()) {
        return Err(invalid("reason", "LENGTH"));
    }
    Ok(reason)
}

/// (`check` of PAY, reason of PAID_OTHERWISE).
fn check_input(input: &LateJoinerDecisionInput) -> Result<(Option<&str>, Option<&str>), AppError> {
    match input.decision {
        LateJoinerDecision::Pay if input.reason.is_some() => Err(invalid("reason", "NOT_ALLOWED")),
        LateJoinerDecision::Pay => match input.check.as_deref() {
            Some(check) => Ok((Some(check), None)),
            None => Err(invalid("check", "REQUIRED")),
        },
        LateJoinerDecision::PaidOtherwise => {
            let reason = checked_reason(input.reason.as_deref().unwrap_or_default())?;
            Ok((None, Some(reason)))
        }
    }
}

/// Needs `payroll.run.edit_amounts`. Decides about one person of [`list`]. 404 unknown run; 403 `employee_id` OWN_PAYSLIP; 400 see
/// [`LateJoinerDecisionInput`]; 409 `status` TRIAL_RUN / RUN_NOT_OPEN, `employee_id` NOT_A_LATE_JOINER, `decision` DECIDED (somebody
/// decided already) / CANNOT_BE_WORKED_OUT (with `problem` and its code), `check` CHANGED. Runs that are calculated and not sent are
/// marked `needs_recalculation`. Audited, without the reason.
pub async fn decide(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    (run_id, employee_id): (Uuid, Uuid),
    input: &LateJoinerDecisionInput,
) -> Result<PayrollLateJoiner, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::EditAmounts, run_id).await?;
    let (check, reason) = check_input(input)?;
    crate::trial::refuse_entries(&mut tx, run_id).await?;
    refuse_own(&mut tx, caller, employee_id).await?;
    let run = loaded(&mut tx, run_id).await?;
    let closed = find(&mut tx, &run, employee_id).await?.closed;
    lock_status(&mut tx, closed.id).await?;
    let later = lock_later_open(&mut tx, closed.period_start.as_naive()).await?;
    let run = later.iter().find(|one| one.id == run_id);
    let run = run.ok_or_else(not_open)?;
    // Again under the locks: somebody decided, or the locked run was reopened, while we waited.
    let one = find(&mut tx, run, employee_id).await?;
    if one.closed.id != closed.id {
        return Err(changed());
    }
    let worked = work_out(module, &mut tx, &one).await?;
    if let Some(check) = check {
        if let Some(problem) = worked.problem {
            return Err(not_worked_out(problem)?);
        }
        if check_of(&one, &worked)? != check {
            return Err(changed());
        }
    }
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_late_joiners (tenant_id, run_id, employee_id, month_start, joined_on, decision, amount, items, \
         employed_days, attendance, insurable_wage, reason, decided_by_membership_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(closed.id)
    .bind(employee_id)
    .bind(closed.period_start.as_naive())
    .bind(one.employee.hire_date)
    .bind(input.decision.as_db())
    .bind(worked.total)
    .bind(Json(&worked.items))
    .bind(i32::try_from(worked.employed_days).unwrap_or(0))
    .bind(worked.attendance.map(LateJoinerAttendance::as_db))
    .bind(worked.insurable_wage)
    .bind(reason)
    .bind(caller.principal.membership_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("store the decision about a late joiner"))?;
    ask_again(&mut tx, &later, employee_id).await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: LATE_JOINER_DECIDED,
            entity_type: "payroll_late_joiner",
            entity_id: Some(id),
            before: None,
            after: Some(json!({
                "run_id": run_id, "closed_run_id": closed.id, "employee_id": employee_id, "month": closed.month,
                "decision": input.decision, "amount": worked.total,
            })),
        },
    )
    .await?;
    let shown = list_in(module, &mut tx, run, Some(employee_id)).await?;
    let shown = shown.into_iter().next().ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(shown)
}

fn changed() -> AppError {
    conflict(
        "Something changed since you looked: look at the month again.",
        "check",
        "CHANGED",
    )
}

fn not_worked_out(problem: LateJoinerProblem) -> Result<AppError, AppError> {
    let mut error = conflict(
        "The month cannot be worked out for this person. Say that he was paid otherwise, or repair the data.",
        "decision",
        "CANNOT_BE_WORKED_OUT",
    );
    let code = serde_json::to_value(problem).map_err(|_| AppError::internal())?;
    let code = code.as_str().unwrap_or_default();
    error.details.push(field_error("problem", code));
    Ok(error)
}

/// The one nobody decided about, else why not.
async fn find(
    tx: &mut TenantTx,
    run: &PayrollRun,
    employee_id: Uuid,
) -> Result<Candidate, AppError> {
    if !run.status.is_open() {
        return Err(not_open());
    }
    let found = candidates(tx, run).await?;
    if let Some(one) = found.into_iter().find(|one| one.employee.id == employee_id) {
        return Ok(one);
    }
    let decided = standing(tx, month_before(run)?, &[employee_id]).await?;
    if !decided.is_empty() {
        return Err(conflict(
            "Somebody decided about this month already. Take that back first.",
            "decision",
            "DECIDED",
        ));
    }
    Err(conflict(
        "This person is not owed the month before: he did not join in it, its run is not locked, or a run of it has his payslip.",
        "employee_id",
        "NOT_A_LATE_JOINER",
    ))
}

async fn ask_again(
    tx: &mut TenantTx,
    later: &[PayrollRun],
    employee_id: Uuid,
) -> Result<(), AppError> {
    for run in later {
        if covers(tx, run.id, employee_id).await? {
            mark_stale(tx, run).await?;
        }
    }
    Ok(())
}

/// Needs `payroll.run.edit_amounts`. The decision about one person of [`list`] is taken back; the month is proposed again while the run is
/// open. 404 unknown run or nothing decided; 403 `employee_id` OWN_PAYSLIP; 400 `reason` LENGTH; 409 `status` IN_SENT_RUN when a run that
/// was sent, approved or locked pays it. Audited, without the reason.
pub async fn take_back(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    (run_id, employee_id): (Uuid, Uuid),
    input: &LateJoinerTakeBackInput,
) -> Result<PayrollLateJoinerList, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::EditAmounts, run_id).await?;
    let reason = checked_reason(&input.reason)?;
    refuse_own(&mut tx, caller, employee_id).await?;
    let run = loaded(&mut tx, run_id).await?;
    let month = month_before(&run)?;
    let crew = crate::pay_groups::crew(&mut tx, &run, Some(employee_id)).await?;
    if crew.is_empty() {
        return Err(AppError::not_found());
    }
    let seen = decided(&mut tx, month, employee_id).await?;
    lock_status(&mut tx, seen.run_id).await?;
    let later = lock_later_open(&mut tx, month).await?;
    let now = decided(&mut tx, month, employee_id).await?;
    if now.id != seen.id {
        return Err(changed());
    }
    let held = holders(&mut tx, &[now.id]).await?;
    if held.values().flatten().any(|(_, status)| !status.is_open()) {
        return Err(conflict(
            "A payroll run that was sent, approved or locked pays this month.",
            "status",
            "IN_SENT_RUN",
        ));
    }
    sqlx::query(
        "UPDATE payroll_late_joiners SET taken_back_at = now(), taken_back_by_membership_id = $3, taken_back_reason = $4 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(now.id)
    .bind(caller.principal.membership_id)
    .bind(reason)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("take back the decision about a late joiner"))?;
    ask_again(&mut tx, &later, employee_id).await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: LATE_JOINER_TAKEN_BACK,
            entity_type: "payroll_late_joiner",
            entity_id: Some(now.id),
            before: Some(json!({ "decision": now.decision, "amount": now.amount })),
            after: Some(
                json!({ "taken_back": true, "employee_id": employee_id, "run_id": run_id }),
            ),
        },
    )
    .await?;
    let run = loaded(&mut tx, run_id).await?;
    let items = list_in(module, &mut tx, &run, None).await?;
    tx.commit().await?;
    Ok(PayrollLateJoinerList { items })
}

async fn decided(
    tx: &mut TenantTx,
    month: NaiveDate,
    employee_id: Uuid,
) -> Result<Stored, AppError> {
    let found = standing(tx, month, &[employee_id]).await?;
    found.into_iter().next().ok_or_else(AppError::not_found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(code: &str, kind: LineKind, amount: i64) -> LateJoinerItem {
        LateJoinerItem {
            code: code.to_owned(),
            kind,
            name_ar: code.to_owned(),
            name_en: code.to_owned(),
            amount: Money::from_halalas(amount),
        }
    }

    /// The days before joining belong to the part they lower, and are no item of their own.
    #[test]
    fn a_part_has_its_days_before_joining_in_it() {
        let lines = [
            calc::line("BASIC", LineKind::Earning, 600_000),
            PayLine {
                of_code: Some("BASIC".into()),
                ..calc::line(calc::JOINER_DIFFERENCE_BASIC, LineKind::Earning, -200_000)
            },
            calc::line("ABSENCE", LineKind::Deduction, 20_000),
            calc::line("GOSI_EMPLOYER", LineKind::Employer, 9_000),
        ];
        let items = items_of(&lines, |code| [code.to_owned(), code.to_owned()]);
        let expected = [
            item("BASIC", LineKind::Earning, 400_000),
            item("ABSENCE", LineKind::Deduction, 20_000),
        ];
        assert_eq!(items, expected);
    }

    /// The lines are the whole amount, whichever way the run shows them, and none is below zero.
    #[test]
    fn the_lines_follow_the_way_of_the_run() {
        let items = [
            item("BASIC", LineKind::Earning, 400_000),
            item("HOUSING", LineKind::Earning, 100_000),
            item("ABSENCE", LineKind::Deduction, 20_000),
        ];
        let pay = LateJoinerPay {
            id: Uuid::nil(),
            month: "2026-11".into(),
            amount: 480_000,
            parts: parts(&items),
        };
        let shown = |how| {
            let lines = pay.lines(how).into_iter();
            lines
                .map(|line| {
                    assert_eq!(line.code, LINE_CODE);
                    let part = line.earlier_month.unwrap().part;
                    (part, line.name_en.unwrap(), line.amount)
                })
                .collect::<Vec<_>>()
        };
        let month = month_name("2026-11", PayslipLanguage::En);
        let part = |code: &str, amount| {
            (
                Some(code.to_owned()),
                format!("Pay of {month}: {code}"),
                amount,
            )
        };
        assert_eq!(
            shown(JoinerDifference::OwnLines),
            [part("BASIC", 380_000), part("HOUSING", 100_000)]
        );
        assert_eq!(
            shown(JoinerDifference::InPay),
            [(None, format!("Pay of {month}"), 480_000)]
        );
    }

    #[test]
    fn a_decision_has_what_it_needs() {
        use LateJoinerDecision::{PaidOtherwise, Pay};
        let accepted = |decision, check: Option<&str>, reason: Option<&str>| {
            let input = LateJoinerDecisionInput {
                decision,
                check: check.map(str::to_owned),
                reason: reason.map(str::to_owned),
            };
            check_input(&input).is_ok()
        };
        assert!(accepted(Pay, Some("a"), None));
        assert!(!accepted(Pay, None, None));
        assert!(!accepted(Pay, Some("a"), Some("Paid in cash")));
        assert!(accepted(PaidOtherwise, None, Some("Paid in cash")));
        assert!(!accepted(PaidOtherwise, None, Some(" short        ")));
        assert!(!accepted(PaidOtherwise, None, None));
    }

    /// The codes of both lists are those of the database (0167).
    #[test]
    fn the_migration_names_the_same_codes() {
        let sql = include_str!("../../../migrations/0167_payroll_late_joiners.sql");
        let decisions = [LateJoinerDecision::Pay, LateJoinerDecision::PaidOtherwise];
        let decisions = decisions.map(|one| format!("'{}'", one.as_db()));
        assert!(sql.contains(&format!("decision IN ({})", decisions.join(", "))));
        let attendance = [
            LateJoinerAttendance::Sheet,
            LateJoinerAttendance::NoSheet,
            LateJoinerAttendance::NotUsed,
        ];
        let attendance = attendance.map(|one| format!("'{}'", one.as_db()));
        assert!(sql.contains(&format!("attendance IN ({})", attendance.join(", "))));
    }
}
