# infra/ — IaC, docker-compose.yml, deploy scripts, monitoring config. No secrets. Owner: claude-devops.

Change map (entry points, invariants, how to change safely, guarding tests): [AREA.md](AREA.md).

Terraform (>= 1.10, AWS provider `~> 6.0`, lock file committed). Nothing here has been applied yet:
there are no cloud accounts. Everything is checked offline (`fmt`, `validate`, guardrails).

```
infra/
  modules/network/     VPC, public/private subnets, NAT, S3 endpoint, flow logs
  modules/platform/    one whole environment: KMS keys, RDS PostgreSQL, S3, ECR, ECS Fargate,
                       ALB + HTTPS, CloudFront web, Secrets Manager names, GitHub OIDC deploy role
  monitoring/          alerts (CloudWatch → SNS → Owner e-mail), AWS Backup plan, restore drill  (T-0015)
  envs/staging/        STAGING — synthetic data only, AWS UAE (me-central-1) until KSA is live   (T-0014)
  envs/production/     PRODUCTION — AWS KSA only, real data from Phase 3, never applied yet; audit trail,
                       break-glass, manual approved deploys, verify-region.sh                         (T-0024)
  deploy/              build-images.sh, deploy.sh (+ test-deploy.sh) for deploy-staging.yml (T-0014, T-0053)
  scripts/             check-guardrails.sh (+ its tests), validate.sh
                       (no local bash rights? run them in the `bash:5.2` image — see T-0014 card Evidence)
  docker/              local Postgres compose (T-0009, claude-db)
```

## Rules this code enforces
- ONE region per environment; every resource uses the provider region. `allowed_account_ids` stops a
  run against the wrong account. Staging and production are separate AWS accounts with separate KMS keys.
- Staging: `synthetic_data_only = true` → explicit IAM deny on `*/connectors/*` secrets, browser-runner off,
  every resource tagged `DataClassification = synthetic-only`.
- Encryption at rest with customer-managed KMS keys: RDS (+ its backups/snapshots), files bucket, ECR,
  Secrets Manager, CloudWatch logs. The web bucket holds only the public JS bundle (SSE-S3, see web.tf).
- TLS everywhere: ALB TLS 1.2+/1.3 policy, `rds.force_ssl = 1`, buckets deny non-TLS.
- Secrets: Terraform creates the secret names; the app DB role passwords + URLs are generated as ephemeral
  values and written through write-only arguments (never in plan, state or git; Terraform >= 1.11).
  RDS master password is generated and stored by RDS itself (`manage_master_user_password`).
- No shell into containers (`enable_execute_command = false`), containers run read-only as a non-root user.

## Validate (offline)
```
bash infra/scripts/validate.sh          # terraform fmt -check + init -backend=false + validate (Docker)
bash infra/deploy/test-deploy.sh        # deploy.sh against stub aws/docker/curl (needs jq)
bash infra/scripts/check-guardrails.sh  # G1–G16 guardrails (list at the top of the script)
bash infra/scripts/test-guardrails.sh   # proves each guardrail fails on a seeded violation
```

## Bootstrap a new environment (Owner + claude-devops, once)
1. Create the AWS account (see the card's Owner checklist), enable MFA on root, create an admin via IAM Identity Center.
2. Create the state bucket by hand in the SAME region: versioning on, SSE-KMS, block public access.
3. `cp backend.hcl.example backend.hcl`, `cp staging.tfvars.example staging.tfvars`, fill both (no secrets in them).
4. `terraform init -backend-config=backend.hcl`
5. Certificates first: `terraform apply -var-file=staging.tfvars -target=module.platform.aws_acm_certificate.api -target=module.platform.aws_acm_certificate.web`
   then `terraform output dns_validation_records` → add the CNAMEs at the DNS provider (skip if Route 53 zone given).
6. `terraform apply -var-file=staging.tfvars` (waits for the certificates), then point the hosts from
   `dns_records_to_point`.
   - **Apply window — execution-role rename (T-0063, claude-qa 91-m2).** Only for an environment applied BEFORE
     T-0063 (none so far: nothing is applied yet). That apply deletes the shared role `<name>-ecs-execution` and
     creates `<name>-<svc>-ecs-exec`, while the running tasks still reference the old role: a task that ECS replaces
     before the services get new revisions cannot pull its image or read its secret. Do it in a quiet window and
     right after the apply roll api + worker (a deploy, or `aws ecs update-service --force-new-deployment` on the new
     revisions Terraform registered); check `aws ecs describe-services … --query 'services[].deployments'` shows one
     `PRIMARY` deployment per service before leaving.
7. DB roles + migrations — the task **`bootstrap-migrate`** (`modules/platform/bootstrap.tf`, T-0049), started ONLY
   through its Terraform state machine. Rule: **a new bootstrap image = a new Terraform apply** (Owner); a deploy
   only starts the state machine, which always runs the revision Terraform pinned.
   - Step 6 already wrote, write-only (never in plan/state/git), the passwords secret `<name>/db/role-passwords`
     and the three URL secrets `<name>/app/{database-url,worker-database-url,migrator-database-url}`
     (`?sslmode=verify-full`). Nobody types or sees a password.
   - Set `bootstrap_migrate_image` in the tfvars (T-0052 image; pinned by digest only, `<repo>@sha256:<64 hex>`,
     in staging and production — PR #124 B1, guardrail G14) and apply: this registers the task definition AND a state machine `<name>-bootstrap-migrate`
     that runs exactly that revision (no overrides, no input). Nobody runs the task directly: the deploy role may
     only start that state machine (PR #60 review B1, guardrail G11). New image = new apply, never a deploy step.
   - From the deploy workflow (role `<name>-github-deploy`), with output `bootstrap_state_machine_arn`:
     `aws stepfunctions start-execution --state-machine-arn <bootstrap_state_machine_arn>` → `executionArn`,
     then poll `aws stepfunctions describe-execution --execution-arn <executionArn> --query status` until it is not
     `RUNNING` → must be `SUCCEEDED` (the state machine fails on any non-zero exit code).
     The task runs `roles.sql` as the RDS master user, sets the three role passwords (as SCRAM verifiers, because
     RDS logs DDL), then `migrate` as `app_migrator`. Its log group `/<name>/bootstrap-migrate` shows step names
     and the exit status only. Production alerts: a normal deploy is silent (the bootstrap execution role is
     excluded from `secret-read-by-human`); the task started by anyone but the state machine, or a new
     bootstrap revision / changed state machine, mails the Owner. That last alert ALSO fires on every apply that
     bumps `bootstrap_migrate_image`: this is accepted on purpose (T-0067) — the bootstrap path holds the RDS master
     secret, so the Owner sees every change of what runs with it; an alert that does not match an apply the Owner
     ran is an incident (`ai-workspace/knowledge/runbooks/incident-breach.md`).
   - Then set `inject_database_url = true` and apply again (api/worker get `DATABASE_URL`).
   - Every later deploy: the deploy workflow starts the same state machine BEFORE rolling api/worker (same pinned
     image; the deploy cannot change it). It re-runs `roles.sql` every time (idempotent), so role changes reach
     existing servers without a manual step (issue 2026-12-09_1000; see `backend/crates/db/README.md`
     "Re-run roles.sql"). A release with new migrations or role changes needs a new bootstrap image FIRST:
     bump `bootstrap_migrate_image`, apply (Owner), then deploy. Password rotation: bump
     `db_role_password_version`, apply, start the state machine, then roll the api/worker services.
   - Bump `db_role_password_version` too (then run the task and roll) after an RDS replacement (new address: the
     write-only URL secrets keep the old host until the next version) and after an apply that failed half-way
     (passwords secret and URL secrets may differ; the bump rewrites all four from one set of values).
8. GitHub → Settings → Environments → `staging`: variable `AWS_DEPLOY_ROLE_ARN` = output `deploy_role_arn`
   (+ `AWS_REGION`, `ECR_REGISTRY`, `WEB_BUCKET`, `CF_DISTRIBUTION_ID`, `BOOTSTRAP_STATE_MACHINE_ARN`,
   `STAGING_API_URL` — table in `deploy/README.md`). Variables, not secrets. Then repository variable
   `STAGING_DEPLOY_ENABLED=true`: from now on every merge to `main` deploys staging (`.github/workflows/deploy-staging.yml`).

## Move staging to KSA (one parameter)
When AWS publishes the Saudi region with RDS PostgreSQL Multi-AZ, S3, KMS, Fargate, Secrets Manager and
CloudWatch (ADR-0004 gate): in `staging.tfvars` set `aws_region = "<ksa-code>"` and
`ksa_region_codes = ["<ksa-code>"]`. Because resources are regional, Terraform recreates the environment
there (synthetic data — nothing to migrate; take a fresh state key in `backend.hcl`). AZ names, endpoints
and ARNs are all derived from the region; nothing else is hard-coded.

## What is NOT here yet (and who owns it)
- Dockerfile for browser-runner → connectors area (api / worker: `backend/Dockerfile`, T-0052).
- The production deploy workflow (staging: `.github/workflows/deploy-staging.yml`, T-0053).
- The `bootstrap-migrate` image + entry point `/usr/local/bin/bootstrap-migrate`, user 65532 (contract: issue
  2026-12-09_0300) → claude-backend, T-0052/T-0053.
- Synthetic seed data + its seed-source test → claude-db (issue 2026-12-08_1205).
