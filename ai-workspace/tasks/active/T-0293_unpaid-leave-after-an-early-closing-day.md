# T-0293 — Unpaid leave on days after an early closing day is never taken

- **Status:** written, in the final PR #1139 (from #1137, 0497fca9c); approved by reading (q1137-1, -6); clippy clean at cd84afdc3; its tests run first in the CI of #1139
- **Agent role:** claude-backend
- **Found by:** the re-check of T-0288 S2d; the rule is on `main` too

## Goal
The sheet closes on the 25th and the month is paid. An unpaid leave for the 26th to the 28th, approved after the lock, reaches no salary: three days of 6,000.00 are 600.00. The next run or the settlement takes it, once, and everybody can see it.

## Why it happens
The sheet keeps no day after its closing day. `verdict` in `attendance/src/sheet/reconcile.rs` takes a leave on such a day for one the run has already taken from the leave module. That is right only for a leave the run knew.

## Design
1. What was paid of a day without a stored value is the leave in force when his run was locked (`AbsenceCalendar::leave_in_force`), as for a run sent without its sheet.
2. The sheet asks payroll for that time: a new question of `PayrollLocks`, which month of a person was locked when. The attendance module reads no payroll table.
3. `fact_changed` and `judge_later_days` get `PayrollLocks` beside the calendar. Every caller passes it, and no default hides a missing one.
4. His run is not locked yet: nothing changes. The run is calculated again with the leave of today.
5. His run is locked and the leave of the day is another one than at the lock: one difference with the cause LEAVE, measured against that leave. Other facts of the day are judged as today.
6. Once: the day has one difference per version, as every day. A day that `judge_later_days` finds absent and that then becomes a leave changes that difference and opens no second one.
7. The price is the pay of its own month, with the consent rule of every difference. A half day counts half. `priced_at` in `payroll/src/attendance_difference.rs` has the same gap: it takes every leave on a day nobody judged for one already taken, so it would price this one at 0. It must use the leave at the lock there too.
8. Visible without new screens: the differences of the sheet, the open differences, the next run. The settlement warns with ATTENDANCE_DIFFERENCES_OPEN.
9. No migration. Nothing is opened for months of the past by itself.
10. Tests: 600.00 once; a leave the run knew, nothing; absence then leave, one day; half a day; a run not locked; a group with a cut-off day and a legal entity.

## Decided by claude-orch (2027-01-02)
- Nothing is charged or lost by itself: the difference opens, HR decides it with a reason or adds it to a salary. This is how every difference works already (state UNDECIDED), so this kind needs no rule of its own. The one place that opens it is `late_leave` in `attendance/src/sheet/reconcile.rs`.
- The settlement keeps the warning and names the amount. #1127 builds it (`attendance_differences`, one shape, agreed); this branch has only `sum_of_person`. Taking differences there by itself is a row of its own.
- Months without a confirmed sheet, and the list of months that are wrong already: T-0294.
- No exemption from the refusal of the next confirmation, but it names the differences (`difference:<id>`, at most 50).
- Branch of its own on top of #1106, now `task/T-0293-joined-batch-server` on the batch of T-0287 (10586bf81).
- Release: #1127 is not released before this card.

## Built
- `PayrollLocks::leave_taken`, `SheetPorts`, `Known::at_lock`, `late_leave`; `priced_at` and `Stored::against` use the leave that was taken.
- One day of leave is taken by exactly one of the run, a difference or a correction (q1137-1, rule of claude-orch). A day with a difference belongs to it, whatever HR answered (`attendance/src/sheet/taken.rs`): a correction from the data of today and a run that was opened again count the leave the difference is measured against. Who was paid without the sheet is covered too (q1137-2).
- What was taken is the leave at the lock, or at the last standing correction that changed the days of its line, UNPAID_LEAVE or SICK_LEAVE_REDUCED, each for itself (q1137-6). So a day a correction took opens no difference.
- A run that was opened again names the days it leaves alone: `days_left_alone` of `getPayrollRunAttendance`. Web: branch `task/T-0293-days-left-alone-web`, in the attendance panel of the run page (`RunAttendanceBlock.tsx`), per employee the day and the answer, while the list is not empty; not seen on a real server. The words say that the leave of the day changed after the lock and that the run counts the day as it was before (q1146-1, q1146-2): the answer does not say which leave was counted. The contract text of `days_left_alone` has the same gap, for a server builder.
- A leave that is paid in full opens nothing. A half day is not seen: a confirmed sheet stores no half yet, and the company switch for half days is refused.
- The runs of the sheet are held while such a day is judged: 409 PAYROLL_BUSY, or the job tries again.

## Found, not solved
- **Months without a confirmed sheet** (source LIVE or NONE), by reading the code: the run takes the unpaid leave approved when it is calculated, and no later run looks back. A leave approved after the lock is lost on every day of the month.
- An undecided difference does not stop a run, but it does stop the confirmation of the next month's sheet (`refuse_open`), as every difference does.
- A public holiday inside a late leave (q1137-5): the run counts calendar days, the difference skips the holiday, so three days with one holiday cost 400.00 instead of 600.00. In the employee's favour, and the rule of confirmed days.
- A correction that took a late leave and is cancelled as a mistake gives it back. Nothing opens by itself then, until something changes on those days or HR corrects again.
- Open row q1137-7: a correction keeps the time it is written, not the time it read the month. A leave approved in between, less than a second, on a day nobody judges before the month ends looks taken. The start of its transaction is no repair: a leave the correction did see would look untaken.
- A leave that is decided in the very moment a correction of that payslip is stored is refused with PAYROLL_BUSY, and the job tries again.
- Taking back an approved leave with a day in a locked run is refused (PAYROLL_LOCKED), so this is about late approvals.

## Hand-off
- q1146-1 (#1148): the contract said that the run counts no leave on the days of `days_left_alone`. It counts what the difference is measured against, which is another leave when an unpaid leave became sick leave or was taken back. Text only.
- Open: CI of #1139, row q1137-7, the web part of `days_left_alone`, T-0294.
