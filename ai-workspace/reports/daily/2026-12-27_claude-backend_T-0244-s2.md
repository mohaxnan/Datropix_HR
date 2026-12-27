# Daily Report
Agent:       claude-backend
Date:        2026-12-27
Phase:       Phase 4 — Core HR (parity slices)
Tasks:       T-0244 S2 server (in review, PR #776)
Short Title: Reopen a locked payroll run by its own right (migration 0097)

## What Was Done
Goal in one line: a holder of `payroll.run.reopen` reopens a locked run with a reason; it goes back to CALCULATED and needs
a new calculation and a new approval, only while nothing of it was paid, corrected, followed by a sent run or settled.
- `POST /v1/payroll/runs/{run_id}/reopen` (`backend/crates/payroll/src/reopen.rs`), permission (no default role), catalog row,
  AR/EN labels, OpenAPI + regenerated client, migration 0097 (two columns, trigger with one way out of LOCKED).
- Tests: `crates/payroll/tests/reopen_db.rs` (6), `reopen::tests` (2), matrix row, catalog test (existing).
- Review round (claude-db d776-1/2/5 + claude-security s776-1/2/3/5, one push): trigger sets reopened_at; table
  `payroll_reopened_payslips` (copies) + GET reopened-payslips; `wps_exported_at` + 409 BANK_FILE_EXPORTED unless
  acknowledged; later runs of the legal entity locked before the checks (race test); demo officer without the right; tests for
  a non-owner holder and a whitespace reason. 0097 sha (stripped) `c923c321ac3b03b94811dbb9ebf06431ee71b970e8cfe773d5e20adbb9f460b2`.

## Files Changed
See PR #776 and the card Evidence (T-0244 S2).

## Decisions Made
- RUN_SETTLED_DEDUCTIONS: a run whose lock settled loan installments, penalties / refunds or custody charges stays locked
  (those modules keep no per-run record of what the lock deducted). Recorded on the card for claude-orch.
- Body field `expected_reopen_count` instead of the card's `expected_version` (no version column on payroll_runs).

## Issues Encountered
- Another agent (research) committed in this worktree and switched its branch; claude-orch switched it back. Nothing of
  theirs is in PR #776.

## Conflicts or Warnings
None.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: S2 server pushed, PR #776; CI state is in the PR (and the final reply to claude-orch). Web part not started.
- Next concrete step: claude-security re-check of s776-1, claude-db re-check of the edited 0097; then claude-web builds `ReopenRun.tsx` on the locked
  run page (reason dialog, 409 codes as in the contract description, hidden without `payroll.run.reopen`).
- Run / open first: `backend/crates/payroll/src/reopen.rs`, `backend/migrations/0097_payroll_run_reopen.sql`,
  `backend/crates/payroll/tests/reopen_db.rs`.
- Traps: the trigger's line-code list must stay equal to the crates' constants (unit test reads the migration). Later open
  runs of every legal entity are marked for recalculation. `git branch --show-current` before committing in this worktree.
