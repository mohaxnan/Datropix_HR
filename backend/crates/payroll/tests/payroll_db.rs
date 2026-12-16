//! T-0121 payroll against a real PostgreSQL (TestDb): pay components + a recurring component, a
//! November run of one legal entity with attendance (absence, late), approved unpaid leave (leave
//! module), overtime and one-off entries, GOSI per regime, the exact payslip amounts, the comparison
//! with October, review → approvals (owner) → worker job → APPROVED, the WPS file, the manual lock,
//! database-level immutability, permissions and tenant isolation. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use approvals::requests::{
    ApprovalRequest, CancelInput, Decision, DecisionInput, HistoryEvent, RequestStatus,
    ResubmitInput,
};
use audit::RequestMeta;
use chrono::{DateTime, TimeZone, Utc};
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
        approvals::REQUEST_RETURNED,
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

// --- T-0185: a run returned for changes --------------------------------------------------------

const RETURN_NOTE: &str = "Add the November bonus";

/// Sends the run for approval; the owner returns it with [`RETURN_NOTE`]. The worker has not run yet.
async fn sent_and_returned(w: &World, run: Uuid) -> Uuid {
    let approval = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap()
        .approval_request_id
        .unwrap();
    let returned = owner_decides(w, approval, Decision::Return).await.unwrap();
    assert_eq!(returned.status, RequestStatus::Returned);
    approval
}

async fn owner_decides(
    w: &World,
    approval: Uuid,
    decision: Decision,
) -> Result<ApprovalRequest, kernel::AppError> {
    let engine = &w.module.attendance.approvals;
    let owner = caller(&w.owner);
    let detail = approvals::requests::get(engine, &owner, approval).await?;
    let input = DecisionInput {
        decision,
        activation: detail.request.activation,
        comment: Some(RETURN_NOTE.into()),
    };
    approvals::requests::decide(engine, &owner, &meta(), approval, &input).await
}

/// T-0191: every notice about a run names its month and legal entity, never the person who sent it.
#[tokio::test]
async fn a_notice_about_a_run_names_the_entity_and_the_month_not_the_sender() {
    let w = world().await;
    // The sender has an employee record, so he is the subject of the request.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    people::directory::seed_user_link(&mut tx, w.no_contract, w.hr.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let run = calculated_for(&w, w.other_entity, "2026-11").await;
    let approval = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap()
        .approval_request_id
        .unwrap();

    // The daily scan's reminder: the same subject; his reach still decides who is reminded.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let waiting = approvals::requests::waiting_since(
        &mut tx,
        Utc.with_ymd_and_hms(2027, 6, 1, 0, 0, 0).unwrap(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].employee_id, Some(w.no_contract));
    assert_eq!(waiting[0].about.employee_id, None);
    assert_eq!(waiting[0].about.period.as_deref(), Some("2026-11"));
    assert_eq!(waiting[0].about.legal_entity_id, Some(w.other_entity));

    owner_decides(&w, approval, Decision::Approve)
        .await
        .unwrap();
    let alerts = alerts::Alerts::new(
        w.db.app_user().clone(),
        Arc::new(kernel::SystemClock),
        Arc::new(people::directory::PeopleDirectory),
    );
    for (reader, kind) in [
        (&w.owner, alerts::NotificationKind::ApprovalWaiting),
        (&w.hr, alerts::NotificationKind::RequestApproved),
    ] {
        let page = alerts::inbox::list(
            &alerts,
            &caller(reader),
            alerts::inbox::NotificationFilter::default(),
            &PageRequest::new(Some(50), None).unwrap(),
        )
        .await
        .unwrap();
        let notice = page
            .items
            .iter()
            .find(|item| item.kind == kind && item.entity_id == approval)
            .unwrap();
        assert_eq!(notice.employee, None, "{kind:?}");
        assert_eq!(notice.params.period.as_deref(), Some("2026-11"));
        let entity = notice.legal_entity.as_ref().unwrap();
        assert_eq!(
            (entity.id, entity.name_en.as_str()),
            (w.other_entity, "Synthetic Other")
        );
    }
}

/// Return → edit → calculate → send again → approve → lock; the old approval is dead throughout.
#[tokio::test]
async fn a_returned_run_is_corrected_and_sent_again_as_a_new_request() {
    let w = world().await;
    let hr = caller(&w.hr);
    let module = &w.module;
    let engine = &module.attendance.approvals;
    let run = calculated_for(&w, w.entity, "2026-11").await;
    // Even when the company allows one open request of this type at a time.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let limited = sqlx::query(
        "UPDATE approval_request_types SET submit_limit = '{\"kind\": \"ONE_OPEN\"}' \
         WHERE tenant_id = $1 AND code = 'payroll_run'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(limited.rows_affected(), 1);
    tx.commit().await.unwrap();

    let before = payroll::runs::get(module, &hr, run).await.unwrap();
    let old = sent_and_returned(&w, run).await;
    drain(&w).await;
    assert_eq!(state(&w, run).await, (RunStatus::Calculated, false));

    // The approver's note reaches HR: the sender and anyone else who may read requests.
    for reader in [&w.hr, &w.officer] {
        let detail = approvals::requests::get(engine, &caller(reader), old)
            .await
            .unwrap();
        let last = detail.history.last().unwrap();
        assert_eq!(last.event, HistoryEvent::Return);
        assert_eq!(last.comment.as_deref(), Some(RETURN_NOTE));
        // What the approver read: the entity and the money, in halalas.
        assert_eq!(
            detail.request.facts,
            serde_json::json!({
                "month": "2026-11",
                "legal_entity_name_ar": "منشأة",
                "legal_entity_name_en": "Synthetic Main",
                "employee_count": before.employee_count,
                "gross_total": before.gross_total.halalas(),
                "deduction_total": before.deduction_total.halalas(),
                "net_total": before.net_total.halalas(),
            })
        );
    }

    // The old request is never sent again (nor with other facts) and never approved.
    let resubmit = ResubmitInput {
        facts: Some(serde_json::json!({ "net_total": 1 })),
        comment: None,
        answers: None,
    };
    let refused = approvals::requests::resubmit(engine, &hr, &meta(), old, &resubmit)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Conflict);
    assert_eq!(refused.details[0].code, "SENT_FROM_RECORD");
    assert_eq!(
        owner_decides(&w, old, Decision::Approve)
            .await
            .unwrap_err()
            .code,
        ErrorCode::Forbidden
    );

    // A corrected entry needs a fresh calculation before it can be sent.
    add_bonus(&w, run, w.saudi, 50_000).await;
    assert_review_refused(&w, run).await;
    calculate(&w, run).await;
    let sent = payroll::runs::review(module, &hr, &meta(), run)
        .await
        .unwrap();
    assert_eq!(
        sent.gross_total.halalas(),
        before.gross_total.halalas() + 50_000
    );
    let new = sent.approval_request_id.unwrap();
    assert_ne!(new, old);

    // The old request still approves nothing, and closing it leaves the new round alone.
    assert_eq!(
        owner_decides(&w, old, Decision::Approve)
            .await
            .unwrap_err()
            .code,
        ErrorCode::Forbidden
    );
    let close = CancelInput { comment: None };
    approvals::requests::cancel(engine, &hr, &meta(), old, &close)
        .await
        .unwrap();
    drain(&w).await;
    assert_eq!(state(&w, run).await, (RunStatus::Reviewed, false));
    let error = payroll::runs::lock(module, &hr, &meta(), run)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);

    let detail = approvals::requests::get(engine, &caller(&w.owner), new)
        .await
        .unwrap();
    assert_eq!(
        detail.request.facts["gross_total"],
        sent.gross_total.halalas()
    );
    owner_approves(&w, new).await;
    drain(&w).await;
    assert_eq!(state(&w, run).await, (RunStatus::Approved, false));
    lock(&w, run).await;
    assert_eq!(bonus_paid(&w, run, w.saudi).await, Some(50_000));
    let locked = payroll::runs::get(module, &hr, run).await.unwrap();
    assert_eq!(locked.net_total, sent.net_total);
    assert_eq!(locked.approval_request_id, Some(new));

    w.db.drop_database().await;
}

/// A run returned before `request.returned` existed is still REVIEWED: calculating it reopens it,
/// and an event that arrives late changes nothing. Only for a returned request, only in the company.
#[tokio::test]
async fn a_run_stuck_after_a_return_is_reopened_by_calculating_it() {
    let w = world().await;
    let hr = caller(&w.hr);
    let module = &w.module;
    let engine = &module.attendance.approvals;
    let run = calculated_for(&w, w.entity, "2026-11").await;
    let old = sent_and_returned(&w, run).await;
    // No worker yet: exactly the stuck state.
    assert_eq!(state(&w, run).await, (RunStatus::Reviewed, false));

    // Another company reaches neither the run nor its approval.
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    let stranger = caller(&stranger);
    let error = payroll::runs::calculate_run(module, &stranger, &meta(), run)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = approvals::requests::get(engine, &stranger, old)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    // Nor does someone who may only read payroll reopen it.
    let error = payroll::runs::calculate_run(module, &caller(&w.officer), &meta(), run)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    assert_eq!(state(&w, run).await, (RunStatus::Reviewed, false));

    calculate(&w, run).await;
    assert_eq!(state(&w, run).await, (RunStatus::Calculated, false));
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let reopened: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE entity_id = $1 AND action = 'payroll.run.reopen'",
    )
    .bind(run)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(reopened, 1);

    // Sent again before the old event is handled: the event belongs to the old request.
    add_bonus(&w, run, w.saudi, 50_000).await;
    calculate(&w, run).await;
    let new = payroll::runs::review(module, &hr, &meta(), run)
        .await
        .unwrap()
        .approval_request_id
        .unwrap();
    drain(&w).await;
    assert_eq!(state(&w, run).await, (RunStatus::Reviewed, false));
    // Waiting for a decision, the run stays frozen.
    let error = payroll::runs::calculate_run(module, &hr, &meta(), run)
        .await
        .unwrap_err();
    assert_eq!(error.details[0].code, "RUN_NOT_OPEN");
    owner_approves(&w, new).await;
    drain(&w).await;
    assert_eq!(state(&w, run).await, (RunStatus::Approved, false));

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
    let at = Utc.with_ymd_and_hms(2026, 11, day, hour, 0, 0).unwrap();
    punch_at(w, employee, at, direction).await;
}

async fn punch_at(w: &World, employee: Uuid, at: DateTime<Utc>, direction: &str) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source) \
         VALUES ($1, $2, $3, $4, 'MANUAL')",
    )
    .bind(*w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(at)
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

// --- T-0168: entries after the calculation, pay history, component names --------------------------

/// A run of `entity` for `month`, calculated.
async fn calculated_for(w: &World, entity: Uuid, month: &str) -> Uuid {
    let hr = caller(&w.hr);
    let run = payroll::runs::create(
        &w.module,
        &hr,
        &meta(),
        &PayrollRunInput {
            legal_entity_id: entity,
            month: month.into(),
        },
    )
    .await
    .unwrap();
    assert!(!run.needs_recalculation);
    calculate(w, run.id).await;
    run.id
}

async fn calculate(w: &World, run: Uuid) {
    let done = payroll::runs::calculate_run(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    assert!(!done.needs_recalculation, "a calculation clears the flag");
}

async fn add_bonus(w: &World, run: Uuid, employee: Uuid, amount: i64) -> Uuid {
    payroll::runs::add_entry(
        &w.module,
        &caller(&w.hr),
        &meta(),
        run,
        &entry(employee, EntryKind::Addition, "BONUS", amount, 0),
    )
    .await
    .unwrap()
    .id
}

async fn state(w: &World, run: Uuid) -> (RunStatus, bool) {
    let run = payroll::runs::get(&w.module, &caller(&w.hr), run)
        .await
        .unwrap();
    (run.status, run.needs_recalculation)
}

async fn bonus_paid(w: &World, run: Uuid, employee: Uuid) -> Option<i64> {
    let slip = payroll::payslips::get(&w.module, &caller(&w.hr), run, employee)
        .await
        .unwrap();
    amount(&slip, "BONUS")
}

fn assert_entries_changed(error: &kernel::AppError) {
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(error.details[0].field, "run");
    assert_eq!(error.details[0].code, "ENTRIES_CHANGED");
}

async fn assert_review_refused(w: &World, run: Uuid) {
    let error = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap_err();
    assert_entries_changed(&error);
    assert_eq!(state(w, run).await, (RunStatus::Calculated, true));
}

/// Sends the run for approval and lets the owner approve it; the worker applies the decision.
async fn approve(w: &World, run: Uuid) {
    let reviewed = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    owner_approves(w, reviewed.approval_request_id.unwrap()).await;
    drain(w).await;
}

async fn owner_approves(w: &World, approval: Uuid) {
    let engine = &w.module.attendance.approvals;
    let detail = approvals::requests::get(engine, &caller(&w.owner), approval)
        .await
        .unwrap();
    approvals::requests::decide(
        engine,
        &caller(&w.owner),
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
}

async fn lock(w: &World, run: Uuid) {
    let locked = payroll::runs::lock(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    assert_eq!(locked.status, RunStatus::Locked);
}

/// As the app role, in its own transaction: the SQLSTATE of a refused statement on the run.
async fn refused_state(w: &World, statement: &'static str, run: Uuid) -> Option<String> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let result = sqlx::query(statement).bind(run).execute(&mut *tx).await;
    tx.rollback().await.unwrap();
    result
        .err()
        .and_then(|e| e.as_database_error()?.code().map(|c| c.into_owned()))
}

/// The money guard: an entry added or deleted after the calculation is in no payslip, so the run
/// is not sent for approval, approved or locked until it is calculated again.
#[tokio::test]
async fn an_entry_changed_after_the_calculation_must_be_calculated_first() {
    let w = world().await;
    let run = calculated_for(&w, w.entity, "2026-11").await;

    // Added.
    let bonus = add_bonus(&w, run, w.saudi, 40_000).await;
    assert_eq!(state(&w, run).await, (RunStatus::Calculated, true));
    assert_eq!(bonus_paid(&w, run, w.saudi).await, None);
    assert_review_refused(&w, run).await;
    calculate(&w, run).await;
    assert_eq!(bonus_paid(&w, run, w.saudi).await, Some(40_000));

    // Deleted.
    payroll::runs::delete_entry(&w.module, &caller(&w.hr), &meta(), run, bonus)
        .await
        .unwrap();
    assert_eq!(state(&w, run).await, (RunStatus::Calculated, true));
    assert_review_refused(&w, run).await;

    // The database refuses the move too, whatever the code path.
    assert_eq!(
        refused_state(
            &w,
            "UPDATE payroll_runs SET status = 'REVIEWED', reviewed_at = now() WHERE id = $1",
            run
        )
        .await
        .as_deref(),
        Some("23514")
    );
    calculate(&w, run).await;
    assert_eq!(bonus_paid(&w, run, w.saudi).await, None);

    // Calculated again: it can be sent, approved and locked.
    approve(&w, run).await;
    assert_eq!(state(&w, run).await, (RunStatus::Approved, false));
    lock(&w, run).await;

    // An entry on a DRAFT run raises nothing: the first calculation reads it.
    let december = payroll::runs::create(
        &w.module,
        &caller(&w.hr),
        &meta(),
        &PayrollRunInput {
            legal_entity_id: w.entity,
            month: "2026-12".into(),
        },
    )
    .await
    .unwrap();
    add_bonus(&w, december.id, w.saudi, 1_000).await;
    assert_eq!(state(&w, december.id).await, (RunStatus::Draft, false));
    w.db.drop_database().await;
}

/// Two requests at the same moment, in both orders. Every one of them takes the run `FOR UPDATE`
/// first; the test holds that lock until both wait, so the first one that came commits first.
#[tokio::test]
async fn overlapping_changes_never_leave_an_unpaid_entry_behind() {
    let w = world().await;
    let hr = caller(&w.hr);
    let meta = meta();
    let module = &w.module;
    let moment = std::time::Duration::from_millis(500);
    let hold = async |run: Uuid| {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        sqlx::query("SELECT id FROM payroll_runs WHERE id = $1 FOR UPDATE")
            .bind(run)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx
    };
    let bonus = entry(w.saudi, EntryKind::Addition, "BONUS", 40_000, 0);

    // The entry first, then the review: refused.
    let run = calculated_for(&w, w.entity, "2026-11").await;
    let held = hold(run).await;
    let mut adding = Box::pin(payroll::runs::add_entry(module, &hr, &meta, run, &bonus));
    assert!(tokio::time::timeout(moment, &mut adding).await.is_err());
    let mut sending = Box::pin(payroll::runs::review(module, &hr, &meta, run));
    assert!(tokio::time::timeout(moment, &mut sending).await.is_err());
    held.rollback().await.unwrap();
    let (added, sent) = tokio::join!(adding, sending);
    let added = added.unwrap();
    assert_entries_changed(&sent.unwrap_err());
    assert_eq!(state(&w, run).await, (RunStatus::Calculated, true));

    // The deletion first, then the calculation: the calculation reads the list without it.
    calculate(&w, run).await;
    let held = hold(run).await;
    let mut deleting = Box::pin(payroll::runs::delete_entry(
        module, &hr, &meta, run, added.id,
    ));
    assert!(tokio::time::timeout(moment, &mut deleting).await.is_err());
    let mut calculating = Box::pin(payroll::runs::calculate_run(module, &hr, &meta, run));
    assert!(
        tokio::time::timeout(moment, &mut calculating)
            .await
            .is_err()
    );
    held.rollback().await.unwrap();
    let (deleted, calculated_again) = tokio::join!(deleting, calculating);
    deleted.unwrap();
    assert!(!calculated_again.unwrap().needs_recalculation);
    assert_eq!(bonus_paid(&w, run, w.saudi).await, None);

    // The calculation first, then the entry: the entry is in no payslip and the run says so.
    let held = hold(run).await;
    let mut calculating = Box::pin(payroll::runs::calculate_run(module, &hr, &meta, run));
    assert!(
        tokio::time::timeout(moment, &mut calculating)
            .await
            .is_err()
    );
    let mut adding = Box::pin(payroll::runs::add_entry(module, &hr, &meta, run, &bonus));
    assert!(tokio::time::timeout(moment, &mut adding).await.is_err());
    held.rollback().await.unwrap();
    let (calculated_again, added) = tokio::join!(calculating, adding);
    calculated_again.unwrap();
    added.unwrap();
    assert_eq!(bonus_paid(&w, run, w.saudi).await, None);
    assert_review_refused(&w, run).await;

    // The review first, then the entry: the run is frozen, the entry is refused.
    calculate(&w, run).await;
    let held = hold(run).await;
    let mut sending = Box::pin(payroll::runs::review(module, &hr, &meta, run));
    assert!(tokio::time::timeout(moment, &mut sending).await.is_err());
    let mut adding = Box::pin(payroll::runs::add_entry(module, &hr, &meta, run, &bonus));
    assert!(tokio::time::timeout(moment, &mut adding).await.is_err());
    held.rollback().await.unwrap();
    let (sent, added) = tokio::join!(sending, adding);
    assert_eq!(sent.unwrap().status, RunStatus::Reviewed);
    assert_eq!(added.unwrap_err().details[0].code, "RUN_NOT_OPEN");
    assert_eq!(bonus_paid(&w, run, w.saudi).await, Some(40_000));
    w.db.drop_database().await;
}

/// A run sent or approved before migration 0037 can carry the flag while it is frozen: neither the
/// approval decision nor the lock lets it through; both send it back to CALCULATED.
#[tokio::test]
async fn a_frozen_run_that_needs_a_calculation_is_sent_back() {
    let w = world().await;
    let hr = caller(&w.hr);
    let run = calculated_for(&w, w.entity, "2026-11").await;
    let mark = async || {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        sqlx::query("UPDATE payroll_runs SET needs_recalculation = true WHERE id = $1")
            .bind(run)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    };

    let reviewed = payroll::runs::review(&w.module, &hr, &meta(), run)
        .await
        .unwrap();
    mark().await;
    owner_approves(&w, reviewed.approval_request_id.unwrap()).await;
    drain(&w).await;
    assert_review_refused(&w, run).await;

    calculate(&w, run).await;
    approve(&w, run).await;
    mark().await;
    assert_eq!(
        refused_state(
            &w,
            "UPDATE payroll_runs SET status = 'LOCKED', locked_at = now() WHERE id = $1",
            run
        )
        .await
        .as_deref(),
        Some("23514")
    );
    let error = payroll::runs::lock(&w.module, &hr, &meta(), run)
        .await
        .unwrap_err();
    assert_entries_changed(&error);
    assert_review_refused(&w, run).await;

    calculate(&w, run).await;
    approve(&w, run).await;
    lock(&w, run).await;
    w.db.drop_database().await;
}

/// Migration 0037 marks the runs whose payslips may be out of date, across tenants, and touches
/// no other run.
#[tokio::test]
async fn the_migration_marks_the_runs_that_may_be_out_of_date() {
    let db = TestDb::create_empty().await;
    let migrator = db.migrator();
    db::migrations::MIGRATOR.run_to(36, migrator).await.unwrap();
    let mut expected = Vec::new();
    for _ in 0..2 {
        let t = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO tenants (id, name_ar, name_en) VALUES ($1, 'شركة', 'Synthetic Co')",
        )
        .bind(t)
        .execute(migrator)
        .await
        .unwrap();
        let mut tx = migrator.begin().await.unwrap();
        sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
            .bind(t.to_string())
            .execute(&mut *tx)
            .await
            .unwrap();
        let entity: Uuid = sqlx::query_scalar(
            "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'E') RETURNING id",
        )
        .bind(t)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let employee: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) VALUES \
             ($1, 'OLD1', 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $2) \
             RETURNING id",
        )
        .bind(t)
        .bind(entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        // (final status, the entry is newer than the calculation, marked)
        for (month, (status, late_entry, marked)) in [
            ("DRAFT", true, false),
            ("CALCULATED", false, true),
            ("CALCULATED", true, true),
            ("REVIEWED", false, false),
            ("REVIEWED", true, true),
            ("APPROVED", false, false),
            ("APPROVED", true, true),
            ("LOCKED", true, false),
        ]
        .into_iter()
        .enumerate()
        {
            let run: Uuid = sqlx::query_scalar(
                "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
                 VALUES ($1, $2, make_date(2026, $3, 1), make_date(2026, $3, 28)) RETURNING id",
            )
            .bind(t)
            .bind(entity)
            .bind(i32::try_from(month).unwrap() + 1)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO payroll_run_entries (tenant_id, run_id, employee_id, kind, code, amount, created_at) \
                 VALUES ($1, $2, $3, 'ADDITION', 'BONUS', 1000, \
                         TIMESTAMPTZ '2026-12-01 10:00:00+00' + make_interval(hours => $4))",
            )
            .bind(t)
            .bind(run)
            .bind(employee)
            .bind(if late_entry { 1i32 } else { -1 })
            .execute(&mut *tx)
            .await
            .unwrap();
            let path = ["DRAFT", "CALCULATED", "REVIEWED", "APPROVED", "LOCKED"];
            let steps = path.iter().position(|s| *s == status).unwrap();
            for step in &path[1..=steps] {
                sqlx::query(
                    "UPDATE payroll_runs SET status = $2, calculated_at = TIMESTAMPTZ '2026-12-01 10:00:00+00', \
                     locked_at = CASE WHEN $2 = 'LOCKED' THEN now() END WHERE id = $1",
                )
                .bind(run)
                .bind(*step)
                .execute(&mut *tx)
                .await
                .unwrap();
            }
            expected.push((t, run, status, marked));
        }
        tx.commit().await.unwrap();
    }

    db::migrations::MIGRATOR.run(migrator).await.unwrap();

    for (t, run, status, marked) in expected {
        let tenant = TenantContext {
            tenant_id: kernel::TenantId::from_uuid(t),
        };
        let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
        let now: (String, bool) =
            sqlx::query_as("SELECT status, needs_recalculation FROM payroll_runs WHERE id = $1")
                .bind(run)
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        tx.rollback().await.unwrap();
        assert_eq!(now, (status.to_owned(), marked));
    }
    db.drop_database().await;
}

/// The pay history: this employee's months only, every status listed, LOCKED months counted.
#[tokio::test]
async fn pay_history_lists_the_months_and_counts_the_locked_ones() {
    let w = world().await;
    let module = &w.module;
    let hr = caller(&w.hr);
    let history = async |employee: Uuid, year: Option<i32>| {
        payroll::history::pay_history(module, &hr, employee, year).await
    };

    // Nobody has a payslip yet: this year (Saudi time), nothing in it.
    let empty = history(w.saudi, None).await.unwrap();
    assert_eq!(empty.year, 2026);
    assert!(empty.years.is_empty() && empty.months.is_empty());
    assert_eq!(empty.locked_totals.months, 0);
    assert_eq!(empty.locked_totals.net_amount.halalas(), 0);

    // December 2025 and October 2026 locked, November calculated with an entry after it, and a
    // draft December with an entry only.
    let last_year = calculated_for(&w, w.entity, "2025-12").await;
    approve(&w, last_year).await;
    lock(&w, last_year).await;
    let october = calculated_for(&w, w.entity, "2026-10").await;
    add_bonus(&w, october, w.saudi, 70_000).await;
    add_bonus(&w, october, w.no_contract, 1_000).await;
    calculate(&w, october).await;
    approve(&w, october).await;
    lock(&w, october).await;
    let november = calculated_for(&w, w.entity, "2026-11").await;
    let first = add_bonus(&w, november, w.saudi, 5_000).await;
    let second = add_bonus(&w, november, w.saudi, 6_000).await;
    let december = payroll::runs::create(
        module,
        &hr,
        &meta(),
        &PayrollRunInput {
            legal_entity_id: w.entity,
            month: "2026-12".into(),
        },
    )
    .await
    .unwrap()
    .id;
    add_bonus(&w, december, w.saudi, 7_000).await;

    let year = history(w.saudi, None).await.unwrap();
    assert_eq!((year.year, year.years.clone()), (2026, vec![2026, 2025]));
    let listed: Vec<(&str, RunStatus, bool, bool)> = year
        .months
        .iter()
        .map(|m| {
            (
                m.month.as_str(),
                m.status,
                m.needs_recalculation,
                m.payslip.is_some(),
            )
        })
        .collect();
    assert_eq!(
        listed,
        [
            ("2026-12", RunStatus::Draft, false, false),
            ("2026-11", RunStatus::Calculated, true, true),
            ("2026-10", RunStatus::Locked, false, true),
        ]
    );
    // His entries only, oldest first.
    let ids: Vec<Uuid> = year.months[1].entries.iter().map(|e| e.id).collect();
    assert_eq!(ids, [first, second]);
    assert_eq!(year.months[2].entries.len(), 1);
    assert!(
        year.months
            .iter()
            .flat_map(|m| &m.entries)
            .all(|e| e.employee_id == w.saudi)
    );
    assert!(year.months[2].locked_at.is_some() && year.months[1].locked_at.is_none());
    // The locked month is the stored payslip, to the halala; November is not counted.
    let slip = payroll::payslips::get(module, &hr, october, w.saudi)
        .await
        .unwrap();
    let shown = year.months[2].payslip.as_ref().unwrap();
    assert_eq!(shown.payslip_id, slip.id);
    assert_eq!(
        (
            shown.gross_amount,
            shown.deduction_amount,
            shown.net_amount,
            &shown.warnings
        ),
        (
            slip.gross_amount,
            slip.deduction_amount,
            slip.net_amount,
            &slip.warnings
        )
    );
    let totals = &year.locked_totals;
    assert_eq!(totals.months, 1);
    assert_eq!(
        (
            totals.gross_amount,
            totals.deduction_amount,
            totals.net_amount
        ),
        (slip.gross_amount, slip.deduction_amount, slip.net_amount)
    );

    // Another year, a year without data, a bad year.
    let before = history(w.saudi, Some(2025)).await.unwrap();
    assert_eq!(before.months.len(), 1);
    assert_eq!(before.locked_totals.months, 1);
    let nothing = history(w.saudi, Some(2024)).await.unwrap();
    assert_eq!(
        (nothing.year, nothing.years),
        (2024, vec![2026, 2025]),
        "the years with data are still offered"
    );
    assert!(nothing.months.is_empty());
    let error = history(w.saudi, Some(1999)).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);

    // He moved to the other legal entity and left: both entities of the year, history kept.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE employees SET legal_entity_id = $2, end_date = DATE '2026-12-05', status = 'INACTIVE' \
         WHERE id = $1",
    )
    .bind(w.saudi)
    .bind(w.other_entity)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let elsewhere = calculated_for(&w, w.other_entity, "2026-12").await;
    let moved = history(w.saudi, None).await.unwrap();
    assert_eq!(moved.months.len(), 4);
    let of_december: Vec<(Uuid, Uuid)> = moved
        .months
        .iter()
        .filter(|m| m.month == "2026-12")
        .map(|m| (m.run_id, m.legal_entity_id))
        .collect();
    assert_eq!(of_december.len(), 2);
    assert!(of_december.contains(&(december, w.entity)));
    assert!(of_december.contains(&(elsewhere, w.other_entity)));
    assert_eq!(moved.locked_totals.months, 1);

    // Permission, unknown employee, another company.
    let error = payroll::history::pay_history(module, &caller(&w.staff), w.saudi, None)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let error = history(Uuid::now_v7(), None).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    let error = payroll::history::pay_history(module, &caller(&stranger), w.saudi, None)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    w.db.drop_database().await;
}

/// One payslip carries the company's names of its component codes; the list does not. A report
/// gets one name per code: the newest one.
#[tokio::test]
async fn component_names_come_with_one_payslip_and_for_a_report() {
    let w = world().await;
    let module = &w.module;
    let hr = caller(&w.hr);
    for (employee, code, name_ar, name_en, from) in [
        (w.saudi, "PHONE", "بدل الجوال", "Mobile allowance", 2025),
        (w.expat, "PHONE", "بدل الهاتف", "Phone allowance", 2026),
        (w.saudi, "FOOD", "بدل طعام", "Food allowance", 2030),
    ] {
        payroll::components::create(
            module,
            &hr,
            &meta(),
            employee,
            &PayComponentInput {
                code: code.into(),
                name_ar: name_ar.into(),
                name_en: name_en.into(),
                amount: Money::from_halalas(10_000),
                effective_from: CivilDate::from_ymd(from, 1, 1).unwrap(),
                effective_to: None,
            },
        )
        .await
        .unwrap();
    }
    let run = calculated_for(&w, w.entity, "2026-11").await;
    let slip = payroll::payslips::get(module, &hr, run, w.saudi)
        .await
        .unwrap();
    // Only the codes of this payslip (FOOD starts in 2030), under this employee's own name.
    assert_eq!(
        slip.component_names
            .iter()
            .map(|n| (n.code.as_str(), n.name_ar.as_str(), n.name_en.as_str()))
            .collect::<Vec<_>>(),
        [("PHONE", "بدل الجوال", "Mobile allowance")]
    );
    let page = payroll::payslips::list(module, &hr, run, &PageRequest::new(None, None).unwrap())
        .await
        .unwrap();
    assert!(page.items.iter().all(|p| p.component_names.is_empty()));

    let codes = ["PHONE", "BASIC", "BONUS", "OLD_CODE"].map(str::to_owned);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let labels = payroll::reporting::component_labels(&mut tx, &codes)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    let names = |code: &str| {
        let label = &labels[code];
        (label.name_ar.as_str(), label.name_en.as_str())
    };
    assert_eq!(names("PHONE"), ("بدل الهاتف", "Phone allowance"));
    assert_eq!(names("BASIC"), ("الراتب الأساسي", "Basic salary"));
    assert_eq!(names("BONUS"), ("مكافأة", "Bonus"));
    assert_eq!(names("OLD_CODE"), ("OLD CODE", "OLD CODE"));
    w.db.drop_database().await;
}

// --- T-0182: a month without any punch ------------------------------------------------------------

const NO_ATTENDANCE: &str = "NO_ATTENDANCE_RECORDED";

/// Nobody in the run punched in October (the Saudi's punches are all in November): attendance takes
/// nothing from the salary, and every payslip with pay says so.
#[tokio::test]
async fn a_month_without_any_punch_pays_the_full_salary() {
    let w = world().await;
    let run = calculated(&w, "2026-10").await;
    payroll::runs::add_entry(
        &w.module,
        &caller(&w.hr),
        &meta(),
        run,
        &entry(w.saudi, EntryKind::Deduction, "ADVANCE", 20_000, 0),
    )
    .await
    .unwrap();
    recalculate(&w, run).await;

    let slip = payslip_of(&w, run, w.saudi).await;
    assert_eq!(amount(&slip, "ABSENCE"), None);
    assert_eq!(amount(&slip, "LATE"), None);
    assert_eq!(slip.facts.absent_days, 0);
    assert_eq!(slip.facts.attendance_computed_to, None);
    // 1 300 000 less GOSI 121 875 and the entry.
    assert_eq!(slip.net_amount.halalas(), 1_158_125);
    assert_eq!(slip.warnings, vec![NO_ATTENDANCE.to_owned()]);
    // No contract, no pay: attendance could not have changed anything.
    let unpaid = payslip_of(&w, run, w.no_contract).await;
    assert_eq!(unpaid.warnings, vec!["NO_CONTRACT".to_owned()]);
    let run = payroll::runs::get(&w.module, &caller(&w.hr), run)
        .await
        .unwrap();
    assert_eq!(run.warning_count, 2);

    // A running month without a punch carries both warnings.
    let december = calculated(&w, "2026-12").await;
    let slip = payslip_of(&w, december, w.saudi).await;
    assert_eq!(amount(&slip, "ABSENCE"), None);
    assert_eq!(
        slip.warnings,
        vec!["ATTENDANCE_PARTIAL".to_owned(), NO_ATTENDANCE.to_owned()]
    );
    w.db.drop_database().await;
}

/// One punch by anyone in the run, on a Saudi day of the month, and attendance counts as before.
#[tokio::test]
async fn one_punch_in_the_month_brings_attendance_back() {
    let w = world().await;
    // 30 September 23:30 in Riyadh: still September.
    let before = Utc.with_ymd_and_hms(2026, 9, 30, 20, 30, 0).unwrap();
    punch_at(&w, w.no_contract, before, "IN").await;
    let run = calculated(&w, "2026-10").await;
    let slip = payslip_of(&w, run, w.saudi).await;
    assert_eq!(slip.warnings, vec![NO_ATTENDANCE.to_owned()]);

    // 1 October 00:30 in Riyadh (30 September in UTC), by somebody else in the run.
    let inside = Utc.with_ymd_and_hms(2026, 9, 30, 21, 30, 0).unwrap();
    punch_at(&w, w.no_contract, inside, "IN").await;
    recalculate(&w, run).await;
    let slip = payslip_of(&w, run, w.saudi).await;
    // The 21 work days of October, Sunday to Thursday: 1 300 000 / 30 × 21.
    assert_eq!(slip.facts.absent_days, 21);
    assert_eq!(amount(&slip, "ABSENCE"), Some(910_000));
    assert_eq!(slip.net_amount.halalas(), 268_125);
    assert!(slip.warnings.is_empty());
    w.db.drop_database().await;
}

/// Leave is not attendance: unpaid leave and sick days below full pay are deducted all the same.
#[tokio::test]
async fn leave_is_still_deducted_in_a_month_without_punches() {
    let w = world().await;
    // 80 earlier sick days: 27–31 October fall in the 75 % tier.
    approved_leave(&w, w.saudi, "sick", "2026-01-01", "2026-03-21").await;
    approved_leave(&w, w.saudi, "sick", "2026-10-27", "2026-10-31").await;
    approved_leave(&w, w.saudi, "unpaid", "2026-10-06", "2026-10-07").await;
    let run = calculated(&w, "2026-10").await;
    let slip = payslip_of(&w, run, w.saudi).await;
    assert_eq!(sick_lines(&slip), vec![(Some(5), Some(2_500), 54_167)]);
    assert_eq!(slip.facts.unpaid_leave_days, 2);
    assert_eq!(amount(&slip, "UNPAID_LEAVE"), Some(86_667));
    assert_eq!(amount(&slip, "ABSENCE"), None);
    // 1 300 000 − 121 875 (GOSI) − 54 167 − 86 667.
    assert_eq!(slip.net_amount.halalas(), 1_037_291);
    assert_eq!(slip.warnings, vec![NO_ATTENDANCE.to_owned()]);
    w.db.drop_database().await;
}

/// The rule looks at the employees of the run: a legal entity that records attendance does not
/// switch it off for one that does not.
#[tokio::test]
async fn each_legal_entity_is_judged_by_its_own_punches() {
    let w = world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let elsewhere: Uuid =
        sqlx::query_scalar("SELECT id FROM employees WHERE employee_code = 'OTH01'")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    drop(tx);
    let other = calculated_for(&w, w.other_entity, "2026-11").await;
    let slip = payslip_of(&w, other, elsewhere).await;
    assert_eq!(amount(&slip, "ABSENCE"), None);
    // 900 000 less 9.75 %.
    assert_eq!(slip.net_amount.halalas(), 812_250);
    assert_eq!(slip.warnings, vec![NO_ATTENDANCE.to_owned()]);

    let main = calculated_for(&w, w.entity, "2026-11").await;
    let slip = payslip_of(&w, main, w.saudi).await;
    assert_eq!(slip.facts.absent_days, 1);
    assert_eq!(amount(&slip, "ABSENCE"), Some(43_333));
    assert!(slip.warnings.is_empty());
    w.db.drop_database().await;
}

/// Punches of another company never count.
#[tokio::test]
async fn another_companys_punches_do_not_count() {
    let w = world().await;
    let stranger = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let t = *stranger.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&stranger).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Stranger') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let employee: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, 'SAU01', 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $2) \
         RETURNING id",
    )
    .bind(t)
    .bind(entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source) \
         VALUES ($1, $2, TIMESTAMPTZ '2026-10-06 05:00:00+00', 'IN', 'MANUAL')",
    )
    .bind(t)
    .bind(employee)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let run = calculated(&w, "2026-10").await;
    let slip = payslip_of(&w, run, w.saudi).await;
    assert_eq!(slip.warnings, vec![NO_ATTENDANCE.to_owned()]);
    assert_eq!(amount(&slip, "ABSENCE"), None);
    w.db.drop_database().await;
}
