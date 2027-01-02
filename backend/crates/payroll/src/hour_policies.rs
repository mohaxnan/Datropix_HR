//! The hour rate policies of the company (T-0285, migration 0150): how many hours the day of a group of employees has when an
//! hour of overtime or of lateness is priced.
//!
//! - A policy has names, whole hours ([`MIN_HOURS`] to [`MAX_HOURS`], each number once) and employees. One of them at most is
//!   the default and holds for everybody who was not placed in another one.
//! - **Without a default the contract decides**, as before: weekly hours over work days. That is how every company starts, so no
//!   amount changes until it chooses.
//! - **One policy per employee.** Whoever is placed in a second one leaves the first, and the answer says which
//!   ([`HourPolicySaved::moved`]).
//! - What the hours do to the pay is in [`crate::calc::EmployeeMonth::policy_hours`].
//! - **Runs:** a change marks the calculated runs for a new calculation. A run that was sent, or was ever locked, keeps the hours
//!   it was calculated with ([`of_run`]), and so do its corrections and later differences
//!   ([`crate::attendance_month::AttendanceRates::policy_hours`]).
//!
//! Rights: read `payroll.run.read`, change `payroll.component.manage`, both for the whole company. Every change is audited.

use std::collections::{BTreeMap, HashMap, HashSet};

use access::Caller;
use audit::{Action, RequestMeta};
use db::TenantTx;
use kernel::{AppError, EmployeeRef, PageInfo, PageRequest};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::entry_names::match_key;
use crate::open_payments::{matches, needle};
use crate::pay_group_members::page_of;
use crate::pay_group_people::STALE_VERSION;
use crate::salary::may_change_allowances;
use crate::trip_policies::{audit_parts, checked_name, record_parts};
use crate::{COMPONENT_MANAGE, Payroll, RUN_READ, conflict, field_error, invalid, query_failed};

pub const HOUR_POLICY_CREATED: Action = Action::new("payroll.hour_policy.create");
pub const HOUR_POLICY_UPDATED: Action = Action::new("payroll.hour_policy.update");
pub const HOUR_POLICY_DELETED: Action = Action::new("payroll.hour_policy.delete");

/// 409 detail code (field `policy_id`): the default policy is not deleted; take the default off it first.
pub const DEFAULT_POLICY: &str = "DEFAULT_POLICY";

const ENTITY: &str = "payroll_hour_policy";
/// Fewest and most hours of a day (migration 0150 CHECK).
pub const MIN_HOURS: i32 = 3;
pub const MAX_HOURS: i32 = 12;
/// Most employees one request names.
const MAX_EMPLOYEES: usize = 10_000;

/// An hour rate policy (T-0285).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct HourPolicy {
    pub id: Uuid,
    pub name_ar: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
    /// Hours of a day, 3 to 12.
    pub hours: i32,
    /// It holds for everybody who was not placed in another policy. No policy is the default = their contract decides.
    pub is_default: bool,
    /// Who was placed in it; whoever has it only because it is the default is not counted.
    pub member_count: i64,
    /// Sent back as `expected_version`.
    pub version: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct HourPolicyList {
    /// By hours.
    pub items: Vec<HourPolicy>,
    /// The caller may add, change and delete them.
    pub may_change: bool,
}

/// The name of an hour policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct HourPolicyRef {
    pub id: Uuid,
    pub name_ar: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
    pub hours: i32,
}

/// Somebody who left another policy because he was placed in this one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct HourPolicyMove {
    pub employee: EmployeeRef,
    pub from: HourPolicyRef,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct HourPolicySaved {
    pub policy: HourPolicy,
    /// Who was in another policy before, by employee number.
    pub moved: Vec<HourPolicyMove>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct HourPolicyInput {
    /// 1 to 100 characters; once per company, in any spelling.
    pub name_ar: String,
    /// The same rule; null = none.
    #[serde(default)]
    pub name_en: Option<String>,
    /// 3 to 12, and of no other policy.
    pub hours: i32,
    /// true takes the default off the policy that has it.
    pub is_default: bool,
    /// Who is placed in it, at most 10,000; they leave the policy they were in.
    #[serde(default)]
    pub employee_ids: Vec<Uuid>,
    /// Everybody who is active now, in place of `employee_ids`. Who joins later is not placed: that is what the default is for.
    #[serde(default)]
    pub all_employees: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct HourPolicyUpdate {
    /// 1 to 100 characters; once per company, in any spelling.
    pub name_ar: String,
    /// The same rule; null = none.
    #[serde(default)]
    pub name_en: Option<String>,
    /// 3 to 12, and of no other policy.
    pub hours: i32,
    /// true takes the default off the policy that has it; false on the default: nobody has it any more unless he is placed in it,
    /// and the contract decides for the others.
    pub is_default: bool,
    /// Who is placed in it beside those who are, at most 10,000; they leave the policy they were in.
    #[serde(default)]
    pub add_employee_ids: Vec<Uuid>,
    /// Who is taken out, at most 10,000: the default policy holds for them, else their contract. Whoever is not in it is passed over.
    #[serde(default)]
    pub remove_employee_ids: Vec<Uuid>,
    /// Everybody who is active now, in place of `add_employee_ids` and `remove_employee_ids`.
    #[serde(default)]
    pub all_employees: bool,
    /// The `version` the caller read.
    pub expected_version: i32,
}

/// An employee and the policy he was placed in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct HourPolicyEmployee {
    pub employee: EmployeeRef,
    /// false: he left the company, and is listed because the policy has him.
    pub active: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub job_title_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub job_title_en: Option<String>,
    /// Null = he was not placed: the default policy holds for him, else his contract.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub policy: Option<HourPolicyRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct HourPolicyEmployeePage {
    /// How many match, on all pages.
    pub total: i64,
    /// By employee number.
    pub items: Vec<HourPolicyEmployee>,
    pub page: PageInfo,
}

// --- what a run is calculated with ---------------------------------------------------------------------------------------

/// Employee id → hours of a day of his policy; whoever is not in it has none, and his contract decides.
pub(crate) type PolicyHours = BTreeMap<Uuid, i64>;

/// The hours in force now for `employees`: of the policy they were placed in, else of the default one.
pub(crate) async fn in_force(
    tx: &mut TenantTx,
    employees: &[Uuid],
) -> Result<PolicyHours, AppError> {
    let rows: Vec<(Uuid, i32)> = sqlx::query_as(
        "SELECT e.id, p.hours FROM unnest($2::uuid[]) AS e(id) \
         LEFT JOIN payroll_hour_policy_employees m ON m.tenant_id = $1 AND m.employee_id = e.id \
         JOIN payroll_hour_policies p ON p.tenant_id = $1 \
              AND (p.id = m.policy_id OR (m.policy_id IS NULL AND p.is_default))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the hour policies of employees"))?;
    Ok(rows
        .into_iter()
        .map(|(employee, hours)| (employee, i64::from(hours)))
        .collect())
}

/// The hours of a run. `kept`: those it was last calculated with.
pub(crate) async fn of_run(
    tx: &mut TenantTx,
    run_id: Uuid,
    employees: &[Uuid],
    kept: bool,
) -> Result<PolicyHours, AppError> {
    if !kept {
        return in_force(tx, employees).await;
    }
    let stored: Option<Value> = sqlx::query_scalar(
        "SELECT hour_policies FROM payroll_runs WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read the hour policies of a run"))?;
    let stored = stored.map(serde_json::from_value).transpose();
    Ok(stored
        .map_err(|_| AppError::internal())?
        .unwrap_or_default())
}

/// As the run keeps them; None = nobody has a policy.
pub(crate) fn to_keep(hours: &PolicyHours) -> Result<Option<Value>, AppError> {
    Some(hours)
        .filter(|hours| !hours.is_empty())
        .map(serde_json::to_value)
        .transpose()
        .map_err(|_| AppError::internal())
}

/// The calculated runs are calculated again; a run that was ever locked keeps its hours.
async fn mark_runs(tx: &mut TenantTx) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE payroll_runs SET needs_recalculation = true \
         WHERE tenant_id = $1 AND status = 'CALCULATED' AND NOT needs_recalculation AND reopen_count = 0",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .execute(&mut **tx)
    .await
    .map_err(query_failed("mark runs for recalculation"))?;
    Ok(())
}

// --- reading -------------------------------------------------------------------------------------------------------------

async fn begin_read(module: &Payroll, caller: &Caller<'_>) -> Result<TenantTx, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_READ).await?;
    Ok(tx)
}

/// All policies of the company, or the one asked for.
async fn read(tx: &mut TenantTx, only: Option<Uuid>) -> Result<Vec<HourPolicy>, AppError> {
    type Row = (Uuid, String, Option<String>, i32, bool, i64, i32);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT p.id, p.name_ar, p.name_en, p.hours, p.is_default, \
         (SELECT count(*) FROM payroll_hour_policy_employees m WHERE m.tenant_id = p.tenant_id AND m.policy_id = p.id), \
         p.version FROM payroll_hour_policies p \
         WHERE p.tenant_id = $1 AND ($2::uuid IS NULL OR p.id = $2) ORDER BY p.hours",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(only)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the hour policies"))?;
    Ok(rows
        .into_iter()
        .map(
            |(id, name_ar, name_en, hours, is_default, member_count, version)| HourPolicy {
                id,
                name_ar,
                name_en,
                hours,
                is_default,
                member_count,
                version,
            },
        )
        .collect())
}

async fn one(tx: &mut TenantTx, id: Uuid) -> Result<HourPolicy, AppError> {
    let policy = read(tx, Some(id)).await?.pop();
    policy.ok_or_else(AppError::not_found)
}

/// Who was placed in which policy.
async fn placed(tx: &mut TenantTx) -> Result<HashMap<Uuid, HourPolicyRef>, AppError> {
    type Row = (Uuid, Uuid, String, Option<String>, i32);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT m.employee_id, p.id, p.name_ar, p.name_en, p.hours FROM payroll_hour_policy_employees m \
         JOIN payroll_hour_policies p ON p.tenant_id = m.tenant_id AND p.id = m.policy_id WHERE m.tenant_id = $1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read who has an hour policy"))?;
    Ok(rows
        .into_iter()
        .map(|(employee, id, name_ar, name_en, hours)| {
            let policy = HourPolicyRef {
                id,
                name_ar,
                name_en,
                hours,
            };
            (employee, policy)
        })
        .collect())
}

/// Needs `payroll.run.read`.
pub async fn list(module: &Payroll, caller: &Caller<'_>) -> Result<HourPolicyList, AppError> {
    let mut tx = begin_read(module, caller).await?;
    let may_change = may_change_allowances(&mut tx, caller).await?;
    let items = read(&mut tx, None).await?;
    tx.commit().await?;
    Ok(HourPolicyList { items, may_change })
}

/// The active employees with the policy of each; or, with `policy_id`, whoever was placed in it, also those who left. Needs
/// `payroll.run.read`. 404 unknown `policy_id`; 400 `q` TOO_LONG, `cursor` INVALID_VALUE (the list changed: begin again).
pub async fn employees(
    module: &Payroll,
    caller: &Caller<'_>,
    policy_id: Option<Uuid>,
    q: Option<&str>,
    page: &PageRequest,
) -> Result<HourPolicyEmployeePage, AppError> {
    let wanted = needle(q)?;
    let mut tx = begin_read(module, caller).await?;
    if let Some(id) = policy_id {
        one(&mut tx, id).await?;
    }
    let mut placed = placed(&mut tx).await?;
    let mut own: Vec<Uuid> = Vec::new();
    if let Some(id) = policy_id {
        placed.retain(|_, policy| policy.id == id);
        own.extend(placed.keys());
    }
    let mut people = people::placements::placements(&mut tx, &own).await?;
    tx.commit().await?;
    people.retain(|person| {
        let name = &person.employee;
        let texts = [
            name.employee_code.as_str(),
            &name.full_name_ar,
            &name.full_name_en,
        ];
        (policy_id.is_none() || placed.contains_key(&name.id)) && matches(wanted.as_deref(), texts)
    });
    let total = i64::try_from(people.len()).unwrap_or(i64::MAX);
    let (people, page) = page_of(people, page, |person| person.employee.id)?;
    let items = people
        .into_iter()
        .map(|person| {
            let title = person.position.map(|one| (one.name_ar, one.name_en));
            let (job_title_ar, job_title_en) = title.unzip();
            HourPolicyEmployee {
                policy: placed.remove(&person.employee.id),
                employee: person.employee,
                active: person.active,
                job_title_ar,
                job_title_en,
            }
        })
        .collect();
    Ok(HourPolicyEmployeePage { total, items, page })
}

// --- changing ------------------------------------------------------------------------------------------------------------

/// A policy as it is to be stored, checked for everything that needs no other row.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Wanted {
    name_ar: String,
    name_en: Option<String>,
    hours: i32,
    is_default: bool,
}

impl Wanted {
    fn of(policy: &HourPolicy) -> Self {
        Wanted {
            name_ar: policy.name_ar.clone(),
            name_en: policy.name_en.clone(),
            hours: policy.hours,
            is_default: policy.is_default,
        }
    }

    /// 400 with every problem at once. An English name of spaces only is none.
    fn checked(
        name_ar: &str,
        name_en: Option<&str>,
        hours: i32,
        is_default: bool,
    ) -> Result<Self, AppError> {
        let (name_ar, wrong_ar) = checked_name(name_ar);
        let english = name_en
            .filter(|name| !name.trim().is_empty())
            .map(checked_name);
        let (name_en, wrong_en) = english.unzip();
        let wrong_hours = (!(MIN_HOURS..=MAX_HOURS).contains(&hours)).then_some("OUT_OF_RANGE");
        let problems: Vec<_> = [
            ("name_ar", wrong_ar),
            ("name_en", wrong_en.flatten()),
            ("hours", wrong_hours),
        ]
        .into_iter()
        .filter_map(|(field, code)| Some(field_error(field, code?)))
        .collect();
        if !problems.is_empty() {
            return Err(AppError::validation(problems));
        }
        Ok(Wanted {
            name_ar,
            name_en,
            hours,
            is_default,
        })
    }

    fn as_json(&self) -> Value {
        json!({
            "name_ar": self.name_ar, "name_en": self.name_en, "hours": self.hours, "is_default": self.is_default,
        })
    }
}

/// One change of the hour policies of a company at a time: one default, and nobody in two policies.
async fn begin_change(module: &Payroll, caller: &Caller<'_>) -> Result<TenantTx, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, COMPONENT_MANAGE).await?;
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('payroll.hour_policies:' || $1::text, 0))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .map_err(query_failed("lock the hour policies"))?;
    Ok(tx)
}

/// The policy as it stands. 404 unknown; 409 when it is not the version the caller read.
async fn hold(tx: &mut TenantTx, id: Uuid, expected_version: i32) -> Result<HourPolicy, AppError> {
    let policy = one(tx, id).await?;
    if policy.version != expected_version {
        return Err(conflict(
            "Somebody changed this hour policy since you read it. Read it again.",
            "expected_version",
            STALE_VERSION,
        ));
    }
    Ok(policy)
}

/// 409 when another policy has one of the names or the hours.
async fn free(tx: &mut TenantTx, wanted: &Wanted, own: Option<Uuid>) -> Result<(), AppError> {
    let (ar, en, hours): (bool, bool, bool) = sqlx::query_as(
        "SELECT COALESCE(bool_or(name_ar_key = $3), false), COALESCE(bool_or(name_en_key = $4), false), \
         COALESCE(bool_or(hours = $5), false) \
         FROM payroll_hour_policies WHERE tenant_id = $1 AND id IS DISTINCT FROM $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(own)
    .bind(match_key(&wanted.name_ar))
    .bind(wanted.name_en.as_deref().map(match_key))
    .bind(wanted.hours)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("look for the names of hour policies"))?;
    for (taken, field) in [(ar, "name_ar"), (en, "name_en")] {
        if taken {
            return Err(conflict(
                "Another hour policy has this name.",
                field,
                "NAME_TAKEN",
            ));
        }
    }
    if hours {
        return Err(conflict(
            "Another hour policy has these hours. Place the employees in that one.",
            "hours",
            "HOURS_TAKEN",
        ));
    }
    Ok(())
}

/// Takes the default off the policy that has it, unless that is `but`.
async fn clear_default(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    but: Option<Uuid>,
) -> Result<(), AppError> {
    let old: Option<Uuid> = sqlx::query_scalar(
        "UPDATE payroll_hour_policies SET is_default = false, version = version + 1 \
         WHERE tenant_id = $1 AND is_default AND id IS DISTINCT FROM $2 RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(but)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("take the default off an hour policy"))?;
    let Some(old) = old else { return Ok(()) };
    let change = (
        Some(json!({"is_default": true})),
        Some(json!({"is_default": false})),
    );
    let what = (HOUR_POLICY_UPDATED, ENTITY, old);
    record_parts(tx, caller, meta, what, vec![change]).await
}

/// The employees `field` names, each once and active now. 400 TOO_MANY; `field[n]` DUPLICATE, NOT_FOUND.
async fn known(tx: &mut TenantTx, field: &str, asked: &[Uuid]) -> Result<(), AppError> {
    each_once(field, asked)?;
    let active: HashSet<Uuid> = people::directory::employee_facts_of(tx, asked)
        .await?
        .into_iter()
        .filter(|facts| facts.active)
        .map(|facts| facts.id)
        .collect();
    let unknown: Vec<_> = (0..)
        .zip(asked)
        .filter(|(_, id)| !active.contains(id))
        .map(|(n, _): (usize, _)| field_error(format!("{field}[{n}]"), "NOT_FOUND"))
        .collect();
    if unknown.is_empty() {
        Ok(())
    } else {
        Err(AppError::validation(unknown))
    }
}

fn each_once(field: &str, asked: &[Uuid]) -> Result<(), AppError> {
    if asked.len() > MAX_EMPLOYEES {
        return Err(invalid(field, "TOO_MANY"));
    }
    let mut seen = HashSet::new();
    let twice: Vec<_> = (0..)
        .zip(asked)
        .filter(|(_, id)| !seen.insert(**id))
        .map(|(n, _): (usize, _)| field_error(format!("{field}[{n}]"), "DUPLICATE"))
        .collect();
    if twice.is_empty() {
        Ok(())
    } else {
        Err(AppError::validation(twice))
    }
}

async fn everybody(tx: &mut TenantTx) -> Result<Vec<Uuid>, AppError> {
    Ok(people::placements::placements(tx, &[])
        .await?
        .into_iter()
        .map(|person| person.employee.id)
        .collect())
}

/// Places `people` in the policy, out of whichever they are in; who came, and who of them came from another one.
async fn place(
    tx: &mut TenantTx,
    id: Uuid,
    people: &[Uuid],
) -> Result<(Vec<Uuid>, Vec<HourPolicyMove>), AppError> {
    let mut before = placed(tx).await?;
    let new: Vec<Uuid> = people
        .iter()
        .copied()
        .filter(|one| before.get(one).is_none_or(|policy| policy.id != id))
        .collect();
    if new.is_empty() {
        return Ok((new, Vec::new()));
    }
    sqlx::query(
        "DELETE FROM payroll_hour_policy_employees WHERE tenant_id = $1 AND employee_id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&new)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("take employees out of an hour policy"))?;
    sqlx::query(
        "INSERT INTO payroll_hour_policy_employees (tenant_id, policy_id, employee_id) \
         SELECT $1, $2, n.id FROM unnest($3::uuid[]) AS n(id)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(&new)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("place employees in an hour policy"))?;
    let came: Vec<Uuid> = new
        .iter()
        .copied()
        .filter(|one| before.contains_key(one))
        .collect();
    let moved = people::insights::employee_refs(tx, &came)
        .await?
        .into_iter()
        .filter_map(|employee| {
            let from = before.remove(&employee.id)?;
            Some(HourPolicyMove { employee, from })
        })
        .collect();
    Ok((new, moved))
}

/// Takes `people` out of the policy; who was in it. None = everybody.
async fn take_out(
    tx: &mut TenantTx,
    id: Uuid,
    people: Option<&[Uuid]>,
) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "DELETE FROM payroll_hour_policy_employees \
         WHERE tenant_id = $1 AND policy_id = $2 AND ($3::uuid[] IS NULL OR employee_id = ANY($3)) RETURNING employee_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(people)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("take employees out of an hour policy"))
}

/// Needs `payroll.component.manage`. 400 `name_ar`, `name_en` REQUIRED, TOO_LONG, INVALID_VALUE; `hours` OUT_OF_RANGE;
/// `employee_ids` TOO_MANY; `employee_ids[n]` DUPLICATE, NOT_FOUND (no active employee of the company); `all_employees`
/// INVALID_VALUE (with `employee_ids`). 409 `name_ar`, `name_en` NAME_TAKEN; `hours` HOURS_TAKEN. Audited.
pub async fn create(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &HourPolicyInput,
) -> Result<HourPolicySaved, AppError> {
    let mut tx = begin_change(module, caller).await?;
    let (en, default) = (input.name_en.as_deref(), input.is_default);
    let wanted = Wanted::checked(&input.name_ar, en, input.hours, default)?;
    let all = input.all_employees;
    if all && !input.employee_ids.is_empty() {
        return Err(invalid("all_employees", "INVALID_VALUE"));
    }
    known(&mut tx, "employee_ids", &input.employee_ids).await?;
    free(&mut tx, &wanted, None).await?;
    if wanted.is_default {
        clear_default(&mut tx, caller, meta, None).await?;
    }
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_hour_policies (tenant_id, name_ar, name_en, name_ar_key, name_en_key, hours, is_default) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&wanted.name_ar)
    .bind(&wanted.name_en)
    .bind(match_key(&wanted.name_ar))
    .bind(wanted.name_en.as_deref().map(match_key))
    .bind(wanted.hours)
    .bind(wanted.is_default)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("insert an hour policy"))?;
    let asked = if all {
        everybody(&mut tx).await?
    } else {
        input.employee_ids.clone()
    };
    let (placed, moved) = place(&mut tx, id, &asked).await?;
    if wanted.is_default || !placed.is_empty() {
        mark_runs(&mut tx).await?;
    }
    let after = ("employee_ids", wanted.as_json(), placed.as_slice());
    let parts = audit_parts(None, Some(after));
    let what = (HOUR_POLICY_CREATED, ENTITY, id);
    record_parts(&mut tx, caller, meta, what, parts).await?;
    let policy = one(&mut tx, id).await?;
    tx.commit().await?;
    Ok(HourPolicySaved { policy, moved })
}

/// Needs `payroll.component.manage`. 404 unknown policy; 409 `expected_version` STALE_VERSION; `add_employee_ids` and
/// `remove_employee_ids` TOO_MANY, `[n]` DUPLICATE, and `add_employee_ids[n]` NOT_FOUND; else as [`create`]. Audited with who came
/// and went; the same again changes nothing.
pub async fn replace(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &HourPolicyUpdate,
) -> Result<HourPolicySaved, AppError> {
    let mut tx = begin_change(module, caller).await?;
    let (en, default) = (input.name_en.as_deref(), input.is_default);
    let wanted = Wanted::checked(&input.name_ar, en, input.hours, default)?;
    let all = input.all_employees;
    let (add, remove) = (&input.add_employee_ids, &input.remove_employee_ids);
    if all && !(add.is_empty() && remove.is_empty()) {
        return Err(invalid("all_employees", "INVALID_VALUE"));
    }
    each_once("remove_employee_ids", remove)?;
    let gone: HashSet<&Uuid> = remove.iter().collect();
    if add.iter().any(|one| gone.contains(one)) {
        return Err(invalid("remove_employee_ids", "INVALID_VALUE"));
    }
    let policy = hold(&mut tx, id, input.expected_version).await?;
    known(&mut tx, "add_employee_ids", add).await?;
    free(&mut tx, &wanted, Some(id)).await?;
    let before = Wanted::of(&policy);
    if wanted.is_default && !before.is_default {
        clear_default(&mut tx, caller, meta, Some(id)).await?;
    }
    let removed = take_out(&mut tx, id, Some(remove)).await?;
    let asked = if all {
        everybody(&mut tx).await?
    } else {
        add.clone()
    };
    let (added, moved) = place(&mut tx, id, &asked).await?;
    let same_people = removed.is_empty() && added.is_empty();
    if wanted == before && same_people {
        tx.commit().await?;
        return Ok(HourPolicySaved { policy, moved });
    }
    sqlx::query(
        "UPDATE payroll_hour_policies SET name_ar = $3, name_en = $4, name_ar_key = $5, name_en_key = $6, hours = $7, \
         is_default = $8, version = version + 1 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(&wanted.name_ar)
    .bind(&wanted.name_en)
    .bind(match_key(&wanted.name_ar))
    .bind(wanted.name_en.as_deref().map(match_key))
    .bind(wanted.hours)
    .bind(wanted.is_default)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("save an hour policy"))?;
    // A new name prices nothing anew.
    if !same_people || (wanted.hours, wanted.is_default) != (before.hours, before.is_default) {
        mark_runs(&mut tx).await?;
    }
    let parts = audit_parts(
        Some(("employees_removed", before.as_json(), &removed)),
        Some(("employees_added", wanted.as_json(), &added)),
    );
    let what = (HOUR_POLICY_UPDATED, ENTITY, id);
    record_parts(&mut tx, caller, meta, what, parts).await?;
    let policy = one(&mut tx, id).await?;
    tx.commit().await?;
    Ok(HourPolicySaved { policy, moved })
}

/// Needs `payroll.component.manage`. 404 unknown policy; 409 `expected_version` STALE_VERSION, `policy_id` [`DEFAULT_POLICY`]. The
/// default policy holds for its employees from then on, else their contract. Audited with everything it had.
pub async fn delete(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    expected_version: i32,
) -> Result<(), AppError> {
    let mut tx = begin_change(module, caller).await?;
    let policy = hold(&mut tx, id, expected_version).await?;
    if policy.is_default {
        return Err(conflict(
            "This is the default policy. Make another one the default, or none, before you delete it.",
            "policy_id",
            DEFAULT_POLICY,
        ));
    }
    let gone = take_out(&mut tx, id, None).await?;
    sqlx::query("DELETE FROM payroll_hour_policies WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("delete an hour policy"))?;
    if !gone.is_empty() {
        mark_runs(&mut tx).await?;
    }
    let before = (
        "employee_ids",
        Wanted::of(&policy).as_json(),
        gone.as_slice(),
    );
    let parts = audit_parts(Some(before), None);
    let what = (HOUR_POLICY_DELETED, ENTITY, id);
    record_parts(&mut tx, caller, meta, what, parts).await?;
    tx.commit().await?;
    Ok(())
}
