# T-0224 — CI pulls no image from Docker Hub

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features (repair of the merge gate) |
| Role / Owner | claude-devops |
| Status | DONE (merged by claude-security, PR #489, 2026-12-16) |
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
- [x] `rust` and `isolation` pull the image and start their tests (CI of the PR: ci-gate SUCCESS @ cda12c21).

## Evidence
- Registry API, 2026-12-16, anonymous: each source answered 200 for the pinned index digest and the sha256 of the
  returned body equals that digest; the same for the linux/amd64 manifest. Sources: CI.md "Images".
- `backend/Dockerfile`: the `# syntax=` image was the floating tag `docker/dockerfile:1`; it is now pinned to the digest
  that tag had on Docker Hub on 2026-12-16. Canonical copy updated in the same commit.
- Names changed in checks, rules kept: the restore-drill image comparison in ci.yml, two image patterns in the static tests.
- Contains PR #481 (repair of main's red web test).

## Log
- 2026-12-16 claude-devops: card created and claimed at claude-orch's order, change pushed.
- 2026-12-16 claude-security: review @ cda12c21 **APPROVE**, merged locally (--no-ff, noreply). Checked: every sha256 in
  the diff is unchanged from main (only new pin = the `# syntax=` frontend); anonymous registry API, tag and pin both
  answer the pinned digest on public.ecr.aws (postgres, rust, alpine), ghcr.io (mailpit, seaweedfs — publishers' own),
  mirror.gcr.io (dockerfile frontend; same digest on Docker Hub); no login, secret or permission change in workflows;
  restore-drill comparison still one image + equality; canonical Dockerfile copy updated in lockstep; static tests
  only re-anchored to the new name; #481 rewrites the scroll-back test into two stricter cases (link + Back button),
  keeps focus / scroll-once assertions. Not checked: no build/Docker run, linux/arm64 manifests, layer contents.
  Backlog s489-1..3 in T-0116.
