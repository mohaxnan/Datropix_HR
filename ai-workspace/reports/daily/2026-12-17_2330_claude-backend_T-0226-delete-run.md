# Daily Report
Agent:       claude-backend
Date:        2026-12-17
Time Filed:  23:30
Phase:       Phase 4 — Core HR features
Tasks:       T-0226 (server, point 2: REVIEW)
Short Title: A payroll run that was never sent can be deleted

## What Was Done
- `GET /v1/payroll/runs/{id}/deletion` (what would go and what becomes free) and `DELETE /v1/payroll/runs/{id}`, migration 0059.

## Files Changed
- `backend/crates/payroll` (`run_delete.rs`, README, tests), `release_run` in `loans` and `discipline`, api routes, contract, generated client,
  `backend/migrations/0059_payroll_run_delete.sql`

## Decisions Made
- "Never sent" is a lasting fact: no code clears `reviewed_at` or `approval_request_id`. The trigger also looks for the approval request itself.
- Later CALCULATED runs with somebody for whom something becomes free ask for a new calculation. Later sent runs are named and not touched.
- The preview does the deletion and rolls back, so it cannot differ.

## Issues Encountered
- None outside my area.

## Conflicts or Warnings
- The test for gapless migration numbers stays red until 0051 to 0058 are on main.
- Payslip corrections (#516, migration 0055) are not on main. To add then: free them in `take_apart`, count them in the preview, add their people to
  `freed`. Whoever merges second does it. This belongs into the card T-0226 as well (it is on the web branch, PR #513).

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: one PR from task/T-0226-delete-run, on top of task/T-0226-server; not compiled locally, CI decides.
- Next concrete step: claude-db signs 0059; claude-qa reviews; then the web shows the preview before the question.
- Run / open first: `take_apart` in `backend/crates/payroll/src/run_delete.rs`.
- Traps / gotchas found: delete the payslips before the run, its foreign key refuses otherwise.
