//! End-of-service liability (card T-0129): per employee employed on the as-of date, what the
//! company would owe if the employment ended that day — the Art. 84 award and the encashment of
//! the unused annual leave — computed by `eos::reporting` with the settlement calculation (basis:
//! decision D3 of the card). Needs `reports.eos.read` AND `eos.settlement.read`.

use access::Caller;
use audit::RequestMeta;
use eos::rules::EosRuleBelowLaw;
use eos::settlements::{
    FORMULA_STOPPED, GROUP_FORMULA_RAISED, GROUP_FORMULA_STOPPED, ServicePeriod,
};
use kernel::{AppError, CivilDate, Money};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

use crate::xlsx::{Cell, Sheet, column};
use crate::{
    Figures, Opened, ReportCode, ReportEmployee, ReportFile, ReportFilter, Reports, roster,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EosLiabilityRow {
    pub employee: ReportEmployee,
    pub hire_date: CivilDate,
    pub service_days: i64,
    pub service: ServicePeriod,
    /// The monthly wage the award is based on; null = missing (no contract covers the date, T-0140).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub wage_base: Option<Money>,
    /// The Art. 84 award, or the formula of his pay group when that is more; null when the wage is missing.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub award: Option<Money>,
    /// Unused annual leave, hundredths of a day (the balance's `available`).
    pub leave_days_x100: i64,
    /// Null when the wage is missing.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub leave_encashment: Option<Money>,
    /// award + leave encashment; null when the wage is missing.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub total: Option<Money>,
    /// NO_CONTRACT (wage missing: amounts null, left out of the totals), NO_ANNUAL_LEAVE_TYPE, FORMULA_STOPPED
    /// (a formula of his wage cannot be worked out for him: counted with the amount entered), GROUP_FORMULA_RAISED and
    /// GROUP_FORMULA_STOPPED (a formula of his pay group gives less than the rules, or cannot be worked out for him: counted by the
    /// rules).
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EosLiabilityReport {
    pub as_of: CivilDate,
    /// The EOS rules version used.
    pub rules_effective_from: CivilDate,
    /// That version in `GET /v1/eos/rules`, or the correction of it that is in force. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub rules_version_id: Uuid,
    /// `rules_version_id` is a correction. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub rules_corrected: bool,
    /// The rules are seeded values not yet verified against the law.
    pub rules_need_verification: bool,
    /// The values in that version below the legal minimum, each with its article (T-0290). Always sent; empty = none.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub below_law: Vec<EosRuleBelowLaw>,
    pub award_total: Money,
    pub leave_encashment_total: Money,
    pub total: Money,
    /// By employee code.
    pub items: Vec<EosLiabilityRow>,
    /// Rows whose wage is missing (NO_CONTRACT); the totals leave them out.
    pub missing_wage_count: i64,
    /// Rows with FORMULA_STOPPED: in the totals with the amount entered. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub formula_stopped_count: i64,
    /// `as_of` is in the past and the company has formulas of pay: they keep no dates, so those of today are used. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub formulas_of_today: bool,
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
    let figures = Figures {
        used: filter.used(None, Some(report.as_of)),
        notes: notes(&report),
        sheets: sheets(&report),
    };
    reports
        .export(
            opened,
            caller,
            meta,
            ReportCode::EosLiability,
            filter,
            figures,
        )
        .await
}

async fn build(opened: &mut Opened, filter: &ReportFilter) -> Result<EosLiabilityReport, AppError> {
    let as_of = filter.as_of.map_or(opened.today, |d| d.as_naive());
    let employees = roster(opened, filter, as_of, as_of).await?;
    let liabilities = eos::reporting::liabilities(&mut opened.tx, &employees, as_of).await?;
    let formulas_of_today =
        as_of < opened.today && payroll::full_month::formulas_set(&mut opened.tx).await?;
    let by_id: BTreeMap<Uuid, &people::reporting::RosterEmployee> =
        employees.iter().map(|e| (e.id, e)).collect();
    let items: Vec<EosLiabilityRow> = liabilities
        .items
        .iter()
        .filter_map(|l| {
            // T-0140 (UAT L15): no contract covers the date → the wage is missing, never 0.
            let known = !l.warnings.contains(&"NO_CONTRACT");
            let money = |halalas: i64| known.then(|| Money::from_halalas(halalas));
            by_id.get(&l.employee_id).map(|employee| EosLiabilityRow {
                employee: ReportEmployee::from(*employee),
                hire_date: CivilDate::from_naive(employee.hire_date),
                service_days: l.service_days,
                service: l.service,
                wage_base: money(l.wage_base),
                award: money(l.award),
                leave_days_x100: l.leave_days_x100,
                leave_encashment: money(l.leave_encashment),
                total: money(l.total),
                warnings: l.warnings.iter().map(|w| (*w).to_owned()).collect(),
            })
        })
        .collect();
    let sum = |f: fn(&EosLiabilityRow) -> Option<Money>| {
        Money::from_halalas(items.iter().filter_map(f).map(Money::halalas).sum())
    };
    let missing_wage_count = items.iter().filter(|r| r.wage_base.is_none()).count();
    let stopped = |row: &&EosLiabilityRow| row.warnings.iter().any(|w| w == FORMULA_STOPPED);
    let formula_stopped_count = items.iter().filter(stopped).count();
    Ok(EosLiabilityReport {
        as_of: CivilDate::from_naive(as_of),
        rules_effective_from: CivilDate::from_naive(liabilities.rules_effective_from),
        rules_version_id: liabilities.rules_version_id,
        rules_corrected: liabilities.rules_corrected,
        rules_need_verification: liabilities.rules_need_verification,
        below_law: liabilities.below_law,
        award_total: sum(|r| r.award),
        leave_encashment_total: sum(|r| r.leave_encashment),
        total: sum(|r| r.total),
        missing_wage_count: i64::try_from(missing_wage_count).unwrap_or(i64::MAX),
        formula_stopped_count: i64::try_from(formula_stopped_count).unwrap_or(i64::MAX),
        formulas_of_today,
        items,
    })
}

/// As the screen: figures of rules nobody verified are estimates, and the totals leave people out.
fn notes(report: &EosLiabilityReport) -> Vec<String> {
    let mut notes = Vec::new();
    if report.rules_need_verification {
        notes.push(format!(
            "قواعد الحساب السارية من {} بانتظار التحقق القانوني. استخدم الأرقام للتقدير فقط.",
            report.rules_effective_from
        ));
    }
    if !report.below_law.is_empty() {
        let articles: BTreeSet<&str> = report
            .below_law
            .iter()
            .map(|b| b.article.as_str())
            .collect();
        let articles: Vec<&str> = articles.into_iter().collect();
        notes.push(format!(
            "في نسخة القواعد السارية من {} قيم أقل من الحد الأدنى في نظام العمل (المواد: {})، والأرقام محسوبة بها.",
            report.rules_effective_from,
            articles.join("، ")
        ));
    }
    if report.missing_wage_count > 0 {
        notes.push(format!(
            "موظفون بلا أجر معتمد (غير محسوبين في الإجمالي): {}",
            report.missing_wage_count
        ));
    }
    if report.formula_stopped_count > 0 {
        notes.push(format!(
            "موظفون تعذر حساب معادلة في أجرهم (محسوبون في الإجمالي بالمبلغ المُدخل): {}",
            report.formula_stopped_count
        ));
    }
    if report.formulas_of_today {
        notes.push("التاريخ سابق، ومعادلات الأجر المستخدمة هي المعمول بها اليوم.".to_owned());
    }
    notes
}

/// The words of the screen for the codes of [`EosLiabilityRow::warnings`].
fn warning_label(code: &str) -> &str {
    match code {
        "NO_CONTRACT" => {
            "لا يوجد عقد سارٍ في هذا التاريخ: الأجر غير متوفر، والموظف غير محسوب في الإجمالي"
        }
        "NO_ANNUAL_LEAVE_TYPE" => "لا يوجد نوع إجازة سنوية",
        FORMULA_STOPPED => "تعذر حساب معادلة في أجره: احتُسب المبلغ المُدخل بدلاً منها",
        GROUP_FORMULA_RAISED => {
            "معادلة مجموعة الرواتب تعطي أقل من قواعد الشركة: احتُسب المبلغ بالقواعد"
        }
        GROUP_FORMULA_STOPPED => "تعذر حساب معادلة مجموعة الرواتب: احتُسب المبلغ بقواعد الشركة",
        other => other,
    }
}

fn sheets(report: &EosLiabilityReport) -> Vec<Sheet> {
    let mut rows: Vec<Vec<Cell>> = report
        .items
        .iter()
        .map(|item| {
            let mut row = item.employee.cells().to_vec();
            // A missing wage prints as missing (T-0140), not as 0.
            let money = |value: Option<Money>| {
                value.map_or_else(|| Cell::text("غير متوفر"), |m| Cell::Money(m.halalas()))
            };
            let warnings = item
                .warnings
                .iter()
                .map(|code| warning_label(code))
                .collect::<Vec<_>>()
                .join("؛ ");
            row.extend([
                Cell::Date(item.hire_date.as_naive()),
                Cell::Int(i64::from(item.service.years)),
                Cell::Int(i64::from(item.service.months)),
                Cell::Int(i64::from(item.service.days)),
                money(item.wage_base),
                money(item.award),
                Cell::Hundredths(item.leave_days_x100),
                money(item.leave_encashment),
                money(item.total),
                Cell::text(warnings),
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
            column("الإدارة", 20.0),
            column("تاريخ التعيين", 12.0),
            column("سنوات", 7.0),
            column("أشهر", 7.0),
            column("أيام", 7.0),
            column("الأجر المعتمد", 14.0),
            column("مكافأة نهاية الخدمة", 16.0),
            column("رصيد الإجازة (أيام)", 12.0),
            column("بدل الإجازة", 14.0),
            column("الإجمالي", 16.0),
            column("ملاحظات", 60.0),
        ],
        rows,
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(rules_need_verification: bool, warnings: &[&str]) -> EosLiabilityReport {
        let day = CivilDate::from_ymd(2026, 12, 16).unwrap();
        EosLiabilityReport {
            as_of: day,
            rules_effective_from: CivilDate::from_ymd(2025, 2, 18).unwrap(),
            rules_version_id: Uuid::nil(),
            rules_corrected: false,
            rules_need_verification,
            below_law: Vec::new(),
            award_total: Money::from_halalas(0),
            leave_encashment_total: Money::from_halalas(0),
            total: Money::from_halalas(0),
            missing_wage_count: i64::from(warnings.contains(&"NO_CONTRACT")),
            formula_stopped_count: i64::from(warnings.contains(&FORMULA_STOPPED)),
            formulas_of_today: false,
            items: vec![EosLiabilityRow {
                employee: ReportEmployee {
                    id: Uuid::nil(),
                    employee_code: "E1".into(),
                    full_name_ar: "اسم".into(),
                    full_name_en: "Name".into(),
                    org_unit_id: None,
                    org_unit_name_ar: None,
                    org_unit_name_en: None,
                },
                hire_date: day,
                service_days: 1,
                service: ServicePeriod {
                    years: 0,
                    months: 0,
                    days: 1,
                },
                wage_base: None,
                award: None,
                leave_days_x100: 0,
                leave_encashment: None,
                total: None,
                warnings: warnings.iter().map(|w| (*w).to_owned()).collect(),
            }],
        }
    }

    /// T-0195: the warnings of the screen, in words.
    #[test]
    fn unverified_rules_and_missing_wages_are_said_in_words() {
        let plain = report(false, &[]);
        assert!(notes(&plain).is_empty());
        assert_eq!(sheets(&plain)[0].rows[0].last(), Some(&Cell::text("")));

        let warned = report(true, &["NO_CONTRACT", "NO_ANNUAL_LEAVE_TYPE"]);
        let notes = notes(&warned);
        assert_eq!(notes.len(), 2);
        assert!(notes[0].contains("2025-02-18") && notes[0].contains("للتقدير فقط"));
        assert!(notes[1].ends_with(": 1"));
        let Some(Cell::Text(words)) = sheets(&warned)[0].rows[0].last().cloned() else {
            panic!("the notes cell is text");
        };
        assert!(words.contains("لا يوجد عقد سارٍ") && words.contains("؛ لا يوجد نوع إجازة سنوية"));
        assert!(!words.contains('_'), "no raw code: {words}");
    }

    /// q1079-1: the file says it as the screen does, each article once.
    #[test]
    fn rules_below_the_law_are_said_in_the_file() {
        let one = |field: &str, article: &str| EosRuleBelowLaw {
            field: field.to_owned(),
            article: article.to_owned(),
        };
        let low = EosLiabilityReport {
            below_law: vec![
                one("first_rate_bp", "84"),
                one("wage_components", "84"),
                one("leave_days_per_month", "111"),
            ],
            ..report(false, &[])
        };
        let notes = notes(&low);
        assert_eq!(notes.len(), 1);
        assert!(notes[0].contains("2025-02-18") && notes[0].contains("(المواد: 111، 84)"));
    }

    /// q1006-8, q1006-9: who is counted with the amount entered, and a past date with the formulas of today.
    #[test]
    fn formulas_are_said_at_the_totals() {
        let mut warned = report(false, &[FORMULA_STOPPED]);
        assert!(notes(&warned)[0].ends_with(": 1"));
        warned.formulas_of_today = true;
        assert_eq!(notes(&warned).len(), 2);
    }
}
