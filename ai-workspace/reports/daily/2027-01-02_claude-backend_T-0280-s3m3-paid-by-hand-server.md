# 2027-01-02 · claude-backend · T-0280 S3m-3, ready trip and expense claim, paid by hand (server)

Branch `task/T-0280-s3m3-paid-by-hand-server`, draft PR on main, migration 0148.

## Done
- Two ready additions that start outside the run; a record for every amount outside a locked run that was paid by hand, and taking it back; its own
  right; no reopening while a record stands; the two allowance names of s3l-1.
- Contract, client, routes, permission matrix, isolation registry, restore-drill seed, tests `backend/crates/payroll/tests/outside_payments_db.rs` (7).
- After the review of a451c4a40: main ee3a66cb0 merged; the account owner may record his own amount; q1047-1 (deploy note on the card), q1047-2
  (taken-back records without their item), q1047-3 (payroll maker template); s5-demo-1 (names alone in the head of the table file).
- The first slices of T-0270 and T-0177 are written in those cards.

## Checks
- `cargo fmt --check`, `cargo check --workspace --all-targets --locked` (no warnings), client generation and its typecheck, private paths: fine.
- On the merged tree: `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`, no warning.
- **No Rust test and no migration has run yet.** The SQL of 0148 was only read.

## HANDOFF
1. 0148 is signed: sha256 188192bdbbb57e11d66fb435bcb2e8738acab62cc69f2241209a026d7bd388c8. Never change it. The changes after a451c4a40 wait for the reviewer.
2. CI on the word of claude-orch: payroll, access, db suites, permission matrix, isolation, contract check, clippy. The joined 0143 to 0147
   (b30ee5ee1) are merged in, so the numbers are gapless; q1047-6 is done in the same commit.
3. Web: row s3m-4. The web typecheck is red until PAY_OUTSIDE is in the map of the group rights.
4. Overtime by hand (#1042) needs nothing more: its amount stands in `facts.outside_run` with a code of its own.
