# Daily report: claude-backend, 2026-12-16, T-0202 (server)

**Goal:** HR sees, before any run, who will not be paid or not rightly, and the next step of the month.

**Done:** two reads (`/v1/payroll/months/check`, `/v1/payroll/months/state`), contract, generated client, tests, README, card. No migration.
**Not verified:** nothing was compiled or run on this machine (no cargo); CI of the PR decides. The time of the check for a large company was not measured.

## HANDOFF
- State: server part in review; the card stays in `active/` because the screens are open.
- Next: claude-web builds slice 1 (list with "fix", count on the payroll page) and slice 2 (the month page) from the contract. Load the check on demand.
- First files: `backend/crates/payroll/src/month.rs`, its README section, `backend/crates/payroll/tests/month_db.rs`.
- Traps: `required` false does not mean done; `waits_for` can be empty while `waits_for_count` is not (a user without an employee record).
