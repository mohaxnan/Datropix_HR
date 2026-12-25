//! T-0242 slice 4 against a real PostgreSQL (TestDb): the retention job of the kept punch positions with the real
//! discipline open-case port. Held rows stay (manual hold, hold from a violation, hold from an objection, open
//! correction, open violation of that day), not-held rows past `purge_after` go, a lifted hold lets the next run
//! delete, a lowered retention shortens kept rows, every deleted id is in the deletion ledger, the job runs as
//! app_worker in one tenant and never touches another, and the api role cannot delete positions (security S4-1..4).
//! The data-subject export of one employee holds his own punches and positions only. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use attendance::retention;
use audit::RequestMeta;
use chrono::{Duration, NaiveDate, Utc};
use db::testing::{TestDb, owner_tenant_tx};
use discipline::open_cases::DisciplineOpenCases;
use kernel::{SystemClock, TenantContext};
use privacy::holds::{self, LegalHoldInput, LegalHoldLiftInput, LegalHoldSource, Privacy};
use privacy::ledger::MemoryLedger;
use uuid::Uuid;

const REGISTRY: Registry = Registry::new(&[access::PERMISSIONS, privacy::PERMISSIONS]);

struct Company {
    tenant: TenantContext,
    owner: Principal,
    entity: Uuid,
}

async fn company(db: &TestDb) -> Company {
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic Co') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    Company {
        tenant,
        owner,
        entity,
    }
}

async fn employee(db: &TestDb, c: &Company, code: &str) -> Uuid {
    let mut tx = db.app_user().begin_tenant(&c.tenant).await.unwrap();
    let id = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, family_name_en, \
         nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2026-01-01', $3) RETURNING id",
    )
    .bind(c.tenant.tenant_id.as_uuid())
    .bind(code)
    .bind(c.entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

/// Saudi today of the database (the CHECK on `purge_after` counts from the Saudi day a row was written).
async fn saudi_today(db: &TestDb) -> NaiveDate {
    sqlx::query_scalar("SELECT (now() AT TIME ZONE 'Asia/Riyadh')::date")
        .fetch_one(db.migrator())
        .await
        .unwrap()
}

/// A self-punch outside every fence, `days` from now, with its kept position; returns the position id.
async fn kept_position(
    db: &TestDb,
    c: &Company,
    employee: Uuid,
    days: i64,
    purge_after: NaiveDate,
) -> Uuid {
    let mut tx = owner_tenant_tx(db.migrator(), &c.tenant).await.unwrap();
    let t = *c.tenant.tenant_id.as_uuid();
    let punch: Uuid = sqlx::query_scalar(
        "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source, location_verdict, flags) \
         VALUES ($1, $2, $3, 'IN', 'SELF_WEB', 'OUTSIDE', '{OUTSIDE_FENCE}') RETURNING id",
    )
    .bind(t)
    .bind(employee)
    .bind(Utc::now() + Duration::days(days))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let position = sqlx::query_scalar(
        "INSERT INTO time_punch_positions (tenant_id, punch_id, latitude, longitude, purge_after) \
         VALUES ($1, $2, 24.7136, 46.6753, $3) RETURNING id",
    )
    .bind(t)
    .bind(punch)
    .bind(purge_after)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    position
}

/// The Saudi day of a punch `days` from now.
async fn punch_day(db: &TestDb, days: i64) -> NaiveDate {
    sqlx::query_scalar("SELECT (($1::timestamptz) AT TIME ZONE 'Asia/Riyadh')::date")
        .bind(Utc::now() + Duration::days(days))
        .fetch_one(db.migrator())
        .await
        .unwrap()
}

/// A PENDING_APPROVAL violation of `employee` on `day`; returns its id.
async fn violation(db: &TestDb, c: &Company, employee: Uuid, day: NaiveDate) -> Uuid {
    let mut tx = owner_tenant_tx(db.migrator(), &c.tenant).await.unwrap();
    let id = sqlx::query_scalar(
        "INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, discovered_on, \
         prior_count, occurrence, penalty_kind, daily_wage, deduction_amount, investigation_notes) \
         VALUES ($1, $2, 'absence_day', $3, $3, 0, 1, 'WRITTEN_WARNING', 0, 0, 'Synthetic') RETURNING id",
    )
    .bind(c.tenant.tenant_id.as_uuid())
    .bind(employee)
    .bind(day)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn objection(db: &TestDb, c: &Company, violation: Uuid, employee: Uuid) -> Uuid {
    let mut tx = owner_tenant_tx(db.migrator(), &c.tenant).await.unwrap();
    let id = sqlx::query_scalar(
        "INSERT INTO discipline_objections (tenant_id, violation_id, employee_id, filed_by_membership_id, text, \
         objection_deadline, answer_due_on) VALUES ($1, $2, $3, $4, 'Synthetic', DATE '2027-12-31', DATE '2028-01-15') \
         RETURNING id",
    )
    .bind(c.tenant.tenant_id.as_uuid())
    .bind(violation)
    .bind(employee)
    .bind(c.owner.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

/// Ends a violation's case (it no longer holds the day by itself).
async fn close_violation(db: &TestDb, c: &Company, violation: Uuid) {
    let mut tx = owner_tenant_tx(db.migrator(), &c.tenant).await.unwrap();
    sqlx::query(
        "UPDATE discipline_violations SET status = 'CANCELLED' WHERE tenant_id = $1 AND id = $2",
    )
    .bind(c.tenant.tenant_id.as_uuid())
    .bind(violation)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn place(db: &TestDb, c: &Company, input: LegalHoldInput) -> Uuid {
    let privacy = Privacy::new(db.app_user().clone(), Arc::new(SystemClock));
    let caller = Caller {
        principal: c.owner,
        access: &RoleAccess,
    };
    holds::place(&privacy, &caller, &RequestMeta::default(), &input)
        .await
        .unwrap()
        .id
}

fn hold(employee: Uuid, source: LegalHoldSource, source_id: Option<Uuid>) -> LegalHoldInput {
    LegalHoldInput {
        employee_id: employee,
        source,
        source_id,
        reason: "Synthetic case".into(),
        until: None,
    }
}

/// One full run of the job for `c` on `today`, as app_worker; returns the deleted ids.
async fn run(db: &TestDb, c: &Company, today: NaiveDate, ledger: &MemoryLedger) -> BTreeSet<Uuid> {
    let mut deleted = BTreeSet::new();
    loop {
        let mut tx = db.app_worker().begin_tenant(&c.tenant).await.unwrap();
        let batch =
            retention::purge_batch(&mut tx, today, Utc::now(), &DisciplineOpenCases, ledger)
                .await
                .unwrap();
        tx.commit().await.unwrap();
        retention::settle(ledger, &batch).await.unwrap();
        deleted.extend(batch.deleted.iter().copied());
        if !batch.more {
            return deleted;
        }
    }
}

async fn positions(db: &TestDb, c: &Company) -> BTreeSet<Uuid> {
    let mut tx = owner_tenant_tx(db.migrator(), &c.tenant).await.unwrap();
    let ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM time_punch_positions WHERE tenant_id = $1")
            .bind(c.tenant.tenant_id.as_uuid())
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    tx.commit().await.unwrap();
    ids.into_iter().collect()
}

async fn set_retention(db: &TestDb, c: &Company, days: i64) {
    let mut tx = owner_tenant_tx(db.migrator(), &c.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) \
         VALUES ($1, 'time.punch.position.retention_days', 'integer', to_jsonb($2::int))",
    )
    .bind(c.tenant.tenant_id.as_uuid())
    .bind(i32::try_from(days).unwrap())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn only_not_held_positions_past_their_day_go_and_each_goes_to_the_ledger() {
    let db = TestDb::create().await;
    let a = company(&db).await;
    let b = company(&db).await;
    let real_today = saudi_today(&db).await;
    let today = real_today + Duration::days(100);
    let past = real_today + Duration::days(50);

    // Not held: past `purge_after` goes; a later one stays.
    let free = employee(&db, &a, "FREE").await;
    let free_past = kept_position(&db, &a, free, 20, past).await;
    let free_kept = kept_position(&db, &a, free, 90, real_today + Duration::days(150)).await;
    // Kept now under 180 days, gone once the company keeps 30 (punch day + 30 before `today`).
    let shortened = kept_position(&db, &a, free, 60, real_today + Duration::days(150)).await;

    // Held: a manual hold, a hold from a violation, a hold from an objection.
    let manual = employee(&db, &a, "MANUAL").await;
    let manual_pos = kept_position(&db, &a, manual, 20, past).await;
    let manual_hold = place(&db, &a, hold(manual, LegalHoldSource::Manual, None)).await;

    let by_violation = employee(&db, &a, "VIOL").await;
    let by_violation_pos = kept_position(&db, &a, by_violation, 20, past).await;
    let closed_case = violation(&db, &a, by_violation, real_today - Duration::days(400)).await;
    close_violation(&db, &a, closed_case).await;
    place(
        &db,
        &a,
        hold(
            by_violation,
            LegalHoldSource::DisciplineViolation,
            Some(closed_case),
        ),
    )
    .await;

    let by_objection = employee(&db, &a, "OBJ").await;
    let by_objection_pos = kept_position(&db, &a, by_objection, 20, past).await;
    let objected = violation(&db, &a, by_objection, real_today - Duration::days(400)).await;
    let grievance = objection(&db, &a, objected, by_objection).await;
    close_violation(&db, &a, objected).await;
    place(
        &db,
        &a,
        hold(
            by_objection,
            LegalHoldSource::DisciplineObjection,
            Some(grievance),
        ),
    )
    .await;

    // Held automatically: an open correction of that day, an open violation of that day.
    let corrected = employee(&db, &a, "CORR").await;
    let corrected_pos = kept_position(&db, &a, corrected, 20, past).await;
    let corrected_day = punch_day(&db, 20).await;
    let mut tx = owner_tenant_tx(db.migrator(), &a.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO time_corrections (tenant_id, employee_id, work_date, check_in_at, reason) \
         VALUES ($1, $2, $3, now(), 'Synthetic')",
    )
    .bind(a.tenant.tenant_id.as_uuid())
    .bind(corrected)
    .bind(corrected_day)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let in_case = employee(&db, &a, "CASE").await;
    let in_case_pos = kept_position(&db, &a, in_case, 20, past).await;
    let case_day = punch_day(&db, 20).await;
    violation(&db, &a, in_case, case_day).await;

    // Another company's row that would go: tenant A's run never touches it.
    let other = employee(&db, &b, "OTHER").await;
    let other_pos = kept_position(&db, &b, other, 20, past).await;

    let ledger = MemoryLedger::default();
    let deleted = run(&db, &a, today, &ledger).await;
    assert_eq!(deleted, BTreeSet::from([free_past]));
    let left = positions(&db, &a).await;
    for kept in [
        free_kept,
        shortened,
        manual_pos,
        by_violation_pos,
        by_objection_pos,
        corrected_pos,
        in_case_pos,
    ] {
        assert!(left.contains(&kept), "{kept} must be kept");
    }
    assert_eq!(positions(&db, &b).await, BTreeSet::from([other_pos]));
    assert_eq!(ledger.confirmed_record_ids(), vec![free_past]);
    assert!(
        ledger
            .intents()
            .iter()
            .all(|intent| intent.tenant_id == *a.tenant.tenant_id.as_uuid()
                && intent.table == retention::LEDGER_TABLE)
    );

    // Lifting the manual hold lets the next run delete; a lowered retention shortens the kept rows.
    let privacy = Privacy::new(db.app_user().clone(), Arc::new(SystemClock));
    let caller = Caller {
        principal: a.owner,
        access: &RoleAccess,
    };
    holds::lift(
        &privacy,
        &caller,
        &RequestMeta::default(),
        manual_hold,
        &LegalHoldLiftInput {
            reason: "Case closed".into(),
        },
    )
    .await
    .unwrap();
    set_retention(&db, &a, 30).await;
    let deleted = run(&db, &a, today, &ledger).await;
    assert_eq!(deleted, BTreeSet::from([manual_pos, shortened]));
    let mut confirmed = vec![free_past, manual_pos, shortened];
    confirmed.sort_unstable();
    assert_eq!(ledger.confirmed_record_ids(), confirmed);
    assert!(positions(&db, &a).await.contains(&free_kept));

    // The audit event of a batch carries counts only.
    let mut tx = owner_tenant_tx(db.migrator(), &a.tenant).await.unwrap();
    let audits: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT after_data FROM audit_events WHERE tenant_id = $1 AND action = 'time.punch_position.purge' ORDER BY id",
    )
    .bind(a.tenant.tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(audits.len(), 2);
    for after in &audits {
        let keys: BTreeSet<&str> = after
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            keys,
            BTreeSet::from(["deleted", "employees", "retention_days"])
        );
    }
    db.drop_database().await;
}

#[tokio::test]
async fn the_api_role_cannot_delete_positions() {
    let db = TestDb::create().await;
    let a = company(&db).await;
    let someone = employee(&db, &a, "API").await;
    let position = kept_position(&db, &a, someone, 1, saudi_today(&db).await).await;
    let mut tx = db.app_user().begin_tenant(&a.tenant).await.unwrap();
    let error = sqlx::query("DELETE FROM time_punch_positions WHERE tenant_id = $1 AND id = $2")
        .bind(a.tenant.tenant_id.as_uuid())
        .bind(position)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(
        error.as_database_error().and_then(|e| e.code()).as_deref(),
        Some("42501")
    );
    drop(tx);
    // `purge_after` more than 180 days after the day the row is written is refused (decision O3).
    let mut tx = owner_tenant_tx(db.migrator(), &a.tenant).await.unwrap();
    let error = sqlx::query(
        "UPDATE time_punch_positions SET purge_after = purge_after + 400 WHERE tenant_id = $1",
    )
    .bind(a.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap_err();
    assert_eq!(
        error.as_database_error().and_then(|e| e.code()).as_deref(),
        Some("23514")
    );
    drop(tx);
    db.drop_database().await;
}

#[tokio::test]
async fn the_export_of_an_employee_holds_his_own_punches_only() {
    let db = TestDb::create().await;
    let a = company(&db).await;
    let b = company(&db).await;
    let today = saudi_today(&db).await;
    let x = employee(&db, &a, "X").await;
    let y = employee(&db, &a, "Y").await;
    let z = employee(&db, &b, "Z").await;
    kept_position(&db, &a, x, 1, today).await;
    kept_position(&db, &a, y, 2, today).await;
    kept_position(&db, &b, z, 3, today).await;

    let mut tx = db.app_user().begin_tenant(&a.tenant).await.unwrap();
    let rows = attendance::punch_export::employee_punches(&mut tx, x)
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].location_verdict, "OUTSIDE");
    assert_eq!(rows[0].latitude.as_deref(), Some("24.7136"));
    assert_eq!(rows[0].longitude.as_deref(), Some("46.6753"));
    // Another company's employee is not visible from tenant A.
    assert!(
        attendance::punch_export::employee_punches(&mut tx, z)
            .await
            .unwrap()
            .is_empty()
    );
    tx.commit().await.unwrap();
    db.drop_database().await;
}
