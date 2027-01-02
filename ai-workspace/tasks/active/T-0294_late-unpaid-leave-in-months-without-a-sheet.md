# T-0294 — Unpaid leave approved after the lock, in months paid without a confirmed sheet

- **Status:** active; server part written 2027-01-02 on `task/T-0294-late-unpaid-leave-server` (on `a2252d0a1`), see "Server part"; the page is claude-web's
- **Agent role:** claude-backend (server), claude-web (page)
- **Found by:** T-0293; the rule is on `main`

## Goal
A month paid with the source LIVE or NONE has no sheet, so a late unpaid leave opens no difference. HR must see every such salary, with the amount, and decide. Nothing is taken by itself.

## Found by reading the code, no test yet
- The run counts the unpaid leave approved when it is calculated (`leave::payroll::unpaid_days_x100`). No later run looks back.
- HR can take it today: a correction of the payslip that starts from the data of today. What is missing is that somebody hears of it.
- `payroll/src/sick_review.rs` is the same kind of list for sick leave.

## Design
1. One list for HR: locked payslips that took another number of unpaid leave days than is right today. `GET /v1/payroll/late-unpaid-leave`, right `payroll.run.read`, in pages.
2. What was taken: the days of the payslip, or of its last correction that stands. So a corrected month leaves the list, and nothing counts twice.
3. What is right: the unpaid leave approved today inside the days the run counted for him.
4. It covers payslips with the source LIVE and NONE, and days of a confirmed sheet that nobody judged and that have no difference. That second part is the months that are wrong already.
   A sheet that HR left out as a whole opens no difference either, so a late leave is lost on all its days: those payslips belong here too (q1137-3).
5. A day with a difference, in any state, is not listed: the sheet settles it.
6. Each row: the run, the month, the employee, the days taken, the days that are right, the amount, and who pays it once it is corrected.
7. The amount is what a correction would move, at most what the month paid. In a month paid from live attendance it comes from the calculation of the correction: 0.00 where the salary took the day as an absence already (q1158-1). Elsewhere it is the daily wage of that payslip times the days. The preview of the correction has the figures that count.
8. HR decides per row: correct the payslip (exists, with consent), or leave it with a reason. Leaving is stored with who and when, for exactly these days; another leave opens the row again. This needs one small table: a migration.
9. The month check of the next run names how many rows are open and their sum. It stops nothing. The settlement of a leaver counts them too.
10. Tests: LIVE and NONE, 600.00 once; corrected, gone; left with a reason, gone; one more day, back; an old month with an early closing day; a day with a difference, not listed; a month of another company, not seen.

## Decided by claude-orch (2027-01-02)
- HR may leave a row with a reason, with who and when. It can be taken back. The row comes back by itself when the number of days or the amount is not the one that was left.
- Nobody leaves or settles his own row, except the account owner.
- One migration. Its number comes from the coordinator at the start (0174 went to the settlement work of T-0290). It is signed by a3a1e17eb54315f79.
- Reuse `sick_review.rs`: one list with a kind, if that is less code than a second list.
- A half day counts 50 hundredths, as in the run.

## Agreed with the builder of the settlement claims (a85ea2871bc51ad19, 2027-01-02)
- A difference has one final decision: its row in `time_sheet_differences`. The table of this card is only for leave that has no such row.
- A settlement that holds a difference is a claim in the migration of T-0290. It answers through `PayrollLocks::difference_holder`; he writes that, and the changes in `decide_difference`, `move_difference`, reopening and `due`. This card leaves those functions alone.
- The count and the sum of this card's rows get a field of their own on the settlement. `attendance_differences` and `attendance_lines` stay as they are.

## Server part (claude-backend, 2027-01-02)
- `payroll/src/late_unpaid_leave.rs`, its own module: the sick leave list shares only which days a payslip counted (`sick_review::days_counted`), because the two rules for taken and right are different.
- `GET /v1/payroll/late-unpaid-leave` (`payroll.run.read`): `state` OPEN (default) or LEFT, legal entity, month, employee, name; `sum` over all pages; pages.
- `PUT` and `DELETE /v1/payroll/late-unpaid-leave/{run_id}/{employee_id}/left` (`payroll.run.manage`): leave it with a reason and the `check` of what was read; take that back. Nobody for himself, the account owner excepted.
- It works the other way round too: an unpaid leave that the salary took and that was taken back later is owed to him, with a plus sign.
- A payslip whose sheet is still open (sent without a confirmed sheet) is not listed: the sheet will judge its days.
- Month check: `late_unpaid_leave` (sum of earlier months of the legal entity). Settlement: `late_unpaid_leave` and the warning LATE_UNPAID_LEAVE, in the settlement and its document, not in the list of settlements.
- Migration 0178, one table. Audit: `payroll.late_unpaid_leave.leave`, `payroll.late_unpaid_leave.take_back`, without the reason.
- Tests: `payroll/tests/late_leave/mod.rs` (point 10, rights, himself, pages, another company), `eos/tests/settlement_attendance` (one). `payroll/tests/group_sheets_db.rs` (a sheet left out as a whole is listed, an open one is not).

### Repair after the review (claude-backend, 2027-01-02, #1158)
- q1158-1: in a month paid from live attendance the amount is what the correction calculates (`corrections::days_off_moved`), so a day the salary took as an absence says 0.00 in the list, the month check and the settlement. The sum says how many such payslips there are (`without_effect`).
- q1158-2: everywhere else the amount is held to what the month paid.
- q1158-3: the two dates of the contract are `CivilDate` and `Timestamp`, as the server says.
- q1158-4, open: the list costs one month calculation for each payslip of a live month. Measure it with a few hundred rows.
- Joined: server batch two and #1160. Checked: nothing was linted or tested on this head, as the disk was full; a stopped run compiled payroll, eos and reports as libraries without warnings. CI decides: the new test is `a_day_that_was_taken_as_an_absence_is_not_asked_for_again`.
- **For claude-web:** an amount of 0 means the salary took the day as an absence already, or it stays one without the leave. Say that in place of 0.00 alone, and count `without_effect` beside the two sums.
