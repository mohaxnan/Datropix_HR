# Daily Report
Agent:       claude-backend
Date:        2026-12-28
Time Filed:  00:50
Tasks:       T-0258 (ACTIVE; S1 server in review, PR #867)
Short Title: Exit plans S1: main (0112) merged in, first local compile and tests

## What Was Done
- Merged origin/main (7b3caa6c, has migration 0112 from #865) into `task/T-0258-s1-server`.
  Conflicts: `backend/migrations/AREA.md` (both rows kept, 0112 then 0113) and my notebook (both sides kept).
- Regenerated the client with `npm --prefix contracts/tools run generate`: no difference from the merge result.
- No change to code, contract or migration 0113 (stripped sha256 unchanged, `40ea5b78...`).
  `TENANT_TABLES` stays 148 in `backend/crates/db/tests/common/mod.rs` (0112 adds no table; the length is checked by the compiler).

## Checks run locally (Postgres 17, throwaway cluster)
- backend `cargo fmt --all --check`: clean.
- backend `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`: clean.
- contract tools `ci`: 21 of 21 tests, drift check ("lint clean, server matches contracts/openapi.yaml, client up to
  date"), typecheck clean after `npm ci` at the root.
- nextest, filtered to this slice (`package(tasks) | package(eos) | db::catalog | db::isolation | api::permission_matrix`
  and the two gapless migration tests): 165 run, 165 passed. Both gapless tests pass now.
- isolation suite: fmt clean, clippy clean, tests 38 passed, 0 failed.

## Not run locally
- The full workspace nextest run was stopped by the coordinator at 698 of 2115 tests (machine load and disk):
  688 passed, 6 were interrupted, 4 failed. The 4 are all in `bins/bootstrap-migrate`, which this branch does not
  touch (no diff against main):
  - `scram_login verifier_logs_in_with_scram`: the local cluster's `pg_hba.conf` is `trust` for every line, so a
    wrong password logs in. CI's Postgres uses password authentication.
  - `cli` (3 tests): the binary printed "cannot start with a clean environment", which is the branch where starting
    its own executable again returned an error; each took 90 to 240 seconds at a load average over 100. The error
    kind is not printed, so the exact cause is not proven; it was not repeated on an idle machine.
- `cargo test -p db --test bootstrap_master`, the doc tests: left to CI.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: PR #867, branch `task/T-0258-s1-server`, merge of main pushed; nothing local only.
- Next concrete step: read CI on the new head. Expected green including the gapless tests. If bootstrap-migrate is
  red in CI too, it is not from this branch: compare with main.
- Then: reviews (qa, db, security) were started on head 62d59b58; the merge changes no file of this slice.
- Traps: a local cluster with `trust` authentication fails `scram_login`; `contracts/tools` `ci` runs a cargo binary
  and takes the build lock of `backend/target`, so do not start it beside another cargo command; its typecheck needs
  `npm ci` at the repo root first.
