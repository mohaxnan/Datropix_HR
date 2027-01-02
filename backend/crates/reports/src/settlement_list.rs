//! The list of settlements as a workbook (T-0290 S-D): one row a settlement, the rows, filters and order of the list
//! ([`eos::settlement_list`]). No note, no payment reference and no reason.

use access::Caller;
use audit::RequestMeta;
use chrono::NaiveDate;
use eos::Eos;
use eos::settlement_list::{self, SettlementFilter};
use eos::settlements::{Settlement, SettlementStatus};
use kernel::{AppError, Timestamp};
use loans::loans::PayoutMethod;

use crate::ReportFile;
use crate::request_words::code_ar;
use crate::xlsx::{Cell, Sheet, column, render};

/// The words of the screen (`packages/i18n/locales/ar/eos.json`).
const fn status_ar(status: SettlementStatus) -> &'static str {
    match status {
        SettlementStatus::Draft => "مسودة",
        SettlementStatus::PendingApproval => "بانتظار الاعتماد",
        SettlementStatus::Confirmed => "معتمدة",
        SettlementStatus::Cancelled => "ملغاة",
    }
}

const fn method_ar(method: PayoutMethod) -> &'static str {
    match method {
        PayoutMethod::BankTransfer => "تحويل بنكي",
        PayoutMethod::Cash => "نقدًا",
        PayoutMethod::Cheque => "شيك",
    }
}

/// The list as an Excel workbook (Arabic). Permission and filters as [`settlement_list::export_rows`]. Audited: without the audit
/// event no file leaves.
pub async fn export(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    filter: &SettlementFilter,
) -> Result<ReportFile, AppError> {
    let items = settlement_list::export_rows(module, caller, filter).await?;
    let today = module.today();
    let row_count = items.len();
    let book = [sheet(&items, today)];
    let bytes = tokio::task::spawn_blocking(move || render(&book))
        .await
        .map_err(|_| AppError::internal())??;
    settlement_list::record_export(module, caller, meta, filter, row_count).await?;
    Ok(ReportFile {
        file_name: format!("settlements-{today}.xlsx"),
        bytes,
        row_count,
    })
}

fn day(at: Timestamp) -> Cell {
    Cell::Date(approvals::saudi_date(at.as_datetime()))
}

fn sheet(items: &[Settlement], today: NaiveDate) -> Sheet {
    let rows = items
        .iter()
        .map(|item| {
            let person = item.employee.as_ref();
            let payment = item.payment.as_ref();
            vec![
                Cell::opt_text(person.map(|p| p.employee_code.as_str())),
                Cell::opt_text(person.map(|p| p.full_name_ar.as_str())),
                Cell::opt_text(person.map(|p| p.full_name_en.as_str())),
                Cell::text(code_ar(
                    "termination_type",
                    item.termination_type.db_value(),
                )),
                Cell::Date(item.last_working_day.as_naive()),
                Cell::text(status_ar(item.status)),
                day(item.created_at),
                Cell::opt_date(item.due_by.map(|d| d.as_naive())),
                if settlement_list::is_overdue(item, today) {
                    Cell::text("نعم")
                } else {
                    Cell::Empty
                },
                Cell::Money(item.wage_base.halalas()),
                Cell::Money(item.award_calculated.halalas()),
                Cell::Money(item.award_amount.halalas()),
                Cell::Money(item.leave_calculated.halalas()),
                Cell::Money(item.leave_encashment.halalas()),
                Cell::Money(item.notice_pay.halalas()),
                Cell::Money(item.compensation.halalas()),
                Cell::Money(item.additions_total.halalas()),
                Cell::Money(item.attendance_to_pay.halalas()),
                Cell::Money(item.salary_to_pay.halalas()),
                Cell::Money(item.loan_deduction.halalas()),
                Cell::Money(item.custody_deduction.halalas()),
                Cell::Money(item.notice_owed.halalas()),
                Cell::Money(item.deductions_total.halalas()),
                Cell::Money(item.attendance_to_take.halalas()),
                Cell::Money(item.salary_to_take.halalas()),
                Cell::Money(item.net_amount.halalas()),
                Cell::opt_date(payment.map(|p| p.paid_on.as_naive())),
                Cell::opt_text(payment.map(|p| method_ar(p.method))),
            ]
        })
        .collect();
    Sheet {
        name: "المخالصات",
        columns: vec![
            column("الرقم الوظيفي", 12.0),
            column("الموظف", 30.0),
            column("الاسم بالإنجليزية", 30.0),
            column("سبب انتهاء الخدمة", 28.0),
            column("آخر يوم عمل", 12.0),
            column("الحالة", 16.0),
            column("تاريخ الإنشاء", 12.0),
            column("آخر موعد للدفع", 14.0),
            column("متأخرة", 8.0),
            column("الأجر الشهري", 14.0),
            column("المكافأة المحسوبة", 18.0),
            column("مكافأة نهاية الخدمة", 18.0),
            column("بدل الرصيد المحسوب", 18.0),
            column("بدل رصيد الإجازات", 18.0),
            column("بدل الإشعار", 14.0),
            column("التعويض", 14.0),
            column("الإضافات", 14.0),
            column("فروق حضور مصروفة", 18.0),
            column("راتب آخر المدة", 18.0),
            column("خصم السلف", 14.0),
            column("خصم العهد", 14.0),
            column("الإشعار المستحق على الموظف", 22.0),
            column("الخصومات", 14.0),
            column("فروق حضور مستردة", 18.0),
            column("راتب آخر المدة المستقطع", 18.0),
            column("الصافي", 14.0),
            column("تاريخ الدفع", 12.0),
            column("طريقة الدفع", 14.0),
        ],
        rows,
    }
}
