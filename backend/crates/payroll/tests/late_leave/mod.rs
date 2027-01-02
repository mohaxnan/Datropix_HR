//! T-0294: an unpaid leave that became known after the lock of its month, on days no sheet settles, is on one list of HR until the payslip
//! is corrected or left with a reason. A day is 200.00. Synthetic data only.

use payroll::late_unpaid_leave::{
    self as late, LateUnpaidLeave, LateUnpaidLeaveFilter, LateUnpaidLeaveInput,
    LateUnpaidLeavePage, LateUnpaidLeaveState, LateUnpaidLeaveSum,
};

use super::*;

async fn page_of(
    w: &World,
    who: &Principal,
    state: LateUnpaidLeaveState,
    page: &PageRequest,
) -> Result<LateUnpaidLeavePage, AppError> {
    let filter = LateUnpaidLeaveFilter {
        state: Some(state),
        ..LateUnpaidLeaveFilter::default()
    };
    late::list(&w.module, &caller(who), &filter, page).await
}

async fn rows(w: &World, state: LateUnpaidLeaveState) -> Vec<LateUnpaidLeave> {
    let page = PageRequest::new(None, None).unwrap();
    let found = page_of(w, &w.hr, state, &page).await.unwrap();
    assert_eq!(
        found.sum.count,
        i64::try_from(found.items.len()).unwrap(),
        "one page"
    );
    found.items
}

async fn open(w: &World) -> Vec<LateUnpaidLeave> {
    rows(w, LateUnpaidLeaveState::Open).await
}

/// What the check of `month` names before its run.
async fn checked(w: &World, month: &str) -> LateUnpaidLeaveSum {
    payroll::month::check(&w.module, &caller(&w.hr), w.entity, month)
        .await
        .unwrap()
        .late_unpaid_leave
}

fn halalas(row: &LateUnpaidLeave) -> Option<i64> {
    row.amount.map(|amount| amount.halalas())
}

fn days(row: &LateUnpaidLeave) -> Vec<(NaiveDate, i64, i64)> {
    row.days
        .iter()
        .map(|one| (one.date.as_naive(), one.taken_x100, one.right_x100))
        .collect()
}

fn because(reason: &str, row: &LateUnpaidLeave) -> LateUnpaidLeaveInput {
    LateUnpaidLeaveInput {
        reason: reason.to_owned(),
        check: row.check.clone(),
    }
}

async fn leave_it(
    w: &World,
    who: &Principal,
    row: &LateUnpaidLeave,
) -> Result<LateUnpaidLeave, AppError> {
    let place = (row.run_id, row.employee.id);
    late::leave(
        &w.module,
        &caller(who),
        &meta(),
        place,
        &because(REASON, row),
    )
    .await
}

fn refused_with(error: &AppError, code: ErrorCode, field: &str, detail: &str) {
    assert_eq!(error.code, code);
    assert_eq!(
        (
            error.details[0].field.as_str(),
            error.details[0].code.as_str()
        ),
        (field, detail)
    );
}

/// Three days at 6 000.00 are 600.00. The correction takes them once, and the row is gone.
#[tokio::test]
async fn a_late_leave_of_a_month_without_a_sheet_is_named_and_taken_once() {
    for from in ["LIVE", "NONE"] {
        let w = world().await;
        source(&w, from).await;
        let november = paid_november(&w).await;
        assert!(open(&w).await.is_empty(), "{from}");
        approved_leave(&w, w.refused, "unpaid", nov(22), nov(24)).await;
        approved_leave(&w, w.extra, "annual", nov(22), nov(24)).await;

        let found = open(&w).await;
        assert_eq!(found.len(), 1, "{from}");
        let row = &found[0];
        assert_eq!((row.run_id, row.employee.id), (november, w.refused));
        assert_eq!(row.month, MONTH);
        assert_eq!((row.taken_days_x100, row.right_days_x100), (0, 300));
        assert_eq!(days(row), [22, 23, 24].map(|day| (nov(day), 0, 100)));
        assert_eq!(halalas(row), Some(-60_000), "{from}");
        assert!(!row.own_record && row.left.is_none());
        let sum = checked(&w, DECEMBER).await;
        assert_eq!((sum.count, sum.without_amount), (1, 0));
        assert_eq!(sum.to_take, Money::from_halalas(-60_000));
        assert_eq!(checked(&w, MONTH).await, LateUnpaidLeaveSum::default());

        let corrected = correct_his(&w, november, w.refused, PayslipCorrectionDraft::default());
        assert_eq!(corrected.await, -60_000, "{from}");
        assert!(open(&w).await.is_empty(), "{from}");
        assert_eq!(checked(&w, DECEMBER).await, LateUnpaidLeaveSum::default());
        let december = run_of(&w, DECEMBER).await;
        let slip = payslip(&w, december, w.refused).await;
        assert_eq!(line(&slip, "CORRECTION_DEDUCTED"), Some((None, 60_000)));
        w.db.drop_database().await;
    }
}

/// The salary took a day that is no leave any more: it is owed to him, and the correction gives it back.
#[tokio::test]
async fn a_leave_that_was_taken_back_after_the_lock_is_owed_to_him() {
    let w = world().await;
    source(&w, "LIVE").await;
    approved_leave(&w, w.refused, "unpaid", nov(22), nov(22)).await;
    let november = paid_november(&w).await;
    assert!(open(&w).await.is_empty());
    taken_back(&w, w.refused, nov(22), nov(22)).await;
    let found = open(&w).await;
    assert_eq!(days(&found[0]), [(nov(22), 100, 0)]);
    assert_eq!(halalas(&found[0]), Some(20_000));
    let sum = checked(&w, DECEMBER).await;
    assert_eq!((sum.count, sum.to_pay), (1, Money::from_halalas(20_000)));
    let corrected = correct_his(&w, november, w.refused, PayslipCorrectionDraft::default()).await;
    assert_eq!(corrected, 20_000);
    assert!(open(&w).await.is_empty());
    w.db.drop_database().await;
}

/// T-0153: he came back early from an unpaid leave whose month is locked. The payslip stays as it is, only the days he worked are owed to
/// him, and the correction pays them once.
#[tokio::test]
async fn an_early_return_after_the_lock_owes_him_the_days_he_came_back() {
    let w = world().await;
    source(&w, "LIVE").await;
    approved_leave(&w, w.refused, "unpaid", nov(22), nov(24)).await;
    let november = paid_november(&w).await;
    let before = payslip(&w, november, w.refused).await;
    assert!(open(&w).await.is_empty());

    let sent = leave_change::shortened_to_one_day(&w, w.refused, nov(22)).await;
    for done in [Some(leave::requests::LeaveStatus::Approved), None] {
        let applied = leave_change::apply(&w, sent).await.unwrap();
        assert_eq!(applied, done, "once");
    }

    assert_eq!(payslip(&w, november, w.refused).await, before);
    let found = open(&w).await;
    assert_eq!(days(&found[0]), [23, 24].map(|day| (nov(day), 100, 0)));
    assert_eq!(halalas(&found[0]), Some(40_000));
    let draft = PayslipCorrectionDraft::default();
    assert_eq!(correct_his(&w, november, w.refused, draft).await, 40_000);
    assert!(open(&w).await.is_empty());
    w.db.drop_database().await;
}

/// The run is locked after the job began and before it applies the change (q1176-1). The change would look older than the lock and no
/// list would show it, so the job starts again; then the days are on the list.
#[tokio::test]
async fn a_change_that_meets_the_lock_is_applied_after_it_and_listed() {
    let w = world().await;
    source(&w, "LIVE").await;
    approved_leave(&w, w.refused, "unpaid", nov(22), nov(24)).await;
    let sent = leave_change::shortened_to_one_day(&w, w.refused, nov(22)).await;

    let mut job = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    let november = paid_november(&w).await;
    let before = payslip(&w, november, w.refused).await;
    let busy = leave_change::apply_in(&w, &mut job, sent)
        .await
        .unwrap_err();
    assert_eq!(refusal(&busy), [("month", "PAYROLL_BUSY")]);
    job.rollback().await.unwrap();
    assert!(open(&w).await.is_empty());

    let applied = leave_change::apply(&w, sent).await.unwrap();
    assert_eq!(applied, Some(leave::requests::LeaveStatus::Approved));
    assert_eq!(payslip(&w, november, w.refused).await, before);
    let found = open(&w).await;
    assert_eq!(days(&found[0]), [23, 24].map(|day| (nov(day), 100, 0)));
    w.db.drop_database().await;
}

fn paid_days(row: &LateUnpaidLeave) -> Vec<(NaiveDate, i64, i64)> {
    row.paid_days
        .iter()
        .map(|one| (one.date.as_naive(), one.then_x100, one.now_x100))
        .collect()
}

/// q1176-2: the salary took the day as an absence, and now it is annual leave, so 200.00 are owed to him. Annual leave on days he worked
/// changes no salary and is not named.
#[tokio::test]
async fn a_late_paid_leave_is_named_with_what_a_correction_would_move() {
    let w = world().await;
    source(&w, "LIVE").await;
    let november = paid_november(&w).await;
    let slip = payslip(&w, november, w.absent).await;
    assert_eq!(line(&slip, "ABSENCE"), Some((Some(1), 20_000)));
    approved_leave(&w, w.extra, "annual", nov(22), nov(24)).await;
    assert!(open(&w).await.is_empty(), "he worked on them");

    approved_leave(&w, w.absent, "annual", nov(8), nov(8)).await;
    let found = open(&w).await;
    assert_eq!(found.len(), 1);
    let row = &found[0];
    assert_eq!((row.run_id, row.employee.id), (november, w.absent));
    assert!(row.days.is_empty());
    assert_eq!(paid_days(row), [(nov(8), 0, 100)]);
    assert_eq!(halalas(row), Some(20_000));
    assert_eq!(
        checked(&w, DECEMBER).await.to_pay,
        Money::from_halalas(20_000)
    );
    let draft = PayslipCorrectionDraft::default();
    assert_eq!(correct_his(&w, november, w.absent, draft).await, 20_000);
    assert!(open(&w).await.is_empty());
    w.db.drop_database().await;
}

/// The other way round: the month paid the day as leave, and it is an absence now.
#[tokio::test]
async fn a_paid_leave_that_is_none_any_more_was_paid_too_much() {
    let w = world().await;
    source(&w, "LIVE").await;
    approved_leave(&w, w.absent, "annual", nov(8), nov(8)).await;
    let november = paid_november(&w).await;
    let slip = payslip(&w, november, w.absent).await;
    assert_eq!(line(&slip, "ABSENCE"), None);
    assert!(open(&w).await.is_empty());

    taken_back(&w, w.absent, nov(8), nov(8)).await;
    let found = open(&w).await;
    assert_eq!(found.len(), 1);
    assert_eq!(paid_days(&found[0]), [(nov(8), 100, 0)]);
    assert_eq!(halalas(&found[0]), Some(-20_000));
    let draft = PayslipCorrectionDraft::default();
    assert_eq!(correct_his(&w, november, w.absent, draft).await, -20_000);
    assert!(open(&w).await.is_empty());
    w.db.drop_database().await;
}

/// A month paid without attendance: nobody recorded whether he worked, so there is no amount and HR looks itself. It leaves the row with a
/// reason; another day later, and it is asked again. Leave that came later took nothing from him and is not named.
#[tokio::test]
async fn without_attendance_a_changed_paid_leave_is_for_hr_to_check_by_hand() {
    let w = world().await;
    source(&w, "NONE").await;
    approved_leave(&w, w.refused, "annual", nov(22), nov(23)).await;
    approved_leave(&w, w.refused, "annual", nov(25), nov(25)).await;
    let november = paid_november(&w).await;
    approved_leave(&w, w.extra, "annual", nov(22), nov(24)).await;
    assert!(open(&w).await.is_empty());

    taken_back(&w, w.refused, nov(22), nov(23)).await;
    let found = open(&w).await;
    assert_eq!(found.len(), 1);
    let row = &found[0];
    assert_eq!((row.run_id, row.employee.id), (november, w.refused));
    assert_eq!(paid_days(row), [22, 23].map(|day| (nov(day), 100, 0)));
    assert_eq!(row.amount, None);
    let sum = checked(&w, DECEMBER).await;
    assert_eq!((sum.count, sum.without_amount), (1, 1));

    let left = leave_it(&w, &w.hr, row).await.unwrap();
    assert_eq!(left.state, LateUnpaidLeaveState::Left);
    assert!(open(&w).await.is_empty());
    taken_back(&w, w.refused, nov(25), nov(25)).await;
    let again = open(&w).await;
    assert_eq!(
        paid_days(&again[0]),
        [22, 23, 25].map(|day| (nov(day), 100, 0))
    );
    // Sick leave can be paid in part, so a later one is always named.
    approved_leave(&w, w.extra, "sick", nov(29), nov(29)).await;
    let both = open(&w).await;
    assert_eq!(both.len(), 2);
    let his = both.iter().find(|row| row.employee.id == w.extra).unwrap();
    assert_eq!(paid_days(his), [(nov(29), 0, 100)]);
    assert_eq!(his.amount, None);
    w.db.drop_database().await;
}

/// A month paid from live attendance took the day without a punch as an absence. The leave that came later moves no money, and neither
/// does taking it back: no list asks for the day a second time (q1158-1).
#[tokio::test]
async fn a_day_that_was_taken_as_an_absence_is_not_asked_for_again() {
    let w = world().await;
    source(&w, "LIVE").await;
    let november = paid_november(&w).await;
    let slip = payslip(&w, november, w.absent).await;
    assert_eq!(line(&slip, "ABSENCE"), Some((Some(1), 20_000)));
    let nothing = LateUnpaidLeaveSum {
        count: 1,
        without_effect: 1,
        ..LateUnpaidLeaveSum::default()
    };
    for (taken, right) in [(0, 100), (100, 0)] {
        if right == 100 {
            approved_leave(&w, w.absent, "unpaid", nov(8), nov(8)).await;
        } else {
            taken_back(&w, w.absent, nov(8), nov(8)).await;
        }
        let found = open(&w).await;
        assert_eq!(days(&found[0]), [(nov(8), taken, right)]);
        assert_eq!(halalas(&found[0]), Some(0), "{right}");
        assert_eq!(checked(&w, DECEMBER).await, nothing);
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let of_him = late::sum_of_person(&w.module, &mut tx, w.absent).await;
        assert_eq!(of_him.unwrap(), Some(nothing), "his settlement");
        tx.commit().await.unwrap();
        let draft = PayslipCorrectionDraft::default();
        assert_eq!(correct_his(&w, november, w.absent, draft).await, 0);
        assert!(open(&w).await.is_empty(), "{right}");
    }
    w.db.drop_database().await;
}

/// HR leaves exactly what it saw: one more day, and the row is back with both.
#[tokio::test]
async fn a_row_that_was_left_comes_back_when_its_days_change() {
    let w = world().await;
    source(&w, "LIVE").await;
    let november = paid_november(&w).await;
    approved_leave(&w, w.refused, "unpaid", nov(22), nov(24)).await;
    let first = open(&w).await.remove(0);
    let place = (november, w.refused);
    let hr = caller(&w.hr);
    let short = late::leave(&w.module, &hr, &meta(), place, &because("short", &first)).await;
    refused_with(
        &short.unwrap_err(),
        ErrorCode::ValidationFailed,
        "reason",
        "LENGTH",
    );

    let left = leave_it(&w, &w.hr, &first).await.unwrap();
    assert_eq!(left.state, LateUnpaidLeaveState::Left);
    let why = left.left.unwrap();
    assert_eq!(why.reason, REASON);
    assert_eq!(why.by.map(|who| who.id), Some(w.absent));
    assert!(open(&w).await.is_empty());
    assert_eq!(rows(&w, LateUnpaidLeaveState::Left).await.len(), 1);
    assert_eq!(checked(&w, DECEMBER).await, LateUnpaidLeaveSum::default());
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let of_him = late::sum_of_person(&w.module, &mut tx, w.refused)
        .await
        .unwrap();
    assert_eq!(of_him, None);
    tx.commit().await.unwrap();
    let again = leave_it(&w, &w.hr, &first).await.unwrap_err();
    refused_with(&again, ErrorCode::Conflict, "state", "LEFT");

    approved_leave(&w, w.refused, "unpaid", nov(25), nov(25)).await;
    let back = open(&w).await;
    assert_eq!(back.len(), 1);
    assert_eq!(halalas(&back[0]), Some(-80_000));
    assert!(back[0].left.is_none());
    let old = leave_it(&w, &w.hr, &first).await.unwrap_err();
    refused_with(&old, ErrorCode::Conflict, "check", "CHANGED");

    leave_it(&w, &w.hr, &back[0]).await.unwrap();
    assert!(open(&w).await.is_empty());
    let taken_back = late::take_back(&w.module, &hr, &meta(), place).await;
    assert_eq!(taken_back.unwrap().state, LateUnpaidLeaveState::Open);
    let of_all = open(&w).await;
    assert_eq!(of_all, back);
    let none = late::take_back(&w.module, &hr, &meta(), place).await;
    assert_eq!(none.unwrap_err().code, ErrorCode::NotFound);

    // Both answers are kept, and an ended one never changes again.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let kept: (i64, i64) = sqlx::query_as(
        "SELECT count(*), count(ended_at) FROM payroll_late_leave_left WHERE tenant_id = $1",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(kept, (2, 2));
    let revived = sqlx::query(
        "UPDATE payroll_late_leave_left SET ended_at = NULL, ended_by_membership_id = NULL WHERE tenant_id = $1",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap_err();
    let refused = revived.as_database_error().unwrap();
    assert_eq!(refused.code().as_deref(), Some("23514"));
    drop(tx);
    w.db.drop_database().await;
}

/// A month with a closing day from before T-0293: nobody judged the days after it, so they are listed. Once they are differences, the
/// difference settles them and the row is gone.
#[tokio::test]
async fn days_after_an_old_closing_day_are_listed_until_they_are_differences() {
    let (w, november) = closed_on_the_25th().await;
    let late_days = (nov(29), nov(30));
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    leave_row(&mut tx, &w, w.refused, "unpaid", late_days).await;
    tx.commit().await.unwrap();
    let found = open(&w).await;
    assert_eq!(found.len(), 1);
    assert_eq!(
        (found[0].run_id, halalas(&found[0])),
        (november, Some(-40_000))
    );
    assert_eq!(days(&found[0]), [29, 30].map(|day| (nov(day), 0, 100)));

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    judged_again(&mut tx, w.refused, late_days).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(all_open(&w).await.items.len(), 2);
    assert!(open(&w).await.is_empty());
    for _ in 0..2 {
        // Whatever HR answers, the day stays with its difference.
        let owner = caller(&w.owner);
        let waiting = all_open(&w).await.items;
        let Some(one) = waiting
            .iter()
            .find(|one| one.state == OpenDifferenceState::Undecided)
        else {
            break;
        };
        let id = one.difference_id;
        let read = sheet::difference(&w.time, &owner, id).await.unwrap();
        let input = SheetDifferenceInput {
            action: SheetDifferenceAction::Ignore,
            accepted_minutes: None,
            reason: Some(REASON.to_owned()),
            facts_key: read.facts_key,
            salary_month: None,
        };
        sheet::decide_difference(&w.time, &owner, &meta(), id, &input)
            .await
            .unwrap();
    }
    assert!(all_open(&w).await.items.is_empty());
    assert!(open(&w).await.is_empty());
    w.db.drop_database().await;
}

/// Who may read and answer, himself, the pages, and another company.
#[tokio::test]
async fn only_who_manages_runs_answers_and_never_about_himself() {
    let w = world().await;
    source(&w, "LIVE").await;
    paid_november(&w).await;
    for employee in [w.absent, w.refused] {
        approved_leave(&w, employee, "unpaid", nov(22), nov(22)).await;
    }
    let one = PageRequest::new(Some(1), None).unwrap();
    let state = LateUnpaidLeaveState::Open;
    let first = page_of(&w, &w.hr, state, &one).await.unwrap();
    assert_eq!((first.sum.count, first.items.len()), (2, 1));
    let next = PageRequest::new(Some(1), first.page.next_cursor().map(str::to_owned)).unwrap();
    let second = page_of(&w, &w.hr, state, &next).await.unwrap();
    assert!(!second.page.has_more());
    let (his, other) = (&first.items[0], &second.items[0]);
    assert_eq!((his.employee.id, other.employee.id), (w.absent, w.refused));

    // HR is E1 himself.
    assert!(his.own_record && !other.own_record);
    let own = leave_it(&w, &w.hr, his).await.unwrap_err();
    refused_with(&own, ErrorCode::Forbidden, "employee_id", "OWN_RECORD");

    let whole = PageRequest::new(None, None).unwrap();
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    for (role, reads) in [
        (DefaultRole::HrOfficer, true),
        (DefaultRole::Manager, false),
        (DefaultRole::Employee, false),
    ] {
        let who = member_with_role(migrator, app, w.tenant, role).await;
        let list = page_of(&w, &who, state, &whole).await;
        assert_eq!(list.is_ok(), reads, "{role:?}");
        let answer = leave_it(&w, &who, other).await.unwrap_err();
        assert_eq!(answer.code, ErrorCode::Forbidden, "{role:?}");
        let place = (other.run_id, other.employee.id);
        let back = late::take_back(&w.module, &caller(&who), &meta(), place).await;
        assert_eq!(back.unwrap_err().code, ErrorCode::Forbidden, "{role:?}");
    }
    let elsewhere = tenant_with_roles(migrator, app, &REGISTRY).await;
    let stranger = member_with_role(migrator, app, elsewhere, DefaultRole::Owner).await;
    let list = page_of(&w, &stranger, state, &whole).await.unwrap();
    assert!(list.items.is_empty() && list.sum.count == 0);
    let answer = leave_it(&w, &stranger, other).await.unwrap_err();
    assert_eq!(answer.code, ErrorCode::NotFound);

    for row in [his, other] {
        leave_it(&w, &w.owner, row).await.unwrap();
    }
    assert!(open(&w).await.is_empty());
    w.db.drop_database().await;
}
