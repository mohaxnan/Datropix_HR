//! The monthly attendance sheet of a legal entity as a paper and as a workbook (T-0149, spec ux/15
//! §12): one row a person, the decisions with their reasons, the differences. The numbers are the
//! sheet's own ([`attendance::sheet::export_data`]), never calculated again here; the permission is
//! the sheet's (`time.sheet.manage`) and only the people in reach are in the file.
//!
//! - An open sheet says on every page that it is a draft; the filters are printed.
//! - The manager's opinions are not in the file: they were given to HR, not for the record.
//! - The read transaction is closed before the file is rendered, and without the audit event no file
//!   leaves. Reasons are never logged.

use ::attendance::Attendance;
use ::attendance::compute::DayStatus;
use ::attendance::sheet::{
    self, PeopleFilter, SheetDayValue, SheetDecisionCode, SheetDifference, SheetDifferenceCause,
    SheetDifferenceStatus, SheetEmployee, SheetEmployeeState, SheetExport, SheetItem,
    SheetItemType, SheetOf, SheetStatus,
};
use access::Caller;
use audit::RequestMeta;
use chrono::NaiveDate;
use documents::RenderError;
use kernel::{AppError, Timestamp};
use payroll::payslip_pdf::{PayslipLanguage, month_name};
use serde_json::{Value, json};

use crate::handover::isolated;
use crate::xlsx::{Cell, Sheet, column, render};
use crate::{ReportFile, count, invalid};

/// The sheet layout (Typst source, part of the code).
pub const LAYOUT: &str = include_str!("month_sheet.typ");
/// People of one file.
pub const MAX_PEOPLE: usize = 1_000;
/// Up to here the PDF keeps its accessibility tags (people and decisions together).
const TAGGED_ROWS: usize = 300;

const TITLE_AR: &str = "كشف الحضور الشهري";
const DRAFT_AR: &str = "مسودة غير مؤكدة";
const NO_EFFECT_AR: &str = "هذا الكشف مؤكد بلا أثر على الرواتب.";
const PEOPLE_COLUMNS: [&str; 17] = [
    "م",
    "الرقم الوظيفي",
    "الاسم",
    "أيام العمل",
    "حضور",
    "غياب",
    "غياب بعذر",
    "إجازة",
    "بصمة ناقصة",
    "تأخير (د)",
    "خروج مبكر (د)",
    "نقص ساعات (د)",
    "مغطى باستئذان (د)",
    "مُعفى (د)",
    "إضافي مقبول (د)",
    "إضافي ينتظر (د)",
    "الحالة",
];
const DECISION_COLUMNS: [&str; 9] = [
    "الرقم الوظيفي",
    "الاسم",
    "اليوم",
    "النوع",
    "القرار",
    "الدقائق",
    "السبب",
    "قرره",
    "وقت القرار",
];

/// The sheet as a PDF (Arabic, A4 landscape). Permission, 404 and filters as
/// [`attendance::sheet::export_data`]; 400 `org_unit_id` TOO_MANY_ROWS when it is too long. Audited.
pub async fn pdf(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    of: impl Into<SheetOf>,
    month: &str,
    filter: &PeopleFilter,
) -> Result<ReportFile, AppError> {
    let data = sheet::export_data(module, caller, of, month, filter, MAX_PEOPLE).await?;
    let inputs = layout_inputs(&data, module.today());
    let tagged = data.people.len() + data.decisions.len() <= TAGGED_ROWS;
    let bytes = tokio::task::spawn_blocking(move || render_pdf(&inputs, tagged))
        .await
        .map_err(|_| AppError::internal())?
        .map_err(|error| match error {
            RenderError::TooLarge => invalid("org_unit_id", "TOO_MANY_ROWS"),
            // The kind only: never the inputs (personal data).
            error => {
                tracing::error!(error = %error, "attendance sheet render failed");
                AppError::internal()
            }
        })?;
    sheet::record_export(module, caller, meta, &data, filter, "PDF").await?;
    Ok(ReportFile {
        file_name: file_name(&data, "pdf"),
        row_count: data.people.len(),
        bytes,
    })
}

/// The same people and decisions, and the differences, as an Excel workbook (Arabic). Audited.
pub async fn xlsx(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    of: impl Into<SheetOf>,
    month: &str,
    filter: &PeopleFilter,
) -> Result<ReportFile, AppError> {
    let data = sheet::export_data(module, caller, of, month, filter, MAX_PEOPLE).await?;
    let book = workbook(&data, module.today());
    let bytes = tokio::task::spawn_blocking(move || render(&book))
        .await
        .map_err(|_| AppError::internal())??;
    sheet::record_export(module, caller, meta, &data, filter, "XLSX").await?;
    Ok(ReportFile {
        file_name: file_name(&data, "xlsx"),
        row_count: data.people.len(),
        bytes,
    })
}

// --- texts ----------------------------------------------------------------------------------------

fn confirmed(data: &SheetExport) -> bool {
    data.sheet.status == SheetStatus::Confirmed
}

fn file_name(data: &SheetExport, extension: &str) -> String {
    let state = match data.sheet.version_no {
        Some(version) if confirmed(data) => format!("v{version}"),
        _ => "draft".to_owned(),
    };
    let of = match data.sheet.pay_group {
        Some(_) => "pay-group-",
        None => "",
    };
    format!(
        "attendance-sheet-{of}{}-{state}.{extension}",
        data.sheet.month
    )
}

/// The company, and the pay group whose own sheet it is.
fn company_ar(data: &SheetExport) -> String {
    match &data.sheet.pay_group {
        Some(group) => format!("{} · {}", data.entity_name_ar, group.name_ar),
        None => data.entity_name_ar.clone(),
    }
}

fn status_ar(data: &SheetExport) -> String {
    let sheet = &data.sheet;
    match sheet.version_no {
        Some(version) if confirmed(data) => format!("مؤكد · النسخة {version}"),
        _ if sheet.reopened => "مفتوح · أُعيد فتحه".to_owned(),
        _ if sheet.month_running => "مفتوح · الشهر جارٍ".to_owned(),
        _ => "مفتوح".to_owned(),
    }
}

/// «2026-12-02 09:30» in Saudi Arabia.
fn moment(at: &Timestamp) -> String {
    (at.as_datetime() + chrono::Duration::hours(3))
        .format("%Y-%m-%d %H:%M")
        .to_string()
}

/// A day or a time in a left-to-right isolate: bare digits turn around inside Arabic text.
fn ltr(text: &str) -> String {
    format!("\u{2066}{text}\u{2069}")
}

fn filters_ar(data: &SheetExport) -> String {
    let mut parts = Vec::new();
    if let Some(unit) = &data.org_unit_name_ar {
        parts.push(format!("{unit} والأقسام التابعة له"));
    }
    if let Some(q) = &data.q {
        parts.push(format!("بحث: {q}"));
    }
    if parts.is_empty() {
        "كل من تشملهم صلاحيتك".to_owned()
    } else {
        parts.join(" · ")
    }
}

fn state_ar(person: &SheetEmployee) -> String {
    match (&person.state, &person.exclusion) {
        (_, Some(exclusion)) => format!("خارج الكشف: {}", exclusion.reason),
        (SheetEmployeeState::NeedsDecision, None) => {
            format!("يحتاج قرارًا ({})", person.open_items)
        }
        _ => "جاهز".to_owned(),
    }
}

const fn type_ar(item: SheetItemType) -> &'static str {
    match item {
        SheetItemType::Absence => "غياب بلا إجازة",
        SheetItemType::LeavePending => "إجازة تنتظر الاعتماد",
        SheetItemType::MissingPunch => "بصمة ناقصة",
        SheetItemType::Overtime => "عمل إضافي",
        SheetItemType::CorrectionPending => "تصحيح ينتظر",
        SheetItemType::NoPattern => "بلا نمط دوام",
        SheetItemType::Policy => "حسب سياسة الشركة",
    }
}

const fn decision_ar(code: SheetDecisionCode) -> &'static str {
    match code {
        SheetDecisionCode::Confirmed => "تأكيد الغياب",
        SheetDecisionCode::Excused => "غياب بعذر بلا حسم",
        SheetDecisionCode::Kept => "اعتماد اليوم كما هو",
        SheetDecisionCode::NotWorked => "لم يعمل هذا اليوم",
        SheetDecisionCode::Accepted => "قبول الساعات",
        SheetDecisionCode::Refused => "رفض الساعات",
        SheetDecisionCode::NotAWorkDay => "ليس يوم عمل",
        SheetDecisionCode::Waived => "إعفاء هذا اليوم",
    }
}

const fn day_ar(status: DayStatus) -> &'static str {
    match status {
        DayStatus::Present => "حاضر",
        DayStatus::Absent => "غياب",
        DayStatus::OnLeave => "إجازة",
        DayStatus::Weekend => "راحة أسبوعية",
        DayStatus::Holiday => "عطلة رسمية",
        DayStatus::NotScheduled => "بلا دوام",
        DayStatus::NotEmployed => "خارج مدة الخدمة",
    }
}

const fn cause_ar(cause: SheetDifferenceCause) -> &'static str {
    match cause {
        SheetDifferenceCause::Punch => "بصمة",
        SheetDifferenceCause::Correction => "تصحيح حضور",
        SheetDifferenceCause::Leave => "إجازة",
        SheetDifferenceCause::Holiday => "عطلة رسمية",
        SheetDifferenceCause::AfterClose => "أيام بعد إغلاق الكشف",
        SheetDifferenceCause::Exclusion => "كان خارج الكشف",
        SheetDifferenceCause::Employment => "تغيّر مدة الخدمة",
        SheetDifferenceCause::ShortAbsence => "استئذان",
        SheetDifferenceCause::OvertimeRequest => "طلب عمل إضافي",
        SheetDifferenceCause::PaidBefore => "اعتُمد الكشف بعد إرسال المسير",
        SheetDifferenceCause::BusinessTrip => "رحلة عمل",
    }
}

const fn difference_ar(status: SheetDifferenceStatus) -> &'static str {
    match status {
        SheetDifferenceStatus::Pending => "ينتظر القرار",
        SheetDifferenceStatus::Added => "أُضيف إلى راتب",
        SheetDifferenceStatus::Ignored => "لم يُحتسب",
        SheetDifferenceStatus::SettledOutside => "سُوّي خارج الرواتب",
        SheetDifferenceStatus::Void => "ملغى",
    }
}

/// A day of a difference in words: «حاضر · تأخير 20 د · إضافي مقبول 60 د».
fn value_ar(value: Option<&SheetDayValue>) -> String {
    let Some(day) = value else {
        return "لم يدخل الكشف المؤكد".to_owned();
    };
    let mut parts = vec![if day.absence_excused {
        "غياب بعذر".to_owned()
    } else {
        day_ar(day.status).to_owned()
    }];
    if day.missing_punch {
        parts.push("بصمة ناقصة".to_owned());
    }
    if day.missing_punch_not_worked {
        parts.push("لم يعمل هذا اليوم".to_owned());
    }
    for (label, minutes) in [
        ("تأخير", day.late_minutes),
        ("خروج مبكر", day.early_leave_minutes),
        ("نقص ساعات", day.short_minutes),
        ("مغطى باستئذان", day.excused_minutes),
        ("إضافي مقبول", day.overtime_accepted_minutes),
        ("إضافي مرفوض", day.overtime_refused_minutes),
        ("إضافي ينتظر", day.overtime_waiting_minutes),
    ] {
        if minutes > 0 {
            parts.push(format!("{label} {minutes} د"));
        }
    }
    if day.minutes_waived {
        parts.push("مُعفى من الحسم".to_owned());
    }
    if day.deduction_exempt {
        parts.push("معفى من خصومات الحضور".to_owned());
    }
    parts.join(" · ")
}

// --- PDF ------------------------------------------------------------------------------------------

fn render_pdf(inputs: &Value, tagged: bool) -> Result<Vec<u8>, RenderError> {
    if tagged {
        documents::render_pdf(LAYOUT, inputs)
    } else {
        documents::render_pdf_untagged(LAYOUT, inputs)
    }
}

/// The thirteen numbers of a person, in the order of [`PEOPLE_COLUMNS`].
fn numbers(person: &SheetEmployee) -> [i64; 13] {
    let t = &person.totals;
    [
        t.scheduled_days,
        t.present_days,
        t.absent_days,
        t.excused_days,
        t.leave_days,
        t.missing_punch_days,
        t.late_minutes,
        t.early_leave_minutes,
        t.short_minutes,
        t.excused_minutes,
        t.waived_minutes,
        t.overtime_accepted_minutes,
        t.overtime_waiting_minutes,
    ]
}

/// The inputs of `month_sheet.typ`.
fn layout_inputs(data: &SheetExport, today: NaiveDate) -> Value {
    let sheet = &data.sheet;
    let dash = || "—".to_owned();
    let people: Vec<Vec<String>> = data
        .people
        .iter()
        .enumerate()
        .map(|(index, person)| {
            let mut row = vec![
                (index + 1).to_string(),
                person.employee.employee_code.clone(),
                person.employee.full_name_ar.clone(),
            ];
            row.extend(numbers(person).iter().map(i64::to_string));
            row.push(state_ar(person));
            row
        })
        .collect();
    let decisions: Vec<[String; 9]> = data
        .decisions
        .iter()
        .filter_map(|item| {
            let decision = item.decision.as_ref()?;
            Some([
                item.employee.employee_code.clone(),
                item.employee.full_name_ar.clone(),
                isolated(item.work_date.as_naive()),
                type_ar(item.item_type).to_owned(),
                decision_ar(decision.decision).to_owned(),
                decision
                    .accepted_minutes
                    .map_or_else(dash, |m| m.to_string()),
                decision.reason.clone().unwrap_or_else(dash),
                decision
                    .decided_by
                    .as_ref()
                    .map_or_else(dash, |by| by.full_name_ar.clone()),
                ltr(&moment(&decision.decided_at)),
            ])
        })
        .collect();
    let mut banners = Vec::new();
    if sheet.without_effect {
        banners.push(NO_EFFECT_AR);
    }
    json!({
        "title": TITLE_AR,
        "company": company_ar(data),
        "period": month_name(&sheet.month, PayslipLanguage::Ar),
        "status": status_ar(data),
        "draft": (!confirmed(data)).then_some(DRAFT_AR),
        "meta": [
            [
                ["المدة", format!("{} إلى {}", isolated(sheet.from.as_naive()), isolated(sheet.to.as_naive()))],
                ["آخر يوم محسوب", sheet.computed_to.map_or_else(dash, |day| isolated(day.as_naive()))],
                ["طُبع في", isolated(today)],
            ],
            [
                ["أكّده", confirmed_by(data).unwrap_or_else(dash)],
                ["وقت التأكيد", confirmed_at(data).map_or_else(dash, |at| ltr(&at))],
                ["يشمل", format!("{} · العدد {}", filters_ar(data), data.people.len())],
            ],
        ],
        "banners": banners,
        "people": { "columns": PEOPLE_COLUMNS, "rows": people },
        "decisions": {
            "title": "القرارات",
            "columns": DECISION_COLUMNS,
            "rows": decisions,
            "empty": "لا توجد قرارات.",
        },
        "boxes": ["أعدّه", "راجعه", "أكّده"],
        "box_line": "الاسم / التوقيع / التاريخ",
        "foot": "د = دقيقة. الأرقام من كشف الحضور وقت الطباعة.",
        "page": ["صفحة", "من"],
    })
}

/// Only of the version in force: a reopened sheet is a draft again.
fn confirmed_by(data: &SheetExport) -> Option<String> {
    confirmed(data)
        .then_some(data.sheet.confirmed_by.as_ref())
        .flatten()
        .map(|by| by.full_name_ar.clone())
}

fn confirmed_at(data: &SheetExport) -> Option<String> {
    confirmed(data)
        .then_some(data.sheet.confirmed_at.as_ref())
        .flatten()
        .map(moment)
}

// --- Excel ----------------------------------------------------------------------------------------

fn workbook(data: &SheetExport, today: NaiveDate) -> Vec<Sheet> {
    vec![
        info_sheet(data, today),
        people_sheet(&data.people),
        decisions_sheet(&data.decisions),
        differences_sheet(&data.differences),
    ]
}

fn info_sheet(data: &SheetExport, today: NaiveDate) -> Sheet {
    let sheet = &data.sheet;
    let mut rows = vec![
        vec![Cell::text("التقرير"), Cell::text(TITLE_AR)],
        vec![Cell::text("تاريخ الإعداد"), Cell::Date(today)],
        vec![
            Cell::text("الكيان القانوني"),
            Cell::text(&data.entity_name_ar),
        ],
        vec![
            Cell::text("الشهر"),
            Cell::text(month_name(&sheet.month, PayslipLanguage::Ar)),
        ],
        vec![
            Cell::text("مجموعة الرواتب"),
            Cell::opt_text(sheet.pay_group.as_ref().map(|group| group.name_ar.as_str())),
        ],
        vec![Cell::text("من يوم"), Cell::Date(sheet.from.as_naive())],
        vec![Cell::text("إلى يوم"), Cell::Date(sheet.to.as_naive())],
        vec![Cell::text("الحالة"), Cell::text(status_ar(data))],
        vec![
            Cell::text("آخر يوم محسوب"),
            Cell::opt_date(sheet.computed_to.map(|day| day.as_naive())),
        ],
        vec![
            Cell::text("أكّده"),
            Cell::opt_text(confirmed_by(data).as_deref()),
        ],
        vec![
            Cell::text("وقت التأكيد"),
            Cell::opt_text(confirmed_at(data).as_deref()),
        ],
        vec![Cell::text("يشمل"), Cell::text(filters_ar(data))],
        vec![
            Cell::text("عدد الموظفين"),
            Cell::Int(count(data.people.len())),
        ],
    ];
    let mut note = |text: &str| rows.push(vec![Cell::text("ملاحظة"), Cell::text(text)]);
    if !confirmed(data) {
        note(DRAFT_AR);
    }
    if sheet.without_effect {
        note(NO_EFFECT_AR);
    }
    Sheet {
        name: "معلومات التقرير",
        columns: vec![column("البند", 28.0), column("القيمة", 60.0)],
        rows,
    }
}

fn people_sheet(people: &[SheetEmployee]) -> Sheet {
    let columns = PEOPLE_COLUMNS
        .iter()
        .map(|&header| {
            let width = match header {
                "م" => 6.0,
                "الاسم" | "الحالة" => 34.0,
                _ => 14.0,
            };
            column(header, width)
        })
        .collect();
    let rows = people
        .iter()
        .enumerate()
        .map(|(index, person)| {
            let mut row = vec![
                Cell::Int(count(index + 1)),
                Cell::text(&person.employee.employee_code),
                Cell::text(&person.employee.full_name_ar),
            ];
            row.extend(numbers(person).map(Cell::Int));
            row.push(Cell::text(state_ar(person)));
            row
        })
        .collect();
    Sheet {
        name: "الموظفون",
        columns,
        rows,
    }
}

fn decisions_sheet(decisions: &[SheetItem]) -> Sheet {
    let widths = [14.0, 34.0, 12.0, 22.0, 22.0, 10.0, 44.0, 34.0, 18.0];
    let rows = decisions
        .iter()
        .filter_map(|item| {
            let decision = item.decision.as_ref()?;
            Some(vec![
                Cell::text(&item.employee.employee_code),
                Cell::text(&item.employee.full_name_ar),
                Cell::Date(item.work_date.as_naive()),
                Cell::text(type_ar(item.item_type)),
                Cell::text(decision_ar(decision.decision)),
                decision.accepted_minutes.map_or(Cell::Empty, Cell::Int),
                Cell::opt_text(decision.reason.as_deref()),
                Cell::opt_text(
                    decision
                        .decided_by
                        .as_ref()
                        .map(|by| by.full_name_ar.as_str()),
                ),
                Cell::text(moment(&decision.decided_at)),
            ])
        })
        .collect();
    Sheet {
        name: "القرارات",
        columns: DECISION_COLUMNS
            .iter()
            .zip(widths)
            .map(|(&header, width)| column(header, width))
            .collect(),
        rows,
    }
}

fn differences_sheet(differences: &[SheetDifference]) -> Sheet {
    let rows = differences
        .iter()
        .map(|difference| {
            vec![
                Cell::text(&difference.employee.employee_code),
                Cell::text(&difference.employee.full_name_ar),
                Cell::Date(difference.work_date.as_naive()),
                Cell::text(month_name(&difference.month, PayslipLanguage::Ar)),
                Cell::text(cause_ar(difference.cause)),
                Cell::text(value_ar(difference.before.as_ref())),
                Cell::text(value_ar(Some(&difference.after))),
                Cell::text(if difference.against_employee {
                    "نعم"
                } else {
                    "لا"
                }),
                Cell::text(difference_ar(difference.status)),
                Cell::opt_text(
                    difference
                        .added_to_month
                        .as_deref()
                        .map(|month| month_name(month, PayslipLanguage::Ar))
                        .as_deref(),
                ),
                Cell::opt_text(difference.reason.as_deref()),
                Cell::opt_text(
                    difference
                        .decided_by
                        .as_ref()
                        .map(|by| by.full_name_ar.as_str()),
                ),
                Cell::opt_text(difference.decided_at.as_ref().map(moment).as_deref()),
            ]
        })
        .collect();
    Sheet {
        name: "الفروقات",
        columns: vec![
            column("الرقم الوظيفي", 14.0),
            column("الاسم", 34.0),
            column("اليوم", 12.0),
            column("من كشف", 16.0),
            column("سبب الفرق", 22.0),
            column("كان", 40.0),
            column("أصبح", 40.0),
            column("حسم على الموظف", 14.0),
            column("الحالة", 20.0),
            column("أُضيف إلى راتب", 16.0),
            column("السبب", 44.0),
            column("قرره", 34.0),
            column("وقت القرار", 18.0),
        ],
        rows,
    }
}

#[cfg(test)]
mod tests {
    use ::attendance::sheet::{
        SheetCounts, SheetDecision, SheetDifferenceCounts, SheetExclusion, SheetItemGroup,
        SheetItemState, SheetPayRunState, SheetTotals, TimeSheet,
    };
    use kernel::{CivilDate, EmployeeRef};
    use tenancy::settings::{
        SheetAttendanceSource, SheetDeductionRule, SheetDifferenceRecovery,
        SheetOpenExceptionsRule, SheetPolicy,
    };

    use uuid::Uuid;

    use super::*;

    /// Invented people.
    fn who(n: usize) -> EmployeeRef {
        EmployeeRef {
            id: Uuid::from_u128(n as u128),
            employee_code: format!("E-{n:04}"),
            full_name_ar: if n == 2 {
                "عبدالرحمن بن عبدالعزيز بن عبداللطيف بن عبدالوهاب التجريبي الطويل جدًا".to_owned()
            } else {
                "سارة أحمد سعد التجريبي".to_owned()
            },
            full_name_en: "Sara Ahmed Saad Sample".to_owned(),
        }
    }

    fn at(text: &str) -> Timestamp {
        Timestamp::from_datetime(chrono::DateTime::parse_from_rfc3339(text).unwrap().to_utc())
    }

    fn day(n: u32) -> CivilDate {
        CivilDate::from_ymd(2026, 11, n).unwrap()
    }

    fn value(status: DayStatus, late: i64) -> SheetDayValue {
        SheetDayValue {
            status,
            leave_type_code: None,
            check_in: None,
            check_out: None,
            missing_punch: false,
            missing_punch_not_worked: false,
            absence_excused: false,
            minutes_waived: false,
            late_minutes: late,
            early_leave_minutes: 0,
            short_minutes: 0,
            overtime_accepted_minutes: 0,
            overtime_refused_minutes: 0,
            overtime_waiting_minutes: 0,
            excused_minutes: 0,
            overtime_requested_minutes: None,
            deduction_exempt: false,
        }
    }

    fn export(people: usize, status: SheetStatus) -> SheetExport {
        let confirmed = status == SheetStatus::Confirmed;
        SheetExport {
            entity_name_ar: "شركة المثال للتجارة".to_owned(),
            org_unit_name_ar: Some("المستودع".to_owned()),
            q: None,
            sheet: TimeSheet {
                legal_entity_id: Uuid::from_u128(9),
                pay_group: None,
                month: "2026-11".to_owned(),
                from: day(1),
                to: day(30),
                computed_to: Some(day(30)),
                closes_on: day(30),
                status,
                month_running: false,
                reopened: !confirmed,
                version_no: Some(2),
                // 22:30 UTC is already the next day in Saudi Arabia.
                confirmed_at: Some(at("2026-12-01T22:30:00Z")),
                confirmed_by: Some(who(1)),
                counts: SheetCounts::default(),
                policy: SheetPolicy {
                    attendance_source: SheetAttendanceSource::Live,
                    late_deduction: SheetDeductionRule::Unset,
                    late_allowance_minutes: 0,
                    late_rounding_minutes: 0,
                    early_leave_deduction: SheetDeductionRule::Unset,
                    short_hours_deduction: SheetDeductionRule::Unset,
                    missing_punch_deduction: SheetDeductionRule::Unset,
                    open_exceptions: SheetOpenExceptionsRule::Warn,
                    close_day: None,
                    difference_recovery: SheetDifferenceRecovery::Off,
                },
                no_punches: false,
                suspicious_days: Vec::new(),
                team_reviews: Vec::new(),
                without_effect: false,
                left_out: false,
                facts_key: None,
                pay_run_state: SheetPayRunState::None,
                differences: SheetDifferenceCounts::default(),
                review_request_id: None,
            },
            people: (1..=people)
                .map(|n| SheetEmployee {
                    employee: who(n),
                    org_unit_id: None,
                    employed_from: None,
                    employed_to: None,
                    state: if n == 3 {
                        SheetEmployeeState::Excluded
                    } else {
                        SheetEmployeeState::Clear
                    },
                    open_items: 0,
                    own_record: false,
                    exclusion: (n == 3).then(|| SheetExclusion {
                        reason: "جهاز الفرع معطل".to_owned(),
                        excluded_by: None,
                        excluded_at: at("2026-12-01T08:00:00Z"),
                    }),
                    totals: SheetTotals {
                        scheduled_days: 26,
                        present_days: 25,
                        absent_days: 1,
                        late_minutes: 35,
                        ..SheetTotals::default()
                    },
                })
                .collect(),
            decisions: vec![SheetItem {
                item_type: SheetItemType::Absence,
                group: SheetItemGroup::Decide,
                state: SheetItemState::Decided,
                must_decide: true,
                own_record: false,
                employee: who(1),
                work_date: day(9),
                facts_key: "k".to_owned(),
                day_status: DayStatus::Absent,
                check_in: None,
                check_out: None,
                shift_id: None,
                late_minutes: 0,
                early_leave_minutes: 0,
                short_minutes: 0,
                deducted_minutes: 0,
                deduction_exempt: false,
                excused_minutes: 0,
                short_absences: vec![],
                overtime_requests: vec![],
                overtime: None,
                correction: None,
                leave: None,
                opinion: None,
                decision: Some(SheetDecision {
                    id: Uuid::from_u128(7),
                    decision: SheetDecisionCode::Excused,
                    accepted_minutes: None,
                    reason: Some("=1+1".to_owned()),
                    decided_by: None,
                    decided_at: at("2026-12-01T08:00:00Z"),
                }),
                day_changed: false,
            }],
            differences: vec![SheetDifference {
                id: Uuid::from_u128(8),
                legal_entity_id: Uuid::from_u128(9),
                pay_group_id: None,
                month: "2026-10".to_owned(),
                work_date: CivilDate::from_ymd(2026, 10, 20).unwrap(),
                employee: who(2),
                own_record: false,
                cause: SheetDifferenceCause::Punch,
                status: SheetDifferenceStatus::Pending,
                before: Some(value(DayStatus::Absent, 0)),
                after: value(DayStatus::Present, 20),
                against_employee: false,
                facts_key: "k".to_owned(),
                target_month: Some("2026-11".to_owned()),
                open_months: vec!["2026-11".to_owned()],
                added_to_month: None,
                reason: None,
                decided_by: None,
                decided_at: None,
                created_at: at("2026-12-01T08:00:00Z"),
            }],
        }
    }

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 2).unwrap()
    }

    #[test]
    fn an_open_sheet_is_a_draft_and_names_nobody_who_confirmed() {
        let open = export(3, SheetStatus::Open);
        let inputs = layout_inputs(&open, today());
        assert_eq!(inputs["draft"], DRAFT_AR);
        assert_eq!(inputs["meta"][1][0][1], "—");
        assert_eq!(inputs["status"], "مفتوح · أُعيد فتحه");
        assert_eq!(
            file_name(&open, "pdf"),
            "attendance-sheet-2026-11-draft.pdf"
        );
        assert!(
            info_sheet(&open, today())
                .rows
                .iter()
                .any(|row| row[1] == Cell::text(DRAFT_AR))
        );

        let closed = export(3, SheetStatus::Confirmed);
        let inputs = layout_inputs(&closed, today());
        assert_eq!(inputs["draft"], Value::Null);
        assert_eq!(inputs["status"], "مؤكد · النسخة 2");
        // The Saudi day and time.
        assert_eq!(inputs["meta"][1][1][1], "\u{2066}2026-12-02 01:30\u{2069}");
        assert_eq!(
            file_name(&closed, "xlsx"),
            "attendance-sheet-2026-11-v2.xlsx"
        );
    }

    #[test]
    fn rows_carry_the_numbers_the_reason_and_the_filter() {
        let data = export(3, SheetStatus::Confirmed);
        let inputs = layout_inputs(&data, today());
        let row = inputs["people"]["rows"][0].as_array().unwrap().clone();
        assert_eq!(row.len(), PEOPLE_COLUMNS.len());
        assert_eq!(row[3], "26");
        assert_eq!(row[9], "35");
        assert_eq!(
            inputs["people"]["rows"][2][16],
            "خارج الكشف: جهاز الفرع معطل"
        );
        assert_eq!(inputs["decisions"]["rows"][0][6], "=1+1");
        assert_eq!(
            inputs["meta"][1][2][1],
            "المستودع والأقسام التابعة له · العدد 3"
        );
    }

    #[test]
    fn the_workbook_has_four_sheets_with_text_cells() {
        let data = export(3, SheetStatus::Confirmed);
        let book = workbook(&data, today());
        let names: Vec<_> = book.iter().map(|sheet| sheet.name).collect();
        assert_eq!(
            names,
            ["معلومات التقرير", "الموظفون", "القرارات", "الفروقات"]
        );
        for sheet in &book {
            assert!(sheet.rows.iter().all(|r| r.len() == sheet.columns.len()));
        }
        // Text stays text: `xlsx` writes it as a string cell, never as a formula.
        assert_eq!(book[2].rows[0][6], Cell::text("=1+1"));
        assert_eq!(book[3].rows[0][5], Cell::text("غياب"));
        assert_eq!(book[3].rows[0][6], Cell::text("حاضر · تأخير 20 د"));
        assert!(render(&book).is_ok());
        assert_eq!(value_ar(None), "لم يدخل الكشف المؤكد");
    }

    /// Draft and confirmed, with and without decisions, over a page break, with and without tags.
    #[test]
    fn the_paper_renders() {
        for (people, status, decided, tagged) in [
            (60, SheetStatus::Open, true, true),
            (1, SheetStatus::Confirmed, false, true),
            (40, SheetStatus::Confirmed, true, false),
        ] {
            let mut data = export(people, status);
            if !decided {
                data.decisions.clear();
            }
            let pdf = render_pdf(&layout_inputs(&data, today()), tagged)
                .unwrap_or_else(|e| panic!("{people} {status:?}: {e:?}"));
            assert!(pdf.starts_with(b"%PDF-"));
        }
        let mut empty = export(0, SheetStatus::Open);
        empty.decisions.clear();
        assert!(render_pdf(&layout_inputs(&empty, today()), true).is_ok());
    }

    /// `cargo test -p reports --release the_longest_sheet -- --ignored`.
    #[test]
    #[ignore = "slow in a debug build; run by hand when the layout or a limit changes"]
    fn the_longest_sheet_fits() {
        for people in [TAGGED_ROWS - 1, MAX_PEOPLE] {
            let data = export(people, SheetStatus::Confirmed);
            render_pdf(&layout_inputs(&data, today()), people < TAGGED_ROWS)
                .unwrap_or_else(|e| panic!("{people}: {e:?}"));
        }
    }
}
