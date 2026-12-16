//! Attendance summary (card T-0129): per employee, the totals of a period (late days and minutes,
//! absent days, worked hours, leave, missing punches), computed on read by the attendance module
//! exactly as its monthly summary (`attendance::report::compute`), up to yesterday (Saudi date).

use std::collections::BTreeSet;
use std::sync::Arc;

use access::Caller;
use attendance::Attendance;
use attendance::compute::AttendanceTotals;
use audit::RequestMeta;
use kernel::{AppError, CivilDate};
use serde::Serialize;
use uuid::Uuid;

use crate::xlsx::{Cell, Sheet, column};
use crate::{
    Figures, Opened, ReportCode, ReportEmployee, ReportFile, ReportFilter, Reports, month_start,
    range, roster,
};

/// The longest period (as the attendance module's employee days).
pub const MAX_DAYS: i64 = 62;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AttendanceRow {
    pub employee: ReportEmployee,
    pub totals: AttendanceTotals,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AttendanceReport {
    pub from: CivilDate,
    pub to: CivilDate,
    /// The last computed day (at most yesterday); null when nothing of the period has passed.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub computed_to: Option<CivilDate>,
    /// Employees employed in the period, by employee code.
    pub items: Vec<AttendanceRow>,
    /// The sum of every row.
    pub totals: AttendanceTotals,
}

/// Needs `reports.attendance.read`. The period defaults to the month of yesterday up to yesterday
/// (at most 62 days).
pub async fn get(
    reports: &Reports,
    caller: &Caller<'_>,
    filter: &ReportFilter,
) -> Result<AttendanceReport, AppError> {
    let mut opened = reports.open(caller, ReportCode::Attendance).await?;
    let report = build(reports, &mut opened, filter).await?;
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
    let mut opened = reports.open(caller, ReportCode::Attendance).await?;
    let report = build(reports, &mut opened, filter).await?;
    let figures = Figures {
        used: filter.used(Some((report.from, report.to)), None),
        notes: notes(&report),
        sheets: sheets(&report),
    };
    reports
        .export(
            opened,
            caller,
            meta,
            ReportCode::Attendance,
            filter,
            figures,
        )
        .await
}

async fn build(
    reports: &Reports,
    opened: &mut Opened,
    filter: &ReportFilter,
) -> Result<AttendanceReport, AppError> {
    let yesterday = opened.today.pred_opt().unwrap_or(opened.today);
    let (from, to) = range(filter, (month_start(yesterday, 0), yesterday), MAX_DAYS)?;
    let employees = roster(opened, filter, from, to).await?;
    let ids: BTreeSet<Uuid> = employees.iter().map(|e| e.id).collect();
    attendance::ensure_setup(&mut opened.tx).await?;
    let facts: Vec<_> = people::directory::employees_employed_between(&mut opened.tx, from, to)
        .await?
        .into_iter()
        .filter(|e| ids.contains(&e.id))
        .collect();
    let module = Attendance::new(
        reports.database.clone(),
        reports.clock.clone(),
        Arc::new(leave::calendar::LeaveCalendar),
    );
    let last = to.min(yesterday);
    let computed = attendance::report::compute(&module, &mut opened.tx, &facts, from, last).await?;
    let mut totals = AttendanceTotals::default();
    let items = employees
        .iter()
        .map(|employee| {
            let mut row = AttendanceTotals::default();
            for day in computed.get(&employee.id).into_iter().flatten() {
                row.add(&day.result);
                totals.add(&day.result);
            }
            AttendanceRow {
                employee: ReportEmployee::from(employee),
                totals: row,
            }
        })
        .collect();
    Ok(AttendanceReport {
        from: CivilDate::from_naive(from),
        to: CivilDate::from_naive(to),
        computed_to: (last >= from).then(|| CivilDate::from_naive(last)),
        items,
        totals,
    })
}

/// As the screen: how far the days of the period are computed, when that is not all of it.
fn notes(report: &AttendanceReport) -> Vec<String> {
    match report.computed_to {
        None => vec!["لم يُحسب الحضور لهذه الفترة بعد.".to_owned()],
        Some(last) if last < report.to => vec![format!("محسوب حتى {last}.")],
        Some(_) => vec![],
    }
}

fn sheets(report: &AttendanceReport) -> Vec<Sheet> {
    let line = |cells: [Cell; 3], t: &AttendanceTotals| {
        let mut row = cells.to_vec();
        row.extend([
            Cell::Int(t.scheduled_days),
            Cell::Int(t.present_days),
            Cell::Int(t.absent_days),
            Cell::Int(t.late_days),
            Cell::Int(t.late_minutes),
            Cell::Int(t.early_leave_minutes),
            Cell::Hundredths(t.worked_minutes * 100 / 60),
            Cell::Int(t.leave_days),
            Cell::Int(t.missing_punch_days),
        ]);
        row
    };
    let mut rows: Vec<Vec<Cell>> = report
        .items
        .iter()
        .map(|item| line(item.employee.cells(), &item.totals))
        .collect();
    rows.push(line(
        [Cell::Empty, Cell::text("الإجمالي"), Cell::Empty],
        &report.totals,
    ));
    vec![Sheet {
        name: "ملخص الحضور",
        columns: vec![
            column("الرقم الوظيفي", 12.0),
            column("الاسم", 30.0),
            column("الإدارة", 20.0),
            column("أيام العمل المجدولة", 12.0),
            column("أيام الحضور", 10.0),
            column("أيام الغياب", 10.0),
            column("أيام التأخير", 10.0),
            column("دقائق التأخير", 10.0),
            column("دقائق الخروج المبكر", 12.0),
            column("ساعات العمل", 10.0),
            column("أيام الإجازة", 10.0),
            column("أيام بلا بصمة كاملة", 12.0),
        ],
        rows,
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worked_minutes_become_hours_and_totals_close_the_sheet() {
        let totals = AttendanceTotals {
            worked_minutes: 90,
            late_minutes: 15,
            ..AttendanceTotals::default()
        };
        let report = AttendanceReport {
            from: CivilDate::from_ymd(2026, 12, 1).unwrap(),
            to: CivilDate::from_ymd(2026, 12, 11).unwrap(),
            computed_to: None,
            items: vec![AttendanceRow {
                employee: ReportEmployee {
                    id: Uuid::nil(),
                    employee_code: "E1".into(),
                    full_name_ar: "اسم".into(),
                    full_name_en: "Name".into(),
                    org_unit_id: None,
                    org_unit_name_ar: None,
                    org_unit_name_en: None,
                },
                totals,
            }],
            totals,
        };
        assert_eq!(notes(&report), ["لم يُحسب الحضور لهذه الفترة بعد."]);
        let computed = |day| AttendanceReport {
            computed_to: CivilDate::from_ymd(2026, 12, day),
            ..report.clone()
        };
        assert_eq!(notes(&computed(10)), ["محسوب حتى 2026-12-10."]);
        assert!(notes(&computed(11)).is_empty());
        let sheets = sheets(&report);
        assert_eq!(sheets[0].rows.len(), 2);
        assert_eq!(sheets[0].rows[0][9], Cell::Hundredths(150));
        assert_eq!(sheets[0].rows[1][1], Cell::text("الإجمالي"));
    }
}
