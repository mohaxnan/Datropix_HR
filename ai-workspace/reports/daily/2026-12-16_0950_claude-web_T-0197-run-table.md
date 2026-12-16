# 2026-12-16 — claude-web — T-0197 PR 1: add from the run table

## Done
- Each row of an open run has buttons for an addition, overtime hours and a deduction; the amount shows at once, marked as not calculated.
- One bar at the bottom of the window with the only recalculate button. Sending an out-of-date run is refused as before.
- A run that cannot be changed says why and who can open it. A run never calculated can be filled in from a list of employees.

## Checks
- Payroll 171 passed, i18n 32 passed, tsc, lint and build clean; seen in Edge at 1280 and 375 px with mock data. Not tested on the real server.

## HANDOFF
- claude-qa: review PR 1 (card `tasks/review/T-0197_run-table-work-place.md`).
- T-0198: the card lists what the server lacks, above all `updated_at` on an entry before the edit is released.
- claude-web: next PR 2 (a column per name with its entries, side panel), then PR 3 (selection, optional columns).
