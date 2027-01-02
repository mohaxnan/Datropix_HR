//! Which sheets of a month the caller may work on (T-0149): a manager has no other call that tells
//! him which legal entity his team is in. Nothing is said about a legal entity where he reaches
//! nobody, not even that it exists.

use std::collections::{HashMap, HashSet};

use access::{AccessDenied, Caller, DataScope, Grants, Subject, Target};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate};
use people::entities::entity_histories;
use uuid::Uuid;

use super::places::Places;
use super::{
    GroupSheet, Reach, SheetOf, SheetPayGroup, SheetStatus, TimeSheetList, TimeSheetListItem,
    beyond_self, held, members_of, month_of, month_text,
};
use crate::{Attendance, SHEET_CONFIRM, SHEET_MANAGE, SHEET_REVIEW, invalid, query_failed};

/// One entry per sheet with somebody in reach of one of the three sheet permissions: each legal entity, followed by its pay groups that
/// count other days than the month (T-0288 S2).
pub async fn sheets(
    module: &Attendance,
    caller: &Caller<'_>,
    month: &str,
) -> Result<TimeSheetList, AppError> {
    let (from, to) = month_of(month)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let reach = any_sheet_right(module, &mut tx, caller).await?;
    let locks = module.payroll_locks.as_ref();
    let mut groups = locks.sheet_places(&mut tx, from).await?.groups;
    groups.retain(|group| group.from <= module.today());
    // The sheet of a pay group begins before its month; the one of the legal entity does not (q1096-6).
    let begun = from <= module.today();
    if !begun && groups.is_empty() {
        return Err(invalid("month", "IN_THE_FUTURE"));
    }
    // The people of each sheet, as `people_of` takes them: those it was confirmed with, else everyone who stands on it.
    type State = (Uuid, Option<Uuid>, bool, bool);
    let states: Vec<State> = sqlx::query_as(
        "SELECT s.legal_entity_id, s.pay_group_id, v.id IS NOT NULL, COALESCE(v.without_effect, false) FROM time_sheets s \
         LEFT JOIN time_sheet_versions v ON v.tenant_id = s.tenant_id AND v.id = s.current_version_id \
         WHERE s.tenant_id = $1 AND s.month = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(from)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("read the sheets of a month"))?;
    let states: HashMap<SheetOf, (bool, bool)> = states
        .into_iter()
        .map(|(entity, group, confirmed, without)| {
            (SheetOf { entity, group }, (confirmed, without))
        })
        .collect();
    let stored: Vec<(Uuid, Option<Uuid>, Uuid)> = sqlx::query_as(
        "SELECT s.legal_entity_id, s.pay_group_id, d.employee_id FROM time_sheets s \
         JOIN time_sheet_days d ON d.tenant_id = s.tenant_id AND d.version_id = s.current_version_id \
         WHERE s.tenant_id = $1 AND s.month = $2 \
         UNION SELECT s.legal_entity_id, s.pay_group_id, e.employee_id FROM time_sheets s \
         JOIN time_sheet_exclusions e ON e.tenant_id = s.tenant_id AND e.sheet_id = s.id \
         WHERE s.tenant_id = $1 AND s.month = $2 AND s.current_version_id IS NOT NULL AND e.ended_at IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(from)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("read the people of confirmed sheets"))?;
    let frozen = |sheet: &SheetOf| matches!(states.get(sheet), Some((true, false)));
    let mut members: HashSet<(SheetOf, Uuid)> = stored
        .into_iter()
        .map(|(entity, group, employee)| (SheetOf { entity, group }, employee))
        .filter(|(sheet, _)| frozen(sheet))
        .collect();
    let names = tenancy::legal_entities::names(&mut tx).await?;
    let employed = people::directory::employees_employed_between(&mut tx, from, to).await?;
    let histories = entity_histories(&mut tx, &employed).await?;
    let of_entities = names.iter().filter(|_| begun);
    let sheets = of_entities.map(|(entity, _, _)| SheetOf::from(*entity));
    for sheet in sheets.chain(groups.iter().map(GroupSheet::of)) {
        if frozen(&sheet) {
            continue;
        }
        let (places, _) = Places::now(locks, &mut tx, sheet, from).await?;
        let key = (sheet.entity, from);
        if sheet.group.is_some() {
            let days = (places.first(from).unwrap_or(from), to);
            let here = members_of(&mut tx, (key, &places), days).await?;
            members.extend(here.iter().map(|person| (sheet, person.id)));
            continue;
        }
        let here = employed.iter().filter(|person| {
            histories
                .get(&person.id)
                .is_some_and(|history| places.days(key, person, history, to).is_some())
        });
        members.extend(here.map(|person| (sheet, person.id)));
    }
    if !reach.grants.has_all() {
        let ids: Vec<Uuid> = members
            .iter()
            .map(|(_, employee)| *employee)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let subjects = people::directory::subjects_of(&mut tx, &ids).await?;
        members.retain(|(sheet, employee)| {
            subjects.get(employee).is_some_and(|subject| {
                let subject = Subject {
                    legal_entity_id: Some(sheet.entity),
                    ..subject.clone()
                };
                reach
                    .on(*sheet)
                    .covers(&caller.principal, &Target::Subject(subject))
            })
        });
    }
    let mut counts: HashMap<SheetOf, i64> = HashMap::new();
    for (sheet, _) in members {
        *counts.entry(sheet).or_default() += 1;
    }
    tx.commit().await?;
    let mut items = Vec::new();
    for (id, name_ar, name_en) in names {
        let of_groups = groups.iter().filter(|group| group.entity == id);
        let of_entity = begun.then_some(None);
        for group in of_entity.into_iter().chain(of_groups.map(Some)) {
            let sheet = group.map_or_else(|| SheetOf::from(id), GroupSheet::of);
            let Some(employees) = counts.get(&sheet).copied() else {
                continue;
            };
            let confirmed = states.get(&sheet).is_some_and(|(confirmed, _)| *confirmed);
            let (first, last) = group.map_or((from, to), |group| (group.from, group.to));
            items.push(TimeSheetListItem {
                legal_entity_id: id,
                name_ar: name_ar.clone(),
                name_en: name_en.clone(),
                pay_group: group.map(SheetPayGroup::of),
                month: month_text(from),
                from: CivilDate::from_naive(first),
                to: CivilDate::from_naive(last),
                status: if confirmed {
                    SheetStatus::Confirmed
                } else {
                    SheetStatus::Open
                },
                employees,
            });
        }
    }
    Ok(TimeSheetList { items })
}

/// When the sheet `of` the month starting `month` was confirmed; None while it is open or waits for
/// its review (T-0244 S6). In the
/// caller's transaction, no permission check: payroll shows it as a step of the month (T-0202).
pub async fn confirmed_at(
    tx: &mut TenantTx,
    of: impl Into<SheetOf>,
    month: NaiveDate,
) -> Result<Option<DateTime<Utc>>, AppError> {
    let of = of.into();
    sqlx::query_scalar(
        "SELECT v.confirmed_at FROM time_sheets s \
         JOIN time_sheet_versions v ON v.tenant_id = s.tenant_id AND v.id = s.current_version_id \
         WHERE s.tenant_id = $1 AND s.legal_entity_id = $2 AND s.month = $3 AND NOT s.review_pending \
           AND s.pay_group_id IS NOT DISTINCT FROM $4",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(of.entity)
    .bind(month)
    .bind(of.group)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read the confirmation of a sheet"))
}

/// Everything the caller reaches with one of the three sheet permissions, beyond his own record, or as a named reviewer; 403
/// when that is nothing.
async fn any_sheet_right(
    module: &Attendance,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
) -> Result<Reach, AppError> {
    let member = caller.principal.membership_id;
    let reviews = module.payroll_locks.reviewed_by(tx, member).await?;
    let mut scopes: Vec<DataScope> = Vec::new();
    for permission in [SHEET_REVIEW, SHEET_MANAGE, SHEET_CONFIRM] {
        let grants = held(tx, caller, permission).await?;
        scopes.extend(beyond_self(&grants).scopes().iter().copied());
    }
    if scopes.is_empty() && reviews.is_empty() {
        return Err(AccessDenied.into());
    }
    Ok(Reach {
        grants: Grants::new(scopes),
        reviews,
    })
}

/// The first and the last day the version `id` was confirmed with.
pub async fn confirmed_days(
    tx: &mut TenantTx,
    id: Uuid,
) -> Result<(NaiveDate, NaiveDate), AppError> {
    sqlx::query_as(
        "SELECT COALESCE(v.counted_from, s.month), v.closed_through FROM time_sheet_versions v \
         JOIN time_sheets s ON s.tenant_id = v.tenant_id AND s.id = v.sheet_id WHERE v.tenant_id = $1 AND v.id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read the days of a confirmed sheet"))
}

/// The first day of each person in the numbers of the version `id`.
pub async fn first_days(tx: &mut TenantTx, id: Uuid) -> Result<HashMap<Uuid, NaiveDate>, AppError> {
    let rows: Vec<(Uuid, NaiveDate)> = sqlx::query_as(
        "SELECT employee_id, min(work_date) FROM time_sheet_days WHERE tenant_id = $1 AND version_id = $2 GROUP BY employee_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the first days on a confirmed sheet"))?;
    Ok(rows.into_iter().collect())
}

/// The months before `month` whose sheet of the pay group `group` is confirmed, the oldest first.
pub async fn months_confirmed(
    tx: &mut TenantTx,
    group: Uuid,
    month: NaiveDate,
) -> Result<Vec<NaiveDate>, AppError> {
    sqlx::query_scalar(
        "SELECT month FROM time_sheets WHERE tenant_id = $1 AND pay_group_id = $2 AND month < $3 \
           AND current_version_id IS NOT NULL ORDER BY month",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(group)
    .bind(month)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the confirmed months of a pay group"))
}

/// The month and the last day of the latest confirmed sheet of the pay group `group` before `month` (q1096-4).
pub async fn last_confirmed_of(
    tx: &mut TenantTx,
    group: Uuid,
    month: NaiveDate,
) -> Result<Option<(NaiveDate, NaiveDate)>, AppError> {
    sqlx::query_as(
        "SELECT s.month, v.closed_through FROM time_sheets s \
         JOIN time_sheet_versions v ON v.tenant_id = s.tenant_id AND v.id = s.current_version_id \
         WHERE s.tenant_id = $1 AND s.pay_group_id = $2 AND s.month < $3 ORDER BY s.month DESC LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(group)
    .bind(month)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the last confirmed sheet of a pay group"))
}

/// When each of these versions was confirmed; an unknown one is missing (T-0228).
pub async fn versions_confirmed_at(
    tx: &mut TenantTx,
    versions: &[Uuid],
) -> Result<std::collections::HashMap<Uuid, chrono::DateTime<chrono::Utc>>, AppError> {
    let rows: Vec<(Uuid, chrono::DateTime<chrono::Utc>)> = sqlx::query_as(
        "SELECT id, confirmed_at FROM time_sheet_versions WHERE tenant_id = $1 AND id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(versions)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read when sheets were confirmed"))?;
    Ok(rows.into_iter().collect())
}
