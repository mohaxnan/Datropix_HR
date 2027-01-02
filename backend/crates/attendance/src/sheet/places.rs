//! On which sheet a day of a person stands (T-0288 S2, migration 0163).
//!
//! - A pay group that counts other days than the calendar month has a sheet of its own for the month: the people it pays, each
//!   with the days its run counts for him. Everybody else stands on the sheet of his legal entity with the days of the month it
//!   employed him, as before.
//! - Somebody who came from such a group to one without brings the days nobody counted yet: they stand on the sheet of his
//!   legal entity, before its month ([`SheetPlaces::early`]).
//! - Who stands where on an OPEN sheet is asked of payroll ([`crate::PayrollLocks::sheet_places`]): it counts the days, and there is no
//!   second rule here. A CONFIRMED sheet keeps it (`time_sheet_people`), so a confirmed day never changes its sheet, whatever the group
//!   chooses later.
//! - A day that is confirmed on another sheet already is left out of an open one.
//! - Somebody recorded after the sheet of his pay group was confirmed stands on no other sheet: his run says he was left out, and the
//!   sheet of the group is opened and confirmed again to count him (q1096-3).

use std::collections::{HashMap, HashSet};

use chrono::{Datelike, Months, NaiveDate};
use db::TenantTx;
use kernel::AppError;
use people::directory::EmployeeFacts;
use people::entities::EntityHistory;
use uuid::Uuid;

use super::{Person, Stored, Version, days_in, last_day, stored_sheet};
use crate::{PayrollLocks, query_failed};

type Span = (NaiveDate, NaiveDate);

/// Whose sheet: a legal entity, or one of its pay groups that has a sheet of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SheetOf {
    pub entity: Uuid,
    pub group: Option<Uuid>,
}

impl From<Uuid> for SheetOf {
    fn from(entity: Uuid) -> Self {
        SheetOf {
            entity,
            group: None,
        }
    }
}

/// One sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SheetKey {
    pub of: SheetOf,
    /// The first day of its month: the month whose salary it is for.
    pub month: NaiveDate,
}

impl SheetKey {
    pub fn of_entity(entity: Uuid, month: NaiveDate) -> Self {
        SheetKey {
            of: entity.into(),
            month,
        }
    }
}

/// The sheet of a pay group for one month.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupSheet {
    pub group: Uuid,
    pub entity: Uuid,
    pub name_ar: String,
    pub name_en: Option<String>,
    /// The days the group counts.
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// The people it pays, each with his own days; who has none in it is missing.
    pub people: HashMap<Uuid, Span>,
}

impl GroupSheet {
    pub fn of(&self) -> SheetOf {
        SheetOf {
            entity: self.entity,
            group: Some(self.group),
        }
    }
}

/// Who does not simply stand on the sheet of his legal entity with the days of one month.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SheetPlaces {
    pub groups: Vec<GroupSheet>,
    /// Everybody such a group pays this month, also who has no day in its window: his days stand on its next sheet.
    pub elsewhere: HashSet<Uuid>,
    /// The first day of somebody on the sheet of his legal entity (by the legal entity), when it is before the month.
    pub early: HashMap<Uuid, (Uuid, NaiveDate)>,
}

/// Who stands on ONE sheet, and with which days.
#[derive(Debug, Clone, Default)]
pub(super) struct Places {
    /// The sheet of a pay group: these people with these days and nobody else.
    only: Option<HashMap<Uuid, Span>>,
    /// Stand on the sheet of a pay group this month.
    elsewhere: HashSet<Uuid>,
    /// The first day that stands here, when it is not simply that of the month: one before it, or (on a confirmed sheet) a later one
    /// because the days before stand on another sheet.
    early: HashMap<Uuid, NaiveDate>,
    /// Days of another confirmed sheet: those it stored, and those of people it has no day of (`time_sheet_people`).
    taken: HashSet<(Uuid, NaiveDate)>,
}

impl Places {
    /// The days of an open sheet.
    pub(super) async fn now(
        locks: &dyn PayrollLocks,
        tx: &mut TenantTx,
        of: SheetOf,
        month: NaiveDate,
    ) -> Result<(Places, Option<GroupSheet>), AppError> {
        let all = locks.sheet_places(tx, month).await?;
        let mut places = Places::default();
        if all == SheetPlaces::default() && of.group.is_none() {
            return Ok((places, None));
        }
        let mut own = None;
        if of.group.is_some() {
            own = all.groups.into_iter().find(|one| one.of() == of);
            let people = own.as_ref().map(|group| group.people.clone());
            places.only = Some(people.unwrap_or_default());
        } else {
            // Also whoever was recorded after the sheet of his group was confirmed: no run of his would read his days here (q1096-3).
            places.elsewhere = all.elsewhere;
        }
        places.early = all
            .early
            .into_iter()
            .filter(|(_, (entity, _))| *entity == of.entity && of.group.is_none())
            .map(|(employee, (_, first))| (employee, first))
            .collect();
        places.taken = taken(tx, of, month).await?;
        Ok((places, own))
    }

    /// The days a version was confirmed with.
    pub(super) async fn kept(
        tx: &mut TenantTx,
        stored: &Stored,
        version: &Version,
    ) -> Result<Places, AppError> {
        let rows: Vec<(Uuid, Option<NaiveDate>, Option<NaiveDate>)> = sqlx::query_as(
            "SELECT employee_id, first_day, last_day FROM time_sheet_people WHERE tenant_id = $1 AND version_id = $2",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(version.id)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("read where people stand on a confirmed sheet"))?;
        let mut places = Places::default();
        if stored.group.is_some() {
            places.only = Some(HashMap::new());
        }
        for (employee, first, last) in rows {
            match (first.zip(last), places.only.as_mut()) {
                (Some(days), Some(only)) => {
                    only.insert(employee, days);
                }
                (Some((first, _)), None) => {
                    places.early.insert(employee, first);
                }
                (None, _) => {
                    places.elsewhere.insert(employee);
                }
            }
        }
        Ok(places)
    }

    /// The first day of anybody, when it is before `month`.
    pub(super) fn first(&self, month: NaiveDate) -> Option<NaiveDate> {
        let own = self.only.iter().flat_map(|only| only.values());
        let days = own
            .map(|(first, _)| *first)
            .chain(self.early.values().copied());
        days.min().filter(|first| *first < month)
    }

    /// The day `date` of `employee` stands on this sheet.
    pub(super) fn here(
        &self,
        (entity, month): (Uuid, NaiveDate),
        employee: Uuid,
        history: &EntityHistory,
        date: NaiveDate,
    ) -> bool {
        if self.taken.contains(&(employee, date)) {
            return false;
        }
        match &self.only {
            Some(only) => only
                .get(&employee)
                .is_some_and(|(first, last)| (*first..=*last).contains(&date)),
            None if self.elsewhere.contains(&employee) || date > last_day(month) => false,
            None if date < month => self
                .early
                .get(&employee)
                .is_some_and(|first| *first <= date),
            None => {
                let begun = self.early.get(&employee).is_none_or(|first| *first <= date);
                begun && history.on(date) == entity
            }
        }
    }

    /// The first and the last day of him on this sheet up to `to`.
    pub(super) fn days(
        &self,
        (entity, month): (Uuid, NaiveDate),
        facts: &EmployeeFacts,
        history: &EntityHistory,
        to: NaiveDate,
    ) -> Option<Span> {
        if let Some(only) = &self.only {
            let (first, last) = only.get(&facts.id).copied()?;
            let last = facts.end_date.map_or(last, |end| end.min(last)).min(to);
            let first = first.max(facts.hire_date);
            return (first <= last).then_some((first, last));
        }
        if self.elsewhere.contains(&facts.id) {
            return None;
        }
        let first = self.early.get(&facts.id).copied();
        let in_month = days_in(
            facts,
            history,
            entity,
            (first.map_or(month, |first| first.max(month)), to),
        );
        let early = first.and_then(|first| {
            let first = first.max(facts.hire_date);
            let before = month.pred_opt().unwrap_or(month).min(to);
            let last = facts.end_date.map_or(before, |end| end.min(before));
            (first <= last).then_some((first, last))
        });
        match (early, in_month) {
            (Some((first, _)), Some((_, last))) => Some((first, last)),
            (one, other) => one.or(other),
        }
    }

    /// He has a day of `from..=to` on this sheet.
    pub(super) fn any(
        &self,
        sheet: (Uuid, NaiveDate),
        employee: Uuid,
        history: &EntityHistory,
        (from, to): Span,
    ) -> bool {
        let (_, month) = sheet;
        let from = from.max(self.first(month).unwrap_or(month));
        from.iter_days()
            .take_while(|day| *day <= to)
            .any(|day| self.here(sheet, employee, history, day))
    }

    /// The sheet of the pay group: everybody on it. None on the sheet of a legal entity.
    pub(super) fn of_group(&self) -> Option<Vec<Uuid>> {
        let only = self.only.as_ref()?;
        Some(only.keys().copied().collect())
    }

    /// Whoever stands on the sheet of a pay group this month; nobody when this is one.
    pub(super) fn not_here(&self) -> Vec<Uuid> {
        self.elsewhere.iter().copied().collect()
    }

    /// The sheet that says what is to be settled about him: the one of the group that pays him, else the one of his legal entity.
    pub(super) fn takes(&self, employee: Uuid) -> bool {
        match &self.only {
            Some(only) => only.contains_key(&employee),
            None => !self.elsewhere.contains(&employee),
        }
    }

    /// Writes the places of `people`, everybody on the sheet, beside `version`, in the transaction that confirms it. `silent` = without a
    /// confirmed day on it: left out, or anybody on a sheet without effect.
    pub(super) async fn keep(
        &self,
        tx: &mut TenantTx,
        (entity, month): (Uuid, NaiveDate),
        version: Uuid,
        people: &[Person],
        silent: impl Fn(Uuid) -> bool,
    ) -> Result<(), AppError> {
        let end = last_day(month);
        // A day of another confirmed sheet is not his here: when that one is opened again, it must find it. The days of a sheet follow
        // each other, so two sheets of one person meet at an end and one span is enough (q0163-8).
        let own = |employee: Uuid, (first, last): Span| {
            let days: Vec<NaiveDate> = first
                .iter_days()
                .take_while(|day| *day <= last)
                .filter(|day| !self.taken.contains(&(employee, *day)))
                .collect();
            days.first().copied().zip(days.last().copied())
        };
        let mut employees = Vec::new();
        let mut first_days: Vec<Option<NaiveDate>> = Vec::new();
        let mut last_days: Vec<Option<NaiveDate>> = Vec::new();
        let mut add = |employee: Uuid, days: Option<Span>| {
            employees.push(employee);
            first_days.push(days.map(|(first, _)| first));
            last_days.push(days.map(|(_, last)| last));
        };
        match &self.only {
            Some(only) => only
                .iter()
                .for_each(|(employee, days)| add(*employee, own(*employee, *days))),
            None => {
                self.elsewhere
                    .iter()
                    .for_each(|employee| add(*employee, None));
                for one in people {
                    let employee = one.facts.id;
                    let days = self.days((entity, month), &one.facts, &one.history, end);
                    let here = days.and_then(|days| own(employee, days));
                    // Only his hire date is later than the month: when it is corrected, the new days stand here too (q1096-8).
                    let joined = days.is_some_and(|(first, _)| first == one.facts.hire_date);
                    let whole = here == days && joined && !self.early.contains_key(&employee);
                    // Everybody whose days are not simply those of the month, without one that stands elsewhere (q1096-2).
                    if here != days || self.early.contains_key(&employee) || silent(employee) {
                        add(
                            employee,
                            here.map(|(first, last)| {
                                (if whole { first.min(month) } else { first }, last)
                            }),
                        );
                    }
                }
            }
        }
        if employees.is_empty() {
            return Ok(());
        }
        sqlx::query(
            "INSERT INTO time_sheet_people (tenant_id, version_id, employee_id, first_day, last_day) \
             SELECT $1, $2, one.employee, one.first_day, one.last_day \
             FROM UNNEST($3::uuid[], $4::date[], $5::date[]) AS one(employee, first_day, last_day)",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(version)
        .bind(employees)
        .bind(first_days)
        .bind(last_days)
        .execute(&mut **tx)
        .await
        .map(|_| ())
        .map_err(query_failed("store where people stand on a confirmed sheet"))
    }
}

/// The sheet of the day `date` of `employee`: the one it is confirmed on, else the one it stands on now.
pub(super) async fn of_day(
    locks: &dyn PayrollLocks,
    tx: &mut TenantTx,
    employee: Uuid,
    history: &EntityHistory,
    date: NaiveDate,
) -> Result<SheetKey, AppError> {
    let month = date.with_day(1).unwrap_or(date);
    let next = month.checked_add_months(Months::new(1)).unwrap_or(month);
    let confirmed: Option<(Uuid, Option<Uuid>, NaiveDate)> = sqlx::query_as(
        "SELECT s.legal_entity_id, s.pay_group_id, s.month FROM time_sheets s \
         JOIN time_sheet_days d ON d.tenant_id = s.tenant_id AND d.version_id = s.current_version_id \
         WHERE s.tenant_id = $1 AND s.month IN ($2, $3) AND d.employee_id = $4 AND d.work_date = $5 LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(month)
    .bind(next)
    .bind(employee)
    .bind(date)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the sheet of a confirmed day"))?;
    let confirmed = match confirmed {
        Some(found) => Some(found),
        None => without_days(tx, (month, next), employee, date).await?,
    };
    if let Some((entity, group, month)) = confirmed {
        return Ok(SheetKey {
            of: SheetOf { entity, group },
            month,
        });
    }
    for month in [month, next] {
        let all = locks.sheet_places(tx, month).await?;
        for group in &all.groups {
            let his = group.people.get(&employee);
            if his.is_some_and(|(first, last)| (*first..=*last).contains(&date)) {
                return Ok(SheetKey {
                    of: group.of(),
                    month,
                });
            }
        }
        if let Some((entity, first)) = all.early.get(&employee)
            && *first <= date
            && date < month
        {
            return Ok(SheetKey::of_entity(*entity, month));
        }
    }
    Ok(SheetKey::of_entity(history.on(date), month))
}

/// The days of `month` of `employee` on a sheet that waits for its approval: nobody confirmed them yet, and no other sheet shows them, also
/// when he has left the pay group of that one (q1113-10).
pub(super) async fn under_review(
    tx: &mut TenantTx,
    employee: Uuid,
    month: NaiveDate,
) -> Result<Vec<NaiveDate>, AppError> {
    sqlx::query_scalar(
        "SELECT d.work_date FROM time_sheets s \
         JOIN time_sheet_days d ON d.tenant_id = s.tenant_id AND d.version_id = s.current_version_id \
         WHERE s.tenant_id = $1 AND s.review_pending AND d.employee_id = $2 AND d.work_date BETWEEN $3 AND $4 \
         UNION SELECT day::date FROM time_sheets s \
         JOIN time_sheet_people p ON p.tenant_id = s.tenant_id AND p.version_id = s.current_version_id \
         CROSS JOIN LATERAL generate_series(GREATEST(p.first_day, $3), LEAST(p.last_day, $4), interval '1 day') AS day \
         WHERE s.tenant_id = $1 AND s.review_pending AND p.employee_id = $2 AND p.first_day IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(month)
    .bind(last_day(month))
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the days of a person on sheets under review"))
}

/// The days of `month` after the closing day of a confirmed sheet of a legal entity that knows `employee`, once they were judged: they are
/// not stored in its version, and nobody has to look at them again, whichever sheet he belongs to since (q1113-11). With each the legal
/// entity: the days of another one that employed him then were not judged there (q1127-2).
pub(super) async fn judged_later(
    tx: &mut TenantTx,
    employee: Uuid,
    month: NaiveDate,
) -> Result<Vec<(Uuid, NaiveDate)>, AppError> {
    sqlx::query_as(
        "SELECT s.legal_entity_id, day::date FROM time_sheets s \
         JOIN time_sheet_versions v ON v.tenant_id = s.tenant_id AND v.id = s.current_version_id \
         CROSS JOIN LATERAL generate_series(v.closed_through + 1, $4::date, interval '1 day') AS day \
         WHERE s.tenant_id = $1 AND s.month = $2 AND s.pay_group_id IS NULL AND NOT s.review_pending \
           AND s.later_days_version_id = s.current_version_id AND ( \
             EXISTS (SELECT 1 FROM time_sheet_days d WHERE d.tenant_id = $1 AND d.version_id = v.id AND d.employee_id = $3) \
             OR EXISTS (SELECT 1 FROM time_sheet_people p WHERE p.tenant_id = $1 AND p.version_id = v.id AND p.employee_id = $3 \
                          AND p.first_day IS NOT NULL))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(month)
    .bind(employee)
    .bind(last_day(month))
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the days judged after the closing day"))
}

async fn has_no_version(
    tx: &mut TenantTx,
    of: SheetOf,
    month: NaiveDate,
) -> Result<bool, AppError> {
    let stored = stored_sheet(tx, of, month).await?;
    Ok(stored.is_none_or(|stored| stored.version.is_none()))
}

/// The days of `month` of `employee` that stand on no sheet, confirmed or open. A pay group with a cut-off day begins with its first
/// run, on the first of a month: what its days leave out before that run is on none, and he is not on the sheet of his legal entity.
pub(super) async fn on_no_sheet(
    locks: &dyn PayrollLocks,
    tx: &mut TenantTx,
    employee: Uuid,
    month: NaiveDate,
) -> Result<Vec<NaiveDate>, AppError> {
    let here = locks.sheet_places(tx, month).await?;
    if !here.elsewhere.contains(&employee) {
        return Ok(Vec::new());
    }
    let next = month.checked_add_months(Months::new(1)).unwrap_or(month);
    let later = locks.sheet_places(tx, next).await?;
    let mut stands: Vec<Span> = Vec::new();
    // What payroll says holds for an open sheet only. One with a version shows what it was confirmed with, read below, whatever days
    // the group counts since; one that waits for its approval is read by [`under_review`].
    for (places, of) in [(&here, month), (&later, next)] {
        for group in &places.groups {
            if let Some(days) = group.people.get(&employee)
                && has_no_version(tx, group.of(), of).await?
            {
                stands.push(*days);
            }
        }
    }
    if let Some((entity, first)) = later.early.get(&employee)
        && has_no_version(tx, (*entity).into(), next).await?
    {
        stands.push((*first, last_day(month)));
    }
    let confirmed: Vec<Span> = sqlx::query_as(
        "SELECT d.work_date, d.work_date FROM time_sheets s \
         JOIN time_sheet_days d ON d.tenant_id = s.tenant_id AND d.version_id = s.current_version_id \
         WHERE s.tenant_id = $1 AND s.month IN ($2, $3) AND NOT s.review_pending AND d.employee_id = $4 \
         UNION SELECT p.first_day, p.last_day FROM time_sheets s \
         JOIN time_sheet_people p ON p.tenant_id = s.tenant_id AND p.version_id = s.current_version_id \
         WHERE s.tenant_id = $1 AND s.month IN ($2, $3) AND NOT s.review_pending AND p.employee_id = $4 AND p.first_day IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(month)
    .bind(next)
    .bind(employee)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the confirmed days of a person"))?;
    stands.extend(confirmed);
    let free = |day: &NaiveDate| {
        !stands
            .iter()
            .any(|(first, last)| (*first..=*last).contains(day))
    };
    let end = last_day(month);
    Ok(month
        .iter_days()
        .take_while(|day| *day <= end)
        .filter(free)
        .collect())
}

/// The confirmed sheet of `month` or `next` on which the day stands although it stored none: it left him out, or has no effect.
async fn without_days(
    tx: &mut TenantTx,
    (month, next): (NaiveDate, NaiveDate),
    employee: Uuid,
    date: NaiveDate,
) -> Result<Option<(Uuid, Option<Uuid>, NaiveDate)>, AppError> {
    sqlx::query_as(
        "SELECT s.legal_entity_id, s.pay_group_id, s.month FROM time_sheets s \
         JOIN time_sheet_people p ON p.tenant_id = s.tenant_id AND p.version_id = s.current_version_id \
         WHERE s.tenant_id = $1 AND s.month IN ($2, $3) AND p.employee_id = $4 AND $5 BETWEEN p.first_day AND p.last_day \
         ORDER BY s.month LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(month)
    .bind(next)
    .bind(employee)
    .bind(date)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the sheet of a day without numbers"))
}

/// The days that stand confirmed on another sheet than the one of `of` and `month`, of the months a day of it can also be in.
async fn taken(
    tx: &mut TenantTx,
    of: SheetOf,
    month: NaiveDate,
) -> Result<HashSet<(Uuid, NaiveDate)>, AppError> {
    let before = month.checked_sub_months(Months::new(1)).unwrap_or(month);
    let after = month.checked_add_months(Months::new(1)).unwrap_or(month);
    let rows: Vec<(Uuid, NaiveDate)> = sqlx::query_as(
        "SELECT d.employee_id, d.work_date FROM time_sheets s \
         JOIN time_sheet_days d ON d.tenant_id = s.tenant_id AND d.version_id = s.current_version_id \
         WHERE s.tenant_id = $1 AND s.month BETWEEN $2 AND $3 AND d.work_date BETWEEN $2 AND $4 \
           AND NOT (s.legal_entity_id = $5 AND s.pay_group_id IS NOT DISTINCT FROM $6 AND s.month = $7) \
         UNION SELECT p.employee_id, day::date FROM time_sheets s \
         JOIN time_sheet_people p ON p.tenant_id = s.tenant_id AND p.version_id = s.current_version_id \
         CROSS JOIN LATERAL generate_series(GREATEST(p.first_day, $2), LEAST(p.last_day, $4), interval '1 day') AS day \
         WHERE s.tenant_id = $1 AND s.month BETWEEN $2 AND $3 AND p.first_day IS NOT NULL \
           AND NOT (s.legal_entity_id = $5 AND s.pay_group_id IS NOT DISTINCT FROM $6 AND s.month = $7)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(before)
    .bind(after)
    .bind(last_day(month))
    .bind(of.entity)
    .bind(of.group)
    .bind(month)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the days of other confirmed sheets"))?;
    Ok(rows.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2027, month, day).unwrap()
    }

    #[test]
    fn the_first_day_is_only_said_when_it_is_before_the_month() {
        let one = Uuid::from_u128(1);
        let group = |first| Places {
            only: Some(HashMap::from([(one, (first, day(4, 25)))])),
            ..Places::default()
        };
        assert_eq!(group(day(3, 26)).first(day(4, 1)), Some(day(3, 26)));
        assert_eq!(group(day(4, 1)).first(day(4, 1)), None);
        let early = Places {
            early: HashMap::from([(one, day(3, 26))]),
            ..Places::default()
        };
        assert_eq!(early.first(day(4, 1)), Some(day(3, 26)));
        assert_eq!(Places::default().first(day(4, 1)), None);
    }

    #[test]
    fn a_day_before_the_first_one_kept_stands_on_another_sheet() {
        let (one, entity) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let history = EntityHistory::new(entity, Vec::new());
        let places = Places {
            early: HashMap::from([(one, day(2, 26))]),
            ..Places::default()
        };
        let here = |date| places.here((entity, day(2, 1)), one, &history, date);
        assert_eq!(
            [here(day(2, 25)), here(day(2, 26)), here(day(2, 28))],
            [false, true, true]
        );
    }
}
