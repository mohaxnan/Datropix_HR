//! The roster (spec 07 §3–§5, §7, card T-0144): one row per employee, one resolved schedule per date;
//! changes are DRAFT assignments that change nothing until they are published (D1, §11.4); publish
//! makes them effective in one audited batch and notifies the affected employees (ids only).
//!
//! Reach: every list and change is limited to the employees the caller's grant covers (T-0145
//! SELF / TEAM / scope through `Grants::covers`); org-unit changes need a company-wide grant. Past
//! days (D4): a change that starts before today needs `time.roster.change_past` and a reason, and is
//! refused when a locked payroll month covers one of its past days.

use std::collections::{BTreeSet, HashMap, HashSet};

use access::{Caller, Grants, Permission};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, ErrorCode, PageInfo, PageRequest, Timestamp};
use people::directory::EmployeeFacts;
use people::insights::EmployeeRef;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::book::{
    AssignmentKind, AssignmentRow, AssignmentStatus, ScheduleSource, ShiftBook, load_book,
    unit_chains,
};
use crate::compute::{PatternKind, PlanKind, iso_weekday};
use crate::patterns::{
    PatternPeriod, PatternPeriodInput, PatternWarningCode, RowFlags, WorkPatternInput,
    generated_code, insert, normalize,
};
use crate::punches::check_range;
use crate::roster_check::{PlannedDay, RosterConflict, conflicts_of, needed_range};
use crate::roster_requests::{self, RosterAffectedRequest, Window};
use crate::roster_view::{RosterDayCount, RosterGroup, RosterGroupBy, day_counts, group_key};
use crate::sheet::{Affected, refuse_confirmed_days};
use crate::zones::LocationZones;
use crate::{
    ATTENDANCE_READ, Attendance, HolidayDates, LeaveSpan, ROSTER_ASSIGN, ROSTER_CHANGE_PAST,
    ROSTER_PUBLISH, ROSTER_READ, SHIFT_MANAGE, employee_target, ensure_setup, field_error, invalid,
    query_failed, require_on_employee,
};

pub const ROSTER_CHANGE: Action = Action::new("time.roster.change");
pub const ROSTER_DELETE: Action = Action::new("time.roster.delete");
pub const ROSTER_DISCARD: Action = Action::new("time.roster.discard");
pub const ROSTER_PUBLISHED: Action = Action::new("time.roster.publish");
pub const ROSTER_UNPUBLISH: Action = Action::new("time.roster.unpublish");
pub const ROSTER_EXPORT: Action = Action::new("time.roster.export");
/// The reason of an approved exception to a legal conflict (characters).
pub const MAX_EXCEPTION_REASON: usize = 300;
/// Employees in one change.
pub const MAX_CHANGE_EMPLOYEES: usize = 500;
/// Longest temporary change (days).
pub const MAX_TEMPORARY_DAYS: i64 = 366;

// --- wire types ---------------------------------------------------------------------------------

/// The draft change of one date.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RosterDraft {
    pub assignment_id: Uuid,
    pub kind: AssignmentKind,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub shift_id: Option<Uuid>,
    pub rest_day: bool,
}

/// One person's resolved schedule of one date.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ScheduleDay {
    pub date: CivilDate,
    pub source: ScheduleSource,
    /// The person's own assignment that applies (null for org unit / default).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub assignment_id: Option<Uuid>,
    pub temporary: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub shift_id: Option<Uuid>,
    /// Null for an ad-hoc pattern (custom times) or no schedule.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub pattern_name_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub pattern_name_en: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub color: Option<i32>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub pattern_kind: Option<PatternKind>,
    /// Weekly rest of the pattern, or a temporary rest day.
    pub rest_day: bool,
    pub periods: Vec<PatternPeriod>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub open_required_minutes: Option<i32>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub late_grace_minutes: Option<i32>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub check_in_opens_before: Option<i32>,
    pub holiday: bool,
    /// Approved leave.
    pub leave: bool,
    /// The approved leave's type; `private` when the reader may not see the type (T-0178 R8, T-0247).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub leave_type_code: Option<String>,
    /// Exempt from punching (not judged).
    pub exempt: bool,
    /// Ramadan reduced hours apply.
    pub ramadan: bool,
    /// The assignment's note for the employee.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub note: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub draft: Option<RosterDraft>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RosterRow {
    pub employee_id: Uuid,
    pub employee_code: String,
    pub full_name_ar: String,
    pub full_name_en: String,
    /// The employee's own org unit (the `ORG_UNIT` group). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub org_unit_id: Option<Uuid>,
    /// The work location on the employee's record (the `WORK_LOCATION` group). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub work_location_id: Option<Uuid>,
    pub days: Vec<ScheduleDay>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Roster {
    pub from: CivilDate,
    pub to: CivilDate,
    pub items: Vec<RosterRow>,
    pub page: PageInfo,
    /// Draft changes in the range and filter (all pages; 0 without include_drafts).
    pub draft_changes: i64,
    pub draft_employees: i64,
    /// The counters of each date over every employee of the filter (all pages; published schedule).
    pub day_counts: Vec<RosterDayCount>,
    /// The groups in row order when `group_by` is set (all pages); empty otherwise.
    pub groups: Vec<RosterGroup>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RosterExport {
    pub file_name: String,
    /// `text/csv`.
    pub content_type: String,
    /// The file text (UTF-8 with BOM, CRLF line ends).
    pub content: String,
    pub row_count: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CustomPeriodInput {
    pub start_time: String,
    pub end_time: String,
    pub unpaid_break_minutes: Option<i32>,
}

/// A schedule change for some employees or one org unit (with sub-units), as a DRAFT.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct RosterChangeInput {
    /// 1–500 employees; or `org_unit_id` (STANDING only).
    pub employee_ids: Option<Vec<Uuid>>,
    pub org_unit_id: Option<Uuid>,
    pub kind: AssignmentKind,
    /// An active pattern; or `custom_periods` / `rest_day` (TEMPORARY only).
    pub shift_id: Option<Uuid>,
    /// 1–3 periods on every applicable day (an ad-hoc pattern).
    pub custom_periods: Option<Vec<CustomPeriodInput>>,
    /// TEMPORARY only - the dates become rest days.
    pub rest_day: Option<bool>,
    pub from: CivilDate,
    /// Required for TEMPORARY (at most 366 days); STANDING - omit for open-ended.
    pub to: Option<CivilDate>,
    /// TEMPORARY only - ISO weekdays the change applies on (default all).
    pub weekdays: Option<Vec<u8>>,
    /// 0–200 characters, shown to the employee. No personal data.
    pub note: Option<String>,
    /// Overlapping draft temporaries are deleted; a newer published temporary wins over an older one.
    pub replace_overlaps: Option<bool>,
    /// Required when `from` is before today (1–300 characters).
    pub change_reason: Option<String>,
    /// The place of the shift (employees only, not an org unit): an ACTIVE work location of the company. A SCHEDULE
    /// location policy checks its fence for the employee's own check-in (T-0242 slice 2, row A7).
    #[serde(default)]
    pub work_location_id: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RosterAssignment {
    pub id: Uuid,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub org_unit_id: Option<Uuid>,
    pub kind: AssignmentKind,
    pub status: AssignmentStatus,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub shift_id: Option<Uuid>,
    pub rest_day: bool,
    pub effective_from: CivilDate,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub effective_to: Option<CivilDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub weekdays: Option<Vec<u8>>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub note: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub change_reason: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub drafted_by_membership_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub published_by_membership_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub published_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub publish_batch_id: Option<Uuid>,
    /// The place of the shift (T-0242 slice 2); null = the employee's own work location. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub work_location_id: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RosterChangeResult {
    pub items: Vec<RosterAssignment>,
}

/// The draft changes that overlap `from..=to` (at most 62 days) of the employees in the filter and
/// the caller's reach.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct RosterScopeInput {
    pub from: CivilDate,
    pub to: CivilDate,
    pub legal_entity_id: Option<Uuid>,
    pub org_unit_id: Option<Uuid>,
    pub shift_id: Option<Uuid>,
    pub employee_ids: Option<Vec<Uuid>>,
    /// The work location on the employee's record (same as the roster read). Org-unit drafts are
    /// then left out - they are not one location's.
    pub work_location_id: Option<Uuid>,
    /// Only employees with no published schedule on at least one employed date of the range (same
    /// as the roster read). Org-unit drafts are then left out.
    pub unassigned: Option<bool>,
}

impl RosterScopeInput {
    /// The employee filter of the scope: the roster read's own filter, so both mean the same.
    /// The pattern is matched on the drafts themselves, not on the employees.
    fn filter(&self) -> RosterFilter {
        RosterFilter {
            legal_entity_id: self.legal_entity_id,
            org_unit_id: self.org_unit_id,
            employee_ids: self.employee_ids.clone(),
            work_location_id: self.work_location_id,
            unassigned: self.unassigned.unwrap_or(false),
            ..RosterFilter::default()
        }
    }

    /// True when the scope narrows to some employees, so drafts of a whole org unit are not in it.
    fn some_employees(&self) -> bool {
        self.employee_ids.is_some()
            || self.legal_entity_id.is_some()
            || self.work_location_id.is_some()
            || self.unassigned == Some(true)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct RosterPublishInput {
    pub from: CivilDate,
    pub to: CivilDate,
    pub legal_entity_id: Option<Uuid>,
    pub org_unit_id: Option<Uuid>,
    pub shift_id: Option<Uuid>,
    pub employee_ids: Option<Vec<Uuid>>,
    /// As in `RosterScopeInput`.
    pub work_location_id: Option<Uuid>,
    /// As in `RosterScopeInput`.
    pub unassigned: Option<bool>,
    /// Default true (and only when the setting `time.notify_on_publish` is on).
    pub notify: Option<bool>,
    /// Publish although legal conflicts are listed: the company holds an exception the system cannot
    /// see (Labor Law Arts. 99, 100, 106, 108). Needs `legal_exception_reason`; audited.
    pub accept_legal_conflicts: Option<bool>,
    /// 1–300 characters, only with `accept_legal_conflicts`. No personal data.
    pub legal_exception_reason: Option<String>,
}

impl RosterPublishInput {
    fn scope(&self) -> RosterScopeInput {
        RosterScopeInput {
            from: self.from,
            to: self.to,
            legal_entity_id: self.legal_entity_id,
            org_unit_id: self.org_unit_id,
            shift_id: self.shift_id,
            employee_ids: self.employee_ids.clone(),
            work_location_id: self.work_location_id,
            unassigned: self.unassigned,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RosterPublishWarning {
    pub employee_id: Uuid,
    /// The day (weekly codes - the first day of the week).
    pub date: CivilDate,
    pub code: PatternWarningCode,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RosterPublishPreview {
    pub changes: Vec<RosterAssignment>,
    /// Distinct employees affected (an org-unit change counts its unit's employees in reach).
    pub employees: i64,
    pub warnings: Vec<RosterPublishWarning>,
    /// The conflicts across days of the affected employees (T-0262): legal ones block publishing.
    pub conflicts: Vec<RosterConflict>,
    /// A legal conflict is listed: publish is refused unless an exception is recorded.
    pub blocked: bool,
    /// The overtime requests and short absences on a day whose published shift this publish removes or
    /// replaces (T-0262 S3): PENDING ones will be closed, APPROVED ones stay for HR. Only employees whose
    /// attendance the caller may read.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub affected_requests: Vec<RosterAffectedRequest>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RosterPublishResult {
    pub batch_id: Uuid,
    pub published: i64,
    pub notified: i64,
    /// Waiting requests closed because the shift of their day was removed or replaced (T-0262 S3): all of
    /// them, also those outside the list.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub closed_requests: i64,
    /// The requests on those days: PENDING = closed by this publish, APPROVED = left as it is, for HR to
    /// decide. Only employees whose attendance the caller may read.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub affected_requests: Vec<RosterAffectedRequest>,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct RosterUnpublishInput {
    pub assignment_ids: Vec<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RosterUnpublishResult {
    pub unpublished: i64,
    /// As in the publish answer (T-0262 S3).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub closed_requests: i64,
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub affected_requests: Vec<RosterAffectedRequest>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RosterDiscardResult {
    pub discarded: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MySchedule {
    pub employee_id: Uuid,
    pub from: CivilDate,
    pub to: CivilDate,
    pub days: Vec<ScheduleDay>,
}

/// The roster query (all optional except the range).
#[derive(Debug, Clone, Default)]
pub struct RosterFilter {
    pub legal_entity_id: Option<Uuid>,
    pub org_unit_id: Option<Uuid>,
    pub shift_id: Option<Uuid>,
    pub q: Option<String>,
    pub employee_ids: Option<Vec<Uuid>>,
    /// The work location on the employee's record.
    pub work_location_id: Option<Uuid>,
    /// Only employees with no schedule at all on at least one employed date of the range.
    pub unassigned: bool,
    /// Rows ordered by group, then employee code (the roster only).
    pub group_by: Option<RosterGroupBy>,
}

// --- helpers ------------------------------------------------------------------------------------

fn forbidden_past() -> AppError {
    AppError {
        code: ErrorCode::Forbidden,
        message: "Changing a past day needs the permission time.roster.change_past.".to_owned(),
        details: vec![field_error("from", "PAST_DATE")],
    }
}

fn conflict(field: &str, code: &str, message: &str) -> AppError {
    AppError {
        code: ErrorCode::Conflict,
        message: message.to_owned(),
        details: vec![field_error(field, code)],
    }
}

/// D4: a change whose first day is before today needs `time.roster.change_past` on every employee
/// and no locked payroll month over its past days. No-op for today or later.
pub(crate) async fn guard_past(
    module: &Attendance,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    employees: &[EmployeeFacts],
    first_day: NaiveDate,
) -> Result<(), AppError> {
    let today = module.today();
    if first_day >= today {
        return Ok(());
    }
    let grants = caller
        .grants(tx, ROSTER_CHANGE_PAST)
        .await
        .map_err(|_| forbidden_past())?;
    for employee in employees {
        let (_, target) = employee_target(tx, employee.id)
            .await?
            .ok_or_else(AppError::not_found)?;
        if !grants.has_all() && !grants.covers(&caller.principal, &target) {
            return Err(forbidden_past());
        }
    }
    let last_past = today.pred_opt().ok_or_else(AppError::internal)?;
    refuse_locked_days(module, tx, employees, first_day, last_past).await
}

/// 409 `from` PAYROLL_LOCKED when a locked payroll month of one of `employees` covers a day of `from..=to`.
pub(crate) async fn refuse_locked_days(
    module: &Attendance,
    tx: &mut TenantTx,
    employees: &[EmployeeFacts],
    from: NaiveDate,
    to: NaiveDate,
) -> Result<(), AppError> {
    let entities: Vec<Uuid> = employees
        .iter()
        .map(|e| e.legal_entity_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let ids: Vec<Uuid> = employees.iter().map(|e| e.id).collect();
    let locks = &module.payroll_locks;
    if locks.locked_of(tx, &ids, &entities, from, to).await? {
        return Err(conflict(
            "from",
            "PAYROLL_LOCKED",
            "The payroll month of a changed day is locked.",
        ));
    }
    Ok(())
}

/// Every company-wide past check for org-unit changes (all employees of the company).
async fn guard_past_company(
    module: &Attendance,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    first_day: NaiveDate,
) -> Result<(), AppError> {
    let today = module.today();
    if first_day >= today {
        return Ok(());
    }
    caller
        .require(tx, ROSTER_CHANGE_PAST)
        .await
        .map_err(|_| forbidden_past())?;
    let entities: Vec<Uuid> = tenancy::legal_entities::names(tx)
        .await?
        .into_iter()
        .map(|(id, _, _)| id)
        .collect();
    let last_past = today.pred_opt().ok_or_else(AppError::internal)?;
    if module
        .payroll_locks
        .locked(tx, &entities, first_day, last_past)
        .await?
    {
        return Err(conflict(
            "from",
            "PAYROLL_LOCKED",
            "The payroll month of a changed day is locked.",
        ));
    }
    Ok(())
}

/// The employees a caller sees with `grants`, filtered, ordered by employee code.
struct Selected {
    facts: EmployeeFacts,
    reference: EmployeeRef,
    units: Vec<Uuid>,
    work_location: Option<Uuid>,
}

impl Selected {
    fn employed(&self, date: NaiveDate) -> bool {
        self.facts.hire_date <= date && self.facts.end_date.is_none_or(|end| date <= end)
    }

    fn group(&self, by: RosterGroupBy) -> Option<Uuid> {
        match by {
            RosterGroupBy::OrgUnit => self.facts.org_unit_id,
            RosterGroupBy::WorkLocation => self.work_location,
        }
    }

    /// The row order and the page cursor: the employee code, after the group key when grouped.
    fn sort_key(&self, by: Option<RosterGroupBy>) -> String {
        match by {
            None => self.reference.employee_code.clone(),
            Some(by) => format!(
                "{}_{}",
                group_key(self.group(by)),
                self.reference.employee_code
            ),
        }
    }
}

async fn select_employees(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    grants: &Grants,
    book: &ShiftBook,
    from: NaiveDate,
    to: NaiveDate,
    filter: &RosterFilter,
) -> Result<Vec<Selected>, AppError> {
    let mut employees = people::directory::employees_employed_between(tx, from, to).await?;
    if let Some(entity) = filter.legal_entity_id {
        employees.retain(|e| e.legal_entity_id == entity);
    }
    if let Some(ids) = &filter.employee_ids {
        let wanted: HashSet<&Uuid> = ids.iter().collect();
        employees.retain(|e| wanted.contains(&e.id));
    }
    let units = unit_chains(tx, &employees).await?;
    if let Some(unit) = filter.org_unit_id {
        employees.retain(|e| units.get(&e.id).is_some_and(|chain| chain.contains(&unit)));
    }
    let mut kept = Vec::new();
    for employee in employees {
        let covered = grants.has_all()
            || match employee_target(tx, employee.id).await? {
                Some((_, target)) => grants.covers(&caller.principal, &target),
                None => false,
            };
        if covered {
            kept.push(employee);
        }
    }
    let ids: Vec<Uuid> = kept.iter().map(|e| e.id).collect();
    let refs: HashMap<Uuid, EmployeeRef> = people::insights::employee_refs(tx, &ids)
        .await?
        .into_iter()
        .map(|r| (r.id, r))
        .collect();
    let needle = filter
        .q
        .as_deref()
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .map(str::to_lowercase);
    let no_units = Vec::new();
    let mut out = Vec::new();
    for facts in kept {
        let Some(reference) = refs.get(&facts.id).cloned() else {
            continue;
        };
        if let Some(needle) = &needle {
            let hay = format!(
                "{} {} {}",
                reference.employee_code, reference.full_name_ar, reference.full_name_en
            )
            .to_lowercase();
            if !hay.contains(needle.as_str()) {
                continue;
            }
        }
        let chain = units.get(&facts.id).unwrap_or(&no_units).clone();
        let work_location = people::fences::employee_work_location(tx, facts.id).await?;
        if filter
            .work_location_id
            .is_some_and(|place| work_location != Some(place))
        {
            continue;
        }
        if filter.unassigned {
            let employed = |date: NaiveDate| {
                facts.hire_date <= date && facts.end_date.is_none_or(|end| date <= end)
            };
            let without = dates(from, to).any(|date| {
                employed(date)
                    && book.resolve(facts.id, &chain, date, false).source == ScheduleSource::None
            });
            if !without {
                continue;
            }
        }
        if let Some(shift) = filter.shift_id {
            let mut date = from;
            let mut uses = false;
            while date <= to && !uses {
                uses = book.resolve(facts.id, &chain, date, false).shift_id == Some(shift);
                date = date.succ_opt().unwrap_or(to + Duration::days(1));
            }
            if !uses {
                continue;
            }
        }
        out.push(Selected {
            facts,
            reference,
            units: chain,
            work_location,
        });
    }
    out.sort_by_cached_key(|s| s.sort_key(filter.group_by));
    Ok(out)
}

/// One resolved schedule day.
#[allow(clippy::too_many_arguments)]
fn schedule_day(
    book: &ShiftBook,
    employee: Uuid,
    units: &[Uuid],
    date: NaiveDate,
    holidays: &HolidayDates,
    leaves: &[LeaveSpan],
    with_draft: bool,
) -> ScheduleDay {
    let resolved = book.resolve(employee, units, date, false);
    let ramadan = book.ramadan(employee, date);
    let live = resolved.shift_id.and_then(|id| book.pattern(id));
    let version = resolved.pattern;
    let plan = book.plan(&resolved, date, ramadan);
    let rest_day = resolved.rest_day || plan.as_ref().is_some_and(|p| !p.work_day);
    let periods = match (version, rest_day) {
        (Some(pattern), false) if pattern.kind == PatternKind::Fixed => {
            pattern.day_periods(iso_weekday(date), ramadan)
        }
        _ => Vec::new(),
    };
    let open_required_minutes = match plan.as_ref().map(|p| &p.kind) {
        Some(PlanKind::Open(open)) if !rest_day => i32::try_from(open.required_minutes).ok(),
        _ => None,
    };
    let fixed = version.filter(|p| p.kind == PatternKind::Fixed && !rest_day);
    let named = live.filter(|p| !p.is_adhoc);
    let leave = leaves
        .iter()
        .find(|l| l.employee_id == employee && l.start <= date && date <= l.end);
    let draft = with_draft
        .then(|| book.draft_on(employee, date))
        .flatten()
        .map(|row| RosterDraft {
            assignment_id: row.id,
            kind: row.kind,
            shift_id: row.shift_id,
            rest_day: row.rest_day,
        });
    ScheduleDay {
        date: CivilDate::from_naive(date),
        source: resolved.source,
        assignment_id: resolved.assignment.map(|a| a.id),
        temporary: resolved.source == ScheduleSource::Temporary,
        shift_id: resolved.shift_id,
        pattern_name_ar: named.map(|p| p.name_ar.clone()),
        pattern_name_en: named.map(|p| p.name_en.clone()),
        color: named.map(|p| p.color),
        pattern_kind: version.map(|p| p.kind),
        rest_day,
        periods,
        open_required_minutes,
        late_grace_minutes: fixed.map(|p| p.settings.late_grace_minutes),
        check_in_opens_before: fixed.map(|p| p.settings.check_in_opens_before),
        holiday: holidays.on(employee, date),
        leave: leave.is_some(),
        leave_type_code: leave.map(|l| l.leave_type_code.clone()),
        exempt: book.exempt(employee, date),
        ramadan,
        note: resolved.assignment.and_then(|a| a.note.clone()),
        draft,
    }
}

fn dates(from: NaiveDate, to: NaiveDate) -> impl Iterator<Item = NaiveDate> {
    from.iter_days().take_while(move |d| *d <= to)
}

// --- roster ---------------------------------------------------------------------------------------

/// Needs `time.roster.read` (and `time.roster.assign` for the drafts). `from..=to` at most 62 days.
pub async fn get(
    module: &Attendance,
    caller: &Caller<'_>,
    from: CivilDate,
    to: CivilDate,
    filter: &RosterFilter,
    include_drafts: bool,
    page: &PageRequest,
) -> Result<Roster, AppError> {
    let (from, to) = check_range(from, to)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let grants = caller.grants(&mut tx, ROSTER_READ).await?;
    let draft_grants = if include_drafts {
        Some(caller.grants(&mut tx, ROSTER_ASSIGN).await?)
    } else {
        None
    };
    ensure_setup(&mut tx).await?;
    let book = load_book(&mut tx).await?;
    let selected = select_employees(&mut tx, caller, &grants, &book, from, to, filter).await?;
    let (draft_changes, draft_employees) = match &draft_grants {
        Some(assign) => {
            let mut ids = HashSet::new();
            let mut changes = 0;
            for s in &selected {
                let visible = assign.has_all()
                    || match employee_target(&mut tx, s.facts.id).await? {
                        Some((_, target)) => assign.covers(&caller.principal, &target),
                        None => false,
                    };
                if !visible {
                    continue;
                }
                for row in book.rows_of(s.facts.id) {
                    if row.status == AssignmentStatus::Draft && row.overlaps(from, to) {
                        changes += 1;
                        ids.insert(s.facts.id);
                    }
                }
            }
            (changes, i64::try_from(ids.len()).unwrap_or(0))
        }
        None => (0, 0),
    };
    let by = filter.group_by;
    let after = page.cursor.clone();
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let remaining: Vec<&Selected> = selected
        .iter()
        .filter(|s| after.as_deref().is_none_or(|c| s.sort_key(by).as_str() > c))
        .collect();
    let more = remaining.len() > limit;
    let chosen: Vec<&Selected> = remaining.into_iter().take(limit).collect();
    // Leave of every employee of the filter: the counters cover all pages.
    let ids: Vec<Uuid> = selected.iter().map(|s| s.facts.id).collect();
    let holidays = module.calendar.holidays_of(&mut tx, &ids, from, to).await?;
    let mut leaves = module
        .calendar
        .approved_leave(&mut tx, &ids, from, to)
        .await?;
    crate::mask_spans(module.calendar.as_ref(), &mut tx, caller, &mut leaves).await?;
    tx.commit().await?;
    let counted: Vec<ScheduleDay> = selected
        .iter()
        .flat_map(|s| {
            dates(from, to)
                .filter(|date| s.employed(*date))
                .map(|date| {
                    schedule_day(&book, s.facts.id, &s.units, date, &holidays, &leaves, false)
                })
                .collect::<Vec<_>>()
        })
        .collect();
    let counts = day_counts(from, to, &counted);
    let groups = by.map_or_else(Vec::new, |by| {
        let mut groups: Vec<RosterGroup> = Vec::new();
        for s in &selected {
            let id = s.group(by);
            match groups.last_mut() {
                Some(last) if last.id == id => last.employees += 1,
                _ => groups.push(RosterGroup { id, employees: 1 }),
            }
        }
        groups
    });
    let items: Vec<RosterRow> = chosen
        .iter()
        .map(|s| RosterRow {
            employee_id: s.facts.id,
            employee_code: s.reference.employee_code.clone(),
            full_name_ar: s.reference.full_name_ar.clone(),
            full_name_en: s.reference.full_name_en.clone(),
            org_unit_id: s.facts.org_unit_id,
            work_location_id: s.work_location,
            days: dates(from, to)
                .map(|date| {
                    schedule_day(
                        &book,
                        s.facts.id,
                        &s.units,
                        date,
                        &holidays,
                        &leaves,
                        include_drafts,
                    )
                })
                .collect(),
        })
        .collect();
    let page = match (more, chosen.last()) {
        (true, Some(last)) => {
            PageInfo::more(last.sort_key(by)).map_err(|_| AppError::internal())?
        }
        _ => PageInfo::last(),
    };
    Ok(Roster {
        from: CivilDate::from_naive(from),
        to: CivilDate::from_naive(to),
        items,
        page,
        draft_changes,
        draft_employees,
        day_counts: counts,
        groups,
    })
}

fn csv_cell(value: &str) -> String {
    // Formula injection guard for spreadsheet apps, then RFC 4180 quoting.
    let value = if value.starts_with(['=', '+', '-', '@']) {
        format!("'{value}")
    } else {
        value.to_owned()
    };
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value
    }
}

/// Needs `time.roster.read`. The published roster as CSV. Audited (counts and range only).
pub async fn export(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    from: CivilDate,
    to: CivilDate,
    filter: &RosterFilter,
) -> Result<RosterExport, AppError> {
    let (from, to) = check_range(from, to)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let grants = caller.grants(&mut tx, ROSTER_READ).await?;
    ensure_setup(&mut tx).await?;
    let book = load_book(&mut tx).await?;
    let selected = select_employees(&mut tx, caller, &grants, &book, from, to, filter).await?;
    let ids: Vec<Uuid> = selected.iter().map(|s| s.facts.id).collect();
    let holidays = module.calendar.holidays_of(&mut tx, &ids, from, to).await?;
    let mut leaves = module
        .calendar
        .approved_leave(&mut tx, &ids, from, to)
        .await?;
    crate::mask_spans(module.calendar.as_ref(), &mut tx, caller, &mut leaves).await?;
    let mut content = String::from(
        "\u{feff}employee_code,name_ar,name_en,date,source,pattern_ar,pattern_en,periods,rest_day,holiday,leave,exempt\r\n",
    );
    let mut rows: i64 = 0;
    for s in &selected {
        for date in dates(from, to) {
            let day = schedule_day(&book, s.facts.id, &s.units, date, &holidays, &leaves, false);
            let periods = day
                .periods
                .iter()
                .map(|p| format!("{}-{}", p.start_time, p.end_time))
                .collect::<Vec<_>>()
                .join(" ");
            let source = serde_json::to_value(day.source)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_default();
            let cells = [
                s.reference.employee_code.clone(),
                s.reference.full_name_ar.clone(),
                s.reference.full_name_en.clone(),
                date.format("%Y-%m-%d").to_string(),
                source,
                day.pattern_name_ar.clone().unwrap_or_default(),
                day.pattern_name_en.clone().unwrap_or_default(),
                day.open_required_minutes
                    .map_or(periods, |m| format!("{m} min")),
                day.rest_day.to_string(),
                day.holiday.to_string(),
                day.leave.to_string(),
                day.exempt.to_string(),
            ];
            content.push_str(
                &cells
                    .iter()
                    .map(|c| csv_cell(c))
                    .collect::<Vec<_>>()
                    .join(","),
            );
            content.push_str("\r\n");
            rows += 1;
        }
    }
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: ROSTER_EXPORT,
            entity_type: "time_roster",
            entity_id: None,
            before: None,
            after: Some(json!({
                "from": from, "to": to, "employees": selected.len(), "rows": rows,
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(RosterExport {
        file_name: format!(
            "roster_{}_{}.csv",
            from.format("%Y-%m-%d"),
            to.format("%Y-%m-%d")
        ),
        content_type: "text/csv".to_owned(),
        content,
        row_count: rows,
    })
}

/// The caller's own published schedule. Needs `time.attendance.read` covering oneself (SELF).
pub async fn my_schedule(
    module: &Attendance,
    caller: &Caller<'_>,
    from: CivilDate,
    to: CivilDate,
) -> Result<MySchedule, AppError> {
    let (from, to) = check_range(from, to)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, ATTENDANCE_READ).await?;
    let employee =
        people::directory::employee_of_membership(&mut tx, caller.principal.membership_id)
            .await?
            .ok_or_else(AppError::not_found)?;
    let facts = require_on_employee(&mut tx, caller, ATTENDANCE_READ, employee).await?;
    ensure_setup(&mut tx).await?;
    let book = load_book(&mut tx).await?;
    let units = unit_chains(&mut tx, std::slice::from_ref(&facts)).await?;
    let chain = units.get(&employee).cloned().unwrap_or_default();
    let holidays = module
        .calendar
        .holidays_of(&mut tx, &[employee], from, to)
        .await?;
    let leaves = module
        .calendar
        .approved_leave(&mut tx, &[employee], from, to)
        .await?;
    tx.commit().await?;
    let days = dates(from, to)
        .filter(|d| facts.hire_date <= *d && facts.end_date.is_none_or(|end| *d <= end))
        .map(|date| schedule_day(&book, employee, &chain, date, &holidays, &leaves, false))
        .collect();
    Ok(MySchedule {
        employee_id: employee,
        from: CivilDate::from_naive(from),
        to: CivilDate::from_naive(to),
        days,
    })
}

// --- changes ------------------------------------------------------------------------------------

macro_rules! roster_columns {
    () => {
        "id, employee_id, org_unit_id, kind, status, shift_id, rest_day, effective_from, effective_to, weekdays, note, \
         change_reason, drafted_by_membership_id, published_by_membership_id, published_at, publish_batch_id"
    };
}

type RosterTuple = (
    Uuid,
    Option<Uuid>,
    Option<Uuid>,
    String,
    String,
    Option<Uuid>,
    bool,
    NaiveDate,
    Option<NaiveDate>,
    Option<Vec<i16>>,
    Option<String>,
    Option<String>,
    Option<Uuid>,
    Option<Uuid>,
    Option<DateTime<Utc>>,
    Option<Uuid>,
);

fn to_wire(t: RosterTuple) -> Result<RosterAssignment, AppError> {
    let (
        id,
        employee_id,
        org_unit_id,
        kind,
        status,
        shift_id,
        rest_day,
        from,
        to,
        weekdays,
        note,
        reason,
        drafted,
        published_by,
        published_at,
        batch,
    ) = t;
    Ok(RosterAssignment {
        id,
        employee_id,
        org_unit_id,
        kind: AssignmentKind::from_db(&kind).ok_or_else(AppError::internal)?,
        status: AssignmentStatus::from_db(&status).ok_or_else(AppError::internal)?,
        shift_id,
        rest_day,
        effective_from: CivilDate::from_naive(from),
        effective_to: to.map(CivilDate::from_naive),
        weekdays: weekdays.map(|d| d.into_iter().filter_map(|x| u8::try_from(x).ok()).collect()),
        note,
        change_reason: reason,
        drafted_by_membership_id: drafted,
        published_by_membership_id: published_by,
        published_at: published_at.map(Timestamp::from_datetime),
        publish_batch_id: batch,
        work_location_id: None,
    })
}

async fn wire_rows(tx: &mut TenantTx, ids: &[Uuid]) -> Result<Vec<RosterAssignment>, AppError> {
    let rows: Vec<RosterTuple> = sqlx::query_as(concat!(
        "SELECT ",
        roster_columns!(),
        " FROM time_shift_assignments WHERE tenant_id = $1 AND id = ANY($2) ORDER BY effective_from, id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read roster changes"))?;
    // The place of each row: a second read, the row tuple is at sqlx's 16-column limit.
    let places: HashMap<Uuid, Uuid> = sqlx::query_as::<_, (Uuid, Uuid)>(
        "SELECT id, work_location_id FROM time_shift_assignments \
         WHERE tenant_id = $1 AND id = ANY($2) AND work_location_id IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the places of roster changes"))?
    .into_iter()
    .collect();
    rows.into_iter()
        .map(|row| {
            let mut wired = to_wire(row)?;
            wired.work_location_id = places.get(&wired.id).copied();
            Ok(wired)
        })
        .collect()
}

fn trimmed(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

/// Validated shape of a change.
struct Checked {
    from: NaiveDate,
    to: Option<NaiveDate>,
    weekdays: Option<Vec<i16>>,
    note: Option<String>,
    reason: Option<String>,
    rest_day: bool,
}

fn check_change(input: &RosterChangeInput) -> Result<Checked, AppError> {
    let mut problems = Vec::new();
    let employees = input.employee_ids.as_deref().unwrap_or(&[]);
    match (employees.is_empty(), input.org_unit_id.is_some()) {
        (true, false) | (false, true) => {
            problems.push(field_error("employee_ids", "EMPLOYEES_OR_ORG_UNIT"))
        }
        _ => {}
    }
    if employees.len() > MAX_CHANGE_EMPLOYEES
        || employees.iter().collect::<HashSet<_>>().len() != employees.len()
    {
        problems.push(field_error("employee_ids", "INVALID_VALUE"));
    }
    let temporary = input.kind == AssignmentKind::Temporary;
    if input.org_unit_id.is_some() && temporary {
        problems.push(field_error("kind", "UNIT_STANDING_ONLY"));
    }
    if input.org_unit_id.is_some() && input.work_location_id.is_some() {
        problems.push(field_error("work_location_id", "NOT_FOR_ORG_UNIT"));
    }
    let rest_day = input.rest_day == Some(true);
    let sources = usize::from(input.shift_id.is_some())
        + usize::from(input.custom_periods.is_some())
        + usize::from(rest_day);
    if sources != 1 {
        problems.push(field_error("shift_id", "ONE_OF_SHIFT_CUSTOM_REST"));
    }
    if !temporary && (rest_day || input.custom_periods.is_some() || input.weekdays.is_some()) {
        problems.push(field_error("kind", "TEMPORARY_ONLY"));
    }
    let from = input.from.as_naive();
    let to = input.to.map(|d| d.as_naive());
    match (temporary, to) {
        (true, None) => problems.push(field_error("to", "REQUIRED")),
        (_, Some(to)) if to < from => problems.push(field_error("to", "BEFORE_FROM")),
        (true, Some(to)) if (to - from).num_days() >= MAX_TEMPORARY_DAYS => {
            problems.push(field_error("to", "RANGE_TOO_LONG"))
        }
        _ => {}
    }
    let weekdays = match &input.weekdays {
        None => None,
        Some(days) => {
            let mut sorted: Vec<i16> = days.iter().map(|d| i16::from(*d)).collect();
            sorted.sort_unstable();
            sorted.dedup();
            if sorted.is_empty()
                || sorted.len() != days.len()
                || sorted.iter().any(|d| !(1..=7).contains(d))
            {
                problems.push(field_error("weekdays", "INVALID_VALUE"));
            }
            Some(sorted)
        }
    };
    let note = trimmed(input.note.as_deref());
    if note.as_ref().is_some_and(|n| n.chars().count() > 200) {
        problems.push(field_error("note", "TOO_LONG"));
    }
    let reason = trimmed(input.change_reason.as_deref());
    if reason.as_ref().is_some_and(|r| r.chars().count() > 300) {
        problems.push(field_error("change_reason", "TOO_LONG"));
    }
    if problems.is_empty() {
        Ok(Checked {
            from,
            to,
            weekdays,
            note,
            reason,
            rest_day,
        })
    } else {
        Err(AppError::validation(problems))
    }
}

/// An ad-hoc pattern for custom times: the periods on every day the change applies on.
async fn adhoc_pattern(
    tx: &mut TenantTx,
    periods: &[CustomPeriodInput],
    weekdays: Option<&[i16]>,
) -> Result<Uuid, AppError> {
    if periods.is_empty() || periods.len() > 3 {
        return Err(invalid("custom_periods", "INVALID_VALUE"));
    }
    let days: Vec<u8> = match weekdays {
        Some(days) => days.iter().filter_map(|d| u8::try_from(*d).ok()).collect(),
        None => (1..=7).collect(),
    };
    let grid: Vec<PatternPeriodInput> = days
        .iter()
        .flat_map(|day| {
            periods.iter().map(|p| PatternPeriodInput {
                weekday: *day,
                start_time: p.start_time.clone(),
                end_time: p.end_time.clone(),
                unpaid_break_minutes: p.unpaid_break_minutes,
            })
        })
        .collect();
    let input = WorkPatternInput {
        name_ar: "أوقات مخصصة".to_owned(),
        name_en: "Custom times".to_owned(),
        kind: PatternKind::Fixed,
        color: Some(8),
        note: None,
        work_days: None,
        periods: Some(grid),
        ramadan_periods: None,
        late_grace_minutes: None,
        early_leave_grace_minutes: None,
        late_counts_from: None,
        check_in_opens_before: None,
        check_in_closes_after: None,
        check_out_closes_after: None,
        check_out_opens_before: None,
        flexible_start_minutes: None,
        missing_out_rule: None,
        open_mode: None,
        open_required_minutes: None,
        open_earliest: None,
        open_latest: None,
        ot_mode: None,
        ot_min_minutes: None,
        ot_needs_assignment: None,
        daily_cap_minutes: None,
        is_default: None,
        apply_from: None,
    };
    let n = normalize(&input).map_err(|mut error| {
        for detail in &mut error.details {
            detail.field = detail.field.replacen("periods", "custom_periods", 1);
        }
        error
    })?;
    let flags = RowFlags {
        is_adhoc: true,
        active: true,
        ..RowFlags::default()
    };
    insert(tx, &generated_code('X'), &n, 8, flags)
        .await?
        .ok_or_else(AppError::internal)
}

/// Needs `time.roster.assign` on every employee (company-wide for an org unit). DRAFT rows only.
pub async fn create_changes(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &RosterChangeInput,
) -> Result<RosterChangeResult, AppError> {
    let checked = check_change(input)?;
    let today = module.today();
    if checked.from < today && checked.reason.is_none() {
        return Err(invalid("change_reason", "REQUIRED"));
    }
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, ROSTER_ASSIGN).await?;
    ensure_setup(&mut tx).await?;
    let mut employees = Vec::new();
    if let Some(unit) = input.org_unit_id {
        caller.require(&mut tx, ROSTER_ASSIGN).await?;
        let known: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM org_units WHERE tenant_id = $1 AND id = $2)",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(unit)
        .fetch_one(&mut *tx)
        .await
        .map_err(query_failed("check org unit"))?;
        if !known {
            return Err(invalid("org_unit_id", "NOT_FOUND"));
        }
        guard_past_company(module, &mut tx, caller, checked.from).await?;
        refuse_confirmed_days(&mut tx, Affected::Company, checked.from, checked.to).await?;
    } else {
        for id in input.employee_ids.as_deref().unwrap_or(&[]) {
            employees.push(require_on_employee(&mut tx, caller, ROSTER_ASSIGN, *id).await?);
        }
        guard_past(module, &mut tx, caller, &employees, checked.from).await?;
        let affected = Affected::Employees(&employees);
        refuse_confirmed_days(&mut tx, affected, checked.from, checked.to).await?;
    }
    let book = load_book(&mut tx).await?;
    if let Some(shift) = input.shift_id
        && !book.pattern(shift).is_some_and(|p| p.active && !p.is_adhoc)
    {
        return Err(invalid("shift_id", "NOT_FOUND"));
    }
    if let Some(place) = input.work_location_id {
        let active: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM work_locations WHERE tenant_id = $1 AND id = $2 AND status = 'ACTIVE')",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(place)
        .fetch_one(&mut *tx)
        .await
        .map_err(query_failed("check the place of a shift"))?;
        if !active {
            return Err(invalid("work_location_id", "UNKNOWN_ID"));
        }
    }
    let shift_id = match &input.custom_periods {
        Some(periods) => {
            caller.require(&mut tx, SHIFT_MANAGE).await?;
            Some(adhoc_pattern(&mut tx, periods, checked.weekdays.as_deref()).await?)
        }
        None => input.shift_id,
    };
    // Overlapping temporaries (drafts and published) of the same employees.
    if input.kind == AssignmentKind::Temporary {
        let to = checked.to.unwrap_or(checked.from);
        let mut overlaps = Vec::new();
        for employee in &employees {
            for row in book.rows_of(employee.id) {
                if row.kind == AssignmentKind::Temporary && row.overlaps(checked.from, to) {
                    overlaps.push((employee.id, row.clone()));
                }
            }
        }
        if !overlaps.is_empty() {
            if input.replace_overlaps != Some(true) {
                let details = overlaps
                    .iter()
                    .map(|(employee, row)| {
                        let end = row.to.unwrap_or(row.from);
                        field_error(
                            employee.to_string(),
                            &format!(
                                "OVERLAP_{}_{}",
                                row.from.format("%Y%m%d"),
                                end.format("%Y%m%d")
                            ),
                        )
                    })
                    .collect();
                return Err(AppError {
                    code: ErrorCode::Conflict,
                    message: "The change overlaps an existing temporary schedule.".to_owned(),
                    details,
                });
            }
            let drafts: Vec<Uuid> = overlaps
                .iter()
                .filter(|(_, row)| row.status == AssignmentStatus::Draft)
                .map(|(_, row)| row.id)
                .collect();
            delete_rows(&mut tx, &drafts).await?;
        }
    }
    let targets: Vec<(Option<Uuid>, Option<Uuid>)> = match input.org_unit_id {
        Some(unit) => vec![(None, Some(unit))],
        None => employees.iter().map(|e| (Some(e.id), None)).collect(),
    };
    let mut ids = Vec::new();
    for (employee, unit) in targets {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO time_shift_assignments (tenant_id, shift_id, employee_id, org_unit_id, effective_from, \
             effective_to, kind, status, weekdays, note, rest_day, drafted_by_membership_id, published_at, \
             change_reason, work_location_id) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, 'DRAFT', $8, $9, $10, $11, NULL, $12, $13) RETURNING id",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(shift_id)
        .bind(employee)
        .bind(unit)
        .bind(checked.from)
        .bind(checked.to)
        .bind(input.kind.db_value())
        .bind(&checked.weekdays)
        .bind(&checked.note)
        .bind(checked.rest_day)
        .bind(caller.principal.membership_id)
        .bind(&checked.reason)
        .bind(input.work_location_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(query_failed("insert roster change"))?;
        ids.push(id);
    }
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: ROSTER_CHANGE,
            entity_type: "time_shift_assignment",
            entity_id: ids.first().copied(),
            before: None,
            after: Some(json!({
                "assignment_ids": ids, "kind": input.kind, "shift_id": shift_id, "rest_day": checked.rest_day,
                "org_unit_id": input.org_unit_id, "employees": employees.len(),
                "from": checked.from, "to": checked.to, "past": checked.from < today,
                "work_location_id": input.work_location_id,
            })),
        },
    )
    .await?;
    let items = wire_rows(&mut tx, &ids).await?;
    tx.commit().await?;
    Ok(RosterChangeResult { items })
}

async fn delete_rows(tx: &mut TenantTx, ids: &[Uuid]) -> Result<u64, AppError> {
    if ids.is_empty() {
        return Ok(0);
    }
    let done = sqlx::query(
        "DELETE FROM time_shift_assignments WHERE tenant_id = $1 AND id = ANY($2) AND status = 'DRAFT'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(ids)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("delete roster drafts"))?;
    Ok(done.rows_affected())
}

/// The caller may change `row` with `permission` (employee in reach / company-wide for a unit).
async fn require_on_row(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    permission: Permission,
    row: &AssignmentRow,
) -> Result<Option<EmployeeFacts>, AppError> {
    match row.employee_id {
        Some(employee) => Ok(Some(
            require_on_employee(tx, caller, permission, employee).await?,
        )),
        None => {
            caller.require(tx, permission).await?;
            Ok(None)
        }
    }
}

/// Needs `time.roster.assign`. Drafts only (409 PUBLISHED). Audited.
pub async fn delete_change(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<(), AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, ROSTER_ASSIGN).await?;
    let row = crate::book::assignment_row(&mut tx, id)
        .await?
        .ok_or_else(AppError::not_found)?;
    require_on_row(&mut tx, caller, ROSTER_ASSIGN, &row).await?;
    if row.status == AssignmentStatus::Published {
        return Err(conflict(
            "assignment_id",
            "PUBLISHED",
            "A published change is returned to draft with unpublish.",
        ));
    }
    delete_rows(&mut tx, &[id]).await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: ROSTER_DELETE,
            entity_type: "time_shift_assignment",
            entity_id: Some(id),
            before: Some(json!({
                "employee_id": row.employee_id, "org_unit_id": row.org_unit_id, "kind": row.kind,
                "shift_id": row.shift_id, "from": row.from, "to": row.to,
            })),
            after: None,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// The days `rows` can change ([`roster_requests`]): everybody when one of them is an org-unit row.
fn window_of(rows: &[AssignmentRow]) -> Option<Window> {
    let from = rows.iter().map(|r| r.from).min()?;
    let to = rows
        .iter()
        .map(|r| r.to)
        .collect::<Option<Vec<_>>>()
        .and_then(|days| days.into_iter().max());
    let employees = rows
        .iter()
        .map(|r| r.employee_id)
        .collect::<Option<BTreeSet<_>>>()
        .map(|ids| ids.into_iter().collect());
    Some(Window {
        employees,
        from,
        to,
    })
}

/// The drafts of a scope the caller reaches with `grants`, and the employees they affect.
struct ScopedDrafts {
    rows: Vec<AssignmentRow>,
    employees: Vec<Selected>,
}

async fn scoped_drafts(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    grants: &Grants,
    book: &ShiftBook,
    scope: &RosterScopeInput,
) -> Result<(NaiveDate, NaiveDate, ScopedDrafts), AppError> {
    let (from, to) = check_range(scope.from, scope.to)?;
    let selected = select_employees(tx, caller, grants, book, from, to, &scope.filter()).await?;
    let mut rows = Vec::new();
    let mut affected = HashSet::new();
    for s in &selected {
        for row in book.rows_of(s.facts.id) {
            let matches_shift = scope.shift_id.is_none_or(|id| row.shift_id == Some(id));
            if row.status == AssignmentStatus::Draft && row.overlaps(from, to) && matches_shift {
                rows.push(row.clone());
                affected.insert(s.facts.id);
            }
        }
    }
    // Org-unit drafts: company-wide holders only, never filtered to some employees.
    if grants.has_all() && !scope.some_employees() {
        for row in book.unit_rows() {
            let in_filter = scope
                .org_unit_id
                .is_none_or(|unit| row.org_unit_id == Some(unit));
            let matches_shift = scope.shift_id.is_none_or(|id| row.shift_id == Some(id));
            if row.status == AssignmentStatus::Draft
                && row.overlaps(from, to)
                && in_filter
                && matches_shift
            {
                rows.push(row.clone());
                for s in &selected {
                    if row.org_unit_id.is_some_and(|u| s.units.contains(&u)) {
                        affected.insert(s.facts.id);
                    }
                }
            }
        }
    }
    let employees = selected
        .into_iter()
        .filter(|s| affected.contains(&s.facts.id))
        .collect();
    Ok((from, to, ScopedDrafts { rows, employees }))
}

/// Needs `time.roster.assign`. Deletes the drafts of the scope. Audited.
pub async fn discard(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    scope: &RosterScopeInput,
) -> Result<RosterDiscardResult, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let grants = caller.grants(&mut tx, ROSTER_ASSIGN).await?;
    let book = load_book(&mut tx).await?;
    let (from, to, drafts) = scoped_drafts(&mut tx, caller, &grants, &book, scope).await?;
    let ids: Vec<Uuid> = drafts.rows.iter().map(|r| r.id).collect();
    let discarded = delete_rows(&mut tx, &ids).await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: ROSTER_DISCARD,
            entity_type: "time_roster",
            entity_id: None,
            before: Some(json!({"assignment_ids": ids})),
            after: Some(json!({"from": from, "to": to, "discarded": discarded})),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(RosterDiscardResult {
        discarded: i64::try_from(discarded).unwrap_or(i64::MAX),
    })
}

/// The labour-law warnings of the schedule as if the drafts were published (D7: never blocking).
fn publish_warnings(
    book: &ShiftBook,
    employees: &[Selected],
    from: NaiveDate,
    to: NaiveDate,
) -> Vec<RosterPublishWarning> {
    let mut out = Vec::new();
    for s in employees {
        let mut week: Option<(NaiveDate, i64)> = None;
        let flush = |week: Option<(NaiveDate, i64)>, out: &mut Vec<RosterPublishWarning>| {
            if let Some((start, minutes)) = week
                && minutes > 2880
            {
                out.push(RosterPublishWarning {
                    employee_id: s.facts.id,
                    date: CivilDate::from_naive(start.max(from)),
                    code: PatternWarningCode::WeeklyOver48,
                });
            }
        };
        for date in dates(from, to) {
            let resolved = book.resolve(s.facts.id, &s.units, date, true);
            let Some(plan) = book.plan(&resolved, date, book.ramadan(s.facts.id, date)) else {
                continue;
            };
            let start = date - Duration::days(i64::from(date.weekday().num_days_from_sunday()));
            if week.is_some_and(|(w, _)| w != start) {
                flush(week.take(), &mut out);
            }
            let minutes = if plan.work_day {
                plan.target_minutes()
            } else {
                0
            };
            week = Some((start, week.map_or(0, |(_, m)| m) + minutes));
            if !plan.work_day {
                continue;
            }
            let mut push = |code| {
                out.push(RosterPublishWarning {
                    employee_id: s.facts.id,
                    date: CivilDate::from_naive(date),
                    code,
                });
            };
            if minutes > 480 {
                push(PatternWarningCode::DailyOver8);
            }
            if let PlanKind::Fixed(periods) = &plan.kind
                && let (Some(first), Some(last)) = (periods.first(), periods.last())
            {
                let start = first.bounds(date).0;
                let end = periods
                    .iter()
                    .map(|p| p.bounds(date).1)
                    .max()
                    .unwrap_or(last.bounds(date).1);
                if (end - start).num_minutes() > 720 {
                    push(PatternWarningCode::SpanOver12);
                }
            }
        }
        flush(week, &mut out);
    }
    out
}

/// The conflicts across days (T-0262) of `employees` as if the drafts of `book` were published (the
/// caller keeps only the drafts being published, q730-2): each person's plans in his own zone,
/// approved leave and public holidays read through the calendar port (only whether a day is one).
async fn check_conflicts(
    module: &Attendance,
    tx: &mut TenantTx,
    book: &ShiftBook,
    employees: &[Selected],
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<RosterConflict>, AppError> {
    if employees.is_empty() {
        return Ok(Vec::new());
    }
    let week_start = tenancy::current_settings(tx).await?.week_start;
    let (first, last) = needed_range(from, to, week_start);
    let facts: Vec<EmployeeFacts> = employees.iter().map(|s| s.facts.clone()).collect();
    let zones = LocationZones::read(tx, &facts).await?;
    let ids: Vec<Uuid> = facts.iter().map(|f| f.id).collect();
    let leaves = module
        .calendar
        .approved_leave(tx, &ids, first, last)
        .await?;
    let holidays = module.calendar.holidays_of(tx, &ids, first, last).await?;
    let mut out = Vec::new();
    for s in employees {
        let days: Vec<PlannedDay> = dates(first, last)
            .map(|date| {
                let employee = s.facts.id;
                let ramadan = book.ramadan(employee, date);
                let plan = s
                    .employed(date)
                    .then(|| {
                        let resolved = book.resolve(employee, &s.units, date, true);
                        book.plan(&resolved, date, ramadan)
                    })
                    .flatten();
                let plan = zones.day(employee, plan, date).0;
                // T-0253 S2: the other half of a half-day leave is his to work, so the day is no "work on a
                // leave day". A half whose times the planned day no longer fits is one: the planner is told.
                let on_leave =
                    crate::half_leave::day_leave(&leaves, employee, date, plan.as_ref()).whole;
                PlannedDay {
                    date,
                    plan,
                    ramadan,
                    holiday: holidays.on(employee, date),
                    on_leave,
                }
            })
            .collect();
        out.extend(conflicts_of(s.facts.id, &days, from, to, week_start));
    }
    Ok(out)
}

/// The reason of an approved exception: `None` without `accept_legal_conflicts`.
fn legal_exception(input: &RosterPublishInput) -> Result<Option<String>, AppError> {
    let reason = trimmed(input.legal_exception_reason.as_deref());
    match (input.accept_legal_conflicts == Some(true), reason) {
        (false, None) => Ok(None),
        (false, Some(_)) => Err(invalid("legal_exception_reason", "ONLY_WITH_ACCEPT")),
        (true, None) => Err(invalid("legal_exception_reason", "REQUIRED")),
        (true, Some(reason)) if reason.chars().count() > MAX_EXCEPTION_REASON => {
            Err(invalid("legal_exception_reason", "TOO_LONG"))
        }
        (true, Some(reason)) => Ok(Some(reason)),
    }
}

/// 409 naming the articles and, per conflict, `{employee_id}`: `{CODE}_{yyyymmdd}`.
fn legal_conflict_error(legal: &[&RosterConflict]) -> AppError {
    let articles: BTreeSet<i32> = legal.iter().filter_map(|c| c.law_article).collect();
    let named = articles
        .iter()
        .map(|a| format!("Art. {a}"))
        .collect::<Vec<_>>()
        .join(", ");
    AppError {
        code: ErrorCode::Conflict,
        message: format!(
            "The roster breaks the Saudi Labor Law ({named}); see the publish preview, or record an approved exception."
        ),
        details: legal
            .iter()
            .map(|c| {
                field_error(
                    c.employee_id.to_string(),
                    &format!("{}_{}", c.code.as_str(), c.date.as_naive().format("%Y%m%d")),
                )
            })
            .collect(),
    }
}

/// Needs `time.roster.publish`. The drafts a publish of the scope would make effective + warnings.
pub async fn preview(
    module: &Attendance,
    caller: &Caller<'_>,
    scope: &RosterScopeInput,
) -> Result<RosterPublishPreview, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let grants = caller.grants(&mut tx, ROSTER_PUBLISH).await?;
    ensure_setup(&mut tx).await?;
    let book = load_book(&mut tx).await?;
    let (from, to, drafts) = scoped_drafts(&mut tx, caller, &grants, &book, scope).await?;
    let ids: Vec<Uuid> = drafts.rows.iter().map(|r| r.id).collect();
    let changes = wire_rows(&mut tx, &ids).await?;
    let judged = book.with_drafts_only(&ids.iter().copied().collect());
    let conflicts = check_conflicts(module, &mut tx, &judged, &drafts.employees, from, to).await?;
    let affected_requests = match window_of(&drafts.rows) {
        None => Vec::new(),
        Some(window) => {
            let after = (&judged, true);
            let found = roster_requests::on_removed_shifts(&mut tx, &window, &book, after).await?;
            roster_requests::visible(&mut tx, caller, roster_requests::as_found(&found)).await?
        }
    };
    tx.commit().await?;
    Ok(RosterPublishPreview {
        affected_requests,
        changes,
        employees: i64::try_from(drafts.employees.len()).unwrap_or(0),
        warnings: publish_warnings(&judged, &drafts.employees, from, to),
        blocked: conflicts.iter().any(|c| c.blocking),
        conflicts,
    })
}

/// Needs `time.roster.publish`. One audited batch; notifies the affected employees.
pub async fn publish(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &RosterPublishInput,
) -> Result<RosterPublishResult, AppError> {
    let exception = legal_exception(input)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let grants = caller.grants(&mut tx, ROSTER_PUBLISH).await?;
    ensure_setup(&mut tx).await?;
    let book = load_book(&mut tx).await?;
    let (from, to, drafts) = scoped_drafts(&mut tx, caller, &grants, &book, &input.scope()).await?;
    let ids: Vec<Uuid> = drafts.rows.iter().map(|r| r.id).collect();
    if let Some(first) = drafts.rows.iter().map(|r| r.from).min() {
        let facts: Vec<EmployeeFacts> = drafts.employees.iter().map(|s| s.facts.clone()).collect();
        let company = drafts.rows.iter().any(|r| r.org_unit_id.is_some());
        if company {
            guard_past_company(module, &mut tx, caller, first).await?;
        }
        guard_past(module, &mut tx, caller, &facts, first).await?;
        // Drafts may start before a sheet was confirmed; open ones have no last day.
        let last = drafts
            .rows
            .iter()
            .map(|r| r.to)
            .collect::<Option<Vec<_>>>()
            .and_then(|days| days.into_iter().max());
        let affected = if company {
            Affected::Company
        } else {
            Affected::Employees(&facts)
        };
        refuse_confirmed_days(&mut tx, affected, first, last).await?;
    }
    let judged = book.with_drafts_only(&ids.iter().copied().collect());
    let conflicts = if ids.is_empty() {
        Vec::new()
    } else {
        check_conflicts(module, &mut tx, &judged, &drafts.employees, from, to).await?
    };
    let legal: Vec<&RosterConflict> = conflicts.iter().filter(|c| c.blocking).collect();
    if !legal.is_empty() && exception.is_none() {
        return Err(legal_conflict_error(&legal));
    }
    let legal_audit: Vec<serde_json::Value> = legal
        .iter()
        .map(|c| json!({"employee_id": c.employee_id, "date": c.date, "code": c.code, "law_article": c.law_article}))
        .collect();
    // The reason is kept only when it covered a legal conflict.
    let exception_reason = if legal.is_empty() { None } else { exception };
    let batch = Uuid::now_v7();
    let now = module.now();
    let published = if ids.is_empty() {
        0
    } else {
        sqlx::query(
            "UPDATE time_shift_assignments SET status = 'PUBLISHED', published_by_membership_id = $3, \
             published_at = $4, publish_batch_id = $5 WHERE tenant_id = $1 AND id = ANY($2) AND status = 'DRAFT'",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(&ids)
        .bind(caller.principal.membership_id)
        .bind(now)
        .bind(batch)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("publish roster"))?
        .rows_affected()
    };
    // The requests of the days that lose their shift: the waiting ones end here, the approved ones are listed.
    let requests = match window_of(&drafts.rows) {
        None => roster_requests::Outcome::default(),
        Some(window) => {
            let after = (&judged, true);
            let found = roster_requests::on_removed_shifts(&mut tx, &window, &book, after).await?;
            roster_requests::close(module, &mut tx, caller, meta, found).await?
        }
    };
    let mut notified = 0;
    let wanted = input.notify.unwrap_or(true);
    if published > 0 && wanted && tenancy::current_settings(&mut tx).await?.notify_on_publish {
        let first = drafts.rows.iter().map(|r| r.from).min().unwrap_or(from);
        for s in &drafts.employees {
            let Some(membership) = s.facts.membership_id else {
                continue;
            };
            let notice = alerts::Notice::new(
                alerts::NotificationKind::SchedulePublished,
                alerts::EntityType::Schedule,
                batch,
            )
            .about(Some(s.facts.id))
            .with(alerts::NotificationParams {
                due_date: Some(CivilDate::from_naive(first)),
                ..alerts::NotificationParams::default()
            });
            notified += alerts::notify(&mut tx, &notice, &[membership]).await?;
        }
    }
    let drafted_by: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT drafted_by_membership_id FROM time_shift_assignments \
         WHERE tenant_id = $1 AND id = ANY($2) AND drafted_by_membership_id IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&ids)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("read drafters"))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: ROSTER_PUBLISHED,
            entity_type: "time_roster_batch",
            entity_id: Some(batch),
            before: None,
            after: Some(json!({
                "from": from, "to": to, "published": published, "employees": drafts.employees.len(),
                "assignment_ids": ids, "drafted_by": drafted_by, "published_by": caller.principal.membership_id,
                "notified": notified, "legal_conflicts": legal_audit,
                "legal_exception_reason": exception_reason,
                "requests_on_removed_shifts": requests.audit(),
            })),
        },
    )
    .await?;
    let affected_requests = roster_requests::visible(&mut tx, caller, requests.list()).await?;
    tx.commit().await?;
    Ok(RosterPublishResult {
        closed_requests: i64::try_from(requests.closed.len()).unwrap_or(i64::MAX),
        affected_requests,
        batch_id: batch,
        published: i64::try_from(published).unwrap_or(i64::MAX),
        notified: i64::try_from(notified).unwrap_or(i64::MAX),
    })
}

/// Needs `time.roster.publish`. Future published changes back to draft (409 PAST_DATE). Audited.
pub async fn unpublish(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &RosterUnpublishInput,
) -> Result<RosterUnpublishResult, AppError> {
    if input.assignment_ids.is_empty() || input.assignment_ids.len() > MAX_CHANGE_EMPLOYEES {
        return Err(invalid("assignment_ids", "INVALID_VALUE"));
    }
    let today = module.today();
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, ROSTER_PUBLISH).await?;
    let mut ids = Vec::new();
    let mut rows = Vec::new();
    for id in &input.assignment_ids {
        let row = crate::book::assignment_row(&mut tx, *id)
            .await?
            .ok_or_else(AppError::not_found)?;
        require_on_row(&mut tx, caller, ROSTER_PUBLISH, &row).await?;
        if row.status != AssignmentStatus::Published {
            continue;
        }
        if row.from <= today {
            return Err(conflict(
                "assignment_ids",
                "PAST_DATE",
                "A change that already started cannot return to draft.",
            ));
        }
        ids.push(*id);
        rows.push(row);
    }
    let before = load_book(&mut tx).await?;
    let done = if ids.is_empty() {
        0
    } else {
        sqlx::query(
            "UPDATE time_shift_assignments SET status = 'DRAFT', published_by_membership_id = NULL, \
             published_at = NULL, publish_batch_id = NULL WHERE tenant_id = $1 AND id = ANY($2)",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(&ids)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("unpublish roster"))?
        .rows_affected()
    };
    // The days fall back to what stands under the change: the requests of a shift that is gone end here.
    let requests = match window_of(&rows) {
        None => roster_requests::Outcome::default(),
        Some(window) => {
            let now = load_book(&mut tx).await?;
            let after = (&now, false);
            let found =
                roster_requests::on_removed_shifts(&mut tx, &window, &before, after).await?;
            roster_requests::close(module, &mut tx, caller, meta, found).await?
        }
    };
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: ROSTER_UNPUBLISH,
            entity_type: "time_roster",
            entity_id: None,
            before: Some(json!({"assignment_ids": ids})),
            after: Some(json!({
                "unpublished": done, "requests_on_removed_shifts": requests.audit(),
            })),
        },
    )
    .await?;
    let affected_requests = roster_requests::visible(&mut tx, caller, requests.list()).await?;
    tx.commit().await?;
    Ok(RosterUnpublishResult {
        closed_requests: i64::try_from(requests.closed.len()).unwrap_or(i64::MAX),
        affected_requests,
        unpublished: i64::try_from(done).unwrap_or(i64::MAX),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> RosterChangeInput {
        RosterChangeInput {
            employee_ids: Some(vec![Uuid::now_v7()]),
            org_unit_id: None,
            kind: AssignmentKind::Temporary,
            shift_id: Some(Uuid::now_v7()),
            custom_periods: None,
            rest_day: None,
            from: CivilDate::from_ymd(2026, 12, 17).unwrap(),
            to: CivilDate::from_ymd(2026, 12, 19),
            weekdays: None,
            note: None,
            replace_overlaps: None,
            change_reason: None,
            work_location_id: None,
        }
    }

    #[test]
    fn change_shapes() {
        assert!(check_change(&input()).is_ok());
        let mut no_end = input();
        no_end.to = None;
        assert!(check_change(&no_end).is_err(), "a temporary needs an end");
        let mut unit_temp = input();
        unit_temp.employee_ids = None;
        unit_temp.org_unit_id = Some(Uuid::now_v7());
        assert!(
            check_change(&unit_temp).is_err(),
            "unit changes are standing only"
        );
        let mut two = input();
        two.rest_day = Some(true);
        assert!(check_change(&two).is_err(), "one of shift / custom / rest");
        let mut rest = input();
        rest.shift_id = None;
        rest.rest_day = Some(true);
        assert!(check_change(&rest).unwrap().rest_day);
        let mut standing_rest = rest.clone();
        standing_rest.kind = AssignmentKind::Standing;
        assert!(check_change(&standing_rest).is_err());
        let mut long = input();
        long.to = CivilDate::from_ymd(2027, 12, 31);
        assert!(check_change(&long).is_err());
        let mut days = input();
        days.weekdays = Some(vec![4, 4]);
        assert!(check_change(&days).is_err());
    }

    #[test]
    fn csv_cells_are_quoted_and_never_formulas() {
        assert_eq!(csv_cell("plain"), "plain");
        assert_eq!(csv_cell("a,b"), "\"a,b\"");
        assert_eq!(csv_cell("=1+1"), "'=1+1");
        assert_eq!(csv_cell("say \"hi\""), "\"say \"\"hi\"\"\"");
    }
}
