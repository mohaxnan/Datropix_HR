//! Leave balances and usage (card T-0129): per employee and leave type with a balance (annual,
//! sick), the balance on the as-of date exactly as `GET /v1/leave/balances` computes it, and the
//! days of approved requests that START in the period (decision D5 of the card).

use std::collections::{BTreeMap, BTreeSet};

use access::Caller;
use audit::RequestMeta;
use chrono::{Datelike, NaiveDate};
use kernel::{AppError, CivilDate};
use leave::law::{BalanceRule, codes};
use leave::privacy::{NAME_AR, NAME_EN, PrivateLeave};
use serde::Serialize;
use uuid::Uuid;

use crate::xlsx::{Cell, Sheet, column};
use crate::{
    Figures, Opened, ReportCode, ReportEmployee, ReportFile, ReportFilter, Reports, count, range,
    roster,
};

pub const MAX_DAYS: i64 = 366;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveRow {
    pub employee: ReportEmployee,
    pub leave_type_code: String,
    pub leave_type_name_ar: String,
    pub leave_type_name_en: String,
    pub balance_rule: BalanceRule,
    /// Hundredths of a day, as in the balance API.
    pub entitled_x100: i64,
    pub adjustment_x100: i64,
    pub used_x100: i64,
    pub pending_x100: i64,
    pub forfeited_x100: i64,
    pub available_x100: i64,
    /// Whole days of APPROVED requests of this type that start in the period: `taken_in_period_x100` without the
    /// part of a day (a half-day leave alone shows 0 here).
    pub taken_in_period_days: i64,
    /// What those requests took, in hundredths of a day (T-0253: a half day takes 50). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub taken_in_period_x100: i64,
}

/// Per leave type: the sums over the employees.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveTypeTotal {
    /// `private`: one total of every private type, unless the reader holds `leave.paper.open` for the whole company
    /// (T-0178 R8, T-0247).
    pub leave_type_code: String,
    pub name_ar: String,
    pub name_en: String,
    pub employee_count: i64,
    pub available_x100: i64,
    /// Whole days: `taken_in_period_x100` without the part of a day.
    pub taken_in_period_days: i64,
    /// Hundredths of a day (T-0253). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub taken_in_period_x100: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveReport {
    /// The balances are on this day.
    pub as_of: CivilDate,
    /// The usage period.
    pub from: CivilDate,
    pub to: CivilDate,
    /// By employee code, then leave type code. No row of a private type for a reader outside the employee herself
    /// and the holders of `leave.paper.open` with her in scope (T-0178 R8, T-0247).
    pub items: Vec<LeaveRow>,
    pub by_type: Vec<LeaveTypeTotal>,
}

/// Needs `reports.leave.read`. `as_of` defaults to today; the usage period to 1 January of the
/// as-of year up to `as_of` (at most 366 days).
pub async fn get(
    reports: &Reports,
    caller: &Caller<'_>,
    filter: &ReportFilter,
) -> Result<LeaveReport, AppError> {
    let mut opened = reports.open(caller, ReportCode::Leave).await?;
    let report = build(&mut opened, caller, filter).await?;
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
    let mut opened = reports.open(caller, ReportCode::Leave).await?;
    let report = build(&mut opened, caller, filter).await?;
    let figures = Figures {
        used: filter.used(Some((report.from, report.to)), Some(report.as_of)),
        notes: vec![],
        sheets: sheets(&report),
    };
    reports
        .export(opened, caller, meta, ReportCode::Leave, filter, figures)
        .await
}

async fn build(
    opened: &mut Opened,
    caller: &Caller<'_>,
    filter: &ReportFilter,
) -> Result<LeaveReport, AppError> {
    let as_of = filter.as_of.map_or(opened.today, |d| d.as_naive());
    let year_start = NaiveDate::from_ymd_opt(as_of.year(), 1, 1).unwrap_or(as_of);
    let (from, to) = range(filter, (year_start, as_of), MAX_DAYS)?;
    let (lo, hi) = (from.min(as_of), to.max(as_of));
    let employees = roster(opened, filter, lo, hi).await?;
    let ids: BTreeSet<Uuid> = employees.iter().map(|e| e.id).collect();
    let facts: Vec<_> = people::directory::employees_employed_between(&mut opened.tx, lo, hi)
        .await?
        .into_iter()
        .filter(|e| ids.contains(&e.id))
        .collect();
    let (types, balances) = leave::reporting::balances(&mut opened.tx, &facts, as_of).await?;
    let id_list: Vec<Uuid> = ids.iter().copied().collect();
    let taken =
        leave::reporting::approved_x100_starting(&mut opened.tx, &id_list, from, to).await?;
    let names: BTreeMap<&str, (&str, &str)> = types
        .iter()
        .map(|t| (t.code.as_str(), (t.name_ar.as_str(), t.name_en.as_str())))
        .collect();
    let mut items = Vec::new();
    for employee in &employees {
        for balance in balances.get(&employee.id).into_iter().flatten() {
            let (name_ar, name_en) = names
                .get(balance.leave_type_code.as_str())
                .copied()
                .unwrap_or_default();
            let taken_x100 = taken
                .get(&(employee.id, balance.leave_type_code.clone()))
                .copied()
                .unwrap_or(0);
            items.push(LeaveRow {
                employee: ReportEmployee::from(employee),
                leave_type_code: balance.leave_type_code.clone(),
                leave_type_name_ar: name_ar.to_owned(),
                leave_type_name_en: name_en.to_owned(),
                balance_rule: balance.balance_rule,
                entitled_x100: balance.entitled_x100,
                adjustment_x100: balance.adjustment_x100,
                used_x100: balance.used_x100,
                pending_x100: balance.pending_x100,
                forfeited_x100: balance.forfeited_x100,
                available_x100: balance.available_x100,
                taken_in_period_days: taken_x100 / 100,
                taken_in_period_x100: taken_x100,
            });
        }
    }
    // T-0247: a reader outside the circle of a private type gets one folded total of every private type (a total of
    // one type with one person names her) and no row of a person whose circle he is outside.
    let mut view = PrivateLeave::load(&mut opened.tx).await?;
    let fold = !view.sees_everyone(&mut opened.tx, caller).await?;
    let shown = |code: &str| {
        if fold && view.is_private(code) {
            (codes::PRIVATE.to_owned(), NAME_AR, NAME_EN)
        } else {
            let (name_ar, name_en) = names.get(code).copied().unwrap_or_default();
            (code.to_owned(), name_ar, name_en)
        }
    };
    let mut by_type: Vec<LeaveTypeTotal> = Vec::new();
    for t in &types {
        let (code, name_ar, name_en) = shown(t.code.as_str());
        if by_type.iter().any(|total| total.leave_type_code == code) {
            continue;
        }
        let rows: Vec<&LeaveRow> = items
            .iter()
            .filter(|row| shown(&row.leave_type_code).0 == code)
            .collect();
        let people: BTreeSet<Uuid> = rows.iter().map(|row| row.employee.id).collect();
        by_type.push(LeaveTypeTotal {
            leave_type_code: code,
            name_ar: name_ar.to_owned(),
            name_en: name_en.to_owned(),
            employee_count: count(people.len()),
            available_x100: rows.iter().map(|r| r.available_x100).sum(),
            taken_in_period_days: rows.iter().map(|r| r.taken_in_period_x100).sum::<i64>() / 100,
            taken_in_period_x100: rows.iter().map(|r| r.taken_in_period_x100).sum(),
        });
    }
    let mut visible = Vec::with_capacity(items.len());
    for row in items {
        if view
            .shows(
                &mut opened.tx,
                caller,
                row.employee.id,
                &row.leave_type_code,
            )
            .await?
        {
            visible.push(row);
        }
    }
    let items = visible;
    Ok(LeaveReport {
        as_of: CivilDate::from_naive(as_of),
        from: CivilDate::from_naive(from),
        to: CivilDate::from_naive(to),
        items,
        by_type,
    })
}

fn sheets(report: &LeaveReport) -> Vec<Sheet> {
    let rows = report
        .items
        .iter()
        .map(|item| {
            let mut row = item.employee.cells().to_vec();
            row.extend([
                Cell::text(&item.leave_type_name_ar),
                Cell::Hundredths(item.entitled_x100),
                Cell::Hundredths(item.adjustment_x100),
                Cell::Hundredths(item.used_x100),
                Cell::Hundredths(item.pending_x100),
                Cell::Hundredths(item.forfeited_x100),
                Cell::Hundredths(item.available_x100),
                Cell::Hundredths(item.taken_in_period_x100),
            ]);
            row
        })
        .collect();
    let totals = report
        .by_type
        .iter()
        .map(|t| {
            vec![
                Cell::text(&t.name_ar),
                Cell::Int(t.employee_count),
                Cell::Hundredths(t.available_x100),
                Cell::Hundredths(t.taken_in_period_x100),
            ]
        })
        .collect();
    vec![
        Sheet {
            name: "أرصدة الإجازات",
            columns: vec![
                column("الرقم الوظيفي", 12.0),
                column("الاسم", 30.0),
                column("الإدارة", 20.0),
                column("نوع الإجازة", 18.0),
                column("المستحق", 10.0),
                column("التعديلات", 10.0),
                column("المستخدم", 10.0),
                column("قيد الاعتماد", 10.0),
                column("الساقط", 10.0),
                column("المتاح", 10.0),
                column("المأخوذ في الفترة (أيام)", 14.0),
            ],
            rows,
        },
        Sheet {
            name: "حسب النوع",
            columns: vec![
                column("نوع الإجازة", 20.0),
                column("عدد الموظفين", 12.0),
                column("إجمالي المتاح", 12.0),
                column("المأخوذ في الفترة (أيام)", 14.0),
            ],
            rows: totals,
        },
    ]
}
