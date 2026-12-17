//! The Excel file of a run's entries, both directions (card T-0170): the template and the refused rows
//! are written with `rust_xlsxwriter`, an uploaded file is read with `calamine`. No database here.
//!
//! An uploaded file is untrusted:
//! - [`check_parts`] unpacks it first against hard limits, so a small file cannot unpack into a large
//!   one, and refuses a text table that announces more strings than it may hold (the reader reserves
//!   memory for that number);
//! - cells are read one by one, with limits on rows and cells;
//! - only saved values are read: a formula is never evaluated, and text is always written back as a
//!   text cell, so `=…` typed into a name stays text.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read};

use calamine::{DataRef, Reader, Xlsx};
use kernel::{AppError, ErrorCode, FieldError};
use rust_xlsxwriter::{
    DataValidation, Format, FormatAlign, Formula, Workbook, Worksheet, XlsxError,
};
use zip::ZipArchive;

use crate::entry_names::match_key;
use crate::field_error;

/// Largest uploaded file, in bytes. A filled template with 1000 rows is far below it.
pub const MAX_FILE: usize = 2 * 1024 * 1024;
/// Most filled rows in one file.
pub const MAX_ROWS: usize = 1_000;
/// Most bytes of all parts of the file once unpacked.
const MAX_UNPACKED: u64 = 10 * 1024 * 1024;
/// Most bytes of the part with the cell formats (each small element becomes a large record).
const MAX_STYLES: u64 = 1024 * 1024;
const MAX_PARTS: usize = 500;
/// Most texts the file may announce.
const MAX_STRINGS: u32 = 100_000;
/// Cells looked at, with the empty ones that only carry a format.
const MAX_CELLS: usize = 200_000;
/// The last row that may carry a value (counted from 0).
const LAST_ROW: u32 = 20_000;
/// Longer texts are cut: every field is refused long before.
const MAX_TEXT: usize = 2_000;
/// Days of the longest time of Excel that is read as hours; more overtime than that is refused anyway.
const LONGEST_TIME: f64 = 14.0;

const ENTRIES_SHEET: &str = "البنود";
const NAMES_SHEET: &str = "الأسماء";
const REASON_HEADER: &str = "سبب الرفض";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Column {
    Code,
    Employee,
    Kind,
    Name,
    Amount,
    Hours,
    Minutes,
    Note,
}

struct ColumnDef {
    column: Column,
    /// The field its problems are reported under.
    field: &'static str,
    header: &'static str,
    aliases: &'static [&'static str],
    width: f64,
    /// Without it the file is not understood.
    needed: bool,
}

/// In the order of the template; `Column as usize` is the index.
const COLUMNS: [ColumnDef; 8] = [
    ColumnDef {
        column: Column::Code,
        field: "employee_code",
        header: "الرقم الوظيفي",
        aliases: &["رقم الموظف", "employee code", "employee number"],
        width: 16.0,
        needed: true,
    },
    ColumnDef {
        column: Column::Employee,
        field: "employee_name",
        header: "اسم الموظف",
        aliases: &["employee name"],
        width: 30.0,
        needed: false,
    },
    ColumnDef {
        column: Column::Kind,
        field: "kind",
        header: "النوع",
        aliases: &["kind", "type"],
        width: 14.0,
        needed: true,
    },
    ColumnDef {
        column: Column::Name,
        field: "name",
        header: "اسم البند",
        aliases: &["البند", "الاسم", "name", "entry name"],
        width: 32.0,
        needed: true,
    },
    ColumnDef {
        column: Column::Amount,
        field: "amount",
        header: "المبلغ (ر.س)",
        aliases: &["المبلغ", "amount", "amount (sar)"],
        width: 14.0,
        needed: true,
    },
    ColumnDef {
        column: Column::Hours,
        field: "overtime_hours",
        header: "ساعات العمل الإضافي (مثل 2:30)",
        aliases: &["ساعات العمل الإضافي", "ساعات الوقت الإضافي", "overtime hours"],
        width: 20.0,
        needed: false,
    },
    ColumnDef {
        column: Column::Minutes,
        field: "overtime_minutes",
        header: "دقائق العمل الإضافي",
        aliases: &[
            "دقائق الوقت الإضافي",
            "الدقائق",
            "overtime minutes",
            "minutes",
        ],
        width: 18.0,
        needed: false,
    },
    ColumnDef {
        column: Column::Note,
        field: "note",
        header: "ملاحظة",
        aliases: &["ملاحظات", "الملاحظة", "note", "notes"],
        width: 40.0,
        needed: false,
    },
];

/// The cells of one row, by [`Column`].
pub(super) type Cells = [Cell; COLUMNS.len()];

/// A cell as it was typed.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) enum Cell {
    #[default]
    Empty,
    Text(String),
    /// Always finite.
    Number(f64),
    /// A time of Excel (`2:30`), in whole minutes.
    Time(i64),
    /// An error value (`#N/A`), a date or a check box: not a value of any of our columns.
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
    pub(super) fn as_text(&self) -> Result<String, &'static str> {
        match self {
            Cell::Empty => Ok(String::new()),
            Cell::Text(text) => Ok(text.clone()),
            Cell::Number(number) => Ok(number.to_string()),
            Cell::Time(_) | Cell::Unreadable => Err("INVALID_VALUE"),
        }
    }

    /// Riyals with at most two decimals, as halalas. Nothing is rounded: 333.3333 is refused.
    pub(super) fn halalas(&self) -> Result<i64, &'static str> {
        self.scaled(2, "TOO_MANY_DECIMALS")
    }

    /// A whole number.
    pub(super) fn whole(&self) -> Result<i64, &'static str> {
        self.scaled(0, "INVALID_VALUE")
    }

    /// Hours as minutes: `2:30`, a time of Excel, or whole hours (`4`). 2.5 and 2,5 are not guessed (two
    /// and a half hours, or 2:50?): DECIMAL_HOURS.
    pub(super) fn hours(&self) -> Result<i64, &'static str> {
        match self {
            Cell::Empty => Err("REQUIRED"),
            Cell::Unreadable => Err("INVALID_VALUE"),
            Cell::Time(minutes) => Ok(*minutes),
            Cell::Text(text) => hours_text(text),
            Cell::Number(number) if number.fract() != 0.0 => Err("DECIMAL_HOURS"),
            Cell::Number(number) if (0.0..=9_999.0).contains(number) => Ok(*number as i64 * 60),
            Cell::Number(_) => Err("OUT_OF_RANGE"),
        }
    }

    fn scaled(&self, decimals: u32, too_fine: &'static str) -> Result<i64, &'static str> {
        match self {
            Cell::Empty => Err("REQUIRED"),
            Cell::Time(_) | Cell::Unreadable => Err("INVALID_VALUE"),
            Cell::Text(text) => scaled_text(text, decimals as usize, too_fine),
            Cell::Number(number) => {
                if !(0.0..=1e10).contains(number) {
                    return Err("OUT_OF_RANGE");
                }
                let scaled = number * f64::from(10_u32.pow(decimals));
                // A binary fraction is never exactly 0.1: this close is the same number.
                if (scaled - scaled.round()).abs() > 1e-4 {
                    return Err(too_fine);
                }
                Ok(scaled.round() as i64)
            }
        }
    }
}

/// `2:30` or `4` as minutes, in Western or Arabic digits.
fn hours_text(text: &str) -> Result<i64, &'static str> {
    const BAD: &str = "INVALID_VALUE";
    let text = match_key(text);
    let number = |part: &str| -> Result<i64, &'static str> {
        if (1..=4).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit()) {
            part.parse().map_err(|_| BAD)
        } else {
            Err(BAD)
        }
    };
    let Some((hours, minutes)) = text.split_once(':') else {
        if text.contains(['.', ',', '٫', '٬', '،']) {
            return Err("DECIMAL_HOURS");
        }
        return Ok(number(&text)? * 60);
    };
    // Two digits: 2:5 may be 2:05 or 2:50.
    let past = number(minutes)?;
    if minutes.len() != 2 || past >= 60 {
        return Err(BAD);
    }
    Ok(number(hours)? * 60 + past)
}

/// A time of Excel (parts of a day) in whole minutes. A date is a large number of days: Excel makes one
/// of `2.5` in some languages, and it is not a time. Seconds are not dropped.
fn minutes_of_day(days: f64) -> Option<i64> {
    const DAY: f64 = 24.0 * 60.0;
    let minutes = days * DAY;
    let is_time =
        (0.0..=LONGEST_TIME * DAY).contains(&minutes) && (minutes - minutes.round()).abs() < 1e-3;
    is_time.then(|| minutes.round() as i64)
}

/// A number typed as text: Western or Arabic digits, thousands separators only in groups of three.
/// What can be read in two ways (`1,5`, `1.500`) is refused.
fn scaled_text(text: &str, decimals: usize, too_fine: &'static str) -> Result<i64, &'static str> {
    const BAD: &str = "INVALID_VALUE";
    let text: String = match_key(text)
        .chars()
        .map(|c| match c {
            '٫' => '.',
            '٬' | '،' => ',',
            '\u{2212}' => '-',
            other => other,
        })
        .collect();
    let (negative, text) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.as_str()),
    };
    let is_digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    let (whole, fraction) = match text.split_once('.') {
        Some((whole, fraction)) if is_digits(fraction) => (whole, fraction),
        Some(_) => return Err(BAD),
        None => (text, ""),
    };
    let mut groups = whole.split(',');
    let first = groups.next().unwrap_or_default();
    if !is_digits(first)
        || (whole.contains(',') && first.len() > 3)
        || !groups.all(|group| group.len() == 3 && is_digits(group))
    {
        return Err(BAD);
    }
    if fraction.len() > decimals {
        return Err(too_fine);
    }
    if negative {
        return Err("OUT_OF_RANGE");
    }
    format!("{}{fraction:0<decimals$}", whole.replace(',', ""))
        .parse()
        .map_err(|_| "OUT_OF_RANGE")
}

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

    /// Something to save was typed; the template already holds the employees.
    fn is_filled(&self) -> bool {
        COLUMNS.iter().any(|def| {
            !matches!(def.column, Column::Code | Column::Employee)
                && !self.cell(def.column).is_empty()
        })
    }
}

/// Why a file is refused as a whole.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Unfit {
    NotXlsx,
    TooLarge,
    TooManyRows,
    Empty,
    /// The fields whose column is missing.
    MissingColumns(Vec<&'static str>),
    /// The fields with two columns.
    RepeatedColumns(Vec<&'static str>),
}

impl From<Unfit> for AppError {
    fn from(unfit: Unfit) -> AppError {
        let refused = |code: &str, fields: Vec<&'static str>, each: &str| {
            let mut details = vec![field_error("file", code)];
            details.extend(fields.into_iter().map(|field| field_error(field, each)));
            AppError::validation(details)
        };
        match unfit {
            Unfit::TooLarge => too_large(),
            Unfit::NotXlsx => refused("NOT_XLSX", Vec::new(), ""),
            Unfit::TooManyRows => refused("TOO_MANY_ROWS", Vec::new(), ""),
            Unfit::Empty => refused("EMPTY_FILE", Vec::new(), ""),
            Unfit::MissingColumns(fields) => refused("MISSING_COLUMNS", fields, "MISSING_COLUMN"),
            Unfit::RepeatedColumns(fields) => {
                refused("REPEATED_COLUMNS", fields, "REPEATED_COLUMN")
            }
        }
    }
}

/// 413 for a file above [`MAX_FILE`], or one that unpacks into too much.
pub fn too_large() -> AppError {
    AppError {
        code: ErrorCode::PayloadTooLarge,
        message: "The file is larger than allowed.".to_owned(),
        details: vec![field_error("file", "TOO_LARGE")],
    }
}

/// Unpacks every part once, only to measure it.
fn check_parts(bytes: &[u8]) -> Result<(), Unfit> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(|_| Unfit::NotXlsx)?;
    if archive.len() > MAX_PARTS {
        return Err(Unfit::TooLarge);
    }
    let mut left = MAX_UNPACKED;
    let mut part = Vec::new();
    for index in 0..archive.len() {
        let file = archive.by_index(index).map_err(|_| Unfit::NotXlsx)?;
        let name = file
            .name()
            .map_err(|_| Unfit::NotXlsx)?
            .to_ascii_lowercase();
        let limit = if name.ends_with("styles.xml") {
            left.min(MAX_STYLES)
        } else {
            left
        };
        part.clear();
        file.take(limit + 1)
            .read_to_end(&mut part)
            .map_err(|_| Unfit::NotXlsx)?;
        let size = part.len() as u64;
        if size > limit {
            return Err(Unfit::TooLarge);
        }
        left -= size;
        if name.ends_with("sharedstrings.xml") && !is_honest_table(&part) {
            return Err(Unfit::NotXlsx);
        }
    }
    Ok(())
}

/// The table of texts is plain UTF-8 and announces a number of texts that fits in memory.
fn is_honest_table(part: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(part) else {
        return false;
    };
    if text.contains('\0') {
        return false;
    }
    let value_of = |rest: &str| -> String {
        rest.trim_start_matches([' ', '\t', '\r', '\n', '=', '"', '\''])
            .chars()
            .take_while(|c| !matches!(c, '"' | '\''))
            .take(20)
            .collect()
    };
    let declaration = text.split_once("?>").map_or("", |(start, _)| start);
    declaration
        .split("encoding")
        .skip(1)
        .all(|rest| value_of(rest).eq_ignore_ascii_case("utf-8"))
        && text.split("uniqueCount").skip(1).all(|rest| {
            let value = value_of(rest);
            value.bytes().all(|b| b.is_ascii_digit())
                && value.parse::<u32>().is_ok_and(|n| n <= MAX_STRINGS)
        })
}

/// The filled rows of the file, in its order.
pub(super) fn read(bytes: &[u8]) -> Result<Vec<SheetRow>, Unfit> {
    if bytes.is_empty() {
        return Err(Unfit::Empty);
    }
    if bytes.len() > MAX_FILE {
        return Err(Unfit::TooLarge);
    }
    check_parts(bytes)?;
    let mut book: Xlsx<_> = Xlsx::new(Cursor::new(bytes)).map_err(|_| Unfit::NotXlsx)?;
    let sheets = book.sheet_names();
    // Our own sheet when it is there, else the first one.
    let sheet = sheets
        .iter()
        .find(|name| *name == ENTRIES_SHEET)
        .or_else(|| sheets.first())
        .ok_or(Unfit::Empty)?;
    let mut cells = book
        .worksheet_cells_reader(sheet)
        .map_err(|_| Unfit::NotXlsx)?;

    let mut header_line: Option<u32> = None;
    // Sheet column → index in COLUMNS.
    let mut headers: BTreeMap<u32, usize> = BTreeMap::new();
    let mut repeated: Vec<&'static str> = Vec::new();
    let mut rows: BTreeMap<u32, Cells> = BTreeMap::new();
    let mut seen = 0_usize;
    while let Some(cell) = cells.next_cell().map_err(|_| Unfit::NotXlsx)? {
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
        return Err(Unfit::Empty);
    }
    let missing: Vec<&'static str> = COLUMNS
        .iter()
        .enumerate()
        .filter(|(index, def)| def.needed && !headers.values().any(|known| known == index))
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
        .map(|(line, cells)| SheetRow {
            line: line + 1,
            cells,
        })
        .filter(SheetRow::is_filled)
        .collect();
    match filled.len() {
        0 => Err(Unfit::Empty),
        n if n > MAX_ROWS => Err(Unfit::TooManyRows),
        _ => Ok(filled),
    }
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
        DataRef::DateTime(time) => {
            minutes_of_day(time.as_f64()).map_or(Cell::Unreadable, Cell::Time)
        }
        _ => Cell::Unreadable,
    }
}

/// One row to write.
pub(super) struct RowOut {
    pub cells: Cells,
    /// Why it was refused; only in the file of refused rows.
    pub reason: Option<String>,
}

/// The template (`with_reasons` false) or the refused rows with the reason as last column. `names`
/// feed the list of the name column; any other name may be typed there.
pub(super) fn write(
    rows: &[RowOut],
    kinds: &[&str],
    names: &BTreeSet<String>,
    with_reasons: bool,
) -> Result<Vec<u8>, AppError> {
    build(rows, kinds, names, with_reasons).map_err(|error| {
        // The library error text names no cell value.
        tracing::error!(error = %error, "entry workbook rendering failed");
        AppError::internal()
    })
}

fn build(
    rows: &[RowOut],
    kinds: &[&str],
    names: &BTreeSet<String>,
    with_reasons: bool,
) -> Result<Vec<u8>, XlsxError> {
    let header = Format::new()
        .set_bold()
        .set_text_wrap()
        .set_align(FormatAlign::Center);
    // A code such as 0012 typed into the column stays text, and so does 2:30 (or 2.5, which Excel would
    // turn into a date in some languages).
    let text = Format::new().set_num_format("@");
    let mut workbook = Workbook::new();

    let sheet = workbook.add_worksheet();
    sheet.set_name(ENTRIES_SHEET)?;
    sheet.set_right_to_left(true);
    for (index, def) in COLUMNS.iter().enumerate() {
        let col = col_num(index)?;
        sheet.set_column_width(col, def.width)?;
        if is_text_column(def.column) {
            sheet.set_column_format(col, &text)?;
        }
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
            let format = is_text_column(COLUMNS[index].column).then_some(&text);
            write_cell(sheet, line, col_num(index)?, cell, format)?;
        }
        if let Some(reason) = &row.reason {
            sheet.write_string(line, reason_col, reason)?;
        }
    }
    let last = row_num(rows.len().max(MAX_ROWS) + 1)?;
    let kind_col = col_num(Column::Kind as usize)?;
    let kind_list = DataValidation::new().allow_list_strings(kinds)?;
    sheet.add_data_validation(1, kind_col, last, kind_col, &kind_list)?;
    if !names.is_empty() {
        let name_col = col_num(Column::Name as usize)?;
        let source = Formula::new(format!("='{NAMES_SHEET}'!$A$2:$A${}", names.len() + 1));
        let name_list = DataValidation::new()
            .allow_list_formula(source)
            .show_error_message(false);
        sheet.add_data_validation(1, name_col, last, name_col, &name_list)?;
    }

    let sheet = workbook.add_worksheet();
    sheet.set_name(NAMES_SHEET)?;
    sheet.set_right_to_left(true);
    sheet.set_column_width(0, 40.0)?;
    sheet.write_string_with_format(0, 0, "أسماء البنود في الشركة", &header)?;
    for (index, name) in names.iter().enumerate() {
        sheet.write_string(row_num(index + 1)?, 0, name)?;
    }
    workbook.save_to_buffer()
}

/// What is typed into these columns stays as it was typed.
const fn is_text_column(column: Column) -> bool {
    matches!(column, Column::Code | Column::Hours)
}

fn write_cell(
    sheet: &mut Worksheet,
    line: u32,
    col: u16,
    cell: &Cell,
    format: Option<&Format>,
) -> Result<(), XlsxError> {
    match (cell, format) {
        (Cell::Empty | Cell::Unreadable, _) => {}
        (Cell::Text(text), Some(format)) => {
            sheet.write_string_with_format(line, col, text, format)?;
        }
        (Cell::Text(text), None) => {
            sheet.write_string(line, col, text)?;
        }
        (Cell::Time(minutes), format) => {
            let text = Cell::Text(format!("{}:{:02}", minutes / 60, minutes % 60));
            write_cell(sheet, line, col, &text, format)?;
        }
        // No display format: 333.3333 must not look like 333.33.
        (Cell::Number(number), _) => {
            sheet.write_number(line, col, *number)?;
        }
    }
    Ok(())
}

fn col_num(index: usize) -> Result<u16, XlsxError> {
    u16::try_from(index).map_err(|_| XlsxError::RowColumnLimitError)
}

fn row_num(index: usize) -> Result<u32, XlsxError> {
    u32::try_from(index).map_err(|_| XlsxError::RowColumnLimitError)
}

/// The reason in Arabic, for the file of refused rows.
pub(super) fn reason(problems: &[FieldError]) -> String {
    problems
        .iter()
        .map(
            |problem| match (problem.field.as_str(), problem.code.as_str()) {
                ("employee_code", "REQUIRED") => "الرقم الوظيفي مطلوب",
                ("employee_code", "NOT_IN_RUN") => "لا يوجد في هذا المسير موظف بهذا الرقم",
                ("employee_code", _) => "الرقم الوظيفي غير مقروء",
                ("kind", _) => "اكتب النوع: إضافة أو حسم أو عمل إضافي",
                ("name", "REQUIRED") => "اسم البند مطلوب",
                ("name", "TOO_LONG") => "اسم البند أطول من 60 حرفًا",
                ("name", "RESERVED_NAME") => "هذا اسم بند يحسبه النظام، اكتب اسمًا آخر",
                ("name", "NAME_STOPPED") => "أوقفت الشركة استخدام هذا الاسم، اختر اسمًا آخر",
                ("name", "NOT_ALLOWED") => "العمل الإضافي بلا اسم بند، اترك الخانة فارغة",
                ("name", _) => "اسم البند غير مقروء",
                ("amount", "REQUIRED") => "المبلغ مطلوب",
                ("amount", "OUT_OF_RANGE") => "المبلغ يجب أن يكون أكبر من صفر وفي حدود المسموح",
                ("amount", "TOO_MANY_DECIMALS") => "في المبلغ أكثر من خانتين بعد الفاصلة",
                ("amount", "NOT_ALLOWED") => {
                    "العمل الإضافي يُكتب بالساعات أو الدقائق، اترك المبلغ فارغًا"
                }
                ("amount", _) => "المبلغ غير مقروء",
                ("overtime_hours", "DECIMAL_HOURS") => {
                    "اكتب المدة ساعات ودقائق: ساعتان ونصف تُكتب 2:30، لا 2.5"
                }
                ("overtime_hours", "BOTH_FILLED") => {
                    "كتبت المدة بالساعات وبالدقائق معًا، اترك واحدة منهما"
                }
                ("overtime_hours", "OUT_OF_RANGE") => "مدة العمل الإضافي من دقيقة إلى 333:20",
                ("overtime_hours", "NOT_ALLOWED") => "الساعات للعمل الإضافي فقط، اتركها فارغة",
                ("overtime_hours", _) => "مدة العمل الإضافي غير مقروءة، اكتبها مثل 2:30",
                ("overtime_minutes", "REQUIRED") => "مدة العمل الإضافي مطلوبة، مثل 2:30",
                ("overtime_minutes", "OUT_OF_RANGE") => "دقائق العمل الإضافي من 1 إلى 20000",
                ("overtime_minutes", "NOT_ALLOWED") => "الدقائق للعمل الإضافي فقط، اتركها فارغة",
                ("overtime_minutes", _) => {
                    "الدقائق رقم صحيح مثل 150، أما 2:30 فتُكتب في عمود الساعات"
                }
                ("note", "REQUIRED") => "الملاحظة مطلوبة مع بند «أخرى»",
                ("note", "TOO_LONG") => "الملاحظة أطول من 500 حرف",
                ("note", _) => "الملاحظة غير مقروءة",
                ("row", "REPEATED_IN_FILE") => "الصف مكرر في الملف، غيّر الملاحظة إن كان مقصودًا",
                _ => "الصف غير صالح",
            },
        )
        .collect::<Vec<_>>()
        .join(" · ")
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn cells(values: [&str; COLUMNS.len()]) -> Cells {
        values.map(Cell::text)
    }

    fn book(rows: &[[&str; COLUMNS.len()]], with_reasons: bool) -> Vec<u8> {
        let rows: Vec<RowOut> = rows
            .iter()
            .map(|row| RowOut {
                cells: cells(*row),
                reason: with_reasons.then(|| "سبب".to_owned()),
            })
            .collect();
        let names = BTreeSet::from(["عجز الصندوق".to_owned()]);
        write(&rows, &["إضافة", "حسم", "عمل إضافي"], &names, with_reasons).unwrap()
    }

    /// `bytes` with one part replaced (or added).
    fn with_part(bytes: &[u8], name: &str, content: &[u8]) -> Vec<u8> {
        let mut source = ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut target = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        for index in 0..source.len() {
            let mut part = source.by_index(index).unwrap();
            let part_name = part.name().unwrap().into_owned();
            if part_name == name {
                continue;
            }
            let mut data = Vec::new();
            part.read_to_end(&mut data).unwrap();
            target.start_file(part_name, options).unwrap();
            target.write_all(&data).unwrap();
        }
        target.start_file(name, options).unwrap();
        target.write_all(content).unwrap();
        target.finish().unwrap().into_inner()
    }

    fn part(bytes: &[u8], name: &str) -> String {
        let mut text = String::new();
        ZipArchive::new(Cursor::new(bytes))
            .unwrap()
            .by_name(name)
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        text
    }

    #[test]
    fn column_order_is_the_index() {
        for (index, def) in COLUMNS.iter().enumerate() {
            assert_eq!(def.column as usize, index);
        }
    }

    #[test]
    fn a_written_file_is_read_back_without_the_untouched_rows() {
        let typed = ["0012", "أحمد", "حسم", "=1+1", "150.50", "", "", "بلا"];
        for with_reasons in [false, true] {
            let bytes = book(
                &[["0011", "سالم", "", "", "", "", "", ""], typed],
                with_reasons,
            );
            let rows = read(&bytes).unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].line, 3);
            // The text that looks like a formula is still the text.
            assert_eq!(rows[0].cells, cells(typed));
        }
    }

    #[test]
    fn a_formula_gives_its_saved_value_only() {
        const SHEET: &str = "xl/worksheets/sheet1.xml";
        let bytes = book(&[["1", "", "حسم", "x", "7", "", "", ""]], false);
        let sheet = part(&bytes, SHEET);
        let start = sheet.find(r#"<c r="E2""#).unwrap();
        let end = start + sheet[start..].find("</c>").unwrap() + 4;
        for (cell, expected) in [
            (r#"<c r="E2"><f>1+1</f><v>50</v></c>"#, Cell::Number(50.0)),
            (r#"<c r="E2"><f>1+1</f></c>"#, Cell::Empty),
            (
                r#"<c r="E2" t="e"><f>1/0</f><v>#DIV/0!</v></c>"#,
                Cell::Unreadable,
            ),
        ] {
            let sheet = format!("{}{cell}{}", &sheet[..start], &sheet[end..]);
            let rows = read(&with_part(&bytes, SHEET, sheet.as_bytes())).unwrap();
            assert_eq!(*rows[0].cell(Column::Amount), expected);
        }
    }

    #[test]
    fn numbers_are_read_exactly_or_refused() {
        for (cell, expected) in [
            (Cell::Number(150.5), Ok(15_050)),
            (Cell::Number(0.1 + 0.2), Ok(30)),
            (Cell::Number(1_000_000_000.0), Ok(100_000_000_000)),
            (Cell::Number(333.3333), Err("TOO_MANY_DECIMALS")),
            (Cell::Number(10.005), Err("TOO_MANY_DECIMALS")),
            (Cell::Number(-5.0), Err("OUT_OF_RANGE")),
            (Cell::Number(1e300), Err("OUT_OF_RANGE")),
            (Cell::text("150"), Ok(15_000)),
            (Cell::text("7.5"), Ok(750)),
            (Cell::text("١٬٥٠٠٫٥"), Ok(150_050)),
            (Cell::text("1,500.25"), Ok(150_025)),
            (Cell::text("12,345,678"), Ok(1_234_567_800)),
            (Cell::text("1,5"), Err("INVALID_VALUE")),
            (Cell::text("1500,000"), Err("INVALID_VALUE")),
            (Cell::text("1.500"), Err("TOO_MANY_DECIMALS")),
            (Cell::text("-5"), Err("OUT_OF_RANGE")),
            (Cell::text("99999999999999999999"), Err("OUT_OF_RANGE")),
            (Cell::text("5 ريال"), Err("INVALID_VALUE")),
            (Cell::text("1e3"), Err("INVALID_VALUE")),
            (Cell::text("5."), Err("INVALID_VALUE")),
            (Cell::text("."), Err("INVALID_VALUE")),
            (Cell::Empty, Err("REQUIRED")),
            (Cell::Unreadable, Err("INVALID_VALUE")),
        ] {
            assert_eq!(cell.halalas(), expected, "{cell:?}");
        }
        assert_eq!(Cell::Number(90.0).whole(), Ok(90));
        assert_eq!(Cell::text("٩٠").whole(), Ok(90));
        assert_eq!(Cell::Number(1.5).whole(), Err("INVALID_VALUE"));
        assert_eq!(Cell::Number(1001.0).as_text(), Ok("1001".to_owned()));
    }

    /// T-0226: what Excel keeps for a typed time, and what a person types; a decimal is not guessed.
    #[test]
    fn hours_are_read_exactly_or_refused() {
        for (cell, expected) in [
            (Cell::text("2:30"), Ok(150)),
            (Cell::text(" ٢:٣٠ "), Ok(150)),
            (Cell::text("0:05"), Ok(5)),
            (Cell::text("26:00"), Ok(1_560)),
            (Cell::text("4"), Ok(240)),
            (Cell::Number(4.0), Ok(240)),
            (Cell::Time(150), Ok(150)),
            (Cell::Number(2.5), Err("DECIMAL_HOURS")),
            (Cell::text("2.5"), Err("DECIMAL_HOURS")),
            (Cell::text("2,5"), Err("DECIMAL_HOURS")),
            (Cell::text("٢٫٥"), Err("DECIMAL_HOURS")),
            (Cell::text("2:5"), Err("INVALID_VALUE")),
            (Cell::text("2:60"), Err("INVALID_VALUE")),
            (Cell::text("2:30:00"), Err("INVALID_VALUE")),
            (Cell::text(":30"), Err("INVALID_VALUE")),
            (Cell::text("-2:30"), Err("INVALID_VALUE")),
            (Cell::text("2 ساعة"), Err("INVALID_VALUE")),
            (Cell::Number(-2.0), Err("OUT_OF_RANGE")),
            (Cell::Number(1e9), Err("OUT_OF_RANGE")),
            (Cell::Empty, Err("REQUIRED")),
            (Cell::Unreadable, Err("INVALID_VALUE")),
        ] {
            assert_eq!(cell.hours(), expected, "{cell:?}");
        }
        assert_eq!(minutes_of_day(2.5 / 24.0), Some(150));
        assert_eq!(minutes_of_day(26.0 / 24.0), Some(1_560));
        // Seconds, and the date that some languages make of 2.5.
        assert_eq!(minutes_of_day((2.5 + 15.0 / 3_600.0) / 24.0), None);
        assert_eq!(minutes_of_day(46_144.0), None);
        // A time is neither an amount nor a number of minutes.
        assert_eq!(Cell::Time(150).halalas(), Err("INVALID_VALUE"));
        assert_eq!(Cell::Time(150).whole(), Err("INVALID_VALUE"));
    }

    /// A time cell of a real file, and the refused row that carries it back as 2:30.
    #[test]
    fn a_time_cell_is_read_and_written_back() {
        let mut typed = Workbook::new();
        let sheet = typed.add_worksheet();
        let time = Format::new().set_num_format("h:mm");
        let date = Format::new().set_num_format("dd/mm/yyyy");
        for (col, header) in ["employee code", "type", "name", "amount", "overtime hours"]
            .iter()
            .enumerate()
        {
            let col = col_num(col).unwrap();
            sheet.write_string(0, col, *header).unwrap();
        }
        for (line, value, format) in [(1, 2.5 / 24.0, &time), (2, 46_144.0, &date)] {
            sheet.write_string(line, 0, "7").unwrap();
            sheet
                .write_number_with_format(line, 4, value, format)
                .unwrap();
        }
        let rows = read(&typed.save_to_buffer().unwrap()).unwrap();
        assert_eq!(*rows[0].cell(Column::Hours), Cell::Time(150));
        assert_eq!(*rows[1].cell(Column::Hours), Cell::Unreadable);

        let back = RowOut {
            cells: rows[0].cells.clone(),
            reason: Some("سبب".to_owned()),
        };
        let bytes = write(&[back], &["عمل إضافي"], &BTreeSet::new(), true).unwrap();
        let rows = read(&bytes).unwrap();
        assert_eq!(*rows[0].cell(Column::Hours), Cell::text("2:30"));
    }

    #[test]
    fn a_file_that_is_not_ours_gets_one_clear_answer() {
        assert_eq!(read(b""), Err(Unfit::Empty));
        assert_eq!(read(b"employee,amount\n1,5\n"), Err(Unfit::NotXlsx));
        // The old .xls and a file with a password start like this.
        assert_eq!(
            read(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]),
            Err(Unfit::NotXlsx)
        );
        assert_eq!(read(&vec![0; MAX_FILE + 1]), Err(Unfit::TooLarge));
        let only_employees = book(&[["1", "سالم", "", "", "", "", "", ""]], false);
        assert_eq!(read(&only_employees), Err(Unfit::Empty));
        assert_eq!(
            read(&only_employees[..only_employees.len() / 2]),
            Err(Unfit::NotXlsx)
        );

        let mut other = Workbook::new();
        let sheet = other.add_worksheet();
        for (col, header) in ["Employee code", "Name", "NOTE"].iter().enumerate() {
            sheet
                .write_string(0, col_num(col).unwrap(), *header)
                .unwrap();
        }
        assert_eq!(
            read(&other.save_to_buffer().unwrap()),
            Err(Unfit::MissingColumns(vec!["kind", "amount"]))
        );
        let mut blank = Workbook::new();
        blank.add_worksheet();
        assert_eq!(read(&blank.save_to_buffer().unwrap()), Err(Unfit::Empty));
    }

    #[test]
    fn columns_are_found_by_name_in_any_order() {
        let sheet_with = |second: &str| {
            let mut book = Workbook::new();
            let sheet = book.add_worksheet();
            for (col, (header, value)) in [
                ("Amount", "5"),
                (second, "6"),
                ("Type", "deduction"),
                ("Name", "Till"),
                ("Employee Number", "7"),
            ]
            .into_iter()
            .enumerate()
            {
                let col = col_num(col).unwrap();
                sheet.write_string(0, col, header).unwrap();
                sheet.write_string(1, col, value).unwrap();
            }
            read(&book.save_to_buffer().unwrap())
        };
        assert_eq!(
            sheet_with("المُبلغ"),
            Err(Unfit::RepeatedColumns(vec!["amount"]))
        );
        assert_eq!(
            sheet_with("ملاحظات").unwrap()[0].cells,
            cells(["7", "", "deduction", "Till", "5", "", "", "6"])
        );
        // A column nobody knows is left alone.
        assert_eq!(
            sheet_with("سبب الرفض").unwrap()[0].cells,
            cells(["7", "", "deduction", "Till", "5", "", "", ""])
        );
    }

    #[test]
    fn the_number_of_rows_is_limited() {
        let row = ["1", "", "حسم", "x", "7", "", "", ""];
        assert_eq!(
            read(&book(&vec![row; MAX_ROWS], false)).unwrap().len(),
            MAX_ROWS
        );
        assert_eq!(
            read(&book(&vec![row; MAX_ROWS + 1], false)),
            Err(Unfit::TooManyRows)
        );
        let mut far = Workbook::new();
        let sheet = far.add_worksheet();
        for (col, def) in COLUMNS.iter().enumerate() {
            let col = col_num(col).unwrap();
            sheet.write_string(0, col, def.header).unwrap();
            sheet.write_string(LAST_ROW + 1, col, "1").unwrap();
        }
        assert_eq!(
            read(&far.save_to_buffer().unwrap()),
            Err(Unfit::TooManyRows)
        );
    }

    #[test]
    fn a_file_that_unpacks_into_a_large_one_is_refused() {
        let good = book(&[["1", "", "حسم", "x", "7", "", "", ""]], false);
        assert!(read(&good).is_ok());
        let spaces = |count: u64| vec![b' '; usize::try_from(count).unwrap()];
        let packed = with_part(&good, "xl/media/image1.png", &spaces(MAX_UNPACKED + 1));
        assert!(packed.len() < MAX_FILE);
        assert_eq!(read(&packed), Err(Unfit::TooLarge));
        assert_eq!(
            read(&with_part(&good, "xl/styles.xml", &spaces(MAX_STYLES + 1))),
            Err(Unfit::TooLarge)
        );
    }

    #[test]
    fn a_table_that_announces_too_many_texts_is_refused() {
        const TABLE: &str = "xl/sharedStrings.xml";
        let good = book(&[["1", "", "حسم", "x", "7", "", "", ""]], false);
        let table = part(&good, TABLE);
        assert!(is_honest_table(table.as_bytes()));
        let count = table.split_once("uniqueCount=\"").unwrap().1;
        let count = count.split_once('"').unwrap().0;
        let announcing = |value: &str| {
            let table = table.replace(
                &format!("uniqueCount=\"{count}\""),
                &format!("uniqueCount = '{value}'"),
            );
            read(&with_part(&good, TABLE, table.as_bytes()))
        };
        assert!(announcing(count).is_ok());
        for value in [
            "9999999999999",
            "100001",
            "0000000100001",
            "-1",
            "1&#48;",
            "",
        ] {
            assert_eq!(announcing(value), Err(Unfit::NotXlsx), "{value}");
        }
        let utf16: Vec<u8> = table.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert!(!is_honest_table(&utf16));
        assert!(!is_honest_table(
            table.replace("UTF-8", "ISO-2022-JP").as_bytes()
        ));
    }
}
