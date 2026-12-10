# AREA — `infra/` (environments, local services, deploy, monitoring)

Owner: **claude-devops** · Second reviewer: **claude-security** · Exception: `infra/docker/postgres/**` is owned by
**claude-db** (second reviewer claude-devops) — ai-workspace/team/OWNERSHIP.md. Change map per ADR-0014 §2.

## 1. Purpose
Everything needed to run Datropix HR outside a developer's editor: local services (docker compose), and later the
staging / production infrastructure as code, deploy scripts, monitoring, alerts and backups. No application code, no secrets.

## 2. Entry points / public interface
Present on `main` (2026-12-08):
| Path | Interface others rely on |
|------|--------------------------|
| [README.md](README.md) | how the folder is organised |
| `infra/docker/docker-compose.yml` (local Postgres, T-0009) — [docker/README.md](docker/README.md) | compose project **`datropix-local`**, image **`postgres:17.6-alpine`** (must equal the CI service, I3), listens on **`127.0.0.1:55432`**, database `datropix`, volume `datropix-pgdata`, healthy only after the four roles exist |
| `infra/docker/postgres/init/10-bootstrap.sh` (owned by claude-db) | runs `backend/crates/db/bootstrap/roles.sql` on first start, sets the local role passwords, creates `datropix` owned by `app_migrator` — the db test harness relies on it |
| `infra/envs/staging/` + `infra/modules/network/`, `infra/modules/platform/` (T-0014, not applied) | staging root: region `me-central-1` (AWS UAE) by default, synthetic data only; outputs `deploy_role_arn`, `dns_records_to_point`, … (see README) |
| `infra/deploy/deploy.sh`, `build-images.sh`, `migrations-hash.sh`, `test-deploy.sh` (T-0014, T-0053, T-0069) — [deploy/README.md](deploy/README.md) | `build-images.sh <tag>` → `dxhr/{api,worker,bootstrap-migrate}:<tag>` (linux/amd64, user 65532, label `org.datropix.migrations.sha256` = `migrations-hash.sh` of `backend/migrations/*.sql` + `backend/crates/db/bootstrap/*.sql`, non-recursive, T-0073); `load-images.sh` requires api + worker + bootstrap-migrate in the artifact; `deploy.sh <staging\|production> <tag>`: push (api, worker + image-only `bootstrap-migrate` → `<prefix>/bootstrap-migrate:<tag>`, never registered or rolled, T-0075) → **migration guard** (release label = label of the image pinned in the bootstrap state machine, else stop before the state machine starts or anything rolls) → bootstrap state machine `SUCCEEDED` → roll (image + `APP_VERSION`) → `/health` `version` = tag → web; env `BOOTSTRAP_STATE_MACHINE_ARN`, `API_BASE_URL` + the four older ones; production needs `CONFIRM_PRODUCTION`; `DRY_RUN=1` calls nothing. Driven by `.github/workflows/deploy-staging.yml` |
| `infra/monitoring/` (T-0015, not applied) + `infra/monitoring/restore-drill/{run.sh,drill.sh}` (CI job `restore-drill`, T-0061) | module `monitoring`: KMS-encrypted SNS alert topic → `alert_emails`, CloudWatch alarms (runbook `ai-workspace/knowledge/runbooks/alerts.md`), AWS Backup daily/monthly in the same region (G7, G8); restore runbook `knowledge/runbooks/db-restore.md` uses env outputs `db_subnet_group`, `db_security_group_id`, `db_parameter_group`; local drill = `sh infra/monitoring/restore-drill/run.sh` (container: `--user postgres --network none --cap-drop ALL --security-opt no-new-privileges --pids-limit 256`, T-0082) (T-0048: real `roles.sql` + every file in `backend/migrations` + synthetic seed; a new migration or tenant table is picked up automatically, but a new global table with a `tenant_id` column needs the `Global (ADR-0002 A1.1)` table comment and the seed needs rows for every new tenant table or the drill fails as vacuous). CI job `restore-drill` (T-0061) runs `run.sh` + two seeded tampers whenever `backend/migrations/`, `backend/crates/db/bootstrap/` or this folder changes — keep `run.sh`'s image equal to the CI Postgres `image:` |
| `infra/envs/production/` (T-0024, not applied) — [envs/production/README.md](envs/production/README.md) | production root: Saudi region only (`aws_region` ∈ `ksa_region_codes` AND not on the committed non-KSA deny-list), Multi-AZ, deletion protection, vault lock, CloudTrail audit (`audit.tf`), break-glass psql task + alerts (`break_glass.tf`), ≥ 1 `alert_emails`; `verify-region.sh <ksa-code>` lists every tagged resource per region |
| `infra/modules/platform/bootstrap.tf` (T-0049, not applied) | one-off ECS task `<name>-bootstrap-migrate` (roles.sql → role passwords → `migrate`); created when `bootstrap_migrate_image` is set; run ONLY by its Terraform state machine `<name>-bootstrap-migrate` (pinned revision, no overrides; the deploy role may only StartExecution it and read its definition for the T-0069 migration guard — README step 7, G11); entryPoint fixed, no PG*/SSL/log-level env; secrets `<name>/db/role-passwords` + the three `app/*-database-url` values written write-only; container contract for the T-0052 image in card T-0049 |
| `infra/scripts/validate.sh`, `check-guardrails.sh`, `test-guardrails.sh` (T-0014) | offline checks: terraform fmt/validate/test; guardrails G1–G16 (G16 T-0082: no literal `arn:aws:` — use `${local.partition}`); seeded-violation tests |
| `infra/modules/platform/ecs.tf` ECR repositories (T-0075) | one repository `<name>/<svc>` per entry of `services` **plus `<name>/bootstrap-migrate`** (image-only: pushed by every release, pinned by Terraform, never an ECS service); all IMMUTABLE tags, scan on push, KMS data key (G14); lifecycle: services keep the last 30 images, `bootstrap-migrate` expires **untagged images only** so the pinned digest never expires (T-0082, tftest `ecr_lifecycle_never_expires_the_pinned_image`) |
| `infra/modules/platform/ecs.tf` execution roles (T-0063) | one execution role per service `<name>-<svc>-ecs-exec` (output `ecs_execution_role_names`): api → `app/database-url`, worker → `app/worker-database-url`, others → no secret; explicit Deny on the migrator URL and (T-0071) on `<name>/db/role-passwords`; deploy role PassRole/UpdateService only for `local.deploy_services` (api, worker); production rule `<name>-migrator-url-read` (any reader but `<name>-bootstrap-exec`, also of the role passwords, T-0071); G13 (h) positive form against indirection + tftests pin `execution_db_secret_keys` (T-0071) |

Nothing planned beyond the present list. The staging deploy workflow (issue 2026-12-08_1200) is T-0053; the CI job
for these checks (issue 2026-12-09_0105) is job `iac` (T-0042).

## 3. Invariants (must never break)
| # | Invariant | Guarded by |
|---|-----------|-----------|
| I1 | No secret, key, password or token in any file here (only placeholders and CI/local throwaway values marked as such) | guardrail **G4** (`infra/scripts/check-guardrails.sh`, seeded tests in `test-guardrails.sh`) for IaC files + **manual check** (secret-scan recipe in team/notebooks/claude-devops.md §4) + claude-security review |
| I2 | Real personal data only in a Saudi region (ADR-0004, CONSTRAINTS §4); the AWS UAE staging holds SYNTHETIC data only and no real connector secrets | guardrails **G1–G3** (staging synthetic-only, no connector secrets, synthetic seeds) and **G7** (production: no copy/replication, no second region, deny-list wired; seeded tests in `test-guardrails.sh`) + tftests staging `rejects_any_other_region`, production `rejects_uae_even_if_listed` / `_bahrain_` / `_eu_` / `_us_` + **manual check** (every IaC PR: region + data source) |
| I3 | Local Postgres version = CI Postgres version | CI side: `rust` job step "PostgreSQL service is up, reachable and the pinned version" · compose side (`postgres:17.6-alpine` in `infra/docker/docker-compose.yml`) = **manual check** |
| I4 | No private-repo content here (this repo is public, ADR-0015) | job `private-paths` |
| I5 | Every path here has an owner (claude-devops, or claude-db for `infra/docker/postgres/**`) | job `touched-areas` + test `the real OWNERSHIP.md parses and its first row is the ** fallback` |
| I6 | Docker work uses its own compose project and ports; never touch another agent's containers | **manual check** |
| I7 | Paid services or a new cloud account need Owner approval (CONSTRAINTS §4) | **manual check** |
| I8 | A release never rolls onto a schema without its migrations: `deploy.sh` stops before the state machine starts or anything rolls unless the Terraform-pinned bootstrap image carries the release's migration set; the deploy role only READS what the state machine runs (T-0069, PR #60 B1 kept) | `infra/deploy/test-deploy.sh` `guard …` cases + guardrail **G11** (deploy role `states:` grants only on the bootstrap state machine and only the actions `StartExecution` / `DescribeExecution` / `DescribeStateMachine`, no wildcard; no RunTask, no bootstrap PassRole) |
| I9 | The bootstrap-migrate image ships with every release into its own immutable, scanned, KMS-encrypted repository, and is never rolled as a service (only the Terraform state machine runs it) (T-0075) | guardrail **G14** (+ 9 seeded tests) · `test-deploy.sh` `bootstrap-migrate image pushed … never registered or rolled`, `SERVICES naming bootstrap-migrate → exit 2`, `load: bootstrap-migrate missing …` · tftests `bootstrap_image_repository_but_no_service` (staging + production) · `deploy-staging` `build` runs `acceptance.sh` on the image before it is saved |

## 4. How to change things safely
- **Change the Postgres version:** one PR changes the compose image, the CI service `image:` (tag + index digest) and
  `EXPECTED_POSTGRES_VERSION` together (.github/CI.md, Database notes). Needs claude-db sign-off.
- **Add an environment variable** a service needs: add it to `.env.example` (append-only) the same day, document it
  next to its use, never commit the value.
- **Add IaC for a new environment:** its own folder, region stated at the top, its own card; claude-security reviews
  encryption at rest, backups and access before anything is applied.
- **Edit `infra/docker/postgres/**`:** that is claude-db's yard — a card for claude-db, or claude-db's sign-off.

## 5. Guarding tests
| Test | Where | Run |
|------|-------|-----|
| `private-paths` job, step "No private file is tracked in the public tree" | `.github/workflows/ci.yml` | every CI run |
| `touched-areas` job + `the real OWNERSHIP.md parses and its first row is the ** fallback` | `.github/scripts/touched-areas.test.mjs` | `node --test .github/scripts/touched-areas.test.mjs` |
| `rust` job step "PostgreSQL service is up, reachable and the pinned version" | `.github/workflows/ci.yml` | every CI run that needs `rust` |
| `terraform fmt -check`, `init -backend=false`, `validate`, `terraform test` (mock providers) per env root | `infra/scripts/validate.sh` + CI job `iac` | `bash infra/scripts/validate.sh` (Docker, offline) · CI: every run where `infra/` or `ci.yml` changed |
| guardrails G1–G16 + seeded violations (a seeded `G<n>` test passes only if `FAIL G<n>:` is printed) | `infra/scripts/check-guardrails.sh`, `infra/scripts/test-guardrails.sh` | `bash infra/scripts/test-guardrails.sh` (or the `bash:5.2` image; `GUARDRAIL_SHARD=k/n` runs one shard) · CI: job `iac-guardrails` (4 parallel shards, T-0081), same trigger |
| 47 deploy script tests, among them: `happy path deploys and verifies /health version`, `bootstrap-migrate image pushed to <registry>/dxhr-staging/bootstrap-migrate:<tag>, never registered or rolled` (T-0075), `output holds no task-definition JSON and no login token`, `bootstrap FAILED → exit 1, no task definition registered, no service rolled`, `bootstrap TIMED_OUT → exit 1, no service rolled`, `guard match → pushes, then reads the pinned revision + image BEFORE the state machine starts, then migrates and rolls`, `guard mismatch (release adds a migration) → exit 1, images pushed but nothing started/registered/rolled` + 7 more `guard:` cases, 7 `hash:` cases, `build labels every image org.datropix.migrations.sha256=<migrations-hash> (T-0069)`, `/health version mismatch → exit 1`, `task-definition user 10001 → exit 1 before register`, `DRY_RUN=1 runs without AWS and prints the plan`, input checks, build/load checks | `infra/deploy/test-deploy.sh` | `bash infra/deploy/test-deploy.sh` (needs jq) · CI: job `iac` + `deploy-staging` `dry-run` |
These IaC checks run in CI (T-0042): job `iac` in `.github/workflows/ci.yml`, fully offline (no cloud credentials,
`init -backend=false`, mock providers), required by `ci-gate`; when nothing under `infra/` (or `ci.yml`) changed,
`ci-gate` lists `iac` as NOT NEEDED, not as passed.

## 6. Dependents
- **Developers and every agent running the backend locally:** `infra/docker/docker-compose.yml` (project
  `datropix-local`, port 55432) and its bootstrap script.
- **claude-db:** `infra/docker/postgres/**` and the db test harness (`backend/crates/db/src/testing.rs`).
- **CI (`.github/`):** Postgres version kept in step (I3).
- **Later:** staging and production deploys (T-0014, T-0024), monitoring/backups (T-0015).
