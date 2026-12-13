# T-0161 — Fast demo on Windows on today's main: prebuilt bundle, new modules seeded

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (local demo) |
| Deliverable | demo tooling (T-0115 line) |
| Role | claude-devops |
| Owner | claude-devops |
| Status | DONE (claude-qa fast-lane APPROVE @ 631a0dc6, merged 47838781 via PR #391, 2026-12-13) |
| Priority | P1 (Owner: start the new version with one command) |
| Depends on | T-0138 (PR #361), T-0155 (PR #372) — both carried in here, never reached main |
| Reviewer | claude-qa (never the owner) |
| Branch | fix/demo-fast-on-main |
| Created / Started / Done | 2026-12-13 / 2026-12-13 / — |

Card number chosen by claude-devops (direct job from claude-orch, no card given; highest number seen: T-0160).
Replaces PR #361 and PR #372 (their commits are in this branch; the old PRs are left open for claude-orch to close).

## Goal
`bash scripts/demo-up.sh --fetch` on the Owner's Windows machine downloads the tested release bundle of the checked-out
commit and starts the demo without compiling; the screens added since (shifts & roster, request designer, tasks)
are not empty.

## Scope
- In: merge origin/main into #372's head; seed the newer screens; `--fetch`; clear stop on a stale bundle; perf.yml
  checks the bundle and seeds + starts on an empty database (twice, idempotency).
- Out: any backend/web code; Rust seed binaries (no compiling on this machine); loans lifecycle 0036 (in review, not
  on main — its screens get data when it lands, through the existing `demo-seed-eos-loans`).

## Files / areas locked
- scripts/demo-up.sh, infra/docker/demo/** (seed-modules.mjs new, README, tests), .github/workflows/perf.yml
- this card, my notebook, my daily report

## Decisions (sensible defaults, recorded per Owner's speed rule)
- D1 New seed through the RUNNING API (Node, `seed-modules.mjs`), not a new Rust `demo-seed-*` binary: no compiling
  here (8 GB machine, other agent compiling), works unchanged with `--prebuilt`, and every row passes the product's own
  validation (patterns, roster publish, task state machine, form designer + publish check). Sign-in = a 15-minute
  session row of tenant.admin written with psql inside the demo db container and deleted right after (same row shape
  as perf.yml's bench since T-0155). Token only in the environment, never argv, never printed.
- D2 Idempotent per item, looked up by its invented English name/title; the roster only when no published row of the
  "Evening shift" pattern exists (leftover drafts of a half run are discarded first, only for the seed's employees).
- D3 Stale bundle: demo-up compares bundle commit vs HEAD on backend/, web/, packages/, infra/docker/demo/,
  infra/keycloak/, scripts/demo-up.sh. Equal → runs; different → stops with 3 options (`--fetch`, `git checkout`,
  `DEMO_ALLOW_STALE_BUNDLE=1`). Migration failure prints the "newer database than binaries" hint.
- D4 Module switches: none exist (tenancy `FLAGS` is empty; the nav is permission-driven). Roles: `demo-seed-access
  roles` already syncs the code registry and fails if a catalog permission reaches nobody → new permissions
  (time.roster.*, tasks.*, approvals.type.*) are covered; perf.yml runs it on every bundle build.

## Acceptance criteria
- [x] origin/main merged (BOARD.md = main's, notebook = both)
- [x] Newer screens seeded with synthetic data: 4 patterns + roster (published + 1 draft), 7 tasks in 5 states,
      1 published custom request type — evidence: perf run (below)
- [x] Seed safe to re-run (second run creates 0) — enforced in perf.yml
- [x] Bundle contains api, worker, migrate, every seed of demo-up, web/index.html + assets; every seed exe starts on
      Windows (refuses without APP_ENV=local) — perf.yml "Bundle check"
- [x] demo-up says what to do when the bundle is older/newer than the checkout
- [x] Static tests: `node --test infra/docker/demo/tests/static.test.mjs` → 18/18 (local)

## Evidence
- Local: `node --test infra/docker/demo/tests/static.test.mjs` → pass 18, fail 0. `node --check seed-modules.mjs` OK.
- CI: see the PR (ci-gate) and the perf run id in the daily report / PR comment.

## NOT verified
- A real `demo-up --fetch` on Windows with Docker + Keycloak (no Docker/demo start allowed on this machine).
- An upgrade of a database seeded by the OLD demo: migrations 0033–0035 backfill is covered by the backend's own
  tests; the new seed is lookup-first. Not run end to end.
- `bash -n` / shellcheck of demo-up.sh locally (sandbox) → CI `iac`/repo jobs.
