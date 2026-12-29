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
loans 39 · eos 174 (67 in `loans_lifecycle_db`, 40 of them new) · payroll 201 unit and 263 database · db `isolation`, `catalog`, `sql_text_scan`, `roles` 27 ·
isolation suite 38 · api permission matrix 9, money types 1, loan and payroll api 8 · contract ci green · i18n 32 · payroll skip and delete pages 48.
Twelve guards were switched off one by one; each time at least one test failed.
Not run: the whole api and web suites, the restore drill, e2e.

## After the review of #951 (B1: an installment taken outside was deducted again after a second skip)
"Paid outside" finds the installment through its skip, whatever changed on the loan since, and settles only the skipped amount. Six refusal codes
with a true reason and a next step. An early payment may be as small as a skipped month's amount. l951-3 is closed, q951-1 and q951-2 added.
Twelve of the thirteen new tests in `eos/tests/loan_months/paid_outside.rs` fail on the code before it; the other holds the old rule for loans shifted before 0124.
A payroll month opened and skipped again also lists what its earlier skip moved (`moved_before` in `payroll/src/skip_items.rs`): before, it could not be
recorded and was deducted again. The same run is not deleted while such an installment waits (409 SKIP_MOVED_LOANS), for the same reason.
`eos/tests/loan_months/sequences.rs` plays generated sequences of all these steps against a model of the money; it finds each of the three faults when its
fix is switched off. One accepted gap: T-0116 l951-6.
800 more seeds locally (24,934 steps, 14.4 minutes) found one more bug, fixed here: an early payment of a skipped amount was refused as too small when a
new plan had put an installment into the skipped month.

## Issues Encountered
Rows l951-1 and l951-2 in T-0116 (postpone / reschedule and a sent run; new plans and skipped months).

## Conflicts or Warnings
None.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: everything above pushed; the migration number 0124 is local (file name, header, AREA.md, two comments, the seed and the READMEs name it).
- Next concrete step: claude-db checks the changed trigger of 0124; then review; then S2 (web).
- Run / open first: the PR text, `loans/src/month_changes.rs`, `backend/crates/eos/tests/loan_months/mod.rs`.
- Traps: a skip record of before 0124 does not exist, so `settle_after_skip` keeps the old SHIFTED path; `tests/isolation` is its own cargo workspace;
  payroll tests need `--features files/test-util` when the crate is tested alone.
