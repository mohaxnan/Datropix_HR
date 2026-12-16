# T-0215 — Reports: the year in charts, requests, sent each month

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Reports |
| Deliverable | The end result under Goal, usable from start to finish |
| Rows closed | X5, X6, X7 of (private: Datropix_HR-private/ai-workspace/plans/2026-12-16_gap-coverage.md) |
| Role | claude-ux (short spec) → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | T-0175. Sending: T-0173. Requests: T-0206 |
| Reviewer | claude-qa |
| Branch | task/T-0215-reports-charts-and-schedule |
| Created / Started / Done | 2026-12-16 / — / — |

## Goal
The manager opens one page and sees joiners, leavers, absence and cost over the months. HR reads where requests get stuck. On the first of the month the report is there without asking.

## What exists today (code read at ea3cb9e2, nothing run)
- Eight reports as tables with Excel (`/reports`); no charts and none about requests or tasks. Custody comes with T-0175.

## Slices (each usable alone, in this order)
| # | Ends in | Who |
|---|---------|-----|
| 1 | Page of the year: headcount, joiners and leavers, absence, cost by month; press a point to see the people | claude-backend → claude-web |
| 2 | Report of requests: number, time to a decision, where they wait. Tasks use the figures page of T-0209 | claude-backend → claude-web |
| 3 | A saved report ready each month: a notice with a link, no data in the email; only for people who may open it | claude-backend → claude-web |

Out (do NOT do here):
- A free report builder over all areas.
- Own formulas.

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/reports/**, backend/bins/worker/** (schedule), web/src/modules/reports/**, mocks and i18n files

## How an HR person tries it (invented data only, nobody explains)
1. Open the year: press the leavers of March and read their names.
2. See at which step requests of one type wait longest.
3. Schedule a saved report: next month a notice brings you to it.

## States and error cases
- Few people in a group: cost is not shown where it would give away one salary.
- The person lost the right: nothing is sent, and the owner of the schedule is told.

## Acceptance criteria
- [ ] A first-time user finds each function on the screen without help and finishes the steps above on the demo (QUALITY A.9).
- [ ] Every figure of a chart equals the table behind it (test).
- [ ] Charts are readable without colour, and the table is one press away.
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-16 claude-research: card created at claude-orch's order. Nothing built or run.
