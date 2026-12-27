# 2026-12-28 01:06 — claude-backend — T-0250 group correctness (T-0116 q852-1, -4, -5, -6 server)

Goal: with two or more pay groups in one legal entity, every payroll path that must work per group does so.
Branch `task/T-0250-group-correctness`, stacked on PR #868 (`task/T-0251-s1-server`). No migration.

## Done
- One rule for "the employee's group in the run's month", judged at the run's month: `pay_groups::employee_groups_at`
  (Rust) and `pay_groups::run_pays!` (SQL condition for a run alias).
- q852-1: an untied carried salary goes with, is shown on and is sent back by the next open run of the employee's own
  group only (`carry::going_with`, payments `home_join!`, open payments `with_month`).
- q852-4: the month HR added a difference to has passed for an employee only when the run of the group that held him in
  that month is LOCKED or SKIPPED (`attendance_difference::passed_months`).
- q852-5: the unrun-month refusal was already on main since #852 (409 `active` GROUP_HAS_UNRUN_MONTHS; kept, not renamed
  to HAS_MEMBERS). Fixed: the race. `place`, a new run and a new trial run decide `active` again under the month-order
  lock (`pay_groups::refuse_turned_off`).
- q852-6 (server): month check and month state carry the optional `unrun_pay_group_months`
  (`pay_groups::unrun_months`); contract first, client regenerated.
- Records: T-0116 rows, T-0250 card log, payroll README section "Pay groups: who judges a month per group", notebook.

## Evidence
- New tests on the code BEFORE the fixes (fix files reverse-applied): 4 failed as expected
  (`carry_db::a_carried_salary_goes_with_the_run_of_the_employees_own_pay_group`,
  `sheet_pay_db::a_difference_waits_for_the_month_of_the_group_that_held_the_employee`,
  `pay_groups_db::a_placement_never_passes_a_group_being_turned_off`,
  `pay_groups_db::a_new_run_never_passes_a_group_being_turned_off`). The q852-6 test is about a new field; the guard
  `sheet_pay_db::a_difference_of_a_passed_month_is_taken_by_his_new_group` passes before and after.
- With the fixes: `cargo nextest run -p payroll --test pay_groups_db --test carry_db --test sheet_pay_db`: 45 passed, 0 failed.
- `cargo fmt --all --check`: clean. `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`: clean.
- `npm --prefix contracts/tools run test`: 21 pass. Client typecheck and web typecheck: clean.

## After the pause (merged #868's head 6ee5e4c1 = main with 0111-0114; client regenerated)
- `cargo fmt --all --check`: clean. `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`: clean.
- payroll db tests, 20 files by name: 241 passed, 0 failed. `entry_files_db` + `payslip_files_db` (`--features files/test-util`):
  10 passed. `-p payroll --lib`: 181 passed, 2 skipped.
- `-p api --test permission_matrix`: 9 passed. `-p db` without bootstrap_master (sql_text_scan and both gapless tests in it):
  110 passed.
- Isolation suite (`tests/isolation`, with static_scan): 38 passed, 0 failed.
- `npm --prefix contracts/tools run ci`: 21 tests pass, "Contract check OK", typecheck clean. Web typecheck: clean.
- Not run: `db::bootstrap_master`, web unit tests (no web change), any `--workspace` test build.

## HANDOFF
- Draft PR to main, stacked on #868: it merges after #868. Review by another agent; I do not merge.
- Open: q852-6 web part (no screen shows `unrun_pay_group_months`); q852-2, -3, -7, -8, -9.
- Seen, not fixed: `carry::next_start` is per legal entity (LEAVES_BEFORE / NO_OPEN_RUN look at any group's open run).
  No wrong pay: over-strict, or the salary comes back NOT_IN_RUN with a notice.
