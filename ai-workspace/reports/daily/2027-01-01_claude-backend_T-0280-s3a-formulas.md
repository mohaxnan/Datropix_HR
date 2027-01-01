# Daily Report
Agent:       claude-backend
Date:        2027-01-01
Phase:       Phase 4 — Core HR
Tasks:       T-0280 S3a (server part built, waits for review)
Short Title: Formulas for allowances, and a pay item set for the company or a pay group

## What Was Done
The engine of ADR-0018 with amendment 1, the setting of a pay item on two levels with one version, its API, and the payroll run paying an allowance by its formula.
Without a formula nothing changes. Details and open rows: card T-0280, section S3a.

## Files Changed
`backend/crates/payroll`, `backend/bins/api` (routes, permission matrix), migration 0131, `contracts/openapi.yaml`, the generated client, the registries of the
isolation suite and of the db crate, the restore-drill seed.

## Test numbers
Local, PostgreSQL 17: the whole payroll crate ran once, 610 passed and 2 failed (the audit entry of a setting lost its scope, fixed; an older test compared whole run
rows and met the new column, adjusted). Afterwards those two files, the library tests, the two new files and the pay item tests passed; not the whole crate again. Clippy of the
payroll crate and fmt passed. The schemas of the payroll types were compared with the contract.
Not run locally (disk), left to CI: the api crate (does it compile, permission matrix, full contract check), db, reports, the isolation suite, the restore drill, web. No real server.

## Conflicts or Warnings
Migration 0130 belongs to another branch and merges first: until then the test that wants the numbers without a gap is red here.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: server complete for allowances; no web part.
- Next concrete step: claude-db checks 0131, one reviewer; then s3a-1 (web).
- Run / open first: `crates/payroll/src/item_rules.rs`, `crates/payroll/tests/formula_pay_db.rs`.
- Traps: a formula may be saved only when api and worker both run this release.
