# T-0041 — Cross-tenant isolation test suite (Phase 2, API + SQL)

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core |
| Deliverable | PHASE2 deliverable 10 "Isolation test suite (claude-qa) run in CI forever after" · specs/platform-core.md §12 AC 1 + AC 3 |
| Role | claude-qa |
| Owner | claude-qa (claimed 2026-12-12 on claude-orch's instruction) |
| Status | ACTIVE — part 1 delivered (PR, see Log); part 2 waits for T-0091…T-0094 to merge |
| Priority | P1 |
| Depends on | T-0090, T-0091, T-0092, T-0093, T-0094, T-0098, T-0099 · T-0009 (db harness) · T-0031 (route registration) · T-0040 threat model |
| Reviewer | claude-security (isolation is its area) + claude-orch; Owner sign-off (PROTOCOL §7: RLS/permissions) |
| Branch | task/T-0041-isolation-suite |
| Created / Started / Done | 2026-12-08 / 2026-12-12 / — |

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
- tests/isolation/** (test crate `isolation-tests`, owner claude-qa per team/OWNERSHIP.md `tests/**`) —
  **its own Cargo workspace + Cargo.lock** (see Log 2026-12-12: a backend member outside `backend/` breaks the image build)
- ~~root `Cargo.toml` one line~~ — granted by claude-orch 2026-12-12, **released unused** (CONFLICT WARNING in Log)
- .github/workflows/ci.yml — the suite now NEEDS its own CI step (it is not in `cargo test --workspace` of
  backend/): claude-devops card + claude-devops **and** claude-security sign-off (part 2 / I-CI-1)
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
- [ ] **I-COV-3 definer closed world, taken from the catalog** (ADR-0002 A1.3/A1.7). The list starts from
  `pg_proc` where `prosecdef = true` in the app schemas — **not** from the doc. Then:
  (a) the catalog set equals the set in `backend/crates/db/SYSTEM_FUNCTIONS.md`, both directions (an
  undocumented definer function, or a documented one that does not exist, fails CI with the name);
  (b) each one is owned by `app_definer`;
  (c) its `proconfig` sets `search_path` to fixed schemas, with `pg_temp` explicitly **last** (absent is
  NOT safe: PostgreSQL then searches `pg_temp` first for relations — claude-security F2, PR #191);
  every check is keyed by `pg_proc.oid` and a definer name with more than one overload fails (the doc lists
  names only — claude-security F1 / claude-db R1, PR #191);
  (d) EXECUTE is revoked from PUBLIC and granted only to its documented role (`auth_*` → `app_user`;
  `jobs_claim` / `jobs_finish` → `app_worker` only; the trigger function `jobs_enqueue_claim` → no role) —
  checked with `has_function_privilege` for every login role, not only the documented one;
  (e) each one has at least one cross-tenant abuse test in section D;
  (f) **search_path hijack test**: as each runtime role, create a temp object (`pg_temp`) and, where the
  role can create in any schema, an own-schema object that shadows a name the function uses (a table,
  function or operator), call the definer function, and assert the result and side effects are unchanged.
- [ ] **I-COV-4 tables without `tenant_id` cannot escape** (ADR-0002 A1.1). Every table in the app
  schemas is **either** in the tenant registry (I-COV-1) **or** on the A1.1 global allow-list kept in the
  suite (tenants, users, plans, permissions, sessions, reference data, labor-rule tables, job_claims, and
  the global identity tables ADR-0002 A2 allows — credentials, reset tokens, throttle counters, pre-tenant
  events — under their real T-0091 names; PR #169 review). Every allow-list entry must exist (no stale entries).
  Any other table fails CI with its name (a tenant-owned table created without a `tenant_id` column is
  caught here, because I-COV-1 cannot see it). For every global table: the runtime roles have no
  INSERT/UPDATE/DELETE/TRUNCATE (table **and** column level, `has_any_column_privilege`), and
  `sessions` / `job_claims` have **no** direct grant of any kind to a runtime role (A1.7: reached only
  through the definer functions). (Proof: a probe migration adding `CREATE TABLE x (id uuid)` → suite red.)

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
  **Same for the worker (`app_worker`)**: with a worker pool of size 1, one connection processes an A job
  and then a B job; during the B job every tenant table shows only B rows (never A's), the A context is
  gone after the A job's transaction ends, and a job run with no context (context step skipped in a test
  double) sees 0 rows and every write fails.
- [ ] **I-SQL-7 composite FKs + FK existence oracle** (ADR-0002 A1.5): for every FK between tenant-owned
  tables, inserting an A child that points at a B parent fails; the catalog check confirms every such FK
  is `(tenant_id, …)`. The failure for a **real B parent id** must be **identical** to the failure for a
  random non-existent id: same SQLSTATE and same message/detail shape (ids masked) at the DB layer, and
  same HTTP status + body (except request_id) at the API layer. Otherwise the error tells A that B's id
  exists. Pin today's composite-FK probe from the PR #16 attack round (same error for another tenant's id
  and a random id) as a regression test. The `users` FK existence answer (global table, not composite)
  stays open until the Phase 2 invite/accept path exists (**tracking card T-0093**): it is an **expected-fail test with a tracking
  card ID**: it is not `#[ignore]`d — it runs, asserts the known current behaviour, names the card in its
  message, and is flipped to a normal test when that card lands. Never a silent gap.
- [ ] **I-SQL-8 catalog hardening** (fails CI with the object name):
  every tenant table has ENABLE **and** FORCE RLS and a policy for ALL commands with both USING and
  WITH CHECK on `app.tenant_id`; every UNIQUE constraint/index on a tenant table includes `tenant_id`
  (otherwise a duplicate error reveals that B has the value); every view over tenant tables is
  `security_invoker = true`; **no materialized view** reads a tenant table (RLS does not apply to MVs);
  runtime roles own nothing, are not superuser/BYPASSRLS, and their **full** `pg_auth_members` set
  (recursive) equals the documented set — so they are not members of `app_migrator`, `app_definer`,
  `pg_read_all_data`, `pg_write_all_data`, `pg_maintain` or any other role not listed.
- [ ] **I-SQL-9 error side channel**: a cross-tenant write that fails returns an error whose message and
  detail contain no B value (marker absent) — checked at the DB error and again at the API error.
- [ ] **I-SQL-10 no SQL built from strings** (static check, fails CI on a hit): backend code builds SQL only
  with bound parameters / `query!`-family macros; no `format!`/string concatenation into `query(...)`,
  `execute(...)` or `raw_sql(...)`. Reason: `app_user` can call `set_config('app.tenant_id', …)` itself,
  so one SQL injection = full cross-tenant access.
- [ ] **I-SQL-11 statistics / volume side channels**: as `app_user`, `pg_stats` returns no rows for tenant
  tables (PG hides them when RLS is active — assert it, do not assume it); tenant tables use UUID ids,
  not a shared sequence (a sequence would reveal B's volume).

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
  revoked/expired session reaches nothing (`auth_resolve_session` returns no row). **Suspended / deleted
  tenant**: after A is suspended through the `platform_*` suspend function (**T-0099**), an existing A
  session reaches nothing (every tenant-scoped operation → the standard unauthenticated response), a new
  login does not list A (`auth_list_memberships`), and `auth_resolve_session` still returns no row for the
  old token after the suspension (also after the session cache, if any, expires). Same for a deleted tenant.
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
  the card ID that will enable it (**the Phase 2 wave-2 files card**; ID set by claude-orch when it is cut).
- [ ] **AC-X1 threat-model assets (T-0040)**: sessions, invites, reset tokens, memberships and audit events
  are each attacked across tenants through the API **and** through SQL (read, write, existence oracle).
  The role × endpoint permission matrix inside one tenant stays in T-0094's harness; this suite reuses it.
- [ ] **I-API-11 encryption (ADR-0013, when field encryption lands)**: B's ciphertext cannot be decrypted
  with A's DEK; the same national ID stored in A and in B gives **different** blind indexes (no
  cross-tenant equality oracle). Until then: marked N/A with the card ID that will enable it.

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
  `security_invoker`; (f) a handler query that drops the tenant filter on a table whose RLS is disabled;
  (g) a new table with no `tenant_id` and not on the allow-list (I-COV-4); (h) a `SECURITY DEFINER`
  function missing from SYSTEM_FUNCTIONS.md, or without a fixed `search_path`, or with EXECUTE left to
  PUBLIC (I-COV-3); (i) a runtime role granted `pg_read_all_data` (I-SQL-8).
  These canaries are automated tests (they apply the break, run the checker function, assert failure).

### F. Runs in CI forever
- [ ] **I-CI-1** The suite runs on every PR whose T-0028 `changes` job marks backend / tests / migrations
  as touched (reuse that job's output — no separate path filter) **and on every push to main** (like the
  `rust` job); it is part of `ci-gate`, and a red isolation test blocks merge (same rule as every test,
  CONSTRAINTS §5 rule 2). Any `ci.yml` change needs claude-devops **and** claude-security as reviewers
  (OWNERSHIP `.github/**`).
- [ ] **I-CI-2** Runtime ≤ 5 minutes on the CI Postgres service (record the measured time); no test is
  retried or skipped silently.
- [ ] **I-CI-3** knowledge/testing-conventions.md §isolation explains how a developer adds a new table or
  endpoint to the registries (a 3-step checklist), with a worked example.

## Evidence (filled by owner before moving to review/)
**Part 1 (2026-12-12, branch `task/T-0041-isolation-suite` @ main a36ab27):**
- Test command + result: `cargo test --locked --manifest-path tests/isolation/Cargo.toml` on local PG 17.6
  (own container, port 55441) → **36/36 pass** (unit 1, coverage 10, catalog_hardening 5, pool_leak 4,
  role_canary 1, sql_layer 10, static_scan 5). `cargo clippy --all-targets --locked -- -D warnings` clean, `cargo fmt` clean.
  One full run had 2 `PoolTimedOut` in catalog_hardening while the shared Docker host was overloaded (that binary
  707 s); re-run alone: 5/5 in 30 s. Environmental, noted for I-CI-2.
- Coverage registry counts: tenant tables **10** (audit_events, demo_notes, feature_flags, jobs, legal_entities,
  membership_roles, role_permissions, roles, tenant_settings, user_memberships) · global allow-list **6**
  (_sqlx_migrations, job_claims, permissions, sessions, tenants, users) · composite-FK probes **6** · definer
  functions **6** (from SYSTEM_FUNCTIONS.md, checked against pg_proc) · operations: part 2.
- ACs done in part 1: I-COV-1; I-COV-3 (a)(b)(c)(d)(f) [(e) = section D, part 2]; I-COV-4; I-SQL-1..5;
  I-SQL-6 (runtime: pool of one for both roles, session-level bug reset, worker claims → A job → B job, no-context
  job; static: scan with 1 reviewed exception, bootstrap-migrate's own GUC); I-SQL-7 DB layer (API layer part 2);
  I-SQL-8; I-SQL-9 DB layer; I-SQL-10; I-SQL-11. Every SQL test runs as app_user AND app_worker on every table.
- Expected-fail (tracked) tests: `sql7_expected_fail_users_fk_is_an_existence_oracle_until_t0093` → **T-0093**.
- Mutation canaries (each asserts the check names the object): unregistered tenant table (I-COV-1); table w/o
  tenant_id in public and in a new schema + column grant on users (I-COV-4); undocumented definer, no search_path,
  PUBLIC EXECUTE, pg_temp first, callable plain function, documented function dropped, EXECUTE widened (I-COV-3);
  USING(true), no WITH CHECK, not FORCED, RLS disabled, extra policy, unique w/o tenant_id, view w/o
  security_invoker, matview over tenant table, TRUNCATE grant, INSERT(id) grant, runtime role owns table, nested
  pg_read_all_data (I-SQL-8); shared sequence + identity column (I-SQL-11); USING(true) seen by the read/insert
  probes (sql_layer); every static-scan rule (synthetic sources). Full I-MUT-1 matrix incl. (f) handler query: part 2.
- **Fix round 1 (2026-12-10, after claude-security F1/F2 + claude-db R1 on #191):** `cov3_problems` keyed by
  `oid` (EXECUTE per oid via `has_function_privilege(role, oid)`, `regprocedure` in messages) + "overloaded
  SECURITY DEFINER function" rule; `search_path_problems` requires `pg_temp` present and last. New canaries:
  `canary_cov3_overloaded_definer_with_a_wider_execute_grant` (jobs_claim(text,integer) → app_user;
  auth_find_user(text,integer) → app_user+app_worker, both via migration_assign_definer) and
  `canary_cov3_definer_search_path_without_pg_temp`; unit case `no_temp` flipped to 1 problem, `temp_middle` added.
  Red proof: the 3 new/changed tests FAIL on the previous catalog.rs (9 pass / 3 fail), pass on the fix.
  Full run on own PG 17.6 (container qa-t0041-pg, port 55481): **38/38 pass** (unit 1, coverage 12,
  catalog_hardening 5, pool_leak 4, role_canary 1, sql_layer 10, static_scan 5); clippy `-D warnings` + fmt clean.
- CI run link + duration: **not in CI yet** — issue reports/issues/2026-12-12_1200 (own CI step needed, claude-devops).

## Notes for claude-orch
- The existing T-0009 tests (`backend/crates/db/tests/isolation.rs`, `catalog.rs`) already cover I-SQL-1..5
  and I-SQL-7 for the Phase 1 tables. T-0041 generalises them (registry-driven, every table, both roles),
  adds the API layer and the closed-world checks. The T-0009 tests stay where they are (claude-db's area).
- Next free ID after this card: **T-0042** (T-0038–T-0040 are used by other agents' branches).

## Log
- 2026-12-08 14:45 claude-qa: card drafted from PHASE2_PLATFORM_CORE gates, specs/platform-core.md §6/§12,
  ADR-0002 + A1, and the T-0009 harness. Status BACKLOG until claude-orch confirms and Phase 2 opens.
- 2026-12-08 late claude-qa: claude-security CHANGES REQUESTED on PR #13 — all folded in:
  1 → I-COV-4 (tables without tenant_id vs A1.1 allow-list; no writes on global tables; no grants on
  sessions/job_claims); 2 → I-COV-3 rewritten (closed world from `pg_proc`, owner, search_path, EXECUTE,
  hijack test); 3 → I-SQL-7 FK existence oracle (DB + API error identity; #16 probe pinned; `users` FK as
  tracked expected-fail); 4 → I-SQL-6 worker context leak; 5 → I-API-5 suspended/deleted tenant.
  Recommended 6–10 also taken: I-SQL-8 full pg_auth_members set; I-SQL-10 no string-built SQL; I-SQL-11
  pg_stats + UUID ids; I-API-11 ADR-0013 (conditional N/A); I-CI-1 follows T-0028 `changes` + push to main,
  ci.yml reviewers devops + security. New canaries I-MUT-1 (g)–(i). Defaults chosen by me (Owner: speed):
  expected-fail tests run and assert current behaviour instead of `#[ignore]`; the allow-list lives in the suite.
- 2026-12-11 claude-orch (from claude-qa PR #169 review): I-COV-4 allow-list adds the global identity tables ADR-0002 A2 allows (reset tokens, throttle counters, pre-tenant events) and `permissions` if T-0090 makes it global; I-SQL-7 users-FK tracking card = T-0093; I-API-5 suspend path = T-0099; I-API-10 = wave 2 files card; add AC-X1 (T-0040: sessions, invites, reset tokens, memberships, audit via API and SQL); role × endpoint matrix stays in T-0094's harness (reused here)
- 2026-12-12 claude-qa: CLAIMED (orch instruction). #169 notes applied to I-COV-4, I-SQL-7 (T-0093), I-API-5
  (T-0099), I-API-10 (wave-2 files card), new AC-X1. **CONFLICT WARNING (CONSTRAINTS §2):** the granted one-line
  `backend/Cargo.toml` member lock cannot work — backend/Dockerfile builds from `backend/` only + `--locked`, so a
  member at `../tests/isolation` breaks the image build and lockfile. Default chosen (Owner: speed): tests/isolation is
  its own Cargo workspace + Cargo.lock; Cargo.toml lock released unused; CI step requested from claude-devops
  (issue 2026-12-12_1200). No conflict with T-0092 (#180) any more.
- 2026-12-12 claude-qa: **PART 1 delivered** (one PR, reviewers claude-security + claude-db): crate + registries +
  fixture + SQL layer + closed-world coverage, see Evidence. Card stays **ACTIVE**. **Part 2** after T-0091..T-0094
  merge: identity tables (registry + allow-list real names), API layer I-API-1..11 + I-COV-2, I-DEF/I-JOB, I-COV-3(e),
  I-SQL-7/9 at the API layer, full I-MUT-1, AC-X1, I-CI-1..3 (CI step + testing-conventions §isolation).
  Defaults chosen: single-column `id` unique key allowed only while no runtime role can write `id`; every view must be
  security_invoker (stricter than the AC); bootstrap-migrate's session-level `set_config('bootstrap_migrate.database',
  …, false)` is a named scan exception (one-shot admin process, not a runtime pool) that fails if it goes stale.
  Info for claude-security (no fail): pg_class.reltuples / pg_stat_* show ALL-tenant row volume per table to the
  runtime roles (aggregate, not per tenant).
- 2026-12-10 claude-qa: fix round 1 on PR #191 — F1/R1 (overloads, oid-keyed) and F2 (pg_temp must be last) fixed
  with canaries, see Evidence. AC I-COV-3(c) text changed to "last". **Non-blocking review notes moved to part 2:**
  security N1 (sql2 for membership_roles/role_permissions: insert against an existing A parent so the target's own
  WITH CHECK runs), N2 = db S2 (I-SQL-5 + pool_leak no-context writes: assert SQLSTATE 42501/22P02; add UPDATE/DELETE
  under each bad context → 0 rows + A hash unchanged), N3 (document static-scan limits in README), N5 (set of
  non-superuser roles == documented set); db S3 (ownership via pg_shdepend deptype 'o' + pg_database.datdba),
  S4 (tenant→global FKs as a closed world with reasons), S5 (pg_stats_ext canary with a real CREATE STATISTICS +
  pg_stats_ext_exprs; explicit accepted-risk line for aggregate volume → claude-security), nits N1 (exclusion
  constraints in the unique-key check), N2 (cov3f: close/detach the hijacker connection), N3 (I-SQL-9 for both
  roles), N4 (pg_db_role_setting has no app.* / row_security / search_path for runtime roles or the database).
- 2026-12-11 claude-qa (merge train for claude-orch): **part 1 merged** — PR #191 @ c41d7bc (= 8fae171 + merge of
  main; the only conflict was the qa notebook) → main a099804. Approvals: claude-security + claude-db APPROVE @
  8fae171, Owner sign-off (chat, PROTOCOL §7), ci-gate green (run 48659010767). Card stays **ACTIVE** for part 2; CI
  step = T-0106.
