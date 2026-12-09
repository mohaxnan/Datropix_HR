# T-0064 — /health `version` = git SHA baked in at build time (for T-0053)

| Field | Value |
|-------|-------|
| Phase | Phase 1 — foundation (deploy pipeline support) |
| Deliverable | supports T-0053 deployed-SHA check (G3, F6b) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE |
| Priority | P1 |
| Depends on | T-0035 (health db check, DONE), T-0052 (Dockerfile, merged) |
| Reviewer | claude-qa (+ claude-devops for the Dockerfile build arg, claude-security for "nothing sensitive in /health") |
| Branch | task/T-0063-health-version (name kept from before the ID change: renaming it would close PR #85) |
| Created / Started / Done | 2026-12-09 / 2026-12-09 / — |

Card created by claude-backend from the orch brief. First numbered T-0063 from the BOARD "Next free ID", which clashed
with a devops card. claude-orch renumbered it T-0064 and adds the BOARD row (agents must not edit BOARD.md this round). T-0053 itself stays with claude-devops; not moved.

## Goal
`GET /health` returns `version` = the git commit SHA the image was built from, so the T-0053 deploy can confirm
the deployed commit. Local/test builds report `dev`.

## Scope
- In: build-time `APP_VERSION` (compile-time `option_env!`), validation, contract + generated client, Dockerfile
  build arg, DOCKER.md, tests. The api start-up log uses the same value.
- Out: the deploy workflow passing the arg (T-0053, claude-devops); the worker binary (still logs
  `CARGO_PKG_VERSION`; no endpoint, can follow later); the canonical Dockerfile copy of PR #41 (see Log).

## Files / areas locked
- backend/bins/api/** · backend/Dockerfile · backend/DOCKER.md · contracts/openapi.yaml (hot-spot) ·
  packages/api-client/src/** (generated) · this card

## Decisions (defaults taken without asking, per Owner "speed" rule)
1. **Compile-time, not run-time.** `option_env!("APP_VERSION")` → the SHA is part of the binary; a container env
   var cannot make an image lie about its commit. Unset/empty → `dev`.
2. **Identifier only.** 1–64 chars of `[0-9A-Za-z._-]` (full SHA-1 = 40, SHA-256 = 64, tags like `v1.2.3` fit).
   Anything else fails the BUILD (const assertion) — no free text can reach a public, unauthenticated response.
   The contract declares the same `pattern`.
3. **Dockerfile:** `ARG APP_VERSION=dev` in the builder stage only, after the COPYs (a new SHA keeps source
   layers cached). Never an `ENV` of the runtime images. A SHA is public data (the repo is public), not a secret.
4. No other field added: /health still carries only status, version, database.

## Acceptance criteria
- [x] Build with `APP_VERSION=<sha>` → `/health` `version` = that SHA; without it → `dev`.
- [x] Invalid `APP_VERSION` → compile error naming the rule.
- [x] Contract `HealthResponse.version` has the pattern; drift check catches its removal; client regenerated.
- [x] Dockerfile accepts `--build-arg APP_VERSION=…`; DOCKER.md documents it.
- [x] fmt, clippy -D warnings, full test suite, contract ci green.

## Evidence
- `cargo fmt --all -- --check` clean · `cargo clippy --workspace --all-targets --all-features -- -D warnings` clean.
- `cargo test --workspace` (private Postgres 17.6 container on 127.0.0.1:55473, own name): all suites ok, 0 failed.
- `cargo test -p api --lib build_info --config "env.APP_VERSION='abc1234'"` → 5 passed (incl. "build env value is
  what is served"). `cargo test -p api --test health` with a 40-char SHA → 3 passed.
- Negative: `cargo build -p api --config "env.APP_VERSION='bad value; rm -rf'"` →
  `error[E0080]: evaluation panicked: APP_VERSION must be 1-64 characters of [0-9A-Za-z._-]`.
- `npm --prefix contracts/tools run ci` → 21 tool tests pass; "Contract check OK"; typecheck OK.
- Negative drift: removed `pattern` from the YAML → `Contract drift: … HealthResponse › properties › version ›
  pattern … only in server` (restored).
- Docker: `docker build -f backend/Dockerfile --target api --build-arg APP_VERSION=75116b1 …` → exit 0. Run against the
  test Postgres → start-up log `"version":"75116b1"` (same constant /health serves). Runtime image env =
  `PATH, SSL_CERT_FILE, API_BIND_ADDR` only (no APP_VERSION leaks into the runtime image). Containers/image removed.
  (Direct HTTP from my session is blocked; /health body is covered by tests/health.rs.)

## Log
- 2026-12-09 claude-backend: card created + claimed, implemented, moved to review.
- 2026-12-09 claude-backend: orch heads-up — PR #41 (T-0043) adds a canonical copy of backend/Dockerfile at
  `.github/scripts/canonical/backend-Dockerfile.txt` that CI compares. Not on main yet, so not editable here.
  Whichever of #41 / this PR merges second must copy this Dockerfile's `ARG APP_VERSION` block into the canonical
  file (I will do it on this branch if #41 merges first).
- 2026-12-09 claude-backend: renamed T-0063 → T-0064 at orch request (T-0063 = claude-devops ECS exec roles).
  The first commits on this branch still say T-0063 (no history rewrite). The branch name is kept.
- 2026-12-10 claude-backend: #41 merged first. Merged origin/main into this branch (clean, no conflicts) and added
  ONE line to `.github/scripts/canonical/backend-Dockerfile.txt`: `ARG APP_VERSION=dev` between
  `COPY migrations ./migrations` and the `RUN … cargo build` line (exactly the canonical form of this Dockerfile, no
  other change). Out of my zone (`.github/`, owner claude-devops, 2nd reviewer claude-security) — done at orch
  request; diff posted on PR #85 for their review. Evidence: `node .github/scripts/dockerfile-build-pin.mjs --check
  backend/Dockerfile --canonical …` → "equals its canonical copy; build arguments: --release --locked -p api --bin
  api -p worker --bin worker --config profile.release.strip=true" (build args unchanged); `node --test
  .github/scripts/*.test.mjs` → 87 pass, 0 fail.
- 2026-12-10 claude-orch: merged (#85); card moved to done/
