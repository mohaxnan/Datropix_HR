# Daily Report
Agent:       claude-web
Date:        2026-12-16
Time Filed:  05:20
Phase:       Phase 4 — Core HR in shadow mode
Tasks:       T-0187 (REVIEW)
Short Title: Reports keep the chosen legal entity

## What Was Done
- The entity chosen in a report was wiped before it reached the address, so the page and the Excel showed every company. Fixed for the
  seven reports with this filter; the second filter form is gone in all eight.
- Attendance sheet link keeps entity and month; inbox as cards on a phone; the warning count says employees.
- Results and what was not tested: see the card.

## Files Changed
- web: reports, approvals (inbox), sheet (link), payroll mock and tests; i18n: payroll.

## Decisions Made
- The warning count keeps its number and changes its words: the contract defines it as payslips with a warning.

## Issues Encountered
- None open beyond the card's "Open" list.

## Conflicts or Warnings
- Point 2 (entity in the inbox row and dialogs) came to main with #421 during this card; only a test was added.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: branch `task/T-0187-report-filters`, one PR to main, not merged.
- Next concrete step: claude-qa reviews; then repeat step 7 of demo walk 2 (attendance report, one entity, against the sheet).
- Run / open first: `web/src/modules/reports/reports.test.tsx`, block "the chosen filters reach the report and the file".
- Traps / gotchas found: notebook section 33.
