-- Cluster-level role bootstrap (ADR-0002 Amendment A1.2).
--
-- Run once per PostgreSQL server, BEFORE the first migration, by a privileged admin:
-- the superuser of the local Docker / CI container, or the master user of the managed database.
-- Run it AGAIN on every existing server after any change to this file (deploy step, see
-- backend/crates/db/README.md "Re-run roles.sql"); e.g. the T-0036 timeouts reach old servers only that way.
-- Idempotent: safe to run again; it re-asserts the role attributes every time and FAILS if one is wrong.
--
-- The admin need NOT be a SUPERUSER (T-0074): a CREATEROLE + CREATEDB login is enough (the RDS master,
-- member of rds_superuser). PostgreSQL 16+ lets only a holder of SUPERUSER / REPLICATION / BYPASSRLS name
-- that attribute in ALTER ROLE (even to switch it OFF), so an attribute is named only when it is wrong.
-- A non-superuser must hold ADMIN on each role: it has it for roles it created itself (PG16+ implicit grant).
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
-- Memberships (asserted at the end, T-0080): app_migrator is a member of app_definer (SET only, no INHERIT,
-- no ADMIN) and nothing else; the other three are members of nothing. Any other role (the admin) may hold
-- a membership IN them only without INHERIT, so it never silently gains their rights; SET and ADMIN are
-- limited further (see the membership assertion below).

-- PG16+: a non-superuser CREATE ROLE grants the new role back to its creator with these options. With
-- `inherit` the admin would inherit app_migrator's rights; keep the creator's grant ADMIN-only (T-0080).
SET createrole_self_grant = '';

DO $bootstrap$
DECLARE
    role_spec record;
    actual record;
    changes text;
    wrong text;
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
            -- CREATE ROLE defaults: NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS NOLOGIN.
            EXECUTE pg_catalog.format('CREATE ROLE %I', role_spec.role_name);
        ELSIF NOT pg_catalog.pg_has_role(current_user, role_spec.role_name, 'USAGE WITH ADMIN OPTION') THEN
            RAISE EXCEPTION 'roles.sql: % has no ADMIN option on role % (it was created by another admin)',
                current_user, role_spec.role_name
                USING ERRCODE = 'insufficient_privilege',
                      HINT = 'Run roles.sql as the admin that created the roles, or as a superuser.';
        END IF;

        SELECT * INTO actual FROM pg_catalog.pg_roles WHERE rolname = role_spec.role_name;
        changes := pg_catalog.concat_ws(' ',
            CASE WHEN actual.rolcanlogin <> role_spec.can_login
                 THEN CASE WHEN role_spec.can_login THEN 'LOGIN' ELSE 'NOLOGIN' END END,
            CASE WHEN actual.rolsuper       THEN 'NOSUPERUSER'   END,
            CASE WHEN actual.rolcreatedb    THEN 'NOCREATEDB'    END,
            CASE WHEN actual.rolcreaterole  THEN 'NOCREATEROLE'  END,
            CASE WHEN actual.rolreplication THEN 'NOREPLICATION' END,
            CASE WHEN actual.rolbypassrls   THEN 'NOBYPASSRLS'   END);
        IF changes <> '' THEN
            -- Fails (42501) if the caller may not change that attribute: never silently left wrong.
            EXECUTE pg_catalog.format('ALTER ROLE %I %s', role_spec.role_name, changes);
        END IF;
    END LOOP;

    -- The assertion itself: read the attributes back.
    SELECT pg_catalog.string_agg(r.rolname, ', ') INTO wrong
    FROM pg_catalog.pg_roles r
    JOIN (VALUES ('app_migrator', true), ('app_user', true), ('app_worker', true), ('app_definer', false))
        AS spec(role_name, can_login) ON spec.role_name = r.rolname
    WHERE r.rolsuper OR r.rolcreatedb OR r.rolcreaterole OR r.rolreplication OR r.rolbypassrls
       OR r.rolcanlogin <> spec.can_login;
    IF wrong IS NOT NULL THEN
        RAISE EXCEPTION 'roles.sql: wrong attributes on role(s) %', wrong;
    END IF;
END
$bootstrap$;

-- app_migrator may hand functions over to app_definer (ALTER FUNCTION ... OWNER TO app_definer needs
-- SET on the new owner) but does NOT inherit app_definer's privileges.
GRANT app_definer TO app_migrator WITH INHERIT FALSE, SET TRUE;

-- The membership assertion (T-0080, security N2/N3): no app role may gain rights through a role
-- membership — not of a high-privilege role (rds_superuser, pg_read_all_data, pg_write_all_data, …), not of
-- another app role — and no other role may INHERIT an app role. Allowed: the grant above (every grantor's
-- copy of it), and non-inheriting memberships of other roles in the app roles (the admin's ADMIN grant).
-- SET on an app role (T-0083, security S1 on #129) is allowed only for the admin running this file (the
-- temporary SET grant of app_database.sql, or one an older run left behind): any other role with SET could
-- `SET ROLE app_definer` / `app_migrator` and replace definer functions or policies, whatever INHERIT says.
-- ADMIN on an app role (T-0084) is the same risk one step later (the holder may grant itself SET), so another
-- role may hold it only in the shape of the PG16+ creator grant: granted by the bootstrap superuser (oid 10)
-- to a CREATEROLE role, i.e. the admin that created the roles when someone else (a superuser) runs this file.
-- Fails closed; the message names roles only.
DO $memberships$
DECLARE
    wrong text;
BEGIN
    SELECT pg_catalog.string_agg(
               pg_catalog.format('%s in %s', m.member::regrole, m.roleid::regrole), ', '
               ORDER BY m.member::regrole::text, m.roleid::regrole::text)
      INTO wrong
    FROM pg_catalog.pg_auth_members m
    WHERE (m.member::regrole::text IN ('app_migrator', 'app_user', 'app_worker', 'app_definer')
           OR m.roleid::regrole::text IN ('app_migrator', 'app_user', 'app_worker', 'app_definer'))
      AND NOT (m.member = 'app_migrator'::regrole AND m.roleid = 'app_definer'::regrole
               AND m.set_option AND NOT m.inherit_option AND NOT m.admin_option)
      AND NOT (m.member::regrole::text NOT IN ('app_migrator', 'app_user', 'app_worker', 'app_definer')
               AND NOT m.inherit_option
               AND (m.member = current_user::regrole
                    OR (NOT m.set_option
                        AND (NOT m.admin_option
                             OR (m.grantor = 10::oid
                                 AND EXISTS (SELECT 1 FROM pg_catalog.pg_roles a
                                             WHERE a.oid = m.member AND a.rolcreaterole))))));
    IF wrong IS NOT NULL THEN
        RAISE EXCEPTION 'roles.sql: unexpected role membership(s): %', wrong
            USING ERRCODE = 'invalid_grant_operation',
                  HINT = 'Revoke them (an INHERIT membership of the admin: re-grant it WITH INHERIT FALSE; '
                         'a SET or ADMIN membership of another role: REVOKE it, or re-grant it WITH SET FALSE '
                         'and REVOKE ADMIN OPTION FOR it).';
    END IF;
END
$memberships$;

-- Timeouts for the runtime roles (T-0036, security I6): a request or job cannot hold a transaction
-- (and its snapshot / row locks / transaction-start now()) open for long. Defaults only: code that
-- truly needs longer sets `SET LOCAL statement_timeout` inside its own transaction.
-- NEVER set app.tenant_id or search_path here or per database (catalog test, security I8).
ALTER ROLE app_user   SET statement_timeout = '15s';
ALTER ROLE app_user   SET idle_in_transaction_session_timeout = '30s';
ALTER ROLE app_worker SET statement_timeout = '120s';
ALTER ROLE app_worker SET idle_in_transaction_session_timeout = '60s';

-- The maintenance database `postgres` (T-0036, security S8): by default PUBLIC may CONNECT and create
-- TEMP objects there. Only the admin needs it; the app database gets its own grants in migration 0001.
-- On a managed server whose admin database has another name, repeat this for that database.
-- Only the owner (or a superuser) can revoke; a REVOKE by anyone else is a silent no-op, so a non-owner
-- admin gets a WARNING instead (T-0074; on RDS the master owns `postgres`, see db README "RDS master").
-- Afterwards the admin itself must still be able to CONNECT, or the next run could not log in.
DO $maintenance$
DECLARE
    owner_oid oid;
BEGIN
    SELECT datdba INTO owner_oid FROM pg_catalog.pg_database WHERE datname = 'postgres';
    IF NOT FOUND THEN
        RETURN;
    END IF;
    IF pg_catalog.pg_has_role(current_user, owner_oid, 'USAGE') THEN
        REVOKE CONNECT, TEMPORARY ON DATABASE postgres FROM PUBLIC;
    ELSE
        RAISE WARNING 'roles.sql: % does not own database postgres; PUBLIC CONNECT/TEMPORARY left unchanged',
            current_user
            USING HINT = 'Its owner must run: REVOKE CONNECT, TEMPORARY ON DATABASE postgres FROM PUBLIC';
    END IF;
    IF NOT pg_catalog.has_database_privilege(current_user, 'postgres', 'CONNECT') THEN
        RAISE EXCEPTION 'roles.sql: % could not CONNECT to database postgres on the next run', current_user
            USING ERRCODE = 'insufficient_privilege';
    END IF;
END
$maintenance$;
