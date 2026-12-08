# T-0024 — Production environment (KSA)

| Field | Value |
|-------|-------|
| Phase | Phase 1→3 (must be DONE before Phase 3 starts) |
| Role | claude-devops |
| Owner | claude-devops (infra session) |
| Status | DONE |
| Priority | P1 |
| Depends on | T-0014, T-0015 (both in review — this branch is stacked on them), AWS KSA live (ADR-0004), else the Azure KSA fallback |
| Reviewer | claude-qa + Owner (+ claude-security: break-glass, audit) |
| Branch | task/T-0024-production-env (based on task/T-0015-monitoring-backups) |
| Created / Started | 2026-12-07 (from claude-qa review M3) / 2026-12-08 |

## Goal
A real production environment in a Saudi region, so the Owner can use real pilot data from Phase 3, and native history starts accumulating early.

## Scope
- In: IaC environment separate from staging (separate account or project, separate KMS keys), RDS PostgreSQL Multi-AZ, S3, Secrets Manager, Fargate (api, worker, browser-runner), monitoring and alerts, encrypted backups, restore test, access limited to the Owner plus break-glass.
- Out: pilot onboarding of other companies (Phase 6).

## Files / areas locked
- infra/envs/production/**
- Added (my own T-0014/T-0015 files, same session, stacked branch): infra/scripts/** (G7 comment fix, G9 + tests,
  `terraform test` in validate.sh), infra/envs/staging/tests/** (same mock-plan test for staging), infra/README.md

## Acceptance criteria
- [~] All resources in a KSA region, verified by listing them — enforced in code (`aws_region` must be in
      `ksa_region_codes`, no default; mock-plan test rejects any other region; G7 blocks cross-region copies and
      non-KSA regions in variables). Listing = `verify-region.sh` after the first apply.
- [~] Backups encrypted, restore into a fresh DB performed and documented — KMS vault + lock, 35 d daily / 365 d monthly,
      files bucket included; restore drilled locally (T-0015 PASS); cloud restore = step 8 of README after apply.
- [~] Alerts reach the Owner — T-0015 module wired (+ browser-runner when on); confirmed after apply (SNS e-mail).
- [x] No human has standing DB access; break-glass is documented and audited — `break_glass.tf` (MFA, 1 h, named
      principals only, every use → e-mail), `audit.tf` (CloudTrail multi-region, KMS, validation, 400 d), README.
- [x] Deploy to production is a manual, approved step (not on every merge) — OIDC only for GitHub env `production`
      (Owner = required reviewer) + `CONFIRM_PRODUCTION=yes` gate in deploy.sh (tested: refuses, exit 2).

## Decisions taken without asking (Owner asked for speed)
- Same Terraform modules as staging (one code path), separate account + state + KMS keys.
- Pilot sizing: RDS db.t4g.medium Multi-AZ 50 GB (autoscale ×5), api 2×(0.5 vCPU/1 GB), worker 1, NAT per AZ.
- browser-runner defined but OFF (`browser_runner_enabled`) until the Phase 3 connector ships; then also watched by alerts.
- CloudTrail multi-region trail, files stored only in the KSA bucket (records calls in any region, incl. global IAM/STS).
- The CloudFront certificate is in us-east-1 (AWS rule; no data). `verify-region.sh` allows only that + CloudFront.
- KSA region code left to the Owner (we do not guess it). Azure fallback = separate card if needed.
- No GuardDuty / Security Hub (they cost money) — the Owner can turn them on later; noted as an idea.

## Owner checklist (one time, before the first apply)
1. **AWS accounts**: create an AWS Organization with two member accounts: `datropix-staging`, `datropix-production`.
   Root user: MFA on, then lock it away. Turn on IAM Identity Center; one admin user for you (MFA).
2. **Billing**: payment method; AWS Budgets alert on each account (e.g. monthly limit + 80 % warning) to your e-mail.
   Approve the monthly cost (CONSTRAINTS §4 — paid service). Cost estimate for the KSA region follows once AWS publishes its prices.
3. **Region**: tell us when AWS KSA is live with RDS Multi-AZ, S3, KMS, Fargate, Secrets Manager, CloudWatch (ADR-0004 gate) — we put the code in.
4. **Domain + DNS**: pick the product domain (naming card T-0001) and who hosts DNS (Route 53 or your registrar). We need
   `api.` and `app.` hosts for staging and production.
5. **Alerts e-mail**: the address that gets alerts (stays in a local file, never in git). Click "Confirm subscription" after apply.
6. **GitHub**: Settings → Environments → create `staging` and `production`; on `production` add yourself as Required reviewer.

## Evidence (filled by owner before moving to review/)
All offline; nothing applied.
- `terraform fmt -recursive -check` (all infra) → clean
- `terraform validate` (envs/production) → `Success! The configuration is valid.`
- `terraform test` with mock AWS providers:
  - production: `plans_in_ksa_region` (break-glass ≤ 1 h, multi-region trail with validation, 3 alert targets) pass;
    `rejects_region_outside_ksa` pass; `rejects_empty_ksa_list` pass → `Success! 3 passed, 0 failed.`
  - staging: `plans_in_uae_by_default`, `moves_to_ksa_with_one_parameter`, `rejects_any_other_region` → `3 passed, 0 failed.`
- `test-guardrails.sh` → `guardrail tests: 17 passed, 0 failed` (new: G7 copy in production, G7 non-KSA region in
  production variables, G9 not Multi-AZ, G9 vault lock off, G9 ECS exec on).
- `deploy.sh production abc` without `CONFIRM_PRODUCTION=yes` → `refusing: … (manual approved step)`, exit 2.
- `bash -n verify-region.sh` → syntax ok (real run after apply).
- Fix: G7 matched its own comment in monitoring/backup.tf — comments are now ignored; the G7 test uses a real block.

## Fix round 1 (claude-security CHANGES REQUESTED on #30, 2026-12-08)
Required:
1. **EventBridge read events:** all break-glass / secret-read rules have `state = ENABLED_WITH_ALL_CLOUDTRAIL_MANAGEMENT_EVENTS`;
   README has a required first-apply alert test (assume → run task → exec → confirm the e-mails).
2. **Root / IAM user secret reads:** new rule `secret_read_by_root_or_user` (`userIdentity.type = Root|IAMUser`,
   `GetSecretValue`), 4th alert target.
3. **Break-glass path works without leaking:** dedicated task definition `dxhr-production-break-glass-psql`
   (`break_glass.tf`): master user/password via `secrets.valueFrom` (never overrides), own execution role (secret read +
   `kms:Decrypt` ViaService secretsmanager) and task role (ssmmessages only), **no `logConfiguration`**, `PSQL_HISTORY=/dev/null`,
   non-root, read-only rootfs, drop ALL caps, `sleep 3600`. The human role lost `GetSecretValue` and `kms:Decrypt`; it may
   only `RunTask` that family on this cluster, `ExecuteCommand` on container `psql`, and `PassRole` only the two
   break-glass roles. Interactive channel (decision): ECS exec enabled **per task at RunTask** (services keep
   `enable_execute_command = false`, so no G9 exception is needed in TF); cluster exec session logging = `NONE` (module)
   so query output never reaches CloudWatch/S3 — CloudTrail still records who ran ExecuteCommand. Runbook rule in
   README: no secrets in overrides/commands, no row data copied anywhere.
4. **R1** `log_error_verbosity = terse` (+ `log_min_error_statement = panic`, `log_min_duration_statement = -1`) —
   in the module (T-0014 fix round), inherited here; guardrail G10.
Should-fix (done too):
- **R2** `kms:ViaService` on deploy/execution/task data-key statements (T-0014 fix round, G10).
- Audit bucket policy + audit KMS key: `aws:SourceArn` = our trail ARN.
- CloudTrail S3 data events on the files bucket: `files_bucket_data_events` (default **true**; decision: cost is small at
  pilot volume and it is the PDPL access trail; Owner may turn it off). Object keys must stay free of personal data.
New guardrails (G9): break-glass task without log driver, password only via valueFrom, human role without secret read,
exec logging NONE — each with a seeded-violation test.

Evidence (Docker, offline, nothing applied):
- `test-guardrails.sh` in `bash:5.2` → `guardrail tests: 25 passed, 0 failed`.
- `terraform fmt -recursive -check` clean; `validate` envs/production + envs/staging → `Success! The configuration is valid.`
- `terraform test` (envs/production, mock providers) → `4 passed, 0 failed` (new asserts: 4 alert targets, rule state,
  Root/IAMUser pattern, break-glass task family, data events on by default / off when the variable is false).
- Branch merged with the fixed T-0015 (→ T-0014 → main); conflict in `check-guardrails.sh` header resolved (G8–G10 kept).

Follow-ups (not blocking): `PGSSLMODE=require` now; `verify-full` needs the RDS CA bundle in a psql image we build;
pin `break_glass_psql_image` by digest at first apply.

## Fix round 2 (claude-qa CHANGES REQUESTED on #30, 2026-12-09)
- **QA 1 — region check no longer circular.** `envs/production/variables.tf` adds a second `aws_region` validation
  against a committed deny-list `local.non_ksa_region_regex`: one anchored regex over EVERY AWS region code known on
  2026-12-09 (commercial, GovCloud, China, EU sovereign; UAE `me-central-1` and Bahrain `me-south-1` included).
  Decision (no guessing): the KSA code is not published to us, so a literal one-value allow-list is impossible
  today; the effective rule is "listed by the Owner AND not any existing non-KSA region". When AWS publishes the KSA
  code, both checks become `var.aws_region == "<ksa-code>"` (README says so). `verify-region.sh` refuses (exit 2)
  any deny-listed code; G7 checks the two lists are byte-identical and that the validation is wired.
  New tftests: `rejects_uae_even_if_listed`, `rejects_bahrain_even_if_listed`, `rejects_eu_even_if_listed`,
  `rejects_us_even_if_listed`. **Failing case proven:** with the deny-list condition weakened
  (`var.aws_region != ""`), `terraform test` → `rejects_uae_even_if_listed… fail`, `Failure! 3 passed, 1 failed`.
- **QA 2 — G7 covers the cross-region paths.** Scans `envs/production`, `monitoring` AND `modules/**`; fails on
  `copy_action`, `destination_vault_arn`, `aws_s3_bucket_replication_configuration`,
  `aws_db_instance_automated_backups_replication`, `replicate_source_db`, `aws_rds_global_cluster`,
  `global_cluster_identifier`; any `provider "aws"` alias other than `us_east_1`, the `us_east_1` alias pinned to
  anything but us-east-1, a provider region other than `var.aws_region`, and any resource-level `region =`
  override (AWS provider v6) other than the env region. Seeded tests P1, P1b, P3, P4, P5, read replica,
  resource-level region, deny-list unwired, verify-region drift.
- **QA 3 — alert recipients.** `alert_emails` has no default and a validation (≥ 1 address, e-mail shape);
  tftests `rejects_no_alert_recipient`, `rejects_malformed_alert_recipient`. `envs/production/outputs.tf` exports
  `db_subnet_group`, `db_security_group_id`, `db_parameter_group` (restore runbook + README step 8).
- QA N2: G4 now also catches `"*PASSWORD", value = "…"` and `scheme://user:pass@` (seeded tests P7, P8).
- Not done (notes, first apply / follow-up): N1 MFA keys vs Identity Center (first-apply test, README), N3 G10 on
  `module.platform.kms_data_key_arn`, N4 G9 non-literal exec / G6 per-block, N6 StopTask scope, N7/N8 as before.
- Evidence (Docker, offline): `test-guardrails.sh` (bash:5.2) → `guardrail tests: 36 passed, 0 failed`;
  `terraform fmt -recursive -check` → clean; envs/staging validate + test → `3 passed, 0 failed`; envs/production
  validate + test → `10 passed, 0 failed`; `verify-region.sh` me-central-1 / me-south-1 / eu-west-1 / us-east-1 /
  ap-southeast-7 → `refusing…` exit 2, stand-in `xx-ksa-1` → passes the check (reaches the aws CLI).
- Merged the fixed T-0015 (→ T-0014 → main); conflicts in `validate.sh` and the notebook resolved.

## Open (after the Owner checklist)
- First apply + steps 5–9 of `infra/envs/production/README.md`; paste `verify-region.sh` output and restore times here.
- First-apply break-glass alert test (README).

## Log
- 2026-12-07 claude-orch: card created
- 2026-12-08 claude-devops: claimed; IaC + runbooks written, offline-validated; → review
- 2026-12-08 claude-devops: fix round 1 (security 1–4 + all should-fix); merged fixed T-0015; → review
- 2026-12-09 claude-devops: fix round 2 (QA #30: hard non-KSA deny-list + tftests, G7 cross-region paths, alert_emails required, restore outputs, G4 patterns); → review

- 2026-12-09 claude-orch: merged after review + sign-offs → done (batch board update)
- 2026-12-09 claude-orch: IaC merged, not applied; first apply + post-apply ACs moved to T-0046 (Phase 3 gate)
