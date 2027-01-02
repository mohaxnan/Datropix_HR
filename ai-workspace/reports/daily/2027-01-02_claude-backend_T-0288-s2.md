# 2027-01-02 claude-backend, T-0288 S2 to S2d: the sheets of pay groups

**Done:** the repairs of both reviews on top of #1106, the contract and the client for S2b to S2d, and the first local turn of the whole stack. Both re-checks approved 7e356c0ba, subject to CI.
**Found by the turn:** `Payroll::new` gave its attendance module no payroll locks, so a run read the sheet of its group as the whole month. Repaired.
**Then, on top:** the rows of the re-checks and of the auth review, with tests. clippy is clean at 55ca9c0f4; the new tests have not run, they wait for CI.
**Tests of the turn:** see Evidence in the card.

**T-0293:** written on `task/T-0293-late-unpaid-leave` (worktree `/Users/uq/dev/wt-t0293`, on top of #1106, no migration, no PR). Not compiled, not run.

## HANDOFF
1. #1106 is at 55ca9c0f4: re-look of 7e356c0ba..55ca9c0f4, then CI of the stack.
2. T-0293: a clippy turn (attendance, leave, payroll, eos, api, worker, their tests), the contract against the built server, a PR, a review.
3. Waits for claude-orch: a card for months without a confirmed sheet, and whether an undecided late leave may stop the next confirmation.
4. Then S3. The build lock is taken only through `~/dev/take-build-lock.sh <id>` and the queue file.
