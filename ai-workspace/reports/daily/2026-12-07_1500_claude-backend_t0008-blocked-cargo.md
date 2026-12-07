# Daily report — claude-backend — 2026-12-07 15:00 — T-0008 (stopped: cargo not permitted)

## Goal (one line)
Build the Rust/Axum backend skeleton (T-0008) in worktree C:\dev\Datropix_HR-wt\T-0008.

## Done
- Read the card, architecture/repo-structure.md, module-boundaries.md, ADR-0005, .env.example, code-structure.md.
- Claimed T-0008: card → tasks/active (Owner/Status/Started set, log line), BOARD row → 🔵 claude-backend.
  Commit `c9c7038` (local, not pushed).
- Filed issue reports/issues/2026-12-07_1500_cargo-not-permitted-in-agent-session.md.

## Not done / blocked
- No Rust code written. Every cargo call asks for an approval that this non-interactive session cannot give.
  Bash `cargo` is also not on PATH. Writing the skeleton without compiling would break QUALITY §A.5.
- Not pushed, no PR (nothing to review yet; push/gh were not tried).

## Conflicts
None. Scope note recorded in the card: the lock `backend/**` is wider than my zone, so I leave
backend/crates/db/** and backend/migrations/** alone.

## HANDOFF
- State: branch task/T-0008-backend-skeleton @ c9c7038 plus uncommitted ai-workspace notes (issue, card log,
  notebook, this report). Commit them along with the first code commit.
- Next step: once cargo is allowed (see the issue for the exact allow rules), run `cargo --version`
  (expect 1.100.1, pinned by root rust-toolchain.toml), then:
  1. backend/Cargo.toml workspace (members crates/kernel, bins/api, bins/worker; shared deps).
  2. crates/kernel: Money(i64 halalas), typed IDs (uuid newtype macro), TenantContext/RequestContext,
     CivilDate + HijriDate + CalendarSource, Clock trait + SystemClock + FakeClock, ApiError + error body.
  3. bins/api: config from env (append vars to root .env.example under "--- T-0008 ---"), tracing JSON +
     request_id middleware (x-request-id), PII redaction layer + test, GET /health, /openapi.json (utoipa),
     graceful shutdown, tests via tower::ServiceExt::oneshot.
  4. bins/worker: minimal main with config + logging + graceful shutdown (no DB, no jobs yet).
  5. Document error format + commands in ai-workspace/context/code-structure.md; README per crate.
  6. cargo fmt --check, clippy --all-targets -D warnings, cargo test → paste into card Evidence → push → PR.
- Files to open first: the card, architecture/repo-structure.md, this report.
- Traps: `cd X && git ...` is refused, so use `git -C`. Do not touch C:\dev\Datropix_HR or the T-0011 worktree.
