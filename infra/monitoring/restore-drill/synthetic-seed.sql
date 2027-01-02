-- SYNTHETIC data for the restore drill (T-0048). Generated values only: no export, no real person,
-- e-mails on the reserved `.test` domain, password hashes are placeholders, not real hashes.
--
-- Runs on the REAL schema (backend/migrations, applied by drill.sh) and writes through the REAL roles,
-- so the seed itself exercises the grants, RLS WITH CHECK and the jobs_enqueue_claim trigger:
--   app_migrator  global tables (tenants, users, sessions): owner, global tables have no RLS
--   app_user      every tenant-owned table, one transaction per tenant with set_config(..., true)
--   app_worker    what only the worker may write (the decision of a business trip and its days, of a ticket request)
-- psql meta-commands (\connect) switch the login role; drill.sh runs this with ON_ERROR_STOP.
--
-- Deterministic ids so the drill can name them:
--   tenant n  = 00000000-0000-4000-a000-00000000000n   (n = 1..3; tenant 3 is suspended)
--   user   g  = 00000000-0000-4000-b000-<g, 12 digits> (g = 1..60)
-- Membership rule: user g belongs to tenant ((g-1) % 3) + 1; every 5th user also to tenant (g % 3) + 1.

\connect datropix app_migrator

INSERT INTO tenants (id, name_ar, name_en, status, created_at)
SELECT ('00000000-0000-4000-a000-' || lpad(n::text, 12, '0'))::uuid,
       'شركة تجريبية ' || n,
       'Synthetic Co ' || n,
       CASE WHEN n = 3 THEN 'suspended' ELSE 'active' END,
       timestamptz '2026-01-01 00:00:00+00' + n * interval '1 day'
FROM generate_series(1, 3) AS n;

INSERT INTO users (id, email, password_hash, mfa_enabled, status, created_at)
SELECT ('00000000-0000-4000-b000-' || lpad(g::text, 12, '0'))::uuid,
       'user-' || lpad(g::text, 3, '0') || '@example.test',
       'synthetic-placeholder-hash-' || g,
       g % 4 = 0,
       CASE WHEN g % 17 = 0 THEN 'disabled' ELSE 'active' END,
       timestamptz '2026-01-02 00:00:00+00' + g * interval '1 hour'
FROM generate_series(1, 60) AS g;

-- Global permission catalog (T-0090): synthetic codes the tenant roles below grant.
INSERT INTO permissions (code, module, description, created_at)
VALUES ('synthetic.record.read', 'synthetic', 'Synthetic drill permission (read)', timestamptz '2026-01-01 00:00:00+00'),
       ('synthetic.record.write', 'synthetic', 'Synthetic drill permission (write)', timestamptz '2026-01-01 00:00:00+00');

-- Tenant-owned rows: as app_user, one transaction per tenant (the per-request pattern of ADR-0002).
\connect datropix app_user
\set n 1
\ir synthetic-seed-tenant.sql
\set n 2
\ir synthetic-seed-tenant.sql
\set n 3
\ir synthetic-seed-tenant.sql

-- Sessions (global) for the first 20 users, bound to their primary tenant's membership.
\connect datropix app_migrator

INSERT INTO sessions (id, token_hash, user_id, tenant_id, created_at, expires_at, revoked_at)
SELECT ('00000000-0000-4000-c000-' || lpad(g::text, 12, '0'))::uuid,
       sha256(convert_to('synthetic-session-token-' || g, 'UTF8')),
       ('00000000-0000-4000-b000-' || lpad(g::text, 12, '0'))::uuid,
       ('00000000-0000-4000-a000-' || lpad((((g - 1) % 3) + 1)::text, 12, '0'))::uuid,
       timestamptz '2026-06-01 00:00:00+00' + g * interval '1 minute',
       timestamptz '2099-01-01 00:00:00+00',
       CASE WHEN g % 7 = 0 THEN timestamptz '2026-06-02 00:00:00+00' END
FROM generate_series(1, 20) AS g;
