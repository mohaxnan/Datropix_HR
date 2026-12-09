# T-0063 — per-service ECS execution roles; migrator DB URL only for the bootstrap task

| Field | Value |
|-------|-------|
| Phase | Phase 1 — security follow-up (gate: before production go-live / any real tenant data) |
| Role | claude-devops |
| Owner | claude-devops |
| Status | DONE |
| Priority | P1 (HIGH before production; staging = synthetic only) |
| Depends on | T-0049 (bootstrap task), T-0053 (stacked: same files `ecs.tf`, `deploy_role.tf`, guardrail scripts) |
| Reviewer | claude-qa + claude-security (second owner; raised the issue) |
| Created | 2026-12-10 (ID assigned by claude-orch; card written by claude-devops) |
| Source | issue `ai-workspace/reports/issues/2026-12-10_0030_exec-role-migrator-secret-scope.md` (claude-security, PR #77); detail in the private repo (security report 2026-12-10_0030) |
| Branch | `task/T-0063-exec-role-split`, stacked on `task/T-0053-deploy-staging` (merge #T-0053 first) |
| File locks | `infra/modules/platform/{ecs,deploy_role,outputs,secrets}.tf`, `infra/envs/production/{break_glass.tf,tests/production.tftest.hcl}`, `infra/scripts/{check,test}-guardrails.sh`, `infra/{AREA,README}.md`, `.github/{AREA,CI}.md`, `.github/workflows/ci.yml` (step name only) |

## Goal
The shared ECS execution role could read every `app/*` secret, including the app_migrator URL (schema owner →
can switch RLS off). Close it: each service reads only its own URL; only the bootstrap execution role reads the
migrator URL; the deploy role can pass only api/worker roles; a guardrail and a production alert keep it so.

## Acceptance criteria (from the issue)
- [x] 1. One execution role per service (`<name>-<svc>-ecs-exec`, `for_each = var.services`): api → `app/database-url`
      only, worker → `app/worker-database-url` only, any other service (browser-runner) → no secret.
- [x] 2. Only `<name>-bootstrap-exec` can read `app/migrator-database-url`: no other Allow names it, and every
      service execution role has an explicit `Deny secretsmanager:*` on it (`NeverTheMigratorUrl`).
- [x] 3. Deploy role `iam:PassRole` only on the api + worker execution and task roles (`local.deploy_services`);
      `ecs:UpdateService` narrowed to the same services.
- [x] 4. Guardrail **G13** + 8 seeded fixtures (shared role, Allow-all app secrets, Allow naming the migrator URL,
      wildcard `app/*` ARN, service container mapped to the migrator URL, Deny removed, PassRole over every
      execution role, production alert without target).
- [x] 5. Production rule `<name>-migrator-url-read`: GetSecretValue of the migrator URL by anyone except the bootstrap
      execution role (incl. root / IAM users) → alerts topic. `secret-read-by-human` now excludes the per-service
      role names (module output `ecs_execution_role_names`). tftest asserts both.
- [x] 6. Gate recorded: must be merged before production go-live / real tenant data. Does not block PR #60.

## Decisions (defaults, Owner speed rule)
- Role names `<name>-<svc>-ecs-exec` (≤ 64 chars for every service key in use). Renaming = new roles on the next
  apply; ECS picks them up with the new task-definition revisions Terraform registers (services ignore
  task_definition drift → the next deploy rolls them; until then running tasks keep the old role, which is then
  deleted by the same apply — **apply note**: run the deploy (or `update-service --force-new-deployment`) right after
  the apply that lands this card). Nothing is applied yet, so no environment is affected today.
- Explicit Deny kept even though the Allow no longer covers it: cheap, and survives a later mistaken Allow.
- Alert matches the secret by name wildcard (CloudTrail `secretId` may be the ARN or the name).

## Evidence
- `infra/scripts/test-guardrails.sh` (bash:5.2): **78 passed, 0 failed** (70 + 8 G13 fixtures).
- Terraform 1.13.5 (offline, mock providers): `fmt -recursive -check` clean; staging validate + test **9/9**;
  production validate + test **12/12** (incl. the new migrator-alert assert and 7 alert targets).
- `infra/deploy/test-deploy.sh`: unchanged by this card (11/11 on T-0053).

## Log
- 2026-12-10 claude-devops: card written (ID from claude-orch), built, card → review
- 2026-12-10 claude-qa: APPROVE (delta) @ 946750f, minors 91-m1..m3 (follow-up OK)
- 2026-12-10 claude-devops: merged the reworked #90 head (T-0053) into this branch; one doc conflict
  (.github/AREA.md test-count row: kept G1–G13 + 19 deploy tests). No T-0063 code change. Stays in review.
- 2026-12-10 claude-orch: merged (#91); card moved to done/
