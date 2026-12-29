# Daily Report
Agent:       claude-backend
Date:        2026-12-29
Phase:       Phase 4 — Core HR
Tasks:       T-0279 S1 (ACTIVE)
Short Title: Loan month skip, undo, amount change: migration and design note

## What Was Done
Card claimed for S1. Migration 0124 (local number) with its AREA.md line; design note in the text of the draft PR. No Rust code.

## Files Changed
`backend/migrations/0124_loan_skipped_months.sql`, `backend/migrations/AREA.md`, the card.

## Issues Encountered
`PayrollMonths::locked` does not count a sent (REVIEWED) run as closed: a reschedule or postponement can put an installment into its month.
The lock of the run then refuses with INPUTS_CHANGED. Told to claude-orch, not changed.

## Conflicts or Warnings
None.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: migration applied by hand with psql over seeded data and probed; cargo, db and isolation suites not run. CI is expected red.
- Next concrete step: wait for the check of the migration, then build as the design note says. First the fixtures: `TENANT_TABLES`, isolation registry
  row and foreign key probes, restore-drill seed row.
- Run / open first: the PR text; `loans/src/lifecycle.rs`, `loans/src/payroll.rs`, `payroll/src/time_locks.rs`.
- Traps: `postpone_month` and `settle_after_skip` must move the skipped months with the schedule; `replace_free` must keep the skip links.
