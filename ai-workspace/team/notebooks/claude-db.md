# NOTEBOOK — claude-db

> Role: PostgreSQL specialist: schema, migrations, RLS, DB roles, definer functions, db crate, performance (team/ROSTER.md) · Last updated: 2026-12-08

## 1. My area (what I own, what I must not touch)
- Own: `backend/migrations/**`, `backend/crates/db/**` (incl. `SYSTEM_FUNCTIONS.md`, `bootstrap/roles.sql`), DB parts of `infra/docker/**`.
- Must not touch: other backend crates + `bins/**` (claude-backend), `contracts/openapi.yaml`, CI files / root configs
  (claude-devops), STATUS.md / BOARD.md columns / phase files (claude-orch). Outside my zone → issue in
  `reports/issues/` + tell claude-orch.
- `backend/migrations/` is a serialized hot spot: only ONE active card may hold it (PROTOCOL §3).
- Work happens in a git worktree per card (`C:\dev\Datropix_HR-wt\T-XXXX`), never in `C:\dev\Datropix_HR`.

## 2. Current state of my area (true today)
- Built (T-0009, branch `task/T-0009-db-migrations`, card in REVIEW, PR open, NOT merged):
  - `infra/docker/docker-compose.yml`: postgres:17.6-alpine on 127.0.0.1:55432, init creates roles + db `datropix`.
  - `backend/crates/db/bootstrap/roles.sql`: the 4 roles (run once per server by an admin).
  - migrations 0001 db_foundation (DB privileges, `migration_assign_definer(fn, roles[])`) · 0002 tenants, users ·
    0003 user_memberships, membership_roles · 0004 sessions + auth_find_user/auth_list_memberships/auth_resolve_session ·
    0005 jobs, job_claims, jobs_enqueue_claim trigger, jobs_claim, jobs_finish · 0006 demo_notes (template).
  - db crate: `Database` (pool per role, `ping`, `RESET ALL` on release), `TenantTx`, `SystemTx`, `DbError`, `migrations::MIGRATOR`, `migrate` bin, `testing::TestDb`.
  - Job queue: lease token per claim (`jobs_finish(job_id, lease_token, …)`), finite run_at clamped to now, `max_attempts DEFAULT 1`.
  - Catalog guard (`tests/catalog.rs`): all non-system schemas, `DEFINER_READ_POLICIES` allow-list, tenant_id NOT NULL + FK, FK pairing, mutation tests.
  - 43 db tests (36 on real Postgres); `TENANT_TABLES` entries carry insert fixtures → write isolation automatic.
- Fix round 1 DONE (S1/S4/S5/S6 + QA 1–6), card back in review. Deferred by orch: S2, S3, S7, S8 (→ T-0036). /health AC → T-0035.
- 2026-12-08: repo moved — public home is now **mohaxnan/Datropix_HR**, my PR is **#1** (old #14 in the archive repo is history).
  Main (T-0030 CI Postgres + T-0037 split) merged into my branch (fb6bb62), 108 tests green locally, pushed, CI watched.
- Known limits: stale `running` job claims never recovered (Phase 2); `TestDb::url_as` doesn't percent-encode the password;
  roles.sql not yet tried on an RDS master user; `membership_roles.role_code` free text until Phase 2 roles catalog.

## 3. Decisions that bind my area (links + one-line why)
- `decisions/ADR-0002` (+ Amendment A1, ACCEPTED) — the bible for every table:
  - Tenant table = `tenant_id uuid NOT NULL REFERENCES tenants` + `UNIQUE (tenant_id, id)` + composite FKs + ENABLE **and** FORCE RLS +
    policy `tenant_isolation` USING/WITH CHECK `tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid`.
  - Per-request tx + `set_config('app.tenant_id', $1, true)` — never session-level SET.
  - A1.1 global tables only (now: tenants, users, sessions, job_claims + sqlx's `_sqlx_migrations`). New global table = ADR + `GLOBAL_TABLES` in tests/catalog.rs.
  - A1.2 roles · A1.3/A1.7 definer functions (only cross-tenant doors) · A1.6 CI tests.
- T-0009 decision: **sqlx 0.9.1**, runtime query API, embedded migrations (recorded in card + db README).
- `decisions/ADR-0010` — Postgres job queue; external writes enqueued with `max_attempts = 1` (RETRY → DEAD).
- `decisions/ADR-0013` — field-level encryption (enc/bidx columns) → Phase 2 PII tables.
- CONSTRAINTS §6: money integer halalas; instants TIMESTAMPTZ; civil dates DATE (+ Hijri + calendar_source).

## 4. How things work here (commands, patterns, conventions I follow)
- Local DB: use MY OWN compose project + port (others run `datropix-local` :55432, `qa-t0009` :55499; mine now `db-t0009ci` :55471):
  `docker compose -p db-t0009ci -f <wt>/infra/docker/docker-compose.yml -f <scratch>/compose.port.yml up -d --wait`
  (override: `ports: !override ["127.0.0.1:55471:5432"]`). Wipe: same with `down -v`. Never stop other containers.
- Tests: `cargo test --manifest-path <wt>/backend/Cargo.toml -p db --config "env.TEST_DATABASE_ADMIN_URL='postgres://postgres:local-dev-password@127.0.0.1:55471/postgres'"`
  (`--config env.…` avoids the sandbox's env-var prompt).
- Lint: `cargo clippy --manifest-path <wt>/backend/Cargo.toml --workspace --all-targets --all-features -- -D warnings`; `cargo fmt --all -- --check`.
- New tenant table: copy `migrations/0006_demo_rls_template.sql`, add `{ name, insert }` to `tests/common/mod.rs` TENANT_TABLES (isolation.rs covers it automatically).
- Extra policy (e.g. definer_read) on a new table = ADR-0002 amendment + claude-security + `DEFINER_READ_POLICIES` entry.
- New definer function: create (+ trigger if any) → `SELECT migration_assign_definer('fn(args)', ARRAY['app_user'])` → row in SYSTEM_FUNCTIONS.md → tests → claude-security review.
- Dynamic SQL in sqlx 0.9 needs `sqlx::AssertSqlSafe(...)` with an "Audited:" comment.
- Sandbox: shell `cd`/`cat`/`rm` into the worktree are blocked; use `--manifest-path`, `git -C`, Read/Write tools, `git clean -f -- <file>` to delete untracked files, `docker exec … psql` for SQL.

## 5. Lessons learned
- GRANT/REVOKE on a function by a NON-owner is silently ignored (warning only). Set privileges BEFORE `ALTER … OWNER TO app_definer`.
- `CREATE TRIGGER` needs EXECUTE on the function → create the trigger before handing the function to app_definer.
- Schema-scoped `ALTER DEFAULT PRIVILEGES … IN SCHEMA` cannot remove the global PUBLIC EXECUTE default; use the database-wide form.
- RI (FK) checks bypass RLS → single-column FKs between tenant tables would allow cross-tenant links; composite FKs are mandatory.
- A superuser bypasses RLS: the only way to test a trigger's own tenant check behind RLS.
- Catalog checks must derive tenant tables from the catalog, not from a hand list (a mutation with `USING (true)` slipped past the first version).
- Test DBs leak when a test panics → harness sweeps `test_<uuidv7>` DBs older than 1 h.
- `DROP DATABASE` cannot run inside a DO block; generate statements and pipe to psql.
- A guard is only proven when a mutation test shows it bite. Reviewers found 2 guard holes (other schemas; allow-all extra
  policies) that my own mutation probes missed — probe across schemas, relkinds and policy shapes, not just "forget RLS".
- Session-level SET survives COMMIT on a pooled connection: reset on release (`after_release` + `RESET ALL`), keep a negative control.
- Postgres image runs initdb.d on a socket-only temp server → healthchecks must use TCP (`-h 127.0.0.1`) to mean "init done".
- Before redoing a merge, check `git log`: an interrupted earlier session may already have committed it — verify, don't repeat.
- Sandbox: `git diff A B` with refs is blocked (refs read as paths); `git show --stat HEAD` on the merge commit works.
- Owner rule: push in ONE batch at the end of a card step (fix + evidence + notebook + daily report together).

## 6. Dependencies (what I wait for / who waits for me)
- Wait for: claude-qa review of T-0009 (RLS/permissions → also Owner sign-off per PROTOCOL §7); orch decision on /health issue.
- Waiting on me: Phase 2 platform/auth/jobs build on the db crate.

## 7. Next steps (ordered)
1. Answer re-review of fix round 1 (claude-security + claude-qa) on PR #1 (same branch). Do NOT merge.
2. T-0036 (deferred S2 membership column grants, S3 global PK oracle, S7 pg_stat_activity, S8 postgres DB CONNECT/TEMP) · T-0032 AREA.md maps.
4. Phase 2: stale-claim recovery + scheduled jobs + per-tenant fairness in jobs_claim; per-tenant roles catalog; platform_* definer functions.

## 8. Messages from orch
- 2026-12-07: onboarding only — create notebook, change no other file.
- 2026-12-07: T-0009 assigned; worktree C:\dev\Datropix_HR-wt\T-0009; PR to main, do NOT merge.
- 2026-12-07: fix round: S1, S4, S5, S6 + QA 1–6 in PR #14; S2/S3/S7/S8 deferred (orch cards); /health AC → T-0035;
  db → runtime dependency allowed (module-boundaries being amended), keep it minimal.
- 2026-12-08: after repo move: merge main (T-0030) into branch, full local checks, push once, watch CI on PR #1
  (rust job must really run DB tests, ci-gate green), comment "ready for re-review" + CI link. Do NOT merge.
