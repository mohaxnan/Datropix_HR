//! T-0237 against a real PostgreSQL (TestDb): where a new attendance policy goes. One that names people goes
//! directly above a last policy for everybody and applies to them at once; the conflict preview places the draft
//! where a save puts it; a change never moves a policy. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod sheet_world;

use attendance::policies::manage::{self, TimePolicy, TimePolicyInput, TimePolicyOrderInput};
use attendance::policies::{
    ExcuseRules, OvertimeMoney, OvertimeRate, OvertimeRules, PunchCorrectionRules, TimePolicyKind,
};
use attendance::punch_location::overrides;
use attendance::punch_location::{PunchChannel, PunchLocationMode, PunchLocationRules};
use audit::RequestMeta;
use uuid::Uuid;

use sheet_world::*;

const KINDS: [TimePolicyKind; 4] = [
    TimePolicyKind::Overtime,
    TimePolicyKind::Excuse,
    TimePolicyKind::PunchCorrection,
    TimePolicyKind::PunchLocation,
];

/// A policy of `kind` for the listed employees, or for everybody when none is listed.
fn input(kind: TimePolicyKind, name: &str, employees: &[Uuid]) -> TimePolicyInput {
    TimePolicyInput {
        kind,
        name: name.into(),
        applies_to_all: employees.is_empty(),
        org_unit_ids: Vec::new(),
        employee_ids: employees.to_vec(),
        group_ids: Vec::new(),
        overtime: (kind == TimePolicyKind::Overtime).then(OvertimeRules::builtin),
        excuse: (kind == TimePolicyKind::Excuse).then(ExcuseRules::builtin),
        punch_correction: (kind == TimePolicyKind::PunchCorrection)
            .then(PunchCorrectionRules::default),
        punch_location: (kind == TimePolicyKind::PunchLocation).then(|| PunchLocationRules {
            mode: PunchLocationMode::Anywhere,
            channels: vec![PunchChannel::Web],
            location_group_id: None,
            keep_outside_position: false,
        }),
        is_default: None,
        expected_version: None,
    }
}

async fn create(w: &World, input: &TimePolicyInput) -> TimePolicy {
    manage::create(&w.module, &caller(&w.owner), &RequestMeta::default(), input)
        .await
        .unwrap()
}

async fn list(w: &World, kind: TimePolicyKind) -> manage::TimePolicyList {
    manage::list(&w.module, &caller(&w.hr), kind).await.unwrap()
}

/// The policies of the kind in list order: (id, position, version, employees it wins for).
async fn standing(w: &World, kind: TimePolicyKind) -> Vec<(Uuid, i32, i32, i64)> {
    list(w, kind)
        .await
        .items
        .iter()
        .map(|p| (p.id, p.position, p.version, p.employee_count))
        .collect()
}

async fn ids(w: &World, kind: TimePolicyKind) -> Vec<Uuid> {
    standing(w, kind).await.iter().map(|row| row.0).collect()
}

/// The policy of the kind that applies to `employee` today.
async fn winner(w: &World, kind: TimePolicyKind, employee: Uuid) -> Option<Uuid> {
    if kind == TimePolicyKind::PunchLocation {
        return overrides::effective(&w.module, &caller(&w.hr), employee)
            .await
            .unwrap()
            .policy
            .map(|policy| policy.id);
    }
    let found = manage::effective(&w.module, &caller(&w.hr), employee)
        .await
        .unwrap();
    match kind {
        TimePolicyKind::Overtime => found.overtime.and_then(|policy| policy.policy_id),
        TimePolicyKind::Excuse => found.excuse.and_then(|policy| policy.policy_id),
        _ => found.punch_correction.and_then(|policy| policy.policy_id),
    }
}

/// What the report would say if `draft` were saved as a new policy: (employee, winner, the others), the policy
/// that is not saved yet written as `saved_as`.
async fn preview(
    w: &World,
    draft: &TimePolicyInput,
    saved_as: Uuid,
) -> Vec<(Uuid, Uuid, Vec<Uuid>)> {
    let found = manage::conflicts_preview(&w.module, &caller(&w.owner), None, draft)
        .await
        .unwrap();
    assert!(!found.hidden);
    let named = |id: Uuid| if id.is_nil() { saved_as } else { id };
    found
        .items
        .iter()
        .map(|conflict| {
            (
                conflict.employee_id,
                named(conflict.winner_policy_id),
                conflict
                    .other_policy_ids
                    .iter()
                    .map(|id| named(*id))
                    .collect(),
            )
        })
        .collect()
}

/// The report of the saved list, in the shape of [`preview`].
async fn reported(w: &World, kind: TimePolicyKind) -> Vec<(Uuid, Uuid, Vec<Uuid>)> {
    list(w, kind)
        .await
        .conflicts
        .items
        .iter()
        .map(|conflict| {
            (
                conflict.employee_id,
                conflict.winner_policy_id,
                conflict.other_policy_ids.clone(),
            )
        })
        .collect()
}

/// Saves `draft` as a new policy and checks that the preview asked just before said what the saved list says:
/// the draft was placed where the save put it.
async fn create_as_previewed(w: &World, draft: &TimePolicyInput) -> TimePolicy {
    let asked = manage::conflicts_preview(&w.module, &caller(&w.owner), None, draft)
        .await
        .unwrap();
    let created = create(w, draft).await;
    let named = |id: Uuid| if id.is_nil() { created.id } else { id };
    let expected: Vec<(Uuid, Uuid, Vec<Uuid>)> = asked
        .items
        .iter()
        .map(|c| {
            (
                c.employee_id,
                named(c.winner_policy_id),
                c.other_policy_ids.iter().map(|id| named(*id)).collect(),
            )
        })
        .collect();
    assert_eq!(reported(w, draft.kind).await, expected, "{}", draft.name);
    created
}

/// The position the audit entry of the creation holds.
async fn audited_position(w: &World, id: Uuid) -> Vec<i32> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let found = sqlx::query_scalar(
        "SELECT (after_data ->> 'position')::int FROM audit_events \
         WHERE tenant_id = $1 AND action = 'time.policy.create' AND entity_id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(id)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    found
}

#[tokio::test]
async fn a_new_policy_that_names_people_goes_above_the_one_for_everybody_and_applies_at_once() {
    let w = world().await;
    for kind in KINDS {
        // The default policy, for everybody: 6 active employees.
        let first = standing(&w, kind).await;
        assert_eq!(first.len(), 1, "{kind:?}");
        let (default, default_version) = (first[0].0, first[0].2);
        assert_eq!((first[0].1, first[0].3), (1, 6), "{kind:?}");

        // A policy for one employee takes the default's place; the default moves one down, once.
        let draft = input(kind, "Named", &[w.staff_employee]);
        assert!(
            preview(&w, &draft, Uuid::nil()).await.is_empty(),
            "{kind:?}"
        );
        let named = create_as_previewed(&w, &draft).await;
        assert_eq!((named.position, named.employee_count), (1, 1), "{kind:?}");
        assert_eq!(
            standing(&w, kind).await,
            [
                (named.id, 1, named.version, 1),
                (default, 2, default_version + 1, 5)
            ],
            "{kind:?}"
        );
        assert_eq!(audited_position(&w, named.id).await, [1], "{kind:?}");
        // It applies to him at once; everybody else keeps the policy for everybody.
        assert_eq!(
            winner(&w, kind, w.staff_employee).await,
            Some(named.id),
            "{kind:?}"
        );
        for other in [w.unit_employee, w.manager_employee, w.boss] {
            assert_eq!(winner(&w, kind, other).await, Some(default), "{kind:?}");
        }

        // The next one goes below the first and above the policy for everybody. It names the same employee too:
        // the report says so before the save, and says the same after it.
        let draft = input(kind, "Second", &[w.staff_employee, w.unit_employee]);
        let unsaved = Uuid::from_u128(1);
        assert_eq!(
            preview(&w, &draft, unsaved).await,
            [(w.staff_employee, named.id, vec![unsaved])],
            "{kind:?}"
        );
        let second = create_as_previewed(&w, &draft).await;
        assert_eq!(
            ids(&w, kind).await,
            [named.id, second.id, default],
            "{kind:?}"
        );
        assert_eq!(second.position, 2, "{kind:?}");
        assert_eq!(
            winner(&w, kind, w.staff_employee).await,
            Some(named.id),
            "{kind:?}"
        );
        assert_eq!(
            winner(&w, kind, w.unit_employee).await,
            Some(second.id),
            "{kind:?}"
        );
        assert_eq!(winner(&w, kind, w.boss).await, Some(default), "{kind:?}");

        // A new policy for everybody goes to the bottom and changes nothing for anybody. A location policy keeps
        // its rule (T-0242): above the last one for everybody, so it is the rule for everybody not named above.
        let everybody = create_as_previewed(&w, &input(kind, "Everybody", &[])).await;
        if kind == TimePolicyKind::PunchLocation {
            assert_eq!(
                ids(&w, kind).await,
                [named.id, second.id, everybody.id, default]
            );
            assert_eq!(winner(&w, kind, w.boss).await, Some(everybody.id));
        } else {
            assert_eq!(
                ids(&w, kind).await,
                [named.id, second.id, default, everybody.id],
                "{kind:?}"
            );
            assert_eq!(everybody.position, 4, "{kind:?}");
            assert_eq!(winner(&w, kind, w.boss).await, Some(default), "{kind:?}");
            // The policy for everybody that moved down twice was not touched by this save.
            let now = standing(&w, kind).await;
            assert_eq!((now[2].1, now[2].2), (3, default_version + 2), "{kind:?}");
        }
        assert_eq!(
            winner(&w, kind, w.staff_employee).await,
            Some(named.id),
            "{kind:?}"
        );
        // Positions stay distinct and in list order.
        let positions: Vec<i32> = standing(&w, kind).await.iter().map(|row| row.1).collect();
        assert_eq!(positions, [1, 2, 3, 4], "{kind:?}");
    }
    w.db.drop_database().await;
}

async fn order(w: &World, kind: TimePolicyKind, policy_ids: &[Uuid]) {
    let input = TimePolicyOrderInput {
        kind,
        policy_ids: policy_ids.to_vec(),
    };
    manage::order(
        &w.module,
        &caller(&w.owner),
        &RequestMeta::default(),
        &input,
    )
    .await
    .unwrap();
}

async fn update(w: &World, id: Uuid, mut input: TimePolicyInput) -> TimePolicy {
    input.expected_version = Some(
        manage::get(&w.module, &caller(&w.hr), id)
            .await
            .unwrap()
            .version,
    );
    manage::update(
        &w.module,
        &caller(&w.owner),
        &RequestMeta::default(),
        id,
        &input,
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn without_a_last_policy_for_everybody_a_new_policy_goes_to_the_bottom() {
    let w = world().await;
    for kind in [
        TimePolicyKind::Overtime,
        TimePolicyKind::Excuse,
        TimePolicyKind::PunchCorrection,
    ] {
        // No policy for everybody at all: the default one narrowed to one employee.
        let default = list(&w, kind).await.items.remove(0);
        update(&w, default.id, input(kind, &default.name, &[w.boss])).await;
        let named = create_as_previewed(&w, &input(kind, "Named", &[w.staff_employee])).await;
        assert_eq!(ids(&w, kind).await, [default.id, named.id], "{kind:?}");
        assert_eq!(named.position, 2, "{kind:?}");
        assert_eq!(
            winner(&w, kind, w.staff_employee).await,
            Some(named.id),
            "{kind:?}"
        );
        assert_eq!(winner(&w, kind, w.unit_employee).await, None, "{kind:?}");

        // A policy for everybody that HR put at the top is not the last one: a new policy goes to the bottom,
        // below it, and the report says before the save that it would not apply to the employee it names.
        let everybody = create_as_previewed(&w, &input(kind, "Everybody", &[])).await;
        assert_eq!(everybody.position, 3, "{kind:?}");
        order(&w, kind, &[everybody.id, default.id, named.id]).await;
        let before = standing(&w, kind).await;
        let draft = input(kind, "Late", &[w.unit_employee]);
        let unsaved = Uuid::from_u128(1);
        let would = preview(&w, &draft, unsaved).await;
        assert!(
            would.contains(&(w.unit_employee, everybody.id, vec![unsaved])),
            "{kind:?} {would:?}"
        );
        let late = create_as_previewed(&w, &draft).await;
        assert_eq!(
            ids(&w, kind).await,
            [everybody.id, default.id, named.id, late.id],
            "{kind:?}"
        );
        assert_eq!(late.position, 4, "{kind:?}");
        assert_eq!(
            winner(&w, kind, w.unit_employee).await,
            Some(everybody.id),
            "{kind:?}"
        );
        // Nothing that was stored moved: positions and versions of the three are as before.
        let after = standing(&w, kind).await;
        let fixed = |rows: &[(Uuid, i32, i32, i64)]| -> Vec<(Uuid, i32, i32)> {
            rows.iter().take(3).map(|r| (r.0, r.1, r.2)).collect()
        };
        assert_eq!(fixed(&after), fixed(&before), "{kind:?}");
    }
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_change_of_who_a_policy_covers_never_moves_it() {
    let w = world().await;
    for kind in KINDS {
        let default = list(&w, kind).await.items.remove(0);
        let named = create(&w, &input(kind, "Named", &[w.staff_employee])).await;
        let second = create(&w, &input(kind, "Second", &[w.unit_employee])).await;
        let placed = [named.id, second.id, default.id];
        assert_eq!(ids(&w, kind).await, placed, "{kind:?}");
        let default_version = standing(&w, kind).await[2].2;

        // Named people → everybody: it stays at the top, and from there it is the rule of everybody. The preview
        // says before the save who is named by a policy below it.
        let wide = input(kind, "Named", &[]);
        let would = manage::conflicts_preview(&w.module, &caller(&w.owner), Some(named.id), &wide)
            .await
            .unwrap();
        assert_eq!(would.count, 1, "{kind:?}");
        assert_eq!(would.items[0].employee_id, w.unit_employee, "{kind:?}");
        assert_eq!(would.items[0].winner_policy_id, named.id, "{kind:?}");
        assert_eq!(would.items[0].other_policy_ids, [second.id], "{kind:?}");
        let changed = update(&w, named.id, wide).await;
        assert_eq!(
            (changed.position, changed.version),
            (1, named.version + 1),
            "{kind:?}"
        );
        assert_eq!(ids(&w, kind).await, placed, "{kind:?}");
        assert_eq!(
            winner(&w, kind, w.unit_employee).await,
            Some(named.id),
            "{kind:?}"
        );

        // Everybody → named people again: still in its place.
        let narrow = update(&w, named.id, input(kind, "Named", &[w.staff_employee])).await;
        assert_eq!(narrow.position, 1, "{kind:?}");
        assert_eq!(ids(&w, kind).await, placed, "{kind:?}");
        assert_eq!(
            winner(&w, kind, w.unit_employee).await,
            Some(second.id),
            "{kind:?}"
        );

        // The last policy, for everybody, narrowed to one employee stays last; no other policy was touched.
        let last = update(&w, default.id, input(kind, &default.name, &[w.boss])).await;
        assert_eq!(
            (last.position, last.version),
            (3, default_version + 1),
            "{kind:?}"
        );
        assert_eq!(ids(&w, kind).await, placed, "{kind:?}");
        assert_eq!(standing(&w, kind).await[1].2, second.version, "{kind:?}");
    }
    w.db.drop_database().await;
}

fn double(name: &str, employees: &[Uuid]) -> TimePolicyInput {
    let mut policy = input(TimePolicyKind::Overtime, name, employees);
    policy.overtime = Some(OvertimeRules {
        money: OvertimeMoney {
            enabled: true,
            rate: OvertimeRate::Double,
            multiplier_bp: None,
        },
        ..OvertimeRules::builtin()
    });
    policy
}

/// The overtime premiums (basis points on top of the hourly wage) of the pay month that ends today.
async fn premiums(w: &World, employees: &[Uuid]) -> Vec<i32> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let facts = people::directory::facts_of(&mut tx, Some(employees), None, None)
        .await
        .unwrap();
    let ordered: Vec<_> = employees.iter().map(|id| facts[id].clone()).collect();
    let found = attendance::policies::overtime_premiums(&mut tx, &ordered, w.module.today())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    employees.iter().map(|id| found[id]).collect()
}

#[tokio::test]
async fn a_saved_overtime_policy_for_named_people_pays_its_rate_without_a_move() {
    let w = world().await;
    let people = [w.staff_employee, w.unit_employee];
    // Before: the legal rate (the hourly wage plus half the hourly basic wage) for both.
    let default = list(&w, TimePolicyKind::Overtime).await.items.remove(0);
    assert_eq!(premiums(&w, &people).await, [5_000, 5_000]);
    assert_eq!(
        winner(&w, TimePolicyKind::Overtime, w.staff_employee).await,
        Some(default.id)
    );

    // After the save, with no reordering: double for the employee it names, the legal rate for the other.
    let named = create(&w, &double("Double", &[w.staff_employee])).await;
    assert_eq!(premiums(&w, &people).await, [10_000, 5_000]);
    let found = manage::effective(&w.module, &caller(&w.hr), w.staff_employee)
        .await
        .unwrap()
        .overtime
        .unwrap();
    assert_eq!(
        (found.policy_id, found.rules.multiplier_bp()),
        (Some(named.id), 20_000)
    );
    let other = manage::effective(&w.module, &caller(&w.hr), w.unit_employee)
        .await
        .unwrap()
        .overtime
        .unwrap();
    assert_eq!(
        (other.policy_id, other.rules.multiplier_bp()),
        (Some(default.id), 15_000)
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn saves_at_the_same_time_get_distinct_positions_above_the_policy_for_everybody() {
    let w = world().await;
    let kind = TimePolicyKind::Overtime;
    let first = standing(&w, kind).await;
    let (default, default_version) = (first[0].0, first[0].2);
    let drafts = [
        double("First", &[w.staff_employee]),
        double("Second", &[w.unit_employee]),
        double("Third", &[w.manager_employee]),
        double("Fourth", &[w.boss]),
    ];
    let meta = RequestMeta::default();
    let owner = caller(&w.owner);
    let (a, b, c, d) = tokio::join!(
        manage::create(&w.module, &owner, &meta, &drafts[0]),
        manage::create(&w.module, &owner, &meta, &drafts[1]),
        manage::create(&w.module, &owner, &meta, &drafts[2]),
        manage::create(&w.module, &owner, &meta, &drafts[3]),
    );
    let created = [a.unwrap(), b.unwrap(), c.unwrap(), d.unwrap()];

    // Each one got its own position above the policy for everybody, which moved down once per save and is last.
    let after = standing(&w, kind).await;
    let positions: Vec<i32> = after.iter().map(|row| row.1).collect();
    assert_eq!(positions, [1, 2, 3, 4, 5]);
    assert_eq!(
        (after[4].0, after[4].2, after[4].3),
        (default, default_version + 4, 2)
    );
    let mut saved: Vec<Uuid> = after.iter().take(4).map(|row| row.0).collect();
    let mut expected: Vec<Uuid> = created.iter().map(|policy| policy.id).collect();
    saved.sort();
    expected.sort();
    assert_eq!(saved, expected);
    // Each save answered and audited the position it was given at that moment; a later save never moves it.
    for policy in &created {
        assert_eq!(audited_position(&w, policy.id).await, [policy.position]);
        let now = after.iter().find(|row| row.0 == policy.id).unwrap();
        assert_eq!((now.1, now.2, now.3), (policy.position, policy.version, 1));
    }
    assert_eq!(
        premiums(&w, &[w.staff_employee, w.hr_employee]).await,
        [10_000, 5_000]
    );
    w.db.drop_database().await;
}
