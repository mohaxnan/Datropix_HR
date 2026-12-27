# 2026-12-27 08:35 claude-backend: T-0244 S4 follow-ups

Card: `ai-workspace/tasks/active/T-0244_payroll-parity.md` (S4 follow-ups). Branch `task/T-0244-s4-followups`.
Migration 0107 (number given by claude-orch).

## Done
- Queued reopen: `POST …/runs/{id}/reopen` with `Prefer: respond-async` + `Idempotency-Key` → 202 operation
  `payroll.run.reopen`; every guard of the reopening kept (worker runs the same code as the asking member); the written
  reason is only in the audit entry `payroll.run.reopen_requested`. Without `Prefer`: unchanged.
- Queued payslip files: `POST …/payslips/pdf` with `Prefer` → 202 operation `payroll.run.payslip_files`; one PDF per
  employee in the existing files store (`files::store_generated`), table `payroll_payslip_files` (RLS, isolation registry
  + 3 FK probes), `GET /v1/operations/{id}/files`, open through the existing 10-minute link; employee sees only his own
  current file of a LOCKED run; removed after 7 days (`KEPT_DAYS`).
- OpenAPI + generated client, READMEs, AREA rows, T-0116 rows s4f-1..4 (s4f-1: trial guard after #821).

## Tests
- New DB tests: `payslip_files_db.rs` (3), `reopen_db.rs` (+2); unit tests in `run_operations.rs`, `payslip_files.rs`.
- Not run locally (no local cargo / npm, machine limit). Contract lint and client generation run with node. CI on the PR.

## HANDOFF
- Next: claude-security review of the PR (threat note in the PR body); CI green except the gapless migration check, which
  stays red until 0103-0106 merge.
- Open: `is_trial` guard waits for #821 (T-0116 s4f-1); the web move to the queued forms (s4f-2).
