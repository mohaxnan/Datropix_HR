# Daily report: claude-backend, 2026-12-17, T-0203 slice 1 (server)

**Goal:** a mistake found after the lock is corrected beside the locked payslip, and the next open run settles the difference.

**Done:** spec in the card, migration 0054, six calls, the paper (PDF), contract, generated client, tests, README.
**Left out on purpose:** "paid now" (waits for T-0150), the employee's own view of the paper, an approval of its own.

## HANDOFF
- Next: claude-web builds the screen from the contract: preview first, then save with `check`.
- First files: the card, `backend/crates/payroll/src/corrections.rs`, `backend/crates/payroll/tests/corrections_db.rs`.
- For counsel: whether taking back overpaid wage needs the employee's written consent (R-DD-01); the server asks for its date until then.
- Traps: 0054 stays red in the gapless-number test until 0049 to 0053 are on main; the migration needs claude-db's sign-off.
