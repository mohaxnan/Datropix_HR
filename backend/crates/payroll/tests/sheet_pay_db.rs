//! T-0149 part 3 against a real PostgreSQL (TestDb): a pay run takes its attendance from the confirmed
//! sheet. What it pays equals the sheet, it is not sent before the sheet is confirmed or after it changed,
//! overtime is not paid twice unnoticed, a day that changed later is settled once in the next salary, and a
//! run that was sent by the release before keeps its pay. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod late_leave;
mod part_month;

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use approvals::requests::Decision;
use approvals::stand_in::{DecideForInput, decide_for};
use attendance::Attendance;
use attendance::compute::{OpenMode, OvertimeMode, PatternKind, PunchDirection, local_instant};
use attendance::patterns::WorkPatternInput;
use attendance::punches::PunchInput;
use attendance::rules::{
    EmployeeRule, EmployeeRuleBatchInput, EmployeeRuleDetails, EmployeeRuleInput, RuleFilter,
    RuleReason, RuleRefusalCode,
};
use attendance::sheet::{
    self, DifferenceFilter, FactDays, ItemFilter, SheetConfirmInput, SheetDecisionCode,
    SheetDecisionInput, SheetDecisionsInput, SheetDifference, SheetDifferenceAction,
    SheetDifferenceCause, SheetDifferenceInput, SheetDifferenceMoveInput, SheetDifferenceStatus,
    SheetItemState, SheetItemType, SheetReopenInput,
};
use attendance::shifts::ShiftInput;
use audit::RequestMeta;
use chrono::{Datelike, NaiveDate, NaiveTime, TimeZone, Utc, Weekday};
use db::testing::TestDb;
use kernel::{
    AppError, CivilDate, ErrorCode, FakeClock, Money, PageRequest, TenantContext, Timestamp,
};
use payroll::Payroll;
use payroll::calc::{DayBasis, LineKind, SalaryChangeInMonth};
use payroll::calculation_settings::{self, CalculationSettingsInput};
use payroll::corrections::{
    self, PayslipCorrectedLine, PayslipCorrectionDraft, PayslipCorrectionInput,
    PayslipCorrectionPreview,
};
use payroll::hour_policies::HourPolicyInput;
use payroll::open_differences::{
    self, OpenAttendanceDifference, OpenAttendanceDifferencePage, OpenDifferenceFilter,
    OpenDifferenceState,
};
use payroll::outside_payments::{
    self, OutsidePaymentInput, OutsidePaymentStatus, OutsidePaymentTarget,
};
use payroll::payslips::{CarryReason, Payslip};
use payroll::run_attendance::{RunAttendance, RunAttendanceState};
use payroll::run_operations::{self, OperationStatus, RunAction, RunActionHandler};
use payroll::runs::{EntryKind, PayrollRun, PayrollRunInput, RunEntryInput, RunStatus};
use payroll::salary::{self, EmployeeSalaryChangeInput};
use payroll::salary_preview::{self, EmployeeSalaryChangePreview, RecordedSalaryDifference};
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
const DIFFERENCE: &str = "ATTENDANCE_DIFFERENCE_2026_11";

/// Everybody earns 5 000 + 1 000 housing for 40 hours in 5 days, so a day is worth 200.00 and an hour
/// 25.00, and worked 08:00-17:00 on every work day of November 2026 except as said.
struct World {
    db: TestDb,
    tenant: TenantContext,
    module: Payroll,
    /// The attendance module as the api wires it: it knows the pay runs.
    time: Attendance,
    clock: Arc<FakeClock>,
    owner: Principal,
    hr: Principal,
    entity: Uuid,
    /// Absent on Sun 8, no check-out on Mon 9.
    absent: Uuid,
    /// Two hours after the shift on Thu 12, which HR accepts.
    extra: Uuid,
    /// The same two hours, which HR refuses.
    refused: Uuid,
    /// An hour late on Mon 2.
    errand: Uuid,
    /// On Tue 3: 40 minutes late, an hour early out.
    late: Uuid,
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

fn nov(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 11, day).unwrap()
}

fn instant(day: u32, hour: u32, minute: u32) -> chrono::DateTime<Utc> {
    local_instant(nov(day), NaiveTime::from_hms_opt(hour, minute, 0).unwrap())
}

async fn set(tx: &mut db::TenantTx, key: &str, value: &str) {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) VALUES ($1, $2, 'string', to_jsonb($3::text)) \
         ON CONFLICT (tenant_id, key) DO UPDATE SET value = EXCLUDED.value",
    )
    .bind(tenant)
    .bind(key)
    .bind(value)
    .execute(&mut **tx)
    .await
    .unwrap();
}

async fn source(w: &World, value: &str) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    set(&mut tx, "payroll.attendance_source", value).await;
    tx.commit().await.unwrap();
}

/// (day, in, out) of a day that differs from 08:00-17:00.
type Odd = (u32, Option<(u32, u32)>, Option<(u32, u32)>);

/// Somebody with his punches of November.
async fn employee(tx: &mut db::TenantTx, entity: Uuid, code: &str, odd: &[Odd]) -> Uuid {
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
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
         housing_allowance) VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', 40, 500000, 100000)",
    )
    .bind(tenant)
    .bind(id)
    .execute(&mut **tx)
    .await
    .unwrap();
    for day in (1..=30).filter(|d| !matches!(nov(*d).weekday(), Weekday::Fri | Weekday::Sat)) {
        let times = odd.iter().find(|(d, _, _)| *d == day);
        let (start, end) = times.map_or((Some((8, 0)), Some((17, 0))), |(_, i, o)| (*i, *o));
        for (time, direction) in [(start, "IN"), (end, "OUT")] {
            let Some((hour, minute)) = time else { continue };
            sqlx::query(
                "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source) \
                 VALUES ($1, $2, $3, $4, 'MANUAL')",
            )
            .bind(tenant)
            .bind(id)
            .bind(instant(day, hour, minute))
            .bind(direction)
            .execute(&mut **tx)
            .await
            .unwrap();
        }
    }
    id
}

/// Today is Fri 11 December 2026. The company deducts late minutes and early leave.
async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let (eight, five) = (Some((8, 0)), Some((17, 0)));
    let seven = Some((19, 0));
    let absent = employee(&mut tx, entity, "E1", &[(8, None, None), (9, eight, None)]).await;
    let extra = employee(&mut tx, entity, "E2", &[(12, eight, seven)]).await;
    let refused = employee(&mut tx, entity, "E3", &[(12, eight, seven)]).await;
    let errand = employee(&mut tx, entity, "E4", &[(2, Some((9, 0)), five)]).await;
    let late = employee(&mut tx, entity, "E5", &[(3, Some((8, 40)), Some((16, 0)))]).await;
    people::directory::seed_user_link(&mut tx, absent, hr.membership_id)
        .await
        .unwrap();
    set(&mut tx, "payroll.late_deduction", "MINUTE_RATE").await;
    set(&mut tx, "payroll.early_leave_deduction", "MINUTE_RATE").await;
    leave::ensure_setup(&mut tx).await.unwrap();
    tx.commit().await.unwrap();

    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    let calendar = Arc::new(leave::calendar::LeaveCalendar);
    let module = Payroll::new(db.app_user().clone(), clock.clone(), calendar, None);
    let time = module
        .attendance
        .clone()
        .with_payroll_locks(Arc::new(LockedMonths));
    attendance::shifts::create(
        &time,
        &caller(&owner),
        &meta(),
        &ShiftInput {
            code: "DAY".into(),
            name_ar: "وردية".into(),
            name_en: "Day shift".into(),
            start_time: "08:00".into(),
            end_time: "17:00".into(),
            grace_minutes: 15,
            work_days: vec![7, 1, 2, 3, 4],
            is_default: true,
            active: true,
        },
    )
    .await
    .unwrap();
    World {
        db,
        tenant,
        module,
        time,
        clock,
        owner,
        hr,
        entity,
        absent,
        extra,
        refused,
        errand,
        late,
    }
}

/// An hour away on the morning of Mon 2, approved.
async fn errand_is_approved(w: &World) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO time_short_absences (tenant_id, employee_id, work_date, starts_at, ends_at, minutes, \
         month_minutes, reason) VALUES ($1, $2, $3, $4, $5, 60, 60, 'Synthetic errand') RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.errand)
    .bind(nov(2))
    .bind(instant(2, 8, 0))
    .bind(instant(2, 9, 0))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE time_short_absences SET status = 'APPROVED', decided_at = now() WHERE id = $1",
    )
    .bind(id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// HR confirms the absence, accepts the overtime of E2 and refuses that of E3; then the sheet is confirmed.
async fn confirm_sheet(w: &World, entity: Uuid) {
    let owner = caller(&w.owner);
    let open = ItemFilter {
        state: Some(SheetItemState::Open),
        ..ItemFilter::default()
    };
    let page = PageRequest::new(Some(200), None).unwrap();
    let items = sheet::items(&w.time, &owner, entity, MONTH, &open, &page)
        .await
        .unwrap()
        .items;
    let decisions: Vec<SheetDecisionInput> = items
        .iter()
        .filter(|item| item.must_decide)
        .map(|item| {
            let overtime = item.item_type == SheetItemType::Overtime;
            let refused = overtime && item.employee.id == w.refused;
            let decision = match (overtime, refused) {
                (_, true) => SheetDecisionCode::Refused,
                (true, false) => SheetDecisionCode::Accepted,
                (false, false) => SheetDecisionCode::Confirmed,
            };
            SheetDecisionInput {
                employee_id: item.employee.id,
                work_date: item.work_date,
                decision,
                accepted_minutes: (overtime && !refused).then_some(120),
                reason: refused.then(|| REASON.to_owned()),
                facts_key: item.facts_key.clone(),
            }
        })
        .collect();
    if !decisions.is_empty() {
        let input = SheetDecisionsInput { decisions };
        let saved = sheet::decide(&w.time, &owner, &meta(), entity, MONTH, &input)
            .await
            .unwrap();
        assert_eq!(saved.refused, 0, "{saved:?}");
    }
    let read = sheet::sheet(&w.time, &owner, entity, MONTH).await.unwrap();
    let input = SheetConfirmInput {
        facts_key: read.facts_key.unwrap(),
        without_effect: false,
        left_out: false,
        reason: None,
    };
    sheet::confirm(&w.time, &owner, &meta(), entity, MONTH, &input)
        .await
        .unwrap();
}

async fn confirm(w: &World) {
    confirm_sheet(w, w.entity).await;
}

async fn run_of(w: &World, month: &str) -> Uuid {
    run_for(w, w.entity, month).await
}

async fn run_for(w: &World, legal_entity_id: Uuid, month: &str) -> Uuid {
    let input = PayrollRunInput {
        legal_entity_id,
        month: month.into(),
    };
    let run = create_run(&w.module, &caller(&w.hr), &meta(), &input)
        .await
        .unwrap();
    calculate(w, run.id).await;
    run.id
}

async fn calculate(w: &World, run: Uuid) {
    payroll::runs::calculate_run(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
}

async fn send(w: &World, run: Uuid) -> Result<PayrollRun, AppError> {
    payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run).await
}

async fn approve(w: &World, run: Uuid) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE payroll_runs SET status = 'APPROVED', approved_at = now() WHERE id = $1")
        .bind(run)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn approve_and_lock(w: &World, run: Uuid) -> Result<PayrollRun, AppError> {
    approve(w, run).await;
    payroll::runs::lock(&w.module, &caller(&w.hr), &meta(), run).await
}

async fn payslip(w: &World, run: Uuid, employee: Uuid) -> Payslip {
    payroll::payslips::get(&w.module, &caller(&w.hr), run, employee)
        .await
        .unwrap()
}

/// (minutes or days, halalas) of a line.
fn line(payslip: &Payslip, code: &str) -> Option<(Option<i64>, i64)> {
    let found = payslip.lines.iter().find(|line| line.code == code)?;
    Some((found.quantity, found.amount))
}

fn warns(payslip: &Payslip, code: &str) -> bool {
    payslip.warnings.iter().any(|warning| warning == code)
}

async fn block(w: &World, run: Uuid) -> RunAttendance {
    payroll::run_attendance::of_run(&w.module, &caller(&w.hr), run)
        .await
        .unwrap()
}

fn refusal(error: &AppError) -> Vec<(&str, &str)> {
    assert_eq!(error.code, ErrorCode::Conflict, "{error:?}");
    let details = error.details.iter();
    details
        .map(|detail| (detail.field.as_str(), detail.code.as_str()))
        .collect()
}

/// The sheet of the run is open. With it the mark of whom that is about, for whoever sends the run without them (T-0288 S2d).
fn not_confirmed(error: &AppError, why: &str) {
    let found = refusal(error);
    assert_eq!(
        found.first(),
        Some(&("run", "ATTENDANCE_NOT_CONFIRMED")),
        "{why}"
    );
    let about: Vec<&str> = found[1..]
        .iter()
        .map(|(field, _)| field.split_once(':').map_or(*field, |(name, _)| name))
        .collect();
    assert_eq!(about, ["unconfirmed_people", "unconfirmed_check"], "{why}");
}

fn by_hand(
    employee_id: Uuid,
    kind: EntryKind,
    amount: (Option<i32>, Option<i32>),
) -> RunEntryInput {
    RunEntryInput {
        employee_id,
        kind,
        code: None,
        name_ar: None,
        name_en: None,
        amount: None,
        overtime_minutes: amount.0,
        days: amount.1,
        note: Some("Synthetic note".to_owned()),
        idempotency_key: None,
        consent_on: None,
        reason: None,
        payment_way: None,
    }
}

/// The version of an entry nobody changed since it was added.
const FIRST: i32 = 1;

async fn add(w: &World, run: Uuid, input: &RunEntryInput) -> Uuid {
    payroll::runs::add_entry(&w.module, &caller(&w.hr), &meta(), run, input)
        .await
        .unwrap()
        .id
}

/// An approved leave of a seeded type, as the decision job writes it: a confirmed day becomes a difference in
/// the same transaction.
async fn approved_leave(w: &World, employee: Uuid, code: &str, start: NaiveDate, end: NaiveDate) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    leave_row(&mut tx, w, employee, code, (start, end)).await;
    judged_again(&mut tx, employee, (start, end)).await.unwrap();
    tx.commit().await.unwrap();
}

/// The approved leave alone: nobody judges its days.
async fn leave_row(
    tx: &mut db::TenantTx,
    w: &World,
    employee: Uuid,
    code: &str,
    (start, end): (NaiveDate, NaiveDate),
) {
    let stored = sqlx::query(
        "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
         days, pay_breakdown, status, decided_at) \
         SELECT $1, $2, id, code, $4, $5, $5 - $4 + 1, '[]', 'APPROVED', now() \
         FROM leave_types WHERE tenant_id = $1 AND code = $3 ORDER BY effective_from DESC LIMIT 1",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(code)
    .bind(start)
    .bind(end)
    .execute(&mut **tx)
    .await
    .unwrap();
    assert_eq!(stored.rows_affected(), 1);
}

/// The leave of these days changed: their sheet is told.
async fn judged_again(
    tx: &mut db::TenantTx,
    employee: Uuid,
    (from, to): (NaiveDate, NaiveDate),
) -> Result<(), AppError> {
    let days = FactDays {
        employee_id: employee,
        from,
        to,
    };
    sheet::fact_changed(
        (&leave::calendar::LeaveCalendar, &LockedMonths),
        tx,
        &[days],
        SheetDifferenceCause::Leave,
    )
    .await
}

/// HR takes an approved leave back, as `leave::cancel` writes it.
async fn taken_back(w: &World, employee: Uuid, start: NaiveDate, end: NaiveDate) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let stored = sqlx::query(
        "UPDATE leave_requests SET status = 'CANCELLED', cancelled_at = clock_timestamp(), \
         cancelled_by_membership_id = $4, cancel_reason = 'Synthetic reason' \
         WHERE tenant_id = $1 AND employee_id = $2 AND start_date = $3 AND status = 'APPROVED'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(start)
    .bind(w.hr.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(stored.rows_affected(), 1);
    let days = FactDays {
        employee_id: employee,
        from: start,
        to: end,
    };
    let calendar = leave::calendar::LeaveCalendar;
    sheet::fact_changed(
        (&calendar, &LockedMonths),
        &mut tx,
        &[days],
        SheetDifferenceCause::Leave,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// The waiting difference of `employee`, added to the next salary.
async fn add_difference(w: &World, employee: Uuid) -> SheetDifference {
    settle(w, employee, SheetDifferenceAction::Add).await
}

/// HR's answer on the waiting difference of `employee`.
async fn settle(w: &World, employee: Uuid, action: SheetDifferenceAction) -> SheetDifference {
    let owner = caller(&w.owner);
    let filter = DifferenceFilter {
        legal_entity_id: w.entity,
        status: SheetDifferenceStatus::Pending,
        month: None,
        added_to_month: None,
    };
    let page = PageRequest::new(None, None).unwrap();
    let waiting = sheet::differences(&w.time, &owner, &filter, &page)
        .await
        .unwrap()
        .items;
    let of_him: Vec<_> = waiting
        .iter()
        .filter(|difference| difference.employee.id == employee)
        .collect();
    assert_eq!(of_him.len(), 1, "{waiting:?}");
    let input = SheetDifferenceInput {
        action,
        accepted_minutes: None,
        reason: (action != SheetDifferenceAction::Add).then(|| REASON.to_owned()),
        facts_key: of_him[0].facts_key.clone(),
        salary_month: None,
    };
    sheet::decide_difference(&w.time, &owner, &meta(), of_him[0].id, &input)
        .await
        .unwrap()
}

async fn paid_november(w: &World) -> Uuid {
    let run = run_of(w, MONTH).await;
    send(w, run).await.unwrap();
    approve_and_lock(w, run).await.unwrap();
    run
}

/// T-0280: an open case costs nothing. Settled as not worked it costs the day where the company, or the pay group over it, takes
/// it; the month keeps what its sheet was confirmed with, and a punch that comes later gives the day back.
#[tokio::test]
async fn a_missing_punch_costs_the_day_only_when_it_was_settled_as_not_worked() {
    const PUNCH: &str = "MISSING_PUNCH";
    let w = world().await;
    let owner = caller(&w.owner);
    let choose = async |value: &str| {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        set(&mut tx, "payroll.missing_punch_deduction", value).await;
        tx.commit().await.unwrap();
    };
    choose("DAY_RATE").await;
    let run = run_of(&w, MONTH).await;
    let taken = async || {
        calculate(&w, run).await;
        line(&payslip(&w, run, w.absent).await, PUNCH)
    };
    assert_eq!(taken().await, None, "nobody settled it");

    let filter = ItemFilter {
        employee_id: Some(w.absent),
        item_type: Some(SheetItemType::MissingPunch),
        ..ItemFilter::default()
    };
    let page = PageRequest::new(None, None).unwrap();
    let items = sheet::items(&w.time, &owner, w.entity, MONTH, &filter, &page)
        .await
        .unwrap()
        .items;
    assert_eq!(items.len(), 1);
    let settle_it = async |reason: Option<&str>| {
        let input = SheetDecisionsInput {
            decisions: vec![SheetDecisionInput {
                employee_id: w.absent,
                work_date: items[0].work_date,
                decision: SheetDecisionCode::NotWorked,
                accepted_minutes: None,
                reason: reason.map(str::to_owned),
                facts_key: items[0].facts_key.clone(),
            }],
        };
        sheet::decide(&w.time, &owner, &meta(), w.entity, MONTH, &input).await
    };
    assert!(settle_it(None).await.is_err(), "a reason is required");
    settle_it(Some(REASON)).await.unwrap();
    assert_eq!(taken().await, Some((Some(1), 20_000)));
    // The pay group wins over the company, while the sheet is open as well.
    group_states(&w, run, PUNCH, Some(false)).await;
    assert_eq!(taken().await, None);
    group_states(&w, run, PUNCH, Some(true)).await;
    choose("NONE").await;
    assert_eq!(taken().await, Some((Some(1), 20_000)));
    confirm(&w).await;
    // The confirmed month keeps what both stated then.
    for enabled in [Some(false), None] {
        group_states(&w, run, PUNCH, enabled).await;
        assert_eq!(taken().await, Some((Some(1), 20_000)), "{enabled:?}");
    }
    send(&w, run).await.unwrap();
    approve_and_lock(&w, run).await.unwrap();

    // He was there until 17:00: the day is given back with the next salary.
    let input = PunchInput {
        employee_id: w.absent,
        punched_at: Timestamp::from_datetime(instant(9, 17, 0)),
        direction: PunchDirection::Out,
        note: None,
    };
    attendance::punches::create(&w.time, &owner, &meta(), &input)
        .await
        .unwrap();
    add_difference(&w, w.absent).await;
    let december = run_of(&w, "2026-12").await;
    let back = line(&payslip(&w, december, w.absent).await, DIFFERENCE);
    assert_eq!(back.map(|(_, amount)| amount), Some(20_000));
    w.db.drop_database().await;
}

/// What the pay group of `run` states about the item from now on.
async fn group_states(w: &World, run: Uuid, code: &str, enabled: Option<bool>) {
    let hr = caller(&w.hr);
    let group = payroll::runs::get(&w.module, &hr, run)
        .await
        .unwrap()
        .pay_group_id;
    let items = payroll::attendance_items::list(&w.module, &hr, Some(group))
        .await
        .unwrap()
        .items;
    let now = items.into_iter().find(|item| item.code == code).unwrap();
    assert!(now.has_effect, "{code}");
    let input = payroll::attendance_items::AttendanceItemInput {
        expected_version: now.version,
        enabled,
        base: None,
        formula: None,
        fixed: None,
        payment_way: None,
        default_payment_way: None,
        description: None,
    };
    payroll::attendance_items::set(&w.module, &hr, &meta(), code, Some(group), &input)
        .await
        .unwrap();
}

async fn company_takes_early_leave(w: &World, value: &str) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    set(&mut tx, "payroll.early_leave_deduction", value).await;
    tx.commit().await.unwrap();
}

/// E5 left at 16:00 on Tue 3; the punch of 17:00 comes later. How many differences wait then.
async fn he_left_at_five(w: &World) -> usize {
    let owner = caller(&w.owner);
    let input = PunchInput {
        employee_id: w.late,
        punched_at: Timestamp::from_datetime(instant(3, 17, 0)),
        direction: PunchDirection::Out,
        note: None,
    };
    attendance::punches::create(&w.time, &owner, &meta(), &input)
        .await
        .unwrap();
    let filter = DifferenceFilter {
        legal_entity_id: w.entity,
        status: SheetDifferenceStatus::Pending,
        month: None,
        added_to_month: None,
    };
    let page = PageRequest::new(None, None).unwrap();
    sheet::differences(&w.time, &owner, &filter, &page)
        .await
        .unwrap()
        .items
        .len()
}

/// The minutes of Tue 3 that the sheet says are deducted from E5: 40 late, 60 left early.
async fn deducted_on_the_sheet(w: &World) -> i64 {
    let filter = ItemFilter {
        employee_id: Some(w.late),
        item_type: Some(SheetItemType::Policy),
        ..ItemFilter::default()
    };
    let page = PageRequest::new(None, None).unwrap();
    let items = sheet::items(&w.time, &caller(&w.owner), w.entity, MONTH, &filter, &page)
        .await
        .unwrap()
        .items;
    assert_eq!(items.len(), 1);
    items[0].deducted_minutes
}

/// T-0280 S3i: the group takes minutes that the company does not take. The confirmed sheet knows it, so a punch corrected after the
/// lock opens a difference and he is paid back, although the group states something else by then.
#[tokio::test]
async fn minutes_only_his_group_takes_are_given_back_when_the_day_is_corrected() {
    const EARLY: &str = "EARLY_LEAVE";
    let w = world().await;
    company_takes_early_leave(&w, "NONE").await;
    let run = run_of(&w, MONTH).await;
    assert_eq!(deducted_on_the_sheet(&w).await, 40);
    let taken = async || {
        calculate(&w, run).await;
        line(&payslip(&w, run, w.late).await, EARLY)
    };
    assert_eq!(taken().await, None);
    group_states(&w, run, EARLY, Some(true)).await;
    assert_eq!(taken().await, Some((Some(60), 2_500)));
    assert_eq!(deducted_on_the_sheet(&w).await, 100);
    confirm(&w).await;
    group_states(&w, run, EARLY, Some(false)).await;
    assert_eq!(taken().await, Some((Some(60), 2_500)));
    assert_eq!(deducted_on_the_sheet(&w).await, 100);
    send(&w, run).await.unwrap();
    approve_and_lock(&w, run).await.unwrap();

    assert_eq!(he_left_at_five(&w).await, 1);
    add_difference(&w, w.late).await;
    let december = run_of(&w, "2026-12").await;
    let back = line(&payslip(&w, december, w.late).await, DIFFERENCE);
    assert_eq!(back.map(|(_, amount)| amount), Some(2_500));
    w.db.drop_database().await;
}

/// T-0280: 20.00 each time he leaves early, in place of what the hour is worth. The locked month keeps it: the corrected day gives back
/// what it took, although the group has gone back to the base by then.
#[tokio::test]
async fn a_fixed_amount_per_occurrence_is_taken_and_given_back() {
    use payroll::attendance_items::{self, AttendanceItemInput, FixedDeductionInput};
    use payroll::item_base::FixedUnit;
    const EARLY: &str = "EARLY_LEAVE";
    let w = world().await;
    let run = run_of(&w, MONTH).await;
    let hr = caller(&w.hr);
    let group = payroll::runs::get(&w.module, &hr, run)
        .await
        .unwrap()
        .pay_group_id;
    let state = async |code: &str, fixed: Option<Option<(i64, FixedUnit)>>| {
        let scope = Some(group);
        let list = attendance_items::list(&w.module, &hr, scope).await.unwrap();
        let now = list.items.into_iter().find(|item| item.code == code);
        let input = AttendanceItemInput {
            expected_version: now.unwrap().version,
            fixed: fixed.map(|fixed| {
                fixed.map(|(halalas, per)| FixedDeductionInput {
                    amount: Money::from_halalas(halalas),
                    per,
                })
            }),
            ..AttendanceItemInput::default()
        };
        attendance_items::set(&w.module, &hr, &meta(), code, scope, &input).await
    };
    let each_time = |halalas: i64| Some(Some((halalas, FixedUnit::Occurrence)));
    for (code, fixed, field, problem) in [
        (EARLY, each_time(0), "fixed.amount", "OUT_OF_RANGE"),
        (
            EARLY,
            Some(Some((1, FixedUnit::Day))),
            "fixed.per",
            "NOT_OFFERED",
        ),
        ("UNPAID_LEAVE", each_time(1), "fixed.per", "NOT_OFFERED"),
    ] {
        let error = state(code, fixed).await.unwrap_err();
        let detail = &error.details[0];
        assert_eq!(
            (detail.field.as_str(), detail.code.as_str()),
            (field, problem)
        );
    }
    let stated = state(EARLY, each_time(2_000)).await.unwrap();
    let fixed = stated.fixed.unwrap();
    assert_eq!(
        (fixed.amount.halalas(), fixed.per_en.as_str()),
        (2_000, "per occurrence")
    );
    assert!(stated.base.is_empty() && !stated.base_inherited && !stated.whole_formula);
    let unsaid = state(EARLY, None).await.unwrap_err();
    assert_eq!(unsaid.details[0].field, "fixed");
    assert_eq!(unsaid.details[0].code, "REQUIRED");

    confirm(&w).await;
    calculate(&w, run).await;
    let slip = payslip(&w, run, w.late).await;
    assert_eq!(line(&slip, EARLY), Some((Some(60), 2_000)));
    send(&w, run).await.unwrap();
    approve_and_lock(&w, run).await.unwrap();
    let back = state(EARLY, Some(None)).await.unwrap();
    assert!(back.fixed.is_none() && back.base_inherited);

    assert_eq!(he_left_at_five(&w).await, 1);
    add_difference(&w, w.late).await;
    let december = run_of(&w, "2026-12").await;
    let back = line(&payslip(&w, december, w.late).await, DIFFERENCE);
    assert_eq!(back.map(|(_, amount)| amount), Some(2_000));
    w.db.drop_database().await;
}

/// The opposite: the company takes them, his group does not. Nothing is taken, and nothing is given back later.
#[tokio::test]
async fn minutes_his_group_does_not_take_open_no_difference() {
    let w = world().await;
    let run = run_of(&w, MONTH).await;
    group_states(&w, run, "EARLY_LEAVE", Some(false)).await;
    confirm(&w).await;
    calculate(&w, run).await;
    let slip = payslip(&w, run, w.late).await;
    assert_eq!(line(&slip, "EARLY_LEAVE"), None);
    assert!(line(&slip, "LATE").is_some(), "the company's, as before");
    send(&w, run).await.unwrap();
    approve_and_lock(&w, run).await.unwrap();
    assert_eq!(he_left_at_five(&w).await, 0);
    w.db.drop_database().await;
}

/// The one confirmed sheet as the release before 0140 left it: it does not say what the pay groups stated.
async fn forget_switches(w: &World) {
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    sqlx::query("ALTER TABLE time_sheet_versions DISABLE TRIGGER USER")
        .execute(&mut *tx)
        .await
        .unwrap();
    let old = sqlx::query("UPDATE time_sheet_versions SET switches = NULL WHERE tenant_id = $1 AND switches IS NOT NULL")
        .bind(w.tenant.tenant_id.as_uuid())
        .execute(&mut *tx)
        .await
        .unwrap();
    assert_eq!(old.rows_affected(), 1);
    sqlx::query("ALTER TABLE time_sheet_versions ENABLE TRIGGER USER")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// The upgrade: a month confirmed before 0140 does not know the group. A calculated run and a locked one keep their pay, minutes
/// the group switches on are not taken, and those it switches off are not taken, as before.
#[tokio::test]
async fn a_month_confirmed_before_the_sheet_knew_groups_is_paid_as_before() {
    let w = world().await;
    company_takes_early_leave(&w, "NONE").await;
    let run = run_of(&w, MONTH).await;
    confirm(&w).await;
    calculate(&w, run).await;
    let before = payslip(&w, run, w.late).await;
    forget_switches(&w).await;

    calculate(&w, run).await;
    let now = payslip(&w, run, w.late).await;
    assert_eq!(now.lines, before.lines);
    group_states(&w, run, "EARLY_LEAVE", Some(true)).await;
    calculate(&w, run).await;
    assert_eq!(payslip(&w, run, w.late).await.lines, before.lines);
    group_states(&w, run, "LATE", Some(false)).await;
    calculate(&w, run).await;
    let paid = payslip(&w, run, w.late).await;
    assert_eq!(line(&paid, "LATE"), None);
    send(&w, run).await.unwrap();
    approve_and_lock(&w, run).await.unwrap();
    let locked = payslip(&w, run, w.late).await;
    assert_eq!((&locked.lines, &locked.facts), (&paid.lines, &paid.facts));
    group_states(&w, run, "LATE", Some(true)).await;
    assert_eq!(payslip(&w, run, w.late).await, locked);
    assert_eq!(he_left_at_five(&w).await, 0, "nobody took the hour");
    w.db.drop_database().await;
}

/// The release before 0140 sent a run that took a missing punch because the pay group states so; its sheet does not say it. Nobody
/// is paid another number than was approved: the lock refuses the run and it is calculated again (#1021).
#[tokio::test]
async fn a_sent_run_of_a_sheet_without_groups_is_refused_at_the_lock_when_its_pay_moved() {
    let w = world().await;
    let run = run_of(&w, MONTH).await;
    group_states(&w, run, "MISSING_PUNCH", Some(true)).await;
    not_worked(&w, w.absent).await;
    confirm(&w).await;
    calculate(&w, run).await;
    let sent = payslip(&w, run, w.absent).await;
    assert_eq!(line(&sent, "MISSING_PUNCH"), Some((Some(1), 20_000)));
    send(&w, run).await.unwrap();
    forget_switches(&w).await;
    let error = approve_and_lock(&w, run).await.unwrap_err();
    assert_eq!(refusal(&error)[0], ("run", "INPUTS_CHANGED"));
    assert_eq!(refusal(&error)[1].0, "employee:E1");
    let back = payroll::runs::get(&w.module, &caller(&w.hr), run)
        .await
        .unwrap();
    assert_eq!(back.status, RunStatus::Calculated);
    assert!(back.needs_recalculation);
    w.db.drop_database().await;
}

/// Spec ux/15 §19: the numbers of the sheet are the numbers of the payslips, and the run waits for it.
#[tokio::test]
async fn a_run_pays_what_the_confirmed_sheet_says() {
    let w = world().await;
    errand_is_approved(&w).await;
    // A trial with the open sheet: nobody decided the overtime yet.
    let run = run_of(&w, MONTH).await;
    let trial = payslip(&w, run, w.extra).await;
    assert!(warns(&trial, "ATTENDANCE_NOT_CONFIRMED"));
    assert!(warns(&trial, "ATTENDANCE_NOT_PRICED"));
    assert_eq!(line(&trial, "OVERTIME"), None);
    assert_eq!(block(&w, run).await.state, RunAttendanceState::Open);
    let error = send(&w, run).await.unwrap_err();
    not_confirmed(&error, "");

    confirm(&w).await;
    assert_eq!(block(&w, run).await.state, RunAttendanceState::Changed);
    let error = send(&w, run).await.unwrap_err();
    assert_eq!(refusal(&error), [("run", "ATTENDANCE_CHANGED")]);

    calculate(&w, run).await;
    let shown = block(&w, run).await;
    assert_eq!(shown.state, RunAttendanceState::Used);
    assert_eq!(shown.sheets[0].version_no, Some(1));
    let overtime = &shown.overtime;
    assert_eq!(overtime.len(), 1);
    assert_eq!(overtime[0].employee.id, w.extra);
    assert_eq!(
        (overtime[0].accepted_minutes, overtime[0].entered_minutes),
        (120, 0)
    );

    // One day of 200.00; the missing check-out costs nothing and stays a warning.
    let absent = payslip(&w, run, w.absent).await;
    assert_eq!(line(&absent, "ABSENCE"), Some((Some(1), 20_000)));
    assert_eq!(absent.warnings, ["ATTENDANCE_NOT_PRICED"]);
    // Two hours at 25.00 + half of 20.83, without an entry by hand.
    let extra = payslip(&w, run, w.extra).await;
    assert_eq!(line(&extra, "OVERTIME"), Some((Some(120), 7_083)));
    assert!(extra.warnings.is_empty());
    assert_eq!(
        line(&payslip(&w, run, w.refused).await, "OVERTIME"),
        None,
        "refused"
    );
    // T-0207: the approved hour is not deducted although the company deducts late minutes.
    let errand = payslip(&w, run, w.errand).await;
    assert_eq!(line(&errand, "LATE"), None);
    assert_eq!(errand.facts.late_minutes, 0);
    assert_eq!(errand.facts.attendance.unwrap().excused_minutes, 60);
    // 40 minutes and one hour at 25.00.
    let late = payslip(&w, run, w.late).await;
    assert_eq!(line(&late, "LATE"), Some((Some(40), 1_667)));
    assert_eq!(line(&late, "EARLY_LEAVE"), Some((Some(60), 2_500)));

    // The same hours typed as well: both are paid, and nobody sends that unnoticed.
    let typed = add(
        &w,
        run,
        &by_hand(w.extra, EntryKind::Overtime, (Some(120), None)),
    )
    .await;
    calculate(&w, run).await;
    let twice = payslip(&w, run, w.extra).await;
    assert_eq!(line(&twice, "OVERTIME"), Some((Some(240), 14_167)));
    assert!(warns(&twice, "OVERTIME_TWICE"));
    let error = send(&w, run).await.unwrap_err();
    assert_eq!(
        refusal(&error),
        [
            ("run", "MAY_PAY_TWICE"),
            (&*mark_of(&error).1, "REPEATS_CHECK"),
            ("employee:E2", "OVERTIME_TWICE")
        ]
    );
    payroll::runs::delete_entry(&w.module, &caller(&w.hr), &meta(), run, typed, FIRST)
        .await
        .unwrap();
    calculate(&w, run).await;

    // Reopened after the calculation: not sent, and not with the old numbers after it is confirmed again.
    let reopen = SheetReopenInput {
        reason: REASON.into(),
    };
    let owner = caller(&w.owner);
    sheet::reopen(&w.time, &owner, &meta(), w.entity, MONTH, &reopen)
        .await
        .unwrap();
    let error = send(&w, run).await.unwrap_err();
    // The run used the sheet, so nobody in it is without attendance.
    assert_eq!(refusal(&error), [("run", "ATTENDANCE_NOT_CONFIRMED")]);
    confirm(&w).await;
    let error = send(&w, run).await.unwrap_err();
    assert_eq!(refusal(&error), [("run", "ATTENDANCE_CHANGED")]);
    calculate(&w, run).await;
    assert_eq!(send(&w, run).await.unwrap().status, RunStatus::Reviewed);
    // Another choice of the company does not reach a run that was sent.
    source(&w, "LIVE").await;
    let locked = approve_and_lock(&w, run).await.unwrap();
    assert_eq!(locked.status, RunStatus::Locked);
    let shown = block(&w, run).await;
    assert_eq!(shown.state, RunAttendanceState::Used);
    assert_eq!(payslip(&w, run, w.extra).await.lines, extra.lines);
    w.db.drop_database().await;
}

/// The mark of the list in a refusal, and the detail that carries it.
fn mark_of(error: &AppError) -> (String, String) {
    let field = &error.details[1].field;
    let mark = field.strip_prefix("repeats_check:").unwrap();
    (mark.to_owned(), field.clone())
}

/// HR may insist: both payments are right. It counts for the people and amounts HR saw, not for what a colleague
/// calculated meanwhile (q529-3).
#[tokio::test]
async fn overtime_on_top_is_sent_only_on_purpose() {
    let w = world().await;
    confirm(&w).await;
    let run = run_of(&w, MONTH).await;
    add(
        &w,
        run,
        &by_hand(w.extra, EntryKind::Overtime, (Some(60), None)),
    )
    .await;
    calculate(&w, run).await;
    let (seen, _) = mark_of(&send(&w, run).await.unwrap_err());
    assert_eq!(block(&w, run).await.repeats_check, Some(seen.clone()));
    let hr = caller(&w.hr);
    let accept = async |mark: &str| {
        payroll::runs::review_with(
            &w.module,
            &hr,
            &meta(),
            run,
            payroll::runs::Accepts {
                repeats: Some(mark),
                unconfirmed: None,
            },
        )
        .await
    };

    // Meanwhile a colleague enters overtime for somebody else who has none on the sheet: the same list.
    let other = by_hand(w.late, EntryKind::Overtime, (Some(30), None));
    add(&w, run, &other).await;
    calculate(&w, run).await;
    assert_eq!(block(&w, run).await.repeats_check, Some(seen.clone()));
    // Then another hour for the same person: not what HR saw.
    let more = by_hand(w.extra, EntryKind::Overtime, (Some(60), None));
    add(&w, run, &more).await;
    calculate(&w, run).await;
    let error = accept(&seen).await.unwrap_err();
    let (mark, detail) = mark_of(&error);
    assert_ne!(mark, seen);
    assert_eq!(
        refusal(&error),
        [
            ("accept_repeats", "CHANGED"),
            (detail.as_str(), "REPEATS_CHECK"),
            ("employee:E2", "OVERTIME_TWICE")
        ]
    );
    assert_eq!(accept(&mark).await.unwrap().status, RunStatus::Reviewed);
    w.db.drop_database().await;
}

/// A leave that is approved after the confirmation does not take the day a second time.
#[tokio::test]
async fn a_leave_after_the_confirmation_takes_no_day_twice() {
    let w = world().await;
    confirm(&w).await;
    for employee in [w.absent, w.extra] {
        approved_leave(&w, employee, "unpaid", nov(8), nov(8)).await;
    }
    let run = run_of(&w, MONTH).await;
    let absent = payslip(&w, run, w.absent).await;
    assert_eq!(line(&absent, "ABSENCE"), Some((Some(1), 20_000)));
    assert_eq!(line(&absent, "UNPAID_LEAVE"), None);
    // The sheet has him at work that day: the change is a difference, not a deduction now.
    let present = payslip(&w, run, w.extra).await;
    assert_eq!(line(&present, "UNPAID_LEAVE"), None);
    assert!(absent.facts.sources.is_empty() && present.facts.sources.is_empty());
    w.db.drop_database().await;
}

/// Steps 9 and 10 of spec ux/15 §19: the paid month stays, the next salary has one line that names it.
#[tokio::test]
async fn a_later_correction_is_one_line_of_the_next_salary() {
    let w = world().await;
    confirm(&w).await;
    let november = run_of(&w, MONTH).await;
    send(&w, november).await.unwrap();
    approve_and_lock(&w, november).await.unwrap();
    let paid = payslip(&w, november, w.absent).await;

    // He was there: the punches of Sun 8 arrive in December.
    let owner = caller(&w.owner);
    for (hour, direction) in [(8, PunchDirection::In), (17, PunchDirection::Out)] {
        let input = PunchInput {
            employee_id: w.absent,
            punched_at: Timestamp::from_datetime(instant(8, hour, 0)),
            direction,
            note: None,
        };
        attendance::punches::create(&w.time, &owner, &meta(), &input)
            .await
            .unwrap();
    }
    let filter = DifferenceFilter {
        legal_entity_id: w.entity,
        status: SheetDifferenceStatus::Pending,
        month: None,
        added_to_month: None,
    };
    let page = PageRequest::new(None, None).unwrap();
    let waiting = sheet::differences(&w.time, &owner, &filter, &page)
        .await
        .unwrap()
        .items;
    assert_eq!(waiting.len(), 1);
    let december = run_of(&w, "2026-12").await;
    assert_eq!(
        line(&payslip(&w, december, w.absent).await, DIFFERENCE),
        None
    );

    let add_it = SheetDifferenceInput {
        action: SheetDifferenceAction::Add,
        accepted_minutes: None,
        reason: None,
        facts_key: waiting[0].facts_key.clone(),
        salary_month: None,
    };
    let settled = sheet::decide_difference(&w.time, &owner, &meta(), waiting[0].id, &add_it)
        .await
        .unwrap();
    assert_eq!(settled.added_to_month.as_deref(), Some("2026-12"));

    // Calculated as often as anybody likes, it is there once.
    calculate(&w, december).await;
    calculate(&w, december).await;
    let slip = payslip(&w, december, w.absent).await;
    let of_november: Vec<_> = slip
        .lines
        .iter()
        .filter(|line| line.code == DIFFERENCE)
        .collect();
    assert_eq!(of_november.len(), 1);
    assert_eq!(of_november[0].kind, LineKind::Earning);
    assert_eq!(of_november[0].amount, 20_000);
    assert_eq!(
        of_november[0].name_en.as_deref(),
        Some("Attendance difference, November 2026")
    );
    let gosi = |slip: &Payslip| line(slip, "GOSI_EMPLOYEE").map(|(_, amount)| amount);
    assert_eq!(gosi(&slip), gosi(&paid), "no social insurance on it");
    let shown = block(&w, december).await.differences;
    assert_eq!(shown.len(), 1);
    assert_eq!((shown[0].month.as_str(), shown[0].amount), (MONTH, 20_000));

    // A day added by hand for the same thing is noticed.
    let typed = add(
        &w,
        december,
        &by_hand(w.absent, EntryKind::Addition, (None, Some(1))),
    )
    .await;
    calculate(&w, december).await;
    assert!(warns(
        &payslip(&w, december, w.absent).await,
        "ADDED_DAYS_MAY_REPEAT"
    ));
    payroll::runs::delete_entry(&w.module, &caller(&w.hr), &meta(), december, typed, FIRST)
        .await
        .unwrap();

    // December is paid from live attendance here, so it is sent without a sheet.
    source(&w, "LIVE").await;
    calculate(&w, december).await;
    assert!(warns(
        &payslip(&w, december, w.absent).await,
        "ATTENDANCE_SOURCE_CHANGED"
    ));
    send(&w, december).await.unwrap();
    approve_and_lock(&w, december).await.unwrap();
    let mut tx = w.db.migrator().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(w.tenant.tenant_id.as_uuid().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let told: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE tenant_id = $1 AND kind = 'ATTENDANCE_DIFFERENCE_ADDED' \
         AND params->>'state' IS NULL",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(told, 1);
    tx.rollback().await.unwrap();

    // Not again in January, and the locked November never moved.
    w.clock
        .set(Utc.with_ymd_and_hms(2027, 2, 2, 9, 0, 0).unwrap());
    let january = run_of(&w, "2027-01").await;
    let slip = payslip(&w, january, w.absent).await;
    assert_eq!(line(&slip, DIFFERENCE), None);
    assert_eq!(payslip(&w, november, w.absent).await, paid);
    w.db.drop_database().await;
}

/// The upgrade: a run that the release before sent is locked with the pay the approver saw, although the
/// company now waits for confirmed sheets and an approved short absence is no longer deducted.
#[tokio::test]
async fn a_run_sent_by_the_release_before_keeps_its_pay() {
    let w = world().await;
    source(&w, "LIVE").await;
    let run = run_of(&w, MONTH).await;
    // As that release stored it: no record of where attendance came from.
    let mut tx = w.db.migrator().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(w.tenant.tenant_id.as_uuid().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE payroll_payslips SET facts = facts - 'attendance' WHERE run_id = $1")
        .bind(run)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let before = payslip(&w, run, w.errand).await;
    assert_eq!(line(&before, "LATE"), Some((Some(60), 2_500)));
    assert_eq!(before.facts.attendance, None);
    send(&w, run).await.unwrap();

    errand_is_approved(&w).await;
    source(&w, "CONFIRMED_SHEET").await;
    let locked = approve_and_lock(&w, run).await.unwrap();
    assert_eq!(locked.status, RunStatus::Locked);
    let mut after = payslip(&w, run, w.errand).await;
    // The lock adds one thing beside the payslip: the salary is now due (T-0150).
    assert!(after.payment.take().is_some());
    assert_eq!(after, before);
    assert_eq!(block(&w, run).await.state, RunAttendanceState::Live);
    w.db.drop_database().await;
}

/// LIVE pays as before, but the hours of an approved short absence are not deducted there either.
#[tokio::test]
async fn live_attendance_deducts_no_approved_short_absence() {
    let w = world().await;
    source(&w, "LIVE").await;
    let run = run_of(&w, MONTH).await;
    let before = payslip(&w, run, w.errand).await;
    assert_eq!(line(&before, "LATE"), Some((Some(60), 2_500)));
    // Never deducted from live attendance, whatever is chosen for the sheet.
    let late = payslip(&w, run, w.late).await;
    assert_eq!(line(&late, "LATE"), Some((Some(40), 1_667)));
    assert_eq!(line(&late, "EARLY_LEAVE"), None);
    assert!(warns(&late, "ATTENDANCE_NOT_PRICED"));

    errand_is_approved(&w).await;
    let error = send(&w, run).await.unwrap_err();
    assert_eq!(
        refusal(&error),
        [
            ("run", "INPUTS_CHANGED"),
            ("employee:E4", "ATTENDANCE_CHANGED")
        ]
    );
    calculate(&w, run).await;
    assert_eq!(line(&payslip(&w, run, w.errand).await, "LATE"), None);
    send(&w, run).await.unwrap();

    // NONE: attendance changes nothing at all.
    source(&w, "NONE").await;
    let december = run_of(&w, "2026-12").await;
    assert_eq!(block(&w, december).await.state, RunAttendanceState::None);
    w.db.drop_database().await;
}

/// A change against the employee: he was paid a day that turned out to be an unpaid leave. HR adds it, and the
/// next salary takes exactly one day.
#[tokio::test]
async fn a_difference_against_the_employee_takes_one_day_once() {
    let w = world().await;
    confirm(&w).await;
    let november = paid_november(&w).await;
    let paid = payslip(&w, november, w.refused).await;
    approved_leave(&w, w.refused, "unpaid", nov(8), nov(8)).await;
    assert!(add_difference(&w, w.refused).await.against_employee);

    let december = run_of(&w, "2026-12").await;
    // T-0229: without his written consent nothing is taken, and everybody sees that it waits.
    let before = payslip(&w, december, w.refused).await;
    assert_eq!(line(&before, DIFFERENCE), None);
    assert!(warns(&before, "ATTENDANCE_DIFFERENCE_NEEDS_CONSENT"));
    assert_eq!(
        waits(&before),
        [(DIFFERENCE, 20_000, CarryReason::ConsentMissing)]
    );
    let shown = block(&w, december).await;
    assert!(shown.differences.is_empty());
    let waiting = &shown.waiting_differences[0];
    assert_eq!(waiting.amount, -20_000);
    assert_eq!(waiting.reason, CarryReason::ConsentMissing);
    // The consent is for the amount he read, and it is not from tomorrow.
    let error = consent(&w, december, w.refused, -19_999).await.unwrap_err();
    assert_eq!(refusal(&error), [("amount", "CHANGED")]);
    let run = consent(&w, december, w.refused, -20_000).await.unwrap();
    assert!(run.needs_recalculation);
    // Deleting the run and making it again loses neither the difference nor the consent.
    payroll::run_delete::delete(&w.module, &caller(&w.hr), &meta(), december)
        .await
        .unwrap();
    let december = run_of(&w, "2026-12").await;

    let slip = payslip(&w, december, w.refused).await;
    assert!(waits(&slip).is_empty());
    assert!(!warns(&slip, "ATTENDANCE_DIFFERENCE_NEEDS_CONSENT"));
    assert!(
        block(&w, december).await.differences[0]
            .consent_on
            .is_some()
    );
    let found = slip.lines.iter().find(|line| line.code == DIFFERENCE);
    let found = found.unwrap();
    assert_eq!((found.kind, found.amount), (LineKind::Deduction, 20_000));
    // The colleague with the same wage and no difference gets exactly that day more.
    let colleague = payslip(&w, december, w.extra).await;
    assert_eq!(line(&colleague, DIFFERENCE), None);
    assert_eq!(
        colleague.net_amount.halalas() - slip.net_amount.halalas(),
        20_000
    );
    assert_eq!(colleague.gross_amount, slip.gross_amount);
    assert!(!warns(&slip, "DEDUCTED_DAYS_MAY_REPEAT"));
    // HR takes the same day off by hand as well: it is noticed.
    let by_hand = by_hand(w.refused, EntryKind::Deduction, (None, Some(1)));
    add(&w, december, &by_hand).await;
    calculate(&w, december).await;
    assert!(warns(
        &payslip(&w, december, w.refused).await,
        "DEDUCTED_DAYS_MAY_REPEAT"
    ));
    // It does not fit beside what HR typed: it waits whole, and nothing is cut.
    let limit = slip.facts.deduction_limit.unwrap();
    let room = limit.half - limit.statutory;
    let mut typed = by_hand.clone();
    typed.days = None;
    typed.amount = Some(Money::from_halalas(room - 20_000 - 19_999));
    add(&w, december, &typed).await;
    calculate(&w, december).await;
    let full = payslip(&w, december, w.refused).await;
    assert_eq!(line(&full, DIFFERENCE), None);
    assert_eq!(
        waits(&full),
        [(DIFFERENCE, 20_000, CarryReason::Art93HalfWageCap)]
    );
    assert!(warns(&full, "DEDUCTIONS_OVER_HALF_WAGE"));
    assert!(!warns(&full, "MANUAL_DEDUCTIONS_OVER_HALF_WAGE"));
    assert_eq!(payslip(&w, november, w.refused).await, paid);
    w.db.drop_database().await;
}

/// The differences and parts this payslip does not take.
fn waits(payslip: &Payslip) -> Vec<(&str, i64, CarryReason)> {
    let carried = payslip.facts.carried_forward.iter();
    carried
        .map(|line| (line.code.as_str(), line.amount, line.reason))
        .collect()
}

/// HR records that `employee` agreed on paper to give back `amount` (below zero) of November.
async fn consent(
    w: &World,
    run: Uuid,
    employee_id: Uuid,
    amount: i64,
) -> Result<PayrollRun, AppError> {
    // The owner: HR is one of the employees.
    consent_by(w, &w.owner, run, employee_id, amount).await
}

async fn consent_by(
    w: &World,
    who: &Principal,
    run: Uuid,
    employee_id: Uuid,
    amount: i64,
) -> Result<PayrollRun, AppError> {
    let input = payroll::deduction_limit::PayrollDifferenceConsentInput {
        employee_id,
        month: MONTH.into(),
        amount: Money::from_halalas(amount),
        consent_on: Some(CivilDate::from_ymd(2026, 12, 1).unwrap()),
    };
    payroll::deduction_limit::record_consent(&w.module, &caller(who), &meta(), run, &input).await
}

/// Whoever recorded the consent that lets a run take a difference prepared that run.
#[tokio::test]
async fn whoever_recorded_a_consent_never_approves_the_run_in_a_place() {
    let w = world().await;
    confirm(&w).await;
    paid_november(&w).await;
    approved_leave(&w, w.refused, "unpaid", nov(8), nov(8)).await;
    add_difference(&w, w.refused).await;
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let admin = async || member_with_role(migrator, app, w.tenant, DefaultRole::HrAdmin).await;
    let (recorder, other) = (admin().await, admin().await);
    // December is paid from live attendance here, so it is sent without a sheet.
    source(&w, "LIVE").await;
    let december = run_of(&w, "2026-12").await;
    consent_by(&w, &recorder, december, w.refused, -20_000)
        .await
        .unwrap();
    calculate(&w, december).await;
    let sent = send(&w, december).await.unwrap();
    let id = sent.approval_request_id.unwrap();
    let engine = w
        .module
        .attendance
        .approvals
        .clone()
        .with_stand_in_guard(Arc::new(payroll::stand_in::PreparersGuard));
    let seen = approvals::requests::get(&engine, &caller(&other), id)
        .await
        .unwrap();
    let decision = DecideForInput {
        decision: Decision::Approve,
        activation: seen.request.activation,
        reason: "Synthetic: the owner is travelling".into(),
    };
    let refused = decide_for(&engine, &caller(&recorder), &meta(), id, &decision)
        .await
        .unwrap_err();
    assert_eq!(refused.details[0].code, "PREPARED_THE_RUN");
    decide_for(&engine, &caller(&other), &meta(), id, &decision)
        .await
        .unwrap();
    w.db.drop_database().await;
}

/// The confirmed absence turns out to be a sick day at 75 %: this run keeps the absence and takes nothing for
/// the leave, the next one gives the three quarters back.
#[tokio::test]
async fn sick_leave_after_the_confirmation_gives_back_what_the_day_is_worth() {
    let w = world().await;
    // Thirty sick days at full pay came before.
    let may = |day| NaiveDate::from_ymd_opt(2026, 5, day).unwrap();
    approved_leave(&w, w.absent, "sick", may(1), may(30)).await;
    confirm(&w).await;
    approved_leave(&w, w.absent, "sick", nov(8), nov(8)).await;
    let november = paid_november(&w).await;
    let slip = payslip(&w, november, w.absent).await;
    assert_eq!(line(&slip, "ABSENCE"), Some((Some(1), 20_000)));
    assert_eq!(line(&slip, "SICK_LEAVE_REDUCED"), None);

    assert!(!add_difference(&w, w.absent).await.against_employee);
    let december = run_of(&w, "2026-12").await;
    let slip = payslip(&w, december, w.absent).await;
    assert_eq!(line(&slip, DIFFERENCE), Some((None, 15_000)));
    w.db.drop_database().await;
}

/// q525-1: a sick day at 75 % on the confirmed sheet is taken back. This run still takes the quarter, as the
/// sheet has it, and only a difference HR settles changes the pay: left alone, nobody is paid too much.
#[tokio::test]
async fn sick_leave_taken_back_changes_pay_only_with_its_difference() {
    let w = world().await;
    let may = |day| NaiveDate::from_ymd_opt(2026, 5, day).unwrap();
    for employee in [w.extra, w.refused, w.absent] {
        approved_leave(&w, employee, "sick", may(1), may(30)).await;
        approved_leave(&w, employee, "sick", nov(8), nov(8)).await;
    }
    confirm(&w).await;
    // The leave of May goes first for one of them: the rate stays the one of the confirmation.
    taken_back(&w, w.refused, may(1), may(30)).await;
    for employee in [w.extra, w.refused, w.absent] {
        taken_back(&w, employee, nov(8), nov(8)).await;
    }
    let november = paid_november(&w).await;
    for employee in [w.extra, w.refused, w.absent] {
        let slip = payslip(&w, november, employee).await;
        let quarter = line(&slip, "SICK_LEAVE_REDUCED");
        assert_eq!(quarter, Some((Some(1), 5_000)), "{}", slip.employee_code);
        // T-0278: the leave that the sheet has, although it was taken back; not the one of May.
        let sources = &slip.facts.sources;
        assert_eq!(sources.len(), 1, "{}", slip.employee_code);
        assert_eq!(
            (sources[0].code.as_str(), sources[0].amount),
            ("SICK_LEAVE_REDUCED", Some(5_000))
        );
    }

    // He was at work that day. Left alone: he keeps what the sheet said and gets nothing more.
    let left = settle(&w, w.extra, SheetDifferenceAction::Ignore).await;
    assert!(!left.against_employee);
    // At work too, and settled: the quarter comes back.
    add_difference(&w, w.refused).await;
    // He never came: the three quarters he was paid are taken, only because HR says so.
    assert!(add_difference(&w, w.absent).await.against_employee);
    let december = run_of(&w, "2026-12").await;
    consent(&w, december, w.absent, -15_000).await.unwrap();
    calculate(&w, december).await;
    let difference = async |employee: Uuid| {
        let slip = payslip(&w, december, employee).await;
        let found = slip.lines.iter().find(|line| line.code == DIFFERENCE);
        found.map(|line| (line.kind, line.amount))
    };
    assert_eq!(difference(w.extra).await, None);
    assert_eq!(
        difference(w.refused).await,
        Some((LineKind::Earning, 5_000))
    );
    assert_eq!(
        difference(w.absent).await,
        Some((LineKind::Deduction, 15_000))
    );
    w.db.drop_database().await;
}

/// He moved to another legal entity on Mon 16: the run of the new one pays his month from both sheets, and
/// waits for both.
#[tokio::test]
async fn who_moved_in_the_month_is_paid_from_both_sheets() {
    let w = world().await;
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let new_entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة أخرى', 'Other') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    // Absent once in each of them; 40 minutes late in the second.
    let eight_forty = Some((8, 40));
    let odd = [
        (9, None, None),
        (24, None, None),
        (25, eight_forty, Some((17, 0))),
    ];
    let mover = employee(&mut tx, w.entity, "E6", &odd).await;
    // As `people::employees::update` writes a move.
    sqlx::query(
        "INSERT INTO employment_events (tenant_id, employee_id, event_type, effective_date, changes) \
         VALUES ($1, $2, 'TRANSFER', $5, jsonb_build_array(jsonb_build_object('field', 'legal_entity_id', \
         'before', $3::uuid, 'after', $4::uuid)))",
    )
    .bind(t)
    .bind(mover)
    .bind(w.entity)
    .bind(new_entity)
    .bind(nov(16))
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE employees SET legal_entity_id = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(t)
        .bind(mover)
        .bind(new_entity)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    confirm_sheet(&w, new_entity).await;
    let run = run_for(&w, new_entity, MONTH).await;
    assert_eq!(block(&w, run).await.state, RunAttendanceState::Open);
    let error = send(&w, run).await.unwrap_err();
    not_confirmed(&error, "");

    confirm(&w).await;
    calculate(&w, run).await;
    let shown = block(&w, run).await;
    assert_eq!(shown.state, RunAttendanceState::Used);
    assert_eq!(shown.sheets.len(), 2);
    let slip = payslip(&w, run, mover).await;
    assert_eq!(line(&slip, "ABSENCE"), Some((Some(2), 40_000)));
    assert_eq!(line(&slip, "LATE"), Some((Some(40), 1_667)));
    assert_eq!(slip.facts.attendance.unwrap().sheets.len(), 2);
    // The old legal entity does not pay him.
    let old = run_of(&w, MONTH).await;
    let page = PageRequest::new(None, None).unwrap();
    let slips = payroll::payslips::list(&w.module, &caller(&w.hr), old, &page)
        .await
        .unwrap();
    assert!(slips.items.iter().all(|slip| slip.employee_id != mover));

    // The old sheet is opened again while the run of the new one waits for its approval: it is not locked.
    send(&w, run).await.unwrap();
    let reopen = SheetReopenInput {
        reason: REASON.into(),
    };
    sheet::reopen(
        &w.time,
        &caller(&w.owner),
        &meta(),
        w.entity,
        MONTH,
        &reopen,
    )
    .await
    .unwrap();
    let error = approve_and_lock(&w, run).await.unwrap_err();
    assert_eq!(refusal(&error), [("run", "ATTENDANCE_CHANGED")]);
    let back = payroll::runs::get(&w.module, &caller(&w.hr), run)
        .await
        .unwrap();
    assert_eq!(back.status, RunStatus::Calculated);
    assert!(back.needs_recalculation);
    w.db.drop_database().await;
}

/// An hours-per-week pattern of 40 hours, Sunday to Thursday.
async fn weekly_hours(w: &World) -> Uuid {
    attendance::patterns::create(
        &w.time,
        &caller(&w.owner),
        &meta(),
        &WorkPatternInput {
            name_ar: "ساعات أسبوعية".into(),
            name_en: "Weekly hours".into(),
            kind: PatternKind::Open,
            color: None,
            note: None,
            work_days: Some(vec![7, 1, 2, 3, 4]),
            periods: None,
            ramadan_periods: None,
            late_grace_minutes: None,
            early_leave_grace_minutes: None,
            late_counts_from: None,
            check_in_opens_before: None,
            check_in_closes_after: None,
            check_out_closes_after: None,
            check_out_opens_before: None,
            flexible_start_minutes: None,
            missing_out_rule: None,
            open_mode: Some(OpenMode::Weekly),
            open_required_minutes: Some(2_400),
            open_earliest: None,
            open_latest: None,
            ot_mode: Some(OvertimeMode::None),
            ot_min_minutes: None,
            ot_needs_assignment: None,
            daily_cap_minutes: None,
            is_default: None,
            apply_from: None,
        },
    )
    .await
    .unwrap()
    .id
}

async fn works_by(tx: &mut db::TenantTx, employee: Uuid, pattern: Uuid) {
    sqlx::query(
        "INSERT INTO time_shift_assignments (tenant_id, shift_id, employee_id, effective_from) \
         VALUES ($1, $2, $3, DATE '2026-01-01')",
    )
    .bind(*tx.tenant().tenant_id.as_uuid())
    .bind(pattern)
    .bind(employee)
    .execute(&mut **tx)
    .await
    .unwrap();
}

/// Short hours of an hours-per-week pattern cost money only in a week that was his to work in full: not with a
/// leave in it, and not in the week he joined.
#[tokio::test]
async fn a_week_with_leave_or_before_he_joined_is_never_short() {
    let w = world().await;
    let weekly = weekly_hours(&w).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    set(&mut tx, "payroll.short_hours_deduction", "MINUTE_RATE").await;
    // 9 hours a day: without one day a week has 36 of its 40 hours.
    let odd = [(5, None, None), (12, None, None)];
    let on_leave = employee(&mut tx, w.entity, "E6", &odd).await;
    let joined = employee(&mut tx, w.entity, "E7", &[]).await;
    let exempt_in_part = employee(&mut tx, w.entity, "E8", &odd).await;
    for id in [on_leave, joined, exempt_in_part] {
        works_by(&mut tx, id, weekly).await;
    }
    // A Wednesday: two days of that week were his.
    sqlx::query("UPDATE employees SET hire_date = DATE '2026-11-18' WHERE id = $1")
        .bind(joined)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    approved_leave(&w, on_leave, "annual", nov(5), nov(5)).await;
    // T-0284: exempt from Wednesday of the second week on. Its minutes belong to all of its days, so they are not taken.
    exempt(&w, exempt_in_part, false, (11, 30)).await.unwrap();

    confirm(&w).await;
    let run = run_of(&w, MONTH).await;
    // Only the second week: 4 hours at 25.00.
    let slip = payslip(&w, run, on_leave).await;
    assert_eq!(line(&slip, "SHORT_HOURS"), Some((Some(240), 10_000)));
    assert_eq!(line(&slip, "ABSENCE"), None);
    let slip = payslip(&w, run, joined).await;
    assert_eq!(line(&slip, "SHORT_HOURS"), None);
    // The first week only, which was not exempt.
    let slip = payslip(&w, run, exempt_in_part).await;
    assert_eq!(line(&slip, "SHORT_HOURS"), Some((Some(240), 10_000)));
    w.db.drop_database().await;
}

// --- T-0284: exempt from attendance deductions alone ---------------------------------------------------

/// Exempts `employee` on these days of November: from punching (`punch`), else from attendance deductions alone.
async fn exempt(
    w: &World,
    employee: Uuid,
    punch: bool,
    (first, last): (u32, u32),
) -> Result<EmployeeRule, AppError> {
    let input = EmployeeRuleInput {
        employee_id: employee,
        punch_exempt: punch,
        deduction_exempt: !punch,
        ramadan_reduced: false,
        effective_from: CivilDate::from_naive(nov(first)),
        effective_to: Some(CivilDate::from_naive(nov(last))),
        reason_code: RuleReason::Field,
        reason_text: None,
    };
    attendance::rules::create(&w.time, &caller(&w.owner), &meta(), &input).await
}

/// 40 minutes late and an hour early out on Tue 3, absent on Sun 8, no check-out on Mon 9, two hours after the shift on Thu 12.
const EVERYTHING: [Odd; 4] = [
    (3, Some((8, 40)), Some((16, 0))),
    (8, None, None),
    (9, Some((8, 0)), None),
    (12, Some((8, 0)), Some((19, 0))),
];

/// What attendance moved on a payslip, by the code of the line.
fn moved(slip: &Payslip) -> Vec<(&str, i64)> {
    let mut lines: Vec<(&str, i64)> = [
        "ABSENCE",
        "EARLY_LEAVE",
        "LATE",
        "MISSING_PUNCH",
        "OVERTIME",
        "SHORT_HOURS",
    ]
    .into_iter()
    .filter_map(|code| Some((code, line(slip, code)?.1)))
    .collect();
    lines.sort_unstable();
    lines
}

/// The one missing punch of `employee` is settled: he did not work that day.
async fn not_worked(w: &World, employee: Uuid) {
    let owner = caller(&w.owner);
    let filter = ItemFilter {
        employee_id: Some(employee),
        item_type: Some(SheetItemType::MissingPunch),
        ..ItemFilter::default()
    };
    let page = PageRequest::new(None, None).unwrap();
    let items = sheet::items(&w.time, &owner, w.entity, MONTH, &filter, &page)
        .await
        .unwrap()
        .items;
    assert_eq!(items.len(), 1);
    let input = SheetDecisionsInput {
        decisions: vec![SheetDecisionInput {
            employee_id: employee,
            work_date: items[0].work_date,
            decision: SheetDecisionCode::NotWorked,
            accepted_minutes: None,
            reason: Some(REASON.to_owned()),
            facts_key: items[0].facts_key.clone(),
        }],
    };
    sheet::decide(&w.time, &owner, &meta(), w.entity, MONTH, &input)
        .await
        .unwrap();
}

#[tokio::test]
async fn an_exempt_day_keeps_its_result_and_costs_nothing() {
    let w = world().await;
    let owner = caller(&w.owner);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    set(&mut tx, "payroll.missing_punch_deduction", "DAY_RATE").await;
    let he = employee(&mut tx, w.entity, "E6", &EVERYTHING).await;
    tx.commit().await.unwrap();
    not_worked(&w, he).await;
    confirm(&w).await;
    let run = run_of(&w, MONTH).await;
    let read = async || payroll::runs::get(&w.module, &owner, run).await.unwrap();
    let reopen = async || {
        let input = SheetReopenInput {
            reason: REASON.into(),
        };
        sheet::reopen(&w.time, &owner, &meta(), w.entity, MONTH, &input)
            .await
            .unwrap();
    };
    let paid = async || {
        confirm(&w).await;
        calculate(&w, run).await;
        payslip(&w, run, he).await
    };
    let take_back = async |rule: EmployeeRule| {
        reopen().await;
        attendance::rules::delete(&w.time, &owner, &meta(), rule.id)
            .await
            .unwrap();
    };

    // Not exempt: all five.
    let all = payslip(&w, run, he).await;
    let everything = [
        ("ABSENCE", 20_000),
        ("EARLY_LEAVE", 2_500),
        ("LATE", 1_667),
        ("MISSING_PUNCH", 20_000),
        ("OVERTIME", 7_083),
    ];
    assert_eq!(moved(&all), everything);
    assert_eq!(all.facts.attendance.as_ref().unwrap().exempt, None);

    // A confirmed month keeps what it had.
    let error = exempt(&w, he, false, (1, 30)).await.unwrap_err();
    assert_eq!(refusal(&error), [("from", "SHEET_CONFIRMED")]);
    assert!(!read().await.needs_recalculation);
    reopen().await;
    let rule = exempt(&w, he, false, (1, 30)).await.unwrap();
    assert!(read().await.needs_recalculation, "it was calculated before");

    // The sheet asks nobody about the absence and says why.
    let page = PageRequest::new(None, None).unwrap();
    let absence = ItemFilter {
        employee_id: Some(he),
        item_type: Some(SheetItemType::Absence),
        state: Some(SheetItemState::Decided),
        ..ItemFilter::default()
    };
    let items = sheet::items(&w.time, &owner, w.entity, MONTH, &absence, &page)
        .await
        .unwrap()
        .items;
    assert!(items[0].deduction_exempt && !items[0].must_decide);

    // Exempt: only the overtime, as somebody who had nothing but the overtime.
    let only_overtime = paid().await;
    assert_eq!(moved(&only_overtime), [("OVERTIME", 7_083)]);
    let extra = payslip(&w, run, w.extra).await;
    assert_eq!(only_overtime.net_amount, extra.net_amount);
    assert!(only_overtime.warnings.is_empty());
    let facts = &only_overtime.facts;
    assert_eq!((facts.absent_days, facts.late_minutes), (0, 0));
    let found = facts.attendance.as_ref().unwrap().exempt.unwrap();
    assert_eq!((found.days, found.absent_x100), (3, 100));
    assert_eq!((found.late_minutes, found.early_leave_minutes), (40, 60));
    assert_eq!(found.missing_punch_days, 1);

    // Exempt from punching, as before: no overtime either.
    take_back(rule).await;
    let rule = exempt(&w, he, true, (1, 30)).await.unwrap();
    let nothing = paid().await;
    assert_eq!(moved(&nothing), []);
    assert_eq!(nothing.facts.attendance.as_ref().unwrap().exempt, None);

    // Until Sun 8: the missing check-out of Mon 9 is taken again. From Mon 9 on: what was before it is.
    take_back(rule).await;
    let rule = exempt(&w, he, false, (1, 8)).await.unwrap();
    let slip = paid().await;
    assert_eq!(
        moved(&slip),
        [("MISSING_PUNCH", 20_000), ("OVERTIME", 7_083)]
    );
    take_back(rule).await;
    let rule = exempt(&w, he, false, (9, 30)).await.unwrap();
    let slip = paid().await;
    let before = [
        ("ABSENCE", 20_000),
        ("EARLY_LEAVE", 2_500),
        ("LATE", 1_667),
        ("OVERTIME", 7_083),
    ];
    assert_eq!(moved(&slip), before);
    take_back(rule).await;
    assert_eq!(moved(&paid().await), everything);
    w.db.drop_database().await;
}

/// The same days without a sheet, and a leave without pay, which is no deduction of attendance.
#[tokio::test]
async fn live_attendance_of_an_exempt_employee_costs_nothing() {
    let w = world().await;
    source(&w, "LIVE").await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let he = employee(&mut tx, w.entity, "E6", &EVERYTHING).await;
    tx.commit().await.unwrap();
    let run = run_of(&w, MONTH).await;
    let before = payslip(&w, run, he).await;
    assert_eq!(moved(&before), [("ABSENCE", 20_000), ("LATE", 1_667)]);
    let rule = exempt(&w, he, false, (1, 30)).await.unwrap();
    let marked = payroll::runs::get(&w.module, &caller(&w.owner), run)
        .await
        .unwrap();
    assert!(marked.needs_recalculation);
    calculate(&w, run).await;
    let slip = payslip(&w, run, he).await;
    assert_eq!(moved(&slip), []);
    let attendance = slip.facts.attendance.as_ref().unwrap();
    let found = attendance.exempt.unwrap();
    assert_eq!((found.absent_x100, found.late_minutes), (100, 40));
    assert_eq!(found.missing_punch_days, 1);
    // Entered by hand here, exempt or not.
    assert_eq!(attendance.overtime_waiting_minutes, 120);

    // Ending it marks the run again; the days before the end stay exempt.
    let until = EmployeeRuleDetails {
        punch_exempt: false,
        deduction_exempt: Some(true),
        ramadan_reduced: false,
        effective_from: rule.effective_from,
        effective_to: Some(CivilDate::from_naive(nov(5))),
        reason_code: RuleReason::Field,
        reason_text: None,
    };
    attendance::rules::update(&w.time, &caller(&w.owner), &meta(), rule.id, &until)
        .await
        .unwrap();
    approved_leave(&w, he, "unpaid", nov(3), nov(3)).await;
    calculate(&w, run).await;
    let slip = payslip(&w, run, he).await;
    assert_eq!(moved(&slip), [("ABSENCE", 20_000)]);
    assert_eq!(line(&slip, "UNPAID_LEAVE"), Some((Some(1), 20_000)));
    w.db.drop_database().await;
}

/// T-0270: a business trip of `employee` on these days of November that waits for its approval.
async fn trip_waits(w: &World, employee: Uuid, (first, last): (u32, u32)) -> Uuid {
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let id = sqlx::query_scalar(
        "WITH c AS (INSERT INTO payroll_trip_cities (tenant_id, name, name_key) VALUES ($1, $5, $5) RETURNING id) \
         INSERT INTO payroll_trips (tenant_id, employee_id, city_id, first_day, last_day, purpose, accommodation, transport, food, \
         requested_by_membership_id) SELECT $1, $2, c.id, $3, $4, 'Synthetic trip', true, true, true, $6 FROM c RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(nov(first))
    .bind(nov(last))
    .bind(format!("city {first}"))
    .bind(w.owner.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

/// The approval of that trip, as the decision job applies it: nothing is paid for it.
async fn trip_goes(w: &World, employee: Uuid, trip: Uuid, (first, last): (u32, u32)) {
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE payroll_trips SET status = 'APPROVED', decided_at = now(), amount_problem = 'NO_TRIP_POLICY' WHERE id = $1",
    )
    .bind(trip)
    .execute(&mut *tx)
    .await
    .unwrap();
    let days = FactDays {
        employee_id: employee,
        from: nov(first),
        to: nov(last),
    };
    let ports = (
        &leave::calendar::LeaveCalendar as &dyn attendance::AbsenceCalendar,
        &LockedMonths as &dyn attendance::PayrollLocks,
    );
    attendance::trips::add(ports, &mut tx, trip, days)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// T-0270: the days of a trip need no punch from its approval on, and again when it is cancelled. A confirmed sheet stays as it was
/// confirmed: what changed is a difference HR answers.
#[tokio::test]
async fn the_days_of_an_approved_trip_need_no_punch_and_a_confirmed_sheet_gets_a_difference() {
    let w = world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    set(&mut tx, "payroll.missing_punch_deduction", "DAY_RATE").await;
    let he = employee(&mut tx, w.entity, "E6", &EVERYTHING).await;
    tx.commit().await.unwrap();
    not_worked(&w, he).await;
    let run = run_of(&w, MONTH).await;
    let costs = async || {
        calculate(&w, run).await;
        let slip = payslip(&w, run, he).await;
        moved(&slip)
            .into_iter()
            .filter(|(code, _)| *code != "OVERTIME")
            .map(|(code, amount)| (code.to_owned(), amount))
            .collect::<Vec<_>>()
    };
    let owned = |lines: &[(&str, i64)]| -> Vec<(String, i64)> {
        lines
            .iter()
            .map(|(code, amount)| ((*code).to_owned(), *amount))
            .collect()
    };
    let everything = owned(&[
        ("ABSENCE", 20_000),
        ("EARLY_LEAVE", 2_500),
        ("LATE", 1_667),
        ("MISSING_PUNCH", 20_000),
    ]);
    let away = (8, 9);
    let trip = trip_waits(&w, he, away).await;
    assert_eq!(costs().await, everything, "it waits: nothing changes");
    trip_goes(&w, he, trip, away).await;
    let without = owned(&[("EARLY_LEAVE", 2_500), ("LATE", 1_667)]);
    assert_eq!(costs().await, without);

    confirm(&w).await;
    let waiting = async || {
        let filter = DifferenceFilter {
            legal_entity_id: w.entity,
            status: SheetDifferenceStatus::Pending,
            month: None,
            added_to_month: None,
        };
        let page = PageRequest::new(None, None).unwrap();
        let mut found: Vec<(Uuid, CivilDate, SheetDifferenceCause)> =
            sheet::differences(&w.time, &caller(&w.owner), &filter, &page)
                .await
                .unwrap()
                .items
                .into_iter()
                .map(|one| (one.employee.id, one.work_date, one.cause))
                .collect();
        found.sort_by_key(|one| one.1);
        found
    };
    assert_eq!(waiting().await, []);
    let on = |day| {
        (
            he,
            CivilDate::from_naive(nov(day)),
            SheetDifferenceCause::BusinessTrip,
        )
    };
    let second = trip_waits(&w, he, (3, 3)).await;
    assert_eq!(waiting().await, []);
    trip_goes(&w, he, second, (3, 3)).await;
    assert_eq!(costs().await, without, "the confirmed sheet stays");
    assert_eq!(waiting().await, [on(3)]);

    // The first trip is cancelled: he was absent on Sun 8 after all, which is a difference as well.
    let input = payroll::trips::TripWithdrawInput {
        reason: REASON.into(),
    };
    payroll::trips::withdraw(&w.module, &caller(&w.owner), &meta(), trip, &input)
        .await
        .unwrap();
    assert_eq!(costs().await, without);
    let found = waiting().await;
    assert!(
        found.contains(&on(3)) && found.contains(&on(8)),
        "{found:?}"
    );
    w.db.drop_database().await;
}

/// The pay group takes the minutes and the missing punch where the company does not: not from an exempt employee (q1032-5).
#[tokio::test]
async fn what_the_pay_group_takes_is_not_taken_from_an_exempt_employee() {
    let w = world().await;
    company_takes_early_leave(&w, "NONE").await;
    let run = run_of(&w, MONTH).await;
    group_states(&w, run, "EARLY_LEAVE", Some(true)).await;
    group_states(&w, run, "MISSING_PUNCH", Some(true)).await;
    not_worked(&w, w.absent).await;
    calculate(&w, run).await;
    let taken = [("ABSENCE", 20_000), ("MISSING_PUNCH", 20_000)];
    assert_eq!(moved(&payslip(&w, run, w.absent).await), taken);
    let late = payslip(&w, run, w.late).await;
    assert_eq!(moved(&late), [("EARLY_LEAVE", 2_500), ("LATE", 1_667)]);
    for employee in [w.absent, w.late] {
        exempt(&w, employee, false, (1, 30)).await.unwrap();
    }
    // The open sheet, then the confirmed one.
    for confirmed in [false, true] {
        if confirmed {
            confirm(&w).await;
        }
        calculate(&w, run).await;
        for employee in [w.absent, w.late] {
            assert_eq!(moved(&payslip(&w, run, employee).await), [], "{confirmed}");
        }
    }
    w.db.drop_database().await;
}

/// A punch that arrives after the confirmation changes the day and not what it costs: nothing waits for HR (q1032-5).
#[tokio::test]
async fn a_late_punch_on_a_confirmed_exempt_day_is_no_difference() {
    let w = world().await;
    exempt(&w, w.late, false, (1, 30)).await.unwrap();
    confirm(&w).await;
    assert_eq!(he_left_at_five(&w).await, 0);
    w.db.drop_database().await;
}

/// q1032-5: a refusal of one employee leaves the rules of the others, before and after him, in the same call.
#[tokio::test]
async fn a_batch_goes_on_behind_a_confirmed_sheet_and_a_busy_run() {
    let w = world().await;
    confirm(&w).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let mut people = Vec::new();
    for code in ["B1", "B2", "B3"] {
        let entity: Uuid = sqlx::query_scalar(
            "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', $2) RETURNING id",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(code)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        people.push((entity, employee(&mut tx, entity, code, &[]).await));
    }
    tx.commit().await.unwrap();
    let busy = run_for(&w, people[1].0, MONTH).await;
    let marked = run_for(&w, people[2].0, MONTH).await;
    let mut processing = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("SELECT id FROM payroll_runs WHERE id = $1 FOR UPDATE")
        .bind(busy)
        .execute(&mut *processing)
        .await
        .unwrap();
    let employee_ids = vec![people[0].1, w.late, people[1].1, people[2].1];
    let input = EmployeeRuleBatchInput {
        employee_ids: employee_ids.clone(),
        rule: EmployeeRuleDetails {
            punch_exempt: false,
            deduction_exempt: Some(true),
            ramadan_reduced: false,
            effective_from: CivilDate::from_naive(nov(1)),
            effective_to: Some(CivilDate::from_naive(nov(28))),
            reason_code: RuleReason::Field,
            reason_text: None,
        },
    };
    let owner = caller(&w.owner);
    let answer = attendance::rules::create_many(&w.time, &owner, &meta(), &input)
        .await
        .unwrap();
    processing.rollback().await.unwrap();
    let codes: Vec<_> = answer.results.iter().map(|row| row.code).collect();
    let (confirmed, in_work) = (
        RuleRefusalCode::SheetConfirmed,
        RuleRefusalCode::PayrollBusy,
    );
    assert_eq!(codes, [None, Some(confirmed), Some(in_work), None]);
    let filter = RuleFilter::default();
    let stored = attendance::rules::list(&w.time, &owner, &filter, None)
        .await
        .unwrap();
    let mut of: Vec<Uuid> = stored.items.iter().map(|row| row.employee_id).collect();
    let mut good = vec![employee_ids[0], employee_ids[3]];
    of.sort();
    good.sort();
    assert_eq!(of, good);
    for (run, old) in [(busy, false), (marked, true)] {
        let run = payroll::runs::get(&w.module, &owner, run).await.unwrap();
        assert_eq!(run.needs_recalculation, old);
    }
    w.db.drop_database().await;
}

/// A sent run that reads attendance live is not paid with another number than was approved: the lock refuses it (q1032-5).
#[tokio::test]
async fn an_exemption_behind_a_sent_live_run_stops_it_at_the_lock() {
    let w = world().await;
    source(&w, "LIVE").await;
    let run = run_of(&w, MONTH).await;
    // Begun behind the sent run, then taken back behind the next sending (q1034-4).
    let mut rule = None;
    for _ in 0..2 {
        send(&w, run).await.unwrap();
        match rule.take() {
            None => rule = Some(exempt(&w, w.late, false, (1, 30)).await.unwrap().id),
            Some(id) => attendance::rules::delete(&w.time, &caller(&w.owner), &meta(), id)
                .await
                .unwrap(),
        }
        let sent = payroll::runs::get(&w.module, &caller(&w.hr), run)
            .await
            .unwrap();
        assert_eq!(sent.status, RunStatus::Reviewed);
        let error = approve_and_lock(&w, run).await.unwrap_err();
        assert_eq!(
            refusal(&error),
            [
                ("run", "INPUTS_CHANGED"),
                ("employee:E5", "ATTENDANCE_CHANGED")
            ]
        );
        let back = payroll::runs::get(&w.module, &caller(&w.hr), run)
            .await
            .unwrap();
        assert_eq!(back.status, RunStatus::Calculated);
        assert!(back.needs_recalculation);
        calculate(&w, run).await;
    }
    w.db.drop_database().await;
}

/// q1032-3: the minutes of a week stand on its last day, so a rule that ends on Mon 30 November changes December too. With
/// fixed hours it does not.
#[tokio::test]
async fn a_rule_over_hours_per_week_changes_the_whole_last_week() {
    let w = world().await;
    let weekly = weekly_hours(&w).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let by_week = employee(&mut tx, w.entity, "E6", &[]).await;
    works_by(&mut tx, by_week, weekly).await;
    tx.commit().await.unwrap();
    let december = run_of(&w, "2026-12").await;
    for (employee, changed) in [(w.late, false), (by_week, true)] {
        exempt(&w, employee, false, (16, 30)).await.unwrap();
        let run = payroll::runs::get(&w.module, &caller(&w.hr), december)
            .await
            .unwrap();
        assert_eq!(run.needs_recalculation, changed);
    }
    w.db.drop_database().await;
}

/// q1032-6: Saturday 2 January holds the minutes of the week in which a rule ends, and January is locked. With fixed hours the
/// change stays in December.
#[tokio::test]
async fn a_rule_over_hours_per_week_stops_at_a_locked_next_month() {
    let w = world().await;
    let weekly = weekly_hours(&w).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let by_week = employee(&mut tx, w.entity, "E6", &[]).await;
    works_by(&mut tx, by_week, weekly).await;
    tx.commit().await.unwrap();
    let december = |day| NaiveDate::from_ymd_opt(2026, 12, day).map(CivilDate::from_naive);
    let until = |day| EmployeeRuleDetails {
        punch_exempt: false,
        deduction_exempt: Some(true),
        ramadan_reduced: false,
        effective_from: CivilDate::from_naive(nov(1)),
        effective_to: december(day),
        reason_code: RuleReason::Field,
        reason_text: None,
    };
    let owner = caller(&w.owner);
    let mut rules = Vec::new();
    for employee_id in [w.late, by_week] {
        let input = EmployeeRuleBatchInput {
            employee_ids: vec![employee_id],
            rule: until(30),
        };
        let made = attendance::rules::create_many(&w.time, &owner, &meta(), &input)
            .await
            .unwrap();
        rules.push(made.results[0].rule.clone().unwrap().id);
    }
    let january = run_of(&w, "2027-01").await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for step in [
        "UPDATE payroll_runs SET status = 'REVIEWED' WHERE id = $1",
        "UPDATE payroll_runs SET status = 'APPROVED', approved_at = now() WHERE id = $1",
        "UPDATE payroll_runs SET status = 'LOCKED', locked_at = now() WHERE id = $1",
    ] {
        sqlx::query(step)
            .bind(january)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    let change =
        async |rule| attendance::rules::update(&w.time, &owner, &meta(), rule, &until(31)).await;
    change(rules[0]).await.unwrap();
    let error = change(rules[1]).await.unwrap_err();
    assert_eq!(refusal(&error), [("from", "PAYROLL_LOCKED")]);
    w.db.drop_database().await;
}

/// q1032-7: an exemption entered after the approval, while the lock waits in the queue. The worker, in its own database role,
/// reads it, refuses the lock and asks for a new calculation; the run that was calculated with it is locked from the queue.
#[tokio::test]
async fn an_exemption_after_the_approval_stops_a_queued_lock() {
    let w = world().await;
    source(&w, "LIVE").await;
    let clock = FakeClock::new(Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap());
    let handler = RunActionHandler {
        module: Payroll::new(
            w.db.app_worker().clone(),
            Arc::new(clock),
            Arc::new(leave::calendar::LeaveCalendar),
            None,
        ),
        access: Arc::new(RoleAccess),
    };
    let mut registry = jobs::Registry::new();
    registry
        .register_job(RunAction::Lock.kind(), handler, jobs::JobOptions::default())
        .unwrap();
    let config = jobs::WorkerConfig::new("queued-lock-test");
    let worker = jobs::Worker::new(w.db.app_worker().clone(), registry, config).unwrap();
    let hr = caller(&w.hr);

    let run = run_of(&w, MONTH).await;
    for exempted in [true, false] {
        send(&w, run).await.unwrap();
        approve(&w, run).await;
        let key = Uuid::now_v7();
        let lock = run_operations::start(
            &w.module,
            &hr,
            &meta(),
            RunAction::Lock,
            run,
            key,
            payroll::runs::Accepts::default(),
        )
        .await
        .unwrap();
        if exempted {
            exempt(&w, w.late, false, (1, 30)).await.unwrap();
        }
        assert_eq!(worker.run_once().await.unwrap(), 1);
        let done = run_operations::read(&w.module, &hr, lock.id).await.unwrap();
        let after = payroll::runs::get(&w.module, &hr, run).await.unwrap();
        if exempted {
            assert_eq!(done.status, OperationStatus::Failed);
            let codes: Vec<&str> = done.error_details.iter().map(|d| d.code.as_str()).collect();
            assert_eq!(codes, ["INPUTS_CHANGED", "ATTENDANCE_CHANGED"]);
            assert_eq!(after.status, RunStatus::Calculated);
            assert!(after.needs_recalculation);
            calculate(&w, run).await;
        } else {
            let why = done.error_details;
            assert_eq!(done.status, OperationStatus::Succeeded, "{why:?}");
            assert_eq!(after.status, RunStatus::Locked);
        }
    }
    assert_eq!(moved(&payslip(&w, run, w.late).await), []);
    w.db.drop_database().await;
}

/// q1060-4: lateness and overtime of the sheet by his hour policy, through the run. 5 000 basic + 1 000 housing, a contract day of
/// 8 hours; 40 minutes late, an hour early out, two hours over.
#[tokio::test]
async fn an_hour_policy_prices_the_minutes_of_the_sheet() {
    let w = world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let he = employee(&mut tx, w.entity, "E6", &EVERYTHING).await;
    tx.commit().await.unwrap();
    confirm(&w).await;
    let run = run_of(&w, MONTH).await;
    let of = |early: i64, late: i64, overtime: i64| {
        [
            ("ABSENCE", 20_000),
            ("EARLY_LEAVE", early),
            ("LATE", late),
            ("OVERTIME", overtime),
        ]
    };
    assert_eq!(moved(&payslip(&w, run, he).await), of(2_500, 1_667, 7_083));
    // 12 hours: 6 000 / 30 / 12 = 16.67 an hour late, overtime counts 8 of them. 6 hours: an hour late stays one of his 8 hours,
    // overtime is (6 000 + half of 5 000) / 30 / 6 an hour.
    for (hours, expected) in [(12, of(1_667, 1_111, 7_083)), (6, of(2_500, 1_667, 9_444))] {
        let input = HourPolicyInput {
            name_ar: format!("سياسة {hours}"),
            name_en: None,
            hours,
            is_default: false,
            employee_ids: vec![he],
            all_employees: false,
        };
        payroll::hour_policies::create(&w.module, &caller(&w.owner), &meta(), &input)
            .await
            .unwrap();
        calculate(&w, run).await;
        assert_eq!(moved(&payslip(&w, run, he).await), expected, "{hours}");
    }
    w.db.drop_database().await;
}

// --- T-0203: the correction of a locked payslip beside a difference of its sheet ---------------------

/// The punches of Sun 8 November arrive: he was there. The change waits on the sheet; returns its id and key.
async fn he_was_there(w: &World) -> (Uuid, String) {
    let owner = caller(&w.owner);
    for (hour, direction) in [(8, PunchDirection::In), (17, PunchDirection::Out)] {
        let input = PunchInput {
            employee_id: w.absent,
            punched_at: Timestamp::from_datetime(instant(8, hour, 0)),
            direction,
            note: None,
        };
        attendance::punches::create(&w.time, &owner, &meta(), &input)
            .await
            .unwrap();
    }
    let filter = DifferenceFilter {
        legal_entity_id: w.entity,
        status: SheetDifferenceStatus::Pending,
        month: None,
        added_to_month: None,
    };
    let page = PageRequest::new(None, None).unwrap();
    let waiting = sheet::differences(&w.time, &owner, &filter, &page)
        .await
        .unwrap()
        .items;
    assert_eq!(waiting.len(), 1);
    (waiting[0].id, waiting[0].facts_key.clone())
}

async fn add_to_december(w: &World, (id, facts_key): (Uuid, String)) {
    let add_it = SheetDifferenceInput {
        action: SheetDifferenceAction::Add,
        accepted_minutes: None,
        reason: None,
        facts_key,
        salary_month: None,
    };
    let settled = sheet::decide_difference(&w.time, &caller(&w.owner), &meta(), id, &add_it)
        .await
        .unwrap();
    assert_eq!(settled.added_to_month.as_deref(), Some("2026-12"));
}

/// By the owner: the absent employee is HR himself, and nobody corrects his own payslip.
async fn shown(w: &World, run: Uuid, draft: &PayslipCorrectionDraft) -> PayslipCorrectionPreview {
    corrections::preview(&w.module, &caller(&w.owner), run, w.absent, draft)
        .await
        .unwrap()
}

async fn correct(w: &World, run: Uuid, draft: PayslipCorrectionDraft) -> i64 {
    let input = PayslipCorrectionInput {
        check: shown(w, run, &draft).await.check,
        draft,
        reason: REASON.into(),
        consent_on: None,
    };
    let owner = caller(&w.owner);
    let made = corrections::create(&w.module, &owner, &meta(), run, w.absent, &input)
        .await
        .unwrap();
    made.figures.net_difference.halalas()
}

fn typed(code: &str, days: Option<i32>, amount: Option<i64>) -> PayslipCorrectionDraft {
    PayslipCorrectionDraft {
        lines: Some(vec![PayslipCorrectedLine {
            code: code.into(),
            days,
            minutes: None,
            amount: amount.map(Money::from_halalas),
        }]),
        ..PayslipCorrectionDraft::default()
    }
}

/// The payslip used the confirmed sheet: the changed day is the sheet's difference, and it wins. The
/// correction of the same payslip takes everything else, and both together pay the day once.
#[tokio::test]
async fn a_changed_day_is_paid_by_its_difference_and_not_by_a_correction_too() {
    let w = world().await;
    confirm(&w).await;
    let november = run_of(&w, MONTH).await;
    send(&w, november).await.unwrap();
    approve_and_lock(&w, november).await.unwrap();
    let difference = he_was_there(&w).await;

    let preview = shown(&w, november, &PayslipCorrectionDraft::default()).await;
    assert!(!preview.changed, "{:?}", preview.figures.lines);
    let seen = preview.attendance;
    assert!(seen.from_sheet);
    assert_eq!((seen.differences_waiting, seen.differences_added), (1, 0));
    let by_hand = typed("ABSENCE", Some(0), None);
    let error = corrections::preview(&w.module, &caller(&w.owner), november, w.absent, &by_hand)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    assert_eq!(error.details[0].code, "USE_SHEET");

    // Both are used: a forgotten bonus as a correction, the day as a difference.
    let corrected = correct(&w, november, typed("BONUS", None, Some(5_000))).await;
    assert_eq!(corrected, 5_000, "the day is not in it");
    let december = run_of(&w, "2026-12").await;
    add_to_december(&w, difference).await;
    calculate(&w, december).await;
    let slip = payslip(&w, december, w.absent).await;
    assert_eq!(line(&slip, DIFFERENCE), Some((None, 20_000)));
    assert_eq!(line(&slip, "CORRECTION_ADDED"), Some((None, 5_000)));
    let after = shown(&w, november, &PayslipCorrectionDraft::default()).await;
    assert!(!after.changed, "nothing is left to correct");
    assert_eq!(after.attendance.differences_added, 1);
    w.db.drop_database().await;
}

/// The payslip was paid from live attendance: a difference of the sheet cannot be priced against it and pays
/// nothing, so here the correction takes the day, once.
#[tokio::test]
async fn a_changed_day_of_a_live_payslip_is_paid_by_the_correction_only() {
    let w = world().await;
    confirm(&w).await;
    source(&w, "LIVE").await;
    let november = run_of(&w, MONTH).await;
    send(&w, november).await.unwrap();
    approve_and_lock(&w, november).await.unwrap();
    // The company's choice of today does not change how the old payslip is read.
    source(&w, "CONFIRMED_SHEET").await;
    let difference = he_was_there(&w).await;

    let preview = shown(&w, november, &PayslipCorrectionDraft::default()).await;
    assert!(!preview.attendance.from_sheet);
    let corrected = correct(&w, november, PayslipCorrectionDraft::default()).await;
    assert_eq!(corrected, 20_000);
    let december = run_of(&w, "2026-12").await;
    add_to_december(&w, difference).await;
    calculate(&w, december).await;
    let slip = payslip(&w, december, w.absent).await;
    assert_eq!(line(&slip, "CORRECTION_ADDED"), Some((None, 20_000)));
    assert_eq!(line(&slip, DIFFERENCE), None);
    assert!(warns(&slip, "ATTENDANCE_DIFFERENCE_NOT_PAID"));
    w.db.drop_database().await;
}

/// Every waiting difference of `employee` (one for each changed day), added to the next salary.
async fn add_all_differences(w: &World, employee: Uuid) {
    let owner = caller(&w.owner);
    let filter = DifferenceFilter {
        legal_entity_id: w.entity,
        status: SheetDifferenceStatus::Pending,
        month: None,
        added_to_month: None,
    };
    let page = PageRequest::new(None, None).unwrap();
    let waiting = sheet::differences(&w.time, &owner, &filter, &page)
        .await
        .unwrap()
        .items;
    for one in waiting.iter().filter(|one| one.employee.id == employee) {
        let input = SheetDifferenceInput {
            action: SheetDifferenceAction::Add,
            accepted_minutes: None,
            reason: None,
            facts_key: one.facts_key.clone(),
            salary_month: None,
        };
        sheet::decide_difference(&w.time, &owner, &meta(), one.id, &input)
            .await
            .unwrap();
    }
}

/// T-0293: the sheet closes on the 25th and November is paid. An unpaid leave of the days after it, approved after the lock, is one
/// difference for each day and is taken once; what the run knew already, and a leave that is paid in full, open none.
#[tokio::test]
async fn an_unpaid_leave_after_the_closing_day_and_the_lock_is_taken_once() {
    use OpenDifferenceState::{InRun, Undecided};
    let w = world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    set(&mut tx, "time.sheet_close_day", "25").await;
    tx.commit().await.unwrap();
    approved_leave(&w, w.extra, "unpaid", nov(29), nov(29)).await;
    confirm(&w).await;
    let november = paid_november(&w).await;
    let slip = payslip(&w, november, w.extra).await;
    assert_eq!(line(&slip, "UNPAID_LEAVE"), Some((Some(1), 20_000)));

    approved_leave(&w, w.refused, "unpaid", nov(29), nov(30)).await;
    approved_leave(&w, w.errand, "annual", nov(29), nov(30)).await;
    let waiting = all_open(&w).await;
    let days: Vec<_> = waiting
        .items
        .iter()
        .map(|item| (item.employee.id, item.work_date.as_naive(), told(item)))
        .collect();
    let undecided = (Undecided, Some(-20_000), None, None);
    assert_eq!(
        days,
        [
            (w.refused, nov(29), undecided),
            (w.refused, nov(30), undecided)
        ]
    );
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let sum = open_differences::sum_of_person(&mut tx, w.refused)
        .await
        .unwrap()
        .unwrap();
    assert_eq!((sum.count, sum.without_amount), (2, 0));
    assert_eq!(sum.to_take, Money::from_halalas(-40_000));
    let none = open_differences::sum_of_person(&mut tx, w.extra).await;
    assert_eq!(none.unwrap(), None);
    tx.commit().await.unwrap();

    // Nobody decided it, so no salary takes it.
    let december = run_of(&w, DECEMBER).await;
    let slip = payslip(&w, december, w.refused).await;
    assert_eq!((line(&slip, DIFFERENCE), waits(&slip)), (None, vec![]));
    add_all_differences(&w, w.refused).await;
    calculate(&w, december).await;
    let slip = payslip(&w, december, w.refused).await;
    let without_consent = (DIFFERENCE, 40_000, CarryReason::ConsentMissing);
    assert_eq!(waits(&slip), [without_consent]);
    consent(&w, december, w.refused, -40_000).await.unwrap();
    calculate(&w, december).await;
    let slip = payslip(&w, december, w.refused).await;
    assert_eq!(line(&slip, DIFFERENCE), Some((None, 40_000)));
    let states: Vec<_> = all_open(&w).await.items.iter().map(|d| d.state).collect();
    assert_eq!(states, [InRun, InRun]);
    w.clock
        .set(Utc.with_ymd_and_hms(2027, 2, 2, 9, 0, 0).unwrap());
    let january = run_of(&w, JANUARY).await;
    let slip = payslip(&w, january, w.refused).await;
    assert_eq!((line(&slip, DIFFERENCE), waits(&slip)), (None, vec![]));
    w.db.drop_database().await;
}

/// What a correction of the November payslip of `employee` from the data of today would change.
async fn corrected_now(w: &World, run: Uuid, employee: Uuid) -> PayslipCorrectionPreview {
    let draft = PayslipCorrectionDraft::default();
    corrections::preview(&w.module, &caller(&w.owner), run, employee, &draft)
        .await
        .unwrap()
}

/// Corrects it: what it changes in his favour.
async fn correct_his(w: &World, run: Uuid, employee: Uuid, draft: PayslipCorrectionDraft) -> i64 {
    let owner = caller(&w.owner);
    let preview = corrections::preview(&w.module, &owner, run, employee, &draft)
        .await
        .unwrap();
    let against = preview.figures.net_difference.halalas() < 0;
    let input = PayslipCorrectionInput {
        check: preview.check,
        draft,
        reason: REASON.into(),
        consent_on: against.then(|| CivilDate::from_naive(nov(30))),
    };
    let made = corrections::create(&w.module, &owner, &meta(), run, employee, &input)
        .await
        .unwrap();
    made.figures.net_difference.halalas()
}

/// A company whose sheet closes on the 25th; November is confirmed and paid.
async fn closed_on_the_25th() -> (World, Uuid) {
    let w = world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    set(&mut tx, "time.sheet_close_day", "25").await;
    tx.commit().await.unwrap();
    confirm(&w).await;
    let november = paid_november(&w).await;
    (w, november)
}

/// q1137-1: a day with a difference is not in a correction from the data of today too, whatever HR answered. Two days at 6 000.00 are
/// taken once, and a day HR left is never taken.
#[tokio::test]
async fn a_late_leave_with_a_difference_is_not_taken_by_a_correction_too() {
    let (w, november) = closed_on_the_25th().await;
    approved_leave(&w, w.refused, "unpaid", nov(29), nov(30)).await;
    approved_leave(&w, w.extra, "unpaid", nov(30), nov(30)).await;
    settle(&w, w.extra, SheetDifferenceAction::Ignore).await;
    let bonus = || typed("BONUS", None, Some(5_000));
    for employee in [w.refused, w.extra] {
        let preview = corrected_now(&w, november, employee).await;
        assert!(!preview.changed, "{:?}", preview.figures.lines);
        assert!(preview.attendance.from_sheet);
        assert_eq!(correct_his(&w, november, employee, bonus()).await, 5_000);
    }

    let december = run_of(&w, DECEMBER).await;
    add_all_differences(&w, w.refused).await;
    calculate(&w, december).await;
    consent(&w, december, w.refused, -40_000).await.unwrap();
    calculate(&w, december).await;
    for (employee, taken) in [(w.refused, Some((None, 40_000))), (w.extra, None)] {
        let slip = payslip(&w, december, employee).await;
        assert_eq!(line(&slip, DIFFERENCE), taken);
        assert_eq!(line(&slip, "CORRECTION_ADDED"), Some((None, 5_000)));
        assert_eq!(line(&slip, "CORRECTION_DEDUCTED"), None);
        let preview = corrected_now(&w, november, employee).await;
        assert!(!preview.changed, "{:?}", preview.figures.lines);
    }
    w.db.drop_database().await;
}

/// q1137-1, the other order: a correction took the leave before anybody judged its days, so they open no difference. A later leave opens
/// one for its own day, and the correction keeps what it took.
#[tokio::test]
async fn a_late_leave_that_a_correction_took_opens_no_difference() {
    let (w, november) = closed_on_the_25th().await;
    let days = (nov(29), nov(30));
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    leave_row(&mut tx, &w, w.refused, "unpaid", days).await;
    tx.commit().await.unwrap();
    let taken = correct_his(&w, november, w.refused, PayslipCorrectionDraft::default()).await;
    assert_eq!(taken, -40_000);

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    judged_again(&mut tx, w.refused, days).await.unwrap();
    tx.commit().await.unwrap();
    assert!(all_open(&w).await.items.is_empty());
    approved_leave(&w, w.refused, "unpaid", nov(26), nov(26)).await;
    let waiting = all_open(&w).await.items;
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].work_date.as_naive(), nov(26));
    assert_eq!(
        waiting[0].amount.map(|amount| amount.halalas()),
        Some(-20_000)
    );
    let preview = corrected_now(&w, november, w.refused).await;
    assert!(!preview.changed, "{:?}", preview.figures.lines);

    let december = run_of(&w, DECEMBER).await;
    let slip = payslip(&w, december, w.refused).await;
    assert_eq!(line(&slip, "CORRECTION_DEDUCTED"), Some((None, 40_000)));
    assert_eq!(line(&slip, DIFFERENCE), None);
    w.db.drop_database().await;
}

/// q1142-4: a correction took the unpaid leave of 29 and 30 November, and then he had worked on the 30th, with overtime that waits. His
/// settlement gives him back the day the correction took, with the overtime HR accepts on top; the 29th stays the correction's.
#[tokio::test]
async fn the_settlement_gives_back_a_day_that_a_correction_took() {
    use payroll::settlement_differences::{
        self as taken, SettlementDifferenceChoice, SettlementDifferenceInput,
        SettlementDifferenceState as State,
    };
    let (w, november) = closed_on_the_25th().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    leave_row(&mut tx, &w, w.refused, "unpaid", (nov(29), nov(30))).await;
    tx.commit().await.unwrap();
    let corrected = correct_his(&w, november, w.refused, PayslipCorrectionDraft::default()).await;
    assert_eq!(corrected, -40_000);

    let leave = sheet::SheetDayValue::on_leave("unpaid");
    let worked = sheet::SheetDayValue {
        status: attendance::compute::DayStatus::Present,
        leave_type_code: None,
        overtime_waiting_minutes: 90,
        ..leave.clone()
    };
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let difference: Uuid = sqlx::query_scalar(
        "INSERT INTO time_sheet_differences (tenant_id, version_id, employee_id, work_date, cause, day_before, day_after) \
         SELECT $1, current_version_id, $2, $3, 'LEAVE', $4, $5 FROM time_sheets \
         WHERE legal_entity_id = $6 AND month = DATE '2026-11-01' RETURNING id",
    )
    .bind(t)
    .bind(w.refused)
    .bind(nov(30))
    .bind(serde_json::to_value(&leave).unwrap())
    .bind(serde_json::to_value(&worked).unwrap())
    .bind(w.entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE employees SET end_date = $2, status = 'INACTIVE' WHERE id = $1")
        .bind(w.refused)
        .bind(nov(30))
        .execute(&mut *tx)
        .await
        .unwrap();
    let settlement: Uuid = sqlx::query_scalar(
        "INSERT INTO eos_settlements (tenant_id, employee_id, termination_type, last_working_day, service_days, wage_base, \
         award_amount, leave_encashment, loan_deduction, net_amount, calculation) \
         VALUES ($1, $2, 'CONTRACT_END', $3, 365, 600000, 0, 0, 0, 0, '{}') RETURNING id",
    )
    .bind(t)
    .bind(w.refused)
    .bind(nov(30))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let whose = (settlement, w.refused);
    for (minutes, expected) in [(0, 20_000), (60, 20_000 + 3_542)] {
        let input = SettlementDifferenceInput {
            choice: SettlementDifferenceChoice::Take,
            reason: Some(REASON.to_owned()),
            accepted_minutes: Some(minutes),
            facts_key: worked.key(),
        };
        taken::choose(&mut tx, w.hr.membership_id, whose, difference, &input)
            .await
            .unwrap();
        let lines = taken::lines(&mut tx, w.refused, Some(settlement))
            .await
            .unwrap();
        let said: Vec<_> = lines
            .iter()
            .map(|line| (line.difference_id, line.state, line.amount))
            .collect();
        let amount = Some(Money::from_halalas(expected));
        assert_eq!(said, [(difference, State::Taken, amount)]);
    }
    tx.commit().await.unwrap();
    w.db.drop_database().await;
}

/// q1137-6: a correction takes a late sick day at 75 % and keeps the unpaid leave as it was paid. The sick day opens nothing more, and the
/// late unpaid leave it left out is a difference.
#[tokio::test]
async fn a_correction_that_keeps_the_unpaid_leave_hides_no_late_one() {
    let w = world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    set(&mut tx, "time.sheet_close_day", "25").await;
    tx.commit().await.unwrap();
    // The thirty days in full of his sick year.
    let january = |day| NaiveDate::from_ymd_opt(2026, 1, day).unwrap();
    approved_leave(&w, w.refused, "sick", january(1), january(30)).await;
    approved_leave(&w, w.refused, "unpaid", nov(26), nov(26)).await;
    confirm(&w).await;
    let november = paid_november(&w).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for (code, day) in [("sick", nov(29)), ("unpaid", nov(30))] {
        leave_row(&mut tx, &w, w.refused, code, (day, day)).await;
    }
    tx.commit().await.unwrap();
    let draft = PayslipCorrectionDraft {
        keep: Some(vec!["UNPAID_LEAVE".into()]),
        ..PayslipCorrectionDraft::default()
    };
    assert_eq!(correct_his(&w, november, w.refused, draft).await, -5_000);

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    judged_again(&mut tx, w.refused, (nov(29), nov(30)))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let waiting = all_open(&w).await.items;
    let waiting: Vec<_> = waiting
        .iter()
        .map(|one| {
            let amount = one.amount.map(|amount| amount.halalas());
            (one.work_date.as_naive(), amount)
        })
        .collect();
    assert_eq!(waiting, [(nov(30), Some(-20_000))]);
    w.db.drop_database().await;
}

/// q1137-1: the run of November is opened again. It leaves alone each day with a difference, settled outside, left or not answered yet,
/// says so, and takes a leave nobody judged. Nothing of it moves when it is locked again.
#[tokio::test]
async fn a_run_that_is_opened_again_keeps_the_answers_about_a_late_leave() {
    use SheetDifferenceStatus::{Ignored, Pending, SettledOutside};
    let (w, november) = closed_on_the_25th().await;
    for employee in [w.refused, w.extra, w.errand] {
        approved_leave(&w, employee, "unpaid", nov(30), nov(30)).await;
    }
    settle(&w, w.refused, SheetDifferenceAction::SettleOutside).await;
    settle(&w, w.extra, SheetDifferenceAction::Ignore).await;
    assert!(block(&w, november).await.days_left_alone.is_empty());

    let input = payroll::reopen::PayrollRunReopenInput {
        reason: REASON.to_owned(),
        expected_reopen_count: 0,
        acknowledge_bank_file: false,
    };
    payroll::reopen::reopen(&w.module, &caller(&w.owner), &meta(), november, &input)
        .await
        .unwrap();
    approved_leave(&w, w.late, "unpaid", nov(30), nov(30)).await;
    calculate(&w, november).await;
    let as_it_should_be = async || {
        for employee in [w.refused, w.extra, w.errand] {
            let slip = payslip(&w, november, employee).await;
            assert_eq!(line(&slip, "UNPAID_LEAVE"), None);
        }
        let slip = payslip(&w, november, w.late).await;
        assert_eq!(line(&slip, "UNPAID_LEAVE"), Some((Some(1), 20_000)));
        let left = block(&w, november).await.days_left_alone;
        let left: Vec<_> = left
            .iter()
            .map(|one| (one.employee.id, one.date.as_naive(), one.status))
            .collect();
        let all = [
            (w.extra, nov(30), Ignored),
            (w.refused, nov(30), SettledOutside),
            (w.errand, nov(30), Pending),
        ];
        assert_eq!(left, all);
        let open: Vec<_> = all_open(&w)
            .await
            .items
            .iter()
            .map(|one| (one.employee.id, one.amount.map(|amount| amount.halalas())))
            .collect();
        assert_eq!(open, [(w.errand, Some(-20_000))]);
    };
    as_it_should_be().await;
    send(&w, november).await.unwrap();
    approve_and_lock(&w, november).await.unwrap();
    as_it_should_be().await;
    for employee in [w.refused, w.extra, w.errand, w.late] {
        let preview = corrected_now(&w, november, employee).await;
        assert!(!preview.changed, "{:?}", preview.figures.lines);
    }
    w.db.drop_database().await;
}

/// q1137-4: a day after the closing day was found absent and is an unpaid leave after all. It is one difference and costs the day once.
/// A leave that is approved before the lock is the run's.
#[tokio::test]
async fn an_absence_after_the_closing_day_that_becomes_a_leave_costs_the_day_once() {
    let w = world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    set(&mut tx, "time.sheet_close_day", "25").await;
    let away = employee(&mut tx, w.entity, "E6", &[(30, None, None)]).await;
    tx.commit().await.unwrap();
    confirm(&w).await;
    let november = run_of(&w, MONTH).await;
    approved_leave(&w, w.extra, "unpaid", nov(29), nov(29)).await;
    let absent = (away, Some(-20_000));
    let open = async || -> Vec<(Uuid, Option<i64>)> {
        let items = all_open(&w).await.items;
        let amount = |one: &OpenAttendanceDifference| one.amount.map(|amount| amount.halalas());
        items
            .iter()
            .map(|one| (one.employee.id, amount(one)))
            .collect()
    };
    calculate(&w, november).await;
    assert_eq!(open().await, [absent]);
    send(&w, november).await.unwrap();
    approve_and_lock(&w, november).await.unwrap();
    let slip = payslip(&w, november, w.extra).await;
    assert_eq!(line(&slip, "UNPAID_LEAVE"), Some((Some(1), 20_000)));
    assert_eq!(open().await, [absent], "the run knew his leave");

    approved_leave(&w, away, "unpaid", nov(30), nov(30)).await;
    assert_eq!(open().await, [absent], "the same day, once");
    let preview = corrected_now(&w, november, away).await;
    assert!(!preview.changed, "{:?}", preview.figures.lines);
    let december = run_of(&w, DECEMBER).await;
    add_all_differences(&w, away).await;
    calculate(&w, december).await;
    let slip = payslip(&w, december, away).await;
    let once = (DIFFERENCE, 20_000, CarryReason::ConsentMissing);
    assert_eq!(waits(&slip), [once]);
    w.db.drop_database().await;
}

/// q1137-4: the run is being processed, so the leave is not judged now. The job tries again, and the day opens once.
#[tokio::test]
async fn a_late_leave_waits_for_a_run_that_is_being_processed() {
    let (w, november) = closed_on_the_25th().await;
    let days = (nov(30), nov(30));
    let mut busy = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("SELECT id FROM payroll_runs WHERE id = $1 FOR UPDATE")
        .bind(november)
        .execute(&mut *busy)
        .await
        .unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    leave_row(&mut tx, &w, w.refused, "unpaid", days).await;
    let error = judged_again(&mut tx, w.refused, days).await.unwrap_err();
    assert_eq!(refusal(&error), [("month", "PAYROLL_BUSY")]);
    tx.rollback().await.unwrap();
    busy.rollback().await.unwrap();
    assert!(all_open(&w).await.items.is_empty());

    approved_leave(&w, w.refused, "unpaid", days.0, days.1).await;
    assert_eq!(all_open(&w).await.items.len(), 1);
    w.db.drop_database().await;
}

/// T-0228: the difference of a sick leave taken back gives back what each day lost in ITS sick year, and the
/// year follows from all leaves, also those of more than two years ago.
#[tokio::test]
async fn a_sick_leave_over_the_turn_of_the_sick_year_gives_back_the_right_share() {
    let w = world().await;
    let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
    // His year runs from 10 November 2025 to 9 November 2026, with 30 days in it: the 8th and 9th are at
    // 75 %, the 10th and 11th open the next year and are paid in full.
    approved_leave(&w, w.refused, "sick", day(2025, 11, 10), day(2025, 12, 9)).await;
    approved_leave(&w, w.refused, "sick", nov(8), nov(11)).await;
    // The day of June 2024 opens a year to the end of May 2025, so December 2025 opens the one that still runs.
    // Without that old day, January 2025 would have opened one that ended in January 2026.
    approved_leave(&w, w.extra, "sick", day(2024, 6, 1), day(2024, 6, 1)).await;
    approved_leave(&w, w.extra, "sick", day(2025, 1, 10), day(2025, 2, 8)).await;
    approved_leave(&w, w.extra, "sick", day(2025, 12, 1), day(2025, 12, 30)).await;
    approved_leave(&w, w.extra, "sick", nov(8), nov(8)).await;
    confirm(&w).await;
    taken_back(&w, w.refused, nov(8), nov(11)).await;
    taken_back(&w, w.extra, nov(8), nov(8)).await;
    let november = paid_november(&w).await;
    for (employee, taken) in [(w.refused, (Some(2), 10_000)), (w.extra, (Some(1), 5_000))] {
        let slip = payslip(&w, november, employee).await;
        assert_eq!(line(&slip, "SICK_LEAVE_REDUCED"), Some(taken));
        add_all_differences(&w, employee).await;
    }
    // Their differences give it back, so HR's list of underpaid sick leave has nothing about them.
    let listed = payroll::sick_review::list(&w.module, &caller(&w.owner))
        .await
        .unwrap();
    assert!(listed.items.is_empty());
    let december = run_of(&w, "2026-12").await;
    for (employee, amount) in [(w.refused, 10_000), (w.extra, 5_000)] {
        let slip = payslip(&w, december, employee).await;
        assert_eq!(line(&slip, DIFFERENCE), Some((None, amount)));
    }
    w.db.drop_database().await;
}

/// T-0228 with T-0229: an older sick leave that is entered later moves the sick year, and with it the amount of a
/// difference against the employee. The consent he gave covers the old amount only: the difference waits again.
#[tokio::test]
async fn a_moved_sick_year_needs_a_new_consent_to_the_new_amount() {
    let w = world().await;
    confirm(&w).await;
    paid_november(&w).await;
    let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
    // Thirty days from 10 November 2025: 8 and 9 November 2026 are the last of that year, both at 75 %.
    approved_leave(&w, w.refused, "sick", day(2025, 11, 10), day(2025, 12, 9)).await;
    approved_leave(&w, w.refused, "sick", nov(8), nov(9)).await;
    add_all_differences(&w, w.refused).await;
    let december = run_of(&w, "2026-12").await;
    let slip = payslip(&w, december, w.refused).await;
    assert_eq!(
        waits(&slip),
        [(DIFFERENCE, 10_000, CarryReason::ConsentMissing)]
    );
    consent(&w, december, w.refused, -10_000).await.unwrap();
    calculate(&w, december).await;
    let slip = payslip(&w, december, w.refused).await;
    assert_eq!(line(&slip, DIFFERENCE), Some((None, 10_000)));

    // One day more, the 9th of November 2025: the year ends with 8 November 2026, and the 9th is paid in full.
    approved_leave(&w, w.refused, "sick", day(2025, 11, 9), day(2025, 11, 9)).await;
    calculate(&w, december).await;
    let slip = payslip(&w, december, w.refused).await;
    assert_eq!(line(&slip, DIFFERENCE), None);
    assert_eq!(
        waits(&slip),
        [(DIFFERENCE, 5_000, CarryReason::ConsentMissing)]
    );
    let error = consent(&w, december, w.refused, -10_000).await.unwrap_err();
    assert_eq!(refusal(&error), [("amount", "CHANGED")]);
    consent(&w, december, w.refused, -5_000).await.unwrap();
    calculate(&w, december).await;
    let slip = payslip(&w, december, w.refused).await;
    assert!(waits(&slip).is_empty());
    assert_eq!(line(&slip, DIFFERENCE), Some((None, 5_000)));
    w.db.drop_database().await;
}

// --- T-0231: a difference that waits is named until somebody is paid ---------------------------------

const DECEMBER: &str = "2026-12";
const JANUARY: &str = "2027-01";

/// What the check of `month` names before its run.
async fn named_before(w: &World, month: &str) -> Vec<OpenAttendanceDifference> {
    let check = payroll::month::check(&w.module, &caller(&w.hr), w.entity, month)
        .await
        .unwrap();
    let count = i64::try_from(check.open_differences.len()).unwrap();
    assert_eq!(check.open_differences_sum.count, count);
    check.open_differences
}

async fn listed(
    w: &World,
    filter: &OpenDifferenceFilter,
    page: &PageRequest,
) -> OpenAttendanceDifferencePage {
    open_differences::list(&w.module, &caller(&w.hr), filter, page)
        .await
        .unwrap()
}

/// The whole list, without a filter.
async fn all_open(w: &World) -> OpenAttendanceDifferencePage {
    let page = PageRequest::new(None, None).unwrap();
    listed(w, &OpenDifferenceFilter::default(), &page).await
}

/// (state, halalas, the month it was added to, the month of the run it is about)
type Told<'a> = (
    OpenDifferenceState,
    Option<i64>,
    Option<&'a str>,
    Option<&'a str>,
);

fn told(item: &OpenAttendanceDifference) -> Told<'_> {
    (
        item.state,
        item.amount.map(|amount| amount.halalas()),
        item.salary_month.as_deref(),
        item.run_month.as_deref(),
    )
}

/// Fault 1 of demo walk 10: the difference was added to a month without a run, or whose run was deleted. Every
/// later check and the list name it, no other run takes it, and it is paid once.
#[tokio::test]
async fn a_difference_for_a_month_without_a_run_is_never_silent() {
    use OpenDifferenceState::{InRun, NoRun, Undecided};
    let w = world().await;
    confirm(&w).await;
    paid_november(&w).await;
    assert!(all_open(&w).await.items.is_empty());
    let (id, facts_key) = he_was_there(&w).await;
    w.clock
        .set(Utc.with_ymd_and_hms(2027, 2, 2, 9, 0, 0).unwrap());

    // Nobody decided it: already here with what it is worth.
    let before = named_before(&w, JANUARY).await;
    assert_eq!(before.len(), 1);
    assert_eq!(told(&before[0]), (Undecided, Some(20_000), None, None));
    assert_eq!(before[0].employee.id, w.absent);
    assert_eq!(before[0].work_date.as_naive(), nov(8));
    assert_eq!(before[0].month, MONTH);
    assert!(named_before(&w, MONTH).await.is_empty(), "its own month");

    // Added without choosing: the earliest month, and December has no run.
    add_to_december(&w, (id, facts_key)).await;
    let waits = (NoRun, Some(20_000), Some(DECEMBER), None);
    let january = run_of(&w, JANUARY).await;
    let slip = payslip(&w, january, w.absent).await;
    assert_eq!(line(&slip, DIFFERENCE), None, "nothing moves by itself");
    for month in [JANUARY, "2027-02"] {
        let found = named_before(&w, month).await;
        assert_eq!(found.iter().map(told).collect::<Vec<_>>(), [waits]);
        assert_eq!((found[0].difference_id, found[0].run_id), (id, None));
    }
    let list = all_open(&w).await;
    assert_eq!(list.items.iter().map(told).collect::<Vec<_>>(), [waits]);
    assert_eq!(list.sum.to_pay, Money::from_halalas(20_000));
    assert_eq!(list.sum.to_take, Money::from_halalas(0));

    // The check of December itself calculates it: there it is where HR wanted it. Nothing of the check stays.
    assert!(named_before(&w, DECEMBER).await.is_empty());
    assert_eq!(told(&all_open(&w).await.items[0]), waits);

    // December gets its run, and loses it again.
    let december = run_of(&w, DECEMBER).await;
    let held = (InRun, Some(20_000), Some(DECEMBER), Some(DECEMBER));
    let found = named_before(&w, JANUARY).await;
    assert_eq!(found.iter().map(told).collect::<Vec<_>>(), [held]);
    assert_eq!(found[0].run_id, Some(december));
    let would = payroll::run_delete::preview(&w.module, &caller(&w.hr), december)
        .await
        .unwrap();
    assert_eq!(would.attendance_differences, 1);
    payroll::run_delete::delete(&w.module, &caller(&w.hr), &meta(), december)
        .await
        .unwrap();
    let found = named_before(&w, JANUARY).await;
    assert_eq!(found.iter().map(told).collect::<Vec<_>>(), [waits]);

    // Paid with December, and gone from every list. January does not pay it too.
    source(&w, "LIVE").await;
    let december = run_of(&w, DECEMBER).await;
    let slip = payslip(&w, december, w.absent).await;
    assert_eq!(line(&slip, DIFFERENCE), Some((None, 20_000)));
    send(&w, december).await.unwrap();
    approve_and_lock(&w, december).await.unwrap();
    assert!(all_open(&w).await.items.is_empty());
    assert!(named_before(&w, JANUARY).await.is_empty());
    calculate(&w, january).await;
    let slip = payslip(&w, january, w.absent).await;
    assert_eq!(line(&slip, DIFFERENCE), None);
    w.db.drop_database().await;
}

/// HR chooses the month instead of the earliest one, also for a difference against the employee.
#[tokio::test]
async fn hr_chooses_the_salary_that_takes_a_difference() {
    use OpenDifferenceState::{ConsentMissing, InRun, NoRun, OverLimit, Undecided};
    let w = world().await;
    confirm(&w).await;
    paid_november(&w).await;
    let (for_him, his_key) = he_was_there(&w).await;
    // He was paid a day that was an unpaid leave.
    approved_leave(&w, w.refused, "unpaid", nov(8), nov(8)).await;
    w.clock
        .set(Utc.with_ymd_and_hms(2027, 2, 2, 9, 0, 0).unwrap());
    let sum = all_open(&w).await.sum;
    assert_eq!((sum.count, sum.without_amount), (2, 0));
    assert_eq!(sum.to_pay, Money::from_halalas(20_000));
    assert_eq!(sum.to_take, Money::from_halalas(-20_000));

    let owner = caller(&w.owner);
    let months = [DECEMBER, JANUARY, "2027-02"];
    let read = sheet::difference(&w.time, &owner, for_him).await.unwrap();
    assert_eq!(read.open_months, months);
    assert_eq!(read.target_month.as_deref(), Some(DECEMBER));
    let choose = async |id: Uuid, key: &str, action: SheetDifferenceAction, month: &str| {
        let input = SheetDifferenceInput {
            action,
            accepted_minutes: None,
            reason: (action != SheetDifferenceAction::Add).then(|| REASON.to_owned()),
            facts_key: key.to_owned(),
            salary_month: Some(month.to_owned()),
        };
        sheet::decide_difference(&w.time, &owner, &meta(), id, &input).await
    };
    let adding = SheetDifferenceAction::Add;
    for (action, month, code, detail) in [
        (adding, MONTH, ErrorCode::Conflict, "MONTH_NOT_OPEN"),
        (adding, "2027-03", ErrorCode::Conflict, "MONTH_NOT_OPEN"),
        (
            adding,
            "2027",
            ErrorCode::ValidationFailed,
            "INVALID_FORMAT",
        ),
        (
            SheetDifferenceAction::Ignore,
            JANUARY,
            ErrorCode::ValidationFailed,
            "NOT_ALLOWED",
        ),
    ] {
        let error = choose(for_him, &his_key, action, month).await.unwrap_err();
        assert_eq!(error.code, code, "{month}");
        assert_eq!(error.details[0].field, "salary_month");
        assert_eq!(error.details[0].code, detail, "{month}");
    }
    let settled = choose(for_him, &his_key, adding, JANUARY).await.unwrap();
    assert_eq!(settled.added_to_month.as_deref(), Some(JANUARY));
    assert!(settled.open_months.is_empty());

    let against = all_open(&w).await.items;
    let against = against
        .iter()
        .find(|item| item.employee.id == w.refused)
        .unwrap();
    assert_eq!(told(against), (Undecided, Some(-20_000), None, None));
    let id = against.difference_id;
    let key = sheet::difference(&w.time, &owner, id)
        .await
        .unwrap()
        .facts_key;
    let settled = choose(id, &key, adding, JANUARY).await.unwrap();
    assert!(settled.against_employee);

    // One list, in pages and filtered.
    let first = listed(
        &w,
        &OpenDifferenceFilter::default(),
        &PageRequest::new(Some(1), None).unwrap(),
    )
    .await;
    assert_eq!((first.items.len(), first.sum.count), (1, 2));
    let cursor = first.page.next_cursor().map(str::to_owned);
    let second = PageRequest::new(Some(1), cursor).unwrap();
    let second = listed(&w, &OpenDifferenceFilter::default(), &second).await;
    assert_eq!((second.items.len(), second.sum.count), (1, 2));
    assert!(!second.page.has_more());
    assert_ne!(first.items[0], second.items[0]);
    let found = async |filter: OpenDifferenceFilter| {
        let page = PageRequest::new(None, None).unwrap();
        listed(&w, &filter, &page).await.sum.count
    };
    let any = OpenDifferenceFilter::default;
    let state = |state| OpenDifferenceFilter {
        state: Some(state),
        ..any()
    };
    assert_eq!(found(state(NoRun)).await, 2);
    assert_eq!(found(state(Undecided)).await, 0);
    let month = |month: &str| OpenDifferenceFilter {
        salary_month: Some(month.to_owned()),
        ..any()
    };
    assert_eq!(found(month(JANUARY)).await, 2);
    assert_eq!(found(month(DECEMBER)).await, 0);
    let e3 = OpenDifferenceFilter {
        q: Some(" e3 ".to_owned()),
        month: Some(MONTH.to_owned()),
        legal_entity_id: Some(w.entity),
        ..any()
    };
    assert_eq!(found(e3).await, 1);
    let elsewhere = OpenDifferenceFilter {
        legal_entity_id: Some(Uuid::now_v7()),
        ..any()
    };
    assert_eq!(found(elsewhere).await, 0);

    // January takes both, and December never had them.
    let january = run_of(&w, JANUARY).await;
    let slip = payslip(&w, january, w.absent).await;
    assert_eq!(line(&slip, DIFFERENCE), Some((None, 20_000)));
    // T-0229: the one against him waits for his consent, then for room under half of the wage.
    let his = async || {
        let filter = OpenDifferenceFilter {
            employee_id: Some(w.refused),
            ..any()
        };
        let page = PageRequest::new(None, None).unwrap();
        listed(&w, &filter, &page).await.items.remove(0)
    };
    let waits = |state| (state, Some(-20_000), Some(JANUARY), Some(JANUARY));
    assert_eq!(told(&his().await), waits(ConsentMissing));
    assert_eq!(his().await.run_id, Some(january));
    let checked = named_before(&w, JANUARY).await;
    let checked: Vec<_> = checked.iter().map(told).collect();
    assert_eq!(checked, [waits(ConsentMissing)], "also in the check");
    consent(&w, january, w.refused, -20_000).await.unwrap();
    let typed = by_hand(w.refused, EntryKind::Deduction, (None, Some(15)));
    let typed = add(&w, january, &typed).await;
    calculate(&w, january).await;
    assert_eq!(told(&his().await), waits(OverLimit));
    payroll::runs::delete_entry(&w.module, &caller(&w.hr), &meta(), january, typed, FIRST)
        .await
        .unwrap();
    calculate(&w, january).await;
    let slip = payslip(&w, january, w.refused).await;
    let taken = slip.lines.iter().find(|line| line.code == DIFFERENCE);
    let taken = taken.map(|line| (line.kind, line.amount));
    assert_eq!(taken, Some((LineKind::Deduction, 20_000)));
    assert_eq!(found(state(InRun)).await, 2);
    let december = run_of(&w, DECEMBER).await;
    for employee in [w.absent, w.refused] {
        let slip = payslip(&w, december, employee).await;
        assert_eq!(line(&slip, DIFFERENCE), None);
    }
    w.db.drop_database().await;
}

async fn leaves_on(w: &World, employee: Uuid, last_day: NaiveDate) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let done = sqlx::query(
        "UPDATE employees SET status = 'INACTIVE', end_date = $3 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(last_day)
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(done.rows_affected(), 1);
    tx.commit().await.unwrap();
}

/// He leaves after HR added his difference to December. While a run covers him it pays him; after that the list, the
/// check and his final settlement name it, and it is never dropped with him.
#[tokio::test]
async fn a_difference_of_somebody_who_left_reaches_his_last_pay_or_his_settlement() {
    use OpenDifferenceState::{FinalSettlement, InRun, NoRun};
    let w = world().await;
    confirm(&w).await;
    paid_november(&w).await;
    let difference = he_was_there(&w).await;
    add_to_december(&w, difference).await;
    w.clock
        .set(Utc.with_ymd_and_hms(2027, 2, 2, 9, 0, 0).unwrap());
    let for_settlement = async || {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let waits = open_differences::waits_for_somebody(&mut tx, w.absent).await;
        tx.rollback().await.unwrap();
        waits.unwrap()
    };

    // His last day is in December: that run still covers him.
    let last = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
    leaves_on(&w, w.absent, last).await;
    let found = all_open(&w).await.items;
    assert_eq!(found[0].state, NoRun);
    assert_eq!(found[0].left_on.map(|day| day.as_naive()), Some(last));
    assert!(for_settlement().await);
    let december = run_of(&w, DECEMBER).await;
    let slip = payslip(&w, december, w.absent).await;
    assert_eq!(line(&slip, DIFFERENCE), Some((None, 20_000)));
    assert_eq!(all_open(&w).await.items[0].state, InRun);
    assert!(!for_settlement().await, "his last run has it");
    payroll::run_delete::delete(&w.module, &caller(&w.hr), &meta(), december)
        .await
        .unwrap();

    // He left with November, which is paid: no run covers him any more.
    leaves_on(&w, w.absent, nov(30)).await;
    run_of(&w, DECEMBER).await;
    let waits = (FinalSettlement, Some(20_000), Some(DECEMBER), None);
    let found = all_open(&w).await.items;
    assert_eq!(found.iter().map(told).collect::<Vec<_>>(), [waits]);
    for month in [DECEMBER, JANUARY] {
        let found = named_before(&w, month).await;
        assert_eq!(found.iter().map(told).collect::<Vec<_>>(), [waits]);
        assert_eq!(found[0].employee.id, w.absent);
    }
    assert!(for_settlement().await);
    w.db.drop_database().await;
}

// --- T-0231 slice 2: an added difference goes to another salary, or is settled outside payroll --------

const FEBRUARY: &str = "2027-02";

/// Moves the ADDED difference `id` that `who` saw in the salary of `seen`: to the salary of `to`, or outside payroll
/// (None, with a reason).
async fn move_it(
    w: &World,
    who: &Principal,
    id: Uuid,
    to: Option<&str>,
    seen: &str,
) -> Result<SheetDifference, AppError> {
    let input = SheetDifferenceMoveInput {
        salary_month: to.map(str::to_owned),
        settled_outside: to.is_none(),
        reason: to.is_none().then(|| REASON.to_owned()),
        expected_month: seen.to_owned(),
    };
    sheet::move_difference(&w.time, &caller(who), &meta(), id, &input).await
}

/// It is paid once, by the salary it went to. A run that holds it, also a sent one, keeps it until that run is deleted
/// or calculated again; a locked one has paid it. The run of the month it left, made later, does not pay it.
#[tokio::test]
async fn an_added_difference_goes_to_another_salary_and_is_paid_once() {
    use OpenDifferenceState::NoRun;
    let w = world().await;
    confirm(&w).await;
    paid_november(&w).await;
    let difference = he_was_there(&w).await;
    let id = difference.0;
    add_to_december(&w, difference).await;
    w.clock
        .set(Utc.with_ymd_and_hms(2027, 2, 2, 9, 0, 0).unwrap());
    let owner = &w.owner;
    let read = sheet::difference(&w.time, &caller(owner), id)
        .await
        .unwrap();
    assert_eq!(read.status, SheetDifferenceStatus::Added);
    assert_eq!(read.open_months, [JANUARY, FEBRUARY]);
    assert_eq!(read.target_month, None);

    // Refused: his own record (HR is the absent employee), an unknown one, an old view, a month that cannot take it.
    let error = move_it(&w, &w.hr, id, Some(JANUARY), DECEMBER)
        .await
        .unwrap_err();
    let first = |error: &AppError| (error.code, error.details[0].code.clone());
    assert_eq!(first(&error), (ErrorCode::Forbidden, "OWN_RECORD".into()));
    let unknown = Uuid::now_v7();
    let error = move_it(&w, owner, unknown, Some(JANUARY), DECEMBER)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = move_it(&w, owner, id, Some(FEBRUARY), JANUARY)
        .await
        .unwrap_err();
    assert_eq!(refusal(&error), [("expected_month", "STALE_VERSION")]);
    for month in [MONTH, "2027-03"] {
        let error = move_it(&w, owner, id, Some(month), DECEMBER)
            .await
            .unwrap_err();
        assert_eq!(
            refusal(&error),
            [("salary_month", "MONTH_NOT_OPEN")],
            "{month}"
        );
    }

    // A run of December holds it: delete that run first.
    let december = run_of(&w, DECEMBER).await;
    let error = move_it(&w, owner, id, Some(JANUARY), DECEMBER)
        .await
        .unwrap_err();
    assert_eq!(refusal(&error), [("difference_id", "IN_RUN")]);
    payroll::run_delete::delete(&w.module, &caller(&w.hr), &meta(), december)
        .await
        .unwrap();
    let moved = move_it(&w, owner, id, Some(JANUARY), DECEMBER)
        .await
        .unwrap();
    assert_eq!(moved.added_to_month.as_deref(), Some(JANUARY));
    assert_eq!(moved.status, SheetDifferenceStatus::Added);
    assert_eq!(
        (&moved.decided_at, &moved.decided_by, &moved.after),
        (&read.decided_at, &read.decided_by, &read.after),
        "the decision stays"
    );
    assert_eq!(moved.open_months, [DECEMBER, FEBRUARY]);

    // Two at once: one moves it, the other one read it before.
    let (one, two) = tokio::join!(
        move_it(&w, owner, id, Some(FEBRUARY), JANUARY),
        move_it(&w, owner, id, Some(FEBRUARY), JANUARY),
    );
    let errors: Vec<&AppError> = [&one, &two]
        .into_iter()
        .filter_map(|result| result.as_ref().err())
        .collect();
    assert_eq!(errors.len(), 1, "{one:?} {two:?}");
    assert_eq!(refusal(errors[0]), [("expected_month", "STALE_VERSION")]);
    move_it(&w, owner, id, Some(JANUARY), FEBRUARY)
        .await
        .unwrap();

    // December, made now, does not pay it; January has no run yet.
    source(&w, "LIVE").await;
    let december = run_of(&w, DECEMBER).await;
    let slip = payslip(&w, december, w.absent).await;
    assert_eq!(line(&slip, DIFFERENCE), None);
    let found = all_open(&w).await.items;
    let waits = (NoRun, Some(20_000), Some(JANUARY), None);
    assert_eq!(found.iter().map(told).collect::<Vec<_>>(), [waits]);
    send(&w, december).await.unwrap();
    approve_and_lock(&w, december).await.unwrap();

    // January takes it, also once it is sent; locked, it has paid it.
    let january = run_of(&w, JANUARY).await;
    let slip = payslip(&w, january, w.absent).await;
    assert_eq!(line(&slip, DIFFERENCE), Some((None, 20_000)));
    send(&w, january).await.unwrap();
    for to in [Some(FEBRUARY), None] {
        let error = move_it(&w, owner, id, to, JANUARY).await.unwrap_err();
        assert_eq!(refusal(&error), [("difference_id", "IN_RUN")], "{to:?}");
    }
    approve_and_lock(&w, january).await.unwrap();
    for to in [Some(FEBRUARY), None] {
        let error = move_it(&w, owner, id, to, JANUARY).await.unwrap_err();
        assert_eq!(
            refusal(&error),
            [("difference_id", "ALREADY_PAID")],
            "{to:?}"
        );
    }
    assert!(all_open(&w).await.items.is_empty());
    w.db.drop_database().await;
}

/// One against him is settled outside payroll, for example in his final settlement: no salary takes it, and the other
/// difference of the month keeps its amount, also after it went to another salary.
#[tokio::test]
async fn an_added_difference_settled_outside_is_taken_by_no_salary() {
    let w = world().await;
    confirm(&w).await;
    paid_november(&w).await;
    let difference = he_was_there(&w).await;
    let for_him = difference.0;
    add_to_december(&w, difference).await;
    approved_leave(&w, w.absent, "unpaid", nov(10), nov(10)).await;
    let against = add_difference(&w, w.absent).await;
    assert!(against.against_employee);
    w.clock
        .set(Utc.with_ymd_and_hms(2027, 2, 2, 9, 0, 0).unwrap());
    let amounts = async || {
        let items = all_open(&w).await.items;
        let amount = |item: &OpenAttendanceDifference| item.amount.map(|a| a.halalas());
        let found: Vec<(Uuid, Option<i64>)> = items
            .iter()
            .map(|item| (item.difference_id, amount(item)))
            .collect();
        found
    };
    let before = amounts().await;
    assert_eq!(before.len(), 2);
    assert!(before.iter().all(|(_, amount)| amount.is_some()));

    // The one for him goes to January: no amount moves.
    let owner = &w.owner;
    move_it(&w, owner, for_him, Some(JANUARY), DECEMBER)
        .await
        .unwrap();
    assert_eq!(amounts().await, before);

    // Settled outside needs a reason; then it is closed, and the decision stays.
    let input = SheetDifferenceMoveInput {
        salary_month: None,
        settled_outside: true,
        reason: None,
        expected_month: DECEMBER.to_owned(),
    };
    let error = sheet::move_difference(&w.time, &caller(owner), &meta(), against.id, &input)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    assert_eq!(
        (
            error.details[0].field.as_str(),
            error.details[0].code.as_str()
        ),
        ("reason", "REQUIRED")
    );
    let settled = move_it(&w, owner, against.id, None, DECEMBER)
        .await
        .unwrap();
    assert_eq!(settled.status, SheetDifferenceStatus::SettledOutside);
    assert_eq!(
        (settled.added_to_month.as_deref(), settled.reason.as_deref()),
        (None, Some(REASON))
    );
    assert_eq!(settled.decided_at, against.decided_at);
    assert!(settled.open_months.is_empty());
    let left: Vec<_> = before
        .iter()
        .filter(|(id, _)| *id == for_him)
        .copied()
        .collect();
    assert_eq!(amounts().await, left);
    let error = move_it(&w, owner, against.id, Some(JANUARY), DECEMBER)
        .await
        .unwrap_err();
    assert_eq!(refusal(&error), [("difference_id", "NOT_ADDED")]);

    // Neither December nor January takes it; January pays the one for him.
    source(&w, "LIVE").await;
    let december = run_of(&w, DECEMBER).await;
    let slip = payslip(&w, december, w.absent).await;
    assert_eq!(line(&slip, DIFFERENCE), None);
    let january = run_of(&w, JANUARY).await;
    let slip = payslip(&w, january, w.absent).await;
    assert_eq!(line(&slip, DIFFERENCE), Some((None, 20_000)));
    w.db.drop_database().await;
}

/// The SQLSTATE of a statement on the difference `$1`, run as the application; None when it is accepted.
async fn stored(w: &World, statement: &'static str, id: Uuid) -> Option<String> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let done = sqlx::query(statement).bind(id).execute(&mut *tx).await;
    match done {
        Ok(_) => {
            tx.commit().await.unwrap();
            None
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            let code = error.as_database_error().and_then(|db| db.code());
            Some(code.map(std::borrow::Cow::into_owned).unwrap_or_default())
        }
    }
}

/// Migration 0065: the database lets an ADDED difference go to another open sheet or be settled outside, and refuses
/// every other change of it, and every change of a settled one.
#[tokio::test]
async fn the_database_changes_an_added_difference_in_two_ways_only() {
    let w = world().await;
    confirm(&w).await;
    paid_november(&w).await;
    let difference = he_was_there(&w).await;
    let id = difference.0;
    add_to_december(&w, difference).await;
    let check = Some("23514".to_owned());
    let refused = [
        "UPDATE time_sheet_differences SET day_after = day_after || '{\"late_minutes\": 1}' WHERE id = $1",
        "UPDATE time_sheet_differences SET decided_at = now() - interval '1 day' WHERE id = $1",
        "UPDATE time_sheet_differences SET reason = 'Another reason' WHERE id = $1",
        "UPDATE time_sheet_differences SET status = 'IGNORED', settled_sheet_id = NULL, reason = 'Synthetic' WHERE id = $1",
        "UPDATE time_sheet_differences SET status = 'PENDING', settled_sheet_id = NULL, decided_at = NULL, \
         decided_by_membership_id = NULL WHERE id = $1",
        // The confirmed sheet of November, the month of the day itself.
        "UPDATE time_sheet_differences d SET settled_sheet_id = v.sheet_id FROM time_sheet_versions v \
         WHERE v.id = d.version_id AND d.id = $1",
        "UPDATE time_sheet_differences SET status = 'SETTLED_OUTSIDE', settled_sheet_id = NULL, reason = NULL WHERE id = $1",
    ];
    for statement in refused {
        assert_eq!(stored(&w, statement, id).await, check, "{statement}");
    }
    // An open sheet of January of the same legal entity.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO time_sheets (tenant_id, legal_entity_id, month) VALUES ($1, $2, DATE '2027-01-01') \
         ON CONFLICT DO NOTHING",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.entity)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let to_january = "UPDATE time_sheet_differences SET settled_sheet_id = \
        (SELECT id FROM time_sheets WHERE month = DATE '2027-01-01') WHERE id = $1";
    assert_eq!(stored(&w, to_january, id).await, None);
    assert_eq!(
        stored(&w, to_january, id).await,
        check,
        "the same sheet again"
    );
    let outside = "UPDATE time_sheet_differences SET status = 'SETTLED_OUTSIDE', settled_sheet_id = NULL, \
        reason = 'Paid in the final settlement' WHERE id = $1";
    assert_eq!(stored(&w, outside, id).await, None);
    let again = "UPDATE time_sheet_differences SET reason = 'Something else' WHERE id = $1";
    assert_eq!(stored(&w, again, id).await, check, "settled");
    w.db.drop_database().await;
}

// --- T-0244 S6: the sheet reviewed by the company's approval chain -------------------------------------

const REVIEW_REQUESTS: &str = "SELECT count(*) FROM approval_requests r \
     JOIN approval_request_types t ON t.tenant_id = r.tenant_id AND t.id = r.request_type_id \
     WHERE r.tenant_id = $1 AND t.code = 'attendance_review'";

/// The company sends its monthly sheets through its approval chain.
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

async fn review_requests(w: &World) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let count = sqlx::query_scalar(REVIEW_REQUESTS)
        .bind(w.tenant.tenant_id.as_uuid())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    count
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

/// Sending `run` is refused because the sheet of its month is not confirmed, also right after a new
/// calculation, which stays a trial.
async fn stays_a_trial(w: &World, run: Uuid, why: &str) {
    calculate(w, run).await;
    assert_eq!(block(w, run).await.state, RunAttendanceState::Open, "{why}");
    let trial = payslip(w, run, w.absent).await;
    assert!(warns(&trial, "ATTENDANCE_NOT_CONFIRMED"), "{why}");
    let error = send(w, run).await.unwrap_err();
    not_confirmed(&error, why);
    let stored = payroll::runs::get(&w.module, &caller(&w.hr), run)
        .await
        .unwrap();
    assert_eq!(stored.status, RunStatus::Calculated, "{why}");
}

/// T-0244 S6 acceptance: with the setting on, a sheet that waits for its chain is not confirmed for pay. The
/// run is a trial and is not sent; a returned review leaves the sheet open; only the approval lets the run
/// through, and only after it was calculated from the approved sheet.
#[tokio::test]
async fn a_run_is_not_sent_before_the_chain_approved_the_sheet() {
    let w = world().await;
    review_by_chain(&w).await;
    let run = run_of(&w, MONTH).await;
    stays_a_trial(&w, run, "open sheet").await;

    // Confirmed by HR's click, but the chain has not answered: the numbers hold, pay waits.
    confirm(&w).await;
    let first = review_of(&w).await.expect("sent for review");
    // A run calculated before the confirmation is not sent either, without a new calculation.
    let error = send(&w, run).await.unwrap_err();
    not_confirmed(&error, "");
    stays_a_trial(&w, run, "in review").await;
    // The trial already shows the days the reviewers read: one absent day of 200.00.
    let trial = payslip(&w, run, w.absent).await;
    assert_eq!(line(&trial, "ABSENCE"), Some((Some(1), 20_000)));

    // Returned for changes: the sheet is open again and the run stays a trial.
    answer(&w, &w.hr, first, Decision::Return).await;
    decisions_applied(&w).await;
    let read = sheet::sheet(&w.time, &caller(&w.owner), w.entity, MONTH)
        .await
        .unwrap();
    assert_eq!(read.status, sheet::SheetStatus::Open);
    assert_eq!(read.review_request_id, None);
    stays_a_trial(&w, run, "returned").await;

    // Confirmed again = a new request; the chain approves it.
    confirm(&w).await;
    let second = review_of(&w).await.expect("sent for review again");
    assert_ne!(second, first);
    stays_a_trial(&w, run, "in review again").await;
    answer(&w, &w.hr, second, Decision::Approve).await;
    decisions_applied(&w).await;
    assert_eq!(review_of(&w).await, None);

    // The run was calculated as a trial: it is calculated from the approved sheet before it is sent.
    assert_eq!(block(&w, run).await.state, RunAttendanceState::Changed);
    let error = send(&w, run).await.unwrap_err();
    assert_eq!(refusal(&error), [("run", "ATTENDANCE_CHANGED")]);
    calculate(&w, run).await;
    let shown = block(&w, run).await;
    assert_eq!(shown.state, RunAttendanceState::Used);
    assert_eq!(shown.sheets[0].version_no, Some(2));
    let absent = payslip(&w, run, w.absent).await;
    assert!(!warns(&absent, "ATTENDANCE_NOT_CONFIRMED"));
    assert_eq!(line(&absent, "ABSENCE"), Some((Some(1), 20_000)));
    let extra = payslip(&w, run, w.extra).await;
    assert_eq!(line(&extra, "OVERTIME"), Some((Some(120), 7_083)));
    let sent = send(&w, run).await.unwrap();
    assert_eq!(sent.status, RunStatus::Reviewed);
    assert_eq!(review_requests(&w).await, 2);
    w.db.drop_database().await;
}

/// The setting is off unless the company turns it on: one confirmation, no request, and the run is sent after
/// its calculation, as before T-0244 S6.
#[tokio::test]
async fn without_the_review_setting_one_confirmation_lets_the_run_through() {
    let w = world().await;
    let run = run_of(&w, MONTH).await;
    let error = send(&w, run).await.unwrap_err();
    not_confirmed(&error, "");

    confirm(&w).await;
    assert_eq!(review_of(&w).await, None);
    assert_eq!(review_requests(&w).await, 0);
    assert_eq!(block(&w, run).await.state, RunAttendanceState::Changed);
    calculate(&w, run).await;
    let shown = block(&w, run).await;
    assert_eq!(shown.state, RunAttendanceState::Used);
    assert_eq!(shown.sheets[0].version_no, Some(1));
    let sent = send(&w, run).await.unwrap();
    assert_eq!(sent.status, RunStatus::Reviewed);
    w.db.drop_database().await;
}

/// The chain is the company's own: with two steps the sheet is confirmed for pay only after the second one.
#[tokio::test]
async fn a_two_step_chain_lets_the_run_through_after_its_last_step_only() {
    let w = world().await;
    review_by_chain(&w).await;
    // The company's chain: its HR administrators, then one person it named.
    let second_reviewer = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::Manager,
    )
    .await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    approvals::config::ensure_builtin_type(&mut tx, &sheet::review_type())
        .await
        .unwrap();
    let type_id: Uuid = sqlx::query_scalar(
        "SELECT id FROM approval_request_types WHERE tenant_id = $1 AND code = 'attendance_review'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let step = |actor, role: Option<&str>, member| approvals::chain::StepSpec {
        actor,
        membership_id: member,
        role_code: role.map(str::to_owned),
        manager_level: None,
        sla_days: 2,
        on_timeout: approvals::chain::OnTimeout::Escalate,
        if_no_actor: None,
        reassign_to_membership_id: None,
    };
    let chain = approvals::config::ChainInput {
        name: "HR, then a second reviewer".into(),
        priority: 10,
        condition: None,
        steps: vec![
            step(approvals::chain::StepActor::Role, Some("hr_admin"), None),
            step(
                approvals::chain::StepActor::Person,
                None,
                Some(second_reviewer.membership_id),
            ),
        ],
        active: true,
    };
    approvals::config::create_chain(
        &w.time.approvals,
        &caller(&w.owner),
        &meta(),
        type_id,
        &chain,
    )
    .await
    .unwrap();

    let run = run_of(&w, MONTH).await;
    confirm(&w).await;
    let request = review_of(&w).await.expect("sent for review");
    stays_a_trial(&w, run, "no step answered").await;

    answer(&w, &w.hr, request, Decision::Approve).await;
    decisions_applied(&w).await;
    assert_eq!(review_of(&w).await, Some(request));
    stays_a_trial(&w, run, "first step only").await;

    answer(&w, &second_reviewer, request, Decision::Approve).await;
    decisions_applied(&w).await;
    assert_eq!(review_of(&w).await, None);
    let error = send(&w, run).await.unwrap_err();
    assert_eq!(refusal(&error), [("run", "ATTENDANCE_CHANGED")]);
    calculate(&w, run).await;
    assert_eq!(block(&w, run).await.state, RunAttendanceState::Used);
    let sent = send(&w, run).await.unwrap();
    assert_eq!(sent.status, RunStatus::Reviewed);
    w.db.drop_database().await;
}

/// PR #879 review, blocking point: the person who sent the sheet cannot get it past the pay gate alone. A late
/// day of a sheet in review is not settled (409 IN_REVIEW), so nothing of it is added to a salary; after he
/// takes his request back the sheet is open and the run stays a trial. Confirmed and approved again, the day
/// is in the sheet itself and is paid once: no absence, and no difference in any salary.
#[tokio::test]
async fn a_cancelled_review_never_lets_the_run_through_whatever_was_tried_meanwhile() {
    let w = world().await;
    review_by_chain(&w).await;
    let run = run_of(&w, MONTH).await;
    confirm(&w).await;
    let request = review_of(&w).await.expect("sent for review");

    // He was there on Sun 8 after all: a difference against the version under review.
    let (difference, facts_key) = he_was_there(&w).await;
    for action in [
        SheetDifferenceAction::Add,
        SheetDifferenceAction::SettleOutside,
    ] {
        let input = SheetDifferenceInput {
            action,
            accepted_minutes: None,
            reason: (action != SheetDifferenceAction::Add).then(|| REASON.to_owned()),
            facts_key: facts_key.clone(),
            salary_month: None,
        };
        let error =
            sheet::decide_difference(&w.time, &caller(&w.owner), &meta(), difference, &input)
                .await
                .unwrap_err();
        assert_eq!(refusal(&error), [("difference_id", "IN_REVIEW")]);
    }

    // The sender takes the request back before anybody looked.
    let cancel = approvals::requests::CancelInput { comment: None };
    approvals::requests::cancel(
        &w.time.approvals,
        &caller(&w.owner),
        &meta(),
        request,
        &cancel,
    )
    .await
    .unwrap();
    decisions_applied(&w).await;
    let read = sheet::sheet(&w.time, &caller(&w.owner), w.entity, MONTH)
        .await
        .unwrap();
    assert_eq!(read.status, sheet::SheetStatus::Open);
    assert_eq!(read.review_request_id, None);
    stays_a_trial(&w, run, "cancelled by the sender").await;

    // Confirmed again and approved by the chain: the day is in the sheet.
    confirm(&w).await;
    let second = review_of(&w).await.expect("sent for review again");
    stays_a_trial(&w, run, "in review again").await;
    answer(&w, &w.hr, second, Decision::Approve).await;
    decisions_applied(&w).await;
    let error = send(&w, run).await.unwrap_err();
    assert_eq!(refusal(&error), [("run", "ATTENDANCE_CHANGED")]);
    calculate(&w, run).await;
    assert_eq!(block(&w, run).await.state, RunAttendanceState::Used);
    let absent = payslip(&w, run, w.absent).await;
    assert_eq!(line(&absent, "ABSENCE"), None);
    assert_eq!(line(&absent, DIFFERENCE), None);
    assert!(!warns(&absent, "ATTENDANCE_NOT_CONFIRMED"));
    // Nothing of November was added to a salary or waits.
    for status in [
        SheetDifferenceStatus::Added,
        SheetDifferenceStatus::SettledOutside,
        SheetDifferenceStatus::Pending,
    ] {
        let filter = DifferenceFilter {
            legal_entity_id: w.entity,
            status,
            month: None,
            added_to_month: None,
        };
        let page = PageRequest::new(None, None).unwrap();
        let found = sheet::differences(&w.time, &caller(&w.owner), &filter, &page)
            .await
            .unwrap()
            .items;
        assert!(found.is_empty(), "{status:?}: {found:?}");
    }
    let sent = send(&w, run).await.unwrap();
    assert_eq!(sent.status, RunStatus::Reviewed);
    w.db.drop_database().await;
}

/// q852-4 (T-0250): whether the month HR added a difference to has passed is judged by the pay group that held the
/// employee in THAT month. He is in the default group in December and moves to the branch group from January. The
/// branch group skips its (empty) December, the default group has not run December yet: the branch group's January
/// must not take the difference early. The default group's December pays it, once.
#[tokio::test]
async fn a_difference_waits_for_the_month_of_the_group_that_held_the_employee() {
    use payroll::month_order::PayrollRunSkipInput;
    use payroll::pay_groups::{self, PayGroupInput, PayGroupMemberInput, PayGroupRunInput};
    let w = world().await;
    let hr = caller(&w.hr);
    confirm(&w).await;
    paid_november(&w).await;
    let found = he_was_there(&w).await;
    w.clock
        .set(Utc.with_ymd_and_hms(2027, 2, 2, 9, 0, 0).unwrap());
    source(&w, "LIVE").await;
    add_to_december(&w, found).await;

    let branch = pay_groups::create(
        &w.module,
        &hr,
        &meta(),
        &PayGroupInput {
            legal_entity_id: w.entity,
            name_ar: "مجموعة الفرع".into(),
            name_en: None,
        },
    )
    .await
    .unwrap()
    .id;
    let moved = PayGroupMemberInput {
        employee_id: w.absent,
        from_month: JANUARY.into(),
        expected_pay_group_id: None,
    };
    pay_groups::place(&w.module, &hr, &meta(), branch, &moved)
        .await
        .unwrap();
    let branch_run = async |month: &str| {
        let input = PayGroupRunInput {
            month: month.into(),
            is_trial: false,
        };
        pay_groups::create_run(&w.module, &hr, &meta(), branch, &input)
            .await
            .unwrap()
            .id
    };
    // The branch group has nobody in December and skips it.
    let branch_december = branch_run(DECEMBER).await;
    let skip = PayrollRunSkipInput {
        reason: "Nobody in this group yet".into(),
        wages_paid_outside: false,
    };
    payroll::month_order::skip(&w.module, &hr, &meta(), branch_december, &skip)
        .await
        .unwrap();

    // Its January pays him, but December of HIS group in December (the default group) has not passed.
    let branch_january = branch_run(JANUARY).await;
    calculate(&w, branch_january).await;
    let early = payslip(&w, branch_january, w.absent).await;
    assert_eq!(line(&early, DIFFERENCE), None, "taken a month early");

    // The default group's December takes it, as HR said.
    let december = run_of(&w, DECEMBER).await;
    let slip = payslip(&w, december, w.absent).await;
    assert_eq!(line(&slip, DIFFERENCE), Some((None, 20_000)));
    send(&w, december).await.unwrap();
    approve_and_lock(&w, december).await.unwrap();
    calculate(&w, branch_january).await;
    let after = payslip(&w, branch_january, w.absent).await;
    assert_eq!(line(&after, DIFFERENCE), None, "paid once");
    w.db.drop_database().await;
}

/// q852-4, the other way: the group that held him in December skipped December, so the month has passed for him and
/// the next run that pays him takes the difference, also when that is the run of another group.
#[tokio::test]
async fn a_difference_of_a_passed_month_is_taken_by_his_new_group() {
    use payroll::month_order::PayrollRunSkipInput;
    use payroll::pay_groups::{self, PayGroupInput, PayGroupMemberInput, PayGroupRunInput};
    let w = world().await;
    let hr = caller(&w.hr);
    confirm(&w).await;
    paid_november(&w).await;
    let found = he_was_there(&w).await;
    w.clock
        .set(Utc.with_ymd_and_hms(2027, 2, 2, 9, 0, 0).unwrap());
    source(&w, "LIVE").await;
    add_to_december(&w, found).await;
    let branch = pay_groups::create(
        &w.module,
        &hr,
        &meta(),
        &PayGroupInput {
            legal_entity_id: w.entity,
            name_ar: "مجموعة الفرع".into(),
            name_en: None,
        },
    )
    .await
    .unwrap()
    .id;
    let moved = PayGroupMemberInput {
        employee_id: w.absent,
        from_month: JANUARY.into(),
        expected_pay_group_id: None,
    };
    pay_groups::place(&w.module, &hr, &meta(), branch, &moved)
        .await
        .unwrap();
    let input = PayrollRunInput {
        legal_entity_id: w.entity,
        month: DECEMBER.into(),
    };
    let december = payroll::runs::create(&w.module, &hr, &meta(), &input)
        .await
        .unwrap()
        .id;
    let skip = PayrollRunSkipInput {
        reason: "Paid outside this system".into(),
        wages_paid_outside: true,
    };
    payroll::month_order::skip(&w.module, &hr, &meta(), december, &skip)
        .await
        .unwrap();

    let input = PayGroupRunInput {
        month: JANUARY.into(),
        is_trial: false,
    };
    let branch_january = pay_groups::create_run(&w.module, &hr, &meta(), branch, &input)
        .await
        .unwrap()
        .id;
    calculate(&w, branch_january).await;
    let slip = payslip(&w, branch_january, w.absent).await;
    assert_eq!(line(&slip, DIFFERENCE), Some((None, 20_000)));
    w.db.drop_database().await;
}

/// q999-9: a day that turned out to be worked gives back what it took. In a month that does not pay the allowance that is
/// 6 000 / 30, not 6 600 / 30.
#[tokio::test]
async fn a_difference_of_a_reduced_month_gives_back_what_the_day_took() {
    let w = world().await;
    let owner = caller(&w.owner);
    let from = CivilDate::from_ymd(2026, 1, 1).unwrap();
    part_month::transport_only_in_a_full_month(&w.module, &owner, w.absent, from).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for statement in [
        "UPDATE employees SET hire_date = DATE '2026-11-05' WHERE id = $1",
        "UPDATE contracts SET start_date = DATE '2026-11-05' WHERE employee_id = $1",
    ] {
        sqlx::query(statement)
            .bind(w.absent)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    confirm(&w).await;
    let november = paid_november(&w).await;
    let paid = payslip(&w, november, w.absent).await;
    assert_eq!(line(&paid, "TRANSPORT"), None);
    assert_eq!(line(&paid, "ABSENCE"), Some((Some(1), 20_000)));
    let rates = paid.facts.attendance.unwrap().rates.unwrap();
    assert_eq!(
        (rates.monthly_wage, rates.days_wage),
        (660_000, Some(600_000))
    );

    for (hour, direction) in [(8, PunchDirection::In), (17, PunchDirection::Out)] {
        let input = PunchInput {
            employee_id: w.absent,
            punched_at: Timestamp::from_datetime(instant(8, hour, 0)),
            direction,
            note: None,
        };
        attendance::punches::create(&w.time, &owner, &meta(), &input)
            .await
            .unwrap();
    }
    add_difference(&w, w.absent).await;
    let december = run_of(&w, "2026-12").await;
    let slip = payslip(&w, december, w.absent).await;
    assert_eq!(line(&slip, DIFFERENCE).map(|found| found.1), Some(20_000));
    w.db.drop_database().await;
}

/// How the overtime of the sheets is paid from now on, for the pay group of `run`.
async fn overtime_goes(w: &World, run: Uuid, way: payroll::item_settings::PaymentWay) {
    let hr = caller(&w.hr);
    let group = payroll::runs::get(&w.module, &hr, run)
        .await
        .unwrap()
        .pay_group_id;
    let items = payroll::attendance_items::list(&w.module, &hr, Some(group))
        .await
        .unwrap()
        .items;
    let now = items.iter().find(|item| item.code == "OVERTIME").unwrap();
    let input = payroll::attendance_items::AttendanceItemInput {
        expected_version: now.version,
        payment_way: Some(Some(way)),
        ..Default::default()
    };
    payroll::attendance_items::set(&w.module, &hr, &meta(), "OVERTIME", Some(group), &input)
        .await
        .unwrap();
}

/// The operator's check of T-0188.
const FACT_CHECK: &str = include_str!("../../../bins/api/ops/builtin_request_facts.sql");

/// Bonuses that are paid by hand outside `run`, one per person.
async fn bonus_by_hand(w: &World, run: Uuid, people: &[(Uuid, i64)]) {
    use payroll::item_settings::{PayItemSettingInput, PaymentWay, get, set};
    use payroll::pay_items::PayItemKind::Addition;
    let hr = caller(&w.hr);
    let now = get(&w.module, &hr, Addition, "BONUS", None).await.unwrap();
    let input = PayItemSettingInput {
        expected_version: now.version,
        enabled: Some(Some(now.enabled)),
        payment_way: Some(PaymentWay::OutsideRun),
        ..Default::default()
    };
    set(&w.module, &hr, &meta(), (Addition, "BONUS"), None, &input)
        .await
        .unwrap();
    for (person, amount) in people {
        let input = RunEntryInput {
            code: Some("BONUS".into()),
            amount: Some(Money::from_halalas(*amount)),
            idempotency_key: Some(Uuid::now_v7()),
            ..by_hand(*person, EntryKind::Addition, (None, None))
        };
        add(w, run, &input).await;
    }
}

/// (code, minutes, halalas) of what E2 gets by hand.
async fn by_hand_of_extra(w: &World, run: Uuid) -> Vec<(String, Option<i64>, i64)> {
    let outside = payslip(w, run, w.extra).await.facts.outside_run;
    let rows = outside.into_iter();
    rows.map(|one| (one.code, one.minutes, one.amount))
        .collect()
}

/// T-0280 S3o: the overtime of the sheets follows the pay group at the calculation only. A run that was sent or locked keeps its
/// way whatever is stated later, and a later change of the sheet is settled the same way.
#[tokio::test]
async fn overtime_of_the_sheet_goes_the_way_its_run_was_calculated_with() {
    use payroll::item_settings::PaymentWay::{InRun, OutsideRun};
    let w = world().await;
    confirm(&w).await;
    let november = run_of(&w, MONTH).await;
    let two_hours = Some((Some(120), 7_083));
    let in_salary = async |run| line(&payslip(&w, run, w.extra).await, "OVERTIME");
    let outdated = async |run| {
        let run = payroll::runs::get(&w.module, &caller(&w.hr), run).await;
        run.unwrap().needs_recalculation
    };
    assert_eq!(in_salary(november).await, two_hours);
    let net = payslip(&w, november, w.extra).await.net_amount.halalas();

    // Stated: the run asks for a calculation, and only that changes it.
    overtime_goes(&w, november, OutsideRun).await;
    assert!(outdated(november).await);
    assert_eq!(in_salary(november).await, two_hours);
    assert!(by_hand_of_extra(&w, november).await.is_empty());
    calculate(&w, november).await;
    let by_hand = vec![("OVERTIME".to_owned(), Some(120), 7_083)];
    assert_eq!(in_salary(november).await, None);
    assert_eq!(by_hand_of_extra(&w, november).await, by_hand);
    let without = payslip(&w, november, w.extra).await.net_amount.halalas();
    assert_eq!(net - without, 7_083);

    // Sent, then locked: what is stated now does not reach it.
    send(&w, november).await.unwrap();
    overtime_goes(&w, november, InRun).await;
    assert!(!outdated(november).await);
    approve_and_lock(&w, november).await.unwrap();
    overtime_goes(&w, november, OutsideRun).await;
    overtime_goes(&w, november, InRun).await;
    assert!(!outdated(november).await);
    assert_eq!(in_salary(november).await, None);
    assert_eq!(by_hand_of_extra(&w, november).await, by_hand);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let kept: String =
        sqlx::query_scalar("SELECT sheet_overtime_way FROM payroll_runs WHERE id = $1")
            .bind(november)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(kept, "OUTSIDE_RUN");

    // He was on sick leave that day: the two hours are no longer right. They were handed over, so the salary of December takes
    // nothing for them although overtime is paid in the run by then.
    approved_leave(&w, w.extra, "sick", nov(12), nov(12)).await;
    let owner = caller(&w.owner);
    let filter = DifferenceFilter {
        legal_entity_id: w.entity,
        status: SheetDifferenceStatus::Pending,
        month: None,
        added_to_month: None,
    };
    let page = PageRequest::new(None, None).unwrap();
    let waiting = sheet::differences(&w.time, &owner, &filter, &page)
        .await
        .unwrap()
        .items;
    assert_eq!(waiting.len(), 1);
    // q1127-1: his settlement and the list would say 0 and no more; the figure by hand stands beside it.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let his = open_differences::sum_of_person(&mut tx, w.extra)
        .await
        .unwrap()
        .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!((his.count, his.without_amount), (1, 0));
    assert_eq!((his.to_pay.halalas(), his.to_take.halalas()), (0, 0));
    assert_eq!(his.by_hand_to_pay, None);
    assert_eq!(his.by_hand_to_take, Some(Money::from_halalas(-7_083)));
    assert_eq!(all_open(&w).await.sum, his);
    add_difference(&w, w.extra).await;
    let december = run_of(&w, "2026-12").await;
    assert_eq!(in_salary(december).await, None);
    assert_eq!(
        line(&payslip(&w, december, w.extra).await, DIFFERENCE),
        None
    );
    assert_eq!(
        by_hand_of_extra(&w, december).await,
        [(DIFFERENCE.to_owned(), None, -7_083)]
    );
    // The run says it beside the differences of the salary.
    let seen = payroll::run_attendance::of_run(&w.module, &caller(&w.hr), december)
        .await
        .unwrap();
    let only = seen.differences.iter().map(|one| (one.amount, one.by_hand));
    assert_eq!(only.collect::<Vec<_>>(), [(0, Some(-7_083))]);

    // q1047-7: locked, the amount below zero is listed and is no money to hand over: in no sum, and it cannot be recorded.
    // December is paid from live attendance here, so it is sent without a sheet.
    source(&w, "LIVE").await;
    // s3m4-1: he also gets 300.00 by hand, and somebody else 200.00. The 70.83 too much are taken off neither.
    bonus_by_hand(&w, december, &[(w.extra, 30_000), (w.absent, 20_000)]).await;
    calculate(&w, december).await;
    let sheet = payroll::columns::run_columns(&w.module, &caller(&w.hr), december)
        .await
        .unwrap();
    let halalas = |row: &payroll::columns::RunRowTotals| {
        let both = (row.outside_run.halalas(), row.outside_run_excess.halalas());
        (row.employee_id, both)
    };
    let of_people: std::collections::HashMap<_, _> = sheet.rows.iter().map(halalas).collect();
    assert_eq!(of_people[&w.extra], (30_000, 7_083));
    assert_eq!(of_people[&w.absent], (20_000, 0));
    assert_eq!(sheet.outside_run_total.halalas(), 50_000);
    assert_eq!(sheet.outside_run_excess.halalas(), 7_083);
    let summary =
        payroll::summary::summary(&w.module, &caller(&w.hr), december, &Default::default())
            .await
            .unwrap();
    assert_eq!(
        (summary.outside_run, summary.outside_run_excess),
        (
            Some(sheet.outside_run_total),
            Some(sheet.outside_run_excess)
        )
    );
    send(&w, december).await.unwrap();
    let last = approve_and_lock(&w, december).await.unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let facts: serde_json::Value =
        sqlx::query_scalar("SELECT facts FROM approval_requests WHERE id = $1")
            .bind(last.approval_request_id.unwrap())
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(facts["outside_run_people"], 2);
    assert_eq!(facts["outside_run_total"], 50_000);
    assert_eq!(facts["outside_run_excess_people"], 1);
    assert_eq!(facts["outside_run_excess"], 7_083);
    // The operator's check knows these figures: the request is not listed as one with facts nobody sends.
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let not_right: Vec<Uuid> = sqlx::query(FACT_CHECK)
        .fetch_all(&mut *tx)
        .await
        .unwrap()
        .iter()
        .map(|row| sqlx::Row::get(row, "request_id"))
        .collect();
    tx.rollback().await.unwrap();
    assert!(!not_right.contains(&last.approval_request_id.unwrap()));
    let listed = outside_payments::list(&w.module, &owner, december)
        .await
        .unwrap();
    let below = |one: &&outside_payments::OutsidePaymentItem| one.amount.halalas() <= 0;
    let only = listed.items.iter().filter(below).map(|one| {
        let actions = one.allowed_actions.len();
        (one.code.as_str(), one.amount.halalas(), one.status, actions)
    });
    assert_eq!(
        only.collect::<Vec<_>>(),
        [(DIFFERENCE, -7_083, OutsidePaymentStatus::NothingToPay, 0)]
    );
    let sum = |sum: outside_payments::OutsidePaymentSum| (sum.items, sum.amount.halalas());
    assert_eq!((sum(listed.due), sum(listed.paid)), ((2, 50_000), (0, 0)));
    let input = OutsidePaymentInput {
        items: vec![OutsidePaymentTarget {
            employee_id: w.extra,
            code: DIFFERENCE.to_owned(),
            expected_amount: Money::from_halalas(-7_083),
        }],
        paid_on: CivilDate::from_ymd(2026, 12, 1).unwrap(),
        reference: None,
        idempotency_key: Uuid::now_v7(),
    };
    let error = outside_payments::record(&w.module, &owner, &meta(), december, &input)
        .await
        .unwrap_err();
    assert_eq!(refusal(&error), [("items[0]", "NOTHING_TO_PAY")]);
    w.db.drop_database().await;
}

/// A new basic salary from 1 November, which is closed, as the owner saves it after looking at what it owes.
async fn raised(w: &World, employee: Uuid, basic: i64) -> EmployeeSalaryChangePreview {
    raised_from(w, employee, nov(1), basic).await.0
}

/// The same from any day, with what saving it answered.
async fn raised_from(
    w: &World,
    employee: Uuid,
    from: NaiveDate,
    basic: i64,
) -> (EmployeeSalaryChangePreview, Vec<RecordedSalaryDifference>) {
    let input = raise_form(w, employee, from, basic).await;
    let shown = looked_at(w, employee, &input).await;
    let input = EmployeeSalaryChangeInput {
        check: Some(shown.check.clone()),
        ..input
    };
    let saved = salary::change(&w.module, &caller(&w.owner), &meta(), employee, &input)
        .await
        .unwrap();
    (shown, saved.differences)
}

async fn looked_at(
    w: &World,
    employee: Uuid,
    input: &EmployeeSalaryChangeInput,
) -> EmployeeSalaryChangePreview {
    salary_preview::preview(&w.module, &caller(&w.owner), employee, input)
        .await
        .unwrap()
}

async fn raise_form(
    w: &World,
    employee: Uuid,
    from: NaiveDate,
    basic: i64,
) -> EmployeeSalaryChangeInput {
    let owner = caller(&w.owner);
    let from = CivilDate::from_naive(from);
    let now = salary::salary_on(&w.module, &owner, employee, Some(from))
        .await
        .unwrap();
    EmployeeSalaryChangeInput {
        effective_from: from,
        basic_salary: Money::from_halalas(basic),
        housing_allowance: now.housing_allowance,
        other_allowances: now.other_allowances,
        allowances: Vec::new(),
        reason: "Synthetic reason".to_owned(),
        expected_version: now.version,
        keep_later_changes: false,
        check: None,
        kind: None,
        past_not_paid: None,
    }
}

/// T-0280 S7: a day of a closed month changes after a raise reached back over it. Given back or taken, it has the price of the
/// new pay: 7,500.00 a month is 250.00 a day, and it was 200.00.
#[tokio::test]
async fn a_day_that_changes_after_a_raise_has_the_price_of_the_new_pay() {
    let w = world().await;
    confirm(&w).await;
    let november = paid_november(&w).await;
    for employee in [w.absent, w.refused] {
        let shown = raised(&w, employee, 650_000).await;
        assert_eq!(shown.months.len(), 1);
        assert!(shown.total.halalas() > 0);
    }
    let paid = payslip(&w, november, w.absent).await;
    // He was there: the absence comes back at what it takes now.
    let change = he_was_there(&w).await;
    add_to_december(&w, change).await;
    // And a day of leave without pay that was not known.
    approved_leave(&w, w.refused, "unpaid", nov(8), nov(8)).await;
    add_difference(&w, w.refused).await;

    let december = run_of(&w, "2026-12").await;
    let of = async |employee| line(&payslip(&w, december, employee).await, DIFFERENCE);
    assert_eq!(of(w.absent).await, Some((None, 25_000)));
    assert_eq!(
        waits(&payslip(&w, december, w.refused).await),
        [(DIFFERENCE, 25_000, CarryReason::ConsentMissing)]
    );
    consent(&w, december, w.refused, -25_000).await.unwrap();
    calculate(&w, december).await;
    assert_eq!(of(w.refused).await, Some((None, 25_000)));
    assert_eq!(payslip(&w, november, w.absent).await, paid);
    w.db.drop_database().await;
}

/// The other order: a salary settled the day at the old pay, then the raise comes. The raise itself pays what the day is worth
/// more, and the next raise starts from there.
#[tokio::test]
async fn a_raise_prices_the_days_again_that_a_salary_settled_before_it() {
    let w = world().await;
    confirm(&w).await;
    paid_november(&w).await;
    let change = he_was_there(&w).await;
    add_to_december(&w, change).await;
    source(&w, "LIVE").await;
    let december = run_of(&w, "2026-12").await;
    let settled = line(&payslip(&w, december, w.absent).await, DIFFERENCE);
    assert_eq!(settled, Some((None, 20_000)));
    send(&w, december).await.unwrap();
    approve_and_lock(&w, december).await.unwrap();

    let day = |shown: &EmployeeSalaryChangePreview| {
        let november = &shown.months[0];
        assert_eq!(november.month, MONTH);
        let item = november.items.iter().find(|one| one.code == DIFFERENCE);
        let item = item.unwrap();
        [item.before, item.now, item.difference].map(Money::halalas)
    };
    let first = raised(&w, w.absent, 650_000).await;
    assert_eq!(day(&first), [20_000, 25_000, 5_000]);
    let second = raised(&w, w.absent, 800_000).await;
    assert_eq!(day(&second), [25_000, 30_000, 5_000]);

    // January pays both raises and not the day once more.
    w.clock
        .set(Utc.with_ymd_and_hms(2027, 2, 2, 9, 0, 0).unwrap());
    let january = run_of(&w, "2027-01").await;
    let slip = payslip(&w, january, w.absent).await;
    assert_eq!(line(&slip, DIFFERENCE), None);
    let differences = slip
        .lines
        .iter()
        .filter(|line| line.code == "CORRECTION_ADDED");
    assert_eq!(
        differences.map(|line| line.amount).sum::<i64>(),
        first.total.halalas() + second.total.halalas()
    );
    w.db.drop_database().await;
}

/// 6,000.00 a month, closed with ten days taken off by hand and one absence. Then a raise to 7,500.00 from the 11th is saved:
/// the ten days take the lower pay, so the absence costs 250.00 and is worth that when it is given back, whether a salary
/// gives it back after the raise or had given it back at 200.00 before.
#[tokio::test]
async fn a_raise_that_splits_a_closed_month_prices_a_day_beside_those_taken_off_by_hand() {
    for given_back_before in [false, true] {
        let w = world().await;
        let owner = caller(&w.owner);
        let from_its_day = CalculationSettingsInput {
            salary_change_in_month: Some(SalaryChangeInMonth::FromItsDay),
            ..CalculationSettingsInput::default()
        };
        calculation_settings::set(&w.module, &owner, &meta(), None, &from_its_day)
            .await
            .unwrap();
        confirm(&w).await;
        let november = run_of(&w, MONTH).await;
        let off = by_hand(w.absent, EntryKind::Deduction, (None, Some(10)));
        payroll::runs::add_entry(&w.module, &owner, &meta(), november, &off)
            .await
            .unwrap();
        calculate(&w, november).await;
        send(&w, november).await.unwrap();
        approve_and_lock(&w, november).await.unwrap();

        if given_back_before {
            the_day_is_settled_in_december(&w).await;
        }
        let (shown, _) = raised_from(&w, w.absent, nov(11), 650_000).await;
        let items = &shown.months[0].items;
        // Twenty of thirty days of 1,500.00 more, less 50.00 for the absence.
        let own = items.iter().filter(|one| one.code != DIFFERENCE);
        let own: i64 = own.map(|one| one.difference.halalas()).sum();
        assert_eq!(own, 95_000);
        let given = items.iter().find(|one| one.code == DIFFERENCE);
        let given = given.map(|one| [one.before, one.now].map(Money::halalas));
        if given_back_before {
            assert_eq!(given, Some([20_000, 25_000]));
        } else {
            assert_eq!(given, None);
            let change = he_was_there(&w).await;
            add_to_december(&w, change).await;
            let december = run_of(&w, DECEMBER).await;
            let slip = payslip(&w, december, w.absent).await;
            assert_eq!(line(&slip, DIFFERENCE), Some((None, 25_000)));
        }
        w.db.drop_database().await;
    }
}

/// HR settled the absence outside payroll at 200.00. The raise does not price it again, and says so before and after saving; who
/// looked before that was settled has to look again.
#[tokio::test]
async fn a_raise_names_the_days_that_were_settled_outside_payroll() {
    let w = world().await;
    confirm(&w).await;
    let november = paid_november(&w).await;
    he_was_there(&w).await;
    let mut early = raise_form(&w, w.absent, nov(1), 650_000).await;
    let shown = looked_at(&w, w.absent, &early).await;
    assert!(shown.months[0].days_settled_outside.is_empty());
    settle(&w, w.absent, SheetDifferenceAction::SettleOutside).await;
    early.check = Some(shown.check);
    let error = salary::change(&w.module, &caller(&w.owner), &meta(), w.absent, &early)
        .await
        .unwrap_err();
    assert_eq!(refusal(&error), [("check", "CHANGED")]);

    let days = vec![CivilDate::from_naive(nov(8))];
    let (shown, saved) = raised_from(&w, w.absent, nov(1), 650_000).await;
    assert_eq!(shown.months.len(), 1);
    assert_eq!(shown.months[0].days_settled_outside, days);
    // 1,500.00 more, less 50.00 for the absence that the payslip took; what the day is worth more is in no sum.
    assert_eq!(shown.months[0].difference.halalas(), 145_000);
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].days_settled_outside, days);

    // Taken back and corrected from the data of today: the same day is named. A correction that moves no pay names none.
    corrections::cancel(
        &w.module,
        &caller(&w.owner),
        &meta(),
        saved[0].correction_id,
        corrections::PayslipCorrectionCancelReason::Mistake,
    )
    .await
    .unwrap();
    let today = PayslipCorrectionDraft::default();
    let named = async || {
        let owner = caller(&w.owner);
        let preview = corrections::preview(&w.module, &owner, november, w.absent, &today).await;
        preview.unwrap().attendance.days_settled_outside
    };
    assert_eq!(named().await, days);
    correct(&w, november, today.clone()).await;
    assert!(named().await.is_empty());
    w.db.drop_database().await;
}

/// A raise whose rest was settled when he left still holds: a day that changed has its price.
#[tokio::test]
async fn a_raise_closed_with_the_final_settlement_still_prices_the_days() {
    let w = world().await;
    confirm(&w).await;
    paid_november(&w).await;
    let (_, saved) = raised_from(&w, w.absent, nov(1), 650_000).await;
    let change = he_was_there(&w).await;
    add_to_december(&w, change).await;
    leaves_on(&w, w.absent, nov(30)).await;
    let amount = async || all_open(&w).await.items[0].amount.map(Money::halalas);
    assert_eq!(amount().await, Some(25_000));
    corrections::cancel(
        &w.module,
        &caller(&w.owner),
        &meta(),
        saved[0].correction_id,
        corrections::PayslipCorrectionCancelReason::FinalSettlement,
    )
    .await
    .unwrap();
    assert_eq!(amount().await, Some(25_000));
    w.db.drop_database().await;
}

/// q1077-2: a raise is taken back before a run paid it, and the month is corrected from the data of today, which has the new pay. A
/// day that changes later has that pay, and one that a salary had settled at the old pay is paid up once, by the correction.
#[tokio::test]
async fn a_correction_from_the_data_of_today_prices_the_days_as_a_raise_does() {
    for settled_before in [false, true] {
        let w = world().await;
        confirm(&w).await;
        let november = paid_november(&w).await;
        if settled_before {
            the_day_is_settled_in_december(&w).await;
        }
        let (_, saved) = raised_from(&w, w.absent, nov(1), 650_000).await;
        corrections::cancel(
            &w.module,
            &caller(&w.owner),
            &meta(),
            saved[0].correction_id,
            corrections::PayslipCorrectionCancelReason::Mistake,
        )
        .await
        .unwrap();
        let today = PayslipCorrectionDraft::default();
        let of_the_day = async || {
            let preview = shown(&w, november, &today).await;
            let day = preview.figures.lines.iter().find(|l| l.code == DIFFERENCE);
            (preview.changed, day.map(|line| line.difference.halalas()))
        };
        let moved = settled_before.then_some(5_000);
        assert_eq!(of_the_day().await, (true, moved));
        assert!(correct(&w, november, today.clone()).await > 0);
        let (changed, day) = of_the_day().await;
        assert!(!changed && day.unwrap_or(0) == 0, "once: {day:?}");
        // One by hand after it keeps no prices of its own: those of the correction hold.
        let by_hand = PayslipCorrectionDraft {
            start_from: Some(corrections::PayslipCorrectionStart::Paid),
            ..typed("BONUS", None, Some(5_000))
        };
        assert_eq!(correct(&w, november, by_hand).await, 5_000);
        if !settled_before {
            let change = he_was_there(&w).await;
            add_to_december(&w, change).await;
            let december = run_of(&w, DECEMBER).await;
            let slip = payslip(&w, december, w.absent).await;
            assert_eq!(line(&slip, DIFFERENCE), Some((None, 25_000)));
        }
        w.db.drop_database().await;
    }
}

/// He was there on 8 November after all, and December, which is closed, gave the day back at the pay of then.
async fn the_day_is_settled_in_december(w: &World) {
    let change = he_was_there(w).await;
    add_to_december(w, change).await;
    source(w, "LIVE").await;
    let december = run_of(w, DECEMBER).await;
    let slip = payslip(w, december, w.absent).await;
    assert_eq!(line(&slip, DIFFERENCE), Some((None, 20_000)));
    send(w, december).await.unwrap();
    approve_and_lock(w, december).await.unwrap();
}

/// q1077-5: the payslip no longer says what its days were priced from, which no release writes. The raise is refused with a reason of
/// its own, and not with one about a formula.
#[tokio::test]
async fn a_settled_day_without_a_known_price_refuses_the_raise() {
    let w = world().await;
    confirm(&w).await;
    let november = paid_november(&w).await;
    the_day_is_settled_in_december(&w).await;
    // A locked run refuses the change; only a superuser gets past its trigger.
    let admin = w.db.admin_pool().await;
    let mut tx = admin.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *tx)
        .await
        .unwrap();
    let done = sqlx::query(
        "UPDATE payroll_payslips SET facts = facts #- '{attendance,rates}' WHERE run_id = $1 AND employee_id = $2",
    )
    .bind(november)
    .bind(w.absent)
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(done.rows_affected(), 1);
    tx.commit().await.unwrap();
    admin.close().await;
    let input = raise_form(&w, w.absent, nov(1), 650_000).await;
    let error = salary_preview::preview(&w.module, &caller(&w.owner), w.absent, &input)
        .await
        .unwrap_err();
    assert_eq!(
        refusal(&error),
        [
            ("effective_from", "CHANGED_DAY_UNKNOWN"),
            ("closed_month:2026-11", "LOCKED"),
        ]
    );
    w.db.drop_database().await;
}

/// q1077-8: December is sent and gives the day back at the old pay. A correction that brings the new pay to November would break its
/// lock, so it is refused with the month to look at; once December is locked it pays the difference of the day itself.
#[tokio::test]
async fn a_correction_waits_for_a_sent_run_that_settles_a_day_of_its_month() {
    let w = world().await;
    confirm(&w).await;
    let november = paid_november(&w).await;
    let (_, saved) = raised_from(&w, w.absent, nov(1), 650_000).await;
    corrections::cancel(
        &w.module,
        &caller(&w.owner),
        &meta(),
        saved[0].correction_id,
        corrections::PayslipCorrectionCancelReason::Mistake,
    )
    .await
    .unwrap();
    let change = he_was_there(&w).await;
    add_to_december(&w, change).await;
    source(&w, "LIVE").await;
    let december = run_of(&w, DECEMBER).await;
    let slip = payslip(&w, december, w.absent).await;
    assert_eq!(line(&slip, DIFFERENCE), Some((None, 20_000)));
    send(&w, december).await.unwrap();

    let today = PayslipCorrectionDraft::default();
    let error = corrections::preview(&w.module, &caller(&w.owner), november, w.absent, &today)
        .await
        .unwrap_err();
    assert_eq!(
        refusal(&error),
        [
            ("draft.start_from", "DAY_IN_SENT_RUN"),
            ("sent_month:2026-12", "REVIEWED"),
        ]
    );
    approve_and_lock(&w, december).await.unwrap();
    let preview = shown(&w, november, &today).await;
    let day = preview.figures.lines.iter().find(|l| l.code == DIFFERENCE);
    assert_eq!(day.unwrap().difference.halalas(), 5_000);
    w.db.drop_database().await;
}

/// The pay in his contract from its first day on, as a repaired mistake leaves it.
async fn contract_pays(w: &World, employee: Uuid, basic: i64) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE contracts SET basic_salary = $2 WHERE employee_id = $1")
        .bind(employee)
        .bind(basic)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// q1077-11: a correction lowers November, and December has no room to take anything for it. December still gives a changed day of
/// November back at the lower pay, so the correction is not taken back any more: the day would stay short. A new one settles both.
#[tokio::test]
async fn a_correction_that_priced_a_day_of_a_sent_run_is_not_taken_back() {
    let w = world().await;
    confirm(&w).await;
    let november = paid_november(&w).await;
    contract_pays(&w, w.absent, 300_000).await;
    let draft = PayslipCorrectionDraft::default();
    let input = PayslipCorrectionInput {
        check: shown(&w, november, &draft).await.check,
        draft: draft.clone(),
        reason: REASON.into(),
        consent_on: Some(CivilDate::from_naive(
            NaiveDate::from_ymd_opt(2026, 12, 10).unwrap(),
        )),
    };
    let owner = caller(&w.owner);
    let lowered = corrections::create(&w.module, &owner, &meta(), november, w.absent, &input)
        .await
        .unwrap();

    let change = he_was_there(&w).await;
    add_to_december(&w, change).await;
    source(&w, "LIVE").await;
    let december = run_of(&w, DECEMBER).await;
    let limit = payslip(&w, december, w.absent).await;
    let limit = limit.facts.deduction_limit.unwrap();
    let mut typed = by_hand(w.absent, EntryKind::Deduction, (None, None));
    typed.amount = Some(Money::from_halalas(limit.half - limit.statutory));
    add(&w, december, &typed).await;
    calculate(&w, december).await;
    let slip = payslip(&w, december, w.absent).await;
    assert_eq!(line(&slip, DIFFERENCE), Some((None, 13_333)));
    assert_eq!(line(&slip, "CORRECTION_DEDUCTED"), None, "no room");
    send(&w, december).await.unwrap();

    let take_back = async || {
        let why = corrections::PayslipCorrectionCancelReason::Mistake;
        corrections::cancel(&w.module, &owner, &meta(), lowered.id, why).await
    };
    for status in ["REVIEWED", "LOCKED"] {
        if status == "LOCKED" {
            approve_and_lock(&w, december).await.unwrap();
        }
        let error = take_back().await.unwrap_err();
        assert_eq!(
            refusal(&error),
            [("status", "DAY_PRICED"), ("priced_month:2026-12", status)]
        );
    }

    // The way on: with the right pay again, a new correction brings November and the day back to it.
    contract_pays(&w, w.absent, 500_000).await;
    let preview = shown(&w, november, &draft).await;
    let day = preview.figures.lines.iter().find(|l| l.code == DIFFERENCE);
    assert_eq!(day.unwrap().difference.halalas(), 6_667);
    w.db.drop_database().await;
}

/// q1077-10: the fixed pay stays, but the days typed off move what a day is priced from in a month that a raise split. A sent run with a
/// changed day of it would refuse its lock, so the correction waits.
#[tokio::test]
async fn days_typed_off_move_the_price_of_a_day_in_a_split_month() {
    let w = world().await;
    let from_its_day = CalculationSettingsInput {
        salary_change_in_month: Some(SalaryChangeInMonth::FromItsDay),
        ..CalculationSettingsInput::default()
    };
    calculation_settings::set(&w.module, &caller(&w.owner), &meta(), None, &from_its_day)
        .await
        .unwrap();
    confirm(&w).await;
    let november = paid_november(&w).await;
    raised_from(&w, w.absent, nov(16), 650_000).await;
    let change = he_was_there(&w).await;
    add_to_december(&w, change).await;
    source(&w, "LIVE").await;
    let december = run_of(&w, DECEMBER).await;
    let slip = payslip(&w, december, w.absent).await;
    assert_eq!(line(&slip, DIFFERENCE), Some((None, 20_000)));
    send(&w, december).await.unwrap();

    // Nothing moves without the fifteen days; with them the absence takes the higher pay.
    let today = PayslipCorrectionDraft::default();
    assert_eq!(
        shown(&w, november, &today)
            .await
            .figures
            .net_difference
            .halalas(),
        0
    );
    let typed = PayslipCorrectionDraft {
        lines: Some(vec![PayslipCorrectedLine {
            code: "WORK_DAYS_DEDUCTED".into(),
            days: Some(15),
            minutes: None,
            amount: None,
        }]),
        ..today
    };
    let error = corrections::preview(&w.module, &caller(&w.owner), november, w.absent, &typed)
        .await
        .unwrap_err();
    assert_eq!(
        refusal(&error),
        [
            ("draft.start_from", "DAY_IN_SENT_RUN"),
            ("sent_month:2026-12", "REVIEWED"),
        ]
    );
    w.db.drop_database().await;
}

/// T-0280 S7: he joined in November and his days are on its confirmed sheet, but no run of November has him: he stood in a pay group
/// without a run. Once he is in the group that is locked, December proposes the month with the absence of the sheet taken off.
#[tokio::test]
async fn a_late_joiner_is_proposed_by_the_confirmed_sheet_of_his_month() {
    let w = world().await;
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let late = employee(&mut tx, w.entity, "E6", &[(9, None, None)]).await;
    sqlx::query("UPDATE employees SET hire_date = DATE '2026-11-01' WHERE id = $1")
        .bind(late)
        .execute(&mut *tx)
        .await
        .unwrap();
    let group: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar) VALUES ($1, $2, 'مجموعة بلا مسير') RETURNING id",
    )
    .bind(t)
    .bind(w.entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO payroll_pay_group_members (tenant_id, legal_entity_id, employee_id, pay_group_id, from_month) \
         VALUES ($1, $2, $3, $4, DATE '2026-11-01')",
    )
    .bind(t)
    .bind(w.entity)
    .bind(late)
    .bind(group)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    confirm(&w).await;
    paid_november(&w).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE payroll_pay_group_members SET pay_group_id = (SELECT id FROM payroll_pay_groups \
         WHERE legal_entity_id = $1 AND is_default) WHERE employee_id = $2",
    )
    .bind(w.entity)
    .bind(late)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let december = run_of(&w, "2026-12").await;
    let list = payroll::late_joiners::list(&w.module, &caller(&w.owner), december)
        .await
        .unwrap();
    let [one] = &list.items[..] else {
        panic!("{list:?}")
    };
    use payroll::late_joiners::LateJoinerAttendance::Sheet;
    assert_eq!((one.employee.id, one.attendance), (late, Some(Sheet)));
    let items: Vec<(&str, LineKind, i64)> = one
        .items
        .iter()
        .map(|item| (item.code.as_str(), item.kind, item.amount.halalas()))
        .collect();
    let expected = [
        ("BASIC", LineKind::Earning, 500_000),
        ("HOUSING", LineKind::Earning, 100_000),
        ("ABSENCE", LineKind::Deduction, 20_000),
    ];
    assert_eq!(items, expected);
    assert_eq!(one.total.halalas(), 580_000);
    w.db.drop_database().await;
}

/// November, closed: 6,000.00 a month until the 10th and 7,500.00 from the 11th, paid from its day, ten days taken off by hand and the
/// absence of the 8th. Together 10 x 200.00 and 250.00.
async fn a_split_november_with_days_by_hand(w: &World) -> Uuid {
    let owner = caller(&w.owner);
    let from_its_day = CalculationSettingsInput {
        salary_change_in_month: Some(SalaryChangeInMonth::FromItsDay),
        ..CalculationSettingsInput::default()
    };
    calculation_settings::set(&w.module, &owner, &meta(), None, &from_its_day)
        .await
        .unwrap();
    raised_from(w, w.absent, nov(11), 650_000).await;
    confirm(w).await;
    let november = run_of(w, MONTH).await;
    let off = by_hand(w.absent, EntryKind::Deduction, (None, Some(10)));
    payroll::runs::add_entry(&w.module, &owner, &meta(), november, &off)
        .await
        .unwrap();
    calculate(w, november).await;
    send(w, november).await.unwrap();
    approve_and_lock(w, november).await.unwrap();
    november
}

/// December with the changed day of November, and what it gives for it.
async fn december_with_the_day(w: &World) -> (Uuid, i64) {
    let change = he_was_there(w).await;
    add_to_december(w, change).await;
    source(w, "LIVE").await;
    let december = run_of(w, DECEMBER).await;
    let slip = payslip(w, december, w.absent).await;
    (december, line(&slip, DIFFERENCE).unwrap().1)
}

/// q1094-3: a correction takes the days by hand away. Whether a salary gave the absence back before it or after it, the two are what the
/// eleven days took, 2,250.00, and not 50.00 more.
#[tokio::test]
async fn days_by_hand_taken_away_by_a_correction_never_pay_a_day_twice() {
    for settled_before in [false, true] {
        let w = world().await;
        let november = a_split_november_with_days_by_hand(&w).await;
        let none_by_hand = typed("WORK_DAYS_DEDUCTED", Some(0), None);
        let mut december = None;
        let (given, corrected) = if settled_before {
            let (run, given) = december_with_the_day(&w).await;
            send(&w, run).await.unwrap();
            approve_and_lock(&w, run).await.unwrap();
            december = Some(run);
            (given, correct(&w, november, none_by_hand).await)
        } else {
            // q1094-6: the absence has another price without the days by hand, so its line is not kept.
            let kept = PayslipCorrectionDraft {
                keep: Some(vec!["ABSENCE".into()]),
                ..none_by_hand.clone()
            };
            let owner = caller(&w.owner);
            let error = corrections::preview(&w.module, &owner, november, w.absent, &kept)
                .await
                .unwrap_err();
            let detail = &error.details[0];
            let found = (detail.field.as_str(), detail.code.as_str());
            assert_eq!(found, ("draft.keep[0]", "MOVES_WITH_DAYS_BY_HAND"));
            let corrected = correct(&w, november, none_by_hand).await;
            (december_with_the_day(&w).await.1, corrected)
        };
        let expected = if settled_before {
            (25_000, 200_000)
        } else {
            (20_000, 205_000)
        };
        assert_eq!((given, corrected), expected);
        if settled_before {
            // q1094-5: December is reopened and worked out again. The correction took 50.00 for the day at what it was worth beside the
            // ten days, so December gives that again.
            let input = payroll::reopen::PayrollRunReopenInput {
                reason: REASON.into(),
                expected_reopen_count: 0,
                acknowledge_bank_file: false,
            };
            let december = december.unwrap();
            payroll::reopen::reopen(&w.module, &caller(&w.owner), &meta(), december, &input)
                .await
                .unwrap();
            calculate(&w, december).await;
            let slip = payslip(&w, december, w.absent).await;
            assert_eq!(line(&slip, DIFFERENCE), Some((None, 25_000)));
        }
        w.db.drop_database().await;
    }
}

/// The same with a correction that leaves the salary as it was paid and so prices no settled day again. After the day was settled it is
/// refused. Before it, the day is priced beside the days that are left, and then the correction is not taken back any more.
#[tokio::test]
async fn days_by_hand_beside_a_settled_day_stay() {
    for settled_before in [false, true] {
        let w = world().await;
        let owner = caller(&w.owner);
        let november = a_split_november_with_days_by_hand(&w).await;
        // The data of today pay more than November did, and the correction of that is taken back.
        let (_, saved) = raised_from(&w, w.absent, nov(11), 800_000).await;
        let why = corrections::PayslipCorrectionCancelReason::Mistake;
        corrections::cancel(&w.module, &owner, &meta(), saved[0].correction_id, why)
            .await
            .unwrap();
        let draft = PayslipCorrectionDraft {
            keep: Some(vec!["BASIC".into()]),
            ..typed("WORK_DAYS_DEDUCTED", Some(0), None)
        };
        if settled_before {
            let (december, given) = december_with_the_day(&w).await;
            assert_eq!(given, 25_000);
            send(&w, december).await.unwrap();
            for status in ["REVIEWED", "LOCKED"] {
                if status == "LOCKED" {
                    approve_and_lock(&w, december).await.unwrap();
                }
                let error = corrections::preview(&w.module, &owner, november, w.absent, &draft)
                    .await
                    .unwrap_err();
                assert_eq!(
                    refusal(&error),
                    [
                        ("draft.lines", "DAYS_BESIDE_SETTLED_DAY"),
                        ("settled_month:2026-12", status),
                    ]
                );
            }
        } else {
            let input = PayslipCorrectionInput {
                check: shown(&w, november, &draft).await.check,
                draft,
                reason: REASON.into(),
                consent_on: None,
            };
            let made = corrections::create(&w.module, &owner, &meta(), november, w.absent, &input)
                .await
                .unwrap();
            let (december, given) = december_with_the_day(&w).await;
            assert_eq!(given, 20_000, "beside no day by hand");
            send(&w, december).await.unwrap();
            let error = corrections::cancel(&w.module, &owner, &meta(), made.id, why)
                .await
                .unwrap_err();
            assert_eq!(refusal(&error), [("status", "IN_SENT_RUN")]);
        }
        w.db.drop_database().await;
    }
}

/// q1100-4: a day of November comes back in December at what November took for it. By 24 or 26 days too that is 6,000.00 / 30 and no
/// more (ADR-0018), although the company counts 30 days again by then.
#[tokio::test]
async fn a_changed_day_comes_back_at_the_day_basis_of_its_own_month() {
    for basis in [DayBasis::Days24, DayBasis::Days26] {
        let day = 20_000;
        let w = world().await;
        let choose = async |basis: DayBasis| {
            let input = CalculationSettingsInput {
                day_basis: Some(basis),
                ..CalculationSettingsInput::default()
            };
            calculation_settings::set(&w.module, &caller(&w.owner), &meta(), None, &input)
                .await
                .unwrap();
        };
        choose(basis).await;
        confirm(&w).await;
        let november = paid_november(&w).await;
        let slip = payslip(&w, november, w.absent).await;
        assert_eq!(line(&slip, "ABSENCE"), Some((Some(1), day)));
        choose(DayBasis::Days30).await;
        assert_eq!(december_with_the_day(&w).await.1, day);
        w.db.drop_database().await;
    }
}

/// q1100-3: an earlier correction kept the sick days although the leave is gone. A later one that changes the days by hand leaves them.
#[tokio::test]
async fn sick_days_an_earlier_correction_kept_stay_beside_new_days_by_hand() {
    const SICK: &str = "SICK_LEAVE_REDUCED";
    let w = world().await;
    let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
    let from_its_day = CalculationSettingsInput {
        salary_change_in_month: Some(SalaryChangeInMonth::FromItsDay),
        ..CalculationSettingsInput::default()
    };
    calculation_settings::set(&w.module, &caller(&w.owner), &meta(), None, &from_its_day)
        .await
        .unwrap();
    raised_from(&w, w.absent, nov(11), 650_000).await;
    // Thirty days at full pay, so the two of November are at 75 %.
    approved_leave(&w, w.absent, "sick", day(2025, 12, 1), day(2025, 12, 30)).await;
    approved_leave(&w, w.absent, "sick", nov(15), nov(16)).await;
    source(&w, "LIVE").await;
    let november = paid_november(&w).await;
    let slip = payslip(&w, november, w.absent).await;
    assert_eq!(line(&slip, SICK).unwrap().0, Some(2));

    taken_back(&w, w.absent, nov(15), nov(16)).await;
    let kept = PayslipCorrectionDraft {
        keep: Some(vec![SICK.into()]),
        ..typed("BONUS", None, Some(5_000))
    };
    assert_eq!(correct(&w, november, kept).await, 5_000);
    let off = typed("WORK_DAYS_DEDUCTED", Some(2), None);
    let figures = shown(&w, november, &off).await.figures;
    let sick = figures.lines.iter().find(|line| line.code == SICK);
    assert_eq!(sick.and_then(|line| line.right_quantity), Some(2));
    assert!(figures.net_difference.halalas() < 0);
    w.db.drop_database().await;
}
