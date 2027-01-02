//! The salary handover sheet of one payroll run (card T-0168): who gets how much, with room to sign,
//! as an A4 PDF (layout `handover.typ`, typeset by `documents`) and as an Excel workbook to print.
//! The amounts are the stored payslips', never calculated again; names and departments are as of
//! the day it is printed. The same two permissions and the same people as the payroll report.
//!
//! - LOCKED run: the sheet with signature and date. APPROVED run: a refused lock can still send it
//!   back, so the paper is a review copy without any place to sign. Other statuses: 409.
//! - It never says a salary was paid, and carries no identity number, IBAN, mobile, HR note or type
//!   of deduction.
//! - Every file writes one audit event (who, run, choice, layout, rows; no names, no amounts). The
//!   read transaction is closed before the file is rendered (the connection is not held).

use std::collections::{BTreeMap, BTreeSet};

use access::Caller;
use audit::{Actor, AuditEvent, RequestMeta};
use chrono::NaiveDate;
use documents::{RenderError, format_money};
use kernel::{AppError, ErrorCode, FieldError};
use payroll::payslip_pdf::{PayslipLanguage, month_name};
use payroll::runs::{PayrollRun, RunStatus};
use people::reporting::RosterEmployee;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::xlsx::{Cell, PrintedSheet, Sheet, column, render_printed};
use crate::{
    REPORT_EXPORTED, ReportCode, ReportFile, ReportFilter, Reports, count, invalid, roster,
};

/// The sheet layout (Typst source, part of the code).
pub const LAYOUT: &str = include_str!("handover.typ");
/// Employees one request may choose.
const MAX_CHOSEN: usize = 500;
/// Rows of one file (a 1,000-row PDF is about 0.6 MB without tags; the limit is 2 MB).
pub const MAX_ROWS: usize = 1_000;
/// Pages of one PER_EMPLOYEE file (about 4.3 KB a page without tags).
pub const MAX_PAPERS: usize = 300;
/// Up to here the PDF keeps its accessibility tags (about 3 KB a row, 15 KB a page).
const TAGGED_ROWS: usize = 300;
const TAGGED_PAPERS: usize = 100;

const TITLE_AR: &str = "كشف تسليم الرواتب";
const NOT_PAID_AR: &str = "هذا الكشف لا يعني أن الراتب صُرف. يثبت الاستلام توقيع الموظف وتاريخه.";
const REVIEW_AR: &str =
    "نسخة للمراجعة: المسير معتمد ولم يُقفل، وقد تتغير المبالغ. أقفل المسير لتطبع كشف التوقيع.";
const NOTHING_AR: &str = "لا مبلغ للتسليم";

/// Who is on the salary handover sheet (card T-0168): everyone in the run, one department with those under
/// it, or chosen employees. 400 `employee_ids` NOT_WITH_ORG_UNIT (both given), OUT_OF_RANGE (not 1–500),
/// NOT_IN_RUN (somebody is not in the run or not in your reach); `org_unit_id` / `run_id` NO_EMPLOYEES
/// (nobody); TOO_MANY_ROWS (more than one file holds); `layout` NOTHING_TO_HAND_OVER (PER_EMPLOYEE and
/// nobody has an amount).
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct HandoverInput {
    pub run_id: Uuid,
    /// A department: the org unit and every unit below it.
    pub org_unit_id: Option<Uuid>,
    /// 1–500 employees of the run; not together with `org_unit_id`.
    pub employee_ids: Option<Vec<Uuid>>,
    /// PDF only (default AR); the workbook is always Arabic.
    pub language: Option<PayslipLanguage>,
    /// PDF only (default LIST); the workbook is always the list.
    pub layout: Option<HandoverLayout>,
}

/// LIST: one table for everybody. PER_EMPLOYEE: one page for each person with an amount to hand over (the
/// others are left out), so nobody sees another salary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum HandoverLayout {
    #[default]
    List,
    PerEmployee,
}

/// The people asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Choice {
    All,
    /// (Arabic, English) name of the department.
    Unit(String, String),
    Chosen,
}

impl Choice {
    const fn code(&self) -> &'static str {
        match self {
            Choice::All => "ALL",
            Choice::Unit(..) => "ORG_UNIT",
            Choice::Chosen => "EMPLOYEES",
        }
    }
}

/// One person on the sheet (halalas).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    code: String,
    name_ar: String,
    name_en: String,
    unit_ar: Option<String>,
    unit_en: Option<String>,
    gross: i64,
    deductions: i64,
    net: i64,
}

impl Row {
    /// A zero or negative net: listed, but there is nothing to hand over.
    const fn nothing(&self) -> bool {
        self.net <= 0
    }
}

/// Everything a file shows.
#[derive(Debug, Clone)]
struct Handover {
    run: PayrollRun,
    entity_ar: String,
    entity_en: String,
    choice: Choice,
    /// By employee code, as everywhere else.
    rows: Vec<Row>,
    /// Unpaid salaries of earlier months handed over with this one (T-0150): people of `rows` and halalas. They are in
    /// no amount of this sheet.
    earlier: (usize, i64),
    today: NaiveDate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Totals {
    gross: i64,
    deductions: i64,
    net: i64,
    /// People with an amount, and the sum of their net: what is handed over.
    due_count: usize,
    due: i64,
}

impl Handover {
    /// Places to sign: only on the sheet of a locked run.
    fn sign(&self) -> bool {
        self.run.status == RunStatus::Locked
    }

    fn totals(&self) -> Totals {
        let mut totals = Totals {
            gross: 0,
            deductions: 0,
            net: 0,
            due_count: 0,
            due: 0,
        };
        for row in &self.rows {
            totals.gross += row.gross;
            totals.deductions += row.deductions;
            totals.net += row.net;
            if !row.nothing() {
                totals.due_count += 1;
                totals.due += row.net;
            }
        }
        totals
    }

    fn run_count(&self) -> i64 {
        i64::from(self.run.employee_count)
    }

    /// «Everyone» was asked for, but the caller's reach or the records leave somebody out.
    fn partial(&self) -> bool {
        self.choice == Choice::All && count(self.rows.len()) < self.run_count()
    }

    /// `PR-` + the first 8 hex digits of the run's id.
    fn reference(&self) -> String {
        let simple = self.run.id.simple().to_string().to_uppercase();
        format!("PR-{}", &simple[..8])
    }

    /// The day of the lock in Saudi Arabia.
    fn locked_on(&self) -> Option<NaiveDate> {
        self.run
            .locked_at
            .as_ref()
            .map(|at| (at.as_datetime() + chrono::Duration::hours(3)).date_naive())
    }

    fn status(&self, ar: bool) -> String {
        match (self.locked_on(), ar) {
            (Some(day), true) => format!("مقفل في {}", isolated(day)),
            (Some(day), false) => format!("Locked on {}", isolated(day)),
            (None, true) => "معتمد ولم يُقفل".to_owned(),
            (None, false) => "Approved, not locked".to_owned(),
        }
    }

    /// «كل موظفي المسير (3 من 3)».
    fn covers(&self, ar: bool) -> String {
        let (n, total) = (self.rows.len(), self.run_count());
        let who = match (&self.choice, ar) {
            (Choice::All, true) => "كل موظفي المسير".to_owned(),
            (Choice::All, false) => "Everyone in the run".to_owned(),
            (Choice::Unit(name, _), true) => format!("{name} والأقسام التابعة له"),
            (Choice::Unit(_, name), false) => format!("{name} and those under it"),
            (Choice::Chosen, true) => "موظفون مختارون".to_owned(),
            (Choice::Chosen, false) => "Chosen employees".to_owned(),
        };
        if ar {
            format!("{who} ({n} من {total})")
        } else {
            format!("{who} ({n} of {total})")
        }
    }

    fn partial_note(&self, ar: bool) -> String {
        let (n, total) = (self.rows.len(), self.run_count());
        if ar {
            format!(
                "الكشف يشمل {n} من {total} في المسير. راجع صلاحيتك أو بيانات الموظفين الناقصين قبل التسليم."
            )
        } else {
            format!(
                "The sheet covers {n} of {total} in the run. Check your access or the missing employees' records before handing over."
            )
        }
    }

    /// Who also gets an older salary signs for it on the sheet of that month: there the amount has its month.
    fn earlier_note(&self, ar: bool) -> Option<String> {
        let (people, amount) = self.earlier;
        if people == 0 {
            return None;
        }
        let amount = format_money(amount);
        Some(if ar {
            format!(
                "يُصرف مع هذا الراتب أيضًا {amount} ريال عن أشهر سابقة (عدد الموظفين: {people}). ليس ضمن مبالغ هذا الكشف: اطبع لهم كشف ذلك الشهر."
            )
        } else {
            format!(
                "SAR {amount} of earlier months is also handed over with this salary (employees: {people}). It is not in the amounts of this sheet: print the sheet of that month for them."
            )
        })
    }

    fn file_name(&self, extension: &str) -> String {
        let copy = if self.sign() { "" } else { "-review" };
        format!(
            "salary-handover-{}-{}{copy}.{extension}",
            self.run.month,
            self.reference()
        )
    }
}

/// The sheet as a PDF. Needs `reports.payroll.read` and `payroll.run.read`. 404 unknown run; 409
/// `status` RUN_NOT_APPROVED; 400 see [`HandoverInput`]. Audited.
pub async fn pdf(
    reports: &Reports,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &HandoverInput,
) -> Result<ReportFile, AppError> {
    let language = input.language.unwrap_or_default();
    let layout = input.layout.unwrap_or_default();
    let mut data = read(reports, caller, input).await?;
    let most = match layout {
        HandoverLayout::List => MAX_ROWS,
        HandoverLayout::PerEmployee => {
            data.rows.retain(|row| !row.nothing());
            if data.rows.is_empty() {
                return Err(invalid("layout", "NOTHING_TO_HAND_OVER"));
            }
            MAX_PAPERS
        }
    };
    if data.rows.len() > most {
        return Err(too_many());
    }
    let inputs = layout_inputs(&data, language, layout);
    let tagged = tagged(data.rows.len(), layout);
    let bytes = tokio::task::spawn_blocking(move || render_pdf(&inputs, tagged))
        .await
        .map_err(|_| AppError::internal())?
        .map_err(|error| match error {
            RenderError::TooLarge => too_many(),
            // The kind only: never the inputs (personal data).
            error => {
                tracing::error!(error = %error, "handover sheet render failed");
                AppError::internal()
            }
        })?;
    let file = json!({ "format": "PDF", "layout": layout, "language": language });
    record(reports, caller, meta, &data, input, file).await?;
    Ok(ReportFile {
        file_name: data.file_name("pdf"),
        row_count: data.rows.len(),
        bytes,
    })
}

/// The same people, order and totals as the PDF list as an Excel workbook (Arabic). Audited.
pub async fn xlsx(
    reports: &Reports,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &HandoverInput,
) -> Result<ReportFile, AppError> {
    let data = read(reports, caller, input).await?;
    if data.rows.len() > MAX_ROWS {
        return Err(too_many());
    }
    let bytes = render_printed(&[info_sheet(&data)], &printed_sheet(&data))?;
    let file = json!({ "format": "XLSX" });
    record(reports, caller, meta, &data, input, file).await?;
    Ok(ReportFile {
        file_name: data.file_name("xlsx"),
        row_count: data.rows.len(),
        bytes,
    })
}

fn too_many() -> AppError {
    invalid("org_unit_id", "TOO_MANY_ROWS")
}

/// The people asked for, as a set; refuses both ways of choosing at once and a list out of range.
fn chosen(input: &HandoverInput) -> Result<Option<BTreeSet<Uuid>>, AppError> {
    let Some(ids) = &input.employee_ids else {
        return Ok(None);
    };
    if input.org_unit_id.is_some() {
        return Err(invalid("employee_ids", "NOT_WITH_ORG_UNIT"));
    }
    if ids.is_empty() || ids.len() > MAX_CHOSEN {
        return Err(invalid("employee_ids", "OUT_OF_RANGE"));
    }
    Ok(Some(ids.iter().copied().collect()))
}

async fn read(
    reports: &Reports,
    caller: &Caller<'_>,
    input: &HandoverInput,
) -> Result<Handover, AppError> {
    let mut opened = reports.open(caller, ReportCode::Payroll).await?;
    let chosen = chosen(input)?;
    let (run, payslips) = payroll::reporting::run_with_payslips(&mut opened.tx, input.run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    if !matches!(run.status, RunStatus::Approved | RunStatus::Locked) {
        return Err(AppError {
            code: ErrorCode::Conflict,
            message: "The handover sheet needs an approved payroll run.".to_owned(),
            details: vec![FieldError {
                field: "status".to_owned(),
                code: "RUN_NOT_APPROVED".to_owned(),
            }],
        });
    }
    let employees: BTreeMap<Uuid, RosterEmployee> = roster(
        &mut opened,
        &ReportFilter {
            org_unit_id: input.org_unit_id,
            ..ReportFilter::default()
        },
        run.period_start.as_naive(),
        run.period_end.as_naive(),
    )
    .await?
    .into_iter()
    .map(|employee| (employee.id, employee))
    .collect();
    let mut people = Vec::new();
    // By employee code already (`run_with_payslips`).
    let rows: Vec<Row> = payslips
        .into_iter()
        .filter(|slip| {
            chosen
                .as_ref()
                .is_none_or(|ids| ids.contains(&slip.employee_id))
        })
        .filter_map(|slip| {
            let employee = employees.get(&slip.employee_id)?;
            people.push(slip.employee_id);
            Some(Row {
                // The code frozen when the run was calculated, as on the payslip.
                code: slip.employee_code,
                name_ar: employee.full_name_ar.clone(),
                name_en: employee.full_name_en.clone(),
                unit_ar: employee.org_unit_name_ar.clone(),
                unit_en: employee.org_unit_name_en.clone(),
                gross: slip.gross_amount.halalas(),
                deductions: slip.deduction_amount.halalas(),
                net: slip.net_amount.halalas(),
            })
        })
        .collect();
    if let Some(ids) = &chosen
        && ids.len() != rows.len()
    {
        return Err(invalid("employee_ids", "NOT_IN_RUN"));
    }
    if rows.is_empty() {
        let field = if input.org_unit_id.is_some() {
            "org_unit_id"
        } else {
            "run_id"
        };
        return Err(invalid(field, "NO_EMPLOYEES"));
    }
    let earlier = payroll::reporting::earlier_salaries(&mut opened.tx, run.id, &people).await?;
    let choice = match (chosen.is_some(), input.org_unit_id) {
        (true, _) => Choice::Chosen,
        (false, None) => Choice::All,
        (false, Some(unit)) => {
            let (ar, en) = people::reporting::org_unit_name(&mut opened.tx, unit)
                .await?
                .ok_or_else(|| invalid("org_unit_id", "NO_EMPLOYEES"))?;
            Choice::Unit(ar, en)
        }
    };
    let (entity_ar, entity_en) = tenancy::legal_entities::names(&mut opened.tx)
        .await?
        .into_iter()
        .find(|(id, _, _)| *id == run.legal_entity_id)
        .map(|(_, ar, en)| (ar, en))
        .ok_or_else(AppError::internal)?;
    let today = opened.today;
    opened.tx.commit().await?;
    Ok(Handover {
        run,
        entity_ar,
        entity_en,
        choice,
        rows,
        earlier,
        today,
    })
}

/// The audit event of a file, in its own short transaction; without it no file leaves.
async fn record(
    reports: &Reports,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    data: &Handover,
    input: &HandoverInput,
    file: Value,
) -> Result<(), AppError> {
    let mut tx = reports
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let mut after = json!({
        "report": "PAYROLL_HANDOVER",
        "choice": data.choice.code(),
        "org_unit_id": input.org_unit_id,
        "run_status": data.run.status,
        "row_count": data.rows.len(),
    });
    if let (Some(after), Value::Object(file)) = (after.as_object_mut(), file) {
        after.extend(file);
    }
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: REPORT_EXPORTED,
            entity_type: "payroll_run",
            entity_id: Some(data.run.id),
            before: None,
            after: Some(after),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

// --- PDF ----------------------------------------------------------------------------------------

const fn tagged(rows: usize, layout: HandoverLayout) -> bool {
    match layout {
        HandoverLayout::List => rows <= TAGGED_ROWS,
        HandoverLayout::PerEmployee => rows <= TAGGED_PAPERS,
    }
}

fn render_pdf(inputs: &Value, tagged: bool) -> Result<Vec<u8>, RenderError> {
    if tagged {
        documents::render_pdf(LAYOUT, inputs)
    } else {
        documents::render_pdf_untagged(LAYOUT, inputs)
    }
}

/// `YYYY-MM-DD` in a left-to-right isolate: inside Arabic text the parts of a bare date are
/// shown in reverse order.
pub(crate) fn isolated(date: NaiveDate) -> String {
    format!("\u{2066}{date}\u{2069}")
}

/// The inputs of `handover.typ`.
fn layout_inputs(data: &Handover, language: PayslipLanguage, layout: HandoverLayout) -> Value {
    let ar = language == PayslipLanguage::Ar;
    let pick = |a: &str, e: &str| if ar { a.to_owned() } else { e.to_owned() };
    let per_employee = layout == HandoverLayout::PerEmployee;
    let sign = data.sign();
    let totals = data.totals();
    let mut columns = vec![
        pick("م", "No."),
        pick("الرقم الوظيفي", "Employee no."),
        pick("الاسم", "Name"),
        pick("القسم", "Department"),
        pick("الإجمالي", "Gross"),
        pick("الخصومات", "Deductions"),
        pick("الصافي", "Net"),
    ];
    if sign {
        columns.extend([pick("التوقيع", "Signature"), pick("التاريخ", "Date")]);
    }
    let rows: Vec<[String; 7]> = data
        .rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let unit = if ar { &row.unit_ar } else { &row.unit_en };
            [
                (index + 1).to_string(),
                row.code.clone(),
                pick(&row.name_ar, &row.name_en),
                unit.clone().unwrap_or_else(|| "—".to_owned()),
                format_money(row.gross),
                format_money(row.deductions),
                format_money(row.net),
            ]
        })
        .collect();
    let mut banners = Vec::new();
    if !sign {
        banners.push(pick(
            REVIEW_AR,
            "Review copy: the run is approved but not locked, and amounts may change. Lock the run to print the sheet for signatures.",
        ));
    }
    if data.partial() && !per_employee {
        banners.push(data.partial_note(ar));
    }
    // Not on the paper of one person: it would tell him about others.
    banners.extend(data.earlier_note(ar).filter(|_| !per_employee));
    let covers = if per_employee {
        pick("موظف واحد في كل ورقة", "One employee on each page")
    } else {
        data.covers(ar)
    };
    let (total, due) = if ar {
        (
            format!("المجموع · العدد {}", data.rows.len()),
            format!(
                "لهم مبلغ للتسليم: {}  ·  المبلغ المطلوب تسليمه: {} ريال",
                totals.due_count,
                format_money(totals.due)
            ),
        )
    } else {
        (
            format!("Total · Employees: {}", data.rows.len()),
            format!(
                "Employees with an amount: {}  ·  Amount to hand over: SAR {}",
                totals.due_count,
                format_money(totals.due)
            ),
        )
    };
    let none: Vec<bool> = data.rows.iter().map(Row::nothing).collect();
    json!({
        "lang": if ar { "ar" } else { "en" },
        "title": pick(TITLE_AR, "Salary handover sheet"),
        "company": pick(&data.entity_ar, &data.entity_en),
        "meta": [
            [
                [pick("راتب شهر", "Salary of"), month_name(&data.run.month, language)],
                [pick("المسير", "Run"), data.status(ar)],
                [pick("المرجع", "Reference"), data.reference()],
            ],
            [
                [pick("يشمل", "Covers"), covers],
                [pick("طُبع في", "Printed on"), isolated(data.today)],
                [pick("العملة", "Currency"), pick("ريال سعودي", "Saudi riyal")],
            ],
        ],
        "banners": banners,
        "columns": columns,
        "rows": rows,
        "none": none,
        "none_label": pick(NOTHING_AR, "Nothing to hand over"),
        "sign": sign,
        "per_employee": per_employee,
        "total": [
            total,
            format_money(totals.gross),
            format_money(totals.deductions),
            format_money(totals.net),
        ],
        "due": due,
        "boxes": [
            pick("أعدّه", "Prepared by"),
            pick("راجعه", "Checked by"),
            pick("اعتمده", "Approved by"),
        ],
        "box_line": pick("الاسم / التوقيع / التاريخ", "Name / Signature / Date"),
        "foot": pick(
            NOT_PAID_AR,
            "This sheet doesn't mean the salary was paid. The employee's signature and date prove receipt.",
        ),
        "page": [pick("صفحة", "Page"), pick("من", "of")],
    })
}

// --- Excel --------------------------------------------------------------------------------------

fn info_sheet(data: &Handover) -> Sheet {
    let totals = data.totals();
    let month = month_name(&data.run.month, PayslipLanguage::Ar);
    let mut rows = vec![
        vec![Cell::text("التقرير"), Cell::text(TITLE_AR)],
        vec![Cell::text("تاريخ الإعداد"), Cell::Date(data.today)],
        vec![Cell::text("الشهر"), Cell::text(month)],
        vec![Cell::text(crate::ENTITY_LABEL), Cell::text(&data.entity_ar)],
        vec![Cell::text("حالة المسير"), Cell::text(data.status(true))],
        vec![Cell::text("المرجع"), Cell::text(data.reference())],
        vec![Cell::text("يشمل"), Cell::text(data.covers(true))],
        vec![
            Cell::text("لهم مبلغ للتسليم"),
            Cell::Int(count(totals.due_count)),
        ],
        vec![Cell::text("المبلغ المطلوب تسليمه"), Cell::Money(totals.due)],
    ];
    let mut note = |text: &str| rows.push(vec![Cell::text("ملاحظة"), Cell::text(text)]);
    if !data.sign() {
        note(REVIEW_AR);
    }
    if data.partial() {
        note(&data.partial_note(true));
    }
    if let Some(earlier) = data.earlier_note(true) {
        note(&earlier);
    }
    note(NOT_PAID_AR);
    note("المبالغ بالريال السعودي.");
    Sheet {
        name: "معلومات التقرير",
        columns: vec![column("البند", 28.0), column("القيمة", 60.0)],
        rows,
    }
}

fn printed_sheet(data: &Handover) -> PrintedSheet {
    let sign = data.sign();
    let totals = data.totals();
    let mut columns = vec![
        column("م", 6.0),
        column("الرقم الوظيفي", 14.0),
        column("الاسم", 34.0),
        column("القسم", 22.0),
        column("الإجمالي", 14.0),
        column("الخصومات", 14.0),
        column("الصافي", 14.0),
    ];
    if sign {
        columns.extend([column("التوقيع", 26.0), column("التاريخ", 14.0)]);
    }
    let rows = data
        .rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let mut cells = vec![
                Cell::Int(count(index + 1)),
                Cell::text(&row.code),
                Cell::text(&row.name_ar),
                Cell::opt_text(row.unit_ar.as_deref()),
                Cell::Money(row.gross),
                Cell::Money(row.deductions),
                Cell::Money(row.net),
            ];
            if sign && row.nothing() {
                cells.push(Cell::text(NOTHING_AR));
            }
            cells
        })
        .collect();
    PrintedSheet {
        sheet: Sheet {
            name: "كشف التسليم",
            columns,
            rows,
        },
        total: vec![
            Cell::Empty,
            Cell::text("المجموع"),
            Cell::text(format!("العدد {}", data.rows.len())),
            Cell::Empty,
            Cell::Money(totals.gross),
            Cell::Money(totals.deductions),
            Cell::Money(totals.net),
        ],
    }
}

#[cfg(test)]
mod tests {
    use kernel::{CivilDate, Money, Timestamp};

    use super::*;

    /// Invented people: the 7th has nothing, the 12th owes 120.50, the 5th has a long name.
    fn row(n: usize) -> Row {
        let gross = if n == 6 {
            0
        } else {
            450_000 + i64::try_from(n).unwrap() * 37_100 % 1_400_000
        };
        let deductions = if n == 11 { gross + 12_050 } else { gross / 10 };
        let name = if n == 4 {
            "عبدالرحمن بن عبدالعزيز بن عبداللطيف بن عبدالوهاب التجريبي الطويل جدًا"
        } else {
            "سارة أحمد سعد التجريبي"
        };
        let in_unit = !n.is_multiple_of(4);
        Row {
            code: format!("E-{:04}", n + 1),
            name_ar: name.to_owned(),
            name_en: "Sara Ahmed Saad Sample".to_owned(),
            unit_ar: in_unit.then(|| "المستودع".to_owned()),
            unit_en: in_unit.then(|| "Warehouse".to_owned()),
            gross,
            deductions,
            net: gross - deductions,
        }
    }

    fn data(people: usize, status: RunStatus) -> Handover {
        // 2026-11-30 22:30 UTC is already 1 December in Saudi Arabia.
        let locked = chrono::DateTime::parse_from_rfc3339("2026-11-30T22:30:00Z")
            .unwrap()
            .to_utc();
        Handover {
            run: PayrollRun {
                id: Uuid::from_u128(0x1a2b3c4d_0000_0000_0000_000000000000),
                legal_entity_id: Uuid::from_u128(2),
                month: "2026-11".to_owned(),
                period_start: CivilDate::from_ymd(2026, 11, 1).unwrap(),
                period_end: CivilDate::from_ymd(2026, 11, 30).unwrap(),
                attendance_window: payroll::windows::AttendanceWindow {
                    from: CivilDate::from_ymd(2026, 11, 1).unwrap(),
                    to: CivilDate::from_ymd(2026, 11, 30).unwrap(),
                },
                status,
                skipped_at: None,
                skip_reason: None,
                approval_request_id: None,
                employee_count: i32::try_from(people).unwrap(),
                gross_total: Money::from_halalas(0),
                deduction_total: Money::from_halalas(0),
                net_total: Money::from_halalas(0),
                employer_contribution_total: Money::from_halalas(0),
                warning_count: 0,
                needs_recalculation: false,
                recalculation: None,
                calculated_at: None,
                reviewed_at: None,
                approved_at: None,
                locked_at: (status == RunStatus::Locked).then(|| Timestamp::from_datetime(locked)),
                created_at: Timestamp::from_datetime(chrono::DateTime::UNIX_EPOCH),
                reopen_count: 0,
                reopened_at: None,
                wps_exported_at: None,
                is_trial: false,
                payment: None,
                previous_month_skipped: None,
                pay_group_id: uuid::Uuid::nil(),
                pay_group: None,
                nobody_to_pay: false,
                day_rules: Default::default(),
                pay_date: None,
                payslips_shared_from: None,
                last_entry_file: None,
                attendance_source: None,
                unconfirmed_accepted: None,
            },
            entity_ar: "شركة المثال للتجارة".to_owned(),
            entity_en: "Example Trading Co".to_owned(),
            choice: Choice::All,
            rows: (0..people).map(row).collect(),
            earlier: (0, 0),
            today: NaiveDate::from_ymd_opt(2026, 12, 15).unwrap(),
        }
    }

    fn inputs(data: &Handover) -> Value {
        layout_inputs(data, PayslipLanguage::Ar, HandoverLayout::List)
    }

    /// T-0150: the sheet says that older salaries are handed over too, and adds them to no amount of its own.
    #[test]
    fn earlier_salaries_are_named_beside_the_amounts() {
        let mut data = data(3, RunStatus::Locked);
        let before = inputs(&data);
        data.earlier = (2, 700_000);
        let with = inputs(&data);
        assert_eq!(before["banners"].as_array().unwrap().len(), 0);
        assert!(
            with["banners"][0]
                .as_str()
                .unwrap()
                .contains(&format_money(700_000))
        );
        assert_eq!(with["total"], before["total"]);
        assert_eq!(with["due"], before["due"]);
        let alone = layout_inputs(&data, PayslipLanguage::Ar, HandoverLayout::PerEmployee);
        assert_eq!(alone["banners"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn who_may_be_chosen() {
        let input = |unit: bool, ids: Option<u128>| HandoverInput {
            run_id: Uuid::nil(),
            org_unit_id: unit.then(Uuid::nil),
            employee_ids: ids.map(|n| (0..n).map(Uuid::from_u128).collect()),
            language: None,
            layout: None,
        };
        let code = |input: HandoverInput| chosen(&input).unwrap_err().details[0].code.clone();
        assert_eq!(chosen(&input(true, None)).unwrap(), None);
        let most = chosen(&input(false, Some(500))).unwrap().unwrap();
        assert_eq!(most.len(), 500);
        assert_eq!(code(input(false, Some(0))), "OUT_OF_RANGE");
        assert_eq!(code(input(false, Some(501))), "OUT_OF_RANGE");
        assert_eq!(code(input(true, Some(1))), "NOT_WITH_ORG_UNIT");
    }

    #[test]
    fn only_a_positive_net_is_handed_over() {
        let data = data(12, RunStatus::Locked);
        let totals = data.totals();
        assert_eq!(totals.net, totals.gross - totals.deductions);
        assert_eq!(totals.due_count, 10);
        assert_eq!(totals.due, totals.net + 12_050);
        let inputs = inputs(&data);
        assert_eq!(inputs["none"][6], true);
        assert_eq!(inputs["none"][11], true);
        assert_eq!(inputs["none"][0], false);
        assert_eq!(inputs["rows"][11][6], "-120.50");
        assert_eq!(inputs["rows"].as_array().unwrap().len(), 12);
        assert_eq!(inputs["total"][0], "المجموع · العدد 12");
    }

    #[test]
    fn a_locked_run_is_signed_and_an_approved_one_is_a_review_copy() {
        let locked = inputs(&data(3, RunStatus::Locked));
        assert_eq!(locked["columns"].as_array().unwrap().len(), 9);
        assert_eq!(locked["sign"], true);
        assert_eq!(locked["banners"], json!([]));
        // The lock's day is the Saudi day.
        assert_eq!(
            locked["meta"][0][1][1],
            "مقفل في \u{2066}2026-12-01\u{2069}"
        );
        assert_eq!(locked["meta"][0][2][1], "PR-1A2B3C4D");
        assert_eq!(locked["meta"][1][0][1], "كل موظفي المسير (3 من 3)");

        let approved = data(3, RunStatus::Approved);
        let review = inputs(&approved);
        assert_eq!(review["columns"].as_array().unwrap().len(), 7);
        assert_eq!(review["sign"], false);
        assert_eq!(review["banners"], json!([REVIEW_AR]));
        assert_eq!(
            approved.file_name("pdf"),
            "salary-handover-2026-11-PR-1A2B3C4D-review.pdf"
        );
    }

    #[test]
    fn a_sheet_that_leaves_people_out_says_so() {
        let mut part = data(3, RunStatus::Locked);
        part.run.employee_count = 5;
        let banners = inputs(&part)["banners"].clone();
        assert_eq!(banners, json!([part.partial_note(true)]));
        assert!(part.partial_note(true).contains("3 من 5"));
        let private = layout_inputs(&part, PayslipLanguage::Ar, HandoverLayout::PerEmployee);
        assert_eq!(private["banners"], json!([]));
        part.choice = Choice::Chosen;
        assert_eq!(inputs(&part)["banners"], json!([]));
        assert_eq!(inputs(&part)["meta"][1][0][1], "موظفون مختارون (3 من 5)");
    }

    /// Every layout compiles in both languages, also with one person and over a page break.
    #[test]
    fn the_sheet_renders() {
        use HandoverLayout::{List, PerEmployee};
        use PayslipLanguage::{Ar, En};
        for (people, status, language, layout, tagged) in [
            (60, RunStatus::Locked, Ar, List, true),
            (1, RunStatus::Locked, En, List, true),
            (16, RunStatus::Approved, Ar, List, false),
            (3, RunStatus::Locked, Ar, PerEmployee, true),
            (2, RunStatus::Approved, En, PerEmployee, false),
        ] {
            let inputs = layout_inputs(&data(people, status), language, layout);
            let pdf = render_pdf(&inputs, tagged)
                .unwrap_or_else(|e| panic!("{people} {status:?} {layout:?}: {e:?}"));
            assert!(pdf.starts_with(b"%PDF-"));
        }
    }

    /// The limits hold: the longest files stay under `documents::MAX_PDF_BYTES` (a larger one is
    /// refused). `cargo test -p reports --release the_longest_files -- --ignored`.
    #[test]
    #[ignore = "slow in a debug build; run by hand when the layout or a limit changes"]
    fn the_longest_files_fit() {
        for (people, layout) in [
            (TAGGED_ROWS, HandoverLayout::List),
            (MAX_ROWS, HandoverLayout::List),
            (TAGGED_PAPERS, HandoverLayout::PerEmployee),
            (MAX_PAPERS, HandoverLayout::PerEmployee),
        ] {
            let sheet = data(people, RunStatus::Locked);
            let inputs = layout_inputs(&sheet, PayslipLanguage::Ar, layout);
            render_pdf(&inputs, tagged(people, layout))
                .unwrap_or_else(|e| panic!("{people} {layout:?}: {e:?}"));
        }
    }

    #[test]
    fn the_workbook_has_the_same_rows_and_totals() {
        let locked = data(12, RunStatus::Locked);
        let totals = locked.totals();
        let printed = printed_sheet(&locked);
        assert_eq!(printed.sheet.columns.len(), 9);
        assert_eq!(printed.sheet.rows.len(), 12);
        assert_eq!(printed.total[6], Cell::Money(totals.net));
        assert_eq!(printed.sheet.rows[6][7], Cell::text(NOTHING_AR));
        assert_eq!(printed.sheet.rows[0].len(), 7, "the signature stays empty");
        assert!(render_printed(&[info_sheet(&locked)], &printed).is_ok());

        let review = data(12, RunStatus::Approved);
        assert_eq!(printed_sheet(&review).sheet.columns.len(), 7);
        assert!(
            info_sheet(&review)
                .rows
                .iter()
                .any(|r| r[1] == Cell::text(REVIEW_AR))
        );
    }
}
