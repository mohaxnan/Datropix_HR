//! T-0253 S2 part A against a real PostgreSQL: a pay run that reads attendance live with half-day leaves in the
//! month. The leave rows are written as S1 stores them (the company switch stays off until part B). Everybody
//! earns 13 000.00 SAR and works Sunday to Thursday 08:00-16:00 without grace, so the halves of a day are
//! 08:00-12:00 and 12:00-16:00, and each of them does something else on Monday 16 November 2026.
//!
//! The figures: a day = 1 300 000 / 30 = 43 333.33 halalas -> 43 333; half a day = 1 300 000 x 50 / 3000 =
//! 21 666.67 -> 21 667. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use attendance::AbsenceCalendar;
use attendance::compute::{DayStatus, local_instant};
use attendance::half_leave::{LeaveDayPart, LeaveHalf};
use audit::RequestMeta;
use chrono::{Datelike, NaiveDate, NaiveTime, TimeZone, Utc};
use db::testing::TestDb;
use kernel::{CivilDate, FakeClock, Money, TenantContext};
use payroll::Payroll;
use payroll::calc::{DaysX100, PayLine};
use payroll::components::PayComponentInput;
use payroll::item_settings::{self, PayItemSettingInput};
use payroll::pay_items::{PayItemCalculation, PayItemKind};
use payroll::payslips::{Payslip, PayslipFacts};
use payroll::runs::PayrollRunInput;
use payroll::work_days::UnpaidReason;
use serde_json::json;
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

const DAY: i64 = 43_333;
const HALF: i64 = 21_667;
/// 08:00-12:00 and 12:00-16:00 in minutes from midnight.
const FIRST: (&str, i32, i32) = ("FIRST_HALF", 480, 720);
const SECOND: (&str, i32, i32) = ("SECOND_HALF", 720, 960);

struct World {
    db: TestDb,
    tenant: TenantContext,
    module: Payroll,
    hr: Principal,
    entity: Uuid,
    shift: Uuid,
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

/// The company on 11 December 2026: November is over. Late minutes are deducted at the minute wage and attendance
/// is read live.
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
         VALUES ($1, 'payroll.late_deduction', 'string', '\"MINUTE_RATE\"'), \
                ($1, 'payroll.attendance_source', 'string', '\"LIVE\"')",
    )
    .bind(t)
    .execute(&mut *tx)
    .await
    .unwrap();
    attendance::ensure_setup(&mut tx).await.unwrap();
    leave::ensure_setup(&mut tx).await.unwrap();
    let shift: Uuid = sqlx::query_scalar(
        "INSERT INTO time_shifts (tenant_id, code, name_ar, name_en, start_time, end_time, work_days) \
         VALUES ($1, 'DAY', 'نهاري', 'Day', '08:00', '16:00', ARRAY[7, 1, 2, 3, 4]::smallint[]) RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let module = Payroll::new(
        db.app_user().clone(),
        Arc::new(FakeClock::new(
            Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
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
        shift,
    }
}

async fn punch(tx: &mut db::TenantTx, employee: Uuid, day: u32, time: (u32, u32), direction: &str) {
    let at = local_instant(
        nov(day),
        NaiveTime::from_hms_opt(time.0, time.1, 0).unwrap(),
    );
    sqlx::query(
        "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source) \
         VALUES ($1, $2, $3, $4, 'MANUAL')",
    )
    .bind(*tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(at)
    .bind(direction)
    .execute(&mut **tx)
    .await
    .unwrap();
}

/// An employee of 13 000.00 SAR on the 08:00-16:00 shift who works every work day of November 08:00-16:00 except
/// Monday the 16th, where he has the punches `on_the_16th` (none = no punch).
async fn employee(w: &World, code: &str, on_the_16th: Option<((u32, u32), (u32, u32))>) -> Uuid {
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $3) \
         RETURNING id",
    )
    .bind(t)
    .bind(code)
    .bind(w.entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
         housing_allowance, other_allowances) \
         VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', 40, 1000000, 250000, 50000)",
    )
    .bind(t)
    .bind(id)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO time_shift_assignments (tenant_id, shift_id, employee_id, effective_from) \
         VALUES ($1, $2, $3, DATE '2020-01-01')",
    )
    .bind(t)
    .bind(w.shift)
    .bind(id)
    .execute(&mut *tx)
    .await
    .unwrap();
    for day in 1..=30u32 {
        let weekday = nov(day).weekday().number_from_monday();
        if weekday == 5 || weekday == 6 {
            continue;
        }
        let times = if day == 16 {
            on_the_16th
        } else {
            Some(((8, 0), (16, 0)))
        };
        if let Some((came, left)) = times {
            punch(&mut tx, id, day, came, "IN").await;
            punch(&mut tx, id, day, left, "OUT").await;
        }
    }
    tx.commit().await.unwrap();
    id
}

/// An approved leave of the seeded type `code` on Monday 16 November, as the leave module stores it: a whole day
/// (`half` None) or one half with its hours.
async fn leave_on_the_16th(w: &World, employee: Uuid, code: &str, half: Option<(&str, i32, i32)>) {
    leave_on(w, employee, 16, code, half).await;
}

/// The same on another day of November.
async fn leave_on(w: &World, employee: Uuid, day: u32, code: &str, half: Option<(&str, i32, i32)>) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let inserted = sqlx::query(
        "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
         days, pay_breakdown, status, decided_at, day_part, part_start_minute, part_end_minute) \
         SELECT $1, $2, id, code, $7, $7, 1, '[]', 'APPROVED', \
                TIMESTAMPTZ '2026-11-10 09:00:00+00', $4, $5, $6 \
         FROM leave_types WHERE tenant_id = $1 AND code = $3 ORDER BY effective_from DESC LIMIT 1",
    )
    .bind(*w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(code)
    .bind(half.map(|half| half.0))
    .bind(half.map(|half| half.1))
    .bind(half.map(|half| half.2))
    .bind(nov(day))
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(inserted.rows_affected(), 1);
    tx.commit().await.unwrap();
}

async fn calculated(w: &World) -> Uuid {
    let hr = caller(&w.hr);
    let run = payroll::runs::create(
        &w.module,
        &hr,
        &RequestMeta::default(),
        &PayrollRunInput {
            legal_entity_id: w.entity,
            month: "2026-11".into(),
        },
    )
    .await
    .unwrap();
    recalculate(w, run.id).await;
    run.id
}

async fn recalculate(w: &World, run: Uuid) {
    payroll::runs::calculate_run(&w.module, &caller(&w.hr), &RequestMeta::default(), run)
        .await
        .unwrap();
}

async fn payslip_of(w: &World, run: Uuid, employee: Uuid) -> Payslip {
    payroll::payslips::get(&w.module, &caller(&w.hr), run, employee)
        .await
        .unwrap()
}

/// (amount, whole days, hundredths) of the line `code`; None when the payslip has no such line.
fn days_line(slip: &Payslip, code: &str) -> Option<(i64, Option<i64>, Option<i64>)> {
    let mut lines = slip.lines.iter().filter(|l| l.code == code);
    let line = lines.next()?;
    assert!(lines.next().is_none(), "one {code} line");
    Some((line.amount, line.quantity, line.quantity_x100))
}

fn net(slip: &Payslip) -> i64 {
    slip.net_amount.halalas()
}

/// The stored payslip of the employee as JSON text: (lines, facts).
async fn stored(w: &World, run: Uuid, employee: Uuid) -> (String, String) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let row: (String, String) = sqlx::query_as(
        "SELECT lines::text, facts::text FROM payroll_payslips WHERE run_id = $1 AND employee_id = $2",
    )
    .bind(run)
    .bind(employee)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    row
}

/// The judged 16th of the employee, as the daily report and payroll read it.
async fn the_16th(w: &World, employee: Uuid) -> attendance::report::JudgedDay {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let facts = people::directory::employee_facts_of(&mut tx, &[employee])
        .await
        .unwrap();
    let mut days =
        attendance::report::compute_judged(&w.module.attendance, &mut tx, &facts, nov(16), nov(16))
            .await
            .unwrap();
    tx.rollback().await.unwrap();
    days.remove(&employee).unwrap().remove(0)
}

#[tokio::test]
async fn a_pay_run_reads_half_day_leaves() {
    let w = world().await;
    // Nobody on leave, at work 08:00-16:00: what the others are compared with.
    let control = employee(&w, "CTRL", Some(((8, 0), (16, 0)))).await;
    // A paid first half; in at 12:00 (the end of the leave), out at 16:00.
    let paid = employee(&w, "PAID", Some(((12, 0), (16, 0)))).await;
    leave_on_the_16th(&w, paid, "annual", Some(FIRST)).await;
    // An unpaid first half, at work for the second.
    let unpaid = employee(&w, "UNPAID", Some(((12, 0), (16, 0)))).await;
    leave_on_the_16th(&w, unpaid, "unpaid", Some(FIRST)).await;
    // Two unpaid halves of the same day, and a whole unpaid day.
    let two = employee(&w, "TWO", None).await;
    leave_on_the_16th(&w, two, "unpaid", Some(FIRST)).await;
    leave_on_the_16th(&w, two, "unpaid", Some(SECOND)).await;
    let whole = employee(&w, "WHOLE", None).await;
    leave_on_the_16th(&w, whole, "unpaid", None).await;
    // A paid first half, and he did not come for the second.
    let gone = employee(&w, "GONE", None).await;
    leave_on_the_16th(&w, gone, "annual", Some(FIRST)).await;
    // An unpaid first half, and he did not come for the second.
    let both = employee(&w, "BOTH", None).await;
    leave_on_the_16th(&w, both, "unpaid", Some(FIRST)).await;
    // Halves of two different days: a paid first half on the 16th he did not come for the rest of, and an unpaid
    // second half on Tuesday the 17th, whose first half he worked (his punches of that day are 08:00-16:00).
    let apart = employee(&w, "APART", None).await;
    leave_on_the_16th(&w, apart, "annual", Some(FIRST)).await;
    leave_on(&w, apart, 17, "unpaid", Some(SECOND)).await;
    // A paid second half; in 30 minutes late at 08:30, out at 12:00 (the start of the leave).
    let late = employee(&w, "LATE", Some(((8, 30), (12, 0)))).await;
    leave_on_the_16th(&w, late, "annual", Some(SECOND)).await;

    // --- The port: the leave module gives attendance the half with its hours. ---
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let spans = leave::calendar::LeaveCalendar
        .approved_leave(&mut tx, &[paid, two, whole], nov(1), nov(30))
        .await
        .unwrap();
    let halves_of = |who: Uuid| -> Vec<Option<LeaveHalf>> {
        let own = spans.iter().filter(|span| span.employee_id == who);
        own.map(|span| {
            assert_eq!((span.start, span.end), (nov(16), nov(16)));
            span.half
        })
        .collect()
    };
    let first = LeaveHalf {
        part: LeaveDayPart::FirstHalf,
        start_minute: 480,
        end_minute: 720,
    };
    let second = LeaveHalf {
        part: LeaveDayPart::SecondHalf,
        start_minute: 720,
        end_minute: 960,
    };
    assert_eq!(halves_of(paid), [Some(first)]);
    let mut both_halves = halves_of(two);
    both_halves.sort_by_key(|half| half.map(|half| half.start_minute));
    assert_eq!(both_halves, [Some(first), Some(second)]);
    assert_eq!(halves_of(whole), [None]);
    // Unpaid days in hundredths: a half 50, two halves 100, a whole day 100, a paid half nothing.
    let everyone = [control, paid, unpaid, two, whole, gone, both, late];
    let days = leave::payroll::unpaid_days_x100(&mut tx, &everyone, nov(1), nov(30))
        .await
        .unwrap();
    let x100 = |who: Uuid| days.get(&who).copied();
    assert_eq!((x100(unpaid), x100(both)), (Some(50), Some(50)));
    assert_eq!((x100(two), x100(whole)), (Some(100), Some(100)));
    assert_eq!((x100(paid), x100(gone), x100(control)), (None, None, None));
    // What an unpaid leave took of that one day, as it was in force at a moment after its approval.
    let at = Utc.with_ymd_and_hms(2026, 12, 1, 0, 0, 0).unwrap();
    for (who, taken) in [(unpaid, 50), (two, 100), (whole, 100)] {
        let x100 = leave::payroll::unpaid_day_x100_at(&mut tx, who, nov(16), "unpaid", at)
            .await
            .unwrap();
        assert_eq!(x100, taken);
    }
    tx.rollback().await.unwrap();

    // --- Attendance: the day is judged on its other half. ---
    // Card T-0253: a first half on 08:00-16:00 covers 08:00-12:00 and a punch at 12:00 is not late.
    let day = the_16th(&w, paid).await;
    let half = day.half_leave.unwrap();
    assert!(half.judged);
    assert_eq!(half.half, first);
    assert_eq!(day.day.result.status, DayStatus::Present);
    assert_eq!(day.day.result.late_minutes, 0);
    assert_eq!(day.day.result.early_leave_minutes, 0);
    assert_eq!(day.day.result.short_minutes, 0);
    assert_eq!(day.day.result.worked_minutes, 240);
    assert_eq!(day.day.leave_type_code.as_deref(), Some("annual"));
    // The other half not worked: absent, for the half only.
    let day = the_16th(&w, gone).await;
    assert_eq!(day.day.result.status, DayStatus::Absent);
    assert!(day.half_leave.unwrap().judged);
    // Two halves are a whole leave day, as a whole request is.
    for who in [two, whole] {
        let day = the_16th(&w, who).await;
        assert_eq!(day.day.result.status, DayStatus::OnLeave);
        assert_eq!(day.half_leave, None);
    }
    // The worked half is judged as any day: 30 minutes late, and leaving at 12:00 is not leaving early.
    let day = the_16th(&w, late).await;
    assert_eq!(day.day.result.late_minutes, 30);
    assert_eq!(day.day.result.early_leave_minutes, 0);

    // --- The pay run. ---
    let run = calculated(&w).await;
    let full = payslip_of(&w, run, control).await;
    assert_eq!(full.gross_amount.halalas(), 1_300_000);
    assert_eq!(days_line(&full, "ABSENCE"), None);
    assert_eq!(days_line(&full, "UNPAID_LEAVE"), None);

    // A paid half changes nothing: the payslip is the one of a month without leave.
    let slip = payslip_of(&w, run, paid).await;
    assert_eq!(slip.lines, full.lines);
    assert_eq!(net(&slip), net(&full));
    assert_eq!(
        (slip.facts.absent_days, slip.facts.unpaid_leave_days),
        (0, 0)
    );
    assert_eq!((slip.facts.late_minutes, slip.facts.days_x100), (0, None));
    assert!(slip.work_days.unpaid.is_empty());

    // An unpaid half: exactly half the daily wage, 21 667 halalas, and nothing else.
    let slip = payslip_of(&w, run, unpaid).await;
    assert_eq!(
        days_line(&slip, "UNPAID_LEAVE"),
        Some((HALF, Some(0), Some(50)))
    );
    assert_eq!(days_line(&slip, "ABSENCE"), None);
    assert_eq!(net(&slip), net(&full) - HALF);
    assert_eq!(slip.gross_amount, full.gross_amount);
    assert_eq!(
        (slip.facts.absent_days, slip.facts.unpaid_leave_days),
        (0, 0)
    );
    assert_eq!(
        slip.facts.days_x100,
        Some(DaysX100 {
            absent: 0,
            unpaid_leave: 50,
            same_day_halves: 0,
        })
    );
    assert_eq!(slip.work_days.unpaid.len(), 1);
    let reason = &slip.work_days.unpaid[0];
    assert_eq!(reason.reason, UnpaidReason::UnpaidLeave);
    assert_eq!((reason.days, reason.days_x100), (0, Some(50)));
    assert_eq!(reason.amount.map(kernel::Money::halalas), Some(HALF));
    assert_eq!(
        (
            slip.work_days.days_not_paid,
            slip.work_days.days_not_paid_x100
        ),
        (0, Some(50))
    );

    // Two unpaid halves are one whole unpaid day to the halala: the payslip of the whole day, line for line.
    let slip = payslip_of(&w, run, two).await;
    let day_off = payslip_of(&w, run, whole).await;
    assert_eq!(days_line(&slip, "UNPAID_LEAVE"), Some((DAY, Some(1), None)));
    assert_eq!(slip.lines, day_off.lines);
    // The same facts, but for the requests behind the line: two that share it, or one with its amount (T-0278).
    let but_sources = |slip: &Payslip| PayslipFacts {
        sources: Vec::new(),
        ..slip.facts.clone()
    };
    assert_eq!(but_sources(&slip), but_sources(&day_off));
    let amounts = |slip: &Payslip| -> Vec<Option<i64>> {
        slip.facts.sources.iter().map(|s| s.amount).collect()
    };
    assert_eq!(amounts(&slip), [None, None]);
    assert_eq!(amounts(&day_off), [Some(DAY)]);
    assert_eq!(slip.work_days, day_off.work_days);
    assert_eq!(net(&slip), net(&full) - DAY);
    assert_eq!(
        (slip.facts.absent_days, slip.facts.unpaid_leave_days),
        (0, 1)
    );
    // It is stored as every whole day was before half days: no new key in the stored lines or facts.
    for who in [two, whole, control, paid] {
        let (lines, facts) = stored(&w, run, who).await;
        assert!(!lines.contains("quantity_x100"), "{lines}");
        assert!(!facts.contains("days_x100"), "{facts}");
    }
    let (lines, facts) = stored(&w, run, unpaid).await;
    assert!(lines.contains("\"quantity_x100\": 50"), "{lines}");
    assert!(facts.contains("days_x100"), "{facts}");

    // A paid half and absent for the other half: half a day of absence, never a whole day.
    let slip = payslip_of(&w, run, gone).await;
    assert_eq!(days_line(&slip, "ABSENCE"), Some((HALF, Some(0), Some(50))));
    assert_eq!(days_line(&slip, "UNPAID_LEAVE"), None);
    assert_eq!(net(&slip), net(&full) - HALF);
    assert_eq!(
        slip.facts.days_x100,
        Some(DaysX100 {
            absent: 50,
            unpaid_leave: 0,
            same_day_halves: 0,
        })
    );
    assert_eq!(slip.facts.absent_days, 0);

    // An unpaid half and absent for the other half of the SAME day: each half once, on its own line, and the day
    // never costs more than its wage. 21 667 + 21 667 would be 43 334; the halala comes off the absence: 21 666.
    let slip = payslip_of(&w, run, both).await;
    assert_eq!(
        days_line(&slip, "ABSENCE"),
        Some((HALF - 1, Some(0), Some(50)))
    );
    assert_eq!(
        days_line(&slip, "UNPAID_LEAVE"),
        Some((HALF, Some(0), Some(50)))
    );
    assert_eq!(net(&slip), net(&full) - DAY);
    // The same as the whole unpaid day of his colleague.
    assert_eq!(net(&slip), net(&day_off));
    assert_eq!(
        slip.facts.days_x100,
        Some(DaysX100 {
            absent: 50,
            unpaid_leave: 50,
            same_day_halves: 1,
        })
    );
    // Halves of two different days are no such day: each line as it rounds, 21 667 + 21 667.
    let other = payslip_of(&w, run, apart).await;
    assert_eq!(
        days_line(&other, "ABSENCE"),
        Some((HALF, Some(0), Some(50)))
    );
    assert_eq!(
        days_line(&other, "UNPAID_LEAVE"),
        Some((HALF, Some(0), Some(50)))
    );
    assert_eq!(net(&other), net(&full) - HALF - HALF);
    assert_eq!(
        other.facts.days_x100,
        Some(DaysX100 {
            absent: 50,
            unpaid_leave: 50,
            same_day_halves: 0,
        })
    );
    // Together one day not paid: whole again.
    assert_eq!(
        (
            slip.work_days.days_not_paid,
            slip.work_days.days_not_paid_x100
        ),
        (1, None)
    );

    // Late on the worked half: 30 minutes at the minute wage, 1 300 000 / 30 / 480 x 30 = 2 708.33 -> 2 708.
    let slip = payslip_of(&w, run, late).await;
    assert_eq!(slip.facts.late_minutes, 30);
    assert_eq!(slip.facts.early_leave_minutes, 0);
    assert_eq!(slip.facts.short_minutes, 0);
    assert_eq!(days_line(&slip, "LATE").map(|line| line.0), Some(2_708));
    assert_eq!(days_line(&slip, "ABSENCE"), None);
    assert_eq!(net(&slip), net(&full) - 2_708);

    // --- The shift of the day changes after the approval: 10:00-18:00 for that one day. ---
    // The stored hours 08:00-12:00 are no half of that day any more. The day is then not judged at all: it stays a
    // leave day, so nobody is absent or late by hours he was told were leave. The leave still costs its half.
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let later: Uuid = sqlx::query_scalar(
        "INSERT INTO time_shifts (tenant_id, code, name_ar, name_en, start_time, end_time, work_days) \
         VALUES ($1, 'LATER', 'متأخر', 'Later', '10:00', '18:00', ARRAY[7, 1, 2, 3, 4]::smallint[]) RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    for who in [paid, gone, both, late] {
        sqlx::query(
            "INSERT INTO time_shift_assignments (tenant_id, shift_id, employee_id, effective_from, effective_to) \
             VALUES ($1, $2, $3, DATE '2026-11-16', DATE '2026-11-16')",
        )
        .bind(t)
        .bind(later)
        .bind(who)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    for who in [paid, gone, both, late] {
        let day = the_16th(&w, who).await;
        assert_eq!(day.day.result.status, DayStatus::OnLeave);
        assert!(!day.half_leave.unwrap().judged);
        assert_eq!(day.day.result.late_minutes, 0);
    }
    recalculate(&w, run).await;
    let full = payslip_of(&w, run, control).await;
    for who in [paid, gone, late] {
        let slip = payslip_of(&w, run, who).await;
        assert_eq!(slip.lines, full.lines);
        assert_eq!(net(&slip), net(&full));
    }
    let slip = payslip_of(&w, run, both).await;
    assert_eq!(days_line(&slip, "ABSENCE"), None);
    assert_eq!(
        days_line(&slip, "UNPAID_LEAVE"),
        Some((HALF, Some(0), Some(50)))
    );
    assert_eq!(net(&slip), net(&full) - HALF);

    w.db.drop_database().await;
}

/// Sets the way transport is paid; None: the fixed amount.
async fn transport_by(w: &World, formula: Option<serde_json::Value>) {
    let who = caller(&w.hr);
    let item = (PayItemKind::Allowance, "TRANSPORT");
    let now = item_settings::get(&w.module, &who, item.0, item.1, None)
        .await
        .unwrap();
    let input = PayItemSettingInput {
        expected_version: now.version,
        enabled: Some(Some(true)),
        payment_way: None,
        default_payment_way: None,
        calculation: Some(if formula.is_some() {
            PayItemCalculation::Formula
        } else {
            PayItemCalculation::FixedAmount
        }),
        formula: formula.map(|parts| serde_json::from_value(parts).unwrap()),
    };
    let meta = RequestMeta::default();
    item_settings::set(&w.module, &who, &meta, item, None, &input)
        .await
        .unwrap();
}

/// Everything that is paid, without the rule on the lines.
fn figures(slip: &Payslip) -> Vec<PayLine> {
    let mut lines = slip.lines.clone();
    for line in &mut lines {
        line.formula = None;
    }
    lines
}

/// q999-7: formulas beside a day of absence, a day of unpaid leave, a joiner, a leaver and an amount that changes in the month,
/// all read from attendance and leave. Transport is 600.00, so the full wage is 13 600.00.
#[tokio::test]
async fn formulas_beside_absence_leave_and_a_part_month() {
    let w = world().await;
    let present = employee(&w, "HERE", Some(((8, 0), (16, 0)))).await;
    let absent = employee(&w, "ABSENT", None).await;
    let on_leave = employee(&w, "LEAVE", None).await;
    leave_on_the_16th(&w, on_leave, "unpaid", None).await;
    let joiner = employee(&w, "JOINER", None).await;
    let leaver = employee(&w, "LEAVER", None).await;
    let changed = employee(&w, "CHANGED", None).await;
    let everybody = [present, absent, on_leave, joiner, leaver, changed];
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for (statement, who) in [
        (
            "UPDATE employees SET hire_date = DATE '2026-11-15' WHERE id = $1",
            joiner,
        ),
        (
            "UPDATE contracts SET start_date = DATE '2026-11-15' WHERE employee_id = $1",
            joiner,
        ),
        (
            "UPDATE employees SET status = 'INACTIVE', end_date = DATE '2026-11-20' WHERE id = $1",
            leaver,
        ),
    ] {
        sqlx::query(statement)
            .bind(who)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    let give = async |who: Uuid, amount: i64, from: NaiveDate, to: Option<NaiveDate>| {
        let input = PayComponentInput {
            code: None,
            name_ar: "بدل نقل".into(),
            name_en: None,
            amount: Money::from_halalas(amount),
            effective_from: CivilDate::from_naive(from),
            effective_to: to.map(CivilDate::from_naive),
        };
        let meta = RequestMeta::default();
        payroll::components::create(&w.module, &caller(&w.hr), &meta, who, &input)
            .await
            .unwrap();
    };
    for who in everybody {
        if who == changed {
            give(who, 60_000, nov(1), Some(nov(11))).await;
            give(who, 90_000, nov(12), None).await;
        } else {
            give(who, 60_000, nov(1), None).await;
        }
    }
    let run = calculated(&w).await;
    let mut plain = Vec::new();
    for who in everybody {
        plain.push(payslip_of(&w, run, who).await);
    }
    let day = |wage: i64| (wage * 2 + 30) / 60;
    let transport = |slip: &Payslip| days_line(slip, "TRANSPORT").map(|line| line.0);
    let absence = |slip: &Payslip| days_line(slip, "ABSENCE").map(|line| line.0);
    // What the cases are: 15 November is the 16th day from the end, 20 November the 20th day.
    let found: Vec<_> = plain.iter().map(|s| (transport(s), absence(s))).collect();
    let full = day(1_360_000);
    assert_eq!(
        found,
        [
            (Some(60_000), None),
            (Some(60_000), Some(full)),
            (Some(60_000), None),
            (Some(32_000), Some(full)),
            (Some(40_000), Some(full)),
            (Some(90_000), Some(day(1_390_000))),
        ]
    );
    let unpaid = |slip: &Payslip| days_line(slip, "UNPAID_LEAVE").map(|line| line.0);
    assert_eq!(unpaid(&plain[2]), Some(full));

    // FIXED_AMOUNT / DAYS_IN_MONTH * WORKING_DAYS is today, to the halala.
    let variable = |key: &str| json!({"type": "VARIABLE", "key": key});
    let operator = |name: &str| json!({"type": "OPERATOR", "name": name});
    let as_today = json!([
        variable("FIXED_AMOUNT"),
        operator("DIVIDED_BY"),
        variable("DAYS_IN_MONTH"),
        operator("TIMES"),
        variable("WORKING_DAYS")
    ]);
    transport_by(&w, Some(as_today)).await;
    recalculate(&w, run).await;
    for (who, before) in everybody.into_iter().zip(&plain) {
        let now = payslip_of(&w, run, who).await;
        assert_eq!(figures(&now), figures(before));
        assert_eq!(now.net_amount, before.net_amount);
        assert_eq!(now.facts.employment.unwrap().days_wage, None);
    }

    // IF(WORKING_DAYS < DAYS_IN_MONTH, 0, FIXED_AMOUNT): nothing in a part month, so its absent day is priced without it.
    let only_full = json!([
        {"type": "FUNCTION", "name": "IF"},
        {"type": "OPEN"},
        variable("WORKING_DAYS"),
        operator("LESS"),
        variable("DAYS_IN_MONTH"),
        {"type": "COMMA"},
        {"type": "NUMBER", "value": "0"},
        {"type": "COMMA"},
        variable("FIXED_AMOUNT"),
        {"type": "CLOSE"}
    ]);
    transport_by(&w, Some(only_full)).await;
    recalculate(&w, run).await;
    for (who, before) in everybody.into_iter().zip(&plain) {
        let now = payslip_of(&w, run, who).await;
        let wages = now.facts.employment.as_ref().unwrap();
        let attendance = now.facts.attendance.as_ref().unwrap();
        let rates = attendance.rates.as_ref().unwrap();
        assert_eq!(rates.days_wage, wages.days_wage);
        assert_eq!(
            wages.monthly_wage,
            if who == changed { 1_390_000 } else { 1_360_000 }
        );
        if who == joiner || who == leaver {
            assert_eq!(transport(&now), None);
            assert_eq!(absence(&now), Some(DAY));
            assert_eq!(wages.days_wage, Some(1_300_000));
            let taken = transport(before).unwrap() - (full - DAY);
            assert_eq!(net(before) - net(&now), taken);
        } else {
            assert_eq!(figures(&now), figures(before));
            assert_eq!(wages.days_wage, None);
        }
    }

    transport_by(&w, None).await;
    recalculate(&w, run).await;
    for (who, before) in everybody.into_iter().zip(&plain) {
        assert_eq!(payslip_of(&w, run, who).await.lines, before.lines);
    }
    w.db.drop_database().await;
}

/// T-0280 S3d: absence switched off for the company and lateness for the pay group. What attendance found stays on the payslip,
/// no line takes it; everybody else is paid as before. A base is used for what attendance counts, too.
#[tokio::test]
async fn a_switched_off_deduction_is_found_and_not_taken() {
    use payroll::attendance_items::{self, AttendanceItemInput};
    let w = world().await;
    let absent = employee(&w, "E1", None).await;
    let late = employee(&w, "E2", Some(((9, 0), (16, 0)))).await;
    let on_time = employee(&w, "E3", Some(((8, 0), (16, 0)))).await;
    let run = calculated(&w).await;
    let before = [
        payslip_of(&w, run, absent).await,
        payslip_of(&w, run, late).await,
        payslip_of(&w, run, on_time).await,
    ];
    let amount = |slip: &Payslip, code: &str| {
        let line = slip.lines.iter().find(|l| l.code == code);
        line.map(|l| l.amount)
    };
    // An hour of eight: 43 333.33 / 8.
    assert_eq!(amount(&before[0], "ABSENCE"), Some(DAY));
    assert_eq!(amount(&before[1], "LATE"), Some(5_417));

    let who = caller(&w.hr);
    let groups = payroll::pay_groups::list(&w.module, &who, None)
        .await
        .unwrap();
    let group = groups.items[0].id;
    let set = async |code: &str, scope, version, enabled, base: Option<&str>| {
        let input = AttendanceItemInput {
            expected_version: version,
            enabled,
            base: base.map(|key| {
                serde_json::from_value(json!([{"type": "VARIABLE", "key": key}])).unwrap()
            }),
            formula: None,
            fixed: None,
            payment_way: None,
            default_payment_way: None,
            description: None,
        };
        let meta = RequestMeta::default();
        attendance_items::set(&w.module, &who, &meta, code, scope, &input).await
    };
    // Basic 10 000.00 instead of 13 000.00.
    for code in ["ABSENCE", "LATE"] {
        set(code, None, 0, None, Some("BASIC_SALARY"))
            .await
            .unwrap();
    }
    recalculate(&w, run).await;
    let now = payslip_of(&w, run, absent).await;
    assert_eq!(amount(&now, "ABSENCE"), Some(33_333));
    let now = payslip_of(&w, run, late).await;
    assert_eq!(amount(&now, "LATE"), Some(4_167));

    let off = set("ABSENCE", None, 1, Some(false), None).await.unwrap();
    assert!(!off.enabled && !off.enabled_inherited && off.base_inherited);
    let off = set("LATE", Some(group), 0, Some(false), None)
        .await
        .unwrap();
    assert!(!off.enabled && off.may_switch && off.may_switch_on);
    recalculate(&w, run).await;
    let now = payslip_of(&w, run, absent).await;
    assert_eq!(amount(&now, "ABSENCE"), None);
    assert_eq!(now.facts.absent_days, 1);
    assert_eq!(net(&now), net(&before[0]) + DAY);
    let now = payslip_of(&w, run, late).await;
    assert_eq!(amount(&now, "LATE"), None);
    assert_eq!(now.facts.late_minutes, 60);
    assert_eq!(net(&now), net(&before[1]) + 5_417);
    assert_eq!(payslip_of(&w, run, on_time).await.lines, before[2].lines);

    // The group takes absence although the company does not.
    set("ABSENCE", Some(group), 0, Some(true), None)
        .await
        .unwrap();
    recalculate(&w, run).await;
    let now = payslip_of(&w, run, absent).await;
    assert_eq!(amount(&now, "ABSENCE"), Some(DAY));
    w.db.drop_database().await;
}

/// q1032-5: an unpaid first half, and he did not come for the other half of a day exempt from attendance deductions. The leave
/// is taken, for its half only; the absence is not.
#[tokio::test]
async fn an_exempt_absence_beside_an_unpaid_half_costs_the_half_of_the_leave() {
    let w = world().await;
    let he = employee(&w, "BOTH", None).await;
    leave_on_the_16th(&w, he, "unpaid", Some(FIRST)).await;
    let run = calculated(&w).await;
    let before = payslip_of(&w, run, he).await;
    assert!(days_line(&before, "ABSENCE").is_some());
    let leave = days_line(&before, "UNPAID_LEAVE");
    assert_eq!(leave.and_then(|(_, _, x100)| x100), Some(50));

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO time_employee_rules (tenant_id, employee_id, punch_exempt, deduction_exempt, ramadan_reduced, \
         effective_from, reason_code) VALUES ($1, $2, false, true, false, DATE '2026-11-01', 'FIELD')",
    )
    .bind(*w.tenant.tenant_id.as_uuid())
    .bind(he)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    recalculate(&w, run).await;
    let slip = payslip_of(&w, run, he).await;
    assert_eq!(days_line(&slip, "ABSENCE"), None);
    let (amount, _, x100) = days_line(&slip, "UNPAID_LEAVE").unwrap();
    assert_eq!((amount, x100), (HALF, Some(50)));
    let found = slip.facts.attendance.unwrap().exempt.unwrap();
    assert_eq!((found.days, found.absent_x100), (1, 50));
    w.db.drop_database().await;
}
