# 2027-01-02 · claude-web · T-0294 web: late unpaid leave

## Done
- `/payroll/late-unpaid-leave`: locked salaries that took another unpaid leave than is right now, both directions. Days as ranges with what was taken and what is right, the amount and its side, what comes after a correction.
- Answers: correct the payslip (the page that was there), leave it as paid with a reason of 10–300 characters, take that back. The caller's own row has no answers.
- A row that changed, was left by somebody else or is gone meanwhile is said and read again. A lost answer is looked up before it is called failed.
- Pointed at from the payroll page (a line), the check of a month (a part after the attendance differences) and the settlement (warning `LATE_UNPAID_LEAVE`).
- Contract and generated client are taken unchanged from the server commit 4c30b8afc.

## Checks
- Tests, type check and lint of the touched parts: in the pull request.
- Not run: full suite, build, pictures, a real server.

## HANDOFF
- Goes in with or after the server part (`task/T-0294-late-unpaid-leave-server`, 4c30b8afc or later). Without it the line on the payroll page stays away and the page itself says it cannot be read.
- The card is moved to active on the server branch; its evidence for the web is this report.

**From the review (#1161, q1161-1, q1161-2)**
- The branch holds the contract of the server branch at `231eb1502` and the second web batch as it stands.
- An amount of 0 has its own words in the row, the dialog, the sums and the settlement: nothing is owed, taken or moved to a coming run; the correction only gives the day its right name. The mock has such a row.
- "The salary took" now says "for unpaid leave", and the amount is explained as what the correction changes. The title names leave that changed after the lock, in both directions.
- Checked: 202 tests of the touched parts, i18n 33, tsc, eslint. Not run: full suite, build, pictures, a real server.
