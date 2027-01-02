//! What the last saved file of entries of a run did (T-0280 S5, migration 0147): when, by whom, the counts, and the refused rows
//! so that they can be corrected later.
//!
//! - Written by [`crate::entry_import::save`] when it saves something, one record per run: the next file replaces it. A file sent
//!   again saves nothing and changes nothing here.
//! - A refused row is its number in the file, the employee number and the reason codes. Never an amount, a name or a note. What
//!   stands in the number column and has no digit is no number, maybe a name, so it is not kept.
//! - The rows are of use while the run can take entries: they are read for an open run only, and the lock empties them for good.
//!   The counts stay. Deleting or skipping the run deletes all of it.

use std::collections::HashMap;

use access::Caller;
use chrono::{DateTime, Utc};
use db::TenantTx;
use kernel::{AppError, EmployeeRef, FieldError, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::entry_import::{EntryFileRow, EntryFileSaved};
use crate::group_rights::{GroupRight, on_run};
use crate::runs::{PayrollRun, load};
use crate::{Payroll, query_failed};

/// The last file of entries that was saved in the run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunEntryFile {
    pub at: Timestamp,
    /// Who saved it, by his employee record today; null when the user has none.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub by: Option<EmployeeRef>,
    /// Entries it added.
    pub saved: i64,
    /// Rows the run already held.
    pub already_saved: i64,
    /// Rows that were not saved. Which ones: `listRefusedPayrollEntries`, while the run is open.
    pub refused: i64,
}

/// The refused rows of the last saved file of a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EntryFileRefusals {
    /// `last_entry_file.at` of the run; null when no file was saved. Another value than the one shown: a newer file was saved.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub at: Option<Timestamp>,
    /// In the order of the file. Empty when every row was taken, and when the run was locked since.
    pub items: Vec<EntryFileRefusal>,
}

/// One row that was not saved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EntryFileRefusal {
    /// The row number in Excel (the headers are row 1).
    pub row: i64,
    /// As typed in the file; null when the cell was empty or held no number.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee_code: Option<String>,
    /// Why, as in `problems` of the check.
    pub problems: Vec<FieldError>,
}

/// A refused row as stored.
#[derive(Deserialize)]
struct StoredRow {
    row: i64,
    employee_code: Option<String>,
    problems: Vec<StoredProblem>,
}

#[derive(Deserialize)]
struct StoredProblem {
    field: String,
    code: String,
}

/// Needs `payroll.run.edit_amounts` or a role in the run's pay group that gives it, as the upload: a refused row can name somebody
/// of another pay group. 404 unknown run.
pub async fn refusals(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
) -> Result<EntryFileRefusals, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::EditAmounts, run_id).await?;
    let run = load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let stored: Option<(DateTime<Utc>, Value)> = sqlx::query_as(
        "SELECT saved_at, refused_rows FROM payroll_run_entry_files WHERE tenant_id = $1 AND run_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("read the refused rows of a file"))?;
    tx.commit().await?;
    let Some((at, rows)) = stored else {
        return Ok(EntryFileRefusals {
            at: None,
            items: Vec::new(),
        });
    };
    let rows: Vec<StoredRow> = if run.status.is_open() {
        serde_json::from_value(rows).map_err(|_| AppError::internal())?
    } else {
        Vec::new()
    };
    Ok(EntryFileRefusals {
        at: Some(Timestamp::from_datetime(at)),
        items: rows
            .into_iter()
            .map(|row| EntryFileRefusal {
                row: row.row,
                employee_code: row.employee_code,
                problems: row
                    .problems
                    .into_iter()
                    .map(|problem| FieldError {
                        field: problem.field,
                        code: problem.code,
                    })
                    .collect(),
            })
            .collect(),
    })
}

/// Keeps what a file did in place of the one before. The caller holds the run.
pub(crate) async fn keep<'a>(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    run_id: Uuid,
    result: &EntryFileSaved,
    refused: impl Iterator<Item = &'a EntryFileRow>,
) -> Result<(), AppError> {
    let rows: Vec<Value> = refused
        .map(|row| {
            json!({
                "row": row.row, "employee_code": number_of(&row.employee_code), "problems": row.problems,
            })
        })
        .collect();
    let count = |rows: i64| i32::try_from(rows).map_err(|_| AppError::internal());
    sqlx::query(
        "INSERT INTO payroll_run_entry_files (tenant_id, run_id, saved_by_membership_id, saved, already_saved, refused, \
           refused_rows) VALUES ($1, $2, $3, $4, $5, $6, $7) \
         ON CONFLICT (tenant_id, run_id) DO UPDATE SET saved_by_membership_id = EXCLUDED.saved_by_membership_id, \
           saved_at = now(), saved = EXCLUDED.saved, already_saved = EXCLUDED.already_saved, refused = EXCLUDED.refused, \
           refused_rows = EXCLUDED.refused_rows",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(caller.principal.membership_id)
    .bind(count(result.saved)?)
    .bind(count(result.already_saved)?)
    .bind(count(result.refused)?)
    .bind(Value::from(rows))
    .execute(&mut **tx)
    .await
    .map_err(query_failed("keep what a file of entries did"))?;
    Ok(())
}

/// What was typed as the employee number, when it can be one.
fn number_of(typed: &str) -> Option<&str> {
    let typed = typed.trim();
    (typed.chars().count() <= 30 && typed.chars().any(char::is_numeric)).then_some(typed)
}

/// Fills [`PayrollRun::last_entry_file`].
pub(crate) async fn fill(tx: &mut TenantTx, runs: &mut [PayrollRun]) -> Result<(), AppError> {
    type Row = (Uuid, DateTime<Utc>, Uuid, i32, i32, i32);
    let ids: Vec<Uuid> = runs.iter().map(|run| run.id).collect();
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT run_id, saved_at, saved_by_membership_id, saved, already_saved, refused FROM payroll_run_entry_files \
         WHERE tenant_id = $1 AND run_id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the last files of runs"))?;
    if rows.is_empty() {
        return Ok(());
    }
    let members: Vec<Uuid> = rows.iter().map(|(_, _, by, ..)| *by).collect();
    let names = people::insights::refs_by_employee_or_membership(tx, &members).await?;
    let mut files: HashMap<Uuid, RunEntryFile> = rows
        .into_iter()
        .map(|(run, at, by, saved, already_saved, refused)| {
            let file = RunEntryFile {
                at: Timestamp::from_datetime(at),
                by: names.get(&by).cloned(),
                saved: saved.into(),
                already_saved: already_saved.into(),
                refused: refused.into(),
            };
            (run, file)
        })
        .collect();
    for run in runs {
        run.last_entry_file = files.remove(&run.id);
    }
    Ok(())
}

/// The run was locked: nobody corrects a row any more. The counts stay.
pub(crate) async fn forget_rows(tx: &mut TenantTx, run_id: Uuid) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE payroll_run_entry_files SET refused_rows = '[]' WHERE tenant_id = $1 AND run_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("empty the refused rows of a locked run"))?;
    Ok(())
}

/// The run was skipped: its entries are gone, so nothing is left to say about the file.
pub(crate) async fn delete_of_run(tx: &mut TenantTx, run_id: Uuid) -> Result<(), AppError> {
    sqlx::query("DELETE FROM payroll_run_entry_files WHERE tenant_id = $1 AND run_id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(run_id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("delete what a file of a skipped run did"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_can_be_an_employee_number_is_kept() {
        assert_eq!(number_of(" E001 "), Some("E001"));
        assert_eq!(number_of("٠٠٣"), Some("٠٠٣"));
        for typed in ["", "موظف تجريبي", "Synthetic Employee", &"1".repeat(31)] {
            assert_eq!(number_of(typed), None, "{typed}");
        }
    }
}
