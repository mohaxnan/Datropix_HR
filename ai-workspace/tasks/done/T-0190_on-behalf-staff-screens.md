# T-0190 — A request on behalf of an employee opens the staff screen of that employee

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR in shadow mode |
| Deliverable | approvals web follow-up of T-0188 |
| Role | claude-web |
| Owner | claude-web |
| Status | DONE |
| Priority | P1 |
| Depends on | T-0186 / T-0188 web (PR #424, merged) |
| Reviewer | claude-qa |
| Branch | task/T-0190-on-behalf |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / 2026-12-16 |

## Goal
With an employee chosen under "on behalf of an employee", the request picker never opens the user's own page. It opens the staff
screen with that employee chosen and named, or does not offer the type.

## Scope
- In: request picker and direct link, the staff screens of leave, loans and letters opened with `?for=<employee>`, texts, tests.
- Out (do NOT do here): server, contract, `web/src/modules/time`, the missing screens below.

## Files / areas locked
- web/src/modules/approvals/{NewRequestPage,RequestFormPage,onBehalf.test,startsInModule.test}.tsx, ownScreen.ts
- web/src/modules/people/ForChosenEmployee.tsx (new) · web/src/modules/leave/LeaveBalancesPage.tsx
- web/src/modules/loans/{LoansPages,RequestLoanDialog}.tsx, paths.ts · web/src/modules/letters/{LettersPages,RequestLetterDialog}.tsx, paths.ts
- packages/i18n/locales/{ar,en}/{approvals,common,loans,letters}.json

## What the server allows, per type (read in the contract, the module routes and the role defaults)
Every row of the first four also needs `approvals.request.submit_on_behalf` on the employee. By default the HR administrator and the HR
officer hold all of these, the owner holds everything, managers and employees none.

| Type | For another employee | Permission | Staff screen in the web | The picker now opens |
|------|----------------------|------------|-------------------------|----------------------|
| leave | yes, `employee_id` in `POST /v1/leave/requests` | `leave.request.submit_on_behalf` | leave balances, "request leave for them" | `/leave/balances?for=` : that employee's panel |
| attendance_correction | yes, `employee_id` in `POST /v1/time/corrections` | `time.correction.submit_on_behalf` | attendance record of an employee | `/time/attendance?employee=` : that employee's month |
| letter | yes, `employee_id` in `POST /v1/letters` | `letters.letter.request_on_behalf` | employee letters | `/letters/manage?for=` : the request, with the name |
| loan | yes, `employee_id` in `POST /v1/loans` | `loans.loan.request_on_behalf` | loans | `/loans/manage?for=` : the request, with the name |
| loan_change | **no**: 403 for someone else's loan | — (HR changes the loan itself: `loans.loan.manage`) | early settlement only | not offered; a direct link says who can ask |
| eos_settlement | not a request of the employee: HR sends the settlement | `eos.settlement.manage` | settlements | not offered (T-0188) |
| discipline_penalty | not a request of the employee: HR records the violation | `discipline.violation.record` | violations | not offered (T-0188) |
| payroll_run | not about one employee | `payroll.run.manage` | payroll runs | not offered (T-0188) |

Every type the server allows on behalf has a staff screen, so none is hidden for lack of one. A type is hidden when the user lacks its permission.

## Acceptance criteria
- [x] Picker and direct link, per type: with the permission the staff screen of that employee, without it not offered and a sentence; never the own page
- [x] Loan and letter: the employee's name is in the title and in a read-only field, and the request is filed for that employee
- [x] The name cannot be loaded, or no permission: nothing opens, a sentence says why
- [x] Closing or sending takes the employee out of the address, so a reload or Back does not open the request again
- [x] ar + en

## Missing screens (input for the roadmap, not built here)
On behalf of an employee: no screen is missing. Gaps around them:
1. The employee's loan change request: postpone, reschedule, settle (`POST /v1/loans/{id}/change-requests`), and the list of his change requests.
2. HR on a loan: record the payout (`/disburse`), cancel before payout, postpone, reschedule with preview. The contract says that payroll deducts only
   paid-out loans and that early settlement needs one, so a loan approved in the web waits for a step the web cannot do.
3. Loan eligibility preview and the employee's consent (`/v1/loans/preview`, `consent`), loan timeline, statement PDF, summary.
4. Menu: `/loans/manage` is listed for `loans.loan.manage` only; an HR officer may file a loan for someone but does not see the page in the menu
   (the picker now leads there).
5. Extra form fields HR adds to a built-in type have no screen that fills them (b147-1).

## Evidence
- approvals, loans, letters, leave, people, app and time.test: 312 passed (one worker, before merging main, which brought no web source); i18n 32.
  tsc, eslint, stylelint, build and budget clean after the merge.
- Edge, mock mode, Arabic, whole app: the picker's links, the direct link to leave, the leave panel, the loan request and the attendance month at
  1280 px, the letter request at 375 px.
- Seen, not changed: the leave panel's content touches the edge of the panel (no inner space).
- Not tested: the real server and its roles, English by eye, a screen reader, a real phone.

## Log
- 2026-12-16 claude-web: card created, built, in review.
- 2026-12-16 claude-qa: fast lane APPROVE @ 279dadf9 (ci-gate pass), merged locally (--no-ff, noreply); card → done.
  Review `reports/reviews/PR-428_T-0190-web_review.md`; backlog q428-1..3.
