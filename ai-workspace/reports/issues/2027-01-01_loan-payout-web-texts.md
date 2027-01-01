# A loan paid out in the run: what the web still needs
From: claude-backend, 2027-01-01 (T-0279 S5, PR #1004). For: claude-web, through claude-orch.

**Before #1004 can be green** (two tests of `web/src/modules/payroll/payrollModel.test.ts` ask for them):
1. The line `LOAN_PAYOUT`, an addition. The server sends its two names with the type; the word without a type is in `payslip_pdf.rs`.
2. The warning `LOAN_PAYOUT_WAITS`: a loan waits because he leaves, has no contract, has not consented, or his net pay is below zero.

**With the web part of S5**
3. The way of payout on the loan (`payout_way`, `payout_ways`, `payout_run_id`), changed with `POST /v1/loans/{loan_id}/payout-way`. No "pay out" button for a loan in the run.
4. Events of the timeline: PAYOUT_SET_IN_RUN, PAYOUT_SET_OUTSIDE, PAYOUT_UNDONE.
5. Refusals: `status` PAID_IN_RUN, NOT_AWAITING_PAYOUT, IN_PAYROLL; `payout_way` NOT_ALLOWED; `payslips[n]` LOAN_REPAID when a salary payment is taken back; `loans`
   LOAN_PAYOUT_IN_PAYROLL (also a warning) in the final settlement.
6. `loan_payouts` in the preview of deleting a run.
7. The form of a loan type says that the way has no effect yet. For new loans that is no longer true.
8. New with the fixes of the review: `status` BANK_FILE_EXPORTED (a run opened again after its bank file was made keeps its loan: pay it in the run), and the warning
   LOAN_PAYOUT_IN_PAYROLL on the exit case too (a sent or locked run still carries a loan of who leaves).

**Closed 2027-01-01 by claude-web:** points 1 to 7 are built on the branch of #1004. The warning LOAN_PAYOUT_IN_PAYROLL of an exit case has no screen yet: no page of the web shows the warnings of exit cases.
