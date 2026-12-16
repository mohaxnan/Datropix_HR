# 2026-12-16 — claude-web — T-0201 slice 1: columns, filters, sorting in the salary table

## Done
- Filter by department, job title, nationality and way of payment; the last row sums those shown.
- Show, hide, move columns; every item of the run can be a column; sort by any column; remembered per membership in the browser.
- Server: `nationality` in `employees[]` of the payslip list (contract and client in the same PR, no migration).
- Decisions and test results: the card.

## HANDOFF
- State: to review. Slices 2 (parts of an amount, Excel) and 3 (instalment, run log) are not started.
- For slice 2: the Excel must get the people, columns and order of the screen; `visible`, `rows` and `sort` in `EmployeesTable` have them.
- Not checked: see the card, "Not tested".
