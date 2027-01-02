//! The differences: listing them and settling each one once (T-0149 part 2b, spec ux/15 §7).
//! [`super::reconcile`] writes them.
//!
//! Settling holds the legal entity's lock alone, so it never crosses a late fact, a confirmation or
//! a reopening. ADD also holds the pay run of the month it goes to, so the run cannot be sent while
//! the difference enters its sheet. The database refuses a sheet of another legal entity.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};

use access::{AccessDenied, Caller, Grants};
use audit::{Action, RequestMeta};
use chrono::{DateTime, Months, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, EmployeeRef, ErrorCode, PageInfo, PageRequest, Timestamp};
use serde_json::{Value, json};
use sqlx::Row;
use tenancy::settings::{SheetDifferenceRecovery, SheetPolicy};
use uuid::Uuid;

use super::days::check_text;
use super::switches::{self, SheetSwitches};
use super::value::Effect;
use super::write::{own_record, record};
use super::{
    DifferenceHolder, GroupSheet, Person, Reach, Scope, SheetDayValue, SheetDifference,
    SheetDifferenceAction, SheetDifferenceCause, SheetDifferenceCounts, SheetDifferenceInput,
    SheetDifferenceMoveInput, SheetDifferencePage, SheetDifferenceStatus, SheetKey, SheetOf,
    SheetPlaces, beyond_self, covers, days_in, ensure_sheet, is_owner, last_day, month_of,
    month_text, names_of, parse_month, people_from, reconcile, refusal, stored_sheet,
};
use crate::{
    ATTENDANCE_READ, Attendance, LeaveMask, SHEET_MANAGE, SheetPorts, invalid, query_failed,
};

pub const DIFFERENCE_DECIDE: Action = Action::new("time.sheet_difference.decide");
/// T-0231 slice 2: an ADDED difference went to another salary, or was settled outside payroll.
pub const DIFFERENCE_MOVE: Action = Action::new("time.sheet_difference.move");

/// Which differences to list.
#[derive(Debug, Clone)]
pub struct DifferenceFilter {
    pub legal_entity_id: Uuid,
    pub status: SheetDifferenceStatus,
    /// `YYYY-MM`, the month of the confirmed sheet.
    pub month: Option<String>,
    /// `YYYY-MM`, the month of the sheet they were added to; only ADDED ones have it.
    pub added_to_month: Option<String>,
}

/// One stored difference.
struct Stored {
    id: Uuid,
    employee: Uuid,
    date: NaiveDate,
    cause: SheetDifferenceCause,
    status: SheetDifferenceStatus,
    before: Option<SheetDayValue>,
    after: SheetDayValue,
    reason: Option<String>,
    by: Option<Uuid>,
    at: Option<DateTime<Utc>>,
    created: DateTime<Utc>,
    entity: Uuid,
    group: Option<Uuid>,
    sheet: Uuid,
    month: NaiveDate,
    /// The policy of the confirmed sheet, with what his pay group stated then.
    policy: SheetPolicy,
    confirmed_at: DateTime<Utc>,
    added_to: Option<NaiveDate>,
    /// The sheet is still confirmed by the version this difference is measured against.
    in_force: bool,
    /// That version has not been approved by the company's chain (T-0244 S6): the sheet is not confirmed for
    /// pay, so nothing measured against it is settled or reaches a salary.
    in_review: bool,
}

impl Stored {
    /// The confirmed sheet of its day.
    fn of(&self) -> SheetOf {
        SheetOf {
            entity: self.entity,
            group: self.group,
        }
    }

    fn paid(&self) -> Effect {
        self.before
            .as_ref()
            .map_or_else(Effect::default, |before| before.effect(&self.policy))
    }

    /// He gets less than before. A leave costs what its type pays less, which the leave module knows: at the
    /// confirmation for the day as it was, now for the day as it is.
    async fn against(&self, ports: SheetPorts<'_>, tx: &mut TenantTx) -> Result<bool, AppError> {
        let calendar = ports.0;
        let (paid, now) = (self.paid(), self.after.effect(&self.policy));
        // Without a day before, the leave on it was deducted by the leave itself when the run knew it (T-0293); not so where his run was
        // sent without the sheet and did not know the leave (T-0288 S2d).
        let was = if self.before.is_none()
            && now.leave.is_some()
            && self.cause != SheetDifferenceCause::PaidBefore
        {
            self.leave_taken(ports, tx, &now).await?
        } else {
            paid.leave.clone()
        };
        let mut lost = (0, 0);
        if was != now.leave {
            let (employee, date) = (self.employee, self.date);
            if let Some(code) = &was {
                let at = Some(self.confirmed_at);
                lost.0 = calendar.lost_share(tx, employee, date, code, at).await?;
            }
            if let Some(code) = &now.leave {
                lost.1 = calendar.lost_share(tx, employee, date, code, None).await?;
            }
        }
        Ok(now.against(&paid, lost))
    }

    /// The leave that was taken for the day without this difference, by the run of his month or a correction of its payslip: today's while
    /// that run was never locked, none when it was opened again since ([`super::LeaveTaken`]).
    async fn leave_taken(
        &self,
        (calendar, locks): SheetPorts<'_>,
        tx: &mut TenantTx,
        now: &Effect,
    ) -> Result<Option<String>, AppError> {
        let him = [self.employee];
        let taken = locks
            .leave_taken(tx, self.of(), self.month, &him, false)
            .await?;
        let Some(taken) = taken.get(&self.employee) else {
            return Ok(now.leave.clone());
        };
        let at = taken
            .before(self.created, now.leave.as_deref())
            .filter(|_| !taken.reopened);
        let Some(at) = at else {
            return Ok(None);
        };
        let taken = calendar
            .leave_in_force(tx, &him, (self.date, self.date), at)
            .await?;
        let day = self.after.leave_alone(self.date, &taken);
        Ok(day.and_then(|day| day.leave_type_code))
    }
}

/// What [`to_stored`] reads.
macro_rules! select_differences {
    () => {
        "SELECT d.id, d.employee_id, d.work_date, d.cause, d.status, d.day_before, d.day_after, d.reason, \
         d.decided_by_membership_id, d.decided_at, d.created_at, s.legal_entity_id, s.pay_group_id, s.id AS sheet_id, s.month, \
         v.policy, v.switches->(d.employee_id::text) AS switches, v.confirmed_at, t.month AS added_to, \
         s.current_version_id IS NOT DISTINCT FROM d.version_id AS in_force, \
         s.review_pending AND s.current_version_id IS NOT DISTINCT FROM d.version_id AS in_review \
         FROM time_sheet_differences d \
         JOIN time_sheet_versions v ON v.tenant_id = d.tenant_id AND v.id = d.version_id \
         JOIN time_sheets s ON s.tenant_id = v.tenant_id AND s.id = v.sheet_id \
         LEFT JOIN time_sheets t ON t.tenant_id = d.tenant_id AND t.id = d.settled_sheet_id "
    };
}

fn to_stored(row: &sqlx::postgres::PgRow) -> Result<Stored, AppError> {
    let read = || query_failed("decode attendance difference");
    let cause: String = row.try_get("cause").map_err(read())?;
    let status: String = row.try_get("status").map_err(read())?;
    let before: Option<Value> = row.try_get("day_before").map_err(read())?;
    let after: Value = row.try_get("day_after").map_err(read())?;
    let policy: Value = row.try_get("policy").map_err(read())?;
    let own: Option<Value> = row.try_get("switches").map_err(read())?;
    let own: Option<SheetSwitches> = own.map(switches::read).transpose()?;
    let broken = |_: serde_json::Error| AppError::internal();
    let policy: SheetPolicy = serde_json::from_value(policy).map_err(broken)?;
    Ok(Stored {
        id: row.try_get("id").map_err(read())?,
        employee: row.try_get("employee_id").map_err(read())?,
        date: row.try_get("work_date").map_err(read())?,
        cause: SheetDifferenceCause::from_db(&cause).ok_or_else(AppError::internal)?,
        status: SheetDifferenceStatus::from_db(&status).ok_or_else(AppError::internal)?,
        before: before
            .map(serde_json::from_value)
            .transpose()
            .map_err(broken)?,
        after: serde_json::from_value(after).map_err(broken)?,
        reason: row.try_get("reason").map_err(read())?,
        by: row.try_get("decided_by_membership_id").map_err(read())?,
        at: row.try_get("decided_at").map_err(read())?,
        created: row.try_get("created_at").map_err(read())?,
        entity: row.try_get("legal_entity_id").map_err(read())?,
        group: row.try_get("pay_group_id").map_err(read())?,
        sheet: row.try_get("sheet_id").map_err(read())?,
        month: row.try_get("month").map_err(read())?,
        policy: own.unwrap_or_default().over(policy),
        confirmed_at: row.try_get("confirmed_at").map_err(read())?,
        added_to: row.try_get("added_to").map_err(read())?,
        in_force: row.try_get("in_force").map_err(read())?,
        in_review: row.try_get("in_review").map_err(read())?,
    })
}

// --- reading --------------------------------------------------------------------------------------

/// How many differences stand beside the sheet of `scope`, about people in reach.
pub(super) async fn counts(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    grants: &Grants,
    scope: &Scope,
) -> Result<SheetDifferenceCounts, AppError> {
    let rows: Vec<(Uuid, i64, i64, i64)> = sqlx::query_as(
        "SELECT d.employee_id, COUNT(*) FILTER (WHERE d.status = 'PENDING' AND s.month < $3), \
         COUNT(*) FILTER (WHERE d.status = 'PENDING' AND s.month = $3 AND s.pay_group_id IS NOT DISTINCT FROM $4), \
         COUNT(*) FILTER (WHERE d.status = 'ADDED' AND t.month = $3 AND t.pay_group_id IS NOT DISTINCT FROM $4) FROM time_sheet_differences d \
         JOIN time_sheet_versions v ON v.tenant_id = d.tenant_id AND v.id = d.version_id \
         JOIN time_sheets s ON s.tenant_id = v.tenant_id AND s.id = v.sheet_id \
         LEFT JOIN time_sheets t ON t.tenant_id = d.tenant_id AND t.id = d.settled_sheet_id \
         WHERE d.tenant_id = $1 AND s.legal_entity_id = $2 \
           AND (d.status = 'PENDING' OR (d.status = 'ADDED' AND t.month = $3)) GROUP BY d.employee_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(scope.entity)
    .bind(scope.month)
    .bind(scope.group)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("count attendance differences"))?;
    let ids = rows.iter().map(|row| row.0).collect();
    let people = persons(tx, caller, scope.entity, ids).await?;
    let mut counts = SheetDifferenceCounts::default();
    for (employee, earlier, since, added) in rows {
        if people
            .get(&employee)
            .is_some_and(|person| covers(grants, caller, person))
        {
            // What earlier months left is settled from the sheet he stands on now.
            if scope.places.takes(employee) {
                counts.earlier += earlier;
            }
            counts.since_confirmed += since;
            counts.added += added;
        }
    }
    Ok(counts)
}

/// The people behind differences of `entity`.
async fn persons(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    entity: Uuid,
    employees: Vec<Uuid>,
) -> Result<HashMap<Uuid, Person>, AppError> {
    let ids: Vec<Uuid> = employees
        .into_iter()
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let facts = people::directory::employee_facts_of(tx, &ids).await?;
    Ok(people_from(tx, caller, entity, facts)
        .await?
        .into_iter()
        .map(|person| (person.facts.id, person))
        .collect())
}

/// The differences of one legal entity, oldest day first, for the people in reach.
pub async fn differences(
    module: &Attendance,
    caller: &Caller<'_>,
    filter: &DifferenceFilter,
    page: &PageRequest,
) -> Result<SheetDifferencePage, AppError> {
    let month = filter.month.as_deref().map(month_of).transpose()?;
    let added_to = filter
        .added_to_month
        .as_deref()
        .map(|text| parse_month(text).ok_or_else(|| invalid("added_to_month", "INVALID_FORMAT")))
        .transpose()?;
    let after = page.cursor.as_deref().map(parse_cursor).transpose()?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let reach = reading(module, &mut tx, caller).await?;
    let entity = filter.legal_entity_id;
    let known = tenancy::legal_entities::names(&mut tx).await?;
    if !known.iter().any(|(id, _, _)| *id == entity) {
        return Err(AppError::not_found());
    }
    let rows = sqlx::query(concat!(
        select_differences!(),
        "WHERE d.tenant_id = $1 AND s.legal_entity_id = $2 AND d.status = $3 \
           AND ($4::date IS NULL OR s.month = $4) AND ($5::date IS NULL OR t.month = $5) ORDER BY d.work_date, d.id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(entity)
    .bind(filter.status.db_value())
    .bind(month.map(|(first, _)| first))
    .bind(added_to.map(|(first, _)| first))
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list attendance differences"))?;
    let mut rows = rows.iter().map(to_stored).collect::<Result<Vec<_>, _>>()?;
    let ids = rows.iter().map(|row| row.employee).collect();
    let people = persons(&mut tx, caller, entity, ids).await?;
    rows.retain(|row| {
        people
            .get(&row.employee)
            .is_some_and(|person| covers(&reach.on(row.of()), caller, person))
    });
    let total = super::read::count(rows.len());
    if let Some(after) = after {
        rows.retain(|row| (row.date, row.id) > after);
    }
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let more = rows.len() > limit;
    rows.truncate(limit);
    let page = match (more, rows.last()) {
        (true, Some(last)) => PageInfo::more(format!("{}_{}", last.date, last.id))
            .map_err(|_| AppError::internal())?,
        _ => PageInfo::last(),
    };
    let items = wires(module, &mut tx, caller, &rows, &people).await?;
    tx.commit().await?;
    Ok(SheetDifferencePage { items, total, page })
}

/// One difference in any status, for whoever finds it in [`differences`]. 404 for an unknown id and
/// for a person outside the caller's reach.
pub async fn difference(
    module: &Attendance,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<SheetDifference, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let reach = reading(module, &mut tx, caller).await?;
    let (row, person) = in_reach(&mut tx, caller, &reach, id).await?;
    let people = HashMap::from([(row.employee, person)]);
    let item = wires(module, &mut tx, caller, &[row], &people).await?.pop();
    tx.commit().await?;
    item.ok_or_else(AppError::internal)
}

/// Reading beyond oneself, or as the reviewer of a sheet; 403 for anybody else.
async fn reading(
    module: &Attendance,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
) -> Result<Reach, AppError> {
    let found = Reach::of(module, tx, caller, ATTENDANCE_READ).await?;
    let reach = Reach {
        grants: beyond_self(&found.grants),
        reviews: found.reviews,
    };
    if reach.grants.is_empty() && reach.reviews.is_empty() {
        return Err(AccessDenied.into());
    }
    Ok(reach)
}

/// The difference and its person, when `reach` covers him on the sheet of the day; otherwise 404, as for an unknown id.
async fn in_reach(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    reach: &Reach,
    id: Uuid,
) -> Result<(Stored, Person), AppError> {
    let row = load(tx, id).await?.ok_or_else(AppError::not_found)?;
    let person = persons(tx, caller, row.entity, vec![row.employee])
        .await?
        .remove(&row.employee)
        .ok_or_else(AppError::internal)?;
    if covers(&reach.on(row.of()), caller, &person) {
        Ok((row, person))
    } else {
        Err(AppError::not_found())
    }
}

fn parse_cursor(cursor: &str) -> Result<(NaiveDate, Uuid), AppError> {
    cursor
        .split_once('_')
        .and_then(|(date, id)| Some((date.parse().ok()?, Uuid::try_parse(id).ok()?)))
        .ok_or_else(|| invalid("cursor", "INVALID_VALUE"))
}

/// The differences printed beside the sheet of `scope`: the days of this month that changed, and
/// what earlier months added to it. `people` are in reach.
pub(super) async fn of_sheet(
    module: &Attendance,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    grants: &Grants,
    scope: &Scope,
) -> Result<Vec<(SheetDifference, Person)>, AppError> {
    let rows = sqlx::query(concat!(
        select_differences!(),
        "WHERE d.tenant_id = $1 AND s.legal_entity_id = $2 AND d.status <> 'VOID' \
           AND ((s.month = $3 AND s.pay_group_id IS NOT DISTINCT FROM $4) \
                OR (t.month = $3 AND t.pay_group_id IS NOT DISTINCT FROM $4)) ORDER BY d.work_date, d.id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(scope.entity)
    .bind(scope.month)
    .bind(scope.group)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the differences of a sheet"))?;
    let mut rows = rows.iter().map(to_stored).collect::<Result<Vec<_>, _>>()?;
    let ids = rows.iter().map(|row| row.employee).collect();
    let mut people = persons(tx, caller, scope.entity, ids).await?;
    people.retain(|_, person| covers(grants, caller, person));
    rows.retain(|row| people.contains_key(&row.employee));
    let wires = wires(module, tx, caller, &rows, &people).await?;
    Ok(wires
        .into_iter()
        .zip(&rows)
        .filter_map(|(wire, row)| Some((wire, people.get(&row.employee)?.clone())))
        .collect())
}

async fn wires(
    module: &Attendance,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    rows: &[Stored],
    people: &HashMap<Uuid, Person>,
) -> Result<Vec<SheetDifference>, AppError> {
    let users: Vec<Uuid> = rows.iter().filter_map(|row| row.by).collect();
    let names = names_of(tx, &users).await?;
    let mask = mask_of(module, tx, caller, rows).await?;
    let mut targets = Targets::default();
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(person) = people.get(&row.employee) else {
            continue;
        };
        let mut open = Vec::new();
        if matches!(
            row.status,
            SheetDifferenceStatus::Pending | SheetDifferenceStatus::Added
        ) {
            // An ADDED one may go to another of them (T-0231 slice 2).
            open = targets
                .open_months(module, tx, row, person)
                .await?
                .into_iter()
                .filter(|(month, sheet)| sheet.is_some() && Some(*month) != row.added_to)
                .map(|(month, _)| month)
                .collect();
        }
        let against = row.against(module.ports(), tx).await?;
        items.push(wire(row, person, &names, &open, against, &mask));
    }
    Ok(items)
}

/// What `caller` may see of the leave types of the days of `rows`, before and after (T-0247).
async fn mask_of(
    module: &Attendance,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    rows: &[Stored],
) -> Result<LeaveMask, AppError> {
    let leaves = rows
        .iter()
        .flat_map(|row| {
            [row.before.as_ref(), Some(&row.after)]
                .into_iter()
                .flatten()
                .map(|value| (row.employee, value))
        })
        .filter_map(|(employee, value)| Some((employee, value.leave_type_code.clone()?)))
        .collect();
    crate::leave_mask(module.calendar.as_ref(), tx, caller, leaves).await
}

fn wire(
    row: &Stored,
    person: &Person,
    names: &HashMap<Uuid, EmployeeRef>,
    open_months: &[NaiveDate],
    against_employee: bool,
    mask: &LeaveMask,
) -> SheetDifference {
    let after = row.after.masked(row.employee, mask);
    SheetDifference {
        id: row.id,
        legal_entity_id: row.entity,
        pay_group_id: row.group,
        month: month_text(row.month),
        work_date: CivilDate::from_naive(row.date),
        employee: person.name.clone(),
        own_record: person.own,
        cause: row.cause,
        status: row.status,
        before: row
            .before
            .as_ref()
            .map(|before| before.masked(row.employee, mask)),
        facts_key: after.key(),
        after,
        against_employee,
        target_month: open_months
            .first()
            .filter(|_| row.status == SheetDifferenceStatus::Pending)
            .copied()
            .map(month_text),
        open_months: open_months.iter().copied().map(month_text).collect(),
        added_to_month: row.added_to.map(month_text),
        reason: row.reason.clone(),
        decided_by: row.by.and_then(|by| names.get(&by).cloned()),
        decided_at: row.at.map(Timestamp::from_datetime),
        created_at: Timestamp::from_datetime(row.created),
    }
}

/// The later sheets that can still take a difference. What does not depend on the row is read once for a list.
#[derive(Default)]
struct Targets {
    places: HashMap<NaiveDate, SheetPlaces>,
    open: HashMap<SheetKey, bool>,
}

impl Targets {
    /// The later months whose sheet is open and whose pay run was not sent, the earliest first, each with the sheet `person` stands on
    /// in it, of the same legal entity as the difference (None: he stands on none). A month to come counts only when days of it
    /// for his pay group have begun.
    async fn open_months(
        &mut self,
        module: &Attendance,
        tx: &mut TenantTx,
        row: &Stored,
        person: &Person,
    ) -> Result<Vec<(NaiveDate, Option<SheetOf>)>, AppError> {
        let today = module.today();
        let soonest = today.checked_add_months(Months::new(1)).unwrap_or(today);
        let mut open = Vec::new();
        let mut next = row.month.checked_add_months(Months::new(1));
        while let Some(month) = next.filter(|month| *month <= soonest) {
            next = month.checked_add_months(Months::new(1));
            let places = match self.places.entry(month) {
                Entry::Occupied(known) => known.into_mut(),
                Entry::Vacant(free) => {
                    free.insert(module.payroll_locks.sheet_places(tx, month).await?)
                }
            };
            let (sheet, begins) = sheet_in(places, person, row.entity, month);
            if begins > today {
                continue;
            }
            let key = SheetKey {
                of: sheet.unwrap_or_else(|| row.entity.into()),
                month,
            };
            let takes = match self.open.get(&key) {
                Some(known) => *known,
                None => {
                    let takes = takes_differences(module, tx, key).await?;
                    self.open.insert(key, takes);
                    takes
                }
            };
            if takes {
                open.push((month, sheet));
            }
        }
        Ok(open)
    }
}

/// The sheet is open and its pay run was not sent.
async fn takes_differences(
    module: &Attendance,
    tx: &mut TenantTx,
    key: SheetKey,
) -> Result<bool, AppError> {
    let stored = stored_sheet(tx, key.of, key.month).await?;
    if stored.is_some_and(|stored| stored.version.is_some()) {
        return Ok(false);
    }
    let locks = &module.payroll_locks;
    let run = locks.sheet_run_state(tx, key.of, key.month, false).await?;
    Ok(!run.closed())
}

/// The sheet of `entity` he stands on in `month`, or of its pay group that pays him, and the first day that is judged on it.
fn sheet_in(
    places: &SheetPlaces,
    person: &Person,
    entity: Uuid,
    month: NaiveDate,
) -> (Option<SheetOf>, NaiveDate) {
    let employee = person.facts.id;
    let known = person.facts.active || person.facts.end_date.is_some();
    let paid_by = |group: &&GroupSheet| group.people.contains_key(&employee);
    if let Some(group) = places.groups.iter().find(paid_by) {
        let here = known && group.entity == entity;
        return (here.then(|| group.of()), group.from);
    }
    let range = (month, last_day(month));
    let here = known
        && !places.elsewhere.contains(&employee)
        && days_in(&person.facts, &person.history, entity, range).is_some();
    (here.then(|| entity.into()), month)
}

// --- settling -------------------------------------------------------------------------------------

fn conflict(field: &str, detail: &str, message: &str) -> AppError {
    refusal(ErrorCode::Conflict, field, detail, message)
}

/// T-0244 S6: the sheet of the day waits for its approval chain (or was not approved by it and could not be
/// opened). Its numbers are not confirmed for pay, so a difference against them is not settled: if the review
/// ends without an approval, the day counts in the open sheet again and would be paid twice. Checked under
/// the legal entity's lock, which the decision of the chain takes too.
fn in_review() -> AppError {
    conflict(
        "difference_id",
        "IN_REVIEW",
        "The attendance sheet of this day waits for its review. Settle the difference after the sheet is approved.",
    )
}

/// T-0290: his final settlement was sent with it. Asked under the legal entity's lock, which the sending takes too.
fn in_settlement() -> AppError {
    conflict(
        "difference_id",
        "IN_SETTLEMENT",
        "The final settlement of this employee was sent with this difference. Have the settlement returned to draft first.",
    )
}

/// The fields of a decision on a difference with `waiting` overtime minutes, of which HR was offered `offered`;
/// the accepted minutes when there is something to accept.
fn check_fields(
    input: &SheetDifferenceInput,
    waiting: i64,
    offered: i64,
) -> Result<(Option<i64>, Option<&str>), AppError> {
    let reason = check_text(input.reason.as_deref(), 3, 300)
        .map_err(|()| invalid("reason", "INVALID_LENGTH"))?;
    let accepts = input.action == SheetDifferenceAction::Add && waiting > 0;
    let accepted = match input.accepted_minutes {
        None if accepts => return Err(invalid("accepted_minutes", "REQUIRED")),
        Some(minutes) if accepts && (0..=waiting).contains(&minutes) => Some(minutes),
        None => None,
        Some(_) => return Err(invalid("accepted_minutes", "INVALID_VALUE")),
    };
    let other = accepted.is_some_and(|minutes| minutes != offered);
    if reason.is_none() && (other || input.action != SheetDifferenceAction::Add) {
        return Err(invalid("reason", "REQUIRED"));
    }
    Ok((accepted, reason))
}

/// Settles one difference, finally (`time.sheet.manage` covering the person; nobody his own). 404 for
/// an unknown id and for one outside the caller's reach, so the answer never tells which it is.
pub async fn decide_difference(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    difference: Uuid,
    input: &SheetDifferenceInput,
) -> Result<SheetDifference, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let reach = Reach::of(module, &mut tx, caller, SHEET_MANAGE).await?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    // Whoever may not settle it is refused before he holds up the legal entity (d415c-4).
    let (found, _) = in_reach(&mut tx, caller, &reach, difference).await?;
    let entity = found.entity;
    reconcile::lock_entity(&mut tx, entity, true).await?;
    // Again, under the lock: it may have been settled or closed while this call waited.
    let (mut row, person) = in_reach(&mut tx, caller, &reach, difference).await?;
    if person.own && !is_owner(&mut tx, caller).await? {
        return Err(own_record("difference_id"));
    }
    if row.status != SheetDifferenceStatus::Pending {
        return Err(conflict(
            "difference_id",
            "ALREADY_DECIDED",
            "This difference is already settled.",
        ));
    }
    // Reopening closes what waits, so this is a difference left behind by something else (d415b-1).
    if !row.in_force {
        return Err(conflict(
            "difference_id",
            "SHEET_REOPENED",
            "The attendance sheet of this day was opened again, so the day counts there.",
        ));
    }
    if row.in_review {
        return Err(in_review());
    }
    let locks = module.payroll_locks.as_ref();
    if !locks
        .in_settlement(&mut tx, &[difference])
        .await?
        .is_empty()
    {
        return Err(in_settlement());
    }
    if !row.after.key_matches(&input.facts_key) {
        return Err(conflict(
            "facts_key",
            "DAY_CHANGED",
            "This day changed. Read it again before you decide.",
        ));
    }
    let (waiting, offered) = (
        row.after.overtime_waiting_minutes,
        row.after.offered_minutes(),
    );
    let (accepted, reason) = check_fields(input, waiting, offered)?;
    let wanted = match input.salary_month.as_deref() {
        Some(_) if input.action != SheetDifferenceAction::Add => {
            return Err(invalid("salary_month", "NOT_ALLOWED"));
        }
        Some(text) => {
            let month = parse_month(text);
            Some(month.ok_or_else(|| invalid("salary_month", "INVALID_FORMAT"))?)
        }
        None => None,
    };
    row.status = match input.action {
        SheetDifferenceAction::Add => SheetDifferenceStatus::Added,
        SheetDifferenceAction::Ignore => SheetDifferenceStatus::Ignored,
        SheetDifferenceAction::SettleOutside => SheetDifferenceStatus::SettledOutside,
    };
    if input.action == SheetDifferenceAction::Add {
        row.after.accept_overtime(accepted.unwrap_or(0));
    }
    // With the answer on the overtime in it.
    let against = row.against(module.ports(), &mut tx).await?;
    let mut target = None;
    if input.action == SheetDifferenceAction::Add {
        let SheetKey { of, month } = salary_month(
            module,
            &mut tx,
            &row,
            &person,
            against,
            wanted.map(|(first, _)| first),
        )
        .await?;
        row.added_to = Some(month);
        target = Some(ensure_sheet(&mut tx, of, month).await?);
    }
    let by = caller.principal.membership_id;
    let after = serde_json::to_value(&row.after).map_err(|_| AppError::internal())?;
    let at: DateTime<Utc> = sqlx::query_scalar(
        "UPDATE time_sheet_differences SET status = $3, settled_sheet_id = $4, reason = $5, day_after = $6, \
         decided_by_membership_id = $7, decided_at = now() WHERE tenant_id = $1 AND id = $2 RETURNING decided_at",
    )
    .bind(tenant)
    .bind(difference)
    .bind(row.status.db_value())
    .bind(target)
    .bind(reason)
    .bind(after)
    .bind(by)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("settle attendance difference"))?;
    row.reason = reason.map(str::to_owned);
    row.by = Some(by);
    row.at = Some(at);
    record(
        &mut tx,
        caller,
        meta,
        DIFFERENCE_DECIDE,
        ("time_sheet_difference", difference),
        (
            None,
            Some(json!({
                "sheet_id": row.sheet, "employee_id": row.employee, "work_date": row.date,
                "status": row.status.db_value(), "accepted_minutes": accepted, "added_to_sheet_id": target,
            })),
        ),
    )
    .await?;
    // The employee is told when the pay run that takes it is locked (`payroll::attendance_difference`): until
    // then the salary can still be calculated without it.
    let names = names_of(&mut tx, &[by]).await?;
    let mask = mask_of(module, &mut tx, caller, std::slice::from_ref(&row)).await?;
    tx.commit().await?;
    Ok(wire(&row, &person, &names, &[], against, &mask))
}

/// The sheet whose salary takes the difference, its pay run held; or the reason why there is none.
/// `wanted` = the month HR chose, else the earliest open one.
async fn salary_month(
    module: &Attendance,
    tx: &mut TenantTx,
    row: &Stored,
    person: &Person,
    against: bool,
    wanted: Option<NaiveDate>,
) -> Result<SheetKey, AppError> {
    let recovery = tenancy::settings::sheet_policy(tx)
        .await?
        .difference_recovery;
    if recovery == SheetDifferenceRecovery::Off && against {
        return Err(conflict(
            "action",
            "RECOVERY_OFF",
            "Your company does not take back attendance differences.",
        ));
    }
    let no_open_sheet = || {
        conflict(
            "action",
            "NO_OPEN_SHEET",
            "No later month has an open attendance sheet.",
        )
    };
    let not_open = || {
        conflict(
            "salary_month",
            "MONTH_NOT_OPEN",
            "The salary of this month cannot take the difference any more.",
        )
    };
    let open = Targets::default()
        .open_months(module, tx, row, person)
        .await?;
    let (month, sheet) = match wanted {
        Some(wanted) => *open
            .iter()
            .find(|(m, _)| *m == wanted)
            .ok_or_else(not_open)?,
        None => *open.first().ok_or_else(no_open_sheet)?,
    };
    let of = sheet.ok_or_else(|| {
        conflict(
            "action",
            "NOT_ON_SHEET",
            "This employee is not on the sheet of the next salary.",
        )
    });
    // Held from here on; it may have been sent since it was read.
    let run = module
        .payroll_locks
        .sheet_run_state(tx, sheet.unwrap_or_else(|| row.entity.into()), month, true)
        .await
        .map_err(|mut error| {
            // PAYROLL_BUSY of the port names the month; here the caller chose an action.
            for detail in &mut error.details {
                detail.field = "action".to_owned();
            }
            error
        })?;
    if run.closed() {
        return Err(not_open());
    }
    Ok(SheetKey { of: of?, month })
}

// --- moving an added one (T-0231 slice 2) -----------------------------------------------------------

/// Where an ADDED difference goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Move<'a> {
    /// To the salary of the month that starts on this day.
    To(NaiveDate),
    /// Settled outside payroll, with this reason.
    Outside(&'a str),
}

/// The fields of a move, checked before anything is read: where it goes, and the first day of the month the person saw.
fn check_move(input: &SheetDifferenceMoveInput) -> Result<(Move<'_>, NaiveDate), AppError> {
    let month = |field: &str, text: &str| {
        parse_month(text)
            .map(|(first, _)| first)
            .ok_or_else(|| invalid(field, "INVALID_FORMAT"))
    };
    let expected = month("expected_month", &input.expected_month)?;
    let reason = check_text(input.reason.as_deref(), 3, 300)
        .map_err(|()| invalid("reason", "INVALID_LENGTH"))?;
    let wanted = match (input.salary_month.as_deref(), input.settled_outside) {
        (Some(_), true) => return Err(invalid("salary_month", "NOT_ALLOWED")),
        (None, false) => return Err(invalid("salary_month", "REQUIRED")),
        (Some(_), false) if reason.is_some() => return Err(invalid("reason", "NOT_ALLOWED")),
        (Some(text), false) => Move::To(month("salary_month", text)?),
        (None, true) => Move::Outside(reason.ok_or_else(|| invalid("reason", "REQUIRED"))?),
    };
    if wanted == Move::To(expected) {
        return Err(invalid("salary_month", "SAME_MONTH"));
    }
    Ok((wanted, expected))
}

/// Moves an ADDED difference to another salary, or marks it settled outside payroll (`time.sheet.manage` covering the
/// person; nobody his own, the account owner may). The decision itself stays: who, when, the day, the accepted overtime.
/// 404 for an unknown id and for one outside the caller's reach. 409 `difference_id` NOT_ADDED, ALREADY_PAID (a locked
/// payslip settled it), IN_SETTLEMENT (his final settlement was sent with it), IN_RUN (a payslip of a run that is not locked holds it: delete or calculate that run first);
/// 409 `expected_month` STALE_VERSION; 409 `salary_month` MONTH_NOT_OPEN, RECOVERY_OFF, NOT_ON_SHEET, PAYROLL_BUSY.
/// One transaction under the lock of the legal entity, with every pay run of the legal entity from the earlier of both
/// months on held. Audited without the reason; the employee is told when the run that takes it is locked, as before.
pub async fn move_difference(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    difference: Uuid,
    input: &SheetDifferenceMoveInput,
) -> Result<SheetDifference, AppError> {
    let (wanted, expected) = check_move(input)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let reach = Reach::of(module, &mut tx, caller, SHEET_MANAGE).await?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let (found, _) = in_reach(&mut tx, caller, &reach, difference).await?;
    let entity = found.entity;
    reconcile::lock_entity(&mut tx, entity, true).await?;
    // Again, under the lock: somebody may have moved it while this call waited.
    let (row, person) = in_reach(&mut tx, caller, &reach, difference).await?;
    if person.own && !is_owner(&mut tx, caller).await? {
        return Err(own_record("difference_id"));
    }
    // Cannot be met after `decide_difference` refuses it; kept so that no path settles such a day.
    if row.in_review {
        return Err(in_review());
    }
    let added_to = row
        .added_to
        .filter(|_| row.status == SheetDifferenceStatus::Added);
    let Some(from) = added_to else {
        return Err(conflict(
            "difference_id",
            "NOT_ADDED",
            "Only a difference that was added to a salary can be moved.",
        ));
    };
    if from != expected {
        return Err(conflict(
            "expected_month",
            "STALE_VERSION",
            "This difference was moved since you read it. Read it again.",
        ));
    }
    let earliest = match wanted {
        Move::To(month) => month.min(from),
        Move::Outside(_) => from,
    };
    let holder = module
        .payroll_locks
        .difference_holder(&mut tx, entity, earliest, row.employee, difference)
        .await?;
    match holder {
        DifferenceHolder::Free => {}
        DifferenceHolder::Paid => {
            return Err(conflict(
                "difference_id",
                "ALREADY_PAID",
                "A locked salary has paid or taken this difference already.",
            ));
        }
        DifferenceHolder::InRun => {
            return Err(conflict(
                "difference_id",
                "IN_RUN",
                "A payroll run holds this difference. Delete or calculate that run first.",
            ));
        }
        DifferenceHolder::InSettlement => return Err(in_settlement()),
    }
    let (status, target, to_month, reason) = match wanted {
        Move::To(month) => {
            let against = row.against(module.ports(), &mut tx).await?;
            let found = salary_month(module, &mut tx, &row, &person, against, Some(month))
                .await
                .map_err(|mut error| {
                    // `action` is a field of the decision; here the person chose a month.
                    for detail in &mut error.details {
                        if detail.field == "action" {
                            detail.field = "salary_month".to_owned();
                        }
                    }
                    error
                })?;
            let SheetKey { of, month } = found;
            let sheet = ensure_sheet(&mut tx, of, month).await?;
            let reason = row.reason.clone();
            (
                SheetDifferenceStatus::Added,
                Some(sheet),
                Some(month),
                reason,
            )
        }
        Move::Outside(reason) => (
            SheetDifferenceStatus::SettledOutside,
            None,
            None,
            Some(reason.to_owned()),
        ),
    };
    sqlx::query(
        "UPDATE time_sheet_differences SET status = $3, settled_sheet_id = $4, reason = $5 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(difference)
    .bind(status.db_value())
    .bind(target)
    .bind(reason)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("move attendance difference"))?;
    record(
        &mut tx,
        caller,
        meta,
        DIFFERENCE_MOVE,
        ("time_sheet_difference", difference),
        (
            Some(json!({
                "sheet_id": row.sheet, "employee_id": row.employee, "work_date": row.date,
                "status": row.status.db_value(), "salary_month": month_text(from),
            })),
            Some(json!({
                "status": status.db_value(), "salary_month": to_month.map(month_text),
                "added_to_sheet_id": target,
            })),
        ),
    )
    .await?;
    let moved = load(&mut tx, difference)
        .await?
        .ok_or_else(AppError::internal)?;
    let people = HashMap::from([(moved.employee, person)]);
    let item = wires(module, &mut tx, caller, &[moved], &people)
        .await?
        .pop();
    tx.commit().await?;
    item.ok_or_else(AppError::internal)
}

async fn load(tx: &mut TenantTx, difference: Uuid) -> Result<Option<Stored>, AppError> {
    let row = sqlx::query(concat!(
        select_differences!(),
        "WHERE d.tenant_id = $1 AND d.id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(difference)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read attendance difference"))?;
    row.as_ref().map(to_stored).transpose()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(
        action: SheetDifferenceAction,
        accepted_minutes: Option<i64>,
        reason: Option<&str>,
    ) -> SheetDifferenceInput {
        SheetDifferenceInput {
            action,
            accepted_minutes,
            reason: reason.map(str::to_owned),
            facts_key: String::new(),
            salary_month: None,
        }
    }

    #[test]
    fn minutes_and_reasons_follow_the_action() {
        use SheetDifferenceAction::{Add, Ignore, SettleOutside};
        let check = |action, minutes, reason, waiting| {
            check_fields(&input(action, minutes, reason), waiting, waiting)
                .map(|(accepted, _)| accepted)
                .map_err(|error| {
                    let detail = &error.details[0];
                    format!("{} {}", detail.field, detail.code)
                })
        };
        let refused = |text: &str| Err(text.to_owned());
        assert_eq!(check(Add, None, None, 0), Ok(None));
        assert_eq!(
            check(Add, Some(5), None, 0),
            refused("accepted_minutes INVALID_VALUE")
        );
        assert_eq!(
            check(Add, None, None, 60),
            refused("accepted_minutes REQUIRED")
        );
        assert_eq!(check(Add, Some(60), None, 60), Ok(Some(60)));
        assert_eq!(check(Add, Some(0), None, 60), refused("reason REQUIRED"));
        assert_eq!(check(Add, Some(0), Some("not asked"), 60), Ok(Some(0)));
        assert_eq!(
            check(Add, Some(61), None, 60),
            refused("accepted_minutes INVALID_VALUE")
        );
        for action in [Ignore, SettleOutside] {
            assert_eq!(check(action, None, None, 60), refused("reason REQUIRED"));
            assert_eq!(check(action, None, Some("why"), 60), Ok(None));
            assert_eq!(
                check(action, Some(1), Some("why"), 60),
                refused("accepted_minutes INVALID_VALUE")
            );
        }
        assert_eq!(
            check(Ignore, None, Some("ab"), 0),
            refused("reason INVALID_LENGTH")
        );
    }

    #[test]
    fn a_move_goes_to_one_month_or_outside_with_a_reason() {
        let moving = |salary_month: Option<&str>, outside: bool, reason: Option<&str>| {
            let input = SheetDifferenceMoveInput {
                salary_month: salary_month.map(str::to_owned),
                settled_outside: outside,
                reason: reason.map(str::to_owned),
                expected_month: "2026-12".to_owned(),
            };
            check_move(&input)
                .map(|(wanted, expected)| format!("{wanted:?} {expected}"))
                .map_err(|error| {
                    let detail = &error.details[0];
                    format!("{} {}", detail.field, detail.code)
                })
        };
        let refused = |text: &str| Err(text.to_owned());
        assert_eq!(
            moving(Some("2027-01"), false, None),
            Ok("To(2027-01-01) 2026-12-01".to_owned())
        );
        assert_eq!(
            moving(None, true, Some(" paid in the settlement ")),
            Ok("Outside(\"paid in the settlement\") 2026-12-01".to_owned())
        );
        assert_eq!(moving(None, false, None), refused("salary_month REQUIRED"));
        assert_eq!(
            moving(Some("2027-01"), true, Some("why")),
            refused("salary_month NOT_ALLOWED")
        );
        assert_eq!(
            moving(Some("2027-01"), false, Some("why")),
            refused("reason NOT_ALLOWED")
        );
        assert_eq!(moving(None, true, None), refused("reason REQUIRED"));
        assert_eq!(
            moving(None, true, Some("ab")),
            refused("reason INVALID_LENGTH")
        );
        assert_eq!(
            moving(Some("2026-12"), false, None),
            refused("salary_month SAME_MONTH")
        );
        assert_eq!(
            moving(Some("2027"), false, None),
            refused("salary_month INVALID_FORMAT")
        );
    }

    #[test]
    fn the_cursor_is_a_day_and_an_id() {
        let id = Uuid::from_u128(7);
        let date = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        assert_eq!(parse_cursor(&format!("{date}_{id}")).unwrap(), (date, id));
        for broken in ["", "2026-11-08", "2026-11-08_x", "x_1"] {
            assert!(parse_cursor(broken).is_err(), "{broken}");
        }
    }
}
