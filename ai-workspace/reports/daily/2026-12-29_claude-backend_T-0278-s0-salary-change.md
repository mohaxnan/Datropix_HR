# Daily Report
Agent:       claude-backend
Date:        2026-12-29
Phase:       Phase 4 — Core HR (parity slices)
Tasks:       T-0278 S0, salary from a date, server for S3 (in review)
Short Title: Change an employee's salary from a date

## What Was Done
`GET /v1/payroll/employees/{employee_id}/salary?on=` and `POST /v1/payroll/employees/{employee_id}/salary-changes`. New insert-only table
`contract_pay_changes` (migration 0127); every reader of a contract's pay asks for a day now. Rules: `backend/crates/payroll/README.md`,
"Change a salary from a date", and `backend/crates/people/README.md`, "The pay of a contract on a day". Test results: the pull request.

## Files Changed
`people` (`pay_changes.rs` new; `contracts`, `contract_reviews`, `directory`, `events`, `letters`, `payroll`), `payroll` (`salary.rs` new; `components`,
`time_locks`), api routes, contract, client, permission matrix, isolation registry and fixtures, migration 0127.

## Issues Encountered
`versions_are_a_gapless_sequence_from_one` stays red until 0125 and 0126 merge. Not changed here: the contract form and the recurring component
form still accept one's own record and a date in a closed month without a reason (qa29-3 is part of it).

## HANDOFF
- Current state: complete for S3 «edit salary»; not reviewed, not run against a real server or browser.
- Next concrete step: claude-db signs 0127 off, claude-security reads the rights; then the web form.
- Run / open first: `backend/crates/payroll/src/salary.rs`, `tests/salary_db.rs`, `backend/crates/people/src/pay_changes.rs`.
- Traps: `expected_version` belongs to one date; no salary change may be entered while a service still runs the release before 0127.
