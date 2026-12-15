//! Layer 2 platform crate `documents` (architecture/module-boundaries.md: "templates, Typst
//! rendering, generated documents"). Card T-0123 delivers the rendering part:
//!
//! - [`render_pdf`] — compiles ONE Typst layout that is part of our code (never a tenant's text)
//!   with data passed as `sys.inputs` (JSON → Typst values), and exports a PDF. Tenant-written
//!   text only ever arrives as a string INPUT, so it is typeset as text and cannot run as markup.
//! - [`qr_svg`] — a QR code as an SVG document (qrcode crate), for `image(bytes(..))` in a layout.
//!
//! The Typst world is sealed: the main file lives in memory, every other file / package access is
//! refused, `datetime.today()` is unavailable (dates come as inputs), and the only fonts are the
//! bundled OFL faces (Noto Naskh Arabic + Open Sans subsets, see [`FONT_FAMILIES`]).
//!
//! Rendering is CPU-bound and synchronous: async callers run it on a blocking thread.

use std::sync::LazyLock;

use thiserror::Error;
use typst::diag::{FileError, FileResult, Warned};
use typst::foundations::{Array, Bytes, Datetime, Dict, Duration, IntoValue, Str, Value};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};
use typst_layout::PagedDocument;

/// The family names of the bundled fonts, Arabic first (use them in a layout's `text(font: ..)`).
pub const FONT_FAMILIES: &[&str] = &[ARABIC_FAMILY, LATIN_FAMILY];
/// The bundled Arabic face (Noto Naskh Arabic subset: Arabic block, digits, ASCII).
pub const ARABIC_FAMILY: &str = "noto naskh arabic";
/// The bundled Latin face (Open Sans subset: ASCII + Latin-1).
pub const LATIN_FAMILY: &str = "open sans";

/// Renders after which an unused memoized Typst result is evicted (T-0156, see [`render_pdf`]).
pub const MEMO_MAX_AGE: usize = 10;

/// Largest PDF we hand back (a one-page letter is ~30–60 KB).
pub const MAX_PDF_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum RenderError {
    /// The layout or its inputs did not compile. The messages come from our own layout (the data
    /// is never markup), so they name layout problems, not personal data — still, callers log the
    /// kind only.
    #[error("the document did not compile ({0} errors)")]
    Compile(usize, Vec<String>),
    #[error("the PDF export failed")]
    Export,
    #[error("the PDF is larger than the limit")]
    TooLarge,
    #[error("the QR code data does not fit")]
    Qr,
}

struct Fonts {
    book: LazyHash<FontBook>,
    fonts: Vec<Font>,
}

static FONTS: LazyLock<Fonts> = LazyLock::new(|| {
    let mut book = FontBook::new();
    let mut fonts = Vec::new();
    for data in [
        rust_widgets_font::arabic::FONT,
        rust_widgets_font::latin::FONT,
    ] {
        for font in Font::iter(Bytes::new(data)) {
            book.push(font.info().clone());
            fonts.push(font);
        }
    }
    Fonts {
        book: LazyHash::new(book),
        fonts,
    }
});

/// The family names typst reads from the bundled fonts (lower case), for tests and diagnostics.
pub fn bundled_families() -> Vec<String> {
    FONTS
        .fonts
        .iter()
        .map(|font| font.info().family.to_lowercase())
        .collect()
}

struct SealedWorld {
    library: LazyHash<Library>,
    main: Source,
}

impl World for SealedWorld {
    fn library(&self) -> &LazyHash<Library> {
        &self.library
    }

    fn book(&self) -> &LazyHash<FontBook> {
        &FONTS.book
    }

    fn main(&self) -> FileId {
        self.main.id()
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main.id() {
            Ok(self.main.clone())
        } else {
            Err(FileError::AccessDenied)
        }
    }

    fn file(&self, _id: FileId) -> FileResult<Bytes> {
        Err(FileError::AccessDenied)
    }

    fn font(&self, index: usize) -> Option<Font> {
        FONTS.fonts.get(index).cloned()
    }

    fn today(&self, _offset: Option<Duration>) -> Option<Datetime> {
        None
    }
}

/// Compiles `layout` (Typst source that is part of our code) with `inputs` as `sys.inputs` and
/// exports a PDF. `inputs` must be a JSON object; numbers must be integers (money is halalas,
/// formatted by the caller).
pub fn render_pdf(layout: &str, inputs: &serde_json::Value) -> Result<Vec<u8>, RenderError> {
    render(layout, inputs, true)
}

/// [`render_pdf`] without the accessibility tags (T-0168): for a long table made to be printed, where
/// the tags alone are four fifths of the file and would pass [`MAX_PDF_BYTES`]. Use [`render_pdf`]
/// whenever the file fits.
pub fn render_pdf_untagged(
    layout: &str,
    inputs: &serde_json::Value,
) -> Result<Vec<u8>, RenderError> {
    render(layout, inputs, false)
}

fn render(layout: &str, inputs: &serde_json::Value, tagged: bool) -> Result<Vec<u8>, RenderError> {
    let Value::Dict(dict) = to_value(inputs) else {
        return Err(RenderError::Compile(
            1,
            vec!["inputs must be an object".to_owned()],
        ));
    };
    let path = VirtualPath::new("/main.typ").map_err(|_| RenderError::Export)?;
    let id = RootedPath::new(VirtualRoot::Project, path).intern();
    let world = SealedWorld {
        library: LazyHash::new(Library::builder().with_inputs(dict).build()),
        main: Source::new(id, layout.to_owned()),
    };
    let Warned { output, .. } = typst::compile::<PagedDocument>(&world);
    let result = match output {
        Ok(document) => typst_pdf::pdf(
            &document,
            &typst_pdf::PdfOptions {
                tagged,
                ..typst_pdf::PdfOptions::default()
            },
        )
        .map_err(|_| RenderError::Export),
        Err(errors) => Err(RenderError::Compile(
            errors.len(),
            errors.iter().map(|e| e.message.to_string()).collect(),
        )),
    };
    // Typst memoizes per process. T-0156: results that are used by every render (the standard
    // library, our layouts, font shaping of the fixed labels) stay warm; anything not reused within
    // the last MEMO_MAX_AGE renders (e.g. one employee's text) is evicted. Memoized results are
    // keyed by a hash of their inputs, so a cached result can only answer an identical input —
    // never put one person's data into another's PDF. Before T-0156 everything was evicted after
    // every render (evict(0)), which made every PDF a cold compile.
    comemo::evict(MEMO_MAX_AGE);
    let pdf = result?;
    if pdf.len() > MAX_PDF_BYTES {
        return Err(RenderError::TooLarge);
    }
    Ok(pdf)
}

/// JSON → Typst value. Floats become Typst floats (callers pass integers and strings only).
pub fn to_value(json: &serde_json::Value) -> Value {
    match json {
        serde_json::Value::Null => Value::None,
        serde_json::Value::Bool(b) => b.into_value(),
        serde_json::Value::Number(n) => match n.as_i64() {
            Some(i) => i.into_value(),
            None => n.as_f64().unwrap_or_default().into_value(),
        },
        serde_json::Value::String(s) => Str::from(s.as_str()).into_value(),
        serde_json::Value::Array(items) => {
            Value::Array(items.iter().map(to_value).collect::<Array>())
        }
        serde_json::Value::Object(map) => {
            let mut dict = Dict::new();
            for (key, value) in map {
                dict.insert(Str::from(key.as_str()), to_value(value));
            }
            Value::Dict(dict)
        }
    }
}

/// `halalas` as `12,500.00` (the printed money format of every document).
pub fn format_money(halalas: i64) -> String {
    let sign = if halalas < 0 { "-" } else { "" };
    let abs = halalas.unsigned_abs();
    let riyals = (abs / 100).to_string();
    let mut grouped = String::with_capacity(riyals.len() + riyals.len() / 3);
    for (i, c) in riyals.chars().enumerate() {
        if i > 0 && (riyals.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(c);
    }
    format!("{sign}{grouped}.{:02}", abs % 100)
}

/// A civil date as `DD/MM/YYYY` (the printed date format of every document).
pub fn format_date(date: chrono::NaiveDate) -> String {
    use chrono::Datelike;
    format!("{:02}/{:02}/{:04}", date.day(), date.month(), date.year())
}

/// `text` as a QR code (error correction M, quiet zone) in an SVG document.
pub fn qr_svg(text: &str) -> Result<String, RenderError> {
    let code = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::M)
        .map_err(|_| RenderError::Qr)?;
    Ok(code
        .render::<qrcode::render::svg::Color<'_>>()
        .min_dimensions(160, 160)
        .quiet_zone(true)
        .build())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const LAYOUT: &str = r#"
#set page(paper: "a4", margin: 2cm)
#set text(font: ("noto naskh arabic", "open sans"), lang: sys.inputs.lang, dir: if sys.inputs.lang == "ar" { rtl } else { ltr })
#sys.inputs.body
#image(bytes(sys.inputs.qr), format: "svg", width: 3cm)
"#;

    #[test]
    fn the_bundled_fonts_are_named_as_documented() {
        let families = bundled_families();
        assert!(!families.is_empty(), "no fonts loaded");
        for family in FONT_FAMILIES {
            assert!(
                families.iter().any(|f| f == family),
                "family {family} missing from {families:?}"
            );
        }
    }

    #[test]
    fn an_arabic_document_renders_to_pdf() {
        let qr = qr_svg("https://example.test/verify/ABCD-EFGH").unwrap();
        let pdf = render_pdf(
            LAYOUT,
            &json!({ "lang": "ar", "body": "شهادة تعريف بالراتب — Salary 12,500.00 SAR #*_[x]", "qr": qr }),
        )
        .unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        assert!(pdf.len() < MAX_PDF_BYTES);
    }

    #[test]
    fn a_warm_memo_gives_the_same_pdf_as_a_cold_one() {
        // T-0156: memoized results stay between renders. The bytes must be those of a cold render,
        // and the second person's PDF must not carry anything of the first's.
        let qr_a = qr_svg("https://example.test/verify/AAAA-AAAA").unwrap();
        let qr_b = qr_svg("https://example.test/verify/BBBB-BBBB").unwrap();
        let a = json!({ "lang": "ar", "body": "الموظف أ — Salary 12,500.00 SAR", "qr": qr_a });
        let b = json!({ "lang": "en", "body": "Employee B — Salary 9,000.00 SAR", "qr": qr_b });
        comemo::evict(0);
        let cold_a = render_pdf(LAYOUT, &a).unwrap();
        comemo::evict(0);
        let cold_b = render_pdf(LAYOUT, &b).unwrap();
        // Warm: A then B then A again, without a full eviction in between.
        let warm_a = render_pdf(LAYOUT, &a).unwrap();
        let warm_b = render_pdf(LAYOUT, &b).unwrap();
        let warm_a_again = render_pdf(LAYOUT, &a).unwrap();
        assert_eq!(warm_a, cold_a);
        assert_eq!(warm_b, cold_b);
        assert_eq!(warm_a_again, cold_a);
        assert_ne!(cold_a, cold_b);
    }

    #[test]
    fn input_text_is_never_markup() {
        // `#` code in an input string is typeset as text; it would fail to compile as code.
        let pdf = render_pdf(
            "#sys.inputs.body",
            &json!({ "body": "#read(\"/etc/passwd\") #panic(\"x\")" }),
        );
        assert!(pdf.is_ok());
    }

    #[test]
    fn the_world_is_sealed() {
        let error = render_pdf("#read(\"/etc/hosts\")", &json!({})).unwrap_err();
        assert!(matches!(error, RenderError::Compile(..)));
        let error = render_pdf("#import \"@preview/x:0.1.0\": *", &json!({})).unwrap_err();
        assert!(matches!(error, RenderError::Compile(..)));
        let error = render_pdf("#datetime.today().year()", &json!({})).unwrap_err();
        assert!(matches!(error, RenderError::Compile(..)));
    }

    #[test]
    fn json_converts_to_typst_values() {
        let value = to_value(&json!({"a": [1, "x", null, true]}));
        let Value::Dict(dict) = value else {
            panic!("not a dict")
        };
        assert_eq!(dict.len(), 1);
    }
}
