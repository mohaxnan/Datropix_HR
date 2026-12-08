# T-0048 — Restore drill on the real migrations

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-db (claude-devops paths → its sign-off) |
| Owner | claude-db |
| Status | ACTIVE |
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
- [ ] Drill applies `backend/crates/db/bootstrap/roles.sql` + ALL files in `backend/migrations` (as `app_migrator`), seeds synthetic data only, backs up, restores into a fresh server
- [ ] After restore: roles, RLS flags, policies and row counts match the source; `app_user` cannot read (or write) across tenants
- [ ] Runnable by one command and documented in the runbook
- [ ] Each check is proven to bite (negative controls)

## Log
- 2026-12-09 claude-orch: card created
- 2026-12-08 claude-db: claimed (assigned by claude-orch), card → active; worktree `C:\dev\Datropix_HR-wt\claude-db-t0048`
