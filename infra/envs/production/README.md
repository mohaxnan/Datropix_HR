# infra/envs/production — PRODUCTION (KSA, real personal data from Phase 3)

**Never applied yet.** Validated offline only (`infra/scripts/validate.sh`: fmt, validate, `terraform test` with
mock providers; `check-guardrails.sh` G7/G9). First apply = after the Owner checklist in card T-0024.

## What it is
Same modules as staging (`modules/platform`, `monitoring`) with production settings: separate AWS account
(`allowed_account_ids`), its own KMS keys, RDS Multi-AZ + deletion protection + 35-day PITR, AWS Backup daily 35 d +
monthly 365 d with vault lock, files bucket in the backup plan, NAT per AZ, 2 API tasks, logs kept 365 d,
CloudTrail audit trail (`audit.tf`), break-glass role (`break_glass.tf`). Region = a Saudi AWS region only
(`aws_region` must be in `ksa_region_codes`; no default — we do not guess the code). The operator list is not
trusted on its own: `aws_region` is also checked against a committed deny-list of EVERY existing AWS region code
(`local.non_ksa_region_regex` in `variables.tf`, UAE and Bahrain included), so a wrong tfvars line cannot plan
production outside KSA (tftests `rejects_uae_even_if_listed`, `_bahrain_`, `_eu_`, `_us_`). When AWS publishes
the KSA code, replace both checks with an equality on that code (reviewed PR). `alert_emails` must hold at least
one valid address (tftest `rejects_no_alert_recipient`).

## First apply (claude-devops with the Owner, once)
1. Owner checklist done (card T-0024): production account, MFA, Identity Center admin, budget alert, domain, e-mail.
2. In the production account and KSA region, create the state bucket by hand (versioning, SSE-KMS, block public).
3. `cp backend.hcl.example backend.hcl`, `cp production.tfvars.example production.tfvars`, fill both. Put the Owner's
   Identity Center admin role ARN into `break_glass_principal_arns`.
4. `terraform init -backend-config=backend.hcl` → certificates first (same as staging README step 5) → `terraform apply -var-file=production.tfvars`.
5. Confirm the SNS e-mail subscription. Run the alert test (`knowledge/runbooks/alerts.md`, plumbing test only — never stop production on purpose).
6. DB roles + migrations: the apply above already wrote the role passwords and the three `app/*` URLs (write-only,
   never in state). Set `bootstrap_migrate_image` (digest-pinned) → apply → start the state machine
   `bootstrap_state_machine_arn` from the deploy role exactly as in `infra/README.md` step 7 (the deploy role
   cannot run the task itself; status must be SUCCEEDED) → `inject_database_url = true`, apply. No human runs roles.sql or types a password; break-glass is NOT the bootstrap path any more.
   Every later deploy runs the same task before rolling the services: it re-runs `roles.sql` (idempotent) and then
   `migrate`, so role changes (e.g. T-0036 timeouts) reach the existing server automatically (issue 2026-12-09_1000).
7. **Region proof**: `infra/envs/production/verify-region.sh <ksa-code>` → paste the output into the T-0024 card.
   (The script refuses — exit 2 — any code on the same non-KSA deny-list; guardrail G7 keeps the two lists equal.)
8. **Restore proof**: run restore A (point-in-time) into a new instance per `knowledge/runbooks/db-restore.md`
   (IDs from `terraform output -raw db_subnet_group` / `db_security_group_id` / `db_parameter_group`),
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
ECS exec off on every service, deploy role cannot read secrets (G9 checks exec stays off). DB error logs are `terse`
and never include the failing SQL (G10), so no row values reach CloudWatch. CloudTrail also records S3 data events
on the files bucket (`files_bucket_data_events`, default on): who read which tenant document.

Break-glass (emergency or restore only):
1. Write the reason in the incident log first (private repo).
2. Sign in with MFA (Identity Center) → `aws sts assume-role --role-arn <break_glass_role_arn> --role-session-name <your-name>-<reason>`
   using the **regional** STS endpoint (`AWS_STS_REGIONAL_ENDPOINTS=regional`, region = KSA) so the assume event is
   seen in-region. Session ≤ 1 h.
3. Start the dedicated break-glass task (the role can run nothing else, and holds no secret read):
   ```
   aws ecs run-task --cluster <ecs_cluster_name> --task-definition <break_glass_task_family> \
     --launch-type FARGATE --enable-execute-command \
     --network-configuration "awsvpcConfiguration={subnets=[<private_subnet_ids>],securityGroups=[<tasks_security_group_id>],assignPublicIp=DISABLED}"
   aws ecs execute-command --cluster <ecs_cluster_name> --task <task-id> --container psql --interactive --command psql
   ```
   ECS injects the master user/password from Secrets Manager into the container (`secrets.valueFrom`); you never see
   or type it. The task stops by itself after 1 h; stop it earlier with `aws ecs stop-task`.
4. **Rules inside the session (PDPL, QUALITY §D):**
   - **Never** pass a secret, password or connection string in `--overrides` or `--command`: RunTask/ExecuteCommand
     request parameters are kept in CloudTrail for 400 days.
   - **Never** add a log driver to the task or copy query output anywhere: the container has no `logConfiguration`
     and ECS exec session logging is `NONE` on purpose, so row data (personal data) never reaches CloudWatch or S3.
     Select only the columns you need; prefer `count(*)` / ids over names and national IDs.
   - Data fixes as single transactions; write the SQL (without personal values) into the private incident file.
   Guardrail G9 fails the build if the task gets a log driver, a plain-text password, or the human role gets secret read.
5. Every call made with the role, the assume itself, the task's secret read and any secret read by a non-app identity
   (incl. root / IAM users) → instant e-mail to the Owner (EventBridge rules in `break_glass.tf`, state
   `ENABLED_WITH_ALL_CLOUDTRAIL_MANAGEMENT_EVENTS` so read-only calls are delivered) and a permanent CloudTrail record
   (`audit.tf`, 400 days, log file validation).
6. After use: rotate the master password (`aws rds modify-db-instance --rotate-master-user-password` / secret rotation)
   and note in the incident log what was done.

**First-apply alert test (required once):** assume break-glass, start the task, exec in, run `select 1`, stop it →
confirm the Owner received the "assumed", "used" and "secret read" e-mails. If any is missing, the rules are not
live: fix before production data arrives. Also pin `break_glass_psql_image` by digest (`@sha256:…`).

## Azure fallback
If AWS KSA is not live when Phase 3 starts, ADR-0004 allows Azure Saudi Arabia East. That is a different IaC
(new card); nothing here is reused except the runbooks and guardrail ideas.
