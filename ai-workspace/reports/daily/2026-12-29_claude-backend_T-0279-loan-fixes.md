# Daily Report
Agent:       claude-backend
Date:        2026-12-29
Phase:       Phase 4 — Core HR
Tasks:       T-0279, small loan fix before S2 (T-0116 qa29-1, qa29-2, l951-1)
Short Title: Loan months: early payment, can_undo, sent months

## What Was Done
- qa29-1: the row of an early payment is no installment of its month, so the skip is shown and can be taken back.
- qa29-2: `can_undo` is the undo's own answer for this reader (runs, later skips, rights, consent rule).
- l951-1: reschedule, part payment, postponement and the shift at the payout go round a month whose run was sent.
- The generated sequences also send runs back, plan into sent months, and compare `skipped_months` and `can_undo` with the undo after every step.

## Files Changed
`backend/crates/loans`, `backend/crates/payroll/src/time_locks.rs`, `backend/crates/eos/tests`, descriptions in `backend/bins/api/src/routes/loans.rs`,
`contracts/openapi.yaml` and the generated client, T-0116, the card. No migration, no web change.

## Test numbers
In the PR text.

## Issues Encountered
New rows in T-0116: qa29-12 (web texts), qa29-13, qa29-14.

## Conflicts or Warnings
None.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: pushed, PR open, not reviewed.
- Next concrete step: review; then T-0279 S2 (web) with the texts of qa29-12.
- Run / open first: `loans/src/month_plan.rs`, `loans/src/month_changes.rs` (`fill_for_reader`), `eos/tests/loan_months/closed_months.rs`.
- Traps: `can_undo` is false until `fill_for_reader` ran; an undo is also refused when a later month was recorded as paid outside (the months after it cannot move into it).
