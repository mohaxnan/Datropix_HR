//! T-0278 S0 step 2 against a real PostgreSQL: who added, changed and deleted the amounts entered for one person of a
//! run, when, from what to what and why, also of an amount that is gone; the optional reason of each write; who may
//! read it; what is refused once the run was sent. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use audit::{ActorKind, RequestMeta};
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use kernel::{AppError, ErrorCode, FakeClock, Money, TenantContext};
use payroll::Payroll;
use payroll::entry_history::{PayrollEntryAction, PayrollEntryEvent, PayrollEntryRecord};
use payroll::runs::{
    EntryKind, EntrySource, PayrollRunInput, RunEntriesInput, RunEntry, RunEntryInput,
    RunEntryUpdate, RunStatus,
};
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

struct World {
    db: TestDb,
    tenant: TenantContext,
    module: Payroll,
    /// HR_ADMIN with the employee record HR01.
    hr: Principal,
    /// OWNER without an employee record.
    owner: Principal,
    /// MANAGER: no payroll right.
    manager: Principal,
    /// HR_ADMIN of another company.
    stranger: Principal,
    /// E1 and E2.
    people: [Uuid; 2],
    /// January 2027, over; nobody has a punch.
    run: Uuid,
}

fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

fn meta() -> RequestMeta {
    RequestMeta::default()
}

async fn world() -> World {
    let db = TestDb::create().await;
    let (migrator, app) = (db.migrator(), db.app_user());
    let tenant = tenant_with_roles(migrator, app, &REGISTRY).await;
    let owner = member_with_role(migrator, app, tenant, DefaultRole::Owner).await;
    let hr = member_with_role(migrator, app, tenant, DefaultRole::HrAdmin).await;
    let manager = member_with_role(migrator, app, tenant, DefaultRole::Manager).await;
    let other = tenant_with_roles(migrator, app, &REGISTRY).await;
    let stranger = member_with_role(migrator, app, other, DefaultRole::HrAdmin).await;
    let t = *tenant.tenant_id.as_uuid();
    let mut tx = app.begin_tenant(&tenant).await.unwrap();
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
         VALUES ($1, 'payroll.attendance_source', 'string', '\"LIVE\"')",
    )
    .bind(t)
    .execute(&mut *tx)
    .await
    .unwrap();
    let mut people = [Uuid::nil(); 3];
    for (person, code) in people.iter_mut().zip(["E1", "E2", "HR01"]) {
        *person = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', $2, 'SAU', 'MALE', '2020-01-01', $3) RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
             housing_allowance) VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', 48, 500000, 100000)",
        )
        .bind(t)
        .bind(*person)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    people::directory::seed_user_link(&mut tx, people[2], hr.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let module = Payroll::new(
        db.app_user().clone(),
        Arc::new(FakeClock::new(
            Utc.with_ymd_and_hms(2027, 3, 11, 9, 0, 0).unwrap(),
        )),
        Arc::new(leave::calendar::LeaveCalendar),
        None,
    );
    let input = PayrollRunInput {
        legal_entity_id: entity,
        month: "2027-01".into(),
    };
    let run = payroll::runs::create(&module, &caller(&hr), &meta(), &input)
        .await
        .unwrap()
        .id;
    World {
        db,
        tenant,
        module,
        hr,
        owner,
        manager,
        stranger,
        people: [people[0], people[1]],
        run,
    }
}

fn sar(amount: i64) -> Option<Money> {
    Some(Money::from_halalas(amount * 100))
}

fn deduction(employee_id: Uuid, name: &str, amount: i64, reason: Option<&str>) -> RunEntryInput {
    RunEntryInput {
        employee_id,
        kind: EntryKind::Deduction,
        code: None,
        name_ar: Some(name.to_owned()),
        name_en: None,
        amount: sar(amount),
        overtime_minutes: None,
        days: None,
        note: None,
        idempotency_key: None,
        consent_on: None,
        reason: reason.map(str::to_owned),
    }
    payment_way: None,
        payment_way: None,
    }
}

async fn add(w: &World, by: &Principal, input: &RunEntryInput) -> Result<RunEntry, AppError> {
    let source = EntrySource::TableCell;
    payroll::runs::add_entry_from(&w.module, &caller(by), &meta(), w.run, input, source).await
}

async fn change(
    w: &World,
    by: &Principal,
    entry: &RunEntry,
    change: RunEntryUpdate,
) -> Result<RunEntry, AppError> {
    let change = RunEntryUpdate {
        expected_version: entry.version,
        ..change
    };
    payroll::runs::update_entry(&w.module, &caller(by), &meta(), w.run, entry.id, &change).await
}

async fn delete(
    w: &World,
    by: &Principal,
    entry: &RunEntry,
    reason: Option<&str>,
) -> Result<(), AppError> {
    payroll::runs::delete_entry_from(
        &w.module,
        &caller(by),
        &meta(),
        (w.run, entry.id),
        entry.version,
        reason,
        EntrySource::EntryList,
    )
    .await
}

async fn history_as(
    w: &World,
    by: &Principal,
    employee: Uuid,
) -> Result<Vec<PayrollEntryRecord>, AppError> {
    payroll::entry_history::of_person(&w.module, &caller(by), w.run, employee)
        .await
        .map(|found| {
            assert_eq!((found.run_id, found.employee_id), (w.run, employee));
            found.entries
        })
}

async fn history(w: &World, employee: Uuid) -> Vec<PayrollEntryRecord> {
    history_as(w, &w.hr, employee).await.unwrap()
}

fn who(event: &PayrollEntryEvent) -> Option<&str> {
    event.by.as_ref().map(|by| by.employee_code.as_str())
}

/// The amounts of an event before and after, in halalas.
fn amounts(event: &PayrollEntryEvent) -> (Option<i64>, Option<i64>) {
    let of = |values: &Option<payroll::entry_history::EntryValues>| {
        values.as_ref()?.amount.map(Money::halalas)
    };
    (of(&event.before), of(&event.after))
}

/// Added, changed twice and deleted, by two people: four events in order, each with its names, amounts and reason.
#[tokio::test]
async fn four_events_of_a_deleted_entry_in_order() {
    use PayrollEntryAction::{Added, Changed, Deleted};
    let w = world().await;
    let entry = add(
        &w,
        &w.hr,
        &deduction(
            w.people[0],
            "عهدة تجريبية",
            100,
            Some("  Synthetic first reason "),
        ),
    )
    .await
    .unwrap();
    let amount = RunEntryUpdate {
        amount: sar(250),
        reason: Some("Synthetic second reason".into()),
        ..RunEntryUpdate::default()
    };
    let entry = change(&w, &w.owner, &entry, amount).await.unwrap();
    // Another listed type with the amount, by a client that knows no reason.
    let kind = RunEntryUpdate {
        amount: sar(300),
        code: Some("TRAFFIC_FINE".into()),
        ..RunEntryUpdate::default()
    };
    let entry = change(&w, &w.hr, &entry, kind).await.unwrap();
    // Of somebody else: never in his history.
    add(&w, &w.hr, &deduction(w.people[1], "بند آخر", 7, None))
        .await
        .unwrap();

    // Still there: three events.
    let shown = history(&w, w.people[0]).await;
    assert_eq!(shown.len(), 1);
    assert!(!shown[0].deleted);
    let three = shown[0].events.clone();
    assert_eq!(three.len(), 3);

    delete(&w, &w.hr, &entry, Some("Synthetic last reason"))
        .await
        .unwrap();
    let shown = history(&w, w.people[0]).await;
    assert_eq!(shown.len(), 1);
    let record = &shown[0];
    assert_eq!(
        (record.entry_id, record.kind, record.deleted),
        (entry.id, EntryKind::Deduction, true)
    );
    let events = &record.events;
    assert_eq!(
        events[..3],
        three[..],
        "the deletion changes no earlier event"
    );
    let actions: Vec<_> = events.iter().map(|event| event.action).collect();
    assert_eq!(actions, [Added, Changed, Changed, Deleted]);
    assert!(events.windows(2).all(|pair| pair[0].at <= pair[1].at));
    let people: Vec<_> = events.iter().map(who).collect();
    // The owner has no employee record, so he has no name here; that he is a user is said all the same.
    assert_eq!(people, [Some("HR01"), None, Some("HR01"), Some("HR01")]);
    assert!(events.iter().all(|e| e.actor_kind == ActorKind::User));
    assert_eq!(
        events[0].by.as_ref().unwrap().full_name_en,
        "Synthetic HR01"
    );
    let money: Vec<_> = events.iter().map(amounts).collect();
    assert_eq!(
        money,
        [
            (None, Some(10_000)),
            (Some(10_000), Some(25_000)),
            (Some(25_000), Some(30_000)),
            (Some(30_000), None),
        ]
    );
    let reasons: Vec<_> = events.iter().map(|event| event.reason.as_deref()).collect();
    assert_eq!(
        reasons,
        [
            Some("Synthetic first reason"),
            Some("Synthetic second reason"),
            None,
            Some("Synthetic last reason")
        ]
    );
    let sources: Vec<_> = events.iter().map(|event| event.source).collect();
    let list = Some(EntrySource::EntryList);
    assert_eq!(sources, [Some(EntrySource::TableCell), list, list, list]);
    // What it was called at each time.
    let named = events[2].before.as_ref().unwrap();
    assert_eq!(named.name_ar.as_deref(), Some("عهدة تجريبية"));
    let listed = events[2].after.as_ref().unwrap();
    assert_eq!(
        (listed.code.as_str(), listed.name_ar.as_deref()),
        ("TRAFFIC_FINE", None)
    );
    w.db.drop_database().await;
}

/// Minutes, days and the note; one entry for several people; a repeat and a change of nothing leave no event.
#[tokio::test]
async fn every_kind_of_amount_and_the_entry_for_several_people() {
    let w = world().await;
    let minutes = RunEntryInput {
        kind: EntryKind::Overtime,
        name_ar: None,
        amount: None,
        overtime_minutes: Some(90),
        idempotency_key: Some(Uuid::now_v7()),
        ..deduction(w.people[0], "", 1, None)
    };
    let entry = add(&w, &w.hr, &minutes).await.unwrap();
    assert_eq!(add(&w, &w.hr, &minutes).await.unwrap().id, entry.id);
    let same = RunEntryUpdate {
        overtime_minutes: Some(90),
        reason: Some("Synthetic reason of nothing".into()),
        ..RunEntryUpdate::default()
    };
    change(&w, &w.hr, &entry, same).await.unwrap();
    let more = RunEntryUpdate {
        overtime_minutes: Some(120),
        ..RunEntryUpdate::default()
    };
    let entry = change(&w, &w.hr, &entry, more).await.unwrap();
    let note = RunEntryUpdate {
        note: Some("Synthetic note".into()),
        ..RunEntryUpdate::default()
    };
    change(&w, &w.hr, &entry, note).await.unwrap();
    let both = RunEntriesInput {
        employee_ids: w.people.to_vec(),
        kind: EntryKind::Addition,
        code: None,
        name_ar: None,
        name_en: None,
        amount: None,
        overtime_minutes: None,
        days: Some(2),
        note: Some("Synthetic note".into()),
        idempotency_key: None,
        reason: Some("Synthetic reason for both".into()),
        payment_way: None,
    };
    payroll::runs::add_entries(&w.module, &caller(&w.hr), &meta(), w.run, &both)
        .await
        .unwrap();

    let shown = history(&w, w.people[0]).await;
    assert_eq!(shown.len(), 2, "by the time they were added");
    let overtime: Vec<_> = shown[0]
        .events
        .iter()
        .map(|event| {
            let of = |v: &Option<payroll::entry_history::EntryValues>| {
                v.as_ref().and_then(|v| v.overtime_minutes)
            };
            (of(&event.before), of(&event.after), event.note_changed)
        })
        .collect();
    assert_eq!(
        overtime,
        [
            (None, Some(90), false),
            (Some(90), Some(120), false),
            (Some(120), Some(120), true)
        ]
    );
    for employee in w.people {
        let shown = history(&w, employee).await;
        let bulk = shown.last().unwrap();
        assert_eq!(bulk.events.len(), 1);
        assert_eq!(bulk.events[0].source, Some(EntrySource::Bulk));
        assert_eq!(
            bulk.events[0].reason.as_deref(),
            Some("Synthetic reason for both")
        );
        assert_eq!(bulk.events[0].after.as_ref().unwrap().days, Some(2));
        assert_eq!(who(&bulk.events[0]), Some("HR01"));
    }
    w.db.drop_database().await;
}

/// The right of the run's list of entries; another company finds neither the run nor the person.
#[tokio::test]
async fn only_who_reads_the_entries_reads_their_history() {
    let w = world().await;
    let entry = add(&w, &w.hr, &deduction(w.people[0], "بند", 5, None))
        .await
        .unwrap();
    delete(&w, &w.hr, &entry, None).await.unwrap();
    let error = history_as(&w, &w.manager, w.people[0]).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let listed = payroll::runs::list_entries(&w.module, &caller(&w.manager), w.run)
        .await
        .unwrap_err();
    assert_eq!(listed.code, error.code, "as the list of entries");
    let error = history_as(&w, &w.stranger, w.people[0]).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let nobody = history_as(&w, &w.hr, Uuid::now_v7()).await.unwrap_err();
    assert_eq!(nobody.code, ErrorCode::NotFound);
    assert!(history(&w, w.people[1]).await.is_empty());
    assert_eq!(
        history_as(&w, &w.owner, w.people[0]).await.unwrap().len(),
        1
    );
    w.db.drop_database().await;
}

/// 3 to 300 characters after trimming, on every write; a refused one writes nothing.
#[tokio::test]
async fn a_reason_that_is_sent_is_checked() {
    let w = world().await;
    let entry = add(&w, &w.hr, &deduction(w.people[0], "بند", 5, None))
        .await
        .unwrap();
    let long = "س".repeat(301);
    let mut errors = Vec::new();
    for wrong in ["", "  ab ", long.as_str()] {
        let new = deduction(w.people[0], "بند", 6, Some(wrong));
        errors.push(add(&w, &w.hr, &new).await.unwrap_err());
        let update = RunEntryUpdate {
            amount: sar(6),
            reason: Some(wrong.to_owned()),
            ..RunEntryUpdate::default()
        };
        errors.push(change(&w, &w.hr, &entry, update).await.unwrap_err());
        errors.push(delete(&w, &w.hr, &entry, Some(wrong)).await.unwrap_err());
    }
    for error in &errors {
        assert_eq!(error.code, ErrorCode::ValidationFailed, "{error:?}");
        let detail = &error.details[0];
        assert_eq!(
            (detail.field.as_str(), detail.code.as_str()),
            ("reason", "LENGTH")
        );
    }
    let nul = delete(&w, &w.hr, &entry, Some("a\0bc")).await.unwrap_err();
    assert_eq!(nul.details[0].code, "INVALID_VALUE");
    let shown = history(&w, w.people[0]).await;
    assert_eq!((shown.len(), shown[0].events.len()), (1, 1));
    delete(&w, &w.hr, &entry, Some(&"س".repeat(300)))
        .await
        .unwrap();
    w.db.drop_database().await;
}

/// Once the run was sent nothing is added, changed or deleted, with or without a reason; the history stays readable.
#[tokio::test]
async fn a_sent_run_keeps_its_entries_and_their_history() {
    let w = world().await;
    let entry = add(&w, &w.hr, &deduction(w.people[0], "بند", 5, None))
        .await
        .unwrap();
    let before = history(&w, w.people[0]).await;
    payroll::runs::calculate_run(&w.module, &caller(&w.hr), &meta(), w.run)
        .await
        .unwrap();
    let sent = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), w.run)
        .await
        .unwrap();
    assert_eq!(sent.status, RunStatus::Reviewed);
    let why = Some("Synthetic late reason");
    let update = RunEntryUpdate {
        amount: sar(9),
        reason: why.map(str::to_owned),
        ..RunEntryUpdate::default()
    };
    let errors = [
        add(&w, &w.hr, &deduction(w.people[0], "بند", 9, why))
            .await
            .unwrap_err(),
        change(&w, &w.hr, &entry, update).await.unwrap_err(),
        delete(&w, &w.hr, &entry, why).await.unwrap_err(),
    ];
    for error in &errors {
        assert_eq!(error.code, ErrorCode::Conflict);
        assert_eq!(error.details[0].code, "RUN_NOT_OPEN");
    }
    assert_eq!(history(&w, w.people[0]).await, before);
    // Its tenant context is the only one that reads it.
    assert_ne!(w.stranger.tenant.tenant_id, w.tenant.tenant_id);
    w.db.drop_database().await;
}
