//! T-0278 S0 against a real PostgreSQL: the run page says who can confirm its attendance sheet, from the rights in the
//! system, and one press tells them, once a Saudi day. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member, member_with_role, set_membership_status, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use approvals::requests::Decision;
use attendance::Attendance;
use attendance::sheet::{self, SheetConfirmInput};
use audit::RequestMeta;
use chrono::{TimeDelta, TimeZone, Utc};
use db::testing::TestDb;
use kernel::{AppError, ErrorCode, FakeClock, TenantContext};
use payroll::Payroll;
use payroll::run_attendance::{RunAttendance, RunAttendanceReminder, RunAttendanceState};
use payroll::runs::PayrollRunInput;
use payroll::time_locks::LockedMonths;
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
const REASON: &str = "Synthetic reason text";
const SHEET: &str = "ATTENDANCE_SHEET_REMINDER";
const REQUEST: &str = "APPROVAL_REMINDER";

/// Nobody has a punch in November 2026: the sheet is confirmed without effect.
struct World {
    db: TestDb,
    tenant: TenantContext,
    module: Payroll,
    time: Attendance,
    clock: Arc<FakeClock>,
    /// May confirm every sheet; no employee record.
    owner: Principal,
    /// May confirm every sheet; is E1.
    hr: Principal,
    /// The payroll rights and nothing else: may not confirm a sheet.
    payer: Principal,
    entity: Uuid,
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

async fn set(w: &World, key: &str, value: &str) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) VALUES ($1, $2, 'string', to_jsonb($3::text)) \
         ON CONFLICT (tenant_id, key) DO UPDATE SET value = EXCLUDED.value",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(key)
    .bind(value)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// A role of the company's own with exactly these rights.
async fn role(tx: &mut db::TenantTx, code: &str, permissions: &[&str]) {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO roles (tenant_id, code, name_ar, name_en) VALUES ($1, $2, 'دور', 'Custom') RETURNING id",
    )
    .bind(tenant)
    .bind(code)
    .fetch_one(&mut **tx)
    .await
    .unwrap();
    for permission in permissions {
        sqlx::query(
            "INSERT INTO role_permissions (tenant_id, role_id, permission_code) VALUES ($1, $2, $3)",
        )
        .bind(tenant)
        .bind(id)
        .bind(permission)
        .execute(&mut **tx)
        .await
        .unwrap();
    }
}

async fn entity(tx: &mut db::TenantTx) -> Uuid {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
    )
    .bind(tenant)
    .fetch_one(&mut **tx)
    .await
    .unwrap()
}

async fn employee(tx: &mut db::TenantTx, entity: Uuid, code: &str, member: &Principal) -> Uuid {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $3) RETURNING id",
    )
    .bind(tenant)
    .bind(code)
    .bind(entity)
    .fetch_one(&mut **tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary) \
         VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', 40, 500000)",
    )
    .bind(tenant)
    .bind(id)
    .execute(&mut **tx)
    .await
    .unwrap();
    people::directory::seed_user_link(tx, id, member.membership_id)
        .await
        .unwrap();
    id
}

/// Today is Fri 11 December 2026.
async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    role(
        &mut tx,
        "payer",
        &["payroll.run.read", "payroll.run.manage"],
    )
    .await;
    role(&mut tx, "sheet_keeper", &["time.sheet.confirm"]).await;
    let entity = entity(&mut tx).await;
    employee(&mut tx, entity, "E1", &hr).await;
    leave::ensure_setup(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    let payer = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("payer", DataScope::All)],
    )
    .await;
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    let calendar = Arc::new(leave::calendar::LeaveCalendar);
    let module = Payroll::new(db.app_user().clone(), clock.clone(), calendar, None);
    let time = module
        .attendance
        .clone()
        .with_payroll_locks(Arc::new(LockedMonths));
    let w = World {
        db,
        tenant,
        module,
        time,
        clock,
        owner,
        hr,
        payer,
        entity,
    };
    set(&w, "payroll.attendance_source", "CONFIRMED_SHEET").await;
    w
}

/// A member who may confirm the sheets of one legal entity only, with an employee record.
async fn keeper(w: &World, entity: Uuid, code: &str) -> Principal {
    let keeper = member(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        &[("sheet_keeper", DataScope::LegalEntity(entity))],
    )
    .await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    employee(&mut tx, entity, code, &keeper).await;
    tx.commit().await.unwrap();
    keeper
}

/// A run nobody calculated yet.
async fn run_of(w: &World, month: &str) -> Uuid {
    let input = PayrollRunInput {
        legal_entity_id: w.entity,
        month: month.into(),
    };
    create_run(&w.module, &caller(&w.hr), &meta(), &input)
        .await
        .unwrap()
        .id
}

async fn confirm(w: &World) {
    let owner = caller(&w.owner);
    let read = sheet::sheet(&w.time, &owner, w.entity, MONTH)
        .await
        .unwrap();
    let input = SheetConfirmInput {
        facts_key: read.facts_key.unwrap(),
        without_effect: true,
        left_out: false,
        reason: Some(REASON.to_owned()),
    };
    sheet::confirm(&w.time, &owner, &meta(), w.entity, MONTH, &input)
        .await
        .unwrap();
}

async fn block(w: &World, who: &Principal, run: Uuid) -> RunAttendance {
    payroll::run_attendance::of_run(&w.module, &caller(who), run)
        .await
        .unwrap()
}

async fn remind(w: &World, who: &Principal, run: Uuid) -> Result<RunAttendanceReminder, AppError> {
    payroll::run_attendance::remind(&w.module, &caller(who), &meta(), run).await
}

fn refusal<T: std::fmt::Debug>(result: Result<T, AppError>) -> (String, String) {
    let error = result.unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict, "{error:?}");
    let detail = &error.details[0];
    (detail.field.clone(), detail.code.clone())
}

fn is(field: &str, code: &str) -> (String, String) {
    (field.to_owned(), code.to_owned())
}

fn codes(block: &RunAttendance) -> Vec<&str> {
    block
        .waits_for
        .iter()
        .map(|person| person.employee_code.as_str())
        .collect()
}

/// Who has a notice of `kind`, one entry per notice, in the order of the members.
async fn told(w: &World, kind: &str) -> Vec<Uuid> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let told = sqlx::query_scalar(
        "SELECT recipient_membership_id FROM notifications WHERE tenant_id = $1 AND kind = $2 ORDER BY 1",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(kind)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    told
}

async fn audited(w: &World) -> Vec<serde_json::Value> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows = sqlx::query_scalar(
        "SELECT after_data FROM audit_events WHERE tenant_id = $1 AND action = 'payroll.run.remind_attendance'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    rows
}

fn sorted(members: &[&Principal]) -> Vec<Uuid> {
    let mut ids: Vec<Uuid> = members.iter().map(|who| who.membership_id).collect();
    ids.sort();
    ids
}

async fn review_by_chain(w: &World) {
    let change = tenancy::settings::SettingChange {
        key: tenancy::settings::SHEET_REVIEW_BY_CHAIN.into(),
        value: Some(serde_json::json!(true)),
    };
    tenancy::settings::update_settings(w.db.app_user(), &caller(&w.owner), &meta(), &[change])
        .await
        .unwrap();
}

/// The request the sheet of November waits for; None when it does not wait.
async fn review_of(w: &World) -> Option<Uuid> {
    sheet::sheet(&w.time, &caller(&w.owner), w.entity, MONTH)
        .await
        .unwrap()
        .review_request_id
}

/// The answer of `who` at the step the request waits at.
async fn answer(w: &World, who: &Principal, request: Uuid, decision: Decision) {
    let engine = &w.time.approvals;
    let seen = approvals::requests::get(engine, &caller(&w.owner), request)
        .await
        .unwrap();
    let input = approvals::requests::DecisionInput {
        decision,
        activation: seen.request.activation,
        comment: (decision != Decision::Approve).then(|| REASON.to_owned()),
    };
    approvals::requests::decide(engine, &caller(who), &meta(), request, &input)
        .await
        .unwrap();
}

/// The attendance decision job as the worker wires it (the real pay runs say whether a sheet may still be
/// opened), until the queue is empty.
async fn decisions_applied(w: &World) {
    let mut registry = jobs::Registry::new();
    let job = || attendance::decision::DECISION_JOB;
    let handler = sheet::ReviewDecisionHandler {
        decisions: attendance::decision::DecisionHandler {
            calendar: Arc::new(leave::calendar::LeaveCalendar),
        },
        payroll_locks: Arc::new(LockedMonths),
    };
    registry
        .register_job(job(), handler, jobs::JobOptions::default())
        .unwrap();
    for event in [
        approvals::REQUEST_APPROVED,
        approvals::REQUEST_REJECTED,
        approvals::REQUEST_CANCELLED,
        approvals::REQUEST_RETURNED,
    ] {
        registry
            .subscribe(event, job(), jobs::Retry::UpTo(3))
            .unwrap();
    }
    let config = jobs::WorkerConfig::new("sheet-review-pay-test");
    let worker = jobs::Worker::new(w.db.app_worker().clone(), registry, config).unwrap();
    for _ in 0..20 {
        if worker.run_once().await.unwrap() == 0 {
            return;
        }
    }
    panic!("the queue did not drain");
}

#[tokio::test]
async fn those_who_may_confirm_are_named_and_told_once_a_day() {
    let w = world().await;
    // One keeper of this legal entity, one of another: only the first may confirm this sheet.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let elsewhere = entity(&mut tx).await;
    tx.commit().await.unwrap();
    let here = keeper(&w, w.entity, "E2").await;
    let there = keeper(&w, elsewhere, "X1").await;
    let run = run_of(&w, MONTH).await;

    let open = block(&w, &w.payer, run).await;
    assert_eq!(open.state, RunAttendanceState::Open);
    // The owner has no employee record: counted, not named.
    assert_eq!(codes(&open), ["E1", "E2"]);
    assert_eq!((open.waits_for_count, open.waits_for_you), (3, false));
    assert_eq!(open.reminded_at, None);
    assert!(block(&w, &w.hr, run).await.waits_for_you);

    let sent = remind(&w, &w.payer, run).await.unwrap();
    assert_eq!((sent.run_id, sent.recipient_count), (run, 3));
    let everyone = sorted(&[&w.owner, &w.hr, &here]);
    assert_eq!(told(&w, SHEET).await, everyone);
    assert!(!everyone.contains(&there.membership_id));
    assert_eq!(
        block(&w, &w.payer, run).await.reminded_at,
        Some(sent.reminded_at)
    );
    // The notice opens the sheet of the legal entity and names the month, nobody else.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let (entity_type, employee, params, sheet): (String, Option<Uuid>, serde_json::Value, bool) =
        sqlx::query_as(
            "SELECT n.entity_type, n.employee_id, n.params, \
                    EXISTS (SELECT 1 FROM time_sheets s WHERE s.id = n.entity_id AND s.legal_entity_id = $1) \
             FROM notifications n WHERE n.kind = $2 LIMIT 1",
        )
        .bind(w.entity)
        .bind(SHEET)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!((entity_type.as_str(), employee), ("ATTENDANCE_SHEET", None));
    assert!(sheet);
    assert_eq!(
        params,
        serde_json::json!({ "period": MONTH, "legal_entity_id": w.entity })
    );
    assert_eq!(
        audited(&w).await,
        [serde_json::json!({ "month": MONTH, "recipient_count": 3 })]
    );

    // Nobody presses again today, whoever he is. 20:59 UTC is still today in Saudi Arabia, 21:00 is tomorrow.
    let recently = is("reminder", "REMINDED_RECENTLY");
    assert_eq!(refusal(remind(&w, &w.payer, run).await), recently);
    assert_eq!(refusal(remind(&w, &w.hr, run).await), recently);
    w.clock
        .advance(TimeDelta::hours(11) + TimeDelta::minutes(59));
    assert_eq!(refusal(remind(&w, &w.payer, run).await), recently);
    assert_eq!(told(&w, SHEET).await, everyone);
    w.clock.advance(TimeDelta::minutes(1));
    // Tomorrow, by HR, who may confirm himself: he does not write to himself.
    let sent = remind(&w, &w.hr, run).await.unwrap();
    assert_eq!(sent.recipient_count, 2);
    assert_eq!(told(&w, SHEET).await.len(), 5);
    assert_eq!(audited(&w).await.len(), 2);
    w.db.drop_database().await;
}

/// Two people press together, over and over: one notice each, one press through.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_who_press_together_send_one_reminder() {
    let w = world().await;
    let run = run_of(&w, MONTH).await;
    for day in 1..=8 {
        let (a, b) = tokio::join!(remind(&w, &w.payer, run), remind(&w, &w.payer, run));
        let (sent, refused) = if a.is_ok() { (a, b) } else { (b, a) };
        assert_eq!(sent.unwrap().recipient_count, 2);
        assert_eq!(refusal(refused), is("reminder", "REMINDED_RECENTLY"));
        assert_eq!(told(&w, SHEET).await.len(), day * 2);
        assert_eq!(audited(&w).await.len(), day);
        w.clock.advance(TimeDelta::days(1));
    }
    // HR and the payroll member together: whoever is first, nobody is told twice.
    let before = told(&w, SHEET).await.len();
    let (a, b) = tokio::join!(remind(&w, &w.payer, run), remind(&w, &w.hr, run));
    assert_eq!(usize::from(a.is_ok()) + usize::from(b.is_ok()), 1);
    let sent = a.or(b).unwrap().recipient_count;
    assert_eq!(
        told(&w, SHEET).await.len(),
        before + usize::try_from(sent).unwrap()
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn nothing_is_sent_when_there_is_nothing_or_nobody_to_ask() {
    let w = world().await;
    let run = run_of(&w, MONTH).await;

    // The month still runs: nobody can confirm it.
    let december = run_of(&w, "2026-12").await;
    assert_eq!(block(&w, &w.payer, december).await.waits_for_count, 2);
    assert_eq!(
        refusal(remind(&w, &w.payer, december).await),
        is("month", "NOT_OVER")
    );

    // Only the one who presses may confirm, then nobody at all.
    set_membership_status(w.db.app_user(), &w.owner, "suspended").await;
    let block_now = block(&w, &w.hr, run).await;
    assert_eq!(
        (block_now.waits_for_count, block_now.waits_for_you),
        (1, true)
    );
    let nobody = is("reminder", "NOBODY_TO_REMIND");
    assert_eq!(refusal(remind(&w, &w.hr, run).await), nobody);
    set_membership_status(w.db.app_user(), &w.hr, "suspended").await;
    let block_now = block(&w, &w.payer, run).await;
    assert_eq!(block_now.state, RunAttendanceState::Open);
    assert_eq!((codes(&block_now), block_now.waits_for_count), (vec![], 0));
    assert_eq!(refusal(remind(&w, &w.payer, run).await), nobody);
    set_membership_status(w.db.app_user(), &w.owner, "active").await;
    set_membership_status(w.db.app_user(), &w.hr, "active").await;

    // The company does not pay from the confirmed sheet.
    for source in ["LIVE", "NONE"] {
        set(&w, "payroll.attendance_source", source).await;
        assert_eq!(block(&w, &w.payer, run).await.waits_for_count, 0);
        assert_eq!(
            refusal(remind(&w, &w.payer, run).await),
            is("sheet", "SHEET_NOT_USED")
        );
    }
    set(&w, "payroll.attendance_source", "CONFIRMED_SHEET").await;

    // Confirmed: nothing to ask, also when the run is not calculated from it yet.
    confirm(&w).await;
    let ready = block(&w, &w.payer, run).await;
    assert_eq!(ready.state, RunAttendanceState::Ready);
    assert_eq!((codes(&ready), ready.waits_for_count), (vec![], 0));
    let confirmed = is("sheet", "SHEET_CONFIRMED");
    assert_eq!(refusal(remind(&w, &w.payer, run).await), confirmed);
    payroll::runs::calculate_run(&w.module, &caller(&w.payer), &meta(), run)
        .await
        .unwrap();
    assert_eq!(refusal(remind(&w, &w.payer, run).await), confirmed);
    payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    assert_eq!(
        refusal(remind(&w, &w.payer, run).await),
        is("status", "RUN_NOT_OPEN")
    );

    // Not one notice, and no trace of a press that sent nothing.
    assert!(told(&w, SHEET).await.is_empty());
    assert!(audited(&w).await.is_empty());
    w.db.drop_database().await;
}

#[tokio::test]
async fn it_needs_the_right_and_another_company_does_not_exist() {
    let w = world().await;
    let run = run_of(&w, MONTH).await;
    for role in [
        DefaultRole::HrOfficer,
        DefaultRole::Manager,
        DefaultRole::Employee,
    ] {
        let who = member_with_role(w.db.migrator(), w.db.app_user(), w.tenant, role).await;
        let error = remind(&w, &who, run).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden, "{role:?}");
    }
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    for (who, id) in [(&stranger, run), (&w.hr, Uuid::now_v7())] {
        let error = remind(&w, who, id).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound);
        let error = payroll::run_attendance::of_run(&w.module, &caller(who), id)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound);
    }
    assert!(told(&w, SHEET).await.is_empty());
    w.db.drop_database().await;
}

/// The company reviews the sheet by its approval chain: a confirmed sheet waits for whoever decides the request, and
/// the button here and the one on the request share one reminder a day.
#[tokio::test]
async fn a_sheet_in_review_waits_for_its_reviewers() {
    let w = world().await;
    review_by_chain(&w).await;
    let run = run_of(&w, MONTH).await;
    // Not confirmed yet: the holders of the right, as without a chain.
    assert_eq!(block(&w, &w.payer, run).await.waits_for_count, 2);
    remind(&w, &w.payer, run).await.unwrap();

    // Confirmed by the owner: the default chain asks the HR administrators.
    confirm(&w).await;
    let first = review_of(&w).await.unwrap();
    let waiting = block(&w, &w.payer, run).await;
    assert_eq!(waiting.state, RunAttendanceState::Open);
    assert_eq!((codes(&waiting), waiting.waits_for_count), (vec!["E1"], 1));
    // The reminder of the open sheet was for others.
    assert_eq!(waiting.reminded_at, None);
    let sent = remind(&w, &w.payer, run).await.unwrap();
    assert_eq!(sent.recipient_count, 1);
    assert_eq!(told(&w, REQUEST).await, sorted(&[&w.hr]));
    assert_eq!(told(&w, SHEET).await, sorted(&[&w.owner, &w.hr]));
    assert_eq!(
        block(&w, &w.payer, run).await.reminded_at,
        Some(sent.reminded_at)
    );
    assert_eq!(
        refusal(remind(&w, &w.payer, run).await),
        is("reminder", "REMINDED_RECENTLY")
    );
    let engine = &w.time.approvals;
    assert_eq!(
        refusal(approvals::remind::remind(engine, &caller(&w.owner), &meta(), first).await),
        is("reminder", "ALREADY_SENT_TODAY")
    );

    // Returned: open again, for those who confirm. Today they were told already.
    answer(&w, &w.hr, first, Decision::Return).await;
    decisions_applied(&w).await;
    let again = block(&w, &w.payer, run).await;
    assert_eq!(again.waits_for_count, 2);
    assert_eq!(
        refusal(remind(&w, &w.payer, run).await),
        is("reminder", "REMINDED_RECENTLY")
    );

    // Confirmed again and approved. Until the job has written it on the sheet nobody has anything to do.
    confirm(&w).await;
    let second = review_of(&w).await.unwrap();
    answer(&w, &w.hr, second, Decision::Approve).await;
    assert_eq!(block(&w, &w.payer, run).await.waits_for_count, 0);
    assert_eq!(
        refusal(remind(&w, &w.payer, run).await),
        is("reminder", "NOBODY_TO_REMIND")
    );
    decisions_applied(&w).await;
    assert_eq!(
        refusal(remind(&w, &w.payer, run).await),
        is("sheet", "SHEET_CONFIRMED")
    );
    w.db.drop_database().await;
}
