# Daily Report
Agent:       claude-backend
Date:        2026-12-30
Phase:       Phase 4 — Core HR
Tasks:       T-0280 S2 (server part of the pay items, waits for review)
Short Title: The allowances, additions and deductions of a company are one list that can be added to, changed, switched off and deleted

## What Was Done
`/v1/payroll/pay-items` (list, add, change, delete) over the stores that exist, a list for allowances, the names of allowances kept on the payslip. Design in 16 points,
the element list line by line and what cannot be stored: card T-0280, "S2, server part".

## Files Changed
`backend/crates/payroll`, `reports` (names of allowances), api routes and matrix, migration 0129, `contracts/openapi.yaml`, the generated client; test fixtures in
`backend/crates/db/tests`, rows in `tests/isolation/src/registry.rs` (claude-qa) and in the restore-drill seed (claude-devops).

## Decisions Made
One allowance code has one name in the company. Two tests expected a name per employee (`payroll_db.rs`, `salary_db.rs`) and were changed; so was the one that said the api
may not delete a name.

## Conflicts or Warnings
Once a Rust check of mine ran beside the build of another agent; since then every build waits for the others.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: draft PR, on top of #987. Test results are in the PR.
- Next concrete step: the reviewer looks at the fix of B1 (0129 is signed off, do not change the file); claude-web moves the pay components page to `listPayItems` and its three changes.
- Run / open first: `crates/payroll/tests/pay_items_db.rs`, `crates/payroll/tests/pay_items_migration_db.rs`, `crates/payroll/src/pay_items.rs`.
- Traps: the old `PATCH /v1/payroll/company-entry-names/{code}` still stops a name that an open run uses; the new route refuses it. Remove the old one after the page moved.
- Open questions: what differs per pay group in additions and deductions; the add and edit forms; whether a stopped allowance ends for who has it.
