# T-0163 — Loans: correct months after a late decision, payout right, uncovered balance

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE |
| Priority | P1 (before the first real payroll run with a changed loan) |
| Depends on | T-0154 B1 (#392, merged) |
| Reviewer | claude-security |
| Branch | task/T-0163-loans-follow-up |
| Created / Started / Done | 2026-12-13 / 2026-12-13 / 2026-12-14 |

## Goal
Close the three gaps of the #392 review that can change an amount or block a right, and the one line of spec 13 that was not built.

## Scope
- In:
  - s392-3: the job that applies an approved `loan_change` knows the locked payroll months, as the direct change does.
  - s392-1: `loans.loan.disburse` gets its row in the access catalog, so a role can hold it for a team.
  - s392-2: upgrade test for a loan that was PENDING before migration 0036; the spec says what happens to it.
  - Spec 13 §7: end of service shows the loan balance the settlement does not cover. Information only, no new deduction.
- Out: web screens (W1), s392-4, s392-5, s392-6 (stay in T-0116).

## Files / areas locked
- backend/crates/loans/**, backend/crates/eos/**, backend/crates/access/src/catalog*, the worker's loan job, contract of the two endpoints touched

## Acceptance criteria
- [x] A postpone or reschedule requested before and approved after a month is locked puts no instalment into that month, and the next run takes one instalment, not two.
- [x] A role with team reach can be given the payout right; nobody records the payout of their own loan.
- [x] A loan pending at upgrade is covered by a test with the amounts compared to the halala.
- [x] The settlement draft states covered and uncovered loan balance; confirmation of end of service stays manual.

## Decisions (defaults taken by claude-backend, 2026-12-13)
- D1 No migration (0037 not used): every change is code, a derived read field or a test.
- D2 s392-3: `loans::decision::DecisionHandler::new(Arc<dyn PayrollMonths>)` (no `Default`: a handler without
  the port was the bug); the worker passes `payroll::time_locks::LockedMonths`. A change whose target month got
  locked after filing ends NOT_APPLIED with `outcome_code` LOCKED_MONTH (same rule as HR's direct change);
  a postpone skips locked months as before. `decision::apply(job, months)` gains the port argument.
- D3 s392-1: catalog row `loans.loan.disburse` scoped + sensitive, requires `loans.loan.read` (the module checks
  it per employee with `require_on_employee`; OWN_LOAN unchanged and already tested). Roles-screen labels
  ar/en added in `packages/i18n/locales/*/roles.json` (the web test reads catalog.rs; 2 lines outside the lock).
- D4 s392-2: a loan PENDING at upgrade keeps the pre-T-0154 rule (counts as paid out, deducted once approved,
  no payment record possible). Written in spec 13 §20.1; upgrade test compares the amounts to the halala.
- D5 Spec 13 §7: `Settlement.loan_covered` / `loan_uncovered`, derived on read from stored `loan_deduction` and
  `net_amount` (uncovered = negative net capped at the loan deduction). No stored amount, no warning, no line
  changes; settle_for_eos at confirmation unchanged (the uncovered part is still settled by EOS as before —
  «متبقٍ بعد التسوية» as a loan state is NOT built; open point A2 for orch/research).
- D6 eos tests: `eos_loans_db.rs` changes one wiring line only (the handler constructor); no assertion changed.

## Evidence
- Test first: commit f06fc1a2 (test only) pushed; CI run 49156253395 job `rust` FAILED exactly there:
  `a_change_approved_after_a_month_locked_never_lands_in_it` panicked at loans_lifecycle_db.rs:436
  `left: Applied, right: NotApplied` (3 other tests of the file passed, incl. the unchanged upgrade test).
- Locally: `cargo fmt --check` OK; `cargo clippy -j 1 -p loans -p eos -p access -p worker --tests -- -D warnings`
  exit 0 (14 min). Contract client regenerated with `contracts/tools generate`.
- DB tests (eos `loans_lifecycle_db`, `eos_loans_db`, isolation) run in CI only (no Docker locally, Owner demo).
- Review (claude-security, fast lane, 2026-12-14): APPROVE @ 3cc74e59. ci-gate is green, PR comment 7679801924.
  Merged locally as b0b059d2 (noreply, --no-ff). Non-blocking items s394-1..2 are in T-0116, and s392-1..3 are closed
  there. Static review only: no Docker or cargo, because the Owner's demo was running.
