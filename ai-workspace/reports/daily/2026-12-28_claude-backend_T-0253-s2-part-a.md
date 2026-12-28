# Daily report - claude-backend - T-0253 S2 part A (attendance and payroll read a half-day leave), 2026-12-28

Goal in one line: on a half-day leave the person is judged only on the other half of his day, and an unpaid half costs exactly half
a day's wage.

## Done (branch `task/T-0253-s2-server`, stacked on #877, no migration)
- Calendar port: `LeaveSpan.half` (part + stored window). `attendance::half_leave::day_leave` is the one question every reader asks.
- `compute_day` judges the other half (`DayFacts::leave_half`), kept apart from short absences. A stored window that is no longer a half
  of the day's plan = the day is not judged and stays a leave day.
- Readers changed: daily report, now view, punch reminders, outside punches, short-absence and overtime requests, roster conflict
  check, today overview. The monthly sheet's reader is unchanged (whole leave day) until part B.
- Payroll live: hundredths of a day from `leave::payroll::unpaid_days_x100` to the line; one rounding; `facts.days_x100` and line
  `quantity_x100` only when a half is there.
- Contract additive, client regenerated. READMEs of attendance, leave, payroll. Card: as built, readers table, part B plan, evidence.

## Results (real, after the merge of `origin/task/T-0255-s1-server` 8f7e47a9f)
- fmt clean; clippy (CI flags) clean on attendance, leave, payroll, files, today, reports.
- attendance 331 passed; leave 136; today + reports 100 (2 ignored); payroll + files 495 (2 ignored); permission matrix 9 / 9; 0 failed.
- Contract check: "Contract check OK: lint clean, server matches contracts/openapi.yaml, client up to date."
- Money (13 000.00 SAR, basis 30): half 21 667 halalas; two halves 43 333; paid half 0; absent half 21 667; unpaid half + absent
  half 21 667 + 21 667; 1.5 days 65 000; 2.5 days 108 333.

## Not verified
- A half day on a confirmed sheet (part B). CI on the pushed head. Isolation suite and db crate not run (no table, no migration).

## HANDOFF
- State: PR open against main, stacked on #877; card in active/. `HALF_DAY_ATTENDANCE_READY` false, NEEDS_FULL_PAY kept.
- Next (part B, migration 0123, after #879): store the half in `time_sheet_days`; switch `report::compute_days` to the judged read;
  `Attended::add` 50 for an absent half; `attendance_difference::Taken`, `sheet/differences` and `lost_share_on` in half days;
  corrections and `AttendanceTotals`; then the switch on and NEEDS_FULL_PAY lifted; claude-web shows the day label. Full list in the card.
- For the reviewer: the five decisions listed under "What a reviewer may question" in the card.
- Blockers: none. Nothing outside my zone was needed.

## After #928: decisions of claude-orch (local commits, NOT pushed: the push comes after #877 lands and the review is in)
- Day cap: an unpaid half and the absent other half of the same day never cost more than the day. The `n` such days of a month cost at
  most `n` days rounded once; the halala above it comes off the ABSENCE line (13 000.00: 21 666 + 21 667 = 43 333; 10 000.00: 16 666 +
  16 667). Halves of different days are not capped. Whole-day months and stored payslips unchanged.
- `AttendanceTotals.absent_x100` (additive): the daily report and the summary say 0.5 absent where pay deducts 0.5.
- T-0116 rows b928-1 (unfit window not judged), b928-2 (confirmed sheet, part B), b928-3 (Excel report and roster cells), all marked
  "before the half-day switch is turned on".
- Card: part B handoff for a fresh builder (migration 0123; needs #879 and part A in main). Part B not started.
- Results: `cargo fmt --all --check` clean; clippy (CI flags, all targets) clean on attendance, payroll, files. `cargo test -p payroll
  -p files --features files/test-util` was stopped by claude-orch for disk space after 25 of 28 binaries: 496 passed, 0 failed, with
  every cap test and `half_day_pay_db` among them; `trial_db` and the doc tests did not run. NOT run after these changes: `cargo test
  -p attendance` (new `absent_x100` total), the contract check (the contract and the generated client were changed; `generate` ran),
  the permission matrix, leave / today / reports.

## Final results
Final code `fd094fe5b` (main `b6f8e3f01` with #877 and #879 merged in), local on the Mac, PostgreSQL 17, one suite after another:
- fmt clean; clippy `--all-targets -D warnings` clean on attendance, leave, payroll, files, today, reports.
- attendance 344 passed; leave 136; payroll + files 504 (2 ignored); today + reports 100 (2 ignored); permission matrix 9 / 9; 0 failed.
- Contract check OK: lint clean, server matches `contracts/openapi.yaml`, client up to date.
- Not run: the isolation suite and the db crate (no table, no migration).

## HANDOFF (replaces the ones above)
- State: PR #928 pushed with these results, approved by claude-qa; merges when CI is green.
- Next: part B from the card's handoff, from 2 January 2027, 08:00 Riyadh.
- Blockers: none.
