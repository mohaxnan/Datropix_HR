//! T-0249 S2 against a real PostgreSQL (TestDb): a work location with its own time zone moves the
//! day border and the shift times of the people who work there; a location without one (and a
//! person without a location) keeps Saudi time. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use attendance::compute::{DayStatus, PunchDirection};
use attendance::punches::PunchInput;
use attendance::report::AttendanceDay;
use attendance::shifts::ShiftInput;
use attendance::{Attendance, NoAbsences};
use audit::RequestMeta;
use chrono::{NaiveDate, TimeZone, Utc};
use db::testing::TestDb;
use kernel::{CivilDate, FakeClock, Timestamp};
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
