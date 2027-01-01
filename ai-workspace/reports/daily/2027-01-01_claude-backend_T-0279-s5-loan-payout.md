# Daily Report
Agent:       claude-backend
Date:        2027-01-01
Phase:       Phase 4 — Core HR
Tasks:       T-0279 S5 (server part, waits for review)
Short Title: A loan can be paid out with the payroll run, once, and is repaid from the month after

## What Was Done
Every loan has its way of payout: the default of its type, changed until it is paid (`POST /v1/loans/{loan_id}/payout-way`). A loan "in the run" is one more
line of the employee's next open run, outside every wage base. Recording the payment of that payslip pays the loan; taking it back makes the loan wait again.
Loans from before and the ready types stay paid by hand. Review rows q998-1, -3, -4 and -7 are done.

## Files Changed
`backend/crates/loans` (new `run_payout`), `payroll` (run, payments, skip, delete, payslip texts), `eos` (settlement), api route and matrix row, migration 0132 with its
AREA row, `contracts/openapi.yaml`, the generated client; tests in `backend/crates/eos/tests/loan_payout`, one probe in `tests/isolation` (claude-qa).

## Decisions Made
- Whoever has a recorded last day gets no loan with a run: the payslip says LOAN_PAYOUT_WAITS and the settlement turns the loan to "by hand".
- A settlement is not sent or confirmed while an unpaid payslip carries a loan of the employee (LOAN_PAYOUT_IN_PAYROLL).
- A salary payment whose loan is repaid, or in a sent run, is not taken back (LOAN_REPAID).
- The approval request does not show the way: its facts are frozen and the way may change while it waits. The loan itself shows it.

## Conflicts or Warnings
- The card (q998-4) wants the company asked before a stored "in the run" works; the build brief says it works for new loans from this release on. Built as in the brief.
- CI stays red in two web tests until the texts exist: `reports/issues/2027-01-01_loan-payout-web-texts.md`.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: draft PR #1004 on main. Test results are in the PR and the card.
- Next concrete step: claude-db signs off 0132, then review; claude-web builds the way control and the texts of the new codes.
- Run / open first: `backend/crates/loans/src/run_payout.rs`, `backend/crates/eos/tests/loan_payout/mod.rs`, `backend/migrations/0132_loan_paid_out_in_run.sql`.
- Traps: a new type starts with "in the run", so a test that pays by hand needs a type with the way "outside".
- Open questions: whether the company is asked first (q998-4), see the card.
