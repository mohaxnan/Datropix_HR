//! T-0249 S2 against a real PostgreSQL (TestDb): a work location with its own time zone moves the
//! day border and the shift times of the people who work there; a location without one (and a
//! person without a location) keeps Saudi time. Hardening of #709: a night shift, a zone west of
//! Saudi Arabia (its days judged only when over there), the pay month, the live board and a stored
//! zone the bundled database does not know. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use attendance::compute::{DayStatus, PunchDirection};
use attendance::now::PresenceStatus;
use attendance::punches::PunchInput;
use attendance::report::AttendanceDay;
use attendance::shifts::ShiftInput;
use attendance::{Attendance, NoAbsences};
use audit::RequestMeta;
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use db::testing::TestDb;
use kernel::{CivilDate, FakeClock, TenantContext, Timestamp};
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    attendance::PERMISSIONS,
]);

fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

/// 2026-11-01 is a Sunday (a work day of the shift).
fn sunday() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 11, 1).unwrap()
}

fn utc(date: NaiveDate, h: u32, m: u32) -> Timestamp {
    Timestamp::from_datetime(Utc.from_utc_datetime(&date.and_hms_opt(h, m, 0).unwrap()))
}

async fn days(module: &Attendance, hr: &Principal, employee: Uuid) -> Vec<AttendanceDay> {
    let from = CivilDate::from_naive(sunday());
    let to = CivilDate::from_naive(sunday().succ_opt().unwrap());
    attendance::report::employee_days(module, &caller(hr), employee, from, to)
        .await
        .unwrap()
        .days
}

#[tokio::test]
async fn a_location_in_another_zone_closes_its_day_at_its_own_midnight() {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let t = *tenant.tenant_id.as_uuid();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let location = |code: &'static str, zone: Option<&'static str>| {
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO work_locations (tenant_id, code, name_ar, name_en, time_zone) \
             VALUES ($1, $2, 'موقع', 'Site', $3) RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(zone)
    };
    let dubai = location("DXB", Some("Asia/Dubai"))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let riyadh = location("RUH", None).fetch_one(&mut *tx).await.unwrap();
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
    let away = employee("AWAY").fetch_one(&mut *tx).await.unwrap();
    let home = employee("HOME").fetch_one(&mut *tx).await.unwrap();
    let nowhere = employee("NOWHERE").fetch_one(&mut *tx).await.unwrap();
    for (person, place) in [(away, dubai), (home, riyadh)] {
        sqlx::query("UPDATE employees SET work_location_id = $3 WHERE tenant_id = $1 AND id = $2")
            .bind(t)
            .bind(person)
            .bind(place)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    let module = Attendance::new(
        db.app_user().clone(),
        Arc::new(FakeClock::new(
            Utc.with_ymd_and_hms(2026, 11, 5, 9, 0, 0).unwrap(),
        )),
        Arc::new(NoAbsences),
    );
    let meta = RequestMeta::default();
    attendance::shifts::create(
        &module,
        &caller(&hr),
        &meta,
        &ShiftInput {
            code: "DAY".into(),
            name_ar: "وردية".into(),
            name_en: "Day shift".into(),
            start_time: "08:00".into(),
            end_time: "17:00".into(),
            grace_minutes: 15,
            work_days: vec![7, 1, 2, 3, 4],
            is_default: true,
            active: true,
        },
    )
    .await
    .unwrap();

    // The same instants for all three: in 04:20 UTC, out 13:00 UTC on Sunday.
    for person in [away, home, nowhere] {
        for (at, direction) in [
            (utc(sunday(), 4, 20), PunchDirection::In),
            (utc(sunday(), 13, 0), PunchDirection::Out),
        ] {
            let punch = PunchInput {
                employee_id: person,
                punched_at: at,
                direction,
                note: Some("Synthetic: entered for the test".into()),
            };
            attendance::punches::create(&module, &caller(&hr), &meta, &punch)
                .await
                .unwrap();
        }
    }

    // Dubai (UTC+4): in 08:20, out 17:00 — late 20 minutes (beyond the grace), no early leave.
    let there = days(&module, &hr, away).await;
    assert_eq!(there[0].status, DayStatus::Present);
    assert_eq!(
        (there[0].late_minutes, there[0].early_leave_minutes),
        (20, 0)
    );
    // Riyadh, with a location without a zone and without a location: in 07:20, out 16:00.
    for person in [home, nowhere] {
        let here = days(&module, &hr, person).await;
        assert_eq!(here[0].status, DayStatus::Present);
        assert_eq!((here[0].late_minutes, here[0].early_leave_minutes), (0, 60));
    }

    // Monday's window of the 08:00–17:00 shift closes at 01:00 the next morning, local time. A punch
    // at 21:30 UTC on Monday is 00:30 Tuesday in Riyadh (inside Monday's window) but 01:30 Tuesday
    // in Dubai (after it, and before Tuesday's window opens at 04:00).
    let monday = sunday().succ_opt().unwrap();
    for person in [away, home] {
        let punch = PunchInput {
            employee_id: person,
            punched_at: utc(monday, 21, 30),
            direction: PunchDirection::Out,
            note: Some("Synthetic: entered for the test".into()),
        };
        attendance::punches::create(&module, &caller(&hr), &meta, &punch)
            .await
            .unwrap();
    }
    let there = days(&module, &hr, away).await;
    assert_eq!(
        there[1].status,
        DayStatus::Absent,
        "Dubai: no punch on Monday"
    );
    let here = days(&module, &hr, home).await;
    assert_eq!(
        here[1].status,
        DayStatus::Present,
        "Riyadh: the punch is Monday's"
    );
    assert!(here[1].missing_punch);
}

// --- hardening of PR #709 (q709-2, q709-6, d709-1, b709-1) -------------------------------------------

/// A company with one legal entity, an HR admin and a clock of its own.
struct Site {
    db: TestDb,
    tenant: TenantContext,
    hr: Principal,
    entity: Uuid,
    clock: Arc<FakeClock>,
    module: Attendance,
}

impl Site {
    async fn new(now: DateTime<Utc>) -> Site {
        let db = TestDb::create().await;
        let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
        let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
        let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
        let entity: Uuid = sqlx::query_scalar(
            "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
        )
        .bind(tenant.tenant_id.as_uuid())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let clock = Arc::new(FakeClock::new(now));
        let module = Attendance::new(db.app_user().clone(), clock.clone(), Arc::new(NoAbsences));
        Site {
            db,
            tenant,
            hr,
            entity,
            clock,
            module,
        }
    }

    /// An employee hired 2020-01-01; with `zone`, at a work location of that (stored) zone.
    async fn person(&self, code: &str, zone: Option<&str>) -> Uuid {
        let t = *self.tenant.tenant_id.as_uuid();
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        let location: Option<Uuid> = match zone {
            Some(zone) => Some(
                sqlx::query_scalar(
                    "INSERT INTO work_locations (tenant_id, code, name_ar, name_en, time_zone) \
                     VALUES ($1, $2, 'موقع', 'Site', $3) RETURNING id",
                )
                .bind(t)
                .bind(code)
                .bind(zone)
                .fetch_one(&mut *tx)
                .await
                .unwrap(),
            ),
            None => None,
        };
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $3) \
             RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(self.entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        // The work location is not an insertable column (it moves with an employment change).
        sqlx::query("UPDATE employees SET work_location_id = $3 WHERE tenant_id = $1 AND id = $2")
            .bind(t)
            .bind(id)
            .bind(location)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        id
    }

    /// The default shift `start`–`end`, 15 minutes' grace, Sunday to Thursday.
    async fn shift(&self, start: &str, end: &str) {
        attendance::shifts::create(
            &self.module,
            &caller(&self.hr),
            &RequestMeta::default(),
            &ShiftInput {
                code: "MAIN".into(),
                name_ar: "وردية".into(),
                name_en: "Main shift".into(),
                start_time: start.into(),
                end_time: end.into(),
                grace_minutes: 15,
                work_days: vec![7, 1, 2, 3, 4],
                is_default: true,
                active: true,
            },
        )
        .await
        .unwrap();
    }

    async fn punch(&self, person: Uuid, at: Timestamp, direction: PunchDirection) {
        let punch = PunchInput {
            employee_id: person,
            punched_at: at,
            direction,
            note: Some("Synthetic: entered for the test".into()),
        };
        attendance::punches::create(
            &self.module,
            &caller(&self.hr),
            &RequestMeta::default(),
            &punch,
        )
        .await
        .unwrap();
    }

    async fn days(&self, person: Uuid, from: NaiveDate, to: NaiveDate) -> Vec<AttendanceDay> {
        let (from, to) = (CivilDate::from_naive(from), CivilDate::from_naive(to));
        attendance::report::employee_days(&self.module, &caller(&self.hr), person, from, to)
            .await
            .unwrap()
            .days
    }
}

fn day(d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 11, d).unwrap()
}

/// q709-6 (a, c): a night shift at a location in another zone is read in that zone, and the pay month
/// (`sheet::pay_month`, what payroll reads) carries the same numbers as the employee's days.
#[tokio::test]
async fn a_night_shift_at_a_zone_location_and_its_pay_month() {
    let site = Site::new(Utc.with_ymd_and_hms(2026, 11, 5, 9, 0, 0).unwrap()).await;
    let away = site.person("DXB", Some("Asia/Dubai")).await;
    let home = site.person("HOME", None).await;
    site.shift("22:00", "06:00").await;
    // In 18:20 UTC on Sunday, out 02:00 UTC on Monday, for both.
    for person in [away, home] {
        site.punch(person, utc(sunday(), 18, 20), PunchDirection::In)
            .await;
        site.punch(person, utc(day(2), 2, 0), PunchDirection::Out)
            .await;
    }
    // Dubai: in 22:20 (late 20), out 06:00. Riyadh: in 21:20, out 05:00 (early leave 60).
    let there = site.days(away, sunday(), sunday()).await;
    assert_eq!(there[0].status, DayStatus::Present);
    assert_eq!(
        (there[0].late_minutes, there[0].early_leave_minutes),
        (20, 0)
    );
    let here = site.days(home, sunday(), sunday()).await;
    assert_eq!(here[0].status, DayStatus::Present);
    assert_eq!((here[0].late_minutes, here[0].early_leave_minutes), (0, 60));

    let mut tx = site.db.app_user().begin_tenant(&site.tenant).await.unwrap();
    let month = (day(1), day(30));
    let people = people::directory::employees_employed_between(&mut tx, month.0, month.1)
        .await
        .unwrap();
    let paid =
        attendance::sheet::pay_month(&site.module, &mut tx, site.entity.into(), month.0, &people)
            .await
            .unwrap();
    tx.commit().await.unwrap();
    let first = |person: Uuid| {
        let days = &paid.people[&person][0].days;
        let (date, value) = days.first().expect("a judged day");
        (*date, value.late_minutes, value.early_leave_minutes)
    };
    assert_eq!(first(away), (sunday(), 20, 0));
    assert_eq!(first(home), (sunday(), 0, 60));
}

/// q709-6 (b) + q709-2 + d709-1: in a zone WEST of Saudi Arabia (America/New_York, UTC-5 in
/// November) the Saudi "yesterday" is still running for some hours after Saudi midnight: it is not
/// judged until it is over there. The live board reads his own day. A stored zone the bundled
/// database does not know is read in Saudi time.
#[tokio::test]
async fn a_zone_west_of_saudi_is_judged_only_when_its_day_is_over() {
    // Tuesday 10 Nov 02:00 UTC: 05:00 on Tuesday in Riyadh, 21:00 on Monday in New York.
    let site = Site::new(Utc.with_ymd_and_hms(2026, 11, 10, 2, 0, 0).unwrap()).await;
    let west = site.person("NYC", Some("America/New_York")).await;
    let home = site.person("HOME", None).await;
    let lost = site.person("LOST", Some("Mars/Olympus_Mons")).await;
    site.shift("08:00", "17:00").await;
    // Sunday 8 Nov, 13:00 to 21:30 UTC for all three: 08:00-16:30 in New York.
    for person in [west, home, lost] {
        site.punch(person, utc(day(8), 13, 0), PunchDirection::In)
            .await;
        site.punch(person, utc(day(8), 21, 30), PunchDirection::Out)
            .await;
    }
    let west_days = site.days(west, day(8), day(9)).await;
    assert_eq!(west_days.len(), 1, "Monday is still running in New York");
    assert_eq!(west_days[0].status, DayStatus::Present);
    assert_eq!(
        (west_days[0].late_minutes, west_days[0].early_leave_minutes),
        (0, 30)
    );
    // Riyadh: in 16:00 (late), out 00:30 the next morning; Monday is over and absent.
    let home_days = site.days(home, day(8), day(9)).await;
    assert_eq!(home_days.len(), 2);
    assert!(home_days[0].late_minutes > 0);
    assert_eq!(home_days[0].early_leave_minutes, 0);
    assert_eq!(home_days[1].status, DayStatus::Absent);
    // d709-1: the unknown zone is Saudi time, as for HOME.
    let lost_days = site.days(lost, day(8), day(9)).await;
    assert_eq!(lost_days, home_days);

    // The live board: still Monday in New York, his shift (13:00-22:00 UTC) is over without a punch.
    let now = attendance::now::of_employee(&site.module, &caller(&site.hr), west)
        .await
        .unwrap();
    assert_eq!(now.status, PresenceStatus::Absent);
    assert_eq!(now.shift_start, Some(utc(day(9), 13, 0)));

    // 01:00 on Tuesday in New York: Monday is over and judged.
    site.clock
        .set(Utc.with_ymd_and_hms(2026, 11, 10, 6, 0, 0).unwrap());
    let west_days = site.days(west, day(8), day(9)).await;
    assert_eq!(west_days.len(), 2);
    assert_eq!(west_days[1].status, DayStatus::Absent);
}
