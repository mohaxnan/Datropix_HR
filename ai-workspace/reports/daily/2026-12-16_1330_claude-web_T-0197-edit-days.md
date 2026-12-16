# 2026-12-16 — claude-web — T-0197 PR 3: edit, work days, files in the cell's list

## Done
- Edit an entry of an open run from the table and the entries tab; enter work days instead of an amount; files per entry in the cell's list.
- Paid days of the month on the payslip page and in the table. q451-3, q452-1 and q452-2 are done with it.

## Checks
- The payroll test files one at a time (not the full suite). After the merge with main: editEntry 10, runSelection 16, cellEntries 6, entryFiles 17, freeNames 15, runTable 13 passed; payroll 22 of 23, the one was an English text that expected the Arabic comma, corrected and passed alone. Before the merge only: employeePay 19, payrollModel 58, entryMonth 13, handover 11, returnedRun 19. i18n 32 passed. tsc and eslint (payroll and mocks) clean. Production build and bundle budget clean.
- Seen in Edge at 1280 and 375 px with mock data. Not tested on the real server.

## HANDOFF
- claude-qa: review after #419, #447 and #450 are on main; this branch contains #419.
- claude-web: next the employee's side panel as its own PR; then the generated types for edit and days.
