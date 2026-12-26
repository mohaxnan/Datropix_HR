//! The gate of an uploaded Excel file that is read in memory and never stored (card T-0262 S2, after the
//! checks of T-0170): type, size, unpacked size, and no macros. It runs before any reader sees the bytes.
//!
//! - **Type** is read from the content: a ZIP package with `[Content_Types].xml` and `xl/workbook.xml`.
//!   The file name and the declared type are not believed.
//! - **Size**: the file itself, the number of parts, and every part once unpacked, so a small file cannot
//!   unpack into a large one. The text table may not announce more texts than a reader may reserve.
//! - **No macros**: a VBA project, an Excel 4 macro sheet, a dialog sheet, an ActiveX control, an embedded
//!   object, or a macro-enabled content type refuses the file as a whole. Nothing in it is ever run here.
//!
//! The answers are 413 (too large) and 415 (not an `.xlsx`, or one with macros), with one field `file`
//! and a code a screen can show. No file name or content reaches a log.

use std::io::{Cursor, Read};

use kernel::{AppError, ErrorCode};
use zip::ZipArchive;

use crate::refused;

/// Limits of one gate; [`Limits::default`] fits a filled template of a thousand rows many times over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The file as sent, in bytes.
    pub max_file: usize,
    /// All parts once unpacked, in bytes.
    pub max_unpacked: u64,
    /// The part with the cell formats (each small element becomes a large record in a reader).
    pub max_styles: u64,
    pub max_parts: usize,
    /// Texts the text table may announce.
    pub max_strings: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_file: 2 * 1024 * 1024,
            max_unpacked: 10 * 1024 * 1024,
            max_styles: 1024 * 1024,
            max_parts: 500,
            max_strings: 100_000,
        }
    }
}

/// Why an uploaded workbook is refused as a whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Empty,
    TooLarge,
    NotXlsx,
    HasMacros,
}

impl Refusal {
    /// The code under the field `file`.
    pub const fn code(self) -> &'static str {
        match self {
            Refusal::Empty => "EMPTY_FILE",
            Refusal::TooLarge => "TOO_LARGE",
            Refusal::NotXlsx => "NOT_XLSX",
            Refusal::HasMacros => "MACROS_NOT_ALLOWED",
        }
    }
}

impl From<Refusal> for AppError {
    fn from(refusal: Refusal) -> AppError {
        match refusal {
            Refusal::Empty => AppError::validation(vec![kernel::FieldError {
                field: "file".to_owned(),
                code: refusal.code().to_owned(),
            }]),
            Refusal::TooLarge => refused(
                ErrorCode::PayloadTooLarge,
                "The file is larger than allowed.",
                "file",
                refusal.code(),
            ),
            Refusal::NotXlsx => refused(
                ErrorCode::UnsupportedMediaType,
                "The file is not an Excel workbook (.xlsx).",
                "file",
                refusal.code(),
            ),
            Refusal::HasMacros => refused(
                ErrorCode::UnsupportedMediaType,
                "A workbook with macros or embedded objects is not accepted.",
                "file",
                refusal.code(),
            ),
        }
    }
}

/// 413 for a body above the gate's `max_file`, before it is read to the end.
pub fn too_large() -> AppError {
    Refusal::TooLarge.into()
}

/// Parts that carry code or objects that may run in Excel; lower case, matched anywhere in a part name.
const ACTIVE_PARTS: &[&str] = &[
    "vbaproject",
    "vbadata",
    "macrosheets/",
    "dialogsheets/",
    "activex/",
    "embeddings/",
];

/// Unpacks every part once, only to measure and name it. `Ok` = a plain `.xlsx` within `limits`.
pub fn check(bytes: &[u8], limits: &Limits) -> Result<(), Refusal> {
    if bytes.is_empty() {
        return Err(Refusal::Empty);
    }
    if bytes.len() > limits.max_file {
        return Err(Refusal::TooLarge);
    }
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(|_| Refusal::NotXlsx)?;
    if archive.len() > limits.max_parts {
        return Err(Refusal::TooLarge);
    }
    let mut left = limits.max_unpacked;
    let mut part = Vec::new();
    let (mut has_types, mut has_workbook, mut has_macros) = (false, false, false);
    for index in 0..archive.len() {
        let file = archive.by_index(index).map_err(|_| Refusal::NotXlsx)?;
        let name = file
            .name()
            .map_err(|_| Refusal::NotXlsx)?
            .replace('\\', "/")
            .to_ascii_lowercase();
        let limit = if name.ends_with("styles.xml") {
            left.min(limits.max_styles)
        } else {
            left
        };
        part.clear();
        file.take(limit + 1)
            .read_to_end(&mut part)
            .map_err(|_| Refusal::NotXlsx)?;
        let size = part.len() as u64;
        if size > limit {
            return Err(Refusal::TooLarge);
        }
        left -= size;
        has_workbook |= name == "xl/workbook.xml";
        has_macros |= ACTIVE_PARTS.iter().any(|active| name.contains(active));
        if name == "[content_types].xml" {
            has_types = true;
            let text = String::from_utf8_lossy(&part).to_ascii_lowercase();
            has_macros |= text.contains("macroenabled") || text.contains("vbaproject");
        }
        if name.ends_with("sharedstrings.xml") && !is_honest_table(&part, limits.max_strings) {
            return Err(Refusal::NotXlsx);
        }
    }
    if !has_types || !has_workbook {
        return Err(Refusal::NotXlsx);
    }
    if has_macros {
        return Err(Refusal::HasMacros);
    }
    Ok(())
}

/// The table of texts is plain UTF-8 and announces a number of texts that fits in memory.
fn is_honest_table(part: &[u8], max_strings: u32) -> bool {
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
                && value.parse::<u32>().is_ok_and(|n| n <= max_strings)
        })
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    use super::*;

    const TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/></Types>"#;

    fn package(parts: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in parts {
            writer
                .start_file(*name, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(content).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    fn plain() -> Vec<(&'static str, &'static [u8])> {
        vec![
            ("[Content_Types].xml", TYPES.as_bytes()),
            ("xl/workbook.xml", b"<workbook/>"),
            ("xl/worksheets/sheet1.xml", b"<worksheet/>"),
        ]
    }

    #[test]
    fn a_plain_workbook_passes() {
        assert_eq!(check(&package(&plain()), &Limits::default()), Ok(()));
    }

    #[test]
    fn other_content_is_not_xlsx() {
        let limits = Limits::default();
        assert_eq!(check(b"", &limits), Err(Refusal::Empty));
        assert_eq!(check(b"%PDF-1.7 hello", &limits), Err(Refusal::NotXlsx));
        assert_eq!(check(b"a,b,c\n1,2,3\n", &limits), Err(Refusal::NotXlsx));
        // A ZIP that is no workbook (a .docx, a plain archive).
        let docx = package(&[
            ("[Content_Types].xml", TYPES.as_bytes()),
            ("word/document.xml", b"<document/>"),
        ]);
        assert_eq!(check(&docx, &limits), Err(Refusal::NotXlsx));
    }

    #[test]
    fn macros_and_embedded_objects_are_refused() {
        let limits = Limits::default();
        for active in [
            "xl/vbaProject.bin",
            "xl/macrosheets/sheet1.xml",
            "xl/dialogsheets/sheet1.xml",
            "xl/activeX/activeX1.xml",
            "xl/embeddings/oleObject1.bin",
        ] {
            let mut parts = plain();
            parts.push((active, b"x"));
            assert_eq!(
                check(&package(&parts), &limits),
                Err(Refusal::HasMacros),
                "{active}"
            );
        }
        // A macro-enabled content type without the project part.
        let xlsm = TYPES.replace("sheet.main+xml", "sheet.macroEnabled.main+xml");
        let mut parts = plain();
        parts[0] = ("[Content_Types].xml", xlsm.as_bytes());
        assert_eq!(check(&package(&parts), &limits), Err(Refusal::HasMacros));
    }

    #[test]
    fn size_limits_hold_before_and_after_unpacking() {
        let small = Limits {
            max_file: 64,
            ..Limits::default()
        };
        assert_eq!(check(&package(&plain()), &small), Err(Refusal::TooLarge));
        // Compresses to almost nothing, unpacks above the limit.
        let zeros = vec![b'0'; 2 * 1024 * 1024];
        let mut parts = plain();
        parts.push(("xl/worksheets/sheet2.xml", &zeros));
        let limits = Limits {
            max_unpacked: 1024 * 1024,
            ..Limits::default()
        };
        assert_eq!(check(&package(&parts), &limits), Err(Refusal::TooLarge));
        // A text table that announces more texts than allowed.
        let mut parts = plain();
        parts.push((
            "xl/sharedStrings.xml",
            br#"<?xml version="1.0" encoding="UTF-8"?><sst uniqueCount="999999999"/>"#,
        ));
        assert_eq!(
            check(&package(&parts), &Limits::default()),
            Err(Refusal::NotXlsx)
        );
    }

    #[test]
    fn refusals_have_their_http_answers() {
        assert_eq!(AppError::from(Refusal::TooLarge).code.http_status(), 413);
        assert_eq!(AppError::from(Refusal::NotXlsx).code.http_status(), 415);
        assert_eq!(AppError::from(Refusal::HasMacros).code.http_status(), 415);
        assert_eq!(AppError::from(Refusal::Empty).code.http_status(), 400);
    }
}
