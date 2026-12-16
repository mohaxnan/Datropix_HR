//! T-0149 part 2a (spec ux/15) against a real PostgreSQL (TestDb): the monthly sheet as each caller
//! sees it, decisions that keep the facts they were based on, undo, people left out, the manager's
//! answer, the confirmed sheet, paging, the settings and another company's ids. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod sheet_world;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{DataScope, DefaultRole};
use attendance::compute::PunchDirection;
use attendance::corrections::CorrectionInput;
use attendance::sheet::{
    self, ItemFilter, PeopleFilter, SheetDecisionCode, SheetDecisionInput, SheetDecisionOutcome,
    SheetDecisionsInput, SheetEmployeeState, SheetExclusionInput, SheetItemGroup, SheetItemSort,
    SheetItemState, SheetItemType, SheetOpinionCode, SheetOpinionInput, SheetRefusalCode,
    SheetStatus,
};
use audit::RequestMeta;
use chrono::NaiveDate;
use kernel::{CivilDate, ErrorCode, Timestamp};
use tenancy::settings;
use uuid::Uuid;

use sheet_world::*;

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
    // He is not told whether the person is unknown or out of his reach (q410-2).
    for employee_id in [Uuid::now_v7(), w.elsewhere] {
        let stranger = SheetDecisionInput {
            employee_id,
            ..input.clone()
        };
        let error = decide(&w, &officer, vec![stranger]).await.unwrap_err();
        refused(&error, ErrorCode::Forbidden, "OUT_OF_REACH");
        let error = exclude(&w, &officer, employee_id, REASON)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden);
    }
    let error = undo(&w, &officer, Uuid::now_v7()).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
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
    settle(&w).await;
    confirm(&w, &w.owner).await.unwrap();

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
