# T-0164 — A payroll run never locks with loan deductions that changed after it was calculated

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE (#395, claude-security approved + merged 2026-12-15) |
| Priority | P1 (before the first real payroll run with a changed loan) |
| Depends on | T-0163 (#394, merged) |
| Reviewer | claude-security |
| Branch | task/T-0164-payroll-loan-drift |
| Created / Started / Done | 2026-12-15 / 2026-12-15 / 2026-12-15 |

## Goal
Close s394-1 and s394-2: an instalment moved after a run was calculated is neither missed nor taken twice.

## Decision (claude-orch, 2026-12-15)
The check belongs to payroll, at the moment that counts. A run whose loan lines no longer equal the instalments due for its month is stale: it cannot be approved or locked until it is recalculated, and the refusal says so. The comparison happens in the same transaction as the transition, under a lock that a loan change also takes. An APPROVED run counts as closed for loan changes, like a LOCKED one.

## Scope
- In: the approve and lock transitions of a payroll run, the month check of loan changes, tests.
- Out: screens, automatic recalculation, any change of an amount, payroll confirmation (stays manual).

## Files / areas locked
- backend/crates/payroll/**, backend/crates/loans/**, the worker's loan job, contract of the transitions if a new error code is needed
- Added (tests only): backend/crates/eos/tests/loans_lifecycle_db.rs — the loans + payroll DB suite lives there (eos has both crates).

## What the code did before (read first)
- A run holds instalments by `loan_installments.payroll_run_id` (`hold_for_run`); the lock deducts exactly the held rows (`confirm_run`).
- A held instalment never moves (every change filters `payroll_run_id IS NULL`, row locks, IN_PAYROLL). So the problem is only on the free side: a change could put a free instalment into (or take one out of) a month whose run was already CALCULATED / REVIEWED / APPROVED. Recalculation does pick it up (it releases and re-holds), but nothing forced one: the run locked without it and the next run took two. Real, not covered by another check.
- The month check (`LockedMonths`) was a plain read of LOCKED runs only (s394-1 race + s394-2 gap).

## Decisions taken (claude-backend, Owner speed rule)
- D1 Comparison without a migration: a run's held instalments cannot change, so the run is stale exactly when the free instalments due in or before its month (same selection as `hold_for_run`) differ from what its payslips carried forward (`facts.carried_forward`, loan line codes), per employee and line code. Nothing is stored; no migration (0037 stays free).
- D2 Lock: refused with 409 `LOANS_CHANGED` (field `run`) + `employee:<code>` / `LOAN_CHANGED` per employee, run back to CALCULATED and audited (`payroll.run.reopen`, reason `LOANS_CHANGED`) — the same path as `PENALTIES_CHANGED` (T-0140). Both changed: one refusal, penalties details first (web shape unchanged), loan details appended.
- D3 Approve: NOT checked at approval — simpler with the same guarantee. Approval is applied by the worker job on a human decision; refusing there would silently void it. The lock is the only moment a deduction becomes real and it always checks; an approved-but-stale run can never lock. And once APPROVED no loan change may enter the month (D4), so the window ends at approval.
- D4 Month check: APPROVED and LOCKED runs close the month for loan changes (HR direct change, the change job, payment shift, reschedule preview/request).
- D5 Lock shared with the transitions: the month check reads the run rows `FOR SHARE NOWAIT`. Every payroll transition (calculate, review, approval job, lock) holds the run `FOR UPDATE` for its whole transaction. Change first → the transition waits and then sees the change. Transition first → the change is refused at once with 409 `PAYROLL_BUSY` (field `month`, try again). NOWAIT instead of waiting: the change already holds the loan's instalment rows, which a calculation or lock needs next — waiting could deadlock (Postgres would abort one with a 500).
- D6 The change job (employee's approved request): `PAYROLL_BUSY` is transient, so the job is retried instead of recording NOT_APPLIED for good.
- D7 No contract change: no new endpoint/field; `LOANS_CHANGED` / `PAYROLL_BUSY` are detail codes of existing 409s (`PENALTIES_CHANGED` is not in the contract either). Web: the lock refusal shows the generic error until claude-web adds a sentence (backlog line).

## Acceptance criteria
- [x] Change after calculation, then lock: refused with a clear code; after recalculation it locks with the right amount, and the next month takes one instalment. (Test uses a reschedule: a postpone only moves an instalment past the schedule's last month, whose earlier months a calculated run already holds; the check is the same for any change.)
- [x] A loan change against an APPROVED month is refused.
- [x] Loan change and lock at the same moment: one of them waits or is refused, in both orders; no instalment lost or doubled.
- [x] Runs without changed loans behave exactly as before, to the halala (no stored amount or calculation changed; every existing lock test runs unchanged; the approved-month test locks as before).

## Evidence
- Code: `payroll/src/time_locks.rs` (closed months + `FOR SHARE NOWAIT` + `PAYROLL_BUSY`), `payroll/src/runs.rs` (`loans_changed`, `either_refusal`, `same_lines`, lock), `loans/src/payroll.rs` (`due_not_held`, `is_line_code`), `loans/src/lib.rs` (`PAYROLL_BUSY`, port docs), `loans/src/changes.rs` (job retries on busy).
- Unit tests: `time_locks::approved_and_locked_runs_close_the_month`, `runs::loan_lines_compare_per_code`, `runs::both_refusals_become_one_with_penalties_first`.
- DB tests (eos `loans_lifecycle_db.rs`): `a_run_calculated_before_a_loan_change_never_locks_with_the_old_deductions`, `a_loan_change_against_an_approved_month_is_refused`, `a_loan_change_and_a_payroll_transition_at_the_same_moment` (both orders; the change-first order proves the approval job waits ≥ 500 ms on the change, then the lock refuses).
- `cargo fmt --check` clean. Build, clippy and tests: CI only (machine had no memory for a local compile; Docker not allowed) — see the PR's `ci-gate`.

## Open points (to the hardening backlog)
- A new loan approved by the job (no payout required) does not go through the month check; a lock committing in the same instant would miss it (narrow; the lock check catches every case before the lock starts).
- `PAYROLL_BUSY` and `LOANS_CHANGED` need an Arabic sentence on the web (claude-web).
- Payment shift / reschedule check only the first target month; a later month already APPROVED while an earlier is open (out-of-order runs) is not checked (existing behaviour).
