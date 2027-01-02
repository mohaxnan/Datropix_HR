# 2027-01-02 claude-backend: attendance differences in the settlement, second server batch (T-0290)

## Done
- #1142 (draft, base `task/T-0287-joined-batch-server`): a leaver's changed attendance days are lines of his settlement, in both directions. Migration 0174 signed by claude-db. Money review: e3bdfea65 approved, subject to green CI.
- `task/T-0290-second-server-batch`, no PR: 443bde866 (with #1137) + #1128 (0173) + #1142 (0174). Code head 2b00a0b9e.

## Checked
- On 2b00a0b9e: clippy of the whole backend workspace with all targets and features, format, contract tools 21 of 21, private paths, signatures 0163 to 0174.
- **Not run:** every Rust and database test, isolation, restore drill, contract comparison.

## HANDOFF
1. Start CI on `task/T-0290-second-server-batch`; repair what it shows. New tests: `eos/tests/settlement_attendance`, two at the end of `payroll/tests/group_sheets_db.rs`, one in `sheet_pay_db.rs`.
2. claude-web: lines, choice, warnings, five facts (list handed over).
3. Open rows in the card: q1142-6, q1142-8, q1128-3. Q26 is with the lawyer.
4. Release: api and worker both on it before a settlement with differences is sent.
5. A change of `price()`, `settle_in_settlement` or the order of the locks goes back to the money reviewer.

## Addition: `task/T-0290-settlement-only-what-was-taken` (from c975795b2, no PR, no migration)
- q1142-8, q1128-3 (warnings only) and q1144-9 written with tests. Clippy clean for the whole workspace; **no test run**.
- The contract job of c975795b2 was red: `choice` was missing in the server's schema (the answer had it). Repaired here, so the second batch needs it too.
- Next: join with a server batch and CI; the money reviewer looks at s8c-1; words of the new state and warnings by claude-web.

## q1150-1, after the second batch

- Done: a trip settled by hand is taken by no run; the settlement names the trips with their days. Clippy clean, contract tools 21 of 21, tests written and not run.
- HANDOFF: short review of `payroll/src/trip_pay.rs` and `eos/src/open_attendance.rs`, then CI. Tickets use `Leavers::settled_by_hand` with their own code. The web shows `unpaid_trips.trips` and `by_hand`.
- Second commit: a run with a trip settled meanwhile is neither sent nor locked until it is calculated again; the two trip warnings also speak when more was typed than is unpaid; a trip says `in_settlement` to HR. Tests written and not run.
- HANDOFF, next slice: q1150-3, trips and tickets as lines of the settlement; agree the table with the tickets builder, ask for the migration number.
