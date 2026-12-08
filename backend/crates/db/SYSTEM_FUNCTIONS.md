# SYSTEM_FUNCTIONS — the only cross-tenant doors (ADR-0002 A1.3 / A1.7)

Every `SECURITY DEFINER` function in the database is listed here, and only these exist.
`tests/catalog.rs` parses the table below and fails CI when the database and this file disagree:
a definer function missing here, a row here with no function, a different result signature, or a
different EXECUTE grant.

Rules every definer function follows (also checked by `tests/catalog.rs`):
- owned by `app_definer` (NOLOGIN) — assigned with
  `SELECT migration_assign_definer('fn(args)', ARRAY['app_user'])`, which also sets EXECUTE (it must:
  a GRANT issued after the owner change is silently ignored — found by the catalog test)
- `SET search_path = pg_catalog, public, pg_temp` and schema-qualified table names
- `EXECUTE` revoked from PUBLIC; granted only to the role(s) listed below
- returns the minimal columns listed below — no payload, no HR data
- has tests (file in the last column)

| function | returns | execute | purpose | tests |
|----------|---------|---------|---------|-------|
| auth_find_user | TABLE(user_id uuid, password_hash text, mfa_enabled boolean, status text) | app_user | Login step 1: identity by normalized e-mail. No tenant data. | tests/auth_functions.rs |
| auth_list_memberships | TABLE(tenant_id uuid, tenant_name_ar text, tenant_name_en text, role_codes text[]) | app_user | Login step 2: tenants the user may enter (active membership, active tenant). | tests/auth_functions.rs |
| auth_resolve_session | TABLE(user_id uuid, tenant_id uuid, expires_at timestamp with time zone) | app_user | Each request: token SHA-256 → user, tenant, expiry. Unknown / expired / revoked / disabled → no row. | tests/auth_functions.rs |
| jobs_claim | TABLE(job_id uuid, tenant_id uuid, kind text, lease_token uuid) | app_worker | Worker takes due jobs (`FOR UPDATE SKIP LOCKED` on `job_claims`). Ids + a fresh random lease token per claim; payload is read under tenant RLS. | tests/jobs.rs |
| jobs_finish | text | app_worker | Worker reports done / retry / dead for a claim it holds, proven by the claim's lease token (worker id is only a label); writes the result into `jobs` under that job's tenant. | tests/jobs.rs |
| jobs_enqueue_claim | trigger | — | AFTER INSERT trigger on `jobs`: creates the `job_claims` row with `NEW.tenant_id` and `greatest(run_at, clock_timestamp())` (wall clock, migration 0007). Not callable directly. | tests/jobs.rs |

Adding a function: new migration + a row here + tests + review by claude-security (it widens a
cross-tenant path). `platform_*` functions (tenant create/suspend, usage counts) arrive in Phase 2.

Changing a function's body (example: migration 0007): in a NEW migration, `GRANT CREATE ON SCHEMA public
TO app_definer; SET LOCAL ROLE app_definer;` → `CREATE OR REPLACE FUNCTION …` with the same signature
and the same `SET search_path` → `RESET ROLE; REVOKE CREATE ON SCHEMA public FROM app_definer;`.
`CREATE OR REPLACE` keeps the owner, the EXECUTE grants and any trigger. A changed signature is a new
function: drop the old one and go through `migration_assign_definer` again.
