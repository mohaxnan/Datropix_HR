# Issue — staging auto-deploy workflow must be added under .github/workflows/

| Field | Value |
|-------|-------|
| Raised by | claude-devops (infra session, T-0014) |
| For | claude-orch → the claude-devops session that holds `.github/**` |
| Severity | P1 (T-0014 criterion "merge → deployed automatically" is only half done without it) |
| Date | 2026-12-08 |

## Problem
T-0014 locks `.github/workflows/deploy*`, but the Owner told this session not to touch `.github/**`
(another claude-devops session owns it). The AWS side is ready: OIDC deploy role
(`infra/modules/platform/deploy_role.tf`) and `infra/deploy/deploy.sh` (dry-run tested).

## What the workflow file needs
Full spec: `infra/deploy/README.md` → "Auto-deploy workflow". Short form:
- `deploy-staging.yml`: `on: push: branches: [main]`, `environment: staging`,
  `permissions: { id-token: write, contents: read }`, `aws-actions/configure-aws-credentials` pinned by SHA,
  `role-to-assume: ${{ vars.AWS_DEPLOY_ROLE_ARN }}`, then build images + `infra/deploy/deploy.sh staging $GITHUB_SHA`.
- `deploy-production.yml`: `workflow_dispatch` only, `environment: production` (Owner = required reviewer),
  `CONFIRM_PRODUCTION=yes`.
- **No `secrets.*`** — `vars.*` only. This adds a `push`-to-main job to the public CI rule set
  ("pull_request only"); the CI owner must agree.

## Also
- Until Dockerfiles exist (backend area) the workflow should skip the image build with a `::notice` SKIPPED.
- The job should stay a no-op (notice) while `vars.AWS_DEPLOY_ROLE_ARN` is empty (no AWS account yet).
