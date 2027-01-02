//! Who a pay group pays, and who could join it (T-0280 S1, T-0250 S4, q976-1): the list behind the page "people of the
//! group". It only reads; the move itself is [`crate::pay_groups::place`].
//!
//! - The people are judged for ONE month, by the rule of the runs ([`crate::pay_groups::employee_groups_at`]): the month
//!   the group runs next when none is asked for. A list for today's date would name people the next run does not pay.
//! - `movable_from` says beside each person what `place` would answer, so nobody learns of a refusal from the try.

use std::collections::{HashMap, HashSet};

use access::Caller;
use chrono::{Datelike, Months, NaiveDate};
use db::TenantTx;
use kernel::{AppError, EmployeeRef, PageInfo, PageRequest};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::group_rights::{GroupRight, holds, on_group};
use crate::open_payments::{matches, needle};
use crate::pay_groups::{default_group, employee_groups_at, find, month_of};
use crate::run_people::{FilterNames, RunPeople, RunPeopleText, values};
use crate::runs::RunStatus;
use crate::{Payroll, RUN_MANAGE, invalid, query_failed};

/// Whom to list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PayGroupPeopleFilter {
    /// Whom the group pays in that month.
    #[default]
    Members,
    /// The other employees of its legal entity, employed in that month or later: who can be added.
    Others,
}

/// What to list.
#[derive(Debug, Clone, Default)]
pub struct PayGroupMemberFilter {
    /// `YYYY-MM`; None = the month the group runs next.
    pub month: Option<String>,
    pub who: PayGroupPeopleFilter,
    /// Part of the name or the employee number.
    pub q: Option<String>,
    /// Only whom one of these groups pays in that month: ids, comma-separated.
    pub from_groups: Option<String>,
    /// Only these people, by their record of today.
    pub people: RunPeopleText,
}

/// What the request calls the filters of [`PayGroupMemberFilter::people`].
const FILTERS: FilterNames = FilterNames {
    department: "org_unit_id",
    location: "work_location_id",
    job_title: "job_title_id",
    payment: "payment_method",
    employment_kind: "employment_type",
    business_unit: "business_unit_id",
    insurance: "insurance",
};

/// What the request calls [`PayGroupMemberFilter::from_groups`].
const FROM_GROUPS: &str = "from_pay_group_id";

/// A move that is stored already and has not begun in that month.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayGroupNextMove {
    pub pay_group_id: Uuid,
    /// `YYYY-MM`.
    pub from_month: String,
}

/// Why an employee cannot be moved now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PayGroupNotMovable {
    /// The group is turned off: nobody is placed in it.
    GroupOff,
    /// A move that is stored already comes first (`next_move`).
    LaterMove,
    /// His last day is before the first month that is free.
    LeavesBefore,
}

/// An employee and the group that pays him.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayGroupPerson {
    pub employee: EmployeeRef,
    /// The department (org unit); null when none is set.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub org_unit_name_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub org_unit_name_en: Option<String>,
    /// The group that pays him in `month`. Send it as `expected_pay_group_id` when he is moved.
    pub pay_group_id: Uuid,
    /// `YYYY-MM`: placed in that group from this month on; null = he was never placed, the default group pays him.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub since_month: Option<String>,
    /// His next move; null = none is stored.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub next_move: Option<PayGroupNextMove>,
    /// `YYYY-MM`: the first month, `month` or later, from which he can be moved: OTHERS into this group, MEMBERS back to the
    /// default group of the legal entity. Null = not possible (a later move is stored, he leaves before, the group is
    /// turned off) or, for the members of the default group, nothing to go back to: ask the other group with OTHERS. Null too
    /// for a reader without payroll.run.manage and people.employee.read, since it tells who leaves and when (q1048-1).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub movable_from: Option<String>,
    /// Why `movable_from` is null (T-0280 S6b); null too when it is stated, for a member of the default group, who has
    /// nothing to go back to, and for a reader who is not told `movable_from`. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub not_movable: Option<PayGroupNotMovable>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayGroupPersonPage {
    /// `YYYY-MM`: the month the list is about.
    pub month: String,
    /// How many match, on all pages.
    pub total: i64,
    /// By employee number.
    pub items: Vec<PayGroupPerson>,
    pub page: PageInfo,
}

/// The month each group runs next: that of its latest live run while it is open, the one after it once it is locked or
/// skipped, and this month for a group that never ran.
pub(crate) struct NextMonths {
    of: HashMap<Uuid, NaiveDate>,
    never_ran: NaiveDate,
}

/// The month a group without a run runs first: this one.
pub(crate) fn first_of_new_group(today: NaiveDate) -> NaiveDate {
    today.with_day(1).unwrap_or(today)
}

impl NextMonths {
    /// One query, however many groups there are.
    pub(crate) async fn of(
        tx: &mut TenantTx,
        groups: &[Uuid],
        today: NaiveDate,
    ) -> Result<Self, AppError> {
        let latest: Vec<(Uuid, NaiveDate, String)> = sqlx::query_as(
            "SELECT DISTINCT ON (pay_group_id) pay_group_id, period_start, status FROM payroll_runs \
             WHERE tenant_id = $1 AND pay_group_id = ANY($2) AND NOT is_trial ORDER BY pay_group_id, period_start DESC",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(groups)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("find the latest run of pay groups"))?;
        let next = |(group, start, status): (Uuid, NaiveDate, String)| {
            let month = match RunStatus::from_db(&status) {
                Some(RunStatus::Locked | RunStatus::Skipped) => after(start),
                _ => start,
            };
            (group, month)
        };
        Ok(NextMonths {
            of: latest.into_iter().map(next).collect(),
            never_ran: first_of_new_group(today),
        })
    }

    pub(crate) fn month(&self, group: Uuid) -> NaiveDate {
        self.of.get(&group).copied().unwrap_or(self.never_ran)
    }
}

/// May the caller know who leaves, and when? Only who moves people (`payroll.run.manage`) or reads their files
/// (`people.employee.read`). Everybody else gets no list, number or hint about a month after the one the group runs next: the
/// difference to the month before names the leaver (q1048-1, q1048-3).
pub(crate) async fn knows_leavers(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
) -> Result<bool, AppError> {
    Ok(holds(tx, caller, RUN_MANAGE).await? || holds(tx, caller, people::EMPLOYEE_READ).await?)
}

pub(crate) fn after(month: NaiveDate) -> NaiveDate {
    month.checked_add_months(Months::new(1)).unwrap_or(month)
}

/// A run of the legal entity from the month of the list on.
struct OpenedMonth {
    group: Uuid,
    start: NaiveDate,
    trial: bool,
}

/// The first month from `month` on that [`crate::pay_groups::place`] accepts for a move from `old` to `target`, by the
/// same three rules: no run of either group from then up to his next move, no live run of the new group later on, and
/// still employed (`last_day`).
fn movable_from(
    month: NaiveDate,
    (old, target): (Uuid, Uuid),
    next: Option<NaiveDate>,
    last_day: Option<NaiveDate>,
    runs: &[OpenedMonth],
) -> Result<NaiveDate, PayGroupNotMovable> {
    let first = runs
        .iter()
        .filter(|run| {
            let before_his_next_move = next.is_none_or(|next| run.start < next);
            ((run.group == old || run.group == target) && before_his_next_move)
                || (run.group == target && !run.trial)
        })
        .map(|run| after(run.start))
        .max()
        .unwrap_or(month);
    if next.is_some_and(|next| first >= next) {
        return Err(PayGroupNotMovable::LaterMove);
    }
    if last_day.is_some_and(|day| day < first) {
        return Err(PayGroupNotMovable::LeavesBefore);
    }
    Ok(first)
}

/// The people of the group in a month, or the others of its legal entity. MEMBERS needs `payroll.run.read` or a role in
/// this group; OTHERS needs `payroll.run.manage`, the right to move them. Who leaves, and when, is only for a reader with
/// `payroll.run.manage` or `people.employee.read`: the others get no `movable_from` and no month after the next run
/// (q1048-1). 404 unknown group; 400 `month` INVALID_FORMAT, OUT_OF_RANGE (after that month, for them),
/// `q` TOO_LONG, a filter of `people` INVALID_VALUE (also an org unit, a work location or a business unit the company does not have) or
/// TOO_MANY; `from_pay_group_id` the same (INVALID_VALUE also for a group of another legal entity).
pub async fn list(
    module: &Payroll,
    caller: &Caller<'_>,
    pay_group_id: Uuid,
    filter: &PayGroupMemberFilter,
    page: &PageRequest,
) -> Result<PayGroupPersonPage, AppError> {
    let wanted = needle(filter.q.as_deref())?;
    let only = RunPeople::read_named(&filter.people, &FILTERS)?;
    let from_groups: Vec<Uuid> = values(FROM_GROUPS, filter.from_groups.as_deref(), |id| {
        id.parse().ok()
    })?;
    let month = filter
        .month
        .as_deref()
        .map(|month| {
            attendance::report::parse_month(month)
                .map(|(from, _)| from)
                .ok_or_else(|| invalid("month", "INVALID_FORMAT"))
        })
        .transpose()?;
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    match filter.who {
        PayGroupPeopleFilter::Members => {
            on_group(&mut tx, caller, GroupRight::View, pay_group_id).await?;
        }
        PayGroupPeopleFilter::Others => caller.require(&mut tx, RUN_MANAGE).await?,
    }
    let group = find(&mut tx, pay_group_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    if !only.everybody() {
        let (units, locations, business) = only.places();
        let (units, locations, business) =
            people::payroll::places_known(&mut tx, &units, &locations, &business).await?;
        for (known, field) in [
            (units, FILTERS.department),
            (locations, FILTERS.location),
            (business, FILTERS.business_unit),
        ] {
            if !known {
                return Err(invalid(field, "INVALID_VALUE"));
            }
        }
    }
    let entity = group.legal_entity_id;
    if !from_groups.is_empty() {
        let known = crate::pay_groups::all(&mut tx, Some(entity)).await?;
        if !from_groups
            .iter()
            .all(|id| known.iter().any(|one| one.id == *id))
        {
            return Err(invalid(FROM_GROUPS, "INVALID_VALUE"));
        }
    }
    let knows_leavers = knows_leavers(&mut tx, caller).await?;
    let month = match month {
        Some(month) if knows_leavers => month,
        asked => {
            let next = NextMonths::of(&mut tx, &[pay_group_id], module.today())
                .await?
                .month(pay_group_id);
            if asked.is_some_and(|month| month > next) {
                return Err(invalid("month", "OUT_OF_RANGE"));
            }
            asked.unwrap_or(next)
        }
    };
    let last = after(month).pred_opt().ok_or_else(AppError::internal)?;
    let members = filter.who == PayGroupPeopleFilter::Members;
    let to = if members {
        last
    } else {
        NaiveDate::from_ymd_opt(9999, 12, 31).ok_or_else(AppError::internal)?
    };
    let default = default_group(&mut tx, entity).await?;
    let mut people =
        people::payroll::employees_for_period(&mut tx, entity, month, to, None).await?;
    let ids: Vec<Uuid> = people.iter().map(|person| person.id).collect();
    let groups = employee_groups_at(&mut tx, entity, month, &ids).await?;
    people.retain(|person| (groups.get(&person.id) == Some(&pay_group_id)) == members);
    if !from_groups.is_empty() {
        let of = |id: &Uuid| groups.get(id).is_some_and(|one| from_groups.contains(one));
        people.retain(|person| of(&person.id));
    }

    if !only.everybody() {
        let ids: Vec<Uuid> = people.iter().map(|person| person.id).collect();
        let found: HashSet<Uuid> = people::payroll::row_facts(&mut tx, &ids)
            .await?
            .iter()
            .filter(|facts| only.has(facts))
            .map(|facts| facts.employee_id)
            .collect();
        people.retain(|person| found.contains(&person.id));
    }

    // Every person of the list is named, because the search and the count need it; the rest is read for the page.
    let ids: Vec<Uuid> = people.iter().map(|person| person.id).collect();
    let mut names: HashMap<Uuid, EmployeeRef> = people::insights::employee_refs(&mut tx, &ids)
        .await?
        .into_iter()
        .map(|name| (name.id, name))
        .filter(|(_, name)| {
            let texts = [
                name.employee_code.as_str(),
                &name.full_name_ar,
                &name.full_name_en,
            ];
            matches(wanted.as_deref(), texts)
        })
        .collect();
    people.retain(|person| names.contains_key(&person.id));
    let total = i64::try_from(people.len()).unwrap_or(i64::MAX);
    let (people, page) = page_of(people, page, |person| person.id)?;

    let ids: Vec<Uuid> = people.iter().map(|person| person.id).collect();
    let mut units: HashMap<Uuid, (String, String)> = people::payroll::row_facts(&mut tx, &ids)
        .await?
        .into_iter()
        .filter_map(|facts| Some((facts.employee_id, facts.org_unit?)))
        .collect();
    let moves: Vec<(Uuid, NaiveDate, Uuid, Uuid)> = sqlx::query_as(
        "SELECT employee_id, from_month, legal_entity_id, pay_group_id FROM payroll_pay_group_members \
         WHERE tenant_id = $1 AND employee_id = ANY($2) ORDER BY employee_id, from_month",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&ids)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("read the pay group moves of employees"))?;
    let runs: Vec<OpenedMonth> = sqlx::query_as::<_, (Uuid, NaiveDate, bool)>(
        "SELECT pay_group_id, period_start, is_trial FROM payroll_runs \
         WHERE tenant_id = $1 AND legal_entity_id = $2 AND period_start >= $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(entity)
    .bind(month)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("read the opened months of a legal entity"))?
    .into_iter()
    .map(|(group, start, trial)| OpenedMonth {
        group,
        start,
        trial,
    })
    .collect();
    // A default group may have been made just now.
    tx.commit().await?;

    let target = if members { default } else { pay_group_id };
    let items = people
        .into_iter()
        .map(|person| {
            let current = groups.get(&person.id).copied().unwrap_or(default);
            let his = || moves.iter().filter(|(employee, ..)| *employee == person.id);
            let since = his()
                .rfind(|(_, from, ..)| *from <= month)
                .filter(|(_, _, of, _)| *of == entity)
                .map(|(_, from, ..)| month_of(*from));
            let next = his().find(|(_, from, ..)| *from > month);
            let (movable, not_movable) = if current == target || !knows_leavers {
                (None, None)
            } else if !members && !group.active {
                (None, Some(PayGroupNotMovable::GroupOff))
            } else {
                let from = next.map(|(_, from, ..)| *from);
                match movable_from(month, (current, target), from, person.end_date, &runs) {
                    Ok(first) => (Some(first), None),
                    Err(why) => (None, Some(why)),
                }
            };
            let (org_unit_name_ar, org_unit_name_en) = units.remove(&person.id).unzip();
            Ok(PayGroupPerson {
                employee: names.remove(&person.id).ok_or_else(AppError::internal)?,
                org_unit_name_ar,
                org_unit_name_en,
                pay_group_id: current,
                since_month: since,
                next_move: next.map(|(_, from, _, group)| PayGroupNextMove {
                    pay_group_id: *group,
                    from_month: month_of(*from),
                }),
                movable_from: movable.map(month_of),
                not_movable,
            })
        })
        .collect::<Result<Vec<_>, AppError>>()?;
    Ok(PayGroupPersonPage {
        month: month_of(month),
        total,
        items,
        page,
    })
}

/// The page of `items` after the one the cursor names. 400 `cursor` INVALID_VALUE when that one is no longer in the list:
/// the reader begins again, instead of missing somebody.
pub(crate) fn page_of<T, K: std::fmt::Display>(
    mut items: Vec<T>,
    page: &PageRequest,
    id: impl Fn(&T) -> K,
) -> Result<(Vec<T>, PageInfo), AppError> {
    if let Some(cursor) = page.cursor.as_deref() {
        let bad = || invalid("cursor", "INVALID_VALUE");
        let at = items
            .iter()
            .position(|item| id(item).to_string() == cursor)
            .ok_or_else(bad)?;
        items.drain(..=at);
    }
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let more = items.len() > limit;
    items.truncate(limit);
    let page = match items.last() {
        Some(last) if more => {
            PageInfo::more(id(last).to_string()).map_err(|_| AppError::internal())?
        }
        _ => PageInfo::last(),
    };
    Ok((items, page))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn month(m: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2027, m, 1).unwrap()
    }

    #[test]
    fn the_first_month_of_a_move_follows_the_rules_of_placing() {
        let (old, new, other) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        let run = |group, m, trial| OpenedMonth {
            group,
            start: month(m),
            trial,
        };
        let first = |next: Option<u32>, last_day: Option<NaiveDate>, runs: &[OpenedMonth]| {
            movable_from(month(1), (old, new), next.map(month), last_day, runs)
        };
        assert_eq!(first(None, None, &[]), Ok(month(1)));
        assert_eq!(first(None, None, &[run(other, 5, false)]), Ok(month(1)));
        // A run of either group is over before the move begins.
        assert_eq!(first(None, None, &[run(old, 1, false)]), Ok(month(2)));
        assert_eq!(first(None, None, &[run(new, 2, true)]), Ok(month(3)));
        // Up to his next move only, unless it is a live run of the new group.
        assert_eq!(first(Some(3), None, &[run(old, 4, false)]), Ok(month(1)));
        assert_eq!(first(Some(3), None, &[run(new, 4, true)]), Ok(month(1)));
        assert_eq!(
            first(Some(3), None, &[run(new, 4, false)]),
            Err(PayGroupNotMovable::LaterMove)
        );
        assert_eq!(
            first(Some(2), None, &[run(old, 1, false)]),
            Err(PayGroupNotMovable::LaterMove)
        );
        // Nobody is moved into a month after his last day.
        let last = NaiveDate::from_ymd_opt(2027, 1, 20);
        assert_eq!(first(None, last, &[]), Ok(month(1)));
        assert_eq!(
            first(None, last, &[run(old, 1, false)]),
            Err(PayGroupNotMovable::LeavesBefore)
        );
    }

    #[test]
    fn a_page_goes_on_after_the_last_one_shown() {
        let ids: Vec<Uuid> = (1..=5).map(Uuid::from_u128).collect();
        let page = |cursor: Option<&str>| {
            let request = PageRequest {
                limit: 2,
                cursor: cursor.map(str::to_owned),
            };
            page_of(ids.clone(), &request, |id| *id)
        };
        let (first, info) = page(None).unwrap();
        assert_eq!(first, ids[..2]);
        let (second, info) = page(info.next_cursor()).unwrap();
        assert_eq!(second, ids[2..4]);
        let (third, info) = page(info.next_cursor()).unwrap();
        assert_eq!((third.as_slice(), info.has_more()), (&ids[4..], false));
        assert!(page(Some("nonsense")).is_err());
        assert!(page(Some("00000000000000000000000000000009")).is_err());
    }
}
