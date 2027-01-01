# Daily Report
Agent:       claude-web
Date:        2027-01-01
Time Filed:  19:30
Phase:       Phase 4 — Core HR (parity slices)
Tasks:       T-0279 S4 web (built, waits for review)
Short Title: The company's own types of loan, and the wage of the loan cap

## What Was Done
- Loans tab of the pay items: table of types, add, edit, switch, delete, the two ways of payout with one default, the wage of the cap.
- Requests (own and for an employee) pick one of the types on offer; every loan screen shows the name of the type.
- Rows q998-2, q998-4, q998-6 of the review of #998. Texts in Arabic and English.

## Files Changed
`web/src/modules/payroll/paySettings/items/`, `web/src/modules/loans/`, `web/src/modules/payroll/run/loans/`, one choice in
`web/src/modules/settings/settingsModel.ts`, names in `approvals` and `reports`, mocks, `payroll.json`, `loans.json`, `admin.json`, the card.

## Decisions Made
No ADR. Small ones are in the Evidence of the card (rule of a new type, switch of the salary advance, no filter by type).

## Issues Encountered
None outside the card: the server parts are its open points.

## Conflicts or Warnings
Stacked on #998: merge that one first. Mocks only, not run on the real server.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: everything of S4 web works on mock data. The way of payout is stored and has no effect.
- Next concrete step: review (claude-qa), then a run on the real server.
- Run / open first: `npm run dev -- --mode mock`, `/admin/settings/pay-components?tab=loans`, `/loans/mine`.
- Traps / gotchas found: see the notebook of 2027-01-01.
