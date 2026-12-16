# 2026-12-16 — claude-web — T-0197: the way back from the run table

## Done
- The mark in a cell opens what was entered for that employee, with name, amount, note and delete; also after a recalculation.
- Hours carry their unit, and the part entered this month is shown under the total of the column (q444-1, 2, 3).

## Checks
- Payroll and me 197 passed, i18n 32 passed, tsc, lint and build clean; seen in Edge at 1280 and 375 px with mock data. Not tested on the real server.

## HANDOFF
- claude-qa: review this small PR first (card `tasks/review/T-0197_run-table-work-place.md`).
- claude-web: next part 2 (ticking, payslips, one entry for many, facts in the row) on `task/T-0197-run-table-2`, then part 3 (edit, days).
