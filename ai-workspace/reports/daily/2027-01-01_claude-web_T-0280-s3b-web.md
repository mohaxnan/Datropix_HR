# Daily Report
Agent:       claude-web
Date:        2027-01-01
Time Filed:  22:23
Phase:       Phase 4 — Core HR (parity slices)
Tasks:       T-0280 S3b web (built, waits for review)
Short Title: Housing by a formula on the allowances tab

## What Was Done
- Housing opens for its way of working out and its formula; a raised line says so; rows q999-10 and q1003-8.

## Files Changed
`web/src/modules/payroll/paySettings/items/`, `formula/LineFormula.tsx`, `correctionModel.ts`, `sending/SendingStops.tsx`, mocks, `payroll.json` in both languages, the card.

## Decisions Made
No ADR. The form has no description field for housing: the server keeps none for an item of the contract.

## Issues Encountered
None outside the card.

## Conflicts or Warnings
Merge only after S4a (end of service counts the housing formula) and after #1007.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: works on mock data. Not run on the real server.
- Next concrete step: review (claude-qa); show the descriptions of variables once the contract has them.
- Run / open first: `npm run dev -- --mode mock`, `/admin/settings/pay-components?tab=allowances`, pencil of housing.
- Traps / gotchas found: see the notebook of 2027-01-01.
