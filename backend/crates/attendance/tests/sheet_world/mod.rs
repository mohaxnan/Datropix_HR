//! The company of the monthly sheet tests (T-0149) and the calls they share: `sheet_db.rs` and
//! `sheet_confirm_db.rs`. Synthetic data only.
#![allow(dead_code, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use attendance::compute::{PunchDirection, local_instant};
use attendance::punches::PunchInput;
use attendance::sheet::{
    self, DifferenceFilter, ItemFilter, PeopleFilter, SheetChange, SheetConfirmInput,
    SheetDecisionCode, SheetDecisionInput, SheetDecisionsInput, SheetDecisionsResult,
    SheetDifference, SheetDifferenceAction, SheetDifferenceInput, SheetDifferenceStatus,
    SheetEmployee, SheetExclusionInput, SheetItem, SheetItemState, SheetItemType, SheetOpinionCode,
    SheetOpinionInput, SheetPayRunState, SheetReopenInput, TimeSheet,
};
use attendance::shifts::ShiftInput;
use attendance::{
    AbsenceCalendar, Attendance, CalendarFuture, LeaveMask, LeaveSpan, PayrollLocks, PendingLeave,
};
use audit::RequestMeta;
use chrono::{DateTime, Datelike, NaiveDate, NaiveTime, TimeZone, Utc, Weekday};
use db::TenantTx;
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, PageRequest, TenantContext, Timestamp};
use tenancy::settings::{self, SettingChange};
use uuid::Uuid;

pub static ACCESS: RoleAccess = RoleAccess;
pub const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    attendance::PERMISSIONS,
]);
pub const MONTH: &str = "2026-11";
pub const REASON: &str = "Synthetic reason text";

/// No holiday and no approved leave until a test adds some; `employee` asked for annual leave on Thu 5
/// November (`pending_code`). T-0247: the codes in `private` show as `private` to every caller whose membership is
/// not in `circle`.
pub struct TestCalendar {
    employee: Uuid,
    request: Uuid,
    pub holidays: Mutex<BTreeSet<NaiveDate>>,
    pub approved: Mutex<Vec<LeaveSpan>>,
    pub pending_code: Mutex<String>,
    pub private: Mutex<Vec<String>>,
    pub circle: Mutex<Vec<Uuid>>,
}

impl AbsenceCalendar for TestCalendar {
    fn holidays<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _from: NaiveDate,
        _to: NaiveDate,
    ) -> CalendarFuture<'a, BTreeSet<NaiveDate>> {
        Box::pin(async { Ok(self.holidays.lock().unwrap().clone()) })
    }

    fn approved_leave<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _employees: &'a [Uuid],
        _from: NaiveDate,
        _to: NaiveDate,
    ) -> CalendarFuture<'a, Vec<LeaveSpan>> {
        Box::pin(async { Ok(self.approved.lock().unwrap().clone()) })
    }

    fn pending_leave<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        employees: &'a [Uuid],
        _from: NaiveDate,
        _to: NaiveDate,
    ) -> CalendarFuture<'a, Vec<PendingLeave>> {
        Box::pin(async move {
            Ok(employees
                .contains(&self.employee)
                .then(|| PendingLeave {
                    id: self.request,
                    approval_request_id: None,
                    employee_id: self.employee,
                    start: nov(5),
                    end: nov(5),
                    leave_type_code: self.pending_code.lock().unwrap().clone(),
                })
                .into_iter()
                .collect())
        })
    }

    fn leave_mask<'a, 'c: 'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        caller: &'a Caller<'c>,
        leaves: &'a [(Uuid, String)],
    ) -> CalendarFuture<'a, LeaveMask> {
        Box::pin(async move {
            let private = self.private.lock().unwrap().clone();
            let inside = self
                .circle
                .lock()
                .unwrap()
                .contains(&caller.principal.membership_id);
            Ok(LeaveMask::hiding(
                leaves
                    .iter()
                    .filter(|(_, code)| !inside && private.contains(code))
                    .cloned(),
            ))
        })
    }
}

/// The pay run of every month, as a test sets it.
pub struct TestRuns {
    pub state: Mutex<SheetPayRunState>,
}

impl PayrollLocks for TestRuns {
    fn locked<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _legal_entities: &'a [Uuid],
        _from: NaiveDate,
        _to: NaiveDate,
    ) -> CalendarFuture<'a, bool> {
        Box::pin(async { Ok(false) })
    }

    fn run_state<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _legal_entity: Uuid,
        _month: NaiveDate,
        _hold: bool,
    ) -> CalendarFuture<'a, SheetPayRunState> {
        Box::pin(async { Ok(*self.state.lock().unwrap()) })
    }
}

/// November 2026 starts on a Sunday; today is Fri 11 December. Everyone works 08:00-17:00, Sunday to
/// Thursday (22 days), and was present on all of them except:
/// - BOSS (the account owner) and HRE (the HR user): absent on the 1st;
/// - STAFF (reports to MGR): absent on the 1st, 40 minutes late on the 2nd, no check-out on the 3rd,
///   one hour after the shift on the 4th, absent on the 5th with a leave request that waits.
pub struct World {
    pub db: TestDb,
    pub tenant: TenantContext,
    pub module: Attendance,
    pub clock: Arc<FakeClock>,
    pub calendar: Arc<TestCalendar>,
    pub runs: Arc<TestRuns>,
    pub owner: Principal,
    pub hr: Principal,
    pub manager: Principal,
    pub staff: Principal,
    pub entity: Uuid,
    pub other_entity: Uuid,
    pub boss: Uuid,
    pub hr_employee: Uuid,
    pub manager_employee: Uuid,
    pub staff_employee: Uuid,
    /// No user and no manager.
    pub unit_employee: Uuid,
    /// In the other legal entity.
    pub elsewhere: Uuid,
    pub unit: Uuid,
    pub request: Uuid,
}

pub fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

pub fn nov(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 11, day).unwrap()
}

pub fn instant(day: u32, hour: u32, minute: u32) -> DateTime<Utc> {
    local_instant(nov(day), NaiveTime::from_hms_opt(hour, minute, 0).unwrap())
}

pub fn work_days() -> impl Iterator<Item = u32> {
    (1..=30).filter(|d| !matches!(nov(*d).weekday(), Weekday::Fri | Weekday::Sat))
}

pub async fn punch(
    tx: &mut TenantTx,
    employee: Uuid,
    direction: PunchDirection,
    at: Vec<DateTime<Utc>>,
) {
    let direction = match direction {
        PunchDirection::In => "IN",
        PunchDirection::Out => "OUT",
    };
    sqlx::query(
        "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source) \
         SELECT $1, $2, moment, $3, 'MANUAL' FROM unnest($4::timestamptz[]) AS moment",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(direction)
    .bind(at)
    .execute(&mut **tx)
    .await
    .unwrap();
}

/// Present 08:00-17:00 on every work day except `without`.
pub async fn present(tx: &mut TenantTx, employee: Uuid, without: &[u32]) {
    for (direction, hour) in [(PunchDirection::In, 8), (PunchDirection::Out, 17)] {
        let at = work_days()
            .filter(|d| !without.contains(d))
            .map(|d| instant(d, hour, 0))
            .collect();
        punch(tx, employee, direction, at).await;
    }
}

pub async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let t = *tenant.tenant_id.as_uuid();
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let team = [("manager", DataScope::Team)];
    let manager = member(db.migrator(), db.app_user(), tenant, &team).await;
    let own = [("employee", DataScope::OwnSelf)];
    let staff = member(db.migrator(), db.app_user(), tenant, &own).await;

    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let mut entities = Vec::new();
    for name in ["Synthetic one", "Synthetic two"] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', $2) RETURNING id",
        )
        .bind(t)
        .bind(name)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        entities.push(id);
    }
    let unit: Uuid = sqlx::query_scalar(
        "INSERT INTO org_units (tenant_id, name_ar, name_en) VALUES ($1, 'المستودع', 'Warehouse') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let employee = |code: &'static str, entity: Uuid, unit: Option<Uuid>| {
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id, org_unit_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $3, $4) \
             RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(entity)
        .bind(unit)
    };
    let here = entities[0];
    let boss = employee("BOSS", here, None)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let hr_employee = employee("HRE", here, None)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let manager_employee = employee("MGR", here, None)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let staff_employee = employee("STAFF", here, None)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let unit_employee = employee("UNIT1", here, Some(unit))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let elsewhere = employee("ELSE1", entities[1], None)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    for (id, principal) in [
        (boss, owner),
        (hr_employee, hr),
        (manager_employee, manager),
        (staff_employee, staff),
    ] {
        people::directory::seed_user_link(&mut tx, id, principal.membership_id)
            .await
            .unwrap();
    }
    sqlx::query("UPDATE employees SET manager_id = $2 WHERE tenant_id = $1 AND id = $3")
        .bind(t)
        .bind(manager_employee)
        .bind(staff_employee)
        .execute(&mut *tx)
        .await
        .unwrap();
    present(&mut tx, boss, &[1]).await;
    present(&mut tx, hr_employee, &[1]).await;
    present(&mut tx, manager_employee, &[]).await;
    present(&mut tx, unit_employee, &[]).await;
    present(&mut tx, elsewhere, &[]).await;
    present(&mut tx, staff_employee, &[1, 2, 3, 4, 5]).await;
    punch(
        &mut tx,
        staff_employee,
        PunchDirection::In,
        vec![instant(2, 8, 40), instant(3, 8, 0), instant(4, 8, 0)],
    )
    .await;
    punch(
        &mut tx,
        staff_employee,
        PunchDirection::Out,
        vec![instant(2, 17, 0), instant(4, 18, 0)],
    )
    .await;
    tx.commit().await.unwrap();

    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    let request = Uuid::now_v7();
    let calendar = Arc::new(TestCalendar {
        employee: staff_employee,
        request,
        holidays: Mutex::default(),
        approved: Mutex::default(),
        pending_code: Mutex::new("annual".into()),
        private: Mutex::default(),
        circle: Mutex::default(),
    });
    let runs = Arc::new(TestRuns {
        state: Mutex::default(),
    });
    let module = Attendance::new(db.app_user().clone(), clock.clone(), calendar.clone())
        .with_payroll_locks(runs.clone());
    attendance::shifts::create(
        &module,
        &caller(&owner),
        &RequestMeta::default(),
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
        clock,
        calendar,
        runs,
        owner,
        hr,
        manager,
        staff,
        entity: here,
        other_entity: entities[1],
        boss,
        hr_employee,
        manager_employee,
        staff_employee,
        unit_employee,
        elsewhere,
        unit,
        request,
    }
}

pub fn page(limit: u32, cursor: Option<String>) -> PageRequest {
    PageRequest::new(Some(limit), cursor).unwrap()
}

pub async fn header(w: &World, who: &Principal) -> TimeSheet {
    sheet::sheet(&w.module, &caller(who), w.entity, MONTH)
        .await
        .unwrap()
}

pub async fn rows(w: &World, who: &Principal, filter: ItemFilter) -> Vec<SheetItem> {
    sheet::items(
        &w.module,
        &caller(who),
        w.entity,
        MONTH,
        &filter,
        &page(200, None),
    )
    .await
    .unwrap()
    .items
}

/// The row of one person, day and type in any state.
pub async fn row(
    w: &World,
    who: &Principal,
    employee: Uuid,
    day: u32,
    item_type: SheetItemType,
) -> Option<SheetItem> {
    for state in [
        SheetItemState::Open,
        SheetItemState::Decided,
        SheetItemState::Settled,
    ] {
        let filter = ItemFilter {
            item_type: Some(item_type),
            state: Some(state),
            employee_id: Some(employee),
            ..ItemFilter::default()
        };
        let found = rows(w, who, filter)
            .await
            .into_iter()
            .find(|item| item.work_date.as_naive() == nov(day));
        if found.is_some() {
            return found;
        }
    }
    None
}

pub async fn person(w: &World, who: &Principal, employee: Uuid) -> SheetEmployee {
    sheet::employees(
        &w.module,
        &caller(who),
        w.entity,
        MONTH,
        &PeopleFilter::default(),
        &page(200, None),
    )
    .await
    .unwrap()
    .items
    .into_iter()
    .find(|item| item.employee.id == employee)
    .unwrap()
}

pub fn answer(item: &SheetItem, decision: SheetDecisionCode) -> SheetDecisionInput {
    SheetDecisionInput {
        employee_id: item.employee.id,
        work_date: item.work_date,
        decision,
        accepted_minutes: None,
        reason: None,
        facts_key: item.facts_key.clone(),
    }
}

pub async fn decide(
    w: &World,
    who: &Principal,
    decisions: Vec<SheetDecisionInput>,
) -> Result<SheetDecisionsResult, AppError> {
    sheet::decide(
        &w.module,
        &caller(who),
        &RequestMeta::default(),
        w.entity,
        MONTH,
        &SheetDecisionsInput { decisions },
    )
    .await
}

pub async fn undo(w: &World, who: &Principal, decision: Uuid) -> Result<(), AppError> {
    sheet::undo(
        &w.module,
        &caller(who),
        &RequestMeta::default(),
        w.entity,
        MONTH,
        decision,
    )
    .await
}

pub async fn exclude(
    w: &World,
    who: &Principal,
    employee: Uuid,
    reason: &str,
) -> Result<sheet::SheetExclusion, AppError> {
    sheet::exclude(
        &w.module,
        &caller(who),
        &RequestMeta::default(),
        w.entity,
        MONTH,
        employee,
        &SheetExclusionInput {
            reason: reason.into(),
        },
    )
    .await
}

pub async fn include(w: &World, who: &Principal, employee: Uuid) -> Result<(), AppError> {
    sheet::include(
        &w.module,
        &caller(who),
        &RequestMeta::default(),
        w.entity,
        MONTH,
        employee,
    )
    .await
}

pub async fn opinion(
    w: &World,
    who: &Principal,
    employee: Uuid,
    day: u32,
    opinion: SheetOpinionCode,
    note: Option<&str>,
) -> Result<sheet::SheetOpinion, AppError> {
    sheet::opinion(
        &w.module,
        &caller(who),
        &RequestMeta::default(),
        w.entity,
        MONTH,
        &SheetOpinionInput {
            employee_id: employee,
            work_date: CivilDate::from_naive(nov(day)),
            opinion,
            note: note.map(str::to_owned),
        },
    )
    .await
}

pub async fn review(w: &World, who: &Principal) -> Result<sheet::SheetTeamReviewResult, AppError> {
    sheet::team_review(
        &w.module,
        &caller(who),
        &RequestMeta::default(),
        w.entity,
        MONTH,
    )
    .await
}

pub async fn manual_punch(w: &World, employee: Uuid, direction: PunchDirection, at: DateTime<Utc>) {
    attendance::punches::create(
        &w.module,
        &caller(&w.hr),
        &RequestMeta::default(),
        &PunchInput {
            employee_id: employee,
            punched_at: Timestamp::from_datetime(at),
            direction,
            note: None,
        },
    )
    .await
    .unwrap();
}

pub async fn set(w: &World, key: &str, value: serde_json::Value) {
    settings::update_settings(
        w.db.app_user(),
        &caller(&w.owner),
        &RequestMeta::default(),
        &[SettingChange {
            key: key.into(),
            value: Some(value),
        }],
    )
    .await
    .unwrap();
}

pub fn refused(error: &AppError, code: ErrorCode, detail: &str) {
    assert_eq!(error.code, code, "{error:?}");
    assert_eq!(error.details[0].code, detail, "{error:?}");
}

// --- part 2b --------------------------------------------------------------------------------------

/// Somebody else in `entity` who was present on every work day except `without`.
pub async fn hire(w: &World, code: &str, entity: Uuid, without: &[u32]) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $3) \
         RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(code)
    .bind(entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    present(&mut tx, id, without).await;
    tx.commit().await.unwrap();
    id
}

/// The account owner settles everything that must be decided: absences count, overtime is accepted.
pub async fn settle(w: &World) {
    let open = ItemFilter {
        state: Some(SheetItemState::Open),
        ..ItemFilter::default()
    };
    let decisions: Vec<SheetDecisionInput> = rows(w, &w.owner, open)
        .await
        .iter()
        .filter(|item| item.must_decide)
        .map(|item| match item.overtime {
            Some(overtime) if item.item_type == SheetItemType::Overtime => SheetDecisionInput {
                accepted_minutes: Some(overtime.minutes),
                ..answer(item, SheetDecisionCode::Accepted)
            },
            _ => answer(item, SheetDecisionCode::Confirmed),
        })
        .collect();
    if decisions.is_empty() {
        return;
    }
    let result = decide(w, &w.owner, decisions).await.unwrap();
    assert_eq!(result.refused, 0, "{result:?}");
}

pub async fn confirm_input(
    w: &World,
    who: &Principal,
    entity: Uuid,
    month: &str,
    input: &SheetConfirmInput,
) -> Result<SheetChange, AppError> {
    sheet::confirm(
        &w.module,
        &caller(who),
        &RequestMeta::default(),
        entity,
        month,
        input,
    )
    .await
}

pub fn with_key(facts_key: String) -> SheetConfirmInput {
    SheetConfirmInput {
        facts_key,
        without_effect: false,
        left_out: false,
        reason: None,
    }
}

/// Confirms November with the numbers as the account owner reads them now.
pub async fn confirm(w: &World, who: &Principal) -> Result<SheetChange, AppError> {
    let key = header(w, &w.owner).await.facts_key.unwrap_or_default();
    confirm_input(w, who, w.entity, MONTH, &with_key(key)).await
}

pub async fn reopen(w: &World, who: &Principal) -> Result<SheetChange, AppError> {
    sheet::reopen(
        &w.module,
        &caller(who),
        &RequestMeta::default(),
        w.entity,
        MONTH,
        &SheetReopenInput {
            reason: REASON.into(),
        },
    )
    .await
}

/// The differences of November in `status`, oldest day first.
pub async fn differences(
    w: &World,
    who: &Principal,
    status: SheetDifferenceStatus,
) -> Vec<SheetDifference> {
    sheet::differences(
        &w.module,
        &caller(who),
        &DifferenceFilter {
            legal_entity_id: w.entity,
            status,
            month: Some(MONTH.into()),
            added_to_month: None,
        },
        &page(200, None),
    )
    .await
    .unwrap()
    .items
}

pub async fn waiting(w: &World) -> Vec<SheetDifference> {
    differences(w, &w.owner, SheetDifferenceStatus::Pending).await
}

pub fn action(difference: &SheetDifference, action: SheetDifferenceAction) -> SheetDifferenceInput {
    let waiting = difference.after.overtime_waiting_minutes;
    let add = action == SheetDifferenceAction::Add;
    SheetDifferenceInput {
        action,
        accepted_minutes: (add && waiting > 0).then_some(waiting),
        reason: (!add).then(|| REASON.to_owned()),
        facts_key: difference.facts_key.clone(),
        salary_month: None,
    }
}

pub async fn settle_difference(
    w: &World,
    who: &Principal,
    id: Uuid,
    input: &SheetDifferenceInput,
) -> Result<SheetDifference, AppError> {
    sheet::decide_difference(&w.module, &caller(who), &RequestMeta::default(), id, input).await
}

/// One number of the company, read by the owner of the tables (who may read every one of them).
pub async fn count(w: &World, query: &'static str) -> i64 {
    let tenant = w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.migrator().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query_scalar(query)
        .bind(tenant)
        .fetch_one(&mut *tx)
        .await
        .unwrap()
}
