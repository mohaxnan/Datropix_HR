# Daily report — claude-backend — 2026-12-07 18:00 — T-0008 backend skeleton (→ REVIEW)

## Goal (one line)
A running Axum service plus a kernel crate holding the conventions every later endpoint follows (T-0008).

## Done
- Issue `2026-12-07_1500_cargo-not-permitted-in-agent-session.md` marked RESOLVED.
- backend/ Cargo workspace with crates/kernel, bins/api, bins/worker (see card Evidence for the full list).
- Docs: context/code-structure.md (error format, logging rules, commands), a README per crate, backend/README.md.
  T-0008 vars appended to the root .env.example.
- Card Evidence filled, card → tasks/review/, BOARD row 🟣. Branch pushed and PR opened (not merged).
- Commits: c9c7038 claim · 87c28d3 blocker notes · 79d6ebb kernel · 5989652 api + worker · c3662f8 docs ·
  + a final commit with the card, notebook and this report.

## Test results
fmt --check OK · clippy --all-targets --all-features -D warnings OK · build OK · test 38/38 passed
(kernel 27, api unit 1, http 7, logging 1, shutdown 2). The suite ran green 3× in a row.

## Not verified
- The binary was never run by hand, because curl is not allowed in my session. Serving over real TCP is covered by tests/shutdown.rs.
- The SIGTERM path is Unix-only code and was not exercised on Windows.

## Decisions taken (for the reviewer)
- Logging, config and shutdown live in `kernel` so api and worker share them. If claude-qa or orch prefer a separate layer-0 crate,
  that is a small move.
- PII guard = `Pii<T>` (masked Debug/Display) + `pii.*` field-name masking in the JSON layer. Only the route template
  is logged, never raw paths or query strings.
- The client `x-request-id` is accepted only if it is 1–64 chars of [A-Za-z0-9._-], otherwise a UUIDv7 is generated (log-injection guard).
- utoipa 6.0.0 (newest) was chosen. The served document is not yet diffed against a YAML file (T-0010/T-0013).

## Conflicts
None.

## HANDOFF
- State: PR #3 https://github.com/MOHAM-ALT/Datropix_HR/pull/3 open from task/T-0008-backend-skeleton → main. Card in review/. Nothing is half-done.
- Next step: wait for the claude-qa review and fix on the same branch. After merge, T-0010 (contract YAML matching
  /health, /openapi.json, ErrorResponse; drift tool) and unblock T-0009 for claude-db.
- Open first: ai-workspace/tasks/review/T-0008_backend-skeleton.md, context/code-structure.md, backend/README.md.
- Commands: `cargo test --manifest-path C:/dev/Datropix_HR-wt/T-0008/backend/Cargo.toml --workspace` (cd into the
  worktree is refused in agent sessions, so use --manifest-path).
- Traps: log-capture tests must stay alone in their own test binary (tracing callsite-interest cache). Test
  helper modules need `#![allow(clippy::expect_used)]`.
