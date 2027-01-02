//! One block of the payment page of a run as a workbook (T-0261): the people of the page in their order, and their sum. The account and
//! the identity number stand masked, and only for who may see them.

use access::Caller;
use audit::RequestMeta;
use kernel::{AppError, CivilDate};
use payroll::Payroll;
use payroll::payment_block_file::{self, BlockFile, BlockFileDetails, BlockFileRow};
use payroll::payment_blocks::{PaymentProblem, SalaryPaymentWay};
use payroll::payments::SalaryPaymentStatus;
use uuid::Uuid;

use crate::ReportFile;
use crate::xlsx::{Cell, Sheet, column, render};

const fn way_ar(way: SalaryPaymentWay) -> &'static str {
    match way {
        SalaryPaymentWay::WageFile => "ملف الأجور",
        SalaryPaymentWay::Direct => "تحويل مباشر",
        SalaryPaymentWay::PayrollCard => "بطاقة رواتب",
        SalaryPaymentWay::Abroad => "حساب خارج المملكة",
        SalaryPaymentWay::Cash => "نقدًا",
        SalaryPaymentWay::NoWay => "بلا حساب مكتمل",
        SalaryPaymentWay::Cheque => "شيك",
    }
}

const fn way_slug(way: SalaryPaymentWay) -> &'static str {
    match way {
        SalaryPaymentWay::WageFile => "wage-file",
        SalaryPaymentWay::Direct => "direct",
        SalaryPaymentWay::PayrollCard => "payroll-card",
        SalaryPaymentWay::Abroad => "abroad",
        SalaryPaymentWay::Cash => "cash",
        SalaryPaymentWay::NoWay => "no-account",
        SalaryPaymentWay::Cheque => "cheque",
    }
}

/// The words of `payments.status` of packages/i18n/locales/ar/payroll.json, and one for a salary that a prepared transfer has.
const fn status_ar(row: &BlockFileRow) -> &'static str {
    match row.status {
        SalaryPaymentStatus::Due if row.transfer_number.is_some() => "في تحويل لم يُصرف بعد",
        SalaryPaymentStatus::Due => "لم يُصرف",
        SalaryPaymentStatus::HandedOver => "صُرف",
        SalaryPaymentStatus::Received => "صُرف وتأكد الاستلام",
        SalaryPaymentStatus::NotReceived => "يقول: لم أستلم",
        SalaryPaymentStatus::NothingToPay => "لا مبلغ للصرف",
    }
}

const fn problem_ar(problem: PaymentProblem) -> &'static str {
    match problem {
        PaymentProblem::NoAccount => "لا حساب مكتمل في ملفه",
        PaymentProblem::NoIdNumber => "بلا رقم هوية أو إقامة",
        PaymentProblem::RegistrationUnknown => "التسجيل في التأمينات غير محدد",
        PaymentProblem::OtherWayNow => "طريقة الدفع في ملفه تغيرت",
    }
}

/// The block as an Excel workbook (Arabic). Rights, errors and audit as [`payment_block_file::rows`].
pub async fn export(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    way: SalaryPaymentWay,
) -> Result<ReportFile, AppError> {
    let block = payment_block_file::rows(module, caller, meta, run_id, way).await?;
    let row_count = block.rows.len();
    let book = [sheet(&block)];
    let bytes = tokio::task::spawn_blocking(move || render(&book))
        .await
        .map_err(|_| AppError::internal())??;
    Ok(ReportFile {
        file_name: format!("payment-{}-{}.xlsx", block.month, way_slug(way)),
        bytes,
        row_count,
    })
}

fn date(day: Option<CivilDate>) -> Cell {
    Cell::opt_date(day.map(CivilDate::as_naive))
}

/// Account, bank and identity number.
fn details(details: &BlockFileDetails) -> [Cell; 3] {
    match details {
        BlockFileDetails::Hidden => [Cell::Empty, Cell::Empty, Cell::Empty],
        BlockFileDetails::Unreadable => [
            Cell::text("تعذرت قراءته"),
            Cell::Empty,
            Cell::text("تعذرت قراءته"),
        ],
        BlockFileDetails::Shown {
            account,
            bank_name,
            id_number,
        } => [account, bank_name, id_number].map(|text| Cell::opt_text(text.as_deref())),
    }
}

fn sheet(block: &BlockFile) -> Sheet {
    let mut rows: Vec<Vec<Cell>> = block
        .rows
        .iter()
        .map(|row| {
            let problems: Vec<&str> = row.problems.iter().copied().map(problem_ar).collect();
            let [account, bank, id_number] = details(&row.details);
            vec![
                Cell::text(row.employee_code.as_str()),
                Cell::text(row.full_name_ar.as_str()),
                Cell::text(row.full_name_en.as_str()),
                id_number,
                Cell::text(row.month.as_str()),
                Cell::Money(row.amount.halalas()),
                Cell::text(way_ar(block.way)),
                account,
                bank,
                Cell::text(status_ar(row)),
                row.transfer_number.map_or(Cell::Empty, Cell::Int),
                date(row.planned_on),
                date(row.paid_on),
                Cell::text(problems.join("، ")),
            ]
        })
        .collect();
    let sum = block.rows.iter().map(|row| row.amount.halalas()).sum();
    let mut total = vec![Cell::Empty; 14];
    total[1] = Cell::text("الإجمالي");
    total[5] = Cell::Money(sum);
    rows.push(total);
    Sheet {
        name: "صرف الرواتب",
        columns: vec![
            column("الرقم الوظيفي", 12.0),
            column("الموظف", 30.0),
            column("الاسم بالإنجليزية", 30.0),
            column("الهوية/الإقامة", 16.0),
            column("الشهر", 10.0),
            column("صافي الراتب", 16.0),
            column("طريقة الدفع", 20.0),
            column("رقم الحساب", 30.0),
            column("البنك", 24.0),
            column("حالة الصرف", 24.0),
            column("رقم التحويل", 12.0),
            column("اليوم المخطط", 14.0),
            column("تاريخ الصرف", 14.0),
            column("ملاحظات", 50.0),
        ],
        rows,
    }
}

#[cfg(test)]
mod tests {
    use kernel::Money;

    use super::*;

    fn row(amount: i64, transfer_number: Option<i64>, details: BlockFileDetails) -> BlockFileRow {
        BlockFileRow {
            employee_code: "E1".into(),
            full_name_ar: "موظف تجريبي".into(),
            full_name_en: "Synthetic One".into(),
            month: "2026-10".into(),
            amount: Money::from_halalas(amount),
            status: SalaryPaymentStatus::Due,
            transfer_number,
            planned_on: None,
            paid_on: None,
            details,
            problems: vec![PaymentProblem::RegistrationUnknown],
        }
    }

    #[test]
    fn the_sheet_ends_with_the_sum_and_shows_what_the_reader_may_see() {
        let masked = BlockFileDetails::Shown {
            account: Some("********1234".into()),
            bank_name: None,
            id_number: Some("******5678".into()),
        };
        let sheet = sheet(&BlockFile {
            month: "2026-10".into(),
            way: SalaryPaymentWay::WageFile,
            rows: vec![
                row(100_050, Some(7), masked),
                row(200_000, None, BlockFileDetails::Hidden),
            ],
        });
        for row in &sheet.rows {
            assert_eq!(row.len(), sheet.columns.len());
        }
        let [first, second, total] = sheet.rows.as_slice() else {
            panic!("two people and the sum");
        };
        assert_eq!(first[3], Cell::text("******5678"));
        assert_eq!(first[7], Cell::text("********1234"));
        assert_eq!(first[9], Cell::text("في تحويل لم يُصرف بعد"));
        assert_eq!(first[10], Cell::Int(7));
        assert_eq!(first[13], Cell::text("التسجيل في التأمينات غير محدد"));
        assert_eq!((&second[3], &second[7]), (&Cell::Empty, &Cell::Empty));
        assert_eq!(second[9], Cell::text("لم يُصرف"));
        assert_eq!(total[5], Cell::Money(300_050));
    }
}
