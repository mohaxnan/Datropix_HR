//! The workbook of a file update, both directions (card T-0151 S1): the export and the rejected rows are written
//! with `rust_xlsxwriter`, an uploaded file is read with `calamine` after the gate of [`files::workbook::check`]
//! (type, size, unpacked size, no macros). No database here.
//!
//! - cells are read one by one, with limits on rows and cells;
//! - only saved values are read: a formula is never evaluated, and every value is written back as a text cell,
//!   so `=…` typed into a cell stays text and a number such as `0012` keeps its zeros.

use std::collections::BTreeMap;
use std::io::Cursor;

use calamine::{DataRef, Reader, Xlsx};
use files::workbook::{Limits, Refusal};
use kernel::{AppError, FieldError};
use rust_xlsxwriter::{DataValidation, Format, FormatAlign, Workbook, XlsxError};

use super::columns::{FileUpdateColumn, Words};

/// Most filled rows in one file, and most employees in one export.
pub const MAX_ROWS: usize = 1_000;
/// Cells looked at, with the empty ones that only carry a format.
const MAX_CELLS: usize = 100_000;
/// The last row that may carry a value (counted from 0).
const LAST_ROW: u32 = 20_000;
/// Longer texts are cut: every field is refused long before.
const MAX_TEXT: usize = 600;
/// A cell with exactly this text clears the stored value; an empty cell leaves it as it is.
pub const CLEAR_MARK: &str = "-";

const DATA_SHEET: &str = "تحديث الملفات";
const NOTES_SHEET: &str = "تعليمات";
const CODE_HEADER: &str = "الرقم الوظيفي";
const NAME_HEADER: &str = "الاسم (للقراءة فقط)";
const STAMP_HEADER: &str = "رمز النسخة (لا تعدّله)";
const REASON_HEADER: &str = "سبب الرفض";

const CODE_ALIASES: &[&str] = &[
    "رقم الموظف",
    "employee code",
    "employee number",
    "employee_code",
];
const NAME_ALIASES: &[&str] = &["الاسم", "name"];
const STAMP_ALIASES: &[&str] = &["رمز النسخة", "stamp"];

const NOTES: &[&str] = &[
    "كل صف موظف واحد. الرقم الوظيفي هو المفتاح ولا يتغير من الملف، والاسم للقراءة فقط.",
    "الخلية الفارغة = تبقى القيمة كما هي.",
    "لمسح قيمة اكتب في الخلية علامة الناقص فقط: -",
    "الأرقام البنكية تظهر مخفية إلا آخر 4 خانات. اتركها كما هي لتبقى، أو اكتب الرقم الجديد كاملًا.",
    "لا تعدّل عمود رمز النسخة: به يُعرف أن بيانات الموظف لم تتغير بعد تنزيل الملف.",
    "إذا تغيّرت بيانات موظف بعد التنزيل يُرفض صفه، ولا يُكتب فوق التغيير. نزّل ملفًا جديدًا.",
    "يمكن حذف الصفوف أو الأعمدة التي لا تريد تعديلها. الحد الأعلى 1000 صف.",
];

/// The gate of an uploaded file.
pub(super) fn limits() -> Limits {
    Limits::default()
}

/// A cell as it was typed.
#[derive(Clone, Default, PartialEq, Eq)]
pub(super) enum Cell {
    #[default]
    Empty,
    /// Trimmed, never empty. A whole number typed as a number is its digits.
    Text(String),
    /// A date, a time, a fraction, a check box or an error value (`#N/A`): not a value of any column.
    Unreadable,
}

/// The kind only: the text is personal data.
impl std::fmt::Debug for Cell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Cell::Empty => "Empty",
            Cell::Text(_) => "Text",
            Cell::Unreadable => "Unreadable",
        })
    }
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

    pub(super) fn as_text(&self) -> Option<&str> {
        match self {
            Cell::Text(text) => Some(text),
            Cell::Empty | Cell::Unreadable => None,
        }
    }
}

/// One filled row. No `Debug`: the cells are personal data.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct SheetRow {
    /// Its number in Excel (the header is row 1).
    pub line: u32,
    pub code: Cell,
    pub name: Cell,
    pub stamp: Cell,
    /// By [`FileUpdateColumn::index`]; empty for a column the file does not have.
    pub cells: Vec<Cell>,
}

impl SheetRow {
    pub(super) fn cell(&self, column: FileUpdateColumn) -> &Cell {
        &self.cells[column.index()]
    }

    fn blank() -> SheetRow {
        SheetRow {
            line: 0,
            code: Cell::Empty,
            name: Cell::Empty,
            stamp: Cell::Empty,
            cells: vec![Cell::Empty; FileUpdateColumn::ALL.len()],
        }
    }

    fn is_blank(&self) -> bool {
        // A row with only a name or a stamp asks for nothing.
        self.code.is_empty() && self.cells.iter().all(Cell::is_empty)
    }
}

/// What an uploaded file holds.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Sheet {
    /// The updatable columns of the header, in the order of the registry.
    pub columns: Vec<FileUpdateColumn>,
    pub rows: Vec<SheetRow>,
}

impl std::fmt::Debug for Sheet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sheet")
            .field("columns", &self.columns)
            .field("rows", &self.rows.len())
            .finish()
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

/// What a header names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    Code,
    Name,
    Stamp,
    Column(FileUpdateColumn),
}

impl Slot {
    fn field(self) -> &'static str {
        match self {
            Slot::Code => "employee_code",
            Slot::Name => "name",
            Slot::Stamp => "stamp",
            Slot::Column(column) => column.field(),
        }
    }
}

/// Lower case, inner spaces as one, no tatweel: how headers and listed words are compared.
pub(super) fn match_key(text: &str) -> String {
    text.chars()
        .filter(|c| *c != '\u{0640}')
        .flat_map(char::to_lowercase)
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn slot_named(header: &str) -> Option<Slot> {
    let key = match_key(header);
    let named = |own: &str, aliases: &[&str]| {
        match_key(own) == key || aliases.iter().any(|alias| match_key(alias) == key)
    };
    if named(CODE_HEADER, CODE_ALIASES) {
        return Some(Slot::Code);
    }
    if named(NAME_HEADER, NAME_ALIASES) {
        return Some(Slot::Name);
    }
    if named(STAMP_HEADER, STAMP_ALIASES) {
        return Some(Slot::Stamp);
    }
    FileUpdateColumn::ALL
        .iter()
        .copied()
        .find(|column| named(column.header_ar(), &[column.code()]))
        .map(Slot::Column)
}

/// The code of the word typed in a column with a closed list: the code itself or its Arabic word.
pub(super) fn word_code(words: Words, typed: &str) -> Option<&'static str> {
    let key = match_key(typed);
    words
        .iter()
        .find(|(code, word)| match_key(code) == key || match_key(word) == key)
        .map(|(code, _)| *code)
}

/// The Arabic word of a code of a closed list.
pub(super) fn word_of(words: Words, code: &str) -> Option<&'static str> {
    words
        .iter()
        .find(|(known, _)| *known == code)
        .map(|(_, word)| *word)
}

fn to_cell(value: &DataRef<'_>) -> Cell {
    match value {
        DataRef::Empty => Cell::Empty,
        DataRef::String(text) => Cell::text(text),
        DataRef::SharedString(text) => Cell::text(text),
        DataRef::Int(number) => Cell::text(&number.to_string()),
        DataRef::Float(number)
            if number.is_finite() && number.fract() == 0.0 && number.abs() < 1e15 =>
        {
            Cell::text(&format!("{number:.0}"))
        }
        _ => Cell::Unreadable,
    }
}

/// The filled rows of the file, in its order. The gate runs first: nothing else reads the bytes before.
pub(super) fn read(bytes: &[u8]) -> Result<Sheet, Unfit> {
    files::workbook::check(bytes, &limits()).map_err(Unfit::Gate)?;
    let mut book: Xlsx<_> = Xlsx::new(Cursor::new(bytes)).map_err(not_xlsx)?;
    let sheets = book.sheet_names();
    // Our own sheet when it is there, else the first one.
    let sheet = sheets
        .iter()
        .find(|name| *name == DATA_SHEET)
        .or_else(|| sheets.first())
        .ok_or(Unfit::Gate(Refusal::Empty))?
        .clone();
    let mut cells = book.worksheet_cells_reader(&sheet).map_err(not_xlsx)?;

    let mut header_line: Option<u32> = None;
    // Sheet column → what its header names.
    let mut headers: BTreeMap<u32, Slot> = BTreeMap::new();
    let mut repeated: Vec<&'static str> = Vec::new();
    let mut rows: BTreeMap<u32, SheetRow> = BTreeMap::new();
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
            if let Some(slot) = value.as_text().and_then(slot_named) {
                if headers.values().any(|known| *known == slot) {
                    repeated.push(slot.field());
                }
                headers.insert(col, slot);
            }
        } else if let Some(slot) = headers.get(&col) {
            if line > LAST_ROW {
                return Err(Unfit::TooManyRows);
            }
            if line > header {
                let row = rows.entry(line).or_insert_with(SheetRow::blank);
                match slot {
                    Slot::Code => row.code = value,
                    Slot::Name => row.name = value,
                    Slot::Stamp => row.stamp = value,
                    Slot::Column(column) => row.cells[column.index()] = value,
                }
            }
        }
    }
    if header_line.is_none() {
        return Err(Unfit::Gate(Refusal::Empty));
    }
    let has = |slot: Slot| headers.values().any(|known| *known == slot);
    let columns: Vec<FileUpdateColumn> = FileUpdateColumn::ALL
        .iter()
        .copied()
        .filter(|column| has(Slot::Column(*column)))
        .collect();
    let mut missing: Vec<&'static str> = [Slot::Code, Slot::Stamp]
        .into_iter()
        .filter(|slot| !has(*slot))
        .map(Slot::field)
        .collect();
    if columns.is_empty() {
        missing.push("columns");
    }
    if !missing.is_empty() {
        return Err(Unfit::MissingColumns(missing));
    }
    if !repeated.is_empty() {
        return Err(Unfit::RepeatedColumns(repeated));
    }
    let filled: Vec<SheetRow> = rows
        .into_iter()
        .filter(|(_, row)| !row.is_blank())
        .map(|(line, row)| SheetRow {
            line: line + 1,
            ..row
        })
        .collect();
    match filled.len() {
        0 => Err(Unfit::Gate(Refusal::Empty)),
        n if n > MAX_ROWS => Err(Unfit::TooManyRows),
        _ => Ok(Sheet {
            columns,
            rows: filled,
        }),
    }
}

/// One row to write.
pub(super) struct RowOut {
    pub code: Cell,
    pub name: Cell,
    pub stamp: Cell,
    /// One per column of the file, in its order.
    pub cells: Vec<Cell>,
    pub reason: String,
}

/// The export (no reason column) or the rejected rows with the reason as last column.
pub(super) fn write(
    columns: &[FileUpdateColumn],
    rows: &[RowOut],
    with_reasons: bool,
) -> Result<Vec<u8>, AppError> {
    build(columns, rows, with_reasons).map_err(|error| {
        // The library error text names no cell value.
        tracing::error!(error = %error, "file update workbook rendering failed");
        AppError::internal()
    })
}

fn build(
    columns: &[FileUpdateColumn],
    rows: &[RowOut],
    with_reasons: bool,
) -> Result<Vec<u8>, XlsxError> {
    let header = Format::new()
        .set_bold()
        .set_text_wrap()
        .set_align(FormatAlign::Center);
    // A code such as 0012, a phone and an account number stay as typed.
    let text = Format::new().set_num_format("@");
    let mut workbook = Workbook::new();

    let sheet = workbook.add_worksheet();
    sheet.set_name(DATA_SHEET)?;
    sheet.set_right_to_left(true);
    let mut titles: Vec<(&str, f64)> = vec![(CODE_HEADER, 16.0), (NAME_HEADER, 32.0)];
    titles.extend(
        columns
            .iter()
            .map(|column| (column.header_ar(), column.width())),
    );
    titles.push((STAMP_HEADER, 44.0));
    if with_reasons {
        titles.push((REASON_HEADER, 70.0));
    }
    for (index, (title, width)) in titles.iter().enumerate() {
        let col = col_num(index)?;
        sheet.set_column_width(col, *width)?;
        sheet.set_column_format(col, &text)?;
        sheet.write_string_with_format(0, col, *title, &header)?;
    }
    sheet.set_freeze_panes(1, 2)?;
    let stamp_col = col_num(columns.len() + 2)?;
    for (index, row) in rows.iter().enumerate() {
        let line = row_num(index + 1)?;
        let mut put = |col: u16, cell: &Cell| -> Result<(), XlsxError> {
            if let Some(value) = cell.as_text() {
                sheet.write_string_with_format(line, col, value, &text)?;
            }
            Ok(())
        };
        put(0, &row.code)?;
        put(1, &row.name)?;
        for (index, cell) in row.cells.iter().enumerate() {
            put(col_num(index + 2)?, cell)?;
        }
        put(stamp_col, &row.stamp)?;
        if with_reasons {
            sheet.write_string(line, stamp_col + 1, &row.reason)?;
        }
    }
    let last = row_num(rows.len().max(MAX_ROWS) + 1)?;
    for (index, column) in columns.iter().enumerate() {
        if let Some(words) = column.words() {
            let col = col_num(index + 2)?;
            // The Arabic words as a list; the clear mark and the codes may be typed as well.
            let offered: Vec<&str> = words.iter().map(|(_, word)| *word).collect();
            let list = DataValidation::new()
                .allow_list_strings(&offered)?
                .show_error_message(false);
            sheet.add_data_validation(1, col, last, col, &list)?;
        }
    }

    let notes = workbook.add_worksheet();
    notes.set_name(NOTES_SHEET)?;
    notes.set_right_to_left(true);
    notes.set_column_width(0, 110.0)?;
    notes.write_string_with_format(0, 0, NOTES_SHEET, &header)?;
    for (index, note) in NOTES.iter().enumerate() {
        notes.write_string(row_num(index + 1)?, 0, *note)?;
    }
    workbook.save_to_buffer()
}

fn col_num(index: usize) -> Result<u16, XlsxError> {
    u16::try_from(index).map_err(|_| XlsxError::RowColumnLimitError)
}

fn row_num(index: usize) -> Result<u32, XlsxError> {
    u32::try_from(index).map_err(|_| XlsxError::RowColumnLimitError)
}

/// The reason in Arabic, for the file of rejected rows. Codes and headers only: never a value.
pub(super) fn reason(problems: &[FieldError]) -> String {
    problems
        .iter()
        .map(|problem| {
            let (field, code) = (problem.field.as_str(), problem.code.as_str());
            match (field, code) {
                ("employee_code", "REQUIRED") => "الرقم الوظيفي مطلوب".to_owned(),
                ("employee_code", _) => "لا يوجد موظف بهذا الرقم ضمن صلاحيتك".to_owned(),
                ("row", "REPEATED_IN_FILE") => "الرقم الوظيفي مكرر في الملف".to_owned(),
                ("row", "OUTDATED") => {
                    "تغيّرت بيانات الموظف بعد تنزيل الملف، نزّل ملفًا جديدًا".to_owned()
                }
                ("stamp", _) => "رمز النسخة مفقود أو معدَّل، نزّل ملفًا جديدًا".to_owned(),
                _ => {
                    let what = FileUpdateColumn::ALL
                        .iter()
                        .find(|column| column.field() == field)
                        .map_or("بيانات أخرى في ملف الموظف", |column| {
                            column.header_ar()
                        });
                    format!("{what}: {}", code_words(code))
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

fn code_words(code: &str) -> String {
    let words = match code {
        "NOT_ALLOWED" => "لا تملك صلاحية عرضه وتعديله",
        "INVALID_FORMAT" => "الصيغة غير صحيحة",
        "INVALID_VALUE" => "القيمة غير صحيحة",
        "REQUIRED" => "مطلوب",
        "DUPLICATE" => "مسجَّل لموظف آخر",
        "CANNOT_CLEAR" => "لا يُمسح من الملف، عدّله من ملف الموظف",
        "NOT_FOR_DESTINATION" => "لا يناسب طريقة صرف الراتب",
        "SAUDI_IBAN" => "آيبان سعودي، اكتبه في عمود الآيبان",
        "CASH_NOT_EXEMPT" => "الصرف نقدًا يحتاج إعفاءً مسجَّلًا للمنشأة",
        "EMPTY" => "لا يبقى فارغًا كله",
        other => return format!("غير مقبول ({other})"),
    };
    words.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOME: [FileUpdateColumn; 3] = [
        FileUpdateColumn::WorkEmail,
        FileUpdateColumn::EmergencyRelationship,
        FileUpdateColumn::Iban,
    ];

    fn row(code: &str, cells: [&str; 3], stamp: &str) -> RowOut {
        RowOut {
            code: Cell::text(code),
            name: Cell::text("اسم تجريبي"),
            stamp: Cell::text(stamp),
            cells: cells.iter().map(|cell| Cell::text(cell)).collect(),
            reason: "سبب".to_owned(),
        }
    }

    fn texts(row: &SheetRow) -> Vec<&str> {
        SOME.iter()
            .map(|column| row.cell(*column).as_text().unwrap_or(""))
            .collect()
    }

    #[test]
    fn a_written_file_reads_back_with_its_columns() {
        let bytes = write(
            &SOME,
            &[
                row("0012", ["a@example.test", "قريب", "********1234"], "1-1-ab"),
                row("", ["", "", ""], ""),
                row("E3", ["=HYPERLINK(\"x\")", "-", ""], "1-1-cd"),
            ],
            true,
        )
        .unwrap();
        let sheet = read(&bytes).unwrap();
        assert_eq!(sheet.columns, SOME);
        assert_eq!(sheet.rows.len(), 2, "the blank row is skipped");
        let first = &sheet.rows[0];
        assert_eq!(first.line, 2);
        assert_eq!(first.code.as_text(), Some("0012"), "zeros are kept");
        assert_eq!(first.stamp.as_text(), Some("1-1-ab"));
        assert_eq!(texts(first), ["a@example.test", "قريب", "********1234"]);
        let third = &sheet.rows[1];
        assert_eq!(third.line, 4);
        assert_eq!(
            texts(third),
            ["=HYPERLINK(\"x\")", CLEAR_MARK, ""],
            "a formula typed as text stays text"
        );
        assert!(
            first.cell(FileUpdateColumn::Mobile).is_empty(),
            "a column the file does not have is empty"
        );
    }

    #[test]
    fn the_reason_column_is_not_read_back_as_a_value() {
        let bytes = write(&SOME, &[row("E1", ["", "", "SA1"], "s")], true).unwrap();
        let sheet = read(&bytes).unwrap();
        assert_eq!(sheet.rows.len(), 1);
        assert_eq!(texts(&sheet.rows[0]), ["", "", "SA1"]);
    }

    #[test]
    fn a_file_without_its_columns_is_refused_as_a_whole() {
        let none = write(&[], &[row("E1", ["", "", ""], "s")], false).unwrap();
        assert_eq!(
            read(&none),
            Err(Unfit::MissingColumns(vec!["columns"])),
            "no updatable column"
        );
        let empty = write(&SOME, &[], false).unwrap();
        assert_eq!(read(&empty), Err(Unfit::Gate(Refusal::Empty)));
        assert_eq!(read(b"a,b\n"), Err(Unfit::Gate(Refusal::NotXlsx)));
        assert_eq!(read(&[]), Err(Unfit::Gate(Refusal::Empty)));
    }

    #[test]
    fn too_many_rows_are_refused() {
        let rows: Vec<RowOut> = (0..=MAX_ROWS)
            .map(|index| row(&format!("E{index}"), ["x@example.test", "", ""], "s"))
            .collect();
        let bytes = write(&SOME, &rows, false).unwrap();
        assert_eq!(read(&bytes), Err(Unfit::TooManyRows));
    }

    #[test]
    fn headers_are_found_by_their_arabic_text_or_their_code() {
        assert_eq!(slot_named(" الرقم  الوظيفي "), Some(Slot::Code));
        assert_eq!(slot_named("Employee Code"), Some(Slot::Code));
        assert_eq!(slot_named("stamp"), Some(Slot::Stamp));
        assert_eq!(slot_named("الاســم"), Some(Slot::Name));
        assert_eq!(
            slot_named("work_email"),
            Some(Slot::Column(FileUpdateColumn::WorkEmail))
        );
        assert_eq!(
            slot_named("الآيبان"),
            Some(Slot::Column(FileUpdateColumn::Iban))
        );
        assert_eq!(slot_named(REASON_HEADER), None);
        assert_eq!(slot_named("راتب"), None);
    }

    #[test]
    fn listed_words_are_read_as_their_code() {
        let words = FileUpdateColumn::SalaryDestination.words().unwrap();
        assert_eq!(word_code(words, "بطاقة رواتب"), Some("PAYROLL_CARD"));
        assert_eq!(word_code(words, "payroll_card"), Some("PAYROLL_CARD"));
        assert_eq!(word_code(words, "شيك"), None);
        assert_eq!(word_of(words, "CASH"), Some("نقدًا"));
        assert_eq!(word_of(words, "CHEQUE"), None);
    }

    #[test]
    fn numbers_are_read_as_their_digits_and_other_kinds_are_not_values() {
        assert_eq!(
            to_cell(&DataRef::Float(966_500_000_000.0)).as_text(),
            Some("966500000000")
        );
        assert_eq!(to_cell(&DataRef::Int(12345)).as_text(), Some("12345"));
        assert_eq!(to_cell(&DataRef::Float(1.5)), Cell::Unreadable);
        assert_eq!(to_cell(&DataRef::Bool(true)), Cell::Unreadable);
        assert_eq!(to_cell(&DataRef::Empty), Cell::Empty);
        assert_eq!(to_cell(&DataRef::String("  ".to_owned())), Cell::Empty);
    }

    #[test]
    fn a_reason_names_the_column_and_never_a_value() {
        let text = reason(&[
            problem("iban", "INVALID_FORMAT"),
            problem("row", "OUTDATED"),
            problem("first_name_ar", "INVALID_VALUE"),
            problem("work_email", "SOMETHING_NEW"),
        ]);
        assert!(text.contains("الآيبان: الصيغة غير صحيحة"));
        assert!(text.contains("نزّل ملفًا جديدًا"));
        assert!(text.contains("بيانات أخرى في ملف الموظف: القيمة غير صحيحة"));
        assert!(text.contains("بريد العمل: غير مقبول (SOMETHING_NEW)"));
    }
}
