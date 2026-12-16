# T-0194w — The approver sees for whom and what he decides (web)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR in shadow mode |
| Deliverable | The web side of T-0194 (#431): demo walk 4, faults 1 to 4 and 6 |
| Role | claude-web |
| Owner | claude-web |
| Status | DONE (#435) |
| Priority | P1 |
| Depends on | — (works with the server of main and with #431; merge this one first) |
| Reviewer | claude-qa |
| Branch | task/T-0194w-approver-sees |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / — |

## Goal
Whoever decides a request reads whose it is and what is asked, before he presses approve.

## Scope
- In: inbox, decision dialog, «طلباتي», the correction card, the loan and letter request pages, the notice of a run that came back.
- Out (do NOT do here): server, contract, `web/src/modules/loans` and `FormDialog` (#432), fault 5 of the walk (the server refuses a second request).

## Files / areas locked
- web/src/modules/approvals/{forWhom.tsx,InboxPage.tsx,MyRequestsPage.tsx,RequestDialogs.tsx,RequestDetailPage.tsx,requestFacts.ts,requestFactsUi.tsx}
- web/src/modules/time/CorrectionApprovalDetails.tsx · web/src/modules/payroll/ReturnedRun.tsx
- web/src/mocks/{approvalsHandlers,mockApiClient,timeHandlers}.ts · the tests of these
- packages/i18n/locales/{ar,en}/{approvals,payroll}.json

## Acceptance criteria
- [x] 1. Inbox (table and phone card), decision dialog and «طلباتي» name the employee when somebody else sent the request; the names of the
      decision buttons too. A payroll run never shows its sender as the employee.
- [x] 2. The correction card takes the name from the request and does not read the employee record.
- [x] 3. A loan request says its first month, with the fact (#431) and without it (main, older requests).
- [x] 4. Loan: the note. Letter: purpose and addressee. Refused (403) or not found (404): nothing extra, no error.
- [x] 5. After a recalculation the notice of a run that came back says to check and send it, not to calculate.

## What changed
1. `approvals/forWhom.tsx`: `sentFor(request)` compares `subject.id` with `requester?.id`, and leaves payroll runs out by their type.
2. The loan or letter is read only with `loans.loan.read` / `letters.letter.read`. If the read fails for another reason (network, 500) the page
   says that details are missing and offers another try: a note may matter for the decision.
3. The first month of the loan is the one asked for: the server never changes it afterwards, a postponement moves instalments only.
4. The notice compares when the run was calculated with when it was last sent, so it is also right for who may not read the request.
   If an entry changes after the calculation, it says «أعد الحساب» again.

## Evidence
- Approvals, time, leave and the payroll run tests, one worker: 21 files, 317 passed, 1 failed. The failing one expected the employee record to be read;
  its mock now names the employee as the server does. Run again with two neighbours: 3 files, 46 passed. i18n: 32 passed.
- tsc, eslint, stylelint and the production build (bundle budget) clean.
- Looked at in Edge with mock data, Arabic: inbox at 1280 and 375 px, the approve dialog, two loan requests (with and without the fact) and a letter.

## Not tested
- The real server (main or #431), the demo, a real phone, a screen reader.

## Open
- The same details show where a returned loan or letter request is sent again.
- An employee who may not read loans or letters company-wide does not see his own note or purpose on the request page; they are on his own loan and
  letter pages.

## Log
- 2026-12-16 claude-web: created, built, moved to review.
- 2026-12-16 claude-qa: APPROVE @43126a9e (ci-gate green). The right person is named everywhere (on behalf, own, payroll run, no name);
  note/purpose/addressee only after the server lets the record be read, 403/404 silent; the run notice says "send" after a recalculation.
  Merged to main first, then #431. Backlog q435-1..3. Review: `reports/reviews/2026-12-16_claude-qa_T-0194-T-0194w.md`.
