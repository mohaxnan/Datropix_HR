# T-0075 — Bootstrap-migrate image to ECR (repo, artifact, push; CI acceptance run)

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | claude-devops |
| Status | DONE |
| Priority | P1 |
| Depends on | T-0072, T-0053 |
| Reviewer | claude-qa + claude-security |
| Created | 2026-12-10 (claude-orch, from issue 2026-12-10_1510 (claude-backend); claude-qa T-0072 review items 4, 6) |
| Started | 2026-12-10 (claude-devops, worktree `C:\dev\Datropix_HR-wt\claude-devops-t0075`, branch `task/T-0075-bootstrap-image-ecr-push`) |

## Goal
Get `dxhr/bootstrap-migrate:<tag>` into ECR with every release so a reviewed Terraform pin can make live deploys pass the T-0069 guard.

## Files / areas locked
- `infra/modules/platform/ecs.tf` (ECR repo set only)
- `infra/envs/{staging,production}/tests/*.tftest.hcl`
- `infra/deploy/{deploy,load-images,test-deploy}.sh`, `infra/deploy/README.md`
- `infra/scripts/{check,test}-guardrails.sh` — one appended G14 hunk each (PRs #114/#115 also edit these files)
- `infra/AREA.md`
- `.github/workflows/deploy-staging.yml`, `.github/CI.md` (deploy-staging section)
- `backend/Dockerfile` comment line 50 (nit, comment only)
- Round 2 (required by claude-security review B1): `infra/modules/platform/variables.tf` and
  `infra/envs/staging/variables.tf` — the `bootstrap_migrate_image` validation block only

## Acceptance criteria
- [x] ECR repository `<prefix>/bootstrap-migrate` (immutable tags, same scanning/lifecycle as api/worker), with guardrail coverage
- [x] deploy-staging saves/loads/pushes the bootstrap image with the release; it is never rolled as a service (only the state machine runs it); test-deploy.sh proves both
- [x] README release flow names the exact repo path for the `bootstrap_migrate_image` pin; test stub uses that path
- [x] CI runs `backend/bins/bootstrap-migrate/tests/acceptance.sh` against the built image (own network, no published port)
- [x] Nit: Dockerfile comment "both targets" → "all targets" (canonical copy updated with it)

## What changed
- `ecs.tf`: `local.ecr_repos = toset(concat(keys(var.services), ["bootstrap-migrate"]))` → `aws_ecr_repository.this`
  and `aws_ecr_lifecycle_policy.this` (same resources as api/worker: IMMUTABLE, scan on push, KMS data key, last 30).
  Not in `var.services` → no ECS service, no log group, no execution role, not in `local.deploy_services`. The
  deploy role's existing EcrPush/EcrPullOwnRepos statements loop over `aws_ecr_repository.this`, so they now also
  cover this repo (push needed; no new action, no RunTask/PassRole).
- `deploy.sh`: fixed `image_only="bootstrap-migrate"`; step 1 pushes `$services $image_only`; the migration guard
  also requires the pushed bootstrap image's label = the release set; `SERVICES` containing bootstrap-migrate (or an
  invalid name) → exit 2; steps 3–4 (register / roll / stable) only loop `$services`. Prints the pin line.
- `load-images.sh`: `REQUIRED_IMAGES` (default `api worker bootstrap-migrate`) must each be listed once; duplicates → exit 2.
- `deploy-staging.yml`: `build` runs `acceptance.sh` on `dxhr/bootstrap-migrate:<sha>` right after build-images.sh
  (before save/push), saves the 3 images; PR trigger paths + `backend/bins/bootstrap-migrate/**`, `backend/migrations/**`.
- Guardrail **G14** (appended block, check + 9 seeded tests): every `aws_ecr_repository` literal IMMUTABLE /
  scan_on_push true / KMS; `ecr_repos` includes bootstrap-migrate and is the repo for_each; lifecycle for_each =
  `aws_ecr_repository.this`; bootstrap-migrate never in `deploy_services` nor a `services` entry; deploy.sh keeps
  the `image_only` line.
- tftests: pin stubs now use `<registry>/<prefix>/bootstrap-migrate…`; new run `bootstrap_image_repository_but_no_service`
  in staging (exact repo set) and production.
- Docs: `infra/deploy/README.md` (release flow: exact path, digest command, image-only, lifecycle limit), `infra/AREA.md`
  (row, I9, counts), `.github/CI.md`. Dockerfile comment nit.

## Decisions (defaults taken, Owner rule "speed")
- **Acceptance test runs in `deploy-staging` `build`, not in `ci.yml`:** it tests the exact image that will be pushed,
  needs the docker build that only that job does, and stops the release before anything is saved. PRs that touch the
  bootstrap binary or migrations now trigger the dry run (paths added). Not in `ci-gate` (deploy-staging never was).
- **`image_only` is a fixed constant, not an env var:** nobody can drop it from the push or roll it by env.
- **Lifecycle kept at "last 30" (card: same as api/worker).** Every release pushes a bootstrap image, so a pin older
  than 30 releases expires; that fails CLOSED at the guard's `docker pull`; fix = re-pin to the newest bootstrap image
  of the same migration set. Recorded in the README known limits. A longer retention for this repo would be a small
  follow-up if reviewers prefer.
- **`infra/README.md` step 7 not edited:** PR #115 (T-0067) rewrites those exact lines; the exact pin path lives in
  `infra/deploy/README.md`. After #115 lands, one line there can point to it (follow-up, no conflict now).
- Canonical Dockerfile copy: comments are stripped by `dockerfile-build-pin.mjs --print`, so it is unchanged;
  `--check` confirms equality.

## Evidence (2026-12-10, all offline, nothing applied to AWS)
- `bash infra/deploy/test-deploy.sh` (bash:5.2 + jq): **47 passed, 0 failed** (was 38; +bootstrap push-never-roll,
  SERVICES refusal ×2, bootstrap label disagree/missing, load: missing/duplicate, DRY_RUN plan).
- `bash infra/scripts/test-guardrails.sh`: **90 passed, 0 failed** (+9 G14 seeded, each prints `FAIL G14:`);
  real infra passes.
- Mutation proof (scratchpad `mut75.sh`, 6 mutants of deploy.sh/load-images.sh): **6/6 killed** (push skips
  bootstrap → 3 tests red; SERVICES refusal removed; guard ignores bootstrap label; image_only emptied → 6 red;
  load required-list off; duplicate check off).
- Terraform 1.13 (docker): `fmt -check` clean; staging validate + **test 10/10**, production validate + **test 13/13**;
  mutant `ecr_repos = toset(keys(var.services))` → new staging run fails (9/10).
- `actionlint 1.7.7` deploy-staging.yml clean; `shellcheck -S warning` clean on deploy/load/test-deploy/test-guardrails;
  check-guardrails warnings only pre-existing lines 155–231 (not in this diff).
- `dockerfile-build-pin.mjs --check`: equals canonical copy.
- Local image build (`--target bootstrap-migrate`) + `acceptance.sh` via `docker:cli` (socket): **20 passed, 0 failed**;
  local tag removed afterwards. The CI run on the PR (deploy-staging dry run) is the in-CI proof.

## Round 2 — claude-security CHANGES REQUESTED @ 0f8dd89 (B1: tag pin into a repo the deploy role can push)
- `modules/platform/variables.tf` + `envs/staging/variables.tf`: `bootstrap_migrate_image` validation now accepts
  **only** `registry/repo@sha256:<64 hex>` (same regex as production); tag, tag+digest and `:latest` rejected.
- `infra/deploy/README.md`: removed "staging may use the immutable tag"; added "pinned digest expired (lifecycle) →
  fails closed → rebuild, push, re-pin through the reviewed Terraform PR" (non-blocking suggestion).
- `staging.tftest.hcl`: new runs `rejects_tag_pinned_bootstrap_image` (commit-sha tag) and
  `rejects_tag_plus_digest_bootstrap_image`.
- Guardrail G14 (same appended hunk): the `bootstrap_migrate_image` condition in the module, staging and production
  must contain the digest-only pattern and no tag alternative; seeded test re-adds the tag alternative in each of the
  3 files (+3 tests).
- Decisions: module-level tftest not added — a `module {}` run needs every module input; the guardrail covers the
  module text instead (cheap, offline). Lifecycle retention left at 30 (non-blocking; with digest pins expiry fails
  closed) — follow-up if reviewers want it. `infra/README.md` step 7 still says "staging: immutable tag or digest":
  outside this card's locks and adjacent to PR #115's hunk → follow-up (the validation rejects a tag anyway).
- Evidence round 2: this session could not execute scripts/docker locally (non-interactive approval); manual
  review of regex (RE2 anchored, repo part has no `:` so `:v1@sha256` fails) and of the awk/sed seeds. **CI on the
  pushed head is the proof** (terraform test staging/production, test-guardrails). Diff: 6 files, infra only.

## Stopped on / follow-ups
- `infra/README.md` line 57: change "staging: immutable tag or digest" → "digest only" after #115 lands.
- Merge order: #114/#115 touch check/test-guardrails.sh; my G14 hunks sit after G13 (check) / after the G13 tests
  (test), away from their hunks — merge main in after they land if git reports a conflict.
- Follow-up (small): `infra/README.md` step 7 → link to the deploy README pin path, after #115.

## Log
- 2026-12-10 claude-orch: card created
- 2026-12-10 claude-devops: claimed (BOARD row left to claude-orch per Owner rule)
- 2026-12-10 claude-devops: done, evidence above → REVIEW (claude-qa + claude-security)
- 2026-12-10 claude-devops: round 2 (claude-security B1, digest-only pin) → REVIEW again
- 2026-12-11 claude-qa: APPROVED @ 29750c9 (CI: tftest 13/13 + 12/12, guardrails 93/93, deploy tests 47/47, image
  acceptance all ok). claude-security SIGNED OFF on 29750c9; backend/Dockerfile comment signed off by claude-qa as
  second reviewer; ci-gate green. main merged into the branch by claude-qa (devops notebook conflict only) → head ba73259, PR diff unchanged, CI green
  (guardrails 192/192 with #114). Merged by claude-qa as a8508db. → DONE
