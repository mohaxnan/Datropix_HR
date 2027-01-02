//! What a pay group chooses for itself (T-0280 S1, migration 0128): its pay day, where its runs take attendance from, and
//! when and how its people get their payslips. The day rules of the calculation stay in [`crate::calculation_settings`].
//!
//! - Untouched, a group behaves as before: no pay day, the company's attendance source, payslips shown and told as soon as
//!   the run is locked, by e-mail as the company and each person chose.
//! - **Pay day.** A day of the run's own month, the last one in a shorter month. An open run shows the group's day of today; a
//!   locked one keeps the date it was locked with. It is shown and proposed, no amount follows it.
//! - **Attendance source.** A run keeps the choice its group had when the run was opened (trigger of 0128). A group that
//!   states nothing follows the company's setting, also for a run that is open, as before.
//! - **Sharing.** Off: the people of the group see none of its payslips themselves, old ones included, and are told nothing;
//!   HR still prints and sends them. `share_after_days` counts from the pay day, without one from the day of the lock, and
//!   never shows a payslip before the lock. The day is written on the run at the lock, so a later change of the setting
//!   hides nothing that was shown. The notice comes on that day ([`SHARE_JOB`]).
//! - **E-mail.** The notice "your payslip is ready" (no amount, a link: `alerts::email` E1). Off keeps it in the app. On sends
//!   it only when the company's own e-mail does (`email_ready`) and the person did not mute it.
//!
//! Rights: to read as the runs of the group; to change `payroll.component.manage`, the right of the calculation settings, or
//! the role PAYROLL_ADMIN in the group. Audited with the old and the new value.

use std::collections::HashSet;

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Datelike, Days, Months, NaiveDate, NaiveTime, Utc};
use db::TenantTx;
use jobs::{BoxFuture, JobContext, JobFailure, JobHandler, JobKind, NewJob, Retry};
use kernel::AppError;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use tenancy::settings::SheetAttendanceSource;
use uuid::Uuid;

use crate::group_rights::{GroupRight, may_on_group, on_group};
use crate::pay_group_people::STALE_VERSION;
use crate::receipts;
use crate::runs::{PayrollRun, RunStatus};
use crate::windows::{self, PayGroupWindow};
use crate::{Payroll, conflict, invalid, query_failed};

pub const SETTINGS_UPDATED: Action = Action::new("payroll.pay_group.update_settings");

/// Tells the employees of a locked run on the day their payslips are shared.
pub const SHARE_JOB: JobKind = JobKind::from_static("payroll.run.share_payslips");
/// The notice comes at 09:00 in Saudi Arabia, not at midnight when the payslip is shown.
const NOTICE_HOUR_UTC: u32 = 6;

const PAY_DAYS: std::ops::RangeInclusive<i32> = 1..=31;
const SHARE_AFTER: std::ops::RangeInclusive<i32> = 0..=31;

/// A value that may be null but not left out: a PUT replaces everything, so a forgotten field is refused, never cleared.
pub(crate) fn stated<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::deserialize(deserializer)
}

/// A field that may be left out (None: it stays) or null (`Some(None)`).
fn kept_or_stated<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::deserialize(deserializer).map(Some)
}

/// How the people of a group get their payslips.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayslipSharing {
    /// The employees see and download their payslips themselves.
    pub enabled: bool,
    /// 0-31 days after the pay day, or after the lock when the group has no pay day; null = as soon as the run is locked.
    /// Never before the lock.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    #[serde(deserialize_with = "stated")]
    pub share_after_days: Option<i32>,
    /// The notice that the payslip is ready also goes by e-mail, without any amount. Needs the company's e-mail: see
    /// `email_ready`.
    pub email: bool,
}

/// What a pay group chose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayGroupSettings {
    pub pay_group_id: Uuid,
    /// Sent back as `expected_version`.
    pub version: i32,
    /// 1-31, the last day in a shorter month; null = not stated.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub pay_day: Option<i32>,
    /// The cut-off day (T-0288): 1-31, the last day in a shorter month. A run counts absence, lateness, unpaid leave and reduced
    /// sick days up to this day of its month, and the next run from the day after; the salary stays that of the calendar month.
    /// Null = the calendar month. **Not for use yet; not complete:** a day of the month before is priced with the pay of this month,
    /// also when a raise came between; no run counts the attendance of a leaver from the day after the cut-off of
    /// his last month to his last day, and of somebody who moves into a group that pays from the confirmed sheet from the day
    /// after his last cut-off to the end of that month; his payslip has the warning ATTENDANCE_DAYS_NOT_COUNTED and names the days.
    /// Somebody who joins after the cut-off is paid in his own month. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub cutoff_day: Option<i32>,
    /// The days the open run counts, else those of the next month without a run (T-0288). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub next_window: PayGroupWindow,
    /// What the group chose for the runs opened from now on; null = it follows the company.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub attendance_source: Option<SheetAttendanceSource>,
    /// The company's setting `payroll.attendance_source`.
    pub company_attendance_source: SheetAttendanceSource,
    pub payslip_sharing: PayslipSharing,
    /// The company sends the notice "payslip ready" by e-mail today. False: `payslip_sharing.email` has no effect until the
    /// company turns that on in its e-mail settings.
    pub email_ready: bool,
    /// The caller may change them.
    pub may_change: bool,
}

/// All settings of the group from now on: it replaces what was stated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayGroupSettingsInput {
    /// 1-31, or null for no pay day.
    #[cfg_attr(
        feature = "openapi",
        schema(required = true, minimum = 1, maximum = 31)
    )]
    #[serde(deserialize_with = "stated")]
    pub pay_day: Option<i32>,
    /// 1-31, or null for the calendar month; left out = it stays (T-0288). See `cutoff_day` of the answer for the days that no run
    /// counts yet.
    #[cfg_attr(feature = "openapi", schema(required = false, value_type = Option<i32>, minimum = 1, maximum = 31))]
    #[serde(default, deserialize_with = "kept_or_stated")]
    pub cutoff_day: Option<Option<i32>>,
    /// Null = follow the company.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    #[serde(deserialize_with = "stated")]
    pub attendance_source: Option<SheetAttendanceSource>,
    pub payslip_sharing: PayslipSharing,
    /// The `version` the caller read.
    pub expected_version: i32,
}

/// What stands on the group's row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stored {
    pay_day: Option<i32>,
    cutoff_day: Option<i32>,
    attendance_source: Option<SheetAttendanceSource>,
    sharing: PayslipSharing,
}

impl Stored {
    fn as_json(self) -> serde_json::Value {
        json!({
            "pay_day": self.pay_day,
            "cutoff_day": self.cutoff_day,
            "attendance_source": self.attendance_source,
            "payslip_sharing": self.sharing,
        })
    }
}

pub(crate) const fn source_code(source: SheetAttendanceSource) -> &'static str {
    match source {
        SheetAttendanceSource::ConfirmedSheet => "CONFIRMED_SHEET",
        SheetAttendanceSource::Live => "LIVE",
        SheetAttendanceSource::None => "NONE",
    }
}

/// A stored attendance source; an unknown text is an error, never another source.
pub(crate) fn source_from(
    text: Option<&str>,
) -> Result<Option<SheetAttendanceSource>, sqlx::Error> {
    match text {
        None => Ok(None),
        Some("CONFIRMED_SHEET") => Ok(Some(SheetAttendanceSource::ConfirmedSheet)),
        Some("LIVE") => Ok(Some(SheetAttendanceSource::Live)),
        Some("NONE") => Ok(Some(SheetAttendanceSource::None)),
        Some(_) => Err(sqlx::Error::Decode("unknown attendance source".into())),
    }
}

/// 404 unknown group. `lock`: held until the transaction ends, so two people saving follow each other.
async fn stored(tx: &mut TenantTx, group: Uuid, lock: bool) -> Result<(Stored, i32), AppError> {
    const READ: &str = "SELECT pay_day, cutoff_day, attendance_source, payslip_sharing, payslip_share_after_days, payslip_email, \
         settings_version FROM payroll_pay_groups WHERE tenant_id = $1 AND id = $2";
    const HOLD: &str = "SELECT pay_day, cutoff_day, attendance_source, payslip_sharing, payslip_share_after_days, payslip_email, \
         settings_version FROM payroll_pay_groups WHERE tenant_id = $1 AND id = $2 FOR UPDATE";
    let query = if lock {
        sqlx::query(HOLD)
    } else {
        sqlx::query(READ)
    };
    let row = query
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(group)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("read the settings of a pay group"))?
        .ok_or_else(AppError::not_found)?;
    let read = || -> Result<(Stored, i32), sqlx::Error> {
        let source: Option<String> = row.try_get("attendance_source")?;
        let days: Option<i16> = row.try_get("payslip_share_after_days")?;
        let pay_day: Option<i16> = row.try_get("pay_day")?;
        let cutoff_day: Option<i16> = row.try_get("cutoff_day")?;
        let stored = Stored {
            pay_day: pay_day.map(i32::from),
            cutoff_day: cutoff_day.map(i32::from),
            attendance_source: source_from(source.as_deref())?,
            sharing: PayslipSharing {
                enabled: row.try_get("payslip_sharing")?,
                share_after_days: days.map(i32::from),
                email: row.try_get("payslip_email")?,
            },
        };
        Ok((stored, row.try_get("settings_version")?))
    };
    read().map_err(query_failed("decode the settings of a pay group"))
}

fn stale() -> AppError {
    conflict(
        "Somebody changed the settings of this pay group since you read them. Read them again.",
        "expected_version",
        STALE_VERSION,
    )
}

/// Holds the order of the months of the group's legal entity, as opening a run does, then the group, for another writer of its
/// settings. 404 unknown group; 409 `expected_version` STALE_VERSION. Its attendance source.
pub(crate) async fn held(
    tx: &mut TenantTx,
    group: Uuid,
    expected_version: i32,
) -> Result<Option<SheetAttendanceSource>, AppError> {
    let (stored, version) = stored_in_order(tx, group).await?;
    if version != expected_version {
        return Err(stale());
    }
    Ok(stored.attendance_source)
}

async fn stored_in_order(tx: &mut TenantTx, group: Uuid) -> Result<(Stored, i32), AppError> {
    let found = crate::pay_groups::find(tx, group)
        .await?
        .ok_or_else(AppError::not_found)?;
    crate::month_order::hold_month_order(tx, found.legal_entity_id).await?;
    stored(tx, group, true).await
}

pub(crate) async fn read(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    group: Uuid,
    today: NaiveDate,
) -> Result<PayGroupSettings, AppError> {
    let (stored, version) = stored(tx, group, false).await?;
    Ok(PayGroupSettings {
        pay_group_id: group,
        version,
        pay_day: stored.pay_day,
        cutoff_day: stored.cutoff_day,
        next_window: windows::ahead(tx, group, today).await?.next(),
        attendance_source: stored.attendance_source,
        company_attendance_source: crate::attendance_month::company_source(tx).await?,
        payslip_sharing: stored.sharing,
        email_ready: alerts::email::settings::sends(tx, alerts::NotificationKind::PayslipAvailable)
            .await?,
        may_change: may_on_group(tx, caller, GroupRight::ChangeSettings, group).await?,
    })
}

/// Needs `payroll.run.read`, or a role in the group. 404 unknown group.
pub async fn get(
    module: &Payroll,
    caller: &Caller<'_>,
    pay_group_id: Uuid,
) -> Result<PayGroupSettings, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_group(&mut tx, caller, GroupRight::View, pay_group_id).await?;
    let settings = read(&mut tx, caller, pay_group_id, module.today()).await?;
    tx.commit().await?;
    Ok(settings)
}

/// Needs `payroll.component.manage`, or the role PAYROLL_ADMIN in the group. 404 unknown group; 400 `pay_day`,
/// `cutoff_day`, `payslip_sharing.share_after_days` OUT_OF_RANGE; 409 `expected_version` STALE_VERSION, and for the cut-off day those of
/// [`windows::check_settings`]. Audited with the old and the new
/// values; the same again changes nothing.
pub async fn set(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    pay_group_id: Uuid,
    input: &PayGroupSettingsInput,
) -> Result<PayGroupSettings, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_group(&mut tx, caller, GroupRight::ChangeSettings, pay_group_id).await?;
    if input.pay_day.is_some_and(|day| !PAY_DAYS.contains(&day)) {
        return Err(invalid("pay_day", "OUT_OF_RANGE"));
    }
    let days = input.payslip_sharing.share_after_days;
    if days.is_some_and(|days| !SHARE_AFTER.contains(&days)) {
        return Err(invalid("payslip_sharing.share_after_days", "OUT_OF_RANGE"));
    }
    let (before, version) = stored_in_order(&mut tx, pay_group_id).await?;
    if version != input.expected_version {
        return Err(stale());
    }
    let after = Stored {
        pay_day: input.pay_day,
        cutoff_day: input.cutoff_day.unwrap_or(before.cutoff_day),
        attendance_source: input.attendance_source,
        sharing: input.payslip_sharing,
    };
    let ahead = windows::ahead(&mut tx, pay_group_id, module.today()).await?;
    windows::check_settings(&ahead, after.cutoff_day, after.attendance_source)?;
    if after != before {
        sqlx::query(
            "UPDATE payroll_pay_groups SET pay_day = $3, attendance_source = $4, payslip_sharing = $5, \
               payslip_share_after_days = $6, payslip_email = $7, cutoff_day = $8, settings_version = settings_version + 1 \
             WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(pay_group_id)
        .bind(after.pay_day)
        .bind(after.attendance_source.map(source_code))
        .bind(after.sharing.enabled)
        .bind(after.sharing.share_after_days)
        .bind(after.sharing.email)
        .bind(after.cutoff_day)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("save the settings of a pay group"))?;
        audit::record(
            &mut tx,
            &Actor::from_principal(&caller.principal),
            meta,
            AuditEvent {
                action: SETTINGS_UPDATED,
                entity_type: "payroll_pay_group",
                entity_id: Some(pay_group_id),
                before: Some(before.as_json()),
                after: Some(after.as_json()),
            },
        )
        .await?;
        if after.cutoff_day != before.cutoff_day {
            windows::store_trials(&mut tx, pay_group_id).await?;
        }
        if after.sharing.enabled && !before.sharing.enabled {
            // He was not asked about a salary paid while he could not open the payslip.
            let scope = receipts::PaidIn::Group(pay_group_id);
            receipts::ask_when_shown(&mut tx, scope, module.today()).await?;
        }
    }
    let settings = read(&mut tx, caller, pay_group_id, module.today()).await?;
    tx.commit().await?;
    Ok(settings)
}

/// The pay day in the month starting `month`: its last day when the month is shorter.
pub(crate) fn pay_date(month: NaiveDate, pay_day: i32) -> Option<NaiveDate> {
    let last = month.checked_add_months(Months::new(1))?.pred_opt()?;
    let day = u32::try_from(pay_day).ok()?.min(last.day());
    month.with_day(day)
}

/// The first day the payslips of a run locked on `today` are shown. Never before the lock.
fn shared_from(today: NaiveDate, pay_date: Option<NaiveDate>, after: Option<i32>) -> NaiveDate {
    after
        .and_then(|days| u64::try_from(days).ok())
        .and_then(|days| pay_date.unwrap_or(today).checked_add_days(Days::new(days)))
        .map_or(today, |day| day.max(today))
}

/// What the lock writes on the run.
#[derive(Debug, Clone, Copy)]
pub(crate) struct AtLock {
    pub pay_date: Option<NaiveDate>,
    /// None = shared from the lock on.
    pub shared_from: Option<NaiveDate>,
    sharing: PayslipSharing,
}

/// The group's settings for a run that is being locked today.
pub(crate) async fn at_lock(
    tx: &mut TenantTx,
    run: &PayrollRun,
    today: NaiveDate,
) -> Result<AtLock, AppError> {
    let (stored, _) = stored(tx, run.pay_group_id, false).await?;
    let pay_date = stored
        .pay_day
        .and_then(|day| pay_date(run.period_start.as_naive(), day));
    let day = shared_from(today, pay_date, stored.sharing.share_after_days);
    Ok(AtLock {
        pay_date,
        shared_from: (day > today).then_some(day),
        sharing: stored.sharing,
    })
}

#[derive(Debug, Serialize, Deserialize)]
struct SharePayload {
    run_id: Uuid,
    shared_from: NaiveDate,
}

/// Tells the employees of a run that was just locked: now, on the day it is shared, or not at all.
pub(crate) async fn tell_employees(
    tx: &mut TenantTx,
    run: &PayrollRun,
    at: &AtLock,
) -> Result<(), AppError> {
    if !at.sharing.enabled {
        return Ok(());
    }
    let Some(day) = at.shared_from else {
        return crate::runs::notify_payslips(tx, run, at.sharing.email).await;
    };
    let payload = json!(SharePayload {
        run_id: run.id,
        shared_from: day,
    });
    let job = NewJob::new(SHARE_JOB, payload)
        .run_at(notice_at(day))
        .retry(Retry::UpTo(5));
    jobs::enqueue(tx, job).await.map_err(|error| {
        tracing::error!(%error, "the notice of a payslip could not be planned");
        AppError::internal()
    })?;
    Ok(())
}

fn notice_at(day: NaiveDate) -> DateTime<Utc> {
    let hour = NaiveTime::from_hms_opt(NOTICE_HOUR_UTC, 0, 0).unwrap_or_default();
    day.and_time(hour).and_utc()
}

/// The [`SHARE_JOB`] handler (registered in `bins/worker`). Nothing is told when the run was reopened or locked again for
/// another day meanwhile, or when the group no longer shares its payslips. Idempotent: a notice is written once a payslip.
#[derive(Debug, Clone, Copy, Default)]
pub struct ShareHandler;

impl JobHandler for ShareHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(share(job))
    }
}

async fn share(job: &JobContext) -> Result<(), JobFailure> {
    let payload: SharePayload = job.payload_as()?;
    let retry = |_: AppError| JobFailure::retry("payslip notice failed");
    let mut tx = job.begin().await?;
    let Some(run) = crate::runs::load(&mut tx, payload.run_id)
        .await
        .map_err(retry)?
    else {
        return Ok(());
    };
    if run.status != RunStatus::Locked || run.payslips_shared_from != Some(payload.shared_from) {
        return Ok(());
    }
    let (stored, _) = stored(&mut tx, run.pay_group_id, false)
        .await
        .map_err(retry)?;
    if stored.sharing.enabled {
        crate::runs::notify_payslips(&mut tx, &run, stored.sharing.email)
            .await
            .map_err(retry)?;
        // The planned day is here, whatever the clock of this machine says about the time zone.
        receipts::ask_when_shown(&mut tx, receipts::PaidIn::Run(run.id), payload.shared_from)
            .await
            .map_err(retry)?;
    }
    tx.commit().await?;
    Ok(())
}

/// Those of `runs` whose payslips the employees see themselves on `today`: locked, never a trial run, their group shares
/// them and their day has come. The one rule beside the query of [`crate::payslips::list_own`].
pub(crate) async fn shown_runs(
    tx: &mut TenantTx,
    runs: &[Uuid],
    today: NaiveDate,
) -> Result<HashSet<Uuid>, AppError> {
    let shown: Vec<Uuid> = sqlx::query_scalar(
        "SELECT r.id FROM payroll_runs r \
         JOIN payroll_pay_groups g ON g.tenant_id = r.tenant_id AND g.id = r.pay_group_id AND g.payslip_sharing \
         WHERE r.tenant_id = $1 AND r.id = ANY($2) AND r.status = 'LOCKED' AND NOT r.is_trial \
           AND (r.payslips_shared_from IS NULL OR r.payslips_shared_from <= $3)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(runs)
    .bind(today)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read which payslips are shown"))?;
    Ok(shown.into_iter().collect())
}

/// [`shown_runs`] for one run.
pub(crate) async fn shown_to_employees(
    tx: &mut TenantTx,
    run: &PayrollRun,
    today: NaiveDate,
) -> Result<bool, AppError> {
    Ok(shown_runs(tx, &[run.id], today).await?.contains(&run.id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn the_pay_day_is_the_last_day_of_a_shorter_month() {
        let on = |m, pay_day| pay_date(day(2027, m, 1), pay_day);
        assert_eq!(on(1, 31), Some(day(2027, 1, 31)));
        assert_eq!(on(4, 31), Some(day(2027, 4, 30)));
        assert_eq!(on(2, 29), Some(day(2027, 2, 28)));
        assert_eq!(pay_date(day(2028, 2, 1), 31), Some(day(2028, 2, 29)));
        assert_eq!(on(12, 1), Some(day(2027, 12, 1)));
    }

    #[test]
    fn payslips_are_shared_from_the_pay_day_and_never_before_the_lock() {
        let locked = day(2027, 1, 28);
        let pay = Some(day(2027, 1, 31));
        // Nothing stated: from the lock on, also with a pay day.
        assert_eq!(shared_from(locked, pay, None), locked);
        assert_eq!(shared_from(locked, pay, Some(0)), day(2027, 1, 31));
        assert_eq!(shared_from(locked, pay, Some(7)), day(2027, 2, 7));
        // Without a pay day the days count from the lock; a late lock shares at once.
        assert_eq!(shared_from(locked, None, Some(7)), day(2027, 2, 4));
        assert_eq!(shared_from(day(2027, 3, 1), pay, Some(7)), day(2027, 3, 1));
    }

    #[test]
    fn a_field_that_is_left_out_is_refused_and_null_is_not() {
        let whole = json!({
            "pay_day": null,
            "attendance_source": null,
            "payslip_sharing": {"enabled": true, "share_after_days": null, "email": true},
            "expected_version": 1,
        });
        assert!(serde_json::from_value::<PayGroupSettingsInput>(whole.clone()).is_ok());
        for field in ["pay_day", "attendance_source"] {
            let mut left_out = whole.clone();
            left_out.as_object_mut().unwrap().remove(field);
            assert!(serde_json::from_value::<PayGroupSettingsInput>(left_out).is_err());
        }
        let mut left_out = whole;
        let sharing = left_out["payslip_sharing"].as_object_mut().unwrap();
        sharing.remove("share_after_days");
        assert!(serde_json::from_value::<PayGroupSettingsInput>(left_out).is_err());
    }

    #[test]
    fn the_sources_are_stored_as_they_are_sent() {
        for source in [
            SheetAttendanceSource::ConfirmedSheet,
            SheetAttendanceSource::Live,
            SheetAttendanceSource::None,
        ] {
            assert_eq!(json!(source), source_code(source));
            assert_eq!(
                source_from(Some(source_code(source))).unwrap(),
                Some(source)
            );
        }
        assert!(source_from(Some("PAPER")).is_err());
    }
}
