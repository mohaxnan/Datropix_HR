# infra/deploy — releasing to staging / production

`deploy.sh <staging|production> <image-tag>` pushes the images, rolls the ECS services to a new
task-definition revision, uploads the web bundle and invalidates CloudFront. It never holds a key:
it runs with the short-lived credentials of the GitHub OIDC deploy role (`deploy_role_arn` output).

Try it without AWS: `DRY_RUN=1 AWS_REGION=me-central-1 ECR_REGISTRY=x WEB_BUCKET=x CF_DISTRIBUTION_ID=x infra/deploy/deploy.sh staging abc123`

## Auto-deploy workflow (to be added under `.github/workflows/`)

`.github/**` is outside this card's session (another claude-devops session holds it — see issue
`reports/issues/2026-12-08_1200_deploy-workflow-needs-github-dir.md`). The workflow it needs:

| Item | Staging | Production |
|---|---|---|
| Trigger | `push` to `main` (after ci-gate passed on the PR) | `workflow_dispatch` only |
| GitHub environment | `staging` | `production` — **required reviewer: the Owner** |
| AWS auth | `aws-actions/configure-aws-credentials` (pinned SHA), `role-to-assume: ${{ vars.AWS_DEPLOY_ROLE_ARN }}` | same, production role |
| Permissions | `id-token: write`, `contents: read` | same |
| Secrets used | **none** (`vars.*` only: role ARN, region, registry, bucket, distribution id) | none |
| Steps | build images `dxhr/api`, `dxhr/worker` tagged with the commit SHA → `npm run build -w web` → `infra/deploy/deploy.sh staging $GITHUB_SHA` | same with `CONFIRM_PRODUCTION=yes`, tag = an already-deployed staging SHA |

The OIDC trust only accepts `repo:mohaxnan/Datropix_HR:environment:<env>`, so a fork, a PR branch
or a job without that GitHub environment cannot assume the role. This changes the public-CI rule
"pull_request only, no secrets.*" only by adding a `push`-to-main job that uses **no secrets** — the
other session's owner (CI) must agree.

Dockerfiles for `api` / `worker` do not exist yet (backend area). Until they do, the workflow builds
nothing and the services run the `bootstrap` tag, which will fail health checks — expected.
