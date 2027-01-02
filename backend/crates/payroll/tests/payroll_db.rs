//! T-0121 payroll against a real PostgreSQL (TestDb): pay components + a recurring component, a
//! November run of one legal entity with attendance (absence, late), approved unpaid leave (leave
//! module), overtime and one-off entries, GOSI per regime, the exact payslip amounts, the comparison
//! with October, review → approvals (owner) → worker job → APPROVED, the manual lock, the WPS file,
//! database-level immutability, permissions and tenant isolation. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, HashSet};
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
use payroll::calc::LineKind;
use payroll::company_names::{
    CompanyEntryName, CompanyEntryNamePatch, DeductionBasis, EntryLegalWarning, LegalGap,
};
use payroll::components::PayComponentInput;
use payroll::entry_names::EntryNameList;
use payroll::mudad::{MudadFindingCode, MudadLevel};
use payroll::name_join::{EntryNameJoinInput, EntryNameJoinPreview, EntryNamesJoined};
use payroll::payslips::PaymentDestination;
use payroll::payslips::{ComparisonChange, Payslip, PayslipSourceKind};
use payroll::runs::{
    EntryKind, PayrollRunInput, Recalculation, RunEntry, RunEntryInput, RunEntryUpdate, RunStatus,
};
use payroll::work_days::UnpaidReason;
use payroll::wps::{SkipReason, WageType, WpsFileInput, WpsHeaderGap};
use secrets::{ColumnRef, FieldRef, Keyring, LocalKek};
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
    // Late minutes are deducted at the minute wage (company setting); attendance is read live, as before
    // the confirmed sheet (its own tests: sheet_pay_db.rs, T-0149).
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) \
         VALUES ($1, 'payroll.late_deduction', 'string', '\"MINUTE_RATE\"'), \
                ($1, 'payroll.attendance_source', 'string', '\"LIVE\"')",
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
        days: None,
        employee_id,
        kind,
        code: Some(code.to_owned()),
        name_ar: None,
        name_en: None,
        amount: (amount > 0).then(|| Money::from_halalas(amount)),
        overtime_minutes: (minutes > 0).then_some(minutes),
        note: Some("synthetic".to_owned()),
        idempotency_key: None,
        consent_on: None,
        reason: None,
        payment_way: None,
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
            code: Some("TRANSPORT".into()),
            name_ar: "بدل نقل".into(),
            name_en: Some("Transport".into()),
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
    let october = create_run(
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
    let run = create_run(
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
    let duplicate = create_run(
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
    payroll::runs::delete_entry(module, &hr, &meta(), run.id, removed.id, removed.version)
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

    // The bank file needs a locked run.
    let everyone = WpsFileInput::default();
    let error = payroll::wps::export(module, &hr, &meta(), run.id, &everyone)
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

    // The bank file waits for the lock (T-0150).
    let error = payroll::wps::export(module, &hr, &meta(), run.id, &everyone)
        .await
        .unwrap_err();
    assert_eq!(error.details[0].code, "RUN_NOT_LOCKED");

    // The manual lock; a locked run never changes again.
    let locked = payroll::runs::lock(module, &hr, &meta(), run.id)
        .await
        .unwrap();
    assert_eq!(locked.status, RunStatus::Locked);

    // q788-2: the establishment's payroll IBAN, sealed, fills `[BANK-ACC]` (reads show only its last 4).
    let entity = tenancy::legal_entities::set_payroll_iban(
        w.db.app_user(),
        &hr,
        module.keyring.as_deref(),
        &meta(),
        w.entity,
        &tenancy::legal_entities::PayrollIbanInput {
            payroll_iban: Some("SA44 2000 0001 2345 6789 1234".to_owned()),
        },
    )
    .await
    .unwrap();
    assert_eq!(entity.payroll_iban_last4.as_deref(), Some("1234"));

    // The Saudi WPS file (T-0244 S9): the Saudi is paid, the expat has no IBAN, no-contract has no pay.
    let file = payroll::wps::export(module, &hr, &meta(), run.id, &everyone)
        .await
        .unwrap();
    assert_eq!(file.record_count, 1);
    assert_eq!(file.total_amount.halalas(), 1_093_375);
    assert_eq!(file.file_reference.len(), 16);
    assert_eq!(
        file.file_name,
        format!("WPS_1-12345_2026-11_{}.txt", file.file_reference)
    );
    assert_eq!(file.content_type, "text/plain");
    assert_eq!(file.header_gaps, [WpsHeaderGap::BankEstablishmentId]);
    let lines: Vec<&str> = file.content.split("\r\n").collect();
    assert_eq!(lines.len(), 5);
    assert!(lines[0].starts_with("[DEST-ID]\t[ESTB-ID]\t[BANK-ACC]"));
    assert_eq!(
        lines[1],
        format!(
            "RJHISARI\t\tSA4420000001234567891234\tSAR\t20261211\t10933.75\t\t{}\t\t1-12345",
            file.file_reference
        )
    );
    assert!(lines[2].starts_with("[32B-AMT]\t[59-ACC]"));
    let row: Vec<&str> = lines[3].split('\t').collect();
    assert_eq!(row.len(), 14);
    assert_eq!(
        (row[0], row[1], row[3], row[4], row[10]),
        (
            "10933.75",
            "SA0380000000608010167519",
            "",
            "Salary 2026-11",
            "1000000001"
        )
    );
    // Basic + housing + other earnings − deductions = net, to the halala.
    let halalas = |text: &str| -> i64 {
        let (whole, part) = text.split_once('.').unwrap();
        whole.parse::<i64>().unwrap() * 100 + part.parse::<i64>().unwrap()
    };
    assert_eq!(
        halalas(row[6]) + halalas(row[7]) + halalas(row[8]) - halalas(row[9]),
        1_093_375
    );
    // The same file asked again keeps its reference (a second upload is refused by the bank); another value date
    // gives a new one.
    let again = payroll::wps::export(module, &hr, &meta(), run.id, &everyone)
        .await
        .unwrap();
    assert_eq!(again.file_reference, file.file_reference);
    let later = WpsFileInput {
        value_date: CivilDate::from_ymd(2026, 12, 20),
        ..WpsFileInput::default()
    };
    let later = payroll::wps::export(module, &hr, &meta(), run.id, &later)
        .await
        .unwrap();
    assert_ne!(later.file_reference, file.file_reference);
    let past = WpsFileInput {
        value_date: CivilDate::from_ymd(2026, 12, 10),
        ..WpsFileInput::default()
    };
    let error = payroll::wps::export(module, &hr, &meta(), run.id, &past)
        .await
        .unwrap_err();
    assert_eq!(error.details[0].field, "value_date");
    // A settlements file carries no basic wage; the net stays.
    let settlements = WpsFileInput {
        wage_type: Some(WageType::Settlements),
        ..WpsFileInput::default()
    };
    let settled = payroll::wps::export(module, &hr, &meta(), run.id, &settlements)
        .await
        .unwrap();
    let settled_row: Vec<&str> = settled
        .content
        .split("\r\n")
        .nth(3)
        .unwrap()
        .split('\t')
        .collect();
    assert_eq!((settled_row[0], settled_row[6]), ("10933.75", "0.00"));
    let skipped: Vec<(Uuid, SkipReason)> = file
        .skipped
        .iter()
        .map(|s| (s.employee_id, s.reason))
        .collect();
    assert!(skipped.contains(&(w.expat, SkipReason::NoIban)));
    assert!(skipped.contains(&(w.no_contract, SkipReason::NetNotPositive)));

    // T-0244 S8 / S9: the expat is paid in cash, the Saudi's GOSI wage is far below his basic wage.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET salary_destination = 'CASH' WHERE id = $1")
        .bind(w.expat)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE employees SET gosi_registered_basic = 700000, gosi_registered_housing = 0, gosi_registered_wage = 700000, \
         gosi_registered_wage_on = '2026-01-01' WHERE id = $1",
    )
    .bind(w.saudi)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let file = payroll::wps::export(module, &hr, &meta(), run.id, &everyone)
        .await
        .unwrap();
    let cash: Vec<SkipReason> = file
        .skipped
        .iter()
        .filter(|s| s.employee_id == w.expat)
        .map(|s| s.reason)
        .collect();
    assert_eq!(cash, [SkipReason::Cash]);
    let check = payroll::mudad::check(module, &hr, run.id, WageType::Wages)
        .await
        .unwrap();
    assert_eq!(check.people_in_file, 1);
    let found: Vec<(Uuid, MudadFindingCode, Option<SkipReason>)> = check
        .findings
        .iter()
        .map(|f| (f.employee_id, f.code, f.skip_reason))
        .collect();
    assert!(found.contains(&(w.expat, MudadFindingCode::NotInFile, Some(SkipReason::Cash))));
    // d788-3: the test company has no recorded cash exemption, so his cash pay is an error.
    assert!(found.contains(&(w.expat, MudadFindingCode::CashNotExempt, None)));
    assert!(found.contains(&(
        w.no_contract,
        MudadFindingCode::NotInFile,
        Some(SkipReason::NetNotPositive)
    )));
    let above = check
        .findings
        .iter()
        .find(|f| f.employee_id == w.saudi && f.code == MudadFindingCode::BasicAboveGosiWage)
        .unwrap();
    assert_eq!(above.limit, Some(Money::from_halalas(840_000)));
    assert_eq!(above.level, MudadLevel::Violation);
    assert!(
        check
            .counts
            .iter()
            .any(|c| c.code == MudadFindingCode::NotInFile && c.people == 2)
    );
    // The summary reads the same destinations: one bank account, one cash, one without pay or account.
    let summary = payroll::summary::summary(module, &hr, run.id, &Default::default())
        .await
        .unwrap();
    let people_of = |to: PaymentDestination| {
        summary
            .by_salary_destination
            .iter()
            .find(|g| g.destination == to)
            .map(|g| g.people)
    };
    assert_eq!(people_of(PaymentDestination::BankAccountKsa), Some(1));
    assert_eq!(people_of(PaymentDestination::Cash), Some(1));
    assert_eq!(
        summary
            .by_salary_destination
            .iter()
            .map(|g| g.people)
            .sum::<i64>(),
        summary.counts.included
    );
    assert_eq!(
        summary
            .by_employment_kind
            .iter()
            .map(|g| g.people)
            .sum::<i64>(),
        summary.counts.included
    );
    // Only someone with the payroll right reads the pre-check.
    let error = payroll::mudad::check(module, &caller(&w.staff), run.id, WageType::Wages)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);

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
    // November is written behind October, which stays open for the comparison (T-0244 S5); October was created by
    // the service, so the create audit is checked there.
    let october_actions: Vec<String> =
        sqlx::query_scalar("SELECT action FROM audit_events WHERE entity_id = $1")
            .bind(october.id)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    tx.rollback().await.unwrap();
    assert!(
        october_actions.iter().any(|a| a == "payroll.run.create"),
        "missing audit payroll.run.create: {october_actions:?}"
    );
    for action in [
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
    let run = create_run(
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
    let error = create_run(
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
                // T-0288 S2c: one of the three is paid nothing, so the others have the whole net.
                "left_out_people": 1,
                "paid_net_total": before.net_total.halalas(),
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
    let run = create_run(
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
    let run = create_run(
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

    // Deleted (never changed: still its first version).
    payroll::runs::delete_entry(&w.module, &caller(&w.hr), &meta(), run, bonus, 1)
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
    let december = create_run(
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
        module,
        &hr,
        &meta,
        run,
        added.id,
        added.version,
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
    let december = create_run(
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

/// T-0226: HR types a name and an amount. The same name is the same allowance for everybody, another
/// name is another one, and without an English name the Arabic one stands in for it.
#[tokio::test]
async fn an_allowance_needs_no_code_and_no_english_name() {
    let w = world().await;
    let add = async |employee: Uuid, name_ar: &str, name_en: Option<&str>| {
        payroll::components::create(
            &w.module,
            &caller(&w.hr),
            &meta(),
            employee,
            &PayComponentInput {
                code: None,
                name_ar: name_ar.into(),
                name_en: name_en.map(str::to_owned),
                amount: Money::from_halalas(10_000),
                effective_from: CivilDate::from_ymd(2026, 1, 1).unwrap(),
                effective_to: None,
            },
        )
        .await
        .unwrap()
    };
    let tools = add(w.saudi, "بدل عدة", None).await;
    assert_eq!(tools.name_en, "بدل عدة");
    let phone = add(w.saudi, "بدل الجوال", Some("Phone allowance")).await;
    assert_ne!(phone.code, tools.code);
    let same = add(w.expat, "بدل  الجوال", Some("  ")).await;
    assert_eq!(
        (same.code.as_str(), same.name_en.as_str()),
        (phone.code.as_str(), "Phone allowance")
    );
    // Two people at the same moment: two names, two codes.
    let (first, second) = tokio::join!(
        add(w.saudi, "بدل سكن إضافي", None),
        add(w.expat, "بدل ملابس", None)
    );
    assert_ne!(first.code, second.code);

    // The calculation takes it like any other fixed part of the pay: whole for a whole month, and by the
    // days of the employment for the expat, who was hired on 16 November (15 of 30 days), as his basic.
    let run = calculated_for(&w, w.entity, "2026-11").await;
    let whole = payslip_of(&w, run, w.saudi).await;
    assert_eq!(
        (whole.employed_days, amount(&whole, &phone.code)),
        (30, Some(10_000))
    );
    let half = payslip_of(&w, run, w.expat).await;
    assert_eq!(
        (
            half.employed_days,
            amount(&half, "BASIC"),
            amount(&half, &phone.code)
        ),
        (15, Some(300_000), Some(5_000))
    );
    w.db.drop_database().await;
}

/// One payslip carries the company's names of its component codes; the list does not. A report
/// gets one name per code: the one of the company's list (T-0280 S2), also when it was typed in another spelling for
/// somebody else.
#[tokio::test]
async fn component_names_come_with_one_payslip_and_for_a_report() {
    let w = world().await;
    let module = &w.module;
    let hr = caller(&w.hr);
    // Two allowances with codes typed by hand in an older release.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for (code, name_ar, name_en) in [
        ("PHONE", "بدل الجوال", "Mobile allowance"),
        ("FOOD", "بدل طعام", "Food allowance"),
    ] {
        sqlx::query(
            "INSERT INTO payroll_allowances (tenant_id, code, name_ar, name_en) VALUES ($1, $2, $3, $4)",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(code)
        .bind(name_ar)
        .bind(name_en)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    for (employee, code, name_ar, name_en, from) in [
        (w.saudi, "PHONE", "بدل الجوال", "Mobile allowance", 2025),
        (w.expat, "PHONE", "بدل جوال", "Phone allowance", 2026),
        (w.saudi, "FOOD", "بدل طعام", "Food allowance", 2030),
    ] {
        payroll::components::create(
            module,
            &hr,
            &meta(),
            employee,
            &PayComponentInput {
                code: Some(code.into()),
                name_ar: name_ar.into(),
                name_en: Some(name_en.into()),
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
    // Only the codes of this payslip (FOOD starts in 2030).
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
    let labels = payroll::reporting::component_labels(&mut tx, &codes, 2)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    let names = |code: &str| {
        let label = &labels[code];
        (label.name_ar.as_str(), label.name_en.as_str())
    };
    assert_eq!(names("PHONE"), ("بدل الجوال", "Mobile allowance"));
    assert_eq!(names("BASIC"), ("الراتب الأساسي", "Basic Salary"));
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

// --- T-0235: the groups of the run's columns ----------------------------------------------------

/// Each column carries its group from the item's own definition; the sums of the groups per person and for
/// the run add up exactly to the stored gross, deductions and net. Another company's pay components change
/// nothing, and it reads nothing of ours.
#[tokio::test]
async fn columns_carry_their_group_and_the_groups_add_up() {
    use payroll::columns::RunColumnGroup;
    let w = world().await;
    let hr = caller(&w.hr);
    let transport = payroll::components::create(
        &w.module,
        &hr,
        &meta(),
        w.saudi,
        &PayComponentInput {
            code: Some("TRANSPORT".into()),
            name_ar: "بدل نقل".into(),
            name_en: Some("Transport".into()),
            amount: Money::from_halalas(60_000),
            effective_from: CivilDate::from_ymd(2026, 1, 1).unwrap(),
            effective_to: None,
        },
    )
    .await
    .unwrap();
    // Another company pays a recurring component under the code of our bonus.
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
        "INSERT INTO payroll_pay_components (tenant_id, employee_id, code, name_ar, name_en, amount, \
         effective_from) VALUES ($1, $2, 'BONUS', 'مكافأة ثابتة', 'Fixed bonus', 10000, DATE '2026-01-01')",
    )
    .bind(t)
    .bind(employee)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let run = calculated(&w, "2026-11").await;
    add_bonus(&w, run, w.saudi, 50_000).await;
    add_bonus(&w, run, w.expat, 7_001).await;
    add(
        &w,
        run,
        &named(w.saudi, EntryKind::Deduction, "عجز الصندوق", 1_234),
    )
    .await;
    recalculate(&w, run).await;
    // A component deleted since keeps its group on the payslips that paid it.
    payroll::components::delete(&w.module, &hr, &meta(), transport.id)
        .await
        .unwrap();

    let found = payroll::columns::run_columns(&w.module, &hr, run)
        .await
        .unwrap();
    let group = |code: &str, kind: LineKind| {
        found
            .columns
            .iter()
            .find(|c| c.code == code && c.kind == kind)
            .unwrap()
            .group
    };
    assert_eq!(group("BASIC", LineKind::Earning), RunColumnGroup::FixedPay);
    assert_eq!(
        group("HOUSING", LineKind::Earning),
        RunColumnGroup::FixedPay
    );
    assert_eq!(
        group("TRANSPORT", LineKind::Earning),
        RunColumnGroup::FixedPay
    );
    assert_eq!(group("BONUS", LineKind::Earning), RunColumnGroup::Addition);
    assert_eq!(
        group("GOSI_EMPLOYER", LineKind::Employer),
        RunColumnGroup::Employer
    );
    for column in &found.columns {
        match column.kind {
            LineKind::Deduction => assert_eq!(column.group, RunColumnGroup::Deduction),
            LineKind::Employer => assert_eq!(column.group, RunColumnGroup::Employer),
            LineKind::Earning => assert!(matches!(
                column.group,
                RunColumnGroup::FixedPay | RunColumnGroup::Addition
            )),
        }
    }
    // Fixed pay stands before the additions.
    let earnings: Vec<RunColumnGroup> = found
        .columns
        .iter()
        .filter(|c| c.kind == LineKind::Earning)
        .map(|c| c.group)
        .collect();
    assert!(earnings.is_sorted(), "{earnings:?}");

    // Each row: its groups add up to the stored payslip, and the columns of its group to the group.
    let slips =
        payroll::payslips::list(&w.module, &hr, run, &PageRequest::new(None, None).unwrap())
            .await
            .unwrap()
            .items;
    assert_eq!(found.rows.len(), slips.len());
    for (row, slip) in found.rows.iter().zip(&slips) {
        assert_eq!(row.employee_id, slip.employee_id, "by employee code");
        let t = &row.totals;
        assert_eq!(
            t.fixed_pay.halalas() + t.additions.halalas(),
            slip.gross_amount.halalas()
        );
        assert_eq!(t.gross, slip.gross_amount);
        assert_eq!(t.deductions, slip.deduction_amount);
        assert_eq!(t.net, slip.net_amount);
        assert_eq!(t.employer, slip.employer_contribution);
        assert_eq!(t.gross.halalas() - t.deductions.halalas(), t.net.halalas());
        let of = |wanted: RunColumnGroup| -> i64 {
            slip.lines
                .iter()
                .filter(|l| group(&l.code, l.kind) == wanted && l.kind == LineKind::Earning)
                .map(|l| l.amount)
                .sum()
        };
        assert_eq!(t.fixed_pay.halalas(), of(RunColumnGroup::FixedPay));
        assert_eq!(t.additions.halalas(), of(RunColumnGroup::Addition));
    }
    let saudi = found
        .rows
        .iter()
        .find(|r| r.employee_id == w.saudi)
        .unwrap();
    assert_eq!(saudi.totals.additions.halalas(), 50_000);
    let expat = found
        .rows
        .iter()
        .find(|r| r.employee_id == w.expat)
        .unwrap();
    assert_eq!(expat.totals.additions.halalas(), 7_001);

    // The run: the same sums, equal to the run's own totals.
    let summary = payroll::runs::get(&w.module, &hr, run).await.unwrap();
    let t = &found.totals;
    assert_eq!(
        t.fixed_pay.halalas() + t.additions.halalas(),
        summary.gross_total.halalas()
    );
    assert_eq!(t.gross, summary.gross_total);
    assert_eq!(t.deductions, summary.deduction_total);
    assert_eq!(t.net, summary.net_total);
    assert_eq!(t.employer, summary.employer_contribution_total);
    assert_eq!(t.additions.halalas(), 57_001);
    let by_group = |wanted: RunColumnGroup| -> i64 {
        found
            .columns
            .iter()
            .filter(|c| c.group == wanted)
            .map(|c| c.amount.halalas())
            .sum()
    };
    assert_eq!(by_group(RunColumnGroup::FixedPay), t.fixed_pay.halalas());
    assert_eq!(by_group(RunColumnGroup::Addition), t.additions.halalas());
    assert_eq!(by_group(RunColumnGroup::Deduction), t.deductions.halalas());

    // The other company reads neither the run nor its sums.
    let owner = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        stranger,
        DefaultRole::Owner,
    )
    .await;
    let refused = payroll::columns::run_columns(&w.module, &caller(&owner), run)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::NotFound);
    w.db.drop_database().await;
}

// --- T-0198d: paid and unpaid days, days by hand -------------------------------------------------

fn in_days(employee: Uuid, kind: EntryKind, days: i32) -> RunEntryInput {
    RunEntryInput {
        code: None,
        days: Some(days),
        note: Some(NOTE.to_owned()),
        ..entry(employee, kind, "", 0, 0)
    }
}

fn unpaid_days(payslip: &Payslip) -> Vec<(UnpaidReason, i64, Option<i64>)> {
    payslip
        .work_days
        .unpaid
        .iter()
        .map(|u| (u.reason, u.days, u.amount.map(Money::halalas)))
        .collect()
}

async fn set_basic_salary(w: &World, employee: Uuid, basic: i64) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let changed = sqlx::query("UPDATE contracts SET basic_salary = $2 WHERE employee_id = $1")
        .bind(employee)
        .bind(basic)
        .execute(&mut *tx)
        .await
        .unwrap();
    assert_eq!(changed.rows_affected(), 1);
    tx.commit().await.unwrap();
}

/// Every day of the month that is not paid has its reason and its amount; a payslip from before
/// this card still shows its days.
#[tokio::test]
async fn a_payslip_says_which_days_are_not_paid_and_why() {
    let w = world().await;
    let run = calculated(&w, "2026-11").await;

    let saudi = payslip_of(&w, run, w.saudi).await;
    assert_eq!(
        unpaid_days(&saudi),
        [
            (UnpaidReason::Absence, 1, Some(43_333)),
            (UnpaidReason::UnpaidLeave, 2, Some(86_667)),
        ]
    );
    let days = &saudi.work_days;
    assert_eq!((days.days_in_month, days.day_divisor), (30, 30));
    assert_eq!((days.days_not_paid, days.days_paid), (3, 27));
    assert_eq!((days.days_added, days.days_deducted), (0, 0));

    // Joined on the 16th and without a punch on his eleven work days.
    let expat = payslip_of(&w, run, w.expat).await;
    assert_eq!(
        unpaid_days(&expat),
        [
            (UnpaidReason::Joined, 15, Some(300_000)),
            (UnpaidReason::Absence, 11, Some(220_000)),
        ]
    );
    assert_eq!(expat.work_days.days_paid, 4);
    let employment = expat.facts.employment.as_ref().unwrap();
    assert_eq!(
        (employment.first_day, employment.last_day),
        (
            CivilDate::from_ymd(2026, 11, 16).unwrap(),
            CivilDate::from_ymd(2026, 11, 30).unwrap()
        )
    );
    assert_eq!(employment.monthly_wage, 600_000);

    let none = payslip_of(&w, run, w.no_contract).await;
    assert_eq!(unpaid_days(&none), [(UnpaidReason::NoContract, 30, None)]);
    assert_eq!(none.work_days.days_paid, 0);

    // The list of the run has the same days.
    let page = payroll::payslips::list(
        &w.module,
        &caller(&w.hr),
        run,
        &PageRequest::new(None, None).unwrap(),
    )
    .await
    .unwrap();
    for one in [&saudi, &expat, &none] {
        let listed = page.items.iter().find(|p| p.id == one.id).unwrap();
        assert_eq!(listed.work_days, one.work_days);
    }

    // Stored before T-0198d: no `employment`, so the reason and the amount are not known.
    let mut tx = w.db.migrator().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(w.tenant.tenant_id.as_uuid().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let changed =
        sqlx::query("UPDATE payroll_payslips SET facts = facts - 'employment' WHERE run_id = $1")
            .bind(run)
            .execute(&mut *tx)
            .await
            .unwrap();
    assert_eq!(changed.rows_affected(), 3);
    tx.commit().await.unwrap();
    let old = payslip_of(&w, run, w.expat).await;
    assert_eq!(old.facts.employment, None);
    assert_eq!(
        unpaid_days(&old),
        [
            (UnpaidReason::NotEmployed, 15, None),
            (UnpaidReason::Absence, 11, Some(220_000)),
        ]
    );
    assert_eq!(old.work_days.days_paid, 4);
    w.db.drop_database().await;
}

/// HR adds and takes off days: the calculation makes the money of them at the daily wage, the
/// payslip names them, a corrected wage corrects them, and a locked run keeps what it paid.
#[tokio::test]
async fn days_by_hand_are_paid_at_the_daily_wage_until_the_run_is_locked() {
    let w = world().await;
    let hr = caller(&w.hr);
    let run = calculated(&w, "2026-11").await;
    let before = payslip_of(&w, run, w.saudi).await;

    let added = add(&w, run, &in_days(w.saudi, EntryKind::Addition, 2)).await;
    assert_eq!(added.code, "WORK_DAYS_ADDED");
    assert_eq!((added.days, added.amount), (Some(2), None));
    assert_eq!(added.note.as_deref(), Some(NOTE));
    let taken = add(&w, run, &in_days(w.saudi, EntryKind::Deduction, 1)).await;
    assert_eq!(taken.code, "WORK_DAYS_DEDUCTED");
    let removed = add(&w, run, &in_days(w.expat, EntryKind::Deduction, 3)).await;
    assert_review_refused(&w, run).await;
    assert_eq!(payslip_of(&w, run, w.saudi).await.lines, before.lines);

    recalculate(&w, run).await;
    assert_eq!(state(&w, run).await, (RunStatus::Calculated, false));
    let slip = payslip_of(&w, run, w.saudi).await;
    // 1 300 000 / 30 a day.
    assert_eq!(amount(&slip, "WORK_DAYS_ADDED"), Some(86_667));
    assert_eq!(amount(&slip, "WORK_DAYS_DEDUCTED"), Some(43_333));
    assert_eq!(
        slip.net_amount.halalas(),
        before.net_amount.halalas() + 86_667 - 43_333
    );
    for code in ["GOSI_EMPLOYEE", "ABSENCE", "UNPAID_LEAVE"] {
        assert_eq!(amount(&slip, code), amount(&before, code), "{code}");
    }
    let days = &slip.work_days;
    assert_eq!((days.days_added, days.days_deducted), (2, 1));
    assert_eq!(days.days_added_amount.halalas(), 86_667);
    assert_eq!(days.days_deducted_amount.halalas(), 43_333);
    assert_eq!((days.days_not_paid, days.days_paid), (3, 28));
    assert_eq!(unpaid_days(&slip), unpaid_days(&before));
    assert!(!serde_json::to_string(&slip).unwrap().contains(NOTE));
    let expat = payslip_of(&w, run, w.expat).await;
    assert_eq!(amount(&expat, "WORK_DAYS_DEDUCTED"), Some(60_000));

    // Named columns that add up to the run.
    let summary = payroll::runs::get(&w.module, &hr, run).await.unwrap();
    let columns = payroll::columns::run_columns(&w.module, &hr, run)
        .await
        .unwrap()
        .columns;
    for (kind, total) in [
        (LineKind::Earning, summary.gross_total),
        (LineKind::Deduction, summary.deduction_total),
    ] {
        let sum: i64 = columns
            .iter()
            .filter(|c| c.kind == kind)
            .map(|c| c.amount.halalas())
            .sum();
        assert_eq!(sum, total.halalas());
    }
    let column = columns
        .iter()
        .find(|c| c.code == "WORK_DAYS_DEDUCTED")
        .unwrap();
    assert_eq!(column.name_ar, "خصم أيام عمل");
    assert_eq!(column.name_en, "Work days deducted");
    assert_eq!(
        (column.amount.halalas(), column.employee_count),
        (103_333, 2)
    );

    // Deleting needs a calculation too.
    payroll::runs::delete_entry(&w.module, &hr, &meta(), run, removed.id, removed.version)
        .await
        .unwrap();
    assert_eq!(state(&w, run).await, (RunStatus::Calculated, true));
    // The corrected wage (1 600 000) corrects the same two entries.
    set_basic_salary(&w, w.saudi, 1_300_000).await;
    recalculate(&w, run).await;
    assert_eq!(
        payslip_of(&w, run, w.expat).await.work_days.days_deducted,
        0
    );
    let slip = payslip_of(&w, run, w.saudi).await;
    assert_eq!(amount(&slip, "WORK_DAYS_ADDED"), Some(106_667));
    assert_eq!(amount(&slip, "WORK_DAYS_DEDUCTED"), Some(53_333));

    // Audited with the days, without the note.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events a WHERE entity_type = 'payroll_run_entry' AND entity_id = $1 \
         AND position('\"days\": 3' IN to_jsonb(a)::text) > 0",
    )
    .bind(removed.id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(audited, 2, "added and deleted");
    assert_eq!(traces_of(&w, NOTE).await, 0);

    // Locked: nothing moves any more, whatever happens to the wage.
    approve(&w, run).await;
    lock(&w, run).await;
    set_basic_salary(&w, w.saudi, 2_000_000).await;
    let add_late = payroll::runs::add_entry(
        &w.module,
        &hr,
        &meta(),
        run,
        &in_days(w.saudi, EntryKind::Addition, 1),
    )
    .await
    .unwrap_err();
    let delete_late =
        payroll::runs::delete_entry(&w.module, &hr, &meta(), run, added.id, added.version)
            .await
            .unwrap_err();
    for error in [add_late, delete_late] {
        assert_eq!(error.code, ErrorCode::Conflict);
        assert_eq!(error.details[0].code, "RUN_NOT_OPEN");
    }
    let locked = payslip_of(&w, run, w.saudi).await;
    assert_eq!(locked.lines, slip.lines);
    assert_eq!(locked.work_days, slip.work_days);

    // The employee sees his days, and the PDF prints.
    let own = payroll::payslips::get_own(&w.module, &caller(&w.staff), run)
        .await
        .unwrap();
    assert_eq!(own.work_days, slip.work_days);
    let pdf = payroll::payslips::pdf(
        &w.module,
        &hr,
        &meta(),
        run,
        w.saudi,
        payroll::payslip_pdf::PayslipLanguage::Ar,
    )
    .await
    .unwrap();
    assert!(pdf.bytes.starts_with(b"%PDF-"));
    w.db.drop_database().await;
}

/// T-0216: a day by hand has no date and may be a day already not paid: a warning, never a refusal.
#[tokio::test]
async fn days_by_hand_beside_unpaid_days_warn_and_refuse_nothing() {
    const REPEAT: &str = "DEDUCTED_DAYS_MAY_REPEAT";
    const OVER: &str = "UNPAID_DAYS_OVER_EMPLOYMENT";
    let w = world().await;
    let hr = caller(&w.hr);
    let warned = async |run: Uuid, employee: Uuid| -> Vec<String> {
        payslip_of(&w, run, employee)
            .await
            .warnings
            .into_iter()
            .filter(|code| code == REPEAT || code == OVER)
            .collect()
    };
    let warning_count = async |run: Uuid| {
        let run = payroll::runs::get(&w.module, &hr, run).await.unwrap();
        run.warning_count
    };
    // The Saudi has one day of absence and two of unpaid leave; the expat joined on the 16th and is
    // absent on eleven days.
    let run = calculated(&w, "2026-11").await;
    assert!(payslip_of(&w, run, w.saudi).await.warnings.is_empty());
    let count = warning_count(run).await;

    // Days given back are no second deduction.
    add(&w, run, &in_days(w.saudi, EntryKind::Addition, 2)).await;
    recalculate(&w, run).await;
    assert!(warned(run, w.saudi).await.is_empty());

    let taken = add(&w, run, &in_days(w.saudi, EntryKind::Deduction, 1)).await;
    recalculate(&w, run).await;
    let slip = payslip_of(&w, run, w.saudi).await;
    assert_eq!(slip.warnings, [REPEAT]);
    assert_eq!(slip.work_days.days_deducted, 1);
    assert_eq!(
        unpaid_days(&slip),
        [
            (UnpaidReason::Absence, 1, Some(43_333)),
            (UnpaidReason::UnpaidLeave, 2, Some(86_667)),
        ]
    );
    assert_eq!(warning_count(run).await, count + 1);
    let page = payroll::payslips::list(&w.module, &hr, run, &PageRequest::new(None, None).unwrap())
        .await
        .unwrap();
    let listed = page.items.iter().find(|p| p.id == slip.id).unwrap();
    assert_eq!(listed.warnings, slip.warnings);

    // 28 + 3 days in a month of 30; for the expat 5 + 11 in an employment of 15.
    let more = RunEntryUpdate {
        days: Some(28),
        ..RunEntryUpdate::default()
    };
    let taken = change(&w, &taken, more).await.unwrap();
    add(&w, run, &in_days(w.expat, EntryKind::Deduction, 5)).await;
    recalculate(&w, run).await;
    for employee in [w.saudi, w.expat] {
        assert_eq!(warned(run, employee).await, [REPEAT, OVER]);
    }
    // Nothing was cut.
    let slip = payslip_of(&w, run, w.saudi).await;
    assert_eq!(slip.work_days.days_deducted, 28);

    payroll::runs::delete_entry(&w.module, &hr, &meta(), run, taken.id, taken.version)
        .await
        .unwrap();
    recalculate(&w, run).await;
    assert!(warned(run, w.saudi).await.is_empty());
    w.db.drop_database().await;
}

/// The columns T-0198 item 3 may correct, the ones nobody may, and a run that is not open any more.
#[tokio::test]
async fn the_database_lets_only_an_open_run_correct_an_entry() {
    let w = world().await;
    let run = calculated(&w, "2026-11").await;
    let kept = add(&w, run, &in_days(w.saudi, EntryKind::Addition, 2)).await;
    let correct = "UPDATE payroll_run_entries SET days = 3, note = 'corrected', version = version + 1 WHERE run_id = $1";
    let refused = async |statement: &'static str| refused_state(&w, statement, run).await;
    assert_eq!(refused(correct).await, None);
    assert_eq!(
        refused(
            "UPDATE payroll_run_entries SET code = 'BONUS', name_ar = NULL, name_en = NULL, amount = 100, \
             overtime_minutes = NULL, note = NULL, days = NULL WHERE run_id = $1"
        )
        .await,
        None
    );
    // The rules of a new entry hold for a corrected one.
    assert_eq!(
        refused("UPDATE payroll_run_entries SET note = NULL WHERE run_id = $1")
            .await
            .as_deref(),
        Some("23514")
    );
    for fixed in [
        "UPDATE payroll_run_entries SET employee_id = employee_id WHERE run_id = $1",
        "UPDATE payroll_run_entries SET run_id = run_id WHERE run_id = $1",
        "UPDATE payroll_run_entries SET tenant_id = tenant_id WHERE run_id = $1",
        "UPDATE payroll_run_entries SET kind = kind WHERE run_id = $1",
        "UPDATE payroll_run_entries SET idempotency_key = NULL WHERE run_id = $1",
        "UPDATE payroll_run_entries SET created_by_membership_id = NULL WHERE run_id = $1",
        "UPDATE payroll_run_entries SET created_at = now() WHERE run_id = $1",
    ] {
        assert_eq!(refused(fixed).await.as_deref(), Some("42501"), "{fixed}");
    }
    // The worker only renames a line when two company names are joined (0102); it corrects nothing.
    let worker: Vec<String> = sqlx::query_scalar(
        "SELECT coalesce(array_agg(attname::text ORDER BY attname), '{}') FROM pg_attribute \
         WHERE attrelid = 'payroll_run_entries'::regclass AND attnum > 0 AND NOT attisdropped \
         AND has_column_privilege('app_worker', attrelid, attnum, 'UPDATE')",
    )
    .fetch_one(w.db.migrator())
    .await
    .unwrap();
    assert_eq!(worker, ["code", "name_ar", "name_en", "version"]);

    // Another company does not reach the row.
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let mut tx = w.db.app_user().begin_tenant(&other).await.unwrap();
    let reached = sqlx::query(correct).bind(run).execute(&mut *tx).await;
    assert_eq!(reached.unwrap().rows_affected(), 0);
    tx.rollback().await.unwrap();

    recalculate(&w, run).await;
    let closed = async |status: RunStatus| {
        assert_eq!(state(&w, run).await.0, status);
        assert_eq!(
            refused(correct).await.as_deref(),
            Some("23514"),
            "{status:?}"
        );
    };
    let reviewed = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    closed(RunStatus::Reviewed).await;
    owner_approves(&w, reviewed.approval_request_id.unwrap()).await;
    drain(&w).await;
    closed(RunStatus::Approved).await;
    lock(&w, run).await;
    closed(RunStatus::Locked).await;
    assert_eq!(entries(&w, run).await, [kept]);
    w.db.drop_database().await;
}

/// Who may not, what is refused, and that a repeated save is one entry.
#[tokio::test]
async fn days_by_hand_are_refused_without_a_right_a_note_or_a_sound_number() {
    let w = world().await;
    let run = calculated(&w, "2026-11").await;
    let two = in_days(w.saudi, EntryKind::Addition, 2);

    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    for (who, code) in [
        (&stranger, ErrorCode::NotFound),
        (&w.officer, ErrorCode::Forbidden),
        (&w.staff, ErrorCode::Forbidden),
    ] {
        let error = payroll::runs::add_entry(&w.module, &caller(who), &meta(), run, &two)
            .await
            .unwrap_err();
        assert_eq!(error.code, code);
    }
    let error = payroll::payslips::get(&w.module, &caller(&stranger), run, w.saudi)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);

    let refused = |field: &str, code: &str| (field.to_owned(), code.to_owned());
    for days in [0, 32] {
        let input = in_days(w.saudi, EntryKind::Addition, days);
        assert_eq!(
            refused_entry(&w, run, &input).await,
            refused("days", "OUT_OF_RANGE")
        );
    }
    let mut input = two.clone();
    input.note = None;
    assert_eq!(
        refused_entry(&w, run, &input).await,
        refused("note", "REQUIRED")
    );
    input = two.clone();
    input.amount = Some(Money::from_halalas(100));
    assert_eq!(
        refused_entry(&w, run, &input).await,
        refused("amount", "NOT_ALLOWED")
    );
    // The line of the calculation cannot be written as an amount, by its code or by its name.
    let by_code = entry(w.saudi, EntryKind::Addition, "WORK_DAYS_ADDED", 100, 0);
    assert_eq!(
        refused_entry(&w, run, &by_code).await,
        refused("code", "RESERVED_CODE")
    );
    let by_name = named(w.saudi, EntryKind::Addition, "إضافة أيام عمل", 100);
    assert_eq!(
        refused_entry(&w, run, &by_name).await,
        refused("name_ar", "RESERVED_NAME")
    );
    assert!(entries(&w, run).await.is_empty());
    assert_eq!(state(&w, run).await, (RunStatus::Calculated, false));

    let key = Uuid::now_v7();
    let first = add(&w, run, &with_key(key, two.clone())).await;
    assert_eq!(add(&w, run, &with_key(key, two.clone())).await, first);
    reused_key(
        &w,
        run,
        &with_key(key, in_days(w.saudi, EntryKind::Addition, 3)),
    )
    .await;
    assert_eq!(entries(&w, run).await, [first]);

    // The database holds the same rules.
    for (kind, amount, minutes, note, days) in [
        ("ADDITION", None, None, None, Some(2)),
        ("ADDITION", None, None, Some("  "), Some(2)),
        ("ADDITION", Some(100i64), None, Some("n"), Some(2)),
        ("OVERTIME", None, Some(60), Some("n"), Some(2)),
        ("DEDUCTION", None, None, Some("n"), Some(32)),
        ("DEDUCTION", None, None, Some("n"), None),
    ] {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let error = sqlx::query(
            "INSERT INTO payroll_run_entries (tenant_id, run_id, employee_id, kind, code, amount, \
             overtime_minutes, note, days) VALUES ($1, $2, $3, $4, 'X', $5, $6, $7, $8)",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(run)
        .bind(w.saudi)
        .bind(kind)
        .bind(amount)
        .bind(minutes)
        .bind(note)
        .bind(days)
        .execute(&mut *tx)
        .await
        .unwrap_err();
        assert_eq!(
            error.as_database_error().unwrap().code().as_deref(),
            Some("23514"),
            "{kind} {amount:?} {minutes:?} {note:?} {days:?}"
        );
        tx.rollback().await.unwrap();
    }
    w.db.drop_database().await;
}

// --- T-0180: free entry names ---------------------------------------------------------------------

const NOTE: &str = "seen by HR only";

fn named(employee: Uuid, kind: EntryKind, name: &str, amount: i64) -> RunEntryInput {
    RunEntryInput {
        code: None,
        name_ar: Some(name.to_owned()),
        note: Some(NOTE.to_owned()),
        ..entry(employee, kind, "", amount, 0)
    }
}

async fn add(w: &World, run: Uuid, input: &RunEntryInput) -> payroll::runs::RunEntry {
    payroll::runs::add_entry(&w.module, &caller(&w.hr), &meta(), run, input)
        .await
        .unwrap()
}

async fn refused_entry(w: &World, run: Uuid, input: &RunEntryInput) -> (String, String) {
    let error = payroll::runs::add_entry(&w.module, &caller(&w.hr), &meta(), run, input)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    (
        error.details[0].field.clone(),
        error.details[0].code.clone(),
    )
}

async fn suggested(w: &World, who: &Principal, kind: EntryKind, q: &str) -> EntryNameList {
    payroll::entry_names::suggest(&w.module, &caller(who), kind, Some(q), None)
        .await
        .unwrap()
}

/// The Arabic names of the remembered (not listed) suggestions.
fn remembered(list: &EntryNameList) -> Vec<&str> {
    list.items
        .iter()
        .filter(|n| !n.listed)
        .map(|n| n.name_ar.as_str())
        .collect()
}

/// Rows of the company that hold `text` anywhere: the audit trail and the notifications.
async fn traces_of(w: &World, text: &str) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let count = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM audit_events a WHERE position($1 IN to_jsonb(a)::text) > 0) \
              + (SELECT count(*) FROM notifications n WHERE position($1 IN to_jsonb(n)::text) > 0)",
    )
    .bind(text)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    count
}

/// Typed names reach the payslip, the PDF, the columns and the comparison, one line each; the
/// columns add up to the run's totals; the note stays with HR.
#[tokio::test]
async fn free_names_are_lines_and_columns_of_their_own() {
    let w = world().await;
    let module = &w.module;
    let hr = caller(&w.hr);
    let october = calculated_for(&w, w.entity, "2026-10").await;
    let nails = add(
        &w,
        october,
        &named(w.saudi, EntryKind::Deduction, "مسامير", 2_000),
    )
    .await;
    calculate(&w, october).await;

    let november = calculated_for(&w, w.entity, "2026-11").await;
    let till = add(
        &w,
        november,
        &named(w.saudi, EntryKind::Deduction, "Till shortage", 3_000),
    )
    .await;
    assert_eq!(till.name_ar.as_deref(), Some("Till shortage"));
    assert_eq!(till.name_en, None);
    let mut glass = named(w.saudi, EntryKind::Deduction, "كسر زجاج", 2_000);
    glass.name_en = Some("Broken glass".into());
    let glass = add(&w, november, &glass).await;
    // A spelling variant is the same name, for another employee too.
    for (employee, name, amount) in [
        (w.saudi, "  TILL   shortage", 500),
        (w.expat, "till shortage", 700),
    ] {
        let again = add(
            &w,
            november,
            &named(employee, EntryKind::Deduction, name, amount),
        )
        .await;
        assert_eq!((&again.code, &again.name_ar), (&till.code, &till.name_ar));
    }
    let field = add(
        &w,
        november,
        &named(w.expat, EntryKind::Addition, "بدل ميداني", 10_000),
    )
    .await;
    assert_eq!(
        std::collections::BTreeSet::from([&till.code, &glass.code, &field.code, &nails.code]).len(),
        4
    );
    calculate(&w, november).await;

    let slip = payslip_of(&w, november, w.saudi).await;
    let free: Vec<_> = slip
        .lines
        .iter()
        .filter(|l| l.name_ar.is_some())
        .map(|l| {
            (
                l.code.as_str(),
                l.name_ar.as_deref().unwrap(),
                l.name_en.as_deref(),
                l.amount,
            )
        })
        .collect();
    assert_eq!(
        free,
        [
            (till.code.as_str(), "Till shortage", None, 3_000),
            (glass.code.as_str(), "كسر زجاج", Some("Broken glass"), 2_000),
            (till.code.as_str(), "Till shortage", None, 500),
        ]
    );
    let mut names: Vec<_> = slip
        .component_names
        .iter()
        .map(|n| (n.name_ar.as_str(), n.name_en.as_str()))
        .collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            ("Till shortage", "Till shortage"),
            ("كسر زجاج", "Broken glass")
        ]
    );
    assert!(!serde_json::to_string(&slip).unwrap().contains(NOTE));
    let pdf = payroll::payslips::pdf(
        module,
        &hr,
        &meta(),
        november,
        w.saudi,
        payroll::payslip_pdf::PayslipLanguage::Ar,
    )
    .await
    .unwrap();
    assert!(pdf.bytes.starts_with(b"%PDF-"));

    // The columns: each kind adds up to the run's total, each column to the cells of the employees.
    let run = payroll::runs::get(module, &hr, november).await.unwrap();
    let columns = payroll::columns::run_columns(module, &hr, november)
        .await
        .unwrap()
        .columns;
    let total = |kind: LineKind| {
        columns
            .iter()
            .filter(|c| c.kind == kind)
            .map(|c| c.amount.halalas())
            .sum::<i64>()
    };
    assert_eq!(total(LineKind::Earning), run.gross_total.halalas());
    assert_eq!(total(LineKind::Deduction), run.deduction_total.halalas());
    assert_eq!(
        total(LineKind::Employer),
        run.employer_contribution_total.halalas()
    );
    let slips = payroll::payslips::list(
        module,
        &hr,
        november,
        &PageRequest::new(None, None).unwrap(),
    )
    .await
    .unwrap()
    .items;
    for column in &columns {
        let cells: Vec<i64> = slips
            .iter()
            .flat_map(|s| &s.lines)
            .filter(|l| l.code == column.code && l.kind == column.kind)
            .map(|l| l.amount)
            .collect();
        assert_eq!(cells.iter().sum::<i64>(), column.amount.halalas());
        assert!(!column.name_ar.is_empty() && !column.name_en.is_empty());
    }
    let column = |code: &str| columns.iter().find(|c| c.code == code).unwrap();
    assert_eq!(columns[0].code, "BASIC");
    assert_eq!(column(&till.code).amount.halalas(), 4_200);
    assert_eq!(column(&till.code).employee_count, 2);
    assert_eq!(column(&till.code).name_en, "Till shortage");
    assert_eq!(column(&glass.code).amount.halalas(), 2_000);
    assert_eq!(column(&glass.code).name_en, "Broken glass");
    assert_eq!(column(&field.code).kind, LineKind::Earning);

    // The comparison: the same amount under two names is a change of both, and both are named.
    let comparison = payroll::payslips::comparison(module, &hr, november)
        .await
        .unwrap();
    let saudi = comparison
        .items
        .iter()
        .find(|i| i.employee_id == w.saudi)
        .unwrap();
    for (code, name) in [(&nails.code, "مسامير"), (&glass.code, "كسر زجاج")] {
        assert!(saudi.changed_codes.contains(code));
        let label = comparison.names.iter().find(|n| n.code == *code).unwrap();
        assert_eq!(label.name_ar, name);
    }
    let changed: std::collections::BTreeSet<&String> = comparison
        .items
        .iter()
        .flat_map(|i| &i.changed_codes)
        .collect();
    assert_eq!(comparison.names.len(), changed.len());

    // Names and notes stay out of the audit trail; the code is there.
    for text in ["Till shortage", "كسر زجاج", NOTE] {
        assert_eq!(traces_of(&w, text).await, 0, "{text}");
    }
    assert!(traces_of(&w, &till.code).await > 0);
    w.db.drop_database().await;
}

/// A run without free names is stored and answered as before T-0180, and its columns carry the
/// names the payslip prints.
#[tokio::test]
async fn a_run_without_free_names_is_unchanged() {
    let w = world().await;
    let run = calculated_for(&w, w.entity, "2026-11").await;
    add(
        &w,
        run,
        &entry(w.saudi, EntryKind::Deduction, "TRAFFIC_FINE", 15_000, 0),
    )
    .await;
    calculate(&w, run).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let stored: Vec<serde_json::Value> =
        sqlx::query_scalar("SELECT lines FROM payroll_payslips WHERE run_id = $1")
            .bind(run)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    tx.rollback().await.unwrap();
    let lines: Vec<&serde_json::Value> =
        stored.iter().flat_map(|s| s.as_array().unwrap()).collect();
    assert!(lines.len() > 5);
    for line in lines {
        let keys: Vec<&String> = line.as_object().unwrap().keys().collect();
        assert_eq!(keys.len(), 6, "{keys:?}");
        assert!(line.get("name_ar").is_none() && line.get("name_en").is_none());
    }
    assert!(
        payslip_of(&w, run, w.saudi)
            .await
            .component_names
            .is_empty()
    );
    let columns = payroll::columns::run_columns(&w.module, &caller(&w.hr), run)
        .await
        .unwrap()
        .columns;
    let fine = columns.iter().find(|c| c.code == "TRAFFIC_FINE").unwrap();
    assert_eq!(
        (fine.name_ar.as_str(), fine.name_en.as_str()),
        ("مخالفة مرورية", "Traffic fine")
    );
    w.db.drop_database().await;
}

/// The company remembers a name once, with its first spelling, per kind; the suggestions offer it.
#[tokio::test]
async fn names_are_remembered_and_suggested_per_kind() {
    let w = world().await;
    let run = calculated_for(&w, w.entity, "2026-11").await;
    let first = add(
        &w,
        run,
        &named(w.saudi, EntryKind::Deduction, "عجز الصندوق", 100),
    )
    .await;
    let mut variant = named(w.expat, EntryKind::Deduction, "عَجز  الصندوق", 100);
    variant.name_en = Some("Till shortage".into());
    let second = add(&w, run, &variant).await;
    assert_eq!(second.code, first.code);
    assert_eq!(second.name_ar, first.name_ar, "the first spelling stays");
    assert_eq!(
        second.name_en.as_deref(),
        Some("Till shortage"),
        "filled in"
    );
    variant.name_en = Some("Another name".into());
    let third = add(&w, run, &variant).await;
    assert_eq!(third.name_en.as_deref(), Some("Till shortage"), "kept");
    add(
        &w,
        run,
        &named(w.saudi, EntryKind::Deduction, "كسر الزجاج", 100),
    )
    .await;

    // By the first letters, in either language, in another spelling, inside the name.
    for q in ["عجز", "عَجـز", "till", "SHORT", "صندوق", "عجز الصندوق"] {
        let list = suggested(&w, &w.hr, EntryKind::Deduction, q).await;
        assert_eq!(remembered(&list), ["عجز الصندوق"], "{q}");
        assert_eq!(list.other_kind, None);
    }
    let all = suggested(&w, &w.hr, EntryKind::Deduction, "").await;
    assert_eq!(
        remembered(&all),
        ["كسر الزجاج", "عجز الصندوق"],
        "newest first"
    );
    assert_eq!(all.items.iter().filter(|n| n.listed).count(), 8);
    assert_eq!(all.items[0].code, "ADVANCE_RECOVERY");
    let fine = suggested(&w, &w.hr, EntryKind::Deduction, "مخالفه").await;
    assert_eq!(fine.items.len(), 1);
    assert_eq!(fine.items[0].code, "TRAFFIC_FINE");

    // An addition of the same name is another name; the answer says where the first one belongs.
    let list = suggested(&w, &w.hr, EntryKind::Addition, "Traffic fine").await;
    assert_eq!(list.other_kind.unwrap().code, "TRAFFIC_FINE");
    let list = suggested(&w, &w.hr, EntryKind::Addition, "عجز الصندوق").await;
    assert_eq!(remembered(&list), Vec::<&str>::new());
    let other = list.other_kind.unwrap();
    assert_eq!(
        (other.code.as_str(), other.kind),
        (first.code.as_str(), EntryKind::Deduction)
    );
    let addition = add(
        &w,
        run,
        &named(w.saudi, EntryKind::Addition, "عجز الصندوق", 100),
    )
    .await;
    assert_ne!(addition.code, first.code);

    // Picked from the list: the code. Not for the other kind.
    let picked = entry(w.expat, EntryKind::Deduction, &first.code, 100, 0);
    let picked = add(&w, run, &picked).await;
    assert_eq!(
        (&picked.code, &picked.name_ar),
        (&first.code, &first.name_ar)
    );
    let wrong_kind = entry(w.expat, EntryKind::Addition, &first.code, 100, 0);
    assert_eq!(
        refused_entry(&w, run, &wrong_kind).await,
        ("code".to_owned(), "NOT_FOUND".to_owned())
    );

    // Only who may enter: the officer reads runs, he does not manage them.
    let denied = payroll::entry_names::suggest(
        &w.module,
        &caller(&w.officer),
        EntryKind::Deduction,
        None,
        None,
    )
    .await
    .unwrap_err();
    assert_eq!(denied.code, ErrorCode::Forbidden);
    payroll::columns::run_columns(&w.module, &caller(&w.officer), run)
        .await
        .unwrap();
    let denied = payroll::columns::run_columns(&w.module, &caller(&w.staff), run)
        .await
        .unwrap_err();
    assert_eq!(denied.code, ErrorCode::Forbidden);
    w.db.drop_database().await;
}

/// Two people type the same new name at the same moment, in two runs: both wait for the same key,
/// then both get one code.
#[tokio::test]
async fn the_same_new_name_at_once_is_one_name() {
    let w = world().await;
    let hr = caller(&w.hr);
    let meta = meta();
    let october = calculated_for(&w, w.entity, "2026-10").await;
    let november = calculated_for(&w, w.entity, "2026-11").await;
    let mut held = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_entry_names (tenant_id, kind, name_ar, match_key) \
         VALUES ($1, 'DEDUCTION', 'عجز الصندوق', $2)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(payroll::entry_names::match_key("عجز الصندوق"))
    .execute(&mut *held)
    .await
    .unwrap();
    let moment = std::time::Duration::from_millis(500);
    let one = named(w.saudi, EntryKind::Deduction, "عجز الصندوق", 100);
    let two = named(w.saudi, EntryKind::Deduction, "عجز الصُّندوق ", 200);
    let mut first = Box::pin(payroll::runs::add_entry(
        &w.module, &hr, &meta, october, &one,
    ));
    assert!(tokio::time::timeout(moment, &mut first).await.is_err());
    let mut second = Box::pin(payroll::runs::add_entry(
        &w.module, &hr, &meta, november, &two,
    ));
    assert!(tokio::time::timeout(moment, &mut second).await.is_err());
    held.rollback().await.unwrap();
    let (first, second) = tokio::join!(first, second);
    let (first, second) = (first.unwrap(), second.unwrap());
    assert_eq!(
        (&first.code, &first.name_ar),
        (&second.code, &second.name_ar)
    );
    let list = suggested(&w, &w.hr, EntryKind::Deduction, "عجز").await;
    assert_eq!(remembered(&list).len(), 1);
    w.db.drop_database().await;
}

/// A name that changes later (the names page of T-0170) never changes a locked payslip.
#[tokio::test]
async fn a_locked_payslip_keeps_its_old_name() {
    let w = world().await;
    let hr = caller(&w.hr);
    let october = calculated_for(&w, w.entity, "2026-10").await;
    let old = add(
        &w,
        october,
        &named(w.saudi, EntryKind::Deduction, "عجز الصندوق", 5_000),
    )
    .await;
    calculate(&w, october).await;
    approve(&w, october).await;
    lock(&w, october).await;
    assert_eq!(
        traces_of(&w, "عجز الصندوق").await,
        0,
        "not in the payslip notice"
    );
    let before = payslip_of(&w, october, w.saudi).await;

    let mut tx = w.db.migrator().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(w.tenant.tenant_id.as_uuid().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let renamed = sqlx::query(
        "UPDATE payroll_entry_names SET name_ar = 'فرق الصندوق', name_en = 'Till difference', \
         match_key = 'فرق الصندوق', match_key_en = 'till difference' WHERE code = $1",
    )
    .bind(&old.code)
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(renamed.rows_affected(), 1);
    tx.commit().await.unwrap();

    assert_eq!(payslip_of(&w, october, w.saudi).await, before);
    let own = payroll::payslips::get_own(&w.module, &caller(&w.staff), october)
        .await
        .unwrap();
    assert_eq!(own, before);
    assert_eq!(own.component_names[0].name_ar, "عجز الصندوق");
    let columns = payroll::columns::run_columns(&w.module, &hr, october)
        .await
        .unwrap()
        .columns;
    let column = columns.iter().find(|c| c.code == old.code).unwrap();
    assert_eq!(column.name_ar, "عجز الصندوق");
    let history = payroll::history::pay_history(&w.module, &hr, w.saudi, Some(2026))
        .await
        .unwrap();
    assert_eq!(
        history.months[0].entries[0].name_ar.as_deref(),
        Some("عجز الصندوق")
    );

    // The next month uses the same line code under the new name.
    let november = calculated_for(&w, w.entity, "2026-11").await;
    let new = add(
        &w,
        november,
        &named(w.saudi, EntryKind::Deduction, "فرق الصندوق", 5_000),
    )
    .await;
    assert_eq!(new.code, old.code);
    calculate(&w, november).await;
    let slip = payslip_of(&w, november, w.saudi).await;
    assert_eq!(slip.component_names[0].name_ar, "فرق الصندوق");
    w.db.drop_database().await;
}

/// q398-1, q398-2, b169-8: the calculation's codes and names are refused; what is stored already
/// stays readable and calculates as before.
#[tokio::test]
async fn calculated_lines_cannot_be_entered_by_hand() {
    let w = world().await;
    let hr = caller(&w.hr);
    let run = calculated_for(&w, w.entity, "2026-10").await;
    for (input, field, code) in [
        (
            entry(w.saudi, EntryKind::Deduction, "ABSENCE", 100, 0),
            "code",
            "RESERVED_CODE",
        ),
        (
            entry(w.saudi, EntryKind::Deduction, "LATE", 100, 0),
            "code",
            "RESERVED_CODE",
        ),
        (
            entry(w.saudi, EntryKind::Deduction, "SICK_LEAVE_REDUCED", 100, 0),
            "code",
            "RESERVED_CODE",
        ),
        (
            entry(
                w.saudi,
                EntryKind::Deduction,
                "NAME_0000000000000000",
                100,
                0,
            ),
            "code",
            "NOT_FOUND",
        ),
        (
            named(w.saudi, EntryKind::Deduction, "Lateness", 100),
            "name_ar",
            "RESERVED_NAME",
        ),
        (
            named(w.saudi, EntryKind::Deduction, "حسم التأخير", 100),
            "name_ar",
            "RESERVED_NAME",
        ),
        (
            named(w.saudi, EntryKind::Deduction, " ", 100),
            "name_ar",
            "REQUIRED",
        ),
        (
            named(w.saudi, EntryKind::Deduction, "***", 100),
            "name_ar",
            "INVALID_VALUE",
        ),
        (
            RunEntryInput {
                note: None,
                ..entry(w.saudi, EntryKind::Deduction, "OTHER_DEDUCTION", 100, 0)
            },
            "note",
            "REQUIRED",
        ),
    ] {
        assert_eq!(
            refused_entry(&w, run, &input).await,
            (field.to_owned(), code.to_owned())
        );
    }
    for (code, name_ar, name_en, problem) in [
        ("ABSENCE", "بدل", "Allowance", ("code", "RESERVED_CODE")),
        (
            "LOAN_INSTALLMENT",
            "بدل",
            "Allowance",
            ("code", "RESERVED_CODE"),
        ),
        ("BASIC", "بدل", "Allowance", ("code", "RESERVED_CODE")),
        (
            "NAME_0000000000000000",
            "بدل",
            "Allowance",
            ("code", "RESERVED_CODE"),
        ),
        (
            "EXTRA",
            "التأخير",
            "Allowance",
            ("name_ar", "RESERVED_NAME"),
        ),
        ("EXTRA", "بدل", "GOSI", ("name_en", "RESERVED_NAME")),
    ] {
        let error = payroll::components::create(
            &w.module,
            &hr,
            &meta(),
            w.saudi,
            &PayComponentInput {
                code: Some(code.into()),
                name_ar: name_ar.into(),
                name_en: Some(name_en.into()),
                amount: Money::from_halalas(10_000),
                effective_from: CivilDate::from_ymd(2026, 1, 1).unwrap(),
                effective_to: None,
            },
        )
        .await
        .unwrap_err();
        assert_eq!(
            (
                error.details[0].field.as_str(),
                error.details[0].code.as_str()
            ),
            problem
        );
    }

    // Saved before this rule, with a code of the calculation and one without a label.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for (code, amount) in [("ABSENCE", 1_000i64), ("OLD_CODE", 2_000)] {
        sqlx::query(
            "INSERT INTO payroll_run_entries (tenant_id, run_id, employee_id, kind, code, amount) \
             VALUES ($1, $2, $3, 'DEDUCTION', $4, $5)",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(run)
        .bind(w.saudi)
        .bind(code)
        .bind(amount)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    calculate(&w, run).await;
    let slip = payslip_of(&w, run, w.saudi).await;
    assert!(
        slip.lines
            .iter()
            .any(|l| l.code == "ABSENCE" && l.amount == 1_000)
    );
    assert_eq!(amount(&slip, "OLD_CODE"), Some(2_000));
    let entries = payroll::runs::list_entries(&w.module, &hr, run)
        .await
        .unwrap();
    assert_eq!(entries.items.len(), 2);
    assert!(entries.items.iter().all(|e| e.name_ar.is_none()));
    w.db.drop_database().await;
}

/// Another company sees neither the names nor the columns, and its codes mean nothing here.
#[tokio::test]
async fn another_company_sees_no_names() {
    let w = world().await;
    let run = calculated_for(&w, w.entity, "2026-11").await;
    let ours = named(w.saudi, EntryKind::Deduction, "عجز الصندوق", 100);
    let saved = add(&w, run, &ours).await;
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    let list = suggested(&w, &stranger, EntryKind::Deduction, "عجز").await;
    assert!(list.items.is_empty());
    let list = suggested(&w, &stranger, EntryKind::Addition, "عجز الصندوق").await;
    assert_eq!(list.other_kind, None);
    let columns = payroll::columns::run_columns(&w.module, &caller(&stranger), run)
        .await
        .unwrap_err();
    assert_eq!(columns.code, ErrorCode::NotFound);
    let refused = payroll::runs::add_entry(&w.module, &caller(&stranger), &meta(), run, &ours)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::NotFound);

    // The same name in the other company is its own row with its own code.
    let mut tx = w.db.app_user().begin_tenant(&other).await.unwrap();
    let theirs: String = sqlx::query_scalar(
        "INSERT INTO payroll_entry_names (tenant_id, kind, name_ar, match_key) \
         VALUES ($1, 'DEDUCTION', 'عجز الصندوق', $2) RETURNING code",
    )
    .bind(other.tenant_id.as_uuid())
    .bind(payroll::entry_names::match_key("عجز الصندوق"))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_ne!(theirs, saved.code);
    let foreign = entry(w.saudi, EntryKind::Deduction, &theirs, 100, 0);
    assert_eq!(
        refused_entry(&w, run, &foreign).await,
        ("code".to_owned(), "NOT_FOUND".to_owned())
    );
    w.db.drop_database().await;
}

/// The entries of a run as HR sees them.
async fn entries(w: &World, run: Uuid) -> Vec<payroll::runs::RunEntry> {
    payroll::runs::list_entries(&w.module, &caller(&w.hr), run)
        .await
        .unwrap()
        .items
}

fn with_key(key: Uuid, input: RunEntryInput) -> RunEntryInput {
    RunEntryInput {
        idempotency_key: Some(key),
        ..input
    }
}

async fn reused_key(w: &World, run: Uuid, input: &RunEntryInput) {
    let error = payroll::runs::add_entry(&w.module, &caller(&w.hr), &meta(), run, input)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(error.details[0].field, "idempotency_key");
    assert_eq!(error.details[0].code, "KEY_REUSED");
}

/// q406-1: a save that is sent again after a lost answer is the same entry, not a second deduction.
#[tokio::test]
async fn a_repeated_save_is_stored_once() {
    let w = world().await;
    let run = calculated_for(&w, w.entity, "2026-10").await;
    let other_run = calculated_for(&w, w.entity, "2026-11").await;
    let key = Uuid::now_v7();
    let sent =
        |name: &str, amount: i64| with_key(key, named(w.saudi, EntryKind::Deduction, name, amount));
    let first = add(&w, run, &sent("عجز الصندوق", 5_000)).await;
    calculate(&w, run).await;
    for name in ["عجز الصندوق", " عجز  الصندوق"] {
        assert_eq!(add(&w, run, &sent(name, 5_000)).await, first);
    }
    // Picked from the list by now: the same item.
    let picked = RunEntryInput {
        note: Some(NOTE.to_owned()),
        ..entry(w.saudi, EntryKind::Deduction, &first.code, 5_000, 0)
    };
    assert_eq!(add(&w, run, &with_key(key, picked)).await, first);
    assert_eq!(entries(&w, run).await, std::slice::from_ref(&first));
    let summary = payroll::runs::get(&w.module, &caller(&w.hr), run)
        .await
        .unwrap();
    assert!(!summary.needs_recalculation, "a repeat changes nothing");
    assert_eq!(
        traces_of(&w, &first.id.to_string()).await,
        1,
        "one audit row"
    );

    // Other content or another run with the same key.
    reused_key(&w, run, &sent("عجز الصندوق", 5_001)).await;
    reused_key(&w, run, &sent("كسر زجاج", 5_000)).await;
    for input in [
        named(w.no_contract, EntryKind::Deduction, "عجز الصندوق", 5_000),
        named(w.saudi, EntryKind::Addition, "عجز الصندوق", 5_000),
        entry(w.saudi, EntryKind::Deduction, &first.code, 5_000, 0),
        entry(w.saudi, EntryKind::Overtime, "OVERTIME", 0, 60),
    ] {
        reused_key(&w, run, &with_key(key, input)).await;
    }
    reused_key(&w, other_run, &sent("عجز الصندوق", 5_000)).await;
    assert_eq!(entries(&w, run).await.len(), 1);
    assert!(entries(&w, other_run).await.is_empty());

    // Another key, or none, is another entry of the same item.
    let second = with_key(
        Uuid::now_v7(),
        named(w.saudi, EntryKind::Deduction, "عجز الصندوق", 5_000),
    );
    assert_ne!(add(&w, run, &second).await.id, first.id);
    let plain = named(w.saudi, EntryKind::Deduction, "عجز الصندوق", 5_000);
    add(&w, run, &plain).await;
    add(&w, run, &plain).await;
    assert_eq!(entries(&w, run).await.len(), 4);

    // The run closed between the save and its repeat: the answer is still the stored entry.
    calculate(&w, run).await;
    payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    assert_eq!(add(&w, run, &sent("عجز الصندوق", 5_000)).await, first);
    w.db.drop_database().await;
}

#[tokio::test]
async fn repeated_saves_at_once_are_stored_once() {
    let w = world().await;
    let hr = caller(&w.hr);
    let meta = meta();
    let october = calculated_for(&w, w.entity, "2026-10").await;
    let november = calculated_for(&w, w.entity, "2026-11").await;
    let save = |run: Uuid, input: RunEntryInput| {
        let (module, hr, meta) = (&w.module, &hr, &meta);
        async move { payroll::runs::add_entry(module, hr, meta, run, &input).await }
    };
    // The run is held, so both requests are on their way before either can store the entry.
    let mut held = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("SELECT id FROM payroll_runs WHERE id = $1 FOR UPDATE")
        .bind(october)
        .execute(&mut *held)
        .await
        .unwrap();
    let moment = std::time::Duration::from_millis(500);
    let key = Uuid::now_v7();
    let input = || {
        with_key(
            key,
            named(w.saudi, EntryKind::Deduction, "عجز الصندوق", 5_000),
        )
    };
    let mut one = Box::pin(save(october, input()));
    let mut two = Box::pin(save(october, input()));
    assert!(tokio::time::timeout(moment, &mut one).await.is_err());
    assert!(tokio::time::timeout(moment, &mut two).await.is_err());
    held.rollback().await.unwrap();
    let (one, two) = tokio::join!(one, two);
    assert_eq!(one.unwrap(), two.unwrap());
    assert_eq!(entries(&w, october).await.len(), 1);

    // Two runs do not share a lock: there the unique key decides.
    let key = Uuid::now_v7();
    let bonus = || with_key(key, entry(w.saudi, EntryKind::Addition, "BONUS", 5_000, 0));
    let mut held = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_run_entries (tenant_id, run_id, employee_id, kind, code, amount, idempotency_key) \
         VALUES ($1, $2, $3, 'ADDITION', 'BONUS', 5000, $4)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(october)
    .bind(w.saudi)
    .bind(key)
    .execute(&mut *held)
    .await
    .unwrap();
    let mut late = Box::pin(save(november, bonus()));
    assert!(tokio::time::timeout(moment, &mut late).await.is_err());
    held.commit().await.unwrap();
    let error = late.await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(error.details[0].code, "KEY_REUSED");
    assert!(entries(&w, november).await.is_empty());
    w.db.drop_database().await;
}

/// A key belongs to its company: the same one elsewhere is free, and nothing of ours is answered.
#[tokio::test]
async fn another_company_has_its_own_keys() {
    let w = world().await;
    let run = calculated_for(&w, w.entity, "2026-11").await;
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    let key = Uuid::now_v7();
    let mut tx = w.db.app_user().begin_tenant(&other).await.unwrap();
    let tenant = *other.tenant_id.as_uuid();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic Elsewhere') \
         RETURNING id",
    )
    .bind(tenant)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let employee: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, 'ELS01', 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $2) \
         RETURNING id",
    )
    .bind(tenant)
    .bind(entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let their_run = create_run(
        &w.module,
        &caller(&stranger),
        &meta(),
        &PayrollRunInput {
            legal_entity_id: entity,
            month: "2026-11".into(),
        },
    )
    .await
    .unwrap();

    let ours = add(
        &w,
        run,
        &with_key(
            key,
            entry(w.saudi, EntryKind::Deduction, "PHONE_BILL", 100, 0),
        ),
    )
    .await;
    let theirs = with_key(
        key,
        entry(employee, EntryKind::Deduction, "PHONE_BILL", 100, 0),
    );
    let stored = payroll::runs::add_entry(
        &w.module,
        &caller(&stranger),
        &meta(),
        their_run.id,
        &theirs,
    )
    .await
    .unwrap();
    assert_ne!(stored.id, ours.id);
    assert_eq!(stored.run_id, their_run.id);
    let error = payroll::runs::add_entry(&w.module, &caller(&stranger), &meta(), run, &theirs)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    w.db.drop_database().await;
}

/// q412-1: a late repeat of a save whose entry was deleted since does not bring the entry back.
#[tokio::test]
async fn a_repeat_after_the_delete_stores_nothing() {
    let w = world().await;
    let run = calculated_for(&w, w.entity, "2026-10").await;
    let other_run = calculated_for(&w, w.entity, "2026-11").await;
    let key = Uuid::now_v7();
    let item = || entry(w.saudi, EntryKind::Deduction, "PHONE_BILL", 5_000, 0);
    let delete = async |id: Uuid| {
        // Never changed: still its first version.
        payroll::runs::delete_entry(&w.module, &caller(&w.hr), &meta(), run, id, 1)
            .await
            .unwrap();
    };
    let first = add(&w, run, &with_key(key, item())).await;
    delete(first.id).await;
    reused_key(&w, run, &with_key(key, item())).await;
    reused_key(&w, other_run, &with_key(key, item())).await;
    assert!(entries(&w, run).await.is_empty());
    assert!(entries(&w, other_run).await.is_empty());

    // A new form (its own key) and a client without keys still save the same item.
    let second = add(&w, run, &with_key(Uuid::now_v7(), item())).await;
    let plain = add(&w, run, &item()).await;
    delete(plain.id).await;
    add(&w, run, &item()).await;
    assert_eq!(entries(&w, run).await.len(), 2);
    // Every deleted key is kept, not only the last one.
    delete(second.id).await;
    reused_key(&w, run, &with_key(key, item())).await;
    assert_eq!(entries(&w, run).await.len(), 1);
    w.db.drop_database().await;
}

/// q412-3: the database draws a code that the company has already: the save draws again.
#[tokio::test]
async fn a_taken_name_code_is_drawn_again() {
    let w = world().await;
    let run = calculated_for(&w, w.entity, "2026-11").await;
    // Every code comes twice: …0, …0, …1, …1.
    sqlx::raw_sql(
        "CREATE SEQUENCE test_name_codes; GRANT USAGE ON SEQUENCE test_name_codes TO app_user; \
         ALTER TABLE payroll_entry_names ALTER COLUMN code \
         SET DEFAULT 'NAME_' || lpad(((nextval('test_name_codes') - 1) / 2)::text, 16, '0')",
    )
    .execute(w.db.migrator())
    .await
    .unwrap();
    let deduction = |name: &str| named(w.saudi, EntryKind::Deduction, name, 100);
    let first = add(&w, run, &deduction("عجز الصندوق")).await;
    assert_eq!(first.code, "NAME_0000000000000000");
    let second = add(&w, run, &deduction("كسر زجاج")).await;
    assert_eq!(second.code, "NAME_0000000000000001");
    assert_eq!(second.name_ar.as_deref(), Some("كسر زجاج"));
    assert_eq!(entries(&w, run).await.len(), 2);

    // Always taken: it gives up, and nothing is stored.
    sqlx::raw_sql(
        "ALTER TABLE payroll_entry_names ALTER COLUMN code SET DEFAULT 'NAME_0000000000000000'",
    )
    .execute(w.db.migrator())
    .await
    .unwrap();
    let error = payroll::runs::add_entry(
        &w.module,
        &caller(&w.hr),
        &meta(),
        run,
        &deduction("بطاقة دخول"),
    )
    .await
    .unwrap_err();
    assert!(error.is_server_error());
    assert_eq!(entries(&w, run).await.len(), 2);
    let list = suggested(&w, &w.hr, EntryKind::Deduction, "").await;
    assert_eq!(remembered(&list).len(), 2);
    // A name the company has needs no new code.
    assert_eq!(add(&w, run, &deduction("كسر زجاج")).await.code, second.code);
    w.db.drop_database().await;
}

/// q412-2: names, keys and deleted keys are written by the api only. The worker reads; it keeps the
/// INSERT columns of the names table that the isolation suite's foreign-key probe (sql7) uses.
#[tokio::test]
async fn the_worker_changes_no_names_and_no_keys() {
    let w = world().await;
    for (role, writes) in [("app_user", true), ("app_worker", false)] {
        let found: (bool, bool, bool, bool, bool, bool) = sqlx::query_as(
            "SELECT has_table_privilege($1, 'payroll_entry_names', 'SELECT'), \
                    has_column_privilege($1, 'payroll_entry_names', 'name_en', 'INSERT') \
                        OR has_column_privilege($1, 'payroll_entry_names', 'match_key_en', 'INSERT'), \
                    has_any_column_privilege($1, 'payroll_entry_names', 'UPDATE'), \
                    has_column_privilege($1, 'payroll_run_entries', 'name_ar', 'INSERT') \
                        OR has_column_privilege($1, 'payroll_run_entries', 'name_en', 'INSERT'), \
                    has_column_privilege($1, 'payroll_run_entries', 'idempotency_key', 'INSERT'), \
                    has_column_privilege($1, 'payroll_runs', 'deleted_entry_keys', 'UPDATE')",
        )
        .bind(role)
        .fetch_one(w.db.migrator())
        .await
        .unwrap();
        assert_eq!(
            found,
            (true, writes, writes, writes, writes, writes),
            "{role}"
        );
    }
    w.db.drop_database().await;
}

// --- T-0170: the company's names, put in order -----------------------------------------------------

async fn company_names(w: &World) -> Vec<CompanyEntryName> {
    payroll::company_names::list(&w.module, &caller(&w.hr))
        .await
        .unwrap()
        .items
}

async fn change_name(
    w: &World,
    code: &str,
    patch: &CompanyEntryNamePatch,
) -> Result<CompanyEntryName, kernel::AppError> {
    payroll::company_names::update(&w.module, &caller(&w.hr), &meta(), code, patch).await
}

fn rename_to(name_ar: &str) -> CompanyEntryNamePatch {
    CompanyEntryNamePatch {
        name_ar: Some(name_ar.to_owned()),
        ..CompanyEntryNamePatch::default()
    }
}

fn stop(stopped: bool) -> CompanyEntryNamePatch {
    CompanyEntryNamePatch {
        stopped: Some(stopped),
        ..CompanyEntryNamePatch::default()
    }
}

fn first_refusal(error: &kernel::AppError) -> (ErrorCode, String) {
    let first = &error.details[0];
    (error.code, format!("{}:{}", first.field, first.code))
}

/// A rename reaches the open runs (entries at once, payslips with the next calculation) and nothing that
/// was sent for approval or locked: those payslips, columns, history months and entries keep the old name.
#[tokio::test]
async fn a_rename_reaches_open_runs_only() {
    let w = world().await;
    let hr = caller(&w.hr);
    let (old_name, new_name) = ("عجز الصندوق", "فرق الصندوق");
    let item = named(w.saudi, EntryKind::Deduction, old_name, 5_000);
    let locked = calculated_for(&w, w.entity, "2026-09").await;
    let code = add(&w, locked, &item).await.code;
    calculate(&w, locked).await;
    approve(&w, locked).await;
    lock(&w, locked).await;
    let sent = calculated_for(&w, w.entity, "2026-10").await;
    add(&w, sent, &item).await;
    calculate(&w, sent).await;
    payroll::runs::review(&w.module, &hr, &meta(), sent)
        .await
        .unwrap();
    let open = calculated_for(&w, w.entity, "2026-11").await;
    add(&w, open, &item).await;
    calculate(&w, open).await;
    // A run that does not use the name is left alone.
    let other = calculated_for(&w, w.other_entity, "2026-11").await;
    let frozen = [
        payslip_of(&w, locked, w.saudi).await,
        payslip_of(&w, sent, w.saudi).await,
    ];

    let changed = change_name(&w, &code, &rename_to(new_name)).await.unwrap();
    assert_eq!(
        (changed.code.as_str(), changed.name_ar.as_str()),
        (code.as_str(), new_name)
    );
    assert_eq!(changed.entry_count, 3);
    assert_eq!(changed.last_month.as_deref(), Some("2026-11"));

    for (run, before) in [locked, sent].into_iter().zip(&frozen) {
        assert_eq!(payslip_of(&w, run, w.saudi).await, *before);
        assert_eq!(before.component_names[0].name_ar, old_name);
        assert_eq!(entries(&w, run).await[0].name_ar.as_deref(), Some(old_name));
        let columns = payroll::columns::run_columns(&w.module, &hr, run)
            .await
            .unwrap()
            .columns;
        let column = columns.iter().find(|c| c.code == code).unwrap();
        assert_eq!(column.name_ar, old_name);
        assert!(!state(&w, run).await.1);
    }
    // The employee's own payslip (what he downloads) as well.
    let own = payroll::payslips::get_own(&w.module, &caller(&w.staff), locked)
        .await
        .unwrap();
    assert_eq!(own, frozen[0]);

    assert_eq!(
        entries(&w, open).await[0].name_ar.as_deref(),
        Some(new_name)
    );
    assert_review_refused(&w, open).await;
    assert_eq!(state(&w, other).await, (RunStatus::Calculated, false));
    let before = payslip_of(&w, open, w.saudi).await;
    calculate(&w, open).await;
    let after = payslip_of(&w, open, w.saudi).await;
    assert_eq!(after.component_names[0].name_ar, new_name);
    assert_eq!(after.net_amount, before.net_amount);
    let history = payroll::history::pay_history(&w.module, &hr, w.saudi, Some(2026))
        .await
        .unwrap();
    let shown: Vec<_> = history
        .months
        .iter()
        .map(|m| m.entries[0].name_ar.as_deref().unwrap())
        .collect();
    assert_eq!(shown, [new_name, old_name, old_name]);
    // The trail says that a name changed, not which words.
    assert_eq!(traces_of(&w, "payroll.entry_name.update").await, 1);
    assert_eq!(
        traces_of(&w, old_name).await + traces_of(&w, new_name).await,
        0
    );
    w.db.drop_database().await;
}

/// A stopped name is offered nowhere and refused for new entries; what has it stays, and it can be used
/// again.
#[tokio::test]
async fn a_stopped_name_takes_no_new_entries() {
    let w = world().await;
    let run = calculated(&w, "2026-11").await;
    let item = named(w.saudi, EntryKind::Deduction, "عجز الصندوق", 5_000);
    let code = add(&w, run, &item).await.code;
    calculate(&w, run).await;

    let stopped = change_name(&w, &code, &stop(true)).await.unwrap();
    assert!(stopped.stopped_at.is_some());
    // Nothing changed for the run: no new calculation, the line stays.
    assert_eq!(state(&w, run).await, (RunStatus::Calculated, false));
    assert_eq!(entries(&w, run).await.len(), 1);
    let offered = suggested(&w, &w.hr, EntryKind::Deduction, "عجز").await;
    assert!(remembered(&offered).is_empty());
    assert_eq!(company_names(&w).await, std::slice::from_ref(&stopped));
    for (input, field) in [
        (item.clone(), "name_ar"),
        (entry(w.saudi, EntryKind::Deduction, &code, 100, 0), "code"),
    ] {
        assert_eq!(
            refused_entry(&w, run, &input).await,
            (field.to_owned(), "NAME_STOPPED".to_owned())
        );
    }
    // The entry that has the name can still be corrected (T-0198).
    let kept = entries(&w, run).await.remove(0);
    let corrected = change(&w, &kept, new_amount(6_000)).await.unwrap();
    assert_eq!(corrected.amount, Some(Money::from_halalas(6_000)));
    assert_eq!(
        (&corrected.code, &corrected.name_ar),
        (&code, &kept.name_ar)
    );
    // Stopping it twice keeps the first moment and leaves no second audit row.
    assert_eq!(change_name(&w, &code, &stop(true)).await.unwrap(), stopped);
    assert_eq!(traces_of(&w, "payroll.entry_name.update").await, 1);

    let again = change_name(&w, &code, &stop(false)).await.unwrap();
    assert_eq!(again.stopped_at, None);
    assert_eq!(add(&w, run, &item).await.code, code);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_new_name_follows_the_rules_of_a_typed_one() {
    let w = world().await;
    let run = calculated(&w, "2026-11").await;
    let mut codes = Vec::new();
    for name in ["عجز الصندوق", "كسر جهاز"] {
        let input = named(w.saudi, EntryKind::Deduction, name, 100);
        codes.push(add(&w, run, &input).await.code);
    }
    let addition = named(w.saudi, EntryKind::Addition, "بدل تجريبي", 100);
    add(&w, run, &addition).await;
    for (name, expected) in [
        ("كسر  جِهاز", (ErrorCode::Conflict, "name_ar:NAME_TAKEN")),
        (
            "مخالفة مرورية",
            (ErrorCode::Conflict, "name_ar:LISTED_NAME"),
        ),
        (
            "التأخير",
            (ErrorCode::ValidationFailed, "name_ar:RESERVED_NAME"),
        ),
        (" ", (ErrorCode::ValidationFailed, "name_ar:REQUIRED")),
    ] {
        let error = change_name(&w, &codes[0], &rename_to(name))
            .await
            .unwrap_err();
        assert_eq!(
            first_refusal(&error),
            (expected.0, expected.1.to_owned()),
            "{name}"
        );
    }
    // A name of the other kind is another name.
    change_name(&w, &codes[0], &rename_to("بدل تجريبي"))
        .await
        .unwrap();
    let english = |name: &str| CompanyEntryNamePatch {
        name_en: Some(name.to_owned()),
        ..CompanyEntryNamePatch::default()
    };
    let with_english = change_name(&w, &codes[1], &english("Broken device"))
        .await
        .unwrap();
    assert_eq!(with_english.name_en.as_deref(), Some("Broken device"));
    assert_eq!(with_english.name_ar, "كسر جهاز");
    let offered = suggested(&w, &w.hr, EntryKind::Deduction, "broken").await;
    assert_eq!(remembered(&offered), ["كسر جهاز"]);
    let without = change_name(&w, &codes[1], &english("")).await.unwrap();
    assert_eq!(without.name_en, None);
    let unknown = change_name(&w, "NAME_0000000000000000", &stop(true))
        .await
        .unwrap_err();
    assert_eq!(unknown.code, ErrorCode::NotFound);
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_names_belong_to_one_company_and_to_those_who_run_payroll() {
    let w = world().await;
    let run = calculated(&w, "2026-11").await;
    let input = named(w.saudi, EntryKind::Deduction, "عجز الصندوق", 100);
    let code = add(&w, run, &input).await.code;
    let before = company_names(&w).await;
    for who in [&w.officer, &w.staff] {
        let who = caller(who);
        let listed = payroll::company_names::list(&w.module, &who)
            .await
            .unwrap_err();
        assert_eq!(listed.code, ErrorCode::Forbidden);
        let changed = payroll::company_names::update(&w.module, &who, &meta(), &code, &stop(true))
            .await
            .unwrap_err();
        assert_eq!(changed.code, ErrorCode::Forbidden);
    }
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    let stranger = caller(&stranger);
    let listed = payroll::company_names::list(&w.module, &stranger)
        .await
        .unwrap();
    assert!(listed.items.is_empty());
    let patch = CompanyEntryNamePatch {
        stopped: Some(true),
        ..rename_to("اسم آخر")
    };
    let changed = payroll::company_names::update(&w.module, &stranger, &meta(), &code, &patch)
        .await
        .unwrap_err();
    assert_eq!(changed.code, ErrorCode::NotFound);
    assert_eq!(company_names(&w).await, before);

    // 0044: the api may rename and stop, never change the code or the kind; the worker nothing. 0129: the api may delete
    // (a trigger refuses it for a name that was used, pay_items_db.rs).
    for (role, writes) in [("app_user", true), ("app_worker", false)] {
        let found: (bool, bool, bool, bool) = sqlx::query_as(
            "SELECT has_column_privilege($1, 'payroll_entry_names', 'name_ar', 'UPDATE'), \
                    has_column_privilege($1, 'payroll_entry_names', 'stopped_at', 'UPDATE'), \
                    has_column_privilege($1, 'payroll_entry_names', 'code', 'UPDATE') \
                        OR has_column_privilege($1, 'payroll_entry_names', 'kind', 'UPDATE'), \
                    has_table_privilege($1, 'payroll_entry_names', 'DELETE')",
        )
        .bind(role)
        .fetch_one(w.db.migrator())
        .await
        .unwrap();
        assert_eq!(found, (writes, writes, false, writes), "{role}");
        // 0054: so are the link of a joined name and the legal basis; none of them is inserted.
        for column in ["joined_into", "legal_basis", "legal_basis_note"] {
            let found: (bool, bool) = sqlx::query_as(
                "SELECT has_column_privilege($1, 'payroll_entry_names', $2, 'UPDATE'), \
                        has_column_privilege($1, 'payroll_entry_names', $2, 'INSERT')",
            )
            .bind(role)
            .bind(column)
            .fetch_one(w.db.migrator())
            .await
            .unwrap();
            assert_eq!(found, (writes, false), "{role} {column}");
        }
    }
    w.db.drop_database().await;
}

/// A rename and a new entry at the same moment wait for each other: no deadlock, and the run is marked.
#[tokio::test]
async fn a_rename_and_a_new_entry_at_once_both_hold() {
    let w = world().await;
    let run = calculated(&w, "2026-11").await;
    let first = named(w.saudi, EntryKind::Deduction, "عجز الصندوق", 100);
    let code = add(&w, run, &first).await.code;
    for round in 0..5 {
        calculate(&w, run).await;
        let by_code = entry(w.expat, EntryKind::Deduction, &code, 100 + round, 0);
        let name = format!("فرق الصندوق {round}");
        let patch = rename_to(&name);
        let (saved, renamed) = tokio::join!(add(&w, run, &by_code), change_name(&w, &code, &patch));
        assert_eq!(saved.code, code);
        assert_eq!(renamed.unwrap().name_ar, name);
        assert_eq!(state(&w, run).await, (RunStatus::Calculated, true));
        for item in entries(&w, run).await {
            assert_eq!(item.name_ar.as_deref(), Some(name.as_str()));
        }
    }
    w.db.drop_database().await;
}

// --- T-0170: joining two names, and what allows a deduction -----------------------------------------

async fn look_at_join(
    w: &World,
    code: &str,
    into: &str,
) -> Result<EntryNameJoinPreview, kernel::AppError> {
    payroll::name_join::preview(&w.module, &caller(&w.hr), code, into).await
}

async fn join_names(
    w: &World,
    code: &str,
    into: &str,
    check: &str,
) -> Result<EntryNamesJoined, kernel::AppError> {
    let input = EntryNameJoinInput {
        into: into.to_owned(),
        check: check.to_owned(),
    };
    payroll::name_join::join(&w.module, &caller(&w.hr), &meta(), code, &input).await
}

/// (name it points to, before, after) of the audit rows of one action, oldest first.
async fn name_audits(
    w: &World,
    action: &str,
) -> Vec<(Option<Uuid>, serde_json::Value, serde_json::Value)> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows = sqlx::query_as(
        "SELECT entity_id, before_data, after_data FROM audit_events WHERE action = $1 \
           AND entity_type = 'payroll_entry_name' ORDER BY occurred_at, id",
    )
    .bind(action)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    rows
}

async fn name_id(w: &World, code: &str) -> Option<Uuid> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let id = sqlx::query_scalar("SELECT id FROM payroll_entry_names WHERE code = $1")
        .bind(code)
        .fetch_optional(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    id
}

/// Looks at the effect and joins.
async fn joined(w: &World, code: &str, into: &str) -> EntryNamesJoined {
    let shown = look_at_join(w, code, into).await.unwrap();
    join_names(w, code, into, &shown.check).await.unwrap()
}

/// Entries of open runs take the other name; a locked and a sent run keep everything; the sent one
/// follows only when it is opened again. No amount moves.
#[tokio::test]
async fn joining_two_names_reaches_open_runs_only() {
    let w = world().await;
    let hr = caller(&w.hr);
    let (old_name, new_name) = ("عجز الصندوق", "فرق الصندوق");
    let old = named(w.saudi, EntryKind::Deduction, old_name, 5_000);
    let locked = calculated_for(&w, w.entity, "2026-09").await;
    let from = add(&w, locked, &old).await.code;
    calculate(&w, locked).await;
    approve(&w, locked).await;
    lock(&w, locked).await;
    let sent = calculated_for(&w, w.entity, "2026-10").await;
    add(&w, sent, &old).await;
    calculate(&w, sent).await;
    let approval = payroll::runs::review(&w.module, &hr, &meta(), sent)
        .await
        .unwrap()
        .approval_request_id
        .unwrap();
    let open = calculated_for(&w, w.entity, "2026-11").await;
    add(&w, open, &old).await;
    add(
        &w,
        open,
        &named(w.no_contract, EntryKind::Deduction, old_name, 700),
    )
    .await;
    let into = add(
        &w,
        open,
        &named(w.no_contract, EntryKind::Deduction, new_name, 800),
    )
    .await
    .code;
    calculate(&w, open).await;
    let frozen = [
        payslip_of(&w, locked, w.saudi).await,
        payslip_of(&w, sent, w.saudi).await,
    ];
    let before = payslip_of(&w, open, w.saudi).await;
    let names = company_names(&w).await;

    let shown = look_at_join(&w, &from, &into).await.unwrap();
    assert_eq!((shown.moving_entries, shown.staying_entries), (2, 2));
    let runs: Vec<_> = shown
        .runs
        .iter()
        .map(|r| {
            (
                r.month.as_str(),
                r.status,
                r.moves,
                r.entry_count,
                r.employees_with_both,
            )
        })
        .collect();
    assert_eq!(
        runs,
        [
            ("2026-11", RunStatus::Calculated, true, 2, 1),
            ("2026-10", RunStatus::Reviewed, false, 1, 0),
            ("2026-09", RunStatus::Locked, false, 1, 0),
        ]
    );
    // Looking wrote nothing, and what is joined is what was shown.
    assert_eq!(company_names(&w).await, names);
    assert_eq!(state(&w, open).await, (RunStatus::Calculated, false));
    add(
        &w,
        open,
        &named(w.expat, EntryKind::Deduction, old_name, 100),
    )
    .await;
    calculate(&w, open).await;
    let error = join_names(&w, &from, &into, &shown.check)
        .await
        .unwrap_err();
    assert_eq!(
        first_refusal(&error),
        (ErrorCode::Conflict, "check:CHANGED".to_owned())
    );
    assert_eq!(company_names(&w).await[0].joined_into, None);

    let result = joined(&w, &from, &into).await;
    assert_eq!((result.moved_entries, result.runs_to_calculate), (3, 1));
    assert_eq!(result.from.joined_into.as_deref(), Some(into.as_str()));
    assert!(result.from.stopped_at.is_some());
    assert_eq!((result.from.entry_count, result.into.entry_count), (2, 4));
    // The answer got lost and it is sent again.
    let again = join_names(&w, &from, &into, &shown.check).await.unwrap();
    assert_eq!((again.moved_entries, again.into), (0, result.into));

    for item in entries(&w, open).await {
        assert_eq!(
            (item.code.as_str(), item.name_ar.as_deref()),
            (into.as_str(), Some(new_name))
        );
    }
    assert_review_refused(&w, open).await;
    calculate(&w, open).await;
    let after = payslip_of(&w, open, w.saudi).await;
    assert_eq!(after.net_amount, before.net_amount);
    assert_eq!(amount(&after, &into), Some(5_000));
    assert_eq!(after.component_names[0].name_ar, new_name);

    let as_before = async |run: Uuid, payslip: &Payslip| {
        assert_eq!(payslip_of(&w, run, w.saudi).await, *payslip);
        let kept = entries(&w, run).await.remove(0);
        assert_eq!(
            (kept.code.as_str(), kept.name_ar.as_deref()),
            (from.as_str(), Some(old_name))
        );
        let columns = payroll::columns::run_columns(&w.module, &hr, run)
            .await
            .unwrap()
            .columns;
        let column = columns.iter().find(|c| c.code == from).unwrap();
        assert_eq!(column.name_ar, old_name);
        assert!(!state(&w, run).await.1);
    };
    as_before(locked, &frozen[0]).await;
    as_before(sent, &frozen[1]).await;

    // Over the months it is one item: the same amount in October and November is no difference.
    let compared = payroll::payslips::comparison(&w.module, &hr, open)
        .await
        .unwrap();
    let saudi = compared
        .items
        .iter()
        .find(|item| item.employee_id == w.saudi)
        .unwrap();
    for code in [&from, &into] {
        assert!(!saudi.changed_codes.contains(code));
    }

    // The old name finds the new one, typed or by its code; it is offered nowhere.
    let offered = suggested(&w, &w.hr, EntryKind::Deduction, "عجز").await;
    assert_eq!(remembered(&offered), [new_name]);
    let typed = add(
        &w,
        open,
        &named(w.saudi, EntryKind::Deduction, " عجز  الصندوق", 10),
    )
    .await;
    let picked = add(
        &w,
        open,
        &entry(w.saudi, EntryKind::Deduction, &from, 20, 0),
    )
    .await;
    for item in [&typed, &picked] {
        assert_eq!(
            (item.code.as_str(), item.name_ar.as_deref()),
            (into.as_str(), Some(new_name))
        );
    }

    // October comes back: it must be calculated, and its entries follow then.
    owner_decides(&w, approval, Decision::Return).await.unwrap();
    drain(&w).await;
    assert_review_refused(&w, sent).await;
    assert_eq!(
        entries(&w, sent).await[0].name_ar.as_deref(),
        Some(new_name)
    );
    calculate(&w, sent).await;
    assert_eq!(entries(&w, sent).await[0].code, into);
    let october = payslip_of(&w, sent, w.saudi).await;
    assert_eq!(october.net_amount, frozen[1].net_amount);
    assert_eq!(amount(&october, &into), Some(5_000));
    payroll::runs::review(&w.module, &hr, &meta(), sent)
        .await
        .unwrap();
    as_before(locked, &frozen[0]).await;

    // Once for the join, once for October; the trail has codes, not words.
    assert_eq!(traces_of(&w, "payroll.entry_name.join").await, 2);
    let trail = name_audits(&w, "payroll.entry_name.join").await;
    assert_eq!(trail.len(), 1);
    assert_eq!(trail[0].0, name_id(&w, &from).await);
    assert_eq!(trail[0].2["joined_into"], into);
    assert_eq!(trail[0].2["moved_entries"], 3);
    assert_eq!(
        traces_of(&w, old_name).await + traces_of(&w, new_name).await,
        0
    );
    w.db.drop_database().await;
}

/// An approved run is locked as it is: a join changes nothing of its pay.
#[tokio::test]
async fn a_join_does_not_hold_up_an_approved_run() {
    let w = world().await;
    let run = calculated_for(&w, w.entity, "2026-11").await;
    let item = |name: &str| named(w.saudi, EntryKind::Deduction, name, 5_000);
    let from = add(&w, run, &item("عجز الصندوق")).await.code;
    let into = add(&w, run, &item("فرق الصندوق")).await.code;
    calculate(&w, run).await;
    approve(&w, run).await;
    let payslip = payslip_of(&w, run, w.saudi).await;
    assert_eq!(joined(&w, &from, &into).await.moved_entries, 0);
    lock(&w, run).await;
    let mut locked = payslip_of(&w, run, w.saudi).await;
    // The lock adds one thing beside the payslip: the salary is now due (T-0150).
    let payment = locked.payment.take().unwrap();
    assert_eq!(payment.status, payroll::payments::SalaryPaymentStatus::Due);
    assert_eq!(locked, payslip);
    w.db.drop_database().await;
}

#[tokio::test]
async fn what_cannot_be_joined_is_refused() {
    let w = world().await;
    let run = calculated(&w, "2026-11").await;
    let mut codes = Vec::new();
    for name in ["عجز الصندوق", "فرق الصندوق", "نقص الصندوق"] {
        let input = named(w.saudi, EntryKind::Deduction, name, 100);
        codes.push(add(&w, run, &input).await.code);
    }
    let [a, b, c] = [0, 1, 2].map(|at: usize| codes[at].as_str());
    let addition = named(w.saudi, EntryKind::Addition, "عجز الصندوق", 100);
    let addition = add(&w, run, &addition).await.code;
    let invalid = |detail: &str| (ErrorCode::ValidationFailed, detail.to_owned());
    let conflict = |detail: &str| (ErrorCode::Conflict, detail.to_owned());
    let refused = async |code: &str, into: &str, expected: (ErrorCode, String)| {
        let looked = look_at_join(&w, code, into).await.unwrap_err();
        assert_eq!(first_refusal(&looked), expected);
        let tried = join_names(&w, code, into, "").await.unwrap_err();
        assert_eq!(first_refusal(&tried), expected);
    };
    refused(a, a, invalid("into:SAME_NAME")).await;
    refused(a, &addition, invalid("into:OTHER_KIND")).await;
    refused(a, "NAME_0000000000000000", invalid("into:NOT_FOUND")).await;
    let unknown = look_at_join(&w, "NAME_0000000000000000", a)
        .await
        .unwrap_err();
    assert_eq!(unknown.code, ErrorCode::NotFound);
    change_name(&w, b, &stop(true)).await.unwrap();
    refused(a, b, conflict("into:NAME_STOPPED")).await;
    change_name(&w, b, &stop(false)).await.unwrap();

    // a → b, then b → c: both are c now. A stopped name may go.
    change_name(&w, a, &stop(true)).await.unwrap();
    joined(&w, a, b).await;
    refused(a, c, conflict("code:NAME_JOINED")).await;
    refused(c, a, conflict("into:NAME_JOINED")).await;
    joined(&w, b, c).await;
    for name in company_names(&w).await {
        let expected = [a, b].contains(&name.code.as_str()).then_some(c);
        assert_eq!(name.joined_into.as_deref(), expected, "{}", name.code);
    }
    let typed = named(w.saudi, EntryKind::Deduction, "عجز الصندوق", 100);
    assert_eq!(add(&w, run, &typed).await.code, c);

    // A joined name is done: no change, no use again, and its words stay taken.
    for patch in [stop(false), rename_to("اسم جديد")] {
        let error = change_name(&w, a, &patch).await.unwrap_err();
        assert_eq!(first_refusal(&error), conflict("code:NAME_JOINED"));
    }
    let error = change_name(&w, c, &rename_to("عجز الصندوق"))
        .await
        .unwrap_err();
    assert_eq!(first_refusal(&error), conflict("name_ar:NAME_TAKEN"));

    // Another right, another company.
    let officer = payroll::name_join::preview(&w.module, &caller(&w.officer), a, c)
        .await
        .unwrap_err();
    assert_eq!(officer.code, ErrorCode::Forbidden);
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    let stranger = payroll::name_join::preview(&w.module, &caller(&stranger), &addition, c)
        .await
        .unwrap_err();
    assert_eq!(stranger.code, ErrorCode::NotFound);

    // 0054: the database keeps the links one step deep, inside one kind, and for good.
    for (statement, code, into) in [
        (
            "UPDATE payroll_entry_names SET joined_into = $2, stopped_at = now() WHERE code = $1",
            &addition,
            c,
        ),
        (
            "UPDATE payroll_entry_names SET joined_into = $2, stopped_at = now() WHERE code = $1",
            &codes[2],
            addition.as_str(),
        ),
        (
            "UPDATE payroll_entry_names SET joined_into = $2 WHERE code = $1",
            &codes[0],
            b,
        ),
        (
            "UPDATE payroll_entry_names SET joined_into = NULLIF($2, $2) WHERE code = $1",
            &codes[0],
            b,
        ),
        (
            "UPDATE payroll_entry_names SET stopped_at = NULL WHERE code = $1 AND $2 <> ''",
            &codes[0],
            b,
        ),
    ] {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let error = sqlx::query(statement)
            .bind(code)
            .bind(into)
            .execute(&mut *tx)
            .await
            .unwrap_err();
        let error = error.as_database_error().unwrap();
        assert_eq!(error.code().as_deref(), Some("23514"), "{statement}");
        tx.rollback().await.unwrap();
    }
    w.db.drop_database().await;
}

/// A join and a new entry at the same moment wait for each other: whichever is first, the entry ends
/// with the name that stays.
#[tokio::test]
async fn a_join_and_a_new_entry_at_once_both_hold() {
    let w = world().await;
    let run = calculated(&w, "2026-11").await;
    let into = named(w.saudi, EntryKind::Deduction, "فرق الصندوق", 100);
    let into = add(&w, run, &into).await.code;
    for round in 0..5 {
        let name = format!("عجز الصندوق {round}");
        let input = named(w.saudi, EntryKind::Deduction, &name, 100);
        let from = add(&w, run, &input).await.code;
        calculate(&w, run).await;
        let shown = look_at_join(&w, &from, &into).await.unwrap();
        let (saved, tried) = tokio::join!(
            add(&w, run, &input),
            join_names(&w, &from, &into, &shown.check)
        );
        match tried {
            Ok(_) => assert_eq!(saved.code, into),
            // The entry was first: the effect is another one.
            Err(error) => {
                assert_eq!(first_refusal(&error).1, "check:CHANGED");
                joined(&w, &from, &into).await;
            }
        }
        assert_eq!(state(&w, run).await, (RunStatus::Calculated, true));
        assert!(entries(&w, run).await.iter().all(|e| e.code == into));
    }
    w.db.drop_database().await;
}

fn basis(
    legal_basis: Option<DeductionBasis>,
    legal_basis_note: Option<&str>,
) -> CompanyEntryNamePatch {
    CompanyEntryNamePatch {
        legal_basis: Some(legal_basis),
        legal_basis_note: legal_basis_note.map(str::to_owned),
        ..CompanyEntryNamePatch::default()
    }
}

/// The basis is a record with a warning beside the entries: it refuses no entry and moves no amount.
#[tokio::test]
async fn a_deduction_name_says_what_allows_it() {
    let w = world().await;
    let hr = caller(&w.hr);
    let run = calculated(&w, "2026-11").await;
    let first = named(w.saudi, EntryKind::Deduction, "عجز الصندوق", 5_000);
    let first = add(&w, run, &first).await;
    let addition = named(w.saudi, EntryKind::Addition, "بدل تجريبي", 100);
    let addition = add(&w, run, &addition).await;
    // A listed type has no warning: the system does not say what allows it.
    add(
        &w,
        run,
        &entry(w.saudi, EntryKind::Deduction, "TRAFFIC_FINE", 100, 0),
    )
    .await;
    calculate(&w, run).await;
    let payslip = payslip_of(&w, run, w.saudi).await;
    let warned = async || {
        payroll::runs::list_entries(&w.module, &hr, run)
            .await
            .unwrap()
            .legal_warnings
    };
    let gap = |gap: LegalGap| {
        [EntryLegalWarning {
            entry_id: first.id,
            gap,
            amount: None,
            limit: None,
        }]
    };
    assert_eq!(warned().await, gap(LegalGap::BasisMissing));

    let note = "synthetic judgment 7";
    let consent = Some(DeductionBasis::WrittenConsent);
    let court = Some(DeductionBasis::CourtOrder);
    for (code, patch, expected) in [
        (
            &addition.code,
            basis(consent, None),
            "legal_basis:NOT_ALLOWED",
        ),
        (
            &first.code,
            CompanyEntryNamePatch {
                legal_basis_note: Some(note.to_owned()),
                ..CompanyEntryNamePatch::default()
            },
            "legal_basis:REQUIRED",
        ),
        (
            &first.code,
            basis(court, Some(&"x".repeat(501))),
            "legal_basis_note:TOO_LONG",
        ),
    ] {
        let error = change_name(&w, code, &patch).await.unwrap_err();
        assert_eq!(
            first_refusal(&error),
            (ErrorCode::ValidationFailed, expected.to_owned())
        );
    }

    let named = change_name(&w, &first.code, &basis(consent, None))
        .await
        .unwrap();
    assert_eq!(
        (named.legal_basis, &named.legal_basis_note),
        (consent, &None)
    );
    assert_eq!(warned().await, gap(LegalGap::ConsentFileMissing));
    let named = change_name(&w, &first.code, &basis(court, Some(note)))
        .await
        .unwrap();
    assert_eq!(
        (named.legal_basis, named.legal_basis_note.as_deref()),
        (court, Some(note))
    );
    assert!(warned().await.is_empty());
    // A rename leaves it alone, and the basis alone asks for no calculation.
    assert_eq!(state(&w, run).await, (RunStatus::Calculated, false));
    assert_eq!(payslip_of(&w, run, w.saudi).await, payslip);
    let renamed = change_name(&w, &first.code, &rename_to("فرق الصندوق"))
        .await
        .unwrap();
    assert_eq!(renamed.legal_basis, court);
    let without = change_name(&w, &first.code, &basis(None, None))
        .await
        .unwrap();
    assert_eq!(
        (without.legal_basis, without.legal_basis_note),
        (None, None)
    );
    assert_eq!(warned().await, gap(LegalGap::BasisMissing));
    // Each of the four changes is in the trail and points to the name. An audit row keeps changed fields only,
    // so the rename does not repeat the basis.
    let trail = name_audits(&w, "payroll.entry_name.update").await;
    let of_name = name_id(&w, &first.code).await;
    assert!(of_name.is_some() && trail.iter().all(|(id, _, _)| *id == of_name));
    let bases: Vec<_> = trail
        .iter()
        .map(|(_, before, after)| {
            (
                before.get("legal_basis").cloned(),
                after.get("legal_basis").cloned(),
                after["renamed"] == true,
            )
        })
        .collect();
    let null = serde_json::Value::Null;
    let (agreed, judged) = (
        serde_json::json!("WRITTEN_CONSENT"),
        serde_json::json!("COURT_ORDER"),
    );
    assert_eq!(
        bases,
        [
            (Some(null.clone()), Some(agreed.clone()), false),
            (Some(agreed), Some(judged.clone()), false),
            (None, None, true),
            (Some(judged), Some(null), false),
        ]
    );
    assert_eq!(traces_of(&w, note).await, 0);

    // Without any basis the run is still sent; a closed run asks for nothing.
    calculate(&w, run).await;
    payroll::runs::review(&w.module, &hr, &meta(), run)
        .await
        .unwrap();
    assert!(warned().await.is_empty());
    w.db.drop_database().await;
}

/// Above a special limit of the law is a hint with the figures: at the limit there is none, nothing is
/// refused, and the payslip is the same with and without it.
#[tokio::test]
async fn a_deduction_above_a_special_limit_is_a_hint() {
    let w = world().await;
    let hr = caller(&w.hr);
    // October has no punches: the wage due is the full 13,000.
    let run = calculated_for(&w, w.entity, "2026-10").await;
    let of_name = |name: &str, amount: i64| named(w.saudi, EntryKind::Deduction, name, amount);
    let loan = add(&w, run, &of_name("سداد تجريبي", 130_000)).await;
    let court = add(&w, run, &of_name("حكم تجريبي", 300_000)).await;
    let damage = entry(w.saudi, EntryKind::Deduction, "DAMAGE_OR_LOSS", 216_666, 0);
    let damage = add(&w, run, &damage).await;
    for (name, allowed_by) in [
        (&loan.code, DeductionBasis::EmployerLoan),
        (&court.code, DeductionBasis::CourtOrder),
    ] {
        change_name(&w, name, &basis(Some(allowed_by), None))
            .await
            .unwrap();
    }
    let hints = async || {
        let list = payroll::runs::list_entries(&w.module, &hr, run)
            .await
            .unwrap();
        list.legal_warnings
            .into_iter()
            .map(|h| {
                (
                    h.entry_id,
                    h.gap,
                    h.amount.map(Money::halalas),
                    h.limit.map(Money::halalas),
                )
            })
            .collect::<Vec<_>>()
    };
    calculate(&w, run).await;
    let before = payslip_of(&w, run, w.saudi).await;
    assert_eq!(before.gross_amount.halalas(), 1_300_000);
    assert!(hints().await.is_empty());

    // A second loan entry is a deduction of its own; court debts and damages count together.
    let second_loan = add(&w, run, &of_name("سداد تجريبي", 130_001)).await;
    let second_court = add(&w, run, &of_name("حكم تجريبي", 25_001)).await;
    let little = entry(w.saudi, EntryKind::Deduction, "DAMAGE_OR_LOSS", 1, 0);
    let little = add(&w, run, &little).await;
    // Nobody without a wage is compared with anything.
    add(
        &w,
        run,
        &RunEntryInput {
            employee_id: w.no_contract,
            ..of_name("سداد تجريبي", 999_999)
        },
    )
    .await;
    calculate(&w, run).await;
    let (court_hint, damage_hint) = (
        LegalGap::CourtDebtAboveQuarter,
        LegalGap::DamageAboveFiveDays,
    );
    assert_eq!(
        hints().await,
        [
            (court.id, court_hint, Some(325_001), Some(325_000)),
            (damage.id, damage_hint, Some(216_667), Some(216_666)),
            (
                second_loan.id,
                LegalGap::LoanAboveTenth,
                Some(130_001),
                Some(130_000)
            ),
            (second_court.id, court_hint, Some(325_001), Some(325_000)),
            (little.id, damage_hint, Some(216_667), Some(216_666)),
        ]
    );
    // Every amount is taken as it was typed.
    let after = payslip_of(&w, run, w.saudi).await;
    assert_eq!(
        after.deduction_amount.halalas() - before.deduction_amount.halalas(),
        130_001 + 25_001 + 1
    );
    // Together they are above half of the wage, so only a court lets them be sent (T-0229).
    let decision = payroll::deduction_limit::CourtDecisionInput {
        reference: "SYN-1".into(),
        decided_on: CivilDate::from_ymd(2026, 1, 1).unwrap(),
        month_amount: None,
        share_bp: Some(7_500),
    };
    payroll::deduction_limit::create_court_decision(&w.module, &hr, &meta(), w.saudi, &decision)
        .await
        .unwrap();
    payroll::runs::review(&w.module, &hr, &meta(), run)
        .await
        .unwrap();
    assert!(hints().await.is_empty());
    w.db.drop_database().await;
}

// --- T-0198: the payslips of a run in one file -----------------------------------------------------

async fn payslips_file(
    w: &World,
    who: &Principal,
    run: Uuid,
    employee_ids: Option<Vec<Uuid>>,
) -> Result<payroll::payslip_pdf::PayslipPdf, kernel::AppError> {
    payroll::payslips::pdf_many(
        &w.module,
        &caller(who),
        &meta(),
        run,
        &payroll::payslips::PayslipsPdfInput {
            employee_ids,
            language: None,
        },
    )
    .await
}

/// The audit rows of payslip files: (how many payslips, the whole run?, the employees).
async fn file_audits(w: &World, run: Uuid) -> Vec<(i64, bool, Vec<Uuid>)> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT after_data FROM audit_events WHERE action = 'payroll.payslip.download_many' AND entity_id = $1 \
         ORDER BY occurred_at, id",
    )
    .bind(run)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    rows.into_iter()
        .map(|row| {
            (
                row["payslip_count"].as_i64().unwrap(),
                row["whole_run"].as_bool().unwrap(),
                serde_json::from_value(row["employee_ids"].clone()).unwrap(),
            )
        })
        .collect()
}

#[tokio::test]
async fn the_payslips_of_a_run_print_in_one_file_for_everyone_or_a_selection() {
    let w = world().await;
    let run = calculated_for(&w, w.entity, "2026-11").await;
    let in_order: Vec<Uuid> = payroll::payslips::list(
        &w.module,
        &caller(&w.hr),
        run,
        &PageRequest::new(None, None).unwrap(),
    )
    .await
    .unwrap()
    .items
    .iter()
    .map(|slip| slip.employee_id)
    .collect();
    assert!(in_order.len() > 2);

    // q440-1: one file per company at a time; nothing is made or audited meanwhile. Only this test makes
    // such files: the server's limit is one for the whole test process.
    let held = payroll::payslip_pdf::place(w.tenant.tenant_id.as_uuid()).unwrap();
    let error = payslips_file(&w, &w.hr, run, None).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::RateLimited);
    assert_eq!(error.details[0].field, "employee_ids");
    assert_eq!(error.details[0].code, "BUSY");
    assert!(file_audits(&w, run).await.is_empty());
    drop(held);

    let all = payslips_file(&w, &w.hr, run, None).await.unwrap();
    assert!(all.bytes.starts_with(b"%PDF-"));
    assert_eq!(
        all.file_name,
        format!("payslips-2026-11-{}.pdf", in_order.len())
    );
    // A repeated person is printed once; the order is that of the run, not of the request.
    let two = payslips_file(&w, &w.officer, run, Some(vec![w.saudi, w.expat, w.saudi]))
        .await
        .unwrap();
    assert_eq!(two.file_name, "payslips-2026-11-2.pdf");
    let one = payslips_file(&w, &w.hr, run, Some(vec![w.expat]))
        .await
        .unwrap();
    assert!(one.file_name.starts_with("payslip-2026-11-PS-"));
    let chosen = |ids: &[Uuid]| -> Vec<Uuid> {
        in_order
            .iter()
            .copied()
            .filter(|id| ids.contains(id))
            .collect()
    };
    assert_eq!(
        file_audits(&w, run).await,
        [
            (
                i64::try_from(in_order.len()).unwrap(),
                true,
                in_order.clone()
            ),
            (2, false, chosen(&[w.saudi, w.expat])),
            (1, false, vec![w.expat]),
        ]
    );
    w.db.drop_database().await;
}

// --- T-0280 S3l: a deduction of the company with the name of a line of the system --------------------

/// Typed by hand, absence is taken from the wage due and never makes it smaller, as the real one does; social insurance typed by hand
/// is not the employee's share. On the payslip, the run, the file and a correction the two lines have two names.
#[tokio::test]
async fn absence_and_insurance_by_hand_stay_apart_from_the_ones_of_the_system() {
    use payroll::corrections::{
        PayslipCorrectedLine, PayslipCorrectionDraft, PayslipCorrectionStart,
    };

    let w = world().await;
    let hr = caller(&w.hr);
    let run = calculated_for(&w, w.entity, "2026-11").await;
    // One day of real absence. Half of the wage due is the room for everything else.
    let before = payslip_of(&w, run, w.saudi).await;
    assert_eq!(amount(&before, "ABSENCE"), Some(43_333));
    let limit = before.facts.deduction_limit.unwrap();
    assert_eq!((limit.taken, limit.statutory), (121_875, 121_875));

    let typed = |name: &str, amount| named(w.saudi, EntryKind::Deduction, name, amount);
    let insurance = add(&w, run, &typed("التأمينات الاجتماعية", 1_001)).await;
    let room = limit.half - limit.taken - 1_001;
    let absence = add(&w, run, &typed("الغياب", room)).await;
    calculate(&w, run).await;
    let stops = async || {
        payroll::sending::of_run(&w.module, &caller(&w.officer), run)
            .await
            .unwrap()
            .items
    };
    let slip = payslip_of(&w, run, w.saudi).await;
    let now = slip.facts.deduction_limit.unwrap();
    assert_eq!((now.wage_due, now.half), (limit.wage_due, limit.half));
    assert_eq!((now.taken, now.statutory), (limit.half, 121_875));
    assert!(stops().await.is_empty());
    let change = |amount, version| payroll::runs::RunEntryUpdate {
        expected_version: version,
        amount: Some(Money::from_halalas(amount)),
        ..Default::default()
    };
    let more = payroll::runs::update_entry(
        &w.module,
        &hr,
        &meta(),
        run,
        absence.id,
        &change(room + 1, absence.version),
    )
    .await
    .unwrap();
    calculate(&w, run).await;
    let found = stops().await;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].over_by, Some(Money::from_halalas(1)));
    assert!(found[0].entries.iter().any(|e| e.entry_id == absence.id));

    // Back to a small amount. Two lines each, two names.
    payroll::runs::update_entry(
        &w.module,
        &hr,
        &meta(),
        run,
        absence.id,
        &change(5_000, more.version),
    )
    .await
    .unwrap();
    calculate(&w, run).await;
    let slip = payslip_of(&w, run, w.saudi).await;
    assert_eq!(amount(&slip, "ABSENCE"), Some(43_333));
    assert_eq!(amount(&slip, &absence.code), Some(5_000));
    assert_eq!(
        slip.social_insurance
            .clone()
            .unwrap()
            .employee_share
            .halalas(),
        121_875
    );
    let columns = payroll::columns::run_columns(&w.module, &hr, run)
        .await
        .unwrap()
        .columns;
    let name = |code: &str| {
        let column = columns.iter().find(|column| column.code == code).unwrap();
        column.name_ar.clone()
    };
    assert_eq!(name("ABSENCE"), "غياب");
    assert_eq!(name(&absence.code), "الغياب (يدوي)");
    assert_eq!(name(&insurance.code), "التأمينات الاجتماعية (يدوي)");

    // The file: the column of social insurance and its total have the share alone.
    let asked = serde_json::json!([
        { "column": "GOSI" },
        { "column": "DEDUCTIONS" },
        { "column": "ITEM", "code": insurance.code, "kind": "DEDUCTION" },
    ]);
    let rows = table_file(&w, &w.officer, run, vec![w.saudi], asked)
        .await
        .unwrap();
    let riyals = |halalas: i64| calamine::Data::Float(halalas as f64 / 100.0);
    let head = rows
        .iter()
        .position(|row| row[0] == calamine::Data::String("Employee number".to_owned()))
        .unwrap();
    assert!(
        rows[head][4]
            .to_string()
            .ends_with("التأمينات الاجتماعية (يدوي)")
    );
    for row in [&rows[head + 1], &rows[head + 2]] {
        assert_eq!(row[2], riyals(121_875));
        assert_eq!(row[3], riyals(slip.deduction_amount.halalas() - 121_875));
        assert_eq!(row[4], riyals(1_001));
    }

    // The absence of the system was wrong: the correction gives it back and leaves the one typed by hand.
    approve(&w, run).await;
    lock(&w, run).await;
    let draft = PayslipCorrectionDraft {
        start_from: Some(PayslipCorrectionStart::Data),
        keep: None,
        lines: Some(vec![PayslipCorrectedLine {
            code: "ABSENCE".to_owned(),
            days: Some(0),
            minutes: None,
            amount: None,
        }]),
    };
    let figures = payroll::corrections::preview(&w.module, &hr, run, w.saudi, &draft)
        .await
        .unwrap()
        .figures;
    let line = |code: &str| {
        let line = figures.lines.iter().find(|line| line.code == code).unwrap();
        (line.name_ar.as_str(), line.difference.halalas())
    };
    assert_eq!(line("ABSENCE"), ("غياب", 43_333));
    assert_eq!(line(&absence.code), ("الغياب (يدوي)", 0));
    assert_eq!(line(&insurance.code), ("التأمينات الاجتماعية (يدوي)", 0));
    assert_eq!(figures.net_difference.halalas(), 43_333);
    w.db.drop_database().await;
}

// --- T-0201: the salary table as Excel -------------------------------------------------------------

async fn table_file(
    w: &World,
    who: &Principal,
    run: Uuid,
    employee_ids: Vec<Uuid>,
    columns: serde_json::Value,
) -> Result<Vec<Vec<calamine::Data>>, kernel::AppError> {
    use calamine::Reader;

    let calculated_at = payroll::runs::get(&w.module, &caller(&w.hr), run)
        .await?
        .calculated_at
        .unwrap();
    let input = serde_json::from_value(serde_json::json!({
        "calculated_at": calculated_at, "employee_ids": employee_ids, "columns": columns, "language": "EN",
    }))
    .unwrap();
    let file = payroll::run_table::xlsx(&w.module, &caller(who), &meta(), run, &input).await?;
    let mut book: calamine::Xlsx<_> =
        calamine::Xlsx::new(std::io::Cursor::new(file.bytes)).unwrap();
    Ok(book
        .worksheet_range("Payroll")
        .unwrap()
        .rows()
        .map(<[calamine::Data]>::to_vec)
        .collect())
}

/// The salary table of the screen as a file: the people and columns asked for in their order, every amount a
/// number to the halala, the total of those people, one audit row; anything outside the run refuses it.
#[tokio::test]
async fn the_salary_table_downloads_as_it_was_asked_for() {
    use calamine::Data;

    let w = world().await;
    let run = calculated_for(&w, w.entity, "2026-11").await;
    add(
        &w,
        run,
        &named(w.saudi, EntryKind::Deduction, "=1+1", 12_345),
    )
    .await;
    calculate(&w, run).await;
    let slips = payroll::payslips::list(
        &w.module,
        &caller(&w.hr),
        run,
        &PageRequest::new(None, None).unwrap(),
    )
    .await
    .unwrap()
    .items;
    let of = |id: Uuid| slips.iter().find(|slip| slip.employee_id == id).unwrap();
    let code = of(w.saudi)
        .lines
        .iter()
        .find(|line| line.name_ar.is_some())
        .unwrap()
        .code
        .clone();
    let columns = serde_json::json!([
        { "column": "NET" },
        { "column": "NATIONALITY" },
        { "column": "ITEM", "code": code, "kind": "DEDUCTION" },
        { "column": "DIFFERENCE" },
    ]);
    let rows = table_file(&w, &w.officer, run, vec![w.expat, w.saudi], columns.clone())
        .await
        .unwrap();
    let riyals = |halalas: i64| Data::Float(halalas as f64 / 100.0);
    let (expat, saudi) = (
        of(w.expat).net_amount.halalas(),
        of(w.saudi).net_amount.halalas(),
    );
    let head = rows
        .iter()
        .position(|row| row[0] == Data::String("Employee number".to_owned()))
        .unwrap();
    // Above the head: whom the file covers, and that the run is not approved.
    let above = format!("{:?}", &rows[..head]);
    assert!(above.contains(&format!("2 of {} in the run", slips.len())));
    assert!(above.contains("not approved yet"));
    assert_eq!(rows[head][4], Data::String("=1+1".to_owned()));
    assert_eq!(rows[head + 1][0], Data::String("EGY01".to_owned()));
    assert_eq!(rows[head + 1][2], riyals(expat));
    assert_eq!(rows[head + 1][3], Data::String("Egypt".to_owned()));
    assert_eq!(rows[head + 1][4], Data::Empty);
    assert_eq!(rows[head + 2][0], Data::String("SAU01".to_owned()));
    assert_eq!(rows[head + 2][2], riyals(saudi));
    assert_eq!(rows[head + 2][4], Data::Float(123.45));
    // No run in October: nothing to compare with.
    assert_eq!(rows[head + 2][5], Data::Empty);
    assert_eq!(rows[head + 3][0], Data::String("Total".to_owned()));
    assert_eq!(rows[head + 3][2], riyals(expat + saudi));
    assert_eq!(rows[head + 3][4], Data::Float(123.45));
    assert_eq!(rows.len(), head + 4);

    // T-0235: the bands above the head, and the totals of the groups: fixed pay + additions = gross.
    let grouped = serde_json::json!([
        { "column": "ITEM", "code": "BASIC", "kind": "EARNING" },
        { "column": "FIXED_PAY_TOTAL" },
        { "column": "ADDITIONS_TOTAL" },
        { "column": "GROSS" },
        { "column": "ITEM", "code": code, "kind": "DEDUCTION" },
        { "column": "DEDUCTIONS_TOTAL" },
        { "column": "NET" },
    ]);
    let rows = table_file(&w, &w.officer, run, vec![w.saudi], grouped)
        .await
        .unwrap();
    let head = rows
        .iter()
        .position(|row| row[0] == Data::String("Employee number".to_owned()))
        .unwrap();
    let text = |s: &str| Data::String(s.to_owned());
    assert_eq!(
        rows[head - 1],
        [
            text("Employee"),
            Data::Empty,
            text("Fixed pay"),
            Data::Empty,
            text("Additions"),
            text("Earnings"),
            text("Deductions"),
            Data::Empty,
            text("Payment"),
        ]
    );
    assert_eq!(
        rows[head][3..=7],
        [
            text("Total fixed pay"),
            text("Total additions"),
            text("Gross pay"),
            text("=1+1"),
            text("Total deductions"),
        ]
    );
    let saudi_slip = of(w.saudi);
    let earned = |fixed: bool| -> i64 {
        saudi_slip
            .lines
            .iter()
            .filter(|l| {
                l.kind == LineKind::Earning
                    && ["BASIC", "HOUSING", "OTHER"].contains(&l.code.as_str()) == fixed
            })
            .map(|l| l.amount)
            .sum()
    };
    let (fixed, added) = (earned(true), earned(false));
    assert_eq!(fixed + added, saudi_slip.gross_amount.halalas());
    for line in [head + 1, head + 2] {
        // The person, then the total of the one person shown.
        assert_eq!(rows[line][3], riyals(fixed));
        assert_eq!(rows[line][4], riyals(added));
        assert_eq!(rows[line][5], riyals(saudi_slip.gross_amount.halalas()));
        assert_eq!(rows[line][7], riyals(saudi_slip.deduction_amount.halalas()));
        assert_eq!(rows[line][8], riyals(saudi));
    }

    let refused = |people: Vec<Uuid>, columns: serde_json::Value| {
        let w = &w;
        async move {
            refusal_of(
                table_file(w, &w.hr, run, people, columns)
                    .await
                    .unwrap_err(),
            )
            .1
        }
    };
    let none = || serde_json::json!([]);
    assert_eq!(
        refused(vec![w.saudi, Uuid::now_v7()], none()).await,
        [detail("employee_ids[1]", "NOT_IN_RUN")]
    );
    assert_eq!(
        refused(vec![], none()).await,
        [detail("employee_ids", "OUT_OF_RANGE")]
    );
    let unknown = serde_json::json!([{ "column": "ITEM", "code": "NO_SUCH", "kind": "EARNING" }]);
    assert_eq!(
        refused(vec![w.saudi], unknown).await,
        [detail("columns[0]", "NOT_IN_RUN")]
    );
    let error = table_file(&w, &w.staff, run, vec![w.saudi], none())
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);

    // A table read before another calculation.
    // The same table as a PDF (T-0280 S5): the same right, the same refusals, one audit row.
    let pdf = async |who: &Principal, people: Vec<Uuid>, language: &str| {
        let calculated_at = payroll::runs::get(&w.module, &caller(&w.hr), run)
            .await
            .unwrap()
            .calculated_at;
        let input = serde_json::from_value(serde_json::json!({
            "calculated_at": calculated_at, "employee_ids": people, "columns": columns, "language": language,
        }))
        .unwrap();
        payroll::run_table::pdf(&w.module, &caller(who), &meta(), run, &input).await
    };
    for language in ["AR", "EN"] {
        let file = pdf(&w.officer, vec![w.expat, w.saudi], language)
            .await
            .unwrap();
        assert!(file.bytes.starts_with(b"%PDF"));
        assert_eq!(file.file_name, "payroll-2026-11-2.pdf");
    }
    assert_eq!(
        pdf(&w.staff, vec![w.saudi], "AR").await.unwrap_err().code,
        ErrorCode::Forbidden
    );
    assert_eq!(
        refusal_of(pdf(&w.hr, vec![Uuid::now_v7()], "AR").await.unwrap_err()).1,
        [detail("employee_ids[0]", "NOT_IN_RUN")]
    );

    let old = payroll::run_table::RunTableInput {
        calculated_at: kernel::Timestamp::from_datetime(Utc.timestamp_opt(0, 0).unwrap()),
        employee_ids: vec![w.saudi],
        columns: Vec::new(),
        language: None,
    };
    let error = payroll::run_table::xlsx(&w.module, &caller(&w.hr), &meta(), run, &old)
        .await
        .unwrap_err();
    assert_eq!(
        refusal_of(error),
        (ErrorCode::Conflict, vec![detail("calculated_at", "STALE")])
    );

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let audits: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT after_data FROM audit_events WHERE action = 'payroll.run.download_table' AND entity_id = $1",
    )
    .bind(run)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    // The files that were made (the first, the one with the groups and the two PDFs), none of those refused.
    assert_eq!(audits.len(), 4, "only the files that were made");
    let formats = |format: &str| {
        audits
            .iter()
            .filter(|audit| audit["format"] == format)
            .count()
    };
    assert_eq!((formats("XLSX"), formats("PDF")), (2, 2));
    let first = audits
        .iter()
        .find(|audit| audit["employee_ids"] == serde_json::json!([w.expat, w.saudi]))
        .unwrap();
    assert_eq!(first["columns"], columns);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_file_of_payslips_is_all_or_nothing_and_needs_the_right() {
    let w = world().await;
    let run = calculated_for(&w, w.entity, "2026-11").await;
    let refusal = |error: kernel::AppError| -> Vec<(String, String)> {
        error
            .details
            .into_iter()
            .map(|detail| (detail.field, detail.code))
            .collect()
    };
    let pair = |field: &str, code: &str| (field.to_owned(), code.to_owned());

    // Every person without a payslip in this run is named by his place in the list.
    let elsewhere: Uuid = {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let id = sqlx::query_scalar("SELECT id FROM employees WHERE employee_code = 'OTH01'")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        tx.rollback().await.unwrap();
        id
    };
    let error = payslips_file(
        &w,
        &w.hr,
        run,
        Some(vec![w.saudi, elsewhere, w.expat, Uuid::now_v7()]),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    assert_eq!(
        refusal(error),
        [
            pair("employee_ids[1]", "NOT_IN_RUN"),
            pair("employee_ids[3]", "NOT_IN_RUN")
        ]
    );
    let error = payslips_file(&w, &w.hr, run, Some(vec![]))
        .await
        .unwrap_err();
    assert_eq!(refusal(error), [pair("employee_ids", "REQUIRED")]);
    let many = (0..=payroll::payslip_pdf::MAX_PAYSLIPS)
        .map(|_| Uuid::now_v7())
        .collect();
    let error = payslips_file(&w, &w.hr, run, Some(many)).await.unwrap_err();
    assert_eq!(refusal(error), [pair("employee_ids", "TOO_MANY")]);

    // A run without payslips yet.
    let draft = create_run(
        &w.module,
        &caller(&w.hr),
        &meta(),
        &PayrollRunInput {
            legal_entity_id: w.entity,
            month: "2026-10".into(),
        },
    )
    .await
    .unwrap();
    let error = payslips_file(&w, &w.hr, draft.id, None).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(refusal(error), [pair("status", "NOT_CALCULATED")]);

    // No right: not even for one's own payslip. Another company: the run does not exist.
    let error = payslips_file(&w, &w.staff, run, Some(vec![w.saudi]))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    for ids in [None, Some(vec![w.saudi])] {
        let error = payslips_file(&w, &stranger, run, ids).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound);
    }
    assert!(file_audits(&w, run).await.is_empty());
    w.db.drop_database().await;
}

// --- T-0198: the same entry for several employees --------------------------------------------------

fn for_all(
    employee_ids: &[Uuid],
    key: Option<Uuid>,
    like: RunEntryInput,
) -> payroll::runs::RunEntriesInput {
    payroll::runs::RunEntriesInput {
        employee_ids: employee_ids.to_vec(),
        kind: like.kind,
        code: like.code,
        name_ar: like.name_ar,
        name_en: like.name_en,
        amount: like.amount,
        overtime_minutes: like.overtime_minutes,
        days: like.days,
        note: like.note,
        idempotency_key: key,
        reason: None,
        payment_way: None,
    }
}

async fn add_all(
    w: &World,
    who: &Principal,
    run: Uuid,
    input: &payroll::runs::RunEntriesInput,
) -> Result<Vec<payroll::runs::RunEntry>, kernel::AppError> {
    payroll::runs::add_entries(&w.module, &caller(who), &meta(), run, input)
        .await
        .map(|list| list.items)
}

/// The code and the (field, code) pairs of a refusal.
fn refusal_of(error: kernel::AppError) -> (ErrorCode, Vec<(String, String)>) {
    let details = error
        .details
        .into_iter()
        .map(|detail| (detail.field, detail.code))
        .collect();
    (error.code, details)
}

fn detail(field: &str, code: &str) -> (String, String) {
    (field.to_owned(), code.to_owned())
}

#[tokio::test]
async fn the_same_entry_for_several_employees_is_stored_for_each() {
    let w = world().await;
    let run = calculated_for(&w, w.entity, "2026-11").await;
    let bonus = named(w.saudi, EntryKind::Addition, "مكافأة المشروع", 25_000);
    let input = for_all(&[w.saudi, w.expat, w.saudi], None, bonus);
    let stored = add_all(&w, &w.hr, run, &input).await.unwrap();
    assert_eq!(stored.len(), 2, "a repeated person counts once");
    assert_eq!(stored[0].code, stored[1].code, "one remembered name");
    let people: HashSet<Uuid> = stored.iter().map(|e| e.employee_id).collect();
    assert_eq!(people, HashSet::from([w.saudi, w.expat]));
    for entry in &stored {
        assert_eq!(entry.amount, Some(Money::from_halalas(25_000)));
        assert_eq!(entry.name_ar.as_deref(), Some("مكافأة المشروع"));
        assert_eq!(entry.note.as_deref(), Some(NOTE));
        assert_eq!(traces_of(&w, &entry.id.to_string()).await, 1);
    }
    assert_eq!(entries(&w, run).await.len(), 2);
    let summary = payroll::runs::get(&w.module, &caller(&w.hr), run)
        .await
        .unwrap();
    assert!(summary.needs_recalculation);

    // Overtime works the same way; without a key a second call is a second entry.
    let overtime = entry(w.saudi, EntryKind::Overtime, "OVERTIME", 0, 90);
    let input = for_all(&[w.saudi, w.expat], None, overtime);
    for _ in 0..2 {
        add_all(&w, &w.hr, run, &input).await.unwrap();
    }
    assert_eq!(entries(&w, run).await.len(), 6);
    w.db.drop_database().await;
}

#[tokio::test]
async fn one_refused_person_refuses_the_entry_for_everyone() {
    let w = world().await;
    let run = calculated_for(&w, w.entity, "2026-11").await;
    let like = || named(w.saudi, EntryKind::Deduction, "كسر زجاج", 5_000);
    let elsewhere: Uuid = {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let id = sqlx::query_scalar("SELECT id FROM employees WHERE employee_code = 'OTH01'")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        tx.rollback().await.unwrap();
        id
    };
    let people = [elsewhere, w.saudi, Uuid::now_v7()];
    let error = add_all(&w, &w.hr, run, &for_all(&people, None, like()))
        .await
        .unwrap_err();
    assert_eq!(
        refusal_of(error),
        (
            ErrorCode::ValidationFailed,
            vec![
                detail("employee_ids[0]", "NOT_IN_RUN"),
                detail("employee_ids[2]", "NOT_IN_RUN")
            ]
        )
    );
    let many: Vec<Uuid> = (0..=payroll::runs::MAX_BULK_EMPLOYEES)
        .map(|_| Uuid::now_v7())
        .collect();
    for (people, code) in [(&[][..], "REQUIRED"), (&many[..], "TOO_MANY")] {
        let error = add_all(&w, &w.hr, run, &for_all(people, None, like()))
            .await
            .unwrap_err();
        assert_eq!(refusal_of(error).1, [detail("employee_ids", code)]);
    }
    let free = entry(w.saudi, EntryKind::Deduction, "TRAFFIC_FINE", 0, 0);
    let error = add_all(&w, &w.hr, run, &for_all(&[w.saudi], None, free))
        .await
        .unwrap_err();
    assert_eq!(refusal_of(error).1, [detail("amount", "OUT_OF_RANGE")]);

    // No right, and another company: the run does not exist there.
    let both = for_all(&[w.saudi, w.expat], None, like());
    let error = add_all(&w, &w.staff, run, &both).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    let error = add_all(&w, &stranger, run, &both).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);

    // A run that was sent for approval takes none.
    payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    let error = add_all(&w, &w.hr, run, &both).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert!(entries(&w, run).await.is_empty());
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_repeated_save_for_several_employees_is_stored_once() {
    let w = world().await;
    let run = calculated_for(&w, w.entity, "2026-11").await;
    let october = calculated_for(&w, w.entity, "2026-10").await;
    let key = Some(Uuid::now_v7());
    let like = |amount| named(w.saudi, EntryKind::Deduction, "عجز الصندوق", amount);
    let all = [w.saudi, w.expat, w.no_contract];
    let first = add_all(&w, &w.hr, run, &for_all(&all, key, like(5_000)))
        .await
        .unwrap();
    let turned = [w.no_contract, w.expat, w.saudi];
    let again = add_all(&w, &w.hr, run, &for_all(&turned, key, like(5_000)))
        .await
        .unwrap();
    assert_eq!(again, first);

    // Other content, every other choice of people, another run.
    let reused = vec![detail("idempotency_key", "KEY_REUSED")];
    let mut attempts = vec![(run, for_all(&all, key, like(5_001)))];
    attempts.push((october, for_all(&all, key, like(5_000))));
    for people in [
        vec![w.saudi],
        vec![w.expat],
        vec![w.no_contract],
        vec![w.saudi, w.expat],
        vec![w.saudi, w.no_contract],
        vec![w.expat, w.no_contract],
    ] {
        attempts.push((run, for_all(&people, key, like(5_000))));
    }
    for (run, input) in &attempts {
        let error = add_all(&w, &w.hr, *run, input).await.unwrap_err();
        assert_eq!(refusal_of(error), (ErrorCode::Conflict, reused.clone()));
    }
    assert_eq!(entries(&w, run).await.len(), 3);
    assert!(entries(&w, october).await.is_empty());

    // One of them deleted since: the repeat does not bring it back.
    payroll::runs::delete_entry(
        &w.module,
        &caller(&w.hr),
        &meta(),
        run,
        first[1].id,
        first[1].version,
    )
    .await
    .unwrap();
    let error = add_all(&w, &w.hr, run, &for_all(&all, key, like(5_000)))
        .await
        .unwrap_err();
    assert_eq!(refusal_of(error), (ErrorCode::Conflict, reused));
    assert_eq!(entries(&w, run).await.len(), 2);
    w.db.drop_database().await;
}

// --- T-0198: the people of the payroll table -------------------------------------------------------

#[tokio::test]
async fn the_payslip_list_says_who_the_people_are() {
    let w = world().await;
    let run = calculated_for(&w, w.entity, "2026-11").await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let t = *w.tenant.tenant_id.as_uuid();
    let unit: Uuid = sqlx::query_scalar(
        "INSERT INTO org_units (tenant_id, name_ar, name_en) VALUES ($1, 'المالية', 'Finance') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let position: Uuid = sqlx::query_scalar(
        "INSERT INTO positions (tenant_id, title_ar, title_en) VALUES ($1, 'محاسب', 'Accountant') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE employees SET org_unit_id = $2, position_id = $3 WHERE id = $1")
        .bind(w.saudi)
        .bind(unit)
        .bind(position)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let read = async |limit: Option<u32>, cursor: Option<String>| {
        payroll::payslips::list(
            &w.module,
            &caller(&w.officer),
            run,
            &PageRequest::new(limit, cursor).unwrap(),
        )
        .await
        .unwrap()
    };
    let page = read(None, None).await;
    let people = |page: &payroll::payslips::PayslipPage| -> Vec<Uuid> {
        page.employees.iter().map(|e| e.employee_id).collect()
    };
    let slips: Vec<Uuid> = page.items.iter().map(|p| p.employee_id).collect();
    assert_eq!(people(&page), slips);
    let of = |id: Uuid| {
        page.employees
            .iter()
            .find(|e| e.employee_id == id)
            .unwrap()
            .clone()
    };
    let saudi = of(w.saudi);
    assert_eq!(saudi.employee_code, "SAU01");
    assert_eq!(saudi.full_name_ar, "موظف تجريبي");
    assert_eq!(saudi.full_name_en, "Synthetic Employee");
    assert_eq!(saudi.org_unit_name_ar.as_deref(), Some("المالية"));
    assert_eq!(saudi.org_unit_name_en.as_deref(), Some("Finance"));
    assert_eq!(saudi.job_title_ar.as_deref(), Some("محاسب"));
    assert_eq!(saudi.job_title_en.as_deref(), Some("Accountant"));
    assert_eq!(saudi.nationality, "SAU");
    assert_eq!(
        saudi.payment_method,
        payroll::payslips::PaymentMethod::BankTransfer
    );
    let expat = of(w.expat);
    assert_eq!(expat.org_unit_name_ar, None);
    assert_eq!(expat.job_title_en, None);
    assert_eq!(expat.nationality, "EGY");
    assert_eq!(
        expat.payment_method,
        payroll::payslips::PaymentMethod::NoBankAccount
    );
    // No bank number anywhere in the answer.
    let sent = serde_json::to_string(&page).unwrap();
    assert!(!sent.contains("SA03800000006080"));
    assert!(!sent.to_lowercase().contains("iban"));

    // A page carries its own people only.
    let first = read(Some(1), None).await;
    assert_eq!(people(&first), slips[..1]);
    w.db.drop_database().await;
}

// --- T-0198: changing an entry ---------------------------------------------------------------------

async fn change_as(
    w: &World,
    who: &Principal,
    entry: &RunEntry,
    change: RunEntryUpdate,
) -> Result<RunEntry, kernel::AppError> {
    payroll::runs::update_entry(
        &w.module,
        &caller(who),
        &meta(),
        entry.run_id,
        entry.id,
        &change,
    )
    .await
}

/// A change by somebody who sees `entry`.
async fn change(
    w: &World,
    entry: &RunEntry,
    change: RunEntryUpdate,
) -> Result<RunEntry, kernel::AppError> {
    let change = RunEntryUpdate {
        expected_version: entry.version,
        ..change
    };
    change_as(w, &w.hr, entry, change).await
}

fn new_amount(halalas: i64) -> RunEntryUpdate {
    RunEntryUpdate {
        amount: Some(Money::from_halalas(halalas)),
        ..RunEntryUpdate::default()
    }
}

async fn is_stale(w: &World, run: Uuid) -> bool {
    payroll::runs::get(&w.module, &caller(&w.hr), run)
        .await
        .unwrap()
        .needs_recalculation
}

/// (before, after) of the changes of an entry, oldest first.
async fn changes_of(w: &World, entry: Uuid) -> Vec<(serde_json::Value, serde_json::Value)> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows = sqlx::query_as(
        "SELECT before_data, after_data FROM audit_events \
         WHERE entity_id = $1 AND action = 'payroll.entry.update' ORDER BY occurred_at, id",
    )
    .bind(entry)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    rows
}

#[tokio::test]
async fn an_entry_is_corrected_in_place() {
    let w = world().await;
    let run = calculated_for(&w, w.entity, "2026-11").await;
    let first = add(
        &w,
        run,
        &named(w.saudi, EntryKind::Deduction, "عجز الصندوق", 5_000),
    )
    .await;
    assert_eq!(first.version, 1);
    calculate(&w, run).await;

    let second = change(&w, &first, new_amount(7_500)).await.unwrap();
    assert_eq!(second.amount, Some(Money::from_halalas(7_500)));
    assert_eq!(second.version, 2);
    assert_eq!(
        RunEntry {
            amount: first.amount,
            version: 1,
            ..second.clone()
        },
        first,
        "nothing else moved"
    );
    assert!(is_stale(&w, run).await);
    calculate(&w, run).await;
    assert!(!is_stale(&w, run).await);

    // The note alone changes no pay.
    let note = RunEntryUpdate {
        note: Some("second look".to_owned()),
        ..RunEntryUpdate::default()
    };
    let third = change(&w, &second, note).await.unwrap();
    assert_eq!(third.note.as_deref(), Some("second look"));
    assert!(!is_stale(&w, run).await);

    // Another name, then a listed type; a listed type has no free name.
    let name = RunEntryUpdate {
        name_ar: Some("كسر زجاج".to_owned()),
        ..RunEntryUpdate::default()
    };
    let fourth = change(&w, &third, name).await.unwrap();
    assert_eq!(fourth.name_ar.as_deref(), Some("كسر زجاج"));
    assert_ne!(fourth.code, first.code);
    let listed = RunEntryUpdate {
        code: Some("TRAFFIC_FINE".to_owned()),
        ..RunEntryUpdate::default()
    };
    let fifth = change(&w, &fourth, listed).await.unwrap();
    assert_eq!(
        (fifth.code.as_str(), &fifth.name_ar),
        ("TRAFFIC_FINE", &None)
    );
    assert_eq!(entries(&w, run).await, [fifth]);

    // Who changed what, without names and note text.
    let audit = changes_of(&w, first.id).await;
    assert_eq!(audit.len(), 4);
    assert_eq!(audit[0].0["amount"], 5_000);
    assert_eq!(audit[0].1["amount"], 7_500);
    assert_eq!(audit[0].1["note_changed"], false);
    assert_eq!(audit[1].1["note_changed"], true);
    let text = serde_json::to_string(&audit).unwrap();
    for hidden in ["second look", "عجز الصندوق", "كسر زجاج"] {
        assert!(!text.contains(hidden));
    }
    w.db.drop_database().await;
}

#[tokio::test]
async fn two_people_do_not_overwrite_each_other_and_a_repeat_changes_nothing() {
    let w = world().await;
    let run = calculated_for(&w, w.entity, "2026-11").await;
    let key = Uuid::now_v7();
    let sent = with_key(
        key,
        named(w.saudi, EntryKind::Deduction, "عجز الصندوق", 5_000),
    );
    let seen = add(&w, run, &sent).await;
    let mine = change(&w, &seen, new_amount(6_000)).await.unwrap();
    // The answer got lost and the change is sent again.
    assert_eq!(change(&w, &seen, new_amount(6_000)).await.unwrap(), mine);
    assert_eq!(changes_of(&w, seen.id).await.len(), 1);
    // Somebody else still sees the first version.
    let stale = (
        ErrorCode::Conflict,
        vec![detail("expected_version", "STALE_VERSION")],
    );
    let error = change(&w, &seen, new_amount(9_000)).await.unwrap_err();
    assert_eq!(refusal_of(error), stale);
    let theirs = change(&w, &mine, new_amount(8_000)).await.unwrap();
    // A late repeat of my change does not undo theirs.
    let error = change(&w, &seen, new_amount(6_000)).await.unwrap_err();
    assert_eq!(refusal_of(error), stale);
    // A late repeat of the first save does not add the entry again.
    reused_key(&w, run, &sent).await;
    assert_eq!(entries(&w, run).await, std::slice::from_ref(&theirs));

    // Two changes of the same version at once: one wins.
    let (a, b) = tokio::join!(
        change(&w, &theirs, new_amount(1_000)),
        change(&w, &theirs, new_amount(2_000))
    );
    assert_eq!(u8::from(a.is_ok()) + u8::from(b.is_ok()), 1);
    let lost = a.err().or(b.err()).unwrap();
    assert_eq!(refusal_of(lost), stale);
    w.db.drop_database().await;
}

/// q552-2: a delete names the version it saw, as a change does: one changed since stays.
#[tokio::test]
async fn a_delete_of_an_entry_changed_since_is_refused() {
    let w = world().await;
    let run = calculated_for(&w, w.entity, "2026-11").await;
    let hr = caller(&w.hr);
    let seen = add(
        &w,
        run,
        &entry(w.saudi, EntryKind::Deduction, "PHONE_BILL", 5_000, 0),
    )
    .await;
    let theirs = change(&w, &seen, new_amount(6_000)).await.unwrap();

    let error = payroll::runs::delete_entry(&w.module, &hr, &meta(), run, seen.id, seen.version)
        .await
        .unwrap_err();
    assert_eq!(
        refusal_of(error),
        (
            ErrorCode::Conflict,
            vec![detail("expected_version", "STALE_VERSION")]
        )
    );
    assert_eq!(entries(&w, run).await, std::slice::from_ref(&theirs));

    payroll::runs::delete_entry(&w.module, &hr, &meta(), run, theirs.id, theirs.version)
        .await
        .unwrap();
    assert!(entries(&w, run).await.is_empty());
    // Gone: unknown, whatever version is named.
    let error =
        payroll::runs::delete_entry(&w.module, &hr, &meta(), run, theirs.id, theirs.version)
            .await
            .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    w.db.drop_database().await;
}

#[tokio::test]
async fn an_entry_turns_from_an_amount_into_days_and_back() {
    let w = world().await;
    let run = calculated_for(&w, w.entity, "2026-11").await;
    let amount = add(
        &w,
        run,
        &named(w.saudi, EntryKind::Addition, "مكافأة المشروع", 5_000),
    )
    .await;
    let days = RunEntryUpdate {
        days: Some(2),
        ..RunEntryUpdate::default()
    };
    let in_days = change(&w, &amount, days).await.unwrap();
    assert_eq!(
        (in_days.days, in_days.amount, in_days.code.as_str()),
        (Some(2), None, "WORK_DAYS_ADDED")
    );
    assert_eq!(in_days.name_ar, None);
    let more = RunEntryUpdate {
        days: Some(3),
        ..RunEntryUpdate::default()
    };
    let in_days = change(&w, &in_days, more).await.unwrap();
    assert_eq!(in_days.days, Some(3));
    // Days keep their reason.
    let no_note = RunEntryUpdate {
        note: Some("  ".to_owned()),
        ..RunEntryUpdate::default()
    };
    let error = change(&w, &in_days, no_note).await.unwrap_err();
    assert_eq!(refusal_of(error).1, [detail("note", "REQUIRED")]);
    let back = RunEntryUpdate {
        code: Some("BONUS".to_owned()),
        ..new_amount(4_000)
    };
    let back = change(&w, &in_days, back).await.unwrap();
    assert_eq!((back.days, back.code.as_str()), (None, "BONUS"));
    assert_eq!(back.amount, Some(Money::from_halalas(4_000)));

    // Overtime has minutes and nothing else.
    let overtime = add(
        &w,
        run,
        &entry(w.expat, EntryKind::Overtime, "OVERTIME", 0, 60),
    )
    .await;
    let minutes = RunEntryUpdate {
        overtime_minutes: Some(90),
        ..RunEntryUpdate::default()
    };
    let overtime = change(&w, &overtime, minutes).await.unwrap();
    assert_eq!(overtime.overtime_minutes, Some(90));
    let error = change(&w, &overtime, new_amount(100)).await.unwrap_err();
    assert_eq!(refusal_of(error).1, [detail("amount", "NOT_ALLOWED")]);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_change_is_refused_without_the_right_or_an_open_run() {
    let w = world().await;
    let run = calculated_for(&w, w.entity, "2026-11").await;
    let other_run = calculated_for(&w, w.entity, "2026-10").await;
    let stored = add(
        &w,
        run,
        &named(w.saudi, EntryKind::Deduction, "كسر زجاج", 5_000),
    )
    .await;
    let seen = |amount| RunEntryUpdate {
        expected_version: 1,
        ..new_amount(amount)
    };
    let error = change_as(&w, &w.staff, &stored, seen(1)).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    let error = change_as(&w, &stranger, &stored, seen(1))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    // The entry of another run, and one that is not there.
    for (run_id, id) in [(other_run, stored.id), (run, Uuid::now_v7())] {
        let elsewhere = RunEntry {
            run_id,
            id,
            ..stored.clone()
        };
        let error = change_as(&w, &w.hr, &elsewhere, seen(1)).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound);
    }
    let error = change(&w, &stored, new_amount(0)).await.unwrap_err();
    assert_eq!(refusal_of(error).1, [detail("amount", "OUT_OF_RANGE")]);
    let absence = RunEntryUpdate {
        code: Some("ABSENCE".to_owned()),
        ..RunEntryUpdate::default()
    };
    let error = change(&w, &stored, absence).await.unwrap_err();
    assert_eq!(refusal_of(error).1, [detail("code", "RESERVED_CODE")]);

    let stored = change(&w, &stored, new_amount(6_000)).await.unwrap();
    calculate(&w, run).await;
    payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    let error = change(&w, &stored, new_amount(7_000)).await.unwrap_err();
    assert_eq!(
        refusal_of(error),
        (ErrorCode::Conflict, vec![detail("status", "RUN_NOT_OPEN")])
    );
    // A late repeat of the last change is still answered.
    assert_eq!(
        change(&w, &stored, new_amount(6_000)).await.unwrap(),
        stored
    );
    assert_eq!(entries(&w, run).await, [stored]);
    w.db.drop_database().await;
}

/// The company's choice of the day an overtime hour is priced with; `None` = the default again.
async fn set_overtime_day(w: &World, value: Option<&str>) {
    tenancy::settings::update_settings(
        w.db.app_user(),
        &caller(&w.owner),
        &meta(),
        &[tenancy::settings::SettingChange {
            key: "payroll.overtime_day_hours".to_owned(),
            value: value.map(serde_json::Value::from),
        }],
    )
    .await
    .unwrap();
}

/// The stored basis of the overtime line.
fn overtime_basis(payslip: &Payslip) -> payroll::calc::OvertimeBasis {
    payslip
        .lines
        .iter()
        .find(|l| l.code == "OVERTIME")
        .and_then(|l| l.overtime.clone())
        .unwrap()
}

/// T-0218, the example of the card: basic 12 000, full wage 16 850, 48 hours over five days, two
/// hours of overtime. An open run asks for a calculation after the rule changes; a sent or approved
/// run keeps its figures (the lock checks them, next test); a locked run never changes.
#[tokio::test]
async fn the_overtime_hour_follows_the_company_rule_until_the_run_is_sent() {
    let w = world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE contracts SET basic_salary = 1200000, housing_allowance = 400000, other_allowances = 85000, \
         weekly_hours = 48 WHERE employee_id = $1",
    )
    .bind(w.saudi)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let run = calculated(&w, "2026-11").await;
    let overtime = entry(w.saudi, EntryKind::Overtime, "OVERTIME", 0, 120);
    add(&w, run, &overtime).await;
    calculate(&w, run).await;
    let slip = payslip_of(&w, run, w.saudi).await;
    assert_eq!(amount(&slip, "OVERTIME"), Some(19_042));
    // 16 850 / 30 / 9.6 hours for 45 late minutes: the real day, under both rules.
    assert_eq!(amount(&slip, "LATE"), Some(4_388));
    let basis = overtime_basis(&slip);
    assert_eq!((basis.month_days, basis.day_minutes), (30, 480));
    assert_eq!((basis.hourly_wage, basis.hour_amount), (7_021, 9_521));

    // The other rule: the run, the list of runs and the pay history all ask for a calculation.
    set_overtime_day(&w, Some("CONTRACT")).await;
    assert_review_refused(&w, run).await;
    let hr = caller(&w.hr);
    let history = payroll::history::pay_history(&w.module, &hr, w.saudi, None)
        .await
        .unwrap();
    assert!(history.months[0].needs_recalculation);
    let runs = payroll::runs::list(
        &w.module,
        &hr,
        payroll::runs::RunFilter::default(),
        &PageRequest::new(None, None).unwrap(),
    )
    .await
    .unwrap();
    assert!(runs.items.iter().all(|r| r.needs_recalculation));
    // Nothing is calculated behind anybody's back.
    let unchanged = payslip_of(&w, run, w.saudi).await;
    assert_eq!(unchanged.lines, slip.lines);
    calculate(&w, run).await;
    let slip = payslip_of(&w, run, w.saudi).await;
    assert_eq!(amount(&slip, "OVERTIME"), Some(15_868));
    assert_eq!(amount(&slip, "LATE"), Some(4_388));
    assert_eq!(overtime_basis(&slip).day_minutes, 576);
    assert_eq!(state(&w, run).await, (RunStatus::Calculated, false));

    // Approved, then locked: a change of the rule moves nothing.
    approve(&w, run).await;
    set_overtime_day(&w, None).await;
    assert_eq!(state(&w, run).await, (RunStatus::Approved, false));
    assert_eq!(payslip_of(&w, run, w.saudi).await.lines, slip.lines);
    set_overtime_day(&w, Some("CONTRACT")).await;
    lock(&w, run).await;
    set_overtime_day(&w, None).await;
    assert_eq!(state(&w, run).await, (RunStatus::Locked, false));
    assert_eq!(payslip_of(&w, run, w.saudi).await.lines, slip.lines);
    w.db.drop_database().await;
}

/// A run calculated before T-0218 has no basis on its overtime line: it may be priced with the old
/// hour, so it asks for a calculation. A run without overtime is not touched.
#[tokio::test]
async fn an_open_run_from_before_the_overtime_rule_asks_for_a_calculation() {
    let w = world().await;
    let run = calculated(&w, "2026-11").await;
    let without = calculated_for(&w, w.other_entity, "2026-11").await;
    let overtime = entry(w.saudi, EntryKind::Overtime, "OVERTIME", 0, 120);
    add(&w, run, &overtime).await;
    calculate(&w, run).await;
    let mut tx = w.db.migrator().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(w.tenant.tenant_id.as_uuid().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE payroll_payslips SET lines = (SELECT jsonb_agg(line - 'overtime') \
         FROM jsonb_array_elements(lines) AS l(line)) WHERE run_id = $1 AND employee_id = $2",
    )
    .bind(run)
    .bind(w.saudi)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    // The old payslip is still read.
    assert!(amount(&payslip_of(&w, run, w.saudi).await, "OVERTIME").is_some());
    assert_review_refused(&w, run).await;
    assert_eq!(state(&w, without).await, (RunStatus::Calculated, false));
    calculate(&w, run).await;
    assert_eq!(state(&w, run).await, (RunStatus::Calculated, false));
    w.db.drop_database().await;
}

/// An employee on a six-day pattern in a five-day company: his 40 hours are days of 6 h 40 min.
#[tokio::test]
async fn an_employee_is_divided_by_the_days_of_his_own_pattern() {
    let w = world().await;
    let run = calculated(&w, "2026-11").await;
    let overtime = entry(w.expat, EntryKind::Overtime, "OVERTIME", 0, 120);
    add(&w, run, &overtime).await;
    calculate(&w, run).await;
    // 9 000 / 240 × 2, the company's five days.
    let slip = payslip_of(&w, run, w.expat).await;
    assert_eq!(amount(&slip, "OVERTIME"), Some(7_500));

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let t = *w.tenant.tenant_id.as_uuid();
    let six_days: Uuid = sqlx::query_scalar(
        "INSERT INTO time_shifts (tenant_id, code, name_ar, name_en, start_time, end_time, work_days) \
         VALUES ($1, 'SIX', 'ستة أيام', 'Six days', '08:00', '15:00', ARRAY[6, 7, 1, 2, 3, 4]::smallint[]) \
         RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO time_shift_assignments (tenant_id, shift_id, employee_id, effective_from) \
         VALUES ($1, $2, $3, DATE '2026-11-16')",
    )
    .bind(t)
    .bind(six_days)
    .bind(w.expat)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    calculate(&w, run).await;
    // 9 000 / 200 × 2.
    let slip = payslip_of(&w, run, w.expat).await;
    assert_eq!(amount(&slip, "OVERTIME"), Some(9_000));
    assert_eq!(overtime_basis(&slip).day_minutes, 400);
    w.db.drop_database().await;
}

// --- T-0217: the inputs are checked when the run is sent ------------------------------------------

/// Runs statements of other modules as the owner of the tables, inside the company.
async fn elsewhere(w: &World, statements: &[&'static str], employee: Uuid) {
    let mut tx = w.db.migrator().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(w.tenant.tenant_id.as_uuid().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    for statement in statements {
        let done = sqlx::query(*statement)
            .bind(w.tenant.tenant_id.as_uuid())
            .bind(employee)
            .execute(&mut *tx)
            .await
            .unwrap();
        assert!(done.rows_affected() > 0, "{statement}");
    }
    tx.commit().await.unwrap();
}

/// Sends the run, which must be refused because of `employee`; the stored payslips stay as they
/// are and the run is marked. Then it is calculated again.
async fn assert_out_of_date(w: &World, run: Uuid, employee: &str, reason: &str) {
    let hr = caller(&w.hr);
    let slips = async || {
        let page = PageRequest::new(None, None).unwrap();
        let page = payroll::payslips::list(&w.module, &hr, run, &page).await;
        page.unwrap().items
    };
    let before = slips().await;
    assert_eq!(state(w, run).await.0, RunStatus::Calculated);
    let error = payroll::runs::review(&w.module, &hr, &meta(), run)
        .await
        .unwrap_err();
    let (code, details) = refusal_of(error);
    assert_eq!(code, ErrorCode::Conflict);
    assert_eq!(details[0], detail("run", "INPUTS_CHANGED"), "{reason}");
    let person = format!("employee:{employee}");
    assert!(details.contains(&detail(&person, reason)), "{details:?}");
    assert!(
        details[1..].iter().all(|(field, _)| *field == person),
        "nobody else changed: {details:?}"
    );
    assert_eq!(state(w, run).await, (RunStatus::Calculated, true));
    assert_eq!(slips().await, before, "the check leaves nothing behind");
    assert_review_refused(w, run).await;
    calculate(w, run).await;
}

/// Each thing that changes the pay after the calculation stops the run when it is sent.
#[tokio::test]
async fn a_run_is_not_sent_when_anything_changed_its_pay() {
    let w = world().await;
    let hr = caller(&w.hr);
    // A loan that is not paid out yet, with one installment this month that fits and one that does not.
    elsewhere(
        &w,
        &[
            "INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
             VALUES ($1, $2, 'LOAN', 2030000, 2, DATE '2026-11-01')",
            "INSERT INTO loan_installments (tenant_id, loan_id, seq, due_month, amount) \
             SELECT l.tenant_id, l.id, s.seq, DATE '2026-11-01', s.amount FROM loans l, \
             (VALUES (1, 30000::bigint), (2, 2000000::bigint)) AS s (seq, amount) \
             WHERE l.tenant_id = $1 AND l.employee_id = $2",
            "UPDATE loans SET status = 'ACTIVE', decided_at = now() WHERE tenant_id = $1 AND employee_id = $2",
        ],
        w.saudi,
    )
    .await;
    let run = calculated_for(&w, w.entity, "2026-11").await;
    let loan_line = async || amount(&payslip_of(&w, run, w.saudi).await, "LOAN_INSTALLMENT");
    assert_eq!(loan_line().await, None);

    // The payout is recorded: the case of demo walk 6.
    let paid_out = "UPDATE loans SET disbursed_on = DATE '2026-11-05', disbursement_method = 'CASH', \
                    disbursement_recorded_at = now() WHERE tenant_id = $1 AND employee_id = $2";
    elsewhere(&w, &[paid_out], w.saudi).await;
    assert!(state(&w, run).await.1, "the run says so before it is sent");
    assert_out_of_date(&w, run, "SAU01", "LOAN_CHANGED").await;
    assert_eq!(loan_line().await, Some(30_000));

    // The installment that waits is postponed, then paid early.
    let postponed = "UPDATE loan_installments i SET due_month = DATE '2026-12-01', \
                     postponed_from_month = DATE '2026-11-01' FROM loans l WHERE l.id = i.loan_id \
                     AND i.tenant_id = $1 AND l.employee_id = $2 AND i.seq = 2";
    elsewhere(&w, &[postponed], w.saudi).await;
    assert_out_of_date(&w, run, "SAU01", "LOAN_CHANGED").await;
    elsewhere(
        &w,
        &["INSERT INTO loan_installments (tenant_id, loan_id, seq, due_month, amount) \
           SELECT tenant_id, id, 3, DATE '2026-11-01', 1900000 FROM loans WHERE tenant_id = $1 AND employee_id = $2"],
        w.saudi,
    )
    .await;
    assert_out_of_date(&w, run, "SAU01", "LOAN_CHANGED").await;
    let settled = "UPDATE loan_installments i SET status = 'SETTLED', closed_at = now() FROM loans l \
                   WHERE l.id = i.loan_id AND i.tenant_id = $1 AND l.employee_id = $2 AND i.seq = 3";
    elsewhere(&w, &[settled], w.saudi).await;
    assert_out_of_date(&w, run, "SAU01", "LOAN_CHANGED").await;

    // The wage: the contract, a recurring component, a first contract.
    set_basic_salary(&w, w.saudi, 1_100_000).await;
    assert!(state(&w, run).await.1);
    assert_out_of_date(&w, run, "SAU01", "WAGE_CHANGED").await;
    payroll::components::create(
        &w.module,
        &hr,
        &meta(),
        w.saudi,
        &PayComponentInput {
            code: Some("TRANSPORT".into()),
            name_ar: "بدل نقل".into(),
            name_en: Some("Transport".into()),
            amount: Money::from_halalas(40_000),
            effective_from: CivilDate::from_ymd(2026, 11, 1).unwrap(),
            effective_to: None,
        },
    )
    .await
    .unwrap();
    assert_out_of_date(&w, run, "SAU01", "WAGE_CHANGED").await;
    let contract = "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, \
                    basic_salary) VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', 40, 500000)";
    elsewhere(&w, &[contract], w.no_contract).await;
    assert_out_of_date(&w, run, "NOC01", "WAGE_CHANGED").await;

    // Leave, punches, a penalty.
    approved_leave(&w, w.expat, "unpaid", "2026-11-17", "2026-11-18").await;
    assert!(state(&w, run).await.1);
    assert_out_of_date(&w, run, "EGY01", "LEAVE_CHANGED").await;
    punch(&w, w.expat, 19, 5, "IN").await;
    punch(&w, w.expat, 19, 14, "OUT").await;
    assert_out_of_date(&w, run, "EGY01", "ATTENDANCE_CHANGED").await;
    elsewhere(
        &w,
        &[
            "INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, discovered_on, \
             prior_count, occurrence, penalty_kind, deduction_bp, daily_wage, deduction_amount, investigation_notes) \
             VALUES ($1, $2, 'LATE_15', DATE '2026-11-10', DATE '2026-11-10', 0, 1, 'DEDUCTION', 1000, 33333, 3333, \
             'Synthetic investigation')",
            "UPDATE discipline_violations SET status = 'APPROVED', decided_at = now(), \
             deduct_month = DATE '2026-11-01' WHERE tenant_id = $1 AND employee_id = $2",
        ],
        w.saudi,
    )
    .await;
    assert!(state(&w, run).await.1);
    assert_out_of_date(&w, run, "SAU01", "PENALTY_CHANGED").await;
    assert!(!state(&w, run).await.1, "the calculation answers it");

    // Joined earlier, left before the end of the month, moved to another legal entity.
    let joined =
        "UPDATE employees SET hire_date = DATE '2026-11-10' WHERE tenant_id = $1 AND id = $2";
    elsewhere(&w, &[joined], w.expat).await;
    assert_out_of_date(&w, run, "EGY01", "EMPLOYMENT_DATES_CHANGED").await;
    let left = "UPDATE employees SET status = 'INACTIVE', end_date = DATE '2026-11-25' \
                WHERE tenant_id = $1 AND id = $2";
    elsewhere(&w, &[left], w.expat).await;
    assert_out_of_date(&w, run, "EGY01", "EMPLOYMENT_DATES_CHANGED").await;
    let moved = "UPDATE employees SET legal_entity_id = (SELECT id FROM legal_entities \
                 WHERE tenant_id = $1 AND name_en = 'Synthetic Other') WHERE tenant_id = $1 AND id = $2";
    elsewhere(&w, &[moved], w.expat).await;
    assert_out_of_date(&w, run, "EGY01", "EMPLOYEE_REMOVED").await;
    let back = "UPDATE employees SET legal_entity_id = (SELECT id FROM legal_entities \
                WHERE tenant_id = $1 AND name_en = 'Synthetic Main') WHERE tenant_id = $1 AND id = $2";
    elsewhere(&w, &[back], w.expat).await;
    assert_out_of_date(&w, run, "EGY01", "EMPLOYEE_ADDED").await;

    // Social insurance: he is no Saudi, so another regime applies.
    let nationality = "UPDATE employees SET nationality = 'EGY' WHERE tenant_id = $1 AND id = $2";
    elsewhere(&w, &[nationality], w.saudi).await;
    assert_out_of_date(&w, run, "SAU01", "GOSI_CHANGED").await;

    // Each refusal is audited with the number of people, without a name or an amount.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE entity_id = $1 AND action = 'payroll.run.out_of_date'",
    )
    .bind(run)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(audited, 15);

    // Nothing changed since: it is sent as it was calculated. Once locked, nothing moves it.
    let checked = payslip_of(&w, run, w.saudi).await;
    approve(&w, run).await;
    lock(&w, run).await;
    set_basic_salary(&w, w.saudi, 2_000_000).await;
    let mut locked = payslip_of(&w, run, w.saudi).await;
    // The lock adds one thing beside the payslip: the salary is now due (T-0150).
    let payment = locked.payment.take().unwrap();
    assert_eq!(payment.status, payroll::payments::SalaryPaymentStatus::Due);
    assert_eq!(locked, checked);
    assert_eq!(state(&w, run).await, (RunStatus::Locked, false));
    w.db.drop_database().await;
}

/// A run says how sure it is that it has to be calculated again, alone and in the list: surely, and sending is refused; possibly, and
/// it is sent when nobody's pay moved; not at all.
#[tokio::test]
async fn a_run_says_whether_it_surely_or_possibly_needs_a_calculation() {
    let w = world().await;
    let hr = caller(&w.hr);
    let run = calculated_for(&w, w.entity, "2026-11").await;
    let says = async || {
        let one = payroll::runs::get(&w.module, &hr, run).await.unwrap();
        let listed = payroll::runs::list(
            &w.module,
            &hr,
            payroll::runs::RunFilter::default(),
            &PageRequest::new(None, None).unwrap(),
        )
        .await
        .unwrap()
        .items;
        let same = listed.iter().find(|r| r.id == run).unwrap();
        assert_eq!(same.recalculation, one.recalculation);
        assert_eq!(one.needs_recalculation, one.recalculation.is_some());
        one.recalculation
    };
    assert_eq!(says().await, None);

    // The contract was changed in something that pays nothing.
    let trial = "UPDATE contracts SET probation_end_date = start_date + 60 \
                 WHERE tenant_id = $1 AND employee_id = $2";
    elsewhere(&w, &[trial], w.saudi).await;
    assert_eq!(says().await, Some(Recalculation::Possible));

    // An entry changed as well: now it is sure.
    add_bonus(&w, run, w.saudi, 40_000).await;
    assert_eq!(says().await, Some(Recalculation::Needed));
    assert_review_refused(&w, run).await;
    calculate(&w, run).await;
    assert_eq!(says().await, None);

    // Only possible: it is sent as it was calculated.
    let again = "UPDATE contracts SET probation_end_date = start_date + 90 \
                 WHERE tenant_id = $1 AND employee_id = $2";
    elsewhere(&w, &[again], w.saudi).await;
    assert_eq!(says().await, Some(Recalculation::Possible));
    let before = payslip_of(&w, run, w.saudi).await;
    let sent = payroll::runs::review(&w.module, &hr, &meta(), run)
        .await
        .unwrap();
    assert_eq!(sent.status, RunStatus::Reviewed);
    assert_eq!(says().await, None);
    assert_eq!(payslip_of(&w, run, w.saudi).await, before);
    w.db.drop_database().await;
}

/// A run of a month that is still running can be sent some days after its calculation: the days that
/// passed are no change (its payslips say ATTENDANCE_PARTIAL), a corrected day is one.
#[tokio::test]
async fn days_that_pass_do_not_make_a_run_out_of_date() {
    let mut w = world().await;
    let december = |day, hour| Utc.with_ymd_and_hms(2026, 12, day, hour, 0, 0).unwrap();
    punch_at(&w, w.saudi, december(1, 5), "IN").await;
    punch_at(&w, w.saudi, december(1, 14), "OUT").await;
    let run = calculated_for(&w, w.entity, "2026-12").await;
    let slip = payslip_of(&w, run, w.saudi).await;
    assert!(slip.warnings.contains(&"ATTENDANCE_PARTIAL".to_owned()));
    assert!(amount(&slip, "ABSENCE").is_some());

    w.module = Payroll::new(
        w.db.app_user().clone(),
        Arc::new(FakeClock::new(december(21, 9))),
        Arc::new(leave::calendar::LeaveCalendar),
        None,
    );
    punch_at(&w, w.saudi, december(2, 5), "IN").await;
    punch_at(&w, w.saudi, december(2, 14), "OUT").await;
    assert_out_of_date(&w, run, "SAU01", "ATTENDANCE_CHANGED").await;
    w.module = Payroll::new(
        w.db.app_user().clone(),
        Arc::new(FakeClock::new(december(24, 9))),
        Arc::new(leave::calendar::LeaveCalendar),
        None,
    );
    let sent = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    assert_eq!(sent.status, RunStatus::Reviewed);
    w.db.drop_database().await;
}

/// T-0219: between the approval and the lock nothing may change the pay either. The refused run goes
/// back to HR with the payslips the approver saw; it is locked after a new approval.
#[tokio::test]
async fn an_approved_run_is_not_locked_when_its_pay_changed() {
    let w = world().await;
    let hr = caller(&w.hr);
    let run = calculated_for(&w, w.entity, "2026-11").await;
    approve(&w, run).await;
    let first = payroll::runs::get(&w.module, &hr, run).await.unwrap();
    let seen = [
        payslip_of(&w, run, w.saudi).await,
        payslip_of(&w, run, w.expat).await,
    ];

    set_basic_salary(&w, w.saudi, 1_100_000).await;
    approved_leave(&w, w.expat, "unpaid", "2026-11-17", "2026-11-18").await;
    let error = payroll::runs::lock(&w.module, &hr, &meta(), run)
        .await
        .unwrap_err();
    let (code, details) = refusal_of(error);
    assert_eq!(code, ErrorCode::Conflict);
    assert_eq!(details[0], detail("run", "INPUTS_CHANGED"));
    for wanted in [
        detail("employee:SAU01", "WAGE_CHANGED"),
        detail("employee:EGY01", "LEAVE_CHANGED"),
    ] {
        assert!(details.contains(&wanted), "{wanted:?}: {details:?}");
    }
    assert!(!details.iter().any(|(field, _)| field == "employee:NOC01"));

    // Back to HR, with nothing calculated behind the approver's back.
    let back = payroll::runs::get(&w.module, &hr, run).await.unwrap();
    assert_eq!(
        (back.status, back.needs_recalculation),
        (RunStatus::Calculated, true)
    );
    assert_eq!(back.net_total, first.net_total);
    assert_eq!(back.calculated_at, first.calculated_at);
    assert_eq!(payslip_of(&w, run, w.saudi).await, seen[0]);
    assert_eq!(payslip_of(&w, run, w.expat).await, seen[1]);
    assert_review_refused(&w, run).await;

    // Calculated, approved again as a new request, and locked with the new wage.
    calculate(&w, run).await;
    approve(&w, run).await;
    let second = payroll::runs::get(&w.module, &hr, run).await.unwrap();
    assert_ne!(second.approval_request_id, first.approval_request_id);
    lock(&w, run).await;
    assert_eq!(
        amount(&payslip_of(&w, run, w.saudi).await, "BASIC"),
        Some(1_100_000)
    );
    w.db.drop_database().await;
}

/// T-0218 with T-0219: a run approved with the old overtime hour (the contract's 9.6 hours) pays too
/// little. The lock refuses it and it goes back to be calculated; a locked run keeps its figures.
#[tokio::test]
async fn an_approved_run_with_the_old_overtime_hour_is_not_locked() {
    let w = world().await;
    let hr = caller(&w.hr);
    elsewhere(
        &w,
        &[
            "UPDATE contracts SET basic_salary = 1200000, housing_allowance = 400000, other_allowances = 85000, \
           weekly_hours = 48 WHERE tenant_id = $1 AND employee_id = $2",
        ],
        w.saudi,
    )
    .await;
    set_overtime_day(&w, Some("CONTRACT")).await;
    let mut runs = Vec::new();
    for month in ["2026-10", "2026-11"] {
        let run = calculated_for(&w, w.entity, month).await;
        let overtime = entry(w.saudi, EntryKind::Overtime, "OVERTIME", 0, 120);
        add(&w, run, &overtime).await;
        calculate(&w, run).await;
        approve(&w, run).await;
        runs.push(run);
    }
    let (locked, approved) = (runs[0], runs[1]);
    lock(&w, locked).await;
    let paid = payslip_of(&w, locked, w.saudi).await;
    let seen = payslip_of(&w, approved, w.saudi).await;
    assert_eq!(amount(&paid, "OVERTIME"), Some(15_868));
    assert_eq!(amount(&seen, "OVERTIME"), Some(15_868));

    set_overtime_day(&w, None).await;
    let error = payroll::runs::lock(&w.module, &hr, &meta(), approved)
        .await
        .unwrap_err();
    let (code, details) = refusal_of(error);
    assert_eq!(code, ErrorCode::Conflict);
    assert_eq!(
        details,
        [
            detail("run", "INPUTS_CHANGED"),
            detail("employee:SAU01", "PAY_CHANGED")
        ]
    );
    assert_eq!(state(&w, approved).await, (RunStatus::Calculated, true));
    assert_eq!(payslip_of(&w, approved, w.saudi).await, seen);

    calculate(&w, approved).await;
    approve(&w, approved).await;
    lock(&w, approved).await;
    let slip = payslip_of(&w, approved, w.saudi).await;
    assert_eq!(amount(&slip, "OVERTIME"), Some(19_042));

    // The month that was locked before keeps what it paid, and is never calculated again.
    let error = payroll::runs::calculate_run(&w.module, &hr, &meta(), locked)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(state(&w, locked).await, (RunStatus::Locked, false));
    assert_eq!(payslip_of(&w, locked, w.saudi).await, paid);
    w.db.drop_database().await;
}

/// The same with overtime that is paid by hand (T-0280 S3o): its amount is in no line, and no correction could repair it later.
#[tokio::test]
async fn an_approved_run_with_the_old_hour_of_overtime_by_hand_is_not_locked() {
    use payroll::attendance_items::{self, AttendanceItemInput};
    use payroll::entry_ways::EntryPaymentWay;
    use payroll::item_settings::PaymentWay;
    let w = world().await;
    let hr = caller(&w.hr);
    elsewhere(
        &w,
        &[
            "UPDATE contracts SET basic_salary = 1200000, housing_allowance = 400000, other_allowances = 85000, \
           weekly_hours = 48 WHERE tenant_id = $1 AND employee_id = $2",
        ],
        w.saudi,
    )
    .await;
    set_overtime_day(&w, Some("CONTRACT")).await;
    let list = attendance_items::list(&w.module, &hr, None).await.unwrap();
    let item = list.items.iter().find(|item| item.code == "OVERTIME");
    let input = AttendanceItemInput {
        expected_version: item.unwrap().version,
        payment_way: Some(Some(PaymentWay::OutsideRun)),
        ..Default::default()
    };
    attendance_items::set(&w.module, &hr, &meta(), "OVERTIME", None, &input)
        .await
        .unwrap();
    let run = calculated_for(&w, w.entity, "2026-11").await;
    let overtime = RunEntryInput {
        payment_way: Some(EntryPaymentWay::OutsideRun),
        ..entry(w.saudi, EntryKind::Overtime, "OVERTIME", 0, 120)
    };
    add(&w, run, &overtime).await;
    let by_hand = async || {
        let slip = payslip_of(&w, run, w.saudi).await;
        assert_eq!(amount(&slip, "OVERTIME"), None);
        let outside = slip.facts.outside_run.iter();
        outside
            .map(|one| (one.minutes, one.amount))
            .collect::<Vec<_>>()
    };
    calculate(&w, run).await;
    approve(&w, run).await;
    assert_eq!(by_hand().await, [(Some(120), 15_868)]);

    set_overtime_day(&w, None).await;
    let error = payroll::runs::lock(&w.module, &hr, &meta(), run)
        .await
        .unwrap_err();
    let (code, details) = refusal_of(error);
    assert_eq!(code, ErrorCode::Conflict);
    assert_eq!(
        details,
        [
            detail("run", "INPUTS_CHANGED"),
            detail("employee:SAU01", "PAY_CHANGED")
        ]
    );
    assert_eq!(state(&w, run).await, (RunStatus::Calculated, true));
    assert_eq!(by_hand().await, [(Some(120), 15_868)]);

    calculate(&w, run).await;
    approve(&w, run).await;
    lock(&w, run).await;
    assert_eq!(by_hand().await, [(Some(120), 19_042)]);
    w.db.drop_database().await;
}

/// T-0221: a leave is taken back while its month is open, the run then pays without it; a leave with
/// a day in a locked run stays, and the locked payslip with it.
#[tokio::test]
async fn an_approved_leave_is_taken_back_until_its_month_is_locked() {
    use leave::cancel::{
        CancelLeaveInput, LeaveCancellationRefusal, LeavePayRunStatus, cancel, preview,
    };
    use leave::requests::LeaveStatus;
    let w = world().await;
    let hr = caller(&w.hr);
    let module = leave::Leave::new(
        w.db.app_user().clone(),
        w.module.attendance.approvals.clock.clone(),
    )
    .with_pay_runs(Arc::new(payroll::time_locks::LockedMonths))
    .with_settlements(Arc::new(leave::demo::NoSettlements));
    let reason = CancelLeaveInput {
        reason: "Entered for the wrong person".into(),
    };
    let leave_from = async |start: &'static str| -> Uuid {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let id = sqlx::query_scalar(
            "SELECT id FROM leave_requests WHERE tenant_id = $1 AND employee_id = $2 AND start_date = $3::date",
        )
        .bind(*w.tenant.tenant_id.as_uuid())
        .bind(w.saudi)
        .bind(start)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    };
    let wrong = leave_from("2026-11-22").await;
    let run = calculated_for(&w, w.entity, "2026-11").await;
    let slip = payslip_of(&w, run, w.saudi).await;
    assert_eq!(
        (slip.facts.unpaid_leave_days, slip.facts.absent_days),
        (2, 1)
    );

    // The screen names the run; unpaid leave has no balance.
    let seen = preview(&module, &hr, wrong).await.unwrap();
    assert_eq!((seen.days, &seen.balance, seen.refusal), (2, &None, None));
    let runs: Vec<_> = seen.pay_runs.iter().map(|r| (r.run_id, r.status)).collect();
    assert_eq!(runs, [(run, LeavePayRunStatus::Calculated)]);

    // While payroll works on the run, nothing is taken back.
    let mut held = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("SELECT 1 FROM payroll_runs WHERE id = $1 FOR UPDATE")
        .bind(run)
        .execute(&mut *held)
        .await
        .unwrap();
    let error = cancel(&module, &hr, &meta(), wrong, &reason)
        .await
        .unwrap_err();
    assert_eq!(error.details[0].code, "PAYROLL_BUSY");
    held.rollback().await.unwrap();

    let gone = cancel(&module, &hr, &meta(), wrong, &reason).await.unwrap();
    assert_eq!(gone.status, LeaveStatus::Cancelled);
    // Calculated again: no unpaid leave, and the two days without a punch are absences, as the day after.
    calculate(&w, run).await;
    let slip = payslip_of(&w, run, w.saudi).await;
    assert_eq!(amount(&slip, "UNPAID_LEAVE"), None);
    assert_eq!(
        (slip.facts.unpaid_leave_days, slip.facts.absent_days),
        (0, 3)
    );

    // One day in November is enough once November is locked.
    approved_leave(&w, w.saudi, "unpaid", "2026-11-30", "2026-12-02").await;
    let paid = leave_from("2026-11-30").await;
    calculate(&w, run).await;
    approve(&w, run).await;
    lock(&w, run).await;
    let slip = payslip_of(&w, run, w.saudi).await;
    let seen = preview(&module, &hr, paid).await.unwrap();
    assert_eq!(seen.refusal, Some(LeaveCancellationRefusal::PayrollLocked));
    let error = cancel(&module, &hr, &meta(), paid, &reason)
        .await
        .unwrap_err();
    assert_eq!(
        refusal_of(error),
        (
            ErrorCode::Conflict,
            vec![detail("pay_run", "PAYROLL_LOCKED")]
        )
    );
    let kept = leave::requests::get(&module, &hr, paid).await.unwrap();
    assert_eq!(kept.status, LeaveStatus::Approved);
    assert_eq!(payslip_of(&w, run, w.saudi).await, slip);
    w.db.drop_database().await;
}

/// T-0206: the owner is away. Whoever opened, calculated or sent the run, or touched an entry of it,
/// neither approves it in his place nor gets the step; somebody who had no hand in it does.
#[tokio::test]
async fn whoever_prepared_a_run_never_approves_it_in_a_place() {
    use approvals::stand_in::{DecideForInput, HandOverInput, decide_for, hand_over};

    let w = world().await;
    let admin = || {
        member_with_role(
            w.db.migrator(),
            w.db.app_user(),
            w.tenant,
            DefaultRole::HrAdmin,
        )
    };
    let (other, helper) = (admin().await, admin().await);
    let engine = w
        .module
        .attendance
        .approvals
        .clone()
        .with_stand_in_guard(Arc::new(payroll::stand_in::PreparersGuard));

    let run = calculated(&w, "2026-11").await;
    // The helper wrote an entry and took it out again: nothing of it is left but the log.
    let gone = payroll::runs::add_entry(
        &w.module,
        &caller(&helper),
        &meta(),
        run,
        &entry(w.saudi, EntryKind::Addition, "BONUS", 10_000, 0),
    )
    .await
    .unwrap();
    payroll::runs::delete_entry(
        &w.module,
        &caller(&helper),
        &meta(),
        run,
        gone.id,
        gone.version,
    )
    .await
    .unwrap();
    calculate(&w, run).await;
    let sent = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    let id = sent.approval_request_id.unwrap();
    let activation = approvals::requests::get(&engine, &caller(&w.owner), id)
        .await
        .unwrap()
        .request
        .activation;
    let reason = "Synthetic: the owner is travelling";
    let decision = DecideForInput {
        decision: Decision::Approve,
        activation,
        reason: reason.into(),
    };
    let refused = decide_for(&engine, &caller(&helper), &meta(), id, &decision)
        .await
        .unwrap_err();
    assert_eq!(refused.details[0].code, "PREPARED_THE_RUN");
    // Nor does he choose who approves it.
    let chosen = HandOverInput {
        to_membership_id: w.staff.membership_id,
        activation,
        reason: reason.into(),
    };
    let refused = hand_over(&engine, &caller(&helper), &meta(), id, &chosen)
        .await
        .unwrap_err();
    assert_eq!(refused.details[0].field, "caller");
    assert_eq!(refused.details[0].code, "PREPARED_THE_RUN");
    for (to, code) in [(&helper, "PREPARED_THE_RUN"), (&w.hr, "OWN_REQUEST")] {
        let input = HandOverInput {
            to_membership_id: to.membership_id,
            activation,
            reason: reason.into(),
        };
        let refused = hand_over(&engine, &caller(&other), &meta(), id, &input)
            .await
            .unwrap_err();
        assert_eq!(refused.details[0].code, code);
    }
    decide_for(&engine, &caller(&other), &meta(), id, &decision)
        .await
        .unwrap();
    drain(&w).await;
    assert_eq!(state(&w, run).await.0, RunStatus::Approved);
    w.db.drop_database().await;
}

/// T-0206 with T-0203: a correction of October changes what November pays, so whoever made it neither approves
/// November in the owner's place nor gets the step. The run of a month without it is open to him.
#[tokio::test]
async fn whoever_made_a_correction_the_run_pays_never_approves_it_in_a_place() {
    use approvals::stand_in::{DecideForInput, HandOverInput, decide_for, hand_over};
    use payroll::corrections::{
        PayslipCorrectedLine, PayslipCorrectionDraft, PayslipCorrectionInput,
        PayslipCorrectionStart, create, preview,
    };

    let w = world().await;
    let admin = || {
        member_with_role(
            w.db.migrator(),
            w.db.app_user(),
            w.tenant,
            DefaultRole::HrAdmin,
        )
    };
    let (other, corrector) = (admin().await, admin().await);
    let engine = w
        .module
        .attendance
        .approvals
        .clone()
        .with_stand_in_guard(Arc::new(payroll::stand_in::PreparersGuard));
    let sent = async |run: Uuid| {
        let sent = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
            .await
            .unwrap();
        let id = sent.approval_request_id.unwrap();
        let detail = approvals::requests::get(&engine, &caller(&w.owner), id)
            .await
            .unwrap();
        (id, detail.request.activation)
    };
    let reason = "Synthetic: the owner is travelling";
    let approve_at = |activation| DecideForInput {
        decision: Decision::Approve,
        activation,
        reason: reason.into(),
    };

    let october = calculated(&w, "2026-10").await;
    approve(&w, october).await;
    lock(&w, october).await;
    let draft = PayslipCorrectionDraft {
        start_from: Some(PayslipCorrectionStart::Paid),
        keep: None,
        lines: Some(vec![PayslipCorrectedLine {
            code: "BONUS".into(),
            days: None,
            minutes: None,
            amount: Some(Money::from_halalas(10_000)),
        }]),
    };
    let him = caller(&corrector);
    let shown = preview(&w.module, &him, october, w.saudi, &draft)
        .await
        .unwrap();
    let input = PayslipCorrectionInput {
        draft,
        check: shown.check,
        reason: "Synthetic reason".into(),
        consent_on: None,
    };
    create(&w.module, &him, &meta(), october, w.saudi, &input)
        .await
        .unwrap();

    let november = calculated(&w, "2026-11").await;
    let paying = payslip_of(&w, november, w.saudi).await;
    assert_eq!(amount(&paying, "CORRECTION_ADDED"), Some(10_000));
    let (id, activation) = sent(november).await;
    let refused = decide_for(&engine, &him, &meta(), id, &approve_at(activation))
        .await
        .unwrap_err();
    assert_eq!(refused.details[0].code, "PREPARED_THE_RUN");
    let to_him = HandOverInput {
        to_membership_id: corrector.membership_id,
        activation,
        reason: reason.into(),
    };
    let refused = hand_over(&engine, &caller(&other), &meta(), id, &to_him)
        .await
        .unwrap_err();
    assert_eq!(refused.details[0].code, "PREPARED_THE_RUN");
    decide_for(
        &engine,
        &caller(&other),
        &meta(),
        id,
        &approve_at(activation),
    )
    .await
    .unwrap();
    drain(&w).await;
    assert_eq!(state(&w, november).await.0, RunStatus::Approved);

    // December takes nothing of it any more: he had no hand in that run.
    let december = calculated(&w, "2026-12").await;
    let (id, activation) = sent(december).await;
    decide_for(&engine, &him, &meta(), id, &approve_at(activation))
        .await
        .unwrap();
    w.db.drop_database().await;
}

// --- T-0223: a change saved while the run is checked -----------------------------------------------

/// Waits until a session of this database stands in front of a lock.
async fn one_waits(w: &World) {
    let admin = w.db.admin_pool().await;
    for _ in 0..800 {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity WHERE datname = $1 AND wait_event_type = 'Lock'",
        )
        .bind(w.db.name())
        .fetch_one(&admin)
        .await
        .unwrap();
        if waiting >= 1 {
            admin.close().await;
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("the check never reached the payslips");
}

/// Runs `step` (sending or locking the run) and commits `change` in the middle of its calculation: the
/// test holds the stored payslips, which the calculation replaces after it has read its inputs.
async fn while_checked<T>(
    w: &World,
    run: Uuid,
    step: impl Future<Output = T>,
    change: impl Future<Output = ()>,
) -> T {
    let mut gate = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let held: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM payroll_payslips WHERE tenant_id = $1 AND run_id = $2 FOR UPDATE",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(run)
    .fetch_all(&mut *gate)
    .await
    .unwrap();
    assert!(!held.is_empty());
    let (done, ()) = tokio::join!(step, async {
        one_waits(w).await;
        change.await;
        gate.rollback().await.unwrap();
    });
    done
}

/// HR saves a new basic salary in the employee's contract.
async fn raise(w: &World, employee: Uuid, basic: i64) {
    let hr = caller(&w.hr);
    let ctx = people::Ctx {
        database: w.db.app_user(),
        keyring: None,
        caller: &hr,
    };
    let contract = people::contracts::list(&ctx, employee)
        .await
        .unwrap()
        .items
        .remove(0);
    let input = people::contracts::ContractInput {
        contract_type: contract.contract_type,
        start_date: contract.start_date,
        end_date: contract.end_date,
        probation_end_date: contract.probation_end_date,
        weekly_hours: contract.weekly_hours,
        basic_salary: Money::from_halalas(basic),
        housing_allowance: contract.housing_allowance,
        other_allowances: contract.other_allowances,
        employment_kind: None,
        work_days_per_week: None,
        eos_applies: None,
    };
    people::contracts::update(&ctx, &meta(), employee, contract.id, &input)
        .await
        .unwrap();
}

/// A salary saved while the run is being sent or locked is not missed: nothing is sent or locked with
/// the old pay. A change that moves no pay of the month only costs a second look.
#[tokio::test]
async fn a_change_saved_while_the_run_is_checked_is_not_missed() {
    let w = world().await;
    let hr = caller(&w.hr);
    let meta = meta();
    let wage_changed = |error: kernel::AppError| {
        let (code, details) = refusal_of(error);
        assert_eq!(code, ErrorCode::Conflict);
        assert_eq!(
            details,
            [
                detail("run", "INPUTS_CHANGED"),
                detail("employee:SAU01", "WAGE_CHANGED")
            ]
        );
    };
    let basic = async |run: Uuid| amount(&payslip_of(&w, run, w.saudi).await, "BASIC");
    let run = calculated_for(&w, w.entity, "2026-11").await;

    let sending = payroll::runs::review(&w.module, &hr, &meta, run);
    let sent = while_checked(&w, run, sending, raise(&w, w.saudi, 1_100_000)).await;
    wage_changed(sent.unwrap_err());
    assert_eq!(state(&w, run).await, (RunStatus::Calculated, true));
    assert_eq!(basic(run).await, Some(1_000_000));

    calculate(&w, run).await;
    approve(&w, run).await;
    let locking = payroll::runs::lock(&w.module, &hr, &meta, run);
    let locked = while_checked(&w, run, locking, raise(&w, w.saudi, 1_200_000)).await;
    wage_changed(locked.unwrap_err());
    assert_eq!(state(&w, run).await, (RunStatus::Calculated, true));
    assert_eq!(basic(run).await, Some(1_100_000));

    // A component that starts after the month: checked again, then locked.
    calculate(&w, run).await;
    approve(&w, run).await;
    let locking = payroll::runs::lock(&w.module, &hr, &meta, run);
    let later = async {
        let transport = PayComponentInput {
            code: Some("TRANSPORT".into()),
            name_ar: "بدل نقل".into(),
            name_en: Some("Transport".into()),
            amount: Money::from_halalas(40_000),
            effective_from: CivilDate::from_ymd(2027, 1, 1).unwrap(),
            effective_to: None,
        };
        payroll::components::create(&w.module, &hr, &meta, w.saudi, &transport)
            .await
            .unwrap();
    };
    let locked = while_checked(&w, run, locking, later).await.unwrap();
    assert_eq!(locked.status, RunStatus::Locked);
    assert_eq!(basic(run).await, Some(1_200_000));
    w.db.drop_database().await;
}

// --- T-0226: deleting a run that was never sent ---------------------------------------------------

async fn delete_run(w: &World, who: &Principal, run: Uuid) -> Result<(), kernel::AppError> {
    payroll::run_delete::delete(&w.module, &caller(who), &meta(), run).await
}

async fn number_of(w: &World, statement: &'static str) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let number = sqlx::query_scalar(statement)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    number
}

/// The Saudi has a loan with one installment in November and a penalty for November.
async fn loan_and_penalty(w: &World) {
    elsewhere(
        w,
        &[
            "INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
             VALUES ($1, $2, 'LOAN', 30000, 1, DATE '2026-11-01')",
            "INSERT INTO loan_installments (tenant_id, loan_id, seq, due_month, amount) \
             SELECT tenant_id, id, 1, DATE '2026-11-01', 30000 FROM loans WHERE tenant_id = $1 AND employee_id = $2",
            "UPDATE loans SET status = 'ACTIVE', decided_at = now() WHERE tenant_id = $1 AND employee_id = $2",
            "UPDATE loans SET disbursed_on = DATE '2026-11-05', disbursement_method = 'CASH', \
             disbursement_recorded_at = now() WHERE tenant_id = $1 AND employee_id = $2",
            "INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, discovered_on, \
             prior_count, occurrence, penalty_kind, deduction_bp, daily_wage, deduction_amount, investigation_notes) \
             VALUES ($1, $2, 'LATE_15', DATE '2026-11-10', DATE '2026-11-10', 0, 1, 'DEDUCTION', 1000, 33333, 3333, \
             'Synthetic investigation')",
            "UPDATE discipline_violations SET status = 'APPROVED', decided_at = now(), \
             deduct_month = DATE '2026-11-01' WHERE tenant_id = $1 AND employee_id = $2",
        ],
        w.saudi,
    )
    .await;
}

/// A calculated run goes with everything it has, and what it held is free: the same month for the
/// same people gives the same pay again.
#[tokio::test]
async fn a_run_that_was_never_sent_is_deleted_and_frees_what_it_held() {
    const HELD: &str = "SELECT (SELECT count(*) FROM loan_installments WHERE payroll_run_id IS NOT NULL) \
                        + (SELECT count(*) FROM discipline_violations WHERE payroll_run_id IS NOT NULL)";
    let w = world().await;
    loan_and_penalty(&w).await;
    let run = calculated_for(&w, w.entity, "2026-11").await;
    let first = payslip_of(&w, run, w.saudi).await;
    assert_eq!(amount(&first, "LOAN_INSTALLMENT"), Some(30_000));
    assert_eq!(number_of(&w, HELD).await, 2);
    add_bonus(&w, run, w.saudi, 40_000).await;

    // Who may only read runs does not delete one; another company does not find it.
    let error = delete_run(&w, &w.officer, run).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    let error = delete_run(&w, &stranger, run).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);

    // The preview says what goes, and changes nothing.
    let seen = payroll::run_delete::preview(&w.module, &caller(&w.hr), run)
        .await
        .unwrap();
    assert!(seen.people > 0);
    assert_eq!(
        (
            seen.entries,
            seen.files,
            seen.loan_installments,
            seen.penalties,
            seen.refunds
        ),
        (1, 0, 1, 1, 0)
    );
    assert!(seen.later_runs.is_empty());
    assert_eq!(number_of(&w, HELD).await, 2);
    assert_eq!(payslip_of(&w, run, w.saudi).await, first);

    // Two people at once: one deletes it, the other finds nothing.
    let (one, two) = tokio::join!(delete_run(&w, &w.hr, run), delete_run(&w, &w.owner, run));
    assert!(one.is_ok() != two.is_ok());
    let refused = [one, two].into_iter().find_map(Result::err).unwrap();
    assert_eq!(refused.code, ErrorCode::NotFound);
    for statement in [
        HELD,
        "SELECT count(*) FROM payroll_runs",
        "SELECT count(*) FROM payroll_run_entries",
        "SELECT count(*) FROM payroll_payslips",
    ] {
        assert_eq!(number_of(&w, statement).await, 0, "{statement}");
    }
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let kept: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT before_data FROM audit_events WHERE entity_id = $1 AND action = 'payroll.run.delete'",
    )
    .bind(run)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0]["month"], "2026-11");
    assert_eq!(kept[0]["status"], "CALCULATED");
    assert_eq!(kept[0]["entries"], 1);
    assert_eq!(kept[0]["loan_installments_released"], 1);
    assert_eq!(kept[0]["disciplinary_penalties_released"], 1);
    assert!(kept[0]["employee_count"].as_i64().unwrap() > 0);

    // The month starts again, with the loan and the penalty in it.
    let again = calculated_for(&w, w.entity, "2026-11").await;
    let second = payslip_of(&w, again, w.saudi).await;
    assert_eq!(second.lines, first.lines);
    w.db.drop_database().await;
}

/// What becomes free belongs into the next run: a later run with that person asks for a new
/// calculation and then carries it; one that was already sent is named, and stays as it is.
#[tokio::test]
async fn a_later_run_asks_for_a_calculation_when_something_becomes_free() {
    let w = world().await;
    loan_and_penalty(&w).await;
    let november = calculated_for(&w, w.entity, "2026-11").await;
    let december = calculated_for(&w, w.entity, "2026-12").await;
    assert_eq!(
        amount(&payslip_of(&w, december, w.saudi).await, "LOAN_INSTALLMENT"),
        None
    );
    let seen = payroll::run_delete::preview(&w.module, &caller(&w.hr), november)
        .await
        .unwrap();
    let later: Vec<_> = seen
        .later_runs
        .iter()
        .map(|run| (run.run_id, run.month.as_str(), run.status, run.people))
        .collect();
    assert_eq!(later, [(december, "2026-12", RunStatus::Calculated, 1)]);
    assert_eq!(state(&w, december).await, (RunStatus::Calculated, false));

    delete_run(&w, &w.hr, november).await.unwrap();
    assert_eq!(state(&w, december).await, (RunStatus::Calculated, true));
    calculate(&w, december).await;
    assert_eq!(
        amount(&payslip_of(&w, december, w.saudi).await, "LOAN_INSTALLMENT"),
        Some(30_000)
    );

    // December holds them now; January was sent. January is named and not touched.
    let january = calculated_for(&w, w.entity, "2027-01").await;
    payroll::runs::review(&w.module, &caller(&w.hr), &meta(), january)
        .await
        .unwrap();
    let seen = payroll::run_delete::preview(&w.module, &caller(&w.hr), december)
        .await
        .unwrap();
    assert_eq!(seen.later_runs.len(), 1);
    assert_eq!(seen.later_runs[0].status, RunStatus::Reviewed);
    delete_run(&w, &w.hr, december).await.unwrap();
    assert_eq!(state(&w, january).await, (RunStatus::Reviewed, false));
    w.db.drop_database().await;
}

/// Two months deleted at the same moment, each touching the other's people: both go.
#[tokio::test]
async fn two_runs_are_deleted_at_once() {
    let w = world().await;
    loan_and_penalty(&w).await;
    let november = calculated_for(&w, w.entity, "2026-11").await;
    let december = calculated_for(&w, w.entity, "2026-12").await;
    let (one, two) = tokio::join!(
        delete_run(&w, &w.hr, november),
        delete_run(&w, &w.owner, december)
    );
    one.unwrap();
    two.unwrap();
    assert_eq!(number_of(&w, "SELECT count(*) FROM payroll_runs").await, 0);
    w.db.drop_database().await;
}

/// Deleting and calculating at the same moment: one waits for the other, and nothing is left held by a
/// run that is gone.
#[tokio::test]
async fn a_run_is_not_calculated_and_deleted_at_once() {
    let w = world().await;
    let run = calculated_for(&w, w.entity, "2026-11").await;
    let (hr, meta) = (caller(&w.hr), meta());
    let (calculated, deleted) = tokio::join!(
        payroll::runs::calculate_run(&w.module, &hr, &meta, run),
        delete_run(&w, &w.owner, run)
    );
    deleted.unwrap();
    if let Err(error) = calculated {
        assert_eq!(error.code, ErrorCode::NotFound);
    }
    assert_eq!(
        number_of(&w, "SELECT count(*) FROM payroll_payslips").await,
        0
    );
    w.db.drop_database().await;
}

/// Once sent, a run stays: while it is sent, after it came back, and for the database as well.
#[tokio::test]
async fn a_run_that_was_ever_sent_is_not_deleted() {
    const DELETE: &str = "DELETE FROM payroll_runs WHERE id = $1";
    let w = world().await;
    let run = calculated_for(&w, w.entity, "2026-11").await;
    let sent = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    let kept = |error: kernel::AppError, code: &str| {
        assert_eq!(
            refusal_of(error),
            (ErrorCode::Conflict, vec![detail("status", code)])
        );
    };
    kept(
        delete_run(&w, &w.hr, run).await.unwrap_err(),
        "RUN_NOT_OPEN",
    );
    owner_decides(&w, sent.approval_request_id.unwrap(), Decision::Reject)
        .await
        .unwrap();
    drain(&w).await;
    // Back, and calculated again: it looks like a run that was never sent.
    calculate(&w, run).await;
    assert_eq!(state(&w, run).await.0, RunStatus::Calculated);
    kept(delete_run(&w, &w.hr, run).await.unwrap_err(), "WAS_SENT");
    let error = payroll::run_delete::preview(&w.module, &caller(&w.hr), run)
        .await
        .unwrap_err();
    kept(error, "WAS_SENT");

    // Without its payslips and entries nothing else would stop the database.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for statement in [
        "DELETE FROM payroll_payslips WHERE run_id = $1",
        // Not even when the two columns are emptied: the approval request stays.
        "UPDATE payroll_runs SET reviewed_at = NULL, approval_request_id = NULL WHERE id = $1",
    ] {
        sqlx::query(statement)
            .bind(run)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    let error = sqlx::query(DELETE)
        .bind(run)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    let code = error.as_database_error().and_then(|e| e.code());
    assert_eq!(code.as_deref(), Some("23514"));
    tx.rollback().await.unwrap();

    // A worker never deletes a run, not even one that was never sent.
    let december = calculated_for(&w, w.entity, "2026-12").await;
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    let error = sqlx::query(DELETE)
        .bind(december)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    let code = error.as_database_error().and_then(|e| e.code());
    assert_eq!(code.as_deref(), Some("42501"));
    tx.rollback().await.unwrap();

    // Locked.
    approve(&w, run).await;
    lock(&w, run).await;
    kept(
        delete_run(&w, &w.hr, run).await.unwrap_err(),
        "RUN_NOT_OPEN",
    );
    w.db.drop_database().await;
}

/// At every attempt to send a run something is saved between its check and its last look: the trigger
/// stands in for colleagues and devices that never stop. Its audit row is `action` with `after`.
async fn save_at_every_try(w: &World, action: &str, after: serde_json::Value) {
    let mut tx = w.db.migrator().begin().await.unwrap();
    sqlx::raw_sql(
        "CREATE TABLE IF NOT EXISTS test_saved (action text, after_data jsonb); \
         DELETE FROM test_saved; \
         GRANT SELECT ON test_saved TO app_user; \
         CREATE OR REPLACE FUNCTION test_save() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN \
           INSERT INTO audit_events (tenant_id, actor_kind, action, entity_type, after_data) \
           SELECT NEW.tenant_id, 'SYSTEM', action, 'synthetic', after_data FROM test_saved; \
           RETURN NULL; END $$; \
         CREATE OR REPLACE TRIGGER test_save AFTER UPDATE ON payroll_runs FOR EACH ROW \
           WHEN (NEW.status = 'REVIEWED' AND OLD.status = 'CALCULATED') EXECUTE FUNCTION test_save();",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("INSERT INTO test_saved (action, after_data) VALUES ($1, $2)")
        .bind(action)
        .bind(after)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// T-0223: contracts that change at every try end in PAYROLL_BUSY with nothing done. A device that
/// records the new month all the time, or an edited address, does not hold the run up.
#[tokio::test]
async fn only_changes_of_the_pay_hold_a_run_up() {
    let w = world().await;
    let hr = caller(&w.hr);
    let run = calculated_for(&w, w.entity, "2026-11").await;
    let punch_at = |at: DateTime<Utc>| {
        serde_json::json!({
            "employee_id": w.saudi, "punched_at": kernel::Timestamp::from_datetime(at), "direction": "IN",
        })
    };
    let november = Utc.with_ymd_and_hms(2026, 11, 24, 5, 0, 0).unwrap();
    for (action, after) in [
        ("people.contract.update", serde_json::json!({})),
        ("time.punch.create", punch_at(november)),
    ] {
        save_at_every_try(&w, action, after).await;
        let error = payroll::runs::review(&w.module, &hr, &meta(), run)
            .await
            .unwrap_err();
        assert_eq!(
            refusal_of(error),
            (ErrorCode::Conflict, vec![detail("run", "PAYROLL_BUSY")]),
            "{action}"
        );
        assert_eq!(state(&w, run).await, (RunStatus::Calculated, false));
        let kept = payroll::runs::get(&w.module, &hr, run).await.unwrap();
        assert_eq!(kept.approval_request_id, None, "nothing was sent");
    }

    // October: nobody had punched at all, and a punch of today is none of October.
    let october = calculated_for(&w, w.entity, "2026-10").await;
    let today = Utc.with_ymd_and_hms(2026, 12, 11, 5, 0, 0).unwrap();
    for (run, action, after) in [
        (run, "people.personal.update", serde_json::json!({})),
        (october, "time.punch.create", punch_at(today)),
    ] {
        save_at_every_try(&w, action, after).await;
        let sent = payroll::runs::review(&w.module, &hr, &meta(), run)
            .await
            .unwrap();
        assert_eq!(sent.status, RunStatus::Reviewed, "{action}");
    }
    w.db.drop_database().await;
}

// --- T-0278 S0: the records behind an amount ------------------------------------------------------

/// (line code, kind, record, amount) of the records behind a payslip, by code and amount.
fn sources(payslip: &Payslip) -> Vec<(&str, PayslipSourceKind, Uuid, Option<i64>)> {
    let mut found: Vec<_> = payslip
        .facts
        .sources
        .iter()
        .map(|s| (s.code.as_str(), s.record_kind, s.record_id, s.amount))
        .collect();
    found.sort_by_key(|&(code, _, id, amount)| (code.to_owned(), amount, id));
    found
}

/// The only record of a table that the statement finds for the employee.
async fn record_of(w: &World, statement: &'static str, employee: Uuid) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let id = sqlx::query_scalar(statement)
        .bind(employee)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    id
}

/// Each automatic amount names its record with its own part of the line. None of it is an entry: it is neither
/// changed nor deleted nor added by hand. A penalty deducted in part keeps its source after the lock, when the
/// violation itself no longer names the run.
#[tokio::test]
async fn an_automatic_amount_names_its_record_and_is_no_entry() {
    let w = world().await;
    let hr = caller(&w.hr);
    loan_and_penalty(&w).await;
    // A second penalty, far above five days' wage: this month takes a part of it.
    elsewhere(
        &w,
        &[
            "INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, discovered_on, \
             prior_count, occurrence, penalty_kind, deduction_bp, daily_wage, deduction_amount, investigation_notes) \
             VALUES ($1, $2, 'LATE_30', DATE '2026-11-12', DATE '2026-11-12', 0, 1, 'DEDUCTION', 1000, 33333, 900000, \
             'Synthetic investigation')",
            "UPDATE discipline_violations SET status = 'APPROVED', decided_at = now(), \
             deduct_month = DATE '2026-11-01' WHERE tenant_id = $1 AND employee_id = $2 AND violation_code = 'LATE_30'",
        ],
        w.saudi,
    )
    .await;
    let of = async |statement| record_of(&w, statement, w.saudi).await;
    let loan = of("SELECT id FROM loans WHERE employee_id = $1").await;
    let small = of("SELECT id FROM discipline_violations WHERE employee_id = $1 AND violation_code = 'LATE_15'").await;
    let big = of("SELECT id FROM discipline_violations WHERE employee_id = $1 AND violation_code = 'LATE_30'").await;
    let leave =
        of("SELECT id FROM leave_requests WHERE employee_id = $1 AND start_date = '2026-11-22'")
            .await;

    let run = calculated_for(&w, w.entity, "2026-11").await;
    let slip = payslip_of(&w, run, w.saudi).await;
    let penalties = amount(&slip, "DISCIPLINARY_DEDUCTION").unwrap();
    assert!(penalties > 3_333 && penalties < 903_333, "deducted in part");
    let expected = [
        (
            "DISCIPLINARY_DEDUCTION",
            PayslipSourceKind::Violation,
            small,
            Some(3_333),
        ),
        (
            "DISCIPLINARY_DEDUCTION",
            PayslipSourceKind::Violation,
            big,
            Some(penalties - 3_333),
        ),
        (
            "LOAN_INSTALLMENT",
            PayslipSourceKind::Loan,
            loan,
            amount(&slip, "LOAN_INSTALLMENT"),
        ),
        (
            "UNPAID_LEAVE",
            PayslipSourceKind::LeaveRequest,
            leave,
            amount(&slip, "UNPAID_LEAVE"),
        ),
    ];
    assert_eq!(sources(&slip), expected);
    // The type of the loan, and of nothing else (S10).
    for source in &slip.facts.sources {
        let kind = source.loan_type.as_ref().map(|of| of.kind);
        let expected = (source.record_id == loan).then_some(loans::loans::LoanKind::Loan);
        assert_eq!(kind, expected);
    }

    // None of them is an entry of the run.
    let entries = payroll::runs::list_entries(&w.module, &hr, run)
        .await
        .unwrap();
    assert!(entries.items.is_empty());
    for (code, _, record, _) in expected {
        let update = RunEntryUpdate {
            expected_version: 1,
            amount: Some(Money::from_halalas(1)),
            reason: Some("Synthetic reason".into()),
            ..RunEntryUpdate::default()
        };
        let error = payroll::runs::update_entry(&w.module, &hr, &meta(), run, record, &update)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound, "{code}");
        let error = payroll::runs::delete_entry(&w.module, &hr, &meta(), run, record, 1)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound, "{code}");
        // Nor can a line of that code be typed beside it.
        let typed = entry(w.saudi, EntryKind::Deduction, code, 1, 0);
        let error = payroll::runs::add_entry(&w.module, &hr, &meta(), run, &typed)
            .await
            .unwrap_err();
        assert_eq!(error.details[0].code, "RESERVED_CODE", "{code}");
    }
    assert_eq!(payslip_of(&w, run, w.saudi).await, slip);

    approve(&w, run).await;
    lock(&w, run).await;
    let free =
        "SELECT id FROM discipline_violations WHERE employee_id = $1 AND payroll_run_id IS NULL";
    assert_eq!(of(free).await, big, "it waits for the next run");
    assert_eq!(sources(&payslip_of(&w, run, w.saudi).await), expected);
    w.db.drop_database().await;
}

/// Two loans of one rule have one line and one column; the column says what each loan type is of it, the file can have a column for
/// each, and an advance taken back by hand is a part without a type. The totals are those of the whole lines.
#[tokio::test]
async fn a_column_of_loans_is_told_apart_by_loan_type() {
    use calamine::Data;

    let w = world().await;
    loan_and_penalty(&w).await;
    elsewhere(
        &w,
        &[
            "INSERT INTO loan_types (tenant_id, kind, name_ar, name_en) \
             SELECT tenant_id, 'LOAN', 'قرض اصطناعي', 'Synthetic car loan' FROM employees WHERE tenant_id = $1 AND id = $2",
            "INSERT INTO loans (tenant_id, employee_id, kind, loan_type_id, principal, installment_count, first_month) \
             SELECT tenant_id, $2, 'LOAN', id, 20000, 1, DATE '2026-11-01' FROM loan_types \
             WHERE tenant_id = $1 AND name_en = 'Synthetic car loan'",
            "INSERT INTO loan_installments (tenant_id, loan_id, seq, due_month, amount) \
             SELECT tenant_id, id, 1, DATE '2026-11-01', 20000 FROM loans \
             WHERE tenant_id = $1 AND employee_id = $2 AND principal = 20000",
            "UPDATE loans SET status = 'ACTIVE', decided_at = now() \
             WHERE tenant_id = $1 AND employee_id = $2 AND principal = 20000",
            "UPDATE loans SET disbursed_on = DATE '2026-11-05', disbursement_method = 'CASH', disbursement_recorded_at = now() \
             WHERE tenant_id = $1 AND employee_id = $2 AND principal = 20000",
        ],
        w.saudi,
    )
    .await;
    let run = calculated_for(&w, w.entity, "2026-11").await;
    add(
        &w,
        run,
        &entry(w.saudi, EntryKind::Deduction, "ADVANCE_RECOVERY", 1_500, 0),
    )
    .await;
    calculate(&w, run).await;
    let slip = payslip_of(&w, run, w.saudi).await;
    assert_eq!(amount(&slip, "LOAN_INSTALLMENT"), Some(50_000));

    let read = payroll::columns::run_columns(&w.module, &caller(&w.hr), run)
        .await
        .unwrap();
    let of = |code: &str| read.columns.iter().find(|one| one.code == code).unwrap();
    let installments = of("LOAN_INSTALLMENT");
    assert_eq!(installments.amount.halalas(), 50_000);
    let parts: BTreeMap<&str, i64> = installments
        .loan_types
        .iter()
        .map(|one| (one.name_en.as_str(), one.amount.halalas()))
        .collect();
    let (_, ready) = loans::loans::LoanKind::Loan.names();
    assert_eq!(
        parts,
        BTreeMap::from([(ready, 30_000), ("Synthetic car loan", 20_000)])
    );
    assert!(
        installments
            .loan_types
            .iter()
            .all(|one| one.employee_count == 1)
    );
    let car = installments
        .loan_types
        .iter()
        .find(|one| one.name_en == "Synthetic car loan")
        .and_then(|one| one.loan_type_id)
        .unwrap();
    let by_hand = of("ADVANCE_RECOVERY");
    let [rest] = &by_hand.loan_types[..] else {
        panic!("{by_hand:?}")
    };
    assert_eq!((rest.loan_type_id, rest.amount), (None, by_hand.amount));
    assert_eq!(
        rest.name_en,
        format!("{} (without a loan type)", by_hand.name_en)
    );
    assert!(of("BASIC").loan_types.is_empty());
    for row in &read.rows {
        let sum: i64 = row.loan_types.iter().map(|one| one.amount.halalas()).sum();
        assert_eq!(sum, row.totals.loan_installments.halalas());
        assert_eq!(row.loan_types.is_empty(), row.employee_id != w.saudi);
    }
    assert_eq!(read.totals.loan_installments.halalas(), 51_500);

    let item =
        |code: &str| serde_json::json!({ "column": "ITEM", "code": code, "kind": "DEDUCTION" });
    let (mut typed, mut other) = (item("LOAN_INSTALLMENT"), item("ADVANCE_RECOVERY"));
    typed["loan_type_id"] = serde_json::json!(car);
    other["loan_type_rest"] = serde_json::json!(true);
    let columns = serde_json::json!([item("LOAN_INSTALLMENT"), typed, other]);
    let rows = table_file(&w, &w.officer, run, vec![w.saudi], columns)
        .await
        .unwrap();
    let head = rows
        .iter()
        .position(|row| row[0] == Data::String("Employee number".to_owned()))
        .unwrap();
    assert_eq!(rows[head][3], Data::String("Synthetic car loan".to_owned()));
    assert_eq!(rows[head][4], Data::String(rest.name_en.clone()));
    let cells = [500.0, 200.0, 15.0].map(Data::Float);
    assert_eq!(rows[head + 1][2..5], cells);
    assert_eq!(rows[head + 2][2..5], cells, "the total row");

    let mut nobody = item("LOAN_INSTALLMENT");
    nobody["loan_type_rest"] = serde_json::json!(true);
    let both = typed_and_rest(item("LOAN_INSTALLMENT"), car);
    let of_net = serde_json::json!({ "column": "NET", "loan_type_id": car });
    for (column, wanted) in [
        (nobody, "NOT_IN_RUN"),
        (both, "NOT_ALLOWED"),
        (of_net, "NOT_ALLOWED"),
    ] {
        let columns = serde_json::json!([column]);
        let error = table_file(&w, &w.officer, run, vec![w.saudi], columns)
            .await
            .unwrap_err();
        assert_eq!(error.details[0].code, wanted);
    }
    w.db.drop_database().await;
}

fn typed_and_rest(mut column: serde_json::Value, id: Uuid) -> serde_json::Value {
    column["loan_type_id"] = serde_json::json!(id);
    column["loan_type_rest"] = serde_json::json!(true);
    column
}

/// Several leave requests in one line share its amount; a sick leave paid in full is behind no deduction.
#[tokio::test]
async fn leave_requests_behind_one_line_share_it() {
    let w = world().await;
    // Thirty sick days at full pay end on 2 November; the next one is at 75 %.
    approved_leave(&w, w.saudi, "sick", "2026-10-04", "2026-11-02").await;
    approved_leave(&w, w.saudi, "sick", "2026-11-09", "2026-11-09").await;
    // Beside the unpaid 22 and 23 November he has.
    approved_leave(&w, w.saudi, "unpaid", "2026-11-18", "2026-11-18").await;
    let run = calculated_for(&w, w.entity, "2026-11").await;
    let slip = payslip_of(&w, run, w.saudi).await;
    let found = sources(&slip);
    let by_code = |code: &str| -> Vec<_> {
        let of_code = found.iter().filter(|(other, ..)| *other == code);
        of_code
            .map(|&(_, kind, id, amount)| (kind, id, amount))
            .collect()
    };
    let reduced = record_of(
        &w,
        "SELECT id FROM leave_requests WHERE employee_id = $1 AND start_date = '2026-11-09'",
        w.saudi,
    )
    .await;
    let kind = PayslipSourceKind::LeaveRequest;
    let quarter = amount(&slip, "SICK_LEAVE_REDUCED");
    assert!(quarter.is_some());
    assert_eq!(by_code("SICK_LEAVE_REDUCED"), [(kind, reduced, quarter)]);
    let unpaid = by_code("UNPAID_LEAVE");
    assert_eq!(unpaid.len(), 2);
    assert!(unpaid.iter().all(|(_, _, amount)| amount.is_none()));
    w.db.drop_database().await;
}

/// A run that was calculated before the sources existed is sent and locked as it is: they are no pay.
#[tokio::test]
async fn a_run_calculated_without_sources_is_not_out_of_date() {
    let w = world().await;
    loan_and_penalty(&w).await;
    let run = calculated_for(&w, w.entity, "2026-11").await;
    assert!(!payslip_of(&w, run, w.saudi).await.facts.sources.is_empty());
    elsewhere(
        &w,
        &["UPDATE payroll_payslips SET facts = facts - 'sources' WHERE tenant_id = $1 AND employee_id = $2"],
        w.saudi,
    )
    .await;
    approve(&w, run).await;
    lock(&w, run).await;
    assert!(payslip_of(&w, run, w.saudi).await.facts.sources.is_empty());
    w.db.drop_database().await;
}

/// The people of the payroll table: join date, work location and kind of employment, null where nothing is recorded.
#[tokio::test]
async fn the_payroll_table_knows_join_date_location_and_kind_of_employment() {
    let w = world().await;
    elsewhere(
        &w,
        &[
            "WITH place AS (INSERT INTO work_locations (tenant_id, code, name_ar, name_en) \
             VALUES ($1, 'SYN1', 'موقع تجريبي', 'Synthetic site') RETURNING id) \
             UPDATE employees SET work_location_id = place.id FROM place WHERE tenant_id = $1 AND employees.id = $2",
            "UPDATE employees SET hire_date = DATE '2021-02-03' WHERE tenant_id = $1 AND id = $2",
        ],
        w.saudi,
    )
    .await;
    let run = calculated_for(&w, w.entity, "2026-11").await;
    let page = PageRequest::new(None, None).unwrap();
    let page = payroll::payslips::list(&w.module, &caller(&w.hr), run, &page)
        .await
        .unwrap();
    let of = |id| page.employees.iter().find(|e| e.employee_id == id).unwrap();
    let saudi = of(w.saudi);
    assert_eq!(saudi.hire_date, CivilDate::from_ymd(2021, 2, 3).unwrap());
    assert_eq!(saudi.work_location_name_ar.as_deref(), Some("موقع تجريبي"));
    assert_eq!(
        saudi.work_location_name_en.as_deref(),
        Some("Synthetic site")
    );
    assert_eq!(
        saudi.employment_kind,
        Some(people::contracts::EmploymentKind::FullTime)
    );
    let without = of(w.no_contract);
    assert_eq!(
        (&without.work_location_name_ar, without.employment_kind),
        (&None, None)
    );
    w.db.drop_database().await;
}
