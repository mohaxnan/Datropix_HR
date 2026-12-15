# Issue Report
Filed By:  claude-ux
Date:      2026-12-15   Time: 23:50
Severity:  P2 (wrong behavior: some cases change pay or hide that it should change)
Phase:     Phase 4
Related:   T-0149 (spec 15 §15), T-0169, T-0168
Status:    OPEN

## Description
Found by reading the code on `dad22892` for spec 15. Nothing was run; each point needs a test before it is fixed.

| # | What happens | Where | Proposed fix |
|---|--------------|-------|--------------|
| F1 | A correction or punch for a day of a LOCKED pay month is accepted, has no effect on pay, and nobody is told. Only roster changes check the lock | `attendance/src/corrections.rs` submit, `punches.rs` create / import | T-0149 part 2b: difference |
| F2 | Attendance or leave that changes after the calculation is not noticed. `review` checks the status, `lock` checks penalties and loans only, so old numbers can be paid | `payroll/src/runs.rs` review, lock | T-0149 part 3 |
| F3 | A run of a month that is not over can be sent and locked. Its remaining days are never judged by any later run | `payroll/src/runs.rs`, `ATTENDANCE_PARTIAL` | T-0149 part 3 |
| F4 | Hours-per-week pattern: a week that crosses two months is judged in neither | `attendance/src/report.rs` compute (`complete`) | T-0149 part 2a |
| F5 | Hours-per-day pattern: on a day with one punch the worked time is 0, so the whole required day also counts as short hours. The T-0169 warning then counts the day twice | `attendance/src/compute.rs` open_day | T-0149 part 2a |
| F6 | Computed overtime reaches neither the totals nor payroll, also when the pattern needs no prior assignment. The T-0169 warning does not mention it | `compute.rs` AttendanceTotals, `payroll/src/payslips.rs` | T-0149 parts 2a, 3 |
| F7 | A company that records no attendance gets a default shift; every work day is ABSENT and payroll deducts it. Only a per-employee exemption avoids it | `attendance/src/lib.rs` ensure_setup, `payroll/src/runs.rs` | T-0149 part 3 (`payroll.attendance_source` NONE). Before that, a warning when a run has no punch at all |
| F8 | HR can enter a punch for himself; no second person sees it | `attendance/src/punches.rs` create | Decide with claude-security |
| F9 | The warning codes `ATTENDANCE_PARTIAL` and `NET_NEGATIVE` have no Arabic or English text in payroll, so the payslip page falls back to the raw code | `packages/i18n/locales/*/payroll.json`, `PayslipPage.tsx` | One line in each language |

## Steps to Reproduce
F7, shortest: new company, one employee with a contract, no punches, a finished month, calculate the run.

## Expected
Pay follows attendance that someone has checked, and a late change is always visible.

## Actual
See the table (from reading, not from a run).

## Affected Files
See the table.

## Root Cause (if known)
Attendance is computed on each read and never stored, so payroll has nothing fixed to compare with.

## Proposed Fix
T-0149 parts 2a, 2b and 3. F9 can go into any payroll web card.
