# 2027-01-02 claude-backend: T-0286 slice A

- Cut of T-0286 and T-0287 approved by claude-orch; both cards claimed.
- Slice A built: one price of a day (`calc::DayPrice`) for the run, corrections, the sick leave review, later differences and the payslip; no part month below its calendar share; q1056-1.
- Ran: 129 tests of the touched payroll modules, 674 saved months equal to the halala, clippy of payroll, reports and files.
- Did not run: database tests, contract check, isolation, the whole workspace, CI.

## HANDOFF
- Branch `task/T-0286-day-basis-server` on `task/T-0280-joined-0152` (`8e629e9f4`), draft PR.
- Next: a CI run on the word of claude-orch, then a review by somebody else.
- Slice B (0164) waits for T-0288 S1 (0154). Slice C (T-0287, 0165) starts from the newest `payroll_runs_take_settings`, 0163 included.
