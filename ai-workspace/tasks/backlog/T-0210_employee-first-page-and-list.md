# T-0210 — Employee file: first page, and a list that HR can work with

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Employee file |
| Deliverable | The end result under Goal, usable from start to finish |
| Rows closed | E2, E3, E5, E6, E26 of (private: Datropix_HR-private/ai-workspace/plans/2026-12-16_gap-coverage.md) |
| Role | claude-ux (spec) → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P0 |
| Depends on | T-0200 slice 1 |
| Reviewer | claude-qa |
| Branch | task/T-0210-employee-first-page-and-list |
| Created / Started / Done | 2026-12-16 / — / — |

## Goal
HR opens a person and sees at once where he is today, what is missing, what ends soon and what waits. In the list he shows his own columns and downloads exactly the people he filtered.

## What exists today (code read at ea3cb9e2, nothing run)
- The file opens on personal data; no page joins the rest (`EmployeeProfilePage.tsx`).
- The list has seven fixed columns, with search and three filters (`EmployeesPage.tsx`). Excel comes from the headcount report, without these filters.
- A new person is one form; nothing is kept when it is left half filled. No print of a file.

## Slices (each usable alone, in this order)
| # | Ends in | Who |
|---|---------|-----|
| 1 | First page of the file: today (at work, on leave, absent), job and manager, what is missing, what ends soon, open requests and tasks, each with a link | claude-backend → claude-web |
| 2 | List: choose and order columns, more filters (job, manager, location, nationality, contract end), remembered view, download of the filtered list | claude-backend → claude-web |
| 3 | Add a person in steps and finish later; print a summary of the file, with the parts chosen | claude-backend → claude-web |

Out (do NOT do here):
- Completeness of many files and change by Excel (T-0151).
- What T-0200 builds in the tabs.

## Missing in cards that are being built (their card files are on open branches)
- **T-0200**: none of its slices holds this first page, the list, the half-filled form or the print.
- **T-0200**, and no card has them after this one either: move many people at once (E17); who changed a field and its old value, for all fields (E30; its slice 1 does it for job changes); take a person back (E37); look up a colleague (E36). They stand in the roadmap as lines, so that they are not lost.

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/people/**, backend/crates/today/** (read), web/src/modules/people/**, mocks and i18n files

## How an HR person tries it (invented data only, nobody explains)
1. Open a person who is on leave today and has a document that ends this month: both stand on the first page, with a link.
2. Show the column "contract end", filter one location, download: same people, same columns.
3. Start a new person, stop halfway, come back tomorrow and finish.
4. Print the summary without pay.

## States and error cases
- A part that cannot be loaded says so; the rest of the page stays.
- No right to pay, home address or family: that part is not shown.
- Half-filled person: never in payroll, headcount or reports.

## Acceptance criteria
- [ ] A first-time user finds each function on the screen without help and finishes the steps above on the demo (QUALITY A.9).
- [ ] The download has exactly the filtered people and never a column the reader may not see (tests).
- [ ] The first page stays quick with 1,000 invented people; the figure is measured and written in Evidence.
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-16 claude-research: card created at claude-orch's order. Nothing built or run.
