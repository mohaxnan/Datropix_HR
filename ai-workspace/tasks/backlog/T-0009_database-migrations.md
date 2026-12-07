# T-0009 — PostgreSQL, migrations, DB roles

| Field | Value |
|-------|-------|
| Phase | Phase 1 — Foundation |
| Deliverable | D1.3 |
| Role | claude-db |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0008 |
| Reviewer | claude-qa |
| Branch | task/T-0009-database-migrations |
| Created / Started / Done | 2026-12-07 / — / — |

## Goal
Local Postgres + migration flow + the non-privileged app role required by ADR-0002.

## Scope
- In: Docker Compose Postgres, migration tool, app_user/app_migrator roles, test DB per test run, choose sqlx vs SeaORM (recommend sqlx) and record it.
- Out (do NOT do here): Business tables.

## Files / areas locked
- backend/migrations/
- backend/crates/db/**
- infra/docker/**

## Acceptance criteria
- [ ] Migrations run up from empty DB in CI
- [ ] Roles per ADR-0002 A1.2 (app_migrator, app_user, app_worker, app_definer); tests: runtime roles not superuser, no BYPASSRLS, own no table
- [ ] `tenants` table + ONE demo tenant-owned table with ENABLE+FORCE RLS and the NULLIF policy (ADR-0002 §3)
- [ ] `db` crate helper: tx with `set_config('app.tenant_id', $1, true)`; refuses tenant queries without TenantContext
- [ ] Tests: isolation A↔B, no context → error + zero rows, composite-FK cross-tenant reference rejected
- [ ] CI catalog test: any table with tenant_id lacking ENABLE+FORCE RLS+policy fails the build
- [ ] Definer functions auth_find_user / auth_list_memberships / auth_resolve_session / jobs_claim / jobs_finish + the jobs→job_claims enqueue trigger created and tested (ADR-0002 A1.3, A1.7); listed in SYSTEM_FUNCTIONS.md
- [ ] /health checks DB connectivity

## Evidence (filled by owner before moving to review/)
-

## Log
- 2026-12-07 claude-orch: card created
