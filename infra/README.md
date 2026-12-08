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
  deploy/              deploy.sh + the deploy workflow spec                                          (T-0014)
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
bash infra/scripts/check-guardrails.sh  # G1–G11 guardrails (list at the top of the script)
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
7. DB roles + migrations — run the one-off task **`bootstrap-migrate`** once (`modules/platform/bootstrap.tf`, T-0049).
   - Step 6 already wrote, write-only (never in plan/state/git), the passwords secret `<name>/db/role-passwords`
     and the three URL secrets `<name>/app/{database-url,worker-database-url,migrator-database-url}`
     (`?sslmode=verify-full`). Nobody types or sees a password.
   - Set `bootstrap_migrate_image` in the tfvars (T-0052 image; staging: immutable tag or digest; production:
     digest only) and apply: this creates the task definition and lets ONLY the GitHub deploy role run it.
   - From the deploy workflow (role `<name>-github-deploy`), with NO `--overrides` (guardrail G11):
     `aws ecs run-task --cluster <name> --task-definition <name>-bootstrap-migrate --launch-type FARGATE
     --network-configuration "awsvpcConfiguration={subnets=[<private_subnet_ids>],securityGroups=[<tasks_security_group_id>],assignPublicIp=DISABLED}"`
     then `aws ecs wait tasks-stopped` and `aws ecs describe-tasks ... --query 'tasks[0].containers[0].exitCode'` → must be `0`.
     The task runs `roles.sql` as the RDS master user, sets the three role passwords (as SCRAM verifiers, because
     RDS logs DDL), then `migrate` as `app_migrator`. Its log group `/<name>/bootstrap-migrate` shows step names
     and the exit status only. In production its read of the master secret alerts the Owner (expected, once).
   - Then set `inject_database_url = true` and apply again (api/worker get `DATABASE_URL`).
   - Every later deploy: run the same task (new image) BEFORE rolling api/worker. It re-runs `roles.sql` every time
     (idempotent), so role changes reach existing servers without a manual step (issue 2026-12-09_1000; see
     `backend/crates/db/README.md` "Re-run roles.sql"). Password rotation: bump
     `db_role_password_version`, apply, run the task, then roll the api/worker services.
8. GitHub → Settings → Environments → `staging`: variable `AWS_DEPLOY_ROLE_ARN` = output `deploy_role_arn`
   (+ `AWS_REGION`, `ECR_REGISTRY`, `WEB_BUCKET`, `CF_DISTRIBUTION_ID`). Variables, not secrets.

## Move staging to KSA (one parameter)
When AWS publishes the Saudi region with RDS PostgreSQL Multi-AZ, S3, KMS, Fargate, Secrets Manager and
CloudWatch (ADR-0004 gate): in `staging.tfvars` set `aws_region = "<ksa-code>"` and
`ksa_region_codes = ["<ksa-code>"]`. Because resources are regional, Terraform recreates the environment
there (synthetic data — nothing to migrate; take a fresh state key in `backend.hcl`). AZ names, endpoints
and ARNs are all derived from the region; nothing else is hard-coded.

## What is NOT here yet (and who owns it)
- Dockerfiles for api / worker / browser-runner → backend / connectors areas.
- The deploy workflow file under `.github/workflows/` → see `deploy/README.md` and the issue it links.
- The `bootstrap-migrate` image + entry point (contract in card T-0049) → claude-backend, T-0052.
- Synthetic seed data + its seed-source test → claude-db (issue 2026-12-08_1205).
