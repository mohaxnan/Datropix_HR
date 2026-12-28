//! Many employee files completed from one Excel file (card T-0151 S1): [`export`] (the employees the reader
//! reaches, one row each, with the present values of the chosen columns) → filled in → [`check`] (what every
//! row would change, old and new value, and the rejected rows; nothing is saved) → [`commit`] (the same file
//! again: the good rows are saved in one transaction) → [`rejected`] (only the rejected rows, with the reason,
//! to correct and send alone).
//!
//! - **Nothing is kept.** The file lives in memory for one request; the gate of [`files::workbook::check`]
//!   (type, size, unpacked size, no macros) runs before the reader sees it. The check, the commit and the
//!   rejected rows are the same function over the same file.
//! - **One set of rules.** A row is saved by the writers of the single-employee endpoints (`contact`,
//!   `employees`, `home`, `emergency`, `payroll_details`; see `apply.rs`), inside a savepoint: their refusal is
//!   the row's refusal, their audit rows and notices are written as from the screen. The check runs the very same
//!   writes and rolls them back, so the preview is what a commit of the same file does.
//! - **An empty cell leaves the value as it is**; a cell with exactly [`CLEAR_MARK`] clears it. A masked number
//!   left as exported keeps the stored one.
//! - **A row is never written over a newer value.** The export stamps each row (a keyed MAC over the values it
//!   showed, see `current.rs`); a row that asks for a change while those values are no longer the stored ones
//!   is rejected as OUTDATED. A row that asks for what is stored already (the same file sent again) is
//!   UNCHANGED and writes nothing, whatever its stamp says.
//!   The employees of the filled rows are locked (in the order of their ids) before their values are read, so the
//!   comparison, the stamp check and the writers all see what is stored when the row is written; a part the file
//!   has no column for is laid back as it is stored under that lock.
//! - **Rights.** The rows are the employees the caller reads in the list (`people.employee.read` at any scope);
//!   an employee outside that reach is rejected exactly like an unknown number, so the file cannot probe who
//!   exists. A column is exported only with its read right and saved only with the read and the write right of
//!   its endpoint: a row that asks for a change of another column is rejected (NOT_ALLOWED), and so is any
//!   filled cell of a column the caller may not see. Account numbers are always masked in the file and in the
//!   preview: a file never reveals one.
//! - Values never reach a log, an error text or an audit row; the audit rows have codes, counts and ids.

mod apply;
mod columns;
mod current;
mod sheet;

use std::collections::{BTreeSet, HashMap, HashSet};

use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::TenantTx;
use kernel::{AppError, ErrorCode, FieldError};
use serde::Serialize;
use serde_json::json;
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::common::{field_error, query_failed, today};
use crate::custom_fields::Rights;
use crate::employees::{EmployeeFilter, ListReader, ListStart, matching};
use crate::payroll_details::mask;
use crate::service_dates::ServiceDates;
use crate::{Ctx, EMPLOYEE_WRITE};
use apply::{Want, Wanted};
use columns::{ColumnSet, Writer, destination_of};
use current::Values;
use sheet::{Cell, RowOut, Sheet, SheetRow};

pub use columns::FileUpdateColumn;
pub use sheet::{CLEAR_MARK, MAX_ROWS};

/// A file with present values was made (which columns, how many employees).
pub const FILE_UPDATE_EXPORTED: Action = Action::new("people.employee_file_update.export");
/// A filled file was checked: the preview showed present values (which columns, counts).
pub const FILE_UPDATE_CHECKED: Action = Action::new("people.employee_file_update.check");
/// The good rows of a file were saved (counts and the ids of the changed employees). Each employee also has
/// the audit rows of his own changes, as from the screen.
pub const FILE_UPDATE_COMMITTED: Action = Action::new("people.employee_file_update.commit");
const ENTITY_TYPE: &str = "employee_file_update";

/// The most employees the filters of an export may find before the "lacking only" switch narrows them.
pub const MAX_EXPORT_SCAN: i64 = 10_000;

/// Files unpacked and read at the same time, whatever the number of requests.
static READERS: Semaphore = Semaphore::const_new(2);

/// Largest body the api reads for an uploaded file.
pub fn max_file() -> usize {
    sheet::limits().max_file
}

/// 413 for a body above [`max_file`].
pub fn too_large() -> AppError {
    files::workbook::too_large()
}

/// An `.xlsx` file to download.
#[derive(Clone, PartialEq, Eq)]
pub struct FileUpdateWorkbook {
    pub file_name: String,
    pub bytes: Vec<u8>,
}

/// What an export holds beside the list's filters.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileUpdateExport {
    /// The columns, in the order of the registry; empty = every column the reader may see.
    pub columns: Vec<FileUpdateColumn>,
    /// Only the employees whose file lacks a value in one of the columns.
    pub lacking_only: bool,
}

/// CHANGED: the row changes the file (a check says it would, a commit did). UNCHANGED: every filled cell
/// already is the stored value. REJECTED: nothing of the row is saved, `problems` says why.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FileUpdateRowStatus {
    Changed,
    Unchanged,
    Rejected,
}

/// One value a row changes.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FileUpdateChange {
    pub column: FileUpdateColumn,
    /// The stored value before; null when there was none. An account number is masked (last 4 characters).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub old_value: Option<String>,
    /// The value after; null when it is cleared. Masked like `old_value`.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub new_value: Option<String>,
    /// The change moves where the salary is paid: show these apart, before saving.
    pub sensitive: bool,
}

impl std::fmt::Debug for FileUpdateChange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileUpdateChange")
            .field("column", &self.column)
            .finish_non_exhaustive()
    }
}

/// One filled row of the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FileUpdateRow {
    /// The row number in Excel (the headers are row 1).
    pub row: i64,
    pub status: FileUpdateRowStatus,
    /// As typed in the file.
    pub employee_code: String,
    /// Null when the number is unknown or outside the caller's reach.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee_id: Option<Uuid>,
    /// CHANGED only: every value that differs after the row, also one the row did not name (a way of paying
    /// that drops the number of the old one).
    pub changes: Vec<FileUpdateChange>,
    /// Empty unless REJECTED. `field`: `employee_code` (REQUIRED, NOT_FOUND = unknown or outside the caller's
    /// reach), `row` (REPEATED_IN_FILE, OUTDATED = the file changed after the export), `stamp` (REQUIRED,
    /// INVALID_VALUE), or the field of a column as its own endpoint names it (`work_email`,
    /// `national_address.postal_code`, `emergency_contact.phone`, `iban`, …) with that endpoint's code
    /// (INVALID_FORMAT, INVALID_VALUE, REQUIRED, DUPLICATE, NOT_FOR_DESTINATION, CASH_NOT_EXEMPT, …),
    /// NOT_ALLOWED (the caller may not change the column, or may not see it) or CANNOT_CLEAR.
    pub problems: Vec<FieldError>,
}

/// What one file does (commit) or would do (check).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FileUpdateResult {
    /// True: the CHANGED rows are saved. False: a check, nothing was saved.
    pub committed: bool,
    pub changed: i64,
    pub unchanged: i64,
    pub rejected: i64,
    /// Columns of the file the caller may not change: a row that asks for a change of one is rejected, and
    /// when he may not see the column either, a row that fills it at all.
    pub refused_columns: Vec<FileUpdateColumn>,
    pub rows: Vec<FileUpdateRow>,
}

/// The columns of `text` (codes, comma-separated) in the order of the registry; none when nothing is given.
/// 400 `field` INVALID_VALUE for an unknown or repeated code.
pub fn parse_columns(field: &str, text: Option<&str>) -> Result<Vec<FileUpdateColumn>, AppError> {
    let invalid = || AppError::validation(vec![field_error(field, "INVALID_VALUE")]);
    let mut chosen = HashSet::new();
    for code in text.unwrap_or_default().split(',').map(str::trim) {
        if code.is_empty() && text.is_none_or(|text| text.trim().is_empty()) {
            continue;
        }
        let column = FileUpdateColumn::of_code(code).ok_or_else(invalid)?;
        if !chosen.insert(column) {
            return Err(invalid());
        }
    }
    Ok(FileUpdateColumn::ALL
        .iter()
        .copied()
        .filter(|column| chosen.contains(column))
        .collect())
}

/// Who sends or asks for a file: the employees he reads and what he may see and change.
struct Reach {
    reader: ListReader,
}

impl Reach {
    async fn of(ctx: &Ctx<'_>, tx: &mut TenantTx) -> Result<Reach, AppError> {
        Ok(Reach {
            reader: ListReader::of(ctx.caller, tx).await?,
        })
    }

    fn rights(&self) -> Rights {
        self.reader.rights
    }

    fn may_read(&self, column: FileUpdateColumn) -> bool {
        column.may_read(self.rights(), !self.reader.limited())
    }

    /// Both rights of the column's endpoint: what a file may change.
    fn may_change(&self, column: FileUpdateColumn) -> bool {
        self.may_read(column) && column.writer().may_write(self.rights())
    }

    /// 403 unless he may write through at least one of the endpoints.
    async fn must_write(&self, ctx: &Ctx<'_>, tx: &mut TenantTx) -> Result<(), AppError> {
        if Writer::ALL
            .iter()
            .any(|writer| writer.may_write(self.rights()))
        {
            return Ok(());
        }
        // The usual refusal (and its log line) of the right most columns need.
        ctx.caller.require(tx, EMPLOYEE_WRITE).await
    }
}

/// Opens the caller's reach before the body is read, so the file of someone who may not send one is not read.
/// 403 without `people.employee.read` anywhere, or without any of `people.employee.write` and
/// `people.personal.write` for the whole company.
pub async fn begin(ctx: &Ctx<'_>) -> Result<(), AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    let reach = Reach::of(ctx, &mut tx).await?;
    reach.must_write(ctx, &mut tx).await?;
    tx.commit().await?;
    Ok(())
}

/// A cell of the export: an account number masked, a listed code as its Arabic word.
fn shown(column: FileUpdateColumn, value: Option<&str>) -> Cell {
    let Some(value) = value else {
        return Cell::Empty;
    };
    if column.masked() {
        return Cell::text(&mask(value));
    }
    match column.words() {
        Some(words) => Cell::text(sheet::word_of(words, value).unwrap_or(value)),
        None => Cell::text(value),
    }
}

/// A value in the preview: an account number masked.
fn previewed(column: FileUpdateColumn, value: Option<&str>) -> Option<String> {
    value.map(|value| {
        if column.masked() {
            mask(value)
        } else {
            value.to_owned()
        }
    })
}

/// Needs `people.employee.read` at any scope: the employees `filter` finds among those the caller reads in
/// the list, one row each, with the present values of `options.columns` and a stamp. A column asked for by
/// name needs its read right (403 `columns.<CODE>` NOT_ALLOWED); with none named, every column the caller may
/// see. Account numbers are masked. 400 `file` TOO_MANY_ROWS above [`MAX_ROWS`] employees (after the "lacking
/// only" switch) or above [`MAX_EXPORT_SCAN`] before it. Audited (columns and count).
pub async fn export(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    filter: &EmployeeFilter,
    options: &FileUpdateExport,
) -> Result<FileUpdateWorkbook, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    let reach = Reach::of(ctx, &mut tx).await?;
    let chosen: Vec<FileUpdateColumn> = if options.columns.is_empty() {
        FileUpdateColumn::ALL
            .iter()
            .copied()
            .filter(|column| reach.may_read(*column))
            .collect()
    } else {
        let refused: Vec<FieldError> = options
            .columns
            .iter()
            .filter(|column| !reach.may_read(**column))
            .map(|column| field_error(format!("columns.{}", column.code()), "NOT_ALLOWED"))
            .collect();
        if !refused.is_empty() {
            return Err(AppError {
                code: ErrorCode::Forbidden,
                message: "You do not have permission to see some of these columns.".to_owned(),
                details: refused,
            });
        }
        options.columns.clone()
    };
    let covered = ColumnSet::of(&chosen);
    // The list's own query and reach; none of its on-request columns is needed here.
    let filter = EmployeeFilter {
        columns: Vec::new(),
        ..filter.clone()
    };
    let too_many = || AppError::validation(vec![field_error("file", "TOO_MANY_ROWS")]);
    let people = matching(
        &mut tx,
        ctx.keyring,
        &filter,
        &reach.reader,
        &ListStart::First,
        MAX_EXPORT_SCAN + 1,
    )
    .await?;
    if i64::try_from(people.len()).unwrap_or(i64::MAX) > MAX_EXPORT_SCAN {
        return Err(too_many());
    }
    let ids: Vec<Uuid> = people.iter().map(|person| person.id).collect();
    let values = current::load(&mut tx, ctx.keyring, &ids, covered).await?;
    let mut rows = Vec::new();
    for person in &people {
        let Some(values) = values.get(&person.id) else {
            continue;
        };
        if options.lacking_only && !lacks(&chosen, values) {
            continue;
        }
        if rows.len() == MAX_ROWS {
            return Err(too_many());
        }
        let stamp = current::stamp(&mut tx, ctx.keyring, person.id, covered, values).await?;
        rows.push(RowOut {
            code: Cell::text(&person.employee_code),
            name: Cell::text(&person.full_name_ar),
            stamp: Cell::text(&stamp),
            cells: chosen
                .iter()
                .map(|column| shown(*column, values.get(*column)))
                .collect(),
            reason: String::new(),
        });
    }
    let day = today(&mut tx).await?;
    let codes: Vec<&str> = chosen.iter().map(|column| column.code()).collect();
    audit::record(
        &mut tx,
        &Actor::from_principal(&ctx.caller.principal),
        meta,
        AuditEvent {
            action: FILE_UPDATE_EXPORTED,
            entity_type: ENTITY_TYPE,
            entity_id: None,
            before: None,
            after: Some(json!({
                "columns": codes, "row_count": rows.len(), "lacking_only": options.lacking_only,
            })),
        },
    )
    .await?;
    tx.commit().await?;
    render(
        chosen,
        rows,
        false,
        format!("employee-file-update-{day}.xlsx"),
    )
    .await
}

/// One of `columns` is empty where the file should have a value.
fn lacks(columns: &[FileUpdateColumn], values: &Values) -> bool {
    let destination = values
        .get(FileUpdateColumn::SalaryDestination)
        .and_then(destination_of);
    columns
        .iter()
        .any(|column| values.get(*column).is_none() && column.lacking(destination))
}

/// Reads the file on a blocking thread, without a database connection in hand. A panic of the reading library
/// over a malformed file is a refused file, not a failed server.
async fn read(file: Vec<u8>) -> Result<Sheet, AppError> {
    let _place = READERS.acquire().await.map_err(|_| AppError::internal())?;
    let sheet = tokio::task::spawn_blocking(move || sheet::read(&file))
        .await
        .unwrap_or(Err(sheet::Unfit::Gate(files::workbook::Refusal::NotXlsx)))?;
    Ok(sheet)
}

async fn render(
    columns: Vec<FileUpdateColumn>,
    rows: Vec<RowOut>,
    with_reasons: bool,
    file_name: String,
) -> Result<FileUpdateWorkbook, AppError> {
    let bytes = tokio::task::spawn_blocking(move || sheet::write(&columns, &rows, with_reasons))
        .await
        .map_err(|_| AppError::internal())??;
    Ok(FileUpdateWorkbook { file_name, bytes })
}

/// Locks the employee rows `ids` in the order of their ids (one order for every file, so two requests never
/// wait on each other in a circle). One that is gone is simply not locked.
async fn lock_employees(tx: &mut TenantTx, ids: &[Uuid]) -> Result<(), AppError> {
    sqlx::query(
        "SELECT id FROM employees WHERE tenant_id = $1 AND id = ANY($2) ORDER BY id FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(ids)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("lock employees of a file update"))?;
    Ok(())
}

/// One file update at a time per company: two at once would wait on each other's employee rows.
async fn lock_updates(tx: &mut TenantTx) -> Result<(), AppError> {
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('people.file_update:' || $1::text, 0))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .execute(&mut **tx)
    .await
    .map_err(query_failed("lock file update"))?;
    Ok(())
}

/// A step of the two savepoints: the one around a row and the one around a whole check.
#[derive(Debug, Clone, Copy)]
enum Mark {
    Row,
    UndoRow,
    KeepRow,
    Check,
    UndoCheck,
}

/// A fixed statement about a savepoint (no value is ever part of it).
async fn savepoint(tx: &mut TenantTx, mark: Mark) -> Result<(), AppError> {
    let statement = match mark {
        Mark::Row => sqlx::query("SAVEPOINT file_update_row"),
        Mark::UndoRow => sqlx::query("ROLLBACK TO SAVEPOINT file_update_row"),
        Mark::KeepRow => sqlx::query("RELEASE SAVEPOINT file_update_row"),
        Mark::Check => sqlx::query("SAVEPOINT file_update_check"),
        Mark::UndoCheck => sqlx::query("ROLLBACK TO SAVEPOINT file_update_check"),
    };
    statement
        .execute(&mut **tx)
        .await
        .map_err(query_failed("file update savepoint"))?;
    Ok(())
}

/// A row after the run.
struct Judged {
    line: u32,
    employee_code: String,
    employee: Option<Uuid>,
    status: FileUpdateRowStatus,
    changes: Vec<FileUpdateChange>,
    problems: Vec<FieldError>,
}

struct Run {
    refused_columns: Vec<FileUpdateColumn>,
    rows: Vec<Judged>,
}

impl Run {
    fn count(&self, status: FileUpdateRowStatus) -> i64 {
        let count = self.rows.iter().filter(|row| row.status == status).count();
        i64::try_from(count).unwrap_or(i64::MAX)
    }

    fn result(self, committed: bool) -> FileUpdateResult {
        FileUpdateResult {
            committed,
            changed: self.count(FileUpdateRowStatus::Changed),
            unchanged: self.count(FileUpdateRowStatus::Unchanged),
            rejected: self.count(FileUpdateRowStatus::Rejected),
            refused_columns: self.refused_columns,
            rows: self
                .rows
                .into_iter()
                .map(|row| FileUpdateRow {
                    row: i64::from(row.line),
                    status: row.status,
                    employee_code: row.employee_code,
                    employee_id: row.employee,
                    changes: row.changes,
                    problems: row.problems,
                })
                .collect(),
        }
    }
}

/// What the cells of a row ask for, against the values stored now. A cell that asks for a change of a column
/// the caller may not change is a problem, and so is any filled cell of a column he may not see; a cell that
/// is no text, and a word that is not on the column's list.
fn wants(
    reach: &Reach,
    columns: &[FileUpdateColumn],
    row: &SheetRow,
    values: &Values,
    problems: &mut Vec<FieldError>,
) -> Wanted {
    let mut wanted = Wanted::default();
    for column in columns {
        let typed = match row.cell(*column) {
            Cell::Empty => continue,
            // He cannot see what is stored: whatever the cell holds, it is not his to send.
            _ if !reach.may_read(*column) => {
                problems.push(field_error(column.field(), "NOT_ALLOWED"));
                continue;
            }
            Cell::Unreadable => {
                problems.push(field_error(column.field(), "INVALID_VALUE"));
                continue;
            }
            Cell::Text(typed) => typed.as_str(),
        };
        let stored = values.get(*column);
        // A column he sees but may not change is fine as long as its cell asks for nothing.
        let mut ask = |want: Want| {
            if reach.may_change(*column) {
                wanted.set(*column, want);
            } else {
                problems.push(field_error(column.field(), "NOT_ALLOWED"));
            }
        };
        if typed == CLEAR_MARK {
            if stored.is_some() {
                ask(Want::Clear);
            }
            continue;
        }
        let value = match column.words() {
            None => typed,
            Some(words) => match sheet::word_code(words, typed) {
                Some(code) => code,
                None => {
                    problems.push(field_error(column.field(), "INVALID_VALUE"));
                    continue;
                }
            },
        };
        // The value as exported asks for nothing: the stored text, or its mask for an account number.
        let as_exported = stored == Some(value)
            || (column.masked() && stored.is_some_and(|stored| mask(stored) == value));
        if !as_exported {
            ask(Want::Set(value.to_owned()));
        }
    }
    wanted
}

/// The values of `shown` that differ between `before` and `after`.
fn changes_of(shown: ColumnSet, before: &Values, after: &Values) -> Vec<FileUpdateChange> {
    shown
        .columns()
        .filter(|column| before.get(*column) != after.get(*column))
        .map(|column| FileUpdateChange {
            column,
            old_value: previewed(column, before.get(column)),
            new_value: previewed(column, after.get(column)),
            sensitive: column.sensitive(),
        })
        .collect()
}

/// Every row checked and, when good, written in `tx` through the single-employee writers. The caller commits
/// (commit) or rolls back to its savepoint (check, rejected rows). `Err` = the request fails as a whole.
async fn run(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    follows: &dyn ServiceDates,
    sheet: &Sheet,
) -> Result<Run, AppError> {
    let reach = Reach::of(ctx, tx).await?;
    reach.must_write(ctx, tx).await?;
    lock_updates(tx).await?;
    // Once, before any employee row is locked (see `ServiceDates::before_change`).
    follows.before_change(tx).await?;

    let code_of = |row: &SheetRow| row.code.as_text().unwrap_or_default().to_owned();
    let mut times: HashMap<String, usize> = HashMap::new();
    for row in &sheet.rows {
        *times.entry(code_of(row)).or_default() += 1;
    }
    let codes: Vec<String> = times
        .keys()
        .filter(|code| !code.is_empty())
        .cloned()
        .collect();
    // An unknown number and one outside the caller's reach are both absent.
    let staff: HashMap<String, Uuid> = crate::directory::employees_by_code(tx, &codes)
        .await?
        .into_iter()
        .filter(|(_, id)| reach.reader.scope.covers(*id))
        .collect();

    let readable: Vec<FileUpdateColumn> = sheet
        .columns
        .iter()
        .copied()
        .filter(|column| reach.may_read(*column))
        .collect();
    // What is read: the columns of the file the caller sees, and those the stamps of its rows cover.
    let stamped = sheet
        .rows
        .iter()
        .filter_map(|row| row.stamp.as_text().and_then(current::stamp_columns))
        .fold(ColumnSet::default(), ColumnSet::with);
    let read = ColumnSet::of(&readable).with(stamped);
    // Every employee whose row fills a cell is locked BEFORE anything of him is read: what the row is compared
    // with, what its stamp is checked against and what the writers lay the cells over is then what is stored
    // when the row is written, and stays so until the end. A save made on the screen meanwhile is either seen
    // (the row is OUTDATED) or waits; it is never written over.
    let asking: BTreeSet<Uuid> = sheet
        .rows
        .iter()
        .filter(|row| !row.cells.iter().all(Cell::is_empty))
        .filter_map(|row| staff.get(&code_of(row)).copied())
        .collect();
    let asking: Vec<Uuid> = asking.into_iter().collect();
    lock_employees(tx, &asking).await?;
    let stored = current::load(tx, ctx.keyring, &asking, read).await?;
    // The preview shows only what the caller may see.
    let visible: Vec<FileUpdateColumn> = current::read_with(read)
        .columns()
        .filter(|column| reach.may_read(*column))
        .collect();
    let visible = ColumnSet::of(&visible);

    let mut rows = Vec::with_capacity(sheet.rows.len());
    for row in &sheet.rows {
        let employee_code = code_of(row);
        let mut problems = Vec::new();
        let employee = if employee_code.is_empty() {
            problems.push(field_error("employee_code", "REQUIRED"));
            None
        } else {
            let found = staff.get(&employee_code).copied();
            if found.is_none() {
                problems.push(field_error("employee_code", "NOT_FOUND"));
            } else if times.get(&employee_code).is_some_and(|times| *times > 1) {
                problems.push(field_error("row", "REPEATED_IN_FILE"));
            }
            found
        };
        let before = employee.and_then(|id| stored.get(&id));
        let mut judged = Judged {
            line: row.line,
            employee_code,
            employee,
            status: FileUpdateRowStatus::Rejected,
            changes: Vec::new(),
            problems: Vec::new(),
        };
        let Some(employee) = employee else {
            judged.problems = problems;
            rows.push(judged);
            continue;
        };
        let Some(before) = before else {
            // No cell is filled (he was not locked or read), or he left the records since his number was found.
            if problems.is_empty() && row.cells.iter().all(Cell::is_empty) {
                judged.status = FileUpdateRowStatus::Unchanged;
            } else if problems.is_empty() {
                problems.push(field_error("employee_code", "NOT_FOUND"));
            }
            judged.problems = problems;
            rows.push(judged);
            continue;
        };
        let wanted = wants(&reach, &sheet.columns, row, before, &mut problems);
        if problems.is_empty() && wanted.columns() == ColumnSet::default() {
            judged.status = FileUpdateRowStatus::Unchanged;
            rows.push(judged);
            continue;
        }
        if !problems.is_empty() {
            judged.problems = problems;
            rows.push(judged);
            continue;
        }
        // The row asks for something: a change is written only over the values its export showed.
        let stale = match row.stamp.as_text() {
            None => Some(field_error(
                "stamp",
                if row.stamp.is_empty() {
                    "REQUIRED"
                } else {
                    "INVALID_VALUE"
                },
            )),
            Some(stamp) if current::stamp_columns(stamp).is_none() => {
                Some(field_error("stamp", "INVALID_VALUE"))
            }
            Some(stamp) => {
                if current::stamp_is_current(tx, ctx.keyring, employee, stamp, before).await? {
                    None
                } else {
                    Some(field_error("row", "OUTDATED"))
                }
            }
        };
        savepoint(tx, Mark::Row).await?;
        match apply::apply(tx, ctx, meta, follows, employee, &wanted).await {
            Ok(()) => {
                let after = current::load(tx, ctx.keyring, &[employee], read)
                    .await?
                    .remove(&employee)
                    .ok_or_else(AppError::internal)?;
                if before == &after {
                    // What the row asks for is what is stored (the same file sent again, a value typed as it
                    // is): nothing of it is kept, whatever its stamp says.
                    savepoint(tx, Mark::UndoRow).await?;
                    judged.status = FileUpdateRowStatus::Unchanged;
                } else if let Some(stale) = stale {
                    savepoint(tx, Mark::UndoRow).await?;
                    judged.problems = vec![stale];
                } else {
                    savepoint(tx, Mark::KeepRow).await?;
                    judged.changes = changes_of(visible, before, &after);
                    judged.status = FileUpdateRowStatus::Changed;
                }
            }
            Err(error) => {
                savepoint(tx, Mark::UndoRow).await?;
                judged.problems = match error.code {
                    // A row that is not over the values of its export is told so first.
                    ErrorCode::ValidationFailed | ErrorCode::Conflict | ErrorCode::NotFound
                        if stale.is_some() =>
                    {
                        stale.into_iter().collect()
                    }
                    ErrorCode::ValidationFailed | ErrorCode::Conflict
                        if !error.details.is_empty() =>
                    {
                        error.details
                    }
                    // He left the company's records while the file was read.
                    ErrorCode::NotFound => vec![field_error("employee_code", "NOT_FOUND")],
                    _ => return Err(error),
                };
            }
        }
        rows.push(judged);
    }
    Ok(Run {
        refused_columns: sheet
            .columns
            .iter()
            .copied()
            .filter(|column| !reach.may_change(*column))
            .collect(),
        rows,
    })
}

fn codes_of(columns: &[FileUpdateColumn]) -> Vec<&'static str> {
    columns.iter().map(|column| column.code()).collect()
}

/// Needs `people.employee.read` and one of `people.employee.write`, `people.personal.write` (403 before the
/// file is read, [`begin`]). The file as a whole is refused with 413 (too large), 415 (not an `.xlsx`, or one
/// with macros or embedded objects) or 400 (no rows, too many rows, missing or repeated columns). Otherwise:
/// what every row would change, old and new value, and the rejected rows with their problems. Nothing is
/// saved: the writes of the single-employee endpoints run and are rolled back. Audited (the preview shows
/// present values: columns and counts).
pub async fn check(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    file: Vec<u8>,
    follows: &dyn ServiceDates,
) -> Result<FileUpdateResult, AppError> {
    let sheet = read(file).await?;
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    savepoint(&mut tx, Mark::Check).await?;
    let run = run(&mut tx, ctx, meta, follows, &sheet).await?;
    savepoint(&mut tx, Mark::UndoCheck).await?;
    let result = run.result(false);
    audit::record(
        &mut tx,
        &Actor::from_principal(&ctx.caller.principal),
        meta,
        AuditEvent {
            action: FILE_UPDATE_CHECKED,
            entity_type: ENTITY_TYPE,
            entity_id: None,
            before: None,
            after: Some(json!({
                "columns": codes_of(&sheet.columns), "changed": result.changed,
                "unchanged": result.unchanged, "rejected": result.rejected,
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(result)
}

/// The same file as [`check`], with the same rights and refusals: every good row is saved through the writer
/// of its single-employee endpoint, all in one transaction (everything of the good rows, or nothing when the
/// request fails); a rejected row saves nothing of itself. Audited once for the file (counts, the columns and
/// the ids of the changed employees), beside the audit rows of each employee's own change.
pub async fn commit(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    file: Vec<u8>,
    follows: &dyn ServiceDates,
) -> Result<FileUpdateResult, AppError> {
    let sheet = read(file).await?;
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    let run = run(&mut tx, ctx, meta, follows, &sheet).await?;
    let result = run.result(true);
    let changed: Vec<Uuid> = result
        .rows
        .iter()
        .filter(|row| row.status == FileUpdateRowStatus::Changed)
        .filter_map(|row| row.employee_id)
        .collect();
    audit::record(
        &mut tx,
        &Actor::from_principal(&ctx.caller.principal),
        meta,
        AuditEvent {
            action: FILE_UPDATE_COMMITTED,
            entity_type: ENTITY_TYPE,
            entity_id: None,
            before: None,
            after: Some(json!({
                "columns": codes_of(&sheet.columns), "changed": result.changed,
                "unchanged": result.unchanged, "rejected": result.rejected, "employee_ids": changed,
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(result)
}

/// The rejected rows of this file, as typed, each with its reason in Arabic as the last column; the same run
/// as [`check`], so after a commit of the same file these are the rows it did not save. No rejected row: a
/// file with the headers only. Saves nothing and shows no stored value.
pub async fn rejected(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    file: Vec<u8>,
    follows: &dyn ServiceDates,
) -> Result<FileUpdateWorkbook, AppError> {
    let sheet = read(file).await?;
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    let run = run(&mut tx, ctx, meta, follows, &sheet).await?;
    tx.rollback().await?;
    let by_line: HashMap<u32, &SheetRow> = sheet.rows.iter().map(|row| (row.line, row)).collect();
    let out: Vec<RowOut> = run
        .rows
        .iter()
        .filter(|judged| judged.status == FileUpdateRowStatus::Rejected)
        .filter_map(|judged| {
            by_line.get(&judged.line).map(|row| RowOut {
                code: row.code.clone(),
                name: row.name.clone(),
                stamp: row.stamp.clone(),
                cells: sheet
                    .columns
                    .iter()
                    .map(|column| row.cell(*column).clone())
                    .collect(),
                reason: sheet::reason(&judged.problems),
            })
        })
        .collect();
    render(
        sheet.columns.clone(),
        out,
        true,
        "employee-file-update-rejected.xlsx".to_owned(),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use FileUpdateColumn as C;

    #[test]
    fn columns_parse_into_the_order_of_the_file_and_refuse_unknown_or_repeated_codes() {
        assert_eq!(parse_columns("columns", None).unwrap(), []);
        assert_eq!(parse_columns("columns", Some("  ")).unwrap(), []);
        assert_eq!(
            parse_columns("columns", Some("IBAN, WORK_EMAIL")).unwrap(),
            [C::WorkEmail, C::Iban]
        );
        for bad in ["SALARY", "IBAN,IBAN", "IBAN,", "iban"] {
            let error = parse_columns("columns", Some(bad)).unwrap_err();
            assert_eq!(error.details[0].field, "columns", "{bad}");
            assert_eq!(error.details[0].code, "INVALID_VALUE", "{bad}");
        }
    }

    #[test]
    fn an_account_number_is_masked_in_the_file_and_in_the_preview() {
        let iban = "SA4420000001234567891234";
        assert_eq!(
            shown(C::Iban, Some(iban)).as_text(),
            Some("********************1234")
        );
        assert_eq!(
            previewed(C::Iban, Some(iban)).as_deref(),
            Some("********************1234")
        );
        assert_eq!(
            previewed(C::Mobile, Some("0500000000")).as_deref(),
            Some("0500000000")
        );
        assert_eq!(
            shown(C::SalaryDestination, Some("PAYROLL_CARD")).as_text(),
            Some("بطاقة رواتب")
        );
        assert!(shown(C::Iban, None).is_empty());
    }
}
