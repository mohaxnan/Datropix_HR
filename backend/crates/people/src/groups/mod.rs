//! Employee groups that keep their members up to date by themselves (card T-0172).
//!
//! HR defines a group once ("warehouse staff in Jeddah past probation") and uses it wherever a
//! setting asks "who". A DYNAMIC group follows its rule sets ([`rules`]); a STATIC group is a named
//! list. Membership is computed on read by THE resolver ([`resolve`]); where a group is used is
//! read from THE registry ([`uses`]); a group in use is not deleted.
//!
//! Rights: the definitions (list, read, uses) need `people.employee.read` for the whole company,
//! changes `people.employee.write` for the whole company (a group is company configuration, like
//! org units). The members list and the live preview need `people.employee.read` at any scope and
//! show only the people the caller may read (`limited` says so): a group never widens what a
//! person may read. Every change names the version the person saw (409 STALE_VERSION) and is
//! audited with ids and codes only.
//!
//! A condition on a PERSONAL company field (T-0240) follows the personal-data right: without
//! `people.personal.read` the caller cannot save or preview a group on it, nor list its members
//! (403), and its member count reads null.
//!
//! Managers (T-0240): one main manager plus up to ten extra ones. They are stored only: no
//! approver is assumed; they matter where a workflow step or a role scope names them.

pub mod resolve;
pub mod rules;
pub mod uses;

use std::collections::{HashMap, HashSet};

use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::TenantTx;
use kernel::{AppError, EmployeeRef, ErrorCode, FieldError};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use self::resolve::{Definition, Needs};
use self::rules::{GroupConditionField, GroupRules, NamedMode, Why};
use self::uses::GroupUse;
use crate::common::{Check, db_text, field_error, query_failed, today, write_failed};
use crate::custom_fields::{self, CustomFieldCategory, Rights};
use crate::insights::{EmployeeScope, employee_refs, scope_of};
use crate::{Ctx, EMPLOYEE_READ, EMPLOYEE_WRITE};

pub const GROUP_CREATE: Action = Action::new("people.group.create");
pub const GROUP_UPDATE: Action = Action::new("people.group.update");
pub const GROUP_DELETE: Action = Action::new("people.group.delete");

/// People named in one group.
const MAX_PEOPLE: usize = 500;
/// Extra managers of one group (beside the main one).
const MAX_EXTRA_MANAGERS: usize = 10;
/// Members listed in one answer (the total is exact).
const MAX_MEMBERS_SHOWN: usize = 1000;
/// Constraint-name fragment → API field.
const FIELDS: &[(&str, &str)] = &[
    ("name_ar", "name_ar"),
    ("name_en", "name_en"),
    ("manager_employee", "manager_employee_id"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum GroupKind {
    /// Members follow the rule sets (plus people named in the group).
    Dynamic,
    /// Members are the people added by name; no rule sets.
    Static,
}

db_text!(GroupKind {
    Dynamic => "DYNAMIC",
    Static => "STATIC",
});

/// A person named in a group (input).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct NamedPersonInput {
    /// An employee of this company.
    pub employee_id: Uuid,
    /// INCLUDE adds him; EXCLUDE leaves him out whatever else holds (not in a STATIC group).
    pub mode: NamedMode,
}

/// Whom a group holds: what the live preview evaluates and what a group stores.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct GroupMembershipInput {
    pub kind: GroupKind,
    /// Empty for a STATIC group.
    #[serde(default)]
    pub rules: GroupRules,
    /// People added or left out by name (≤ 500, each once).
    #[serde(default)]
    pub people: Vec<NamedPersonInput>,
}

/// The writable fields of a group (create and full replace).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct GroupInput {
    /// 1–200 characters; unique in the company.
    pub name_ar: String,
    /// 1–200 characters; unique in the company.
    pub name_en: String,
    /// 1–1000 characters.
    #[serde(default)]
    pub description: Option<String>,
    pub kind: GroupKind,
    /// Empty for a STATIC group.
    #[serde(default)]
    pub rules: GroupRules,
    /// People added or left out by name (≤ 500, each once).
    #[serde(default)]
    pub people: Vec<NamedPersonInput>,
    /// The main manager of the group: an ACTIVE employee of this company; null = none.
    #[serde(default)]
    pub manager_employee_id: Option<Uuid>,
    /// Extra managers beside the main one (≤ 10 ACTIVE employees of this company, each once, never
    /// the main manager; only with a main manager).
    #[serde(default)]
    pub extra_manager_ids: Vec<Uuid>,
}

/// A person named in a group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct NamedPerson {
    pub employee: EmployeeRef,
    pub mode: NamedMode,
}

/// A group with its rules, its named people and how many members it has today.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Group {
    pub id: Uuid,
    pub name_ar: String,
    pub name_en: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub description: Option<String>,
    pub kind: GroupKind,
    pub rules: GroupRules,
    pub people: Vec<NamedPerson>,
    /// The main manager.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub manager: Option<EmployeeRef>,
    /// Extra managers beside the main one, by employee code.
    pub extra_managers: Vec<EmployeeRef>,
    /// Members today. 0 = the group applies to nobody (the screen warns). Null = a condition reads
    /// a PERSONAL company field and the caller lacks `people.personal.read`.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub member_count: Option<i64>,
    /// +1 on every change; a change or a delete names the version the person saw.
    pub version: i32,
}

/// A group in the list (without its rules and named people).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct GroupSummary {
    pub id: Uuid,
    pub name_ar: String,
    pub name_en: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub description: Option<String>,
    pub kind: GroupKind,
    /// The main manager.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub manager: Option<EmployeeRef>,
    /// Extra managers beside the main one, by employee code.
    pub extra_managers: Vec<EmployeeRef>,
    /// Members today; null as in [`Group::member_count`].
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub member_count: Option<i64>,
    pub version: i32,
}

/// Every group of the company, by Arabic name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct GroupList {
    pub items: Vec<GroupSummary>,
}

/// Why a person is a member.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MemberReason {
    /// Added by name.
    Named,
    /// An include rule set holds (`rule_set` = its index, from 0).
    RuleSet,
}

/// One member and why he is in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct GroupMember {
    pub employee: EmployeeRef,
    pub reason: MemberReason,
    /// RULE_SET: the index (from 0) of the first include rule set that holds; null for NAMED.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub rule_set: Option<i32>,
}

/// The members of a group today, oldest hire first (at most 1000 listed).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct GroupMembers {
    pub items: Vec<GroupMember>,
    /// Every member the caller may read (may be more than listed).
    pub total: i64,
    /// True when the caller may read only some employees: members he may not read are left out.
    pub limited: bool,
}

/// Where a group is used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct GroupUses {
    pub items: Vec<GroupUse>,
}

/// Needs `people.employee.read` for the whole company.
pub async fn list(ctx: &Ctx<'_>) -> Result<GroupList, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_READ).await?;
    let rows = read_rows(&mut tx, None).await?;
    let ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
    let today = today(&mut tx).await?;
    let members = resolve::resolve(&mut tx, &ids, None, today).await?;
    let managers = Managers::of(&mut tx, &rows).await?;
    let hidden = hidden_counts(&mut tx, ctx, &rows).await?;
    tx.commit().await?;
    let items = rows
        .into_iter()
        .map(|row| GroupSummary {
            member_count: (!hidden.contains(&row.id))
                .then(|| count(members.get(&row.id).map(Vec::len))),
            manager: managers.main(&row),
            extra_managers: managers.extra(row.id),
            id: row.id,
            name_ar: row.name_ar,
            name_en: row.name_en,
            description: row.description,
            kind: row.kind,
            version: row.version,
        })
        .collect();
    Ok(GroupList { items })
}

/// Needs `people.employee.read` for the whole company. 404 unknown (also another company's) group.
pub async fn get(ctx: &Ctx<'_>, id: Uuid) -> Result<Group, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_READ).await?;
    let group = find(&mut tx, ctx, id).await?;
    tx.commit().await?;
    Ok(group)
}

/// Needs `people.employee.write` for the whole company. 400 on the shape (field paths such as
/// `rules.include[0].conditions[1].ids`), NOT_FOUND for an id that is not of this company, INACTIVE
/// manager, NOT_ALLOWED rules or EXCLUDE in a STATIC group; 403 for a condition on a PERSONAL
/// field without `people.personal.read`; 409 DUPLICATE `name_ar` / `name_en`. Audited.
pub async fn create(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    input: &GroupInput,
) -> Result<Group, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    may_use_fields(&mut tx, ctx, &input.rules).await?;
    let input = checked(&mut tx, input).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO employee_groups (tenant_id, name_ar, name_en, description, kind, rules, manager_employee_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&input.name_ar)
    .bind(&input.name_en)
    .bind(&input.description)
    .bind(input.kind.db_value())
    .bind(rules_json(&input.rules)?)
    .bind(input.manager_employee_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(write_failed("create employee group", FIELDS))?;
    store_people(&mut tx, id, &input.people).await?;
    store_extra_managers(&mut tx, id, &input.extra_manager_ids).await?;
    record(
        &mut tx,
        ctx,
        meta,
        GROUP_CREATE,
        id,
        (None, Some(snapshot(&input))),
    )
    .await?;
    let after = find(&mut tx, ctx, id).await?;
    tx.commit().await?;
    Ok(after)
}

/// Replaces every field. Needs `people.employee.write` for the whole company. 404 unknown group;
/// 409 `expected_version` STALE_VERSION; otherwise as [`create`]. The same values again change
/// nothing (no new version, no audit row).
pub async fn update(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    id: Uuid,
    expected_version: i32,
    input: &GroupInput,
) -> Result<Group, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    lock_version(&mut tx, id, expected_version).await?;
    may_use_fields(&mut tx, ctx, &input.rules).await?;
    let input = checked(&mut tx, input).await?;
    let before = stored_input(&mut tx, id).await?;
    if snapshot(&before) != snapshot(&input) {
        sqlx::query(
            "UPDATE employee_groups SET name_ar = $3, name_en = $4, description = $5, kind = $6, rules = $7, \
               manager_employee_id = $8, version = version + 1 \
             WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .bind(&input.name_ar)
        .bind(&input.name_en)
        .bind(&input.description)
        .bind(input.kind.db_value())
        .bind(rules_json(&input.rules)?)
        .bind(input.manager_employee_id)
        .execute(&mut *tx)
        .await
        .map_err(write_failed("update employee group", FIELDS))?;
        sqlx::query("DELETE FROM employee_group_people WHERE tenant_id = $1 AND group_id = $2")
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(query_failed("clear group people"))?;
        store_people(&mut tx, id, &input.people).await?;
        sqlx::query("DELETE FROM employee_group_managers WHERE tenant_id = $1 AND group_id = $2")
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(query_failed("clear group managers"))?;
        store_extra_managers(&mut tx, id, &input.extra_manager_ids).await?;
        let values = (Some(snapshot(&before)), Some(snapshot(&input)));
        record(&mut tx, ctx, meta, GROUP_UPDATE, id, values).await?;
    }
    let after = find(&mut tx, ctx, id).await?;
    tx.commit().await?;
    Ok(after)
}

/// Needs `people.employee.write` for the whole company. 404 unknown group; 409 `expected_version`
/// STALE_VERSION; 409 `id` IN_USE while any setting names the group (read them at `/uses`).
/// Audited.
pub async fn delete(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    id: Uuid,
    expected_version: i32,
) -> Result<(), AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    lock_version(&mut tx, id, expected_version).await?;
    if !uses::uses_of(&mut tx, id).await?.is_empty() {
        return Err(AppError {
            code: ErrorCode::Conflict,
            message: "This group is still used. Remove it where it is used first.".to_owned(),
            details: vec![field_error("id", "IN_USE")],
        });
    }
    let before = stored_input(&mut tx, id).await?;
    sqlx::query("DELETE FROM employee_groups WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(write_failed("delete employee group", &[]))?;
    record(
        &mut tx,
        ctx,
        meta,
        GROUP_DELETE,
        id,
        (Some(snapshot(&before)), None),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Where the group is used. Needs `people.employee.read` for the whole company. 404 unknown group.
pub async fn list_uses(ctx: &Ctx<'_>, id: Uuid) -> Result<GroupUses, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_READ).await?;
    read_rows(&mut tx, Some(id))
        .await?
        .pop()
        .ok_or_else(AppError::not_found)?;
    let items = uses::uses_of(&mut tx, id).await?;
    tx.commit().await?;
    Ok(GroupUses { items })
}

/// The members of a saved group today, with why. Needs `people.employee.read` at any scope; only
/// the people the caller may read are listed (`limited`). 404 unknown group; 403 for a group on a
/// PERSONAL field without `people.personal.read`.
pub async fn members(ctx: &Ctx<'_>, id: Uuid) -> Result<GroupMembers, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    let scope = reader_scope(&mut tx, ctx).await?;
    let definition = resolve::definitions(&mut tx, &[id])
        .await?
        .remove(&id)
        .ok_or_else(AppError::not_found)?;
    may_use_fields(&mut tx, ctx, &definition.rules).await?;
    let members = shown_members(&mut tx, &scope, &definition).await?;
    tx.commit().await?;
    Ok(members)
}

/// Live preview of an unsaved definition: who would be a member today, and why. Needs
/// `people.employee.read` at any scope; only the people the caller may read are listed
/// (`limited`). 400 as [`create`] for the rules and the named people; 403 for a condition on a
/// PERSONAL field without `people.personal.read`.
pub async fn preview(
    ctx: &Ctx<'_>,
    input: &GroupMembershipInput,
) -> Result<GroupMembers, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    let scope = reader_scope(&mut tx, ctx).await?;
    may_use_fields(&mut tx, ctx, &input.rules).await?;
    let mut problems = membership_problems(input.kind, &input.rules, &input.people);
    problems.extend(reference_problems(&mut tx, &input.rules, &input.people).await?);
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    let definition = Definition {
        rules: input.rules.clone(),
        named: input
            .people
            .iter()
            .map(|person| (person.employee_id, person.mode))
            .collect(),
    };
    let members = shown_members(&mut tx, &scope, &definition).await?;
    tx.commit().await?;
    Ok(members)
}

/// Locks the group row (FOR SHARE) of each of `groups` that exists: a setting that names a group
/// is saved under this lock, so [`delete`] (FOR UPDATE) waits for it and then sees the new use.
pub async fn lock_shared(tx: &mut TenantTx, groups: &[Uuid]) -> Result<HashSet<Uuid>, AppError> {
    if groups.is_empty() {
        return Ok(HashSet::new());
    }
    let found: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM employee_groups WHERE tenant_id = $1 AND id = ANY($2) FOR SHARE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(groups)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("lock employee groups"))?;
    Ok(found.into_iter().collect())
}

// --- reading --------------------------------------------------------------------------------------

struct GroupRow {
    id: Uuid,
    name_ar: String,
    name_en: String,
    description: Option<String>,
    kind: GroupKind,
    rules: GroupRules,
    manager_employee_id: Option<Uuid>,
    version: i32,
}

async fn read_rows(tx: &mut TenantTx, id: Option<Uuid>) -> Result<Vec<GroupRow>, AppError> {
    let rows = sqlx::query(
        "SELECT id, name_ar, name_en, description, kind, rules, manager_employee_id, version \
         FROM employee_groups WHERE tenant_id = $1 AND ($2::uuid IS NULL OR id = $2) \
         ORDER BY name_ar, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read employee groups"))?;
    rows.iter()
        .map(|row| -> Result<GroupRow, sqlx::Error> {
            let kind: String = row.try_get("kind")?;
            let rules: serde_json::Value = row.try_get("rules")?;
            Ok(GroupRow {
                id: row.try_get("id")?,
                name_ar: row.try_get("name_ar")?,
                name_en: row.try_get("name_en")?,
                description: row.try_get("description")?,
                kind: GroupKind::from_db(&kind)?,
                rules: serde_json::from_value(rules)
                    .map_err(|error| sqlx::Error::Decode(Box::new(error)))?,
                manager_employee_id: row.try_get("manager_employee_id")?,
                version: row.try_get("version")?,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(query_failed("read employee group"))
}

/// (employee, mode) of the people named in the group, by employee code.
async fn named_people(tx: &mut TenantTx, id: Uuid) -> Result<Vec<(Uuid, NamedMode)>, AppError> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT p.employee_id, p.mode FROM employee_group_people p \
         JOIN employees e ON e.tenant_id = p.tenant_id AND e.id = p.employee_id \
         WHERE p.tenant_id = $1 AND p.group_id = $2 ORDER BY e.employee_code",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read group people"))?;
    rows.into_iter()
        .map(
            |(employee, mode)| -> Result<(Uuid, NamedMode), sqlx::Error> {
                Ok((employee, NamedMode::from_db(&mode)?))
            },
        )
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(query_failed("read group person"))
}

async fn find(tx: &mut TenantTx, ctx: &Ctx<'_>, id: Uuid) -> Result<Group, AppError> {
    let row = read_rows(tx, Some(id))
        .await?
        .pop()
        .ok_or_else(AppError::not_found)?;
    let named = named_people(tx, id).await?;
    let ids: Vec<Uuid> = named.iter().map(|(employee, _)| *employee).collect();
    let refs: HashMap<Uuid, EmployeeRef> = employee_refs(tx, &ids)
        .await?
        .into_iter()
        .map(|employee| (employee.id, employee))
        .collect();
    let people = named
        .into_iter()
        .filter_map(|(employee, mode)| {
            refs.get(&employee).map(|employee| NamedPerson {
                employee: employee.clone(),
                mode,
            })
        })
        .collect();
    let rows = std::slice::from_ref(&row);
    let managers = Managers::of(tx, rows).await?;
    let hidden = hidden_counts(tx, ctx, rows).await?;
    let today = today(tx).await?;
    let members = resolve::resolve(tx, &[id], None, today).await?;
    Ok(Group {
        member_count: (!hidden.contains(&id)).then(|| count(members.get(&id).map(Vec::len))),
        manager: managers.main(&row),
        extra_managers: managers.extra(id),
        people,
        id: row.id,
        name_ar: row.name_ar,
        name_en: row.name_en,
        description: row.description,
        kind: row.kind,
        rules: row.rules,
        version: row.version,
    })
}

/// The stored group as the input that would write it (for the "changed?" test and the audit).
async fn stored_input(tx: &mut TenantTx, id: Uuid) -> Result<GroupInput, AppError> {
    let row = read_rows(tx, Some(id))
        .await?
        .pop()
        .ok_or_else(AppError::not_found)?;
    let people = named_people(tx, id)
        .await?
        .into_iter()
        .map(|(employee_id, mode)| NamedPersonInput { employee_id, mode })
        .collect();
    let extra_manager_ids = extra_managers(tx, &[id])
        .await?
        .into_iter()
        .map(|(_, employee)| employee)
        .collect();
    Ok(GroupInput {
        name_ar: row.name_ar,
        name_en: row.name_en,
        description: row.description,
        kind: row.kind,
        rules: row.rules,
        people,
        manager_employee_id: row.manager_employee_id,
        extra_manager_ids,
    })
}

/// (group, employee) of the extra managers of `groups`, by employee code.
async fn extra_managers(tx: &mut TenantTx, groups: &[Uuid]) -> Result<Vec<(Uuid, Uuid)>, AppError> {
    sqlx::query_as(
        "SELECT m.group_id, m.employee_id FROM employee_group_managers m \
         JOIN employees e ON e.tenant_id = m.tenant_id AND e.id = m.employee_id \
         WHERE m.tenant_id = $1 AND m.group_id = ANY($2) ORDER BY e.employee_code, e.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(groups)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read group managers"))
}

/// The main and extra managers of some groups, as references.
struct Managers {
    refs: HashMap<Uuid, EmployeeRef>,
    extra: HashMap<Uuid, Vec<Uuid>>,
}

impl Managers {
    async fn of(tx: &mut TenantTx, rows: &[GroupRow]) -> Result<Managers, AppError> {
        let groups: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
        let mut extra: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
        for (group, employee) in extra_managers(tx, &groups).await? {
            extra.entry(group).or_default().push(employee);
        }
        let mut ids: Vec<Uuid> = rows
            .iter()
            .filter_map(|row| row.manager_employee_id)
            .collect();
        ids.extend(extra.values().flatten());
        let refs = employee_refs(tx, &ids)
            .await?
            .into_iter()
            .map(|employee| (employee.id, employee))
            .collect();
        Ok(Managers { refs, extra })
    }

    fn main(&self, row: &GroupRow) -> Option<EmployeeRef> {
        row.manager_employee_id
            .and_then(|id| self.refs.get(&id).cloned())
    }

    fn extra(&self, group: Uuid) -> Vec<EmployeeRef> {
        self.extra
            .get(&group)
            .into_iter()
            .flatten()
            .filter_map(|id| self.refs.get(id).cloned())
            .collect()
    }
}

/// The PERSONAL company fields among `fields` (archived ones too).
async fn personal_fields(tx: &mut TenantTx, fields: &[Uuid]) -> Result<HashSet<Uuid>, AppError> {
    if fields.is_empty() {
        return Ok(HashSet::new());
    }
    Ok(custom_fields::definitions(tx, Some(fields), true)
        .await?
        .into_iter()
        .filter(|field| field.category == CustomFieldCategory::Personal)
        .map(|field| field.id)
        .collect())
}

/// 403 when `rules` read a PERSONAL company field and the caller lacks `people.personal.read`: he
/// can neither build nor evaluate a group on data he may not see.
async fn may_use_fields(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    rules: &GroupRules,
) -> Result<(), AppError> {
    let personal = personal_fields(tx, &rules.custom_fields()).await?;
    if personal.is_empty()
        || Rights::of(ctx.caller, tx)
            .await?
            .may_read(CustomFieldCategory::Personal)
    {
        return Ok(());
    }
    Err(personal_forbidden())
}

fn personal_forbidden() -> AppError {
    AppError::new(
        ErrorCode::Forbidden,
        "This group reads personal data you may not see.",
    )
}

/// 403 when one of the stored `groups` reads a PERSONAL company field and `rights` cannot read
/// personal data (T-0240): every reader of a group's members outside this module (the employee
/// list filter, the request-type audience) asks this first. Unknown groups are skipped (the caller
/// answers NOT_FOUND for them).
pub async fn require_personal_right(
    tx: &mut TenantTx,
    rights: Rights,
    groups: &[Uuid],
) -> Result<(), AppError> {
    if groups.is_empty() || rights.may_read(CustomFieldCategory::Personal) {
        return Ok(());
    }
    let fields: Vec<Uuid> = resolve::definitions(tx, groups)
        .await?
        .values()
        .flat_map(|definition| definition.rules.custom_fields())
        .collect();
    if personal_fields(tx, &fields).await?.is_empty() {
        return Ok(());
    }
    Err(personal_forbidden())
}

/// The groups among `rows` whose member count the caller may not see: they read a PERSONAL field
/// and he lacks `people.personal.read`.
async fn hidden_counts(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    rows: &[GroupRow],
) -> Result<HashSet<Uuid>, AppError> {
    let fields: Vec<Uuid> = rows
        .iter()
        .flat_map(|row| row.rules.custom_fields())
        .collect();
    let personal = personal_fields(tx, &fields).await?;
    if personal.is_empty()
        || Rights::of(ctx.caller, tx)
            .await?
            .may_read(CustomFieldCategory::Personal)
    {
        return Ok(HashSet::new());
    }
    Ok(rows
        .iter()
        .filter(|row| {
            row.rules
                .custom_fields()
                .iter()
                .any(|field| personal.contains(field))
        })
        .map(|row| row.id)
        .collect())
}

fn count(members: Option<usize>) -> i64 {
    members.map_or(0, |len| i64::try_from(len).unwrap_or(i64::MAX))
}

/// The employees the caller may read (`people.employee.read` at any scope; 403 without it).
async fn reader_scope(tx: &mut TenantTx, ctx: &Ctx<'_>) -> Result<EmployeeScope, AppError> {
    let grants = ctx.caller.grants(tx, EMPLOYEE_READ).await?;
    scope_of(tx, &ctx.caller.principal, &grants).await
}

/// The members of `definition` today that `scope` covers, with why.
async fn shown_members(
    tx: &mut TenantTx,
    scope: &EmployeeScope,
    definition: &Definition,
) -> Result<GroupMembers, AppError> {
    let today = today(tx).await?;
    let people = resolve::people(tx, None, &Needs::of([definition])).await?;
    let members: Vec<(Uuid, Why)> = resolve::members_of(definition, &people, today)
        .into_iter()
        .filter(|(employee, _)| scope.covers(*employee))
        .collect();
    let total = i64::try_from(members.len()).unwrap_or(i64::MAX);
    let shown = &members[..members.len().min(MAX_MEMBERS_SHOWN)];
    let ids: Vec<Uuid> = shown.iter().map(|(employee, _)| *employee).collect();
    let mut refs: HashMap<Uuid, EmployeeRef> = employee_refs(tx, &ids)
        .await?
        .into_iter()
        .map(|employee| (employee.id, employee))
        .collect();
    let items = shown
        .iter()
        .filter_map(|(employee, why)| {
            let (reason, rule_set) = match why {
                Why::Named => (MemberReason::Named, None),
                Why::RuleSet(index) => (MemberReason::RuleSet, i32::try_from(*index).ok()),
            };
            refs.remove(employee).map(|employee| GroupMember {
                employee,
                reason,
                rule_set,
            })
        })
        .collect();
    Ok(GroupMembers {
        items,
        total,
        limited: !scope.is_all(),
    })
}

// --- writing --------------------------------------------------------------------------------------

/// 404 unknown group; 409 STALE_VERSION. The row stays locked until the transaction ends.
async fn lock_version(tx: &mut TenantTx, id: Uuid, expected_version: i32) -> Result<(), AppError> {
    let version: Option<i32> = sqlx::query_scalar(
        "SELECT version FROM employee_groups WHERE tenant_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("lock employee group"))?;
    match version {
        None => Err(AppError::not_found()),
        Some(version) if version != expected_version => Err(AppError {
            code: ErrorCode::Conflict,
            message: "This group was changed since you read it. Read it again.".to_owned(),
            details: vec![field_error("expected_version", "STALE_VERSION")],
        }),
        Some(_) => Ok(()),
    }
}

async fn store_people(
    tx: &mut TenantTx,
    id: Uuid,
    people: &[NamedPersonInput],
) -> Result<(), AppError> {
    if people.is_empty() {
        return Ok(());
    }
    let employees: Vec<Uuid> = people.iter().map(|p| p.employee_id).collect();
    let modes: Vec<&str> = people.iter().map(|p| p.mode.db_value()).collect();
    sqlx::query(
        "INSERT INTO employee_group_people (tenant_id, group_id, employee_id, mode) \
         SELECT $1, $2, person.employee_id, person.mode FROM unnest($3::uuid[], $4::text[]) AS person (employee_id, mode)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(&employees)
    .bind(&modes)
    .execute(&mut **tx)
    .await
    .map_err(write_failed("store group people", &[]))?;
    Ok(())
}

async fn store_extra_managers(
    tx: &mut TenantTx,
    id: Uuid,
    managers: &[Uuid],
) -> Result<(), AppError> {
    if managers.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO employee_group_managers (tenant_id, group_id, employee_id) \
         SELECT $1, $2, manager FROM unnest($3::uuid[]) AS manager",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(managers)
    .execute(&mut **tx)
    .await
    .map_err(write_failed("store group managers", &[]))?;
    Ok(())
}

fn rules_json(rules: &GroupRules) -> Result<serde_json::Value, AppError> {
    serde_json::to_value(rules).map_err(|_| AppError::internal())
}

/// Trimmed input, or 400 with every problem (shape and references).
async fn checked(tx: &mut TenantTx, input: &GroupInput) -> Result<GroupInput, AppError> {
    let mut check = Check::default();
    let name_ar = check.text("name_ar", &input.name_ar, 200);
    let name_en = check.text("name_en", &input.name_en, 200);
    let description = check.opt_text("description", &input.description, 1000);
    let mut problems = match check.finish() {
        Ok(()) => Vec::new(),
        Err(error) => error.details,
    };
    problems.extend(membership_problems(input.kind, &input.rules, &input.people));
    problems.extend(reference_problems(tx, &input.rules, &input.people).await?);
    problems.extend(manager_problems(tx, input).await?);
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    Ok(GroupInput {
        name_ar,
        name_en,
        description,
        kind: input.kind,
        rules: input.rules.clone(),
        people: input.people.clone(),
        manager_employee_id: input.manager_employee_id,
        extra_manager_ids: input.extra_manager_ids.clone(),
    })
}

/// The main manager and the extra ones: ACTIVE employees of this company (NOT_FOUND, INACTIVE),
/// extras only beside a main manager (REQUIRED), each person once (DUPLICATE), at most ten.
async fn manager_problems(
    tx: &mut TenantTx,
    input: &GroupInput,
) -> Result<Vec<FieldError>, AppError> {
    let mut problems = Vec::new();
    let extras = &input.extra_manager_ids;
    if extras.len() > MAX_EXTRA_MANAGERS {
        problems.push(field_error("extra_manager_ids", "TOO_MANY"));
    }
    if !extras.is_empty() && input.manager_employee_id.is_none() {
        problems.push(field_error("manager_employee_id", "REQUIRED"));
    }
    let mut ids: Vec<Uuid> = input.manager_employee_id.into_iter().collect();
    ids.extend(extras);
    let status: HashMap<Uuid, bool> = sqlx::query_as::<_, (Uuid, bool)>(
        "SELECT id, status = 'ACTIVE' FROM employees WHERE tenant_id = $1 AND id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("check group managers"))?
    .into_iter()
    .collect();
    let mut check = |field: String, id: Uuid| match status.get(&id) {
        None => problems.push(field_error(field, "NOT_FOUND")),
        Some(false) => problems.push(field_error(field, "INACTIVE")),
        Some(true) => {}
    };
    if let Some(main) = input.manager_employee_id {
        check("manager_employee_id".to_owned(), main);
    }
    for (i, id) in extras.iter().enumerate() {
        check(format!("extra_manager_ids[{i}]"), *id);
    }
    let mut seen: HashSet<Uuid> = input.manager_employee_id.into_iter().collect();
    for (i, id) in extras.iter().enumerate() {
        if !seen.insert(*id) {
            problems.push(field_error(format!("extra_manager_ids[{i}]"), "DUPLICATE"));
        }
    }
    Ok(problems)
}

/// The shape of whom a group holds: the rules, the kind, the named people.
fn membership_problems(
    kind: GroupKind,
    rules: &GroupRules,
    people: &[NamedPersonInput],
) -> Vec<FieldError> {
    let mut problems = rules.problems();
    if kind == GroupKind::Static && !rules.is_empty() {
        problems.push(field_error("rules", "NOT_ALLOWED"));
    }
    if people.len() > MAX_PEOPLE {
        problems.push(field_error("people", "TOO_MANY"));
    }
    let mut seen = HashSet::new();
    for (i, person) in people.iter().enumerate() {
        if !seen.insert(person.employee_id) {
            problems.push(field_error(format!("people[{i}].employee_id"), "DUPLICATE"));
        }
        if kind == GroupKind::Static && person.mode == NamedMode::Exclude {
            problems.push(field_error(format!("people[{i}].mode"), "NOT_ALLOWED"));
        }
    }
    problems
}

/// Every id in the rules and every named person must be of this company (NOT_FOUND otherwise,
/// the same answer for another company's id and for no id at all).
async fn reference_problems(
    tx: &mut TenantTx,
    rules: &GroupRules,
    people: &[NamedPersonInput],
) -> Result<Vec<FieldError>, AppError> {
    let mut problems = custom_field_problems(tx, rules).await?;
    for (path, condition) in rules.conditions() {
        let Some(index) = EXISTING_IDS
            .iter()
            .position(|(field, _)| *field == condition.field)
        else {
            continue;
        };
        if condition.ids.is_empty() {
            continue;
        }
        let found: Vec<Uuid> = sqlx::query_scalar(EXISTING_IDS[index].1)
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(&condition.ids)
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("check group condition ids"))?;
        if condition.ids.iter().any(|id| !found.contains(id)) {
            problems.push(field_error(format!("{path}.ids"), "NOT_FOUND"));
        }
    }
    let ids: Vec<Uuid> = people.iter().map(|p| p.employee_id).collect();
    if !ids.is_empty() {
        let found: HashSet<Uuid> = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM employees WHERE tenant_id = $1 AND id = ANY($2)",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(&ids)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("check group people"))?
        .into_iter()
        .collect();
        for (i, id) in ids.iter().enumerate() {
            if !found.contains(id) {
                problems.push(field_error(format!("people[{i}].employee_id"), "NOT_FOUND"));
            }
        }
    }
    Ok(problems)
}

/// Each CUSTOM_FIELD condition names an active choice field of this company (`field_id` NOT_FOUND,
/// or NOT_ALLOWED for another type) and choices of that field (`values` NOT_FOUND).
async fn custom_field_problems(
    tx: &mut TenantTx,
    rules: &GroupRules,
) -> Result<Vec<FieldError>, AppError> {
    let wanted = rules.custom_fields();
    if wanted.is_empty() {
        return Ok(Vec::new());
    }
    let fields: HashMap<Uuid, custom_fields::CustomField> =
        custom_fields::definitions(tx, Some(wanted.as_slice()), false)
            .await?
            .into_iter()
            .map(|field| (field.id, field))
            .collect();
    let mut problems = Vec::new();
    for (path, condition) in rules.conditions() {
        let Some(id) = condition
            .field_id
            .filter(|_| condition.field == GroupConditionField::CustomField)
        else {
            continue;
        };
        match fields.get(&id) {
            None => problems.push(field_error(format!("{path}.field_id"), "NOT_FOUND")),
            Some(field) if !field.field_type.has_options() => {
                problems.push(field_error(format!("{path}.field_id"), "NOT_ALLOWED"));
            }
            Some(field) => {
                let known = condition
                    .values
                    .iter()
                    .all(|choice| field.options.iter().any(|option| &option.id == choice));
                if !known {
                    problems.push(field_error(format!("{path}.values"), "NOT_FOUND"));
                }
            }
        }
    }
    Ok(problems)
}

/// Per id-taking field, the query that returns which of `$2` exist in the company (the other
/// fields take no ids).
const EXISTING_IDS: [(GroupConditionField, &str); 6] = [
    (
        GroupConditionField::LegalEntity,
        "SELECT id FROM legal_entities WHERE tenant_id = $1 AND id = ANY($2)",
    ),
    (
        GroupConditionField::OrgUnit,
        "SELECT id FROM org_units WHERE tenant_id = $1 AND id = ANY($2)",
    ),
    (
        GroupConditionField::WorkLocation,
        "SELECT id FROM work_locations WHERE tenant_id = $1 AND id = ANY($2)",
    ),
    (
        GroupConditionField::Position,
        "SELECT id FROM positions WHERE tenant_id = $1 AND id = ANY($2)",
    ),
    (
        GroupConditionField::Manager,
        "SELECT id FROM employees WHERE tenant_id = $1 AND id = ANY($2)",
    ),
    (
        GroupConditionField::UnderEmployee,
        "SELECT id FROM employees WHERE tenant_id = $1 AND id = ANY($2)",
    ),
];

/// Ids and codes only: the audit row names no person.
fn snapshot(input: &GroupInput) -> serde_json::Value {
    let mut people: Vec<(Uuid, &str)> = input
        .people
        .iter()
        .map(|p| (p.employee_id, p.mode.db_value()))
        .collect();
    people.sort_unstable();
    let mut extra_manager_ids = input.extra_manager_ids.clone();
    extra_manager_ids.sort_unstable();
    json!({
        "name_ar": input.name_ar,
        "name_en": input.name_en,
        "description": input.description,
        "kind": input.kind,
        "rules": input.rules,
        "people": people.iter().map(|(id, mode)| json!({ "employee_id": id, "mode": mode })).collect::<Vec<_>>(),
        "manager_employee_id": input.manager_employee_id,
        "extra_manager_ids": extra_manager_ids,
    })
}

async fn record(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    action: Action,
    id: Uuid,
    (before, after): (Option<serde_json::Value>, Option<serde_json::Value>),
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(&ctx.caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: "employee_group",
            entity_id: Some(id),
            before,
            after,
        },
    )
    .await?;
    Ok(())
}
