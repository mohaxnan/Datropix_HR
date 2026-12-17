//! Two of the company's names that mean the same become one (card T-0170, migration 0054): a look at the
//! effect first ([`preview`]), then [`join`].
//!
//! - **Entries of open runs** take the line code and the name of the other one. A CALCULATED run among them
//!   must be calculated again before it goes to approval. No amount changes: two entries stay two lines.
//! - **Runs sent for approval, approved or locked** stay as they are, with their payslips, columns and
//!   reports. When such a run is opened again (returned, or refused at the lock), it asks for a calculation
//!   ([`runs_with_joined`]) and its entries follow then ([`follow`]).
//! - **The joined name** is kept, stopped for good. Typing it, also in an Excel file, finds the other one.
//! - **Comparing two months** counts a joined name as the name it was joined into ([`joined_codes`]); the
//!   payslips are only read for that.
//!
//! It cannot be undone: afterwards nothing tells which entries had which name. So [`join`] wants back the
//! fingerprint of what [`preview`] showed.

use std::collections::{HashMap, HashSet};

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use ring::digest;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::company_names::{CompanyEntryName, id_of, lock_names, lock_open_runs, one};
use crate::runs::RunStatus;
use crate::{Payroll, RUN_MANAGE, conflict, invalid, query_failed};

pub const ENTRY_NAMES_JOINED: Action = Action::new("payroll.entry_name.join");

/// What joining `from` into `into` would do now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EntryNameJoinPreview {
    /// The name that goes: stopped for good, kept for the months that have it.
    pub from: CompanyEntryName,
    /// The name that stays, with its own legal basis: the one of `from` is not taken over.
    pub into: CompanyEntryName,
    /// Entries of open runs: they take the name `into`.
    pub moving_entries: i64,
    /// Entries of runs sent for approval, approved or locked: they keep the name `from`.
    pub staying_entries: i64,
    /// Every run with an entry of `from`, newest month first.
    pub runs: Vec<EntryNameJoinRun>,
    /// Send it back as `check` to join exactly this.
    pub check: String,
}

/// A run with entries of the name that goes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EntryNameJoinRun {
    pub run_id: Uuid,
    pub legal_entity_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
    pub status: RunStatus,
    /// true: an open run, its entries take the other name; CALCULATED: it must be calculated again.
    pub moves: bool,
    /// Entries of `from` in this run.
    pub entry_count: i64,
    /// Employees of this run who have both names in it: the same item may have been entered twice. Both
    /// entries stay, each with its amount.
    pub employees_with_both: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct EntryNameJoinInput {
    /// `code` of the name that stays.
    pub into: String,
    /// `check` of the preview that was shown.
    pub check: String,
}

/// What was joined.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EntryNamesJoined {
    /// The name that went, with `joined_into`.
    pub from: CompanyEntryName,
    /// The name that stays.
    pub into: CompanyEntryName,
    /// Entries that took the name `into` now; 0 when the names had been joined before.
    pub moved_entries: i64,
    /// Calculated runs among them: calculate them again.
    pub runs_to_calculate: i64,
}

/// Needs `payroll.run.manage`. Writes nothing. 404 unknown `code`; the refusals of [`pair`].
pub async fn preview(
    module: &Payroll,
    caller: &Caller<'_>,
    code: &str,
    into: &str,
) -> Result<EntryNameJoinPreview, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_MANAGE).await?;
    let (from, into) = pair(&mut tx, code, into).await?;
    let effect = effect(&mut tx, from, into).await?;
    tx.commit().await?;
    Ok(effect)
}

/// Needs `payroll.run.manage`. The refusals of [`preview`], and 409 `check` CHANGED when the effect is no
/// longer the one that was shown. The same join again changes nothing and answers 0 moved entries.
/// Audited (the id of the name that goes, the code of the other one, counts and runs; no name).
pub async fn join(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    code: &str,
    input: &EntryNameJoinInput,
) -> Result<EntryNamesJoined, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_MANAGE).await?;
    lock_open_runs(&mut tx).await?;
    lock_names(&mut tx, &[code, &input.into]).await?;
    let from = one(&mut tx, code).await?.ok_or_else(AppError::not_found)?;
    if from.joined_into.as_deref() == Some(input.into.as_str()) {
        let into = one(&mut tx, &input.into)
            .await?
            .ok_or_else(AppError::internal)?;
        return Ok(EntryNamesJoined {
            from,
            into,
            moved_entries: 0,
            runs_to_calculate: 0,
        });
    }
    let (from, into) = pair(&mut tx, code, &input.into).await?;
    let shown = effect(&mut tx, from, into).await?;
    if shown.check != input.check {
        return Err(conflict(
            "The effect is no longer the one that was shown; look at it again.",
            "check",
            "CHANGED",
        ));
    }
    let moving: Vec<&EntryNameJoinRun> = shown.runs.iter().filter(|run| run.moves).collect();
    let moving_runs: Vec<Uuid> = moving.iter().map(|run| run.run_id).collect();
    let moved = sqlx::query(
        "UPDATE payroll_run_entries SET code = $4, name_ar = $5, name_en = $6, version = version + 1 \
         WHERE tenant_id = $1 AND code = $2 AND run_id = ANY($3)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(code)
    .bind(&moving_runs)
    .bind(&shown.into.code)
    .bind(&shown.into.name_ar)
    .bind(&shown.into.name_en)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("move entries to the other name"))?
    .rows_affected();
    sqlx::query(
        "UPDATE payroll_runs SET needs_recalculation = true \
         WHERE tenant_id = $1 AND id = ANY($2) AND status = 'CALCULATED'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&moving_runs)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("mark runs for recalculation"))?;
    // The names that were joined into this one before go on with it: a link is always one step.
    sqlx::query(
        "UPDATE payroll_entry_names SET joined_into = $3 WHERE tenant_id = $1 AND joined_into = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(code)
    .bind(&shown.into.code)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("move earlier joined names"))?;
    sqlx::query(
        "UPDATE payroll_entry_names SET joined_into = $3, stopped_at = COALESCE(stopped_at, now()) \
         WHERE tenant_id = $1 AND code = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(code)
    .bind(&shown.into.code)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("join entry names"))?;
    let name_id = id_of(&mut tx, code).await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: ENTRY_NAMES_JOINED,
            entity_type: "payroll_entry_name",
            entity_id: Some(name_id),
            before: Some(
                json!({ "joined_into": null, "stopped": shown.from.stopped_at.is_some() }),
            ),
            after: Some(json!({
                "joined_into": shown.into.code, "stopped": true, "moved_entries": moved,
                "staying_entries": shown.staying_entries, "moved_runs": moving_runs,
            })),
        },
    )
    .await?;
    let from = one(&mut tx, code).await?.ok_or_else(AppError::internal)?;
    let into = one(&mut tx, &shown.into.code)
        .await?
        .ok_or_else(AppError::internal)?;
    let result = EntryNamesJoined {
        from,
        into,
        moved_entries: i64::try_from(moved).unwrap_or(i64::MAX),
        runs_to_calculate: moving
            .iter()
            .filter(|run| run.status == RunStatus::Calculated)
            .count() as i64,
    };
    tx.commit().await?;
    Ok(result)
}

/// Both names, when they can be joined. 404 unknown `code`; 400 `into` NOT_FOUND, SAME_NAME or OTHER_KIND
/// (an addition and a deduction never become one); 409 `code` or `into` NAME_JOINED (joined already) and
/// `into` NAME_STOPPED (new entries would be refused: use it again first).
async fn pair(
    tx: &mut TenantTx,
    code: &str,
    into: &str,
) -> Result<(CompanyEntryName, CompanyEntryName), AppError> {
    let from = one(tx, code).await?.ok_or_else(AppError::not_found)?;
    let into = one(tx, into)
        .await?
        .ok_or_else(|| invalid("into", "NOT_FOUND"))?;
    if from.code == into.code {
        return Err(invalid("into", "SAME_NAME"));
    }
    if from.kind != into.kind {
        return Err(invalid("into", "OTHER_KIND"));
    }
    for (field, name) in [("code", &from), ("into", &into)] {
        if name.joined_into.is_some() {
            return Err(is_joined(field));
        }
    }
    if into.stopped_at.is_some() {
        return Err(conflict(
            "The company stopped using this name; use it again first.",
            "into",
            "NAME_STOPPED",
        ));
    }
    Ok((from, into))
}

pub(crate) fn is_joined(field: &str) -> AppError {
    conflict(
        "This name was joined into another one.",
        field,
        "NAME_JOINED",
    )
}

async fn effect(
    tx: &mut TenantTx,
    from: CompanyEntryName,
    into: CompanyEntryName,
) -> Result<EntryNameJoinPreview, AppError> {
    let rows: Vec<(Uuid, Uuid, NaiveDate, String, i64, i64)> = sqlx::query_as(
        "SELECT r.id, r.legal_entity_id, r.period_start, r.status, count(*), \
                count(DISTINCT e.employee_id) FILTER (WHERE o.id IS NOT NULL) \
         FROM payroll_runs r \
         JOIN payroll_run_entries e ON e.tenant_id = r.tenant_id AND e.run_id = r.id AND e.code = $2 \
         LEFT JOIN LATERAL (SELECT x.id FROM payroll_run_entries x \
                             WHERE x.tenant_id = e.tenant_id AND x.run_id = e.run_id \
                               AND x.employee_id = e.employee_id AND x.code = $3 LIMIT 1) o ON true \
         WHERE r.tenant_id = $1 \
         GROUP BY r.id ORDER BY r.period_start DESC, r.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&from.code)
    .bind(&into.code)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list runs of an entry name"))?;
    let runs = rows
        .into_iter()
        .map(
            |(run_id, legal_entity_id, start, status, entry_count, both)| {
                let status = RunStatus::from_db(&status).ok_or_else(AppError::internal)?;
                Ok(EntryNameJoinRun {
                    run_id,
                    legal_entity_id,
                    month: start.format("%Y-%m").to_string(),
                    status,
                    moves: status.is_open(),
                    entry_count,
                    employees_with_both: both,
                })
            },
        )
        .collect::<Result<Vec<_>, AppError>>()?;
    let count = |moves: bool| {
        runs.iter()
            .filter(|run| run.moves == moves)
            .map(|run| run.entry_count)
            .sum::<i64>()
    };
    Ok(EntryNameJoinPreview {
        moving_entries: count(true),
        staying_entries: count(false),
        check: fingerprint(&from, &into, &runs)?,
        from,
        into,
        runs,
    })
}

/// SHA-256 over both names and, per run, whether its entries move and how many they are.
fn fingerprint(
    from: &CompanyEntryName,
    into: &CompanyEntryName,
    runs: &[EntryNameJoinRun],
) -> Result<String, AppError> {
    let runs: Vec<(Uuid, bool, i64, i64)> = runs
        .iter()
        .map(|r| (r.run_id, r.moves, r.entry_count, r.employees_with_both))
        .collect();
    let names = [from, into].map(|n| (&n.code, &n.name_ar, &n.name_en));
    let text = serde_json::to_vec(&(names, runs)).map_err(|_| AppError::internal())?;
    Ok(digest::digest(&digest::SHA256, &text)
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

/// The runs among `runs` with an entry whose name was joined into another one: they were sent when that
/// happened and are open again. The caller passes open runs only.
pub(crate) async fn runs_with_joined(
    tx: &mut TenantTx,
    runs: &[Uuid],
) -> Result<HashSet<Uuid>, AppError> {
    if runs.is_empty() {
        return Ok(HashSet::new());
    }
    let found: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT e.run_id FROM payroll_run_entries e \
         JOIN payroll_entry_names n ON n.tenant_id = e.tenant_id AND n.code = e.code \
         WHERE e.tenant_id = $1 AND e.run_id = ANY($2) AND n.joined_into IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(runs)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find runs with joined names"))?;
    Ok(found.into_iter().collect())
}

/// The entries of an OPEN run that still have a joined name take the name it was joined into. Called
/// before the calculation, under the run's row lock; a run that is not open is left alone. Audited.
pub(crate) async fn follow(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
) -> Result<(), AppError> {
    let moved = sqlx::query(
        "UPDATE payroll_run_entries e \
         SET code = t.code, name_ar = t.name_ar, name_en = t.name_en, version = e.version + 1 \
         FROM payroll_entry_names n \
         JOIN payroll_entry_names t ON t.tenant_id = n.tenant_id AND t.code = n.joined_into \
         WHERE e.tenant_id = $1 AND e.run_id = $2 AND n.tenant_id = e.tenant_id AND n.code = e.code \
           AND EXISTS (SELECT 1 FROM payroll_runs r WHERE r.tenant_id = e.tenant_id AND r.id = e.run_id \
                          AND r.status IN ('DRAFT', 'CALCULATED'))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("move entries of joined names"))?
    .rows_affected();
    if moved == 0 {
        return Ok(());
    }
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: ENTRY_NAMES_JOINED,
            entity_type: "payroll_run",
            entity_id: Some(run_id),
            before: None,
            after: Some(json!({ "moved_entries": moved })),
        },
    )
    .await?;
    Ok(())
}

/// Joined line code → the code it was joined into.
pub(crate) async fn joined_codes(tx: &mut TenantTx) -> Result<HashMap<String, String>, AppError> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT code, joined_into FROM payroll_entry_names \
         WHERE tenant_id = $1 AND joined_into IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list joined names"))?;
    Ok(rows.into_iter().collect())
}
