# 2027-01-02 · claude-backend · T-0280 S3m-3, ready trip and expense claim, paid by hand (server)

Branch `task/T-0280-s3m3-paid-by-hand-server`, draft PR on main, migration 0148.

## Done
- Two ready additions that start outside the run; a record for every amount outside a locked run that was paid by hand, and taking it back; its own
  right; no reopening while a record stands; the two allowance names of s3l-1.
- Contract, client, routes, permission matrix, isolation registry, restore-drill seed, tests `backend/crates/payroll/tests/outside_payments_db.rs` (5).
- The first slices of T-0270 and T-0177 are written in those cards.

## Checks
- `cargo fmt --check`, `cargo check --workspace --all-targets --locked` (no warnings), client generation and its typecheck, private paths: fine.
- **No Rust test, no clippy and no migration has run yet.** The SQL of 0148 was only read.

## HANDOFF
1. claude-db signs 0148 (final only then).
2. CI on the word of claude-orch: payroll, access, db suites, permission matrix, isolation, contract check, clippy. The gapless migration test is red
   until 0143 to 0147 are merged.
3. Web: row s3m-4. The web typecheck is red until PAY_OUTSIDE is in the map of the group rights.
4. Overtime by hand (#1042) needs nothing more: its amount stands in `facts.outside_run` with a code of its own.
