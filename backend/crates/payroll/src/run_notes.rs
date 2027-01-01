//! Notes of the payroll team on one person in one run (T-0280 S5, migration 0141): why an amount was changed, what is still to
//! be checked.
//!
//! - For whoever reads the run. Never on a payslip, in a notice, in a file for the bank or in the audit log, and the employee
//!   does not see them in his own pages. No amount follows from a note, so writing one asks for no new calculation.
//! - Written, changed and deleted by whoever may edit the amounts of the run ([`GroupRight::EditAmounts`]), also a note of
//!   somebody else: the note says who wrote it and who changed it last. Only while the run is open, under its row lock; in a
//!   run that was sent, approved or locked they are read only, and a reopened run is open again.
//! - Nobody reads or writes the notes on himself, whatever his right: 403 `employee_id` OWN_PAYSLIP, and the table counts none for
//!   him (q1022-1).
//! - They belong to the run: deleting or skipping it deletes them.

use std::collections::{BTreeSet, HashMap};

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Utc};
use db::TenantTx;
use kernel::{AppError, EmployeeRef, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::corrections::refuse_own;
use crate::group_rights::{GroupRight, may_on_run, on_run};
use crate::pay_group_people::STALE_VERSION;
use crate::runs::{PayrollRun, load, lock_status, not_open};
use crate::{Payroll, conflict, invalid, query_failed};

pub const NOTE_CREATED: Action = Action::new("payroll.run_note.create");
pub const NOTE_UPDATED: Action = Action::new("payroll.run_note.update");
pub const NOTE_DELETED: Action = Action::new("payroll.run_note.delete");

const MAX_TEXT: usize = 2000;
/// Notes on one person in one run.
const MAX_NOTES: i64 = 100;

/// The notes on one person in one run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollRunNoteList {
    pub run_id: Uuid,
    pub employee_id: Uuid,
    /// Newest first.
    pub items: Vec<PayrollRunNote>,
    /// The run is open and the caller may write notes in it.
    pub may_add: bool,
}

/// A note of the payroll team. The employee never sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollRunNote {
    pub id: Uuid,
    pub text: String,
    /// Who wrote it, by his employee record today; null when the user has none.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub created_by: Option<EmployeeRef>,
    pub created_at: Timestamp,
    /// Who changed it last; null when nobody did, and when the user has no employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub updated_by: Option<EmployeeRef>,
    /// When it was changed last; null when nobody did.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub updated_at: Option<Timestamp>,
    /// Sent back as `expected_version`.
    pub version: i32,
    /// The caller may change and delete it now.
    pub may_change: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayrollRunNoteInput {
    /// 1–2,000 characters, line breaks allowed.
    pub text: String,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayrollRunNotePatch {
    /// The `version` that was read.
    pub expected_version: i32,
    /// 1–2,000 characters, line breaks allowed.
    pub text: String,
}

/// Whose notes of which run.
#[derive(Debug, Clone, Copy)]
pub struct NotePlace {
    pub run_id: Uuid,
    pub employee_id: Uuid,
}

/// Needs `payroll.run.read` or a role in the run's pay group. 404 unknown run, or a person who is not in it; 403
/// `employee_id` OWN_PAYSLIP for one's own.
pub async fn list(
    module: &Payroll,
    caller: &Caller<'_>,
    place: NotePlace,
) -> Result<PayrollRunNoteList, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::View, place.run_id).await?;
    refuse_own(&mut tx, caller, place.employee_id).await?;
    let run = load(&mut tx, place.run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    in_run(&mut tx, &run, place.employee_id).await?;
    let writes = may_on_run(&mut tx, caller, GroupRight::EditAmounts, place.run_id).await?;
    let may_add = writes && run.status.is_open();
    let rows = rows(&mut tx, place, None).await?;
    let items = shown(module, &mut tx, rows, may_add).await?;
    tx.commit().await?;
    Ok(PayrollRunNoteList {
        run_id: place.run_id,
        employee_id: place.employee_id,
        items,
        may_add,
    })
}

/// Needs `payroll.run.edit_amounts` or a role in the run's pay group that gives it. 404 as [`list`]; 409 `status` RUN_NOT_OPEN;
/// 400 `text` REQUIRED, TOO_LONG, INVALID_VALUE; 409 `text` TOO_MANY. Audited without the text.
pub async fn create(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    place: NotePlace,
    input: &PayrollRunNoteInput,
) -> Result<PayrollRunNote, AppError> {
    let mut tx = begin_change(module, caller, place).await?;
    let text = text_checked(&input.text)?;
    let there: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM payroll_run_notes WHERE tenant_id = $1 AND run_id = $2 AND employee_id = $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(place.run_id)
    .bind(place.employee_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("count the notes of a person in a run"))?;
    if there >= MAX_NOTES {
        return Err(conflict(
            "There are already as many notes on this person in this run as can be kept.",
            "text",
            "TOO_MANY",
        ));
    }
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_run_notes (tenant_id, run_id, employee_id, body, created_by_membership_id) \
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(place.run_id)
    .bind(place.employee_id)
    .bind(&text)
    .bind(caller.principal.membership_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("insert a note of a payroll run"))?;
    record(&mut tx, caller, meta, NOTE_CREATED, place, id).await?;
    let note = one(module, &mut tx, place, id).await?;
    tx.commit().await?;
    Ok(note)
}

/// Rights and errors as [`create`]; 404 also for an unknown note; 409 `expected_version` STALE_VERSION. The same text again
/// changes nothing. Audited without the text.
pub async fn update(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    place: NotePlace,
    id: Uuid,
    patch: &PayrollRunNotePatch,
) -> Result<PayrollRunNote, AppError> {
    let mut tx = begin_change(module, caller, place).await?;
    let before = held(&mut tx, place, id, patch.expected_version).await?;
    let text = text_checked(&patch.text)?;
    if before.body != text {
        sqlx::query(
            "UPDATE payroll_run_notes SET body = $3, updated_by_membership_id = $4, updated_at = now(), \
             version = version + 1 WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .bind(&text)
        .bind(caller.principal.membership_id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("change a note of a payroll run"))?;
        record(&mut tx, caller, meta, NOTE_UPDATED, place, id).await?;
    }
    let note = one(module, &mut tx, place, id).await?;
    tx.commit().await?;
    Ok(note)
}

/// Rights and errors as [`update`]. Audited without the text.
pub async fn delete(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    place: NotePlace,
    id: Uuid,
    expected_version: i32,
) -> Result<(), AppError> {
    let mut tx = begin_change(module, caller, place).await?;
    held(&mut tx, place, id, expected_version).await?;
    sqlx::query("DELETE FROM payroll_run_notes WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("delete a note of a payroll run"))?;
    record(&mut tx, caller, meta, NOTE_DELETED, place, id).await?;
    tx.commit().await?;
    Ok(())
}

/// How many notes each person of the run has; nobody without one, and not the caller himself.
pub(crate) async fn counts(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    run_id: Uuid,
) -> Result<HashMap<Uuid, i64>, AppError> {
    let rows: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT employee_id, count(*) FROM payroll_run_notes WHERE tenant_id = $1 AND run_id = $2 GROUP BY employee_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("count the notes of a run"))?;
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    let others = rows.into_iter().filter(|(id, _)| Some(*id) != own);
    Ok(others.collect())
}

/// Deletes every note of a run that is skipped or deleted; the caller holds the run. Returns how many.
pub(crate) async fn delete_of_run(tx: &mut TenantTx, run_id: Uuid) -> Result<u64, AppError> {
    let done = sqlx::query("DELETE FROM payroll_run_notes WHERE tenant_id = $1 AND run_id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(run_id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("delete the notes of a run"))?;
    Ok(done.rows_affected())
}

// --- helpers -------------------------------------------------------------------------------------

/// A transaction that holds the open run, for a caller who may write its notes, about somebody who is in it.
async fn begin_change(
    module: &Payroll,
    caller: &Caller<'_>,
    place: NotePlace,
) -> Result<TenantTx, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::EditAmounts, place.run_id).await?;
    refuse_own(&mut tx, caller, place.employee_id).await?;
    let run = lock_status(&mut tx, place.run_id).await?;
    in_run(&mut tx, &run, place.employee_id).await?;
    if !run.status.is_open() {
        return Err(not_open());
    }
    Ok(tx)
}

/// 404 for somebody who is not in the run: no payslip, no note, and not one of the people an open run is made for.
async fn in_run(tx: &mut TenantTx, run: &PayrollRun, employee_id: Uuid) -> Result<(), AppError> {
    let there: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_payslips WHERE tenant_id = $1 AND run_id = $2 AND employee_id = $3) \
             OR EXISTS (SELECT 1 FROM payroll_run_notes WHERE tenant_id = $1 AND run_id = $2 AND employee_id = $3)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run.id)
    .bind(employee_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find a person in a run"))?;
    if there {
        return Ok(());
    }
    if run.status.is_open() {
        let crew = crate::pay_groups::crew(tx, run, Some(employee_id)).await?;
        if !crew.is_empty() {
            return Ok(());
        }
    }
    Err(AppError::not_found())
}

/// The text as it is stored: no blanks around it, `\n` between lines.
fn text_checked(text: &str) -> Result<String, AppError> {
    let text = text.replace("\r\n", "\n");
    let text = text.trim();
    if text.is_empty() {
        return Err(invalid("text", "REQUIRED"));
    }
    if text.chars().count() > MAX_TEXT {
        return Err(invalid("text", "TOO_LONG"));
    }
    if text
        .chars()
        .any(|c| c.is_control() && c != '\n' && c != '\t')
    {
        return Err(invalid("text", "INVALID_VALUE"));
    }
    Ok(text.to_owned())
}

#[derive(Debug, sqlx::FromRow)]
struct NoteRow {
    id: Uuid,
    body: String,
    created_by_membership_id: Uuid,
    created_at: DateTime<Utc>,
    updated_by_membership_id: Option<Uuid>,
    updated_at: Option<DateTime<Utc>>,
    version: i32,
}

/// The notes of a place, or only `id` of them: newest first.
async fn rows(
    tx: &mut TenantTx,
    place: NotePlace,
    id: Option<Uuid>,
) -> Result<Vec<NoteRow>, AppError> {
    sqlx::query_as(
        "SELECT id, body, created_by_membership_id, created_at, updated_by_membership_id, updated_at, version \
         FROM payroll_run_notes WHERE tenant_id = $1 AND run_id = $2 AND employee_id = $3 \
           AND ($4::uuid IS NULL OR id = $4) ORDER BY created_at DESC, id DESC",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(place.run_id)
    .bind(place.employee_id)
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the notes of a person in a run"))
}

/// The note as it stands in the version that was read. The run is held, so nobody changes it meanwhile.
async fn held(
    tx: &mut TenantTx,
    place: NotePlace,
    id: Uuid,
    expected_version: i32,
) -> Result<NoteRow, AppError> {
    let row = rows(tx, place, Some(id)).await?.pop();
    let row = row.ok_or_else(AppError::not_found)?;
    if row.version != expected_version {
        return Err(conflict(
            "Somebody changed this note since you read it. Read it again.",
            "expected_version",
            STALE_VERSION,
        ));
    }
    Ok(row)
}

/// One note for somebody who just wrote it.
async fn one(
    module: &Payroll,
    tx: &mut TenantTx,
    place: NotePlace,
    id: Uuid,
) -> Result<PayrollRunNote, AppError> {
    let rows = rows(tx, place, Some(id)).await?;
    let note = shown(module, tx, rows, true).await?.pop();
    note.ok_or_else(AppError::internal)
}

async fn shown(
    module: &Payroll,
    tx: &mut TenantTx,
    rows: Vec<NoteRow>,
    may_change: bool,
) -> Result<Vec<PayrollRunNote>, AppError> {
    let members: BTreeSet<Uuid> = rows
        .iter()
        .flat_map(|row| {
            [
                Some(row.created_by_membership_id),
                row.updated_by_membership_id,
            ]
        })
        .flatten()
        .collect();
    let members: Vec<Uuid> = members.into_iter().collect();
    let names = module.attendance.approvals.org.names(tx, &members).await?;
    Ok(rows
        .into_iter()
        .map(|row| PayrollRunNote {
            id: row.id,
            text: row.body,
            created_by: names.get(&row.created_by_membership_id).cloned(),
            created_at: Timestamp::from_datetime(row.created_at),
            updated_by: row
                .updated_by_membership_id
                .and_then(|id| names.get(&id).cloned()),
            updated_at: row.updated_at.map(Timestamp::from_datetime),
            version: row.version,
            may_change,
        })
        .collect())
}

/// Who wrote, changed or deleted a note on whom, never what it says.
async fn record(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    action: Action,
    place: NotePlace,
    id: Uuid,
) -> Result<(), AppError> {
    let of = json!({ "run_id": place.run_id, "employee_id": place.employee_id });
    let gone = action == NOTE_DELETED;
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: "payroll_run_note",
            entity_id: Some(id),
            before: gone.then(|| of.clone()),
            after: (!gone).then_some(of),
        },
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_trimmed_and_bounded() {
        let code = |text: &str| text_checked(text).unwrap_err().details[0].code.clone();
        assert_eq!(text_checked("  a\r\nb \n").unwrap(), "a\nb");
        assert_eq!(code(" \n\t "), "REQUIRED");
        assert_eq!(code("a\u{0}b"), "INVALID_VALUE");
        assert_eq!(
            text_checked(&"س".repeat(MAX_TEXT)).unwrap().chars().count(),
            MAX_TEXT
        );
        assert_eq!(code(&"س".repeat(MAX_TEXT + 1)), "TOO_LONG");
    }
}
