//! T-0149 F4 (spec ux/15 §5) against a real PostgreSQL (TestDb): a week of an hours-per-week
//! pattern is judged in the month in which it ENDS, so a week across two months is judged once and
//! never lost. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use attendance::compute::{OpenMode, OvertimeMode, PatternKind, local_instant};
use attendance::patterns::WorkPatternInput;
use attendance::{Attendance, NoAbsences};
use audit::RequestMeta;
use chrono::{NaiveDate, NaiveTime, TimeZone, Utc};
use db::testing::TestDb;
use kernel::{CivilDate, FakeClock, TenantContext};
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

struct World {
    db: TestDb,
    module: Attendance,
    owner: Principal,
    tenant: TenantContext,
    entity: Uuid,
    weekly: Uuid,
}

/// Today is Fri 11 Dec 2026 (Riyadh); the pattern asks for 40 hours a week, Sunday to Thursday.
async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    let module = Attendance::new(db.app_user().clone(), clock, Arc::new(NoAbsences));
    let weekly = attendance::patterns::create(
        &module,
        &Caller {
            principal: owner,
            access: &ACCESS,
        },
        &RequestMeta::default(),
        &WorkPatternInput {
            name_ar: "ساعات أسبوعية".into(),
            name_en: "Weekly hours".into(),
            kind: PatternKind::Open,
            color: None,
            note: None,
            work_days: Some(vec![7, 1, 2, 3, 4]),
            periods: None,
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
            open_mode: Some(OpenMode::Weekly),
            open_required_minutes: Some(2400),
            open_earliest: None,
            open_latest: None,
            ot_mode: Some(OvertimeMode::None),
            ot_min_minutes: None,
            ot_needs_assignment: None,
            daily_cap_minutes: None,
            is_default: None,
            apply_from: None,
        },
    )
    .await
    .unwrap()
    .id;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    World {
        db,
        module,
        owner,
        tenant,
        entity,
        weekly,
    }
}

/// An employee on the weekly pattern from `from`, who worked 8 hours on each of `worked`.
async fn employee(w: &World, code: &str, from: NaiveDate, worked: &[NaiveDate]) -> Uuid {
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $3) \
         RETURNING id",
    )
    .bind(t)
    .bind(code)
    .bind(w.entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO time_shift_assignments (tenant_id, shift_id, employee_id, effective_from) VALUES ($1, $2, $3, $4)",
    )
    .bind(t)
    .bind(w.weekly)
    .bind(id)
    .bind(from)
    .execute(&mut *tx)
    .await
    .unwrap();
    for day in worked {
        for (hour, direction) in [(8, "IN"), (16, "OUT")] {
            sqlx::query(
                "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source) \
                 VALUES ($1, $2, $3, $4, 'MANUAL')",
            )
            .bind(t)
            .bind(id)
            .bind(local_instant(
                *day,
                NaiveTime::from_hms_opt(hour, 0, 0).unwrap(),
            ))
            .bind(direction)
            .execute(&mut *tx)
            .await
            .unwrap();
        }
    }
    tx.commit().await.unwrap();
    id
}

/// The short minutes of each day that has some.
async fn short(w: &World, id: Uuid, from: NaiveDate, to: NaiveDate) -> Vec<(NaiveDate, i64)> {
    attendance::report::employee_days(
        &w.module,
        &Caller {
            principal: w.owner,
            access: &ACCESS,
        },
        id,
        CivilDate::from_naive(from),
        CivilDate::from_naive(to),
    )
    .await
    .unwrap()
    .days
    .into_iter()
    .filter_map(|d| match d.short_minutes.unwrap_or(0) {
        0 => None,
        minutes => Some((d.date.as_naive(), minutes)),
    })
    .collect()
}

#[tokio::test]
async fn a_week_across_two_months_is_judged_once_in_the_month_in_which_it_ends() {
    let w = world().await;
    let (first, last) = (ymd(2026, 11, 1), ymd(2026, 12, 31));
    let full = |sunday: NaiveDate| (0..5).map(move |n| sunday + chrono::Duration::days(n));
    let mut worked: Vec<NaiveDate> = [8, 15, 22]
        .into_iter()
        .flat_map(|d| full(ymd(2026, 11, d)))
        .collect();
    // Sun 1 Nov: four of five days. Sun 29 Nov – Sat 5 Dec: 29, 30 Nov, 1, 2 Dec only.
    worked.extend(full(ymd(2026, 11, 1)).take(4));
    worked.extend([29, 30].map(|d| ymd(2026, 11, d)));
    worked.extend([1, 2].map(|d| ymd(2026, 12, d)));
    let id = employee(&w, "WEEKLY", ymd(2026, 1, 1), &worked).await;

    let november = short(&w, id, first, ymd(2026, 11, 30)).await;
    assert_eq!(november.len(), 1, "29–30 November wait for their week");
    assert_eq!(november[0].1, 480);
    assert!(november[0].0 <= ymd(2026, 11, 7));
    let december = short(&w, id, ymd(2026, 12, 1), last).await;
    assert_eq!(december.len(), 1, "the week of 6 December is not over");
    assert_eq!(
        december[0].1, 480,
        "all five days count, also those of November"
    );
    assert!((ymd(2026, 12, 1)..=ymd(2026, 12, 5)).contains(&december[0].0));
    // The two months together say what one read of the whole range says.
    let whole = short(&w, id, first, last).await;
    assert_eq!(whole, [november, december].concat());

    // Worked enough before the month turned: nothing is short in December.
    let mut early: Vec<NaiveDate> = (25..=30).map(|d| ymd(2026, 11, d)).collect();
    early.extend([1, 2, 3].map(|d| ymd(2026, 12, d)));
    let id = employee(&w, "ENOUGH", ymd(2026, 1, 1), &early).await;
    assert_eq!(short(&w, id, ymd(2026, 12, 1), last).await, vec![]);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_week_that_began_before_the_pattern_is_not_judged_from_the_next_month() {
    let w = world().await;
    // On the weekly pattern from Mon 30 Nov only: the week of 29 Nov was not his whole week.
    let id = employee(&w, "NEWCOMER", ymd(2026, 11, 30), &[ymd(2026, 11, 30)]).await;
    let december = short(&w, id, ymd(2026, 12, 1), ymd(2026, 12, 31)).await;
    assert_eq!(december, vec![]);
    w.db.drop_database().await;
}
