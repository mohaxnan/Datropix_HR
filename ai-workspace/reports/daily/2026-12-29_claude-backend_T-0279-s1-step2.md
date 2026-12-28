# Daily Report
Agent:       claude-backend
Date:        2026-12-29
Phase:       Phase 4 — Core HR
Tasks:       T-0279 S1 (ACTIVE, built, waits for the second check of migration 0124 and the review)
Short Title: Loan month skip, undo, amount change: server built

## What Was Done
Skip, undo and amount change of one loan month, the read with skipped months, the Owner's rule for a skipped payroll month (one installment moves),
the payroll port that locks the runs first, API, contract, client, texts of the payroll skip pages, tests, isolation rows. PR #951 (draft).

## Files Changed
`backend/crates/loans` (`month_changes.rs`, `month_plan.rs` new), `backend/crates/payroll` (`time_locks.rs`, `skip_items.rs`, `runs.rs`, texts), `backend/bins/api`,
migration 0124, `contracts/openapi.yaml`, the generated client, `payroll.json` in both languages, `tests/isolation`, the db fixtures, the restore-drill seed.

## Test numbers (local, PostgreSQL 17)
loans 39 · eos 150 (43 in `loans_lifecycle_db`, 16 of them new) · payroll 201 unit and 263 database · db `isolation`, `catalog`, `sql_text_scan`, `roles` 27 ·
isolation suite 38 · api permission matrix 9, money types 1, loan and payroll api 8 · contract ci green · i18n 32 · payroll skip pages 34.
Twelve guards were switched off one by one; each time at least one test failed.
Not run: the whole api and web suites, the restore drill, e2e.

## Issues Encountered
Rows l951-1 to l951-3 in T-0116 (postpone / reschedule and a sent run; new plans and skipped months; two installments of one loan in one skipped month).

## Conflicts or Warnings
None.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: everything above pushed; the migration number 0124 is local (file name, header, AREA.md, two comments, the seed and the READMEs name it).
- Next concrete step: claude-db checks the changed trigger of 0124; then review; then S2 (web).
- Run / open first: the PR text, `loans/src/month_changes.rs`, `backend/crates/eos/tests/loan_months/mod.rs`.
- Traps: a skip record of before 0124 does not exist, so `settle_after_skip` keeps the old SHIFTED path; `tests/isolation` is its own cargo workspace;
  payroll tests need `--features files/test-util` when the crate is tested alone.
