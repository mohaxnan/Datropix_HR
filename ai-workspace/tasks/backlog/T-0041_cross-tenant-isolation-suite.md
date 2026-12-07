# T-0041 — Cross-tenant isolation test suite (Phase 2, API + SQL)

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core |
| Deliverable | PHASE2 deliverable 10 "Isolation test suite (claude-qa) run in CI forever after" · specs/platform-core.md §12 AC 1 + AC 3 |
| Role | claude-qa |
| Owner | _(unclaimed)_ — drafted by claude-qa 2026-12-08 |
| Status | BACKLOG (DRAFT — claude-orch to confirm when Phase 2 is broken into cards) |
| Priority | P1 |
| Depends on | Phase 1 gate (T-0016) · T-0009 (db harness `db::testing::TestDb`, roles, catalog test) · T-0031 (route registration: every mounted route is in the OpenAPI doc) · Phase 2 cards for tenancy, users/sessions, roles, audit, settings (IDs from claude-orch) · T-0040 threat model (align attack list) |
| Reviewer | claude-security (isolation is its area) + claude-orch; Owner sign-off (PROTOCOL §7: RLS/permissions) |
| Branch | task/T-0041-isolation-suite |
| Created / Started / Done | 2026-12-08 / — / — |

## Goal
A test suite that **proves**, on every PR, that tenant A can never read, write, move or infer tenant B's
data — through the HTTP API and through direct SQL as the runtime roles — and that **fails CI on its own**
when a new tenant-owned table or tenant-scoped endpoint is added without being covered.

## Scope
- In: SQL layer (as `app_user` and `app_worker`, real logins, real RLS), API layer (in-process Axum with
  real DB), background jobs, the SECURITY DEFINER doors (ADR-0002 A1.3/A1.7), coverage registries,
  mutation "canaries" that prove the suite catches broken isolation.
- Out (do NOT do here): the role × endpoint **permission matrix** inside one tenant (separate card —
  same harness, different question); performance/load; fixing product code (findings → issues/cards
  for the owning role); object storage and file isolation until a Phase 2 card adds files (then extend
  via AC I-API-10).

## Files / areas locked
- tests/isolation/** (new workspace test crate `isolation-tests`, owner claude-qa per team/OWNERSHIP.md `tests/**`)
- root `Cargo.toml` — **one line** (workspace member), shared hot spot: take the lock from claude-orch at claim time
- .github/workflows/ci.yml — only if the suite needs its own CI step (claude-devops sign-off, ADR-0014)
- ai-workspace/knowledge/testing-conventions.md §isolation (shared with T-0016; same owner)

## Test fixture (shared by every AC)
- Two tenants **A** and **B** (plus **C**, empty) created through the real platform functions, each with
  every role (OWNER … EMPLOYEE), at least one row in **every** tenant-owned table, and one user who is a
  member of **both** A and B.
- Every B value that is a string carries a unique marker (e.g. `zz-tenant-b-<uuid>`), so "B data leaked"
  can be checked by searching any response body, header, log line or error for the marker.
- All data synthetic (CONSTRAINTS rule 21). Fake clock. One throwaway DB per test file (TestDb).

## Acceptance criteria

### A. Coverage is closed-world (the suite fails when something new is not covered)
- [ ] **I-COV-1** Given the migrated database, when the suite lists every table with a `tenant_id` column
  (pg_catalog), then each one is present in the suite's table registry and vice versa; a missing or extra
  entry fails CI with the table name. (Proof: add a throwaway migration with a new tenant table in a probe
  branch → suite red.)
- [ ] **I-COV-2** Given the OpenAPI document, when the suite lists every operation, then each one is
  classified exactly once as `tenant-scoped`, `auth/public` (login, reset, health) or `platform-admin`;
  an unclassified operation fails CI. Every `tenant-scoped` operation gets the API cases in section C
  automatically (generated from the path parameters and request schema), not hand-picked.
- [ ] **I-COV-3** Every function in `backend/crates/db/SYSTEM_FUNCTIONS.md` has at least one
  cross-tenant abuse test in section D; a new definer function without one fails CI.

### B. SQL layer — as `app_user` and as `app_worker`, for every registered table
- [ ] **I-SQL-1 read**: with context A, `SELECT *` returns only rows with `tenant_id = A` and the count
  equals A's seeded count; a lookup of a known **B id** returns 0 rows.
- [ ] **I-SQL-2 insert**: with context A, inserting a row with `tenant_id = B` fails with SQLSTATE `42501`
  (RLS WITH CHECK); verified as B afterwards: no such row.
- [ ] **I-SQL-3 update/delete**: with context A, `UPDATE`/`DELETE … WHERE id = <B id>` affects **0** rows;
  B's row is unchanged (checked as B, column-by-column hash).
- [ ] **I-SQL-4 move**: with context A, `UPDATE … SET tenant_id = B` on A's own row fails (`42501`).
- [ ] **I-SQL-5 fail closed**: no `app.tenant_id` set, set to `''`, or set to a random UUID → every table
  returns 0 rows and every write fails; the `db` layer refuses a tenant query without `TenantContext`
  (typed error, request errors — platform-core §6).
- [ ] **I-SQL-6 pooled-connection leak**: with a pool of size 1, tx 1 sets A and commits; tx 2 on the same
  connection without setting context sees 0 rows; tx 2 setting B sees only B. No code path uses a
  session-level `SET`/`set_config(..., false)` (static check over the code, fails CI on a hit).
- [ ] **I-SQL-7 composite FKs**: for every FK between tenant-owned tables, inserting an A child that points
  at a B parent fails (ADR-0002 A1.5); the catalog check confirms every such FK is `(tenant_id, …)`.
- [ ] **I-SQL-8 catalog hardening** (fails CI with the object name):
  every tenant table has ENABLE **and** FORCE RLS and a policy for ALL commands with both USING and
  WITH CHECK on `app.tenant_id`; every UNIQUE constraint/index on a tenant table includes `tenant_id`
  (otherwise a duplicate error reveals that B has the value); every view over tenant tables is
  `security_invoker = true`; **no materialized view** reads a tenant table (RLS does not apply to MVs);
  runtime roles own nothing, are not superuser/BYPASSRLS, and are **not members** of `app_migrator` or
  `app_definer` (pg_auth_members), so they cannot inherit owner rights.
- [ ] **I-SQL-9 error side channel**: a cross-tenant write that fails returns an error whose message and
  detail contain no B value (marker absent) — checked at the DB error and again at the API error.

### C. API layer — for every `tenant-scoped` operation (generated from I-COV-2)
Caller = A's **OWNER** (highest tenant role), so a pass cannot be explained by a missing permission.
- [ ] **I-API-1 read by id**: every path parameter replaced by a real **B id** → response is `404` with the
  standard error body, **byte-identical** (except request_id) to the response for a random non-existent
  id; the B marker is absent. (No 403: a different status would confirm that B's id exists.)
- [ ] **I-API-2 lists, search, counts, exports**: no response of A contains a B marker or a B id; totals
  and counts equal A's own count; a pagination cursor taken from B's session and replayed in A's session
  returns an error or A-only data.
- [ ] **I-API-3 write with foreign references**: create/update requests whose body references B ids
  (e.g. `legal_entity_id`, `role_id`, `user_id` of B) are rejected (`404`/`422`), and nothing is written in
  A or B (checked by SQL as each tenant).
- [ ] **I-API-4 tenant never taken from the request**: adding `tenant_id` to the body or query, or headers
  such as `X-Tenant-Id: <B>`, changes nothing — the session's tenant is used (ADR-0002 A1.4).
- [ ] **I-API-5 multi-membership user**: a user in A and B with a session for A cannot reach B data with
  that session; "switch company" issues a **new** session and the old token still only reaches A; a
  revoked/expired session reaches nothing (`auth_resolve_session` returns no row).
- [ ] **I-API-6 settings and caches**: A and B both set the same `TenantSetting` / `FeatureFlag` key to
  different values; each tenant reads its own value after warm caches, after a change in the other
  tenant, and after cache expiry.
- [ ] **I-API-7 audit stays in the tenant**: actions in A create audit rows visible only to A; A's audit
  viewer filters cannot return B rows (I-API-2 applied to the audit endpoints).
- [ ] **I-API-8 platform admin**: a PLATFORM_ADMIN session gets `404/403` on every tenant-scoped HR
  operation (platform-core §2 "never reads tenant HR data by default"); `platform_*` functions return
  no HR columns.
- [ ] **I-API-9 logs**: across the whole API run, captured logs at `RUST_LOG=trace` contain no B marker
  in A's requests and every line has `request_id`.
- [ ] **I-API-10 files (when a Phase 2/3 card adds object storage)**: object keys are prefixed by tenant;
  A cannot download, list or overwrite a B object by key or by signed URL. Until then: marked N/A with
  the card ID that will enable it.

### D. Cross-tenant doors (SECURITY DEFINER) and jobs
- [ ] **I-DEF-1** each definer function returns exactly its documented columns (from SYSTEM_FUNCTIONS.md)
  and no tenant HR data.
- [ ] **I-DEF-2** `auth_list_memberships(user)` returns only that user's memberships; there is no way for
  `app_user` to list another user's tenants with a guessed user id **unless** that call is part of the login
  flow (document which).
- [ ] **I-JOB-1** a job enqueued under A runs with `app.tenant_id = A`; its payload is unreadable under any
  other context; tenant A cannot create a claim for B (ADR-0002 A1.7).
- [ ] **I-JOB-2** a worker cannot finish another worker's claim (wrong lease token → rejected); a job that
  tries to read or write B data during execution sees 0 rows / fails.

### E. The suite proves it can fail (mutation canaries)
- [ ] **I-MUT-1** In a throwaway DB, the suite runs against each deliberately broken variant and must go
  **red** for each: (a) policy `USING (true)`; (b) RLS enabled but not FORCED with a runtime role made
  owner; (c) policy without WITH CHECK; (d) a UNIQUE index without `tenant_id`; (e) a view without
  `security_invoker`; (f) a handler query that drops the tenant filter on a table whose RLS is disabled.
  These canaries are automated tests (they apply the break, run the checker function, assert failure).

### F. Runs in CI forever
- [ ] **I-CI-1** The suite runs on every PR that touches `backend/**`, `tests/**` or migrations, is part
  of `ci-gate`, and a red isolation test blocks merge (same rule as every test, CONSTRAINTS §5 rule 2).
- [ ] **I-CI-2** Runtime ≤ 5 minutes on the CI Postgres service (record the measured time); no test is
  retried or skipped silently.
- [ ] **I-CI-3** knowledge/testing-conventions.md §isolation explains how a developer adds a new table or
  endpoint to the registries (a 3-step checklist), with a worked example.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Coverage registry counts (tables / operations / definer functions):
- Mutation canaries: list of variants and the failing test for each:
- CI run link + duration:

## Notes for claude-orch
- The existing T-0009 tests (`backend/crates/db/tests/isolation.rs`, `catalog.rs`) already cover I-SQL-1..5
  and I-SQL-7 for the Phase 1 tables. T-0041 generalises them (registry-driven, every table, both roles),
  adds the API layer and the closed-world checks. The T-0009 tests stay where they are (claude-db's area).
- Next free ID after this card: **T-0042** (T-0038–T-0040 are used by other agents' branches).

## Log
- 2026-12-08 14:45 claude-qa: card drafted from PHASE2_PLATFORM_CORE gates, specs/platform-core.md §6/§12,
  ADR-0002 + A1, and the T-0009 harness. Status BACKLOG until claude-orch confirms and Phase 2 opens.
