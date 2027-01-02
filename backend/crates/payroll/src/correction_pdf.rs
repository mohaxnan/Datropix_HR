//! The paper of a payslip correction (card T-0203), Arabic or English: what was paid, what is right and the
//! difference of every changed line, the totals, the reason, which run settles it, places to sign. Typeset by
//! the `documents` crate with the layout `correction.typ`; nothing is stored.

use chrono::NaiveDate;
use documents::{format_date, format_money};
use kernel::AppError;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::calc::{LineKind, LineUnit};
use crate::corrections::{
    PayslipCorrection, PayslipCorrectionCancelReason, PayslipCorrectionFigures,
    PayslipCorrectionLine, PayslipCorrectionStatus, PayslipCorrectionWaitsFor,
};
use crate::payslip_pdf::{self, PayslipHeader, PayslipLanguage, month_name};
use crate::runs::RunStatus;

/// The layout (Typst source, part of the code).
const LAYOUT: &str = include_str!("correction.typ");

/// The printed reference: `PC-` + the first 8 hex digits of the correction's id.
pub(crate) fn reference(id: Uuid) -> String {
    payslip_pdf::reference(id).replacen("PS-", "PC-", 1)
}

/// An amount with its sign. The sign and the number are one left-to-right piece: inside Arabic text the
/// sign would stand on the wrong side.
fn signed(halalas: i64) -> String {
    let plus = if halalas > 0 { "+" } else { "" };
    format!("\u{2066}{plus}{}\u{2069}", format_money(halalas))
}

/// An amount of a line with its days or minutes, when it is counted.
fn counted(amount: i64, quantity: Option<String>, unit: Option<LineUnit>, ar: bool) -> String {
    let unit = match (unit, ar) {
        (Some(LineUnit::Days), true) => "يوم",
        (Some(LineUnit::Days), false) => "days",
        (Some(LineUnit::Minutes), true) => "دقيقة",
        (Some(LineUnit::Minutes), false) => "min",
        (None, _) => return format_money(amount),
    };
    match quantity {
        Some(quantity) => format!("{} ({quantity} {unit})", format_money(amount)),
        None => format_money(amount),
    }
}

fn row(line: &PayslipCorrectionLine, ar: bool) -> Value {
    let side = |amount: i64, quantity: Option<i64>, x100: Option<i64>| {
        let exact = x100.map(payslip_pdf::days_text);
        let quantity = exact.or_else(|| quantity.map(|whole| whole.to_string()));
        counted(amount, quantity, line.unit, ar)
    };
    json!([
        if ar { &line.name_ar } else { &line.name_en },
        side(
            line.wrong_amount.halalas(),
            line.wrong_quantity,
            line.wrong_quantity_x100
        ),
        side(
            line.right_amount.halalas(),
            line.right_quantity,
            line.right_quantity_x100
        ),
        signed(line.difference.halalas()),
    ])
}

fn totals(figures: &PayslipCorrectionFigures, ar: bool, old_words: bool) -> Vec<Value> {
    let f = figures;
    let rows = [
        (
            "إجمالي الاستحقاقات",
            "Gross pay",
            f.wrong_gross,
            f.right_gross,
            1,
        ),
        // Less deducted is in his favour.
        (
            if old_words {
                "إجمالي الحسميات"
            } else {
                "إجمالي الخصومات"
            },
            "Total deductions",
            f.wrong_deductions,
            f.right_deductions,
            -1,
        ),
        ("صافي الراتب", "Net pay", f.wrong_net, f.right_net, 1),
    ];
    rows.into_iter()
        .map(|(name_ar, name_en, wrong, right, sign)| {
            json!([
                if ar { name_ar } else { name_en },
                format_money(wrong.halalas()),
                format_money(right.halalas()),
                signed(sign * (right.halalas() - wrong.halalas())),
            ])
        })
        .collect()
}

/// Which run settled how much, and what is still to come.
fn notes(correction: &PayslipCorrection, language: PayslipLanguage) -> Vec<String> {
    let ar = language == PayslipLanguage::Ar;
    let against = correction.figures.net_difference.is_negative();
    let mut notes: Vec<String> = correction
        .settlements
        .iter()
        // A run that only names hours paid by hand has nothing of the difference.
        .filter(|part| part.amount.halalas() != 0)
        .map(|part| {
            let month = month_name(&part.month, language);
            let amount = format_money(part.amount.halalas());
            let done = part.run_status == RunStatus::Locked;
            match (ar, against, done) {
                (true, false, true) => format!("صُرف {amount} ريال في مسير {month}."),
                (true, true, true) => format!("حُسم {amount} ريال في مسير {month}."),
                (true, _, false) => {
                    format!("{amount} ريال في مسير {month}، ولم يُقفل هذا المسير بعد.")
                }
                (false, false, true) => format!("SAR {amount} paid in the {month} run."),
                (false, true, true) => format!("SAR {amount} deducted in the {month} run."),
                (false, _, false) => {
                    format!("SAR {amount} in the {month} run, which is not locked yet.")
                }
            }
        })
        .collect();
    let rest = match (correction.waits_for, ar) {
        (None, _) => None,
        (Some(PayslipCorrectionWaitsFor::NextRun), true) => {
            Some("ما لم يُسوَّ من الفرق يدخل في أول مسير لاحق مفتوح.")
        }
        (Some(PayslipCorrectionWaitsFor::NextRun), false) => {
            Some("What is not settled yet goes into the next open payroll run.")
        }
        (Some(PayslipCorrectionWaitsFor::FinalSettlement), true) => {
            Some("انتهت خدمة الموظف: يُسوّى الفرق في المخالصة النهائية.")
        }
        (Some(PayslipCorrectionWaitsFor::FinalSettlement), false) => {
            Some("The employee has left: the difference belongs in the final settlement.")
        }
    };
    notes.extend(rest.map(str::to_owned));
    let by_hand = correction.salary_change.and_then(|one| one.outside_run);
    if let Some(hours) = by_hand {
        let amount = signed(hours.difference.halalas());
        notes.push(if ar {
            format!("فرق ساعات العمل الإضافي المصروفة يدويًا: {amount} ريال. ليس في المبالغ أعلاه ولا يُصرف في المسير.")
        } else {
            format!("Overtime that was paid by hand: SAR {amount} of difference. It is in no amount above, and no run pays it.")
        });
    }
    if correction.cancel_reason == Some(PayslipCorrectionCancelReason::FinalSettlement) {
        notes.push(if ar {
            "انتهت خدمة الموظف، وسُوّي المتبقي من الفرق في المخالصة النهائية.".to_owned()
        } else {
            "The employee has left, and the rest of the difference was settled in the final settlement."
                .to_owned()
        });
    }
    if let Some(day) = correction.consent_on {
        let day = format_date(day.as_naive());
        notes.push(if ar {
            format!("تاريخ موافقة الموظف الكتابية على الخصم: {day}.")
        } else {
            format!("The employee agreed to the deduction in writing on {day}.")
        });
    }
    let employer = correction.figures.employer_difference.halalas();
    if employer != 0 {
        let amount = signed(employer);
        notes.push(if ar {
            format!("فرق حصة المنشأة في التأمينات الاجتماعية: {amount} ريال (لا يمس راتب الموظف).")
        } else {
            format!(
                "Employer's social insurance share: SAR {amount} (does not touch the employee's pay)."
            )
        });
    }
    notes
}

/// The layout inputs of `correction`. `generated_on` is today (Saudi time).
pub(crate) fn inputs(
    correction: &PayslipCorrection,
    header: &PayslipHeader,
    language: PayslipLanguage,
    generated_on: NaiveDate,
) -> Value {
    let ar = language == PayslipLanguage::Ar;
    let pick = |a: &str, e: &str| if ar { a.to_owned() } else { e.to_owned() };
    let difference = correction.figures.net_difference.halalas();
    let banner = match correction.status {
        PayslipCorrectionStatus::Cancelled => pick("مُلغى — لا يُعمل به", "CANCELLED — not valid"),
        PayslipCorrectionStatus::Waiting | PayslipCorrectionStatus::InRun => pick(
            "لم يُسوَّ الفرق كاملًا بعد",
            "The difference is not settled in full yet",
        ),
        PayslipCorrectionStatus::Settled => String::new(),
    };
    let net_label = if difference < 0 {
        pick("مستحق على الموظف", "Owed by the employee")
    } else {
        pick("مستحق للموظف", "Owed to the employee")
    };
    let made_by = correction.created_by.as_ref().map_or("—", |person| {
        if ar {
            person.full_name_ar.as_str()
        } else {
            person.full_name_en.as_str()
        }
    });
    let changed = correction.figures.lines.iter().filter(|line| {
        // The employer's share is a note: it is no part of his pay.
        line.kind != LineKind::Employer && line.changed()
    });
    let rows: Vec<Value> = changed.map(|line| row(line, ar)).collect();
    let date = format_date(generated_on);
    json!({
        "lang": if ar { "ar" } else { "en" },
        "title": pick("تصحيح قسيمة راتب", "Payslip correction"),
        "company": pick(&header.company_ar, &header.company_en),
        "banner": banner,
        "facts": [
            [pick("الموظف", "Employee"), pick(&header.employee_name_ar, &header.employee_name_en)],
            [pick("الرقم الوظيفي", "Employee code"), header.employee_code.clone()],
            [pick("شهر القسيمة", "Month of the payslip"), month_name(&correction.month, language)],
            [pick("رقم التصحيح", "Correction no."), correction.seq.to_string()],
            [pick("أعدّه", "Prepared by"), made_by.to_owned()],
            [pick("تاريخه", "On"), saudi_date(correction)],
        ],
        "head": [
            pick("البند", "Item"), pick("ما صُرف", "Paid"), pick("الصحيح", "Right"),
            pick("الفرق", "Difference"),
        ],
        "rows": rows,
        "totals": totals(&correction.figures, ar, header.old_words()),
        "net_label": net_label,
        "net": format_money(difference.abs()),
        "currency": pick("ريال", "SAR"),
        "reason_label": pick("سبب التصحيح", "Reason"),
        "reason": correction.reason,
        "notes": notes(correction, language),
        "signatures": [
            pick("أعدّه", "Prepared by"), pick("اعتمده", "Approved by"),
            pick("توقيع الموظف", "Employee's signature"),
        ],
        "footer": if ar {
            format!("أُصدر في {date} · المرجع {}", reference(correction.id))
        } else {
            format!("Generated {date} · Ref. {}", reference(correction.id))
        },
    })
}

fn saudi_date(correction: &PayslipCorrection) -> String {
    format_date(approvals::saudi_date(correction.created_at.as_datetime()))
}

/// The Typst compile on a blocking thread; no database access.
pub(crate) async fn render(inputs: Value) -> Result<Vec<u8>, AppError> {
    tokio::task::spawn_blocking(move || documents::render_pdf(LAYOUT, &inputs))
        .await
        .map_err(|_| AppError::internal())?
        .map_err(|error| {
            // The kind only: never the inputs (personal data).
            tracing::error!(error = %error, "payslip correction render failed");
            AppError::internal()
        })
}

#[cfg(test)]
mod tests {
    use kernel::{CivilDate, EmployeeRef, Money, Timestamp};

    use super::*;
    use crate::corrections::PayslipCorrectionSettlement;

    fn person(name_ar: &str, name_en: &str) -> EmployeeRef {
        EmployeeRef {
            id: Uuid::nil(),
            employee_code: "E1".to_owned(),
            full_name_ar: name_ar.to_owned(),
            full_name_en: name_en.to_owned(),
        }
    }

    fn line(code: &str, kind: LineKind, wrong: i64, right: i64) -> PayslipCorrectionLine {
        let money = Money::from_halalas;
        PayslipCorrectionLine {
            code: code.to_owned(),
            kind,
            name_ar: "حسم الغياب".to_owned(),
            name_en: "Absence".to_owned(),
            wrong_amount: money(wrong),
            right_amount: money(right),
            difference: money(wrong - right),
            wrong_quantity: Some(2),
            // An amount of zero is a line that is not there.
            right_quantity: (right > 0).then_some(2),
            wrong_quantity_x100: None,
            right_quantity_x100: None,
            unit: Some(LineUnit::Days),
        }
    }

    /// 400 SAR of absence that was none; 150 SAR of it paid in a locked run.
    fn correction() -> PayslipCorrection {
        let money = Money::from_halalas;
        PayslipCorrection {
            id: Uuid::from_u128(0xabcdef12_0000_0000_0000_000000000000),
            run_id: Uuid::nil(),
            month: "2026-11".to_owned(),
            employee: person("موظف تجريبي", "Synthetic Employee"),
            seq: 1,
            status: PayslipCorrectionStatus::Waiting,
            figures: PayslipCorrectionFigures {
                lines: vec![
                    line("ABSENCE", LineKind::Deduction, 40_000, 0),
                    line("UNPAID_LEAVE", LineKind::Deduction, 9_000, 9_000),
                ],
                wrong_gross: money(600_000),
                right_gross: money(600_000),
                wrong_deductions: money(40_000),
                right_deductions: money(0),
                wrong_net: money(560_000),
                right_net: money(600_000),
                net_difference: money(40_000),
                employer_difference: money(0),
            },
            still_owed: money(25_000),
            waits_for: Some(PayslipCorrectionWaitsFor::NextRun),
            settlements: vec![PayslipCorrectionSettlement {
                run_id: Uuid::nil(),
                month: "2026-12".to_owned(),
                run_status: RunStatus::Locked,
                amount: money(15_000),
            }],
            reason: "سبب تجريبي للتصحيح <b>#x</b>".to_owned(),
            consent_on: None,
            created_by: Some(person("منشئ", "Maker")),
            // 22:30 UTC is the next day in Riyadh.
            created_at: Timestamp::from_datetime(
                chrono::DateTime::from_timestamp(1_767_220_200, 0).unwrap(),
            ),
            cancelled_at: None,
            cancel_reason: None,
            salary_change: None,
            insurance_fact_changed: false,
        }
    }

    fn header() -> PayslipHeader {
        PayslipHeader {
            company_ar: "شركة المثال للتجارة".to_owned(),
            company_en: "Example Trading Co".to_owned(),
            employee_name_ar: "موظف تجريبي".to_owned(),
            employee_name_en: "Synthetic Employee".to_owned(),
            employee_code: "E1".to_owned(),
            job_title_ar: None,
            job_title_en: None,
            component_names: vec![],
            frozen_names: vec![],
            words: crate::payslips::PRINTED_WORDS,
        }
    }

    fn today() -> NaiveDate {
        CivilDate::from_ymd(2027, 1, 5).unwrap().as_naive()
    }

    #[test]
    fn the_paper_shows_paid_right_and_difference_of_the_changed_lines() {
        let paper = inputs(&correction(), &header(), PayslipLanguage::En, today());
        assert_eq!(
            paper["rows"],
            json!([[
                "Absence",
                "400.00 (2 days)",
                "0.00",
                "\u{2066}+400.00\u{2069}"
            ]])
        );
        assert_eq!(
            paper["totals"][1],
            json!([
                "Total deductions",
                "400.00",
                "0.00",
                "\u{2066}+400.00\u{2069}"
            ])
        );
        assert_eq!(paper["net"], "400.00");
        assert_eq!(paper["net_label"], "Owed to the employee");
        assert_eq!(
            paper["notes"],
            json!([
                "SAR 150.00 paid in the December 2026 run.",
                "What is not settled yet goes into the next open payroll run."
            ])
        );
        assert_eq!(paper["facts"][5][1], "01/01/2026");
        assert!(paper["footer"].as_str().unwrap().contains("PC-ABCDEF12"));
    }

    #[test]
    fn a_cancelled_paper_says_so_and_one_against_him_names_his_consent() {
        let mut against = correction();
        against.status = PayslipCorrectionStatus::Cancelled;
        against.figures.net_difference = Money::from_halalas(-40_000);
        against.consent_on = CivilDate::from_ymd(2026, 12, 20);
        let paper = inputs(&against, &header(), PayslipLanguage::En, today());
        assert_eq!(paper["banner"], "CANCELLED — not valid");
        assert_eq!(paper["net_label"], "Owed by the employee");
        assert_eq!(paper["net"], "400.00");
        assert_eq!(
            paper["notes"][2],
            "The employee agreed to the deduction in writing on 20/12/2026."
        );
    }

    #[tokio::test]
    async fn both_languages_render() {
        for language in [PayslipLanguage::Ar, PayslipLanguage::En] {
            let paper = inputs(&correction(), &header(), language, today());
            let pdf = render(paper).await.unwrap();
            assert!(pdf.starts_with(b"%PDF"));
        }
    }
}
