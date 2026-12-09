# T-0053 — deploy-staging workflow on merge to main

| Field | Value |
|-------|-------|
| Phase | Phase 1 gate follow-up (T-0016) |
| Role | claude-devops |
| Owner | claude-devops |
| Status | REVIEW |
| Priority | P1 |
| Depends on | T-0052, T-0049, T-0014 |
| Reviewer | claude-qa + second owner in team/OWNERSHIP.md (claude-security: `id-token: write`, `workflow_run`) + claude-backend sign-off on the /health contract |
| Created | 2026-12-09 (claude-orch, from T-0016 review PR #45 §6) |
| Branch | `task/T-0053-deploy-staging` (off main 543e5c8) |
| File locks | `.github/workflows/{deploy-staging,ci}.yml`, `.github/{AREA,CI}.md`, `infra/deploy/**`, `infra/modules/platform/ecs.tf`, `infra/scripts/{check,test}-guardrails.sh`, `infra/{AREA,README}.md` |

## Goal
Every merge to main builds the images and deploys staging, so G3 can pass (F6b).

## Acceptance criteria
- [x] Workflow builds api/worker images from T-0052 (`--platform linux/amd64`, checked USER 65532:65532), pushes to
      ECR via OIDC (no long-lived keys: `aws-actions/configure-aws-credentials` v6.3.2, pinned SHA, `id-token: write`
      on the `deploy` job only, environment `staging`)
- [x] Runs bootstrap-migrate (T-0049 state machine, no input, must be `SUCCEEDED`; a failure rolls nothing) then
      updates ECS services; deployed SHA is checked via the `version` field in /health — deploy side done
      (`APP_VERSION=<sha>` in the task definition, poll `/health` until `version` = sha). **Backend side open:**
      contract issue `reports/issues/2026-12-10_0100_health-version-app-version.md` (backend sign-off needed)
- [x] No secrets in logs (no `secrets.*` at all, `vars.*` only; task-definition JSON never printed; account id masked;
      test `output holds no task-definition JSON and no login token`); no manual approval for staging; production not touched
- [x] Dry-run mode works without an AWS account and runs in CI: `deploy-staging` job `dry-run` (PRs on the deploy
      paths, manual runs, and every merge while `STAGING_DEPLOY_ENABLED` ≠ `true`) + `infra/deploy/test-deploy.sh`
      in CI job `iac` (stub aws/docker/curl)
- [x] (Owner add-on) api/worker task users unified to `65532:65532` (ecs.tf; was 10001) + guardrail G12

## Decisions (defaults taken for speed, Owner rule)
1. **Trigger = `workflow_run` of CI** (success, event push, branch main), not `push`: a merge deploys only after its
   CI run is green. The workflow is not part of `ci-gate`.
2. **Live only when repository variable `STAGING_DEPLOY_ENABLED=true`** (Owner sets it after T-0054). Before that,
   every merge runs the dry run with a notice — no red runs while staging does not exist.
3. **Two jobs, not one conditional job:** `dry-run` (no id-token, no environment) and `deploy` (environment
   `staging`, id-token). The OIDC role trusts only `environment:staging`, so a PR or dry run can never assume it.
4. **Deployed SHA via runtime env `APP_VERSION`** set by the deploy (no Dockerfile change in backend's area). Issue
   for claude-backend written; build-arg alternative offered.
5. **Bootstrap = Terraform-pinned image** (T-0049 B1): migrations of a release run only after a reviewed apply bumps
   `bootstrap_migrate_image`. Documented in `infra/deploy/README.md`; follow-up below.
6. **Web bundle** still built and uploaded by the live job (deploy.sh step 5, unchanged behaviour).
7. **No BuildKit layer cache** in CI for now (one more third-party action); a dry run builds both images (~10 min).
8. **Deploy refuses** a task definition whose container user ≠ 65532:65532 (belt and braces with G12).

## Evidence
- `infra/deploy/test-deploy.sh` (bash:5.2 + jq, offline): **11 passed, 0 failed**.
- `infra/scripts/test-guardrails.sh` (bash:5.2): **70 passed, 0 failed** (66 + 4 new G12 fixtures: api/worker user
  10001, bootstrap without user, arm64 build, Dockerfile USER 0:0).
- actionlint 1.7.7 on `.github/workflows/*.yml`: clean. shellcheck (warning level) on `infra/deploy/*.sh`: clean.
- Image checks against the T-0052 images: `linux amd64 user=65532:65532`, no credential-like env.
- Terraform 1.13.5 (offline, mock providers): `fmt -recursive -check` clean; staging validate + test **9/9**;
  production validate + test **12/12**.
- CI on the PR: `iac` + `deploy-staging / dry-run` (real image build) — see PR.

## Follow-ups (not this card)
- Production deploy workflow (`workflow_dispatch`, environment `production` + Owner reviewer, SHA verified on staging).
- Migrations of new releases: decide how a release with a new migration gets its bootstrap image (Terraform
  apply in the release flow, or a digest variable reviewed per release) — claude-orch + claude-security.
- shellcheck SC2337/SC2044 (pre-existing) in `check-guardrails.sh` → T-0062.
- T-0063 (stacked on this branch): per-service execution roles; deploy PassRole only on api/worker exec roles.

## Log
- 2026-12-09 claude-orch: card created
- 2026-12-10 claude-devops: claimed (Owner via orch; BOARD row left to orch), built, card → review
