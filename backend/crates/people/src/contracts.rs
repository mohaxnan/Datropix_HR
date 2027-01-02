//! Employment contracts: type, dates, probation end (max 180 days, Labor Law Art. 53), weekly
//! hours, pay components in integer halalas. Never deleted. A create writes CONTRACT_CHANGE; an
//! update writes SALARY_CHANGE when pay changes, else CONTRACT_CHANGE when anything changes.
//!
//! The kind of employment (T-0244 S8) is DECLARED as the written contract says: part-time = fewer hours than half
//! of the establishment's usual daily hours (Labor Law Art. 2), always a written fixed-term contract (Implementing
//! Regulation Art. 27 first (1): 400, and a table CHECK). The hours never decide the kind: they only give
//! [`HoursWarning`] (knowledge/payroll-exports-and-part-time.md D3). Whether the contract grants the end-of-service
//! award is its own flag, true for full-time and false for part-time unless HR says otherwise (D5).

use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Days, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, Money, Timestamp};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::common::{Check, conflict, query_failed, today, write_failed};
use crate::employees::ensure_exists;
use crate::events::{self, EmploymentEventType, FieldChange, change};
use crate::housing_item;
use crate::{Ctx, EMPLOYEE_READ, EMPLOYEE_WRITE};

pub const CONTRACT_CREATE: Action = Action::new("people.contract.create");
pub const CONTRACT_UPDATE: Action = Action::new("people.contract.update");
const ENTITY_TYPE: &str = "contract";
/// Longest probation (Labor Law Art. 53: at most 180 days).
pub const MAX_PROBATION_DAYS: u64 = 180;
/// The usual working day when the establishment has not said otherwise (Labor Law Art. 98: eight hours).
pub const DEFAULT_USUAL_DAILY_HOURS: i16 = 8;
/// 400 code on `eos_applies`: a FULL_TIME contract always grants the end-of-service award (Labor Law Arts. 84, 8).
pub const EOS_REQUIRED_FULL_TIME: &str = "EOS_REQUIRED_FULL_TIME";

/// 409 code on a pay field: the pay of this contract changes from a date (T-0278), so an amount of the whole contract
/// would rewrite what past months paid. Use the salary change (`payroll::salary`).
pub const PAY_CHANGED_FROM_DATE: &str = "PAY_CHANGED_FROM_DATE";

/// One amount of a row of `contracts` as it is paid today: before the start the one of the first day, after the end the
/// one of the last day (the rule of [`crate::pay_changes`]).
macro_rules! paid_today {
    ($column:literal) => {
        concat!(
            "COALESCE((SELECT cpc.",
            $column,
            " FROM contract_pay_changes cpc WHERE cpc.tenant_id = contracts.tenant_id \
                AND cpc.contract_id = contracts.id AND cpc.effective_from <= GREATEST(contracts.start_date, \
                    LEAST((now() AT TIME ZONE 'Asia/Riyadh')::date, contracts.end_date)) \
              ORDER BY cpc.effective_from DESC, cpc.change_no DESC LIMIT 1), contracts.",
            $column,
            ") AS ",
            $column,
            ", "
        )
    };
}

macro_rules! columns {
    () => {
        concat!(
        "id, employee_id, contract_type, start_date, end_date, probation_end_date, weekly_hours, ",
        paid_today!("basic_salary"),
        paid_today!("housing_allowance"),
        paid_today!("other_allowances"),
        "EXISTS (SELECT 1 FROM contract_pay_changes cpc WHERE cpc.tenant_id = contracts.tenant_id \
                 AND cpc.contract_id = contracts.id) AS pay_is_dated, \
         employment_kind, work_days_per_week, eos_applies, \
         (SELECT le.usual_daily_hours FROM employees e JOIN legal_entities le \
            ON le.tenant_id = e.tenant_id AND le.id = e.legal_entity_id \
          WHERE e.tenant_id = contracts.tenant_id AND e.id = contracts.employee_id) AS usual_daily_hours, \
         created_at, updated_at"
        )
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ContractType {
    Fixed,
    Indefinite,
}

impl ContractType {
    pub(crate) fn db_value(self) -> &'static str {
        match self {
            ContractType::Fixed => "FIXED",
            ContractType::Indefinite => "INDEFINITE",
        }
    }

    pub(crate) fn from_db(value: &str) -> Self {
        if value == "FIXED" {
            ContractType::Fixed
        } else {
            ContractType::Indefinite
        }
    }
}

/// Full time or part time, as the written contract says (T-0244 S8).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EmploymentKind {
    #[default]
    FullTime,
    /// Fewer hours than half of the establishment's usual daily hours (Labor Law Art. 2); always a FIXED contract.
    PartTime,
}

impl EmploymentKind {
    pub fn db_value(self) -> &'static str {
        match self {
            EmploymentKind::FullTime => "FULL_TIME",
            EmploymentKind::PartTime => "PART_TIME",
        }
    }

    pub fn from_db(value: &str) -> Self {
        if value == "PART_TIME" {
            EmploymentKind::PartTime
        } else {
            EmploymentKind::FullTime
        }
    }

    /// The end-of-service award a contract of this kind grants unless HR says otherwise (D5).
    pub const fn default_eos_applies(self) -> bool {
        matches!(self, EmploymentKind::FullTime)
    }
}

/// The hours of a contract do not look like its declared kind (only a warning: the kind is what the contract says).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum HoursWarning {
    /// PART_TIME, but the daily hours (weekly hours / work days) are at least half of the usual day.
    PartTimeHoursNotBelowHalf,
    /// FULL_TIME, but the daily hours are below half of the usual day.
    FullTimeHoursBelowHalf,
    /// PART_TIME without `work_days_per_week`: the daily hours cannot be checked.
    WorkDaysMissing,
}

/// The warning of a contract's hours against the establishment's usual day (`usual_daily_hours`, 1–8). Compared in
/// whole numbers: daily hours < half the usual day  ⇔  2 × weekly hours < usual day × work days.
pub fn hours_warning(
    kind: EmploymentKind,
    weekly_hours: i32,
    work_days_per_week: Option<i16>,
    usual_daily_hours: i16,
) -> Option<HoursWarning> {
    let Some(days) = work_days_per_week.filter(|days| *days > 0) else {
        return (kind == EmploymentKind::PartTime).then_some(HoursWarning::WorkDaysMissing);
    };
    let below_half = 2 * i64::from(weekly_hours) < i64::from(usual_daily_hours) * i64::from(days);
    match kind {
        EmploymentKind::PartTime if !below_half => Some(HoursWarning::PartTimeHoursNotBelowHalf),
        EmploymentKind::FullTime if below_half => Some(HoursWarning::FullTimeHoursBelowHalf),
        _ => None,
    }
}

/// The writable fields of a contract (create and full replace).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ContractInput {
    pub contract_type: ContractType,
    pub start_date: CivilDate,
    /// Required for FIXED, must be null for INDEFINITE; not before `start_date`.
    pub end_date: Option<CivilDate>,
    /// Not before `start_date`, at most 180 days after it.
    pub probation_end_date: Option<CivilDate>,
    /// 1–72.
    #[cfg_attr(feature = "openapi", schema(minimum = 1, maximum = 72))]
    pub weekly_hours: i32,
    /// Monthly basic salary in halalas, ≥ 0.
    pub basic_salary: Money,
    /// Monthly housing allowance in halalas, ≥ 0.
    pub housing_allowance: Money,
    /// Other monthly allowances in halalas, ≥ 0.
    pub other_allowances: Money,
    /// FULL_TIME / PART_TIME as the written contract says (T-0244 S8). Omitted: FULL_TIME on create, unchanged on
    /// update. PART_TIME needs a FIXED contract: 400 `contract_type` PART_TIME_FIXED_ONLY (also when an
    /// update or a renewal keeps a PART_TIME kind).
    #[serde(default)]
    pub employment_kind: Option<EmploymentKind>,
    /// Working days a week, 1–7 (OUT_OF_RANGE). Omitted: none on create, unchanged on update; null clears it.
    #[cfg_attr(feature = "openapi", schema(value_type = Option<i16>, minimum = 1, maximum = 7))]
    #[serde(default, deserialize_with = "crate::common::present")]
    pub work_days_per_week: Option<Option<i16>>,
    /// The contract grants the end-of-service award. Omitted: true for FULL_TIME, false for PART_TIME on create and
    /// whenever the kind changes; unchanged otherwise. FULL_TIME needs true (Labor Law Arts. 84 and 8): false is
    /// 400 `eos_applies` EOS_REQUIRED_FULL_TIME (also when an update or a renewal keeps a FULL_TIME kind).
    #[serde(default)]
    pub eos_applies: Option<bool>,
}

/// A contract.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Contract {
    pub id: Uuid,
    pub employee_id: Uuid,
    pub contract_type: ContractType,
    pub start_date: CivilDate,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub end_date: Option<CivilDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub probation_end_date: Option<CivilDate>,
    pub weekly_hours: i32,
    /// This and the two allowances: as paid today; before the contract starts the pay of its first day, after it ended
    /// the one of its last day (T-0278).
    pub basic_salary: Money,
    pub housing_allowance: Money,
    pub other_allowances: Money,
    /// basic + housing + other.
    pub total_salary: Money,
    /// T-0278: the pay changes from a date (also one still ahead), so the three amounts cannot be edited here: 409
    /// PAY_CHANGED_FROM_DATE. Always sent (not required in the contract so that older mocks stay valid).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub pay_is_dated: bool,
    /// T-0244 S8. Always sent (not required in the contract so that older clients and mocks stay valid).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub employment_kind: EmploymentKind,
    /// T-0244 S8, null when not recorded. Always sent (see `employment_kind`).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub work_days_per_week: Option<i16>,
    /// T-0244 S8: the contract grants the end-of-service award. Always sent (see `employment_kind`).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub eos_applies: bool,
    /// T-0244 S8: the hours do not look like the declared kind (a warning, never a refusal); null when they do.
    /// Always sent (see `employment_kind`).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub hours_warning: Option<HoursWarning>,
    /// The line this save wrote into the employment history: the paper of the decision belongs to it
    /// (`/v1/files`, owner type `employment_event_paper`). Left out when nothing changed, and in lists.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub history_event_id: Option<Uuid>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// An employee's contracts, newest start first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ContractList {
    pub items: Vec<Contract>,
}

/// Needs `people.employee.read`. 404 when the employee is not one of the company's.
pub async fn list(ctx: &Ctx<'_>, employee_id: Uuid) -> Result<ContractList, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    ctx.caller.require(&mut tx, EMPLOYEE_READ).await?;
    ensure_exists(&mut tx, employee_id).await?;
    let rows = sqlx::query(concat!(
        "SELECT ",
        columns!(),
        " FROM contracts WHERE tenant_id = $1 AND employee_id = $2 ORDER BY start_date DESC, id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list contracts"))?;
    tx.commit().await?;
    let items = rows
        .iter()
        .map(to_contract)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read contract"))?;
    Ok(ContractList { items })
}

/// Needs `people.employee.write`. Audited.
pub async fn create(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &ContractInput,
) -> Result<Contract, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    ctx.caller.require(&mut tx, EMPLOYEE_WRITE).await?;
    let contract = create_in(&mut tx, ctx, meta, employee_id, input).await?;
    tx.commit().await?;
    Ok(contract)
}

/// [`create`] in the caller's transaction, after his check of `people.employee.write` (also used to
/// finish a draft, T-0210).
pub(crate) async fn create_in(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &ContractInput,
) -> Result<Contract, AppError> {
    validate(input)?;
    let kind = input.employment_kind.unwrap_or_default();
    refuse_full_time_without_award(
        kind,
        input.eos_applies.unwrap_or(kind.default_eos_applies()),
    )?;
    ensure_exists(tx, employee_id).await?;
    refuse_open_ended_for_non_saudi(tx, employee_id, input).await?;
    let contract = insert(tx, employee_id, input).await?;
    record(
        tx,
        ctx,
        meta,
        CONTRACT_CREATE,
        contract.id,
        None,
        Some(snapshot(&contract)),
    )
    .await?;
    Ok(contract)
}

pub(crate) async fn insert(
    tx: &mut TenantTx,
    employee_id: Uuid,
    input: &ContractInput,
) -> Result<Contract, AppError> {
    insert_with(tx, employee_id, input, None).await
}

/// What a renewal made by a decision (T-0211) adds to the new contract: the contract it continues,
/// its number in the row of renewals, the start of the first term and the renewal clause it keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Renewal {
    pub from: Uuid,
    pub renewal_no: i32,
    pub first_term_start: NaiveDate,
    pub clause_months: Option<i32>,
}

/// [`insert`], with the renewal columns when `renewal` is given.
pub(crate) async fn insert_with(
    tx: &mut TenantTx,
    employee_id: Uuid,
    input: &ContractInput,
    renewal: Option<Renewal>,
) -> Result<Contract, AppError> {
    let kind = input.employment_kind.unwrap_or_default();
    housing_item::refuse_when_off(
        tx,
        employee_id,
        input.end_date.map(|date| date.as_naive()),
        input.housing_allowance.halalas(),
    )
    .await?;
    let row = sqlx::query(concat!(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, end_date, probation_end_date, \
           weekly_hours, basic_salary, housing_allowance, other_allowances, renewed_from_contract_id, renewal_no, \
           first_term_start_date, renewal_clause_months, employment_kind, work_days_per_week, eos_applies) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17) RETURNING ",
        columns!()
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(input.contract_type.db_value())
    .bind(input.start_date.as_naive())
    .bind(input.end_date.map(|date| date.as_naive()))
    .bind(input.probation_end_date.map(|date| date.as_naive()))
    .bind(input.weekly_hours)
    .bind(input.basic_salary.halalas())
    .bind(input.housing_allowance.halalas())
    .bind(input.other_allowances.halalas())
    .bind(renewal.map(|r| r.from))
    .bind(renewal.map_or(0, |r| r.renewal_no))
    .bind(renewal.map(|r| r.first_term_start))
    .bind(renewal.and_then(|r| r.clause_months))
    .bind(kind.db_value())
    .bind(input.work_days_per_week.flatten())
    .bind(input.eos_applies.unwrap_or(kind.default_eos_applies()))
    .fetch_one(&mut **tx)
    .await
    .map_err(write_failed("create contract", &[]))?;
    let mut contract = to_contract(&row).map_err(query_failed("read contract"))?;
    let line = events::append(
        tx,
        employee_id,
        EmploymentEventType::ContractChange,
        input.start_date.as_naive(),
        &pay_changes(None, &contract),
    )
    .await?;
    contract.history_event_id = Some(line);
    Ok(contract)
}

/// Replaces every writable field. Needs `people.employee.write`. Audited when something changes.
/// A new start or probation end forgets the probation periods the contract named (T-0211): they
/// were counted from the old ones; HR names them again on the end terms.
/// Once the pay changes from a date (T-0278), the amounts sent back unchanged keep the pay as it is recorded and another
/// amount is 409 [`PAY_CHANGED_FROM_DATE`]: the row holds the pay of the first day, which past months were paid by.
pub async fn update(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    id: Uuid,
    input: &ContractInput,
) -> Result<Contract, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    ctx.caller.require(&mut tx, EMPLOYEE_WRITE).await?;
    validate(input)?;
    // First the person, as a salary change does: the pay read below is then the one that stands.
    crate::employees::lock(&mut tx, employee_id).await?;
    let before = find(&mut tx, employee_id, id)
        .await?
        .ok_or_else(AppError::not_found)?;
    refuse_other_pay(&before, input)?;
    refuse_open_ended_for_non_saudi(&mut tx, employee_id, input).await?;
    let kind = input.employment_kind.unwrap_or(before.employment_kind);
    if kind == EmploymentKind::PartTime && input.contract_type != ContractType::Fixed {
        // A part-time contract kept as it was cannot become open-ended either (the table refuses it too).
        let mut check = Check::default();
        check.fail("contract_type", "PART_TIME_FIXED_ONLY");
        check.finish()?;
    }
    let eos_applies = match input.eos_applies {
        Some(applies) => applies,
        None if kind != before.employment_kind => kind.default_eos_applies(),
        None => before.eos_applies,
    };
    refuse_full_time_without_award(kind, eos_applies)?;
    let work_days = input
        .work_days_per_week
        .unwrap_or(before.work_days_per_week);
    let end = input.end_date.map(|date| date.as_naive());
    // A later end brings the salary changes up to it into force.
    let planned = match before.end_date.map(|date| date.as_naive()) {
        Some(old) if end.is_none_or(|end| end > old) => {
            housing_item::planned_housing(&mut tx, id, old, end).await?
        }
        _ => 0,
    };
    let housing = input.housing_allowance.halalas().max(planned);
    housing_item::refuse_when_off(&mut tx, employee_id, end, housing).await?;
    let row = sqlx::query(concat!(
        "UPDATE contracts SET contract_type = $3, start_date = $4, end_date = $5, probation_end_date = $6, \
           weekly_hours = $7, basic_salary = CASE WHEN $14 THEN basic_salary ELSE $8 END, \
           housing_allowance = CASE WHEN $14 THEN housing_allowance ELSE $9 END, \
           other_allowances = CASE WHEN $14 THEN other_allowances ELSE $10 END, \
           employment_kind = $11, work_days_per_week = $12, eos_applies = $13, \
           probation_periods = CASE WHEN start_date = $4 AND probation_end_date IS NOT DISTINCT FROM $6 \
                                    THEN probation_periods END \
         WHERE tenant_id = $1 AND id = $2 RETURNING ",
        columns!()
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(input.contract_type.db_value())
    .bind(input.start_date.as_naive())
    .bind(input.end_date.map(|date| date.as_naive()))
    .bind(input.probation_end_date.map(|date| date.as_naive()))
    .bind(input.weekly_hours)
    .bind(input.basic_salary.halalas())
    .bind(input.housing_allowance.halalas())
    .bind(input.other_allowances.halalas())
    .bind(kind.db_value())
    .bind(work_days)
    .bind(eos_applies)
    .bind(before.pay_is_dated)
    .fetch_one(&mut *tx)
    .await
    .map_err(write_failed("update contract", &[]))?;
    let mut after = to_contract(&row).map_err(query_failed("read contract"))?;
    if snapshot(&before) != snapshot(&after) {
        let effective = today(&mut tx).await?;
        // Dated pay is never changed here ([`refuse_other_pay`]). Another end can only bring another recorded amount into
        // sight, and that is not a salary change (q970-4).
        let pay = if before.pay_is_dated {
            Vec::new()
        } else {
            pay_changes(Some(&before), &after)
        };
        let (kind, changes) = if pay.is_empty() {
            (
                EmploymentEventType::ContractChange,
                terms_changes(&before, &after),
            )
        } else {
            (EmploymentEventType::SalaryChange, pay)
        };
        let line = events::append(&mut tx, employee_id, kind, effective, &changes).await?;
        after.history_event_id = Some(line);
        record(
            &mut tx,
            ctx,
            meta,
            CONTRACT_UPDATE,
            id,
            Some(snapshot(&before)),
            Some(snapshot(&after)),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(after)
}

/// See [`PAY_CHANGED_FROM_DATE`].
fn refuse_other_pay(before: &Contract, input: &ContractInput) -> Result<(), AppError> {
    if !before.pay_is_dated {
        return Ok(());
    }
    let other = [
        ("basic_salary", before.basic_salary != input.basic_salary),
        (
            "housing_allowance",
            before.housing_allowance != input.housing_allowance,
        ),
        (
            "other_allowances",
            before.other_allowances != input.other_allowances,
        ),
    ];
    match other.into_iter().find(|(_, differs)| *differs) {
        None => Ok(()),
        Some((field, _)) => Err(conflict(
            field,
            PAY_CHANGED_FROM_DATE,
            "The pay of this contract changes from a date. Enter a salary change with its date instead.",
        )),
    }
}

async fn find(
    tx: &mut TenantTx,
    employee_id: Uuid,
    id: Uuid,
) -> Result<Option<Contract>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        columns!(),
        " FROM contracts WHERE tenant_id = $1 AND employee_id = $2 AND id = $3 FOR UPDATE"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find contract"))?;
    row.as_ref()
        .map(to_contract)
        .transpose()
        .map_err(query_failed("read contract"))
}

/// R-CT-05: a non-Saudi's contract is always for a fixed term (400 `contract_type`
/// `NON_SAUDI_FIXED_ONLY`). Read from the employee row, so the rule holds for every caller.
async fn refuse_open_ended_for_non_saudi(
    tx: &mut TenantTx,
    employee_id: Uuid,
    input: &ContractInput,
) -> Result<(), AppError> {
    if input.contract_type != ContractType::Indefinite {
        return Ok(());
    }
    let nationality: Option<String> = sqlx::query_scalar::<_, String>(
        "SELECT nationality FROM employees WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read nationality"))?;
    if nationality.as_deref().is_some_and(|code| code != "SAU") {
        let mut check = Check::default();
        check.fail("contract_type", "NON_SAUDI_FIXED_ONLY");
        check.finish()?;
    }
    Ok(())
}

/// Labor Law Arts. 84 and 8: the end-of-service award is a right of every full-time worker and a contract clause that
/// drops it is void (knowledge/payroll-exports-and-part-time.md §14), so a FULL_TIME contract always grants it: 400
/// `eos_applies` EOS_REQUIRED_FULL_TIME. Takes the kind and the flag as they will be saved (the table refuses it too,
/// CHECK `contracts_full_time_eos_applies`, 0106).
fn refuse_full_time_without_award(kind: EmploymentKind, eos_applies: bool) -> Result<(), AppError> {
    let mut check = Check::default();
    if kind == EmploymentKind::FullTime && !eos_applies {
        check.fail("eos_applies", EOS_REQUIRED_FULL_TIME);
    }
    check.finish()
}

pub(crate) fn validate(input: &ContractInput) -> Result<(), AppError> {
    let mut check = Check::default();
    let start = input.start_date.as_naive();
    match (input.contract_type, input.end_date) {
        (ContractType::Fixed, None) => check.fail("end_date", "REQUIRED"),
        (ContractType::Indefinite, Some(_)) => check.fail("end_date", "NOT_ALLOWED"),
        (ContractType::Fixed, Some(end)) if end.as_naive() < start => {
            check.fail("end_date", "BEFORE_START_DATE");
        }
        _ => {}
    }
    if let Some(probation) = input.probation_end_date {
        let latest = start.checked_add_days(Days::new(MAX_PROBATION_DAYS));
        if probation.as_naive() < start {
            check.fail("probation_end_date", "BEFORE_START_DATE");
        } else if latest.is_none_or(|latest| probation.as_naive() > latest) {
            check.fail("probation_end_date", "TOO_LONG");
        }
    }
    if !(1..=72).contains(&input.weekly_hours) {
        check.fail("weekly_hours", "OUT_OF_RANGE");
    }
    if input.employment_kind == Some(EmploymentKind::PartTime)
        && input.contract_type != ContractType::Fixed
    {
        check.fail("contract_type", "PART_TIME_FIXED_ONLY");
    }
    // An omitted kind is decided by the caller (FULL_TIME on create, the saved kind on update), which checks it again.
    if input.employment_kind == Some(EmploymentKind::FullTime) && input.eos_applies == Some(false) {
        check.fail("eos_applies", EOS_REQUIRED_FULL_TIME);
    }
    if input
        .work_days_per_week
        .flatten()
        .is_some_and(|days| !(1..=7).contains(&days))
    {
        check.fail("work_days_per_week", "OUT_OF_RANGE");
    }
    for (field, amount) in [
        ("basic_salary", input.basic_salary),
        ("housing_allowance", input.housing_allowance),
        ("other_allowances", input.other_allowances),
    ] {
        if amount.is_negative() {
            check.fail(field, "NEGATIVE");
        }
    }
    if total(
        input.basic_salary,
        input.housing_allowance,
        input.other_allowances,
    )
    .is_none()
    {
        check.fail("basic_salary", "OUT_OF_RANGE");
    }
    check.finish()
}

fn total(basic: Money, housing: Money, other: Money) -> Option<Money> {
    basic.checked_add(housing)?.checked_add(other)
}

fn money_text(amount: Money) -> String {
    amount.halalas().to_string()
}

fn date_text(date: Option<CivilDate>) -> Option<String> {
    date.map(|date| date.to_string())
}

fn pay_changes(before: Option<&Contract>, after: &Contract) -> Vec<FieldChange> {
    let old = |pick: fn(&Contract) -> Money| before.map(|contract| money_text(pick(contract)));
    [
        change(
            "basic_salary",
            old(|c| c.basic_salary),
            Some(money_text(after.basic_salary)),
        ),
        change(
            "housing_allowance",
            old(|c| c.housing_allowance),
            Some(money_text(after.housing_allowance)),
        ),
        change(
            "other_allowances",
            old(|c| c.other_allowances),
            Some(money_text(after.other_allowances)),
        ),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn terms_changes(before: &Contract, after: &Contract) -> Vec<FieldChange> {
    [
        change(
            "contract_type",
            Some(before.contract_type.db_value().to_owned()),
            Some(after.contract_type.db_value().to_owned()),
        ),
        change(
            "start_date",
            Some(before.start_date.to_string()),
            Some(after.start_date.to_string()),
        ),
        change(
            "end_date",
            date_text(before.end_date),
            date_text(after.end_date),
        ),
        change(
            "probation_end_date",
            date_text(before.probation_end_date),
            date_text(after.probation_end_date),
        ),
        change(
            "weekly_hours",
            Some(before.weekly_hours.to_string()),
            Some(after.weekly_hours.to_string()),
        ),
        change(
            "employment_kind",
            Some(before.employment_kind.db_value().to_owned()),
            Some(after.employment_kind.db_value().to_owned()),
        ),
        change(
            "work_days_per_week",
            before.work_days_per_week.map(|days| days.to_string()),
            after.work_days_per_week.map(|days| days.to_string()),
        ),
        change(
            "eos_applies",
            Some(before.eos_applies.to_string()),
            Some(after.eos_applies.to_string()),
        ),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn to_contract(row: &sqlx::postgres::PgRow) -> Result<Contract, sqlx::Error> {
    let contract_type: String = row.try_get("contract_type")?;
    let start_date: NaiveDate = row.try_get("start_date")?;
    let end_date: Option<NaiveDate> = row.try_get("end_date")?;
    let probation_end_date: Option<NaiveDate> = row.try_get("probation_end_date")?;
    let basic = Money::from_halalas(row.try_get("basic_salary")?);
    let housing = Money::from_halalas(row.try_get("housing_allowance")?);
    let other = Money::from_halalas(row.try_get("other_allowances")?);
    let created_at: DateTime<Utc> = row.try_get("created_at")?;
    let updated_at: DateTime<Utc> = row.try_get("updated_at")?;
    let kind: String = row.try_get("employment_kind")?;
    let employment_kind = EmploymentKind::from_db(&kind);
    let weekly_hours: i32 = row.try_get("weekly_hours")?;
    let work_days_per_week: Option<i16> = row.try_get("work_days_per_week")?;
    let usual_daily_hours: Option<i16> = row.try_get("usual_daily_hours")?;
    Ok(Contract {
        id: row.try_get("id")?,
        employee_id: row.try_get("employee_id")?,
        contract_type: ContractType::from_db(&contract_type),
        start_date: CivilDate::from_naive(start_date),
        end_date: end_date.map(CivilDate::from_naive),
        probation_end_date: probation_end_date.map(CivilDate::from_naive),
        weekly_hours,
        basic_salary: basic,
        housing_allowance: housing,
        other_allowances: other,
        total_salary: total(basic, housing, other)
            .ok_or_else(|| sqlx::Error::Decode("salary total overflows".into()))?,
        pay_is_dated: row.try_get("pay_is_dated")?,
        employment_kind,
        work_days_per_week,
        eos_applies: row.try_get("eos_applies")?,
        hours_warning: hours_warning(
            employment_kind,
            weekly_hours,
            work_days_per_week,
            usual_daily_hours.unwrap_or(DEFAULT_USUAL_DAILY_HOURS),
        ),
        history_event_id: None,
        created_at: Timestamp::from(created_at),
        updated_at: Timestamp::from(updated_at),
    })
}

pub(crate) fn snapshot(contract: &Contract) -> serde_json::Value {
    serde_json::json!({
        "employee_id": contract.employee_id,
        "contract_type": contract.contract_type,
        "start_date": contract.start_date,
        "end_date": contract.end_date,
        "probation_end_date": contract.probation_end_date,
        "weekly_hours": contract.weekly_hours,
        "basic_salary": contract.basic_salary,
        "housing_allowance": contract.housing_allowance,
        "other_allowances": contract.other_allowances,
        "employment_kind": contract.employment_kind,
        "work_days_per_week": contract.work_days_per_week,
        "eos_applies": contract.eos_applies,
    })
}

pub(crate) async fn record(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    action: Action,
    id: Uuid,
    before: Option<serde_json::Value>,
    after: Option<serde_json::Value>,
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(&ctx.caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: ENTITY_TYPE,
            entity_id: Some(id),
            before,
            after,
        },
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(kind: Option<EmploymentKind>, contract_type: ContractType) -> ContractInput {
        ContractInput {
            contract_type,
            start_date: CivilDate::from_ymd(2026, 1, 1).unwrap(),
            end_date: (contract_type == ContractType::Fixed)
                .then(|| CivilDate::from_ymd(2026, 12, 31).unwrap()),
            probation_end_date: None,
            weekly_hours: 15,
            basic_salary: Money::from_halalas(300_000),
            housing_allowance: Money::ZERO,
            other_allowances: Money::ZERO,
            employment_kind: kind,
            work_days_per_week: None,
            eos_applies: None,
        }
    }

    #[test]
    fn a_part_time_contract_is_for_a_fixed_term() {
        let part_time = Some(EmploymentKind::PartTime);
        assert!(validate(&input(part_time, ContractType::Fixed)).is_ok());
        let error = validate(&input(part_time, ContractType::Indefinite)).unwrap_err();
        assert_eq!(error.details[0].field, "contract_type");
        assert_eq!(error.details[0].code, "PART_TIME_FIXED_ONLY");
        assert!(validate(&input(None, ContractType::Indefinite)).is_ok());
        let days = ContractInput {
            work_days_per_week: Some(Some(8)),
            ..input(part_time, ContractType::Fixed)
        };
        assert_eq!(
            validate(&days).unwrap_err().details[0].field,
            "work_days_per_week"
        );
    }

    /// u822-21: FULL_TIME without the award is a void clause (Labor Law Arts. 84, 8); PART_TIME keeps the choice.
    #[test]
    fn a_full_time_contract_cannot_drop_the_award() {
        let without_award = |kind| ContractInput {
            eos_applies: Some(false),
            ..input(kind, ContractType::Fixed)
        };
        let error = validate(&without_award(Some(EmploymentKind::FullTime))).unwrap_err();
        assert_eq!(error.details[0].field, "eos_applies");
        assert_eq!(error.details[0].code, EOS_REQUIRED_FULL_TIME);
        assert!(validate(&without_award(Some(EmploymentKind::PartTime))).is_ok());
        // An omitted kind is checked by create / update once the kind is known.
        assert!(validate(&without_award(None)).is_ok());
        let error = refuse_full_time_without_award(EmploymentKind::FullTime, false).unwrap_err();
        assert_eq!(error.details[0].code, EOS_REQUIRED_FULL_TIME);
        assert!(refuse_full_time_without_award(EmploymentKind::FullTime, true).is_ok());
        assert!(refuse_full_time_without_award(EmploymentKind::PartTime, false).is_ok());
        assert!(refuse_full_time_without_award(EmploymentKind::PartTime, true).is_ok());
    }

    #[test]
    fn only_full_time_grants_the_award_by_default() {
        assert!(EmploymentKind::FullTime.default_eos_applies());
        assert!(!EmploymentKind::PartTime.default_eos_applies());
    }

    #[test]
    fn the_hours_only_warn_against_half_of_the_usual_day() {
        use EmploymentKind::{FullTime, PartTime};
        // 8-hour day: half = 4 hours. 5 days x 3.8 h = 19 h a week is part time; 20 h (4 h a day) is not.
        assert_eq!(hours_warning(PartTime, 19, Some(5), 8), None);
        assert_eq!(
            hours_warning(PartTime, 20, Some(5), 8),
            Some(HoursWarning::PartTimeHoursNotBelowHalf)
        );
        assert_eq!(hours_warning(FullTime, 20, Some(5), 8), None);
        assert_eq!(
            hours_warning(FullTime, 19, Some(5), 8),
            Some(HoursWarning::FullTimeHoursBelowHalf)
        );
        // A 6-hour usual day: half = 3 hours; 3 days x 2 h is part time.
        assert_eq!(hours_warning(PartTime, 6, Some(3), 6), None);
        assert_eq!(
            hours_warning(PartTime, 15, None, 8),
            Some(HoursWarning::WorkDaysMissing)
        );
        assert_eq!(hours_warning(FullTime, 48, None, 8), None);
    }
}
