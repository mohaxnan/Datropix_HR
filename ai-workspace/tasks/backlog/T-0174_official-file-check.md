# T-0174 — Compare our files with the official subscriber file

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Compliance slice 1 |
| Deliverable | The end result under Goal, usable from start to finish |
| Role | claude-research (file format) → claude-ux → claude-db → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0151 and T-0179 merged · the empty layout of the official file |
| Reviewer | claude-security |
| Branch | task/T-0174-official-file-check |
| Created / Started / Done | 2026-12-15 / — / — |

## Goal
HR uploads the subscriber file he downloads from the social insurance site and gets a list by name: who is missing on either side, and whose wage, date or number differs.

## Scope
In:
- Upload, read in memory, compare; the differences are kept, the uploaded file is not.
- Matching by identity number; unmatched rows on both sides.
- Differences: insured wage against contract, joining date, nationality, scheme, and people who left but are still insured.
- Each line: our value, their value, where to correct it. Mark as corrected, or accepted with a reason.
- Next upload shows what was closed and what is new. Print and Excel.
- Addition 2026-12-26: the file is uploaded per establishment (each commercial registration has its own last upload and
  its own differences). The compare runs as a background job; the page shows its state (waiting, running, done, failed
  with the reason) and refreshes by itself. A first-run guide lists, per establishment, which official files to upload:
  the social insurance file here, the residence and work permit files when T-0212 exists.
- The difference lines this card keeps are the input of the compliance issues board (T-0271); keep them in a shape that
  card can read (source file, establishment, employee, kind, our value, their value).

Out (do NOT do here):
- Connecting to a government site, storing its password, or changing anything there; other official files (T-0212);
  the issues board with severity, dismiss reasons and score (T-0271).

## Build steps (each part is one agent session, in this order)
| Part | Role | Steps |
|------|------|-------|
| 0 | claude-research | Verify the columns of the current official file at the source; write them in knowledge with date. |
| 1 | claude-ux | Spec: upload, list, line actions. |
| 2 | claude-db | Check and difference tables. |
| 3 | claude-backend | New crate `compliance`: reader, matcher, actions. |
| 4 | claude-web | New module and menu entry by permission. |

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/compliance/** (new), backend/bins/api/** (routes)
- web/src/modules/compliance/** (new), web/src/app/App.tsx, web/src/app/layout/NavLinks.tsx, new i18n files

## How an HR person tries it (invented data only)
1. Upload the invented file: you see matched, different and missing counts.
2. Open a wage difference: both values are there, with a link to the contract.
3. Accept one difference with a reason and correct another.
4. Upload again: the corrected one is gone, the accepted one is under "accepted".
5. Print the list that is still open.

## States and error cases
- Unknown columns or another file: refused, with the expected columns named.
- Employee without an identity number: listed apart as "cannot compare".
- File older than the last one: warns before comparing.
- No differences: says so, with the date and the number of people checked.

## To check at the official source
- Insured wage and its limits: R-GO-06, R-GO-07. Deadlines for adding and removing people: UNVERIFIED.
- The official file's columns: UNVERIFIED until step 0 is done.

## Acceptance criteria
- [ ] The steps under "How an HR person tries it" pass on the demo, and the Owner says the slice is done.
- [ ] The uploaded file is not on disk or in the database after the check (test).
- [ ] Addition: two establishments keep separate last uploads and differences; a failed background compare shows its reason and keeps the previous result.
- [ ] Identity numbers are masked in the list unless the user has the right to see them.
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-15 claude-research: card created with the core HR roadmap. Code read at cf7bbbde; nothing built or run.
- 2026-12-26 claude-research (for claude-orch): addition (upload per establishment, background check with visible state, first-run guide; issues board = T-0271) from round 3 of the capture read. Docs only; nothing built or run.
