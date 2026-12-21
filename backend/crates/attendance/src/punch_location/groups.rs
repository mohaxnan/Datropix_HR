//! Location groups (T-0242): a named list of work locations a LOCATION_GROUP policy names. With `separate_in_out` the
//! group has one list for check-in and another for check-out; otherwise one list serves both. Changes need
//! `time.shift.manage` (company-wide) and are audited (ids and names only); reading needs a company-wide
//! `time.attendance.read`. A group a policy names is not deleted (409 IN_USE).

use std::collections::HashSet;

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::TenantTx;
use kernel::{AppError, ErrorCode, FieldError, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use super::PunchSide;
use crate::policies::TimePolicyKind;
use crate::policies::manage::lock_kind;
use crate::{ATTENDANCE_READ, Attendance, SHIFT_MANAGE, field_error, query_failed};

pub const GROUP_CREATE: Action = Action::new("time.punch_location_group.create");
pub const GROUP_UPDATE: Action = Action::new("time.punch_location_group.update");
pub const GROUP_DELETE: Action = Action::new("time.punch_location_group.delete");
const ENTITY_TYPE: &str = "time_punch_location_group";
/// Groups a company can have.
pub const MAX_GROUPS: i64 = 200;
/// Locations in one list of a group.
pub const MAX_LOCATIONS: usize = 500;

// --- shapes ---------------------------------------------------------------------------------------

/// A named list of work locations for location policies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PunchLocationGroup {
    pub id: Uuid,
    pub name_ar: String,
    pub name_en: String,
    /// One list for check-in and another for check-out.
    pub separate_in_out: bool,
    /// The one list (empty with `separate_in_out`).
    pub location_ids: Vec<Uuid>,
    /// Check-in places (empty without `separate_in_out`).
    pub check_in_location_ids: Vec<Uuid>,
    /// Check-out places (empty without `separate_in_out`).
    pub check_out_location_ids: Vec<Uuid>,
    /// Location policies that name it; it cannot be deleted while one does.
    pub policy_count: i64,
    /// Send it back as `expected_version` to change or delete it.
    pub version: i32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PunchLocationGroupList {
    /// By Arabic name.
    pub items: Vec<PunchLocationGroup>,
}

/// A new group, or the whole of a changed one. Locations of this company, any status (an archived one never
/// matches a punch).
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PunchLocationGroupInput {
    /// 1–100 characters, unique in the company.
    pub name_ar: String,
    /// 1–100 characters, unique in the company.
    pub name_en: String,
    pub separate_in_out: bool,
    /// Without `separate_in_out`: 1–500 locations; with it: absent or empty.
    #[serde(default)]
    pub location_ids: Vec<Uuid>,
    /// With `separate_in_out`: 1–500 locations; without it: absent or empty.
    #[serde(default)]
    pub check_in_location_ids: Vec<Uuid>,
    /// With `separate_in_out`: 1–500 locations; without it: absent or empty.
    #[serde(default)]
    pub check_out_location_ids: Vec<Uuid>,
    /// Required to change: the `version` you read. Ignored on create.
    #[serde(default)]
    pub expected_version: Option<i32>,
}

// --- checks ---------------------------------------------------------------------------------------

#[derive(Debug, PartialEq, Eq)]
struct Normalized {
    name_ar: String,
    name_en: String,
    separate_in_out: bool,
    items: Vec<(Uuid, PunchSide)>,
}

fn distinct(ids: &[Uuid]) -> Vec<Uuid> {
    let mut seen = HashSet::new();
    ids.iter().copied().filter(|id| seen.insert(*id)).collect()
}

fn checked_name(field: &str, value: &str, problems: &mut Vec<FieldError>) -> String {
    let value = value.trim().to_owned();
    if !(1..=100).contains(&value.chars().count()) {
        problems.push(field_error(field, "INVALID_LENGTH"));
    }
    value
}

fn normalize(input: &PunchLocationGroupInput) -> Result<Normalized, AppError> {
    let mut problems: Vec<FieldError> = Vec::new();
    let name_ar = checked_name("name_ar", &input.name_ar, &mut problems);
    let name_en = checked_name("name_en", &input.name_en, &mut problems);
    let lists = [
        (
            "location_ids",
            &input.location_ids,
            !input.separate_in_out,
            PunchSide::Both,
        ),
        (
            "check_in_location_ids",
            &input.check_in_location_ids,
            input.separate_in_out,
            PunchSide::In,
        ),
        (
            "check_out_location_ids",
            &input.check_out_location_ids,
            input.separate_in_out,
            PunchSide::Out,
        ),
    ];
    let mut items = Vec::new();
    for (field, ids, used, side) in lists {
        let ids = distinct(ids);
        match (used, ids.is_empty()) {
            (true, true) => problems.push(field_error(field, "REQUIRED")),
            (false, false) => problems.push(field_error(field, "NOT_ALLOWED")),
            _ => {}
        }
        if ids.len() > MAX_LOCATIONS {
            problems.push(field_error(field, "TOO_MANY"));
        }
        if used {
            items.extend(ids.into_iter().map(|id| (id, side)));
        }
    }
    if problems.is_empty() {
        Ok(Normalized {
            name_ar,
            name_en,
            separate_in_out: input.separate_in_out,
            items,
        })
    } else {
        Err(AppError::validation(problems))
    }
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
        "This location group was changed since you read it. Read it again.",
    )
}

// --- reads ----------------------------------------------------------------------------------------

async fn read(tx: &mut TenantTx, id: Option<Uuid>) -> Result<Vec<PunchLocationGroup>, AppError> {
    let rows = sqlx::query(
        "SELECT g.id, g.name_ar, g.name_en, g.separate_in_out, g.version, g.created_at, g.updated_at, \
           coalesce(array_agg(i.work_location_id ORDER BY i.work_location_id) FILTER (WHERE i.side = 'BOTH'), '{}') \
             AS both_ids, \
           coalesce(array_agg(i.work_location_id ORDER BY i.work_location_id) FILTER (WHERE i.side = 'IN'), '{}') \
             AS in_ids, \
           coalesce(array_agg(i.work_location_id ORDER BY i.work_location_id) FILTER (WHERE i.side = 'OUT'), '{}') \
             AS out_ids, \
           (SELECT count(*) FROM time_policies p WHERE p.tenant_id = g.tenant_id AND p.kind = 'PUNCH_LOCATION' \
              AND p.rules ->> 'location_group_id' = g.id::text) AS policy_count \
         FROM time_punch_location_groups g \
         LEFT JOIN time_punch_location_group_items i ON i.tenant_id = g.tenant_id AND i.group_id = g.id \
         WHERE g.tenant_id = $1 AND ($2::uuid IS NULL OR g.id = $2) \
         GROUP BY g.id ORDER BY g.name_ar, g.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read punch location groups"))?;
    rows.iter()
        .map(to_group)
        .collect::<Result<_, _>>()
        .map_err(query_failed("read punch location group"))
}

fn to_group(row: &sqlx::postgres::PgRow) -> Result<PunchLocationGroup, sqlx::Error> {
    Ok(PunchLocationGroup {
        id: row.try_get("id")?,
        name_ar: row.try_get("name_ar")?,
        name_en: row.try_get("name_en")?,
        separate_in_out: row.try_get("separate_in_out")?,
        location_ids: row.try_get("both_ids")?,
        check_in_location_ids: row.try_get("in_ids")?,
        check_out_location_ids: row.try_get("out_ids")?,
        policy_count: row.try_get("policy_count")?,
        version: row.try_get("version")?,
        created_at: Timestamp::from_datetime(row.try_get("created_at")?),
        updated_at: Timestamp::from_datetime(row.try_get("updated_at")?),
    })
}

async fn find(tx: &mut TenantTx, id: Uuid) -> Result<PunchLocationGroup, AppError> {
    read(tx, Some(id))
        .await?
        .pop()
        .ok_or_else(AppError::not_found)
}

/// The locations of a group with the direction each serves; empty for an unknown group.
pub(crate) async fn items_of(
    tx: &mut TenantTx,
    group: Uuid,
) -> Result<Vec<(Uuid, PunchSide)>, AppError> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT work_location_id, side FROM time_punch_location_group_items \
         WHERE tenant_id = $1 AND group_id = $2 ORDER BY work_location_id, side",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(group)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read punch location group items"))?;
    rows.into_iter()
        .map(|(location, side)| {
            PunchSide::from_db(&side)
                .map(|side| (location, side))
                .ok_or_else(AppError::internal)
        })
        .collect()
}

/// The group is one of this company's.
pub(crate) async fn exists(tx: &mut TenantTx, group: Uuid) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM time_punch_location_groups WHERE tenant_id = $1 AND id = $2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(group)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find punch location group"))
}

// --- writes ---------------------------------------------------------------------------------------

async fn check_locations(tx: &mut TenantTx, n: &Normalized) -> Result<(), AppError> {
    let ids: Vec<Uuid> = n.items.iter().map(|(id, _)| *id).collect();
    let known: HashSet<Uuid> = people::fences::known_locations(tx, &ids)
        .await?
        .into_iter()
        .collect();
    let mut problems = Vec::new();
    for (side, field) in [
        (PunchSide::Both, "location_ids"),
        (PunchSide::In, "check_in_location_ids"),
        (PunchSide::Out, "check_out_location_ids"),
    ] {
        if n.items
            .iter()
            .any(|(id, s)| *s == side && !known.contains(id))
        {
            problems.push(field_error(field, "UNKNOWN_ID"));
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(AppError::validation(problems))
    }
}

/// 409 `name_ar` / `name_en` NAME_TAKEN when another group has the name (without case and outer spaces).
async fn check_names(
    tx: &mut TenantTx,
    n: &Normalized,
    except: Option<Uuid>,
) -> Result<(), AppError> {
    let (arabic, english): (bool, bool) = sqlx::query_as(
        "SELECT coalesce(bool_or(lower(btrim(name_ar)) = lower($2)), false), \
                coalesce(bool_or(lower(btrim(name_en)) = lower($3)), false) \
         FROM time_punch_location_groups WHERE tenant_id = $1 AND ($4::uuid IS NULL OR id <> $4)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&n.name_ar)
    .bind(&n.name_en)
    .bind(except)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check punch location group names"))?;
    let message = "Another location group has this name.";
    match (arabic, english) {
        (true, _) => Err(conflict("name_ar", "NAME_TAKEN", message)),
        (_, true) => Err(conflict("name_en", "NAME_TAKEN", message)),
        _ => Ok(()),
    }
}

async fn write_items(tx: &mut TenantTx, id: Uuid, n: &Normalized) -> Result<(), AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    sqlx::query(
        "DELETE FROM time_punch_location_group_items WHERE tenant_id = $1 AND group_id = $2",
    )
    .bind(tenant)
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("clear punch location group items"))?;
    let locations: Vec<Uuid> = n.items.iter().map(|(id, _)| *id).collect();
    let sides: Vec<&str> = n.items.iter().map(|(_, side)| side.db_value()).collect();
    sqlx::query(
        "INSERT INTO time_punch_location_group_items (tenant_id, group_id, work_location_id, side) \
         SELECT $1, $2, item.location, item.side FROM unnest($3::uuid[], $4::text[]) AS item(location, side)",
    )
    .bind(tenant)
    .bind(id)
    .bind(&locations)
    .bind(&sides)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("write punch location group items"))?;
    Ok(())
}

fn audit_of(group: &PunchLocationGroup) -> Value {
    json!({
        "name_ar": group.name_ar, "name_en": group.name_en, "separate_in_out": group.separate_in_out,
        "location_ids": group.location_ids, "check_in_location_ids": group.check_in_location_ids,
        "check_out_location_ids": group.check_out_location_ids,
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

/// Needs a company-wide `time.attendance.read`.
pub async fn list(
    module: &Attendance,
    caller: &Caller<'_>,
) -> Result<PunchLocationGroupList, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, ATTENDANCE_READ).await?;
    let items = read(&mut tx, None).await?;
    tx.commit().await?;
    Ok(PunchLocationGroupList { items })
}

/// Needs a company-wide `time.attendance.read`. 404 unknown.
pub async fn get(
    module: &Attendance,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<PunchLocationGroup, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, ATTENDANCE_READ).await?;
    let group = find(&mut tx, id).await?;
    tx.commit().await?;
    Ok(group)
}

/// Needs `time.shift.manage` (company-wide). 400 names INVALID_LENGTH; a list REQUIRED / NOT_ALLOWED / TOO_MANY /
/// UNKNOWN_ID; 409 a name NAME_TAKEN, `name_ar` TOO_MANY (200 groups). Audited.
pub async fn create(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &PunchLocationGroupInput,
) -> Result<PunchLocationGroup, AppError> {
    let n = normalize(input)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SHIFT_MANAGE).await?;
    lock_kind(&mut tx, TimePolicyKind::PunchLocation).await?;
    check_locations(&mut tx, &n).await?;
    check_names(&mut tx, &n, None).await?;
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM time_punch_location_groups WHERE tenant_id = $1")
            .bind(tx.tenant().tenant_id.as_uuid())
            .fetch_one(&mut *tx)
            .await
            .map_err(query_failed("count punch location groups"))?;
    if count >= MAX_GROUPS {
        return Err(conflict(
            "name_ar",
            "TOO_MANY",
            "The company has as many location groups as allowed.",
        ));
    }
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO time_punch_location_groups (tenant_id, name_ar, name_en, separate_in_out) \
         VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&n.name_ar)
    .bind(&n.name_en)
    .bind(n.separate_in_out)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("insert punch location group"))?;
    write_items(&mut tx, id, &n).await?;
    let created = find(&mut tx, id).await?;
    let values = (None, Some(audit_of(&created)));
    record(&mut tx, caller, meta, (GROUP_CREATE, id), values).await?;
    tx.commit().await?;
    Ok(created)
}

/// Needs `time.shift.manage` (company-wide). Replaces names and lists; a policy that names the group reads the new
/// lists from the next punch on. The refusals of create, and 400 `expected_version` REQUIRED; 404 unknown; 409
/// `expected_version` STALE_VERSION. Audited with before / after.
pub async fn update(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &PunchLocationGroupInput,
) -> Result<PunchLocationGroup, AppError> {
    let n = normalize(input)?;
    let Some(expected) = input.expected_version else {
        return Err(crate::invalid("expected_version", "REQUIRED"));
    };
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SHIFT_MANAGE).await?;
    lock_kind(&mut tx, TimePolicyKind::PunchLocation).await?;
    let before = find(&mut tx, id).await?;
    if before.version != expected {
        return Err(stale());
    }
    check_locations(&mut tx, &n).await?;
    check_names(&mut tx, &n, Some(id)).await?;
    write_items(&mut tx, id, &n).await?;
    sqlx::query(
        "UPDATE time_punch_location_groups SET name_ar = $3, name_en = $4, separate_in_out = $5, \
           version = version + 1 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(&n.name_ar)
    .bind(&n.name_en)
    .bind(n.separate_in_out)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("update punch location group"))?;
    let after = find(&mut tx, id).await?;
    let change = (Some(audit_of(&before)), Some(audit_of(&after)));
    record(&mut tx, caller, meta, (GROUP_UPDATE, id), change).await?;
    tx.commit().await?;
    Ok(after)
}

/// Needs `time.shift.manage` (company-wide). 404 unknown; 409 `expected_version` STALE_VERSION; 409 `id` IN_USE while
/// a location policy names it. Audited.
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
    // Policies that name a group are written under this lock too: none can start naming it meanwhile.
    lock_kind(&mut tx, TimePolicyKind::PunchLocation).await?;
    let before = find(&mut tx, id).await?;
    if before.version != expected_version {
        return Err(stale());
    }
    if before.policy_count > 0 {
        return Err(conflict(
            "id",
            "IN_USE",
            "A location policy names this group.",
        ));
    }
    sqlx::query("DELETE FROM time_punch_location_groups WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("delete punch location group"))?;
    let values = (Some(audit_of(&before)), None);
    record(&mut tx, caller, meta, (GROUP_DELETE, id), values).await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(separate: bool) -> PunchLocationGroupInput {
        PunchLocationGroupInput {
            name_ar: " مواقع الرياض ".into(),
            name_en: "Riyadh sites".into(),
            separate_in_out: separate,
            location_ids: Vec::new(),
            check_in_location_ids: Vec::new(),
            check_out_location_ids: Vec::new(),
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
    fn one_list_serves_both_directions_and_two_lists_serve_one_each() {
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let mut one = input(false);
        one.location_ids = vec![a, b, a];
        let n = normalize(&one).unwrap();
        assert_eq!(n.name_ar, "مواقع الرياض");
        assert_eq!(n.items, [(a, PunchSide::Both), (b, PunchSide::Both)]);

        let mut two = input(true);
        two.check_in_location_ids = vec![a];
        two.check_out_location_ids = vec![a, b];
        assert_eq!(
            normalize(&two).unwrap().items,
            [(a, PunchSide::In), (a, PunchSide::Out), (b, PunchSide::Out)]
        );
    }

    #[test]
    fn the_lists_must_fit_the_switch() {
        let a = Uuid::from_u128(1);
        let mut one = input(false);
        one.check_in_location_ids = vec![a];
        assert_eq!(
            codes(&normalize(&one).unwrap_err()),
            [
                ("location_ids", "REQUIRED"),
                ("check_in_location_ids", "NOT_ALLOWED")
            ]
        );
        let mut two = input(true);
        two.location_ids = vec![a];
        two.check_in_location_ids = vec![a];
        two.name_en = String::new();
        assert_eq!(
            codes(&normalize(&two).unwrap_err()),
            [
                ("name_en", "INVALID_LENGTH"),
                ("location_ids", "NOT_ALLOWED"),
                ("check_out_location_ids", "REQUIRED"),
            ]
        );
    }
}
