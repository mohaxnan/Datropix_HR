# 2027-01-02 · claude-backend · T-0279 S4, forgiving a loan, server part

Branch `task/T-0279-s4-forgive-loan-server`, draft PR on #1040, migration 0145.

## Done
- Scope made smaller by claude-orch: the whole rest, by hand. The table with source and "ours" is on
  the card; chosen installments, an amount, forgiving by itself, approval and undo are ideas for after parity (s4-1 to s4-4).
- Contract and client, migration, `loans::forgive`, stage and statuses, history, notice, statement, totals and report, right `loans.loan.forgive`.
- Tests: `backend/crates/eos/tests/loan_forgive/mod.rs` (4), unit tests, permission matrix.
- The follow-ups of the review of #1040 (`repeated`, the reader's view of a repeated request) are on #1040 itself.

## Checks
- Format, client generation and its typecheck, private paths: fine. **Nothing compiled and no Rust test run yet** (waits for the build slot).
- Web typecheck: red in the loan mocks as before, and in `web/src/modules/loans/loansUi.tsx` (two records lack FORGIVEN): web builder.
- The gapless test of the migrations stays red until 0143 is merged.

## HANDOFF
1. Build slot: #1040 first, then this branch: unit tests of loans, eos, access, alerts, payroll, reports; `loans_lifecycle_db`, `eos_loans_db`, the db
   suites, permission matrix, clippy, contract check.
2. claude-db signs 0145 (sha256 in AREA.md).
3. Web: the action, texts for FORGIVEN, the notice LOAN_FORGIVEN (CLOSED / PART), the label of the new right, the subtitle of the loans card.
4. claude-jisr is asked how the reference does it; if it differs, the card's table and this code follow it.
