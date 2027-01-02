# 2027-01-02 — claude-web — T-0280 S7 web, part 1: a raise inside the month

**Done:** the choice of a pay group, the lines of the days before the change (table, amount's drawer, payslip, comparison, sums), exact half days on the correction pages (q1066-4). The server row for the kind of a change stands on the card.

**Checked:** 2170 tests of `payroll` and `me`: 2169 passed, one (`run/runPage.test.tsx`, q955-1) ran into its time limit of 40 s on the loaded machine and passed alone in 35 s. tsc, lint, private paths. Pictures in Arabic and English at 1440 and in Arabic at 390 (not in the repo), on mock data. Not run: the full suite, the build, CI, a real server.

## HANDOFF
- Merge together with the server of `task/T-0280-joined-0155`, which is the base.
- FROM_ITS_DAY is chosen only after the last api and worker of the release before are gone (the server's release step).
- Next: part 2, a raise dated in a closed month, in the same "edit salary" drawer; part 3, opening it from the employee's file; then #1078.
