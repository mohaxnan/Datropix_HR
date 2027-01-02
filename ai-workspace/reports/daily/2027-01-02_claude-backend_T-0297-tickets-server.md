# 2027-01-02, claude-backend, T-0297 flight tickets (server)

## Done
- Contract, migration 0175 (signed), server code, tests, seeds, permission matrix rows, README. Draft PR #1151 on the second server batch.
- Clippy is clean for the backend workspace and the isolation crate.

## Not done
- No Rust test has run. The tests run in CI.
- The pages (claude-web).

## Found
- The contract check is red on the base branch: `SettlementDifferenceLine.choice` is in the contract and not in the server's document.

## HANDOFF
- Next: CI of #1151, review of money and of rights with isolation. The gapless test of the migrations stays red until the numbers before 0175 merge.
- Our own decisions (calendar year, no waiting time, full cost for the family) each stand in one place in `backend/crates/payroll/src/tickets.rs`.
