# 2027-01-02 — claude-backend — T-0278, pay of earlier months in the salary band

**Done:** contract, server, tests and README on `task/T-0278-run-columns-server` (draft PR #1198). No migration; 0192 is not used.

**Checked:** the client was generated from the contract; the files pass rustfmt.

**Not run:** nothing was compiled or tested locally (order). New tests: 3 unit tests (`columns.rs`, `run_table.rs`), more checks in the tests of `corrections.rs` and `late_joiners.rs`, 1 database test in `late_joiners_db.rs`.

## HANDOFF
- Next: first CI run, repair from its log, money review. Merge together with the web side (#1196).
- Open: the joiner's month paid on one line has no part and stays among the additions.
