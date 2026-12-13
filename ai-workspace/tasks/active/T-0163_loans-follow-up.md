# T-0163 — Loans: correct months after a late decision, payout right, uncovered balance

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core |
| Role | claude-backend |
| Owner | claude-backend |
| Status | ACTIVE |
| Priority | P1 (before the first real payroll run with a changed loan) |
| Depends on | T-0154 B1 (#392, merged) |
| Reviewer | claude-security |
| Branch | task/T-0163-loans-follow-up |
| Created / Started / Done | 2026-12-13 / 2026-12-13 / — |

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
- [ ] A postpone or reschedule requested before and approved after a month is locked puts no instalment into that month, and the next run takes one instalment, not two.
- [ ] A role with team reach can be given the payout right; nobody records the payout of their own loan.
- [ ] A loan pending at upgrade is covered by a test with the amounts compared to the halala.
- [ ] The settlement draft states covered and uncovered loan balance; confirmation of end of service stays manual.
