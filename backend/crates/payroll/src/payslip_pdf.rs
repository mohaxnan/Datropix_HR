//! The payslip as a PDF (card T-0126), Arabic or English: the stored payslip (lines, totals,
//! carried-forward amounts) + the employee's names and job title (people) + the legal entity's name
//! (tenancy), typeset by the `documents` crate with the layout `payslip.typ`. Nothing is stored:
//! the PDF is rendered on demand from the frozen payslip, so it always equals the JSON payslip.

use std::sync::{Mutex, MutexGuard, PoisonError};

use chrono::NaiveDate;
use db::TenantTx;
use documents::RenderError;
use kernel::{AppError, ErrorCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tenancy::settings::OvertimeDayRule;
use uuid::Uuid;

use crate::calc::{
    JOINER_DIFFERENCE_ALLOWANCE, JOINER_DIFFERENCE_BASIC, LineKind, LineUnit, OvertimeBasis,
    PAID_LEAVE_ALLOWANCE, PAID_LEAVE_BASIC, PayLine, SALARY_CHANGE_ALLOWANCE, SALARY_CHANGE_BASIC,
    is_salary_change, is_salary_cut,
};
use crate::columns::OutsideSum;
use crate::entry_ways::OutsideRunAmount;
use crate::payments::PayslipEarlierSalary;
use crate::payslips::{CarryReason, PayComponentName, Payslip};
use crate::runs::{OTHER_DEDUCTION, PayrollRun, RunStatus};
use crate::work_days::WorkDays;

/// The payslip layout (Typst source, part of the code).
pub const LAYOUT: &str = include_str!("payslip.typ");

/// The language of a payslip PDF (same codes as the letters).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PayslipLanguage {
    #[default]
    Ar,
    En,
}

/// Who and where, as printed in the header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PayslipHeader {
    pub company_ar: String,
    pub company_en: String,
    pub employee_name_ar: String,
    pub employee_name_en: String,
    pub employee_code: String,
    pub job_title_ar: Option<String>,
    pub job_title_en: Option<String>,
    /// The employee's own pay components: (code, Arabic name, English name) — printed instead of
    /// the code (T-0140, UAT L13).
    pub component_names: Vec<(String, String, String)>,
    /// The names of the company's allowances frozen on the payslip (T-0280 S2): they win.
    pub frozen_names: Vec<PayComponentName>,
    /// [`crate::payslips::PayslipFacts::words`]: the payslip stays as it was printed.
    pub words: u8,
}

impl PayslipHeader {
    /// Calculated when our word for a deduction was «حسم» (T-0278 S10).
    pub(crate) const fn old_words(&self) -> bool {
        self.words == 0
    }
}

/// The printed name of a line: a built-in label, else the employee's component name, else the code.
fn label_of(code: &str, header: &PayslipHeader, language: PayslipLanguage) -> String {
    if let Some(name) = header.frozen_names.iter().find(|name| name.code == code) {
        return match language {
            PayslipLanguage::Ar => name.name_ar.clone(),
            PayslipLanguage::En => name.name_en.clone(),
        };
    }
    let own = || header.component_names.iter().any(|(own, _, _)| own == code);
    // As ever, a component of the company keeps its own name before an entry type.
    match old_label(code, header.words).filter(|_| always_ours(code, header.words) || !own()) {
        Some((ar, _)) if language == PayslipLanguage::Ar => ar.to_owned(),
        Some((_, en)) => en.to_owned(),
        None => label_with(code, &header.component_names, language),
    }
}

/// A line whose name of then no name of the company replaces: one the system writes, and on a payslip of before T-0280 S3c the
/// allowances of [`OLD_NAMES`], which printed our name also for who had a component with that code (q1088-1).
fn always_ours(code: &str, words: u8) -> bool {
    let named = |names: &[(&str, &str, &str)]| names.iter().any(|(ours, _, _)| *ours == code);
    named(SYSTEM_LABELS) || (words < 2 && named(OLD_NAMES))
}

/// The (Arabic, English) name that payslips of `words` ([`crate::payslips::PayslipFacts::words`]) print for `code`. None: the one
/// of today.
fn old_label(code: &str, words: u8) -> Option<(&'static str, &'static str)> {
    let find = |names: &'static [(&str, &str, &str)]| {
        let found = names.iter().find(|(old, _, _)| *old == code);
        found.map(|(_, ar, en)| (*ar, *en))
    };
    let named = (words < 2)
        .then(|| find(OLD_NAMES))
        .flatten()
        .or_else(|| (words < 3).then(|| find(OLD_ITEM_NAMES)).flatten())
        .or_else(|| (words < 4).then(|| find(OLD_KPI_NAME)).flatten());
    let worded = OLD_WORDS
        .iter()
        .find(|(old, _)| words == 0 && *old == code)
        .map(|(_, ar)| *ar);
    match (worded, named) {
        (Some(ar), Some((_, en))) => Some((ar, en)),
        (Some(ar), None) => Some((ar, crate::entry_names::label(code)?.1)),
        (None, named) => named,
    }
}

/// What the item was called until it was renamed (T-0280 S3q, ML-1066; Arabic, English): such a name still finds it.
pub(crate) fn name_before(code: &str) -> Option<(&'static str, &'static str)> {
    let mut names = OLD_ITEM_NAMES.iter().chain(OLD_KPI_NAME);
    let found = names.find(|(old, _, _)| *old == code);
    found.map(|(_, ar, en)| (*ar, *en))
}

/// The (Arabic, English) name of a line on a payslip of `words` ([`crate::payslips::PayslipFacts::words`]), when `today` is what
/// it is called now: what [`label_of`] prints, for lists beside payslips (q1009-2). A frozen name is not looked at here.
pub(crate) fn name_then(code: &str, words: u8, today: (String, String)) -> (String, String) {
    // A component of the company keeps its own name before an entry type.
    let ours = || always_ours(code, words) || today.0 == line_label(code, PayslipLanguage::Ar);
    match old_label(code, words).filter(|_| ours()) {
        Some((ar, en)) => (ar.to_owned(), en.to_owned()),
        None => today,
    }
}

/// What payslips calculated before the name of ML-1066 call the item that was renamed then. Never add to it.
const OLD_KPI_NAME: &[(&str, &str, &str)] =
    &[("ADD_READY_KPI", "مكافأة مؤشرات الأداء", "KPI bonus")];

/// What payslips calculated before T-0280 S3q call the items that were renamed then. Never add to it.
const OLD_ITEM_NAMES: &[(&str, &str, &str)] = &[
    ("OVERTIME", "العمل الإضافي", "Overtime"),
    ("UNPAID_LEAVE", "إجازة بدون راتب", "Unpaid leave"),
    (
        "SICK_LEAVE_REDUCED",
        "خصم الإجازة المرضية",
        "Sick leave deduction",
    ),
    ("LATE", "خصم التأخير", "Late arrival"),
    ("EARLY_LEAVE", "خصم الخروج المبكر", "Early leave"),
    ("MISSING_PUNCH", "خصم البصمة الناقصة", "Missing punch"),
    ("ABSENCE", "خصم الغياب", "Absence"),
    ("OTHER_ADDITION", "إضافة أخرى", "Other addition"),
    (OTHER_DEDUCTION, "خصم آخر", "Other deduction"),
    (
        "DAMAGE_OR_LOSS",
        "تلف أو فقدان عهدة",
        "Damage or loss of company property",
    ),
    (
        "ADD_READY_SALES_INCENTIVE",
        "حافز المبيعات",
        "Sales incentive",
    ),
    ("ADD_READY_PERFORMANCE", "مكافأة الأداء", "Performance bonus"),
    (
        "ADD_READY_RETENTION",
        "مكافأة الاستمرار في العمل",
        "Retention bonus",
    ),
    ("ADD_READY_RAMADAN", "مكافأة رمضان", "Ramadan bonus"),
    ("ADD_READY_EID", "مكافأة العيد", "Eid bonus"),
    (
        "ADD_READY_TRIP_EXPENSES",
        "مصاريف رحلة عمل",
        "Business trip expenses",
    ),
    ("DED_READY_ADJUSTMENT", "تسوية يدوية", "Manual adjustment"),
];

/// What payslips calculated before T-0280 S3c call the lines that were renamed then. Never add to it.
const OLD_NAMES: &[(&str, &str, &str)] = &[
    ("BASIC", "الراتب الأساسي", "Basic salary"),
    ("HOUSING", "بدل السكن", "Housing allowance"),
    ("TRANSPORT", "بدل النقل", "Transport allowance"),
];

/// What payslips calculated before T-0278 S10 call the lines whose Arabic name changed. Never add to it.
const OLD_WORDS: &[(&str, &str)] = &[
    (OTHER_DEDUCTION, "حسم آخر"),
    ("WORK_DAYS_DEDUCTED", "حسم أيام عمل"),
    ("ABSENCE", "حسم الغياب"),
    ("SICK_LEAVE_REDUCED", "حسم الإجازة المرضية"),
    ("LATE", "حسم التأخير"),
    ("EARLY_LEAVE", "حسم الخروج المبكر"),
    ("SHORT_HOURS", "حسم نقص الساعات"),
    ("CUSTODY_DAMAGE", "حسم تلف أو فقد عهدة"),
];

/// The printed name of a line: the free name frozen on it (T-0180), else [`label_of`] its code.
fn line_name(line: &PayLine, header: &PayslipHeader, language: PayslipLanguage) -> String {
    match (&line.name_ar, &line.name_en, language) {
        (Some(_), Some(en), PayslipLanguage::En) => en.clone(),
        (Some(ar), _, _) => ar.clone(),
        // The days before joining, of which allowance (T-0278 S7).
        (None, _, _) if line.code == JOINER_DIFFERENCE_ALLOWANCE => {
            let of = label_of(line.component(), header, language);
            match language {
                PayslipLanguage::Ar => format!("{JOINER_AR}: {of}"),
                PayslipLanguage::En => format!("{JOINER_EN}: {of}"),
            }
        }
        // The days before a salary change, of which allowance (T-0280 S7).
        (None, _, _) if line.code == SALARY_CHANGE_ALLOWANCE => {
            let of = label_of(line.component(), header, language);
            format!("{}: {of}", change_name(is_salary_cut(line), language))
        }
        (None, _, _) if is_salary_cut(line) => change_name(true, language).to_owned(),
        // The days of annual leave, of which allowance (T-0280 S7).
        (None, _, _) if line.code == PAID_LEAVE_ALLOWANCE => {
            let of = label_of(line.component(), header, language);
            match language {
                PayslipLanguage::Ar => format!("{LEAVE_AR}: {of}"),
                PayslipLanguage::En => format!("{LEAVE_EN}: {of}"),
            }
        }
        (None, _, _) => label_of(&line.code, header, language),
    }
}

/// What the lines of the days before joining are called, as on the screen (`packages/i18n` payroll `line.*`, `beforeJoining`,
/// `beforeChange`, `onLeave`); the name of an allowance stands behind it. No payslip keeps these names, so old ones print them too.
const JOINER_AR: &str = "فرق تناسب الموظف الجديد";
const JOINER_EN: &str = "New joiner proration";
/// The same of the days before a salary change inside the month, and of the allowances in the days of annual leave.
const CHANGE_AR: &str = "تسوية زيادة الرواتب بأثر رجعي";
const CHANGE_EN: &str = "Retroactive salary increase adjustment";
/// The same when the pay went down ([`is_salary_cut`]); of the allowances together in [`CUT_ALLOWANCES`].
const CUT_AR: &str = "تسوية تغيير الراتب";
const CUT_EN: &str = "Salary change adjustment";
const CUT_ALLOWANCES: (&str, &str) = (
    "تسوية تغيير الراتب: البدلات",
    "Salary change adjustment: allowances",
);
const LEAVE_AR: &str = "بدلات تداخل الإجازات";
const LEAVE_EN: &str = "Overlapping leave allowances";

/// What the line of the basic pay before a salary change is called.
pub(crate) fn change_name(cut: bool, language: PayslipLanguage) -> &'static str {
    match (cut, language) {
        (true, PayslipLanguage::Ar) => CUT_AR,
        (true, PayslipLanguage::En) => CUT_EN,
        (false, PayslipLanguage::Ar) => CHANGE_AR,
        (false, PayslipLanguage::En) => CHANGE_EN,
    }
}

/// The name of each code of a salary change that is a cut in one of `lines`: a column of several people takes it over the name of a
/// raise (q1145-2), as on the screen.
pub(crate) fn cut_names<'a>(lines: impl Iterator<Item = &'a PayLine>) -> Vec<PayComponentName> {
    let codes: std::collections::BTreeSet<&str> = lines
        .filter(|line| is_salary_cut(line))
        .map(|line| line.code.as_str())
        .collect();
    codes
        .into_iter()
        .map(|code| {
            let (name_ar, name_en) = match code {
                SALARY_CHANGE_ALLOWANCE => CUT_ALLOWANCES,
                _ => (CUT_AR, CUT_EN),
            };
            PayComponentName {
                code: code.to_owned(),
                name_ar: name_ar.to_owned(),
                name_en: name_en.to_owned(),
            }
        })
        .collect()
}

/// [`label_of`] with the company's component names given (also the payroll report, T-0168).
pub(crate) fn label_with(
    code: &str,
    component_names: &[(String, String, String)],
    language: PayslipLanguage,
) -> String {
    if let Some(built_in) = pick_label(SYSTEM_LABELS, code, language) {
        return built_in;
    }
    component_names
        .iter()
        .find(|(c, _, _)| c == code)
        .map(|(_, ar, en)| match language {
            PayslipLanguage::Ar => ar.clone(),
            PayslipLanguage::En => en.clone(),
        })
        .unwrap_or_else(|| line_label(code, language))
}

/// `YYYY-MM` as the month's name and year (`نوفمبر 2026` / `November 2026`); as given when it is
/// not a month.
pub fn month_name(month: &str, language: PayslipLanguage) -> String {
    const NAMES: [(&str, &str); 12] = [
        ("يناير", "January"),
        ("فبراير", "February"),
        ("مارس", "March"),
        ("أبريل", "April"),
        ("مايو", "May"),
        ("يونيو", "June"),
        ("يوليو", "July"),
        ("أغسطس", "August"),
        ("سبتمبر", "September"),
        ("أكتوبر", "October"),
        ("نوفمبر", "November"),
        ("ديسمبر", "December"),
    ];
    let parsed = month.split_once('-').and_then(|(year, number)| {
        let index = number.parse::<usize>().ok()?.checked_sub(1)?;
        Some((year, NAMES.get(index)?))
    });
    match parsed {
        Some((year, (ar, en))) => match language {
            PayslipLanguage::Ar => format!("{ar} {year}"),
            PayslipLanguage::En => format!("{en} {year}"),
        },
        None => month.to_owned(),
    }
}

/// One rendered payslip, or several in one file.
#[derive(Debug, Clone)]
pub struct PayslipPdf {
    pub file_name: String,
    pub bytes: Vec<u8>,
}

/// The printed name of a line code: a system line, then a one-off entry type (T-0167); any other
/// code (an older free code) is printed readable, `_` as a space.
pub fn line_label(code: &str, language: PayslipLanguage) -> String {
    pick_label(SYSTEM_LABELS, code, language)
        .or_else(|| pick_label(ENTRY_LABELS, code, language))
        .or_else(|| {
            let ready = crate::entry_names::ready_type(code)?;
            let name = match language {
                PayslipLanguage::Ar => ready.name_ar,
                PayslipLanguage::En => ready.name_en,
            };
            Some(name.to_owned())
        })
        .unwrap_or_else(|| code.replace('_', " "))
}

fn pick_label(
    labels: &[(&str, &str, &str)],
    code: &str,
    language: PayslipLanguage,
) -> Option<String> {
    labels
        .iter()
        .find(|(c, _, _)| *c == code)
        .map(|(_, ar, en)| match language {
            PayslipLanguage::Ar => (*ar).to_owned(),
            PayslipLanguage::En => (*en).to_owned(),
        })
}

/// The one-off entry types the web offers (the same list as web `payrollModel.ENTRY_TYPES` and
/// the `payroll:line.*` strings). A company component with the same code keeps its own name.
pub(crate) const ENTRY_LABELS: &[(&str, &str, &str)] = &[
    ("BONUS", "مكافأة", "Bonus"),
    ("COMMISSION", "عمولة", "Commission"),
    ("ALLOWANCE_DIFFERENCE", "فرق بدل", "Allowance difference"),
    (
        "PRIOR_UNDERPAYMENT",
        "فرق راتب لم يُصرف في شهر سابق",
        "Underpaid in an earlier month",
    ),
    ("OTHER_ADDITION", "إضافات أخرى", "Other additions"),
    ("DAMAGE_OR_LOSS", "أضرار في أصول", "Asset Damage"),
    ("TRAFFIC_FINE", "مخالفة مرورية", "Traffic fine"),
    ("PHONE_BILL", "فاتورة هاتف", "Phone bill"),
    (
        "PRIOR_OVERPAYMENT",
        "استرداد مبلغ صُرف بالزيادة سابقًا",
        "Overpaid in an earlier month",
    ),
    ("OTHER_DEDUCTION", "أخرى", "Other"),
];

/// Lines the system writes (calculation, loans, discipline); they win over a company's names.
pub(crate) const SYSTEM_LABELS: &[(&str, &str, &str)] = &[
    ("BASIC", "الراتب الأساسي", "Basic Salary"),
    ("HOUSING", "بدل سكن", "Housing"),
    ("OTHER", "بدلات أخرى", "Other allowances"),
    // The days of annual leave, when the company shows them on lines of their own (T-0280 S7).
    (
        PAID_LEAVE_BASIC,
        "تسوية راتب الإجازة",
        "Leave salary adjustment",
    ),
    (
        PAID_LEAVE_ALLOWANCE,
        "بدلات تداخل الإجازات",
        "Overlapping leave allowances",
    ),
    // What a joiner is not paid of the full month, when the company shows it on lines of its own (T-0278 S7).
    (
        JOINER_DIFFERENCE_BASIC,
        "فرق تناسب الموظف الجديد",
        "New joiner proration",
    ),
    (
        JOINER_DIFFERENCE_ALLOWANCE,
        "فرق تناسب الموظف الجديد: البدلات",
        "New joiner proration: allowances",
    ),
    // What the days before a salary change inside the month move, when the run pays a change from its day (T-0280 S7).
    (
        SALARY_CHANGE_BASIC,
        "تسوية زيادة الرواتب بأثر رجعي",
        "Retroactive salary increase adjustment",
    ),
    (
        SALARY_CHANGE_ALLOWANCE,
        "تسوية زيادة الرواتب بأثر رجعي: البدلات",
        "Retroactive salary increase adjustment: allowances",
    ),
    ("OVERTIME", "وقت إضافي", "Overtime"),
    // Days HR adds or takes off by hand (T-0198d).
    ("WORK_DAYS_ADDED", "إضافة أيام عمل", "Work days added"),
    ("WORK_DAYS_DEDUCTED", "خصم أيام عمل", "Work days deducted"),
    // The difference of a corrected earlier payslip (T-0203); the line itself also names the month.
    (
        "CORRECTION_ADDED",
        "فرق تصحيح قسيمة سابقة",
        "Correction of an earlier payslip",
    ),
    (
        "CORRECTION_DEDUCTED",
        "استرداد فرق تصحيح قسيمة سابقة",
        "Taken back: correction of an earlier payslip",
    ),
    // The month he joined in, whose run was locked without him (T-0280 S7); the line itself also names the month.
    (
        crate::late_joiners::LINE_CODE,
        "دفعة الموظف الجديد بأثر رجعي",
        "New joiner back pay",
    ),
    // What a court hold keeps back of the month (T-0244).
    ("SALARY_HELD", "حجز بأمر قضائي", "Held by court order"),
    ("ABSENCE", "غياب", "Absence"),
    ("UNPAID_LEAVE", "إجازة غير مدفوعة", "Unpaid Leave"),
    (
        "SICK_LEAVE_REDUCED",
        "خصومات الإجازات المرضية",
        "Sick leave deductions",
    ),
    ("LATE", "تأخير", "Late Arrival"),
    // Minutes the attendance sheet deducts, when the company chose it (T-0149).
    ("EARLY_LEAVE", "خروج مبكر", "Early Departure"),
    ("SHORT_HOURS", "خصم نقص الساعات", "Short hours"),
    // A day with a missing punch, settled as not worked (T-0280).
    ("MISSING_PUNCH", "نسيان بصمة", "Missing Punch"),
    (
        "GOSI_EMPLOYEE",
        "التأمينات الاجتماعية (حصة الموظف)",
        "GOSI (employee share)",
    ),
    (
        "GOSI_EMPLOYER",
        "التأمينات الاجتماعية (حصة المنشأة)",
        "GOSI (employer share)",
    ),
    // A loan paid out with the run (T-0279 S5); the line itself also names the type.
    ("LOAN_PAYOUT", "صرف سلفة", "Loan paid out"),
    ("LOAN_INSTALLMENT", "قسط سلفة", "Loan installment"),
    ("SALARY_ADVANCE", "سلفة على الراتب", "Salary advance"),
    // The loans crate's line code of a salary advance (T-0154: the label was missing).
    (
        "ADVANCE_RECOVERY",
        "استرداد سلفة على الراتب",
        "Salary advance recovery",
    ),
    (
        "DISCIPLINARY_DEDUCTION",
        "جزاء تأديبي",
        "Disciplinary deduction",
    ),
    (
        "SUSPENSION_UNPAID",
        "إيقاف عن العمل بدون أجر",
        "Unpaid suspension",
    ),
    ("DISCIPLINARY_REFUND", "استرداد مبلغ جزاء", "Penalty refund"),
    (
        "CUSTODY_DAMAGE",
        "خصم تلف أو فقد عهدة",
        "Charge for a damaged or lost custody item",
    ),
    ("TRANSPORT", "بدل مواصلات", "Transportation"),
];

/// Hundredths of a day as days: 50 = `0.5`, 150 = `1.5`, 125 = `1.25`, 200 = `2`.
pub(crate) fn days_text(days_x100: i64) -> String {
    let (whole, part) = (days_x100 / 100, days_x100 % 100);
    match part {
        0 => whole.to_string(),
        part if part % 10 == 0 => format!("{whole}.{}", part / 10),
        part => format!("{whole}.{part:02}"),
    }
}

fn detail(line: &PayLine, language: PayslipLanguage) -> String {
    let ar = language == PayslipLanguage::Ar;
    let rate = line
        .rate_bp
        .map(|bp| format!("{}.{:02}%", bp / 100, bp % 100));
    if let (Some(quantity), Some(unit)) = (line.quantity, line.unit) {
        // A line with half a day says so: 0.5, 1.5 (T-0253 S2).
        let days = line
            .quantity_x100
            .map_or_else(|| quantity.to_string(), days_text);
        let counted = match (unit, ar) {
            (LineUnit::Days, true) => format!("{days} يوم"),
            (LineUnit::Days, false) => format!("{days} days"),
            (LineUnit::Minutes, true) => format!("{quantity} دقيقة"),
            (LineUnit::Minutes, false) => format!("{quantity} min"),
        };
        // Counted at a rate (sick days, T-0169): the two tiers of one month stay apart.
        return match rate {
            Some(rate) => format!("{counted} × {rate}"),
            None => counted,
        };
    }
    rate.unwrap_or_default()
}

/// How an OVERTIME line was calculated, in the steps and words of the screen (T-0218). Every figure is
/// the one stored with the payslip; nothing is calculated here but hours out of minutes.
fn explained(basis: &OvertimeBasis, line: &PayLine, ar: bool, words: u8) -> Value {
    let pick = |a: &'static str, e: &'static str| if ar { a } else { e };
    let sar = |halalas: i64| ltr(&documents::format_money(halalas));
    let in_arabic = if words < 3 {
        "كيف حُسب العمل الإضافي"
    } else {
        "كيف حُسب الوقت الإضافي"
    };
    let title = pick(in_arabic, "How the overtime was calculated");
    let rounded = pick(
        "المبالغ هنا مقرّبة للعرض، وقد تختلف عن مبلغ البند بهللات قليلة.",
        "The amounts here are rounded for reading and can differ from the item's amount by a few halalas.",
    );
    if let Some(rule) = line.formula.as_ref().filter(|_| basis.whole_formula) {
        // The company's own formula: its words and its values, not the steps of the built-in hour (T-0280).
        let mut steps = vec![if ar {
            rule.sentence.ar.clone()
        } else {
            rule.sentence.en.clone()
        }];
        steps.extend(rule.values.iter().map(|used| {
            let name = if ar { &used.name_ar } else { &used.name_en };
            format!("{name}: {}", ltr(&used.value))
        }));
        let result = if rule.raised_to.is_some() {
            pick("رُفع إلى الحد الأدنى النظامي", "Raised to the legal minimum")
        } else {
            pick("المبلغ", "Amount")
        };
        steps.push(format!("{result} =\u{a0}{}", sar(line.amount)));
        return json!({ "title": title, "steps": steps, "notes": [rounded] });
    }
    let days = days_word(basis.month_days, ar);
    let day = hours_word(basis.day_minutes, ar);
    let (wage, basic) = (sar(basis.hourly_wage), sar(basis.hourly_basic));
    let hour = sar(basis.hour_amount);
    let premium = ltr(&format!("{}%", two_places(i64::from(basis.premium_bp))));
    let mut steps = vec![
        format!(
            "{}: {} ÷ {days} ÷ {day} = {wage}",
            if line.formula.is_some() {
                pick("أجر الساعة من أساس الحساب", "Hour of the chosen base")
            } else {
                pick("أجر الساعة من كامل الراتب", "Hour of the full wage")
            },
            sar(basis.monthly_wage)
        ),
        format!(
            "{}: {} ÷ {days} ÷ {day} = {basic}",
            pick("أجر الساعة من الراتب الأساسي", "Hour of the basic salary"),
            sar(basis.monthly_basic)
        ),
        format!(
            "{}: {wage} + {premium} {} {basic} = {hour}",
            pick("أجر الساعة الإضافية", "One overtime hour"),
            pick("من", "of")
        ),
    ];
    let by_rule = line.formula.as_ref().and_then(|rule| rule.raised_to);
    let raised = by_rule.or(basis.raised_to);
    if let Some(amount) = raised {
        steps.push(format!(
            "{} = {}",
            pick("رُفع إلى الحد الأدنى النظامي", "Raised to the legal minimum"),
            sar(amount)
        ));
    } else if let Some(minutes) = line.quantity {
        steps.push(format!(
            "{} {} × {hour} = {}",
            pick("الساعات", "Hours"),
            ltr(&format!("{}:{:02}", minutes / 60, minutes % 60)),
            sar(line.amount)
        ));
    }
    // The result stays beside its "=" when the line breaks.
    let steps: Vec<String> = steps.iter().map(|s| s.replace("= ", "=\u{a0}")).collect();
    let rule = match basis.day_rule {
        _ if basis.policy_hours.is_some() => pick(
            "ساعات اليوم في سياسة أجر الساعة للموظف، على ألا تزيد على 8",
            "the hours of the employee's hour policy, at most 8",
        ),
        OvertimeDayRule::EightOrContract => pick(
            "8 ساعات، أو ساعات يوم العقد إن كانت أقل",
            "8 hours, or the contract's day when it is shorter",
        ),
        OvertimeDayRule::Contract => pick("ساعات يوم العقد كما هي", "the contract's day as it is"),
    };
    json!({
        "title": title,
        "steps": steps,
        "notes": [
            format!(
                "{}: {rule}.",
                pick(
                    "ساعات اليوم بحسب إعداد الشركة وقت الحساب",
                    "Hours of a day by the company setting at the time"
                )
            ),
            rounded,
        ],
    })
}

/// A figure in a left-to-right isolate: it keeps its own order inside an Arabic sentence.
fn ltr(text: &str) -> String {
    format!("\u{2066}{text}\u{2069}")
}

/// Hundredths as a short decimal: 800 is 8, 960 is 9.6, 725 is 7.25.
fn two_places(hundredths: i64) -> String {
    let text = format!("{}.{:02}", hundredths / 100, hundredths % 100);
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// `30 يومًا`, `30 days`.
fn days_word(days: i64, ar: bool) -> String {
    match (ar, days) {
        (false, 1) => "1 day".to_owned(),
        (false, _) => format!("{days} days"),
        (true, 1) => "يوم واحد".to_owned(),
        (true, 2) => "يومان".to_owned(),
        (true, _) => match days % 100 {
            3..=10 => format!("{days} أيام"),
            11..=99 => format!("{days} يومًا"),
            _ => format!("{days} يوم"),
        },
    }
}

/// Minutes of a day as hours in words: 480 is `8 ساعات`, 576 is `9.6 ساعة`.
fn hours_word(minutes: i64, ar: bool) -> String {
    let hundredths = (minutes * 100 + 30) / 60;
    let figure = ltr(&two_places(hundredths));
    match (ar, hundredths) {
        (false, 100) => format!("{figure} hour"),
        (false, _) => format!("{figure} hours"),
        (true, 100) => "ساعة واحدة".to_owned(),
        (true, 200) => "ساعتان".to_owned(),
        (true, h) if h % 100 == 0 && (300..=1_000).contains(&h) => format!("{figure} ساعات"),
        (true, _) => format!("{figure} ساعة"),
    }
}

/// The printed reference of a payslip: `PS-` + the first 8 hex digits of its id.
pub fn reference(id: Uuid) -> String {
    let simple = id.simple().to_string().to_uppercase();
    format!("PS-{}", &simple[..8])
}

/// How days and hours were priced in a month whose pay changed inside it (T-0280 S7), when there are any; (Arabic, English).
fn change_note<'a>(
    lines: &[PayLine],
    word: impl Fn(&'a str, &'a str) -> &'a str,
) -> Option<(&'a str, &'a str)> {
    let changed = lines.iter().any(|line| is_salary_change(&line.code));
    let counted = lines.iter().any(|line| {
        line.code == "OVERTIME"
            || line.code == "WORK_DAYS_ADDED"
            || (line.kind == LineKind::Deduction && line.unit.is_some())
    });
    (changed && counted).then(|| {
        (
            word(
                "تغيّر الراتب خلال الشهر: الأيام والدقائق المخصومة تؤخذ من أيام الراتب الأقل أولًا، وساعات العمل الإضافي بسعر الأيام التي تعطي أعلى أجر للساعة، وأيام العمل المضافة بالراتب الأعلى.",
                "تغيّر الراتب خلال الشهر: الأيام والدقائق المحسومة تؤخذ من أيام الراتب الأقل أولًا، وساعات العمل الإضافي بسعر الأيام التي تعطي أعلى أجر للساعة، وأيام العمل المضافة بالراتب الأعلى.",
            ),
            "The salary changed inside the month: days and minutes taken off are taken from the days of the lower pay first, overtime is paid at the days that give the most for an hour, and work days added are paid at the higher pay.",
        )
    })
}

/// What every page of a payslip says while its run is not locked; empty afterwards. A trial run (T-0244 S9) says
/// TRIAL: it is never locked.
fn draft_note(run: &PayrollRun, language: PayslipLanguage) -> &'static str {
    match (run.status, language) {
        (_, PayslipLanguage::Ar) if run.is_trial => "مسير تجريبي — لا يُرسل للموافقة ولا يُقفل ولا يُصرف",
        (_, PayslipLanguage::En) if run.is_trial => {
            "TRIAL RUN — never sent for approval, locked or paid"
        }
        (RunStatus::Locked, _) => "",
        (_, PayslipLanguage::Ar) => "مسودة — مسير الرواتب لم يُقفل بعد، والمبالغ قابلة للتغيير",
        (_, PayslipLanguage::En) => "DRAFT — the payroll run is not locked yet; amounts may change",
    }
}

/// The inputs of one file with `slips` ([`layout_inputs`] of each payslip of `run`).
pub fn file_inputs(slips: Vec<Value>, run: &PayrollRun, language: PayslipLanguage) -> Value {
    let (lang, one, several) = match language {
        PayslipLanguage::Ar => ("ar", "قسيمة راتب", "قسائم الرواتب"),
        PayslipLanguage::En => ("en", "Payslip", "Payslips"),
    };
    json!({
        "lang": lang,
        "title": if slips.len() == 1 { one } else { several },
        "draft": draft_note(run, language),
        "slips": slips,
    })
}

/// The layout inputs of a payslip. `generated_on` is today (Saudi time).
pub fn layout_inputs(
    payslip: &Payslip,
    run: &PayrollRun,
    header: &PayslipHeader,
    language: PayslipLanguage,
    generated_on: NaiveDate,
) -> Value {
    let ar = language == PayslipLanguage::Ar;
    let pick = |a: &str, e: &str| if ar { a.to_owned() } else { e.to_owned() };
    let word = |new: &'static str, old: &'static str| if header.old_words() { old } else { new };
    let money = documents::format_money;
    let rows = |kind: LineKind| -> Vec<Value> {
        payslip
            .lines
            .iter()
            .filter(|l| l.kind == kind)
            .map(|l| {
                let mut row = vec![
                    json!(line_name(l, header, language)),
                    json!(detail(l, language)),
                    json!(money(l.amount)),
                ];
                // A payslip from before T-0218 has no figures and prints as it did.
                row.extend(
                    l.overtime
                        .as_ref()
                        .map(|basis| explained(basis, l, ar, header.words)),
                );
                Value::Array(row)
            })
            .collect()
    };
    let mut sections = vec![
        json!({
            "title": pick("الاستحقاقات", "Earnings"),
            "rows": rows(LineKind::Earning),
            "total_label": pick("إجمالي الاستحقاقات", "Gross pay"),
            "total": money(payslip.gross_amount.halalas()),
        }),
        json!({
            "title": pick(word("الخصومات", "الحسميات"), "Deductions"),
            "rows": rows(LineKind::Deduction),
            "total_label": pick(word("إجمالي الخصومات", "إجمالي الحسميات"), "Total deductions"),
            "total": money(payslip.deduction_amount.halalas()),
        }),
    ];
    let employer = rows(LineKind::Employer);
    if !employer.is_empty() {
        sections.push(json!({
            "title": pick(
                word("مساهمات المنشأة (لا تُخصم من الراتب)", "مساهمات المنشأة (لا تُحسم من الراتب)"),
                "Employer contributions (not deducted)",
            ),
            "rows": employer,
            "total_label": pick("الإجمالي", "Total"),
            "total": money(payslip.employer_contribution.halalas()),
        }));
    }
    let mut notes: Vec<String> = payslip
        .facts
        .carried_forward
        .iter()
        .map(|c| {
            let reason = match (c.reason, ar) {
                (CarryReason::Art70MonthlyPenaltyCap, true) => "حد الجزاءات الشهري (المادة 70)",
                (CarryReason::Art70MonthlyPenaltyCap, false) => {
                    "monthly penalty cap (Labour Law Art. 70)"
                }
                (CarryReason::Art91MonthlyDamageCap, true) => word(
                    "حد خصم التلفيات الشهري (المادة 91)",
                    "حد حسم التلفيات الشهري (المادة 91)",
                ),
                (CarryReason::Art91MonthlyDamageCap, false) => {
                    "monthly damage cap (Labour Law Art. 91)"
                }
                (CarryReason::Art93HalfWageCap, true) => "حد نصف الأجر (المادة 93)",
                (CarryReason::Art93HalfWageCap, false) => "half-wage cap (Labour Law Art. 93)",
                (CarryReason::ObjectionWindow, true) if c.until.is_none() => {
                    "لم يُبلَّغ الموظف بالمبلغ بعد"
                }
                (CarryReason::ObjectionWindow, false) if c.until.is_none() => {
                    "the employee was not told of it yet"
                }
                (CarryReason::ObjectionWindow, true) => "يمكن الاعتراض عليه حتى",
                (CarryReason::ObjectionWindow, false) => "objection possible until",
                (CarryReason::ObjectionPending, true) => "اعتراض قيد النظر",
                (CarryReason::ObjectionPending, false) => "objection pending",
                (CarryReason::NoContract, true) => "لا يوجد عقد سارٍ في هذا الشهر",
                (CarryReason::NoContract, false) => "no contract in force this month",
                (CarryReason::ConsentMissing, true) => "بانتظار موافقة خطية",
                (CarryReason::ConsentMissing, false) => "waiting for written consent",
            };
            let until = c.until.map_or_else(String::new, |day| {
                format!(" {}", documents::format_date(day.as_naive()))
            });
            let label = label_of(&c.code, header, language);
            if ar {
                format!(
                    "مُرحّل إلى الشهر التالي: {label} {} ريال — {reason}{until}",
                    money(c.amount)
                )
            } else {
                format!(
                    "Carried to next month: {label} SAR {} — {reason}{until}",
                    money(c.amount)
                )
            }
        })
        .collect();
    notes.extend(
        change_note(&payslip.lines, word).map(|(in_ar, in_en)| pick(in_ar, in_en).to_owned()),
    );
    let title = if ar {
        header.job_title_ar.clone()
    } else {
        header.job_title_en.clone()
    };
    let period = format!(
        "{} – {}",
        documents::format_date(run.period_start.as_naive()),
        documents::format_date(run.period_end.as_naive())
    );
    let facts = vec![
        json!([
            pick("الموظف", "Employee"),
            pick(&header.employee_name_ar, &header.employee_name_en)
        ]),
        json!([pick("الرقم الوظيفي", "Employee code"), header.employee_code]),
        json!([
            pick("المسمى الوظيفي", "Job title"),
            title.unwrap_or_else(|| "—".to_owned())
        ]),
        json!([pick("الشهر", "Month"), month_name(&run.month, language)]),
        json!([pick("الفترة", "Period"), period]),
        json!([
            pick("أيام الخدمة في الشهر", "Days employed in the month"),
            if ar {
                format!(
                    "{} من {} يوم",
                    payslip.employed_days, payslip.days_in_period
                )
            } else {
                format!(
                    "{} of {} days",
                    payslip.employed_days, payslip.days_in_period
                )
            }
        ]),
        json!([
            pick("الأيام المدفوعة", "Days paid"),
            days_paid(&payslip.work_days, ar)
        ]),
    ];
    let mut inputs = json!({
        "title": pick("قسيمة راتب", "Payslip"),
        "company": pick(&header.company_ar, &header.company_en),
        "draft": draft_note(run, language),
        "facts": facts,
        "sections": sections,
        "net_label": pick("صافي الراتب", "Net pay"),
        "net": money(payslip.net_amount.halalas()),
        "currency": pick("ريال", "SAR"),
        "notes": notes,
        "footer": if ar {
            format!("أُصدرت في {} · المرجع {}", documents::format_date(generated_on), reference(payslip.id))
        } else {
            format!("Generated {} · Ref. {}", documents::format_date(generated_on), reference(payslip.id))
        },
    });
    // A payslip without any prints as before.
    if !payslip.facts.outside_run.is_empty() {
        inputs["outside"] = outside_inputs(&payslip.facts.outside_run, language);
    }
    inputs
}

/// After an amount below zero that is settled by hand. It says what is on record, never that he got it.
pub(crate) const fn too_much_by_hand(ar: bool) -> &'static str {
    if ar {
        " (سُجّل له يدويًا أكثر من المستحق)"
    } else {
        " (more on record by hand than is due)"
    }
}

/// His additions and overtime to be paid by hand outside the run (T-0280, s3f-3): apart from the net and from what is paid out with the run.
/// The words say that they are on record, never that he got them: nobody records that.
fn outside_inputs(outside: &[OutsideRunAmount], language: PayslipLanguage) -> Value {
    let ar = language == PayslipLanguage::Ar;
    let pick = |ar_text: &str, en_text: &str| {
        let text = if ar { ar_text } else { en_text };
        text.to_owned()
    };
    let money = documents::format_money;
    // Nothing takes the excess back, so it is not taken off what is to be paid (s3m4-1).
    let sum = OutsideSum::of(outside);
    let rows: Vec<[String; 2]> = outside
        .iter()
        .map(|one| {
            let mut name = pick(&one.name_ar, &one.name_en);
            if let Some(minutes) = one.minutes {
                let hours = ltr(&format!("{}:{:02}", minutes / 60, minutes % 60));
                name.push_str(&format!(" ({hours})"));
            }
            if one.amount < 0 {
                name.push_str(too_much_by_hand(ar));
            }
            [name, money(one.amount)]
        })
        .collect();
    json!({
        "title": pick("إضافات مسجلة تُصرف يدويًا خارج المسير", "Additions on record, to be paid by hand outside the payroll run"),
        "rows": rows,
        "total_label": if sum.excess > 0 {
            pick("مجموعها دون المبالغ السالبة", "Their total, without the amounts below zero")
        } else {
            pick("مجموعها", "Their total")
        },
        "total": money(sum.due),
        "note": pick(
            "ليست ضمن صافي الراتب ولا ضمن أي مجموع في هذه القسيمة، والقسيمة ليست إثباتًا لتسليمها.",
            "Not part of the net pay or of any total on this payslip. The payslip is no proof that they were handed over.",
        ),
    })
}

/// What is handed over beside the net pay (T-0150): the unpaid salaries of earlier months, and the sum. A net below zero
/// is never taken from them.
fn earlier_inputs(earlier: &[PayslipEarlierSalary], net: i64, language: PayslipLanguage) -> Value {
    let money = documents::format_money;
    let rows: Vec<[String; 2]> = earlier
        .iter()
        .map(|one| {
            let month = month_name(&one.month, language);
            let label = match language {
                PayslipLanguage::Ar => format!("راتب {month}، لم يُصرف في وقته"),
                PayslipLanguage::En => format!("Salary of {month}, not paid on time"),
            };
            [label, money(one.amount.halalas())]
        })
        .collect();
    let total = net.max(0) + earlier.iter().map(|one| one.amount.halalas()).sum::<i64>();
    json!({
        "rows": rows,
        "total_label": match language {
            PayslipLanguage::Ar => "المبلغ الذي يُصرف",
            PayslipLanguage::En => "Amount paid out",
        },
        "total": money(total),
    })
}

/// The same words as on the screen (T-0226): days added by hand are said in words after the days of the
/// month. "32 of 31" reads like a mistake, and "31 + 1" reads as "1 + 31" from the right.
fn days_paid(days: &WorkDays, ar: bool) -> String {
    let (paid, month, added) = (
        days.days_paid - days.days_added,
        days.month_counted_as.unwrap_or(days.days_in_month),
        days.days_added,
    );
    match (ar, added > 0) {
        (true, false) => format!("{paid} من {month}"),
        (true, true) => format!("{paid} من {month}، وأيام مضافة: {added}"),
        (false, false) => format!("{paid} of {month}"),
        (false, true) => format!("{paid} of {month}, plus days added: {added}"),
    }
}

/// Payslips one file holds. A dense payslip takes about 8 KB without accessibility tags and the file
/// limit is `documents::MAX_PDF_BYTES` (see the test `the_longest_file_fits`).
pub const MAX_PAYSLIPS: usize = 200;
/// Up to here the file keeps its accessibility tags: they are most of its size.
const TAGGED_PAYSLIPS: usize = 40;

/// The names of the employee's own pay components, the latest version of each code.
pub(crate) async fn component_names(
    tx: &mut TenantTx,
    employee_id: Uuid,
) -> Result<Vec<(String, String, String)>, AppError> {
    sqlx::query_as(
        "SELECT DISTINCT ON (code) code, name_ar, name_en FROM payroll_pay_components \
         WHERE tenant_id = $1 AND employee_id = $2 ORDER BY code, effective_from DESC",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(crate::query_failed("read pay component names"))
}

/// Renders `payslip` of `run` in the caller's transaction (reads people + tenancy; no permission
/// check: the caller checked its own). The Typst compile runs on a blocking thread.
pub async fn render(
    tx: &mut TenantTx,
    payslip: &Payslip,
    run: &PayrollRun,
    language: PayslipLanguage,
    today: NaiveDate,
) -> Result<PayslipPdf, AppError> {
    let prepared = prepare(tx, payslip, run, language, today).await?;
    prepared.render().await
}

/// Everything the PDF shows, read from the database: render it with [`Prepared::render`] after
/// the transaction is closed (T-0156: the connection is not held during the Typst compile).
pub struct Prepared {
    inputs: serde_json::Value,
    count: usize,
    file_name: String,
}

impl Prepared {
    /// The Typst compile on a blocking thread; no database access.
    pub async fn render(self) -> Result<PayslipPdf, AppError> {
        self.render_holding(None).await
    }

    /// [`Self::render`] that gives `place` back when the compile ends. A request that is dropped does not
    /// stop the compile, so the place goes with the work and not with the request.
    pub(crate) async fn render_holding(self, place: Option<Place>) -> Result<PayslipPdf, AppError> {
        let Prepared {
            mut inputs,
            count,
            file_name,
        } = self;
        let work = move || {
            let _place = place;
            let tagged = count <= TAGGED_PAYSLIPS;
            match render_file(&inputs, tagged) {
                // A long file that fitted before the overtime was explained still comes out.
                Err(RenderError::TooLarge) if shorten_explanations(&mut inputs) => {
                    render_file(&inputs, tagged)
                }
                result => result,
            }
        };
        let bytes = tokio::task::spawn_blocking(work)
            .await
            .map_err(|_| AppError::internal())?
            .map_err(|error| match error {
                RenderError::TooLarge if count > 1 => too_many(),
                // The kind only: never the inputs (personal data).
                error => {
                    tracing::error!(error = %error, "payslip render failed");
                    AppError::internal()
                }
            })?;
        Ok(PayslipPdf { file_name, bytes })
    }
}

/// Puts one sentence in place of every overtime explanation, for a file that would be too large.
/// `false` = there was none.
fn shorten_explanations(inputs: &mut Value) -> bool {
    let sentence = if inputs["lang"] == "ar" {
        "تجد طريقة حساب العمل الإضافي في القسيمة إذا نُزّلت وحدها."
    } else {
        "How the overtime was calculated is shown on the payslip when it is downloaded on its own."
    };
    let mut shortened = false;
    let slips = inputs["slips"].as_array_mut().into_iter().flatten();
    for section in slips
        .filter_map(|slip| slip["sections"].as_array_mut())
        .flatten()
    {
        for row in section["rows"].as_array_mut().into_iter().flatten() {
            if let Some(explanation) = row.get_mut(3) {
                *explanation = json!({ "title": "", "steps": [], "notes": [sentence] });
                shortened = true;
            }
        }
    }
    shortened
}

fn render_file(inputs: &Value, tagged: bool) -> Result<Vec<u8>, RenderError> {
    if tagged {
        documents::render_pdf(LAYOUT, inputs)
    } else {
        documents::render_pdf_untagged(LAYOUT, inputs)
    }
}

/// Files with several payslips this server makes at the same time (q440-1). One per company.
const MAX_FILES_AT_ONCE: usize = 2;

/// The companies whose file is being made.
static RUNNING: Places = Places(Mutex::new(Vec::new()));

struct Places(Mutex<Vec<Uuid>>);

/// The right to make one file with several payslips; given back when dropped.
#[derive(Debug)]
pub struct Place {
    places: &'static Places,
    tenant: Uuid,
}

impl Places {
    fn companies(&self) -> MutexGuard<'_, Vec<Uuid>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn take(&'static self, tenant: Uuid) -> Option<Place> {
        let mut companies = self.companies();
        if companies.len() >= MAX_FILES_AT_ONCE || companies.contains(&tenant) {
            return None;
        }
        companies.push(tenant);
        Some(Place {
            places: self,
            tenant,
        })
    }
}

impl std::fmt::Debug for Places {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Places")
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.places.companies().retain(|t| *t != self.tenant);
    }
}

/// A place for a file of the company `tenant`. 429 `employee_ids` BUSY while the company's last file is
/// still being made or the server makes [`MAX_FILES_AT_ONCE`].
pub fn place(tenant: &Uuid) -> Result<Place, AppError> {
    RUNNING.take(*tenant).ok_or_else(busy)
}

/// 429: try again in a moment.
pub(crate) fn busy() -> AppError {
    AppError {
        code: ErrorCode::RateLimited,
        message: "Another payroll file is being made. Try again in a moment.".to_owned(),
        details: vec![crate::field_error("employee_ids", "BUSY")],
    }
}

/// 400: more payslips than one file holds.
pub(crate) fn too_many() -> AppError {
    crate::invalid("employee_ids", "TOO_MANY")
}

/// The database part of [`render`]: the layout inputs of `payslip` of `run`.
pub async fn prepare(
    tx: &mut TenantTx,
    payslip: &Payslip,
    run: &PayrollRun,
    language: PayslipLanguage,
    today: NaiveDate,
) -> Result<Prepared, AppError> {
    prepare_file(tx, std::slice::from_ref(payslip), run, language, today).await
}

/// [`prepare`] for one file with `payslips`, in the order given.
pub async fn prepare_file(
    tx: &mut TenantTx,
    payslips: &[Payslip],
    run: &PayrollRun,
    language: PayslipLanguage,
    today: NaiveDate,
) -> Result<Prepared, AppError> {
    let (company_ar, company_en) = company_of(tx, run).await?;
    let people: Vec<Uuid> = payslips.iter().map(|p| p.employee_id).collect();
    let earlier = crate::carry::paid_with(tx, &[run.id], &people).await?;
    let mut slips = Vec::with_capacity(payslips.len());
    for payslip in payslips {
        let company = (company_ar.clone(), company_en.clone());
        let header = header_of(tx, payslip, run, company).await?;
        let mut slip = layout_inputs(payslip, run, &header, language, today);
        if let Some(earlier) = earlier.get(&(run.id, payslip.employee_id)) {
            slip["earlier"] = earlier_inputs(earlier, payslip.net_amount.halalas(), language);
        }
        slips.push(slip);
    }
    let file_name = match payslips {
        [one] => format!("payslip-{}-{}.pdf", run.month, reference(one.id)),
        several => format!("payslips-{}-{}.pdf", run.month, several.len()),
    };
    Ok(Prepared {
        inputs: file_inputs(slips, run, language),
        count: payslips.len(),
        file_name,
    })
}

/// (Arabic, English) name of the legal entity of `run`.
async fn company_of(tx: &mut TenantTx, run: &PayrollRun) -> Result<(String, String), AppError> {
    tenancy::legal_entities::names(tx)
        .await?
        .into_iter()
        .find(|(id, _, _)| *id == run.legal_entity_id)
        .map(|(_, ar, en)| (ar, en))
        .ok_or_else(AppError::internal)
}

/// Who and where, as the payslip prints it (also the paper of a correction, T-0203).
pub(crate) async fn full_header(
    tx: &mut TenantTx,
    payslip: &Payslip,
    run: &PayrollRun,
) -> Result<PayslipHeader, AppError> {
    let company = company_of(tx, run).await?;
    header_of(tx, payslip, run, company).await
}

async fn header_of(
    tx: &mut TenantTx,
    payslip: &Payslip,
    run: &PayrollRun,
    (company_ar, company_en): (String, String),
) -> Result<PayslipHeader, AppError> {
    let facts = people::letters::letter_facts(tx, payslip.employee_id, run.period_end.as_naive())
        .await?
        .ok_or_else(AppError::internal)?;
    Ok(PayslipHeader {
        company_ar,
        company_en,
        employee_name_ar: facts.full_name_ar,
        employee_name_en: facts.full_name_en,
        // The code on the payslip is the one frozen when the run was calculated.
        employee_code: payslip.employee_code.clone(),
        job_title_ar: facts.job_title_ar,
        job_title_en: facts.job_title_en,
        component_names: component_names(tx, payslip.employee_id).await?,
        frozen_names: payslip.facts.component_names.clone(),
        words: payslip.facts.words,
    })
}

#[cfg(test)]
mod tests {
    use kernel::{CivilDate, Money, Timestamp};

    use super::*;
    use crate::payslips::{CarriedLine, PayslipFacts};

    fn line(code: &str, kind: LineKind, amount: i64) -> PayLine {
        PayLine {
            code: code.to_owned(),
            kind,
            amount,
            quantity: None,
            quantity_x100: None,
            unit: None,
            rate_bp: None,
            name_ar: None,
            name_en: None,
            overtime: None,
            correction: None,
            earlier_month: None,
            column_part: None,
            of_code: None,
            formula: None,
        }
    }

    /// T-0280 S7: only a month whose pay changed inside it, and only when a day or an hour was priced, says where it was taken from.
    #[test]
    fn a_change_of_pay_says_from_which_days_it_takes() {
        let word = |new: &'static str, _: &'static str| new;
        let change = line(SALARY_CHANGE_BASIC, LineKind::Earning, -150_000);
        let mut absence = line("ABSENCE", LineKind::Deduction, 20_000);
        (absence.quantity, absence.unit) = (Some(1), Some(LineUnit::Days));
        let basic = line("BASIC", LineKind::Earning, 900_000);
        assert!(change_note(&[basic.clone(), change.clone()], word).is_none());
        assert!(change_note(&[basic.clone(), absence.clone()], word).is_none());
        // Days added by hand alone are enough: they are paid at the higher pay (q1056-12).
        let added = line("WORK_DAYS_ADDED", LineKind::Earning, 60_000);
        let (ar, en) = change_note(&[basic.clone(), change.clone(), added], word).unwrap();
        assert!(ar.contains("أيام العمل المضافة") && en.contains("work days added"));
        let (ar, en) = change_note(&[basic, change, absence], word).unwrap();
        assert!(ar.contains("الراتب الأقل أولًا") && en.contains("lower pay first"));
    }

    /// T-0253 S2: a line with half a day says so in both languages; a whole day reads as before.
    #[test]
    fn half_a_day_is_written_as_a_decimal() {
        assert_eq!(days_text(50), "0.5");
        assert_eq!(days_text(150), "1.5");
        assert_eq!(days_text(125), "1.25");
        assert_eq!(days_text(105), "1.05");
        assert_eq!(days_text(200), "2");
        let mut leave = line("UNPAID_LEAVE", LineKind::Deduction, 65_000);
        (leave.quantity, leave.unit) = (Some(1), Some(LineUnit::Days));
        assert!(detail(&leave, PayslipLanguage::En).contains("1 days"));
        leave.quantity_x100 = Some(150);
        assert!(detail(&leave, PayslipLanguage::En).contains("1.5 days"));
        assert!(detail(&leave, PayslipLanguage::Ar).contains("1.5 يوم"));
    }

    fn run(status: RunStatus) -> PayrollRun {
        PayrollRun {
            id: Uuid::from_u128(1),
            legal_entity_id: Uuid::from_u128(2),
            month: "2026-11".to_owned(),
            period_start: CivilDate::from_ymd(2026, 11, 1).unwrap(),
            period_end: CivilDate::from_ymd(2026, 11, 30).unwrap(),
            attendance_window: crate::windows::AttendanceWindow {
                from: CivilDate::from_ymd(2026, 11, 1).unwrap(),
                to: CivilDate::from_ymd(2026, 11, 30).unwrap(),
            },
            status,
            skipped_at: None,
            skip_reason: None,
            approval_request_id: None,
            employee_count: 1,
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
            locked_at: None,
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
        }
    }

    fn payslip() -> Payslip {
        let mut basic = line("BASIC", LineKind::Earning, 1_000_000);
        basic.quantity = Some(30);
        basic.unit = Some(LineUnit::Days);
        let mut gosi = line("GOSI_EMPLOYEE", LineKind::Deduction, 121_875);
        gosi.rate_bp = Some(975);
        let mut gosi_employer = line("GOSI_EMPLOYER", LineKind::Employer, 147_500);
        gosi_employer.rate_bp = Some(1175);
        Payslip {
            work_days: crate::work_days::work_days(30, 30, true, &[], None, Default::default()),
            id: Uuid::from_u128(0xabcdef12_0000_0000_0000_000000000000),
            run_id: Uuid::from_u128(1),
            employee_id: Uuid::from_u128(3),
            employee_code: "E-0042".to_owned(),
            gosi_regime: None,
            days_in_period: 30,
            employed_days: 30,
            gross_amount: Money::from_halalas(1_300_000),
            deduction_amount: Money::from_halalas(271_875),
            net_amount: Money::from_halalas(1_028_125),
            employer_contribution: Money::from_halalas(147_500),
            lines: vec![
                basic,
                line("HOUSING", LineKind::Earning, 250_000),
                line("BONUS_Q4", LineKind::Earning, 50_000),
                gosi,
                line("LOAN_INSTALLMENT", LineKind::Deduction, 100_000),
                line("DISCIPLINARY_DEDUCTION", LineKind::Deduction, 50_000),
                gosi_employer,
            ],
            facts: PayslipFacts {
                employment: None,
                attendance: None,
                deduction_limit: None,
                absent_days: 0,
                late_minutes: 0,
                unpaid_leave_days: 0,
                days_x100: None,
                early_leave_minutes: 0,
                short_minutes: 0,
                missing_punch_days: 0,
                overtime_minutes: 0,
                attendance_computed_to: None,
                carried_forward: vec![CarriedLine {
                    code: "LOAN_INSTALLMENT".to_owned(),
                    amount: 25_000,
                    reason: CarryReason::Art93HalfWageCap,
                    until: None,
                }],
                sources: Vec::new(),
                component_names: Vec::new(),
                formula_stops: Vec::new(),
                insurable_wage: None,
                insurable_commission: None,
                gosi_basis: None,
                gosi_reduction: None,
                gosi_branches: Vec::new(),
                outside_run: Vec::new(),
                salary_changes: Vec::new(),
                words: 1,
            },
            warnings: vec![],
            component_names: vec![],
            payment: None,
            held_amount: None,
            social_insurance: None,
        }
    }

    /// Two hours at a basic wage of 12 000 and a full wage of 16 850, as the calculation stores them.
    fn overtime() -> PayLine {
        let mut overtime = line("OVERTIME", LineKind::Earning, 19_042);
        overtime.quantity = Some(120);
        overtime.unit = Some(LineUnit::Minutes);
        overtime.overtime = Some(OvertimeBasis {
            day_rule: OvertimeDayRule::EightOrContract,
            month_days: 30,
            day_minutes: 480,
            monthly_wage: 1_685_000,
            monthly_basic: 1_200_000,
            hourly_wage: 7_021,
            hourly_basic: 5_000,
            premium_bp: 5_000,
            hour_amount: 9_521,
            policy_hours: None,
            raised_to: None,
            whole_formula: false,
        });
        overtime
    }

    /// Two hours by the company's own formula: its words and values are printed, and no step of the built-in hour.
    #[test]
    fn a_whole_formula_of_overtime_prints_its_own_words() {
        let mut own = overtime();
        if let Some(basis) = own.overtime.as_mut() {
            basis.whole_formula = true;
        }
        own.formula = Some(crate::item_rules::LineFormula {
            sentence: crate::formula::Sentence {
                ar: "عدد الساعات × 100".to_owned(),
                en: "Number of hours × 100".to_owned(),
            },
            values: vec![crate::item_rules::LineFormulaValue {
                name_ar: "عدد الساعات".to_owned(),
                name_en: "Number of hours".to_owned(),
                value: "2".to_owned(),
            }],
            raised_to: None,
            lowered_to: None,
        });
        let steps = |own: &PayLine, ar: bool| {
            explained(own.overtime.as_ref().unwrap(), own, ar, 3)["steps"]
                .as_array()
                .unwrap()
                .iter()
                .map(|step| step.as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            steps(&own, false),
            [
                "Number of hours × 100".to_owned(),
                format!("Number of hours: {}", ltr("2")),
                format!("Amount =\u{a0}{}", ltr("190.42")),
            ]
        );
        if let Some(rule) = own.formula.as_mut() {
            rule.raised_to = Some(19_042);
        }
        assert!(steps(&own, true)[2].starts_with("رُفع إلى الحد الأدنى النظامي"));
    }

    fn header() -> PayslipHeader {
        PayslipHeader {
            company_ar: "شركة المثال للتجارة".to_owned(),
            company_en: "Example Trading Co".to_owned(),
            employee_name_ar: "سارة أحمد".to_owned(),
            employee_name_en: "Sara Ahmed".to_owned(),
            employee_code: "E-0042".to_owned(),
            job_title_ar: Some("محاسبة".to_owned()),
            job_title_en: None,
            component_names: vec![(
                "PHONE".to_owned(),
                "بدل الهاتف".to_owned(),
                "Phone allowance".to_owned(),
            )],
            frozen_names: vec![],
            words: crate::payslips::PRINTED_WORDS,
        }
    }

    /// T-0140 (UAT L13): a company component prints its name, the month its name.
    #[test]
    fn components_print_their_names_and_the_month_its_name() {
        let header = header();
        assert_eq!(
            label_of("PHONE", &header, PayslipLanguage::Ar),
            "بدل الهاتف"
        );
        assert_eq!(
            label_of("PHONE", &header, PayslipLanguage::En),
            "Phone allowance"
        );
        assert_eq!(
            label_of("BASIC", &header, PayslipLanguage::Ar),
            "الراتب الأساسي"
        );
        // An unknown older code prints readable.
        assert_eq!(
            label_of("OTHER_CODE", &header, PayslipLanguage::Ar),
            "OTHER CODE"
        );
        // T-0167: a one-off entry type prints its name.
        assert_eq!(
            label_of("TRAFFIC_FINE", &header, PayslipLanguage::Ar),
            "مخالفة مرورية"
        );
        assert_eq!(month_name("2026-11", PayslipLanguage::Ar), "نوفمبر 2026");
        assert_eq!(month_name("2026-01", PayslipLanguage::En), "January 2026");
        assert_eq!(month_name("2026-13", PayslipLanguage::En), "2026-13");
        let inputs = layout_inputs(
            &payslip(),
            &run(RunStatus::Locked),
            &header,
            PayslipLanguage::Ar,
            NaiveDate::from_ymd_opt(2026, 12, 12).unwrap(),
        );
        assert_eq!(inputs["facts"][3][1], "نوفمبر 2026");
    }

    /// Lists beside old payslips say what the payslip says.
    #[test]
    fn a_list_names_a_line_as_the_payslip_of_its_month() {
        let codes = OLD_NAMES.iter().map(|(code, _, _)| *code);
        let codes = codes.chain(OLD_WORDS.iter().map(|(code, _)| *code));
        for code in codes
            .chain(OLD_ITEM_NAMES.iter().map(|(code, _, _)| *code))
            .chain(OLD_KPI_NAME.iter().map(|(code, _, _)| *code))
            .chain(["BONUS"])
        {
            for words in 0..=crate::payslips::PRINTED_WORDS {
                let header = PayslipHeader { words, ..header() };
                let today = (
                    label_with(code, &header.component_names, PayslipLanguage::Ar),
                    label_with(code, &header.component_names, PayslipLanguage::En),
                );
                let printed = (
                    label_of(code, &header, PayslipLanguage::Ar),
                    label_of(code, &header, PayslipLanguage::En),
                );
                assert_eq!(name_then(code, words, today), printed, "{code} {words}");
            }
        }
        let own = ("مخالفات".to_owned(), "Fines".to_owned());
        assert_eq!(name_then(OTHER_DEDUCTION, 0, own.clone()), own);
    }

    /// q1088-1: an old payslip without a frozen name keeps «بدل النقل», whatever his transport component is called today.
    #[test]
    fn an_old_payslip_keeps_its_transport_name_beside_a_component() {
        for (ar, en) in [
            ("بدل مواصلات", "Transportation"),
            ("بدل نقل الفرع", "Branch transport"),
        ] {
            let own = (ar.to_owned(), en.to_owned());
            for words in 0..=crate::payslips::PRINTED_WORDS {
                // Since T-0280 S2, so on every payslip with words of 2 or more, the calculation freezes the company's name.
                let frozen = (words >= 2).then(|| PayComponentName {
                    code: "TRANSPORT".to_owned(),
                    name_ar: own.0.clone(),
                    name_en: own.1.clone(),
                });
                let header = PayslipHeader {
                    words,
                    component_names: vec![("TRANSPORT".to_owned(), own.0.clone(), own.1.clone())],
                    frozen_names: frozen.into_iter().collect(),
                    ..header()
                };
                let printed = (
                    label_of("TRANSPORT", &header, PayslipLanguage::Ar),
                    label_of("TRANSPORT", &header, PayslipLanguage::En),
                );
                let wanted = if words < 2 {
                    ("بدل النقل".to_owned(), "Transport allowance".to_owned())
                } else {
                    own.clone()
                };
                assert_eq!(printed, wanted, "{words}");
                assert_eq!(
                    name_then("TRANSPORT", words, own.clone()),
                    wanted,
                    "{words}"
                );
            }
        }
    }

    #[test]
    fn labels_and_details() {
        assert_eq!(line_label("BASIC", PayslipLanguage::En), "Basic Salary");
        assert_eq!(
            line_label("GOSI_EMPLOYEE", PayslipLanguage::Ar),
            "التأمينات الاجتماعية (حصة الموظف)"
        );
        assert_eq!(line_label("BONUS_Q4", PayslipLanguage::Ar), "BONUS Q4");
        // T-0167: every entry type, and the default codes of an empty code, have both names.
        for (code, _, _) in ENTRY_LABELS {
            assert_ne!(line_label(code, PayslipLanguage::Ar), *code);
            assert_ne!(line_label(code, PayslipLanguage::En), *code);
            assert!(!SYSTEM_LABELS.iter().any(|(system, _, _)| system == code));
        }
        for code in [crate::runs::OTHER_ADDITION, crate::runs::OTHER_DEDUCTION] {
            assert!(ENTRY_LABELS.iter().any(|(entry, _, _)| *entry == code));
        }
        assert_eq!(line_label("BONUS", PayslipLanguage::Ar), "مكافأة");
        assert_eq!(line_label("OTHER_DEDUCTION", PayslipLanguage::En), "Other");
        // T-0154: the code the loans crate writes for a salary advance has a label.
        assert_eq!(
            line_label(
                ::loans::loans::LoanKind::Advance.line_code(),
                PayslipLanguage::En
            ),
            "Salary advance recovery"
        );
        let slip = payslip();
        assert_eq!(detail(&slip.lines[0], PayslipLanguage::En), "30 days");
        assert_eq!(detail(&slip.lines[3], PayslipLanguage::En), "9.75%");
        // T-0169: sick days show the days and the share deducted.
        let mut sick = line("SICK_LEAVE_REDUCED", LineKind::Deduction, 54_167);
        sick.quantity = Some(5);
        sick.unit = Some(LineUnit::Days);
        sick.rate_bp = Some(2_500);
        assert_eq!(detail(&sick, PayslipLanguage::En), "5 days × 25.00%");
        assert_eq!(
            line_label(&sick.code, PayslipLanguage::Ar),
            "خصومات الإجازات المرضية"
        );
        assert_eq!(
            line_label(&sick.code, PayslipLanguage::En),
            "Sick leave deductions"
        );
        assert_eq!(detail(&slip.lines[1], PayslipLanguage::En), "");
        assert_eq!(reference(slip.id), "PS-ABCDEF12");
    }

    #[test]
    fn inputs_carry_totals_sections_and_the_draft_banner() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
        let locked = layout_inputs(
            &payslip(),
            &run(RunStatus::Locked),
            &header(),
            PayslipLanguage::En,
            day,
        );
        assert_eq!(locked["draft"], "");
        assert_eq!(locked["net"], "10,281.25");
        assert_eq!(locked["sections"].as_array().unwrap().len(), 3);
        assert_eq!(locked["sections"][1]["rows"].as_array().unwrap().len(), 3);
        assert_eq!(locked["notes"].as_array().unwrap().len(), 1);
        assert_eq!(locked["facts"][2][1], "—");
        let draft = layout_inputs(
            &payslip(),
            &run(RunStatus::Calculated),
            &header(),
            PayslipLanguage::Ar,
            day,
        );
        assert_ne!(draft["draft"], "");
        assert_eq!(draft["facts"][0][1], "سارة أحمد");
        // One word for deductions in Arabic, «خصم» (T-0278 S10).
        assert_eq!(draft["sections"][1]["title"], "الخصومات");
        assert_eq!(draft["sections"][1]["total_label"], "إجمالي الخصومات");
    }

    /// s3f-3: apart from the net, with words that do not say he got them; a payslip without any prints as before.
    #[test]
    fn what_is_paid_outside_the_run_stands_apart_from_the_net() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
        let inputs = |slip: &Payslip, language| {
            layout_inputs(slip, &run(RunStatus::Locked), &header(), language, day)
        };
        let mut slip = payslip();
        let plain = inputs(&slip, PayslipLanguage::En);
        assert!(plain.get("outside").is_none());
        let amount = |name_ar: &str, name_en: &str, amount| OutsideRunAmount {
            correction: None,
            code: "BONUS".to_owned(),
            name_ar: name_ar.to_owned(),
            name_en: name_en.to_owned(),
            amount,
            minutes: None,
            overtime: None,
            formula: None,
        };
        slip.facts.outside_run = vec![
            amount("مكافأة", "Bonus", 50_000),
            amount("عيدية", "Eid bonus", 1),
        ];
        let mut with = inputs(&slip, PayslipLanguage::En);
        let outside = with.as_object_mut().unwrap().remove("outside").unwrap();
        assert_eq!(with, plain);
        assert_eq!(
            outside["rows"],
            json!([["Bonus", "500.00"], ["Eid bonus", "0.01"]])
        );
        assert_eq!(outside["total"], "500.01");
        // Overtime by hand says its hours too.
        slip.facts
            .outside_run
            .push(OutsideRunAmount::of_overtime(overtime()));
        let hours = inputs(&slip, PayslipLanguage::En);
        assert_eq!(
            hours["outside"]["rows"][2],
            json!([format!("Overtime ({})", ltr("2:00")), "190.42"])
        );
        // Too much by hand in an earlier month is said in words, not by the sign alone.
        slip.facts.outside_run.push(OutsideRunAmount {
            code: "ATTENDANCE_DIFFERENCE_2026_11".to_owned(),
            ..amount("فرق", "Overtime difference", -7_083)
        });
        let less = inputs(&slip, PayslipLanguage::En);
        assert_eq!(
            less["outside"]["rows"][3],
            json!([
                "Overtime difference (more on record by hand than is due)",
                "-70.83"
            ])
        );
        // It is not taken off what is to be paid.
        assert_eq!(hours["outside"]["total"], "690.43");
        assert_eq!(less["outside"]["total"], "690.43");
        assert_eq!(
            less["outside"]["total_label"],
            "Their total, without the amounts below zero"
        );
        for language in [PayslipLanguage::Ar, PayslipLanguage::En] {
            let file = json!({
                "lang": if language == PayslipLanguage::Ar { "ar" } else { "en" }, "title": "x", "draft": "",
                "slips": [inputs(&slip, language)],
            });
            assert!(render_file(&file, true).is_ok());
        }
    }

    /// T-0278 S10: a payslip calculated before keeps every word it was printed with, and only new ones say «خصم».
    #[test]
    fn an_old_payslip_keeps_its_words() {
        let mut slip = payslip();
        slip.lines.push(line("ABSENCE", LineKind::Deduction, 100));
        let day = NaiveDate::from_ymd_opt(2027, 1, 5).unwrap();
        let text = |old_words| {
            let header = PayslipHeader {
                words: if old_words {
                    0
                } else {
                    crate::payslips::PRINTED_WORDS
                },
                ..header()
            };
            let run = run(RunStatus::Locked);
            layout_inputs(&slip, &run, &header, PayslipLanguage::Ar, day).to_string()
        };
        let (old, new) = (text(true), text(false));
        for (was, is) in [
            ("إجمالي الحسميات", "إجمالي الخصومات"),
            ("حسم الغياب", "\"غياب\""),
            ("لا تُحسم", "لا تُخصم"),
        ] {
            assert!(old.contains(was) && !old.contains(is), "{was}");
            assert!(new.contains(is) && !new.contains(was), "{is}");
        }
        // The names of T-0280 S3c: a payslip from before, with either word for a deduction, keeps the old ones.
        for (words, housing, basic, transport) in [
            (0, "Housing allowance", "Basic salary", "بدل النقل"),
            (1, "Housing allowance", "Basic salary", "بدل النقل"),
            (2, "Housing", "Basic Salary", "بدل مواصلات"),
        ] {
            let header = PayslipHeader { words, ..header() };
            let en = |code| label_of(code, &header, PayslipLanguage::En);
            assert_eq!((en("HOUSING"), en("BASIC")), (housing.into(), basic.into()));
            assert_eq!(
                label_of("TRANSPORT", &header, PayslipLanguage::Ar),
                transport
            );
        }
        for (code, name) in OLD_WORDS {
            let then = old_label(code, 1).map(|(ar, _)| ar.to_owned());
            let then = then.unwrap_or_else(|| line_label(code, PayslipLanguage::Ar));
            assert_eq!(then.replace("خصم", "حسم"), *name, "{code}");
        }
        // The names of T-0280 S3q, in both languages.
        for (words, late, late_en, sick_en) in [
            (0, "حسم التأخير", "Late arrival", "Sick leave deduction"),
            (1, "خصم التأخير", "Late arrival", "Sick leave deduction"),
            (2, "خصم التأخير", "Late arrival", "Sick leave deduction"),
            (3, "تأخير", "Late Arrival", "Sick leave deductions"),
        ] {
            let header = PayslipHeader { words, ..header() };
            assert_eq!(label_of("LATE", &header, PayslipLanguage::Ar), late);
            assert_eq!(label_of("LATE", &header, PayslipLanguage::En), late_en);
            let sick = label_of("SICK_LEAVE_REDUCED", &header, PayslipLanguage::En);
            assert_eq!(sick, sick_en);
        }
        // ML-1066: one name, later than the others.
        for (words, kpi) in [
            (0, "مكافأة مؤشرات الأداء"),
            (3, "مكافأة مؤشرات الأداء"),
            (4, "حوافز مؤشرات قياس الأداء الرئيسية (KPIs)"),
        ] {
            let header = PayslipHeader { words, ..header() };
            let of = |code| label_of(code, &header, PayslipLanguage::Ar);
            assert_eq!(of("ADD_READY_KPI"), kpi, "{words}");
            if words >= 3 {
                assert_eq!(of("ADD_READY_PERFORMANCE"), "حوافز أداء");
            }
        }
    }

    /// T-0222: the words of the screen; a day added by hand stands apart, and no amount moves.
    #[test]
    fn the_days_read_as_on_the_screen() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
        let inputs = |slip: &Payslip, language| {
            layout_inputs(slip, &run(RunStatus::Locked), &header(), language, day)
        };
        let mut slip = payslip();
        slip.days_in_period = 31;
        slip.employed_days = 31;
        slip.work_days =
            crate::work_days::work_days(31, 31, true, &slip.lines, None, Default::default());
        let plain = inputs(&slip, PayslipLanguage::Ar);
        assert_eq!(
            plain["facts"][5],
            json!(["أيام الخدمة في الشهر", "31 من 31 يوم"])
        );
        assert_eq!(plain["facts"][6], json!(["الأيام المدفوعة", "31 من 31"]));

        slip.work_days.days_added = 1;
        slip.work_days.days_paid = 32;
        let added = inputs(&slip, PayslipLanguage::Ar);
        assert_eq!(added["facts"][5], plain["facts"][5]);
        assert_eq!(added["facts"][6][1], "31 من 31، وأيام مضافة: 1");
        assert_eq!(
            (&added["net"], &added["sections"]),
            (&plain["net"], &plain["sections"])
        );
        let english = inputs(&slip, PayslipLanguage::En);
        assert_eq!(
            english["facts"][5],
            json!(["Days employed in the month", "31 of 31 days"])
        );
        assert_eq!(
            english["facts"][6],
            json!(["Days paid", "31 of 31, plus days added: 1"])
        );
        for language in [PayslipLanguage::Ar, PayslipLanguage::En] {
            let pdf = render_file(&file(1, &slip, RunStatus::Locked, language, day), true);
            assert!(pdf.unwrap().starts_with(b"%PDF-"));
        }
    }

    /// T-0218: the overtime line explains itself in the four steps of the screen, figures left to right.
    #[test]
    fn overtime_explains_itself_from_the_stored_figures() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
        let inputs = |slip: &Payslip, language| {
            layout_inputs(slip, &run(RunStatus::Locked), &header(), language, day)
        };
        let mut slip = payslip();
        slip.lines.push(overtime());
        // Without the marks that hold the figures together.
        let plain = |text: &Value| {
            text.as_str()
                .unwrap()
                .replace(['\u{2066}', '\u{2069}'], "")
                .replace('\u{a0}', " ")
        };
        let steps = |inputs: &Value| -> Vec<String> {
            let steps = inputs["sections"][0]["rows"][3][3]["steps"].as_array();
            steps.unwrap().iter().map(plain).collect()
        };
        let english = inputs(&slip, PayslipLanguage::En);
        assert_eq!(
            steps(&english),
            [
                "Hour of the full wage: 16,850.00 ÷ 30 days ÷ 8 hours = 70.21",
                "Hour of the basic salary: 12,000.00 ÷ 30 days ÷ 8 hours = 50.00",
                "One overtime hour: 70.21 + 50% of 50.00 = 95.21",
                "Hours 2:00 × 95.21 = 190.42",
            ]
        );
        let arabic = inputs(&slip, PayslipLanguage::Ar);
        assert_eq!(
            steps(&arabic),
            [
                "أجر الساعة من كامل الراتب: 16,850.00 ÷ 30 يومًا ÷ 8 ساعات = 70.21",
                "أجر الساعة من الراتب الأساسي: 12,000.00 ÷ 30 يومًا ÷ 8 ساعات = 50.00",
                "أجر الساعة الإضافية: 70.21 + 50% من 50.00 = 95.21",
                "الساعات 2:00 × 95.21 = 190.42",
            ]
        );
        let row = &arabic["sections"][0]["rows"][3];
        assert_eq!(row[2], "190.42");
        assert_eq!(
            row[3]["steps"][3],
            "الساعات \u{2066}2:00\u{2069} × \u{2066}95.21\u{2069} =\u{a0}\u{2066}190.42\u{2069}"
        );

        // A payslip from before has no figures: the row is as it was, and no amount differs.
        let mut old = slip.clone();
        old.lines.last_mut().unwrap().overtime = None;
        let before = inputs(&old, PayslipLanguage::Ar);
        assert_eq!(
            before["sections"][0]["rows"][3],
            json!(["وقت إضافي", "120 دقيقة", "190.42"])
        );
        assert_eq!(
            (&before["net"], &before["sections"][0]["total"]),
            (&arabic["net"], &arabic["sections"][0]["total"])
        );

        for language in [PayslipLanguage::Ar, PayslipLanguage::En] {
            for one in [&slip, &old] {
                let mut inputs = file(2, one, RunStatus::Locked, language, day);
                assert!(render_file(&inputs, true).unwrap().starts_with(b"%PDF-"));
                // Too large a file says where the explanation is, and keeps every amount.
                let whole = inputs.clone();
                assert_eq!(
                    shorten_explanations(&mut inputs),
                    one.lines.last().unwrap().overtime.is_some()
                );
                assert_eq!(
                    inputs["slips"][1]["sections"][0]["rows"][3][2],
                    whole["slips"][1]["sections"][0]["rows"][3][2]
                );
                assert!(render_file(&inputs, false).unwrap().starts_with(b"%PDF-"));
            }
        }
    }

    #[test]
    fn hours_and_days_read_in_words() {
        let words = [480, 576, 432, 435, 60, 120, 660]
            .map(|minutes| hours_word(minutes, true).replace(['\u{2066}', '\u{2069}'], ""));
        assert_eq!(
            words,
            [
                "8 ساعات",
                "9.6 ساعة",
                "7.2 ساعة",
                "7.25 ساعة",
                "ساعة واحدة",
                "ساعتان",
                "11 ساعة"
            ]
        );
        assert_eq!(hours_word(60, false), "\u{2066}1\u{2069} hour");
        assert_eq!(days_word(30, true), "30 يومًا");
        assert_eq!(days_word(30, false), "30 days");
        assert_eq!(
            (two_places(5_000), two_places(1_250)),
            ("50".into(), "12.5".into())
        );
    }

    /// T-0180: two free names are two rows with their own names; without an English name the Arabic
    /// one is printed. The name on the line wins over everything else.
    #[test]
    fn free_names_print_one_row_each() {
        let mut slip = payslip();
        for (code, ar, en, amount) in [
            (
                "NAME_00000000000000AA",
                "عجز الصندوق",
                Some("Till shortage"),
                5_000,
            ),
            ("NAME_00000000000000BB", "كسر زجاج", None, 7_000),
        ] {
            let mut named = line(code, LineKind::Deduction, amount);
            named.name_ar = Some(ar.to_owned());
            named.name_en = en.map(str::to_owned);
            slip.lines.push(named);
        }
        let day = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
        let rows = |language| {
            let inputs = layout_inputs(&slip, &run(RunStatus::Locked), &header(), language, day);
            assert!(!inputs.to_string().contains("NAME_"), "no code is printed");
            inputs["sections"][1]["rows"].as_array().unwrap()[3..]
                .iter()
                .map(|r| {
                    (
                        r[0].as_str().unwrap().to_owned(),
                        r[2].as_str().unwrap().to_owned(),
                    )
                })
                .collect::<Vec<_>>()
        };
        let row = |name: &str, amount: &str| (name.to_owned(), amount.to_owned());
        assert_eq!(
            rows(PayslipLanguage::Ar),
            [row("عجز الصندوق", "50.00"), row("كسر زجاج", "70.00")]
        );
        assert_eq!(
            rows(PayslipLanguage::En),
            [row("Till shortage", "50.00"), row("كسر زجاج", "70.00")]
        );
    }

    #[test]
    fn a_payslip_renders_in_both_languages() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
        for language in [PayslipLanguage::Ar, PayslipLanguage::En] {
            for status in [RunStatus::Locked, RunStatus::Calculated] {
                // One payslip, and several in one file.
                for people in [1, 3] {
                    let inputs = file(people, &payslip(), status, language, day);
                    let pdf = render_file(&inputs, people == 1)
                        .unwrap_or_else(|e| panic!("{language:?} {status:?} {people}: {e:?}"));
                    assert!(pdf.starts_with(b"%PDF-"));
                }
            }
        }
    }

    fn file(
        people: usize,
        slip: &Payslip,
        status: RunStatus,
        language: PayslipLanguage,
        day: NaiveDate,
    ) -> Value {
        let run = run(status);
        let slips = (0..people)
            .map(|_| layout_inputs(slip, &run, &header(), language, day))
            .collect();
        file_inputs(slips, &run, language)
    }

    /// The page header repeats the draft note, so every page of a run not locked yet says so.
    #[test]
    fn every_page_of_an_unlocked_run_says_draft() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
        for (language, title) in [
            (PayslipLanguage::Ar, "قسائم الرواتب"),
            (PayslipLanguage::En, "Payslips"),
        ] {
            let approved = file(2, &payslip(), RunStatus::Approved, language, day);
            assert_ne!(approved["draft"], "");
            assert_eq!(approved["slips"][1]["draft"], approved["draft"]);
            assert_eq!(approved["title"], title);
            let locked = file(2, &payslip(), RunStatus::Locked, language, day);
            assert_eq!(locked["draft"], "");
        }
        assert!(LAYOUT.contains("header: if sys.inputs.draft != \"\""));
    }

    /// T-0244 S9 (q821-3): a trial run is never locked, so its pages say TRIAL, not DRAFT.
    #[test]
    fn a_trial_run_says_trial_on_every_page() {
        let mut trial = run(RunStatus::Calculated);
        trial.is_trial = true;
        assert_eq!(
            draft_note(&trial, PayslipLanguage::En),
            "TRIAL RUN — never sent for approval, locked or paid"
        );
        assert!(draft_note(&trial, PayslipLanguage::Ar).starts_with("مسير تجريبي"));
        assert!(draft_note(&run(RunStatus::Calculated), PayslipLanguage::En).starts_with("DRAFT"));
    }

    #[test]
    fn one_file_per_company_and_few_per_server() {
        static PLACES: Places = Places(Mutex::new(Vec::new()));
        let [a, b, c] = [1, 2, 3].map(Uuid::from_u128);
        let first = PLACES.take(a).unwrap();
        assert!(PLACES.take(a).is_none(), "one per company");
        let second = PLACES.take(b).unwrap();
        assert!(PLACES.take(c).is_none(), "the server is full");
        drop(first);
        assert!(PLACES.take(b).is_none(), "b still makes one");
        let third = PLACES.take(c).unwrap();
        drop((second, third));
        assert!(PLACES.companies().is_empty());
    }

    /// The limits hold: the longest files stay under `documents::MAX_PDF_BYTES` (a larger one is
    /// refused). `cargo test -p payroll --release the_longest_file -- --ignored`.
    #[test]
    #[ignore = "slow in a debug build; run by hand when the layout or a limit changes"]
    fn the_longest_file_fits() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
        let mut slip = payslip();
        for number in 0..8 {
            let mut named = line("NAME_0", LineKind::Deduction, 5_000 + number);
            named.name_ar = Some(format!("حسم تجريبي رقم {number}"));
            slip.lines.push(named);
        }
        // Since T-0218 with the explanation; a file that is then too large gets the short sentence.
        slip.lines.push(overtime());
        for people in [TAGGED_PAYSLIPS, MAX_PAYSLIPS] {
            let mut inputs = file(people, &slip, RunStatus::Approved, PayslipLanguage::Ar, day);
            let tagged = people <= TAGGED_PAYSLIPS;
            match render_file(&inputs, tagged) {
                Ok(pdf) => println!("{people} explained payslips: {} bytes", pdf.len()),
                Err(e) => println!("{people} explained payslips: {e:?}"),
            }
            shorten_explanations(&mut inputs);
            let pdf = render_file(&inputs, tagged).unwrap_or_else(|e| panic!("{people}: {e:?}"));
            println!("{people} shortened payslips: {} bytes", pdf.len());
        }
    }

    /// Manual look: `cargo test -p payroll write_sample_payslips -- --ignored` writes
    /// `datropix-payslip-sample-{ar,en}.pdf` to the system temp directory.
    #[test]
    #[ignore = "writes files; run by hand to look at the PDFs"]
    fn write_sample_payslips() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
        for (language, name) in [(PayslipLanguage::Ar, "ar"), (PayslipLanguage::En, "en")] {
            let mut slip = payslip();
            slip.lines.push(overtime());
            let inputs = file(1, &slip, RunStatus::Locked, language, day);
            let pdf = documents::render_pdf(LAYOUT, &inputs).unwrap();
            let path = std::env::temp_dir().join(format!("datropix-payslip-sample-{name}.pdf"));
            std::fs::write(path, pdf).unwrap();
        }
    }

    /// T-0278 S7: the days before joining in both languages, each allowance by its name, and a file with them.
    #[test]
    fn the_days_before_joining_are_named_on_the_payslip() {
        use crate::calc::{JoinerDifference, joiner_lines};
        let mut slip = payslip();
        slip.lines = joiner_lines(JoinerDifference::OwnLines);
        slip.facts.carried_forward.clear();
        slip.gross_amount = Money::from_halalas(686_129);
        slip.deduction_amount = Money::from_halalas(0);
        slip.net_amount = Money::from_halalas(686_129);
        let today = NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
        for (language, basic, housing, counted) in [
            (
                PayslipLanguage::Ar,
                "فرق تناسب الموظف الجديد",
                "فرق تناسب الموظف الجديد: بدل سكن",
                "15 يوم",
            ),
            (
                PayslipLanguage::En,
                "New joiner proration",
                "New joiner proration: Housing",
                "15 days",
            ),
        ] {
            let inputs = layout_inputs(&slip, &run(RunStatus::Locked), &header(), language, today);
            let rows = &inputs["sections"][0]["rows"];
            assert_eq!(rows[3], json!([basic, counted, "-4,838.71"]));
            assert_eq!(rows[4], json!([housing, counted, "-1,209.68"]));
            assert_eq!(inputs["sections"][0]["total"], "6,861.29");
            // The label of the column stands before the name of the allowance.
            for (label, code) in [
                (basic, JOINER_DIFFERENCE_BASIC),
                (housing, JOINER_DIFFERENCE_ALLOWANCE),
            ] {
                let start = if language == PayslipLanguage::Ar {
                    JOINER_AR
                } else {
                    JOINER_EN
                };
                assert!(label.starts_with(start) && line_label(code, language).starts_with(start));
            }
        }
        assert!(crate::entry_names::is_reserved_code(
            JOINER_DIFFERENCE_BASIC
        ));
        assert!(crate::entry_names::is_reserved_code(
            JOINER_DIFFERENCE_ALLOWANCE
        ));
    }

    /// T-0280 S7: the days of annual leave in both languages, each allowance by its name.
    #[test]
    fn the_days_of_annual_leave_are_named_on_the_payslip() {
        use crate::calc::{PaidLeaveDifference, leave_lines};
        let mut slip = payslip();
        slip.lines = leave_lines(PaidLeaveDifference::OwnLines);
        slip.facts.carried_forward.clear();
        slip.gross_amount = Money::from_halalas(1_320_000);
        slip.deduction_amount = Money::from_halalas(0);
        slip.net_amount = Money::from_halalas(1_320_000);
        let today = NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
        for (language, basic, housing, counted) in [
            (
                PayslipLanguage::Ar,
                "تسوية راتب الإجازة",
                "بدلات تداخل الإجازات: بدل سكن",
                "10 يوم",
            ),
            (
                PayslipLanguage::En,
                "Leave salary adjustment",
                "Overlapping leave allowances: Housing",
                "10 days",
            ),
        ] {
            let inputs = layout_inputs(&slip, &run(RunStatus::Locked), &header(), language, today);
            let rows = &inputs["sections"][0]["rows"];
            assert_eq!(rows[3], json!([basic, counted, "3,333.33"]));
            assert_eq!(rows[4], json!([housing, counted, "833.33"]));
            assert_eq!(inputs["sections"][0]["total"], "13,200.00");
        }
        for code in [PAID_LEAVE_BASIC, PAID_LEAVE_ALLOWANCE] {
            assert!(crate::entry_names::is_reserved_code(code));
        }
    }

    /// q1145-2: the days before a cut are above zero, and are not called an increase.
    #[test]
    fn a_salary_cut_is_not_called_an_increase() {
        use PayslipLanguage::{Ar, En};
        let named = |line: &PayLine| [Ar, En].map(|language| line_name(line, &header(), language));
        let basic = line(SALARY_CHANGE_BASIC, LineKind::Earning, 150_000);
        let mut housing = line(SALARY_CHANGE_ALLOWANCE, LineKind::Earning, 50_000);
        housing.of_code = Some("HOUSING".to_owned());
        assert_eq!(
            named(&basic),
            ["تسوية تغيير الراتب", "Salary change adjustment"]
        );
        assert_eq!(
            named(&housing),
            [
                "تسوية تغيير الراتب: بدل سكن",
                "Salary change adjustment: Housing"
            ]
        );
        let raise = line(SALARY_CHANGE_BASIC, LineKind::Earning, -150_000);
        assert_eq!(named(&raise), [CHANGE_AR, CHANGE_EN]);

        // One cut among raises names the column; each code for itself.
        let names = cut_names([&raise, &basic].into_iter());
        assert_eq!(names.len(), 1);
        assert_eq!(names[0].name_ar, "تسوية تغيير الراتب");
        let names = cut_names([&raise, &housing].into_iter());
        assert_eq!(names.len(), 1);
        assert_eq!(names[0].name_ar, "تسوية تغيير الراتب: البدلات");
        assert!(cut_names(std::iter::once(&raise)).is_empty());
    }

    /// The difference lines carry the names of the screen, and a payslip of any age prints them.
    #[test]
    fn the_difference_lines_have_one_name_on_old_and_new_payslips() {
        for (code, ar, en) in [
            (
                JOINER_DIFFERENCE_BASIC,
                "فرق تناسب الموظف الجديد",
                "New joiner proration",
            ),
            (
                SALARY_CHANGE_BASIC,
                "تسوية زيادة الرواتب بأثر رجعي",
                "Retroactive salary increase adjustment",
            ),
            (
                PAID_LEAVE_ALLOWANCE,
                "بدلات تداخل الإجازات",
                "Overlapping leave allowances",
            ),
            (
                crate::late_joiners::LINE_CODE,
                "دفعة الموظف الجديد بأثر رجعي",
                "New joiner back pay",
            ),
        ] {
            for words in 0..=3 {
                let header = PayslipHeader { words, ..header() };
                assert_eq!(label_of(code, &header, PayslipLanguage::Ar), ar);
                assert_eq!(label_of(code, &header, PayslipLanguage::En), en);
            }
        }
    }
}
