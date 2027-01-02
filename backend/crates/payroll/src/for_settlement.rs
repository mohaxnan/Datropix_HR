//! What the end-of-service settlement (`eos`) asks payroll when somebody adds to it by hand (T-0290 S-G): the items a run of his
//! pay group would take, and whether an open run has one of them for him too; and which days of his attendance nobody reviewed yet
//! (S-SHEET). No permission check: `eos` makes its own.

use std::collections::{BTreeMap, HashMap};

use attendance::AbsenceCalendar;
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use db::TenantTx;
use kernel::AppError;
use tenancy::settings::SheetAttendanceSource;
use uuid::Uuid;

pub use crate::pay_group_people::active_reviewer_of;
pub use attendance::SHEET_CONFIRM;
pub use attendance::sheet::{
    LeaverDay, LeaverDayItem, LeaverDays, LeaverRequest, LeaverRequestKind, SheetDifferenceCause,
    holders_over, holders_over_each, may_confirm_days_of, may_read_days_of,
};

use crate::entry_names::{self, EntryItem, EntryNameList};
use crate::entry_switches::EntrySwitches;
use crate::entry_ways::{EntryPaymentWay, Ways};
use crate::pay_groups::{PayGroup, Placed};
use crate::runs::EntryKind;
use crate::{invalid, query_failed};

/// An item as a settlement keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedItem {
    pub code: String,
    pub name_ar: String,
    /// `None`: no English name, show the Arabic one.
    pub name_en: Option<String>,
}

/// The pay group that pays `employee_id` in the month of `day`; `legal_entity_id` = his legal entity on that day.
pub async fn pay_group_on(
    tx: &mut TenantTx,
    employee_id: Uuid,
    legal_entity_id: Uuid,
    day: NaiveDate,
) -> Result<Uuid, AppError> {
    crate::pay_groups::of_people_on(tx, day, &[(employee_id, legal_entity_id)])
        .await?
        .remove(&employee_id)
        .ok_or_else(AppError::internal)
}

/// [`pay_group_on`] for a list: the group of each (employee, his legal entity on the day, day), by employee and day. One query per
/// month among the days.
pub async fn pay_groups_on(
    tx: &mut TenantTx,
    people: &[(Uuid, Uuid, NaiveDate)],
) -> Result<HashMap<(Uuid, NaiveDate), PayGroup>, AppError> {
    let groups = crate::pay_groups::all(tx, None).await?;
    let defaults: HashMap<Uuid, Uuid> = groups
        .iter()
        .filter(|group| group.is_default)
        .map(|group| (group.legal_entity_id, group.id))
        .collect();
    let by_id: HashMap<Uuid, PayGroup> =
        groups.into_iter().map(|group| (group.id, group)).collect();
    let mut months: BTreeMap<NaiveDate, Vec<(Uuid, Uuid, NaiveDate)>> = BTreeMap::new();
    for one in people {
        let month = one.2.with_day(1).ok_or_else(AppError::internal)?;
        months.entry(month).or_default().push(*one);
    }
    let mut found = HashMap::new();
    for (month, of_month) in months {
        let asked: Vec<(Uuid, Uuid)> = of_month
            .iter()
            .map(|(person, entity, _)| (*person, *entity))
            .collect();
        let places = crate::pay_groups::placed(tx, month, &asked, &defaults, Placed::OnDay).await?;
        for (person, _, day) in of_month {
            if let Some(group) = places.get(&person).and_then(|id| by_id.get(id)) {
                found.insert((person, day), group.clone());
            }
        }
    }
    Ok(found)
}

/// The names of `kind` that a run of `pay_group_id` offers, as [`entry_names::suggest`]. 400 `kind` NOT_ALLOWED (overtime), `q`
/// TOO_LONG.
pub async fn offered(
    tx: &mut TenantTx,
    kind: EntryKind,
    q: Option<&str>,
    pay_group_id: Uuid,
) -> Result<EntryNameList, AppError> {
    entry_names::offered(tx, kind, q, Some(pay_group_id)).await
}

/// The item `code` of `kind` as a run of `pay_group_id` takes it today. 400 `code` INVALID_VALUE, RESERVED_CODE, NOT_FOUND, or
/// NAME_STOPPED when it is switched off for the group.
pub async fn item(
    tx: &mut TenantTx,
    kind: EntryKind,
    code: &str,
    pay_group_id: Uuid,
) -> Result<NamedItem, AppError> {
    if kind == EntryKind::Overtime {
        return Err(invalid("kind", "NOT_ALLOWED"));
    }
    let code = code.trim();
    if code.is_empty() {
        return Err(invalid("code", "REQUIRED"));
    }
    let item =
        entry_names::item_of(kind, Some(code), None, None, false).map_err(AppError::validation)?;
    let EntryItem::Code(code) = item else {
        return Err(AppError::internal());
    };
    let switches = EntrySwitches::read(tx, Some(pay_group_id)).await?;
    if entry_names::is_remembered(&code) {
        return entry_names::find(tx, kind, &code, &switches)
            .await?
            .map(|(code, name_ar, name_en)| NamedItem {
                code,
                name_ar,
                name_en,
            })
            .ok_or_else(|| invalid("code", "NOT_FOUND"));
    }
    if !entry_names::listed(kind).contains(&code.as_str()) {
        return Err(invalid("code", "NOT_FOUND"));
    }
    entry_names::refuse_stopped_type(tx, kind, &code, &switches).await?;
    let (ar, en) = entry_names::label(&code).ok_or_else(|| invalid("code", "NOT_FOUND"))?;
    Ok(NamedItem {
        name_ar: ar.to_owned(),
        name_en: Some(en.to_owned()),
        code,
    })
}

/// The way the addition `code` takes in `pay_group_id` when nobody chooses (T-0290, point 18).
pub async fn default_way(
    tx: &mut TenantTx,
    pay_group_id: Uuid,
    code: &str,
) -> Result<EntryPaymentWay, AppError> {
    let ways = Ways::read(tx, Some(pay_group_id)).await?;
    Ok(ways.of(EntryKind::Addition, code).default)
}

/// The ready item an approved request is paid as, also while it is switched off: the switch stops no payment ([`crate::trip_pay`]).
pub fn item_of_request(code: &str) -> Option<NamedItem> {
    let (ar, en) = entry_names::label(code)?;
    Some(NamedItem {
        code: code.to_owned(),
        name_ar: ar.to_owned(),
        name_en: Some(en.to_owned()),
    })
}

/// Does one of `items` (kind, code) also stand for the employee in a run that is not locked yet? Whoever adds it to the settlement
/// too would pay or take it twice. It stands there as an entry of the run, or, an addition, as a monthly amount of his that the run
/// of a month up to `last_day` pays. A skipped month and a trial run pay nobody.
pub async fn in_open_runs(
    tx: &mut TenantTx,
    employee_id: Uuid,
    last_day: NaiveDate,
    items: &[(EntryKind, &str)],
) -> Result<bool, AppError> {
    if items.is_empty() {
        return Ok(false);
    }
    let Some(person) = people::directory::employee_facts(tx, employee_id).await? else {
        return Ok(false);
    };
    let kinds: Vec<&str> = items.iter().map(|(kind, _)| kind.db_value()).collect();
    let codes: Vec<&str> = items.iter().map(|(_, code)| *code).collect();
    sqlx::query_scalar(concat!(
        "SELECT EXISTS (SELECT 1 FROM payroll_run_entries e \
             JOIN payroll_runs r ON r.tenant_id = e.tenant_id AND r.id = e.run_id \
             JOIN UNNEST($3::text[], $4::text[]) AS i (kind, code) ON i.kind = e.kind AND i.code = e.code \
         WHERE e.tenant_id = $1 AND e.employee_id = $2 AND r.status NOT IN ('LOCKED', 'SKIPPED') AND NOT r.is_trial) \
         OR EXISTS (SELECT 1 FROM payroll_pay_components c \
             JOIN UNNEST($3::text[], $4::text[]) AS i (kind, code) ON i.kind = 'ADDITION' AND i.code = c.code \
             JOIN payroll_runs r ON r.tenant_id = c.tenant_id AND r.legal_entity_id = $5 AND r.period_start <= $6 \
               AND c.effective_from <= r.period_end AND (c.effective_to IS NULL OR c.effective_to >= r.period_start) \
         WHERE c.tenant_id = $1 AND c.employee_id = $2 AND r.status NOT IN ('LOCKED', 'SKIPPED') AND NOT r.is_trial AND",
        crate::pay_groups::run_pays!("r", "c.employee_id"),
        ")"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(kinds)
    .bind(codes)
    .bind(person.legal_entity_id)
    .bind(last_day)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find the items of a settlement in open runs"))
}

/// Where the month of `last_day` takes attendance from in `pay_group_id`; as the company chose without a pay group.
pub async fn attendance_source(
    tx: &mut TenantTx,
    pay_group_id: Option<Uuid>,
    last_day: NaiveDate,
) -> Result<SheetAttendanceSource, AppError> {
    let month = last_day.with_day(1).ok_or_else(AppError::internal)?;
    match pay_group_id {
        Some(group) => crate::attendance_month::source_of_month(tx, group, month).await,
        None => crate::attendance_month::company_source(tx).await,
    }
}

/// The first day attendance is counted from in the month of `last_day` in `pay_group_id`: the day after its last cut-off, or the first of
/// the month. Never before he was hired.
pub async fn counted_from(
    tx: &mut TenantTx,
    pay_group_id: Uuid,
    last_day: NaiveDate,
    hire_date: NaiveDate,
) -> Result<NaiveDate, AppError> {
    let month = last_day.with_day(1).ok_or_else(AppError::internal)?;
    let own = crate::windows::own_days(tx, pay_group_id, month).await?;
    let first = own.map_or(month, |own| own.days.0);
    Ok(first.max(hire_date).min(last_day))
}

/// The days of his attendance up to `last_day` that are not reviewed yet: on no confirmed monthly sheet and counted by no locked run, from
/// the month before the one of `last_day` on. Each locked run counted its own days and none before them (q1113-9): those his payslip
/// names, else its month; the days of the run when his payslip says nothing of attendance (q1113-12). A run locked before its last day
/// paid days that had not been yet: from the day of the lock on they are here (q1113-3). Older open months belong to their own sheets.
/// None when his pay group takes nothing from
/// attendance. `hold` as [`attendance::sheet::unreviewed_days`].
pub async fn unreviewed_days(
    tx: &mut TenantTx,
    calendar: &dyn AbsenceCalendar,
    (employee_id, last_day): (Uuid, NaiveDate),
    now: DateTime<Utc>,
    hold: bool,
) -> Result<LeaverDays, AppError> {
    let person = people::directory::employee_facts(tx, employee_id)
        .await?
        .ok_or_else(AppError::internal)?;
    let month = last_day.with_day(1).ok_or_else(AppError::internal)?;
    let entity = people::entities::entity_on(tx, &person, last_day).await?;
    let group = pay_group_on(tx, employee_id, entity, last_day).await?;
    if crate::attendance_month::source_of_month(tx, group, month).await?
        == SheetAttendanceSource::None
    {
        return Ok(LeaverDays {
            days: Vec::new(),
            over: true,
        });
    }
    let counted = counted_by_runs(tx, employee_id).await?;
    let from = person.hire_date.max(crate::windows::before(month));
    attendance::sheet::unreviewed_days(
        (calendar, &crate::time_locks::LockedMonths),
        tx,
        &person,
        (from, last_day),
        &counted,
        now,
        hold,
    )
    .await
}

/// The days (first, last) each locked run counted of `employee_id`, as [`unreviewed_days`] says.
pub(crate) async fn counted_by_runs(
    tx: &mut TenantTx,
    employee_id: Uuid,
) -> Result<Vec<(NaiveDate, NaiveDate)>, AppError> {
    sqlx::query_as(
        "SELECT COALESCE((p.facts->'attendance'->'window'->>'from')::date, \
                         CASE WHEN p.facts->>'attendance' IS NULL THEN r.window_from END, r.period_start), \
                LEAST(COALESCE((p.facts->'attendance'->'window'->>'to')::date, \
                               CASE WHEN p.facts->>'attendance' IS NULL THEN r.window_to END, r.period_end), \
                      (r.locked_at AT TIME ZONE 'Asia/Riyadh')::date - 1) \
         FROM payroll_payslips p JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id \
         WHERE p.tenant_id = $1 AND p.employee_id = $2 AND r.status = 'LOCKED' AND NOT r.is_trial",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read which days of a leaver were paid"))
}
