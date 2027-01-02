//! Which day is counted and at what price when a pay group has a cut-off day (T-0288 S1b), against a real PostgreSQL. Friday and
//! Saturday are free. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod group_world;

use std::collections::BTreeMap;

use attendance::PayrollLocks;
use chrono::{Datelike, NaiveDate};
use group_world::windows::{
    amount, by_hand, choose, counted, day, days, not_counted, paid_from, punches, slip, span, sql,
    unpaid_leave,
};
use group_world::{World, caller, group, locked, meta, refused, world};
use kernel::ErrorCode;
use leave::cancel::{LeaveDays, PayRuns};
use payroll::month_order::{self, PayrollRunSkipInput};
use payroll::pay_groups::{PayGroupMemberInput, place};
use payroll::time_locks::LockedMonths;
use payroll::windows::NEXT_MONTH_COUNTED;
use tenancy::settings::SheetAttendanceSource::Live;
use uuid::Uuid;

async fn put(w: &World, who: usize, group: Uuid, month: &str) {
    let input = PayGroupMemberInput {
        employee_id: w.people[who],
        from_month: month.to_owned(),
        expected_pay_group_id: None,
    };
    place(&w.module, &caller(&w.owner), &meta(), group, &input)
        .await
        .unwrap();
}

/// 6 000 to 9 000, 5 000 to 8 000 and 4 500 down to 3 000, all on 1 March: a day of February costs what it paid.
#[tokio::test]
async fn a_day_of_the_month_before_has_the_price_of_its_own_pay() {
    let w = world().await;
    let main = w.default_group().await;
    let absent = [(0, day(2, 28)), (0, day(3, 3)), (2, day(2, 28))];
    punches(&w, &absent).await;
    unpaid_leave(&w, 1, day(2, 27), day(3, 2)).await;
    choose(&w, main, Some(25), Some(Live)).await.unwrap();
    let february = locked(&w, w.open(main, "2027-02").await).await;
    assert_eq!(days(&slip(&w, february.id, 0).await), (0, 0));
    for (who, basic) in [(0, 900_000), (1, 800_000), (2, 300_000)] {
        paid_from(&w, who, day(3, 1), basic).await;
    }
    let run = w.open(main, "2027-03").await;
    w.calculate(run).await;
    let (one, two, three) = (
        slip(&w, run, 0).await,
        slip(&w, run, 1).await,
        slip(&w, run, 2).await,
    );
    assert_eq!(amount(&one, "BASIC"), 900_000);
    assert_eq!((days(&one), amount(&one, "ABSENCE")), ((2, 0), 50_000));
    // Two days at 166.67 and two at 266.67, rounded together for each pay.
    assert_eq!(
        (days(&two), amount(&two, "UNPAID_LEAVE")),
        ((0, 4), 33_333 + 53_333)
    );
    assert_eq!((days(&three), amount(&three, "ABSENCE")), ((1, 0), 15_000));
    let rates = one.facts.attendance.as_ref().unwrap().rates.as_ref();
    let kept = &rates.unwrap().before_month;
    assert_eq!(kept.len(), 1);
    assert_eq!(
        (kept[0].from.as_naive(), kept[0].to.as_naive()),
        (day(2, 26), day(2, 28))
    );
    assert_eq!(kept[0].days_wage, 600_000);
    // The approver reads the same, and the lock finds nothing changed.
    locked(&w, run).await;

    // Opened again, it counts the days it counted.
    let input = payroll::reopen::PayrollRunReopenInput {
        reason: "A synthetic reason".into(),
        expected_reopen_count: 0,
        acknowledge_bank_file: false,
    };
    payroll::reopen::reopen(&w.module, &caller(&w.owner), &meta(), run, &input)
        .await
        .unwrap();
    w.calculate(run).await;
    let again = slip(&w, run, 0).await;
    assert_eq!(counted(&again), Some(span(day(2, 26), day(3, 25))));
    assert_eq!(again.lines, one.lines);
    w.db.drop_database().await;
}

/// He goes from a group with a cut-off day into one without, whose March is locked while his February there is not opened yet.
#[tokio::test]
async fn no_month_ends_where_another_group_did_not_begin() {
    let w = world().await;
    let main = w.default_group().await;
    let cut = group(&w, "مجموعة ب").await;
    punches(&w, &[]).await;
    choose(&w, cut, Some(25), Some(Live)).await.unwrap();
    put(&w, 1, cut, "2027-01").await;
    locked(&w, w.open(cut, "2027-01").await).await;
    for month in ["2027-01", "2027-02"] {
        locked(&w, w.open(main, month).await).await;
    }
    put(&w, 1, main, "2027-03").await;
    let march = locked(&w, w.open(main, "2027-03").await).await;
    let his = slip(&w, march.id, 1).await;
    assert_eq!(counted(&his), Some(span(day(2, 26), day(3, 31))));
    // To the 28th three days would count twice, to the 20th five would be lost.
    for last in [28, 20] {
        let answer = by_hand(&w, cut, "2027-02", Some(day(2, last))).await;
        refused(answer, ErrorCode::Conflict, "month", NEXT_MONTH_COUNTED);
    }
    let february = locked(&w, w.open(cut, "2027-02").await).await;
    let his = slip(&w, february.id, 1).await;
    assert_eq!(counted(&his), Some(span(day(1, 26), day(2, 25))));
    w.db.drop_database().await;
}

/// March is locked for both groups. The 28th is counted in it for E1 and in April for E2.
#[tokio::test]
async fn a_day_is_closed_by_the_run_of_his_own_group() {
    let w = world().await;
    let main = w.default_group().await;
    let cut = group(&w, "مجموعة ب").await;
    punches(&w, &[]).await;
    choose(&w, cut, Some(25), Some(Live)).await.unwrap();
    put(&w, 1, cut, "2027-03").await;
    for group in [main, cut] {
        locked(&w, w.open(group, "2027-03").await).await;
    }
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for (who, date, closed) in [
        (0, day(3, 28), true),
        (1, day(3, 28), false),
        (1, day(3, 25), true),
    ] {
        let person = [w.people[who]];
        let locked = LockedMonths
            .locked_of(&mut tx, &person, &[w.entity], date, date)
            .await
            .unwrap();
        assert_eq!(locked, closed, "E{} {date}", who + 1);
        let leave = LeaveDays {
            employee_id: w.people[who],
            legal_entities: &[w.entity],
            from: date,
            to: date,
        };
        let runs = LockedMonths.with_days_of(&mut tx, leave, false).await;
        assert_eq!(!runs.unwrap().is_empty(), closed, "E{} {date}", who + 1);
    }
    drop(tx);
    w.db.drop_database().await;
}

/// The lines of annual leave split the pay of the month: leave before its first day is not among them.
#[tokio::test]
async fn paid_leave_lines_have_the_days_of_the_month() {
    let w = world().await;
    let main = w.default_group().await;
    punches(&w, &[]).await;
    let setting = "INSERT INTO payroll_calculation_settings (tenant_id, paid_leave_difference) \
                   SELECT $1, 'OWN_LINES' WHERE $2::uuid IS NOT NULL";
    sql(&w, setting, w.people[0]).await.unwrap();
    let leave = "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
                 days, pay_breakdown, status, decided_at) \
                 SELECT $1, $2, id, code, DATE '2027-02-26', DATE '2027-03-02', 5, '[]', 'APPROVED', now() \
                 FROM leave_types WHERE tenant_id = $1 AND code = 'annual' ORDER BY effective_from DESC LIMIT 1";
    sql(&w, leave, w.people[0]).await.unwrap();
    choose(&w, main, Some(25), Some(Live)).await.unwrap();
    locked(&w, w.open(main, "2027-02").await).await;
    let march = w.calculate(w.open(main, "2027-03").await).await;
    let slip = slip(&w, march.id, 0).await;
    assert_eq!(counted(&slip), Some(span(day(2, 26), day(3, 25))));
    let on_leave = slip.lines.iter().find(|l| l.code == "PAID_LEAVE_BASIC");
    // Two days of 6 000.00 over 30.
    assert_eq!(
        on_leave.map(|line| (line.quantity, line.amount)),
        Some((Some(2), 40_000))
    );
    assert_eq!(slip.gross_amount.halalas(), 600_000);
    w.db.drop_database().await;
}

/// Four months of two groups with moves, a joiner, a leaver, a day set by hand and a skipped month: every day somebody is employed is
/// counted by one payslip of his, or a payslip names it as not counted.
#[tokio::test]
async fn every_day_of_everybody_is_counted_once_or_named() {
    let w = world().await;
    let main = w.default_group().await;
    let cut = group(&w, "مجموعة ب").await;
    punches(&w, &[]).await;
    choose(&w, cut, Some(25), Some(Live)).await.unwrap();
    let joins = "UPDATE employees SET hire_date = '2027-01-27' WHERE tenant_id = $1 AND id = $2";
    sql(&w, joins, w.people[1]).await.unwrap();
    let leaves = "UPDATE employees SET end_date = '2027-03-29', status = 'INACTIVE' WHERE tenant_id = $1 AND id = $2";
    sql(&w, leaves, w.people[2]).await.unwrap();
    for who in [0, 1, 2] {
        put(&w, who, cut, "2027-01").await;
    }
    let mut runs = Vec::new();
    for month in ["2027-01", "2027-02", "2027-03", "2027-04"] {
        match month {
            // E1 leaves the group before its February is skipped.
            "2027-02" => put(&w, 0, main, month).await,
            "2027-03" => {
                by_hand(&w, cut, month, Some(day(3, 20))).await.unwrap();
            }
            "2027-04" => {
                put(&w, 0, cut, month).await;
                put(&w, 1, main, month).await;
            }
            _ => {}
        }
        for group in [main, cut] {
            let run = w.open(group, month).await;
            if (month, group) == ("2027-02", cut) {
                let input = PayrollRunSkipInput {
                    reason: "Nobody was paid here".into(),
                    wages_paid_outside: true,
                };
                month_order::skip(&w.module, &caller(&w.owner), &meta(), run, &input)
                    .await
                    .unwrap();
                continue;
            }
            // A month that is not over is calculated, not locked.
            if month == "2027-04" {
                w.calculate(run).await;
            } else {
                locked(&w, run).await;
            }
            runs.push((month, run));
        }
    }
    let me = caller(&w.hr);
    for (who, first, end) in [
        (0, day(1, 1), day(4, 25)),
        (1, day(1, 27), day(4, 30)),
        (2, day(1, 1), day(3, 29)),
    ] {
        // (times counted, times named)
        let mut seen: BTreeMap<NaiveDate, (u32, u32)> = BTreeMap::new();
        for (month, run) in &runs {
            let found = payroll::payslips::get(&w.module, &me, *run, w.people[who]).await;
            let Ok(slip) = found else { continue };
            let month = NaiveDate::parse_from_str(&format!("{month}-01"), "%Y-%m-%d").unwrap();
            let window = counted(&slip).map_or_else(
                || (month, last_of(month)),
                |window| (window.from.as_naive(), window.to.as_naive()),
            );
            for date in window.0.iter_days().take_while(|date| *date <= window.1) {
                seen.entry(date).or_default().0 += 1;
            }
            for named in not_counted(&slip) {
                let (from, to) = (named.from.as_naive(), named.to.as_naive());
                for date in from.iter_days().take_while(|date| *date <= to) {
                    seen.entry(date).or_default().1 += 1;
                }
            }
        }
        for date in first.iter_days().take_while(|date| *date <= end) {
            let (times, named) = seen.get(&date).copied().unwrap_or_default();
            assert!(
                (times, named) == (1, 0) || (times == 0 && named == 1),
                "E{} {date}: counted {times}, named {named}",
                who + 1
            );
        }
    }
    w.db.drop_database().await;
}

fn last_of(month: NaiveDate) -> NaiveDate {
    let next = if month.month() == 12 {
        NaiveDate::from_ymd_opt(month.year() + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(month.year(), month.month() + 1, 1)
    };
    next.unwrap().pred_opt().unwrap()
}
