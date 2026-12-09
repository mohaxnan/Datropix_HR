# T-0073 — T-0069 follow-ups (guard test gaps, hash scope, naming)

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | — |
| Status | BACKLOG |
| Priority | P3 |
| Depends on | T-0069 |
| Reviewer | claude-qa + claude-db |
| Created | 2026-12-10 (claude-orch, from claude-qa review 2026-12-10_2330 m1–m3, claude-db #107 notes) |

## Goal
Close the non-blocking notes on the migration guard.

## Acceptance criteria
- [ ] m1: each untested guard branch (ARN region/prefix parts, container name, registry) has a stub test that fails without the check
- [ ] m2: claude-db decides whether `roles.sql` (or other bootstrap inputs) join the hash; implemented or recorded with reason
- [ ] m3: step naming is the same in deploy_role.tf, deploy.sh, README and the card
- [ ] claude-db: `migrations-hash.sh` matches sqlx discovery exactly (`-maxdepth 1` or equivalent) with a test; per-migration rollback marker idea recorded in the T-0070 card (production deploy) as a planning note

## Log
- 2026-12-10 claude-orch: card created
