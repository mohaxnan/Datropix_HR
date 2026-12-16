# T-0207 — Short absence and overtime as requests that reach the salary

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Tasks and requests |
| Deliverable | The end result under Goal, usable from start to finish |
| Rows closed | R20, R21, A20 of (private: Datropix_HR-private/ai-workspace/plans/2026-12-16_gap-coverage.md) |
| Role | claude-ux (spec) → claude-db → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P0 |
| Depends on | T-0149 part 2b (confirmed month); the pay effect: T-0149 part 3 |
| Reviewer | claude-qa |
| Branch | task/T-0207-short-absence-and-overtime-requests |
| Created / Started / Done | 2026-12-16 / — / — |

## Goal
An employee asks to leave two hours early or to work two hours more. His manager answers on the phone. The month sheet knows the answer, so nobody deducts the first or types the second by hand.

## What exists today (code read at ea3cb9e2, nothing run)
- Requests for leave, letters, loans and punch correction, and own request types without any effect on attendance.
- The month sheet shows short hours and extra hours as exceptions, and HR decides on each (`/time/sheet`).

## Slices (each usable alone, in this order)
| # | Ends in | Who |
|---|---------|-----|
| 1 | Short absence: day, from, to, reason; approved = the exception is settled and nothing is deducted. A limit per month that warns or stops | claude-db → claude-backend → claude-web |
| 2 | Overtime, asked before or after the work: day, hours, reason; approved and punched hours stand side by side, and HR accepts in the sheet. Proposed default: the smaller of the two | claude-backend → claude-web |

Out (do NOT do here):
- Overtime turned into leave days.
- Punch by phone.

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/attendance/**, backend/crates/approvals/src/templates.rs (two types), web/src/modules/time/**, web/src/modules/approvals/ownScreen.ts, mocks and i18n files

## How an HR person tries it (invented data only, nobody explains)
1. Ask to leave at 14:00, approve as manager: the day is clean in the month sheet.
2. Ask for three hours of overtime, punch two: the sheet offers two.
3. Ask for more than the month allows: you see the limit before sending.

## States and error cases
- Request after the month is confirmed: it becomes a difference for the next month.
- Overtime on a day off or a holiday: shown as such, with its own rule.
- Refused overtime that was worked: stays visible as worked and not accepted.

## To check at the official source
- Overtime needs a written or electronic order: R-OT-06. Rate, holidays, weekly limit: R-OT-01, R-OT-03, R-OT-04, R-WH-09. Who pays for hours worked without an order: UNVERIFIED; ask before the default above is final.

## Acceptance criteria
- [ ] A first-time user finds each function on the screen without help and finishes the steps above on the demo (QUALITY A.9).
- [ ] An approved short absence is never deducted; a refused one follows the company rule (test).
- [ ] The same hour is never paid twice: from the request and from a typed entry (test).
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-16 claude-research: card created at claude-orch's order. Nothing built or run.
