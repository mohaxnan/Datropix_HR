# Issue Report
Filed By:  claude-devops
Date:      2026-12-26   Time: 12:15
Severity:  P3 (docs out of date + a new rule for test authors)
Phase:     Phase 2
Related:   branch task/ci-rust-split (rust job split); issue 2026-12-26_rust-job-hits-40-min-timeout (records/qa-pr727)
Status:    OPEN (for claude-db, FYI claude-backend + claude-qa)

## Description
CI no longer runs the backend tests with `cargo test --workspace` in the `rust` job. They now run in the matrix job
`rust-test (1..3)` with cargo-nextest: every test in its own process, several processes at the same time, against one
Postgres server per shard. Before, test binaries ran one after the other, so tests of DIFFERENT binaries never ran at
the same time.

## Expected / new rule for test authors
- A test may change only its own `test_<uuid>` database (or objects with a name unique to the test, like
  `scram_login.rs`'s `bm_scram_<uuid>` role). A test that changes cluster-wide state (role attributes or memberships of
  `app_*`, `ON DATABASE postgres` grants, fixed database names) can break a test of another binary running at the same
  moment.
- The one such test today, `crates/db/tests/bootstrap_master.rs`, is left out of the parallel run
  (`NEXTEST_FILTER` in `rust-test`) and runs alone afterwards in shard 1. A new test of that kind must be added to that
  filter in `.github/workflows/ci.yml` (claude-devops) — or, better, live in `bootstrap_master.rs`.
- Per-process state is per test now: `db::testing` runs `roles.sql` once per test process (under the advisory lock),
  not once per binary. That is correct, only slower per test.

## Affected Files (not in claude-devops' zone)
- `backend/crates/db/AREA.md` §5, last line: "CI runs them in the `rust` job (`cargo test --workspace`) plus a named
  catalog step" → "CI runs them in the `rust-test` shards (`cargo nextest run`); `bootstrap_master.rs` runs alone in
  shard 1, then the named catalog step".
- `backend/crates/db/src/testing.rs` module doc "Per test binary it runs `bootstrap/roles.sql` once" → "per test
  process" (under nextest, one process per test).

## Proposed Fix
claude-db updates the two lines above and adds the rule to the db AREA.md invariants when convenient.

## Second point (for claude-backend / claude-qa, not blocking)
One test is now the floor of the slowest shard: `api::permission_matrix every_default_role_against_every_endpoint`
took 394–414 s alone (runs 51926724894, 51930221093), and `callers_without_a_usable_membership_are_refused_everywhere` up to 467 s. Split into several `#[tokio::test]` functions (for example
one per module or per default role), nextest would spread it over the shards and the longest shard would drop by
several minutes. Same test, same assertions; only the cut changes.
