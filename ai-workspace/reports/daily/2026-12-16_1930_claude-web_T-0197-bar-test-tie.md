# 2026-12-16 — claude-web — T-0197: the red bar test, and who has no payslip

## Done
- `runTable.test.tsx` "a failed recalculation is said in the bar" failed in #448 and #454: the mock stamped the calculation and the next entry with
  the same millisecond, so the entry counted as calculated. Reproduced with a frozen clock. The mock now keeps their order.
- q452-3: the bar names the ticked employees without a payslip before the print.

## Checks
- See the PR. Not tested on the real server.

## HANDOFF
- claude-backend: entries and calculations are stamped with `now()`, the start of the transaction. An entry that waits for the lock of a running
  calculation can get an earlier time than it: it is then not marked in its cell, although `needs_recalculation` is right.
- claude-web: next the late focus in the entry form (#455), then the side panel.
