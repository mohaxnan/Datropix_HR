//! The approved business trips and flight tickets of a leaver, paid by his final settlement (T-0290, q1150-3, migration 0181).
//!
//! - **An addition for each.** [`add`] writes an addition with the ready item of the request and its amount, and a row that names the
//!   request ([`SettlementEntryRequest`]). So the net, the document and the approval treat it like any other addition.
//! - **HR takes them**, one by one or all: a draft can be made months before the last day, while runs still pay him. What is left is named on
//!   the settlement ([`crate::open_attendance`]). The months of his last salary that the settlement pays never have one (q1138-9).
//! - **Once.** One request stands in one settlement that is not cancelled (unique index), and payroll leaves it out of every run
//!   ([`payroll::Leavers::requests_in_settlement`]); [`payroll::trip_pay::take`] refuses what a run may have paid.
//! - **Its amount is the one that was approved** (409 [`FROM_REQUEST`]); the note and the payout way can change.
//! - **Free again** when the addition is deleted ([`let_go`]) or the settlement is cancelled (a trigger, for every way of cancelling).

use std::collections::{HashMap, HashSet};

use access::Caller;
use audit::RequestMeta;
use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, CivilDate};
use payroll::for_settlement;
use payroll::last_salary;
use payroll::runs::EntryKind;
use payroll::trip_pay::{self, BUSINESS_TRIP, FLIGHT_TICKET, IN_SETTLEMENT};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::settlement_amounts::{
    ENTRY_ADDED, MAX_ENTRIES, draft_for, entry_facts, entry_in, pay_group_of, recalculated, record,
};
use crate::settlements::Settlement;
use crate::{Eos, conflict, invalid, query_failed};

/// 409 `amount`: the addition pays an approved request, with the amount of that one.
pub const FROM_REQUEST: &str = "FROM_REQUEST";

/// What an addition of a settlement pays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SettlementRequestKind {
    /// An approved business trip.
    BusinessTrip,
    /// An approved ticket request.
    FlightTicket,
}

impl SettlementRequestKind {
    const ALL: [Self; 2] = [Self::BusinessTrip, Self::FlightTicket];

    const fn db_value(self) -> &'static str {
        match self {
            Self::BusinessTrip => "BUSINESS_TRIP",
            Self::FlightTicket => "FLIGHT_TICKET",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.db_value() == value)
    }

    /// The ready addition it is paid as.
    const fn code(self) -> &'static str {
        match self {
            Self::BusinessTrip => BUSINESS_TRIP,
            Self::FlightTicket => FLIGHT_TICKET,
        }
    }

    fn of_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.code() == code)
    }
}

/// The approved request an addition pays.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementEntryRequest {
    pub kind: SettlementRequestKind,
    /// The id of the trip or of the ticket request.
    pub request_id: Uuid,
    /// The days of the trip, or of the year of the tickets.
    pub first_day: CivilDate,
    pub last_day: CivilDate,
}

/// Which approved request the settlement pays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SettlementRequestInput {
    pub kind: SettlementRequestKind,
    /// `trip_id` of `unpaid_trips`, or `ticket_request_id` of `unpaid_tickets`.
    pub request_id: Uuid,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SettlementRequestsInput {
    /// 1–50 (REQUIRED, TOO_MANY). One that this settlement has already changes nothing.
    pub requests: Vec<SettlementRequestInput>,
}

/// What each addition of `settlements` pays, by the addition.
pub(crate) async fn of_entries(
    tx: &mut TenantTx,
    settlements: &[Uuid],
) -> Result<HashMap<Uuid, SettlementEntryRequest>, AppError> {
    let rows: Vec<(Uuid, String, Uuid, NaiveDate, NaiveDate)> = sqlx::query_as(
        "SELECT entry_id, request_kind, request_id, first_day, last_day FROM eos_settlement_requests \
         WHERE tenant_id = $1 AND settlement_id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(settlements)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the requests a settlement pays"))?;
    rows.into_iter()
        .map(|(entry, kind, request_id, first, last)| {
            let kind = SettlementRequestKind::from_db(&kind).ok_or_else(AppError::internal)?;
            let request = SettlementEntryRequest {
                kind,
                request_id,
                first_day: CivilDate::from_naive(first),
                last_day: CivilDate::from_naive(last),
            };
            Ok((entry, request))
        })
        .collect()
}

/// Those of `requests`, paid as the addition `code`, that a settlement which is not cancelled pays.
pub(crate) async fn settled(
    tx: &mut TenantTx,
    code: &str,
    requests: &[Uuid],
) -> Result<HashSet<Uuid>, AppError> {
    let Some(kind) = SettlementRequestKind::of_code(code) else {
        return Ok(HashSet::new());
    };
    let found: Vec<Uuid> = sqlx::query_scalar(
        "SELECT request_id FROM eos_settlement_requests \
         WHERE tenant_id = $1 AND request_kind = $2 AND request_id = ANY($3) AND released_at IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(kind.db_value())
    .bind(requests)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read which requests settlements pay"))?;
    Ok(found.into_iter().collect())
}

/// The addition `entry_id` is being deleted: what it paid is free again.
pub(crate) async fn let_go(tx: &mut TenantTx, entry_id: Uuid) -> Result<(), AppError> {
    sqlx::query("DELETE FROM eos_settlement_requests WHERE tenant_id = $1 AND entry_id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(entry_id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("free a request of a settlement"))?;
    Ok(())
}

/// Needs `eos.settlement.manage`. The draft pays these approved requests of his: an addition for each, with its amount and the payout way
/// of its item. All or none. 404 unknown settlement; 409 NOT_DRAFT; 400 `settlement_id` OWN_SETTLEMENT, `requests` REQUIRED or TOO_MANY,
/// `entries` TOO_MANY (more than [`MAX_ENTRIES`] with these); and for one request the refusals of [`trip_pay::take`], and 409 IN_SETTLEMENT when
/// another settlement has it. Recalculates. Audited as entries.
pub async fn add(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &SettlementRequestsInput,
) -> Result<Settlement, AppError> {
    if input.requests.is_empty() {
        return Err(invalid("requests", "REQUIRED"));
    }
    if input.requests.len() > MAX_ENTRIES {
        return Err(invalid("requests", "TOO_MANY"));
    }
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let before = draft_for(&mut tx, caller, id).await?;
    let mut seen: HashSet<(SettlementRequestKind, Uuid)> = before
        .entries
        .iter()
        .filter_map(|entry| entry.request.as_ref())
        .map(|request| (request.kind, request.request_id))
        .collect();
    let wanted: Vec<(&str, Uuid)> = input
        .requests
        .iter()
        .filter(|one| seen.insert((one.kind, one.request_id)))
        .map(|one| (one.kind.code(), one.request_id))
        .collect();
    if wanted.is_empty() {
        return Ok(before);
    }
    if before.entries.len() + wanted.len() > MAX_ENTRIES {
        return Err(invalid("entries", "TOO_MANY"));
    }
    let him = (before.employee_id, before.last_working_day.as_naive());
    let salary = last_salary::paid_here(&before.salary_kept);
    let taken = trip_pay::take(&mut tx, him, &salary, &wanted).await?;
    // The requests are held now, so another settlement either has them already or waits.
    for kind in SettlementRequestKind::ALL {
        let of_kind = taken.iter().filter(|one| one.code == kind.code());
        let ids: Vec<Uuid> = of_kind.map(|one| one.id).collect();
        if let Some(elsewhere) = settled(&mut tx, kind.code(), &ids)
            .await?
            .into_iter()
            .next()
        {
            return Err(conflict(
                "Another settlement of this employee pays this request.",
                &format!("requests.{elsewhere}"),
                IN_SETTLEMENT,
            ));
        }
    }
    let group = pay_group_of(&mut tx, &before).await?;
    let mut added = Vec::with_capacity(taken.len());
    for one in &taken {
        let kind = SettlementRequestKind::of_code(one.code).ok_or_else(AppError::internal)?;
        let item = for_settlement::item_of_request(one.code).ok_or_else(AppError::internal)?;
        let way = for_settlement::default_way(&mut tx, group, one.code).await?;
        let entry_id: Uuid = sqlx::query_scalar(
            "INSERT INTO eos_settlement_entries (tenant_id, settlement_id, kind, code, name_ar, name_en, amount, payment_way, \
             idempotency_key, created_by_membership_id) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING id",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .bind(EntryKind::Addition.db_value())
        .bind(&item.code)
        .bind(&item.name_ar)
        .bind(&item.name_en)
        .bind(one.amount.halalas())
        .bind(way.as_db())
        .bind(Uuid::now_v7())
        .bind(caller.principal.membership_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(query_failed("insert the addition of a request"))?;
        sqlx::query(
            "INSERT INTO eos_settlement_requests (tenant_id, settlement_id, entry_id, request_kind, request_id, first_day, last_day) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .bind(entry_id)
        .bind(kind.db_value())
        .bind(one.id)
        .bind(one.first_day.as_naive())
        .bind(one.last_day.as_naive())
        .execute(&mut *tx)
        .await
        .map_err(query_failed("insert which request an addition pays"))?;
        added.push(entry_id);
    }
    let after = recalculated(module, &mut tx, &before).await?;
    for entry_id in added {
        let entry = entry_in(&after, entry_id).ok_or_else(AppError::internal)?;
        let facts = entry_facts(entry, &after);
        record(&mut tx, caller, meta, (ENTRY_ADDED, id), None, Some(facts)).await?;
    }
    tx.commit().await?;
    Ok(after)
}
