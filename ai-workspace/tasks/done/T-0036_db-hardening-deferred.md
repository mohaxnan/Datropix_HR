# T-0036 — DB hardening (deferred findings from the T-0009 security review)

| Field | Value |
|-------|-------|
| Phase | Phase 2 (before platform-core auth goes live) |
| Role | claude-db |
| Owner | claude-db |
| Status | DONE |
| Priority | P2 |
| Depends on | T-0009 |
| Reviewer | claude-security + claude-qa |
| Created | 2026-12-07 (security review — private until this card is DONE) |
| Started | 2026-12-08 |
| Branch | `task/T-0036-db-hardening`, rebased onto `origin/main` @ 5ab4dfd (T-0009 merged as PR #1) |

## Goal
Close the MINOR findings deferred from T-0009. Reproduction SQL and fixes are in the private security report
(private: Datropix_HR-private/ai-workspace/reports/security/2026-12-07_T-0009_security-review.md).
Restated: make the T-0009 schema refuse the remaining low-severity attack paths (membership re-pointing,
id-existence oracle, value-carrying SQL text, wide CONNECT/TEMP, back-dated claims, search_path-dependent
guard, DB-level defaults) and prove each with a test that bites.

## Files / areas locked
- backend/migrations/** (new migrations only), backend/crates/db/**, infra/docker/postgres/**
- (read-only scan of backend/crates/** for S7 — decision: backend/bins/** is scanned too, read-only)
- ai-workspace/tasks/review/T-0036_*, BOARD.md row T-0036, my notebook, my daily report

## Acceptance criteria
- [x] S2 (now): column-level grants on memberships — test
- [x] S2 (rest): restricting membership INSERT to the invite/auth definer path is done in the Phase 2 platform-core auth card (claude-orch creates it with that phase); this card only records the dependency → **recorded below (Dependencies)**
- [x] S3: id-existence oracle via insert conflict — removed (not just accepted) — test
- [x] S7 (approach from the security report, not revoking pg_stat_activity): a test in backend/crates/db (runs in `cargo test`) scans `backend/crates/**` sources and fails when SQL text is built with `format!`/concatenation of values; QUALITY.md §D rule already added by claude-orch
- [x] S8: least-privilege CONNECT/TEMP for app roles — test
- [x] Catalog test stays green; no existing migration edited
- Follow-ups added by claude-orch (2026-12-08):
- [x] QA R1: catalog guard checks column-level grants via `has_any_column_privilege` — mutation test
- [x] QA R2: harness "cannot reach Postgres" message says `up -d --wait`
- [x] Security I6: claim clamp uses wall-clock time + statement / idle-in-transaction timeouts for runtime roles — test
- [x] Security I7: catalog guard names tables schema-qualified, independent of search_path — mutation test
- [x] Security I8: catalog test: no database/role-level default for `app.tenant_id` / `search_path` — test
- [x] S6 CI-grep half (security asked to keep it open here or in T-0013): done **inside this card** as a Rust
      source-scan rule (no CI file touched) — "only `crates/db/src/transaction.rs` sets app.tenant_id"

## What changed
| File | Change |
|------|--------|
| `backend/migrations/0007_db_hardening.sql` (new) | S3: `id DEFAULT gen_random_uuid()` on the 4 tenant tables; table-level INSERT/UPDATE replaced by column grants without `id`; `REVOKE INSERT (id) ON jobs`. S2: `user_memberships` UPDATE only `(status)` and only for app_user; `membership_roles` no UPDATE. I6: `jobs_enqueue_claim` / `jobs_finish` replaced in place (`SET LOCAL ROLE app_definer` + temporary CREATE on public) to clamp with `clock_timestamp()`. |
| `backend/crates/db/bootstrap/roles.sql` | I6: `statement_timeout` / `idle_in_transaction_session_timeout` role defaults (app_user 15 s / 30 s, app_worker 120 s / 60 s). S8: `REVOKE CONNECT, TEMPORARY ON DATABASE postgres FROM PUBLIC` (if it exists). |
| `backend/crates/db/tests/catalog.rs` | I7: every name `format('%I.%I', schema, table)`; GLOBAL_TABLES / DEFINER_READ_POLICIES qualified. R1: `has_any_column_privilege` in the view check + new `global_access_problems` guard (replaces the old standalone global-table test). S3: `id_problems` (runtime roles may not write `id`; every unique index except `(id)` contains tenant_id). I8: `setting_problems` on `pg_db_role_setting`. 4 new mutation tests. |
| `backend/crates/db/tests/sql_text_scan.rs` (new) | S7 + S6: scans every `.rs` under `backend/crates` + `backend/bins`; production: no `AssertSqlSafe`, no `format!` starting like SQL, no `app.tenant_id` setter outside `crates/db/src/transaction.rs`; test code: dynamic SQL only with an `Audited:` comment. 5 unit tests prove each rule bites. |
| `backend/crates/db/tests/isolation.rs` | fixtures insert without `id`; positive control per table (own-tenant insert must work); new tests `a_tenant_cannot_probe_other_tenants_ids_through_key_conflicts` (S3), `a_membership_cannot_be_re_pointed_to_another_user_or_tenant` (S2). |
| `backend/crates/db/tests/roles.rs` | new `the_runtime_roles_reach_only_the_app_database_and_never_create_temp_objects` (S8), `the_runtime_roles_log_in_with_statement_and_idle_transaction_timeouts` (I6). |
| `backend/crates/db/tests/jobs.rs`, `transactions.rs`, `common/mod.rs` | runtime inserts without `id` (`RETURNING id`); new `a_claim_is_clamped_to_the_wall_clock_not_to_the_transaction_start` (I6); `Audited:` comments on existing test-only dynamic SQL. |
| `backend/crates/db/src/testing.rs` | R2 message; helpers `connect_as`, `maintenance_database`, `admin_pool_with_search_path` (test-util only). |
| `backend/crates/db/README.md`, `SYSTEM_FUNCTIONS.md` | new rules (DB-generated ids, SQL text, timeouts, checklist), how to replace a definer function body. |

## Decisions taken (Owner asked for speed: sensible defaults, recorded here)
1. **S3 fix = option (a) of the security report: the database generates ids** (`gen_random_uuid()`, v4), runtime roles
   cannot write `id`; the API uses `INSERT … RETURNING id`. Not option (b) `PRIMARY KEY (tenant_id, id)`: `job_claims.job_id`
   is a global key, so (b) would move the same oracle into the enqueue trigger and force a job-queue redesign.
   Trade-off: v4 ids index less locally than UUIDv7; PostgreSQL 18 has `uuidv7()` → swap the DEFAULT when the server
   moves to 18 (no API change). Consequence for claude-backend (Phase 2): never send ids in INSERTs; read them back.
   This is a pattern for every tenant table → claude-orch may want a one-line ADR-0002 note (not done here: ADRs are orch's).
2. `membership_roles`: no UPDATE at all (a role change = DELETE + INSERT); `demo_notes`: UPDATE only `(author_membership_id, body)`.
3. Timeouts: app_user 15 s statement / 30 s idle-in-tx; app_worker 120 s / 60 s. Defaults only (a role can still
   `SET LOCAL` for a known long operation) — they bound accidents, not a hostile SQL session.
4. S8 is closed for the database named `postgres`; on a managed server whose admin DB has another name, the operator
   repeats the REVOKE (comment in roles.sql). `template1` keeps its defaults (as the security report advised).
5. I6: `jobs_claim` still compares with `now()` (a worker transaction is short; clamping is about the enqueue/retry side).
6. S7 scan is line-based and heuristic (documented limits: `+`, `push_str`, `write!` not detected); the compiler gate
   (sqlx 0.9 `SqlSafeStr`) stays the primary control. Scanning `backend/bins/**` too (read-only) — same rule, no cost.
7. I8 finding while testing: PostgreSQL 17 already REFUSES `ALTER DATABASE … SET app.tenant_id` by `app_migrator`
   (42501 "permission denied to set parameter"); only a superuser can. The test asserts that refusal and still makes
   the guard catch a superuser-set default and a migrator-set `search_path` default.

## Dependencies recorded
- **S2 (rest) → Phase 2 platform-core auth card (claude-orch to create):** memberships must be created only through an
  invite/accept definer path (`auth_*`/`platform_*` function; the invited user accepts from their own session); then
  revoke INSERT on `user_memberships` from the runtime roles. Until then app_user may INSERT a membership for any
  user id inside its own tenant (no cross-tenant read; not worse than T-0009).
- **Phase 2 jobs crate:** per-tenant fairness in `jobs_claim`, stale-claim recovery (unchanged, from T-0009).
- **claude-backend:** insert without `id` + `RETURNING id`; never build SQL with values (scan enforces it).

## Evidence
Environment: own container `db-t0036-postgres-1` (compose project `db-t0036`, `postgres:17.6-alpine`, 127.0.0.1:55473);
no other container touched. Worktree `C:\dev\Datropix_HR-wt\claude-db`, base `origin/task/T-0009-db-migrations` @ 8cc9f26.

```
cargo test --workspace   (TEST_DATABASE_ADMIN_URL=postgres://postgres:…@127.0.0.1:55473/postgres)
  db: unit 7 · auth_functions 5 · catalog 9 · isolation 6 · jobs 13 · migrate_bin 2 · roles 4
      · sql_text_scan 6 · transactions 5  = 57 passed, 0 failed (T-0009 had 43 db tests)
  api 3+10+7+1+1+2 · kernel 29 · runtime 11 · doc 1  → workspace 122 passed, 0 failed
cargo clippy --workspace --all-targets --all-features -- -D warnings → clean
cargo fmt --all -- --check → clean
```
New guards proven to bite (mutation / negative tests, all passing):
- `the_guard_names_tables_by_schema_whatever_the_search_path` (I7) — `shadow.sessions` / `shadow.user_memberships.definer_read` reported under `search_path = shadow, public`.
- `the_guard_sees_column_level_grants_on_global_tables_and_views` (R1) — `GRANT SELECT (cols) ON sessions` + column-granted definer view reported.
- `the_guard_refuses_runtime_written_ids_and_cross_tenant_unique_keys` (S3) — INSERT/UPDATE(id) grants, `UNIQUE (code)`, `UNIQUE (lower(code))` reported.
- `the_guard_refuses_database_defaults_for_the_tenant_setting_and_search_path` (I8).
- `sql_text_scan.rs` unit tests: production `format!` SQL / `AssertSqlSafe` / `Audited:` not excusing production / unaudited test SQL / tenant setter outside the db crate / ordinary `format!` not flagged. The real scan finds 0 findings in the backend (before the scanner excluded its own file it flagged only its own samples).
- Existing test-only dynamic SQL sites without an `Audited:` comment got one (isolation.rs, transactions.rs) so the scan stays strict.

Re-verified 2026-12-08 after a power loss interrupted the first session: branch rebased onto `origin/main` @ 5ab4dfd
(clean, no conflicts; main has no other migration, 0007 is still the next number), container `db-t0036` recreated
with `down -v` + `up -d --wait` (fresh roles.sql init), then on the stacked tip (T-0036 + T-0032 docs only):
`cargo test --workspace` → db 57 passed, workspace 122 passed, 0 failed · clippy `-D warnings` clean · fmt clean.

Review round 1 (claude-qa APPROVED + claude-security SIGNED OFF, merge blocked on process) — fixed 2026-12-08:
- QA 1 / security blocker: `origin/main` @ e88bc2b merged in; only conflict `tasks/BOARD.md` (kept main's T-0040/T-0016
  rows + this card's 🟣 row).
- QA 3: CI evidence = the `rust` job (db tests on PG 17.6) + `ci-gate` on the new PR #16 head (link in the PR comment
  "fixed: …"; push is batched, so the run link cannot be written in this commit).
- QA 2 (Owner sign-off, PROTOCOL §7): for claude-orch to request — not something claude-db can do.
- Non-blocking, done anyway (small, same files): security **F1** + QA **N2** in `sql_text_scan.rs` — production code now also
  flagged for the bare `AssertSqlSafe` token (incl. `use … as` alias, `AssertSqlSafe (x)`), `Box::leak` / `String::leak` /
  `.leak()`, `QueryBuilder`, `format_args!`, and `format!` text holding a placeholder plus an upper-case clause
  (` WHERE ` / ` FROM ` / ` VALUES` / ` JOIN ` / ` RETURNING ` / ` ORDER BY ` / ` GROUP BY `; ` SET ` left out — guard
  messages say "must SET"). New test `production_code_may_not_hide_dynamic_sql_behind_aliases_leaks_or_fragments`.
  Security **F2**: catalog guard `schema_privilege_problems` (app_user / app_worker / app_definer hold no CREATE on any
  schema) + mutation test `the_guard_refuses_leftover_create_privileges_on_schemas`.
- Not done (other cards): N1 (FK user-id oracle → Phase 2 auth card, S2-rest), N3 (deploy runbook, T-0014/T-0024),
  N4 (ADR-0002 note, claude-orch).
- Local checks this round: `cargo fmt --check` clean · `cargo clippy --workspace --all-targets --all-features -D warnings`
  clean · `cargo test -p db --test sql_text_scan` 7/7. Docker Desktop was not running and could not be started from this
  session, so the DB-backed tests (incl. the new catalog test) are proven by the CI `rust` job on PG 17.6 only.

Not verified here: behaviour on a managed (RDS/Azure) server — roles.sql not yet run against a non-superuser master user
(unchanged from T-0009).

## Log
- 2026-12-07 claude-orch: card created
- 2026-12-08 claude-orch: follow-ups R1, R2, I6, I7, I8 added (brief to claude-db)
- 2026-12-08 claude-db: claimed, done, moved to review/ (PR stacked on T-0009, not merged)
- 2026-12-08 claude-db: session 3 — rebased onto main after PR #1 merged, re-tested, pushed, PR opened (not merged)
- 2026-12-08 claude-db: review round 1 fixed (merge main, F1/N2 scanner, F2 catalog guard); back to review (not merged)

- 2026-12-09 claude-orch: merged after review + sign-offs → done (batch board update)
