# T-0149 — Monthly attendance sheet, confirmed before payroll

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Attendance slice 1 |
| Deliverable | The end result under Goal, usable from start to finish |
| Role | claude-ux (spec) → claude-db → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P0 |
| Depends on | T-0144 (DONE). Part 3 (the payroll gate) waits until T-0150 is merged: same crate |
| Reviewer | claude-qa |
| Branch | task/T-0149-attendance-month-confirmed |
| Created / Started / Done | 2026-12-15 / — / — |

## Goal
At month end HR opens one sheet, clears the exceptions, accepts or refuses the extra hours, and confirms. Payroll then uses exactly that sheet, and no one can change those days without reopening it.

## Scope
In:
- One sheet per legal entity and month: days, absence, lateness, early leave, overtime, corrections still waiting.
- Exceptions first: absent without a reason, missing punch, no shift assigned, correction waiting. Each opens the day to fix.
- Incomplete records (one punch only) count as present today. They now appear as exceptions; nothing is deducted automatically.
- HR accepts or refuses computed overtime per person. Accepted minutes reach payroll; today they are retyped by hand.
- Leave one employee out of confirmation with a reason.
- Confirm: the numbers are stored and the days closed. Reopen with a reason, until the pay run has been reviewed.
- Payroll: a run cannot be sent for approval while the sheet is open, unless the company turns this rule off.
- Attendance keys of T-0157: lateness rounding, deduct only the excess past the grace period.

Out (do NOT do here):
- Overtime and short-absence requests (slice 2); devices and mobile punch (slice 3).
- Any deduction for a missed punch.

## Build steps (each part is one agent session, in this order)
| Part | Role | Steps |
|------|------|-------|
| 0 | claude-ux | Spec: sheet, exceptions, confirmation, reopen. |
| 1 | claude-db | Confirmed month, stored totals per employee, exclusions, overtime decisions. |
| 2 | claude-backend | Attendance: contract · exceptions · overtime decision · confirm / reopen · refuse corrections on closed days · T-0157 attendance keys. Can run beside payroll work. |
| 3 | claude-backend | Payroll: read the confirmed totals · accepted overtime becomes an entry · the gate. After T-0150. |
| 4 | claude-web | Sheet page with filters, bulk decisions, print and Excel · link from the run page. |

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- Part 2: backend/crates/attendance/**, backend/crates/settingshub/** (attendance keys)
- Part 3: backend/crates/payroll/**
- web/src/modules/time/**, web/src/modules/payroll/PayrollRunPage.tsx (one link, after part 3), their mocks and i18n files

## How an HR person tries it (invented data only)
1. Open last month's sheet: the exceptions are on top, with a count.
2. Fix a missing punch from the sheet: it leaves the list.
3. Accept one person's extra hours and refuse another's.
4. Confirm the month, then try to correct a day: refused, with the reason.
5. Calculate payroll: accepted hours appear on the payslip, refused ones do not.
6. Reopen with a reason, change a day and confirm again: payroll asks for recalculation.

## States and error cases
- Month not finished: the sheet opens for reading and cannot be confirmed.
- Exceptions left: the company chooses warn or stop; the default is warn, with the count.
- Pay run already reviewed, approved or locked: no reopening; the page says where to correct instead.
- Employee joined or left mid-month: only his own days count.
- Two people confirming at once: one wins, the other sees who and when.

## To check at the official source
- Deducting absence and lateness: R-DD-05, R-DD-06. A full day for one missed punch stays out unless an official source allows it.
- Overtime needs an assignment, and has yearly limits: R-OT-01 to R-OT-06, R-WH-09.

## Acceptance criteria
- [ ] The steps under "How an HR person tries it" pass on the demo, and the Owner says the slice is done.
- [ ] Payroll built from a confirmed sheet equals the sheet, person by person (test).
- [ ] With the gate off, payroll gives today's result (test).
- [ ] Confirm, reopen, exclude and each overtime decision are audited with who and when.
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-15 claude-research: card created with the core HR roadmap. Code read at cf7bbbde; nothing built or run.
