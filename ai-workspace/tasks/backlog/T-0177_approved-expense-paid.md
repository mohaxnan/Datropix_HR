# T-0177 — An approved expense is paid with the salary

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Expenses slice 1 |
| Deliverable | The end result under Goal, usable from start to finish |
| Role | claude-ux (short spec) → claude-db → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | T-0170 (company pay names). Receipt files need T-0111 |
| Reviewer | claude-qa |
| Branch | task/T-0177-approved-expense-paid |
| Created / Started / Done | 2026-12-15 / — / — |

## Goal
An employee claims an expense, the manager approves it, and the amount appears by name in the next open pay run and on the payslip. The employee sees where it is until it is paid.

## Scope
In:
- Today the claim is only a request form; nothing happens after approval.
- Claim with several lines: date, category, amount, VAT if any, description.
- Categories owned by the company, with a limit that warns or stops.
- On approval: enters the next open run once, as a repayment and not as wage.
- Or marked paid outside payroll, with date and reference.
- Status for the employee: waiting, approved, in the pay of <month>, paid.
- Addition 2026-12-26: "mark paid outside payroll" is its own right, separate from approving. Each payable item shows a
  pay-run hand-over state (waiting for a run, in the run of <month>, paid, taken out of the run). Payable items may also
  come from an expense report (T-0269) and a trip per-diem (T-0270); this card pays them the same way and stays the only
  place that pays an expense.

Out (do NOT do here):
- Company cards, advances and their settlement, trips, supplier invoices (later, Owner decides); reading receipts by machine.

### First slice (claude-orch, 2027-01-02, from T-0280 S3m-3)
An approved claim makes one entry of the ready addition `ADD_READY_EXPENSE_CLAIM` in the next open run, in the way that item is paid (outside the run
until the company says otherwise). "Marked paid outside payroll, with date and reference" and its own right exist: `payroll::outside_payments`,
`payroll.run.pay_outside`. Missing here: the link from the claim to its entry and the status the employee sees.

## Build steps (each part is one agent session, in this order)
| Part | Role | Steps |
|------|------|-------|
| 0 | claude-ux | Spec: claim form, status line, HR list. |
| 1 | claude-db | Claims, lines, categories and the link to the pay entry. |
| 2 | claude-backend | New crate `expenses` · approval outcome job · one pay entry per claim · outside-payroll payment. |
| 3 | claude-web | Employee's claims · HR list · categories. |

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/expenses/** (new), backend/crates/payroll/** (entry source), backend/crates/approvals/src/templates.rs, backend/bins/worker/**
- web/src/modules/expenses/** (new), web/src/app/App.tsx, web/src/app/layout/NavLinks.tsx, new i18n files

## How an HR person tries it (invented data only)
1. Claim two taxi rides as an employee.
2. Approve as manager: the claim shows "approved, in the pay of <month>".
3. Open the run: one line with the expense name; the social insurance amount has not changed.
4. Lock and record the payment: the claim shows "paid on <date>".
5. Claim above the limit: you see the rule before sending.

## States and error cases
- Run locked between approval and entry: goes to the next open month, and the claim says which.
- Entry removed from the run: the claim returns to "approved, not yet paid".
- Same date and amount claimed twice: a warning to the approver.
- Employee leaves: the unpaid claim is listed in his exit case.

## To check at the official source
- Repayment of costs is not wage for insurance, end-of-service or the deduction cap: UNVERIFIED, confirm at the source.
- VAT recovery is the accountant's matter; we only record the amount.

## Acceptance criteria
- [ ] The steps under "How an HR person tries it" pass on the demo, and the Owner says the slice is done.
- [ ] A claim is paid once, in payroll or outside it, also with jobs retried (test).
- [ ] Addition: a user who may approve but lacks the "mark paid" right cannot mark a claim paid (server test); the hand-over state follows the run.
- [ ] Wage-based calculations give the same result with and without the repayment (test).
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-15 claude-research: card created with the core HR roadmap. Code read at cf7bbbde; nothing built or run.
- 2026-12-26 claude-research (for claude-orch): addition (separate mark-paid right, hand-over state, items from T-0269 and T-0270) from round 3 of the capture read. Docs only; nothing built or run.
