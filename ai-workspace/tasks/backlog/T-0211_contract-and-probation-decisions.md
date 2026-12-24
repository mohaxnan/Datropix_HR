# T-0211 — Contract end and probation end: decided before the date

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Employee file |
| Deliverable | The end result under Goal, usable from start to finish |
| Rows closed | E20, E21 of (private: Datropix_HR-private/ai-workspace/plans/2026-12-16_gap-coverage.md) |
| Role | claude-research (law check) → claude-ux (short spec) → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0200 slice 1. Ending opens an exit case only when T-0152 exists. Takes the probation key of T-0157 |
| Reviewer | claude-qa |
| Branch | task/T-0211-contract-and-probation-decisions |
| Created / Started / Done | 2026-12-16 / — / — |

## Goal
HR has one list of people on whom a decision is due, decides for each (renew, confirm, extend, end), prints the paper, and nobody passes a date unnoticed.

## What exists today (code read at ea3cb9e2, nothing run)
- Contract and probation end dates are stored; alerts say a date is near, and the home page reads contracts that end (`/v1/today/contracts`).
- No decision can be recorded; renewing means adding a new contract by hand.

## Slices (each usable alone, in this order)
| # | Ends in | Who |
|---|---------|-----|
| 1 | One list: who, which date, days left, manager's opinion. Decision with reason and paper; renewal makes the next contract | claude-backend → claude-web |
| 2 | Company values: days before the date, who is asked first; the manager is asked by a task | claude-backend → claude-web |
| 3 | Other contract kinds (part time, supplied by another company, seasonal), after the law check | claude-research → claude-backend → claude-web |
| 4 | Added 2026-12-25 — contract history on the file: one row per contract with its period; a renewal reminder the company sets per contract (for example 60 or 90 days before the end); the recorded term "renews by itself" (it changes what the list asks: confirm or decide; the system still renews nothing alone); a mark "may become open-ended" as the law check says; the document template it was made from and its file | claude-backend → claude-web |

Out (do NOT do here):
- Renewal without a person deciding.
- Talking to the official contract platform.

## Missing in cards that are being built (their card files are on open branches)
- **T-0200**: names both as "missing, waits" and has no slice for them.

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/people/**, backend/crates/letters/** (two papers), web/src/modules/people/**, web/src/modules/home/** (one card), mocks and i18n files

## How an HR person tries it (invented data only, nobody explains)
1. Open the list: three invented people with a date in the next 60 days.
2. Confirm one after probation and print the paper.
3. Renew one for a year with the same pay.
4. Decide that one ends: you are led to the next step.

## States and error cases
- Date passed without a decision: the person stays on top, marked late; the system decides nothing.
- Sick days or holidays move the end of probation: the list shows the moved date and why.
- Extension beyond the legal limit: refused, with the rule.

## To check at the official source
- Probation: R-PR-01 to R-PR-06. When a fixed contract becomes open-ended, notice of no renewal, part-time and supplied workers: UNVERIFIED, check first.

## Acceptance criteria
- [ ] A first-time user finds each function on the screen without help and finishes the steps above on the demo (QUALITY A.9).
- [ ] The end of probation is calculated as R-PR-01 and R-PR-03 say, with table tests and sources.
- [ ] Slice 4 (added 2026-12-25): a renewal adds a row and keeps the old one unchanged; the reminder fires on the day set on that contract; a contract marked "renews by itself" still needs a person's confirmation before a new row exists.
- [ ] No date in the window is missing from the list (test).
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-16 claude-research: card created at claude-orch's order. Nothing built or run.
- 2026-12-25 claude-research (for claude-orch): slice 4 (contract history rows, reminder per contract) added from the deep read of 2026-12-25. evidence: private repo, indexed in its README.md. Docs only; nothing built or run.
