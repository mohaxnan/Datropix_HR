//! Discipline summary (card T-0129): violations that occurred in the period by status, violation
//! type and penalty, and per employee, with the money penalties approved. Needs
//! `reports.discipline.read` AND `discipline.violation.read`. The investigation text is never read.

use std::collections::BTreeMap;

use access::Caller;
use audit::RequestMeta;
use discipline::reporting::ViolationFact;
use discipline::rules::PenaltyKind;
use discipline::violations::ViolationStatus;
use kernel::{AppError, CivilDate, Money};
use serde::Serialize;
use uuid::Uuid;

use crate::xlsx::{Cell, Sheet, column};
use crate::{
    Figures, GroupCount, Opened, ReportCode, ReportEmployee, ReportFile, ReportFilter, Reports,
    count, group_counts, range, roster,
};

pub const MAX_DAYS: i64 = 366;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ViolationTypeTotal {
    pub violation_code: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
    pub count: i64,
    /// Money penalties of APPROVED violations.
    pub approved_deductions: Money,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DisciplineRow {
    pub employee: ReportEmployee,
    pub violations: i64,
    pub approved: i64,
    pub pending: i64,
    pub approved_deductions: Money,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DisciplineReport {
    pub from: CivilDate,
    pub to: CivilDate,
    pub total: i64,
    pub approved_deductions: Money,
    /// Key = PENDING_APPROVAL / APPROVED / REJECTED / CANCELLED.
    pub by_status: Vec<GroupCount>,
    /// Key = the penalty kind.
    pub by_penalty_kind: Vec<GroupCount>,
    /// Most frequent first.
    pub by_violation_type: Vec<ViolationTypeTotal>,
    /// Employees with at least one violation, by employee code.
    pub items: Vec<DisciplineRow>,
}

/// Needs `reports.discipline.read` and `discipline.violation.read`. The period (occurrence date)
/// defaults to 1 January up to today (at most 366 days).
pub async fn get(
    reports: &Reports,
    caller: &Caller<'_>,
    filter: &ReportFilter,
) -> Result<DisciplineReport, AppError> {
    let mut opened = reports.open(caller, ReportCode::Discipline).await?;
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
    let mut opened = reports.open(caller, ReportCode::Discipline).await?;
    let report = build(&mut opened, caller, filter).await?;
    let figures = Figures {
        used: filter.used(Some((report.from, report.to)), None),
        notes: vec![],
        sheets: sheets(&report),
    };
    reports
        .export(
            opened,
            caller,
            meta,
            ReportCode::Discipline,
            filter,
            figures,
        )
        .await
}

async fn build(
    opened: &mut Opened,
    caller: &Caller<'_>,
    filter: &ReportFilter,
) -> Result<DisciplineReport, AppError> {
    let today = opened.today;
    let year_start =
        chrono::NaiveDate::from_ymd_opt(chrono::Datelike::year(&today), 1, 1).unwrap_or(today);
    let (from, to) = range(filter, (year_start, today), MAX_DAYS)?;
    let employees = roster(opened, filter, from, to).await?;
    let ids: Vec<Uuid> = employees.iter().map(|e| e.id).collect();
    let me = caller.principal.membership_id;
    let facts =
        discipline::reporting::violations_between(&mut opened.tx, me, &ids, from, to).await?;
    let people: Vec<ReportEmployee> = employees.iter().map(ReportEmployee::from).collect();
    Ok(aggregate(&people, &facts, from, to))
}

fn status_key(status: ViolationStatus) -> (&'static str, &'static str, &'static str) {
    match status {
        ViolationStatus::PendingApproval => {
            ("PENDING_APPROVAL", "بانتظار الاعتماد", "Pending approval")
        }
        ViolationStatus::Approved => ("APPROVED", "معتمدة", "Approved"),
        ViolationStatus::Rejected => ("REJECTED", "مرفوضة", "Rejected"),
        ViolationStatus::Cancelled => ("CANCELLED", "ملغاة", "Cancelled"),
    }
}

fn penalty_key(kind: PenaltyKind) -> (&'static str, &'static str, &'static str) {
    match kind {
        PenaltyKind::WrittenWarning => ("WRITTEN_WARNING", "إنذار كتابي", "Written warning"),
        PenaltyKind::Deduction => ("DEDUCTION", "حسم من الأجر", "Deduction"),
        PenaltyKind::Suspension => ("SUSPENSION", "إيقاف عن العمل", "Suspension"),
        PenaltyKind::DismissalWithAward => (
            "DISMISSAL_WITH_AWARD",
            "فصل مع المكافأة",
            "Dismissal with award",
        ),
        PenaltyKind::DismissalWithoutAward => (
            "DISMISSAL_WITHOUT_AWARD",
            "فصل بدون مكافأة",
            "Dismissal without award",
        ),
        PenaltyKind::WithholdRaise => ("WITHHOLD_RAISE", "الحرمان من العلاوة", "Withhold raise"),
        PenaltyKind::DeferPromotion => ("DEFER_PROMOTION", "تأجيل الترقية", "Defer promotion"),
    }
}

fn approved_money(fact: &ViolationFact) -> i64 {
    if fact.status == ViolationStatus::Approved {
        fact.deduction_amount
    } else {
        0
    }
}

/// The report from the violations (pure, unit-tested).
pub(crate) fn aggregate(
    people: &[ReportEmployee],
    facts: &[ViolationFact],
    from: chrono::NaiveDate,
    to: chrono::NaiveDate,
) -> DisciplineReport {
    let by_status = group_counts(facts.iter().map(|f| {
        let (key, ar, en) = status_key(f.status);
        (Some(key.to_owned()), Some(ar), Some(en))
    }));
    let by_penalty_kind = group_counts(facts.iter().map(|f| {
        let (key, ar, en) = penalty_key(f.penalty_kind);
        (Some(key.to_owned()), Some(ar), Some(en))
    }));
    let mut types: BTreeMap<&str, ViolationTypeTotal> = BTreeMap::new();
    for fact in facts {
        let entry = types
            .entry(fact.violation_code.as_str())
            .or_insert_with(|| ViolationTypeTotal {
                violation_code: fact.violation_code.clone(),
                name_ar: fact.name_ar.clone(),
                name_en: fact.name_en.clone(),
                count: 0,
                approved_deductions: Money::from_halalas(0),
            });
        entry.count += 1;
        entry.approved_deductions =
            Money::from_halalas(entry.approved_deductions.halalas() + approved_money(fact));
    }
    let mut by_violation_type: Vec<ViolationTypeTotal> = types.into_values().collect();
    by_violation_type.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| a.violation_code.cmp(&b.violation_code))
    });
    let items = people
        .iter()
        .filter_map(|employee| {
            let own: Vec<&ViolationFact> = facts
                .iter()
                .filter(|f| f.employee_id == employee.id)
                .collect();
            (!own.is_empty()).then(|| DisciplineRow {
                employee: employee.clone(),
                violations: count(own.len()),
                approved: count(
                    own.iter()
                        .filter(|f| f.status == ViolationStatus::Approved)
                        .count(),
                ),
                pending: count(
                    own.iter()
                        .filter(|f| f.status == ViolationStatus::PendingApproval)
                        .count(),
                ),
                approved_deductions: Money::from_halalas(
                    own.iter().map(|f| approved_money(f)).sum(),
                ),
            })
        })
        .collect();
    DisciplineReport {
        from: CivilDate::from_naive(from),
        to: CivilDate::from_naive(to),
        total: count(facts.len()),
        approved_deductions: Money::from_halalas(facts.iter().map(approved_money).sum()),
        by_status,
        by_penalty_kind,
        by_violation_type,
        items,
    }
}

fn sheets(report: &DisciplineReport) -> Vec<Sheet> {
    let types = report
        .by_violation_type
        .iter()
        .map(|t| {
            vec![
                // The name; the code only for a violation without one, as on the screen (T-0195).
                Cell::text(t.name_ar.as_deref().unwrap_or(&t.violation_code)),
                Cell::Int(t.count),
                Cell::Money(t.approved_deductions.halalas()),
            ]
        })
        .collect();
    let mut groups = Vec::new();
    for (label, list) in [
        ("الحالة", &report.by_status),
        ("الجزاء", &report.by_penalty_kind),
    ] {
        for group in list {
            groups.push(vec![
                Cell::text(label),
                Cell::opt_text(group.name_ar.as_deref()),
                Cell::Int(group.count),
            ]);
        }
    }
    let employees = report
        .items
        .iter()
        .map(|item| {
            let mut row = item.employee.cells().to_vec();
            row.extend([
                Cell::Int(item.violations),
                Cell::Int(item.approved),
                Cell::Int(item.pending),
                Cell::Money(item.approved_deductions.halalas()),
            ]);
            row
        })
        .collect();
    vec![
        Sheet {
            name: "حسب المخالفة",
            columns: vec![
                column("المخالفة", 45.0),
                column("العدد", 8.0),
                column("الحسومات المعتمدة", 14.0),
            ],
            rows: types,
        },
        Sheet {
            name: "حسب الحالة والجزاء",
            columns: vec![
                column("التصنيف", 12.0),
                column("البند", 25.0),
                column("العدد", 8.0),
            ],
            rows: groups,
        },
        Sheet {
            name: "حسب الموظف",
            columns: vec![
                column("الرقم الوظيفي", 12.0),
                column("الاسم", 30.0),
                column("الإدارة", 20.0),
                column("المخالفات", 10.0),
                column("المعتمدة", 10.0),
                column("بانتظار الاعتماد", 10.0),
                column("الحسومات المعتمدة", 14.0),
            ],
            rows: employees,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(d: u32) -> chrono::NaiveDate {
        chrono::NaiveDate::from_ymd_opt(2026, 6, d).unwrap()
    }

    fn fact(employee: u128, code: &str, status: ViolationStatus, amount: i64) -> ViolationFact {
        ViolationFact {
            violation_id: Uuid::now_v7(),
            employee_id: Uuid::from_u128(employee),
            violation_code: code.into(),
            name_ar: Some("مخالفة".into()),
            name_en: Some("Violation".into()),
            occurred_on: date(5),
            penalty_kind: if amount > 0 {
                PenaltyKind::Deduction
            } else {
                PenaltyKind::WrittenWarning
            },
            status,
            deduction_amount: amount,
        }
    }

    fn person(n: u128) -> ReportEmployee {
        ReportEmployee {
            id: Uuid::from_u128(n),
            employee_code: format!("E{n}"),
            full_name_ar: "اسم".into(),
            full_name_en: "Name".into(),
            org_unit_id: None,
            org_unit_name_ar: None,
            org_unit_name_en: None,
        }
    }

    #[test]
    fn only_approved_penalties_count_as_money() {
        let facts = vec![
            fact(1, "late_15", ViolationStatus::Approved, 5_000),
            fact(1, "late_15", ViolationStatus::PendingApproval, 5_000),
            fact(2, "absence_day", ViolationStatus::Rejected, 30_000),
            fact(2, "late_15", ViolationStatus::Approved, 0),
        ];
        let report = aggregate(
            &[person(1), person(2), person(3)],
            &facts,
            date(1),
            date(30),
        );
        assert_eq!(report.total, 4);
        assert_eq!(report.approved_deductions.halalas(), 5_000);
        assert_eq!(report.by_violation_type[0].violation_code, "late_15");
        assert_eq!(report.by_violation_type[0].count, 3);
        assert_eq!(
            report.by_violation_type[0].approved_deductions.halalas(),
            5_000
        );
        // Employee 3 has no violation: no row.
        assert_eq!(report.items.len(), 2);
        assert_eq!((report.items[0].approved, report.items[0].pending), (1, 1));
        let approved = report
            .by_status
            .iter()
            .find(|g| g.key.as_deref() == Some("APPROVED"))
            .unwrap();
        assert_eq!(approved.count, 2);
        assert!(crate::xlsx::render(&sheets(&report)).is_ok());
    }
}
