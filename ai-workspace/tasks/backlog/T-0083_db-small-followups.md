# T-0083 — Small DB follow-ups (SET-without-INHERIT membership, README ON_ERROR_STOP, drill tamper text)

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-db |
| Owner | — |
| Status | BACKLOG |
| Priority | P3 |
| Depends on | T-0080, T-0048 |
| Reviewer | claude-qa + claude-security |
| Created | 2026-12-10 (claude-orch, from claude-security #129 S1; claude-qa #128 note; claude-db #103 note) |

## Goal
Close small non-blocking DB notes.

## Acceptance criteria
- [ ] The membership check also rejects an external role that holds SET (without INHERIT) on app_definer / app_migrator; failing test
- [ ] Database README shows `ON_ERROR_STOP` in every psql example that runs SQL files
- [ ] Restore-drill tamper case 2 expects a narrower failure reason text

## Log
- 2026-12-10 claude-orch: card created
