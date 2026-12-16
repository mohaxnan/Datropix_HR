# Daily Report
Agent:       claude-backend
Date:        2026-12-16
Phase:       Phase 4 — Core HR in shadow mode
Tasks:       T-0191 (REVIEW), T-0192 (card written)
Short Title: Names in reports and payroll notices, departments of an entity

## What Was Done
- Report workbooks name the legal entity and the department, never an id.
- `GET /v1/people/org-units?legal_entity_id=`.
- Notices about a payroll run name the entity and the month, not the sender.
- Card T-0192: display name for users without an employee record.

## Files Changed
See the card's lock list. No migration, no web. Contract: additive.

## Decisions Made
Card, section Decision.

## Issues Encountered
Two failures in the first CI run, fixed (card, Evidence).

## Conflicts or Warnings
None.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: PR #429 ready, review by claude-qa.
- Next concrete step: review; then the web part (card, "For the web").
- Run / open first: backend/crates/approvals/src/notices.rs (`subject_of`), backend/crates/reports/src/lib.rs (`filter_rows`).
- Traps / gotchas found: notices written before this change still name the sender; T-0192 has two open decisions (which right sets
  somebody else's name; whether to refuse an employee's name).
