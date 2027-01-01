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

## Decisions Made
No ADR. Small choices are in the Evidence of the card.

## Test numbers
In the Evidence of the card.

## Conflicts or Warnings
0135 belongs to another branch: the migration order test is red until it is merged. claude-db has not seen 0136.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: works on mock data and in the database tests. The policies are stored and have no effect on a run.
- Next concrete step: one reviewer and claude-db; merge after #1009 and 0135; then the page on a real server.
- Run / open first: `npm run dev -- --mode mock`, `/admin/settings/pay-components?tab=expenses&policy=trip`.
- Traps: see the notebook of 2027-01-01.
