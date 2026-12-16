//! Headcount (card T-0129): employees employed on the as-of date by legal entity, department,
//! position, nationality group and gender; hires and leavers per month of the period; the share of
//! Saudi nationals as a plain count and percentage (not a Nitaqat / Saudization calculation).

use std::collections::BTreeMap;

use access::Caller;
use audit::RequestMeta;
use chrono::{Datelike, NaiveDate};
use kernel::{AppError, CivilDate};
use people::reporting::RosterEmployee;
use serde::Serialize;
use uuid::Uuid;

use crate::xlsx::{Cell, Sheet, column};
use crate::{
    Figures, GroupCount, Opened, ReportCode, ReportFile, ReportFilter, Reports, count,
    group_counts, month_start, range, roster,
};

/// The longest movement period (two years).
pub const MAX_DAYS: i64 = 731;

/// Hires and leavers of one month (inside the period).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MonthMovement {
    /// `YYYY-MM`.
    pub month: String,
    /// Hire date in the month.
    pub hires: i64,
    /// Last working day (end date) in the month.
    pub leavers: i64,
    /// Employed on the last day of the month (or the period's last day).
    pub headcount_end: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct HeadcountReport {
    /// The counts are of employees employed on this day.
    pub as_of: CivilDate,
    /// The movement period.
    pub from: CivilDate,
    pub to: CivilDate,
    pub total: i64,
    pub saudi_count: i64,
    pub non_saudi_count: i64,
    /// Saudi nationals ÷ total in basis points (10000 = 100 %), rounded; 0 when total is 0. A plain
    /// share of the employees counted here, not an official Saudization (Nitaqat) figure.
    pub saudi_share_bp: i64,
    pub by_legal_entity: Vec<GroupCount>,
    /// Key = org unit id; null = no department.
    pub by_org_unit: Vec<GroupCount>,
    /// Key = position id; null = no position.
    pub by_position: Vec<GroupCount>,
    /// Key = SAUDI / NON_SAUDI.
    pub by_nationality_group: Vec<GroupCount>,
    /// Key = MALE / FEMALE.
    pub by_gender: Vec<GroupCount>,
    /// One row per month of the period, oldest first.
    pub movement: Vec<MonthMovement>,
}

/// Needs `reports.headcount.read`. `as_of` defaults to today; the period to the 12 months up to
/// `as_of` (at most 731 days).
pub async fn get(
    reports: &Reports,
    caller: &Caller<'_>,
    filter: &ReportFilter,
) -> Result<HeadcountReport, AppError> {
    let mut opened = reports.open(caller, ReportCode::Headcount).await?;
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
    let mut opened = reports.open(caller, ReportCode::Headcount).await?;
    let report = build(&mut opened, filter).await?;
    let figures = Figures {
        used: filter.used(Some((report.from, report.to)), Some(report.as_of)),
        notes: vec![],
        sheets: sheets(&report),
    };
    reports
        .export(opened, caller, meta, ReportCode::Headcount, filter, figures)
        .await
}

async fn build(opened: &mut Opened, filter: &ReportFilter) -> Result<HeadcountReport, AppError> {
    let as_of = filter.as_of.map_or(opened.today, |d| d.as_naive());
    let (from, to) = range(filter, (month_start(as_of, 11), as_of), MAX_DAYS)?;
    let employees = roster(opened, filter, from.min(as_of), to.max(as_of)).await?;
    let entity_names: BTreeMap<Uuid, (String, String)> =
        tenancy::legal_entities::names(&mut opened.tx)
            .await?
            .into_iter()
            .map(|(id, ar, en)| (id, (ar, en)))
            .collect();
    Ok(aggregate(&employees, &entity_names, as_of, from, to))
}

/// The report from the employees (pure, unit-tested).
pub(crate) fn aggregate(
    employees: &[RosterEmployee],
    entity_names: &BTreeMap<Uuid, (String, String)>,
    as_of: NaiveDate,
    from: NaiveDate,
    to: NaiveDate,
) -> HeadcountReport {
    let counted: Vec<&RosterEmployee> = employees.iter().filter(|e| e.employed_on(as_of)).collect();
    let total = count(counted.len());
    let saudi_count = count(counted.iter().filter(|e| e.saudi).count());
    let by_legal_entity = group_counts(counted.iter().map(|e| {
        let names = entity_names.get(&e.legal_entity_id);
        (
            Some(e.legal_entity_id.to_string()),
            names.map(|(ar, _)| ar.as_str()),
            names.map(|(_, en)| en.as_str()),
        )
    }));
    let by_org_unit = group_counts(counted.iter().map(|e| {
        (
            e.org_unit_id.map(|id| id.to_string()),
            e.org_unit_name_ar.as_deref(),
            e.org_unit_name_en.as_deref(),
        )
    }));
    let by_position = group_counts(counted.iter().map(|e| {
        (
            e.position_id.map(|id| id.to_string()),
            e.position_title_ar.as_deref(),
            e.position_title_en.as_deref(),
        )
    }));
    let by_nationality_group = group_counts(counted.iter().map(|e| {
        if e.saudi {
            (Some("SAUDI".to_owned()), Some("سعودي"), Some("Saudi"))
        } else {
            (
                Some("NON_SAUDI".to_owned()),
                Some("غير سعودي"),
                Some("Non-Saudi"),
            )
        }
    }));
    let by_gender = group_counts(counted.iter().map(|e| {
        if e.gender == "FEMALE" {
            (Some("FEMALE".to_owned()), Some("أنثى"), Some("Female"))
        } else {
            (Some("MALE".to_owned()), Some("ذكر"), Some("Male"))
        }
    }));
    HeadcountReport {
        as_of: CivilDate::from_naive(as_of),
        from: CivilDate::from_naive(from),
        to: CivilDate::from_naive(to),
        total,
        saudi_count,
        non_saudi_count: total - saudi_count,
        saudi_share_bp: share_bp(saudi_count, total),
        by_legal_entity,
        by_org_unit,
        by_position,
        by_nationality_group,
        by_gender,
        movement: movement(employees, from, to),
    }
}

/// `part ÷ whole` in basis points, rounded half up; 0 for an empty whole.
pub(crate) fn share_bp(part: i64, whole: i64) -> i64 {
    if whole <= 0 {
        return 0;
    }
    (part * 20_000 + whole) / (2 * whole)
}

fn movement(employees: &[RosterEmployee], from: NaiveDate, to: NaiveDate) -> Vec<MonthMovement> {
    let mut out = Vec::new();
    let mut first = month_start(from, 0);
    while first <= to {
        let next = first
            .checked_add_months(chrono::Months::new(1))
            .unwrap_or(first);
        let start = first.max(from);
        let end = next.pred_opt().unwrap_or(first).min(to);
        let inside = |day: NaiveDate| start <= day && day <= end;
        out.push(MonthMovement {
            month: format!("{:04}-{:02}", first.year(), first.month()),
            hires: count(employees.iter().filter(|e| inside(e.hire_date)).count()),
            leavers: count(
                employees
                    .iter()
                    .filter(|e| e.end_date.is_some_and(inside))
                    .count(),
            ),
            headcount_end: count(employees.iter().filter(|e| e.employed_on(end)).count()),
        });
        if next <= first {
            break;
        }
        first = next;
    }
    out
}

fn sheets(report: &HeadcountReport) -> Vec<Sheet> {
    let mut summary = vec![
        vec![Cell::text("إجمالي الموظفين"), Cell::Int(report.total)],
        vec![Cell::text("السعوديون"), Cell::Int(report.saudi_count)],
        vec![
            Cell::text("غير السعوديين"),
            Cell::Int(report.non_saudi_count),
        ],
        vec![
            Cell::text("نسبة السعوديين (نسبة بسيطة وليست احتساب نطاقات)"),
            Cell::BasisPoints(report.saudi_share_bp),
        ],
    ];
    summary.push(vec![
        Cell::text("في تاريخ"),
        Cell::Date(report.as_of.as_naive()),
    ]);
    let mut groups = Vec::new();
    for (label, list) in [
        (crate::ENTITY_LABEL, &report.by_legal_entity),
        ("الإدارة", &report.by_org_unit),
        ("المسمى الوظيفي", &report.by_position),
        ("الجنسية", &report.by_nationality_group),
        ("الجنس", &report.by_gender),
    ] {
        for group in list {
            groups.push(vec![
                Cell::text(label),
                Cell::text(group.name_ar.as_deref().unwrap_or("غير محدد")),
                Cell::Int(group.count),
            ]);
        }
    }
    let movement = report
        .movement
        .iter()
        .map(|m| {
            vec![
                Cell::text(&m.month),
                Cell::Int(m.hires),
                Cell::Int(m.leavers),
                Cell::Int(m.headcount_end),
            ]
        })
        .collect();
    vec![
        Sheet {
            name: "الملخص",
            columns: vec![column("البند", 45.0), column("القيمة", 15.0)],
            rows: summary,
        },
        Sheet {
            name: "التوزيع",
            columns: vec![
                column("التصنيف", 18.0),
                column("المجموعة", 35.0),
                column("العدد", 10.0),
            ],
            rows: groups,
        },
        Sheet {
            name: "الحركة الشهرية",
            columns: vec![
                column("الشهر", 10.0),
                column("التعيينات", 12.0),
                column("المغادرون", 12.0),
                column("العدد بنهاية الشهر", 18.0),
            ],
            rows: movement,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn employee(
        n: u128,
        saudi: bool,
        gender: &str,
        unit: Option<u128>,
        hired: NaiveDate,
        ended: Option<NaiveDate>,
    ) -> RosterEmployee {
        RosterEmployee {
            id: Uuid::from_u128(n),
            employee_code: format!("E{n}"),
            full_name_ar: "اسم".into(),
            full_name_en: "Name".into(),
            legal_entity_id: Uuid::from_u128(100),
            org_unit_id: unit.map(Uuid::from_u128),
            org_unit_name_ar: unit.map(|_| "قسم".to_owned()),
            org_unit_name_en: unit.map(|_| "Unit".to_owned()),
            position_id: None,
            position_title_ar: None,
            position_title_en: None,
            saudi,
            gender: gender.into(),
            hire_date: hired,
            end_date: ended,
        }
    }

    #[test]
    fn shares_round_half_up() {
        assert_eq!(share_bp(0, 0), 0);
        assert_eq!(share_bp(1, 3), 3_333);
        assert_eq!(share_bp(2, 3), 6_667);
        assert_eq!(share_bp(3, 3), 10_000);
        assert_eq!(share_bp(1, 8), 1_250);
    }

    #[test]
    fn counts_movement_and_saudi_share() {
        let employees = vec![
            employee(1, true, "MALE", Some(10), date(2020, 1, 1), None),
            employee(2, false, "FEMALE", Some(10), date(2026, 11, 15), None),
            employee(
                3,
                false,
                "MALE",
                None,
                date(2021, 5, 1),
                Some(date(2026, 11, 30)),
            ),
            // Hired after the as-of date: not counted, but a December hire.
            employee(4, true, "FEMALE", None, date(2026, 12, 20), None),
        ];
        let names =
            BTreeMap::from([(Uuid::from_u128(100), ("الشركة".to_owned(), "Co".to_owned()))]);
        let report = aggregate(
            &employees,
            &names,
            date(2026, 12, 12),
            date(2026, 11, 1),
            date(2026, 12, 31),
        );
        assert_eq!(report.total, 2);
        assert_eq!((report.saudi_count, report.non_saudi_count), (1, 1));
        assert_eq!(report.saudi_share_bp, 5_000);
        assert_eq!(report.by_org_unit.len(), 1);
        assert_eq!(report.by_org_unit[0].count, 2);
        assert_eq!(report.by_legal_entity[0].name_ar.as_deref(), Some("الشركة"));
        let genders: Vec<_> = report
            .by_gender
            .iter()
            .map(|g| (g.key.clone().unwrap(), g.count))
            .collect();
        assert_eq!(genders, vec![("FEMALE".into(), 1), ("MALE".into(), 1)]);
        assert_eq!(
            report.movement,
            vec![
                MonthMovement {
                    month: "2026-11".into(),
                    hires: 1,
                    leavers: 1,
                    headcount_end: 3,
                },
                MonthMovement {
                    month: "2026-12".into(),
                    hires: 1,
                    leavers: 0,
                    headcount_end: 3,
                },
            ]
        );
    }

    #[test]
    fn partial_months_are_clipped_to_the_period() {
        let employees = vec![employee(1, true, "MALE", None, date(2026, 3, 5), None)];
        let movement = movement(&employees, date(2026, 3, 10), date(2026, 4, 15));
        assert_eq!(movement.len(), 2);
        // Hired on 5 March, before the period started: no hire counted.
        assert_eq!(movement[0].hires, 0);
        assert_eq!(movement[1].headcount_end, 1);
        let sheets = sheets(&aggregate(
            &employees,
            &BTreeMap::new(),
            date(2026, 4, 15),
            date(2026, 3, 10),
            date(2026, 4, 15),
        ));
        assert_eq!(sheets.len(), 3);
        assert!(crate::xlsx::render(&sheets).is_ok());
    }
}
