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
use kernel::{ErrorCode, Money};
use payroll::late_joiners::{
    self, LateJoinerAttendance, LateJoinerDecision, LateJoinerDecisionInput, LateJoinerProblem,
    LateJoinerTakeBackInput, OwedEarlierMonth, OwedEarlierMonthState, PayrollLateJoiner,
    SettlementAnswer,
};
use payroll::payslips::Payslip;
use payroll::reopen::PayrollRunReopenInput;
use payroll::runs::PayrollRun;
use payroll::salary::{self, EmployeeSalaryChangeInput};
use payroll::salary_preview::{self, NotCalculatedReason};
use uuid::Uuid;

const WARNING: &str = "JOINED_IN_CLOSED_MONTH";
const LINE: &str = "EARLIER_MONTH_PAY";
const REASON: &str = "Paid in cash on his first day";

/// E3 joined on 21 January 2027, so January pays him a part; January is locked, and then somebody is entered who joined with him.
async fn joined(w: &World) -> (PayrollRun, Uuid) {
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
    (january, enter(w).await)
}

/// E4, who joined with E3 at the same pay.
async fn enter(w: &World) -> Uuid {
    enter_as(w, "E4").await
}

async fn enter_as(w: &World, code: &str) -> Uuid {
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let late: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, family_name_en, \
         nationality, gender, hire_date, legal_entity_id) VALUES ($1, $3, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', \
         DATE '2027-01-21', $2) RETURNING id",
    )
    .bind(t)
    .bind(w.entity)
    .bind(code)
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
    late
}

async fn hired(w: &World, employee: Uuid, day: &str) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET hire_date = $2::date WHERE id = $1")
        .bind(employee)
        .bind(day)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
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
        month: "2027-01".into(),
        decision: LateJoinerDecision::Pay,
        check,
        reason: None,
    }
}

fn otherwise(reason: &str) -> LateJoinerDecisionInput {
    LateJoinerDecisionInput {
        month: "2027-01".into(),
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
        month: "2027-01".into(),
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
    refused(sent, ErrorCode::Conflict, "status", "RUN_NOT_OPEN");
    let closed = decide(&w, at, &otherwise(REASON)).await;
    refused(closed, ErrorCode::Conflict, "status", "RUN_NOT_OPEN");
    let march = w.open(group, "2027-03").await;
    w.calculate(march).await;
    assert_eq!(earlier(&payslip(&w, march, late).await), (0, false));
    assert!(list(&w, march).await.is_empty());
    let sent = take_back(&w, (march, late)).await;
    refused(sent, ErrorCode::Conflict, "status", "IN_SENT_RUN");

    // A raise from before all of it: January was paid, with February's run, and its difference is not worked out.
    let first = kernel::CivilDate::from_naive("2027-01-21".parse().unwrap());
    let now = salary::salary_on(&w.module, &caller(&w.hr), late, Some(first))
        .await
        .unwrap();
    let raise = EmployeeSalaryChangeInput {
        effective_from: now.on,
        basic_salary: kernel::Money::from_halalas(500_000),
        housing_allowance: now.housing_allowance,
        other_allowances: now.other_allowances,
        allowances: Vec::new(),
        reason: String::new(),
        expected_version: now.version,
        keep_later_changes: false,
        check: None,
        kind: None,
        past_not_paid: None,
    };
    let owed = salary_preview::preview(&w.module, &caller(&w.hr), late, &raise)
        .await
        .unwrap();
    let left_out: Vec<_> = owed
        .not_calculated
        .iter()
        .map(|one| (one.month.as_str(), one.reason))
        .collect();
    assert_eq!(
        left_out,
        [("2027-01", NotCalculatedReason::PaidWithLaterRun)]
    );
    w.db.drop_database().await;
}

/// Nobody read the warning in February, and the run was locked: March asks again for January, and pays it. April has nothing left.
#[tokio::test]
async fn an_undecided_month_comes_back_until_somebody_decides() {
    let w = world().await;
    let (january, late) = joined(&w).await;
    let group = w.default_group().await;
    let twin = payslip(&w, january.id, w.people[2]).await;
    let february = w.open(group, "2027-02").await;
    locked(&w, february).await;
    assert_eq!(earlier(&payslip(&w, february, late).await), (0, true));
    assert!(
        list(&w, february).await.is_empty(),
        "nothing to decide there"
    );

    let march = w.open(group, "2027-03").await;
    w.calculate(march).await;
    assert_eq!(earlier(&payslip(&w, march, late).await), (0, true));
    let shown = list(&w, march).await;
    assert_eq!((shown.len(), shown[0].month.as_str()), (1, "2027-01"));
    assert_eq!(shown[0].closed_run_id, january.id);
    assert_eq!(shown[0].total, twin.gross_amount);
    let check = shown[0].check.clone();
    decide(&w, (march, late), &pay(check)).await.unwrap();
    locked(&w, march).await;
    let paid = twin.gross_amount.halalas();
    assert_eq!(earlier(&payslip(&w, march, late).await), (paid, false));

    let april = w.open(group, "2027-04").await;
    w.calculate(april).await;
    assert_eq!(earlier(&payslip(&w, april, late).await), (0, false));
    assert!(list(&w, april).await.is_empty());
    w.db.drop_database().await;
}

/// He joined in January and was entered when February was locked too: each month is a row of its own, decided on its own.
#[tokio::test]
async fn every_month_since_he_joined_is_proposed() {
    let w = world().await;
    let (january, _) = joined(&w).await;
    let group = w.default_group().await;
    let february = w.open(group, "2027-02").await;
    locked(&w, february).await;
    let late = enter_as(&w, "E5").await;
    let march = w.open(group, "2027-03").await;
    let rows = list(&w, march).await;
    let his: Vec<&PayrollLateJoiner> = rows.iter().filter(|one| one.employee.id == late).collect();
    let [first, second] = his[..] else {
        panic!("{rows:?}")
    };
    assert_eq!(
        (first.month.as_str(), first.closed_run_id),
        ("2027-01", january.id)
    );
    assert_eq!(
        (second.month.as_str(), second.closed_run_id),
        ("2027-02", february)
    );
    let full = payslip(&w, february, w.people[2]).await;
    assert_eq!(second.total, full.gross_amount);
    let at = (march, late);
    let wrong_month = LateJoinerDecisionInput {
        month: "2027-02".into(),
        ..pay(first.check.clone())
    };
    refused(
        decide(&w, at, &wrong_month).await,
        ErrorCode::Conflict,
        "check",
        "CHANGED",
    );
    let both = [pay(first.check.clone()), {
        let check = second.check.clone();
        LateJoinerDecisionInput {
            month: "2027-02".into(),
            ..pay(check)
        }
    }];
    decide(&w, at, &both[0]).await.unwrap();
    w.calculate(march).await;
    let slip = payslip(&w, march, late).await;
    assert!(slip.warnings.iter().any(|one| one == WARNING));
    decide(&w, at, &both[1]).await.unwrap();
    w.calculate(march).await;
    let slip = payslip(&w, march, late).await;
    assert!(slip.warnings.iter().all(|one| one != WARNING));
    let paid: i64 = slip
        .lines
        .iter()
        .filter(|line| line.code == LINE)
        .map(|line| line.amount)
        .sum();
    assert_eq!(paid, first.total.halalas() + second.total.halalas());
    w.db.drop_database().await;
}

/// Two open runs cover him, as the release before months had an order left them: calculated at once and again, one of them pays it.
#[tokio::test]
async fn two_open_runs_pay_it_once() {
    let w = world().await;
    let (_, late) = joined(&w).await;
    let group = w.default_group().await;
    let february = w.open(group, "2027-02").await;
    let check = list(&w, february).await[0].check.clone();
    let decided = decide(&w, (february, late), &pay(check)).await.unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let march: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_runs (tenant_id, legal_entity_id, pay_group_id, period_start, period_end, created_by_membership_id) \
         VALUES ($1, $2, $3, DATE '2027-03-01', DATE '2027-03-31', $4) RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.entity)
    .bind(group)
    .bind(w.hr.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    for _ in 0..3 {
        tokio::join!(w.calculate(february), w.calculate(march));
        let paid = [
            earlier(&payslip(&w, february, late).await),
            earlier(&payslip(&w, march, late).await),
        ];
        assert_eq!(paid[0].0 + paid[1].0, decided.total.halalas(), "{paid:?}");
        assert!(paid.iter().any(|one| one.0 == 0), "{paid:?}");
        assert!(paid.iter().all(|one| !one.1), "{paid:?}");
    }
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
    // Not even SQL of the runtime role makes it stand again (0171).
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let revived = sqlx::query(
        "UPDATE payroll_late_joiners SET taken_back_at = NULL, taken_back_by_membership_id = NULL, taken_back_reason = NULL \
         WHERE employee_id = $1",
    )
    .bind(late)
    .execute(&mut *tx)
    .await
    .unwrap_err();
    let revived = revived.as_database_error().unwrap();
    assert_eq!(revived.code().as_deref(), Some("23514"));
    assert!(revived.message().contains("taken back"));
    tx.rollback().await.unwrap();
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

/// A month without a locked run or more than twelve months back is not proposed. (After a locked run no trial run
/// can be opened, so none ever has somebody to propose.)
#[tokio::test]
async fn nobody_is_proposed_without_a_closed_month() {
    let w = world().await;
    let (_, late) = joined(&w).await;
    let group = w.default_group().await;
    hired(&w, late, "2026-12-21").await;
    let february = w.open(group, "2027-02").await;
    let shown = list(&w, february).await;
    assert_eq!(
        (shown.len(), shown[0].month.as_str(), shown[0].employed_days),
        (1, "2027-01", 31),
        "December has no run"
    );
    hired(&w, late, "2026-01-31").await;
    assert!(
        list(&w, february).await.is_empty(),
        "twelve months back and no more"
    );
    hired(&w, late, "2026-02-01").await;
    assert_eq!(list(&w, february).await.len(), 1);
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
        month: "2027-01".into(),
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

async fn execute(w: &World, sql: &'static str, employee: Uuid) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let done = sqlx::query(sql).bind(employee).execute(&mut *tx).await;
    assert_eq!(done.unwrap().rows_affected(), 1);
    tx.commit().await.unwrap();
}

async fn owed(w: &World, employee: Uuid) -> Vec<OwedEarlierMonth> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let owed = late_joiners::owed_to(&mut tx, employee).await.unwrap();
    tx.rollback().await.unwrap();
    owed
}

/// He left before anybody decided: no run covers him, and those of his group go on naming him until somebody says how he was paid.
/// Then no later run has the month, and the locked one stays locked.
#[tokio::test]
async fn whoever_left_is_named_until_somebody_answers() {
    let w = world().await;
    let (january, late) = joined(&w).await;
    let group = w.default_group().await;
    let twin = payslip(&w, january.id, w.people[2]).await;
    execute(
        &w,
        "UPDATE employees SET status = 'INACTIVE', end_date = DATE '2027-02-15' WHERE id = $1",
        late,
    )
    .await;
    let february = w.open(group, "2027-02").await;
    assert_eq!(
        list(&w, february).await[0].left_on,
        None,
        "it still pays him"
    );
    locked(&w, february).await;

    let march = w.open(group, "2027-03").await;
    w.calculate(march).await;
    let other = group_of(&w, late, "2027-04-01").await;
    let rows = list(&w, march).await;
    let [one] = &rows[..] else { panic!("{rows:?}") };
    assert_eq!((one.employee.id, one.month.as_str()), (late, "2027-01"));
    assert_eq!(
        one.left_on.map(|day| day.to_string()).as_deref(),
        Some("2027-02-15")
    );
    assert_eq!(
        (one.problem, &one.check),
        (Some(LateJoinerProblem::Left), &None)
    );
    assert_eq!(one.total, twin.gross_amount);
    let at = (march, late);
    let error = decide(&w, at, &pay(Some("x".into()))).await.unwrap_err();
    assert_eq!(error.details[1].code, "LEFT");
    let undecided = OwedEarlierMonth {
        month: "2027-01".into(),
        closed_run_id: january.id,
        state: OwedEarlierMonthState::Undecided,
        amount: None,
        run_id: None,
        decision_id: None,
    };
    assert_eq!(owed(&w, late).await, std::slice::from_ref(&undecided));

    decide(&w, at, &otherwise(REASON)).await.unwrap();
    assert!(owed(&w, late).await.is_empty());
    let back = take_back(&w, at).await.unwrap();
    assert_eq!(back[0].left_on, one.left_on);
    assert_eq!(owed(&w, late).await, [undecided]);
    decide(&w, at, &otherwise(REASON)).await.unwrap();
    locked(&w, march).await;

    // Answered for good: April neither offers nor pays it, and January is not opened again.
    let april = w.open(group, "2027-04").await;
    w.calculate(april).await;
    assert!(list(&w, april).await.is_empty());
    let again = decide(&w, (april, late), &pay(Some("x".into()))).await;
    refused(again, ErrorCode::Conflict, "decision", "DECIDED");
    let reopen = PayrollRunReopenInput {
        reason: "Somebody was forgotten".into(),
        expected_reopen_count: 0,
        acknowledge_bank_file: true,
    };
    let reopened =
        payroll::reopen::reopen(&w.module, &caller(&w.owner), &meta(), january.id, &reopen).await;
    refused(reopened, ErrorCode::Conflict, "run", "RUN_HAS_LATE_JOINERS");
    let elsewhere = w.open(other, "2027-04").await;
    assert!(list(&w, elsewhere).await.is_empty());
    w.db.drop_database().await;
}

/// His final settlement pays the month with an addition: no run pays it or takes it back, and without the addition it is proposed again.
#[tokio::test]
async fn what_a_settlement_pays_no_run_pays() {
    let w = world().await;
    let (_, late) = joined(&w).await;
    let february = w.open(w.default_group().await, "2027-02").await;
    let at = (february, late);
    let check = list(&w, february).await[0].check.clone();
    decide(&w, at, &pay(check)).await.unwrap();
    w.calculate(february).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let settlement: Uuid = sqlx::query_scalar(
        "INSERT INTO eos_settlements (tenant_id, employee_id, termination_type, last_working_day, service_days, wage_base, \
         award_amount, leave_encashment, loan_deduction, net_amount, calculation) \
         VALUES ($1, $2, 'RESIGNATION', DATE '2027-02-28', 39, 100, 0, 0, 0, 0, '{}') RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(late)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let decision = late_joiners::owed_to(&mut tx, late).await.unwrap()[0].decision_id;
    let hr = caller(&w.hr);
    let actor = audit::Actor::from_principal(&hr.principal);
    let (by, entry) = ((&actor, w.hr.membership_id), Uuid::now_v7());
    let answer = SettlementAnswer {
        settlement_id: settlement,
        cancelled: &[],
        employee_id: late,
        month: "2027-01",
        paid_by: Some((entry, Money::from_halalas(50_000))),
        reason: REASON,
        replaces: decision,
    };
    // q1111-5: that a run is to pay it is not taken back by somebody who did not see it.
    let unseen = SettlementAnswer {
        replaces: None,
        ..answer
    };
    let refusal = late_joiners::answer_for_settlement(&mut tx, by, &meta(), unseen).await;
    refused(
        refusal,
        ErrorCode::Conflict,
        "replaces",
        "ANSWERED_MEANWHILE",
    );
    // The run that has it is open: the decision is taken back, and the run is calculated again without it.
    late_joiners::answer_for_settlement(&mut tx, by, &meta(), answer)
        .await
        .unwrap();
    let other = SettlementAnswer {
        settlement_id: Uuid::now_v7(),
        ..answer
    };
    let twice = late_joiners::answer_for_settlement(&mut tx, by, &meta(), other).await;
    refused(twice, ErrorCode::Conflict, "month", "NOT_OWED");
    tx.commit().await.unwrap();
    assert!(owed(&w, late).await.is_empty());
    w.calculate(february).await;
    assert_eq!(earlier(&payslip(&w, february, late).await), (0, false));
    let again = decide(&w, at, &otherwise(REASON)).await;
    refused(again, ErrorCode::Conflict, "decision", "DECIDED");
    refused(
        take_back(&w, at).await,
        ErrorCode::Conflict,
        "decision",
        "IN_SETTLEMENT",
    );

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let another = (settlement, Some(Uuid::now_v7()));
    late_joiners::released_by_settlement(&mut tx, by, &meta(), another)
        .await
        .unwrap();
    assert_eq!(
        late_joiners::answered_by(&mut tx, &[settlement])
            .await
            .unwrap()[0]
            .entry_id,
        Some(entry)
    );
    late_joiners::released_by_settlement(&mut tx, by, &meta(), (settlement, Some(entry)))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    w.calculate(february).await;
    assert_eq!(earlier(&payslip(&w, february, late).await), (0, true));
    let rows = list(&w, february).await;
    assert!(rows[0].decision.is_none() && rows[0].check.is_some());
    assert_eq!(owed(&w, late).await.len(), 1);
    w.db.drop_database().await;
}

/// Another pay group of the same legal entity, with `employee` in it from `month` on.
async fn group_of(w: &World, employee: Uuid, month: &str) -> Uuid {
    let other = group(w, "مجموعة أخرى").await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_pay_group_members (tenant_id, legal_entity_id, employee_id, pay_group_id, from_month) \
         VALUES ($1, $2, $3, $4, $5::date)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.entity)
    .bind(employee)
    .bind(other)
    .bind(month)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    other
}

/// For a final settlement: the run that has it is named until it is locked, and nothing is owed after that.
#[tokio::test]
async fn a_settlement_reads_what_is_still_owed() {
    let w = world().await;
    let (january, late) = joined(&w).await;
    assert_eq!(
        owed(&w, late).await[0].state,
        OwedEarlierMonthState::Undecided
    );
    let february = w.open(w.default_group().await, "2027-02").await;
    let check = list(&w, february).await[0].check.clone();
    let decided = decide(&w, (february, late), &pay(check)).await.unwrap();
    let decision_id = owed(&w, late).await[0].decision_id;
    assert!(decision_id.is_some());
    let wanted = |run_id| OwedEarlierMonth {
        month: "2027-01".into(),
        closed_run_id: january.id,
        state: OwedEarlierMonthState::DecidedNotPaid,
        amount: Some(decided.total),
        run_id,
        decision_id,
    };
    assert_eq!(owed(&w, late).await, [wanted(None)]);
    w.calculate(february).await;
    assert_eq!(owed(&w, late).await, [wanted(Some(february))]);
    // q1111-1: a run that was sent or approved can still be sent back; the month is paid once the run is locked.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for status in ["REVIEWED", "APPROVED"] {
        sqlx::query("UPDATE payroll_runs SET status = $2 WHERE id = $1")
            .bind(february)
            .bind(status)
            .execute(&mut *tx)
            .await
            .unwrap();
        let waiting = OwedEarlierMonth {
            state: OwedEarlierMonthState::RunNotLocked,
            ..wanted(Some(february))
        };
        assert_eq!(
            late_joiners::owed_to(&mut tx, late).await.unwrap(),
            [waiting]
        );
    }
    tx.rollback().await.unwrap();
    locked(&w, february).await;
    assert!(owed(&w, late).await.is_empty());
    assert!(owed(&w, w.people[2]).await.is_empty());
    w.db.drop_database().await;
}

/// His pay or his first day changed after somebody decided: the amount that was shown is paid by no run, which says so, until the
/// month is decided again. A run that was calculated before the change is not sent.
#[tokio::test]
async fn a_month_that_changed_after_the_decision_is_decided_again() {
    let w = world().await;
    let (_, late) = joined(&w).await;
    let february = w.open(w.default_group().await, "2027-02").await;
    let at = (february, late);
    let check = list(&w, february).await[0].check.clone();
    let first = decide(&w, at, &pay(check)).await.unwrap();
    assert!(!first.decision.unwrap().changed);

    execute(
        &w,
        "UPDATE contracts SET basic_salary = 600000 WHERE employee_id = $1",
        late,
    )
    .await;
    let shown = list(&w, february).await;
    assert!(shown[0].decision.as_ref().unwrap().changed);
    assert_eq!(shown[0].total, first.total, "what was decided");
    w.calculate(february).await;
    assert_eq!(earlier(&payslip(&w, february, late).await), (0, true));

    let proposed = take_back(&w, at).await.unwrap();
    assert!(proposed[0].total > first.total);
    let second = decide(&w, at, &pay(proposed[0].check.clone())).await;
    assert!(!second.unwrap().decision.unwrap().changed);
    w.calculate(february).await;
    let paid = (proposed[0].total.halalas(), false);
    assert_eq!(earlier(&payslip(&w, february, late).await), paid);

    hired(&w, late, "2027-01-25").await;
    let sent = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), february).await;
    refused(sent, ErrorCode::Conflict, "run", "INPUTS_CHANGED");
    w.calculate(february).await;
    assert_eq!(earlier(&payslip(&w, february, late).await), (0, true));
    hired(&w, late, "2027-01-21").await;

    // What changes after the run was locked changes nothing in it.
    locked(&w, february).await;
    hired(&w, late, "2027-01-25").await;
    assert_eq!(earlier(&payslip(&w, february, late).await), paid);
    assert!(
        !list(&w, february).await[0]
            .decision
            .as_ref()
            .unwrap()
            .changed
    );
    w.db.drop_database().await;
}

/// Taking back is for whoever may decide now: on an open run of the group he is in. His old group's run and a locked one are none.
#[tokio::test]
async fn a_decision_is_taken_back_in_an_open_run_of_his_group() {
    let w = world().await;
    let (january, late) = joined(&w).await;
    let old = w.default_group().await;
    let other = group_of(&w, late, "2027-02-01").await;
    let of_the_old = w.open(old, "2027-02").await;
    let his = w.open(other, "2027-02").await;
    let undecided = list(&w, his).await;
    assert_eq!(undecided[0].closed_run_id, january.id);
    decide(&w, (his, late), &otherwise(REASON)).await.unwrap();

    let error = take_back(&w, (of_the_old, late)).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let closed = take_back(&w, (january.id, late)).await;
    refused(closed, ErrorCode::Conflict, "status", "RUN_NOT_OPEN");
    locked(&w, his).await;
    let closed = take_back(&w, (his, late)).await;
    refused(closed, ErrorCode::Conflict, "status", "RUN_NOT_OPEN");
    assert_eq!(list(&w, his).await.len(), 1, "it stands");
    w.db.drop_database().await;
}

/// T-0278: a new joiner's pay of a closed month and a raise dated in it stand in the salary, each amount in one column, in the answer
/// and in the file. A run calculated before keeps its columns until somebody calculates it again.
#[tokio::test]
async fn the_pay_of_a_closed_month_is_a_part_of_the_salary_in_the_table() {
    use payroll::calc::{JoinerDifference, LineKind};
    use payroll::calculation_settings::{self, CalculationSettingsInput};
    use payroll::columns::{RunColumnGroup, RunColumnPart, RunColumns, run_columns};
    use payroll::run_table::{RunTableColumn, RunTableColumnName, RunTableInput, pdf, xlsx};
    const RAISE: &str = "CORRECTION_ADDED";

    let w = world().await;
    let (_, late) = joined(&w).await;
    let own_lines = CalculationSettingsInput {
        joiner_difference: Some(JoinerDifference::OwnLines),
        ..CalculationSettingsInput::default()
    };
    calculation_settings::set(&w.module, &caller(&w.hr), &meta(), None, &own_lines)
        .await
        .unwrap();
    let february = w.open(w.default_group().await, "2027-02").await;
    let check = list(&w, february).await[0].check.clone();
    decide(&w, (february, late), &pay(check)).await.unwrap();

    // 1,000.00 more basic salary and 300.00 more housing since the first day of January.
    let first = kernel::CivilDate::from_naive("2027-01-01".parse().unwrap());
    let now = salary::salary_on(&w.module, &caller(&w.hr), w.people[0], Some(first))
        .await
        .unwrap();
    let mut raise = EmployeeSalaryChangeInput {
        effective_from: now.on,
        basic_salary: Money::from_halalas(now.basic_salary.halalas() + 100_000),
        housing_allowance: Money::from_halalas(now.housing_allowance.halalas() + 30_000),
        other_allowances: now.other_allowances,
        allowances: Vec::new(),
        reason: "Synthetic yearly raise".into(),
        expected_version: now.version,
        keep_later_changes: false,
        check: None,
        kind: None,
        past_not_paid: None,
    };
    let owed = salary_preview::preview(&w.module, &caller(&w.hr), w.people[0], &raise)
        .await
        .unwrap();
    raise.check = Some(owed.check);
    salary::change(&w.module, &caller(&w.hr), &meta(), w.people[0], &raise)
        .await
        .unwrap();
    w.calculate(february).await;

    let read = async || -> RunColumns {
        let read = run_columns(&w.module, &caller(&w.hr), february)
            .await
            .unwrap();
        let of = |wanted: &dyn Fn(RunColumnGroup) -> bool| -> i64 {
            let columns = read.columns.iter().filter(|one| wanted(one.group));
            columns.map(|one| one.amount.halalas()).sum()
        };
        let fixed = of(&|group| group == RunColumnGroup::FixedPay);
        let added = of(&|group| group == RunColumnGroup::Addition);
        let taken = of(&|group| group == RunColumnGroup::Deduction);
        assert_eq!(fixed, read.totals.fixed_pay.halalas());
        assert_eq!(added, read.totals.additions.halalas());
        let run = w.run(february).await;
        assert_eq!(fixed + added, run.gross_total.halalas());
        assert_eq!(fixed + added - taken, run.net_total.halalas());
        read
    };
    let of_earlier =
        |read: &RunColumns| -> Vec<(String, Option<RunColumnPart>, RunColumnGroup, i64)> {
            let columns = read.columns.iter();
            columns
                .filter(|one| [LINE, RAISE].contains(&one.code.as_str()))
                .map(|one| (one.code.clone(), one.part, one.group, one.amount.halalas()))
                .collect()
        };
    let split = read().await;
    let now = of_earlier(&split);
    let keys: Vec<_> = now
        .iter()
        .map(|(code, part, group, _)| (code.as_str(), *part, *group))
        .collect();
    let (basic, allowances) = (RunColumnPart::Basic, RunColumnPart::Allowances);
    let fixed = RunColumnGroup::FixedPay;
    assert_eq!(
        keys,
        [
            (RAISE, Some(basic), fixed),
            (RAISE, Some(allowances), fixed),
            (LINE, Some(basic), fixed),
            (LINE, Some(allowances), fixed),
        ]
    );
    assert_eq!((now[0].3, now[1].3), (100_000, 30_000));
    let named = split.columns.iter().find(|one| one.part == Some(basic));
    assert!(named.unwrap().name_en.ends_with(": basic salary"));

    let calculated_at = w.run(february).await.calculated_at.unwrap();
    let table = |parts: &[Option<RunColumnPart>]| RunTableInput {
        calculated_at,
        employee_ids: vec![late, w.people[0]],
        columns: parts
            .iter()
            .map(|part| RunTableColumn {
                column: RunTableColumnName::Item,
                code: Some(LINE.to_owned()),
                kind: Some(LineKind::Earning),
                loan_type_id: None,
                loan_type_rest: false,
                part: *part,
            })
            .collect(),
        language: None,
    };
    let (by, both) = (caller(&w.hr), table(&[Some(basic), Some(allowances)]));
    xlsx(&w.module, &by, &meta(), february, &both)
        .await
        .unwrap();
    pdf(&w.module, &by, &meta(), february, &both).await.unwrap();
    let whole = xlsx(&w.module, &by, &meta(), february, &table(&[None])).await;
    refused(
        whole.map(|file| file.file_name),
        ErrorCode::ValidationFailed,
        "columns[0]",
        "NOT_IN_RUN",
    );

    // As a payslip calculated before has it: no mark on its lines.
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    for statement in [
        "ALTER TABLE payroll_payslips DISABLE TRIGGER USER",
        "UPDATE payroll_payslips SET lines = (SELECT jsonb_agg(l.line - 'column_part' ORDER BY l.place) \
         FROM jsonb_array_elements(lines) WITH ORDINALITY AS l(line, place)) WHERE lines <> '[]'::jsonb",
        "ALTER TABLE payroll_payslips ENABLE TRIGGER USER",
    ] {
        sqlx::query(statement).execute(&mut *tx).await.unwrap();
    }
    tx.commit().await.unwrap();
    let old = read().await;
    let added = RunColumnGroup::Addition;
    assert_eq!(
        of_earlier(&old),
        [
            (RAISE.to_owned(), None, added, now[0].3 + now[1].3),
            (LINE.to_owned(), None, added, now[2].3 + now[3].3),
        ]
    );
    assert_eq!(
        (old.totals.gross, old.totals.net, old.totals.employer),
        (split.totals.gross, split.totals.net, split.totals.employer)
    );
    xlsx(&w.module, &by, &meta(), february, &table(&[None]))
        .await
        .unwrap();

    w.calculate(february).await;
    assert_eq!(of_earlier(&read().await), now);
    w.db.drop_database().await;
}
