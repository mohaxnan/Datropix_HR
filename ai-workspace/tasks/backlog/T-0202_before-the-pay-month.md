# T-0202 — Before the month starts: data faults in one list, and the next step

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Payroll |
| Deliverable | The end result under Goal, usable from start to finish |
| Rows closed | P22, P36 of (private: Datropix_HR-private/ai-workspace/plans/2026-12-16_gap-coverage.md) |
| Role | claude-ux (short spec) → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0201 (same screens). T-0150 uses the check built here |
| Reviewer | claude-qa |
| Branch | task/T-0202-before-the-pay-month |
| Created / Started / Done | 2026-12-16 / — / — |

## Goal
On the first days of the month HR opens one page: what stops a salary, by name, with a button that opens the place to fix it, and below it the next step of the month.

## What exists today (code read at ea3cb9e2, nothing run)
- Faults such as no IBAN, no identity number or no contract show only after the calculation, per person (`warnings` of a payslip).
- A step bar stands inside each run; no page joins attendance, leave, loans and payroll.

## Slices (each usable alone, in this order)
| # | Ends in | Who |
|---|---------|-----|
| 1 | The check without a calculation: no contract, no IBAN or identity number, contract ended, leave or correction still waiting. By name, with "fix". Count on the payroll page | claude-backend → claude-web |
| 2 | The month on one page: attendance confirmed, requests decided, run calculated, sent, approved, locked; each with who it waits for and one main action | claude-web |

Out (do NOT do here):
- Changing data of many people (T-0151).
- The stop before approval and people missing from the run: T-0150, which calls this same check and does not build a second one.

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/payroll/** (one read), web/src/modules/payroll/**, its mocks and i18n files

## How an HR person tries it (invented data only, nobody explains)
1. Take the IBAN away from one invented employee: he appears in the list before any calculation.
2. Press "fix", add it, come back: he is gone.
3. Open the month page: it names the one thing to do now.

## States and error cases
- A person with several faults stands once, with all of them.
- No fault: the page says the month can start.
- Someone without the right to see bank data sees that it is missing, never the number.

## Acceptance criteria
- [ ] A first-time user finds each function on the screen without help and finishes the steps above on the demo (QUALITY A.9).
- [ ] The list before the calculation and the warnings after it agree for the same data (test).
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-16 claude-research: card created at claude-orch's order. Nothing built or run.
