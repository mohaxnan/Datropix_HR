//! T-0149 part 2a (spec ux/15) against a real PostgreSQL (TestDb): the monthly sheet as each caller
//! sees it, decisions that keep the facts they were based on, undo, people left out, the manager's
//! answer, the confirmed sheet, paging, the settings and another company's ids. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use attendance::compute::{PunchDirection, local_instant};
use attendance::corrections::CorrectionInput;
use attendance::punches::PunchInput;
use attendance::sheet::{
    self, ItemFilter, PeopleFilter, SheetDecisionCode, SheetDecisionInput, SheetDecisionOutcome,
    SheetDecisionsInput, SheetDecisionsResult, SheetEmployee, SheetEmployeeState,
    SheetExclusionInput, SheetItem, SheetItemGroup, SheetItemSort, SheetItemState, SheetItemType,
    SheetOpinionCode, SheetOpinionInput, SheetRefusalCode, SheetStatus, TimeSheet,
};
use attendance::shifts::ShiftInput;
use attendance::{AbsenceCalendar, Attendance, CalendarFuture, LeaveSpan, PendingLeave};
use audit::RequestMeta;
use chrono::{DateTime, Datelike, NaiveDate, NaiveTime, TimeZone, Utc, Weekday};
use db::TenantTx;
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, PageRequest, TenantContext, Timestamp};
use tenancy::settings::{self, SettingChange};
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    attendance::PERMISSIONS,
]);
const MONTH: &str = "2026-11";
const REASON: &str = "Synthetic reason text";

/// No holiday and no approved leave; `employee` asked for annual leave on Thu 5 November.
struct OneRequest {
    employee: Uuid,
    request: Uuid,
}

impl AbsenceCalendar for OneRequest {
    fn holidays<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _from: NaiveDate,
        _to: NaiveDate,
    ) -> CalendarFuture<'a, BTreeSet<NaiveDate>> {
        Box::pin(async { Ok(BTreeSet::new()) })
    }

    fn approved_leave<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _employees: &'a [Uuid],
        _from: NaiveDate,
        _to: NaiveDate,
    ) -> CalendarFuture<'a, Vec<LeaveSpan>> {
        Box::pin(async { Ok(Vec::new()) })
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
                    leave_type_code: "annual".into(),
                })
                .into_iter()
                .collect())
        })
    }
}

/// November 2026 starts on a Sunday; today is Fri 11 December. Everyone works 08:00-17:00, Sunday to
/// Thursday (22 days), and was present on all of them except:
/// - BOSS (the account owner) and HRE (the HR user): absent on the 1st;
/// - STAFF (reports to MGR): absent on the 1st, 40 minutes late on the 2nd, no check-out on the 3rd,
///   one hour after the shift on the 4th, absent on the 5th with a leave request that waits.
struct World {
    db: TestDb,
    tenant: TenantContext,
    module: Attendance,
    owner: Principal,
    hr: Principal,
    manager: Principal,
    staff: Principal,
    entity: Uuid,
    other_entity: Uuid,
    boss: Uuid,
    hr_employee: Uuid,
    manager_employee: Uuid,
    staff_employee: Uuid,
    /// No user and no manager.
    unit_employee: Uuid,
    /// In the other legal entity.
    elsewhere: Uuid,
    unit: Uuid,
    request: Uuid,
}

fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

fn nov(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 11, day).unwrap()
}

fn instant(day: u32, hour: u32, minute: u32) -> DateTime<Utc> {
    local_instant(nov(day), NaiveTime::from_hms_opt(hour, minute, 0).unwrap())
}

fn work_days() -> impl Iterator<Item = u32> {
    (1..=30).filter(|d| !matches!(nov(*d).weekday(), Weekday::Fri | Weekday::Sat))
}

async fn punch(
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
async fn present(tx: &mut TenantTx, employee: Uuid, without: &[u32]) {
    for (direction, hour) in [(PunchDirection::In, 8), (PunchDirection::Out, 17)] {
        let at = work_days()
            .filter(|d| !without.contains(d))
            .map(|d| instant(d, hour, 0))
            .collect();
        punch(tx, employee, direction, at).await;
    }
}

async fn world() -> World {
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
    let calendar = Arc::new(OneRequest {
        employee: staff_employee,
        request,
    });
    let module = Attendance::new(db.app_user().clone(), clock, calendar);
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

fn page(limit: u32, cursor: Option<String>) -> PageRequest {
    PageRequest::new(Some(limit), cursor).unwrap()
}

async fn header(w: &World, who: &Principal) -> TimeSheet {
    sheet::sheet(&w.module, &caller(who), w.entity, MONTH)
        .await
        .unwrap()
}

async fn rows(w: &World, who: &Principal, filter: ItemFilter) -> Vec<SheetItem> {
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
async fn row(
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

async fn person(w: &World, who: &Principal, employee: Uuid) -> SheetEmployee {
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

fn answer(item: &SheetItem, decision: SheetDecisionCode) -> SheetDecisionInput {
    SheetDecisionInput {
        employee_id: item.employee.id,
        work_date: item.work_date,
        decision,
        accepted_minutes: None,
        reason: None,
        facts_key: item.facts_key.clone(),
    }
}

async fn decide(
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

async fn undo(w: &World, who: &Principal, decision: Uuid) -> Result<(), AppError> {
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

async fn exclude(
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

async fn include(w: &World, who: &Principal, employee: Uuid) -> Result<(), AppError> {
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

async fn opinion(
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

async fn review(w: &World, who: &Principal) -> Result<sheet::SheetTeamReviewResult, AppError> {
    sheet::team_review(
        &w.module,
        &caller(who),
        &RequestMeta::default(),
        w.entity,
        MONTH,
    )
    .await
}

async fn manual_punch(w: &World, employee: Uuid, direction: PunchDirection, at: DateTime<Utc>) {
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

async fn set(w: &World, key: &str, value: serde_json::Value) {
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

fn refused(error: &AppError, code: ErrorCode, detail: &str) {
    assert_eq!(error.code, code, "{error:?}");
    assert_eq!(error.details[0].code, detail, "{error:?}");
}

#[tokio::test]
async fn the_sheet_shows_the_month_to_whom_it_may() {
    let w = world().await;

    let all = header(&w, &w.hr).await;
    assert_eq!(all.status, SheetStatus::Open);
    assert!(!all.month_running && !all.reopened && !all.no_punches);
    assert_eq!(
        (all.version_no, all.confirmed_at, &all.confirmed_by),
        (None, None, &None)
    );
    assert_eq!(all.computed_to, Some(CivilDate::from_naive(nov(30))));
    assert_eq!(all.closes_on, CivilDate::from_naive(nov(30)));
    let c = all.counts;
    assert_eq!(
        (c.employees, c.needs_decision, c.clear, c.excluded),
        (5, 3, 2, 0)
    );
    assert_eq!(
        (c.absence, c.leave_pending, c.missing_punch, c.overtime),
        (3, 1, 1, 1)
    );
    assert_eq!((c.correction_pending, c.no_pattern, c.policy), (0, 0, 1));
    assert_eq!((c.open_items, c.must_items, c.day_changed_items), (6, 5, 0));
    // Three of five people without a punch on the 1st.
    assert_eq!(all.suspicious_days.len(), 1);
    let day = all.suspicious_days[0];
    assert_eq!(
        (day.date.as_naive(), day.scheduled, day.without_punch),
        (nov(1), 5, 3)
    );
    assert_eq!(all.team_reviews.len(), 1);
    assert_eq!(all.team_reviews[0].manager.id, w.manager_employee);
    assert_eq!(all.team_reviews[0].employee_count, 1);
    assert_eq!(all.team_reviews[0].reviewed_at, None);

    // The manager reads his team and nobody else: counts, people and rows.
    let team = header(&w, &w.manager).await;
    assert_eq!((team.counts.employees, team.counts.open_items), (1, 4));
    let seen = sheet::employees(
        &w.module,
        &caller(&w.manager),
        w.entity,
        MONTH,
        &PeopleFilter::default(),
        &page(50, None),
    )
    .await
    .unwrap();
    assert_eq!(seen.items.len(), 1);
    assert_eq!(seen.items[0].employee.id, w.staff_employee);
    assert!(!seen.items[0].own_record);
    let rows_seen = rows(&w, &w.manager, ItemFilter::default()).await;
    assert_eq!(rows_seen.len(), 4);
    assert!(rows_seen.iter().all(|r| r.employee.id == w.staff_employee));
    let outside = ItemFilter {
        employee_id: Some(w.hr_employee),
        ..ItemFilter::default()
    };
    assert!(rows(&w, &w.manager, outside).await.is_empty());

    // An employee has his own page, not the sheet.
    let error = sheet::sheet(&w.module, &caller(&w.staff), w.entity, MONTH)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);

    // The other legal entity has its own sheet; an unknown one is 404.
    let other = sheet::sheet(&w.module, &caller(&w.hr), w.other_entity, MONTH)
        .await
        .unwrap();
    assert_eq!((other.counts.employees, other.counts.clear), (1, 1));
    let error = sheet::sheet(&w.module, &caller(&w.hr), Uuid::now_v7(), MONTH)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);

    // Months: a broken text, the future, and the running one (judged through yesterday).
    for (month, detail) in [("2026-13", "INVALID_FORMAT"), ("2027-01", "IN_THE_FUTURE")] {
        let error = sheet::sheet(&w.module, &caller(&w.hr), w.entity, month)
            .await
            .unwrap_err();
        refused(&error, ErrorCode::ValidationFailed, detail);
    }
    let running = sheet::sheet(&w.module, &caller(&w.hr), w.entity, "2026-12")
        .await
        .unwrap();
    assert!(running.month_running && running.no_punches);
    let yesterday = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
    assert_eq!(running.computed_to, Some(CivilDate::from_naive(yesterday)));
    w.db.drop_database().await;
}

#[tokio::test]
async fn rows_and_totals_follow_the_judged_days() {
    let w = world().await;
    let totals = person(&w, &w.hr, w.staff_employee).await.totals;
    assert_eq!(
        (
            totals.scheduled_days,
            totals.present_days,
            totals.absent_days,
            totals.missing_punch_days
        ),
        (22, 20, 2, 1)
    );
    assert_eq!(
        (totals.late_minutes, totals.overtime_waiting_minutes),
        (40, 60)
    );

    let staff = |item_type, day| row(&w, &w.hr, w.staff_employee, day, item_type);
    let late = staff(SheetItemType::Policy, 2).await.unwrap();
    assert_eq!(
        (late.state, late.group),
        (SheetItemState::Settled, SheetItemGroup::Policy)
    );
    assert_eq!((late.late_minutes, late.deducted_minutes), (40, 0));
    let overtime = staff(SheetItemType::Overtime, 4).await.unwrap();
    assert!(overtime.must_decide && overtime.state == SheetItemState::Open);
    let minutes = overtime.overtime.unwrap();
    assert_eq!((minutes.minutes, minutes.accepted_by_pattern), (60, false));
    // The absence with a leave request that waits is its own type.
    assert!(staff(SheetItemType::Absence, 5).await.is_none());
    let waiting = staff(SheetItemType::LeavePending, 5).await.unwrap();
    let leave = waiting.leave.unwrap();
    assert_eq!(
        (leave.leave_request_id, leave.leave_type_code.as_str()),
        (w.request, "annual")
    );
    // A correction that waits is a row beside the missing punch; it is decided in its approval.
    attendance::corrections::submit(
        &w.module,
        &caller(&w.hr),
        &RequestMeta::default(),
        &CorrectionInput {
            employee_id: Some(w.staff_employee),
            work_date: CivilDate::from_naive(nov(3)),
            check_in_at: None,
            check_out_at: Some(Timestamp::from_datetime(instant(3, 17, 0))),
            reason: REASON.into(),
        },
    )
    .await
    .unwrap();
    let asked = staff(SheetItemType::CorrectionPending, 3).await.unwrap();
    assert!(asked.correction.unwrap().check_out_at.is_some());
    assert!(staff(SheetItemType::MissingPunch, 3).await.is_some());

    // Filters: the unit, the state and the name.
    let people = |filter: PeopleFilter| {
        let w = &w;
        async move {
            sheet::employees(
                &w.module,
                &caller(&w.hr),
                w.entity,
                MONTH,
                &filter,
                &page(50, None),
            )
            .await
            .unwrap()
            .items
            .iter()
            .map(|p| p.employee.id)
            .collect::<Vec<_>>()
        }
    };
    let of_unit = PeopleFilter {
        org_unit_id: Some(w.unit),
        ..PeopleFilter::default()
    };
    assert_eq!(people(of_unit).await, vec![w.unit_employee]);
    let clear = PeopleFilter {
        state: Some(SheetEmployeeState::Clear),
        ..PeopleFilter::default()
    };
    assert_eq!(
        people(clear).await,
        vec![w.manager_employee, w.unit_employee]
    );
    let named = PeopleFilter {
        q: Some("STAFF".into()),
        ..PeopleFilter::default()
    };
    assert_eq!(people(named).await, vec![w.staff_employee]);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_decision_counts_only_while_the_day_stays_as_it_was() {
    let w = world().await;
    let absence = || row(&w, &w.hr, w.staff_employee, 1, SheetItemType::Absence);
    let open = absence().await.unwrap();

    // Excusing needs a reason; then the totals move and the row is decided.
    let error = decide(&w, &w.hr, vec![answer(&open, SheetDecisionCode::Excused)])
        .await
        .unwrap_err();
    refused(&error, ErrorCode::ValidationFailed, "REASON_REQUIRED");
    let excused = SheetDecisionInput {
        reason: Some(format!("  {REASON}  ")),
        ..answer(&open, SheetDecisionCode::Excused)
    };
    let saved = decide(&w, &w.hr, vec![excused]).await.unwrap();
    assert_eq!((saved.saved, saved.refused), (1, 0));
    let first = saved.results[0].decision_id.unwrap();
    let decided = absence().await.unwrap();
    assert_eq!(decided.state, SheetItemState::Decided);
    let decision = decided.decision.unwrap();
    assert_eq!(
        (decision.id, decision.reason.as_deref()),
        (first, Some(REASON))
    );
    assert_eq!(decision.decided_by.unwrap().id, w.hr_employee);
    let totals = person(&w, &w.hr, w.staff_employee).await.totals;
    assert_eq!((totals.absent_days, totals.excused_days), (1, 1));
    let error = decide(&w, &w.hr, vec![answer(&open, SheetDecisionCode::Confirmed)])
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "ALREADY_DECIDED");

    // The audit event says who, what and when, never the reason.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let event: String = sqlx::query_scalar(
        "SELECT after_data::text FROM audit_events WHERE entity_id = $1 AND action = 'time.sheet.decide'",
    )
    .bind(first)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert!(event.contains("EXCUSED") && !event.contains(REASON));

    // Undone: open again, and only once.
    undo(&w, &w.hr, first).await.unwrap();
    assert_eq!(absence().await.unwrap().state, SheetItemState::Open);
    let error = undo(&w, &w.hr, first).await.unwrap_err();
    refused(&error, ErrorCode::Conflict, "ALREADY_UNDONE");
    let error = undo(&w, &w.hr, Uuid::now_v7()).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);

    // A part of the overtime, then one more punch: the answer no longer counts, the row returns and
    // the old facts are refused.
    let extra = || row(&w, &w.hr, w.staff_employee, 4, SheetItemType::Overtime);
    let before = extra().await.unwrap();
    let part = SheetDecisionInput {
        accepted_minutes: Some(30),
        reason: Some(REASON.into()),
        ..answer(&before, SheetDecisionCode::Accepted)
    };
    decide(&w, &w.hr, vec![part.clone()]).await.unwrap();
    let totals = person(&w, &w.hr, w.staff_employee).await.totals;
    assert_eq!(
        (
            totals.overtime_accepted_minutes,
            totals.overtime_refused_minutes,
            totals.overtime_waiting_minutes
        ),
        (30, 30, 0)
    );
    let shown = extra().await.unwrap().overtime.unwrap();
    assert_eq!(shown.accepted_this_year_minutes, 30);
    manual_punch(
        &w,
        w.staff_employee,
        PunchDirection::Out,
        instant(4, 18, 30),
    )
    .await;
    let after = extra().await.unwrap();
    assert!(after.day_changed && after.state == SheetItemState::Open);
    assert_eq!(after.overtime.as_ref().unwrap().minutes, 90);
    assert_eq!(header(&w, &w.hr).await.counts.day_changed_items, 1);
    let error = decide(&w, &w.hr, vec![part]).await.unwrap_err();
    refused(&error, ErrorCode::Conflict, "DAY_CHANGED");
    let whole = SheetDecisionInput {
        accepted_minutes: Some(90),
        ..answer(&after, SheetDecisionCode::Accepted)
    };
    decide(&w, &w.hr, vec![whole]).await.unwrap();
    let now = extra().await.unwrap();
    assert!(!now.day_changed && now.state == SheetItemState::Decided);

    // A day whose exception is gone has nothing to decide.
    let missing = row(&w, &w.hr, w.staff_employee, 3, SheetItemType::MissingPunch)
        .await
        .unwrap();
    manual_punch(&w, w.staff_employee, PunchDirection::Out, instant(3, 17, 0)).await;
    let error = decide(&w, &w.hr, vec![answer(&missing, SheetDecisionCode::Kept)])
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "DAY_CHANGED");
    w.db.drop_database().await;
}

#[tokio::test]
async fn several_decisions_are_answered_one_by_one() {
    let w = world().await;
    let get = |employee, day, kind| row(&w, &w.hr, employee, day, kind);
    let staff = get(w.staff_employee, 1, SheetItemType::Absence)
        .await
        .unwrap();
    let own = get(w.hr_employee, 1, SheetItemType::Absence).await.unwrap();
    assert!(own.own_record);
    let late = get(w.staff_employee, 2, SheetItemType::Policy)
        .await
        .unwrap();
    let confirm = |item| answer(item, SheetDecisionCode::Confirmed);

    // Nobody decides his own record, alone or in a list.
    let error = decide(&w, &w.hr, vec![confirm(&own)]).await.unwrap_err();
    refused(&error, ErrorCode::Forbidden, "OWN_RECORD");
    let wrong_row = SheetDecisionInput {
        work_date: CivilDate::from_naive(nov(8)),
        facts_key: "Present.x.x.0.0.0.0".into(),
        ..confirm(&staff)
    };
    let result = decide(
        &w,
        &w.hr,
        vec![
            confirm(&staff),
            confirm(&staff),
            confirm(&own),
            SheetDecisionInput {
                employee_id: w.elsewhere,
                ..confirm(&staff)
            },
            wrong_row,
            answer(&late, SheetDecisionCode::Waived),
            SheetDecisionInput {
                reason: Some(REASON.into()),
                ..answer(&late, SheetDecisionCode::Waived)
            },
        ],
    )
    .await
    .unwrap();
    assert_eq!((result.saved, result.refused), (1, 6));
    let codes: Vec<_> = result.results.iter().map(|r| r.code).collect();
    assert_eq!(
        codes,
        vec![
            None,
            Some(SheetRefusalCode::Duplicate),
            Some(SheetRefusalCode::OwnRecord),
            Some(SheetRefusalCode::NotFound),
            Some(SheetRefusalCode::DayChanged),
            Some(SheetRefusalCode::ReasonRequired),
            Some(SheetRefusalCode::Duplicate),
        ]
    );
    assert_eq!(result.results[0].outcome, SheetDecisionOutcome::Saved);
    assert!(result.results[0].decision_id.is_some());
    // The good one was kept.
    let kept = get(w.staff_employee, 1, SheetItemType::Absence)
        .await
        .unwrap();
    assert_eq!(kept.state, SheetItemState::Decided);

    // Waived minutes leave the deduction.
    let waived = SheetDecisionInput {
        reason: Some(REASON.into()),
        ..answer(&late, SheetDecisionCode::Waived)
    };
    decide(&w, &w.hr, vec![waived]).await.unwrap();
    let totals = person(&w, &w.hr, w.staff_employee).await.totals;
    assert_eq!((totals.late_minutes, totals.waived_minutes), (0, 40));

    // The account owner may decide his own record.
    let boss = get(w.boss, 1, SheetItemType::Absence).await.unwrap();
    decide(&w, &w.owner, vec![confirm(&boss)]).await.unwrap();

    // An empty list and one that is too long; a manager and an employee decide nothing.
    let error = decide(&w, &w.hr, vec![]).await.unwrap_err();
    refused(&error, ErrorCode::ValidationFailed, "REQUIRED");
    let many = vec![confirm(&staff); sheet::MAX_DECISIONS + 1];
    let error = decide(&w, &w.hr, many).await.unwrap_err();
    refused(&error, ErrorCode::ValidationFailed, "TOO_MANY");
    for who in [&w.manager, &w.staff] {
        let error = decide(&w, who, vec![confirm(&staff)]).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden);
    }
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_reach_of_one_unit_decides_only_there() {
    let w = world().await;
    let officer = member(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        &[("hr_officer", DataScope::OrgUnit(w.unit))],
    )
    .await;
    let item = row(&w, &w.hr, w.staff_employee, 1, SheetItemType::Absence)
        .await
        .unwrap();
    let input = answer(&item, SheetDecisionCode::Confirmed);
    let error = decide(&w, &officer, vec![input.clone()]).await.unwrap_err();
    refused(&error, ErrorCode::Forbidden, "OUT_OF_REACH");
    let id = decide(&w, &w.hr, vec![input]).await.unwrap().results[0]
        .decision_id
        .unwrap();
    let error = undo(&w, &officer, id).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let error = exclude(&w, &officer, w.staff_employee, REASON)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    exclude(&w, &officer, w.unit_employee, REASON)
        .await
        .unwrap();
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_person_left_out_has_no_rows_until_he_is_back() {
    let w = world().await;
    let item = row(&w, &w.hr, w.staff_employee, 1, SheetItemType::Absence)
        .await
        .unwrap();
    for (reason, detail) in [("  ", "REQUIRED"), ("ab", "INVALID_LENGTH")] {
        let error = exclude(&w, &w.hr, w.staff_employee, reason)
            .await
            .unwrap_err();
        refused(&error, ErrorCode::ValidationFailed, detail);
    }
    let error = exclude(&w, &w.hr, w.hr_employee, REASON).await.unwrap_err();
    refused(&error, ErrorCode::Forbidden, "OWN_RECORD");
    for stranger in [w.elsewhere, Uuid::now_v7()] {
        let error = exclude(&w, &w.hr, stranger, REASON).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound);
    }
    let error = include(&w, &w.hr, w.staff_employee).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound, "he is not left out");

    exclude(&w, &w.hr, w.staff_employee, "The first text")
        .await
        .unwrap();
    let replaced = exclude(&w, &w.hr, w.staff_employee, REASON).await.unwrap();
    assert_eq!(replaced.reason, REASON);
    let out = person(&w, &w.hr, w.staff_employee).await;
    assert_eq!(
        (out.state, out.open_items),
        (SheetEmployeeState::Excluded, 0)
    );
    assert_eq!(out.exclusion.unwrap().reason, REASON);
    let counts = header(&w, &w.hr).await.counts;
    assert_eq!(
        (counts.excluded, counts.needs_decision, counts.open_items),
        (1, 2, 2)
    );
    let confirmed = answer(&item, SheetDecisionCode::Confirmed);
    let error = decide(&w, &w.hr, vec![confirmed.clone()])
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "NOT_APPLICABLE");

    include(&w, &w.hr, w.staff_employee).await.unwrap();
    let back = person(&w, &w.hr, w.staff_employee).await;
    assert_eq!(
        (back.state, back.open_items),
        (SheetEmployeeState::NeedsDecision, 4)
    );
    decide(&w, &w.hr, vec![confirmed]).await.unwrap();
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_manager_answers_for_his_team_and_decides_nothing() {
    let w = world().await;
    use SheetOpinionCode::{Assigned, DidNotAttend, WorkedOrExcused};

    opinion(&w, &w.manager, w.staff_employee, 1, DidNotAttend, None)
        .await
        .unwrap();
    let second = opinion(
        &w,
        &w.manager,
        w.staff_employee,
        1,
        WorkedOrExcused,
        Some(" He worked outside "),
    )
    .await
    .unwrap();
    assert_eq!(second.given_by.unwrap().id, w.manager_employee);
    opinion(&w, &w.manager, w.staff_employee, 4, Assigned, None)
        .await
        .unwrap();
    let absence = row(&w, &w.hr, w.staff_employee, 1, SheetItemType::Absence)
        .await
        .unwrap();
    assert_eq!(
        absence.state,
        SheetItemState::Open,
        "evidence, not a decision"
    );
    let shown = absence.opinion.unwrap();
    assert_eq!(
        (shown.opinion, shown.note.as_deref()),
        (WorkedOrExcused, Some("He worked outside"))
    );
    let filtered = rows(
        &w,
        &w.hr,
        ItemFilter {
            opinion: Some(WorkedOrExcused),
            ..ItemFilter::default()
        },
    )
    .await;
    assert_eq!(filtered.len(), 1);

    // Nothing of that kind on the day; people outside the team; himself; HR does not answer.
    let error = opinion(&w, &w.manager, w.staff_employee, 8, DidNotAttend, None)
        .await
        .unwrap_err();
    refused(&error, ErrorCode::Conflict, "NOT_APPLICABLE");
    for outside in [w.hr_employee, w.manager_employee] {
        let error = opinion(&w, &w.manager, outside, 1, DidNotAttend, None)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden);
    }
    for who in [&w.hr, &w.staff] {
        let error = opinion(&w, who, w.staff_employee, 1, DidNotAttend, None)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden);
    }

    // An HR user does not see the answer given about himself.
    opinion(&w, &w.owner, w.hr_employee, 1, DidNotAttend, None)
        .await
        .unwrap();
    let own = row(&w, &w.hr, w.hr_employee, 1, SheetItemType::Absence)
        .await
        .unwrap();
    assert!(own.own_record && own.opinion.is_none());
    let seen = row(&w, &w.owner, w.hr_employee, 1, SheetItemType::Absence)
        .await
        .unwrap();
    assert!(seen.opinion.is_some());

    // "My team is reviewed".
    let reviewed = review(&w, &w.manager).await.unwrap();
    assert_eq!(reviewed.employee_count, 1);
    let sheet = header(&w, &w.hr).await;
    assert!(sheet.team_reviews[0].reviewed_at.is_some());
    assert_eq!(header(&w, &w.manager).await.team_reviews.len(), 1);
    for who in [&w.hr, &w.staff] {
        let error = review(&w, who).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden);
    }
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_confirmed_sheet_takes_no_answer() {
    let w = world().await;
    let item = row(&w, &w.hr, w.staff_employee, 1, SheetItemType::Absence)
        .await
        .unwrap();
    let confirmed = answer(&item, SheetDecisionCode::Confirmed);
    let id = decide(&w, &w.hr, vec![confirmed.clone()])
        .await
        .unwrap()
        .results[0]
        .decision_id
        .unwrap();
    // As part 2b will confirm it.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let version: Uuid = sqlx::query_scalar(
        "INSERT INTO time_sheet_versions (tenant_id, sheet_id, version_no, closed_through, policy, \
         confirmed_by_membership_id) SELECT tenant_id, id, 1, DATE '2026-11-30', '{}', $2 FROM time_sheets \
         WHERE tenant_id = $1 RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.owner.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE time_sheets SET current_version_id = $2 WHERE tenant_id = $1")
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(version)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let sheet = header(&w, &w.hr).await;
    assert_eq!(
        (sheet.status, sheet.version_no),
        (SheetStatus::Confirmed, Some(1))
    );
    assert_eq!(sheet.confirmed_by.unwrap().id, w.boss);
    for error in [
        decide(&w, &w.hr, vec![confirmed]).await.unwrap_err(),
        undo(&w, &w.hr, id).await.unwrap_err(),
        exclude(&w, &w.hr, w.staff_employee, REASON)
            .await
            .unwrap_err(),
        include(&w, &w.hr, w.staff_employee).await.unwrap_err(),
        opinion(
            &w,
            &w.manager,
            w.staff_employee,
            1,
            SheetOpinionCode::DidNotAttend,
            None,
        )
        .await
        .unwrap_err(),
        review(&w, &w.manager).await.unwrap_err(),
    ] {
        refused(&error, ErrorCode::Conflict, "SHEET_CONFIRMED");
    }
    w.db.drop_database().await;
}

#[tokio::test]
async fn pages_hold_every_row_once() {
    let w = world().await;
    for sort in [SheetItemSort::Date, SheetItemSort::Employee] {
        let filter = ItemFilter {
            sort,
            ..ItemFilter::default()
        };
        let whole: Vec<_> = rows(&w, &w.hr, filter.clone())
            .await
            .iter()
            .map(|r| (r.item_type, r.work_date, r.employee.id))
            .collect();
        assert_eq!(whole.len(), 6);
        let mut paged = Vec::new();
        let mut cursor = None;
        loop {
            let part = sheet::items(
                &w.module,
                &caller(&w.hr),
                w.entity,
                MONTH,
                &filter,
                &page(4, cursor),
            )
            .await
            .unwrap();
            assert_eq!(part.total, 6, "the number that match, on every page");
            paged.extend(
                part.items
                    .iter()
                    .map(|r| (r.item_type, r.work_date, r.employee.id)),
            );
            cursor = part.page.next_cursor().map(str::to_owned);
            if cursor.is_none() {
                break;
            }
        }
        assert_eq!(paged, whole);
    }
    let mut people = Vec::new();
    let mut cursor = None;
    loop {
        let part = sheet::employees(
            &w.module,
            &caller(&w.hr),
            w.entity,
            MONTH,
            &PeopleFilter::default(),
            &page(2, cursor),
        )
        .await
        .unwrap();
        people.extend(part.items.iter().map(|p| p.employee.employee_code.clone()));
        cursor = part.page.next_cursor().map(str::to_owned);
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(people, ["BOSS", "HRE", "MGR", "STAFF", "UNIT1"]);
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_settings_shape_the_sheet() {
    let w = world().await;
    let late = || row(&w, &w.hr, w.staff_employee, 2, SheetItemType::Policy);
    let waived = SheetDecisionInput {
        reason: Some(REASON.into()),
        ..answer(&late().await.unwrap(), SheetDecisionCode::Waived)
    };
    set(&w, settings::LATE_DEDUCTION, "MINUTE_RATE".into()).await;
    set(&w, settings::LATE_ROUNDING_MINUTES, 15.into()).await;
    let rounded = late().await.unwrap();
    assert_eq!((rounded.late_minutes, rounded.deducted_minutes), (30, 30));
    // The facts hold the exact minutes: another step does not end a decision.
    assert_eq!(rounded.facts_key, waived.facts_key);
    decide(&w, &w.hr, vec![waived]).await.unwrap();
    set(&w, settings::LATE_ROUNDING_MINUTES, 0.into()).await;
    let decided = late().await.unwrap();
    assert_eq!(decided.state, SheetItemState::Decided);
    assert_eq!((decided.late_minutes, decided.deducted_minutes), (40, 0));

    // A closing day: the days after it are not on this sheet.
    set(&w, settings::SHEET_CLOSE_DAY, "20".into()).await;
    let sheet = header(&w, &w.hr).await;
    assert_eq!(sheet.closes_on, CivilDate::from_naive(nov(20)));
    assert_eq!(sheet.computed_to, Some(CivilDate::from_naive(nov(20))));
    assert_eq!(sheet.policy.close_day, Some(20));
    let totals = person(&w, &w.hr, w.unit_employee).await.totals;
    assert_eq!((totals.scheduled_days, totals.present_days), (15, 15));
    w.db.drop_database().await;
}

#[tokio::test]
async fn another_company_gets_404_for_every_id() {
    let w = world().await;
    let item = row(&w, &w.hr, w.staff_employee, 1, SheetItemType::Absence)
        .await
        .unwrap();
    let input = answer(&item, SheetDecisionCode::Confirmed);
    let id = decide(&w, &w.hr, vec![input.clone()])
        .await
        .unwrap()
        .results[0]
        .decision_id
        .unwrap();

    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    let mut tx = w.db.app_user().begin_tenant(&other).await.unwrap();
    let their_entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Other') RETURNING id",
    )
    .bind(other.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let who = caller(&stranger);
    let meta = RequestMeta::default();
    // With the entity of the first company, then with their own entity and the first company's people.
    for entity in [w.entity, their_entity] {
        let decisions = SheetDecisionsInput {
            decisions: vec![input.clone()],
        };
        let reason = SheetExclusionInput {
            reason: REASON.into(),
        };
        let answer = SheetOpinionInput {
            employee_id: w.staff_employee,
            work_date: item.work_date,
            opinion: SheetOpinionCode::DidNotAttend,
            note: None,
        };
        for error in [
            sheet::decide(&w.module, &who, &meta, entity, MONTH, &decisions)
                .await
                .unwrap_err(),
            sheet::undo(&w.module, &who, &meta, entity, MONTH, id)
                .await
                .unwrap_err(),
            sheet::exclude(
                &w.module,
                &who,
                &meta,
                entity,
                MONTH,
                w.staff_employee,
                &reason,
            )
            .await
            .unwrap_err(),
            sheet::include(&w.module, &who, &meta, entity, MONTH, w.staff_employee)
                .await
                .unwrap_err(),
            sheet::opinion(&w.module, &who, &meta, entity, MONTH, &answer)
                .await
                .unwrap_err(),
        ] {
            assert_eq!(error.code, ErrorCode::NotFound);
        }
    }
    let error = sheet::sheet(&w.module, &who, w.entity, MONTH)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let empty = sheet::sheet(&w.module, &who, their_entity, MONTH)
        .await
        .unwrap();
    assert_eq!(empty.counts.employees, 0);
    w.db.drop_database().await;
}
