# 2027-01-02 claude-backend, T-0270 slice 1: business trips, server

Branch `task/T-0270-s1-trip-request-server`, on `task/T-0280-joined-0162`. Migration 0173 (0169 until the review of claude-db: 0172 rebuilds the same list of causes).

## Done
- Contract and five routes `/v1/payroll/trips`; request through the company's own chain; amount and policy terms frozen when the approval is applied.
- An approved amount is carried once by the first open run, in the way the item is paid; cancelling takes it off an open run only.
- The days of an approved trip need no punch; a confirmed sheet gets a difference.
- Rows of the permission matrix, isolation registry, db fixtures and restore drill; READMEs; tests `trips_db.rs` and one in `sheet_pay_db.rs`.

## Checked
- clippy `--all-targets` on the changed crates and the isolation suite: clean except one line of `trips_db.rs`, changed since and not linted again.
- `trips_db`: 4 of 8 passed on the first run; the other four tests were changed and have not run again.
- Not run: the new attendance test, matrix, isolation, db catalogue, restore drill, `npm run check`.

## Open
- The rule of the amount (`trip_amount::part`): a trip with an amount above 0 cannot be approved until it is known.
- 0173 is signed by claude-db (SQL only); merge only after 0172. The gapless test is red until 0163 to 0172 merge.
- Release steps: run 0173 at a quiet time; tell the companies that a role of their own with a right on loans gets the same right on trips, seeing and cancelling included.
- An approved trip of somebody who leaves and is in no later run stays unpaid.

## Later the same day
- CI run 53300431817: `isolation` red on `time_trip_days` was the probe, not the policy (it inserted no row without a tenant); the probe now always offers a row. Two query texts are fixed texts now. `contract`: the length of `q` was missing on the server. Web: the words of the four trip permissions are here (from #1135).
- The ready item "business trip" can be switched off (`trip_switch.rs`): refused while trips it reaches are open or an open run carries one; off, no new trip. Not compiled and not run locally.

- All three Rust shards are read: besides the gapless numbers, four trip tests and seeds were wrong, and the descriptor of the trip disagreed with the run's. The review (claude-qa) approved subject to CI; q1128-1, -2, -4, -5 and -8 are done, -3, -6 and -7 are rows in the card.
- Not compiled, not linted, not run locally since 91114bd08: no build turn.

## HANDOFF
Next: one CI run on the pushed head, on the word of claude-orch. Tickets (2b): the design is accepted, no code until he says so. Then the rule per allowance, T-0177.
