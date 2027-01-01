//! What happened to the amounts entered for one person of a run (T-0278 S0): who added, changed or deleted each of
//! them, when, from what to what and why, also of an amount that is gone.
//!
//! The log is the only memory of it ([`audit::history`]); nothing is stored twice. An audit row of a change holds
//! only what changed, so the events are read backwards from the entry as it is now, or as it was when it was deleted.
//! Only the fields of [`EntryValues`] leave the log: a note is never in it.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use access::Caller;
use audit::ActorKind;
use audit::history::{self, RecordEvent};
use kernel::{AppError, CivilDate, EmployeeRef, Money, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::entry_ways::EntryPaymentWay;
use crate::runs::{
    ENTRY_CREATED, ENTRY_DELETED, ENTRY_UPDATED, EntryKind, EntrySource, RunEntry, entries_of,
    load, use_current_names,
};
use crate::{Payroll, RUN_READ, entry_names};

const ENTITY: &str = "payroll_run_entry";

/// The amounts entered for one person of a run, with everything that happened to them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollEntryHistory {
    pub run_id: Uuid,
    pub employee_id: Uuid,
    /// By the time of their first event, also those that were deleted. Empty when nothing was entered for him.
    pub entries: Vec<PayrollEntryRecord>,
}

/// One entry and its events.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollEntryRecord {
    pub entry_id: Uuid,
    pub kind: EntryKind,
    /// It is no longer in the run.
    pub deleted: bool,
    /// Oldest first. Empty for an entry whose changes were not recorded (demo data).
    pub events: Vec<PayrollEntryEvent>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PayrollEntryAction {
    Added,
    Changed,
    Deleted,
}

/// One change of an entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollEntryEvent {
    pub at: Timestamp,
    pub action: PayrollEntryAction,
    /// USER, or SYSTEM / PLATFORM when no member of the company did it.
    pub actor_kind: ActorKind,
    /// Who did it, by his employee record today; null when the user has none.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub by: Option<EmployeeRef>,
    /// Where it was done; null when the record does not say.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub source: Option<EntrySource>,
    /// The entry before; null for ADDED.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub before: Option<EntryValues>,
    /// The entry after; null for DELETED.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub after: Option<EntryValues>,
    /// CHANGED: the note is another one. Its text is not kept.
    pub note_changed: bool,
    /// As it was given; null when none was.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason: Option<String>,
}

/// What an entry said at one time. `amount`, `overtime_minutes` and `days`: exactly one is set.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EntryValues {
    pub code: String,
    /// The free name of `code` as the company has it today; null for a listed type and OVERTIME.
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_ar: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub amount: Option<Money>,
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub overtime_minutes: Option<i32>,
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub days: Option<i32>,
    /// PRIOR_OVERPAYMENT: the date of the written consent.
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub consent_on: Option<CivilDate>,
    /// OUTSIDE_RUN: paid by hand (T-0280). Always sent.
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub payment_way: EntryPaymentWay,
}

/// The fields of an audit row that [`EntryValues`] shows.
const SHOWN: [&str; 6] = [
    "code",
    "amount",
    "overtime_minutes",
    "days",
    "consent_on",
    "payment_way",
];

/// Needs `payroll.run.read`, as the run's list of entries. 404 unknown run or employee, also of another company.
pub async fn of_person(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
    employee_id: Uuid,
) -> Result<PayrollEntryHistory, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_READ).await?;
    let run = load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    if people::payroll::row_facts(&mut tx, &[employee_id])
        .await?
        .is_empty()
    {
        return Err(AppError::not_found());
    }
    let mut stored: Vec<RunEntry> = entries_of(&mut tx, run_id).await?;
    stored.retain(|entry| entry.employee_id == employee_id);
    if run.status.is_open() {
        use_current_names(&mut tx, stored.iter_mut()).await?;
    }
    // An entry is not older than its run.
    let was = json!({ "run_id": run_id, "employee_id": employee_id });
    let removed =
        history::removed_since(&mut tx, ENTITY, ENTRY_DELETED, run.created_at, &was).await?;
    let ids: Vec<Uuid> = stored
        .iter()
        .map(|entry| entry.id)
        .chain(removed)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let actions = [ENTRY_CREATED, ENTRY_UPDATED, ENTRY_DELETED];
    let events = history::of_records(&mut tx, ENTITY, &ids, &actions).await?;
    let members: Vec<Uuid> = events
        .iter()
        .filter_map(|event| event.membership_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let org = &module.attendance.approvals.org;
    let members = org.names(&mut tx, &members).await?;

    let mut of_entry: HashMap<Uuid, Vec<RecordEvent>> = HashMap::new();
    for event in events {
        of_entry.entry(event.entity_id).or_default().push(event);
    }
    let mut found = Vec::with_capacity(ids.len());
    for id in ids {
        let events = of_entry.remove(&id).unwrap_or_default();
        let live = stored.iter().find(|entry| entry.id == id);
        let Some((kind, last)) = last_state(live, &events) else {
            tracing::error!("a deleted payroll entry has no last state in the log");
            return Err(AppError::internal());
        };
        let first_at = live
            .map(|entry| entry.created_at)
            .into_iter()
            .chain(events.iter().map(|event| event.at))
            .min();
        let record = PayrollEntryRecord {
            entry_id: id,
            kind,
            deleted: live.is_none(),
            events: told(&events, last, &members)?,
        };
        found.push((first_at, record));
    }
    found.sort_by_key(|(first_at, record)| (*first_at, record.entry_id));
    let mut entries: Vec<PayrollEntryRecord> =
        found.into_iter().map(|(_, record)| record).collect();
    name(&mut tx, &stored, &mut entries).await?;
    tx.commit().await?;
    Ok(PayrollEntryHistory {
        run_id,
        employee_id,
        entries,
    })
}

/// The entry now, or as it was when it was deleted.
fn last_state(
    live: Option<&RunEntry>,
    events: &[RecordEvent],
) -> Option<(EntryKind, Map<String, Value>)> {
    if let Some(entry) = live {
        let state = json!({
            "code": entry.code, "amount": entry.amount, "overtime_minutes": entry.overtime_minutes,
            "days": entry.days, "consent_on": entry.consent_on, "payment_way": entry.payment_way,
        });
        return Some((entry.kind, state.as_object()?.clone()));
    }
    let deleted = events
        .iter()
        .rfind(|event| event.action == ENTRY_DELETED.code())?;
    let before = deleted.before.as_ref()?.as_object()?;
    let kind = serde_json::from_value(before.get("kind")?.clone()).ok()?;
    Some((kind, shown(before)))
}

fn shown(row: &Map<String, Value>) -> Map<String, Value> {
    row.iter()
        .filter(|(field, _)| SHOWN.contains(&field.as_str()))
        .map(|(field, value)| (field.clone(), value.clone()))
        .collect()
}

/// `state` with what one side of an audit row says.
fn laid_over(mut state: Map<String, Value>, row: Option<&Value>) -> Map<String, Value> {
    state.extend(
        row.and_then(Value::as_object)
            .map(shown)
            .unwrap_or_default(),
    );
    state
}

/// The events of one entry, oldest first; `state` = its last state.
fn told(
    events: &[RecordEvent],
    mut state: Map<String, Value>,
    members: &HashMap<Uuid, EmployeeRef>,
) -> Result<Vec<PayrollEntryEvent>, AppError> {
    let mut told = Vec::with_capacity(events.len());
    for event in events.iter().rev() {
        let (action, before, after) = if event.action == ENTRY_DELETED.code() {
            (PayrollEntryAction::Deleted, Some(state.clone()), None)
        } else {
            let after = laid_over(state, event.after.as_ref());
            if event.action == ENTRY_CREATED.code() {
                state = after.clone();
                (PayrollEntryAction::Added, None, Some(after))
            } else {
                state = laid_over(after.clone(), event.before.as_ref());
                (
                    PayrollEntryAction::Changed,
                    Some(state.clone()),
                    Some(after),
                )
            }
        };
        let said = |field: &str| event.after.as_ref().and_then(|after| after.get(field));
        told.push(PayrollEntryEvent {
            at: event.at,
            action,
            actor_kind: event.actor_kind,
            by: event.membership_id.and_then(|id| members.get(&id).cloned()),
            source: said("source").and_then(|value| serde_json::from_value(value.clone()).ok()),
            before: before.map(values).transpose()?,
            after: after.map(values).transpose()?,
            note_changed: said("note_changed").and_then(Value::as_bool) == Some(true),
            reason: said("reason").and_then(Value::as_str).map(str::to_owned),
        });
    }
    told.reverse();
    Ok(told)
}

fn values(state: Map<String, Value>) -> Result<EntryValues, AppError> {
    serde_json::from_value(Value::Object(state)).map_err(|_| {
        tracing::error!("an audit row of a payroll entry cannot be read");
        AppError::internal()
    })
}

/// Gives the codes of remembered names their names: an entry of the run its own, the others the company's.
async fn name(
    tx: &mut db::TenantTx,
    stored: &[RunEntry],
    entries: &mut [PayrollEntryRecord],
) -> Result<(), AppError> {
    /// (Arabic, English) name.
    type Name = (Option<String>, Option<String>);
    let mut names: BTreeMap<(&'static str, String), Name> = stored
        .iter()
        .filter(|entry| entry.name_ar.is_some())
        .map(|entry| {
            let key = (entry.kind.db_value(), entry.code.clone());
            (key, (entry.name_ar.clone(), entry.name_en.clone()))
        })
        .collect();
    let mut asked: Vec<(EntryKind, String)> = Vec::new();
    for record in entries.iter() {
        for event in &record.events {
            for said in [&event.before, &event.after].into_iter().flatten() {
                let key = (record.kind.db_value(), said.code.clone());
                let one = (record.kind, said.code.clone());
                let unknown = !names.contains_key(&key) && !asked.contains(&one);
                if unknown && entry_names::is_remembered(&said.code) {
                    asked.push(one);
                }
            }
        }
    }
    for (kind, code) in asked {
        if let Some(((_, ar, en), _stopped)) = entry_names::find_kept(tx, kind, &code).await? {
            names.insert((kind.db_value(), code), (Some(ar), en));
        }
    }
    for record in entries {
        for event in &mut record.events {
            for said in [&mut event.before, &mut event.after].into_iter().flatten() {
                let key = (record.kind.db_value(), said.code.clone());
                if let Some((ar, en)) = names.get(&key) {
                    (said.name_ar, said.name_en) = (ar.clone(), en.clone());
                }
            }
        }
    }
    Ok(())
}
