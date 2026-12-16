# T-0206 — All requests of the company: find, remind, decide for an absent approver

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Tasks and requests |
| Deliverable | The end result under Goal, usable from start to finish |
| Rows closed | R4, R11, R12, R13, R32 of (private: Datropix_HR-private/ai-workspace/plans/2026-12-16_gap-coverage.md) |
| Role | claude-ux (short spec) → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P0 |
| Depends on | — |
| Reviewer | claude-qa |
| Branch | task/T-0206-all-requests-of-the-company |
| Created / Started / Done | 2026-12-16 / — / — |

## Goal
An employee asks "where is my request?" and HR answers in ten seconds: finds it, sees whom it waits for, reminds him, or lets it go on when he is away.

## What exists today (code read at ea3cb9e2, nothing run)
- Lists of own requests, of what waits for the reader and of his own decisions (`/v1/approvals/requests`, `/inbox`, `/history`). No list of everybody's requests.
- A late step can be passed on by itself; a person can hand over his approvals beforehand (delegation).
- HR gets an alert that an approval is late; nobody can remind the approver on demand.

## Slices (each usable alone, in this order)
| # | Ends in | Who |
|---|---------|-----|
| 1 | List of all requests the reader may see: person, type, state, waiting for, since when; search, filters, Excel | claude-backend → claude-web |
| 2 | Remind the approver: by a press (at most once a day per request), and by itself before the time limit, days set by the company (key of T-0157). Print one request with its decisions | claude-backend → claude-web |
| 3 | Approver away without a delegation: give this step to another person, or decide in his place, with a reason; both names stay on the request and both are told | claude-backend → claude-web |

Out (do NOT do here):
- Changing the steps of a request type (the designer exists).
- Closing a request by itself after weeks.

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/approvals/**, backend/crates/alerts/** (one notice), web/src/modules/approvals/**, web/src/app/{routePermissions.ts,layout/NavLinks.tsx}, mocks and i18n files

## How an HR person tries it (invented data only, nobody explains)
1. Search the name of an employee: all his requests, with whom each waits for.
2. Press "remind": the approver has a notice; a second press today says it was already sent.
3. Give the step to another manager with a reason: he decides, and the request shows both names.
4. Print the request.

## States and error cases
- HR may not decide a request about himself, also not in somebody's place.
- Payroll runs and loans keep their rule that the sender never approves.
- The approver decides at the same moment: one decision counts, the second person sees it.

## Acceptance criteria
- [ ] A first-time user finds each function on the screen without help and finishes the steps above on the demo (QUALITY A.9).
- [ ] The list never shows a request outside the reader's reach, nor facts of pay without the pay right (tests).
- [ ] Every decision in place of another is in the audit log with both people and the reason (test).
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-16 claude-research: card created at claude-orch's order. Nothing built or run.
