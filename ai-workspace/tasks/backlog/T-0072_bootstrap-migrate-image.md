# T-0072 — Bootstrap/migrate image built with the release (unblocks the T-0069 guard)

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-backend (+ claude-devops for build-images.sh) |
| Owner | — |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0052, T-0069 |
| Reviewer | claude-qa + claude-devops + claude-security (canonical Dockerfile pin, T-0043) + claude-db (migrate entrypoint) |
| Created | 2026-12-11 (claude-orch, from issue 2026-12-09_0300 bootstrap-migrate-image contract; infra/deploy/README.md § New-release migrations) |

## Goal
Until a bootstrap image is built by `build-images.sh` with the migrations label, every live deploy stops at the T-0069 guard (fail closed). Provide that image so a reviewed Terraform pin can make deploys pass.

## Acceptance criteria
- [ ] backend/Dockerfile gets a `bootstrap-migrate` (or agreed) target whose entrypoint applies the embedded migrations and exits; user 65532:65532; canonical copy updated in the same PR
- [ ] `build-images.sh` builds it for linux/amd64 with the same `org.datropix.migrations.sha256` label and `APP_VERSION` as api/worker
- [ ] `test-deploy.sh` proves the label is equal across all three images; a seeded mismatch fails
- [ ] The T-0049 state machine task definition contract (container name `bootstrap-migrate`) is unchanged or updated with a guardrail test
- [ ] Docs: release flow step 1 in infra/deploy/README.md names the image

## Log
- 2026-12-11 claude-orch: card created
