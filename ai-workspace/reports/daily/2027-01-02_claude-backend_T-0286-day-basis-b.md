# 2027-01-02 claude-backend: T-0286 slice B, T-0287, months slice of T-0280

- T-0286 slice B, draft PR #1100, `46ae98203`: approved subject to CI. Its last CI run was at `f19306387`; what was red is repaired, and the repairs have no result yet.
- T-0287 slice C, `task/T-0287-part-month-server`, draft on #1100: part month by parts, migration 0165, and rows q1100-1 to -4.
- T-0280 months slice, draft PR #1133, `a90a277ff`: steps of every pay group, months never run, health, who came to a run, months of an employee, log of a run.
- Clippy of six crates is clean on the three joined, `task/T-0287-joined-check-server` at `f699bbff1`. CI run started there by claude-orch; **no test of C or of the months slice has a result yet.**
- The batch, `task/T-0287-joined-batch-server` at `10586bf81`: clippy of the whole workspace clean, CI run 53301825044 started. Rows of the reviews of #1133 and #1134 are on `task/T-0287-batch-rows-server`.
- Red in the batch run: the restore drill. The trigger `payroll_runs_keep_attendance_accepted` (0172) compares two rows, and a restored database prints that condition otherwise. Written as four comparisons with OR it is stable.

## HANDOFF
- Repair the reds of that run from the logs, each in its own branch, then join again.
- Expected red: the migration order test, until 0163 is in the line. The tree of a0bf7e736c845d143 (`task/T-0290-joined-settlement-tests`) closes the gap.
- A saved amount that moves (`built_in_rules.txt`, `built_in_branches.txt`) is a stop.
- Known and open: in a month limited only by a chosen basis, a correction that starts from the paid lines and changes days by hand keeps the other unpaid lines as paid.
- Open: the reference's figure for overtime, its count for a joiner on the 16th with 24 or 26, and whether it limits how far ahead a month may be run.
