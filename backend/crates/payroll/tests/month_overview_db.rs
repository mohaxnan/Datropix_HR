//! T-0278 S0 step 3 against a real PostgreSQL: one month over all pay groups, and the month filter of the run list.
//! Two groups in one month, one without a run; an employee who moved is counted once; `blocked_by` is the month a new
//! run is refused with; skipped month and trial run; whom a calculation left out; what other companies, a member of
//! another legal entity and a member without the right get; the number of queries does not grow with the groups.
//! Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::cell::Cell;
use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use attendance::sheet::{self, SheetConfirmInput};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, Money, PageRequest, TenantContext};
use payroll::Payroll;
use payroll::deduction_limit::CourtDecisionInput;
use payroll::exclusions::PayrollExclusionReason;
use payroll::holds::{SalaryHoldDebtKind, SalaryHoldInput, SalaryHoldReasonCode};
use payroll::month::PayrollMonthStepCode;
use payroll::month_order::{PayrollRunSkipInput, PayrollUnclosedMonth};
use payroll::month_overview::{PayrollMonthGroup, PayrollMonthOverview};
use payroll::pay_groups::{PayGroupInput, PayGroupMemberInput, PayGroupPatch, PayGroupRunInput};
use payroll::runs::{EntryKind, PayrollRun, PayrollRunInput, RunEntryInput, RunFilter, RunStatus};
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
    hr: Principal,
    owner: Principal,
    entity: Uuid,
    /// E1 (6,000.00 SAR), E2 (5,000.00 SAR), E3 (4,500.00 SAR): all in the default group at first.
    people: Vec<Uuid>,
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

/// 11 April 2027: January to March 2027 are over, and nobody has a punch.
async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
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
    let mut people = Vec::new();
    for (code, wage) in [("E1", 600_000i64), ("E2", 500_000), ("E3", 450_000)] {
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
             housing_allowance) VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', 48, $3, 0)",
        )
        .bind(t)
        .bind(id)
        .bind(wage)
        .execute(&mut *tx)
        .await
        .unwrap();
        people.push(id);
    }
    tx.commit().await.unwrap();
    let module = Payroll::new(
        db.app_user().clone(),
        Arc::new(FakeClock::new(
            Utc.with_ymd_and_hms(2027, 4, 11, 9, 0, 0).unwrap(),
        )),
        Arc::new(leave::calendar::LeaveCalendar),
        None,
    );
    World {
        db,
        tenant,
        module,
        hr,
        owner,
        entity,
        people,
    }
}

async fn group(w: &World, name: &str) -> Uuid {
    payroll::pay_groups::create(
        &w.module,
        &caller(&w.hr),
        &meta(),
        &PayGroupInput {
            legal_entity_id: w.entity,
            name_ar: name.into(),
            name_en: None,
        },
    )
    .await
    .unwrap()
    .id
}

async fn place(w: &World, group: Uuid, employee: Uuid, from: &str) -> Result<Uuid, AppError> {
    payroll::pay_groups::place(
        &w.module,
        &caller(&w.hr),
        &meta(),
        group,
        &PayGroupMemberInput {
            employee_id: employee,
            from_month: from.into(),
            expected_pay_group_id: None,
        },
    )
    .await
    .map(|placed| placed.previous_pay_group_id)
}

/// A live run of the default group.
async fn default_run(w: &World, month: &str) -> Result<PayrollRun, AppError> {
    payroll::runs::create(
        &w.module,
        &caller(&w.hr),
        &meta(),
        &PayrollRunInput {
            legal_entity_id: w.entity,
            month: month.into(),
        },
    )
    .await
}

async fn group_run(
    w: &World,
    group: Uuid,
    month: &str,
    trial: bool,
) -> Result<PayrollRun, AppError> {
    payroll::pay_groups::create_run(
        &w.module,
        &caller(&w.hr),
        &meta(),
        group,
        &PayGroupRunInput {
            month: month.into(),
            is_trial: trial,
        },
    )
    .await
}

async fn calculate(w: &World, run: Uuid) -> PayrollRun {
    payroll::runs::calculate_run(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap()
}

/// Calculated, sent, approved as the decision job does it, then locked.
async fn close(w: &World, run: Uuid) -> PayrollRun {
    calculate(w, run).await;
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
        .unwrap()
}

fn refused(error: &AppError, code: ErrorCode, field: &str, detail: &str) {
    assert_eq!(error.code, code, "{error:?}");
    assert_eq!(
        (
            error.details[0].field.as_str(),
            error.details[0].code.as_str()
        ),
        (field, detail),
        "{error:?}"
    );
}

async fn read(
    w: &World,
    by: &Principal,
    entity: Option<Uuid>,
    month: &str,
) -> Result<PayrollMonthOverview, AppError> {
    payroll::month_overview::overview(&w.module, &caller(by), entity, month).await
}

/// The row of `group` in the month.
async fn row(w: &World, group: Uuid, month: &str) -> PayrollMonthGroup {
    let found = read(w, &w.hr, None, month).await.unwrap();
    let mut rows = found
        .items
        .into_iter()
        .filter(|item| item.pay_group_id == group);
    let row = rows.next().unwrap();
    assert!(rows.next().is_none(), "one row for each group");
    row
}

/// The attendance sheet of the month is confirmed.
async fn confirm(w: &World, month: &str) {
    let owner = caller(&w.owner);
    let time = &w.module.attendance;
    let read = sheet::sheet(time, &owner, w.entity, month).await.unwrap();
    let input = SheetConfirmInput {
        facts_key: read.facts_key.unwrap(),
        without_effect: true,
        left_out: false,
        reason: Some("Synthetic reason of the test".into()),
    };
    sheet::confirm(time, &owner, &meta(), w.entity, month, &input)
        .await
        .unwrap();
}

async fn default_group(w: &World) -> Uuid {
    let groups = payroll::pay_groups::list(&w.module, &caller(&w.hr), Some(w.entity))
        .await
        .unwrap();
    groups
        .items
        .iter()
        .find(|group| group.is_default)
        .unwrap()
        .id
}

async fn skip(w: &World, run: Uuid) {
    payroll::month_order::skip(
        &w.module,
        &caller(&w.hr),
        &meta(),
        run,
        &PayrollRunSkipInput {
            reason: "Synthetic reason of the test".into(),
            wages_paid_outside: true,
        },
    )
    .await
    .unwrap();
}

/// The month and status that a new run is refused with (409 PREVIOUS_UNCLOSED).
fn refused_with(error: &AppError) -> (String, String) {
    refused(error, ErrorCode::Conflict, "month", "PREVIOUS_UNCLOSED");
    let detail = &error.details[1];
    let month = detail.field.strip_prefix("previous_month:").unwrap();
    (month.to_owned(), detail.code.clone())
}

fn as_refusal(blocked: &PayrollUnclosedMonth) -> (String, String) {
    (blocked.month.clone(), blocked.status.db_value().to_owned())
}

#[tokio::test]
async fn two_groups_of_a_month_one_without_a_run() {
    let w = world().await;
    let branch = group(&w, "مجموعة الفرع").await;
    place(&w, branch, w.people[1], "2027-01").await.unwrap();
    confirm(&w, "2027-01").await;
    let run = default_run(&w, "2027-01").await.unwrap();

    // A DRAFT run: nothing is calculated yet, so nobody knows who is left out.
    let draft = row(&w, run.pay_group_id, "2027-01").await;
    assert_eq!((draft.people_count, draft.left_out), (Some(2), None));
    assert_eq!(draft.next_step, Some(PayrollMonthStepCode::Calculate));

    let calculated = calculate(&w, run.id).await;
    let found = read(&w, &w.hr, None, "2027-01").await.unwrap();
    assert_eq!((found.month.as_str(), found.month_over), ("2027-01", true));
    let ids: Vec<Uuid> = found.items.iter().map(|item| item.pay_group_id).collect();
    assert_eq!(
        ids,
        vec![run.pay_group_id, branch],
        "the default group first"
    );

    let main = &found.items[0];
    assert!(main.is_default);
    assert_eq!(main.legal_entity_id, w.entity);
    assert_eq!((main.people_count, main.left_out), (Some(2), Some(0)));
    assert_eq!(main.next_step, Some(PayrollMonthStepCode::Send));
    assert_eq!(main.blocked_by, None);
    // The run is the one of the run list, field by field.
    assert_eq!(main.run.as_ref(), Some(&calculated));

    let other = &found.items[1];
    assert_eq!(other.name_ar, "مجموعة الفرع");
    assert_eq!((other.people_count, other.left_out), (Some(1), None));
    assert_eq!(other.run, None);
    assert_eq!(other.next_step, Some(PayrollMonthStepCode::Calculate));

    // Locked: no step is left, and the count of whom it left out stays.
    close(&w, run.id).await;
    let locked = row(&w, run.pay_group_id, "2027-01").await;
    assert_eq!(locked.run.unwrap().status, RunStatus::Locked);
    assert_eq!((locked.next_step, locked.left_out), (None, Some(0)));

    // A group that is turned off is not in the overview.
    payroll::pay_groups::update(
        &w.module,
        &caller(&w.hr),
        &meta(),
        group(&w, "مجموعة مغلقة").await,
        &PayGroupPatch {
            active: Some(false),
            ..PayGroupPatch::default()
        },
    )
    .await
    .unwrap();
    let found = read(&w, &w.hr, None, "2027-01").await.unwrap();
    assert_eq!(found.items.len(), 2);
    w.db.drop_database().await;
}

#[tokio::test]
async fn an_employee_who_moved_is_counted_once_in_every_month() {
    let w = world().await;
    let main = default_group(&w).await;
    let branch = group(&w, "مجموعة الفرع").await;
    // E2 is paid by the branch in February only, E3 from March on.
    place(&w, branch, w.people[1], "2027-02").await.unwrap();
    place(&w, main, w.people[1], "2027-03").await.unwrap();
    place(&w, branch, w.people[2], "2027-03").await.unwrap();
    for (month, in_main, in_branch) in [
        ("2027-01", 3, 0),
        ("2027-02", 2, 1),
        ("2027-03", 2, 1),
        ("2019-12", 0, 0),
    ] {
        assert_eq!(
            row(&w, main, month).await.people_count,
            Some(in_main),
            "{month}"
        );
        assert_eq!(
            row(&w, branch, month).await.people_count,
            Some(in_branch),
            "{month}"
        );
    }
    // The people counted are those the calculation makes a payslip for.
    let run = group_run(&w, branch, "2027-02", false).await.unwrap();
    assert_eq!(calculate(&w, run.id).await.employee_count, 1);
    w.db.drop_database().await;
}

#[tokio::test]
async fn blocked_by_is_the_month_a_new_run_is_refused_with() {
    let w = world().await;
    let january = default_run(&w, "2027-01").await.unwrap();
    let main = january.pay_group_id;
    let branch = group(&w, "مجموعة الفرع").await;
    assert_eq!(row(&w, main, "2027-01").await.blocked_by, None);

    let error = default_run(&w, "2027-02").await.unwrap_err();
    let blocked = row(&w, main, "2027-02").await.blocked_by.unwrap();
    assert_eq!(as_refusal(&blocked), refused_with(&error));
    assert_eq!(as_refusal(&blocked), ("2027-01".into(), "DRAFT".into()));
    assert_eq!(blocked.run_id, january.id);
    // Another group is not blocked by it.
    assert_eq!(row(&w, branch, "2027-02").await.blocked_by, None);

    // January locked: February opens, and is now what blocks March.
    close(&w, january.id).await;
    assert_eq!(row(&w, main, "2027-02").await.blocked_by, None);
    let february = default_run(&w, "2027-02").await.unwrap();
    calculate(&w, february.id).await;
    let error = default_run(&w, "2027-03").await.unwrap_err();
    let blocked = row(&w, main, "2027-03").await.blocked_by.unwrap();
    assert_eq!(as_refusal(&blocked), refused_with(&error));
    assert_eq!(
        as_refusal(&blocked),
        ("2027-02".into(), "CALCULATED".into())
    );

    // Two open months, as a reopened January leaves them: the oldest is named, by both.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let december: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end, pay_group_id) \
         VALUES ($1, $2, '2026-12-01', '2026-12-31', $3) RETURNING id",
    )
    .bind(*w.tenant.tenant_id.as_uuid())
    .bind(w.entity)
    .bind(main)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let error = default_run(&w, "2027-03").await.unwrap_err();
    let blocked = row(&w, main, "2027-03").await.blocked_by.unwrap();
    assert_eq!(as_refusal(&blocked), refused_with(&error));
    assert_eq!(blocked.run_id, december);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_skipped_month_has_no_step_and_blocks_nothing() {
    let w = world().await;
    let january = default_run(&w, "2027-01").await.unwrap();
    skip(&w, january.id).await;
    let skipped = row(&w, january.pay_group_id, "2027-01").await;
    assert_eq!(skipped.run.unwrap().status, RunStatus::Skipped);
    assert_eq!((skipped.next_step, skipped.left_out), (None, None));
    assert_eq!(skipped.people_count, Some(3));
    assert_eq!(
        row(&w, january.pay_group_id, "2027-02").await.blocked_by,
        None
    );
    let february = default_run(&w, "2027-02").await.unwrap();
    let shown = row(&w, january.pay_group_id, "2027-02").await.run.unwrap();
    assert_eq!(shown.id, february.id);
    assert_eq!(shown.previous_month_skipped.as_deref(), Some("2027-01"));
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_trial_run_is_marked_is_never_sent_and_blocks_nothing() {
    let w = world().await;
    let main = default_group(&w).await;
    confirm(&w, "2027-01").await;
    let trial = group_run(&w, main, "2027-01", true).await.unwrap();
    let live = group_run(&w, main, "2027-02", false).await.unwrap();
    let before = row(&w, main, "2027-01").await;
    assert!(before.run.unwrap().is_trial);
    assert_eq!(before.next_step, Some(PayrollMonthStepCode::Calculate));
    calculate(&w, trial.id).await;
    let after = row(&w, main, "2027-01").await;
    assert_eq!((after.next_step, after.left_out), (None, Some(0)));

    let february = row(&w, main, "2027-02").await;
    assert_eq!(february.blocked_by, None);
    let shown = february.run.unwrap();
    assert!(!shown.is_trial);
    assert_eq!(shown.id, live.id);
    w.db.drop_database().await;
}

#[tokio::test]
async fn left_out_is_what_the_exclusions_of_the_run_say() {
    let w = world().await;
    // E4 has no contract.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, \
         hire_date, legal_entity_id) VALUES ($1, 'E4', 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', '2020-01-01', $2)",
    )
    .bind(*w.tenant.tenant_id.as_uuid())
    .bind(w.entity)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let run = default_run(&w, "2027-01").await.unwrap();
    calculate(&w, run.id).await;
    let exclusions = payroll::exclusions::of_run(&w.module, &caller(&w.hr), run.id)
        .await
        .unwrap();
    let shown = row(&w, run.pay_group_id, "2027-01").await;
    assert_eq!(exclusions.total, 1);
    assert_eq!(shown.left_out, Some(exclusions.total));
    assert_eq!(
        shown.people_count,
        Some(4),
        "he is a person of the group all the same"
    );
    w.db.drop_database().await;
}

/// q965-2: a salary held in whole, one held in part and a person who left during the month: all three are people of
/// the month, before the calculation as in it; only the one who gets nothing is left out.
#[tokio::test]
async fn held_and_leaving_people_count_as_the_calculated_run_counts_them() {
    let w = world().await;
    let hr = caller(&w.hr);
    // A court decision lets the holds take more than half of the wage.
    for employee in [w.people[0], w.people[1]] {
        let decision = CourtDecisionInput {
            reference: "SYN-JUDGMENT-1".into(),
            decided_on: CivilDate::from_ymd(2026, 9, 1).unwrap(),
            month_amount: None,
            share_bp: Some(10_000),
        };
        payroll::deduction_limit::create_court_decision(
            &w.module,
            &hr,
            &meta(),
            employee,
            &decision,
        )
        .await
        .unwrap();
    }
    for (employee, share_bp) in [(w.people[0], 10_000), (w.people[1], 3_000)] {
        let input = SalaryHoldInput {
            from_month: "2027-01".into(),
            reason_code: SalaryHoldReasonCode::CourtOrder,
            document_reference: "SYN-COURT-1".into(),
            debt_kind: SalaryHoldDebtKind::Nafaqa,
            share_bp: Some(share_bp),
            month_amount: None,
            reason: "Synthetic court order reason".into(),
        };
        payroll::holds::hold(&w.module, &hr, &meta(), employee, &input)
            .await
            .unwrap();
    }
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE employees SET status = 'INACTIVE', end_date = DATE '2027-01-15' WHERE id = $1",
    )
    .bind(w.people[2])
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let run = default_run(&w, "2027-01").await.unwrap();
    // The hold takes half of the wage at most; with what is typed here and his insurance nothing is left.
    let rest = RunEntryInput {
        employee_id: w.people[0],
        kind: EntryKind::Deduction,
        code: Some("OTHER_DEDUCTION".into()),
        name_ar: None,
        name_en: None,
        amount: Some(Money::from_halalas(241_500)),
        overtime_minutes: None,
        days: None,
        note: Some("Synthetic note".into()),
        idempotency_key: None,
        consent_on: None,
        reason: None,
        payment_way: None,
    };
    payroll::runs::add_entry(&w.module, &hr, &meta(), run.id, &rest)
        .await
        .unwrap();
    let before = row(&w, run.pay_group_id, "2027-01").await;
    assert_eq!((before.people_count, before.left_out), (Some(3), None));
    let calculated = calculate(&w, run.id).await;
    let page = PageRequest::new(None, None).unwrap();
    let slips = payroll::payslips::list(&w.module, &hr, run.id, &page)
        .await
        .unwrap()
        .items;
    let slip = |employee| slips.iter().find(|p| p.employee_id == employee).unwrap();
    assert_eq!(slip(w.people[0]).net_amount.halalas(), 0, "held in whole");
    let part = slip(w.people[1]);
    assert!(part.net_amount.halalas() > 0 && part.net_amount < part.gross_amount);
    assert_eq!(slip(w.people[2]).employed_days, 15);

    let shown = row(&w, run.pay_group_id, "2027-01").await;
    let exclusions = payroll::exclusions::of_run(&w.module, &hr, run.id)
        .await
        .unwrap();
    assert_eq!(
        Some(i64::from(calculated.employee_count)),
        shown.people_count
    );
    assert_eq!(shown.people_count, Some(3));
    assert_eq!(shown.left_out, Some(exclusions.total));
    assert_eq!(exclusions.total, 1);
    assert_eq!(
        exclusions.groups[0].reason,
        PayrollExclusionReason::SalaryHeld
    );
    assert_eq!(
        exclusions.groups[0].people[0].employee.employee_id,
        w.people[0]
    );
    // He is no person of the next month.
    assert_eq!(
        row(&w, run.pay_group_id, "2027-02").await.people_count,
        Some(2)
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_step_is_that_of_the_month_state_and_counts_the_requests_of_the_own_group() {
    let w = world().await;
    let main = default_group(&w).await;
    let branch = group(&w, "مجموعة الفرع").await;
    place(&w, branch, w.people[1], "2027-01").await.unwrap();
    let steps = async || {
        let state = payroll::month::state(&w.module, &caller(&w.hr), w.entity, "2027-01")
            .await
            .unwrap();
        let own = row(&w, main, "2027-01").await.next_step;
        (
            state.next_step,
            own,
            row(&w, branch, "2027-01").await.next_step,
        )
    };
    use PayrollMonthStepCode::{Attendance, Calculate, Lock, Requests, Send};
    // The sheet of the legal entity is not confirmed: every group waits for it.
    assert_eq!(
        steps().await,
        (Some(Attendance), Some(Attendance), Some(Attendance))
    );
    confirm(&w, "2027-01").await;
    assert_eq!(
        steps().await,
        (Some(Calculate), Some(Calculate), Some(Calculate))
    );

    // A correction of E2, whom the branch pays, waits: the step of the branch only. The month state, which has the
    // default group's run, counts the requests of the whole legal entity.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO time_corrections (tenant_id, employee_id, work_date, check_in_at, reason, \
         requested_by_membership_id) VALUES ($1, $2, '2027-01-11', '2027-01-11T06:00:00Z', 'Synthetic reason', $3)",
    )
    .bind(*w.tenant.tenant_id.as_uuid())
    .bind(w.people[1])
    .bind(w.hr.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        steps().await,
        (Some(Requests), Some(Calculate), Some(Requests))
    );

    let run = default_run(&w, "2027-01").await.unwrap();
    calculate(&w, run.id).await;
    assert_eq!(row(&w, main, "2027-01").await.next_step, Some(Send));
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for status in ["REVIEWED", "APPROVED"] {
        sqlx::query("UPDATE payroll_runs SET status = $2 WHERE id = $1")
            .bind(run.id)
            .bind(status)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    assert_eq!(row(&w, main, "2027-01").await.next_step, Some(Lock));
    w.db.drop_database().await;
}

#[tokio::test]
async fn nobody_reads_beyond_what_the_run_list_gives_him() {
    let w = world().await;
    let run = default_run(&w, "2027-01").await.unwrap();
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let second: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة أخرى', 'Synthetic Second') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    // The filter: one legal entity, or all of them.
    let entities = async |filter| -> Vec<Uuid> {
        let found = read(&w, &w.hr, filter, "2027-01").await.unwrap();
        found
            .items
            .iter()
            .map(|item| item.legal_entity_id)
            .collect()
    };
    assert_eq!(entities(Some(w.entity)).await, vec![w.entity]);
    assert_eq!(entities(Some(second)).await, vec![second]);
    assert_eq!(entities(None).await.len(), 2);
    let empty = read(&w, &w.hr, Some(second), "2027-01").await.unwrap();
    assert_eq!(
        (empty.items[0].people_count, empty.items[0].run.is_some()),
        (Some(0), false)
    );

    // Another company: its own groups only, and nothing under this company's legal entity.
    let foreign = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        foreign,
        DefaultRole::HrAdmin,
    )
    .await;
    for filter in [None, Some(w.entity)] {
        let found = read(&w, &stranger, filter, "2027-01").await.unwrap();
        assert_eq!(found.items, vec![], "{filter:?}");
    }

    // The payroll right limited to one legal entity (the other one, or this one), and no payroll right: 403, exactly
    // as the run list answers.
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let other = member(
        migrator,
        app,
        w.tenant,
        &[("hr_admin", DataScope::LegalEntity(second))],
    )
    .await;
    let own = member(
        migrator,
        app,
        w.tenant,
        &[("hr_admin", DataScope::LegalEntity(w.entity))],
    )
    .await;
    let manager = member_with_role(migrator, app, w.tenant, DefaultRole::Manager).await;
    let employee = member_with_role(migrator, app, w.tenant, DefaultRole::Employee).await;
    for who in [other, own, manager, employee] {
        for filter in [None, Some(w.entity), Some(second)] {
            let error = read(&w, &who, filter, "2027-01").await.unwrap_err();
            assert_eq!(error.code, ErrorCode::Forbidden);
            let filter = RunFilter {
                legal_entity_id: filter,
                ..RunFilter::default()
            };
            let page = PageRequest::new(None, None).unwrap();
            let listed = payroll::runs::list(&w.module, &caller(&who), filter, &page).await;
            assert_eq!(listed.unwrap_err().code, ErrorCode::Forbidden);
        }
    }
    let bad = read(&w, &w.hr, None, "2027-13").await.unwrap_err();
    refused(&bad, ErrorCode::ValidationFailed, "month", "INVALID_FORMAT");
    assert_eq!(
        row(&w, run.pay_group_id, "2027-01").await.run.unwrap().id,
        run.id
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_run_list_filters_by_month() {
    let w = world().await;
    let branch = group(&w, "مجموعة الفرع").await;
    let january = default_run(&w, "2027-01").await.unwrap();
    close(&w, january.id).await;
    let february = default_run(&w, "2027-02").await.unwrap();
    let other = group_run(&w, branch, "2027-02", false).await.unwrap();
    let list = async |month: &str, limit: Option<u32>, cursor: Option<String>| {
        let filter = RunFilter {
            month_start: Some(payroll::runs::month_start(month).unwrap()),
            ..RunFilter::default()
        };
        let page = PageRequest::new(limit, cursor).unwrap();
        payroll::runs::list(&w.module, &caller(&w.hr), filter, &page)
            .await
            .unwrap()
    };
    let ids = |items: &[PayrollRun]| -> Vec<Uuid> {
        let mut ids: Vec<Uuid> = items.iter().map(|run| run.id).collect();
        ids.sort();
        ids
    };
    assert_eq!(
        ids(&list("2027-01", None, None).await.items),
        vec![january.id]
    );
    let mut both = vec![february.id, other.id];
    both.sort();
    assert_eq!(ids(&list("2027-02", None, None).await.items), both);
    assert!(list("2027-03", None, None).await.items.is_empty());
    // Paging stays inside the month.
    let first = list("2027-02", Some(1), None).await;
    let next = list(
        "2027-02",
        Some(1),
        first.page.next_cursor().map(ToOwned::to_owned),
    )
    .await;
    assert_eq!(ids(&[first.items, next.items].concat()), both);
    assert_eq!(next.page.next_cursor(), None);
    let bad = payroll::runs::month_start("2027-2").unwrap_err();
    refused(&bad, ErrorCode::ValidationFailed, "month", "INVALID_FORMAT");
    w.db.drop_database().await;
}

thread_local! {
    /// The statements sqlx logged on this thread (`#[tokio::test]` runs a test on one).
    static LOGGED: Cell<usize> = const { Cell::new(0) };
}

/// Counts into [`LOGGED`]. Installed for the whole process: with a subscriber of one thread only, another test that
/// logs a statement first could switch the log point off for everybody.
struct Statements;

impl tracing::Subscriber for Statements {
    fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
        metadata.target() == "sqlx::query"
    }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, _: &tracing::Event<'_>) {
        LOGGED.set(LOGGED.get() + 1);
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

#[tokio::test]
async fn the_number_of_queries_does_not_grow_with_the_groups() {
    tracing::subscriber::set_global_default(Statements).unwrap();
    let w = world().await;
    let main = default_run(&w, "2027-01").await.unwrap();
    calculate(&w, main.id).await;
    let statements = async || {
        let before = LOGGED.get();
        let found = read(&w, &w.hr, None, "2027-01").await.unwrap();
        (found.items.len(), LOGGED.get() - before)
    };
    let (groups, one) = statements().await;
    assert_eq!(groups, 1);
    assert!(one > 5, "the statements are counted: {one}");

    // Three more groups with a calculated run of the month each, and a second legal entity.
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة أخرى', 'Synthetic Second')")
        .bind(t)
        .execute(&mut *tx)
        .await
        .unwrap();
    let mut extra = Vec::new();
    for (index, name) in ["أ", "ب", "ج"].into_iter().enumerate() {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, \
             hire_date, legal_entity_id) VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', '2020-01-01', $3) RETURNING id",
        )
        .bind(t)
        .bind(format!("N{index}"))
        .bind(w.entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
             housing_allowance) VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', 48, 500000, 0)",
        )
        .bind(t)
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap();
        let group: Uuid = sqlx::query_scalar(
            "INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar) VALUES ($1, $2, $3) RETURNING id",
        )
        .bind(t)
        .bind(w.entity)
        .bind(name)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO payroll_pay_group_members (tenant_id, employee_id, legal_entity_id, pay_group_id, from_month) \
             VALUES ($1, $2, $3, $4, '2027-01-01')",
        )
        .bind(t)
        .bind(id)
        .bind(w.entity)
        .bind(group)
        .execute(&mut *tx)
        .await
        .unwrap();
        extra.push(group);
    }
    tx.commit().await.unwrap();
    for group in extra {
        let run = group_run(&w, group, "2027-01", false).await.unwrap();
        assert_eq!(calculate(&w, run.id).await.employee_count, 1);
    }
    let (groups, many) = statements().await;
    assert_eq!(groups, 5);
    assert_eq!(many, one);
    w.db.drop_database().await;
}
