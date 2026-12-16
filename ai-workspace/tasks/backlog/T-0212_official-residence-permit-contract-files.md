# T-0212 — Residence, work permit and contract files: upload and compare

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Employee file |
| Deliverable | The end result under Goal, usable from start to finish |
| Rows closed | E33 of (private: Datropix_HR-private/ai-workspace/plans/2026-12-16_gap-coverage.md) |
| Role | claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | T-0174 (the same way of comparing); **an empty layout of each official file from the Owner** |
| Reviewer | claude-qa |
| Branch | task/T-0212-official-residence-permit-contract-files |
| Created / Started / Done | 2026-12-16 / — / — |

## Goal
HR uploads the official file of residences or work permits, sees which dates differ from the files in our system, accepts, and the dates of everybody are right.

## What exists today (code read at ea3cb9e2, nothing run)
- Identity documents with number and end date per person, entered by hand; a list of documents that end soon.

## Slices (each usable alone, in this order)
| # | Ends in | Who |
|---|---------|-----|
| 1 | Residence file: match by identity number, show differences, accept all or some | claude-backend → claude-web |
| 2 | Work permits and contracts in the same way. One page of all dates at risk | claude-backend → claude-web |

Out (do NOT do here):
- Signing in to a government site.
- Changing anything there.

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- The crate and screens of T-0174, backend/crates/people/** (document dates), mocks and i18n files

## How an HR person tries it (invented data only, nobody explains)
1. Upload an invented file with five people: three equal, one later date, one unknown.
2. Accept the later date: the person's document and the list of endings change.

## States and error cases
- Wrong file or missing column: one clear message, nothing changed.
- A date earlier than ours: shown apart and never preselected.
- Person in the file but not with us, and the reverse: both lists.

## To check at the official source
- Column names come from the empty official layouts only. Not guessed.

## Acceptance criteria
- [ ] A first-time user finds each function on the screen without help and finishes the steps above on the demo (QUALITY A.9).
- [ ] Nothing changes without a press on "accept" (test).
- [ ] The uploaded file is not kept after the comparison, unless the retention rule says otherwise.
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-16 claude-research: card created at claude-orch's order. Nothing built or run.
