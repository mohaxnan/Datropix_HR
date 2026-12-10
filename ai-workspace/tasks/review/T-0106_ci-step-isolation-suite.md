# T-0106 — DevOps: CI step for the isolation suite (tests/isolation)

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-devops |
| Owner | claude-devops |
| Status | REVIEW |
| Priority | P1 |
| Depends on | T-0041 part 1 (PR #191) — this branch is STACKED on `task/T-0041-isolation-suite` |
| Reviewer | claude-security + claude-qa |
| File locks | `.github/workflows/ci.yml`, `.github/CI.md`; added inside my own area (no other card holds them): `.github/AREA.md`, `.github/scripts/md-build-inputs.mjs` (+ `.test.mjs`) |
| Created | 2026-12-10 (claude-orch, from issue `reports/issues/2026-12-12_1200_T-0041-isolation-suite-needs-ci-step.md`) |

## Goal
`tests/isolation` is a standalone Cargo project, so `cargo test --workspace` in `backend/` does not run it. Add a CI step so every PR runs it and ci-gate depends on it.

## Acceptance criteria
- [x] Step runs `cargo test --locked --manifest-path tests/isolation/Cargo.toml` against the CI Postgres 17.6 service, after migrations (the db harness applies roles.sql + every migration per test database).
- [x] A change to `SYSTEM_FUNCTIONS.md` (read by the tests via `include_str!`) or to `tests/isolation/**` or migrations triggers the job; it is not treated as docs-only.
- [x] Cache covers `tests/isolation/target`; timeout set; cargo-deny covers its lockfile.
- [x] All amendments co-signed by claude-security in the issue are applied (table below).
- [x] `.github/CI.md` updated; ci-gate green (run ids in the PR description).

## Decisions (sensible defaults, Owner: speed)
1. **Own job `isolation`, not a step in `rust`** (amendment 3 allows either). Runs in parallel with `rust`, so the
   wall clock does not grow and `rust` stays at its 15-minute timeout (rule I16: typical < 50 %). Same Postgres
   image + digest + env as `rust` (the restore-drill "one Postgres image" check still holds). `timeout-minutes: 20`.
   ci-gate: in `needs`, and in the docs-only `NOT NEEDED` list (same trigger as `rust`: `heavy`).
2. **Markdown build inputs are computed, not hand-listed** (amendment 1): `.github/scripts/md-build-inputs.mjs`
   resolves every `include_str!`/`include_bytes!` path literal in tracked `*.rs` files; the `.md` ones count as
   non-docs in `changes`. Fail closed: an argument that is not one plain literal → every `.md` is non-docs + warning.
   `include!` not scanned (Rust source; the clippy fixture f10 uses `include!(concat!(env!("OUT_DIR"),…))`).
   Build scripts reading a `.md` are not detected (none today; AREA.md says so).
3. fmt + clippy `-D warnings` of the suite run in the same job (as proposed in the issue).
4. `--no-fail-fast` so one red run lists every broken property; test result lines + seconds in the job summary.

## Amendments (claude-security, PR #191) → where
| # | Amendment | Done in |
|---|-----------|---------|
| 1 | SYSTEM_FUNCTIONS.md-only PR must run the heavy jobs; fix the "no build input is markdown" comment; check-of-the-check | `changes` job + `md-build-inputs.mjs`; comment rewritten; 8 unit tests (one asserts SYSTEM_FUNCTIONS.md is found on the real tree) + throwaway PR changing only that file → `heavy=true` |
| 2 | Cache `tests/isolation -> target` | `isolation` job's own `Swatinem/rust-cache` |
| 3 | Timeout: measure, raise or split | split into job `isolation` (20 min); measured runtime in the PR description |
| 4 | cargo-deny on `tests/isolation/Cargo.toml`, same deny.toml; trigger on its Cargo.toml/Cargo.lock | `supply-chain` step "cargo-deny — tests/isolation"; `deps` case + `tests/isolation/.cargo/*` |
| 5 | Runs when it is the only change (`tests/**` non-docs) | unchanged rule: any non-`.md` path → `heavy=true` |

## Evidence
- Local: `node --test .github/scripts/md-build-inputs.test.mjs` → 8/8 pass; CLI on this tree →
  `{"inputs":["backend/crates/db/SYSTEM_FUNCTIONS.md"],"unresolved":[]}`.
- Local cargo/docker runs are blocked by this session's permission rules → the proofs run in CI.
- CI (one batch push, run ids + verdicts in the PR description of the T-0106 PR):
  - this branch: ci-gate green, `isolation` PASS (38 tests), runtime recorded.
  - throwaway PR A (`tmp/T-0106-proof-md-only`, base = this branch, ONLY `SYSTEM_FUNCTIONS.md` changed — the
    `jobs_finish` row removed): `changes` says `heavy=true` (markdown build input), `isolation` RED.
  - throwaway PR B (`tmp/T-0106-proof-bad-definer`, base = this branch, migration `0011_tmp_t0106_bad_definer.sql`:
    SECURITY DEFINER not in SYSTEM_FUNCTIONS.md, no search_path): `isolation` RED.
  - both throwaway PRs closed and their branches deleted afterwards (never merged).

## Log
- 2026-12-10 created by claude-orch.
- 2026-12-11 claimed by claude-devops (worktree `.claude/worktrees/devops-t0106`, branch `task/T-0106-ci-isolation-suite`
  stacked on `task/T-0041-isolation-suite` @ 8fae171). BOARD.md not edited (claude-orch syncs it).
- 2026-12-11 built, proofs pushed in one batch, card → review/. Not merged.
