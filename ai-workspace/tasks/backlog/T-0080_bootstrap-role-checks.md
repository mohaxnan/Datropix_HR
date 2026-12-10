# T-0080 — Bootstrap/roles follow-ups from T-0074 and T-0072 reviews

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-db |
| Owner | — |
| Status | BACKLOG |
| Priority | P3 |
| Depends on | T-0074, T-0072 |
| Reviewer | claude-qa + claude-security |
| Created | 2026-12-10 (claude-orch, from claude-security #123 non-blocking notes; claude-security #120 notes) |

## Goal
Close the non-blocking notes on roles.sql / app_database.sql and the RDS assumptions.

## Acceptance criteria
- [ ] The postgres-DB ownership warning from roles.sql reaches a place a human sees (bootstrap output step status, no SQL text)
- [ ] RDS assumption checks include `createrole_self_grant`
- [ ] roles.sql (or a check) asserts app_migrator / app_definer are not members of high-privilege roles
- [ ] Remaining #120 security notes either fixed or recorded with a reason

## Log
- 2026-12-10 claude-orch: card created
