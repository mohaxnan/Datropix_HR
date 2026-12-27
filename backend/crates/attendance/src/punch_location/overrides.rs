//! The location policy of one employee (T-0242): a per-employee override beats the order of the policies; without one
//! the first policy by position that covers him wins; covered by none, the company's default location policy
//! (`is_default`, exactly one); a company without location policies reads the built-in BLOCKED one. HR sets and removes an override with `time.shift.manage` (company-wide), audited with ids only; the effective
//! policy is read with `time.attendance.read` covering the employee (his own included); out of reach = 404.

use std::collections::HashMap;

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, ErrorCode};
use people::directory::EmployeeFacts;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use super::{
    PunchChannel, PunchLocationMode, PunchLocationRules, PunchSide, places_for, shift_place,
};
use crate::policies::manage::lock_kind;
use crate::policies::{PolicyRow, TimePolicyKind, load_kind, winner};
use crate::{
    ATTENDANCE_READ, Attendance, SHIFT_MANAGE, employee_target, field_error, query_failed,
};

pub const OVERRIDE_SET: Action = Action::new("time.punch_policy_override.set");
pub const OVERRIDE_CLEAR: Action = Action::new("time.punch_policy_override.clear");
const ENTITY_TYPE: &str = "time_punch_policy_override";

// --- shapes ---------------------------------------------------------------------------------------

/// Name the location policy of one employee.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PunchPolicyOverrideInput {
    /// A PUNCH_LOCATION policy of this company.
    pub policy_id: Uuid,
    /// The `override_version` you read; null when he has no own policy yet.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub expected_version: Option<i32>,
}

/// Where the effective policy comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PunchPolicySource {
    /// HR named it for him.
    Override,
    /// The first policy in the order that covers him.
    Order,
    /// No policy covers him: the company's default location policy.
    Default,
    /// The company has no location policy covering him: nobody punches himself.
    BuiltIn,
}

/// A policy by id and name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PunchPolicyRef {
    pub id: Uuid,
    pub name: String,
}

/// A fenced place the employee may punch at, with the direction it serves. Company data (no personal position).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AllowedPunchLocation {
    pub id: Uuid,
    pub name_ar: String,
    pub name_en: String,
    pub side: PunchSide,
    /// Fence centre, WGS84 degrees as text with 6 decimals.
    pub latitude: String,
    pub longitude: String,
    pub radius_m: i32,
}

/// The location policy that applies to one employee now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EffectivePunchPolicy {
    pub employee_id: Uuid,
    /// Null with BUILT_IN.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub policy: Option<PunchPolicyRef>,
    pub source: PunchPolicySource,
    pub mode: PunchLocationMode,
    pub channels: Vec<PunchChannel>,
    /// LOCATION_GROUP only.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub location_group_id: Option<Uuid>,
    /// The fenced places he may punch at (ANYWHERE: every fence, used to flag punches outside them). SCHEDULE: the place
    /// of today's published shift assignment, else the work location on his record. Empty for BLOCKED.
    pub locations: Vec<AllowedPunchLocation>,
    /// True for SCHEDULE without any place for him.
    pub no_place_today: bool,
    /// The version of his own policy (send it to change or remove it); null when he has none.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub override_version: Option<i32>,
}

// --- resolution -----------------------------------------------------------------------------------

/// The resolved policy of one employee.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Resolved {
    pub policy: Option<PunchPolicyRef>,
    pub source: PunchPolicySource,
    pub rules: PunchLocationRules,
    pub override_version: Option<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::FromRow)]
struct OverrideRow {
    employee_id: Uuid,
    policy_id: Uuid,
    version: i32,
}

async fn overrides(
    tx: &mut TenantTx,
    employee: Option<Uuid>,
) -> Result<Vec<OverrideRow>, AppError> {
    sqlx::query_as(
        "SELECT employee_id, policy_id, version FROM time_punch_policy_overrides \
         WHERE tenant_id = $1 AND ($2::uuid IS NULL OR employee_id = $2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read punch policy overrides"))
}

/// The policy each overridden employee has as his own.
pub(crate) async fn override_map(tx: &mut TenantTx) -> Result<HashMap<Uuid, Uuid>, AppError> {
    Ok(overrides(tx, None)
        .await?
        .into_iter()
        .map(|row| (row.employee_id, row.policy_id))
        .collect())
}

fn decoded(policy: &PolicyRow) -> Result<PunchLocationRules, AppError> {
    serde_json::from_value(policy.rules.clone()).map_err(|_| {
        tracing::error!(policy = %policy.id, "stored punch location rules do not decode");
        AppError::internal()
    })
}

/// The pure order: the override's policy when it is one of `policies`, else the first that covers him, else the
/// default policy, else built in (BLOCKED).
pub(crate) fn pick(
    policies: &[PolicyRow],
    own: Option<(Uuid, i32)>,
    employee: Uuid,
    units: &[Uuid],
) -> Result<Resolved, AppError> {
    let override_version = own.map(|(_, version)| version);
    let named = own.and_then(|(policy, _)| policies.iter().find(|p| p.id == policy));
    let (chosen, source) = match named {
        Some(policy) => (Some(policy), PunchPolicySource::Override),
        None => match winner(policies, employee, units) {
            Some(policy) => (Some(policy), PunchPolicySource::Order),
            None => match policies.iter().find(|policy| policy.is_default) {
                Some(policy) => (Some(policy), PunchPolicySource::Default),
                None => (None, PunchPolicySource::BuiltIn),
            },
        },
    };
    Ok(match chosen {
        Some(policy) => Resolved {
            policy: Some(PunchPolicyRef {
                id: policy.id,
                name: policy.name.clone(),
            }),
            source,
            rules: decoded(policy)?,
            override_version,
        },
        None => Resolved {
            policy: None,
            source,
            rules: PunchLocationRules::builtin(),
            override_version,
        },
    })
}

/// The location policy of one employee now (`today`: the date a group a policy names is judged at).
pub(crate) async fn resolve_for(
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    today: NaiveDate,
) -> Result<Resolved, AppError> {
    let chains = crate::book::unit_chains(tx, std::slice::from_ref(employee)).await?;
    let chain = chains.get(&employee.id).map_or(&[][..], Vec::as_slice);
    let policies = load_kind(tx, TimePolicyKind::PunchLocation, today).await?;
    let own = overrides(tx, Some(employee.id))
        .await?
        .first()
        .map(|row| (row.policy_id, row.version));
    pick(&policies, own, employee.id, chain)
}

async fn effective_in(
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    today: NaiveDate,
) -> Result<EffectivePunchPolicy, AppError> {
    let resolved = resolve_for(tx, employee, today).await?;
    let place = shift_place(tx, employee, today).await?;
    let places = places_for(tx, &resolved.rules, employee.id, place).await?;
    let locations = places
        .allowed
        .into_iter()
        .map(|(fence, side)| AllowedPunchLocation {
            id: fence.id,
            name_ar: fence.name_ar,
            name_en: fence.name_en,
            side,
            latitude: fence.centre.latitude_text(),
            longitude: fence.centre.longitude_text(),
            radius_m: fence.radius_m,
        })
        .collect();
    Ok(EffectivePunchPolicy {
        employee_id: employee.id,
        policy: resolved.policy,
        source: resolved.source,
        mode: resolved.rules.mode,
        channels: resolved.rules.channels,
        location_group_id: resolved.rules.location_group_id,
        locations,
        no_place_today: places.no_place_today,
        override_version: resolved.override_version,
    })
}

// --- services -------------------------------------------------------------------------------------

/// Needs `time.attendance.read` covering the employee (his own included): 403 without the right anywhere, 404 for an
/// unknown employee and for one out of the caller's reach.
pub async fn effective(
    module: &Attendance,
    caller: &Caller<'_>,
    employee_id: Uuid,
) -> Result<EffectivePunchPolicy, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    // 403 when he holds the right nowhere; out of his reach the employee does not exist for him: 404, like an
    // unknown one (security review of the card).
    let grants = caller.grants(&mut tx, ATTENDANCE_READ).await?;
    let (employee, target) = employee_target(&mut tx, employee_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    if !grants.covers(&caller.principal, &target) {
        return Err(AppError::not_found());
    }
    let effective = effective_in(&mut tx, &employee, module.today()).await?;
    tx.commit().await?;
    Ok(effective)
}

fn conflict(field: &str, code: &str, message: &str) -> AppError {
    AppError {
        code: ErrorCode::Conflict,
        message: message.to_owned(),
        details: vec![field_error(field, code)],
    }
}

fn stale() -> AppError {
    conflict(
        "expected_version",
        "STALE_VERSION",
        "This employee's location policy was changed since you read it. Read it again.",
    )
}

/// The employee of this company (404), with the kind locked and his current override.
async fn begin_change(
    module: &Attendance,
    caller: &Caller<'_>,
    employee_id: Uuid,
) -> Result<(TenantTx, EmployeeFacts, Option<OverrideRow>), AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SHIFT_MANAGE).await?;
    let employee = people::directory::employee_facts(&mut tx, employee_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    lock_kind(&mut tx, TimePolicyKind::PunchLocation).await?;
    let current = overrides(&mut tx, Some(employee_id))
        .await?
        .first()
        .copied();
    Ok((tx, employee, current))
}

async fn record(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    (action, employee_id): (Action, Uuid),
    (before, after): (Option<&OverrideRow>, Option<&OverrideRow>),
) -> Result<(), AppError> {
    let shown = |row: &OverrideRow| json!({ "policy_id": row.policy_id, "version": row.version });
    let event = AuditEvent {
        action,
        entity_type: ENTITY_TYPE,
        entity_id: Some(employee_id),
        before: before.map(shown),
        after: after.map(shown),
    };
    audit::record(tx, &Actor::from_principal(&caller.principal), meta, event).await?;
    Ok(())
}

/// Needs `time.shift.manage` (company-wide). Names the location policy of one employee; it wins over the order. 404
/// unknown employee; 400 `policy_id` UNKNOWN_ID (not a PUNCH_LOCATION policy of this company); 409 `expected_version`
/// STALE_VERSION (also null while he has one, or a number while he has none). The same policy again changes nothing.
/// Audited (ids only). Answers his effective policy.
pub async fn set(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &PunchPolicyOverrideInput,
) -> Result<EffectivePunchPolicy, AppError> {
    let (mut tx, employee, current) = begin_change(module, caller, employee_id).await?;
    if current.map(|row| row.version) != input.expected_version {
        return Err(stale());
    }
    let policies = load_kind(&mut tx, TimePolicyKind::PunchLocation, module.today()).await?;
    if !policies.iter().any(|policy| policy.id == input.policy_id) {
        return Err(crate::invalid("policy_id", "UNKNOWN_ID"));
    }
    if current.map(|row| row.policy_id) != Some(input.policy_id) {
        sqlx::query(
            "INSERT INTO time_punch_policy_overrides (tenant_id, employee_id, policy_id, set_by_membership_id) \
             VALUES ($1, $2, $3, $4) \
             ON CONFLICT (tenant_id, employee_id) DO UPDATE SET policy_id = EXCLUDED.policy_id, \
               set_by_membership_id = EXCLUDED.set_by_membership_id, \
               version = time_punch_policy_overrides.version + 1",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(employee_id)
        .bind(input.policy_id)
        .bind(caller.principal.membership_id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("store punch policy override"))?;
        let after = overrides(&mut tx, Some(employee_id))
            .await?
            .first()
            .copied();
        let change = (current.as_ref(), after.as_ref());
        record(&mut tx, caller, meta, (OVERRIDE_SET, employee_id), change).await?;
    }
    let effective = effective_in(&mut tx, &employee, module.today()).await?;
    tx.commit().await?;
    Ok(effective)
}

/// Needs `time.shift.manage` (company-wide). Removes his own policy: the order decides again. 404 unknown employee or
/// no own policy; 409 `expected_version` STALE_VERSION. Audited. Answers his effective policy.
pub async fn clear(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    expected_version: i32,
) -> Result<EffectivePunchPolicy, AppError> {
    let (mut tx, employee, current) = begin_change(module, caller, employee_id).await?;
    let Some(current) = current else {
        return Err(AppError::not_found());
    };
    if current.version != expected_version {
        return Err(stale());
    }
    sqlx::query(
        "DELETE FROM time_punch_policy_overrides WHERE tenant_id = $1 AND employee_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("delete punch policy override"))?;
    let change = (Some(&current), None);
    record(&mut tx, caller, meta, (OVERRIDE_CLEAR, employee_id), change).await?;
    let effective = effective_in(&mut tx, &employee, module.today()).await?;
    tx.commit().await?;
    Ok(effective)
}

/// Employees who have `policy` as their own (a policy delete refuses while there are any).
pub(crate) async fn holders(tx: &mut TenantTx, policy: Uuid) -> Result<i64, AppError> {
    sqlx::query_scalar(
        "SELECT count(*) FROM time_punch_policy_overrides WHERE tenant_id = $1 AND policy_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(policy)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("count punch policy overrides"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::punch_location::PunchLocationMode;

    fn row(position: i32, all: bool, employees: &[Uuid], mode: PunchLocationMode) -> PolicyRow {
        let at = chrono::DateTime::from_timestamp(0, 0).unwrap();
        let rules = PunchLocationRules {
            mode,
            channels: vec![PunchChannel::Web],
            location_group_id: None,
            keep_outside_position: true,
        };
        PolicyRow {
            id: Uuid::from_u128(u128::try_from(position).unwrap()),
            kind: TimePolicyKind::PunchLocation,
            name: format!("P{position}"),
            position,
            applies_to_all: all,
            org_unit_ids: Vec::new(),
            employee_ids: employees.to_vec(),
            group_ids: Vec::new(),
            group_members: std::collections::HashSet::new(),
            rules: serde_json::to_value(rules).unwrap(),
            is_default: false,
            version: 1,
            created_at: at,
            updated_at: at,
        }
    }

    #[test]
    fn an_override_beats_the_order_and_removing_it_restores_the_order() {
        let me = Uuid::from_u128(100);
        let mine = row(1, false, &[me], PunchLocationMode::Schedule);
        let everybody = row(2, true, &[], PunchLocationMode::Anywhere);
        let policies = [mine, everybody.clone()];

        let by_order = pick(&policies, None, me, &[]).unwrap();
        assert_eq!(by_order.source, PunchPolicySource::Order);
        assert_eq!(by_order.rules.mode, PunchLocationMode::Schedule);
        assert_eq!(by_order.override_version, None);

        let overridden = pick(&policies, Some((everybody.id, 3)), me, &[]).unwrap();
        assert_eq!(overridden.source, PunchPolicySource::Override);
        assert_eq!(overridden.rules.mode, PunchLocationMode::Anywhere);
        assert_eq!(overridden.policy.unwrap().id, everybody.id);
        assert_eq!(overridden.override_version, Some(3));
    }

    #[test]
    fn without_a_covering_policy_nobody_punches_himself() {
        let me = Uuid::from_u128(100);
        let none = pick(&[], None, me, &[]).unwrap();
        assert_eq!(none.source, PunchPolicySource::BuiltIn);
        assert_eq!(none.rules, PunchLocationRules::builtin());
        assert_eq!(none.rules.mode, PunchLocationMode::Blocked);
        let other = row(1, false, &[Uuid::from_u128(9)], PunchLocationMode::Anywhere);
        let uncovered = pick(std::slice::from_ref(&other), None, me, &[]).unwrap();
        assert_eq!(uncovered.source, PunchPolicySource::BuiltIn);
        assert!(uncovered.policy.is_none());
        // The company's default policy takes whoever no policy covers; his own policy still beats it.
        let mut fallback = row(2, false, &[Uuid::from_u128(8)], PunchLocationMode::Schedule);
        fallback.is_default = true;
        let policies = [other.clone(), fallback.clone()];
        let by_default = pick(&policies, None, me, &[]).unwrap();
        assert_eq!(
            (by_default.source, by_default.rules.mode),
            (PunchPolicySource::Default, PunchLocationMode::Schedule)
        );
        let own = pick(&policies, Some((other.id, 1)), me, &[]).unwrap();
        assert_eq!(
            (own.source, own.rules.mode),
            (PunchPolicySource::Override, PunchLocationMode::Anywhere)
        );
    }
}
