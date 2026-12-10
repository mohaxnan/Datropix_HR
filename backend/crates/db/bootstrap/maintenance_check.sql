-- Post-check after roles.sql (T-0080, security N1 on PR #123): is the maintenance database `postgres` still
-- open to PUBLIC (CONNECT or TEMPORARY)? roles.sql closes it only when the admin owns it; otherwise it
-- raises a WARNING, which a client without a notice handler (bootstrap-migrate) never shows. The
-- bootstrap-migrate step `roles` runs this read-only query right after roles.sql and prints a fixed
-- `roles: warning (...)` line when it returns true. Exactly one row, one boolean; no names, no values.
-- Missing `postgres` database → false (nothing to close).
SELECT EXISTS (
    SELECT 1
    FROM pg_catalog.pg_database d
    WHERE d.datname = 'postgres'
      AND (pg_catalog.has_database_privilege('public', d.oid, 'CONNECT')
           OR pg_catalog.has_database_privilege('public', d.oid, 'TEMPORARY'))
) AS postgres_open_to_public;
