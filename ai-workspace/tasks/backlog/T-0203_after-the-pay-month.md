# T-0203 — After the month: correct, second run, one payment outside the run, close

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Payroll |
| Deliverable | The end result under Goal, usable from start to finish |
| Rows closed | P32, P33, P37, P49 of (private: Datropix_HR-private/ai-workspace/plans/2026-12-16_gap-coverage.md) |
| Role | claude-ux (spec) → claude-db → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0150 (payment lists), T-0198d |
| Reviewer | claude-qa |
| Branch | task/T-0203-after-the-pay-month |
| Created / Started / Done | 2026-12-16 / — / — |

## Goal
A mistake found after the lock is corrected with a paper that shows wrong, right and the difference. Somebody forgotten is paid now. Then HR closes the month, and nothing in it moves any more.

## What exists today (code read at ea3cb9e2, nothing run)
- A locked run and its payslips never change, and this stays so.
- One run per legal entity and month; a second one is refused.
- Legal limits are counted per run, not per month (T-0116, q311-2).
- Attendance of a paid month stays open until the month sheet is confirmed (T-0149); leave has no such closing.

## Slices (each usable alone, in this order)
| # | Ends in | Who |
|---|---------|-----|
| 1 | Correction of one locked payslip: wrong, right, difference, reason, printed paper; paid now or in the next open run. Work days added later say which month they belong to | claude-db → claude-backend → claude-web |
| 2 | A second run in the same month for chosen people; limits counted over the month | claude-backend → claude-web |
| 3 | One payment to one person outside any run, followed until paid, counted in his month | claude-backend → claude-web |
| 4 | Close the month: a check of what is open, then no change to pay, attendance or leave in it; reopen with a reason by a named right | claude-backend → claude-web |

Out (do NOT do here):
- Changing a locked payslip.
- Accounting entry (T-0204).
- Final settlement of a leaver (T-0152).

## Missing in cards that are being built (their card files are on open branches)
- **T-0198d**: as its migration stands, an entry in days does not say which month the days belong to; slice 1 here adds it.

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/payroll/**, backend/crates/reports/** (paper), backend/crates/{attendance,leave}/** (closed month, slice 4), web/src/modules/payroll/**, its mocks and i18n files

## How an HR person tries it (invented data only, nobody explains)
1. Correct one locked payslip by two days: the paper shows the three figures, and the other payslips did not move.
2. Pay it now; next month does not pay it again.
3. Make a second run for two people: the month limit of deductions counts both runs.
4. Close the month and try to change a leave in it: refused, with the reason.

## States and error cases
- Two corrections of one payslip: the second starts from the first.
- Difference against the employee: the deduction limits apply, the rest is carried on.
- Employee already left: the difference goes to his settlement.

## To check at the official source
- Limits of deductions and late wages: R-DD-01, R-DD-02, R-DD-04. How a correction is reported to social insurance and the wage file: UNVERIFIED.

## Acceptance criteria
- [ ] A first-time user finds each function on the screen without help and finishes the steps above on the demo (QUALITY A.9).
- [ ] No correction, second run or outside payment is ever paid twice (test).
- [ ] The limits of a month hold over all its runs (test, closes q311-2).
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-16 claude-research: card created at claude-orch's order. Nothing built or run.
