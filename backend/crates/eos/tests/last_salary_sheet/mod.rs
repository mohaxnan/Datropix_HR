//! T-0326: what the two ways out of the attendance sheet of a settlement do to the last salary. E2 works 08:00 to 17:00 from Sunday 21 March
//! 2027 on and leaves on the 25th: the 22nd he was absent, the 23rd he came an hour late, the 24th he stayed two hours longer. February is
//! locked, so March alone is in the settlement and its days are the sheet.

use attendance::compute::local_instant;
use attendance::shifts::ShiftInput;
use chrono::NaiveTime;
use eos::settlement_payments::{self, SettlementPaymentInput};
use eos::settlement_sheets::{
    self as sheets, ATTENDANCE_LEFT_OUT, ATTENDANCE_OVERTIME_UNPAID, SettlementAttendance,
    SettlementSheetConfirmInput, SettlementSheetDismissInput, SettlementSheetState,
};
use loans::loans::PayoutMethod;
use payroll::last_salary::SettlementSalaryAttendance as Source;

use super::*;

async fn punch(w: &World, employee: Uuid, at: (u32, u32), direction: &str) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source) VALUES ($1, $2, $3, $4, 'MANUAL')",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(local_instant(
        day(3, at.0),
        NaiveTime::from_hms_opt(at.1, 0, 0).unwrap(),
    ))
    .bind(direction)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// The draft before he has a schedule, and then his five days.
async fn leaver(w: &World) -> (Uuid, Settlement) {
    let worker = w.people[1];
    let february = open(w, "2027-02").await;
    locked(w, february).await;
    let plain = draft(w, worker, day(3, 25)).await;
    let shift = attendance::shifts::create(
        &w.payroll.attendance,
        &caller(&w.owner),
        &meta(),
        &ShiftInput {
            code: "DAY".into(),
            name_ar: "وردية".into(),
            name_en: "Day shift".into(),
            start_time: "08:00".into(),
            end_time: "17:00".into(),
            grace_minutes: 15,
            work_days: vec![7, 1, 2, 3, 4],
            is_default: false,
            active: true,
        },
    )
    .await
    .unwrap()
    .id;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO time_shift_assignments (tenant_id, shift_id, employee_id, effective_from) VALUES ($1, $2, $3, DATE '2027-03-21')",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(shift)
    .bind(worker)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    for (date, from, to) in [(21, 8, 17), (23, 9, 17), (24, 8, 19), (25, 8, 17)] {
        punch(w, worker, (date, from), "IN").await;
        punch(w, worker, (date, to), "OUT").await;
    }
    (worker, plain)
}

async fn sheet(w: &World, id: Uuid) -> SettlementAttendance {
    sheets::get(&w.eos, &caller(&w.owner), id).await.unwrap()
}

async fn ask(w: &World, id: Uuid) -> SettlementAttendance {
    sheets::ask(&w.eos, &caller(&w.hr), &meta(), id)
        .await
        .unwrap()
}

async fn confirm(w: &World, id: Uuid) {
    let input = SettlementSheetConfirmInput {
        days_key: sheet(w, id).await.days_key,
    };
    sheets::confirm(&w.eos, &caller(&w.owner), &meta(), id, &input)
        .await
        .unwrap();
}

async fn dismiss(w: &World, id: Uuid, seen: bool) -> Result<SettlementAttendance, AppError> {
    let input = SettlementSheetDismissInput {
        days_key: sheet(w, id).await.days_key,
        reason: REASON.to_owned(),
        leave_overtime_unpaid: seen,
    };
    sheets::dismiss(&w.eos, &caller(&w.owner), &meta(), id, &input).await
}

fn march(s: &Settlement) -> (Source, i64, i64) {
    let one = month(s, "2027-03");
    (one.attendance, one.amount, one.overtime_unpaid_minutes)
}

/// Approves it and records its payment: what is left out is said to the end, for the receipt needs it.
async fn said_to_the_end(w: &World, id: Uuid, overtime: i64) {
    let sent = submit(w, id).await.unwrap();
    facts_agree(w).await;
    let request = sent.approval_request_id.unwrap();
    for (fact, wanted) in [
        ("sheet_overtime_unpaid_minutes", overtime),
        (
            "sheet_days_left_out",
            sheet(w, id).await.left_out.unwrap().days,
        ),
    ] {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let found: Option<i64> = sqlx::query_scalar(
            "SELECT (facts ->> $2)::bigint FROM approval_requests WHERE id = $1",
        )
        .bind(request)
        .bind(fact)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(found, Some(wanted), "{fact}");
    }
    answer(w, request, Decision::Approve).await;
    let confirmed = read(w, id).await;
    assert_eq!(confirmed.status, SettlementStatus::Confirmed);
    let input = SettlementPaymentInput {
        paid_on: CivilDate::from_naive(day(4, 11)),
        method: PayoutMethod::BankTransfer,
        reference: Some("TRF-1".to_owned()),
        method_reason: None,
        payee_note: None,
        idempotency_key: Uuid::now_v7(),
    };
    settlement_payments::record(&w.eos, &caller(&w.hr), &meta(), id, &input)
        .await
        .unwrap();
    for s in [confirmed, read(w, id).await] {
        assert!(says(&s, ATTENDANCE_LEFT_OUT) && says(&s, ATTENDANCE_OVERTIME_UNPAID));
        assert_eq!(s.attendance_sheet.overtime_unpaid_minutes, overtime);
        assert_eq!(s.attendance_sheet.state, SettlementSheetState::Dismissed);
        assert!(s.attendance_sheet.left_out.is_some());
    }
}

/// The pay group counts the records as they are. Dismissed, nothing of these days counts; taken back, it counts again.
#[tokio::test]
async fn a_dismissed_sheet_counts_nothing_of_the_records() {
    let w = world().await;
    let (_, plain) = leaver(&w).await;
    let id = plain.id;
    let counted = again(&w, id).await;
    let (source, less, overtime) = march(&counted);
    assert_eq!(source, Source::Records);
    assert!(
        less < march(&plain).1,
        "an absence and an hour late cost him"
    );
    assert!(overtime > 0);

    let asked = ask(&w, id).await;
    assert_eq!(asked.totals.absent_days, 1);
    assert!(asked.totals.late_minutes > 0 && asked.totals.planned_minutes > 0);
    assert!(asked.totals.worked_minutes > 0);
    assert_eq!(
        asked.totals.overtime_approved_minutes + asked.totals.overtime_waiting_minutes,
        overtime
    );
    refused(
        dismiss(&w, id, false).await,
        ErrorCode::Conflict,
        "leave_overtime_unpaid",
        "OVERTIME_UNPAID",
    );
    let done = dismiss(&w, id, true).await.unwrap();
    let left = done.left_out.unwrap();
    assert_eq!((left.absent_days, left.reason.as_str()), (1, REASON));

    let without = again(&w, id).await;
    assert_eq!(
        march(&without),
        (Source::LeftOut, march(&plain).1, overtime)
    );
    let shown = read(&w, id).await;
    assert!(says(&shown, ATTENDANCE_LEFT_OUT) && says(&shown, ATTENDANCE_OVERTIME_UNPAID));
    assert_eq!(
        shown.attendance_sheet.overtime_unpaid_minutes, overtime,
        "once"
    );

    // Taken back: it waits again, and the records count until it is decided.
    ask(&w, id).await;
    let back = again(&w, id).await;
    assert_eq!(march(&back), (Source::Records, less, overtime));
    assert!(!says(&read(&w, id).await, ATTENDANCE_LEFT_OUT));
    dismiss(&w, id, true).await.unwrap();
    // The draft does not say it yet: it is read again before it is sent.
    refused(
        submit(&w, id).await,
        ErrorCode::Conflict,
        "salary_months",
        CHANGED,
    );
    again(&w, id).await;
    said_to_the_end(&w, id, overtime).await;
    w.db.drop_database().await;
}

/// The pay group counts confirmed sheets. Confirmed for the settlement, both the overtime and the deductions count; dismissed, neither does.
#[tokio::test]
async fn a_confirmed_sheet_counts_both_ways_and_a_dismissed_one_neither() {
    let w = world().await;
    let (worker, made) = leaver(&w).await;
    sql(
        &w,
        "UPDATE tenant_settings SET value = '\"CONFIRMED_SHEET\"' \
         WHERE tenant_id = $1 AND key = 'payroll.attendance_source' AND $2::uuid IS NOT NULL",
        worker,
    )
    .await
    .unwrap();
    let id = made.id;
    let open = again(&w, id).await;
    let (source, plain, overtime) = march(&open);
    assert_eq!(source, Source::NotReviewed);
    assert!(overtime > 0 && says(&read(&w, id).await, ATTENDANCE_OVERTIME_UNPAID));

    ask(&w, id).await;
    confirm(&w, id).await;
    let counted = again(&w, id).await;
    assert_eq!(march(&counted).0, Source::SettlementSheet);
    assert_eq!(march(&counted).2, 0, "the overtime is paid");
    let codes: Vec<&str> = month(&counted, "2027-03")
        .lines
        .iter()
        .map(|line| line.code.as_str())
        .collect();
    assert!(codes.contains(&"OVERTIME"), "{codes:?}");
    assert!(
        codes.iter().any(|code| code.contains("ABSEN")),
        "the absence is taken: {codes:?}"
    );
    let shown = read(&w, id).await;
    assert!(!says(&shown, ATTENDANCE_OVERTIME_UNPAID) && !says(&shown, ATTENDANCE_LEFT_OUT));

    // A day is recorded otherwise since: somebody decides again, and leaves them out this time.
    punch(&w, worker, (22, 16), "IN").await;
    ask(&w, id).await;
    dismiss(&w, id, true).await.unwrap();
    let without = again(&w, id).await;
    let (source, amount, unpaid) = march(&without);
    assert_eq!((source, amount), (Source::LeftOut, plain));
    assert!(unpaid > 0);
    let shown = read(&w, id).await;
    assert_eq!(shown.attendance_sheet.overtime_unpaid_minutes, unpaid);
    said_to_the_end(&w, id, unpaid).await;
    w.db.drop_database().await;
}
