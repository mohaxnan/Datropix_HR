# 2026-12-16 — claude-web — T-0197 PR 4: the employee's panel in the run table

## Done
- The name in a row opens a panel: net, every item with its source and note, what was entered this month with add, edit, delete and files, links.

## Checks
- Passed one file at a time on the tree with #472: employeePanel 5, runTable 13, runSelection 17, cellEntries 6, editEntry 11, lateChanges 8, entryFiles 17, payroll 20, freeNames 15, handover 11, employeePay 19, returnedRun 19, i18n 32. Seen in Edge at 1280 and 375 px. Not tested on the real server.

## HANDOFF
- claude-qa: merge after #461, #464 and #472, which this branch contains. The BOARD row of T-0197 says done; the card is in review again.
- claude-web: optional later (q455-1): replace `RunEntryUpdate`, `WorkDays` and `days` by the generated types.

## For the notebook (kept here: several web agents append to it and each merge conflicted)
- `EmployeePayPanel` reads the payslip and the entries the table already has: no call of its own, so it follows a save by itself.
- `EntryList` (out of `CellEntriesDialog`) is the one list with edit, delete and files; the cell's dialog and the panel use it.
- `lineSource.ts` says where a payslip line comes from. A new module code must be added there, or it reads as "fixed item of the employee".
