-- Makes app_migrator the owner of the app database (T-0074). Migration 0001 runs as the database owner.
--
-- Run by the server admin (superuser, or the RDS master = CREATEROLE + CREATEDB, owner of the database the
-- instance created) AFTER roles.sql, connected to the maintenance database `postgres`, with the app
-- database name in the session setting `bootstrap_migrate.database` (set it with
-- `SELECT pg_catalog.set_config('bootstrap_migrate.database', $1, false)` and a bind parameter: the name
-- never becomes SQL text). Used by the bootstrap-migrate binary (step `database`).
-- Idempotent: nothing changes when app_migrator already owns the database.
--
-- `ALTER DATABASE ... OWNER TO app_migrator` needs SET on app_migrator (+ CREATEDB + current ownership).
-- A non-superuser admin holds ADMIN on app_migrator (it created it in roles.sql) but not SET, so it grants
-- itself SET for this one statement. All of it is ONE DO block = one transaction: the self-GRANT, the
-- owner change and the REVOKE commit together or not at all — a crash leaves no membership behind.
-- A self-granted membership left by an older, non-atomic version is revoked on every run.
--
-- Reserved databases are refused FIRST, before anything changes (security review R1 on PR #123): the
-- maintenance database `postgres`, `template0`/`template1`, the RDS admin database `rdsadmin` (names
-- compared case-insensitively), the database this session is connected to, and any template database.
-- A misconfigured URL must never hand one of these to app_migrator. Fixed text: the name is not echoed.

DO $app_database$
DECLARE
    target text := pg_catalog.current_setting('bootstrap_migrate.database');
    me oid := (SELECT oid FROM pg_catalog.pg_roles WHERE rolname = current_user);
    migrator oid := (SELECT oid FROM pg_catalog.pg_roles WHERE rolname = 'app_migrator');
    owner_oid oid;
    self_grant boolean;
BEGIN
    IF pg_catalog.lower(target) IN ('postgres', 'template0', 'template1', 'rdsadmin')
       OR target = pg_catalog.current_database()
       OR EXISTS (SELECT 1 FROM pg_catalog.pg_database WHERE datname = target AND datistemplate) THEN
        RAISE EXCEPTION 'app_database.sql: the app database name is a reserved database'
            USING ERRCODE = 'invalid_parameter_value';
    END IF;

    IF migrator IS NULL THEN
        RAISE EXCEPTION 'app_database.sql: role app_migrator does not exist (run roles.sql first)'
            USING ERRCODE = 'undefined_object';
    END IF;

    -- Never keep a membership in app_migrator that the admin granted itself (grantor = admin).
    -- The PG16+ implicit ADMIN grant from CREATE ROLE has the bootstrap superuser as grantor: untouched.
    IF EXISTS (SELECT 1 FROM pg_catalog.pg_auth_members
               WHERE roleid = migrator AND member = me AND grantor = me) THEN
        REVOKE app_migrator FROM CURRENT_USER;
    END IF;

    SELECT datdba INTO owner_oid FROM pg_catalog.pg_database WHERE datname = target;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'app_database.sql: the app database does not exist'
            USING ERRCODE = 'invalid_catalog_name';
    END IF;
    IF owner_oid = migrator THEN
        RETURN;
    END IF;

    self_grant := NOT pg_catalog.pg_has_role(current_user, 'app_migrator', 'SET');
    IF self_grant THEN
        GRANT app_migrator TO CURRENT_USER WITH INHERIT FALSE, SET TRUE;
    END IF;
    EXECUTE pg_catalog.format('ALTER DATABASE %I OWNER TO app_migrator', target);
    IF self_grant THEN
        REVOKE app_migrator FROM CURRENT_USER;
    END IF;

    IF (SELECT datdba FROM pg_catalog.pg_database WHERE datname = target) <> migrator THEN
        RAISE EXCEPTION 'app_database.sql: the app database is still not owned by app_migrator';
    END IF;
END
$app_database$;
