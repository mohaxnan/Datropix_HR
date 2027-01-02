//! Payroll summary of one run (card T-0129): totals by pay component, GOSI shares, gross /
//! deductions / net per department and per employee, from the run's stored payslips (never
//! recalculated). Needs `reports.payroll.read` AND `payroll.run.read`; only payslips of employees
//! covered by both grants are counted, so a narrower scope sees partial totals of its own people.

use std::collections::{BTreeMap, BTreeSet};

use access::Caller;
use audit::RequestMeta;
use kernel::{AppError, Money};
use payroll::calc::{LineKind, PayLine};
use payroll::payslip_pdf::{PayslipLanguage, month_name};
use payroll::payslips::Payslip;
use payroll::runs::RunStatus;
use serde::Serialize;
use uuid::Uuid;

use crate::xlsx::{Cell, Sheet, column};
use crate::{
    Book, ENTITY_LABEL, Opened, ReportCode, ReportEmployee, ReportFile, ReportFilter, Reports,
    count, info_sheet, invalid, roster, unit_row, warning_row,
};

pub const GOSI_EMPLOYEE: &str = "GOSI_EMPLOYEE";
pub const GOSI_EMPLOYER: &str = "GOSI_EMPLOYER";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollAmounts {
    pub employee_count: i64,
    pub gross: Money,
    pub deductions: Money,
    pub net: Money,
    /// GOSI employee share (part of the deductions).
    pub gosi_employee: Money,
    /// GOSI employer share (paid on top, not part of gross or net).
    pub gosi_employer: Money,
}

/// One pay component (payslip line code) over the payslips counted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ComponentTotal {
    pub code: String,
    /// The printed name of the code: free name of an entry, system line, company component (newest
    /// name), entry type, else the code made readable. Always sent. Two codes may carry the same name.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub name_ar: String,
    /// As `name_ar`, in English. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub name_en: String,
    pub kind: LineKind,
    pub amount: Money,
    /// Payslips with this line.
    pub employee_count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollDepartmentTotal {
    /// Null: employees without a department.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub org_unit_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
    pub amounts: PayrollAmounts,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollRow {
    pub employee: ReportEmployee,
    pub gross: Money,
    pub deductions: Money,
    pub net: Money,
    pub gosi_employee: Money,
    pub gosi_employer: Money,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollReport {
    pub run_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
    pub status: RunStatus,
    pub legal_entity_id: Uuid,
    pub legal_entity_name_ar: String,
    pub legal_entity_name_en: String,
    /// The payslips counted (in scope and in the department filter).
    pub totals: PayrollAmounts,
    /// Largest amount first.
    pub by_component: Vec<ComponentTotal>,
    pub by_org_unit: Vec<PayrollDepartmentTotal>,
    /// By employee code.
    pub items: Vec<PayrollRow>,
}

/// Needs `reports.payroll.read` and `payroll.run.read`. `run_id` is required (422 REQUIRED); 404
/// unknown run. `org_unit_id` narrows to a department; the legal entity is the run's.
pub async fn get(
    reports: &Reports,
    caller: &Caller<'_>,
    filter: &ReportFilter,
) -> Result<PayrollReport, AppError> {
    let mut opened = reports.open(caller, ReportCode::Payroll).await?;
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
    let mut opened = reports.open(caller, ReportCode::Payroll).await?;
    let report = build(&mut opened, filter).await?;
    let info = info_sheet(
        ReportCode::Payroll,
        &filter.used(None, None),
        about(&mut opened, filter, &report).await?,
        opened.today,
    );
    let book = Book {
        info,
        notes: notes(report.status),
        sheets: sheets(&report),
    };
    reports
        .export_book(opened, caller, meta, ReportCode::Payroll, filter, book)
        .await
}

/// What the report is about, by name (T-0168): month, legal entity, department, then how far the run is.
async fn about(
    opened: &mut Opened,
    filter: &ReportFilter,
    report: &PayrollReport,
) -> Result<Vec<Vec<Cell>>, AppError> {
    let mut rows = vec![
        vec![
            Cell::text("الشهر"),
            Cell::text(month_name(&report.month, PayslipLanguage::Ar)),
        ],
        vec![
            Cell::text(ENTITY_LABEL),
            Cell::text(&report.legal_entity_name_ar),
        ],
    ];
    if let Some(unit) = filter.org_unit_id {
        rows.push(unit_row(opened, unit).await?);
    }
    rows.push(vec![
        Cell::text(STATUS_LABEL),
        Cell::text(status_label(report.status)),
    ]);
    if can_change(report.status) {
        rows.push(warning_row(PROVISIONAL));
    }
    Ok(rows)
}

const STATUS_LABEL: &str = "حالة المسير";
const PROVISIONAL: &str = "هذا المسير لم يُعتمد بعد، والأرقام قد تتغير.";

/// The words of the report screen.
fn status_label(status: RunStatus) -> &'static str {
    match status {
        RunStatus::Draft => "مسودة",
        RunStatus::Calculated => "محسوب",
        RunStatus::Reviewed => "بانتظار الموافقة",
        RunStatus::Approved => "معتمد",
        RunStatus::Locked => "مقفل",
        RunStatus::Skipped => "متخطى",
    }
}

fn can_change(status: RunStatus) -> bool {
    !matches!(
        status,
        RunStatus::Approved | RunStatus::Locked | RunStatus::Skipped
    )
}

/// Above the figures of every sheet (T-0195): a copied sheet still says what it is worth.
fn notes(status: RunStatus) -> Vec<String> {
    let mut notes = vec![format!("{STATUS_LABEL}: {}", status_label(status))];
    if can_change(status) {
        notes.push(PROVISIONAL.to_owned());
    }
    notes
}

async fn build(opened: &mut Opened, filter: &ReportFilter) -> Result<PayrollReport, AppError> {
    let run_id = filter.run_id.ok_or_else(|| invalid("run_id", "REQUIRED"))?;
    let (run, payslips) = payroll::reporting::run_with_payslips(&mut opened.tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    // The run fixes the legal entity; employees moved since then still count with their payslip.
    let employees = roster(
        opened,
        &ReportFilter {
            legal_entity_id: None,
            ..*filter
        },
        run.period_start.as_naive(),
        run.period_end.as_naive(),
    )
    .await?;
    let (name_ar, name_en) = tenancy::legal_entities::names(&mut opened.tx)
        .await?
        .into_iter()
        .find(|(id, _, _)| *id == run.legal_entity_id)
        .map(|(_, ar, en)| (ar, en))
        .unwrap_or_default();
    let people: BTreeMap<Uuid, ReportEmployee> = employees
        .iter()
        .map(|e| (e.id, ReportEmployee::from(e)))
        .collect();
    let counted: Vec<(&ReportEmployee, &Payslip)> = payslips
        .iter()
        .filter_map(|p| people.get(&p.employee_id).map(|e| (e, p)))
        .collect();
    let mut by_component = components(counted.iter().map(|(_, p)| *p));
    let codes: BTreeSet<&str> = by_component.iter().map(|c| c.code.as_str()).collect();
    let codes: Vec<String> = codes.into_iter().map(str::to_owned).collect();
    // Of the whole run: the names of a month do not depend on whom the reader may see.
    let words = payroll::payslips::words_of(&payslips);
    let labels = payroll::reporting::component_labels(&mut opened.tx, &codes, words).await?;
    let frozen = payroll::payslips::column_names(&payslips);
    // A free name is already there: the one frozen on the payslips (T-0180).
    for component in by_component.iter_mut().filter(|c| c.name_ar.is_empty()) {
        if let Some(name) = frozen.get(&component.code) {
            component.name_ar.clone_from(&name.name_ar);
            component.name_en.clone_from(&name.name_en);
        } else if let Some(label) = labels.get(&component.code) {
            component.name_ar.clone_from(&label.name_ar);
            component.name_en.clone_from(&label.name_en);
        }
    }
    Ok(PayrollReport {
        run_id: run.id,
        month: run.month,
        status: run.status,
        legal_entity_id: run.legal_entity_id,
        legal_entity_name_ar: name_ar,
        legal_entity_name_en: name_en,
        totals: amounts(counted.iter().map(|(_, p)| *p)),
        by_component,
        by_org_unit: departments(&counted),
        items: counted
            .iter()
            .map(|(employee, payslip)| PayrollRow {
                employee: (*employee).clone(),
                gross: payslip.gross_amount,
                deductions: payslip.deduction_amount,
                net: payslip.net_amount,
                gosi_employee: Money::from_halalas(line_sum(&payslip.lines, GOSI_EMPLOYEE)),
                gosi_employer: Money::from_halalas(line_sum(&payslip.lines, GOSI_EMPLOYER)),
            })
            .collect(),
    })
}

fn line_sum(lines: &[PayLine], code: &str) -> i64 {
    lines
        .iter()
        .filter(|l| l.code == code)
        .map(|l| l.amount)
        .sum()
}

pub(crate) fn amounts<'a>(payslips: impl Iterator<Item = &'a Payslip>) -> PayrollAmounts {
    let (mut n, mut gross, mut deductions, mut net, mut gosi_e, mut gosi_r) = (0, 0, 0, 0, 0, 0);
    for payslip in payslips {
        n += 1;
        gross += payslip.gross_amount.halalas();
        deductions += payslip.deduction_amount.halalas();
        net += payslip.net_amount.halalas();
        gosi_e += line_sum(&payslip.lines, GOSI_EMPLOYEE);
        gosi_r += line_sum(&payslip.lines, GOSI_EMPLOYER);
    }
    PayrollAmounts {
        employee_count: n,
        gross: Money::from_halalas(gross),
        deductions: Money::from_halalas(deductions),
        net: Money::from_halalas(net),
        gosi_employee: Money::from_halalas(gosi_e),
        gosi_employer: Money::from_halalas(gosi_r),
    }
}

/// One line code while it is summed, with the free name its lines carry.
struct ComponentSum {
    kind: LineKind,
    name_ar: String,
    name_en: Option<String>,
    amount: i64,
    employees: BTreeSet<Uuid>,
}

impl ComponentSum {
    fn new(line: &PayLine) -> Self {
        let own = |name: &Option<String>| name.clone().filter(|_| !line.is_of_another_month());
        ComponentSum {
            kind: line.kind,
            // A line that pays an earlier month is named after it (T-0203), the sum over all of them is not.
            name_ar: own(&line.name_ar).unwrap_or_default(),
            name_en: own(&line.name_en),
            amount: 0,
            employees: BTreeSet::new(),
        }
    }
}

pub(crate) fn components<'a>(payslips: impl Iterator<Item = &'a Payslip>) -> Vec<ComponentTotal> {
    let mut map: BTreeMap<(String, &'static str), ComponentSum> = BTreeMap::new();
    for payslip in payslips {
        for line in &payslip.lines {
            let kind_key = match line.kind {
                LineKind::Earning => "EARNING",
                LineKind::Deduction => "DEDUCTION",
                LineKind::Employer => "EMPLOYER",
            };
            let sum = map
                .entry((line.code.clone(), kind_key))
                .or_insert_with(|| ComponentSum::new(line));
            sum.amount += line.amount;
            sum.employees.insert(payslip.employee_id);
        }
    }
    let mut out: Vec<ComponentTotal> = map
        .into_iter()
        .map(|((code, _), sum)| ComponentTotal {
            code,
            // Empty without a free name: the caller (`build`) reads the name from the database.
            name_en: sum.name_en.unwrap_or_else(|| sum.name_ar.clone()),
            name_ar: sum.name_ar,
            kind: sum.kind,
            amount: Money::from_halalas(sum.amount),
            employee_count: count(sum.employees.len()),
        })
        .collect();
    out.sort_by(|a, b| {
        b.amount
            .halalas()
            .cmp(&a.amount.halalas())
            .then_with(|| a.code.cmp(&b.code))
    });
    out
}

/// (Arabic name, English name, payslips) of one department.
type Department<'a> = (Option<String>, Option<String>, Vec<&'a Payslip>);

fn departments(counted: &[(&ReportEmployee, &Payslip)]) -> Vec<PayrollDepartmentTotal> {
    let mut groups: BTreeMap<Option<Uuid>, Department<'_>> = BTreeMap::new();
    for (employee, payslip) in counted {
        groups
            .entry(employee.org_unit_id)
            .or_insert_with(|| {
                (
                    employee.org_unit_name_ar.clone(),
                    employee.org_unit_name_en.clone(),
                    Vec::new(),
                )
            })
            .2
            .push(payslip);
    }
    let mut out: Vec<PayrollDepartmentTotal> = groups
        .into_iter()
        .map(
            |(org_unit_id, (name_ar, name_en, payslips))| PayrollDepartmentTotal {
                org_unit_id,
                name_ar,
                name_en,
                amounts: amounts(payslips.into_iter()),
            },
        )
        .collect();
    out.sort_by(|a, b| {
        b.amounts
            .net
            .halalas()
            .cmp(&a.amounts.net.halalas())
            .then_with(|| a.org_unit_id.cmp(&b.org_unit_id))
    });
    out
}

fn amount_cells(a: &PayrollAmounts) -> [Cell; 6] {
    [
        Cell::Int(a.employee_count),
        Cell::Money(a.gross.halalas()),
        Cell::Money(a.deductions.halalas()),
        Cell::Money(a.net.halalas()),
        Cell::Money(a.gosi_employee.halalas()),
        Cell::Money(a.gosi_employer.halalas()),
    ]
}

/// The Arabic name of a component row. Two codes with the same name stay two rows, told apart by
/// the code in brackets. The code of a free name says nothing to a reader: its row keeps the bare
/// name, and the kind or the other row's code tells them apart (free names are unique per kind).
fn component_label(component: &ComponentTotal, all: &[ComponentTotal]) -> String {
    if payroll::entry_names::is_remembered(&component.code) {
        return component.name_ar.clone();
    }
    let shared = all
        .iter()
        .any(|other| other.code != component.code && other.name_ar == component.name_ar);
    if shared {
        format!("{} ({})", component.name_ar, component.code)
    } else {
        component.name_ar.clone()
    }
}

fn sheets(report: &PayrollReport) -> Vec<Sheet> {
    let amount_columns = || {
        vec![
            column("عدد الموظفين", 10.0),
            column("الإجمالي", 14.0),
            column("الخصومات", 14.0),
            column("الصافي", 14.0),
            column("التأمينات (حصة الموظف)", 14.0),
            column("التأمينات (حصة الشركة)", 14.0),
        ]
    };
    let mut summary_columns = vec![column("الشهر", 10.0), column(ENTITY_LABEL, 25.0)];
    summary_columns.extend(amount_columns());
    let mut summary_row = vec![
        Cell::text(&report.month),
        Cell::text(&report.legal_entity_name_ar),
    ];
    summary_row.extend(amount_cells(&report.totals));
    let components = report
        .by_component
        .iter()
        .map(|c| {
            vec![
                Cell::text(component_label(c, &report.by_component)),
                Cell::text(match c.kind {
                    LineKind::Earning => "استحقاق",
                    LineKind::Deduction => "خصم",
                    LineKind::Employer => "على الشركة",
                }),
                Cell::Money(c.amount.halalas()),
                Cell::Int(c.employee_count),
            ]
        })
        .collect();
    let mut department_columns = vec![column("الإدارة", 25.0)];
    department_columns.extend(amount_columns());
    let departments = report
        .by_org_unit
        .iter()
        .map(|d| {
            let mut row = vec![Cell::text(d.name_ar.as_deref().unwrap_or("غير محدد"))];
            row.extend(amount_cells(&d.amounts));
            row
        })
        .collect();
    let employees = report
        .items
        .iter()
        .map(|item| {
            let mut row = item.employee.cells().to_vec();
            row.extend([
                Cell::Money(item.gross.halalas()),
                Cell::Money(item.deductions.halalas()),
                Cell::Money(item.net.halalas()),
                Cell::Money(item.gosi_employee.halalas()),
                Cell::Money(item.gosi_employer.halalas()),
            ]);
            row
        })
        .collect();
    vec![
        Sheet {
            name: "الملخص",
            columns: summary_columns,
            rows: vec![summary_row],
        },
        Sheet {
            name: "حسب البند",
            columns: vec![
                column("البند", 34.0),
                column("النوع", 12.0),
                column("المبلغ", 14.0),
                column("عدد الموظفين", 10.0),
            ],
            rows: components,
        },
        Sheet {
            name: "حسب الإدارة",
            columns: department_columns,
            rows: departments,
        },
        Sheet {
            name: "الموظفون",
            columns: vec![
                column("الرقم الوظيفي", 12.0),
                column("الاسم", 30.0),
                column("الإدارة", 20.0),
                column("الإجمالي", 14.0),
                column("الخصومات", 14.0),
                column("الصافي", 14.0),
                column("التأمينات (حصة الموظف)", 14.0),
                column("التأمينات (حصة الشركة)", 14.0),
            ],
            rows: employees,
        },
    ]
}

#[cfg(test)]
mod tests {
    use payroll::payslips::PayslipFacts;

    use super::*;

    fn line(code: &str, kind: LineKind, amount: i64) -> PayLine {
        PayLine {
            code: code.into(),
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

    fn payslip(n: u128, gross: i64, lines: Vec<PayLine>) -> Payslip {
        let deductions: i64 = lines
            .iter()
            .filter(|l| l.kind == LineKind::Deduction)
            .map(|l| l.amount)
            .sum();
        Payslip {
            work_days: payroll::work_days::work_days(30, 30, true, &[], None, Default::default()),
            id: Uuid::from_u128(n + 1000),
            run_id: Uuid::nil(),
            employee_id: Uuid::from_u128(n),
            employee_code: format!("E{n}"),
            gosi_regime: None,
            days_in_period: 31,
            employed_days: 31,
            gross_amount: Money::from_halalas(gross),
            deduction_amount: Money::from_halalas(deductions),
            net_amount: Money::from_halalas(gross - deductions),
            employer_contribution: Money::from_halalas(0),
            lines,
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
                carried_forward: vec![],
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

    /// T-0195: the figures say how final they are, as the screen does.
    #[test]
    fn only_an_approved_or_locked_run_has_no_warning() {
        for status in [RunStatus::Draft, RunStatus::Calculated, RunStatus::Reviewed] {
            assert_eq!(notes(status).last().map(String::as_str), Some(PROVISIONAL));
        }
        assert_eq!(notes(RunStatus::Approved), ["حالة المسير: معتمد"]);
        assert_eq!(notes(RunStatus::Locked), ["حالة المسير: مقفل"]);
    }

    /// T-0168: names instead of codes; the code only where two codes share a name.
    #[test]
    fn components_are_named_and_the_same_name_twice_shows_the_code() {
        let total = |code: &str, name_ar: &str, kind| ComponentTotal {
            code: code.into(),
            name_ar: name_ar.into(),
            name_en: code.to_lowercase(),
            kind,
            amount: Money::from_halalas(100),
            employee_count: 1,
        };
        let all = [
            total("PHONE", "بدل الهاتف", LineKind::Earning),
            total("PHONE_2", "بدل الهاتف", LineKind::Earning),
            total("BONUS", "مكافأة", LineKind::Earning),
            total("BONUS", "مكافأة", LineKind::Deduction),
        ];
        let labels: Vec<String> = all.iter().map(|c| component_label(c, &all)).collect();
        assert_eq!(
            labels,
            [
                "بدل الهاتف (PHONE)",
                "بدل الهاتف (PHONE_2)",
                "مكافأة",
                "مكافأة"
            ]
        );
    }

    /// T-0180: free names come from the payslip lines, stay apart, and no row shows their code.
    #[test]
    fn free_names_are_rows_of_their_own() {
        let named = |code: &str, ar: &str, en: Option<&str>, kind, amount| PayLine {
            name_ar: Some(ar.to_owned()),
            name_en: en.map(str::to_owned),
            ..line(code, kind, amount)
        };
        let slips = [
            payslip(
                1,
                1_000,
                vec![
                    line("PHONE", LineKind::Earning, 1_000),
                    named(
                        "NAME_A",
                        "عجز الصندوق",
                        Some("Till shortage"),
                        LineKind::Deduction,
                        30,
                    ),
                    named("NAME_B", "كسر زجاج", None, LineKind::Deduction, 20),
                ],
            ),
            payslip(
                2,
                500,
                vec![
                    named("NAME_C", "بدل الهاتف", None, LineKind::Earning, 500),
                    named(
                        "NAME_A",
                        "عجز الصندوق",
                        Some("Till shortage"),
                        LineKind::Deduction,
                        5,
                    ),
                ],
            ),
        ];
        let mut all = components(slips.iter());
        let row = |code: &str| all.iter().find(|c| c.code == code).unwrap();
        assert_eq!(row("NAME_A").amount.halalas(), 35);
        assert_eq!(row("NAME_A").employee_count, 2);
        assert_eq!(row("NAME_A").name_en, "Till shortage");
        assert_eq!(row("NAME_B").amount.halalas(), 20);
        assert_eq!(row("NAME_B").name_en, "كسر زجاج");
        assert_eq!(row("PHONE").name_ar, "", "named from the database");
        for component in &mut all {
            if component.code == "PHONE" {
                component.name_ar = "بدل الهاتف".into();
            }
        }
        let mut labels: Vec<String> = all.iter().map(|c| component_label(c, &all)).collect();
        labels.sort();
        assert_eq!(
            labels,
            [
                "بدل الهاتف",
                "بدل الهاتف (PHONE)",
                "عجز الصندوق",
                "كسر زجاج"
            ]
        );
    }

    #[test]
    fn totals_and_components_stay_in_halalas() {
        let slips = [
            payslip(
                1,
                1_000_000,
                vec![
                    line("BASIC", LineKind::Earning, 800_000),
                    line("HOUSING", LineKind::Earning, 200_000),
                    line(GOSI_EMPLOYEE, LineKind::Deduction, 97_500),
                    line(GOSI_EMPLOYER, LineKind::Employer, 117_500),
                ],
            ),
            payslip(
                2,
                500_001,
                vec![
                    line("BASIC", LineKind::Earning, 500_001),
                    line(GOSI_EMPLOYER, LineKind::Employer, 10_000),
                ],
            ),
        ];
        let totals = amounts(slips.iter());
        assert_eq!(totals.employee_count, 2);
        assert_eq!(totals.gross.halalas(), 1_500_001);
        assert_eq!(totals.deductions.halalas(), 97_500);
        assert_eq!(totals.net.halalas(), 1_402_501);
        assert_eq!(totals.gosi_employee.halalas(), 97_500);
        assert_eq!(totals.gosi_employer.halalas(), 127_500);
        let by = components(slips.iter());
        assert_eq!(by[0].code, "BASIC");
        assert_eq!(by[0].amount.halalas(), 1_300_001);
        assert_eq!(by[0].employee_count, 2);
        assert!(by.iter().any(|c| c.code == GOSI_EMPLOYER
            && c.kind == LineKind::Employer
            && c.employee_count == 2));
    }
}
