# Daily Report
Agent:       claude-web
Date:        2027-01-01
Time Filed:  20:29
Phase:       Phase 4 — Core HR (parity slices)
Tasks:       T-0282 (built, waits for review)
Short Title: Annual ticket policy, server and page

## What Was Done
- Migration 0133, three operations under `/v1/payroll/ticket-policy`, the fifth tab "other expenses" of the pay items page.

## Files Changed
`backend/crates/payroll` (`ticket_policy.rs`), `backend/crates/people` (`active_by_nationality`), `backend/bins/api`, `backend/migrations`, `contracts`,
`tests/isolation`, restore drill seed, `web/src/modules/payroll/paySettings/expenses/`, `payroll.json` in both languages, the card.

## Decisions Made
No ADR. Small choices are in the Evidence of the card.

## Issues Encountered
The audit drops values that did not change, so a changed cost did not say its nationality. Found by the test, fixed.

## Conflicts or Warnings
0131 and 0132 belong to open branches: the migration order test is red until they are merged. claude-db signed 0133 off (PR #1005).

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: works on mock data and in the database tests. The policy is stored and has no effect on a run.
- Review: approved at 89bab3a0e, rows q1005-1 to -3 fixed.
- Next concrete step: merge main in after #999 and #1004, then a run on the real server; then T-0283 on the same tab.
- Run / open first: `npm run dev -- --mode mock`, `/admin/settings/pay-components?tab=expenses`.
- Traps / gotchas found: see the notebook of 2027-01-01.
