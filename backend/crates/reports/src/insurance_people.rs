//! The employees and their social insurance as a workbook (T-0291 S-B): the rows, filters and order of the list
//! ([`payroll::insurance_people`]), for one month of each pay group. The identity number stands masked, and only for who may see it.

use std::collections::HashMap;

use access::Caller;
use audit::RequestMeta;
use kernel::AppError;
use payroll::Payroll;
use payroll::gosi::{GosiBasis, GosiReduction, GosiRegime};
use payroll::insurance_people::{
    self, InsuranceExport, InsuranceFilter, InsuranceIssue, InsurancePerson,
};
use people::payroll_details::GosiCase;
use uuid::Uuid;

use crate::ReportFile;
use crate::xlsx::{Cell, Sheet, column, render};

const fn regime_ar(regime: GosiRegime) -> &'static str {
    match regime {
        GosiRegime::SaudiLegacy => "سعودي (النظام السابق)",
        GosiRegime::SaudiNew => "سعودي (النظام الجديد)",
        GosiRegime::NonSaudi => "غير سعودي (أخطار مهنية)",
    }
}

const fn registered_ar(registered: Option<bool>) -> &'static str {
    match registered {
        Some(true) => "مسجل",
        Some(false) => "غير مسجل",
        None => "لم يُحدَّد",
    }
}

const fn case_ar(case: Option<GosiCase>) -> &'static str {
    match case {
        Some(GosiCase::Active) => "مشترك",
        Some(GosiCase::Pensioner) => "متقاعد",
        None => "لم يُحدَّد",
    }
}

const fn basis_ar(basis: GosiBasis) -> &'static str {
    match basis {
        GosiBasis::Recorded => "مسجّل في ملفه",
        GosiBasis::Assumed => "مفترض",
    }
}

const fn reduction_ar(reduction: GosiReduction) -> &'static str {
    match reduction {
        GosiReduction::NotRegistered => "لا حصة: غير مسجل",
        GosiReduction::HazardsOnly => "الأخطار المهنية فقط",
    }
}

const fn issue_ar(issue: InsuranceIssue) -> &'static str {
    match issue {
        InsuranceIssue::RegistrationAssumed => "لم يُحدَّد هل هو مسجل في التأمينات",
        InsuranceIssue::RegimeAssumed => "النظام مختار من تاريخ التعيين",
        InsuranceIssue::PensionAge => "بلغ سن التقاعد ولم تُحدَّد حالته",
        InsuranceIssue::PensionerUsualShares => "متقاعد وتُحسب له الحصص المعتادة",
        InsuranceIssue::GccUnverified => "خليجي يُحسب كغير السعودي، ولم يُتحقق من نسبته",
        InsuranceIssue::NoBirthDate => "لا يوجد تاريخ ميلاد",
        InsuranceIssue::WageDiffers => "الأجر المسجل في التأمينات يختلف عن العقد",
        InsuranceIssue::NoContract => "لا يوجد عقد في هذا الشهر",
        InsuranceIssue::NoRate => "لا توجد نسبة سارية",
    }
}

/// The list as an Excel workbook (Arabic). Rights, filters and errors as [`insurance_people::export_rows`]. Audited: without the
/// audit event no file leaves.
pub async fn export(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    filter: &InsuranceFilter,
) -> Result<ReportFile, AppError> {
    let InsuranceExport {
        rows,
        legal_entities,
    } = insurance_people::export_rows(module, caller, meta, filter).await?;
    let row_count = rows.len();
    let book = [sheet(&rows, &legal_entities)];
    let bytes = tokio::task::spawn_blocking(move || render(&book))
        .await
        .map_err(|_| AppError::internal())??;
    insurance_people::record_export(module, caller, meta, filter, row_count).await?;
    Ok(ReportFile {
        file_name: format!("social-insurance-{}.xlsx", module.today()),
        bytes,
        row_count,
    })
}

fn percent(rate_bp: Option<i32>) -> Cell {
    rate_bp.map_or(Cell::Empty, |rate| Cell::BasisPoints(i64::from(rate)))
}

fn money(amount: Option<kernel::Money>) -> Cell {
    amount.map_or(Cell::Empty, |amount| Cell::Money(amount.halalas()))
}

fn sheet(rows: &[InsurancePerson], legal_entities: &HashMap<Uuid, (String, String)>) -> Sheet {
    let rows = rows
        .iter()
        .map(|row| {
            let entity = legal_entities.get(&row.legal_entity_id);
            let issues: Vec<&str> = row.issues.iter().copied().map(issue_ar).collect();
            vec![
                Cell::text(row.employee.employee_code.as_str()),
                Cell::text(row.employee.full_name_ar.as_str()),
                Cell::text(row.employee.full_name_en.as_str()),
                Cell::opt_text(row.id_number.as_deref()),
                Cell::opt_text(entity.map(|(ar, _)| ar.as_str())),
                Cell::text(row.month.as_str()),
                Cell::text(row.nationality.as_str()),
                row.age.map_or(Cell::Empty, |age| Cell::Int(i64::from(age))),
                Cell::text(registered_ar(row.registered)),
                Cell::text(case_ar(row.case)),
                Cell::text(regime_ar(row.regime)),
                Cell::text(basis_ar(row.basis)),
                Cell::opt_text(row.reduction.map(reduction_ar)),
                money(row.insurable_wage),
                money(row.insurable_commission),
                percent(row.employee_rate_bp),
                percent(row.employer_rate_bp),
                percent(row.total_rate_bp),
                money(row.employee_share),
                money(row.employer_share),
                Cell::text(issues.join("، ")),
                Cell::text(if row.from_payslip {
                    "قسيمة المسير المرسل للاعتماد"
                } else {
                    "بيانات الموظف اليوم"
                }),
            ]
        })
        .collect();
    Sheet {
        name: "التأمينات الاجتماعية",
        columns: vec![
            column("الرقم الوظيفي", 12.0),
            column("الموظف", 30.0),
            column("الاسم بالإنجليزية", 30.0),
            column("رقم الهوية", 14.0),
            column("الكيان النظامي", 26.0),
            column("الشهر", 10.0),
            column("الجنسية", 10.0),
            column("العمر", 8.0),
            column("التسجيل", 14.0),
            column("الحالة", 14.0),
            column("النظام", 26.0),
            column("أساس الحساب", 16.0),
            column("ما لا يُحسب", 22.0),
            column("الأجر الخاضع للاشتراك", 20.0),
            column("العمولة الثابتة المحسوبة ضمنه", 20.0),
            column("نسبة الموظف", 14.0),
            column("نسبة المنشأة", 14.0),
            column("المجموع", 12.0),
            column("حصة الموظف", 14.0),
            column("حصة المنشأة", 14.0),
            column("ملاحظات", 60.0),
            column("مصدر الأرقام", 28.0),
        ],
        rows,
    }
}
