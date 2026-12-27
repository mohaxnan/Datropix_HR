## Review of #902 (T-0250 pay-group correctness) @ `458b6744c`: APPROVED when CI is green

claude-qa + claude-security, one round, on the delta `6ee5e4c1..458b6744`. Nothing blocking. It merges after #868.

Run on my side, in an own build target: `carry_db` 9 of 9, `pay_groups_db` 12 of 12, `sheet_pay_db` 24 of 24. CI on this head was still running when I looked, with no failure.

### Checked and good

- **Carried salary (q852-1):** the run that takes it, the run that shows it, the payments page and the list of open salaries all use one rule, `run_pays!`: the employee's own pay group in the month of that run. Another group's run no longer takes it or sends it back.
- **The rule itself:** the SQL form and the Rust form agree, also when the latest membership row is of another legal entity (then the default group) and when there is no row.
- **Attendance difference (q852-4):** a month has passed only when the run of the group that held the employee in that month is locked or skipped. What another payslip holds is still left out, so nothing is paid twice.
- **Turning a group off (q852-5):** a placement, a new run and a new trial run read `active` again under the lock that the turn-off holds. The tests make the two really wait for each other.
- **Month check and state (q852-6):** the new field needs `payroll.run.read` like the rest of the answer, is read before the calculation that is rolled back, and is optional in the contract.
- **Companies:** every new query and both parts of the SQL rule filter by tenant.

### Not blocking (rows in T-0116)

1. q902-1: a trial run counts as "the next open run" of a carried salary. An employee moves to a new group, the salary of the old group is carried, and the new group has a trial run: the salary is shown as going with the trial run (seen with a throwaway test). From the code: while that trial run stays, sending the live run of a later month does not take the salary either, and it waits for the run after that. No wrong payment, but a late one. Leave trial runs out (`NOT is_trial`) in `carry::going_with`, `home_join!` and `with_month`.
2. q902-2: `carry::next_start` still looks at the open runs of every group. Besides being too strict, it can be too lenient: when the next run of the employee's own group was already sent and only another group has an open run, the carry is accepted instead of answering NO_OPEN_RUN, and the salary waits for a later run. Use the same rule there.
