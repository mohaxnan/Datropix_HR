//! Layer 4 `reports` (architecture/module-boundaries.md): the standard HR reports (card T-0129),
//! built only on the public read functions of the modules below it (`people::reporting`,
//! `attendance::report`, `leave::reporting`, `payroll::reporting`, `loans::reporting`,
//! `eos::reporting`, `discipline::reporting`, `people::insights`). Nothing is written except the
//! audit event of an export.
//!
//! Every report:
//! - opens the caller's tenant transaction and checks its own permission `reports.<report>.read`
//!   FIRST; payroll, EOS, loans and discipline also need the module's read permission, and the
//!   employees shown are those covered by BOTH grants (company, legal entity, org unit, team, self);
//! - takes the filters date range / as-of date, legal entity and org unit (with its sub-units);
//! - is served as JSON and as an Excel workbook ([`xlsx`]); every export is audited
//!   (`reports.report.export`: who, which report, the filters, the row count);
//! - never carries identity numbers, IBAN, birth date or mobile;
//! - a file never looks more final than the screen: the screen's warnings stand on its sheets of
//!   figures, in words, and it names the dates really used (T-0195).
//!
//! The salary handover sheet of a payroll run ([`handover`], T-0168) follows the same rules; it is a
//! PDF to print or an Excel workbook, never JSON. The files of the monthly attendance sheet
//! ([`month_sheet`], T-0149), the list of the company's requests ([`all_requests`]) and one request on paper
//! ([`request_print`], both T-0206) carry the permission and the audit event of their module. The download
//! of the employee list ([`employee_list`], T-0210) carries the list's permission and the export's audit
//! event. The list of settlements ([`settlement_list`], T-0290) has the filters and the order of its page, and so has the list of employees and
//! their social insurance ([`insurance_people`], T-0291). The printed summary of one person's file is [`person_summary`] (T-0210).

pub mod all_requests;
pub mod attendance;
pub mod discipline;
pub mod documents;
pub mod employee_list;
pub mod eos;
pub mod handover;
pub mod headcount;
pub mod insurance_people;
pub mod leave;
pub mod loans;
pub mod month_sheet;
pub mod payment_block;
pub mod payroll;
pub mod person_summary;
pub mod request_print;
mod request_words;
pub mod settlement_list;
pub mod xlsx;

use std::collections::BTreeMap;
use std::sync::Arc;

use access::{Caller, DefaultRole, Permission, PermissionDef};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Datelike, Days, NaiveDate, Utc};
use db::{Database, TenantTx};
use kernel::{AppError, CivilDate, Clock, FieldError};
use people::insights::EmployeeScope;
use people::reporting::{RosterEmployee, RosterFilter, intersect};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::xlsx::{Cell, Sheet, column};

pub const HEADCOUNT_READ: Permission = Permission::new("reports.headcount.read");
pub const ATTENDANCE_READ: Permission = Permission::new("reports.attendance.read");
pub const LEAVE_READ: Permission = Permission::new("reports.leave.read");
pub const PAYROLL_READ: Permission = Permission::new("reports.payroll.read");
pub const DOCUMENTS_READ: Permission = Permission::new("reports.documents.read");
pub const EOS_READ: Permission = Permission::new("reports.eos.read");
pub const LOANS_READ: Permission = Permission::new("reports.loans.read");
pub const DISCIPLINE_READ: Permission = Permission::new("reports.discipline.read");

/// An export, in the audit log.
pub const REPORT_EXPORTED: Action = Action::new("reports.report.export");

const HR_AND_MANAGERS: &[DefaultRole] = &[
    DefaultRole::HrAdmin,
    DefaultRole::HrOfficer,
    DefaultRole::Manager,
];
const HR: &[DefaultRole] = &[DefaultRole::HrAdmin, DefaultRole::HrOfficer];

/// Every permission this crate checks, with its default roles (OWNER holds every permission). The
/// descriptions equal the catalog rows of migration 0027.
pub const PERMISSIONS: &[PermissionDef] = &[
    PermissionDef {
        permission: HEADCOUNT_READ,
        description: "View and export the headcount report of the people in scope",
        roles: HR_AND_MANAGERS,
    },
    PermissionDef {
        permission: ATTENDANCE_READ,
        description: "View and export the attendance summary report of the people in scope",
        roles: HR_AND_MANAGERS,
    },
    PermissionDef {
        permission: LEAVE_READ,
        description: "View and export the leave balances and usage report of the people in scope",
        roles: HR_AND_MANAGERS,
    },
    PermissionDef {
        permission: PAYROLL_READ,
        description: "View and export the payroll summary report of a run (also needs payroll.run.read)",
        roles: HR,
    },
    PermissionDef {
        permission: DOCUMENTS_READ,
        description: "View and export the expiring documents and contracts report of the people in scope",
        roles: HR_AND_MANAGERS,
    },
    PermissionDef {
        permission: EOS_READ,
        description: "View and export the end-of-service liability report (also needs eos.settlement.read)",
        roles: HR,
    },
    PermissionDef {
        permission: LOANS_READ,
        description: "View and export the outstanding loans report (also needs loans.loan.read)",
        roles: HR,
    },
    PermissionDef {
        permission: DISCIPLINE_READ,
        description: "View and export the discipline summary report (also needs discipline.violation.read)",
        roles: HR_AND_MANAGERS,
    },
];

/// The reports, as stable English codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReportCode {
    Headcount,
    Attendance,
    Leave,
    Payroll,
    ExpiringDocuments,
    EosLiability,
    Loans,
    Discipline,
}

impl ReportCode {
    pub const ALL: [ReportCode; 8] = [
        ReportCode::Headcount,
        ReportCode::Attendance,
        ReportCode::Leave,
        ReportCode::Payroll,
        ReportCode::ExpiringDocuments,
        ReportCode::EosLiability,
        ReportCode::Loans,
        ReportCode::Discipline,
    ];

    /// The report's own permission.
    pub const fn permission(self) -> Permission {
        match self {
            ReportCode::Headcount => HEADCOUNT_READ,
            ReportCode::Attendance => ATTENDANCE_READ,
            ReportCode::Leave => LEAVE_READ,
            ReportCode::Payroll => PAYROLL_READ,
            ReportCode::ExpiringDocuments => DOCUMENTS_READ,
            ReportCode::EosLiability => EOS_READ,
            ReportCode::Loans => LOANS_READ,
            ReportCode::Discipline => DISCIPLINE_READ,
        }
    }

    /// The module's read permission a sensitive report also needs.
    pub const fn module_permission(self) -> Option<Permission> {
        match self {
            ReportCode::Payroll => Some(::payroll::RUN_READ),
            ReportCode::EosLiability => Some(::eos::SETTLEMENT_READ),
            ReportCode::Loans => Some(::loans::LOAN_READ),
            ReportCode::Discipline => Some(::discipline::VIOLATION_READ),
            _ => None,
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            ReportCode::Headcount => "HEADCOUNT",
            ReportCode::Attendance => "ATTENDANCE",
            ReportCode::Leave => "LEAVE",
            ReportCode::Payroll => "PAYROLL",
            ReportCode::ExpiringDocuments => "EXPIRING_DOCUMENTS",
            ReportCode::EosLiability => "EOS_LIABILITY",
            ReportCode::Loans => "LOANS",
            ReportCode::Discipline => "DISCIPLINE",
        }
    }

    /// The file name prefix and URL segment.
    pub const fn slug(self) -> &'static str {
        match self {
            ReportCode::Headcount => "headcount",
            ReportCode::Attendance => "attendance",
            ReportCode::Leave => "leave",
            ReportCode::Payroll => "payroll",
            ReportCode::ExpiringDocuments => "expiring-documents",
            ReportCode::EosLiability => "eos-liability",
            ReportCode::Loans => "loans",
            ReportCode::Discipline => "discipline",
        }
    }

    /// The Arabic title on the workbook's information sheet.
    pub const fn title_ar(self) -> &'static str {
        match self {
            ReportCode::Headcount => "تقرير أعداد الموظفين",
            ReportCode::Attendance => "تقرير ملخص الحضور",
            ReportCode::Leave => "تقرير أرصدة الإجازات واستخدامها",
            ReportCode::Payroll => "تقرير ملخص مسير الرواتب",
            ReportCode::ExpiringDocuments => "تقرير الوثائق والعقود المنتهية",
            ReportCode::EosLiability => "تقرير التزامات نهاية الخدمة",
            ReportCode::Loans => "تقرير السلف القائمة",
            ReportCode::Discipline => "تقرير ملخص المخالفات والجزاءات",
        }
    }
}

/// The reports the caller may open (the report menu).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ReportCatalog {
    pub items: Vec<ReportCode>,
}

/// The filters of every report; each report reads the ones it documents.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReportFilter {
    pub from: Option<CivilDate>,
    pub to: Option<CivilDate>,
    pub as_of: Option<CivilDate>,
    pub legal_entity_id: Option<Uuid>,
    /// The org unit (department) and every unit below it.
    pub org_unit_id: Option<Uuid>,
    /// Payroll: the run.
    pub run_id: Option<Uuid>,
    /// Expiring documents: days ahead.
    pub within_days: Option<u32>,
}

impl ReportFilter {
    /// The filters as the audit event stores them (ids and dates only; unset ones left out).
    fn audit_json(&self) -> Value {
        let mut out = serde_json::Map::new();
        let mut put = |key: &str, value: Option<String>| {
            if let Some(value) = value {
                out.insert(key.to_owned(), Value::String(value));
            }
        };
        put("from", self.from.map(|d| d.as_naive().to_string()));
        put("to", self.to.map(|d| d.as_naive().to_string()));
        put("as_of", self.as_of.map(|d| d.as_naive().to_string()));
        put(
            "legal_entity_id",
            self.legal_entity_id.map(|i| i.to_string()),
        );
        put("org_unit_id", self.org_unit_id.map(|i| i.to_string()));
        put("run_id", self.run_id.map(|i| i.to_string()));
        put("within_days", self.within_days.map(|d| d.to_string()));
        Value::Object(out)
    }

    /// The filter as the report used it, for the information sheet: the dates it was computed for,
    /// chosen or default, and none that it does not read. The audit event keeps the filter as chosen.
    pub(crate) fn used(
        &self,
        period: Option<(CivilDate, CivilDate)>,
        as_of: Option<CivilDate>,
    ) -> Self {
        ReportFilter {
            from: period.map(|(from, _)| from),
            to: period.map(|(_, to)| to),
            as_of,
            within_days: None,
            ..*self
        }
    }
}

/// An employee as a report row shows him (never an identity number).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ReportEmployee {
    pub id: Uuid,
    pub employee_code: String,
    pub full_name_ar: String,
    pub full_name_en: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub org_unit_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub org_unit_name_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub org_unit_name_en: Option<String>,
}

impl From<&RosterEmployee> for ReportEmployee {
    fn from(employee: &RosterEmployee) -> Self {
        ReportEmployee {
            id: employee.id,
            employee_code: employee.employee_code.clone(),
            full_name_ar: employee.full_name_ar.clone(),
            full_name_en: employee.full_name_en.clone(),
            org_unit_id: employee.org_unit_id,
            org_unit_name_ar: employee.org_unit_name_ar.clone(),
            org_unit_name_en: employee.org_unit_name_en.clone(),
        }
    }
}

impl ReportEmployee {
    /// The leading cells of an employee row: code, Arabic name, department.
    pub(crate) fn cells(&self) -> [Cell; 3] {
        [
            Cell::text(&self.employee_code),
            Cell::text(&self.full_name_ar),
            Cell::opt_text(self.org_unit_name_ar.as_deref()),
        ]
    }
}

/// A count per group (department, position, gender, …). `key` is the group's id or code; null =
/// employees without one (e.g. no department).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct GroupCount {
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub key: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
    pub count: i64,
}

/// A generated workbook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportFile {
    pub file_name: String,
    pub bytes: Vec<u8>,
    pub row_count: usize,
}

/// The `.xlsx` media type.
pub const XLSX_CONTENT_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

/// The module: database and clock. Cheap to clone.
#[derive(Clone)]
pub struct Reports {
    pub database: Database,
    pub clock: Arc<dyn Clock>,
}

/// A workbook to export: the information sheet, then the report's sheets, each under `notes`.
pub(crate) struct Book {
    pub info: Sheet,
    pub notes: Vec<String>,
    pub sheets: Vec<Sheet>,
}

/// The figures of a report without its information sheet.
pub(crate) struct Figures {
    /// [`ReportFilter::used`].
    pub used: ReportFilter,
    /// What the screen warns of, above the figures and on the information sheet.
    pub notes: Vec<String>,
    pub sheets: Vec<Sheet>,
}

/// What a report works with after the permission checks.
pub(crate) struct Opened {
    pub tx: TenantTx,
    pub scope: EmployeeScope,
    pub today: NaiveDate,
}

impl Reports {
    pub fn new(database: Database, clock: Arc<dyn Clock>) -> Self {
        Reports { database, clock }
    }

    pub fn now(&self) -> DateTime<Utc> {
        self.clock.now()
    }

    /// Today in Saudi Arabia (UTC+03:00 all year).
    pub fn today(&self) -> NaiveDate {
        (self.now() + chrono::Duration::hours(3)).date_naive()
    }

    /// The caller's tenant transaction after the permission checks of `report`, with the employees
    /// both grants cover.
    pub(crate) async fn open(
        &self,
        caller: &Caller<'_>,
        report: ReportCode,
    ) -> Result<Opened, AppError> {
        let mut tx = self.database.begin_tenant(&caller.principal.tenant).await?;
        let grants = caller.grants(&mut tx, report.permission()).await?;
        let mut scope = people::insights::scope_of(&mut tx, &caller.principal, &grants).await?;
        if let Some(permission) = report.module_permission() {
            let module_grants = caller.grants(&mut tx, permission).await?;
            let module_scope =
                people::insights::scope_of(&mut tx, &caller.principal, &module_grants).await?;
            scope = intersect(&scope, &module_scope);
        }
        Ok(Opened {
            tx,
            scope,
            today: self.today(),
        })
    }

    /// Renders `figures` (after an information sheet), audits the export and commits.
    pub(crate) async fn export(
        &self,
        mut opened: Opened,
        caller: &Caller<'_>,
        meta: &RequestMeta,
        report: ReportCode,
        filter: &ReportFilter,
        Figures {
            used,
            notes,
            sheets,
        }: Figures,
    ) -> Result<ReportFile, AppError> {
        let mut about = filter_rows(&mut opened, filter).await?;
        about.extend(notes.iter().map(|note| warning_row(note)));
        let book = Book {
            info: info_sheet(report, &used, about, opened.today),
            notes,
            sheets,
        };
        self.export_book(opened, caller, meta, report, filter, book)
            .await
    }

    /// [`Self::export`] with the report's own information sheet (the payroll report also names the
    /// month of its run, T-0168).
    pub(crate) async fn export_book(
        &self,
        opened: Opened,
        caller: &Caller<'_>,
        meta: &RequestMeta,
        report: ReportCode,
        filter: &ReportFilter,
        Book {
            info,
            notes,
            sheets,
        }: Book,
    ) -> Result<ReportFile, AppError> {
        let Opened { mut tx, today, .. } = opened;
        let row_count: usize = sheets.iter().map(|sheet| sheet.rows.len()).sum();
        let bytes = xlsx::render_book(&info, &notes, &sheets)?;
        audit::record(
            &mut tx,
            &Actor::from_principal(&caller.principal),
            meta,
            AuditEvent {
                action: REPORT_EXPORTED,
                entity_type: "report",
                entity_id: None,
                before: None,
                after: Some(json!({
                    "report": report.code(),
                    "format": "XLSX",
                    "filters": filter.audit_json(),
                    "row_count": row_count,
                })),
            },
        )
        .await?;
        tx.commit().await?;
        Ok(ReportFile {
            file_name: format!("{}-{}.xlsx", report.slug(), today),
            bytes,
            row_count,
        })
    }
}

/// The reports the caller holds the permissions of; 403 FORBIDDEN when there is none (deny by
/// default, like every other endpoint).
pub async fn catalog(reports: &Reports, caller: &Caller<'_>) -> Result<ReportCatalog, AppError> {
    let mut tx = reports
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let mut items = Vec::new();
    for report in ReportCode::ALL {
        let mut held = !caller
            .access
            .grants(&mut tx, &caller.principal, report.permission())
            .await?
            .is_empty();
        if held && let Some(permission) = report.module_permission() {
            held = !caller
                .access
                .grants(&mut tx, &caller.principal, permission)
                .await?
                .is_empty();
        }
        if held {
            items.push(report);
        }
    }
    tx.commit().await?;
    if items.is_empty() {
        tracing::info!("access denied: no report permission held");
        return Err(access::AccessDenied.into());
    }
    Ok(ReportCatalog { items })
}

/// The label of a legal entity in every workbook (specs/ux/README.md, glossary).
pub(crate) const ENTITY_LABEL: &str = "الكيان النظامي";

/// The legal entity and the department of the filter by name, never by id (T-0191). The value is
/// empty, the same for each, when the id is unknown, is another company's, or names something the
/// reader reaches nobody in.
async fn filter_rows(
    opened: &mut Opened,
    filter: &ReportFilter,
) -> Result<Vec<Vec<Cell>>, AppError> {
    let entity = if let Some(id) = filter.legal_entity_id {
        if people::reporting::reaches_entity(&mut opened.tx, &opened.scope, id).await? {
            let names = tenancy::legal_entities::names(&mut opened.tx).await?;
            let name = names.into_iter().find(|(entity, _, _)| *entity == id);
            Cell::opt_text(name.as_ref().map(|(_, ar, _)| ar.as_str()))
        } else {
            Cell::Empty
        }
    } else {
        Cell::text("جميع الكيانات ضمن صلاحيتك")
    };
    let mut rows = vec![vec![Cell::text(ENTITY_LABEL), entity]];
    if let Some(unit) = filter.org_unit_id {
        rows.push(unit_row(opened, unit).await?);
    }
    Ok(rows)
}

/// The department of the filter by name; empty as in [`filter_rows`].
pub(crate) async fn unit_row(opened: &mut Opened, unit: Uuid) -> Result<Vec<Cell>, AppError> {
    let name = if people::reporting::reaches_unit(&mut opened.tx, &opened.scope, unit).await? {
        people::reporting::org_unit_name(&mut opened.tx, unit).await?
    } else {
        None
    };
    Ok(vec![
        Cell::text("الإدارة والإدارات التابعة لها"),
        Cell::opt_text(name.as_ref().map(|(ar, _)| ar.as_str())),
    ])
}

/// A warning of the screen on the information sheet.
pub(crate) fn warning_row(text: &str) -> Vec<Cell> {
    vec![Cell::text("تنبيه"), Cell::text(text)]
}

/// The first sheet of every workbook: what the report is and how it was filtered. `about` names the
/// entity, department or run of the filter; `filter` is the one really used.
pub(crate) fn info_sheet(
    report: ReportCode,
    filter: &ReportFilter,
    about: Vec<Vec<Cell>>,
    today: NaiveDate,
) -> Sheet {
    let mut rows = vec![
        vec![Cell::text("التقرير"), Cell::text(report.title_ar())],
        vec![Cell::text("تاريخ الإعداد"), Cell::Date(today)],
    ];
    let mut date = |label: &str, value: Option<CivilDate>| {
        if let Some(value) = value {
            rows.push(vec![Cell::text(label), Cell::Date(value.as_naive())]);
        }
    };
    date("من تاريخ", filter.from);
    date("إلى تاريخ", filter.to);
    date("في تاريخ", filter.as_of);
    rows.extend(about);
    if let Some(days) = filter.within_days {
        rows.push(vec![Cell::text("خلال (أيام)"), Cell::Int(i64::from(days))]);
    }
    rows.push(vec![
        Cell::text("ملاحظة"),
        Cell::text("المبالغ بالريال السعودي. لا يتضمن التقرير أرقام الهوية أو الآيبان."),
    ]);
    Sheet {
        name: "معلومات التقرير",
        columns: vec![column("البند", 28.0), column("القيمة", 60.0)],
        rows,
    }
}

/// A date range from the filter: `default` when both ends are unset; 422 when from > to or the
/// range is longer than `max_days`.
pub(crate) fn range(
    filter: &ReportFilter,
    default: (NaiveDate, NaiveDate),
    max_days: i64,
) -> Result<(NaiveDate, NaiveDate), AppError> {
    let from = filter.from.map_or(default.0, |d| d.as_naive());
    let to = filter.to.map_or(default.1, |d| d.as_naive());
    if from > to {
        return Err(invalid("from", "AFTER_TO"));
    }
    if (to - from).num_days() + 1 > max_days {
        return Err(invalid("to", "RANGE_TOO_LONG"));
    }
    Ok((from, to))
}

/// The employees of the report (in scope, matching the filters), employed in `from..=to`.
pub(crate) async fn roster(
    opened: &mut Opened,
    filter: &ReportFilter,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<RosterEmployee>, AppError> {
    people::reporting::roster(
        &mut opened.tx,
        &opened.scope,
        &RosterFilter {
            from,
            to,
            legal_entity_id: filter.legal_entity_id,
            org_unit_id: filter.org_unit_id,
        },
    )
    .await
}

/// The first day of the month `months_back` months before `day`'s month.
pub(crate) fn month_start(day: NaiveDate, months_back: u32) -> NaiveDate {
    let first = day.with_day0(0).unwrap_or(day);
    first
        .checked_sub_months(chrono::Months::new(months_back))
        .unwrap_or(first)
}

pub(crate) fn add_days(day: NaiveDate, days: u64) -> NaiveDate {
    day.checked_add_days(Days::new(days)).unwrap_or(day)
}

/// Counts `items` by key, largest group first, then by key.
pub(crate) fn group_counts<'a, I>(items: I) -> Vec<GroupCount>
where
    I: IntoIterator<Item = (Option<String>, Option<&'a str>, Option<&'a str>)>,
{
    let mut map: BTreeMap<Option<String>, (Option<String>, Option<String>, i64)> = BTreeMap::new();
    for (key, ar, en) in items {
        let entry = map
            .entry(key)
            .or_insert_with(|| (ar.map(str::to_owned), en.map(str::to_owned), 0));
        entry.2 += 1;
    }
    let mut out: Vec<GroupCount> = map
        .into_iter()
        .map(|(key, (name_ar, name_en, count))| GroupCount {
            key,
            name_ar,
            name_en,
            count,
        })
        .collect();
    out.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.key.cmp(&b.key)));
    out
}

pub(crate) fn invalid(field: &str, code: &str) -> AppError {
    AppError::validation(vec![FieldError {
        field: field.to_owned(),
        code: code.to_owned(),
    }])
}

pub(crate) fn count(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn permissions_are_well_formed() {
        let registry = access::Registry::new(&[PERMISSIONS]);
        assert_eq!(registry.problems(), Vec::<String>::new());
        assert!(
            PERMISSIONS
                .iter()
                .all(|def| def.permission.module() == "reports")
        );
        // One permission per report, in report order.
        let codes: Vec<_> = ReportCode::ALL.iter().map(|r| r.permission()).collect();
        let declared: Vec<_> = PERMISSIONS.iter().map(|d| d.permission).collect();
        assert_eq!(codes, declared);
    }

    #[test]
    fn sensitive_reports_need_the_module_permission_and_no_manager() {
        for report in ReportCode::ALL {
            let def = PERMISSIONS
                .iter()
                .find(|d| d.permission == report.permission())
                .unwrap();
            match report {
                ReportCode::Payroll | ReportCode::EosLiability | ReportCode::Loans => {
                    assert!(report.module_permission().is_some());
                    assert!(!def.roles.contains(&DefaultRole::Manager));
                    assert!(!def.roles.contains(&DefaultRole::Employee));
                }
                ReportCode::Discipline => assert!(report.module_permission().is_some()),
                _ => assert!(report.module_permission().is_none()),
            }
            assert!(!def.roles.contains(&DefaultRole::Employee));
        }
    }

    #[test]
    fn ranges() {
        let default = (date(2026, 1, 1), date(2026, 12, 12));
        let none = ReportFilter::default();
        assert_eq!(range(&none, default, 366).unwrap(), default);
        let filter = ReportFilter {
            from: Some(CivilDate::from_naive(date(2026, 3, 1))),
            to: Some(CivilDate::from_naive(date(2026, 3, 31))),
            ..ReportFilter::default()
        };
        assert_eq!(
            range(&filter, default, 31).unwrap(),
            (date(2026, 3, 1), date(2026, 3, 31))
        );
        assert!(range(&filter, default, 30).is_err());
        let reversed = ReportFilter {
            from: Some(CivilDate::from_naive(date(2026, 4, 1))),
            to: Some(CivilDate::from_naive(date(2026, 3, 31))),
            ..ReportFilter::default()
        };
        assert!(range(&reversed, default, 366).is_err());
        // Only one end given: the other is the default.
        let from_only = ReportFilter {
            from: Some(CivilDate::from_naive(date(2026, 6, 1))),
            ..ReportFilter::default()
        };
        assert_eq!(
            range(&from_only, default, 366).unwrap(),
            (date(2026, 6, 1), date(2026, 12, 12))
        );
    }

    #[test]
    fn months_back() {
        assert_eq!(month_start(date(2026, 12, 12), 0), date(2026, 12, 1));
        assert_eq!(month_start(date(2026, 12, 12), 11), date(2026, 1, 1));
        assert_eq!(month_start(date(2026, 3, 31), 1), date(2026, 2, 1));
    }

    #[test]
    fn groups_are_counted_largest_first() {
        let groups = group_counts(vec![
            (Some("b".to_owned()), Some("ب"), Some("B")),
            (Some("a".to_owned()), Some("أ"), Some("A")),
            (Some("b".to_owned()), Some("ب"), Some("B")),
            (None, None, None),
            (Some("a".to_owned()), Some("أ"), Some("A")),
        ]);
        let keys: Vec<_> = groups.iter().map(|g| (g.key.clone(), g.count)).collect();
        assert_eq!(
            keys,
            vec![
                (Some("a".to_owned()), 2),
                (Some("b".to_owned()), 2),
                (None, 1)
            ]
        );
        assert_eq!(groups[0].name_ar.as_deref(), Some("أ"));
    }

    #[test]
    fn audit_filters_hold_only_ids_and_dates() {
        let filter = ReportFilter {
            from: Some(CivilDate::from_naive(date(2026, 1, 1))),
            org_unit_id: Some(Uuid::nil()),
            within_days: Some(30),
            ..ReportFilter::default()
        };
        assert_eq!(
            filter.audit_json(),
            json!({"from": "2026-01-01", "org_unit_id": Uuid::nil().to_string(), "within_days": "30"})
        );
        assert_eq!(ReportFilter::default().audit_json(), json!({}));
    }

    #[test]
    fn codes_and_slugs_are_stable() {
        for report in ReportCode::ALL {
            let wire = serde_json::to_value(report).unwrap();
            assert_eq!(wire, json!(report.code()));
            assert!(
                report
                    .slug()
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c == '-')
            );
        }
    }
}
