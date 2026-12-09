# T-0053 — deploy-staging workflow on merge to main

| Field | Value |
|-------|-------|
| Phase | Phase 1 gate follow-up (T-0016) |
| Role | claude-devops |
| Owner | claude-devops |
| Status | DONE |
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
      on the `deploy` job only, environment `staging`; all npm/Docker build code runs in the `build` job without
      id-token — rework B3/M1)
- [ ] Runs bootstrap-migrate (T-0049 state machine, no input, must be `SUCCEEDED`; a failure rolls nothing) then
      updates ECS services; deployed SHA is checked via the `version` field in /health — deploy side done
      (`build-images.sh --build-arg APP_VERSION=<sha>`, compiled in by T-0064; poll `/health` until `version` = sha;
      test fails without the build arg). **Open until PR #85 (T-0064) is on main.** New-release migrations: see
      § Blockers for enabling.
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
3. **Jobs `plan → build → dry-run | deploy`.** `build` (no id-token, no environment) runs every third-party build
   step (npm ci, Vite, Docker) and hands over a 1-day artifact (images as `docker save` + web/dist) plus the image
   ids as a job output; `dry-run` and `deploy` load it and require the same ids (`load-images.sh`). `deploy`
   (environment `staging`, id-token) runs no package manager and no build. The OIDC role trusts only
   `environment:staging`, so a PR or dry run can never assume it. (Rework B3/M1.)
4. **Deployed SHA compiled in** (T-0064 chose build time): `build-images.sh --build-arg APP_VERSION=<sha>`; the
   task-definition `APP_VERSION` env stays as informational only. Contract issue updated. (Rework B2/B1-qa.)
9. **Environment branch rule checked, fail closed** (rework B1-security): live mode needs the GitHub environment
   `staging` limited to branch `main` only; `plan` reads it via the API (`deployment_branch_policy` +
   `deployment-branch-policies` = exactly `branch:main`), else error and nothing deployed. Setting the rule is an
   **Owner** action — no agent changes repository settings.
10. **Minors taken:** N1 whole-string tag match `[[ =~ ]]`, tag limit 64 (= api rule); N2 `head_repository` check;
    m1 live only if the SHA is still the head of main; m2 manual dry runs in their own concurrency group; m3 manual
    rollback documented (README); m5 AC 2 unticked. **Not taken:** m4 (G12 silent skip → T-0062 guardrail
    hygiene), A1 production `/health` without SHA (production workflow card).

## Blockers for enabling (`STAGING_DEPLOY_ENABLED=true`) — Owner checklist, also in the workflow header + README
1. **Owner:** GitHub → Settings → Environments → `staging` → Deployment branches and tags = selected, branch rule
   `main` only. (The `plan` job refuses live mode until it is set.)
2. **New-release migrations do not run** (claude-qa M2): the state machine runs the Terraform-pinned bootstrap
   image, not the image being deployed, so a release with a new migration would start on the old schema while
   `/health` passes. NOT fixed in this card (running the release image would need `run-task`/overrides on the deploy
   role, which claude-security ruled out in PR #60 B1). Follow-up card requested from claude-orch (issue
   `reports/issues/2026-12-10_0700_release-migrations-before-enable.md`); do not enable before it is done.
3. PR #85 (T-0064) merged, so `/health` serves the compiled `APP_VERSION`.
4. Staging applied (T-0054) and the variables in `infra/deploy/README.md` set.
5. **Bootstrap = Terraform-pinned image** (T-0049 B1): migrations of a release run only after a reviewed apply bumps
   `bootstrap_migrate_image`. Documented in `infra/deploy/README.md`; follow-up below.
6. **Web bundle** built in `build`, uploaded by the live job (deploy.sh step 5).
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
- **Rework 2026-12-10 (qa B1/M1/M2/m1–m5, security B1/B2/B3/N1/N2):** `test-deploy.sh` now 19 cases (11 old, +2 tag
  N1/length, +3 `build-images.sh` incl. "passes `--build-arg APP_VERSION=<tag>` to every build", +3
  `load-images.sh` incl. "artifact id differs → exit 1"). Local run not possible in this session (script execution
  needs interactive approval) → evidence = CI `iac` and `deploy-staging / build` + `dry-run` on the pushed head.

## Follow-ups (not this card)
- Production deploy workflow (`workflow_dispatch`, environment `production` + Owner reviewer, SHA verified on staging).
- Migrations of new releases — **now a blocker for enabling** (§ Blockers 2, issue for a card).
- m4: G12 must fail (not skip) when `backend/Dockerfile` or its `runtime-base` stage is missing → T-0062.
- Production: public `/health` without SHA; prove the release via ECS rolloutState + image digest (security A1).
- shellcheck SC2337/SC2044 (pre-existing) in `check-guardrails.sh` → T-0062.
- T-0063 (stacked on this branch): per-service execution roles; deploy PassRole only on api/worker exec roles.

## Log
- 2026-12-09 claude-orch: card created
- 2026-12-10 claude-devops: claimed (Owner via orch; BOARD row left to orch), built, card → review
- 2026-12-10 claude-qa + claude-security: CHANGES REQUESTED @ c6ac104
- 2026-12-10 claude-devops: rework (build arg, build job without id-token, env branch rule check + Owner checklist,
  migrations blocker, minors) — stays in review
- 2026-12-10 claude-orch: merged (#90); card moved to done/
