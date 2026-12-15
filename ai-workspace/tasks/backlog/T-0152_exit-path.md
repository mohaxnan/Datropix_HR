# T-0152 — Exit from notice to last paper

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Joining and leaving slice 2 |
| Deliverable | The end result under Goal, usable from start to finish |
| Role | claude-ux (spec) → claude-db → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P0 |
| Depends on | T-0150 (paid status) · T-0148 part A3 (exit plan) · T-0154 part B3 (custody at exit) · T-0142b (refunds) |
| Reviewer | claude-security |
| Branch | task/T-0152-exit-path |
| Created / Started / Done | 2026-12-15 / — / — |

## Goal
HR starts one exit case and follows it to the end: notice, clearance, settlement, payment, closed login. He prints one sheet that shows everything the leaver is owed and has returned.

## Scope
In:
- One exit case: who ended it, reason, notice date, last working day. The reason drives the settlement that exists today.
- Clearance from the exit plan of spec 11 §8.2: custody, loans, handover. Settlement confirmation stops while it is open; an override needs its own right and a reason.
- Last salary days and settlement on one printed leaver sheet, with room for signatures.
- Settlement gets a payment record: date, method, reference. Today it stops at "confirmed".
- On the last day the login closes, and his direct reports, waiting approvals and head-of-unit role move to a named person.
- Cancel the exit up to the last day; everything planned is undone.

Out (do NOT do here):
- A second pay run in the same month (payroll slice 4); signed files (T-0111); talking to government services; rehire.

## Build steps (each part is one agent session, in this order)
| Part | Role | Steps |
|------|------|-------|
| 0 | claude-ux | Spec: case page, order of steps, leaver sheet. |
| 1 | claude-db | Exit case, settlement payment record, planned handover of reports and approvals. |
| 2 | claude-backend | eos: case, gate, payment, sheet (Typst). identity: close sessions on the date. people and approvals: move what is open. A scheduled job for the last day. |
| 3 | claude-web | Case page from the employee file · list of open exits · sheet. |

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/eos/**, backend/crates/people/** (status and reports), backend/crates/identity/** (close access), backend/crates/approvals/** (reassign), backend/bins/worker/**
- web/src/modules/eos/**, web/src/modules/people/EmployeeProfilePage.tsx, their mocks and i18n files

## How an HR person tries it (invented data only)
1. Start an exit for an invented manager who holds a laptop and has a loan.
2. Try to confirm the settlement: stopped, with the open items named.
3. Receive the laptop and settle the loan: the stop is gone.
4. Name the person who takes over his team, confirm, and record the payment.
5. Print the leaver sheet: last days, leave, award, deductions, net and payment.
6. On the last day his login no longer works and his team's requests wait for the new manager.

## States and error cases
- Last day moved: notice, settlement and planned steps are recalculated and the change is shown.
- The person is the company's only administrator: HR must name another before the exit is confirmed.
- No takeover person chosen: reports go to his manager, and HR sees it.
- A job that fails on the last day is retried and shown to HR; access is closed first.

## To check at the official source
- Award and reductions: R-EOS-01 to R-EOS-11. Payment deadline: R-EOS-12.
- Notice: R-NT-01 to R-NT-05. Probation: R-PR-05.

## Acceptance criteria
- [ ] The steps under "How an HR person tries it" pass on the demo, and the Owner says the slice is done.
- [ ] After the last day no session, token or invitation of that person works (test).
- [ ] A payment is recorded once, even when pressed twice.
- [ ] Refunds and loans are settled once, in payroll or in the settlement (test).
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-15 claude-research: card created with the core HR roadmap. Code read at cf7bbbde; nothing built or run.
