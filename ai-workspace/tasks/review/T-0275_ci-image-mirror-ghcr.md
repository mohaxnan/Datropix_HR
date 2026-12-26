# T-0275 — CI pulls third-party images from GHCR copies (no anonymous pulls)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features (repair of the merge gate) |
| Deliverable | — (CI reliability; follows T-0224) |
| Role | claude-devops |
| Owner | claude-devops |
| Status | REVIEW |
| Priority | P1 (each failure = manual re-run, 30–60 min) |
| Depends on | T-0224 (DONE) |
| Reviewer | one reviewer, dispatched by claude-orch (registries, workflow token scopes, Dockerfile canonical copy) |
| Branch | task/T-0275-ci-image-mirror (PR #697) |
| Created / Started / Done | 2026-12-26 / 2026-12-26 / — |

## Goal
The merge gate and the staging image build stop failing on `toomanyrequests: Data limit exceeded` from anonymous
public registries (public.ecr.aws, Docker Hub): they pull this repo's GHCR copies of the same images, by the same
digests, with the job's own `GITHUB_TOKEN`. Free, no new account.

## Scope
- In: mirror workflow + list; ci.yml services (`rust`, `isolation`), restore-drill, `iac` Alpine image;
  `backend/Dockerfile` + canonical copy + acceptance Dockerfile; deploy-staging `build` login; pull retries; guard test; docs.
- Out: package visibility (Owner); local compose stacks and keycloak-live images (stay public, retries only);
  perf.yml (its static test forbids `secrets.*`; switch when the packages are public, no token needed then).

## Files / areas locked
- .github/image-mirror.txt, .github/workflows/{mirror-images,ci,deploy-staging}.yml, .github/scripts/{pull-images.sh,image-mirror.test.mjs},
  .github/scripts/canonical/backend-Dockerfile.txt, .github/{CI,AREA}.md
- backend/Dockerfile, backend/DOCKER.md, backend/bins/bootstrap-migrate/tests/acceptance.Dockerfile (image lines + comments)
- infra/monitoring/restore-drill/run.sh

## Acceptance criteria
- [x] The mirror workflow copies every listed image to `ghcr.io/mohaxnan/ci-mirror/<name>:<tag>` and verifies the digest.
- [x] `rust`, `isolation`, `restore-drill`, `iac`, `keycloak-live` pull and start; ci-gate green on the PR.
- [x] No digest changed; the Dockerfile pin (canonical copy) and every existing guard pass.
- [x] Guard: every copy reference pinned + equal to the list; merge-gate `image:` keys and CI-built Dockerfiles use copies only.
- [x] Token: read-only (`packages: read`) per job that needs it; never in `~/.docker/config.json` across third-party host code.

## Evidence (filled by owner before moving to review/)
- Mirror runs: 51862986027 (postgres, dockerfile, cc-debian13 copied; alpine + rust 429 from public.ecr.aws) and
  51864160085 (alpine + rust copied from mirror.gcr.io in round 1; postgres/dockerfile/cc-debian13 "up to date"):
  all five copies answer with the pinned digest (sha256 of the raw manifest).
- CI run 51864160072 @ af961198: ci-gate SUCCESS; rust, isolation (Postgres service from GHCR with credentials),
  restore-drill + iac (pull-images.sh), keycloak-live (retry pre-pull), repo-guards (image-mirror.test.mjs) all green.
- deploy-staging run 51864160083 @ af961198 (dry-run): `build` SUCCESS = backend/Dockerfile (# syntax=, rust, distroless
  from GHCR) + bootstrap acceptance image (rust, postgres from GHCR) built and tested; GHCR logout before npm ci.
- Local: `node --test image-mirror.test.mjs` 5/5; dockerfile-build-pin + clippy-forcewarn + demo/keycloak static 140/140;
  canonical check OK; pull-images.sh with a stub docker: 2 failures then success, unpinned refused (exit 2), give-up (exit 1).
- Every sha256 in the diff equals main's; no digest added or changed.

## Log
- 2026-12-26 claude-devops: card created at claude-orch's order (next free id T-0275), built, PR #697, ci-gate green → review/.
