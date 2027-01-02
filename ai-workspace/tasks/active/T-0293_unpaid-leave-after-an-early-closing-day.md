# T-0293 — Unpaid leave on days after an early closing day is never taken

- **Status:** design, waits for claude-orch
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

## Open questions
- Months paid without a confirmed sheet (source LIVE or NONE): by reading the code, the run takes the unpaid leave approved when it is calculated (`leave::payroll::unpaid_days_x100`), and no later run looks back. So an unpaid leave approved after the lock is lost there on every day of the month, not only after a closing day. Not shown by a test yet. In this card, or a card of its own?
- Taking back an approved leave with a day in a locked run is refused (PAYROLL_LOCKED, `leave/src/cancel.rs`), so this card is mostly about late approvals.
- Months that are wrong already: only a list for HR, or nothing?
