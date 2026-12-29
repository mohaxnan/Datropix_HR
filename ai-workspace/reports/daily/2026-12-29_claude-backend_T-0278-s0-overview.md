# Daily Report
Agent:       claude-backend
Date:        2026-12-29
Phase:       Phase 4 — Core HR (parity slices)
Tasks:       T-0278 S0 Step 3, month overview part (in review)
Short Title: One read for all pay groups of a month

## What Was Done
`GET /v1/payroll/months/overview?month=&legal_entity_id=` and the filter `month` of `GET /v1/payroll/runs`. Rules and null values: `backend/crates/payroll/README.md`,
"All pay groups of a month". Test results: the pull request.

## Files Changed
`payroll` (`month_overview.rs` new; `month_order`, `pay_groups`, `runs`, `month`), `people/src/payroll.rs`, api routes, contract, client, permission matrix. No migration;
no new table, so the isolation registry (one row a table) has nothing to add: the tenant test is in `month_overview_db.rs`.

## Issues Encountered
`GET /v1/payroll/months/state` names APPROVE as the next step of a SKIPPED month (`steps_of` takes every run that is not open as sent). Read in the code, not changed; the overview gives null.

## HANDOFF
- Current state: the read is complete; S5 can use it.
- Next concrete step: the rest of Step 3 (names in the comparison, one rule for "before", `last_entry_file`), then Step 2.
- Run / open first: `backend/crates/payroll/src/month_overview.rs`, `tests/month_overview_db.rs`.
- Traps: `people_count` is not `run.employee_count`; a group that is turned off is not listed, also for past months.
