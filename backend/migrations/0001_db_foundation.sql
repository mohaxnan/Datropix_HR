-- T-0009 · Database-level privileges and the helper that hands SECURITY DEFINER functions to
-- app_definer (ADR-0002 A1.2/A1.3). Runs as app_migrator, the database owner.
-- Requires the roles from backend/crates/db/bootstrap/roles.sql.

-- Only the runtime roles may connect (the owner always can). No TEMP for anyone else.
DO $foundation$
BEGIN
    EXECUTE format('REVOKE ALL ON DATABASE %I FROM PUBLIC', current_database());
    EXECUTE format('GRANT CONNECT ON DATABASE %I TO app_user, app_worker', current_database());
END
$foundation$;

-- Nobody but the owner creates objects in `public` (PG15+ default, stated explicitly).
REVOKE CREATE ON SCHEMA public FROM PUBLIC;
GRANT USAGE ON SCHEMA public TO app_user, app_worker, app_definer;

-- Functions created by app_migrator are NOT executable by everyone by default; each grant is explicit.
-- (Database-wide form: a schema-scoped ALTER DEFAULT PRIVILEGES cannot remove the global default.)
ALTER DEFAULT PRIVILEGES FOR ROLE app_migrator REVOKE EXECUTE ON FUNCTIONS FROM PUBLIC;

-- Hands a SECURITY DEFINER function to app_definer, with EXECUTE for exactly `execute_roles`.
-- Order matters: privileges are set while app_migrator still owns the function (a GRANT/REVOKE by a
-- non-owner is silently ignored), then ALTER OWNER carries them over to app_definer.
-- ALTER OWNER needs the new owner to have CREATE on the schema: granted only for that statement.
-- Usage: SELECT migration_assign_definer('auth_find_user(text)', ARRAY['app_user']);
CREATE FUNCTION migration_assign_definer(target regprocedure, execute_roles text[]) RETURNS void
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    grantee text;
BEGIN
    IF NOT (SELECT prosecdef FROM pg_catalog.pg_proc WHERE oid = target) THEN
        RAISE EXCEPTION 'migration_assign_definer: % is not SECURITY DEFINER', target;
    END IF;
    EXECUTE format('REVOKE ALL ON FUNCTION %s FROM PUBLIC', target);
    FOREACH grantee IN ARRAY execute_roles LOOP
        IF grantee NOT IN ('app_user', 'app_worker') THEN
            RAISE EXCEPTION 'migration_assign_definer: EXECUTE only for app_user / app_worker, not %', grantee;
        END IF;
        EXECUTE format('GRANT EXECUTE ON FUNCTION %s TO %I', target, grantee);
    END LOOP;
    GRANT CREATE ON SCHEMA public TO app_definer;
    EXECUTE format('ALTER FUNCTION %s OWNER TO app_definer', target);
    REVOKE CREATE ON SCHEMA public FROM app_definer;
END
$fn$;
REVOKE ALL ON FUNCTION migration_assign_definer(regprocedure, text[]) FROM PUBLIC;
