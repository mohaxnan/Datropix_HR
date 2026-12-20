//! The Excel writer of every report (card T-0129), on `rust_xlsxwriter`. A report describes its
//! sheets as typed cells; this module is the ONLY place that turns them into a workbook:
//! - every sheet is right-to-left, with a bold, frozen Arabic header row and an autofilter;
//! - what a reader must know before he trusts the figures stands above the header of every sheet of
//!   figures ([`render_book`]), frozen with it;
//! - numbers, money, days and dates are real number / date cells with a display format;
//! - text is ALWAYS written as a string cell (`write_string`): a value starting with `=`, `+`, `-`
//!   or `@` is shown as text and never evaluated as a formula;
//! - money stays integer halalas until here: the cell value is halalas ÷ 100, formatted `#,##0.00`.

use std::borrow::Cow;

use chrono::{Datelike, NaiveDate};
use kernel::AppError;
use rust_xlsxwriter::{ExcelDateTime, Format, FormatAlign, Workbook, Worksheet, XlsxError};

/// One cell of a report sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cell {
    Text(String),
    Int(i64),
    /// Halalas, shown in riyals with two decimals.
    Money(i64),
    Date(NaiveDate),
    /// Hundredths (of a day, of an hour), shown with two decimals.
    Hundredths(i64),
    /// Basis points (10000 = 100 %), shown as a percentage.
    BasisPoints(i64),
    Empty,
}

impl Cell {
    pub fn text(value: impl Into<String>) -> Cell {
        Cell::Text(value.into())
    }

    pub fn opt_text(value: Option<&str>) -> Cell {
        value.map_or(Cell::Empty, Cell::text)
    }

    pub fn opt_date(value: Option<NaiveDate>) -> Cell {
        value.map_or(Cell::Empty, Cell::Date)
    }
}

/// A column: its Arabic header and width (characters).
#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    pub header: Cow<'static, str>,
    pub width: f64,
}

pub const fn column(header: &'static str, width: f64) -> Column {
    Column {
        header: Cow::Borrowed(header),
        width,
    }
}

/// A column whose header is not known when the code is written (a company's own field, T-0238).
pub fn named_column(header: String, width: f64) -> Column {
    Column {
        header: Cow::Owned(header),
        width,
    }
}

/// One worksheet.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    /// At most 31 characters, none of `[]:*?/\`.
    pub name: &'static str,
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<Cell>>,
}

/// A worksheet made to be printed and signed (T-0168): landscape A4, as wide as the page, the header
/// row on every page, page numbers, rows high enough to write in, and a bold total under the rows
/// that the autofilter leaves alone.
#[derive(Debug, Clone, PartialEq)]
pub struct PrintedSheet {
    pub sheet: Sheet,
    pub total: Vec<Cell>,
}

/// The workbook as `.xlsx` bytes.
pub fn render(sheets: &[Sheet]) -> Result<Vec<u8>, AppError> {
    finish(build(&without_notes(sheets), None))
}

/// [`render`] of a report: the information sheet, then the sheets of figures, each with `notes` in
/// bold above its header (T-0195).
pub fn render_book(info: &Sheet, notes: &[String], sheets: &[Sheet]) -> Result<Vec<u8>, AppError> {
    let none: &[String] = &[];
    let mut all = vec![(info, none)];
    all.extend(sheets.iter().map(|sheet| (sheet, notes)));
    finish(build(&all, None))
}

/// [`render`] with a sheet to print after `sheets`.
pub fn render_printed(sheets: &[Sheet], printed: &PrintedSheet) -> Result<Vec<u8>, AppError> {
    finish(build(&without_notes(sheets), Some(printed)))
}

fn without_notes(sheets: &[Sheet]) -> Vec<(&Sheet, &[String])> {
    let none: &[String] = &[];
    sheets.iter().map(|sheet| (sheet, none)).collect()
}

fn finish(result: Result<Vec<u8>, XlsxError>) -> Result<Vec<u8>, AppError> {
    result.map_err(|error| {
        // The library error text names no cell value.
        tracing::error!(error = %error, "xlsx rendering failed");
        AppError::internal()
    })
}

fn build(
    sheets: &[(&Sheet, &[String])],
    printed: Option<&PrintedSheet>,
) -> Result<Vec<u8>, XlsxError> {
    let formats = Formats::new();
    let mut workbook = Workbook::new();
    for (sheet, notes) in sheets {
        let worksheet = workbook.add_worksheet();
        write_sheet(worksheet, sheet, notes, &formats)?;
    }
    if let Some(printed) = printed {
        write_printed(workbook.add_worksheet(), printed, &formats)?;
    }
    workbook.save_to_buffer()
}

struct Formats {
    header: Format,
    money: Format,
    total: Format,
    total_money: Format,
    date: Format,
    days: Format,
    percent: Format,
}

impl Formats {
    fn new() -> Self {
        Formats {
            header: Format::new()
                .set_bold()
                .set_text_wrap()
                .set_align(FormatAlign::Center),
            money: Format::new().set_num_format("#,##0.00"),
            total: Format::new().set_bold(),
            total_money: Format::new().set_bold().set_num_format("#,##0.00"),
            date: Format::new().set_num_format("yyyy-mm-dd"),
            days: Format::new().set_num_format("0.00"),
            percent: Format::new().set_num_format("0.00%"),
        }
    }
}

fn write_sheet(
    worksheet: &mut Worksheet,
    sheet: &Sheet,
    notes: &[String],
    formats: &Formats,
) -> Result<(), XlsxError> {
    worksheet.set_name(sheet.name)?;
    worksheet.set_right_to_left(true);
    // One note per row, not wrapped: the text runs over the empty cells beside it.
    for (index, note) in notes.iter().enumerate() {
        worksheet.write_string_with_format(row_num(index)?, 0, note, &formats.total)?;
    }
    let header = row_num(notes.len())?;
    for (index, column) in sheet.columns.iter().enumerate() {
        let col = col_num(index)?;
        worksheet.write_string_with_format(header, col, column.header.as_ref(), &formats.header)?;
        worksheet.set_column_width(col, column.width)?;
    }
    worksheet.set_freeze_panes(header + 1, 0)?;
    for (r, row) in sheet.rows.iter().enumerate() {
        let row_at = header + row_num(r + 1)?;
        for (c, cell) in row.iter().enumerate() {
            write_cell(worksheet, row_at, col_num(c)?, cell, formats)?;
        }
    }
    if !sheet.rows.is_empty() && !sheet.columns.is_empty() {
        let last_row = header + row_num(sheet.rows.len())?;
        worksheet.autofilter(header, 0, last_row, col_num(sheet.columns.len() - 1)?)?;
    }
    Ok(())
}

/// A4 in Excel's list of paper sizes.
const PAPER_A4: u8 = 9;
/// Points: 10 mm, room for a signature.
const SIGNING_ROW: f64 = 28.5;

fn write_printed(
    worksheet: &mut Worksheet,
    printed: &PrintedSheet,
    formats: &Formats,
) -> Result<(), XlsxError> {
    write_sheet(worksheet, &printed.sheet, &[], formats)?;
    let total_row = row_num(printed.sheet.rows.len() + 1)?;
    for row in 1..=total_row {
        worksheet.set_row_height(row, SIGNING_ROW)?;
    }
    for (index, cell) in printed.total.iter().enumerate() {
        let col = col_num(index)?;
        match cell {
            Cell::Text(text) => {
                worksheet.write_string_with_format(total_row, col, text, &formats.total)?;
            }
            Cell::Money(halalas) => {
                let riyals = *halalas as f64 / 100.0;
                worksheet.write_number_with_format(total_row, col, riyals, &formats.total_money)?;
            }
            other => write_cell(worksheet, total_row, col, other, formats)?,
        }
    }
    worksheet
        .set_landscape()
        .set_paper_size(PAPER_A4)
        .set_print_fit_to_pages(1, 0)
        .set_print_gridlines(true)
        .set_footer("&C&P / &N");
    worksheet.set_repeat_rows(0, 0)?;
    Ok(())
}

fn write_cell(
    worksheet: &mut Worksheet,
    row: u32,
    col: u16,
    cell: &Cell,
    formats: &Formats,
) -> Result<(), XlsxError> {
    match cell {
        // Never `write()`: a generic write could turn "=…" into a formula.
        Cell::Text(text) => worksheet.write_string(row, col, text).map(|_| ()),
        Cell::Int(value) => worksheet.write_number(row, col, *value as f64).map(|_| ()),
        Cell::Money(halalas) => worksheet
            .write_number_with_format(row, col, *halalas as f64 / 100.0, &formats.money)
            .map(|_| ()),
        Cell::Hundredths(value) => worksheet
            .write_number_with_format(row, col, *value as f64 / 100.0, &formats.days)
            .map(|_| ()),
        Cell::BasisPoints(value) => worksheet
            .write_number_with_format(row, col, *value as f64 / 10_000.0, &formats.percent)
            .map(|_| ()),
        Cell::Date(date) => {
            let value = excel_date(*date)?;
            worksheet
                .write_datetime_with_format(row, col, &value, &formats.date)
                .map(|_| ())
        }
        Cell::Empty => Ok(()),
    }
}

fn excel_date(date: NaiveDate) -> Result<ExcelDateTime, XlsxError> {
    let year =
        u16::try_from(date.year()).map_err(|_| XlsxError::DateTimeRangeError(date.to_string()))?;
    let month =
        u8::try_from(date.month()).map_err(|_| XlsxError::DateTimeRangeError(date.to_string()))?;
    let day =
        u8::try_from(date.day()).map_err(|_| XlsxError::DateTimeRangeError(date.to_string()))?;
    ExcelDateTime::from_ymd(year, month, day)
}

fn row_num(index: usize) -> Result<u32, XlsxError> {
    u32::try_from(index).map_err(|_| XlsxError::RowColumnLimitError)
}

fn col_num(index: usize) -> Result<u16, XlsxError> {
    u16::try_from(index).map_err(|_| XlsxError::RowColumnLimitError)
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;

    /// The XML parts of the workbook, by name.
    fn parts(bytes: &[u8]) -> Vec<(String, String)> {
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        (0..archive.len())
            .map(|i| {
                let mut file = archive.by_index(i).unwrap();
                let mut text = String::new();
                file.read_to_string(&mut text).unwrap();
                (file.name().unwrap().into_owned(), text)
            })
            .collect()
    }

    fn part<'a>(parts: &'a [(String, String)], name: &str) -> &'a str {
        &parts.iter().find(|(n, _)| n == name).unwrap().1
    }

    fn sample() -> Sheet {
        Sheet {
            name: "الموظفون",
            columns: vec![
                column("الاسم", 20.0),
                column("الراتب", 12.0),
                column("التاريخ", 12.0),
                column("الأيام", 8.0),
                column("النسبة", 8.0),
                column("العدد", 8.0),
            ],
            rows: vec![
                vec![
                    Cell::text("=HYPERLINK(\"http://x\")"),
                    Cell::Money(1_234_567),
                    Cell::Date(NaiveDate::from_ymd_opt(2026, 12, 31).unwrap()),
                    Cell::Hundredths(250),
                    Cell::BasisPoints(3_333),
                    Cell::Int(7),
                ],
                vec![
                    Cell::text("+1"),
                    Cell::text("-2"),
                    Cell::text("@SUM(A1)"),
                    Cell::Empty,
                    Cell::Empty,
                    Cell::Int(-3),
                ],
            ],
        }
    }

    #[test]
    fn text_is_never_a_formula() {
        let bytes = render(&[sample()]).unwrap();
        let parts = parts(&bytes);
        let sheet = part(&parts, "xl/worksheets/sheet1.xml");
        assert!(!sheet.contains("<f>"), "no formula cell may be written");
        // The dangerous texts are shared strings (t="s"), stored as written.
        let strings = part(&parts, "xl/sharedStrings.xml");
        for text in ["=HYPERLINK(\"http://x\")", "+1", "-2", "@SUM(A1)"] {
            assert!(
                strings.contains(&format!("<t>{text}</t>")),
                "{text} missing"
            );
        }
    }

    #[test]
    fn sheets_are_right_to_left_with_typed_cells() {
        let bytes = render(&[sample()]).unwrap();
        let parts = parts(&bytes);
        let sheet = part(&parts, "xl/worksheets/sheet1.xml");
        assert!(sheet.contains("rightToLeft=\"1\""));
        assert!(sheet.contains("<autoFilter ref=\"A1:F3\"/>"));
        // Money 1 234 567 halalas = 12345.67 riyals, a number cell.
        assert!(sheet.contains("<v>12345.67</v>"));
        // 2026-12-31 as an Excel serial date.
        assert!(sheet.contains("<v>46387</v>"));
        assert!(sheet.contains("<v>2.5</v>"));
        assert!(sheet.contains("<v>0.3333</v>"));
        assert!(sheet.contains("<v>-3</v>"));
        let workbook = part(&parts, "xl/workbook.xml");
        assert!(workbook.contains("name=\"الموظفون\""));
        let strings = part(&parts, "xl/sharedStrings.xml");
        assert!(strings.contains("الراتب"));
        let styles = part(&parts, "xl/styles.xml");
        assert!(styles.contains("#,##0.00"));
        assert!(styles.contains("0.00%"));
    }

    /// T-0195: the notes stand above the header of the figures, and freeze with it. The filter
    /// starts at the header. The information sheet has none.
    #[test]
    fn notes_stand_above_the_figures() {
        let info = Sheet {
            name: "معلومات",
            columns: vec![column("البند", 5.0)],
            rows: vec![vec![Cell::text("أ")]],
        };
        let notes = ["=حالة".to_owned(), "تنبيه".to_owned()];
        let parts = parts(&render_book(&info, &notes, &[sample()]).unwrap());
        let figures = part(&parts, "xl/worksheets/sheet2.xml");
        assert!(figures.contains("<autoFilter ref=\"A3:F5\"/>"));
        assert!(figures.contains("ySplit=\"3\""));
        assert!(figures.contains("<c r=\"A1\"") && figures.contains("<c r=\"A2\""));
        assert!(!figures.contains("<c r=\"B1\"") && !figures.contains("<f>"));
        // The first row of figures: 12345.67 riyals.
        assert!(figures.contains("<c r=\"B4\""));
        let strings = part(&parts, "xl/sharedStrings.xml");
        assert!(strings.contains("<t>=حالة</t>") && strings.contains("<t>تنبيه</t>"));
        let first = part(&parts, "xl/worksheets/sheet1.xml");
        assert!(first.contains("<autoFilter ref=\"A1:A2\"/>") && first.contains("ySplit=\"1\""));
    }

    /// T-0168: the total is bold, under the filtered rows, and the sheet is set up for A4.
    #[test]
    fn a_printed_sheet_has_a_total_and_a_page_setup() {
        let printed = PrintedSheet {
            sheet: sample(),
            total: vec![Cell::text("=المجموع"), Cell::Money(250), Cell::Empty],
        };
        let info = Sheet {
            name: "معلومات",
            columns: vec![column("البند", 5.0)],
            rows: vec![],
        };
        let parts = parts(&render_printed(&[info], &printed).unwrap());
        let sheet = part(&parts, "xl/worksheets/sheet2.xml");
        assert!(
            sheet.contains("<autoFilter ref=\"A1:F3\"/>"),
            "total left out"
        );
        assert!(sheet.contains("<row r=\"4\""));
        assert!(sheet.contains("<v>2.5</v>"));
        assert!(!sheet.contains("<f>"));
        assert!(sheet.contains("paperSize=\"9\""));
        assert!(sheet.contains("orientation=\"landscape\""));
        assert!(sheet.contains("fitToHeight=\"0\""));
        assert!(sheet.contains("&amp;P / &amp;N"));
        assert!(part(&parts, "xl/workbook.xml").contains("_xlnm.Print_Titles"));
        // The other sheets keep Excel's default page.
        assert!(!part(&parts, "xl/worksheets/sheet1.xml").contains("landscape"));
    }

    #[test]
    fn empty_sheets_and_bad_names_are_handled() {
        let empty = Sheet {
            name: "فارغ",
            columns: vec![column("أ", 5.0)],
            rows: vec![],
        };
        assert!(render(&[empty]).is_ok());
        let bad = Sheet {
            name: "a[b]",
            columns: vec![],
            rows: vec![],
        };
        assert!(render(&[bad]).is_err());
    }
}
