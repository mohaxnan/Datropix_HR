//! Attendance month sheet (T-0149 part 1, migration 0039) beyond the generic isolation suite
//! (tests/isolation.rs covers the eight tables through TENANT_TABLES): a confirmed version never
//! changes, one current version per legal entity and month, decisions only on an open sheet, a late
//! fact recorded with its difference in one transaction and settled once, another company's ids.
//! Every test starts from the seeded company: its March 2026 sheet is confirmed as version 1 (one
//! day, one decision, one opinion, one exclusion) with one open difference on 10 March.
//! Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)] // Test helpers: a failure is a test failure.

mod common;

use std::time::Duration;

use common::{Tenant, seed_tenant};
use db::DbError;
use db::testing::TestDb;
use sqlx::PgConnection;
use uuid::Uuid;

const PRIVILEGE_OR_RLS: &str = "42501";
const FK_VIOLATION: &str = "23503";
const UNIQUE_VIOLATION: &str = "23505";
const CHECK_VIOLATION: &str = "23514";

const TABLES: [&str; 8] = [
    "time_sheets",
    "time_sheet_versions",
    "time_sheet_days",
    "time_sheet_decisions",
    "time_sheet_opinions",
    "time_sheet_exclusions",
    "time_sheet_differences",
    "time_sheet_events",
];

const REOPEN: &str = "UPDATE time_sheets SET current_version_id = NULL \
     WHERE tenant_id = $1 AND month = DATE '2026-03-01'";
/// Version 2 of the March sheet, closed through 28 March.
const VERSION_2: &str = "INSERT INTO time_sheet_versions (tenant_id, sheet_id, version_no, closed_through, policy, \
     confirmed_by_membership_id) \
     SELECT $1, id, 2, DATE '2026-03-28', '{}', $3 FROM time_sheets WHERE month = DATE '2026-03-01'";
const CONFIRM_VERSION_2: &str = "UPDATE time_sheets SET current_version_id = (SELECT id FROM time_sheet_versions \
     WHERE version_no = 2) WHERE tenant_id = $1 AND month = DATE '2026-03-01'";
/// An open sheet for April.
const APRIL: &str = "INSERT INTO time_sheets (tenant_id, legal_entity_id, month) \
     SELECT $1, id, DATE '2026-04-01' FROM legal_entities";

async fn execute(tx: &mut PgConnection, sql: &'static str, tenant: &Tenant) -> Result<u64, String> {
    sqlx::query(sql)
        .bind(tenant.id)
        .bind(tenant.user_id)
        .bind(tenant.membership_id)
        .execute(tx)
        .await
        .map(|done| done.rows_affected())
        .map_err(|error| DbError::from(error).sqlstate().unwrap_or_default())
}

/// Runs `sql` (binds `$1` tenant, `$2` user, `$3` membership of `tenant`) inside a savepoint that is
/// rolled back, and returns rows affected or the SQLSTATE; the transaction stays usable.
async fn attempt(tx: &mut PgConnection, sql: &'static str, tenant: &Tenant) -> Result<u64, String> {
    sqlx::query("SAVEPOINT attempt")
        .execute(&mut *tx)
        .await
        .unwrap();
    let result = execute(&mut *tx, sql, tenant).await;
    sqlx::query("ROLLBACK TO SAVEPOINT attempt")
        .execute(&mut *tx)
        .await
        .unwrap();
    result
}

/// Runs `sql` for real and expects it to write exactly one row.
async fn run(tx: &mut PgConnection, sql: &'static str, tenant: &Tenant) {
    assert_eq!(execute(tx, sql, tenant).await, Ok(1), "`{sql}`");
}

async fn assert_refused(tx: &mut PgConnection, sql: &'static str, tenant: &Tenant, state: &str) {
    assert_eq!(
        attempt(tx, sql, tenant).await,
        Err(state.to_owned()),
        "`{sql}`"
    );
}

#[tokio::test]
async fn no_runtime_role_can_delete_and_confirmed_rows_have_no_update() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let admin = db.admin_pool().await;
    for role in ["app_user", "app_worker"] {
        for table in TABLES {
            let (removes, updates): (bool, bool) = sqlx::query_as(
                "SELECT has_table_privilege($1, $2::regclass, 'DELETE, TRUNCATE'),
                        has_any_column_privilege($1, $2::regclass, 'UPDATE')",
            )
            .bind(role)
            .bind(table)
            .fetch_one(&admin)
            .await
            .unwrap();
            assert!(!removes, "{role} {table}: DELETE or TRUNCATE");
            let insert_only = matches!(
                table,
                "time_sheet_versions" | "time_sheet_days" | "time_sheet_events"
            );
            assert_eq!(updates, !insert_only, "{role} {table}: UPDATE");
        }
    }
    admin.close().await;

    for role_db in [db.app_user(), db.app_worker()] {
        let mut tx = role_db.begin_tenant(&a.context()).await.unwrap();
        for sql in [
            "UPDATE time_sheet_versions SET closed_through = DATE '2026-03-30' WHERE tenant_id = $1",
            "UPDATE time_sheet_days SET absence_excused = false WHERE tenant_id = $1",
            "UPDATE time_sheet_events SET kind = 'REOPENED' WHERE tenant_id = $1",
            "DELETE FROM time_sheet_days WHERE tenant_id = $1",
            "DELETE FROM time_sheet_versions WHERE tenant_id = $1",
            // The version counter belongs to the trigger.
            "UPDATE time_sheets SET version_count = 0 WHERE tenant_id = $1",
        ] {
            assert_refused(&mut tx, sql, &a, PRIVILEGE_OR_RLS).await;
        }
        tx.rollback().await.unwrap();
    }
    db.drop_database().await;
}

#[tokio::test]
async fn a_confirmed_version_never_changes_and_reopening_needs_a_new_one() {
    const DAY_IN_VERSION_1: &str = "INSERT INTO time_sheet_days (tenant_id, version_id, employee_id, work_date, status) \
         SELECT $1, v.id, e.id, DATE '2026-03-05', 'PRESENT' FROM time_sheet_versions v, employees e WHERE v.version_no = 1";
    const VERSION_1_AGAIN: &str = "UPDATE time_sheets SET current_version_id = \
         (SELECT id FROM time_sheet_versions WHERE version_no = 1) WHERE tenant_id = $1";

    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();

    // Confirmed: no day is added, and no second version starts.
    assert_refused(&mut tx, DAY_IN_VERSION_1, &a, CHECK_VIOLATION).await;
    assert_refused(&mut tx, VERSION_2, &a, CHECK_VIOLATION).await;

    // Reopened: version 1 stays closed and cannot come back; the next version is number 2.
    run(&mut tx, REOPEN, &a).await;
    assert_refused(&mut tx, DAY_IN_VERSION_1, &a, CHECK_VIOLATION).await;
    assert_refused(&mut tx, VERSION_1_AGAIN, &a, CHECK_VIOLATION).await;
    for sql in [
        "INSERT INTO time_sheet_versions (tenant_id, sheet_id, version_no, closed_through, policy, \
         confirmed_by_membership_id) SELECT $1, id, 3, DATE '2026-03-31', '{}', $3 FROM time_sheets",
        // The closing day is a day of the month.
        "INSERT INTO time_sheet_versions (tenant_id, sheet_id, version_no, closed_through, policy, \
         confirmed_by_membership_id) SELECT $1, id, 2, DATE '2026-04-01', '{}', $3 FROM time_sheets",
        // No effect on pay needs a reason.
        "INSERT INTO time_sheet_versions (tenant_id, sheet_id, version_no, closed_through, without_effect, policy, \
         confirmed_by_membership_id) SELECT $1, id, 2, DATE '2026-03-31', true, '{}', $3 FROM time_sheets",
    ] {
        assert_refused(&mut tx, sql, &a, CHECK_VIOLATION).await;
    }
    run(&mut tx, VERSION_2, &a).await;
    for sql in [
        "INSERT INTO time_sheet_days (tenant_id, version_id, employee_id, work_date, status) \
         SELECT $1, v.id, e.id, DATE '2026-03-29', 'PRESENT' FROM time_sheet_versions v, employees e WHERE v.version_no = 2",
        "INSERT INTO time_sheet_days (tenant_id, version_id, employee_id, work_date, status) \
         SELECT $1, v.id, e.id, DATE '2026-02-28', 'PRESENT' FROM time_sheet_versions v, employees e WHERE v.version_no = 2",
        // An absent day carries no minutes.
        "INSERT INTO time_sheet_days (tenant_id, version_id, employee_id, work_date, status, short_minutes) \
         SELECT $1, v.id, e.id, DATE '2026-03-05', 'ABSENT', 60 FROM time_sheet_versions v, employees e WHERE v.version_no = 2",
    ] {
        assert_refused(&mut tx, sql, &a, CHECK_VIOLATION).await;
    }
    run(
        &mut tx,
        "INSERT INTO time_sheet_days (tenant_id, version_id, employee_id, work_date, status, late_minutes) \
         SELECT $1, v.id, e.id, DATE '2026-03-04', 'PRESENT', 20 FROM time_sheet_versions v, employees e WHERE v.version_no = 2",
        &a,
    )
    .await;
    run(&mut tx, CONFIRM_VERSION_2, &a).await;
    // A confirmed sheet does not jump to another version.
    assert_refused(&mut tx, VERSION_1_AGAIN, &a, CHECK_VIOLATION).await;

    let count: i32 = sqlx::query_scalar("SELECT version_count FROM time_sheets")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(count, 2);
    let days: Vec<(i32, String)> = sqlx::query_as(
        "SELECT v.version_no, d.status FROM time_sheet_days d JOIN time_sheet_versions v ON v.id = d.version_id ORDER BY 1",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(days, [(1, "ABSENT".to_owned()), (2, "PRESENT".to_owned())]);
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn one_sheet_per_entity_and_month_pointing_at_its_own_version() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
    assert_refused(
        &mut tx,
        "INSERT INTO time_sheets (tenant_id, legal_entity_id, month) SELECT $1, id, DATE '2026-03-01' FROM legal_entities",
        &a,
        UNIQUE_VIOLATION,
    )
    .await;
    assert_refused(
        &mut tx,
        "INSERT INTO time_sheets (tenant_id, legal_entity_id, month) SELECT $1, id, DATE '2026-04-15' FROM legal_entities",
        &a,
        CHECK_VIOLATION,
    )
    .await;
    // No sheet is confirmed by a version of March. In April the trigger says it first since 0163: the same days would stand on two
    // sheets of months that follow each other. In June no day can, and the foreign key says it.
    run(&mut tx, APRIL, &a).await;
    run(
        &mut tx,
        "INSERT INTO time_sheets (tenant_id, legal_entity_id, month) SELECT $1, id, DATE '2026-06-01' FROM legal_entities",
        &a,
    )
    .await;
    for (sql, state) in [
        (
            "UPDATE time_sheets SET current_version_id = (SELECT id FROM time_sheet_versions) \
             WHERE tenant_id = $1 AND month = DATE '2026-04-01'",
            CHECK_VIOLATION,
        ),
        (
            "UPDATE time_sheets SET current_version_id = (SELECT id FROM time_sheet_versions) \
             WHERE tenant_id = $1 AND month = DATE '2026-06-01'",
            FK_VIOLATION,
        ),
    ] {
        assert_refused(&mut tx, sql, &a, state).await;
    }
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn decisions_opinions_and_exclusions_change_only_while_the_sheet_is_open() {
    const DECIDE: &str = "INSERT INTO time_sheet_decisions (tenant_id, sheet_id, employee_id, work_date, item, decision, \
         facts, decided_by_membership_id) \
         SELECT $1, s.id, e.id, DATE '2026-03-04', 'ABSENCE', 'CONFIRMED', '{}', $3 FROM time_sheets s, employees e";
    const END_DECISION: &str = "UPDATE time_sheet_decisions SET ended_at = now(), ended_by_membership_id = $3 \
         WHERE tenant_id = $1 AND decision = 'EXCUSED'";
    const EXCLUDE: &str = "INSERT INTO time_sheet_exclusions (tenant_id, sheet_id, employee_id, reason, \
         excluded_by_membership_id) SELECT $1, s.id, e.id, 'Synthetic', $3 FROM time_sheets s, employees e";
    const END_EXCLUSION: &str = "UPDATE time_sheet_exclusions SET ended_at = now(), ended_by_membership_id = $3 \
         WHERE tenant_id = $1 AND reason = 'Seed'";
    const CHANGE_OPINION: &str =
        "UPDATE time_sheet_opinions SET opinion = 'DID_NOT_ATTEND' WHERE tenant_id = $1";

    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
    for sql in [DECIDE, END_DECISION, EXCLUDE, END_EXCLUSION, CHANGE_OPINION] {
        assert_refused(&mut tx, sql, &a, CHECK_VIOLATION).await;
    }

    run(&mut tx, REOPEN, &a).await;
    run(&mut tx, CHANGE_OPINION, &a).await;
    // One in force per exception (and per excluded person): the first is undone before the second.
    assert_refused(&mut tx, DECIDE, &a, UNIQUE_VIOLATION).await;
    run(&mut tx, END_DECISION, &a).await;
    run(&mut tx, DECIDE, &a).await;
    assert_refused(&mut tx, EXCLUDE, &a, UNIQUE_VIOLATION).await;
    run(&mut tx, END_EXCLUSION, &a).await;
    run(&mut tx, EXCLUDE, &a).await;
    // An undone row never comes back.
    for sql in [
        "UPDATE time_sheet_decisions SET ended_at = NULL, ended_by_membership_id = NULL \
         WHERE tenant_id = $1 AND decision = 'EXCUSED'",
        "UPDATE time_sheet_exclusions SET ended_at = NULL, ended_by_membership_id = NULL \
         WHERE tenant_id = $1 AND reason = 'Seed'",
    ] {
        assert_refused(&mut tx, sql, &a, CHECK_VIOLATION).await;
    }
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

/// (item, decision, computed minutes, accepted minutes, reason, taken by the database)
type Case = (
    &'static str,
    &'static str,
    Option<i32>,
    Option<i32>,
    Option<&'static str>,
    bool,
);

#[tokio::test]
async fn a_decision_fits_its_item_and_gives_a_reason_when_one_is_needed() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
    run(&mut tx, REOPEN, &a).await;
    let cases: [Case; 17] = [
        ("ABSENCE", "CONFIRMED", None, None, None, true),
        ("ABSENCE", "EXCUSED", None, None, None, false),
        ("ABSENCE", "EXCUSED", None, None, Some("Synthetic"), true),
        ("ABSENCE", "KEPT", None, None, None, false),
        ("MISSING_PUNCH", "KEPT", None, None, None, true),
        ("OVERTIME", "ACCEPTED", Some(90), Some(90), None, true),
        ("OVERTIME", "ACCEPTED", Some(90), Some(60), None, false),
        (
            "OVERTIME",
            "ACCEPTED",
            Some(90),
            Some(60),
            Some("Synthetic"),
            true,
        ),
        (
            "OVERTIME",
            "ACCEPTED",
            Some(90),
            Some(120),
            Some("Synthetic"),
            false,
        ),
        ("OVERTIME", "ACCEPTED", Some(90), None, None, false),
        ("OVERTIME", "ACCEPTED", None, Some(60), None, false),
        ("OVERTIME", "REFUSED", Some(90), None, None, false),
        (
            "OVERTIME",
            "REFUSED",
            Some(90),
            None,
            Some("Synthetic"),
            true,
        ),
        (
            "OVERTIME",
            "REFUSED",
            Some(90),
            Some(90),
            Some("Synthetic"),
            false,
        ),
        (
            "NO_PATTERN",
            "NOT_A_WORK_DAY",
            None,
            None,
            Some("Synthetic"),
            true,
        ),
        ("POLICY", "WAIVED", None, None, None, false),
        ("POLICY", "WAIVED", None, None, Some("Synthetic"), true),
    ];
    for (item, decision, computed, accepted, reason, ok) in cases {
        sqlx::query("SAVEPOINT attempt")
            .execute(&mut *tx)
            .await
            .unwrap();
        let outcome = sqlx::query(
            "INSERT INTO time_sheet_decisions (tenant_id, sheet_id, employee_id, work_date, item, decision, \
             computed_minutes, accepted_minutes, reason, facts, decided_by_membership_id) \
             SELECT $1, s.id, e.id, DATE '2026-03-12', $2, $3, $4, $5, $6, '{}', $7 FROM time_sheets s, employees e",
        )
        .bind(a.id)
        .bind(item)
        .bind(decision)
        .bind(computed)
        .bind(accepted)
        .bind(reason)
        .bind(a.membership_id)
        .execute(&mut *tx)
        .await
        .map(|done| done.rows_affected())
        .map_err(|error| DbError::from(error).sqlstate().unwrap_or_default());
        sqlx::query("ROLLBACK TO SAVEPOINT attempt")
            .execute(&mut *tx)
            .await
            .unwrap();
        let expected = if ok {
            Ok(1)
        } else {
            Err(CHECK_VIOLATION.to_owned())
        };
        assert_eq!(
            outcome, expected,
            "{item} {decision} {computed:?} {accepted:?} {reason:?}"
        );
    }
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

/// Rows of (late punches, differences) on 17 March.
async fn late_fact_rows(db: &TestDb, tenant: &Tenant) -> (i64, i64) {
    let mut tx = db.app_user().begin_tenant(&tenant.context()).await.unwrap();
    let counts = sqlx::query_as(
        "SELECT (SELECT count(*) FROM time_punches WHERE note = 'Synthetic late punch'), \
                (SELECT count(*) FROM time_sheet_differences WHERE work_date = DATE '2026-03-17')",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    counts
}

#[tokio::test]
async fn a_late_fact_and_its_difference_are_one_transaction() {
    const PUNCH: &str = "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source, note) \
         SELECT $1, id, TIMESTAMPTZ '2026-03-17 05:00Z', 'IN', 'MANUAL', 'Synthetic late punch' FROM employees";
    const DIFFERENCE: &str = "INSERT INTO time_sheet_differences (tenant_id, version_id, employee_id, work_date, cause, \
         day_before, day_after) \
         SELECT $1, s.current_version_id, e.id, DATE '2026-03-17', 'PUNCH', '{\"status\": \"ABSENT\"}', \
         '{\"status\": \"PRESENT\"}' FROM time_sheets s, employees e";
    /// How a writer records another late fact about the same day.
    const AGAIN: &str = "INSERT INTO time_sheet_differences (tenant_id, version_id, employee_id, work_date, cause, \
         day_after) \
         SELECT $1, s.current_version_id, e.id, DATE '2026-03-17', 'LEAVE', '{\"status\": \"ON_LEAVE\"}' \
         FROM time_sheets s, employees e \
         ON CONFLICT (tenant_id, employee_id, work_date) WHERE status = 'PENDING' \
         DO UPDATE SET cause = EXCLUDED.cause, day_after = EXCLUDED.day_after";

    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;

    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
    run(&mut tx, PUNCH, &a).await;
    run(&mut tx, DIFFERENCE, &a).await;
    tx.rollback().await.unwrap();
    assert_eq!(late_fact_rows(&db, &a).await, (0, 0));

    // The worker applies approved corrections, so it can do the same.
    let mut tx = db.app_worker().begin_tenant(&a.context()).await.unwrap();
    run(&mut tx, PUNCH, &a).await;
    run(&mut tx, DIFFERENCE, &a).await;
    tx.commit().await.unwrap();
    assert_eq!(late_fact_rows(&db, &a).await, (1, 1));

    // One open difference per day: a second fact updates it and keeps what was paid.
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
    assert_refused(&mut tx, DIFFERENCE, &a, UNIQUE_VIOLATION).await;
    run(&mut tx, AGAIN, &a).await;
    let (cause, before, after): (String, String, String) = sqlx::query_as(
        "SELECT cause, day_before->>'status', day_after->>'status' FROM time_sheet_differences \
         WHERE work_date = DATE '2026-03-17'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(
        (cause.as_str(), before.as_str(), after.as_str()),
        ("LEAVE", "ABSENT", "ON_LEAVE")
    );

    // A day of another month, and a version that is no longer in force, take no difference.
    assert_refused(
        &mut tx,
        "INSERT INTO time_sheet_differences (tenant_id, version_id, employee_id, work_date, cause, day_after) \
         SELECT $1, s.current_version_id, e.id, DATE '2026-04-01', 'PUNCH', '{}' FROM time_sheets s, employees e",
        &a,
        CHECK_VIOLATION,
    )
    .await;
    run(&mut tx, REOPEN, &a).await;
    assert_refused(
        &mut tx,
        "INSERT INTO time_sheet_differences (tenant_id, version_id, employee_id, work_date, cause, day_after) \
         SELECT $1, v.id, e.id, DATE '2026-03-18', 'PUNCH', '{}' FROM time_sheet_versions v, employees e",
        &a,
        CHECK_VIOLATION,
    )
    .await;
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn a_difference_is_settled_once_into_an_open_later_sheet() {
    const ADD_TO_APRIL: &str = "UPDATE time_sheet_differences SET status = 'ADDED', decided_by_membership_id = $3, \
         decided_at = now(), settled_sheet_id = (SELECT id FROM time_sheets WHERE month = DATE '2026-04-01') \
         WHERE tenant_id = $1";

    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
    run(&mut tx, APRIL, &a).await;
    run(
        &mut tx,
        "INSERT INTO time_sheets (tenant_id, legal_entity_id, month) SELECT $1, id, DATE '2026-02-01' FROM legal_entities",
        &a,
    )
    .await;
    for sql in [
        // No reason; nobody named; no target; the confirmed March sheet; an earlier sheet.
        "UPDATE time_sheet_differences SET status = 'IGNORED', decided_by_membership_id = $3, decided_at = now() \
         WHERE tenant_id = $1",
        "UPDATE time_sheet_differences SET status = 'IGNORED', reason = 'Synthetic', decided_at = now() WHERE tenant_id = $1",
        "UPDATE time_sheet_differences SET status = 'ADDED', decided_by_membership_id = $3, decided_at = now() \
         WHERE tenant_id = $1",
        "UPDATE time_sheet_differences SET status = 'ADDED', decided_by_membership_id = $3, decided_at = now(), \
         settled_sheet_id = (SELECT id FROM time_sheets WHERE month = DATE '2026-03-01') WHERE tenant_id = $1",
        "UPDATE time_sheet_differences SET status = 'ADDED', decided_by_membership_id = $3, decided_at = now(), \
         settled_sheet_id = (SELECT id FROM time_sheets WHERE month = DATE '2026-02-01') WHERE tenant_id = $1",
    ] {
        assert_refused(&mut tx, sql, &a, CHECK_VIOLATION).await;
    }
    run(&mut tx, ADD_TO_APRIL, &a).await;
    for sql in [
        ADD_TO_APRIL,
        "UPDATE time_sheet_differences SET status = 'IGNORED', reason = 'Synthetic', settled_sheet_id = NULL \
         WHERE tenant_id = $1",
        "UPDATE time_sheet_differences SET status = 'PENDING', settled_sheet_id = NULL, decided_at = NULL, \
         decided_by_membership_id = NULL WHERE tenant_id = $1",
        "UPDATE time_sheet_differences SET day_after = '{}' WHERE tenant_id = $1",
    ] {
        assert_refused(&mut tx, sql, &a, CHECK_VIOLATION).await;
    }
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn another_companys_sheet_is_invisible_and_cannot_be_used() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let b = seed_tenant(&db, "b").await;
    let admin = db.admin_pool().await;
    let (sheet, version): (Uuid, Uuid) =
        sqlx::query_as("SELECT id, current_version_id FROM time_sheets WHERE tenant_id = $1")
            .bind(b.id)
            .fetch_one(&admin)
            .await
            .unwrap();
    admin.close().await;

    for role_db in [db.app_user(), db.app_worker()] {
        let mut tx = role_db.begin_tenant(&a.context()).await.unwrap();
        let visible: i64 = sqlx::query_scalar(
            "SELECT (SELECT count(*) FROM time_sheets WHERE id = $1) \
                  + (SELECT count(*) FROM time_sheet_versions WHERE id = $2) \
                  + (SELECT count(*) FROM time_sheet_days WHERE version_id = $2)",
        )
        .bind(sheet)
        .bind(version)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(visible, 0);
        let reopened =
            sqlx::query("UPDATE time_sheets SET current_version_id = NULL WHERE id = $1")
                .bind(sheet)
                .execute(&mut *tx)
                .await
                .unwrap();
        assert_eq!(reopened.rows_affected(), 0);

        // With A's own tenant id and B's parent: the same foreign-key error as for an unknown id.
        for (parent, sql) in [
            (
                sheet,
                "INSERT INTO time_sheet_decisions (tenant_id, sheet_id, employee_id, work_date, item, decision, facts, \
                 decided_by_membership_id) \
                 SELECT $1, $2, id, DATE '2026-03-04', 'ABSENCE', 'CONFIRMED', '{}', $3 FROM employees",
            ),
            (
                version,
                "INSERT INTO time_sheet_days (tenant_id, version_id, employee_id, work_date, status) \
                 SELECT $1, $2, id, DATE '2026-03-05', 'PRESENT' FROM employees",
            ),
            (
                version,
                "INSERT INTO time_sheet_differences (tenant_id, version_id, employee_id, work_date, cause, day_after) \
                 SELECT $1, $2, id, DATE '2026-03-18', 'PUNCH', '{}' FROM employees",
            ),
        ] {
            for id in [parent, Uuid::now_v7()] {
                sqlx::query("SAVEPOINT attempt")
                    .execute(&mut *tx)
                    .await
                    .unwrap();
                let error = sqlx::query(sql)
                    .bind(a.id)
                    .bind(id)
                    .bind(a.membership_id)
                    .execute(&mut *tx)
                    .await
                    .unwrap_err();
                assert_eq!(
                    DbError::from(error).sqlstate().as_deref(),
                    Some(FK_VIOLATION),
                    "`{sql}`"
                );
                sqlx::query("ROLLBACK TO SAVEPOINT attempt")
                    .execute(&mut *tx)
                    .await
                    .unwrap();
            }
        }
        tx.rollback().await.unwrap();
    }
    db.drop_database().await;
}

/// A decision that arrives while the sheet is being confirmed waits, then is refused: it would
/// otherwise look accepted but be missing from the stored version.
#[tokio::test]
async fn a_decision_waits_for_a_running_confirmation_and_is_refused() {
    const DECIDE: &str = "INSERT INTO time_sheet_decisions (tenant_id, sheet_id, employee_id, work_date, item, decision, \
         facts, decided_by_membership_id) \
         SELECT $1, s.id, e.id, DATE '2026-03-12', 'ABSENCE', 'CONFIRMED', '{}', $3 FROM time_sheets s, employees e";

    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
    run(&mut tx, REOPEN, &a).await;
    tx.commit().await.unwrap();

    let mut confirming = db.app_user().begin_tenant(&a.context()).await.unwrap();
    run(&mut confirming, VERSION_2, &a).await;
    let mut deciding = db.app_worker().begin_tenant(&a.context()).await.unwrap();
    let ((), decided) = tokio::join!(
        async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            run(&mut confirming, CONFIRM_VERSION_2, &a).await;
            confirming.commit().await.unwrap();
        },
        execute(&mut deciding, DECIDE, &a),
    );
    assert_eq!(decided, Err(CHECK_VIOLATION.to_owned()));
    deciding.rollback().await.unwrap();
    db.drop_database().await;
}

// --- migration 0042 -------------------------------------------------------------------------------

/// A version is written and confirmed in one transaction: left alone it would keep its number and
/// block the month.
#[tokio::test]
async fn a_version_without_its_confirmation_is_refused_at_commit() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
    run(&mut tx, REOPEN, &a).await;
    tx.commit().await.unwrap();

    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
    run(&mut tx, VERSION_2, &a).await;
    let state = sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
        .execute(&mut *tx)
        .await
        .map_err(|error| DbError::from(error).sqlstate().unwrap_or_default())
        .unwrap_err();
    assert_eq!(state, CHECK_VIOLATION);
    tx.rollback().await.unwrap();
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
    run(&mut tx, VERSION_2, &a).await;
    assert!(tx.commit().await.is_err(), "the commit itself is refused");

    // Written and confirmed together: kept.
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
    run(&mut tx, VERSION_2, &a).await;
    run(&mut tx, CONFIRM_VERSION_2, &a).await;
    tx.commit().await.unwrap();
    db.drop_database().await;
}

/// Another request never adds a day: it cannot see the version before the commit, and after it the
/// version is confirmed.
#[tokio::test]
async fn no_day_enters_a_version_from_a_parallel_request() {
    const DAY: &str = "INSERT INTO time_sheet_days (tenant_id, version_id, employee_id, work_date, status) \
         SELECT $1, $2, id, DATE '2026-03-06', 'PRESENT' FROM employees";
    async fn add(tx: &mut PgConnection, tenant: &Tenant, version: Uuid) -> String {
        let error = sqlx::query(DAY)
            .bind(tenant.id)
            .bind(version)
            .execute(tx)
            .await
            .unwrap_err();
        DbError::from(error).sqlstate().unwrap_or_default()
    }

    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
    run(&mut tx, REOPEN, &a).await;
    tx.commit().await.unwrap();

    let mut confirming = db.app_user().begin_tenant(&a.context()).await.unwrap();
    run(&mut confirming, VERSION_2, &a).await;
    let version: Uuid =
        sqlx::query_scalar("SELECT id FROM time_sheet_versions WHERE version_no = 2")
            .fetch_one(&mut *confirming)
            .await
            .unwrap();
    let mut other = db.app_worker().begin_tenant(&a.context()).await.unwrap();
    assert_eq!(add(&mut other, &a, version).await, FK_VIOLATION);
    other.rollback().await.unwrap();
    run(&mut confirming, CONFIRM_VERSION_2, &a).await;
    confirming.commit().await.unwrap();
    let mut other = db.app_worker().begin_tenant(&a.context()).await.unwrap();
    assert_eq!(add(&mut other, &a, version).await, CHECK_VIOLATION);
    other.rollback().await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn the_history_says_only_what_happened() {
    const CONFIRMED_1: &str = "INSERT INTO time_sheet_events (tenant_id, sheet_id, kind, version_id, actor_membership_id) \
         SELECT $1, sheet_id, 'CONFIRMED', id, $3 FROM time_sheet_versions WHERE version_no = 1";
    const REOPENED_1: &str = "INSERT INTO time_sheet_events (tenant_id, sheet_id, kind, version_id, actor_membership_id, \
         reason) SELECT $1, sheet_id, 'REOPENED', id, $3, 'Synthetic reason' FROM time_sheet_versions WHERE version_no = 1";

    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
    // The seed wrote the confirmation of version 1 already; the sheet was not reopened.
    assert_refused(&mut tx, CONFIRMED_1, &a, UNIQUE_VIOLATION).await;
    assert_refused(&mut tx, REOPENED_1, &a, CHECK_VIOLATION).await;
    run(&mut tx, REOPEN, &a).await;
    assert_refused(&mut tx, CONFIRMED_1, &a, CHECK_VIOLATION).await;
    run(&mut tx, REOPENED_1, &a).await;
    assert_refused(&mut tx, REOPENED_1, &a, UNIQUE_VIOLATION).await;
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn a_difference_is_added_only_to_a_sheet_of_the_same_legal_entity() {
    const ADD: &str = "UPDATE time_sheet_differences SET status = 'ADDED', decided_by_membership_id = $3, \
         decided_at = now(), settled_sheet_id = (SELECT id FROM time_sheets WHERE month = DATE '2026-04-01') \
         WHERE tenant_id = $1";

    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
    run(
        &mut tx,
        "WITH other AS (INSERT INTO legal_entities (tenant_id, name_ar, name_en) \
         VALUES ($1, 'منشأة', 'Synthetic other') RETURNING id) \
         INSERT INTO time_sheets (tenant_id, legal_entity_id, month) SELECT $1, id, DATE '2026-04-01' FROM other",
        &a,
    )
    .await;
    assert_refused(&mut tx, ADD, &a, CHECK_VIOLATION).await;
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

/// d415-2: after a reopening nothing is settled or changed about the old version; closing is allowed.
#[tokio::test]
async fn a_difference_is_settled_only_while_its_version_is_in_force() {
    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
    run(&mut tx, APRIL, &a).await;
    run(&mut tx, REOPEN, &a).await;
    for sql in [
        "UPDATE time_sheet_differences SET status = 'ADDED', decided_by_membership_id = $3, decided_at = now(), \
         settled_sheet_id = (SELECT id FROM time_sheets WHERE month = DATE '2026-04-01') WHERE tenant_id = $1",
        "UPDATE time_sheet_differences SET status = 'IGNORED', reason = 'Synthetic', decided_by_membership_id = $3, \
         decided_at = now() WHERE tenant_id = $1",
        "UPDATE time_sheet_differences SET day_after = '{}' WHERE tenant_id = $1",
    ] {
        assert_refused(&mut tx, sql, &a, CHECK_VIOLATION).await;
    }
    run(
        &mut tx,
        "UPDATE time_sheet_differences SET status = 'VOID', decided_at = now() WHERE tenant_id = $1",
        &a,
    )
    .await;
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

/// d415-3: the mark of the judged later days is set only to the version in force.
#[tokio::test]
async fn the_mark_of_later_days_never_goes_back() {
    const MARK: &str =
        "UPDATE time_sheets SET later_days_version_id = current_version_id WHERE tenant_id = $1";
    const EMPTY: &str = "UPDATE time_sheets SET later_days_version_id = NULL WHERE tenant_id = $1";
    const MARK_1: &str = "UPDATE time_sheets SET later_days_version_id = \
         (SELECT id FROM time_sheet_versions WHERE version_no = 1) WHERE tenant_id = $1";

    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
    run(&mut tx, REOPEN, &a).await;
    assert_refused(&mut tx, MARK_1, &a, CHECK_VIOLATION).await;
    run(&mut tx, VERSION_2, &a).await;
    run(&mut tx, CONFIRM_VERSION_2, &a).await;
    assert_refused(&mut tx, MARK_1, &a, CHECK_VIOLATION).await;
    run(&mut tx, MARK, &a).await;
    assert_refused(&mut tx, MARK_1, &a, CHECK_VIOLATION).await;
    assert_refused(&mut tx, EMPTY, &a, CHECK_VIOLATION).await;
    // It stays on version 2 while the sheet is open again.
    run(&mut tx, REOPEN, &a).await;
    assert_refused(&mut tx, EMPTY, &a, CHECK_VIOLATION).await;
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

/// q415-1: two sheets of one month (somebody worked for two legal entities) never hold the same day
/// of the same person in force.
#[tokio::test]
async fn a_day_of_a_person_is_in_force_on_one_sheet_only() {
    const CONFIRM: &str = "UPDATE time_sheets s SET current_version_id = v.id FROM time_sheet_versions v, legal_entities l \
         WHERE s.tenant_id = $1 AND v.sheet_id = s.id AND l.id = s.legal_entity_id AND l.name_en = 'Synthetic other'";
    const SAME_DAY: &str = "INSERT INTO time_sheet_days (tenant_id, version_id, employee_id, work_date, status) \
         SELECT $1, v.id, d.employee_id, d.work_date, 'PRESENT' FROM time_sheet_days d, time_sheet_versions v \
         JOIN time_sheets s ON s.id = v.sheet_id JOIN legal_entities l ON l.id = s.legal_entity_id \
         WHERE l.name_en = 'Synthetic other'";
    const NEXT_DAY: &str = "INSERT INTO time_sheet_days (tenant_id, version_id, employee_id, work_date, status) \
         SELECT $1, v.id, d.employee_id, d.work_date + 1, 'PRESENT' FROM time_sheet_days d, time_sheet_versions v \
         JOIN time_sheets s ON s.id = v.sheet_id JOIN legal_entities l ON l.id = s.legal_entity_id \
         WHERE l.name_en = 'Synthetic other'";

    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    for (day, expected) in [
        (NEXT_DAY, Ok(1)),
        (SAME_DAY, Err(CHECK_VIOLATION.to_owned())),
    ] {
        let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
        run(
            &mut tx,
            "WITH other AS (INSERT INTO legal_entities (tenant_id, name_ar, name_en) \
             VALUES ($1, 'منشأة', 'Synthetic other') RETURNING id) \
             INSERT INTO time_sheets (tenant_id, legal_entity_id, month) SELECT $1, id, DATE '2026-03-01' FROM other",
            &a,
        )
        .await;
        run(
            &mut tx,
            "INSERT INTO time_sheet_versions (tenant_id, sheet_id, version_no, closed_through, policy, \
             confirmed_by_membership_id) SELECT $1, s.id, 1, DATE '2026-03-31', '{}', $3 FROM time_sheets s \
             WHERE s.current_version_id IS NULL",
            &a,
        )
        .await;
        run(&mut tx, day, &a).await;
        assert_eq!(attempt(&mut tx, CONFIRM, &a).await, expected);
        tx.rollback().await.unwrap();
    }
    db.drop_database().await;
}

/// d415c-6: the same guard when the two sheets are confirmed at the same moment. The second waits for
/// the first, then sees its days.
#[tokio::test]
async fn two_sheets_confirmed_at_once_never_share_a_day() {
    const OTHER: &str = "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic other')";
    const SHEETS: &str = "INSERT INTO time_sheets (tenant_id, legal_entity_id, month) \
         SELECT $1, id, DATE '2026-05-01' FROM legal_entities";
    const VERSION: &str = "INSERT INTO time_sheet_versions (tenant_id, sheet_id, version_no, closed_through, policy, \
         confirmed_by_membership_id) SELECT $1, s.id, 1, DATE '2026-05-31', '{}', $3 FROM time_sheets s \
         JOIN legal_entities l ON l.id = s.legal_entity_id \
         WHERE s.month = DATE '2026-05-01' AND l.name_en IS DISTINCT FROM 'Synthetic other'";
    const OTHER_VERSION: &str = "INSERT INTO time_sheet_versions (tenant_id, sheet_id, version_no, closed_through, policy, \
         confirmed_by_membership_id) SELECT $1, s.id, 1, DATE '2026-05-31', '{}', $3 FROM time_sheets s \
         JOIN legal_entities l ON l.id = s.legal_entity_id \
         WHERE s.month = DATE '2026-05-01' AND l.name_en = 'Synthetic other'";
    // Each transaction sees only its own version. The person is the one of the seeded March day.
    const DAY: &str = "INSERT INTO time_sheet_days (tenant_id, version_id, employee_id, work_date, status) \
         SELECT $1, v.id, d.employee_id, DATE '2026-05-04', 'PRESENT' FROM time_sheet_days d, time_sheet_versions v \
         JOIN time_sheets s ON s.id = v.sheet_id \
         WHERE s.month = DATE '2026-05-01' AND d.work_date = DATE '2026-03-04'";
    const NEXT_DAY: &str = "INSERT INTO time_sheet_days (tenant_id, version_id, employee_id, work_date, status) \
         SELECT $1, v.id, d.employee_id, DATE '2026-05-05', 'PRESENT' FROM time_sheet_days d, time_sheet_versions v \
         JOIN time_sheets s ON s.id = v.sheet_id \
         WHERE s.month = DATE '2026-05-01' AND d.work_date = DATE '2026-03-04'";
    const CONFIRM: &str = "UPDATE time_sheets s SET current_version_id = v.id FROM time_sheet_versions v \
         WHERE s.tenant_id = $1 AND v.sheet_id = s.id AND s.month = DATE '2026-05-01'";

    for (day, expected) in [(DAY, Err(CHECK_VIOLATION.to_owned())), (NEXT_DAY, Ok(1))] {
        let db = TestDb::create().await;
        let a = seed_tenant(&db, "a").await;
        let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
        run(&mut tx, OTHER, &a).await;
        assert_eq!(execute(&mut tx, SHEETS, &a).await, Ok(2));
        tx.commit().await.unwrap();

        let mut one = db.app_user().begin_tenant(&a.context()).await.unwrap();
        let mut two = db.app_user().begin_tenant(&a.context()).await.unwrap();
        run(&mut one, VERSION, &a).await;
        run(&mut one, DAY, &a).await;
        run(&mut two, OTHER_VERSION, &a).await;
        run(&mut two, day, &a).await;
        run(&mut one, CONFIRM, &a).await;
        {
            let mut second = Box::pin(execute(&mut two, CONFIRM, &a));
            let early = tokio::time::timeout(Duration::from_millis(500), &mut second).await;
            assert!(early.is_err(), "it waits for the first");
            one.commit().await.unwrap();
            assert_eq!(second.await, expected);
        }
        if expected.is_ok() {
            two.commit().await.unwrap();
        } else {
            two.rollback().await.unwrap();
        }
        db.drop_database().await;
    }
}

/// T-0288 S2d: who was paid without a sheet is written beside its version in force, never changed, and not beside a version that was opened.
#[tokio::test]
async fn who_was_paid_without_a_sheet_stands_beside_the_version_in_force() {
    const NEWEST: &str = "INSERT INTO time_sheet_unpaid_people (tenant_id, version_id, employee_id) \
         SELECT $1, v.id, d.employee_id FROM time_sheet_versions v, time_sheet_days d \
         WHERE v.tenant_id = $1 ORDER BY v.version_no DESC LIMIT 1";

    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    for role in [db.app_user(), db.app_worker()] {
        let mut tx = role.begin_tenant(&a.context()).await.unwrap();
        for change in [
            "UPDATE time_sheet_unpaid_people SET employee_id = employee_id WHERE tenant_id = $1",
            "DELETE FROM time_sheet_unpaid_people WHERE tenant_id = $1",
        ] {
            assert_refused(&mut tx, change, &a, PRIVILEGE_OR_RLS).await;
        }
        run(&mut tx, REOPEN, &a).await;
        assert_refused(&mut tx, NEWEST, &a, CHECK_VIOLATION).await;
        run(&mut tx, VERSION_2, &a).await;
        assert_refused(&mut tx, NEWEST, &a, CHECK_VIOLATION).await;
        run(&mut tx, CONFIRM_VERSION_2, &a).await;
        run(&mut tx, NEWEST, &a).await;
        tx.rollback().await.unwrap();
    }
    db.drop_database().await;
}

/// T-0288 S2d: whom a run pays without attendance is said before it is sent.
#[tokio::test]
async fn whom_a_run_pays_without_attendance_stays_once_it_was_sent() {
    const NEW_RUN: &str = "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
         SELECT $1, id, DATE '2031-05-01', DATE '2031-05-31' FROM legal_entities LIMIT 1";
    const YES: &str = "UPDATE payroll_runs SET attendance_accepted_at = now(), attendance_accepted_by_membership_id = $3, \
         attendance_accepted_people = 2, attendance_accepted_check = 'a mark' \
         WHERE tenant_id = $1 AND period_start = DATE '2031-05-01'";
    const NO: &str = "UPDATE payroll_runs SET attendance_accepted_at = NULL, attendance_accepted_by_membership_id = NULL, \
         attendance_accepted_people = NULL, attendance_accepted_check = NULL \
         WHERE tenant_id = $1 AND period_start = DATE '2031-05-01'";
    const HALF: &str = "UPDATE payroll_runs SET attendance_accepted_check = NULL \
         WHERE tenant_id = $1 AND period_start = DATE '2031-05-01'";
    const CALCULATED: &str = "UPDATE payroll_runs SET status = 'CALCULATED', calculated_at = now() \
         WHERE tenant_id = $1 AND period_start = DATE '2031-05-01'";
    const SENT: &str = "UPDATE payroll_runs SET status = 'REVIEWED', reviewed_at = now() \
         WHERE tenant_id = $1 AND period_start = DATE '2031-05-01'";

    let db = TestDb::create().await;
    let a = seed_tenant(&db, "a").await;
    let mut tx = db.app_user().begin_tenant(&a.context()).await.unwrap();
    for step in [NEW_RUN, YES, NO, CALCULATED, YES] {
        run(&mut tx, step, &a).await;
    }
    assert_refused(&mut tx, HALF, &a, CHECK_VIOLATION).await;
    run(&mut tx, SENT, &a).await;
    assert_refused(&mut tx, NO, &a, CHECK_VIOLATION).await;
    // Sent back, it is calculated again.
    for step in [CALCULATED, NO] {
        run(&mut tx, step, &a).await;
    }
    tx.rollback().await.unwrap();
    db.drop_database().await;
}
