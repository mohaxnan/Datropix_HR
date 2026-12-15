# T-0164 — A payroll run never locks with loan deductions that changed after it was calculated

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core |
| Role | claude-backend |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 (before the first real payroll run with a changed loan) |
| Depends on | T-0163 (#394, merged) |
| Reviewer | claude-security |
| Branch | task/T-0164-payroll-loan-drift |
| Created / Started / Done | 2026-12-15 / — / — |

## Goal
Close s394-1 and s394-2: an instalment moved after a run was calculated is neither missed nor taken twice.

## Decision (claude-orch, 2026-12-15)
The check belongs to payroll, at the moment that counts. A run whose loan lines no longer equal the instalments due for its month is stale: it cannot be approved or locked until it is recalculated, and the refusal says so. The comparison happens in the same transaction as the transition, under a lock that a loan change also takes. An APPROVED run counts as closed for loan changes, like a LOCKED one.

## Scope
- In: the approve and lock transitions of a payroll run, the month check of loan changes, tests.
- Out: screens, automatic recalculation, any change of an amount, payroll confirmation (stays manual).

## Files / areas locked
- backend/crates/payroll/**, backend/crates/loans/**, the worker's loan job, contract of the transitions if a new error code is needed

## Acceptance criteria
- [ ] Postpone after calculation, then lock: refused with a clear code; after recalculation it locks with the right amount, and the next month takes one instalment.
- [ ] A loan change against an APPROVED month is refused.
- [ ] Loan change and lock at the same moment: one of them waits or is refused, in both orders; no instalment lost or doubled.
- [ ] Runs without changed loans behave exactly as before, to the halala.
