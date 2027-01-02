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
//!
//! Part 2b (migration 0042):
//! - [`confirm`] stores the numbers as a version that never changes; a confirmed sheet is READ from
//!   that version. [`reopen`] is refused once the pay run was sent or a difference was settled.
//! - A fact that reaches a confirmed day ([`fact_changed`], called by whoever writes the fact, in the
//!   same transaction) becomes a DIFFERENCE; a schedule change on it is refused. [`differences`]
//!   lists them and [`decide_difference`] settles each one once.
//! - Locks: confirm, reopen and settling a difference hold the legal entity's advisory lock alone;
//!   facts and schedule changes share it. So a fact is either in the version or a difference, never
//!   neither and never both.
//! - A DAY of a person belongs to the sheet of ONE legal entity: the one that employed him on that
//!   day ([`people::entities`]). Somebody who moved stands on both sheets of the month, each with
//!   its own days, whichever is confirmed first.
//!
//! Part 3: [`pay_month`] gives payroll the month, [`added_differences`] what HR added to a salary.
//!
//! T-0256 S1: [`board()`] lists the issues of a day or a range of days by kind, and
//! [`act_on_board`] applies, waives or undoes them in bulk as decisions of this sheet (no second
//! store); [`mark_ready`] / [`clear_ready`] mark days as ready for payroll (migration 0084) and
//! [`ready_days`] shows which days are ready and which still hold open rows.

mod board;
mod board_shapes;
mod closed_shapes;
mod confirm;
mod dates;
mod days;
mod differences;
mod export;
mod leaver;
mod list;
mod me;
mod month_end;
mod pay;
mod places;
mod read;
mod ready;
mod reconcile;
mod review;
mod settling;
mod shapes;
mod switches;
mod taken;
mod unpaid;
mod value;
mod waiting;
mod write;

use std::collections::{HashMap, HashSet};

use access::{AccessDenied, Caller, DataScope, DefaultRole, Grants, Permission, Subject, Target};
use chrono::{DateTime, Datelike, Months, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, EmployeeRef, ErrorCode, Timestamp};
use people::directory::EmployeeFacts;
use people::entities::{EntityHistory, entity_histories};
use sqlx::Row;
use tenancy::settings::SheetPolicy;
use uuid::Uuid;

pub use board::{BoardFilter, act as act_on_board, board};
pub use board_shapes::*;
pub use closed_shapes::*;
pub use confirm::{confirm, history, reopen};
pub use dates::SheetDates;
pub use differences::{
    DIFFERENCE_MOVE, DifferenceFilter, decide_difference, difference, differences, move_difference,
};
pub use export::{SheetExport, export_data, record_export};
pub use leaver::{
    LeaverDay, LeaverDayItem, LeaverDays, LeaverRequest, LeaverRequestKind, holders_over,
    holders_over_each, may_confirm_days_of, may_read_days_of, unreviewed_days,
};
pub use list::{
    confirmed_at, confirmed_days, first_days, last_confirmed_of, months_confirmed, sheets,
    versions_confirmed_at,
};
pub use me::my_month;
pub use month_end::{
    MONTH_END_JOB, MonthEndHandler, Ran, entities as month_end_entities, run as run_month_end,
};
pub use pay::{
    AddedDifference, ChangedDays, CorrectedMonth, LeftOutPunches, OpenDay, PayDays, PayMonth,
    PaySheet, PayVersion, added_differences, confirmations, corrected_month, differences_of,
    left_out_punches, open_days, pay_month, settled_outside, versions_in_force, versions_of,
};
pub use places::{GroupSheet, SheetKey, SheetOf, SheetPlaces};
pub use read::{ItemFilter, PeopleFilter, employees, items, sheet};
pub use ready::{clear_ready, mark_ready, ready_days};
pub(crate) use reconcile::{Affected, any_confirmed, refuse_confirmed_days};
pub use reconcile::{FactDays, fact_changed, holiday_changed};
pub use review::{
    APPROVAL_TYPE_CODE as REVIEW_TYPE_CODE, REVIEW_DECIDED, ReviewApplied, ReviewDecisionHandler,
    apply as apply_review, approval_type as review_type,
};
pub use settling::{
    OpenDifference, SettledDifference, hold_sheets, is_difference_of, open_of_person,
    settle_in_settlement,
};
pub use shapes::*;
pub(crate) use switches::policy_at;
pub use switches::{SheetSwitches, SwitchesOf};
pub use taken::{AnsweredDay, LeaveTaken, answered_days, days_judged, days_with_difference};
pub use unpaid::{PaidPerson, PaidWithout, paid_without_of, run_locked};
pub use waiting::{
    SheetForPay, SheetReminder, SheetsWaitFor, confirmed_from, days_of, for_pay, may_confirm,
    may_confirm_each, remind, waits_for,
};
pub(crate) use write::own_record;
pub use write::{decide, exclude, include, opinion, team_review, undo};

use crate::report::parse_month;
use crate::{
    ATTENDANCE_READ, AbsenceCalendar, Attendance, LeaveMask, PayrollLocks, PendingLeave,
    ensure_setup, field_error, invalid, query_failed,
};
use days::{Decidable, Facts, SheetDay};
use places::Places;

/// The most decisions of one call.
pub const MAX_DECISIONS: usize = 200;

/// The confirmed version in force.
#[derive(Debug, Clone, Copy)]
struct Version {
    id: Uuid,
    by: Uuid,
    at: DateTime<Utc>,
    closed_through: NaiveDate,
    /// The first judged day when it is before the month (T-0288 S2).
    counted_from: Option<NaiveDate>,
    without_effect: bool,
    /// Left out of pay as a whole, on purpose (T-0288 S2c); always without effect.
    left_out: bool,
    policy: SheetPolicy,
}

/// The stored sheet row; none exists before the first answer.
#[derive(Debug, Clone, Copy)]
struct Stored {
    id: Uuid,
    entity: Uuid,
    /// The pay group whose sheet it is (T-0288 S2); None = the sheet of the legal entity.
    group: Option<Uuid>,
    month: NaiveDate,
    version_count: i32,
    /// Set while it is confirmed.
    version: Option<Version>,
    /// The days after the closing day were judged for this version.
    later_days_judged: bool,
    /// The approval request the version in force still waits for (T-0244 S6): the numbers hold, but pay does
    /// not read the sheet as confirmed yet.
    review: Option<Uuid>,
}

impl Stored {
    /// The last day the confirmed sheet answers for: the closing day, or the end of the month once
    /// the later days were judged. The sheet of a pay group ends on its closing day: the next day is on its next sheet.
    fn judged_through(&self, version: &Version) -> NaiveDate {
        if self.later_days_judged && self.group.is_none() {
            last_day(self.month)
        } else {
            version.closed_through
        }
    }
}

/// The last day of the month that starts on `first`.
fn last_day(first: NaiveDate) -> NaiveDate {
    first
        .checked_add_months(Months::new(1))
        .and_then(|next| next.pred_opt())
        .unwrap_or(first)
}

/// `YYYY-MM` of a day.
fn month_text(day: NaiveDate) -> String {
    format!("{:04}-{:02}", day.year(), day.month())
}

/// One sheet, with the policy and the days it judges.
struct Scope {
    entity: Uuid,
    /// Set on the sheet of a pay group.
    group: Option<Uuid>,
    /// The first day of its month.
    month: NaiveDate,
    /// The first judged day: that of the month, or an earlier one of a pay group with a cut-off day (T-0288 S2).
    from: NaiveDate,
    to: NaiveDate,
    closes_on: NaiveDate,
    /// The last judged day; before `from` when no day is over.
    last: NaiveDate,
    /// The moment an open sheet is read at: the days of a person read in his own time zone stop at
    /// the last one over in it (q709-2). None on a confirmed sheet.
    now: Option<DateTime<Utc>>,
    policy: SheetPolicy,
    stored: Option<Stored>,
    /// Who stands on it, and with which days.
    places: Places,
}

impl Scope {
    fn of(&self) -> SheetOf {
        SheetOf {
            entity: self.entity,
            group: self.group,
        }
    }

    /// What [`Places`] calls the sheet.
    fn key(&self) -> (Uuid, NaiveDate) {
        (self.entity, self.month)
    }

    /// The version the sheet is read from while it is confirmed.
    fn version(&self) -> Option<Version> {
        self.stored.and_then(|stored| stored.version)
    }
}

/// A person on the sheet, without his days.
#[derive(Clone)]
struct Person {
    facts: EmployeeFacts,
    subject: Subject,
    name: EmployeeRef,
    own: bool,
    history: EntityHistory,
}

impl Person {
    /// His first and his last day on the sheet.
    fn days_on(&self, scope: &Scope) -> Option<(NaiveDate, NaiveDate)> {
        let places = &scope.places;
        places.days(scope.key(), &self.facts, &self.history, scope.to)
    }
}

fn days_in(
    facts: &EmployeeFacts,
    history: &EntityHistory,
    entity: Uuid,
    (from, to): (NaiveDate, NaiveDate),
) -> Option<(NaiveDate, NaiveDate)> {
    let last = facts.end_date.map_or(to, |end| end.min(to));
    history.days_in(entity, from.max(facts.hire_date), last)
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

/// What a caller gets for an id that is unknown or not his to see: only a caller who reaches the whole
/// company is told which of the two it is.
fn unknown(grants: &Grants) -> AppError {
    if grants.has_all() {
        AppError::not_found()
    } else {
        AccessDenied.into()
    }
}

/// Everything known about a set of people of one sheet.
#[derive(Default)]
struct Records {
    /// The days are the confirmed ones: the decisions hold and nothing waits.
    frozen: bool,
    days: HashMap<Uuid, Vec<SheetDay>>,
    decisions: HashMap<DayKey, StoredDecision>,
    opinions: HashMap<DayKey, StoredOpinion>,
    exclusions: HashMap<Uuid, StoredExclusion>,
    corrections: HashMap<(Uuid, NaiveDate), SheetPendingCorrection>,
    /// The short absences that wait or were approved.
    short_absences: HashMap<(Uuid, NaiveDate), Vec<SheetShortAbsence>>,
    /// The overtime requests that wait, were approved or were refused.
    overtime_requests: HashMap<(Uuid, NaiveDate), Vec<SheetOvertimeRequest>>,
    leaves: HashMap<Uuid, Vec<PendingLeave>>,
    accepted_this_year: HashMap<Uuid, i64>,
    /// What the pay groups state: kept with the version, or now on an open sheet. None: not known.
    switches: Option<SwitchesOf>,
}

impl Records {
    /// The decision on this row while the day is as it was then. A confirmed day without the row was exempt from punching: its
    /// decision is kept and counts for nothing.
    fn decision(&self, employee: Uuid, day: &SheetDay, item: Decidable) -> Option<&StoredDecision> {
        self.decisions.get(&(employee, day.date, item)).filter(|d| {
            if self.frozen {
                day.has(item)
            } else {
                d.facts == day.facts(item)
            }
        })
    }

    /// A decision was made on this row and the day changed since.
    fn day_changed(&self, employee: Uuid, day: &SheetDay, item: Decidable) -> bool {
        !self.frozen
            && self
                .decisions
                .get(&(employee, day.date, item))
                .is_some_and(|d| d.facts != day.facts(item))
    }

    /// An absence that deducts nothing: HR excused it, or the whole day was allowed (T-0237).
    fn excused(&self, employee: Uuid, day: &SheetDay) -> bool {
        day.absence_excused
            || self
                .decision(employee, day, Decidable::Absence)
                .is_some_and(|d| d.code == SheetDecisionCode::Excused)
    }

    /// The day with the decisions in force applied: what the sheet counts.
    fn value(&self, employee: Uuid, day: &SheetDay) -> SheetDayValue {
        let mut value = day.value();
        value.absence_excused = self.excused(employee, day);
        value.minutes_waived = self.decision(employee, day, Decidable::Policy).is_some();
        value.missing_punch_not_worked = day.may_be_not_worked()
            && self
                .decision(employee, day, Decidable::MissingPunch)
                .is_some_and(|d| d.code == SheetDecisionCode::NotWorked);
        if let Some(decision) = self.decision(employee, day, Decidable::Overtime) {
            let accepted = decision.accepted_minutes.unwrap_or(0);
            value.overtime_accepted_minutes = accepted;
            value.overtime_refused_minutes = decision.computed_minutes.unwrap_or(0) - accepted;
            value.overtime_waiting_minutes = 0;
        }
        value
    }

    /// Adds the overtime accepted on this sheet to the sum of the other months; an answer on a day that
    /// changed since does not count.
    fn count_this_month(&mut self, year: i32) {
        let accepted: Vec<(Uuid, i64)> = self
            .decisions
            .iter()
            .filter(|((_, date, _), _)| date.year() == year)
            .filter_map(|((employee, date, item), decision)| {
                let day = self.day(*employee, *date)?;
                self.decision(*employee, day, *item)?;
                Some((*employee, decision.accepted_minutes?))
            })
            .collect();
        for (employee, minutes) in accepted {
            *self.accepted_this_year.entry(employee).or_default() += minutes;
        }
    }

    fn day(&self, employee: Uuid, date: NaiveDate) -> Option<&SheetDay> {
        self.days.get(&employee)?.iter().find(|d| d.date == date)
    }
}

/// `YYYY-MM`, or 400.
fn month_of(month: &str) -> Result<(NaiveDate, NaiveDate), AppError> {
    parse_month(month).ok_or_else(|| invalid("month", "INVALID_FORMAT"))
}

/// The sheet `of` the month starting `month`: 404 for an unknown legal entity (another company's included) and for a pay group
/// without a sheet of its own in that month, 400 for a month that has not started (of a pay group: whose days have not). The caller's
/// permission is checked before.
async fn open_scope(
    module: &Attendance,
    tx: &mut TenantTx,
    of: SheetOf,
    (month, _): (NaiveDate, NaiveDate),
) -> Result<Scope, AppError> {
    let known = tenancy::legal_entities::names(tx).await?;
    if !known.iter().any(|(id, _, _)| *id == of.entity) {
        return Err(AppError::not_found());
    }
    let today = module.today();
    let soonest = match of.group {
        Some(_) => today.checked_add_months(Months::new(1)).unwrap_or(today),
        None => today,
    };
    if month > soonest {
        return Err(invalid("month", "IN_THE_FUTURE"));
    }
    ensure_setup(tx).await?;
    month_end::ensure_schedule(tx, module.now()).await?;
    let scope = scope_of(module.payroll_locks.as_ref(), tx, of, month, module.now()).await?;
    let scope = scope.ok_or_else(AppError::not_found)?;
    if scope.from > today {
        return Err(invalid("month", "IN_THE_FUTURE"));
    }
    Ok(scope)
}

/// The sheet that judges the day `date` of `employee`, and whether it is confirmed.
pub(crate) async fn sheet_of_day(
    locks: &dyn PayrollLocks,
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    date: NaiveDate,
) -> Result<(SheetKey, bool), AppError> {
    let histories = entity_histories(tx, std::slice::from_ref(employee)).await?;
    let history = histories
        .get(&employee.id)
        .cloned()
        .unwrap_or_else(|| EntityHistory::new(employee.legal_entity_id, Vec::new()));
    let key = places::of_day(locks, tx, employee.id, &history, date).await?;
    let confirmed = stored_sheet(tx, key.of, key.month)
        .await?
        .is_some_and(|sheet| {
            sheet
                .version
                .is_some_and(|version| date <= sheet.judged_through(&version))
        });
    Ok((key, confirmed))
}

/// The scope of a sheet of a known legal entity at `now`; None for a pay group without a sheet of its own in that month. A
/// confirmed sheet keeps the policy, the days and the people it was confirmed with.
async fn scope_of(
    locks: &dyn PayrollLocks,
    tx: &mut TenantTx,
    of: SheetOf,
    month: NaiveDate,
    now: DateTime<Utc>,
) -> Result<Option<Scope>, AppError> {
    let today = approvals::saudi_date(now);
    let SheetOf { entity, group } = of;
    let stored = stored_sheet(tx, of, month).await?;
    if let Some((stored, version)) = stored.and_then(|stored| Some((stored, stored.version?))) {
        return Ok(Some(Scope {
            entity,
            group,
            month,
            from: version.counted_from.unwrap_or(month),
            to: match group {
                Some(_) => version.closed_through,
                None => last_day(month),
            },
            closes_on: version.closed_through,
            last: version.closed_through,
            now: None,
            policy: version.policy,
            places: Places::kept(tx, &stored, &version).await?,
            stored: Some(stored),
        }));
    }
    let (places, own) = Places::now(locks, tx, of, month).await?;
    let policy = tenancy::settings::sheet_policy(tx).await?;
    let (from, to, closes_on) = match (group, own) {
        (Some(_), None) => return Ok(None),
        // All its days are judged: the closing day of the company is for the calendar month.
        (_, Some(own)) => (
            own.from.min(places.first(month).unwrap_or(own.from)),
            own.to,
            own.to,
        ),
        (None, None) => {
            let to = last_day(month);
            let closes_on = policy
                .close_day
                .and_then(|day| month.with_day(u32::try_from(day).ok()?))
                .unwrap_or(to);
            (places.first(month).unwrap_or(month), to, closes_on)
        }
    };
    Ok(Some(Scope {
        entity,
        group,
        month,
        from,
        to,
        closes_on,
        last: closes_on.min(today.pred_opt().unwrap_or(today)),
        now: Some(now),
        policy,
        stored,
        places,
    }))
}

/// The columns [`to_stored`] reads, from `time_sheets s LEFT JOIN time_sheet_versions v` (the version
/// in force).
macro_rules! stored_columns {
    () => {
        "s.id, s.legal_entity_id, s.pay_group_id, s.month, s.version_count, \
         s.later_days_version_id IS NOT DISTINCT FROM s.current_version_id AS later_days_judged, \
         v.id AS version_id, v.confirmed_by_membership_id, v.confirmed_at, v.closed_through, \
         v.counted_from, v.without_effect, v.left_out, v.policy, \
         CASE WHEN s.review_pending THEN v.review_request_id END AS review_request_id"
    };
}
pub(crate) use stored_columns;

fn to_stored(row: &sqlx::postgres::PgRow) -> Result<Stored, AppError> {
    let read = || query_failed("decode attendance sheet");
    let version: Option<Uuid> = row.try_get("version_id").map_err(read())?;
    let version = match version {
        None => None,
        Some(id) => {
            let policy: serde_json::Value = row.try_get("policy").map_err(read())?;
            Some(Version {
                id,
                by: row.try_get("confirmed_by_membership_id").map_err(read())?,
                at: row.try_get("confirmed_at").map_err(read())?,
                closed_through: row.try_get("closed_through").map_err(read())?,
                counted_from: row.try_get("counted_from").map_err(read())?,
                without_effect: row.try_get("without_effect").map_err(read())?,
                left_out: row.try_get("left_out").map_err(read())?,
                policy: serde_json::from_value(policy).map_err(|_| {
                    tracing::error!("the policy of a confirmed attendance sheet is not readable");
                    AppError::internal()
                })?,
            })
        }
    };
    Ok(Stored {
        id: row.try_get("id").map_err(read())?,
        entity: row.try_get("legal_entity_id").map_err(read())?,
        group: row.try_get("pay_group_id").map_err(read())?,
        month: row.try_get("month").map_err(read())?,
        version_count: row.try_get("version_count").map_err(read())?,
        version,
        later_days_judged: row.try_get("later_days_judged").map_err(read())?,
        review: row.try_get("review_request_id").map_err(read())?,
    })
}

async fn stored_sheet(
    tx: &mut TenantTx,
    of: SheetOf,
    month: NaiveDate,
) -> Result<Option<Stored>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        stored_columns!(),
        " FROM time_sheets s \
         LEFT JOIN time_sheet_versions v ON v.tenant_id = s.tenant_id AND v.id = s.current_version_id \
         WHERE s.tenant_id = $1 AND s.legal_entity_id = $2 AND s.month = $3 AND s.pay_group_id IS NOT DISTINCT FROM $4"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(of.entity)
    .bind(month)
    .bind(of.group)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read attendance sheet"))?;
    row.as_ref().map(to_stored).transpose()
}

/// The id of the row of a sheet, created when it is needed first.
async fn ensure_sheet(tx: &mut TenantTx, of: SheetOf, month: NaiveDate) -> Result<Uuid, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    // No key is named: either of the two unique ones, of the legal entity or of the pay group.
    sqlx::query(
        "INSERT INTO time_sheets (tenant_id, legal_entity_id, month, pay_group_id) VALUES ($1, $2, $3, $4) \
         ON CONFLICT DO NOTHING",
    )
    .bind(tenant)
    .bind(of.entity)
    .bind(month)
    .bind(of.group)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("create attendance sheet"))?;
    sqlx::query_scalar(
        "SELECT id FROM time_sheets WHERE tenant_id = $1 AND legal_entity_id = $2 AND month = $3 \
         AND pay_group_id IS NOT DISTINCT FROM $4",
    )
    .bind(tenant)
    .bind(of.entity)
    .bind(month)
    .bind(of.group)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find attendance sheet"))
}

/// The grants that open the sheet: `time.attendance.read` beyond oneself. 403 for a caller who
/// reaches only his own record (he has his own page, spec ux/15 §11).
async fn read_grants(
    module: &Attendance,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    of: SheetOf,
) -> Result<Grants, AppError> {
    let reach = Reach::of(module, tx, caller, ATTENDANCE_READ).await?;
    let grants = Reach {
        grants: beyond_self(&reach.grants),
        ..reach
    }
    .on(of);
    if grants.is_empty() {
        return Err(AccessDenied.into());
    }
    Ok(grants)
}

/// The grants of a permission the caller may not hold: none instead of 403.
async fn held(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    permission: Permission,
) -> Result<Grants, AppError> {
    match caller.grants(tx, permission).await {
        Ok(grants) => Ok(grants),
        Err(error) if error.code == ErrorCode::Forbidden => Ok(Grants::none()),
        Err(error) => Err(error),
    }
}

/// Whom the caller reaches with one permission, and the sheets of pay groups he is the named reviewer of (T-0288 S2b).
#[derive(Debug, Clone)]
struct Reach {
    grants: Grants,
    reviews: Vec<SheetOf>,
}

impl Reach {
    /// 403 for whoever has neither.
    async fn of(
        module: &Attendance,
        tx: &mut TenantTx,
        caller: &Caller<'_>,
        permission: Permission,
    ) -> Result<Self, AppError> {
        let member = caller.principal.membership_id;
        let reviews = module.payroll_locks.reviewed_by(tx, member).await?;
        let grants = if reviews.is_empty() {
            caller.grants(tx, permission).await?
        } else {
            held(tx, caller, permission).await?
        };
        Ok(Reach { grants, reviews })
    }

    /// What he reaches on the sheet `of`: as its reviewer everybody on it, who all count as people of its legal entity there. Use it
    /// for the people of that sheet only.
    fn on(&self, of: SheetOf) -> Grants {
        let all = self
            .reviews
            .contains(&of)
            .then_some(DataScope::LegalEntity(of.entity));
        Grants::new(self.grants.scopes().iter().copied().chain(all))
    }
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

/// Everyone who stands on the sheet with a day of `from..=to`.
async fn members_of(
    tx: &mut TenantTx,
    (sheet, places): ((Uuid, NaiveDate), &Places),
    (from, to): (NaiveDate, NaiveDate),
) -> Result<Vec<EmployeeFacts>, AppError> {
    let mut people = match places.of_group() {
        Some(ids) => people::directory::employee_facts_of(tx, &ids).await?,
        None => people::directory::employees_employed_between(tx, from, to).await?,
    };
    let histories = entity_histories(tx, &people).await?;
    people.retain(|person| {
        histories.get(&person.id).is_some_and(|history| {
            places
                .days(sheet, person, history, to)
                .is_some_and(|(_, last)| last >= from)
        })
    });
    Ok(people)
}

/// The people of the sheet, by employee code: everyone the entity employed on some day of the
/// month; on a confirmed sheet the people it was confirmed with. `only` limits the set before
/// anything is computed. Reach is the caller's to check.
async fn people_of(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    scope: &Scope,
    only: Option<&HashSet<Uuid>>,
) -> Result<Vec<Person>, AppError> {
    let mut employees = match scope.version() {
        Some(version) if !version.without_effect => {
            let ids = reconcile::people_on(tx, version.id).await?;
            people::directory::employee_facts_of(tx, &ids).await?
        }
        _ => members_of(tx, (scope.key(), &scope.places), (scope.from, scope.to)).await?,
    };
    employees.retain(|e| only.is_none_or(|ids| ids.contains(&e.id)));
    people_from(tx, caller, scope.entity, employees).await
}

/// `employees` with their names and their place in the company, by employee code. On a sheet of
/// `entity` a person counts as one of that legal entity for the reach of the caller, also after he
/// moved: the days are from his time there.
async fn people_from(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    entity: Uuid,
    employees: Vec<EmployeeFacts>,
) -> Result<Vec<Person>, AppError> {
    let ids: Vec<Uuid> = employees.iter().map(|e| e.id).collect();
    let mut subjects = people::directory::subjects_of(tx, &ids).await?;
    let mut histories = entity_histories(tx, &employees).await?;
    let mut names: HashMap<Uuid, EmployeeRef> = people::insights::employee_refs(tx, &ids)
        .await?
        .into_iter()
        .map(|name| (name.id, name))
        .collect();
    let mut people: Vec<Person> = employees
        .into_iter()
        .filter_map(|facts| {
            Some(Person {
                subject: Subject {
                    legal_entity_id: Some(entity),
                    ..subjects.remove(&facts.id)?
                },
                history: histories.remove(&facts.id)?,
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

/// The caller reaches every person of the sheet. An empty sheet needs the whole company.
fn covers_all(grants: &Grants, caller: &Caller<'_>, people: &[Person]) -> bool {
    grants.has_all()
        || (!people.is_empty() && people.iter().all(|person| covers(grants, caller, person)))
}

fn covers(grants: &Grants, caller: &Caller<'_>, person: &Person) -> bool {
    grants.has_all() || grants.covers(&caller.principal, &Target::Subject(person.subject.clone()))
}

/// What `caller` may see of the types of the leaves that wait in `records` (T-0247): read before the transaction
/// ends, applied when the answer is made.
async fn mask_of(
    module: &Attendance,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    records: &Records,
) -> Result<LeaveMask, AppError> {
    let leaves = records
        .leaves
        .iter()
        .flat_map(|(employee, leaves)| {
            leaves
                .iter()
                .map(|leave| (*employee, leave.leave_type_code.clone()))
        })
        .collect();
    crate::leave_mask(module.calendar.as_ref(), tx, caller, leaves).await
}

/// The days and the stored answers of `people`.
async fn records_of(
    module: &Attendance,
    tx: &mut TenantTx,
    scope: &Scope,
    people: &[Person],
) -> Result<Records, AppError> {
    let facts: Vec<EmployeeFacts> = people.iter().map(|p| p.facts.clone()).collect();
    let mut records = records_with(module.calendar.as_ref(), tx, scope, &facts).await?;
    if scope.version().is_none() {
        let ids: Vec<Uuid> = facts.iter().map(|person| person.id).collect();
        records.switches = module
            .payroll_locks
            .sheet_switches(tx, scope.month, &ids)
            .await?;
    }
    Ok(records)
}

/// [`records_of`] for callers without a user (the monthly job).
async fn records_with(
    calendar: &dyn AbsenceCalendar,
    tx: &mut TenantTx,
    scope: &Scope,
    facts: &[EmployeeFacts],
) -> Result<Records, AppError> {
    if facts.is_empty() {
        return Ok(Records::default());
    }
    let ids: Vec<Uuid> = facts.iter().map(|p| p.id).collect();
    if let Some((stored, version)) = scope.stored.and_then(|s| Some((s, s.version?))) {
        return confirmed_records(tx, scope, &ids, &stored, &version).await;
    }
    let computed =
        crate::report::compute_days(calendar, tx, facts, (scope.from, scope.last), scope.now)
            .await?;
    let histories = entity_histories(tx, facts).await?;
    let here = |employee: &Uuid, date: NaiveDate| {
        histories
            .get(employee)
            .is_some_and(|history| scope.places.here(scope.key(), *employee, history, date))
    };
    let mut records = Records {
        days: computed
            .iter()
            .map(|(id, days)| {
                // The other days of a person who moved, and those of another pay group, stand on another sheet.
                let days = days.iter().filter(|day| here(id, day.date));
                (*id, days.map(SheetDay::from).collect())
            })
            .collect(),
        accepted_this_year: accepted_in_year(tx, &ids, scope).await?,
        corrections: pending_corrections(tx, &ids, scope).await?,
        short_absences: crate::short_absence::on_sheet(tx, &ids, scope.from, scope.last).await?,
        overtime_requests: crate::overtime_request::on_sheet(tx, &ids, scope.from, scope.last)
            .await?,
        ..Records::default()
    };
    let pending = calendar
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
    records.count_this_month(scope.month.year());
    Ok(records)
}

/// The confirmed days and the answers they were confirmed with.
async fn confirmed_records(
    tx: &mut TenantTx,
    scope: &Scope,
    ids: &[Uuid],
    stored: &Stored,
    version: &Version,
) -> Result<Records, AppError> {
    let mut records = Records {
        frozen: true,
        accepted_this_year: accepted_in_year(tx, ids, scope).await?,
        decisions: decisions_of(tx, stored.id, ids).await?,
        opinions: opinions_of(tx, stored.id, ids).await?,
        exclusions: exclusions_of(tx, stored.id, ids).await?,
        short_absences: crate::short_absence::on_sheet(tx, ids, scope.from, scope.last).await?,
        overtime_requests: crate::overtime_request::on_sheet(tx, ids, scope.from, scope.last)
            .await?,
        switches: switches::kept(tx, version.id).await?,
        ..Records::default()
    };
    let rows = sqlx::query(concat!(
        "SELECT employee_id, work_date, no_pattern, worked_minutes, ",
        reconcile::value_columns!(),
        " FROM time_sheet_days WHERE tenant_id = $1 AND version_id = $2 AND employee_id = ANY($3) \
         ORDER BY employee_id, work_date"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(version.id)
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read confirmed days"))?;
    let read = || query_failed("decode confirmed day");
    for row in &rows {
        let employee: Uuid = row.try_get("employee_id").map_err(read())?;
        let date: NaiveDate = row.try_get("work_date").map_err(read())?;
        let worked: i32 = row.try_get("worked_minutes").map_err(read())?;
        let value = reconcile::to_value(row)?;
        let overtime = value.overtime_accepted_minutes + value.overtime_refused_minutes;
        let decided = records
            .decisions
            .contains_key(&(employee, date, Decidable::Overtime));
        // Excused without an answer of HR: an approved short absence allowed the whole day (T-0237).
        let by_hr = records
            .decisions
            .get(&(employee, date, Decidable::Absence))
            .is_some_and(|d| d.code == SheetDecisionCode::Excused);
        records.days.entry(employee).or_default().push(SheetDay {
            date,
            status: value.status,
            shift_id: None,
            leave_type_code: value.leave_type_code,
            check_in: value.check_in.map(|at| at.as_datetime()),
            check_out: value.check_out.map(|at| at.as_datetime()),
            missing_punch: value.missing_punch,
            no_pattern: row.try_get("no_pattern").map_err(read())?,
            worked_minutes: i64::from(worked),
            planned_minutes: 0,
            late_minutes: value.late_minutes,
            exact_late_minutes: value.late_minutes,
            early_leave_minutes: value.early_leave_minutes,
            short_minutes: value.short_minutes,
            overtime_minutes: overtime,
            overtime_accepted_by_pattern: overtime > 0 && !decided,
            over_cap_minutes: 0,
            excused_minutes: value.excused_minutes,
            overtime_requested_minutes: value.overtime_requested_minutes,
            deduction_exempt: value.deduction_exempt,
            punch_exempt: false,
            absence_excused: value.absence_excused && !by_hr,
            excuse_taken_back: false,
        });
    }
    records.count_this_month(scope.month.year());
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

/// The overtime minutes accepted by decisions in force on days of the year of `scope`, without those
/// of this sheet itself ([`Records::count_this_month`] knows which of them still count). In a confirmed month a decision counts when the
/// confirmed day has the overtime; in an open one, when he is not exempt from punching on the day.
async fn accepted_in_year(
    tx: &mut TenantTx,
    employees: &[Uuid],
    scope: &Scope,
) -> Result<HashMap<Uuid, i64>, AppError> {
    let year = scope.month.year();
    let first = NaiveDate::from_ymd_opt(year, 1, 1).ok_or_else(AppError::internal)?;
    let last = NaiveDate::from_ymd_opt(year, 12, 31).ok_or_else(AppError::internal)?;
    let rows: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT employee_id, COALESCE(SUM(accepted_minutes), 0)::bigint FROM time_sheet_decisions d \
         WHERE tenant_id = $1 AND employee_id = ANY($2) AND work_date BETWEEN $3 AND $4 \
           AND sheet_id IS DISTINCT FROM $5 \
           AND item = 'OVERTIME' AND decision = 'ACCEPTED' AND ended_at IS NULL \
           AND CASE WHEN (SELECT s.current_version_id FROM time_sheets s \
                          WHERE s.tenant_id = d.tenant_id AND s.id = d.sheet_id) IS NOT NULL \
             THEN EXISTS (SELECT 1 FROM time_sheets s JOIN time_sheet_days y \
                          ON y.tenant_id = s.tenant_id AND y.version_id = s.current_version_id \
                          WHERE s.tenant_id = d.tenant_id AND s.id = d.sheet_id AND y.employee_id = d.employee_id \
                            AND y.work_date = d.work_date \
                            AND y.overtime_accepted_minutes + y.overtime_refused_minutes > 0) \
             ELSE NOT EXISTS (SELECT 1 FROM time_employee_rules r WHERE r.tenant_id = d.tenant_id \
                          AND r.employee_id = d.employee_id AND r.punch_exempt AND r.effective_from <= d.work_date \
                          AND (r.effective_to IS NULL OR r.effective_to >= d.work_date)) \
               AND NOT EXISTS (SELECT 1 FROM time_trip_days t WHERE t.tenant_id = d.tenant_id \
                          AND t.employee_id = d.employee_id AND d.work_date BETWEEN t.first_day AND t.last_day) END \
         GROUP BY employee_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(first)
    .bind(last)
    .bind(scope.stored.map(|stored| stored.id))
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
pub async fn is_owner(tx: &mut TenantTx, caller: &Caller<'_>) -> Result<bool, AppError> {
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

/// The permission of a write (held anywhere) or the named reviewer of this sheet, then the sheet: the order of every write here.
async fn open_for_write(
    module: &Attendance,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    permission: Permission,
    of: SheetOf,
    month: (NaiveDate, NaiveDate),
) -> Result<(Grants, Scope), AppError> {
    let grants = Reach::of(module, tx, caller, permission).await?.on(of);
    if grants.is_empty() {
        return Err(AccessDenied.into());
    }
    let scope = open_scope(module, tx, of, month).await?;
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
