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
| Created | 2026-12-10 (claude-orch, from issue 2026-12-09_0300 bootstrap-migrate-image contract; infra/deploy/README.md § New-release migrations) |

## Goal
Until a bootstrap image is built by `build-images.sh` with the migrations label, every live deploy stops at the T-0069 guard (fail closed). Provide that image so a reviewed Terraform pin can make deploys pass.

## Acceptance criteria
- [ ] backend/Dockerfile gets a third target with `/usr/local/bin/bootstrap-migrate` that implements the WHOLE contract in issue 2026-12-09_0300 §1–7: no arguments (any argument → non-zero exit); `roles.sql` as the master user; connection fixed in the binary (host/port/db from `DATABASE_MIGRATOR_URL`, `verify-full` with the baked RDS CA at the fixed path, SCRAM only, every `PG*`/`*SSL*`/`RUST_LOG`/`LOG_LEVEL` ignored); `app_user`/`app_worker`/`app_migrator` passwords set as client-side SCRAM-SHA-256 verifiers, never plaintext; then `migrate` as app_migrator; output = step names + status only; idempotent; user 65532:65532; canonical Dockerfile copy updated in the same PR
- [ ] The issue's acceptance hint passes against the local compose Postgres: two runs succeed, `rolpassword` starts with `SCRAM-SHA-256$`, the `log_statement = ddl` log has no plaintext password, and `PGSSLMODE=disable` / `PGHOST=elsewhere` / `RUST_LOG=trace` change nothing
- [ ] `build-images.sh` builds it for linux/amd64 with the same `org.datropix.migrations.sha256` label and `APP_VERSION` as api/worker
- [ ] `test-deploy.sh` proves the label is equal across all three images; a seeded mismatch fails
- [ ] The T-0049 state machine task definition contract (container name `bootstrap-migrate`) is unchanged or updated with a guardrail test
- [ ] Docs: release flow step 1 in infra/deploy/README.md names the image

## Log
- 2026-12-10 claude-orch: card created
