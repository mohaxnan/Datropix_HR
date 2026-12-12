//! Expiring documents and contracts (card T-0129): identity documents (iqama, passport, work
//! permit …) expiring within the window or already expired, and contract / probation ends of the
//! latest contract from a year back to the end of the window, of ACTIVE employees. Reuses the
//! Today-board reads (`people::insights`); never shows a document number.

use access::Caller;
use audit::RequestMeta;
use kernel::{AppError, CivilDate, RecordedDate};
use people::documents::DocumentType;
use people::insights::ContractDateKind;
use people::reporting::scope_of_ids;
use serde::Serialize;
use std::collections::BTreeMap;
use uuid::Uuid;

use crate::xlsx::{Cell, Sheet, column};
use crate::{
    Opened, ReportCode, ReportEmployee, ReportFile, ReportFilter, Reports, add_days, invalid,
    roster,
};

pub const DEFAULT_WINDOW_DAYS: u32 = 90;
pub const MAX_WINDOW_DAYS: u32 = 365;
/// Contract ends this far back are still listed (ended but the employee is still ACTIVE).
const CONTRACT_LOOKBACK_DAYS: u64 = 365;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DocumentRow {
    pub employee: ReportEmployee,
    pub document_id: Uuid,
    pub document_type: DocumentType,
    pub expiry_date: RecordedDate,
    /// Negative = already expired.
    pub days_left: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ContractRow {
    pub employee: ReportEmployee,
    pub contract_id: Uuid,
    pub kind: ContractDateKind,
    pub date: CivilDate,
    /// Negative = already passed.
    pub days_left: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ExpiringDocumentsReport {
    pub as_of: CivilDate,
    pub within_days: u32,
    pub expired_count: i64,
    /// Soonest first.
    pub documents: Vec<DocumentRow>,
    /// Soonest first.
    pub contracts: Vec<ContractRow>,
}

/// Needs `reports.documents.read`. `within_days` 1–365 (default 90) from today.
pub async fn get(
    reports: &Reports,
    caller: &Caller<'_>,
    filter: &ReportFilter,
) -> Result<ExpiringDocumentsReport, AppError> {
    let mut opened = reports.open(caller, ReportCode::ExpiringDocuments).await?;
    let report = build(&mut opened, filter).await?;
    opened.tx.commit().await?;
    Ok(report)
}

/// [`get`] as an audited Excel workbook.
pub async fn export(
    reports: &Reports,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    filter: &ReportFilter,
) -> Result<ReportFile, AppError> {
    let mut opened = reports.open(caller, ReportCode::ExpiringDocuments).await?;
    let report = build(&mut opened, filter).await?;
    let sheets = sheets(&report);
    reports
        .export(
            opened,
            caller,
            meta,
            ReportCode::ExpiringDocuments,
            filter,
            sheets,
        )
        .await
}

async fn build(
    opened: &mut Opened,
    filter: &ReportFilter,
) -> Result<ExpiringDocumentsReport, AppError> {
    let within_days = filter.within_days.unwrap_or(DEFAULT_WINDOW_DAYS);
    if !(1..=MAX_WINDOW_DAYS).contains(&within_days) {
        return Err(invalid("within_days", "OUT_OF_RANGE"));
    }
    let today = opened.today;
    let employees = roster(opened, filter, today, today).await?;
    let people: BTreeMap<Uuid, ReportEmployee> = employees
        .iter()
        .map(|e| (e.id, ReportEmployee::from(e)))
        .collect();
    let scope = scope_of_ids(people.keys().copied());
    let window = i32::try_from(within_days).unwrap_or(90);
    let documents =
        people::insights::expiring_documents(&mut opened.tx, &scope, today, window, None).await?;
    let back = today
        .checked_sub_days(chrono::Days::new(CONTRACT_LOOKBACK_DAYS))
        .unwrap_or(today);
    let contracts = people::insights::contract_dates(
        &mut opened.tx,
        &scope,
        today,
        back,
        add_days(today, u64::from(within_days)),
    )
    .await?;
    let documents: Vec<DocumentRow> = documents
        .into_iter()
        .filter_map(|d| {
            people.get(&d.employee_id).map(|employee| DocumentRow {
                employee: employee.clone(),
                document_id: d.document_id,
                document_type: d.document_type,
                expiry_date: d.expiry_date,
                days_left: d.days_left,
            })
        })
        .collect();
    let contracts = contracts
        .into_iter()
        .filter_map(|c| {
            people.get(&c.employee.id).map(|employee| ContractRow {
                employee: employee.clone(),
                contract_id: c.contract_id,
                kind: c.kind,
                date: c.date,
                days_left: c.days_left,
            })
        })
        .collect();
    Ok(ExpiringDocumentsReport {
        as_of: CivilDate::from_naive(today),
        within_days,
        expired_count: crate::count(documents.iter().filter(|d| d.days_left < 0).count()),
        documents,
        contracts,
    })
}

fn document_label(document_type: DocumentType) -> &'static str {
    match document_type {
        DocumentType::NationalId => "الهوية الوطنية",
        DocumentType::Iqama => "الإقامة",
        DocumentType::Passport => "جواز السفر",
        DocumentType::BorderNumber => "رقم الحدود",
        DocumentType::WorkPermit => "رخصة العمل",
        DocumentType::DrivingLicense => "رخصة القيادة",
        DocumentType::HealthCertificate => "الشهادة الصحية",
        DocumentType::Other => "أخرى",
    }
}

fn sheets(report: &ExpiringDocumentsReport) -> Vec<Sheet> {
    let documents = report
        .documents
        .iter()
        .map(|d| {
            let mut row = d.employee.cells().to_vec();
            row.extend([
                Cell::text(document_label(d.document_type)),
                Cell::Date(d.expiry_date.civil_date().as_naive()),
                Cell::opt_text(
                    d.expiry_date
                        .hijri_as_written()
                        .map(|h| h.to_string())
                        .as_deref(),
                ),
                Cell::Int(i64::from(d.days_left)),
            ]);
            row
        })
        .collect();
    let contracts = report
        .contracts
        .iter()
        .map(|c| {
            let mut row = c.employee.cells().to_vec();
            row.extend([
                Cell::text(match c.kind {
                    ContractDateKind::ContractEnd => "انتهاء العقد",
                    ContractDateKind::ProbationEnd => "انتهاء فترة التجربة",
                }),
                Cell::Date(c.date.as_naive()),
                Cell::Int(i64::from(c.days_left)),
            ]);
            row
        })
        .collect();
    let employee_columns = || {
        vec![
            column("الرقم الوظيفي", 12.0),
            column("الاسم", 30.0),
            column("القسم", 20.0),
        ]
    };
    let mut document_columns = employee_columns();
    document_columns.extend([
        column("نوع الوثيقة", 16.0),
        column("تاريخ الانتهاء", 12.0),
        column("تاريخ الانتهاء (هجري)", 14.0),
        column("الأيام المتبقية", 10.0),
    ]);
    let mut contract_columns = employee_columns();
    contract_columns.extend([
        column("الحدث", 18.0),
        column("التاريخ", 12.0),
        column("الأيام المتبقية", 10.0),
    ]);
    vec![
        Sheet {
            name: "الوثائق",
            columns: document_columns,
            rows: documents,
        },
        Sheet {
            name: "العقود",
            columns: contract_columns,
            rows: contracts,
        },
    ]
}
