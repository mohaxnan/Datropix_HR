//! The public check of a printed letter (card T-0123): anyone holding the paper (a bank, an
//! embassy) types the code or scans the QR. No sign-in, no tenant: the code's SHA-256 goes through
//! the door `letters_verify` (migration 0023), which answers only validity, letter type and issue
//! date. Nothing else of the letter, the employee or the company is ever returned.
//!
//! The answer for an unknown code, a malformed code and a letter that was never issued is the same
//! (`valid: false`, no type, no date). A REVOKED letter answers `valid: false` with its type and
//! date, so the reader knows the paper was withdrawn. Codes carry 80 random bits: guessing is not
//! practical; the api rate-limits the route per source as well.

use chrono::NaiveDate;
use db::Database;
use kernel::{AppError, CivilDate};
use serde::Serialize;

use crate::LetterType;
use crate::render::{code_hash, normalize_code};

/// The answer of the public check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LetterVerification {
    /// True only for an issued letter that was not revoked.
    pub valid: bool,
    /// Present for an issued or revoked letter.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub letter_type: Option<LetterType>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub issued_on: Option<CivilDate>,
}

impl LetterVerification {
    const NOT_VALID: LetterVerification = LetterVerification {
        valid: false,
        letter_type: None,
        issued_on: None,
    };
}

/// Checks a code (any case, dashes and spaces ignored).
pub async fn verify(database: &Database, code: &str) -> Result<LetterVerification, AppError> {
    let Some(normalized) = normalize_code(code) else {
        return Ok(LetterVerification::NOT_VALID);
    };
    let mut tx = database.begin_without_tenant().await?;
    let row: Option<(String, NaiveDate, bool)> =
        sqlx::query_as("SELECT letter_type, issued_on, valid FROM letters_verify($1)")
            .bind(code_hash(&normalized))
            .fetch_optional(&mut *tx)
            .await
            .map_err(crate::query_failed("verify letter"))?;
    tx.commit().await?;
    Ok(match row {
        Some((letter_type, issued_on, valid)) => LetterVerification {
            valid,
            letter_type: LetterType::from_db(&letter_type),
            issued_on: Some(CivilDate::from_naive(issued_on)),
        },
        None => LetterVerification::NOT_VALID,
    })
}
