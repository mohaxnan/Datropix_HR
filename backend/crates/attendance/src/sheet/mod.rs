//! The monthly attendance sheet of one legal entity (card T-0149 part 2a, spec ux/15, migration
//! 0039): the exceptions of the month, HR's decisions on them, people left out, the manager's
//! opinion and "my team is reviewed".
//!
//! - The sheet is COMPUTED on read from the live days ([`crate::report::compute`]); only the human
//!   answers are stored. A decision keeps the facts it was based on: when the day changes, the
//!   decision no longer counts and the row comes back with `day_changed`.
//! - Reading needs `time.attendance.read` beyond one's own record; deciding needs
//!   `time.sheet.manage`, an opinion `time.sheet.review`, both covering the person. Nobody decides
//!   his own record (`OWN_RECORD`); the account owner may.
//! - Every write locks the sheet row first (FOR NO KEY UPDATE), so it waits for a running
//!   confirmation (part 2b) and is refused on a confirmed sheet (`SHEET_CONFIRMED`).
//! - Reasons and notes are free text under RLS: never logged, never in the audit log.
//! - Nothing here closes a month or changes pay (parts 2b and 3).

mod days;
mod read;
mod shapes;
mod write;

use std::collections::{HashMap, HashSet};

use access::{AccessDenied, Caller, DataScope, DefaultRole, Grants, Permission, Subject, Target};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, EmployeeRef, ErrorCode, Timestamp};
use people::directory::EmployeeFacts;
use sqlx::Row;
use tenancy::settings::SheetPolicy;
use uuid::Uuid;

pub use read::{ItemFilter, PeopleFilter, employees, items, sheet};
pub use shapes::*;
pub use write::{decide, exclude, include, opinion, team_review, undo};

use crate::report::parse_month;
use crate::{
    ATTENDANCE_READ, Attendance, PendingLeave, ensure_setup, field_error, invalid, query_failed,
};
use days::{Decidable, Facts, SheetDay};

/// The most decisions of one call.
pub const MAX_DECISIONS: usize = 200;

/// The stored sheet row; none exists before the first answer.
#[derive(Debug, Clone, Copy)]
struct Stored {
    id: Uuid,
    version_count: i32,
    /// Who and when, while it is confirmed.
    confirmed: Option<(Uuid, DateTime<Utc>)>,
}

/// One legal entity and month, with the policy and the days it judges.
struct Scope {
    entity: Uuid,
    from: NaiveDate,
    to: NaiveDate,
    closes_on: NaiveDate,
    /// The last judged day; before `from` when no day is over.
    last: NaiveDate,
    policy: SheetPolicy,
    stored: Option<Stored>,
}

/// A person on the sheet, without his days.
struct Person {
    facts: EmployeeFacts,
    subject: Subject,
    name: EmployeeRef,
    own: bool,
}

struct StoredDecision {
    id: Uuid,
    code: SheetDecisionCode,
    computed_minutes: Option<i64>,
    accepted_minutes: Option<i64>,
    facts: Facts,
    reason: Option<String>,
    by: Uuid,
    at: DateTime<Utc>,
}

struct StoredOpinion {
    code: SheetOpinionCode,
    note: Option<String>,
    by: Uuid,
    at: DateTime<Utc>,
}

struct StoredExclusion {
    reason: String,
    by: Uuid,
    at: DateTime<Utc>,
}

type DayKey = (Uuid, NaiveDate, Decidable);

/// Everything known about a set of people of one sheet.
#[derive(Default)]
struct Records {
    days: HashMap<Uuid, Vec<SheetDay>>,
    decisions: HashMap<DayKey, StoredDecision>,
    opinions: HashMap<DayKey, StoredOpinion>,
    exclusions: HashMap<Uuid, StoredExclusion>,
    corrections: HashMap<(Uuid, NaiveDate), SheetPendingCorrection>,
    leaves: HashMap<Uuid, Vec<PendingLeave>>,
    accepted_this_year: HashMap<Uuid, i64>,
}

impl Records {
    /// The decision on this row while the day is as it was then.
    fn decision(&self, employee: Uuid, day: &SheetDay, item: Decidable) -> Option<&StoredDecision> {
        self.decisions
            .get(&(employee, day.date, item))
            .filter(|d| d.facts == day.facts(item))
    }

    /// A decision was made on this row and the day changed since.
    fn day_changed(&self, employee: Uuid, day: &SheetDay, item: Decidable) -> bool {
        self.decisions
            .get(&(employee, day.date, item))
            .is_some_and(|d| d.facts != day.facts(item))
    }

    fn day(&self, employee: Uuid, date: NaiveDate) -> Option<&SheetDay> {
        self.days.get(&employee)?.iter().find(|d| d.date == date)
    }
}

/// `YYYY-MM`, or 400.
fn month_of(month: &str) -> Result<(NaiveDate, NaiveDate), AppError> {
    parse_month(month).ok_or_else(|| invalid("month", "INVALID_FORMAT"))
}

/// The sheet of `entity` and month `from..=to`: 404 for an unknown legal entity (another company's
/// included), 400 for a month that has not started. The caller's permission is checked before.
async fn open_scope(
    module: &Attendance,
    tx: &mut TenantTx,
    entity: Uuid,
    (from, to): (NaiveDate, NaiveDate),
) -> Result<Scope, AppError> {
    let known = tenancy::legal_entities::names(tx).await?;
    if !known.iter().any(|(id, _, _)| *id == entity) {
        return Err(AppError::not_found());
    }
    let today = module.today();
    if from > today {
        return Err(invalid("month", "IN_THE_FUTURE"));
    }
    ensure_setup(tx).await?;
    let policy = tenancy::settings::sheet_policy(tx).await?;
    let closes_on = policy
        .close_day
        .and_then(|day| from.with_day(u32::try_from(day).ok()?))
        .unwrap_or(to);
    Ok(Scope {
        entity,
        from,
        to,
        closes_on,
        last: closes_on.min(today.pred_opt().unwrap_or(today)),
        policy,
        stored: stored_sheet(tx, entity, from).await?,
    })
}

async fn stored_sheet(
    tx: &mut TenantTx,
    entity: Uuid,
    month: NaiveDate,
) -> Result<Option<Stored>, AppError> {
    type Line = (Uuid, i32, Option<Uuid>, Option<DateTime<Utc>>);
    let row: Option<Line> = sqlx::query_as(
        "SELECT s.id, s.version_count, v.confirmed_by_membership_id, v.confirmed_at FROM time_sheets s \
         LEFT JOIN time_sheet_versions v ON v.tenant_id = s.tenant_id AND v.id = s.current_version_id \
         WHERE s.tenant_id = $1 AND s.legal_entity_id = $2 AND s.month = $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(entity)
    .bind(month)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read attendance sheet"))?;
    Ok(row.map(|(id, version_count, by, at)| Stored {
        id,
        version_count,
        confirmed: by.zip(at),
    }))
}

/// The grants that open the sheet: `time.attendance.read` beyond oneself. 403 for a caller who
/// reaches only his own record (he has his own page, spec ux/15 §11).
async fn read_grants(tx: &mut TenantTx, caller: &Caller<'_>) -> Result<Grants, AppError> {
    let grants = beyond_self(&caller.grants(tx, ATTENDANCE_READ).await?);
    if grants.is_empty() {
        return Err(AccessDenied.into());
    }
    Ok(grants)
}

fn beyond_self(grants: &Grants) -> Grants {
    Grants::new(
        grants
            .scopes()
            .iter()
            .copied()
            .filter(|scope| !matches!(scope, DataScope::OwnSelf | DataScope::OwnSelfIn(_))),
    )
}

/// The people of the sheet, by employee code: everyone employed in the entity at some point of the
/// month. `only` limits the set before anything is computed. Reach is the caller's to check.
async fn people_of(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    scope: &Scope,
    only: Option<&HashSet<Uuid>>,
) -> Result<Vec<Person>, AppError> {
    let mut employees =
        people::directory::employees_employed_between(tx, scope.from, scope.to).await?;
    employees.retain(|e| {
        e.legal_entity_id == scope.entity && only.is_none_or(|ids| ids.contains(&e.id))
    });
    let ids: Vec<Uuid> = employees.iter().map(|e| e.id).collect();
    let mut subjects = people::directory::subjects_of(tx, &ids).await?;
    let mut names: HashMap<Uuid, EmployeeRef> = people::insights::employee_refs(tx, &ids)
        .await?
        .into_iter()
        .map(|name| (name.id, name))
        .collect();
    let mut people: Vec<Person> = employees
        .into_iter()
        .filter_map(|facts| {
            Some(Person {
                subject: subjects.remove(&facts.id)?,
                name: names.remove(&facts.id)?,
                own: facts.membership_id == Some(caller.principal.membership_id),
                facts,
            })
        })
        .collect();
    people.sort_by(|a, b| {
        (&a.name.employee_code, a.facts.id).cmp(&(&b.name.employee_code, b.facts.id))
    });
    Ok(people)
}

fn covers(grants: &Grants, caller: &Caller<'_>, person: &Person) -> bool {
    grants.has_all() || grants.covers(&caller.principal, &Target::Subject(person.subject.clone()))
}

/// The days and the stored answers of `people`.
async fn records_of(
    module: &Attendance,
    tx: &mut TenantTx,
    scope: &Scope,
    people: &[Person],
) -> Result<Records, AppError> {
    if people.is_empty() {
        return Ok(Records::default());
    }
    let ids: Vec<Uuid> = people.iter().map(|p| p.facts.id).collect();
    let facts: Vec<EmployeeFacts> = people.iter().map(|p| p.facts.clone()).collect();
    let computed = crate::report::compute(module, tx, &facts, scope.from, scope.last).await?;
    let mut records = Records {
        days: computed
            .into_iter()
            .map(|(id, days)| (id, days.iter().map(SheetDay::from).collect()))
            .collect(),
        accepted_this_year: accepted_in_year(tx, &ids, scope.from.year()).await?,
        corrections: pending_corrections(tx, &ids, scope).await?,
        ..Records::default()
    };
    let pending = module
        .calendar
        .pending_leave(tx, &ids, scope.from, scope.to)
        .await?;
    for leave in pending {
        records
            .leaves
            .entry(leave.employee_id)
            .or_default()
            .push(leave);
    }
    if let Some(stored) = scope.stored {
        records.decisions = decisions_of(tx, stored.id, &ids).await?;
        records.opinions = opinions_of(tx, stored.id, &ids).await?;
        records.exclusions = exclusions_of(tx, stored.id, &ids).await?;
    }
    Ok(records)
}

async fn decisions_of(
    tx: &mut TenantTx,
    sheet: Uuid,
    employees: &[Uuid],
) -> Result<HashMap<DayKey, StoredDecision>, AppError> {
    let rows = sqlx::query(
        "SELECT id, employee_id, work_date, item, decision, computed_minutes, accepted_minutes, facts, reason, \
         decided_by_membership_id, decided_at FROM time_sheet_decisions \
         WHERE tenant_id = $1 AND sheet_id = $2 AND employee_id = ANY($3) AND ended_at IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(sheet)
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read sheet decisions"))?;
    rows.iter().map(to_decision).collect()
}

fn to_decision(row: &sqlx::postgres::PgRow) -> Result<(DayKey, StoredDecision), AppError> {
    let read = || query_failed("decode sheet decision");
    let item: String = row.try_get("item").map_err(read())?;
    let code: String = row.try_get("decision").map_err(read())?;
    let facts: serde_json::Value = row.try_get("facts").map_err(read())?;
    let computed: Option<i32> = row.try_get("computed_minutes").map_err(read())?;
    let accepted: Option<i32> = row.try_get("accepted_minutes").map_err(read())?;
    let key = (
        row.try_get("employee_id").map_err(read())?,
        row.try_get("work_date").map_err(read())?,
        Decidable::from_db(&item).ok_or_else(AppError::internal)?,
    );
    let decision = StoredDecision {
        id: row.try_get("id").map_err(read())?,
        code: SheetDecisionCode::from_db(&code).ok_or_else(AppError::internal)?,
        computed_minutes: computed.map(i64::from),
        accepted_minutes: accepted.map(i64::from),
        facts: serde_json::from_value(facts).map_err(|_| AppError::internal())?,
        reason: row.try_get("reason").map_err(read())?,
        by: row.try_get("decided_by_membership_id").map_err(read())?,
        at: row.try_get("decided_at").map_err(read())?,
    };
    Ok((key, decision))
}

async fn opinions_of(
    tx: &mut TenantTx,
    sheet: Uuid,
    employees: &[Uuid],
) -> Result<HashMap<DayKey, StoredOpinion>, AppError> {
    type Line = (Uuid, NaiveDate, String, Option<String>, Uuid, DateTime<Utc>);
    let rows: Vec<Line> = sqlx::query_as(
        "SELECT employee_id, work_date, opinion, note, given_by_membership_id, updated_at FROM time_sheet_opinions \
         WHERE tenant_id = $1 AND sheet_id = $2 AND employee_id = ANY($3)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(sheet)
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read sheet opinions"))?;
    rows.into_iter()
        .map(|(employee, date, code, note, by, at)| {
            let code = SheetOpinionCode::from_db(&code).ok_or_else(AppError::internal)?;
            Ok((
                (employee, date, code.item()),
                StoredOpinion { code, note, by, at },
            ))
        })
        .collect()
}

async fn exclusions_of(
    tx: &mut TenantTx,
    sheet: Uuid,
    employees: &[Uuid],
) -> Result<HashMap<Uuid, StoredExclusion>, AppError> {
    let rows: Vec<(Uuid, String, Uuid, DateTime<Utc>)> = sqlx::query_as(
        "SELECT employee_id, reason, excluded_by_membership_id, excluded_at FROM time_sheet_exclusions \
         WHERE tenant_id = $1 AND sheet_id = $2 AND employee_id = ANY($3) AND ended_at IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(sheet)
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read sheet exclusions"))?;
    Ok(rows
        .into_iter()
        .map(|(employee, reason, by, at)| (employee, StoredExclusion { reason, by, at }))
        .collect())
}

/// The corrections that wait, one a day (the newest request wins).
async fn pending_corrections(
    tx: &mut TenantTx,
    employees: &[Uuid],
    scope: &Scope,
) -> Result<HashMap<(Uuid, NaiveDate), SheetPendingCorrection>, AppError> {
    type Line = (
        Uuid,
        NaiveDate,
        Uuid,
        Option<Uuid>,
        Option<DateTime<Utc>>,
        Option<DateTime<Utc>>,
    );
    let rows: Vec<Line> = sqlx::query_as(
        "SELECT employee_id, work_date, id, approval_request_id, check_in_at, check_out_at FROM time_corrections \
         WHERE tenant_id = $1 AND employee_id = ANY($2) AND work_date BETWEEN $3 AND $4 AND status = 'PENDING' \
         ORDER BY created_at, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(scope.from)
    .bind(scope.last)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read corrections that wait"))?;
    Ok(rows
        .into_iter()
        .map(|(employee, date, id, approval_request_id, at_in, at_out)| {
            (
                (employee, date),
                SheetPendingCorrection {
                    id,
                    approval_request_id,
                    check_in_at: at_in.map(Timestamp::from_datetime),
                    check_out_at: at_out.map(Timestamp::from_datetime),
                },
            )
        })
        .collect())
}

/// The overtime minutes accepted by decisions in force on days of `year`.
async fn accepted_in_year(
    tx: &mut TenantTx,
    employees: &[Uuid],
    year: i32,
) -> Result<HashMap<Uuid, i64>, AppError> {
    let first = NaiveDate::from_ymd_opt(year, 1, 1).ok_or_else(AppError::internal)?;
    let last = NaiveDate::from_ymd_opt(year, 12, 31).ok_or_else(AppError::internal)?;
    let rows: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT employee_id, COALESCE(SUM(accepted_minutes), 0)::bigint FROM time_sheet_decisions \
         WHERE tenant_id = $1 AND employee_id = ANY($2) AND work_date BETWEEN $3 AND $4 \
           AND item = 'OVERTIME' AND decision = 'ACCEPTED' AND ended_at IS NULL GROUP BY employee_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(first)
    .bind(last)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("sum accepted overtime"))?;
    Ok(rows.into_iter().collect())
}

/// The employees behind user memberships (a user without an employee record is missing).
async fn names_of(
    tx: &mut TenantTx,
    memberships: &[Uuid],
) -> Result<HashMap<Uuid, EmployeeRef>, AppError> {
    if memberships.is_empty() {
        return Ok(HashMap::new());
    }
    people::insights::refs_by_employee_or_membership(tx, memberships).await
}

/// The account owner may decide his own record (spec ux/15 §2).
async fn is_owner(tx: &mut TenantTx, caller: &Caller<'_>) -> Result<bool, AppError> {
    let Some(owner) = access::roles::find_role(tx, DefaultRole::Owner.code()).await? else {
        return Ok(false);
    };
    let roles = access::pools::roles_of(tx, caller.principal.membership_id).await?;
    Ok(roles.contains(&owner.id))
}

fn refusal(code: ErrorCode, field: &str, detail: &str, message: &str) -> AppError {
    AppError {
        code,
        message: message.to_owned(),
        details: vec![field_error(field, detail)],
    }
}

/// The permission of a write (held anywhere), then the sheet: the order of every write here.
async fn open_for_write(
    module: &Attendance,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    permission: Permission,
    entity: Uuid,
    month: (NaiveDate, NaiveDate),
) -> Result<(Grants, Scope), AppError> {
    let grants = caller.grants(tx, permission).await?;
    let scope = open_scope(module, tx, entity, month).await?;
    Ok((grants, scope))
}

#[cfg(test)]
mod tests {
    use access::Area;

    use super::*;

    #[test]
    fn a_reach_of_oneself_does_not_open_the_sheet() {
        let own = Grants::new([
            DataScope::OwnSelf,
            DataScope::OwnSelfIn(Area::LegalEntity(Uuid::nil())),
        ]);
        assert!(beyond_self(&own).is_empty());
        let team = Grants::new([DataScope::OwnSelf, DataScope::Team]);
        assert_eq!(beyond_self(&team).scopes(), [DataScope::Team]);
    }
}
