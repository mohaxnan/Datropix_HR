//! The days of one leaver that stand on no confirmed monthly sheet (T-0290 S-SHEET): what somebody reviews before his settlement.
//!
//! - Which sheet a day stands on is asked of [`super::places`], as everywhere. A day of a confirmed sheet is never here, also when that
//!   sheet left him out or has no effect: it was looked at. The days after the closing day of a confirmed sheet are here until they
//!   were judged. So are all days of a sheet that still waits for its approval, as pay reads it (q1113-1), and those of somebody whom
//!   the sheet did not know when it was confirmed: he was entered later (q1113-2).
//! - A day that stands on no sheet at all is here as well ([`super::places::on_no_sheet`]): nobody else looks at it.
//! - Nothing is stored by this module and no day is confirmed for pay: the last salary takes its days from the monthly sheet.
//! - `key` of a day is a digest of what was recorded (state, punches, minutes), without the answers given on the monthly sheet: an
//!   answer there takes back no review.
//!
//! [`unreviewed_days`] checks no permission; the caller does, with [`may_confirm_days_of`] and [`may_read_days_of`].

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use access::{Caller, Grants, Permission, Target};
use chrono::{DateTime, Datelike, Months, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, ErrorCode, Timestamp};
use people::directory::EmployeeFacts;
use people::entities::{EntityHistory, entity_histories};
use serde::Serialize;
use uuid::Uuid;

use super::days::SheetDay;
use super::places::{Places, judged_later, on_no_sheet, under_review};
use super::read::{pending_leave_on, rows_of_day};
use super::{
    Records, Scope, SheetItemState, SheetItemType, SheetOf, Stored, last_day, reconcile,
    records_with, scope_of,
};
use crate::compute::DayStatus;
use crate::overtime_request::OvertimeRequestStatus;
use crate::short_absence::ShortAbsenceStatus;
use crate::{
    ATTENDANCE_READ, AbsenceCalendar, PayrollLocks, SHEET_CONFIRM, employee_target, ensure_setup,
    query_failed,
};

/// What stands on one of his days, as on the monthly sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaverDayItem {
    #[serde(rename = "type")]
    pub item_type: SheetItemType,
    pub state: SheetItemState,
}

/// What kind of request waits. LEAVE says no type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LeaverRequestKind {
    Correction,
    ShortAbsence,
    Overtime,
    Leave,
}

/// A request of his that waits for a decision and touches the day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeaverRequest {
    pub kind: LeaverRequestKind,
    pub id: Uuid,
    pub approval_request_id: Option<Uuid>,
}

/// A day of a leaver that no confirmed monthly sheet has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaverDay {
    pub work_date: CivilDate,
    pub day_status: DayStatus,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub check_in: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub check_out: Option<Timestamp>,
    pub late_minutes: i64,
    pub early_leave_minutes: i64,
    pub short_minutes: i64,
    /// Covered by an approved short absence; not in the minutes above.
    pub excused_minutes: i64,
    pub overtime_minutes: i64,
    /// He is exempt from attendance deductions on this day.
    pub deduction_exempt: bool,
    /// The working time his schedule plans, without breaks; 0 on a day he need not work, on a day of leave or a holiday, and on a
    /// pattern of hours per week.
    pub planned_minutes: i64,
    pub worked_minutes: i64,
    /// Overtime that is accepted: on the monthly sheet, or by his work pattern.
    pub overtime_approved_minutes: i64,
    /// Overtime nobody answered yet. Confirming the sheet accepts it for the settlement.
    pub overtime_waiting_minutes: i64,
    /// What the monthly sheet asks about the day, and whether it is answered there. Empty on an ordinary day.
    pub items: Vec<LeaverDayItem>,
    /// A digest of what was recorded; changes with it.
    #[serde(skip)]
    pub key: String,
    /// An absence that costs nothing: it was excused.
    #[serde(skip)]
    pub absence_excused: bool,
    /// The requests that wait and touch it.
    #[serde(skip)]
    pub waiting: Vec<LeaverRequest>,
}

impl LeaverDay {
    /// He had to work and no punch of his is there.
    pub fn is_absent(&self) -> bool {
        self.day_status == DayStatus::Absent
    }
}

/// Those days, oldest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LeaverDays {
    pub days: Vec<LeaverDay>,
    /// The last day asked about is over, so none is missing.
    pub over: bool,
}

/// The days `from..=to` of `person` at `now` that no confirmed monthly sheet has, without those of `counted` (first and last days).
/// `hold` keeps them as they are until the transaction ends: every save of a punch, a correction, a leave or a schedule of his legal entities waits.
pub async fn unreviewed_days(
    (calendar, locks): (&dyn AbsenceCalendar, &dyn PayrollLocks),
    tx: &mut TenantTx,
    person: &EmployeeFacts,
    (mut from, to): (NaiveDate, NaiveDate),
    counted: &[(NaiveDate, NaiveDate)],
    now: DateTime<Utc>,
    hold: bool,
) -> Result<LeaverDays, AppError> {
    let today = approvals::saudi_date(now);
    let over = today > to;
    let is_counted = |day: NaiveDate| {
        counted
            .iter()
            .any(|(first, last)| (*first..=*last).contains(&day))
    };
    while from <= to && is_counted(from) {
        from = from.succ_opt().ok_or_else(AppError::internal)?;
    }
    if from > to {
        return Ok(LeaverDays { days: vec![], over });
    }
    ensure_setup(tx).await?;
    let history = entity_histories(tx, std::slice::from_ref(person))
        .await?
        .remove(&person.id)
        .unwrap_or_else(|| EntityHistory::new(person.legal_entity_id, Vec::new()));
    if hold {
        let entities: BTreeSet<Uuid> = history.between(from, to).into_iter().collect();
        for entity in entities {
            reconcile::lock_entity(tx, entity, true).await?;
        }
    }
    // All its days are judged, also those after the closing day of an open month. None when no day of his is left.
    let last = to.min(today.pred_opt().unwrap_or(today));
    let within = |mut scope: Scope| {
        scope.from = scope.from.max(from);
        scope.to = scope.to.min(to);
        scope.last = scope.to.min(last);
        if over {
            // As a confirmation: also the day that still runs in a zone west of Saudi Arabia.
            scope.now = None;
        }
        (scope.from <= scope.last).then_some(scope)
    };
    let mut found: BTreeMap<NaiveDate, LeaverDay> = BTreeMap::new();
    let mut done: BTreeSet<NaiveDate> = BTreeSet::new();
    let mut month = from.with_day(1).ok_or_else(AppError::internal)?;
    // The sheet of a pay group with other days than the month can have them in the month after.
    let after = to
        .checked_add_months(Months::new(1))
        .ok_or_else(AppError::internal)?;
    while month <= after {
        for of in sheets_of(locks, tx, person.id, &history, month, (from, to)).await? {
            let scope = open_part(locks, tx, (of, month), person.id, now).await?;
            if let Some(scope) = scope.and_then(within) {
                let days = days_of(calendar, tx, &scope, person).await?;
                found.extend(days.into_iter().map(|day| (day.work_date.as_naive(), day)));
            }
        }
        let judged = judged_later(tx, person.id, month).await?.into_iter();
        done.extend(
            judged
                .filter(|(entity, day)| history.on(*day) == *entity)
                .map(|(_, day)| day),
        );
        // What none of those sheets shows. By legal entity: he may have moved within the month.
        let mut left = on_no_sheet(locks, tx, person.id, month).await?;
        left.extend(under_review(tx, person.id, month).await?);
        left.retain(|day| !found.contains_key(day));
        let mut on_none: BTreeMap<Uuid, BTreeSet<NaiveDate>> = BTreeMap::new();
        for day in left {
            on_none.entry(history.on(day)).or_default().insert(day);
        }
        for (entity, his) in on_none {
            let (Some(first), Some(end)) = (his.first().copied(), his.last().copied()) else {
                continue;
            };
            let scope = Scope {
                entity,
                group: None,
                month,
                from: first,
                to: end,
                closes_on: end,
                last: end,
                now: Some(now),
                policy: tenancy::settings::sheet_policy(tx).await?,
                stored: None,
                places: Places::default(),
            };
            if let Some(scope) = within(scope) {
                let days = days_of(calendar, tx, &scope, person).await?;
                let days = days.into_iter().map(|day| (day.work_date.as_naive(), day));
                found.extend(days.filter(|(date, _)| his.contains(date)));
            }
        }
        month = month
            .checked_add_months(Months::new(1))
            .ok_or_else(AppError::internal)?;
    }
    found.retain(|day, _| !is_counted(*day) && !done.contains(day));
    let mut days: Vec<LeaverDay> = found.into_values().collect();
    digest(tx, &mut days).await?;
    Ok(LeaverDays { days, over })
}

/// His days on an open sheet, as it judges them.
async fn days_of(
    calendar: &dyn AbsenceCalendar,
    tx: &mut TenantTx,
    scope: &Scope,
    person: &EmployeeFacts,
) -> Result<Vec<LeaverDay>, AppError> {
    let records = records_with(calendar, tx, scope, std::slice::from_ref(person)).await?;
    let days = records.days.get(&person.id).into_iter().flatten();
    Ok(days
        .map(|day| {
            let items = rows_of_day(person.id, day, &records)
                .into_iter()
                .map(|(item_type, state, _)| LeaverDayItem { item_type, state })
                .collect();
            shown(person.id, day, items, &records)
        })
        .collect())
}

/// The requests of `employee` that wait and touch `date`.
fn waiting_on(records: &Records, employee: Uuid, date: NaiveDate) -> Vec<LeaverRequest> {
    let on = (employee, date);
    let corrections = records.corrections.get(&on).map(|one| LeaverRequest {
        kind: LeaverRequestKind::Correction,
        id: one.id,
        approval_request_id: one.approval_request_id,
    });
    let absences = records.short_absences.get(&on).into_iter().flatten();
    let absences = absences
        .filter(|one| one.status == ShortAbsenceStatus::Pending)
        .map(|one| LeaverRequest {
            kind: LeaverRequestKind::ShortAbsence,
            id: one.id,
            approval_request_id: one.approval_request_id,
        });
    let overtime = records.overtime_requests.get(&on).into_iter().flatten();
    let overtime = overtime
        .filter(|one| one.status == OvertimeRequestStatus::Pending)
        .map(|one| LeaverRequest {
            kind: LeaverRequestKind::Overtime,
            id: one.id,
            approval_request_id: one.approval_request_id,
        });
    let leave = pending_leave_on(records, employee, date).map(|one| LeaverRequest {
        kind: LeaverRequestKind::Leave,
        id: one.id,
        approval_request_id: one.approval_request_id,
    });
    corrections
        .into_iter()
        .chain(absences)
        .chain(overtime)
        .chain(leave)
        .collect()
}

fn shown(
    employee: Uuid,
    day: &SheetDay,
    items: Vec<LeaverDayItem>,
    records: &Records,
) -> LeaverDay {
    let value = records.value(employee, day);
    LeaverDay {
        work_date: CivilDate::from_naive(day.date),
        day_status: day.status,
        check_in: day.check_in.map(Timestamp::from_datetime),
        check_out: day.check_out.map(Timestamp::from_datetime),
        late_minutes: day.late_minutes,
        early_leave_minutes: day.early_leave_minutes,
        short_minutes: day.short_minutes,
        excused_minutes: day.excused_minutes,
        overtime_minutes: day.overtime_minutes,
        deduction_exempt: day.deduction_exempt,
        planned_minutes: day.planned_minutes,
        worked_minutes: day.worked_minutes,
        overtime_approved_minutes: value.overtime_accepted_minutes,
        overtime_waiting_minutes: value.overtime_waiting_minutes,
        items,
        key: format!("{employee}|{}|{}", day.date, day.value().key()),
        absence_excused: value.absence_excused,
        waiting: waiting_on(records, employee, day.date),
    }
}

/// Turns the texts of the days into digests: they name punches, and they are stored.
async fn digest(tx: &mut TenantTx, days: &mut [LeaverDay]) -> Result<(), AppError> {
    let texts: Vec<&str> = days.iter().map(|day| day.key.as_str()).collect();
    let keys: Vec<String> = sqlx::query_scalar(
        "SELECT encode(sha256(convert_to(one.text, 'UTF8')), 'hex') \
         FROM UNNEST($1::text[]) WITH ORDINALITY AS one (text, place) ORDER BY one.place",
    )
    .bind(texts)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("digest the days of a leaver"))?;
    for (day, key) in days.iter_mut().zip(keys) {
        day.key = key;
    }
    Ok(())
}

/// The sheets of `month` that can have a day `from..=to` of him: the one of the pay group that counts other days for him, and those of
/// the legal entities that employed him in it.
async fn sheets_of(
    locks: &dyn PayrollLocks,
    tx: &mut TenantTx,
    employee: Uuid,
    history: &EntityHistory,
    month: NaiveDate,
    (from, to): (NaiveDate, NaiveDate),
) -> Result<BTreeSet<SheetOf>, AppError> {
    let mut sheets = BTreeSet::new();
    let places = locks.sheet_places(tx, month).await?;
    for group in &places.groups {
        // Also when its confirmed sheet does not know him: then all his days of it are open.
        if group.people.contains_key(&employee) {
            sheets.insert(group.of());
        }
    }
    if let Some((entity, _)) = places.early.get(&employee) {
        sheets.insert((*entity).into());
    }
    let (first, last) = (from.max(month), to.min(last_day(month)));
    if first <= last {
        let entities = history.between(first, last);
        sheets.extend(entities.into_iter().map(SheetOf::from));
    }
    Ok(sheets)
}

/// The sheet as far as it is not confirmed for him: all of an open one, of one that waits for its approval and of one that does not know
/// him, and the days after the closing day of a confirmed one while nobody judged them. None when nothing is left of it, and for a pay group without a sheet of its own in that month.
async fn open_part(
    locks: &dyn PayrollLocks,
    tx: &mut TenantTx,
    (of, month): (SheetOf, NaiveDate),
    employee: Uuid,
    now: DateTime<Utc>,
) -> Result<Option<Scope>, AppError> {
    let Some(scope) = scope_of(locks, tx, of, month, now).await? else {
        return Ok(None);
    };
    let Some((stored, version)) = scope
        .stored
        .and_then(|stored| Some((stored, stored.version?)))
    else {
        return Ok(Some(scope));
    };
    let from = if stored.review.is_some() || !knows(tx, stored.id, version.id, employee).await? {
        scope.from
    } else {
        let judged = stored.judged_through(&version);
        if judged >= scope.to {
            return Ok(None);
        }
        judged.succ_opt().ok_or_else(AppError::internal)?
    };
    let (places, _) = Places::now(locks, tx, of, month).await?;
    Ok(Some(Scope {
        from,
        now: Some(now),
        places,
        stored: Some(Stored {
            version: None,
            ..stored
        }),
        ..scope
    }))
}

/// Did this version look at him: it stored a day of his, wrote him down with his days, or left him out. Written down without days he
/// stood on the sheet of a pay group: when he left that group before its sheet was confirmed, nobody looked at them (q1113-8). A sheet
/// without effect of before 0163 wrote nobody down, and it was about everybody.
async fn knows(
    tx: &mut TenantTx,
    sheet: Uuid,
    version: Uuid,
    employee: Uuid,
) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM time_sheet_days WHERE tenant_id = $1 AND version_id = $3 AND employee_id = $4) \
             OR EXISTS (SELECT 1 FROM time_sheet_people WHERE tenant_id = $1 AND version_id = $3 AND employee_id = $4 AND first_day IS NOT NULL) \
             OR EXISTS (SELECT 1 FROM time_sheet_exclusions \
                        WHERE tenant_id = $1 AND sheet_id = $2 AND employee_id = $4 AND ended_at IS NULL) \
             OR EXISTS (SELECT 1 FROM time_sheet_versions v WHERE v.tenant_id = $1 AND v.id = $3 AND v.without_effect \
                          AND NOT EXISTS (SELECT 1 FROM time_sheet_people p WHERE p.tenant_id = $1 AND p.version_id = $3))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(sheet)
    .bind(version)
    .bind(employee)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read whether a sheet knows a leaver"))
}

// --- who may ------------------------------------------------------------------------------------------

/// May `caller` confirm attendance (`time.sheet.confirm`) of this employee? Says nothing about his own record.
pub async fn may_confirm_days_of(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    employee: Uuid,
) -> Result<bool, AppError> {
    covers(tx, caller, SHEET_CONFIRM, employee).await
}

/// May `caller` read the attendance (`time.attendance.read`) of this employee?
pub async fn may_read_days_of(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    employee: Uuid,
) -> Result<bool, AppError> {
    covers(tx, caller, ATTENDANCE_READ, employee).await
}

async fn covers(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    permission: Permission,
    employee: Uuid,
) -> Result<bool, AppError> {
    let Some((_, target)) = employee_target(tx, employee).await? else {
        return Ok(false);
    };
    match caller.require_for(tx, permission, &target).await {
        Ok(_) => Ok(true),
        Err(error) if error.code == ErrorCode::Forbidden => Ok(false),
        Err(error) => Err(error),
    }
}

/// The active members who may confirm (`confirm`), or read, the attendance of this employee; himself too when his rights reach him.
pub async fn holders_over(
    tx: &mut TenantTx,
    employee: Uuid,
    confirm: bool,
) -> Result<HashSet<Uuid>, AppError> {
    let mut holders = holders_over_each(tx, &[employee], confirm).await?;
    Ok(holders.remove(&employee).unwrap_or_default())
}

/// [`holders_over`] for each of `employees`; an unknown one has none.
pub async fn holders_over_each(
    tx: &mut TenantTx,
    employees: &[Uuid],
    confirm: bool,
) -> Result<HashMap<Uuid, HashSet<Uuid>>, AppError> {
    if employees.is_empty() {
        return Ok(HashMap::new());
    }
    let permission = if confirm {
        SHEET_CONFIRM
    } else {
        ATTENDANCE_READ
    };
    let subjects = people::directory::subjects_of(tx, employees).await?;
    let holders = access::permission_holders(tx, permission).await?;
    Ok(subjects
        .into_iter()
        .map(|(employee, subject)| {
            let target = Target::Subject(subject);
            let reach = |(principal, grants): &(access::Principal, Grants)| {
                grants
                    .covers(principal, &target)
                    .then_some(principal.membership_id)
            };
            (employee, holders.iter().filter_map(reach).collect())
        })
        .collect())
}
