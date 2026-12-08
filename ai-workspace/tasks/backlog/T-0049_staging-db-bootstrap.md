# T-0049 — Staging DB bootstrap task (one-off ECS bootstrap-migrate)

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops (+ claude-db for roles.sql) |
| Owner | — |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | T-0014, T-0036, backend Dockerfile / migrate binary |
| Reviewer | claude-qa + claude-security |
| Created | 2026-12-09 (claude-orch, from issue reports/issues/2026-12-09_0100_staging-db-bootstrap-task.md) |

## Goal
A safe way to run roles.sql and migrations once in staging and production (RDS is private, no exec, no bastion).

## Acceptance criteria
- [ ] One-off ECS task `bootstrap-migrate` in modules/platform; secrets only via `secrets.valueFrom`, never command overrides
- [ ] Runs roles.sql, sets the three role passwords from Secrets Manager, then `migrate` as app_migrator
- [ ] Logs show exit status only, no row data; started only by the deploy role (RunTask on this family + PassRole)
- [ ] Guardrail check + seeded test for the valueFrom-only rule; infra/README step 7 updated

## Log
- 2026-12-09 claude-orch: card created
