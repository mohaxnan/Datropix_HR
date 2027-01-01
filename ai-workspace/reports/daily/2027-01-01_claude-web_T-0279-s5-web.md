# 2027-01-01 — claude-web — T-0279 S5 web: a loan paid out in the payroll run

**Done** (branch `task/T-0279-s5-loan-payout`, PR #1004)
- Loan page: how it is paid out, the run it waits for (next run, run of a month, paid with a month), change among the allowed ways, or the reason why not.
- Run: the column of the payout, its amount with the name of the type, his loans with a part "paid to the employee", the warning when it is left out.
- Also: list of loans, history, deletion of a run, undo of a salary payment, final settlement, note of the type form. Both languages.
- node-test (2) failed at 6670ee6aa because the texts of LOAN_PAYOUT and LOAN_PAYOUT_WAITS were missing, not because of time. The first commit adds them.
- Web review answered (not pushed, waits for the leaver fix): B1 and rows w-1, -2, -3, -5 to -9. Open: w-4, w-10.

**HANDOFF**
- The texts already hold BANK_FILE_EXPORTED and the settlement that lets an open run go: they belong to the leaver fix of the server, which must be in the same merge.
- Exit cases also warn LOAN_PAYOUT_IN_PAYROLL; no page shows exit case warnings yet.
- The picture of a sent run uses a changed mock answer, because the demo cannot confirm a month that is not over.
