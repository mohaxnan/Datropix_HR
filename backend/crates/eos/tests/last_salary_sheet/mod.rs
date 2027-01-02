//! T-0326: what the two ways out of the attendance sheet of a settlement do to the last salary. E2 works 08:00 to 17:00 from Sunday 21 March
//! 2027 on and leaves on the 25th: the 22nd he was absent, the 23rd he came an hour late, the 24th he stayed two hours longer. February is
//! locked, so March alone is in the settlement and its days are the sheet. Before the 21st he has the work days of the company and no punch:
//! 14 absences.

use attendance::compute::local_instant;
use attendance::sheet::{
    self as monthly, ItemFilter, SheetConfirmInput, SheetDecisionCode, SheetDecisionInput,
    SheetDecisionsInput, SheetItemState, SheetItemType,
};
use attendance::shifts::ShiftInput;
use chrono::NaiveTime;
use eos::open_attendance::DIFFERENCES_OPEN;
use eos::settlement_payments::{self, SettlementPaymentInput};
use eos::settlement_sheets::{
    self as sheets, ATTENDANCE_LEFT_OUT, ATTENDANCE_OVERTIME_UNPAID, SettlementAttendance,
    SettlementSheetConfirmInput, SettlementSheetDismissInput, SettlementSheetState,
};
use kernel::PageRequest;
use loans::loans::PayoutMethod;
use payroll::last_salary::SettlementSalaryAttendance as Source;
use payroll::open_differences::{self, OpenDifferenceFilter};
use tenancy::settings::SheetAttendanceSource;

use super::*;

async fn punch(w: &World, employee: Uuid, (on, hour): (NaiveDate, u32), direction: &str) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source) VALUES ($1, $2, $3, $4, 'MANUAL')",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(local_instant(
        on,
        NaiveTime::from_hms_opt(hour, 0, 0).unwrap(),
    ))
    .bind(direction)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// [`locked`], but after the days of February by the clock of the test: the days a run counts end before the day it was locked.
async fn locked_in_march(w: &World, run: Uuid) {
    let sent = send(w, run).await;
    answer(w, sent.approval_request_id.unwrap(), Decision::Approve).await;
    sql(
        w,
        "UPDATE payroll_runs SET status = 'LOCKED', locked_at = TIMESTAMPTZ '2027-03-02T10:00:00+03' WHERE tenant_id = $1 AND id = $2",
        run,
    )
    .await
    .unwrap();
}

/// The draft before he has a schedule, and then his five days.
async fn leaver(w: &World) -> (Uuid, Settlement) {
    let february = open(w, "2027-02").await;
    locked_in_march(w, february).await;
    let plain = draft(w, w.people[1], day(3, 25)).await;
    (works_from(w, day(3, 21)).await, plain)
}

/// E2 has a schedule from `first` on, and punches on four of his last five days.
async fn works_from(w: &World, first: NaiveDate) -> Uuid {
    let worker = w.people[1];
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
        "INSERT INTO time_shift_assignments (tenant_id, shift_id, employee_id, effective_from) VALUES ($1, $2, $3, $4)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(shift)
    .bind(worker)
    .bind(first)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    for (date, from, to) in [(21, 8, 17), (23, 9, 17), (24, 8, 19), (25, 8, 17)] {
        punch(w, worker, (day(3, date), from), "IN").await;
        punch(w, worker, (day(3, date), to), "OUT").await;
    }
    worker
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
    assert_eq!(asked.attendance_source, SheetAttendanceSource::Live);
    assert_eq!(asked.totals.absent_days, 15);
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
    assert_eq!((left.absent_days, left.reason.as_str()), (15, REASON));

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
    counts_confirmed_sheets(&w, worker).await;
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
    punch(&w, worker, (day(3, 22), 16), "IN").await;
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

async fn counts_confirmed_sheets(w: &World, worker: Uuid) {
    sql(
        w,
        "UPDATE tenant_settings SET value = '\"CONFIRMED_SHEET\"' \
         WHERE tenant_id = $1 AND key = 'payroll.attendance_source' AND $2::uuid IS NOT NULL",
        worker,
    )
    .await
    .unwrap();
}

/// Confirms the monthly sheet of `month`: the overtime is accepted, every absence stands.
async fn monthly_confirmed(w: &World, month: &str, overtime: i64) {
    let (time, owner) = (&w.payroll.attendance, caller(&w.owner));
    let open = ItemFilter {
        state: Some(SheetItemState::Open),
        ..ItemFilter::default()
    };
    let page = PageRequest::new(Some(200), None).unwrap();
    let items = monthly::items(time, &owner, w.entity, month, &open, &page)
        .await
        .unwrap()
        .items;
    let decisions: Vec<SheetDecisionInput> = items
        .iter()
        .filter(|item| item.must_decide)
        .map(|item| {
            let of_overtime = item.item_type == SheetItemType::Overtime;
            SheetDecisionInput {
                employee_id: item.employee.id,
                work_date: item.work_date,
                decision: if of_overtime {
                    SheetDecisionCode::Accepted
                } else {
                    SheetDecisionCode::Confirmed
                },
                accepted_minutes: of_overtime.then_some(overtime),
                reason: None,
                facts_key: item.facts_key.clone(),
            }
        })
        .collect();
    let input = SheetDecisionsInput { decisions };
    let saved = monthly::decide(time, &owner, &meta(), w.entity, month, &input)
        .await
        .unwrap();
    assert_eq!(saved.refused, 0, "{saved:?}");
    let read = monthly::sheet(time, &owner, w.entity, month).await.unwrap();
    let input = SheetConfirmInput {
        facts_key: read.facts_key.unwrap(),
        without_effect: false,
        left_out: false,
        reason: None,
    };
    monthly::confirm(time, &owner, &meta(), w.entity, month, &input)
        .await
        .unwrap();
}

/// The absence of the 22nd is put right after the monthly sheet was confirmed.
async fn corrected(w: &World, worker: Uuid) {
    sql(
        w,
        "INSERT INTO time_sheet_differences (tenant_id, version_id, employee_id, work_date, cause, day_before, day_after) \
         SELECT s.tenant_id, s.current_version_id, $2, DATE '2027-03-22', 'PUNCH', NULL, \
                jsonb_build_object('status', 'PRESENT', 'leave_type_code', NULL, 'check_in', NULL, 'check_out', NULL, \
                  'missing_punch', false, 'absence_excused', false, 'minutes_waived', false, 'late_minutes', 0, \
                  'early_leave_minutes', 0, 'short_minutes', 0, 'overtime_accepted_minutes', 0, 'overtime_refused_minutes', 0, \
                  'overtime_waiting_minutes', 0) \
         FROM time_sheets s WHERE s.tenant_id = $1 AND s.month = DATE '2027-03-01'",
        worker,
    )
    .await
    .unwrap();
}

/// How many of his differences the page of payroll lists, and whether the settlement says that some are open.
async fn open_days(w: &World, id: Uuid, worker: Uuid) -> (usize, bool) {
    let payroll = Payroll::new(
        w.db.app_user().clone(),
        clock(),
        Arc::new(leave::calendar::LeaveCalendar),
        None,
    )
    .with_leavers(Arc::new(eos::leavers::KnownLeavers));
    let filter = OpenDifferenceFilter {
        employee_id: Some(worker),
        ..OpenDifferenceFilter::default()
    };
    let page = PageRequest::new(None, None).unwrap();
    let listed = open_differences::list(&payroll, &caller(&w.hr), &filter, &page)
        .await
        .unwrap();
    let shown = read(w, id).await;
    assert_eq!(
        shown.attendance_differences.is_some(),
        says(&shown, DIFFERENCES_OPEN)
    );
    (listed.items.len(), says(&shown, DIFFERENCES_OPEN))
}

/// q1200-4: the monthly sheet with the days that were left out is confirmed afterwards, and one of them is put right after that. The dismissal
/// stands: nothing moves and nothing is open for these days, to the end.
#[tokio::test]
async fn a_monthly_sheet_confirmed_later_moves_nothing_of_a_dismissed_one() {
    let w = world().await;
    let (worker, made) = leaver(&w).await;
    counts_confirmed_sheets(&w, worker).await;
    let id = made.id;
    let asked = ask(&w, id).await;
    assert_eq!(
        asked.attendance_source,
        SheetAttendanceSource::ConfirmedSheet
    );
    dismiss(&w, id, true).await.unwrap();
    let before = again(&w, id).await;
    let (source, amount, overtime) = march(&before);
    assert!(source == Source::LeftOut && overtime > 0);

    monthly_confirmed(&w, "2027-03", overtime).await;
    let after = again(&w, id).await;
    assert_eq!(march(&after), (Source::LeftOut, amount, overtime));
    assert_eq!(after.net_amount, before.net_amount);
    let shown = sheet(&w, id).await;
    assert_eq!(shown.state, SettlementSheetState::Dismissed);
    assert!(shown.days.is_empty() && shown.satisfied && !shown.changed);
    assert!(shown.may_ask, "the way back stays open");

    corrected(&w, worker).await;
    assert_eq!(open_days(&w, id, worker).await, (0, false));
    let corrected = again(&w, id).await;
    assert!(corrected.attendance_lines.is_empty());
    assert_eq!(corrected.net_amount, before.net_amount);
    said_to_the_end(&w, id, overtime).await;
    assert_eq!(open_days(&w, id, worker).await, (0, false));
    w.db.drop_database().await;
}

/// The way back while the settlement is a draft: asked for again, the dismissal stands no more. The days count as the monthly sheet has them,
/// both ways, and a later change of one is open again.
#[tokio::test]
async fn asked_again_the_days_count_as_the_monthly_sheet_has_them() {
    // What they are worth on the sheet of the settlement itself, which ends with his last day.
    let own = {
        let w = world().await;
        let (worker, made) = leaver(&w).await;
        counts_confirmed_sheets(&w, worker).await;
        ask(&w, made.id).await;
        confirm(&w, made.id).await;
        let (_, amount, _) = march(&again(&w, made.id).await);
        w.db.drop_database().await;
        amount
    };
    let w = world().await;
    let (worker, made) = leaver(&w).await;
    counts_confirmed_sheets(&w, worker).await;
    let id = made.id;
    ask(&w, id).await;
    dismiss(&w, id, true).await.unwrap();
    let (_, without, overtime) = march(&again(&w, id).await);
    monthly_confirmed(&w, "2027-03", overtime).await;

    ask(&w, id).await;
    confirm(&w, id).await;
    let counted = again(&w, id).await;
    let (source, amount, unpaid) = march(&counted);
    assert_eq!((source, unpaid), (Source::MonthlySheet, 0));
    assert_ne!(amount, without);
    assert_eq!(amount, own, "no day after his last one counts");
    let codes: Vec<&str> = month(&counted, "2027-03")
        .lines
        .iter()
        .map(|line| line.code.as_str())
        .collect();
    assert!(codes.contains(&"OVERTIME"), "{codes:?}");
    assert!(codes.iter().any(|code| code.contains("ABSEN")), "{codes:?}");
    let shown = read(&w, id).await;
    assert!(!says(&shown, ATTENDANCE_LEFT_OUT) && !says(&shown, ATTENDANCE_OVERTIME_UNPAID));
    corrected(&w, worker).await;
    assert_eq!(open_days(&w, id, worker).await, (1, true));
    w.db.drop_database().await;
}

/// The sheet had days of two months. A run pays the first one afterwards, from its monthly sheet with the overtime: only the overtime of the
/// second month is still in no amount.
#[tokio::test]
async fn overtime_that_a_run_paid_since_is_not_said_as_left_out() {
    let w = world().await;
    let worker = w.people[1];
    let id = draft(&w, worker, day(3, 25)).await.id;
    works_from(&w, day(2, 28)).await;
    punch(&w, worker, (day(2, 28), 8), "IN").await;
    punch(&w, worker, (day(2, 28), 19), "OUT").await;
    counts_confirmed_sheets(&w, worker).await;
    ask(&w, id).await;
    dismiss(&w, id, true).await.unwrap();
    let both = again(&w, id).await;
    let of = |s: &Settlement, name: &str| month(s, name).overtime_unpaid_minutes;
    let (february, march) = (of(&both, "2027-02"), of(&both, "2027-03"));
    assert!(february > 0 && march > 0);
    let said = async || read(&w, id).await.attendance_sheet.overtime_unpaid_minutes;
    assert_eq!(said().await, february + march);

    monthly_confirmed(&w, "2027-02", february).await;
    let run = open(&w, "2027-02").await;
    locked_in_march(&w, run).await;
    let (_, lines) = payslip(&w, run, worker).await.unwrap();
    assert!(lines.to_string().contains("OVERTIME"), "{lines}");
    let after = again(&w, id).await;
    assert!(
        after
            .salary_months
            .iter()
            .all(|one| one.month != "2027-02" || !one.counts)
    );
    assert_eq!(of(&after, "2027-03"), march);
    assert_eq!(said().await, march);
    w.db.drop_database().await;
}
