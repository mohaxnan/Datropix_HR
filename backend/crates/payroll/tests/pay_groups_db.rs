//! T-0250 S1 against a real PostgreSQL: pay groups and one run per group and month (migration 0110). A company that
//! never opens the setting has one default group and runs as before; two groups of one legal entity each run the
//! same month with their own people; an employee moved during a month is paid once, by the group that held him
//! when the month was opened; one group skips a month while the other runs it; a run with nobody to pay is locked
//! and the next month of its group opens; the month order and the trial run hold per group; the database keeps the
//! group of a run. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use kernel::{AppError, ErrorCode, FakeClock, TenantContext};
use payroll::Payroll;
use payroll::month_order::PayrollRunSkipInput;
use payroll::pay_groups::{PayGroupInput, PayGroupMemberInput, PayGroupPatch, PayGroupRunInput};
use payroll::runs::{PayrollRun, PayrollRunInput, RunFilter, RunStatus};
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
    member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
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

/// (employee, gross in halalas) of each payslip of the run, by employee id.
async fn payslips(w: &World, run: Uuid) -> Vec<(Uuid, i64)> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT employee_id, gross_amount FROM payroll_payslips WHERE run_id = $1 ORDER BY employee_id",
    )
    .bind(run)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    rows
}

fn sorted(mut pairs: Vec<(Uuid, i64)>) -> Vec<(Uuid, i64)> {
    pairs.sort();
    pairs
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

#[tokio::test]
async fn a_company_without_extra_groups_has_one_default_group_and_one_run_per_month() {
    let w = world().await;
    let groups = payroll::pay_groups::list(&w.module, &caller(&w.hr), Some(w.entity))
        .await
        .unwrap();
    assert_eq!(groups.items.len(), 1);
    let default = &groups.items[0];
    assert!(default.is_default && default.active);

    let january = default_run(&w, "2027-01").await.unwrap();
    assert_eq!(january.pay_group_id, default.id);
    assert!(january.pay_group.as_ref().unwrap().is_default);
    let calculated = calculate(&w, january.id).await;
    // Everybody, full month: 6,000 + 5,000 + 4,500 SAR.
    assert_eq!(calculated.employee_count, 3);
    assert_eq!(calculated.gross_total.halalas(), 1_550_000);
    assert!(!calculated.nobody_to_pay);
    let duplicate = default_run(&w, "2027-01").await.unwrap_err();
    refused(&duplicate, ErrorCode::Conflict, "month", "DUPLICATE");
    // The month order is unchanged: February waits for January.
    let waiting = default_run(&w, "2027-02").await.unwrap_err();
    refused(&waiting, ErrorCode::Conflict, "month", "PREVIOUS_UNCLOSED");
    // A second listing makes no second default group.
    let again = payroll::pay_groups::list(&w.module, &caller(&w.hr), None)
        .await
        .unwrap();
    assert_eq!(again.items.len(), 1);
}

#[tokio::test]
async fn two_groups_run_the_same_month_each_with_its_own_people() {
    let w = world().await;
    let branch = group(&w, "مجموعة الفرع").await;
    let (e1, e2, e3) = (w.people[0], w.people[1], w.people[2]);
    place(&w, branch, e2, "2027-01").await.unwrap();

    let main = default_run(&w, "2027-01").await.unwrap();
    let other = group_run(&w, branch, "2027-01", false).await.unwrap();
    assert_eq!(other.pay_group_id, branch);
    assert_ne!(main.pay_group_id, other.pay_group_id);
    let main_calc = calculate(&w, main.id).await;
    let other_calc = calculate(&w, other.id).await;
    assert_eq!(main_calc.employee_count, 2);
    assert_eq!(other_calc.employee_count, 1);
    assert_eq!(
        payslips(&w, main.id).await,
        sorted(vec![(e1, 600_000), (e3, 450_000)])
    );
    assert_eq!(payslips(&w, other.id).await, vec![(e2, 500_000)]);

    // Both close, each on its own; the list filters by group.
    close(&w, main.id).await;
    assert_eq!(close(&w, other.id).await.status, RunStatus::Locked);
    let listed = payroll::runs::list(
        &w.module,
        &caller(&w.hr),
        RunFilter {
            pay_group_id: Some(branch),
            ..RunFilter::default()
        },
        &kernel::PageRequest::new(None, None).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(
        listed.items.iter().map(|run| run.id).collect::<Vec<_>>(),
        vec![other.id]
    );
    assert_eq!(
        listed.items[0].pay_group.as_ref().unwrap().name_ar,
        "مجموعة الفرع"
    );

    // February of both opens; a group's first trial run is judged by its own runs only.
    let third = group(&w, "مجموعة ثالثة").await;
    let trial = group_run(&w, third, "2027-02", true).await.unwrap();
    assert!(trial.is_trial);
    let refused_trial = group_run(&w, branch, "2027-03", true).await.unwrap_err();
    refused(
        &refused_trial,
        ErrorCode::Conflict,
        "legal_entity_id",
        "LIVE_RUN_LOCKED",
    );
    // A trial run of another group never stops the lock of this one.
    let feb = group_run(&w, branch, "2027-02", false).await.unwrap();
    assert_eq!(close(&w, feb.id).await.status, RunStatus::Locked);
}

#[tokio::test]
async fn an_employee_moved_during_a_month_is_paid_once_by_the_group_that_held_him() {
    let w = world().await;
    let branch = group(&w, "مجموعة الفرع").await;
    let (e1, e2, e3) = (w.people[0], w.people[1], w.people[2]);
    let january = default_run(&w, "2027-01").await.unwrap();
    calculate(&w, january.id).await;

    // January is opened by the default group: the move takes effect from February.
    let late = place(&w, branch, e2, "2027-01").await.unwrap_err();
    refused(&late, ErrorCode::Conflict, "from_month", "MONTH_OPENED");
    assert_eq!(late.details[1].field, "opened_month:2027-01");
    let default = place(&w, branch, e2, "2027-02").await.unwrap();
    assert_eq!(default, january.pay_group_id);
    let again = place(&w, branch, e2, "2027-02").await.unwrap_err();
    refused(
        &again,
        ErrorCode::Conflict,
        "pay_group_id",
        "ALREADY_IN_GROUP",
    );

    // January: the default group pays him in full, the branch's January does not.
    let branch_jan = group_run(&w, branch, "2027-01", false).await.unwrap();
    assert_eq!(calculate(&w, branch_jan.id).await.employee_count, 0);
    assert_eq!(
        payslips(&w, january.id).await,
        sorted(vec![(e1, 600_000), (e2, 500_000), (e3, 450_000)])
    );
    close(&w, january.id).await;
    close(&w, branch_jan.id).await;

    // February (28 days): the branch pays him the full monthly wage, the default group no longer does.
    let feb_main = default_run(&w, "2027-02").await.unwrap();
    let feb_branch = group_run(&w, branch, "2027-02", false).await.unwrap();
    calculate(&w, feb_main.id).await;
    calculate(&w, feb_branch.id).await;
    assert_eq!(
        payslips(&w, feb_main.id).await,
        sorted(vec![(e1, 600_000), (e3, 450_000)])
    );
    assert_eq!(payslips(&w, feb_branch.id).await, vec![(e2, 500_000)]);

    // Every month of the year so far: exactly one payslip of him.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let per_month: Vec<(chrono::NaiveDate, i64)> = sqlx::query_as(
        "SELECT r.period_start, count(*) FROM payroll_payslips p JOIN payroll_runs r ON r.id = p.run_id \
         WHERE p.employee_id = $1 GROUP BY r.period_start ORDER BY r.period_start",
    )
    .bind(e2)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(per_month.len(), 2);
    assert!(per_month.iter().all(|(_, count)| *count == 1));

    // A group with people from now on is not turned off.
    let off = payroll::pay_groups::update(
        &w.module,
        &caller(&w.hr),
        &meta(),
        branch,
        &PayGroupPatch {
            active: Some(false),
            ..PayGroupPatch::default()
        },
    )
    .await
    .unwrap_err();
    refused(&off, ErrorCode::Conflict, "active", "HAS_MEMBERS");
    let default_off = payroll::pay_groups::update(
        &w.module,
        &caller(&w.hr),
        &meta(),
        january.pay_group_id,
        &PayGroupPatch {
            active: Some(false),
            ..PayGroupPatch::default()
        },
    )
    .await
    .unwrap_err();
    refused(&default_off, ErrorCode::Conflict, "active", "DEFAULT_GROUP");
}

#[tokio::test]
async fn one_group_skips_a_month_while_the_other_runs_it() {
    let w = world().await;
    let branch = group(&w, "مجموعة الفرع").await;
    place(&w, branch, w.people[2], "2027-01").await.unwrap();
    let main = default_run(&w, "2027-01").await.unwrap();
    let other = group_run(&w, branch, "2027-01", false).await.unwrap();

    let skipped = payroll::month_order::skip(
        &w.module,
        &caller(&w.hr),
        &meta(),
        other.id,
        &PayrollRunSkipInput {
            reason: "Paid outside the system".into(),
            wages_paid_outside: true,
        },
    )
    .await
    .unwrap();
    assert_eq!(skipped.run.status, RunStatus::Skipped);
    // The default group's January is untouched and still calculates its two people.
    assert_eq!(calculate(&w, main.id).await.employee_count, 2);
    // The branch goes on with February; the default group waits for its own January.
    group_run(&w, branch, "2027-02", false).await.unwrap();
    let waiting = default_run(&w, "2027-02").await.unwrap_err();
    refused(&waiting, ErrorCode::Conflict, "month", "PREVIOUS_UNCLOSED");
    close(&w, main.id).await;
    default_run(&w, "2027-02").await.unwrap();
}

#[tokio::test]
async fn a_run_with_nobody_to_pay_closes_and_the_next_month_opens() {
    let w = world().await;
    let empty = group(&w, "مجموعة فارغة").await;
    let january = group_run(&w, empty, "2027-01", false).await.unwrap();
    assert!(!january.nobody_to_pay);
    let calculated = calculate(&w, january.id).await;
    assert_eq!(calculated.employee_count, 0);
    assert!(calculated.nobody_to_pay);
    let locked = close(&w, january.id).await;
    assert_eq!(locked.status, RunStatus::Locked);
    assert!(locked.nobody_to_pay);
    let february = group_run(&w, empty, "2027-02", false).await.unwrap();
    assert_eq!(february.status, RunStatus::Draft);
    // A run with people is not "nobody to pay".
    let main = default_run(&w, "2027-01").await.unwrap();
    assert!(!calculate(&w, main.id).await.nobody_to_pay);
}

#[tokio::test]
async fn the_database_keeps_the_group_of_a_run_and_one_run_per_group_and_month() {
    let w = world().await;
    let branch = group(&w, "مجموعة الفرع").await;
    let main = default_run(&w, "2027-01").await.unwrap();
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let moved = sqlx::query("UPDATE payroll_runs SET pay_group_id = $2 WHERE id = $1")
        .bind(main.id)
        .bind(branch)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(
        moved.as_database_error().and_then(|e| e.code()).as_deref(),
        Some("23514")
    );
    tx.rollback().await.unwrap();
    // A writer that names no group gets the default group; a second run of it in the month is refused.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let twice = sqlx::query(
        "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
         VALUES ($1, $2, DATE '2027-01-01', DATE '2027-01-31')",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.entity)
    .execute(&mut *tx)
    .await
    .unwrap_err();
    assert_eq!(
        twice.as_database_error().and_then(|e| e.code()).as_deref(),
        Some("23505")
    );
    tx.rollback().await.unwrap();
    // The default flag never changes.
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let flag = sqlx::query("UPDATE payroll_pay_groups SET is_default = true WHERE id = $1")
        .bind(branch)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(
        flag.as_database_error().and_then(|e| e.code()).as_deref(),
        Some("23514")
    );
    tx.rollback().await.unwrap();
}

/// q852 B1: the last sent month of a hold counts only the runs that pay the employee. Group B sends and locks January
/// while his own group's January is still CALCULATED: a plain release keeps nothing of January and calculates his
/// group's January again (preview and release say the same).
#[tokio::test]
async fn a_release_ignores_the_sent_month_of_another_group() {
    use payroll::holds::{
        self, SalaryHoldDebtKind, SalaryHoldInput, SalaryHoldReasonCode, SalaryHoldReleaseInput,
        SalaryHoldReleaseMode,
    };
    let w = world().await;
    let branch = group(&w, "مجموعة الفرع").await;
    let (e1, e2) = (w.people[0], w.people[1]);
    // E1 stays in the default group; E2 is the branch group's only member.
    place(&w, branch, e2, "2027-01").await.unwrap();
    let hold = holds::hold(
        &w.module,
        &caller(&w.hr),
        &meta(),
        e1,
        &SalaryHoldInput {
            from_month: "2027-01".into(),
            reason_code: SalaryHoldReasonCode::CourtOrder,
            document_reference: "SYN-COURT-7".into(),
            debt_kind: SalaryHoldDebtKind::Other,
            share_bp: Some(2_500),
            month_amount: None,
            reason: "Synthetic court order".into(),
        },
    )
    .await
    .unwrap()
    .id;
    let main = default_run(&w, "2027-01").await.unwrap();
    calculate(&w, main.id).await;
    let other = group_run(&w, branch, "2027-01", false).await.unwrap();
    assert_eq!(close(&w, other.id).await.status, RunStatus::Locked);

    let preview = holds::release_preview(
        &w.module,
        &caller(&w.hr),
        e1,
        hold,
        SalaryHoldReleaseMode::Stop,
    )
    .await
    .unwrap();
    assert_eq!(preview.to_month.as_deref(), Some("2026-12"));
    assert_eq!(preview.stops_from, "2027-01");
    assert!(preview.kept.is_empty(), "{preview:?}");
    assert_eq!(
        preview
            .recalculate
            .iter()
            .map(|m| m.run_id)
            .collect::<Vec<_>>(),
        vec![main.id]
    );

    let released = holds::release(
        &w.module,
        &caller(&w.hr),
        &meta(),
        e1,
        hold,
        &SalaryHoldReleaseInput {
            reason: "The court lifted the order".into(),
            give_back: false,
            cancel_reference: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        released
            .recalculate
            .iter()
            .map(|m| m.run_id)
            .collect::<Vec<_>>(),
        vec![main.id]
    );
}

/// q852-5: a group whose former member had a past month in it with no run is not turned off; once that month is run,
/// it is.
#[tokio::test]
async fn a_group_with_an_unrun_past_month_is_not_turned_off() {
    let w = world().await;
    let branch = group(&w, "مجموعة الفرع").await;
    let default = payroll::pay_groups::list(&w.module, &caller(&w.hr), Some(w.entity))
        .await
        .unwrap()
        .items
        .into_iter()
        .find(|g| g.is_default)
        .unwrap()
        .id;
    let e2 = w.people[1];
    place(&w, branch, e2, "2027-03").await.unwrap();
    place(&w, default, e2, "2027-04").await.unwrap();
    let off = PayGroupPatch {
        active: Some(false),
        ..PayGroupPatch::default()
    };
    let unrun = payroll::pay_groups::update(&w.module, &caller(&w.hr), &meta(), branch, &off)
        .await
        .unwrap_err();
    refused(
        &unrun,
        ErrorCode::Conflict,
        "active",
        "GROUP_HAS_UNRUN_MONTHS",
    );
    assert_eq!(
        (
            unrun.details[1].field.as_str(),
            unrun.details[1].code.as_str()
        ),
        ("unrun_month:2027-03", "NO_RUN")
    );
    for month in ["2027-01", "2027-02", "2027-03"] {
        let run = group_run(&w, branch, month, false).await.unwrap();
        close(&w, run.id).await;
    }
    let turned = payroll::pay_groups::update(&w.module, &caller(&w.hr), &meta(), branch, &off)
        .await
        .unwrap();
    assert!(!turned.active);
}

/// u866-14: a group's run never passes a month somebody is placed in it for and it has not run: the group could
/// never add that month later (EARLIER_THAN_LATEST), so its people would be paid by nobody. A group without
/// placements, like the default group of a company that never opens the setting, starts with any month.
#[tokio::test]
async fn a_group_runs_the_oldest_month_of_its_members_first() {
    let w = world().await;
    let branch = group(&w, "مجموعة الفرع").await;
    place(&w, branch, w.people[1], "2027-01").await.unwrap();
    let unrun = |error: &AppError, month: &str| {
        refused(error, ErrorCode::Conflict, "month", "MEMBER_MONTH_UNRUN");
        assert_eq!(
            (
                error.details[1].field.as_str(),
                error.details[1].code.as_str()
            ),
            (format!("unrun_month:{month}").as_str(), "NO_RUN")
        );
    };
    let early = group_run(&w, branch, "2027-03", false).await.unwrap_err();
    unrun(&early, "2027-01");
    // Nothing was made: January itself opens.
    let january = group_run(&w, branch, "2027-01", false).await.unwrap();
    close(&w, january.id).await;
    // No gap after it either: February before March.
    let gap = group_run(&w, branch, "2027-03", false).await.unwrap_err();
    unrun(&gap, "2027-02");
    let february = group_run(&w, branch, "2027-02", false).await.unwrap();
    close(&w, february.id).await;
    group_run(&w, branch, "2027-03", false).await.unwrap();
    // The default group has no placement: its first run may be March.
    default_run(&w, "2027-03").await.unwrap();
}

/// Waits until a session of this database stands in front of a lock.
async fn one_waits(w: &World) {
    let admin = w.db.admin_pool().await;
    for _ in 0..400 {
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
    panic!("nobody ever waited for the lock");
}

/// Another session holds the month order of the legal entity and turns the group off in it, as
/// `pay_groups::update` does; it commits once `racing` stands in front of the lock.
async fn while_turned_off<T>(w: &World, group: Uuid, racing: impl Future<Output = T>) -> T {
    let mut gate = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('payroll.month_order:' || $1::text, 0))",
    )
    .bind(w.entity)
    .execute(&mut *gate)
    .await
    .unwrap();
    sqlx::query("UPDATE payroll_pay_groups SET active = false WHERE id = $1")
        .bind(group)
        .execute(&mut *gate)
        .await
        .unwrap();
    let (answer, ()) = tokio::join!(racing, async {
        one_waits(w).await;
        gate.commit().await.unwrap();
    });
    answer
}

async fn members_of(w: &World, group: Uuid) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let count = sqlx::query_scalar(
        "SELECT count(*) FROM payroll_pay_group_members WHERE pay_group_id = $1",
    )
    .bind(group)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    count
}

/// q852-5, the race: a placement that read the group as on before the turn-off committed decides again under the
/// month-order lock, so nobody lands in a group that is off.
#[tokio::test]
async fn a_placement_never_passes_a_group_being_turned_off() {
    let w = world().await;
    let branch = group(&w, "مجموعة الفرع").await;
    let late = while_turned_off(&w, branch, place(&w, branch, w.people[1], "2027-05"))
        .await
        .unwrap_err();
    refused(&late, ErrorCode::Conflict, "pay_group_id", "GROUP_OFF");
    assert_eq!(members_of(&w, branch).await, 0);
}

/// q852-5, the same race for a new run and a new trial run of the group.
#[tokio::test]
async fn a_new_run_never_passes_a_group_being_turned_off() {
    let w = world().await;
    for trial in [false, true] {
        let branch = group(
            &w,
            if trial {
                "مجموعة ثانية"
            } else {
                "مجموعة الفرع"
            },
        )
        .await;
        let late = while_turned_off(&w, branch, group_run(&w, branch, "2027-01", trial))
            .await
            .unwrap_err();
        refused(&late, ErrorCode::Conflict, "pay_group_id", "GROUP_OFF");
        let listed = payroll::runs::list(
            &w.module,
            &caller(&w.hr),
            RunFilter {
                pay_group_id: Some(branch),
                ..RunFilter::default()
            },
            &kernel::PageRequest::new(None, None).unwrap(),
        )
        .await
        .unwrap();
        assert!(listed.items.is_empty(), "{:?}", listed.items);
    }
}

/// q852-6: the month check and the month state show the default group's run only, so they name every pay group of the
/// legal entity that has somebody placed for a month up to the asked one and never ran it, with its oldest such
/// month. A company with only the default group gets an empty list.
#[tokio::test]
async fn the_month_check_and_state_name_a_group_month_that_was_never_run() {
    let w = world().await;
    let hr = caller(&w.hr);
    // (group, month) of what the state and the check name; both say the same.
    let named = async |month: &str| {
        let state = payroll::month::state(&w.module, &hr, w.entity, month)
            .await
            .unwrap();
        let check = payroll::month::check(&w.module, &hr, w.entity, month)
            .await
            .unwrap();
        assert_eq!(state.unrun_pay_group_months, check.unrun_pay_group_months);
        state
            .unrun_pay_group_months
            .into_iter()
            .map(|unrun| (unrun.pay_group_id, unrun.month))
            .collect::<Vec<_>>()
    };
    assert!(named("2027-02").await.is_empty(), "the default group only");

    let branch = group(&w, "مجموعة الفرع").await;
    assert!(named("2027-02").await.is_empty(), "nobody is placed in it");
    place(&w, branch, w.people[1], "2027-01").await.unwrap();
    let january = default_run(&w, "2027-01").await.unwrap();
    close(&w, january.id).await;
    default_run(&w, "2027-02").await.unwrap();
    // The page of February shows the default group's run; the branch group still owes January.
    let state = payroll::month::state(&w.module, &hr, w.entity, "2027-02")
        .await
        .unwrap();
    assert_eq!(
        state.run.as_ref().map(|run| run.pay_group_id),
        Some(january.pay_group_id)
    );
    let unrun = &state.unrun_pay_group_months;
    assert_eq!(unrun.len(), 1);
    assert_eq!(
        (
            unrun[0].pay_group_id,
            unrun[0].name_ar.as_str(),
            unrun[0].month.as_str()
        ),
        (branch, "مجموعة الفرع", "2027-01")
    );
    // A month before he was placed owes nothing.
    assert!(named("2026-12").await.is_empty());

    // January of the branch group is made (open counts as run: the run list shows it), February is next.
    let branch_january = group_run(&w, branch, "2027-01", false).await.unwrap();
    assert_eq!(named("2027-01").await, vec![]);
    assert_eq!(named("2027-02").await, vec![(branch, "2027-02".to_owned())]);
    close(&w, branch_january.id).await;
    group_run(&w, branch, "2027-02", false).await.unwrap();
    assert!(named("2027-02").await.is_empty());
    assert_eq!(named("2027-03").await, vec![(branch, "2027-03".to_owned())]);
}

/// The second detail of a refusal: (`<name>:<YYYY-MM>`, the code beside it).
fn second_detail(error: &AppError) -> (&str, &str) {
    (
        error.details[1].field.as_str(),
        error.details[1].code.as_str(),
    )
}

async fn default_group_of(w: &World) -> Uuid {
    payroll::pay_groups::list(&w.module, &caller(&w.hr), Some(w.entity))
        .await
        .unwrap()
        .items
        .into_iter()
        .find(|g| g.is_default)
        .unwrap()
        .id
}

/// A membership row written past `place`, as the rows of a group that was stuck before q919-4 are.
async fn placed_by_sql(w: &World, group: Uuid, employee: Uuid, from: &str) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_pay_group_members (tenant_id, employee_id, legal_entity_id, pay_group_id, from_month) \
         VALUES ($1, $2, $3, $4, $5::date)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(w.entity)
    .bind(group)
    .bind(format!("{from}-01"))
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// q919-4, the case claude-qa reproduced on PR #919: a group with nobody in it locks its first run, March. An
/// employee with a move in March is then placed in it from February. Before the fix that was accepted (only the
/// runs up to his next move were read), and the group could make neither February (EARLIER_THAN_LATEST) nor April
/// (MEMBER_MONTH_UNRUN). Now the placement is refused, nothing is written and the group goes on.
#[tokio::test]
async fn nobody_joins_a_group_before_its_latest_run() {
    let w = world().await;
    let group_b = group(&w, "مجموعة ب").await;
    let group_c = group(&w, "مجموعة ج").await;
    let e2 = w.people[1];
    let march = group_run(&w, group_b, "2027-03", false).await.unwrap();
    assert_eq!(close(&w, march.id).await.status, RunStatus::Locked);
    place(&w, group_c, e2, "2027-03").await.unwrap();

    let early = place(&w, group_b, e2, "2027-02").await.unwrap_err();
    refused(&early, ErrorCode::Conflict, "from_month", "MONTH_OPENED");
    assert_eq!(second_detail(&early), ("opened_month:2027-03", "LOCKED"));
    assert_eq!(members_of(&w, group_b).await, 0);
    // An employee with no later move was refused before too, and still is.
    let plain = place(&w, group_b, w.people[0], "2027-02")
        .await
        .unwrap_err();
    refused(&plain, ErrorCode::Conflict, "from_month", "MONTH_OPENED");
    assert_eq!(second_detail(&plain), ("opened_month:2027-03", "LOCKED"));

    // The older month stays refused, and the group is not stuck: April opens.
    let february = group_run(&w, group_b, "2027-02", false).await.unwrap_err();
    refused(
        &february,
        ErrorCode::Conflict,
        "month",
        "EARLIER_THAN_LATEST",
    );
    assert_eq!(second_detail(&february), ("latest_month:2027-03", "LOCKED"));
    group_run(&w, group_b, "2027-04", false).await.unwrap();
}

/// q919-4: "latest run" is read as the month order reads it. An open run and a skipped month count, and the
/// refusal names the group's latest run; a trial run is no month of the payroll and does not count.
#[tokio::test]
async fn the_latest_run_of_a_group_counts_open_and_skipped_months_but_no_trial_run() {
    let w = world().await;
    let (e1, e2, e3) = (w.people[0], w.people[1], w.people[2]);
    let away = group(&w, "مجموعة أخرى").await;
    for employee in [e1, e2, e3] {
        place(&w, away, employee, "2027-03").await.unwrap();
    }

    // A skipped March, then an open April: the latest one is named.
    let skipping = group(&w, "مجموعة تتخطى").await;
    let march = group_run(&w, skipping, "2027-03", false).await.unwrap();
    payroll::month_order::skip(
        &w.module,
        &caller(&w.hr),
        &meta(),
        march.id,
        &PayrollRunSkipInput {
            reason: "Nobody was paid by this group".into(),
            wages_paid_outside: true,
        },
    )
    .await
    .unwrap();
    let skipped = place(&w, skipping, e1, "2027-02").await.unwrap_err();
    refused(&skipped, ErrorCode::Conflict, "from_month", "MONTH_OPENED");
    assert_eq!(second_detail(&skipped), ("opened_month:2027-03", "SKIPPED"));
    group_run(&w, skipping, "2027-04", false).await.unwrap();
    let open = place(&w, skipping, e2, "2027-02").await.unwrap_err();
    refused(&open, ErrorCode::Conflict, "from_month", "MONTH_OPENED");
    assert_eq!(second_detail(&open), ("opened_month:2027-04", "DRAFT"));
    assert_eq!(members_of(&w, skipping).await, 0);

    // A group with a trial run of March only: February is joined, and the group then runs February first.
    let trying = group(&w, "مجموعة تجريبية").await;
    assert!(
        group_run(&w, trying, "2027-03", true)
            .await
            .unwrap()
            .is_trial
    );
    place(&w, trying, e3, "2027-02").await.unwrap();
    assert_eq!(members_of(&w, trying).await, 1);
    group_run(&w, trying, "2027-02", false).await.unwrap();
}

/// q919-4 changes nothing from the latest run on: its own month is refused as before (a run covers it), a month after
/// it is joined, with or without a later move of the employee.
#[tokio::test]
async fn joining_a_group_in_the_month_of_its_latest_run_and_after_it_is_as_before() {
    let w = world().await;
    let group_b = group(&w, "مجموعة ب").await;
    let group_c = group(&w, "مجموعة ج").await;
    let (e1, e2) = (w.people[0], w.people[1]);
    let default = default_group_of(&w).await;
    group_run(&w, group_b, "2027-03", false).await.unwrap();

    let same = place(&w, group_b, e2, "2027-03").await.unwrap_err();
    refused(&same, ErrorCode::Conflict, "from_month", "MONTH_OPENED");
    assert_eq!(second_detail(&same), ("opened_month:2027-03", "DRAFT"));
    assert_eq!(place(&w, group_b, e2, "2027-04").await.unwrap(), default);
    // With a later move: June in another group, April and May in this one.
    place(&w, group_c, e1, "2027-06").await.unwrap();
    assert_eq!(place(&w, group_b, e1, "2027-04").await.unwrap(), default);
    assert_eq!(members_of(&w, group_b).await, 2);
}

/// A group that got stuck before q919-4 (its row is written by SQL, as `place` no longer writes it): March is
/// locked and an employee is in it from February until his move in March. The group makes neither month.
async fn stuck_group(w: &World) -> (Uuid, Uuid) {
    let group_b = group(w, "مجموعة ب").await;
    let group_c = group(w, "مجموعة ج").await;
    let e2 = w.people[1];
    let march = group_run(w, group_b, "2027-03", false).await.unwrap();
    close(w, march.id).await;
    place(w, group_c, e2, "2027-03").await.unwrap();
    placed_by_sql(w, group_b, e2, "2027-02").await;
    let february = group_run(w, group_b, "2027-02", false).await.unwrap_err();
    refused(
        &february,
        ErrorCode::Conflict,
        "month",
        "EARLIER_THAN_LATEST",
    );
    let april = group_run(w, group_b, "2027-04", false).await.unwrap_err();
    refused(&april, ErrorCode::Conflict, "month", "MEMBER_MONTH_UNRUN");
    assert_eq!(second_detail(&april), ("unrun_month:2027-02", "NO_RUN"));
    (group_b, e2)
}

/// The way out of a group that is already stuck, as the web sentence names it: the employee is put back in his
/// previous group from that same month while that group has no run of it, and the stuck group's next month opens.
#[tokio::test]
async fn a_stuck_group_opens_once_its_member_is_back_in_a_previous_group_without_a_run() {
    let w = world().await;
    let default = default_group_of(&w).await;
    let (group_b, e2) = stuck_group(&w).await;
    assert_eq!(place(&w, default, e2, "2027-02").await.unwrap(), group_b);
    assert_eq!(members_of(&w, group_b).await, 0);
    group_run(&w, group_b, "2027-04", false).await.unwrap();
    // The previous group pays him February: its run of that month holds all three people.
    let february = default_run(&w, "2027-02").await.unwrap();
    assert_eq!(calculate(&w, february.id).await.employee_count, 3);
}

/// The same way out is closed once the previous group has a run of that month (the month keeps its people), and
/// also when it has a run of a later month only (q919-4: it could never run February for him). The group stays
/// stuck: the way out of that state is T-0116 q919-6.
#[tokio::test]
async fn a_stuck_group_stays_stuck_when_the_previous_group_ran_that_month_or_a_later_one() {
    for ran in ["2027-02", "2027-03"] {
        let w = world().await;
        let default = default_group_of(&w).await;
        let (group_b, e2) = stuck_group(&w).await;
        default_run(&w, ran).await.unwrap();
        let back = place(&w, default, e2, "2027-02").await.unwrap_err();
        refused(&back, ErrorCode::Conflict, "from_month", "MONTH_OPENED");
        assert_eq!(
            second_detail(&back),
            (format!("opened_month:{ran}").as_str(), "DRAFT")
        );
        assert_eq!(members_of(&w, group_b).await, 1, "{ran}");
        let april = group_run(&w, group_b, "2027-04", false).await.unwrap_err();
        refused(&april, ErrorCode::Conflict, "month", "MEMBER_MONTH_UNRUN");
    }
}

/// What the other session of [`while_written`] writes, past the module.
#[derive(Clone, Copy)]
enum Written {
    /// A DRAFT live run of the group for March 2027.
    MarchRun(Uuid),
    /// The employee in the group from February 2027.
    FebruaryMember(Uuid, Uuid),
}

/// Another session holds the month order of the legal entity and writes `written` in it; it commits once `racing`
/// stands in front of the lock.
async fn while_written<T>(w: &World, written: Written, racing: impl Future<Output = T>) -> T {
    let mut gate = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('payroll.month_order:' || $1::text, 0))",
    )
    .bind(w.entity)
    .execute(&mut *gate)
    .await
    .unwrap();
    let tenant = *w.tenant.tenant_id.as_uuid();
    match written {
        Written::MarchRun(group) => sqlx::query(
            "INSERT INTO payroll_runs (tenant_id, legal_entity_id, pay_group_id, period_start, period_end, \
             created_by_membership_id) VALUES ($1, $2, $3, DATE '2027-03-01', DATE '2027-03-31', $4)",
        )
        .bind(tenant)
        .bind(w.entity)
        .bind(group)
        .bind(w.hr.membership_id),
        Written::FebruaryMember(group, employee) => sqlx::query(
            "INSERT INTO payroll_pay_group_members (tenant_id, employee_id, legal_entity_id, pay_group_id, \
             from_month) VALUES ($1, $2, $3, $4, DATE '2027-02-01')",
        )
        .bind(tenant)
        .bind(employee)
        .bind(w.entity)
        .bind(group),
    }
    .execute(&mut *gate)
    .await
    .unwrap();
    let (answer, ()) = tokio::join!(racing, async {
        one_waits(w).await;
        gate.commit().await.unwrap();
    });
    answer
}

/// q919-4, the race in both directions: a placement and a new run of the group take the month-order lock before
/// they decide, so whichever comes second sees the other. A placement from February never passes a March run being
/// made, and a March run never passes a placement from February being written.
#[tokio::test]
async fn a_placement_and_a_new_run_of_the_group_never_pass_each_other() {
    let w = world().await;
    let group_c = group(&w, "مجموعة ج").await;
    let e2 = w.people[1];
    place(&w, group_c, e2, "2027-03").await.unwrap();

    let running = group(&w, "مجموعة ب").await;
    let late = while_written(
        &w,
        Written::MarchRun(running),
        place(&w, running, e2, "2027-02"),
    )
    .await
    .unwrap_err();
    refused(&late, ErrorCode::Conflict, "from_month", "MONTH_OPENED");
    assert_eq!(second_detail(&late), ("opened_month:2027-03", "DRAFT"));
    assert_eq!(members_of(&w, running).await, 0);

    let joined = group(&w, "مجموعة د").await;
    let passed = while_written(
        &w,
        Written::FebruaryMember(joined, e2),
        group_run(&w, joined, "2027-03", false),
    )
    .await
    .unwrap_err();
    refused(&passed, ErrorCode::Conflict, "month", "MEMBER_MONTH_UNRUN");
    assert_eq!(second_detail(&passed), ("unrun_month:2027-02", "NO_RUN"));
}

/// q1136-3: the group of a day (a settlement, a penalty) reads the placements by a rule of its own; a run does not. E2 moved to another
/// legal entity in January and is placed there from January on. E3 went there and came back in the same month: his newest placement is of
/// the other legal entity, so the default group of his own pays him.
#[tokio::test]
async fn a_run_takes_the_same_people_after_a_move_between_legal_entities() {
    let w = world().await;
    let default = default_group_of(&w).await;
    let branch = group(&w, "مجموعة الفرع").await;
    let (e1, e2, e3) = (w.people[0], w.people[1], w.people[2]);
    for person in [e2, e3] {
        placed_by_sql(&w, branch, person, "2026-12").await;
    }
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let t = *w.tenant.tenant_id.as_uuid();
    let other: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en, mhrsd_office_code, mhrsd_sequence) \
         VALUES ($1, 'منشأة أخرى', 'Synthetic Two', '1', '54321') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let there: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar) VALUES ($1, $2, 'مجموعة هناك') RETURNING id",
    )
    .bind(t)
    .bind(other)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    for person in [e2, e3] {
        sqlx::query(
            "INSERT INTO payroll_pay_group_members (tenant_id, employee_id, legal_entity_id, pay_group_id, from_month) \
             VALUES ($1, $2, $3, $4, DATE '2027-01-01')",
        )
        .bind(t)
        .bind(person)
        .bind(other)
        .bind(there)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    // As `people::employees::update` writes the moves.
    for (person, on, from, to) in [
        (e2, "2027-01-11", w.entity, other),
        (e3, "2027-01-11", w.entity, other),
        (e3, "2027-01-21", other, w.entity),
    ] {
        sqlx::query(
            "INSERT INTO employment_events (tenant_id, employee_id, event_type, effective_date, changes) \
             VALUES ($1, $2, 'TRANSFER', $3::date, jsonb_build_array(jsonb_build_object('field', \
             'legal_entity_id', 'before', $4::uuid, 'after', $5::uuid)))",
        )
        .bind(t)
        .bind(person)
        .bind(on)
        .bind(from)
        .bind(to)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    sqlx::query("UPDATE employees SET legal_entity_id = $2 WHERE id = $1")
        .bind(e2)
        .bind(other)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    for (group, mut expected) in [(default, vec![e1, e3]), (branch, vec![]), (there, vec![e2])] {
        let run = group_run(&w, group, "2027-01", true).await.unwrap();
        calculate(&w, run.id).await;
        let paid: Vec<Uuid> = payslips(&w, run.id).await.iter().map(|p| p.0).collect();
        expected.sort();
        assert_eq!(paid, expected);
    }
    // On a day before the move, and on one after he came back, E3 is in the group he was placed in.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for day in [10, 25] {
        let day = chrono::NaiveDate::from_ymd_opt(2027, 1, day).unwrap();
        let of = payroll::pay_groups::of_people_on(&mut tx, day, &[(e3, w.entity)])
            .await
            .unwrap();
        assert_eq!(of[&e3], branch);
    }
    tx.commit().await.unwrap();
}
