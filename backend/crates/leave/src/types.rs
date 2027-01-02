//! The company's leave types: labour-law parameters as data, versioned by `effective_from`. A law
//! change is a NEW version (a new row); a request is counted with the version in force on its
//! start date and keeps a reference to it.

use access::{Caller, Target};
use approvals::audience::Audience;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, CivilDate, ErrorCode};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::law::{self, BalanceRule, DayCount, EventRule, LeaveOrigin, PayTier, VersionTerms};
use crate::{
    LEAVE_MANAGE, LEAVE_READ, Leave, ensure_setup, field_error, is_type_code, query_failed,
};

pub const TYPE_VERSION_CREATE: Action = Action::new("leave.type.version_create");
/// A company's own leave type made (T-0248 R10).
pub const TYPE_CREATE: Action = Action::new("leave.type.create");
/// The detail code of a value below the statutory floor (T-0178 R9).
pub const BELOW_STATUTORY_MINIMUM: &str = "BELOW_STATUTORY_MINIMUM";
/// Advisory lock class of creating a company type, keyed by (tenant, code). Beside `requests::SUBMIT_LOCK_CLASS`.
const CREATE_LOCK_CLASS: i32 = 0x1ea7_0002;

macro_rules! type_columns {
    () => {
        "id, code, effective_from, name_ar, name_en, enabled, balance_rule, day_count, annual_days, \
         annual_days_after, threshold_years, pay_tiers, pay_bp, min_days, max_days, once_per_employment, \
         min_service_days, gender, paper_after_days, origin, event_rule, event_window_days, self_service, private, \
         min_notice_days, law_ref, max_days_per_year, audience, request_max_past_days, request_max_future_days, \
         half_day_allowed"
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
    /// STATUTORY = a type of the labour law, never below its `floor`; COMPANY = the company's own (T-0178). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub origin: LeaveOrigin,
    /// Does a request carry the date of its event (death, birth, marriage, exam)? Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub event_rule: EventRule,
    /// Every day of a request lies within this many days from the event date (paternity: 7); null = no window.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub event_window_days: Option<i32>,
    /// false = only HR records it, on behalf of the employee (Iddah); not offered to the employee. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub self_service: bool,
    /// The type tells a health or family reason: outside the employee and HR its requests show as code `private`
    /// ("Leave"). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub private: bool,
    /// A request the employee sends herself starts at least this many days later (exam: 15). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub min_notice_days: i32,
    /// The article the type comes from, for example `Art. 151(1)`.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub law_ref: Option<String>,
    /// At most this many counted days of the type per calendar year, PENDING and APPROVED requests together; a request
    /// that crosses 31 December counts its days in each year. Null = no yearly limit. Of the statutory types only
    /// `unpaid` may have one (T-0248). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub max_days_per_year: Option<i32>,
    /// Who may ask for a company type (R11): null = every active employee. Always null for a statutory type (the law
    /// says who may take it). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub audience: Option<Audience>,
    /// true = the type has an audience this reader may not see: only a holder of `leave.type.manage` (whole company)
    /// gets it, the others read `audience` null with this flag (hardening s631-2). An employee finds the types she may
    /// ask for in `GET /v1/leave/me`. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub audience_hidden: bool,
    /// A request starts at most this many days before today (T-0254 S1); `-1` = no limit for this type; null = the
    /// company setting `leave.request_max_past_days`. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub request_max_past_days: Option<i32>,
    /// A request starts at most this many days after today; `-1` = no limit for this type; null = the company setting
    /// `leave.request_max_future_days`. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub request_max_future_days: Option<i32>,
    /// A request of this type may be for the first or the second half of one work day (T-0253), when the company
    /// setting `leave.half_day_enabled` is on too. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub half_day_allowed: bool,
    /// The law's minimum of a statutory type: a new version below it is refused with `BELOW_STATUTORY_MINIMUM` on the
    /// field. Null for a company type.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub floor: Option<LeaveTypeFloor>,
}

/// What the labour law gives for a statutory type (T-0178 R9). A version may give more, never less: more days, more
/// pay, working days where the law counts calendar days, no window, no notice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveTypeFloor {
    pub balance_rule: BalanceRule,
    /// WORKING: the version may not count calendar days.
    pub day_count: DayCount,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub annual_days: Option<i32>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub annual_days_after: Option<i32>,
    /// The version's threshold is at most this.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub threshold_years: Option<i32>,
    /// Every day of these tiers is paid at least as well, and the version's tiers hold at least as many days.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub pay_tiers: Option<Vec<PayTier>>,
    pub pay_bp: i32,
    /// The version's minimum is at most this (null = 1 day).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub min_days: Option<i32>,
    /// The version's maximum is at least this; null = the version may set none.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub max_days: Option<i32>,
    /// The version asks for at most this much service.
    pub min_service_days: i32,
    /// null = the version may not limit the type to one gender.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub gender: Option<String>,
    /// The version asks for a paper after this many days or later (null = it may ask for none).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub paper_after_days: Option<i32>,
    /// The version's window is at least this, or none.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub event_window_days: Option<i32>,
    /// The version asks for at most this notice.
    pub min_notice_days: i32,
    /// true = the version stays private.
    pub private: bool,
    /// REQUIRED = the version keeps the event date required (T-0248 q592-2).
    pub event_rule: EventRule,
    /// false = the version stays recorded by HR only (Iddah, R6; T-0248 q592-3).
    pub self_service: bool,
    /// false = the version may set no `max_days_per_year`: the law grants the type per event (T-0248).
    pub max_days_per_year_allowed: bool,
}

impl LeaveTypeFloor {
    fn of(law: &law::TypeDefault) -> Self {
        let (annual_days, annual_days_after, threshold_years) = law
            .accrual
            .map_or((None, None, None), |(a, b, c)| (Some(a), Some(b), Some(c)));
        LeaveTypeFloor {
            balance_rule: law.balance_rule,
            day_count: law.day_count,
            annual_days,
            annual_days_after,
            threshold_years,
            pay_tiers: (!law.pay_tiers.is_empty()).then(|| law.pay_tiers.to_vec()),
            pay_bp: law.pay_bp,
            min_days: law.min_days,
            max_days: law.max_days,
            min_service_days: law.min_service_days,
            gender: law.gender.map(str::to_owned),
            paper_after_days: law.paper_after_days,
            event_window_days: law.event_window_days,
            min_notice_days: law.min_notice_days,
            private: law.private,
            event_rule: law.event_rule,
            self_service: law.self_service,
            max_days_per_year_allowed: law.code == law::codes::UNPAID,
        }
    }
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
    /// Omit = as the version in force on `effective_from` (T-0178; the same for the fields below).
    #[cfg_attr(feature = "openapi", schema(value_type = EventRule))]
    #[serde(default)]
    pub event_rule: Option<EventRule>,
    /// 1–366; null = no window. Omit = as the version before.
    #[cfg_attr(feature = "openapi", schema(value_type = Option<i32>))]
    #[serde(default, deserialize_with = "present")]
    pub event_window_days: Option<Option<i32>>,
    #[cfg_attr(feature = "openapi", schema(value_type = bool))]
    #[serde(default)]
    pub self_service: Option<bool>,
    #[cfg_attr(feature = "openapi", schema(value_type = bool))]
    #[serde(default)]
    pub private: Option<bool>,
    /// 0–90.
    #[cfg_attr(feature = "openapi", schema(value_type = i32))]
    #[serde(default)]
    pub min_notice_days: Option<i32>,
    /// 1–60 characters; null = none. Omit = as the version before.
    #[cfg_attr(feature = "openapi", schema(value_type = Option<String>))]
    #[serde(default, deserialize_with = "present")]
    pub law_ref: Option<Option<String>>,
    /// 1–366 counted days per calendar year; null = no yearly limit. Omit = as the version before. A statutory type
    /// other than `unpaid`: 400 `BELOW_STATUTORY_MINIMUM` (T-0248).
    #[cfg_attr(feature = "openapi", schema(value_type = Option<i32>))]
    #[serde(default, deserialize_with = "present")]
    pub max_days_per_year: Option<Option<i32>>,
    /// Who may ask for a company type; null = every active employee. Omit = as the version before. A statutory type:
    /// 400 `audience` NOT_ALLOWED. 400 `audience.<field>` for a bad rule, NOT_FOUND for an unknown role or group (T-0248).
    #[cfg_attr(feature = "openapi", schema(value_type = Option<Audience>))]
    #[serde(default, deserialize_with = "present")]
    pub audience: Option<Option<Audience>>,
    /// -1 to 3650: a request starts at most this many days before today; -1 = no limit for this type; null = the
    /// company setting. Omit = as the version before (T-0254 S1).
    #[cfg_attr(feature = "openapi", schema(value_type = Option<i32>))]
    #[serde(default, deserialize_with = "present")]
    pub request_max_past_days: Option<Option<i32>>,
    /// -1 to 3650: a request starts at most this many days after today; -1 / null / omit as above.
    #[cfg_attr(feature = "openapi", schema(value_type = Option<i32>))]
    #[serde(default, deserialize_with = "present")]
    pub request_max_future_days: Option<Option<i32>>,
    /// true = a request may be for half a day (T-0253). Omit = as the version before. Only the annual leave and a
    /// company type, without an event date and paid in full: otherwise 400 `half_day_allowed` NOT_ALLOWED (a
    /// statutory type other than annual, a type with pay tiers or an event date) or NEEDS_FULL_PAY (`pay_bp` below
    /// 10000).
    #[cfg_attr(feature = "openapi", schema(value_type = bool))]
    #[serde(default)]
    pub half_day_allowed: Option<bool>,
}

/// A company's own leave type (T-0248 R10): version 1 from `effective_from`, origin COMPANY, no balance (per request
/// and per year limits only). Later changes are new versions (`POST /v1/leave/types/{code}/versions`); a type stops
/// with `enabled` false and is never deleted.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct LeaveTypeCreateInput {
    /// `co_` and then 1–27 of `a-z`, `0-9`, `_`. 409 DUPLICATE when the company has the code already.
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
    pub effective_from: CivilDate,
    pub day_count: DayCount,
    /// 10000 = full pay, 0 = unpaid (no partial pay).
    pub pay_bp: i32,
    /// 1–366 counted days per request; null = no limit.
    #[serde(default)]
    pub max_days: Option<i32>,
    /// 1–366 counted days per calendar year; null = no limit.
    #[serde(default)]
    pub max_days_per_year: Option<i32>,
    pub once_per_employment: bool,
    /// 0–36600.
    pub min_service_days: i32,
    pub event_rule: EventRule,
    /// 0–366: a paper must come with a request of more counted days than this (0 = always); null = never.
    #[serde(default)]
    pub paper_after_days: Option<i32>,
    pub private: bool,
    /// false = only HR records it, on behalf of the employee.
    pub self_service: bool,
    /// Who may ask for it; null = every active employee.
    #[serde(default)]
    pub audience: Option<Audience>,
    /// -1 to 3650: a request starts at most this many days before today; -1 = no limit; null = the company setting
    /// (T-0254 S1).
    #[serde(default)]
    pub request_max_past_days: Option<i32>,
    /// -1 to 3650: a request starts at most this many days after today; -1 = no limit; null = the company setting.
    #[serde(default)]
    pub request_max_future_days: Option<i32>,
    /// true = a request may be for half a day (T-0253); needs `event_rule` NONE and `pay_bp` 10000 (400
    /// `half_day_allowed` NOT_ALLOWED / NEEDS_FULL_PAY). Default false.
    #[serde(default)]
    pub half_day_allowed: bool,
}

/// A field that is present (`Some`), with its value or null.
fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(deserializer).map(Some)
}

/// The T-0178 fields of a new version: sent, or taken over from the version before.
struct Kept {
    origin: LeaveOrigin,
    event_rule: EventRule,
    event_window_days: Option<i32>,
    self_service: bool,
    private: bool,
    min_notice_days: i32,
    law_ref: Option<String>,
    max_days_per_year: Option<i32>,
    audience: Option<Audience>,
    request_max_past_days: Option<i32>,
    request_max_future_days: Option<i32>,
    half_day_allowed: bool,
    /// The type may allow half days at all (T-0253): the annual leave and the company's own types.
    half_day_type: bool,
}

/// An audience that admits everyone is stored as none.
fn narrowing(audience: Option<&Audience>) -> Option<Audience> {
    audience.filter(|one| !one.is_everyone()).cloned()
}

impl Kept {
    fn of(input: &LeaveTypeVersionInput, before: &LeaveType) -> Self {
        Kept {
            origin: before.origin,
            event_rule: input.event_rule.unwrap_or(before.event_rule),
            event_window_days: input.event_window_days.unwrap_or(before.event_window_days),
            self_service: input.self_service.unwrap_or(before.self_service),
            private: input.private.unwrap_or(before.private),
            min_notice_days: input.min_notice_days.unwrap_or(before.min_notice_days),
            law_ref: match &input.law_ref {
                Some(sent) => sent.as_deref().map(str::trim).map(str::to_owned),
                None => before.law_ref.clone(),
            },
            max_days_per_year: input.max_days_per_year.unwrap_or(before.max_days_per_year),
            audience: match &input.audience {
                Some(sent) => narrowing(sent.as_ref()),
                None => before.audience.clone(),
            },
            request_max_past_days: input
                .request_max_past_days
                .unwrap_or(before.request_max_past_days),
            request_max_future_days: input
                .request_max_future_days
                .unwrap_or(before.request_max_future_days),
            half_day_allowed: input.half_day_allowed.unwrap_or(before.half_day_allowed),
            half_day_type: before.origin == LeaveOrigin::Company
                || before.code == crate::payroll::ANNUAL_TYPE_CODE,
        }
    }
}

/// Needs `leave.read` (any scope). The version of every type in force today, by code. The audience of a company type
/// (its org units, roles, groups and named employees) only for a holder of `leave.type.manage` over the whole company;
/// for any other reader it is null and `audience_hidden` is true (hardening s631-2).
pub async fn list(leave: &Leave, caller: &Caller<'_>) -> Result<LeaveTypeList, AppError> {
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, LEAVE_READ).await?;
    ensure_setup(&mut tx).await?;
    let mut items = current_versions(&mut tx, leave.today()).await?;
    ask_for_the_paper_rule(&mut tx, &mut items).await?;
    if !sees_audiences(&mut tx, caller).await? {
        hide_audiences(&mut items);
    }
    tx.commit().await?;
    Ok(LeaveTypeList { items })
}

/// May `caller` read the audiences of the company's types? Only with `leave.type.manage` over the whole company: the
/// right that saves them.
async fn sees_audiences(tx: &mut TenantTx, caller: &Caller<'_>) -> Result<bool, AppError> {
    let grants = caller
        .access
        .grants(tx, &caller.principal, LEAVE_MANAGE)
        .await?;
    Ok(grants.covers(&caller.principal, &Target::Tenant))
}

/// Takes the audience off every type that has one and marks it [`LeaveType::audience_hidden`].
fn hide_audiences(types: &mut [LeaveType]) {
    for one in types {
        if one.audience.take().is_some() {
            one.audience_hidden = true;
        }
    }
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
/// `effective_from` exists; 400 `BELOW_STATUTORY_MINIMUM` on every field of a statutory type that gives less than the
/// law (T-0178 R9, [`law::below_floor`]). Audited.
/// A company type (`co_…`) takes new versions the same way, without a floor; its audience is checked when sent.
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
    if !is_type_code(code) {
        return Err(AppError::not_found());
    }
    let before = match version_at(&mut tx, code, input.effective_from.as_naive()).await? {
        Some(before) => before,
        None => first_version(&mut tx, code)
            .await?
            .ok_or_else(AppError::not_found)?,
    };
    let kept = Kept::of(input, &before);
    validate(input, &kept)?;
    if kept.origin == LeaveOrigin::Statutory {
        if kept.audience.is_some() {
            return Err(crate::invalid("audience", "NOT_ALLOWED"));
        }
        check_floor(code, input, &kept)?;
    }
    if let Some(audience) = &kept.audience
        && input.audience.is_some()
    {
        crate::audience::check(leave, &mut tx, caller, audience).await?;
    }
    let Some(mut created) = insert_version(&mut tx, code, input, &kept).await? else {
        return Err(AppError {
            code: ErrorCode::Conflict,
            message: "A version of this type with the same start date exists.".to_owned(),
            details: vec![field_error("effective_from", "DUPLICATE")],
        });
    };
    ask_for_the_paper_rule(&mut tx, std::slice::from_mut(&mut created)).await?;
    record(&mut tx, caller, meta, TYPE_VERSION_CREATE, &created).await?;
    tx.commit().await?;
    Ok(created)
}

/// Needs `leave.manage` (company-wide). A company's own leave type (T-0248 R10): version 1, origin COMPANY, balance
/// rule NONE, enabled. 400 `code` INVALID_VALUE unless `co_` + 1–27 of `a-z0-9_`; 400 `pay_bp` INVALID_VALUE unless 0
/// or 10000; the field checks of a version; the audience checks ([`crate::audience::check`]); 409 `code` DUPLICATE when
/// the company has the code. Audited (`leave.type.create`).
pub async fn create_type(
    leave: &Leave,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &LeaveTypeCreateInput,
) -> Result<LeaveType, AppError> {
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, LEAVE_MANAGE).await?;
    ensure_setup(&mut tx).await?;
    let mut problems = Vec::new();
    if !is_company_code(&input.code) {
        problems.push(field_error("code", "INVALID_VALUE"));
    }
    if !matches!(input.pay_bp, 0 | law::FULL_PAY_BP) {
        problems.push(field_error("pay_bp", "INVALID_VALUE"));
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    let version = LeaveTypeVersionInput {
        effective_from: input.effective_from,
        name_ar: input.name_ar.clone(),
        name_en: input.name_en.clone(),
        enabled: true,
        balance_rule: BalanceRule::None,
        day_count: input.day_count,
        annual_days: None,
        annual_days_after: None,
        threshold_years: None,
        pay_tiers: None,
        pay_bp: input.pay_bp,
        min_days: None,
        max_days: input.max_days,
        once_per_employment: input.once_per_employment,
        min_service_days: input.min_service_days,
        gender: None,
        paper_after_days: input.paper_after_days,
        event_rule: Some(input.event_rule),
        event_window_days: Some(None),
        self_service: Some(input.self_service),
        private: Some(input.private),
        min_notice_days: Some(0),
        law_ref: Some(None),
        max_days_per_year: Some(input.max_days_per_year),
        audience: Some(input.audience.clone()),
        request_max_past_days: Some(input.request_max_past_days),
        request_max_future_days: Some(input.request_max_future_days),
        half_day_allowed: Some(input.half_day_allowed),
    };
    let kept = Kept {
        origin: LeaveOrigin::Company,
        event_rule: input.event_rule,
        event_window_days: None,
        self_service: input.self_service,
        private: input.private,
        min_notice_days: 0,
        law_ref: None,
        max_days_per_year: input.max_days_per_year,
        audience: narrowing(input.audience.as_ref()),
        request_max_past_days: input.request_max_past_days,
        request_max_future_days: input.request_max_future_days,
        half_day_allowed: input.half_day_allowed,
        half_day_type: true,
    };
    validate(&version, &kept)?;
    if let Some(audience) = &kept.audience {
        crate::audience::check(leave, &mut tx, caller, audience).await?;
    }
    // Two creates of one code at once: the second waits here and then finds the first (hardening s631-4 / d0077-3).
    // A version row per start date leaves no unique key on the code alone, so the lock is the guard.
    sqlx::query("SELECT pg_advisory_xact_lock($1, hashtext($2::uuid::text || ':' || $3::text))")
        .bind(CREATE_LOCK_CLASS)
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(&input.code)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("lock leave type code"))?;
    let taken: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM leave_types WHERE tenant_id = $1 AND code = $2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&input.code)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("check leave type code"))?;
    let created = if taken {
        None
    } else {
        insert_version(&mut tx, &input.code, &version, &kept).await?
    };
    let Some(created) = created else {
        return Err(crate::conflict(
            "The company has a leave type with this code.",
            "code",
            "DUPLICATE",
        ));
    };
    record(&mut tx, caller, meta, TYPE_CREATE, &created).await?;
    tx.commit().await?;
    Ok(created)
}

/// `co_` and then 1–27 of `a-z`, `0-9`, `_` (the code of a company type; never a statutory one).
pub fn is_company_code(code: &str) -> bool {
    code.strip_prefix("co_").is_some_and(|rest| {
        (1..=27).contains(&rest.len())
            && rest
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    })
}

/// Inserts a version; `None` when one with the same code and start date exists.
async fn insert_version(
    tx: &mut TenantTx,
    code: &str,
    input: &LeaveTypeVersionInput,
    kept: &Kept,
) -> Result<Option<LeaveType>, AppError> {
    let tiers = input
        .pay_tiers
        .as_ref()
        .map(serde_json::to_value)
        .transpose()
        .map_err(|_| AppError::internal())?;
    let audience_value = kept
        .audience
        .as_ref()
        .map(serde_json::to_value)
        .transpose()
        .map_err(|_| AppError::internal())?;
    let row = sqlx::query(concat!(
        "INSERT INTO leave_types (tenant_id, code, effective_from, name_ar, name_en, enabled, balance_rule, \
         day_count, annual_days, annual_days_after, threshold_years, pay_tiers, pay_bp, min_days, max_days, \
         once_per_employment, min_service_days, gender, paper_after_days, origin, event_rule, event_window_days, \
         self_service, private, min_notice_days, law_ref, max_days_per_year, audience, request_max_past_days, \
         request_max_future_days, half_day_allowed) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21, $22, \
         $23, $24, $25, $26, $27, $28, $29, $30, $31) \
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
    .bind(kept.origin.db_value())
    .bind(kept.event_rule.db_value())
    .bind(kept.event_window_days)
    .bind(kept.self_service)
    .bind(kept.private)
    .bind(kept.min_notice_days)
    .bind(&kept.law_ref)
    .bind(kept.max_days_per_year)
    .bind(audience_value)
    .bind(kept.request_max_past_days)
    .bind(kept.request_max_future_days)
    .bind(kept.half_day_allowed)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("insert leave type version"))?;
    row.as_ref()
        .map(to_type)
        .transpose()
        .map_err(query_failed("read leave type"))
}

/// The audit entry of a new type or version: every term of it (ids and codes only in the audience).
async fn record(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    action: Action,
    created: &LeaveType,
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action,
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
                "origin": created.origin, "event_rule": created.event_rule,
                "event_window_days": created.event_window_days, "self_service": created.self_service,
                "private": created.private, "min_notice_days": created.min_notice_days, "law_ref": created.law_ref,
                "max_days_per_year": created.max_days_per_year, "audience": created.audience,
                "request_max_past_days": created.request_max_past_days,
                "request_max_future_days": created.request_max_future_days,
                "half_day_allowed": created.half_day_allowed,
            })),
        },
    )
    .await?;
    Ok(())
}

/// R9: every field of the version below the law, refused at once.
fn check_floor(code: &str, input: &LeaveTypeVersionInput, kept: &Kept) -> Result<(), AppError> {
    let accrual = match (
        input.annual_days,
        input.annual_days_after,
        input.threshold_years,
    ) {
        (Some(a), Some(b), Some(c)) => Some((a, b, c)),
        _ => None,
    };
    let terms = VersionTerms {
        enabled: input.enabled,
        balance_rule: input.balance_rule,
        day_count: input.day_count,
        accrual,
        pay_tiers: input.pay_tiers.as_deref().unwrap_or_default(),
        pay_bp: input.pay_bp,
        min_days: input.min_days,
        max_days: input.max_days,
        once_per_employment: input.once_per_employment,
        min_service_days: input.min_service_days,
        gender: input.gender.as_deref(),
        paper_after_days: input.paper_after_days,
        event_window_days: kept.event_window_days,
        min_notice_days: kept.min_notice_days,
        private: kept.private,
        event_rule: kept.event_rule,
        self_service: kept.self_service,
        max_days_per_year: kept.max_days_per_year,
    };
    let below = law::below_floor(code, &terms);
    if below.is_empty() {
        return Ok(());
    }
    Err(AppError::validation(
        below
            .into_iter()
            .map(|field| field_error(field, BELOW_STATUTORY_MINIMUM))
            .collect(),
    ))
}

fn validate(input: &LeaveTypeVersionInput, kept: &Kept) -> Result<(), AppError> {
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
    if !in_range(kept.event_window_days, 1, 366) {
        fail("event_window_days", "OUT_OF_RANGE");
    }
    if kept.event_window_days.is_some() && kept.event_rule != EventRule::Required {
        fail("event_window_days", "FIELDS_DO_NOT_MATCH_RULE");
    }
    if !in_range(kept.max_days_per_year, 1, 366) {
        fail("max_days_per_year", "OUT_OF_RANGE");
    }
    let (window_min, window_max) = tenancy::settings::REQUEST_WINDOW_DAYS_RANGE;
    let window_range =
        i32::try_from(window_min).unwrap_or(-1)..=i32::try_from(window_max).unwrap_or(0);
    for (field, value) in [
        ("request_max_past_days", kept.request_max_past_days),
        ("request_max_future_days", kept.request_max_future_days),
    ] {
        if value.is_some_and(|days| !window_range.contains(&days)) {
            fail(field, "OUT_OF_RANGE");
        }
    }
    if !(0..=90).contains(&kept.min_notice_days) {
        fail("min_notice_days", "OUT_OF_RANGE");
    }
    if kept.half_day_allowed {
        // T-0253: the annual leave and the company's own types; a leave of an event is whole days. Until attendance
        // and payroll read the half (S2), only a type paid in full, so that no pay depends on a half day.
        if !kept.half_day_type
            || input.balance_rule == BalanceRule::SickTiers
            || input.pay_tiers.is_some()
            || kept.event_rule != EventRule::None
        {
            fail("half_day_allowed", "NOT_ALLOWED");
        } else if input.pay_bp != law::FULL_PAY_BP {
            fail("half_day_allowed", "NEEDS_FULL_PAY");
        }
    }
    if kept
        .law_ref
        .as_deref()
        .is_some_and(|text| !(1..=60).contains(&text.chars().count()))
    {
        fail("law_ref", "INVALID_VALUE");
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

/// The first version of `code` (one that starts later than the date asked for), if any.
async fn first_version(tx: &mut TenantTx, code: &str) -> Result<Option<LeaveType>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        type_columns!(),
        " FROM leave_types WHERE tenant_id = $1 AND code = $2 ORDER BY effective_from LIMIT 1"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(code)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find leave type"))?;
    row.as_ref()
        .map(to_type)
        .transpose()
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

/// The version `id`: the one a request was counted with (T-0153).
pub(crate) async fn version(tx: &mut TenantTx, id: Uuid) -> Result<Option<LeaveType>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        type_columns!(),
        " FROM leave_types WHERE tenant_id = $1 AND id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find leave type version"))?;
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
    let origin: String = row.try_get("origin")?;
    let origin = LeaveOrigin::from_db(&origin).ok_or_else(|| decode("origin"))?;
    let event_rule: String = row.try_get("event_rule")?;
    let code: String = row.try_get("code")?;
    let floor = match origin {
        LeaveOrigin::Statutory => law::statutory(&code).map(|law| LeaveTypeFloor::of(&law)),
        LeaveOrigin::Company => None,
    };
    Ok(LeaveType {
        id: row.try_get("id")?,
        code,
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
        audience_hidden: false,
        origin,
        event_rule: EventRule::from_db(&event_rule).ok_or_else(|| decode("event rule"))?,
        event_window_days: row.try_get("event_window_days")?,
        self_service: row.try_get("self_service")?,
        private: row.try_get("private")?,
        min_notice_days: row.try_get("min_notice_days")?,
        law_ref: row.try_get("law_ref")?,
        max_days_per_year: row.try_get("max_days_per_year")?,
        audience: row
            .try_get::<Option<serde_json::Value>, _>("audience")?
            .map(serde_json::from_value)
            .transpose()
            .map_err(|_| decode("audience"))?,
        request_max_past_days: row.try_get("request_max_past_days")?,
        request_max_future_days: row.try_get("request_max_future_days")?,
        half_day_allowed: row.try_get("half_day_allowed")?,
        floor,
    })
}
