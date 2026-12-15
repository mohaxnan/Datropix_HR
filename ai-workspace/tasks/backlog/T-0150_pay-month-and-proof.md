# T-0150 — Payroll slice 2: pay the month and prove it

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Payroll slice 2 |
| Deliverable | The end result under Goal, usable from start to finish |
| Role | claude-ux (spec) → claude-db → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P0 |
| Depends on | T-0168 (tried by the Owner) · T-0169 · Owner answer 1 in the roadmap. Not blocking: T-0148 A3 (the task event), T-0111 (receipt files) |
| Reviewer | claude-qa |
| Branch | task/T-0150-pay-month-and-proof |
| Created / Started / Done | 2026-12-15 / — / — |

## Goal
After a run is locked, HR sees one status beside every name: not paid, paid, returned by the bank, or on hold. Within seconds he can say who has not received this month's pay, and why. The employee sees "paid on <date>" only once it is recorded.

## Scope
In:
- Payment method per employee: bank, cash or cheque, effective from a date; cash and cheque need a reason.
- Check before the run is sent for approval: people with a missing or invalid IBAN or identity number, by name, with a link to fix each one. Today this shows only at bank-file export, without a name.
- Hold one person's whole net pay, with reason and review date; the run goes on for everyone else. Release shows the amount due.
- After lock: mark paid for everyone, for one method, or for one person, with date and reference. History is kept; nothing is overwritten.
- Returned transfer: changes that person only. Correct the IBAN, then record the second payment.
- Payment status on the run page, handover sheet, payslip and previous salaries; a list of unpaid people that prints and exports.
- A separate permission for recording payments. The existing "pay salaries" task closes when all are paid or on hold, not when the run is locked.

Out (do NOT do here):
- Sending money or talking to a bank; the bank's own file layout (slice 5).
- Holding part of a salary; pay groups; corrections after lock (slice 4).
- Uploading receipt images (added when T-0111 exists).

## Build steps (each part is one agent session, in this order)
| Part | Role | Steps |
|------|------|-------|
| 0 | claude-ux | Short spec in specs/ux: status words, run page, hold dialog, unpaid list. |
| 1 | claude-db | Tables for payment method, hold and payment records. A trigger freezes locked runs and payslips, so payments live in their own table. Follow the date / method / reference pattern of loans (migration 0036). |
| 2 | claude-backend | Contract · early check by name · hold and release · record, return, pay again · permission and audit · task rule · status in payslip, handover and history reads. |
| 3 | claude-web | Employee pay tab (method) · check panel and hold on the run page · payment page with filters · employee's own payslip. |

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/payroll/**, backend/crates/reports/** (handover status only), backend/crates/tasks/src/rules.rs, backend/crates/access/** (one permission)
- web/src/modules/payroll/**, web/src/modules/me/** (payslip status), their mocks and i18n files

## How an HR person tries it (invented data only)
1. Remove the IBAN of employee A and calculate the month: A is listed by name before you can send the run for approval.
2. Put employee B on hold with a reason and a review date, then approve and lock.
3. Mark everyone paid by bank with a date and a reference: B stays "on hold".
4. Mark employee C as returned: only C changes. Correct the IBAN and record the new payment.
5. Release B: the amount due appears. Pay B alone.
6. Filter "not paid": the list is empty. Open B's file and payslip: the payment date is there.

## States and error cases
- Run not locked: recording a payment is refused with a clear reason.
- Same person marked paid twice, or two people pressing at once: one record, the second gets a conflict message.
- Net pay of zero: shown as "nothing to pay", never as unpaid.
- Hold still open after its review date: a reminder, never an automatic release.
- No right to record payments: status visible, buttons absent.

## To check at the official source
- When cash or cheque is allowed at all: R-WPS-02. The bank is the default until this is confirmed.
- Payday, late payment and the effect of holding wages: R-WPS-01, R-WPS-03, R-WPS-08, R-DD-04. The hold dialog states that the wage stays due.

## Acceptance criteria
- [ ] The steps under "How an HR person tries it" pass on the demo, and the Owner says the slice is done.
- [ ] Sum of paid, unpaid, returned and held amounts equals the run's net total (test).
- [ ] A locked run, its payslips and its totals never change when a payment is recorded, returned or reversed (test).
- [ ] Without the payment permission: 403; the employee sees only his own status.
- [ ] No IBAN or identity number in logs, notifications or audit text.
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-15 claude-research: card created with the core HR roadmap. Code read at cf7bbbde; nothing built or run.
