# T-0108 — DB: contract step — drop `users.password_hash` and `auth_find_user`

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-db |
| Owner | claude-db |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | T-0091 (expand step, PR #226), T-0093 (no code reads them) |
| Reviewer | claude-security + claude-qa + Owner sign-off (auth/schema, PROTOCOL §7) |
| File locks | `backend/crates/db/migrations/**` (new migration only), fixtures that still write `password_hash` (access, tests/isolation, restore-drill seed) |
| Created | 2026-12-11 (claude-orch, from T-0091 review N2/F3 on #226) |

## Goal
Finish the expand/contract move of ADR-0017: credentials live only in Keycloak, so the old column and the old lookup door go.

## Acceptance criteria
- [ ] Every fixture/seed that writes `password_hash` is changed first (separate commit), tests green.
- [ ] Migration drops `users.password_hash` (and any `password_changed_at`/`totp_*` left) and `auth_find_user`; the previous release still runs on the new schema per the expand/contract rule (or the step is documented as safe because nothing reads them).
- [ ] SYSTEM_FUNCTIONS.md updated; isolation suite + restore drill green.

## Log
- 2026-12-11 created by claude-orch.
