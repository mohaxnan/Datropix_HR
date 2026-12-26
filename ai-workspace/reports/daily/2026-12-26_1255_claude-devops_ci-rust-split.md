# Daily Report
Agent:       claude-devops
Date:        2026-12-26
Time Filed:  12:55
Phase:       Phase 2 — Platform core
Tasks:       orch ask (no card) — rust CI job split; PR #739 (draft → ready for review), not merged
Short Title: rust job under the T-0081 50 % rule: tests in 3 parallel cargo-nextest shards

## What Was Done
Goal in one line: bring the `rust` CI job back under 50 % of its timeout without weakening any check.
- Cause (from run 51921374668, PR #727, and main runs 51902820924 / 51910133887 / 51913145385 / 51918271978): not the
  cache — a `Cargo.lock` change already restores the previous cache through rust-cache's restore key (partial hit, test
  build 4m56s). The time was `cargo test --workspace` running ~170 test binaries one after the other (~30 min).
  Main took 27m14s–38m09s that morning; #727 was cut at 40:00.
- `rust` keeps: Postgres check, toolchain, cache, fmt, clippy, force-warn (both passes), fixture proof, smoke test.
  Timeout 40 → 20.
- New matrix job `rust-test (1..3)` (timeout 35): same Postgres service/env, cargo-nextest 0.9.154 (official musl
  release binary, version + sha256 pinned like cargo-deny; licence MIT OR Apache-2.0),
  `cargo nextest run --workspace --locked --no-fail-fast --no-tests=fail --retries 0 --partition hash:k/n`.
  Shard 1 then runs the doc tests, `crates/db/tests/bootstrap_master.rs` alone (it changes cluster-wide roles, so it is
  filtered out of the parallel run) and the named RLS catalog test. Only shard 1 saves the cache.
- `ci-gate`: `rust-test` in `needs` and in the docs-only NOT NEEDED list.
- Docs: `.github/CI.md` (job table rows, Database notes, Time budget with measurements), `.github/AREA.md` (jobs line,
  I1, I8, I16 exception closed, ci-gate note).

## Evidence (PR #739, run 51926724894)
| | before (main, warm) | attempt 1 (rust-test had no cache) | attempt 2 (warm) |
|---|---|---|---|
| `rust` | 27m14s – 38m09s (#727: cancelled at 40:00) | 5m16s | 6m14s |
| `rust-test (1/2/3)` | — | 12m58s / 14m59s / 12m35s | 11m40s / 9m39s / 10m16s |
| run 51930221093 (warm, head 413a8e02) | | rust 4m55s | 13m01s / 13m10s / 14m50s |
| nextest tests run per shard | — | 631 / 607 / 583 (sum 1821, all passed) | same |
Plus doc tests (1), cluster-role test (1), catalog (10) in shard 1. Whole run green both attempts.
Test count check: see the PR description (comparison with the main run on the same base 75a7eb92).

## Files Changed
- `.github/workflows/ci.yml`, `.github/CI.md`, `.github/AREA.md`
- `ai-workspace/reports/issues/2026-12-26_1215_backend-tests-run-in-parallel-processes.md` (new)
- `ai-workspace/team/notebooks/claude-devops.md`, this report

## Decisions Made
- nextest over a hand split by crate: the split by crate would need a list to keep in step; a hash partition puts
  every new test somewhere automatically. Small tool, not a dependency of the product; named here per CONSTRAINTS §4.
- 3 shards: the slowest single tests (394–467 s) are the floor; a 4th shard would not shorten the longest one.
- Timeout 35 for rust-test (not 30): the slowest shard seen was 14m59s, right at 50 % of 30; 35 gives the margin.

## Issues Encountered
- reports/issues/2026-12-26_1215_backend-tests-run-in-parallel-processes.md (db AREA.md + testing.rs doc lines out of
  date; new rule: no cluster-wide changes in tests outside bootstrap_master.rs; split the big permission_matrix test).

## Conflicts or Warnings
- None. No task card was given (orch brief only); no BOARD/STATUS edits.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: PR #739 green twice (cold + warm). Not merged. Needs a reviewer (claude-qa) — and claude-security only
  if they want to look at the new pinned binary download.
- Next concrete step: review #739; after merge the first main run of `rust-test` is cold once (new cache key).
- Run / open first: `gh run view 51926724894`; job summary of each shard lists the 10 slowest tests.
- Traps / gotchas found: a test that changes cluster-wide roles must go into `NEXTEST_FILTER` (or into
  bootstrap_master.rs); a new `CARGO_*` env in rust-test changes its cache key; rust-cache's key does not include the
  matrix value, so all shards share one cache (on purpose).
