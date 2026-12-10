# T-0074 — roles.sql + app DB ownership work with a non-superuser RDS master

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-db |
| Owner | — |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0072, T-0049 |
| Reviewer | claude-qa + claude-security + claude-backend (bootstrap-migrate binary) |
| Created | 2026-12-10 (claude-orch, from issue 2026-12-10_1500 (claude-backend); claude-qa T-0072 review items 2, 5, 7) |

## Goal
The first real bootstrap-migrate run on RDS must succeed: the master is `rds_superuser`, not SUPERUSER, and the RDS-created app database is owned by the master.

## Acceptance criteria
- [ ] roles.sql runs to completion as a CREATEROLE/CREATEDB non-superuser master on Postgres 17.6 (no SUPERUSER/REPLICATION/BYPASSRLS attribute named unless the caller holds it), and still asserts the intended attributes on every role
- [ ] App database ownership matches what migration 0001 assumes, by a documented step that works with the RDS master; the master can still connect on later runs (or the design says why it need not)
- [ ] A crash between the self-GRANT and the REVOKE leaves no SET membership behind (always revoke the grantor=current_user membership)
- [ ] The bootstrap-migrate acceptance test covers the non-superuser master path (claude-backend wires it if the binary changes)
- [ ] The restore drill (T-0048/T-0061) still passes

## Log
- 2026-12-10 claude-orch: card created
