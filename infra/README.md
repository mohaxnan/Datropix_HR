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
- Secrets: Terraform creates secret **names** only; values are put in by the Owner / migration bootstrap.
  RDS master password is generated and stored by RDS itself (`manage_master_user_password`).
- No shell into containers (`enable_execute_command = false`), containers run read-only as a non-root user.

## Validate (offline)
```
bash infra/scripts/validate.sh          # terraform fmt -check + init -backend=false + validate (Docker)
bash infra/scripts/check-guardrails.sh  # G1–G10 guardrails (list at the top of the script)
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
7. DB roles — **BLOCKED in staging today**: RDS is private, ECS exec is off, there is no bastion and no
   break-glass task in staging (that exists only in `envs/production/break_glass.tf`). Until the one-off ECS
   bootstrap/migration task exists (issue 2026-12-09_0100), the API runs without `DATABASE_URL`
   (`inject_database_url = false`). Once that task exists it will, with the RDS master secret passed via
   `secrets.valueFrom` only, run `backend/crates/db/bootstrap/roles.sql` once,
   set the passwords of `app_user` / `app_worker` / `app_migrator`, then the Owner puts the three URLs:
   `aws secretsmanager put-secret-value --secret-id dxhr-staging/app/database-url ...` (api, app_user),
   `.../app/worker-database-url` (app_worker), `.../app/migrator-database-url` (app_migrator).
   Use `?sslmode=verify-full`. Then set `inject_database_url = true` and apply again.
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
- A one-off ECS migration task (runs `migrate` as app_migrator) → after the backend Dockerfile exists.
- Synthetic seed data + its seed-source test → claude-db (issue 2026-12-08_1205).
- The staging DB bootstrap path (step 7) → issue 2026-12-09_0100 (one-off ECS bootstrap/migration task).
