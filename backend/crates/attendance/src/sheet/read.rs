//! Reading the sheet: the header with its counts, the people with their totals, and the rows. All
//! three need `time.attendance.read` beyond one's own record and show only the people in reach.

use std::collections::{BTreeMap, HashMap, HashSet};

use access::{Caller, DataScope, Grants};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, EmployeeRef, PageInfo, PageRequest, Timestamp};
use tenancy::settings::SheetPolicy;
use uuid::Uuid;

use super::days::{Decidable, SheetDay};
use super::{
    Person, Records, Scope, SheetCounts, SheetDecision, SheetDecisionCode, SheetEmployee,
    SheetEmployeePage, SheetEmployeeState, SheetExclusion, SheetItem, SheetItemGroup,
    SheetItemPage, SheetItemSort, SheetItemState, SheetItemType, SheetOf, SheetOpinion,
    SheetOpinionCode, SheetOvertime, SheetPayGroup, SheetPendingLeave, SheetStatus,
    SheetSuspiciousDay, SheetTeamReview, SheetTotals, StoredExclusion, TimeSheet, confirm, covers,
    covers_all, differences, mask_of, month_of, month_text, names_of, open_scope, people_of,
    read_grants, records_of,
};
use crate::{Attendance, LeaveMask, PendingLeave, invalid, query_failed};

/// The most people a name search may match.
const SEARCH_LIMIT: i64 = 5_000;

/// Which people of the sheet to list.
#[derive(Debug, Clone, Default)]
pub struct PeopleFilter {
    pub org_unit_id: Option<Uuid>,
    pub state: Option<SheetEmployeeState>,
    pub q: Option<String>,
}

/// Which rows to list.
#[derive(Debug, Clone, Default)]
pub struct ItemFilter {
    pub group: Option<SheetItemGroup>,
    pub item_type: Option<SheetItemType>,
    pub state: Option<SheetItemState>,
    pub org_unit_id: Option<Uuid>,
    pub employee_id: Option<Uuid>,
    pub opinion: Option<SheetOpinionCode>,
    pub q: Option<String>,
    pub sort: SheetItemSort,
}

// --- rows -----------------------------------------------------------------------------------------

/// One row before it goes on the wire.
#[derive(Clone, Copy)]
pub(super) struct Line<'a> {
    pub(super) person: &'a Person,
    pub(super) day: &'a SheetDay,
    pub(super) item_type: SheetItemType,
    pub(super) state: SheetItemState,
    pub(super) day_changed: bool,
}

impl Line<'_> {
    /// What is decided on the row; a correction is decided in its approval request.
    pub(super) fn decidable(&self) -> Option<Decidable> {
        match self.item_type {
            SheetItemType::Absence | SheetItemType::LeavePending => Some(Decidable::Absence),
            SheetItemType::MissingPunch => Some(Decidable::MissingPunch),
            SheetItemType::Overtime => Some(Decidable::Overtime),
            SheetItemType::NoPattern => Some(Decidable::NoPattern),
            SheetItemType::Policy => Some(Decidable::Policy),
            SheetItemType::CorrectionPending => None,
        }
    }

    fn open(&self) -> bool {
        self.state == SheetItemState::Open
    }
}

pub(super) fn pending_leave_on(
    records: &Records,
    employee: Uuid,
    date: NaiveDate,
) -> Option<&PendingLeave> {
    records
        .leaves
        .get(&employee)?
        .iter()
        .find(|leave| leave.start <= date && date <= leave.end)
}

/// The rows of one person, oldest day first; none when he is left out of the sheet.
pub(super) fn lines_of<'a>(person: &'a Person, records: &'a Records) -> Vec<Line<'a>> {
    let employee = person.facts.id;
    if records.exclusions.contains_key(&employee) {
        return Vec::new();
    }
    let days = records.days.get(&employee).into_iter().flatten();
    days.flat_map(|day| {
        rows_of_day(employee, day, records).into_iter().map(
            move |(item_type, state, day_changed)| Line {
                person,
                day,
                item_type,
                state,
                day_changed,
            },
        )
    })
    .collect()
}

/// The rows of one day of `employee`: type, state, and whether the day changed since the answer.
pub(super) fn rows_of_day(
    employee: Uuid,
    day: &SheetDay,
    records: &Records,
) -> Vec<(SheetItemType, SheetItemState, bool)> {
    let mut rows = Vec::new();
    for item in Decidable::ALL {
        // An approved short absence that settled the day stays in the list, without minutes.
        let excused = item == Decidable::Policy && day.excused_minutes > 0;
        if !day.has(item) && !excused {
            continue;
        }
        let item_type = match item {
            Decidable::Absence if pending_leave_on(records, employee, day.date).is_some() => {
                SheetItemType::LeavePending
            }
            Decidable::Absence => SheetItemType::Absence,
            Decidable::MissingPunch => SheetItemType::MissingPunch,
            Decidable::Overtime => SheetItemType::Overtime,
            Decidable::NoPattern => SheetItemType::NoPattern,
            Decidable::Policy => SheetItemType::Policy,
        };
        // Nothing is deducted for an exempt day, so its absence and its missing punch ask nobody (T-0284). A leave that waits may
        // still cost something.
        let costs_nothing = day.deduction_exempt
            && matches!(
                item_type,
                SheetItemType::Absence | SheetItemType::MissingPunch
            );
        let settled = costs_nothing
            || item == Decidable::Policy
            || (item == Decidable::Overtime && day.overtime_accepted_by_pattern);
        let state = if records.decision(employee, day, item).is_some() {
            SheetItemState::Decided
        } else if settled || records.frozen {
            SheetItemState::Settled
        } else {
            SheetItemState::Open
        };
        rows.push((item_type, state, records.day_changed(employee, day, item)));
    }
    if records.corrections.contains_key(&(employee, day.date)) {
        rows.push((
            SheetItemType::CorrectionPending,
            SheetItemState::Open,
            false,
        ));
    }
    rows
}

/// The judged month of one person with the decisions applied.
pub(super) fn totals_of(person: &Person, records: &Records) -> SheetTotals {
    let employee = person.facts.id;
    let mut totals = SheetTotals::default();
    for day in records.days.get(&employee).into_iter().flatten() {
        let decided = |item| records.decision(employee, day, item);
        if day.scheduled() {
            totals.scheduled_days += 1;
        }
        match day.status {
            crate::compute::DayStatus::Present => totals.present_days += 1,
            crate::compute::DayStatus::OnLeave => totals.leave_days += 1,
            crate::compute::DayStatus::Absent => {
                let excused = decided(Decidable::Absence)
                    .is_some_and(|d| d.code == SheetDecisionCode::Excused);
                if excused {
                    totals.excused_days += 1;
                } else {
                    totals.absent_days += 1;
                }
            }
            _ => {}
        }
        if day.missing_punch {
            totals.missing_punch_days += 1;
        }
        totals.deduction_exempt_days += i64::from(day.deduction_exempt);
        if decided(Decidable::Policy).is_some() {
            totals.waived_minutes += day.late_minutes + day.early_leave_minutes + day.short_minutes;
        } else {
            totals.late_minutes += day.late_minutes;
            totals.early_leave_minutes += day.early_leave_minutes;
            totals.short_minutes += day.short_minutes;
        }
        totals.excused_minutes += day.excused_minutes;
        match decided(Decidable::Overtime) {
            Some(decision) => {
                let accepted = decision.accepted_minutes.unwrap_or(0);
                totals.overtime_accepted_minutes += accepted;
                totals.overtime_refused_minutes +=
                    decision.computed_minutes.unwrap_or(0) - accepted;
            }
            None if day.overtime_accepted_by_pattern => {
                totals.overtime_accepted_minutes += day.overtime_minutes;
            }
            None => totals.overtime_waiting_minutes += day.overtime_minutes,
        }
    }
    totals
}

pub(super) fn count(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

pub(super) fn counts_of(people: &[Person], records: &Records) -> SheetCounts {
    let mut counts = SheetCounts {
        employees: count(people.len()),
        ..SheetCounts::default()
    };
    for person in people {
        if records.exclusions.contains_key(&person.facts.id) {
            counts.excluded += 1;
            continue;
        }
        let mut open = 0;
        for line in lines_of(person, records) {
            if line.item_type == SheetItemType::Policy {
                counts.policy += 1;
                continue;
            }
            if !line.open() {
                continue;
            }
            open += 1;
            counts.must_items += i64::from(line.item_type.must_decide());
            counts.day_changed_items += i64::from(line.day_changed);
            match line.item_type {
                SheetItemType::Absence => counts.absence += 1,
                SheetItemType::LeavePending => counts.leave_pending += 1,
                SheetItemType::MissingPunch => counts.missing_punch += 1,
                SheetItemType::Overtime => counts.overtime += 1,
                SheetItemType::CorrectionPending => counts.correction_pending += 1,
                SheetItemType::NoPattern => counts.no_pattern += 1,
                SheetItemType::Policy => {}
            }
        }
        counts.open_items += open;
        if open > 0 {
            counts.needs_decision += 1;
        } else {
            counts.clear += 1;
        }
    }
    counts
}

/// Days on which more than half of the scheduled people have no punch: the device may have been
/// down (spec ux/15 §4).
fn suspicious_days(people: &[Person], records: &Records) -> Vec<SheetSuspiciousDay> {
    let mut days: BTreeMap<NaiveDate, (i64, i64)> = BTreeMap::new();
    for person in people {
        if records.exclusions.contains_key(&person.facts.id) {
            continue;
        }
        for day in records.days.get(&person.facts.id).into_iter().flatten() {
            if day.scheduled() {
                let entry = days.entry(day.date).or_default();
                entry.0 += 1;
                entry.1 += i64::from(!day.has_punch());
            }
        }
    }
    days.into_iter()
        .filter(|(_, (scheduled, without))| without * 2 > *scheduled)
        .map(|(date, (scheduled, without_punch))| SheetSuspiciousDay {
            date: CivilDate::from_naive(date),
            scheduled,
            without_punch,
        })
        .collect()
}

// --- the sheet ------------------------------------------------------------------------------------

/// The header of the sheet: status, counts, policy, reviewed teams.
pub async fn sheet(
    module: &Attendance,
    caller: &Caller<'_>,
    of: impl Into<SheetOf>,
    month: &str,
) -> Result<TimeSheet, AppError> {
    let of = of.into();
    let range = month_of(month)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let grants = read_grants(module, &mut tx, caller, of).await?;
    let scope = open_scope(module, &mut tx, of, range).await?;
    let mut people = people_of(&mut tx, caller, &scope, None).await?;
    let everyone = covers_all(&grants, caller, &people);
    people.retain(|person| covers(&grants, caller, person));
    let records = records_of(module, &mut tx, &scope, &people).await?;
    let mut sheet = header(module, &mut tx, caller, &scope, &grants, &people, &records).await?;
    if everyone && scope.version().is_none() {
        sheet.facts_key = Some(confirm::facts_key(&mut tx, &scope, &people, &records).await?);
    }
    tx.commit().await?;
    Ok(sheet)
}

/// The header for `people`, who are in reach; without the `facts_key`.
pub(super) async fn header(
    module: &Attendance,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    scope: &Scope,
    grants: &Grants,
    people: &[Person],
    records: &Records,
) -> Result<TimeSheet, AppError> {
    let team_reviews = team_reviews(tx, caller, scope, grants, people).await?;
    let confirmed = scope.version();
    let confirmed_by = match confirmed {
        Some(version) => names_of(tx, &[version.by]).await?.remove(&version.by),
        None => None,
    };
    let pay_run_state = module
        .payroll_locks
        .sheet_run_state(tx, scope.of(), scope.month, false)
        .await?;
    let differences = differences::counts(tx, caller, grants, scope).await?;

    let any_day = scope.last >= scope.from;
    let punched = people
        .iter()
        .filter_map(|p| records.days.get(&p.facts.id))
        .flatten()
        .any(SheetDay::has_punch);
    let versions = scope.stored.map_or(0, |s| s.version_count);
    // A confirmed sheet keeps its policy, but a pay run asks the setting at each calculation (T-0149 part 4b).
    let chosen = tenancy::settings::sheet_policy(tx).await?.attendance_source;
    let pay_group = match scope.group {
        None => None,
        Some(id) => {
            let places = module.payroll_locks.sheet_places(tx, scope.month).await?;
            let group = places.groups.iter().find(|group| group.group == id);
            Some(SheetPayGroup::of(group.ok_or_else(AppError::internal)?))
        }
    };
    Ok(TimeSheet {
        legal_entity_id: scope.entity,
        pay_group,
        month: month_text(scope.month),
        from: CivilDate::from_naive(scope.from),
        to: CivilDate::from_naive(scope.to),
        computed_to: any_day.then(|| CivilDate::from_naive(scope.last)),
        closes_on: CivilDate::from_naive(scope.closes_on),
        status: if confirmed.is_some() {
            SheetStatus::Confirmed
        } else {
            SheetStatus::Open
        },
        month_running: scope.last < scope.closes_on,
        reopened: versions > 0 && confirmed.is_none(),
        version_no: (versions > 0).then_some(versions),
        confirmed_at: confirmed.map(|version| Timestamp::from_datetime(version.at)),
        confirmed_by,
        counts: counts_of(people, records),
        policy: SheetPolicy {
            attendance_source: chosen,
            ..scope.policy
        },
        no_punches: any_day && !people.is_empty() && !punched,
        suspicious_days: suspicious_days(people, records),
        team_reviews,
        without_effect: confirmed.is_some_and(|version| version.without_effect),
        left_out: confirmed.is_some_and(|version| version.left_out),
        facts_key: None,
        pay_run_state,
        differences,
        review_request_id: scope.stored.and_then(|stored| stored.review),
    })
}

/// The people of the sheet the caller reads.
pub(super) async fn in_reach(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    scope: &Scope,
    grants: &Grants,
    only: Option<&HashSet<Uuid>>,
) -> Result<Vec<Person>, AppError> {
    let mut people = people_of(tx, caller, scope, only).await?;
    people.retain(|person| covers(grants, caller, person));
    Ok(people)
}

/// One entry per direct manager of `people`. A caller who reaches people only as their manager sees
/// his own entry.
async fn team_reviews(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    scope: &Scope,
    grants: &Grants,
    people: &[Person],
) -> Result<Vec<SheetTeamReview>, AppError> {
    let mut teams: HashMap<Uuid, i64> = HashMap::new();
    for manager in people.iter().filter_map(|p| p.facts.manager_id) {
        *teams.entry(manager).or_default() += 1;
    }
    if teams.is_empty() {
        return Ok(Vec::new());
    }
    let managers: Vec<Uuid> = teams.keys().copied().collect();
    let users = people::directory::memberships_of(tx, &managers).await?;
    let reviewed: HashMap<Uuid, DateTime<Utc>> = match scope.stored {
        None => HashMap::new(),
        Some(stored) => {
            let rows: Vec<(Uuid, DateTime<Utc>)> = sqlx::query_as(
                "SELECT actor_membership_id, MAX(at) FROM time_sheet_events \
                 WHERE tenant_id = $1 AND sheet_id = $2 AND kind = 'TEAM_REVIEWED' GROUP BY actor_membership_id",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(stored.id)
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("read team reviews"))?;
            rows.into_iter().collect()
        }
    };
    let only_team = grants
        .scopes()
        .iter()
        .all(|scope| matches!(scope, DataScope::Team | DataScope::TeamIn(_)));
    Ok(people::insights::employee_refs(tx, &managers)
        .await?
        .into_iter()
        .filter(|manager| {
            !only_team || users.get(&manager.id) == Some(&caller.principal.membership_id)
        })
        .map(|manager| SheetTeamReview {
            employee_count: teams.get(&manager.id).copied().unwrap_or(0),
            reviewed_at: users
                .get(&manager.id)
                .and_then(|user| reviewed.get(user))
                .map(|at| Timestamp::from_datetime(*at)),
            manager,
        })
        .collect())
}

/// The ids a name search matches; `None` without a search.
pub(super) async fn searched(
    tx: &mut TenantTx,
    q: Option<&str>,
) -> Result<Option<HashSet<Uuid>>, AppError> {
    let Some(text) = q.map(str::trim).filter(|text| !text.is_empty()) else {
        return Ok(None);
    };
    if text.chars().count() > 100 {
        return Err(invalid("q", "INVALID_LENGTH"));
    }
    let ids = people::insights::ids_matching_name(tx, text, SEARCH_LIMIT).await?;
    Ok(Some(ids.into_iter().collect()))
}

// --- people ---------------------------------------------------------------------------------------

/// The people of the sheet by employee code, paged.
pub async fn employees(
    module: &Attendance,
    caller: &Caller<'_>,
    of: impl Into<SheetOf>,
    month: &str,
    filter: &PeopleFilter,
    page: &PageRequest,
) -> Result<SheetEmployeePage, AppError> {
    let of = of.into();
    let range = month_of(month)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let grants = read_grants(module, &mut tx, caller, of).await?;
    let scope = open_scope(module, &mut tx, of, range).await?;
    let only = searched(&mut tx, filter.q.as_deref()).await?;
    let mut people = in_reach(&mut tx, caller, &scope, &grants, only.as_ref()).await?;
    if let Some(unit) = filter.org_unit_id {
        people.retain(|p| p.subject.org_units.contains(&unit));
    }
    if let Some(cursor) = page.cursor.as_deref() {
        let after = Uuid::try_parse(cursor).map_err(|_| invalid("cursor", "INVALID_VALUE"))?;
        let index = position(&people, after)?;
        people.drain(..=index);
    }
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    // The state is known only after the days are computed; without it one page is computed.
    let mut more = false;
    if filter.state.is_none() && people.len() > limit {
        people.truncate(limit);
        more = true;
    }
    let records = records_of(module, &mut tx, &scope, &people).await?;
    let excluded_by: Vec<Uuid> = records.exclusions.values().map(|e| e.by).collect();
    let names = names_of(&mut tx, &excluded_by).await?;
    tx.commit().await?;

    let mut items: Vec<SheetEmployee> = people
        .iter()
        .map(|person| employee_wire(person, &scope, &records, &names))
        .filter(|item| filter.state.is_none_or(|state| item.state == state))
        .collect();
    if items.len() > limit {
        items.truncate(limit);
        more = true;
    }
    let page = match (more, items.last()) {
        (true, Some(last)) => {
            PageInfo::more(last.employee.id.to_string()).map_err(|_| AppError::internal())?
        }
        _ => PageInfo::last(),
    };
    Ok(SheetEmployeePage { items, page })
}

pub(super) fn position(people: &[Person], employee: Uuid) -> Result<usize, AppError> {
    people
        .iter()
        .position(|p| p.facts.id == employee)
        .ok_or_else(|| invalid("cursor", "INVALID_VALUE"))
}

pub(super) fn employee_wire(
    person: &Person,
    scope: &Scope,
    records: &Records,
    names: &HashMap<Uuid, EmployeeRef>,
) -> SheetEmployee {
    let exclusion = records.exclusions.get(&person.facts.id);
    let open_items = count(
        lines_of(person, records)
            .iter()
            .filter(|line| line.open())
            .count(),
    );
    let (first, last) = match scope.group {
        // His days there begin and end with what its run counts for him: only his own first and last day are said.
        Some(_) => (
            person.facts.hire_date,
            person.facts.end_date.unwrap_or(scope.to),
        ),
        None => person.days_on(scope).unwrap_or((scope.from, scope.to)),
    };
    SheetEmployee {
        employee: person.name.clone(),
        org_unit_id: person.facts.org_unit_id,
        employed_from: (first > scope.from).then(|| CivilDate::from_naive(first)),
        employed_to: (last < scope.to).then(|| CivilDate::from_naive(last)),
        state: if exclusion.is_some() {
            SheetEmployeeState::Excluded
        } else if open_items > 0 {
            SheetEmployeeState::NeedsDecision
        } else {
            SheetEmployeeState::Clear
        },
        open_items,
        own_record: person.own,
        exclusion: exclusion.map(|e| exclusion_wire(e, names)),
        totals: totals_of(person, records),
    }
}

pub(super) fn exclusion_wire(
    exclusion: &StoredExclusion,
    names: &HashMap<Uuid, EmployeeRef>,
) -> SheetExclusion {
    SheetExclusion {
        reason: exclusion.reason.clone(),
        excluded_by: names.get(&exclusion.by).cloned(),
        excluded_at: Timestamp::from_datetime(exclusion.at),
    }
}

// --- items ----------------------------------------------------------------------------------------

/// Where a row stands in the list: its type, its day and the place of its person.
type Place = (usize, NaiveDate, usize);

fn sort_key(sort: SheetItemSort, (kind, date, person): Place) -> (usize, i64, usize) {
    let day = i64::from(date.num_days_from_ce());
    match sort {
        SheetItemSort::Date => (kind, day, person),
        SheetItemSort::Employee => (person, day, kind),
    }
}

/// The exceptions and the days settled by policy, paged, with the number that match.
pub async fn items(
    module: &Attendance,
    caller: &Caller<'_>,
    of: impl Into<SheetOf>,
    month: &str,
    filter: &ItemFilter,
    page: &PageRequest,
) -> Result<SheetItemPage, AppError> {
    let of = of.into();
    let range = month_of(month)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let grants = read_grants(module, &mut tx, caller, of).await?;
    let scope = open_scope(module, &mut tx, of, range).await?;
    let mut only = searched(&mut tx, filter.q.as_deref()).await?;
    if let Some(employee) = filter.employee_id {
        let matches = only.is_none_or(|ids| ids.contains(&employee));
        only = Some(matches.then_some(employee).into_iter().collect());
    }
    let mut people = in_reach(&mut tx, caller, &scope, &grants, only.as_ref()).await?;
    if let Some(unit) = filter.org_unit_id {
        people.retain(|p| p.subject.org_units.contains(&unit));
    }
    let after = page
        .cursor
        .as_deref()
        .map(|cursor| parse_cursor(cursor, &people))
        .transpose()?;
    let records = records_of(module, &mut tx, &scope, &people).await?;

    let group = filter.group.unwrap_or(SheetItemGroup::Decide);
    let mut lines: Vec<(Place, Line<'_>)> = people
        .iter()
        .enumerate()
        .flat_map(|(index, person)| {
            lines_of(person, &records)
                .into_iter()
                .map(move |line| ((line.item_type.order(), line.day.date, index), line))
        })
        .filter(|(_, line)| {
            let wanted_type = match filter.item_type {
                Some(item_type) => line.item_type == item_type,
                None => line.item_type.group() == group,
            };
            let wanted_state = match filter.state {
                Some(state) => line.state == state,
                None => line.open() || line.item_type == SheetItemType::Policy,
            };
            wanted_type && wanted_state && opinion_matches(filter.opinion, line, &records)
        })
        .collect();
    lines.sort_by_key(|(place, _)| sort_key(filter.sort, *place));
    let total = count(lines.len());
    if let Some(after) = after {
        let after = sort_key(filter.sort, after);
        lines.retain(|(place, _)| sort_key(filter.sort, *place) > after);
    }
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let more = lines.len() > limit;
    lines.truncate(limit);
    let page = match (more, lines.last()) {
        (true, Some(((kind, date, _), line))) => {
            PageInfo::more(format!("{kind}_{date}_{}", line.person.facts.id))
                .map_err(|_| AppError::internal())?
        }
        _ => PageInfo::last(),
    };
    let mut users = Vec::new();
    for (_, line) in &lines {
        if let Some(item) = line.decidable() {
            let employee = line.person.facts.id;
            users.extend(records.decision(employee, line.day, item).map(|d| d.by));
            let key = (employee, line.day.date, item);
            users.extend(records.opinions.get(&key).map(|o| o.by));
        }
    }
    let names = names_of(&mut tx, &users).await?;
    let mask = mask_of(module, &mut tx, caller, &records).await?;
    tx.commit().await?;
    let items = lines
        .iter()
        .map(|(_, line)| item_wire(line, &scope, &records, &names, &mask))
        .collect();
    Ok(SheetItemPage { items, total, page })
}

fn parse_cursor(cursor: &str, people: &[Person]) -> Result<Place, AppError> {
    let bad = || invalid("cursor", "INVALID_VALUE");
    let mut parts = cursor.splitn(3, '_');
    let (Some(kind), Some(date), Some(employee)) = (parts.next(), parts.next(), parts.next())
    else {
        return Err(bad());
    };
    let kind: usize = kind.parse().map_err(|_| bad())?;
    let date: NaiveDate = date.parse().map_err(|_| bad())?;
    let employee = Uuid::try_parse(employee).map_err(|_| bad())?;
    Ok((kind, date, position(people, employee)?))
}

/// The manager's answer is not shown on one's own row, so it does not filter it either.
fn opinion_matches(wanted: Option<SheetOpinionCode>, line: &Line<'_>, records: &Records) -> bool {
    let Some(wanted) = wanted else {
        return true;
    };
    !line.person.own
        && line.decidable().is_some_and(|item| {
            records
                .opinions
                .get(&(line.person.facts.id, line.day.date, item))
                .is_some_and(|opinion| opinion.code == wanted)
        })
}

pub(super) fn item_wire(
    line: &Line<'_>,
    scope: &Scope,
    records: &Records,
    names: &HashMap<Uuid, EmployeeRef>,
    mask: &LeaveMask,
) -> SheetItem {
    let (person, day) = (line.person, line.day);
    let employee = person.facts.id;
    let item = line.decidable();
    let decision = item.and_then(|item| records.decision(employee, day, item));
    let opinion = item
        .filter(|_| !person.own)
        .and_then(|item| records.opinions.get(&(employee, day.date, item)));
    let waived = item == Some(Decidable::Policy) && decision.is_some();
    let policy = records.policy(scope, employee);
    SheetItem {
        item_type: line.item_type,
        group: line.item_type.group(),
        state: line.state,
        must_decide: line.item_type.must_decide()
            && !(day.deduction_exempt && line.item_type == SheetItemType::Absence),
        own_record: person.own,
        employee: person.name.clone(),
        work_date: CivilDate::from_naive(day.date),
        facts_key: day.facts(item.unwrap_or(Decidable::Absence)).key(),
        day_status: day.status,
        check_in: day.check_in.map(Timestamp::from_datetime),
        check_out: day.check_out.map(Timestamp::from_datetime),
        shift_id: day.shift_id,
        late_minutes: day.late_minutes,
        early_leave_minutes: day.early_leave_minutes,
        short_minutes: day.short_minutes,
        // A day settled as not worked is taken whole, its minutes not again (T-0280).
        deducted_minutes: if waived || records.value(employee, day).takes_the_day(&policy) {
            0
        } else {
            day.deducted_minutes(&policy)
        },
        deduction_exempt: day.deduction_exempt,
        excused_minutes: day.excused_minutes,
        short_absences: records
            .short_absences
            .get(&(employee, day.date))
            .cloned()
            .unwrap_or_default(),
        overtime_requests: records
            .overtime_requests
            .get(&(employee, day.date))
            .cloned()
            .unwrap_or_default(),
        overtime: (line.item_type == SheetItemType::Overtime).then(|| SheetOvertime {
            minutes: day.overtime_minutes,
            accepted_by_pattern: day.overtime_accepted_by_pattern,
            over_cap_minutes: day.over_cap_minutes,
            accepted_this_year_minutes: records
                .accepted_this_year
                .get(&employee)
                .copied()
                .unwrap_or(0),
            requested_minutes: day.overtime_requested_minutes,
            offered_minutes: day.offered_minutes(),
        }),
        correction: (line.item_type == SheetItemType::CorrectionPending)
            .then(|| records.corrections.get(&(employee, day.date)).copied())
            .flatten(),
        leave: (line.item_type == SheetItemType::LeavePending)
            .then(|| pending_leave_on(records, employee, day.date))
            .flatten()
            .map(|leave| SheetPendingLeave {
                leave_request_id: leave.id,
                approval_request_id: leave.approval_request_id,
                leave_type_code: mask.shown(employee, &leave.leave_type_code).to_owned(),
            }),
        opinion: opinion.map(|o| SheetOpinion {
            opinion: o.code,
            note: o.note.clone(),
            given_by: names.get(&o.by).cloned(),
            given_at: Timestamp::from_datetime(o.at),
        }),
        decision: decision.map(|d| SheetDecision {
            id: d.id,
            decision: d.code,
            accepted_minutes: d.accepted_minutes,
            reason: d.reason.clone(),
            decided_by: names.get(&d.by).cloned(),
            decided_at: Timestamp::from_datetime(d.at),
        }),
        day_changed: line.day_changed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_sort_by_type_then_day_or_by_person() {
        let date = |d| NaiveDate::from_ymd_opt(2026, 11, d).unwrap();
        let mut places = vec![
            (3, date(2), 0),
            (0, date(9), 1),
            (0, date(2), 1),
            (0, date(2), 0),
        ];
        places.sort_by_key(|p| sort_key(SheetItemSort::Date, *p));
        assert_eq!(
            places,
            vec![
                (0, date(2), 0),
                (0, date(2), 1),
                (0, date(9), 1),
                (3, date(2), 0)
            ]
        );
        places.sort_by_key(|p| sort_key(SheetItemSort::Employee, *p));
        assert_eq!(
            places,
            vec![
                (0, date(2), 0),
                (3, date(2), 0),
                (0, date(2), 1),
                (0, date(9), 1)
            ]
        );
    }

    #[test]
    fn a_broken_cursor_is_refused() {
        for cursor in ["", "0", "0_2026-11-02", "0_2026-11-02_x", "x_2026-11-02_0"] {
            assert!(parse_cursor(cursor, &[]).is_err(), "{cursor}");
        }
    }
}
