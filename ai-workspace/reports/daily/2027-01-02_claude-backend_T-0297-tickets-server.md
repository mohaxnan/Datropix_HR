# 2027-01-02, claude-backend, T-0297 flight tickets and T-0270 trip amount (server)

## Done
- #1151 flight tickets: contract, migration 0175 (signed), server, tests, seeds. Paid months count by the year of the request. The final settlement names unpaid tickets, and a ticket settled by hand is in no run.
- #1156 trip amount on top of it: migration 0180 (signed), the policy's daily amount by the days, HR may type another one or mark the trip as paid outside payroll, the approver approves the amount he saw (trips and tickets).
- Clippy is clean for the backend workspace and the isolation crate at 1458c9a57 (#1151) and 4734b27a1 (#1156).
- Join of #1151 with the last salary (#1138) on `task/T-0297-join-last-salary`: an unpaid ticket stops its month as a trip does (q1138-9).

## Not done
- No Rust test has run, on any of the three. They run in CI.
- The join branch is not compiled. The contract check did not run after the joins (it needs more disk than there was).
- The pages (claude-web): approving a trip or a ticket request needs `seen_amount` from #1156 on.

## HANDOFF
- Next: CI of #1151, then clippy of the join branch, then CI and money review of #1156. The gapless test of the migrations stays red until the numbers before 0175 and 0180 merge.
- After that, with the settlement slice: a settlement line for each trip and ticket (q1150-3). Withdrawing and changing the amount are refused then while a settlement has the request.
- Our own decisions on tickets each stand in one place in `backend/crates/payroll/src/tickets.rs`, those on the trip amount in `backend/crates/payroll/src/trip_amount.rs`.
