//! The list of settlements (T-0290 S-D): search, filters, order, and the same rows for the file
//! (`reports::settlement_list`). Reading needs `eos.settlement.read`; the file `eos.settlement.export` too.

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, CivilDate, PageInfo, PageRequest};
use people::insights::PeopleFilter;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use sqlx::postgres::{PgArguments, PgRow};
use uuid::Uuid;

use crate::settlement_sheets::{self, SettlementSheetState};
use crate::settlements::{
    Settlement, SettlementPage, SettlementStatus, settlement_columns, to_settlement,
};
use crate::{
    Eos, SETTLEMENT_EXPORT, SETTLEMENT_READ, invalid, query_failed, settlement_amounts,
    settlement_differences, settlement_payments,
};

pub const LIST_EXPORTED: Action = Action::new("eos.settlement.export");
/// Settlements of one file; more is 400 `last_day_from` TOO_MANY_ROWS (choose a shorter period).
pub const MAX_ROWS: u32 = 5_000;
const MAX_SEARCH: usize = 100;

/// What the list is ordered by.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SettlementSort {
    #[default]
    Created,
    LastWorkingDay,
    NetAmount,
    /// The employee number.
    Employee,
}

impl SettlementSort {
    const fn key(self) -> &'static str {
        match self {
            SettlementSort::Created => "CREATED",
            SettlementSort::LastWorkingDay => "LAST_WORKING_DAY",
            SettlementSort::NetAmount => "NET_AMOUNT",
            SettlementSort::Employee => "EMPLOYEE",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SettlementOrder {
    Asc,
    #[default]
    Desc,
}

impl SettlementOrder {
    pub(crate) const fn sign(self) -> i64 {
        match self {
            SettlementOrder::Asc => 1,
            SettlementOrder::Desc => -1,
        }
    }
}

/// The filter and the order of the list. Everything set must hold.
#[derive(Debug, Clone, Default)]
pub struct SettlementFilter {
    pub employee_id: Option<Uuid>,
    /// Any of them; empty = every state.
    pub status: Vec<SettlementStatus>,
    /// Part of the name or the employee number.
    pub q: Option<String>,
    /// With a recorded payment, or without one.
    pub paid: Option<bool>,
    /// As [`is_overdue`].
    pub overdue: Option<bool>,
    /// The state of the attendance sheet: any of them; empty = every state.
    pub attendance_sheet: Vec<SettlementSheetState>,
    pub legal_entity_id: Option<Uuid>,
    /// The unit and every unit below it.
    pub org_unit_id: Option<Uuid>,
    pub work_location_id: Option<Uuid>,
    pub position_id: Option<Uuid>,
    pub nationality: Option<String>,
    pub last_day_from: Option<CivilDate>,
    pub last_day_to: Option<CivilDate>,
    pub sort: SettlementSort,
    pub order: SettlementOrder,
}

/// The states of a comma-separated list. 400 `status` INVALID_VALUE.
pub fn parse_statuses(text: Option<&str>) -> Result<Vec<SettlementStatus>, AppError> {
    text.into_iter()
        .flat_map(|text| text.split(','))
        .map(|one| {
            SettlementStatus::from_db(one.trim()).ok_or_else(|| invalid("status", "INVALID_VALUE"))
        })
        .collect()
}

/// The dues were to be paid before today (Art. 88, `due_by`) and no payment is recorded. Never for a cancelled settlement, one that
/// owes the employee nothing, or one without an exit case: its deadline is not known.
pub fn is_overdue(settlement: &Settlement, today: NaiveDate) -> bool {
    settlement.status != SettlementStatus::Cancelled
        && settlement.net_amount.halalas() > 0
        && settlement.payment.is_none()
        && settlement.due_by.is_some_and(|day| day.as_naive() < today)
}

/// The filter after the checks, as the statements bind it.
struct Search {
    tenant: Uuid,
    /// The leavers who match, in the order of their employee numbers.
    people: Vec<Uuid>,
    statuses: Option<Vec<&'static str>>,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    paid: Option<bool>,
    overdue: Option<bool>,
    today: NaiveDate,
    sheets: Option<Vec<&'static str>>,
}

/// The settlement `s` has a payment that was not undone.
macro_rules! paid {
    () => {
        "EXISTS (SELECT 1 FROM eos_settlement_payments AS p WHERE p.tenant_id = s.tenant_id AND p.settlement_id = s.id \
           AND NOT EXISTS (SELECT 1 FROM eos_settlement_payment_reversals AS r \
             WHERE r.tenant_id = p.tenant_id AND r.payment_id = p.id))"
    };
}
pub(crate) use paid;

/// $1 to $9 of every statement: [`Search::bound`].
macro_rules! found {
    () => {
        concat!(
            " FROM eos_settlements AS s \
              JOIN unnest($2::uuid[]) WITH ORDINALITY AS who (person, place) ON who.person = s.employee_id \
              WHERE s.tenant_id = $1 AND ($3::text[] IS NULL OR s.status = ANY($3)) \
                AND ($4::date IS NULL OR s.last_working_day >= $4) AND ($5::date IS NULL OR s.last_working_day <= $5) \
                AND ($6::boolean IS NULL OR $6 = ",
            paid!(),
            ") AND ($7::boolean IS NULL OR $7 = (s.status <> 'CANCELLED' AND s.net_amount > 0 \
                AND COALESCE((s.calculation #>> '{exit,due_by}')::date < $8::date, false) AND NOT ",
            paid!(),
            ")) AND ($9::text[] IS NULL OR COALESCE((SELECT CASE WHEN a.state = 'PENDING' AND s.status NOT IN ('DRAFT', 'PENDING_APPROVAL') THEN 'NOT_ASKED' \
                    ELSE a.state END FROM eos_settlement_sheets AS a \
                  WHERE a.tenant_id = s.tenant_id AND a.settlement_id = s.id ORDER BY a.asked_at DESC, a.id DESC LIMIT 1), \
                'NOT_ASKED') = ANY($9))"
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
            .bind(self.statuses.as_deref())
            .bind(self.from)
            .bind(self.to)
            .bind(self.paid)
            .bind(self.overdue)
            .bind(self.today)
            .bind(self.sheets.as_deref())
    }

    async fn count(&self, tx: &mut TenantTx) -> Result<i64, AppError> {
        self.bound(sqlx::query(concat!("SELECT count(*)", found!())))
            .fetch_one(&mut **tx)
            .await
            .and_then(|row| row.try_get(0))
            .map_err(query_failed("count settlements"))
    }

    /// At most `limit` rows after `after` (key and id of the last one seen), each with its key.
    async fn rows(
        &self,
        tx: &mut TenantTx,
        filter: &SettlementFilter,
        after: Option<(i64, Uuid)>,
        limit: i64,
    ) -> Result<Vec<(Settlement, i64)>, AppError> {
        let (after_key, after_id) = after.unzip();
        let rows = self
            .bound(sqlx::query(concat!(
                "SELECT ",
                settlement_columns!(),
                ", sort_key FROM (SELECT s.*, CASE $10::text \
                     WHEN 'CREATED' THEN (extract(epoch FROM s.created_at) * 1000000)::bigint \
                     WHEN 'LAST_WORKING_DAY' THEN (s.last_working_day - DATE '1970-01-01')::bigint \
                     WHEN 'NET_AMOUNT' THEN s.net_amount ELSE who.place END AS sort_key",
                found!(),
                ") AS listed WHERE $12::bigint IS NULL OR (sort_key * $11::bigint, id) > ($12 * $11, $13::uuid) \
                 ORDER BY sort_key * $11, id LIMIT $14"
            )))
            .bind(filter.sort.key())
            .bind(filter.order.sign())
            .bind(after_key)
            .bind(after_id)
            .bind(limit)
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("list settlements"))?;
        let decode = |row: &PgRow| -> Result<(Settlement, i64), sqlx::Error> {
            Ok((to_settlement(row)?, row.try_get("sort_key")?))
        };
        rows.iter()
            .map(decode)
            .collect::<Result<_, _>>()
            .map_err(query_failed("decode settlement"))
    }
}

async fn open(
    module: &Eos,
    tx: &mut TenantTx,
    filter: &SettlementFilter,
) -> Result<Search, AppError> {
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
        "SELECT DISTINCT employee_id FROM eos_settlements WHERE tenant_id = $1 AND ($2::uuid IS NULL OR employee_id = $2)",
    )
    .bind(tenant)
    .bind(filter.employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read who has a settlement"))?;
    let people = people::insights::ids_among(
        tx,
        &leavers,
        &PeopleFilter {
            q,
            legal_entity_id: filter.legal_entity_id,
            org_unit_id: filter.org_unit_id,
            work_location_id: filter.work_location_id,
            position_id: filter.position_id,
            nationality: filter.nationality.as_deref(),
            ..PeopleFilter::default()
        },
    )
    .await?;
    let statuses: Vec<&'static str> = filter.status.iter().map(|one| one.db_value()).collect();
    let sheets: Vec<&'static str> = filter
        .attendance_sheet
        .iter()
        .map(|one| one.db_value())
        .collect();
    Ok(Search {
        tenant,
        people,
        statuses: (!statuses.is_empty()).then_some(statuses),
        from: filter.last_day_from.map(|day| day.as_naive()),
        to: filter.last_day_to.map(|day| day.as_naive()),
        paid: filter.paid,
        overdue: filter.overdue,
        today: module.today(),
        sheets: (!sheets.is_empty()).then_some(sheets),
    })
}

/// Key and id of the last settlement seen. Ordered by employee the key is his place among those who match today: somebody new before
/// him moves it, so it is looked up again.
async fn decode_cursor(
    tx: &mut TenantTx,
    search: &Search,
    sort: SettlementSort,
    cursor: &str,
) -> Result<(i64, Uuid), AppError> {
    let bad = || invalid("cursor", "INVALID_VALUE");
    let (key, id) = cursor.split_once('_').ok_or_else(bad)?;
    let key: i64 = key.parse().map_err(|_| bad())?;
    let id = Uuid::try_parse(id).map_err(|_| bad())?;
    // The order turns the sign of a key.
    if key == i64::MIN {
        return Err(bad());
    }
    if sort != SettlementSort::Employee {
        return Ok((key, id));
    }
    let person: Option<Uuid> = sqlx::query_scalar(
        "SELECT employee_id FROM eos_settlements WHERE tenant_id = $1 AND id = $2",
    )
    .bind(search.tenant)
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the settlement of a cursor"))?;
    search
        .people
        .iter()
        .position(|one| Some(*one) == person)
        .and_then(|index| i64::try_from(index + 1).ok())
        .map(|place| (place, id))
        .ok_or_else(bad)
}

/// Needs `eos.settlement.read`. 400 `q` TOO_LONG, `last_day_to` BEFORE_FROM, `cursor` INVALID_VALUE.
pub async fn list(
    module: &Eos,
    caller: &Caller<'_>,
    filter: &SettlementFilter,
    page: &PageRequest,
) -> Result<SettlementPage, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SETTLEMENT_READ).await?;
    let search = open(module, &mut tx, filter).await?;
    let after = match page.cursor.as_deref() {
        Some(cursor) => Some(decode_cursor(&mut tx, &search, filter.sort, cursor).await?),
        None => None,
    };
    let total = search.count(&mut tx).await?;
    let mut rows = search
        .rows(&mut tx, filter, after, i64::from(page.limit) + 1)
        .await?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let more = rows.len() > limit;
    rows.truncate(limit);
    let page = match rows.last() {
        Some((last, key)) if more => PageInfo::more(format!("{key}_{}", last.id.simple()))
            .map_err(|_| AppError::internal())?,
        _ => PageInfo::last(),
    };
    let mut items: Vec<Settlement> = rows.into_iter().map(|(item, _)| item).collect();
    settlement_payments::fill(&mut tx, &mut items).await?;
    settlement_amounts::fill(&mut tx, &mut items).await?;
    settlement_differences::fill(&mut tx, &mut items).await?;
    settlement_sheets::fill(&mut tx, &mut items).await?;
    tx.commit().await?;
    Ok(SettlementPage { items, page, total })
}

/// Every settlement of the list. Needs `eos.settlement.read` and `eos.settlement.export`. 400 as [`list`], and `last_day_from`
/// TOO_MANY_ROWS above [`MAX_ROWS`].
pub async fn export_rows(
    module: &Eos,
    caller: &Caller<'_>,
    filter: &SettlementFilter,
) -> Result<Vec<Settlement>, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SETTLEMENT_READ).await?;
    caller.require(&mut tx, SETTLEMENT_EXPORT).await?;
    let search = open(module, &mut tx, filter).await?;
    if search.count(&mut tx).await? > i64::from(MAX_ROWS) {
        return Err(invalid("last_day_from", "TOO_MANY_ROWS"));
    }
    let rows = search
        .rows(&mut tx, filter, None, i64::from(MAX_ROWS))
        .await?;
    let mut items: Vec<Settlement> = rows.into_iter().map(|(item, _)| item).collect();
    settlement_payments::fill(&mut tx, &mut items).await?;
    settlement_amounts::fill(&mut tx, &mut items).await?;
    settlement_differences::fill(&mut tx, &mut items).await?;
    settlement_sheets::fill(&mut tx, &mut items).await?;
    tx.commit().await?;
    Ok(items)
}

/// The audit event of a file with `row_count` settlements. The searched name is not written.
pub async fn record_export(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    filter: &SettlementFilter,
    row_count: usize,
) -> Result<(), AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: LIST_EXPORTED,
            entity_type: "eos_settlement",
            entity_id: None,
            before: None,
            after: Some(json!({
                "format": "XLSX",
                "employee_id": filter.employee_id,
                "status": filter.status,
                "paid": filter.paid,
                "overdue": filter.overdue,
                "attendance_sheet": filter.attendance_sheet,
                "legal_entity_id": filter.legal_entity_id,
                "org_unit_id": filter.org_unit_id,
                "work_location_id": filter.work_location_id,
                "position_id": filter.position_id,
                "by_nationality": filter.nationality.is_some(),
                "last_day_from": filter.last_day_from,
                "last_day_to": filter.last_day_to,
                "searched": filter.q.as_deref().is_some_and(|q| !q.trim().is_empty()),
                "row_count": row_count,
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}
