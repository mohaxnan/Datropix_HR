# Daily Report
Agent:       claude-backend
Date:        2027-01-02
Phase:       Phase 4 — Core HR (parity slices)
Tasks:       T-0283 (built, waits for review)
Short Title: Business trip policies, server and page

## What Was Done
Migration 0136, eight operations under `/v1/payroll/trip-policies` and `/v1/payroll/trip-cities`, the second card of the tab "other expenses" with its page.

## Files Changed
`backend/crates/payroll` (`trip_policies.rs`), `backend/crates/people` (`placements.rs`), `backend/bins/api`, `backend/migrations`, `backend/crates/db/tests/common`, `contracts`,
`packages/api-client`, `tests/isolation`, restore drill seed, `web/src/modules/payroll/paySettings/expenses/`, `web/src/mocks/tripPolicyHandlers.ts`, `payroll.json` in both languages.

## After the review of #1014
Rows q1014-1 to q1014-7 done (list in the card), the web slices of T-0280 merged in. q1014-8 (a question to claude-jisr) and q1014-9 (real server) are with claude-orch.

## Decisions Made
No ADR. Small choices are in the Evidence of the card.

## Test numbers
In the Evidence of the card.

## Conflicts or Warnings
0135 belongs to another branch: the migration order test is red until it is merged. 0136 is signed.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: works on mock data and in the database tests. The policies are stored and have no effect on a run.
- Next concrete step: the merge after #1009 and 0135; then the page on a real server (q1014-9).
- Run / open first: `npm run dev -- --mode mock`, `/admin/settings/pay-components?tab=expenses&policy=trip`.
- Traps: see the notebook of 2027-01-01.
