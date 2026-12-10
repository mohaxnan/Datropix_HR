//! T-0074: `bootstrap/roles.sql` and `bootstrap/app_database.sql` run as a NON-superuser admin — the RDS
//! master shape: LOGIN CREATEROLE CREATEDB, ADMIN on the roles it created, owner of the app database the
//! instance created. Privilege checks follow `current_user`, so `SET ROLE` on a superuser connection is
//! exactly that admin (the issue 2026-12-10_1500 reproduction). The real network login of such a master is
//! proven by the bootstrap-migrate acceptance test.
//!
//! One test function on purpose: it changes cluster-wide roles, so its steps must not interleave. It holds
//! the harness bootstrap lock while it does.
#![allow(clippy::unwrap_used, clippy::expect_used)] // Test helpers: a failure is a test failure.

use db::testing::{BOOTSTRAP_LOCK_KEY, TestDb};
use sqlx::PgConnection;

const ROLES_SQL: &str = include_str!("../bootstrap/roles.sql");
const APP_DATABASE_SQL: &str = include_str!("../bootstrap/app_database.sql");
const MAINTENANCE_CHECK_SQL: &str = include_str!("../bootstrap/maintenance_check.sql");

/// Fixed synthetic names (static SQL only); removed at the start and at the end. One statement each:
/// DROP DATABASE cannot run inside the implicit transaction of a multi-statement query.
const CLEANUP: [&str; 7] = [
    // T-0083: the third role of step 4b' (DROP ROLE also drops its memberships).
    "DROP ROLE IF EXISTS t0083_ops",
    // T-0080 mutations (a REVOKE of a membership that does not exist is only a WARNING).
    "REVOKE pg_read_all_data FROM app_migrator;
     REVOKE pg_write_all_data FROM app_definer;
     REVOKE pg_signal_backend FROM app_user;
     REVOKE app_migrator FROM app_worker;
     GRANT app_definer TO app_migrator WITH INHERIT FALSE, SET TRUE;
     REVOKE ADMIN OPTION FOR app_definer FROM app_migrator;
     REVOKE CONNECT, TEMPORARY ON DATABASE postgres FROM PUBLIC;
     RESET createrole_self_grant",
    "DO $c$ BEGIN
        IF EXISTS (SELECT 1 FROM pg_database WHERE datname = 't0074_template_db') THEN
            ALTER DATABASE t0074_template_db IS_TEMPLATE false;
        END IF;
    END $c$",
    "DROP DATABASE IF EXISTS t0074_template_db WITH (FORCE)",
    "DROP DATABASE IF EXISTS t0074_app_db WITH (FORCE)",
    "DROP DATABASE IF EXISTS t0074_foreign_db WITH (FORCE)",
    "DO $c$ BEGIN
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 't0074_rds_master') THEN
            REVOKE CONNECT ON DATABASE postgres FROM t0074_rds_master;
            IF EXISTS (SELECT 1 FROM pg_auth_members
                       WHERE grantor = 't0074_rds_master'::regrole AND roleid = 'app_definer'::regrole) THEN
                REVOKE app_definer FROM app_migrator GRANTED BY t0074_rds_master;
            END IF;
            IF EXISTS (SELECT 1 FROM pg_auth_members
                       WHERE grantor = 't0074_rds_master'::regrole AND roleid = 'app_migrator'::regrole) THEN
                REVOKE app_migrator FROM t0074_rds_master GRANTED BY t0074_rds_master;
            END IF;
            DROP ROLE t0074_rds_master;
        END IF;
    END $c$",
];

async fn cleanup(conn: &mut PgConnection) {
    for sql in CLEANUP {
        exec(conn, sql).await.unwrap();
    }
}

async fn exec(conn: &mut PgConnection, sql: &'static str) -> Result<(), String> {
    sqlx::raw_sql(sql)
        .execute(&mut *conn)
        .await
        .map(|_| ())
        .map_err(|e| {
            let state = db::DbError::from(e).sqlstate().unwrap_or_default();
            state.to_owned()
        })
}

/// Runs `sql` as the master (SET ROLE), always back to the superuser afterwards.
async fn as_master(conn: &mut PgConnection, sql: &'static str) -> Result<(), String> {
    exec(conn, "SET ROLE t0074_rds_master").await.unwrap();
    let result = exec(conn, sql).await;
    exec(conn, "RESET ROLE").await.unwrap();
    result
}

async fn app_database_as_master(conn: &mut PgConnection, database: &str) -> Result<(), String> {
    sqlx::query("SELECT pg_catalog.set_config('bootstrap_migrate.database', $1, false)")
        .bind(database)
        .execute(&mut *conn)
        .await
        .unwrap();
    as_master(conn, APP_DATABASE_SQL).await
}

/// `bootstrap/maintenance_check.sql` as the master, as a prepared query (how bootstrap-migrate runs it).
async fn postgres_open_as_master(conn: &mut PgConnection) -> bool {
    exec(conn, "SET ROLE t0074_rds_master").await.unwrap();
    let open = sqlx::query_scalar(MAINTENANCE_CHECK_SQL)
        .fetch_one(&mut *conn)
        .await;
    exec(conn, "RESET ROLE").await.unwrap();
    open.unwrap()
}

async fn owner(conn: &mut PgConnection, database: &str) -> String {
    sqlx::query_scalar("SELECT pg_get_userbyid(datdba)::text FROM pg_database WHERE datname = $1")
        .bind(database)
        .fetch_one(&mut *conn)
        .await
        .unwrap()
}

/// The one membership the master must hold in app_migrator: ADMIN only, not granted by itself.
const ADMIN_ONLY: [(bool, bool, bool); 1] = [(false, true, false)];

/// Memberships in app_migrator held by the master: (self-granted, admin, set).
async fn master_in_migrator(conn: &mut PgConnection) -> Vec<(bool, bool, bool)> {
    sqlx::query_as(
        "SELECT grantor = member, admin_option, set_option FROM pg_auth_members
         WHERE roleid = 'app_migrator'::regrole AND member = 't0074_rds_master'::regrole ORDER BY 1",
    )
    .fetch_all(&mut *conn)
    .await
    .unwrap()
}

#[tokio::test]
async fn a_createrole_createdb_master_runs_the_bootstrap_sql_and_every_failure_is_closed() {
    let db = TestDb::create().await; // the harness bootstrap (as superuser) has run
    let admin = db.admin_pool().await;
    let mut conn = admin.acquire().await.unwrap();
    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(BOOTSTRAP_LOCK_KEY)
        .execute(&mut *conn)
        .await
        .unwrap();
    cleanup(&mut conn).await;
    exec(
        &mut conn,
        "CREATE ROLE t0074_rds_master LOGIN CREATEROLE CREATEDB",
    )
    .await
    .unwrap();

    // 1. The roles exist but were created by another admin: no ADMIN option → refused, nothing changed.
    assert_eq!(
        as_master(&mut conn, ROLES_SQL).await,
        Err("42501".into()),
        "roles.sql without ADMIN on the roles must fail"
    );

    // From here the master holds ADMIN on the four roles, as if it had created them (PG16+ implicit
    // grant, grantor = bootstrap superuser), and nothing else — like the RDS master.
    exec(
        &mut conn,
        "GRANT app_migrator, app_user, app_worker, app_definer TO t0074_rds_master
             WITH ADMIN TRUE, INHERIT FALSE, SET FALSE",
    )
    .await
    .unwrap();

    // 2. The master does not own `postgres` here and PUBLIC may not CONNECT (the harness run closed it):
    //    roles.sql refuses to finish, because the next run could not log in.
    assert_eq!(
        as_master(&mut conn, ROLES_SQL).await,
        Err("42501".into()),
        "roles.sql must fail when the admin would lose CONNECT on postgres"
    );
    exec(
        &mut conn,
        "GRANT CONNECT ON DATABASE postgres TO t0074_rds_master",
    )
    .await
    .unwrap();

    // 3. The happy path: twice (idempotent), no SUPERUSER/REPLICATION/BYPASSRLS named.
    as_master(&mut conn, ROLES_SQL).await.unwrap();
    as_master(&mut conn, ROLES_SQL).await.unwrap();

    // 4. A wrong attribute the master may fix (it holds CREATEDB) is fixed ...
    exec(&mut conn, "ALTER ROLE app_definer CREATEDB LOGIN")
        .await
        .unwrap();
    as_master(&mut conn, ROLES_SQL).await.unwrap();
    let (createdb, login): (bool, bool) = sqlx::query_as(
        "SELECT rolcreatedb, rolcanlogin FROM pg_roles WHERE rolname = 'app_definer'",
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert!(
        !createdb && !login,
        "CREATEDB / LOGIN on app_definer were not reset"
    );

    // ... one it may not fix (it lacks BYPASSRLS / SUPERUSER) fails the run instead of staying wrong.
    for (wrong, restore) in [
        (
            "ALTER ROLE app_user BYPASSRLS",
            "ALTER ROLE app_user NOBYPASSRLS",
        ),
        (
            "ALTER ROLE app_worker SUPERUSER",
            "ALTER ROLE app_worker NOSUPERUSER",
        ),
        (
            "ALTER ROLE app_migrator REPLICATION",
            "ALTER ROLE app_migrator NOREPLICATION",
        ),
    ] {
        exec(&mut conn, wrong).await.unwrap();
        assert_eq!(
            as_master(&mut conn, ROLES_SQL).await,
            Err("42501".into()),
            "`{wrong}` must make roles.sql fail for a non-superuser"
        );
        exec(&mut conn, restore).await.unwrap();
    }
    as_master(&mut conn, ROLES_SQL).await.unwrap();

    let wrong: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_roles WHERE rolname IN ('app_migrator', 'app_user', 'app_worker', 'app_definer')
           AND (rolsuper OR rolcreatedb OR rolcreaterole OR rolreplication OR rolbypassrls
                OR rolcanlogin <> (rolname <> 'app_definer'))",
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(wrong, 0, "role attributes after the master's run");

    // 4b. Memberships (T-0080, security N3): an app role in a high-privilege role or in another app role,
    //     an INHERIT membership of the admin in an app role, or a widened app_migrator → app_definer grant
    //     fails the run (0LP01) for the master (and a superuser, see below); after the restore it passes.
    for (wrong, restore) in [
        (
            "GRANT pg_read_all_data TO app_migrator",
            "REVOKE pg_read_all_data FROM app_migrator",
        ),
        (
            "GRANT pg_write_all_data TO app_definer",
            "REVOKE pg_write_all_data FROM app_definer",
        ),
        (
            "GRANT pg_signal_backend TO app_user",
            "REVOKE pg_signal_backend FROM app_user",
        ),
        (
            "GRANT app_migrator TO app_worker",
            "REVOKE app_migrator FROM app_worker",
        ),
        (
            "GRANT app_definer TO app_migrator WITH INHERIT TRUE",
            "GRANT app_definer TO app_migrator WITH INHERIT FALSE",
        ),
        (
            "GRANT app_definer TO app_migrator WITH ADMIN TRUE",
            "REVOKE ADMIN OPTION FOR app_definer FROM app_migrator",
        ),
        (
            "GRANT app_migrator TO t0074_rds_master WITH INHERIT TRUE",
            "GRANT app_migrator TO t0074_rds_master WITH INHERIT FALSE",
        ),
    ] {
        exec(&mut conn, wrong).await.unwrap();
        assert_eq!(
            as_master(&mut conn, ROLES_SQL).await,
            Err("0LP01".into()),
            "`{wrong}` must make roles.sql fail for the master"
        );
        // A superuser's own `GRANT app_definer TO app_migrator WITH INHERIT FALSE` re-sets the INHERIT
        // option of the grant it holds (grantor = bootstrap superuser), so that one case heals itself.
        let expected = if wrong.ends_with("WITH INHERIT TRUE") && wrong.contains("app_definer") {
            Ok(())
        } else {
            Err("0LP01".to_owned())
        };
        assert_eq!(
            exec(&mut conn, ROLES_SQL).await,
            expected,
            "roles.sql as a superuser after `{wrong}`"
        );
        exec(&mut conn, restore).await.unwrap();
        as_master(&mut conn, ROLES_SQL).await.unwrap();
    }

    // 4b'. (T-0083, security S1 on #129) SET without INHERIT on app_definer / app_migrator held by ANOTHER
    //      role lets it `SET ROLE` and act as the owner (replace definer functions, change policies): fails
    //      the run for the master and for a superuser; so does ADMIN (T-0084). A membership with neither SET,
    //      INHERIT nor ADMIN stays allowed (positive control); SET held by the admin running the file itself
    //      is allowed (the temporary grant of app_database.sql), but not when someone else runs it. The
    //      master's own ADMIN grant (creator shape) passes for a superuser run: every `exec(ROLES_SQL)` below.
    exec(&mut conn, "CREATE ROLE t0083_ops NOLOGIN")
        .await
        .unwrap();
    for (wrong, restore) in [
        (
            "GRANT app_definer TO t0083_ops WITH INHERIT FALSE, SET TRUE",
            "REVOKE app_definer FROM t0083_ops",
        ),
        (
            "GRANT app_migrator TO t0083_ops WITH INHERIT FALSE, SET TRUE",
            "REVOKE app_migrator FROM t0083_ops",
        ),
        (
            "GRANT app_definer TO t0083_ops WITH ADMIN TRUE, INHERIT FALSE, SET TRUE",
            "REVOKE app_definer FROM t0083_ops",
        ),
        // T-0084: ADMIN without SET is the same hole one step later (the holder may
        // `GRANT app_definer TO itself WITH SET TRUE`): fails too, whoever granted it ...
        (
            "GRANT app_definer TO t0083_ops WITH ADMIN TRUE, INHERIT FALSE, SET FALSE",
            "REVOKE app_definer FROM t0083_ops",
        ),
        (
            "GRANT app_migrator TO t0083_ops WITH ADMIN TRUE, INHERIT FALSE, SET FALSE
                 GRANTED BY t0074_rds_master",
            "REVOKE app_migrator FROM t0083_ops GRANTED BY t0074_rds_master",
        ),
        // ... and for a CREATEROLE role unless it is the creator-grant shape (grantor = bootstrap superuser).
        (
            "ALTER ROLE t0083_ops CREATEROLE;
             GRANT app_definer TO t0083_ops WITH ADMIN TRUE, INHERIT FALSE, SET FALSE
                 GRANTED BY t0074_rds_master",
            "REVOKE app_definer FROM t0083_ops GRANTED BY t0074_rds_master;
             ALTER ROLE t0083_ops NOCREATEROLE",
        ),
    ] {
        exec(&mut conn, wrong).await.unwrap();
        assert_eq!(
            as_master(&mut conn, ROLES_SQL).await,
            Err("0LP01".into()),
            "`{wrong}` must make roles.sql fail for the master"
        );
        assert_eq!(
            exec(&mut conn, ROLES_SQL).await,
            Err("0LP01".into()),
            "`{wrong}` must make roles.sql fail for a superuser"
        );
        exec(&mut conn, restore).await.unwrap();
        as_master(&mut conn, ROLES_SQL).await.unwrap();
        exec(&mut conn, ROLES_SQL).await.unwrap();
    }
    // Positive control: the same third role WITHOUT SET (and without INHERIT) passes for both.
    exec(
        &mut conn,
        "GRANT app_definer, app_migrator TO t0083_ops WITH INHERIT FALSE, SET FALSE",
    )
    .await
    .unwrap();
    as_master(&mut conn, ROLES_SQL).await.unwrap();
    exec(&mut conn, ROLES_SQL).await.unwrap();
    exec(&mut conn, "REVOKE app_definer, app_migrator FROM t0083_ops")
        .await
        .unwrap();
    // The admin's own SET (e.g. left behind by an older app_database.sql run): fine for that admin,
    // refused for anyone else running the file.
    exec(
        &mut conn,
        "GRANT app_migrator TO t0074_rds_master WITH INHERIT FALSE, SET TRUE GRANTED BY t0074_rds_master",
    )
    .await
    .unwrap();
    as_master(&mut conn, ROLES_SQL).await.unwrap();
    assert_eq!(
        exec(&mut conn, ROLES_SQL).await,
        Err("0LP01".into()),
        "the master's SET membership must make roles.sql fail for a superuser"
    );
    exec(
        &mut conn,
        "REVOKE app_migrator FROM t0074_rds_master GRANTED BY t0074_rds_master",
    )
    .await
    .unwrap();
    assert_eq!(master_in_migrator(&mut conn).await, ADMIN_ONLY);
    as_master(&mut conn, ROLES_SQL).await.unwrap();
    exec(&mut conn, ROLES_SQL).await.unwrap();

    // 4c. roles.sql switches createrole_self_grant off for its session (security N2): with `inherit` a
    //     non-superuser admin would inherit every role it creates.
    exec(&mut conn, "SET createrole_self_grant = 'set, inherit'")
        .await
        .unwrap();
    as_master(&mut conn, ROLES_SQL).await.unwrap();
    let self_grant: String = sqlx::query_scalar("SELECT current_setting('createrole_self_grant')")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    assert_eq!(self_grant, "", "roles.sql must reset createrole_self_grant");
    exec(&mut conn, "RESET createrole_self_grant")
        .await
        .unwrap();

    // 4d. The post-check bootstrap-migrate prints as `roles: warning (...)` (security N1). The master does
    //     not own `postgres`: roles.sql cannot close it and only raises a WARNING; the check sees it.
    assert!(!postgres_open_as_master(&mut conn).await, "closed");
    for open in [
        "GRANT CONNECT ON DATABASE postgres TO PUBLIC",
        "GRANT TEMPORARY ON DATABASE postgres TO PUBLIC",
    ] {
        exec(&mut conn, open).await.unwrap();
        as_master(&mut conn, ROLES_SQL).await.unwrap();
        assert!(
            postgres_open_as_master(&mut conn).await,
            "`{open}` not reported"
        );
        exec(
            &mut conn,
            "REVOKE CONNECT, TEMPORARY ON DATABASE postgres FROM PUBLIC",
        )
        .await
        .unwrap();
        assert!(!postgres_open_as_master(&mut conn).await, "closed again");
    }

    // 5. App database created "by the instance", owned by the master → app_migrator owns it; the
    //    temporary SET membership is gone, the ADMIN grant stays. A re-run is a no-op.
    exec(
        &mut conn,
        "CREATE DATABASE t0074_app_db OWNER t0074_rds_master",
    )
    .await
    .unwrap();
    assert_eq!(master_in_migrator(&mut conn).await, ADMIN_ONLY);
    app_database_as_master(&mut conn, "t0074_app_db")
        .await
        .unwrap();
    assert_eq!(owner(&mut conn, "t0074_app_db").await, "app_migrator");
    assert_eq!(
        master_in_migrator(&mut conn).await,
        ADMIN_ONLY,
        "the self-granted SET membership must be revoked"
    );
    app_database_as_master(&mut conn, "t0074_app_db")
        .await
        .unwrap();

    // 6. A self-granted membership left behind by an older, non-atomic run is revoked on the next run.
    exec(
        &mut conn,
        "GRANT app_migrator TO t0074_rds_master WITH INHERIT FALSE, SET TRUE GRANTED BY t0074_rds_master",
    )
    .await
    .unwrap();
    assert_eq!(master_in_migrator(&mut conn).await.len(), 2);
    app_database_as_master(&mut conn, "t0074_app_db")
        .await
        .unwrap();
    assert_eq!(master_in_migrator(&mut conn).await, ADMIN_ONLY);

    // 7. Atomic: the owner change fails AFTER the self-GRANT (the master does not own this database) →
    //    the whole block rolls back, no membership remains, the owner is unchanged.
    exec(&mut conn, "CREATE DATABASE t0074_foreign_db")
        .await
        .unwrap();
    let before = owner(&mut conn, "t0074_foreign_db").await;
    assert_eq!(
        app_database_as_master(&mut conn, "t0074_foreign_db").await,
        Err("42501".into())
    );
    assert_eq!(owner(&mut conn, "t0074_foreign_db").await, before);
    assert_eq!(master_in_migrator(&mut conn).await, ADMIN_ONLY);

    // 8. A database that does not exist → invalid_catalog_name.
    assert_eq!(
        app_database_as_master(&mut conn, "t0074_no_such_db").await,
        Err("3D000".into())
    );

    // 9. Reserved databases are refused before anything changes (security R1): every reserved name, in
    //    any case (checked before existence, so a missing `rdsadmin` is refused too), the connected
    //    database and a template database the master owns. A leftover self-grant stays untouched by a
    //    refused run (nothing changes at all); owners stay as they were.
    exec(
        &mut conn,
        "CREATE DATABASE t0074_template_db OWNER t0074_rds_master IS_TEMPLATE true",
    )
    .await
    .unwrap();
    let current: String = sqlx::query_scalar("SELECT current_database()::text")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    exec(
        &mut conn,
        "GRANT app_migrator TO t0074_rds_master WITH INHERIT FALSE, SET TRUE GRANTED BY t0074_rds_master",
    )
    .await
    .unwrap();
    let reserved = [
        "postgres",
        "POSTGRES",
        "template0",
        "Template0",
        "template1",
        "TEMPLATE1",
        "rdsadmin",
        "RdsAdmin",
        current.as_str(),
        "t0074_template_db",
    ];
    for name in reserved {
        let before: Vec<(String, String)> = sqlx::query_as(
            "SELECT datname::text, pg_get_userbyid(datdba)::text FROM pg_database ORDER BY 1",
        )
        .fetch_all(&mut *conn)
        .await
        .unwrap();
        assert_eq!(
            app_database_as_master(&mut conn, name).await,
            Err("22023".into()),
            "app_database.sql must refuse the reserved database `{name}`"
        );
        let after: Vec<(String, String)> = sqlx::query_as(
            "SELECT datname::text, pg_get_userbyid(datdba)::text FROM pg_database ORDER BY 1",
        )
        .fetch_all(&mut *conn)
        .await
        .unwrap();
        assert_eq!(
            before, after,
            "a refused run changed a database owner (`{name}`)"
        );
        assert_eq!(
            master_in_migrator(&mut conn).await.len(),
            2,
            "a refused run changed memberships (`{name}`)"
        );
    }
    assert_eq!(
        owner(&mut conn, "t0074_template_db").await,
        "t0074_rds_master"
    );
    // The next valid run cleans the leftover up.
    app_database_as_master(&mut conn, "t0074_app_db")
        .await
        .unwrap();
    assert_eq!(master_in_migrator(&mut conn).await, ADMIN_ONLY);

    cleanup(&mut conn).await;
    sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(BOOTSTRAP_LOCK_KEY)
        .execute(&mut *conn)
        .await
        .unwrap();
    drop(conn);
    admin.close().await;
    db.drop_database().await;
}
