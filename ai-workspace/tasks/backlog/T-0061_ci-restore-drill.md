# T-0061 — CI job runs the restore drill when migrations or roles.sql change

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | — |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0048 |
| Reviewer | claude-qa + second owner in team/OWNERSHIP.md |
| Created | 2026-12-09 (claude-orch, from claude-devops sign-off on #52; also closes the 'nobody can run the drill' gap) |

## Goal
The restore drill proves backups restore with the real schema on every relevant change, without anyone running it by hand.

## Acceptance criteria
- [ ] CI job runs infra/monitoring/restore-drill/run.sh when backend/migrations/**, roles.sql or the drill itself change; part of ci-gate then
- [ ] Uses the CI Postgres image/version (17.6), synthetic data only, no secrets in logs
- [ ] A seeded tamper (DRILL_TAMPER_SQL) makes the job fail
- [ ] Runtime recorded; docs-only PRs skip it

## Log
- 2026-12-09 claude-orch: card created
