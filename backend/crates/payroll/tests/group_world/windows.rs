//! What the tests of the cut-off day share (T-0288).
#![allow(dead_code)]

use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use kernel::{AppError, CivilDate};
use payroll::pay_group_settings::{PayGroupSettings, PayGroupSettingsInput, get, set};
use payroll::payslips::Payslip;
use payroll::windows::{self, AttendanceWindow, PayGroupWindowInput};
use tenancy::settings::SheetAttendanceSource;
use uuid::Uuid;

use super::{World, caller, meta};

pub fn day(m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2027, m, d).unwrap()
}

pub fn span(from: NaiveDate, to: NaiveDate) -> AttendanceWindow {
    AttendanceWindow {
        from: CivilDate::from_naive(from),
        to: CivilDate::from_naive(to),
    }
}

/// Punches of 08:00 to 17:00 for everybody from January to 10 April, without the days `absent` names.
pub async fn punches(w: &World, absent: &[(usize, NaiveDate)]) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    leave::ensure_setup(&mut tx).await.unwrap();
    for (who, employee) in w.people.iter().enumerate() {
        let days = day(1, 1).iter_days().take_while(|date| *date <= day(4, 10));
        let days: Vec<DateTime<Utc>> = days
            .filter(|date| !absent.contains(&(who, *date)))
            .map(|date| date.and_hms_opt(5, 0, 0).unwrap().and_utc())
            .collect();
        for (direction, hours) in [("IN", 0), ("OUT", 9)] {
            let at: Vec<DateTime<Utc>> =
                days.iter().map(|d| *d + TimeDelta::hours(hours)).collect();
            sqlx::query(
                "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source) \
                 SELECT $1, $2, at, $4, 'MANUAL' FROM unnest($3::timestamptz[]) AS at",
            )
            .bind(w.tenant.tenant_id.as_uuid())
            .bind(employee)
            .bind(&at)
            .bind(direction)
            .execute(&mut *tx)
            .await
            .unwrap();
        }
    }
    tx.commit().await.unwrap();
}

pub async fn unpaid_leave(w: &World, who: usize, from: NaiveDate, to: NaiveDate) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let stored = sqlx::query(
        "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
         days, pay_breakdown, status, decided_at) \
         SELECT $1, $2, id, code, $3, $4, $4 - $3 + 1, '[]', 'APPROVED', now() \
         FROM leave_types WHERE tenant_id = $1 AND code = 'unpaid' ORDER BY effective_from DESC LIMIT 1",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.people[who])
    .bind(from)
    .bind(to)
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(stored.rows_affected(), 1);
    tx.commit().await.unwrap();
}

/// From `date` on another contract pays him `basic` a month.
pub async fn paid_from(w: &World, who: usize, date: NaiveDate, basic: i64) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let (tenant, employee) = (*w.tenant.tenant_id.as_uuid(), w.people[who]);
    sqlx::query(
        "UPDATE contracts SET contract_type = 'FIXED', end_date = $3 WHERE tenant_id = $1 AND employee_id = $2",
    )
    .bind(tenant)
    .bind(employee)
    .bind(date.pred_opt())
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
         housing_allowance) VALUES ($1, $2, 'INDEFINITE', $3, 48, $4, 0)",
    )
    .bind(tenant)
    .bind(employee)
    .bind(date)
    .bind(basic)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

pub async fn sql(w: &World, query: &'static str, id: Uuid) -> Result<(), sqlx::Error> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(query)
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await.unwrap();
    Ok(())
}

pub async fn settings(w: &World, group: Uuid) -> PayGroupSettings {
    get(&w.module, &caller(&w.owner), group).await.unwrap()
}

/// The group's settings with this cut-off day and source, the rest as it is.
pub async fn choose(
    w: &World,
    group: Uuid,
    cutoff: Option<i32>,
    source: Option<SheetAttendanceSource>,
) -> Result<PayGroupSettings, AppError> {
    let now = settings(w, group).await;
    let input = PayGroupSettingsInput {
        pay_day: now.pay_day,
        cutoff_day: Some(cutoff),
        attendance_source: source,
        payslip_sharing: now.payslip_sharing,
        expected_version: now.version,
    };
    set(&w.module, &caller(&w.owner), &meta(), group, &input).await
}

pub async fn by_hand(
    w: &World,
    group: Uuid,
    month: &str,
    to: Option<NaiveDate>,
) -> Result<PayGroupSettings, AppError> {
    let input = PayGroupWindowInput {
        to: to.map(CivilDate::from_naive),
        expected_version: settings(w, group).await.version,
    };
    windows::set_window(&w.module, &caller(&w.owner), &meta(), group, month, &input).await
}

pub async fn slip(w: &World, run: Uuid, who: usize) -> Payslip {
    payroll::payslips::get(&w.module, &caller(&w.hr), run, w.people[who])
        .await
        .unwrap()
}

pub fn amount(slip: &Payslip, code: &str) -> i64 {
    let lines = slip.lines.iter().filter(|line| line.code == code);
    lines.map(|line| line.amount).sum()
}

/// (absent days, days of unpaid leave) of a payslip.
pub fn days(slip: &Payslip) -> (i64, i64) {
    (slip.facts.absent_days, slip.facts.unpaid_leave_days)
}

/// The days his payslip says it counted; None = its month.
pub fn counted(slip: &Payslip) -> Option<AttendanceWindow> {
    let window = slip.facts.attendance.as_ref()?.window.as_ref()?;
    Some(AttendanceWindow {
        from: window.from,
        to: window.to,
    })
}

pub fn not_counted(slip: &Payslip) -> Vec<AttendanceWindow> {
    let said = slip.warnings.iter().any(|w| w == windows::DAYS_NOT_COUNTED);
    let window = slip
        .facts
        .attendance
        .as_ref()
        .and_then(|a| a.window.as_ref());
    let days = window.map_or_else(Vec::new, |window| window.not_counted.clone());
    assert_eq!(said, !days.is_empty());
    days
}
