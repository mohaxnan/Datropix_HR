//! Shared helpers: validation, error mapping, Hijri-aware dates, keyset cursors.

use chrono::NaiveDate;
use db::{DbError, TenantTx};
use kernel::{AppError, ErrorCode, FieldError, HijriDate, PageInfo, RecordedDate};
use uuid::Uuid;

pub(crate) fn field_error(field: impl Into<String>, code: &str) -> FieldError {
    FieldError {
        field: field.into(),
        code: code.to_owned(),
    }
}

/// Logs a failed statement by SQLSTATE only (never values) and maps it to the API error.
pub(crate) fn query_failed(what: &'static str) -> impl FnOnce(sqlx::Error) -> AppError {
    move |error| {
        let error = DbError::from(error);
        tracing::error!(
            sqlstate = error.sqlstate().as_deref().unwrap_or("none"),
            what,
            "people statement failed"
        );
        AppError::from(error)
    }
}

/// Maps a write failure: a unique key → 409 on the field whose column the constraint names; a
/// foreign key → 400 INVALID_REFERENCE (insert) or 409 IN_USE (delete); a CHECK → 400; anything
/// else is logged by SQLSTATE and is a server error. `fields` = (column fragment, API field).
pub(crate) fn write_failed(
    what: &'static str,
    fields: &'static [(&'static str, &'static str)],
) -> impl FnOnce(sqlx::Error) -> AppError {
    move |error| {
        if let sqlx::Error::Database(database_error) = &error {
            let code = database_error.code().map(|code| code.into_owned());
            let constraint = database_error.constraint().unwrap_or_default().to_owned();
            let field = fields
                .iter()
                .find(|(column, _)| constraint.contains(column))
                .map(|(_, field)| *field);
            match (code.as_deref(), field) {
                (Some("23505"), Some(field)) => {
                    return AppError {
                        code: ErrorCode::Conflict,
                        message: "A record with this value already exists.".to_owned(),
                        details: vec![field_error(field, "DUPLICATE")],
                    };
                }
                (Some("23503"), Some(field)) => {
                    return AppError::validation(vec![field_error(field, "INVALID_REFERENCE")]);
                }
                (Some("23503"), None) => {
                    return AppError {
                        code: ErrorCode::Conflict,
                        message: "The record is still in use.".to_owned(),
                        details: vec![field_error("id", "IN_USE")],
                    };
                }
                (Some("23514"), _) => {
                    return AppError::validation(vec![field_error("body", "INVALID_VALUE")]);
                }
                _ => {}
            }
        }
        query_failed(what)(error)
    }
}

/// Collects field errors; [`Check::finish`] answers 400 with all of them.
#[derive(Default)]
pub(crate) struct Check {
    problems: Vec<FieldError>,
}

impl Check {
    pub(crate) fn fail(&mut self, field: &str, code: &str) {
        self.problems.push(field_error(field, code));
    }

    /// Required text, trimmed, 1..=max characters.
    pub(crate) fn text(&mut self, field: &str, value: &str, max: usize) -> String {
        let value = value.trim();
        if value.is_empty() || value.chars().count() > max {
            self.fail(field, "INVALID_VALUE");
        }
        value.to_owned()
    }

    /// Optional text: null stays null; otherwise like [`Check::text`].
    pub(crate) fn opt_text(
        &mut self,
        field: &str,
        value: &Option<String>,
        max: usize,
    ) -> Option<String> {
        value.as_deref().map(|value| self.text(field, value, max))
    }

    /// Optional value normalized by `normalize` and accepted by `valid`.
    pub(crate) fn opt_format(
        &mut self,
        field: &str,
        value: &Option<String>,
        normalize: fn(&str) -> String,
        valid: fn(&str) -> bool,
    ) -> Option<String> {
        value
            .as_deref()
            .map(|value| self.format(field, value, normalize, valid))
    }

    pub(crate) fn format(
        &mut self,
        field: &str,
        value: &str,
        normalize: fn(&str) -> String,
        valid: fn(&str) -> bool,
    ) -> String {
        let value = normalize(value);
        if !valid(&value) {
            self.fail(field, "INVALID_FORMAT");
        }
        value
    }

    pub(crate) fn finish(self) -> Result<(), AppError> {
        if self.problems.is_empty() {
            Ok(())
        } else {
            Err(AppError::validation(self.problems))
        }
    }
}

/// The stored text of each variant of an enum (and back; an unknown stored text is a server error).
macro_rules! db_text {
    ($name:ident { $($variant:ident => $text:literal),+ $(,)? }) => {
        impl $name {
            pub(crate) fn db_value(self) -> &'static str {
                match self { $($name::$variant => $text),+ }
            }

            // Some enums are only written (filter parameters bound into a query, T-0239).
            #[allow(dead_code)]
            pub(crate) fn from_db(value: &str) -> Result<Self, sqlx::Error> {
                match value {
                    $($text => Ok($name::$variant),)+
                    _ => Err(sqlx::Error::Decode(
                        concat!("unknown ", stringify!($name)).into(),
                    )),
                }
            }
        }
    };
}
pub(crate) use db_text;

/// With `deserialize_with` a missing key is an error; its value may still be `null`.
pub(crate) fn required_nullable<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    serde::Deserialize::deserialize(deserializer)
}

/// With `default`, tells a missing key (`None`) from a present one (`Some`, its value or null).
pub(crate) fn present<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    <Option<T> as serde::Deserialize>::deserialize(deserializer).map(Some)
}

/// 409 CONFLICT on one field.
pub(crate) fn conflict(field: &str, code: &str, message: &str) -> AppError {
    AppError {
        code: ErrorCode::Conflict,
        message: message.to_owned(),
        details: vec![field_error(field, code)],
    }
}

// --- formats --------------------------------------------------------------------------------------

pub(crate) fn trimmed(value: &str) -> String {
    value.trim().to_owned()
}

/// Upper case, without spaces (IBAN, passport and document numbers are typed with spaces).
pub(crate) fn compact_upper(value: &str) -> String {
    value
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_uppercase()
}

fn all(value: &str, min: usize, max: usize, ok: fn(char) -> bool) -> bool {
    (min..=max).contains(&value.chars().count()) && value.chars().all(ok)
}

pub(crate) fn is_code(value: &str) -> bool {
    all(value, 1, 30, |c| {
        c.is_ascii_alphanumeric() || c == '_' || c == '-'
    })
}

/// Saudi national ID: 10 digits starting with 1.
pub(crate) fn is_national_id(value: &str) -> bool {
    value.starts_with('1') && all(value, 10, 10, |c| c.is_ascii_digit())
}

/// Iqama (resident ID): 10 digits starting with 2.
pub(crate) fn is_iqama(value: &str) -> bool {
    value.starts_with('2') && all(value, 10, 10, |c| c.is_ascii_digit())
}

pub(crate) fn is_passport(value: &str) -> bool {
    all(value, 5, 20, |c| {
        c.is_ascii_uppercase() || c.is_ascii_digit()
    })
}

/// Saudi IBAN: SA + 22 digits.
pub(crate) fn is_saudi_iban(value: &str) -> bool {
    value.len() == 24 && value.starts_with("SA") && value[2..].chars().all(|c| c.is_ascii_digit())
}

pub(crate) fn is_document_number(value: &str) -> bool {
    all(value, 1, 30, |c| {
        c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-'
    })
}

pub(crate) fn is_mobile(value: &str) -> bool {
    let digits = value.strip_prefix('+').unwrap_or(value);
    all(digits, 8, 15, |c| c.is_ascii_digit())
}

/// Exactly `N` digits (building number, postal code).
pub(crate) fn is_digits<const N: usize>(value: &str) -> bool {
    all(value, N, N, |c| c.is_ascii_digit())
}

pub(crate) fn is_extension(value: &str) -> bool {
    all(value, 1, 6, |c| c.is_ascii_digit())
}

/// Saudi short address: 4 letters and 4 digits.
pub(crate) fn is_short_address(value: &str) -> bool {
    value.is_ascii()
        && value.len() == 8
        && value[..4].chars().all(|c| c.is_ascii_uppercase())
        && value[4..].chars().all(|c| c.is_ascii_digit())
}

/// Lower case, without spaces around it (compared and stored this way).
pub(crate) fn email_form(value: &str) -> String {
    value.trim().to_lowercase()
}

/// A plausible address: one `@`, a dot in the domain, no spaces, at most 254 characters. Whether it
/// receives mail is not known.
pub(crate) fn is_email(value: &str) -> bool {
    let Some((local, domain)) = value.split_once('@') else {
        return false;
    };
    value.chars().count() <= 254
        && !value.chars().any(|c| c.is_whitespace() || c.is_control())
        && !local.is_empty()
        && !domain.contains('@')
        && domain
            .rsplit_once('.')
            .is_some_and(|(name, top)| !name.is_empty() && !top.is_empty())
}

pub(crate) fn is_country(value: &str) -> bool {
    all(value, 3, 3, |c| c.is_ascii_uppercase())
}

pub(crate) fn is_ssco(value: &str) -> bool {
    all(value, 4, 10, |c| c.is_ascii_digit())
}

/// `%`, `_` and `\` taken literally in an ILIKE pattern (default escape `\`).
pub(crate) fn like_pattern(value: &str) -> String {
    let mut pattern = String::with_capacity(value.len() + 2);
    pattern.push('%');
    for c in value.chars() {
        if matches!(c, '%' | '_' | '\\') {
            pattern.push('\\');
        }
        pattern.push(c);
    }
    pattern.push('%');
    pattern
}

// --- dates ----------------------------------------------------------------------------------------

/// The DB pair (Gregorian DATE, Hijri text as written) of a recorded date.
pub(crate) fn date_parts(date: Option<&RecordedDate>) -> (Option<NaiveDate>, Option<String>) {
    match date {
        Some(date) => (
            Some(date.civil_date().as_naive()),
            date.hijri_as_written().map(|hijri| hijri.to_string()),
        ),
        None => (None, None),
    }
}

/// Back from the DB pair; a stored Hijri text that does not parse is a server error.
pub(crate) fn recorded(
    gregorian: Option<NaiveDate>,
    hijri: Option<String>,
) -> Result<Option<RecordedDate>, sqlx::Error> {
    let Some(gregorian) = gregorian else {
        return Ok(None);
    };
    let gregorian = kernel::CivilDate::from_naive(gregorian);
    match hijri {
        None => Ok(Some(RecordedDate::gregorian(gregorian))),
        Some(text) => {
            let hijri: HijriDate = text
                .parse()
                .map_err(|error| sqlx::Error::Decode(Box::new(error)))?;
            Ok(Some(RecordedDate::hijri(gregorian, hijri)))
        }
    }
}

/// Today in Saudi Arabia (civil date for "effective today" and expiry windows).
pub(crate) async fn today(tx: &mut TenantTx) -> Result<NaiveDate, AppError> {
    sqlx::query_scalar("SELECT (now() AT TIME ZONE 'Asia/Riyadh')::date")
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("read today"))
}

// --- cursors --------------------------------------------------------------------------------------

/// Cursor `<key as hex>_<uuid hex>`: only URL-safe base64 characters (the kernel's cursor rule).
pub(crate) fn encode_cursor(key: &str, id: Uuid) -> Result<PageInfo, AppError> {
    let key: String = key.bytes().map(|byte| format!("{byte:02x}")).collect();
    PageInfo::more(format!("{key}_{}", id.simple())).map_err(|_| {
        tracing::error!("people cursor is not URL-safe");
        AppError::internal()
    })
}

pub(crate) fn decode_cursor(cursor: &str) -> Result<(String, Uuid), AppError> {
    let invalid = || AppError::validation(vec![field_error("cursor", "INVALID_VALUE")]);
    let (key, id) = cursor.split_once('_').ok_or_else(invalid)?;
    let id = Uuid::try_parse(id).map_err(|_| invalid())?;
    if key.len() % 2 != 0 || !key.is_ascii() {
        return Err(invalid());
    }
    let bytes = (0..key.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&key[at..at + 2], 16))
        .collect::<Result<Vec<u8>, _>>()
        .map_err(|_| invalid())?;
    let key = String::from_utf8(bytes).map_err(|_| invalid())?;
    Ok((key, id))
}

/// `items` + `page` of one keyset page: `rows` holds up to `limit + 1` items.
pub(crate) fn page_of<T>(
    mut rows: Vec<T>,
    limit: u32,
    cursor_of: impl Fn(&T) -> Result<PageInfo, AppError>,
) -> Result<(Vec<T>, PageInfo), AppError> {
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    if rows.len() > limit {
        rows.truncate(limit);
        let page = match rows.last() {
            Some(last) => cursor_of(last)?,
            None => PageInfo::last(),
        };
        Ok((rows, page))
    } else {
        Ok((rows, PageInfo::last()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert!(is_national_id("1000000001"));
        assert!(!is_national_id("2000000001"));
        assert!(!is_national_id("100000001"));
        assert!(is_iqama("2000000001"));
        assert!(!is_iqama("1000000001"));
        assert!(is_saudi_iban(&compact_upper(
            "sa03 8000 0000 6080 1016 7519"
        )));
        assert!(!is_saudi_iban("DE03800000006080101675"));
        assert!(is_mobile("+966500000001"));
        assert!(!is_mobile("05-0000"));
        assert!(is_email(&email_form(" Staff@Example.Test ")));
        for bad in [
            "staff",
            "@example.test",
            "a@b",
            "a@b.",
            "a b@example.test",
            "a@b@c.test",
        ] {
            assert!(!is_email(bad), "{bad}");
        }
        assert!(is_country("SAU"));
        assert!(!is_country("Sa"));
        assert!(is_passport("A1234567"));
        assert!(is_ssco("2421"));
        assert!(is_code("EMP-001"));
        assert!(!is_code("EMP 001"));
    }

    #[test]
    fn like_pattern_is_literal() {
        assert_eq!(like_pattern("a%b_c\\"), "%a\\%b\\_c\\\\%");
    }

    #[test]
    fn cursor_round_trip() {
        let id = Uuid::now_v7();
        let page = encode_cursor("EMP-001", id).unwrap();
        let cursor = page.next_cursor().unwrap();
        assert_eq!(decode_cursor(cursor).unwrap(), ("EMP-001".to_owned(), id));
        assert!(decode_cursor("nope").is_err());
    }
}
