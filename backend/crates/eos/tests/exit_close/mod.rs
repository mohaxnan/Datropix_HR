//! T-0290 S-H (migration 0159): an exit case closes when its settlement is settled, opens again when that payment is undone, and is
//! closed by hand when the employee owes the company. Synthetic data only.

use approvals::requests::{Decision, DecisionInput};
use eos::exit_cases::{ExitCase, ExitCaseEventKind, ExitCaseStatus};
use eos::exit_close::{ExitCloseInput, ExitCloseReason, close};
use eos::settlement_amounts::{self as amounts, SettlementEntryInput};
use jobs::{Registry as JobRegistry, Retry, Worker, WorkerConfig};
use payroll::runs::EntryKind;

use super::*;

async fn read(w: &World, case: Uuid) -> ExitCase {
    eos::exit_cases::get(&w.eos, &caller(&w.hr), case)
        .await
        .unwrap()
}

/// A retirement on 2026-12-20, its case under way and its settlement a draft.
async fn retiring(w: &World, code: &str) -> (Uuid, Uuid, Settlement) {
    let worker = employee(w, code, "INDEFINITE").await;
    let (case, draft) = confirmed_case(w, &retirement(worker)).await;
    (worker, case, draft)
}

fn retirement(employee: Uuid) -> ExitCaseInput {
    case_input(
        employee,
        ExitLegalReason::Retirement,
        ExitInitiatedBy::None,
        day(2026, 12, 1),
        day(2026, 12, 20),
    )
}

/// Takes from the draft until its net is `net`.
async fn with_net(w: &World, draft: &Settlement, net: i64) -> Settlement {
    let hr = caller(&w.hr);
    let items = amounts::offered(&w.eos, &hr, draft.id, EntryKind::Deduction, None).await;
    let taken = SettlementEntryInput {
        kind: EntryKind::Deduction,
        code: items.unwrap().items[0].code.clone(),
        amount: Money::from_halalas(draft.net_amount.halalas() - net),
        note: None,
        payment_way: None,
        idempotency_key: Uuid::now_v7(),
    };
    let after = amounts::add_entry(&w.eos, &hr, &meta(), draft.id, &taken)
        .await
        .unwrap();
    assert_eq!(after.net_amount.halalas(), net);
    after
}

async fn pay(w: &World, settlement: Uuid) -> Uuid {
    let input = transfer(Uuid::now_v7(), "TRF-H");
    let paid = settlement_payments::record(&w.eos, &caller(&w.hr), &meta(), settlement, &input)
        .await
        .unwrap();
    paid.payment.unwrap().id
}

async fn undo(w: &World, settlement: Uuid, payment: Uuid) -> Result<Settlement, AppError> {
    let input = reversal(payment, Uuid::now_v7(), "synthetic wrong record");
    settlement_payments::reverse(&w.eos, &caller(&w.hr), &meta(), settlement, &input).await
}

/// The open cases whose dues are late three weeks after the last day.
async fn overdue(w: &World) -> Vec<Uuid> {
    let later = chrono::DateTime::parse_from_rfc3339("2027-01-10T09:00:00Z").unwrap();
    let clock = std::sync::Arc::new(kernel::FakeClock::new(later.to_utc()));
    let all = eos::exit_list::ExitCaseFilter::default();
    let filter = eos::exit_list::ExitCaseFilter {
        overdue: Some(true),
        ..Default::default()
    };
    let eos = eos::Eos::new(w.db.app_user().clone(), clock);
    let page = kernel::PageRequest::new(None, None).unwrap();
    let found = eos::exit_list::list(&eos, &caller(&w.hr), &filter, &page)
        .await
        .unwrap();
    assert!(found.items.iter().all(|case| case.overdue == Some(true)));
    // The warning of a case follows the same rule.
    let all = eos::exit_list::list(&eos, &caller(&w.hr), &all, &page)
        .await
        .unwrap();
    for case in &all.items {
        let warned = case.warnings.contains(&"PAYMENT_OVERDUE".to_owned());
        assert_eq!(case.overdue, Some(warned));
    }
    found.items.iter().map(|case| case.id).collect()
}

fn kinds(case: &ExitCase) -> Vec<ExitCaseEventKind> {
    case.events.iter().map(|event| event.kind).collect()
}

async fn link(w: &World, employee: Uuid, principal: &Principal) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET membership_id = $2 WHERE id = $1")
        .bind(employee)
        .bind(principal.membership_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// Sends the settlement, the owner approves it, and the worker applies the decision.
async fn send_and_approve(w: &World, settlement: Uuid) {
    let sent = settlements::submit(&w.eos, &caller(&w.hr), &meta(), settlement)
        .await
        .unwrap();
    let engine = &w.eos.approvals;
    let owner = caller(&w.owner);
    let request = sent.approval_request_id.unwrap();
    let detail = approvals::requests::get(engine, &owner, request)
        .await
        .unwrap();
    let input = DecisionInput {
        decision: Decision::Approve,
        activation: detail.request.activation,
        comment: None,
    };
    approvals::requests::decide(engine, &owner, &meta(), request, &input)
        .await
        .unwrap();
    let mut registry = JobRegistry::new();
    registry
        .register_job(
            eos::decision::DECISION_JOB,
            eos::decision::DecisionHandler {
                module: w.eos.clone(),
            },
            jobs::JobOptions::default(),
        )
        .unwrap();
    registry
        .subscribe(
            approvals::REQUEST_APPROVED,
            eos::decision::DECISION_JOB,
            Retry::UpTo(3),
        )
        .unwrap();
    let worker = Worker::new(
        w.db.app_worker().clone(),
        registry,
        WorkerConfig::new("exit-close-test"),
    )
    .unwrap();
    for _ in 0..30 {
        if worker.run_once().await.unwrap() == 0 {
            break;
        }
    }
}

/// Paid: closed, with who did it. Undone: open again, as often as it happens. A person who left with a completed case gets no second
/// one, and his profile still shows the one he left with.
#[tokio::test]
async fn a_case_closes_with_the_payment_and_opens_when_it_is_undone() {
    let w = world().await;
    let hr = caller(&w.hr);
    let clerk = employee(&w, "S801", "INDEFINITE").await;
    link(&w, clerk, &w.hr).await;
    let (worker, case, draft) = retiring(&w, "S802").await;
    confirm_row(&w, draft.id).await;
    assert_eq!(read(&w, case).await.status, ExitCaseStatus::InProgress);

    let payment = pay(&w, draft.id).await;
    let closed = read(&w, case).await;
    assert_eq!(closed.status, ExitCaseStatus::Completed);
    assert!(closed.completed_at.is_some());
    assert_eq!((closed.close_reason, closed.employee_owes), (None, None));
    let last = closed.events.last().unwrap();
    assert_eq!(last.kind, ExitCaseEventKind::Completed);
    assert_eq!(last.actor.as_ref().unwrap().id, clerk);

    let error = eos::exit_cases::create(&w.eos, &hr, &meta(), &retirement(worker))
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "employee_id", "CASE_COMPLETED");
    let shown = eos::exit_cases::open_of_employee(&w.eos, &hr, worker)
        .await
        .unwrap();
    assert_eq!(shown.id, case);

    undo(&w, draft.id, payment).await.unwrap();
    let open = read(&w, case).await;
    assert_eq!(
        (open.status, open.completed_at),
        (ExitCaseStatus::InProgress, None)
    );
    let again = pay(&w, draft.id).await;
    let closed = read(&w, case).await;
    assert_eq!(closed.status, ExitCaseStatus::Completed);
    use ExitCaseEventKind::{Completed, Confirmed, Created, Reopened};
    assert_eq!(
        kinds(&closed),
        [Created, Confirmed, Completed, Reopened, Completed]
    );

    // Hired again after it: the old case is not his leaving any more, and a new one may open. The old payment then stays.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET hire_date = DATE '2026-12-21' WHERE id = $1")
        .bind(worker)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let error = eos::exit_cases::open_of_employee(&w.eos, &hr, worker)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let mut next = retirement(worker);
    (next.notice_date, next.last_working_day) = (day(2026, 12, 21), day(2026, 12, 31));
    eos::exit_cases::create(&w.eos, &hr, &meta(), &next)
        .await
        .unwrap();
    let error = undo(&w, draft.id, again).await.unwrap_err();
    refused(&error, ErrorCode::Conflict, "payment_id", "OTHER_OPEN_CASE");
    assert_eq!(read(&w, case).await.status, ExitCaseStatus::Completed);
}

/// Nothing to pay: the decision of the approver closes the case, and the history names nobody.
#[tokio::test]
async fn a_case_with_nothing_to_pay_closes_with_the_confirmation() {
    let w = world().await;
    let (_, case, draft) = retiring(&w, "S803").await;
    let draft = with_net(&w, &draft, 0).await;
    send_and_approve(&w, draft.id).await;
    let closed = read(&w, case).await;
    assert_eq!(closed.settlement_status, Some(SettlementStatus::Confirmed));
    assert_eq!(closed.status, ExitCaseStatus::Completed);
    let last = closed.events.last().unwrap();
    assert_eq!((last.actor_membership_id, &last.actor), (None, &None));

    // Something to pay: the same decision leaves the case under way.
    let (_, case, draft) = retiring(&w, "S804").await;
    send_and_approve(&w, draft.id).await;
    let open = read(&w, case).await;
    assert_eq!(open.settlement_status, Some(SettlementStatus::Confirmed));
    assert_eq!(open.status, ExitCaseStatus::InProgress);
}

/// He owes the company: the case stays open and says how much, until somebody who may closes it and says why.
#[tokio::test]
async fn a_case_of_somebody_who_owes_is_closed_by_hand() {
    let w = world().await;
    let hr = caller(&w.hr);
    let (_, case, draft) = retiring(&w, "S805").await;
    let draft = with_net(&w, &draft, -75_000).await;
    let input = |version, note: &str| ExitCloseInput {
        version,
        reason: ExitCloseReason::Waived,
        note: note.to_owned(),
    };
    let fine = "synthetic private reason";
    // A draft owes nothing yet.
    let error = close(&w.eos, &hr, &meta(), case, &input(2, fine))
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "settlement", "NOTHING_OWED");
    assert_eq!(read(&w, case).await.employee_owes, None);
    assert_eq!(overdue(&w).await, [case]);

    send_and_approve(&w, draft.id).await;
    let open = read(&w, case).await;
    assert_eq!(open.status, ExitCaseStatus::InProgress);
    assert_eq!(open.employee_owes, Some(Money::from_halalas(75_000)));
    assert!(open.warnings.contains(&"EMPLOYEE_OWES".to_owned()));
    assert!(!open.warnings.contains(&"PAYMENT_OVERDUE".to_owned()));
    // He owes: the company is late with nothing.
    assert!(overdue(&w).await.is_empty());

    for note in ["too short", &"x".repeat(501)] {
        let error = close(&w.eos, &hr, &meta(), case, &input(2, note))
            .await
            .unwrap_err();
        refused(&error, ErrorCode::ValidationFailed, "note", "LENGTH");
    }
    let error = close(&w.eos, &hr, &meta(), case, &input(1, fine))
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "version", "STALE_VERSION");
    for (who, code) in [
        (&w.officer, ErrorCode::Forbidden),
        (&w.stranger, ErrorCode::NotFound),
    ] {
        let answer = close(&w.eos, &caller(who), &meta(), case, &input(2, fine)).await;
        assert_eq!(answer.unwrap_err().code, code);
    }

    let closed = close(&w.eos, &hr, &meta(), case, &input(2, fine))
        .await
        .unwrap();
    assert_eq!(closed.status, ExitCaseStatus::Completed);
    assert_eq!(closed.close_reason, Some(ExitCloseReason::Waived));
    assert_eq!(closed.close_note.as_deref(), Some(fine));
    assert_eq!(closed.employee_owes, Some(Money::from_halalas(75_000)));
    assert!(!closed.warnings.contains(&"EMPLOYEE_OWES".to_owned()));
    let error = close(&w.eos, &hr, &meta(), case, &input(3, fine))
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "status", "NOT_OPEN");

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let kept: Vec<String> = sqlx::query_scalar(
        "SELECT coalesce(after_data::text, '') FROM audit_events WHERE action = 'eos.exit_case.complete' \
         UNION ALL SELECT changes::text FROM exit_case_events WHERE kind = 'COMPLETED'",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(kept.len(), 2);
    assert!(kept.iter().all(|row| !row.contains(fine)));
}

/// The release before this one settles without closing. Such a case, paid or with nothing to pay, is closed by hand; one that waits for
/// its payment is not.
#[tokio::test]
async fn a_settled_case_that_stayed_open_is_closed_by_hand() {
    let w = world().await;
    let hr = caller(&w.hr);
    let (_, paid, to_pay) = retiring(&w, "S808").await;
    confirm_row(&w, to_pay.id).await;
    let input = |version| ExitCloseInput {
        version,
        reason: ExitCloseReason::Other,
        note: "synthetic: settled before".to_owned(),
    };
    let error = close(&w.eos, &hr, &meta(), paid, &input(2))
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "settlement", "NOTHING_OWED");
    assert_eq!(overdue(&w).await, [paid]);
    pay(&w, to_pay.id).await;
    let (_, even, nothing) = retiring(&w, "S809").await;
    let nothing = with_net(&w, &nothing, 0).await;
    // As that release leaves it: confirmed, and the case not touched.
    confirm_row(&w, nothing.id).await;
    // And the paid one: open, as if the payment had been recorded there.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE exit_cases SET status = 'IN_PROGRESS', completed_at = NULL, version = version + 1 WHERE id = $1",
    )
    .bind(paid)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    // Open, and settled all the same.
    assert!(overdue(&w).await.is_empty());
    for case in [paid, even] {
        let open = read(&w, case).await;
        assert_eq!(open.status, ExitCaseStatus::InProgress);
        let closed = close(&w.eos, &hr, &meta(), case, &input(open.version))
            .await
            .unwrap();
        assert_eq!(closed.status, ExitCaseStatus::Completed);
        assert_eq!(closed.close_reason, Some(ExitCloseReason::Other));
        assert_eq!(closed.employee_owes, None);
    }
}

/// The case of an owner closes and opens again: through all of it the other owner is the only one who stays, and cannot be let go.
#[tokio::test]
async fn closing_the_case_of_an_owner_never_leaves_the_company_without_one() {
    let w = world().await;
    let hr = caller(&w.hr);
    let role = DefaultRole::Owner;
    let second = member_with_role(w.db.migrator(), w.db.app_user(), w.tenant, role).await;
    let (leaving, staying) = (
        employee(&w, "S806", "INDEFINITE").await,
        employee(&w, "S807", "INDEFINITE").await,
    );
    link(&w, leaving, &w.owner).await;
    link(&w, staying, &second).await;
    let (case, draft) = confirmed_case(&w, &retirement(leaving)).await;
    confirm_row(&w, draft.id).await;
    let other = eos::exit_cases::create(&w.eos, &hr, &meta(), &retirement(staying))
        .await
        .unwrap();
    let mut payment = None;
    for status in [
        ExitCaseStatus::InProgress,
        ExitCaseStatus::Completed,
        ExitCaseStatus::InProgress,
        ExitCaseStatus::Completed,
    ] {
        match (status, payment.take()) {
            (ExitCaseStatus::Completed, _) => payment = Some(pay(&w, draft.id).await),
            (_, Some(paid)) => drop(undo(&w, draft.id, paid).await.unwrap()),
            _ => {}
        }
        assert_eq!(read(&w, case).await.status, status);
        let waiting = read(&w, other.id).await;
        assert!(waiting.warnings.contains(&"ONLY_ADMIN".to_owned()));
        let input = ExitConfirmInput { version: 1 };
        let error = eos::exit_cases::confirm(&w.eos, &hr, &meta(), other.id, &input)
            .await
            .unwrap_err();
        refused(&error, ErrorCode::Conflict, "employee_id", "LAST_ADMIN");
    }
}

/// 0159 closes the cases that were settled before it: paid and not undone, or nothing to pay. Those who owe stay open.
#[tokio::test]
async fn the_migration_closes_the_cases_that_were_settled() {
    let db = TestDb::create_empty().await;
    db::migrations::MIGRATOR
        .run_to(158, db.migrator())
        .await
        .unwrap();
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let t = *tenant.tenant_id.as_uuid();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة تجريبية', 'Synthetic Co') \
         RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    // (code, award, loan deduction, confirmed, payments recorded, the last one undone, closed by the migration)
    let rows = [
        ("N1", 5_000, 0, true, 1, false, true),
        ("N2", 5_000, 0, true, 0, false, false),
        ("N3", 5_000, 0, true, 1, true, false),
        ("N4", 5_000, 5_000, true, 0, false, true),
        ("N5", 0, 5_000, true, 0, false, false),
        ("N6", 5_000, 5_000, false, 0, false, false),
        ("N7", 5_000, 0, true, 2, false, true),
    ];
    let mut cases = Vec::new();
    for (code, award, loans, confirmed, payments, undone, _) in rows {
        let worker: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $3) RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let case: Uuid = sqlx::query_scalar(
            "INSERT INTO exit_cases (tenant_id, employee_id, initiated_by, legal_reason, notice_date, last_working_day, \
             notice_required_days, notice_given_days) \
             VALUES ($1, $2, 'NONE', 'RETIREMENT', DATE '2026-12-01', DATE '2026-12-20', 0, 19) RETURNING id",
        )
        .bind(t)
        .bind(worker)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE exit_cases SET status = 'IN_PROGRESS', confirmed_at = now(), version = version + 1 WHERE id = $1",
        )
        .bind(case)
        .execute(&mut *tx)
        .await
        .unwrap();
        let settlement: Uuid = sqlx::query_scalar(
            "INSERT INTO eos_settlements (tenant_id, employee_id, exit_case_id, termination_type, last_working_day, \
             service_days, wage_base, award_amount, leave_encashment, loan_deduction, net_amount, calculation) \
             VALUES ($1, $2, $3, 'RETIREMENT', DATE '2026-12-20', 2545, 500000, $4, 0, $5, $4 - $5, '{}'::jsonb) \
             RETURNING id",
        )
        .bind(t)
        .bind(worker)
        .bind(case)
        .bind(i64::from(award))
        .bind(i64::from(loans))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        for status in ["PENDING_APPROVAL", "CONFIRMED"] {
            if confirmed {
                sqlx::query(
                    "UPDATE eos_settlements SET status = $2, \
                     confirmed_at = CASE WHEN $2 = 'CONFIRMED' THEN now() END WHERE id = $1",
                )
                .bind(settlement)
                .bind(status)
                .execute(&mut *tx)
                .await
                .unwrap();
            }
        }
        let mut replaces: Option<Uuid> = None;
        for n in 0..payments {
            let payment: Uuid = sqlx::query_scalar(
                "INSERT INTO eos_settlement_payments (tenant_id, settlement_id, amount, paid_on, method, reference, \
                 recorded_by_membership_id, replaces_reversal_id) \
                 VALUES ($1, $2, $3, DATE '2026-12-11', 'BANK_TRANSFER', 'TRX', $4, $5) RETURNING id",
            )
            .bind(t)
            .bind(settlement)
            .bind(i64::from(award - loans))
            .bind(hr.membership_id)
            .bind(replaces)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            if undone || n + 1 < payments {
                let reversal: Uuid = sqlx::query_scalar(
                    "INSERT INTO eos_settlement_payment_reversals (tenant_id, settlement_id, payment_id, reason, \
                     idempotency_key, reversed_by_membership_id) VALUES ($1, $2, $3, 'synthetic reason', $4, $5) RETURNING id",
                )
                .bind(t)
                .bind(settlement)
                .bind(payment)
                .bind(Uuid::now_v7())
                .bind(hr.membership_id)
                .fetch_one(&mut *tx)
                .await
                .unwrap();
                replaces = Some(reversal);
            }
        }
        cases.push(case);
    }
    tx.commit().await.unwrap();

    db::migrations::MIGRATOR.run(db.migrator()).await.unwrap();

    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    for (case, row) in cases.iter().zip(rows) {
        let seen: (String, i32, bool, i64) = sqlx::query_as(
            "SELECT status, version, completed_at IS NOT NULL, (SELECT count(*) FROM exit_case_events e \
               WHERE e.case_id = c.id AND e.kind = 'COMPLETED' AND e.actor_membership_id IS NULL) \
             FROM exit_cases c WHERE id = $1",
        )
        .bind(case)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let expected = if row.6 {
            ("COMPLETED".to_owned(), 3, true, 1)
        } else {
            ("IN_PROGRESS".to_owned(), 2, false, 0)
        };
        assert_eq!(seen, expected, "{}", row.0);
    }
    drop(tx);
    let forced: Vec<bool> = sqlx::query_scalar(
        "SELECT relforcerowsecurity FROM pg_class WHERE relnamespace = 'public'::regnamespace AND relname IN \
         ('exit_cases', 'exit_case_events', 'eos_settlements', 'eos_settlement_payments', 'eos_settlement_payment_reversals')",
    )
    .fetch_all(db.migrator())
    .await
    .unwrap();
    assert_eq!(forced, [true; 5]);
    db.drop_database().await;
}
