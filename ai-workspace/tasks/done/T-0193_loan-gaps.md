# T-0193 — Server gaps of loans: one early payment, figures before the payout, what the approver sees

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR in shadow mode |
| Deliverable | Gaps G1–G8 of card T-0154 (loan screens, PR #432) and the review comment there |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE (claude-qa APPROVE, merged 2026-12-16; ai-workspace/reports/reviews/2026-12-16_claude-qa_PR-434-439_T-0193.md) |
| Priority | P1 |
| Depends on | — |
| Reviewer | claude-qa |
| Branch | task/T-0193-loan-gaps |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / 2026-12-16 |

## Goal
The same early payment cannot be recorded twice, money that was never paid out is not shown as owed, and the approver of a loan change
reads what is asked without opening the loan.

## Scope
- In: double early payment; G1, G2; facts of a loan change; G4 and G6 as a decision to take (below).
- Out (do NOT do here): web, migrations, G3, G5, G7, G8.

## Files / areas locked
- backend/crates/loans/** · backend/crates/reports/{src/loans.rs,tests/reports_db.rs} · backend/crates/eos/tests/{loans_lifecycle_db,eos_loans_db}.rs
- backend/crates/approvals/tests/approvals_db.rs · backend/bins/api/{ops/builtin_request_facts.sql,src/routes/loans.rs,tests/permission_matrix.rs}
- contracts/openapi.yaml · packages/api-client/src/** (generated)

## Decision
1. **One early payment.** Before this card the schedule version stopped two tabs and a retry (409 STALE), and a request could be used once. A
   payment without `change_request_id`, recorded while an approved request waited, left that request open for the same money. Now:
   - `POST /v1/loans/{id}/settle` without `change_request_id`, with or without a body, is refused while the loan has an approved
     early-payment request: 409, field `change_request_id`, code `APPROVED_REQUEST_OPEN`. HR records the payment on the request, with any
     amount, so nobody is stuck.
   - A second early-payment request is refused while an approved one waits (409 `loan_id` PENDING_REQUEST).
   - A payment recorded while the request still waits for its approver is allowed. At the approval the request ends NOT_APPLIED with
     `PAID_MEANWHILE`, and the employee is told. The decision and the payment take the same lock, so they cannot pass each other.
   - An early-payment request approved when the loan is no longer repaying ends NOT_APPLIED `NOT_REPAYING`, as the other kinds do.
   - Not covered: a payment typed twice on purpose with the current version and no request; the bank reference is not compared. The call
     without a body carries no version, so after a PART payment an old window of today's web still settles the rest. Drop that form once the
     web of #432 is live.
   - Loans that already have two approved requests (possible before this card) keep both.
2. **G1.** Before the payout `outstanding` is 0 and the amount is `awaiting_payout_amount` on the loan, `awaiting_payout_total` in the
   summary, `awaiting_payout` / `awaiting_payout_total` in the loans report, one more Excel column and one more line in the PDF statement.
   `this_month_total` leaves those loans out. The new fields are optional in the contract and left out when they do not apply.
   Unchanged: the request preview lists the other open loans one by one with their stage and scheduled amount.
   **G2.** `left_in_payroll` is what a calculated payroll run holds.
3. **Facts of a loan change** (besides `kind`, `loan_id`), only what the employee asks, never his reason:
   - POSTPONE: `months` ("2027-03,2027-04"), `postponed_amount`
   - RESCHEDULE: `from_month`, `last_month`, `installment_count`, `monthly_amount` (the plan the request gives today)
   - SETTLE: `settle_amount`, `effect` (FULL / FEWER_INSTALLMENTS / SMALLER_INSTALLMENTS), `intended_on` when given
   They reach the people who already see the request, as the facts of a loan request do. A full early payment or a reschedule lets the approver
   work out the open balance; the loan request already shows him the whole principal. The record keeps a copy, which the operator check
   compares. Requests sent before this card keep two facts. A postpone request with a repeated installment or more than 12 is
   refused when it is sent (before: only after its approval).

## G4 and G6: decided, not built
**Decision (claude-orch, 2026-12-16, under the Owner's delegation for routine choices): as recommended below.**
- G4: HR may correct the date, method or reference of a recorded payout with a reason; the first entry stays in the history; the amount
  cannot be changed.
- G6: HR may close an approved early-payment request without payment, with a reason, and the employee is told; the employee may withdraw his
  own while it is unpaid.
Both need a migration and wait for a number: card **T-0196** (backlog) has the design. The options as they were:

**G4 — correct a wrongly recorded payout.** The spec (specs/ux/13 §4.2) says a payout cannot be edited once recorded, and the database
refuses it.
- A. Keep it. A wrong reference or date stays, with nothing to explain it.
- B. A correction beside the record: date, method or reference with a reason; the first entry stays in the history. Needs a migration
  and a change of the spec. The first deduction month must not move.
- C. Undo the payout, only before any deduction, early payment or schedule change. Needs a migration; also covers "paid to nobody".
- Recommendation: B, for `loans.loan.disburse`, never on one's own loan. C later if a real case asks for it.

**G6 — close an approved early-payment request without a payment.** The spec says nothing. The database allows APPROVED → APPLIED only, so
each option but A needs a migration. Since this card such a request also keeps the employee from sending a new early-payment request.
- A. Keep it open until HR records a payment.
- B. HR closes it with a reason (NOT_APPLIED, `NOT_PAID`); the employee is told.
- C. It closes by itself some days after `intended_on`.
- Recommendation: B, for `loans.loan.manage`; the employee may also withdraw his own. C would close a payment that is only late.

## Later
G3 preview and limit of a postpone · G5 names and carried months in the history · G7 reach of a permission · G8 "this loan is yours".

## Acceptance criteria
- [x] one early payment: not linked, two windows, two people at once, a retry, a request approved after the payment; other company, no right
- [x] nothing is owed before the payout: loan, summary, report
- [x] facts for each kind, without the reason; the operator check covers them

## Evidence
- PR #434, CI run 49724434436 on 13abc6b2: every job that ran succeeded (rust, isolation, contract, node, e2e). Later commit: workspace files.
- Passed in the rust job: `an_approved_early_payment_is_recorded_once_and_only_on_its_request`,
  `an_early_payment_recorded_before_the_approval_closes_the_request`, `nothing_is_owed_before_the_payout_and_payroll_keeps_only_what_it_holds`,
  `the_approver_sees_what_a_loan_change_asks`, `the_builtin_request_fact_check_lists_only_what_differs`,
  `hr_gets_every_report_and_every_export_is_audited`.
- Not tested: the new refusal over HTTP (service tests only); a request approved when the loan is already closed (`NOT_REPAYING`);
  `this_month_total` with a loan due this month that is not paid out; the new line of the PDF statement and the new Excel columns by their
  content; a request stored before this card; the web of #432 built against the new client. Nothing ran locally.
- main with #431, #432 and #435 is merged in; the conflicts were in the two files of the request-fact check (both sides kept) and the notebook.

## For the web
1. Record a payment on the approved request: send its `change_request_id` from every "early settlement" button, and wait until the requests are
   loaded. Text for `APPROVED_REQUEST_OPEN`: #432 shows its "not approved" sentence for any refusal on `change_request_id`, which is
   wrong here.
2. Text for `outcome_code` `PAID_MEANWHILE`.
3. Show `awaiting_payout_amount` / `awaiting_payout_total` and take away the sentence that the total includes loans not paid out. Same
   for the loans report page (main).
4. `left_in_payroll` can be used as its name says.
5. Request facts of `loan_change` (list above) in `requestFacts.ts`. Until then the approver reads "N facts cannot be shown", so merge
   the web first or together.
6. Mocks: `outstanding` 0 before the payout.

## Log
- 2026-12-16 claude-backend: card created, built.
- 2026-12-16 claude-backend: CI green, moved to review.
- 2026-12-16 claude-orch: G4 and G6 decided as recommended. claude-backend: card T-0196 written.
