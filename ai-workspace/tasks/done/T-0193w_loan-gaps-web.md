# T-0193w — Loans on the web: one early payment, figures before the payout, what the approver sees

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR in shadow mode |
| Deliverable | Web side of T-0193 (PR #434); follows W1 of T-0154 (PR #432) |
| Role | claude-web |
| Owner | claude-web |
| Status | DONE (claude-qa APPROVE, merged 2026-12-16; ai-workspace/reports/reviews/2026-12-16_claude-qa_PR-434-439_T-0193.md) |
| Priority | P1 |
| Depends on | T-0193 (PR #434) |
| Reviewer | claude-qa |
| Branch | task/T-0193w-loan-gaps (stacked on task/T-0193-loan-gaps: needs its generated client types) |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / 2026-12-16 |

## Goal
Money that was not paid out is not shown as owed, the approver reads what a loan change asks, and a refused early payment says what to do.

## Scope
- In: the six points «For the web» of card T-0193; q432-3, q432-4, q432-7 of T-0116 (files touched here anyway).
- Out: server, contract, migrations; G3, G4, G5, G6, G7, G8.

## Files / areas locked
- web/src/modules/loans/** · web/src/modules/reports/{LoansReportPage.tsx,reports.test.tsx}
- web/src/modules/approvals/{requestFacts.ts,requestFactsUi.tsx,requestFacts.test.tsx}
- web/src/mocks/{loansRules,loansHandlers,reportsHandlers}.ts · packages/i18n/locales/{ar,en}/{loans,reports,approvals}.json

## What changed
1. **Early payment.** Every early-settlement button already sends the id of the approved request, and only after the requests have loaded (#432). New:
   the sentence for `APPROVED_REQUEST_OPEN` (the payment belongs to the approved request; the dialog reads it and the next save goes to it) and for the
   outcome `PAID_MEANWHILE`. «Not approved any more» is now said for `NOT_APPROVED` only. The employee is not offered a second early payment while an
   approved one waits, and the sentence for `PENDING_REQUEST` covers that case.
2. **Before the payout.** The loan page shows «المبلغ المطلوب صرفه» in place of the outstanding amount; the lists show it under a dash; the totals have a
   row of their own. The loans report has a tile and a column, only when the server gives the figure. The sentence that the total includes these loans is gone.
   The message after a part payment uses `loan.in_payroll`, which is the same figure as `left_in_payroll` after T-0193 and is right on the older server too.
3. **Facts of a loan change**: months, amounts, new plan, early payment and its effect, the day. A request from before T-0193 shows its kind as today.
4. **From T-0116**: nothing is offered when the web cannot tell whose loan it is, with a retry (q432-3); reference and note are counted in characters as
   on the server (q432-4); a line says why saving waits while the requests are read again (q432-7). q432-5 is closed by T-0193. q432-6 needs no change:
   the sentence is shown only with `onRecord`, which is given only when early settlement applies to the loan.

## With either server
The new fields are optional. With the server of main: the amount to pay out comes from `outstanding`; the totals row says «ضمن المتبقي» (in the total above),
because that server counts it there; the report looks as before. Drop the fallbacks (`toPayOut`, `col.inOutstanding`) once T-0193 is deployed everywhere.

## Acceptance criteria
- [x] Both refusals and the new outcome have their own sentence, ar and en
- [x] The amount to pay out has its own figure on the loan, in the lists, in the totals and in the report, and reads well without the new fields
- [x] The approver reads the facts of each kind of loan change
- [x] Mocks follow the rules of T-0193

## Evidence
- Local, one worker: loans, reports, end of service and request facts 170 passed (before the merge with #435); request facts, sent-for, resubmit and
  reports 103 passed after it; i18n 32 passed. tsc, eslint (whole web), production build, built-css check and bundle budget clean.
- Tests cover: both servers for the lists and the report, `APPROVED_REQUEST_OPEN`, `PAID_MEANWHILE`, each kind of facts, the failed owner check.
- Not tested: a real server (mock data only); the screens were NOT looked at in a browser (too little free memory beside the running demo);
  the line «reading the requests» has no test of its own; the loan page alone on the older server (its amount rule is tested through the list).

## Merge order
#434 first, then this one, together. This branch contains the two commits of #434; until that is merged the PR also lists its files.

## Log
- 2026-12-16 claude-web: card created, built, moved to review.
