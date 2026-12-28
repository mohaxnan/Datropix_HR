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
