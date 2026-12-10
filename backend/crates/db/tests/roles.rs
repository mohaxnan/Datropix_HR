//! Role attributes and ownership (ADR-0002 A1.2, A1.6 b · CONSTRAINTS rule 6).
#![allow(clippy::unwrap_used, clippy::expect_used)] // Test helpers: a failure is a test failure.

use db::roles;
use db::testing::TestDb;

#[tokio::test]
async fn no_app_role_is_privileged_and_only_the_migrator_and_definer_own_objects() {
    let db = TestDb::create().await;
    let admin = db.admin_pool().await;

    let attributes: Vec<(String, bool, bool, bool, bool, bool, bool)> = sqlx::query_as(
        "SELECT rolname::text, rolsuper, rolbypassrls, rolcreatedb, rolcreaterole, rolreplication, rolcanlogin
         FROM pg_roles WHERE rolname = ANY ($1) ORDER BY 1",
    )
    .bind([roles::MIGRATOR, roles::USER, roles::WORKER, roles::DEFINER])
    .fetch_all(&admin)
    .await
    .unwrap();
    assert_eq!(attributes.len(), 4, "all four roles exist");
    for (role, superuser, bypass_rls, create_db, create_role, replication, can_login) in attributes
    {
        assert!(!superuser, "{role} is SUPERUSER");
        assert!(!bypass_rls, "{role} has BYPASSRLS");
        assert!(
            !create_db && !create_role && !replication,
            "{role} has extra attributes"
        );
        assert_eq!(can_login, role != roles::DEFINER, "{role}: LOGIN attribute");
    }

    // Runtime roles own nothing at all; app_definer owns no relation (only its functions).
    for role in [roles::USER, roles::WORKER, roles::DEFINER] {
        let owned_relations: Vec<String> =
            sqlx::query_scalar("SELECT relname::text FROM pg_class WHERE relowner = $1::regrole")
                .bind(role)
                .fetch_all(&admin)
                .await
                .unwrap();
        assert!(
            owned_relations.is_empty(),
            "{role} owns {owned_relations:?}"
        );
    }
    for role in [roles::USER, roles::WORKER] {
        let owned_functions: i64 =
            sqlx::query_scalar("SELECT count(*) FROM pg_proc WHERE proowner = $1::regrole")
                .bind(role)
                .fetch_one(&admin)
                .await
                .unwrap();
        assert_eq!(owned_functions, 0, "{role} owns functions");
    }

    // Every relation in every user schema is owned by app_migrator.
    let foreign_owned: Vec<String> = sqlx::query_scalar(
        "SELECT c.oid::regclass::text FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE n.nspname NOT IN ('pg_catalog', 'information_schema')
           AND n.nspname NOT LIKE 'pg\\_toast%' AND n.nspname NOT LIKE 'pg\\_temp\\_%'
           AND c.relkind IN ('r', 'p', 'v', 'm', 'S', 'f')
           AND c.relowner <> 'app_migrator'::regrole",
    )
    .fetch_all(&admin)
    .await
    .unwrap();
    assert!(
        foreign_owned.is_empty(),
        "not owned by app_migrator: {foreign_owned:?}"
    );

    // The runtime roles are not members of any other role (no inherited rights).
    let memberships: Vec<String> = sqlx::query_scalar(
        "SELECT member::regrole::text || ' in ' || roleid::regrole::text FROM pg_auth_members
         WHERE member IN ('app_user'::regrole, 'app_worker'::regrole)",
    )
    .fetch_all(&admin)
    .await
    .unwrap();
    assert!(
        memberships.is_empty(),
        "runtime role memberships: {memberships:?}"
    );

    // T-0080 (security N3): app_migrator is a member of app_definer only (SET, no INHERIT, no ADMIN);
    // app_definer is a member of nothing — no rds_superuser / pg_* high-privilege role.
    let owner_memberships: Vec<(String, String, bool, bool, bool)> = sqlx::query_as(
        "SELECT member::regrole::text, roleid::regrole::text, admin_option, inherit_option, set_option
         FROM pg_auth_members
         WHERE member IN ('app_migrator'::regrole, 'app_definer'::regrole)
         ORDER BY 1, 2",
    )
    .fetch_all(&admin)
    .await
    .unwrap();
    assert!(!owner_memberships.is_empty(), "app_migrator → app_definer");
    for membership in &owner_memberships {
        assert_eq!(
            membership,
            &(
                "app_migrator".to_owned(),
                "app_definer".to_owned(),
                false,
                false,
                true
            ),
            "unexpected owner-role membership"
        );
    }

    admin.close().await;
    db.drop_database().await;
}

#[tokio::test]
async fn the_runtime_roles_really_log_in_as_themselves_and_cannot_escalate() {
    let db = TestDb::create().await;
    for role in [roles::USER, roles::WORKER] {
        let pool = db.raw_pool_as(role).await;
        let (current, superuser): (String, String) =
            sqlx::query_as("SELECT current_user::text, current_setting('is_superuser')")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(current, role);
        assert_eq!(superuser, "off");

        for forbidden in [
            "SET ROLE app_migrator",
            "SET ROLE app_definer",
            "CREATE TABLE escape_hatch (id int)",
            "ALTER TABLE demo_notes DISABLE ROW LEVEL SECURITY",
            "ALTER TABLE demo_notes NO FORCE ROW LEVEL SECURITY",
            "DROP POLICY tenant_isolation ON demo_notes",
            "SELECT * FROM job_claims",
            "SELECT * FROM sessions",
            "SELECT migration_assign_definer('auth_find_user(text)', ARRAY['app_user'])",
        ] {
            let error = sqlx::query(forbidden).execute(&pool).await.unwrap_err();
            let state = db::DbError::from(error).sqlstate().unwrap_or_default();
            assert_eq!(
                state, "42501",
                "{role}: `{forbidden}` must be refused (got {state})"
            );
        }
        pool.close().await;
    }
    db.drop_database().await;
}

/// Security S8: the runtime roles may CONNECT to the app database only, and create TEMP objects
/// nowhere (temp objects are a search_path / catalog-trick surface). bootstrap/roles.sql closes the
/// maintenance database; migration 0001 sets the app database's grants.
#[tokio::test]
async fn the_runtime_roles_reach_only_the_app_database_and_never_create_temp_objects() {
    let db = TestDb::create().await;
    let admin = db.admin_pool().await;
    let maintenance = db.maintenance_database();
    for role in [roles::USER, roles::WORKER] {
        let rights: (bool, bool, bool, bool, bool) = sqlx::query_as(
            "SELECT has_database_privilege($1, current_database(), 'CONNECT'),
                    has_database_privilege($1, current_database(), 'TEMPORARY'),
                    has_database_privilege($1, current_database(), 'CREATE'),
                    has_database_privilege($1, $2, 'CONNECT'),
                    has_database_privilege($1, $2, 'TEMPORARY')",
        )
        .bind(role)
        .bind(&maintenance)
        .fetch_one(&admin)
        .await
        .unwrap();
        assert_eq!(
            rights,
            (true, false, false, false, false),
            "{role}: (app CONNECT, app TEMP, app CREATE, {maintenance} CONNECT, {maintenance} TEMP)"
        );

        // The real login is refused on the maintenance database …
        let error = db.connect_as(role, &maintenance).await.unwrap_err();
        let state = db::DbError::from(error).sqlstate().unwrap_or_default();
        assert_eq!(
            state, "42501",
            "{role}: login to {maintenance} must be refused"
        );

        // … and on the app database a TEMP table is refused.
        let pool = db.raw_pool_as(role).await;
        let error = sqlx::query("CREATE TEMP TABLE scratch (x int)")
            .execute(&pool)
            .await
            .unwrap_err();
        let state = db::DbError::from(error).sqlstate().unwrap_or_default();
        assert_eq!(state, "42501", "{role}: CREATE TEMP TABLE must be refused");
        pool.close().await;
    }
    admin.close().await;
    db.drop_database().await;
}

/// Security I6: a request or job cannot hold a statement or an idle transaction open for long
/// (bootstrap/roles.sql role defaults; a real login reads them back).
#[tokio::test]
async fn the_runtime_roles_log_in_with_statement_and_idle_transaction_timeouts() {
    let db = TestDb::create().await;
    for (role, statement, idle) in [(roles::USER, "15s", "30s"), (roles::WORKER, "2min", "1min")] {
        let pool = db.raw_pool_as(role).await;
        let settings: (String, String) = sqlx::query_as(
            "SELECT current_setting('statement_timeout'),
                    current_setting('idle_in_transaction_session_timeout')",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            settings,
            (statement.to_owned(), idle.to_owned()),
            "{role}: (statement_timeout, idle_in_transaction_session_timeout)"
        );
        pool.close().await;
    }
    db.drop_database().await;
}
