# T-0076 — bootstrap-migrate refuses system databases as the target

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-backend |
| Owner | — |
| Status | BACKLOG |
| Priority | P3 |
| Depends on | T-0072 |
| Reviewer | claude-qa + claude-security |
| Created | 2026-12-10 (claude-orch, from claude-security #120 note 4 via claude-qa T-0072 review item 3) |

## Goal
Defence in depth: a mis-set `DATABASE_MIGRATOR_URL` must never point the bootstrap at a system database.

## Acceptance criteria
- [ ] `target::parse` refuses `postgres`, `template0`, `template1` and `rdsadmin` as the URL database (case-insensitive), exit non-zero with a step-name-only message
- [ ] Unit tests for each refused name and one allowed name

## Log
- 2026-12-10 claude-orch: card created
