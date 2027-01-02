//! Public holidays: days that are not working days when a WORKING-day leave is counted, and that attendance
//! does not expect anybody to work. Seeded with the Saudi official holidays ([`crate::law::default_holidays`]).
//!
//! T-0254 S4: a holiday is a date range (`holiday_date` = the first day, `end_date` = the last) with names and a
//! description, which HR adds, edits and deletes. It applies to the whole company (`COMPANY`) or only to the people
//! of chosen work locations, areas or org units (`CHOSEN`; an org unit covers its sub-units). A holiday may be
//! PROPOSED (the seeded ones: shown, never applied) or CONFIRMED. `extends_probation` is stored only (S3, T-0211).
//!
//! Every reader applies only the CONFIRMED holidays of the employee it reads: the leave day count
//! ([`crate::counting`]) and attendance (through [`crate::calendar::LeaveCalendar`]). A change counts the PENDING
//! requests it touches again and lists the APPROVED ones, which stay as they are (`crate::recount`).

use std::collections::{BTreeSet, HashMap};

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, CivilDate};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::requests::LeaveStatus;
use crate::{LEAVE_MANAGE, LEAVE_READ, Leave, conflict, ensure_setup, field_error, query_failed};

/// The columns [`to_holiday`] reads, in its order.
macro_rules! holiday_columns {
    () => {
        "id, holiday_date, end_date, code, name_ar, name_en, description, status, applies_to, work_location_ids, \
         area_ids, org_unit_ids, extends_probation"
    };
}

pub const HOLIDAY_CREATE: Action = Action::new("leave.holiday.create");
pub const HOLIDAY_UPDATE: Action = Action::new("leave.holiday.update");
pub const HOLIDAY_DELETE: Action = Action::new("leave.holiday.delete");

/// The longest holiday range, in days (the database checks it too).
pub const MAX_RANGE_DAYS: i64 = 60;
/// The most places of one kind a holiday may name (the database checks it too).
const MAX_PLACES: usize = 200;
const MAX_DESCRIPTION: usize = 500;

/// PROPOSED = shown, never applied (the seeded holidays until HR confirms their dates); CONFIRMED = applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum HolidayStatus {
    Proposed,
    Confirmed,
}

impl HolidayStatus {
    fn db_value(self) -> &'static str {
        match self {
            HolidayStatus::Proposed => "PROPOSED",
            HolidayStatus::Confirmed => "CONFIRMED",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        match value {
            "PROPOSED" => Some(HolidayStatus::Proposed),
            "CONFIRMED" => Some(HolidayStatus::Confirmed),
            _ => None,
        }
    }
}

/// COMPANY = everybody; CHOSEN = only the people of the chosen work locations, areas or org units.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum HolidayScope {
    Company,
    Chosen,
}

impl HolidayScope {
    fn db_value(self) -> &'static str {
        match self {
            HolidayScope::Company => "COMPANY",
            HolidayScope::Chosen => "CHOSEN",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Holiday {
    pub id: Uuid,
    /// The first day of the holiday.
    pub holiday_date: CivilDate,
    /// The last day (inclusive; the first day for a one-day holiday). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub end_date: CivilDate,
    /// e.g. `EID_AL_FITR`, `NATIONAL_DAY`.
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
    /// Null when none. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub description: Option<String>,
    /// Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub status: HolidayStatus,
    /// Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub applies_to: HolidayScope,
    /// With `applies_to` CHOSEN: the people of these work locations. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub work_location_ids: Vec<Uuid>,
    /// With `applies_to` CHOSEN: the people of the work locations of these areas. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub area_ids: Vec<Uuid>,
    /// With `applies_to` CHOSEN: the people of these org units (departments) and their sub-units. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub org_unit_ids: Vec<Uuid>,
    /// The holiday moves the probation end of whom it applies to (read by T-0254 S3 and T-0211). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub extends_probation: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct HolidayList {
    pub items: Vec<Holiday>,
}

/// A new holiday, or all of an edited one (PUT: a field left out takes its default, `status` excepted). The
/// optional fields are left out rather than sent as null.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct HolidayInput {
    /// The first day.
    pub holiday_date: CivilDate,
    /// The last day (inclusive), at most 60 days after the first; omit for a one-day holiday. 400 `end_date`
    /// BEFORE_START_DATE, SPAN_TOO_LONG.
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(nullable = false))]
    pub end_date: Option<CivilDate>,
    /// `^[A-Z][A-Z0-9_]{0,40}$`.
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
    /// Up to 500 characters (400 `description` TOO_LONG); empty = none.
    #[serde(default)]
    pub description: Option<String>,
    /// New holiday: default CONFIRMED. Edit: omit to keep it; CONFIRMED confirms a proposed holiday.
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(nullable = false))]
    pub status: Option<HolidayStatus>,
    /// Omit: COMPANY when no place is named, else CHOSEN. 400 `applies_to` NOTHING_CHOSEN (CHOSEN without a
    /// place), PLACES_WITH_COMPANY (COMPANY with places).
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(nullable = false))]
    pub applies_to: Option<HolidayScope>,
    /// At most 200; 400 `work_location_ids` TOO_MANY, `work_location_ids[i]` NOT_FOUND.
    #[serde(default)]
    pub work_location_ids: Vec<Uuid>,
    /// At most 200; 400 `area_ids` TOO_MANY, `area_ids[i]` NOT_FOUND.
    #[serde(default)]
    pub area_ids: Vec<Uuid>,
    /// At most 200; 400 `org_unit_ids` TOO_MANY, `org_unit_ids[i]` NOT_FOUND.
    #[serde(default)]
    pub org_unit_ids: Vec<Uuid>,
    /// Default false.
    #[serde(default)]
    pub extends_probation: bool,
}

impl HolidayInput {
    /// A one-day, confirmed holiday of the whole company.
    pub fn one_day(holiday_date: CivilDate, code: &str, name_ar: &str, name_en: &str) -> Self {
        HolidayInput {
            holiday_date,
            end_date: None,
            code: code.to_owned(),
            name_ar: name_ar.to_owned(),
            name_en: name_en.to_owned(),
            description: None,
            status: None,
            applies_to: None,
            work_location_ids: Vec::new(),
            area_ids: Vec::new(),
            org_unit_ids: Vec::new(),
            extends_probation: false,
        }
    }
}

/// A leave request whose counted days an edited holiday touches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct HolidayTouchedLeave {
    pub request_id: Uuid,
    pub employee_id: Uuid,
    /// `private` for a private type the reader may not see (T-0247).
    pub leave_type_code: String,
    pub status: LeaveStatus,
    pub start_date: CivilDate,
    pub end_date: CivilDate,
    /// The days stored before the change.
    pub days_before: i32,
    /// The days it counts with the holidays after the change: stored for a recounted PENDING request, only told
    /// for an APPROVED one.
    pub days_after: i32,
}

/// An edited holiday and what it did to the leave requests of its old and new days.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct HolidayEdit {
    pub holiday: Holiday,
    /// PENDING requests counted again: their days and counted dates now follow the holidays after the change.
    pub recounted: Vec<HolidayTouchedLeave>,
    /// APPROVED requests whose count the change touches. Not changed: a change of an approved leave goes
    /// through HR (T-0153).
    pub approved: Vec<HolidayTouchedLeave>,
    /// PENDING requests that would count no day at all: left as they were, for HR to look at.
    pub pending_without_days: Vec<HolidayTouchedLeave>,
}

/// Needs `leave.read` (any scope). The holidays that touch one Gregorian year, PROPOSED ones included, by first day.
pub async fn list(leave: &Leave, caller: &Caller<'_>, year: i32) -> Result<HolidayList, AppError> {
    if !(2000..=2100).contains(&year) {
        return Err(AppError::validation(vec![field_error(
            "year",
            "OUT_OF_RANGE",
        )]));
    }
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, LEAVE_READ).await?;
    ensure_setup(&mut tx).await?;
    let (from, to) = (
        NaiveDate::from_ymd_opt(year, 1, 1).ok_or_else(AppError::internal)?,
        NaiveDate::from_ymd_opt(year, 12, 31).ok_or_else(AppError::internal)?,
    );
    let rows = sqlx::query(concat!(
        "SELECT ",
        holiday_columns!(),
        " FROM leave_holidays WHERE tenant_id = $1 AND holiday_date <= $3 AND end_date >= $2 \
         ORDER BY holiday_date, end_date, code"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(from)
    .bind(to)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list holidays"))?;
    tx.commit().await?;
    let items = rows.iter().map(to_holiday).collect::<Result<Vec<_>, _>>()?;
    Ok(HolidayList { items })
}

/// Needs `leave.manage` (company-wide). 409 `holiday_date` DUPLICATE when a holiday with this code already starts on
/// that day. A confirmed holiday counts the PENDING requests of its days again. Audited.
pub async fn create(
    leave: &Leave,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &HolidayInput,
) -> Result<Holiday, AppError> {
    let clean = Clean::of(input)?;
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, LEAVE_MANAGE).await?;
    ensure_setup(&mut tx).await?;
    clean.check_places(&mut tx, input).await?;
    let status = input.status.unwrap_or(HolidayStatus::Confirmed);
    let row = sqlx::query(concat!(
        "INSERT INTO leave_holidays (tenant_id, holiday_date, end_date, code, name_ar, name_en, description, status, \
         applies_to, work_location_ids, area_ids, org_unit_ids, extends_probation) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13) ON CONFLICT DO NOTHING RETURNING ",
        holiday_columns!()
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(clean.start)
    .bind(clean.end)
    .bind(&input.code)
    .bind(&clean.name_ar)
    .bind(&clean.name_en)
    .bind(&clean.description)
    .bind(status.db_value())
    .bind(clean.scope.db_value())
    .bind(&clean.work_location_ids)
    .bind(&clean.area_ids)
    .bind(&clean.org_unit_ids)
    .bind(input.extends_probation)
    .fetch_optional(&mut *tx)
    .await
    .map_err(write_failed("insert holiday"))?;
    let Some(row) = row else {
        return Err(duplicate());
    };
    let created = to_holiday(&row)?;
    changed(
        leave,
        &mut tx,
        caller,
        meta,
        created.id,
        None,
        Some(&created),
    )
    .await?;
    record(
        &mut tx,
        caller,
        meta,
        HOLIDAY_CREATE,
        created.id,
        None,
        Some(&created),
    )
    .await?;
    tx.commit().await?;
    Ok(created)
}

/// Needs `leave.manage` (company-wide). Replaces the holiday (PUT). 404 for an unknown id; 409 `holiday_date`
/// DUPLICATE as on create. The PENDING requests its old and new days touch are counted again; the APPROVED ones are
/// listed and stay as they are. Audited (the holiday and every recounted request).
pub async fn update(
    leave: &Leave,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &HolidayInput,
) -> Result<HolidayEdit, AppError> {
    let clean = Clean::of(input)?;
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, LEAVE_MANAGE).await?;
    let row = sqlx::query(concat!(
        "SELECT ",
        holiday_columns!(),
        " FROM leave_holidays WHERE tenant_id = $1 AND id = $2 FOR UPDATE"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("read holiday"))?
    .ok_or_else(AppError::not_found)?;
    let before = to_holiday(&row)?;
    clean.check_places(&mut tx, input).await?;
    let status = input.status.unwrap_or(before.status);
    let row = sqlx::query(concat!(
        "UPDATE leave_holidays SET holiday_date = $3, end_date = $4, code = $5, name_ar = $6, name_en = $7, \
         description = $8, status = $9, applies_to = $10, work_location_ids = $11, area_ids = $12, \
         org_unit_ids = $13, extends_probation = $14 WHERE tenant_id = $1 AND id = $2 RETURNING ",
        holiday_columns!()
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(clean.start)
    .bind(clean.end)
    .bind(&input.code)
    .bind(&clean.name_ar)
    .bind(&clean.name_en)
    .bind(&clean.description)
    .bind(status.db_value())
    .bind(clean.scope.db_value())
    .bind(&clean.work_location_ids)
    .bind(&clean.area_ids)
    .bind(&clean.org_unit_ids)
    .bind(input.extends_probation)
    .fetch_one(&mut *tx)
    .await
    .map_err(write_failed("update holiday"))?;
    let after = to_holiday(&row)?;
    let effects = changed(
        leave,
        &mut tx,
        caller,
        meta,
        id,
        Some(&before),
        Some(&after),
    )
    .await?;
    record(
        &mut tx,
        caller,
        meta,
        HOLIDAY_UPDATE,
        id,
        Some(&before),
        Some(&after),
    )
    .await?;
    tx.commit().await?;
    Ok(HolidayEdit {
        holiday: after,
        recounted: effects.recounted,
        approved: effects.approved,
        pending_without_days: effects.without_days,
    })
}

/// Needs `leave.manage` (company-wide). 404 for an unknown id. A confirmed holiday counts the PENDING requests of
/// its days again. Audited.
pub async fn delete(
    leave: &Leave,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<(), AppError> {
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, LEAVE_MANAGE).await?;
    let row = sqlx::query(concat!(
        "DELETE FROM leave_holidays WHERE tenant_id = $1 AND id = $2 RETURNING ",
        holiday_columns!()
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("delete holiday"))?
    .ok_or_else(AppError::not_found)?;
    let deleted = to_holiday(&row)?;
    changed(leave, &mut tx, caller, meta, id, Some(&deleted), None).await?;
    record(
        &mut tx,
        caller,
        meta,
        HOLIDAY_DELETE,
        id,
        Some(&deleted),
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// The company's official holidays between `from` and `to` (inclusive), for other modules' legal deadlines
/// ("official holidays not counted", e.g. discipline objections, T-0142): the CONFIRMED holidays of the whole
/// company. Read only: the list is seeded by [`crate::ensure_setup`] on the first use of leave (or of discipline).
pub async fn official_between(
    tx: &mut TenantTx,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<BTreeSet<NaiveDate>, AppError> {
    company_dates(tx, from, to).await
}

/// The CONFIRMED holiday dates of the whole company between `from` and `to` (inclusive).
pub(crate) async fn company_dates(
    tx: &mut TenantTx,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<BTreeSet<NaiveDate>, AppError> {
    Ok(HolidayRanges::read(tx, from, to)
        .await?
        .dates(None, from, to))
}

// --- readers --------------------------------------------------------------------------------------

/// Where an employee works, as the scope of a holiday reads it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Place {
    pub work_location: Option<Uuid>,
    pub area: Option<Uuid>,
    /// His org unit and the units above it.
    pub org_units: Vec<Uuid>,
}

impl Place {
    /// The place of one employee whose org-unit chain the caller has already read.
    pub async fn of(
        tx: &mut TenantTx,
        employee: Uuid,
        org_units: Vec<Uuid>,
    ) -> Result<Self, AppError> {
        let work = people::places::work_places(tx, &[employee])
            .await?
            .remove(&employee);
        Ok(Place {
            work_location: work.map(|place| place.work_location_id),
            area: work.and_then(|place| place.area_id),
            org_units,
        })
    }
}

/// The places of `employees` (everyone of them; one without a location or a unit has an empty place).
pub(crate) async fn places_of(
    tx: &mut TenantTx,
    employees: &[Uuid],
) -> Result<HashMap<Uuid, Place>, AppError> {
    let work = people::places::work_places(tx, employees).await?;
    let mut subjects = people::directory::subjects_of(tx, employees).await?;
    Ok(employees
        .iter()
        .map(|employee| {
            let place = work.get(employee);
            let org_units = subjects
                .remove(employee)
                .map(|subject| subject.org_units)
                .unwrap_or_default();
            (
                *employee,
                Place {
                    work_location: place.map(|place| place.work_location_id),
                    area: place.and_then(|place| place.area_id),
                    org_units,
                },
            )
        })
        .collect())
}

/// One CONFIRMED holiday range.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Range {
    start: NaiveDate,
    end: NaiveDate,
    /// None = the whole company.
    chosen: Option<Chosen>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Chosen {
    work_locations: Vec<Uuid>,
    areas: Vec<Uuid>,
    org_units: Vec<Uuid>,
}

impl Range {
    /// `place` None = a reader that knows nobody: only the holidays of the whole company.
    fn applies(&self, place: Option<&Place>) -> bool {
        let Some(chosen) = &self.chosen else {
            return true;
        };
        let Some(place) = place else {
            return false;
        };
        place
            .work_location
            .is_some_and(|id| chosen.work_locations.contains(&id))
            || place.area.is_some_and(|id| chosen.areas.contains(&id))
            || place
                .org_units
                .iter()
                .any(|id| chosen.org_units.contains(id))
    }
}

/// The CONFIRMED holiday ranges that overlap some dates, read once.
#[derive(Debug, Clone, Default)]
pub(crate) struct HolidayRanges(Vec<Range>);

impl HolidayRanges {
    pub async fn read(tx: &mut TenantTx, from: NaiveDate, to: NaiveDate) -> Result<Self, AppError> {
        type Row = (
            NaiveDate,
            NaiveDate,
            String,
            Vec<Uuid>,
            Vec<Uuid>,
            Vec<Uuid>,
        );
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT holiday_date, end_date, applies_to, work_location_ids, area_ids, org_unit_ids \
             FROM leave_holidays WHERE tenant_id = $1 AND status = 'CONFIRMED' \
               AND holiday_date <= $3 AND end_date >= $2",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(from)
        .bind(to)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("read holidays"))?;
        Ok(HolidayRanges(
            rows.into_iter()
                .map(
                    |(start, end, applies_to, work_locations, areas, org_units)| Range {
                        start,
                        end,
                        chosen: (applies_to != HolidayScope::Company.db_value()).then_some(
                            Chosen {
                                work_locations,
                                areas,
                                org_units,
                            },
                        ),
                    },
                )
                .collect(),
        ))
    }

    /// Every range is one of the whole company.
    pub fn only_company(&self) -> bool {
        self.0.iter().all(|range| range.chosen.is_none())
    }

    /// The holiday dates of one employee's `place` (None: of the whole company only) inside `from..=to`.
    pub fn dates(
        &self,
        place: Option<&Place>,
        from: NaiveDate,
        to: NaiveDate,
    ) -> BTreeSet<NaiveDate> {
        self.0
            .iter()
            .filter(|range| range.applies(place))
            .flat_map(|range| {
                range
                    .start
                    .max(from)
                    .iter_days()
                    .take_while(move |day| *day <= range.end.min(to))
            })
            .collect()
    }
}

// --- writing --------------------------------------------------------------------------------------

/// A checked input.
struct Clean {
    start: NaiveDate,
    end: NaiveDate,
    name_ar: String,
    name_en: String,
    description: Option<String>,
    scope: HolidayScope,
    work_location_ids: Vec<Uuid>,
    area_ids: Vec<Uuid>,
    org_unit_ids: Vec<Uuid>,
}

impl Clean {
    /// Every check that needs no database.
    fn of(input: &HolidayInput) -> Result<Self, AppError> {
        let mut problems = Vec::new();
        let code_ok = input.code.len() <= 41
            && input
                .code
                .bytes()
                .next()
                .is_some_and(|b| b.is_ascii_uppercase())
            && input
                .code
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
        if !code_ok {
            problems.push(field_error("code", "INVALID_FORMAT"));
        }
        for (field, value) in [("name_ar", &input.name_ar), ("name_en", &input.name_en)] {
            if !(1..=100).contains(&value.trim().chars().count()) {
                problems.push(field_error(field, "INVALID_VALUE"));
            }
        }
        let start = input.holiday_date.as_naive();
        let end = input.end_date.map_or(start, |end| end.as_naive());
        if end < start {
            problems.push(field_error("end_date", "BEFORE_START_DATE"));
        } else if (end - start).num_days() >= MAX_RANGE_DAYS {
            problems.push(field_error("end_date", "SPAN_TOO_LONG"));
        }
        let description = input
            .description
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty());
        if description.is_some_and(|text| text.chars().count() > MAX_DESCRIPTION) {
            problems.push(field_error("description", "TOO_LONG"));
        }
        for (field, ids) in [
            ("work_location_ids", &input.work_location_ids),
            ("area_ids", &input.area_ids),
            ("org_unit_ids", &input.org_unit_ids),
        ] {
            if ids.len() > MAX_PLACES {
                problems.push(field_error(field, "TOO_MANY"));
            }
        }
        let named = !(input.work_location_ids.is_empty()
            && input.area_ids.is_empty()
            && input.org_unit_ids.is_empty());
        let scope = match input.applies_to {
            Some(HolidayScope::Company) if named => {
                problems.push(field_error("applies_to", "PLACES_WITH_COMPANY"));
                HolidayScope::Company
            }
            Some(HolidayScope::Chosen) if !named => {
                problems.push(field_error("applies_to", "NOTHING_CHOSEN"));
                HolidayScope::Chosen
            }
            Some(scope) => scope,
            None if named => HolidayScope::Chosen,
            None => HolidayScope::Company,
        };
        if !problems.is_empty() {
            return Err(AppError::validation(problems));
        }
        Ok(Clean {
            start,
            end,
            name_ar: input.name_ar.trim().to_owned(),
            name_en: input.name_en.trim().to_owned(),
            description: description.map(str::to_owned),
            scope,
            work_location_ids: distinct(&input.work_location_ids),
            area_ids: distinct(&input.area_ids),
            org_unit_ids: distinct(&input.org_unit_ids),
        })
    }

    /// 400 `<list>[i]` NOT_FOUND for a place this company does not have.
    async fn check_places(&self, tx: &mut TenantTx, input: &HolidayInput) -> Result<(), AppError> {
        let mut problems = Vec::new();
        let known = people::fences::known_locations(tx, &self.work_location_ids).await?;
        missing(
            &mut problems,
            "work_location_ids",
            &input.work_location_ids,
            &known,
        );
        let known = people::places::known_areas(tx, &self.area_ids).await?;
        missing(&mut problems, "area_ids", &input.area_ids, &known);
        let known = people::places::known_org_units(tx, &self.org_unit_ids).await?;
        missing(&mut problems, "org_unit_ids", &input.org_unit_ids, &known);
        if problems.is_empty() {
            Ok(())
        } else {
            Err(AppError::validation(problems))
        }
    }
}

fn distinct(ids: &[Uuid]) -> Vec<Uuid> {
    let mut seen = BTreeSet::new();
    ids.iter().copied().filter(|id| seen.insert(*id)).collect()
}

fn missing(problems: &mut Vec<kernel::FieldError>, field: &str, given: &[Uuid], known: &[Uuid]) {
    for (index, id) in given.iter().enumerate() {
        if !known.contains(id) {
            problems.push(field_error(format!("{field}[{index}]"), "NOT_FOUND"));
        }
    }
}

fn duplicate() -> AppError {
    conflict(
        "A holiday with this code already starts on this date.",
        "holiday_date",
        "DUPLICATE",
    )
}

/// A holiday with the same code and first day (the unique key) is a 409; anything else as usual.
fn write_failed(what: &'static str) -> impl FnOnce(sqlx::Error) -> AppError {
    move |error| {
        if let sqlx::Error::Database(db_error) = &error
            && db_error.code().as_deref() == Some("23505")
        {
            return duplicate();
        }
        query_failed(what)(error)
    }
}

/// After a write: the days of the confirmed holiday before and after the change are judged again (attendance,
/// T-0149) and the leave requests on them counted again.
async fn changed(
    leave: &Leave,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    holiday_id: Uuid,
    before: Option<&Holiday>,
    after: Option<&Holiday>,
) -> Result<crate::recount::Effects, AppError> {
    let spans = spans(
        [before, after]
            .into_iter()
            .flatten()
            .filter(|holiday| holiday.status == HolidayStatus::Confirmed)
            .map(|holiday| (holiday.holiday_date.as_naive(), holiday.end_date.as_naive())),
    );
    for (from, to) in &spans {
        // A confirmed day that this changes becomes a difference (T-0149).
        attendance::sheet::holiday_changed(leave.sheet_ports(), tx, *from, *to).await?;
    }
    crate::recount::after_holiday_change(tx, caller, meta, holiday_id, &spans).await
}

/// The ranges, with the overlapping or adjacent ones joined, by first day.
fn spans(ranges: impl Iterator<Item = (NaiveDate, NaiveDate)>) -> Vec<(NaiveDate, NaiveDate)> {
    let mut ranges: Vec<_> = ranges.collect();
    ranges.sort();
    let mut joined: Vec<(NaiveDate, NaiveDate)> = Vec::new();
    for (from, to) in ranges {
        match joined.last_mut() {
            Some(last) if from <= last.1 + chrono::Duration::days(1) => last.1 = last.1.max(to),
            _ => joined.push((from, to)),
        }
    }
    joined
}

async fn record(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    action: Action,
    id: Uuid,
    before: Option<&Holiday>,
    after: Option<&Holiday>,
) -> Result<(), AppError> {
    let value = |holiday: &Holiday| {
        json!({
            "holiday_date": holiday.holiday_date, "end_date": holiday.end_date, "code": holiday.code,
            "status": holiday.status, "applies_to": holiday.applies_to,
            "work_location_ids": holiday.work_location_ids, "area_ids": holiday.area_ids,
            "org_unit_ids": holiday.org_unit_ids, "extends_probation": holiday.extends_probation,
        })
    };
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: "leave_holiday",
            entity_id: Some(id),
            before: before.map(value),
            after: after.map(value),
        },
    )
    .await?;
    Ok(())
}

fn to_holiday(row: &sqlx::postgres::PgRow) -> Result<Holiday, AppError> {
    let failed = query_failed("read holiday");
    let read = || -> Result<(Holiday, String), sqlx::Error> {
        let date: NaiveDate = row.try_get("holiday_date")?;
        let end: NaiveDate = row.try_get("end_date")?;
        let applies_to: String = row.try_get("applies_to")?;
        let holiday = Holiday {
            id: row.try_get("id")?,
            holiday_date: CivilDate::from_naive(date),
            end_date: CivilDate::from_naive(end),
            code: row.try_get("code")?,
            name_ar: row.try_get("name_ar")?,
            name_en: row.try_get("name_en")?,
            description: row.try_get("description")?,
            status: HolidayStatus::Confirmed,
            applies_to: if applies_to == HolidayScope::Company.db_value() {
                HolidayScope::Company
            } else {
                HolidayScope::Chosen
            },
            work_location_ids: row.try_get("work_location_ids")?,
            area_ids: row.try_get("area_ids")?,
            org_unit_ids: row.try_get("org_unit_ids")?,
            extends_probation: row.try_get("extends_probation")?,
        };
        Ok((holiday, row.try_get("status")?))
    };
    let (mut holiday, status) = read().map_err(failed)?;
    // The database CHECK allows these two only.
    holiday.status = HolidayStatus::from_db(&status).ok_or_else(AppError::internal)?;
    Ok(holiday)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
    }

    #[test]
    fn a_holiday_of_chosen_places_applies_only_to_their_people() {
        let (riyadh, jeddah, north, sales, sales_team) = (
            Uuid::from_u128(1),
            Uuid::from_u128(2),
            Uuid::from_u128(3),
            Uuid::from_u128(4),
            Uuid::from_u128(5),
        );
        let ranges = HolidayRanges(vec![
            Range {
                start: day(1),
                end: day(1),
                chosen: None,
            },
            Range {
                start: day(6),
                end: day(8),
                chosen: Some(Chosen {
                    work_locations: vec![riyadh],
                    ..Chosen::default()
                }),
            },
            Range {
                start: day(10),
                end: day(10),
                chosen: Some(Chosen {
                    areas: vec![north],
                    ..Chosen::default()
                }),
            },
            Range {
                start: day(12),
                end: day(12),
                chosen: Some(Chosen {
                    org_units: vec![sales],
                    ..Chosen::default()
                }),
            },
        ]);
        assert!(!ranges.only_company());
        let dates = |place: Option<&Place>| ranges.dates(place, day(1), day(31));
        let set = |days: &[u32]| days.iter().map(|d| day(*d)).collect::<BTreeSet<_>>();
        assert_eq!(dates(None), set(&[1]), "a reader that knows nobody");
        let in_riyadh = Place {
            work_location: Some(riyadh),
            area: Some(north),
            org_units: Vec::new(),
        };
        assert_eq!(dates(Some(&in_riyadh)), set(&[1, 6, 7, 8, 10]));
        let in_jeddah = Place {
            work_location: Some(jeddah),
            area: None,
            org_units: vec![sales_team, sales],
        };
        assert_eq!(
            dates(Some(&in_jeddah)),
            set(&[1, 12]),
            "a sub-unit of the unit"
        );
        assert_eq!(dates(Some(&Place::default())), set(&[1]));
        // Clipped to the dates asked.
        assert_eq!(ranges.dates(Some(&in_riyadh), day(7), day(9)), set(&[7, 8]));
    }

    #[test]
    fn spans_join_overlapping_and_adjacent_ranges() {
        assert_eq!(spans(std::iter::empty()), Vec::new());
        assert_eq!(
            spans([(day(5), day(7)), (day(1), day(2)), (day(3), day(4))].into_iter()),
            vec![(day(1), day(7))]
        );
        assert_eq!(
            spans([(day(1), day(2)), (day(4), day(4))].into_iter()),
            vec![(day(1), day(2)), (day(4), day(4))]
        );
    }

    fn input() -> HolidayInput {
        HolidayInput::one_day(CivilDate::from_naive(day(1)), "COMPANY_DAY", "يوم", "Day")
    }

    fn codes(error: AppError) -> Vec<(String, String)> {
        error
            .details
            .into_iter()
            .map(|detail| (detail.field, detail.code))
            .collect()
    }

    #[test]
    fn the_input_is_checked_before_the_database() {
        let clean = Clean::of(&input()).unwrap();
        assert_eq!((clean.start, clean.end), (day(1), day(1)));
        assert_eq!(clean.scope, HolidayScope::Company);
        let place = Uuid::from_u128(9);
        let chosen = Clean::of(&HolidayInput {
            work_location_ids: vec![place, place],
            ..input()
        })
        .unwrap();
        assert_eq!(
            (chosen.scope, chosen.work_location_ids),
            (HolidayScope::Chosen, vec![place])
        );
        let refused = |input: HolidayInput| codes(Clean::of(&input).err().unwrap());
        let end = |d: NaiveDate| Some(CivilDate::from_naive(d));
        assert_eq!(
            refused(HolidayInput {
                end_date: end(NaiveDate::from_ymd_opt(2026, 11, 30).unwrap()),
                ..input()
            }),
            vec![("end_date".to_owned(), "BEFORE_START_DATE".to_owned())]
        );
        assert!(
            Clean::of(&HolidayInput {
                end_date: end(day(1) + chrono::Duration::days(MAX_RANGE_DAYS - 1)),
                ..input()
            })
            .is_ok()
        );
        assert_eq!(
            refused(HolidayInput {
                end_date: end(day(1) + chrono::Duration::days(MAX_RANGE_DAYS)),
                ..input()
            }),
            vec![("end_date".to_owned(), "SPAN_TOO_LONG".to_owned())]
        );
        assert_eq!(
            refused(HolidayInput {
                applies_to: Some(HolidayScope::Chosen),
                ..input()
            }),
            vec![("applies_to".to_owned(), "NOTHING_CHOSEN".to_owned())]
        );
        assert_eq!(
            refused(HolidayInput {
                applies_to: Some(HolidayScope::Company),
                area_ids: vec![place],
                ..input()
            }),
            vec![("applies_to".to_owned(), "PLACES_WITH_COMPANY".to_owned())]
        );
        assert_eq!(
            refused(HolidayInput {
                description: Some("x".repeat(MAX_DESCRIPTION + 1)),
                org_unit_ids: vec![place; MAX_PLACES + 1],
                ..input()
            }),
            vec![
                ("description".to_owned(), "TOO_LONG".to_owned()),
                ("org_unit_ids".to_owned(), "TOO_MANY".to_owned()),
            ]
        );
    }
}
