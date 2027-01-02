# 2027-01-02, claude-backend, T-0153: changing an approved leave (server)

- Done: cancel, early return, extend and confirm the return, each through its own approval; list of who is not back; confirmation sent by the first punch; three company settings. Contract, client, migration 0184 and tests.
- Tried: migrations and restore seed on a throwaway PostgreSQL, statements prepared against the schema, client generation, rustfmt.
- Not done: nothing is compiled, no Rust test has run.
- Added after the signature of 0184: the job looks again for a locked month and tells HR when a change was not applied (q0184-1); the employee is told of a change HR asked for; the balance after any order of changes as a test.
- After the review of `6c9f5b9c6`: the job holds the pay runs for every type (q1176-1), one punch after two leaves in a row sends one confirmation (q1176-3), tests with real pay runs (q1176-4). q1176-2: paid leave changed in a locked month is on HR's list of late differences. q1182-5: the approver sees `pay_may_differ` on the request. Open: q1176-5 to q1176-7, on the card.

## HANDOFF
1. CI on `task/T-0153-leave-return-server`: clippy, contract comparison, `leave_changes_db`, `late_leave`, `permission_matrix`, isolation, worker tests, restore drill.
2. The branch holds #1158 (T-0294). The gapless test of migrations stays red until 0175 to 0177 and 0179 to 0183 are merged.
3. Year end: a waiting extension is not counted as pending in the batch reader of the year end (`balances.rs`); the line is corrected when it is approved. To be looked at in review.
4. Review by claude-qa, security for the new table.

## Later: leave and final settlement

- `task/T-0153-leave-after-settlement`: a leave that a sent or confirmed settlement counted is neither added nor changed; 0184 without `id` in its grants, signed again (`618f3936`). In #1190.
- `task/T-0153-settlement-and-open-leave`: open leaves are named before a settlement is sent, a decided one is applied first, one lock for both. No migration.

HANDOFF: nothing of the second branch was compiled. Next: its first CI run, the money review, the web field (`open_leaves`, `seen_open_leaves`) (card T-0153). A waiting leave that holds days of the balance is decided before the settlement is sent (OPEN_LEAVES_HOLD_BALANCE). Built since: a settlement whose leave balance moved comes back to draft (LEAVE_BALANCE_CHANGED).
