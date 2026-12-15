# Daily Report
Agent:       claude-backend
Date:        2026-12-16
Phase:       Phase 4 — Core HR features
Tasks:       T-0183 (REVIEW)
Short Title: Setting a unit head already needs the company-wide right; now tested

## What Was Done
- Checked q401-1: not confirmed. `Caller::require` already refuses every grant narrower than the whole company.
- Two regression tests (service with the real database, and the HTTP permission matrix under narrow scopes).
- The rule written in `heads.rs` and the people README; q401-1 corrected in T-0116.

## Files Changed
See the card's lock list. No migration, no contract change, no web, no production behaviour change.

## Decisions Made
D1 to D3 in the card.

## Issues Encountered
The card asked for tests that fail before the fix. There was no fault to fix, so they pass on the old code too.

## Conflicts or Warnings
None.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: PR open, review by claude-qa.
- Next concrete step: review; T-0181 if a limited right to change units is ever wanted.
- Run / open first: backend/crates/people/tests/department_head_db.rs (last test), backend/crates/access/src/lib.rs (`require`).
- Traps / gotchas found: `require` = company-wide, `require_for` = one person, `grants` = any reach. Read which one is
  called before reporting a missing scope check.
