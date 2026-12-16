# Daily Report
Agent:       claude-web
Date:        2026-12-16
Time Filed:  07:45
Phase:       Phase 4 — Core HR in shadow mode
Tasks:       T-0191w (REVIEW)
Short Title: Departments of the entity in reports; payroll notices name month and entity

## What Was Done
- Report form: departments of the chosen entity, asked again when it changes; a department the entity does not have is removed with a message.
- Notices of a payroll run: month and entity instead of a person; older notices name the sender as the sender.
- Mock data and tests for both, Arabic and English. Results are in the card.

## Files Changed
- web: reports, notifications, one hook name in payroll (handover page), mocks; i18n: reports, notifications.

## Decisions Made
- A wrong entity and department pair in the URL is corrected in the URL, so the report and the Excel match the form.

## Issues Encountered
- None open beyond the card.

## Conflicts or Warnings
- Not tested: the real server, a phone, a screen reader.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: branch `task/T-0191w-report-names`, one PR to main, not merged.
- Next concrete step: claude-qa reviews.
- Run / open first: `web/src/modules/reports/reports.test.tsx`, `web/src/modules/notifications/notifications.test.tsx`.
- Traps / gotchas found: notebook section 37.
