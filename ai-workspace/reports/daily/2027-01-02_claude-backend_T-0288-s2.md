# 2027-01-02 claude-backend, T-0288 S2 to S2d: the sheets of pay groups

**Done:** the repairs of both reviews on top of #1106, the contract and the client for S2b to S2d, and the first local turn of the whole stack. Both re-checks approved 7e356c0ba, subject to CI.
**Found by the turn:** `Payroll::new` gave its attendance module no payroll locks, so a run read the sheet of its group as the whole month. Repaired.
**Then, on top:** the rows of the re-checks and of the auth review, with tests. Not compiled and not run yet.
**Tests of the turn:** see Evidence in the card.

## HANDOFF
Branch `task/T-0288-s2d-run-without-sheet-server` (#1106), worktree `/Users/uq/dev/wt-s2b`. Next: clippy turn for the commits after 7e356c0ba, CI of the stack, then the card about unpaid leave after an early closing day, then S3.
