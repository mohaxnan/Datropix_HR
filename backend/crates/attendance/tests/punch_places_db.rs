//! T-0242 slice 1 against a real PostgreSQL (TestDb): fences on work locations, the PUNCH_LOCATION policy kind, an
//! employee's own location policy, location groups and the effective policy with its scope. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod sheet_world;

use access::Principal;
use attendance::policies::TimePolicyKind;
use attendance::policies::manage::{self, TimePolicy, TimePolicyInput};
use attendance::punch_location::groups::{self, PunchLocationGroupInput};
use attendance::punch_location::overrides::{self, PunchPolicyOverrideInput, PunchPolicySource};
use attendance::punch_location::{PunchChannel, PunchLocationMode, PunchLocationRules, PunchSide};
use audit::RequestMeta;
use kernel::{AppError, ErrorCode};
use people::fences::{self, WorkLocationFenceInput};
use people::work_locations::{self, WorkLocation, WorkLocationInput, WorkLocationStatus};
use uuid::Uuid;

use sheet_world::*;

fn codes(error: &AppError) -> (ErrorCode, Vec<(&str, &str)>) {
    let details = error
        .details
        .iter()
        .map(|p| (p.field.as_str(), p.code.as_str()))
        .collect();
    (error.code, details)
}

fn people_ctx<'a>(w: &'a World, caller: &'a access::Caller<'a>) -> people::Ctx<'a> {
    people::Ctx {
        database: w.db.app_user(),
        keyring: None,
        caller,
    }
}

async fn location(w: &World, name: &str) -> WorkLocation {
    let caller = caller(&w.hr);
    work_locations::create(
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
    .unwrap()
}

async fn fence(
    w: &World,
    id: Uuid,
    (latitude, longitude, radius_m): (&str, &str, i32),
    expected_version: i32,
) -> Result<WorkLocation, AppError> {
    let caller = caller(&w.hr);
    fences::set_fence(
        &people_ctx(w, &caller),
        &RequestMeta::default(),
        id,
        &WorkLocationFenceInput {
            latitude: latitude.into(),
            longitude: longitude.into(),
            radius_m,
            expected_version,
        },
    )
    .await
}

fn rules(mode: PunchLocationMode, group: Option<Uuid>) -> PunchLocationRules {
    PunchLocationRules {
        mode,
        channels: vec![PunchChannel::Web],
        location_group_id: group,
        keep_outside_position: true,
    }
}

fn policy_input(name: &str, employees: &[Uuid], rules: PunchLocationRules) -> TimePolicyInput {
    TimePolicyInput {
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
    }
}

async fn create(w: &World, input: &TimePolicyInput) -> Result<TimePolicy, AppError> {
    manage::create(&w.module, &caller(&w.owner), &RequestMeta::default(), input).await
}

async fn list(w: &World) -> Vec<TimePolicy> {
    manage::list(&w.module, &caller(&w.hr), TimePolicyKind::PunchLocation)
        .await
        .unwrap()
        .items
}

async fn effective(
    w: &World,
    who: &Principal,
    employee: Uuid,
) -> Result<overrides::EffectivePunchPolicy, AppError> {
    overrides::effective(&w.module, &caller(who), employee).await
}

async fn set_own(
    w: &World,
    employee: Uuid,
    policy_id: Uuid,
    expected_version: Option<i32>,
) -> Result<overrides::EffectivePunchPolicy, AppError> {
    let input = PunchPolicyOverrideInput {
        policy_id,
        expected_version,
    };
    overrides::set(
        &w.module,
        &caller(&w.owner),
        &RequestMeta::default(),
        employee,
        &input,
    )
    .await
}

#[tokio::test]
async fn a_fence_is_checked_versioned_and_audited_without_coordinates() {
    let w = world().await;
    let site = location(&w, "Fenced").await;
    assert_eq!(site.fence, None);
    for (radius, field) in [(49, "radius_m"), (5_001, "radius_m")] {
        let refused = fence(&w, site.id, ("24.7136", "46.6753", radius), site.version)
            .await
            .unwrap_err();
        assert_eq!(
            codes(&refused),
            (ErrorCode::ValidationFailed, vec![(field, "OUT_OF_RANGE")])
        );
    }
    let half = fence(&w, site.id, ("24.7136", "", 150), site.version)
        .await
        .unwrap_err();
    assert_eq!(
        codes(&half),
        (
            ErrorCode::ValidationFailed,
            vec![("longitude", "INVALID_VALUE")]
        )
    );

    let fenced = fence(&w, site.id, ("24.7136", "46.6753", 150), site.version)
        .await
        .unwrap();
    let shown = fenced.fence.clone().unwrap();
    assert_eq!(
        (
            shown.latitude.as_str(),
            shown.longitude.as_str(),
            shown.radius_m
        ),
        ("24.713600", "46.675300", 150)
    );
    assert_eq!(fenced.version, site.version + 1);
    // The same fence again changes nothing; an old version is refused.
    let again = fence(&w, site.id, ("24.713600", "46.675300", 150), fenced.version)
        .await
        .unwrap();
    assert_eq!(again.version, fenced.version);
    let stale = fence(&w, site.id, ("24.7", "46.7", 200), site.version)
        .await
        .unwrap_err();
    assert_eq!(
        codes(&stale),
        (
            ErrorCode::Conflict,
            vec![("expected_version", "STALE_VERSION")]
        )
    );
    // The database refuses a fence with a missing part whatever the application sends.
    let half_row = count(
        &w,
        "SELECT count(*) FROM work_locations WHERE tenant_id = $1 \
           AND num_nonnulls(latitude, longitude, fence_radius_m) NOT IN (0, 3)",
    )
    .await;
    assert_eq!(half_row, 0);

    let caller = caller(&w.hr);
    let cleared = fences::clear_fence(
        &people_ctx(&w, &caller),
        &RequestMeta::default(),
        site.id,
        again.version,
    )
    .await
    .unwrap();
    assert_eq!(cleared.fence, None);
    assert_eq!(cleared.version, again.version + 1);

    // Audit events of fences name whether a fence is set and its radius, never a coordinate.
    let events = count(
        &w,
        "SELECT count(*) FROM audit_events WHERE tenant_id = $1 \
           AND action IN ('people.work_location.set_fence', 'people.work_location.clear_fence')",
    )
    .await;
    assert_eq!(events, 2);
    let with_coordinates = count(
        &w,
        "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action LIKE 'people.work_location.%' \
           AND (coalesce(after_data::text, '') ~ '(latitude|longitude|24\\.71|46\\.67)' \
             OR coalesce(before_data::text, '') ~ '(latitude|longitude|24\\.71|46\\.67)')",
    )
    .await;
    assert_eq!(with_coordinates, 0);
}

#[tokio::test]
async fn an_archived_location_never_matches() {
    let w = world().await;
    let site = location(&w, "Archived").await;
    let fenced = fence(&w, site.id, ("24.7", "46.7", 150), site.version)
        .await
        .unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    assert_eq!(
        fences::fenced_locations(&mut tx, None).await.unwrap().len(),
        1
    );
    tx.commit().await.unwrap();
    let caller = caller(&w.hr);
    work_locations::update(
        &people_ctx(&w, &caller),
        &RequestMeta::default(),
        site.id,
        &WorkLocationInput {
            code: fenced.code.clone(),
            name_ar: fenced.name_ar.clone(),
            name_en: fenced.name_en.clone(),
            city: None,
            status: WorkLocationStatus::Archived,
            area_id: None,
            time_zone: None,
        },
        &people::service_dates::NothingFollows,
    )
    .await
    .unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    assert!(
        fences::fenced_locations(&mut tx, None)
            .await
            .unwrap()
            .is_empty()
    );
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn the_default_is_blocked_and_an_override_beats_the_order() {
    let w = world().await;
    // Before anything is written: the built-in policy, nobody punches himself.
    let before = effective(&w, &w.hr, w.staff_employee).await.unwrap();
    assert_eq!(before.source, PunchPolicySource::BuiltIn);
    assert_eq!(before.mode, PunchLocationMode::Blocked);
    assert!(before.locations.is_empty());

    let default = list(&w).await;
    assert_eq!(default.len(), 1);
    assert_eq!(
        default[0].punch_location.as_ref().unwrap().mode,
        PunchLocationMode::Blocked
    );
    assert!(default[0].is_default);

    // A new location policy goes above the catch-all default, which stays last.
    let anywhere = create(
        &w,
        &policy_input(
            "Anywhere",
            &[w.staff_employee],
            rules(PunchLocationMode::Anywhere, None),
        ),
    )
    .await
    .unwrap();
    let ordered: Vec<Uuid> = list(&w).await.iter().map(|policy| policy.id).collect();
    assert_eq!(ordered, [anywhere.id, default[0].id]);
    let by_order = effective(&w, &w.hr, w.staff_employee).await.unwrap();
    assert_eq!(
        (by_order.source, by_order.mode),
        (PunchPolicySource::Order, PunchLocationMode::Anywhere)
    );
    let other = effective(&w, &w.hr, w.unit_employee).await.unwrap();
    assert_eq!(other.mode, PunchLocationMode::Blocked);

    // His own policy wins over the order.
    let own = set_own(&w, w.staff_employee, default[0].id, None)
        .await
        .unwrap();
    assert_eq!(
        (own.source, own.mode),
        (PunchPolicySource::Override, PunchLocationMode::Blocked)
    );
    assert_eq!(own.override_version, Some(1));
    let stale = set_own(&w, w.staff_employee, anywhere.id, None)
        .await
        .unwrap_err();
    assert_eq!(
        codes(&stale),
        (
            ErrorCode::Conflict,
            vec![("expected_version", "STALE_VERSION")]
        )
    );
    let not_location = manage::list(&w.module, &caller(&w.hr), TimePolicyKind::Excuse)
        .await
        .unwrap()
        .items[0]
        .id;
    let wrong = set_own(&w, w.staff_employee, not_location, Some(1))
        .await
        .unwrap_err();
    assert_eq!(
        codes(&wrong),
        (
            ErrorCode::ValidationFailed,
            vec![("policy_id", "UNKNOWN_ID")]
        )
    );
    // The list counts him under his own policy.
    let counts: Vec<(Uuid, i64)> = list(&w)
        .await
        .iter()
        .map(|p| (p.id, p.employee_count))
        .collect();
    assert_eq!(
        counts.iter().find(|(id, _)| *id == anywhere.id).unwrap().1,
        0
    );

    // A policy somebody has as his own is not deleted; nor is the default one.
    set_own(&w, w.unit_employee, anywhere.id, None)
        .await
        .unwrap();
    let policies = list(&w).await;
    let held = policies.iter().find(|p| p.id == anywhere.id).unwrap();
    let in_use = manage::delete(
        &w.module,
        &caller(&w.owner),
        &RequestMeta::default(),
        held.id,
        held.version,
    )
    .await
    .unwrap_err();
    assert_eq!(
        codes(&in_use),
        (ErrorCode::Conflict, vec![("id", "IN_USE")])
    );
    let fallback = policies.iter().find(|p| p.id == default[0].id).unwrap();
    let is_default = manage::delete(
        &w.module,
        &caller(&w.owner),
        &RequestMeta::default(),
        fallback.id,
        fallback.version,
    )
    .await
    .unwrap_err();
    assert_eq!(
        codes(&is_default),
        (ErrorCode::Conflict, vec![("id", "IS_DEFAULT")])
    );

    // Removing it returns him to the order.
    let back = overrides::clear(
        &w.module,
        &caller(&w.owner),
        &RequestMeta::default(),
        w.staff_employee,
        1,
    )
    .await
    .unwrap();
    assert_eq!(
        (back.source, back.mode, back.override_version),
        (PunchPolicySource::Order, PunchLocationMode::Anywhere, None)
    );
    let gone = overrides::clear(
        &w.module,
        &caller(&w.owner),
        &RequestMeta::default(),
        w.staff_employee,
        1,
    )
    .await
    .unwrap_err();
    assert_eq!(gone.code, ErrorCode::NotFound);
    // Ids only in the audit of an override.
    let events = count(
        &w,
        "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action LIKE 'time.punch_policy_override.%'",
    )
    .await;
    assert_eq!(events, 3);
}

#[tokio::test]
async fn a_location_group_feeds_its_policy_and_stays_while_named() {
    let w = world().await;
    let (gate, yard) = (location(&w, "Gate").await, location(&w, "Yard").await);
    fence(&w, gate.id, ("24.7", "46.7", 150), gate.version)
        .await
        .unwrap();
    fence(&w, yard.id, ("24.71", "46.7", 300), yard.version)
        .await
        .unwrap();
    let input = PunchLocationGroupInput {
        name_ar: "البوابة والساحة".into(),
        name_en: "Gate and yard".into(),
        separate_in_out: true,
        location_ids: Vec::new(),
        check_in_location_ids: vec![gate.id],
        check_out_location_ids: vec![gate.id, yard.id],
        expected_version: None,
    };
    let group = groups::create(
        &w.module,
        &caller(&w.owner),
        &RequestMeta::default(),
        &input,
    )
    .await
    .unwrap();
    assert_eq!(group.check_out_location_ids.len(), 2);
    let twice = groups::create(
        &w.module,
        &caller(&w.owner),
        &RequestMeta::default(),
        &input,
    )
    .await
    .unwrap_err();
    assert_eq!(
        codes(&twice),
        (ErrorCode::Conflict, vec![("name_ar", "NAME_TAKEN")])
    );
    let mut stranger = input.clone();
    stranger.name_ar = "غريب".into();
    stranger.name_en = "Stranger".into();
    stranger.check_in_location_ids = vec![Uuid::now_v7()];
    let unknown = groups::create(
        &w.module,
        &caller(&w.owner),
        &RequestMeta::default(),
        &stranger,
    )
    .await
    .unwrap_err();
    assert_eq!(
        codes(&unknown),
        (
            ErrorCode::ValidationFailed,
            vec![("check_in_location_ids", "UNKNOWN_ID")]
        )
    );

    let missing = create(
        &w,
        &policy_input(
            "Nowhere",
            &[w.staff_employee],
            rules(PunchLocationMode::LocationGroup, Some(Uuid::now_v7())),
        ),
    )
    .await
    .unwrap_err();
    assert_eq!(
        codes(&missing),
        (
            ErrorCode::ValidationFailed,
            vec![("punch_location.location_group_id", "UNKNOWN_ID")]
        )
    );
    create(
        &w,
        &policy_input(
            "Gate",
            &[w.staff_employee],
            rules(PunchLocationMode::LocationGroup, Some(group.id)),
        ),
    )
    .await
    .unwrap();
    let mine = effective(&w, &w.hr, w.staff_employee).await.unwrap();
    assert_eq!(mine.location_group_id, Some(group.id));
    let mut places: Vec<(Uuid, PunchSide)> =
        mine.locations.iter().map(|l| (l.id, l.side)).collect();
    places.sort_by_key(|(id, side)| (*id, side.db_value()));
    let mut expected = vec![
        (gate.id, PunchSide::In),
        (gate.id, PunchSide::Out),
        (yard.id, PunchSide::Out),
    ];
    expected.sort_by_key(|(id, side)| (*id, side.db_value()));
    assert_eq!(places, expected);

    let named = groups::get(&w.module, &caller(&w.hr), group.id)
        .await
        .unwrap();
    assert_eq!(named.policy_count, 1);
    let in_use = groups::delete(
        &w.module,
        &caller(&w.owner),
        &RequestMeta::default(),
        group.id,
        named.version,
    )
    .await
    .unwrap_err();
    assert_eq!(
        codes(&in_use),
        (ErrorCode::Conflict, vec![("id", "IN_USE")])
    );
    // Reading groups needs a company-wide attendance read; changing them `time.shift.manage`.
    assert_eq!(
        groups::list(&w.module, &caller(&w.staff))
            .await
            .unwrap_err()
            .code,
        ErrorCode::Forbidden
    );
    let denied = groups::create(
        &w.module,
        &caller(&w.manager),
        &RequestMeta::default(),
        &stranger,
    )
    .await
    .unwrap_err();
    assert_eq!(denied.code, ErrorCode::Forbidden);
}

#[tokio::test]
async fn the_effective_policy_of_someone_out_of_reach_does_not_exist() {
    let w = world().await;
    // His own: yes. Somebody without a manager, for the employee and for a manager: 404, like an unknown id.
    assert!(effective(&w, &w.staff, w.staff_employee).await.is_ok());
    for who in [&w.staff, &w.manager] {
        let hidden = effective(&w, who, w.unit_employee).await.unwrap_err();
        assert_eq!(hidden.code, ErrorCode::NotFound);
        assert_eq!(
            effective(&w, who, Uuid::now_v7()).await.unwrap_err().code,
            ErrorCode::NotFound
        );
    }
    // Setting somebody's own policy is HR's (company-wide `time.shift.manage`).
    let default = list(&w).await[0].id;
    let input = PunchPolicyOverrideInput {
        policy_id: default,
        expected_version: None,
    };
    let refused = overrides::set(
        &w.module,
        &caller(&w.manager),
        &RequestMeta::default(),
        w.staff_employee,
        &input,
    )
    .await
    .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
}

#[tokio::test]
async fn exactly_one_location_policy_is_the_default_and_takes_whoever_no_policy_covers() {
    let w = world().await;
    let seeded = list(&w).await.remove(0);
    assert!(
        seeded.is_default,
        "the seeded BLOCKED policy is the default"
    );
    let mut field = policy_input(
        "Field",
        &[w.staff_employee],
        rules(PunchLocationMode::Anywhere, None),
    );
    field.is_default = Some(true);
    let field = create(&w, &field).await.unwrap();
    let marked: Vec<(Uuid, bool)> = list(&w)
        .await
        .iter()
        .map(|p| (p.id, p.is_default))
        .collect();
    assert!(marked.contains(&(field.id, true)));
    assert!(marked.contains(&(seeded.id, false)));
    let defaults = count(
        &w,
        "SELECT count(*) FROM time_policies WHERE tenant_id = $1 AND kind = 'PUNCH_LOCATION' AND is_default",
    )
    .await;
    assert_eq!(defaults, 1);

    // The seeded policy no longer covers everybody: whoever no policy covers gets the default.
    let seeded = list(&w)
        .await
        .into_iter()
        .find(|p| p.id == seeded.id)
        .unwrap();
    let mut narrowed = policy_input(
        "Default",
        &[w.staff_employee],
        rules(PunchLocationMode::Blocked, None),
    );
    narrowed.expected_version = Some(seeded.version);
    manage::update(
        &w.module,
        &caller(&w.owner),
        &RequestMeta::default(),
        seeded.id,
        &narrowed,
    )
    .await
    .unwrap();
    let nobody_covers = effective(&w, &w.hr, w.unit_employee).await.unwrap();
    assert_eq!(
        (
            nobody_covers.source,
            nobody_covers.mode,
            nobody_covers.policy.map(|p| p.id)
        ),
        (
            PunchPolicySource::Default,
            PunchLocationMode::Anywhere,
            Some(field.id)
        )
    );
    // His own policy beats the default.
    let own = set_own(&w, w.unit_employee, seeded.id, None).await.unwrap();
    assert_eq!(
        (own.source, own.mode),
        (PunchPolicySource::Override, PunchLocationMode::Blocked)
    );

    // The default is not unmarked nor deleted; another one is marked instead.
    let field = list(&w)
        .await
        .into_iter()
        .find(|p| p.id == field.id)
        .unwrap();
    let mut unmark = policy_input(
        "Field",
        &[w.staff_employee],
        rules(PunchLocationMode::Anywhere, None),
    );
    unmark.is_default = Some(false);
    unmark.expected_version = Some(field.version);
    let refused = manage::update(
        &w.module,
        &caller(&w.owner),
        &RequestMeta::default(),
        field.id,
        &unmark,
    )
    .await
    .unwrap_err();
    assert_eq!(
        codes(&refused),
        (
            ErrorCode::Conflict,
            vec![("is_default", "DEFAULT_REQUIRED")]
        )
    );
    let deleted = manage::delete(
        &w.module,
        &caller(&w.owner),
        &RequestMeta::default(),
        field.id,
        field.version,
    )
    .await
    .unwrap_err();
    assert_eq!(
        codes(&deleted),
        (ErrorCode::Conflict, vec![("id", "IS_DEFAULT")])
    );
    // Only a location policy can be the default.
    let mut excuse = policy_input("Excuse", &[], rules(PunchLocationMode::Blocked, None));
    excuse.kind = TimePolicyKind::Excuse;
    excuse.punch_location = None;
    excuse.excuse = Some(attendance::policies::ExcuseRules::builtin());
    excuse.is_default = Some(true);
    let wrong = create(&w, &excuse).await.unwrap_err();
    assert_eq!(
        codes(&wrong),
        (
            ErrorCode::ValidationFailed,
            vec![("is_default", "NOT_FOR_KIND")]
        )
    );
}
