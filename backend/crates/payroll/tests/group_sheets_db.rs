//! The attendance sheet of a pay group with a cut-off day (T-0288 S2, migration 0163) against a real PostgreSQL: who stands on which
//! sheet with which days, that every day is on exactly one, what the run says while its sheet is open, the changes a confirmed sheet
//! refuses, and a day corrected after the confirmation. 2027-02-28 is a Sunday; Friday and Saturday are free. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod group_world;

use std::collections::BTreeMap;
use std::sync::Arc;

use access::{DefaultRole, Principal};
use attendance::Attendance;
use attendance::compute::PunchDirection;
use attendance::punches::PunchInput;
use attendance::sheet::{
    self, DifferenceFilter, FactDays, ItemFilter, PeopleFilter, SheetChange, SheetConfirmInput,
    SheetDecisionCode, SheetDecisionInput, SheetDecisionsInput, SheetDifference,
    SheetDifferenceAction, SheetDifferenceCause, SheetDifferenceInput, SheetDifferenceMoveInput,
    SheetDifferenceStatus, SheetExclusionInput, SheetItemState, SheetItemType, SheetOf,
    SheetReadyInput, SheetReopenInput, SheetStatus,
};
use chrono::NaiveDate;
use group_world::windows::{
    amount, by_hand, choose, counted, day, days, not_counted, paid_from, punches, slip, span, sql,
    unpaid_leave,
};
use group_world::{
    REGISTRY, World, caller, forbidden, group, locked, member, meta, refused, world,
};
use kernel::{AppError, CivilDate, ErrorCode, PageRequest, Timestamp};
use payroll::pay_group_people::{
    self, PayGroupAttendanceReviewerInput, PayGroupPeople, STALE_VERSION,
};
use payroll::pay_groups::{PayGroupMember, PayGroupMemberInput, place};
use payroll::payslips::Payslip;
use payroll::run_attendance::{self, RunAttendanceState};
use payroll::runs::{EntryKind, RunEntryInput};
use payroll::time_locks::LockedMonths;
use payroll::windows::{GROUP_RUN_OPEN, SHEET_CONFIRMED};
use tenancy::settings::SheetAttendanceSource::ConfirmedSheet;
use uuid::Uuid;

/// The attendance module as the api wires it: it knows the pay runs.
fn time(w: &World) -> Attendance {
    let module = w.module.attendance.clone();
    module.with_payroll_locks(Arc::new(LockedMonths))
}

fn of_group(w: &World, group: Uuid) -> SheetOf {
    SheetOf {
        entity: w.entity,
        group: Some(group),
    }
}

/// Confirms the sheet; every absence on it stays one, and the work of a Friday or Saturday is not paid as overtime.
async fn confirm(w: &World, of: impl Into<SheetOf>, month: &str) -> SheetChange {
    confirm_by(w, &w.owner, of, month).await
}

async fn confirm_by(
    w: &World,
    who: &Principal,
    of: impl Into<SheetOf>,
    month: &str,
) -> SheetChange {
    let (time, owner, of) = (time(w), caller(who), of.into());
    decide_all(w, who, of, month).await;
    let read = sheet::sheet(&time, &owner, of, month).await.unwrap();
    let input = SheetConfirmInput {
        facts_key: read.facts_key.unwrap(),
        without_effect: false,
        left_out: false,
        reason: None,
    };
    sheet::confirm(&time, &owner, &meta(), of, month, &input)
        .await
        .unwrap()
}

/// What [`confirm`] decides before it confirms.
async fn decide_all(w: &World, who: &Principal, of: SheetOf, month: &str) {
    let (time, owner) = (time(w), caller(who));
    let open = ItemFilter {
        state: Some(SheetItemState::Open),
        ..ItemFilter::default()
    };
    let page = PageRequest::new(Some(200), None).unwrap();
    let items = sheet::items(&time, &owner, of, month, &open, &page)
        .await
        .unwrap()
        .items;
    let decisions: Vec<SheetDecisionInput> = items
        .iter()
        .filter(|item| item.must_decide)
        .map(|item| SheetDecisionInput {
            employee_id: item.employee.id,
            work_date: item.work_date,
            decision: match item.item_type {
                SheetItemType::Overtime => SheetDecisionCode::Refused,
                _ => SheetDecisionCode::Confirmed,
            },
            accepted_minutes: None,
            reason: Some("A synthetic reason".into()),
            facts_key: item.facts_key.clone(),
        })
        .collect();
    if !decisions.is_empty() {
        let input = SheetDecisionsInput { decisions };
        let saved = sheet::decide(&time, &owner, &meta(), of, month, &input)
            .await
            .unwrap();
        assert_eq!(saved.refused, 0, "{saved:?}");
    }
}

async fn reopen(w: &World, of: impl Into<SheetOf>, month: &str) {
    let input = SheetReopenInput {
        reason: "A synthetic reason".into(),
    };
    sheet::reopen(&time(w), &caller(&w.owner), &meta(), of, month, &input)
        .await
        .unwrap();
}

async fn placed(w: &World, who: usize, group: Uuid, month: &str) {
    places(w, who, group, month).await.unwrap();
}

async fn places(
    w: &World,
    who: usize,
    group: Uuid,
    month: &str,
) -> Result<PayGroupMember, AppError> {
    let input = PayGroupMemberInput {
        employee_id: w.people[who],
        from_month: month.to_owned(),
        expected_pay_group_id: None,
    };
    place(&w.module, &caller(&w.owner), &meta(), group, &input).await
}

/// E1, E2 and E3 by their place in the world, as the sheet names them.
async fn people_of(w: &World, of: impl Into<SheetOf>, month: &str) -> Vec<usize> {
    let page = PageRequest::new(None, None).unwrap();
    let all = PeopleFilter::default();
    let found = sheet::employees(&time(w), &caller(&w.owner), of, month, &all, &page)
        .await
        .unwrap();
    let at = |id| w.people.iter().position(|one| *one == id).unwrap();
    let mut people: Vec<usize> = found.items.iter().map(|one| at(one.employee.id)).collect();
    people.sort_unstable();
    people
}

/// The confirmed days of `who`: each once, without a gap; the month of the sheet and whether it is a group's, with the first and the
/// last day there.
async fn confirmed_days(w: &World, who: usize) -> Vec<(NaiveDate, bool, NaiveDate, NaiveDate)> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows: Vec<(NaiveDate, NaiveDate, bool)> = sqlx::query_as(
        "SELECT d.work_date, s.month, s.pay_group_id IS NOT NULL FROM time_sheets s \
         JOIN time_sheet_days d ON d.tenant_id = s.tenant_id AND d.version_id = s.current_version_id \
         WHERE s.tenant_id = $1 AND d.employee_id = $2 ORDER BY d.work_date",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.people[who])
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    for (one, next) in rows.iter().zip(rows.iter().skip(1)) {
        assert_eq!(one.0.succ_opt(), Some(next.0), "a day missing or twice");
    }
    let mut spans: BTreeMap<(NaiveDate, bool), (NaiveDate, NaiveDate)> = BTreeMap::new();
    for (date, month, group) in rows {
        let days = spans.entry((month, group)).or_insert((date, date));
        days.1 = date;
    }
    let mut found: Vec<_> = spans
        .into_iter()
        .map(|((month, group), (from, to))| (month, group, from, to))
        .collect();
    found.sort_by_key(|one| one.2);
    found
}

#[tokio::test]
async fn a_group_with_a_cut_off_day_is_paid_from_its_own_sheet() {
    let w = world().await;
    let main = w.default_group().await;
    let cut = group(&w, "مجموعة ب").await;
    w.link(w.people[0], &w.owner).await;
    punches(&w, &[(1, day(2, 24)), (1, day(2, 28)), (1, day(3, 24))]).await;
    choose(&w, main, None, Some(ConfirmedSheet)).await.unwrap();
    choose(&w, cut, Some(25), Some(ConfirmedSheet))
        .await
        .unwrap();
    placed(&w, 1, cut, "2027-02").await;

    let list = sheet::sheets(&time(&w), &caller(&w.owner), "2027-02")
        .await
        .unwrap();
    let seen: Vec<_> = list
        .items
        .iter()
        .map(|one| {
            let group = one.pay_group.as_ref().map(|group| group.id);
            (group, one.from.as_naive(), one.to.as_naive(), one.employees)
        })
        .collect();
    assert_eq!(
        seen,
        [
            (None, day(2, 1), day(2, 28), 2),
            (Some(cut), day(2, 1), day(2, 25), 1)
        ]
    );
    assert_eq!(people_of(&w, w.entity, "2027-02").await, [0, 2]);
    assert_eq!(people_of(&w, of_group(&w, cut), "2027-02").await, [1]);

    // While the sheet is open the run names it, its days and who can confirm it; the one of the legal entity is not its matter.
    let run = w.open(cut, "2027-02").await;
    w.calculate(run).await;
    let read = run_attendance::of_run(&w.module, &caller(&w.owner), run)
        .await
        .unwrap();
    assert_eq!(read.state, RunAttendanceState::Open);
    assert_eq!(read.sheets.len(), 1);
    let open = &read.sheets[0];
    assert_eq!(open.pay_group_id, Some(cut));
    assert_eq!(
        (open.from.as_naive(), open.to.as_naive()),
        (day(2, 1), day(2, 25))
    );
    assert!(open.waits_for.iter().any(|one| one.id == w.people[0]));
    let error = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert!(
        error
            .details
            .iter()
            .any(|one| one.field == "days:2027-02-01/2027-02-25"),
        "{error:?}"
    );
    confirm(&w, of_group(&w, cut), "2027-02").await;
    locked(&w, run).await;
    let february = slip(&w, run, 1).await;
    assert_eq!(days(&february), (1, 0));
    assert_eq!(counted(&february), Some(span(day(2, 1), day(2, 25))));
    let entity = sheet::sheet(&time(&w), &caller(&w.owner), w.entity, "2027-02")
        .await
        .unwrap();
    assert_eq!(entity.status, SheetStatus::Open);

    confirm(&w, of_group(&w, cut), "2027-03").await;
    let run = w.open(cut, "2027-03").await;
    locked(&w, run).await;
    let march = slip(&w, run, 1).await;
    assert_eq!(days(&march), (2, 0));
    assert_eq!(counted(&march), Some(span(day(2, 26), day(3, 25))));
    assert_eq!(
        confirmed_days(&w, 1).await,
        [
            (day(2, 1), true, day(2, 1), day(2, 25)),
            (day(3, 1), true, day(2, 26), day(3, 25))
        ]
    );
    w.db.drop_database().await;
}

/// E1 comes into the group with a cut-off day, E3 leaves it. What was confirmed stays where it was confirmed.
#[tokio::test]
async fn a_move_between_groups_leaves_every_day_on_one_sheet() {
    let w = world().await;
    let main = w.default_group().await;
    let cut = group(&w, "مجموعة ب").await;
    let absent = [
        (0, day(2, 28)),
        (0, day(3, 24)),
        (2, day(2, 26)),
        (2, day(2, 27)),
        (2, day(2, 28)),
        (2, day(3, 30)),
    ];
    punches(&w, &absent).await;
    choose(&w, main, None, Some(ConfirmedSheet)).await.unwrap();
    choose(&w, cut, Some(25), Some(ConfirmedSheet))
        .await
        .unwrap();
    placed(&w, 2, cut, "2027-02").await;
    for (of, pay) in [(of_group(&w, cut), cut), (w.entity.into(), main)] {
        confirm(&w, of, "2027-02").await;
        locked(&w, w.open(pay, "2027-02").await).await;
    }
    placed(&w, 0, cut, "2027-03").await;
    placed(&w, 2, main, "2027-03").await;
    assert_eq!(people_of(&w, w.entity, "2027-02").await, [0, 1]);
    assert_eq!(people_of(&w, of_group(&w, cut), "2027-02").await, [2]);
    assert_eq!(people_of(&w, w.entity, "2027-03").await, [1, 2]);
    assert_eq!(people_of(&w, of_group(&w, cut), "2027-03").await, [0]);
    // The days of February on the sheet of the legal entity can be marked as looked through, like those of its month.
    let input = SheetReadyInput {
        from: CivilDate::from_naive(day(2, 26)),
        to: CivilDate::from_naive(day(2, 27)),
    };
    let marked = sheet::mark_ready(
        &time(&w),
        &caller(&w.owner),
        &meta(),
        w.entity,
        "2027-03",
        &input,
    )
    .await
    .unwrap();
    assert_eq!(marked.changed, 2);

    let mut runs = Vec::new();
    for (of, pay) in [(of_group(&w, cut), cut), (w.entity.into(), main)] {
        confirm(&w, of, "2027-03").await;
        let run = w.open(pay, "2027-03").await;
        locked(&w, run).await;
        runs.push(run);
    }
    // February paid the 28th of E1 with the month; the one of E3 waited for the sheet of the legal entity in March.
    assert_eq!(days(&slip(&w, runs[0], 0).await), (1, 0));
    assert_eq!(days(&slip(&w, runs[1], 2).await), (2, 0));
    assert_eq!(
        confirmed_days(&w, 0).await,
        [
            (day(2, 1), false, day(2, 1), day(2, 28)),
            (day(3, 1), true, day(3, 1), day(3, 25))
        ]
    );
    assert_eq!(
        confirmed_days(&w, 2).await,
        [
            (day(2, 1), true, day(2, 1), day(2, 25)),
            (day(3, 1), false, day(2, 26), day(3, 31))
        ]
    );
    w.db.drop_database().await;
}

async fn left_out(w: &World, of: impl Into<SheetOf>, month: &str, who: usize) {
    let input = SheetExclusionInput {
        reason: "A synthetic reason".into(),
    };
    let (time, owner) = (time(w), caller(&w.owner));
    sheet::exclude(&time, &owner, &meta(), of, month, w.people[who], &input)
        .await
        .unwrap();
}

/// HR leaves everything that waits as it is: the days of somebody left out wait until it says so.
async fn all_ignored(w: &World) {
    for one in waiting(w).await {
        let input = SheetDifferenceInput {
            action: SheetDifferenceAction::Ignore,
            accepted_minutes: None,
            reason: Some("A synthetic reason".into()),
            facts_key: one.facts_key,
            salary_month: None,
        };
        sheet::decide_difference(&time(w), &caller(&w.owner), &meta(), one.id, &input)
            .await
            .unwrap();
    }
}

/// A confirmed sheet keeps no numbers of somebody left out. His days are on it all the same, and no second sheet pays or deducts them.
#[tokio::test]
async fn the_days_of_somebody_left_out_stand_on_no_second_sheet() {
    let w = world().await;
    let main = w.default_group().await;
    let cut = group(&w, "مجموعة ب").await;
    punches(&w, &[(0, day(2, 28)), (2, day(2, 24)), (2, day(2, 28))]).await;
    choose(&w, main, None, Some(ConfirmedSheet)).await.unwrap();
    choose(&w, cut, Some(25), Some(ConfirmedSheet))
        .await
        .unwrap();

    // Left out on the sheet of the group, then he leaves the group: only the days after the cut-off are new.
    placed(&w, 2, cut, "2027-02").await;
    left_out(&w, of_group(&w, cut), "2027-02", 2).await;
    confirm(&w, of_group(&w, cut), "2027-02").await;
    locked(&w, w.open(cut, "2027-02").await).await;
    placed(&w, 2, main, "2027-03").await;
    // Left out on the sheet of the legal entity, then he comes into the group: March is his first month there.
    left_out(&w, w.entity, "2027-02", 0).await;
    confirm(&w, w.entity, "2027-02").await;
    placed(&w, 0, cut, "2027-03").await;
    all_ignored(&w).await;
    confirm(&w, of_group(&w, cut), "2027-03").await;
    assert!(confirmed_days(&w, 2).await.is_empty());
    assert_eq!(
        confirmed_days(&w, 0).await,
        [(day(3, 1), true, day(3, 1), day(3, 25))]
    );

    // An opened sheet finds his days again: no other one has taken them.
    reopen(&w, w.entity, "2027-02").await;
    assert_eq!(people_of(&w, w.entity, "2027-02").await, [0, 1]);
    confirm(&w, w.entity, "2027-02").await;
    all_ignored(&w).await;
    confirm(&w, w.entity, "2027-03").await;
    assert_eq!(
        confirmed_days(&w, 2).await,
        [(day(3, 1), false, day(2, 26), day(3, 31))]
    );
    w.db.drop_database().await;
}

/// A run reads the sheet of its own group only. So nobody changes his group for a month whose sheet is confirmed, in neither direction:
/// what it found about him would reach no pay. Without the move the absence of both is deducted.
#[tokio::test]
async fn nobody_leaves_the_group_whose_sheet_has_his_confirmed_days() {
    let w = world().await;
    let main = w.default_group().await;
    let cut = group(&w, "مجموعة ب").await;
    let plain = group(&w, "مجموعة ج").await;
    punches(&w, &[(0, day(2, 24)), (1, day(2, 24))]).await;
    for (one, cutoff) in [(main, None), (plain, None), (cut, Some(25))] {
        choose(&w, one, cutoff, Some(ConfirmedSheet)).await.unwrap();
    }
    placed(&w, 1, cut, "2027-02").await;
    let stays = |answer| refused(answer, ErrorCode::Conflict, "from_month", SHEET_CONFIRMED);

    confirm(&w, of_group(&w, cut), "2027-02").await;
    stays(places(&w, 1, main, "2027-02").await);
    confirm(&w, w.entity, "2027-02").await;
    stays(places(&w, 0, cut, "2027-02").await);
    // Two groups on the sheet of the legal entity: his days stay where they are.
    placed(&w, 2, plain, "2027-02").await;

    for (who, pay) in [(1, cut), (0, main)] {
        let run = w.open(pay, "2027-02").await;
        locked(&w, run).await;
        assert_eq!(days(&slip(&w, run, who).await), (1, 0), "E{}", who + 1);
    }
    // The next month is free.
    placed(&w, 1, main, "2027-03").await;
    placed(&w, 0, cut, "2027-03").await;
    w.db.drop_database().await;
}

#[tokio::test]
async fn who_joins_or_leaves_after_the_cut_off_stands_on_the_next_sheet() {
    let w = world().await;
    let cut = w.default_group().await;
    punches(&w, &[]).await;
    choose(&w, cut, Some(25), Some(ConfirmedSheet))
        .await
        .unwrap();
    let joins = "UPDATE employees SET hire_date = '2027-02-27' WHERE tenant_id = $1 AND id = $2";
    sql(&w, joins, w.people[1]).await.unwrap();
    let leaves = "UPDATE employees SET end_date = '2027-03-30', status = 'INACTIVE' WHERE tenant_id = $1 AND id = $2";
    sql(&w, leaves, w.people[2]).await.unwrap();

    assert_eq!(people_of(&w, of_group(&w, cut), "2027-02").await, [0, 2]);
    assert!(people_of(&w, w.entity, "2027-02").await.is_empty());
    for month in ["2027-02", "2027-03"] {
        confirm(&w, of_group(&w, cut), month).await;
        locked(&w, w.open(cut, month).await).await;
    }
    assert_eq!(
        confirmed_days(&w, 1).await,
        [(day(3, 1), true, day(2, 27), day(3, 25))]
    );
    assert_eq!(
        confirmed_days(&w, 2).await,
        [
            (day(2, 1), true, day(2, 1), day(2, 25)),
            (day(3, 1), true, day(2, 26), day(3, 25))
        ]
    );
    // His last five days: on the sheet of April, which no run of his reads yet.
    assert_eq!(people_of(&w, of_group(&w, cut), "2027-04").await, [0, 1, 2]);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_cut_off_day_set_and_removed_between_two_months_loses_no_day() {
    let w = world().await;
    let main = w.default_group().await;
    punches(&w, &[(0, day(2, 28))]).await;
    choose(&w, main, None, Some(ConfirmedSheet)).await.unwrap();
    confirm(&w, w.entity, "2027-01").await;
    locked(&w, w.open(main, "2027-01").await).await;

    // The sheet of February is confirmed before its run: its days stay as they are.
    confirm(&w, w.entity, "2027-02").await;
    let answer = choose(&w, main, Some(25), Some(ConfirmedSheet)).await;
    refused(answer, ErrorCode::Conflict, "cutoff_day", SHEET_CONFIRMED);
    let answer = by_hand(&w, main, "2027-02", Some(day(2, 20))).await;
    refused(answer, ErrorCode::Conflict, "to", SHEET_CONFIRMED);
    reopen(&w, w.entity, "2027-02").await;
    choose(&w, main, Some(25), Some(ConfirmedSheet))
        .await
        .unwrap();
    confirm(&w, of_group(&w, main), "2027-02").await;
    let answer = choose(&w, main, None, Some(ConfirmedSheet)).await;
    refused(answer, ErrorCode::Conflict, "cutoff_day", SHEET_CONFIRMED);
    let february = w.open(main, "2027-02").await;
    let answer = choose(&w, main, None, Some(ConfirmedSheet)).await;
    refused(answer, ErrorCode::Conflict, "cutoff_day", GROUP_RUN_OPEN);
    locked(&w, february).await;

    // March begins where February ended and goes to its last day.
    choose(&w, main, None, Some(ConfirmedSheet)).await.unwrap();
    confirm(&w, of_group(&w, main), "2027-03").await;
    let march = w.open(main, "2027-03").await;
    locked(&w, march).await;
    assert_eq!(days(&slip(&w, march, 0).await), (1, 0));
    assert_eq!(
        confirmed_days(&w, 0).await,
        [
            (day(1, 1), false, day(1, 1), day(1, 31)),
            (day(2, 1), true, day(2, 1), day(2, 25)),
            (day(3, 1), true, day(2, 26), day(3, 31))
        ]
    );
    // April is a calendar month on the sheet of the legal entity again.
    assert_eq!(people_of(&w, w.entity, "2027-04").await, [0, 1, 2]);
    w.db.drop_database().await;
}

/// He was there on `date` after all.
async fn arrives(w: &World, who: usize, date: NaiveDate) {
    for (hour, direction) in [(5, PunchDirection::In), (14, PunchDirection::Out)] {
        let at = date.and_hms_opt(hour, 0, 0).unwrap().and_utc();
        let input = PunchInput {
            employee_id: w.people[who],
            punched_at: Timestamp::from_datetime(at),
            direction,
            note: None,
        };
        attendance::punches::create(&time(w), &caller(&w.owner), &meta(), &input)
            .await
            .unwrap();
    }
}

async fn waiting(w: &World) -> Vec<SheetDifference> {
    waiting_in(w, w.entity).await
}

async fn waiting_in(w: &World, legal_entity_id: Uuid) -> Vec<SheetDifference> {
    let filter = DifferenceFilter {
        legal_entity_id,
        status: SheetDifferenceStatus::Pending,
        month: None,
        added_to_month: None,
    };
    let page = PageRequest::new(None, None).unwrap();
    sheet::differences(&time(w), &caller(&w.owner), &filter, &page)
        .await
        .unwrap()
        .items
}

/// He has 6 000 until February and 9 000 from March. The sheet of March has an absence of February, which costs 200 and gives 200 back.
#[tokio::test]
async fn a_changed_day_of_the_month_before_keeps_the_price_of_its_pay() {
    let w = world().await;
    let cut = w.default_group().await;
    punches(&w, &[(0, day(2, 28)), (0, day(3, 3))]).await;
    choose(&w, cut, Some(25), Some(ConfirmedSheet))
        .await
        .unwrap();
    confirm(&w, of_group(&w, cut), "2027-02").await;
    locked(&w, w.open(cut, "2027-02").await).await;
    paid_from(&w, 0, day(3, 1), 900_000).await;
    confirm(&w, of_group(&w, cut), "2027-03").await;
    let march = w.open(cut, "2027-03").await;
    locked(&w, march).await;
    let absence = |slip: &Payslip| amount(slip, "ABSENCE");
    assert_eq!(absence(&slip(&w, march, 0).await), 20_000 + 30_000);

    arrives(&w, 0, day(2, 28)).await;
    let found = waiting(&w).await;
    assert_eq!(found.len(), 1);
    let input = SheetDifferenceInput {
        action: SheetDifferenceAction::Add,
        accepted_minutes: None,
        reason: None,
        facts_key: found[0].facts_key.clone(),
        salary_month: None,
    };
    sheet::decide_difference(&time(&w), &caller(&w.owner), &meta(), found[0].id, &input)
        .await
        .unwrap();
    let april = w.open(cut, "2027-04").await;
    w.calculate(april).await;
    let april = slip(&w, april, 0).await;
    assert_eq!(amount(&april, "ATTENDANCE_DIFFERENCE_2027_03"), 20_000);
    w.db.drop_database().await;
}

/// The cut-off is the end of the sheet: a day after it changes nothing that is confirmed.
#[tokio::test]
async fn a_day_corrected_after_the_confirmation_is_paid_with_the_next_sheet_of_the_group() {
    let w = world().await;
    let cut = w.default_group().await;
    punches(&w, &[(0, day(2, 24)), (0, day(2, 28))]).await;
    choose(&w, cut, Some(25), Some(ConfirmedSheet))
        .await
        .unwrap();
    confirm(&w, of_group(&w, cut), "2027-02").await;
    let february = w.open(cut, "2027-02").await;
    locked(&w, february).await;
    assert_eq!(days(&slip(&w, february, 0).await), (1, 0));

    arrives(&w, 0, day(2, 28)).await;
    assert_eq!(waiting(&w).await, []);
    arrives(&w, 0, day(2, 24)).await;
    let found = waiting(&w).await;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].work_date, CivilDate::from_naive(day(2, 24)));
    assert_eq!(found[0].pay_group_id, Some(cut));
    let input = SheetDifferenceInput {
        action: SheetDifferenceAction::Add,
        accepted_minutes: None,
        reason: None,
        facts_key: found[0].facts_key.clone(),
        salary_month: None,
    };
    let added =
        sheet::decide_difference(&time(&w), &caller(&w.owner), &meta(), found[0].id, &input)
            .await
            .unwrap();
    assert_eq!(added.added_to_month.as_deref(), Some("2027-03"));

    confirm(&w, of_group(&w, cut), "2027-03").await;
    let march = w.open(cut, "2027-03").await;
    locked(&w, march).await;
    let march = slip(&w, march, 0).await;
    assert_eq!(days(&march), (0, 0));
    let back = march
        .lines
        .iter()
        .find(|line| line.code == "ATTENDANCE_DIFFERENCE_2027_02");
    // One day of 6 000.00 over 30.
    assert_eq!(back.map(|line| line.amount), Some(20_000));
    w.db.drop_database().await;
}

async fn names_reviewer(
    w: &World,
    by: &Principal,
    group: Uuid,
    (who, version): (Option<&Principal>, i32),
) -> Result<PayGroupPeople, AppError> {
    let input = PayGroupAttendanceReviewerInput {
        membership_id: who.map(|one| one.membership_id),
        expected_version: version,
    };
    pay_group_people::set_attendance_reviewer(&w.module, &caller(by), &meta(), group, &input).await
}

/// S2b: one member without any right of the company reviews and confirms the sheet of his group, and nothing else.
#[tokio::test]
async fn the_named_reviewer_confirms_the_sheet_of_his_group_only() {
    let w = world().await;
    let main = w.default_group().await;
    let (cut, other) = (group(&w, "مجموعة ب").await, group(&w, "مجموعة ج").await);
    for one in [cut, other] {
        choose(&w, one, Some(25), Some(ConfirmedSheet))
            .await
            .unwrap();
    }
    choose(&w, main, None, Some(ConfirmedSheet)).await.unwrap();
    placed(&w, 1, cut, "2027-02").await;
    placed(&w, 2, other, "2027-02").await;
    let named = member(&w, DefaultRole::Employee).await;
    w.link(w.people[0], &named).await;
    let (time, him) = (time(&w), caller(&named));
    forbidden(sheet::sheets(&time, &him, "2027-02").await, "the list");
    forbidden(
        sheet::sheet(&time, &him, of_group(&w, cut), "2027-02").await,
        "a sheet",
    );

    // Whoever may not give roles names nobody; an old version and a stranger are refused.
    forbidden(
        names_reviewer(&w, &w.hr, cut, (Some(&named), 1)).await,
        "naming him",
    );
    let stranger = PayGroupAttendanceReviewerInput {
        membership_id: Some(Uuid::now_v7()),
        expected_version: 1,
    };
    let owner = caller(&w.owner);
    refused(
        pay_group_people::set_attendance_reviewer(&w.module, &owner, &meta(), cut, &stranger).await,
        ErrorCode::ValidationFailed,
        "membership_id",
        "NOT_FOUND",
    );
    let saved = names_reviewer(&w, &w.owner, cut, (Some(&named), 1))
        .await
        .unwrap();
    assert_eq!(
        (saved.version, saved.may_change_attendance_reviewer),
        (2, true)
    );
    let reviewer = saved.attendance_reviewer.unwrap();
    assert_eq!(
        (reviewer.membership_id, reviewer.active),
        (named.membership_id, true)
    );
    refused(
        names_reviewer(&w, &w.owner, cut, (None, 1)).await,
        ErrorCode::Conflict,
        "expected_version",
        STALE_VERSION,
    );

    let list = sheet::sheets(&time, &him, "2027-02").await.unwrap();
    let seen: Vec<_> = list
        .items
        .iter()
        .map(|one| (one.pay_group.as_ref().map(|group| group.id), one.employees))
        .collect();
    assert_eq!(seen, [(Some(cut), 1)]);
    for (of, what) in [
        (of_group(&w, other), "the sheet of another group"),
        (w.entity.into(), "the sheet of the legal entity"),
    ] {
        forbidden(sheet::sheet(&time, &him, of, "2027-02").await, what);
        let input = SheetConfirmInput {
            facts_key: String::new(),
            without_effect: false,
            left_out: false,
            reason: None,
        };
        forbidden(
            sheet::confirm(&time, &him, &meta(), of, "2027-02", &input).await,
            what,
        );
    }

    // The open run names him among those it waits for.
    let run = w.open(cut, "2027-02").await;
    w.calculate(run).await;
    let waits = run_attendance::of_run(&w.module, &owner, run)
        .await
        .unwrap();
    assert!(
        waits.sheets[0]
            .waits_for
            .iter()
            .any(|one| one.id == w.people[0])
    );
    confirm_by(&w, &named, of_group(&w, cut), "2027-02").await;
    locked(&w, run).await;

    // A day corrected afterwards: he reads the difference of his group and settles it.
    arrives(&w, 1, day(2, 10)).await;
    arrives(&w, 2, day(2, 10)).await;
    let filter = DifferenceFilter {
        legal_entity_id: w.entity,
        status: SheetDifferenceStatus::Pending,
        month: None,
        added_to_month: None,
    };
    let page = PageRequest::new(None, None).unwrap();
    let found = sheet::differences(&time, &him, &filter, &page)
        .await
        .unwrap();
    let his: Vec<_> = found.items.iter().map(|one| one.employee.id).collect();
    assert_eq!(his, [w.people[1]]);

    // Nobody is named any more: everything is closed to him again.
    names_reviewer(&w, &w.owner, cut, (None, 2)).await.unwrap();
    forbidden(sheet::sheets(&time, &him, "2027-02").await, "the list");
    forbidden(
        sheet::difference(&time, &him, found.items[0].id).await,
        "a difference",
    );
    w.db.drop_database().await;
}

/// S2c: the whole sheet is left out on purpose. Pay takes nothing from attendance, the run and its approver are told how much that
/// is, a day corrected later opens no difference, and opening the sheet brings everything back.
#[tokio::test]
async fn a_whole_sheet_left_out_takes_nothing_and_says_so() {
    let w = world().await;
    let cut = group(&w, "مجموعة ب").await;
    choose(&w, cut, Some(25), Some(ConfirmedSheet))
        .await
        .unwrap();
    placed(&w, 1, cut, "2027-02").await;
    placed(&w, 2, cut, "2027-02").await;
    punches(&w, &[(1, day(2, 24)), (1, day(2, 20))]).await;
    let (time, owner, of) = (time(&w), caller(&w.owner), of_group(&w, cut));
    let facts_key = sheet::sheet(&time, &owner, of, "2027-02")
        .await
        .unwrap()
        .facts_key
        .unwrap();
    let mut input = SheetConfirmInput {
        facts_key,
        without_effect: true,
        left_out: false,
        reason: Some("A synthetic reason".into()),
    };
    refused(
        sheet::confirm(&time, &owner, &meta(), of, "2027-02", &input).await,
        ErrorCode::Conflict,
        "without_effect",
        "HAS_PUNCHES",
    );
    (input.without_effect, input.left_out) = (false, true);
    let reason = input.reason.take();
    refused(
        sheet::confirm(&time, &owner, &meta(), of, "2027-02", &input).await,
        ErrorCode::ValidationFailed,
        "reason",
        "REQUIRED",
    );
    input.reason = reason;
    sheet::confirm(&time, &owner, &meta(), of, "2027-02", &input)
        .await
        .unwrap();
    let read = sheet::sheet(&time, &owner, of, "2027-02").await.unwrap();
    assert!(read.left_out && read.without_effect);

    let run = w.open(cut, "2027-02").await;
    w.calculate(run).await;
    for who in [1, 2] {
        let slip = slip(&w, run, who).await;
        assert_eq!(days(&slip), (0, 0));
        assert!(slip.warnings.iter().any(|one| one == "ATTENDANCE_LEFT_OUT"));
        assert!(
            !slip
                .warnings
                .iter()
                .any(|one| one == "NO_ATTENDANCE_RECORDED")
        );
        // Nothing on his payslip says that he was there.
        assert_eq!(slip.facts.attendance_computed_to, None);
    }
    let seen = run_attendance::of_run(&w.module, &owner, run)
        .await
        .unwrap();
    assert_eq!(seen.state, RunAttendanceState::Used);
    let left = seen.sheets[0].left_out.unwrap();
    // Two people with a punch on each of the 25 days, without the two of one of them.
    assert_eq!((left.people_with_punches, left.days_with_punches), (2, 48));
    locked(&w, run).await;
    let request = w.run(run).await.approval_request_id.unwrap();
    let engine = &w.module.attendance.approvals;
    let sent = approvals::requests::get(engine, &owner, request)
        .await
        .unwrap();
    let facts = serde_json::to_value(&sent).unwrap().to_string();
    assert!(facts.contains("attendance_left_out_days"), "{facts}");

    arrives(&w, 1, day(2, 24)).await;
    assert!(waiting(&w).await.is_empty());
    w.db.drop_database().await;
}

/// The sheet of March is confirmed first, while nothing says that February will count days of the group: it begins on the first. When
/// February was paid to the 25th, no sheet has the days from the 26th, and the run is not sent without them (q1096-4).
#[tokio::test]
async fn a_sheet_with_other_days_than_its_run_is_confirmed_again_first() {
    let w = world().await;
    let cut = w.default_group().await;
    punches(&w, &[(0, day(2, 28))]).await;
    choose(&w, cut, Some(25), Some(ConfirmedSheet))
        .await
        .unwrap();
    confirm(&w, of_group(&w, cut), "2027-03").await;
    confirm(&w, of_group(&w, cut), "2027-02").await;
    locked(&w, w.open(cut, "2027-02").await).await;
    let march = w.open(cut, "2027-03").await;
    w.calculate(march).await;
    let error = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), march)
        .await
        .unwrap_err();
    let named: Vec<(&str, &str)> = error
        .details
        .iter()
        .map(|one| (one.field.as_str(), one.code.as_str()))
        .collect();
    let changed = payroll::attendance_month::ATTENDANCE_CHANGED;
    assert_eq!(
        named,
        [("run", changed), ("days:2027-02-26/2027-03-25", changed)]
    );
    reopen(&w, of_group(&w, cut), "2027-03").await;
    confirm(&w, of_group(&w, cut), "2027-03").await;
    locked(&w, march).await;
    assert_eq!(days(&slip(&w, march, 0).await), (1, 0));
    // Without a run of March the sheet of April begins after the one of March all the same.
    let april = sheet::sheets(&time(&w), &caller(&w.owner), "2027-04")
        .await
        .unwrap();
    let begins = april
        .items
        .iter()
        .find(|one| one.pay_group.is_some())
        .unwrap();
    assert_eq!(begins.from.as_naive(), day(3, 26));
    w.db.drop_database().await;
}

/// January is confirmed and has no run, but the sheet of March differs from its run by the last day only: confirming it again is enough,
/// and nobody is told to delete the run (q1106-15). The day is changed in the stored run, because no screen changes it once a sheet is
/// confirmed.
#[tokio::test]
async fn another_last_day_alone_names_no_unpaid_month() {
    let w = world().await;
    let cut = w.default_group().await;
    punches(&w, &[]).await;
    choose(&w, cut, Some(25), Some(ConfirmedSheet))
        .await
        .unwrap();
    confirm(&w, of_group(&w, cut), "2027-03").await;
    confirm(&w, of_group(&w, cut), "2027-01").await;
    let march = w.open(cut, "2027-03").await;
    let shorter =
        "UPDATE payroll_runs SET window_to = '2027-03-20' WHERE tenant_id = $1 AND id = $2";
    sql(&w, shorter, march).await.unwrap();
    w.calculate(march).await;
    let error = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), march)
        .await
        .unwrap_err();
    let named: Vec<&str> = error.details.iter().map(|one| one.field.as_str()).collect();
    assert_eq!(named, ["run", "days:2027-03-01/2027-03-20"]);
    w.db.drop_database().await;
}

/// The first and the last day of a sheet.
async fn sheet_days(w: &World, of: SheetOf, month: &str) -> (NaiveDate, NaiveDate) {
    let read = sheet::sheet(&time(w), &caller(&w.owner), of, month)
        .await
        .unwrap();
    (read.from.as_naive(), read.to.as_naive())
}

fn span_days(first: NaiveDate, last: NaiveDate) -> Vec<NaiveDate> {
    first.iter_days().take_while(|day| *day <= last).collect()
}

/// The days somebody has to review for his settlement when `last` was his last working day (T-0290), read in April.
async fn to_review(w: &World, person: usize, last: NaiveDate) -> Vec<NaiveDate> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let found = payroll::for_settlement::unreviewed_days(
        &mut tx,
        &leave::calendar::LeaveCalendar,
        (w.people[person], last),
        "2027-04-01T09:00:00Z".parse().unwrap(),
        false,
    )
    .await
    .unwrap();
    found
        .days
        .iter()
        .map(|day| day.work_date.as_naive())
        .collect()
}

/// The group is paid here from February on. Until its run is open January can still be paid to the 25th; with it no run can count January
/// any more, so the sheet of January goes to its last day: an absence on the 28th is seen, and every day stands on one sheet. A sheet of
/// January confirmed to the 25th before that stops the run of February, which would leave the days after it on none.
#[tokio::test]
async fn the_days_before_the_first_run_of_a_group_stand_on_its_sheet() {
    let w = world().await;
    let cut = w.default_group().await;
    punches(&w, &[(0, day(1, 28))]).await;
    choose(&w, cut, Some(25), Some(ConfirmedSheet))
        .await
        .unwrap();
    let of = of_group(&w, cut);
    assert_eq!(sheet_days(&w, of, "2027-01").await, (day(1, 1), day(1, 25)));
    confirm(&w, of, "2027-02").await;
    confirm(&w, of, "2027-01").await;
    let left_over = span_days(day(1, 26), day(1, 31));
    assert_eq!(to_review(&w, 0, day(2, 10)).await, left_over);
    let run = w.open(cut, "2027-02").await;
    // The sheet of January keeps what it was confirmed with: whoever leaves now has these days on none.
    assert_eq!(to_review(&w, 0, day(2, 10)).await, left_over);
    w.calculate(run).await;
    let error = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap_err();
    let named: Vec<&str> = error.details.iter().map(|one| one.field.as_str()).collect();
    assert_eq!(
        named,
        ["run", "days:2027-02-01/2027-02-25", "unpaid_month:2027-01"]
    );

    reopen(&w, of, "2027-01").await;
    assert_eq!(sheet_days(&w, of, "2027-01").await, (day(1, 1), day(1, 31)));
    assert_eq!(
        to_review(&w, 0, day(2, 10)).await,
        span_days(day(1, 1), day(1, 31)),
        "each of them once"
    );
    confirm(&w, of, "2027-01").await;
    assert!(to_review(&w, 0, day(2, 10)).await.is_empty());
    assert_eq!(
        confirmed_days(&w, 0).await,
        [
            (day(1, 1), true, day(1, 1), day(1, 31)),
            (day(2, 1), true, day(2, 1), day(2, 25)),
        ]
    );
    locked(&w, run).await;
    assert_eq!(days(&slip(&w, run, 0).await), (0, 0), "no run takes it");
    w.db.drop_database().await;
}

/// The group has a run of January and of March and none of February, so its sheet of February goes to the 28th. E2 is in a group of
/// calendar months from March on and brings the days from 26 February there: his days on the sheet of February end on the 25th, and no
/// day of his stands twice or nowhere.
#[tokio::test]
async fn who_leaves_a_group_after_a_month_without_a_run_has_each_day_once() {
    let w = world().await;
    let cut = w.default_group().await;
    let calendar = group(&w, "مجموعة ب").await;
    punches(&w, &[]).await;
    choose(&w, cut, Some(25), Some(ConfirmedSheet))
        .await
        .unwrap();
    let of = of_group(&w, cut);
    confirm(&w, of, "2027-01").await;
    locked(&w, w.open(cut, "2027-01").await).await;
    placed(&w, 1, calendar, "2027-03").await;
    w.open(cut, "2027-03").await;
    assert_eq!(
        sheet_days(&w, of, "2027-02").await,
        (day(1, 26), day(2, 28))
    );
    for month in ["2027-02", "2027-03"] {
        confirm(&w, of, month).await;
    }
    confirm(&w, w.entity, "2027-03").await;
    assert_eq!(
        confirmed_days(&w, 0).await,
        [
            (day(1, 1), true, day(1, 1), day(1, 25)),
            (day(2, 1), true, day(1, 26), day(2, 28)),
            (day(3, 1), true, day(3, 1), day(3, 25)),
        ]
    );
    assert_eq!(
        confirmed_days(&w, 1).await,
        [
            (day(1, 1), true, day(1, 1), day(1, 25)),
            (day(2, 1), true, day(1, 26), day(2, 25)),
            (day(3, 1), false, day(2, 26), day(3, 31)),
        ]
    );
    w.db.drop_database().await;
}

/// Both groups count to the 25th. His old one never ran before March, the new one has paid February: its run of March counts him from 26
/// February, so the sheet of February of the old one, which goes to the 28th for the others, ends on the 25th for him. His absence on the
/// 28th is taken once (q1106-16).
#[tokio::test]
async fn who_leaves_a_group_that_never_ran_is_counted_by_the_new_one() {
    let w = world().await;
    let old = w.default_group().await;
    let new = group(&w, "مجموعة ب").await;
    punches(&w, &[(1, day(2, 28))]).await;
    for one in [old, new] {
        choose(&w, one, Some(25), Some(ConfirmedSheet))
            .await
            .unwrap();
    }
    placed(&w, 2, new, "2027-02").await;
    confirm(&w, of_group(&w, new), "2027-02").await;
    locked(&w, w.open(new, "2027-02").await).await;
    placed(&w, 1, new, "2027-03").await;
    w.open(old, "2027-03").await;
    confirm(&w, of_group(&w, old), "2027-02").await;
    confirm(&w, of_group(&w, new), "2027-03").await;
    let march = w.open(new, "2027-03").await;
    locked(&w, march).await;

    let slip = slip(&w, march, 1).await;
    assert_eq!(counted(&slip), Some(span(day(2, 26), day(3, 25))));
    assert_eq!(days(&slip), (1, 0));
    assert_eq!(
        confirmed_days(&w, 0).await,
        [(day(2, 1), true, day(2, 1), day(2, 28))]
    );
    assert_eq!(
        confirmed_days(&w, 1).await,
        [
            (day(2, 1), true, day(2, 1), day(2, 25)),
            (day(3, 1), true, day(2, 26), day(3, 25)),
        ]
    );
    w.db.drop_database().await;
}

/// The group gave up its cut-off day, so its March begins on 26 February. Somebody came from a group of calendar months that had no run
/// when the sheet was confirmed, so he stands on it from that day; then his old group paid all of February. His payslip of March counts
/// from the first and names no days: the run is not sent with the days of February on its sheet (q1103-6). January is confirmed and was
/// never paid; February was, so no run can be opened for January any more and the refusal does not name it (q1103-7).
#[tokio::test]
async fn who_came_from_a_calendar_month_has_no_day_in_two_runs() {
    let w = world().await;
    let main = w.default_group().await;
    let calendar = group(&w, "مجموعة ب").await;
    punches(&w, &[(1, day(2, 28))]).await;
    choose(&w, main, Some(25), Some(ConfirmedSheet))
        .await
        .unwrap();
    placed(&w, 1, calendar, "2027-02").await;
    confirm(&w, of_group(&w, main), "2027-02").await;
    locked(&w, w.open(main, "2027-02").await).await;
    confirm(&w, of_group(&w, main), "2027-01").await;
    choose(&w, main, None, Some(ConfirmedSheet)).await.unwrap();
    placed(&w, 1, main, "2027-03").await;
    confirm(&w, of_group(&w, main), "2027-03").await;
    locked(&w, w.open(calendar, "2027-02").await).await;

    let march = w.open(main, "2027-03").await;
    w.calculate(march).await;
    assert_eq!(counted(&slip(&w, march, 1).await), None);
    let error = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), march)
        .await
        .unwrap_err();
    let named: Vec<&str> = error.details.iter().map(|one| one.field.as_str()).collect();
    assert_eq!(named, ["run", "days:2027-02-26/2027-03-31"]);
    w.db.drop_database().await;
}

/// E4, hired on `hired` with 3 000.00 and recorded only now; he has no punch.
async fn recorded_late(w: &mut World, hired: NaiveDate) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let late: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, 'E4', 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', $3, $2) RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.entity)
    .bind(hired)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
         housing_allowance) VALUES ($1, $2, 'INDEFINITE', $3, 48, 300000, 0)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(late)
    .bind(hired)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    w.people.push(late);
}

/// Recorded after the sheet of his group was confirmed: no other sheet takes his days, his run says so, and the sheet is opened again to
/// count him (q1096-3).
#[tokio::test]
async fn who_is_recorded_after_the_confirmation_waits_for_the_sheet_of_his_group() {
    let mut w = world().await;
    let cut = w.default_group().await;
    punches(&w, &[]).await;
    choose(&w, cut, Some(25), Some(ConfirmedSheet))
        .await
        .unwrap();
    confirm(&w, of_group(&w, cut), "2027-02").await;
    recorded_late(&mut w, day(2, 14)).await;

    assert!(people_of(&w, w.entity, "2027-02").await.is_empty());
    let run = w.open(cut, "2027-02").await;
    w.calculate(run).await;
    let left_out = payroll::attendance_month::ATTENDANCE_LEFT_OUT;
    let said = slip(&w, run, 3).await.warnings;
    assert!(said.iter().any(|one| one == left_out), "{said:?}");
    reopen(&w, of_group(&w, cut), "2027-02").await;
    assert_eq!(
        people_of(&w, of_group(&w, cut), "2027-02").await,
        [0, 1, 2, 3]
    );
    confirm(&w, of_group(&w, cut), "2027-02").await;
    w.calculate(run).await;
    // From the 14th to the 25th without a punch: ten work days.
    let his = slip(&w, run, 3).await;
    assert!(!his.warnings.iter().any(|one| one == left_out));
    assert_eq!(days(&his), (10, 0));
    w.db.drop_database().await;
}

/// E3 leaves the group with the cut-off day; the run of each month before and after has each of his days once, and a confirmed sheet is
/// not opened while its run is sent or paid.
#[tokio::test]
async fn the_sheet_of_a_group_stays_closed_while_its_run_is_sent() {
    let w = world().await;
    let main = w.default_group().await;
    let cut = group(&w, "مجموعة ب").await;
    punches(&w, &[(2, day(2, 24)), (2, day(2, 28)), (2, day(4, 1))]).await;
    for (one, cutoff) in [(main, None), (cut, Some(25))] {
        choose(&w, one, cutoff, Some(ConfirmedSheet)).await.unwrap();
    }
    placed(&w, 2, cut, "2027-02").await;
    confirm(&w, of_group(&w, cut), "2027-02").await;
    let run = w.open(cut, "2027-02").await;
    w.calculate(run).await;
    payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    let closed = async || {
        let input = SheetReopenInput {
            reason: "A synthetic reason".into(),
        };
        let (time, owner) = (time(&w), caller(&w.owner));
        let of = of_group(&w, cut);
        let answer = sheet::reopen(&time, &owner, &meta(), of, "2027-02", &input).await;
        refused(answer, ErrorCode::Conflict, "month", "PAYROLL_SENT");
    };
    closed().await;
    group_world::approve(&w, run).await;
    payroll::runs::lock(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    closed().await;

    placed(&w, 2, main, "2027-03").await;
    confirm(&w, w.entity, "2027-03").await;
    let march = w.open(main, "2027-03").await;
    locked(&w, march).await;
    let his = slip(&w, march, 2).await;
    assert_eq!(counted(&his), Some(span(day(2, 26), day(3, 31))));
    assert_eq!(days(&slip(&w, run, 2).await), (1, 0));
    assert_eq!(days(&his), (1, 0));
    w.db.drop_database().await;
}

/// Nobody has a punch: the sheet of the group is confirmed without effect, and its run takes nothing.
#[tokio::test]
async fn the_sheet_of_a_group_is_confirmed_without_effect() {
    let w = world().await;
    let cut = w.default_group().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    leave::ensure_setup(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    choose(&w, cut, Some(25), Some(ConfirmedSheet))
        .await
        .unwrap();
    let (time, owner, of) = (time(&w), caller(&w.owner), of_group(&w, cut));
    let read = sheet::sheet(&time, &owner, of, "2027-02").await.unwrap();
    let input = SheetConfirmInput {
        facts_key: read.facts_key.unwrap(),
        without_effect: true,
        left_out: false,
        reason: Some("A synthetic reason".into()),
    };
    sheet::confirm(&time, &owner, &meta(), of, "2027-02", &input)
        .await
        .unwrap();
    let run = w.open(cut, "2027-02").await;
    locked(&w, run).await;
    for who in 0..3 {
        assert_eq!(days(&slip(&w, run, who).await), (0, 0));
    }
    // The next sheet begins after it.
    confirm(&w, of, "2027-03").await;
    assert_eq!(
        confirmed_days(&w, 0).await,
        [(day(3, 1), true, day(2, 26), day(3, 25))]
    );
    w.db.drop_database().await;
}

/// The company's approval chain reviews every sheet.
async fn by_chain(w: &World) {
    company_sets(w, tenancy::settings::SHEET_REVIEW_BY_CHAIN, true.into()).await;
}

async fn company_sets(w: &World, key: &str, value: serde_json::Value) {
    let change = tenancy::settings::SettingChange {
        key: key.into(),
        value: Some(value),
    };
    let pool = w.db.app_user();
    tenancy::settings::update_settings(pool, &caller(&w.owner), &meta(), &[change])
        .await
        .unwrap();
}

/// The chain approves the request of a sheet, and the worker applies it.
async fn chain_approves(w: &World, request: Uuid) {
    let engine = &w.module.attendance.approvals;
    let seen = approvals::requests::get(engine, &caller(&w.owner), request)
        .await
        .unwrap();
    let yes = approvals::requests::DecisionInput {
        decision: approvals::requests::Decision::Approve,
        activation: seen.request.activation,
        comment: None,
    };
    approvals::requests::decide(engine, &caller(&w.hr), &meta(), request, &yes)
        .await
        .unwrap();
    let mut registry = jobs::Registry::new();
    let job = attendance::decision::DECISION_JOB;
    let handler = sheet::ReviewDecisionHandler {
        decisions: attendance::decision::DecisionHandler {
            calendar: w.module.attendance.calendar.clone(),
        },
        payroll_locks: Arc::new(LockedMonths),
    };
    registry
        .register_job(job.clone(), handler, jobs::JobOptions::default())
        .unwrap();
    registry
        .subscribe(approvals::REQUEST_APPROVED, job, jobs::Retry::UpTo(3))
        .unwrap();
    let config = jobs::WorkerConfig::new("group-sheets");
    let worker = jobs::Worker::new(w.db.app_worker().clone(), registry, config).unwrap();
    while worker.run_once().await.unwrap() > 0 {}
}

/// The chain of the company decides the sheet of a group as it decides the one of a legal entity.
#[tokio::test]
async fn the_chain_confirms_the_sheet_of_a_group() {
    let w = world().await;
    let cut = w.default_group().await;
    punches(&w, &[(0, day(2, 24))]).await;
    choose(&w, cut, Some(25), Some(ConfirmedSheet))
        .await
        .unwrap();
    by_chain(&w).await;
    let request = confirm(&w, of_group(&w, cut), "2027-02")
        .await
        .review_request_id
        .unwrap();
    let run = w.open(cut, "2027-02").await;
    w.calculate(run).await;
    let answer = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run).await;
    let open = payroll::attendance_month::ATTENDANCE_NOT_CONFIRMED;
    refused(answer, ErrorCode::Conflict, "run", open);

    chain_approves(&w, request).await;
    locked(&w, run).await;
    assert_eq!(days(&slip(&w, run, 0).await), (1, 0));
    w.db.drop_database().await;
}

/// A group is asked for with its own legal entity by its own company, else there is no such sheet.
#[tokio::test]
async fn a_group_has_a_sheet_in_its_own_legal_entity_only() {
    let w = world().await;
    let cut = w.default_group().await;
    punches(&w, &[]).await;
    choose(&w, cut, Some(25), Some(ConfirmedSheet))
        .await
        .unwrap();
    let pools = (w.db.migrator(), w.db.app_user());
    let other = access::testing::tenant_with_roles(pools.0, pools.1, &REGISTRY).await;
    let role = access::DefaultRole::Owner;
    let stranger = access::testing::member_with_role(pools.0, pools.1, other, role).await;
    let mut entities = Vec::new();
    for tenant in [w.tenant, other] {
        let mut tx = pools.1.begin_tenant(&tenant).await.unwrap();
        let entity: Uuid = sqlx::query_scalar(
            "INSERT INTO legal_entities (tenant_id, name_ar, name_en, mhrsd_office_code, mhrsd_sequence) \
             VALUES ($1, 'منشأة', 'Synthetic Other', '1', '54321') RETURNING id",
        )
        .bind(tenant.tenant_id.as_uuid())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        entities.push(entity);
    }
    let of = |entity| SheetOf {
        entity,
        group: Some(cut),
    };
    let time = time(&w);
    for (who, of) in [
        (&w.owner, of(entities[0])),
        (&stranger, of(entities[1])),
        (&stranger, of(w.entity)),
    ] {
        let read = sheet::sheet(&time, &caller(who), of, "2027-02").await;
        assert_eq!(read.unwrap_err().code, ErrorCode::NotFound);
        let input = SheetReopenInput {
            reason: "A synthetic reason".into(),
        };
        let opened = sheet::reopen(&time, &caller(who), &meta(), of, "2027-02", &input).await;
        assert_eq!(opened.unwrap_err().code, ErrorCode::NotFound);
    }
    let own = sheet::sheet(&time, &caller(&w.owner), of(w.entity), "2027-02").await;
    assert_eq!(own.unwrap().status, SheetStatus::Open);
    w.db.drop_database().await;
}

/// S2d: the sheet is not confirmed when salaries are due. One yes pays its people without attendance; what the sheet says about them when
/// it is confirmed later is a difference of a later month, and the run is locked as it was sent.
#[tokio::test]
async fn a_run_is_sent_without_the_sheet_nobody_confirmed() {
    let w = world().await;
    let cut = w.default_group().await;
    w.link(w.people[0], &w.owner).await;
    punches(&w, &[(0, day(2, 24)), (1, day(2, 28))]).await;
    choose(&w, cut, Some(25), Some(ConfirmedSheet))
        .await
        .unwrap();
    let (hr, owner) = (caller(&w.hr), caller(&w.owner));
    let run = w.open(cut, "2027-02").await;
    w.calculate(run).await;
    assert_eq!(days(&slip(&w, run, 0).await), (1, 0), "a trial");

    let error = payroll::runs::review(&w.module, &hr, &meta(), run)
        .await
        .unwrap_err();
    let mark = error
        .details
        .iter()
        .find_map(|one| one.field.strip_prefix("unconfirmed_check:"))
        .unwrap();
    let named = |field: &str| error.details.iter().any(|one| one.field == field);
    assert!(named("unconfirmed_people:3") && named("days:2027-02-01/2027-02-25"));
    let calculate = async |mark: Option<&str>| {
        payroll::runs::calculate_run_with(&w.module, &hr, &meta(), run, mark).await
    };
    let send = async |unconfirmed: Option<&str>| {
        let accepts = payroll::runs::Accepts {
            repeats: None,
            unconfirmed,
        };
        payroll::runs::review_with(&w.module, &hr, &meta(), run, accepts).await
    };
    let not_confirmed = payroll::attendance_month::ATTENDANCE_NOT_CONFIRMED;
    let waits = |answer| refused(answer, ErrorCode::Conflict, "run", not_confirmed);
    let other = |answer| {
        refused(answer, ErrorCode::Conflict, "accept_unconfirmed", "CHANGED");
    };
    // The yes belongs to the calculation: sending alone does not give it, and a calculation without it takes it back.
    other(calculate(Some("another list")).await);
    waits(send(Some(mark)).await);
    calculate(Some(mark)).await.unwrap();
    waits(send(None).await);
    other(send(Some("another list")).await);
    calculate(None).await.unwrap();
    waits(send(Some(mark)).await);
    calculate(Some(mark)).await.unwrap();
    let his = slip(&w, run, 0).await;
    assert_eq!(days(&his), (0, 0));
    assert!(his.warnings.iter().any(|one| one == not_confirmed));
    assert_eq!(his.facts.attendance_computed_to, None);
    let sent = send(Some(mark)).await.unwrap();
    let request = sent.approval_request_id.unwrap();
    let engine = &w.module.attendance.approvals;
    let request = approvals::requests::get(engine, &owner, request)
        .await
        .unwrap();
    let facts = &request.request.facts;
    assert_eq!(facts["attendance_unconfirmed_people"], 3);
    assert_eq!(facts["attendance_unconfirmed_sheets"], 1);
    let read = run_attendance::of_run(&w.module, &owner, run)
        .await
        .unwrap();
    assert_eq!(read.state, RunAttendanceState::Open);
    assert_eq!(read.sheets[0].status, SheetStatus::Open);
    let unconfirmed = read.unconfirmed.unwrap();
    assert_eq!(unconfirmed.people, 3);
    assert_eq!(
        facts["attendance_unconfirmed_overtime_minutes"],
        unconfirmed.overtime_minutes
    );
    let yes = read.attendance_accepted.unwrap();
    assert_eq!((yes.people, yes.check.as_str()), (3, mark));

    // Confirmed between sending and the lock: the lock does not mind, and his absence waits for a later month.
    let confirmed = async || confirm(&w, of_group(&w, cut), "2027-02").await;
    confirmed().await;
    group_world::approve(&w, run).await;
    payroll::runs::lock(&w.module, &hr, &meta(), run)
        .await
        .unwrap();
    assert_eq!(days(&slip(&w, run, 0).await), (0, 0));
    let read = run_attendance::of_run(&w.module, &owner, run)
        .await
        .unwrap();
    assert_eq!(read.state, RunAttendanceState::Used);
    assert_eq!(read.unconfirmed, None);
    let found = waiting(&w).await;
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].work_date, CivilDate::from_naive(day(2, 24)));
    assert_eq!(found[0].cause, sheet::SheetDifferenceCause::PaidBefore);

    // Nothing of it was paid, so it can be opened again although the run is locked.
    reopen(&w, of_group(&w, cut), "2027-02").await;
    assert_eq!(waiting(&w).await, []);
    confirmed().await;
    // The same day once, of the new version, and the run stays as it was sent.
    let found = waiting(&w).await;
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].work_date, CivilDate::from_naive(day(2, 24)));
    assert_eq!(found[0].cause, sheet::SheetDifferenceCause::PaidBefore);
    assert_eq!(days(&slip(&w, run, 0).await), (0, 0));
    let input = SheetDifferenceInput {
        action: SheetDifferenceAction::Add,
        accepted_minutes: None,
        reason: None,
        facts_key: found[0].facts_key.clone(),
        salary_month: None,
    };
    sheet::decide_difference(&time(&w), &owner, &meta(), found[0].id, &input)
        .await
        .unwrap();
    // From here on the day is settled: the sheet does not open again, so nobody takes it a second time.
    let again = async || {
        let input = SheetReopenInput {
            reason: "A synthetic reason".into(),
        };
        let of = of_group(&w, cut);
        sheet::reopen(&time(&w), &owner, &meta(), of, "2027-02", &input).await
    };
    refused(
        again().await,
        ErrorCode::Conflict,
        "differences",
        "DIFFERENCE_SETTLED",
    );
    assert_eq!(waiting(&w).await, []);
    confirm(&w, of_group(&w, cut), "2027-03").await;
    let march = w.open(cut, "2027-03").await;
    w.calculate(march).await;
    // The sheet of March has its own days only.
    assert_eq!(days(&slip(&w, march, 0).await), (0, 0));
    assert_eq!(days(&slip(&w, march, 1).await), (1, 0));
    let read = run_attendance::of_run(&w.module, &owner, march)
        .await
        .unwrap();
    // One day of 6 000.00 over 30; taken only with his written consent, as every difference against him.
    let waits: Vec<i64> = read.waiting_differences.iter().map(|d| d.amount).collect();
    assert_eq!(waits, [-20_000]);
    w.db.drop_database().await;
}

/// Sends `run` without the sheets nobody confirmed, with the yes for exactly them.
async fn sent_without(w: &World, run: Uuid) {
    let hr = caller(&w.hr);
    w.calculate(run).await;
    let error = payroll::runs::review(&w.module, &hr, &meta(), run)
        .await
        .unwrap_err();
    let mut fields = error.details.iter().map(|one| one.field.as_str());
    let mark = fields.find_map(|field| field.strip_prefix("unconfirmed_check:"));
    let mark = Some(mark.unwrap());
    payroll::runs::calculate_run_with(&w.module, &hr, &meta(), run, mark)
        .await
        .unwrap();
    let accepts = payroll::runs::Accepts {
        repeats: None,
        unconfirmed: mark,
    };
    payroll::runs::review_with(&w.module, &hr, &meta(), run, accepts)
        .await
        .unwrap();
}

/// [`sent_without`], approved and locked.
async fn locked_without(w: &World, run: Uuid) {
    sent_without(w, run).await;
    group_world::approve(w, run).await;
    payroll::runs::lock(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
}

/// What the approver of the run that was sent last reads.
async fn told(w: &World, request: Uuid) -> serde_json::Value {
    let engine = &w.module.attendance.approvals;
    let read = approvals::requests::get(engine, &caller(&w.owner), request).await;
    read.unwrap().request.facts
}

/// The leave module tells the sheet that the leave of these days changed.
async fn leave_changed(w: &World, who: usize, from: NaiveDate, to: NaiveDate) {
    changed(w, SheetDifferenceCause::Leave, who, from, to).await;
}

/// Another module tells the sheet that something changed on these days.
async fn changed(
    w: &World,
    cause: SheetDifferenceCause,
    who: usize,
    from: NaiveDate,
    to: NaiveDate,
) {
    let days = FactDays {
        employee_id: w.people[who],
        from,
        to,
    };
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let calendar = leave::calendar::LeaveCalendar;
    sheet::fact_changed((&calendar, &LockedMonths), &mut tx, &[days], cause)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// HR takes the leave of `who` back, as `leave::cancel` writes it.
async fn taken_back(w: &World, who: usize) {
    let back = "UPDATE leave_requests SET status = 'CANCELLED', cancelled_at = clock_timestamp(), cancel_reason = 'Synthetic reason', \
         cancelled_by_membership_id = (SELECT decided.id FROM user_memberships decided WHERE decided.tenant_id = $1 ORDER BY decided.id LIMIT 1) \
         WHERE tenant_id = $1 AND employee_id = $2";
    sql(w, back, w.people[who]).await.unwrap();
}

/// (who, day) of each waiting difference, in this order.
fn of_whom(w: &World, found: &[SheetDifference]) -> Vec<(usize, NaiveDate)> {
    let at = |id| w.people.iter().position(|one| *one == id).unwrap();
    let mut days: Vec<_> = found
        .iter()
        .map(|one| (at(one.employee.id), one.work_date.as_naive()))
        .collect();
    days.sort_unstable();
    days
}

/// A month paid without its sheet took the leave it knew and nothing else. A leave approved after the lock is taken by a later month, one
/// that replaces an absence costs the day once, and one the run took already is not taken twice and comes back when it is taken back
/// (q1106-1).
#[tokio::test]
async fn a_leave_the_run_did_not_know_is_a_difference_of_its_sheet() {
    let w = world().await;
    let cut = w.default_group().await;
    let absent = [
        (0, day(2, 22)),
        (0, day(2, 23)),
        (0, day(2, 24)),
        (1, day(2, 24)),
    ];
    punches(&w, &absent).await;
    choose(&w, cut, Some(25), Some(ConfirmedSheet))
        .await
        .unwrap();
    unpaid_leave(&w, 2, day(2, 23), day(2, 23)).await;
    let run = w.open(cut, "2027-02").await;
    locked_without(&w, run).await;
    for (who, paid) in [(0, (0, 0)), (1, (0, 0)), (2, (0, 1))] {
        assert_eq!(days(&slip(&w, run, who).await), paid, "E{}", who + 1);
    }

    unpaid_leave(&w, 0, day(2, 22), day(2, 24)).await;
    confirm(&w, of_group(&w, cut), "2027-02").await;
    let (a, b) = (day(2, 22), day(2, 23));
    let c = day(2, 24);
    let found = waiting(&w).await;
    assert_eq!(of_whom(&w, &found), [(0, a), (0, b), (0, c), (1, c)]);
    let before = SheetDifferenceCause::PaidBefore;
    assert!(found.iter().all(|one| one.cause == before), "{found:?}");

    // The absence of E2 was a leave, and E3 worked on the day of his: he gets it back.
    unpaid_leave(&w, 1, c, c).await;
    leave_changed(&w, 1, c, c).await;
    taken_back(&w, 2).await;
    leave_changed(&w, 2, b, b).await;
    let found = waiting(&w).await;
    let all = [(0, a), (0, b), (0, c), (1, c), (2, b)];
    assert_eq!(of_whom(&w, &found), all);

    // The next sheet names the one whose differences wait, for a reviewer who does not see it (q1104-1).
    let (time, owner, of) = (time(&w), caller(&w.owner), of_group(&w, cut));
    let march = sheet::sheet(&time, &owner, of, "2027-03").await.unwrap();
    let input = SheetConfirmInput {
        facts_key: march.facts_key.unwrap(),
        without_effect: false,
        left_out: false,
        reason: None,
    };
    let error = sheet::confirm(&time, &owner, &meta(), of, "2027-03", &input)
        .await
        .unwrap_err();
    let named = format!("sheet:2027-02/{cut}");
    assert!(
        error.details.iter().any(|one| one.field == named),
        "{error:?}"
    );

    for one in found {
        let input = SheetDifferenceInput {
            action: SheetDifferenceAction::Add,
            accepted_minutes: None,
            reason: None,
            facts_key: one.facts_key,
            salary_month: None,
        };
        sheet::decide_difference(&time, &owner, &meta(), one.id, &input)
            .await
            .unwrap();
    }
    confirm(&w, of, "2027-03").await;
    let march = w.open(cut, "2027-03").await;
    w.calculate(march).await;
    let read = run_attendance::of_run(&w.module, &owner, march)
        .await
        .unwrap();
    let mut taken: Vec<(usize, i64)> = read
        .waiting_differences
        .iter()
        .map(|one| {
            let at = w.people.iter().position(|id| *id == one.employee.id);
            (at.unwrap(), one.amount)
        })
        .collect();
    taken.sort_unstable();
    // Three days of 6 000.00 over 30, one of 5 000.00; E3 gets one of 4 500.00 back.
    assert_eq!(taken, [(0, -60_000), (1, -16_667)]);
    let his = slip(&w, march, 2).await;
    assert_eq!(amount(&his, "ATTENDANCE_DIFFERENCE_2027_02"), 15_000);
    w.db.drop_database().await;
}

/// q1137-2: who was paid without his sheet gets no late leave from a correction of his payslip, before the sheet is confirmed and after
/// it, and HR's answer holds when the run is opened again. q1137-4: somebody left out of the sheet of his pay group opens a difference
/// like everybody.
#[tokio::test]
async fn a_late_leave_of_who_was_paid_without_the_sheet_is_taken_once() {
    let w = world().await;
    let cut = w.default_group().await;
    punches(&w, &[]).await;
    choose(&w, cut, Some(25), Some(ConfirmedSheet))
        .await
        .unwrap();
    let run = w.open(cut, "2027-02").await;
    locked_without(&w, run).await;
    let date = day(2, 24);
    unpaid_leave(&w, 0, date, date).await;
    let unchanged = async |who: usize| {
        let draft = payroll::corrections::PayslipCorrectionDraft::default();
        let owner = caller(&w.owner);
        let preview =
            payroll::corrections::preview(&w.module, &owner, run, w.people[who], &draft).await;
        let preview = preview.unwrap();
        assert!(!preview.changed, "{:?}", preview.figures.lines);
    };
    unchanged(0).await;
    confirm(&w, of_group(&w, cut), "2027-02").await;
    assert_eq!(of_whom(&w, &waiting(&w).await), [(0, date)]);
    unchanged(0).await;
    all_ignored(&w).await;
    unchanged(0).await;

    let input = payroll::reopen::PayrollRunReopenInput {
        reason: "A synthetic reason".into(),
        expected_reopen_count: 0,
        acknowledge_bank_file: false,
    };
    payroll::reopen::reopen(&w.module, &caller(&w.owner), &meta(), run, &input)
        .await
        .unwrap();
    locked(&w, run).await;
    assert_eq!(days(&slip(&w, run, 0).await), (0, 0), "HR left the day");
    assert_eq!(waiting(&w).await, []);
    unchanged(0).await;
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_late_leave_of_who_was_left_out_of_the_sheet_of_his_group_is_taken_once() {
    let w = world().await;
    let cut = w.default_group().await;
    punches(&w, &[]).await;
    choose(&w, cut, Some(25), Some(ConfirmedSheet))
        .await
        .unwrap();
    left_out(&w, of_group(&w, cut), "2027-02", 0).await;
    confirm(&w, of_group(&w, cut), "2027-02").await;
    let run = w.open(cut, "2027-02").await;
    locked(&w, run).await;
    let date = day(2, 24);
    unpaid_leave(&w, 0, date, date).await;
    leave_changed(&w, 0, date, date).await;
    // His days of rest with punches wait beside it: nothing of somebody left out was paid.
    let mut waits = of_whom(&w, &waiting(&w).await);
    waits.retain(|(_, one)| *one == date);
    assert_eq!(waits, [(0, date)]);
    let draft = payroll::corrections::PayslipCorrectionDraft::default();
    let owner = caller(&w.owner);
    let preview = payroll::corrections::preview(&w.module, &owner, run, w.people[0], &draft)
        .await
        .unwrap();
    assert!(!preview.changed, "{:?}", preview.figures.lines);
    w.db.drop_database().await;
}

/// T-0294: a sheet HR left out as a whole opens no difference, so a late leave is on the list of HR. One that is still open is not: it will
/// judge the day itself.
#[tokio::test]
async fn a_late_leave_of_a_sheet_left_out_as_a_whole_is_on_the_list_of_hr() {
    for whole in [true, false] {
        let w = world().await;
        let cut = w.default_group().await;
        punches(&w, &[]).await;
        choose(&w, cut, Some(25), Some(ConfirmedSheet))
            .await
            .unwrap();
        let (time, owner, of) = (time(&w), caller(&w.owner), of_group(&w, cut));
        let run = if whole {
            let read = sheet::sheet(&time, &owner, of, "2027-02").await.unwrap();
            let input = SheetConfirmInput {
                facts_key: read.facts_key.unwrap(),
                without_effect: false,
                left_out: true,
                reason: Some("A synthetic reason".into()),
            };
            sheet::confirm(&time, &owner, &meta(), of, "2027-02", &input)
                .await
                .unwrap();
            let run = w.open(cut, "2027-02").await;
            locked(&w, run).await;
            run
        } else {
            let run = w.open(cut, "2027-02").await;
            locked_without(&w, run).await;
            run
        };
        let date = day(2, 24);
        unpaid_leave(&w, 0, date, date).await;
        leave_changed(&w, 0, date, date).await;
        assert_eq!(waiting(&w).await, []);
        let listed = payroll::late_unpaid_leave::list(
            &w.module,
            &owner,
            &payroll::late_unpaid_leave::LateUnpaidLeaveFilter::default(),
            &kernel::PageRequest::new(None, None).unwrap(),
        )
        .await
        .unwrap();
        let rows: Vec<_> = listed
            .items
            .iter()
            .map(|row| (row.run_id, row.employee.id, row.right_days_x100))
            .collect();
        let expected = if whole {
            vec![(run, w.people[0], 100)]
        } else {
            Vec::new()
        };
        assert_eq!(rows, expected, "{whole}");
        w.db.drop_database().await;
    }
}

/// He changed his legal entity inside the month: the run of the new one pays him, and he stands on a sheet of each. Each sheet knows that it
/// was paid without, in whatever order they are confirmed, also the one whose own legal entity has no run (q1106-2).
#[tokio::test]
async fn both_sheets_of_who_moved_know_that_his_run_was_sent_without_them() {
    for old_first in [true, false] {
        let w = world().await;
        let main = w.default_group().await;
        let t = *w.tenant.tenant_id.as_uuid();
        punches(&w, &[(0, day(2, 9)), (0, day(2, 24))]).await;
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let second: Uuid = sqlx::query_scalar(
            "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة أخرى', 'Synthetic Second') RETURNING id",
        )
        .bind(t)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO employment_events (tenant_id, employee_id, event_type, effective_date, changes) \
             VALUES ($1, $2, 'TRANSFER', DATE '2027-02-16', jsonb_build_array(jsonb_build_object('field', 'legal_entity_id', \
             'before', $3::uuid, 'after', $4::uuid)))",
        )
        .bind(t)
        .bind(w.people[0])
        .bind(w.entity)
        .bind(second)
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query("UPDATE employees SET legal_entity_id = $3 WHERE tenant_id = $1 AND id = $2")
            .bind(t)
            .bind(w.people[0])
            .bind(second)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let groups = payroll::pay_groups::list(&w.module, &caller(&w.hr), Some(second))
            .await
            .unwrap();
        let other = groups.items[0].id;
        for one in [main, other] {
            choose(&w, one, None, Some(ConfirmedSheet)).await.unwrap();
        }
        let run = w.open(other, "2027-02").await;
        locked_without(&w, run).await;
        assert_eq!(days(&slip(&w, run, 0).await), (0, 0));

        let order = if old_first {
            [w.entity, second]
        } else {
            [second, w.entity]
        };
        for entity in order {
            confirm(&w, entity, "2027-02").await;
            let absent = if entity == second {
                day(2, 24)
            } else {
                day(2, 9)
            };
            let found = waiting_in(&w, entity).await;
            assert_eq!(of_whom(&w, &found), [(0, absent)], "{old_first}");
            assert_eq!(found[0].cause, SheetDifferenceCause::PaidBefore);
            // Nothing of it was taken: it opens again, and the day waits once.
            reopen(&w, entity, "2027-02").await;
            assert_eq!(waiting_in(&w, entity).await, []);
            confirm(&w, entity, "2027-02").await;
            assert_eq!(waiting_in(&w, entity).await.len(), 1);
        }
        w.db.drop_database().await;
    }
}

/// Sent without the sheet, which was then confirmed; the approver returned the run and it is sent again. Its people are still paid without
/// attendance, and the second request says so as the first did (q1106-3).
#[tokio::test]
async fn a_run_returned_after_its_sheet_was_confirmed_still_says_whom_it_pays_without() {
    let w = world().await;
    let cut = w.default_group().await;
    punches(&w, &[(0, day(2, 24))]).await;
    choose(&w, cut, Some(25), Some(ConfirmedSheet))
        .await
        .unwrap();
    let run = w.open(cut, "2027-02").await;
    sent_without(&w, run).await;
    confirm(&w, of_group(&w, cut), "2027-02").await;
    let first = w.run(run).await.approval_request_id.unwrap();
    let engine = &w.module.attendance.approvals;
    let seen = approvals::requests::get(engine, &caller(&w.owner), first)
        .await
        .unwrap();
    let back = approvals::requests::DecisionInput {
        decision: approvals::requests::Decision::Return,
        activation: seen.request.activation,
        comment: Some("A synthetic note".into()),
    };
    approvals::requests::decide(engine, &caller(&w.owner), &meta(), first, &back)
        .await
        .unwrap();
    group_world::drain(&w).await;
    w.calculate(run).await;
    assert_eq!(days(&slip(&w, run, 0).await), (0, 0));
    let sent = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    let second = sent.approval_request_id.unwrap();
    assert_ne!(first, second);
    for request in [first, second] {
        let facts = told(&w, request).await;
        assert_eq!(facts["attendance_unconfirmed_people"], 3, "{facts}");
        assert_eq!(facts["attendance_unconfirmed_sheets"], 1, "{facts}");
    }
    assert_eq!(of_whom(&w, &waiting(&w).await), [(0, day(2, 24))]);
    w.db.drop_database().await;
}

/// A day corrected while the chain reviews the sheet of a month that was paid without it: what counts is the corrected day, once (q1106-5).
/// The request names the pay group (q1105-1).
#[tokio::test]
async fn a_day_corrected_in_the_review_is_measured_against_what_was_paid() {
    let w = world().await;
    let cut = w.default_group().await;
    punches(&w, &[(0, day(2, 24)), (1, day(2, 23))]).await;
    choose(&w, cut, Some(25), Some(ConfirmedSheet))
        .await
        .unwrap();
    by_chain(&w).await;
    let run = w.open(cut, "2027-02").await;
    locked_without(&w, run).await;
    let sent = confirm(&w, of_group(&w, cut), "2027-02").await;
    let request = sent.review_request_id.unwrap();
    let facts = told(&w, request).await;
    assert!(facts["pay_group_name_ar"].is_string(), "{facts}");
    assert_eq!(facts.get("left_out"), None, "{facts}");
    // He was there after all.
    arrives(&w, 0, day(2, 24)).await;
    chain_approves(&w, request).await;
    let found = waiting(&w).await;
    assert_eq!(of_whom(&w, &found), [(1, day(2, 23))]);
    assert_eq!(found[0].cause, SheetDifferenceCause::PaidBefore);
    w.db.drop_database().await;
}

/// The chain reads that the whole sheet is left out, and how many days with a punch that is (q1105-1).
#[tokio::test]
async fn the_chain_is_told_that_a_whole_sheet_is_left_out() {
    let w = world().await;
    let cut = w.default_group().await;
    punches(&w, &[(0, day(2, 24))]).await;
    choose(&w, cut, Some(25), Some(ConfirmedSheet))
        .await
        .unwrap();
    by_chain(&w).await;
    let (time, owner, of) = (time(&w), caller(&w.owner), of_group(&w, cut));
    let read = sheet::sheet(&time, &owner, of, "2027-02").await.unwrap();
    let input = SheetConfirmInput {
        facts_key: read.facts_key.unwrap(),
        without_effect: false,
        left_out: true,
        reason: Some("A synthetic reason".into()),
    };
    let sent = sheet::confirm(&time, &owner, &meta(), of, "2027-02", &input)
        .await
        .unwrap();
    let facts = told(&w, sent.review_request_id.unwrap()).await;
    assert_eq!(facts["left_out"], true, "{facts}");
    // Three people on 25 days, without the one absence.
    assert_eq!(facts["days_with_punches"], 74, "{facts}");
    w.db.drop_database().await;
}

/// The sheets of February and March are confirmed, and February was never paid. The sheet of March begins on 26 February, days no payslip
/// of March names: the run is not sent before February is paid (q1103-1).
#[tokio::test]
async fn a_sheet_that_begins_before_every_day_of_its_run_is_not_paid() {
    let w = world().await;
    let cut = w.default_group().await;
    punches(&w, &[(0, day(2, 28))]).await;
    choose(&w, cut, Some(25), Some(ConfirmedSheet))
        .await
        .unwrap();
    for month in ["2027-02", "2027-03"] {
        confirm(&w, of_group(&w, cut), month).await;
    }
    let march = w.open(cut, "2027-03").await;
    w.calculate(march).await;
    let changed = payroll::attendance_month::ATTENDANCE_CHANGED;
    let answer = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), march).await;
    let error = answer.unwrap_err();
    let named: Vec<&str> = error.details.iter().map(|one| one.field.as_str()).collect();
    assert_eq!(
        named,
        ["run", "days:2027-03-01/2027-03-25", "unpaid_month:2027-02"]
    );
    assert!(error.details.iter().all(|one| one.code == changed));

    payroll::run_delete::delete(&w.module, &caller(&w.hr), &meta(), march)
        .await
        .unwrap();
    locked(&w, w.open(cut, "2027-02").await).await;
    let march = w.open(cut, "2027-03").await;
    locked(&w, march).await;
    let his = slip(&w, march, 0).await;
    assert_eq!(days(&his), (1, 0));
    assert_eq!(counted(&his), Some(span(day(2, 26), day(3, 25))));
    w.db.drop_database().await;
}

/// Recorded after February was locked: no run counted his first days, and the payslip of March names them (q1103-2): not those of the years
/// before the group had its first run (q1103-5).
#[tokio::test]
async fn who_is_recorded_after_the_lock_has_his_first_days_named() {
    let years = NaiveDate::from_ymd_opt(2019, 5, 1).unwrap();
    for (hired, begins) in [(day(2, 14), day(2, 14)), (years, day(2, 1))] {
        let mut w = world().await;
        let cut = w.default_group().await;
        punches(&w, &[]).await;
        choose(&w, cut, Some(25), Some(ConfirmedSheet))
            .await
            .unwrap();
        confirm(&w, of_group(&w, cut), "2027-02").await;
        locked(&w, w.open(cut, "2027-02").await).await;
        recorded_late(&mut w, hired).await;
        confirm(&w, of_group(&w, cut), "2027-03").await;
        let march = w.open(cut, "2027-03").await;
        w.calculate(march).await;
        let his = slip(&w, march, 3).await;
        let named = not_counted(&his);
        assert_eq!(named.first().map(|one| one.from.as_naive()), Some(begins));
        let first = counted(&his).map_or(day(3, 1), |days| days.from.as_naive());
        assert_eq!(
            named.last().and_then(|one| one.to.as_naive().succ_opt()),
            Some(first),
            "{named:?}"
        );
        assert!(not_counted(&slip(&w, march, 0).await).is_empty());
        w.db.drop_database().await;
    }
}

/// Of T-0280 S7 and T-0288 S1b together: he joined on 24 February and was recorded after that run was locked; the group counts from the 26th
/// to the 25th, and his pay is doubled from 16 March in a run that pays a raise from its day. February is paid by the decision alone, a day
/// of it on this sheet costs the pay of February, and the days of March before the raise keep theirs.
#[tokio::test]
async fn a_late_joiner_with_a_raise_inside_the_month_has_every_day_at_its_own_pay() {
    use payroll::calc::SalaryChangeInMonth;
    use payroll::calculation_settings::{self, CalculationSettingsInput};
    use payroll::late_joiners::{self, LateJoinerDecision, LateJoinerDecisionInput};
    let mut w = world().await;
    let cut = w.default_group().await;
    punches(&w, &[]).await;
    choose(&w, cut, Some(25), Some(ConfirmedSheet))
        .await
        .unwrap();
    confirm(&w, of_group(&w, cut), "2027-02").await;
    locked(&w, w.open(cut, "2027-02").await).await;
    recorded_late(&mut w, day(2, 24)).await;
    // Only he has punches now: every day but 28 February and 3 March.
    let others = std::mem::take(&mut w.people);
    w.people = vec![others[3]];
    punches(&w, &[(0, day(2, 28)), (0, day(3, 3))]).await;
    w.people = others;
    paid_from(&w, 3, day(3, 16), 600_000).await;
    let from_its_day = CalculationSettingsInput {
        salary_change_in_month: Some(SalaryChangeInMonth::FromItsDay),
        ..CalculationSettingsInput::default()
    };
    let hr = caller(&w.hr);
    calculation_settings::set(&w.module, &hr, &meta(), None, &from_its_day)
        .await
        .unwrap();
    confirm(&w, of_group(&w, cut), "2027-03").await;
    let march = w.open(cut, "2027-03").await;
    w.calculate(march).await;
    let owed = late_joiners::list(&w.module, &hr, march).await.unwrap();
    let [february] = &owed.items[..] else {
        panic!("{:?}", owed.items)
    };
    let decision = LateJoinerDecisionInput {
        month: "2027-02".into(),
        decision: LateJoinerDecision::Pay,
        check: february.check.clone(),
        reason: None,
    };
    let at = (march, w.people[3]);
    let decided = late_joiners::decide(&w.module, &hr, &meta(), at, &decision)
        .await
        .unwrap();
    w.calculate(march).await;

    let his = slip(&w, march, 3).await;
    assert_eq!(counted(&his), Some(span(day(2, 26), day(3, 25))));
    assert_eq!(days(&his), (2, 0));
    // Both days at 3 000.00: one of February, and one of March before the raise.
    assert_eq!(amount(&his, "ABSENCE"), 2 * 10_000);
    // Fifteen of the thirty-one days of March at the old pay.
    assert_eq!(amount(&his, "BASIC"), 600_000);
    assert_eq!(amount(&his, "SALARY_CHANGE_BASIC"), -145_161);
    let [change] = &his.facts.salary_changes[..] else {
        panic!("{:?}", his.facts.salary_changes)
    };
    assert_eq!(change.effective_from.as_naive(), day(3, 16));
    assert_eq!((change.days, change.days_without_contract), (15, 0));
    assert_eq!(
        (change.monthly_wage_before, change.monthly_wage_now),
        (300_000, 600_000)
    );
    // February as the locked run would have paid it, once.
    let paid: i64 = his
        .lines
        .iter()
        .filter(|line| {
            line.earlier_month
                .as_ref()
                .is_some_and(|of| of.month == "2027-02")
        })
        .map(|line| line.amount)
        .sum();
    assert!(paid > 0);
    assert_eq!(paid, decided.total.halalas());
    w.db.drop_database().await;
}

/// He is left out of the confirmed sheet and joined on the 10th. When his first day is corrected to an earlier one, the new days belong to
/// the same sheet: they wait there as his other days do (q1096-8).
#[tokio::test]
async fn an_earlier_first_day_of_somebody_left_out_stands_on_the_same_sheet() {
    let w = world().await;
    let main = w.default_group().await;
    punches(&w, &[(0, day(2, 3)), (0, day(2, 24))]).await;
    choose(&w, main, None, Some(ConfirmedSheet)).await.unwrap();
    let joins = "UPDATE employees SET hire_date = '2027-02-10' WHERE tenant_id = $1 AND id = $2";
    sql(&w, joins, w.people[0]).await.unwrap();
    left_out(&w, w.entity, "2027-02", 0).await;
    confirm(&w, w.entity, "2027-02").await;
    let absent = |found: &[SheetDifference]| {
        let days = of_whom(&w, found).into_iter();
        days.filter(|one| [(0, day(2, 3)), (0, day(2, 24))].contains(one))
            .collect::<Vec<_>>()
    };
    assert_eq!(absent(&waiting(&w).await), [(0, day(2, 24))]);

    let joined = "UPDATE employees SET hire_date = '2027-02-01' WHERE tenant_id = $1 AND id = $2";
    sql(&w, joined, w.people[0]).await.unwrap();
    let whole = (day(2, 1), day(2, 28));
    changed(&w, SheetDifferenceCause::Employment, 0, whole.0, whole.1).await;
    assert_eq!(
        absent(&waiting(&w).await),
        [(0, day(2, 3)), (0, day(2, 24))]
    );
    w.db.drop_database().await;
}

/// The sheet closes on the 20th and is left out as a whole. The days after it reach pay no more either, so the run counts their punches
/// too once the month is over (q1105-3).
#[tokio::test]
async fn a_whole_sheet_left_out_counts_the_punches_after_its_closing_day() {
    let w = world().await;
    let main = w.default_group().await;
    punches(&w, &[(0, day(2, 10)), (0, day(2, 24))]).await;
    choose(&w, main, None, Some(ConfirmedSheet)).await.unwrap();
    company_sets(&w, tenancy::settings::SHEET_CLOSE_DAY, "20".into()).await;
    let (time, owner) = (time(&w), caller(&w.owner));
    let read = sheet::sheet(&time, &owner, w.entity, "2027-02")
        .await
        .unwrap();
    assert_eq!(read.closes_on.as_naive(), day(2, 20));
    let input = SheetConfirmInput {
        facts_key: read.facts_key.unwrap(),
        without_effect: false,
        left_out: true,
        reason: Some("A synthetic reason".into()),
    };
    sheet::confirm(&time, &owner, &meta(), w.entity, "2027-02", &input)
        .await
        .unwrap();
    let run = w.open(main, "2027-02").await;
    w.calculate(run).await;
    let seen = run_attendance::of_run(&w.module, &owner, run)
        .await
        .unwrap();
    let left = seen.sheets[0].left_out.unwrap();
    // Three people on 28 days, without the two absences.
    assert_eq!((left.people_with_punches, left.days_with_punches), (3, 82));
    w.db.drop_database().await;
}

/// The run was sent without the sheet, and HR typed overtime for E1 and a day off for E2 into it. When the sheet then says both, the month
/// that takes the differences warns that they may be there twice (q1106-4). E3, for whom nothing was typed, has no such warning.
#[tokio::test]
async fn what_was_typed_into_a_run_without_its_sheet_may_repeat() {
    let w = world().await;
    let cut = w.default_group().await;
    punches(&w, &[(1, day(2, 24)), (2, day(2, 24))]).await;
    choose(&w, cut, Some(25), Some(ConfirmedSheet))
        .await
        .unwrap();
    let run = w.open(cut, "2027-02").await;
    for (who, kind, minutes, off) in [
        (0, EntryKind::Overtime, Some(60), None),
        (1, EntryKind::Deduction, None, Some(1)),
    ] {
        let input = RunEntryInput {
            employee_id: w.people[who],
            kind,
            code: None,
            name_ar: None,
            name_en: None,
            amount: None,
            overtime_minutes: minutes,
            days: off,
            note: Some("Synthetic note".to_owned()),
            idempotency_key: None,
            consent_on: None,
            reason: None,
            payment_way: None,
        };
        payroll::runs::add_entry(&w.module, &caller(&w.hr), &meta(), run, &input)
            .await
            .unwrap();
    }
    locked_without(&w, run).await;

    // The sheet accepts the work of Friday 5 February of E1; the rest of the overtime is refused by `confirm`.
    let (time, owner, of) = (time(&w), caller(&w.owner), of_group(&w, cut));
    let filter = ItemFilter {
        item_type: Some(SheetItemType::Overtime),
        employee_id: Some(w.people[0]),
        ..ItemFilter::default()
    };
    let page = PageRequest::new(None, None).unwrap();
    let items = sheet::items(&time, &owner, of, "2027-02", &filter, &page)
        .await
        .unwrap()
        .items;
    let friday = items
        .iter()
        .find(|item| item.work_date.as_naive() == day(2, 5))
        .unwrap();
    let input = SheetDecisionsInput {
        decisions: vec![SheetDecisionInput {
            employee_id: w.people[0],
            work_date: friday.work_date,
            decision: SheetDecisionCode::Accepted,
            accepted_minutes: Some(friday.overtime.as_ref().unwrap().offered_minutes),
            reason: None,
            facts_key: friday.facts_key.clone(),
        }],
    };
    let saved = sheet::decide(&time, &owner, &meta(), of, "2027-02", &input)
        .await
        .unwrap();
    assert_eq!(saved.refused, 0, "{saved:?}");
    confirm(&w, of, "2027-02").await;
    let found = waiting(&w).await;
    assert_eq!(
        of_whom(&w, &found),
        [(0, day(2, 5)), (1, day(2, 24)), (2, day(2, 24))]
    );
    for one in found {
        let input = SheetDifferenceInput {
            action: SheetDifferenceAction::Add,
            accepted_minutes: None,
            reason: None,
            facts_key: one.facts_key,
            salary_month: None,
        };
        sheet::decide_difference(&time, &owner, &meta(), one.id, &input)
            .await
            .unwrap();
    }
    confirm(&w, of, "2027-03").await;
    let march = w.open(cut, "2027-03").await;
    w.calculate(march).await;
    let twice = payroll::attendance_month::OVERTIME_TWICE;
    let repeats = payroll::calc::DEDUCTED_DAYS_MAY_REPEAT;
    for (who, expected) in [(0, (true, false)), (1, (false, true)), (2, (false, false))] {
        let said = slip(&w, march, who).await.warnings;
        let says = |code: &str| said.iter().any(|one| one == code);
        assert_eq!(
            (says(twice), says(repeats)),
            expected,
            "E{} {said:?}",
            who + 1
        );
    }
    w.db.drop_database().await;
}

/// For a settlement: the month that was paid without the sheet of a leaver, while the sheet is open and then while its differences wait
/// (q1106-6).
#[tokio::test]
async fn a_settlement_learns_which_sheets_a_run_was_sent_without() {
    let w = world().await;
    let cut = w.default_group().await;
    punches(&w, &[(0, day(2, 24))]).await;
    choose(&w, cut, Some(25), Some(ConfirmedSheet))
        .await
        .unwrap();
    let of = async |who: usize, last: NaiveDate| {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        payroll::unconfirmed::paid_without_sheet(&mut tx, w.people[who], last)
            .await
            .unwrap()
    };
    let sum = async || {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let sum = payroll::open_differences::sum_of_person(&mut tx, w.people[0]).await;
        sum.unwrap()
    };
    let run = w.open(cut, "2027-02").await;
    w.calculate(run).await;
    assert_eq!(of(0, day(2, 20)).await, [], "nothing is sent yet");
    sent_without(&w, run).await;
    let open = of(0, day(2, 20)).await;
    assert_eq!(open.len(), 1);
    assert_eq!((open[0].month, open[0].run_id), (day(2, 1), run));
    assert_eq!((open[0].from, open[0].to), (day(2, 1), day(2, 20)));
    assert_eq!(open[0].sheet, of_group(&w, cut));
    assert_eq!(open[0].confirmed_at, None);
    assert_eq!(of(0, day(1, 31)).await, [], "he left before");
    assert_eq!(sum().await, None, "an open sheet has no amount");

    confirm(&w, of_group(&w, cut), "2027-02").await;
    let waits = of(0, day(2, 20)).await;
    assert_eq!(waits.len(), 1);
    assert!(waits[0].confirmed_at.is_some());
    // One day of absence that the run did not take: 200.00.
    let worth = sum().await.unwrap();
    assert_eq!((worth.count, worth.without_amount), (1, 0));
    assert_eq!(
        (worth.to_pay.halalas(), worth.to_take.halalas()),
        (0, -20_000)
    );
    // The sheet says nothing about E2, and what E1 lost is settled by hand.
    assert_eq!(of(1, day(2, 20)).await, []);
    all_ignored(&w).await;
    assert_eq!(of(0, day(2, 20)).await, []);
    assert_eq!(sum().await, None);
    w.db.drop_database().await;
}

/// Giving him the sheet needs every right he gets by it: a role that gives roles and misses one of the four names nobody (q1104-3).
#[tokio::test]
async fn nobody_names_a_reviewer_with_a_right_he_does_not_have() {
    let w = world().await;
    let cut = w.default_group().await;
    let named = member(&w, DefaultRole::Employee).await;
    let t = *w.tenant.tenant_id.as_uuid();
    let rights = [
        "platform.role.assign",
        // To see the group he names somebody for.
        "payroll.run.read",
        "time.attendance.read",
        "time.sheet.review",
        "time.sheet.manage",
        "time.sheet.confirm",
    ];
    let mut namers = Vec::new();
    for (at, missing) in [None].into_iter().chain(rights.map(Some)).enumerate() {
        let code = format!("namer_{at}");
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let role: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (tenant_id, code, name_ar, name_en) VALUES ($1, $2, 'دور', 'Custom') RETURNING id",
        )
        .bind(t)
        .bind(&code)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        for right in rights.into_iter().filter(|one| Some(*one) != missing) {
            sqlx::query("INSERT INTO role_permissions (tenant_id, role_id, permission_code) VALUES ($1, $2, $3)")
                .bind(t)
                .bind(role)
                .bind(right)
                .execute(&mut *tx)
                .await
                .unwrap();
        }
        tx.commit().await.unwrap();
        let pools = (w.db.migrator(), w.db.app_user());
        let whole = [(code.as_str(), access::DataScope::All)];
        namers.push((
            missing,
            access::testing::member(pools.0, pools.1, w.tenant, &whole).await,
        ));
    }
    for (missing, namer) in namers.iter().skip(1) {
        let answer = names_reviewer(&w, namer, cut, (Some(&named), 1)).await;
        forbidden(answer, missing.unwrap());
    }
    names_reviewer(&w, &namers[0].1, cut, (Some(&named), 1))
        .await
        .unwrap();
    w.db.drop_database().await;
}

/// The reviewer stands on the sheet he reviews. He does not decide his own day and does not leave the sheet out, which would take his own
/// absence out of pay; with its numbers he confirms it. A difference of another group is unknown to him (q1104-2, q1104-3).
#[tokio::test]
async fn a_reviewer_on_his_own_sheet_leaves_his_days_to_somebody_else() {
    let w = world().await;
    let main = w.default_group().await;
    let (cut, other) = (group(&w, "مجموعة ب").await, group(&w, "مجموعة ج").await);
    punches(&w, &[(1, day(2, 24)), (2, day(2, 24))]).await;
    for (one, cutoff) in [(main, None), (cut, Some(25)), (other, Some(25))] {
        choose(&w, one, cutoff, Some(ConfirmedSheet)).await.unwrap();
    }
    placed(&w, 1, cut, "2027-02").await;
    placed(&w, 2, other, "2027-02").await;
    let named = member(&w, DefaultRole::Employee).await;
    w.link(w.people[1], &named).await;
    names_reviewer(&w, &w.owner, cut, (Some(&named), 1))
        .await
        .unwrap();
    let (time, him, of) = (time(&w), caller(&named), of_group(&w, cut));
    let own = |answer: AppError, field: &str| {
        refused::<()>(Err(answer), ErrorCode::Forbidden, field, "OWN_RECORD");
    };

    let page = PageRequest::new(Some(200), None).unwrap();
    let items = sheet::items(&time, &him, of, "2027-02", &ItemFilter::default(), &page)
        .await
        .unwrap()
        .items;
    let absence = items
        .iter()
        .find(|item| item.work_date.as_naive() == day(2, 24))
        .unwrap();
    let input = SheetDecisionsInput {
        decisions: vec![SheetDecisionInput {
            employee_id: w.people[1],
            work_date: absence.work_date,
            decision: SheetDecisionCode::Excused,
            accepted_minutes: None,
            reason: Some("A synthetic reason".into()),
            facts_key: absence.facts_key.clone(),
        }],
    };
    let answer = sheet::decide(&time, &him, &meta(), of, "2027-02", &input).await;
    own(answer.unwrap_err(), "decisions[0].employee_id");
    decide_all(&w, &w.owner, of, "2027-02").await;

    let read = sheet::sheet(&time, &him, of, "2027-02").await.unwrap();
    let mut input = SheetConfirmInput {
        facts_key: read.facts_key.unwrap(),
        without_effect: false,
        left_out: true,
        reason: Some("A synthetic reason".into()),
    };
    let answer = sheet::confirm(&time, &him, &meta(), of, "2027-02", &input).await;
    own(answer.unwrap_err(), "left_out");
    (input.without_effect, input.left_out) = (true, false);
    let answer = sheet::confirm(&time, &him, &meta(), of, "2027-02", &input).await;
    own(answer.unwrap_err(), "without_effect");
    (input.without_effect, input.reason) = (false, None);
    sheet::confirm(&time, &him, &meta(), of, "2027-02", &input)
        .await
        .unwrap();

    // His own corrected day, and one of the other group.
    confirm(&w, of_group(&w, other), "2027-02").await;
    arrives(&w, 1, day(2, 24)).await;
    arrives(&w, 2, day(2, 24)).await;
    let found = waiting(&w).await;
    assert_eq!(of_whom(&w, &found), [(1, day(2, 24)), (2, day(2, 24))]);
    for one in found {
        let input = SheetDifferenceInput {
            action: SheetDifferenceAction::Add,
            accepted_minutes: None,
            reason: None,
            facts_key: one.facts_key,
            salary_month: None,
        };
        let answer = sheet::decide_difference(&time, &him, &meta(), one.id, &input).await;
        if one.employee.id == w.people[1] {
            own(answer.unwrap_err(), "difference_id");
            continue;
        }
        assert_eq!(answer.unwrap_err().code, ErrorCode::NotFound);
        let owner = caller(&w.owner);
        sheet::decide_difference(&time, &owner, &meta(), one.id, &input)
            .await
            .unwrap();
        let input = SheetDifferenceMoveInput {
            salary_month: Some("2027-04".into()),
            settled_outside: false,
            reason: None,
            expected_month: "2027-03".into(),
        };
        let answer = sheet::move_difference(&time, &him, &meta(), one.id, &input).await;
        assert_eq!(answer.unwrap_err().code, ErrorCode::NotFound);
    }
    w.db.drop_database().await;
}

/// The run was sent with an unpaid leave and the sheet confirmed with it. The leave is taken back before the lock, so the run comes back
/// and pays the day. A leave entered for the same day after the lock is a difference: nobody has taken it (q1106-9). The same for the
/// second person, whose first difference HR left as it is before the lock (q1106-13).
#[tokio::test]
async fn what_was_paid_is_measured_at_the_lock() {
    let w = world().await;
    let cut = w.default_group().await;
    punches(&w, &[]).await;
    choose(&w, cut, Some(25), Some(ConfirmedSheet))
        .await
        .unwrap();
    let date = day(2, 24);
    for who in [0, 1] {
        unpaid_leave(&w, who, date, date).await;
    }
    let run = w.open(cut, "2027-02").await;
    sent_without(&w, run).await;
    assert_eq!(days(&slip(&w, run, 0).await), (0, 1));
    confirm(&w, of_group(&w, cut), "2027-02").await;
    assert_eq!(waiting(&w).await, []);

    for who in [0, 1] {
        taken_back(&w, who).await;
        leave_changed(&w, who, date, date).await;
    }
    let found = waiting(&w).await;
    assert_eq!(of_whom(&w, &found), [(0, date), (1, date)]);
    let his = found.iter().find(|one| one.employee.id == w.people[1]);
    let his = his.unwrap();
    let left = SheetDifferenceInput {
        action: SheetDifferenceAction::Ignore,
        accepted_minutes: None,
        reason: Some("A synthetic reason".into()),
        facts_key: his.facts_key.clone(),
        salary_month: None,
    };
    sheet::decide_difference(&time(&w), &caller(&w.owner), &meta(), his.id, &left)
        .await
        .unwrap();
    group_world::approve(&w, run).await;
    let answer = payroll::runs::lock(&w.module, &caller(&w.hr), &meta(), run).await;
    refused(answer, ErrorCode::Conflict, "run", "INPUTS_CHANGED");
    locked(&w, run).await;
    for who in [0, 1] {
        assert_eq!(days(&slip(&w, run, who).await), (0, 0));
    }
    assert_eq!(waiting(&w).await, [], "the run paid the day");

    for who in [0, 1] {
        unpaid_leave(&w, who, date, date).await;
        leave_changed(&w, who, date, date).await;
    }
    let found = waiting(&w).await;
    assert_eq!(of_whom(&w, &found), [(0, date), (1, date)]);
    let owner = caller(&w.owner);
    for one in &found {
        let input = SheetDifferenceInput {
            action: SheetDifferenceAction::Add,
            accepted_minutes: None,
            reason: None,
            facts_key: one.facts_key.clone(),
            salary_month: None,
        };
        sheet::decide_difference(&time(&w), &owner, &meta(), one.id, &input)
            .await
            .unwrap();
    }
    confirm(&w, of_group(&w, cut), "2027-03").await;
    let march = w.open(cut, "2027-03").await;
    w.calculate(march).await;
    let read = run_attendance::of_run(&w.module, &owner, march)
        .await
        .unwrap();
    // One day of 6 000.00 and one of 5 000.00 over 30.
    let mut taken: Vec<i64> = read.waiting_differences.iter().map(|d| d.amount).collect();
    taken.sort_unstable();
    assert_eq!(taken, [-20_000, -16_667]);
    w.db.drop_database().await;
}

/// He moved into the group from March and left before it began: his last days are on its sheet, and its run does not pay him. They stop
/// nobody (q1103-3).
#[tokio::test]
async fn days_of_somebody_the_run_does_not_pay_stop_no_run() {
    let w = world().await;
    let main = w.default_group().await;
    let before = group(&w, "مجموعة ب").await;
    punches(&w, &[]).await;
    for one in [main, before] {
        choose(&w, one, Some(25), Some(ConfirmedSheet))
            .await
            .unwrap();
    }
    placed(&w, 1, before, "2027-02").await;
    confirm(&w, of_group(&w, before), "2027-02").await;
    locked(&w, w.open(before, "2027-02").await).await;
    placed(&w, 1, main, "2027-03").await;
    let left = "UPDATE employees SET end_date = '2027-02-27', status = 'INACTIVE' WHERE tenant_id = $1 AND id = $2";
    sql(&w, left, w.people[1]).await.unwrap();

    confirm(&w, of_group(&w, main), "2027-03").await;
    let march = w.open(main, "2027-03").await;
    locked(&w, march).await;
    w.db.drop_database().await;
}

/// One person came from a group that ended earlier, so the run counts days of February for him. The days of everybody else before 1 March
/// are not its matter: February of this group is confirmed and was not paid (q1103-3).
#[tokio::test]
async fn the_early_days_of_one_person_do_not_open_the_run_for_the_others() {
    let w = world().await;
    let main = w.default_group().await;
    let before = group(&w, "مجموعة ب").await;
    punches(&w, &[(0, day(2, 28))]).await;
    for (one, cutoff) in [(main, 25), (before, 20)] {
        choose(&w, one, Some(cutoff), Some(ConfirmedSheet))
            .await
            .unwrap();
    }
    placed(&w, 1, before, "2027-02").await;
    confirm(&w, of_group(&w, before), "2027-02").await;
    locked(&w, w.open(before, "2027-02").await).await;
    placed(&w, 1, main, "2027-03").await;
    for month in ["2027-02", "2027-03"] {
        confirm(&w, of_group(&w, main), month).await;
    }
    let march = w.open(main, "2027-03").await;
    w.calculate(march).await;
    assert_eq!(
        counted(&slip(&w, march, 1).await),
        Some(span(day(2, 21), day(3, 25)))
    );
    let error = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), march)
        .await
        .unwrap_err();
    let named = |field: &str| error.details.iter().any(|one| one.field == field);
    assert!(named("unpaid_month:2027-02"), "{error:?}");
    w.db.drop_database().await;
}

/// The settlement of `who`, a DRAFT with nothing in it: payroll asks for its row only.
async fn settlement_row(w: &World, who: usize) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let id = sqlx::query_scalar(
        "INSERT INTO eos_settlements (tenant_id, employee_id, termination_type, last_working_day, service_days, wage_base, \
         award_amount, leave_encashment, loan_deduction, net_amount, calculation) \
         VALUES ($1, $2, 'CONTRACT_END', DATE '2027-02-28', 365, 600000, 0, 0, 0, 0, '{}') RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.people[who])
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

/// February is confirmed and locked with two days of absence of `who`, and he was there on both after all: 200.00 each.
async fn two_days_given_back(w: &World, cut: Uuid, who: usize) -> Vec<SheetDifference> {
    punches(w, &[(who, day(2, 23)), (who, day(2, 24))]).await;
    choose(w, cut, Some(25), Some(ConfirmedSheet))
        .await
        .unwrap();
    confirm(w, of_group(w, cut), "2027-02").await;
    locked(w, w.open(cut, "2027-02").await).await;
    arrives(w, who, day(2, 23)).await;
    arrives(w, who, day(2, 24)).await;
    let found = waiting(w).await;
    assert_eq!(found.len(), 2);
    found
}

fn added(facts_key: &str) -> SheetDifferenceInput {
    SheetDifferenceInput {
        action: SheetDifferenceAction::Add,
        accepted_minutes: None,
        reason: None,
        facts_key: facts_key.to_owned(),
        salary_month: None,
    }
}

/// T-0290: once he left, his settlement takes the changed days, each at the price of a run, also one that HR had added to a salary he does
/// not get. From the sending on nobody decides or moves them on their sheet; given back, they can.
#[tokio::test]
async fn the_settlement_of_a_leaver_has_his_changed_days_for_itself() {
    use payroll::settlement_differences::{self as taken, SettlementDifferenceState::Taken};
    let w = world().await;
    let cut = w.default_group().await;
    let found = two_days_given_back(&w, cut, 0).await;
    let (time, owner) = (time(&w), caller(&w.owner));
    let (first, second) = (&found[0], &found[1]);
    sheet::decide_difference(&time, &owner, &meta(), first.id, &added(&first.facts_key))
        .await
        .unwrap();
    let settlement = settlement_row(&w, 0).await;
    let whose = (settlement, w.people[0]);
    let by = w.hr.membership_id;
    let lines = async || {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        taken::lines(&mut tx, whose.1, Some(settlement))
            .await
            .unwrap()
    };
    assert_eq!(lines().await, [], "the next run still pays him");
    let left = "UPDATE employees SET end_date = '2027-02-28', status = 'INACTIVE' WHERE tenant_id = $1 AND id = $2";
    sql(&w, left, whose.1).await.unwrap();
    let seen = lines().await;
    let amounts: Vec<_> = seen
        .iter()
        .map(|line| (line.state, line.amount.unwrap().halalas()))
        .collect();
    assert_eq!(amounts, [(Taken, 20_000), (Taken, 20_000)]);
    assert_eq!(taken::sums(&seen), (40_000, 0));

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    taken::hold(&mut tx, whose.1, true).await.unwrap();
    taken::claim(&mut tx, by, whose, &seen).await.unwrap();
    tx.commit().await.unwrap();
    let again = added(&second.facts_key);
    let answer = sheet::decide_difference(&time, &owner, &meta(), second.id, &again).await;
    refused(
        answer,
        ErrorCode::Conflict,
        "difference_id",
        "IN_SETTLEMENT",
    );
    let outside = SheetDifferenceMoveInput {
        salary_month: None,
        settled_outside: true,
        reason: Some("Synthetic reason".to_owned()),
        expected_month: "2027-03".to_owned(),
    };
    let answer = sheet::move_difference(&time, &owner, &meta(), first.id, &outside).await;
    refused(
        answer,
        ErrorCode::Conflict,
        "difference_id",
        "IN_SETTLEMENT",
    );

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    taken::release(&mut tx, settlement).await.unwrap();
    tx.commit().await.unwrap();
    sheet::move_difference(&time, &owner, &meta(), first.id, &outside)
        .await
        .unwrap();
    let rest: Vec<Uuid> = lines()
        .await
        .iter()
        .map(|line| line.difference_id)
        .collect();
    assert_eq!(rest, [second.id]);
    w.db.drop_database().await;
}

/// T-0290: a run leaves out what a settlement was sent with, and has it again once the settlement gives it back.
#[tokio::test]
async fn a_run_does_not_pay_what_a_settlement_has() {
    let w = world().await;
    let cut = w.default_group().await;
    let found = two_days_given_back(&w, cut, 0).await;
    let (time, owner) = (time(&w), caller(&w.owner));
    for one in &found {
        sheet::decide_difference(&time, &owner, &meta(), one.id, &added(&one.facts_key))
            .await
            .unwrap();
    }
    let settlement = settlement_row(&w, 0).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_settlement_differences (tenant_id, settlement_id, difference_id, employee_id, choice, facts_digest, \
         chosen_by_membership_id, claimed_at) VALUES ($1, $2, $3, $4, 'TAKE', repeat('0', 64), $5, now())",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(settlement)
    .bind(found[0].id)
    .bind(w.people[0])
    .bind(w.hr.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    confirm(&w, of_group(&w, cut), "2027-03").await;
    let march = w.open(cut, "2027-03").await;
    let paid = async || {
        w.calculate(march).await;
        let slip = slip(&w, march, 0).await;
        amount(&slip, "ATTENDANCE_DIFFERENCE_2027_02")
    };
    assert_eq!(paid().await, 20_000);
    let back = "UPDATE payroll_settlement_differences SET claimed_at = NULL WHERE tenant_id = $1 AND settlement_id = $2";
    sql(&w, back, settlement).await.unwrap();
    assert_eq!(paid().await, 40_000);
    w.db.drop_database().await;
}
