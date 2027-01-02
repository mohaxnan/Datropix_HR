//! Managing the attendance policies (T-0237): list, create, change, delete, order, and the policies of one
//! employee. Changes need `time.shift.manage` (company-wide) and are audited; reading the lists needs a
//! company-wide `time.attendance.read`. Every change of a kind takes one lock, so positions never collide.
//!
//! Slice 2: a policy also names employee groups ([`TimePolicyGroupUses`] keeps a named group from being deleted),
//! and the list and [`conflicts_preview`] report the employees more than one policy names, with the one that
//! wins. Nothing is refused for a conflict: the order decides.

use std::collections::{HashMap, HashSet};

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, ErrorCode, FieldError, Timestamp};
use people::groups::uses::{GroupUse, GroupUseFuture, GroupUseKind, GroupUseSource};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    ExcuseRules, MAX_CONFLICTS_LISTED, MAX_POLICIES, MAX_TARGETS, OvertimeRules, PolicyRow,
    PunchCorrectionRules, Resolved, TimePolicyConflict, TimePolicyKind, check_excuse,
    check_punch_correction, checked_overtime, conflicts, fill_group_members, load_kind,
    load_kind_for, resolve, winner,
};
use crate::punch_location::{PunchLocationRules, check_punch_location, groups, overrides};
use crate::sheet::{Affected, refuse_confirmed_days};
use crate::{
    ATTENDANCE_READ, Attendance, SHIFT_MANAGE, field_error, query_failed, require_on_employee,
};

pub const POLICY_CREATE: Action = Action::new("time.policy.create");
pub const POLICY_UPDATE: Action = Action::new("time.policy.update");
pub const POLICY_DELETE: Action = Action::new("time.policy.delete");
pub const POLICY_ORDER: Action = Action::new("time.policy.order");
const ENTITY_TYPE: &str = "time_policy";

// --- shapes ---------------------------------------------------------------------------------------

/// A named attendance policy. Exactly the rules of its kind are set.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TimePolicy {
    pub id: Uuid,
    pub kind: TimePolicyKind,
    pub name: String,
    /// 1 = the top of the list: it wins over every policy below it.
    pub position: i32,
    /// Covers every employee; then `org_unit_ids`, `group_ids` and `employee_ids` are empty.
    pub applies_to_all: bool,
    /// Org units it covers, with their sub-units.
    pub org_unit_ids: Vec<Uuid>,
    pub employee_ids: Vec<Uuid>,
    /// Employee groups it covers: whoever is a member on the day. Always sent (not required in the contract so
    /// that older clients and mocks stay valid).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub group_ids: Vec<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub overtime: Option<OvertimeRules>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub excuse: Option<ExcuseRules>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub punch_correction: Option<PunchCorrectionRules>,
    /// The rules of a PUNCH_LOCATION policy (T-0242). Always sent (not required in the contract so that older
    /// clients and mocks stay valid).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub punch_location: Option<PunchLocationRules>,
    /// PUNCH_LOCATION only: the policy of every employee no policy covers (new hires included); exactly one per
    /// company. Always sent (not required in the contract, see `punch_location`).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub is_default: bool,
    /// Active employees for whom it wins today (for PUNCH_LOCATION: an employee's own policy counts first). 0 when
    /// `employee_count_hidden`.
    pub employee_count: i64,
    /// True: a policy of the kind names a group that reads personal data you may not see, so no policy of the
    /// kind says how many it covers (the numbers together would tell who is in the group). Always sent (not
    /// required in the contract so that older clients and mocks stay valid).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub employee_count_hidden: bool,
    /// Send it back as `expected_version` to change or delete it.
    pub version: i32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TimePolicyList {
    /// In position order: the first one that covers an employee wins.
    pub items: Vec<TimePolicy>,
    /// The employees more than one policy of the kind names. Always sent (not required in the contract so that
    /// older clients and mocks stay valid).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub conflicts: TimePolicyConflicts,
}

/// The active employees more than one policy of a kind names. Nothing is refused for it: the policy higher in the
/// list applies, and this says for whom.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TimePolicyConflicts {
    /// How many employees.
    pub count: i64,
    /// The first 200 of them, by employee id.
    pub items: Vec<TimePolicyConflict>,
    /// True: a policy names a group that reads personal data you may not see, so nobody is counted or listed.
    pub hidden: bool,
}

fn reported(mut found: Vec<TimePolicyConflict>) -> TimePolicyConflicts {
    let count = i64::try_from(found.len()).unwrap_or(i64::MAX);
    found.truncate(MAX_CONFLICTS_LISTED);
    TimePolicyConflicts {
        count,
        items: found,
        hidden: false,
    }
}

/// A new policy, or the whole of a changed one.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct TimePolicyInput {
    /// Cannot change once created.
    pub kind: TimePolicyKind,
    /// 1–100 characters, unique among the policies of the kind.
    pub name: String,
    pub applies_to_all: bool,
    /// Without `applies_to_all`: at least one org unit, employee or group (up to 500 each).
    #[serde(default)]
    pub org_unit_ids: Vec<Uuid>,
    #[serde(default)]
    pub employee_ids: Vec<Uuid>,
    /// Employee groups (`/v1/people/groups`): the policy covers whoever is a member on the day. A group that reads
    /// personal data needs your right to read personal data (403).
    #[serde(default)]
    pub group_ids: Vec<Uuid>,
    /// Required for OVERTIME, otherwise absent.
    pub overtime: Option<OvertimeRules>,
    /// Required for EXCUSE, otherwise absent.
    pub excuse: Option<ExcuseRules>,
    /// Required for PUNCH_CORRECTION, otherwise absent.
    pub punch_correction: Option<PunchCorrectionRules>,
    /// Required for PUNCH_LOCATION, otherwise absent (T-0242).
    #[serde(default)]
    pub punch_location: Option<PunchLocationRules>,
    /// PUNCH_LOCATION only. True makes it the default location policy and clears the mark on the one before; false on
    /// the default is refused (mark another one instead); absent = unchanged (create: not the default).
    #[serde(default)]
    pub is_default: Option<bool>,
    /// Required to change: the `version` you read. Ignored on create.
    pub expected_version: Option<i32>,
}

/// The new order of every policy of a kind.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct TimePolicyOrderInput {
    pub kind: TimePolicyKind,
    /// Every policy of the kind, each once, the winning one first.
    pub policy_ids: Vec<Uuid>,
}

/// The overtime policy of one employee; `policy_id` is null when the company has none yet (the default).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EffectiveOvertimePolicy {
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub policy_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name: Option<String>,
    pub rules: OvertimeRules,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EffectiveExcusePolicy {
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub policy_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name: Option<String>,
    pub rules: ExcuseRules,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EffectivePunchCorrectionPolicy {
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub policy_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name: Option<String>,
    pub rules: PunchCorrectionRules,
}

/// The policies that apply to one employee now. Null: the company has policies of that kind and none covers
/// him (for overtime: he cannot ask for it).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EffectiveTimePolicies {
    pub employee_id: Uuid,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub overtime: Option<EffectiveOvertimePolicy>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub excuse: Option<EffectiveExcusePolicy>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub punch_correction: Option<EffectivePunchCorrectionPolicy>,
    /// True: a policy names a group that reads personal data you may not see, so the three are null and say
    /// nothing (which policy wins would tell whether he is in the group). Never true for your own policies.
    /// Always sent (not required in the contract so that older clients and mocks stay valid).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub hidden: bool,
}

// --- checks ---------------------------------------------------------------------------------------

/// What is stored of an input.
#[derive(Debug)]
struct Normalized {
    name: String,
    applies_to_all: bool,
    org_unit_ids: Vec<Uuid>,
    employee_ids: Vec<Uuid>,
    group_ids: Vec<Uuid>,
    rules: Value,
    is_default: Option<bool>,
}

fn distinct(ids: &[Uuid]) -> Vec<Uuid> {
    let mut seen = HashSet::new();
    ids.iter().copied().filter(|id| seen.insert(*id)).collect()
}

fn normalize(input: &TimePolicyInput) -> Result<Normalized, AppError> {
    let mut problems: Vec<FieldError> = Vec::new();
    let name = input.name.trim().to_owned();
    if !(1..=100).contains(&name.chars().count()) {
        problems.push(field_error("name", "INVALID_LENGTH"));
    }
    let (units, employees) = (distinct(&input.org_unit_ids), distinct(&input.employee_ids));
    let groups = distinct(&input.group_ids);
    let no_targets = units.is_empty() && employees.is_empty() && groups.is_empty();
    if input.applies_to_all && !no_targets {
        problems.push(field_error("applies_to_all", "TARGETS_WITH_ALL"));
    }
    if !input.applies_to_all && no_targets {
        problems.push(field_error("applies_to_all", "NO_TARGETS"));
    }
    for (field, list) in [
        ("org_unit_ids", &units),
        ("employee_ids", &employees),
        ("group_ids", &groups),
    ] {
        if list.len() > MAX_TARGETS {
            problems.push(field_error(field, "TOO_MANY"));
        }
    }
    let present = [
        (
            TimePolicyKind::Overtime,
            "overtime",
            input.overtime.is_some(),
        ),
        (TimePolicyKind::Excuse, "excuse", input.excuse.is_some()),
        (
            TimePolicyKind::PunchCorrection,
            "punch_correction",
            input.punch_correction.is_some(),
        ),
        (
            TimePolicyKind::PunchLocation,
            "punch_location",
            input.punch_location.is_some(),
        ),
    ];
    for (kind, field, set) in present {
        match (kind == input.kind, set) {
            (true, false) => problems.push(field_error(field, "REQUIRED")),
            (false, true) => problems.push(field_error(field, "NOT_FOR_KIND")),
            _ => {}
        }
    }
    if input.is_default == Some(true) && input.kind != TimePolicyKind::PunchLocation {
        problems.push(field_error("is_default", "NOT_FOR_KIND"));
    }
    let rules = match input.kind {
        TimePolicyKind::Overtime => input
            .overtime
            .map(|rules| serde_json::to_value(checked_overtime(&rules, &mut problems))),
        TimePolicyKind::Excuse => input.excuse.as_ref().map(|rules| {
            check_excuse(rules, &mut problems);
            serde_json::to_value(rules)
        }),
        TimePolicyKind::PunchCorrection => input.punch_correction.map(|rules| {
            check_punch_correction(&rules, &mut problems);
            serde_json::to_value(rules)
        }),
        TimePolicyKind::PunchLocation => input.punch_location.as_ref().map(|rules| {
            check_punch_location(rules, &mut problems);
            serde_json::to_value(rules)
        }),
    }
    .transpose()
    .map_err(|_| AppError::internal())?;
    match rules {
        Some(rules) if problems.is_empty() => Ok(Normalized {
            name,
            applies_to_all: input.applies_to_all,
            org_unit_ids: units,
            employee_ids: employees,
            group_ids: groups,
            rules,
            is_default: input.is_default,
        }),
        _ => Err(AppError::validation(problems)),
    }
}

/// Puts the day from which an EXCUSE policy counts the whole lateness into what is stored ([`ExcuseRules::dated`]).
/// A day back that would change a day of a confirmed attendance sheet is refused (409 SHEET_CONFIRMED).
async fn date_lateness(
    tx: &mut TenantTx,
    n: &mut Normalized,
    (input, before): (&TimePolicyInput, Option<&ExcuseRules>),
    today: NaiveDate,
) -> Result<(), AppError> {
    let Some(rules) = input.excuse.as_ref() else {
        return Ok(());
    };
    let (rules, changed) = rules
        .dated(before, today)
        .map_err(|problem| AppError::validation(vec![problem]))?;
    if let Some((first, last)) = changed {
        refuse_confirmed_days(tx, Affected::Company, first, Some(last))
            .await
            .map_err(|mut error| {
                for detail in &mut error.details {
                    detail.field = "excuse.whole_lateness_from".to_owned();
                }
                error
            })?;
    }
    n.rules = serde_json::to_value(rules).map_err(|_| AppError::internal())?;
    Ok(())
}

fn conflict(field: &str, code: &str, message: &str) -> AppError {
    AppError {
        code: ErrorCode::Conflict,
        message: message.to_owned(),
        details: vec![field_error(field, code)],
    }
}

// --- reads ----------------------------------------------------------------------------------------

fn decode<T: for<'de> Deserialize<'de>>(policy: &PolicyRow) -> Result<T, AppError> {
    serde_json::from_value(policy.rules.clone()).map_err(|_| {
        tracing::error!(policy = %policy.id, "stored time policy rules do not decode");
        AppError::internal()
    })
}

fn view(policy: &PolicyRow, employee_count: i64) -> Result<TimePolicy, AppError> {
    let mut shown = TimePolicy {
        id: policy.id,
        kind: policy.kind,
        name: policy.name.clone(),
        position: policy.position,
        applies_to_all: policy.applies_to_all,
        org_unit_ids: policy.org_unit_ids.clone(),
        employee_ids: policy.employee_ids.clone(),
        group_ids: policy.group_ids.clone(),
        overtime: None,
        excuse: None,
        punch_correction: None,
        punch_location: None,
        is_default: policy.is_default,
        employee_count,
        employee_count_hidden: false,
        version: policy.version,
        created_at: Timestamp::from_datetime(policy.created_at),
        updated_at: Timestamp::from_datetime(policy.updated_at),
    };
    match policy.kind {
        TimePolicyKind::Overtime => shown.overtime = Some(decode(policy)?),
        TimePolicyKind::Excuse => shown.excuse = Some(decode(policy)?),
        TimePolicyKind::PunchCorrection => shown.punch_correction = Some(decode(policy)?),
        TimePolicyKind::PunchLocation => shown.punch_location = Some(decode(policy)?),
    }
    Ok(shown)
}

/// How many active employees each policy wins for, and the employees more than one policy names. An employee
/// with his own location policy (T-0242) is no conflict: that was chosen for him.
async fn standing(
    tx: &mut TenantTx,
    policies: &[PolicyRow],
) -> Result<(HashMap<Uuid, i64>, Vec<TimePolicyConflict>), AppError> {
    let employees = people::directory::active_employees(tx).await?;
    let chains = crate::book::unit_chains(tx, &employees).await?;
    // An employee's own location policy wins over the order (T-0242).
    let own = match policies.first().map(|policy| policy.kind) {
        Some(TimePolicyKind::PunchLocation) => overrides::override_map(tx).await?,
        _ => HashMap::new(),
    };
    let mut counts: HashMap<Uuid, i64> = HashMap::new();
    let mut by_order: Vec<(Uuid, &[Uuid])> = Vec::new();
    for employee in &employees {
        let chain = chains.get(&employee.id).map_or(&[][..], Vec::as_slice);
        let named = own
            .get(&employee.id)
            .filter(|id| policies.iter().any(|policy| policy.id == **id))
            .copied();
        if named.is_none() {
            by_order.push((employee.id, chain));
        }
        let found = named
            .or_else(|| winner(policies, employee.id, chain).map(|p| p.id))
            .or_else(|| policies.iter().find(|p| p.is_default).map(|p| p.id));
        if let Some(id) = found {
            *counts.entry(id).or_default() += 1;
        }
    }
    let found = conflicts(policies, &by_order);
    Ok((counts, found))
}

/// The list of a kind as `caller` may see it, with the groups judged at `today`. When a policy of the kind names
/// a group whose members he may not see (it reads personal data, T-0240), nobody is counted and no conflict is
/// listed: who is in two policies, and how many each policy covers, would tell who is in the group.
async fn list_in(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    kind: TimePolicyKind,
    today: NaiveDate,
) -> Result<TimePolicyList, AppError> {
    let policies = load_kind(tx, kind, today).await?;
    if members_hidden(tx, caller, &groups_of(&policies)).await? {
        let items = policies
            .iter()
            .map(|policy| {
                view(policy, 0).map(|shown| TimePolicy {
                    employee_count_hidden: true,
                    ..shown
                })
            })
            .collect::<Result<_, _>>()?;
        return Ok(TimePolicyList {
            items,
            conflicts: hidden_conflicts(),
        });
    }
    let (counts, found) = standing(tx, &policies).await?;
    let items = policies
        .iter()
        .map(|policy| view(policy, counts.get(&policy.id).copied().unwrap_or(0)))
        .collect::<Result<_, _>>()?;
    Ok(TimePolicyList {
        items,
        conflicts: reported(found),
    })
}

/// Every group the policies name.
fn groups_of(policies: &[PolicyRow]) -> Vec<Uuid> {
    let mut groups: Vec<Uuid> = policies
        .iter()
        .flat_map(|policy| policy.group_ids.iter().copied())
        .collect();
    groups.sort_unstable();
    groups.dedup();
    groups
}

fn hidden_conflicts() -> TimePolicyConflicts {
    TimePolicyConflicts {
        hidden: true,
        ..TimePolicyConflicts::default()
    }
}

/// True when one of `groups` reads personal data and the caller may not read it: what tells who its members are
/// is then hidden from him ([`require_group_reader`]).
async fn members_hidden(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    groups: &[Uuid],
) -> Result<bool, AppError> {
    match require_group_reader(tx, caller, groups).await {
        Ok(()) => Ok(false),
        Err(error) if error.code == ErrorCode::Forbidden => Ok(true),
        Err(error) => Err(error),
    }
}

/// 403 when one of `groups` reads personal data and the caller may not read it (the rule of every reader of a
/// group's members, `people::groups::require_personal_right`).
async fn require_group_reader(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    groups: &[Uuid],
) -> Result<(), AppError> {
    if groups.is_empty() {
        return Ok(());
    }
    let rights = people::custom_fields::Rights::of(caller, tx).await?;
    people::groups::require_personal_right(tx, rights, groups).await
}

async fn shown(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    (kind, id): (TimePolicyKind, Uuid),
    today: NaiveDate,
) -> Result<TimePolicy, AppError> {
    list_in(tx, caller, kind, today)
        .await?
        .items
        .into_iter()
        .find(|policy| policy.id == id)
        .ok_or_else(AppError::internal)
}

/// The kind of a policy, or 404.
async fn kind_of(tx: &mut TenantTx, id: Uuid) -> Result<TimePolicyKind, AppError> {
    let kind: Option<String> =
        sqlx::query_scalar("SELECT kind FROM time_policies WHERE tenant_id = $1 AND id = $2")
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(query_failed("find time policy"))?;
    kind.as_deref()
        .and_then(TimePolicyKind::from_db)
        .ok_or_else(AppError::not_found)
}

// --- writes ---------------------------------------------------------------------------------------

/// Changes of one kind wait for each other (also location groups and overrides: [`TimePolicyKind::PunchLocation`]).
pub(crate) async fn lock_kind(tx: &mut TenantTx, kind: TimePolicyKind) -> Result<(), AppError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('time.policy:' || $1::text || ':' || $2, 0))")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(kind.db_value())
        .execute(&mut **tx)
        .await
        .map_err(query_failed("lock time policies"))?;
    Ok(())
}

/// A kind without any policy gets the default one, written as a real policy at the top (the behaviour before
/// policies existed). Called with the kind locked.
async fn ensure_default(tx: &mut TenantTx, kind: TimePolicyKind) -> Result<(), AppError> {
    let present: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM time_policies WHERE tenant_id = $1 AND kind = $2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(kind.db_value())
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check time policies"))?;
    if present {
        return Ok(());
    }
    let rules = match kind {
        TimePolicyKind::Overtime => serde_json::to_value(OvertimeRules::builtin()),
        TimePolicyKind::Excuse => serde_json::to_value(ExcuseRules::builtin()),
        TimePolicyKind::PunchCorrection => serde_json::to_value(PunchCorrectionRules::default()),
        // Nobody punches himself: the behaviour before T-0242.
        TimePolicyKind::PunchLocation => serde_json::to_value(PunchLocationRules::builtin()),
    }
    .map_err(|_| AppError::internal())?;
    let arabic = tenancy::current_settings(tx).await?.default_language == "ar";
    let name = if arabic {
        "السياسة الافتراضية"
    } else {
        "Default"
    };
    // The location default is also THE default location policy (T-0242).
    sqlx::query(
        "INSERT INTO time_policies (tenant_id, kind, name, position, applies_to_all, rules, is_default) \
         VALUES ($1, $2, $3, 1, true, $4, $5)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(kind.db_value())
    .bind(name)
    .bind(rules)
    .bind(kind == TimePolicyKind::PunchLocation)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("write default time policy"))?;
    Ok(())
}

/// The org units and employees named must be of this company.
async fn check_targets(tx: &mut TenantTx, n: &Normalized) -> Result<(), AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let units: i64 =
        sqlx::query_scalar("SELECT count(*) FROM org_units WHERE tenant_id = $1 AND id = ANY($2)")
            .bind(tenant)
            .bind(&n.org_unit_ids)
            .fetch_one(&mut **tx)
            .await
            .map_err(query_failed("check org units of a time policy"))?;
    let employees: i64 =
        sqlx::query_scalar("SELECT count(*) FROM employees WHERE tenant_id = $1 AND id = ANY($2)")
            .bind(tenant)
            .bind(&n.employee_ids)
            .fetch_one(&mut **tx)
            .await
            .map_err(query_failed("check employees of a time policy"))?;
    let mut problems = Vec::new();
    if usize::try_from(units).ok() != Some(n.org_unit_ids.len()) {
        problems.push(field_error("org_unit_ids", "UNKNOWN_ID"));
    }
    if usize::try_from(employees).ok() != Some(n.employee_ids.len()) {
        problems.push(field_error("employee_ids", "UNKNOWN_ID"));
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(AppError::validation(problems))
    }
}

/// The employee groups named are of this company (400 `group_ids` UNKNOWN_ID) and the caller may see who they
/// admit (403). Each is locked until the commit, so it cannot be deleted while it is put to use.
async fn check_employee_groups(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    n: &Normalized,
) -> Result<(), AppError> {
    if n.group_ids.is_empty() {
        return Ok(());
    }
    let found = people::groups::lock_shared(tx, &n.group_ids).await?;
    if n.group_ids.iter().any(|group| !found.contains(group)) {
        return Err(crate::invalid("group_ids", "UNKNOWN_ID"));
    }
    require_group_reader(tx, caller, &n.group_ids).await
}

/// The location group a PUNCH_LOCATION policy names is one of this company's (400 UNKNOWN_ID). Called with the kind
/// locked, so the group cannot be deleted meanwhile.
async fn check_group(tx: &mut TenantTx, input: &TimePolicyInput) -> Result<(), AppError> {
    let group = input
        .punch_location
        .as_ref()
        .and_then(|rules| rules.location_group_id);
    match group {
        Some(group) if !groups::exists(tx, group).await? => Err(crate::invalid(
            "punch_location.location_group_id",
            "UNKNOWN_ID",
        )),
        _ => Ok(()),
    }
}

/// Takes the default mark from every other policy of the kind, before `id` gets it (one default per company).
async fn clear_default(tx: &mut TenantTx, kind: TimePolicyKind, id: Uuid) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE time_policies SET is_default = false, version = version + 1 \
         WHERE tenant_id = $1 AND kind = $2 AND is_default AND id <> $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(kind.db_value())
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("clear the default time policy"))?;
    Ok(())
}

async fn set_default(tx: &mut TenantTx, kind: TimePolicyKind, id: Uuid) -> Result<(), AppError> {
    clear_default(tx, kind, id).await?;
    sqlx::query("UPDATE time_policies SET is_default = true WHERE tenant_id = $1 AND id = $2 AND NOT is_default")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("mark the default time policy"))?;
    Ok(())
}

/// Whether a new policy goes directly above the last policy of its kind instead of below it. Only above a last
/// policy that covers everybody, which then stays the rule for everybody else, new hires included:
/// - a new policy that names people (org units, groups or employees), of every kind: it applies to them as soon
///   as it is saved, instead of standing without effect below the policy for everybody;
/// - a new location policy also when it covers everybody itself (T-0242, unchanged): the default location policy
///   lets nobody punch, and the policy that opens punching for everybody must not wait below it.
///
/// A new policy for everybody of the other kinds goes to the bottom (unchanged): above the last one it would
/// replace the rule of everybody at once, overtime pay included, and no report would say so.
/// The one rule of a save ([`new_position`]) and of the conflict preview ([`place`]).
fn goes_above_last(
    kind: TimePolicyKind,
    last_for_everybody: Option<bool>,
    new_for_everybody: bool,
) -> bool {
    last_for_everybody == Some(true)
        && (!new_for_everybody || kind == TimePolicyKind::PunchLocation)
}

/// The position of a new policy: the bottom of its list, or the place of a last policy that covers everybody,
/// which moves one down ([`goes_above_last`]). Called with the kind locked.
async fn new_position(
    tx: &mut TenantTx,
    kind: TimePolicyKind,
    for_everybody: bool,
) -> Result<i32, AppError> {
    let last: Option<(i32, bool, Uuid)> = sqlx::query_as(
        "SELECT position, applies_to_all, id FROM time_policies WHERE tenant_id = $1 AND kind = $2 \
         ORDER BY position DESC LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(kind.db_value())
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read last time policy"))?;
    let Some((position, last_for_everybody, id)) = last else {
        return Ok(1);
    };
    if !goes_above_last(kind, Some(last_for_everybody), for_everybody) {
        return Ok(position + 1);
    }
    // The unique position is checked at commit.
    sqlx::query(
        "UPDATE time_policies SET position = position + 1, version = version + 1 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("move the catch-all time policy down"))?;
    Ok(position)
}

/// Another policy of the kind has the name (names compare without case and outer spaces).
async fn name_taken(
    tx: &mut TenantTx,
    kind: TimePolicyKind,
    name: &str,
    except: Option<Uuid>,
) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM time_policies WHERE tenant_id = $1 AND kind = $2 \
         AND lower(btrim(name)) = lower(btrim($3)) AND ($4::uuid IS NULL OR id <> $4))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(kind.db_value())
    .bind(name)
    .bind(except)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check time policy name"))
}

async fn write_targets(tx: &mut TenantTx, id: Uuid, n: &Normalized) -> Result<(), AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    sqlx::query("DELETE FROM time_policy_targets WHERE tenant_id = $1 AND policy_id = $2")
        .bind(tenant)
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("clear time policy targets"))?;
    sqlx::query(
        "INSERT INTO time_policy_targets (tenant_id, policy_id, org_unit_id, employee_id, group_id) \
         SELECT $1, $2, unit, NULL::uuid, NULL::uuid FROM unnest($3::uuid[]) AS unit \
         UNION ALL SELECT $1, $2, NULL, person, NULL FROM unnest($4::uuid[]) AS person \
         UNION ALL SELECT $1, $2, NULL, NULL, named FROM unnest($5::uuid[]) AS named",
    )
    .bind(tenant)
    .bind(id)
    .bind(&n.org_unit_ids)
    .bind(&n.employee_ids)
    .bind(&n.group_ids)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("write time policy targets"))?;
    Ok(())
}

fn audit_of(policy: &TimePolicy) -> Value {
    json!({
        "kind": policy.kind, "name": policy.name, "position": policy.position,
        "applies_to_all": policy.applies_to_all, "org_unit_ids": policy.org_unit_ids,
        "employee_ids": policy.employee_ids, "group_ids": policy.group_ids,
        "overtime": policy.overtime, "excuse": policy.excuse,
        "punch_correction": policy.punch_correction, "punch_location": policy.punch_location,
        "is_default": policy.is_default,
    })
}

async fn record(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    (action, id): (Action, Uuid),
    (before, after): (Option<Value>, Option<Value>),
) -> Result<(), AppError> {
    let event = AuditEvent {
        action,
        entity_type: ENTITY_TYPE,
        entity_id: Some(id),
        before,
        after,
    };
    audit::record(tx, &Actor::from_principal(&caller.principal), meta, event).await?;
    Ok(())
}

// --- services -------------------------------------------------------------------------------------

/// Needs a company-wide `time.attendance.read`. A kind without any policy gets its default one first.
pub async fn list(
    module: &Attendance,
    caller: &Caller<'_>,
    kind: TimePolicyKind,
) -> Result<TimePolicyList, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, ATTENDANCE_READ).await?;
    if load_kind(&mut tx, kind, module.today()).await?.is_empty() {
        lock_kind(&mut tx, kind).await?;
        ensure_default(&mut tx, kind).await?;
    }
    let list = list_in(&mut tx, caller, kind, module.today()).await?;
    tx.commit().await?;
    Ok(list)
}

/// What the conflict report of the kind would say if `input` were saved: as a new policy (at the place a new one
/// gets), or in place of the policy `policy_id` (its position stays). Nothing is stored. Needs `time.shift.manage`
/// and passes the checks of a save (400 as [`create`]; 403 for a group whose members the caller may not see; 404
/// for an unknown `policy_id`). In the answer a policy that is not saved yet has the nil id.
pub async fn conflicts_preview(
    module: &Attendance,
    caller: &Caller<'_>,
    policy_id: Option<Uuid>,
    input: &TimePolicyInput,
) -> Result<TimePolicyConflicts, AppError> {
    let n = normalize(input)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SHIFT_MANAGE).await?;
    if let Some(id) = policy_id
        && kind_of(&mut tx, id).await? != input.kind
    {
        return Err(crate::invalid("kind", "KIND_FIXED"));
    }
    check_targets(&mut tx, &n).await?;
    check_employee_groups(&mut tx, caller, &n).await?;
    let today = module.today();
    let mut policies = load_kind(&mut tx, input.kind, today).await?;
    // The answer names people by the policies that cover them: also the groups of the SAVED policies, which the
    // check of a save above does not look at. Hidden as on the list when he may not see one of them.
    if members_hidden(&mut tx, caller, &groups_of(&policies)).await? {
        tx.commit().await?;
        return Ok(hidden_conflicts());
    }
    let now = module.now();
    let mut draft = PolicyRow {
        id: policy_id.unwrap_or_else(Uuid::nil),
        kind: input.kind,
        name: n.name,
        position: 0,
        applies_to_all: n.applies_to_all,
        org_unit_ids: n.org_unit_ids,
        employee_ids: n.employee_ids,
        group_ids: n.group_ids,
        group_members: HashSet::new(),
        rules: n.rules,
        is_default: false,
        version: 0,
        created_at: now,
        updated_at: now,
    };
    fill_group_members(&mut tx, std::slice::from_mut(&mut draft), None, today).await?;
    place(&mut policies, draft);
    let (_, found) = standing(&mut tx, &policies).await?;
    tx.commit().await?;
    Ok(reported(found))
}

/// Puts `draft` where a save would: in place of the policy with its id (a change never moves a policy), else at
/// the bottom or directly above a last policy that covers everybody, as [`goes_above_last`] says.
fn place(policies: &mut Vec<PolicyRow>, draft: PolicyRow) {
    if let Some(stored) = policies.iter_mut().find(|policy| policy.id == draft.id) {
        let (position, is_default) = (stored.position, stored.is_default);
        *stored = PolicyRow {
            position,
            is_default,
            ..draft
        };
        return;
    }
    let last = policies.last().map(|last| last.applies_to_all);
    let above = goes_above_last(draft.kind, last, draft.applies_to_all);
    let at = policies.len() - usize::from(above);
    policies.insert(at, draft);
}

/// The attendance policies that name a group: the port of `people::groups::uses` (registered by the composition
/// root). A group a policy names is not deleted; `code` is the policy's kind.
#[derive(Debug, Clone, Copy, Default)]
pub struct TimePolicyGroupUses;

impl GroupUseSource for TimePolicyGroupUses {
    fn kind(&self) -> GroupUseKind {
        GroupUseKind::TimePolicyTarget
    }

    fn uses_of<'a>(&'a self, tx: &'a mut TenantTx, group_id: Uuid) -> GroupUseFuture<'a> {
        Box::pin(async move {
            let rows: Vec<(Uuid, String, String)> = sqlx::query_as(
                "SELECT p.id, p.kind, p.name FROM time_policies p \
                 WHERE p.tenant_id = $1 AND EXISTS (SELECT 1 FROM time_policy_targets t \
                     WHERE t.tenant_id = p.tenant_id AND t.policy_id = p.id AND t.group_id = $2) \
                 ORDER BY p.kind, p.position",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(group_id)
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("list time policies using a group"))?;
            Ok(rows
                .into_iter()
                .map(|(id, kind, name)| GroupUse {
                    kind: GroupUseKind::TimePolicyTarget,
                    id,
                    code: Some(kind),
                    name_ar: name.clone(),
                    name_en: name,
                })
                .collect())
        })
    }
}

/// Needs a company-wide `time.attendance.read`. 404 for an unknown id.
pub async fn get(
    module: &Attendance,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<TimePolicy, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, ATTENDANCE_READ).await?;
    let kind = kind_of(&mut tx, id).await?;
    let policy = shown(&mut tx, caller, (kind, id), module.today()).await?;
    tx.commit().await?;
    Ok(policy)
}

/// Needs `time.shift.manage` (company-wide). A new policy that names people goes directly above a last policy that
/// covers everybody (so also above the default one written first) and applies to them at once; so does every new
/// location policy. Any other new policy goes to the bottom of its list ([`goes_above_last`]). Audited.
pub async fn create(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &TimePolicyInput,
) -> Result<TimePolicy, AppError> {
    let mut n = normalize(input)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SHIFT_MANAGE).await?;
    lock_kind(&mut tx, input.kind).await?;
    ensure_default(&mut tx, input.kind).await?;
    check_targets(&mut tx, &n).await?;
    check_employee_groups(&mut tx, caller, &n).await?;
    if name_taken(&mut tx, input.kind, &n.name, None).await? {
        return Err(conflict(
            "name",
            "NAME_TAKEN",
            "Another policy of this kind has this name.",
        ));
    }
    check_group(&mut tx, input).await?;
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM time_policies WHERE tenant_id = $1 AND kind = $2")
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(input.kind.db_value())
            .fetch_one(&mut *tx)
            .await
            .map_err(query_failed("count time policies"))?;
    if count >= MAX_POLICIES {
        return Err(conflict(
            "kind",
            "TOO_MANY",
            "This kind has as many policies as allowed.",
        ));
    }
    date_lateness(&mut tx, &mut n, (input, None), module.today()).await?;
    let position = new_position(&mut tx, input.kind, n.applies_to_all).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO time_policies (tenant_id, kind, name, position, applies_to_all, rules) \
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(input.kind.db_value())
    .bind(&n.name)
    .bind(position)
    .bind(n.applies_to_all)
    .bind(&n.rules)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("insert time policy"))?;
    write_targets(&mut tx, id, &n).await?;
    if n.is_default == Some(true) {
        set_default(&mut tx, input.kind, id).await?;
    }
    let created = shown(&mut tx, caller, (input.kind, id), module.today()).await?;
    record(
        &mut tx,
        caller,
        meta,
        (POLICY_CREATE, id),
        (None, Some(audit_of(&created))),
    )
    .await?;
    tx.commit().await?;
    Ok(created)
}

/// Needs `time.shift.manage` (company-wide). Replaces name, coverage and rules; the position stays. 409
/// `expected_version` STALE_VERSION when it changed since it was read. Audited with before / after.
pub async fn update(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &TimePolicyInput,
) -> Result<TimePolicy, AppError> {
    let mut n = normalize(input)?;
    let Some(expected) = input.expected_version else {
        return Err(crate::invalid("expected_version", "REQUIRED"));
    };
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SHIFT_MANAGE).await?;
    let kind = kind_of(&mut tx, id).await?;
    if kind != input.kind {
        return Err(crate::invalid("kind", "KIND_FIXED"));
    }
    lock_kind(&mut tx, kind).await?;
    let before = shown(&mut tx, caller, (kind, id), module.today()).await?;
    if before.version != expected {
        return Err(stale());
    }
    check_targets(&mut tx, &n).await?;
    check_employee_groups(&mut tx, caller, &n).await?;
    check_group(&mut tx, input).await?;
    if name_taken(&mut tx, kind, &n.name, Some(id)).await? {
        return Err(conflict(
            "name",
            "NAME_TAKEN",
            "Another policy of this kind has this name.",
        ));
    }
    let had = (input, before.excuse.as_ref());
    date_lateness(&mut tx, &mut n, had, module.today()).await?;
    sqlx::query(
        "UPDATE time_policies SET name = $3, applies_to_all = $4, rules = $5, version = version + 1 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(&n.name)
    .bind(n.applies_to_all)
    .bind(&n.rules)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("update time policy"))?;
    write_targets(&mut tx, id, &n).await?;
    match (before.is_default, n.is_default) {
        (false, Some(true)) => set_default(&mut tx, kind, id).await?,
        (true, Some(false)) => {
            return Err(conflict(
                "is_default",
                "DEFAULT_REQUIRED",
                "The company needs a default location policy: mark another one instead.",
            ));
        }
        _ => {}
    }
    let after = shown(&mut tx, caller, (kind, id), module.today()).await?;
    let change = (Some(audit_of(&before)), Some(audit_of(&after)));
    record(&mut tx, caller, meta, (POLICY_UPDATE, id), change).await?;
    tx.commit().await?;
    Ok(after)
}

fn stale() -> AppError {
    conflict(
        "expected_version",
        "STALE_VERSION",
        "This policy was changed since you read it. Read it again.",
    )
}

/// Needs `time.shift.manage` (company-wide). The last policy of a kind stays (409 `id` LAST_POLICY): a company
/// that wants nobody covered narrows it instead. A location policy some employee has as his own stays (409 `id`
/// IN_USE). Audited.
pub async fn delete(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    expected_version: i32,
) -> Result<(), AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SHIFT_MANAGE).await?;
    let kind = kind_of(&mut tx, id).await?;
    lock_kind(&mut tx, kind).await?;
    let list = list_in(&mut tx, caller, kind, module.today()).await?;
    let before = list
        .items
        .iter()
        .find(|policy| policy.id == id)
        .ok_or_else(AppError::internal)?;
    if before.version != expected_version {
        return Err(stale());
    }
    if list.items.len() == 1 {
        return Err(conflict(
            "id",
            "LAST_POLICY",
            "The last policy of a kind cannot be deleted.",
        ));
    }
    if before.is_default {
        return Err(conflict(
            "id",
            "IS_DEFAULT",
            "The default location policy cannot be deleted: mark another one first.",
        ));
    }
    if kind == TimePolicyKind::PunchLocation && overrides::holders(&mut tx, id).await? > 0 {
        return Err(conflict(
            "id",
            "IN_USE",
            "Some employees have this policy as their own.",
        ));
    }
    sqlx::query("DELETE FROM time_policies WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("delete time policy"))?;
    record(
        &mut tx,
        caller,
        meta,
        (POLICY_DELETE, id),
        (Some(audit_of(before)), None),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Needs `time.shift.manage` (company-wide). `policy_ids` must name every policy of the kind once (400
/// `policy_ids` NOT_THE_SAME_SET). Positions become 1, 2, 3, … Audited.
pub async fn order(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &TimePolicyOrderInput,
) -> Result<TimePolicyList, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SHIFT_MANAGE).await?;
    lock_kind(&mut tx, input.kind).await?;
    ensure_default(&mut tx, input.kind).await?;
    let stored = load_kind(&mut tx, input.kind, module.today()).await?;
    let wanted: HashSet<Uuid> = input.policy_ids.iter().copied().collect();
    let present: HashSet<Uuid> = stored.iter().map(|policy| policy.id).collect();
    if wanted.len() != input.policy_ids.len() || wanted != present {
        return Err(crate::invalid("policy_ids", "NOT_THE_SAME_SET"));
    }
    let before: Vec<Uuid> = stored.iter().map(|policy| policy.id).collect();
    let positions: Vec<i32> =
        (1..=i32::try_from(input.policy_ids.len()).map_err(|_| AppError::internal())?).collect();
    // The unique position is checked at commit, so the rows may pass through each other's positions.
    sqlx::query(
        "UPDATE time_policies p SET position = o.position, version = p.version + 1 \
         FROM unnest($2::uuid[], $3::int[]) AS o(id, position) \
         WHERE p.tenant_id = $1 AND p.id = o.id AND p.position <> o.position",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&input.policy_ids)
    .bind(&positions)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("order time policies"))?;
    let list = list_in(&mut tx, caller, input.kind, module.today()).await?;
    let first = input.policy_ids.first().copied().unwrap_or_default();
    let change = (
        Some(json!({ "kind": input.kind, "policy_ids": before })),
        Some(json!({ "kind": input.kind, "policy_ids": input.policy_ids })),
    );
    record(&mut tx, caller, meta, (POLICY_ORDER, first), change).await?;
    tx.commit().await?;
    Ok(list)
}

/// Needs `time.attendance.read` covering the employee (his own included).
pub async fn effective(
    module: &Attendance,
    caller: &Caller<'_>,
    employee_id: Uuid,
) -> Result<EffectiveTimePolicies, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = require_on_employee(&mut tx, caller, ATTENDANCE_READ, employee_id).await?;
    let chains = crate::book::unit_chains(&mut tx, std::slice::from_ref(&employee)).await?;
    let chain = chains.get(&employee.id).map_or(&[][..], Vec::as_slice);
    let (only, today) = (Some(employee.id), module.today());
    let overtime = load_kind_for(&mut tx, TimePolicyKind::Overtime, only, today).await?;
    let excuse = load_kind_for(&mut tx, TimePolicyKind::Excuse, only, today).await?;
    let correction = load_kind_for(&mut tx, TimePolicyKind::PunchCorrection, only, today).await?;
    // Which policy wins for somebody tells whether he is in a group a policy names: not for a reader who may not
    // see that group's members. His own policy is always his to read.
    let own = employee.membership_id == Some(caller.principal.membership_id);
    let mut groups = groups_of(&overtime);
    groups.extend(groups_of(&excuse));
    groups.extend(groups_of(&correction));
    if !own && members_hidden(&mut tx, caller, &groups).await? {
        tx.commit().await?;
        return Ok(EffectiveTimePolicies {
            employee_id: employee.id,
            overtime: None,
            excuse: None,
            punch_correction: None,
            hidden: true,
        });
    }
    tx.commit().await?;
    let overtime = resolve(&overtime, employee.id, chain, OvertimeRules::builtin())?;
    let excuse = resolve(&excuse, employee.id, chain, ExcuseRules::builtin())?;
    let correction = resolve(
        &correction,
        employee.id,
        chain,
        PunchCorrectionRules::default(),
    )?;
    Ok(EffectiveTimePolicies {
        employee_id: employee.id,
        overtime: parts(overtime).map(|(policy_id, name, rules)| EffectiveOvertimePolicy {
            policy_id,
            name,
            rules,
        }),
        excuse: parts(excuse).map(|(policy_id, name, rules)| EffectiveExcusePolicy {
            policy_id,
            name,
            rules,
        }),
        punch_correction: parts(correction).map(|(policy_id, name, rules)| {
            EffectivePunchCorrectionPolicy {
                policy_id,
                name,
                rules,
            }
        }),
        hidden: false,
    })
}

fn parts<T>(resolved: Resolved<T>) -> Option<(Option<Uuid>, Option<String>, T)> {
    match resolved {
        Resolved::Builtin(rules) => Some((None, None, rules)),
        Resolved::Policy { id, name, rules } => Some((Some(id), Some(name), rules)),
        Resolved::None => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policies::{OvertimeLimits, OvertimeRate};

    fn input(kind: TimePolicyKind) -> TimePolicyInput {
        TimePolicyInput {
            kind,
            name: "  Sales  ".to_owned(),
            applies_to_all: true,
            org_unit_ids: Vec::new(),
            employee_ids: Vec::new(),
            group_ids: Vec::new(),
            overtime: None,
            excuse: None,
            punch_correction: None,
            punch_location: None,
            is_default: None,
            expected_version: None,
        }
    }

    fn codes(error: &AppError) -> Vec<(&str, &str)> {
        error
            .details
            .iter()
            .map(|p| (p.field.as_str(), p.code.as_str()))
            .collect()
    }

    #[test]
    fn a_policy_carries_the_rules_of_its_kind_only() {
        let mut overtime = input(TimePolicyKind::Overtime);
        overtime.overtime = Some(OvertimeRules::builtin());
        let n = normalize(&overtime).unwrap();
        assert_eq!(n.name, "Sales");
        assert_eq!(n.rules["money"]["multiplier_bp"], 15_000);

        let mut both = overtime.clone();
        both.punch_correction = Some(PunchCorrectionRules::default());
        assert_eq!(
            codes(&normalize(&both).unwrap_err()),
            [("punch_correction", "NOT_FOR_KIND")]
        );
        let missing = input(TimePolicyKind::Excuse);
        assert_eq!(
            codes(&normalize(&missing).unwrap_err()),
            [("excuse", "REQUIRED")]
        );
    }

    #[test]
    fn coverage_is_everybody_or_named_targets() {
        let mut policy = input(TimePolicyKind::PunchCorrection);
        policy.punch_correction = Some(PunchCorrectionRules::default());
        policy.applies_to_all = false;
        assert_eq!(
            codes(&normalize(&policy).unwrap_err()),
            [("applies_to_all", "NO_TARGETS")]
        );
        let person = Uuid::from_u128(7);
        policy.employee_ids = vec![person, person];
        assert_eq!(normalize(&policy).unwrap().employee_ids, [person]);
        policy.applies_to_all = true;
        assert_eq!(
            codes(&normalize(&policy).unwrap_err()),
            [("applies_to_all", "TARGETS_WITH_ALL")]
        );
    }

    #[test]
    fn a_custom_rate_below_the_law_is_refused_with_the_other_problems() {
        let mut policy = input(TimePolicyKind::Overtime);
        policy.name = String::new();
        let mut rules = OvertimeRules::builtin();
        rules.money.rate = OvertimeRate::Custom;
        rules.money.multiplier_bp = Some(12_500);
        rules.limits = Some(OvertimeLimits::default());
        policy.overtime = Some(rules);
        assert_eq!(
            codes(&normalize(&policy).unwrap_err()),
            [
                ("name", "INVALID_LENGTH"),
                ("overtime.money.multiplier_bp", "BELOW_LEGAL_MINIMUM"),
                ("overtime.limits", "AT_LEAST_ONE"),
            ]
        );
    }

    #[test]
    fn a_group_alone_is_a_target_and_a_draft_is_placed_where_a_save_puts_it() {
        let group = Uuid::from_u128(9);
        let mut policy = input(TimePolicyKind::PunchCorrection);
        policy.punch_correction = Some(PunchCorrectionRules::default());
        policy.applies_to_all = false;
        policy.group_ids = vec![group, group];
        assert_eq!(normalize(&policy).unwrap().group_ids, vec![group]);
        policy.applies_to_all = true;
        assert_eq!(
            codes(&normalize(&policy).unwrap_err()),
            [("applies_to_all", "TARGETS_WITH_ALL")]
        );

        let at = chrono::DateTime::from_timestamp(0, 0).unwrap();
        let row = |id: u128, kind, all: bool| PolicyRow {
            id: Uuid::from_u128(id),
            kind,
            name: format!("P{id}"),
            position: i32::try_from(id).unwrap(),
            applies_to_all: all,
            org_unit_ids: Vec::new(),
            employee_ids: Vec::new(),
            group_ids: Vec::new(),
            group_members: HashSet::new(),
            rules: json!({}),
            is_default: false,
            version: 1,
            created_at: at,
            updated_at: at,
        };
        let ids = |list: &[PolicyRow]| list.iter().map(|p| p.id.as_u128()).collect::<Vec<_>>();
        // The one rule of a save and of the preview, per kind.
        let location = TimePolicyKind::PunchLocation;
        for kind in [
            TimePolicyKind::Overtime,
            TimePolicyKind::Excuse,
            TimePolicyKind::PunchCorrection,
            location,
        ] {
            // A new policy that names people goes above a last policy for everybody.
            assert!(goes_above_last(kind, Some(true), false), "{kind:?}");
            let mut list = vec![row(1, kind, false), row(2, kind, true)];
            place(&mut list, row(0, kind, false));
            assert_eq!(ids(&list), [1, 0, 2], "{kind:?}");
            // A new policy for everybody goes to the bottom; a location policy above the last one, as before.
            let mut list = vec![row(1, kind, false), row(2, kind, true)];
            place(&mut list, row(0, kind, true));
            let expected = if kind == location {
                [1, 0, 2]
            } else {
                [1, 2, 0]
            };
            assert_eq!(ids(&list), expected, "{kind:?}");
            assert_eq!(goes_above_last(kind, Some(true), true), kind == location);
            // No policy for everybody, or one that is not the last: the bottom.
            for new_for_everybody in [false, true] {
                assert!(!goes_above_last(kind, Some(false), new_for_everybody));
                assert!(!goes_above_last(kind, None, new_for_everybody));
                let mut list = vec![row(1, kind, false), row(2, kind, false)];
                place(&mut list, row(0, kind, new_for_everybody));
                assert_eq!(ids(&list), [1, 2, 0], "{kind:?}");
                let mut list = vec![row(1, kind, true), row(2, kind, false)];
                place(&mut list, row(0, kind, new_for_everybody));
                assert_eq!(ids(&list), [1, 2, 0], "{kind:?}");
                // The first policy of a kind.
                let mut list = Vec::new();
                place(&mut list, row(0, kind, new_for_everybody));
                assert_eq!(ids(&list), [0], "{kind:?}");
            }
        }
        let mut list = vec![row(1, location, false), row(2, location, true)];
        place(&mut list, row(0, location, false));
        // A changed policy keeps its place.
        let mut changed = row(1, location, true);
        changed.position = 0;
        place(&mut list, changed);
        assert_eq!(ids(&list), [1, 0, 2]);
        assert!(list[0].applies_to_all);
        assert_eq!(list[0].position, 1);
        // More than the list shows: the count stays whole.
        let many: Vec<TimePolicyConflict> = (0..250_u128)
            .map(|n| TimePolicyConflict {
                employee_id: Uuid::from_u128(n),
                winner_policy_id: Uuid::from_u128(1),
                other_policy_ids: vec![Uuid::from_u128(2)],
            })
            .collect();
        let shown = reported(many);
        assert_eq!(
            (shown.count, shown.items.len(), shown.hidden),
            (250, 200, false)
        );
    }
}
