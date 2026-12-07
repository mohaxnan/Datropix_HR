-- Cluster-level role bootstrap (ADR-0002 Amendment A1.2).
--
-- Run ONCE per PostgreSQL server, BEFORE the first migration, by a privileged admin:
-- the superuser of the local Docker / CI container, or the master user of the managed database.
-- Idempotent: safe to run again; it re-asserts the role attributes every time.
--
-- It sets NO passwords. The operator sets them from the secret store:
--   ALTER ROLE app_migrator PASSWORD '...';  (same for app_user, app_worker)
--
-- Roles:
--   app_migrator  LOGIN    owns every table/function except definer functions; runs migrations only
--   app_user      LOGIN    runtime API; subject to RLS; owns nothing
--   app_worker    LOGIN    runtime worker; like app_user + EXECUTE on jobs_claim / jobs_finish
--   app_definer   NOLOGIN  owns the SECURITY DEFINER functions (the only cross-tenant doors)
-- None of them is SUPERUSER, BYPASSRLS, CREATEDB, CREATEROLE or REPLICATION.

DO $bootstrap$
DECLARE
    role_spec record;
BEGIN
    FOR role_spec IN
        SELECT * FROM (VALUES
            ('app_migrator', true),
            ('app_user',     true),
            ('app_worker',   true),
            ('app_definer',  false)
        ) AS spec(role_name, can_login)
    LOOP
        IF NOT EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = role_spec.role_name) THEN
            EXECUTE format('CREATE ROLE %I', role_spec.role_name);
        END IF;
        EXECUTE format(
            'ALTER ROLE %I %s NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS',
            role_spec.role_name,
            CASE WHEN role_spec.can_login THEN 'LOGIN' ELSE 'NOLOGIN' END
        );
    END LOOP;
END
$bootstrap$;

-- app_migrator may hand functions over to app_definer (ALTER FUNCTION ... OWNER TO app_definer needs
-- SET on the new owner) but does NOT inherit app_definer's privileges.
GRANT app_definer TO app_migrator WITH INHERIT FALSE, SET TRUE;
