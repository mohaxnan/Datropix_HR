//! The company's own addition and deduction names, put in order (card T-0170, migration 0044): rename,
//! stop, use again. A name is never deleted and never changes its line code.
//!
//! What a rename changes: the list, the suggestions, and the open runs. Their entries show the new name at
//! once; a CALCULATED run that uses it must be calculated again before it goes to approval
//! (`needs_recalculation`), so its payslips get the new name too. What it never changes: a run that was sent
//! for approval or locked. Its payslips carry the names they were calculated with, frozen with the payslip,
//! and its entries show the name saved with them.
//!
//! The names themselves are in no log and no audit row (the code is).

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;

use crate::entry_names::{EntryItem, item_of, match_key};
use crate::runs::EntryKind;
use crate::{Payroll, RUN_MANAGE, conflict, query_failed};

pub const ENTRY_NAME_UPDATED: Action = Action::new("payroll.entry_name.update");

macro_rules! names_from {
    () => {
        "SELECT n.code, n.kind, n.name_ar, n.name_en, n.stopped_at, n.created_at, \
                count(e.id) AS entry_count, max(r.period_start) AS last_month \
         FROM payroll_entry_names n \
         LEFT JOIN payroll_run_entries e ON e.tenant_id = n.tenant_id AND e.code = n.code \
         LEFT JOIN payroll_runs r ON r.tenant_id = e.tenant_id AND r.id = e.run_id \
         WHERE n.tenant_id = $1"
    };
}

/// A name HR typed once and the company remembers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CompanyEntryName {
    /// Its line code: never changes, also when the name does.
    pub code: String,
    pub kind: EntryKind,
    pub name_ar: String,
    /// Null: no English name, the Arabic one is shown.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
    /// Since when it is no longer used: not offered, and refused for new entries (`NAME_STOPPED`). Null: in use.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub stopped_at: Option<Timestamp>,
    /// Entries in all runs that carry it.
    pub entry_count: i64,
    /// The newest payroll month with such an entry (`YYYY-MM`). Null: none.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub last_month: Option<String>,
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CompanyEntryNameList {
    /// Additions, then deductions, by Arabic name; the stopped ones too.
    pub items: Vec<CompanyEntryName>,
}

/// What changes; a field that is not sent stays as it is.
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CompanyEntryNamePatch {
    /// The new name, with the limits of `name_ar` of a new entry.
    pub name_ar: Option<String>,
    /// The new English name; an empty text removes it.
    pub name_en: Option<String>,
    /// true: stop using it; false: use it again.
    pub stopped: Option<bool>,
}

/// Needs `payroll.run.manage`.
pub async fn list(module: &Payroll, caller: &Caller<'_>) -> Result<CompanyEntryNameList, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_MANAGE).await?;
    let rows = sqlx::query(concat!(
        names_from!(),
        " GROUP BY n.id ORDER BY n.kind, n.name_ar, n.id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list company entry names"))?;
    let items = rows
        .iter()
        .map(to_name)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode company entry name"))?;
    tx.commit().await?;
    Ok(CompanyEntryNameList { items })
}

/// Needs `payroll.run.manage`. 404 unknown code; 400 as for the name of a new entry; 409 `name_ar`
/// NAME_TAKEN (another name of the kind is the same name) or LISTED_NAME (every company has that type).
/// Audited (the code and what kind of change, no name).
pub async fn update(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    code: &str,
    patch: &CompanyEntryNamePatch,
) -> Result<CompanyEntryName, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_MANAGE).await?;
    // The open runs first and the name second, as a new entry locks them: no deadlock, and a calculation
    // that is running ends before the name changes.
    sqlx::query(
        "SELECT id FROM payroll_runs WHERE tenant_id = $1 AND status IN ('DRAFT', 'CALCULATED') \
         ORDER BY id FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .map_err(query_failed("lock open payroll runs"))?;
    sqlx::query("SELECT id FROM payroll_entry_names WHERE tenant_id = $1 AND code = $2 FOR UPDATE")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(code)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("lock entry name"))?;
    let before = one(&mut tx, code).await?.ok_or_else(AppError::not_found)?;
    let (name_ar, name_en) = new_names(&before, patch)?;
    let renamed = name_ar != before.name_ar || name_en != before.name_en;
    let stopped = patch.stopped.unwrap_or(before.stopped_at.is_some());
    if !renamed && stopped == before.stopped_at.is_some() {
        return Ok(before);
    }
    sqlx::query(
        "UPDATE payroll_entry_names SET name_ar = $3, match_key = $4, name_en = $5, match_key_en = $6, \
                stopped_at = CASE WHEN $7 THEN COALESCE(stopped_at, now()) END \
         WHERE tenant_id = $1 AND code = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(code)
    .bind(&name_ar)
    .bind(match_key(&name_ar))
    .bind(&name_en)
    .bind(name_en.as_deref().map(match_key).unwrap_or_default())
    .bind(stopped)
    .execute(&mut *tx)
    .await
    .map_err(|error| {
        if error.as_database_error().and_then(|e| e.constraint())
            == Some("payroll_entry_names_match_key")
        {
            conflict(
                "The company already has this name.",
                "name_ar",
                "NAME_TAKEN",
            )
        } else {
            query_failed("update entry name")(error)
        }
    })?;
    if renamed {
        sqlx::query(
            "UPDATE payroll_runs r SET needs_recalculation = true \
             WHERE r.tenant_id = $1 AND r.status = 'CALCULATED' AND NOT r.needs_recalculation \
               AND EXISTS (SELECT 1 FROM payroll_run_entries e \
                           WHERE e.tenant_id = r.tenant_id AND e.run_id = r.id AND e.code = $2)",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(code)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("mark runs for recalculation"))?;
    }
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: ENTRY_NAME_UPDATED,
            entity_type: "payroll_entry_name",
            entity_id: None,
            before: Some(json!({ "code": code, "stopped": before.stopped_at.is_some() })),
            after: Some(json!({ "code": code, "stopped": stopped, "renamed": renamed })),
        },
    )
    .await?;
    let after = one(&mut tx, code).await?.ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(after)
}

/// The names after the change, checked like those of a new entry. Names that stay as they are are not
/// checked again (a rule may be younger than the name).
fn new_names(
    before: &CompanyEntryName,
    patch: &CompanyEntryNamePatch,
) -> Result<(String, Option<String>), AppError> {
    if patch.name_ar.is_none() && patch.name_en.is_none() {
        return Ok((before.name_ar.clone(), before.name_en.clone()));
    }
    let name_ar = patch.name_ar.as_deref().unwrap_or(&before.name_ar);
    let name_en = patch.name_en.as_deref().or(before.name_en.as_deref());
    match item_of(before.kind, None, Some(name_ar), name_en).map_err(AppError::validation)? {
        EntryItem::Name { name_ar, name_en } => Ok((name_ar, name_en)),
        EntryItem::Code(_) => Err(conflict(
            "This is the name of a type every company has.",
            "name_ar",
            "LISTED_NAME",
        )),
    }
}

async fn one(tx: &mut TenantTx, code: &str) -> Result<Option<CompanyEntryName>, AppError> {
    sqlx::query(concat!(names_from!(), " AND n.code = $2 GROUP BY n.id"))
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(code)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("find company entry name"))?
        .as_ref()
        .map(to_name)
        .transpose()
        .map_err(query_failed("decode company entry name"))
}

fn to_name(row: &sqlx::postgres::PgRow) -> Result<CompanyEntryName, sqlx::Error> {
    let kind: String = row.try_get("kind")?;
    let stopped: Option<DateTime<Utc>> = row.try_get("stopped_at")?;
    let created: DateTime<Utc> = row.try_get("created_at")?;
    let last: Option<NaiveDate> = row.try_get("last_month")?;
    Ok(CompanyEntryName {
        code: row.try_get("code")?,
        kind: EntryKind::from_db(&kind)
            .ok_or_else(|| sqlx::Error::Decode("unknown entry kind".into()))?,
        name_ar: row.try_get("name_ar")?,
        name_en: row.try_get("name_en")?,
        stopped_at: stopped.map(Timestamp::from_datetime),
        entry_count: row.try_get("entry_count")?,
        last_month: last.map(|day| day.format("%Y-%m").to_string()),
        created_at: Timestamp::from_datetime(created),
    })
}
