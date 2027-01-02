//! T-0202 against a real PostgreSQL: what stops or spoils a salary before the run, said by the
//! calculation itself, and the steps of the month with the people they wait for. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use kernel::{CivilDate, ErrorCode, FakeClock, Money, PageRequest, TenantContext};
use payroll::Payroll;
use payroll::month::{
    PayrollCheckEffect, PayrollCheckPlace, PayrollCheckReason, PayrollMonthCheck,
    PayrollMonthState, PayrollMonthStep, PayrollMonthStepCode, PayrollMonthStepState,
};
use payroll::runs::{EntryKind, PayrollRunInput, RunEntryInput, RunStatus};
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
const MONTH: &str = "2026-11";

struct World {
    db: TestDb,
    tenant: TenantContext,
    module: Payroll,
    /// No employee record.
    owner: Principal,
    /// Linked to HR01, who works in the other legal entity.
    hr: Principal,
    officer: Principal,
    staff: Principal,
    entity: Uuid,
    /// By employee code.
    people: BTreeMap<&'static str, Uuid>,
}

fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

fn day(month: u32, day: u32) -> Option<CivilDate> {
    Some(CivilDate::from_ymd(2026, month, day).unwrap())
}

/// November is complete (2026-12-11) and nobody has a punch.
/// E1: nothing wrong. E2: no contract, no bank account, no identity number. E3: his contract ended in
/// August. E4: his contract ends on 15 November, no identity number. E5: nothing wrong yet.
async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let role = async |role| member_with_role(db.migrator(), db.app_user(), tenant, role).await;
    let owner = role(DefaultRole::Owner).await;
    let hr = role(DefaultRole::HrAdmin).await;
    let officer = role(DefaultRole::HrOfficer).await;
    let own = [("employee", DataScope::OwnSelf)];
    let staff = member(db.migrator(), db.app_user(), tenant, &own).await;

    let t = *tenant.tenant_id.as_uuid();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let mut entities = Vec::new();
    for name in ["Synthetic Main", "Synthetic Other"] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO legal_entities (tenant_id, name_ar, name_en, mhrsd_office_code, mhrsd_sequence) \
             VALUES ($1, 'منشأة', $2, '1', '12345') RETURNING id",
        )
        .bind(t)
        .bind(name)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        entities.push(id);
    }
    // The month is paid from live attendance: the confirmed sheet has its own tests (T-0149).
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) \
         VALUES ($1, 'payroll.attendance_source', 'string', '\"LIVE\"')",
    )
    .bind(t)
    .execute(&mut *tx)
    .await
    .unwrap();
    let mut people = BTreeMap::new();
    for (code, entity) in [
        ("E1", 0),
        ("E2", 0),
        ("E3", 0),
        ("E4", 0),
        ("E5", 0),
        ("HR01", 1),
    ] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', '2020-01-01', $3) \
             RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(entities[entity])
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        people.insert(code, id);
    }
    people::directory::seed_user_link(&mut tx, people["HR01"], hr.membership_id)
        .await
        .unwrap();
    leave::ensure_setup(&mut tx).await.unwrap();
    tx.commit().await.unwrap();

    let module = Payroll::new(
        db.app_user().clone(),
        Arc::new(FakeClock::new(
            Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
        )),
        Arc::new(leave::calendar::LeaveCalendar),
        None,
    );
    let w = World {
        db,
        tenant,
        module,
        owner,
        hr,
        officer,
        staff,
        entity: entities[0],
        people,
    };
    for (code, end) in [
        ("E1", None),
        ("E3", Some("2026-08-31")),
        ("E4", Some("2026-11-15")),
        ("E5", None),
    ] {
        contract(&w, code, end).await;
    }
    for code in ["E1", "E3", "E4", "E5"] {
        elsewhere(&w, &[BANK_ACCOUNT], code).await;
    }
    for code in ["E1", "E3", "E5"] {
        elsewhere(&w, &[IDENTITY], code).await;
    }
    w
}

/// Only whether there is a value matters here, so it is no sealed number.
const BANK_ACCOUNT: &str = "UPDATE employees SET iban_enc = decode(repeat('ab', 40), 'hex'), \
     iban_bidx = sha256(convert_to('b' || employee_code, 'UTF8')) WHERE tenant_id = $1 AND id = $2";
const IDENTITY: &str = "UPDATE employees SET national_id_enc = decode(repeat('ab', 40), 'hex'), \
     national_id_bidx = sha256(convert_to('i' || employee_code, 'UTF8')) WHERE tenant_id = $1 AND id = $2";

async fn contract(w: &World, code: &str, end: Option<&str>) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, end_date, weekly_hours, \
         basic_salary) VALUES ($1, $2, CASE WHEN $3::text IS NULL THEN 'INDEFINITE' ELSE 'FIXED' END, \
         DATE '2020-01-01', $3::date, 48, 600000)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.people[code])
    .bind(end)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// Statements of other modules as the owner of the tables, inside the company ($2 = the employee).
async fn elsewhere(w: &World, statements: &[&'static str], code: &str) {
    let mut tx = w.db.migrator().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(w.tenant.tenant_id.as_uuid().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    for statement in statements {
        let done = sqlx::query(*statement)
            .bind(w.tenant.tenant_id.as_uuid())
            .bind(w.people[code])
            .execute(&mut *tx)
            .await
            .unwrap();
        assert!(done.rows_affected() > 0, "{statement}");
    }
    tx.commit().await.unwrap();
}

async fn number(w: &World, statement: &'static str) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let count = sqlx::query_scalar(statement)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    count
}

async fn check(w: &World) -> PayrollMonthCheck {
    payroll::month::check(&w.module, &caller(&w.officer), w.entity, MONTH)
        .await
        .unwrap()
}

/// The codes per employee code.
fn codes(check: &PayrollMonthCheck) -> BTreeMap<&str, Vec<&str>> {
    check
        .items
        .iter()
        .map(|person| {
            let codes = person.reasons.iter().map(|r| r.code.as_str()).collect();
            (person.employee.employee_code.as_str(), codes)
        })
        .collect()
}

fn reason<'a>(check: &'a PayrollMonthCheck, code: &str) -> &'a PayrollCheckReason {
    check
        .items
        .iter()
        .flat_map(|person| &person.reasons)
        .find(|reason| reason.code == code)
        .unwrap()
}

async fn new_run(w: &World) -> Uuid {
    let input = PayrollRunInput {
        legal_entity_id: w.entity,
        month: MONTH.into(),
    };
    create_run(&w.module, &caller(&w.hr), &RequestMeta::default(), &input)
        .await
        .unwrap()
        .id
}

async fn calculate(w: &World, run: Uuid) {
    payroll::runs::calculate_run(&w.module, &caller(&w.hr), &RequestMeta::default(), run)
        .await
        .unwrap();
}

/// Codes of the check that are no warning of a payslip: the payslip does not know them.
const ONLY_IN_THE_CHECK: [&str; 7] = [
    "NO_IBAN",
    "NO_ID_NUMBER",
    "CONTRACT_ENDS_IN_MONTH",
    "LEAVE_WAITING",
    "CORRECTION_WAITING",
    "LOAN_NOT_PAID_OUT",
    "LOAN_CHANGE_WAITING",
];

/// The stored payslips of `run` warn about exactly what `check` says, person by person.
async fn assert_agrees(w: &World, run: Uuid, check: &PayrollMonthCheck) {
    let page = PageRequest::new(Some(200), None).unwrap();
    let slips = payroll::payslips::list(&w.module, &caller(&w.hr), run, &page)
        .await
        .unwrap()
        .items;
    let mut said = codes(check);
    for slip in &slips {
        let (month, own): (BTreeSet<&str>, BTreeSet<&str>) = slip
            .warnings
            .iter()
            .map(String::as_str)
            .partition(|code| ["ATTENDANCE_PARTIAL", "NO_ATTENDANCE_RECORDED"].contains(code));
        let checked: BTreeSet<&str> = said
            .remove(slip.employee_code.as_str())
            .unwrap_or_default()
            .into_iter()
            .filter(|code| !ONLY_IN_THE_CHECK.contains(code))
            .map(|code| match code {
                "CONTRACT_ENDED" => "NO_CONTRACT",
                other => other,
            })
            .collect();
        assert_eq!(checked, own, "{}", slip.employee_code);
        for code in month {
            assert!(check.month_notes.iter().any(|note| note == code), "{code}");
        }
    }
    assert!(said.is_empty(), "people without a payslip: {said:?}");
    assert_eq!(check.employee_count, i64::try_from(slips.len()).unwrap());
}

#[tokio::test]
async fn faults_are_named_before_any_run_and_the_calculation_agrees() {
    const RUNS: &str = "SELECT count(*) FROM payroll_runs";
    const SLIPS: &str = "SELECT count(*) FROM payroll_payslips";
    let w = world().await;
    let before = check(&w).await;
    assert_eq!((before.run_id, before.run_status), (None, None));
    assert_eq!(
        codes(&before),
        BTreeMap::from([
            ("E2", vec!["NO_CONTRACT", "NO_IBAN", "NO_ID_NUMBER"]),
            ("E3", vec!["CONTRACT_ENDED"]),
            ("E4", vec!["NO_ID_NUMBER", "CONTRACT_ENDS_IN_MONTH"]),
        ])
    );
    assert_eq!((before.employee_count, before.stopped_count), (5, 3));
    assert_eq!(before.month_notes, ["NO_ATTENDANCE_RECORDED"]);
    let ended = reason(&before, "CONTRACT_ENDED");
    assert_eq!(ended.until, day(8, 31));
    assert_eq!(ended.place, PayrollCheckPlace::Contract);
    // T-0229: the run cannot be sent before it is repaired, so he is named first. He is a Saudi.
    assert!(ended.blocks_sending && !ended.article_37);
    assert_eq!(before.items[0].employee.employee_code, "E3");
    assert!(!reason(&before, "NO_CONTRACT").blocks_sending);
    let ends = reason(&before, "CONTRACT_ENDS_IN_MONTH");
    assert_eq!(ends.until, day(11, 15));
    assert_eq!(ends.effect, PayrollCheckEffect::Changes);
    // Nothing stays.
    assert_eq!((number(&w, RUNS).await, number(&w, SLIPS).await), (0, 0));

    // The run says the same, and the check on top of it too.
    let run = new_run(&w).await;
    calculate(&w, run).await;
    assert_agrees(&w, run, &before).await;
    let after = check(&w).await;
    assert_eq!(after.run_id, Some(run));
    assert_eq!(after.run_status, Some(RunStatus::Calculated));
    assert_eq!(after.items, before.items);

    // An entry changed: the check already says what the next calculation will, the run keeps its payslips.
    let entry = RunEntryInput {
        employee_id: w.people["E1"],
        kind: EntryKind::Deduction,
        code: Some("OTHER_DEDUCTION".into()),
        name_ar: None,
        name_en: None,
        amount: Some(Money::from_halalas(900_000)),
        overtime_minutes: None,
        days: None,
        note: Some("synthetic".into()),
        idempotency_key: None,
        consent_on: None,
        reason: None,
        payment_way: None,
    };
    payroll::runs::add_entry(
        &w.module,
        &caller(&w.hr),
        &RequestMeta::default(),
        run,
        &entry,
    )
    .await
    .unwrap();
    let ahead = check(&w).await;
    assert_eq!(
        codes(&ahead)["E1"],
        ["MANUAL_DEDUCTIONS_OVER_HALF_WAGE", "NET_NEGATIVE"]
    );
    let stored = payroll::payslips::get(&w.module, &caller(&w.hr), run, w.people["E1"])
        .await
        .unwrap();
    assert!(stored.net_amount.halalas() > 0, "not calculated yet");
    let stored = payroll::runs::get(&w.module, &caller(&w.hr), run)
        .await
        .unwrap();
    assert!(stored.needs_recalculation);
    calculate(&w, run).await;
    assert_agrees(&w, run, &ahead).await;

    // Repaired at its place: he is gone from the list.
    contract(&w, "E2", None).await;
    elsewhere(&w, &[BANK_ACCOUNT, IDENTITY], "E2").await;
    assert!(!codes(&check(&w).await).contains_key("E2"));
    w.db.drop_database().await;
}

#[tokio::test]
async fn what_waits_for_a_decision_or_a_payout_is_named_with_its_record() {
    let w = world().await;
    let leave = leave_waits(&w).await;
    elsewhere(
        &w,
        &[
            "INSERT INTO time_corrections (tenant_id, employee_id, work_date, check_in_at, reason) \
             VALUES ($1, $2, DATE '2026-11-10', TIMESTAMPTZ '2026-11-10 05:00Z', 'synthetic')",
            // Another month is not this month's matter.
            "INSERT INTO time_corrections (tenant_id, employee_id, work_date, check_in_at, reason) \
             VALUES ($1, $2, DATE '2026-12-02', TIMESTAMPTZ '2026-12-02 05:00Z', 'synthetic')",
            "INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
             VALUES ($1, $2, 'LOAN', 60000, 2, DATE '2026-11-01')",
            "INSERT INTO loan_installments (tenant_id, loan_id, seq, due_month, amount) \
             SELECT l.tenant_id, l.id, s.seq, s.due, 30000 FROM loans l, \
             (VALUES (1, DATE '2026-11-01'), (2, DATE '2026-12-01')) AS s (seq, due) \
             WHERE l.tenant_id = $1 AND l.employee_id = $2",
            "UPDATE loans SET status = 'ACTIVE', decided_at = now() WHERE tenant_id = $1 AND employee_id = $2",
        ],
        "E5",
    )
    .await;
    let found = check(&w).await;
    assert_eq!(
        codes(&found)["E5"],
        ["LEAVE_WAITING", "CORRECTION_WAITING", "LOAN_NOT_PAID_OUT"]
    );
    let waiting = reason(&found, "LEAVE_WAITING");
    assert_eq!(waiting.record_id, Some(leave.id));
    assert_eq!(waiting.approval_request_id, leave.approval_request_id);
    assert_eq!((waiting.from, waiting.until), (day(11, 22), day(11, 23)));
    assert_eq!(reason(&found, "CORRECTION_WAITING").from, day(11, 10));

    // The payout is recorded: the run deducts the installment, the check held none.
    elsewhere(
        &w,
        &[
            "UPDATE loans SET disbursed_on = DATE '2026-11-05', disbursement_method = 'CASH', \
           disbursement_recorded_at = now() WHERE tenant_id = $1 AND employee_id = $2",
        ],
        "E5",
    )
    .await;
    let found = check(&w).await;
    assert_eq!(codes(&found)["E5"], ["LEAVE_WAITING", "CORRECTION_WAITING"]);
    assert_eq!(
        number(
            &w,
            "SELECT count(*) FROM loan_installments WHERE payroll_run_id IS NOT NULL"
        )
        .await,
        0
    );
    let run = new_run(&w).await;
    calculate(&w, run).await;
    assert_agrees(&w, run, &found).await;
    let slip = payroll::payslips::get(&w.module, &caller(&w.hr), run, w.people["E5"])
        .await
        .unwrap();
    assert!(slip.lines.iter().any(|l| l.code == "LOAN_INSTALLMENT"));
    w.db.drop_database().await;
}

/// HR asks for two unpaid days for E5. HR is the only HR admin, so the request waits for the owner.
async fn leave_waits(w: &World) -> leave::requests::LeaveRequest {
    let module = leave::Leave::new(
        w.db.app_user().clone(),
        w.module.attendance.approvals.clock.clone(),
    )
    .with_settlements(Arc::new(leave::demo::NoSettlements));
    leave::requests::submit(
        &module,
        &caller(&w.hr),
        &RequestMeta::default(),
        &leave::requests::LeaveRequestInput {
            day_part: None,
            outside_window_reason: None,
            employee_id: Some(w.people["E5"]),
            leave_type_code: "unpaid".into(),
            start_date: day(11, 22).unwrap(),
            end_date: day(11, 23).unwrap(),
            note: None,
            paper_file_ids: Vec::new(),
            event_date: None,
        },
    )
    .await
    .unwrap()
}

async fn state_as(w: &World, who: &Principal) -> PayrollMonthState {
    payroll::month::state(&w.module, &caller(who), w.entity, MONTH)
        .await
        .unwrap()
}

/// The step that is next, as `who` sees it.
async fn next(w: &World, who: &Principal) -> PayrollMonthStep {
    let state = state_as(w, who).await;
    let step = state
        .steps
        .iter()
        .find(|step| step.state == PayrollMonthStepState::Now)
        .unwrap();
    assert_eq!(state.next_step, Some(step.step));
    step.clone()
}

fn named(step: &PayrollMonthStep) -> Vec<&str> {
    step.waits_for
        .iter()
        .map(|person| person.employee_code.as_str())
        .collect()
}

#[tokio::test]
async fn the_month_names_its_next_step_and_whom_it_waits_for() {
    let w = world().await;
    leave_waits(&w).await;
    // The owner and the HR admin may confirm the attendance; only the HR admin has an employee record.
    let step = next(&w, &w.hr).await;
    assert_eq!(step.step, PayrollMonthStepCode::Attendance);
    assert_eq!((named(&step), step.waits_for_count), (vec!["HR01"], 2));
    assert!(step.waits_for_you && !step.required);
    assert!(!next(&w, &w.officer).await.waits_for_you);

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let t = *w.tenant.tenant_id.as_uuid();
    let sheet: Uuid = sqlx::query_scalar(
        "INSERT INTO time_sheets (tenant_id, legal_entity_id, month) VALUES ($1, $2, DATE '2026-11-01') RETURNING id",
    )
    .bind(t)
    .bind(w.entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let version: Uuid = sqlx::query_scalar(
        "INSERT INTO time_sheet_versions (tenant_id, sheet_id, version_no, closed_through, policy, \
         confirmed_by_membership_id) VALUES ($1, $2, 1, DATE '2026-11-30', '{}', $3) RETURNING id",
    )
    .bind(t)
    .bind(sheet)
    .bind(w.hr.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE time_sheets SET current_version_id = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(t)
        .bind(sheet)
        .bind(version)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // The leave waits for the owner.
    let step = next(&w, &w.owner).await;
    assert_eq!(step.step, PayrollMonthStepCode::Requests);
    assert_eq!((step.waiting_count, step.waits_for_count), (1, 1));
    assert!(step.waits_for_you && named(&step).is_empty());
    assert!(!next(&w, &w.hr).await.waits_for_you);
    elsewhere(
        &w,
        &[
            "UPDATE leave_requests SET status = 'REJECTED', decided_at = now() \
             WHERE tenant_id = $1 AND employee_id = $2",
        ],
        "E5",
    )
    .await;

    let step = next(&w, &w.hr).await;
    assert_eq!(step.step, PayrollMonthStepCode::Calculate);
    assert_eq!((named(&step), step.waits_for_count), (vec!["HR01"], 2));
    // T-0229: HR recorded that the contract of E3 goes on; without it the run is not sent.
    contract(&w, "E3", None).await;
    let run = new_run(&w).await;
    calculate(&w, run).await;
    assert_eq!(next(&w, &w.hr).await.step, PayrollMonthStepCode::Send);

    let open = check(&w).await;
    payroll::runs::review(&w.module, &caller(&w.hr), &RequestMeta::default(), run)
        .await
        .unwrap();
    let step = next(&w, &w.owner).await;
    assert_eq!(step.step, PayrollMonthStepCode::Approve);
    assert!(step.waits_for_you && step.waits_for_count == 1);
    let state = state_as(&w, &w.officer).await;
    assert!(state.month_over);
    assert_eq!(state.run.unwrap().status, RunStatus::Reviewed);

    // A sent run is read, not calculated: the same faults from its own payslips.
    let sent = check(&w).await;
    assert_eq!(sent.run_status, Some(RunStatus::Reviewed));
    assert_eq!(sent.items, open.items);
    w.db.drop_database().await;
}

#[tokio::test]
async fn only_those_who_read_payroll_of_this_company_see_the_month() {
    let w = world().await;
    let both = async |who: &Principal, entity: Uuid, month: &str| {
        let who = caller(who);
        let check = payroll::month::check(&w.module, &who, entity, month).await;
        let state = payroll::month::state(&w.module, &who, entity, month).await;
        (
            check.map(drop).map_err(|e| e.code),
            state.map(drop).map_err(|e| e.code),
        )
    };
    let refused = |code: ErrorCode| (Err(code), Err(code));
    assert_eq!(both(&w.officer, w.entity, MONTH).await, (Ok(()), Ok(())));
    assert_eq!(
        both(&w.staff, w.entity, MONTH).await,
        refused(ErrorCode::Forbidden)
    );
    assert_eq!(
        both(&w.hr, w.entity, "2026-13").await,
        refused(ErrorCode::ValidationFailed)
    );
    assert_eq!(
        both(&w.hr, Uuid::now_v7(), MONTH).await,
        refused(ErrorCode::NotFound)
    );
    // Another company's HR admin, with the id of this one's legal entity.
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::HrAdmin,
    )
    .await;
    assert_eq!(
        both(&stranger, w.entity, MONTH).await,
        refused(ErrorCode::NotFound)
    );
    w.db.drop_database().await;
}
