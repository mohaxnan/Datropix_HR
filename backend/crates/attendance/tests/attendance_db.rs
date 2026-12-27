//! T-0120 attendance against a real PostgreSQL (TestDb): shifts + an org-unit assignment, the
//! biometric file import (bad lines, re-import), manual punches, the computed days (present, late,
//! early leave, missing punch, absent, weekend, holiday, on leave), a correction through the
//! approvals chain (direct manager, then HR) → outbox → worker job, the monthly summary per scope,
//! and tenant isolation. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use approvals::requests::{Decision, DecisionInput};
use attendance::compute::{DayStatus, PunchDirection, local_instant};
use attendance::corrections::{CorrectionInput, CorrectionStatus};
use attendance::punches::{PunchImportInput, PunchInput};
use attendance::report::AttendanceDay;
use attendance::shifts::{ShiftAssignmentInput, ShiftInput};
use attendance::{AbsenceCalendar, Attendance, CalendarFuture, LeaveSpan};
use audit::RequestMeta;
use chrono::{NaiveDate, NaiveTime, TimeZone, Utc};
use db::TenantTx;
use db::testing::TestDb;
use jobs::{Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{CivilDate, ErrorCode, FakeClock, PageRequest, TenantContext, Timestamp};
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    attendance::PERMISSIONS,
]);

/// A holiday on Tue 10 Nov 2026 and annual leave of `employee` on 17–18 Nov.
struct FixedCalendar {
    employee: Uuid,
}

impl AbsenceCalendar for FixedCalendar {
    fn holidays<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        from: NaiveDate,
        to: NaiveDate,
    ) -> CalendarFuture<'a, BTreeSet<NaiveDate>> {
        Box::pin(async move {
            let day = ymd(2026, 11, 10);
            Ok((from..=to)
                .contains(&day)
                .then_some(day)
                .into_iter()
                .collect())
        })
    }

    fn approved_leave<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        employees: &'a [Uuid],
        _from: NaiveDate,
        _to: NaiveDate,
    ) -> CalendarFuture<'a, Vec<LeaveSpan>> {
        Box::pin(async move {
            Ok(employees
                .contains(&self.employee)
                .then(|| LeaveSpan {
                    employee_id: self.employee,
                    start: ymd(2026, 11, 17),
                    end: ymd(2026, 11, 18),
                    leave_type_code: "annual".into(),
                    half: None,
                })
                .into_iter()
                .collect())
        })
    }
}

struct World {
    db: TestDb,
    module: Attendance,
    owner: Principal,
    hr: Principal,
    manager: Principal,
    staff: Principal,
    /// The manager (linked to `manager`), staff (linked to `staff`, reports to the manager) and an
    /// employee of the org unit `unit` (no user).
    manager_employee: Uuid,
    staff_employee: Uuid,
    unit_employee: Uuid,
    unit: Uuid,
}

fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

fn date(y: i32, m: u32, d: u32) -> CivilDate {
    CivilDate::from_naive(ymd(y, m, d))
}

/// Local Saudi time.
fn at(m: u32, d: u32, h: u32, min: u32) -> Timestamp {
    Timestamp::from_datetime(local_instant(
        ymd(2026, m, d),
        NaiveTime::from_hms_opt(h, min, 0).unwrap(),
    ))
}

async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let manager = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("manager", DataScope::Team)],
    )
    .await;
    let staff = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("employee", DataScope::OwnSelf)],
    )
    .await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let t = *tenant.tenant_id.as_uuid();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let unit: Uuid = sqlx::query_scalar(
        "INSERT INTO org_units (tenant_id, name_ar, name_en) VALUES ($1, 'المستودع', 'Warehouse') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let employee = |code: &'static str, unit: Option<Uuid>| {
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
    let manager_employee = employee("MGR", None).fetch_one(&mut *tx).await.unwrap();
    let staff_employee = employee("STAFF", None).fetch_one(&mut *tx).await.unwrap();
    let unit_employee = employee("UNIT1", Some(unit))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    for (id, membership) in [
        (manager_employee, manager.membership_id),
        (staff_employee, staff.membership_id),
    ] {
        people::directory::seed_user_link(&mut tx, id, membership)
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
    tx.commit().await.unwrap();
    // 2026-12-11 12:00 Riyadh.
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    let module = Attendance::new(
        db.app_user().clone(),
        clock,
        Arc::new(FixedCalendar {
            employee: staff_employee,
        }),
    );
    World {
        db,
        module,
        owner,
        hr,
        manager,
        staff,
        manager_employee,
        staff_employee,
        unit_employee,
        unit,
    }
}

async fn drain(w: &World) {
    let mut registry = JobRegistry::new();
    registry
        .register_job(
            attendance::decision::DECISION_JOB,
            attendance::decision::DecisionHandler {
                calendar: w.module.calendar.clone(),
            },
            jobs::JobOptions::default(),
        )
        .unwrap();
    for event in [
        approvals::REQUEST_APPROVED,
        approvals::REQUEST_REJECTED,
        approvals::REQUEST_CANCELLED,
    ] {
        registry
            .subscribe(event, attendance::decision::DECISION_JOB, Retry::UpTo(3))
            .unwrap();
    }
    let worker = Worker::new(
        w.db.app_worker().clone(),
        registry,
        WorkerConfig::new("attendance-test"),
    )
    .unwrap();
    for _ in 0..20 {
        if worker.run_once().await.unwrap() == 0 {
            return;
        }
    }
    panic!("the queue did not drain");
}

async fn decide(w: &World, who: &Principal, approval_request: Uuid) {
    let engine = &w.module.approvals;
    let detail = approvals::requests::get(engine, &caller(&w.owner), approval_request)
        .await
        .unwrap();
    approvals::requests::decide(
        engine,
        &caller(who),
        &RequestMeta::default(),
        approval_request,
        &DecisionInput {
            decision: Decision::Approve,
            activation: detail.request.activation,
            comment: None,
        },
    )
    .await
    .unwrap();
}

async fn days(
    w: &World,
    who: &Principal,
    employee: Uuid,
    from: CivilDate,
    to: CivilDate,
) -> Vec<AttendanceDay> {
    attendance::report::employee_days(&w.module, &caller(who), employee, from, to)
        .await
        .unwrap()
        .days
}

fn shift_input(code: &str, start: &str, end: &str, grace: i32, is_default: bool) -> ShiftInput {
    ShiftInput {
        code: code.into(),
        name_ar: "وردية".into(),
        name_en: format!("{code} shift"),
        start_time: start.into(),
        end_time: end.into(),
        grace_minutes: grace,
        work_days: vec![7, 1, 2, 3, 4],
        is_default,
        active: true,
    }
}

const FILE: &str = "Employee Code,Timestamp,Direction\n\
STAFF,2026-11-01 07:58,IN\n\
STAFF,2026-11-01 17:03,OUT\n\
STAFF,2026-11-02 08:40,IN\n\
STAFF,2026-11-02 17:00,OUT\n\
STAFF,2026-11-03 08:00,IN\n\
STAFF,2026-11-03 16:00,OUT\n\
STAFF,2026-11-04 08:05,IN\n\
NOBODY,2026-11-04 08:05,IN\n\
STAFF,not a time,IN\n\
UNIT1,2026-11-01 07:30,IN\n\
UNIT1,2026-11-01 16:00,OUT\n";

#[tokio::test]
async fn punches_become_days_and_a_correction_runs_through_approvals() {
    let w = world().await;
    let meta = RequestMeta::default();

    // Seeded on first use: the DEFAULT shift. HR makes DAY the default and gives the unit EARLY.
    let shifts = attendance::shifts::list(&w.module, &caller(&w.staff))
        .await
        .unwrap();
    assert_eq!(shifts.items.len(), 1);
    assert!(shifts.items[0].is_default);
    let day = attendance::shifts::create(
        &w.module,
        &caller(&w.hr),
        &meta,
        &shift_input("DAY", "08:00", "17:00", 15, true),
    )
    .await
    .unwrap();
    let early = attendance::shifts::create(
        &w.module,
        &caller(&w.hr),
        &meta,
        &shift_input("EARLY", "07:00", "16:00", 10, false),
    )
    .await
    .unwrap();
    let shifts = attendance::shifts::list(&w.module, &caller(&w.staff))
        .await
        .unwrap();
    assert_eq!(
        shifts
            .items
            .iter()
            .filter(|s| s.is_default)
            .map(|s| s.id)
            .collect::<Vec<_>>(),
        vec![day.id],
        "one default per company"
    );
    let duplicate = attendance::shifts::create(
        &w.module,
        &caller(&w.hr),
        &meta,
        &shift_input("DAY", "08:00", "17:00", 15, false),
    )
    .await
    .unwrap_err();
    assert_eq!(duplicate.code, ErrorCode::Conflict);
    let refused = attendance::shifts::create(
        &w.module,
        &caller(&w.manager),
        &meta,
        &shift_input("OTHER", "08:00", "17:00", 15, false),
    )
    .await
    .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    attendance::shifts::create_assignment(
        &w.module,
        &caller(&w.hr),
        &meta,
        &ShiftAssignmentInput {
            shift_id: early.id,
            employee_id: None,
            org_unit_id: Some(w.unit),
            effective_from: date(2026, 1, 1),
            effective_to: None,
        },
    )
    .await
    .unwrap();

    // The biometric file: 9 valid lines, an unknown code and a bad timestamp; re-import adds nothing.
    let input = PunchImportInput { csv: FILE.into() };
    let refused = attendance::punches::import(&w.module, &caller(&w.staff), &meta, &input)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    let imported = attendance::punches::import(&w.module, &caller(&w.hr), &meta, &input)
        .await
        .unwrap();
    assert_eq!(
        (imported.valid_lines, imported.imported, imported.duplicates),
        (9, 9, 0)
    );
    // The audit row says which time the file is about (T-0223).
    let mut tx = w.db.app_user().begin_tenant(&w.hr.tenant).await.unwrap();
    let times: (bool, bool) = sqlx::query_as(
        "SELECT after_data ? 'first_punched_at', after_data ->> 'first_punched_at' <= after_data ->> 'last_punched_at' \
         FROM audit_events WHERE tenant_id = $1 AND action = 'time.punch.import'",
    )
    .bind(w.hr.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(times, (true, true));
    let codes: Vec<(u64, &str)> = imported
        .errors
        .iter()
        .map(|e| (e.line, e.code.as_str()))
        .collect();
    assert_eq!(
        codes,
        vec![(9, "UNKNOWN_EMPLOYEE"), (10, "INVALID_TIMESTAMP")]
    );
    let again = attendance::punches::import(&w.module, &caller(&w.hr), &meta, &input)
        .await
        .unwrap();
    assert_eq!((again.imported, again.duplicates), (0, 9));

    // A manual punch; the same one again is a conflict; the future is refused.
    let punch = PunchInput {
        employee_id: w.staff_employee,
        punched_at: at(11, 13, 7, 55),
        direction: PunchDirection::In,
        note: Some("  Synthetic: the device was down  ".into()),
    };
    let stored = attendance::punches::create(&w.module, &caller(&w.hr), &meta, &punch)
        .await
        .unwrap();
    // T-0149 G12: the note is stored trimmed, bounded, and never in the audit log.
    assert_eq!(
        stored.note.as_deref(),
        Some("Synthetic: the device was down")
    );
    for note in ["ab".to_owned(), "x".repeat(301)] {
        let bad = PunchInput {
            punched_at: at(11, 13, 7, 56),
            note: Some(note),
            ..punch.clone()
        };
        let error = attendance::punches::create(&w.module, &caller(&w.hr), &meta, &bad)
            .await
            .unwrap_err();
        assert_eq!(error.details[0].field, "note");
        assert_eq!(error.details[0].code, "INVALID_LENGTH");
    }
    let mut tx = w.db.app_user().begin_tenant(&w.hr.tenant).await.unwrap();
    let audited: String = sqlx::query_scalar(
        "SELECT after_data::text FROM audit_events WHERE entity_id = $1 AND action = 'time.punch.create'",
    )
    .bind(stored.id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert!(!audited.contains("device was down"));
    let error = attendance::punches::create(&w.module, &caller(&w.hr), &meta, &punch)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    let future = PunchInput {
        punched_at: at(12, 12, 8, 0),
        ..punch.clone()
    };
    let error = attendance::punches::create(&w.module, &caller(&w.hr), &meta, &future)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    let listed = attendance::punches::list(
        &w.module,
        &caller(&w.staff),
        w.staff_employee,
        date(2026, 11, 1),
        date(2026, 11, 30),
        &PageRequest::new(Some(3), None).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(listed.items.len(), 3);
    assert!(listed.page.has_more());

    // The days (staff reads his own): Sun 1 – Tue 10 Nov.
    let first = days(
        &w,
        &w.staff,
        w.staff_employee,
        date(2026, 11, 1),
        date(2026, 11, 10),
    )
    .await;
    let summary: Vec<(DayStatus, i64, i64, bool)> = first
        .iter()
        .map(|d| {
            (
                d.status,
                d.late_minutes,
                d.early_leave_minutes,
                d.missing_punch,
            )
        })
        .collect();
    assert_eq!(
        summary,
        vec![
            (DayStatus::Present, 0, 0, false),  // Sun 1: 07:58–17:03
            (DayStatus::Present, 40, 0, false), // Mon 2: 40 min late (beyond 15 grace)
            (DayStatus::Present, 0, 60, false), // Tue 3: left at 16:00
            (DayStatus::Present, 0, 0, true),   // Wed 4: no check-out
            (DayStatus::Absent, 0, 0, false),   // Thu 5
            (DayStatus::Weekend, 0, 0, false),  // Fri 6
            (DayStatus::Weekend, 0, 0, false),  // Sat 7
            (DayStatus::Absent, 0, 0, false),   // Sun 8
            (DayStatus::Absent, 0, 0, false),   // Mon 9
            (DayStatus::Holiday, 0, 0, false),  // Tue 10
        ]
    );
    assert_eq!(first[0].worked_minutes, 545);
    assert_eq!(first[0].shift_id, Some(day.id));
    let leave = days(
        &w,
        &w.hr,
        w.staff_employee,
        date(2026, 11, 17),
        date(2026, 11, 18),
    )
    .await;
    assert!(
        leave
            .iter()
            .all(|d| d.status == DayStatus::OnLeave
                && d.leave_type_code.as_deref() == Some("annual"))
    );
    // The unit employee works the EARLY shift: 07:30 is 30 minutes late (grace 10).
    let unit = days(
        &w,
        &w.hr,
        w.unit_employee,
        date(2026, 11, 1),
        date(2026, 11, 1),
    )
    .await;
    assert_eq!(
        (unit[0].shift_id, unit[0].late_minutes),
        (Some(early.id), 30)
    );

    // Scope: staff cannot read his manager; the manager reads his report.
    let error = attendance::report::employee_days(
        &w.module,
        &caller(&w.staff),
        w.manager_employee,
        date(2026, 11, 1),
        date(2026, 11, 2),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    days(
        &w,
        &w.manager,
        w.staff_employee,
        date(2026, 11, 1),
        date(2026, 11, 2),
    )
    .await;
    // Days are computed up to yesterday (today is 11 Dec).
    let recent = attendance::report::employee_days(
        &w.module,
        &caller(&w.staff),
        w.staff_employee,
        date(2026, 12, 9),
        date(2026, 12, 20),
    )
    .await
    .unwrap();
    assert_eq!(recent.computed_to, Some(date(2026, 12, 10)));
    assert_eq!(recent.days.len(), 2);

    // A correction of Wed 4 Nov (forgot to check out): manager, then HR, then the worker job.
    let correction_input = CorrectionInput {
        employee_id: None,
        work_date: date(2026, 11, 4),
        check_in_at: None,
        check_out_at: Some(at(11, 4, 17, 0)),
        reason: "Forgot to check out".into(),
    };
    let correction =
        attendance::corrections::submit(&w.module, &caller(&w.staff), &meta, &correction_input)
            .await
            .unwrap();
    assert_eq!(correction.status, CorrectionStatus::Pending);
    assert_eq!(correction.employee_id, w.staff_employee);
    let error =
        attendance::corrections::submit(&w.module, &caller(&w.staff), &meta, &correction_input)
            .await
            .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    let outside = CorrectionInput {
        check_out_at: Some(at(11, 7, 17, 0)),
        ..correction_input.clone()
    };
    let error = attendance::corrections::submit(&w.module, &caller(&w.staff), &meta, &outside)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    let approval = correction.approval_request_id.unwrap();
    decide(&w, &w.manager, approval).await;
    drain(&w).await;
    let still = attendance::corrections::get(&w.module, &caller(&w.staff), correction.id)
        .await
        .unwrap();
    assert_eq!(
        still.status,
        CorrectionStatus::Pending,
        "step 2 (HR) is open"
    );
    decide(&w, &w.hr, approval).await;
    drain(&w).await;
    drain(&w).await;
    let done = attendance::corrections::get(&w.module, &caller(&w.staff), correction.id)
        .await
        .unwrap();
    assert_eq!(done.status, CorrectionStatus::Approved);
    assert_eq!(
        audited_decisions(&w, "time.correction.decide", correction.id).await,
        ["APPROVED"]
    );
    let fixed = days(
        &w,
        &w.staff,
        w.staff_employee,
        date(2026, 11, 4),
        date(2026, 11, 4),
    )
    .await;
    assert!(fixed[0].corrected && !fixed[0].missing_punch);
    assert_eq!(fixed[0].worked_minutes, 535);
    let mine = attendance::corrections::list(
        &w.module,
        &caller(&w.staff),
        attendance::corrections::CorrectionFilter::default(),
        &PageRequest::new(None, None).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(mine.items.len(), 1);

    // The monthly summary: HR sees all three, the manager his report, staff himself.
    let page = PageRequest::new(None, None).unwrap();
    let all = attendance::report::monthly_summary(&w.module, &caller(&w.hr), "2026-11", &page)
        .await
        .unwrap();
    assert_eq!(all.items.len(), 3);
    let staff_totals = all
        .items
        .iter()
        .find(|i| i.employee_id == w.staff_employee)
        .unwrap()
        .totals;
    assert_eq!(staff_totals.late_minutes, 40);
    assert_eq!(staff_totals.early_leave_minutes, 60);
    assert_eq!(staff_totals.holiday_days, 1);
    assert_eq!(staff_totals.leave_days, 2);
    assert_eq!(staff_totals.missing_punch_days, 0, "corrected");
    let team =
        attendance::report::monthly_summary(&w.module, &caller(&w.manager), "2026-11", &page)
            .await
            .unwrap();
    assert_eq!(
        team.items.iter().map(|i| i.employee_id).collect::<Vec<_>>(),
        vec![w.staff_employee]
    );
    let own = attendance::report::monthly_summary(&w.module, &caller(&w.staff), "2026-11", &page)
        .await
        .unwrap();
    assert_eq!(own.items.len(), 1);
    let error = attendance::report::monthly_summary(&w.module, &caller(&w.hr), "2026-13", &page)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);

    // Another company sees nothing of it.
    let other: TenantContext = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    let error = attendance::corrections::get(&w.module, &caller(&stranger), correction.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = attendance::report::employee_days(
        &w.module,
        &caller(&stranger),
        w.staff_employee,
        date(2026, 11, 1),
        date(2026, 11, 2),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let foreign = attendance::punches::import(
        &w.module,
        &caller(&stranger),
        &meta,
        &PunchImportInput {
            csv: "STAFF,2026-11-05 08:00,IN\n".into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(foreign.imported, 0);
    assert_eq!(foreign.errors[0].code, "UNKNOWN_EMPLOYEE");
    let theirs =
        attendance::report::monthly_summary(&w.module, &caller(&stranger), "2026-11", &page)
            .await
            .unwrap();
    assert!(theirs.items.is_empty());
    w.db.drop_database().await;
}

/// T-0194: HR sends a correction for an employee. His approver (inbox and detail), the sender (own
/// requests) and the employee himself read his name on the request, although neither the approver
/// nor the employee may open the employee record. A colleague and another company get nothing. A
/// second correction of the waiting day is refused, whoever sends it.
#[tokio::test]
async fn a_request_sent_for_an_employee_names_him_to_those_who_may_read_it() {
    let w = world().await;
    let meta = RequestMeta::default();
    let mut input = CorrectionInput {
        employee_id: Some(w.staff_employee),
        work_date: date(2026, 11, 4),
        check_in_at: None,
        check_out_at: Some(at(11, 4, 17, 0)),
        reason: "Forgot to check out".into(),
    };
    let correction = attendance::corrections::submit(&w.module, &caller(&w.hr), &meta, &input)
        .await
        .unwrap();
    let approval = correction.approval_request_id.unwrap();
    let engine = &w.module.approvals;
    let page = PageRequest::new(Some(10), None).unwrap();
    let names_him = |request: &approvals::requests::ApprovalRequest| {
        assert_eq!(request.id, approval);
        assert_eq!(request.requester_membership_id, w.hr.membership_id);
        let subject = request.subject.as_ref().unwrap();
        assert_eq!(subject.id, w.staff_employee);
        assert_eq!(subject.employee_code, "STAFF");
        assert_eq!(subject.full_name_ar, "موظف تجريبي");
    };

    let waiting = approvals::requests::inbox(engine, &caller(&w.manager), &page)
        .await
        .unwrap();
    assert_eq!(waiting.items.len(), 1);
    names_him(&waiting.items[0]);
    let sent = approvals::requests::list_mine(engine, &caller(&w.hr), &page)
        .await
        .unwrap();
    assert_eq!(sent.items.len(), 1);
    names_him(&sent.items[0]);
    for reader in [&w.manager, &w.staff] {
        let who = caller(reader);
        let detail = approvals::requests::get(engine, &who, approval)
            .await
            .unwrap();
        names_him(&detail.request);
        let ctx = people::Ctx {
            database: w.db.app_user(),
            keyring: None,
            caller: &who,
        };
        let refused = people::employees::get(&ctx, w.staff_employee)
            .await
            .unwrap_err();
        assert_eq!(refused.code, ErrorCode::Forbidden);
    }

    // A colleague, and the owner of another company.
    let colleague = member(
        w.db.migrator(),
        w.db.app_user(),
        w.hr.tenant,
        &[("employee", DataScope::OwnSelf)],
    )
    .await;
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let foreign =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    for (reader, code) in [
        (&colleague, ErrorCode::Forbidden),
        (&foreign, ErrorCode::NotFound),
    ] {
        let refused = approvals::requests::get(engine, &caller(reader), approval)
            .await
            .unwrap_err();
        assert_eq!(refused.code, code);
        for list in [
            approvals::requests::inbox(engine, &caller(reader), &page).await,
            approvals::requests::list_mine(engine, &caller(reader), &page).await,
        ] {
            assert!(list.unwrap().items.is_empty());
        }
    }

    for (sender, employee) in [(&w.hr, Some(w.staff_employee)), (&w.staff, None)] {
        input.employee_id = employee;
        let refused = attendance::corrections::submit(&w.module, &caller(sender), &meta, &input)
            .await
            .unwrap_err();
        assert_eq!(refused.code, ErrorCode::Conflict);
        assert_eq!(refused.details[0].code, "PENDING_EXISTS");
    }
    w.db.drop_database().await;
}

/// The statuses the decision job wrote to the audit log for `action` on a record, oldest first (T-0223).
async fn audited_decisions(w: &World, action: &str, id: Uuid) -> Vec<String> {
    let mut tx = w.db.app_user().begin_tenant(&w.staff.tenant).await.unwrap();
    let statuses = sqlx::query_scalar(
        "SELECT after_data ->> 'status' FROM audit_events WHERE tenant_id = $1 AND action = $2 AND entity_id = $3 \
         AND actor_kind = 'SYSTEM' ORDER BY occurred_at",
    )
    .bind(w.staff.tenant.tenant_id.as_uuid())
    .bind(action)
    .bind(id)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    statuses
}
