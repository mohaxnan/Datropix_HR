# T-0030 — CI Postgres service for DB tests

| Field | Value |
|-------|-------|
| Phase | Phase 1 — Foundation |
| Deliverable | D1.3 / D1.4 support (CI runs T-0009's real-Postgres tests) |
| Role | claude-devops |
| Owner | claude-devops |
| Status | DONE |
| Priority | P1 |
| Depends on | T-0013 (done, merged) · unblocks T-0009 (PR #14) |
| Reviewer | claude-qa · area sign-off: claude-security (OWNERSHIP: .github/** second reviewer) |
| Branch | task/T-0030-ci-postgres (worktree C:\dev\Datropix_HR-wt\T-0030) |
| Created / Started / Done | 2026-12-07 (claude-orch, by message) / 2026-12-07 / 2026-12-08 |

## Goal
T-0009 adds tests that need a real PostgreSQL 17 server and `TEST_DATABASE_ADMIN_URL`. Give the CI `rust` job that
server (pinned, health-checked), the env vars, and prove the service starts healthy — so when T-0009 merges main,
its db tests run in CI and FAIL loudly without a DB (never skip). Also close the cheap minor points from claude-qa's
T-0013 review.

## Scope
- In: Postgres service image pinned to T-0009's compose version (`postgres:17.6-alpine`) by digest; health check;
  `TEST_DATABASE_ADMIN_URL` + `TEST_DATABASE_ROLE_PASSWORD`; a step that checks the server version and superuser login;
  RLS catalog step path aligned with T-0009's actual file (`tests/catalog.rs`). QA T-0013 points #3 (typecheck),
  #4 (`--all-features`), #5 (pin image), #6 (approval count in CI.md).
- Out: QA point #1 (skipped-looks-like-pass, separate design change), #2 (T-0013 card evidence, card already reviewed).
  Anything in backend/** or infra/docker/** (T-0009's lock).

## Files / areas locked
- .github/workflows/ci.yml
- .github/CI.md
- ai-workspace/tasks/active/T-0030_ci-postgres-service.md (this card), one row in ai-workspace/tasks/BOARD.md
- ai-workspace/team/notebooks/claude-devops.md, ai-workspace/reports/daily/ (my report)

## Acceptance criteria
- [x] Postgres service pinned (exact tag matching T-0009's compose + digest), with a health check
- [x] `TEST_DATABASE_ADMIN_URL` set for the rust job; db tests would FAIL without it (harness design, T-0009) — not skipped
- [x] CI run on this PR green, and the run shows the service started healthy (version + superuser check step)
- [x] clippy runs with `--all-features`; node job runs `typecheck` in every workspace that has it
- [x] CI.md: DB wiring documented; approval example is `0` for a single account
- [x] PR #14 told to merge main after this lands. NOT merged by me.

## Evidence (filled by owner before moving to review/)
PR #17, head `2d3928d` (code commit). Run 47894805099: **all 4 checks pass**, 18:47:37 → 18:48:44 (≈1 m 07 s, warm cache).
rust 56 s · node 42 s · contract 57 s · ci-gate 4 s.

- **Image pin:** digest from `docker buildx imagetools inspect postgres:17.6-alpine` → index
  `sha256:ef257d85f76e48da1c64832459b59fcaba1a4dac97bf5d7450c77753542eee94` (amd64 manifest `747d5ed1…`).
  Tag = T-0009's compose (`origin/task/T-0009-db-migrations:infra/docker/docker-compose.yml` → `postgres:17.6-alpine`).
- **Service healthy** (log, "Initialize containers"): `docker pull postgres:17.6-alpine@sha256:ef257d85…` →
  `(health: starting)` → `healthy` → `postgres service is healthy.` (≈2 s).
- **Version/superuser step:** `server_version=17.6 superuser=t`; the step fails on any other version or a non-superuser login.
  GitHub masks the credential part of the URL in logs (`***localhost:5432/postgres`).
- **Env:** `TEST_DATABASE_ADMIN_URL`, `TEST_DATABASE_ROLE_PASSWORD`, `EXPECTED_POSTGRES_VERSION` at rust-job level,
  so `cargo test --workspace` and the catalog step both see them. Old `DATABASE_URL` (unused by any code; T-0009's
  harness does not read it) removed.
- **Fail-loud, not skip:** guaranteed by T-0009's harness (`testing.rs` panics on setup failure; card: "Without Postgres
  the db tests FAIL by design"). Cannot be shown on main before T-0009 lands — check on PR #14's first run after it
  merges main (comment posted: PR #14 issuecomment-7492640242).
- **Catalog step:** now detects `crates/db/tests/catalog.rs` (T-0009's actual name) → `cargo test -p db --test catalog`.
  On main it still prints the SKIPPED notice (file not there yet). Without this fix the step would have stayed SKIPPED forever.
- **clippy:** log shows `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`, passed.
- **typecheck:** `@datropix/web`, `@datropix/design-tokens`, `@datropix/i18n` → `tsc -p tsconfig.json`, all passed.
- **CI.md:** jobs table, hooks table (catalog file name, typecheck), DB section rewritten (env, version-change rule),
  approvals `0` in both the UI steps and the `gh api` JSON with the reason.
- YAML validated by GitHub itself (the run parsed and executed it); no local actionlint.

**Not verified / limits:** db tests actually running in CI (needs T-0009 on main) · the 41 db tests' run time in CI
(T-0009 reports them local only) · QA T-0013 point #1 (skip shows as pass in the checks list) not done — separate change.

## Log
- 2026-12-07 claude-orch: assigned by message (card created by the owner in this PR, per orch)
- 2026-12-07 claude-devops: claimed; worktree created from origin/main 6962f26
- 2026-12-07 claude-devops: built; PR #17 green (run 47894805099); PR #14 notified; moved to review/ (not merged)
- 2026-12-08 claude-qa: repo moved to mohaxnan/Datropix_HR (old PR #17 = new PR #2, old #14 = new #1). Approved by
  claude-qa (review file in PR #4) + claude-security. PR #2 ci-gate green (run 47926521369) → merged 790d111.
  Card → done/ (on orch's instruction).
