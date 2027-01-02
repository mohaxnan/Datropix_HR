//! The cut-off day of a pay group (T-0288 S1, migration 0154) against a real PostgreSQL: which run counts which day, one window set
//! by hand, moves between groups, a leaver, the salary as the most that is taken, and the locks of past days. That a group without a
//! cut-off day pays as before is in `whole_payslip_db.rs`. 2027-02-28 is a Sunday; Friday and Saturday are free. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod group_world;

use access::DefaultRole;
use attendance::PayrollLocks;
use chrono::NaiveDate;
use group_world::windows::{
    amount, by_hand, choose, counted, day, days, not_counted, punches, settings, slip, span, sql,
    unpaid_leave,
};
use group_world::{World, caller, forbidden, group, locked, member, meta, refused, world};
use kernel::{CivilDate, ErrorCode};
use payroll::month_order::{self, PayrollRunSkipInput};
use payroll::pay_groups::{PayGroupMemberInput, PayGroupRunInput, create_run, place};
use payroll::time_locks::LockedMonths;
use payroll::windows::{self, PayGroupWindowInput};
use tenancy::settings::SheetAttendanceSource::{ConfirmedSheet, Live};
use uuid::Uuid;

async fn day_is_locked(w: &World, day: NaiveDate) -> bool {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    LockedMonths
        .locked(&mut tx, &[w.entity], day, day)
        .await
        .unwrap()
}

#[tokio::test]
async fn each_day_goes_to_the_run_whose_window_it_is_in() {
    let w = world().await;
    let main = w.default_group().await;
    // E1 is absent before and after both cut-offs; E2 is on unpaid leave over the second one.
    let absent = [day(2, 24), day(2, 28), day(3, 24), day(3, 30)];
    punches(&w, &absent.map(|day| (0, day))).await;
    unpaid_leave(&w, 1, day(3, 24), day(3, 28)).await;
    let january = locked(&w, w.open(main, "2027-01").await).await;
    assert_eq!(january.attendance_window, span(day(1, 1), day(1, 31)));

    let saved = choose(&w, main, Some(25), Some(Live)).await.unwrap();
    assert_eq!(saved.cutoff_day, Some(25));
    let next = saved.next_window;
    assert_eq!((next.month.as_str(), next.days), ("2027-02", 25));
    let ahead = windows::preview(&w.module, &caller(&w.hr), main, Some(19))
        .await
        .unwrap();
    let lengths: Vec<i64> = ahead.items.iter().map(|one| one.days).collect();
    assert_eq!(lengths, [19, 28, 31]);

    let february = w.open(main, "2027-02").await;
    // While a run is open the cut-off day stays; everything else may change.
    let answer = choose(&w, main, Some(20), Some(Live)).await;
    refused(
        answer,
        ErrorCode::Conflict,
        "cutoff_day",
        windows::GROUP_RUN_OPEN,
    );
    choose(&w, main, Some(25), Some(Live)).await.unwrap();
    let february = locked(&w, february).await;
    assert_eq!(february.attendance_window, span(day(2, 1), day(2, 25)));
    let one = slip(&w, february.id, 0).await;
    assert_eq!(days(&one), (1, 0));
    assert_eq!(counted(&one), Some(span(day(2, 1), day(2, 25))));
    // The salary is that of the whole month.
    assert_eq!((one.employed_days, amount(&one, "BASIC")), (28, 600_000));
    assert!(!one.warnings.iter().any(|w| w == "ATTENDANCE_PARTIAL"));

    // A day before the cut-off is paid, the days after it are open.
    assert!(day_is_locked(&w, day(2, 25)).await);
    assert!(!day_is_locked(&w, day(2, 26)).await);

    let march = w.open(main, "2027-03").await;
    let march = w.calculate(march).await;
    assert_eq!(march.attendance_window, span(day(2, 26), day(3, 25)));
    assert_eq!(days(&slip(&w, march.id, 0).await), (2, 0));
    assert_eq!(days(&slip(&w, march.id, 1).await), (0, 2));

    // A rule about a day after the cut-off of February reaches the run of March, one after its own does not.
    for (changed, again) in [(day(3, 26), false), (day(2, 28), true)] {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        LockedMonths
            .attendance_changed(&mut tx, w.people[0], changed, Some(changed))
            .await
            .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(
            w.run(march.id).await.needs_recalculation,
            again,
            "{changed}"
        );
    }
    locked(&w, march.id).await;

    // April: the rest of the leave and the absence of the 30th.
    let april = w.calculate(w.open(main, "2027-04").await).await;
    assert_eq!(april.attendance_window, span(day(3, 26), day(4, 25)));
    assert_eq!(days(&slip(&w, april.id, 0).await), (1, 0));
    assert_eq!(days(&slip(&w, april.id, 1).await), (0, 3));
    w.db.drop_database().await;
}

#[tokio::test]
async fn one_month_ends_on_a_day_set_by_hand() {
    let w = world().await;
    let main = w.default_group().await;
    punches(&w, &[(0, day(3, 22))]).await;
    choose(&w, main, Some(25), Some(Live)).await.unwrap();

    let march = w.calculate(w.open(main, "2027-03").await).await;
    assert_eq!(days(&slip(&w, march.id, 0).await), (1, 0));
    let first = settings(&w, main).await;
    let next = &first.next_window;
    assert_eq!((next.month.as_str(), next.set_by_hand), ("2027-03", false));
    let who = member(&w, DefaultRole::Employee).await;
    let input = PayGroupWindowInput {
        to: None,
        expected_version: first.version,
    };
    let (by, meta) = (caller(&who), meta());
    let answer = windows::set_window(&w.module, &by, &meta, main, "2027-03", &input).await;
    forbidden(answer, "an employee");
    for bad in [day(2, 28), day(4, 1)] {
        let answer = by_hand(&w, main, "2027-03", Some(bad)).await;
        refused(answer, ErrorCode::ValidationFailed, "to", "OUT_OF_RANGE");
    }

    let saved = by_hand(&w, main, "2027-03", Some(day(3, 20)))
        .await
        .unwrap();
    assert_eq!(saved.version, first.version + 1);
    assert!(saved.next_window.set_by_hand);
    assert_eq!(saved.cutoff_day, Some(25));
    let run = w.run(march.id).await;
    assert_eq!(run.attendance_window, span(day(3, 1), day(3, 20)));
    assert!(run.needs_recalculation);
    w.calculate(march.id).await;
    assert_eq!(days(&slip(&w, march.id, 0).await), (0, 0));

    // Null gives the cut-off day back; then the 20th again, and the run is locked with it.
    let back = by_hand(&w, main, "2027-03", None).await.unwrap();
    assert_eq!(back.next_window.to, CivilDate::from_naive(day(3, 25)));
    by_hand(&w, main, "2027-03", Some(day(3, 20)))
        .await
        .unwrap();
    locked(&w, march.id).await;
    let answer = by_hand(&w, main, "2027-03", None).await;
    refused(
        answer,
        ErrorCode::Conflict,
        "month",
        windows::GROUP_RUN_SENT,
    );
    // Nor does the database let it move.
    let moved =
        "UPDATE payroll_runs SET window_to = window_to + 1 WHERE tenant_id = $1 AND id = $2";
    assert!(sql(&w, moved, march.id).await.is_err());

    let april = w.calculate(w.open(main, "2027-04").await).await;
    assert_eq!(april.attendance_window, span(day(3, 21), day(4, 25)));
    assert_eq!(days(&slip(&w, april.id, 0).await), (1, 0));
    let answer = by_hand(&w, main, "2027-03", None).await;
    refused(
        answer,
        ErrorCode::Conflict,
        "month",
        windows::LATER_MONTH_OPENED,
    );
    w.db.drop_database().await;
}

/// E2 and E3 change places between a group with a cut-off day and one without.
#[tokio::test]
async fn a_move_between_groups_loses_no_day_and_counts_none_twice() {
    let w = world().await;
    let main = w.default_group().await;
    let cut = group(&w, "مجموعة ب").await;
    let absent = [
        (1, day(2, 28)),
        (1, day(3, 30)),
        (2, day(2, 28)),
        (2, day(3, 24)),
    ];
    punches(&w, &absent).await;
    choose(&w, cut, Some(25), Some(Live)).await.unwrap();
    let put = async |who: usize, group: Uuid, month: &str| {
        let input = PayGroupMemberInput {
            employee_id: w.people[who],
            from_month: month.to_owned(),
            expected_pay_group_id: None,
        };
        place(&w.module, &caller(&w.owner), &meta(), group, &input)
            .await
            .unwrap();
    };
    put(1, cut, "2027-02").await;
    let february_main = locked(&w, w.open(main, "2027-02").await).await;
    // His old group of the month before is still open when the new one is calculated first.
    let february_cut = w.open(cut, "2027-02").await;
    put(1, main, "2027-03").await;
    put(2, cut, "2027-03").await;
    let march_main = w.calculate(w.open(main, "2027-03").await).await;
    let moved = slip(&w, march_main.id, 1).await;
    assert_eq!(counted(&moved), Some(span(day(2, 26), day(3, 31))));
    assert_eq!(days(&moved), (2, 0));
    assert_eq!(not_counted(&moved), []);
    let stayed = slip(&w, march_main.id, 0).await;
    assert_eq!(counted(&stayed), None);

    let february_cut = locked(&w, february_cut).await;
    assert_eq!(days(&slip(&w, february_cut.id, 1).await), (0, 0));
    assert_eq!(days(&slip(&w, february_main.id, 2).await), (1, 0));

    // February was whole for him: March begins on the first, though the group begins on the 26th.
    let march_cut = w.calculate(w.open(cut, "2027-03").await).await;
    assert_eq!(
        march_cut.attendance_window.from,
        CivilDate::from_naive(day(2, 26))
    );
    let other = slip(&w, march_cut.id, 2).await;
    assert_eq!(counted(&other), Some(span(day(3, 1), day(3, 25))));
    assert_eq!(days(&other), (1, 0));
    w.db.drop_database().await;
}

#[tokio::test]
async fn days_that_no_run_counts_yet_are_said() {
    let w = world().await;
    let main = w.default_group().await;
    let cut = group(&w, "مجموعة ب").await;
    punches(&w, &[]).await;
    choose(&w, cut, Some(25), Some(Live)).await.unwrap();
    for (who, group, month) in [
        (0, cut, "2027-02"),
        (1, cut, "2027-02"),
        (1, main, "2027-03"),
    ] {
        let input = PayGroupMemberInput {
            employee_id: w.people[who],
            from_month: month.to_owned(),
            expected_pay_group_id: None,
        };
        let me = caller(&w.owner);
        place(&w.module, &me, &meta(), group, &input).await.unwrap();
    }
    locked(&w, w.open(cut, "2027-02").await).await;
    // E1 leaves after the cut-off of March.
    let leaves = "UPDATE employees SET status = 'INACTIVE', end_date = '2027-03-30' WHERE tenant_id = $1 AND id = $2";
    sql(&w, leaves, w.people[0]).await.unwrap();
    let march = w.calculate(w.open(cut, "2027-03").await).await;
    let leaver = slip(&w, march.id, 0).await;
    assert_eq!(not_counted(&leaver), [span(day(3, 26), day(3, 30))]);
    assert_eq!(leaver.employed_days, 30);

    // E2 comes into a group that pays from the confirmed sheet: the sheet of the legal entity begins earlier for him.
    choose(&w, main, None, Some(ConfirmedSheet)).await.unwrap();
    let march = w.calculate(w.open(main, "2027-03").await).await;
    let mover = slip(&w, march.id, 1).await;
    assert_eq!(not_counted(&mover), []);
    assert_eq!(counted(&mover), Some(span(day(2, 26), day(3, 31))));
    assert_eq!(not_counted(&slip(&w, march.id, 2).await), []);
    w.db.drop_database().await;
}

async fn skipped(w: &World, run: Uuid) {
    let input = PayrollRunSkipInput {
        reason: "Nobody was paid here".into(),
        wages_paid_outside: true,
    };
    month_order::skip(&w.module, &caller(&w.owner), &meta(), run, &input)
        .await
        .unwrap();
}

/// A month without a run, or with a skipped one: its days are in no window, and the next run names them and the people.
#[tokio::test]
async fn the_days_of_a_month_without_a_run_are_said_and_not_counted() {
    for skip in [false, true] {
        let w = world().await;
        let main = w.default_group().await;
        punches(&w, &[(0, day(1, 28)), (0, day(2, 24)), (0, day(3, 24))]).await;
        choose(&w, main, Some(25), Some(Live)).await.unwrap();
        locked(&w, w.open(main, "2027-01").await).await;
        if skip {
            skipped(&w, w.open(main, "2027-02").await).await;
        }
        // E2 joins in the month that is missing, E3 after it.
        let joins =
            "UPDATE employees SET hire_date = '2027-02-10' WHERE tenant_id = $1 AND id = $2";
        sql(&w, joins, w.people[1]).await.unwrap();
        let joins =
            "UPDATE employees SET hire_date = '2027-03-02' WHERE tenant_id = $1 AND id = $2";
        sql(&w, joins, w.people[2]).await.unwrap();

        // After a skipped month the run begins the day after its cut-off, else on the first of its month.
        let (first, last) = if skip {
            (day(2, 26), day(2, 25))
        } else {
            (day(3, 1), day(2, 28))
        };
        let march = w.calculate(w.open(main, "2027-03").await).await;
        assert_eq!(march.attendance_window, span(first, day(3, 25)));
        let one = slip(&w, march.id, 0).await;
        assert_eq!(not_counted(&one), [span(day(1, 26), last)]);
        assert_eq!(days(&one), (1, 0));
        let joined = slip(&w, march.id, 1).await;
        assert_eq!(not_counted(&joined), [span(day(2, 10), last)]);
        assert_eq!(not_counted(&slip(&w, march.id, 2).await), []);

        // Whoever approves reads the same, and the lock finds nothing changed.
        locked(&w, march.id).await;
        let paid = payroll::payslips::get(&w.module, &caller(&w.owner), march.id, w.people[0])
            .await
            .unwrap();
        assert_eq!(not_counted(&paid), [span(day(1, 26), last)]);
        w.db.drop_database().await;
    }
}

/// Without a cut-off day a missing month says nothing, as before.
#[tokio::test]
async fn a_missing_calendar_month_says_nothing_new() {
    let w = world().await;
    let main = w.default_group().await;
    punches(&w, &[]).await;
    locked(&w, w.open(main, "2027-01").await).await;
    let march = w.calculate(w.open(main, "2027-03").await).await;
    assert_eq!(not_counted(&slip(&w, march.id, 0).await), []);
    assert_eq!(counted(&slip(&w, march.id, 0).await), None);
    w.db.drop_database().await;
}

/// From the 25th to none: March counts 34 days, all of them unpaid leave.
#[tokio::test]
async fn a_long_window_never_takes_more_than_the_salary() {
    let w = world().await;
    let main = w.default_group().await;
    punches(&w, &[]).await;
    unpaid_leave(&w, 0, day(2, 26), day(3, 31)).await;
    choose(&w, main, Some(25), Some(Live)).await.unwrap();
    locked(&w, w.open(main, "2027-02").await).await;
    // The days after the 25th are still to be counted.
    let saved = choose(&w, main, None, Some(Live)).await.unwrap();
    assert_eq!(saved.next_window.days, 34);

    let march = w.calculate(w.open(main, "2027-03").await).await;
    let slip = slip(&w, march.id, 0).await;
    assert_eq!(days(&slip), (0, 34));
    assert_eq!(amount(&slip, "UNPAID_LEAVE"), 600_000);
    let window = slip.facts.attendance.unwrap().window.unwrap();
    // 34 days of 200.00 are 6 800.00.
    assert_eq!(window.not_taken.halalas(), 80_000);
    assert!(slip.warnings.iter().any(|w| w == windows::OVER_SALARY));

    // Locked, the next month is a calendar month again.
    locked(&w, march.id).await;
    let free = choose(&w, main, None, None).await.unwrap();
    assert_eq!(free.next_window.days, 30);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_trial_run_follows_the_cut_off_day() {
    let w = world().await;
    let main = w.default_group().await;
    punches(&w, &[(0, day(3, 24))]).await;
    let input = PayGroupRunInput {
        month: "2027-03".into(),
        is_trial: true,
    };
    let trial = create_run(&w.module, &caller(&w.hr), &meta(), main, &input)
        .await
        .unwrap();
    w.calculate(trial.id).await;
    // It follows what the group chooses.
    choose(&w, main, Some(20), Some(Live)).await.unwrap();
    let now = w.run(trial.id).await;
    assert_eq!(now.attendance_window, span(day(3, 1), day(3, 20)));
    assert!(now.needs_recalculation);
    w.calculate(trial.id).await;
    assert_eq!(days(&slip(&w, trial.id, 0).await), (0, 0));
    w.db.drop_database().await;
}

/// No cut-off day and no day by hand changes while the run of the month is sent, so a run that comes back counts the days it was sent with
/// (q0154-1). Once it is back the days can change, and the run has to be calculated again.
#[tokio::test]
async fn the_days_of_a_sent_run_cannot_change_until_it_comes_back() {
    let w = world().await;
    let main = w.default_group().await;
    choose(&w, main, Some(25), Some(Live)).await.unwrap();
    punches(&w, &[]).await;
    let run = w.open(main, "2027-02").await;
    w.calculate(run).await;
    let (hr, owner) = (caller(&w.hr), caller(&w.owner));
    let sent = payroll::runs::review(&w.module, &hr, &meta(), run)
        .await
        .unwrap();
    refused(
        choose(&w, main, Some(20), Some(Live)).await,
        ErrorCode::Conflict,
        "cutoff_day",
        windows::GROUP_RUN_OPEN,
    );
    refused(
        by_hand(&w, main, "2027-02", Some(day(2, 20))).await,
        ErrorCode::Conflict,
        "month",
        windows::GROUP_RUN_SENT,
    );

    let engine = &w.module.attendance.approvals;
    let request = sent.approval_request_id.unwrap();
    let seen = approvals::requests::get(engine, &owner, request)
        .await
        .unwrap();
    let back = approvals::requests::DecisionInput {
        decision: approvals::requests::Decision::Return,
        activation: seen.request.activation,
        comment: Some("A synthetic note".into()),
    };
    approvals::requests::decide(engine, &owner, &meta(), request, &back)
        .await
        .unwrap();
    group_world::drain(&w).await;
    let returned = w.run(run).await;
    assert!(!returned.needs_recalculation);
    assert_eq!(returned.attendance_window, span(day(2, 1), day(2, 25)));
    by_hand(&w, main, "2027-02", Some(day(2, 20)))
        .await
        .unwrap();
    let moved = w.run(run).await;
    assert!(moved.needs_recalculation);
    assert_eq!(moved.attendance_window, span(day(2, 1), day(2, 20)));
    w.db.drop_database().await;
}
