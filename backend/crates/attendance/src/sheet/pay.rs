//! The month as payroll reads it (T-0149 part 3, spec ux/15 §7.5 and §9). Read only, in the caller's
//! transaction, without a permission check: the pay run has its own. Nothing here knows money.
//!
//! Every day comes from the sheet of the legal entity that employed the person on it, so somebody who
//! moved has days of two sheets. A confirmed sheet gives its stored days; an open one gives the days as
//! they are now, with the answers given so far. A sheet that waits for its approval chain (T-0244 S6) is not
//! confirmed for pay: it is read with its stored days but without a version, so a run calculated from it is a
//! trial and is not sent.

use std::collections::{BTreeSet, HashMap, HashSet};

use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::AppError;
use people::directory::EmployeeFacts;
use people::entities::entity_histories;
use serde_json::Value;
use sqlx::Row;
use tenancy::settings::SheetPolicy;
use uuid::Uuid;

use super::days::SheetDay;
use super::switches::{self, SheetSwitches};
use super::waiting::{SheetForPay, for_pay};
use super::{
    SheetDayValue, SheetKey, SheetOf, last_day, reconcile, records_with, scope_of, unpaid,
};
use crate::compute::DayStatus;
use crate::{Attendance, query_failed};

/// The confirmation a sheet is read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PayVersion {
    pub id: Uuid,
    pub number: i32,
    pub confirmed_at: DateTime<Utc>,
    pub confirmed_by: Uuid,
    /// Confirmed without effect: attendance changes no pay.
    pub without_effect: bool,
    /// The whole sheet was left out on purpose although people punched (T-0288 S2c); always without effect.
    pub left_out: bool,
}

/// One sheet of the month.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaySheet {
    pub sheet: SheetOf,
    /// None while the sheet is open.
    pub version: Option<PayVersion>,
    /// The policy it was confirmed with; the company's policy now while it is open.
    pub policy: SheetPolicy,
    /// The first and the last day it judges when all are over.
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// The last day that is judged; before `from` when no day is over.
    pub last: NaiveDate,
}

/// The days of one person on one sheet, with HR's answers applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PayDays {
    pub sheet: SheetOf,
    /// Oldest first; none when he is left out.
    pub days: Vec<(NaiveDate, SheetDayValue)>,
    /// What his pay group stated when the sheet was confirmed (T-0280). None: an open sheet, or one confirmed before 0140.
    pub switches: Option<SheetSwitches>,
    /// HR left him or the whole sheet out, the confirmed sheet does not know him (recorded after the confirmation), or his run was sent
    /// before it was confirmed (S2d).
    pub left_out: bool,
    /// The last of these.
    pub paid_without: bool,
}

/// The sheets of a month and the people asked about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PayMonth {
    pub sheets: Vec<PaySheet>,
    pub people: HashMap<Uuid, Vec<PayDays>>,
}

/// The days of `people` on the sheets of the month starting `month`, and the sheet `of` itself also when nobody is on it. Somebody
/// whose pay group counts other days than the month has those (T-0288 S2), everybody else the days of the month.
pub async fn pay_month(
    module: &Attendance,
    tx: &mut TenantTx,
    of: SheetOf,
    month: NaiveDate,
    people: &[EmployeeFacts],
) -> Result<PayMonth, AppError> {
    let locks = module.payroll_locks.as_ref();
    let end = last_day(month);
    let histories = entity_histories(tx, people).await?;
    let mut wanted = BTreeSet::from([of]);
    // A run of a pay group with its own sheet reads that one alone.
    let entities = people.iter().filter(|_| of.group.is_none());
    for person in entities {
        let last = person.end_date.map_or(end, |day| day.min(end));
        if let Some(history) = histories.get(&person.id) {
            let entities = history.between(month.max(person.hire_date), last);
            wanted.extend(entities.into_iter().map(SheetOf::from));
        }
    }
    let places = locks.sheet_places(tx, month).await?;
    if of.group.is_none() {
        let early = people.iter().filter_map(|one| places.early.get(&one.id));
        wanted.extend(early.map(|(entity, _)| SheetOf::from(*entity)));
    }
    let mut read = PayMonth::default();
    for sheet in wanted {
        let Some(scope) = scope_of(locks, tx, sheet, month, module.now()).await? else {
            continue;
        };
        let on = |person: &EmployeeFacts, to: NaiveDate| {
            let history = histories.get(&person.id)?;
            scope.places.days(scope.key(), person, history, to)
        };
        let here: Vec<EmployeeFacts> = people
            .iter()
            .filter(|person| on(person, scope.to).is_some())
            .cloned()
            .collect();
        if here.is_empty() && sheet != of {
            continue;
        }
        let records = records_with(module.calendar.as_ref(), tx, &scope, &here).await?;
        let version = scope
            .stored
            .filter(|stored| stored.review.is_none())
            .and_then(|stored| Some((stored, stored.version?)));
        let version = version.map(|(stored, version)| PayVersion {
            id: version.id,
            number: stored.version_count,
            confirmed_at: version.at,
            confirmed_by: version.by,
            without_effect: version.without_effect,
            left_out: version.left_out,
        });
        // His run was sent before this confirmation: his days are differences of a later month (S2d).
        let unpaid = match version {
            Some(version) => unpaid::people_of(tx, version.id).await?,
            None => HashSet::new(),
        };
        for person in &here {
            let mut left_out =
                records.exclusions.contains_key(&person.id) || unpaid.contains(&person.id);
            let days: Vec<(NaiveDate, SheetDayValue)> = records
                .days
                .get(&person.id)
                .into_iter()
                .flatten()
                .filter(|day| !left_out && day.status != DayStatus::NotEmployed)
                .map(|day| (day.date, records.value(person.id, day)))
                .collect();
            left_out |= days.is_empty()
                && on(person, scope.last).is_some()
                && version.is_some_and(|version| version.left_out || !version.without_effect);
            let switches = records
                .switches
                .as_ref()
                .map(|of| of.get(&person.id).copied().unwrap_or_default());
            read.people.entry(person.id).or_default().push(PayDays {
                sheet,
                days,
                switches,
                left_out,
                paid_without: unpaid.contains(&person.id),
            });
        }
        // Recorded after the sheet of his pay group was confirmed: it has to be opened again to count him.
        let of_group = places.groups.iter().find(|group| group.of() == sheet);
        for person in people {
            let paid = of_group.is_some_and(|group| group.people.contains_key(&person.id));
            if paid && !read.people.contains_key(&person.id) {
                read.people.insert(
                    person.id,
                    vec![PayDays {
                        sheet,
                        days: Vec::new(),
                        switches: None,
                        left_out: true,
                        paid_without: false,
                    }],
                );
            }
        }
        read.sheets.push(PaySheet {
            sheet,
            version,
            policy: scope.policy,
            from: scope.from,
            to: scope.to,
            last: scope.last,
        });
    }
    Ok(read)
}

/// The version in force of each confirmed sheet among `sheets`; an open one is missing, and so is one that waits for its review
/// (T-0244 S6).
pub async fn versions_in_force(
    tx: &mut TenantTx,
    sheets: &BTreeSet<SheetKey>,
) -> Result<HashMap<SheetKey, Uuid>, AppError> {
    let states = for_pay(tx, sheets).await?;
    let in_force = |(key, state): (SheetKey, SheetForPay)| Some((key, state.in_force?));
    Ok(states.into_iter().filter_map(in_force).collect())
}

/// The confirmations of `versions`, by version.
pub async fn confirmations(
    tx: &mut TenantTx,
    versions: &[Uuid],
) -> Result<HashMap<Uuid, PayVersion>, AppError> {
    let rows: Vec<(Uuid, i32, DateTime<Utc>, Uuid, bool, bool)> = sqlx::query_as(
        "SELECT id, version_no, confirmed_at, confirmed_by_membership_id, without_effect, left_out \
         FROM time_sheet_versions WHERE tenant_id = $1 AND id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(versions)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read confirmations of sheets"))?;
    Ok(rows
        .into_iter()
        .map(
            |(id, number, confirmed_at, confirmed_by, without_effect, left_out)| {
                let version = PayVersion {
                    id,
                    number,
                    confirmed_at,
                    confirmed_by,
                    without_effect,
                    left_out,
                };
                (id, version)
            },
        )
        .collect())
}

/// What a sheet that was left out as a whole holds of some people (T-0288 S2c).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LeftOutPunches {
    /// Those with a punch on one of its days.
    pub people: i64,
    /// Their days with a punch, those of everybody together.
    pub days: i64,
}

/// For each of `sheets` that is left out as a whole: the punches of `people` on it that pay does not take, as they are now. The other
/// sheets are missing.
pub async fn left_out_punches(
    module: &Attendance,
    tx: &mut TenantTx,
    sheets: &BTreeSet<SheetKey>,
    people: &[Uuid],
) -> Result<HashMap<SheetKey, LeftOutPunches>, AppError> {
    let (locks, calendar) = (module.payroll_locks.as_ref(), module.calendar.as_ref());
    let mut found = HashMap::new();
    for key in sheets {
        let Some(scope) = scope_of(locks, tx, key.of, key.month, module.now()).await? else {
            continue;
        };
        if !scope.version().is_some_and(|version| version.left_out) {
            continue;
        }
        let facts = people::directory::employee_facts_of(tx, people).await?;
        let histories = entity_histories(tx, &facts).await?;
        // After an early closing day the rest of the month reaches pay no more either: counted once it is over (q1105-3).
        let end = last_day(key.month);
        let over = key.of.group.is_none() && end < module.today();
        let days = (scope.from, if over { end } else { scope.last });
        let computed = crate::report::compute_days(calendar, tx, &facts, days, None).await?;
        let mut punches = LeftOutPunches::default();
        for (employee, days) in &computed {
            let Some(history) = histories.get(employee) else {
                continue;
            };
            let here = days.iter().filter(|day| {
                let places = &scope.places;
                places.here(scope.key(), *employee, history, day.date)
                    && SheetDay::from(*day).has_punch()
            });
            let count = i64::try_from(here.count()).unwrap_or(i64::MAX);
            punches.people += i64::from(count > 0);
            punches.days += count;
        }
        found.insert(*key, punches);
    }
    Ok(found)
}

// --- differences ----------------------------------------------------------------------------------

/// A difference HR added to a salary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddedDifference {
    pub id: Uuid,
    pub employee: Uuid,
    /// The first day of the month the changed day belongs to.
    pub month: NaiveDate,
    /// The confirmed sheet of that month and the version the difference is measured against.
    pub sheet: Uuid,
    pub version: Uuid,
    /// The first day of the month whose salary takes it.
    pub salary_month: NaiveDate,
    pub decided_at: DateTime<Utc>,
}

/// The changed days of one person behind confirmed versions of a month (T-0203).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChangedDays {
    /// HR has not decided them.
    pub waiting: i64,
    /// HR added them to a salary.
    pub added: i64,
}

/// [`ChangedDays`] of `employee` against `versions`.
pub async fn differences_of(
    tx: &mut TenantTx,
    versions: &[Uuid],
    employee: Uuid,
) -> Result<ChangedDays, AppError> {
    if versions.is_empty() {
        return Ok(ChangedDays::default());
    }
    let (waiting, added): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE status = 'PENDING'), count(*) FILTER (WHERE status = 'ADDED') \
         FROM time_sheet_differences WHERE tenant_id = $1 AND version_id = ANY($2) AND employee_id = $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(versions)
    .bind(employee)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("count the differences of a person"))?;
    Ok(ChangedDays { waiting, added })
}

/// What HR added to the salaries of `entity` up to the month that starts on `until`, for `employees`,
/// in the order it was decided. A difference measured against a version that its approval chain has not
/// approved (T-0244 S6) is left out: that sheet is not confirmed for pay. Settling refuses such a difference,
/// so this only guards a row written around that rule.
pub async fn added_differences(
    tx: &mut TenantTx,
    entity: Uuid,
    until: NaiveDate,
    employees: &[Uuid],
) -> Result<Vec<AddedDifference>, AppError> {
    type Line = (Uuid, Uuid, NaiveDate, Uuid, Uuid, NaiveDate, DateTime<Utc>);
    let rows: Vec<Line> = sqlx::query_as(
        "SELECT d.id, d.employee_id, s.month, s.id, d.version_id, t.month, d.decided_at \
         FROM time_sheet_differences d \
         JOIN time_sheets t ON t.tenant_id = d.tenant_id AND t.id = d.settled_sheet_id \
         JOIN time_sheet_versions v ON v.tenant_id = d.tenant_id AND v.id = d.version_id \
         JOIN time_sheets s ON s.tenant_id = v.tenant_id AND s.id = v.sheet_id \
         WHERE d.tenant_id = $1 AND d.status = 'ADDED' AND t.legal_entity_id = $2 AND t.month <= $3 \
           AND d.employee_id = ANY($4) \
           AND NOT (s.review_pending AND s.current_version_id IS NOT DISTINCT FROM d.version_id) \
         ORDER BY d.decided_at, d.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(entity)
    .bind(until)
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read differences added to a salary"))?;
    Ok(rows
        .into_iter()
        .map(
            |(id, employee, month, sheet, version, salary_month, decided_at)| AddedDifference {
                id,
                employee,
                month,
                sheet,
                version,
                salary_month,
                decided_at,
            },
        )
        .collect())
}

/// The days of `employee` in `month` (its first day) whose difference HR settled outside payroll, in their order.
pub async fn settled_outside(
    tx: &mut TenantTx,
    employee: Uuid,
    month: NaiveDate,
) -> Result<Vec<NaiveDate>, AppError> {
    sqlx::query_scalar(
        "SELECT DISTINCT d.work_date FROM time_sheet_differences d \
         JOIN time_sheet_versions v ON v.tenant_id = d.tenant_id AND v.id = d.version_id \
         JOIN time_sheets s ON s.tenant_id = v.tenant_id AND s.id = v.sheet_id \
         WHERE d.tenant_id = $1 AND d.employee_id = $2 AND s.month = $3 AND d.status = 'SETTLED_OUTSIDE' \
         ORDER BY d.work_date",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(month)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the days settled outside payroll"))
}

/// The confirmed version each of `differences` was measured against.
pub async fn versions_of(
    tx: &mut TenantTx,
    differences: &[Uuid],
) -> Result<HashMap<Uuid, Uuid>, AppError> {
    let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT id, version_id FROM time_sheet_differences WHERE tenant_id = $1 AND id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(differences)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the versions of differences"))?;
    Ok(rows.into_iter().collect())
}

/// A changed day that HR has not decided, or added to a salary (T-0231). Whether a salary paid it already,
/// only payroll knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenDay {
    pub id: Uuid,
    pub employee: Uuid,
    pub entity: Uuid,
    pub date: NaiveDate,
    /// The first day of the month the day belongs to.
    pub month: NaiveDate,
    pub version: Uuid,
    /// The first day of the month whose salary takes it; None while HR has not decided.
    pub salary_month: Option<NaiveDate>,
    /// Overtime of the day that nobody accepted or refused yet.
    pub overtime_waiting_minutes: i64,
    pub created_at: DateTime<Utc>,
}

/// The [`OpenDay`]s of the company, or of one legal entity; the oldest day first.
pub async fn open_days(tx: &mut TenantTx, entity: Option<Uuid>) -> Result<Vec<OpenDay>, AppError> {
    let rows = sqlx::query(
        "SELECT d.id, d.employee_id, s.legal_entity_id, d.work_date, s.month, d.version_id, \
                t.month AS salary_month, d.created_at, \
                COALESCE((d.day_after->>'overtime_waiting_minutes')::bigint, 0) AS overtime_waiting \
         FROM time_sheet_differences d \
         JOIN time_sheet_versions v ON v.tenant_id = d.tenant_id AND v.id = d.version_id \
         JOIN time_sheets s ON s.tenant_id = v.tenant_id AND s.id = v.sheet_id \
         LEFT JOIN time_sheets t ON t.tenant_id = d.tenant_id AND t.id = d.settled_sheet_id \
         WHERE d.tenant_id = $1 AND ($2::uuid IS NULL OR s.legal_entity_id = $2) \
           AND (d.status = 'ADDED' OR (d.status = 'PENDING' AND s.current_version_id = d.version_id)) \
         ORDER BY d.work_date, d.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(entity)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read open attendance differences"))?;
    rows.iter()
        .map(|row| {
            Ok(OpenDay {
                id: row.try_get("id")?,
                employee: row.try_get("employee_id")?,
                entity: row.try_get("legal_entity_id")?,
                date: row.try_get("work_date")?,
                month: row.try_get("month")?,
                version: row.try_get("version_id")?,
                salary_month: row.try_get("salary_month")?,
                overtime_waiting_minutes: row.try_get("overtime_waiting")?,
                created_at: row.try_get("created_at")?,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(query_failed("decode open attendance differences"))
}

/// A person's month as it was settled before some differences and after them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorrectedMonth {
    /// The policy of the confirmed sheet, with what his pay group stated then.
    pub policy: SheetPolicy,
    /// The version knows what his pay group stated; false before 0140.
    pub switches_kept: bool,
    pub confirmed_at: DateTime<Utc>,
    /// His run was sent before the sheet was confirmed (T-0288 S2d): `before` has settled differences only, and the caller adds the leave
    /// that run counted.
    pub paid_without: bool,
    /// The days of the confirmed version, which the salary of that month counted.
    pub confirmed: HashMap<NaiveDate, SheetDayValue>,
    /// A day that is missing was paid in full, without any effect of attendance.
    pub before: HashMap<NaiveDate, SheetDayValue>,
    pub after: HashMap<NaiveDate, SheetDayValue>,
}

/// The days of `employee` on the confirmed `version` with every difference settled until the last of
/// `differences` was; `after` counts `differences` themselves too, also one HR has not decided (it comes
/// last). `accepted` = the overtime that is accepted of one whose overtime still waits. `aside` = answered, but nothing was paid or taken for
/// them, so they count as if they had never been. None for an unknown version.
pub async fn corrected_month(
    tx: &mut TenantTx,
    version: Uuid,
    employee: Uuid,
    differences: &[Uuid],
    accepted: &HashMap<Uuid, i64>,
    aside: &[Uuid],
) -> Result<Option<CorrectedMonth>, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let version_row: Option<(Value, DateTime<Utc>, bool, Option<Value>)> = sqlx::query_as(
        "SELECT policy, confirmed_at, switches IS NOT NULL, switches->($3::uuid::text) \
         FROM time_sheet_versions WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(version)
    .bind(employee)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read the policy of a confirmed sheet"))?;
    let Some((policy, confirmed_at, switches_kept, own)) = version_row else {
        return Ok(None);
    };
    let read = |_: serde_json::Error| AppError::internal();
    let policy: SheetPolicy = serde_json::from_value(policy).map_err(read)?;
    let own: Option<SheetSwitches> = own.map(switches::read).transpose()?;
    // Paid before the sheet was confirmed: in full, whatever HR found on it later (S2d).
    let paid_without = unpaid::people_of(tx, version).await?.contains(&employee);
    let known = if paid_without {
        HashMap::new()
    } else {
        reconcile::confirmed_days(tx, version, employee).await?
    };
    let rows: Vec<(Uuid, NaiveDate, Value)> = sqlx::query_as(
        "SELECT id, work_date, day_after FROM time_sheet_differences \
         WHERE tenant_id = $1 AND version_id = $2 AND employee_id = $3 \
           AND (id = ANY($4) OR (status IN ('ADDED', 'SETTLED_OUTSIDE') AND NOT id = ANY($5) \
                AND decided_at <= COALESCE((SELECT max(decided_at) FROM time_sheet_differences \
                                            WHERE tenant_id = $1 AND id = ANY($4)), 'infinity'::timestamptz))) \
         ORDER BY decided_at, created_at, id",
    )
    .bind(tenant)
    .bind(version)
    .bind(employee)
    .bind(differences)
    .bind(aside)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read settled differences"))?;
    let mut before = known.clone();
    let mut after = known.clone();
    for (id, date, value) in rows {
        let mut value: SheetDayValue = serde_json::from_value(value).map_err(read)?;
        if let Some(minutes) = accepted.get(&id) {
            value.accept_overtime(*minutes);
        }
        if !differences.contains(&id) {
            before.insert(date, value.clone());
        }
        after.insert(date, value);
    }
    Ok(Some(CorrectedMonth {
        policy: own.unwrap_or_default().over(policy),
        switches_kept,
        confirmed_at,
        paid_without,
        confirmed: known,
        before,
        after,
    }))
}
