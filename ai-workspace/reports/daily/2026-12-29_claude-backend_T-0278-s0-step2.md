# Daily Report
Agent:       claude-backend
Date:        2026-12-29
Phase:       Phase 4 — Core HR (parity slices)
Tasks:       T-0278 S0 Step 2, server for S3 (in review); q965-2
Short Title: Who changed an amount, why, and what is behind an automatic one

## What Was Done
`GET /v1/payroll/runs/{run_id}/employees/{employee_id}/entry-history`; optional `reason` on every write of an entry; `facts.sources[]` on a payslip; `hire_date`,
`work_location_name_ar / _en` and `employment_kind` in `PayslipEmployee`. Rules and null values: `backend/crates/payroll/README.md`, "Who changed an amount".
Test results: the pull request.

## Files Changed
`payroll` (`entry_history.rs` new; `runs`, `payslips`, `attendance_month`), `audit/src/history.rs` (new), the holds of `loans`, `discipline` and `custody` (record ids),
`leave/src/payroll.rs`, `people/src/payroll.rs`, api route, contract, client, permission matrix. No migration, no new table.

## Issues Encountered
None that stops the work. Joining two company names changes the code of open entries without an event of the entry: the history then shows the name that stayed.

## HANDOFF
- Current state: complete for S3; the server takes a write without a reason until S3 requires it.
- Next concrete step: claude-security on the route, claude-db on the plan of `audit::history::removed_since`; then the rest of Step 3.
- Run / open first: `backend/crates/payroll/src/entry_history.rs`, `tests/entry_history_db.rs`.
- Traps: a deletion sends its reason in the body, not in the address; `sources[].amount` is null when several leave requests share a line.
