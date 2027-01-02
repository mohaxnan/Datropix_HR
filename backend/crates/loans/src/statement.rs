//! The loan statement as a PDF (card T-0154, spec 13 §5 «كشف السلفة», §7 «إفادة سداد» once
//! repaid, never when a part was forgiven), Arabic or English, rendered on demand by the `documents` crate with `statement.typ`;
//! nothing is stored. Needs `loans.loan.read` on the employee and an approved loan. Audited.
//! Reasons and notes are never printed.

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use kernel::AppError;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::loans::{InstallmentState, Loan, LoanKind, LoanStage, load, parse_month};
use crate::{LOAN_READ, Loans, require_on_employee};

/// The statement layout (Typst source, part of the code).
pub const LAYOUT: &str = include_str!("statement.typ");
pub const STATEMENT_DOWNLOADED: Action = Action::new("loans.loan.statement");

/// The language of a loan statement PDF.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StatementLanguage {
    #[default]
    Ar,
    En,
}

/// A rendered statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementPdf {
    pub file_name: String,
    pub bytes: Vec<u8>,
}

fn pick(language: StatementLanguage, ar: &str, en: &str) -> String {
    match language {
        StatementLanguage::Ar => ar.to_owned(),
        StatementLanguage::En => en.to_owned(),
    }
}

fn month_label(month: &str, language: StatementLanguage) -> String {
    const NAMES: [(&str, &str); 12] = [
        ("يناير", "January"),
        ("فبراير", "February"),
        ("مارس", "March"),
        ("أبريل", "April"),
        ("مايو", "May"),
        ("يونيو", "June"),
        ("يوليو", "July"),
        ("أغسطس", "August"),
        ("سبتمبر", "September"),
        ("أكتوبر", "October"),
        ("نوفمبر", "November"),
        ("ديسمبر", "December"),
    ];
    let Some(date) = parse_month(month) else {
        return month.to_owned();
    };
    let index = usize::try_from(chrono::Datelike::month0(&date)).unwrap_or(0);
    let (ar, en) = NAMES[index.min(11)];
    format!(
        "{} {}",
        pick(language, ar, en),
        chrono::Datelike::year(&date)
    )
}

fn state_label(state: InstallmentState, language: StatementLanguage) -> String {
    let (ar, en) = match state {
        InstallmentState::Scheduled => ("مجدول", "Scheduled"),
        InstallmentState::InRun => ("في مسير قيد الاحتساب", "In a run being calculated"),
        InstallmentState::Deducted => ("مخصوم", "Deducted"),
        InstallmentState::Carried => ("مُرحَّل (حد نصف الأجر)", "Carried (half-wage cap)"),
        InstallmentState::Postponed => ("مؤجَّل", "Postponed"),
        InstallmentState::SettledEarly => ("سُدّد مبكراً", "Settled early"),
        InstallmentState::SettledEos => ("سُدّد من التسوية النهائية", "Settled at end of service"),
        InstallmentState::Forgiven => ("معفى عنه", "Forgiven"),
        InstallmentState::Cancelled => ("ملغى", "Cancelled"),
        InstallmentState::Rescheduled => ("ملغى (إعادة جدولة)", "Cancelled (rescheduled)"),
    };
    pick(language, ar, en)
}

/// The layout inputs (pure; unit-tested).
pub fn layout_inputs(
    loan: &Loan,
    company: &str,
    employee_name: &str,
    employee_code: &str,
    language: StatementLanguage,
    today: chrono::NaiveDate,
) -> Value {
    let money = documents::format_money;
    let repaid = loan.stage == LoanStage::Repaid;
    let title = if repaid {
        pick(language, "إفادة سداد", "Repayment certificate")
    } else {
        pick(language, "كشف السلفة", "Loan statement")
    };
    // The company's own name of it; the kind only without one.
    let kind = match loan.kind {
        LoanKind::Loan => pick(language, "سلفة (أقساط)", "Loan (instalments)"),
        LoanKind::Advance => pick(language, "سلفة على الراتب", "Salary advance"),
    };
    let kind = loan.loan_type.as_ref().map_or(kind, |one| {
        pick(language, one.name_ar.as_str(), one.name_en.as_str())
    });
    let currency = pick(language, "ر.س", "SAR");
    let mut facts = vec![
        json!([pick(language, "الموظف", "Employee"), employee_name]),
        json!([
            pick(language, "الرقم الوظيفي", "Employee no."),
            employee_code
        ]),
        json!([pick(language, "النوع", "Type"), kind]),
        json!([
            pick(language, "المبلغ", "Amount"),
            format!("{} {currency}", money(loan.principal.halalas()))
        ]),
    ];
    if let Some(paid) = &loan.disbursement {
        facts.push(json!([
            pick(language, "تاريخ الصرف", "Paid out on"),
            documents::format_date(paid.paid_on.as_naive())
        ]));
    }
    facts.push(json!([
        pick(language, "تاريخ الإصدار", "Issued on"),
        documents::format_date(today)
    ]));
    let mut rows: Vec<(&str, Value)> = loan
        .installments
        .iter()
        .filter(|i| {
            !matches!(
                i.state,
                InstallmentState::Rescheduled | InstallmentState::Cancelled
            )
        })
        .map(|i| {
            let row = json!([
                month_label(&i.due_month, language),
                money(i.amount.halalas()),
                state_label(i.state, language)
            ]);
            (i.due_month.as_str(), row)
        })
        .collect();
    rows.extend(loan.skipped_months.iter().map(|skip| {
        let row = json!([
            month_label(&skip.month, language),
            money(0),
            pick(language, "متخطّى", "Skipped")
        ]);
        (skip.month.as_str(), row)
    }));
    rows.sort_by_key(|(month, _)| *month);
    let rows: Vec<Value> = rows.into_iter().map(|(_, row)| row).collect();
    let mut totals = vec![
        json!([
            pick(language, "المسدَّد", "Repaid"),
            format!("{} {currency}", money(loan.repaid.halalas()))
        ]),
        json!([
            pick(language, "المتبقي", "Outstanding"),
            format!("{} {currency}", money(loan.outstanding.halalas()))
        ]),
    ];
    if loan.forgiven.halalas() > 0 {
        let label = pick(language, "معفى عنه (لم يُسدَّد)", "Forgiven (not repaid)");
        let amount = format!("{} {currency}", money(loan.forgiven.halalas()));
        totals.insert(1, json!([label, amount]));
    }
    if let Some(amount) = loan.awaiting_payout_amount {
        totals.push(json!([
            pick(language, "بانتظار الصرف", "Not paid out yet"),
            format!("{} {currency}", money(amount.halalas()))
        ]));
    }
    json!({
        "lang": pick(language, "ar", "en"),
        "title": title,
        "company": company,
        "facts": facts,
        "headers": [
            pick(language, "راتب شهر", "Pay month"),
            pick(language, "المبلغ", "Amount"),
            pick(language, "الحالة", "State"),
        ],
        "rows": rows,
        "totals": totals,
        "footer": pick(
            language,
            "مستند صادر من النظام دون توقيع. لا يتضمن أي تحويل مالي.",
            "System-generated document without signature. It moves no money.",
        ),
    })
}

/// Renders the statement of `loan_id`.
pub async fn pdf(
    module: &Loans,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    loan_id: Uuid,
    language: StatementLanguage,
) -> Result<StatementPdf, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, LOAN_READ).await?;
    let loan = load(&mut tx, loan_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    require_on_employee(&mut tx, caller, LOAN_READ, loan.employee_id).await?;
    if matches!(
        loan.stage,
        LoanStage::AwaitingApproval | LoanStage::Rejected
    ) {
        return Err(crate::conflict(
            "A statement exists once the loan is approved.",
            "status",
            "NOT_APPROVED",
        ));
    }
    let today = module.today();
    let facts = people::letters::letter_facts(&mut tx, loan.employee_id, today)
        .await?
        .ok_or_else(AppError::internal)?;
    let company = tenancy::legal_entities::names(&mut tx)
        .await?
        .into_iter()
        .find(|(id, _, _)| *id == facts.legal_entity_id)
        .map(|(_, ar, en)| pick(language, &ar, &en))
        .unwrap_or_default();
    let name = pick(language, &facts.full_name_ar, &facts.full_name_en);
    let inputs = layout_inputs(
        &loan,
        &company,
        &name,
        &facts.employee_code,
        language,
        today,
    );
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: STATEMENT_DOWNLOADED,
            entity_type: "loan",
            entity_id: Some(loan_id),
            before: None,
            after: Some(json!({ "language": language, "stage": loan.stage })),
        },
    )
    .await?;
    tx.commit().await?;
    let bytes = tokio::task::spawn_blocking(move || documents::render_pdf(LAYOUT, &inputs))
        .await
        .map_err(|_| AppError::internal())?
        .map_err(|error| {
            // The kind only: never the inputs (personal data).
            tracing::error!(error = %error, "loan statement render failed");
            AppError::internal()
        })?;
    Ok(StatementPdf {
        file_name: format!("loan-statement-{}.pdf", &loan_id.simple().to_string()[..8]),
        bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn months_are_named_in_both_languages() {
        assert_eq!(month_label("2027-01", StatementLanguage::Ar), "يناير 2027");
        assert_eq!(
            month_label("2027-10", StatementLanguage::En),
            "October 2027"
        );
        assert_eq!(month_label("bad", StatementLanguage::En), "bad");
    }

    #[test]
    fn the_layout_compiles_with_the_bundled_fonts() {
        let inputs = json!({
            "lang": "ar", "title": "كشف السلفة", "company": "شركة تجريبية",
            "facts": [["الموظف", "موظف تجريبي"], ["النوع", "سلفة"]],
            "headers": ["راتب شهر", "المبلغ", "الحالة"],
            "rows": [["يناير 2027", "500.00", "مخصوم"]],
            "totals": [["المسدَّد", "500.00 ر.س"], ["المتبقي", "0.00 ر.س"]],
            "footer": "تجريبي",
        });
        let pdf = documents::render_pdf(LAYOUT, &inputs).unwrap();
        assert!(pdf.starts_with(b"%PDF"));
    }
}
