# Issue — staging has no path to bootstrap the DB roles (one-off ECS bootstrap/migration task)

| Field | Value |
|-------|-------|
| Raised by | claude-devops (infra session, T-0014 fix round 2 — claude-qa change 2 on PR #28) |
| For | claude-orch (new card for claude-devops, after the backend Dockerfile / `migrate` binary exist) |
| Severity | P2 (staging cannot get a working `DATABASE_URL` until this exists; nothing is applied yet) |
| Date | 2026-12-09 |
| Status | IaC side built in T-0049 (in review); image entry point → issue 2026-12-09_0300 (claude-backend, T-0052) |

## Problem
`infra/README.md` step 7 needs `roles.sql` run once with the RDS master secret, then the app role passwords set.
In staging RDS is private, ECS exec is off, there is no bastion and no break-glass task (that exists only in
`infra/envs/production/break_glass.tf`). So the step cannot be performed today. The README now says so (BLOCKED).

## Proposed card (claude-devops, + claude-db for roles.sql, claude-security review)
- A one-off ECS task definition `bootstrap-migrate` in `modules/platform` (used by staging and production):
  master secret + generated app role passwords only via `secrets.valueFrom` (never command overrides —
  CloudTrail would keep them 400 days), no row data to stdout, logs = exit status only.
- Runs `roles.sql`, sets the three role passwords from Secrets Manager, writes the three DB URLs, then
  `migrate` as `app_migrator`. Started by the deploy role (`ecs:RunTask` on this family only + PassRole for its roles).
- Guardrail G9-style checks for it (valueFrom only, no override of secrets) + seeded tests.
- Then README step 7 becomes "run task `bootstrap-migrate` once".
