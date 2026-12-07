# ADR-0002 — Tenant isolation with PostgreSQL Row Level Security

**Date:** 2026-12-07
**Status:** ACCEPTED — Owner approved 2026-12-07 ("موافق على توصياتك كلها")
**Proposed by:** claude-orch

## Context
The plan locks PostgreSQL + RLS for per-company isolation. This ADR fixes HOW, so every
agent implements it the same way.

## Proposed decision
1. Shared database, shared schema. Every tenant-owned table has `tenant_id UUID NOT NULL`
   with an index and a foreign key to `tenants`.
2. `ALTER TABLE … ENABLE ROW LEVEL SECURITY` **and** `FORCE ROW LEVEL SECURITY` on every
   tenant-owned table.
3. Policy: `tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid` for USING and WITH CHECK.
   Missing OR empty setting → NULL → zero rows (fail closed). (NULLIF needed: after a pooled connection
   once set the GUC, it reads back as '' not NULL, and `''::uuid` would raise instead of returning nothing.)
   The `db` layer additionally refuses to run a tenant query without a TenantContext → request error.
4. The backend opens a transaction per request and runs
   `SELECT set_config('app.tenant_id', $1, true)` (transaction-local) before any query.
   Never a session-level SET (connection pools would leak it between requests).
5. Roles: `app_user` (runtime: no superuser, no BYPASSRLS, not table owner) ·
   `app_migrator` (owns tables, runs migrations only) · `platform_admin` operations go
   through explicit, audited endpoints — not by bypassing RLS in normal code paths.
6. Defense in depth: queries still filter by tenant in application code; RLS is the
   safety net, the app filter is the first line.
7. Every new tenant-owned table ships with an isolation test (CONSTRAINTS rule 7).

## Alternatives considered
- Separate database / schema per tenant: stronger physical isolation, but many
  migrations, connection pools and higher cost; poor fit for many small Saudi SMEs.
  Can be offered later to enterprise customers if required.

## Open points for the Owner
- Database access library: **decided — `sqlx`** (compile-time checked SQL, explicit transactions),
  chosen in T-0009 (PR #14) and recorded in its card and backend/crates/db README. SeaORM not used.

## Amendment A1 — system paths & integrity (2026-12-07, from claude-qa review B1/B2)
Status: ACCEPTED as part of the blueprint approval (technical refinement of the accepted ADR; no new direction).

**A1.1 Global tables (no tenant_id, no RLS; read-only to app_user except via named functions):**
`tenants`, `users` (login identity only: email, password hash, MFA), `plans`, `permissions` catalog, `sessions` (token hash, user_id, tenant_id, expiry; reachable only via `auth_resolve_session`),
reference data (SSCO occupations, nationality codes, banks/SARIE, Hijri calendar table), labor-rule tables
(GOSI rates, legal parameters — dated rows), `job_claims`. Anything else is tenant-owned. Adding a global table needs an ADR.

**A1.2 Roles:** `app_migrator` (owns everything, migrations only) · `app_user` (runtime API) ·
`app_worker` (runtime worker; same rights as app_user + EXECUTE on the claim function) ·
`app_definer` (NOLOGIN, owns the SECURITY DEFINER functions below). No runtime role is superuser,
BYPASSRLS, or table owner. No other cross-tenant path exists.

**A1.3 Narrow SECURITY DEFINER functions (the ONLY cross-tenant doors):** each has `SET search_path`,
returns minimal columns, is unit-tested, and is listed in `backend/crates/db/SYSTEM_FUNCTIONS.md`.
- `auth_find_user(email)` → id, password hash, mfa flags, status (no tenant data).
- `auth_list_memberships(user_id)` → tenant_id, tenant name, role codes.
- `jobs_claim(worker_id, kinds[], limit)` → (job_id, tenant_id, kind) using `FOR UPDATE SKIP LOCKED` on
  `job_claims` (no payload, no PII). The worker then opens a tx, sets `app.tenant_id` = that tenant, and reads
  the payload from the tenant-RLS `jobs` table. Scheduled jobs are expanded per tenant by the same function.
- `platform_*` (tenant create/suspend, usage counts) — audited; never return HR data.

**A1.4 Tenant selection:** a session is bound to exactly ONE tenant (chosen after login when the user has
several memberships). "Switch company" = issue a new session. The tenant is never taken from a request header/body.

**A1.5 Cross-tenant FK safety:** every tenant-owned table has `UNIQUE (tenant_id, id)`; every FK between
tenant-owned tables is composite `(tenant_id, parent_id) REFERENCES parent (tenant_id, id)`.

**A1.6 Mandatory tests (CI):** (a) catalog test: every table with a `tenant_id` column has ENABLE + FORCE RLS
and a policy; fails CI otherwise · (b) app_user/app_worker own no table and are not superuser/BYPASSRLS ·
(c) isolation per table: A cannot read/write B · (d) no context → error + zero rows · (e) each definer
function returns only its documented columns · (f) composite-FK test: cross-tenant reference is rejected.

**A1.7 Remaining system paths (from claude-qa re-check N1):**
- **Enqueue:** `app_user` and `app_worker` have NO direct rights on `job_claims`. An AFTER INSERT trigger on the tenant-RLS `jobs` table calls a definer function owned by `app_definer`. That function writes the claim row with `NEW.tenant_id`, so a tenant can only create claims for its own jobs.
- **Job state:** `jobs_finish(job_id, worker_id, outcome, error)` is EXECUTE for `app_worker` only. It checks that the claim belongs to this worker, then sets DONE, RETRY (with run_at) or DEAD.
- **Session lookup:** `auth_resolve_session(token_hash)` returns user_id, tenant_id and expiry only. `sessions` has no direct grants.
- Tests: tenant A cannot create a claim for tenant B · a worker cannot finish another worker's claim · an expired or unknown session resolves to nothing.
