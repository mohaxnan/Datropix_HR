//! Which pay groups have an attendance sheet of their own for a month, and who stands on which sheet because of them (T-0288 S2): what
//! [`attendance::PayrollLocks::sheet_places`] answers.
//!
//! The days are those the runs count ([`crate::windows`]), never a second rule: a group whose days are not the calendar month has its
//! own sheet, whatever it takes attendance from; each person begins the day after the last day an earlier run covered him.
//! A month without a run that no run can count any more, because the group has a later one, goes to its last day on that sheet.
//! Somebody who came from such a group into one that counts the calendar month brings the days nobody counted: they stand
//! on the sheet of his legal entity ([`attendance::sheet::SheetPlaces::early`]).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use attendance::sheet::{GroupSheet, SheetOf, SheetPlaces};
use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use people::directory::EmployeeFacts;
use people::entities::entity_histories;
use uuid::Uuid;

use crate::query_failed;
use crate::windows::{OwnDays, Span, after, before, covered_to, month_end, next_day, own_days};

/// A pay group that may count other days than the calendar month.
type Candidate = (Uuid, Uuid, String, Option<String>);

/// The pay groups that have a cut-off day, or counted other days than the month in `month` or the one before it. None in most
/// companies: then this is all that is read.
async fn candidates(tx: &mut TenantTx, month: NaiveDate) -> Result<Vec<Candidate>, AppError> {
    sqlx::query_as(
        "SELECT g.id, g.legal_entity_id, g.name_ar, g.name_en FROM payroll_pay_groups g \
         WHERE g.tenant_id = $1 AND (g.cutoff_day IS NOT NULL \
           OR EXISTS (SELECT 1 FROM payroll_pay_group_windows w WHERE w.tenant_id = g.tenant_id AND w.pay_group_id = g.id \
                      AND w.month IN ($2, $3)) \
           OR EXISTS (SELECT 1 FROM payroll_runs r WHERE r.tenant_id = g.tenant_id AND r.pay_group_id = g.id \
                      AND r.period_start IN ($2, $3) AND NOT r.is_trial AND r.window_to IS NOT NULL)) \
         ORDER BY g.legal_entity_id, g.name_ar, g.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(month)
    .bind(before(month))
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find the pay groups with other days than the month"))
}

/// See the module. `month` = the first day of the month.
pub(crate) async fn of_month(tx: &mut TenantTx, month: NaiveDate) -> Result<SheetPlaces, AppError> {
    let candidates = candidates(tx, month).await?;
    if candidates.is_empty() {
        return Ok(SheetPlaces::default());
    }
    let whole = (month, month_end(month));
    let mut windows: HashMap<Uuid, Option<OwnDays>> = HashMap::new();
    for (group, ..) in &candidates {
        windows.insert(*group, own_days(tx, *group, month).await?);
    }
    // From the month before on: who stands in a window, and who left such a group.
    let people = people::directory::employees_employed_between(tx, before(month), whole.1).await?;
    let now = groups_in(tx, month, &people).await?;
    let earlier = groups_in(tx, before(month), &people).await?;

    let mut own: BTreeMap<Uuid, Vec<&EmployeeFacts>> = BTreeMap::new();
    let mut came: BTreeMap<(Uuid, Uuid), Vec<Uuid>> = BTreeMap::new();
    for person in &people {
        let Some((entity, group)) = now.get(&person.id).copied() else {
            continue;
        };
        if windows.get(&group).is_some_and(Option::is_some) {
            own.entry(group).or_default().push(person);
        } else if person.hire_date < month
            && earlier
                .get(&person.id)
                .is_some_and(|(_, left)| *left != group && windows.contains_key(left))
        {
            came.entry((entity, group)).or_default().push(person.id);
        }
    }

    let mut places = SheetPlaces::default();
    for (group, entity, name_ar, name_en) in candidates {
        let Some(OwnDays {
            days: window,
            passed,
        }) = windows.get(&group).copied().flatten()
        else {
            continue;
        };
        let members = own.remove(&group).unwrap_or_default();
        let ends = if passed {
            counted_next(tx, group, month, &members).await?
        } else {
            HashMap::new()
        };
        let before_him: Vec<Uuid> = members
            .iter()
            .filter(|one| one.hire_date < month)
            .map(|one| one.id)
            .collect();
        let covered = covered_to(tx, (entity, group, month), &before_him).await?;
        let mut days: HashMap<Uuid, Span> = HashMap::new();
        for person in members {
            places.elsewhere.insert(person.id);
            let from = covered.get(&person.id).map_or(window.0, |to| next_day(*to));
            let to = ends
                .get(&person.id)
                .map_or(window.1, |to| window.1.min(*to));
            let employed = person.hire_date <= to
                && person.end_date.is_none_or(|end| end >= from)
                && from <= to;
            if employed {
                days.insert(person.id, (from, to));
            }
        }
        // A group that pays nobody has no sheet to confirm, but it is known.
        places.groups.push(GroupSheet {
            group,
            entity,
            name_ar,
            name_en,
            from: window.0,
            to: window.1,
            people: days,
        });
    }
    for ((entity, group), employees) in came {
        let covered = covered_to(tx, (entity, group, month), &employees).await?;
        for (employee, to) in covered {
            let first = next_day(to);
            if first < month {
                places.early.insert(employee, (entity, first));
            }
        }
    }
    Ok(places)
}

/// The last day before those his next group counts, of each of `members` of `group` who is in another one in the month after `month` and
/// brings days there: they stand on the sheet of that one.
async fn counted_next(
    tx: &mut TenantTx,
    group: Uuid,
    month: NaiveDate,
    members: &[&EmployeeFacts],
) -> Result<HashMap<Uuid, NaiveDate>, AppError> {
    let members: Vec<EmployeeFacts> = members.iter().map(|one| (*one).clone()).collect();
    let mut moved: BTreeMap<(Uuid, Uuid), Vec<Uuid>> = BTreeMap::new();
    for (employee, to) in groups_in(tx, after(month), &members).await? {
        if to.1 != group {
            moved.entry(to).or_default().push(employee);
        }
    }
    let mut ends = HashMap::new();
    for ((entity, to), employees) in moved {
        let covered = covered_to(tx, (entity, to, after(month)), &employees).await?;
        // A group that never ran covered nobody: then his new one counts him from its own first day, like everybody in it (q1106-16).
        let own = own_days(tx, to, after(month)).await?;
        if let Some(end) = own.and_then(|own| own.days.0.pred_opt()) {
            ends.extend(employees.into_iter().map(|one| (one, end)));
        }
        ends.extend(covered);
    }
    Ok(ends)
}

/// The sheet on which the people of the pay group `group` of `entity` stand in the month starting `month`.
pub(crate) async fn sheet_of(
    tx: &mut TenantTx,
    (entity, group): (Uuid, Uuid),
    month: NaiveDate,
) -> Result<SheetOf, AppError> {
    let own = own_days(tx, group, month).await?.is_some();
    Ok(SheetOf {
        entity,
        group: own.then_some(group),
    })
}

/// The legal entity and the pay group of each of `people` in the month starting `month`, by where he was employed then.
async fn groups_in(
    tx: &mut TenantTx,
    month: NaiveDate,
    people: &[EmployeeFacts],
) -> Result<HashMap<Uuid, (Uuid, Uuid)>, AppError> {
    let histories = entity_histories(tx, people).await?;
    let end = month_end(month);
    let employed: Vec<(Uuid, Uuid)> = people
        .iter()
        .filter(|person| person.hire_date <= end)
        .filter_map(|person| {
            let day = person.end_date.map_or(end, |last| last.min(end));
            Some((person.id, histories.get(&person.id)?.on(day)))
        })
        .collect();
    let entities: HashSet<Uuid> = employed.iter().map(|(_, entity)| *entity).collect();
    let mut defaults = HashMap::new();
    for entity in entities.into_iter().collect::<BTreeSet<_>>() {
        let default = crate::pay_groups::default_group(tx, entity).await?;
        defaults.insert(entity, default);
    }
    let groups = crate::pay_groups::groups_of_people(tx, month, &employed, &defaults).await?;
    Ok(employed
        .into_iter()
        .filter_map(|(employee, entity)| Some((employee, (entity, *groups.get(&employee)?))))
        .collect())
}
