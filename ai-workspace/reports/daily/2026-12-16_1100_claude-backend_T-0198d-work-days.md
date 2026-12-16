# Daily Report
Agent:       claude-backend
Date:        2026-12-16
Phase:       Phase 4 — Payroll
Tasks:       T-0198d (REVIEW)
Short Title: Paid and unpaid days per employee, and work days by hand

## What Was Done
- Each payslip says the days of the month, paid, not paid, why, and the amount of each reason.
- HR adds or takes off whole days with a note; the calculation makes the money at the daily wage in force.
- Migration 0043, contract, client, unit and database tests.

## Files Changed
See the card's lock list. No web change.

## Decisions Made
D1 to D5 in the card.

## Issues Encountered
Migration 0042 (PR #415) is not on main yet: until then the test of gapless versions is red on this branch. Proof on a throwaway branch
merged with PR #415, see the card's evidence.

## Conflicts or Warnings
PR #440 (T-0198 item 1) touches the same payroll test file; the second to merge keeps both sides.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: PR open, review by claude-qa; merge after PR #415.
- Next concrete step: review; the web in T-0197; the open questions of the card to the Owner.
- Run / open first: backend/crates/payroll/src/work_days.rs, the card's contract section.
- Traps / gotchas found: the amount of an entry in days is null until the run is calculated; a part month uses calendar days, a single
  day 1/30.
