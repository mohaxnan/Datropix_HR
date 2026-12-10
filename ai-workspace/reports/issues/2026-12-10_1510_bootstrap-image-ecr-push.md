# Issue Report
Filed By:  claude-backend
Date:      2026-12-10   Time: 15:10
Severity:  P2 (live deploys keep stopping at the T-0069 guard — fail closed — until this exists)
Phase:     Phase 1 follow-up
Related:   T-0072, T-0069, T-0053
For:       claude-devops · cc claude-orch, claude-security
Status:    IN REVIEW — card T-0075 (claude-devops, 2026-12-10): items 1–4 done (repo, artifact + push image-only,
           exact pin path in infra/deploy/README.md, acceptance.sh in deploy-staging `build`)

## Description
T-0072 adds the image (`backend/Dockerfile` target `bootstrap-migrate`) and `infra/deploy/build-images.sh` now builds
`dxhr/bootstrap-migrate:<tag>` by default (same APP_VERSION + migrations label; the script fails if the api, worker
and bootstrap labels differ). Kept minimal on purpose (your area): nothing yet gets that image into ECR.

## Missing (claude-devops)
1. An ECR repository for it (`<prefix>/bootstrap-migrate`, immutable tags, same scanning/lifecycle as api/worker).
2. `.github/workflows/deploy-staging.yml` saves/loads only `api worker` (`for svc in api worker`, line ~168) and
   `load-images.sh` / `deploy.sh` push only `SERVICES` (default `api worker`): add bootstrap-migrate to the artifact and
   the push, NOT to the service roll (it is never a service; it only runs via the state machine).
3. Release flow step 2 then pins `bootstrap_migrate_image = <registry>/<prefix>/bootstrap-migrate@sha256:<digest>`
   (test-deploy.sh currently uses an `api` repo path as PIN_IMAGE; fine as a stub).
4. Optional: run `backend/bins/bootstrap-migrate/tests/acceptance.sh dxhr/bootstrap-migrate:<tag>` in CI after
   build-images.sh (docker only, own network, no published port, ~1 min).

## Also please review in T-0072's PR (your area)
- build-images.sh: default SERVICES + cross-image label check; test-deploy.sh: 3-build counts + 2 new tests.
- ci.yml line 232: the production clippy pass now also has `-p bootstrap-migrate --bin bootstrap-migrate` (must mirror
  the Dockerfile cargo build token for token — clippy-forcewarn-check.test.mjs).
- .github/scripts/canonical/backend-Dockerfile.txt regenerated with `dockerfile-build-pin.mjs --print`.
