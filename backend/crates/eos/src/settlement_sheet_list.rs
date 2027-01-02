//! The list of the attendance sheets of settlements (T-0326): one row per settlement, its newest request, the one asked for last first.
//!
//! - **Who sees which**: `eos.settlement.read` sees all. Without it, `time.sheet.confirm` sees those of the people it reaches; so does
//!   the reviewer a pay group names, and whoever a sheet was handed to. Nobody of these sees his own. Nobody else gets an answer (403).
//! - Not here: sheets nobody asked for, those of cancelled settlements, a request that still waited when its settlement was decided, and
//!   dismissals from before 0190 (`sheet_state!`).
//! - Pay group and reach are worked out for the rows that the other filters leave: a few per leaver and year, never one per employee.

use std::collections::{HashMap, HashSet};

use access::Caller;
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, EmployeeRef, ErrorCode, PageInfo, PageRequest, Timestamp};
use payroll::for_settlement;
use people::insights::PeopleFilter;
use serde::Serialize;
use uuid::Uuid;

use crate::exit_cases::ExitCasePlace;
use crate::settlement_makers::is_account_owner;
use crate::settlement_sheets::{
    self, Deciders, SettlementSheetKind, SettlementSheetState, Waits, sheet_state,
};
use crate::{Eos, SETTLEMENT_READ, invalid, query_failed};

const MAX_SEARCH: usize = 100;

/// A sheet in the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementSheetItem {
    /// Opens the sheet: `/v1/eos/settlements/{settlement_id}/attendance-sheet`.
    pub settlement_id: Uuid,
    pub kind: SettlementSheetKind,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee: Option<EmployeeRef>,
    /// The pay group that pays him in the month of his last working day.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub pay_group: Option<ExitCasePlace>,
    /// Never NOT_ASKED.
    pub state: SettlementSheetState,
    /// The first day of the sheet. Of one that waits: the day after the last cut-off of his pay group; an earlier day that nobody reviewed
    /// shows in the sheet itself.
    pub from: CivilDate,
    /// The last working day.
    pub to: CivilDate,
    pub asked_at: Timestamp,
    /// The system asked for it.
    pub by_system: bool,
    /// PENDING: who can decide it, the caller too when he can. Empty otherwise.
    pub waits_for: Vec<EmployeeRef>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_by: Option<EmployeeRef>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_at: Option<Timestamp>,
    /// The caller may confirm or dismiss it, once the last working day is over.
    pub may_decide: bool,
}

/// A page of sheets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementSheetPage {
    pub items: Vec<SettlementSheetItem>,
    pub page: PageInfo,
    /// How many sheets the filter finds, on every page.
    pub total: i64,
}

/// Everything set must hold.
#[derive(Debug, Clone, Default)]
pub struct SettlementSheetFilter {
    pub kind: Option<SettlementSheetKind>,
    /// Any of them; empty = every state.
    pub state: Vec<SettlementSheetState>,
    /// Part of the name or the employee number.
    pub q: Option<String>,
    pub pay_group_id: Option<Uuid>,
    pub legal_entity_id: Option<Uuid>,
    pub last_day_from: Option<CivilDate>,
    pub last_day_to: Option<CivilDate>,
}

/// The states of a comma-separated list. 400 `state` INVALID_VALUE, also for NOT_ASKED: then there is no sheet.
pub fn parse_states(text: Option<&str>) -> Result<Vec<SettlementSheetState>, AppError> {
    text.into_iter()
        .flat_map(|text| text.split(','))
        .map(|one| {
            SettlementSheetState::from_db(one.trim())
                .filter(|state| *state != SettlementSheetState::NotAsked)
                .ok_or_else(|| invalid("state", "INVALID_VALUE"))
        })
        .collect()
}

/// The newest request of a settlement.
#[derive(Debug, Clone, sqlx::FromRow)]
struct Row {
    settlement_id: Uuid,
    employee_id: Uuid,
    last_working_day: NaiveDate,
    id: Uuid,
    state: String,
    asked_by_membership_id: Option<Uuid>,
    by_system: bool,
    asked_at: DateTime<Utc>,
    handed_to_membership_id: Option<Uuid>,
    decided_by_membership_id: Option<Uuid>,
    decided_at: Option<DateTime<Utc>>,
    first_day: Option<NaiveDate>,
}

impl Row {
    fn whose(&self) -> (Uuid, NaiveDate) {
        (self.employee_id, self.last_working_day)
    }

    /// Its place in the order of the list.
    fn place(&self) -> (i64, Uuid) {
        (self.asked_at.timestamp_micros(), self.id)
    }

    fn waits(&self) -> Waits {
        Waits {
            employee: self.employee_id,
            last_day: self.last_working_day,
            asked_by: self.asked_by_membership_id,
            handed_to: self.handed_to_membership_id,
        }
    }
}

/// The rows of the filter without the pay group, in the order of the list. 400 `q` TOO_LONG, `last_day_to` BEFORE_FROM.
async fn found(tx: &mut TenantTx, filter: &SettlementSheetFilter) -> Result<Vec<Row>, AppError> {
    let q = filter.q.as_deref().map(str::trim).filter(|q| !q.is_empty());
    if q.is_some_and(|q| q.chars().count() > MAX_SEARCH) {
        return Err(invalid("q", "TOO_LONG"));
    }
    if let (Some(from), Some(to)) = (filter.last_day_from, filter.last_day_to)
        && to < from
    {
        return Err(invalid("last_day_to", "BEFORE_FROM"));
    }
    if filter.kind == Some(SettlementSheetKind::Leave) {
        return Ok(Vec::new());
    }
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let leavers: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT s.employee_id FROM eos_settlement_sheets AS a \
         JOIN eos_settlements AS s ON s.tenant_id = a.tenant_id AND s.id = a.settlement_id \
         WHERE a.tenant_id = $1 AND s.status <> 'CANCELLED'",
    )
    .bind(tenant)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read who has an attendance sheet"))?;
    let people = people::insights::ids_among(
        tx,
        &leavers,
        &PeopleFilter {
            q,
            legal_entity_id: filter.legal_entity_id,
            ..PeopleFilter::default()
        },
    )
    .await?;
    let states: Vec<&'static str> = filter.state.iter().map(|one| one.db_value()).collect();
    let rows = sqlx::query_as(concat!(
        "SELECT * FROM (SELECT DISTINCT ON (a.settlement_id) a.settlement_id, s.employee_id, s.last_working_day, a.id, ",
        sheet_state!(),
        " AS state, a.asked_by_membership_id, a.by_system, a.asked_at, a.handed_to_membership_id, a.decided_by_membership_id, \
             a.decided_at, a.first_day \
           FROM eos_settlement_sheets AS a \
           JOIN eos_settlements AS s ON s.tenant_id = a.tenant_id AND s.id = a.settlement_id \
           WHERE a.tenant_id = $1 AND s.status <> 'CANCELLED' AND s.employee_id = ANY($2) \
             AND ($4::date IS NULL OR s.last_working_day >= $4) AND ($5::date IS NULL OR s.last_working_day <= $5) \
           ORDER BY a.settlement_id, a.asked_at DESC, a.id DESC) AS newest \
         WHERE state <> 'NOT_ASKED' AND ($3::text[] IS NULL OR state = ANY($3)) ORDER BY asked_at DESC, id DESC"
    ))
    .bind(tenant)
    .bind(&people)
    .bind((!states.is_empty()).then_some(states))
    .bind(filter.last_day_from.map(|day| day.as_naive()))
    .bind(filter.last_day_to.map(|day| day.as_naive()))
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list the attendance sheets of settlements"))?;
    Ok(rows)
}

/// Does the caller hold `permission` for the whole company (`whole`), or at all?
async fn holds(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    permission: access::Permission,
    whole: bool,
) -> Result<bool, AppError> {
    let held = if whole {
        caller.require(tx, permission).await
    } else {
        caller.grants(tx, permission).await.map(|_| ())
    };
    match held {
        Ok(()) => Ok(true),
        Err(error) if error.code == ErrorCode::Forbidden => Ok(false),
        Err(error) => Err(error),
    }
}

fn decode_cursor(cursor: &str) -> Result<(i64, Uuid), AppError> {
    let bad = || invalid("cursor", "INVALID_VALUE");
    let (at, id) = cursor.split_once('_').ok_or_else(bad)?;
    Ok((
        at.parse().map_err(|_| bad())?,
        Uuid::try_parse(id).map_err(|_| bad())?,
    ))
}

/// See the module docs for who sees which. 400 `q` TOO_LONG, `last_day_to` BEFORE_FROM, `cursor` INVALID_VALUE.
pub async fn list(
    module: &Eos,
    caller: &Caller<'_>,
    filter: &SettlementSheetFilter,
    page: &PageRequest,
) -> Result<SettlementSheetPage, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let me = caller.principal.membership_id;
    let reads_all = holds(&mut tx, caller, SETTLEMENT_READ, true).await?;
    let confirms = holds(&mut tx, caller, for_settlement::SHEET_CONFIRM, false).await?;
    if !reads_all && !confirms {
        // The one a sheet was handed to, or a pay group names, holds neither permission. Who is none of these gets no answer, and
        // whether a filter was right is no news for him either.
        let every = found(&mut tx, &SettlementSheetFilter::default()).await?;
        if within_reach(&mut tx, every, me).await?.is_empty() {
            return Err(access::AccessDenied.into());
        }
    }
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let mut rows = found(&mut tx, filter).await?;
    if let Some(wanted) = filter.pay_group_id {
        let whose: Vec<(Uuid, NaiveDate)> = rows.iter().map(Row::whose).collect();
        let groups = settlement_sheets::groups_of(&mut tx, &whose).await?;
        rows.retain(|row| {
            groups
                .get(&row.whose())
                .is_some_and(|group| group.id == wanted)
        });
    }
    if !reads_all {
        rows = within_reach(&mut tx, rows, me).await?;
    }
    let total = i64::try_from(rows.len()).unwrap_or(i64::MAX);
    rows.retain(|row| after.is_none_or(|after| row.place() < after));
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let more = rows.len() > limit;
    rows.truncate(limit);
    let next = match rows.last() {
        Some(last) if more => {
            let (at, id) = last.place();
            PageInfo::more(format!("{at}_{}", id.simple())).map_err(|_| AppError::internal())?
        }
        _ => PageInfo::last(),
    };
    let items = items(&mut tx, &rows, me).await?;
    tx.commit().await?;
    Ok(SettlementSheetPage {
        items,
        page: next,
        total,
    })
}

/// Those of `rows` whose sheet `me` could decide, or could have decided; never his own.
async fn within_reach(tx: &mut TenantTx, rows: Vec<Row>, me: Uuid) -> Result<Vec<Row>, AppError> {
    let waiting: Vec<Waits> = rows.iter().map(Row::waits).collect();
    let deciders = settlement_sheets::deciders(tx, &waiting).await?;
    Ok(rows
        .into_iter()
        .zip(deciders)
        .filter(|(_, who)| who.reach.contains(&me) && who.leaver != Some(me))
        .map(|(row, _)| row)
        .collect())
}

async fn items(
    tx: &mut TenantTx,
    rows: &[Row],
    me: Uuid,
) -> Result<Vec<SettlementSheetItem>, AppError> {
    let whose: Vec<(Uuid, NaiveDate)> = rows.iter().map(Row::whose).collect();
    let groups = settlement_sheets::groups_of(tx, &whose).await?;
    let pending: Vec<&Row> = rows
        .iter()
        .filter(|row| row.state == SettlementSheetState::Pending.db_value())
        .collect();
    let waiting: Vec<Waits> = pending.iter().map(|row| row.waits()).collect();
    let deciders: HashMap<Uuid, Deciders> = pending
        .iter()
        .map(|row| row.id)
        .zip(settlement_sheets::deciders(tx, &waiting).await?)
        .collect();
    let owner = is_account_owner(tx, me).await?;
    let mut who: HashSet<Uuid> = rows.iter().map(|row| row.employee_id).collect();
    who.extend(rows.iter().filter_map(|row| row.decided_by_membership_id));
    who.extend(deciders.values().flat_map(|one| one.free.iter().copied()));
    let who: Vec<Uuid> = who.into_iter().collect();
    let names = people::insights::refs_by_employee_or_membership(tx, &who).await?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let group = groups.get(&row.whose());
        let from = match row.first_day {
            Some(day) => day,
            None => {
                let group = group.map(|group| group.id);
                settlement_sheets::counted_from(tx, row.whose(), group).await?
            }
        };
        let who = deciders.get(&row.id);
        let mut waits_for: Vec<EmployeeRef> = who
            .into_iter()
            .flat_map(|who| who.free.iter())
            .filter_map(|one| names.get(one).cloned())
            .collect();
        waits_for.sort_by(|a, b| a.employee_code.cmp(&b.employee_code));
        items.push(SettlementSheetItem {
            settlement_id: row.settlement_id,
            kind: SettlementSheetKind::Final,
            employee: names.get(&row.employee_id).cloned(),
            pay_group: group.map(settlement_sheets::place_of),
            state: SettlementSheetState::from_db(&row.state).ok_or_else(AppError::internal)?,
            from: CivilDate::from_naive(from.min(row.last_working_day)),
            to: CivilDate::from_naive(row.last_working_day),
            asked_at: Timestamp::from_datetime(row.asked_at),
            by_system: row.by_system,
            waits_for,
            decided_by: row
                .decided_by_membership_id
                .and_then(|one| names.get(&one).cloned()),
            decided_at: row.decided_at.map(Timestamp::from_datetime),
            // The account owner may decide his own and what he asked for.
            may_decide: who
                .is_some_and(|who| who.free.contains(&me) || (owner && who.reach.contains(&me))),
        });
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_that_has_no_sheet_is_refused() {
        assert_eq!(parse_states(None).unwrap(), []);
        assert_eq!(
            parse_states(Some("PENDING, DISMISSED")).unwrap(),
            [
                SettlementSheetState::Pending,
                SettlementSheetState::Dismissed
            ]
        );
        assert!(parse_states(Some("NOT_ASKED")).is_err());
        assert!(parse_states(Some("")).is_err());
    }

    #[test]
    fn a_cursor_is_read_back() {
        let id = Uuid::from_u128(7);
        assert_eq!(
            decode_cursor(&format!("12_{}", id.simple())).unwrap(),
            (12, id)
        );
        assert!(decode_cursor("12").is_err() && decode_cursor("x_y").is_err());
    }
}
