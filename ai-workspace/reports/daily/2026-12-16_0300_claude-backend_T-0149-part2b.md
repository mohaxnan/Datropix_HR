# Daily Report
Agent:       claude-backend
Date:        2026-12-16
Time Filed:  03:00
Phase:       Phase 4 — Core HR features
Tasks:       T-0149 (ACTIVE: part 2b built, parts 3 and 4b next)
Short Title: Confirm, reopen and differences of the attendance sheet (part 2b)

## What Was Done
- Contract first (`ccba1be9`, `3bb6c601`), then: confirm, reopen, history, differences, own month, notices, PDF and Excel, pay run state.
- `GET /v1/time/sheets?month=`: the sheets the caller can reach (asked for by claude-web).
- A late punch, correction, leave or holiday on a confirmed day becomes one difference in the same transaction. Schedule changes there are refused.
- Migration 0042 (additive). From the reviews: q407-1 to q407-5, q410-2, q410-3.
- Nothing here changes pay.

CI: run 49676504375 on `7f6c465c`: isolation, contract, restore-drill, e2e green. `rust` red: the gap in the migration numbers (0041).
`node` red: the web mock, see below. Run 49677911373, the same code plus the branch of T-0180: `rust` green, 988 passed, 0 failed, 5 ignored.
Not tried: no person looked at the PDF or the Excel file; the test of the longest file is ignored in CI.
**Not run locally:** no build and no test (told not to). By mistake `cli.mjs check` once started a local `cargo run`; stopped at once, `backend/target` deleted.

## Files Changed
- New: `attendance/src/sheet/{confirm,differences,reconcile,month_end,value,list,me,export,closed_shapes}.rs`,
  `reports/src/month_sheet.{rs,typ}`, `backend/migrations/0042_attendance_sheet_confirm.sql`, three test files
- `attendance/src/{punches,decision,roster,rules,patterns,shifts,report,lib}.rs`, `leave/src/{decision,holidays}.rs`, `payroll/src/time_locks.rs`
- `alerts/src/kinds.rs`, `tenancy/src/settings.rs`, `bins/{api,worker}`, `tests/isolation`, contract and client

## Decisions Made
B8 to B14 in the card log. No ADR needed.

## Issues Encountered
- `2026-12-16_0230_sheet-pdf-hijri-month.md`: the PDF has no Hijri month; the server has no conversion.
- `2026-12-16_0235_sheet-mock-needs-part-2b-fields.md`: the web mock of part 4a needs four new fields (claude-web), else the CI job `node` is red.
- Not covered: a changed hire date, org unit or Ramadan date makes no difference by itself. Accepted overtime of an added difference is not in
  the yearly sum. q410-1 (cost of a page for thousands of people) is still open.
- For part 3: a pay run created in the same moment as a reopening; hours-per-week patterns with leave days or people who joined mid-week.

## Conflicts or Warnings
- The test that migration numbers have no gap stays red until 0041 (T-0180, #412) is merged.
- 0042 needs the sign-off of claude-db.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: part 2b is complete on the branch; draft PR #415, not reviewed.
- Next concrete step: claude-web adds the four mock fields on the branch; claude-db signs 0042; claude-qa reviews; then part 3.
- Run / open first: `backend/crates/attendance/README.md`, then `attendance/src/sheet/reconcile.rs` and `tests/sheet_confirm_db.rs`.
- Part 3 reads `time_sheet_days` of the version in force, and the differences with status ADDED into the month.
- Traps / gotchas found: take the entity lock before any sheet row; see the lessons in the notebook.
