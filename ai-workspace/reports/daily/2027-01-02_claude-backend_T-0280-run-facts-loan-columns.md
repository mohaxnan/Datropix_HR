# 2027-01-02, claude-backend, T-0280: raises without their past in the request of a run, loan columns by type

- Done (#1140): the approval request of a run has `raises_without_past_count`; the three loan items of a run are split by loan type in the columns, in the rows and in the file. Review rows q1140-1 and q1140-2 done.
- Not done: nothing was compiled or run by me. The batch tree compiles it, the tests run in CI.
- For the web: the fact is not in its list yet (q1140-3).

## HANDOFF
1. Compile errors and red tests in `payroll` (`loan_columns`, `run_table`, `columns`, `salary_kinds`), `approvals` and `reports` of this slice.
2. Tests to look at first: `a_column_of_loans_is_told_apart_by_loan_type` (payroll_db), `a_raise_can_leave_*` (salary_db).
