//! The roster from one Excel file (card T-0262 S2): [`template`] → filled in → [`import`] (the good rows
//! become DRAFT changes, nothing is published) → [`rejected`] (only the rejected rows, with the reason,
//! to correct and send alone).
//!
//! - **Nothing is kept.** The file lives in memory for one request; the gate of
//!   [`files::workbook::check`] (type, size, unpacked size, no macros) runs before the reader sees it. The
//!   rejected rows are made again from the same file: the check is the same function in both requests.
//! - **A row is one day**: employee code, date, and an active pattern (its code, or its Arabic or English
//!   name when only one pattern has it) or the rest word. It becomes a TEMPORARY DRAFT of that one day,
//!   the same row the roster screen writes (`roster::create_changes`), so the publish preview and its
//!   conflict check (S1) see it like any other draft.
//! - **The same file twice adds nothing new**: a one-day draft of the same employee and date is replaced;
//!   a draft of several days that covers the date is not cut, the row is rejected (DRAFT_EXISTS).
//! - **Reach**: `time.roster.assign`; an employee outside the caller's grant is rejected exactly like an
//!   unknown code, so the file cannot probe who exists. Past days are rejected (the screen asks a reason
//!   and a right for those), and so is a day more than a year ahead.
//! - Codes, names and dates never reach a log or an audit row; the audit row has counts and ids.

mod sheet;

use std::collections::{HashMap, HashSet};

use access::{Caller, Grants};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{Duration, NaiveDate};
use db::TenantTx;
use kernel::{AppError, CivilDate, FieldError};
use people::directory::EmployeeFacts;
use serde::Serialize;
use serde_json::json;
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::book::{AssignmentKind, AssignmentStatus, ShiftBook, load_book};
use crate::csv_import::is_employee_code;
use crate::{Attendance, ROSTER_ASSIGN, employee_target, ensure_setup, field_error, query_failed};
use sheet::{Cell, Column, Offered, RowOut, SheetRow};

pub use sheet::MAX_ROWS;

/// The drafts of one file were written (counts and ids only).
pub const ROSTER_IMPORTED: Action = Action::new("time.roster.import");
/// Furthest day ahead a file may plan.
pub const MAX_DAYS_AHEAD: i64 = 366;

/// Files unpacked and read at the same time, whatever the number of requests.
static READERS: Semaphore = Semaphore::const_new(2);

/// Largest body the api reads for an uploaded roster file.
pub fn max_file() -> usize {
    sheet::limits().max_file
}

/// 413 for a body above [`max_file`].
pub fn too_large() -> AppError {
    files::workbook::too_large()
}

/// An `.xlsx` file to download.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RosterWorkbook {
    pub file_name: String,
    pub bytes: Vec<u8>,
}

/// DRAFTED: the row is a draft change now. REJECTED: nothing was written for it, `problems` says why.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RosterImportRowStatus {
    Drafted,
    Rejected,
}

/// One filled row of the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RosterImportRow {
    /// The row number in Excel (the headers are row 1).
    pub row: i64,
    pub status: RosterImportRowStatus,
    /// As typed in the file.
    pub employee_code: String,
    /// Null when the row is rejected.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee_id: Option<Uuid>,
    /// Null when the date was not understood.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub date: Option<CivilDate>,
    /// The pattern of the day; null for a rest day and when the pattern was not understood.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub shift_id: Option<Uuid>,
    pub rest_day: bool,
    /// The draft change written for the row (DRAFTED only).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub assignment_id: Option<Uuid>,
    /// Empty unless REJECTED. `field`: employee_code (REQUIRED, NOT_FOUND = unknown or outside the caller's
    /// reach, NOT_EMPLOYED), date (REQUIRED, INVALID_DATE, PAST_DATE, OUT_OF_RANGE), pattern (REQUIRED,
    /// NOT_FOUND, AMBIGUOUS), row (REPEATED_IN_FILE, DRAFT_EXISTS).
    pub problems: Vec<FieldError>,
}

/// What one file did. The drafts are not published: they wait in the roster like any other draft.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RosterImportResult {
    pub drafted: i64,
    pub rejected: i64,
    /// Replaced one-day drafts of the same employee and date (part of `drafted`).
    pub replaced: i64,
    pub rows: Vec<RosterImportRow>,
}

/// What a row asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Plan {
    Shift(Uuid),
    Rest,
}

/// A row after the check.
struct Judged {
    line: u32,
    employee_code: String,
    employee: Option<Uuid>,
    date: Option<NaiveDate>,
    plan: Option<Plan>,
    /// The one-day draft this row replaces.
    replaces: Option<Uuid>,
    problems: Vec<FieldError>,
}

/// Opens the caller's reach before the body is read, so the file of someone who may not send one is
/// not read. 403 without `time.roster.assign` anywhere.
pub async fn begin(module: &Attendance, caller: &Caller<'_>) -> Result<(), AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, ROSTER_ASSIGN).await?;
    tx.commit().await?;
    Ok(())
}

/// The active patterns a file may name: no ad-hoc times, no frozen versions.
fn offered(book: &ShiftBook) -> Vec<Offered> {
    let mut patterns: Vec<Offered> = book
        .patterns
        .values()
        .filter(|p| p.active && !p.is_adhoc && p.version_of.is_none())
        .map(|p| Offered {
            code: p.code.clone(),
            name_ar: p.name_ar.clone(),
            name_en: p.name_en.clone(),
        })
        .collect();
    patterns.sort_by(|a, b| a.code.cmp(&b.code));
    patterns
}

/// Needs `time.roster.assign`. The columns and the company's active patterns as a list; no employee.
pub async fn template(
    module: &Attendance,
    caller: &Caller<'_>,
) -> Result<RosterWorkbook, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, ROSTER_ASSIGN).await?;
    ensure_setup(&mut tx).await?;
    let book = load_book(&mut tx).await?;
    tx.commit().await?;
    render(Vec::new(), offered(&book), "template").await
}

/// Reads the file on a blocking thread, without a database connection in hand. A panic of the reading
/// library over a malformed file is a refused file, not a failed server.
async fn read(file: Vec<u8>) -> Result<Vec<SheetRow>, AppError> {
    let _place = READERS.acquire().await.map_err(|_| AppError::internal())?;
    let rows = tokio::task::spawn_blocking(move || sheet::read(&file))
        .await
        .unwrap_or(Err(sheet::Unfit::Gate(files::workbook::Refusal::NotXlsx)))?;
    Ok(rows)
}

async fn render(
    rows: Vec<RowOut>,
    patterns: Vec<Offered>,
    what: &'static str,
) -> Result<RosterWorkbook, AppError> {
    let with_reasons = what != "template";
    let bytes = tokio::task::spawn_blocking(move || sheet::write(&rows, &patterns, with_reasons))
        .await
        .map_err(|_| AppError::internal())??;
    Ok(RosterWorkbook {
        file_name: format!("roster-{what}.xlsx"),
        bytes,
    })
}

/// The patterns by code, and by name when one pattern has it.
struct Patterns {
    by_code: HashMap<String, Uuid>,
    /// `None`: more than one pattern has this name.
    by_name: HashMap<String, Option<Uuid>>,
}

impl Patterns {
    fn of(book: &ShiftBook) -> Patterns {
        let mut by_code = HashMap::new();
        let mut by_name: HashMap<String, Option<Uuid>> = HashMap::new();
        for p in book
            .patterns
            .values()
            .filter(|p| p.active && !p.is_adhoc && p.version_of.is_none())
        {
            by_code.insert(sheet::match_key(&p.code), p.id);
            let mut names = vec![sheet::match_key(&p.name_ar), sheet::match_key(&p.name_en)];
            names.dedup();
            for name in names.into_iter().filter(|n| !n.is_empty()) {
                by_name
                    .entry(name)
                    .and_modify(|known| {
                        if *known != Some(p.id) {
                            *known = None;
                        }
                    })
                    .or_insert(Some(p.id));
            }
        }
        Patterns { by_code, by_name }
    }

    fn find(&self, typed: &str) -> Result<Plan, &'static str> {
        let key = sheet::match_key(typed);
        if key.is_empty() {
            return Err("REQUIRED");
        }
        if let Some(id) = self.by_code.get(&key) {
            return Ok(Plan::Shift(*id));
        }
        match self.by_name.get(&key) {
            Some(Some(id)) => Ok(Plan::Shift(*id)),
            Some(None) => Err("AMBIGUOUS"),
            None if REST_WORDS.contains(&key.as_str()) => Ok(Plan::Rest),
            None => Err("NOT_FOUND"),
        }
    }
}

/// What is understood as a rest day in the pattern column (after [`sheet::match_key`]).
const REST_WORDS: &[&str] = &[sheet::REST_WORD, "يوم راحة", "rest", "rest day", "off"];

/// The employees of the file the caller reaches, by the code typed. An unknown code and one outside the
/// reach are both absent.
async fn reached(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    grants: &Grants,
    codes: Vec<String>,
) -> Result<HashMap<String, EmployeeFacts>, AppError> {
    let ids = people::directory::employees_by_code(tx, &codes).await?;
    let mut out = HashMap::new();
    for (code, id) in ids {
        let Some((facts, target)) = employee_target(tx, id).await? else {
            continue;
        };
        if grants.has_all() || grants.covers(&caller.principal, &target) {
            out.insert(code, facts);
        }
    }
    Ok(out)
}

/// Every row checked against the company as it is in `tx`. Writes nothing.
async fn judge(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    grants: &Grants,
    book: &ShiftBook,
    today: NaiveDate,
    rows: &[SheetRow],
) -> Result<Vec<Judged>, AppError> {
    let codes: Vec<String> = rows
        .iter()
        .filter_map(|row| row.cell(Column::Employee).as_text())
        .filter(|code| is_employee_code(code))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let staff = reached(tx, caller, grants, codes).await?;
    let patterns = Patterns::of(book);
    let last_day = today + Duration::days(MAX_DAYS_AHEAD);
    let mut seen: HashSet<(Uuid, NaiveDate)> = HashSet::new();
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let mut problems = Vec::new();
        let employee_code = row.cell(Column::Employee).as_text().unwrap_or_default();
        let facts = if employee_code.is_empty() {
            problems.push(field_error("employee_code", "REQUIRED"));
            None
        } else {
            let found = staff.get(&employee_code);
            if found.is_none() {
                problems.push(field_error("employee_code", "NOT_FOUND"));
            }
            found
        };
        let date = match row.cell(Column::Date).date() {
            Ok(date) if date < today => {
                problems.push(field_error("date", "PAST_DATE"));
                Some(date)
            }
            Ok(date) if date > last_day => {
                problems.push(field_error("date", "OUT_OF_RANGE"));
                Some(date)
            }
            Ok(date) => Some(date),
            Err(code) => {
                problems.push(field_error("date", code));
                None
            }
        };
        let plan = match row.cell(Column::Pattern) {
            Cell::Text(typed) => patterns.find(typed),
            Cell::Empty => Err("REQUIRED"),
            Cell::Number(_) => match row.cell(Column::Pattern).as_text() {
                Some(typed) => patterns.find(&typed),
                None => Err("NOT_FOUND"),
            },
            Cell::Date(_) | Cell::Unreadable => Err("NOT_FOUND"),
        };
        let plan = match plan {
            Ok(plan) => Some(plan),
            Err(code) => {
                problems.push(field_error("pattern", code));
                None
            }
        };
        let mut replaces = None;
        if let (Some(facts), Some(day)) = (facts, date) {
            let employed = facts.hire_date <= day && facts.end_date.is_none_or(|end| day <= end);
            if !employed {
                problems.push(field_error("employee_code", "NOT_EMPLOYED"));
            }
            if !seen.insert((facts.id, day)) {
                problems.push(field_error("row", "REPEATED_IN_FILE"));
            }
            for draft in book.rows_of(facts.id).iter().filter(|r| {
                r.kind == AssignmentKind::Temporary
                    && r.status == AssignmentStatus::Draft
                    && r.overlaps(day, day)
            }) {
                if draft.from == day && draft.to == Some(day) {
                    replaces = Some(draft.id);
                } else {
                    problems.push(field_error("row", "DRAFT_EXISTS"));
                }
            }
        }
        out.push(Judged {
            line: row.line,
            employee_code,
            employee: facts.map(|f| f.id),
            date,
            plan,
            replaces,
            problems,
        });
    }
    Ok(out)
}

/// One import at a time per company: two at once could each replace the same one-day draft.
async fn lock_imports(tx: &mut TenantTx) -> Result<(), AppError> {
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('time.roster_import:' || $1::text, 0))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .execute(&mut **tx)
    .await
    .map_err(query_failed("lock roster import"))?;
    Ok(())
}

/// Needs `time.roster.assign` (403 without it anywhere). The file as a whole is refused with 413
/// (too large), 415 (not an `.xlsx`, or one with macros or embedded objects) or 400 (no rows, too many
/// rows, missing or repeated columns). Otherwise every good row is a DRAFT change of one day, in one
/// transaction; the bad rows are listed with their problems. Nothing is published. Audited (counts).
pub async fn import(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    file: Vec<u8>,
) -> Result<RosterImportResult, AppError> {
    let rows = read(file).await?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let grants = caller.grants(&mut tx, ROSTER_ASSIGN).await?;
    ensure_setup(&mut tx).await?;
    lock_imports(&mut tx).await?;
    let book = load_book(&mut tx).await?;
    let judged = judge(&mut tx, caller, &grants, &book, module.today(), &rows).await?;

    let replaced: Vec<Uuid> = judged
        .iter()
        .filter(|j| j.problems.is_empty())
        .filter_map(|j| j.replaces)
        .collect();
    if !replaced.is_empty() {
        sqlx::query(
            "DELETE FROM time_shift_assignments WHERE tenant_id = $1 AND id = ANY($2) AND status = 'DRAFT'",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(&replaced)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("replace one-day roster drafts"))?;
    }
    let mut out = Vec::with_capacity(judged.len());
    let mut ids = Vec::new();
    for row in judged {
        let good = row.problems.is_empty();
        let (shift_id, rest_day) = match row.plan {
            Some(Plan::Shift(id)) => (Some(id), false),
            Some(Plan::Rest) => (None, true),
            None => (None, false),
        };
        let assignment_id = match (good, row.employee, row.date) {
            (true, Some(employee), Some(day)) => {
                let id: Uuid = sqlx::query_scalar(
                    "INSERT INTO time_shift_assignments (tenant_id, shift_id, employee_id, org_unit_id, \
                     effective_from, effective_to, kind, status, weekdays, note, rest_day, \
                     drafted_by_membership_id, published_at, change_reason, work_location_id) \
                     VALUES ($1, $2, $3, NULL, $4, $4, $5, 'DRAFT', NULL, NULL, $6, $7, NULL, NULL, NULL) \
                     RETURNING id",
                )
                .bind(tx.tenant().tenant_id.as_uuid())
                .bind(shift_id)
                .bind(employee)
                .bind(day)
                .bind(AssignmentKind::Temporary.db_value())
                .bind(rest_day)
                .bind(caller.principal.membership_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(query_failed("insert imported roster draft"))?;
                ids.push(id);
                Some(id)
            }
            _ => None,
        };
        out.push(RosterImportRow {
            row: i64::from(row.line),
            status: if assignment_id.is_some() {
                RosterImportRowStatus::Drafted
            } else {
                RosterImportRowStatus::Rejected
            },
            employee_code: row.employee_code,
            employee_id: assignment_id.and(row.employee),
            date: row.date.map(CivilDate::from_naive),
            shift_id,
            rest_day: rest_day && assignment_id.is_some(),
            assignment_id,
            problems: row.problems,
        });
    }
    let drafted = i64::try_from(ids.len()).unwrap_or(i64::MAX);
    let total = i64::try_from(out.len()).unwrap_or(i64::MAX);
    let replaced = i64::try_from(replaced.len()).unwrap_or(i64::MAX);
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: ROSTER_IMPORTED,
            entity_type: "time_shift_assignment",
            entity_id: ids.first().copied(),
            before: None,
            after: Some(json!({
                "assignment_ids": ids, "drafted": drafted, "rejected": total - drafted,
                "replaced": replaced,
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(RosterImportResult {
        drafted,
        rejected: total - drafted,
        replaced,
        rows: out,
    })
}

/// Needs `time.roster.assign`. The rejected rows of this file, as typed, each with its reason in Arabic
/// as the last column; the same check as [`import`], so after an import of the same file these are the
/// rows it did not write. No rejected row: a file with the headers only. Writes nothing.
pub async fn rejected(
    module: &Attendance,
    caller: &Caller<'_>,
    file: Vec<u8>,
) -> Result<RosterWorkbook, AppError> {
    let rows = read(file).await?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let grants = caller.grants(&mut tx, ROSTER_ASSIGN).await?;
    ensure_setup(&mut tx).await?;
    let book = load_book(&mut tx).await?;
    let judged = judge(&mut tx, caller, &grants, &book, module.today(), &rows).await?;
    tx.commit().await?;
    let by_line: HashMap<u32, &SheetRow> = rows.iter().map(|row| (row.line, row)).collect();
    let out: Vec<RowOut> = judged
        .iter()
        .filter(|j| !j.problems.is_empty())
        .filter_map(|j| {
            by_line.get(&j.line).map(|row| RowOut {
                cells: row.cells.clone(),
                reason: sheet::reason(&j.problems),
            })
        })
        .collect();
    render(out, offered(&book), "rejected").await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rest_words_are_match_keys() {
        for word in REST_WORDS {
            assert_eq!(sheet::match_key(word), *word);
        }
    }
}
