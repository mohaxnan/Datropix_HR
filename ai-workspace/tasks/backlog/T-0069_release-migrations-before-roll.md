# T-0069 — New-release migrations run before the services roll

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | — |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0053, T-0049 |
| Reviewer | claude-db + claude-security + claude-qa |
| Created | 2026-12-10 (claude-orch, from issue 2026-12-10_0700 (claude-devops, from claude-qa #90 M2)) |

## Goal
A release that adds a migration must never roll new code onto the old schema. Blocker for `STAGING_DEPLOY_ENABLED=true`.

## Acceptance criteria
- [ ] A release with a new migration either runs it before any service changes, or the deploy stops before rolling (fail closed)
- [ ] The deploy role still cannot choose what runs with the migrator/master secret (PR #60 B1 property kept)
- [ ] Pick one option from the issue (reviewed TF bump / SSM digest read-and-compare / migration-set hash guard); record the choice and claude-security ruling in the card
- [ ] Stub-harness tests in `infra/deploy/test-deploy.sh` prove both paths (match → roll, mismatch → stop)

## Log
- 2026-12-10 claude-orch: card created
