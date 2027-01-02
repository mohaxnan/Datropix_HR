//! Somebody joined in a month whose run was locked already (T-0280 S7, migration 0167). That run has no payslip of him, so the runs
//! that cover him propose the month, and HR decides: it is paid with the next run, or he was paid otherwise.
//!
//! - **Who.** He joined at most [`MONTHS_BACK`] months before the run. Each month from then until his first payslip is proposed, when the
//!   run of the pay group and the legal entity he had then is LOCKED. Another legal entity than today's owes him the month itself.
//! - **Until somebody decides** the month is proposed again in every run that covers him, also when the run before was locked
//!   undecided.
//! - **Who left** is covered by no later run. The runs of his last pay group go on naming him ([`PayrollLateJoiner::left_on`]), and
//!   his final settlement asks for him ([`owed_to`]). None of them pays him: the answer is PAID_OTHERWISE, or the settlement pays the
//!   month with one of its additions: IN_SETTLEMENT ([`answer_for_settlement`]). Without that addition the month is open again
//!   ([`released_by_settlement`]).
//! - **The amount** is what that run would have paid: its day rules, the formulas it kept, his days and his pay. The days of a
//!   confirmed attendance sheet count; without one nothing is taken off for attendance, and that is said
//!   ([`LateJoinerAttendance`]). Overtime and additions are entered by HR in the open run. No loan, penalty or limit, and no
//!   share of social insurance: the wage it is counted on is named.
//! - **Nothing is paid until somebody decides.** An open run with such a person says so on his payslip ([`WARNING`]).
//! - **PAY** carries the `check` of what was shown. The next run that covers him pays it on lines of its own ([`LINE_CODE`]): one
//!   for each part of his pay where that run shows the days before joining on lines of their own, else one. Once: a run that
//!   has it keeps it from every other. Until that run is sent the month is worked out again: when his first day, his pay or his sheet of
//!   that month changed, the run does not pay it and says so ([`LateJoinerDecided::changed`]); it is taken back and decided again.
//! - **PAID_OTHERWISE** has a reason, and no run pays it. It is also the answer for a month that cannot be worked out
//!   ([`LateJoinerProblem`]).
//! - **Taken back** with a reason while no sent, approved or locked run pays it; the month is proposed again.
//! - While a decision stands the locked run is not reopened ([`crate::reopen`], and a trigger): it would pay him as well.
//! - Nobody decides about his own pay. Who decided PAY does not approve the run that pays it ([`crate::stand_in`]).
//! - Lock order: the locked run, then the later open runs by id, as a correction does.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Datelike, Months, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, EmployeeRef, Money, Timestamp};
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
    PayrollRun, RunStatus, load, lock_later_open, lock_status, mark_stale, month_start, months_of,
    not_open,
};
use crate::salary_preview::{SalaryDifferenceItem, parts_of};
use crate::{Payroll, conflict, field_error, invalid, query_failed};

/// The columns of [`Stored`].
macro_rules! stored_columns {
    () => {
        "id, run_id, employee_id, month_start, joined_on, decision, amount, items, employed_days, attendance, insurable_wage, \
         reason, decided_by_membership_id, decided_at, decided_in_month, settlement_id, settlement_entry_id"
    };
}

pub const LATE_JOINER_DECIDED: Action = Action::new("payroll.late_joiner.decide");
pub const LATE_JOINER_TAKEN_BACK: Action = Action::new("payroll.late_joiner.take_back");

/// The line of a run that pays a month which was locked before the person joined.
pub const LINE_CODE: &str = "EARLIER_MONTH_PAY";
/// Warning of a payslip: a month since he joined was locked without him, and nobody decided about it.
pub const WARNING: &str = "JOINED_IN_CLOSED_MONTH";
/// How many months before its own a run looks back to. The contract names it.
pub const MONTHS_BACK: u32 = 12;
const REASON: std::ops::RangeInclusive<usize> = 10..=300;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LateJoinerDecision {
    /// The next run that covers him pays it.
    Pay,
    /// He was paid in another way, or nothing is owed: no run pays it.
    PaidOtherwise,
    /// His final settlement pays it with one of its additions: no run pays it. Decided and taken back there, never in a run.
    InSettlement,
}

impl LateJoinerDecision {
    fn as_db(self) -> &'static str {
        match self {
            LateJoinerDecision::Pay => "PAY",
            LateJoinerDecision::PaidOtherwise => "PAID_OTHERWISE",
            LateJoinerDecision::InSettlement => "IN_SETTLEMENT",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        use LateJoinerDecision::{InSettlement, PaidOtherwise, Pay};
        [Pay, PaidOtherwise, InSettlement]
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

/// Why no run can pay the month. Only PAID_OTHERWISE can be decided then. With LEFT it is worked out all the same: `items` and
/// `total` say what he is owed.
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
    /// He left before the month of this run, so it does not cover him: it belongs to his final settlement.
    Left,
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
    /// Of PAID_OTHERWISE and IN_SETTLEMENT; null with PAY.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason: Option<String>,
    /// Null for a user without an employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_by: Option<EmployeeRef>,
    pub decided_at: Timestamp,
    /// The run whose payslip has it, also while it is open. Null before one is calculated, and without PAY.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub paid_in_run_id: Option<Uuid>,
    /// False once that run is sent, approved or locked, and for IN_SETTLEMENT. Taking back needs an open run.
    pub can_take_back: bool,
    /// Of PAY, until a run that pays it is sent: his first day, his pay or his sheet of that month is another now than when it was
    /// decided. No run pays it until it is taken back and decided again.
    pub changed: bool,
}

/// One month of a person whose run was locked without him. One person can have several rows, one for each `month`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollLateJoiner {
    pub employee: EmployeeRef,
    pub joined_on: CivilDate,
    /// His last day, when he left before the month of this run; else null.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub left_on: Option<CivilDate>,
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
    /// By employee code and month: one person can have several. Those nobody decided about only while the run is open; none for a
    /// trial run.
    pub items: Vec<PayrollLateJoiner>,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct LateJoinerDecisionInput {
    /// `YYYY-MM`: which of his months (else 400 `month` INVALID_FORMAT).
    pub month: String,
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
    /// `YYYY-MM`: which of his months (else 400 `month` INVALID_FORMAT).
    pub month: String,
    /// Why, 10–300 characters after trimming (400 `reason` LENGTH).
    pub reason: String,
}

// --- who ------------------------------------------------------------------------------------------

/// Somebody a run asks about.
#[derive(Debug, Clone, Copy)]
struct Joiner {
    id: Uuid,
    hire_date: NaiveDate,
    /// His last day, when the run does not cover him because of it.
    left_on: Option<NaiveDate>,
}

/// A month of somebody that nobody decided about.
struct Candidate {
    employee: Joiner,
    /// The locked run of that month.
    closed: PayrollRun,
    other_entity: bool,
}

/// (the first month a run looks back to, its own month).
fn window(run: &PayrollRun) -> Result<(NaiveDate, NaiveDate), AppError> {
    let own = run.period_start.as_naive();
    let first = own.checked_sub_months(Months::new(MONTHS_BACK));
    Ok((first.ok_or_else(AppError::internal)?, own))
}

/// The default pay group of each legal entity.
async fn default_groups(tx: &mut TenantTx) -> Result<HashMap<Uuid, Uuid>, AppError> {
    let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT legal_entity_id, id FROM payroll_pay_groups WHERE tenant_id = $1 AND is_default",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the default pay groups"))?;
    Ok(rows.into_iter().collect())
}

fn first_day(day: NaiveDate) -> Result<NaiveDate, AppError> {
    day.with_day(1).ok_or_else(AppError::internal)
}

/// Whom `run` asks about: who it covers, and who left its legal entity and pay group for good before its month.
async fn joiners(
    tx: &mut TenantTx,
    run: &PayrollRun,
    only: Option<Uuid>,
) -> Result<Vec<Joiner>, AppError> {
    if run.is_trial {
        return Ok(Vec::new());
    }
    let (first, own) = window(run)?;
    let covered = crate::pay_groups::crew(tx, run, only).await?;
    let mut people: Vec<Joiner> = covered
        .into_iter()
        .map(|one| Joiner {
            id: one.id,
            hire_date: one.hire_date,
            left_on: None,
        })
        .collect();
    let last = own.pred_opt().ok_or_else(AppError::internal)?;
    let mut left = people::directory::employees_employed_between(tx, first, last).await?;
    left.retain(|one| {
        only.is_none_or(|only| only == one.id)
            && one.hire_date >= first
            && one.end_date.is_some_and(|end| end < own)
    });
    if left.is_empty() {
        return Ok(people);
    }
    let histories = people::entities::entity_histories(tx, &left).await?;
    let defaults = default_groups(tx).await?;
    // By the month they left in: the group they had then.
    let mut homes: BTreeMap<NaiveDate, Vec<(Uuid, Uuid)>> = BTreeMap::new();
    for one in &left {
        let (Some(end), Some(history)) = (one.end_date, histories.get(&one.id)) else {
            continue;
        };
        let home = history.on(end);
        if home == run.legal_entity_id {
            let month = homes.entry(first_day(end)?).or_default();
            month.push((one.id, home));
        }
    }
    let mut his_group: HashSet<Uuid> = HashSet::new();
    for (month, homes) in homes {
        let groups = crate::pay_groups::groups_of_people(tx, month, &homes, &defaults).await?;
        let here = groups.iter().filter(|(_, of)| **of == run.pay_group_id);
        his_group.extend(here.map(|(id, _)| *id));
    }
    let left = left.iter().filter(|one| his_group.contains(&one.id));
    people.extend(left.map(|one| Joiner {
        id: one.id,
        hire_date: one.hire_date,
        left_on: one.end_date,
    }));
    Ok(people)
}

async fn candidates(
    tx: &mut TenantTx,
    run: &PayrollRun,
    only: Option<Uuid>,
) -> Result<Vec<Candidate>, AppError> {
    let people = joiners(tx, run, only).await?;
    let found = missing_months(tx, people, window(run)?).await?;
    let mut candidates = Vec::with_capacity(found.len());
    for (employee, missing) in found {
        candidates.push(Candidate {
            employee,
            other_entity: missing.legal_entity_id != run.legal_entity_id,
            closed: loaded(tx, missing.run_id).await?,
        });
    }
    Ok(candidates)
}

/// A locked run that somebody has no payslip of.
struct MissingMonth {
    run_id: Uuid,
    month: NaiveDate,
    legal_entity_id: Uuid,
}

/// The months from `first` until before `own` that `people` have no payslip of and nobody decided about, by month.
async fn missing_months(
    tx: &mut TenantTx,
    mut people: Vec<Joiner>,
    (first, own): (NaiveDate, NaiveDate),
) -> Result<Vec<(Joiner, MissingMonth)>, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    people.retain(|one| first <= one.hire_date && one.hire_date < own);
    if people.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<Uuid> = people.iter().map(|one| one.id).collect();
    // From his first payslip on he is somebody the runs know.
    let paid: Vec<(Uuid, NaiveDate)> = sqlx::query_as(
        "SELECT p.employee_id, min(r.period_start) FROM payroll_payslips p \
         JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id \
         WHERE p.tenant_id = $1 AND p.employee_id = ANY($2) AND r.period_start < $3 AND NOT r.is_trial \
         GROUP BY p.employee_id",
    )
    .bind(tenant)
    .bind(&ids)
    .bind(own)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the first payslips of joiners"))?;
    let paid: HashMap<Uuid, NaiveDate> = paid.into_iter().collect();
    let decided: HashSet<(Uuid, NaiveDate)> = standing(tx, (first, own), &ids)
        .await?
        .iter()
        .map(|one| (one.employee_id, one.month_start))
        .collect();
    let locked: Vec<(Uuid, NaiveDate, Uuid, Uuid)> = sqlx::query_as(
        "SELECT id, period_start, legal_entity_id, pay_group_id FROM payroll_runs \
         WHERE tenant_id = $1 AND period_start >= $2 AND period_start < $3 AND status = 'LOCKED' AND NOT is_trial \
         ORDER BY period_start, id",
    )
    .bind(tenant)
    .bind(first)
    .bind(own)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list the locked runs before a run"))?;
    let months: BTreeSet<NaiveDate> = locked.iter().map(|(_, month, ..)| *month).collect();
    // His final settlement pays them (T-0290).
    let settled = crate::last_salary::settled_months(tx, &ids).await?;
    // His legal entity and his group in each month, which may be others today.
    let Some(last) = own.pred_opt() else {
        return Err(AppError::internal());
    };
    let mut facts = people::directory::employees_employed_between(tx, first, last).await?;
    facts.retain(|one| ids.contains(&one.id));
    let histories = people::entities::entity_histories(tx, &facts).await?;
    let defaults = default_groups(tx).await?;
    let mut found = Vec::new();
    for month in months {
        let Some(next) = month.checked_add_months(Months::new(1)) else {
            return Err(AppError::internal());
        };
        let end = next.pred_opt().ok_or_else(AppError::internal)?;
        let missing: Vec<&Joiner> = people
            .iter()
            .filter(|one| one.hire_date <= end && one.left_on.is_none_or(|left| month <= left))
            .filter(|one| paid.get(&one.id).is_none_or(|paid| month < *paid))
            .filter(|one| !decided.contains(&(one.id, month)))
            .filter(|one| !settled.contains(&(one.id, month)))
            .collect();
        let homes: Vec<(Uuid, Uuid)> = missing
            .iter()
            .filter_map(|one| Some((one.id, histories.get(&one.id)?.on(end))))
            .collect();
        if homes.is_empty() {
            continue;
        }
        let groups = crate::pay_groups::groups_of_people(tx, month, &homes, &defaults).await?;
        let homes: HashMap<Uuid, Uuid> = homes.into_iter().collect();
        for employee in missing {
            let (home, group) = (homes.get(&employee.id), groups.get(&employee.id));
            let his = locked.iter().find(|(_, of_month, entity, of)| {
                *of_month == month && Some(entity) == home && Some(of) == group
            });
            if let Some((id, _, entity, _)) = his {
                let missing = MissingMonth {
                    run_id: *id,
                    month,
                    legal_entity_id: *entity,
                };
                found.push((*employee, missing));
            }
        }
    }
    Ok(found)
}

/// What is open about a month whose run was locked before somebody was entered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OwedEarlierMonthState {
    /// Nobody decided.
    Undecided,
    /// A run is to pay it, and no sent, approved or locked run does.
    DecidedNotPaid,
    /// A run that was sent or approved pays it, and can still be sent back: paid once it is locked (q1111-1).
    RunNotLocked,
}

/// One month somebody is still owed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OwedEarlierMonth {
    /// `YYYY-MM`.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^\d{4}-\d{2}$"))]
    pub month: String,
    /// The locked run that has no payslip of him.
    pub closed_run_id: Uuid,
    pub state: OwedEarlierMonthState,
    /// What a run is to pay; null when it is UNDECIDED.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub amount: Option<Money>,
    /// The run whose payslip has it: an open one (DECIDED_NOT_PAID) or the sent one (RUN_NOT_LOCKED). Null when no calculated run
    /// does: after he left maybe none ever will.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub run_id: Option<Uuid>,
    /// The decision that a run pays it; null when it is UNDECIDED. An answer of the settlement names it in `replaces`.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decision_id: Option<Uuid>,
}

/// For the final settlement of `employee_id`: the months whose runs were locked without him and that are neither paid nor settled,
/// oldest first. Any open run of his last pay group answers those it asks about ([`decide`], [`take_back`]). The settlement answers
/// every one ([`answer_for_settlement`]), also what no run asks about any more because he joined more than [`MONTHS_BACK`] months ago.
/// No rights are checked.
pub async fn owed_to(
    tx: &mut TenantTx,
    employee_id: Uuid,
) -> Result<Vec<OwedEarlierMonth>, AppError> {
    let Some(facts) = people::directory::employee_facts(tx, employee_id).await? else {
        return Ok(Vec::new());
    };
    let months = months_since(tx, &facts).await?;
    let joiner = Joiner {
        id: facts.id,
        hire_date: facts.hire_date,
        left_on: facts.end_date,
    };
    let missing = missing_months(tx, vec![joiner], months).await?;
    let mut owed: Vec<OwedEarlierMonth> = missing
        .into_iter()
        .map(|(_, one)| OwedEarlierMonth {
            month: month_text(one.month),
            closed_run_id: one.run_id,
            state: OwedEarlierMonthState::Undecided,
            amount: None,
            run_id: None,
            decision_id: None,
        })
        .collect();
    let mut decided = standing(tx, months, &[employee_id]).await?;
    decided.retain(|one| one.decision == LateJoinerDecision::Pay.as_db());
    let ids: Vec<Uuid> = decided.iter().map(|one| one.id).collect();
    let held = holders(tx, &ids).await?;
    for one in decided {
        let runs = held.get(&one.id).map_or(&[][..], Vec::as_slice);
        if runs.iter().any(|(_, status)| *status == RunStatus::Locked) {
            continue;
        }
        let sent = runs.iter().find(|(_, status)| !status.is_open());
        owed.push(OwedEarlierMonth {
            month: month_text(one.month_start),
            closed_run_id: one.run_id,
            state: match sent {
                Some(_) => OwedEarlierMonthState::RunNotLocked,
                None => OwedEarlierMonthState::DecidedNotPaid,
            },
            amount: Some(Money::from_halalas(one.amount)),
            run_id: sent.or(runs.first()).map(|(run, _)| *run),
            decision_id: Some(one.id),
        });
    }
    owed.sort_by(|a, b| a.month.cmp(&b.month));
    Ok(owed)
}

/// From the month he joined in until after this month, or after the one he leaves in: what can be owed to him.
async fn months_since(
    tx: &mut TenantTx,
    facts: &people::directory::EmployeeFacts,
) -> Result<(NaiveDate, NaiveDate), AppError> {
    let joined_in = first_day(facts.hire_date)?;
    let this_month = first_day(crate::payslip_files::today(tx).await?)?;
    let leaves_in = first_day(facts.end_date.unwrap_or(this_month))?;
    Ok((
        joined_in,
        month_after(joined_in.max(this_month).max(leaves_in))?,
    ))
}

fn month_after(month: NaiveDate) -> Result<NaiveDate, AppError> {
    let next = month.checked_add_months(Months::new(1));
    next.ok_or_else(AppError::internal)
}

/// A month his final settlement answers.
#[derive(Debug, Clone, Copy)]
pub struct SettlementAnswer<'a> {
    pub settlement_id: Uuid,
    /// His settlements that were cancelled: what was answered there can be answered anew (q1111-4).
    pub cancelled: &'a [Uuid],
    pub employee_id: Uuid,
    /// `YYYY-MM`.
    pub month: &'a str,
    /// The addition of the settlement that pays it, and its amount. `None`: he was paid in another way, or nothing is owed.
    pub paid_by: Option<(Uuid, Money)>,
    pub reason: &'a str,
    /// What it replaces, as whoever answers saw it: the `id` of the answer ([`answered_by`]), or the decision that a run pays the month
    /// ([`OwedEarlierMonth::decision_id`]); `None`: he knows of neither (q1121-2, q1111-5).
    pub replaces: Option<Uuid>,
}

/// A month that was answered in a settlement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettlementAnswered {
    pub id: Uuid,
    /// Where it was answered.
    pub settlement_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
    /// The addition that pays it; `None` = paid in another way.
    pub entry_id: Option<Uuid>,
    /// What HR had last decided that a run pays for this month; `None` = never.
    pub run_amount: Option<Money>,
    pub reason: String,
    pub decided_by_membership_id: Uuid,
    pub decided_at: Timestamp,
}

/// Answers one of [`owed_to`] that no sent run pays, or replaces an answer of the same settlement or of a cancelled one: the one it
/// names, so nobody replaces what he has not seen. The standing answer given again by the same person is stored once: false. A standing PAY that no sent run pays is taken back with the
/// same reason. `eos` checks the rights, holds the row of the settlement and knows the addition. 400 `month` INVALID_FORMAT, `reason`
/// LENGTH (10–300); 409 `month` NOT_OWED, `check` CHANGED,
/// `replaces` ANSWERED_MEANWHILE. Later open runs that cover him are marked `needs_recalculation`. Audited,
/// without the reason.
pub async fn answer_for_settlement(
    tx: &mut TenantTx,
    (actor, member): (&Actor, Uuid),
    meta: &RequestMeta,
    answer: SettlementAnswer<'_>,
) -> Result<bool, AppError> {
    let reason = checked_reason(answer.reason)?;
    let month = month_start(answer.month)?;
    let facts = people::directory::employee_facts(tx, answer.employee_id).await?;
    let facts = facts.ok_or_else(AppError::not_found)?;
    let seen = open_for(tx, &answer, month).await?;
    lock_status(tx, seen).await?;
    let later = lock_later_open(tx, month).await?;
    // Again under the locks: a run that pays it was sent, or somebody decided, while we waited.
    if open_for(tx, &answer, month).await? != seen {
        return Err(changed());
    }
    let next = month_after(month)?;
    let before = standing(tx, (month, next), &[answer.employee_id]).await?;
    let decision = match answer.paid_by {
        Some(_) => LateJoinerDecision::InSettlement,
        None => LateJoinerDecision::PaidOtherwise,
    };
    let entry = answer.paid_by.map(|(entry, _)| entry);
    // One stands at most for a person and a month: an answer, or that a run is to pay it.
    let stands = before.first();
    if stands.is_some_and(|one| {
        one.settlement_id == Some(answer.settlement_id)
            && one.decided_by_membership_id == member
            && one.settlement_entry_id == entry
            && one.reason.as_deref() == Some(reason)
    }) {
        return Ok(false);
    }
    if stands.map(|one| one.id) != answer.replaces {
        return Err(conflict(
            "Somebody decided about this month meanwhile, or took the decision back. Read the settlement again.",
            "replaces",
            "ANSWERED_MEANWHILE",
        ));
    }
    for one in before {
        store_taken_back(tx, (actor, member), meta, (&one, None), reason).await?;
    }
    let amount = answer.paid_by.map_or(0, |(_, amount)| amount.halalas());
    let from = facts.hire_date.max(month);
    let to = facts
        .end_date
        .map_or(next, |end| next.min(end.succ_opt().unwrap_or(next)));
    let days = (to - from).num_days().clamp(0, 31);
    let this_month = first_day(crate::payslip_files::today(tx).await?)?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_late_joiners (tenant_id, run_id, employee_id, month_start, joined_on, decision, amount, items, \
         employed_days, reason, decided_by_membership_id, decided_in_month, settlement_id, settlement_entry_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, '[]', $8, $9, $10, $11, $12, $13) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(seen)
    .bind(answer.employee_id)
    .bind(month)
    .bind(facts.hire_date)
    .bind(decision.as_db())
    .bind(amount)
    .bind(i32::try_from(days).unwrap_or(0))
    .bind(reason)
    .bind(member)
    .bind(this_month.max(next))
    .bind(answer.settlement_id)
    .bind(entry)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("store the answer of a settlement about a month"))?;
    ask_again(tx, &later, answer.employee_id).await?;
    audit::record(
        tx,
        actor,
        meta,
        AuditEvent {
            action: LATE_JOINER_DECIDED,
            entity_type: "payroll_late_joiner",
            entity_id: Some(id),
            before: None,
            after: Some(json!({
                "settlement_id": answer.settlement_id, "closed_run_id": seen, "employee_id": answer.employee_id,
                "month": month_text(month), "decision": decision, "amount": amount,
            })),
        },
    )
    .await?;
    Ok(true)
}

/// The locked run of a month that the settlement may answer now.
async fn open_for(
    tx: &mut TenantTx,
    answer: &SettlementAnswer<'_>,
    month: NaiveDate,
) -> Result<Uuid, AppError> {
    let text = month_text(month);
    let owed = owed_to(tx, answer.employee_id).await?;
    let sent = OwedEarlierMonthState::RunNotLocked;
    if let Some(one) = owed
        .iter()
        .find(|one| one.month == text && one.state != sent)
    {
        return Ok(one.closed_run_id);
    }
    let here = standing(tx, (month, month_after(month)?), &[answer.employee_id]).await?;
    here.iter()
        .find(|one| {
            one.settlement_id
                .is_some_and(|id| id == answer.settlement_id || answer.cancelled.contains(&id))
        })
        .map(|one| one.run_id)
        .ok_or_else(|| {
            conflict(
                "This month is not owed to him: a run has paid it, somebody answered it elsewhere, or its run is not locked.",
                "month",
                "NOT_OWED",
            )
        })
}

/// What was answered in these settlements and stands, oldest month first.
pub async fn answered_by(
    tx: &mut TenantTx,
    settlements: &[Uuid],
) -> Result<Vec<SettlementAnswered>, AppError> {
    #[derive(sqlx::FromRow)]
    struct Row {
        id: Uuid,
        settlement_id: Uuid,
        month_start: NaiveDate,
        settlement_entry_id: Option<Uuid>,
        reason: Option<String>,
        decided_by_membership_id: Uuid,
        decided_at: DateTime<Utc>,
        run_amount: Option<i64>,
    }
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT j.id, j.settlement_id, j.month_start, j.settlement_entry_id, j.reason, j.decided_by_membership_id, j.decided_at, \
                (SELECT p.amount FROM payroll_late_joiners p WHERE p.tenant_id = j.tenant_id AND p.employee_id = j.employee_id \
                   AND p.month_start = j.month_start AND p.decision = 'PAY' ORDER BY p.decided_at DESC, p.id DESC LIMIT 1) AS run_amount \
         FROM payroll_late_joiners j \
         WHERE j.tenant_id = $1 AND j.settlement_id = ANY($2) AND j.taken_back_at IS NULL ORDER BY j.month_start",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(settlements)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the months a settlement answered"))?;
    Ok(rows
        .into_iter()
        .map(|one| SettlementAnswered {
            id: one.id,
            settlement_id: one.settlement_id,
            month: month_text(one.month_start),
            entry_id: one.settlement_entry_id,
            run_amount: one.run_amount.map(Money::from_halalas),
            reason: one.reason.unwrap_or_default(),
            decided_by_membership_id: one.decided_by_membership_id,
            decided_at: Timestamp::from_datetime(one.decided_at),
        })
        .collect())
}

/// The addition `entry_id` of the settlement is deleted, or (`None`) the settlement is cancelled: what it paid is owed again. That he was
/// paid in another way stays. In the same transaction, under the row lock of the settlement. Audited.
pub async fn released_by_settlement(
    tx: &mut TenantTx,
    (actor, member): (&Actor, Uuid),
    meta: &RequestMeta,
    (settlement_id, entry_id): (Uuid, Option<Uuid>),
) -> Result<(), AppError> {
    let held: Vec<(Uuid, NaiveDate)> = sqlx::query_as(
        "SELECT employee_id, month_start FROM payroll_late_joiners WHERE tenant_id = $1 AND settlement_id = $2 \
         AND decision = 'IN_SETTLEMENT' AND ($3::uuid IS NULL OR settlement_entry_id = $3) AND taken_back_at IS NULL ORDER BY month_start",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(settlement_id)
    .bind(entry_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the months a settlement pays"))?;
    let Some((employee_id, first)) = held.first().copied() else {
        return Ok(());
    };
    let reason = match entry_id {
        Some(_) => "The addition of the settlement was deleted.",
        None => "The settlement was cancelled.",
    };
    // Only this settlement takes its own answers back, and its row is locked: nothing moves while we wait for the runs.
    let later = lock_later_open(tx, first).await?;
    for (_, month) in held {
        let standing = standing(tx, (month, month_after(month)?), &[employee_id]).await?;
        for one in standing {
            store_taken_back(tx, (actor, member), meta, (&one, None), reason).await?;
        }
    }
    ask_again(tx, &later, employee_id).await
}

/// The months of `employee_id` whose runs were locked without him and that a later run, sent, approved or locked, pays.
pub(crate) async fn paid_later(
    tx: &mut TenantTx,
    employee_id: Uuid,
    months: (NaiveDate, NaiveDate),
) -> Result<Vec<NaiveDate>, AppError> {
    let mut decided = standing(tx, months, &[employee_id]).await?;
    let ids: Vec<Uuid> = decided.iter().map(|one| one.id).collect();
    let held = holders(tx, &ids).await?;
    decided.retain(|one| {
        let mut runs = held.get(&one.id).into_iter().flatten();
        runs.any(|(_, status)| !status.is_open())
    });
    Ok(decided.iter().map(|one| one.month_start).collect())
}

/// For the calculation of `run`: those it covers and nobody decided about.
pub(crate) async fn undecided(
    tx: &mut TenantTx,
    run: &PayrollRun,
) -> Result<HashSet<Uuid>, AppError> {
    let found = candidates(tx, run, None).await?;
    let covered = found.iter().filter(|one| one.employee.left_on.is_none());
    Ok(covered.map(|one| one.employee.id).collect())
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
    let Some(person) = person else {
        return Ok(Worked::not(LateJoinerProblem::NoContract, 0));
    };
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

/// What the month of a standing PAY gives now is something else than what was decided.
async fn changed_since(
    module: &Payroll,
    tx: &mut TenantTx,
    decided: &Stored,
) -> Result<bool, AppError> {
    let facts = people::directory::employee_facts(tx, decided.employee_id).await?;
    let Some(facts) = facts.filter(|facts| facts.hire_date == decided.joined_on) else {
        return Ok(true);
    };
    let one = Candidate {
        employee: Joiner {
            id: facts.id,
            hire_date: facts.hire_date,
            left_on: None,
        },
        closed: loaded(tx, decided.run_id).await?,
        other_entity: false,
    };
    let now = work_out(module, tx, &one).await?;
    Ok(!is_as_decided(decided, &now))
}

/// A name that changed since is no other pay.
fn is_as_decided(decided: &Stored, now: &Worked) -> bool {
    let amounts = |items: &[LateJoinerItem]| -> Vec<(String, LineKind, Money)> {
        let items = items.iter();
        items
            .map(|item| (item.code.clone(), item.kind, item.amount))
            .collect()
    };
    now.problem.is_none()
        && now.total == decided.amount
        && now.employed_days == i64::from(decided.employed_days)
        && now.insurable_wage == decided.insurable_wage
        && now.attendance.map(LateJoinerAttendance::as_db) == decided.attendance.as_deref()
        && amounts(&now.items) == amounts(&decided.items)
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

/// What a run pays of earlier months.
#[derive(Default)]
pub(crate) struct LateJoinersOwed {
    pub by_employee: HashMap<Uuid, Vec<LateJoinerPay>>,
    /// Whose month changed since it was decided: it is not paid.
    pub changed: HashSet<Uuid>,
}

/// What `run_id` pays of it. `made_until`: when the run was sent; what was decided later belongs to the run after it, and what changed
/// later changes nothing in it. The rows stay locked until the transaction ends: another run that covers the same person waits, and then sees this one's payslips.
pub(crate) async fn owed_for_run(
    module: &Payroll,
    tx: &mut TenantTx,
    run_id: Uuid,
    employees: &[Uuid],
    month_start: NaiveDate,
    made_until: Option<Timestamp>,
) -> Result<LateJoinersOwed, AppError> {
    let rows: Vec<Stored> = sqlx::query_as(concat!(
        "SELECT ",
        stored_columns!(),
        " FROM payroll_late_joiners \
         WHERE tenant_id = $1 AND employee_id = ANY($2) AND decision = 'PAY' AND taken_back_at IS NULL \
           AND month_start < $3 AND ($4::timestamptz IS NULL OR decided_at <= $4) \
         ORDER BY month_start, id FOR UPDATE"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(month_start)
    .bind(made_until.map(|at| at.as_datetime()))
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("lock the decisions about late joiners"))?;
    if rows.is_empty() {
        return Ok(LateJoinersOwed::default());
    }
    // A statement of its own: only one that begins after the lock sees what the run before us wrote.
    let ids: Vec<Uuid> = rows.iter().map(|one| one.id).collect();
    let held = holders(tx, &ids).await?;
    let mut owed = LateJoinersOwed::default();
    for one in rows {
        let runs = held.get(&one.id).map_or(&[][..], Vec::as_slice);
        if runs.iter().any(|(run, _)| *run != run_id) {
            continue;
        }
        if made_until.is_none() && changed_since(module, tx, &one).await? {
            owed.changed.insert(one.employee_id);
            continue;
        }
        let pays = owed.by_employee.entry(one.employee_id).or_default();
        pays.push(LateJoinerPay {
            id: one.id,
            month: month_text(one.month_start),
            amount: one.amount,
            parts: parts(&one.items),
        });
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
            column_part: part.and_then(|part| crate::columns::RunColumnPart::of(&part.code)),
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
    month_start: NaiveDate,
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
    decided_in_month: NaiveDate,
    settlement_id: Option<Uuid>,
    settlement_entry_id: Option<Uuid>,
}

/// The standing decisions about `employees` and the months from the first of `months` until before the second.
async fn standing(
    tx: &mut TenantTx,
    months: (NaiveDate, NaiveDate),
    employees: &[Uuid],
) -> Result<Vec<Stored>, AppError> {
    sqlx::query_as(concat!(
        "SELECT ",
        stored_columns!(),
        " FROM payroll_late_joiners \
         WHERE tenant_id = $1 AND month_start >= $2 AND month_start < $3 AND employee_id = ANY($4) AND taken_back_at IS NULL \
         ORDER BY month_start"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(months.0)
    .bind(months.1)
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the decisions about late joiners"))
}

async fn loaded(tx: &mut TenantTx, run_id: Uuid) -> Result<PayrollRun, AppError> {
    load(tx, run_id).await?.ok_or_else(AppError::not_found)
}

/// Needs `payroll.run.read`. The months of people of the run whose runs were locked without them: what each would have paid, and what
/// was decided; also of who left its pay group before its month. 404 unknown run.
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
    let months = window(run)?;
    let asked = joiners(tx, run, only).await?;
    let left: HashMap<Uuid, NaiveDate> = asked
        .iter()
        .filter_map(|one| Some((one.id, one.left_on?)))
        .collect();
    let asked: Vec<Uuid> = asked.iter().map(|one| one.id).collect();
    let mut decided = standing(tx, months, &asked).await?;
    let ids: Vec<Uuid> = decided.iter().map(|one| one.id).collect();
    let held = holders(tx, &ids).await?;
    let holds = |id: &Uuid| held.get(id).map_or(&[][..], Vec::as_slice);
    // What an earlier run paid, or settled, is no matter of this one.
    decided.retain(|one| {
        let runs = holds(&one.id);
        one.decided_in_month == months.1
            || runs.iter().any(|(id, _)| *id == run.id)
            || (runs.is_empty() && one.decision == LateJoinerDecision::Pay.as_db())
    });
    let open = if run.status.is_open() {
        candidates(tx, run, only).await?
    } else {
        Vec::new()
    };
    let refs: Vec<Uuid> = decided
        .iter()
        .flat_map(|one| [one.employee_id, one.decided_by_membership_id])
        .chain(open.iter().map(|one| one.employee.id))
        .collect();
    let org = module.attendance.approvals.org.clone();
    let people = org.names(tx, &refs).await?;
    let person = |id: &Uuid| people.get(id).cloned().ok_or_else(AppError::internal);
    let mut items = Vec::with_capacity(decided.len() + open.len());
    for one in decided {
        let runs = holds(&one.id);
        let decision = LateJoinerDecision::from_db(&one.decision).ok_or_else(AppError::internal)?;
        let attendance = one
            .attendance
            .as_deref()
            .map(|value| LateJoinerAttendance::from_db(value).ok_or_else(AppError::internal))
            .transpose()?;
        let can_take_back = decision != LateJoinerDecision::InSettlement
            && runs.iter().all(|(_, status)| status.is_open());
        let changed = can_take_back
            && decision == LateJoinerDecision::Pay
            && changed_since(module, tx, &one).await?;
        items.push(PayrollLateJoiner {
            employee: person(&one.employee_id)?,
            joined_on: CivilDate::from_naive(one.joined_on),
            left_on: left
                .get(&one.employee_id)
                .copied()
                .map(CivilDate::from_naive),
            closed_run_id: one.run_id,
            month: month_text(one.month_start),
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
                can_take_back,
                changed,
            }),
        });
    }
    for one in &open {
        let worked = work_out(module, tx, one).await?;
        let problem = problem_of(one, &worked);
        let check = match problem {
            Some(_) => None,
            None => Some(check_of(one, &worked)?),
        };
        items.push(PayrollLateJoiner {
            employee: person(&one.employee.id)?,
            joined_on: CivilDate::from_naive(one.employee.hire_date),
            left_on: one.employee.left_on.map(CivilDate::from_naive),
            closed_run_id: one.closed.id,
            month: one.closed.month.clone(),
            employed_days: worked.employed_days,
            attendance: worked.attendance,
            items: worked.items,
            total: Money::from_halalas(worked.total),
            insurable_wage: worked.insurable_wage.map(Money::from_halalas),
            problem,
            check,
            decision: None,
        });
    }
    items.sort_by_key(|one| (one.employee.employee_code.clone(), one.month.clone()));
    Ok(items)
}

/// Why no run can pay it.
fn problem_of(one: &Candidate, worked: &Worked) -> Option<LateJoinerProblem> {
    let left = one.employee.left_on.map(|_| LateJoinerProblem::Left);
    worked.problem.or(left)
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
        LateJoinerDecision::InSettlement => Err(invalid("decision", "NOT_ALLOWED")),
    }
}

/// Needs `payroll.run.edit_amounts`. Decides about one row of [`list`]. 404 unknown run; 403 `employee_id` OWN_PAYSLIP; 400 see
/// [`LateJoinerDecisionInput`]; 409 `status` TRIAL_RUN / RUN_NOT_OPEN, `employee_id` NOT_A_LATE_JOINER (this month is not proposed for him), `decision` DECIDED (somebody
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
    let month = month_start(&input.month)?;
    crate::trial::refuse_entries(&mut tx, run_id).await?;
    refuse_own(&mut tx, caller, employee_id).await?;
    let run = loaded(&mut tx, run_id).await?;
    let closed = find(&mut tx, &run, (employee_id, month)).await?.closed;
    lock_status(&mut tx, closed.id).await?;
    let later = lock_later_open(&mut tx, closed.period_start.as_naive()).await?;
    let run = later.iter().find(|one| one.id == run_id);
    let run = run.ok_or_else(not_open)?;
    // Again under the locks: somebody decided, or the locked run was reopened, while we waited.
    let one = find(&mut tx, run, (employee_id, month)).await?;
    if one.closed.id != closed.id {
        return Err(changed());
    }
    let worked = work_out(module, &mut tx, &one).await?;
    if let Some(check) = check {
        if let Some(problem) = problem_of(&one, &worked) {
            return Err(not_worked_out(problem)?);
        }
        if check_of(&one, &worked)? != check {
            return Err(changed());
        }
    }
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_late_joiners (tenant_id, run_id, employee_id, month_start, joined_on, decision, amount, items, \
         employed_days, attendance, insurable_wage, reason, decided_by_membership_id, decided_in_month) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14) RETURNING id",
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
    .bind(run.period_start.as_naive())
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
    let mut shown = shown.into_iter().filter(|one| one.month == closed.month);
    let shown = shown.next().ok_or_else(AppError::internal)?;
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
        "No run can pay this month to this person. Say that he was paid otherwise, or repair the data.",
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
    (employee_id, month): (Uuid, NaiveDate),
) -> Result<Candidate, AppError> {
    if !run.status.is_open() {
        return Err(not_open());
    }
    let found = candidates(tx, run, Some(employee_id)).await?;
    let mut found = found.into_iter();
    if let Some(one) = found.find(|one| one.closed.period_start.as_naive() == month) {
        return Ok(one);
    }
    let decided = standing(tx, window(run)?, &[employee_id]).await?;
    if decided.iter().any(|one| one.month_start == month) {
        return Err(conflict(
            "Somebody decided about this month already. Take that back first.",
            "decision",
            "DECIDED",
        ));
    }
    Err(conflict(
        "This person is not owed this month: he joined later or more than 12 months ago, its run is not locked, or he has a payslip of it or of an earlier month.",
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

/// Needs `payroll.run.edit_amounts` on `run_id`, an open run that asks about him, as [`decide`] does. The decision about one row of
/// [`list`] is taken back; the month is proposed again. 404 unknown run, one that does not ask about him, or nothing decided; 403
/// `employee_id` OWN_PAYSLIP; 400 `reason` LENGTH; 409 `status` RUN_NOT_OPEN, or IN_SENT_RUN when a run that was sent, approved or locked pays it, `decision` IN_SETTLEMENT when his settlement pays it. Audited, without the reason.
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
    let month = month_start(&input.month)?;
    if !run.status.is_open() {
        return Err(not_open());
    }
    let asked = joiners(&mut tx, &run, Some(employee_id)).await?;
    if asked.is_empty() {
        return Err(AppError::not_found());
    }
    let seen = decided(&mut tx, month, employee_id).await?;
    lock_status(&mut tx, seen.run_id).await?;
    let later = lock_later_open(&mut tx, month).await?;
    if !later.iter().any(|one| one.id == run_id) {
        return Err(not_open());
    }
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
    if now.decision == LateJoinerDecision::InSettlement.as_db() {
        return Err(conflict(
            "His final settlement pays this month. Change it there.",
            "decision",
            "IN_SETTLEMENT",
        ));
    }
    let actor = Actor::from_principal(&caller.principal);
    let by = (&actor, caller.principal.membership_id);
    store_taken_back(&mut tx, by, meta, (&now, Some(run_id)), reason).await?;
    ask_again(&mut tx, &later, employee_id).await?;
    let run = loaded(&mut tx, run_id).await?;
    let items = list_in(module, &mut tx, &run, None).await?;
    tx.commit().await?;
    Ok(PayrollLateJoinerList { items })
}

/// `run_id`: the run in which it is taken back, `None` = in a settlement.
async fn store_taken_back(
    tx: &mut TenantTx,
    (actor, member): (&Actor, Uuid),
    meta: &RequestMeta,
    (one, run_id): (&Stored, Option<Uuid>),
    reason: &str,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE payroll_late_joiners SET taken_back_at = now(), taken_back_by_membership_id = $3, taken_back_reason = $4 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(one.id)
    .bind(member)
    .bind(reason)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("take back the decision about a late joiner"))?;
    audit::record(
        tx,
        actor,
        meta,
        AuditEvent {
            action: LATE_JOINER_TAKEN_BACK,
            entity_type: "payroll_late_joiner",
            entity_id: Some(one.id),
            before: Some(json!({ "decision": one.decision, "amount": one.amount })),
            after: Some(
                json!({ "taken_back": true, "employee_id": one.employee_id, "run_id": run_id }),
            ),
        },
    )
    .await?;
    Ok(())
}

async fn decided(
    tx: &mut TenantTx,
    month: NaiveDate,
    employee_id: Uuid,
) -> Result<Stored, AppError> {
    let next = month.checked_add_months(Months::new(1));
    let next = next.ok_or_else(AppError::internal)?;
    let found = standing(tx, (month, next), &[employee_id]).await?;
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
                    let column = part.as_deref().and_then(crate::columns::RunColumnPart::of);
                    assert_eq!(
                        (line.column_part, column.is_some()),
                        (column, part.is_some())
                    );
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
                month: "2026-11".into(),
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
        // Only a settlement says that it pays a month.
        assert!(!accepted(
            LateJoinerDecision::InSettlement,
            None,
            Some("Paid in cash")
        ));
    }

    /// The codes of both lists are those of the database (0167).
    #[test]
    fn the_migration_names_the_same_codes() {
        let sql = include_str!("../../../migrations/0167_payroll_late_joiners.sql");
        let decisions = [
            LateJoinerDecision::Pay,
            LateJoinerDecision::PaidOtherwise,
            LateJoinerDecision::InSettlement,
        ];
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
