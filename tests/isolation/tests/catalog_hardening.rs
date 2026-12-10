//! I-SQL-8 catalog hardening and I-SQL-11 (static half: UUID ids, no shared counters), with
//! canaries for each rule. The role-membership canary changes CLUSTER-wide roles, so it lives in
//! tests/role_canary.rs (its own test binary: nothing runs in parallel with it).
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use db::testing::TestDb;
use isolation_tests::catalog::{sql8_problems, sql11_problems};
use sqlx::PgPool;

fn assert_reported(problems: &[String], needles: &[&str]) {
    for needle in needles {
        assert!(
            problems.iter().any(|p| p.contains(needle)),
            "the check must report `{needle}`; it reported:\n{}",
            problems.join("\n")
        );
    }
}

/// A migrated database with `migrator_ddl` applied as app_migrator and `admin_ddl` as superuser.
async fn broken(migrator_ddl: &'static str, admin_ddl: &'static str) -> (TestDb, PgPool) {
    let db = TestDb::create().await;
    if !migrator_ddl.is_empty() {
        sqlx::raw_sql(migrator_ddl)
            .execute(db.migrator())
            .await
            .expect("canary migration applies");
    }
    let admin = db.admin_pool().await;
    if !admin_ddl.is_empty() {
        sqlx::raw_sql(admin_ddl)
            .execute(&admin)
            .await
            .expect("canary admin change applies");
    }
    (db, admin)
}

async fn done(db: TestDb, admin: PgPool) {
    admin.close().await;
    db.drop_database().await;
}

#[tokio::test]
async fn sql8_and_sql11_hold_on_the_real_migrations() {
    let db = TestDb::create().await;
    let admin = db.admin_pool().await;
    let mut problems = sql8_problems(&admin).await;
    problems.extend(sql11_problems(&admin).await);
    assert!(
        problems.is_empty(),
        "catalog hardening problems:\n{}",
        problems.join("\n")
    );
    done(db, admin).await;
}

#[tokio::test]
async fn canary_policy_using_true_without_with_check_and_not_forced() {
    let (db, admin) = broken(
        "DROP POLICY tenant_isolation ON legal_entities;
         CREATE POLICY tenant_isolation ON legal_entities USING (true);
         DROP POLICY tenant_isolation ON feature_flags;
         CREATE POLICY tenant_isolation ON feature_flags
             USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
         ALTER TABLE tenant_settings NO FORCE ROW LEVEL SECURITY;
         ALTER TABLE roles DISABLE ROW LEVEL SECURITY;
         CREATE POLICY qa_extra ON jobs FOR SELECT USING (true);",
        "",
    )
    .await;
    assert_reported(
        &sql8_problems(&admin).await,
        &[
            "public.legal_entities: tenant_isolation USING is Some(\"true\")",
            "public.feature_flags: tenant_isolation WITH CHECK is None",
            "public.tenant_settings: ROW LEVEL SECURITY not FORCED",
            "public.roles: ROW LEVEL SECURITY not ENABLED",
            "public.jobs.qa_extra: extra policy",
        ],
    );
    done(db, admin).await;
}

#[tokio::test]
async fn canary_unique_without_tenant_id_view_without_invoker_and_matview_over_tenant_table() {
    let (db, admin) = broken(
        "CREATE UNIQUE INDEX qa_leaky_unique ON legal_entities (name_en);
         CREATE VIEW qa_leaky_view AS SELECT id, name_en FROM legal_entities;
         CREATE MATERIALIZED VIEW qa_leaky_matview AS SELECT tenant_id, count(*) FROM roles GROUP BY 1;",
        "",
    )
    .await;
    assert_reported(
        &sql8_problems(&admin).await,
        &[
            "public.legal_entities: unique index qa_leaky_unique does not contain tenant_id",
            "public.qa_leaky_view: view without security_invoker",
            "public.qa_leaky_matview: materialized view reads tenant table public.roles",
        ],
    );
    done(db, admin).await;
}

#[tokio::test]
async fn canary_runtime_role_owns_a_table_holds_truncate_or_writes_ids() {
    let (db, admin) = broken(
        "GRANT TRUNCATE ON audit_events TO app_worker;
         GRANT INSERT (id) ON roles TO app_user;",
        "ALTER TABLE demo_notes OWNER TO app_user;",
    )
    .await;
    assert_reported(
        &sql8_problems(&admin).await,
        &[
            "public.audit_events: app_worker holds TRUNCATE",
            "public.roles: app_user may INSERT/UPDATE column id",
            "relation demo_notes: owned by runtime role app_user",
        ],
    );
    done(db, admin).await;
}

#[tokio::test]
async fn canary_shared_sequence_and_non_uuid_id() {
    let (db, admin) = broken(
        "CREATE SEQUENCE qa_counter;
         GRANT USAGE ON SEQUENCE qa_counter TO app_user;
         ALTER TABLE legal_entities ADD COLUMN qa_no bigint DEFAULT nextval('qa_counter');
         ALTER TABLE feature_flags ADD COLUMN qa_serial bigint GENERATED ALWAYS AS IDENTITY;",
        "",
    )
    .await;
    assert_reported(
        &sql11_problems(&admin).await,
        &[
            "public.legal_entities.qa_no: filled from a sequence",
            "public.feature_flags.qa_serial: filled from a sequence",
            "public.qa_counter: sequence readable by a runtime role",
        ],
    );
    done(db, admin).await;
}
