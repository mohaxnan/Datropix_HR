# T-0205 — Leave salary in advance, payslips from a date, list of raises

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Payroll |
| Deliverable | The end result under Goal, usable from start to finish |
| Rows closed | P19, P40, P44, L16 of (private: Datropix_HR-private/ai-workspace/plans/2026-12-16_gap-coverage.md) |
| Role | claude-ux (short spec) → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | Slice 1: T-0203 slice 3, T-0153. Slice 2: T-0173. Slice 3: T-0200 slice 4 |
| Reviewer | claude-qa |
| Branch | task/T-0205-leave-pay-in-advance-and-payslip-delivery |
| Created / Started / Done | 2026-12-16 / — / — |

## Goal
An employee who goes on annual leave has his leave salary before he goes; everyone gets the payslip without asking HR; and HR prints who got a raise, when and why.

## What exists today (code read at ea3cb9e2, nothing run)
- Annual leave is paid inside the normal month.
- The employee opens his payslip himself (`/me/payslips`); nothing is sent.
- Pay changes are in each employee's history only.

## Slices (each usable alone, in this order)
| # | Ends in | Who |
|---|---------|-----|
| 1 | Leave salary in advance: from an approved annual leave, as its own payment; the month then pays only the rest | claude-backend → claude-web |
| 2 | Payslips become visible from a chosen date; a notice with a link, without any amount in the email | claude-backend → claude-web |
| 3 | Report of salary changes: person, from, to, date, reason | claude-backend → claude-web |

Out (do NOT do here):
- A payslip file attached to an email (private data leaves the system): Owner decision first.

## Missing in cards that are being built (their card files are on open branches)
- **T-0198**: prints payslips, does not deliver them or hold them until a date; that is slice 2 here.

- **T-0280 (S3b), for slice 1**: a formula of a pay item can name `VACATION_DAYS` and `DAYS_TYPE`. Every run gives them 0 and WORKING today (`payroll/src/item_rules.rs`, `Worked::new`). Slice 1 supplies the real
  values for a leave paid ahead, takes those days out of `WORKING_DAYS` of the month, and changes the two descriptions (`formula/parts.rs`).

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/payroll/**, backend/crates/leave/** (one read), backend/crates/reports/**, web/src/modules/{payroll,leave,reports,me}/** (their own pages), mocks and i18n files

## How an HR person tries it (invented data only, nobody explains)
1. Approve an annual leave for next month and pay it in advance: the run of that month does not pay those days again.
2. Set the payslips to appear on a date: the employee does not see them one day earlier.
3. Print the raises of the year.

## States and error cases
- Leave cancelled or shortened after the payment: the difference comes back as a line in the next run.
- A raise between payment and leave: the difference is shown, HR decides.

## To check at the official source
- Annual leave wage is due in advance: R-AL-01. How early, and on which wage: UNVERIFIED.

## Acceptance criteria
- [ ] A first-time user finds each function on the screen without help and finishes the steps above on the demo (QUALITY A.9).
- [ ] No leave day is paid twice or not at all, also over a change of month (test).
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-16 claude-research: card created at claude-orch's order. Nothing built or run.
