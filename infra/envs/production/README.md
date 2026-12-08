# infra/envs/production — PRODUCTION (KSA, real personal data from Phase 3)

**Never applied yet.** Validated offline only (`infra/scripts/validate.sh`: fmt, validate, `terraform test` with
mock providers; `check-guardrails.sh` G7/G9). First apply = after the Owner checklist in card T-0024.

## What it is
Same modules as staging (`modules/platform`, `monitoring`) with production settings: separate AWS account
(`allowed_account_ids`), its own KMS keys, RDS Multi-AZ + deletion protection + 35-day PITR, AWS Backup daily 35 d +
monthly 365 d with vault lock, files bucket in the backup plan, NAT per AZ, 2 API tasks, logs kept 365 d,
CloudTrail audit trail (`audit.tf`), break-glass role (`break_glass.tf`). Region = a Saudi AWS region only
(`aws_region` must be in `ksa_region_codes`; no default — we do not guess the code).

## First apply (claude-devops with the Owner, once)
1. Owner checklist done (card T-0024): production account, MFA, Identity Center admin, budget alert, domain, e-mail.
2. In the production account and KSA region, create the state bucket by hand (versioning, SSE-KMS, block public).
3. `cp backend.hcl.example backend.hcl`, `cp production.tfvars.example production.tfvars`, fill both. Put the Owner's
   Identity Center admin role ARN into `break_glass_principal_arns`.
4. `terraform init -backend-config=backend.hcl` → certificates first (same as staging README step 5) → `terraform apply -var-file=production.tfvars`.
5. Confirm the SNS e-mail subscription. Run the alert test (`knowledge/runbooks/alerts.md`, plumbing test only — never stop production on purpose).
6. DB roles + secrets: break-glass path below, run `backend/crates/db/bootstrap/roles.sql`, set passwords, put the three
   `app/*` URLs, `inject_database_url = true`, apply.
7. **Region proof**: `infra/envs/production/verify-region.sh <ksa-code>` → paste the output into the T-0024 card.
8. **Restore proof**: run restore A (point-in-time) into a new instance per `knowledge/runbooks/db-restore.md`,
   checks 1–5, then delete the test instance. Paste times (RTO) and data age (RPO) into the card.
9. GitHub → Settings → Environments → `production`: **Required reviewers = the Owner**, deployment branch = `main`;
   variable `AWS_DEPLOY_ROLE_ARN` = output `deploy_role_arn` (+ region, registry, bucket, distribution).

## Deploying to production (manual, approved)
- Only the `production` GitHub environment can assume the deploy role (OIDC `sub = repo:…:environment:production`).
- That environment has the Owner as required reviewer → every production deploy waits for the Owner's click.
- The job runs `CONFIRM_PRODUCTION=yes infra/deploy/deploy.sh production <sha>` with a SHA already running in staging.
  Without `CONFIRM_PRODUCTION=yes` the script refuses (tested: exit 2).
- Infra changes: reviewed PR → `terraform plan` shown to the Owner → `terraform apply` by claude-devops with the Owner present.

## No standing access; break-glass
Nobody has day-to-day access to production data: no IAM users or keys, RDS private, master password held by RDS,
ECS exec off, deploy role cannot read secrets (G9 checks exec stays off).

Break-glass (emergency or restore only):
1. Write the reason in the incident log first (private repo).
2. Sign in with MFA (Identity Center) → `aws sts assume-role --role-arn <break_glass_role_arn> --role-session-name <your-name>-<reason>`
   using the **regional** STS endpoint (`AWS_STS_REGIONAL_ENDPOINTS=regional`, region = KSA) so the assume event is
   seen in-region. Session ≤ 1 h.
3. Read the master secret (`secretsmanager get-secret-value --secret-id <db_master_secret_arn>`), start a one-off ECS task
   (psql image) in the private subnets with the tasks security group, do the work, stop the task.
4. Every call made with the role, the assume itself, and any secret read by a non-app identity → instant e-mail to
   the Owner (EventBridge rules in `break_glass.tf`) and a permanent CloudTrail record (`audit.tf`, 400 days,
   log file validation).
5. After use: rotate the master password (`aws rds modify-db-instance --rotate-master-user-password` / secret rotation)
   and note in the incident log what was done.

## Azure fallback
If AWS KSA is not live when Phase 3 starts, ADR-0004 allows Azure Saudi Arabia East. That is a different IaC
(new card); nothing here is reused except the runbooks and guardrail ideas.
