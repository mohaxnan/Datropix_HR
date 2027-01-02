//! Change a person's salary from a date (T-0278 S0): the basic salary and the fixed allowances of his contract and his
//! recurring allowances, in one transaction, with a reason. [`salary_on`] reads the pay of a day to fill the form.
//!
//! - **Past months keep their amounts.** The contract row is not changed: `people::pay_changes` writes the new pay with its
//!   first day (migration 0125). A recurring allowance ends the day before and goes on as a new row.
//! - **A change inside a month** is paid by the rule of this module (`people::payroll::employees_for_period`,
//!   [`crate::components::recurring_on`]): the month is paid by what is in force on the person's last paid day of it, so
//!   the WHOLE month gets the new pay. Nothing is split by days.
//! - **Closed months.** The date must come after the last month whose run pays him and is sent, approved, locked or
//!   skipped: 409 [`MONTH_CLOSED`]. A skipped month counts as closed, as for a loan ([`crate::time_locks`]): its wages
//!   were paid outside and are never paid again here. Who looked at what the closed months would owe and sends the `check`
//!   of that preview may date it there: [`crate::salary_preview`] (T-0280 S7).
//! - **The kind** of the change, and a raise whose past is not paid on purpose: [`crate::salary_kinds`].
//! - **What is recorded for later** (another change, a renewal, an allowance that starts) stays and wins from its own day:
//!   409 [`LATER_PAY_EXISTS`] names the dates and the amounts they move until the caller says `keep_later_changes`. An amount of
//!   the contract that was not entered on the later date follows the new one (`people::pay_changes`); a renewal keeps its own.
//! - **An allowance with a last day of its own** keeps it: with a new amount, and when it is taken away and given back from
//!   the same day (q970-14). [`EmployeeSalary::allowances`] shows it.
//! - **Runs.** Every calculated run from that month on that pays him asks for a new calculation; the answer names the
//!   open runs. The runs are held as a loan change holds them, so sending or locking one never passes this change.
//! - **Two people at once.** `expected_version` is the version of the pay on the SAME date ([`salary_on`]); anything
//!   recorded in between, or the version of another date, is 409 STALE_VERSION.
//!
//! Rights: `people.employee.write` (it changes a contract's pay today) and `payroll.run.read` (it shows allowances and
//! runs), both for the whole company; a changed recurring allowance also needs `payroll.component.manage`. Never on one's
//! own record (409 OWN_RECORD). The amounts and the reason are audited and never logged.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{Datelike, Months, NaiveDate};
use db::TenantTx;
use kernel::{AppError, CivilDate, ErrorCode, FieldError, Money};
use loans::PayrollMonths;
use people::pay_changes::{
    self, LaterPay, NewPay, PastNotPaid, PayAmounts, PayingContract, SalaryChangeKind,
};
use ring::digest;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::components::{
    self, Known, MAX_AMOUNT, Named, PayComponent, known_allowances, name_problem, valid_on,
};
use crate::month_order::hold_month_order;
use crate::runs::RunStatus;
use crate::salary_preview::{RecordedSalaryDifference, SalaryMonths};
use crate::time_locks::{LockedMonths, PersonRun, runs_paying};
use crate::{COMPONENT_MANAGE, Payroll, RUN_READ, conflict, field_error, query_failed};

pub const SALARY_CHANGED: Action = Action::new("payroll.salary.change");

/// 409 detail code (field `effective_from`): a run that pays the person in this month or a later one is sent, approved,
/// locked or skipped; detail `closed_month:<YYYY-MM>` = the last such month with the status of its run.
pub const MONTH_CLOSED: &str = "MONTH_CLOSED";
/// 409 detail code (field `keep_later_changes`): pay is recorded that starts after the date; one detail
/// `later_pay:<YYYY-MM-DD>` for each (SALARY_CHANGE, CONTRACT, ALLOWANCE), followed by what it pays from then on:
/// `later_pay:<YYYY-MM-DD>:<part>` with the halalas a month as text (part BASIC_SALARY, HOUSING_ALLOWANCE,
/// OTHER_ALLOWANCES or ALLOWANCE:<code>; 0 = it ends).
pub const LATER_PAY_EXISTS: &str = "LATER_PAY_EXISTS";
/// 409 detail code (field `expected_version`).
pub const STALE_VERSION: &str = "STALE_VERSION";

/// Characters of the reason (migration 0125 CHECK).
const REASON: std::ops::RangeInclusive<usize> = 3..=300;
/// More allowances than anybody has.
const MAX_ALLOWANCES: usize = 50;

/// One recurring allowance paid on the day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SalaryAllowance {
    pub id: Uuid,
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
    /// Monthly amount (halalas).
    pub amount: Money,
    pub effective_from: CivilDate,
    /// Its last day, when one is set: a new amount ends on it too.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub effective_to: Option<CivilDate>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LaterSalaryKind {
    /// Another salary change.
    SalaryChange,
    /// Another contract (a renewal) with its own pay.
    Contract,
    /// A recurring allowance that starts.
    Allowance,
}

impl LaterSalaryKind {
    const fn code(self) -> &'static str {
        match self {
            LaterSalaryKind::SalaryChange => "SALARY_CHANGE",
            LaterSalaryKind::Contract => "CONTRACT",
            LaterSalaryKind::Allowance => "ALLOWANCE",
        }
    }
}

/// Pay that is recorded already and starts after the day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LaterSalary {
    pub effective_from: CivilDate,
    pub kind: LaterSalaryKind,
    /// What it pays from then on. A SALARY_CHANGE names every amount entered on that date, also one that equals the pay before
    /// it: they stay, the rest follows a change from an earlier date. Empty when only allowances that start then were
    /// entered (their own item, kind ALLOWANCE).
    pub amounts: Vec<LaterSalaryAmount>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SalaryPart {
    BasicSalary,
    HousingAllowance,
    OtherAllowances,
    /// A recurring allowance.
    Allowance,
}

/// One amount of pay recorded for later.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LaterSalaryAmount {
    pub part: SalaryPart,
    /// Code and names of the allowance; null for the other parts. The names are null too when no row of the allowance is left.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub code: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
    /// Halalas a month from then on; 0 = no longer paid.
    pub amount: Money,
}

impl LaterSalaryAmount {
    fn of_contract(part: SalaryPart, amount: i64) -> Self {
        LaterSalaryAmount {
            part,
            code: None,
            name_ar: None,
            name_en: None,
            amount: Money::from_halalas(amount),
        }
    }

    fn of_allowance(component: &PayComponent) -> Self {
        LaterSalaryAmount {
            part: SalaryPart::Allowance,
            code: Some(component.code.clone()),
            name_ar: Some(component.name_ar.clone()),
            name_en: Some(component.name_en.clone()),
            amount: component.amount,
        }
    }

    /// The part as a detail of [`LATER_PAY_EXISTS`] names it.
    fn named(&self) -> String {
        match (self.part, &self.code) {
            (SalaryPart::BasicSalary, _) => "BASIC_SALARY".to_owned(),
            (SalaryPart::HousingAllowance, _) => "HOUSING_ALLOWANCE".to_owned(),
            (SalaryPart::OtherAllowances, _) => "OTHER_ALLOWANCES".to_owned(),
            (SalaryPart::Allowance, code) => {
                format!("ALLOWANCE:{}", code.as_deref().unwrap_or_default())
            }
        }
    }
}

/// The monthly pay of one person on a day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeSalary {
    pub employee_id: Uuid,
    /// The day this is the pay of.
    pub on: CivilDate,
    /// The contract that pays him on that day.
    pub contract_id: Uuid,
    pub basic_salary: Money,
    pub housing_allowance: Money,
    pub other_allowances: Money,
    /// His recurring allowances valid on that day, by code.
    pub allowances: Vec<SalaryAllowance>,
    /// Everything above together (halalas a month).
    pub monthly_total: Money,
    /// Recorded already and starting after `on`, by date: a change from `on` is paid until then.
    pub later: Vec<LaterSalary>,
    /// The first day a change may start: the contract's first day, or the day after his last closed payroll month.
    pub earliest_change: CivilDate,
    /// The caller may change `allowances` too (`payroll.component.manage`).
    pub can_change_allowances: bool,
    /// For `expected_version` of a change that starts on `on`; the version of another day is refused.
    pub version: String,
}

/// One recurring allowance of the new salary: an existing one by `id`, or a new one by name.
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SalaryAllowanceInput {
    /// An allowance paid on `effective_from` ([`EmployeeSalary::allowances`]); then no names.
    #[serde(default)]
    pub id: Option<Uuid>,
    /// A new allowance, 1–100 characters; the company's code for the name is used.
    #[serde(default)]
    pub name_ar: Option<String>,
    /// Optional, as for a recurring component.
    #[serde(default)]
    pub name_en: Option<String>,
    /// Monthly amount in halalas; 0 ends an existing allowance the day before.
    pub amount: Money,
}

/// The whole salary from a date on.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct EmployeeSalaryChangeInput {
    /// The first day of the new pay. The month it falls in is paid whole by it.
    pub effective_from: CivilDate,
    /// Halalas a month, as the two below; 0 or more.
    pub basic_salary: Money,
    pub housing_allowance: Money,
    pub other_allowances: Money,
    /// EVERY recurring allowance paid on `effective_from`, changed or not, and the new ones: one that is left out is
    /// refused, so nothing ends by mistake.
    pub allowances: Vec<SalaryAllowanceInput>,
    /// 3–300 characters; kept in the employment history and the audit, never logged.
    pub reason: String,
    /// [`EmployeeSalary::version`] read for the day `effective_from`.
    pub expected_version: String,
    /// What was entered for a later date stays, and this change is paid only until then; the rest follows. Needed when
    /// [`EmployeeSalary::later`] is not empty.
    #[serde(default)]
    pub keep_later_changes: bool,
    /// Only for a date in a closed month: `check` of `…/salary-changes/preview`. Saving then also records what the closed months
    /// owe him, as it was shown, for the next run to pay. Without it a closed month is refused (MONTH_CLOSED).
    #[serde(default)]
    pub check: Option<String>,
    /// What it is; kept with the change. A CORRECTION starts in his open payroll month: 409 `effective_from` MONTH_CLOSED before it,
    /// also with `check`, and CORRECTION_SCHEDULED after it. Null = not said.
    #[serde(default)]
    pub kind: Option<SalaryChangeKind>,
    /// Only of a RAISE that was agreed from a closed month and is not paid for it. `effective_from` is then the first day after
    /// his last closed month. Without it a raise dated in closed months is paid for them (`check`).
    #[serde(default)]
    pub past_not_paid: Option<PastNotPaid>,
}

/// An open run that pays him in the month of the change or later.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SalaryChangeRun {
    pub run_id: Uuid,
    /// `YYYY-MM`.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^\d{4}-\d{2}$"))]
    pub month: String,
    pub status: RunStatus,
    /// Its payslips are from before the change. False = not calculated yet (DRAFT).
    pub needs_recalculation: bool,
}

/// The contract pay from a later date on, after an earlier change moved it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MovedSalary {
    pub effective_from: CivilDate,
    pub basic_salary: Money,
    pub housing_allowance: Money,
    pub other_allowances: Money,
}

/// A recorded salary change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeSalaryChange {
    pub id: Uuid,
    /// The new pay, read on its first day.
    pub salary: EmployeeSalary,
    /// Recorded for later already and paying another amount now, because it follows this change; by date.
    pub moved_later: Vec<MovedSalary>,
    /// The open runs to calculate, by month. A trial run that holds him asks for it too and is not named here.
    pub runs: Vec<SalaryChangeRun>,
    /// What closed months owe him, by month; the next run that pays him pays it. Always sent; empty when nothing is owed.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub differences: Vec<RecordedSalaryDifference>,
    /// Its line in the employment history: the paper of the decision belongs to it (`/v1/files`, owner type
    /// `employment_event_paper`).
    pub history_event_id: Uuid,
}

/// The pay of `employee_id` on `on` (default today). Rights: the module text. 404 unknown person; 409 `effective_from`
/// NO_CONTRACT, BEFORE_CONTRACT_START, CONTRACT_ENDED or AFTER_LAST_WORKING_DAY when nothing pays him then.
pub async fn salary_on(
    module: &Payroll,
    caller: &Caller<'_>,
    employee_id: Uuid,
    on: Option<CivilDate>,
) -> Result<EmployeeSalary, AppError> {
    let mut tx = begin(module, caller).await?;
    let on = on.map_or_else(|| module.today(), |day| day.as_naive());
    let state = State::read(&mut tx, employee_id, on).await?;
    let runs = runs_paying(
        &mut tx,
        employee_id,
        month_of(state.contract.start_date)?,
        false,
    )
    .await?;
    let can_change_allowances = may_change_allowances(&mut tx, caller).await?;
    tx.commit().await?;
    state.shown(&runs, can_change_allowances)
}

/// Records the salary of `employee_id` from a date on. Rights and rules: the module text. Refusals: 400 `reason` LENGTH,
/// the amounts NEGATIVE / OUT_OF_RANGE, `allowances` (MISSING with `allowance:<id>`, TOO_MANY), `allowances[i].id`
/// (NOT_PAID_THEN, DUPLICATE), `allowances[i].name_ar` (REQUIRED, NOT_ALLOWED, INVALID_VALUE, RESERVED_NAME,
/// NAME_STOPPED, ALREADY_PAID), `salary` NO_CHANGE; 403; 404 unknown person; 409 `employee_id` OWN_RECORD, `effective_from` as
/// [`salary_on`] and [`MONTH_CLOSED`], `expected_version` STALE_VERSION, `keep_later_changes` [`LATER_PAY_EXISTS`],
/// `month` PAYROLL_BUSY, and those of [`crate::salary_kinds`]. With `check` a date in a closed month is taken or refused as [`crate::salary_preview::preview`] does
/// it, and 409 `check` CHANGED says that the closed months owe something else than what was shown.
pub async fn change(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &EmployeeSalaryChangeInput,
) -> Result<EmployeeSalaryChange, AppError> {
    let mut tx = begin(module, caller).await?;
    let can_change_allowances = may_change_allowances(&mut tx, caller).await?;
    let entity = legal_entity(&mut tx, employee_id).await?;
    let pay = check_fields(input, true)?;
    let (reason, from) = (input.reason.trim(), input.effective_from.as_naive());
    let month = month_of(from)?;
    // The order every other writer keeps: the months of the legal entity, the allowance codes, the person, his runs. A
    // run cannot be opened or move while this is written.
    hold_month_order(&mut tx, entity).await?;
    let mut known = known_allowances(&mut tx).await?;
    pay_changes::hold(&mut tx, caller, employee_id).await?;
    if legal_entity(&mut tx, employee_id).await? != entity {
        return Err(stale());
    }
    hold_allowances(&mut tx, employee_id).await?;
    let runs = runs_paying(&mut tx, employee_id, month, true).await?;

    let state = State::read(&mut tx, employee_id, from).await?;
    crate::salary_kinds::check(&mut tx, &state, input, &runs, module.today()).await?;
    let check = match (last_closed(&runs), &input.check) {
        (Some(run), None) => return Err(month_closed(run)),
        (_, check) => check.as_deref(),
    };
    let (recorded, differences) = match check {
        None => {
            let recorded = write(&mut tx, caller, &state, input, pay, reason, &mut known).await?;
            (recorded, Vec::new())
        }
        Some(check) => {
            let months = SalaryMonths {
                employee_id,
                entity,
                runs: &runs,
            };
            let change = (input, pay, reason);
            months
                .record(module, &mut tx, caller, &state, change, check, &mut known)
                .await?
        }
    };
    let runs: Vec<PersonRun> = runs
        .into_iter()
        .filter(|(_, _, status)| is_open(status))
        .collect();
    let moved_later: Vec<MovedSalary> = recorded
        .moved
        .iter()
        .map(|moved| MovedSalary {
            effective_from: CivilDate::from_naive(moved.from),
            basic_salary: Money::from_halalas(moved.pay.basic_salary),
            housing_allowance: Money::from_halalas(moved.pay.housing_allowance),
            other_allowances: Money::from_halalas(moved.pay.other_allowances),
        })
        .collect();
    let held: Vec<loans::PayRun> = runs
        .iter()
        .map(|(id, month, _)| loans::PayRun {
            id: *id,
            month: *month,
            open: true,
            sent: false,
            trial: false,
            // Only its month counts here.
            bank_file: false,
        })
        .collect();
    LockedMonths
        .recalculate(&mut tx, employee_id, month, &held)
        .await?;

    let after = State::read(&mut tx, employee_id, from).await?;
    let mut open = Vec::with_capacity(runs.len());
    for (run_id, start, status) in &runs {
        let status = RunStatus::from_db(status).ok_or_else(AppError::internal)?;
        open.push(SalaryChangeRun {
            run_id: *run_id,
            month: month_text(*start),
            status,
            needs_recalculation: status == RunStatus::Calculated,
        });
    }
    open.sort_by(|a, b| (&a.month, a.run_id).cmp(&(&b.month, b.run_id)));
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: SALARY_CHANGED,
            entity_type: "contract",
            entity_id: Some(state.contract.contract_id),
            before: Some(state.audited()),
            after: Some({
                let mut after = after.audited();
                after["effective_from"] = json!(input.effective_from);
                after["reason"] = json!(reason);
                after["contract_pay_change_id"] = json!(recorded.id);
                after["kind"] = json!(input.kind);
                // Only the day: the reason is free text about a person, and it
                // stands with the change itself.
                after["past_not_paid"] = json!(
                    input
                        .past_not_paid
                        .as_ref()
                        .map(|past| json!({ "agreed_from": past.agreed_from }))
                );
                after["kept_later_changes"] = json!(state.later.len());
                after["moved_later"] = json!(moved_later);
                after["owed_for_closed_months"] = json!(differences);
                after["runs_to_calculate"] =
                    json!(open.iter().map(|run| run.run_id).collect::<Vec<_>>());
                after
            }),
        },
    )
    .await?;
    let all_runs = runs_paying(
        &mut tx,
        employee_id,
        month_of(after.contract.start_date)?,
        false,
    )
    .await?;
    tx.commit().await?;
    Ok(EmployeeSalaryChange {
        id: recorded.id,
        salary: after.shown(&all_runs, can_change_allowances)?,
        moved_later,
        runs: open,
        differences,
        history_event_id: recorded.history_event_id,
    })
}

/// Checks the new salary against the one in force on its first day and writes both parts of it, contract and allowances. The
/// caller holds the person, his contracts and his allowances.
pub(crate) async fn write(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    state: &State,
    input: &EmployeeSalaryChangeInput,
    pay: PayAmounts,
    reason: &str,
    known: &mut Vec<Known>,
) -> Result<pay_changes::Recorded, AppError> {
    if state.version() != input.expected_version {
        return Err(stale());
    }
    let moves = allowance_moves(state, &input.allowances, |name_ar, name_en| {
        let named = components::named(name_ar, name_en, known)?;
        // The same new name twice in one change is one allowance.
        if known.iter().all(|one| one.code != named.code) {
            known.push(Known {
                code: named.code.clone(),
                name_ar: named.name_ar.clone(),
                name_en: named.name_en.clone(),
                stopped: named.stopped,
            });
        }
        Ok(named)
    })?;
    if pay == state.contract.pay && moves.is_empty() {
        return Err(AppError::validation(vec![field_error(
            "salary",
            "NO_CHANGE",
        )]));
    }
    if !moves.is_empty() {
        caller.require(tx, COMPONENT_MANAGE).await?;
    }
    if !state.later.is_empty() && !input.keep_later_changes {
        return Err(later_exists(&state.later));
    }

    let mut noted = Vec::with_capacity(moves.len());
    for step in &moves {
        noted.push(step.apply(tx, state.employee_id, state.on, state).await?);
    }
    let ended: BTreeMap<String, Option<NaiveDate>> =
        moves.iter().filter_map(AllowanceMove::taken_away).collect();
    let past = input.past_not_paid.as_ref().map(|past| PastNotPaid {
        agreed_from: past.agreed_from,
        reason: past.reason.trim().to_owned(),
    });
    pay_changes::record(
        tx,
        &caller.principal,
        &NewPay {
            employee_id: state.employee_id,
            contract: &state.contract,
            effective_from: state.on,
            pay,
            reason,
            allowances: &noted,
            ended: &ended,
            kind: input.kind,
            past: past.as_ref(),
        },
    )
    .await
}

pub(crate) async fn begin(module: &Payroll, caller: &Caller<'_>) -> Result<TenantTx, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, people::EMPLOYEE_WRITE).await?;
    caller.require(&mut tx, RUN_READ).await?;
    Ok(tx)
}

pub(crate) async fn may_change_allowances(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
) -> Result<bool, AppError> {
    match caller.require(tx, COMPONENT_MANAGE).await {
        Ok(()) => Ok(true),
        Err(error) if error.code == ErrorCode::Forbidden => Ok(false),
        Err(error) => Err(error),
    }
}

pub(crate) async fn legal_entity(tx: &mut TenantTx, employee_id: Uuid) -> Result<Uuid, AppError> {
    people::directory::employee_facts(tx, employee_id)
        .await?
        .map(|facts| facts.legal_entity_id)
        .ok_or_else(AppError::not_found)
}

pub(crate) async fn hold_allowances(tx: &mut TenantTx, employee_id: Uuid) -> Result<(), AppError> {
    sqlx::query(
        "SELECT id FROM payroll_pay_components WHERE tenant_id = $1 AND employee_id = $2 ORDER BY id FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("hold the allowances of a person"))?;
    Ok(())
}

// --- the pay on a day ----------------------------------------------------------------------------

pub(crate) struct State {
    pub(crate) employee_id: Uuid,
    on: NaiveDate,
    pub(crate) contract: PayingContract,
    /// Every recurring component of the person.
    components: Vec<PayComponent>,
    later: Vec<LaterSalary>,
    /// See [`LaterPay::ended_allowances`].
    ended_allowances: Vec<(NaiveDate, String)>,
    /// See [`LaterPay::taken_away`].
    taken_away: BTreeMap<String, NaiveDate>,
    fingerprint: String,
}

impl State {
    pub(crate) async fn read(
        tx: &mut TenantTx,
        employee_id: Uuid,
        on: NaiveDate,
    ) -> Result<Self, AppError> {
        let contract = pay_changes::paying_contract_on(tx, employee_id, on).await?;
        let mut components = components::list_of(tx, employee_id).await?;
        components.sort_by(|a, b| {
            (&a.code, a.effective_from.as_naive(), a.id).cmp(&(
                &b.code,
                b.effective_from.as_naive(),
                b.id,
            ))
        });
        let recorded = pay_changes::later_pay(tx, employee_id, &contract, on).await?;
        let later = later_salaries(on, &recorded, &components);
        Ok(State {
            employee_id,
            on,
            contract,
            components,
            later,
            ended_allowances: recorded.ended_allowances,
            taken_away: recorded.taken_away,
            fingerprint: pay_changes::fingerprint(tx, employee_id).await?,
        })
    }

    fn paid(&self) -> impl Iterator<Item = &PayComponent> {
        self.components.iter().filter(|c| valid_on(c, self.on))
    }

    /// A hash of the day and of everything recorded about the pay: opaque, tells nothing of the amounts.
    fn version(&self) -> String {
        let mut text = format!("{}|{}|{}", self.employee_id, self.on, self.fingerprint);
        for c in &self.components {
            let to = c
                .effective_to
                .map(|day| day.to_string())
                .unwrap_or_default();
            text.push_str(&format!(
                "|{},{},{},{to}",
                c.id,
                c.amount.halalas(),
                c.effective_from
            ));
        }
        digest::digest(&digest::SHA256, text.as_bytes())
            .as_ref()
            .iter()
            .take(16)
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    fn audited(&self) -> serde_json::Value {
        let pay = self.contract.pay;
        let allowances: Vec<_> = self
            .paid()
            .map(|c| json!({ "code": c.code, "amount": c.amount }))
            .collect();
        json!({
            "employee_id": self.employee_id, "basic_salary": pay.basic_salary,
            "housing_allowance": pay.housing_allowance, "other_allowances": pay.other_allowances,
            "allowances": allowances,
        })
    }

    fn shown(
        &self,
        runs: &[PersonRun],
        can_change_allowances: bool,
    ) -> Result<EmployeeSalary, AppError> {
        let pay = self.contract.pay;
        let allowances: Vec<SalaryAllowance> = self
            .paid()
            .map(|c| SalaryAllowance {
                id: c.id,
                code: c.code.clone(),
                name_ar: c.name_ar.clone(),
                name_en: c.name_en.clone(),
                amount: c.amount,
                effective_from: c.effective_from,
                effective_to: c.effective_to,
            })
            .collect();
        let monthly_total = [
            pay.basic_salary,
            pay.housing_allowance,
            pay.other_allowances,
        ]
        .into_iter()
        .chain(allowances.iter().map(|a| a.amount.halalas()))
        .try_fold(0i64, i64::checked_add)
        .ok_or_else(AppError::internal)?;
        let after_closed = match last_closed(runs) {
            Some((_, month, _)) => month.checked_add_months(Months::new(1)),
            None => None,
        };
        let earliest = after_closed.map_or(self.contract.start_date, |day| {
            day.max(self.contract.start_date)
        });
        Ok(EmployeeSalary {
            employee_id: self.employee_id,
            on: CivilDate::from_naive(self.on),
            contract_id: self.contract.contract_id,
            basic_salary: Money::from_halalas(pay.basic_salary),
            housing_allowance: Money::from_halalas(pay.housing_allowance),
            other_allowances: Money::from_halalas(pay.other_allowances),
            allowances,
            monthly_total: Money::from_halalas(monthly_total),
            later: self.later.clone(),
            earliest_change: CivilDate::from_naive(earliest),
            can_change_allowances,
            version: self.version(),
        })
    }
}

/// What starts after `on`, by date and kind: a change with what was entered, a contract with its whole pay, an allowance.
fn later_salaries(
    on: NaiveDate,
    recorded: &LaterPay,
    components: &[PayComponent],
) -> Vec<LaterSalary> {
    let mut later: BTreeMap<(NaiveDate, LaterSalaryKind), Vec<LaterSalaryAmount>> = BTreeMap::new();
    for change in &recorded.changes {
        let entered = [
            (SalaryPart::BasicSalary, change.entered.basic_salary),
            (
                SalaryPart::HousingAllowance,
                change.entered.housing_allowance,
            ),
            (SalaryPart::OtherAllowances, change.entered.other_allowances),
        ];
        let entered = entered.into_iter().filter_map(|(part, amount)| {
            amount.map(|amount| LaterSalaryAmount::of_contract(part, amount))
        });
        // The allowances that end there: entered so, or by their own last day.
        let said = change.allowances.iter().filter(|(_, now)| now.is_none());
        let last = components.iter().filter(|c| {
            c.effective_to
                .is_some_and(|last| last.as_naive().succ_opt() == Some(change.from))
        });
        let ended: BTreeSet<&str> = said
            .map(|(code, _)| code.as_str())
            .chain(last.map(|c| c.code.as_str()))
            .filter(|code| {
                !components
                    .iter()
                    .any(|c| c.code == *code && valid_on(c, change.from))
            })
            .collect();
        let ended = ended.into_iter().map(|code| {
            let names = components.iter().find(|c| c.code == code);
            LaterSalaryAmount {
                part: SalaryPart::Allowance,
                code: Some(code.to_owned()),
                name_ar: names.map(|c| c.name_ar.clone()),
                name_en: names.map(|c| c.name_en.clone()),
                amount: Money::ZERO,
            }
        });
        later.insert(
            (change.from, LaterSalaryKind::SalaryChange),
            entered.chain(ended).collect(),
        );
    }
    for contract in &recorded.contracts {
        later
            .entry((contract.from, LaterSalaryKind::Contract))
            .or_insert_with(|| {
                let pay = contract.pay;
                vec![
                    LaterSalaryAmount::of_contract(SalaryPart::BasicSalary, pay.basic_salary),
                    LaterSalaryAmount::of_contract(
                        SalaryPart::HousingAllowance,
                        pay.housing_allowance,
                    ),
                    LaterSalaryAmount::of_contract(
                        SalaryPart::OtherAllowances,
                        pay.other_allowances,
                    ),
                ]
            });
    }
    for c in components
        .iter()
        .filter(|c| c.effective_from.as_naive() > on)
    {
        later
            .entry((c.effective_from.as_naive(), LaterSalaryKind::Allowance))
            .or_default()
            .push(LaterSalaryAmount::of_allowance(c));
    }
    later
        .into_iter()
        .map(|((date, kind), amounts)| LaterSalary {
            effective_from: CivilDate::from_naive(date),
            kind,
            amounts,
        })
        .collect()
}

// --- checks --------------------------------------------------------------------------------------

pub(crate) fn month_of(day: NaiveDate) -> Result<NaiveDate, AppError> {
    day.with_day(1).ok_or_else(AppError::internal)
}

pub(crate) fn month_text(start: NaiveDate) -> String {
    format!("{:04}-{:02}", start.year(), start.month())
}

/// The last run that takes no change any more. A status this code does not know is closed.
pub(crate) fn last_closed(runs: &[PersonRun]) -> Option<&PersonRun> {
    runs.iter()
        .filter(|(_, _, status)| !is_open(status))
        .max_by_key(|(id, month, _)| (*month, *id))
}

pub(crate) fn is_open(status: &str) -> bool {
    RunStatus::from_db(status).is_some_and(RunStatus::is_open)
}

/// 409 [`MONTH_CLOSED`] that names the month and the status of `run`.
pub(crate) fn month_closed((_, month, status): &PersonRun) -> AppError {
    let mut error = conflict(
        "The payroll of this month was sent, approved, locked or skipped. Choose a date after it.",
        "effective_from",
        MONTH_CLOSED,
    );
    error.details.push(field_error(
        format!("closed_month:{}", month_text(*month)),
        status,
    ));
    error
}

fn later_exists(later: &[LaterSalary]) -> AppError {
    let mut error = conflict(
        "Pay is recorded that starts after this date. What was entered for it stays, and this change is paid only until then.",
        "keep_later_changes",
        LATER_PAY_EXISTS,
    );
    for later in later {
        let field = format!("later_pay:{}", later.effective_from);
        error
            .details
            .push(field_error(field.clone(), later.kind.code()));
        error.details.extend(later.amounts.iter().map(|amount| {
            field_error(
                format!("{field}:{}", amount.named()),
                &amount.amount.halalas().to_string(),
            )
        }));
    }
    error
}

fn stale() -> AppError {
    conflict(
        "The pay of this person changed, or was read for another day. Read it again.",
        "expected_version",
        STALE_VERSION,
    )
}

fn amount_problem(amount: Money) -> Option<&'static str> {
    match amount.halalas() {
        amount if amount < 0 => Some("NEGATIVE"),
        amount if amount > MAX_AMOUNT => Some("OUT_OF_RANGE"),
        _ => None,
    }
}

/// What can be said without reading anything; a preview needs no reason yet.
pub(crate) fn check_fields(
    input: &EmployeeSalaryChangeInput,
    with_reason: bool,
) -> Result<PayAmounts, AppError> {
    let mut problems: Vec<FieldError> = [
        ("basic_salary", input.basic_salary),
        ("housing_allowance", input.housing_allowance),
        ("other_allowances", input.other_allowances),
    ]
    .into_iter()
    .filter_map(|(field, amount)| amount_problem(amount).map(|code| field_error(field, code)))
    .collect();
    if with_reason && !REASON.contains(&input.reason.trim().chars().count()) {
        problems.push(field_error("reason", "LENGTH"));
    }
    if input.allowances.len() > MAX_ALLOWANCES {
        problems.push(field_error("allowances", "TOO_MANY"));
    }
    for (index, allowance) in input.allowances.iter().enumerate() {
        let mut fail = |field: &str, code: &str| {
            problems.push(field_error(format!("allowances[{index}].{field}"), code));
        };
        if let Some(code) = amount_problem(allowance.amount) {
            fail("amount", code);
        }
        let name_ar = allowance.name_ar.as_deref().map(str::trim);
        let name_en = allowance.name_en.as_deref().map(str::trim);
        if allowance.id.is_some() {
            if name_ar.is_some() {
                fail("name_ar", "NOT_ALLOWED");
            }
            if name_en.is_some() {
                fail("name_en", "NOT_ALLOWED");
            }
            continue;
        }
        if allowance.amount.halalas() == 0 {
            fail("amount", "OUT_OF_RANGE");
        }
        match name_ar {
            None | Some("") => fail("name_ar", "REQUIRED"),
            Some(name) => {
                if let Some(code) = name_problem(name) {
                    fail("name_ar", code);
                }
            }
        }
        if let Some(code) = name_en
            .filter(|name| !name.is_empty())
            .and_then(name_problem)
        {
            fail("name_en", code);
        }
    }
    if problems.is_empty() {
        Ok(PayAmounts {
            basic_salary: input.basic_salary.halalas(),
            housing_allowance: input.housing_allowance.halalas(),
            other_allowances: input.other_allowances.halalas(),
        })
    } else {
        Err(AppError::validation(problems))
    }
}

/// What happens to one recurring allowance.
#[derive(Debug, Clone, PartialEq, Eq)]
enum AllowanceMove {
    /// This one is paid until the day before, then `amount` (0 = nothing).
    Change {
        from: PayComponent,
        amount: i64,
    },
    Add {
        named: Named,
        amount: i64,
    },
}

impl AllowanceMove {
    /// Code and last day of an allowance that is no longer paid from the day of the change.
    fn taken_away(&self) -> Option<(String, Option<NaiveDate>)> {
        match self {
            AllowanceMove::Change { from: old, amount } if *amount == 0 => Some((
                old.code.clone(),
                old.effective_to.map(|last| last.as_naive()),
            )),
            _ => None,
        }
    }

    /// Writes it; (code, amount before, after) for the history.
    async fn apply(
        &self,
        tx: &mut TenantTx,
        employee_id: Uuid,
        from: NaiveDate,
        state: &State,
    ) -> Result<(String, Option<i64>, Option<i64>), AppError> {
        match self {
            AllowanceMove::Change { from: old, amount } => {
                components::end_before(tx, old, from).await?;
                if *amount > 0 {
                    let named = Named {
                        code: old.code.clone(),
                        name_ar: old.name_ar.clone(),
                        name_en: old.name_en.clone(),
                        // Who has an allowance keeps it, also one the company switched off.
                        stopped: false,
                    };
                    let to = old.effective_to.map(|day| day.as_naive());
                    components::insert(tx, employee_id, &named, *amount, from, to).await?;
                }
                Ok((
                    old.code.clone(),
                    Some(old.amount.halalas()),
                    (*amount > 0).then_some(*amount),
                ))
            }
            AllowanceMove::Add { named, amount } => {
                // The same allowance recorded for later takes over on its day: never paid twice. One that a later change ends
                // ends there too, also when an earlier change took it away in between. One that was taken away from this
                // same day keeps the last day it had (q970-14).
                let starts = state
                    .components
                    .iter()
                    .filter(|c| c.code == named.code)
                    .map(|c| c.effective_from.as_naive());
                let ends = state.ended_allowances.iter();
                let ends = ends.filter(|(_, code)| *code == named.code);
                let to = starts
                    .chain(ends.map(|(day, _)| *day))
                    .filter(|day| *day > from)
                    .min()
                    .and_then(|start| start.pred_opt())
                    .into_iter()
                    .chain(state.taken_away.get(&named.code).copied())
                    .min();
                components::insert(tx, employee_id, named, *amount, from, to).await?;
                Ok((named.code.clone(), None, Some(*amount)))
            }
        }
    }
}

/// What the sent allowances change of the ones paid on the day. Every paid one must be there.
fn allowance_moves(
    state: &State,
    sent: &[SalaryAllowanceInput],
    mut name: impl FnMut(&str, Option<String>) -> Result<Named, AppError>,
) -> Result<Vec<AllowanceMove>, AppError> {
    let mut waiting: HashMap<Uuid, &PayComponent> = state.paid().map(|c| (c.id, c)).collect();
    let mut codes: BTreeSet<String> = state.paid().map(|c| c.code.clone()).collect();
    let mut seen: BTreeSet<Uuid> = BTreeSet::new();
    let mut problems = Vec::new();
    let mut moves = Vec::new();
    for (index, allowance) in sent.iter().enumerate() {
        let amount = allowance.amount.halalas();
        if let Some(id) = allowance.id {
            let repeated = !seen.insert(id);
            match waiting.remove(&id) {
                Some(old) if old.amount.halalas() != amount => moves.push(AllowanceMove::Change {
                    from: old.clone(),
                    amount,
                }),
                Some(_) => {}
                None => {
                    let code = if repeated {
                        "DUPLICATE"
                    } else {
                        "NOT_PAID_THEN"
                    };
                    problems.push(field_error(format!("allowances[{index}].id"), code));
                }
            }
            continue;
        }
        let trimmed = |text: &Option<String>| {
            let text = text.as_deref().map(str::trim).unwrap_or_default();
            (!text.is_empty()).then(|| text.to_owned())
        };
        let name_ar = trimmed(&allowance.name_ar).unwrap_or_default();
        let named = name(&name_ar, trimmed(&allowance.name_en))?;
        if named.stopped {
            problems.push(field_error(
                format!("allowances[{index}].name_ar"),
                components::NAME_STOPPED,
            ));
        } else if codes.insert(named.code.clone()) {
            moves.push(AllowanceMove::Add { named, amount });
        } else {
            problems.push(field_error(
                format!("allowances[{index}].name_ar"),
                "ALREADY_PAID",
            ));
        }
    }
    let mut missing: Vec<Uuid> = waiting.into_keys().collect();
    if !missing.is_empty() {
        missing.sort_unstable();
        problems.push(field_error("allowances", "MISSING"));
        problems.extend(
            missing
                .iter()
                .map(|id| field_error(format!("allowance:{id}"), "MISSING")),
        );
    }
    if problems.is_empty() {
        Ok(moves)
    } else {
        Err(AppError::validation(problems))
    }
}
