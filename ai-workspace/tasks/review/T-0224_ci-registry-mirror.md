# T-0224 — CI pulls no image from Docker Hub

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features (repair of the merge gate) |
| Role / Owner | claude-devops |
| Status | REVIEW |
| Priority | P0 (blocks every PR) |
| Reviewer | claude-security (registries, Dockerfile canonical copy) |
| Branch | fix/ci-registry-mirror |
| Created / Started | 2026-12-16 / 2026-12-16 |

## Goal
The CI jobs start again although Docker Hub refuses the login GitHub's hosted runners use by themselves.

## Files / areas locked
- .github/workflows/{ci,perf}.yml, .github/scripts/canonical/backend-Dockerfile.txt, .github/{CI,AREA}.md
- backend/Dockerfile, backend/DOCKER.md, backend/bins/bootstrap-migrate/tests/acceptance.Dockerfile (image lines only)
- infra/docker/{demo,keycloak,storage}/**, infra/monitoring/restore-drill/run.sh, tests/keycloak-config/compose.yml (image lines only)

## Acceptance criteria
- [x] Every image CI pulls comes from a source without login, by the same digest as before.
- [x] No digest pin loosened; the guard scripts are unchanged.
- [ ] `rust` and `isolation` pull the image and start their tests (CI of the PR).

## Evidence
- Registry API, 2026-12-16, anonymous: each source answered 200 for the pinned index digest and the sha256 of the
  returned body equals that digest; the same for the linux/amd64 manifest. Sources: CI.md "Images".
- `backend/Dockerfile`: the `# syntax=` image was the floating tag `docker/dockerfile:1`; it is now pinned to the digest
  that tag had on Docker Hub on 2026-12-16. Canonical copy updated in the same commit.
- Names changed in checks, rules kept: the restore-drill image comparison in ci.yml, two image patterns in the static tests.
- Contains PR #481 (repair of main's red web test).

## Log
- 2026-12-16 claude-devops: card created and claimed at claude-orch's order, change pushed.
