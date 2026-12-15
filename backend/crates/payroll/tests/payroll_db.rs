//! T-0121 payroll against a real PostgreSQL (TestDb): pay components + a recurring component, a
//! November run of one legal entity with attendance (absence, late), approved unpaid leave (leave
//! module), overtime and one-off entries, GOSI per regime, the exact payslip amounts, the comparison
//! with October, review → approvals (owner) → worker job → APPROVED, the WPS file, the manual lock,
//! database-level immutability, permissions and tenant isolation. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use approvals::requests::{Decision, DecisionInput};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use jobs::{Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{CivilDate, ErrorCode, FakeClock, Money, PageRequest, TenantContext};
use payroll::Payroll;
use payroll::components::PayComponentInput;
use payroll::payslips::{ComparisonChange, Payslip};
use payroll::runs::{EntryKind, PayrollRunInput, RunEntryInput, RunStatus};
use payroll::wps::SkipReason;
use secrets::{ColumnRef, FieldRef, Keyring, LocalKek};
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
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
    owner: Principal,
    hr: Principal,
    officer: Principal,
    staff: Principal,
    entity: Uuid,
    other_entity: Uuid,
    /// Saudi, hired 2020, full contract, linked to `staff`.
    saudi: Uuid,
    /// Egyptian, hired 2026-11-16.
    expat: Uuid,
    /// No contract.
    no_contract: Uuid,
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

async fn seal(
    keyring: &Keyring,
    tx: &mut db::TenantTx,
    id: Uuid,
    column: (&'static str, &'static str),
    value: &str,
) -> (Vec<u8>, Vec<u8>) {
    let ciphertext = keyring
        .seal_field(
            tx,
            FieldRef {
                table: "employees",
                column: column.0,
                row: id.as_bytes(),
            },
            value.as_bytes(),
        )
        .await
        .unwrap();
    let index = keyring
        .blind_index(
            tx,
            ColumnRef {
                table: "employees",
                column: column.1,
            },
            value.as_bytes(),
        )
        .await
        .unwrap();
    (ciphertext, index.mac.to_vec())
}

async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let officer =
        member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrOfficer).await;
    let staff = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("employee", DataScope::OwnSelf)],
    )
    .await;
    let keyring = Arc::new(Keyring::new(Arc::new(LocalKek::for_tests(7))));
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let t = *tenant.tenant_id.as_uuid();
    let entity = |name: &'static str| {
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO legal_entities (tenant_id, name_ar, name_en, mhrsd_office_code, mhrsd_sequence, \
             payroll_bank_sarie_id) VALUES ($1, 'منشأة', $2, '1', '12345', 'RJHISARI') RETURNING id",
        )
        .bind(t)
        .bind(name)
    };
    let main_entity = entity("Synthetic Main").fetch_one(&mut *tx).await.unwrap();
    let other_entity = entity("Synthetic Other").fetch_one(&mut *tx).await.unwrap();
    let employee = |code: &'static str, nationality: &'static str, hire: &'static str, at: Uuid| {
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', $3, 'MALE', $4::date, $5) RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(nationality)
        .bind(hire)
        .bind(at)
    };
    let saudi = employee("SAU01", "SAU", "2020-01-01", main_entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let expat = employee("EGY01", "EGY", "2026-11-16", main_entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let no_contract = employee("NOC01", "SAU", "2020-01-01", main_entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let elsewhere = employee("OTH01", "SAU", "2020-01-01", other_entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    for (id, start, basic, housing, other, hours) in [
        (saudi, "2020-01-01", 1_000_000i64, 250_000i64, 50_000i64, 40),
        (expat, "2026-11-16", 600_000, 0, 0, 40),
        (elsewhere, "2020-01-01", 900_000, 0, 0, 40),
    ] {
        sqlx::query(
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
             housing_allowance, other_allowances) VALUES ($1, $2, 'INDEFINITE', $3::date, $4, $5, $6, $7)",
        )
        .bind(t)
        .bind(id)
        .bind(start)
        .bind(hours)
        .bind(basic)
        .bind(housing)
        .bind(other)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    people::directory::seed_user_link(&mut tx, saudi, staff.membership_id)
        .await
        .unwrap();
    // The Saudi's IBAN + national id, sealed like the people module seals them.
    let (iban, iban_bidx) = seal(
        &keyring,
        &mut tx,
        saudi,
        ("iban_enc", "iban_bidx"),
        "SA0380000000608010167519",
    )
    .await;
    let (national, national_bidx) = seal(
        &keyring,
        &mut tx,
        saudi,
        ("national_id_enc", "national_id_bidx"),
        "1000000001",
    )
    .await;
    sqlx::query(
        "UPDATE employees SET iban_enc = $3, iban_bidx = $4, national_id_enc = $5, national_id_bidx = $6 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(t)
    .bind(saudi)
    .bind(iban)
    .bind(iban_bidx)
    .bind(national)
    .bind(national_bidx)
    .execute(&mut *tx)
    .await
    .unwrap();
    // Late minutes are deducted at the minute wage (company setting).
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) \
         VALUES ($1, 'payroll.late_deduction', 'string', '\"MINUTE_RATE\"')",
    )
    .bind(t)
    .execute(&mut *tx)
    .await
    .unwrap();
    // Attendance (default shift 08:00–17:00 local, Sun–Thu): the Saudi works every November work
    // day except Tue 24 (absent), Sun 22 + Mon 23 (unpaid leave below), late 45 minutes on Mon 2.
    attendance::ensure_setup(&mut tx).await.unwrap();
    for day in 1..=30u32 {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 11, day).unwrap();
        let weekday = chrono::Datelike::weekday(&date).number_from_monday();
        if weekday == 5 || weekday == 6 || [22, 23, 24].contains(&day) {
            continue;
        }
        let (in_h, in_m) = if day == 2 { (5, 45) } else { (5, 0) };
        for (h, m, direction) in [(in_h, in_m, "IN"), (14, 0, "OUT")] {
            sqlx::query(
                "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source) \
                 VALUES ($1, $2, $3, $4, 'MANUAL')",
            )
            .bind(t)
            .bind(saudi)
            .bind(Utc.with_ymd_and_hms(2026, 11, day, h, m, 0).unwrap())
            .bind(direction)
            .execute(&mut *tx)
            .await
            .unwrap();
        }
    }
    // Approved unpaid leave (leave module data) on Sun 22 + Mon 23 November.
    leave::ensure_setup(&mut tx).await.unwrap();
    sqlx::query(
        "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
         days, pay_breakdown, status, decided_at) \
         SELECT $1, $2, id, code, DATE '2026-11-22', DATE '2026-11-23', 2, '[{\"days\": 2, \"pay_bp\": 0}]', \
         'APPROVED', now() FROM leave_types WHERE tenant_id = $1 AND code = 'unpaid' \
         ORDER BY effective_from DESC LIMIT 1",
    )
    .bind(t)
    .bind(saudi)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    // 2026-12-11 12:00 Riyadh: November is complete.
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    let module = Payroll::new(
        db.app_user().clone(),
        clock,
        Arc::new(leave::calendar::LeaveCalendar),
        Some(keyring),
    );
    World {
        db,
        tenant,
        module,
        owner,
        hr,
        officer,
        staff,
        entity: main_entity,
        other_entity,
        saudi,
        expat,
        no_contract,
    }
}

async fn drain(w: &World) {
    let mut registry = JobRegistry::new();
    registry
        .register_job(
            payroll::decision::DECISION_JOB,
            payroll::decision::DecisionHandler,
            jobs::JobOptions::default(),
        )
        .unwrap();
    for event in [
        approvals::REQUEST_APPROVED,
        approvals::REQUEST_REJECTED,
        approvals::REQUEST_CANCELLED,
    ] {
        registry
            .subscribe(event, payroll::decision::DECISION_JOB, Retry::UpTo(3))
            .unwrap();
    }
    let worker = Worker::new(
        w.db.app_worker().clone(),
        registry,
        WorkerConfig::new("payroll-test"),
    )
    .unwrap();
    for _ in 0..20 {
        if worker.run_once().await.unwrap() == 0 {
            return;
        }
    }
    panic!("the queue did not drain");
}

fn amount(payslip: &Payslip, code: &str) -> Option<i64> {
    payslip
        .lines
        .iter()
        .find(|l| l.code == code)
        .map(|l| l.amount)
}

fn entry(
    employee_id: Uuid,
    kind: EntryKind,
    code: &str,
    amount: i64,
    minutes: i32,
) -> RunEntryInput {
    RunEntryInput {
        employee_id,
        kind,
        code: Some(code.to_owned()),
        amount: (amount > 0).then(|| Money::from_halalas(amount)),
        overtime_minutes: (minutes > 0).then_some(minutes),
        note: Some("synthetic".to_owned()),
    }
}

#[tokio::test]
async fn a_month_runs_from_draft_to_locked_with_exact_amounts() {
    let w = world().await;
    let (hr, owner) = (caller(&w.hr), caller(&w.owner));
    let module = &w.module;

    // GOSI rates are seeded as data, flagged for verification.
    let rates = payroll::gosi::list(module, &hr).await.unwrap();
    assert_eq!(rates.items.len(), 7);
    assert!(rates.items.iter().all(|r| r.needs_verification));

    // A recurring transport allowance for the Saudi.
    payroll::components::create(
        module,
        &hr,
        &meta(),
        w.saudi,
        &PayComponentInput {
            code: "TRANSPORT".into(),
            name_ar: "بدل نقل".into(),
            name_en: "Transport".into(),
            amount: Money::from_halalas(60_000),
            effective_from: CivilDate::from_ymd(2026, 1, 1).unwrap(),
            effective_to: None,
        },
    )
    .await
    .unwrap();
    let pay = payroll::components::employee_pay(module, &hr, w.saudi)
        .await
        .unwrap();
    assert_eq!(pay.monthly_total.halalas(), 1_360_000);
    assert_eq!(pay.contract.unwrap().basic_salary.halalas(), 1_000_000);

    // October first (for the comparison), then November.
    let october = payroll::runs::create(
        module,
        &hr,
        &meta(),
        &PayrollRunInput {
            legal_entity_id: w.entity,
            month: "2026-10".into(),
        },
    )
    .await
    .unwrap();
    payroll::runs::calculate_run(module, &hr, &meta(), october.id)
        .await
        .unwrap();
    let run = payroll::runs::create(
        module,
        &hr,
        &meta(),
        &PayrollRunInput {
            legal_entity_id: w.entity,
            month: "2026-11".into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(run.status, RunStatus::Draft);
    let duplicate = payroll::runs::create(
        module,
        &hr,
        &meta(),
        &PayrollRunInput {
            legal_entity_id: w.entity,
            month: "2026-11".into(),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(duplicate.code, ErrorCode::Conflict);

    // Entries: overtime + an advance for the Saudi, a bonus for the expat; not for another entity.
    for input in [
        entry(w.saudi, EntryKind::Overtime, "OVERTIME", 0, 120),
        entry(w.saudi, EntryKind::Deduction, "ADVANCE", 20_000, 0),
        entry(w.expat, EntryKind::Addition, "BONUS", 100_000, 0),
    ] {
        payroll::runs::add_entry(module, &hr, &meta(), run.id, &input)
            .await
            .unwrap();
    }
    let removed = payroll::runs::add_entry(
        module,
        &hr,
        &meta(),
        run.id,
        &entry(w.expat, EntryKind::Addition, "EXTRA", 5_000, 0),
    )
    .await
    .unwrap();
    payroll::runs::delete_entry(module, &hr, &meta(), run.id, removed.id)
        .await
        .unwrap();
    let outsider = Uuid::now_v7();
    let error = payroll::runs::add_entry(
        module,
        &hr,
        &meta(),
        run.id,
        &entry(outsider, EntryKind::Addition, "BONUS", 1, 0),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);

    // Calculate.
    let run = payroll::runs::calculate_run(module, &hr, &meta(), run.id)
        .await
        .unwrap();
    assert_eq!(run.status, RunStatus::Calculated);
    assert_eq!(run.employee_count, 3);
    let page = payroll::payslips::list(module, &hr, run.id, &PageRequest::new(None, None).unwrap())
        .await
        .unwrap();
    let codes: Vec<&str> = page
        .items
        .iter()
        .map(|p| p.employee_code.as_str())
        .collect();
    assert_eq!(codes, vec!["EGY01", "NOC01", "SAU01"]);

    // The Saudi: full month, W = 1 360 000, 8 h days.
    let saudi = payroll::payslips::get(module, &hr, run.id, w.saudi)
        .await
        .unwrap();
    assert_eq!(saudi.facts.absent_days, 1);
    assert_eq!(saudi.facts.late_minutes, 45);
    assert_eq!(saudi.facts.unpaid_leave_days, 2);
    assert_eq!(saudi.facts.overtime_minutes, 120);
    assert_eq!(amount(&saudi, "BASIC"), Some(1_000_000));
    assert_eq!(amount(&saudi, "HOUSING"), Some(250_000));
    assert_eq!(amount(&saudi, "OTHER"), Some(50_000));
    assert_eq!(amount(&saudi, "TRANSPORT"), Some(60_000));
    assert_eq!(amount(&saudi, "OVERTIME"), Some(15_500));
    assert_eq!(amount(&saudi, "ABSENCE"), Some(45_333));
    assert_eq!(amount(&saudi, "UNPAID_LEAVE"), Some(90_667));
    assert_eq!(amount(&saudi, "LATE"), Some(4_250));
    assert_eq!(amount(&saudi, "ADVANCE"), Some(20_000));
    assert_eq!(amount(&saudi, "GOSI_EMPLOYEE"), Some(121_875));
    assert_eq!(amount(&saudi, "GOSI_EMPLOYER"), Some(146_875));
    assert_eq!(saudi.gross_amount.halalas(), 1_375_500);
    assert_eq!(saudi.deduction_amount.halalas(), 282_125);
    assert_eq!(saudi.net_amount.halalas(), 1_093_375);
    assert!(saudi.warnings.is_empty());

    // The expat: 15 of 30 days, absent on his 11 work days, a bonus, employer-only GOSI.
    let expat = payroll::payslips::get(module, &hr, run.id, w.expat)
        .await
        .unwrap();
    assert_eq!(expat.employed_days, 15);
    assert_eq!(amount(&expat, "BASIC"), Some(300_000));
    assert_eq!(amount(&expat, "ABSENCE"), Some(220_000));
    assert_eq!(amount(&expat, "BONUS"), Some(100_000));
    assert_eq!(amount(&expat, "GOSI_EMPLOYEE"), None);
    assert_eq!(amount(&expat, "GOSI_EMPLOYER"), Some(6_000));
    assert_eq!(expat.net_amount.halalas(), 180_000);

    // No contract: a zero payslip with a warning.
    let none = payroll::payslips::get(module, &hr, run.id, w.no_contract)
        .await
        .unwrap();
    assert_eq!(none.warnings, vec!["NO_CONTRACT".to_owned()]);
    assert_eq!(none.net_amount.halalas(), 0);

    assert_eq!(run.gross_total.halalas(), 1_775_500);
    assert_eq!(run.deduction_total.halalas(), 502_125);
    assert_eq!(run.net_total.halalas(), 1_273_375);
    assert_eq!(run.employer_contribution_total.halalas(), 152_875);
    assert_eq!(run.warning_count, 1);

    // Comparison with October.
    let comparison = payroll::payslips::comparison(module, &hr, run.id)
        .await
        .unwrap();
    assert_eq!(comparison.previous_run_id, Some(october.id));
    let change_of = |id: Uuid| {
        comparison
            .items
            .iter()
            .find(|i| i.employee_id == id)
            .map(|i| i.change)
    };
    assert_eq!(change_of(w.expat), Some(ComparisonChange::New));
    assert_eq!(change_of(w.saudi), Some(ComparisonChange::Changed));
    assert_eq!(change_of(w.no_contract), Some(ComparisonChange::Same));

    // Permissions: the officer reads but cannot calculate; the employee cannot read.
    payroll::runs::get(module, &caller(&w.officer), run.id)
        .await
        .unwrap();
    let error = payroll::runs::calculate_run(module, &caller(&w.officer), &meta(), run.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let error = payroll::runs::get(module, &caller(&w.staff), run.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);

    // The bank file needs an approved run.
    let error = payroll::wps::export(module, &hr, &meta(), run.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);

    // Review = sent for approval; the run is frozen.
    let reviewed = payroll::runs::review(module, &hr, &meta(), run.id)
        .await
        .unwrap();
    assert_eq!(reviewed.status, RunStatus::Reviewed);
    let approval = reviewed.approval_request_id.unwrap();
    for error in [
        payroll::runs::calculate_run(module, &hr, &meta(), run.id)
            .await
            .unwrap_err(),
        payroll::runs::add_entry(
            module,
            &hr,
            &meta(),
            run.id,
            &entry(w.saudi, EntryKind::Addition, "BONUS", 1, 0),
        )
        .await
        .unwrap_err(),
        payroll::runs::lock(module, &hr, &meta(), run.id)
            .await
            .unwrap_err(),
    ] {
        assert_eq!(error.code, ErrorCode::Conflict);
    }
    // The database refuses changes to a reviewed run's payslips and totals too.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let refused = sqlx::query("DELETE FROM payroll_payslips WHERE run_id = $1")
        .bind(run.id)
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
    tx.rollback().await.unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let refused = sqlx::query("UPDATE payroll_runs SET net_total = 1 WHERE id = $1")
        .bind(run.id)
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
    tx.rollback().await.unwrap();

    // The owner approves (the requester never could); the worker job applies it.
    let engine = &module.attendance.approvals;
    let detail = approvals::requests::get(engine, &owner, approval)
        .await
        .unwrap();
    approvals::requests::decide(
        engine,
        &owner,
        &meta(),
        approval,
        &DecisionInput {
            decision: Decision::Approve,
            activation: detail.request.activation,
            comment: None,
        },
    )
    .await
    .unwrap();
    drain(&w).await;
    let approved = payroll::runs::get(module, &hr, run.id).await.unwrap();
    assert_eq!(approved.status, RunStatus::Approved);
    assert!(approved.approved_at.is_some());
    drain(&w).await;

    // The WPS file: the Saudi is paid, the expat has no IBAN, no-contract has no pay.
    let file = payroll::wps::export(module, &hr, &meta(), run.id)
        .await
        .unwrap();
    assert_eq!(file.record_count, 1);
    assert_eq!(file.total_amount.halalas(), 1_093_375);
    assert_eq!(file.file_name, "WPS_1-12345_2026-11.csv");
    let lines: Vec<&str> = file.content.split("\r\n").collect();
    assert_eq!(
        lines[0],
        "EDR,1000000001,80,SA0380000000608010167519,2026-11-01,2026-11-30,30,10778.75,155.00,2"
    );
    assert!(lines[1].starts_with("SCR,1-12345,RJHISARI,2026-12-11,1200,112026,1,10933.75,SAR,"));
    let skipped: Vec<(Uuid, SkipReason)> = file
        .skipped
        .iter()
        .map(|s| (s.employee_id, s.reason))
        .collect();
    assert!(skipped.contains(&(w.expat, SkipReason::NoIban)));
    assert!(skipped.contains(&(w.no_contract, SkipReason::NetNotPositive)));

    // The manual lock; a locked run never changes again.
    let locked = payroll::runs::lock(module, &hr, &meta(), run.id)
        .await
        .unwrap();
    assert_eq!(locked.status, RunStatus::Locked);
    let error = payroll::runs::lock(module, &hr, &meta(), run.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let refused = sqlx::query("UPDATE payroll_runs SET approval_request_id = NULL WHERE id = $1")
        .bind(run.id)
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
    tx.rollback().await.unwrap();

    // Every write is audited.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let actions: Vec<String> = sqlx::query_scalar(
        "SELECT action FROM audit_events WHERE entity_id = $1 ORDER BY occurred_at, action",
    )
    .bind(run.id)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    for action in [
        "payroll.run.create",
        "payroll.run.calculate",
        "payroll.run.review",
        "payroll.run.export_wps",
        "payroll.run.lock",
    ] {
        assert!(
            actions.iter().any(|a| a == action),
            "missing audit {action}: {actions:?}"
        );
    }

    w.db.drop_database().await;
}

#[tokio::test]
async fn a_rejected_run_goes_back_and_other_tenants_see_nothing() {
    let w = world().await;
    let hr = caller(&w.hr);
    let module = &w.module;
    let run = payroll::runs::create(
        module,
        &hr,
        &meta(),
        &PayrollRunInput {
            legal_entity_id: w.other_entity,
            month: "2026-11".into(),
        },
    )
    .await
    .unwrap();
    payroll::runs::calculate_run(module, &hr, &meta(), run.id)
        .await
        .unwrap();
    let reviewed = payroll::runs::review(module, &hr, &meta(), run.id)
        .await
        .unwrap();
    let approval = reviewed.approval_request_id.unwrap();
    let engine = &module.attendance.approvals;
    let detail = approvals::requests::get(engine, &caller(&w.owner), approval)
        .await
        .unwrap();
    approvals::requests::decide(
        engine,
        &caller(&w.owner),
        &meta(),
        approval,
        &DecisionInput {
            decision: Decision::Reject,
            activation: detail.request.activation,
            comment: Some("Check the overtime".into()),
        },
    )
    .await
    .unwrap();
    drain(&w).await;
    let back = payroll::runs::get(module, &hr, run.id).await.unwrap();
    assert_eq!(back.status, RunStatus::Calculated);
    // It can be corrected and calculated again.
    payroll::runs::calculate_run(module, &hr, &meta(), run.id)
        .await
        .unwrap();

    // Another company's owner sees nothing of it.
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    let error = payroll::runs::get(module, &caller(&stranger), run.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let page = payroll::runs::list(
        module,
        &caller(&stranger),
        payroll::runs::RunFilter::default(),
        &PageRequest::new(None, None).unwrap(),
    )
    .await
    .unwrap();
    assert!(page.items.is_empty());
    let error = payroll::runs::create(
        module,
        &caller(&stranger),
        &meta(),
        &PayrollRunInput {
            legal_entity_id: w.entity,
            month: "2026-11".into(),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);

    w.db.drop_database().await;
}

/// An approved leave of a seeded type, as the leave module stores it.
async fn approved_leave(w: &World, employee: Uuid, code: &str, start: &str, end: &str) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let inserted = sqlx::query(
        "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
         days, pay_breakdown, status, decided_at) \
         SELECT $1, $2, id, code, $4::date, $5::date, $5::date - $4::date + 1, '[]', 'APPROVED', now() \
         FROM leave_types WHERE tenant_id = $1 AND code = $3 ORDER BY effective_from DESC LIMIT 1",
    )
    .bind(*w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(code)
    .bind(start)
    .bind(end)
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(inserted.rows_affected(), 1);
    tx.commit().await.unwrap();
}

async fn punch(w: &World, employee: Uuid, day: u32, hour: u32, direction: &str) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source) \
         VALUES ($1, $2, $3, $4, 'MANUAL')",
    )
    .bind(*w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(Utc.with_ymd_and_hms(2026, 11, day, hour, 0, 0).unwrap())
    .bind(direction)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// A new calculated run of the main entity.
async fn calculated(w: &World, month: &str) -> Uuid {
    let hr = caller(&w.hr);
    let run = payroll::runs::create(
        &w.module,
        &hr,
        &meta(),
        &PayrollRunInput {
            legal_entity_id: w.entity,
            month: month.into(),
        },
    )
    .await
    .unwrap();
    payroll::runs::calculate_run(&w.module, &hr, &meta(), run.id)
        .await
        .unwrap();
    run.id
}

async fn recalculate(w: &World, run: Uuid) {
    payroll::runs::calculate_run(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
}

async fn payslip_of(w: &World, run: Uuid, employee: Uuid) -> Payslip {
    payroll::payslips::get(&w.module, &caller(&w.hr), run, employee)
        .await
        .unwrap()
}

/// (days, deducted share in basis points, amount) of the sick lines.
fn sick_lines(payslip: &Payslip) -> Vec<(Option<i64>, Option<i32>, i64)> {
    payslip
        .lines
        .iter()
        .filter(|l| l.code == "SICK_LEAVE_REDUCED")
        .map(|l| (l.quantity, l.rate_bp, l.amount))
        .collect()
}

/// T-0169: a sick leave over two months after 80 earlier sick days: the last ten days at 75 % fall
/// half in October and half in November, the rest of November's sick days are unpaid.
#[tokio::test]
async fn sick_days_are_paid_by_their_legal_tier_once() {
    let w = world().await;
    // 1 January – 21 March = 80 days (30 full, 50 at 75 %), inside the window of 27 October.
    approved_leave(&w, w.saudi, "sick", "2026-01-01", "2026-03-21").await;
    // 27 October – 12 November = 17 days: places 81–90 at 75 %, 91–97 unpaid.
    approved_leave(&w, w.saudi, "sick", "2026-10-27", "2026-11-12").await;

    let october = calculated(&w, "2026-10").await;
    let slip = payslip_of(&w, october, w.saudi).await;
    // 1 300 000 / 30 × 5 × 25 % = 54 166.67 → 54 167.
    assert_eq!(sick_lines(&slip), vec![(Some(5), Some(2_500), 54_167)]);

    let november = calculated(&w, "2026-11").await;
    let slip = payslip_of(&w, november, w.saudi).await;
    assert_eq!(
        sick_lines(&slip),
        vec![
            (Some(5), Some(2_500), 54_167),
            // 1 300 000 / 30 × 7 = 303 333.33.
            (Some(7), Some(10_000), 303_333),
        ]
    );
    // No day twice: the unpaid leave (2 days) and the absence (1 day) stay as they were.
    assert_eq!(slip.facts.unpaid_leave_days, 2);
    assert_eq!(slip.facts.absent_days, 1);
    assert_eq!(amount(&slip, "UNPAID_LEAVE"), Some(86_667));
    assert_eq!(amount(&slip, "ABSENCE"), Some(43_333));
    assert_eq!(amount(&slip, "GOSI_EMPLOYEE"), Some(121_875));
    assert_eq!(slip.gross_amount.halalas(), 1_300_000);
    assert_eq!(slip.deduction_amount.halalas(), 609_375);
    assert_eq!(slip.net_amount.halalas(), 690_625);
    w.db.drop_database().await;
}

/// T-0169: a fully paid sick leave changes nothing; a calculated run changes only when it is
/// calculated again.
#[tokio::test]
async fn a_fully_paid_sick_leave_changes_nothing() {
    let w = world().await;
    let run = calculated(&w, "2026-11").await;
    let before = payslip_of(&w, run, w.saudi).await;
    let recalculate = || async {
        payroll::runs::calculate_run(&w.module, &caller(&w.hr), &meta(), run)
            .await
            .unwrap();
    };

    approved_leave(&w, w.saudi, "sick", "2026-11-10", "2026-11-12").await;
    recalculate(&w, run).await;
    let full = payslip_of(&w, run, w.saudi).await;
    assert_eq!(full.lines, before.lines);
    assert_eq!(full.net_amount, before.net_amount);
    assert_eq!(full.warnings, before.warnings);

    // 30 earlier sick days approved later move the three days to the 75 % tier, at the next
    // calculation only.
    approved_leave(&w, w.saudi, "sick", "2026-05-01", "2026-05-30").await;
    assert_eq!(payslip_of(&w, run, w.saudi).await.lines, before.lines);
    recalculate(&w, run).await;
    let reduced = payslip_of(&w, run, w.saudi).await;
    // 1 300 000 / 30 × 3 × 25 % = 32 500.
    assert_eq!(sick_lines(&reduced), vec![(Some(3), Some(2_500), 32_500)]);
    w.db.drop_database().await;
}

/// T-0169: early leave and missing punches are counted and flagged, never deducted.
#[tokio::test]
async fn attendance_that_is_not_priced_is_a_warning_not_a_deduction() {
    let w = world().await;
    // The expat: Tue 17 in at 08:00 without a check-out; Wed 18 08:00–15:00 (two hours early).
    punch(&w, w.expat, 17, 5, "IN").await;
    punch(&w, w.expat, 18, 5, "IN").await;
    punch(&w, w.expat, 18, 12, "OUT").await;
    let run = calculated(&w, "2026-11").await;
    let slip = payslip_of(&w, run, w.expat).await;
    assert_eq!(slip.facts.early_leave_minutes, 120);
    assert_eq!(slip.facts.missing_punch_days, 1);
    assert_eq!(slip.facts.short_minutes, 0);
    assert_eq!(slip.warnings, vec!["ATTENDANCE_NOT_PRICED".to_owned()]);
    // 11 work days, 9 of them absent: the only deduction.
    assert_eq!(amount(&slip, "ABSENCE"), Some(180_000));
    assert_eq!(slip.deduction_amount.halalas(), 180_000);
    // The Saudi has nothing unpriced.
    assert!(payslip_of(&w, run, w.saudi).await.warnings.is_empty());
    w.db.drop_database().await;
}
