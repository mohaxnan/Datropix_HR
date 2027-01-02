# 2027-01-02 — claude-web — T-0280 S7 web, part 2: a raise dated in a closed month

**Done:** the differences of the closed months before and after saving, overtime by hand and days settled outside beside them, corrections with amount 0, a lower salary refused with the way to the correction, and nothing in "edit salary" predicts any more what a run pays: only what the server worked out for the change is said.

**Checked:** `run/salary`, `payGroups`, corrections, `run/raiseInMonth.test.tsx`, i18n, tsc, lint, private paths, pictures on mock data. Not run: the other payroll tests on this head, the full suite, the build, CI, a real server.

## HANDOFF
- Merge together with #1087, which is its base.
- Next: part 3, opening "edit salary" from the employee's file; then the web of #1078 and of #1086; then who changed the salary in the amount's drawer (#1093).
