//! Somebody joined in a month whose run was locked already (T-0280 S7, migration 0167), against a real PostgreSQL: the first run that
//! covers him proposes what the locked run would have paid, a person decides, and the amount is paid once. E3 joins on the same day at
//! the same pay and is in the locked run: he is the measure of every amount. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod group_world;

use std::sync::Arc;

use access::DefaultRole;
use access::testing::{member_with_role, tenant_with_roles};
use approvals::requests::Decision;
use approvals::stand_in::{DecideForInput, decide_for};
use group_world::*;
use kernel::ErrorCode;
use payroll::late_joiners::{
    self, LateJoinerAttendance, LateJoinerDecision, LateJoinerDecisionInput, LateJoinerProblem,
    LateJoinerTakeBackInput, PayrollLateJoiner,
};
use payroll::payslips::Payslip;
use payroll::reopen::PayrollRunReopenInput;
use payroll::runs::PayrollRun;
use uuid::Uuid;

const WARNING: &str = "JOINED_IN_CLOSED_MONTH";
const LINE: &str = "EARLIER_MONTH_PAY";
const REASON: &str = "Paid in cash on his first day";

/// E3 joined on 21 January 2027, so January pays him a part; January is locked, and then somebody is entered who joined with him.
async fn joined(w: &World) -> (PayrollRun, Uuid) {
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET hire_date = DATE '2027-01-21' WHERE id = $1")
        .bind(w.people[2])
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE contracts SET housing_allowance = 110000 WHERE employee_id = $1")
        .bind(w.people[2])
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let january = w.open(w.default_group().await, "2027-01").await;
    let january = locked(w, january).await;

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let late: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, family_name_en, \
         nationality, gender, hire_date, legal_entity_id) VALUES ($1, 'E4', 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', \
         DATE '2027-01-21', $2) RETURNING id",
    )
    .bind(t)
    .bind(w.entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
         housing_allowance) VALUES ($1, $2, 'INDEFINITE', DATE '2027-01-21', 48, 450000, 110000)",
    )
    .bind(t)
    .bind(late)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    (january, late)
}

async fn payslip(w: &World, run: Uuid, employee: Uuid) -> Payslip {
    payroll::payslips::get(&w.module, &caller(&w.hr), run, employee)
        .await
        .unwrap()
}

/// What the lines of the earlier month pay, and whether the payslip still asks for a decision.
fn earlier(slip: &Payslip) -> (i64, bool) {
    let lines = slip.lines.iter().filter(|line| line.code == LINE);
    let paid = lines
        .inspect(|line| assert_eq!(line.earlier_month.as_ref().unwrap().month, "2027-01"))
        .map(|line| line.amount)
        .sum();
    (paid, slip.warnings.iter().any(|one| one == WARNING))
}

async fn list(w: &World, run: Uuid) -> Vec<PayrollLateJoiner> {
    late_joiners::list(&w.module, &caller(&w.hr), run)
        .await
        .unwrap()
        .items
}

fn pay(check: Option<String>) -> LateJoinerDecisionInput {
    LateJoinerDecisionInput {
        decision: LateJoinerDecision::Pay,
        check,
        reason: None,
    }
}

fn otherwise(reason: &str) -> LateJoinerDecisionInput {
    LateJoinerDecisionInput {
        decision: LateJoinerDecision::PaidOtherwise,
        check: None,
        reason: Some(reason.into()),
    }
}

async fn decide(
    w: &World,
    at: (Uuid, Uuid),
    input: &LateJoinerDecisionInput,
) -> Result<PayrollLateJoiner, kernel::AppError> {
    late_joiners::decide(&w.module, &caller(&w.hr), &meta(), at, input).await
}

async fn take_back(
    w: &World,
    at: (Uuid, Uuid),
) -> Result<Vec<PayrollLateJoiner>, kernel::AppError> {
    let input = LateJoinerTakeBackInput {
        reason: "Decided for the wrong person".into(),
    };
    late_joiners::take_back(&w.module, &caller(&w.hr), &meta(), at, &input)
        .await
        .map(|list| list.items)
}

/// Proposed, decided, paid by the next run with what the locked run would have paid, and by no run after it.
#[tokio::test]
async fn the_month_he_joined_in_is_paid_once_by_the_next_run() {
    let w = world().await;
    let (january, late) = joined(&w).await;
    let group = w.default_group().await;
    let february = w.open(group, "2027-02").await;
    w.calculate(february).await;
    let before = payslip(&w, february, late).await;
    assert_eq!(earlier(&before), (0, true));
    let measure = payslip(&w, february, w.people[2]).await;
    assert_eq!(earlier(&measure), (0, false));

    let proposed = list(&w, february).await;
    let [one] = &proposed[..] else {
        panic!("{proposed:?}")
    };
    let twin = payslip(&w, january.id, w.people[2]).await;
    assert_eq!(one.employee.id, late);
    assert_eq!(
        (one.closed_run_id, one.month.as_str(), one.employed_days),
        (january.id, "2027-01", i64::from(twin.employed_days))
    );
    assert_eq!(one.attendance, Some(LateJoinerAttendance::NoSheet));
    assert_eq!((one.problem, &one.decision), (None, &None));
    assert!(twin.gross_amount.halalas() > 0);
    assert_eq!(one.total, twin.gross_amount);
    let codes: Vec<&str> = one.items.iter().map(|item| item.code.as_str()).collect();
    assert_eq!(codes, ["BASIC", "HOUSING"]);

    let at = (february, late);
    refused(
        decide(&w, at, &pay(None)).await,
        ErrorCode::ValidationFailed,
        "check",
        "REQUIRED",
    );
    let old = decide(&w, at, &pay(Some("old".into()))).await;
    refused(old, ErrorCode::Conflict, "check", "CHANGED");
    let somebody_else = (february, w.people[0]);
    refused(
        decide(&w, somebody_else, &pay(one.check.clone())).await,
        ErrorCode::Conflict,
        "employee_id",
        "NOT_A_LATE_JOINER",
    );
    let decided = decide(&w, at, &pay(one.check.clone())).await.unwrap();
    let decision = decided.decision.unwrap();
    assert_eq!(decision.decision, LateJoinerDecision::Pay);
    assert_eq!(
        (decision.paid_in_run_id, decision.can_take_back),
        (None, true)
    );
    assert_eq!((decided.total, decided.check), (one.total, None));
    assert!(w.run(february).await.needs_recalculation);
    let again = decide(&w, at, &pay(one.check.clone())).await;
    refused(again, ErrorCode::Conflict, "decision", "DECIDED");

    w.calculate(february).await;
    let slip = payslip(&w, february, late).await;
    assert_eq!(earlier(&slip), (twin.gross_amount.halalas(), false));
    assert_eq!(
        slip.gross_amount.halalas() - before.gross_amount.halalas(),
        twin.gross_amount.halalas()
    );
    let shown = list(&w, february).await;
    let decision = shown[0].decision.as_ref().unwrap();
    assert_eq!(
        (decision.paid_in_run_id, decision.can_take_back),
        (Some(february), true)
    );

    // January would pay him as well: it stays locked, in the service and in the database.
    let reopen = PayrollRunReopenInput {
        reason: "Somebody was forgotten".into(),
        expected_reopen_count: 0,
        acknowledge_bank_file: true,
    };
    let reopened =
        payroll::reopen::reopen(&w.module, &caller(&w.owner), &meta(), january.id, &reopen).await;
    refused(reopened, ErrorCode::Conflict, "run", "RUN_HAS_LATE_JOINERS");
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let direct = sqlx::query("UPDATE payroll_runs SET status = 'CALCULATED' WHERE id = $1")
        .bind(january.id)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    let direct = direct.as_database_error().unwrap();
    assert_eq!(direct.code().as_deref(), Some("23514"));
    tx.rollback().await.unwrap();

    locked(&w, february).await;
    assert_eq!(
        earlier(&payslip(&w, february, late).await).0,
        twin.gross_amount.halalas()
    );
    assert!(
        !list(&w, february).await[0]
            .decision
            .as_ref()
            .unwrap()
            .can_take_back
    );
    let sent = take_back(&w, at).await;
    refused(sent, ErrorCode::Conflict, "status", "IN_SENT_RUN");
    let closed = decide(&w, at, &otherwise(REASON)).await;
    refused(closed, ErrorCode::Conflict, "status", "RUN_NOT_OPEN");
    let march = w.open(group, "2027-03").await;
    w.calculate(march).await;
    assert_eq!(earlier(&payslip(&w, march, late).await), (0, false));
    assert!(list(&w, march).await.is_empty());
    w.db.drop_database().await;
}

/// Paid otherwise pays nothing and asks no more; taken back, the month is proposed again; a payment is taken back as well.
#[tokio::test]
async fn a_decision_can_be_taken_back_until_the_run_is_sent() {
    let w = world().await;
    let (_, late) = joined(&w).await;
    let february = w.open(w.default_group().await, "2027-02").await;
    let at = (february, late);
    let nothing = take_back(&w, at).await.unwrap_err();
    assert_eq!(nothing.code, ErrorCode::NotFound);
    refused(
        decide(&w, at, &otherwise("  short  ")).await,
        ErrorCode::ValidationFailed,
        "reason",
        "LENGTH",
    );
    let decided = decide(&w, at, &otherwise(REASON)).await.unwrap();
    let decision = decided.decision.unwrap();
    assert_eq!(decision.reason.as_deref(), Some(REASON));
    w.calculate(february).await;
    assert_eq!(earlier(&payslip(&w, february, late).await), (0, false));

    let proposed = take_back(&w, at).await.unwrap();
    assert!(proposed[0].decision.is_none());
    assert!(w.run(february).await.needs_recalculation);
    let check = proposed[0].check.clone();
    decide(&w, at, &pay(check)).await.unwrap();
    w.calculate(february).await;
    let paid = earlier(&payslip(&w, february, late).await).0;
    assert_eq!(paid, proposed[0].total.halalas());
    take_back(&w, at).await.unwrap();
    w.calculate(february).await;
    assert_eq!(earlier(&payslip(&w, february, late).await), (0, true));

    // Neither reason is in the audit log.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT action || coalesce(before_data::text, '') || coalesce(after_data::text, '') FROM audit_events \
         WHERE action LIKE 'payroll.late_joiner.%'",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(rows.len(), 4, "{rows:?}");
    assert!(
        rows.iter()
            .all(|row| !row.contains(REASON) && !row.contains("wrong person"))
    );
    tx.rollback().await.unwrap();
    w.db.drop_database().await;
}

/// The run that pays it is deleted: it is owed again, and the next one pays it.
#[tokio::test]
async fn a_deleted_run_leaves_the_month_owed() {
    let w = world().await;
    let (_, late) = joined(&w).await;
    let group = w.default_group().await;
    let february = w.open(group, "2027-02").await;
    let check = list(&w, february).await[0].check.clone();
    let decided = decide(&w, (february, late), &pay(check)).await.unwrap();
    w.calculate(february).await;
    let hr = caller(&w.hr);
    let would = payroll::run_delete::preview(&w.module, &hr, february)
        .await
        .unwrap();
    assert_eq!(would.late_joiners, 1);
    payroll::run_delete::delete(&w.module, &hr, &meta(), february)
        .await
        .unwrap();
    let again = w.open(group, "2027-02").await;
    let shown = list(&w, again).await;
    assert_eq!(shown[0].decision.as_ref().unwrap().paid_in_run_id, None);
    w.calculate(again).await;
    let paid = earlier(&payslip(&w, again, late).await).0;
    assert_eq!(paid, decided.total.halalas());
    w.db.drop_database().await;
}

/// The worker calculates a run with its own database role.
#[tokio::test]
async fn the_worker_pays_it_too() {
    let w = world().await;
    let (_, late) = joined(&w).await;
    let february = w.open(w.default_group().await, "2027-02").await;
    let check = list(&w, february).await[0].check.clone();
    let decided = decide(&w, (february, late), &pay(check)).await.unwrap();
    queued(&w, payroll::run_operations::RunAction::Calculate, february).await;
    let paid = earlier(&payslip(&w, february, late).await).0;
    assert_eq!(paid, decided.total.halalas());
    w.db.drop_database().await;
}

/// He was in another legal entity in that month, which owes it to him: this run never pays it, and HR says how he was paid.
#[tokio::test]
async fn the_month_of_another_legal_entity_is_named_and_not_paid() {
    let w = world().await;
    let (january, late) = joined(&w).await;
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let other: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة أخرى', 'Other') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    // As `people::employees::update` writes a move.
    sqlx::query(
        "INSERT INTO employment_events (tenant_id, employee_id, event_type, effective_date, changes) \
         VALUES ($1, $2, 'TRANSFER', DATE '2027-02-10', jsonb_build_array(jsonb_build_object('field', 'legal_entity_id', \
         'before', $3::uuid, 'after', $4::uuid)))",
    )
    .bind(t)
    .bind(late)
    .bind(w.entity)
    .bind(other)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE employees SET legal_entity_id = $2 WHERE id = $1")
        .bind(late)
        .bind(other)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let group = payroll::pay_groups::list(&w.module, &caller(&w.hr), Some(other))
        .await
        .unwrap()
        .items[0]
        .id;
    let february = w.open(group, "2027-02").await;
    let shown = list(&w, february).await;
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].closed_run_id, january.id);
    assert_eq!(
        (shown[0].problem, shown[0].total.halalas(), &shown[0].check),
        (Some(LateJoinerProblem::OtherLegalEntity), 0, &None)
    );
    let at = (february, late);
    let error = decide(&w, at, &pay(Some("x".into()))).await.unwrap_err();
    let details: Vec<(&str, &str)> = error
        .details
        .iter()
        .map(|one| (one.field.as_str(), one.code.as_str()))
        .collect();
    assert_eq!(
        details,
        [
            ("decision", "CANNOT_BE_WORKED_OUT"),
            ("problem", "OTHER_LEGAL_ENTITY")
        ]
    );
    decide(&w, at, &otherwise(REASON)).await.unwrap();
    w.calculate(february).await;
    assert_eq!(earlier(&payslip(&w, february, late).await), (0, false));
    w.db.drop_database().await;
}

/// A trial run proposes nothing; who was paid in January, or joined while January is open, is no such person.
#[tokio::test]
async fn nobody_is_proposed_without_a_closed_month() {
    let w = world().await;
    let (_, late) = joined(&w).await;
    let group = w.default_group().await;
    let input = payroll::pay_groups::PayGroupRunInput {
        month: "2027-02".into(),
        is_trial: true,
    };
    let hr = caller(&w.hr);
    let trial = payroll::pay_groups::create_run(&w.module, &hr, &meta(), group, &input)
        .await
        .unwrap()
        .id;
    w.calculate(trial).await;
    assert!(list(&w, trial).await.is_empty());
    assert_eq!(earlier(&payslip(&w, trial, late).await), (0, false));
    refused(
        decide(&w, (trial, late), &otherwise(REASON)).await,
        ErrorCode::Conflict,
        "status",
        "TRIAL_RUN",
    );

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET hire_date = DATE '2026-12-21' WHERE id = $1")
        .bind(late)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let february = w.open(group, "2027-02").await;
    assert!(
        list(&w, february).await.is_empty(),
        "one month back and no more"
    );
    w.db.drop_database().await;
}

/// The rights of the amounts of a run, never about oneself, never from another company.
#[tokio::test]
async fn who_may_decide() {
    let w = world().await;
    let (_, late) = joined(&w).await;
    let february = w.open(w.default_group().await, "2027-02").await;
    let at = (february, late);
    let check = list(&w, february).await[0].check.clone();
    let wanted = LateJoinerTakeBackInput {
        reason: REASON.into(),
    };
    for (role, reads) in [
        (DefaultRole::HrOfficer, true),
        (DefaultRole::Manager, false),
        (DefaultRole::Employee, false),
    ] {
        let who = member(&w, role).await;
        let by = caller(&who);
        let what = format!("{role:?}");
        let answer = late_joiners::list(&w.module, &by, february).await;
        if reads {
            assert_eq!(answer.unwrap().items.len(), 1, "{what}");
        } else {
            forbidden(answer, &what);
        }
        let paid = pay(check.clone());
        forbidden(
            late_joiners::decide(&w.module, &by, &meta(), at, &paid).await,
            &what,
        );
        forbidden(
            late_joiners::take_back(&w.module, &by, &meta(), at, &wanted).await,
            &what,
        );
    }
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let elsewhere = tenant_with_roles(migrator, app, &REGISTRY).await;
    let stranger = member_with_role(migrator, app, elsewhere, DefaultRole::Owner).await;
    let by = caller(&stranger);
    let answers = [
        late_joiners::list(&w.module, &by, february).await.err(),
        late_joiners::decide(&w.module, &by, &meta(), at, &pay(check.clone()))
            .await
            .err(),
        late_joiners::take_back(&w.module, &by, &meta(), at, &wanted)
            .await
            .err(),
    ];
    for answer in answers {
        assert_eq!(answer.unwrap().code, ErrorCode::NotFound);
    }

    let himself = member(&w, DefaultRole::HrAdmin).await;
    w.link(late, &himself).await;
    let by = caller(&himself);
    forbidden(
        late_joiners::decide(&w.module, &by, &meta(), at, &pay(check.clone())).await,
        "his own pay",
    );
    // The account owner has the rights of HR here.
    late_joiners::decide(&w.module, &caller(&w.owner), &meta(), at, &pay(check))
        .await
        .unwrap();
    w.db.drop_database().await;
}

/// Who decided that the run pays it does not approve the run in somebody's place.
#[tokio::test]
async fn whoever_decided_never_approves_the_run_in_a_place() {
    let w = world().await;
    let (_, late) = joined(&w).await;
    let february = w.open(w.default_group().await, "2027-02").await;
    let check = list(&w, february).await[0].check.clone();
    let decider = member(&w, DefaultRole::HrAdmin).await;
    let other = member(&w, DefaultRole::HrAdmin).await;
    let (at, paid) = ((february, late), pay(check));
    late_joiners::decide(&w.module, &caller(&decider), &meta(), at, &paid)
        .await
        .unwrap();
    w.calculate(february).await;
    let sent = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), february)
        .await
        .unwrap();
    let id = sent.approval_request_id.unwrap();
    let engine = w.module.attendance.approvals.clone();
    let engine = engine.with_stand_in_guard(Arc::new(payroll::stand_in::PreparersGuard));
    let seen = approvals::requests::get(&engine, &caller(&other), id)
        .await
        .unwrap();
    let decision = DecideForInput {
        decision: Decision::Approve,
        activation: seen.request.activation,
        reason: "Synthetic: the owner is travelling".into(),
    };
    let refused = decide_for(&engine, &caller(&decider), &meta(), id, &decision)
        .await
        .unwrap_err();
    assert_eq!(refused.details[0].code, "PREPARED_THE_RUN");
    decide_for(&engine, &caller(&other), &meta(), id, &decision)
        .await
        .unwrap();
    w.db.drop_database().await;
}

/// Two at once: one decision stands, and the other hears it.
#[tokio::test]
async fn of_two_decisions_at_once_one_stands() {
    let w = world().await;
    let (_, late) = joined(&w).await;
    let february = w.open(w.default_group().await, "2027-02").await;
    let check = list(&w, february).await[0].check.clone();
    let (one, other) = (pay(check), otherwise(REASON));
    let at = (february, late);
    let (one, other) = tokio::join!(decide(&w, at, &one), decide(&w, at, &other));
    assert!(one.is_ok() != other.is_ok(), "{one:?} {other:?}");
    let lost = one.and(other);
    refused(lost, ErrorCode::Conflict, "decision", "DECIDED");
    assert_eq!(list(&w, february).await.len(), 1);
    w.db.drop_database().await;
}
