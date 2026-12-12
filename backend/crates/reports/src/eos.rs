//! End-of-service liability (card T-0129): per employee employed on the as-of date, what the
//! company would owe if the employment ended that day — the Art. 84 award and the encashment of
//! the unused annual leave — computed by `eos::reporting` with the settlement calculation (basis:
//! decision D3 of the card). Needs `reports.eos.read` AND `eos.settlement.read`.

use access::Caller;
use audit::RequestMeta;
use eos::settlements::ServicePeriod;
use kernel::{AppError, CivilDate, Money};
use serde::Serialize;
use std::collections::BTreeMap;
use uuid::Uuid;

use crate::xlsx::{Cell, Sheet, column};
use crate::{Opened, ReportCode, ReportEmployee, ReportFile, ReportFilter, Reports, roster};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EosLiabilityRow {
    pub employee: ReportEmployee,
    pub hire_date: CivilDate,
    pub service_days: i64,
    pub service: ServicePeriod,
    /// The monthly wage the award is based on.
    pub wage_base: Money,
    /// The Art. 84 award.
    pub award: Money,
    /// Unused annual leave, hundredths of a day.
    pub leave_days_x100: i64,
    pub leave_encashment: Money,
    /// award + leave encashment.
    pub total: Money,
    /// NO_CONTRACT (wage 0), NO_ANNUAL_LEAVE_TYPE.
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EosLiabilityReport {
    pub as_of: CivilDate,
    /// The EOS rules version used.
    pub rules_effective_from: CivilDate,
    /// The rules are seeded values not yet verified against the law.
    pub rules_need_verification: bool,
    pub award_total: Money,
    pub leave_encashment_total: Money,
    pub total: Money,
    /// By employee code.
    pub items: Vec<EosLiabilityRow>,
}

/// Needs `reports.eos.read` and `eos.settlement.read`. `as_of` defaults to today.
pub async fn get(
    reports: &Reports,
    caller: &Caller<'_>,
    filter: &ReportFilter,
) -> Result<EosLiabilityReport, AppError> {
    let mut opened = reports.open(caller, ReportCode::EosLiability).await?;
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
    let mut opened = reports.open(caller, ReportCode::EosLiability).await?;
    let report = build(&mut opened, filter).await?;
    let sheets = sheets(&report);
    reports
        .export(
            opened,
            caller,
            meta,
            ReportCode::EosLiability,
            filter,
            sheets,
        )
        .await
}

async fn build(opened: &mut Opened, filter: &ReportFilter) -> Result<EosLiabilityReport, AppError> {
    let as_of = filter.as_of.map_or(opened.today, |d| d.as_naive());
    let employees = roster(opened, filter, as_of, as_of).await?;
    let liabilities = eos::reporting::liabilities(&mut opened.tx, &employees, as_of).await?;
    let by_id: BTreeMap<Uuid, &people::reporting::RosterEmployee> =
        employees.iter().map(|e| (e.id, e)).collect();
    let items: Vec<EosLiabilityRow> = liabilities
        .items
        .iter()
        .filter_map(|l| {
            by_id.get(&l.employee_id).map(|employee| EosLiabilityRow {
                employee: ReportEmployee::from(*employee),
                hire_date: CivilDate::from_naive(employee.hire_date),
                service_days: l.service_days,
                service: l.service,
                wage_base: Money::from_halalas(l.wage_base),
                award: Money::from_halalas(l.award),
                leave_days_x100: l.leave_days_x100,
                leave_encashment: Money::from_halalas(l.leave_encashment),
                total: Money::from_halalas(l.total),
                warnings: l.warnings.iter().map(|w| (*w).to_owned()).collect(),
            })
        })
        .collect();
    let sum = |f: fn(&EosLiabilityRow) -> Money| {
        Money::from_halalas(items.iter().map(|row| f(row).halalas()).sum())
    };
    Ok(EosLiabilityReport {
        as_of: CivilDate::from_naive(as_of),
        rules_effective_from: CivilDate::from_naive(liabilities.rules_effective_from),
        rules_need_verification: liabilities.rules_need_verification,
        award_total: sum(|r| r.award),
        leave_encashment_total: sum(|r| r.leave_encashment),
        total: sum(|r| r.total),
        items,
    })
}

fn sheets(report: &EosLiabilityReport) -> Vec<Sheet> {
    let mut rows: Vec<Vec<Cell>> = report
        .items
        .iter()
        .map(|item| {
            let mut row = item.employee.cells().to_vec();
            row.extend([
                Cell::Date(item.hire_date.as_naive()),
                Cell::Int(i64::from(item.service.years)),
                Cell::Int(i64::from(item.service.months)),
                Cell::Int(i64::from(item.service.days)),
                Cell::Money(item.wage_base.halalas()),
                Cell::Money(item.award.halalas()),
                Cell::Hundredths(item.leave_days_x100),
                Cell::Money(item.leave_encashment.halalas()),
                Cell::Money(item.total.halalas()),
                Cell::text(item.warnings.join(", ")),
            ]);
            row
        })
        .collect();
    let mut total = vec![Cell::Empty, Cell::text("الإجمالي"), Cell::Empty];
    total.extend([
        Cell::Empty,
        Cell::Empty,
        Cell::Empty,
        Cell::Empty,
        Cell::Empty,
        Cell::Money(report.award_total.halalas()),
        Cell::Empty,
        Cell::Money(report.leave_encashment_total.halalas()),
        Cell::Money(report.total.halalas()),
        Cell::Empty,
    ]);
    rows.push(total);
    vec![Sheet {
        name: "التزامات نهاية الخدمة",
        columns: vec![
            column("الرقم الوظيفي", 12.0),
            column("الاسم", 30.0),
            column("القسم", 20.0),
            column("تاريخ التعيين", 12.0),
            column("سنوات", 7.0),
            column("أشهر", 7.0),
            column("أيام", 7.0),
            column("الأجر المعتمد", 14.0),
            column("مكافأة نهاية الخدمة", 16.0),
            column("رصيد الإجازة (أيام)", 12.0),
            column("بدل الإجازة", 14.0),
            column("الإجمالي", 16.0),
            column("تنبيهات", 22.0),
        ],
        rows,
    }]
}
