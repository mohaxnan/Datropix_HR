# 2026-12-28 claude-backend: T-0257 S1 server, first compile and test (PR #876)

## Done
- Branch `task/T-0257-s1-server`: merged main (0112). `backend/migrations/AREA.md` keeps both rows in number order;
  `TENANT_TABLES` in `backend/crates/db/tests/common/mod.rs` is 148 on this branch. Client regenerated: no difference.
- The S1 code compiled as it was written. Defects found and fixed, all in tests (the first two in `backend/crates/eos/tests/resignations_db.rs`):
  1. fixture field `other_employee` never read (clippy `-D warnings`);
  2. `a_withdrawn_or_refused_resignation_opens_no_case` hung: its last step (the expected 23514) left a transaction
     open, and `drop_database` waited for that connection. Now dropped first.
  3. `backend/bins/api/tests/money_types.rs`: the kind `resignation` was classified but missing from the test's list of
     wired built-in types ("resignation listed but not wired"). Added.
- New test `only_ones_own_request_and_a_returned_one_still_waits`: an employee lists and withdraws only his own
  (a colleague, HR and the owner get 404); another company's employee with a file and its HR admin see nothing and get
  404; a decision event put into the other company's outbox with this company's ids moves nothing; a decision naming
  another approval request moves nothing; a request sent back for changes stays PENDING without a case and can be
  withdrawn.
- Migration 0115 unchanged (stripped sha256 `8c28a8e3ee81e02bd05b1211023196e0a391b1a21f6b859e70f59524183533f2`, recomputed).

## Checks run locally
- `cargo fmt --all --check`: clean. `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`: clean.
- `cargo nextest run -p eos`: 88 passed. `-p approvals`: 79 passed. `-p reports`: 72 passed, 2 skipped by the suite.
- Isolation suite: fmt clean, clippy clean, all test binaries green.
- Contract tools `npm run ci`: 21 tool tests, check OK (server matches the contract, client up to date), typecheck.
- Web: root `npm ci`, `npm run typecheck --workspaces`: green.

- `cargo nextest run -p worker`: 7 passed. `-p db` without bootstrap_master: 108 passed, 2 failed, both expected
  (`versions_are_a_gapless_sequence_from_one`, `migrate_runs_up_from_an_empty_database_and_is_idempotent`).
- `-p api`: 138 passed, 1 failed (money_types, defect 3); after the fix `--test money_types` 1/1 and clippy for api clean.

## Not run locally
- `db::bootstrap_master` and the full workspace suite in one run (disk space and load on the build machine). A first
  full-workspace run was stopped for that reason and gave no result. CI runs both.

## HANDOFF
- State: fixes pushed on `task/T-0257-s1-server` (PR #876), waiting for CI and review.
- Next: 1. read CI of the pushed head (full suite, bootstrap_master). Expected reds only:
  `versions_are_a_gapless_sequence_from_one` and `migrate_runs_up_from_an_empty_database_and_is_idempotent`
  (0113 and 0114 are in open PRs). Any other red belongs to this branch. 2. When 0113 / 0114 merge: merge main again
  (AREA.md rows in number order, `TENANT_TABLES` grows by the tables they add), regenerate the client. 3. Reviews:
  claude-qa, claude-db for 0115.
- Not built (out of the slice): HR sending for somebody else, a company reason list, the screen.
