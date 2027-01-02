//! T-0278 S0 against a real PostgreSQL: the figures of the run page. One calculation is behind all of them: the totals
//! of the people a run pays plus the rows it leaves out are its totals, the summary says the same, the cost is net +
//! the employer's share now and in the latest locked run of the same pay group, and no answer mixes two calculations.
//! Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, PageRequest, TenantContext};
use payroll::Payroll;
use payroll::columns::{RunColumns, RunGroupTotals};
use payroll::deduction_limit::CourtDecisionInput;
use payroll::exclusions::PayrollExclusionReason;
use payroll::holds::{SalaryHoldDebtKind, SalaryHoldInput, SalaryHoldReasonCode};
use payroll::pay_groups::{PayGroupInput, PayGroupMemberInput, PayGroupRunInput};
use payroll::runs::PayrollRunInput;
use payroll::summary::RunSummary;
use uuid::Uuid;

/// T-0244 S5: `payroll::runs::create`, also behind an earlier month that is still open (409 PREVIOUS_UNCLOSED) or
/// before the latest month (409 EARLIER_THAN_LATEST). These tests need several open months at once, or build months
/// newest first, as a reopened month or the release before S5 leaves them; such a run is written as `runs::create`
/// writes it. Every other answer is passed on.
async fn create_run(
    module: &payroll::Payroll,
    by: &access::Caller<'_>,
    meta: &audit::RequestMeta,
    input: &payroll::runs::PayrollRunInput,
) -> Result<payroll::runs::PayrollRun, kernel::AppError> {
    match payroll::runs::create(module, by, meta, input).await {
        Err(error)
            if error.details.first().is_some_and(|detail| {
                detail.code == "PREVIOUS_UNCLOSED" || detail.code == "EARLIER_THAN_LATEST"
            }) =>
        {
            let tenant = by.principal.tenant;
            let mut tx = module.database().begin_tenant(&tenant).await.unwrap();
            let id: uuid::Uuid = sqlx::query_scalar(
                "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end, created_by_membership_id) \
                 SELECT $1, $2, m.d, (m.d + interval '1 month - 1 day')::date, $4 FROM (SELECT $3::date AS d) m RETURNING id",
            )
            .bind(*tenant.tenant_id.as_uuid())
            .bind(input.legal_entity_id)
            .bind(format!("{}-01", input.month))
            .bind(by.principal.membership_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            tx.commit().await.unwrap();
            payroll::runs::get(module, by, id).await
        }
        other => other,
    }
}

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    alerts::PERMISSIONS,
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    leave::PERMISSIONS,
    attendance::PERMISSIONS,
    payroll::PERMISSIONS,
]);

/// The wage of everybody, halalas.
const WAGE: i64 = 600_000;
const PAID: usize = 0;
const HELD: usize = 1;
const ZERO: usize = 2;

struct World {
    db: TestDb,
    tenant: TenantContext,
    module: Payroll,
    hr: Principal,
    /// No payroll right.
    manager: Principal,
    /// No payroll right, linked to [`PAID`].
    employee: Principal,
    entity: Uuid,
    /// PAID, HELD (a court hold may take his whole net), ZERO (a court decision lets entries take all of it).
    people: [Uuid; 3],
}

fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

fn meta() -> RequestMeta {
    RequestMeta::default()
}

/// 11 March 2027: December 2026 to February 2027 are over.
async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let role = async |role| member_with_role(db.migrator(), db.app_user(), tenant, role).await;
    role(DefaultRole::Owner).await;
    let hr = role(DefaultRole::HrAdmin).await;
    let manager = role(DefaultRole::Manager).await;
    let employee = role(DefaultRole::Employee).await;
    let t = *tenant.tenant_id.as_uuid();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic Main') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) \
         VALUES ($1, 'payroll.attendance_source', 'string', '\"LIVE\"')",
    )
    .bind(t)
    .execute(&mut *tx)
    .await
    .unwrap();
    let mut people = [Uuid::nil(); 3];
    for (person, code) in people.iter_mut().zip(["E1", "E2", "E3"]) {
        *person = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'IND', 'MALE', '2020-01-01', $3) RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary) \
             VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', 48, $3)",
        )
        .bind(t)
        .bind(*person)
        .bind(WAGE)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    people::directory::seed_user_link(&mut tx, people[PAID], employee.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let module = Payroll::new(
        db.app_user().clone(),
        Arc::new(FakeClock::new(
            Utc.with_ymd_and_hms(2027, 3, 11, 9, 0, 0).unwrap(),
        )),
        Arc::new(leave::calendar::LeaveCalendar),
        None,
    );
    let w = World {
        db,
        tenant,
        module,
        hr,
        manager,
        employee,
        entity,
        people,
    };
    for person in [HELD, ZERO] {
        let decision = CourtDecisionInput {
            reference: "SYN-JUDGMENT-1".into(),
            decided_on: CivilDate::from_ymd(2026, 9, 1).unwrap(),
            month_amount: None,
            share_bp: Some(10_000),
        };
        payroll::deduction_limit::create_court_decision(
            &w.module,
            &caller(&w.hr),
            &meta(),
            w.people[person],
            &decision,
        )
        .await
        .unwrap();
    }
    w
}

/// A court hold that takes what is left of the wage of [`HELD`], from `month` on.
async fn hold(w: &World, month: &str) {
    let input = SalaryHoldInput {
        from_month: month.into(),
        reason_code: SalaryHoldReasonCode::CourtOrder,
        document_reference: "SYN-COURT-1".into(),
        debt_kind: SalaryHoldDebtKind::Nafaqa,
        share_bp: Some(10_000),
        month_amount: None,
        reason: "Synthetic court order reason".into(),
    };
    payroll::holds::hold(&w.module, &caller(&w.hr), &meta(), w.people[HELD], &input)
        .await
        .unwrap();
}

async fn draft(w: &World, month: &str) -> Uuid {
    let input = PayrollRunInput {
        legal_entity_id: w.entity,
        month: month.into(),
    };
    create_run(&w.module, &caller(&w.hr), &meta(), &input)
        .await
        .unwrap()
        .id
}

async fn entry(w: &World, run: Uuid, person: usize, kind: &str, code: &str, amount: i64) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_run_entries (tenant_id, run_id, employee_id, kind, code, amount) \
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(run)
    .bind(w.people[person])
    .bind(kind)
    .bind(code)
    .bind(amount)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn calculate(w: &World, run: Uuid) {
    payroll::runs::calculate_run(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
}

/// Sent, approved as the decision job does it, then locked.
async fn lock(w: &World, run: Uuid) {
    payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE payroll_runs SET status = 'APPROVED', approved_at = now() WHERE id = $1")
        .bind(run)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    payroll::runs::lock(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
}

async fn columns(w: &World, run: Uuid) -> RunColumns {
    payroll::columns::run_columns(&w.module, &caller(&w.hr), run)
        .await
        .unwrap()
}

async fn summary(w: &World, who: &Principal, run: Uuid) -> Result<RunSummary, AppError> {
    payroll::summary::summary(&w.module, &caller(who), run, &Default::default()).await
}

/// fixed pay, additions, gross, deductions, net, employer.
fn figures(totals: &RunGroupTotals) -> [i64; 6] {
    [
        totals.fixed_pay.halalas(),
        totals.additions.halalas(),
        totals.gross.halalas(),
        totals.deductions.halalas(),
        totals.net.halalas(),
        totals.employer.halalas(),
    ]
}

fn plus(a: [i64; 6], b: [i64; 6]) -> [i64; 6] {
    std::array::from_fn(|at| a[at] + b[at])
}

/// The rule of the page: the people in the run + the rows left out = the totals.
fn assert_adds_up(read: &RunColumns) {
    let sum = |left_out: bool| {
        read.rows
            .iter()
            .filter(|row| row.left_out.is_some() == left_out)
            .fold([0; 6], |sum, row| plus(sum, figures(&row.totals)))
    };
    assert_eq!(figures(&read.totals_in_run), sum(false));
    assert_eq!(
        plus(figures(&read.totals_in_run), sum(true)),
        figures(&read.totals)
    );
    // Who is left out has nothing to be paid, and the other way round: the rows and the reasons are of one calculation.
    for row in &read.rows {
        assert_eq!(row.left_out.is_some(), row.totals.net.halalas() <= 0);
    }
}

/// One held, one with nothing left, one paid.
#[tokio::test]
async fn the_people_in_the_run_and_the_rows_left_out_are_the_totals_and_the_summary_agrees() {
    let w = world().await;
    hold(&w, "2027-01").await;
    let run = draft(&w, "2027-01").await;

    // Before the first calculation: no figure and no time.
    let empty = columns(&w, run).await;
    assert_eq!(empty.calculated_at, None);
    assert!(empty.rows.is_empty());
    assert_eq!(figures(&empty.totals_in_run), [0; 6]);
    let everything = PageRequest::new(None, None).unwrap();
    let page = payroll::payslips::list(&w.module, &caller(&w.hr), run, &everything)
        .await
        .unwrap();
    assert_eq!(page.calculated_at, None);

    entry(&w, run, PAID, "ADDITION", "BONUS", 100_003).await;
    entry(&w, run, PAID, "DEDUCTION", "ADVANCE", 7_001).await;
    entry(&w, run, HELD, "DEDUCTION", "OTHER_DEDUCTION", 300_000).await;
    entry(&w, run, ZERO, "DEDUCTION", "OTHER_DEDUCTION", WAGE).await;
    calculate(&w, run).await;

    let read = columns(&w, run).await;
    assert_adds_up(&read);
    let reasons: Vec<_> = read
        .rows
        .iter()
        .map(|row| (row.employee_id, row.left_out))
        .collect();
    assert_eq!(
        reasons,
        [
            (w.people[PAID], None),
            (w.people[HELD], Some(PayrollExclusionReason::SalaryHeld)),
            (w.people[ZERO], Some(PayrollExclusionReason::NetZero)),
        ]
    );
    // By hand: the paid person alone, to the halala. The two others stay in the whole, with their gross.
    let paid = figures(&read.rows[PAID].totals);
    assert_eq!(paid[..5], [WAGE, 100_003, 700_003, 7_001, 693_002]);
    assert!(paid[5] > 0, "the employer pays insurance for him");
    assert_eq!(figures(&read.totals_in_run), paid);
    assert_eq!(read.totals.gross.halalas(), 3 * WAGE + 100_003);

    // The summary, the payslips and the run say the same.
    let found = summary(&w, &w.hr, run).await.unwrap();
    assert_eq!(found.totals, read.totals);
    assert_eq!(found.in_run, Some(read.totals_in_run));
    // The cost is that of the paid person: 6,000.00 + 1,000.03 − 70.01 + the employer's share.
    assert_eq!(
        found.net_plus_employer.unwrap().halalas(),
        WAGE + 100_003 - 7_001 + paid[5]
    );
    assert_eq!((found.counts.included, found.counts.left_out), (3, 2));
    let stored = payroll::runs::get(&w.module, &caller(&w.hr), run)
        .await
        .unwrap();
    assert_eq!(found.totals.net, stored.net_total);
    let page = payroll::payslips::list(&w.module, &caller(&w.hr), run, &everything)
        .await
        .unwrap();
    assert!(stored.calculated_at.is_some());
    for at in [read.calculated_at, found.calculated_at, page.calculated_at] {
        assert_eq!(at, stored.calculated_at);
    }

    // Calculated again: every read says so.
    calculate(&w, run).await;
    let again = columns(&w, run).await;
    assert_ne!(again.calculated_at, read.calculated_at);
    assert_eq!(again.totals_in_run, read.totals_in_run);

    // Who approves it reads the same two figures in the request, as they are when it is sent (T-0288).
    let sent = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let facts: serde_json::Value =
        sqlx::query_scalar("SELECT facts FROM approval_requests WHERE id = $1")
            .bind(sent.approval_request_id.unwrap())
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(facts["employee_count"], 3);
    assert_eq!(facts["left_out_people"], 2);
    assert_eq!(facts["paid_net_total"], 693_002);
    assert!(facts.get("raises_without_past_count").is_none());
    assert_eq!(facts["net_total"], sent.net_total.halalas());
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_cost_before_is_that_of_the_latest_locked_run_of_the_same_pay_group() {
    let w = world().await;
    // December: everybody paid. No earlier locked run.
    let december = draft(&w, "2026-12").await;
    entry(&w, december, PAID, "ADDITION", "BONUS", 50_000).await;
    calculate(&w, december).await;
    let first = summary(&w, &w.hr, december).await.unwrap();
    assert_eq!((first.previous.as_ref(), first.change), (None, None));
    assert_eq!(first.in_run, Some(first.totals));
    lock(&w, december).await;

    // A second pay group: E3 alone from January on.
    let group = payroll::pay_groups::create(
        &w.module,
        &caller(&w.hr),
        &meta(),
        &PayGroupInput {
            legal_entity_id: w.entity,
            name_ar: "مجموعة تجريبية".into(),
            name_en: None,
        },
    )
    .await
    .unwrap()
    .id;
    payroll::pay_groups::place(
        &w.module,
        &caller(&w.hr),
        &meta(),
        group,
        &PayGroupMemberInput {
            employee_id: w.people[ZERO],
            from_month: "2027-01".into(),
            expected_pay_group_id: None,
        },
    )
    .await
    .unwrap();
    hold(&w, "2027-01").await;

    // January of the default group: one paid, one held. Before = December.
    let january = draft(&w, "2027-01").await;
    entry(&w, january, HELD, "DEDUCTION", "OTHER_DEDUCTION", 300_000).await;
    calculate(&w, january).await;
    let now = summary(&w, &w.hr, january).await.unwrap();
    let before = now.previous.as_ref().unwrap();
    assert_eq!(
        (before.run_id, before.month.as_str()),
        (december, "2026-12")
    );
    assert_eq!((before.totals, before.in_run), (first.totals, first.totals));
    let in_run = figures(&now.in_run.unwrap());
    assert_eq!(in_run[2], WAGE);
    assert_eq!(
        now.net_plus_employer.unwrap().halalas(),
        in_run[4] + in_run[5]
    );
    assert_eq!(Some(before.net_plus_employer), first.net_plus_employer);
    lock(&w, january).await;

    // The group's own January has no run before it: December and January of the default group are not its "before".
    let own = |month: &str| PayGroupRunInput {
        month: month.into(),
        is_trial: false,
    };
    let other =
        payroll::pay_groups::create_run(&w.module, &caller(&w.hr), &meta(), group, &own("2027-01"))
            .await
            .unwrap()
            .id;
    calculate(&w, other).await;
    let alone = summary(&w, &w.hr, other).await.unwrap();
    assert_eq!(alone.counts.included, 1);
    assert_eq!(alone.previous, None);
    lock(&w, other).await;

    // February: each group compares with its own January, the held person left out of the cost before.
    let february = draft(&w, "2027-02").await;
    calculate(&w, february).await;
    let before = summary(&w, &w.hr, february)
        .await
        .unwrap()
        .previous
        .unwrap();
    assert_eq!((before.run_id, before.month.as_str()), (january, "2027-01"));
    assert_eq!((before.totals, before.included), (now.totals, 2));
    assert_eq!(Some(before.in_run), now.in_run);
    assert_eq!(Some(before.net_plus_employer), now.net_plus_employer);
    assert_ne!(before.in_run, before.totals);
    let own_february =
        payroll::pay_groups::create_run(&w.module, &caller(&w.hr), &meta(), group, &own("2027-02"))
            .await
            .unwrap()
            .id;
    calculate(&w, own_february).await;
    let before = summary(&w, &w.hr, own_february)
        .await
        .unwrap()
        .previous
        .unwrap();
    assert_eq!((before.run_id, before.in_run), (other, alone.totals));

    // March: February is calculated, not locked, so January stays the one before.
    let march = draft(&w, "2027-03").await;
    calculate(&w, march).await;
    let before = summary(&w, &w.hr, march).await.unwrap().previous.unwrap();
    assert_eq!(before.run_id, january);
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_new_figures_stay_behind_the_payroll_right() {
    let w = world().await;
    let run = draft(&w, "2027-01").await;
    calculate(&w, run).await;

    // 403 without the right: the paid person himself too. His own salary has its own page.
    for who in [&w.manager, &w.employee] {
        let error = summary(&w, who, run).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden);
        let error = payroll::columns::run_columns(&w.module, &caller(who), run)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden);
    }
    // Another company, and an unknown run: 404.
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    for (who, id) in [(&stranger, run), (&w.hr, Uuid::now_v7())] {
        let error = summary(&w, who, id).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound);
        let error = payroll::columns::run_columns(&w.module, &caller(who), id)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound);
        let everything = PageRequest::new(None, None).unwrap();
        let error = payroll::payslips::list(&w.module, &caller(who), id, &everything)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound);
    }

    // A party to the approval request without the right: neither the cost nor the people in the run, not even as a
    // field on the wire.
    let request = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap()
        .approval_request_id
        .unwrap();
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE approval_requests SET assignee_membership_id = $2, assignee_role_code = NULL WHERE id = $1",
    )
    .bind(request)
    .bind(w.manager.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let party = summary(&w, &w.manager, run).await.unwrap();
    assert!(party.breakdown_withheld);
    assert_eq!((party.in_run, party.previous.as_ref()), (None, None));
    assert_eq!(party.net_plus_employer, None);
    let wire = serde_json::to_value(&party).unwrap();
    assert!(wire["in_run"].is_null());
    assert!(wire["net_plus_employer"].is_null());
    assert!(wire["calculated_at"].is_string());
    // The one with the right sees them on the same run.
    let full = summary(&w, &w.hr, run).await.unwrap();
    assert!(full.in_run.is_some() && full.net_plus_employer.is_some());
    w.db.drop_database().await;
}

/// The run is calculated over and over, one person paid in every second calculation and left out in the others, while
/// three readers ask. No answer may hold the payslips of one calculation and the left-out people of another.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn no_answer_mixes_two_calculations() {
    let w = Arc::new(world().await);
    let run = draft(&w, "2027-01").await;
    entry(&w, run, ZERO, "DEDUCTION", "OTHER_DEDUCTION", WAGE).await;
    calculate(&w, run).await;
    let done = Arc::new(AtomicBool::new(false));
    let mut readers = Vec::new();
    for _ in 0..3 {
        let (w, done) = (w.clone(), done.clone());
        readers.push(tokio::spawn(async move {
            let mut answers = 0;
            while !done.load(Ordering::Relaxed) {
                match payroll::columns::run_columns(&w.module, &caller(&w.hr), run).await {
                    Ok(read) => {
                        assert_adds_up(&read);
                        answers += 1;
                    }
                    Err(error) => assert_eq!(error.details[0].code, "PAYROLL_BUSY"),
                }
                match summary(&w, &w.hr, run).await {
                    Ok(found) => {
                        let left_out = found.counts.left_out == 1;
                        assert_eq!(found.in_run.unwrap() != found.totals, left_out);
                        assert_eq!(found.totals.net.halalas() == 2 * WAGE, left_out);
                    }
                    Err(error) => assert_eq!(error.details[0].code, "PAYROLL_BUSY"),
                }
            }
            answers
        }));
    }
    for round in 0..60 {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        sqlx::query("UPDATE payroll_run_entries SET amount = $2 WHERE run_id = $1")
            .bind(run)
            .bind(if round % 2 == 0 { 1_000 } else { WAGE })
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        calculate(&w, run).await;
    }
    done.store(true, Ordering::Relaxed);
    for reader in readers {
        assert!(reader.await.unwrap() > 0);
    }
}
