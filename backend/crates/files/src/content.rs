//! What is accepted: the declared name, type and size (before any byte is sent), then the bytes
//! themselves. The type is read from the content (crate `infer`), not believed from the name.

use kernel::{AppError, ErrorCode, FieldError};
use ring::digest;

use crate::model::{MAX_FILE_BYTES, NewFileInput};
use crate::refused;

/// Accepted types and the extensions a file of that type may carry. Equal to the CHECK of
/// migration 0040. Nothing here runs as a page or a program when it is downloaded.
const ACCEPTED: &[(&str, &[&str])] = &[
    ("application/pdf", &["pdf"]),
    ("image/jpeg", &["jpg", "jpeg"]),
    ("image/png", &["png"]),
];

const MAX_NAME_CHARS: usize = 200;

/// A checked declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declared {
    pub file_name: String,
    pub content_type: &'static str,
    pub size_bytes: i64,
    pub sha256: Vec<u8>,
}

/// Checks what the uploader says about the file. Type and size have their own HTTP answers (415,
/// 413) so a screen can show one clear message for each.
pub fn check_declaration(input: &NewFileInput) -> Result<Declared, AppError> {
    let Some((content_type, extensions)) = ACCEPTED
        .iter()
        .find(|(accepted, _)| *accepted == input.content_type)
    else {
        return Err(refused(
            ErrorCode::UnsupportedMediaType,
            "This file type is not accepted.",
            "content_type",
            "TYPE_NOT_ALLOWED",
        ));
    };
    if u64::try_from(input.size_bytes).is_ok_and(|size| size > MAX_FILE_BYTES) {
        return Err(too_large());
    }
    let mut problems = Vec::new();
    let mut problem = |field: &str, code: &str| {
        problems.push(FieldError {
            field: field.to_owned(),
            code: code.to_owned(),
        });
    };
    if input.size_bytes < 1 {
        problem("size_bytes", "EMPTY_FILE");
    }
    let file_name = input.file_name.trim();
    if !is_safe_name(file_name) {
        problem("file_name", "INVALID_NAME");
    } else if !has_extension(file_name, extensions) {
        problem("file_name", "EXTENSION_MISMATCH");
    }
    let sha256 = parse_hex_32(&input.sha256);
    if sha256.is_none() {
        problem("sha256", "INVALID_FORMAT");
    }
    if !is_owner_type(&input.owner_type) {
        problem("owner_type", "INVALID_FORMAT");
    }
    match sha256 {
        Some(sha256) if problems.is_empty() => Ok(Declared {
            file_name: file_name.to_owned(),
            content_type,
            size_bytes: input.size_bytes,
            sha256,
        }),
        _ => Err(AppError::validation(problems)),
    }
}

/// Checks the bytes against the declaration: size, SHA-256, then the real type.
pub fn check_bytes(
    bytes: &[u8],
    size_bytes: i64,
    sha256: &[u8],
    content_type: &str,
) -> Result<(), AppError> {
    let invalid = |code: &str| {
        Err(AppError::validation(vec![FieldError {
            field: "content".to_owned(),
            code: code.to_owned(),
        }]))
    };
    if i64::try_from(bytes.len()).ok() != Some(size_bytes) {
        return invalid("SIZE_MISMATCH");
    }
    if sha256_of(bytes) != sha256 {
        return invalid("CHECKSUM_MISMATCH");
    }
    if infer::get(bytes).map(|kind| kind.mime_type()) != Some(content_type) {
        return Err(refused(
            ErrorCode::UnsupportedMediaType,
            "The content is not of the declared type.",
            "content",
            "CONTENT_TYPE_MISMATCH",
        ));
    }
    Ok(())
}

pub fn too_large() -> AppError {
    refused(
        ErrorCode::PayloadTooLarge,
        "The file is larger than allowed.",
        "size_bytes",
        "FILE_TOO_LARGE",
    )
}

pub fn sha256_of(bytes: &[u8]) -> Vec<u8> {
    digest::digest(&digest::SHA256, bytes).as_ref().to_vec()
}

/// `attachment` with a plain name for old readers and the real one (RFC 5987).
pub fn attachment_header(file_name: &str, content_type: &str) -> String {
    let extension = ACCEPTED
        .iter()
        .find(|(accepted, _)| *accepted == content_type)
        .and_then(|(_, extensions)| extensions.first())
        .copied()
        .unwrap_or("bin");
    let encoded =
        percent_encoding::utf8_percent_encode(file_name, percent_encoding::NON_ALPHANUMERIC);
    format!("attachment; filename=\"file.{extension}\"; filename*=UTF-8''{encoded}")
}

/// `^[a-z][a-z0-9_]{0,62}$`, as the CHECK of migration 0040.
pub fn is_owner_type(value: &str) -> bool {
    value.len() <= 63
        && value.starts_with(|first: char| first.is_ascii_lowercase())
        && value
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// No path, no control character, and no direction override (they disguise an extension).
fn is_safe_name(name: &str) -> bool {
    (1..=MAX_NAME_CHARS).contains(&name.chars().count())
        && !name.starts_with('.')
        && !name.chars().any(|c| {
            c.is_control()
                || matches!(c, '/' | '\\' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
        })
}

fn has_extension(name: &str, extensions: &[&str]) -> bool {
    name.rsplit_once('.').is_some_and(|(_, extension)| {
        extensions
            .iter()
            .any(|accepted| accepted.eq_ignore_ascii_case(extension))
    })
}

/// 64 lower-case hex characters as 32 bytes.
fn parse_hex_32(text: &str) -> Option<Vec<u8>> {
    let digit = |byte: u8| match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    };
    if text.len() != 64 {
        return None;
    }
    let (pairs, _) = text.as_bytes().as_chunks::<2>();
    pairs
        .iter()
        .map(|[high, low]| Some((digit(*high)? << 4) | digit(*low)?))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::{SAMPLE_JPEG, SAMPLE_PDF, SAMPLE_PNG};

    fn base() -> NewFileInput {
        NewFileInput {
            owner_type: "synthetic_record".into(),
            owner_id: uuid::Uuid::nil(),
            file_name: "إيصال تجريبي.pdf".into(),
            content_type: "application/pdf".into(),
            size_bytes: 10,
            sha256: "0f".repeat(32),
        }
    }

    fn refusal(input: &NewFileInput) -> (ErrorCode, Vec<String>) {
        let error = check_declaration(input).unwrap_err();
        (
            error.code,
            error.details.into_iter().map(|d| d.code).collect(),
        )
    }

    #[test]
    fn a_correct_declaration_is_accepted() {
        let declared = check_declaration(&base()).unwrap();
        assert_eq!(declared.sha256, vec![0x0f; 32]);
        assert_eq!(declared.content_type, "application/pdf");
    }

    #[test]
    fn type_and_size_have_their_own_answers() {
        for bad in [
            "text/html",
            "image/svg+xml",
            "application/zip",
            "APPLICATION/PDF",
            "",
        ] {
            let input = NewFileInput {
                content_type: bad.into(),
                ..base()
            };
            assert_eq!(
                refusal(&input),
                (
                    ErrorCode::UnsupportedMediaType,
                    vec!["TYPE_NOT_ALLOWED".into()]
                )
            );
        }
        let sized = |size_bytes| NewFileInput {
            size_bytes,
            ..base()
        };
        assert!(check_declaration(&sized(10 * 1024 * 1024)).is_ok());
        assert_eq!(
            refusal(&sized(10 * 1024 * 1024 + 1)),
            (ErrorCode::PayloadTooLarge, vec!["FILE_TOO_LARGE".into()])
        );
        for empty in [0, -1] {
            assert_eq!(refusal(&sized(empty)).1, vec!["EMPTY_FILE".to_owned()]);
        }
    }

    #[test]
    fn unsafe_names_are_refused() {
        let named = |name: &str| NewFileInput {
            file_name: name.into(),
            ..base()
        };
        for bad in [
            "",
            "   ",
            "../receipt.pdf",
            "a\\b.pdf",
            "a\nb.pdf",
            ".pdf",
            "receipt\u{202E}fdp.pdf",
        ] {
            assert_eq!(
                refusal(&named(bad)).1,
                vec!["INVALID_NAME".to_owned()],
                "{bad:?}"
            );
        }
        for bad in ["receipt.exe", "receipt", "receipt.pdf.html", "photo.png"] {
            assert_eq!(
                refusal(&named(bad)).1,
                vec!["EXTENSION_MISMATCH".to_owned()],
                "{bad}"
            );
        }
        assert!(check_declaration(&named(&format!("{}.PDF", "س".repeat(196)))).is_ok());
        assert!(check_declaration(&named(&format!("{}.pdf", "س".repeat(197)))).is_err());
    }

    #[test]
    fn hash_and_owner_type_must_be_well_formed() {
        for bad in [
            String::new(),
            "0f".into(),
            "0F".repeat(32),
            "0f".repeat(33),
            "é".repeat(32),
        ] {
            let input = NewFileInput {
                sha256: bad,
                ..base()
            };
            assert_eq!(refusal(&input).1, vec!["INVALID_FORMAT".to_owned()]);
        }
        for bad in ["", "Payroll", "1a", "a-b", &"a".repeat(64)] {
            assert!(!is_owner_type(bad), "{bad}");
        }
        assert!(is_owner_type("payroll_entry"));
    }

    #[test]
    fn the_bytes_decide_the_type() {
        for (bytes, content_type) in [
            (SAMPLE_PDF, "application/pdf"),
            (SAMPLE_JPEG, "image/jpeg"),
            (SAMPLE_PNG, "image/png"),
        ] {
            let size = i64::try_from(bytes.len()).unwrap();
            let hash = sha256_of(bytes);
            assert!(check_bytes(bytes, size, &hash, content_type).is_ok());
            let wrong = if content_type == "image/png" {
                "application/pdf"
            } else {
                "image/png"
            };
            let error = check_bytes(bytes, size, &hash, wrong).unwrap_err();
            assert_eq!(error.code, ErrorCode::UnsupportedMediaType);
            assert_eq!(error.details[0].code, "CONTENT_TYPE_MISMATCH");
        }
        let html = b"<html><script>1</script></html>";
        let size = i64::try_from(html.len()).unwrap();
        let error = check_bytes(html, size, &sha256_of(html), "application/pdf").unwrap_err();
        assert_eq!(error.code, ErrorCode::UnsupportedMediaType);
    }

    #[test]
    fn size_and_checksum_must_match() {
        let size = i64::try_from(SAMPLE_PDF.len()).unwrap();
        let hash = sha256_of(SAMPLE_PDF);
        let reason = |size, hash: &[u8]| {
            check_bytes(SAMPLE_PDF, size, hash, "application/pdf")
                .unwrap_err()
                .details[0]
                .code
                .clone()
        };
        assert_eq!(reason(size + 1, &hash), "SIZE_MISMATCH");
        assert_eq!(reason(size, &[0; 32]), "CHECKSUM_MISMATCH");
    }

    #[test]
    fn the_download_name_cannot_break_the_header() {
        let header = attachment_header("إيصال \"1\"; x=y\r\n.pdf", "application/pdf");
        assert!(header.starts_with("attachment; filename=\"file.pdf\"; filename*=UTF-8''%D8%A5"));
        assert!(header.is_ascii());
        assert_eq!(header.matches('"').count(), 2);
        assert!(!header.contains('\r') && !header.contains('\n'));
    }
}
