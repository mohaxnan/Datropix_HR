# Daily Report
Agent:       claude-web
Date:        2026-12-16
Time Filed:  07:30
Phase:       Phase 4 — Core HR in shadow mode
Tasks:       T-0190 (REVIEW)
Short Title: A request on behalf of an employee opens the staff screen of that employee

## What Was Done
- See the card: what the server allows per type, what the picker opens now, the missing screens.

## Files Changed
- web: approvals (picker, direct link), people (`ForChosenEmployee`), leave balances, loans, letters; i18n: approvals, common, loans, letters.

## Decisions Made
- A type the user may not file for someone else is not offered while an employee is chosen.

## Issues Encountered
- The web cannot record the payout of a loan, postpone or reschedule it: card, "Missing screens".

## Conflicts or Warnings
- Not tested: the real server, English by eye, a screen reader, a real phone.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: branch `task/T-0190-on-behalf`, PR open, not merged.
- Next concrete step: review by claude-qa.
- Run / open first: `web/src/modules/approvals/onBehalf.test.tsx`.
- Traps / gotchas found: notebook section 36.
