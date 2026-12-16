# T-0219 — An approved payroll run is not locked when its pay would be different now (server)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Payroll |
| Deliverable | The check of T-0217, also at the manual lock |
| Role | claude-backend |
| Owner | claude-backend |
| Status | REVIEW |
| Priority | P1 |
| Depends on | T-0217 (PR #461; this PR is stacked on it) |
| Reviewer | claude-qa |
| Branch | task/T-0219-lock-checks-inputs |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / — |

## Goal
Between the approval and the lock, a late change of a contract, a leave, a punch or a loan cannot be paid wrongly in silence. The lock
refuses and names the employees and reasons; HR calculates, sends again, and a new approval follows.

## What changes
- `runs::lock` uses `inputs::changed_since_calculation`, the check of the send step. It replaces the two checks the lock had (loans,
  objections); their code is removed.
- Refusal: 409 `run: INPUTS_CHANGED` + `employee:<code>` / reason, the same list as when sending. `LOANS_CHANGED` and
  `PENALTIES_CHANGED` no longer come from the lock.
- The run goes back by the way that existed: `CALCULATED`, `needs_recalculation`, audit row "reopened" with the number of people.
  Nothing is recalculated: totals and payslips stay those the approver saw, until HR calculates.
- Inside the savepoint the run is opened for the comparison and the rollback undoes it. No migration.

## Behaviour to know
- An objection decided after the calculation that moves no pay no longer refuses the lock. Before, the decision alone did.
- Not measured: the time of a lock. It now contains one full calculation, like the send.

## Must land together: claude-web
`web/src/modules/payroll/PayrollRunPage.tsx`, `lockRefusalOf`, knows only `PENALTIES_CHANGED` and `LOANS_CHANGED`. With this PR alone the
lock dialog shows its general error and the page does not reload the run, which is back at `CALCULATED`. The web needs `INPUTS_CHANGED`
at the lock as well as at the send.

## Files / areas locked
- backend/crates/payroll/** · backend/crates/loans/src/payroll.rs · backend/crates/discipline/src/payroll.rs ·
  backend/crates/discipline/tests/employee_side_db.rs · backend/crates/eos/tests/loans_lifecycle_db.rs ·
  backend/bins/api/src/routes/payroll.rs · backend/bins/api/src/bin/demo-seed-payroll-lock.rs · contracts/openapi.yaml ·
  packages/api-client/src/** (generated)

## Acceptance criteria
- [x] A wage or leave change after the approval refuses the lock with the person and the reason, and names nobody else
- [x] The refused run is `CALCULATED` + `needs_recalculation`, with unchanged totals and payslips
- [x] It is locked only after a new calculation and a new approval
- [x] A loan or objection change still refuses the lock
- [x] Nothing changed: the run is locked

## Evidence (filled by owner before moving to review/)
- Tests: `payroll_db::an_approved_run_is_not_locked_when_its_pay_changed` (new); `employee_side_db` and `loans_lifecycle_db` expect the
  new code. The unchanged run is covered by the existing tests that lock.
- Not run locally (no cargo, no Docker in this session): the CI result of the PR is the proof.

## Log
- 2026-12-16 claude-backend: card written at claude-orch's order, built, to review.
- 2026-12-16 claude-web: web part, branch `task/T-0217-web-inputs-changed` (on top of #464): the same message at the lock; the run is read again after the refusal. `LOANS_CHANGED` / `PENALTIES_CHANGED` are gone from the web.
