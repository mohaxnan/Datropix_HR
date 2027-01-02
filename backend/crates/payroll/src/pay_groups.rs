//! Pay groups (card T-0250 S1, migration 0110): a legal entity pays its people in one or more groups, each with its
//! own monthly run (the run key is legal entity + pay group + month).
//!
//! - Every legal entity has exactly one default group, made on first use; it is always on. An employee without a
//!   membership row of the run's legal entity is in the default group, so a company that never opens the setting has
//!   one run per month as before.
//! - Membership is dated ([`place`]): from a month on, the employee is paid by a group, until his next row. A row is
//!   written only for a month that no run of the old or the new group has opened yet, so the group of a month never
//!   changes once a run of it exists: an employee moved during a month is paid once, by the group that held him when
//!   the month was opened, and the new group pays him from the next month. Nobody joins a group from a month before
//!   its latest live run either (q919-4): a group never adds a run before its latest one, so it could not pay him.
//! - The month order of T-0244 S5 (PREVIOUS_UNCLOSED, EARLIER_THAN_LATEST, skip) and the trial run of S9 hold per
//!   group ([`crate::month_order`], [`crate::trial`]); the database checks the same (0110 triggers).
//! - A run in which every member is left out ([`crate::exclusions`]) reads `nobody_to_pay`: nobody waits for a
//!   payment, and it is locked like any run, so the next month of its group can open.
//!
//! Rights: the payroll rights apply (`payroll.run.read` to list, `payroll.run.manage` to make, change and place).
//! A payroll manager of one group ([`crate::group_rights`], T-0250 S3) lists his groups and opens their runs; making,
//! changing and placing stay company-wide.

use std::collections::{HashMap, HashSet};

use access::Caller;
use attendance::sheet::SheetOf;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{Datelike, Months, NaiveDate};
use db::TenantTx;
use kernel::{AppError, CivilDate, Timestamp};
use people::payroll::PayrollEmployee;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::group_rights::{self, GroupRight};
use crate::pay_group_members::first_of_new_group;
use crate::pay_group_settings::pay_date;
use crate::runs::{PayrollRun, RunStatus};
use crate::{Payroll, RUN_MANAGE, conflict, field_error, invalid, query_failed, windows};

pub const PAY_GROUP_CREATED: Action = Action::new("payroll.pay_group.create");
pub const PAY_GROUP_UPDATED: Action = Action::new("payroll.pay_group.update");
pub const PAY_GROUP_MEMBER_PLACED: Action = Action::new("payroll.pay_group.place_member");

/// 409 detail code (field `from_month`): a run of the old or the new group covers that month or a later one up to the
/// employee's next move, or the new group has a live run of any later month (q919-4). Detail
/// `opened_month:<YYYY-MM>` = that run's status; for a later run of the new group it names the group's latest one.
pub const MONTH_OPENED: &str = "MONTH_OPENED";
/// 409 detail code (field `active`, q852-5): somebody was in the group in a past month it has no live run for.
pub const GROUP_HAS_UNRUN_MONTHS: &str = "GROUP_HAS_UNRUN_MONTHS";
/// 409 detail code (field `month`, u866-14): somebody is placed in the group from a month before the new run's month
/// and the group has no live run of it. Detail `unrun_month:<YYYY-MM>` = the oldest such month.
pub const MEMBER_MONTH_UNRUN: &str = "MEMBER_MONTH_UNRUN";
/// 409 detail code (field `expected_pay_group_id`, q976-1): somebody moved the employee since the reader saw his group.
pub const MOVED_MEANWHILE: &str = "MOVED_MEANWHILE";
/// 409 detail code (field `pay_group_id`): the group is turned off.
pub const GROUP_OFF: &str = "GROUP_OFF";

/// The names the default group is made with (as migration 0110 makes it).
const DEFAULT_NAME_AR: &str = "المجموعة الأساسية";
const DEFAULT_NAME_EN: &str = "Main group";
/// Characters of a group name (migration 0110 CHECK).
const NAME: std::ops::RangeInclusive<usize> = 1..=100;

/// A pay group of a legal entity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayGroup {
    pub id: Uuid,
    pub legal_entity_id: Uuid,
    pub name_ar: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
    /// The group of everybody not placed elsewhere; exactly one per legal entity, always on.
    pub is_default: bool,
    /// Off: no new run, nobody placed in it.
    pub active: bool,
    pub created_at: Timestamp,
    /// 1-31: the day of the month its salaries are paid; null = not stated (T-0280). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub pay_day: Option<i32>,
    /// What it chose for the runs it opens; None = the company's setting. Sent by the settings of the group.
    #[serde(skip)]
    pub(crate) attendance_source: Option<tenancy::settings::SheetAttendanceSource>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayGroupList {
    /// By legal entity, the default group first, then by Arabic name.
    pub items: Vec<PayGroup>,
    /// ISO 4217: the currency of every group, that of the company (`SAR` in v1). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub currency: String,
    /// `YYYY-MM`: the month a group that is made now runs first, in whatever legal entity. Somebody whose month is opened in his present
    /// group already comes into it later (`movable_from` of the people). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub new_group_month: String,
}

/// A new pay group.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayGroupInput {
    pub legal_entity_id: Uuid,
    /// 1-100 characters, unique in the legal entity (409 `name_ar` DUPLICATE).
    pub name_ar: String,
    /// 1-100 characters.
    pub name_en: Option<String>,
}

/// A change of a pay group; a field left out stays.
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayGroupPatch {
    pub name_ar: Option<String>,
    pub name_en: Option<String>,
    /// false: turned off. Refused for the default group (409 `active` DEFAULT_GROUP), while somebody is placed in it
    /// from this month on (HAS_MEMBERS) or while a run of it is open (OPEN_RUN).
    pub active: Option<bool>,
}

/// Where an employee is paid from a month on.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayGroupMemberInput {
    /// An employee of the group's legal entity employed in that month or later.
    pub employee_id: Uuid,
    /// `YYYY-MM`: the first month the group pays him. No run of his old or new group may cover it yet, and it is never
    /// before the latest live run of the new group.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^\d{4}-\d{2}$"))]
    pub from_month: String,
    /// The group that pays him in that month as the reader saw it (`pay_group_id` of the people of a group). Another one
    /// pays him by now: 409 `expected_pay_group_id` MOVED_MEANWHILE and nothing changes. Left out = not checked.
    pub expected_pay_group_id: Option<Uuid>,
}

/// The placement as stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayGroupMember {
    pub employee_id: Uuid,
    pub pay_group_id: Uuid,
    /// `YYYY-MM`.
    pub from_month: String,
    /// The group that paid him in the month before the move took effect.
    pub previous_pay_group_id: Uuid,
}

/// A new run of a pay group.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayGroupRunInput {
    /// `YYYY-MM`.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^\d{4}-\d{2}$"))]
    pub month: String,
    /// A trial run (T-0244 S9) of this group instead of a live one.
    #[serde(default)]
    pub is_trial: bool,
}

/// The group a run belongs to, as shown on the run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunPayGroup {
    pub name_ar: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
    pub is_default: bool,
}

/// A pay group that has somebody placed in it for a month it never ran (q852-6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayGroupUnrunMonth {
    pub pay_group_id: Uuid,
    pub name_ar: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
    pub is_default: bool,
    /// `YYYY-MM`: the oldest month somebody is placed in the group for that has no run of it, skipped ones counted as
    /// runs and trial runs not. The group runs or skips it under `POST /v1/payroll/pay-groups/{id}/runs`.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^\d{4}-\d{2}$"))]
    pub month: String,
}

/// SQL condition: the run aliased `$run` (a `payroll_runs` row) is the run of the pay group that pays the employee
/// `$employee` (an SQL expression) in THAT run's month, never judged at today's date: his latest membership row up to
/// the run's month when it is of the run's legal entity, else the default group of that legal entity. The same rule
/// as [`employee_groups_at`]; both stand here so that they change together. Only literals are joined: no value ever
/// enters the query text.
macro_rules! run_pays {
    ($run:literal, $employee:literal) => {
        concat!(
            " ",
            $run,
            ".pay_group_id = COALESCE((SELECT CASE WHEN pgm.legal_entity_id = ",
            $run,
            ".legal_entity_id THEN pgm.pay_group_id END FROM payroll_pay_group_members pgm WHERE pgm.tenant_id = ",
            $run,
            ".tenant_id AND pgm.employee_id = ",
            $employee,
            " AND pgm.from_month <= ",
            $run,
            ".period_start ORDER BY pgm.from_month DESC LIMIT 1), (SELECT pgd.id FROM payroll_pay_groups pgd \
              WHERE pgd.tenant_id = ",
            $run,
            ".tenant_id AND pgd.legal_entity_id = ",
            $run,
            ".legal_entity_id AND pgd.is_default)) "
        )
    };
}

pub(crate) use run_pays;

pub(crate) fn month_of(start: NaiveDate) -> String {
    format!("{:04}-{:02}", start.year(), start.month())
}

fn name(field: &str, value: &str) -> Result<String, AppError> {
    let trimmed = value.trim();
    if !NAME.contains(&trimmed.chars().count()) {
        return Err(invalid(field, "LENGTH"));
    }
    Ok(trimmed.to_owned())
}

fn to_group(row: &sqlx::postgres::PgRow) -> Result<PayGroup, sqlx::Error> {
    let created: chrono::DateTime<chrono::Utc> = row.try_get("created_at")?;
    let source: Option<String> = row.try_get("attendance_source")?;
    Ok(PayGroup {
        id: row.try_get("id")?,
        legal_entity_id: row.try_get("legal_entity_id")?,
        name_ar: row.try_get("name_ar")?,
        name_en: row.try_get("name_en")?,
        is_default: row.try_get("is_default")?,
        active: row.try_get("active")?,
        created_at: Timestamp::from_datetime(created),
        pay_day: row.try_get::<Option<i16>, _>("pay_day")?.map(i32::from),
        attendance_source: crate::pay_group_settings::source_from(source.as_deref())?,
    })
}

macro_rules! group_columns {
    () => {
        "id, legal_entity_id, name_ar, name_en, is_default, active, created_at, pay_day, attendance_source"
    };
}

/// The default group of `legal_entity_id`, made when it has none yet (concurrent first uses are safe: the partial
/// unique index + ON CONFLICT). The caller checked that the legal entity exists.
pub(crate) async fn default_group(
    tx: &mut TenantTx,
    legal_entity_id: Uuid,
) -> Result<Uuid, AppError> {
    sqlx::query(
        "INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar, name_en, is_default) \
         VALUES ($1, $2, $3, $4, true) ON CONFLICT (tenant_id, legal_entity_id) WHERE is_default DO NOTHING",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(legal_entity_id)
    .bind(DEFAULT_NAME_AR)
    .bind(DEFAULT_NAME_EN)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("make the default pay group"))?;
    sqlx::query_scalar(
        "SELECT id FROM payroll_pay_groups WHERE tenant_id = $1 AND legal_entity_id = $2 AND is_default",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(legal_entity_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find the default pay group"))
}

/// Every legal entity of the company gets its default group.
async fn ensure_defaults(tx: &mut TenantTx) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar, name_en, is_default) \
         SELECT l.tenant_id, l.id, $2, $3, true FROM legal_entities l WHERE l.tenant_id = $1 \
         ON CONFLICT (tenant_id, legal_entity_id) WHERE is_default DO NOTHING",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(DEFAULT_NAME_AR)
    .bind(DEFAULT_NAME_EN)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("make the default pay groups"))?;
    Ok(())
}

pub(crate) async fn find(tx: &mut TenantTx, id: Uuid) -> Result<Option<PayGroup>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        group_columns!(),
        " FROM payroll_pay_groups WHERE tenant_id = $1 AND id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find pay group"))?;
    row.as_ref()
        .map(to_group)
        .transpose()
        .map_err(query_failed("decode pay group"))
}

/// Needs `payroll.run.read`. The groups of every legal entity (or of one), each legal entity with its default group.
pub async fn list(
    module: &Payroll,
    caller: &Caller<'_>,
    legal_entity_id: Option<Uuid>,
) -> Result<PayGroupList, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let seen = group_rights::groups_with(&mut tx, caller, GroupRight::View).await?;
    let mut items = all(&mut tx, legal_entity_id).await?;
    if let Some(seen) = seen {
        items.retain(|group| seen.contains(&group.id));
    }
    let currency = tenancy::settings::current_settings(&mut tx).await?.currency;
    tx.commit().await?;
    Ok(PayGroupList {
        items,
        currency,
        new_group_month: month_of(first_of_new_group(module.today())),
    })
}

/// The groups of every legal entity (or of one) in the order of [`PayGroupList`], also those turned off; a missing
/// default group is made. No permission check: for a module above that made its own.
pub async fn all(
    tx: &mut TenantTx,
    legal_entity_id: Option<Uuid>,
) -> Result<Vec<PayGroup>, AppError> {
    ensure_defaults(tx).await?;
    let rows = sqlx::query(concat!(
        "SELECT ",
        group_columns!(),
        " FROM payroll_pay_groups WHERE tenant_id = $1 \
           AND ($2::uuid IS NULL OR legal_entity_id = $2) \
         ORDER BY legal_entity_id, is_default DESC, name_ar, id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(legal_entity_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list pay groups"))?;
    rows.iter()
        .map(to_group)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode pay group"))
}

async fn name_taken(
    tx: &mut TenantTx,
    legal_entity_id: Uuid,
    name_ar: &str,
    other_than: Option<Uuid>,
) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_pay_groups WHERE tenant_id = $1 AND legal_entity_id = $2 \
           AND name_ar = $3 AND ($4::uuid IS NULL OR id <> $4))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(legal_entity_id)
    .bind(name_ar)
    .bind(other_than)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check a pay group name"))
}

fn duplicate_name() -> AppError {
    conflict(
        "This legal entity already has a pay group with that name.",
        "name_ar",
        "DUPLICATE",
    )
}

/// Needs `payroll.run.manage`. 400 `legal_entity_id` NOT_FOUND, `name_ar` / `name_en` LENGTH; 409 `name_ar`
/// DUPLICATE. A new group is on and not the default. Audited.
pub async fn create(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &PayGroupInput,
) -> Result<PayGroup, AppError> {
    let name_ar = name("name_ar", &input.name_ar)?;
    let name_en = input
        .name_en
        .as_deref()
        .map(|value| name("name_en", value))
        .transpose()?;
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_MANAGE).await?;
    if tenancy::legal_entities::payroll_header(&mut tx, input.legal_entity_id)
        .await?
        .is_none()
    {
        return Err(invalid("legal_entity_id", "NOT_FOUND"));
    }
    default_group(&mut tx, input.legal_entity_id).await?;
    if name_taken(&mut tx, input.legal_entity_id, &name_ar, None).await? {
        return Err(duplicate_name());
    }
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar, name_en) VALUES ($1, $2, $3, $4) \
         RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(input.legal_entity_id)
    .bind(&name_ar)
    .bind(&name_en)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("insert pay group"))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: PAY_GROUP_CREATED,
            entity_type: "payroll_pay_group",
            entity_id: Some(id),
            before: None,
            after: Some(json!({
                "legal_entity_id": input.legal_entity_id, "name_ar": name_ar, "name_en": name_en,
            })),
        },
    )
    .await?;
    let created = find(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(created)
}

/// Needs `payroll.run.manage`. 404 unknown group; 400 LENGTH; 409 `name_ar` DUPLICATE; turning a group off: 409
/// `active` DEFAULT_GROUP, HAS_MEMBERS (somebody is placed in it from this month on), [`GROUP_HAS_UNRUN_MONTHS`]
/// (somebody was in it in a past month without a live run of it, detail `unrun_month:<YYYY-MM>`), OPEN_RUN (a run of
/// it is neither LOCKED nor SKIPPED). Audited.
pub async fn update(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    patch: &PayGroupPatch,
) -> Result<PayGroup, AppError> {
    let name_ar = patch
        .name_ar
        .as_deref()
        .map(|value| name("name_ar", value))
        .transpose()?;
    let name_en = patch
        .name_en
        .as_deref()
        .map(|value| name("name_en", value))
        .transpose()?;
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_MANAGE).await?;
    // The month-order lock of the legal entity first (q852-5), as a placement and a new run take it: turning a group off
    // never passes a placement or a run being made.
    let found = find(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    crate::month_order::hold_month_order(&mut tx, found.legal_entity_id).await?;
    sqlx::query(
        "SELECT id FROM payroll_pay_groups WHERE tenant_id = $1 AND id = $2 FOR NO KEY UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("lock pay group"))?;
    let before = find(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    if let Some(name_ar) = &name_ar
        && name_taken(&mut tx, before.legal_entity_id, name_ar, Some(id)).await?
    {
        return Err(duplicate_name());
    }
    if patch.active == Some(false) && before.active {
        refuse_off(&mut tx, module.today(), &before).await?;
    }
    sqlx::query(
        "UPDATE payroll_pay_groups SET name_ar = COALESCE($3, name_ar), name_en = COALESCE($4, name_en), \
         active = COALESCE($5, active) WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(&name_ar)
    .bind(&name_en)
    .bind(patch.active)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("update pay group"))?;
    let after = find(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: PAY_GROUP_UPDATED,
            entity_type: "payroll_pay_group",
            entity_id: Some(id),
            before: Some(json!({
                "name_ar": before.name_ar, "name_en": before.name_en, "active": before.active,
            })),
            after: Some(json!({
                "name_ar": after.name_ar, "name_en": after.name_en, "active": after.active,
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

async fn refuse_off(tx: &mut TenantTx, today: NaiveDate, group: &PayGroup) -> Result<(), AppError> {
    if group.is_default {
        return Err(conflict(
            "The default pay group of a legal entity is never turned off.",
            "active",
            "DEFAULT_GROUP",
        ));
    }
    let this_month = today.with_day(1).unwrap_or(today);
    // Somebody whose latest row up to this month, or any later row, names the group.
    let members: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_pay_group_members m WHERE m.tenant_id = $1 AND m.pay_group_id = $2 \
           AND (m.from_month > $3 OR m.from_month = (SELECT max(n.from_month) FROM payroll_pay_group_members n \
                WHERE n.tenant_id = m.tenant_id AND n.employee_id = m.employee_id AND n.from_month <= $3)))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(group.id)
    .bind(this_month)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find the members of a pay group"))?;
    if members {
        return Err(conflict(
            "People are paid by this pay group; place them in another group first.",
            "active",
            "HAS_MEMBERS",
        ));
    }
    // q852-5: a past month in which somebody was in the group and the group has no live run: that month would never
    // be paid. Detail `unrun_month:<YYYY-MM>` = the oldest.
    let unrun = oldest_unrun_month(tx, group.id, this_month).await?;
    if let Some(month) = unrun {
        let mut error = conflict(
            "Somebody was paid by this pay group in a month it has no payroll run for; run or skip that month first.",
            "active",
            GROUP_HAS_UNRUN_MONTHS,
        );
        error.details.push(field_error(
            format!("unrun_month:{}", month_of(month)),
            "NO_RUN",
        ));
        return Err(error);
    }
    let open: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_runs WHERE tenant_id = $1 AND pay_group_id = $2 \
           AND status NOT IN ('LOCKED', 'SKIPPED'))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(group.id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find the open runs of a pay group"))?;
    if open {
        return Err(conflict(
            "A payroll run of this pay group is still open.",
            "active",
            "OPEN_RUN",
        ));
    }
    Ok(())
}

/// The oldest month before `before` in which somebody was placed in the group (from his row up to his next move)
/// and the group has no live run, skipped ones included as runs. A month he was not employed in yet counts too: the
/// group runs it with nobody to pay, or skips it.
async fn oldest_unrun_month(
    tx: &mut TenantTx,
    group_id: Uuid,
    before: NaiveDate,
) -> Result<Option<NaiveDate>, AppError> {
    sqlx::query_scalar(
        "SELECT min(g.month)::date FROM payroll_pay_group_members m \
         CROSS JOIN LATERAL generate_series(m.from_month, \
             LEAST(COALESCE((SELECT min(n.from_month) FROM payroll_pay_group_members n \
                             WHERE n.tenant_id = m.tenant_id AND n.employee_id = m.employee_id \
                               AND n.from_month > m.from_month), $3), $3) - interval '1 month', \
             interval '1 month') AS g(month) \
         WHERE m.tenant_id = $1 AND m.pay_group_id = $2 AND m.from_month < $3 \
           AND NOT EXISTS (SELECT 1 FROM payroll_runs r WHERE r.tenant_id = m.tenant_id \
                           AND r.pay_group_id = m.pay_group_id AND r.period_start = g.month::date AND NOT r.is_trial)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(group_id)
    .bind(before)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find the unrun months of a pay group"))
}

/// u866-14: 409 `month` [`MEMBER_MONTH_UNRUN`] for a live run of the month starting `month_start` while somebody is
/// placed in the group from an earlier month it has no live run for (detail `unrun_month:<YYYY-MM>` = the oldest).
/// A group never adds a run before its latest one, so that month could never be run and its people would be paid
/// by nobody; the group runs or skips its oldest such month first.
pub(crate) async fn refuse_after_unrun_month(
    tx: &mut TenantTx,
    group_id: Uuid,
    month_start: NaiveDate,
) -> Result<(), AppError> {
    let Some(month) = oldest_unrun_month(tx, group_id, month_start).await? else {
        return Ok(());
    };
    let mut error = conflict(
        "Somebody is paid by this pay group from an earlier month it has no payroll run for; run or skip that month first.",
        "month",
        MEMBER_MONTH_UNRUN,
    );
    error.details.push(field_error(
        format!("unrun_month:{}", month_of(month)),
        "NO_RUN",
    ));
    Err(error)
}

/// q852-6: the pay groups of `legal_entity_id` that have somebody placed for a month up to the one starting
/// `month_start` and no live run of it, each with its oldest such month ([`oldest_unrun_month`]); the default group
/// first, then by Arabic name. Empty for a legal entity in which nobody was ever placed.
pub(crate) async fn unrun_months(
    tx: &mut TenantTx,
    legal_entity_id: Uuid,
    month_start: NaiveDate,
) -> Result<Vec<PayGroupUnrunMonth>, AppError> {
    let groups: Vec<(Uuid, String, Option<String>, bool)> = sqlx::query_as(
        "SELECT g.id, g.name_ar, g.name_en, g.is_default FROM payroll_pay_groups g \
         WHERE g.tenant_id = $1 AND g.legal_entity_id = $2 \
           AND EXISTS (SELECT 1 FROM payroll_pay_group_members m WHERE m.tenant_id = g.tenant_id \
                       AND m.pay_group_id = g.id AND m.from_month <= $3) \
         ORDER BY g.is_default DESC, g.name_ar, g.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(legal_entity_id)
    .bind(month_start)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list the pay groups with members"))?;
    if groups.is_empty() {
        return Ok(Vec::new());
    }
    let after = month_start
        .checked_add_months(Months::new(1))
        .ok_or_else(AppError::internal)?;
    let mut unrun = Vec::new();
    for (pay_group_id, name_ar, name_en, is_default) in groups {
        if let Some(month) = oldest_unrun_month(tx, pay_group_id, after).await? {
            unrun.push(PayGroupUnrunMonth {
                pay_group_id,
                name_ar,
                name_en,
                is_default,
                month: month_of(month),
            });
        }
    }
    Ok(unrun)
}

/// Every month up to the one starting `month_start` for which somebody is placed in the group and which has no live run of it (a
/// skipped one counts as run), oldest first, by group: the rule of [`oldest_unrun_month`], in one statement for all of `groups`
/// (T-0280, q1084-8).
pub(crate) async fn all_unrun_months(
    tx: &mut TenantTx,
    groups: &[Uuid],
    month_start: NaiveDate,
) -> Result<HashMap<Uuid, Vec<String>>, AppError> {
    let after = month_start
        .checked_add_months(Months::new(1))
        .ok_or_else(AppError::internal)?;
    let rows: Vec<(Uuid, NaiveDate)> = sqlx::query_as(
        "SELECT DISTINCT m.pay_group_id, g.month::date AS month FROM payroll_pay_group_members m \
         CROSS JOIN LATERAL generate_series(m.from_month, \
             LEAST(COALESCE((SELECT min(n.from_month) FROM payroll_pay_group_members n \
                             WHERE n.tenant_id = m.tenant_id AND n.employee_id = m.employee_id \
                               AND n.from_month > m.from_month), $3), $3) - interval '1 month', \
             interval '1 month') AS g(month) \
         WHERE m.tenant_id = $1 AND m.pay_group_id = ANY($2) AND m.from_month < $3 \
           AND NOT EXISTS (SELECT 1 FROM payroll_runs r WHERE r.tenant_id = m.tenant_id \
                           AND r.pay_group_id = m.pay_group_id AND r.period_start = g.month::date AND NOT r.is_trial) \
         ORDER BY m.pay_group_id, month",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(groups)
    .bind(after)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find every unrun month of pay groups"))?;
    let mut months: HashMap<Uuid, Vec<String>> = HashMap::new();
    for (group, month) in rows {
        months.entry(group).or_default().push(month_of(month));
    }
    Ok(months)
}

/// Places an employee in the group from a month on. Needs `payroll.run.manage`. 404 unknown group; 400 `from_month`
/// INVALID_FORMAT, `employee_id` NOT_IN_LEGAL_ENTITY (not an employee of the group's legal entity employed in that
/// month or later); 409 `pay_group_id` [`GROUP_OFF`], ALREADY_IN_GROUP; 409 `expected_pay_group_id`
/// [`MOVED_MEANWHILE`]; 409 `from_month` [`MONTH_OPENED`] when a run
/// of his old or new group covers that month, or a later one before his next move, and when the new group has a live
/// run of a later month whatever his next move is ([`refuse_before_latest_run`]); detail `opened_month:<YYYY-MM>`; 409 `from_month`
/// [`windows::SHEET_CONFIRMED`] ([`refuse_confirmed_sheets`]).
/// A row of the same month is replaced. Audited.
pub async fn place(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    group_id: Uuid,
    input: &PayGroupMemberInput,
) -> Result<PayGroupMember, AppError> {
    let (from, _) = attendance::report::parse_month(&input.from_month)
        .ok_or_else(|| invalid("from_month", "INVALID_FORMAT"))?;
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_MANAGE).await?;
    let group = find(&mut tx, group_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    crate::month_order::hold_month_order(&mut tx, group.legal_entity_id).await?;
    // Decided under the lock (q852-5): a turn-off ([`update`]) that committed while this waited is seen.
    refuse_turned_off(&mut tx, group_id).await?;
    let far = NaiveDate::from_ymd_opt(9999, 12, 31).ok_or_else(AppError::internal)?;
    let employed = people::payroll::employees_for_period(
        &mut tx,
        group.legal_entity_id,
        from,
        far,
        Some(input.employee_id),
    )
    .await?;
    if employed.is_empty() {
        return Err(invalid("employee_id", "NOT_IN_LEGAL_ENTITY"));
    }
    let default = default_group(&mut tx, group.legal_entity_id).await?;
    let old = group_at(
        &mut tx,
        input.employee_id,
        group.legal_entity_id,
        from,
        default,
    )
    .await?;
    if input
        .expected_pay_group_id
        .is_some_and(|expected| expected != old)
    {
        return Err(conflict(
            "The employee was moved to another pay group since you read his. Read it again.",
            "expected_pay_group_id",
            MOVED_MEANWHILE,
        ));
    }
    if old == group_id {
        return Err(conflict(
            "The employee is already paid by this pay group from that month.",
            "pay_group_id",
            "ALREADY_IN_GROUP",
        ));
    }
    let next: Option<NaiveDate> = sqlx::query_scalar(
        "SELECT min(from_month) FROM payroll_pay_group_members WHERE tenant_id = $1 AND employee_id = $2 \
           AND from_month > $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(input.employee_id)
    .bind(from)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("find the next move of an employee"))?;
    let opened: Option<(NaiveDate, String)> = sqlx::query_as(
        "SELECT period_start, status FROM payroll_runs WHERE tenant_id = $1 AND legal_entity_id = $2 \
           AND pay_group_id IN ($3, $4) AND period_start >= $5 AND ($6::date IS NULL OR period_start < $6) \
         ORDER BY period_start LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(group.legal_entity_id)
    .bind(old)
    .bind(group_id)
    .bind(from)
    .bind(next)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("find an opened month of a pay group"))?;
    if let Some((start, status)) = opened {
        let mut error = conflict(
            "A payroll run of the old or the new pay group covers that month already; move him from a later month.",
            "from_month",
            MONTH_OPENED,
        );
        error.details.push(field_error(
            format!("opened_month:{}", month_of(start)),
            &status,
        ));
        return Err(error);
    }
    refuse_before_latest_run(&mut tx, &group, from).await?;
    refuse_confirmed_sheets(&mut tx, group.legal_entity_id, [old, group_id], from).await?;
    sqlx::query(
        "INSERT INTO payroll_pay_group_members (tenant_id, employee_id, legal_entity_id, pay_group_id, from_month) \
         VALUES ($1, $2, $3, $4, $5) ON CONFLICT (tenant_id, employee_id, from_month) \
         DO UPDATE SET legal_entity_id = EXCLUDED.legal_entity_id, pay_group_id = EXCLUDED.pay_group_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(input.employee_id)
    .bind(group.legal_entity_id)
    .bind(group_id)
    .bind(from)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("place an employee in a pay group"))?;
    let placed = PayGroupMember {
        employee_id: input.employee_id,
        pay_group_id: group_id,
        from_month: month_of(from),
        previous_pay_group_id: old,
    };
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: PAY_GROUP_MEMBER_PLACED,
            entity_type: "payroll_pay_group",
            entity_id: Some(group_id),
            before: Some(json!({ "employee_id": input.employee_id, "pay_group_id": old })),
            after: Some(json!({
                "employee_id": input.employee_id, "pay_group_id": group_id, "from_month": placed.from_month,
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(placed)
}

/// q919-4: 409 `from_month` [`MONTH_OPENED`] when `group` has a live run of a month after the one starting `from`
/// (detail `opened_month:<YYYY-MM>` = its latest such run and that run's status). A group never adds a run before its
/// latest one ([`crate::month_order::EARLIER_THAN_LATEST`]), so a member from an earlier month could be paid by nobody
/// and the group could open no later month either ([`MEMBER_MONTH_UNRUN`]). "Latest" is read as the month order
/// reads it: a skipped month counts, a trial run does not. Called under [`crate::month_order::hold_month_order`], which
/// a new run takes before its insert, so neither passes the other.
async fn refuse_before_latest_run(
    tx: &mut TenantTx,
    group: &PayGroup,
    from: NaiveDate,
) -> Result<(), AppError> {
    let latest: Option<(NaiveDate, String)> = sqlx::query_as(
        "SELECT period_start, status FROM payroll_runs WHERE tenant_id = $1 AND legal_entity_id = $2 \
           AND pay_group_id = $3 AND period_start > $4 AND NOT is_trial \
         ORDER BY period_start DESC LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(group.legal_entity_id)
    .bind(group.id)
    .bind(from)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the latest run of a pay group"))?;
    let Some((start, status)) = latest else {
        return Ok(());
    };
    let mut error = conflict(
        "The new pay group has a payroll run of a later month already; move him from a month after its latest run.",
        "from_month",
        MONTH_OPENED,
    );
    error.details.push(field_error(
        format!("opened_month:{}", month_of(start)),
        &status,
    ));
    Err(error)
}

/// 409 `from_month` [`windows::SHEET_CONFIRMED`] when one of `groups`, the old and the new one, has attendance sheets of its own and a
/// sheet of it or of the legal entity is confirmed for `from` or later (q1096-1): a run reads the sheet of its own group only, so the
/// days confirmed on the other one would reach no pay. No confirmation passes until the transaction ends.
async fn refuse_confirmed_sheets(
    tx: &mut TenantTx,
    entity: Uuid,
    groups: [Uuid; 2],
    from: NaiveDate,
) -> Result<(), AppError> {
    let mut own = false;
    for group in groups {
        own |= windows::has_own_sheets(tx, group, from).await?;
    }
    if !own {
        return Ok(());
    }
    for group in groups {
        let of = SheetOf {
            entity,
            group: Some(group),
        };
        if attendance::sheet::confirmed_from(tx, of, from).await? {
            return Err(conflict(
                "An attendance sheet of that month or a later one is confirmed. Open it again first, or move him from a later month.",
                "from_month",
                windows::SHEET_CONFIRMED,
            ));
        }
    }
    Ok(())
}

fn group_off() -> AppError {
    conflict("This pay group is turned off.", "pay_group_id", GROUP_OFF)
}

/// 409 `pay_group_id` [`GROUP_OFF`] when the group is off now. Called after [`crate::month_order::hold_month_order`]
/// by everything that puts a person or a run into a group (q852-5): [`update`] turns a group off under the same lock,
/// so a read from before the lock is never what decides.
pub(crate) async fn refuse_turned_off(tx: &mut TenantTx, group_id: Uuid) -> Result<(), AppError> {
    let active: Option<bool> = sqlx::query_scalar(
        "SELECT active FROM payroll_pay_groups WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(group_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read whether a pay group is on"))?;
    match active {
        Some(true) => Ok(()),
        Some(false) => Err(group_off()),
        None => Err(AppError::not_found()),
    }
}

/// The group that pays `employee_id` in the month starting `month` for `legal_entity_id`: his latest row up to that
/// month when it is of that legal entity, else `default`.
async fn group_at(
    tx: &mut TenantTx,
    employee_id: Uuid,
    legal_entity_id: Uuid,
    month: NaiveDate,
    default: Uuid,
) -> Result<Uuid, AppError> {
    Ok(
        groups_at(tx, legal_entity_id, month, &[employee_id], default)
            .await?
            .remove(&employee_id)
            .unwrap_or(default),
    )
}

/// The group that pays `employee_id` in the month starting `month` for `legal_entity_id` (its default group made when
/// missing).
pub(crate) async fn employee_group_at(
    tx: &mut TenantTx,
    employee_id: Uuid,
    legal_entity_id: Uuid,
    month: NaiveDate,
) -> Result<Uuid, AppError> {
    let default = default_group(tx, legal_entity_id).await?;
    group_at(tx, employee_id, legal_entity_id, month, default).await
}

/// The group of each of `people` (employee, his legal entity on `day`) on `day`: the one that pays him in the month of that day. Who moved
/// later in that month and is placed in a group of his next legal entity from that month on stays in the one he was in ([`Placed::OnDay`]).
/// No permission check: for a module above that made its own. Missing default groups are made.
pub async fn of_people_on(
    tx: &mut TenantTx,
    day: NaiveDate,
    people: &[(Uuid, Uuid)],
) -> Result<HashMap<Uuid, Uuid>, AppError> {
    let defaults: HashMap<Uuid, Uuid> = all(tx, None)
        .await?
        .into_iter()
        .filter(|group| group.is_default)
        .map(|group| (group.legal_entity_id, group.id))
        .collect();
    let month = day.with_day(1).unwrap_or(day);
    placed(tx, month, people, &defaults, Placed::OnDay).await
}

/// The group that pays each of `employees` in the month starting `month` for `legal_entity_id` (its default group made
/// when missing): THE rule for "the employee's group in a run's month", for every reader that judges a month per pay
/// group. In SQL the same rule is [`run_pays`].
pub(crate) async fn employee_groups_at(
    tx: &mut TenantTx,
    legal_entity_id: Uuid,
    month: NaiveDate,
    employees: &[Uuid],
) -> Result<HashMap<Uuid, Uuid>, AppError> {
    let default = default_group(tx, legal_entity_id).await?;
    groups_at(tx, legal_entity_id, month, employees, default).await
}

/// [`group_at`] for several employees.
async fn groups_at(
    tx: &mut TenantTx,
    legal_entity_id: Uuid,
    month: NaiveDate,
    employees: &[Uuid],
    default: Uuid,
) -> Result<HashMap<Uuid, Uuid>, AppError> {
    let people: Vec<(Uuid, Uuid)> = employees.iter().map(|id| (*id, legal_entity_id)).collect();
    groups_of_people(
        tx,
        month,
        &people,
        &HashMap::from([(legal_entity_id, default)]),
    )
    .await
}

/// The group that pays each of `people` (employee, his legal entity) in the month starting `month`, for any number of
/// legal entities in one query; `defaults` = the default group of each legal entity. Every reader above goes through
/// here. An employee whose legal entity has no entry in `defaults` and who is placed nowhere is not in the map.
pub(crate) async fn groups_of_people(
    tx: &mut TenantTx,
    month: NaiveDate,
    people: &[(Uuid, Uuid)],
    defaults: &HashMap<Uuid, Uuid>,
) -> Result<HashMap<Uuid, Uuid>, AppError> {
    placed(tx, month, people, defaults, Placed::InMonth).await
}

/// Which placements count for a month.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Placed {
    /// The newest up to the month, as a run reads them (`run_pays` in SQL).
    InMonth,
    /// For one day, with the legal entity of that day: one of the month itself in another legal entity belongs to a move on another day
    /// of it, so it says nothing of this day and the one before it counts. There is one placement a month: where he was placed twice from
    /// the same month on, only the last is known.
    ///
    /// Who goes from A to B and back to A, with a placement in B from that same month on: on a day in A this is the group of A he had
    /// before, while a run ([`Placed::InMonth`]) pays him in the default group of A.
    OnDay,
}

pub(crate) async fn placed(
    tx: &mut TenantTx,
    month: NaiveDate,
    people: &[(Uuid, Uuid)],
    defaults: &HashMap<Uuid, Uuid>,
    which: Placed,
) -> Result<HashMap<Uuid, Uuid>, AppError> {
    let (employees, entities): (Vec<Uuid>, Vec<Uuid>) = people.iter().copied().unzip();
    let rows: Vec<(Uuid, Uuid, Uuid)> = sqlx::query_as(
        "SELECT DISTINCT ON (m.employee_id) m.employee_id, m.legal_entity_id, m.pay_group_id \
         FROM payroll_pay_group_members m \
         JOIN unnest($2::uuid[], $4::uuid[]) AS who (employee_id, legal_entity_id) ON who.employee_id = m.employee_id \
         WHERE m.tenant_id = $1 AND m.from_month <= $3 \
           AND ($5::boolean OR m.from_month < $3 OR m.legal_entity_id = who.legal_entity_id) \
         ORDER BY m.employee_id, m.from_month DESC",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(month)
    .bind(entities)
    .bind(which == Placed::InMonth)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find the pay groups of employees"))?;
    let placed: HashMap<Uuid, (Uuid, Uuid)> = rows
        .into_iter()
        .map(|(employee, entity, group)| (employee, (entity, group)))
        .collect();
    Ok(people
        .iter()
        .filter_map(|(employee, entity)| {
            let group = match placed.get(employee) {
                Some((of, group)) if of == entity => *group,
                _ => *defaults.get(entity)?,
            };
            Some((*employee, group))
        })
        .collect())
}

/// A pay group by name.
pub(crate) struct NamedGroup {
    pub id: Uuid,
    pub name_ar: String,
    pub name_en: Option<String>,
}

/// Who of `employees` was paid by another group before: by employee, the group of his latest payslip in an earlier locked run that is
/// no trial. Read from what was paid, not from the placements: somebody who changed his legal entity is in the default group of the
/// new one without being placed. Nobody is here whose latest earlier payslip is of the run's group, or who has none.
pub(crate) async fn moved_into(
    tx: &mut TenantTx,
    run: &PayrollRun,
    employees: &[Uuid],
) -> Result<HashMap<Uuid, NamedGroup>, AppError> {
    let rows: Vec<(Uuid, Uuid, String, Option<String>)> = sqlx::query_as(
        "SELECT last.employee_id, g.id, g.name_ar, g.name_en FROM ( \
           SELECT DISTINCT ON (p.employee_id) p.employee_id, r.pay_group_id FROM payroll_payslips p \
             JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id \
           WHERE p.tenant_id = $1 AND p.employee_id = ANY($2) AND r.status = 'LOCKED' AND NOT r.is_trial \
             AND r.period_start < $3 \
           ORDER BY p.employee_id, r.period_start DESC, r.locked_at DESC) last \
         JOIN payroll_pay_groups g ON g.tenant_id = $1 AND g.id = last.pay_group_id \
         WHERE g.id <> $4",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(run.period_start.as_naive())
    .bind(run.pay_group_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find who was moved into a pay group"))?;
    Ok(rows
        .into_iter()
        .map(|(employee, id, name_ar, name_en)| {
            (
                employee,
                NamedGroup {
                    id,
                    name_ar,
                    name_en,
                },
            )
        })
        .collect())
}

/// Who a run makes a payslip for: the employees of its legal entity employed in its month (only `only` when given)
/// whose group in that month is the run's group.
///
/// Nobody whose final settlement pays the month (T-0290).
pub(crate) async fn crew(
    tx: &mut TenantTx,
    run: &PayrollRun,
    only: Option<Uuid>,
) -> Result<Vec<PayrollEmployee>, AppError> {
    let mut employees = crew_with_settled(tx, run, only).await?;
    if !employees.is_empty() {
        let days = (run.period_start.as_naive(), run.period_end.as_naive());
        let settled = crate::last_salary::settled_between(tx, days).await?;
        employees.retain(|employee| !settled.contains(&employee.id));
    }
    Ok(employees)
}

/// [`crew`], also with those whose settlement pays the month.
pub(crate) async fn crew_with_settled(
    tx: &mut TenantTx,
    run: &PayrollRun,
    only: Option<Uuid>,
) -> Result<Vec<PayrollEmployee>, AppError> {
    let (from, to) = (run.period_start.as_naive(), run.period_end.as_naive());
    let mut employees =
        people::payroll::employees_for_period(tx, run.legal_entity_id, from, to, only).await?;
    if employees.is_empty() {
        return Ok(employees);
    }
    let default = default_group(tx, run.legal_entity_id).await?;
    let ids: Vec<Uuid> = employees.iter().map(|employee| employee.id).collect();
    let groups = groups_at(tx, run.legal_entity_id, from, &ids, default).await?;
    employees.retain(|employee| groups.get(&employee.id) == Some(&run.pay_group_id));
    Ok(employees)
}

/// Where a new run goes.
#[derive(Debug, Clone, Copy)]
pub(crate) enum RunTarget {
    /// The default group of a legal entity (`POST /v1/payroll/runs`, `/v1/payroll/trial-runs`).
    Entity(Uuid),
    /// A chosen group (`POST /v1/payroll/pay-groups/{id}/runs`).
    Group(Uuid),
}

/// 403 unless the caller may open a run there: `payroll.run.manage`, or for a chosen group his role in it.
pub(crate) async fn may_open_run(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    target: RunTarget,
) -> Result<(), AppError> {
    match target {
        RunTarget::Entity(_) => caller.require(tx, RUN_MANAGE).await,
        RunTarget::Group(id) => group_rights::on_group(tx, caller, GroupRight::Prepare, id).await,
    }
}

/// (legal entity, group) of a new run: 400 `legal_entity_id` NOT_FOUND for an unknown legal entity, 404 for an
/// unknown group, 409 `pay_group_id` [`GROUP_OFF`].
pub(crate) async fn resolve(
    tx: &mut TenantTx,
    target: RunTarget,
) -> Result<(Uuid, Uuid), AppError> {
    match target {
        RunTarget::Entity(entity) => {
            if tenancy::legal_entities::payroll_header(tx, entity)
                .await?
                .is_none()
            {
                return Err(invalid("legal_entity_id", "NOT_FOUND"));
            }
            Ok((entity, default_group(tx, entity).await?))
        }
        RunTarget::Group(id) => {
            let group = find(tx, id).await?.ok_or_else(AppError::not_found)?;
            if !group.active {
                return Err(group_off());
            }
            Ok((group.legal_entity_id, group.id))
        }
    }
}

/// Needs `payroll.run.manage`. A new DRAFT run (or trial run) of the group: the rules of
/// [`crate::runs::create`] / [`crate::trial::create`] for the group's months; 404 unknown group; 409 `pay_group_id`
/// [`GROUP_OFF`]. Audited.
pub async fn create_run(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    group_id: Uuid,
    input: &PayGroupRunInput,
) -> Result<PayrollRun, AppError> {
    let target = RunTarget::Group(group_id);
    if input.is_trial {
        crate::trial::create_for(module, caller, meta, target, &input.month).await
    } else {
        crate::runs::create_for(module, caller, meta, target, &input.month).await
    }
}

/// Fills [`PayrollRun::pay_group`], [`PayrollRun::nobody_to_pay`] and the pay date of a run that is not locked.
pub(crate) async fn fill(tx: &mut TenantTx, runs: &mut [PayrollRun]) -> Result<(), AppError> {
    if runs.is_empty() {
        return Ok(());
    }
    let groups: Vec<Uuid> = runs
        .iter()
        .map(|run| run.pay_group_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    type Named = (Uuid, String, Option<String>, bool, Option<i16>);
    let named: Vec<Named> = sqlx::query_as(
        "SELECT id, name_ar, name_en, is_default, pay_day FROM payroll_pay_groups WHERE tenant_id = $1 AND id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&groups)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("name the pay groups of runs"))?;
    let pay_days: HashMap<Uuid, i32> = named
        .iter()
        .filter_map(|(id, .., pay_day)| Some((*id, i32::from((*pay_day)?))))
        .collect();
    let named: HashMap<Uuid, RunPayGroup> = named
        .into_iter()
        .map(|(id, name_ar, name_en, is_default, _)| {
            (
                id,
                RunPayGroup {
                    name_ar,
                    name_en,
                    is_default,
                },
            )
        })
        .collect();
    let calculated: Vec<Uuid> = runs
        .iter()
        .filter(|run| {
            matches!(
                run.status,
                RunStatus::Calculated
                    | RunStatus::Reviewed
                    | RunStatus::Approved
                    | RunStatus::Locked
            )
        })
        .map(|run| run.id)
        .collect();
    let nobody: HashSet<Uuid> = if calculated.is_empty() {
        HashSet::new()
    } else {
        sqlx::query_scalar::<_, Uuid>(
            "SELECT r FROM unnest($2::uuid[]) AS r WHERE NOT EXISTS ( \
               SELECT 1 FROM payroll_payslips p WHERE p.tenant_id = $1 AND p.run_id = r \
                 AND NOT EXISTS (SELECT 1 FROM payroll_run_exclusions x WHERE x.tenant_id = p.tenant_id \
                                 AND x.run_id = p.run_id AND x.employee_id = p.employee_id))",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(&calculated)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("find runs with nobody to pay"))?
        .into_iter()
        .collect()
    };
    for run in runs {
        run.pay_group = named.get(&run.pay_group_id).cloned();
        run.nobody_to_pay = nobody.contains(&run.id);
        if run.status != RunStatus::Locked {
            // What an earlier lock wrote ended with the reopening.
            run.payslips_shared_from = None;
            run.pay_date = pay_days
                .get(&run.pay_group_id)
                .and_then(|day| pay_date(run.period_start.as_naive(), *day))
                .map(CivilDate::from_naive);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_trimmed_and_limited() {
        assert_eq!(name("name_ar", "  رواتب  ").unwrap(), "رواتب");
        assert!(name("name_ar", "   ").is_err());
        assert!(name("name_ar", &"ا".repeat(100)).is_ok());
        assert!(name("name_ar", &"ا".repeat(101)).is_err());
    }

    #[test]
    fn months_print_as_year_and_month() {
        assert_eq!(
            month_of(NaiveDate::from_ymd_opt(2027, 2, 1).unwrap()),
            "2027-02"
        );
    }
}
