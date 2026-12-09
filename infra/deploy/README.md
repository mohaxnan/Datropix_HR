# infra/deploy — releasing to staging / production

| File | What it does |
|------|--------------|
| `build-images.sh <tag>` | builds `backend/Dockerfile` targets `api` + `worker` (T-0052) for **linux/amd64** as `dxhr/<svc>:<tag>` with `--build-arg APP_VERSION=<tag>` (compiled into the api's `/health`, T-0064) and checks them: OS linux, arch amd64, USER `65532:65532` (= the task definitions, guardrail G12), no credential-like variable baked in. Tag: 1–64 of `[A-Za-z0-9._-]` (the api's rule) |
| `load-images.sh <dir> <tag> "<svc>=<id> …"` | deploy side: `docker load` the build job's artifact and require each image id = the id the build job recorded, amd64, USER `65532:65532` |
| `deploy.sh <staging\|production> <tag>` | push images → **bootstrap + migrations** (start the T-0049 state machine, no input, wait for `SUCCEEDED`) → new task-definition revision per service (image + informational `APP_VERSION=<tag>` env; refuses a container user other than `65532:65532`) → roll → wait stable → `GET <API_BASE_URL>/health` must answer `version` = `<tag>` → web bundle + CloudFront invalidation |
| `test-deploy.sh` | 19 offline tests of `deploy.sh`, `build-images.sh` (incl. the `APP_VERSION` build arg) and `load-images.sh` against stub `aws` / `docker` / `curl` (bash + jq only). CI job `iac` and the deploy workflow's `build` job run it |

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
2. **New-release migrations** are handled (card T-0053 § Blockers for enabling; follow-up card requested).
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

### Decisions (T-0053)
- **Migrations run from the Terraform-pinned bootstrap image**, not from the commit being deployed (PR #60 B1:
  the deploy role cannot choose what runs with the master secret). A release that adds a migration therefore needs
  a reviewed Terraform apply that bumps `bootstrap_migrate_image` first; otherwise `/health` still passes but the new
  code runs against the old schema. **Blocker for enabling** (card T-0053 § Blockers for enabling).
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
