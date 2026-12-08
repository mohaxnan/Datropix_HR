# T-0049 — Staging DB bootstrap task (one-off ECS bootstrap-migrate)

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops (+ claude-db for roles.sql) |
| Owner | claude-devops |
| Status | REVIEW |
| Priority | P2 |
| Depends on | T-0014, T-0036, backend Dockerfile / migrate binary (T-0052, claude-backend, in parallel) |
| Reviewer | claude-qa + claude-security |
| Created | 2026-12-09 (claude-orch, from issue reports/issues/2026-12-09_0100_staging-db-bootstrap-task.md) |
| Branch / PR | `task/T-0049-staging-db-bootstrap` — stacked on `task/T-0047-iac-guardrail-gaps` (both edit the guardrail scripts) · PR: see Evidence |
| File locks | `infra/modules/platform/{bootstrap,deploy_role,secrets,variables,outputs,versions}.tf`, `infra/envs/{staging,production}/{main,variables}.tf` + `tests/` + `.terraform.lock.hcl`, `infra/scripts/{check,test}-guardrails.sh`, `infra/README.md`, `infra/AREA.md` |

## Goal
A safe way to run roles.sql and migrations once in staging and production (RDS is private, no exec, no bastion).
Plus (from T-0016 review F8): staging `alert_emails` validated non-empty like production.

## Acceptance criteria
- [x] One-off ECS task `bootstrap-migrate` in modules/platform; secrets only via `secrets.valueFrom`, never command overrides
- [x] Runs roles.sql, sets the three role passwords from Secrets Manager, then `migrate` as app_migrator
  (IaC side + written container contract; the entry point itself is T-0052 → issue 2026-12-09_0300)
- [x] Logs show exit status only, no row data; started only by the deploy role (RunTask on this family + PassRole)
- [x] Guardrail check + seeded test for the valueFrom-only rule; infra/README step 7 updated
- [x] F8: staging `alert_emails` has no default and must hold ≥ 1 valid address (tftests)

## Decisions (defaults taken without asking)
- **Passwords + URLs never in state:** `ephemeral "random_password"` (hashicorp/random ~> 3.7, local) → write-only
  `secret_string_wo` on `<name>/db/role-passwords` (JSON keys app_user/app_worker/app_migrator) and on the three
  existing `app/*-database-url` secrets, same apply, same values. `db_role_password_version` (default 1) = rotation
  knob. So the Owner no longer types any URL (old README step 7 had `put-secret-value` by hand). Terraform ≥ 1.11
  (write-only args); CI already runs 1.13.5. The AWS ephemeral `aws_secretsmanager_random_password` was tried first:
  `terraform test` mocks cannot mock ephemeral resources → switched to the random provider (not mocked, offline).
- **Passwords as SCRAM verifiers:** RDS has `log_statement = ddl`; `ALTER ROLE … PASSWORD 'plain'` is DDL and would
  land in CloudWatch. The container contract requires client-side SCRAM-SHA-256 verifiers. Found during this card;
  it also applies to anyone setting a role password by hand (break-glass runbook) → note for claude-security.
- **Task created only when `bootstrap_migrate_image` is set** (null default; no image exists yet). Staging: tag or
  digest, never `:latest`; production: digest only (validation + tftests). Command = tfvar, default `["bootstrap-migrate"]`.
- **No task role** (no AWS credentials inside); own execution role reads exactly 3 secrets (master, role-passwords,
  migrator URL); data key Decrypt only via secretsmanager/ecr (G10 OK); synthetic env keeps the connectors deny.
- **Deploy role:** `ecs:RunTask` on `task-definition/<name>-bootstrap-migrate:*` with `ecs:cluster` condition,
  `ecs:DescribeTasks` on this cluster's tasks (read exit code), `iam:PassRole` on the bootstrap execution role only.
- **Logs:** dedicated KMS-encrypted group `/<name>/bootstrap-migrate` (env retention); content = step names + exit
  status by contract (IaC cannot police stdout). `PGSSLMODE=verify-full` (CA bundle in the image = contract item).
- **Production alert:** the existing `secret_read_by_human` rule (anything-but `ecs-execution`) will mail the Owner
  when the bootstrap execution role reads the master secret. Kept on purpose (a master-secret read should be seen).
- **Guardrail G11** (new): each credential name present as `valueFrom`, no credential-like name as plain `value`,
  no `task_role_arn` on the bootstrap task, every `ecs:RunTask` grant names one family (deploy role: bootstrap only),
  no `run-task … --overrides` in infra `*.sh|*.md|*.yml`. G4 also catches literal `secret_string_wo`.
- **Issue 2026-12-09_1000 (claude-db, re-run roles.sql) folded in, option 3:** the task runs roles.sql on EVERY
  run and every deploy runs the task before rolling the services; infra/README step 7 + production README step 6 say so
  (production step 6 no longer uses break-glass for the bootstrap).
- Stacked on T-0047 (same two scripts); review/merge T-0047 first.

## Evidence
- `terraform validate` + `terraform test` (hashicorp/terraform:1.13, Docker, mock AWS providers):
  staging **8/8** (new: `rejects_no_alert_recipient`, `rejects_malformed_alert_recipient`,
  `no_bootstrap_task_without_image`, `bootstrap_task_with_pinned_image`, `rejects_latest_bootstrap_image`);
  production **12/12** (new: `bootstrap_task_with_digest_image`, `rejects_bootstrap_image_by_tag`).
- `terraform fmt -recursive -check` clean. Lock files: only the `hashicorp/random` block added
  (`providers lock` for linux_amd64, windows_amd64, darwin_amd64, darwin_arm64); CI uses `-lockfile=readonly`.
- `bash infra/scripts/test-guardrails.sh` (bash:5.2 image) → **56 passed, 0 failed** (T-0047: 48; +8 here:
  G11 master password as plain env · role password from a variable · migrator URL moved to environment ·
  task gets a task role · deploy RunTask any family · deploy RunTask another family · run-task --overrides in a
  runbook · G4 literal write-only secret value).
- Nothing applied to AWS (no account). CI: job `iac` on the PR.

## Not done / open
- The entry point in the image (T-0052) — contract: issue 2026-12-09_0300. Until it lands, leave
  `bootstrap_migrate_image = null`.
- `deploy-staging` workflow (issue 2026-12-08_1200) will call README step 7; first real run = first staging apply (F6(c)).

## Log
- 2026-12-09 claude-orch: card created
- 2026-12-09 claude-devops: claimed, built (bootstrap.tf, deploy-role grants, write-only secrets, G11 + 8 fixtures,
  F8 staging alert_emails, README step 7, AREA.md, contract issue 0300), card → REVIEW
