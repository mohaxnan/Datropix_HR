# T-0217 — A payroll run is not sent when its pay would be different now (server)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Payroll |
| Deliverable | Finding W2 of demo walk 6 (`reports/reviews/2026-12-16_claude-qa_demo-walk-6.md`, branch records/qa-walk6) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE |
| Priority | P1 |
| Depends on | T-0168, T-0164, T-0140 (DONE) |
| Reviewer | claude-qa |
| Branch | task/T-0217-send-checks-inputs |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / 2026-12-16 |

## Goal
HR cannot send a payroll run for approval when something changed the pay of an employee after the calculation. HR reads who and why,
calculates again and sends. Nobody loses a loan instalment in silence.

## What was found (code read on main 0fac5931)
"Marked" = `needs_recalculation` is raised by the change. "Lock" = the manual lock refuses.

| Change after the calculation | Marked before | Lock before | Send now |
|---|---|---|---|
| Entry added, changed, deleted | yes | yes | refused (`ENTRIES_CHANGED`, as before) |
| Loan payout recorded | no | yes, `LOANS_CHANGED` | refused, `LOAN_CHANGED` |
| Instalment postponed, rescheduled, paid early (one the run does not hold; a held one cannot move) | no | yes | refused, `LOAN_CHANGED` |
| Contract or recurring component changed, first contract | no | no | refused, `WAGE_CHANGED` |
| Join or leave date | no | no | refused, `EMPLOYMENT_DATES_CHANGED` |
| Employee new in the legal entity, or gone from it | no | no | refused, `EMPLOYEE_ADDED` / `EMPLOYEE_REMOVED` |
| Leave approved or withdrawn (unpaid, sick tiers) | no | no | refused, `LEAVE_CHANGED` |
| Punch or correction that changes absence or late minutes | no | no | refused, `ATTENDANCE_CHANGED` |
| Penalty approved | no | no (it waits for the next month) | refused, `PENALTY_CHANGED` |
| Objection filed or decided | no | yes, `PENALTIES_CHANGED` | refused, `PENALTY_CHANGED` |
| GOSI rate, nationality | no | no | refused, `GOSI_CHANGED` |
| Any other input, e.g. company settings | no | no | refused, `PAY_CHANGED` or the reason it shows as |

So the missed instalment of W2 would have stopped at the lock, after the approval. Wage, dates, leave and attendance stopped nowhere.

## Decision (one place, no list)
Sending calculates the run once more inside a savepoint, compares the payslips and rolls back (`backend/crates/payroll/src/inputs.rs`).
- Not "changed after `calculated_at`": that needs a reliable time on every table and is again a list that someone must keep.
- Not a stored fingerprint: it needs a column, says THAT something changed but not for whom, and also reacts to changes without effect.
- Cost: sending takes about as long as a calculation.
- A change without effect on the pay (a name, a paid leave) refuses nothing.
- **Days that pass are no change.** A run of an unfinished month is compared up to the day it counted; it says `ATTENDANCE_PARTIAL`.

## Scope
- In: the send step; 409 `run: INPUTS_CHANGED` + `employee:<code>` / reason; the run gets `needs_recalculation`; one audit row with
  the number of people (`payroll.run.out_of_date`). No migration.
- Out: the mark BEFORE HR presses send (the run page shows it only after the refusal); the web texts; the lock.

## Open, for claude-orch
1. **Between sending and locking** the same changes are still possible; the lock checks only loans and objections. Decided by claude-orch:
   the same check at the lock, card T-0219, stacked on this PR.
2. claude-web: text for `INPUTS_CHANGED` and the reasons, with the names. Today the send dialog shows its general error for it; after
   a reload the run shows "recalculate". `PayrollRunPage.tsx` handles only `ENTRIES_CHANGED` in `send()`.

## Files / areas locked
- backend/crates/payroll/** · backend/crates/eos/tests/loans_lifecycle_db.rs · backend/bins/api/src/routes/payroll.rs ·
  backend/bins/api/src/bin/demo-seed-payroll-lock.rs · contracts/openapi.yaml · packages/api-client/src/** (generated)

## Acceptance criteria
- [x] Each source of the table has a test: refused, the right person and reason, nobody else named, the run is marked
- [x] The check leaves nothing behind: same payslips after a refusal
- [x] A locked run does not change
- [x] Nothing changed: the run is sent

## Evidence (filled by owner before moving to review/)
- Tests: `payroll_db::a_run_is_not_sent_when_anything_changed_its_pay`, `payroll_db::days_that_pass_do_not_make_a_run_out_of_date`,
  four unit tests in `inputs.rs`; `loans_lifecycle_db` adapted: its stale run is now refused when it is sent, not at the lock.
- The changes are written in the database as the other modules store them, not through their services.
- Not run locally (no cargo, no Docker in this session): the CI result of the PR is the proof.
- **Not measured: the time of sending, also not with 200 employees.** Sending now contains one full calculation, so expect about the
  time of "calculate" on top of what it took before.
- `permission_matrix`: its pay component now starts after the months of its runs, and its runs
  are made last, after the other employees; else they are out of date when they are sent.

## Log
- 2026-12-16 claude-backend: card written at claude-orch's order, built, to review.
- 2026-12-16 claude-web: web part, branch `task/T-0217-web-inputs-changed` (on top of #464): the page names each employee and the reason when sending is refused, calculates there, and shows before and after.
- 2026-12-16 claude-qa: PR #472 (with #461, #464) fast lane APPROVE @ a2c8d647, merged into main (local --no-ff, noreply) after #467;
  q472-1..4 in T-0116; review `reports/reviews/2026-12-16_claude-qa_PR-472_T-0217-T-0219.md`. Card → done. No BOARD row existed.
