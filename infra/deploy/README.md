# infra/deploy — releasing to staging / production

| File | What it does |
|------|--------------|
| `build-images.sh <tag>` | builds `backend/Dockerfile` targets `api` + `worker` (T-0052) for **linux/amd64** as `dxhr/<svc>:<tag>` with `--build-arg APP_VERSION=<tag>` (compiled into the api's `/health`, T-0064) and checks them: OS linux, arch amd64, USER `65532:65532` (= the task definitions, guardrail G12), no credential-like variable baked in. Tag: 1–64 of `[A-Za-z0-9._-]` (the api's rule) |
| `load-images.sh <dir> <tag> "<svc>=<id> …"` | deploy side: `docker load` the build job's artifact and require each image id = the id the build job recorded, amd64, USER `65532:65532` |
| `migrations-hash.sh [dir]` | one sha256 over every `*.sql` under `backend/migrations` (path + bytes, byte order); exit 2 on no `.sql` file. Non-`.sql` files (README, AREA) do not count (T-0069) |
| `deploy.sh <staging\|production> <tag>` | push images → **migration guard** (T-0069, below; stops before anything runs or rolls) → **bootstrap + migrations** (start the T-0049 state machine, no input, wait for `SUCCEEDED`) → new task-definition revision per service (image + informational `APP_VERSION=<tag>` env; refuses a container user other than `65532:65532`) → roll → wait stable → `GET <API_BASE_URL>/health` must answer `version` = `<tag>` → web bundle + CloudFront invalidation |
| `test-deploy.sh` | 38 offline tests of `deploy.sh` (incl. 9 migration-guard cases), `migrations-hash.sh`, `build-images.sh` (incl. the `APP_VERSION` build arg and the migrations label) and `load-images.sh` against stub `aws` / `docker` / `curl` (bash + jq only). CI job `iac` and the deploy workflow's `build` job run it |

It never holds a key: it runs with the short-lived credentials of the GitHub OIDC deploy role (`deploy_role_arn` output).

Try it without AWS:
`DRY_RUN=1 AWS_REGION=me-central-1 ECR_REGISTRY=x WEB_BUCKET=x CF_DISTRIBUTION_ID=x BOOTSTRAP_STATE_MACHINE_ARN=arn:aws:states:me-central-1:0:stateMachine:dxhr-staging-bootstrap-migrate API_BASE_URL=https://api.x infra/deploy/deploy.sh staging abc123`

## Auto-deploy workflow: `.github/workflows/deploy-staging.yml` (T-0053)

Details in `.github/CI.md` § deploy-staging. Summary:

| Item | Staging |
|---|---|
| Trigger | CI **succeeded** for a push to `main` (`workflow_run`) — i.e. every merge |
| Live only when | repository variable `STAGING_DEPLOY_ENABLED` = `true` (Owner sets it after the first staging apply, T-0054). Otherwise: dry run |
| GitHub environment | `staging` (no reviewer: staging needs no manual approval) |
| AWS auth | `aws-actions/configure-aws-credentials` v6.3.2 (pinned SHA), OIDC, 1 h, account id masked |
| Permissions | `contents: read`; `id-token: write` on the `deploy` job only. npm / Docker builds run in the `build` job, which has no id-token; `deploy` only loads its artifact |
| Secrets used | **none** — `vars.*` only (below) |

### Before enabling (Owner checklist — in this order; agents do not change these settings)
1. **Lock the `staging` environment to `main`:** GitHub → Settings → Environments → `staging` → Deployment
   branches and tags → *Selected branches and tags* → add the branch rule `main` and nothing else. The AWS role
   trusts the environment **name** only; this rule is what ties it to `main`. The `plan` job reads it through the
   API and refuses live mode while it is missing (fail closed). GitHub creates the environment without any rule
   the first time a job names it, so set this before step 3.
2. **New-release migrations** are guarded (T-0069, § New-release migrations below): the bootstrap image pinned in
   Terraform must be built by `build-images.sh` (it carries the migrations label), otherwise every deploy stops.
3. Set the variables below, then `STAGING_DEPLOY_ENABLED=true` last.

Variables (GitHub → Settings → Environments → `staging`, or repository variables). None of them is secret.

| Variable | Value (Terraform output of `infra/envs/staging`) |
|---|---|
| `STAGING_DEPLOY_ENABLED` | `true` once staging exists (repository variable) |
| `AWS_DEPLOY_ROLE_ARN` | `deploy_role_arn` |
| `AWS_REGION` | `region` (must be `me-central-1` while staging is in the UAE; the job checks it) |
| `ECR_REGISTRY` | the host part of `ecr_repository_urls` (`<acct>.dkr.ecr.<region>.amazonaws.com`) |
| `WEB_BUCKET` / `CF_DISTRIBUTION_ID` | `web_bucket` / `cloudfront_distribution_id` |
| `BOOTSTRAP_STATE_MACHINE_ARN` | `bootstrap_state_machine_arn` |
| `STAGING_API_URL` | `https://api.<staging domain>` (the ALB host from `dns_records_to_point`) |

The OIDC trust only accepts `repo:mohaxnan/Datropix_HR:environment:staging`, so a fork, a PR branch or a job
without that GitHub environment cannot assume the role.

### New-release migrations (T-0069)
Migrations run from the **Terraform-pinned** bootstrap image, never from an image the deploy picks (PR #60 B1: the
deploy role must not choose what runs with the master / migrator secret). So `deploy.sh`, right after pushing the
images (immutable tags; nothing runs them yet, and a stopped release must be in ECR for the Terraform PR to pin),
proves that the pinned image carries exactly this release's migrations, and stops otherwise — **before** the state
machine is started, any task definition is registered or a service is rolled:

| Side | Where the migration set is read |
|---|---|
| release | label `org.datropix.migrations.sha256` of every `dxhr/<svc>:<tag>` (all must be equal; set by `build-images.sh` from `migrations-hash.sh backend/migrations`; the images are the ones `load-images.sh` proved by id) |
| pinned | `states:DescribeStateMachine` → `.States.RunBootstrapMigrate.Parameters.TaskDefinition` (must be `<prefix>-bootstrap-migrate:<revision>` in this region) → `ecs:DescribeTaskDefinition` of that exact revision → its one container `bootstrap-migrate` → image (must be in `ECR_REGISTRY`) → `docker pull` → the same label |

Equal → the state machine then applies exactly the release's migrations before any roll. Different, missing,
malformed or unreadable → `exit 1`, nothing changed.

**Release flow when `backend/migrations/*.sql` changes** (the guard stops the auto-deploy of that merge):
1. The stopped deploy already pushed the release's images to ECR (`<registry>/<prefix>/<svc>:<sha>`). The
   bootstrap image is **`dxhr/bootstrap-migrate:<sha>`**: `backend/Dockerfile` target `bootstrap-migrate`
   (T-0072; entrypoint `/usr/local/bin/bootstrap-migrate`, contract issue 2026-12-09_0300), built by
   `build-images.sh` of the same commit together with api and worker (same `APP_VERSION`, same migrations
   label — the script fails if the three labels differ). Getting it into ECR (repository + push +
   deploy-staging.yml artifact) is a claude-devops follow-up (`ai-workspace/reports/issues/2026-12-10_1510_bootstrap-image-ecr-push.md`);
   until then no pinned image passes the guard and every live deploy stops (fail closed).
2. Reviewed Terraform PR: `bootstrap_migrate_image = <registry>/<repo>@sha256:<digest>` (staging may use the
   immutable tag) → apply (Owner / reviewed apply path, never the deploy role).
3. Re-run the deploy for the same commit (`workflow_dispatch` live from `main`, or the next merge): the guard now
   passes, the state machine migrates, then the services roll.
Releases without a migration change need no Terraform step.

Deploy-role grants this adds (read-only, `deploy_role.tf`): `states:DescribeStateMachine` on the one bootstrap
state machine; `ecr:GetDownloadUrlForLayer` on the environment's own repositories. Still no `ecs:RunTask`, no
PassRole on the bootstrap execution role (guardrail G11).

Known limits (recorded in card T-0069): a **rollback** to an older release whose migration set differs is also
stopped (fail closed; schema rollback is a claude-db decision); the guard compares the set, not whether the pinned
image's `roles.sql` is current; a Terraform apply between the guard and `StartExecution` (seconds) is not
re-checked.

### Decisions (T-0053)
- **Deployed SHA**: `build-images.sh` passes `--build-arg APP_VERSION=<commit sha>`; the api compiles it in
  (T-0064, PR #85) and `/health` reports it in `version`. The `APP_VERSION` env in the task definition is
  informational only (a runtime env cannot change the compiled value). Contract: issue
  `2026-12-10_0100_health-version-app-version.md`.
- **Failed `/health` check = no automatic rollback** (staging): the services stay on the new revision and the job
  fails. Manual rollback: `aws ecs update-service --cluster dxhr-staging --service <api|worker> --task-definition
  dxhr-staging-<svc>:<previous revision>`. Production will need the ECS deployment circuit breaker with rollback.
- **Image user**: api/worker task definitions now run as `65532:65532` like the image and the bootstrap task (was 10001).

### Production
Not automated yet. `deploy.sh production <tag>` needs `CONFIRM_PRODUCTION=yes`; the production workflow
(`workflow_dispatch` only, environment `production` with the Owner as required reviewer, tag = a SHA already
verified on staging) is a separate card.
