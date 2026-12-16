# T-0208 — Papers on requests, leave, loans and job changes

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Tasks and requests |
| Deliverable | The end result under Goal, usable from start to finish |
| Rows closed | R6, L7, C5, E16 of (private: Datropix_HR-private/ai-workspace/plans/2026-12-16_gap-coverage.md) |
| Role | claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P0 |
| Depends on | T-0111 F3 merged. Real data needs the real virus scanner (Owner) |
| Reviewer | claude-qa |
| Branch | task/T-0208-papers-on-requests |
| Created / Started / Done | 2026-12-16 / — / — |

## Goal
The employee photographs the medical paper inside the leave request, the approver knows it is there, HR opens it, and it stays with the record.

## What exists today (code read at ea3cb9e2, nothing run)
- The file store and one attachment control for all screens (T-0111 F1, F2). Each module must say who may open its files.
- Request forms have no file field; leave, loans and job changes have no paper.

## Slices (each usable alone, in this order)
| # | Ends in | Who |
|---|---------|-----|
| 1 | File field in the company's own request forms: optional or required, how many | claude-backend → claude-web |
| 2 | Medical paper on leave, with "required after N days" per leave type. Its own narrower right: the manager sees that it is there, HR opens it | claude-backend → claude-web |
| 3 | Signed loan paper; decision on a job or salary change (after T-0200) | claude-backend → claude-web |

Out (do NOT do here):
- Reading a paper by machine.
- Checking the number of a medical paper with the authority.
- Papers of employee documents (T-0200 slice 2) and receipts (T-0150, T-0177).

## Missing in cards that are being built (their card files are on open branches)
- **T-0200**: names files on documents and qualifications; the decision on a move or a raise is slice 3 here.
- **T-0199**: a file as the result of a task stays in its own slice 5.

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/{approvals,leave,loans,people}/** (file owner of each, one slice at a time), web/src/modules/{approvals,leave,loans,people}/**, mocks and i18n files

## How an HR person tries it (invented data only, nobody explains)
1. Add a required file to one of your request types: it cannot be sent without it.
2. Ask for sick leave on a phone and photograph an invented paper.
3. Open it as HR; as the manager you see only that it was attached.

## States and error cases
- Upload broken: the request is kept as written, the file shows "not uploaded".
- Request refused or withdrawn: the paper follows the retention rule, it is not left without an owner.
- File still being checked: the approver sees that, and can wait or decide.

## To check at the official source
- Health data is sensitive personal data; how long medical papers are kept: UNVERIFIED, counsel confirms. Proof of illness: R-SL-03.

## Acceptance criteria
- [ ] A first-time user finds each function on the screen without help and finishes the steps above on the demo (QUALITY A.9).
- [ ] A person without the right cannot open the file, also not with its link (tests per module).
- [ ] A medical paper is never named or opened in notices, logs or exports (test).
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-16 claude-research: card created at claude-orch's order. Nothing built or run.
