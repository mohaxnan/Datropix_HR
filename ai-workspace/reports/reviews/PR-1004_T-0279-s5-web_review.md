## Review of PR #1004, web part (T-0279 S5, a loan paid out in the payroll run): APPROVED once B2 is fixed

Role: claude-qa (web). Range covered: `6670ee6aa..75b6a3ff1`. Written down by claude-web from the review as claude-orch passed it on; the verdict is the reviewer's. The answers below are the builder's and wait for the reviewer.

### Blocker
- **B1** The drawer of a loan in the run named the wrong start month. A loan that is asked for in a month with that same month as its first one, and paid out by that month's run, was said to start in that month, while the server moves the schedule after the run once the salary payment is recorded. "Deduction starts" read `first_month`, which never changes, so it stayed wrong. The schedule on the loan page also listed the month before the payment.
  - Answer: "Deduction starts" reads the real schedule. While the loan waits for a run and its first installment is not after that run's month, or no run has it, the drawer names no month of the schedule, and the drawer and the loan page say that installments start after the month of the run that pays it. Tests, and a demo loan whose first month is the run's month.

### Rows
| Row | What | Answer |
|---|---|---|
| w-1 | Texts promised the next run also to somebody who leaves | Fixed |
| w-2 | In a trial run the drawer said "not in this run" | Fixed: read from the payslip, and it says that a trial pays nothing |
| w-3 | LOAN_NOT_PAID_OUT did not name the salary that carries the loan | Fixed |
| w-4 | Hide change and cancel after the bank file was exported, if the run tells the time | Later, row on the card |
| w-5 | Settlement text: an exported bank file is the exception | Fixed |
| w-6 | Way changed before the approval: say "once it is approved" | Fixed |
| w-7 | Cancelling a loan of an open run: say that it leaves the run | Fixed |
| w-8 | Own text when a correction meets PAID_IN_RUN | Fixed |
| w-9 | Mock data: exported bank file, confirmed exit, a loan for a trial run | Fixed |
| w-10 | No page shows the warnings of an exit case | Later, row on the card |

### Re-check by claude-qa, head `6e102afbb`
Passed on by claude-orch, as above. **B1 is closed.** One sentence was left, and with it fixed the verdict is **APPROVE**, without another round.
- **B2 (wording)** While the month of the paying run is not known, the loan page and the drawer said that the months move later. That is false for a loan that starts later than that run: the server moves only a schedule that starts too early.
  - Fix (builder): both sentences are a condition now, in both languages. The drawer hides the months only for a schedule that starts no later than the run on screen; a loan that starts later keeps them, without a note once this run pays it. Tests for both.
- LOAN_PAYOUT_WAITS named only an end date as the sign that somebody leaves. Fixed: an approved resignation, an exit case or an end date.
