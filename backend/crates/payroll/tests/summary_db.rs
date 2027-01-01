//! T-0244 slice 1 against a real PostgreSQL: the summary of a run equals the sum of its stored payslips, by group,
//! by item and by payment method; the previous run is the latest LOCKED one of the legal entity; a DRAFT run has no
//! summary; another company's run is not found; a reader without the payroll right reads it only as a party to the
//! run's approval request. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use kernel::{ErrorCode, FakeClock, Money, PageRequest, TenantContext};
use payroll::Payroll;
use payroll::columns::RunColumnGroup;
use payroll::payslips::{PaymentMethod, Payslip};
use payroll::runs::{EntryKind, PayrollRunInput, RunEntryInput};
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

struct World {
    db: TestDb,
    tenant: TenantContext,
    module: Payroll,
    hr: Principal,
    /// No payroll right.
    manager: Principal,
    /// No payroll right.
    employee: Principal,
    entity: Uuid,
    /// E1 (a bank account on file), E2 and E3 (none).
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

/// 11 March 2027: December 2026 to February 2027 are over, and nobody has a punch.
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
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en, mhrsd_office_code, mhrsd_sequence) \
         VALUES ($1, 'منشأة', 'Synthetic Main', '1', '12345') RETURNING id",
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
    for (index, (code, wage, housing)) in [
        ("E1", 600_000i64, 150_000i64),
        ("E2", 500_000, 0),
        ("E3", 433_333, 100_001),
    ]
    .into_iter()
    .enumerate()
    {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', '2020-01-01', $3) \
             RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
             housing_allowance) VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', 48, $3, $4)",
        )
        .bind(t)
        .bind(id)
        .bind(wage)
        .bind(housing)
        .execute(&mut *tx)
        .await
        .unwrap();
        people[index] = id;
    }
    // A bank account on file for E1 only: synthetic bytes, never a real number.
    sqlx::query(
        "UPDATE employees SET iban_enc = decode(repeat('00', 29), 'hex'), iban_bidx = decode(repeat('01', 32), 'hex') \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(t)
    .bind(people[0])
    .execute(&mut *tx)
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
    World {
        db,
        tenant,
        module,
        hr,
        manager,
        employee,
        entity,
        people,
    }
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

async fn calculated(w: &World, month: &str, entries: &[(usize, EntryKind, &str, i64)]) -> Uuid {
    let run = draft(w, month).await;
    for (person, kind, code, halalas) in entries {
        let input = RunEntryInput {
            days: None,
            employee_id: w.people[*person],
            kind: *kind,
            code: Some((*code).to_owned()),
            name_ar: None,
            name_en: None,
            amount: Some(Money::from_halalas(*halalas)),
            overtime_minutes: None,
            note: Some("synthetic".to_owned()),
            idempotency_key: None,
            consent_on: None,
            reason: None,
            payment_way: None,
        };
        payroll::runs::add_entry(&w.module, &caller(&w.hr), &meta(), run, &input)
            .await
            .unwrap();
    }
    payroll::runs::calculate_run(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    run
}

async fn send(w: &World, run: Uuid) -> Uuid {
    payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap()
        .approval_request_id
        .unwrap()
}

/// Sent, approved as the decision job does it, then locked.
async fn lock(w: &World, run: Uuid) {
    send(w, run).await;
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

async fn slips(w: &World, run: Uuid) -> Vec<Payslip> {
    let everything = PageRequest::new(None, None).unwrap();
    payroll::payslips::list(&w.module, &caller(&w.hr), run, &everything)
        .await
        .unwrap()
        .items
}

async fn summary(w: &World, who: &Principal, run: Uuid) -> Result<RunSummary, kernel::AppError> {
    payroll::summary::summary(&w.module, &caller(who), run, &Default::default()).await
}

fn sum(slips: &[Payslip], pick: fn(&Payslip) -> Money) -> i64 {
    slips.iter().map(|slip| pick(slip).halalas()).sum()
}

/// Every sum of the summary against the stored payslips and the run.
async fn assert_adds_up(w: &World, run: Uuid, found: &RunSummary) {
    let slips = slips(w, run).await;
    let stored = payroll::runs::get(&w.module, &caller(&w.hr), run)
        .await
        .unwrap();
    let t = found.totals;
    assert_eq!(t.gross.halalas(), sum(&slips, |s| s.gross_amount));
    assert_eq!(t.deductions.halalas(), sum(&slips, |s| s.deduction_amount));
    assert_eq!(t.net.halalas(), sum(&slips, |s| s.net_amount));
    assert_eq!(
        t.employer.halalas(),
        sum(&slips, |s| s.employer_contribution)
    );
    assert_eq!(t.gross, stored.gross_total);
    assert_eq!(t.deductions, stored.deduction_total);
    assert_eq!(t.net, stored.net_total);
    assert_eq!(t.employer, stored.employer_contribution_total);
    assert_eq!(
        t.fixed_pay.halalas() + t.additions.halalas(),
        t.gross.halalas()
    );
    let of = |group: RunColumnGroup| -> i64 {
        found
            .by_item
            .iter()
            .filter(|item| item.group == group)
            .map(|item| item.amount.halalas())
            .sum()
    };
    assert_eq!(of(RunColumnGroup::FixedPay), t.fixed_pay.halalas());
    assert_eq!(of(RunColumnGroup::Addition), t.additions.halalas());
    assert_eq!(of(RunColumnGroup::Deduction), t.deductions.halalas());
    assert_eq!(of(RunColumnGroup::Employer), t.employer.halalas());
    // Every line of every payslip is in exactly one item.
    let lines: i64 = slips
        .iter()
        .flat_map(|slip| &slip.lines)
        .map(|line| line.amount)
        .sum();
    let items: i64 = found.by_item.iter().map(|item| item.amount.halalas()).sum();
    assert_eq!(items, lines);
    let people: i64 = found.by_payment_method.iter().map(|m| m.people).sum();
    let net: i64 = found
        .by_payment_method
        .iter()
        .map(|m| m.net.halalas())
        .sum();
    assert_eq!(people, i64::from(stored.employee_count));
    assert_eq!(found.counts.included, i64::from(stored.employee_count));
    assert_eq!(found.counts.left_out, 0);
    assert_eq!(net, t.net.halalas());
}

#[tokio::test]
async fn the_summary_is_the_sum_of_the_payslips_and_compares_with_the_last_locked_run() {
    let w = world().await;
    use EntryKind::{Addition, Deduction};

    // A DRAFT run has no summary.
    let december = draft(&w, "2026-12").await;
    let error = summary(&w, &w.hr, december).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(error.details[0].code, "NOT_CALCULATED");

    // The first run: no previous one.
    payroll::runs::calculate_run(&w.module, &caller(&w.hr), &meta(), december)
        .await
        .unwrap();
    let first = summary(&w, &w.hr, december).await.unwrap();
    assert_adds_up(&w, december, &first).await;
    assert_eq!(first.previous, None);
    assert_eq!(first.change, None);
    assert!(!first.breakdown_withheld);
    assert_eq!(first.month, "2026-12");
    let methods: Vec<_> = first
        .by_payment_method
        .iter()
        .map(|m| (m.method, m.people))
        .collect();
    assert_eq!(
        methods,
        [
            (PaymentMethod::BankTransfer, 1),
            (PaymentMethod::NoBankAccount, 2)
        ]
    );
    lock(&w, december).await;

    // January with entries, locked; February calculated, not locked; March compares with January.
    let january = calculated(
        &w,
        "2027-01",
        &[
            (0, Addition, "BONUS", 100_003),
            (1, Deduction, "ADVANCE", 7_001),
        ],
    )
    .await;
    let found = summary(&w, &w.hr, january).await.unwrap();
    assert_adds_up(&w, january, &found).await;
    let previous = found.previous.clone().unwrap();
    assert_eq!(
        (previous.run_id, previous.month.as_str()),
        (december, "2026-12")
    );
    assert_eq!(previous.totals, first.totals);
    let change = found.change.unwrap();
    assert_eq!(
        change.net.halalas(),
        found.totals.net.halalas() - first.totals.net.halalas()
    );
    assert_eq!(
        change.gross.halalas(),
        found.totals.gross.halalas() - first.totals.gross.halalas()
    );
    assert_eq!(
        change.deductions.halalas(),
        found.totals.deductions.halalas() - first.totals.deductions.halalas()
    );
    assert_eq!(
        (
            change.people_new,
            change.people_removed,
            change.people_changed
        ),
        (0, 0, 2)
    );
    let bonus = found
        .by_item
        .iter()
        .find(|item| item.code == "BONUS")
        .unwrap();
    assert_eq!((bonus.amount.halalas(), bonus.employee_count), (100_003, 1));
    assert_eq!(bonus.group, RunColumnGroup::Addition);
    lock(&w, january).await;
    let january_totals = summary(&w, &w.hr, january).await.unwrap().totals;

    let february = calculated(&w, "2027-02", &[(2, Addition, "BONUS", 50_000)]).await;
    let march = calculated(&w, "2027-03", &[]).await;
    let found = summary(&w, &w.hr, march).await.unwrap();
    assert_adds_up(&w, march, &found).await;
    let previous = found.previous.unwrap();
    assert_eq!(
        (previous.run_id, previous.month.as_str(), previous.included),
        (january, "2027-01", 3)
    );
    assert_eq!(previous.totals, january_totals);
    // February is not locked: never the previous run.
    assert_ne!(previous.run_id, february);
}

#[tokio::test]
async fn another_company_never_reads_the_summary() {
    let w = world().await;
    let run = calculated(&w, "2027-01", &[]).await;
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    let error = summary(&w, &stranger, run).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    // Its own HR: an unknown run is 404.
    let error = summary(&w, &w.hr, Uuid::now_v7()).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
}

#[tokio::test]
async fn without_the_payroll_right_only_a_party_to_the_approval_reads_it() {
    let w = world().await;
    use EntryKind::{Addition, Deduction};
    // A locked month first, so HR's summary has a previous run and a change.
    let december = calculated(&w, "2026-12", &[]).await;
    lock(&w, december).await;
    let run = calculated(
        &w,
        "2027-01",
        &[
            (0, Addition, "BONUS", 100_003),
            (1, Deduction, "ADVANCE", 7_001),
        ],
    )
    .await;
    // Not sent: nobody without the right.
    for who in [&w.manager, &w.employee] {
        let error = summary(&w, who, run).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden);
        // An unknown run says nothing more.
        let error = summary(&w, who, Uuid::now_v7()).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden);
    }
    // Sent; the request waits for the manager.
    let request = send(&w, run).await;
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

    // HR: the whole summary.
    let full = summary(&w, &w.hr, run).await.unwrap();
    assert!(!full.breakdown_withheld);
    assert!(!full.by_item.is_empty());
    assert_eq!(full.by_payment_method.len(), 2);
    assert_eq!(full.previous.as_ref().unwrap().run_id, december);
    assert!(full.change.is_some());

    // The party: the totals and counts only, the same as HR's.
    let party = summary(&w, &w.manager, run).await.unwrap();
    assert!(party.breakdown_withheld);
    assert_eq!(
        (party.run_id, party.month.as_str(), party.status),
        (full.run_id, full.month.as_str(), full.status)
    );
    assert_eq!(party.totals, full.totals);
    assert_eq!(party.counts, full.counts);
    assert!(party.by_item.is_empty());
    assert!(party.by_payment_method.is_empty());
    assert_eq!(party.previous, None);
    assert_eq!(party.change, None);

    // The party asks for a few people: their totals are their pay.
    let few = payroll::run_people::RunPeopleText {
        nationality: Some("SAU".into()),
        ..Default::default()
    };
    let few = payroll::run_people::RunPeople::read(&few).unwrap();
    let error = payroll::summary::summary(&w.module, &caller(&w.manager), run, &few)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);

    // Anyone else still not.
    let error = summary(&w, &w.employee, run).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
}
