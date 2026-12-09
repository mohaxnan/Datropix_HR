# T-0048 — Restore drill on the real migrations

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-db (claude-devops paths → its sign-off) |
| Owner | claude-db |
| Status | DONE |
| Priority | P2 |
| Depends on | T-0015, T-0009 |
| Reviewer | claude-qa + claude-devops (owner of `infra/monitoring/**`, runbook) |
| Created | 2026-12-09 (claude-orch, from claude-qa re-check, PR #39; T-0016 review §6, PR #45) |
| Branch / PR | `task/T-0048-restore-drill-real-migrations` · PR (see Log) |
| File locks | `infra/monitoring/restore-drill/**`, `infra/monitoring/README.md`, `infra/AREA.md` (drill row), `ai-workspace/knowledge/runbooks/db-restore.md`, `backend/migrations/AREA.md` |

## Goal
The local restore drill must run against the real schema (roles.sql + every backend migration), not a toy one,
and prove after the restore that roles, RLS, data and tenant isolation came back.

## Acceptance criteria
- [x] Drill applies `backend/crates/db/bootstrap/roles.sql` + ALL files in `backend/migrations` (as `app_migrator`), seeds synthetic data only, backs up, restores into a fresh server
- [x] After restore: roles, RLS flags, policies and row counts match the source; `app_user` cannot read (or write) across tenants
- [x] Runnable by one command and documented in the runbook
- [x] Each check is proven to bite (negative controls)

## Decisions (defaults taken without asking)
- Kept the drill where T-0015 put it (`infra/monitoring/restore-drill/`, claude-devops path) and replaced the toy
  schema; new `run.sh` = the one command (Docker only; mounts `restore-drill/`, `backend/migrations`,
  `backend/crates/db/bootstrap` read-only; `--network none`; unique container name).
- Migrations applied with `psql -1` per file as `app_migrator` (same unit as the migrate binary) and recorded in
  `_sqlx_migrations` with sqlx's checksum (SHA-384 of the file bytes), so the "latest version = git" check is real.
  Building the Rust migrate binary inside the drill: not done (slow, needs a Rust image); recorded here.
- Seed goes through the REAL roles: global rows as `app_migrator`, tenant rows as `app_user` under RLS (one
  transaction per tenant, `set_config(..., true)`), jobs through the definer trigger. 3 tenants (1 suspended),
  60 users (`.test` e-mails, placeholder hashes), 72 memberships, 90 role rows, 2 880 notes, 150 jobs/claims, 20 sessions.
- **Finding fixed:** the old drill restored into a hand-made `CREATE DATABASE`; pg_dump keeps database owner, ACL
  (`REVOKE ALL … FROM PUBLIC`, CONNECT for runtime roles — migration 0001) and DB settings only in the `--create`
  part, so that path silently re-opens CONNECT to PUBLIC and makes `postgres` the owner. Now `pg_restore --create`;
  runbook §C says so.
- Restore order on the fresh server: replay globals (minus the admin role) → compare roles → run `roles.sql`
  (runbook step, idempotent) → `pg_restore --create`.
- Fingerprint is catalog-driven (no hand list of tables): every table's count + ordered md5, roles/attributes/settings/
  memberships, DB owner+ACL+settings, schema/table/column/function ACLs + owners, default ACLs, RLS flags, policies,
  constraints, indexes, triggers, function defs + config, sequences, extensions → 191 lines, must be identical.
- Tenant tables for the isolation check = `public` tables with `tenant_id` and RLS on; global tables with a
  `tenant_id` column (sessions, job_claims) are recognised by their `Global (ADR-0002 A1.1)` table comment.
- Negative controls are built in (`DRILL_TAMPER_SQL`, `DRILL_TAMPER_AT=restore|checks`) so reviewers can repeat
  them; documented as review-only.
- Not done (idea, not this card): run the drill in CI (needs a devops job); cloud drill stays with T-0046.

## Evidence
- Clean run (postgres 17.6-alpine by digest, 2026-12-08, this branch): `RESTORE DRILL: PASS` — 7 migrations,
  191 fingerprint lines identical; rows: `_sqlx_migrations 7, demo_notes 2880, job_claims 150, jobs 150,
  membership_roles 90, sessions 20, tenants 3, user_memberships 72, users 60`; all 4 tenant tables: each tenant
  sees exactly its rows, 0 foreign, 0 without tenant; cross-tenant INSERT refused by RLS; global tables
  `permission denied`; `auth_find_user`, `auth_list_memberships`, `auth_resolve_session`, `jobs_claim` work;
  backup+restore 1–2 s.
- Negative controls (each → `RESTORE DRILL: FAIL`, reason shown):

  | Tamper on restored DB | Stage | Fails with |
  |---|---|---|
  | `GRANT CONNECT ON DATABASE datropix TO PUBLIC` (= the old no-`--create` loss) | restore | fingerprints differ |
  | `DROP POLICY definer_read ON user_memberships` | restore | fingerprints differ (`-policy…definer_read…`) |
  | delete 1 `demo_notes` row | restore | fingerprints differ (2880 → 2879) |
  | `ALTER ROLE app_user RESET statement_timeout` | restore | fingerprints differ (role settings) |
  | `ALTER POLICY tenant_isolation ON demo_notes USING (true)` | checks | 2880 rows visible with no tenant set |
  | `ALTER POLICY tenant_isolation ON demo_notes WITH CHECK (true)` | checks | cross-tenant INSERT was accepted |
  | `ALTER TABLE jobs NO FORCE ROW LEVEL SECURITY` | checks | 1 tenant table without ENABLE+FORCE RLS |
  | `GRANT SELECT ON users TO app_user` | checks | app_user can read global table users |
  | `REVOKE EXECUTE ON FUNCTION auth_find_user(text) FROM app_user` | checks | auth_find_user |
  | `ALTER ROLE app_user BYPASSRLS` | checks | roles |
  | `DELETE FROM _sqlx_migrations WHERE version = 7` | checks | migration version table '6\|6', expected '7\|7' |
  | `GRANT CONNECT ON DATABASE datropix TO PUBLIC` | checks | PUBLIC may connect to the restored database |

- How it was run: through an own compose project (`db-t0048drill`, `network_mode: none`) with the same image, mounts
  and entrypoint as `run.sh` (this agent's sandbox does not allow a plain `docker run`). Reviewer: please run
  `sh infra/monitoring/restore-drill/run.sh` itself once (expect exit 0 + PASS).
- **Fix for claude-qa finding 1 (PR #52, 2026-12-09):** seeded jobs were due `2027-01-01`, so from that date
  `jobs_claim = 0` would FAIL a good restore. Now: seed `run_at` = `2999-01-01 + i min` (fixed, far future —
  keeps the seed and fingerprint deterministic; `now()`-relative was rejected because job rows would differ per
  run). `drill.sh` check is now two-sided: (a) `jobs_claim` takes 0 seeded jobs; (b) then app_user (tenant 1,
  RLS) inserts one `sync.pull` job due `now() - 1 min` and `jobs_claim` must return exactly 1 — so "0" can no
  longer mean a broken door. (b) runs after the fingerprint compare, on the throw-away copy only. The trigger
  clamps a past `run_at` to the insert wall clock (0007 I6), which is still `<= now()` for the next session.
  Not run live by claude-db this session (sandbox blocked both `docker run` and `docker compose run`);
  claude-qa re-check: run `run.sh` → expect PASS incl. the new due-job claim.

## Log
- 2026-12-09 claude-orch: card created
- 2026-12-08 claude-db: claimed (assigned by claude-orch), card → active; worktree `C:\dev\Datropix_HR-wt\claude-db-t0048`
- 2026-12-08 claude-db: drill rebuilt on the real schema, PASS + 12 negative controls; card → REVIEW (PR opened at push)
- 2026-12-09 claude-db: fixed claude-qa finding 1 (seed jobs 2027 → 2999 + positive due-job claim check); stays in REVIEW
- 2026-12-11 claude-orch: merged (#52); card moved to done/
