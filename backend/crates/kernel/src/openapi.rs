//! OpenAPI schemas for kernel wire types (feature `openapi`), written by hand because their
//! serde shape differs from their Rust shape. They must stay identical (after normalization) to
//! the schemas of the same name in contracts/openapi.yaml; `contracts/tools` checks that.

use utoipa::openapi::RefOr;
use utoipa::openapi::schema::{
    KnownFormat, ObjectBuilder, OneOfBuilder, Ref, Schema, SchemaFormat, Type,
};
use utoipa::{PartialSchema, ToSchema};

use crate::dates::{CalendarSource, CivilDate, HIJRI_DATE_PATTERN, HijriDate, RecordedDate};
use crate::instant::Timestamp;
use crate::money::Money;

fn string_with(format: Option<KnownFormat>) -> ObjectBuilder {
    ObjectBuilder::new()
        .schema_type(Type::String)
        .format(format.map(SchemaFormat::KnownFormat))
}

impl PartialSchema for Money {
    fn schema() -> RefOr<Schema> {
        ObjectBuilder::new()
            .schema_type(Type::Integer)
            .format(Some(SchemaFormat::KnownFormat(KnownFormat::Int64)))
            .description(Some(
                "Amount in halalas (1 SAR = 100 halalas), signed 64-bit integer. Never a decimal.",
            ))
            .examples([150_050])
            .into()
    }
}
impl ToSchema for Money {}

impl PartialSchema for CivilDate {
    fn schema() -> RefOr<Schema> {
        string_with(Some(KnownFormat::Date))
            .description(Some(
                "Gregorian calendar date, YYYY-MM-DD, no time or zone.",
            ))
            .examples(["2027-03-01"])
            .into()
    }
}
impl ToSchema for CivilDate {}

impl PartialSchema for HijriDate {
    fn schema() -> RefOr<Schema> {
        string_with(None)
            .pattern(Some(HIJRI_DATE_PATTERN))
            .description(Some(
                "Umm al-Qura Hijri date exactly as written on the source document, YYYY-MM-DD.",
            ))
            .examples(["1448-09-23"])
            .into()
    }
}
impl ToSchema for HijriDate {}

impl PartialSchema for Timestamp {
    fn schema() -> RefOr<Schema> {
        string_with(Some(KnownFormat::DateTime))
            .description(Some(
                "Instant in UTC, RFC 3339 with milliseconds and Z, e.g. 2026-12-07T09:00:00.000Z.",
            ))
            .examples(["2026-12-07T09:00:00.000Z"])
            .into()
    }
}
impl ToSchema for Timestamp {}

impl PartialSchema for RecordedDate {
    fn schema() -> RefOr<Schema> {
        let nullable_hijri = OneOfBuilder::new()
            .item(ObjectBuilder::new().schema_type(Type::Null))
            .item(Ref::from_schema_name(HijriDate::name()));
        ObjectBuilder::new()
            .schema_type(Type::Object)
            .description(Some(
                "A civil date from a document: the Gregorian value always, plus the Hijri value as written when calendar_source is HIJRI (null otherwise).",
            ))
            .property("gregorian", Ref::from_schema_name(CivilDate::name()))
            .required("gregorian")
            .property("hijri", nullable_hijri)
            .required("hijri")
            .property("calendar_source", Ref::from_schema_name(CalendarSource::name()))
            .required("calendar_source")
            .into()
    }
}

impl ToSchema for RecordedDate {
    fn schemas(schemas: &mut Vec<(String, RefOr<Schema>)>) {
        schemas.push((CivilDate::name().into_owned(), CivilDate::schema()));
        schemas.push((HijriDate::name().into_owned(), HijriDate::schema()));
        schemas.push((
            CalendarSource::name().into_owned(),
            CalendarSource::schema(),
        ));
    }
}
