//! The scanner port. A received file stays in quarantine until a scanner says it is clean.
//!
//! The only scanner here is the one for local work and tests: it approves the invented sample
//! files that are compiled in, reports the industry's harmless test marker as harmful, and decides
//! nothing about anything else. [`crate::config`] refuses it outside the `local` and `test`
//! environments. The real scanner is the Owner's decision (card T-0111).

use std::sync::Arc;

use ::jobs::BoxFuture;

use crate::content::sha256_of;

pub use crate::sample_pdf::SAMPLE_PDF;
pub const SAMPLE_PNG: &[u8] = include_bytes!("../samples/sample-photo.png");
pub const SAMPLE_JPEG: &[u8] = include_bytes!("../samples/sample-scan.jpg");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Clean,
    Infected,
    /// The scanner looked and cannot say. The file stays closed.
    Undecided,
}

/// The scanner could not run (retried).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanUnavailable;

pub trait Scanner: Send + Sync + 'static {
    /// Stored with the verdict (`^[a-z][a-z0-9_.-]{0,62}$`).
    fn code(&self) -> &'static str;
    fn scan<'a>(&'a self, bytes: &'a [u8]) -> BoxFuture<'a, Result<Verdict, ScanUnavailable>>;
}

/// The scanners a setting can choose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScannerKind {
    /// [`TestScanner`]; local work and tests only.
    Test,
}

impl ScannerKind {
    pub fn build(self) -> Arc<dyn Scanner> {
        match self {
            ScannerKind::Test => Arc::new(TestScanner),
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct TestScanner;

impl Scanner for TestScanner {
    fn code(&self) -> &'static str {
        "test"
    }

    fn scan<'a>(&'a self, bytes: &'a [u8]) -> BoxFuture<'a, Result<Verdict, ScanUnavailable>> {
        Box::pin(async move { Ok(judge(bytes)) })
    }
}

fn judge(bytes: &[u8]) -> Verdict {
    let marker = harmless_test_marker();
    if bytes
        .windows(marker.len())
        .any(|window| window == marker.as_bytes())
    {
        return Verdict::Infected;
    }
    if [SAMPLE_PDF, SAMPLE_PNG, SAMPLE_JPEG]
        .iter()
        .any(|sample| sha256_of(sample) == sha256_of(bytes))
    {
        Verdict::Clean
    } else {
        Verdict::Undecided
    }
}

/// A part of the EICAR anti-virus test text (harmless by design). Put together at run time, so
/// that no scanner on a developer's machine takes this source file away.
pub fn harmless_test_marker() -> String {
    ["EICAR-STANDARD", "ANTIVIRUS", "TEST-FILE"].join("-")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_invented_samples_are_clean() {
        for sample in [SAMPLE_PDF, SAMPLE_PNG, SAMPLE_JPEG] {
            assert_eq!(judge(sample), Verdict::Clean);
            let mut changed = sample.to_vec();
            changed.push(0);
            assert_eq!(judge(&changed), Verdict::Undecided);
        }
        assert_eq!(judge(b"%PDF-1.4 another file"), Verdict::Undecided);
        assert_eq!(judge(b""), Verdict::Undecided);
    }

    #[test]
    fn the_test_marker_is_harmful_inside_any_file() {
        let mut bytes = SAMPLE_PDF.to_vec();
        bytes.extend(harmless_test_marker().bytes());
        assert_eq!(judge(&bytes), Verdict::Infected);
    }
}
