//! T-0237 slice 1 against a real PostgreSQL (TestDb): named attendance policies. The order decides which one an
//! employee gets; overtime requests and punch corrections follow his policy; payroll reads the premium; a rate
//! below the law is refused by the service and by the database. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod sheet_world;

use access::{AccessControl, Caller, DataScope, Grants, GrantsFuture, Permission, Principal};
use attendance::corrections::{self, CorrectionInput};
use attendance::overtime_request::{
    self, OvertimePolicyProblem, OvertimePreviewQuery, OvertimeRequestInput,
};
use attendance::policies::manage::{self, TimePolicy, TimePolicyInput, TimePolicyOrderInput};
use attendance::policies::{
    OvertimeConditions, OvertimeLimits, OvertimeMoney, OvertimeRate, OvertimeRules,
    PunchCorrectionRules, TimePolicyKind,
};
use audit::RequestMeta;
use chrono::{Duration, NaiveDate};
use db::TenantTx;
use kernel::{AppError, CivilDate, ErrorCode, Timestamp};
use serde_json::{Value, json};
use uuid::Uuid;

use sheet_world::*;

fn overtime(name: &str, rules: OvertimeRules) -> TimePolicyInput {
    TimePolicyInput {
        kind: TimePolicyKind::Overtime,
        name: name.into(),
        applies_to_all: true,
        org_unit_ids: Vec::new(),
        employee_ids: Vec::new(),
        group_ids: Vec::new(),
        overtime: Some(rules),
        excuse: None,
        punch_correction: None,
        punch_location: None,
        is_default: None,
        expected_version: None,
    }
}

fn rate(rate: OvertimeRate, multiplier_bp: Option<i32>) -> OvertimeRules {
    OvertimeRules {
        money: OvertimeMoney {
            enabled: true,
            rate,
            multiplier_bp,
        },
        ..OvertimeRules::builtin()
    }
}

async fn create(
    w: &World,
    who: &Principal,
    input: &TimePolicyInput,
) -> Result<TimePolicy, AppError> {
    manage::create(&w.module, &caller(who), &RequestMeta::default(), input).await
}

async fn update(w: &World, id: Uuid, input: &TimePolicyInput) -> Result<TimePolicy, AppError> {
    manage::update(
        &w.module,
        &caller(&w.owner),
        &RequestMeta::default(),
        id,
        input,
    )
    .await
}

async fn order(w: &World, kind: TimePolicyKind, ids: &[Uuid]) -> Vec<Uuid> {
    let input = TimePolicyOrderInput {
        kind,
        policy_ids: ids.to_vec(),
    };
    manage::order(
        &w.module,
        &caller(&w.owner),
        &RequestMeta::default(),
        &input,
    )
    .await
    .unwrap()
    .items
    .iter()
    .map(|policy| policy.id)
    .collect()
}

async fn list(w: &World, kind: TimePolicyKind) -> Vec<TimePolicy> {
    manage::list(&w.module, &caller(&w.hr), kind)
        .await
        .unwrap()
        .items
}

/// The default policy of the kind: the one for everybody, the last one after a new policy that names people.
async fn default_of(w: &World, kind: TimePolicyKind) -> Uuid {
    let policies = list(w, kind).await;
    policies.last().filter(|p| p.applies_to_all).unwrap().id
}

/// The overtime policy that wins for `employee`: (its id, its multiplier).
async fn overtime_of(w: &World, employee: Uuid) -> Option<(Option<Uuid>, i32)> {
    manage::effective(&w.module, &caller(&w.hr), employee)
        .await
        .unwrap()
        .overtime
        .map(|policy| (policy.policy_id, policy.rules.multiplier_bp()))
}

async fn premiums(w: &World, employees: &[Uuid]) -> Vec<i32> {
    premiums_on(w, employees, w.module.today()).await
}

/// The overtime premiums of a pay month whose last day is `on`.
async fn premiums_on(w: &World, employees: &[Uuid], on: NaiveDate) -> Vec<i32> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let facts = people::directory::facts_of(&mut tx, Some(employees), None, None)
        .await
        .unwrap();
    let ordered: Vec<_> = employees.iter().map(|id| facts[id].clone()).collect();
    let found = attendance::policies::overtime_premiums(&mut tx, &ordered, on)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    employees.iter().map(|id| found[id]).collect()
}

fn codes(error: &AppError) -> (ErrorCode, Vec<(&str, &str)>) {
    let details = error
        .details
        .iter()
        .map(|d| (d.field.as_str(), d.code.as_str()))
        .collect();
    (error.code, details)
}

#[tokio::test]
async fn the_policy_higher_in_the_list_wins_and_pays_its_rate() {
    let w = world().await;
    // Before any policy: the behaviour before policies, 1.5 for everybody.
    assert_eq!(
        overtime_of(&w, w.staff_employee).await,
        Some((None, 15_000))
    );
    assert_eq!(premiums(&w, &[w.staff_employee]).await, [5_000]);
    // The first look writes the default as a real policy at the top, for everybody.
    let first = list(&w, TimePolicyKind::Overtime).await;
    assert_eq!(first.len(), 1);
    let default = &first[0];
    assert!(default.applies_to_all);
    assert_eq!((default.position, default.employee_count), (1, 6));
    assert_eq!(default.overtime, Some(OvertimeRules::builtin()));

    // A double rate for the warehouse goes above the policy for everybody and pays at once: for the warehouse,
    // not for anybody else. The default moved one down.
    let mut warehouse = overtime("Warehouse", rate(OvertimeRate::Double, None));
    warehouse.applies_to_all = false;
    warehouse.org_unit_ids = vec![w.unit];
    let warehouse = create(&w, &w.owner, &warehouse).await.unwrap();
    assert_eq!(warehouse.position, 1);
    assert_eq!(warehouse.employee_count, 1);
    let ids = (Some(default.id), Some(warehouse.id));
    assert_eq!(
        overtime_of(&w, w.unit_employee).await,
        Some((ids.1, 20_000))
    );
    assert_eq!(
        overtime_of(&w, w.staff_employee).await,
        Some((ids.0, 15_000))
    );
    assert_eq!(
        premiums(&w, &[w.unit_employee, w.staff_employee]).await,
        [10_000, 5_000]
    );
    // Moved below the default it applies to nobody; moved up again it wins for the warehouse.
    order(&w, TimePolicyKind::Overtime, &[default.id, warehouse.id]).await;
    assert_eq!(
        overtime_of(&w, w.unit_employee).await,
        Some((ids.0, 15_000))
    );
    assert_eq!(premiums(&w, &[w.unit_employee]).await, [5_000]);
    order(&w, TimePolicyKind::Overtime, &[warehouse.id, default.id]).await;
    assert_eq!(
        overtime_of(&w, w.unit_employee).await,
        Some((ids.1, 20_000))
    );

    // A named employee at the top beats his unit; 2.5 pays 1.5 × the hourly basic on top.
    let mut named = overtime("Named", rate(OvertimeRate::Custom, Some(25_000)));
    named.applies_to_all = false;
    named.employee_ids = vec![w.unit_employee];
    let named = create(&w, &w.hr, &named).await.unwrap();
    let new_order = [named.id, warehouse.id, default.id];
    assert_eq!(
        order(&w, TimePolicyKind::Overtime, &new_order).await,
        new_order
    );
    assert_eq!(premiums(&w, &[w.unit_employee]).await, [15_000]);
    let shown = list(&w, TimePolicyKind::Overtime).await;
    let counts: Vec<(i32, i64)> = shown
        .iter()
        .map(|p| (p.position, p.employee_count))
        .collect();
    assert_eq!(counts, [(1, 1), (2, 0), (3, 5)]);

    // Below the law is refused; so is a change of what was read by someone else.
    let mut lower = overtime("Named", rate(OvertimeRate::Custom, Some(14_000)));
    lower.applies_to_all = false;
    lower.employee_ids = vec![w.unit_employee];
    lower.expected_version = Some(named.version);
    let error = update(&w, named.id, &lower).await.unwrap_err();
    assert_eq!(
        codes(&error),
        (
            ErrorCode::ValidationFailed,
            vec![("overtime.money.multiplier_bp", "BELOW_LEGAL_MINIMUM")]
        )
    );
    let mut stale = overtime("Named", rate(OvertimeRate::Double, None));
    stale.applies_to_all = false;
    stale.employee_ids = vec![w.unit_employee];
    stale.expected_version = Some(named.version);
    let error = update(&w, named.id, &stale).await.unwrap_err();
    assert_eq!(
        codes(&error),
        (
            ErrorCode::Conflict,
            vec![("expected_version", "STALE_VERSION")]
        )
    );
    let error = create(
        &w,
        &w.owner,
        &overtime(" warehouse ", OvertimeRules::builtin()),
    )
    .await
    .unwrap_err();
    assert_eq!(
        codes(&error),
        (ErrorCode::Conflict, vec![("name", "NAME_TAKEN")])
    );

    // The database refuses a rate below the law even without the service.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let refused = sqlx::query(
        "INSERT INTO time_policies (tenant_id, kind, name, position, applies_to_all, rules) \
         VALUES ($1, 'OVERTIME', 'Below', 99, true, '{\"money\": {\"multiplier_bp\": 14000}}'::jsonb)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap_err();
    assert_eq!(
        refused
            .as_database_error()
            .and_then(|e| e.code())
            .as_deref(),
        Some("23514")
    );
    drop(tx);

    // Rights: a manager reads and changes nothing; HR reads.
    let error = create(&w, &w.manager, &overtime("Team", OvertimeRules::builtin()))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let error = manage::list(&w.module, &caller(&w.staff), TimePolicyKind::Overtime)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);

    // Deleting: any but the last one of a kind.
    let meta = RequestMeta::default();
    for policy in [&named, &warehouse] {
        let current = manage::get(&w.module, &caller(&w.hr), policy.id)
            .await
            .unwrap();
        manage::delete(
            &w.module,
            &caller(&w.owner),
            &meta,
            policy.id,
            current.version,
        )
        .await
        .unwrap();
    }
    // The saves and the reordering above moved its version on.
    let current = manage::get(&w.module, &caller(&w.hr), default.id)
        .await
        .unwrap();
    let error = manage::delete(
        &w.module,
        &caller(&w.owner),
        &meta,
        default.id,
        current.version,
    )
    .await
    .unwrap_err();
    assert_eq!(
        codes(&error),
        (ErrorCode::Conflict, vec![("id", "LAST_POLICY")])
    );
    assert_eq!(premiums(&w, &[w.unit_employee]).await, [5_000]);
    w.db.drop_database().await;
}

fn ask(employee: Uuid, date: NaiveDate, minutes: i64) -> OvertimeRequestInput {
    OvertimeRequestInput {
        employee_id: Some(employee),
        work_date: CivilDate::from_naive(date),
        minutes,
        reason: "Synthetic stocktaking".into(),
    }
}

async fn policy_problem(
    w: &World,
    date: NaiveDate,
    minutes: i64,
) -> (Option<OvertimePolicyProblem>, Option<i64>) {
    let query = OvertimePreviewQuery {
        employee_id: Some(w.staff_employee),
        work_date: CivilDate::from_naive(date),
        minutes: Some(minutes),
    };
    let seen = overtime_request::preview(&w.module, &caller(&w.hr), &query)
        .await
        .unwrap();
    assert_eq!(seen.problem, None, "{date}");
    (
        seen.policy_problem,
        seen.policy.and_then(|policy| policy.remaining_minutes),
    )
}

#[tokio::test]
async fn an_overtime_request_follows_the_limits_and_conditions_of_his_policy() {
    use OvertimePolicyProblem::{
        DayNotOver, NoPolicy, OverMonthlyLimit, ShiftNotComplete, TwoPunchesMissing,
    };
    let w = world().await;
    let default = list(&w, TimePolicyKind::Overtime).await.remove(0);
    let mut strict = overtime(
        "Strict",
        OvertimeRules {
            limits: Some(OvertimeLimits {
                monthly_minutes: Some(90),
                ..OvertimeLimits::default()
            }),
            conditions: OvertimeConditions {
                two_punches: true,
                full_shift: true,
            },
            ..OvertimeRules::builtin()
        },
    );
    strict.applies_to_all = false;
    strict.employee_ids = vec![w.staff_employee];
    let strict = create(&w, &w.owner, &strict).await.unwrap();
    order(&w, TimePolicyKind::Overtime, &[strict.id, default.id]).await;

    // The 2nd he came late, on the 3rd he never punched out, the 4th was whole; the 20th of December is to come.
    let december = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
    assert_eq!(
        policy_problem(&w, nov(2), 60).await,
        (Some(ShiftNotComplete), Some(90))
    );
    assert_eq!(
        policy_problem(&w, nov(3), 60).await,
        (Some(TwoPunchesMissing), Some(90))
    );
    assert_eq!(policy_problem(&w, december, 60).await.0, Some(DayNotOver));
    assert_eq!(policy_problem(&w, nov(4), 60).await, (None, Some(90)));
    let meta = RequestMeta::default();
    let refused = overtime_request::submit(
        &w.module,
        &caller(&w.hr),
        &meta,
        &ask(w.staff_employee, nov(3), 60),
    )
    .await
    .unwrap_err();
    assert_eq!(
        codes(&refused),
        (
            ErrorCode::ValidationFailed,
            vec![("work_date", "TWO_PUNCHES_MISSING")]
        )
    );
    overtime_request::submit(
        &w.module,
        &caller(&w.hr),
        &meta,
        &ask(w.staff_employee, nov(4), 60),
    )
    .await
    .unwrap();
    // What waits counts against the month: 30 minutes are left.
    assert_eq!(
        policy_problem(&w, nov(9), 60).await,
        (Some(OverMonthlyLimit), Some(30))
    );
    assert_eq!(policy_problem(&w, nov(9), 30).await, (None, Some(30)));
    let refused = overtime_request::submit(
        &w.module,
        &caller(&w.hr),
        &meta,
        &ask(w.staff_employee, nov(9), 45),
    )
    .await
    .unwrap_err();
    assert_eq!(
        codes(&refused),
        (
            ErrorCode::ValidationFailed,
            vec![("minutes", "OVER_MONTHLY_LIMIT")]
        )
    );

    // Covered by no policy at all: he cannot ask.
    let mut only_boss = overtime(&default.name, OvertimeRules::builtin());
    only_boss.applies_to_all = false;
    only_boss.employee_ids = vec![w.boss];
    only_boss.expected_version = Some(list(&w, TimePolicyKind::Overtime).await[1].version);
    update(&w, default.id, &only_boss).await.unwrap();
    let mut elsewhere = overtime("Strict", strict.overtime.unwrap());
    elsewhere.applies_to_all = false;
    elsewhere.employee_ids = vec![w.unit_employee];
    elsewhere.expected_version = Some(list(&w, TimePolicyKind::Overtime).await[0].version);
    update(&w, strict.id, &elsewhere).await.unwrap();
    assert_eq!(policy_problem(&w, nov(9), 30).await.0, Some(NoPolicy));
    let refused = overtime_request::submit(
        &w.module,
        &caller(&w.hr),
        &meta,
        &ask(w.staff_employee, nov(9), 30),
    )
    .await
    .unwrap_err();
    assert_eq!(
        codes(&refused),
        (
            ErrorCode::ValidationFailed,
            vec![("employee_id", "NO_POLICY")]
        )
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_punch_correction_follows_the_window_and_the_monthly_cap_of_his_policy() {
    let w = world().await;
    let rules = PunchCorrectionRules {
        monthly_requests: Some(1),
        submit_within_days: Some(30),
    };
    let input = TimePolicyInput {
        kind: TimePolicyKind::PunchCorrection,
        name: "Warehouse corrections".into(),
        applies_to_all: false,
        org_unit_ids: Vec::new(),
        employee_ids: vec![w.staff_employee],
        group_ids: Vec::new(),
        overtime: None,
        excuse: None,
        punch_correction: Some(rules),
        punch_location: None,
        is_default: None,
        expected_version: None,
    };
    let policy = create(&w, &w.owner, &input).await.unwrap();
    let default = default_of(&w, TimePolicyKind::PunchCorrection).await;
    order(&w, TimePolicyKind::PunchCorrection, &[policy.id, default]).await;

    // Today is the 11th of December.
    let correction = |date: NaiveDate, at| CorrectionInput {
        employee_id: Some(w.staff_employee),
        work_date: CivilDate::from_naive(date),
        check_in_at: Some(Timestamp::from_datetime(at)),
        check_out_at: None,
        reason: "Synthetic forgotten punch".into(),
    };
    let error = send(&w, correction(nov(3), instant(3, 8, 0)))
        .await
        .unwrap_err();
    assert_eq!(
        codes(&error),
        (
            ErrorCode::ValidationFailed,
            vec![("work_date", "OUTSIDE_WINDOW")]
        )
    );
    let first = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
    let second = NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
    send(&w, correction(first, instant(30, 8, 0) + Duration::days(1)))
        .await
        .unwrap();
    let error = send(
        &w,
        correction(second, instant(30, 8, 0) + Duration::days(2)),
    )
    .await
    .unwrap_err();
    assert_eq!(
        codes(&error),
        (ErrorCode::Conflict, vec![("work_date", "MONTHLY_CAP")])
    );
    // Anybody his policy does not cover is not limited.
    let other = CorrectionInput {
        employee_id: Some(w.unit_employee),
        ..correction(nov(3), instant(3, 8, 0))
    };
    send(&w, other).await.unwrap();
    w.db.drop_database().await;
}

async fn send(
    w: &World,
    input: CorrectionInput,
) -> Result<corrections::AttendanceCorrection, AppError> {
    corrections::submit(&w.module, &caller(&w.hr), &RequestMeta::default(), &input).await
}

// --- slice 2: employee groups as targets, and the conflict report -----------------------------------

/// A STATIC employee group with these members.
async fn group_of(w: &World, name: &str, members: &[Uuid]) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let tenant = *w.tenant.tenant_id.as_uuid();
    let group: Uuid = sqlx::query_scalar(
        "INSERT INTO employee_groups (tenant_id, name_ar, name_en, kind) VALUES ($1, $2, $2, 'STATIC') RETURNING id",
    )
    .bind(tenant)
    .bind(name)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO employee_group_people (tenant_id, group_id, employee_id, mode) \
         SELECT $1, $2, member, 'INCLUDE' FROM unnest($3::uuid[]) AS member",
    )
    .bind(tenant)
    .bind(group)
    .bind(members)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    group
}

async fn overtime_conflicts(w: &World) -> manage::TimePolicyConflicts {
    manage::list(&w.module, &caller(&w.hr), TimePolicyKind::Overtime)
        .await
        .unwrap()
        .conflicts
}

#[tokio::test]
async fn a_group_is_a_target_and_whoever_two_policies_name_is_reported_with_the_winner() {
    let w = world().await;
    people::groups::uses::register(std::sync::Arc::new(manage::TimePolicyGroupUses));
    let group = group_of(
        &w,
        "Synthetic night crew",
        &[w.staff_employee, w.manager_employee],
    )
    .await;

    let mut by_group = overtime("By group", rate(OvertimeRate::Double, None));
    by_group.applies_to_all = false;
    by_group.group_ids = vec![group];
    let by_group = create(&w, &w.owner, &by_group).await.unwrap();
    assert_eq!(by_group.group_ids, vec![group]);
    let mut by_name = overtime("By name", rate(OvertimeRate::Custom, Some(17_500)));
    by_name.applies_to_all = false;
    by_name.employee_ids = vec![w.staff_employee];
    let by_name = create(&w, &w.owner, &by_name).await.unwrap();
    let default = default_of(&w, TimePolicyKind::Overtime).await;
    order(
        &w,
        TimePolicyKind::Overtime,
        &[by_group.id, by_name.id, default],
    )
    .await;

    // A member of the group gets its policy; somebody outside it keeps the default one.
    assert_eq!(
        overtime_of(&w, w.manager_employee).await,
        Some((Some(by_group.id), 20_000))
    );
    assert_eq!(
        overtime_of(&w, w.unit_employee).await,
        Some((Some(default), 15_000))
    );
    assert_eq!(
        premiums(&w, &[w.staff_employee, w.unit_employee]).await,
        [10_000, 5_000]
    );

    // In the group and named: the higher policy applies, and the list says so. Nothing was refused.
    assert_eq!(
        overtime_of(&w, w.staff_employee).await,
        Some((Some(by_group.id), 20_000))
    );
    let found = overtime_conflicts(&w).await;
    assert_eq!((found.count, found.hidden), (1, false));
    assert_eq!(found.items[0].employee_id, w.staff_employee);
    assert_eq!(found.items[0].winner_policy_id, by_group.id);
    assert_eq!(found.items[0].other_policy_ids, vec![by_name.id]);

    // The other order: his own policy wins, and the report follows.
    order(
        &w,
        TimePolicyKind::Overtime,
        &[by_name.id, by_group.id, default],
    )
    .await;
    assert_eq!(
        overtime_of(&w, w.staff_employee).await,
        Some((Some(by_name.id), 17_500))
    );
    let found = overtime_conflicts(&w).await;
    assert_eq!(found.items[0].winner_policy_id, by_name.id);
    assert_eq!(found.items[0].other_policy_ids, vec![by_group.id]);

    // Before saving a third policy that names the manager: he would be in two, the group's policy would win.
    let mut draft = overtime("Draft", rate(OvertimeRate::Normal, None));
    draft.applies_to_all = false;
    draft.employee_ids = vec![w.manager_employee];
    let would = manage::conflicts_preview(&w.module, &caller(&w.owner), None, &draft)
        .await
        .unwrap();
    assert_eq!(would.count, 2);
    let manager = would
        .items
        .iter()
        .find(|conflict| conflict.employee_id == w.manager_employee)
        .unwrap();
    assert_eq!(manager.winner_policy_id, by_group.id);
    assert_eq!(manager.other_policy_ids, vec![Uuid::nil()]);
    assert_eq!(
        list(&w, TimePolicyKind::Overtime).await.len(),
        3,
        "nothing was stored"
    );
    let error = manage::conflicts_preview(&w.module, &caller(&w.manager), None, &draft)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden, "the right of a save");

    // A group that is not the company's is refused; a group a policy names is in use.
    let mut unknown = overtime("Unknown group", rate(OvertimeRate::Normal, None));
    unknown.applies_to_all = false;
    unknown.group_ids = vec![Uuid::now_v7()];
    let error = create(&w, &w.owner, &unknown).await.unwrap_err();
    assert_eq!(
        codes(&error),
        (
            ErrorCode::ValidationFailed,
            vec![("group_ids", "UNKNOWN_ID")]
        )
    );
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let uses = people::groups::uses::uses_of(&mut tx, group).await.unwrap();
    assert!(
        uses.iter().any(|one| one.id == by_group.id
            && one.kind == people::groups::uses::GroupUseKind::TimePolicyTarget
            && one.code.as_deref() == Some("OVERTIME")),
        "{uses:?}"
    );
    // The database refuses too, whatever the caller asked first.
    let deleted = sqlx::query("DELETE FROM employee_groups WHERE tenant_id = $1 AND id = $2")
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(group)
        .execute(&mut *tx)
        .await;
    assert!(deleted.is_err(), "a group a policy names is not deleted");
}

/// A group by rules (nobody named).
async fn rule_group(w: &World, name: &str, rules: Value) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let group: Uuid = sqlx::query_scalar(
        "INSERT INTO employee_groups (tenant_id, name_ar, name_en, kind, rules) \
         VALUES ($1, $2, $2, 'DYNAMIC', $3) RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(name)
    .bind(rules)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    group
}

/// The overtime policy "Double" for `group` alone, above the default policy. Answers (its id, the default's id).
async fn double_for_group(w: &World, who: &Caller<'_>, group: Uuid) -> (Uuid, Uuid) {
    let mut double = overtime("Double for the group", rate(OvertimeRate::Double, None));
    double.applies_to_all = false;
    double.group_ids = vec![group];
    let double = manage::create(&w.module, who, &RequestMeta::default(), &double)
        .await
        .unwrap();
    let default = default_of(w, TimePolicyKind::Overtime).await;
    order(w, TimePolicyKind::Overtime, &[double.id, default]).await;
    (double.id, default)
}

#[tokio::test]
async fn a_group_is_judged_at_the_last_day_of_the_pay_month_not_when_it_is_calculated() {
    let w = world().await;
    // Everybody was hired on 2020-01-01: 82 full months of service on 30 November 2026, 83 on 31 December.
    let veterans = rule_group(
        &w,
        "Synthetic veterans",
        json!({"include": [{"conditions": [{"field": "SERVICE_MONTHS", "min": 83}]}], "exclude": []}),
    )
    .await;
    double_for_group(&w, &caller(&w.owner), veterans).await;
    let (november, december) = (
        NaiveDate::from_ymd_opt(2026, 11, 30).unwrap(),
        NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
    );
    let staff = [w.staff_employee];
    // November: not in the group yet, the legal premium. December: in it, double.
    assert_eq!(premiums_on(&w, &staff, november).await, [5_000]);
    assert_eq!(premiums_on(&w, &staff, december).await, [10_000]);
    // November calculated again in January is still November: the clock of the server does not decide.
    w.clock.set(
        NaiveDate::from_ymd_opt(2027, 1, 15)
            .unwrap()
            .and_hms_opt(9, 0, 0)
            .unwrap()
            .and_utc(),
    );
    assert_eq!(premiums_on(&w, &staff, november).await, [5_000]);
    assert_eq!(premiums_on(&w, &staff, december).await, [10_000]);
    // The screen of today (January) follows today.
    assert_eq!(premiums(&w, &staff).await, [10_000]);
}

/// Every right of the company, with or without the rights on personal data (T-0240).
struct Rights {
    personal: bool,
}

impl AccessControl for Rights {
    fn grants<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _principal: &'a Principal,
        permission: Permission,
    ) -> GrantsFuture<'a> {
        let allowed = self.personal
            || (permission != people::PERSONAL_READ && permission != people::PERSONAL_WRITE);
        Box::pin(async move {
            Ok(if allowed {
                Grants::new([DataScope::All])
            } else {
                Grants::none()
            })
        })
    }
}
static EVERYTHING: Rights = Rights { personal: true };
static NO_PERSONAL: Rights = Rights { personal: false };

#[tokio::test]
async fn the_members_of_a_personal_data_group_stay_hidden_from_a_reader_without_the_right() {
    let w = world().await;
    // A PERSONAL company field, and a group whose rule reads it.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let field: Uuid = sqlx::query_scalar(
        "INSERT INTO employee_field_definitions (tenant_id, field_type, category, label_ar, label_en, position, options) \
         VALUES ($1, 'SINGLE_CHOICE', 'PERSONAL', 'حقل تجريبي', 'Synthetic region', 1, $2) RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(json!([{"id": "n", "label_ar": "شمال", "label_en": "North"}]))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let region = rule_group(
        &w,
        "Synthetic region group",
        json!({"include": [{"conditions": [{"field": "CUSTOM_FIELD", "field_id": field, "values": ["n"]}]}],
               "exclude": []}),
    )
    .await;
    let full = Caller {
        principal: w.owner,
        access: &EVERYTHING,
    };
    let blind = Caller {
        principal: w.owner,
        access: &NO_PERSONAL,
    };
    double_for_group(&w, &full, region).await;
    let mut draft = overtime("Draft", rate(OvertimeRate::Normal, None));
    draft.applies_to_all = false;
    draft.employee_ids = vec![w.staff_employee, w.manager_employee];

    // With the right on personal data: counted, and the report is open.
    let seen = manage::list(&w.module, &full, TimePolicyKind::Overtime)
        .await
        .unwrap();
    assert!(!seen.conflicts.hidden);
    assert!(
        seen.items
            .iter()
            .all(|policy| !policy.employee_count_hidden)
    );
    let would = manage::conflicts_preview(&w.module, &full, None, &draft)
        .await
        .unwrap();
    assert!(!would.hidden);
    let his = manage::effective(&w.module, &full, w.staff_employee)
        .await
        .unwrap();
    assert!(!his.hidden && his.overtime.is_some());

    // Without it: the list counts nobody for any policy of the kind and lists no conflict ...
    let seen = manage::list(&w.module, &blind, TimePolicyKind::Overtime)
        .await
        .unwrap();
    assert_eq!(
        seen.items.len(),
        2,
        "the policies themselves are his to read"
    );
    assert!(
        seen.items
            .iter()
            .all(|policy| policy.employee_count_hidden && policy.employee_count == 0)
    );
    assert_eq!(
        (
            seen.conflicts.hidden,
            seen.conflicts.count,
            seen.conflicts.items.len()
        ),
        (true, 0, 0)
    );
    // ... a draft that names people (and no group) does not list who the SAVED group policy covers (B1) ...
    let would = manage::conflicts_preview(&w.module, &blind, None, &draft)
        .await
        .unwrap();
    assert_eq!((would.hidden, would.count, would.items.len()), (true, 0, 0));
    // ... and which policy wins for somebody else is not said either.
    let his = manage::effective(&w.module, &blind, w.staff_employee)
        .await
        .unwrap();
    assert!(his.hidden);
    assert_eq!(
        (his.overtime, his.excuse, his.punch_correction),
        (None, None, None)
    );
    // Naming the group himself stays refused.
    let mut by_group = overtime("Another", rate(OvertimeRate::Normal, None));
    by_group.applies_to_all = false;
    by_group.group_ids = vec![region];
    let error = manage::create(&w.module, &blind, &RequestMeta::default(), &by_group)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let error = manage::conflicts_preview(&w.module, &blind, None, &by_group)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
}
