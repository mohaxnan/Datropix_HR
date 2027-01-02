//! T-0144 against a real PostgreSQL (TestDb). Synthetic data only.
//!
//! 1. `backfill_keeps_every_existing_result` — the database is migrated to 0032, filled with
//!    demo-like T-0120 data (default + unit + overnight + inactive shifts, assignments, a month of
//!    punches incl. late / early / absent / missing out / unlabelled devices / overnight, an approved
//!    correction, a holiday and leave), then migrated to the end; every employee-day computed by the
//!    T-0144 code equals the T-0120 algorithm (re-implemented below, unchanged).
//! 2. Draft → publish: a draft changes nothing (attendance, my schedule) until it is published;
//!    publish is audited (drafted by / published by) and notifies the employee (ids only).
//! 3. Past days: 403 PAST_DATE without `time.roster.change_past`, 409 PAYROLL_LOCKED in a locked
//!    month; a pattern edit never changes a past day.
//! 4. Reach: a TEAM manager sees only his team on the roster.
//! 5. Special cases: an exempt day is NOT_SCHEDULED + exempt, never late or absent.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use attendance::book::AssignmentKind;
use attendance::compute::{DayStatus, PatternKind, local_instant};
use attendance::patterns::{PatternPeriodInput, WorkPatternInput};
use attendance::roster::{RosterChangeInput, RosterFilter, RosterPublishInput, RosterScopeInput};
use attendance::rules::{EmployeeRuleDetails, EmployeeRuleInput, RuleReason};
use attendance::{
    AbsenceCalendar, Attendance, CalendarFuture, LeaveSpan, NoAbsences, PayrollLocks,
};
use audit::RequestMeta;
use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveTime, TimeZone, Utc};
use db::TenantTx;
use db::testing::TestDb;
use kernel::{CivilDate, ErrorCode, FakeClock, PageRequest, TenantContext, TenantId};
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    attendance::PERMISSIONS,
]);

fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

fn civil(y: i32, m: u32, d: u32) -> CivilDate {
    CivilDate::from_naive(ymd(y, m, d))
}

fn hm(h: u32, m: u32) -> NaiveTime {
    NaiveTime::from_hms_opt(h, m, 0).unwrap()
}

fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

/// A holiday on Tue 10 Nov 2026 and annual leave of `employee` on 17–18 Nov.
struct FixedCalendar {
    employee: Uuid,
}

impl AbsenceCalendar for FixedCalendar {
    fn holidays<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        from: NaiveDate,
        to: NaiveDate,
    ) -> CalendarFuture<'a, BTreeSet<NaiveDate>> {
        Box::pin(async move {
            let day = ymd(2026, 11, 10);
            Ok((from..=to)
                .contains(&day)
                .then_some(day)
                .into_iter()
                .collect())
        })
    }

    fn approved_leave<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        employees: &'a [Uuid],
        _from: NaiveDate,
        _to: NaiveDate,
    ) -> CalendarFuture<'a, Vec<LeaveSpan>> {
        Box::pin(async move {
            Ok(employees
                .contains(&self.employee)
                .then(|| LeaveSpan {
                    employee_id: self.employee,
                    start: ymd(2026, 11, 17),
                    end: ymd(2026, 11, 18),
                    leave_type_code: "annual".into(),
                    half: None,
                })
                .into_iter()
                .collect())
        })
    }
}

/// Every month is locked.
struct AllLocked;

impl PayrollLocks for AllLocked {
    fn locked<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _legal_entities: &'a [Uuid],
        _from: NaiveDate,
        _to: NaiveDate,
    ) -> CalendarFuture<'a, bool> {
        Box::pin(async { Ok(true) })
    }
}

/// This month of 2026 is locked: its first and its last day.
struct MonthLocked(NaiveDate, NaiveDate);

impl PayrollLocks for MonthLocked {
    fn locked<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _legal_entities: &'a [Uuid],
        from: NaiveDate,
        to: NaiveDate,
    ) -> CalendarFuture<'a, bool> {
        Box::pin(async move { Ok(from <= self.1 && to >= self.0) })
    }
}

// --- 1. backfill --------------------------------------------------------------------------------

/// The T-0120 algorithm, unchanged (card T-0120 D2–D5), as the reference for the backfill test.
mod t0120 {
    use super::*;

    #[derive(Clone)]
    pub struct Shift {
        pub start: NaiveTime,
        pub end: NaiveTime,
        pub grace: i64,
        pub days: Vec<u8>,
    }

    pub struct Day {
        pub status: DayStatus,
        pub check_in: Option<DateTime<Utc>>,
        pub check_out: Option<DateTime<Utc>>,
        pub late: i64,
        pub early: i64,
        pub worked: i64,
        pub missing: bool,
    }

    fn weekday(date: NaiveDate) -> u8 {
        u8::try_from(date.weekday().number_from_monday()).unwrap()
    }

    pub fn bounds(s: &Shift, date: NaiveDate) -> (DateTime<Utc>, DateTime<Utc>) {
        let end_date = if s.end <= s.start {
            date.succ_opt().unwrap()
        } else {
            date
        };
        (local_instant(date, s.start), local_instant(end_date, s.end))
    }

    pub fn window(s: Option<&Shift>, date: NaiveDate) -> (DateTime<Utc>, DateTime<Utc>) {
        match s {
            Some(s) => {
                let (start, end) = bounds(s, date);
                let to = (end + Duration::hours(8)).min(start + Duration::hours(20));
                (start - Duration::hours(4), to)
            }
            None => {
                let start = local_instant(date, NaiveTime::MIN);
                (start, start + Duration::days(1))
            }
        }
    }

    /// (at, is_in), oldest first.
    pub fn pick(p: &[(DateTime<Utc>, bool)]) -> (Option<DateTime<Utc>>, Option<DateTime<Utc>>) {
        let several = p.len() >= 2;
        let check_in = p
            .iter()
            .find(|x| x.1)
            .map(|x| x.0)
            .or_else(|| several.then(|| p.first().map(|x| x.0)).flatten());
        let after = |at: DateTime<Utc>| check_in.is_none_or(|s| at > s);
        let check_out = p
            .iter()
            .rev()
            .find(|x| !x.1 && after(x.0))
            .map(|x| x.0)
            .or_else(|| {
                p.last()
                    .filter(|x| several && check_in.is_some_and(|s| x.0 > s))
                    .map(|x| x.0)
            });
        (check_in, check_out)
    }

    /// The corrected check-in / check-out of an approved correction.
    pub type Corrected = (Option<DateTime<Utc>>, Option<DateTime<Utc>>);

    #[allow(clippy::too_many_arguments)]
    pub fn day(
        date: NaiveDate,
        employed: bool,
        holiday: bool,
        leave: bool,
        shift: Option<&Shift>,
        punches: &[(DateTime<Utc>, bool)],
        correction: Option<Corrected>,
    ) -> Day {
        let (mut ci, mut co) = pick(punches);
        if let Some((a, b)) = correction {
            ci = a.or(ci);
            co = b.or(co);
            if let (Some(s), Some(e)) = (ci, co)
                && e <= s
            {
                co = None;
            }
        }
        let worked = match (ci, co) {
            (Some(s), Some(e)) => (e - s).num_minutes().max(0),
            _ => 0,
        };
        let mut d = Day {
            status: DayStatus::Present,
            check_in: ci,
            check_out: co,
            late: 0,
            early: 0,
            worked,
            missing: false,
        };
        if !employed {
            d.status = DayStatus::NotEmployed;
            d.check_in = None;
            d.check_out = None;
            d.worked = 0;
            return d;
        }
        d.status = if holiday {
            DayStatus::Holiday
        } else if leave {
            DayStatus::OnLeave
        } else if let Some(s) = shift {
            if !s.days.contains(&weekday(date)) {
                DayStatus::Weekend
            } else if ci.is_none() && co.is_none() {
                DayStatus::Absent
            } else {
                let (start, end) = bounds(s, date);
                if let Some(at) = ci {
                    let late = (at - start).num_minutes();
                    if late > s.grace {
                        d.late = late;
                    }
                }
                if let Some(at) = co {
                    let early = (end - at).num_minutes();
                    if early > s.grace {
                        d.early = early;
                    }
                }
                d.missing = ci.is_none() || co.is_none();
                DayStatus::Present
            }
        } else {
            DayStatus::NotScheduled
        };
        d
    }
}

/// A transaction of the owner (migrator) with the tenant set (RLS is FORCEd).
async fn owner_tx(pool: &sqlx::PgPool, tenant: Uuid) -> sqlx::Transaction<'static, sqlx::Postgres> {
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx
}

#[tokio::test]
async fn backfill_keeps_every_existing_result() {
    let db = TestDb::create_empty().await;
    let migrator = db.migrator();
    // Everything before T-0144's 0033.
    db::migrations::MIGRATOR.run_to(32, migrator).await.unwrap();
    let t = Uuid::now_v7();
    sqlx::query("INSERT INTO tenants (id, name_ar, name_en) VALUES ($1, 'شركة', 'Synthetic Co')")
        .bind(t)
        .execute(migrator)
        .await
        .unwrap();
    let mut tx = owner_tx(migrator, t).await;
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'E') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let unit: Uuid = sqlx::query_scalar(
        "INSERT INTO org_units (tenant_id, name_ar, name_en) VALUES ($1, 'مستودع', 'Warehouse') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    // Employees: office (default), warehouse (unit), guard (overnight from the 10th), parked (an
    // inactive shift → falls back to the default), joiner (hired on the 12th), leaver (left the 20th).
    let mut employees = Vec::new();
    for (code, unit_of, hire, end) in [
        ("OFFICE", None, ymd(2020, 1, 1), None),
        ("WARE", Some(unit), ymd(2020, 1, 1), None),
        ("GUARD", None, ymd(2020, 1, 1), None),
        ("PARK", None, ymd(2020, 1, 1), None),
        ("JOIN", None, ymd(2026, 11, 12), None),
        ("LEAVE", None, ymd(2020, 1, 1), Some(ymd(2026, 11, 20))),
    ] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, end_date, legal_entity_id, org_unit_id, status) VALUES \
             ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', $3, $4, $5, $6, \
              CASE WHEN $4::date IS NULL THEN 'ACTIVE' ELSE 'INACTIVE' END) RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(hire)
        .bind(end)
        .bind(entity)
        .bind(unit_of)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        employees.push(id);
    }
    let mut shift_ids = Vec::new();
    for (code, start, end, grace, days, default, active) in [
        (
            "DEFAULT",
            hm(8, 0),
            hm(17, 0),
            15,
            vec![7i16, 1, 2, 3, 4],
            true,
            true,
        ),
        (
            "EARLY",
            hm(7, 0),
            hm(16, 0),
            10,
            vec![7, 1, 2, 3, 4, 6],
            false,
            true,
        ),
        (
            "NIGHT",
            hm(22, 0),
            hm(6, 0),
            5,
            vec![1, 2, 3, 4, 5, 6, 7],
            false,
            true,
        ),
        ("PARKED", hm(10, 0), hm(19, 0), 0, vec![1], false, false),
    ] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO time_shifts (tenant_id, code, name_ar, name_en, start_time, end_time, grace_minutes, \
             work_days, is_default, active) VALUES ($1, $2, 'وردية', $2, $3, $4, $5, $6, $7, $8) RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(start)
        .bind(end)
        .bind(grace)
        .bind(days)
        .bind(default)
        .bind(active)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        shift_ids.push(id);
    }
    let (default, early, night, parked) = (shift_ids[0], shift_ids[1], shift_ids[2], shift_ids[3]);
    for (shift, employee, unit_of, from) in [
        (early, None, Some(unit), ymd(2026, 1, 1)),
        (night, Some(employees[2]), None, ymd(2026, 11, 10)),
        (parked, Some(employees[3]), None, ymd(2026, 1, 1)),
    ] {
        sqlx::query(
            "INSERT INTO time_shift_assignments (tenant_id, shift_id, employee_id, org_unit_id, effective_from) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(t)
        .bind(shift)
        .bind(employee)
        .bind(unit_of)
        .bind(from)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    // A month of punches: deterministic minutes around each employee's usual times.
    let mut punches: Vec<(Uuid, DateTime<Utc>, bool)> = Vec::new();
    for (index, employee) in employees.iter().enumerate() {
        for day in 1..=30u32 {
            let date = ymd(2026, 11, day);
            let roll = (day * 7 + u32::try_from(index).unwrap() * 13) % 23;
            let (start, end) = if index == 2 && day >= 10 {
                (hm(22, 0), hm(6, 0))
            } else if index == 1 {
                (hm(7, 0), hm(16, 0))
            } else {
                (hm(8, 0), hm(17, 0))
            };
            if roll == 3 {
                continue; // absent
            }
            let arrive = local_instant(date, start) + Duration::minutes(i64::from(roll) * 2 - 10);
            let next = if end <= start {
                date.succ_opt().unwrap()
            } else {
                date
            };
            let leave = local_instant(next, end) + Duration::minutes(i64::from(roll % 7) * 9 - 30);
            match roll {
                5 => punches.push((*employee, arrive, true)), // missing check-out
                7 => {
                    // A device that labels everything IN.
                    punches.push((*employee, arrive, true));
                    punches.push((*employee, arrive + Duration::hours(4), true));
                    punches.push((*employee, leave, true));
                }
                11 => {
                    punches.push((*employee, arrive, false));
                    punches.push((*employee, leave, false));
                }
                _ => {
                    punches.push((*employee, arrive, true));
                    punches.push((*employee, leave, false));
                }
            }
        }
    }
    for (employee, at, is_in) in &punches {
        insert_punch(migrator, t, *employee, *at, *is_in).await;
    }
    let correction_day = ymd(2026, 11, 5);
    let corrected_in = local_instant(correction_day, hm(8, 0));
    let corrected_out = local_instant(correction_day, hm(17, 0));
    {
        let mut tx = migrator.begin().await.unwrap();
        sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
            .bind(t.to_string())
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO time_corrections (tenant_id, employee_id, work_date, check_in_at, check_out_at, reason, \
             status, decided_at) VALUES ($1, $2, $3, $4, $5, 'Synthetic', 'APPROVED', now())",
        )
        .bind(t)
        .bind(employees[0])
        .bind(correction_day)
        .bind(corrected_in)
        .bind(corrected_out)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    // Upgrade.
    db::migrations::MIGRATOR.run(migrator).await.unwrap();

    // The backfill reached the existing rows (FORCE RLS was lifted for the migration only) …
    let mut tx = owner_tx(migrator, t).await;
    let (assignments, published, same_instant): (i64, i64, i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE status = 'PUBLISHED' AND kind = 'STANDING'), \
         count(*) FILTER (WHERE published_at = created_at) FROM time_shift_assignments WHERE tenant_id = $1",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(assignments, 3);
    assert_eq!(published, 3, "existing assignments stay published");
    assert_eq!(same_instant, 3, "published_at = created_at");
    let (graces, periods): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM time_shifts WHERE tenant_id = $1 \
                 AND late_grace_minutes = grace_minutes AND early_leave_grace_minutes = grace_minutes \
                 AND check_in_opens_before = 240 AND check_in_closes_after IS NULL AND check_out_closes_after = 480), \
                (SELECT count(*) FROM time_shift_periods WHERE tenant_id = $1)",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(graces, 4, "every shift keeps the T-0120 rule");
    assert_eq!(
        periods,
        5 + 6 + 7 + 1,
        "one period per work day of each shift"
    );
    tx.commit().await.unwrap();
    // … and FORCE row level security is on again.
    let forced: Vec<(String, bool, bool)> = sqlx::query_as(
        "SELECT relname::text, relrowsecurity, relforcerowsecurity FROM pg_class \
         WHERE relname IN ('time_shifts', 'time_shift_assignments', 'time_shift_periods', 'time_employee_rules') \
           AND relnamespace = 'public'::regnamespace ORDER BY relname",
    )
    .fetch_all(migrator)
    .await
    .unwrap();
    assert_eq!(forced.len(), 4);
    for (table, enabled, force) in forced {
        assert!(enabled && force, "{table}: RLS must stay ENABLE + FORCE");
    }

    let tenant = TenantContext {
        tenant_id: TenantId::from_uuid(t),
    };
    let module = Attendance::new(
        db.app_user().clone(),
        Arc::new(FakeClock::new(
            Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
        )),
        Arc::new(FixedCalendar {
            employee: employees[0],
        }),
    );
    let (from, to) = (ymd(2026, 11, 1), ymd(2026, 11, 30));
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let facts = people::directory::employees_employed_between(&mut tx, from, to)
        .await
        .unwrap();
    let computed = attendance::report::compute(&module, &mut tx, &facts, from, to)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // The reference: T-0120 on the same rows.
    let shifts: HashMap<Uuid, t0120::Shift> = [
        (
            default,
            t0120::Shift {
                start: hm(8, 0),
                end: hm(17, 0),
                grace: 15,
                days: vec![7, 1, 2, 3, 4],
            },
        ),
        (
            early,
            t0120::Shift {
                start: hm(7, 0),
                end: hm(16, 0),
                grace: 10,
                days: vec![7, 1, 2, 3, 4, 6],
            },
        ),
        (
            night,
            t0120::Shift {
                start: hm(22, 0),
                end: hm(6, 0),
                grace: 5,
                days: vec![1, 2, 3, 4, 5, 6, 7],
            },
        ),
    ]
    .into_iter()
    .collect();
    let shift_of = |index: usize, date: NaiveDate| -> Uuid {
        match index {
            1 => early,
            2 if date >= ymd(2026, 11, 10) => night,
            _ => default, // PARK's shift is inactive: the default
        }
    };
    let mut compared = 0;
    for fact in &facts {
        let index = employees.iter().position(|e| *e == fact.id).unwrap();
        let mut own: Vec<(DateTime<Utc>, bool)> = punches
            .iter()
            .filter(|(e, _, _)| *e == fact.id)
            .map(|(_, at, is_in)| (*at, *is_in))
            .collect();
        own.sort();
        own.dedup();
        for day in &computed[&fact.id] {
            let date = day.date;
            let shift_id = shift_of(index, date);
            let shift = &shifts[&shift_id];
            let (w0, w1) = t0120::window(Some(shift), date);
            let inside: Vec<_> = own
                .iter()
                .filter(|p| p.0 >= w0 && p.0 < w1)
                .copied()
                .collect();
            let employed = fact.hire_date <= date && fact.end_date.is_none_or(|end| date <= end);
            let correction = (index == 0 && date == correction_day)
                .then_some((Some(corrected_in), Some(corrected_out)));
            let leave = index == 0 && (ymd(2026, 11, 17)..=ymd(2026, 11, 18)).contains(&date);
            let expected = t0120::day(
                date,
                employed,
                date == ymd(2026, 11, 10),
                leave,
                Some(shift),
                &inside,
                correction,
            );
            let got = &day.result;
            let at = format!("employee {index} on {date}");
            assert_eq!(got.status, expected.status, "{at}: status");
            assert_eq!(got.check_in, expected.check_in, "{at}: check-in");
            assert_eq!(got.check_out, expected.check_out, "{at}: check-out");
            assert_eq!(got.late_minutes, expected.late, "{at}: late");
            assert_eq!(got.early_leave_minutes, expected.early, "{at}: early");
            assert_eq!(got.worked_minutes, expected.worked, "{at}: worked");
            assert_eq!(got.missing_punch, expected.missing, "{at}: missing punch");
            if employed {
                assert_eq!(day.shift_id, Some(shift_id), "{at}: shift");
            }
            compared += 1;
        }
    }
    assert!(
        compared >= 150,
        "the whole month of every employee was compared ({compared})"
    );
    db.drop_database().await;
}

/// One punch, as the owner with the tenant set.
async fn insert_punch(
    pool: &sqlx::PgPool,
    tenant: Uuid,
    employee: Uuid,
    at: DateTime<Utc>,
    is_in: bool,
) {
    {
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
            .bind(tenant.to_string())
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source) \
             VALUES ($1, $2, $3, $4, 'IMPORT') ON CONFLICT DO NOTHING",
        )
        .bind(tenant)
        .bind(employee)
        .bind(at)
        .bind(if is_in { "IN" } else { "OUT" })
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
}

// --- 2–5. roster ------------------------------------------------------------------------------

struct World {
    db: TestDb,
    module: Attendance,
    owner: Principal,
    officer: Principal,
    manager: Principal,
    staff: Principal,
    staff_employee: Uuid,
    other_employee: Uuid,
    tenant: TenantContext,
}

/// Today is Fri 11 Dec 2026 (Riyadh).
async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let officer =
        member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrOfficer).await;
    let manager = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("manager", DataScope::Team)],
    )
    .await;
    let staff = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("employee", DataScope::OwnSelf)],
    )
    .await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let t = *tenant.tenant_id.as_uuid();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let employee = |code: &'static str| {
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $3) \
             RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(entity)
    };
    let manager_employee = employee("MGR").fetch_one(&mut *tx).await.unwrap();
    let staff_employee = employee("STAFF").fetch_one(&mut *tx).await.unwrap();
    let other_employee = employee("OTHER").fetch_one(&mut *tx).await.unwrap();
    for (id, membership) in [
        (manager_employee, manager.membership_id),
        (staff_employee, staff.membership_id),
    ] {
        people::directory::seed_user_link(&mut tx, id, membership)
            .await
            .unwrap();
    }
    sqlx::query("UPDATE employees SET manager_id = $2 WHERE tenant_id = $1 AND id = $3")
        .bind(t)
        .bind(manager_employee)
        .bind(staff_employee)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    let module = Attendance::new(db.app_user().clone(), clock, Arc::new(NoAbsences));
    World {
        db,
        module,
        owner,
        officer,
        manager,
        staff,
        staff_employee,
        other_employee,
        tenant,
    }
}

fn pattern(name: &str, start: &str, end: &str) -> WorkPatternInput {
    WorkPatternInput {
        name_ar: "نمط".into(),
        name_en: name.into(),
        kind: PatternKind::Fixed,
        color: None,
        note: None,
        work_days: None,
        periods: Some(
            [7, 1, 2, 3, 4]
                .iter()
                .map(|d| PatternPeriodInput {
                    weekday: *d,
                    start_time: start.into(),
                    end_time: end.into(),
                    unpaid_break_minutes: None,
                })
                .collect(),
        ),
        ramadan_periods: None,
        late_grace_minutes: Some(15),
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
    }
}

fn change(
    employee: Uuid,
    shift: Uuid,
    from: CivilDate,
    to: Option<CivilDate>,
) -> RosterChangeInput {
    RosterChangeInput {
        employee_ids: Some(vec![employee]),
        org_unit_id: None,
        kind: if to.is_some() {
            AssignmentKind::Temporary
        } else {
            AssignmentKind::Standing
        },
        shift_id: Some(shift),
        custom_periods: None,
        rest_day: None,
        from,
        to,
        weekdays: None,
        note: None,
        replace_overlaps: None,
        change_reason: None,
        work_location_id: None,
    }
}

async fn punch(w: &World, employee: Uuid, at: DateTime<Utc>, is_in: bool) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source) VALUES ($1, $2, $3, $4, 'MANUAL')",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(at)
    .bind(if is_in { "IN" } else { "OUT" })
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn day_of(w: &World, employee: Uuid, date: CivilDate) -> attendance::report::AttendanceDay {
    attendance::report::employee_days(&w.module, &caller(&w.owner), employee, date, date)
        .await
        .unwrap()
        .days
        .remove(0)
}

#[tokio::test]
async fn a_draft_changes_nothing_until_published_and_publish_is_audited() {
    let w = world().await;
    let meta = RequestMeta::default();
    let late = attendance::patterns::create(
        &w.module,
        &caller(&w.owner),
        &meta,
        &pattern("Late", "10:00", "19:00"),
    )
    .await
    .unwrap();
    // Yesterday (Thu 10 Dec): the staff came at 08:05 and left at 17:00 (default 08:00–17:00).
    let yesterday = civil(2026, 12, 10);
    punch(
        &w,
        w.staff_employee,
        local_instant(ymd(2026, 12, 10), hm(8, 5)),
        true,
    )
    .await;
    punch(
        &w,
        w.staff_employee,
        local_instant(ymd(2026, 12, 10), hm(17, 0)),
        false,
    )
    .await;
    let before = day_of(&w, w.staff_employee, yesterday).await;
    assert_eq!(before.status, DayStatus::Present);
    assert_eq!(before.late_minutes, 0);

    // A past draft needs a reason, then is a draft only.
    let mut past = change(w.staff_employee, late.id, yesterday, Some(yesterday));
    let refused = attendance::roster::create_changes(&w.module, &caller(&w.owner), &meta, &past)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::ValidationFailed);
    past.change_reason = Some("Synthetic reason".into());
    let draft = attendance::roster::create_changes(&w.module, &caller(&w.owner), &meta, &past)
        .await
        .unwrap();
    assert_eq!(
        draft.items[0].status,
        attendance::book::AssignmentStatus::Draft
    );
    let unchanged = day_of(&w, w.staff_employee, yesterday).await;
    assert_eq!(
        unchanged.late_minutes, before.late_minutes,
        "a draft never counts"
    );
    assert_eq!(unchanged.shift_id, before.shift_id);
    // A future draft is not in "my schedule" either.
    let next_week = civil(2026, 12, 14);
    attendance::roster::create_changes(
        &w.module,
        &caller(&w.owner),
        &meta,
        &change(w.staff_employee, late.id, next_week, Some(next_week)),
    )
    .await
    .unwrap();
    let mine = attendance::roster::my_schedule(&w.module, &caller(&w.staff), next_week, next_week)
        .await
        .unwrap();
    assert_ne!(mine.days[0].shift_id, Some(late.id));
    assert!(mine.days[0].draft.is_none());
    // The roster shows the drafts to an assigner.
    let roster = attendance::roster::get(
        &w.module,
        &caller(&w.owner),
        yesterday,
        next_week,
        &RosterFilter::default(),
        true,
        &PageRequest::new(None, None).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(roster.draft_changes, 2);
    let staff_row = roster
        .items
        .iter()
        .find(|r| r.employee_id == w.staff_employee)
        .unwrap();
    assert!(staff_row.days[0].draft.is_some());

    // Publish: effective, audited, notified.
    let published = attendance::roster::publish(
        &w.module,
        &caller(&w.owner),
        &meta,
        &RosterPublishInput {
            from: yesterday,
            to: next_week,
            legal_entity_id: None,
            org_unit_id: None,
            shift_id: None,
            employee_ids: None,
            work_location_id: None,
            unassigned: None,
            notify: None,
            accept_legal_conflicts: None,
            legal_exception_reason: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(published.published, 2);
    assert_eq!(published.notified, 1, "the linked employee, once per batch");
    let after = day_of(&w, w.staff_employee, yesterday).await;
    assert_eq!(after.shift_id, Some(late.id));
    let mine = attendance::roster::my_schedule(&w.module, &caller(&w.staff), next_week, next_week)
        .await
        .unwrap();
    assert_eq!(mine.days[0].shift_id, Some(late.id));
    assert!(mine.days[0].temporary);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let (actor, after_json): (Option<Uuid>, serde_json::Value) = sqlx::query_as(
        "SELECT actor_membership_id, after_data FROM audit_events WHERE tenant_id = $1 AND action = 'time.roster.publish'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(actor, Some(w.owner.membership_id));
    assert_eq!(after_json["published"], 2);
    assert_eq!(
        after_json["drafted_by"][0],
        w.owner.membership_id.to_string()
    );
    let kinds: Vec<String> = sqlx::query_scalar(
        "SELECT kind FROM notifications WHERE tenant_id = $1 AND recipient_membership_id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.staff.membership_id)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(kinds, vec!["SCHEDULE_PUBLISHED".to_owned()]);
    tx.commit().await.unwrap();
    w.db.drop_database().await;
}

#[tokio::test]
async fn past_days_need_the_permission_and_never_a_locked_month() {
    let w = world().await;
    let meta = RequestMeta::default();
    let late = attendance::patterns::create(
        &w.module,
        &caller(&w.owner),
        &meta,
        &pattern("Late", "10:00", "19:00"),
    )
    .await
    .unwrap();
    let mut past = change(
        w.staff_employee,
        late.id,
        civil(2026, 12, 1),
        Some(civil(2026, 12, 2)),
    );
    past.change_reason = Some("Synthetic reason".into());
    // hr_officer has no time.roster.change_past.
    let refused = attendance::roster::create_changes(&w.module, &caller(&w.officer), &meta, &past)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    assert_eq!(refused.details[0].code, "PAST_DATE");
    let locked = w.module.clone().with_payroll_locks(Arc::new(AllLocked));
    let refused = attendance::roster::create_changes(&locked, &caller(&w.owner), &meta, &past)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Conflict);
    assert_eq!(refused.details[0].code, "PAYROLL_LOCKED");
    // A future change is fine for the officer.
    attendance::roster::create_changes(
        &w.module,
        &caller(&w.officer),
        &meta,
        &change(
            w.staff_employee,
            late.id,
            civil(2026, 12, 20),
            Some(civil(2026, 12, 21)),
        ),
    )
    .await
    .unwrap();
    // Overlap without replace → 409 with the range.
    let overlap = attendance::roster::create_changes(
        &w.module,
        &caller(&w.officer),
        &meta,
        &change(
            w.staff_employee,
            late.id,
            civil(2026, 12, 21),
            Some(civil(2026, 12, 22)),
        ),
    )
    .await
    .unwrap_err();
    assert_eq!(overlap.code, ErrorCode::Conflict);
    assert_eq!(overlap.details[0].code, "OVERLAP_20261220_20261221");

    // A pattern edit applies from tomorrow: yesterday keeps the old times.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO time_shift_assignments (tenant_id, shift_id, employee_id, effective_from) VALUES ($1, $2, $3, DATE '2026-01-01')",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(late.id)
    .bind(w.other_employee)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let yesterday = civil(2026, 12, 10);
    punch(
        &w,
        w.other_employee,
        local_instant(ymd(2026, 12, 10), hm(10, 30)),
        true,
    )
    .await;
    punch(
        &w,
        w.other_employee,
        local_instant(ymd(2026, 12, 10), hm(19, 0)),
        false,
    )
    .await;
    let before = day_of(&w, w.other_employee, yesterday).await;
    assert_eq!(before.late_minutes, 30);
    let edited = attendance::patterns::update(
        &w.module,
        &caller(&w.owner),
        &meta,
        late.id,
        &pattern("Late", "11:00", "20:00"),
    )
    .await
    .unwrap();
    assert_eq!(edited.applies_from, Some(civil(2026, 12, 12)));
    let after = day_of(&w, w.other_employee, yesterday).await;
    assert_eq!(
        after.late_minutes, before.late_minutes,
        "past days never change"
    );
    assert_eq!(after.early_leave_minutes, before.early_leave_minutes);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_team_manager_sees_only_his_team_and_exempt_days_are_not_judged() {
    let w = world().await;
    let meta = RequestMeta::default();
    let page = PageRequest::new(None, None).unwrap();
    let range = (civil(2026, 12, 6), civil(2026, 12, 10));
    let roster = attendance::roster::get(
        &w.module,
        &caller(&w.manager),
        range.0,
        range.1,
        &RosterFilter::default(),
        false,
        &page,
    )
    .await
    .unwrap();
    let ids: Vec<Uuid> = roster.items.iter().map(|r| r.employee_id).collect();
    assert!(ids.contains(&w.staff_employee));
    assert!(
        !ids.contains(&w.other_employee),
        "outside the manager's team"
    );
    // The employee has no roster.read.
    let denied = attendance::roster::get(
        &w.module,
        &caller(&w.staff),
        range.0,
        range.1,
        &RosterFilter::default(),
        false,
        &page,
    )
    .await
    .unwrap_err();
    assert_eq!(denied.code, ErrorCode::Forbidden);
    // A manager cannot publish.
    let scope = RosterScopeInput {
        from: range.0,
        to: range.1,
        legal_entity_id: None,
        org_unit_id: None,
        shift_id: None,
        employee_ids: None,
        work_location_id: None,
        unassigned: None,
    };
    let denied = attendance::roster::preview(&w.module, &caller(&w.manager), &scope)
        .await
        .unwrap_err();
    assert_eq!(denied.code, ErrorCode::Forbidden);

    // Spec §11.7: exempt from Mon 7 Dec; no punch on Tue 8 Dec → NOT_SCHEDULED + exempt.
    let absent = day_of(&w, w.other_employee, civil(2026, 12, 8)).await;
    assert_eq!(absent.status, DayStatus::Absent);
    attendance::rules::create(
        &w.module,
        &caller(&w.owner),
        &meta,
        &EmployeeRuleInput {
            employee_id: w.other_employee,
            punch_exempt: true,
            deduction_exempt: false,
            ramadan_reduced: false,
            effective_from: civil(2026, 12, 7),
            effective_to: None,
            reason_code: RuleReason::Senior,
            reason_text: None,
        },
    )
    .await
    .unwrap();
    let exempt = day_of(&w, w.other_employee, civil(2026, 12, 8)).await;
    assert_eq!(exempt.status, DayStatus::NotScheduled);
    assert_eq!(exempt.exempt, Some(true));
    assert_eq!(exempt.late_minutes, 0);
    // hr_officer may not manage exemptions.
    let denied = attendance::rules::list(
        &w.module,
        &caller(&w.officer),
        &attendance::rules::RuleFilter::default(),
        None,
    )
    .await;
    assert!(denied.is_ok(), "reading is time.attendance.read");
    let denied = attendance::rules::create(
        &w.module,
        &caller(&w.officer),
        &meta,
        &EmployeeRuleInput {
            employee_id: w.staff_employee,
            punch_exempt: true,
            deduction_exempt: false,
            ramadan_reduced: false,
            effective_from: civil(2027, 1, 1),
            effective_to: None,
            reason_code: RuleReason::Field,
            reason_text: None,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(denied.code, ErrorCode::Forbidden);
    w.db.drop_database().await;
}

/// T-0289: the end of a special case is judged by the days that change, not by the day it began.
#[tokio::test]
async fn a_rule_from_before_a_locked_month_ends_from_today_on() {
    let w = world().await;
    let hr = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::HrAdmin,
    )
    .await;
    let module = w
        .module
        .clone()
        .with_payroll_locks(Arc::new(MonthLocked(ymd(2026, 11, 1), ymd(2026, 11, 30))));
    let meta = RequestMeta::default();
    let details = |from: CivilDate, to: Option<CivilDate>| EmployeeRuleDetails {
        punch_exempt: true,
        deduction_exempt: None,
        ramadan_reduced: false,
        effective_from: from,
        effective_to: to,
        reason_code: RuleReason::Field,
        reason_text: None,
    };
    let begun = civil(2026, 1, 5);
    // Written before November was locked.
    let input = EmployeeRuleInput {
        employee_id: w.staff_employee,
        punch_exempt: true,
        deduction_exempt: false,
        ramadan_reduced: false,
        effective_from: begun,
        effective_to: None,
        reason_code: RuleReason::Field,
        reason_text: None,
    };
    let rule = attendance::rules::create(&w.module, &caller(&w.owner), &meta, &input)
        .await
        .unwrap();
    let change = async |who: &Principal, details: EmployeeRuleDetails| {
        attendance::rules::update(&module, &caller(who), &meta, rule.id, &details).await
    };
    let refused = |answer: Result<attendance::rules::EmployeeRule, kernel::AppError>| {
        let error = answer.unwrap_err();
        (error.code, error.details[0].code.clone())
    };
    let locked = (ErrorCode::Conflict, "PAYROLL_LOCKED".to_owned());
    let past = (ErrorCode::Forbidden, "PAST_DATE".to_owned());

    // With the right on past days: a day of the locked month changes, or every day of it does.
    for details in [
        details(begun, Some(civil(2026, 11, 15))),
        details(civil(2026, 2, 1), None),
        EmployeeRuleDetails {
            ramadan_reduced: true,
            ..details(begun, None)
        },
    ] {
        assert_eq!(refused(change(&hr, details).await), locked);
    }

    // Whoever manages special cases and may not change past days.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let taken = sqlx::query(
        "DELETE FROM role_permissions WHERE tenant_id = $1 AND permission_code = 'time.roster.change_past' \
         AND role_id IN (SELECT id FROM roles WHERE tenant_id = $1 AND lower(code) = 'hr_admin')",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(taken.rows_affected(), 1);
    tx.commit().await.unwrap();
    // An open month of the past is not his either.
    let early = change(&hr, details(begun, Some(civil(2026, 12, 5)))).await;
    assert_eq!(refused(early), past);
    let early = change(&hr, details(begun, Some(civil(2026, 11, 15)))).await;
    assert_eq!(refused(early), past);
    // Only the reason: no day is judged otherwise.
    let reason = EmployeeRuleDetails {
        reason_code: RuleReason::Senior,
        ..details(begun, None)
    };
    let found = change(&hr, reason).await.unwrap();
    assert_eq!(found.reason_code, RuleReason::Senior);
    // Yesterday is the last day: he is judged again from today on. Then it goes on a while longer.
    let yesterday = Some(civil(2026, 12, 10));
    let ended = change(&hr, details(begun, yesterday)).await.unwrap();
    assert_eq!(
        (ended.effective_from, ended.effective_to),
        (begun, yesterday)
    );
    let longer = Some(civil(2026, 12, 20));
    let longer = change(&hr, details(begun, longer)).await.unwrap();
    assert_eq!(longer.effective_to, Some(civil(2026, 12, 20)));
    // Deleting it changes every past day of it.
    let gone = attendance::rules::delete(&module, &caller(&hr), &meta, rule.id).await;
    let gone = gone.unwrap_err();
    assert_eq!((gone.code, gone.details[0].code.clone()), past);
    w.db.drop_database().await;
}

/// q1027-1: December is locked before it is over. Its last days stay judged as they were paid, but a new case may begin in it.
#[tokio::test]
async fn the_rest_of_a_locked_month_keeps_a_rule_that_began_before_today() {
    let w = world().await;
    let module = w
        .module
        .clone()
        .with_payroll_locks(Arc::new(MonthLocked(ymd(2026, 12, 1), ymd(2026, 12, 31))));
    let (owner, meta) = (caller(&w.owner), RequestMeta::default());
    let input = |employee: Uuid, from: CivilDate| EmployeeRuleInput {
        employee_id: employee,
        punch_exempt: true,
        deduction_exempt: false,
        ramadan_reduced: false,
        effective_from: from,
        effective_to: None,
        reason_code: RuleReason::Field,
        reason_text: None,
    };
    let until = |from: CivilDate, to: CivilDate| EmployeeRuleDetails {
        punch_exempt: true,
        deduction_exempt: None,
        ramadan_reduced: false,
        effective_from: from,
        effective_to: Some(to),
        reason_code: RuleReason::Field,
        reason_text: None,
    };
    let begun = civil(2026, 1, 5);
    let old = attendance::rules::create(&w.module, &owner, &meta, &input(w.staff_employee, begun))
        .await
        .unwrap();
    for last in [civil(2026, 12, 10), civil(2026, 12, 20)] {
        let error = attendance::rules::update(&module, &owner, &meta, old.id, &until(begun, last))
            .await
            .unwrap_err();
        assert_eq!(
            (error.code, error.details[0].code.as_str()),
            (ErrorCode::Conflict, "PAYROLL_LOCKED"),
            "{last:?}"
        );
    }
    // It ends with the month.
    let ended = until(begun, civil(2026, 12, 31));
    let ended = attendance::rules::update(&module, &owner, &meta, old.id, &ended)
        .await
        .unwrap();
    assert_eq!(ended.effective_to, Some(civil(2026, 12, 31)));

    // A new one from today on, changed and taken back on the same day, as before.
    let today = civil(2026, 12, 11);
    let new = attendance::rules::create(&module, &owner, &meta, &input(w.other_employee, today))
        .await
        .unwrap();
    let shorter = until(today, civil(2026, 12, 20));
    attendance::rules::update(&module, &owner, &meta, new.id, &shorter)
        .await
        .unwrap();
    attendance::rules::delete(&module, &owner, &meta, new.id)
        .await
        .unwrap();
    w.db.drop_database().await;
}
