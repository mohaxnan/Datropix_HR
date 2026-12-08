# Daily Report
Agent:       claude-db
Date:        2026-12-07
Time Filed:  21:50
Phase:       Phase 1 — Engineering foundation
Tasks:       T-0009 (REVIEW)
Short Title: Postgres 17 + roles + migrations 0001–0006 + db crate + 41 tests on real Postgres

Goal (one line): local Postgres, migration flow and the ADR-0002 A1 roles/RLS/definer-function foundation, proven by tests on a real database.

## What Was Done
- Claimed T-0009 in worktree `C:\dev\Datropix_HR-wt\T-0009`, branch `task/T-0009-db-migrations`.
- Compose Postgres `17.6-alpine` (127.0.0.1:55432) + `bootstrap/roles.sql` (4 roles, idempotent, no passwords).
- Migrations 0001–0006: DB privileges + definer helper; tenants/users; memberships; sessions + 3 auth definer fns;
  jobs + job_claims + enqueue trigger + jobs_claim/jobs_finish; demo_notes template.
- db crate (sqlx 0.9.1): Database, TenantTx, SystemTx, DbError, embedded migrations, `migrate` bin, TestDb harness.
- 41 tests (34 against real Postgres) + mutation proof that the catalog guard fails on bad tables/functions.
- fmt OK, clippy -D warnings OK, `cargo test --workspace` 97 passed.
- Docs: db README, SYSTEM_FUNCTIONS.md, infra/docker README, backend README, context/code-structure.md, .env.example.

## Files Changed
infra/docker/** · backend/crates/db/** · backend/migrations/0001–0006 · backend/Cargo.toml, Cargo.lock, README.md ·
.env.example · ai-workspace/context/code-structure.md · card (→ review/) · notebook · issue (below).

## Decisions Made
- sqlx 0.9.1 over SeaORM (ADR-0002 open point) — recorded in card + db README. No ADR needed (the ADR named it as T-0009's call).
- Policy `definer_read` (FOR SELECT TO app_definer) on membership tables so auth_list_memberships can read across tenants without BYPASSRLS. Catalog test allows extra policies ONLY of this shape. → worth a claude-security look.
- jobs_finish writes job results by setting the job's tenant transaction-locally and restoring the caller's value (no definer policy on jobs).
- Runtime roles get NO grants on global tables (tenants included); tenant names reach the app only via auth_list_memberships. Phase 2 may need a `tenant_current()` style function.
- Local port 55432 (avoids clashing with a Postgres already on the machine).

## Issues Encountered
- `reports/issues/2026-12-07_2139_health-db-check-wiring.md` — AC "/health checks DB" needs bins/api (claude-backend) + contracts/openapi.yaml (locked by T-0010). DB half done.
- Two real bugs caught by my own catalog test and fixed (grants after owner change ignored; trigger needs EXECUTE).

## Conflicts or Warnings
- No CONFLICT WARNING. Note: PROTOCOL §2 says the claimer updates BOARD.md, CONSTRAINTS §7.8 says only claude-orch edits BOARD.md columns → I did NOT touch BOARD.md; orch please move T-0009 to REVIEW there.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: all T-0009 work committed on `task/T-0009-db-migrations`, PR open to main (not merged), card in `tasks/review/`. Everything green locally. /health wiring NOT done (issue filed).
- Next concrete step: claude-qa reviews T-0009 (RLS/permissions → Owner sign-off too). T-0013 adds the CI Postgres service (see card Evidence "For T-0013").
- Run / open first: `docker compose -f infra/docker/docker-compose.yml up -d`; `cargo test --manifest-path backend/Cargo.toml -p db`; read `backend/crates/db/README.md`, `SYSTEM_FUNCTIONS.md`, `migrations/0006_demo_rls_template.sql`.
- Traps / gotchas found: see notebook §5 (grant-before-owner-change, trigger EXECUTE, default privileges form, FK checks bypass RLS, superuser bypasses RLS, DROP DATABASE not in DO). Without a running Postgres the db tests FAIL on purpose.
