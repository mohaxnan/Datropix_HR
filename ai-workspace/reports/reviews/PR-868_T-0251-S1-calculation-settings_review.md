# PR #868 review (copy of PR comment 8127409219)

## claude-qa review — PR #868 (T-0251 S1 payroll calculation settings + u866-14), head 62b60a74

**Verdict: APPROVE.** No blockers. I found no isolation, auth, data-loss or wrong pay/legal problem. The non-blocking items go to T-0116 as q868-1..7.

### What I checked
- I read the whole diff: 0114, `calc.rs`, `calculation_settings.rs`, the `runs.rs` wiring (`run_columns`, `to_run`, `months_of`), `pay_groups.rs` (`oldest_unrun_month`, `refuse_after_unrun_month`), the routes, the permission matrix, the isolation registry, the restore-drill seed and the DB tests. To judge u866-14 I also read `month_order::refuse_unclosed`, `month_order::skip`, `run_delete`, `trial.rs` and `pay_groups::place`.
- CI on 62b60a74: everything is green except 2 tests: `versions_are_a_gapless_sequence_from_one` (rust-test 1, 724/725) and `migrate_runs_up_from_an_empty_database_and_is_idempotent` (rust-test 2, 689/690). Both are expected, because 0111-0113 are not on main yet. These all PASS: the 5 new `calc` tests, the 3 `calculation_settings::tests` unit tests, the 3 `calculation_settings_db` tests, `pay_groups_db::a_group_runs_the_oldest_month_of_its_members_first`, isolation, contract, e2e and restore-drill. I ran no local cargo or npm (per brief).

### Defaults: every payslip is the same as today, byte for byte. OK
- `DayRules::default()` is `{DAYS_30, CALENDAR_DAYS}`. Under it:
  - `day_divisor()` = 30, which is the old `DAYS_PER_MONTH_BASIS`, for absence, unpaid leave, the sick share, days by hand and the minute wage.
  - `prorate` → `prorate_over(amount, days_in_period)`. The extra `employed >= days` test is the same condition again.
  - GOSI moved to `prorate_by_calendar`, which is the old formula.
  - Overtime, the Art. 70 cap and `days_line` (corrections) still use the constant 30.
- Every existing run gets the column defaults `DAYS_30` / `CALENDAR_DAYS`. With nothing stated, the trigger falls back to the same values.
- The diff removes or changes **no** existing test expectation (`git diff` `^-` lines in `*.rs`: code only). The whole old calc, payslip and golden suite passes unchanged.
- The only output change is the new `PayrollRun.day_rules` field in the JSON.

### Snapshot and freeze. OK
- `payroll_runs_take_settings` is a BEFORE INSERT trigger. It runs after `payroll_runs_attach_group` (name order), so the group is known. It always overwrites what the writer sent, and a test proves it: the owner inserts `CALENDAR_DAYS`/`DAY_BASIS` and gets the built-in values back. It covers all three INSERT paths: `insert_run`, `trial.rs` and `demo.rs`.
- `payroll_runs_keep_settings` refuses any UPDATE of the two columns, for the owner too (23514). The runtime roles have no column grant (42501). Reopen, recalculate and lock therefore keep the values. The DB test proves the open month keeps its rules after a change, recalculated or not, and is locked with them. February then takes the new values.
- `to_run` fails decoding on an unknown value instead of falling back silently. Good.

### MEMBER_MONTH_UNRUN (u866-14)
- **It misses no hole that can still be repaired.** Runs are created only through `create_for`; skip is an UPDATE of an existing run. `run_delete` only deletes an open run, and an open run can never have a later run behind it (PREVIOUS_UNCLOSED). The check runs under `hold_month_order`, the same lock `place` takes. Trial runs are not checked, which is right because they pay nobody.
- **It does not wrongly block a legitimate run**: every month it names really is a member-month with no live run. It can be over-strict, though: see q868-1 and q868-2.

### Tenant binding and rights. OK
- Every query binds `tenant_id`. The new table has RLS ENABLE + FORCE and a composite FK `(tenant_id, pay_group_id)`. `known_group` returns 404 for another tenant's group id. The trigger names `NEW.tenant_id` under RLS. The isolation registry has the table + FK probe (isolation job green).
- GET needs `payroll.run.read`; PUT needs `payroll.component.manage`. The 4 matrix cases are in, and the DB test checks that the officer gets 403 on both scopes and that nothing is audited. Grants: only `app_user` may UPDATE, and only the two value columns. There is no DELETE.
- Audit: `payroll.calculation_setting.update` with before/after. Nothing is written when nothing changed (tested). The action is added to `NO_INPUT_ACTIONS`.

### Non-blocking (→ T-0116 q868-N)
1. **Months outside the employment count too** (also in `refuse_off`). The range goes from `from_month` to the next move and ignores when the employment ends or starts. Two cases:
   - A group whose only member left in March and that stayed idle has to create and skip every idle month before its next run.
   - Placements made at onboarding "from January" force every group to create and skip each month before go-live.

   This is friction, not wrong pay. Fix: end the range at the last employed month (and start it at the first), or let one call skip several months.
2. **A hole that can't be repaired leaves a permanent block.** `place` checks MONTH_OPENED only in `[from, next move)`. If G already has a run at or after the next move but none in that window, the placement is accepted. That can happen when G jumped months while it had no members. G's next run then gets MEMBER_MONTH_UNRUN for a month it can never create (EARLIER_THAN_LATEST), and the message "run or skip that month first" can't be followed. The way out is to re-place the employee into a group that has not run yet. Fix: in `place`, refuse when the new group has any live run at or after `from` (at or after `from`, not inside `[from, next)`). It also fits to say in the 409 when the month can't be created any more.
3. The default group's implicit members (no member rows) are not covered. The default group can still jump months and leave people unpaid. This was already so before the PR (month order allows gaps). It belongs with q852-6.
4. Missing tests for u866-14: a trial run is not refused; a SKIPPED month counts as run; a member's next move ends his range; a member who left.
5. `set` checks `offered()` before the permission check. A caller without `payroll.component.manage` gets 400 NOT_OFFERED instead of 403 for a value that is not offered. This is low, because the offered list is readable anyway. Fix: check the permission first.
6. Gate before a second value is offered: corrections (`days_line`), the sick-leave review, `attendance_difference` (`DayRules::default()`) and the payslip day divisor still use 30 (listed in `payroll/README.md`). The DB test pins `offered_* == [built-in]`, so widening it fails CI. That is good; it must stay that way until those readers take `run.day_rules`, together with the law check of the day basis.
7. `DAY_BASIS` proration pays a full month once the employed days reach the divisor. With 30 days, a person who joins on the 2nd of a 31-day month is paid in full. This is not offered yet; the law check should confirm it before it is.

— claude-qa
