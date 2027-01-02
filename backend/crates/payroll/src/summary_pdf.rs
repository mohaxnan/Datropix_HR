//! The run summary as a PDF (card T-0244 S9), Arabic or English: the summary of [`crate::summary`] (totals by group,
//! one line per item, people and net per payment method, salary destination and kind of employment, the previous
//! locked run with the change) and the people left out per reason ([`crate::exclusions`]). Typeset by the `documents`
//! crate with the layout `summary.typ`; nothing is stored. No employee is named: totals and counts only.
//!
//! Needs `payroll.run.export` (company-wide), the right of the bank file. Any calculated run, a trial run too; a run
//! not locked yet says DRAFT on every page, a trial run says TRIAL. Every file made is audited
//! (`payroll.run.export_summary`: who, which run, format and language); the log names the kind of a failure only.

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::NaiveDate;
use documents::{format_date, format_money};
use kernel::{AppError, Money};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::Payroll;
use crate::columns::{RunColumnGroup, RunGroupTotals};
use crate::exclusions::PayrollExclusionReason;
use crate::group_rights::{GroupRight, on_run};
use crate::payslip_pdf::{PayslipLanguage, PayslipPdf, month_name, too_much_by_hand};
use crate::payslips::{PaymentDestination, PaymentMethod};
use crate::runs::{PayrollRun, RunStatus, load};
use crate::summary::{RunSummary, build};
use people::contracts::EmploymentKind;

/// The layout (Typst source, part of the code).
const LAYOUT: &str = include_str!("summary.typ");

pub const SUMMARY_EXPORTED: Action = Action::new("payroll.run.export_summary");

/// Needs `payroll.run.export`. 404 unknown run (another company's too); 409 `status` NOT_CALCULATED for a DRAFT run.
/// Read in one transaction, typeset after it is closed, audited once the file is made.
pub async fn pdf(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    language: PayslipLanguage,
) -> Result<PayslipPdf, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::Export, run_id).await?;
    let run = load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let company = tenancy::legal_entities::names(&mut tx)
        .await?
        .into_iter()
        .find(|(id, _, _)| *id == run.legal_entity_id)
        .map(|(_, ar, en)| (ar, en))
        .ok_or_else(AppError::internal)?;
    let summary = build(&mut tx, run.clone(), false, &Default::default()).await?;
    let left_out = crate::exclusions::counts_by_reason(&mut tx, run_id).await?;
    tx.commit().await?;
    // No connection is held while it is typeset, and only a file that was made is audited (T-0156).
    let paper = Paper {
        run: &run,
        summary: &summary,
        left_out: &left_out,
        company: &company,
    };
    let inputs = paper.inputs(language, module.today());
    let bytes = render(inputs).await?;
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: SUMMARY_EXPORTED,
            entity_type: "payroll_run",
            entity_id: Some(run_id),
            before: None,
            after: Some(json!({
                "format": "PDF", "language": language, "status": run.status, "is_trial": run.is_trial,
            })),
        },
    )
    .await?;
    tx.commit().await?;
    let trial = if run.is_trial { "-trial" } else { "" };
    Ok(PayslipPdf {
        file_name: format!("payroll-summary-{}{trial}.pdf", run.month),
        bytes,
    })
}

async fn render(inputs: Value) -> Result<Vec<u8>, AppError> {
    tokio::task::spawn_blocking(move || documents::render_pdf(LAYOUT, &inputs))
        .await
        .map_err(|_| AppError::internal())?
        .map_err(|error| {
            // The kind only: never the inputs.
            tracing::error!(error = %error, "payroll run summary render failed");
            AppError::internal()
        })
}

/// Everything the paper shows.
struct Paper<'a> {
    run: &'a PayrollRun,
    summary: &'a RunSummary,
    left_out: &'a [(PayrollExclusionReason, i64)],
    /// (Arabic, English) name of the legal entity.
    company: &'a (String, String),
}

/// Arabic or English.
fn pick(ar: bool, arabic: &str, english: &str) -> String {
    if ar { arabic } else { english }.to_owned()
}

/// An amount with its sign, as one left-to-right piece (inside Arabic text the sign would stand on the wrong side).
fn signed(halalas: i64) -> String {
    let plus = if halalas > 0 { "+" } else { "" };
    format!("\u{2066}{plus}{}\u{2069}", format_money(halalas))
}

fn money(amount: Money) -> String {
    format!("\u{2066}{}\u{2069}", format_money(amount.halalas()))
}

fn status_label(status: RunStatus, ar: bool) -> String {
    match status {
        RunStatus::Draft => pick(ar, "مسودة", "Draft"),
        RunStatus::Calculated => pick(ar, "محسوب", "Calculated"),
        RunStatus::Reviewed => pick(ar, "مرسل للموافقة", "Sent for approval"),
        RunStatus::Approved => pick(ar, "معتمد", "Approved"),
        RunStatus::Locked => pick(ar, "مقفل", "Locked"),
        RunStatus::Skipped => pick(ar, "شهر بلا مسير", "Skipped"),
    }
}

fn group_label(group: RunColumnGroup, ar: bool) -> String {
    match group {
        RunColumnGroup::FixedPay => pick(ar, "الراتب الثابت", "Fixed pay"),
        RunColumnGroup::Addition => pick(ar, "الإضافات", "Additions"),
        RunColumnGroup::Deduction => pick(ar, "الاستقطاعات", "Deductions"),
        RunColumnGroup::Employer => pick(ar, "حصة صاحب العمل", "Employer share"),
        RunColumnGroup::Payment => pick(ar, "الصافي", "Net pay"),
    }
}

fn method_label(method: PaymentMethod, ar: bool) -> String {
    match method {
        PaymentMethod::BankTransfer => pick(ar, "تحويل بنكي", "Bank transfer"),
        PaymentMethod::NoBankAccount => pick(ar, "بلا حساب بنكي", "No bank account"),
    }
}

fn destination_label(destination: PaymentDestination, ar: bool) -> String {
    match destination {
        PaymentDestination::BankAccountKsa => {
            pick(ar, "حساب بنكي في المملكة", "Saudi bank account")
        }
        PaymentDestination::PayrollCard => pick(ar, "بطاقة رواتب", "Payroll card"),
        PaymentDestination::ForeignBankAccount => {
            pick(ar, "حساب بنكي خارج المملكة", "Foreign bank account")
        }
        PaymentDestination::Cash => pick(ar, "نقدًا", "Cash"),
        PaymentDestination::MissingAccount => {
            pick(ar, "بيانات الحساب ناقصة", "Account details missing")
        }
    }
}

fn kind_label(kind: EmploymentKind, ar: bool) -> String {
    match kind {
        EmploymentKind::FullTime => pick(ar, "دوام كامل", "Full time"),
        EmploymentKind::PartTime => pick(ar, "دوام جزئي", "Part time"),
    }
}

fn reason_label(reason: PayrollExclusionReason, ar: bool) -> String {
    match reason {
        PayrollExclusionReason::SalaryHeld => {
            pick(ar, "راتب محجوز بأمر قضائي", "Salary held by a court order")
        }
        PayrollExclusionReason::NoContract => {
            pick(ar, "لا عقد يغطي الشهر", "No contract covers the month")
        }
        PayrollExclusionReason::ContractEnded => pick(
            ar,
            "انتهى العقد قبل الشهر",
            "Contract ended before the month",
        ),
        PayrollExclusionReason::NetZero => pick(ar, "الصافي صفر", "Net pay is zero"),
        PayrollExclusionReason::NetNegative => pick(
            ar,
            "الاستقطاعات أكثر من الاستحقاق",
            "Deductions above the pay",
        ),
    }
}

/// One section of the layout.
fn section(title: String, head: [String; 3], rows: Vec<Value>) -> Value {
    json!({ "title": title, "head": head, "rows": rows })
}

impl Paper<'_> {
    /// The layout inputs. `today` is the day the file is made (Saudi time).
    fn inputs(&self, language: PayslipLanguage, today: NaiveDate) -> Value {
        let ar = language == PayslipLanguage::Ar;
        let s = self.summary;
        let month = month_name(&s.month, language);
        let banner = if self.run.is_trial {
            pick(
                ar,
                "مسير تجريبي — لا يُرسل للموافقة ولا يُقفل ولا يُصرف",
                "TRIAL RUN — never sent for approval, locked or paid",
            )
        } else if self.run.status != RunStatus::Locked {
            pick(
                ar,
                "مسودة — مسير الرواتب لم يُقفل بعد، والمبالغ قابلة للتغيير",
                "DRAFT — the payroll run is not locked yet; amounts may change",
            )
        } else {
            String::new()
        };
        let previous = s.previous.as_ref().map_or_else(
            || pick(ar, "لا يوجد (أول مسير مقفل)", "None (first locked run)"),
            |previous| month_name(&previous.month, language),
        );
        let facts = json!([
            [pick(ar, "الشهر", "Month"), month],
            [pick(ar, "الحالة", "Status"), status_label(s.status, ar)],
            [
                pick(ar, "الموظفون في المسير", "People in the run"),
                s.counts.included.to_string()
            ],
            [
                pick(ar, "المستبعدون", "Left out"),
                s.counts.left_out.to_string()
            ],
            [pick(ar, "المسير السابق", "Previous run"), previous],
            [pick(ar, "تاريخ الإصدار", "Made on"), format_date(today)],
        ]);
        let (company_ar, company_en) = self.company;
        json!({
            "lang": if ar { "ar" } else { "en" },
            "title": pick(ar, "ملخص مسير الرواتب", "Payroll run summary"),
            "company": if ar { company_ar } else { company_en },
            "banner": banner,
            "facts": facts,
            "sections": self.sections(ar),
            "footer": format!(
                "{} · {}",
                pick(ar, "مبالغ بالريال السعودي", "Amounts in Saudi riyals"),
                reference(self.run.id)
            ),
        })
    }

    fn sections(&self, ar: bool) -> Vec<Value> {
        let s = self.summary;
        let people = pick(ar, "الموظفون", "People");
        let net = pick(ar, "الصافي", "Net pay");
        let mut sections = vec![
            totals_section(&s.totals, ar),
            json!({
                "title": pick(ar, "البنود", "Items"),
                "head": [pick(ar, "البند", "Item"), pick(ar, "المجموعة", "Group"), people.clone(),
                         pick(ar, "المبلغ", "Amount")],
                "rows": s.by_item.iter().map(|item| json!([
                    if ar { &item.name_ar } else { &item.name_en },
                    group_label(item.group, ar),
                    item.employee_count.to_string(),
                    money(item.amount),
                ])).collect::<Vec<_>>(),
            }),
        ];
        sections.extend(outside_section(s, ar));
        let head =
            |first: &str, first_en: &str| [pick(ar, first, first_en), people.clone(), net.clone()];
        sections.push(section(
            pick(ar, "حسب طريقة الدفع", "By payment method"),
            head("طريقة الدفع", "Method"),
            s.by_payment_method
                .iter()
                .map(|g| {
                    json!([
                        method_label(g.method, ar),
                        g.people.to_string(),
                        money(g.net)
                    ])
                })
                .collect(),
        ));
        sections.push(section(
            pick(ar, "حسب جهة صرف الراتب", "By salary destination"),
            head("الجهة", "Destination"),
            s.by_salary_destination
                .iter()
                .map(|g| {
                    json!([
                        destination_label(g.destination, ar),
                        g.people.to_string(),
                        money(g.net)
                    ])
                })
                .collect(),
        ));
        sections.push(section(
            pick(ar, "حسب نوع العمل", "By kind of employment"),
            head("النوع", "Kind"),
            s.by_employment_kind
                .iter()
                .map(|g| json!([kind_label(g.kind, ar), g.people.to_string(), money(g.net)]))
                .collect(),
        ));
        let mut left_out: Vec<Value> = self
            .left_out
            .iter()
            .map(|(reason, count)| json!([reason_label(*reason, ar), count.to_string()]))
            .collect();
        left_out.push(json!([
            pick(ar, "المجموع", "Total"),
            s.counts.left_out.to_string()
        ]));
        sections.push(json!({
            "title": pick(ar, "المستبعدون حسب السبب", "Left out by reason"),
            "head": [pick(ar, "السبب", "Reason"), people.clone()],
            "rows": left_out,
        }));
        if let (Some(previous), Some(change)) = (&s.previous, &s.change) {
            let then = &previous.totals;
            let now = &s.totals;
            let row = |label: String, then: String, now: String, change: String| {
                json!([label, then, now, change])
            };
            sections.push(json!({
                "title": pick(ar, "مقارنة بالمسير السابق", "Against the previous run"),
                "head": [String::new(), month_name(&previous.month, if ar { PayslipLanguage::Ar } else { PayslipLanguage::En }),
                         month_name(&s.month, if ar { PayslipLanguage::Ar } else { PayslipLanguage::En }),
                         pick(ar, "الفرق", "Change")],
                "rows": [
                    row(pick(ar, "الإجمالي", "Gross pay"), money(then.gross), money(now.gross), signed(change.gross.halalas())),
                    row(pick(ar, "الاستقطاعات", "Deductions"), money(then.deductions), money(now.deductions),
                        signed(change.deductions.halalas())),
                    row(net.clone(), money(then.net), money(now.net), signed(change.net.halalas())),
                    row(people.clone(), previous.included.to_string(), s.counts.included.to_string(),
                        signed_count(change.included)),
                ],
            }));
            sections.push(json!({
                "title": pick(ar, "تغيّر الموظفين", "Changes of people"),
                "head": [String::new(), people.clone()],
                "rows": [
                    [pick(ar, "جدد في هذا المسير", "New in this run"), change.people_new.to_string()],
                    [pick(ar, "خرجوا من المسير", "No longer in the run"), change.people_removed.to_string()],
                    [pick(ar, "تغيّر راتبهم", "Pay changed"), change.people_changed.to_string()],
                ],
            }));
        }
        sections
    }
}

/// What was recorded in the run and is to be paid by hand outside it (T-0280, s3f-3), after the items and in none of the
/// totals; `None` when there is none. Nothing says that it was handed over. What was recorded too much has rows of its own, and is not
/// taken off the total.
fn outside_section(summary: &RunSummary, ar: bool) -> Option<Value> {
    // By the rows: the total is 0 when there is only an excess.
    if summary.outside_run_items.is_empty() {
        return None;
    }
    let total = summary.outside_run?;
    let mut rows: Vec<Value> = summary
        .outside_run_items
        .iter()
        .flat_map(|item| {
            let name = if ar { &item.name_ar } else { &item.name_en };
            let row = |words: &str, people: i64, amount: Money| {
                (amount.halalas() != 0)
                    .then(|| json!([format!("{name}{words}"), people.to_string(), money(amount)]))
            };
            let less = Money::from_halalas(-item.excess.halalas());
            [
                row("", item.employee_count, item.amount),
                row(too_much_by_hand(ar), item.excess_employee_count, less),
            ]
        })
        .flatten()
        .collect();
    let mut sum = |label: String, amount: Money| rows.push(json!([label, "", money(amount)]));
    let excess = summary
        .outside_run_excess
        .is_some_and(|sum| sum.halalas() > 0);
    let label = if excess {
        pick(
            ar,
            "المجموع دون المبالغ السالبة",
            "Total, without the amounts below zero",
        )
    } else {
        pick(ar, "المجموع", "Total")
    };
    sum(label, total);
    if let Some(left_out) = summary
        .outside_run_left_out
        .filter(|sum| sum.halalas() != 0)
    {
        sum(
            pick(
                ar,
                "منها لموظفين لا يصرف لهم المسير",
                "Of it, for people the run leaves out",
            ),
            left_out,
        );
    }
    Some(section(
        pick(
            ar,
            "إضافات مسجلة تُصرف يدويًا خارج المسير، وليست ضمن أي مجموع في هذا الملخص",
            "Additions on record, to be paid by hand outside the run; in no total of this summary",
        ),
        [
            pick(ar, "البند", "Item"),
            pick(ar, "الموظفون", "People"),
            pick(ar, "المبلغ", "Amount"),
        ],
        rows,
    ))
}

fn totals_section(totals: &RunGroupTotals, ar: bool) -> Value {
    json!({
        "title": pick(ar, "المجاميع", "Totals"),
        "head": [pick(ar, "البند", "Item"), pick(ar, "المبلغ", "Amount")],
        "rows": [
            [group_label(RunColumnGroup::FixedPay, ar), money(totals.fixed_pay)],
            [group_label(RunColumnGroup::Addition, ar), money(totals.additions)],
            [pick(ar, "الإجمالي", "Gross pay"), money(totals.gross)],
            [group_label(RunColumnGroup::Deduction, ar), money(totals.deductions)],
            [pick(ar, "الصافي", "Net pay"), money(totals.net)],
            [group_label(RunColumnGroup::Employer, ar), money(totals.employer)],
        ],
    })
}

/// A count with its sign: `+2`, `-1`, `0`.
fn signed_count(count: i64) -> String {
    let plus = if count > 0 { "+" } else { "" };
    format!("\u{2066}{plus}{count}\u{2069}")
}

/// The printed reference of a run: `PR-` + the first 8 hex digits of its id.
fn reference(id: Uuid) -> String {
    crate::payslip_pdf::reference(id).replacen("PS-", "PR-", 1)
}

#[cfg(test)]
mod tests {
    use kernel::{CivilDate, Timestamp};

    use super::*;
    use crate::calc::LineKind;
    use crate::columns::RunColumn;
    use crate::summary::{
        RunSummaryChange, RunSummaryCounts, RunSummaryDestination, RunSummaryEmploymentKind,
        RunSummaryPaymentMethod, RunSummaryPrevious,
    };

    fn halalas(amount: i64) -> Money {
        Money::from_halalas(amount)
    }

    fn run(status: RunStatus, is_trial: bool) -> PayrollRun {
        let day = |d| CivilDate::from_ymd(2027, 1, d).unwrap();
        let at = Timestamp::from_datetime(chrono::DateTime::UNIX_EPOCH);
        PayrollRun {
            id: Uuid::from_u128(0xABCD_EF01_0000_0000_0000_0000_0000_0001),
            legal_entity_id: Uuid::nil(),
            month: "2027-01".to_owned(),
            period_start: day(1),
            period_end: day(31),
            attendance_window: crate::windows::AttendanceWindow {
                from: day(1),
                to: day(31),
            },
            status,
            skipped_at: None,
            skip_reason: None,
            approval_request_id: None,
            employee_count: 3,
            gross_total: halalas(1_000_000),
            deduction_total: halalas(100_000),
            net_total: halalas(900_000),
            employer_contribution_total: halalas(120_000),
            warning_count: 0,
            needs_recalculation: false,
            recalculation: None,
            calculated_at: Some(at),
            reviewed_at: None,
            approved_at: None,
            locked_at: None,
            created_at: at,
            reopen_count: 0,
            reopened_at: None,
            wps_exported_at: None,
            is_trial,
            payment: None,
            previous_month_skipped: None,
            pay_group_id: uuid::Uuid::nil(),
            pay_group: None,
            nobody_to_pay: false,
            day_rules: Default::default(),
            pay_date: None,
            payslips_shared_from: None,
            last_entry_file: None,
            attendance_source: None,
            unconfirmed_accepted: None,
        }
    }

    fn totals(gross: i64, deductions: i64) -> RunGroupTotals {
        RunGroupTotals {
            fixed_pay: halalas(gross - 50_000),
            additions: halalas(50_000),
            gross: halalas(gross),
            deductions: halalas(deductions),
            net: halalas(gross - deductions),
            employer: halalas(120_000),
            allowances: halalas(0),
            cost: halalas(gross - deductions + 120_000),
            loan_payouts: halalas(0),
            loan_installments: halalas(0),
        }
    }

    fn summary(previous: bool) -> RunSummary {
        let item = |code: &str, kind, group, amount, people| RunColumn {
            code: code.to_owned(),
            kind,
            group,
            name_ar: format!("بند {code}"),
            name_en: format!("Item {code}"),
            amount: halalas(amount),
            employee_count: people,
            loan_types: Vec::new(),
            part: None,
        };
        RunSummary {
            run_id: Uuid::nil(),
            month: "2027-01".to_owned(),
            status: RunStatus::Calculated,
            calculated_at: None,
            totals: totals(1_000_000, 100_000),
            in_run: Some(totals(1_000_000, 100_000)),
            net_plus_employer: Some(halalas(1_020_000)),
            outside_run: Some(halalas(0)),
            outside_run_excess: Some(halalas(0)),
            outside_run_items: Vec::new(),
            outside_run_left_out: Some(halalas(0)),
            by_item: vec![
                item(
                    "BASIC",
                    LineKind::Earning,
                    RunColumnGroup::FixedPay,
                    950_000,
                    3,
                ),
                item(
                    "BONUS",
                    LineKind::Earning,
                    RunColumnGroup::Addition,
                    50_000,
                    1,
                ),
                item(
                    "GOSI",
                    LineKind::Deduction,
                    RunColumnGroup::Deduction,
                    100_000,
                    3,
                ),
            ],
            by_payment_method: vec![RunSummaryPaymentMethod {
                method: PaymentMethod::BankTransfer,
                people: 3,
                net: halalas(900_000),
            }],
            by_salary_destination: vec![RunSummaryDestination {
                destination: PaymentDestination::Cash,
                people: 3,
                net: halalas(900_000),
            }],
            by_employment_kind: vec![RunSummaryEmploymentKind {
                kind: EmploymentKind::PartTime,
                people: 3,
                net: halalas(900_000),
            }],
            counts: RunSummaryCounts {
                included: 3,
                left_out: 1,
            },
            previous: previous.then(|| RunSummaryPrevious {
                run_id: Uuid::nil(),
                month: "2026-12".to_owned(),
                included: 2,
                totals: totals(800_000, 80_000),
                in_run: totals(800_000, 80_000),
                net_plus_employer: halalas(840_000),
            }),
            change: previous.then_some(RunSummaryChange {
                gross: halalas(200_000),
                deductions: halalas(20_000),
                net: halalas(180_000),
                included: 1,
                people_new: 1,
                people_removed: 0,
                people_changed: 2,
            }),
            breakdown_withheld: false,
        }
    }

    fn inputs(run: &PayrollRun, summary: &RunSummary, language: PayslipLanguage) -> Value {
        let company = ("منشأة".to_owned(), "Synthetic Main".to_owned());
        let left_out = [(PayrollExclusionReason::NetZero, 1)];
        Paper {
            run,
            summary,
            left_out: &left_out,
            company: &company,
        }
        .inputs(language, NaiveDate::from_ymd_opt(2027, 2, 2).unwrap())
    }

    fn titles(inputs: &Value) -> Vec<String> {
        inputs["sections"]
            .as_array()
            .unwrap()
            .iter()
            .map(|section| section["title"].as_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn the_paper_shows_totals_items_groups_and_left_out_reasons() {
        let paper = inputs(
            &run(RunStatus::Calculated, false),
            &summary(false),
            PayslipLanguage::En,
        );
        assert_eq!(
            titles(&paper),
            [
                "Totals",
                "Items",
                "By payment method",
                "By salary destination",
                "By kind of employment",
                "Left out by reason"
            ]
        );
        let sections = &paper["sections"];
        assert_eq!(
            sections[0]["rows"][4],
            json!(["Net pay", "\u{2066}9,000.00\u{2069}"])
        );
        assert_eq!(
            sections[1]["rows"][1],
            json!(["Item BONUS", "Additions", "1", "\u{2066}500.00\u{2069}"])
        );
        assert_eq!(sections[3]["rows"][0][0], "Cash");
        assert_eq!(sections[4]["rows"][0][0], "Part time");
        assert_eq!(
            sections[5]["rows"],
            json!([["Net pay is zero", "1"], ["Total", "1"]])
        );
        assert_eq!(paper["facts"][4][1], "None (first locked run)");
        assert_eq!(
            paper["banner"],
            "DRAFT — the payroll run is not locked yet; amounts may change"
        );
        assert_eq!(paper["footer"], "Amounts in Saudi riyals · PR-ABCDEF01");
    }

    #[test]
    fn a_previous_run_adds_the_comparison_and_a_trial_run_says_so() {
        let paper = inputs(
            &run(RunStatus::Calculated, true),
            &summary(true),
            PayslipLanguage::Ar,
        );
        assert_eq!(paper["lang"], "ar");
        assert_eq!(
            paper["banner"],
            "مسير تجريبي — لا يُرسل للموافقة ولا يُقفل ولا يُصرف"
        );
        let sections = paper["sections"].as_array().unwrap();
        assert_eq!(sections.len(), 8);
        assert_eq!(sections[6]["rows"][0][3], "\u{2066}+2,000.00\u{2069}");
        assert_eq!(sections[6]["rows"][3][3], "\u{2066}+1\u{2069}");
        assert_eq!(sections[7]["rows"][2][1], "2");
        let locked = inputs(
            &run(RunStatus::Locked, false),
            &summary(true),
            PayslipLanguage::En,
        );
        assert_eq!(locked["banner"], "");
    }

    /// s3f-3: after the items, in none of the totals, and no word that somebody was paid.
    #[test]
    fn what_is_paid_outside_the_run_stands_apart() {
        let mut found = summary(false);
        found.outside_run = Some(halalas(70_001));
        found.outside_run_items = vec![crate::columns::RunOutsideItem {
            code: "BONUS".to_owned(),
            name_ar: "مكافأة".to_owned(),
            name_en: "Bonus".to_owned(),
            amount: halalas(70_001),
            employee_count: 2,
            excess: halalas(0),
            excess_employee_count: 0,
        }];
        let run = run(RunStatus::Locked, false);
        let paper = inputs(&run, &found, PayslipLanguage::En);
        let outside = &paper["sections"][2];
        assert_eq!(
            outside["title"],
            "Additions on record, to be paid by hand outside the run; in no total of this summary"
        );
        let amount = "\u{2066}700.01\u{2069}";
        assert_eq!(
            outside["rows"],
            json!([["Bonus", "2", amount], ["Total", "", amount]])
        );
        // Nothing else of the paper changes.
        let mut others = paper["sections"].as_array().unwrap().clone();
        others.remove(2);
        let without = inputs(&run, &summary(false), PayslipLanguage::En);
        assert_eq!(json!(others), without["sections"]);

        // What was recorded too much is a row that says why, and is not taken off the total (s3m4-1).
        let mut evened = found.clone();
        evened.outside_run_excess = Some(halalas(70_001));
        evened
            .outside_run_items
            .push(crate::columns::RunOutsideItem {
                code: "ATTENDANCE_DIFFERENCE_2026_11".to_owned(),
                name_ar: "فرق العمل الإضافي".to_owned(),
                name_en: "Overtime difference".to_owned(),
                amount: halalas(0),
                employee_count: 0,
                excess: halalas(70_001),
                excess_employee_count: 1,
            });
        let paper = inputs(&run, &evened, PayslipLanguage::En);
        assert_eq!(
            paper["sections"][2]["rows"],
            json!([
                ["Bonus", "2", amount],
                [
                    "Overtime difference (more on record by hand than is due)",
                    "1",
                    "\u{2066}-700.01\u{2069}"
                ],
                ["Total, without the amounts below zero", "", amount]
            ])
        );

        found.outside_run_left_out = Some(halalas(1));
        let paper = inputs(&run, &found, PayslipLanguage::Ar);
        let rows = paper["sections"][2]["rows"].as_array().unwrap();
        assert_eq!(rows[2][0], "منها لموظفين لا يصرف لهم المسير");
        assert_eq!(rows[2][2], "\u{2066}0.01\u{2069}");
        assert!(documents::render_pdf(LAYOUT, &paper).is_ok());
    }

    #[test]
    fn the_summary_renders_in_both_languages() {
        for language in [PayslipLanguage::Ar, PayslipLanguage::En] {
            for (status, trial, previous) in [
                (RunStatus::Calculated, true, false),
                (RunStatus::Locked, false, true),
            ] {
                let paper = inputs(&run(status, trial), &summary(previous), language);
                let pdf = documents::render_pdf(LAYOUT, &paper)
                    .unwrap_or_else(|e| panic!("{language:?} {status:?}: {e:?}"));
                assert!(pdf.starts_with(b"%PDF-"));
            }
        }
    }
}
