//! The roster workbook, both directions (card T-0262 S2): the template and the rejected rows are written
//! with `rust_xlsxwriter`, an uploaded file is read with `calamine` after the gate of
//! [`files::workbook::check`] (type, size, unpacked size, no macros). No database here.
//!
//! - cells are read one by one, with limits on rows and cells;
//! - only saved values are read: a formula is never evaluated, and text is always written back as a
//!   text cell, so `=…` typed into a cell stays text.

use std::collections::BTreeMap;
use std::io::Cursor;

use calamine::{DataRef, Reader, Xlsx};
use chrono::NaiveDate;
use files::workbook::{Limits, Refusal};
use kernel::{AppError, FieldError};
use rust_xlsxwriter::{DataValidation, Format, FormatAlign, Formula, Workbook, XlsxError};

/// Most filled rows in one file.
pub const MAX_ROWS: usize = 1_000;
/// Cells looked at, with the empty ones that only carry a format.
const MAX_CELLS: usize = 50_000;
/// The last row that may carry a value (counted from 0).
const LAST_ROW: u32 = 20_000;
/// Longer texts are cut: every field is refused long before.
const MAX_TEXT: usize = 200;

const ROSTER_SHEET: &str = "الجدول";
const PATTERNS_SHEET: &str = "الأنماط";
const REASON_HEADER: &str = "سبب الرفض";
/// What is written in the pattern column for a rest day.
pub(super) const REST_WORD: &str = "راحة";

/// The gate of an uploaded roster file.
pub(super) fn limits() -> Limits {
    Limits::default()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Column {
    Employee,
    Date,
    Pattern,
}

struct ColumnDef {
    /// The field its problems are reported under.
    field: &'static str,
    header: &'static str,
    aliases: &'static [&'static str],
    width: f64,
}

/// In the order of the template; `Column as usize` is the index. All three are needed.
const COLUMNS: [ColumnDef; 3] = [
    ColumnDef {
        field: "employee_code",
        header: "الرقم الوظيفي",
        aliases: &[
            "رقم الموظف",
            "الموظف",
            "employee",
            "employee code",
            "employee number",
        ],
        width: 18.0,
    },
    ColumnDef {
        field: "date",
        header: "التاريخ (مثل 2027-01-31)",
        aliases: &["التاريخ", "اليوم", "date", "day"],
        width: 24.0,
    },
    ColumnDef {
        field: "pattern",
        header: "النمط (الرمز أو الاسم، أو راحة)",
        aliases: &["النمط", "نمط الدوام", "الوردية", "pattern", "shift"],
        width: 34.0,
    },
];

/// A cell as it was typed.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) enum Cell {
    #[default]
    Empty,
    Text(String),
    /// Always finite.
    Number(f64),
    /// A date cell of Excel.
    Date(NaiveDate),
    /// An error value (`#N/A`), a time, a duration or a check box: not a value of any of our columns.
    Unreadable,
}

impl Cell {
    pub(super) fn text(value: &str) -> Cell {
        let value: String = value.trim().chars().take(MAX_TEXT).collect();
        if value.is_empty() {
            Cell::Empty
        } else {
            Cell::Text(value)
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        *self == Cell::Empty
    }

    /// The cell as text; a whole number without decimals (an employee code typed as a number).
    pub(super) fn as_text(&self) -> Option<String> {
        match self {
            Cell::Empty => Some(String::new()),
            Cell::Text(text) => Some(text.clone()),
            Cell::Number(number) if number.fract() == 0.0 && number.abs() < 1e15 => {
                Some(format!("{number:.0}"))
            }
            Cell::Number(_) | Cell::Date(_) | Cell::Unreadable => None,
        }
    }

    /// A Gregorian date: a date cell, or text `YYYY-MM-DD` / `YYYY/MM/DD` in Western or Arabic digits.
    /// `31/01/2027` is not guessed (day or month first?).
    pub(super) fn date(&self) -> Result<NaiveDate, &'static str> {
        match self {
            Cell::Empty => Err("REQUIRED"),
            Cell::Date(date) => Ok(*date),
            Cell::Text(text) => {
                let text: String = text.chars().map(western_digit).collect();
                let text = text.replace('/', "-");
                let mut parts = text.split('-');
                let (Some(y), Some(m), Some(d), None) =
                    (parts.next(), parts.next(), parts.next(), parts.next())
                else {
                    return Err("INVALID_DATE");
                };
                let digits = |part: &str, len: std::ops::RangeInclusive<usize>| {
                    len.contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit())
                };
                if !digits(y, 4..=4) || !digits(m, 1..=2) || !digits(d, 1..=2) {
                    return Err("INVALID_DATE");
                }
                let number = |part: &str| part.parse::<u32>().unwrap_or(0);
                let year = i32::try_from(number(y)).map_err(|_| "INVALID_DATE")?;
                NaiveDate::from_ymd_opt(year, number(m), number(d)).ok_or("INVALID_DATE")
            }
            Cell::Number(_) | Cell::Unreadable => Err("INVALID_DATE"),
        }
    }
}

fn western_digit(c: char) -> char {
    match c {
        '٠'..='٩' => char::from_digit(c as u32 - '٠' as u32, 10).unwrap_or(c),
        '۰'..='۹' => char::from_digit(c as u32 - '۰' as u32, 10).unwrap_or(c),
        other => other,
    }
}

/// The cells of one row, by [`Column`].
pub(super) type Cells = [Cell; COLUMNS.len()];

/// One filled row.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct SheetRow {
    /// Its number in Excel (the header is row 1).
    pub line: u32,
    pub cells: Cells,
}

impl SheetRow {
    pub(super) fn cell(&self, column: Column) -> &Cell {
        &self.cells[column as usize]
    }
}

/// Why a file is refused as a whole.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Unfit {
    Gate(Refusal),
    TooManyRows,
    /// The fields whose column is missing.
    MissingColumns(Vec<&'static str>),
    /// The fields with two columns.
    RepeatedColumns(Vec<&'static str>),
}

impl From<Unfit> for AppError {
    fn from(unfit: Unfit) -> AppError {
        let refused = |code: &str, fields: Vec<&'static str>, each: &str| {
            let mut details = vec![problem("file", code)];
            details.extend(fields.into_iter().map(|field| problem(field, each)));
            AppError::validation(details)
        };
        match unfit {
            Unfit::Gate(refusal) => refusal.into(),
            Unfit::TooManyRows => refused("TOO_MANY_ROWS", Vec::new(), ""),
            Unfit::MissingColumns(fields) => refused("MISSING_COLUMNS", fields, "MISSING_COLUMN"),
            Unfit::RepeatedColumns(fields) => {
                refused("REPEATED_COLUMNS", fields, "REPEATED_COLUMN")
            }
        }
    }
}

/// A file the reader cannot read is no `.xlsx` (the library error names no cell value; it is dropped).
fn not_xlsx<E>(_: E) -> Unfit {
    Unfit::Gate(Refusal::NotXlsx)
}

fn problem(field: &str, code: &str) -> FieldError {
    FieldError {
        field: field.to_owned(),
        code: code.to_owned(),
    }
}

/// The filled rows of the file, in its order. The gate runs first: nothing else reads the bytes before.
pub(super) fn read(bytes: &[u8]) -> Result<Vec<SheetRow>, Unfit> {
    files::workbook::check(bytes, &limits()).map_err(Unfit::Gate)?;
    let mut book: Xlsx<_> = Xlsx::new(Cursor::new(bytes)).map_err(not_xlsx)?;
    let sheets = book.sheet_names();
    // Our own sheet when it is there, else the first one.
    let sheet = sheets
        .iter()
        .find(|name| *name == ROSTER_SHEET)
        .or_else(|| sheets.first())
        .ok_or(Unfit::Gate(Refusal::Empty))?
        .clone();
    let mut cells = book.worksheet_cells_reader(&sheet).map_err(not_xlsx)?;

    let mut header_line: Option<u32> = None;
    // Sheet column → index in COLUMNS.
    let mut headers: BTreeMap<u32, usize> = BTreeMap::new();
    let mut repeated: Vec<&'static str> = Vec::new();
    let mut rows: BTreeMap<u32, Cells> = BTreeMap::new();
    let mut seen = 0_usize;
    while let Some(cell) = cells.next_cell().map_err(not_xlsx)? {
        seen += 1;
        if seen > MAX_CELLS {
            return Err(Unfit::TooManyRows);
        }
        let value = to_cell(cell.get_value());
        if value.is_empty() {
            continue;
        }
        let (line, col) = cell.get_position();
        let header = *header_line.get_or_insert(line);
        if line == header {
            let text = value.as_text().unwrap_or_default();
            if let Some(index) = column_named(&text) {
                if headers.values().any(|known| *known == index) {
                    repeated.push(COLUMNS[index].field);
                }
                headers.insert(col, index);
            }
        } else if let Some(index) = headers.get(&col) {
            if line > LAST_ROW {
                return Err(Unfit::TooManyRows);
            }
            if line > header {
                rows.entry(line).or_default()[*index] = value;
            }
        }
    }
    if header_line.is_none() {
        return Err(Unfit::Gate(Refusal::Empty));
    }
    let missing: Vec<&'static str> = COLUMNS
        .iter()
        .enumerate()
        .filter(|(index, _)| !headers.values().any(|known| known == index))
        .map(|(_, def)| def.field)
        .collect();
    if !missing.is_empty() {
        return Err(Unfit::MissingColumns(missing));
    }
    if !repeated.is_empty() {
        return Err(Unfit::RepeatedColumns(repeated));
    }
    let filled: Vec<SheetRow> = rows
        .into_iter()
        .filter(|(_, cells)| cells.iter().any(|cell| !cell.is_empty()))
        .map(|(line, cells)| SheetRow {
            line: line + 1,
            cells,
        })
        .collect();
    match filled.len() {
        0 => Err(Unfit::Gate(Refusal::Empty)),
        n if n > MAX_ROWS => Err(Unfit::TooManyRows),
        _ => Ok(filled),
    }
}

/// Lower case, inner spaces as one, no tatweel: how headers, codes and names are compared.
pub(super) fn match_key(text: &str) -> String {
    text.chars()
        .filter(|c| *c != '\u{0640}')
        .flat_map(char::to_lowercase)
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn column_named(header: &str) -> Option<usize> {
    let key = match_key(header);
    COLUMNS.iter().position(|def| {
        match_key(def.header) == key || def.aliases.iter().any(|alias| match_key(alias) == key)
    })
}

fn to_cell(value: &DataRef<'_>) -> Cell {
    match value {
        DataRef::Empty => Cell::Empty,
        DataRef::String(text) => Cell::text(text),
        DataRef::SharedString(text) => Cell::text(text),
        DataRef::Int(number) => Cell::Number(*number as f64),
        DataRef::Float(number) if number.is_finite() => Cell::Number(*number),
        DataRef::DateTime(time) if time.is_datetime() && time.as_f64() >= 1.0 => {
            let (year, month, day, ..) = time.to_ymd_hms_milli();
            NaiveDate::from_ymd_opt(i32::from(year), u32::from(month), u32::from(day))
                .map_or(Cell::Unreadable, Cell::Date)
        }
        DataRef::DateTimeIso(text) => text
            .get(..10)
            .and_then(|day| NaiveDate::parse_from_str(day, "%Y-%m-%d").ok())
            .map_or(Cell::Unreadable, Cell::Date),
        _ => Cell::Unreadable,
    }
}

/// One row to write back.
pub(super) struct RowOut {
    pub cells: Cells,
    pub reason: String,
}

/// A pattern offered in the template: its code and names.
pub(super) struct Offered {
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
}

/// The template (`rows` empty, no reason column) or the rejected rows with the reason as last column.
pub(super) fn write(
    rows: &[RowOut],
    patterns: &[Offered],
    with_reasons: bool,
) -> Result<Vec<u8>, AppError> {
    build(rows, patterns, with_reasons).map_err(|error| {
        // The library error text names no cell value.
        tracing::error!(error = %error, "roster workbook rendering failed");
        AppError::internal()
    })
}

fn build(rows: &[RowOut], patterns: &[Offered], with_reasons: bool) -> Result<Vec<u8>, XlsxError> {
    let header = Format::new()
        .set_bold()
        .set_text_wrap()
        .set_align(FormatAlign::Center);
    // A code such as 0012 and a date typed as 2027-01-31 stay as typed.
    let text = Format::new().set_num_format("@");
    let mut workbook = Workbook::new();

    let sheet = workbook.add_worksheet();
    sheet.set_name(ROSTER_SHEET)?;
    sheet.set_right_to_left(true);
    for (index, def) in COLUMNS.iter().enumerate() {
        let col = col_num(index)?;
        sheet.set_column_width(col, def.width)?;
        sheet.set_column_format(col, &text)?;
        sheet.write_string_with_format(0, col, def.header, &header)?;
    }
    let reason_col = col_num(COLUMNS.len())?;
    if with_reasons {
        sheet.set_column_width(reason_col, 60.0)?;
        sheet.write_string_with_format(0, reason_col, REASON_HEADER, &header)?;
    }
    sheet.set_freeze_panes(1, 0)?;
    for (index, row) in rows.iter().enumerate() {
        let line = row_num(index + 1)?;
        for (index, cell) in row.cells.iter().enumerate() {
            let col = col_num(index)?;
            match cell {
                Cell::Empty | Cell::Unreadable => {}
                Cell::Text(value) => {
                    sheet.write_string_with_format(line, col, value, &text)?;
                }
                Cell::Date(date) => {
                    let value = date.format("%Y-%m-%d").to_string();
                    sheet.write_string_with_format(line, col, &value, &text)?;
                }
                // No display format: a value is shown as it was.
                Cell::Number(number) => {
                    sheet.write_number(line, col, *number)?;
                }
            }
        }
        if with_reasons {
            sheet.write_string(line, reason_col, &row.reason)?;
        }
    }
    let last = row_num(rows.len().max(MAX_ROWS) + 1)?;
    let pattern_col = col_num(Column::Pattern as usize)?;
    // Codes of the patterns, then the rest word; any name may be typed as well.
    let source = Formula::new(format!(
        "='{PATTERNS_SHEET}'!$A$2:$A${}",
        patterns.len() + 2
    ));
    let list = DataValidation::new()
        .allow_list_formula(source)
        .show_error_message(false);
    sheet.add_data_validation(1, pattern_col, last, pattern_col, &list)?;

    let sheet = workbook.add_worksheet();
    sheet.set_name(PATTERNS_SHEET)?;
    sheet.set_right_to_left(true);
    for (col, (title, width)) in [("الرمز", 18.0), ("الاسم", 32.0), ("Name", 32.0)]
        .into_iter()
        .enumerate()
    {
        let col = col_num(col)?;
        sheet.set_column_width(col, width)?;
        sheet.write_string_with_format(0, col, title, &header)?;
    }
    for (index, pattern) in patterns.iter().enumerate() {
        let line = row_num(index + 1)?;
        sheet.write_string_with_format(line, 0, &pattern.code, &text)?;
        sheet.write_string_with_format(line, 1, &pattern.name_ar, &text)?;
        sheet.write_string_with_format(line, 2, &pattern.name_en, &text)?;
    }
    let line = row_num(patterns.len() + 1)?;
    sheet.write_string(line, 0, REST_WORD)?;
    sheet.write_string(line, 1, "يوم راحة")?;
    sheet.write_string(line, 2, "Rest day")?;
    workbook.save_to_buffer()
}

fn col_num(index: usize) -> Result<u16, XlsxError> {
    u16::try_from(index).map_err(|_| XlsxError::RowColumnLimitError)
}

fn row_num(index: usize) -> Result<u32, XlsxError> {
    u32::try_from(index).map_err(|_| XlsxError::RowColumnLimitError)
}

/// The reason in Arabic, for the file of rejected rows.
pub(super) fn reason(problems: &[FieldError]) -> String {
    problems
        .iter()
        .map(
            |problem| match (problem.field.as_str(), problem.code.as_str()) {
                ("employee_code", "REQUIRED") => "الرقم الوظيفي مطلوب",
                ("employee_code", "NOT_EMPLOYED") => "الموظف ليس على رأس العمل في هذا التاريخ",
                ("employee_code", _) => "لا يوجد موظف بهذا الرقم ضمن صلاحيتك",
                ("date", "REQUIRED") => "التاريخ مطلوب",
                ("date", "PAST_DATE") => "التاريخ مضى، الرفع لليوم وما بعده فقط",
                ("date", "OUT_OF_RANGE") => "التاريخ أبعد من سنة من اليوم",
                ("date", _) => "التاريخ غير مقروء، اكتبه مثل 2027-01-31",
                ("pattern", "REQUIRED") => "النمط مطلوب، أو اكتب راحة",
                ("pattern", "AMBIGUOUS") => "أكثر من نمط بهذا الاسم، اكتب رمز النمط",
                ("pattern", _) => "لا يوجد نمط فعّال بهذا الرمز أو الاسم",
                ("row", "REPEATED_IN_FILE") => "الموظف والتاريخ مكرران في الملف",
                ("row", "DRAFT_EXISTS") => {
                    "توجد مسودة مؤقتة لعدة أيام تشمل هذا اليوم، احذفها أو عدّلها من الجدول"
                }
                _ => "الصف غير صالح",
            },
        )
        .collect::<Vec<_>>()
        .join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cells(values: [&str; 3]) -> Cells {
        values.map(Cell::text)
    }

    fn offered() -> Vec<Offered> {
        vec![Offered {
            code: "MORNING".to_owned(),
            name_ar: "صباحي".to_owned(),
            name_en: "Morning".to_owned(),
        }]
    }

    fn book(rows: &[[&str; 3]], with_reasons: bool) -> Vec<u8> {
        let rows: Vec<RowOut> = rows
            .iter()
            .map(|row| RowOut {
                cells: cells(*row),
                reason: "سبب".to_owned(),
            })
            .collect();
        write(&rows, &offered(), with_reasons).unwrap()
    }

    #[test]
    fn column_order_is_the_index() {
        assert_eq!(COLUMNS[Column::Employee as usize].field, "employee_code");
        assert_eq!(COLUMNS[Column::Date as usize].field, "date");
        assert_eq!(COLUMNS[Column::Pattern as usize].field, "pattern");
    }

    #[test]
    fn a_written_file_reads_back() {
        let bytes = book(
            &[
                ["E001", "2027-01-31", "MORNING"],
                ["0012", "٢٠٢٧/٠٢/٠١", "راحة"],
                ["", "", ""],
                ["E003", "", "=HYPERLINK(\"x\")"],
            ],
            true,
        );
        let rows = read(&bytes).unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].line, 2);
        assert_eq!(rows[1].cell(Column::Employee).as_text().unwrap(), "0012");
        assert_eq!(
            rows[1].cell(Column::Date).date(),
            Ok(NaiveDate::from_ymd_opt(2027, 2, 1).unwrap())
        );
        // A formula typed as text stays text.
        assert_eq!(
            rows[2].cell(Column::Pattern),
            &Cell::Text("=HYPERLINK(\"x\")".to_owned())
        );
        assert_eq!(rows[2].line, 5);
    }

    #[test]
    fn the_template_has_the_columns_and_no_rows() {
        let bytes = write(&[], &offered(), false).unwrap();
        assert_eq!(read(&bytes), Err(Unfit::Gate(Refusal::Empty)));
    }

    #[test]
    fn dates_are_not_guessed() {
        let date = |text: &str| Cell::text(text).date();
        assert!(date("2027-01-31").is_ok());
        assert!(date("2027/1/5").is_ok());
        assert_eq!(date("31/01/2027"), Err("INVALID_DATE"));
        assert_eq!(date("2027-02-30"), Err("INVALID_DATE"));
        assert_eq!(date("2027-01-31 08:00"), Err("INVALID_DATE"));
        assert_eq!(date(""), Err("REQUIRED"));
        assert_eq!(Cell::Number(46000.0).date(), Err("INVALID_DATE"));
    }

    #[test]
    fn a_wrong_file_is_refused_before_reading() {
        assert_eq!(
            read(b"employee,date,pattern\nE001,2027-01-31,MORNING\n"),
            Err(Unfit::Gate(Refusal::NotXlsx))
        );
    }

    #[test]
    fn missing_columns_are_named() {
        let mut workbook = Workbook::new();
        let sheet = workbook.add_worksheet();
        sheet.write_string(0, 0, "employee").unwrap();
        sheet.write_string(0, 1, "something").unwrap();
        sheet.write_string(1, 0, "E001").unwrap();
        let bytes = workbook.save_to_buffer().unwrap();
        assert_eq!(
            read(&bytes),
            Err(Unfit::MissingColumns(vec!["date", "pattern"]))
        );
    }

    #[test]
    fn every_reason_is_arabic_text() {
        for (field, code) in [
            ("employee_code", "NOT_FOUND"),
            ("date", "PAST_DATE"),
            ("pattern", "NOT_FOUND"),
            ("row", "REPEATED_IN_FILE"),
        ] {
            let text = reason(&[problem(field, code)]);
            assert!(
                !text.is_empty() && text != "الصف غير صالح",
                "{field}:{code}"
            );
        }
    }
}
