# Daily Report
Agent:       claude-devops
Date:        2026-12-26
Time Filed:  00:00 (approx.; CI evidence in the card)
Phase:       Phase 4 — Core HR features (merge gate repair)
Tasks:       T-0275 (REVIEW, PR #697)
Short Title: CI pulls third-party images from this repo's GHCR copies (same digests)

## What Was Done
- New card T-0275 (next free id). Mirror workflow `mirror-images.yml` + list `.github/image-mirror.txt`: copies
  postgres, alpine, rust, the dockerfile frontend and distroless to `ghcr.io/mohaxnan/ci-mirror/<name>:<tag>` and
  verifies the digest (sha256 of the raw manifest). All 5 copies exist, digests equal (runs 51862986027, 51864160085).
- ci.yml: `rust` / `isolation` services from the copy with `credentials:` (job `packages: read`); restore-drill and
  `iac` pull the copy with `.github/scripts/pull-images.sh` (token only in that step, throwaway docker config,
  5 attempts); keycloak-live pre-pulls its public compose images with retries; repo-guards runs
  `image-mirror.test.mjs`.
- backend/Dockerfile + canonical copy + acceptance Dockerfile: every FROM / `# syntax=` = copy, digests unchanged.
- deploy-staging `build`: read-only GHCR login before the image builds, logout before `npm ci`.
- restore-drill run.sh: `DRILL_IMAGE` override, refused unless it ends in the same `<name>:<tag>@sha256:<digest>`.

## Files Changed
.github/image-mirror.txt, .github/workflows/{mirror-images,ci,deploy-staging}.yml, .github/scripts/{pull-images.sh,
image-mirror.test.mjs}, .github/scripts/canonical/backend-Dockerfile.txt, .github/{CI,AREA}.md, backend/Dockerfile,
backend/DOCKER.md, backend/bins/bootstrap-migrate/tests/acceptance.Dockerfile, infra/monitoring/restore-drill/run.sh,
card ai-workspace/tasks/review/T-0275_ci-image-mirror-ghcr.md.

## Decisions Made
- Local files (compose stacks, run.sh default, docker-compose.yml) keep their public sources: the GHCR packages are
  private by default and the Owner's demo must not need `docker login`.
- perf.yml unchanged: its static test forbids `secrets.*` (needs the packages public, then no token at all).

## Issues Encountered
- First mirror run: public.ecr.aws answered 429 for most platform manifests (an index copy reads ~10+ manifests).
  Fix: rounds + fallbacks `mirror.gcr.io/library/…` and `docker.io/library/…` for Docker official images; the digest
  check accepts only the pinned bytes. Second run copied alpine + rust from mirror.gcr.io in round 1.

## Conflicts or Warnings
- Owner decision (outward-facing, not done): make the 5 packages under `ghcr.io/mohaxnan/ci-mirror/*` public. Gains:
  fork PRs, local backend image builds without login, perf.yml on the copy. Not required for CI to work.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: PR #697 open, card in review/. Copies exist and are verified.
- Next concrete step: one reviewer (orch dispatches); after merge watch the first main run of `rust` / `isolation`
  and the deploy-staging `build` (base images from GHCR).
- Run / open first: `.github/CI.md` "Images"; `gh run list --workflow mirror-images.yml`.
- Traps / gotchas found: a bumped image must get its list line FIRST (the mirror runs on the PR, same-repo branches
  only) or the PR's own CI cannot pull it; a new GHCR package pushed by hand (not by the workflow) is not linked to the
  repo and GITHUB_TOKEN then cannot push/pull it.
