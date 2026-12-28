//! Which sheets of a month the caller may work on (T-0149): a manager has no other call that tells
//! him which legal entity his team is in. Nothing is said about a legal entity where he reaches
//! nobody, not even that it exists.

use std::collections::{HashMap, HashSet};

use access::{AccessDenied, Caller, DataScope, Grants, Subject, Target};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, ErrorCode};
use people::entities::entity_histories;
use uuid::Uuid;

use super::{SheetStatus, TimeSheetList, TimeSheetListItem, beyond_self, month_of, month_text};
use crate::{Attendance, SHEET_CONFIRM, SHEET_MANAGE, SHEET_REVIEW, invalid, query_failed};

/// One entry per legal entity with somebody in reach of one of the three sheet permissions.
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
    let grants = any_sheet_right(&mut tx, caller).await?;
    if from > module.today() {
        return Err(invalid("month", "IN_THE_FUTURE"));
    }
    // The people of each sheet, as `people_of` takes them: those it was confirmed with, else
    // everyone employed there on some day of the month.
    type State = (Uuid, bool, bool);
    let states: Vec<State> = sqlx::query_as(
        "SELECT s.legal_entity_id, v.id IS NOT NULL, COALESCE(v.without_effect, false) FROM time_sheets s \
         LEFT JOIN time_sheet_versions v ON v.tenant_id = s.tenant_id AND v.id = s.current_version_id \
         WHERE s.tenant_id = $1 AND s.month = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(from)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("read the sheets of a month"))?;
    let states: HashMap<Uuid, (bool, bool)> = states
        .into_iter()
        .map(|(entity, confirmed, without)| (entity, (confirmed, without)))
        .collect();
    let stored: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT s.legal_entity_id, d.employee_id FROM time_sheets s \
         JOIN time_sheet_days d ON d.tenant_id = s.tenant_id AND d.version_id = s.current_version_id \
         WHERE s.tenant_id = $1 AND s.month = $2 \
         UNION SELECT s.legal_entity_id, e.employee_id FROM time_sheets s \
         JOIN time_sheet_exclusions e ON e.tenant_id = s.tenant_id AND e.sheet_id = s.id \
         WHERE s.tenant_id = $1 AND s.month = $2 AND s.current_version_id IS NOT NULL AND e.ended_at IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(from)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("read the people of confirmed sheets"))?;
    let frozen = |entity: &Uuid| matches!(states.get(entity), Some((true, false)));
    let mut members: HashSet<(Uuid, Uuid)> = stored
        .into_iter()
        .filter(|(entity, _)| frozen(entity))
        .collect();
    let employed = people::directory::employees_employed_between(&mut tx, from, to).await?;
    let histories = entity_histories(&mut tx, &employed).await?;
    for person in &employed {
        let Some(history) = histories.get(&person.id) else {
            continue;
        };
        let last = person.end_date.map_or(to, |end| end.min(to));
        let entities = history.between(from.max(person.hire_date), last);
        members.extend(
            entities
                .into_iter()
                .filter(|entity| !frozen(entity))
                .map(|entity| (entity, person.id)),
        );
    }
    if !grants.has_all() {
        let ids: Vec<Uuid> = members
            .iter()
            .map(|(_, employee)| *employee)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let subjects = people::directory::subjects_of(&mut tx, &ids).await?;
        members.retain(|(entity, employee)| {
            subjects.get(employee).is_some_and(|subject| {
                let subject = Subject {
                    legal_entity_id: Some(*entity),
                    ..subject.clone()
                };
                grants.covers(&caller.principal, &Target::Subject(subject))
            })
        });
    }
    let mut counts: HashMap<Uuid, i64> = HashMap::new();
    for (entity, _) in members {
        *counts.entry(entity).or_default() += 1;
    }
    let names = tenancy::legal_entities::names(&mut tx).await?;
    tx.commit().await?;
    let items = names
        .into_iter()
        .filter_map(|(id, name_ar, name_en)| {
            let employees = *counts.get(&id)?;
            let confirmed = states.get(&id).is_some_and(|(confirmed, _)| *confirmed);
            Some(TimeSheetListItem {
                legal_entity_id: id,
                name_ar,
                name_en,
                month: month_text(from),
                status: if confirmed {
                    SheetStatus::Confirmed
                } else {
                    SheetStatus::Open
                },
                employees,
            })
        })
        .collect();
    Ok(TimeSheetList { items })
}

/// When the sheet of `entity` for the month starting `month` was confirmed; None while it is open or waits for
/// its review (T-0244 S6). In the
/// caller's transaction, no permission check: payroll shows it as a step of the month (T-0202).
pub async fn confirmed_at(
    tx: &mut TenantTx,
    entity: Uuid,
    month: NaiveDate,
) -> Result<Option<DateTime<Utc>>, AppError> {
    sqlx::query_scalar(
        "SELECT v.confirmed_at FROM time_sheets s \
         JOIN time_sheet_versions v ON v.tenant_id = s.tenant_id AND v.id = s.current_version_id \
         WHERE s.tenant_id = $1 AND s.legal_entity_id = $2 AND s.month = $3 AND NOT s.review_pending",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(entity)
    .bind(month)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read the confirmation of a sheet"))
}

/// Everything the caller reaches with one of the three sheet permissions, beyond his own record; 403
/// when that is nothing.
async fn any_sheet_right(tx: &mut TenantTx, caller: &Caller<'_>) -> Result<Grants, AppError> {
    let mut scopes: Vec<DataScope> = Vec::new();
    for permission in [SHEET_REVIEW, SHEET_MANAGE, SHEET_CONFIRM] {
        match caller.grants(tx, permission).await {
            Ok(grants) => scopes.extend(beyond_self(&grants).scopes().iter().copied()),
            Err(error) if error.code == ErrorCode::Forbidden => {}
            Err(error) => return Err(error),
        }
    }
    if scopes.is_empty() {
        return Err(AccessDenied.into());
    }
    Ok(Grants::new(scopes))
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
