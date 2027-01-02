//! T-0152 slice 1, the exit case against a real PostgreSQL (TestDb): notice and shortfall stored and
//! shown, one open case per employee, confirmation makes (or takes over) the settlement DRAFT with
//! the settlement type of the reason, a moved last day recalculates it, the Art. 80 objection date,
//! the company's only owner, withdrawal within 7 days, cancel after the last day, stale versions,
//! the database's own guards (state machine, version, insert-only history) and tenant isolation.
//! Synthetic data only. Today is 2026-12-11 (FakeClock).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::{NaiveDate, TimeZone, Utc};
use db::testing::TestDb;
use eos::Eos;
use eos::exit_cases::{
    ExitCancelInput, ExitCancelReason, ExitCaseEventKind, ExitCaseInput, ExitCasePatch,
    ExitCaseStatus, ExitConfirmInput, ExitTaskProgress,
};
use eos::exit_list::{
    ExitCaseCounts, ExitCaseFilter, ExitCaseGroup, ExitCaseSort, ExitCaseSource, list,
};
use eos::exit_rules::{ExitInitiatedBy, ExitLegalReason, ExitNoticeSide};
use eos::rules::TerminationType;
use eos::settlement_list::SettlementOrder;
use eos::settlements::{SettlementInput, SettlementStatus};
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, PageRequest, TenantContext};
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    leave::PERMISSIONS,
    loans::PERMISSIONS,
    custody::PERMISSIONS,
    eos::PERMISSIONS,
]);

struct World {
    db: TestDb,
    tenant: TenantContext,
    eos: Eos,
    owner: Principal,
    hr: Principal,
    officer: Principal,
    /// HR admin of another company.
    stranger: Principal,
    entity: Uuid,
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

fn day(y: i32, m: u32, d: u32) -> CivilDate {
    CivilDate::from_naive(NaiveDate::from_ymd_opt(y, m, d).unwrap())
}

async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let other = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let officer =
        member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrOfficer).await;
    let stranger =
        member_with_role(db.migrator(), db.app_user(), other, DefaultRole::HrAdmin).await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة تجريبية', 'Synthetic Co') \
         RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    // 2026-12-11 12:00 Riyadh.
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    World {
        eos: Eos::new(db.app_user().clone(), clock),
        db,
        tenant,
        owner,
        hr,
        officer,
        stranger,
        entity,
    }
}

/// An employee hired 2020-01-01 with a contract (`INDEFINITE` / `FIXED`), or none.
async fn employee(w: &World, code: &str, gender: &str, contract: Option<&str>) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let t = *w.tenant.tenant_id.as_uuid();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', $3, DATE '2020-01-01', $4) RETURNING id",
    )
    .bind(t)
    .bind(code)
    .bind(gender)
    .bind(w.entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    if let Some(kind) = contract {
        sqlx::query(
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, end_date, weekly_hours, \
             basic_salary) VALUES ($1, $2, $3, DATE '2020-01-01', \
             CASE WHEN $3 = 'FIXED' THEN DATE '2027-12-31' END, 40, 1000000)",
        )
        .bind(t)
        .bind(id)
        .bind(kind)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    id
}

fn input(
    employee_id: Uuid,
    legal_reason: ExitLegalReason,
    initiated_by: ExitInitiatedBy,
    notice_date: CivilDate,
    last_working_day: CivilDate,
) -> ExitCaseInput {
    ExitCaseInput {
        employee_id,
        initiated_by,
        legal_reason,
        notice_date,
        last_working_day,
        internal_reason: None,
        rehire_eligible: None,
        resignation_submitted_on: None,
        deferred_until: None,
        deferral_reason: None,
        objection_heard_on: None,
        consent_on: None,
        art87_case: None,
        art87_date: None,
        notice_days: None,
        takeover_employee_id: None,
        access_ends: None,
    }
}

fn codes(error: &AppError) -> Vec<(String, String)> {
    error
        .details
        .iter()
        .map(|d| (d.field.clone(), d.code.clone()))
        .collect()
}

fn one(field: &str, code: &str) -> Vec<(String, String)> {
    vec![(field.to_owned(), code.to_owned())]
}

async fn settlement_row(w: &World, id: Uuid) -> (String, String, NaiveDate, Option<Uuid>) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query_as(
        "SELECT status, termination_type, last_working_day, exit_case_id FROM eos_settlements WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .unwrap()
}

async fn sqlstate_of(w: &World, sql: &'static str, id: Uuid) -> Option<String> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    match sqlx::query(sql).bind(id).execute(&mut *tx).await {
        Ok(_) => None,
        Err(sqlx::Error::Database(error)) => error.code().map(|c| c.into_owned()),
        Err(other) => panic!("unexpected error {other}"),
    }
}

/// A resignation from start to confirmation: the notice figures, the resignation dates, one open
/// case, confirmation makes the settlement DRAFT (RESIGNATION, tied to the case), a moved last day
/// recalculates it, a stale version is refused; the history keeps every step without free texts.
#[tokio::test]
async fn a_resignation_runs_from_notice_to_its_settlement_draft() {
    let w = world().await;
    let hr = caller(&w.hr);
    let senior = employee(&w, "EX01", "MALE", Some("INDEFINITE")).await;
    let mut resign = input(
        senior,
        ExitLegalReason::Resignation,
        ExitInitiatedBy::Employee,
        day(2026, 12, 1),
        day(2026, 12, 20),
    );
    resign.resignation_submitted_on = Some(day(2026, 12, 1));
    resign.internal_reason = Some("Synthetic internal reason".into());
    let case = eos::exit_cases::create(&w.eos, &hr, &meta(), &resign)
        .await
        .unwrap();
    assert_eq!(case.status, ExitCaseStatus::Draft);
    assert_eq!(case.version, 1);
    assert_eq!(case.settlement_type, TerminationType::Resignation);
    // R1 + R2: 30 days owed by the employee; 1 to 20 December is 19 days of notice (the day it is
    // given is not counted), 11 short.
    assert_eq!(
        (
            case.notice_required_days,
            case.notice_given_days,
            case.notice_shortfall_days
        ),
        (30, 19, 11)
    );
    assert_eq!(case.notice_owed_by, Some(ExitNoticeSide::Employee));
    assert!(
        case.warnings
            .contains(&"NOTICE_OWED_BY_EMPLOYEE".to_owned())
    );
    // R6: the worker ended it: two weeks after the last day. R7: accepted on day 30.
    assert_eq!(case.due_by, day(2027, 1, 3));
    assert_eq!(case.deemed_accepted_on, Some(day(2026, 12, 31)));
    assert_eq!(case.withdrawal_open_until, Some(day(2026, 12, 8)));
    assert_eq!(
        case.internal_reason.as_deref(),
        Some("Synthetic internal reason")
    );
    assert_eq!(case.events.len(), 1);
    assert_eq!(case.events[0].kind, ExitCaseEventKind::Created);
    assert!(
        !case.events[0]
            .changes
            .to_string()
            .contains("Synthetic internal reason")
    );

    // One open case per employee.
    let error = eos::exit_cases::create(&w.eos, &hr, &meta(), &resign)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(codes(&error), one("employee_id", "OPEN_CASE"));

    // The list hides the internal reason; the profile finds the open case.
    let page = list(
        &w.eos,
        &hr,
        &ExitCaseFilter {
            status: Some(ExitCaseStatus::Draft),
            ..ExitCaseFilter::default()
        },
        &PageRequest::new(None, None).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].internal_reason, None);
    assert!(page.items[0].events.is_empty());
    let profile = eos::exit_cases::open_of_employee(&w.eos, &hr, senior)
        .await
        .unwrap();
    assert_eq!(profile.id, case.id);

    // Confirm: IN_PROGRESS, the settlement DRAFT made with the mapped type and the case's id.
    let stale = eos::exit_cases::confirm(
        &w.eos,
        &hr,
        &meta(),
        case.id,
        &ExitConfirmInput { version: 7 },
    )
    .await
    .unwrap_err();
    assert_eq!(codes(&stale), one("version", "STALE_VERSION"));
    let confirmed = eos::exit_cases::confirm(
        &w.eos,
        &hr,
        &meta(),
        case.id,
        &ExitConfirmInput { version: 1 },
    )
    .await
    .unwrap();
    assert_eq!(confirmed.status, ExitCaseStatus::InProgress);
    assert_eq!(confirmed.version, 2);
    let settlement = confirmed.settlement_id.unwrap();
    assert_eq!(confirmed.settlement_status, Some(SettlementStatus::Draft));
    assert_eq!(
        settlement_row(&w, settlement).await,
        (
            "DRAFT".to_owned(),
            "RESIGNATION".to_owned(),
            NaiveDate::from_ymd_opt(2026, 12, 20).unwrap(),
            Some(case.id)
        )
    );
    // Confirmed once only.
    let again = eos::exit_cases::confirm(
        &w.eos,
        &hr,
        &meta(),
        case.id,
        &ExitConfirmInput { version: 2 },
    )
    .await
    .unwrap_err();
    assert_eq!(codes(&again), one("status", "NOT_DRAFT"));

    // R13: the last day moves: notice and settlement DRAFT follow; the history shows both dates.
    let moved = eos::exit_cases::update(
        &w.eos,
        &hr,
        &meta(),
        case.id,
        &ExitCasePatch {
            version: 2,
            last_working_day: Some(day(2026, 12, 31)),
            ..ExitCasePatch::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(moved.version, 3);
    assert_eq!(
        (moved.notice_given_days, moved.notice_shortfall_days),
        (30, 0)
    );
    assert!(
        !moved
            .warnings
            .contains(&"NOTICE_OWED_BY_EMPLOYEE".to_owned())
    );
    assert_eq!(
        settlement_row(&w, settlement).await.2,
        NaiveDate::from_ymd_opt(2026, 12, 31).unwrap()
    );
    let change = moved.events.last().unwrap();
    assert_eq!(change.kind, ExitCaseEventKind::Changed);
    assert_eq!(change.changes["last_working_day"]["from"], "2026-12-20");
    assert_eq!(change.changes["last_working_day"]["to"], "2026-12-31");
    assert_eq!(
        moved.events.iter().map(|e| e.kind).collect::<Vec<_>>(),
        vec![
            ExitCaseEventKind::Created,
            ExitCaseEventKind::Confirmed,
            ExitCaseEventKind::Changed
        ]
    );
    // A stale change is refused.
    let stale = eos::exit_cases::update(
        &w.eos,
        &hr,
        &meta(),
        case.id,
        &ExitCasePatch {
            version: 2,
            rehire_eligible: Some(Some(false)),
            ..ExitCasePatch::default()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(codes(&stale), one("version", "STALE_VERSION"));
}

/// R8: an Art. 80 dismissal is confirmed only with the objection date, in the api and in the
/// database.
#[tokio::test]
async fn an_article_80_dismissal_needs_the_objection_date() {
    let w = world().await;
    let hr = caller(&w.hr);
    let worker = employee(&w, "EX02", "MALE", Some("INDEFINITE")).await;
    let case = eos::exit_cases::create(
        &w.eos,
        &hr,
        &meta(),
        &input(
            worker,
            ExitLegalReason::DismissalArt80,
            ExitInitiatedBy::Employer,
            day(2026, 12, 10),
            day(2026, 12, 10),
        ),
    )
    .await
    .unwrap();
    assert!(case.warnings.contains(&"OBJECTION_DATE_MISSING".to_owned()));
    assert_eq!(case.notice_required_days, 0);
    // Employer ended it: one week.
    assert_eq!(case.due_by, day(2026, 12, 17));
    let refused = eos::exit_cases::confirm(
        &w.eos,
        &hr,
        &meta(),
        case.id,
        &ExitConfirmInput { version: 1 },
    )
    .await
    .unwrap_err();
    assert_eq!(refused.code, ErrorCode::ValidationFailed);
    assert_eq!(codes(&refused), one("objection_heard_on", "REQUIRED"));
    // The database refuses the same move on its own (CHECK exit_cases_art80_objection).
    assert_eq!(
        sqlstate_of(
            &w,
            "UPDATE exit_cases SET status = 'IN_PROGRESS', confirmed_at = now(), version = version + 1 WHERE id = $1",
            case.id
        )
        .await
        .as_deref(),
        Some("23514")
    );
    let heard = eos::exit_cases::update(
        &w.eos,
        &hr,
        &meta(),
        case.id,
        &ExitCasePatch {
            version: 1,
            objection_heard_on: Some(Some(day(2026, 12, 9))),
            ..ExitCasePatch::default()
        },
    )
    .await
    .unwrap();
    let confirmed = eos::exit_cases::confirm(
        &w.eos,
        &hr,
        &meta(),
        case.id,
        &ExitConfirmInput {
            version: heard.version,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        settlement_row(&w, confirmed.settlement_id.unwrap()).await.1,
        "ART_80_DISMISSAL"
    );
    // A confirmed dismissal cannot lose its objection date.
    let cleared = eos::exit_cases::update(
        &w.eos,
        &hr,
        &meta(),
        case.id,
        &ExitCasePatch {
            version: confirmed.version,
            objection_heard_on: Some(None),
            ..ExitCasePatch::default()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(codes(&cleared), one("objection_heard_on", "REQUIRED"));
}

/// R11: the company's only owner cannot be let go until another member holds the role.
#[tokio::test]
async fn the_only_owner_cannot_be_let_go() {
    let w = world().await;
    let hr = caller(&w.hr);
    let boss = employee(&w, "EX03", "MALE", Some("INDEFINITE")).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET membership_id = $2 WHERE id = $1")
        .bind(boss)
        .bind(w.owner.membership_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let case = eos::exit_cases::create(
        &w.eos,
        &hr,
        &meta(),
        &input(
            boss,
            ExitLegalReason::Retirement,
            ExitInitiatedBy::None,
            day(2026, 12, 1),
            day(2026, 12, 31),
        ),
    )
    .await
    .unwrap();
    assert!(case.warnings.contains(&"ONLY_ADMIN".to_owned()));
    let refused = eos::exit_cases::confirm(
        &w.eos,
        &hr,
        &meta(),
        case.id,
        &ExitConfirmInput { version: 1 },
    )
    .await
    .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Conflict);
    assert_eq!(codes(&refused), one("employee_id", "LAST_ADMIN"));
    // Nothing was made.
    let still = eos::exit_cases::get(&w.eos, &hr, case.id).await.unwrap();
    assert_eq!(
        (still.status, still.settlement_id),
        (ExitCaseStatus::Draft, None)
    );
    // Another owner: now he may go.
    member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::Owner,
    )
    .await;
    let confirmed = eos::exit_cases::confirm(
        &w.eos,
        &hr,
        &meta(),
        case.id,
        &ExitConfirmInput { version: 1 },
    )
    .await
    .unwrap();
    assert_eq!(confirmed.status, ExitCaseStatus::InProgress);
    assert!(!confirmed.warnings.contains(&"ONLY_ADMIN".to_owned()));
}

/// Security review s596-1: an owner who is himself leaving (open exit case) does not keep the
/// company owned, so two owners cannot confirm each other out.
#[tokio::test]
async fn two_leaving_owners_cannot_confirm_each_other_out() {
    let w = world().await;
    let hr = caller(&w.hr);
    let second = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::Owner,
    )
    .await;
    let first_boss = employee(&w, "EX31", "MALE", Some("INDEFINITE")).await;
    let second_boss = employee(&w, "EX32", "MALE", Some("INDEFINITE")).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for (employee_id, membership) in [
        (first_boss, w.owner.membership_id),
        (second_boss, second.membership_id),
    ] {
        sqlx::query("UPDATE employees SET membership_id = $2 WHERE id = $1")
            .bind(employee_id)
            .bind(membership)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    let open = |employee_id| {
        input(
            employee_id,
            ExitLegalReason::Retirement,
            ExitInitiatedBy::None,
            day(2026, 12, 1),
            day(2026, 12, 31),
        )
    };
    let first = eos::exit_cases::create(&w.eos, &hr, &meta(), &open(first_boss))
        .await
        .unwrap();
    assert!(!first.warnings.contains(&"ONLY_ADMIN".to_owned()));
    let second_case = eos::exit_cases::create(&w.eos, &hr, &meta(), &open(second_boss))
        .await
        .unwrap();
    // Each is the only owner who is not leaving.
    for case in [first.id, second_case.id] {
        let refused =
            eos::exit_cases::confirm(&w.eos, &hr, &meta(), case, &ExitConfirmInput { version: 1 })
                .await
                .unwrap_err();
        assert_eq!(codes(&refused), one("employee_id", "LAST_ADMIN"));
    }
    // The second stays: the first may go, and then the second may not.
    eos::exit_cases::cancel(
        &w.eos,
        &hr,
        &meta(),
        second_case.id,
        &ExitCancelInput {
            version: 1,
            reason: ExitCancelReason::DecidedOtherwise,
            note: None,
        },
    )
    .await
    .unwrap();
    eos::exit_cases::confirm(
        &w.eos,
        &hr,
        &meta(),
        first.id,
        &ExitConfirmInput { version: 1 },
    )
    .await
    .unwrap();
    let again = eos::exit_cases::create(&w.eos, &hr, &meta(), &open(second_boss))
        .await
        .unwrap();
    assert!(again.warnings.contains(&"ONLY_ADMIN".to_owned()));
    let refused = eos::exit_cases::confirm(
        &w.eos,
        &hr,
        &meta(),
        again.id,
        &ExitConfirmInput { version: 1 },
    )
    .await
    .unwrap_err();
    assert_eq!(codes(&refused), one("employee_id", "LAST_ADMIN"));
}

/// Security review s596-4: nobody opens, changes, confirms or cancels his own exit case, and his
/// case's internal reason is hidden from him.
#[tokio::test]
async fn nobody_handles_his_own_exit_case() {
    let w = world().await;
    let (hr, owner) = (caller(&w.hr), caller(&w.owner));
    let himself = employee(&w, "EX33", "MALE", Some("INDEFINITE")).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET membership_id = $2 WHERE id = $1")
        .bind(himself)
        .bind(w.hr.membership_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut his = input(
        himself,
        ExitLegalReason::EmployerWithNotice,
        ExitInitiatedBy::Employer,
        day(2026, 12, 1),
        day(2027, 1, 31),
    );
    his.internal_reason = Some("synthetic internal note".to_owned());
    let self_refused = |error: AppError| {
        assert_eq!(error.code, ErrorCode::Forbidden);
        assert_eq!(codes(&error), one("employee_id", "SELF_EXIT_CASE"));
    };
    self_refused(
        eos::exit_cases::create(&w.eos, &hr, &meta(), &his)
            .await
            .unwrap_err(),
    );
    let case = eos::exit_cases::create(&w.eos, &owner, &meta(), &his)
        .await
        .unwrap();
    assert!(case.internal_reason.is_some());
    // He reads it without the internal reason; another HR reader sees it.
    let seen = eos::exit_cases::get(&w.eos, &hr, case.id).await.unwrap();
    assert_eq!(seen.internal_reason, None);
    let seen = eos::exit_cases::open_of_employee(&w.eos, &hr, himself)
        .await
        .unwrap();
    assert_eq!(seen.internal_reason, None);
    let seen = eos::exit_cases::get(&w.eos, &owner, case.id).await.unwrap();
    assert!(seen.internal_reason.is_some());
    self_refused(
        eos::exit_cases::update(
            &w.eos,
            &hr,
            &meta(),
            case.id,
            &ExitCasePatch {
                version: 1,
                rehire_eligible: Some(Some(true)),
                ..ExitCasePatch::default()
            },
        )
        .await
        .unwrap_err(),
    );
    self_refused(
        eos::exit_cases::confirm(
            &w.eos,
            &hr,
            &meta(),
            case.id,
            &ExitConfirmInput { version: 1 },
        )
        .await
        .unwrap_err(),
    );
    self_refused(
        eos::exit_cases::cancel(
            &w.eos,
            &hr,
            &meta(),
            case.id,
            &ExitCancelInput {
                version: 1,
                reason: ExitCancelReason::DecidedOtherwise,
                note: None,
            },
        )
        .await
        .unwrap_err(),
    );
    let still = eos::exit_cases::get(&w.eos, &owner, case.id).await.unwrap();
    assert_eq!((still.status, still.version), (ExitCaseStatus::Draft, 1));
}

/// R7 + R12: a resignation is withdrawn within 7 days only; cancelling also cancels the settlement
/// DRAFT; a confirmed case cannot be cancelled after its last day.
#[tokio::test]
async fn withdrawal_and_cancel_follow_the_dates() {
    let w = world().await;
    let hr = caller(&w.hr);
    let fresh = employee(&w, "EX04", "MALE", Some("INDEFINITE")).await;
    let late = employee(&w, "EX05", "MALE", Some("INDEFINITE")).await;
    let gone = employee(&w, "EX06", "MALE", Some("INDEFINITE")).await;
    let resignation = |who, submitted| {
        let mut i = input(
            who,
            ExitLegalReason::Resignation,
            ExitInitiatedBy::Employee,
            submitted,
            day(2027, 1, 4),
        );
        i.resignation_submitted_on = Some(submitted);
        i
    };
    let withdraw = |version| ExitCancelInput {
        version,
        reason: ExitCancelReason::Withdrawn,
        note: None,
    };
    // Submitted 2026-12-05: open until 2026-12-12 (today 2026-12-11).
    let fresh_case =
        eos::exit_cases::create(&w.eos, &hr, &meta(), &resignation(fresh, day(2026, 12, 5)))
            .await
            .unwrap();
    let withdrawn = eos::exit_cases::cancel(&w.eos, &hr, &meta(), fresh_case.id, &withdraw(1))
        .await
        .unwrap();
    assert_eq!(withdrawn.status, ExitCaseStatus::Cancelled);
    assert_eq!(withdrawn.cancel_reason, Some(ExitCancelReason::Withdrawn));
    // A new case for him is possible again.
    eos::exit_cases::create(&w.eos, &hr, &meta(), &resignation(fresh, day(2026, 12, 5)))
        .await
        .unwrap();
    // Submitted 2026-12-01: closed on 2026-12-08.
    let late_case =
        eos::exit_cases::create(&w.eos, &hr, &meta(), &resignation(late, day(2026, 12, 1)))
            .await
            .unwrap();
    let closed = eos::exit_cases::cancel(&w.eos, &hr, &meta(), late_case.id, &withdraw(1))
        .await
        .unwrap_err();
    assert_eq!(codes(&closed), one("reason", "WITHDRAWAL_CLOSED"));
    // Another reason cancels it, with its settlement draft.
    let confirmed = eos::exit_cases::confirm(
        &w.eos,
        &hr,
        &meta(),
        late_case.id,
        &ExitConfirmInput { version: 1 },
    )
    .await
    .unwrap();
    let accepted = eos::exit_cases::cancel(&w.eos, &hr, &meta(), late_case.id, &withdraw(2))
        .await
        .unwrap_err();
    assert_eq!(codes(&accepted), one("status", "ALREADY_ACCEPTED"));
    let cancelled = eos::exit_cases::cancel(
        &w.eos,
        &hr,
        &meta(),
        late_case.id,
        &ExitCancelInput {
            version: 2,
            reason: ExitCancelReason::DecidedOtherwise,
            note: Some("Synthetic note".into()),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        cancelled.settlement_status,
        Some(SettlementStatus::Cancelled)
    );
    assert_eq!(
        settlement_row(&w, confirmed.settlement_id.unwrap()).await.0,
        "CANCELLED"
    );
    // T-0258: the task engine was told of the confirmation (it opens the exit plan) and of the cancel
    // (it ends the open tasks): the case as the source, on its settlement, ids and codes only. The
    // case withdrawn as a draft told it nothing.
    let told = async |case: Uuid| -> Vec<serde_json::Value> {
        let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
            .await
            .unwrap();
        let payloads = sqlx::query_scalar(
            "SELECT payload FROM outbox_events WHERE tenant_id = $1 AND event_type = 'record.state_changed' \
               AND payload->>'source_ref' = $2 ORDER BY (payload->>'cancelled')::boolean",
        )
        .bind(*w.tenant.tenant_id.as_uuid())
        .bind(case.to_string())
        .fetch_all(&mut *tx)
        .await
        .unwrap();
        tx.rollback().await.unwrap();
        payloads
    };
    let event = |state: &str, cancelled: bool| {
        serde_json::json!({
            "record_type": "EOS_SETTLEMENT", "record_id": confirmed.settlement_id.unwrap(), "state": state,
            "cancelled": cancelled, "source_ref": late_case.id, "employee_id": late,
        })
    };
    assert_eq!(
        told(late_case.id).await,
        [
            event("EXIT_CONFIRMED", false),
            event("EXIT_CANCELLED", true)
        ]
    );
    assert_eq!(told(fresh_case.id).await, Vec::<serde_json::Value>::new());
    // A closed case never changes again.
    let reopened = eos::exit_cases::update(
        &w.eos,
        &hr,
        &meta(),
        late_case.id,
        &ExitCasePatch {
            version: 3,
            ..ExitCasePatch::default()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(codes(&reopened), one("status", "NOT_OPEN"));
    // Confirmed with a last day already passed (2026-12-10): no cancel.
    let past = eos::exit_cases::create(
        &w.eos,
        &hr,
        &meta(),
        &input(
            gone,
            ExitLegalReason::Retirement,
            ExitInitiatedBy::None,
            day(2026, 11, 1),
            day(2026, 12, 10),
        ),
    )
    .await
    .unwrap();
    // Due 2026-12-17: not overdue yet.
    assert!(!past.warnings.contains(&"PAYMENT_OVERDUE".to_owned()));
    eos::exit_cases::confirm(
        &w.eos,
        &hr,
        &meta(),
        past.id,
        &ExitConfirmInput { version: 1 },
    )
    .await
    .unwrap();
    let after = eos::exit_cases::cancel(
        &w.eos,
        &hr,
        &meta(),
        past.id,
        &ExitCancelInput {
            version: 2,
            reason: ExitCancelReason::EnteredInError,
            note: None,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(codes(&after), one("status", "AFTER_LAST_DAY"));
}

/// R1 per contract and reason: a fixed term owes no notice; the employer owes 60 days and a
/// shortfall is paid to the worker; a female worker's Art. 87 resignation keeps the full award.
#[tokio::test]
async fn notice_follows_the_contract_and_the_reason() {
    let w = world().await;
    let hr = caller(&w.hr);
    let fixed = employee(&w, "EX07", "MALE", Some("FIXED")).await;
    let indefinite = employee(&w, "EX08", "MALE", Some("INDEFINITE")).await;
    let none = employee(&w, "EX09", "FEMALE", None).await;
    let mut resign = input(
        fixed,
        ExitLegalReason::Resignation,
        ExitInitiatedBy::Employee,
        day(2026, 12, 10),
        day(2026, 12, 10),
    );
    resign.resignation_submitted_on = Some(day(2026, 12, 10));
    let on_fixed = eos::exit_cases::create(&w.eos, &hr, &meta(), &resign)
        .await
        .unwrap();
    assert_eq!(
        (on_fixed.notice_required_days, on_fixed.notice_owed_by),
        (0, None)
    );
    let employer = eos::exit_cases::create(
        &w.eos,
        &hr,
        &meta(),
        &input(
            indefinite,
            ExitLegalReason::EmployerWithNotice,
            ExitInitiatedBy::Employer,
            day(2026, 12, 1),
            day(2026, 12, 10),
        ),
    )
    .await
    .unwrap();
    assert_eq!(
        (
            employer.notice_required_days,
            employer.notice_shortfall_days
        ),
        (60, 51)
    );
    assert!(employer.warnings.contains(&"NOTICE_PAY_OWED".to_owned()));
    assert!(employer.warnings.contains(&"JOB_SEARCH_DAY".to_owned()));
    let mut art87 = input(
        none,
        ExitLegalReason::ResignationFullAward,
        ExitInitiatedBy::Employee,
        day(2026, 12, 1),
        day(2026, 12, 31),
    );
    art87.resignation_submitted_on = Some(day(2026, 12, 1));
    art87.art87_case = Some(eos::exit_rules::ExitArt87Case::Birth);
    art87.art87_date = Some(day(2026, 10, 15));
    let birth = eos::exit_cases::create(&w.eos, &hr, &meta(), &art87)
        .await
        .unwrap();
    assert!(birth.warnings.contains(&"NO_CONTRACT".to_owned()));
    let confirmed = eos::exit_cases::confirm(
        &w.eos,
        &hr,
        &meta(),
        birth.id,
        &ExitConfirmInput { version: 1 },
    )
    .await
    .unwrap();
    assert_eq!(
        settlement_row(&w, confirmed.settlement_id.unwrap()).await.1,
        "RESIGNATION_ART_87"
    );
    // Bad input: every problem at once.
    let mut bad = input(
        indefinite,
        ExitLegalReason::Probation,
        ExitInitiatedBy::Both,
        day(2026, 12, 10),
        day(2026, 12, 1),
    );
    bad.takeover_employee_id = Some(indefinite);
    let error = eos::exit_cases::create(&w.eos, &hr, &meta(), &bad)
        .await
        .unwrap_err();
    assert_eq!(
        codes(&error),
        vec![
            ("initiated_by".to_owned(), "NOT_FOR_REASON".to_owned()),
            (
                "last_working_day".to_owned(),
                "BEFORE_NOTICE_DATE".to_owned()
            ),
            (
                "takeover_employee_id".to_owned(),
                "SAME_EMPLOYEE".to_owned()
            ),
        ]
    );
}

/// A settlement started before exit cases existed reads as before and is taken over by the case
/// of its employee on confirmation (recalculated with the reason's type).
#[tokio::test]
async fn an_older_settlement_draft_is_taken_over() {
    let w = world().await;
    let hr = caller(&w.hr);
    let worker = employee(&w, "EX10", "MALE", Some("INDEFINITE")).await;
    let draft = eos::settlements::create(
        &w.eos,
        &hr,
        &meta(),
        &SettlementInput {
            employee_id: worker,
            termination_type: TerminationType::ContractEnd,
            last_working_day: day(2026, 12, 31),
            note: None,
        },
    )
    .await
    .unwrap();
    let read = eos::settlements::get(&w.eos, &hr, draft.id).await.unwrap();
    assert_eq!(read.termination_type, TerminationType::ContractEnd);
    let case = eos::exit_cases::create(
        &w.eos,
        &hr,
        &meta(),
        &input(
            worker,
            ExitLegalReason::Closure,
            ExitInitiatedBy::Employer,
            day(2026, 12, 1),
            day(2026, 12, 15),
        ),
    )
    .await
    .unwrap();
    let confirmed = eos::exit_cases::confirm(
        &w.eos,
        &hr,
        &meta(),
        case.id,
        &ExitConfirmInput { version: 1 },
    )
    .await
    .unwrap();
    assert_eq!(confirmed.settlement_id, Some(draft.id));
    assert_eq!(
        settlement_row(&w, draft.id).await,
        (
            "DRAFT".to_owned(),
            "CLOSURE".to_owned(),
            NaiveDate::from_ymd_opt(2026, 12, 15).unwrap(),
            Some(case.id)
        )
    );
}

/// Rights and isolation: reading needs `eos.exit.read`, writing `eos.exit.manage` (hr_admin and the
/// owner); another company's case and employee are not found; the database keeps the state machine,
/// the version step and the history insert-only.
#[tokio::test]
async fn rights_isolation_and_the_database_guards() {
    let w = world().await;
    let hr = caller(&w.hr);
    let worker = employee(&w, "EX11", "MALE", Some("INDEFINITE")).await;
    let case = eos::exit_cases::create(
        &w.eos,
        &hr,
        &meta(),
        &input(
            worker,
            ExitLegalReason::Retirement,
            ExitInitiatedBy::None,
            day(2026, 12, 1),
            day(2026, 12, 31),
        ),
    )
    .await
    .unwrap();
    // The owner reads; an HR officer does not.
    eos::exit_cases::get(&w.eos, &caller(&w.owner), case.id)
        .await
        .unwrap();
    let forbidden = eos::exit_cases::get(&w.eos, &caller(&w.officer), case.id)
        .await
        .unwrap_err();
    assert_eq!(forbidden.code, ErrorCode::Forbidden);
    let forbidden = eos::exit_cases::confirm(
        &w.eos,
        &caller(&w.officer),
        &meta(),
        case.id,
        &ExitConfirmInput { version: 1 },
    )
    .await
    .unwrap_err();
    assert_eq!(forbidden.code, ErrorCode::Forbidden);
    // Another company: not found, nothing changed.
    let stranger = caller(&w.stranger);
    assert_eq!(
        eos::exit_cases::get(&w.eos, &stranger, case.id)
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    assert_eq!(
        eos::exit_cases::open_of_employee(&w.eos, &stranger, worker)
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    assert_eq!(
        eos::exit_cases::confirm(
            &w.eos,
            &stranger,
            &meta(),
            case.id,
            &ExitConfirmInput { version: 1 }
        )
        .await
        .unwrap_err()
        .code,
        ErrorCode::NotFound
    );
    let foreign = eos::exit_cases::create(
        &w.eos,
        &stranger,
        &meta(),
        &input(
            worker,
            ExitLegalReason::Retirement,
            ExitInitiatedBy::None,
            day(2026, 12, 1),
            day(2026, 12, 31),
        ),
    )
    .await
    .unwrap_err();
    assert_eq!(codes(&foreign), one("employee_id", "NOT_FOUND"));
    let page = list(
        &w.eos,
        &stranger,
        &ExitCaseFilter::default(),
        &PageRequest::new(None, None).unwrap(),
    )
    .await
    .unwrap();
    assert!(page.items.is_empty());
    let still = eos::exit_cases::get(&w.eos, &hr, case.id).await.unwrap();
    assert_eq!((still.status, still.version), (ExitCaseStatus::Draft, 1));
    // The database: the version moves by one, the status only forward, the history is insert-only.
    assert_eq!(
        sqlstate_of(
            &w,
            "UPDATE exit_cases SET rehire_eligible = true WHERE id = $1",
            case.id
        )
        .await
        .as_deref(),
        Some("23514")
    );
    assert_eq!(
        sqlstate_of(
            &w,
            "UPDATE exit_cases SET status = 'COMPLETED', confirmed_at = now(), version = version + 1 WHERE id = $1",
            case.id
        )
        .await
        .as_deref(),
        Some("23514")
    );
    assert_eq!(
        sqlstate_of(
            &w,
            "UPDATE exit_case_events SET kind = 'CHANGED' WHERE case_id = $1",
            case.id
        )
        .await
        .as_deref(),
        Some("42501")
    );
    assert_eq!(
        sqlstate_of(&w, "DELETE FROM exit_cases WHERE id = $1", case.id)
            .await
            .as_deref(),
        Some("42501")
    );
}

/// Today is Friday 2026-12-11, in the week from Sunday the 6th to Saturday the 12th.
#[tokio::test]
async fn the_list_searches_filters_orders_and_counts_its_groups() {
    let w = world().await;
    let hr = caller(&w.hr);
    let open = |employee, reason, by, last| input(employee, reason, by, day(2026, 12, 1), last);
    let (by_him, by_us, agreed) = (
        employee(&w, "EX-A1", "MALE", Some("INDEFINITE")).await,
        employee(&w, "EX-A2", "MALE", Some("INDEFINITE")).await,
        employee(&w, "EX-B3", "FEMALE", Some("INDEFINITE")).await,
    );
    let mut resign = open(
        by_him,
        ExitLegalReason::Resignation,
        ExitInitiatedBy::Employee,
        day(2026, 12, 12),
    );
    resign.resignation_submitted_on = Some(day(2026, 12, 1));
    let notice = open(
        by_us,
        ExitLegalReason::EmployerWithNotice,
        ExitInitiatedBy::Employer,
        day(2027, 2, 20),
    );
    let mut ids = Vec::new();
    for one in [
        resign,
        notice,
        open(
            agreed,
            ExitLegalReason::MutualAgreement,
            ExitInitiatedBy::Both,
            day(2026, 12, 11),
        ),
    ] {
        let made = eos::exit_cases::create(&w.eos, &hr, &meta(), &one)
            .await
            .unwrap();
        assert_eq!(made.updated_at, made.created_at);
        ids.push(made.id);
    }
    let (waiting, under_way, cancelled) = (ids[0], ids[1], ids[2]);
    eos::exit_cases::confirm(
        &w.eos,
        &hr,
        &meta(),
        under_way,
        &ExitConfirmInput { version: 1 },
    )
    .await
    .unwrap();
    let drop = ExitCancelInput {
        version: 1,
        reason: ExitCancelReason::DecidedOtherwise,
        note: None,
    };
    eos::exit_cases::cancel(&w.eos, &hr, &meta(), cancelled, &drop)
        .await
        .unwrap();

    let page = PageRequest::new(None, None).unwrap();
    let all = list(&w.eos, &hr, &ExitCaseFilter::default(), &page)
        .await
        .unwrap();
    assert_eq!(all.total, 3);
    let counts = ExitCaseCounts {
        last_day_this_week: 1,
        waiting_to_start: 1,
        under_way: 1,
        completed: 0,
        cancelled: 1,
    };
    assert_eq!(all.counts, counts);
    let confirmed = all.items.iter().find(|case| case.id == under_way).unwrap();
    assert!(confirmed.updated_at.as_datetime() > confirmed.created_at.as_datetime());

    let sorted = |mut ids: Vec<Uuid>| {
        ids.sort();
        ids
    };
    let found = async |filter: ExitCaseFilter| {
        let found = list(&w.eos, &hr, &filter, &page).await.unwrap();
        assert_eq!(usize::try_from(found.total).unwrap(), found.items.len());
        let ids = found.items.iter().map(|case| case.id).collect();
        (sorted(ids), found.counts)
    };
    let none = ExitCaseFilter::default;
    // The groups are ticked together and do not change what is counted; the other filters do.
    for (groups, expected) in [
        (vec![ExitCaseGroup::LastDayThisWeek], vec![waiting]),
        (
            vec![
                ExitCaseGroup::LastDayThisWeek,
                ExitCaseGroup::WaitingToStart,
            ],
            vec![waiting],
        ),
        (
            vec![ExitCaseGroup::UnderWay, ExitCaseGroup::Cancelled],
            vec![under_way, cancelled],
        ),
        (vec![ExitCaseGroup::Completed], vec![]),
    ] {
        let filter = ExitCaseFilter { groups, ..none() };
        assert_eq!(found(filter).await, (sorted(expected), counts));
    }
    let text = |q: &str| Some(q.to_owned());
    for (filter, expected) in [
        (
            ExitCaseFilter {
                q: text("ex-a"),
                ..none()
            },
            vec![waiting, under_way],
        ),
        (
            ExitCaseFilter {
                q: text("nobody"),
                ..none()
            },
            vec![],
        ),
        (
            ExitCaseFilter {
                legal_entity_id: Some(w.entity),
                ..none()
            },
            vec![waiting, under_way, cancelled],
        ),
        (
            ExitCaseFilter {
                org_unit_id: Some(Uuid::now_v7()),
                ..none()
            },
            vec![],
        ),
        (
            ExitCaseFilter {
                employee_id: Some(by_us),
                ..none()
            },
            vec![under_way],
        ),
        (
            ExitCaseFilter {
                last_day_from: Some(day(2026, 12, 9)),
                last_day_to: Some(day(2026, 12, 12)),
                ..none()
            },
            vec![waiting, cancelled],
        ),
        (
            ExitCaseFilter {
                legal_reasons: vec![
                    ExitLegalReason::Resignation,
                    ExitLegalReason::MutualAgreement,
                ],
                ..none()
            },
            vec![waiting, cancelled],
        ),
        (
            ExitCaseFilter {
                initiated_by: vec![ExitInitiatedBy::Employer],
                ..none()
            },
            vec![under_way],
        ),
        (
            ExitCaseFilter {
                settlement: vec![Some(SettlementStatus::Draft)],
                ..none()
            },
            vec![under_way],
        ),
        (
            ExitCaseFilter {
                settlement: vec![None],
                ..none()
            },
            vec![waiting, cancelled],
        ),
        (
            ExitCaseFilter {
                source: Some(ExitCaseSource::Hr),
                ..none()
            },
            vec![waiting, under_way, cancelled],
        ),
        (
            ExitCaseFilter {
                source: Some(ExitCaseSource::Resignation),
                ..none()
            },
            vec![],
        ),
    ] {
        let (ids, counts) = found(filter.clone()).await;
        let counted = counts.waiting_to_start + counts.under_way + counts.cancelled;
        assert_eq!(usize::try_from(counted).unwrap(), expected.len());
        assert_eq!(ids, sorted(expected), "{filter:?}");
    }

    // By last day, in pages of one; then in an unknown place.
    let by_day = ExitCaseFilter {
        sort: ExitCaseSort::LastWorkingDay,
        order: SettlementOrder::Asc,
        ..none()
    };
    let mut seen = Vec::new();
    let mut cursor = None;
    loop {
        let page = PageRequest::new(Some(1), cursor).unwrap();
        let part = list(&w.eos, &hr, &by_day, &page).await.unwrap();
        assert_eq!((part.total, part.counts), (3, counts));
        seen.extend(part.items.iter().map(|case| case.id));
        cursor = part.page.next_cursor().map(str::to_owned);
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(seen, [cancelled, waiting, under_way]);
    let lost = PageRequest::new(None, Some("x_1".to_owned())).unwrap();
    let error = list(&w.eos, &hr, &by_day, &lost).await.unwrap_err();
    assert_eq!(codes(&error), one("cursor", "INVALID_VALUE"));
    let turned = ExitCaseFilter {
        last_day_from: Some(day(2026, 12, 9)),
        last_day_to: Some(day(2026, 12, 8)),
        ..none()
    };
    let error = list(&w.eos, &hr, &turned, &page).await.unwrap_err();
    assert_eq!(codes(&error), one("last_day_to", "BEFORE_FROM"));
    let long = ExitCaseFilter {
        q: Some("x".repeat(101)),
        ..none()
    };
    let error = list(&w.eos, &hr, &long, &page).await.unwrap_err();
    assert_eq!(codes(&error), one("q", "TOO_LONG"));
}

/// Three cases: dues late since the 8th, not late before the 15th (he resigned), and a last day in January, paid by another group.
#[tokio::test]
async fn the_list_names_the_places_and_orders_by_name_and_progress() {
    use ExitCaseSort::{NameAr, NameEn, Progress};
    use SettlementOrder::{Asc, Desc};

    let w = world().await;
    let hr = caller(&w.hr);
    let t = *w.tenant.tenant_id.as_uuid();
    let (agreed, both) = (ExitLegalReason::MutualAgreement, ExitInitiatedBy::Both);
    let (resigns, himself) = (ExitLegalReason::Resignation, ExitInitiatedBy::Employee);
    let mut cases = Vec::new();
    let mut people = Vec::new();
    for (code, first_ar, first_en, reason, by, last) in [
        ("EX-N1", "ج", "Alpha", agreed, both, day(2026, 12, 1)),
        ("EX-N2", "ب", "Gamma", resigns, himself, day(2026, 12, 1)),
        ("EX-N3", "ا", "Beta", agreed, both, day(2027, 1, 5)),
    ] {
        let person = employee(&w, code, "MALE", Some("INDEFINITE")).await;
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        sqlx::query("UPDATE employees SET first_name_ar = $2, first_name_en = $3 WHERE id = $1")
            .bind(person)
            .bind(first_ar)
            .bind(first_en)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let mut one = input(person, reason, by, day(2026, 12, 1), last);
        if by == himself {
            one.resignation_submitted_on = Some(day(2026, 12, 1));
        }
        let made = eos::exit_cases::create(&w.eos, &hr, &meta(), &one)
            .await
            .unwrap();
        // Only the list says them.
        assert_eq!(made.overdue, None);
        assert_eq!((made.business_unit, made.pay_group), (None, None));
        people.push(person);
        cases.push(made.id);
    }
    let (late, resigned, january) = (cases[0], cases[1], cases[2]);

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let unit: Uuid = sqlx::query_scalar(
        "INSERT INTO business_units (tenant_id, name_ar, name_en) VALUES ($1, 'وحدة', 'Synthetic Unit') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE employees SET business_unit_id = $2 WHERE id = $1")
        .bind(people[0])
        .bind(unit)
        .execute(&mut *tx)
        .await
        .unwrap();
    let group: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar) VALUES ($1, $2, 'فرع تجريبي') RETURNING id",
    )
    .bind(t)
    .bind(w.entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    // From January on: a last day in December is still of the default group.
    for person in [people[1], people[2]] {
        sqlx::query(
            "INSERT INTO payroll_pay_group_members (tenant_id, employee_id, legal_entity_id, pay_group_id, from_month) \
             VALUES ($1, $2, $3, $4, DATE '2027-01-01')",
        )
        .bind(t)
        .bind(person)
        .bind(w.entity)
        .bind(group)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();

    let none = ExitCaseFilter::default;
    let page = PageRequest::new(None, None).unwrap();
    let all = list(&w.eos, &hr, &none(), &page).await.unwrap();
    let of = |id: Uuid| all.items.iter().find(|case| case.id == id).unwrap();
    assert_eq!(of(late).overdue, Some(true));
    assert_eq!(of(resigned).overdue, Some(false));
    assert_eq!(of(january).overdue, Some(false));
    let named = of(late).business_unit.as_ref().unwrap();
    assert_eq!(named.id, unit);
    assert_eq!(named.name_en.as_deref(), Some("Synthetic Unit"));
    assert_eq!(of(january).business_unit, None);
    let paid_by = of(january).pay_group.as_ref().unwrap();
    assert_eq!(
        (paid_by.id, paid_by.name_ar.as_str()),
        (group, "فرع تجريبي")
    );
    assert_eq!(paid_by.name_en, None);
    let default = of(late).pay_group.as_ref().unwrap().id;
    assert_ne!(default, group);
    assert_eq!(of(resigned).pay_group.as_ref().unwrap().id, default);

    // He moved to another legal entity after his last working day: the group of that day stays.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let other: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة أخرى', 'Synthetic Two') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    // As `people::employees::update` writes a move.
    sqlx::query(
        "INSERT INTO employment_events (tenant_id, employee_id, event_type, effective_date, changes) \
         VALUES ($1, $2, 'TRANSFER', DATE '2026-12-05', jsonb_build_array(jsonb_build_object('field', \
         'legal_entity_id', 'before', $3::uuid, 'after', $4::uuid)))",
    )
    .bind(t)
    .bind(people[0])
    .bind(w.entity)
    .bind(other)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE employees SET legal_entity_id = $2 WHERE id = $1")
        .bind(people[0])
        .bind(other)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let moved = list(&w.eos, &hr, &none(), &page).await.unwrap();
    let moved = moved.items.iter().find(|case| case.id == late).unwrap();
    assert_eq!(moved.pay_group.as_ref().unwrap().id, default);

    let by_group = |id| ExitCaseFilter {
        pay_group_id: Some(id),
        ..none()
    };
    let by_unit = |id| ExitCaseFilter {
        business_unit_id: Some(id),
        ..none()
    };
    let late_or_not = |overdue| ExitCaseFilter {
        overdue: Some(overdue),
        ..none()
    };
    for (filter, mut expected) in [
        (by_group(group), vec![january]),
        (by_group(default), vec![late, resigned]),
        (by_group(Uuid::now_v7()), vec![]),
        (by_unit(unit), vec![late]),
        (by_unit(Uuid::now_v7()), vec![]),
        (late_or_not(true), vec![late]),
        (late_or_not(false), vec![resigned, january]),
    ] {
        let found = list(&w.eos, &hr, &filter, &page).await.unwrap();
        let waiting = usize::try_from(found.counts.waiting_to_start).unwrap();
        assert_eq!(waiting, expected.len(), "{filter:?}");
        let mut ids: Vec<Uuid> = found.items.iter().map(|case| case.id).collect();
        let mut asked = eos::exit_list::ids(&w.eos, &hr, &filter).await.unwrap();
        for list in [&mut ids, &mut asked, &mut expected] {
            list.sort();
        }
        assert_eq!((&ids, &asked), (&expected, &expected), "{filter:?}");
    }

    // In pages of one, both ways. A case without tasks is the last of the progress order either way.
    let progress = std::collections::HashMap::from([
        (late, ExitTaskProgress { done: 2, total: 3 }),
        (january, ExitTaskProgress { done: 1, total: 4 }),
    ]);
    for (sort, order, expected) in [
        (NameAr, Asc, [january, resigned, late]),
        (NameAr, Desc, [late, resigned, january]),
        (NameEn, Asc, [late, january, resigned]),
        (NameEn, Desc, [resigned, january, late]),
        (Progress, Asc, [january, late, resigned]),
        (Progress, Desc, [late, january, resigned]),
    ] {
        let filter = ExitCaseFilter {
            sort,
            order,
            progress: progress.clone(),
            ..none()
        };
        let mut seen = Vec::new();
        let mut cursor = None;
        loop {
            let page = PageRequest::new(Some(1), cursor).unwrap();
            let part = list(&w.eos, &hr, &filter, &page).await.unwrap();
            assert_eq!(part.total, 3);
            seen.extend(part.items.iter().map(|case| case.id));
            cursor = part.page.next_cursor().map(str::to_owned);
            if cursor.is_none() {
                break;
            }
        }
        assert_eq!(seen, expected, "{filter:?}");
    }
    // By name the place behind a cursor is looked up again: a case that is not there has none.
    let lost = format!("1_{}", Uuid::now_v7().simple());
    let lost = PageRequest::new(None, Some(lost)).unwrap();
    let by_name = ExitCaseFilter {
        sort: NameAr,
        ..none()
    };
    let error = list(&w.eos, &hr, &by_name, &lost).await.unwrap_err();
    assert_eq!(codes(&error), one("cursor", "INVALID_VALUE"));
}
