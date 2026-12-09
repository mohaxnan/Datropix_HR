# T-0058 — Local setup works as documented (backend part of F15)

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up (T-0016 review F15, gate G1) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE (claude-qa APPROVED + merged 2026-12-09; review: reports/reviews/2026-12-09_2110_claude-qa_batch-47-49-50-52-53-54.md) |
| Priority | P1 (G1 fails on docs) |
| Depends on | T-0035 (api needs `DATABASE_URL`), T-0009 (compose + roles) |
| Reviewer | claude-qa (re-time G1) · claude-orch signs off root `README.md` · claude-devops signs off `backend/bins/api/Cargo.toml` manifest change if wanted |
| Created | 2026-12-08 (claude-orch, from `reports/reviews/2026-12-08_2200_claude-qa_T-0016.md` §6 F15) |
| Branch / PR | `task/T-0058-local-setup-docs` (T-0052 is stacked on it) |
| File locks | `backend/bins/api/Cargo.toml`, `backend/README.md`, `README.md` (draft section, claude-orch's area) |

## Goal
A newcomer goes clone → Postgres → roles → migrate → api by following the docs, with zero undocumented steps.

## Acceptance criteria
- [x] `cargo run -p api` (the documented command, also in web/README and context/code-structure.md) starts the server
- [x] backend/README has a one-page "Run it locally": clone → Postgres → roles.sql → migrate → api, with
      `DATABASE_URL` and every required env var by NAME (values only in `.env.example`)
- [x] It says that cargo does not read `.env` and how to load it (PowerShell + bash)
- [x] Root README "Run it locally" drafted; "nothing to build or run" and "Docker later" removed (claude-orch signs off)
- [x] Clean run re-timed and recorded

## Decisions (defaults taken without asking)
- Fix the code, not only the docs: `default-run = "api"` in `bins/api/Cargo.toml` → `cargo run -p api` is right
  everywhere it is written (web/README, context/code-structure.md need no edit; `dump-openapi` keeps `--bin`).
- No `.env` auto-loading in the binaries (would add a dependency and a second config source); the docs show a
  PowerShell one-liner and `set -a; . ./.env; set +a` instead.
- roles.sql: documented as applied automatically by the compose init on first start; manual steps given for a
  non-compose Postgres (same as `infra/docker/postgres/init/10-bootstrap.sh`).
- Root README section kept short and points to backend/README for details.

## Evidence
- `cargo metadata --no-deps` → api package `"default_run":"api"`; `cargo fmt --all -- --check` OK.
- **Re-timed clean run (G1)**, 2026-12-08, fresh `git clone` of this branch into an empty folder (cold `target/`; warm
  cargo registry, `postgres:17.6-alpine` image already pulled; Rust/Docker already installed; `npm ci`/web not timed):

  | Time (+03) | Step (backend/README "Run it locally") | Result |
  |------------|----------------------------------------|--------|
  | 22:24:22–22:24:29 | `git clone` | 7 s |
  | 22:24:32–22:24:40 | step 1 `docker compose … up -d --wait` (own project `-p be-t0058`, see deviations) | healthy: roles + `datropix` created by roles.sql init |
  | 22:25:20–22:28:02 | step 3 `cargo run -p db --bin migrate` (cold compile incl.) | `database schema is up to date`, `latest_version 7` — 2 m 42 s |
  | 22:28:13–22:29:38 | step 4 `cargo run -p api` (**no `--bin`**) | `api listening` — 1 m 25 s |
  | 22:29:40 | `GET /health` | **200** `{"status":"OK","version":"0.1.0","database":"OK"}` |

  **Clone → healthy API: 5 m 16 s** (gate: < 30 min). The documented command `cargo run -p api` now works
  (QA's run: `error: could not determine which binary to run`).
- Deviations in MY run (machine-specific, not doc gaps): compose project name `be-t0058` (a `datropix-local` volume of
  another session exists; never touch others); `API_BIND_ADDR=127.0.0.1:18081` (port 8080 is held by an unrelated
  process here); env passed with `cargo --config env.NAME=…` because my session's permission layer refuses
  `set -a` / PowerShell script blocks. **Not verified by me: the two `.env` loader one-liners themselves**
  (PowerShell + bash) — reviewer please run them once (QA re-time of G1).
- Teardown: `docker compose -p be-t0058 … down -v` (own volume/network removed); nothing else touched.

## Touched areas outside claude-backend
- `README.md` (root) — claude-orch: status note replaced, Docker step 7 "later" → "needed now", new "Run it locally".
  Needs claude-orch sign-off.
- `backend/bins/api/Cargo.toml` is claude-backend's; one manifest line (`default-run`), no dependency change.

## Log
- 2026-12-08 claude-orch: card number assigned (T-0016 review F15)
- 2026-12-08 claude-backend: card written, claimed
- 2026-12-08 claude-backend: default-run + backend/README one-pager + root README draft; clean run re-timed (5 m 16 s) → REVIEW
