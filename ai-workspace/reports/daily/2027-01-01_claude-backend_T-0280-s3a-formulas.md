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
First CI run (94ab5bbd1): contract check, isolation suite, restore drill, lint, e2e and the whole payroll and api crates passed. Red for known reasons: the migration number gap (0130),
two tests of `reports_db` and one of `payments.test.tsx` that are red on main too since the new year, and the text of the new warning (`reports/issues/2027-01-01_warning-text-formula-stopped.md`,
claude-web). Red by a doubled row in the fixture of the db crate: corrected after that run, not run locally. No real server.

After the review of #999, with 757493c1e (main and 0130) merged, local: the whole payroll crate 624 passed and 1 failed (a new test asked for a right the api role
does not have; corrected, passed on its own). Clippy of payroll, fmt and the contract check against the server's document are clean. Web: 74 files of the payroll module, 1,463 tests
passed, typecheck and eslint clean. No real server.

After the re-check (N1, q999-8, q999-9), on 7c62b3d61: 313 tests of the payroll library and of the five touched or related files passed (corrections, sheet pay, formula pay, half days, item
settings), clippy, fmt and the contract check clean. The whole crate was not run again.

## Conflicts or Warnings
Migration 0130 belongs to another branch and merges first: until then the test that wants the numbers without a gap is red here.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: server complete for allowances; no web part.
- Next concrete step: claude-db checks 0131, one reviewer; then s3a-1 (web).
- Run / open first: `crates/payroll/src/item_rules.rs`, `crates/payroll/tests/formula_pay_db.rs`.
- Review of #999 (BLOCK at aeaee2e52): corrected in the same branch, table in the card. Codes of new allowances are random now.
- Traps: a formula may be saved only when api and worker both run this release.
