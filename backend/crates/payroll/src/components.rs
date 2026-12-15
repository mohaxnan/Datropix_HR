//! The pay of an employee (card T-0121 D1): the contract's components (basic salary, housing,
//! other allowances — read from people, changed there) plus recurring components kept by payroll
//! (transport, food, phone, …), each with a monthly amount and validity dates. A recurring component
//! counts in a month when it is valid on the employee's LAST paid day of that month (so a change in
//! the middle of a month never counts twice; D4).

use std::collections::HashMap;

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, Money, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::entry_names::{is_remembered, is_reserved_code, is_reserved_name};
use crate::{COMPONENT_MANAGE, Payroll, RUN_READ, field_error, is_code, query_failed};

pub const COMPONENT_CREATED: Action = Action::new("payroll.component.create");
pub const COMPONENT_DELETED: Action = Action::new("payroll.component.delete");
/// Highest monthly amount of one component: 1 000 000 000 SAR.
const MAX_AMOUNT: i64 = 100_000_000_000;

/// The contract components in force today.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ContractComponents {
    pub contract_id: Uuid,
    pub basic_salary: Money,
    pub housing_allowance: Money,
    pub other_allowances: Money,
    pub weekly_hours: i32,
}

/// One recurring component.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayComponent {
    pub id: Uuid,
    pub employee_id: Uuid,
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
    /// Monthly amount (halalas).
    pub amount: Money,
    pub effective_from: CivilDate,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub effective_to: Option<CivilDate>,
    pub created_at: Timestamp,
}

/// The pay of one employee.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeePay {
    pub employee_id: Uuid,
    /// Null when no contract is in force today.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub contract: Option<ContractComponents>,
    /// Every recurring component (past, current and future), newest first.
    pub components: Vec<PayComponent>,
    /// Contract components + recurring components valid today (halalas).
    pub monthly_total: Money,
}

/// A new recurring component.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayComponentInput {
    /// `^[A-Z][A-Z0-9_]{0,30}$`, not a code that the contract or the calculation
    /// writes itself (BASIC, ABSENCE, LATE, LOAN_INSTALLMENT, …) and not a `NAME_…` code: `code`
    /// RESERVED_CODE.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^[A-Z][A-Z0-9_]{0,30}$"))]
    pub code: String,
    /// 1–100 characters; not the name of a line that the calculation writes (RESERVED_NAME).
    pub name_ar: String,
    /// As `name_ar`.
    pub name_en: String,
    /// Monthly amount in halalas, > 0.
    pub amount: Money,
    pub effective_from: CivilDate,
    /// Inclusive; omit for open-ended.
    pub effective_to: Option<CivilDate>,
}

/// Needs `payroll.run.read`. 404 for an unknown employee.
pub async fn employee_pay(
    module: &Payroll,
    caller: &Caller<'_>,
    employee_id: Uuid,
) -> Result<EmployeePay, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_READ).await?;
    let facts = people::directory::employee_facts(&mut tx, employee_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let today = module.today();
    let contract = people::payroll::employees_for_period(
        &mut tx,
        facts.legal_entity_id,
        today,
        today,
        Some(employee_id),
    )
    .await?
    .into_iter()
    .next()
    .and_then(|employee| employee.contract);
    let components = list_of(&mut tx, employee_id).await?;
    tx.commit().await?;
    let recurring: i64 = components
        .iter()
        .filter(|c| valid_on(c, today))
        .map(|c| c.amount.halalas())
        .sum();
    let fixed = contract.map_or(0, |c| {
        c.basic_salary + c.housing_allowance + c.other_allowances
    });
    Ok(EmployeePay {
        employee_id,
        contract: contract.map(|c| ContractComponents {
            contract_id: c.contract_id,
            basic_salary: Money::from_halalas(c.basic_salary),
            housing_allowance: Money::from_halalas(c.housing_allowance),
            other_allowances: Money::from_halalas(c.other_allowances),
            weekly_hours: c.weekly_hours,
        }),
        components,
        monthly_total: Money::from_halalas(fixed + recurring),
    })
}

fn valid_on(component: &PayComponent, date: NaiveDate) -> bool {
    component.effective_from.as_naive() <= date
        && component
            .effective_to
            .is_none_or(|to| date <= to.as_naive())
}

/// Needs `payroll.component.manage`. 404 for an unknown employee. Audited.
pub async fn create(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &PayComponentInput,
) -> Result<PayComponent, AppError> {
    let name_ar = input.name_ar.trim();
    let name_en = input.name_en.trim();
    let mut problems = Vec::new();
    if !is_code(&input.code) {
        problems.push(field_error("code", "INVALID_VALUE"));
    } else if is_reserved_code(&input.code) || is_remembered(&input.code) {
        problems.push(field_error("code", "RESERVED_CODE"));
    }
    for (field, value) in [("name_ar", name_ar), ("name_en", name_en)] {
        if !(1..=100).contains(&value.chars().count()) {
            problems.push(field_error(field, "INVALID_VALUE"));
        } else if is_reserved_name(value) {
            problems.push(field_error(field, "RESERVED_NAME"));
        }
    }
    if !(1..=MAX_AMOUNT).contains(&input.amount.halalas()) {
        problems.push(field_error("amount", "OUT_OF_RANGE"));
    }
    if input
        .effective_to
        .is_some_and(|to| to.as_naive() < input.effective_from.as_naive())
    {
        problems.push(field_error("effective_to", "BEFORE_EFFECTIVE_FROM"));
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, COMPONENT_MANAGE).await?;
    if people::directory::employee_facts(&mut tx, employee_id)
        .await?
        .is_none()
    {
        return Err(AppError::not_found());
    }
    let row = sqlx::query(
        "INSERT INTO payroll_pay_components (tenant_id, employee_id, code, name_ar, name_en, amount, \
         effective_from, effective_to) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
         RETURNING id, employee_id, code, name_ar, name_en, amount, effective_from, effective_to, created_at",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(&input.code)
    .bind(name_ar)
    .bind(name_en)
    .bind(input.amount.halalas())
    .bind(input.effective_from.as_naive())
    .bind(input.effective_to.map(|d| d.as_naive()))
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("insert pay component"))?;
    let created = to_component(&row).map_err(query_failed("decode pay component"))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: COMPONENT_CREATED,
            entity_type: "payroll_pay_component",
            entity_id: Some(created.id),
            before: None,
            after: Some(json!({
                "employee_id": employee_id, "code": created.code, "amount": created.amount,
                "effective_from": created.effective_from, "effective_to": created.effective_to,
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(created)
}

/// Needs `payroll.component.manage`. 404 for an unknown component. Audited. (Past payslips keep
/// their own lines: deleting a component never changes a calculated run.)
pub async fn delete(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    component_id: Uuid,
) -> Result<(), AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, COMPONENT_MANAGE).await?;
    let row = sqlx::query(
        "DELETE FROM payroll_pay_components WHERE tenant_id = $1 AND id = $2 \
         RETURNING id, employee_id, code, name_ar, name_en, amount, effective_from, effective_to, created_at",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(component_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("delete pay component"))?
    .ok_or_else(AppError::not_found)?;
    let deleted = to_component(&row).map_err(query_failed("decode pay component"))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: COMPONENT_DELETED,
            entity_type: "payroll_pay_component",
            entity_id: Some(deleted.id),
            before: Some(json!({
                "employee_id": deleted.employee_id, "code": deleted.code, "amount": deleted.amount,
            })),
            after: None,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

async fn list_of(tx: &mut TenantTx, employee_id: Uuid) -> Result<Vec<PayComponent>, AppError> {
    let rows = sqlx::query(
        "SELECT id, employee_id, code, name_ar, name_en, amount, effective_from, effective_to, created_at \
         FROM payroll_pay_components WHERE tenant_id = $1 AND employee_id = $2 \
         ORDER BY effective_from DESC, code",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list pay components"))?;
    rows.iter()
        .map(to_component)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode pay component"))
}

/// (code, monthly amount) of the recurring components of each employee valid on the given day
/// (`(employee, day)` pairs), by code.
pub(crate) async fn recurring_on(
    tx: &mut TenantTx,
    days: &[(Uuid, NaiveDate)],
) -> Result<HashMap<Uuid, Vec<(String, i64)>>, AppError> {
    let ids: Vec<Uuid> = days.iter().map(|(id, _)| *id).collect();
    let dates: Vec<NaiveDate> = days.iter().map(|(_, day)| *day).collect();
    let rows: Vec<(Uuid, String, i64)> = sqlx::query_as(
        "SELECT c.employee_id, c.code, c.amount FROM payroll_pay_components c \
         JOIN UNNEST($2::uuid[], $3::date[]) AS d (employee_id, day) ON d.employee_id = c.employee_id \
         WHERE c.tenant_id = $1 AND c.effective_from <= d.day AND (c.effective_to IS NULL OR c.effective_to >= d.day) \
         ORDER BY c.employee_id, c.code, c.effective_from",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&ids)
    .bind(&dates)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read recurring components"))?;
    let mut out: HashMap<Uuid, Vec<(String, i64)>> = HashMap::new();
    for (employee, code, amount) in rows {
        out.entry(employee).or_default().push((code, amount));
    }
    Ok(out)
}

fn to_component(row: &sqlx::postgres::PgRow) -> Result<PayComponent, sqlx::Error> {
    let from: NaiveDate = row.try_get("effective_from")?;
    let to: Option<NaiveDate> = row.try_get("effective_to")?;
    let created: DateTime<Utc> = row.try_get("created_at")?;
    Ok(PayComponent {
        id: row.try_get("id")?,
        employee_id: row.try_get("employee_id")?,
        code: row.try_get("code")?,
        name_ar: row.try_get("name_ar")?,
        name_en: row.try_get("name_en")?,
        amount: Money::from_halalas(row.try_get("amount")?),
        effective_from: CivilDate::from_naive(from),
        effective_to: to.map(CivilDate::from_naive),
        created_at: Timestamp::from_datetime(created),
    })
}
