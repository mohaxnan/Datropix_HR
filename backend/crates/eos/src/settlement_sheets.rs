//! The attendance sheet of a settlement (T-0290 S-SHEET, migration 0170): somebody asks for the last days of a leaver to be reviewed,
//! and whoever confirms attendance confirms them or dismisses the request with a reason; then it can be asked for again.
//!
//! - **Which days**: those up to the last working day that no confirmed monthly sheet has and no locked run paid
//!   ([`payroll::for_settlement::unreviewed_days`]). No such day = nothing to review, and the company's condition is met.
//! - It is a record of the settlement, no second payroll sheet: the last salary takes its days from the monthly sheet.
//! - **Who confirms**: `time.sheet.confirm` covering the person, never himself, the account owner excepted. When nobody else can, the
//!   request can be handed to one person who may read his attendance, so nothing gets stuck.
//! - **Changed since**: a confirmation keeps a digest of each day. A day that is recorded otherwise today, one that is new, or another
//!   last working day shows as `changed`. While the settlement is a draft the confirmation then no longer counts. Once it was sent
//!   nothing is taken back: the settlement says it to whoever reads or decides it. A paid settlement says nothing.
//! - The days are shown to people who read attendance or settlements; no amount of the settlement is in any answer here.
//! - The reason of a dismissal is free text: never logged, never in the audit log. The audit log has no day either.

use std::collections::{BTreeMap, HashMap, HashSet};

use access::{AccessDenied, Caller};
use audit::{Action, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, EmployeeRef, ErrorCode, Timestamp};
use leave::calendar::LeaveCalendar;
use payroll::for_settlement::{self, LeaverDay, LeaverDays};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::settlement_amounts::{draft_for, record, refuse_own};
use crate::settlement_makers::is_account_owner;
use crate::settlement_settings::needs_sheet;
use crate::settlements::{self, Settlement, SettlementStatus};
use crate::{Eos, SETTLEMENT_MANAGE, SETTLEMENT_READ, conflict, invalid, query_failed};

pub const SHEET_ASKED: Action = Action::new("eos.settlement.sheet_ask");
pub const SHEET_CONFIRMED: Action = Action::new("eos.settlement.sheet_confirm");
pub const SHEET_DISMISSED: Action = Action::new("eos.settlement.sheet_dismiss");
pub const SHEET_HANDED_OVER: Action = Action::new("eos.settlement.sheet_hand_over");

/// Warning: days up to the last working day were not reviewed. Blocks sending while the company asks for it.
pub const ATTENDANCE_SHEET_MISSING: &str = "ATTENDANCE_SHEET_MISSING";
/// Warning: the reviewed days are not those of today. Blocks sending while the company asks for it.
pub const ATTENDANCE_SHEET_CHANGED: &str = "ATTENDANCE_SHEET_CHANGED";
/// Warning: nobody but the leaver can confirm his days: hand the request to somebody.
pub const NO_SHEET_REVIEWER: &str = "NO_SHEET_REVIEWER";
/// A refusal: he asked for the sheet, or hands it to himself.
const PREPARED_THE_SHEET: &str = "PREPARED_THE_SHEET";

const MIN_REASON: usize = 3;
const MAX_REASON: usize = 500;

/// Where the attendance sheet of a settlement stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SettlementSheetState {
    /// Nobody asked for it.
    #[default]
    NotAsked,
    /// It waits for whoever confirms it.
    Pending,
    Confirmed,
    /// Refused with a reason; it can be asked for again.
    Dismissed,
}

impl SettlementSheetState {
    pub const ALL: [SettlementSheetState; 4] = [
        SettlementSheetState::NotAsked,
        SettlementSheetState::Pending,
        SettlementSheetState::Confirmed,
        SettlementSheetState::Dismissed,
    ];

    pub const fn db_value(self) -> &'static str {
        match self {
            SettlementSheetState::NotAsked => "NOT_ASKED",
            SettlementSheetState::Pending => "PENDING",
            SettlementSheetState::Confirmed => "CONFIRMED",
            SettlementSheetState::Dismissed => "DISMISSED",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.db_value() == value)
    }
}

/// The states of a comma-separated list. 400 `attendance_sheet` INVALID_VALUE.
pub fn parse_states(text: Option<&str>) -> Result<Vec<SettlementSheetState>, AppError> {
    text.into_iter()
        .flat_map(|text| text.split(','))
        .map(|one| {
            SettlementSheetState::from_db(one.trim())
                .ok_or_else(|| invalid("attendance_sheet", "INVALID_VALUE"))
        })
        .collect()
}

/// The attendance sheet on the settlement and in the list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementSheet {
    /// Of the newest request. One that still waited when the settlement was decided or cancelled counts as NOT_ASKED: nobody has to do
    /// anything.
    pub state: SettlementSheetState,
    /// It is confirmed, and the days are not those of today. In the list only another last working day counts: what changed in a day is
    /// said by the settlement itself and by its attendance sheet.
    pub changed: bool,
}

/// One request and what became of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementSheetRequest {
    pub id: Uuid,
    /// Never NOT_ASKED.
    pub state: SettlementSheetState,
    pub asked_at: Timestamp,
    /// Null for a user without an employee record, as everywhere here.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub asked_by: Option<EmployeeRef>,
    /// Whom it was handed to, because nobody else could confirm it.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub handed_to: Option<EmployeeRef>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_by: Option<EmployeeRef>,
    /// The last working day it was confirmed for; null unless it is confirmed.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub last_day: Option<CivilDate>,
    /// How many days were confirmed; null unless it is confirmed.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub day_count: Option<i32>,
    /// Why it was dismissed.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason: Option<String>,
}

/// The attendance sheet of one settlement. No amount is in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementAttendance {
    pub settlement_id: Uuid,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee: Option<EmployeeRef>,
    pub last_working_day: CivilDate,
    pub state: SettlementSheetState,
    /// As [`SettlementSheet`], each day compared.
    pub changed: bool,
    /// The company sends a settlement only with a confirmed sheet (`final_needs_sheet`).
    pub required: bool,
    /// Nothing is missing: the days of today are confirmed, or there is none to review.
    pub satisfied: bool,
    /// The days to review, oldest first: those no confirmed monthly sheet has and no locked run paid, from the month before the one of
    /// the last working day on. Empty when his pay group takes nothing from attendance.
    pub days: Vec<LeaverDay>,
    /// The last working day is over. Before that the sheet can be asked for, not confirmed.
    pub days_over: bool,
    /// Sent back with the confirmation: it confirms what was shown.
    pub days_key: String,
    /// Every request, the newest first.
    pub requests: Vec<SettlementSheetRequest>,
    /// Who can confirm it now, without the caller; empty unless it is PENDING. Users without an employee record are missing.
    pub waits_for: Vec<EmployeeRef>,
    /// It is PENDING and nobody but the leaver and whoever asked for it can confirm it.
    pub no_reviewer: bool,
    pub may_ask: bool,
    /// The caller may confirm or dismiss it.
    pub may_decide: bool,
    /// The caller may hand it to somebody: nobody else can confirm it.
    pub may_hand_over: bool,
}

/// Confirms the days that were shown.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SettlementSheetConfirmInput {
    /// `days_key` as it was read: 409 DAYS_CHANGED when a day changed since.
    pub days_key: String,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SettlementSheetDismissInput {
    /// 3–500 characters (LENGTH). Whoever asked reads it.
    pub reason: String,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SettlementSheetHandOverInput {
    /// Who shall decide it: an active user who may read the attendance of the leaver (CANNOT_READ), not the leaver himself (IS_LEAVER), and
    /// neither the caller nor whoever asked for it (PREPARED_THE_SHEET), the account owner excepted.
    pub employee_id: Uuid,
}

// --- stored ---------------------------------------------------------------------------------------

/// A stored request.
#[derive(Debug, Clone, sqlx::FromRow)]
struct Stored {
    id: Uuid,
    state: String,
    asked_by_membership_id: Uuid,
    asked_at: DateTime<Utc>,
    handed_to_membership_id: Option<Uuid>,
    decided_by_membership_id: Option<Uuid>,
    decided_at: Option<DateTime<Utc>>,
    last_day: Option<NaiveDate>,
    /// Day → digest of what was recorded.
    days: Option<sqlx::types::Json<BTreeMap<NaiveDate, String>>>,
    reason: Option<String>,
}

impl Stored {
    fn state(&self) -> Result<SettlementSheetState, AppError> {
        SettlementSheetState::from_db(&self.state).ok_or_else(AppError::internal)
    }

    /// The days of today are not those that were confirmed: another last working day, a day recorded otherwise, or one that was not
    /// there. A confirmed day that a monthly sheet or a locked run has by now changes nothing.
    fn differs(&self, last_day: NaiveDate, days: &[LeaverDay]) -> bool {
        let kept = self.days.as_ref().map(|days| &days.0);
        self.last_day != Some(last_day)
            || days.iter().any(|day| {
                kept.and_then(|kept| kept.get(&day.work_date.as_naive())) != Some(&day.key)
            })
    }
}

/// The requests of a settlement, the newest first.
async fn stored_of(tx: &mut TenantTx, settlement: Uuid) -> Result<Vec<Stored>, AppError> {
    sqlx::query_as(
        "SELECT id, state, asked_by_membership_id, asked_at, handed_to_membership_id, decided_by_membership_id, decided_at, \
                last_day, days, reason \
         FROM eos_settlement_sheets WHERE tenant_id = $1 AND settlement_id = $2 ORDER BY asked_at DESC, id DESC",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(settlement)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the attendance sheet of a settlement"))
}

/// Puts on each of `settlements` the state of its newest request.
pub(crate) async fn fill(
    tx: &mut TenantTx,
    settlements: &mut [Settlement],
) -> Result<(), AppError> {
    let ids: Vec<Uuid> = settlements.iter().map(|one| one.id).collect();
    let rows: Vec<(Uuid, String, Option<NaiveDate>)> = sqlx::query_as(
        "SELECT DISTINCT ON (settlement_id) settlement_id, state, last_day FROM eos_settlement_sheets \
         WHERE tenant_id = $1 AND settlement_id = ANY($2) ORDER BY settlement_id, asked_at DESC, id DESC",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the attendance sheets of settlements"))?;
    let mut found: HashMap<Uuid, (String, Option<NaiveDate>)> = rows
        .into_iter()
        .map(|(settlement, state, last_day)| (settlement, (state, last_day)))
        .collect();
    for settlement in settlements {
        if let Some((state, last_day)) = found.remove(&settlement.id) {
            let stored = SettlementSheetState::from_db(&state).ok_or_else(AppError::internal)?;
            let state = shown_state(settlement, stored);
            settlement.attendance_sheet = SettlementSheet {
                state,
                changed: state == SettlementSheetState::Confirmed
                    && last_day != Some(settlement.last_working_day.as_naive()),
            };
        }
    }
    Ok(())
}

// --- where it stands ------------------------------------------------------------------------------

/// The sheet of a settlement against the days of today.
struct Standing {
    state: SettlementSheetState,
    changed: bool,
    satisfied: bool,
    today: LeaverDays,
}

async fn days_of(
    module: &Eos,
    tx: &mut TenantTx,
    s: &Settlement,
    hold: bool,
) -> Result<LeaverDays, AppError> {
    let now = module.approvals.clock.now();
    let whose = (s.employee_id, s.last_working_day.as_naive());
    for_settlement::unreviewed_days(tx, &LeaveCalendar, whose, now, hold).await
}

fn standing(
    last_day: NaiveDate,
    newest: Option<&Stored>,
    today: LeaverDays,
) -> Result<Standing, AppError> {
    let state = newest.map_or(Ok(SettlementSheetState::NotAsked), Stored::state)?;
    let confirmed = newest.filter(|_| state == SettlementSheetState::Confirmed);
    let changed = confirmed.is_some_and(|one| one.differs(last_day, &today.days));
    let nothing = today.over && today.days.is_empty();
    Ok(Standing {
        state,
        changed,
        satisfied: nothing || (confirmed.is_some() && !changed),
        today,
    })
}

/// Is the sheet of `s` confirmed for the days of today? Then the last salary counts them (T-0290 S-F1).
pub(crate) async fn is_confirmed(
    module: &Eos,
    tx: &mut TenantTx,
    s: &Settlement,
) -> Result<bool, AppError> {
    let requests = stored_of(tx, s.id).await?;
    let newest = requests.first();
    if newest.map(Stored::state).transpose()? != Some(SettlementSheetState::Confirmed) {
        return Ok(false);
    }
    let today = days_of(module, tx, s, false).await?;
    Ok(!standing(s.last_working_day.as_naive(), newest, today)?.changed)
}

/// Can its attendance sheet still be decided?
fn is_open(s: &Settlement) -> bool {
    matches!(
        s.status,
        SettlementStatus::Draft | SettlementStatus::PendingApproval
    )
}

/// A request that nobody can decide any more waits for nobody (q0170-1). The filter of the list says the same in SQL.
fn shown_state(s: &Settlement, stored: SettlementSheetState) -> SettlementSheetState {
    if stored == SettlementSheetState::Pending && !is_open(s) {
        SettlementSheetState::NotAsked
    } else {
        stored
    }
}

/// Says on a settlement that is read what is missing of its attendance sheet: [`ATTENDANCE_SHEET_MISSING`] and [`NO_SHEET_REVIEWER`]
/// until it is approved, [`ATTENDANCE_SHEET_CHANGED`] until it is paid.
pub(crate) async fn say(
    module: &Eos,
    tx: &mut TenantTx,
    s: &mut Settlement,
) -> Result<(), AppError> {
    let waits = is_open(s);
    let unpaid = s.status == SettlementStatus::Confirmed && s.payment.is_none();
    if !waits && !unpaid {
        return Ok(());
    }
    let requests = stored_of(tx, s.id).await?;
    if !waits && requests.is_empty() {
        return Ok(());
    }
    let today = days_of(module, tx, s, false).await?;
    let standing = standing(s.last_working_day.as_naive(), requests.first(), today)?;
    s.attendance_sheet.changed = standing.changed;
    if standing.satisfied {
        return Ok(());
    }
    if standing.changed {
        s.warnings.push(ATTENDANCE_SHEET_CHANGED.to_owned());
    } else if waits {
        s.warnings.push(ATTENDANCE_SHEET_MISSING.to_owned());
    }
    if let Some(open) = open_request(&requests)?.filter(|_| waits)
        && reviewers(tx, s.employee_id, open).await?.is_empty()
    {
        s.warnings.push(NO_SHEET_REVIEWER.to_owned());
    }
    Ok(())
}

/// 409 `attendance_sheet` [`ATTENDANCE_SHEET_MISSING`] / [`ATTENDANCE_SHEET_CHANGED`] when the company sends settlements only with a
/// confirmed sheet and this one has none for the days of today. Asked while the settlement is locked.
pub(crate) async fn refuse_without(
    module: &Eos,
    tx: &mut TenantTx,
    s: &Settlement,
) -> Result<(), AppError> {
    if !needs_sheet(tx).await? {
        return Ok(());
    }
    let requests = stored_of(tx, s.id).await?;
    let today = days_of(module, tx, s, false).await?;
    let standing = standing(s.last_working_day.as_naive(), requests.first(), today)?;
    if standing.satisfied {
        return Ok(());
    }
    Err(if standing.changed {
        conflict(
            "His attendance changed since it was confirmed for this settlement: ask for the attendance sheet again.",
            "attendance_sheet",
            ATTENDANCE_SHEET_CHANGED,
        )
    } else {
        conflict(
            "The company sends a settlement only with a confirmed attendance sheet: ask for it, or have it confirmed, first.",
            "attendance_sheet",
            ATTENDANCE_SHEET_MISSING,
        )
    })
}

/// The newest request while it waits.
fn open_request(requests: &[Stored]) -> Result<Option<&Stored>, AppError> {
    let Some(newest) = requests.first() else {
        return Ok(None);
    };
    Ok((newest.state()? == SettlementSheetState::Pending).then_some(newest))
}

/// Who can decide `open`, the leaver excepted and whoever asked for it, unless he is the account owner (q1113-6): whoever may confirm his attendance, and the one it was handed to while he may read it.
async fn reviewers(
    tx: &mut TenantTx,
    employee: Uuid,
    open: &Stored,
) -> Result<HashSet<Uuid>, AppError> {
    let mut people = for_settlement::holders_over(tx, employee, true).await?;
    if let Some(member) = open.handed_to_membership_id
        && for_settlement::holders_over(tx, employee, false)
            .await?
            .contains(&member)
    {
        people.insert(member);
    }
    if let Some(own) = member_of(tx, employee).await? {
        people.remove(&own);
    }
    let asked = open.asked_by_membership_id;
    if people.contains(&asked) && !is_account_owner(tx, asked).await? {
        people.remove(&asked);
    }
    Ok(people)
}

async fn member_of(tx: &mut TenantTx, employee: Uuid) -> Result<Option<Uuid>, AppError> {
    let members = people::directory::memberships_of(tx, &[employee]).await?;
    Ok(members.get(&employee).copied())
}

/// Does the caller's right reach the sheet of this leaver: he may confirm his attendance, or `newest` was handed to him? Says
/// nothing about his own ([`refuse_own`]).
async fn in_reach(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    employee: Uuid,
    newest: Option<&Stored>,
) -> Result<bool, AppError> {
    let handed = newest.and_then(|one| one.handed_to_membership_id)
        == Some(caller.principal.membership_id)
        && for_settlement::may_read_days_of(tx, caller, employee).await?;
    Ok(handed || for_settlement::may_confirm_days_of(tx, caller, employee).await?)
}

/// It is his own, and he is not the account owner.
async fn is_own(tx: &mut TenantTx, caller: &Caller<'_>, employee: Uuid) -> Result<bool, AppError> {
    let member = caller.principal.membership_id;
    let own = people::directory::employee_of_membership(tx, member).await?;
    Ok(own == Some(employee) && !is_account_owner(tx, member).await?)
}

/// He asked for it himself, and he is not the account owner: nobody confirms what he prepared (q1113-6).
async fn prepared(tx: &mut TenantTx, caller: &Caller<'_>, open: &Stored) -> Result<bool, AppError> {
    let member = caller.principal.membership_id;
    Ok(open.asked_by_membership_id == member && !is_account_owner(tx, member).await?)
}

async fn manages(tx: &mut TenantTx, caller: &Caller<'_>) -> Result<bool, AppError> {
    match caller.require(tx, SETTLEMENT_MANAGE).await {
        Ok(()) => Ok(true),
        Err(error) if error.code == ErrorCode::Forbidden => Ok(false),
        Err(error) => Err(error),
    }
}

/// One text of all the days: equal keys confirm the same days. It also holds what is shown beside what was recorded, the excused
/// minutes and what waits for an answer (q1113-4); the stored digest of a day does not, so an answer there takes back no review.
async fn key_of(
    tx: &mut TenantTx,
    last_day: NaiveDate,
    days: &[LeaverDay],
) -> Result<String, AppError> {
    let mut text = last_day.to_string();
    for day in days {
        let items = serde_json::to_string(&day.items).map_err(|_| AppError::internal())?;
        text.push_str(&format!("|{}:{}:{items}", day.key, day.excused_minutes));
    }
    sqlx::query_scalar("SELECT encode(sha256(convert_to($1, 'UTF8')), 'hex')")
        .bind(text)
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("digest the days of a settlement"))
}

/// Everything as it is now. The caller is allowed to read it.
async fn answer(
    module: &Eos,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    s: &Settlement,
) -> Result<SettlementAttendance, AppError> {
    let requests = stored_of(tx, s.id).await?;
    let open = open_request(&requests)?.filter(|_| is_open(s));
    let today = days_of(module, tx, s, false).await?;
    let last_day = s.last_working_day.as_naive();
    let standing = standing(last_day, requests.first(), today)?;
    let waiting = match open {
        Some(open) => Some(reviewers(tx, s.employee_id, open).await?),
        None => None,
    };
    let no_reviewer = waiting.as_ref().is_some_and(HashSet::is_empty);
    let own = is_own(tx, caller, s.employee_id).await?;
    let manages = !own && manages(tx, caller).await?;
    let may_decide = match open {
        Some(one) if !own => {
            in_reach(tx, caller, s.employee_id, open).await? && !prepared(tx, caller, one).await?
        }
        _ => false,
    };
    let me = caller.principal.membership_id;
    let others: Vec<Uuid> = waiting
        .into_iter()
        .flatten()
        .filter(|one| *one != me)
        .collect();
    let mut who = others.clone();
    who.push(s.employee_id);
    for one in &requests {
        who.push(one.asked_by_membership_id);
        who.extend(one.handed_to_membership_id);
        who.extend(one.decided_by_membership_id);
    }
    let names = people::insights::refs_by_employee_or_membership(tx, &who).await?;
    let name = |id: Option<Uuid>| id.and_then(|id| names.get(&id).cloned());
    let mut waits_for: Vec<EmployeeRef> =
        others.iter().filter_map(|one| name(Some(*one))).collect();
    waits_for.sort_by(|a, b| a.employee_code.cmp(&b.employee_code));
    Ok(SettlementAttendance {
        settlement_id: s.id,
        employee: name(Some(s.employee_id)),
        last_working_day: s.last_working_day,
        state: shown_state(s, standing.state),
        changed: standing.changed,
        required: needs_sheet(tx).await?,
        satisfied: standing.satisfied,
        days_over: standing.today.over,
        days_key: key_of(tx, last_day, &standing.today.days).await?,
        may_ask: manages
            && s.status == SettlementStatus::Draft
            && open.is_none()
            && !standing.satisfied,
        may_decide,
        may_hand_over: manages && no_reviewer,
        waits_for,
        no_reviewer,
        requests: requests
            .iter()
            .map(|one| {
                Ok(SettlementSheetRequest {
                    id: one.id,
                    state: one.state()?,
                    asked_at: Timestamp::from_datetime(one.asked_at),
                    asked_by: name(Some(one.asked_by_membership_id)),
                    handed_to: name(one.handed_to_membership_id),
                    decided_at: one.decided_at.map(Timestamp::from_datetime),
                    decided_by: name(one.decided_by_membership_id),
                    last_day: one.last_day.map(CivilDate::from_naive),
                    day_count: one
                        .days
                        .as_ref()
                        .and_then(|days| i32::try_from(days.0.len()).ok()),
                    reason: one.reason.clone(),
                })
            })
            .collect::<Result<_, AppError>>()?,
        days: standing.today.days,
    })
}

// --- the operations -------------------------------------------------------------------------------

/// Needs `eos.settlement.read`, or the right to decide the sheet once it was asked for. 404 unknown; 403 otherwise, also for an
/// unknown one.
pub async fn get(
    module: &Eos,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<SettlementAttendance, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let found = readable(&mut tx, caller, id).await?;
    let shown = answer(module, &mut tx, caller, &found).await?;
    tx.commit().await?;
    Ok(shown)
}

/// The settlement for somebody who reads settlements or may decide its sheet. Who may do neither learns nothing, not even that it
/// exists.
async fn readable(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<Settlement, AppError> {
    let found = settlements::load(tx, id).await?;
    if let Some(s) = &found {
        let requests = stored_of(tx, id).await?;
        // Who leaves is no news for everybody who confirms attendance: only once the sheet was asked for. Nor does that right open his
        // own one (q1113-5).
        if !requests.is_empty()
            && in_reach(tx, caller, s.employee_id, requests.first()).await?
            && !is_own(tx, caller, s.employee_id).await?
        {
            return Ok(s.clone());
        }
    }
    caller.require(tx, SETTLEMENT_READ).await?;
    found.ok_or_else(AppError::not_found)
}

/// Needs `eos.settlement.manage`. Asks for the sheet of a draft; whoever can confirm it is told. 404 unknown; 400 `settlement_id`
/// OWN_SETTLEMENT; 409 `status` NOT_DRAFT, `state` SHEET_PENDING (it waits already), NOTHING_TO_REVIEW (no day is left, or the days
/// of today are confirmed). Audited.
pub async fn ask(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<SettlementAttendance, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let draft = draft_for(&mut tx, caller, id).await?;
    let before = stored_of(&mut tx, id).await?;
    if open_request(&before)?.is_some() {
        return Err(conflict(
            "The attendance sheet was asked for and waits for its confirmation.",
            "state",
            "SHEET_PENDING",
        ));
    }
    let today = days_of(module, &mut tx, &draft, false).await?;
    let last_day = draft.last_working_day.as_naive();
    if standing(last_day, before.first(), today)?.satisfied {
        return Err(conflict(
            "No day of his attendance waits for a review.",
            "state",
            "NOTHING_TO_REVIEW",
        ));
    }
    let request: Uuid = sqlx::query_scalar(
        "INSERT INTO eos_settlement_sheets (tenant_id, settlement_id, asked_by_membership_id) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(caller.principal.membership_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("ask for the attendance sheet of a settlement"))?;
    let facts = json!({ "request_id": request, "last_day": last_day });
    record(&mut tx, caller, meta, (SHEET_ASKED, id), None, Some(facts)).await?;
    let asked = stored_of(&mut tx, id).await?;
    if let Some(open) = open_request(&asked)? {
        let mut people = reviewers(&mut tx, draft.employee_id, open).await?;
        people.remove(&caller.principal.membership_id);
        tell(&mut tx, id, request, &people).await?;
    }
    let shown = answer(module, &mut tx, caller, &draft).await?;
    tx.commit().await?;
    Ok(shown)
}

/// Tells `people` once that the request waits for them.
async fn tell(
    tx: &mut TenantTx,
    settlement: Uuid,
    request: Uuid,
    people: &HashSet<Uuid>,
) -> Result<(), AppError> {
    let people: Vec<Uuid> = people.iter().copied().collect();
    let notice = alerts::Notice::new(
        alerts::NotificationKind::SettlementSheetWaiting,
        alerts::EntityType::Settlement,
        settlement,
    )
    .once_per(request.to_string());
    alerts::notify(tx, &notice, &people).await.map(|_| ())
}

/// The settlement, locked, and its request that waits, for the one who decides it. The order of the refusals: 403 / 404 as [`get`],
/// 403 without the right to decide, 400 his own, 409 a settlement that is over, 409 no request that waits, 409 he asked for it.
async fn to_decide(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<(Settlement, Stored), AppError> {
    let seen = readable(tx, caller, id).await?;
    let asked = stored_of(tx, id).await?;
    if !in_reach(tx, caller, seen.employee_id, asked.first()).await? {
        return Err(AccessDenied.into());
    }
    refuse_own(tx, caller, seen.employee_id, "settlement_id").await?;
    let (current, open) = locked_open(tx, id).await?;
    // It may be another request than the one seen: decided and asked for again while this waited for the lock.
    if !in_reach(tx, caller, current.employee_id, Some(&open)).await? {
        return Err(AccessDenied.into());
    }
    if prepared(tx, caller, &open).await? {
        return Err(conflict(
            "You asked for this attendance sheet yourself: somebody else decides it.",
            "member",
            PREPARED_THE_SHEET,
        ));
    }
    Ok((current, open))
}

/// The settlement, row-locked, with its request that waits. 404 unknown; 409 `status` NOT_OPEN, `state` NOT_PENDING.
async fn locked_open(tx: &mut TenantTx, id: Uuid) -> Result<(Settlement, Stored), AppError> {
    let current = settlements::lock(tx, id).await?;
    if !is_open(&current) {
        return Err(conflict(
            "This settlement is decided already.",
            "status",
            "NOT_OPEN",
        ));
    }
    let requests = stored_of(tx, id).await?;
    let open = open_request(&requests)?.cloned().ok_or_else(|| {
        conflict(
            "No attendance sheet of this settlement waits for a decision.",
            "state",
            "NOT_PENDING",
        )
    })?;
    Ok((current, open))
}

/// Needs the right to decide the sheet: `time.sheet.confirm` covering the leaver, or that it was handed to the caller. 400
/// `settlement_id` OWN_SETTLEMENT (the account owner may); 409 `member` PREPARED_THE_SHEET (he asked for it; the account owner may), `status` NOT_OPEN, `state` NOT_PENDING, `days` NOT_OVER (the last
/// working day is not over), `days_key` DAYS_CHANGED. Audited with the number of days.
pub async fn confirm(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &SettlementSheetConfirmInput,
) -> Result<SettlementAttendance, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let (current, open) = to_decide(&mut tx, caller, id).await?;
    // No punch is saved between reading the days and the end of this transaction.
    let today = days_of(module, &mut tx, &current, true).await?;
    if !today.over {
        return Err(conflict(
            "His last working day is not over yet.",
            "days",
            "NOT_OVER",
        ));
    }
    let last_day = current.last_working_day.as_naive();
    if key_of(&mut tx, last_day, &today.days).await? != input.days_key {
        return Err(conflict(
            "His attendance changed since you read it. Read it again before you confirm it.",
            "days_key",
            "DAYS_CHANGED",
        ));
    }
    let days: BTreeMap<NaiveDate, &str> = today
        .days
        .iter()
        .map(|day| (day.work_date.as_naive(), day.key.as_str()))
        .collect();
    sqlx::query(
        "UPDATE eos_settlement_sheets SET state = 'CONFIRMED', decided_by_membership_id = $3, decided_at = clock_timestamp(), \
                last_day = $4, days = $5 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(open.id)
    .bind(caller.principal.membership_id)
    .bind(last_day)
    .bind(sqlx::types::Json(&days))
    .execute(&mut *tx)
    .await
    .map_err(query_failed("confirm the attendance sheet of a settlement"))?;
    let facts =
        json!({ "request_id": open.id, "last_day": last_day, "day_count": today.days.len() });
    let what = (SHEET_CONFIRMED, id);
    record(&mut tx, caller, meta, what, None, Some(facts)).await?;
    let shown = answer(module, &mut tx, caller, &current).await?;
    tx.commit().await?;
    Ok(shown)
}

/// Rights and refusals as [`confirm`] without the days; 400 `reason` LENGTH. It can be asked for again. Audited without the reason.
pub async fn dismiss(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &SettlementSheetDismissInput,
) -> Result<SettlementAttendance, AppError> {
    let reason = check_reason(&input.reason)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let (current, open) = to_decide(&mut tx, caller, id).await?;
    sqlx::query(
        "UPDATE eos_settlement_sheets SET state = 'DISMISSED', decided_by_membership_id = $3, decided_at = clock_timestamp(), \
                reason = $4 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(open.id)
    .bind(caller.principal.membership_id)
    .bind(reason)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("dismiss the attendance sheet of a settlement"))?;
    let facts = json!({ "request_id": open.id });
    let what = (SHEET_DISMISSED, id);
    record(&mut tx, caller, meta, what, None, Some(facts)).await?;
    let shown = answer(module, &mut tx, caller, &current).await?;
    tx.commit().await?;
    Ok(shown)
}

fn check_reason(reason: &str) -> Result<&str, AppError> {
    let reason = reason.trim();
    if (MIN_REASON..=MAX_REASON).contains(&reason.chars().count()) {
        Ok(reason)
    } else {
        Err(invalid("reason", "LENGTH"))
    }
}

/// Needs `eos.settlement.manage`. Gives the request that waits to one person, only while nobody but the leaver and whoever asked can confirm it. He may
/// decide this one and gets no other right; he is told. 404 unknown; 400 `settlement_id` OWN_SETTLEMENT, `employee_id` NOT_FOUND,
/// IS_LEAVER, NO_USER, CANNOT_READ, PREPARED_THE_SHEET (the caller, or whoever asked; not the account owner); 409 `status` NOT_OPEN, `state` NOT_PENDING, HAS_REVIEWER. Audited.
pub async fn hand_over(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &SettlementSheetHandOverInput,
) -> Result<SettlementAttendance, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SETTLEMENT_MANAGE).await?;
    let (current, open) = locked_open(&mut tx, id).await?;
    let leaver = current.employee_id;
    refuse_own(&mut tx, caller, leaver, "settlement_id").await?;
    if !reviewers(&mut tx, leaver, &open).await?.is_empty() {
        return Err(conflict(
            "Somebody can confirm this attendance sheet: it waits for them.",
            "state",
            "HAS_REVIEWER",
        ));
    }
    if input.employee_id == leaver {
        return Err(invalid("employee_id", "IS_LEAVER"));
    }
    if people::directory::employee_facts(&mut tx, input.employee_id)
        .await?
        .is_none()
    {
        return Err(invalid("employee_id", "NOT_FOUND"));
    }
    let member = member_of(&mut tx, input.employee_id)
        .await?
        .ok_or_else(|| invalid("employee_id", "NO_USER"))?;
    if [caller.principal.membership_id, open.asked_by_membership_id].contains(&member)
        && !is_account_owner(&mut tx, member).await?
    {
        return Err(invalid("employee_id", PREPARED_THE_SHEET));
    }
    let readers = for_settlement::holders_over(&mut tx, leaver, false).await?;
    if !readers.contains(&member) {
        return Err(invalid("employee_id", "CANNOT_READ"));
    }
    sqlx::query(
        "UPDATE eos_settlement_sheets SET handed_to_membership_id = $3 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(open.id)
    .bind(member)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("hand over the attendance sheet of a settlement"))?;
    let facts = json!({ "request_id": open.id, "handed_to_membership_id": member });
    let what = (SHEET_HANDED_OVER, id);
    record(&mut tx, caller, meta, what, None, Some(facts)).await?;
    tell(&mut tx, id, open.id, &HashSet::from([member])).await?;
    let shown = answer(module, &mut tx, caller, &current).await?;
    tx.commit().await?;
    Ok(shown)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2027, 4, day).unwrap()
    }

    fn confirmed(last: u32, days: &[(u32, &str)]) -> Stored {
        Stored {
            id: Uuid::nil(),
            state: "CONFIRMED".to_owned(),
            asked_by_membership_id: Uuid::nil(),
            asked_at: DateTime::UNIX_EPOCH,
            handed_to_membership_id: None,
            decided_by_membership_id: None,
            decided_at: None,
            last_day: Some(day(last)),
            days: Some(sqlx::types::Json(
                days.iter()
                    .map(|(date, key)| (day(*date), (*key).to_owned()))
                    .collect(),
            )),
            reason: None,
        }
    }

    fn none(over: bool) -> LeaverDays {
        LeaverDays { days: vec![], over }
    }

    #[test]
    fn nothing_to_review_needs_no_sheet_once_the_last_day_is_over() {
        assert!(standing(day(10), None, none(true)).unwrap().satisfied);
        assert!(!standing(day(10), None, none(false)).unwrap().satisfied);
    }

    #[test]
    fn another_last_day_changes_it_and_a_day_that_went_to_a_monthly_sheet_does_not() {
        let kept = confirmed(10, &[(9, "a"), (10, "b")]);
        let same = standing(day(10), Some(&kept), none(true)).unwrap();
        assert!(!same.changed && same.satisfied);
        let other = standing(day(11), Some(&kept), none(false)).unwrap();
        assert!(other.changed && !other.satisfied);
    }

    #[test]
    fn the_states_of_the_filter_and_the_length_of_a_reason() {
        assert_eq!(parse_states(None).unwrap(), []);
        assert_eq!(
            parse_states(Some("PENDING, NOT_ASKED")).unwrap(),
            [
                SettlementSheetState::Pending,
                SettlementSheetState::NotAsked
            ]
        );
        assert!(parse_states(Some("VOID")).is_err());
        assert!(check_reason(" ab ").is_err());
        assert_eq!(check_reason(" abc ").unwrap(), "abc");
    }
}
