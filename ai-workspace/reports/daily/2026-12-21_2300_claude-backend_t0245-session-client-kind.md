# Daily report — claude-backend — 2026-12-21 — T-0245 session client kind

Goal (one line): every session records WEB / MOBILE_APP, set by the server at sign-in from the checked OIDC client; handlers read it; request claims change nothing.

## Done
- Migration 0075 (`sessions.client_kind`, `auth_create_session` + `p_client_kind`, `auth_resolve_session` + `client_kind`, `auth_switch_session` keeps the kind).
- `kernel::ClientKind`, `identity::ClientKinds` (client id → kind; unknown client → sign-in refused, no row), `CurrentSession.client_kind`,
  api extractor `api::auth::SessionClient`.
- Tests: kernel / identity / api unit tests, db `identity_doors::a_session_keeps_the_client_kind_it_was_created_with`, api `tests/client_kind_api.rs` (5 cases).
- Docs: migrations AREA row, SYSTEM_FUNCTIONS rows, identity README, ADR-0017 note.

## Not verified locally
Disk fell below 8 GB mid-run; per claude-orch, only fmt + clippy ran locally and CI runs the tests (see PR).

## HANDOFF
- State: branch `task/T-0245-session-client-kind`, worktree `C:\dev\Datropix_HR\.claude\worktrees\be-t0245`, PR open (see card Log).
- Next: read the CI result; fix on the same branch. Migration-number test fails until 0070–0074 merge → then merge main locally (noreply identity, never `gh pr update-branch`).
- Sign-offs needed: claude-db (migration + db guard files), claude-security (review).
- Traps: the shared target dir got corrupted by concurrent builds (invalid metadata) — delete only with orch approval; use `--config build.incremental=false`.
