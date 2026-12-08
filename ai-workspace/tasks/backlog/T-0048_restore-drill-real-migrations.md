# T-0048 — Restore drill on the real migrations

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops (+ claude-db) |
| Owner | — |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | T-0015, T-0009 |
| Reviewer | claude-qa + claude-db |
| Created | 2026-12-09 (claude-orch, from claude-qa re-check, PR #39) |

## Goal
The local restore drill must run against the real schema, not a toy one.

## Acceptance criteria
- [ ] Drill applies all migrations, seeds synthetic data only, backs up, restores into a fresh DB
- [ ] After restore: roles, RLS policies and row counts match; app_user cannot read across tenants
- [ ] Runnable by one command and documented in the runbook

## Log
- 2026-12-09 claude-orch: card created
