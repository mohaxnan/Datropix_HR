//! Outstanding loans (card T-0129): every ACTIVE loan and salary advance of the employees in scope,
//! with what is repaid and still open. Needs `reports.loans.read` AND `loans.loan.read`.

use std::collections::BTreeMap;

use access::Caller;
use audit::RequestMeta;
use chrono::Datelike;
use kernel::{AppError, CivilDate, Money};
use loans::loans::LoanKind;
use loans::types::LoanTypeRef;
use serde::Serialize;
use uuid::Uuid;

use crate::xlsx::{Cell, Sheet, column};
use crate::{
    Figures, Opened, ReportCode, ReportEmployee, ReportFile, ReportFilter, Reports, count, roster,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanRow {
    pub employee: ReportEmployee,
    pub loan_id: Uuid,
    pub kind: LoanKind,
    /// The company's type, by the names it has today. Always sent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loan_type: Option<LoanTypeRef>,
    pub principal: Money,
    pub installment_count: i32,
    /// Deducted by payroll or settled.
    pub repaid: Money,
    /// Forgiven by the company (T-0279 S4) while a payroll run still deducts the rest; not in `repaid`. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub forgiven: Money,
    /// 0 while the loan is not paid out.
    pub outstanding: Money,
    /// Approved but not paid out yet: the amount to pay out. Left out for a paid-out loan.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub awaiting_payout: Option<Money>,
    pub open_installments: i32,
    /// `YYYY-MM` of the next scheduled installment.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub next_due_month: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanKindTotal {
    pub kind: LoanKind,
    pub loan_count: i64,
    pub principal: Money,
    pub outstanding: Money,
    /// Approved but not paid out yet, not part of `outstanding`. Left out when there is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub awaiting_payout: Option<Money>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoansReport {
    /// The state is the current one (today).
    pub as_of: CivilDate,
    pub loan_count: i64,
    /// Employees with at least one active loan.
    pub employee_count: i64,
    pub outstanding_total: Money,
    /// Approved but not paid out yet, not part of `outstanding_total`. Left out when there is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub awaiting_payout_total: Option<Money>,
    pub by_kind: Vec<LoanKindTotal>,
    /// By employee code.
    pub items: Vec<LoanRow>,
}

/// Needs `reports.loans.read` and `loans.loan.read`.
pub async fn get(
    reports: &Reports,
    caller: &Caller<'_>,
    filter: &ReportFilter,
) -> Result<LoansReport, AppError> {
    let mut opened = reports.open(caller, ReportCode::Loans).await?;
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
    let mut opened = reports.open(caller, ReportCode::Loans).await?;
    let report = build(&mut opened, filter).await?;
    let figures = Figures {
        used: filter.used(None, Some(report.as_of)),
        notes: vec![],
        sheets: sheets(&report),
    };
    reports
        .export(opened, caller, meta, ReportCode::Loans, filter, figures)
        .await
}

async fn build(opened: &mut Opened, filter: &ReportFilter) -> Result<LoansReport, AppError> {
    let today = opened.today;
    // Former employees can still owe an ACTIVE loan: everyone hired by today.
    let since = chrono::NaiveDate::from_ymd_opt(1900, 1, 1).unwrap_or(today);
    let employees = roster(opened, filter, since, today).await?;
    let ids: Vec<Uuid> = employees.iter().map(|e| e.id).collect();
    let positions = loans::reporting::active_loans(&mut opened.tx, &ids).await?;
    let people: BTreeMap<Uuid, ReportEmployee> = employees
        .iter()
        .map(|e| (e.id, ReportEmployee::from(e)))
        .collect();
    let mut items: Vec<LoanRow> = positions
        .into_iter()
        .filter_map(|p| {
            people.get(&p.employee_id).map(|employee| LoanRow {
                employee: employee.clone(),
                loan_id: p.loan_id,
                kind: p.kind,
                loan_type: p.loan_type,
                principal: Money::from_halalas(p.principal),
                installment_count: p.installment_count,
                repaid: Money::from_halalas(p.repaid),
                forgiven: Money::from_halalas(p.forgiven),
                outstanding: Money::from_halalas(p.outstanding),
                awaiting_payout: p.awaiting_payout.map(Money::from_halalas),
                open_installments: p.open_installments,
                next_due_month: p
                    .next_due_month
                    .map(|m| format!("{:04}-{:02}", m.year(), m.month())),
            })
        })
        .collect();
    items.sort_by(|a, b| a.employee.employee_code.cmp(&b.employee.employee_code));
    let by_kind = [LoanKind::Loan, LoanKind::Advance]
        .into_iter()
        .map(|kind| {
            let rows: Vec<&LoanRow> = items.iter().filter(|r| r.kind == kind).collect();
            LoanKindTotal {
                kind,
                loan_count: count(rows.len()),
                principal: Money::from_halalas(rows.iter().map(|r| r.principal.halalas()).sum()),
                outstanding: Money::from_halalas(
                    rows.iter().map(|r| r.outstanding.halalas()).sum(),
                ),
                awaiting_payout: awaiting_payout(rows.iter().copied()),
            }
        })
        .collect();
    let mut borrowers: Vec<Uuid> = items.iter().map(|r| r.employee.id).collect();
    borrowers.sort_unstable();
    borrowers.dedup();
    Ok(LoansReport {
        as_of: CivilDate::from_naive(today),
        loan_count: count(items.len()),
        employee_count: count(borrowers.len()),
        outstanding_total: Money::from_halalas(items.iter().map(|r| r.outstanding.halalas()).sum()),
        awaiting_payout_total: awaiting_payout(items.iter()),
        by_kind,
        items,
    })
}

/// The sum over the loans not paid out yet; `None` when every loan is paid out.
fn awaiting_payout<'a>(rows: impl Iterator<Item = &'a LoanRow>) -> Option<Money> {
    rows.filter_map(|r| r.awaiting_payout)
        .map(Money::halalas)
        .reduce(|a, b| a + b)
        .map(Money::from_halalas)
}

fn kind_label(kind: LoanKind) -> &'static str {
    match kind {
        LoanKind::Loan => "سلفة",
        LoanKind::Advance => "سلفة على الراتب",
    }
}

fn sheets(report: &LoansReport) -> Vec<Sheet> {
    let rows = report
        .items
        .iter()
        .map(|item| {
            let mut row = item.employee.cells().to_vec();
            row.extend([
                match &item.loan_type {
                    Some(own) => Cell::text(own.name_ar.as_str()),
                    None => Cell::text(kind_label(item.kind)),
                },
                Cell::Money(item.principal.halalas()),
                Cell::Int(i64::from(item.installment_count)),
                Cell::Money(item.repaid.halalas()),
                Cell::Money(item.outstanding.halalas()),
                Cell::Int(i64::from(item.open_installments)),
                Cell::opt_text(item.next_due_month.as_deref()),
                Cell::Money(item.awaiting_payout.map_or(0, Money::halalas)),
                Cell::Money(item.forgiven.halalas()),
            ]);
            row
        })
        .collect();
    let totals = report
        .by_kind
        .iter()
        .map(|t| {
            vec![
                Cell::text(kind_label(t.kind)),
                Cell::Int(t.loan_count),
                Cell::Money(t.principal.halalas()),
                Cell::Money(t.outstanding.halalas()),
                Cell::Money(t.awaiting_payout.map_or(0, Money::halalas)),
            ]
        })
        .collect();
    vec![
        Sheet {
            name: "السلف القائمة",
            columns: vec![
                column("الرقم الوظيفي", 12.0),
                column("الاسم", 30.0),
                column("الإدارة", 20.0),
                column("النوع", 12.0),
                column("أصل المبلغ", 14.0),
                column("عدد الأقساط", 10.0),
                column("المسدد", 14.0),
                column("المتبقي", 14.0),
                column("الأقساط المتبقية", 10.0),
                column("القسط القادم", 10.0),
                column("بانتظار الصرف", 14.0),
                column("معفى عنه", 14.0),
            ],
            rows,
        },
        Sheet {
            name: "حسب النوع",
            columns: vec![
                column("النوع", 14.0),
                column("العدد", 10.0),
                column("أصل المبلغ", 14.0),
                column("المتبقي", 14.0),
                column("بانتظار الصرف", 14.0),
            ],
            rows: totals,
        },
    ]
}
