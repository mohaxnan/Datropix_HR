//! Employment contracts: type, dates, probation end (max 180 days, Labor Law Art. 53), weekly
//! hours, pay components in integer halalas. Never deleted. A create writes CONTRACT_CHANGE; an
//! update writes SALARY_CHANGE when pay changes, else CONTRACT_CHANGE when anything changes.

use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Days, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, Money, Timestamp};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::common::{Check, query_failed, today, write_failed};
use crate::employees::ensure_exists;
use crate::events::{self, EmploymentEventType, FieldChange, change};
use crate::{Ctx, EMPLOYEE_READ, EMPLOYEE_WRITE};

pub const CONTRACT_CREATE: Action = Action::new("people.contract.create");
pub const CONTRACT_UPDATE: Action = Action::new("people.contract.update");
const ENTITY_TYPE: &str = "contract";
/// Longest probation (Labor Law Art. 53: at most 180 days).
pub const MAX_PROBATION_DAYS: u64 = 180;

macro_rules! columns {
    () => {
        "id, employee_id, contract_type, start_date, end_date, probation_end_date, weekly_hours, \
         basic_salary, housing_allowance, other_allowances, created_at, updated_at"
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
    pub basic_salary: Money,
    pub housing_allowance: Money,
    pub other_allowances: Money,
    /// basic + housing + other.
    pub total_salary: Money,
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
    let row = sqlx::query(concat!(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, end_date, probation_end_date, \
           weekly_hours, basic_salary, housing_allowance, other_allowances, renewed_from_contract_id, renewal_no, \
           first_term_start_date, renewal_clause_months) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14) RETURNING ",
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
    let before = find(&mut tx, employee_id, id)
        .await?
        .ok_or_else(AppError::not_found)?;
    refuse_open_ended_for_non_saudi(&mut tx, employee_id, input).await?;
    let row = sqlx::query(concat!(
        "UPDATE contracts SET contract_type = $3, start_date = $4, end_date = $5, probation_end_date = $6, \
           weekly_hours = $7, basic_salary = $8, housing_allowance = $9, other_allowances = $10, \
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
    .fetch_one(&mut *tx)
    .await
    .map_err(write_failed("update contract", &[]))?;
    let mut after = to_contract(&row).map_err(query_failed("read contract"))?;
    if snapshot(&before) != snapshot(&after) {
        let effective = today(&mut tx).await?;
        let pay = pay_changes(Some(&before), &after);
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
    Ok(Contract {
        id: row.try_get("id")?,
        employee_id: row.try_get("employee_id")?,
        contract_type: ContractType::from_db(&contract_type),
        start_date: CivilDate::from_naive(start_date),
        end_date: end_date.map(CivilDate::from_naive),
        probation_end_date: probation_end_date.map(CivilDate::from_naive),
        weekly_hours: row.try_get("weekly_hours")?,
        basic_salary: basic,
        housing_allowance: housing,
        other_allowances: other,
        total_salary: total(basic, housing, other)
            .ok_or_else(|| sqlx::Error::Decode("salary total overflows".into()))?,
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
