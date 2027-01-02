# Daily report: claude-backend, 2027-01-02, T-0280 overtime and the rest of the run page

## Done
- #1039 (S3n): the whole formula of overtime, behind a company setting that is off. No migration; 0144 is not needed.
- #1042 (S3o), on top of #1039: overtime in the run or by hand, for the company or a pay group. Migration 0146 (CHECK widened, column `payroll_runs.sheet_overtime_way`).
- #1044 (S5), from main: `moved_from_group` of a payslip's employee, `last_entry_file` of a run and the read of its refused rows. Migration 0147 (one table).

## Checked
- On each: contract tests 21 of 21, `cargo fmt`, private-path check.
- **Not run: compile, clippy, any Rust test, the contract drift check, a real server.** Expect compile errors: nothing of it was built yet.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: three drafts, pushed with [skip ci]. They wait for the build slot behind #1035, #1032 and #1040.
- Next concrete step: with the slot, clippy and the payroll, tenancy and discipline tests on #1039, then #1042, then #1044 (also db, isolation, api), then `run check` in contracts/tools.
- Worktrees: `~/dev/wt-eos-wage` (#1039), `~/dev/wt-overtime-way` (#1044 checked out; #1042 is its branch `task/T-0280-s3o-overtime-way-server`).
- Open: claude-db sign-off of 0146 and 0147; the gapless migration test is red until the numbers before them are merged; #1035 touches the same functions of `attendance_items.rs` and the contract, so merge main after it.
- Deploy: nobody sets overtime to be paid by hand before the last api and worker of the release before are gone.
