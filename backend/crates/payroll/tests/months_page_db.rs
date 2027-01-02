//! T-0280 against a real PostgreSQL: the steps of every pay group and whom they wait for, every month a group never ran, the health
//! of the last calculation, who came to an open run, the months of an employee and the activity log of a run; each also for a
//! payroll manager of one group and for another company. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod group_world;

use access::testing::{member_with_role, tenant_with_roles};
use access::{DefaultRole, Principal};
use approvals::requests::{Decision, DecisionInput};
use group_world::{
    REGISTRY, World, caller, drain, forbidden, group, locked, member, meta, refused, world,
};
use kernel::{CivilDate, ErrorCode, Money};
use payroll::components::PayComponentInput;
use payroll::group_rights::GroupRole;
use payroll::item_settings::{self, PayItemSettingInput};
use payroll::month::{PayrollMonthStep, PayrollMonthStepCode, PayrollMonthStepState};
use payroll::month_overview::{PayrollMonthGroup, overview};
use payroll::pay_group_people::{PayGroupManagerInput, PayGroupManagersInput, set_managers};
use payroll::pay_groups::PayGroupMemberInput;
use payroll::pay_items::{PayItemCalculation, PayItemKind};
use payroll::run_activity::PayrollRunActivityAction as Did;
use payroll::runs::{EntryKind, RunEntryInput, RunStatus};
use payroll::{employee_months, run_activity, run_added_people};
use uuid::Uuid;

const REASON: &str = "Synthetic reason of the test";

async fn place(w: &World, group: Uuid, employee: Uuid, from: &str) {
    let input = PayGroupMemberInput {
        employee_id: employee,
        from_month: from.into(),
        expected_pay_group_id: None,
    };
    payroll::pay_groups::place(&w.module, &caller(&w.hr), &meta(), group, &input)
        .await
        .unwrap();
}

/// A member with a role in one group and no right of the company.
async fn manager(w: &World, group: Uuid, role: GroupRole) -> Principal {
    let who = member(w, DefaultRole::Employee).await;
    let input = PayGroupManagersInput {
        managers: vec![PayGroupManagerInput {
            membership_id: who.membership_id,
            role,
        }],
        expected_version: 0,
    };
    let read = payroll::pay_group_people::get(&w.module, &caller(&w.owner), group)
        .await
        .unwrap();
    let input = PayGroupManagersInput {
        expected_version: read.version,
        ..input
    };
    set_managers(&w.module, &caller(&w.owner), &meta(), group, &input)
        .await
        .unwrap();
    who
}

async fn row(w: &World, by: &Principal, group: Uuid, month: &str) -> PayrollMonthGroup {
    overview(&w.module, &caller(by), None, month)
        .await
        .unwrap()
        .items
        .into_iter()
        .find(|item| item.pay_group_id == group)
        .unwrap()
}

fn step(row: &PayrollMonthGroup, code: PayrollMonthStepCode) -> &PayrollMonthStep {
    row.steps.iter().find(|step| step.step == code).unwrap()
}

async fn sql(w: &World, statement: &'static str, id: Uuid) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(statement)
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// A new employee from 1 January 2020 on, with a contract, in the default group.
async fn hired(w: &World, code: &str) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, family_name_en, \
         nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, $2, 'موظف', 'جديد', 'Synthetic', 'New', 'SAU', 'MALE', '2020-01-01', $3) RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(code)
    .bind(w.entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
         housing_allowance) VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', 48, 400000, 0)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn deduct(w: &World, run: Uuid, employee_id: Uuid, code: &str, halalas: i64) {
    let input = RunEntryInput {
        employee_id,
        kind: EntryKind::Deduction,
        code: Some(code.into()),
        name_ar: None,
        name_en: None,
        amount: Some(Money::from_halalas(halalas)),
        overtime_minutes: None,
        days: None,
        note: None,
        idempotency_key: None,
        consent_on: None,
        payment_way: None,
        reason: None,
    };
    payroll::runs::add_entry(&w.module, &caller(&w.hr), &meta(), run, &input)
        .await
        .unwrap();
}

async fn another_company(w: &World) -> Principal {
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let tenant = tenant_with_roles(migrator, app, &REGISTRY).await;
    member_with_role(migrator, app, tenant, DefaultRole::Owner).await
}

#[tokio::test]
async fn every_group_has_its_steps_and_whom_they_wait_for() {
    use PayrollMonthStepCode::{Approve, Calculate, Lock, Send};
    let w = world().await;
    let main = w.default_group().await;
    let branch = group(&w, "مجموعة الفرع").await;
    place(&w, branch, w.people[1], "2027-01").await;
    let admin = manager(&w, branch, GroupRole::PayrollAdmin).await;
    w.link(w.people[2], &w.hr).await;

    // The default group says what the month state says, step by step.
    let state = payroll::month::state(&w.module, &caller(&w.hr), w.entity, "2027-01")
        .await
        .unwrap();
    let of_main = row(&w, &w.hr, main, "2027-01").await;
    assert_eq!(of_main.steps, state.steps);
    assert_eq!(of_main.steps.len(), 6);

    // The manager of the branch is one of those its steps wait for, and of no step of the default group.
    let run = w.open(branch, "2027-01").await;
    let (of_main, of_branch) = (
        row(&w, &w.hr, main, "2027-01").await,
        row(&w, &w.hr, branch, "2027-01").await,
    );
    for code in [Calculate, Send, Lock] {
        let (company, more) = (step(&of_main, code), step(&of_branch, code));
        assert_eq!(
            more.waits_for_count,
            company.waits_for_count + 1,
            "{code:?}"
        );
        assert!(company.waits_for_you, "{code:?}");
        let named: Vec<&str> = company
            .waits_for
            .iter()
            .map(|person| person.employee_code.as_str())
            .collect();
        assert_eq!(
            named,
            ["E3"],
            "only members with an employee record are named"
        );
    }
    let his = overview(&w.module, &caller(&admin), None, "2027-01")
        .await
        .unwrap();
    assert_eq!(his.items.len(), 1);
    assert!(step(&his.items[0], Calculate).waits_for_you);

    // Sent: it waits for the approver, and the sender is none.
    w.calculate(run).await;
    payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    let sent = row(&w, &w.owner, branch, "2027-01").await;
    assert_eq!(sent.next_step, Some(Approve));
    assert!(step(&sent, Approve).waits_for_you);
    assert_eq!(step(&sent, Send).state, PayrollMonthStepState::Done);
    assert_eq!(step(&sent, Send).waits_for_count, 0);
    let to_hr = row(&w, &w.hr, branch, "2027-01").await;
    assert!(!step(&to_hr, Approve).waits_for_you);
    // The other group stands where it stood.
    assert_eq!(
        row(&w, &w.hr, main, "2027-01").await.next_step,
        of_main.next_step
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn every_month_never_run_is_named() {
    let w = world().await;
    let main = w.default_group().await;
    let branch = group(&w, "مجموعة الفرع").await;
    place(&w, branch, w.people[1], "2026-12").await;
    let months = async |month: &str| row(&w, &w.hr, branch, month).await.unrun_months;
    assert_eq!(
        months("2027-03").await,
        ["2026-12", "2027-01", "2027-02", "2027-03"]
    );
    assert_eq!(months("2026-12").await, ["2026-12"]);
    assert_eq!(months("2026-11").await, Vec::<String>::new());
    // A run of the oldest one takes it off; the later ones stay.
    let run = w.open(branch, "2026-12").await;
    assert_eq!(months("2027-02").await, ["2027-01", "2027-02"]);
    locked(&w, run).await;
    let skipped = w.open(branch, "2027-01").await;
    let input = payroll::month_order::PayrollRunSkipInput {
        reason: REASON.into(),
        wages_paid_outside: true,
    };
    payroll::month_order::skip(&w.module, &caller(&w.hr), &meta(), skipped, &input)
        .await
        .unwrap();
    assert_eq!(months("2027-02").await, ["2027-02"]);
    // Nobody is placed in the default group.
    let of_main = row(&w, &w.hr, main, "2027-03").await;
    assert_eq!(of_main.unrun_months, Vec::<String>::new());
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_health_is_what_the_check_of_the_month_counts() {
    let w = world().await;
    let main = w.default_group().await;
    assert_eq!(row(&w, &w.hr, main, "2027-01").await.health, None);
    let run = w.open(main, "2027-01").await;
    assert_eq!(row(&w, &w.hr, main, "2027-01").await.health, None);
    let calculated = w.calculate(run).await;
    let same_as_check = async |stopped: i64| {
        let health = row(&w, &w.hr, main, "2027-01").await.health.unwrap();
        let check = payroll::month::check(&w.module, &caller(&w.hr), w.entity, "2027-01")
            .await
            .unwrap();
        assert_eq!(
            (health.people_count, health.stopped_count),
            (check.employee_count, check.stopped_count)
        );
        assert_eq!(health.stopped_count, stopped);
        assert_eq!(Some(health.calculated_at), calculated.calculated_at);
    };
    // Nobody has a bank account.
    same_as_check(3).await;
    sql(
        &w,
        "UPDATE employees SET iban_enc = decode(repeat('00', 29), 'hex'), iban_bidx = decode(repeat('01', 32), 'hex'), \
         national_id_enc = decode(repeat('ab', 40), 'hex'), national_id_bidx = decode(repeat('02', 32), 'hex') WHERE id = $1",
        w.people[0],
    )
    .await;
    same_as_check(2).await;
    // Locked: what stops a salary is no question any more.
    locked(&w, run).await;
    assert_eq!(row(&w, &w.hr, main, "2027-01").await.health, None);
    w.db.drop_database().await;
}

/// q1133-8: what the sending refuses stops a salary here as in the check: a deduction without the consent it needs, more than half of
/// the wage, and a formula that cannot be worked out. Everybody has his bank account and identity number.
#[tokio::test]
async fn the_health_counts_what_the_sending_refuses() {
    let w = world().await;
    let main = w.default_group().await;
    for person in &w.people {
        sql(
            &w,
            "UPDATE employees SET iban_enc = decode(repeat('00', 29), 'hex'), \
             iban_bidx = sha256(convert_to('iban' || id::text, 'UTF8')), national_id_enc = decode(repeat('ab', 40), 'hex'), \
             national_id_bidx = sha256(convert_to('id' || id::text, 'UTF8')) WHERE id = $1",
            *person,
        )
        .await;
    }
    let run = w.open(main, "2027-01").await;
    let stopped = async || {
        w.calculate(run).await;
        let health = row(&w, &w.hr, main, "2027-01").await.health.unwrap();
        let check = payroll::month::check(&w.module, &caller(&w.hr), w.entity, "2027-01")
            .await
            .unwrap();
        assert_eq!(
            (health.people_count, health.stopped_count),
            (check.employee_count, check.stopped_count)
        );
        health.stopped_count
    };
    assert_eq!(stopped().await, 0);
    // Taken back from what was paid too much, without the day he agreed.
    deduct(&w, run, w.people[0], "PRIOR_OVERPAYMENT", 10_000).await;
    assert_eq!(stopped().await, 1);
    // 3 000.00 of 5 000.00.
    deduct(&w, run, w.people[1], "TRAFFIC_FINE", 300_000).await;
    assert_eq!(stopped().await, 2);
    // An allowance of 300.00 less 500.
    let transport = PayComponentInput {
        code: None,
        name_ar: "بدل نقل".into(),
        name_en: None,
        amount: Money::from_halalas(30_000),
        effective_from: CivilDate::from_ymd(2027, 1, 1).unwrap(),
        effective_to: None,
    };
    payroll::components::create(&w.module, &caller(&w.hr), &meta(), w.people[2], &transport)
        .await
        .unwrap();
    assert_eq!(stopped().await, 2);
    let (kind, code) = (PayItemKind::Allowance, "TRANSPORT");
    let now = item_settings::get(&w.module, &caller(&w.hr), kind, code, None)
        .await
        .unwrap();
    let formula = serde_json::json!([
        {"type": "VARIABLE", "key": "FIXED_AMOUNT"},
        {"type": "OPERATOR", "name": "MINUS"},
        {"type": "NUMBER", "value": "500"},
    ]);
    let input = PayItemSettingInput {
        expected_version: now.version,
        enabled: Some(Some(now.enabled)),
        payment_way: None,
        default_payment_way: None,
        calculation: Some(PayItemCalculation::Formula),
        formula: Some(serde_json::from_value(formula).unwrap()),
    };
    item_settings::set(
        &w.module,
        &caller(&w.hr),
        &meta(),
        (kind, code),
        None,
        &input,
    )
    .await
    .unwrap();
    assert_eq!(stopped().await, 3);
    w.db.drop_database().await;
}

#[tokio::test]
async fn who_came_since_the_last_calculation() {
    let w = world().await;
    let main = w.default_group().await;
    let branch = group(&w, "مجموعة الفرع").await;
    let run = w.open(main, "2027-01").await;
    let codes = async |by: &Principal, run: Uuid| -> Vec<String> {
        let found = run_added_people::of_run(&w.module, &caller(by), run)
            .await
            .unwrap();
        let code =
            |one: &run_added_people::PayrollRunAddedPerson| one.employee.employee_code.clone();
        found.items.iter().map(code).collect()
    };
    // Opened: nobody came since. Then somebody is added before the first calculation.
    assert!(codes(&w.hr, run).await.is_empty());
    hired(&w, "N1").await;
    assert_eq!(codes(&w.hr, run).await, ["N1"]);
    w.calculate(run).await;
    assert!(codes(&w.hr, run).await.is_empty());
    hired(&w, "N2").await;
    assert_eq!(codes(&w.hr, run).await, ["N2"]);
    w.calculate(run).await;
    let status = async |run: Uuid| {
        let found = run_added_people::of_run(&w.module, &caller(&w.hr), run).await;
        found.unwrap().run_status
    };
    assert_eq!(status(run).await, RunStatus::Calculated);
    locked(&w, run).await;
    assert_eq!(status(run).await, RunStatus::Locked);
    hired(&w, "N3").await;
    assert!(
        codes(&w.hr, run).await.is_empty(),
        "a locked run takes nobody"
    );

    // Somebody the default group paid is placed in the branch: the run of the branch says from where.
    place(&w, branch, w.people[1], "2027-02").await;
    let of_branch = w.open(branch, "2027-02").await;
    w.calculate(of_branch).await;
    sql(
        &w,
        "INSERT INTO payroll_pay_group_members (tenant_id, employee_id, legal_entity_id, pay_group_id, from_month) \
         SELECT tenant_id, $1, legal_entity_id, pay_group_id, from_month FROM payroll_pay_group_members",
        w.people[2],
    )
    .await;
    let viewer = manager(&w, branch, GroupRole::RunViewer).await;
    let found = run_added_people::of_run(&w.module, &caller(&w.hr), of_branch)
        .await
        .unwrap();
    assert_eq!(found.items.len(), 1);
    let from = found.items[0].moved_from_group.as_ref().unwrap();
    assert_eq!(from.id, Some(main));
    let found = run_added_people::of_run(&w.module, &caller(&viewer), of_branch)
        .await
        .unwrap();
    let from = found.items[0].moved_from_group.as_ref().unwrap();
    assert_eq!((from.id, &from.name_ar), (None, &None));

    // q1133-6: sent, the run still names who came and says that it is sent.
    let sent = w.open(main, "2027-02").await;
    w.calculate(sent).await;
    payroll::runs::review(&w.module, &caller(&w.hr), &meta(), sent)
        .await
        .unwrap();
    hired(&w, "N4").await;
    assert_eq!(codes(&w.hr, sent).await, ["N4"]);
    assert_eq!(status(sent).await, RunStatus::Reviewed);

    // The run of another group, and another company.
    forbidden(
        run_added_people::of_run(&w.module, &caller(&viewer), run).await,
        "the run of another group",
    );
    let stranger = another_company(&w).await;
    let error = run_added_people::of_run(&w.module, &caller(&stranger), run)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_months_of_an_employee_follow_his_payslips_and_his_placement() {
    let w = world().await;
    let main = w.default_group().await;
    let branch = group(&w, "مجموعة الفرع").await;
    let january = w.open(main, "2027-01").await;
    locked(&w, january).await;
    place(&w, branch, w.people[1], "2027-02").await;
    let february = w.open(branch, "2027-02").await;
    let of = async |by: &Principal, employee: Uuid, from: &str, to: &str| {
        employee_months::of_employee(&w.module, &caller(by), employee, (from, to)).await
    };
    let found = of(&w.hr, w.people[1], "2026-12", "2027-03").await.unwrap();
    assert_eq!(found.employee.employee_code, "E2");
    let months: Vec<(&str, Uuid, Option<Uuid>, bool)> = found
        .items
        .iter()
        .map(|one| {
            (
                one.month.as_str(),
                one.pay_group_id,
                one.run_id,
                one.has_payslip,
            )
        })
        .collect();
    assert_eq!(
        months,
        [
            ("2026-12", main, None, false),
            ("2027-01", main, Some(january), true),
            ("2027-02", branch, Some(february), false),
            ("2027-03", branch, None, false),
        ]
    );
    w.calculate(february).await;
    let found = of(&w.hr, w.people[1], "2027-02", "2027-02").await.unwrap();
    assert!(found.items[0].has_payslip && !found.items[0].left_out);
    // q1133-2: his deductions take all of it. He has a payslip, and the run does not pay him.
    deduct(&w, february, w.people[1], "TRAFFIC_FINE", 500_000).await;
    w.calculate(february).await;
    let found = of(&w.hr, w.people[1], "2027-01", "2027-02").await.unwrap();
    let said: Vec<(bool, bool)> = found
        .items
        .iter()
        .map(|one| (one.has_payslip, one.left_out))
        .collect();
    assert_eq!(said, [(true, false), (true, true)]);

    // A manager of the branch: the months the branch pays him, up to the one it runs next, and nobody else.
    let viewer = manager(&w, branch, GroupRole::RunViewer).await;
    let found = of(&viewer, w.people[1], "2026-12", "2027-03")
        .await
        .unwrap();
    let months: Vec<&str> = found.items.iter().map(|one| one.month.as_str()).collect();
    assert_eq!(months, ["2027-02"]);
    let stranger = another_company(&w).await;
    for (by, employee) in [
        (&viewer, w.people[0]),
        (&stranger, w.people[0]),
        (&w.hr, Uuid::from_u128(1)),
    ] {
        let error = of(by, employee, "2027-01", "2027-02").await.unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound);
    }
    let employee = member(&w, DefaultRole::Employee).await;
    forbidden(
        of(&employee, w.people[1], "2027-01", "2027-02").await,
        "no right to runs",
    );
    refused(
        of(&w.hr, w.people[1], "2025-01", "2027-02").await,
        ErrorCode::ValidationFailed,
        "to",
        "TOO_LONG",
    );
    // He left: the months after his last day are nobody's.
    sql(
        &w,
        "UPDATE employees SET end_date = '2027-02-10', status = 'INACTIVE' WHERE id = $1",
        w.people[2],
    )
    .await;
    let found = of(&w.hr, w.people[2], "2027-01", "2027-03").await.unwrap();
    assert_eq!(found.items.len(), 2);
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_log_of_a_run_says_who_did_what() {
    let w = world().await;
    let main = w.default_group().await;
    w.link(w.people[0], &w.hr).await;
    let run = w.open(main, "2027-01").await;
    let net = w.calculate(run).await.net_total;
    payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    // The approver sends it back with a comment.
    let engine = &w.module.attendance.approvals;
    let request = w.run(run).await.approval_request_id.unwrap();
    let seen = approvals::requests::get(engine, &caller(&w.owner), request)
        .await
        .unwrap();
    let input = DecisionInput {
        decision: Decision::Return,
        activation: seen.request.activation,
        comment: Some("Synthetic comment".into()),
    };
    approvals::requests::decide(engine, &caller(&w.owner), &meta(), request, &input)
        .await
        .unwrap();
    drain(&w).await;
    // Calculated, sent, approved and locked; then opened again with a reason.
    locked(&w, run).await;
    let input = payroll::reopen::PayrollRunReopenInput {
        reason: REASON.into(),
        expected_reopen_count: 0,
        acknowledge_bank_file: false,
    };
    payroll::reopen::reopen(&w.module, &caller(&w.owner), &meta(), run, &input)
        .await
        .unwrap();

    let read = async |by: &Principal| run_activity::of_run(&w.module, &caller(by), run).await;
    let log = read(&w.owner).await.unwrap().items;
    let acts: Vec<Did> = log.iter().rev().map(|item| item.action).collect();
    assert_eq!(
        acts,
        [
            Did::Created,
            Did::Calculated,
            Did::Sent,
            Did::Returned,
            Did::Calculated,
            Did::Sent,
            Did::Approved,
            Did::Locked,
            Did::Reopened,
        ]
    );
    let of = |action: Did| log.iter().rfind(|item| item.action == action).unwrap();
    let calculated = of(Did::Calculated);
    assert_eq!(
        (calculated.people_count, calculated.net_total),
        (Some(3), Some(net))
    );
    assert_eq!(calculated.by.as_ref().unwrap().employee_code, "E1");
    assert_eq!(
        of(Did::Returned).reason.as_deref(),
        Some("Synthetic comment")
    );
    assert_eq!(of(Did::Returned).step, Some(1));
    let reopened = of(Did::Reopened);
    assert_eq!(reopened.reason.as_deref(), Some(REASON));
    assert_eq!(reopened.reason_code.as_deref(), Some("REOPENED_BY_HAND"));
    assert!(log.iter().all(|item| !item.reason_withheld));

    // A viewer of the group sees that something was written, and not what.
    let viewer = manager(&w, main, GroupRole::RunViewer).await;
    let seen = read(&viewer).await.unwrap().items;
    assert_eq!(seen.len(), log.len());
    for item in &seen {
        assert_eq!(item.reason, None);
        let written = matches!(item.action, Did::Returned | Did::Reopened);
        assert_eq!(item.reason_withheld, written, "{:?}", item.action);
    }
    // q1133-8: the payroll manager of another group does not read it.
    let branch = group(&w, "مجموعة الفرع").await;
    let other = manager(&w, branch, GroupRole::PayrollAdmin).await;
    forbidden(read(&other).await, "the log of another group");
    let employee = member(&w, DefaultRole::Employee).await;
    forbidden(read(&employee).await, "no right to runs");
    let stranger = another_company(&w).await;
    assert_eq!(read(&stranger).await.unwrap_err().code, ErrorCode::NotFound);
    w.db.drop_database().await;
}
