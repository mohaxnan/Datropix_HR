//! The five modes of a location policy, table-driven (card T-0242 §2), and the distance of the `geo` crate.

use super::*;

const A: u128 = 0xA;
const B: u128 = 0xB;

fn point(latitude_e6: i32, longitude_e6: i32) -> GeoPoint {
    GeoPoint::from_e6(latitude_e6, longitude_e6).unwrap()
}

fn fence(id: u128, centre: GeoPoint, radius_m: i32) -> FencedLocation {
    FencedLocation {
        id: Uuid::from_u128(id),
        name_ar: format!("موقع {id}"),
        name_en: format!("Location {id}"),
        centre,
        radius_m,
    }
}

/// Fence A at 24.7 N 46.7 E and fence B 0.01° (about 1.1 km) north of it, both 150 m.
fn company() -> Vec<FencedLocation> {
    vec![
        fence(A, point(24_700_000, 46_700_000), 150),
        fence(B, point(24_710_000, 46_700_000), 150),
    ]
}

/// 56 m north of A's centre.
const AT_A: (i32, i32) = (24_700_500, 46_700_000);
/// At B's centre.
const AT_B: (i32, i32) = (24_710_000, 46_700_000);
/// 3.3 km north of A, 2.2 km north of B.
const FAR: (i32, i32) = (24_730_000, 46_700_000);

fn at((latitude, longitude): (i32, i32)) -> ReportedPosition {
    ReportedPosition {
        point: point(latitude, longitude),
        accuracy_m: 10,
        mocked: false,
    }
}

fn rules(mode: PunchLocationMode) -> PunchLocationRules {
    PunchLocationRules {
        mode,
        channels: vec![PunchChannel::Mobile, PunchChannel::Web],
        location_group_id: (mode == PunchLocationMode::LocationGroup).then(|| Uuid::from_u128(7)),
        keep_outside_position: true,
    }
}

fn every(sides: &[(u128, PunchSide)]) -> Places {
    let all = company();
    Places {
        no_place_today: false,
        allowed: sides
            .iter()
            .map(|(id, side)| {
                let fence = all
                    .iter()
                    .find(|f| f.id == Uuid::from_u128(*id))
                    .unwrap()
                    .clone();
                (fence, *side)
            })
            .collect(),
        all,
    }
}

fn inside(id: u128, distance: i32, flags: Vec<PunchFlag>) -> Decision {
    Decision::Accepted {
        verdict: LocationVerdict::Inside,
        work_location_id: Some(Uuid::from_u128(id)),
        distance_m: Some(distance),
        keep_position: !flags.is_empty(),
        flags,
    }
}

fn outside(nearest: Option<(u128, i32)>) -> Decision {
    Decision::Refused {
        refusal: PunchRefusal::OutsideFence,
        nearest: nearest.map(|(id, distance_m)| Nearest {
            work_location_id: Uuid::from_u128(id),
            distance_m,
        }),
    }
}

fn refused(refusal: PunchRefusal) -> Decision {
    Decision::Refused {
        refusal,
        nearest: None,
    }
}

#[test]
fn distance_is_the_great_circle_of_the_geo_crate_in_whole_metres() {
    let centre = point(24_700_000, 46_700_000);
    // 0.001° of latitude: 111.195 m on the mean earth radius; 0.001° of longitude at 24.7° N: 101.02 m.
    assert_eq!(distance_m(centre, point(24_701_000, 46_700_000)), 111);
    assert_eq!(distance_m(centre, point(24_700_000, 46_701_000)), 101);
    assert_eq!(distance_m(centre, centre), 0);
    assert_eq!(distance_m(point(24_701_000, 46_700_000), centre), 111);
}

#[test]
fn a_punch_exactly_on_the_radius_is_inside() {
    let place = |radius_m| Places {
        no_place_today: false,
        allowed: vec![(
            fence(A, point(24_701_000, 46_700_000), radius_m),
            PunchSide::Both,
        )],
        all: Vec::new(),
    };
    let here = at((24_700_000, 46_700_000));
    let rules = rules(PunchLocationMode::AnyCompanyLocation);
    let decide_with = |radius_m| {
        decide(
            &rules,
            PunchChannel::Web,
            PunchDirection::In,
            Some(&here),
            &place(radius_m),
            100,
        )
    };
    assert_eq!(decide_with(111), inside(A, 111, Vec::new()));
    assert_eq!(decide_with(110), outside(Some((A, 111))));
}

#[test]
fn each_mode_decides_as_the_card_says() {
    use PunchDirection::{In, Out};
    use PunchLocationMode::*;
    let any = every(&[(A, PunchSide::Both), (B, PunchSide::Both)]);
    let only_b = every(&[(B, PunchSide::Both)]);
    let split = every(&[(A, PunchSide::In), (B, PunchSide::Out)]);
    let one_list = every(&[(A, PunchSide::Both)]);
    let no_place = Places {
        no_place_today: true,
        ..Places::default()
    };
    let no_fence = Places::default();
    let unfenced_place = Places {
        all: company(),
        ..Places::default()
    };
    /// Mode, direction, reported point (millionths), the places, the expected decision.
    type Case<'a> = (
        PunchLocationMode,
        PunchDirection,
        (i32, i32),
        &'a Places,
        Decision,
    );
    let cases: [Case; 17] = [
        (
            Blocked,
            In,
            AT_A,
            &any,
            refused(PunchRefusal::SelfPunchBlocked),
        ),
        (
            AnyCompanyLocation,
            In,
            AT_A,
            &any,
            inside(A, 56, Vec::new()),
        ),
        (
            AnyCompanyLocation,
            Out,
            AT_B,
            &any,
            inside(B, 0, Vec::new()),
        ),
        (AnyCompanyLocation, In, FAR, &any, outside(Some((B, 2_224)))),
        (
            AnyCompanyLocation,
            In,
            AT_A,
            &no_fence,
            refused(PunchRefusal::NoFencedLocation),
        ),
        // SCHEDULE: today's place is B.
        (Schedule, In, AT_B, &only_b, inside(B, 0, Vec::new())),
        (Schedule, In, AT_A, &only_b, outside(Some((B, 1_056)))),
        (
            Schedule,
            Out,
            AT_A,
            &no_place,
            refused(PunchRefusal::NoPlaceToday),
        ),
        (
            Schedule,
            In,
            AT_A,
            &unfenced_place,
            refused(PunchRefusal::NoFencedLocation),
        ),
        // LOCATION_GROUP with separate lists: in at A, out at B.
        (LocationGroup, In, AT_A, &split, inside(A, 56, Vec::new())),
        (LocationGroup, Out, AT_A, &split, outside(Some((B, 1_056)))),
        (LocationGroup, Out, AT_B, &split, inside(B, 0, Vec::new())),
        (LocationGroup, In, AT_B, &split, outside(Some((A, 1_112)))),
        // LOCATION_GROUP with one list: both directions at A.
        (
            LocationGroup,
            Out,
            AT_A,
            &one_list,
            inside(A, 56, Vec::new()),
        ),
        (
            LocationGroup,
            In,
            AT_A,
            &no_fence,
            refused(PunchRefusal::NoFencedLocation),
        ),
        // ANYWHERE: always accepted; outside every fence flagged, with the nearest distance.
        (
            Anywhere,
            In,
            FAR,
            &any,
            Decision::Accepted {
                verdict: LocationVerdict::Outside,
                work_location_id: None,
                distance_m: Some(2_224),
                flags: vec![PunchFlag::OutsideFence],
                keep_position: true,
            },
        ),
        (Anywhere, Out, AT_A, &any, inside(A, 56, Vec::new())),
    ];
    for (mode, direction, position, places, expected) in cases {
        for channel in [PunchChannel::Mobile, PunchChannel::Web] {
            let decided = decide(
                &rules(mode),
                channel,
                direction,
                Some(&at(position)),
                places,
                100,
            );
            assert_eq!(
                decided, expected,
                "{mode:?} {direction:?} {channel:?} {position:?}"
            );
        }
    }
}

#[test]
fn anywhere_without_any_fence_is_outside_without_a_distance() {
    let decided = decide(
        &rules(PunchLocationMode::Anywhere),
        PunchChannel::Web,
        PunchDirection::In,
        Some(&at(FAR)),
        &Places::default(),
        100,
    );
    assert_eq!(
        decided,
        Decision::Accepted {
            verdict: LocationVerdict::Outside,
            work_location_id: None,
            distance_m: None,
            flags: vec![PunchFlag::OutsideFence],
            keep_position: true,
        }
    );
}

#[test]
fn the_channel_and_the_position_are_checked_before_the_place() {
    let mut phone_only = rules(PunchLocationMode::Anywhere);
    phone_only.channels = vec![PunchChannel::Mobile];
    let any = every(&[(A, PunchSide::Both)]);
    let here = at(AT_A);
    assert_eq!(
        decide(
            &phone_only,
            PunchChannel::Web,
            PunchDirection::In,
            Some(&here),
            &any,
            100
        ),
        refused(PunchRefusal::ChannelNotAllowed)
    );
    for mode in [
        PunchLocationMode::Anywhere,
        PunchLocationMode::AnyCompanyLocation,
        PunchLocationMode::Schedule,
        PunchLocationMode::LocationGroup,
    ] {
        assert_eq!(
            decide(
                &rules(mode),
                PunchChannel::Mobile,
                PunchDirection::In,
                None,
                &any,
                100
            ),
            refused(PunchRefusal::PositionRequired),
            "{mode:?}"
        );
    }
    // BLOCKED wins over every other check, also without a position.
    assert_eq!(
        decide(
            &rules(PunchLocationMode::Blocked),
            PunchChannel::Web,
            PunchDirection::In,
            None,
            &any,
            100
        ),
        refused(PunchRefusal::SelfPunchBlocked)
    );
}

#[test]
fn a_poor_or_mocked_position_is_refused_where_the_place_matters_and_flagged_anywhere() {
    let any = every(&[(A, PunchSide::Both)]);
    let blurred = ReportedPosition {
        accuracy_m: 101,
        ..at(AT_A)
    };
    let mocked = ReportedPosition {
        mocked: true,
        ..at(AT_A)
    };
    let restricted = rules(PunchLocationMode::AnyCompanyLocation);
    let decide_at = |rules: &PunchLocationRules, position: &ReportedPosition| {
        decide(
            rules,
            PunchChannel::Mobile,
            PunchDirection::In,
            Some(position),
            &any,
            100,
        )
    };
    assert_eq!(
        decide_at(&restricted, &blurred),
        refused(PunchRefusal::LowAccuracy)
    );
    assert_eq!(
        decide_at(&restricted, &mocked),
        refused(PunchRefusal::MockedPosition)
    );
    // Accuracy equal to the gate passes.
    let edge = ReportedPosition {
        accuracy_m: 100,
        ..at(AT_A)
    };
    assert_eq!(decide_at(&restricted, &edge), inside(A, 56, Vec::new()));
    let anywhere = rules(PunchLocationMode::Anywhere);
    assert_eq!(
        decide_at(&anywhere, &blurred),
        inside(A, 56, vec![PunchFlag::LowAccuracy])
    );
    assert_eq!(
        decide_at(&anywhere, &mocked),
        inside(A, 56, vec![PunchFlag::MockedPosition])
    );
}

fn problems(rules: &PunchLocationRules) -> Vec<(String, String)> {
    let mut problems = Vec::new();
    check_punch_location(rules, &mut problems);
    problems.into_iter().map(|p| (p.field, p.code)).collect()
}

#[test]
fn the_rules_name_a_group_only_with_location_group_and_at_least_one_channel() {
    assert!(problems(&PunchLocationRules::builtin()).is_empty());
    assert!(problems(&rules(PunchLocationMode::LocationGroup)).is_empty());
    let mut no_group = rules(PunchLocationMode::LocationGroup);
    no_group.location_group_id = None;
    assert_eq!(
        problems(&no_group),
        [(
            "punch_location.location_group_id".to_owned(),
            "REQUIRED".to_owned()
        )]
    );
    let mut stray_group = rules(PunchLocationMode::Anywhere);
    stray_group.location_group_id = Some(Uuid::from_u128(1));
    stray_group.channels = Vec::new();
    assert_eq!(
        problems(&stray_group),
        [
            (
                "punch_location.channels".to_owned(),
                "INVALID_VALUE".to_owned()
            ),
            (
                "punch_location.location_group_id".to_owned(),
                "NOT_FOR_MODE".to_owned()
            ),
        ]
    );
    let mut twice = rules(PunchLocationMode::Schedule);
    twice.channels = vec![PunchChannel::Web, PunchChannel::Web];
    assert_eq!(
        problems(&twice),
        [(
            "punch_location.channels".to_owned(),
            "INVALID_VALUE".to_owned()
        )]
    );
    // BLOCKED may keep no channel.
    let mut blocked = PunchLocationRules::builtin();
    blocked.channels = Vec::new();
    assert!(problems(&blocked).is_empty());
}

#[test]
fn the_wire_text_of_modes_channels_and_sides() {
    let stored = serde_json::to_value(rules(PunchLocationMode::AnyCompanyLocation)).unwrap();
    assert_eq!(stored["mode"], "ANY_COMPANY_LOCATION");
    assert_eq!(stored["channels"], serde_json::json!(["MOBILE", "WEB"]));
    assert_eq!(stored["location_group_id"], serde_json::Value::Null);
    let back: PunchLocationRules = serde_json::from_value(stored).unwrap();
    assert_eq!(back, rules(PunchLocationMode::AnyCompanyLocation));
    for side in [PunchSide::In, PunchSide::Out, PunchSide::Both] {
        assert_eq!(serde_json::to_value(side).unwrap(), side.db_value());
        assert_eq!(PunchSide::from_db(side.db_value()), Some(side));
    }
    assert_eq!(
        serde_json::to_value(PunchRefusal::NoFencedLocation).unwrap(),
        "NO_FENCED_LOCATION"
    );
}
