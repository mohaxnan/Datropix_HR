# T-0204 — For the bank and the accountant: own bank layout, balanced entry, why the total changed

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Payroll |
| Deliverable | The end result under Goal, usable from start to finish |
| Rows closed | P21, P29, P47 of (private: Datropix_HR-private/ai-workspace/plans/2026-12-16_gap-coverage.md) |
| Role | claude-ux (short spec) → claude-db → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0150; slices 2 and 3 need **empty templates from the Owner** (bank, accountant); cost centres: T-0200 slice 3 |
| Reviewer | claude-qa |
| Branch | task/T-0204-bank-and-accountant |
| Created / Started / Done | 2026-12-16 / — / — |

## Goal
The bank takes the file without a change by hand, the accountant receives a balanced entry, and the manager reads by name why this month costs more than the last.

## What exists today (code read at ea3cb9e2, nothing run)
- A wage protection file in one fixed layout (`/v1/payroll/runs/{run_id}/wps-file`; open point b121-4 in T-0116).
- A comparison with last month per person, with the difference only.

## Slices (each usable alone, in this order)
| # | Ends in | Who |
|---|---------|-----|
| 1 | Why the total changed: joined, left, raise, leave, overtime, deduction, loan; each reason with names and sum, and the sums give the whole difference | claude-backend → claude-web |
| 2 | File in the bank's layout, chosen per legal entity | claude-backend → claude-web |
| 3 | Accounting entry as Excel: accounts per item, by cost centre, debit equals credit | claude-db → claude-backend → claude-web |

Out (do NOT do here):
- Sending money or files to a bank by itself.
- A live link to an accounting system (Owner decision).

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/payroll/**, backend/crates/reports/**, web/src/modules/payroll/**, web/src/modules/settings/** (one page), mocks and i18n files

## How an HR person tries it (invented data only, nobody explains)
1. Open a month with one joiner and one raise: both are named and the sums close.
2. Choose the bank layout for one company and download.
3. Give accounts to the pay items and download the entry: both sides are equal.

## States and error cases
- An item without an account: the entry is not made, the item is named.
- A person without a cost centre: shown under "not assigned", never hidden.

## To check at the official source
- The layout comes from the bank's own template, the official wage file from its official description. Neither is guessed.

## Acceptance criteria
- [ ] A first-time user finds each function on the screen without help and finishes the steps above on the demo (QUALITY A.9).
- [ ] The reasons add up to the total difference to the halala (test).
- [ ] The entry balances for every run of the test set (test).
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-16 claude-research: card created at claude-orch's order. Nothing built or run.
