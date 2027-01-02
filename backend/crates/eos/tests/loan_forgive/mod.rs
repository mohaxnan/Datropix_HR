//! What is left of a loan is forgiven (T-0279 S4, `loans::forgive`, migration 0145). Synthetic data only.

use super::*;
use loans::forgive::{ForgiveInput, LoanForgiving};

const REASON: &str = "Synthetic reason of the company";

async fn forgive(
    w: &World,
    who: &Principal,
    loan: Uuid,
    input: &ForgiveInput,
) -> Result<LoanForgiving, kernel::AppError> {
    loans::forgive::forgive(&w.loans, &caller(who), &meta(), loan, input).await
}

fn rest_of(loan: &Loan) -> ForgiveInput {
    ForgiveInput {
        reason: REASON.into(),
        schedule_version: loan.schedule_version,
        idempotency_key: None,
    }
}

/// The company gives its HR administrators the right, which no ready role has.
async fn give_hr_the_right(w: &World) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let given = sqlx::query(
        "INSERT INTO role_permissions (tenant_id, role_id, permission_code) \
         SELECT tenant_id, id, 'loans.loan.forgive' FROM roles WHERE tenant_id = $1 AND code = 'hr_admin'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(given.rows_affected(), 1);
    tx.commit().await.unwrap();
}

/// What the employee was told about forgiven loans, oldest first.
async fn told(w: &World) -> Vec<String> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query_scalar(
        "SELECT params->>'decision' FROM notifications WHERE recipient_membership_id = $1 AND kind = 'LOAN_FORGIVEN' \
         ORDER BY created_at, id",
    )
    .bind(w.staff.membership_id)
    .fetch_all(&mut *tx)
    .await
    .unwrap()
}

async fn owed(w: &World) -> (i64, i64) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let owed = loans::settlement::outstanding_of(&mut tx, w.senior, &[])
        .await
        .unwrap();
    (owed.free, owed.in_payroll)
}

fn amounts(loan: &Loan) -> (i64, i64, i64) {
    (
        loan.repaid.halalas(),
        loan.forgiven.halalas(),
        loan.outstanding.halalas(),
    )
}

#[tokio::test]
async fn what_is_left_is_forgiven_once_and_never_shown_as_paid() {
    let w = world().await;
    let loan = march_loan(&w).await;
    // A part was really paid: it stays what it is.
    let paid = SettleInput {
        effect: Some(SettleEffect::FewerInstallments),
        ..payment(&loan, 100_000, None)
    };
    let loan = loans::lifecycle::settle(&w.loans, &caller(&w.hr), &meta(), loan.id, Some(&paid))
        .await
        .unwrap()
        .loan;
    assert_eq!(amounts(&loan), (100_000, 0, 200_000));
    give_hr_the_right(&w).await;

    let wanted = ForgiveInput {
        idempotency_key: Some(Uuid::now_v7()),
        ..rest_of(&loan)
    };
    for (bad, field, wrong) in [
        (
            ForgiveInput {
                reason: "  short  ".into(),
                ..wanted.clone()
            },
            "reason",
            "LENGTH",
        ),
        (
            ForgiveInput {
                schedule_version: loan.schedule_version - 1,
                ..wanted.clone()
            },
            "schedule_version",
            "STALE",
        ),
    ] {
        let error = forgive(&w, &w.hr, loan.id, &bad).await.unwrap_err();
        assert_eq!(
            (error.details[0].field.as_str(), code(&error)),
            (field, wrong)
        );
    }

    let done = forgive(&w, &w.hr, loan.id, &wanted).await.unwrap();
    assert!(!done.repeated);
    assert_eq!(done.forgiven_amount.halalas(), 200_000);
    assert_eq!(done.left_in_payroll.halalas(), 0);
    let after = &done.loan;
    assert_eq!(amounts(after), (100_000, 200_000, 0));
    assert_eq!(
        (after.status, after.stage, after.completed_via),
        (
            LoanStatus::Completed,
            LoanStage::Forgiven,
            Some(CompletedVia::Forgiven)
        )
    );
    assert_balanced(after);
    let states: Vec<InstallmentState> = after.installments.iter().map(|i| i.state).collect();
    assert_eq!(
        states,
        [
            InstallmentState::Forgiven,
            InstallmentState::Forgiven,
            InstallmentState::SettledEarly
        ]
    );
    // What he leaves with owes nothing of it.
    assert_eq!(owed(&w).await, (0, 0));

    // Sent again: the same answer, nothing more. Another reason or another person: refused.
    let again = forgive(&w, &w.hr, loan.id, &wanted).await.unwrap();
    assert!(again.repeated);
    assert_eq!(
        (again.forgiven_amount, &again.loan),
        (done.forgiven_amount, after)
    );
    let other = ForgiveInput {
        reason: "Another synthetic reason".into(),
        ..wanted.clone()
    };
    for (who, input) in [(&w.hr, &other), (&w.owner, &wanted)] {
        let error = forgive(&w, who, loan.id, input).await.unwrap_err();
        assert_eq!(code(&error), loans::repeat::KEY_REUSED);
    }
    // Without the key it is a closed loan.
    let error = forgive(&w, &w.hr, loan.id, &rest_of(after)).await;
    assert_eq!(code(&error.unwrap_err()), "NOT_ACTIVE");

    // The history says who, when, why and how much; the employee reads all but the name.
    for (who, named) in [(&w.hr, true), (&w.staff, false)] {
        let items = loans::timeline::timeline(&w.loans, &caller(who), loan.id)
            .await
            .unwrap()
            .items;
        let found: Vec<_> = items
            .iter()
            .filter(|e| e.kind == LoanEventKind::Forgiven)
            .collect();
        assert_eq!(found.len(), 1);
        let entry = found[0];
        assert_eq!(entry.amount.unwrap().halalas(), 200_000);
        assert_eq!(entry.reason.as_deref(), Some(REASON));
        assert_eq!(
            (
                entry.month.as_deref(),
                entry.to_month.as_deref(),
                entry.count
            ),
            (Some("2027-03"), Some("2027-04"), Some(2))
        );
        assert_eq!(entry.actor.is_some(), named);
    }
    assert_eq!(told(&w).await, ["CLOSED"]);
    assert_eq!(notices(&w, &w.staff, "LOAN_COMPLETED").await, 0);

    // The paper is a statement with its own total, never the certificate that it was repaid.
    let paper = loans::statement::layout_inputs(
        after,
        "Synthetic Co",
        "Synthetic Employee",
        "LN01",
        StatementLanguage::En,
        date(2026, 12, 11),
    );
    assert_eq!(paper["title"], "Loan statement");
    assert_eq!(
        paper["totals"],
        serde_json::json!([
            ["Repaid", "1,000.00 SAR"],
            ["Forgiven (not repaid)", "2,000.00 SAR"],
            ["Outstanding", "0.00 SAR"],
        ])
    );
    let by = caller(&w.hr);
    let only = LoanFilter {
        stage: Some(LoanStage::Forgiven),
        ..LoanFilter::default()
    };
    let total = loans::loans::summary(&w.loans, &by, only).await.unwrap();
    assert_eq!(
        (
            total.count,
            total.repaid_total.halalas(),
            total.forgiven_total.halalas(),
            total.outstanding_total.halalas()
        ),
        (1, 100_000, 200_000, 0)
    );
    let repaid = LoanFilter {
        stage: Some(LoanStage::Repaid),
        ..LoanFilter::default()
    };
    let total = loans::loans::summary(&w.loans, &by, repaid).await.unwrap();
    assert_eq!(total.count, 0);

    // The database keeps it: no way back, and no forgiving without a reason.
    for sql in [
        "UPDATE loan_installments SET status = 'SCHEDULED', closed_at = NULL WHERE loan_id = $1 AND status = 'FORGIVEN'",
        "UPDATE loan_installments SET status = 'SETTLED' WHERE loan_id = $1 AND status = 'FORGIVEN'",
        "INSERT INTO loan_events (tenant_id, loan_id, kind, amount) \
         SELECT tenant_id, id, 'FORGIVEN', 1 FROM loans WHERE id = $1",
    ] {
        assert_eq!(refused_by_the_database(&w, sql, loan.id).await, "23514");
    }
    w.db.drop_database().await;
}

#[tokio::test]
async fn only_who_has_the_right_forgives_and_never_his_own_loan() {
    let w = world().await;
    let loan = march_loan(&w).await;
    let wanted = rest_of(&loan);
    for who in [&w.hr, &w.officer, &w.staff] {
        let error = forgive(&w, who, loan.id, &wanted).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden);
    }
    let elsewhere = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        elsewhere,
        DefaultRole::Owner,
    )
    .await;
    let error = forgive(&w, &stranger, loan.id, &wanted).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);

    give_hr_the_right(&w).await;
    let own = approved(&w, &w.hr, &input(None, 100_000, 1, "2027-03")).await;
    let error = forgive(&w, &w.hr, own.id, &rest_of(&own))
        .await
        .unwrap_err();
    assert_eq!(
        (error.details[0].field.as_str(), code(&error)),
        ("loan_id", "OWN_LOAN")
    );
    // Another person does, but not before the money was paid out: until then it is cancelled.
    let error = forgive(&w, &w.owner, own.id, &rest_of(&own)).await;
    assert_eq!(code(&error.unwrap_err()), "NOT_DISBURSED");

    // An approved early payment waits to be recorded: first that.
    approved_settle(&w, loan.id).await;
    let error = forgive(&w, &w.owner, loan.id, &wanted).await.unwrap_err();
    assert_eq!(code(&error), "APPROVED_REQUEST_OPEN");
    let now = loan_of(&w, loan.id).await;
    assert_eq!(amounts(&now), (0, 0, 300_000));
    assert!(told(&w).await.is_empty());
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_calculated_run_lets_the_month_go() {
    let w = world().await;
    let loan = march_loan(&w).await;
    let march = calculated_run(&w, "2027-03").await;
    assert_eq!(owed(&w).await, (200_000, 100_000));
    let rest = rest_of(&loan);
    let (one, two) = tokio::join!(
        forgive(&w, &w.owner, loan.id, &rest),
        forgive(&w, &w.owner, loan.id, &rest)
    );
    // Two people at once without a key: one forgives, the other is told that it is over.
    assert!(one.is_ok() != two.is_ok());
    let done = one.or(two).unwrap();
    assert_eq!(done.forgiven_amount.halalas(), 300_000);
    assert_eq!(amounts(&done.loan), (0, 300_000, 0));
    // The run is not sent with the installment any more; calculated again it locks without one.
    let error = payroll::runs::review(&w.payroll, &caller(&w.hr), &meta(), march)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(recalculate_and_lock(&w, march).await, None);
    assert_eq!(amounts(&loan_of(&w, loan.id).await), (0, 300_000, 0));
    w.db.drop_database().await;
}

#[tokio::test]
async fn what_a_sent_run_holds_is_still_deducted() {
    let w = world().await;
    let loan = march_loan(&w).await;
    let march = calculated_run(&w, "2027-03").await;
    approve_run(&w, march).await;
    let done = forgive(&w, &w.owner, loan.id, &rest_of(&loan))
        .await
        .unwrap();
    assert_eq!(done.forgiven_amount.halalas(), 200_000);
    assert_eq!(done.left_in_payroll.halalas(), 100_000);
    assert_eq!(amounts(&done.loan), (0, 200_000, 100_000));
    assert_eq!(done.loan.stage, LoanStage::Repaying);
    assert_eq!(told(&w).await, ["PART"]);
    // Nothing else can be forgiven now.
    let error = forgive(&w, &w.owner, loan.id, &rest_of(&done.loan)).await;
    assert_eq!(
        code(&error.unwrap_err()),
        loans::forgive::NOTHING_TO_FORGIVE
    );

    // The approved run locks as it was sent; the loan closes as forgiven, not as repaid.
    let locked = payroll::runs::lock(&w.payroll, &caller(&w.hr), &meta(), march)
        .await
        .unwrap();
    assert_eq!(locked.status, RunStatus::Locked);
    assert_eq!(
        payslip_line(&w, march, w.senior, "LOAN_INSTALLMENT").await,
        Some(100_000)
    );
    let closed = loan_of(&w, loan.id).await;
    assert_eq!(amounts(&closed), (100_000, 200_000, 0));
    assert_eq!(
        (closed.stage, closed.completed_via),
        (LoanStage::Forgiven, Some(CompletedVia::Forgiven))
    );
    // What it took, not what it would have taken.
    assert_eq!(closed.last_deduction_month.as_deref(), Some("2027-03"));
    assert_eq!(told(&w).await, ["PART", "CLOSED"]);
    assert_eq!(notices(&w, &w.staff, "LOAN_COMPLETED").await, 0);
    // The next month takes nothing.
    let april = calculated_run(&w, "2027-04").await;
    assert_eq!(
        payslip_line(&w, april, w.senior, "LOAN_INSTALLMENT").await,
        None
    );
    w.db.drop_database().await;
}

/// The run that held the last month comes back: that month is still owed, the loan says so, and it can be forgiven too.
#[tokio::test]
async fn what_a_returned_run_gives_back_is_shown_and_forgiven_too() {
    let w = world().await;
    let loan = march_loan(&w).await;
    assert_eq!(loan.open_after_forgiving, None);
    let march = calculated_run(&w, "2027-03").await;
    let sent = payroll::runs::review(&w.payroll, &caller(&w.hr), &meta(), march)
        .await
        .unwrap();
    // The run holds two of the three months.
    hold(&w, loan.id, 2, Some(march)).await;
    let still_open = |loan: &Loan| loan.open_after_forgiving.map(Money::halalas);
    let first = forgive(&w, &w.owner, loan.id, &rest_of(&loan))
        .await
        .unwrap();
    assert_eq!(first.forgiven_amount.halalas(), 100_000);
    assert_eq!(still_open(&first.loan), Some(200_000));

    // One of them is free again and forgiven: he is told again, for it is another forgiving.
    hold(&w, loan.id, 2, None).await;
    let second = forgive(&w, &w.owner, loan.id, &rest_of(&first.loan))
        .await
        .unwrap();
    assert_eq!(second.forgiven_amount.halalas(), 100_000);
    assert_eq!(still_open(&second.loan), Some(100_000));
    assert_eq!(told(&w).await, ["PART", "PART"]);

    let request = sent.approval_request_id.unwrap();
    let engine = &w.payroll.attendance.approvals;
    let detail = approvals::requests::get(engine, &caller(&w.owner), request)
        .await
        .unwrap();
    let no = DecisionInput {
        decision: Decision::Reject,
        activation: detail.request.activation,
        comment: Some("Synthetic reject reason".into()),
    };
    approvals::requests::decide(engine, &caller(&w.owner), &meta(), request, &no)
        .await
        .unwrap();
    drain(&w).await;
    let back = loan_of(&w, loan.id).await;
    assert_eq!(back.stage, LoanStage::Repaying);
    assert_eq!(still_open(&back), Some(100_000));
    let last = forgive(&w, &w.owner, loan.id, &rest_of(&back))
        .await
        .unwrap();
    assert_eq!(amounts(&last.loan), (0, 300_000, 0));
    assert_eq!(still_open(&last.loan), Some(0));
    assert_eq!(last.loan.stage, LoanStage::Forgiven);
    assert_eq!(told(&w).await, ["PART", "PART", "CLOSED"]);
    w.db.drop_database().await;
}

/// The run was reopened after its bank file went out, so the bank may have what it says: its month is not forgiven.
#[tokio::test]
async fn what_an_exported_bank_file_may_have_taken_is_not_forgiven() {
    let w = world().await;
    // A run that deducted a loan is never reopened: this one is locked before the loan is there.
    let march = calculated_run(&w, "2027-03").await;
    approve_run(&w, march).await;
    payroll::runs::lock(&w.payroll, &caller(&w.hr), &meta(), march)
        .await
        .unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE payroll_runs SET wps_exported_at = now() WHERE id = $1")
        .bind(march)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let again = payroll::reopen::PayrollRunReopenInput {
        reason: "Synthetic reopen reason".into(),
        expected_reopen_count: 0,
        acknowledge_bank_file: true,
    };
    payroll::reopen::reopen(&w.payroll, &caller(&w.owner), &meta(), march, &again)
        .await
        .unwrap();
    let loan = march_loan(&w).await;
    payroll::runs::calculate_run(&w.payroll, &caller(&w.hr), &meta(), march)
        .await
        .unwrap();
    assert_eq!(first_open(&loan_of(&w, loan.id).await), "2027-03");
    assert_eq!(owed(&w).await, (200_000, 100_000));

    let loan = loan_of(&w, loan.id).await;
    let done = forgive(&w, &w.owner, loan.id, &rest_of(&loan))
        .await
        .unwrap();
    assert_eq!(done.forgiven_amount.halalas(), 200_000);
    assert_eq!(done.left_in_payroll.halalas(), 100_000);
    let error = forgive(&w, &w.owner, loan.id, &rest_of(&done.loan)).await;
    assert_eq!(
        code(&error.unwrap_err()),
        loans::forgive::NOTHING_TO_FORGIVE
    );
    assert_eq!(recalculate_and_lock(&w, march).await, Some(100_000));
    let closed = loan_of(&w, loan.id).await;
    assert_eq!(amounts(&closed), (100_000, 200_000, 0));
    assert_eq!(closed.stage, LoanStage::Forgiven);
    w.db.drop_database().await;
}

/// Runs the jobs of the settlement's approval.
async fn decide_settlements(w: &World) {
    let clock = FakeClock::new(Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap());
    let mut registry = JobRegistry::new();
    let job = eos::decision::DECISION_JOB;
    registry
        .register_job(
            job.clone(),
            eos::decision::DecisionHandler {
                module: eos::Eos::new(w.db.app_user().clone(), Arc::new(clock)),
            },
            jobs::JobOptions::default(),
        )
        .unwrap();
    registry
        .subscribe(approvals::REQUEST_APPROVED, job, Retry::UpTo(3))
        .unwrap();
    let config = WorkerConfig::new("loan-forgive-test");
    let worker = Worker::new(w.db.app_worker().clone(), registry, config).unwrap();
    while worker.run_once().await.unwrap() > 0 {}
}

/// The settlement was sent with the loan in it, and then the loan is forgiven: it comes back and never deducts it.
#[tokio::test]
async fn a_settlement_already_sent_never_deducts_what_was_forgiven() {
    let w = world().await;
    let loan = march_loan(&w).await;
    let clock = FakeClock::new(Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap());
    let eos = eos::Eos::new(w.db.app_user().clone(), Arc::new(clock));
    let hr = caller(&w.hr);
    let terms = eos::settlements::SettlementInput {
        employee_id: w.senior,
        termination_type: eos::rules::TerminationType::Resignation,
        last_working_day: civil(2026, 12, 31),
        note: None,
    };
    let draft = eos::settlements::create(&eos, &hr, &meta(), &terms)
        .await
        .unwrap();
    assert_eq!(draft.loan_deduction.halalas(), 300_000);
    let sent = eos::settlements::submit(&eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    let done = forgive(&w, &w.owner, loan.id, &rest_of(&loan))
        .await
        .unwrap();
    assert_eq!(done.forgiven_amount.halalas(), 300_000);
    let request = sent.approval_request_id.unwrap();
    decide_all(&eos.approvals, &w, request, &[&w.owner]).await;
    decide_settlements(&w).await;
    let back = eos::settlements::get(&eos, &hr, draft.id).await.unwrap();
    assert_eq!(back.status, eos::settlements::SettlementStatus::Draft);
    let why = eos::decision::LOANS_CHANGED;
    assert!(back.warnings.iter().any(|warning| warning == why));

    let same = eos::settlements::RecalculateInput::default();
    let owes = eos::settlements::recalculate(&eos, &hr, &meta(), draft.id, &same)
        .await
        .unwrap();
    assert_eq!(owes.loan_deduction.halalas(), 0);
    let sent = eos::settlements::submit(&eos, &hr, &meta(), draft.id)
        .await
        .unwrap();
    let request = sent.approval_request_id.unwrap();
    decide_all(&eos.approvals, &w, request, &[&w.owner]).await;
    decide_settlements(&w).await;
    let paid = eos::settlements::get(&eos, &hr, draft.id).await.unwrap();
    assert_eq!(paid.status, eos::settlements::SettlementStatus::Confirmed);
    let closed = loan_of(&w, loan.id).await;
    assert_eq!(amounts(&closed), (0, 300_000, 0));
    assert_eq!(closed.stage, LoanStage::Forgiven);
    w.db.drop_database().await;
}

/// Two people at the same moment: one of them wins, and the other one is told to look again.
#[tokio::test]
async fn a_skip_or_an_early_payment_at_the_same_moment() {
    let w = world().await;
    let limit = std::time::Duration::from_secs(30);
    for round in 0..4 {
        let loan = march_loan(&w).await;
        let (wanted, hr, owner, m) = (rest_of(&loan), caller(&w.hr), caller(&w.owner), meta());
        let forgiving = loans::forgive::forgive(&w.loans, &owner, &m, loan.id, &wanted);
        let first = loan.installments.iter().map(|i| i.seq).min().unwrap();
        let (forgiven, other) = if round % 2 == 0 {
            let skip = loans::month_changes::SkipLoanMonthInput {
                installment_seq: first,
                reason: None,
                schedule_version: loan.schedule_version,
            };
            let skipping = loans::month_changes::skip_month(&w.loans, &hr, &m, loan.id, &skip);
            let both = async { tokio::join!(forgiving, skipping) };
            let (one, two) = tokio::time::timeout(limit, both).await.unwrap();
            (one.map(|_| ()), two.map(|_| ()))
        } else {
            let pays = payment(&loan, 50_000, None);
            let paying = loans::lifecycle::settle(&w.loans, &hr, &m, loan.id, Some(&pays));
            let both = async { tokio::join!(forgiving, paying) };
            let (one, two) = tokio::time::timeout(limit, both).await.unwrap();
            (one.map(|_| ()), two.map(|_| ()))
        };
        assert!(forgiven.is_ok() != other.is_ok(), "round {round}");
        let now = loan_of(&w, loan.id).await;
        assert_balanced(&now);
        let (repaid, gone, open) = amounts(&now);
        assert_eq!(repaid + gone + open, 300_000, "round {round}");
        if let Err(error) = &forgiven {
            assert_eq!(code(error), "STALE", "round {round}");
            assert_eq!(gone, 0);
            forgive(&w, &w.owner, loan.id, &rest_of(&now))
                .await
                .unwrap();
        } else {
            assert_eq!(gone, 300_000);
        }
        assert_eq!(loan_of(&w, loan.id).await.stage, LoanStage::Forgiven);
    }
    w.db.drop_database().await;
}

/// The right for one legal entity reaches the loans of its people only.
#[tokio::test]
async fn the_right_for_another_entity_forgives_nothing_here() {
    let w = world().await;
    let loan = march_loan(&w).await;
    give_hr_the_right(&w).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let branch: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'فرع', 'Branch') RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let scope = [("hr_admin", DataScope::LegalEntity(branch))];
    let elsewhere = member(migrator, app, w.tenant, &scope).await;
    let error = forgive(&w, &elsewhere, loan.id, &rest_of(&loan)).await;
    assert_eq!(error.unwrap_err().code, ErrorCode::Forbidden);
    assert_eq!(amounts(&loan_of(&w, loan.id).await), (0, 0, 300_000));
    let scope = [("hr_admin", DataScope::LegalEntity(w.entity))];
    let here = member(migrator, app, w.tenant, &scope).await;
    let done = forgive(&w, &here, loan.id, &rest_of(&loan)).await.unwrap();
    assert_eq!(done.forgiven_amount.halalas(), 300_000);
    w.db.drop_database().await;
}

/// No month took anything: the page still says when the deduction was to begin.
#[tokio::test]
async fn a_forgiven_loan_says_when_its_last_schedule_began() {
    let w = world().await;
    // One whole installment is paid early: April or May is settled, all the rest is forgiven.
    for amount in [100_000, 130_000] {
        let loan = march_loan(&w).await;
        let pays = payment(&loan, amount, None);
        loans::lifecycle::settle(&w.loans, &caller(&w.hr), &meta(), loan.id, Some(&pays))
            .await
            .unwrap();
        let paid = loan_of(&w, loan.id).await;
        forgive(&w, &w.owner, loan.id, &rest_of(&paid))
            .await
            .unwrap();
        let after = loan_of(&w, loan.id).await;
        assert_eq!(after.stage, LoanStage::Forgiven);
        assert_eq!(after.first_deduction_month.as_deref(), Some("2027-03"));
    }
    // The schedule was changed first: March was skipped, or all of it was moved to May. Then it began there, with an early
    // payment after it too.
    for (moved, began) in [(false, "2027-04"), (true, "2027-05")] {
        for amount in [None, Some(100_000), Some(130_000)] {
            let loan = march_loan(&w).await;
            let changed = if moved {
                reschedule_from(&w, &loan, "2027-05").await.unwrap()
            } else {
                let skip = loans::month_changes::SkipLoanMonthInput {
                    installment_seq: loan.installments.iter().map(|i| i.seq).min().unwrap(),
                    reason: None,
                    schedule_version: loan.schedule_version,
                };
                loans::month_changes::skip_month(&w.loans, &caller(&w.hr), &meta(), loan.id, &skip)
                    .await
                    .unwrap()
            };
            if let Some(amount) = amount {
                let pays = payment(&changed, amount, None);
                loans::lifecycle::settle(&w.loans, &caller(&w.hr), &meta(), loan.id, Some(&pays))
                    .await
                    .unwrap();
            }
            let left = loan_of(&w, loan.id).await;
            forgive(&w, &w.owner, loan.id, &rest_of(&left))
                .await
                .unwrap();
            let after = loan_of(&w, loan.id).await;
            let first = after.first_deduction_month.as_deref();
            assert_eq!(first, Some(began), "{moved} {amount:?}");
        }
    }
    w.db.drop_database().await;
}
