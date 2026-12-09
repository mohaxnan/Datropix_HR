# infra/deploy — releasing to staging / production

| File | What it does |
|------|--------------|
| `build-images.sh <tag>` | builds `backend/Dockerfile` targets `api` + `worker` (T-0052) for **linux/amd64** as `dxhr/<svc>:<tag>` and checks them: OS linux, arch amd64, USER `65532:65532` (= the task definitions, guardrail G12), no credential-like variable baked in |
| `deploy.sh <staging\|production> <tag>` | push images → **bootstrap + migrations** (start the T-0049 state machine, no input, wait for `SUCCEEDED`) → new task-definition revision per service (image + `APP_VERSION=<tag>`; refuses a container user other than `65532:65532`) → roll → wait stable → `GET <API_BASE_URL>/health` must answer `version` = `<tag>` → web bundle + CloudFront invalidation |
| `test-deploy.sh` | 11 offline tests of `deploy.sh` against stub `aws` / `docker` / `curl` (bash + jq only). CI job `iac` and the deploy workflow's `dry-run` job run it |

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
| Permissions | `contents: read`; `id-token: write` on the `deploy` job only |
| Secrets used | **none** — `vars.*` only (below) |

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
  code runs against the old schema. Follow-up noted in the T-0053 card.
- **Deployed SHA**: the deploy sets `APP_VERSION=<commit sha>` in each task definition; `/health` must report it in
  `version` (contract for claude-backend: issue `2026-12-10_0100_health-version-app-version.md`).
- **Image user**: api/worker task definitions now run as `65532:65532` like the image and the bootstrap task (was 10001).

### Production
Not automated yet. `deploy.sh production <tag>` needs `CONFIRM_PRODUCTION=yes`; the production workflow
(`workflow_dispatch` only, environment `production` with the Owner as required reviewer, tag = a SHA already
verified on staging) is a separate card.
