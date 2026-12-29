//! Change a person's salary from a date (T-0278 S0): the basic salary and the fixed allowances of his contract and his
//! recurring allowances, in one transaction, with a reason. [`salary_on`] reads the pay of a day to fill the form.
//!
//! - **Past months keep their amounts.** The contract row is not changed: `people::pay_changes` writes the new pay with its
//!   first day (migration 0127). A recurring allowance ends the day before and goes on as a new row.
//! - **A change inside a month** is paid by the rule of this module (`people::payroll::employees_for_period`,
//!   [`crate::components::recurring_on`]): the month is paid by what is in force on the person's last paid day of it, so
//!   the WHOLE month gets the new pay. Nothing is split by days.
//! - **Closed months.** The date must come after the last month whose run pays him and is sent, approved, locked or
//!   skipped: 409 [`MONTH_CLOSED`]. A skipped month counts as closed, as for a loan ([`crate::time_locks`]): its wages
//!   were paid outside and are never paid again here.
//! - **What is recorded for later** (another change, a renewal, an allowance that starts) stays and wins from its own day:
//!   409 [`LATER_PAY_EXISTS`] names the dates until the caller says `keep_later_changes`.
//! - **Runs.** Every calculated run from that month on that pays him asks for a new calculation; the answer names the
//!   open runs. The runs are held as a loan change holds them, so sending or locking one never passes this change.
//! - **Two people at once.** `expected_version` is the version of the pay on the SAME date ([`salary_on`]); anything
//!   recorded in between, or the version of another date, is 409 STALE_VERSION.
//!
//! Rights: `people.employee.write` (it changes a contract's pay today) and `payroll.run.read` (it shows allowances and
//! runs), both for the whole company; a changed recurring allowance also needs `payroll.component.manage`. Never on one's
//! own record (409 OWN_RECORD). The amounts and the reason are audited and never logged.

use std::collections::{BTreeSet, HashMap};

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{Datelike, Months, NaiveDate};
use db::TenantTx;
use kernel::{AppError, CivilDate, ErrorCode, FieldError, Money};
use loans::PayrollMonths;
use people::pay_changes::{self, LaterPay, NewPay, PayAmounts, PayingContract};
use ring::digest;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::components::{
    self, MAX_AMOUNT, Named, PayComponent, known_allowances, name_problem, valid_on,
};
use crate::month_order::hold_month_order;
use crate::runs::RunStatus;
use crate::time_locks::{LockedMonths, PersonRun, runs_paying};
use crate::{COMPONENT_MANAGE, Payroll, RUN_READ, conflict, field_error, query_failed};

pub const SALARY_CHANGED: Action = Action::new("payroll.salary.change");

/// 409 detail code (field `effective_from`): a run that pays the person in this month or a later one is sent, approved,
/// locked or skipped; detail `closed_month:<YYYY-MM>` = the last such month with the status of its run.
pub const MONTH_CLOSED: &str = "MONTH_CLOSED";
/// 409 detail code (field `keep_later_changes`): pay is recorded that starts after the date; one detail
/// `later_pay:<YYYY-MM-DD>` for each (SALARY_CHANGE, CONTRACT, ALLOWANCE).
pub const LATER_PAY_EXISTS: &str = "LATER_PAY_EXISTS";
/// 409 detail code (field `expected_version`).
pub const STALE_VERSION: &str = "STALE_VERSION";

/// Characters of the reason (migration 0127 CHECK).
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LaterSalary {
    pub effective_from: CivilDate,
    pub kind: LaterSalaryKind,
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
    /// What is recorded for later stays as it is, and this change is paid only until then. Needed when
    /// [`EmployeeSalary::later`] is not empty.
    #[serde(default)]
    pub keep_later_changes: bool,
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

/// A recorded salary change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeSalaryChange {
    pub id: Uuid,
    /// The new pay, read on its first day.
    pub salary: EmployeeSalary,
    /// The open runs to calculate, by month. A trial run that holds him asks for it too and is not named here.
    pub runs: Vec<SalaryChangeRun>,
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
/// ALREADY_PAID), `salary` NO_CHANGE; 403; 404 unknown person; 409 `employee_id` OWN_RECORD, `effective_from` as
/// [`salary_on`] and [`MONTH_CLOSED`], `expected_version` STALE_VERSION, `keep_later_changes` [`LATER_PAY_EXISTS`],
/// `month` PAYROLL_BUSY.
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
    let pay = check_fields(input)?;
    let (reason, from) = (input.reason.trim(), input.effective_from.as_naive());
    let month = month_of(from)?;
    // The order every other writer keeps: the months of the legal entity, the allowance codes, the person, his runs. A
    // run cannot be opened or move while this is written.
    hold_month_order(&mut tx, entity).await?;
    let known = known_allowances(&mut tx).await?;
    pay_changes::hold(&mut tx, caller, employee_id).await?;
    if legal_entity(&mut tx, employee_id).await? != entity {
        return Err(stale());
    }
    hold_allowances(&mut tx, employee_id).await?;
    let runs = runs_paying(&mut tx, employee_id, month, true).await?;

    let state = State::read(&mut tx, employee_id, from).await?;
    refuse_closed(&runs)?;
    if state.version() != input.expected_version {
        return Err(stale());
    }
    let moves = allowance_moves(&state, &input.allowances, |name_ar, name_en| {
        components::named(name_ar, name_en, &known)
    })?;
    if pay == state.contract.pay && moves.is_empty() {
        return Err(AppError::validation(vec![field_error(
            "salary",
            "NO_CHANGE",
        )]));
    }
    if !moves.is_empty() {
        caller.require(&mut tx, COMPONENT_MANAGE).await?;
    }
    if !state.later.is_empty() && !input.keep_later_changes {
        return Err(later_exists(&state.later));
    }

    let mut noted = Vec::with_capacity(moves.len());
    for step in &moves {
        noted.push(
            step.apply(&mut tx, employee_id, from, &state.components)
                .await?,
        );
    }
    let (id, history_event_id) = pay_changes::record(
        &mut tx,
        &caller.principal,
        &NewPay {
            employee_id,
            contract: &state.contract,
            effective_from: from,
            pay,
            reason,
            allowances: &noted,
        },
    )
    .await?;
    let held: Vec<loans::PayRun> = runs
        .iter()
        .map(|(id, month, _)| loans::PayRun {
            id: *id,
            month: *month,
            open: true,
            trial: false,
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
                after["contract_pay_change_id"] = json!(id);
                after["kept_later_changes"] = json!(state.later.len());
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
        id,
        salary: after.shown(&all_runs, can_change_allowances)?,
        runs: open,
        history_event_id,
    })
}

async fn begin(module: &Payroll, caller: &Caller<'_>) -> Result<TenantTx, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, people::EMPLOYEE_WRITE).await?;
    caller.require(&mut tx, RUN_READ).await?;
    Ok(tx)
}

async fn may_change_allowances(tx: &mut TenantTx, caller: &Caller<'_>) -> Result<bool, AppError> {
    match caller.require(tx, COMPONENT_MANAGE).await {
        Ok(()) => Ok(true),
        Err(error) if error.code == ErrorCode::Forbidden => Ok(false),
        Err(error) => Err(error),
    }
}

async fn legal_entity(tx: &mut TenantTx, employee_id: Uuid) -> Result<Uuid, AppError> {
    people::directory::employee_facts(tx, employee_id)
        .await?
        .map(|facts| facts.legal_entity_id)
        .ok_or_else(AppError::not_found)
}

async fn hold_allowances(tx: &mut TenantTx, employee_id: Uuid) -> Result<(), AppError> {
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

struct State {
    employee_id: Uuid,
    on: NaiveDate,
    contract: PayingContract,
    /// Every recurring component of the person.
    components: Vec<PayComponent>,
    later: Vec<LaterSalary>,
    fingerprint: String,
}

impl State {
    async fn read(tx: &mut TenantTx, employee_id: Uuid, on: NaiveDate) -> Result<Self, AppError> {
        let contract = pay_changes::paying_contract_on(tx, employee_id, on).await?;
        let mut components = components::list_of(tx, employee_id).await?;
        components.sort_by(|a, b| {
            (&a.code, a.effective_from.as_naive(), a.id).cmp(&(
                &b.code,
                b.effective_from.as_naive(),
                b.id,
            ))
        });
        let mut later: BTreeSet<(NaiveDate, LaterSalaryKind)> =
            pay_changes::later_pay(tx, employee_id, contract.contract_id, on)
                .await?
                .into_iter()
                .map(|later| match later {
                    LaterPay::Change(date) => (date, LaterSalaryKind::SalaryChange),
                    LaterPay::Contract(date) => (date, LaterSalaryKind::Contract),
                })
                .collect();
        later.extend(
            components
                .iter()
                .map(|c| (c.effective_from.as_naive(), LaterSalaryKind::Allowance))
                .filter(|(date, _)| *date > on),
        );
        Ok(State {
            employee_id,
            on,
            contract,
            components,
            later: later
                .into_iter()
                .map(|(date, kind)| LaterSalary {
                    effective_from: CivilDate::from_naive(date),
                    kind,
                })
                .collect(),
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

// --- checks --------------------------------------------------------------------------------------

fn month_of(day: NaiveDate) -> Result<NaiveDate, AppError> {
    day.with_day(1).ok_or_else(AppError::internal)
}

fn month_text(start: NaiveDate) -> String {
    format!("{:04}-{:02}", start.year(), start.month())
}

/// The last run that takes no change any more. A status this code does not know is closed.
fn last_closed(runs: &[PersonRun]) -> Option<&PersonRun> {
    let open = |status: &str| RunStatus::from_db(status).is_some_and(RunStatus::is_open);
    runs.iter()
        .filter(|(_, _, status)| !open(status))
        .max_by_key(|(id, month, _)| (*month, *id))
}

fn refuse_closed(runs: &[PersonRun]) -> Result<(), AppError> {
    let Some((_, month, status)) = last_closed(runs) else {
        return Ok(());
    };
    let mut error = conflict(
        "The payroll of this month was sent, approved, locked or skipped. Choose a date after it.",
        "effective_from",
        MONTH_CLOSED,
    );
    error.details.push(field_error(
        format!("closed_month:{}", month_text(*month)),
        status,
    ));
    Err(error)
}

fn later_exists(later: &[LaterSalary]) -> AppError {
    let mut error = conflict(
        "Pay is recorded that starts after this date. It stays, and this change is paid only until then.",
        "keep_later_changes",
        LATER_PAY_EXISTS,
    );
    error.details.extend(later.iter().map(|later| {
        field_error(
            format!("later_pay:{}", later.effective_from),
            later.kind.code(),
        )
    }));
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

/// What can be said without reading anything.
fn check_fields(input: &EmployeeSalaryChangeInput) -> Result<PayAmounts, AppError> {
    let mut problems: Vec<FieldError> = [
        ("basic_salary", input.basic_salary),
        ("housing_allowance", input.housing_allowance),
        ("other_allowances", input.other_allowances),
    ]
    .into_iter()
    .filter_map(|(field, amount)| amount_problem(amount).map(|code| field_error(field, code)))
    .collect();
    if !REASON.contains(&input.reason.trim().chars().count()) {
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
    /// Writes it; (code, amount before, after) for the history.
    async fn apply(
        &self,
        tx: &mut TenantTx,
        employee_id: Uuid,
        from: NaiveDate,
        all: &[PayComponent],
    ) -> Result<(String, Option<i64>, Option<i64>), AppError> {
        match self {
            AllowanceMove::Change { from: old, amount } => {
                components::end_before(tx, old, from).await?;
                if *amount > 0 {
                    let named = Named {
                        code: old.code.clone(),
                        name_ar: old.name_ar.clone(),
                        name_en: old.name_en.clone(),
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
                // The same allowance recorded for later takes over on its day: never paid twice.
                let to = all
                    .iter()
                    .filter(|c| c.code == named.code && c.effective_from.as_naive() > from)
                    .map(|c| c.effective_from.as_naive())
                    .min()
                    .and_then(|start| start.pred_opt());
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
    name: impl Fn(&str, Option<String>) -> Named,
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
        let named = name(&name_ar, trimmed(&allowance.name_en));
        if codes.insert(named.code.clone()) {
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
