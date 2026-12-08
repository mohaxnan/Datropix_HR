# T-0009 — PostgreSQL, migrations, DB roles

| Field | Value |
|-------|-------|
| Phase | Phase 1 — Foundation |
| Deliverable | D1.3 |
| Role | claude-db |
| Owner | claude-db |
| Status | DONE |
| Priority | P1 |
| Depends on | T-0008 |
| Reviewer | claude-qa |
| Branch | task/T-0009-db-migrations (worktree C:\dev\Datropix_HR-wt\T-0009) |
| Created / Started / Done | 2026-12-07 / 2026-12-07 / — |

## Goal
Local Postgres + migration flow + the non-privileged app role required by ADR-0002.

## Scope
- In: Docker Compose Postgres, migration tool, app_user/app_migrator roles, test DB per test run, choose sqlx vs SeaORM (recommend sqlx) and record it.
- Out (do NOT do here): Business tables.

## Files / areas locked
- backend/migrations/
- backend/crates/db/**
- infra/docker/**
- backend/Cargo.toml + backend/Cargo.lock (add the `db` member and `sqlx` dependency only; no other card holds them)
- .env.example (append the T-0009 section only, per its append-only rule)
- backend/README.md (one row) + ai-workspace/context/code-structure.md (its own rule: whoever changes the structure updates it)
- ai-workspace/reports/issues/2026-12-07_2139_health-db-check-wiring.md (new)

## Acceptance criteria
- [x] Migrations run up from empty DB in CI — runs in CI since T-0030 (run 47931490587: 43 db tests, none skipped); also proven against a real Postgres 17.6 locally (every db test migrates a fresh empty DB; `migrate_bin.rs` runs the `migrate` binary on an empty DB, twice). CI Postgres service added by T-0030.
- [x] Roles per ADR-0002 A1.2 (app_migrator, app_user, app_worker, app_definer); tests: runtime roles not superuser, no BYPASSRLS, own no table
- [x] `tenants` table + ONE demo tenant-owned table with ENABLE+FORCE RLS and the NULLIF policy (ADR-0002 §3)
- [x] `db` crate helper: tx with `set_config('app.tenant_id', $1, true)`; refuses tenant queries without TenantContext
- [x] Tests: isolation A↔B, no context → error + zero rows, composite-FK cross-tenant reference rejected
- [x] CI catalog test: any table with tenant_id lacking ENABLE+FORCE RLS+policy fails the build (proven by mutation, see Evidence)
- [x] Definer functions auth_find_user / auth_list_memberships / auth_resolve_session / jobs_claim / jobs_finish + the jobs→job_claims enqueue trigger created and tested (ADR-0002 A1.3, A1.7); listed in SYSTEM_FUNCTIONS.md
- [moved] /health checks DB connectivity — **moved to T-0035** (claude-orch decision, fix round 2026-12-07). DB half done here: `Database::ping()`, tested up/down. Wiring into `/health` (bins/api + contract) belongs to the backend card; see issue `reports/issues/2026-12-07_2139_health-db-check-wiring.md`.

## Evidence (filled by owner before moving to review/)
Branch `task/T-0009-db-migrations`, commits b2d6957..HEAD. Postgres `postgres:17.6-alpine` (docker 29.6.2), Rust 1.100.1.

**Decision: sqlx 0.9.1** (not SeaORM): explicit SQL + explicit transactions are what RLS correctness depends on; an ORM hides them. Runtime query API (no `query!` macros yet: they need a live DB or committed `.sqlx` data in every build). Features: postgres, runtime-tokio, tls-rustls-ring-webpki, macros, migrate, uuid, chrono, json. Recorded in `backend/Cargo.toml` + `backend/crates/db/README.md`.

**Checks (inside backend/)**
- `cargo fmt --all -- --check` → OK
- `cargo clippy --workspace --all-targets --all-features -- -D warnings` → Finished, 0 warnings
- `cargo test --workspace` → 97 passed, 0 failed (db 41 = 7 unit + 34 integration on real Postgres; api 24; kernel 20 + 1 doctest; runtime 11)

**AC → test map (`backend/crates/db/tests/`)**
| AC | Tests |
|----|-------|
| roles | `roles.rs`: `no_app_role_is_privileged_and_only_the_migrator_and_definer_own_objects` (no SUPERUSER/BYPASSRLS/CREATEDB/CREATEROLE/REPLICATION; app_user/app_worker/app_definer own no relation; runtime roles own no function, are members of no role; every table owned by app_migrator) · `the_runtime_roles_really_log_in_as_themselves_and_cannot_escalate` (real logins; SET ROLE, CREATE TABLE, DISABLE/NO FORCE RLS, DROP POLICY, reading job_claims/sessions, calling the migration helper → 42501) |
| tables + RLS | migrations 0002 (tenants, users), 0003 (user_memberships, membership_roles), 0005 (jobs), 0006 (`demo_notes` = reference template) · `catalog.rs::every_tenant_table_has_exactly_the_nullif_tenant_policy_for_runtime_roles` compares the policy text to ADR-0002 §3 exactly |
| db helper | `transactions.rs`: tenant set transaction-locally and never leaks through a 1-connection pool; a session-level `SET` bug cannot poison later transactions; dropped tx rolls back; `ping` up/down · `isolation.rs::without_tenant_context_…`: `begin_for_request(anonymous)` → `DbError::MissingTenantContext` |
| isolation | `isolation.rs` (app_user AND app_worker): read only own rows in all 4 tenant tables · insert for B → 42501 · update/delete of B → 0 rows, moving a row to B → 42501, no UPDATE/DELETE on jobs · no GUC / `''` GUC / SystemTx → 0 rows, insert → 42501 · composite FK cross-tenant → 23503 (also for the table owner) |
| catalog (CI guard) | `catalog.rs` (5 tests): every non-global table with tenant_id has ENABLE+FORCE RLS + exact NULLIF policy, UNIQUE (tenant_id, id), composite tenant FKs; the set of tenant tables == the isolation-tested list; only A1.1 global tables may lack tenant_id; extra policies only `FOR SELECT TO app_definer`; runtime roles have no rights on global tables |
| definer functions | `auth_functions.rs` (5): exact columns, e-mail normalization, cross-tenant membership list (active only), live/expired/revoked/unknown/disabled sessions, session bound only to a member tenant (23503), app_worker cannot call auth_* · `jobs.rs` (11): enqueue → claim with caller's tenant; B-job from A → 42501; direct job_claims write → 42501; trigger's own check (reached via superuser) refuses; claim returns ids only across tenants, never twice, SKIP LOCKED with 2 concurrent workers, kind/due-time/argument validation; payload readable only under the job's tenant; done/retry/dead, retry_at, max_attempts → dead, max_attempts=1 (external write) never retried; other worker / unknown claim → 42501; app.tenant_id restored after jobs_finish; app_user cannot call jobs_* · `catalog.rs::definer_functions_match_system_functions_md_and_are_locked_down` (owner app_definer, search_path set, no PUBLIC EXECUTE, result signature + EXECUTE grants == SYSTEM_FUNCTIONS.md) |
| migrate | `migrate_bin.rs`: empty DB → all versions applied; second run no-op; logs contain no password; runtime role → refused, nothing applied |

**Mutation proof of the catalog guard** (temporary migration 0007, removed before commit):
1. table with tenant_id, RLS enabled not forced, policy `USING (true)`, no UNIQUE → 3 catalog tests FAIL: "ROW LEVEL SECURITY not FORCED", "USING/WITH CHECK differ from ADR-0002 §3 (got Some("true") / None)", "UNIQUE (tenant_id, id) missing".
2. perfectly-formed tenant table not in the isolation list + undocumented definer function `probe_door` → FAIL "every tenant table needs an isolation test" and "database definer functions differ from SYSTEM_FUNCTIONS.md".

**Bugs the tests caught during the work (fixed):** GRANT/REVOKE on a function issued after `ALTER … OWNER TO app_definer` are silently ignored → PUBLIC kept EXECUTE on every definer function; fixed by `migration_assign_definer(fn, execute_roles)` which sets grants first. `CREATE TRIGGER` needs EXECUTE → trigger created before the owner change.

**CI (done in T-0030):** service `postgres:17.6-alpine` with `POSTGRES_PASSWORD`; env `TEST_DATABASE_ADMIN_URL=postgres://postgres:<pw>@localhost:<port>/postgres` (host must be localhost/127.0.0.1/::1/postgres). The harness runs `bootstrap/roles.sql` itself. Without Postgres the db tests FAIL by design (they must never silently skip).

**Not verified / limits:** role bootstrap on a managed AWS/RDS master user (only on a local superuser) · passwords with URL-special characters in `TestDb::url_as` (not percent-encoded; test password is plain) · stale `running` claims after a worker crash are not recovered (Phase 2 jobs crate) · scheduled/recurring jobs, outbox (Phase 2) · `membership_roles.role_code` is free text until Phase 2 adds the per-tenant roles catalog.

## Fix round 1 (2026-12-07) — security review PR #18 + QA review PR #20
Scope set by claude-orch: fix S1, S4, S5, S6 and QA 1–6 here; S2, S3, S7, S8 deferred to new cards; /health AC → T-0035.
Merged `origin/main` (2a83a98) first; conflict in `ai-workspace/context/code-structure.md` resolved (kept both: T-0009 rows + T-0010 contract commands).

| Item | Fix | Proof (test) |
|------|-----|--------------|
| S1 MAJOR — extra policies | `catalog.rs` `DEFINER_READ_POLICIES` allow-list of exact `(table, policy)` pairs; anything else (any table, any command, any role) fails | `the_guard_allows_definer_read_policies_only_on_the_listed_tables`: `definer_read ON demo_notes` and `definer_write ON user_memberships` → both reported, nothing else |
| QA 1 MAJOR — only `public` checked | every guard query (relations, policies, FKs, definer functions, callable functions) runs over ALL non-system schemas; relkinds `m`/`f` refused; views usable by runtime roles must be `security_invoker`; `roles.rs` ownership check too | `the_guard_inspects_every_schema_not_only_public`: QA's exact probe (`hr.leaky` + undocumented `hr.probe_door`) + a materialized view + a definer-rights view → 10 problems reported |
| QA 2 — column rules + FK pairing | `tenant_id` must be `uuid NOT NULL` with `FOREIGN KEY (tenant_id) REFERENCES tenants (id)`; FKs between tenant tables compared position-by-position (`WITH ORDINALITY`) | `the_guard_enforces_tenant_id_column_rules_and_composite_key_pairing`: nullable tenant_id, no tenants FK, swapped `(membership_id, tenant_id) → (tenant_id, id)` → exactly those 3 reported |
| QA 3 — merge main | done (merge commit 1e1e763); fmt/clippy/tests re-run on the merged tree | see Checks |
| QA 4 — write isolation forced | `TENANT_TABLES` now carries an insert fixture per table; `isolation.rs` runs insert-for-B, UPDATE/DELETE of B, move-to-B on EVERY entry, for app_user AND app_worker, both directions (privilege-aware: no privilege → 42501, privilege → 0 rows); catalog test keeps `TENANT_TABLES` == catalog tenant tables | `a_tenant_cannot_insert_update_delete_or_move_rows_of_another_tenant`, `every_tenant_table_has_read_and_write_isolation_fixtures` |
| QA 5 — max_attempts default | `jobs.max_attempts DEFAULT 1` (ADR-0010: no automatic retry unless explicitly marked safe) | `retries_stop_at_max_attempts_and_the_default_is_no_retry` (insert without max_attempts → 1 → retry = dead) |
| QA 6 — healthcheck | `psql -h 127.0.0.1 … -d datropix` counting the 4 roles (TCP is closed during init); README/compose comments say `up -d --wait` | own project `db-t0009fix` on :55471: `up -d --wait` → Healthy; log shows init (10-bootstrap.sh, CREATE DATABASE) finished before the final server; roles present |
| S4 — jobs_finish trusts worker id | `jobs_claim` returns a random `lease_token` per claim (stored in `job_claims`, CHECK running ⇔ lease set); `jobs_finish(job_id, lease_token, …)` requires it; worker id = label only; old `(uuid, text, …)` signature gone | `finishing_needs_the_lease_of_the_current_claim_not_a_worker_id`: guessed / other claim's / NULL lease, unknown job → 42501; lease of an EARLIER attempt cannot finish the next attempt; old signature → 42883 |
| S5 — queue jumping | `CHECK (isfinite(run_at))` on jobs; trigger stores `greatest(run_at, now())`; `jobs_finish` refuses an infinite `retry_at` | `a_tenant_cannot_jump_the_queue_with_an_infinite_or_past_run_at`: ±infinity → 23514; run_at 1970 → clamped, tenant B's earlier job claimed first; retry_at infinity → 22023 |
| S6 — pool reset | `Database` pools run `RESET ALL` in `after_release` (failure → connection closed); TestDb runtime pools use the same hook | `the_pool_resets_a_session_level_tenant_before_the_connection_is_reused`: negative control (raw pool, no hook) leaks B; real pool, same backend pid → `''` and 0 rows; also after a SET inside a committed TenantTx |

Deferred (not here, per claude-orch): S2, S3, S7, S8; the CI grep half of S6 (CI files = claude-devops).

**Checks on the merged tree (inside backend/, Postgres 17.6 = own compose project `db-t0009fix`, 127.0.0.1:55471):**
- `cargo fmt --all -- --check` → OK
- `cargo clippy --workspace --all-targets --all-features -- -D warnings` → Finished, 0 warnings
- `cargo test --workspace` (TEST_DATABASE_ADMIN_URL → :55471) → **108 passed, 0 failed** (db 43 = 7 unit + auth 5, catalog 6, isolation 4, jobs 12, migrate_bin 2, roles 2, transactions 5; api 24; kernel 29 + 1 doctest; runtime 11)

**Not verified:** CI run with a Postgres service (waits for PR #17 / T-0030; then merge main again) · everything listed under "Not verified / limits" above still stands.

## Merge main after T-0030 (2026-12-08) — public repo mohaxnan/Datropix_HR, PR #1
- Merged `origin/main` (86206f2: T-0030 CI Postgres service + T-0037 public/private split) → merge commit fb6bb62. No conflicts; no file in my zone changed by main (main brought `.github/**`, ai-workspace docs only).
- CI (`.github/workflows/ci.yml`) now runs a `postgres:17.6-alpine` service with `TEST_DATABASE_ADMIN_URL` + `TEST_DATABASE_ROLE_PASSWORD`; the harness (`src/testing.rs`) reads both, so the db tests run (they FAIL without a server, never skip). The "RLS catalog test" step finds `crates/db/tests/catalog.rs` and runs it.
- Checks on the merged tree (own compose project `db-t0009ci`, Postgres 17.6, 127.0.0.1:55471):
  - `cargo fmt --all -- --check` → OK
  - `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` → 0 warnings
  - `cargo test --workspace --locked` → **108 passed, 0 failed, 0 ignored** (db 43: 7 unit + auth 5, catalog 6, isolation 4, jobs 12, migrate_bin 2, roles 2, transactions 5)
- CI run on GitHub: link in the PR #1 comment "ready for re-review" (push happens after this evidence is written).

## Log
- 2026-12-07 claude-orch: card created
- 2026-12-07 claude-db: claimed; built compose + roles bootstrap + migrations 0001–0006 + db crate + 41 tests; all green; /health wiring split out as issue; moved to review/
- 2026-12-07 claude-db: fix round 1 (security PR #18 S1/S4/S5/S6 + QA PR #20 items 1–6); merged main; 108 tests green; /health AC moved to T-0035; card stays in review/
- 2026-12-08 claude-db: merged main after T-0030 (CI Postgres) in the public repo; 108 tests green locally; pushed once; CI watched; PR #1 marked ready for re-review; card stays in review/

- 2026-12-08 claude-orch: APPROVED by claude-qa + claude-security (re-review), area sign-offs devops/backend/orch, Owner go-ahead → done. Follow-ups R1/R2 (QA) and I6–I8 (security) go to T-0036.
