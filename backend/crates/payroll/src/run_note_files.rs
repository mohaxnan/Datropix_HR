//! The notes of the payroll team on the people of one run ([`crate::run_notes`]) as an Excel workbook or a PDF (T-0280 S5):
//! employee number, name, note, who wrote it and when, who changed it last. By employee number, his oldest note first.
//!
//! For whoever reads the run, like the notes themselves; any run, also one that was not calculated yet. Every file is audited
//! with the number of its people and notes, never with a text. Every text goes through `write_string`, so a note that starts
//! with `=` stays a note.
//!
//! The notes on the caller himself are in none of his files (q1022-1). The file says so to everybody with an employee record,
//! whether there are such notes or not: otherwise the sentence itself would tell him.

use std::collections::BTreeSet;

use access::Caller;
use attendance::compute::saudi;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use kernel::AppError;
use rust_xlsxwriter::{Format, FormatAlign, Workbook, XlsxError};
use serde_json::json;
use uuid::Uuid;

use crate::group_rights::{GroupRight, on_run};
use crate::payslip_pdf::{PayslipLanguage, PayslipPdf, month_name};
use crate::print_table::{Column, Printed, figure};
use crate::run_table::RunTableFile;
use crate::runs::{PayrollRun, load};
use crate::{Payroll, conflict, query_failed};

/// The notes of a run were taken as a file: which format, how many people and notes; no text.
pub const NOTES_DOWNLOADED: Action = Action::new("payroll.run.download_notes");

/// Most notes of one workbook.
const MAX_NOTES: usize = 20_000;
/// Most characters of the notes of one PDF: the workbook takes more.
const MAX_PRINTED_TEXT: usize = 300_000;
/// The two header rows of the workbook: what it is, the headings.
const HEAD_ROWS: u32 = 2;

/// (heading in Arabic, in English, width in the workbook, width on paper)
const COLUMNS: [(&str, &str, f64, u32); 6] = [
    ("الرقم الوظيفي", "Employee number", 16.0, 200),
    ("الموظف", "Employee", 30.0, 420),
    ("الملاحظة", "Note", 70.0, 1_110),
    ("كتبها", "Written by", 30.0, 380),
    ("وقت الكتابة", "Written at", 18.0, 260),
    ("آخر تعديل", "Last change", 34.0, 400),
];

/// One note, as it is shown in [`COLUMNS`].
type Line = [String; 6];

#[derive(Debug)]
struct Notes {
    run: PayrollRun,
    entity: String,
    lines: Vec<Line>,
    people: usize,
    /// The caller has an employee record: the notes on him are left out.
    without_own: bool,
}

#[derive(Debug, sqlx::FromRow)]
struct Row {
    employee_id: Uuid,
    body: String,
    created_by_membership_id: Uuid,
    created_at: DateTime<Utc>,
    updated_by_membership_id: Option<Uuid>,
    updated_at: Option<DateTime<Utc>>,
}

/// Needs `payroll.run.read` or a role in the run's pay group. 404 unknown run; 409 `notes` TOO_MANY. A run without notes gives
/// a file that says so. Audited without the texts.
pub async fn xlsx(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    language: PayslipLanguage,
) -> Result<RunTableFile, AppError> {
    let notes = read(module, caller, run_id, language).await?;
    let (month, count) = (notes.run.month.clone(), (notes.people, notes.lines.len()));
    let build = move || build(&notes, language).map_err(|error| error.to_string());
    // The library error text names no cell value.
    let bytes = tokio::task::spawn_blocking(build)
        .await
        .map_err(|_| AppError::internal())?
        .map_err(|error| {
            tracing::error!(error = %error, "the workbook of the notes of a run failed");
            AppError::internal()
        })?;
    record(module, caller, meta, run_id, (language, "XLSX"), count).await?;
    Ok(RunTableFile {
        file_name: format!("payroll-notes-{month}.xlsx"),
        bytes,
    })
}

/// The same as a PDF on A4 landscape. Rights, errors and audit as [`xlsx`]; the PDF takes less text before it is TOO_MANY, and
/// 429 `employee_ids` BUSY while another file of the company is being made.
pub async fn pdf(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    language: PayslipLanguage,
) -> Result<PayslipPdf, AppError> {
    let notes = read(module, caller, run_id, language).await?;
    let text: usize = notes.lines.iter().map(|line| line[2].chars().count()).sum();
    if text > MAX_PRINTED_TEXT {
        return Err(too_many());
    }
    let (month, count) = (notes.run.month.clone(), (notes.people, notes.lines.len()));
    let place = crate::payslip_pdf::place(caller.principal.tenant.tenant_id.as_uuid())?;
    let bytes = printed(notes, language, module.today())
        .render(place, too_many)
        .await?;
    record(module, caller, meta, run_id, (language, "PDF"), count).await?;
    Ok(PayslipPdf {
        file_name: format!("payroll-notes-{month}.pdf"),
        bytes,
    })
}

fn too_many() -> AppError {
    conflict(
        "The run has more notes than one file takes. A PDF takes less than the Excel file.",
        "notes",
        "TOO_MANY",
    )
}

async fn read(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
    language: PayslipLanguage,
) -> Result<Notes, AppError> {
    let ar = language == PayslipLanguage::Ar;
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::View, run_id).await?;
    let run = load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let own =
        people::directory::employee_of_membership(&mut tx, caller.principal.membership_id).await?;
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT n.employee_id, n.body, n.created_by_membership_id, n.created_at, n.updated_by_membership_id, n.updated_at \
         FROM payroll_run_notes n JOIN employees e ON e.tenant_id = n.tenant_id AND e.id = n.employee_id \
         WHERE n.tenant_id = $1 AND n.run_id = $2 AND ($4::uuid IS NULL OR n.employee_id <> $4) \
         ORDER BY e.employee_code, n.created_at, n.id LIMIT $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(MAX_NOTES as i64 + 1)
    .bind(own)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("read the notes of a run for a file"))?;
    if rows.len() > MAX_NOTES {
        return Err(too_many());
    }
    let people: BTreeSet<Uuid> = rows.iter().map(|row| row.employee_id).collect();
    let writers: BTreeSet<Uuid> = rows
        .iter()
        .flat_map(|row| {
            [
                Some(row.created_by_membership_id),
                row.updated_by_membership_id,
            ]
        })
        .flatten()
        .collect();
    let entity = tenancy::legal_entities::names(&mut tx)
        .await?
        .into_iter()
        .find(|(id, _, _)| *id == run.legal_entity_id)
        .map(|(_, name_ar, name_en)| if ar { name_ar } else { name_en })
        .ok_or_else(AppError::internal)?;
    let org = &module.attendance.approvals.org;
    let ids: Vec<Uuid> = people.iter().copied().collect();
    let names = org.names(&mut tx, &ids).await?;
    let ids: Vec<Uuid> = writers.into_iter().collect();
    let writers = org.names(&mut tx, &ids).await?;
    // No connection is held while the file is made.
    tx.commit().await?;

    let name = |person: &kernel::EmployeeRef| {
        let name = if ar {
            &person.full_name_ar
        } else {
            &person.full_name_en
        };
        name.clone()
    };
    // The owner, or an accountant from outside.
    let no_employee = if ar {
        "مستخدم ليس له ملف موظف"
    } else {
        "User without an employee file"
    };
    let writer = |id: &Uuid| writers.get(id).map_or_else(|| no_employee.to_owned(), name);
    let lines = rows
        .into_iter()
        .map(|row| {
            let person = names.get(&row.employee_id);
            let changed = row.updated_at.map(|at| {
                let who = row.updated_by_membership_id.as_ref().map(writer);
                who.into_iter()
                    .chain([time(at)])
                    .collect::<Vec<_>>()
                    .join(" · ")
            });
            [
                person.map(|p| p.employee_code.clone()).unwrap_or_default(),
                person.map(name).unwrap_or_default(),
                row.body,
                writer(&row.created_by_membership_id),
                time(row.created_at),
                changed.unwrap_or_default(),
            ]
        })
        .collect();
    Ok(Notes {
        run,
        entity,
        lines,
        people: people.len(),
        without_own: own.is_some(),
    })
}

/// Saudi time, as one left-to-right piece on paper and in a cell.
fn time(at: DateTime<Utc>) -> String {
    figure(
        &at.with_timezone(&saudi())
            .format("%Y-%m-%d %H:%M")
            .to_string(),
    )
}

/// What the file is, and whom it covers.
fn subject(notes: &Notes, language: PayslipLanguage) -> String {
    let month = month_name(&notes.run.month, language);
    let (entity, count) = (&notes.entity, notes.lines.len());
    match (language, count) {
        (PayslipLanguage::Ar, 0) => format!("{month} · {entity} · لا توجد ملاحظات"),
        (PayslipLanguage::En, 0) => format!("{month} · {entity} · no notes"),
        (PayslipLanguage::Ar, _) => format!(
            "{month} · {entity} · عدد الملاحظات {count}، عدد الموظفين {}",
            notes.people
        ),
        (PayslipLanguage::En, _) => format!(
            "{month} · {entity} · notes: {count}, employees: {}",
            notes.people
        ),
    }
}

/// Said whether there are such notes or not.
fn left_out(notes: &Notes, ar: bool) -> Option<&'static str> {
    notes.without_own.then_some(if ar {
        "لا يشمل الملف الملاحظات المكتوبة عنك، إن وجدت."
    } else {
        "Notes about you, if any, are not in this file."
    })
}

fn title(ar: bool) -> String {
    let text = if ar {
        "ملاحظات مسير الرواتب"
    } else {
        "Payroll run notes"
    };
    text.to_owned()
}

fn printed(notes: Notes, language: PayslipLanguage, today: NaiveDate) -> Printed {
    let ar = language == PayslipLanguage::Ar;
    Printed {
        ar,
        title: title(ar),
        subject: subject(&notes, language),
        mark: String::new(),
        notes: left_out(&notes, ar)
            .map(str::to_owned)
            .into_iter()
            .collect(),
        bands: Vec::new(),
        columns: COLUMNS
            .iter()
            .map(|(head_ar, head_en, _, width)| Column {
                head: if ar { *head_ar } else { *head_en }.to_owned(),
                band: 0,
                width: *width,
                figures: false,
            })
            .collect(),
        rows: notes.lines.into_iter().map(Vec::from).collect(),
        total: Vec::new(),
        repeated: 2,
        long_rows: true,
        foot: format!(
            "{} {}",
            if ar { "أُصدر في" } else { "Made on" },
            figure(&documents::format_date(today))
        ),
    }
}

fn build(notes: &Notes, language: PayslipLanguage) -> Result<Vec<u8>, XlsxError> {
    let ar = language == PayslipLanguage::Ar;
    let bold = Format::new().set_bold();
    let head = Format::new()
        .set_bold()
        .set_text_wrap()
        .set_align(FormatAlign::Center);
    let plain = Format::new().set_text_wrap().set_align(FormatAlign::Top);
    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    sheet.set_name(if ar { "الملاحظات" } else { "Notes" })?;
    sheet.set_right_to_left(ar);
    let what = format!("{} · {}", title(ar), subject(notes, language));
    let what = [Some(what.as_str()), left_out(notes, ar)];
    let what = what.into_iter().flatten().collect::<Vec<_>>().join(" · ");
    sheet.write_string_with_format(0, 0, &what, &bold)?;
    for (col, (head_ar, head_en, width, _)) in (0u16..).zip(COLUMNS) {
        let text = if ar { head_ar } else { head_en };
        sheet.write_string_with_format(HEAD_ROWS - 1, col, text, &head)?;
        sheet.set_column_width(col, width)?;
    }
    sheet.set_freeze_panes(HEAD_ROWS, 2)?;
    for (row, line) in (HEAD_ROWS..).zip(&notes.lines) {
        for (col, text) in (0u16..).zip(line) {
            // Never `write()`: a generic write could turn "=…" into a formula.
            sheet.write_string_with_format(row, col, text, &plain)?;
        }
    }
    workbook.save_to_buffer()
}

async fn record(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    (language, format): (PayslipLanguage, &str),
    (people, notes): (usize, usize),
) -> Result<(), AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: NOTES_DOWNLOADED,
            entity_type: "payroll_run",
            entity_id: Some(run_id),
            before: None,
            after: Some(json!({
                "format": format, "language": language, "employee_count": people, "note_count": notes,
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}
