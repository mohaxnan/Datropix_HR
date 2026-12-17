//! The company's leave types: labour-law parameters as data, versioned by `effective_from`. A law
//! change is a NEW version (a new row); a request is counted with the version in force on its
//! start date and keeps a reference to it.

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, CivilDate, ErrorCode};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::law::{BalanceRule, DayCount, PayTier};
use crate::{
    LEAVE_MANAGE, LEAVE_READ, Leave, ensure_setup, field_error, is_type_code, query_failed,
};

pub const TYPE_VERSION_CREATE: Action = Action::new("leave.type.version_create");

macro_rules! type_columns {
    () => {
        "id, code, effective_from, name_ar, name_en, enabled, balance_rule, day_count, annual_days, \
         annual_days_after, threshold_years, pay_tiers, pay_bp, min_days, max_days, once_per_employment, \
         min_service_days, gender, paper_after_days"
    };
}

/// A leave type version. The listing shows the version in force today (or, for a type whose
/// first version starts later, that one).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveType {
    pub id: Uuid,
    pub code: String,
    pub effective_from: CivilDate,
    pub name_ar: String,
    pub name_en: String,
    pub enabled: bool,
    pub balance_rule: BalanceRule,
    pub day_count: DayCount,
    /// ACCRUAL: days per year of service.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub annual_days: Option<i32>,
    /// ACCRUAL: days per year from `threshold_years` of service on.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub annual_days_after: Option<i32>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub threshold_years: Option<i32>,
    /// SICK_TIERS: consecutive pay tiers within a sick year, which starts with the first sick day (T-0228).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub pay_tiers: Option<Vec<PayTier>>,
    /// Pay of the other types in basis points (10000 = full pay, 0 = unpaid).
    pub pay_bp: i32,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub min_days: Option<i32>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub max_days: Option<i32>,
    pub once_per_employment: bool,
    pub min_service_days: i32,
    /// `MALE` / `FEMALE` when only one may take it.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub gender: Option<String>,
    /// A paper must come with a request of more counted days than this (0 = always). Left out = never.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paper_after_days: Option<i32>,
    /// A sick leave type that asks for no paper, and nobody has said yet that the company wants it so: the law gives
    /// the right to a worker who proves his illness (Art. 117). Ask HR, then save a version with
    /// `paper_after_days` 0 (or another number), or set `leave.sick_paper_less_chosen` to true (T-0229).
    #[serde(default)]
    pub paper_choice_open: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveTypeList {
    pub items: Vec<LeaveType>,
}

/// A new version of a leave type (a law or policy change from `effective_from` on).
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct LeaveTypeVersionInput {
    pub effective_from: CivilDate,
    pub name_ar: String,
    pub name_en: String,
    pub enabled: bool,
    pub balance_rule: BalanceRule,
    pub day_count: DayCount,
    pub annual_days: Option<i32>,
    pub annual_days_after: Option<i32>,
    pub threshold_years: Option<i32>,
    pub pay_tiers: Option<Vec<PayTier>>,
    pub pay_bp: i32,
    pub min_days: Option<i32>,
    pub max_days: Option<i32>,
    pub once_per_employment: bool,
    pub min_service_days: i32,
    pub gender: Option<String>,
    /// 0–366: a paper must come with a request of more counted days than this (0 = always). Omit =
    /// never, also when the version before had a rule.
    pub paper_after_days: Option<i32>,
}

/// Needs `leave.read` (any scope). The version of every type in force today, by code.
pub async fn list(leave: &Leave, caller: &Caller<'_>) -> Result<LeaveTypeList, AppError> {
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, LEAVE_READ).await?;
    ensure_setup(&mut tx).await?;
    let mut items = current_versions(&mut tx, leave.today()).await?;
    ask_for_the_paper_rule(&mut tx, &mut items).await?;
    tx.commit().await?;
    Ok(LeaveTypeList { items })
}

/// Fills [`LeaveType::paper_choice_open`]. A company that existed before T-0229 is asked, never switched.
async fn ask_for_the_paper_rule(
    tx: &mut TenantTx,
    types: &mut [LeaveType],
) -> Result<(), AppError> {
    let asks = |one: &LeaveType| {
        one.enabled && one.balance_rule == BalanceRule::SickTiers && one.paper_after_days.is_none()
    };
    if !types.iter().any(asks) || tenancy::settings::sick_paper_less_chosen(tx).await? {
        return Ok(());
    }
    for one in types {
        one.paper_choice_open = asks(one);
    }
    Ok(())
}

/// Needs `leave.manage` (company-wide). 404 for an unknown code; 409 when a version with the same
/// `effective_from` exists. Audited.
pub async fn create_version(
    leave: &Leave,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    code: &str,
    input: &LeaveTypeVersionInput,
) -> Result<LeaveType, AppError> {
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, LEAVE_MANAGE).await?;
    ensure_setup(&mut tx).await?;
    if !is_type_code(code) || version_at(&mut tx, code, NaiveDate::MAX).await?.is_none() {
        return Err(AppError::not_found());
    }
    validate(input)?;
    let tiers = input
        .pay_tiers
        .as_ref()
        .map(serde_json::to_value)
        .transpose()
        .map_err(|_| AppError::internal())?;
    let row = sqlx::query(concat!(
        "INSERT INTO leave_types (tenant_id, code, effective_from, name_ar, name_en, enabled, balance_rule, \
         day_count, annual_days, annual_days_after, threshold_years, pay_tiers, pay_bp, min_days, max_days, \
         once_per_employment, min_service_days, gender, paper_after_days) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19) \
         ON CONFLICT DO NOTHING RETURNING ",
        type_columns!()
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(code)
    .bind(input.effective_from.as_naive())
    .bind(input.name_ar.trim())
    .bind(input.name_en.trim())
    .bind(input.enabled)
    .bind(input.balance_rule.db_value())
    .bind(input.day_count.db_value())
    .bind(input.annual_days)
    .bind(input.annual_days_after)
    .bind(input.threshold_years)
    .bind(tiers)
    .bind(input.pay_bp)
    .bind(input.min_days)
    .bind(input.max_days)
    .bind(input.once_per_employment)
    .bind(input.min_service_days)
    .bind(&input.gender)
    .bind(input.paper_after_days)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("insert leave type version"))?;
    let Some(row) = row else {
        return Err(AppError {
            code: ErrorCode::Conflict,
            message: "A version of this type with the same start date exists.".to_owned(),
            details: vec![field_error("effective_from", "DUPLICATE")],
        });
    };
    let mut created = to_type(&row).map_err(query_failed("read leave type"))?;
    ask_for_the_paper_rule(&mut tx, std::slice::from_mut(&mut created)).await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: TYPE_VERSION_CREATE,
            entity_type: "leave_type",
            entity_id: Some(created.id),
            before: None,
            after: Some(json!({
                "code": created.code, "effective_from": created.effective_from,
                "balance_rule": created.balance_rule, "day_count": created.day_count,
                "annual_days": created.annual_days, "annual_days_after": created.annual_days_after,
                "threshold_years": created.threshold_years, "pay_tiers": created.pay_tiers,
                "pay_bp": created.pay_bp, "min_days": created.min_days, "max_days": created.max_days,
                "once_per_employment": created.once_per_employment,
                "min_service_days": created.min_service_days, "gender": created.gender,
                "paper_after_days": created.paper_after_days, "enabled": created.enabled,
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(created)
}

fn validate(input: &LeaveTypeVersionInput) -> Result<(), AppError> {
    let mut problems = Vec::new();
    let mut fail = |field: &str, code: &str| problems.push(field_error(field, code));
    for (field, value) in [("name_ar", &input.name_ar), ("name_en", &input.name_en)] {
        let length = value.trim().chars().count();
        if !(1..=100).contains(&length) {
            fail(field, "INVALID_VALUE");
        }
    }
    let in_range =
        |value: Option<i32>, min: i32, max: i32| value.is_none_or(|v| (min..=max).contains(&v));
    if !in_range(input.annual_days, 0, 366) {
        fail("annual_days", "OUT_OF_RANGE");
    }
    if !in_range(input.annual_days_after, 0, 366) {
        fail("annual_days_after", "OUT_OF_RANGE");
    }
    if !in_range(input.threshold_years, 1, 50) {
        fail("threshold_years", "OUT_OF_RANGE");
    }
    let accrual_set = input.annual_days.is_some()
        && input.annual_days_after.is_some()
        && input.threshold_years.is_some();
    if (input.balance_rule == BalanceRule::Accrual) != accrual_set {
        fail("balance_rule", "FIELDS_DO_NOT_MATCH_RULE");
    }
    match (&input.pay_tiers, input.balance_rule) {
        (Some(tiers), BalanceRule::SickTiers) => {
            let ok = (1..=10).contains(&tiers.len())
                && tiers
                    .iter()
                    .all(|t| (1..=366).contains(&t.days) && (0..=10_000).contains(&t.pay_bp));
            if !ok {
                fail("pay_tiers", "INVALID_VALUE");
            }
        }
        (None, BalanceRule::SickTiers) | (Some(_), _) => {
            fail("pay_tiers", "FIELDS_DO_NOT_MATCH_RULE");
        }
        (None, _) => {}
    }
    if !(0..=10_000).contains(&input.pay_bp) {
        fail("pay_bp", "OUT_OF_RANGE");
    }
    if !in_range(input.min_days, 1, 366) {
        fail("min_days", "OUT_OF_RANGE");
    }
    if !in_range(input.max_days, 1, 366) {
        fail("max_days", "OUT_OF_RANGE");
    }
    if let (Some(min), Some(max)) = (input.min_days, input.max_days)
        && min > max
    {
        fail("min_days", "GREATER_THAN_MAX");
    }
    if !(0..=36_600).contains(&input.min_service_days) {
        fail("min_service_days", "OUT_OF_RANGE");
    }
    if !in_range(input.paper_after_days, 0, 366) {
        fail("paper_after_days", "OUT_OF_RANGE");
    }
    if input
        .gender
        .as_deref()
        .is_some_and(|g| g != "MALE" && g != "FEMALE")
    {
        fail("gender", "INVALID_VALUE");
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(AppError::validation(problems))
    }
}

/// Every type's version in force on `on` (a type not yet in force shows its first version).
pub(crate) async fn current_versions(
    tx: &mut TenantTx,
    on: NaiveDate,
) -> Result<Vec<LeaveType>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT DISTINCT ON (code) ",
        type_columns!(),
        " FROM leave_types WHERE tenant_id = $1 \
          ORDER BY code, (effective_from <= $2) DESC, \
                   CASE WHEN effective_from <= $2 THEN effective_from END DESC NULLS LAST, effective_from"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(on)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list leave types"))?;
    rows.iter()
        .map(to_type)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read leave type"))
}

/// The version of `code` in force on `on`, if any.
pub(crate) async fn version_at(
    tx: &mut TenantTx,
    code: &str,
    on: NaiveDate,
) -> Result<Option<LeaveType>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        type_columns!(),
        " FROM leave_types WHERE tenant_id = $1 AND code = $2 AND effective_from <= $3 \
          ORDER BY effective_from DESC LIMIT 1"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(code)
    .bind(on)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find leave type"))?;
    row.as_ref()
        .map(to_type)
        .transpose()
        .map_err(query_failed("read leave type"))
}

pub(crate) fn to_type(row: &sqlx::postgres::PgRow) -> Result<LeaveType, sqlx::Error> {
    let decode = |what: &str| sqlx::Error::Decode(format!("unknown {what}").into());
    let balance_rule: String = row.try_get("balance_rule")?;
    let day_count: String = row.try_get("day_count")?;
    let tiers: Option<serde_json::Value> = row.try_get("pay_tiers")?;
    let pay_tiers = tiers
        .map(serde_json::from_value::<Vec<PayTier>>)
        .transpose()
        .map_err(|_| decode("pay tiers"))?;
    let effective_from: NaiveDate = row.try_get("effective_from")?;
    Ok(LeaveType {
        id: row.try_get("id")?,
        code: row.try_get("code")?,
        effective_from: CivilDate::from_naive(effective_from),
        name_ar: row.try_get("name_ar")?,
        name_en: row.try_get("name_en")?,
        enabled: row.try_get("enabled")?,
        balance_rule: BalanceRule::from_db(&balance_rule).ok_or_else(|| decode("balance rule"))?,
        day_count: DayCount::from_db(&day_count).ok_or_else(|| decode("day count"))?,
        annual_days: row.try_get("annual_days")?,
        annual_days_after: row.try_get("annual_days_after")?,
        threshold_years: row.try_get("threshold_years")?,
        pay_tiers,
        pay_bp: row.try_get("pay_bp")?,
        min_days: row.try_get("min_days")?,
        max_days: row.try_get("max_days")?,
        once_per_employment: row.try_get("once_per_employment")?,
        min_service_days: row.try_get("min_service_days")?,
        gender: row.try_get("gender")?,
        paper_after_days: row.try_get("paper_after_days")?,
        paper_choice_open: false,
    })
}
