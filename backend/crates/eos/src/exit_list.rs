//! The list of exit cases (T-0290 S-H2): search, filters, order, and how many there are in each of five groups. Needs `eos.exit.read`.
//! The progress of a case's tasks is added by the API from the tasks module: this one knows nothing of tasks.

use access::Caller;
use chrono::{Datelike, Days, NaiveDate};
use kernel::{AppError, CivilDate, PageInfo, PageRequest};
use people::insights::PeopleFilter;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use sqlx::postgres::PgArguments;
use uuid::Uuid;

use crate::exit_cases::{ExitCase, ExitCaseStatus, case_columns, to_stored, view};
use crate::exit_rules::{ExitInitiatedBy, ExitLegalReason};
use crate::settlement_list::SettlementOrder;
use crate::settlements::SettlementStatus;
use crate::{EXIT_READ, Eos, invalid, query_failed};

const MAX_SEARCH: usize = 100;
/// `settlement` of a case that has no settlement yet.
const NO_SETTLEMENT: &str = "NONE";

/// What the list is ordered by.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExitCaseSort {
    #[default]
    Created,
    LastWorkingDay,
}

/// How a case was opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExitCaseSource {
    /// By HR.
    Hr,
    /// By the employee's own resignation request.
    Resignation,
}

/// A group of cases. [`Self::LastDayThisWeek`] overlaps the three before the cancelled ones; the others are one state each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitCaseGroup {
    /// The last working day is in this week of the company (`work.week_start`), and the case is not cancelled.
    LastDayThisWeek,
    /// DRAFT.
    WaitingToStart,
    /// IN_PROGRESS.
    UnderWay,
    Completed,
    Cancelled,
}

impl ExitCaseGroup {
    const ALL: [Self; 5] = [
        Self::LastDayThisWeek,
        Self::WaitingToStart,
        Self::UnderWay,
        Self::Completed,
        Self::Cancelled,
    ];

    const fn code(self) -> &'static str {
        match self {
            ExitCaseGroup::LastDayThisWeek => "LAST_DAY_THIS_WEEK",
            ExitCaseGroup::WaitingToStart => "WAITING_TO_START",
            ExitCaseGroup::UnderWay => "UNDER_WAY",
            ExitCaseGroup::Completed => "COMPLETED",
            ExitCaseGroup::Cancelled => "CANCELLED",
        }
    }

    /// The state of the group; `None` for the one that is not a state.
    const fn status(self) -> Option<ExitCaseStatus> {
        match self {
            ExitCaseGroup::LastDayThisWeek => None,
            ExitCaseGroup::WaitingToStart => Some(ExitCaseStatus::Draft),
            ExitCaseGroup::UnderWay => Some(ExitCaseStatus::InProgress),
            ExitCaseGroup::Completed => Some(ExitCaseStatus::Completed),
            ExitCaseGroup::Cancelled => Some(ExitCaseStatus::Cancelled),
        }
    }
}

/// The filter and the order of the list. Everything set must hold; of a list of values any one. Empty = not filtered.
#[derive(Debug, Clone, Default)]
pub struct ExitCaseFilter {
    pub status: Option<ExitCaseStatus>,
    /// Cases in any of these groups.
    pub groups: Vec<ExitCaseGroup>,
    pub employee_id: Option<Uuid>,
    /// Part of the name or the employee number.
    pub q: Option<String>,
    pub last_day_from: Option<CivilDate>,
    pub last_day_to: Option<CivilDate>,
    pub legal_reasons: Vec<ExitLegalReason>,
    pub initiated_by: Vec<ExitInitiatedBy>,
    /// `None` among them = no settlement yet.
    pub settlement: Vec<Option<SettlementStatus>>,
    pub source: Option<ExitCaseSource>,
    pub legal_entity_id: Option<Uuid>,
    /// The unit and every unit below it.
    pub org_unit_id: Option<Uuid>,
    pub work_location_id: Option<Uuid>,
    pub position_id: Option<Uuid>,
    pub sort: ExitCaseSort,
    pub order: SettlementOrder,
}

/// The values of a comma-separated list. 400 `field` INVALID_VALUE.
fn parse<T>(
    field: &str,
    text: Option<&str>,
    one: impl Fn(&str) -> Option<T>,
) -> Result<Vec<T>, AppError> {
    text.into_iter()
        .flat_map(|text| text.split(','))
        .map(|value| one(value.trim()).ok_or_else(|| invalid(field, "INVALID_VALUE")))
        .collect()
}

pub fn parse_groups(text: Option<&str>) -> Result<Vec<ExitCaseGroup>, AppError> {
    parse("group", text, |value| {
        ExitCaseGroup::ALL
            .into_iter()
            .find(|group| group.code() == value)
    })
}

pub fn parse_legal_reasons(text: Option<&str>) -> Result<Vec<ExitLegalReason>, AppError> {
    parse("legal_reason", text, ExitLegalReason::from_db)
}

pub fn parse_initiators(text: Option<&str>) -> Result<Vec<ExitInitiatedBy>, AppError> {
    parse("initiated_by", text, ExitInitiatedBy::from_db)
}

pub fn parse_settlement(text: Option<&str>) -> Result<Vec<Option<SettlementStatus>>, AppError> {
    parse("settlement", text, |value| match value {
        NO_SETTLEMENT => Some(None),
        _ => SettlementStatus::from_db(value).map(Some),
    })
}

/// How many cases are in each group, under every filter of the list except `status` and `group`. A case whose last day is this week is
/// also counted in the group of its state.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ExitCaseCounts {
    pub last_day_this_week: i64,
    pub waiting_to_start: i64,
    pub under_way: i64,
    pub completed: i64,
    pub cancelled: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ExitCasePage {
    pub items: Vec<ExitCase>,
    pub page: PageInfo,
    /// Cases under all filters, on every page together.
    pub total: i64,
    pub counts: ExitCaseCounts,
}

/// The filter after the checks, as the statements bind it.
struct Search {
    tenant: Uuid,
    people: Vec<Uuid>,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    legal_reasons: Option<Vec<&'static str>>,
    initiated_by: Option<Vec<&'static str>>,
    settlement: Option<Vec<&'static str>>,
    by_resignation: Option<bool>,
    week: (NaiveDate, NaiveDate),
    statuses: Option<Vec<&'static str>>,
    or_this_week: bool,
    status: Option<&'static str>,
}

/// $1 to $8 of every statement ([`Search::bound`]). The settlement is the one the case shows (`settlements::of_exit_case`).
macro_rules! found {
    () => {
        " FROM exit_cases AS c \
          WHERE c.tenant_id = $1 AND c.employee_id = ANY($2) \
            AND ($3::date IS NULL OR c.last_working_day >= $3) AND ($4::date IS NULL OR c.last_working_day <= $4) \
            AND ($5::text[] IS NULL OR c.legal_reason = ANY($5)) AND ($6::text[] IS NULL OR c.initiated_by = ANY($6)) \
            AND ($7::text[] IS NULL OR COALESCE((SELECT s.status FROM eos_settlements AS s \
                  WHERE s.tenant_id = c.tenant_id AND s.exit_case_id = c.id \
                  ORDER BY (s.status <> 'CANCELLED') DESC, s.created_at DESC, s.id DESC LIMIT 1), 'NONE') = ANY($7)) \
            AND ($8::boolean IS NULL OR $8 = EXISTS (SELECT 1 FROM resignation_requests AS r \
                  WHERE r.tenant_id = c.tenant_id AND r.exit_case_id = c.id))"
    };
}

/// $9 and $10: the week.
macro_rules! this_week {
    () => {
        "(c.status <> 'CANCELLED' AND c.last_working_day BETWEEN $9::date AND $10::date)"
    };
}

/// $11 to $13: the chosen groups and the state.
macro_rules! shown {
    () => {
        concat!(
            "(($11::text[] IS NULL OR c.status = ANY($11) OR ($12::boolean AND ",
            this_week!(),
            ")) AND ($13::text IS NULL OR c.status = $13))"
        )
    };
}

impl Search {
    fn bound<'q>(
        &'q self,
        query: sqlx::query::Query<'q, sqlx::Postgres, PgArguments>,
    ) -> sqlx::query::Query<'q, sqlx::Postgres, PgArguments> {
        query
            .bind(self.tenant)
            .bind(&self.people)
            .bind(self.from)
            .bind(self.to)
            .bind(self.legal_reasons.as_deref())
            .bind(self.initiated_by.as_deref())
            .bind(self.settlement.as_deref())
            .bind(self.by_resignation)
            .bind(self.week.0)
            .bind(self.week.1)
            .bind(self.statuses.as_deref())
            .bind(self.or_this_week)
            .bind(self.status)
    }
}

/// The codes of `values`, or `None` when there are none.
fn codes<T>(values: &[T], code: impl Fn(&T) -> &'static str) -> Option<Vec<&'static str>> {
    (!values.is_empty()).then(|| values.iter().map(code).collect())
}

/// The first and last day of the week of `day`; `week_start` 1 = Monday … 7 = Sunday.
fn week_of(day: NaiveDate, week_start: u8) -> (NaiveDate, NaiveDate) {
    let back = (day.weekday().number_from_monday() + 7 - u32::from(week_start)) % 7;
    let first = day - Days::new(u64::from(back));
    (first, first + Days::new(6))
}

/// Needs `eos.exit.read`. No internal reason, no history. 400: `q` TOO_LONG, `last_day_to` BEFORE_FROM, `cursor` INVALID_VALUE.
pub async fn list(
    module: &Eos,
    caller: &Caller<'_>,
    filter: &ExitCaseFilter,
    page: &PageRequest,
) -> Result<ExitCasePage, AppError> {
    let today = module.today();
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, EXIT_READ).await?;
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let q = filter.q.as_deref().map(str::trim).filter(|q| !q.is_empty());
    if q.is_some_and(|q| q.chars().count() > MAX_SEARCH) {
        return Err(invalid("q", "TOO_LONG"));
    }
    if let (Some(from), Some(to)) = (filter.last_day_from, filter.last_day_to)
        && to < from
    {
        return Err(invalid("last_day_to", "BEFORE_FROM"));
    }
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let leavers: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT employee_id FROM exit_cases WHERE tenant_id = $1 AND ($2::uuid IS NULL OR employee_id = $2)",
    )
    .bind(tenant)
    .bind(filter.employee_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("read who has an exit case"))?;
    let people = people::insights::ids_among(
        &mut tx,
        &leavers,
        &PeopleFilter {
            q,
            legal_entity_id: filter.legal_entity_id,
            org_unit_id: filter.org_unit_id,
            work_location_id: filter.work_location_id,
            position_id: filter.position_id,
            nationality: None,
        },
    )
    .await?;
    let week_start = tenancy::current_settings(&mut tx).await?.week_start;
    let search = Search {
        tenant,
        people,
        from: filter.last_day_from.map(|day| day.as_naive()),
        to: filter.last_day_to.map(|day| day.as_naive()),
        legal_reasons: codes(&filter.legal_reasons, |one| one.db_value()),
        initiated_by: codes(&filter.initiated_by, |one| one.db_value()),
        settlement: codes(&filter.settlement, |one| {
            one.map_or(NO_SETTLEMENT, SettlementStatus::db_value)
        }),
        by_resignation: filter
            .source
            .map(|source| source == ExitCaseSource::Resignation),
        week: week_of(today, week_start),
        statuses: (!filter.groups.is_empty()).then(|| {
            filter
                .groups
                .iter()
                .filter_map(|group| group.status())
                .map(ExitCaseStatus::db_value)
                .collect()
        }),
        or_this_week: filter.groups.contains(&ExitCaseGroup::LastDayThisWeek),
        status: filter.status.map(ExitCaseStatus::db_value),
    };

    let counted = search
        .bound(sqlx::query(concat!(
            "SELECT count(*) FILTER (WHERE ",
            this_week!(),
            ") AS week, count(*) FILTER (WHERE c.status = 'DRAFT') AS waiting, \
             count(*) FILTER (WHERE c.status = 'IN_PROGRESS') AS under_way, \
             count(*) FILTER (WHERE c.status = 'COMPLETED') AS completed, \
             count(*) FILTER (WHERE c.status = 'CANCELLED') AS cancelled, count(*) FILTER (WHERE ",
            shown!(),
            ") AS total",
            found!()
        )))
        .fetch_one(&mut *tx)
        .await
        .map_err(query_failed("count exit cases"))?;
    let count = |name: &str| counted.try_get::<i64, _>(name);
    let read = || -> Result<(ExitCaseCounts, i64), sqlx::Error> {
        Ok((
            ExitCaseCounts {
                last_day_this_week: count("week")?,
                waiting_to_start: count("waiting")?,
                under_way: count("under_way")?,
                completed: count("completed")?,
                cancelled: count("cancelled")?,
            },
            count("total")?,
        ))
    };
    let (counts, total) = read().map_err(query_failed("decode exit case counts"))?;

    let (after_key, after_id) = after.unzip();
    let sign: i64 = match filter.order {
        SettlementOrder::Asc => 1,
        SettlementOrder::Desc => -1,
    };
    let rows = search
        .bound(sqlx::query(concat!(
            "SELECT ",
            case_columns!(),
            ", sort_key FROM (SELECT c.*, CASE WHEN $14::boolean THEN (c.last_working_day - DATE '1970-01-01')::bigint \
                 ELSE (extract(epoch FROM c.created_at) * 1000000)::bigint END AS sort_key",
            found!(),
            " AND ",
            shown!(),
            ") AS listed WHERE $16::bigint IS NULL \
                OR (sort_key * $15::bigint, id) > ($16 * $15, $17::uuid) \
             ORDER BY sort_key * $15, id LIMIT $18"
        )))
        .bind(filter.sort == ExitCaseSort::LastWorkingDay)
        .bind(sign)
        .bind(after_key)
        .bind(after_id)
        .bind(i64::from(page.limit) + 1)
        .fetch_all(&mut *tx)
        .await
        .map_err(query_failed("list exit cases"))?;
    let mut stored = rows
        .iter()
        .map(|row| Ok((to_stored(row)?, row.try_get::<i64, _>("sort_key")?)))
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(query_failed("decode exit case"))?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let more = stored.len() > limit;
    stored.truncate(limit);
    let page = match stored.last() {
        Some((last, key)) if more => PageInfo::more(format!("{key}_{}", last.id.simple()))
            .map_err(|_| AppError::internal())?,
        _ => PageInfo::last(),
    };
    let mut items = Vec::with_capacity(stored.len());
    for (case, _) in stored {
        items.push(view(&mut tx, case, today, None, Vec::new()).await?);
    }
    tx.commit().await?;
    Ok(ExitCasePage {
        items,
        page,
        total,
        counts,
    })
}

/// Key and id of the last case seen.
fn decode_cursor(cursor: &str) -> Result<(i64, Uuid), AppError> {
    let bad = || invalid("cursor", "INVALID_VALUE");
    let (key, id) = cursor.split_once('_').ok_or_else(bad)?;
    let key: i64 = key.parse().map_err(|_| bad())?;
    // The order turns the sign of a key.
    if key == i64::MIN {
        return Err(bad());
    }
    Ok((key, Uuid::try_parse(id).map_err(|_| bad())?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_week_starts_on_the_day_of_the_company() {
        let day = |d| NaiveDate::from_ymd_opt(2026, 7, d).unwrap();
        // 12 July 2026 is a Sunday.
        for d in 12..=18 {
            assert_eq!(week_of(day(d), 7), (day(12), day(18)));
        }
        assert_eq!(week_of(day(12), 1), (day(6), day(12)));
        assert_eq!(week_of(day(13), 1), (day(13), day(19)));
        assert_eq!(week_of(day(18), 6), (day(18), day(24)));
    }

    #[test]
    fn lists_of_codes() {
        assert_eq!(parse_groups(None).unwrap(), []);
        assert_eq!(
            parse_groups(Some("LAST_DAY_THIS_WEEK, CANCELLED")).unwrap(),
            [ExitCaseGroup::LastDayThisWeek, ExitCaseGroup::Cancelled]
        );
        assert_eq!(
            parse_settlement(Some("NONE,CONFIRMED")).unwrap(),
            [None, Some(SettlementStatus::Confirmed)]
        );
        assert!(parse_legal_reasons(Some("RESIGNATION,")).is_err());
        assert!(parse_initiators(Some("nobody")).is_err());
    }
}
