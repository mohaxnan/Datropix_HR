//! T-0242 slice 2 against a real PostgreSQL (TestDb): the employee's own check-in / check-out, the place of a shift,
//! the kept position of a punch outside every fence and who may read it. Synthetic data and coordinates only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod sheet_world;

use access::DataScope;
use access::Principal;
use access::testing::member;
use attendance::compute::PunchDirection;
use attendance::policies::TimePolicyKind;
use attendance::policies::manage::{self, TimePolicy, TimePolicyInput};
use attendance::punch_location::overrides::{self, PunchPolicyOverrideInput};
use attendance::punch_location::{
    LocationVerdict, PunchChannel, PunchFlag, PunchLocationMode, PunchLocationRules,
};
use attendance::punches::PunchSource;
use attendance::self_punch::{
    self, PunchNotice, PunchNoticeAckInput, SelfPunchCreated, SelfPunchInput, SelfPunchOutcome,
    SelfPunchPositionInput, SelfPunchRefusalCode, SelfPunchRefused,
};
use audit::RequestMeta;
use chrono::{Duration, Utc};
use kernel::{ErrorCode, Timestamp};
use people::fences::{self, WorkLocationFenceInput};
use people::work_locations::{self, WorkLocation, WorkLocationInput, WorkLocationStatus};
use serde_json::json;
use tenancy::settings::{PRIVACY_DPO_CONTACT, PUNCH_POSITION_RETENTION_DAYS, SELF_PUNCH_ENABLED};
use uuid::Uuid;

use sheet_world::*;

/// The centre of every fence of these tests (synthetic), radius 150 m.
const CENTRE: (&str, &str) = ("24.7136", "46.6753");
/// About 15 m from [`CENTRE`].
const INSIDE: (&str, &str) = ("24.7137", "46.6754");
/// About 14 km from [`CENTRE`], with more than 4 decimals (the kept copy is rounded).
const FAR: (&str, &str) = ("24.812345", "46.765432");
/// A second site about 50 km away.
const OTHER_SITE: (&str, &str) = ("25.1500", "46.6753");

fn people_ctx<'a>(w: &'a World, caller: &'a access::Caller<'a>) -> people::Ctx<'a> {
    people::Ctx {
        database: w.db.app_user(),
        keyring: None,
        caller,
    }
}

/// An ACTIVE work location with a 150 m fence at `centre`.
async fn site(w: &World, name: &str, centre: (&str, &str)) -> WorkLocation {
    let caller = caller(&w.hr);
    let created = work_locations::create(
        &people_ctx(w, &caller),
        &RequestMeta::default(),
        &WorkLocationInput {
            code: None,
            name_ar: format!("موقع {name}"),
            name_en: name.into(),
            city: None,
            status: WorkLocationStatus::Active,
            area_id: None,
            time_zone: None,
        },
    )
    .await
    .unwrap();
    fences::set_fence(
        &people_ctx(w, &caller),
        &RequestMeta::default(),
        created.id,
        &WorkLocationFenceInput {
            latitude: centre.0.into(),
            longitude: centre.1.into(),
            radius_m: 150,
            expected_version: created.version,
        },
    )
    .await
    .unwrap()
}

fn rules(mode: PunchLocationMode, keep_outside_position: bool) -> PunchLocationRules {
    PunchLocationRules {
        mode,
        channels: vec![PunchChannel::Web],
        location_group_id: None,
        keep_outside_position,
    }
}

/// A location policy for everybody (`employees` empty) or for the listed employees.
async fn policy(
    w: &World,
    name: &str,
    employees: &[Uuid],
    rules: PunchLocationRules,
) -> TimePolicy {
    manage::create(
        &w.module,
        &caller(&w.owner),
        &RequestMeta::default(),
        &TimePolicyInput {
            kind: TimePolicyKind::PunchLocation,
            name: name.into(),
            applies_to_all: employees.is_empty(),
            org_unit_ids: Vec::new(),
            employee_ids: employees.to_vec(),
            group_ids: Vec::new(),
            overtime: None,
            excuse: None,
            punch_correction: None,
            punch_location: Some(rules),
            is_default: None,
            expected_version: None,
        },
    )
    .await
    .unwrap()
}

/// Self-punch on, the policy for everybody, and `who`'s notice acknowledged.
async fn ready(w: &World, mode: PunchLocationMode, who: &Principal) -> TimePolicy {
    set(w, SELF_PUNCH_ENABLED, json!(true)).await;
    let made = policy(w, "Everybody", &[], rules(mode, true)).await;
    acknowledge(w, who).await;
    made
}

async fn notice(w: &World, who: &Principal) -> PunchNotice {
    self_punch::status(&w.module, &caller(who), PunchChannel::Web)
        .await
        .unwrap()
        .notice
}

async fn acknowledge(w: &World, who: &Principal) -> PunchNotice {
    let version = notice(w, who).await.version;
    self_punch::acknowledge_notice(
        &w.module,
        &caller(who),
        PunchChannel::Web,
        &PunchNoticeAckInput {
            version,
            channel: PunchChannel::Web,
        },
    )
    .await
    .unwrap()
}

fn reading(at: (&str, &str), accuracy_m: i32) -> SelfPunchPositionInput {
    SelfPunchPositionInput {
        latitude: at.0.into(),
        longitude: at.1.into(),
        accuracy_m,
        captured_at: Timestamp::from_datetime(Utc::now()),
        mocked: None,
    }
}

fn input(direction: PunchDirection, position: Option<SelfPunchPositionInput>) -> SelfPunchInput {
    SelfPunchInput {
        direction,
        channel: PunchChannel::Web,
        position,
    }
}

async fn punch_with(
    w: &World,
    who: &Principal,
    key: Uuid,
    input: &SelfPunchInput,
) -> SelfPunchOutcome {
    self_punch::punch(
        &w.module,
        &caller(who),
        &RequestMeta::default(),
        (PunchChannel::Web, attendance::devices::DeviceCheck::WEB),
        key,
        input,
    )
    .await
    .unwrap()
}

async fn punch_at(w: &World, who: &Principal, at: (&str, &str)) -> SelfPunchOutcome {
    let request = input(PunchDirection::In, Some(reading(at, 10)));
    punch_with(w, who, Uuid::now_v7(), &request).await
}

fn recorded(outcome: SelfPunchOutcome) -> SelfPunchCreated {
    match outcome {
        SelfPunchOutcome::Recorded(created) => created,
        SelfPunchOutcome::Refused(refused) => panic!("refused: {refused:?}"),
    }
}

fn refusal(outcome: SelfPunchOutcome) -> SelfPunchRefused {
    match outcome {
        SelfPunchOutcome::Refused(refused) => refused,
        SelfPunchOutcome::Recorded(created) => panic!("recorded: {created:?}"),
    }
}

async fn self_rows(w: &World) -> i64 {
    count(
        w,
        "SELECT count(*) FROM time_punches WHERE tenant_id = $1 AND source IN ('SELF_WEB', 'SELF_MOBILE')",
    )
    .await
}

async fn kept(w: &World) -> i64 {
    count(
        w,
        "SELECT count(*) FROM time_punch_positions WHERE tenant_id = $1",
    )
    .await
}

/// Days between the punch's Saudi day and its `purge_after`, for the newest kept position.
async fn kept_days(w: &World) -> i64 {
    count(
        w,
        "SELECT (k.purge_after - (p.punched_at AT TIME ZONE 'Asia/Riyadh')::date)::bigint \
         FROM time_punch_positions k JOIN time_punches p ON p.tenant_id = k.tenant_id AND p.id = k.punch_id \
         WHERE k.tenant_id = $1 ORDER BY k.created_at DESC, p.punched_at DESC LIMIT 1",
    )
    .await
}

/// Runs `sql` with the tenant set, as the migrator (setup the services do not offer).
async fn as_migrator(w: &World, sql: &'static str, binds: &[Uuid]) {
    let mut tx = w.db.migrator().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(w.tenant.tenant_id.as_uuid().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let mut query = sqlx::query(sql).bind(w.tenant.tenant_id.as_uuid());
    for value in binds {
        query = query.bind(*value);
    }
    query.execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn anywhere_keeps_a_rounded_position_outside_every_fence_and_never_inside() {
    let w = world().await;
    let office = site(&w, "Office", CENTRE).await;
    set(&w, PUNCH_POSITION_RETENTION_DAYS, json!(90)).await;
    ready(&w, PunchLocationMode::Anywhere, &w.staff).await;

    // Inside a fence: INSIDE with the place, nothing kept.
    let inside = recorded(punch_at(&w, &w.staff, INSIDE).await).punch;
    assert_eq!(inside.verdict, LocationVerdict::Inside);
    assert_eq!(inside.location.as_ref().map(|p| p.id), Some(office.id));
    assert_eq!(inside.source, PunchSource::SelfWeb);
    assert!(inside.flags.is_empty());
    assert_eq!(kept(&w).await, 0);
    assert_eq!(
        count(&w, "SELECT count(*) FROM job_schedules WHERE tenant_id = $1 AND name = 'time.punch_positions'").await,
        0
    );

    // Far away: accepted OUTSIDE with the flag; the position is kept rounded to 4 decimals.
    let outside = recorded(punch_at(&w, &w.staff, FAR).await).punch;
    assert_eq!(outside.verdict, LocationVerdict::Outside);
    assert_eq!(outside.location, None);
    assert_eq!(outside.flags, vec![PunchFlag::OutsideFence]);
    assert!(outside.distance_m.unwrap() > 10_000);
    assert_eq!(kept(&w).await, 1);
    assert_eq!(kept_days(&w).await, 90);
    // The purge job's schedule exists from the first kept position on (security s632-4).
    assert_eq!(
        count(&w, "SELECT count(*) FROM job_schedules WHERE tenant_id = $1 AND name = 'time.punch_positions'").await,
        1
    );

    // The answer never carries coordinates; the audit row neither.
    let wire = serde_json::to_string(&outside).unwrap();
    assert!(
        !wire.contains("latitude") && !wire.contains("24.81"),
        "{wire}"
    );
    assert_eq!(
        count(
            &w,
            "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action = 'time.punch.self'"
        )
        .await,
        2
    );
    assert_eq!(
        count(
            &w,
            "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action LIKE 'time.punch%' \
               AND coalesce(after_data::text, '') ~ '(latitude|longitude|24\\.81|46\\.76)'"
        )
        .await,
        0
    );

    // HR reads the kept copy, rounded; the read is audited without the coordinates.
    let shown = self_punch::position(
        &w.module,
        &caller(&w.hr),
        &RequestMeta::default(),
        outside.id,
    )
    .await
    .unwrap();
    assert_eq!(
        (
            shown.latitude.as_str(),
            shown.longitude.as_str(),
            shown.accuracy_m
        ),
        ("24.8123", "46.7654", Some(10))
    );
    assert_eq!(
        count(
            &w,
            "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action = 'time.punch.position.viewed' \
               AND after_data::text !~ '(latitude|24\\.81)'"
        )
        .await,
        1
    );

    // A new retention changes the notice (re-acknowledge) and the next kept position's purge day.
    set(&w, PUNCH_POSITION_RETENTION_DAYS, json!(30)).await;
    assert_eq!(
        refusal(punch_at(&w, &w.staff, FAR).await).code,
        SelfPunchRefusalCode::PrivacyNoticeRequired
    );
    assert_eq!(acknowledge(&w, &w.staff).await.retention_days, 30);
    recorded(punch_at(&w, &w.staff, FAR).await);
    assert_eq!(kept(&w).await, 2);
    assert_eq!(kept_days(&w).await, 30);
    // Never later than 180 days after today (CHECK of migration 0078).
    assert_eq!(
        count(
            &w,
            "SELECT count(*) FROM time_punch_positions WHERE tenant_id = $1 \
               AND purge_after > (created_at AT TIME ZONE 'Asia/Riyadh')::date + 180"
        )
        .await,
        0
    );
}

#[tokio::test]
async fn a_policy_that_keeps_nothing_changes_the_notice_and_keeps_nothing() {
    let w = world().await;
    site(&w, "Office", CENTRE).await;
    ready(&w, PunchLocationMode::Anywhere, &w.staff).await;
    let keeping = notice(&w, &w.staff).await;
    assert!(keeping.acknowledged && keeping.keeps_outside_position);

    let quiet = policy(
        &w,
        "Keeps nothing",
        &[w.staff_employee],
        rules(PunchLocationMode::Anywhere, false),
    )
    .await;
    overrides::set(
        &w.module,
        &caller(&w.owner),
        &RequestMeta::default(),
        w.staff_employee,
        &PunchPolicyOverrideInput {
            policy_id: quiet.id,
            expected_version: None,
        },
    )
    .await
    .unwrap();
    // Decision A2: the notice says "none kept", so it is a new version to acknowledge.
    let changed = notice(&w, &w.staff).await;
    assert!(!changed.acknowledged && !changed.keeps_outside_position);
    assert_ne!(changed.version, keeping.version);
    acknowledge(&w, &w.staff).await;

    let outside = recorded(punch_at(&w, &w.staff, FAR).await).punch;
    assert_eq!(outside.flags, vec![PunchFlag::OutsideFence]);
    assert_eq!(kept(&w).await, 0);
    assert_eq!(
        count(
            &w,
            "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action = 'time.punch.self' \
               AND after_data->>'position_kept' = 'false'"
        )
        .await,
        1
    );
}

#[tokio::test]
async fn every_refusal_writes_nothing() {
    let w = world().await;
    site(&w, "Office", CENTRE).await;
    let other = site(&w, "Branch", OTHER_SITE).await;

    // Off by default: nothing at all, even with a perfect request.
    assert_eq!(
        refusal(punch_at(&w, &w.staff, INSIDE).await).code,
        SelfPunchRefusalCode::SelfPunchOff
    );
    set(&w, SELF_PUNCH_ENABLED, json!(true)).await;
    // No location policy covers him: the built-in one is BLOCKED.
    assert_eq!(
        refusal(punch_at(&w, &w.staff, INSIDE).await).code,
        SelfPunchRefusalCode::SelfPunchBlocked
    );
    policy(
        &w,
        "Company sites",
        &[],
        rules(PunchLocationMode::AnyCompanyLocation, true),
    )
    .await;
    assert_eq!(
        refusal(punch_at(&w, &w.staff, INSIDE).await).code,
        SelfPunchRefusalCode::PrivacyNoticeRequired
    );
    acknowledge(&w, &w.staff).await;

    let stale = SelfPunchPositionInput {
        captured_at: Timestamp::from_datetime(Utc::now() - Duration::minutes(10)),
        ..reading(INSIDE, 10)
    };
    let ahead = SelfPunchPositionInput {
        captured_at: Timestamp::from_datetime(Utc::now() + Duration::minutes(5)),
        ..reading(INSIDE, 10)
    };
    let mocked = SelfPunchPositionInput {
        mocked: Some(true),
        ..reading(INSIDE, 10)
    };
    let mut on_phone = input(PunchDirection::In, Some(reading(INSIDE, 10)));
    on_phone.channel = PunchChannel::Mobile;
    let cases = [
        (on_phone, SelfPunchRefusalCode::ChannelNotAllowed),
        (
            input(PunchDirection::In, None),
            SelfPunchRefusalCode::PositionRequired,
        ),
        (
            input(PunchDirection::In, Some(reading(("91", "46.6753"), 10))),
            SelfPunchRefusalCode::InvalidPosition,
        ),
        (
            input(PunchDirection::In, Some(reading(INSIDE, 0))),
            SelfPunchRefusalCode::InvalidPosition,
        ),
        (
            input(PunchDirection::In, Some(stale)),
            SelfPunchRefusalCode::StalePosition,
        ),
        (
            input(PunchDirection::In, Some(ahead)),
            SelfPunchRefusalCode::StalePosition,
        ),
        (
            input(PunchDirection::In, Some(mocked)),
            SelfPunchRefusalCode::MockedPosition,
        ),
        (
            input(PunchDirection::In, Some(reading(INSIDE, 101))),
            SelfPunchRefusalCode::LowAccuracy,
        ),
    ];
    for (request, code) in cases {
        let refused = refusal(punch_with(&w, &w.staff, Uuid::now_v7(), &request).await);
        assert_eq!(refused.code, code);
        assert_eq!(refused.nearest, None, "{code:?}");
        assert_eq!(refused.message, code.message());
    }
    // Outside every allowed fence: the nearest place by name and distance, never coordinates.
    let near_other = ("25.1600", "46.6753");
    let refused = refusal(punch_at(&w, &w.staff, near_other).await);
    assert_eq!(refused.code, SelfPunchRefusalCode::OutsideFence);
    let nearest = refused.nearest.clone().unwrap();
    assert_eq!((nearest.id, nearest.name_en.as_str()), (other.id, "Branch"));
    assert!(nearest.distance_m > 900 && nearest.distance_m < 1_300);
    let wire = serde_json::to_string(&refused).unwrap();
    assert!(
        !wire.contains("latitude") && !wire.contains("25.1"),
        "{wire}"
    );

    assert_eq!(self_rows(&w).await, 0);
    assert_eq!(kept(&w).await, 0);
    assert_eq!(
        count(
            &w,
            "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action = 'time.punch.self'"
        )
        .await,
        0
    );

    // Inside: accepted, the place named, nothing kept.
    let inside = recorded(punch_at(&w, &w.staff, INSIDE).await).punch;
    assert_eq!(inside.verdict, LocationVerdict::Inside);
    assert_eq!(self_rows(&w).await, 1);
    assert_eq!(kept(&w).await, 0);
}

#[tokio::test]
async fn no_fence_at_all_is_refused_in_a_restricted_mode() {
    let w = world().await;
    ready(&w, PunchLocationMode::AnyCompanyLocation, &w.staff).await;
    assert_eq!(
        refusal(punch_at(&w, &w.staff, INSIDE).await).code,
        SelfPunchRefusalCode::NoFencedLocation
    );
    assert_eq!(self_rows(&w).await, 0);
}

#[tokio::test]
async fn the_idempotency_key_replays_refuses_reuse_and_belongs_to_one_employee() {
    let w = world().await;
    site(&w, "Office", CENTRE).await;
    ready(&w, PunchLocationMode::Anywhere, &w.staff).await;
    acknowledge(&w, &w.hr).await;

    let key = Uuid::now_v7();
    let first_in = input(PunchDirection::In, Some(reading(INSIDE, 10)));
    let first = recorded(punch_with(&w, &w.staff, key, &first_in).await);
    // The same request again: the same punch, nothing new.
    let again = recorded(punch_with(&w, &w.staff, key, &first_in).await);
    assert_eq!(again, first);
    assert_eq!(self_rows(&w).await, 1);
    // Another request with the key: refused.
    let mut other = first_in.clone();
    other.direction = PunchDirection::Out;
    assert_eq!(
        refusal(punch_with(&w, &w.staff, key, &other).await).code,
        SelfPunchRefusalCode::IdempotencyKeyReused
    );
    // A coordinate change alone is the same request (coordinates are not hashed), so it replays.
    let mut moved = first_in.clone();
    if let Some(position) = moved.position.as_mut() {
        position.latitude = "24.7138".into();
    }
    assert_eq!(recorded(punch_with(&w, &w.staff, key, &moved).await), first);
    // The key of one employee is not another's.
    let hr = recorded(punch_with(&w, &w.hr, key, &first_in).await);
    assert_ne!(hr.punch.id, first.punch.id);
    assert_eq!(self_rows(&w).await, 2);
    assert_eq!(
        count(
            &w,
            "SELECT count(*) FROM time_punches WHERE tenant_id = $1 AND idempotency_key IS NOT NULL \
               AND octet_length(request_hash) = 32"
        )
        .await,
        2
    );

    // His screen: today's punches and the next direction.
    let status = self_punch::status(&w.module, &caller(&w.staff), PunchChannel::Web)
        .await
        .unwrap();
    assert!(status.enabled);
    assert_eq!(status.today.len(), 1);
    assert_eq!(status.next_direction, PunchDirection::Out);
    assert_eq!(status.session_channel, PunchChannel::Web);
    assert_eq!(status.policy.mode, PunchLocationMode::Anywhere);
}

#[tokio::test]
async fn schedule_uses_the_published_place_of_the_day_then_the_employee_record() {
    let w = world().await;
    let published = site(&w, "Published place", CENTRE).await;
    let drafted = site(&w, "Draft place", OTHER_SITE).await;
    let record = site(&w, "Record place", ("21.5000", "39.2000")).await;
    ready(&w, PunchLocationMode::Schedule, &w.staff).await;

    // No place on the day and none on his record.
    assert_eq!(
        refusal(punch_at(&w, &w.staff, INSIDE).await).code,
        SelfPunchRefusalCode::NoPlaceToday
    );
    // His record's place.
    as_migrator(
        &w,
        "UPDATE employees SET work_location_id = $2 WHERE tenant_id = $1 AND id = $3",
        &[record.id, w.staff_employee],
    )
    .await;
    let refused = refusal(punch_at(&w, &w.staff, INSIDE).await);
    assert_eq!(refused.code, SelfPunchRefusalCode::OutsideFence);
    assert_eq!(refused.nearest.map(|n| n.id), Some(record.id));

    // A published standing assignment with a place wins over his record; a draft never counts.
    let shift: Uuid = {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let id =
            sqlx::query_scalar("SELECT id FROM time_shifts WHERE tenant_id = $1 AND code = 'DAY'")
                .bind(w.tenant.tenant_id.as_uuid())
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        tx.commit().await.unwrap();
        id
    };
    as_migrator(
        &w,
        "INSERT INTO time_shift_assignments (tenant_id, shift_id, employee_id, effective_from, kind, status, \
           published_at, work_location_id) \
         VALUES ($1, $2, $3, DATE '2020-01-01', 'STANDING', 'PUBLISHED', now(), $4)",
        &[shift, w.staff_employee, published.id],
    )
    .await;
    as_migrator(
        &w,
        "INSERT INTO time_shift_assignments (tenant_id, shift_id, employee_id, effective_from, effective_to, kind, \
           status, published_at, work_location_id) \
         VALUES ($1, $2, $3, CURRENT_DATE - 3, CURRENT_DATE + 3, 'TEMPORARY', 'DRAFT', NULL, $4)",
        &[shift, w.staff_employee, drafted.id],
    )
    .await;
    let inside = recorded(punch_at(&w, &w.staff, INSIDE).await).punch;
    assert_eq!(inside.location.map(|p| p.id), Some(published.id));
    let at_draft = refusal(punch_at(&w, &w.staff, ("25.1501", "46.6753")).await);
    assert_eq!(at_draft.code, SelfPunchRefusalCode::OutsideFence);
    assert_eq!(at_draft.nearest.map(|n| n.id), Some(published.id));

    // The database refuses a place on an org-unit assignment.
    let mut tx = w.db.migrator().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(w.tenant.tenant_id.as_uuid().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let refused = sqlx::query(
        "INSERT INTO time_shift_assignments (tenant_id, shift_id, org_unit_id, effective_from, kind, status, \
           published_at, work_location_id) \
         VALUES ($1, $2, $3, DATE '2020-01-01', 'STANDING', 'PUBLISHED', now(), $4)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(shift)
    .bind(w.unit)
    .bind(published.id)
    .execute(&mut *tx)
    .await;
    assert!(refused.is_err());
}

async fn read(
    w: &World,
    who: Principal,
    id: Uuid,
) -> Result<self_punch::PunchPosition, kernel::AppError> {
    self_punch::position(&w.module, &caller(&who), &RequestMeta::default(), id).await
}

#[tokio::test]
async fn the_kept_position_is_read_only_by_hr_in_scope() {
    let w = world().await;
    site(&w, "Office", CENTRE).await;
    ready(&w, PunchLocationMode::Anywhere, &w.staff).await;
    let inside = recorded(punch_at(&w, &w.staff, INSIDE).await).punch;
    let outside = recorded(punch_at(&w, &w.staff, FAR).await).punch;

    assert!(read(&w, w.hr, outside.id).await.is_ok());
    // No right: 403 for his manager and himself.
    for who in [w.manager, w.staff] {
        assert_eq!(
            read(&w, who, outside.id).await.unwrap_err().code,
            ErrorCode::Forbidden
        );
    }
    // Nothing kept, unknown, or out of reach: one 404.
    assert_eq!(
        read(&w, w.hr, inside.id).await.unwrap_err().code,
        ErrorCode::NotFound
    );
    assert_eq!(
        read(&w, w.hr, Uuid::now_v7()).await.unwrap_err().code,
        ErrorCode::NotFound
    );
    let team_hr = member(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        &[("hr_admin", DataScope::Team)],
    )
    .await;
    assert_eq!(
        read(&w, team_hr, outside.id).await.unwrap_err().code,
        ErrorCode::NotFound
    );
    assert_eq!(
        count(
            &w,
            "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action = 'time.punch.position.viewed'"
        )
        .await,
        1
    );
}

#[tokio::test]
async fn the_notice_carries_the_company_values_and_a_stale_version_is_refused() {
    let w = world().await;
    set(&w, SELF_PUNCH_ENABLED, json!(true)).await;
    policy(
        &w,
        "Everybody",
        &[],
        rules(PunchLocationMode::Anywhere, true),
    )
    .await;
    let first = notice(&w, &w.staff).await;
    assert!(!first.acknowledged);
    assert_eq!(first.retention_days, 180);
    assert_eq!(first.dpo_contact, None);

    set(&w, PRIVACY_DPO_CONTACT, json!("dpo@example.invalid")).await;
    let with_dpo = notice(&w, &w.staff).await;
    assert_eq!(with_dpo.dpo_contact.as_deref(), Some("dpo@example.invalid"));
    assert_ne!(with_dpo.version, first.version);

    // The old version: 409, nothing written.
    let stale = self_punch::acknowledge_notice(
        &w.module,
        &caller(&w.staff),
        PunchChannel::Web,
        &PunchNoticeAckInput {
            version: first.version.clone(),
            channel: PunchChannel::Web,
        },
    )
    .await
    .unwrap_err();
    refused(&stale, ErrorCode::Conflict, "NOTICE_VERSION_CHANGED");
    // Another channel than the session's: 400.
    let wrong = self_punch::acknowledge_notice(
        &w.module,
        &caller(&w.staff),
        PunchChannel::Web,
        &PunchNoticeAckInput {
            version: with_dpo.version.clone(),
            channel: PunchChannel::Mobile,
        },
    )
    .await
    .unwrap_err();
    refused(&wrong, ErrorCode::ValidationFailed, "NOT_SESSION_CHANNEL");
    assert_eq!(
        count(
            &w,
            "SELECT count(*) FROM privacy_notice_acks WHERE tenant_id = $1"
        )
        .await,
        0
    );
    // The current version, twice: one row.
    assert!(acknowledge(&w, &w.staff).await.acknowledged);
    acknowledge(&w, &w.staff).await;
    assert_eq!(
        count(
            &w,
            "SELECT count(*) FROM privacy_notice_acks WHERE tenant_id = $1"
        )
        .await,
        1
    );
}
