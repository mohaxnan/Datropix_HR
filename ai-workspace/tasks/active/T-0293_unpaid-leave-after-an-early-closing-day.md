# T-0293 — Unpaid leave on days after an early closing day is never taken

- **Status:** in progress; written, not compiled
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
- `PayrollLocks::locked_at`, `SheetPorts`, `Known::at_lock`, `late_leave`; `priced_at` and `Stored::against` use the leave at the lock.
- A leave that is paid in full opens nothing. A half day is not seen: a confirmed sheet stores no half yet, and the company switch for half days is refused.
- The runs of the sheet are held while such a day is judged: 409 PAYROLL_BUSY, or the job tries again.

## Found, not solved
- **Months without a confirmed sheet** (source LIVE or NONE), by reading the code: the run takes the unpaid leave approved when it is calculated, and no later run looks back. A leave approved after the lock is lost on every day of the month.
- An undecided difference does not stop a run, but it does stop the confirmation of the next month's sheet (`refuse_open`), as every difference does.
- Opening a locked run again and locking it: the leave is in the run then, and a waiting difference of it is worth 0 until HR closes it.
- Taking back an approved leave with a day in a locked run is refused (PAYROLL_LOCKED), so this is about late approvals.
