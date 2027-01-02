//! T-0326: the list of the attendance sheets of settlements, and the job that asks for those of the drafts. Today is 2026-12-11.

use access::DataScope;
use access::testing::member;
use eos::settlement_sheet_job::{ASK_JOB, AskHandler, BATCH};
use eos::settlement_sheet_list::{self, SettlementSheetFilter, SettlementSheetPage};
use eos::settlement_sheets::{
    SettlementSheetHandOverInput, SettlementSheetKind, SettlementSheetState as State, hand_over,
};
use jobs::{JobOptions, Registry as JobRegistry, Worker, WorkerConfig};
use kernel::PageRequest;

use super::settlement_by_hand::became_employee;
use super::settlement_sheet::{ask, confirm, dismiss, need_sheet, read, role_with, run, submit};
use super::*;

async fn list(
    w: &World,
    who: &Principal,
    filter: &SettlementSheetFilter,
) -> Result<SettlementSheetPage, AppError> {
    let page = PageRequest::new(None, None).unwrap();
    settlement_sheet_list::list(&w.eos, &caller(who), filter, &page).await
}

async fn all(w: &World, who: &Principal) -> Result<Vec<Uuid>, AppError> {
    let found = list(w, who, &SettlementSheetFilter::default()).await?;
    assert_eq!(usize::try_from(found.total).unwrap(), found.items.len());
    Ok(found.items.iter().map(|one| one.settlement_id).collect())
}

/// A draft whose sheet HR asked for.
async fn asked(w: &World, code: &str) -> (Uuid, Uuid) {
    let worker = employee(w, code, "INDEFINITE").await;
    let id = settle(w, worker, TerminationType::ContractEnd).await.id;
    ask(w, id).await.unwrap();
    (worker, id)
}

/// Every state once, the one asked for last first; each filter; page by page; the sheets that are none are not there.
#[tokio::test]
async fn the_list_has_one_row_per_settlement_and_follows_its_filters() {
    let w = world().await;
    let (_, confirmed) = asked(&w, "L1").await;
    let key = read(&w, &w.owner, confirmed).await.unwrap().days_key;
    confirm(&w, &w.owner, confirmed, &key).await.unwrap();
    let (_, left) = asked(&w, "L2").await;
    dismiss(&w, &w.owner, left).await.unwrap();
    let (_, cancelled) = asked(&w, "L3").await;
    settlements::cancel(&w.eos, &caller(&w.hr), &meta(), cancelled)
        .await
        .unwrap();
    let silent = employee(&w, "L4", "INDEFINITE").await;
    settle(&w, silent, TerminationType::ContractEnd).await;
    let (_, waits) = asked(&w, "L5").await;

    let found = list(&w, &w.hr, &SettlementSheetFilter::default())
        .await
        .unwrap();
    let told: Vec<_> = found
        .items
        .iter()
        .map(|one| (one.settlement_id, one.state))
        .collect();
    assert_eq!(
        told,
        [
            (waits, State::Pending),
            (left, State::Dismissed),
            (confirmed, State::Confirmed)
        ]
    );
    let first = &found.items[0];
    assert_eq!(first.kind, SettlementSheetKind::Final);
    // No cut-off day: the sheet begins with the month.
    assert_eq!(
        (first.from, first.to),
        (day(2026, 12, 1), day(2026, 12, 10))
    );
    assert!(first.pay_group.is_some() && !first.by_system && first.decided_at.is_none());
    // HR asked, so the owner decides; he has no employee record here.
    assert!(!first.may_decide && first.waits_for.is_empty());
    let owner = list(&w, &w.owner, &SettlementSheetFilter::default())
        .await
        .unwrap();
    assert!(owner.items[0].may_decide && !owner.items[1].may_decide);
    assert!(found.items[1].decided_at.is_some());

    let group = first.pay_group.as_ref().unwrap().id;
    let by = async |filter: SettlementSheetFilter| {
        let found = list(&w, &w.hr, &filter).await.unwrap();
        found
            .items
            .iter()
            .map(|one| one.settlement_id)
            .collect::<Vec<_>>()
    };
    let none = SettlementSheetFilter::default;
    for (filter, wanted) in [
        (
            SettlementSheetFilter {
                state: vec![State::Dismissed, State::Confirmed],
                ..none()
            },
            vec![left, confirmed],
        ),
        (
            SettlementSheetFilter {
                q: Some("L2".to_owned()),
                ..none()
            },
            vec![left],
        ),
        (
            SettlementSheetFilter {
                pay_group_id: Some(group),
                legal_entity_id: Some(w.entity),
                ..none()
            },
            vec![waits, left, confirmed],
        ),
        (
            SettlementSheetFilter {
                pay_group_id: Some(Uuid::now_v7()),
                ..none()
            },
            vec![],
        ),
        (
            SettlementSheetFilter {
                last_day_from: Some(day(2026, 12, 11)),
                ..none()
            },
            vec![],
        ),
        (
            SettlementSheetFilter {
                kind: Some(SettlementSheetKind::Leave),
                ..none()
            },
            vec![],
        ),
    ] {
        assert_eq!(by(filter.clone()).await, wanted, "{filter:?}");
    }

    let mut seen = Vec::new();
    let mut cursor = None;
    loop {
        let page = PageRequest::new(Some(1), cursor).unwrap();
        let found = settlement_sheet_list::list(&w.eos, &caller(&w.hr), &none(), &page)
            .await
            .unwrap();
        assert_eq!((found.total, found.items.len()), (3, 1));
        seen.push(found.items[0].settlement_id);
        cursor = found.page.next_cursor().map(str::to_owned);
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(seen, [waits, left, confirmed]);
    let page = PageRequest::new(None, Some("12".to_owned())).unwrap();
    let error = settlement_sheet_list::list(&w.eos, &caller(&w.hr), &none(), &page)
        .await
        .unwrap_err();
    refused(
        &error,
        ErrorCode::ValidationFailed,
        "cursor",
        "INVALID_VALUE",
    );
}

/// Readers of settlements see all; who confirms attendance sees those he reaches and never his own; so does the reviewer of the pay group, who
/// may decide, and whoever one was handed to. Everybody else is refused, and another company sees nothing.
#[tokio::test]
async fn the_list_shows_each_his_own_reach() {
    let w = world().await;
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let (_, one) = asked(&w, "L10").await;
    let (himself, his) = asked(&w, "L11").await;
    role_with(&w, "synthetic_confirms", &["time.sheet.confirm"]).await;
    role_with(&w, "synthetic_reads", &["time.attendance.read"]).await;
    let with = async |role: &str| member(migrator, app, w.tenant, &[(role, DataScope::All)]).await;
    let reviewer = with("synthetic_confirms").await;
    let reader = with("synthetic_reads").await;
    let named = member_with_role(migrator, app, w.tenant, DefaultRole::Employee).await;
    let plain = member_with_role(migrator, app, w.tenant, DefaultRole::Employee).await;
    became_employee(&w, himself, &reviewer).await;

    assert_eq!(all(&w, &w.hr).await.unwrap(), [his, one]);
    assert_eq!(all(&w, &w.officer).await.unwrap(), [his, one]);
    assert_eq!(all(&w, &reviewer).await.unwrap(), [one], "not his own");
    for who in [&reader, &named, &plain] {
        assert_eq!(all(&w, who).await.unwrap_err().code, ErrorCode::Forbidden);
    }
    assert!(all(&w, &w.stranger).await.unwrap().is_empty());

    // The pay group names its reviewer: he sees and decides without any right of his own.
    let mut tx = app.begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE payroll_pay_groups SET attendance_reviewer_membership_id = $2 WHERE tenant_id = $1",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(named.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(all(&w, &named).await.unwrap(), [his, one]);
    assert_eq!(
        all(&w, &plain).await.unwrap_err().code,
        ErrorCode::Forbidden
    );
    let shown = read(&w, &named, one).await.unwrap();
    assert!(shown.may_decide);
    confirm(&w, &named, one, &shown.days_key).await.unwrap();

    // Nobody can decide the other one: the one it is handed to sees that one.
    let mut tx = app.begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE payroll_pay_groups SET attendance_reviewer_membership_id = NULL WHERE tenant_id = $1",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    access::testing::set_membership_status(app, &w.owner, "suspended").await;
    let helper = employee(&w, "L12", "INDEFINITE").await;
    became_employee(&w, helper, &reader).await;
    let input = SettlementSheetHandOverInput {
        employee_id: helper,
    };
    hand_over(&w.eos, &caller(&w.hr), &meta(), his, &input)
        .await
        .unwrap();
    let found = list(&w, &reader, &SettlementSheetFilter::default())
        .await
        .unwrap();
    assert_eq!(found.items.len(), 1);
    assert!(found.items[0].settlement_id == his && found.items[0].may_decide);
    assert_eq!(
        found.items[0]
            .waits_for
            .iter()
            .map(|one| one.employee_code.as_str())
            .collect::<Vec<_>>(),
        ["L12"]
    );
}

/// Runs what is due with the rights of the worker's own database role.
async fn work(w: &World) -> usize {
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    let mut registry = JobRegistry::new();
    let handler = AskHandler {
        module: Eos::new(w.db.app_worker().clone(), clock),
    };
    registry
        .register_job(ASK_JOB, handler, JobOptions::default())
        .unwrap();
    let config = WorkerConfig::new("settlement-sheets");
    let worker = Worker::new(w.db.app_worker().clone(), registry, config).unwrap();
    let mut done = 0;
    for _ in 0..20 {
        let now = worker.run_once().await.unwrap();
        if now == 0 {
            return done;
        }
        done += now;
    }
    panic!("the queue did not drain");
}

/// The condition is turned on: every draft gets its sheet, in more than one run; what was sent, cancelled, asked for or decided stays as it
/// is. Again it asks nobody twice, and turned off it asks nobody.
#[tokio::test]
async fn the_drafts_get_their_sheets_when_the_condition_is_turned_on() {
    let w = world().await;
    let mut drafts = Vec::new();
    for number in 0..=BATCH {
        let worker = employee(&w, &format!("J{number}"), "INDEFINITE").await;
        drafts.push(settle(&w, worker, TerminationType::ContractEnd).await.id);
    }
    let (_, left) = asked(&w, "JA").await;
    dismiss(&w, &w.owner, left).await.unwrap();
    let (_, waiting) = asked(&w, "JB").await;
    let sent = employee(&w, "JC", "INDEFINITE").await;
    let sent = settle(&w, sent, TerminationType::ContractEnd).await.id;
    submit(&w, sent).await.unwrap();
    need_sheet(&w, true, 0).await;
    assert!(work(&w).await >= 2, "one run has at most {BATCH}");
    for id in &drafts {
        let shown = read(&w, &w.hr, *id).await.unwrap();
        assert_eq!((shown.state, shown.requests.len()), (State::Pending, 1));
        assert!(shown.requests[0].by_system);
        // Whoever made the settlement does not decide its sheet; the owner was told.
        assert!(!shown.may_decide && !shown.no_reviewer);
    }
    let states = async |id| {
        let shown = read(&w, &w.hr, id).await.unwrap();
        (shown.state, shown.requests.len())
    };
    assert_eq!(states(left).await, (State::Dismissed, 1));
    assert_eq!(states(waiting).await, (State::Pending, 1));
    assert_eq!(states(sent).await, (State::NotAsked, 0));
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let (told, by_system): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM notifications WHERE kind = 'SETTLEMENT_SHEET_WAITING' AND entity_id = ANY($1) \
                   AND recipient_membership_id = $2), \
                (SELECT count(*) FROM audit_events WHERE action = 'eos.settlement.sheet_ask' AND actor_kind = 'SYSTEM' \
                   AND entity_id = ANY($1))",
    )
    .bind(&drafts)
    .bind(w.owner.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let count = i64::try_from(drafts.len()).unwrap();
    assert_eq!((told, by_system), (count, count));

    // Off and on again: nobody is asked twice.
    need_sheet(&w, false, 1).await;
    let late = employee(&w, "JD", "INDEFINITE").await;
    let late = settle(&w, late, TerminationType::ContractEnd).await.id;
    need_sheet(&w, true, 2).await;
    need_sheet(&w, false, 3).await;
    work(&w).await;
    assert_eq!(states(late).await, (State::NotAsked, 0), "it is off again");
    need_sheet(&w, true, 4).await;
    work(&w).await;
    assert_eq!(states(late).await, (State::Pending, 1));
    assert_eq!(states(drafts[0]).await, (State::Pending, 1));
    // A cancelled one is left alone as well.
    run(
        &w,
        "UPDATE eos_settlements SET status = 'CANCELLED' WHERE tenant_id = $1 AND id = $2",
        late,
    )
    .await;
}
