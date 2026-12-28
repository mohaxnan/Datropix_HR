//! Company letter numbers (card T-0176 S2, rule L8, migration 0122). Off by default: a letter then
//! prints `HR-` + 8 hex digits of its id, as before. When HR turns numbering on, an issued letter
//! takes `<prefix>-<year>-<sequence>` (or `<prefix>-<sequence>` without a year) from the series of
//! its legal entity, or from the company's series when the entity has none.
//!
//! The number is taken in the transaction that issues the letter, under the counter row's lock:
//! issued letters of a series and year carry consecutive numbers, without a gap or a duplicate (a
//! failed issue uses none). A revoked letter keeps its number. A number that another letter already
//! carries (its prefix moved from one series to another) is refused: that letter ends in
//! ISSUE_FAILED with `NUMBER_TAKEN:<number>`, the counter moves past the used numbers, and HR
//! issues the letter again.
//!
//! The mode is not stored on its own: it is what the ACTIVE series say (none = OFF, only the
//! company's = PER_COMPANY, any of a legal entity = PER_LEGAL_ENTITY). A series that is switched
//! off keeps its counters, so switching it on again never repeats a number.

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{Datelike, NaiveDate};
use db::TenantTx;
use kernel::{AppError, FieldError};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::{Letters, TEMPLATE_MANAGE, TEMPLATE_READ, field_error, query_failed};

pub const NUMBERING_UPDATED: Action = Action::new("letters.numbering.update");
pub const MIN_PADDING: i16 = 3;
pub const MAX_PADDING: i16 = 8;
pub const MAX_PREFIX: usize = 12;
/// At most this many series in one save.
pub const MAX_SERIES: usize = 200;

/// Which letters are numbered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum NumberingMode {
    /// No company number: the reference stays `HR-` + 8 hex digits.
    Off,
    /// One series for the whole company.
    PerCompany,
    /// A series per legal entity; the company's series (if given) serves the others.
    PerLegalEntity,
}

/// The year printed in a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum YearBasis {
    Gregorian,
    /// Umm al-Qura; a day outside its table counts by the Gregorian year.
    Hijri,
    /// No year part: the sequence never restarts.
    None,
}

impl YearBasis {
    pub const fn db_value(self) -> &'static str {
        match self {
            YearBasis::Gregorian => "GREGORIAN",
            YearBasis::Hijri => "HIJRI",
            YearBasis::None => "NONE",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "GREGORIAN" => Some(YearBasis::Gregorian),
            "HIJRI" => Some(YearBasis::Hijri),
            "NONE" => Some(YearBasis::None),
            _ => None,
        }
    }

    /// The year a letter issued on `day` counts in (0 = no year part).
    pub fn year_of(self, day: NaiveDate) -> i32 {
        match self {
            YearBasis::Gregorian => day.year(),
            YearBasis::Hijri => kernel::dates::to_hijri(day)
                .map_or_else(|| day.year(), |hijri| i32::from(hijri.year())),
            YearBasis::None => 0,
        }
    }
}

/// A number series as stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct NumberSeries {
    /// `null` = the company's series.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub legal_entity_id: Option<Uuid>,
    pub prefix: String,
    pub year_basis: YearBasis,
    pub padding: i16,
    /// Off = kept (with its counters) but not used.
    pub active: bool,
    /// The number the next letter issued today would take from this series.
    pub next_number: String,
}

/// The numbering of the company's letters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LetterNumbering {
    pub mode: NumberingMode,
    pub series: Vec<NumberSeries>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct NumberSeriesInput {
    /// `null` (or omitted) = the company's series.
    pub legal_entity_id: Option<Uuid>,
    /// 1–12 characters of `A`–`Z` and `0`–`9`; no two series share one.
    pub prefix: String,
    pub year_basis: YearBasis,
    /// 3–8: the sequence is padded with zeros to this many digits.
    pub padding: i16,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct LetterNumberingInput {
    pub mode: NumberingMode,
    /// OFF: none. PER_COMPANY: exactly the company's series. PER_LEGAL_ENTITY: one per legal
    /// entity that numbers its letters, and optionally the company's series for the others.
    #[serde(default)]
    pub series: Vec<NumberSeriesInput>,
}

/// `<prefix>-<year>-<sequence>`, or `<prefix>-<sequence>` when `year` is 0.
pub fn format_number(prefix: &str, year: i32, sequence: i64, padding: i16) -> String {
    let width = usize::try_from(padding).unwrap_or(3);
    if year == 0 {
        format!("{prefix}-{sequence:0width$}")
    } else {
        format!("{prefix}-{year}-{sequence:0width$}")
    }
}

fn is_prefix(prefix: &str) -> bool {
    (1..=MAX_PREFIX).contains(&prefix.len())
        && prefix
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

/// The shape problems of a save (`series` OUT_OF_RANGE / REQUIRED / NOT_ALLOWED,
/// `series[i].prefix` INVALID_VALUE / DUPLICATE, `series[i].padding` OUT_OF_RANGE,
/// `series[i].legal_entity_id` DUPLICATE / REQUIRED / NOT_ALLOWED).
pub fn input_problems(input: &LetterNumberingInput) -> Vec<FieldError> {
    let mut problems = Vec::new();
    let series = &input.series;
    if series.len() > MAX_SERIES {
        return vec![field_error("series", "OUT_OF_RANGE")];
    }
    match input.mode {
        NumberingMode::Off => {
            if !series.is_empty() {
                problems.push(field_error("series", "NOT_ALLOWED"));
            }
        }
        NumberingMode::PerCompany => {
            if series.len() != 1 {
                problems.push(field_error("series", "REQUIRED"));
            }
            for (i, one) in series.iter().enumerate() {
                if one.legal_entity_id.is_some() {
                    problems.push(field_error(
                        format!("series[{i}].legal_entity_id"),
                        "NOT_ALLOWED",
                    ));
                }
            }
        }
        NumberingMode::PerLegalEntity => {
            if !series.iter().any(|one| one.legal_entity_id.is_some()) {
                problems.push(field_error("series", "REQUIRED"));
            }
        }
    }
    for (i, one) in series.iter().enumerate() {
        if !is_prefix(&one.prefix) {
            problems.push(field_error(format!("series[{i}].prefix"), "INVALID_VALUE"));
        } else if series[..i].iter().any(|other| other.prefix == one.prefix) {
            problems.push(field_error(format!("series[{i}].prefix"), "DUPLICATE"));
        }
        if !(MIN_PADDING..=MAX_PADDING).contains(&one.padding) {
            problems.push(field_error(format!("series[{i}].padding"), "OUT_OF_RANGE"));
        }
        if series[..i]
            .iter()
            .any(|other| other.legal_entity_id == one.legal_entity_id)
        {
            problems.push(field_error(
                format!("series[{i}].legal_entity_id"),
                "DUPLICATE",
            ));
        }
    }
    problems
}

struct Stored {
    id: Uuid,
    legal_entity_id: Option<Uuid>,
    prefix: String,
    year_basis: YearBasis,
    padding: i16,
    active: bool,
}

async fn stored(tx: &mut TenantTx, lock: bool) -> Result<Vec<Stored>, AppError> {
    const READ: &str = "SELECT id, legal_entity_id, prefix, year_basis, padding, active FROM letter_number_series \
                        WHERE tenant_id = $1 ORDER BY legal_entity_id NULLS FIRST, id";
    const READ_LOCKED: &str = "SELECT id, legal_entity_id, prefix, year_basis, padding, active FROM letter_number_series \
                               WHERE tenant_id = $1 ORDER BY legal_entity_id NULLS FIRST, id FOR UPDATE";
    let query = if lock {
        sqlx::query(READ_LOCKED)
    } else {
        sqlx::query(READ)
    };
    let rows = query
        .bind(tx.tenant().tenant_id.as_uuid())
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("read letter number series"))?;
    rows.iter()
        .map(|row| {
            let basis: String = row.try_get("year_basis")?;
            Ok(Stored {
                id: row.try_get("id")?,
                legal_entity_id: row.try_get("legal_entity_id")?,
                prefix: row.try_get("prefix")?,
                year_basis: YearBasis::from_db(&basis)
                    .ok_or_else(|| sqlx::Error::Decode("unknown year basis".into()))?,
                padding: row.try_get("padding")?,
                active: row.try_get("active")?,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(query_failed("decode letter number series"))
}

fn mode_of(series: &[Stored]) -> NumberingMode {
    let mut active = series.iter().filter(|one| one.active);
    if active.clone().any(|one| one.legal_entity_id.is_some()) {
        NumberingMode::PerLegalEntity
    } else if active.next().is_some() {
        NumberingMode::PerCompany
    } else {
        NumberingMode::Off
    }
}

async fn view(tx: &mut TenantTx, today: NaiveDate) -> Result<LetterNumbering, AppError> {
    let series = stored(tx, false).await?;
    let mode = mode_of(&series);
    let mut out = Vec::with_capacity(series.len());
    for one in series {
        let year = one.year_basis.year_of(today);
        let next: Option<i64> = sqlx::query_scalar(
            "SELECT next_value FROM letter_number_counters WHERE tenant_id = $1 AND series_id = $2 AND year = $3",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(one.id)
        .bind(year)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("read letter number counter"))?;
        out.push(NumberSeries {
            next_number: format_number(&one.prefix, year, next.unwrap_or(1), one.padding),
            legal_entity_id: one.legal_entity_id,
            prefix: one.prefix,
            year_basis: one.year_basis,
            padding: one.padding,
            active: one.active,
        });
    }
    Ok(LetterNumbering { mode, series: out })
}

/// Needs `letters.template.read` (company-wide).
pub async fn get(module: &Letters, caller: &Caller<'_>) -> Result<LetterNumbering, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TEMPLATE_READ).await?;
    let numbering = view(&mut tx, module.today()).await?;
    tx.commit().await?;
    Ok(numbering)
}

/// Needs `letters.template.manage` (company-wide). 422 as [`input_problems`], plus
/// `series[i].legal_entity_id` UNKNOWN and `series[i].prefix` DUPLICATE for a prefix another
/// stored series holds. Series left out of the save are switched off, never deleted; counters are
/// never reset. Letters already issued keep their number. Audited.
pub async fn update(
    module: &Letters,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &LetterNumberingInput,
) -> Result<LetterNumbering, AppError> {
    let problems = input_problems(input);
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    let today = module.today();
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, TEMPLATE_MANAGE).await?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let before = view(&mut tx, today).await?;
    let existing = stored(&mut tx, true).await?;
    let entities: Vec<Uuid> = tenancy::legal_entities::names(&mut tx)
        .await?
        .into_iter()
        .map(|(id, _, _)| id)
        .collect();
    let mut problems = Vec::new();
    for (i, one) in input.series.iter().enumerate() {
        if one
            .legal_entity_id
            .is_some_and(|entity| !entities.contains(&entity))
        {
            problems.push(field_error(
                format!("series[{i}].legal_entity_id"),
                "UNKNOWN",
            ));
        }
        if existing
            .iter()
            .any(|other| other.legal_entity_id != one.legal_entity_id && other.prefix == one.prefix)
        {
            problems.push(field_error(format!("series[{i}].prefix"), "DUPLICATE"));
        }
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    sqlx::query("UPDATE letter_number_series SET active = false WHERE tenant_id = $1 AND active")
        .bind(tenant)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("switch letter number series off"))?;
    for one in &input.series {
        match existing
            .iter()
            .find(|other| other.legal_entity_id == one.legal_entity_id)
        {
            Some(row) => sqlx::query(
                "UPDATE letter_number_series SET prefix = $3, year_basis = $4, padding = $5, active = true \
                 WHERE tenant_id = $1 AND id = $2",
            )
            .bind(tenant)
            .bind(row.id)
            .bind(&one.prefix)
            .bind(one.year_basis.db_value())
            .bind(one.padding)
            .execute(&mut *tx)
            .await
            .map_err(query_failed("update letter number series"))?,
            None => sqlx::query(
                "INSERT INTO letter_number_series (tenant_id, legal_entity_id, prefix, year_basis, padding, active) \
                 VALUES ($1, $2, $3, $4, $5, true)",
            )
            .bind(tenant)
            .bind(one.legal_entity_id)
            .bind(&one.prefix)
            .bind(one.year_basis.db_value())
            .bind(one.padding)
            .execute(&mut *tx)
            .await
            .map_err(query_failed("insert letter number series"))?,
        };
    }
    let after = view(&mut tx, today).await?;
    let plain = |numbering: &LetterNumbering| {
        json!({
            "mode": numbering.mode,
            "series": numbering.series.iter().map(|one| json!({
                "legal_entity_id": one.legal_entity_id, "prefix": one.prefix,
                "year_basis": one.year_basis, "padding": one.padding, "active": one.active,
            })).collect::<Vec<_>>(),
        })
    };
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: NUMBERING_UPDATED,
            entity_type: "letter_numbering",
            entity_id: None,
            before: Some(plain(&before)),
            after: Some(plain(&after)),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

/// What [`assign`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Assigned {
    /// Numbering is off for the letter.
    Off,
    Number(String),
    /// Another letter already carries this number (the prefix belonged to another series before).
    /// The counter now stands after every number used with the prefix and year, so the series
    /// goes on once the caller commits.
    Taken(String),
}

/// Takes the next number for a letter of `legal_entity_id` issued on `issued_on`, in the issue
/// transaction. The counter row stays locked until the transaction ends, so two issues at the
/// same moment take two consecutive numbers.
pub(crate) async fn assign(
    tx: &mut TenantTx,
    legal_entity_id: Uuid,
    issued_on: NaiveDate,
) -> Result<Assigned, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let row = sqlx::query(
        "SELECT id, prefix, year_basis, padding FROM letter_number_series \
         WHERE tenant_id = $1 AND active AND (legal_entity_id = $2 OR legal_entity_id IS NULL) \
         ORDER BY legal_entity_id NULLS LAST LIMIT 1",
    )
    .bind(tenant)
    .bind(legal_entity_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find letter number series"))?;
    let Some(row) = row else {
        return Ok(Assigned::Off);
    };
    let decoded = (|| -> Result<(Uuid, String, String, i16), sqlx::Error> {
        Ok((
            row.try_get("id")?,
            row.try_get("prefix")?,
            row.try_get("year_basis")?,
            row.try_get("padding")?,
        ))
    })()
    .map_err(query_failed("decode letter number series"))?;
    let (series_id, prefix, basis, padding) = decoded;
    let year = YearBasis::from_db(&basis)
        .ok_or_else(AppError::internal)?
        .year_of(issued_on);
    let sequence: i64 = sqlx::query_scalar(
        "INSERT INTO letter_number_counters (tenant_id, series_id, year, next_value) VALUES ($1, $2, $3, 2) \
         ON CONFLICT (tenant_id, series_id, year) \
         DO UPDATE SET next_value = letter_number_counters.next_value + 1 \
         RETURNING next_value - 1",
    )
    .bind(tenant)
    .bind(series_id)
    .bind(year)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("take letter number"))?;
    let number = format_number(&prefix, year, sequence, padding);
    let taken: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM hr_letters WHERE tenant_id = $1 AND letter_number = $2)",
    )
    .bind(tenant)
    .bind(&number)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check letter number"))?;
    if !taken {
        return Ok(Assigned::Number(number));
    }
    // Everything before the sequence. A prefix is A-Z and 0-9 only, so it is a safe pattern.
    let start = if year == 0 {
        format!("{prefix}-")
    } else {
        format!("{prefix}-{year}-")
    };
    sqlx::query(
        "UPDATE letter_number_counters SET next_value = ( \
             SELECT max(substr(letter_number, char_length($4) + 1)::bigint) + 1 FROM hr_letters \
             WHERE tenant_id = $1 AND letter_number ~ ('^' || $4 || '[0-9]+$')) \
         WHERE tenant_id = $1 AND series_id = $2 AND year = $3",
    )
    .bind(tenant)
    .bind(series_id)
    .bind(year)
    .bind(&start)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("move letter number counter"))?;
    Ok(Assigned::Taken(number))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn series(entity: Option<u128>, prefix: &str, padding: i16) -> NumberSeriesInput {
        NumberSeriesInput {
            legal_entity_id: entity.map(Uuid::from_u128),
            prefix: prefix.to_owned(),
            year_basis: YearBasis::Gregorian,
            padding,
        }
    }

    fn codes(problems: Vec<FieldError>) -> Vec<(String, String)> {
        problems.into_iter().map(|p| (p.field, p.code)).collect()
    }

    fn pair(field: &str, code: &str) -> (String, String) {
        (field.to_owned(), code.to_owned())
    }

    #[test]
    fn numbers_are_built_from_prefix_year_and_padded_sequence() {
        assert_eq!(format_number("HR", 2027, 1, 3), "HR-2027-001");
        assert_eq!(format_number("HR", 1448, 42, 5), "HR-1448-00042");
        assert_eq!(format_number("L", 0, 7, 4), "L-0007");
        // A sequence longer than the padding is printed whole.
        assert_eq!(format_number("HR", 2027, 12345, 3), "HR-2027-12345");
        // The longest number fits the column (40 characters).
        assert!(format_number("ABCDEFGHIJKL", 9999, 99_999_999, 8).len() <= 40);
    }

    #[test]
    fn the_year_follows_the_basis() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        assert_eq!(YearBasis::Gregorian.year_of(day), 2026);
        assert_eq!(YearBasis::Hijri.year_of(day), 1448);
        assert_eq!(YearBasis::None.year_of(day), 0);
        // Outside the Umm al-Qura table the Gregorian year counts.
        let far = NaiveDate::from_ymd_opt(1700, 1, 1).unwrap();
        assert_eq!(YearBasis::Hijri.year_of(far), 1700);
        for basis in [YearBasis::Gregorian, YearBasis::Hijri, YearBasis::None] {
            assert_eq!(YearBasis::from_db(basis.db_value()), Some(basis));
            assert_eq!(serde_json::to_value(basis).unwrap(), basis.db_value());
        }
    }

    #[test]
    fn a_save_is_checked_by_mode() {
        let input = |mode, series| LetterNumberingInput { mode, series };
        assert!(input_problems(&input(NumberingMode::Off, vec![])).is_empty());
        assert_eq!(
            codes(input_problems(&input(
                NumberingMode::Off,
                vec![series(None, "HR", 3)]
            ))),
            vec![pair("series", "NOT_ALLOWED")]
        );
        assert!(
            input_problems(&input(
                NumberingMode::PerCompany,
                vec![series(None, "HR", 3)]
            ))
            .is_empty()
        );
        assert_eq!(
            codes(input_problems(&input(NumberingMode::PerCompany, vec![]))),
            vec![pair("series", "REQUIRED")]
        );
        assert_eq!(
            codes(input_problems(&input(
                NumberingMode::PerCompany,
                vec![series(Some(1), "HR", 3)]
            ))),
            vec![pair("series[0].legal_entity_id", "NOT_ALLOWED")]
        );
        assert!(
            input_problems(&input(
                NumberingMode::PerLegalEntity,
                vec![series(Some(1), "RUH", 4), series(None, "HR", 3)]
            ))
            .is_empty()
        );
        assert_eq!(
            codes(input_problems(&input(
                NumberingMode::PerLegalEntity,
                vec![series(None, "HR", 3)]
            ))),
            vec![pair("series", "REQUIRED")]
        );
        assert_eq!(
            codes(input_problems(&input(
                NumberingMode::PerLegalEntity,
                vec![
                    series(Some(1), "hr-1", 2),
                    series(Some(1), "RUH", 9),
                    series(Some(2), "RUH", 3),
                ]
            ))),
            vec![
                pair("series[0].prefix", "INVALID_VALUE"),
                pair("series[0].padding", "OUT_OF_RANGE"),
                pair("series[1].padding", "OUT_OF_RANGE"),
                pair("series[1].legal_entity_id", "DUPLICATE"),
                pair("series[2].prefix", "DUPLICATE"),
            ]
        );
    }
}
