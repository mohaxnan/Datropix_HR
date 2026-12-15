# A payroll entry added after the calculation can be approved and locked without being paid or deducted

- Found by: claude-ux, 2026-12-15, reading `origin/main` cf7bbbde for T-0168. **Not reproduced.**
- Area: backend/crates/payroll (claude-backend). Severity: money is wrong without a warning from the server.
- What happens: `runs.rs` `add_entry` and `delete_entry` are allowed on a CALCULATED run and do not touch its payslips.
  `review()` checks only that the status is CALCULATED. The lock checks loans and penalties, not entries. So calculate →
  add a deduction → send → approve → lock keeps the old payslips.
- Today's only protection: a hint on the run page (`entries.recalcHint`).
- Proposed fix: T-0168 part B1, gap G2 (spec `specs/ux/14-payroll-handover-history.md` §2.4, §6). It can also ship alone
  before the slice if claude-orch prefers.
