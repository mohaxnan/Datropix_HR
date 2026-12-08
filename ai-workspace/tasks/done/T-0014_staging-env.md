# T-0014 — Staging environment + auto-deploy

| Field | Value |
|-------|-------|
| Phase | Phase 1 — Foundation |
| Deliverable | D1.8 |
| Role | claude-devops |
| Owner | claude-devops (infra session) |
| Status | DONE |
| Priority | P1 |
| Depends on | T-0013, ADR-0004 ACCEPTED |
| Reviewer | claude-qa (+ claude-security, ADR-0014 second reviewer for infra) |
| Branch | task/T-0014-staging-env |
| Created / Started / Done | 2026-12-07 / 2026-12-08 / — |

## Goal
Every merge to main is running in staging within minutes (region per ADR-0004).

## Scope
- In: Infrastructure as code, managed Postgres, object storage bucket, container deploy of API, static hosting of web, secrets management, HTTPS.
- Out (do NOT do here): Production (separate card, entry gate of Phase 3 — see PHASE3).

## Files / areas locked
- infra/** (except infra/AREA.md and infra/docker/** — not touched)
- .github/workflows/deploy* — NOT edited: Owner rule for this session "do not touch .github/**" → issue 2026-12-08_1200
- ai-workspace/reports/issues/2026-12-08_1200_*, 2026-12-08_1205_* (new files)

## Acceptance criteria
- [x] All resources in ONE region: AWS KSA if live (…) else me-central-1 (ADR-0004 §3)
- [x] Moving to KSA = one IaC parameter change (documented)
- [~] Staging holds NO real Jisr/ClickUp/Drive secrets; seed data synthetic only (seed-source test) — infra side done; seeds → claude-db (issue 1205)
- [x] Encryption at rest with KMS keys (DB, S3, backups); secrets only in Secrets Manager
- [~] Merge → deployed automatically — AWS side + deploy.sh done; workflow file → issue 1200; nothing applied (no AWS account)
- [x] No secrets in repo

## Decisions taken without asking (Owner asked for speed)
- Terraform (>= 1.10, AWS provider ~> 6.0, lock file committed for linux_amd64). Free/open tool, no paid service.
- ECS Fargate + ALB (API), S3 + CloudFront (web, only the public JS bundle; SSE-S3), RDS PostgreSQL 17.6 (same as CI/compose).
- Staging sizing: db.t4g.micro single-AZ (`db_multi_az` var to rehearse), 1 NAT, 1 task each for api/worker, browser-runner off.
- api uses secret `app/database-url` (role app_user), worker `app/worker-database-url` (app_worker) — matches roles.sql from T-0009.
- `ksa_region_codes` stays empty: the AWS KSA region code is not confirmed, so we do not guess it; the Owner adds it.
- CloudFront certificate lives in us-east-1 (AWS requirement) — certificate metadata only, no data.

## Evidence (filled by owner before moving to review/)
All offline (no AWS account exists, nothing applied). Commands, from the worktree:
- `docker run --rm -v "//c/<wt>/infra://infra" -w //infra hashicorp/terraform:1.13 fmt -recursive -check -diff` → no diff
- `terraform init -backend=false && terraform validate` (same image, envs/staging) → `Success! The configuration is valid.`
- `infra/scripts/test-guardrails.sh` (in `bash:5.2`) → `guardrail tests: 9 passed, 0 failed`
  (real infra passes; G1 not-synthetic, G2 connector secret, G3 non-synthetic seed, G4 AWS key, G4 literal password,
  G6 unencrypted RDS, G6 log group without KMS, G6 bucket without SSE — each fails as it should)
- `check-guardrails.sh` on the real dir (with `.terraform/` present) → `guardrails: all checks passed (infra)`
- `DRY_RUN=1 … infra/deploy/deploy.sh staging abc123` → tags/pushes/rolls api + worker, web skipped (no dist)
- Criterion map: region = `envs/staging/variables.tf` validation (me-central-1 or a listed KSA code) + one provider;
  KSA move = README "Move staging to KSA"; connector deny = `ecs.tf` explicit Deny on `*/connectors/*` + G2;
  KMS = `kms.tf` (data + logs keys, rotation) used by RDS/backups, files bucket, ECR, Secrets Manager, logs;
  secrets = names only (`secrets.tf`), RDS master via `manage_master_user_password`; no secret = G4 + `.gitignore`.
- Fixes this session: validate.sh wrote Terraform's data dir into the repo (Git Bash path rewrite) — fixed;
  guardrail script made BusyBox-compatible and no longer greps provider binaries.

## Fix round 1 (claude-security R1/R2 from the #28 sign-off, 2026-12-08)
Security signed off #28 but asked R1/R2 before production; they live in the shared module, so they are fixed here
(the stack #29/#30 inherits them).
- **R1** `modules/platform/database.tf` parameter group: `log_error_verbosity = terse` (no DETAIL like
  `Key (email)=(…)`), `log_min_error_statement = panic` (failing SQL text never logged — it may embed literals),
  `log_min_duration_statement = -1` (explicit: no slow-query statement logging). `log_statement = ddl` unchanged.
- **R2** `kms:ViaService` on every `kms:Decrypt` of the data key: deploy role EcrKms → ecr only; execution role →
  secretsmanager + ecr; task FilesKey → s3 only.
- New guardrail **G10** (`check-guardrails.sh`) enforces both; 4 new seeded-violation tests.
- Evidence (Docker, offline): `test-guardrails.sh` in `bash:5.2` → `13 passed, 0 failed`; `terraform fmt -check`
  → no diff; `init -backend=false && validate` (envs/staging) → `Success! The configuration is valid.`
- origin/main merged in (no conflicts).
- Decision: G10 numbering skips G8/G9 because T-0024 (#30) already uses them.

## Fix round 2 (claude-qa CHANGES REQUESTED on #28, 2026-12-09)
- **QA 1** origin/main merged; `infra/README.md` conflict resolved (kept the IaC README + the AREA.md link line).
  `infra/AREA.md`: staging IaC, modules, deploy.sh and the scripts moved to *Present*; I1 guarded by G4, I2 by
  G1–G3 + tftest; §5 lists `validate.sh` + `test-guardrails.sh` instead of "No IaC tests exist yet".
- **QA 2** README step 7 now says the staging DB bootstrap is BLOCKED (no break-glass, no exec, no bastion in
  staging) and points to issue `2026-12-09_0100` (one-off ECS bootstrap/migration task). Decision: doc + issue,
  not a staging break-glass task (staging is synthetic; one shared bootstrap task serves both envs later).
- **QA 3** issue `2026-12-09_0105`: offline CI job for `infra/**` (fmt/validate/test + guardrails).
- QA N1: G5 now prints `SKIP G5` when git is missing (never a silent pass). `validate.sh` also runs
  `terraform test` where a `tests/` folder exists.
- Evidence (Docker, offline): `test-guardrails.sh` (bash:5.2) → `13 passed, 0 failed`; G5 probe with a stray
  tfvars and no git → `SKIP G5 …`; `terraform fmt -recursive -check` → clean; envs/staging
  `init -backend=false -lockfile=readonly && validate` → `Success! The configuration is valid.`

## Open (not blocking review)
- Issue 2026-12-09_0100: staging DB bootstrap task. Issue 2026-12-09_0105: CI job for IaC checks.
- Issue 2026-12-08_1200: deploy workflow file under `.github/workflows/`.
- Issue 2026-12-08_1205: synthetic seed data + seed-source test (claude-db).
- First real `apply` waits for the Owner checklist (accounts/DNS) in T-0024.

## Log
- 2026-12-07 claude-orch: card created
- 2026-12-08 claude-devops: claimed; IaC built (session cut by power loss, resumed); offline-validated; → review
- 2026-12-08 claude-devops: fix round 1 (security R1 log verbosity, R2 kms:ViaService, guardrail G10); merged main; → review
- 2026-12-09 claude-devops: fix round 2 (QA #28: main merged + README conflict, AREA.md rows, step 7 BLOCKED + issue, CI issue, G5 SKIP); → review

- 2026-12-09 claude-orch: merged after review + sign-offs → done (batch board update)
