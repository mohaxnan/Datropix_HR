//! The hour rate policies (T-0285, migration 0150) against a real PostgreSQL: nothing changes until a company adds one, what a
//! run then pays and what it keeps, one default, one policy per employee, rights, audit and tenant isolation. The amounts of
//! overtime and lateness together are in the unit tests of `calc`. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod group_world;

use access::DefaultRole;
use group_world::{
    REGISTRY, World, approve, caller, forbidden, locked, member, meta, refused, world,
};
use kernel::{AppError, ErrorCode, PageRequest};
use payroll::corrections::{self, PayslipCorrectionDraft, PayslipCorrectionStart};
use payroll::hour_policies::{
    self, HourPolicyEmployeePage, HourPolicyInput, HourPolicySaved, HourPolicyUpdate,
};
use payroll::payslips::Payslip;
use payroll::runs::{EntryKind, RunEntryInput};
use serde_json::{Value, json};
use uuid::Uuid;

fn policy(name: &str, hours: i32, is_default: bool, people: &[Uuid]) -> HourPolicyInput {
    HourPolicyInput {
        name_ar: name.into(),
        name_en: None,
        hours,
        is_default,
        employee_ids: people.to_vec(),
        all_employees: false,
    }
}

/// The policy as it is, to be changed from there.
fn same(saved: &HourPolicySaved) -> HourPolicyUpdate {
    let policy = &saved.policy;
    HourPolicyUpdate {
        name_ar: policy.name_ar.clone(),
        name_en: policy.name_en.clone(),
        hours: policy.hours,
        is_default: policy.is_default,
        add_employee_ids: Vec::new(),
        remove_employee_ids: Vec::new(),
        all_employees: false,
        expected_version: policy.version,
    }
}

async fn create(w: &World, input: &HourPolicyInput) -> Result<HourPolicySaved, AppError> {
    hour_policies::create(&w.module, &caller(&w.hr), &meta(), input).await
}

async fn replace(
    w: &World,
    id: Uuid,
    input: &HourPolicyUpdate,
) -> Result<HourPolicySaved, AppError> {
    hour_policies::replace(&w.module, &caller(&w.hr), &meta(), id, input).await
}

async fn delete(w: &World, id: Uuid, version: i32) -> Result<(), AppError> {
    hour_policies::delete(&w.module, &caller(&w.hr), &meta(), id, version).await
}

async fn people_of(w: &World, policy: Option<Uuid>, q: Option<&str>) -> HourPolicyEmployeePage {
    let page = PageRequest::new(None, None).unwrap();
    hour_policies::employees(&w.module, &caller(&w.hr), policy, q, &page)
        .await
        .unwrap()
}

/// (number, hours of his policy) of each.
fn placed(page: &HourPolicyEmployeePage) -> Vec<(&str, Option<i32>)> {
    page.items
        .iter()
        .map(|one| {
            let hours = one.policy.as_ref().map(|policy| policy.hours);
            (one.employee.employee_code.as_str(), hours)
        })
        .collect()
}

/// (hours, is the default, placed) of each policy.
async fn all(w: &World) -> Vec<(i32, bool, i64)> {
    hour_policies::list(&w.module, &caller(&w.hr))
        .await
        .unwrap()
        .items
        .into_iter()
        .map(|one| (one.hours, one.is_default, one.member_count))
        .collect()
}

/// Two hours of overtime for everybody, by hand.
async fn overtime(w: &World, run: Uuid) {
    for person in &w.people {
        let input = RunEntryInput {
            employee_id: *person,
            kind: EntryKind::Overtime,
            code: None,
            name_ar: None,
            name_en: None,
            amount: None,
            overtime_minutes: Some(120),
            days: None,
            note: Some("Synthetic note".to_owned()),
            idempotency_key: None,
            consent_on: None,
            reason: None,
            payment_way: None,
        };
        payroll::runs::add_entry(&w.module, &caller(&w.hr), &meta(), run, &input)
            .await
            .unwrap();
    }
}

async fn slip(w: &World, run: Uuid, who: usize) -> Payslip {
    payroll::payslips::get(&w.module, &caller(&w.hr), run, w.people[who])
        .await
        .unwrap()
}

fn whole(payslip: &Payslip) -> Value {
    let mut value = serde_json::to_value(payslip).unwrap();
    value.as_object_mut().unwrap().remove("id");
    value
}

/// The overtime of the three.
async fn amounts(w: &World, run: Uuid) -> [i64; 3] {
    let mut amounts = [0; 3];
    for (who, amount) in amounts.iter_mut().enumerate() {
        let slip = slip(w, run, who).await;
        let line = slip.lines.iter().find(|l| l.code == "OVERTIME").unwrap();
        *amount = line.amount;
    }
    amounts
}

async fn audited(w: &World, action: &str) -> Vec<(Option<Value>, Option<Value>)> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query_as(
        "SELECT before_data, after_data FROM audit_events WHERE tenant_id = $1 AND action = $2 ORDER BY occurred_at, id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(action)
    .fetch_all(&mut *tx)
    .await
    .unwrap()
}

/// 48 hours over five days: a day of 9.6 hours, of which overtime counts 8. Two hours: 6 000.00 ÷ 30 ÷ 8 × 1.5 × 2 = 75.00,
/// 5 000.00 gives 62.50 and 4 500.00 gives 56.25.
const BY_CONTRACT: [i64; 3] = [7_500, 6_250, 5_625];

#[tokio::test]
async fn nothing_changes_until_a_policy_is_added_and_a_locked_month_keeps_its_hours() {
    let w = world().await;
    let main = w.default_group().await;
    let run = w.open(main, "2027-01").await;
    overtime(&w, run).await;
    w.calculate(run).await;
    assert_eq!(amounts(&w, run).await, BY_CONTRACT);
    let before = slip(&w, run, 0).await;
    let rates = before.facts.attendance.as_ref().unwrap().rates.as_ref();
    assert_eq!(rates.unwrap().policy_hours, None);

    // A policy nobody has prices nothing anew.
    let six = create(&w, &policy("ست ساعات", 6, false, &[]))
        .await
        .unwrap();
    assert!(!w.run(run).await.needs_recalculation);
    let mut with_first = same(&six);
    with_first.add_employee_ids = vec![w.people[0]];
    let six = replace(&w, six.policy.id, &with_first).await.unwrap();
    let twelve = policy("اثنتا عشرة ساعة", 12, false, &[w.people[1]]);
    let twelve = create(&w, &twelve).await.unwrap();
    assert!(w.run(run).await.needs_recalculation);
    w.calculate(run).await;
    // 6 000.00 ÷ 30 ÷ 6 = 33.33 and half of it on top, twice; twelve hours count as 8; the third has none.
    assert_eq!(amounts(&w, run).await, [10_000, 6_250, 5_625]);
    let paid = slip(&w, run, 0).await;
    let line = paid.lines.iter().find(|l| l.code == "OVERTIME").unwrap();
    let basis = line.overtime.as_ref().unwrap();
    assert_eq!((basis.policy_hours, basis.day_minutes), (Some(6), 360));

    // Nobody in a policy any more: the payslips of the beginning.
    let mut without = same(&six);
    without.remove_employee_ids = vec![w.people[0], w.people[2]];
    let six = replace(&w, six.policy.id, &without).await.unwrap();
    w.calculate(run).await;
    assert_eq!(whole(&slip(&w, run, 0).await), whole(&before));

    // The default holds for whoever was not placed.
    let mut default = same(&six);
    default.is_default = true;
    let six = replace(&w, six.policy.id, &default).await.unwrap();
    assert!(w.run(run).await.needs_recalculation);
    w.calculate(run).await;
    let kept = [10_000, 6_250, 7_500];
    assert_eq!(amounts(&w, run).await, kept);

    // Locked: what the company chooses later reaches neither a correction nor the run when it is opened again.
    locked(&w, run).await;
    let mut three = same(&six);
    three.hours = 3;
    replace(&w, six.policy.id, &three).await.unwrap();
    delete(&w, twelve.policy.id, twelve.policy.version)
        .await
        .unwrap();
    assert!(!w.run(run).await.needs_recalculation);
    let data = PayslipCorrectionDraft {
        start_from: Some(PayslipCorrectionStart::Data),
        ..Default::default()
    };
    for person in &w.people {
        let shown = corrections::preview(&w.module, &caller(&w.hr), run, *person, &data)
            .await
            .unwrap();
        assert!(!shown.changed);
    }
    let input = payroll::reopen::PayrollRunReopenInput {
        reason: "Synthetic reason".into(),
        expected_reopen_count: 0,
        acknowledge_bank_file: false,
    };
    payroll::reopen::reopen(&w.module, &caller(&w.owner), &meta(), run, &input)
        .await
        .unwrap();
    w.calculate(run).await;
    assert_eq!(amounts(&w, run).await, kept);
    let rates = slip(&w, run, 2).await.facts.attendance.unwrap().rates;
    assert_eq!(rates.unwrap().policy_hours, Some(6));
    // The month after is priced by what holds now, three hours for everybody.
    locked(&w, run).await;
    let next = w.open(main, "2027-02").await;
    overtime(&w, next).await;
    w.calculate(next).await;
    assert_eq!(amounts(&w, next).await, [20_000, 16_667, 15_000]);
    w.db.drop_database().await;
}

/// q1060-4: the policy changes between the sending and the lock. The run is locked with the hours that were approved.
#[tokio::test]
async fn a_sent_run_is_locked_at_the_hours_it_was_sent_with() {
    let w = world().await;
    let main = w.default_group().await;
    let run = w.open(main, "2027-01").await;
    overtime(&w, run).await;
    let six = policy("ست ساعات", 6, true, &[]);
    let six = create(&w, &six).await.unwrap();
    w.calculate(run).await;
    let sent = [10_000, 8_333, 7_500];
    assert_eq!(amounts(&w, run).await, sent);
    let hr = caller(&w.hr);
    payroll::runs::review(&w.module, &hr, &meta(), run)
        .await
        .unwrap();
    let mut three = same(&six);
    three.hours = 3;
    replace(&w, six.policy.id, &three).await.unwrap();
    assert!(!w.run(run).await.needs_recalculation);
    approve(&w, run).await;
    let locked = payroll::runs::lock(&w.module, &hr, &meta(), run)
        .await
        .unwrap();
    assert_eq!(locked.status, payroll::runs::RunStatus::Locked);
    assert_eq!(amounts(&w, run).await, sent);
    w.db.drop_database().await;
}

#[tokio::test]
async fn one_default_and_one_policy_per_employee() {
    let w = world().await;
    let (first, second) = (
        policy("أ", 7, true, &[w.people[0], w.people[1]]),
        policy("ب", 9, true, &[]),
    );
    // Two at the same moment: one of them is the default.
    let (one, two) = tokio::join!(create(&w, &first), create(&w, &second));
    let (one, two) = (one.unwrap(), two.unwrap());
    let defaults = all(&w)
        .await
        .iter()
        .filter(|(_, default, _)| *default)
        .count();
    assert_eq!(defaults, 1);
    let list = hour_policies::list(&w.module, &caller(&w.hr))
        .await
        .unwrap();
    assert!(list.may_change);
    let now = |id: Uuid| {
        let policy = list.items.iter().find(|one| one.id == id).unwrap().clone();
        HourPolicySaved {
            policy,
            moved: Vec::new(),
        }
    };
    let (one, two) = (now(one.policy.id), now(two.policy.id));

    // He leaves the one for the other, and the answer says so.
    let mut add = same(&two);
    add.add_employee_ids = vec![w.people[1], w.people[2]];
    let two = replace(&w, two.policy.id, &add).await.unwrap();
    assert_eq!(two.policy.member_count, 2);
    let moved: Vec<_> = two
        .moved
        .iter()
        .map(|one| (one.employee.employee_code.as_str(), one.from.hours))
        .collect();
    assert_eq!(moved, [("E2", 7)]);
    let everybody = people_of(&w, None, None).await;
    assert_eq!(
        placed(&everybody),
        [("E1", Some(7)), ("E2", Some(9)), ("E3", Some(9))]
    );
    let of_two = people_of(&w, Some(two.policy.id), Some("e3")).await;
    assert_eq!((placed(&of_two), of_two.total), (vec![("E3", Some(9))], 1));

    // The same again is no change.
    let again = replace(&w, two.policy.id, &same(&two)).await.unwrap();
    assert_eq!(again.policy.version, two.policy.version);
    refused(
        replace(&w, two.policy.id, &add).await,
        ErrorCode::Conflict,
        "expected_version",
        "STALE_VERSION",
    );

    // The default is not deleted, and the company can go back to the contract.
    let mut default = same(&two);
    default.is_default = true;
    let two = replace(&w, two.policy.id, &default).await.unwrap();
    refused(
        delete(&w, two.policy.id, two.policy.version).await,
        ErrorCode::Conflict,
        "policy_id",
        "DEFAULT_POLICY",
    );
    let mut none = same(&two);
    none.is_default = false;
    let two = replace(&w, two.policy.id, &none).await.unwrap();
    delete(&w, two.policy.id, two.policy.version).await.unwrap();
    assert_eq!(all(&w).await, [(7, false, 1)]);
    assert_eq!(
        placed(&people_of(&w, None, None).await),
        [("E1", Some(7)), ("E2", None), ("E3", None)]
    );
    let gone = audited(&w, "payroll.hour_policy.delete").await;
    let before = gone[0].0.as_ref().unwrap();
    assert_eq!(before["hours"], json!(9));
    assert_eq!(before["employee_ids"].as_array().unwrap().len(), 2);

    // Everybody at once.
    let list = hour_policies::list(&w.module, &caller(&w.hr))
        .await
        .unwrap();
    let mut whole = same(&one);
    whole.expected_version = list.items[0].version;
    whole.all_employees = true;
    let one = replace(&w, one.policy.id, &whole).await.unwrap();
    assert_eq!((one.policy.member_count, one.moved.len()), (3, 0));
    w.db.drop_database().await;
}

#[tokio::test]
async fn what_is_refused_and_who_may() {
    let w = world().await;
    let invalid = ErrorCode::ValidationFailed;
    let p = w.people[0];
    let seven = create(&w, &policy("دوام", 7, false, &[])).await.unwrap();
    for (input, code, field, detail) in [
        (policy(" ", 8, false, &[]), invalid, "name_ar", "REQUIRED"),
        (policy("ج", 2, false, &[]), invalid, "hours", "OUT_OF_RANGE"),
        (
            policy("ج", 13, false, &[]),
            invalid,
            "hours",
            "OUT_OF_RANGE",
        ),
        (
            policy("ج", 8, false, &[p, p]),
            invalid,
            "employee_ids[1]",
            "DUPLICATE",
        ),
        (
            policy("ج", 8, false, &[Uuid::max()]),
            invalid,
            "employee_ids[0]",
            "NOT_FOUND",
        ),
        (
            HourPolicyInput {
                all_employees: true,
                ..policy("ج", 8, false, &[p])
            },
            invalid,
            "all_employees",
            "INVALID_VALUE",
        ),
        (
            policy(" دوام ", 8, false, &[]),
            ErrorCode::Conflict,
            "name_ar",
            "NAME_TAKEN",
        ),
        (
            policy("ج", 7, false, &[]),
            ErrorCode::Conflict,
            "hours",
            "HOURS_TAKEN",
        ),
    ] {
        refused(create(&w, &input).await, code, field, detail);
    }
    let mut both = same(&seven);
    both.add_employee_ids = vec![p];
    both.remove_employee_ids = vec![p];
    refused(
        replace(&w, seven.policy.id, &both).await,
        invalid,
        "remove_employee_ids",
        "INVALID_VALUE",
    );
    assert_eq!(all(&w).await, [(7, false, 0)]);

    let id = seven.policy.id;
    for role in [
        DefaultRole::HrOfficer,
        DefaultRole::Manager,
        DefaultRole::Employee,
    ] {
        let who = member(&w, role).await;
        let who = caller(&who);
        let m = &w.module;
        let input = policy("د", 8, false, &[]);
        forbidden(
            hour_policies::create(m, &who, &meta(), &input).await,
            "create",
        );
        let input = same(&seven);
        forbidden(
            hour_policies::replace(m, &who, &meta(), id, &input).await,
            "replace",
        );
        forbidden(
            hour_policies::delete(m, &who, &meta(), id, 1).await,
            "delete",
        );
    }

    // Another company finds nothing.
    let other =
        access::testing::tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let stranger =
        access::testing::member_with_role(migrator, app, other, DefaultRole::Owner).await;
    let who = caller(&stranger);
    let list = hour_policies::list(&w.module, &who).await.unwrap();
    assert!(list.items.is_empty());
    let input = same(&seven);
    let answer = hour_policies::replace(&w.module, &who, &meta(), id, &input).await;
    assert_eq!(answer.unwrap_err().code, ErrorCode::NotFound);
    let answer = hour_policies::delete(&w.module, &who, &meta(), id, 1).await;
    assert_eq!(answer.unwrap_err().code, ErrorCode::NotFound);
    let page = PageRequest::new(None, None).unwrap();
    let answer = hour_policies::employees(&w.module, &who, Some(id), None, &page).await;
    assert_eq!(answer.unwrap_err().code, ErrorCode::NotFound);
    w.db.drop_database().await;
}
