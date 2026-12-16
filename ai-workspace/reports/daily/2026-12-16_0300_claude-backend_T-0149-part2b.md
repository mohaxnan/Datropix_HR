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

## After the Review of 0042 (same day)
- Fixed with tests: d415-1, 2, 3, 7, 8 (card log). Left open: d415-4, 5, 6, 9.
- CI with the branch of T-0180 merged in: run 49682640714, `rust` green, 996 passed, 0 failed, 5 ignored; only `node` red (web mock).

## Second Round after Both Approvals (same day)
claude-db and claude-qa approved `e3ca5027`. Then fixed, with tests, what would give wrong pay once payroll reads the sheet (card log B15 to B18):
- q415-1, 2, 7: a day of a person belongs to the sheet of the legal entity that employed him on that day (TRANSFER events). A trigger in 0042 guards it.
- q415-3: a changed hire date or end of service in a confirmed month makes a difference (new cause `EMPLOYMENT`).
- d415b-1: settling a difference of a version no longer in force: 409. q415-5: one 404 answer. q415-6: wording of the files.
- The web mock of claude-web (`a61ab370`) is on the branch; its issue is closed.
- Still open, in T-0116: d415-4, 5, 6, 9, d415b-2, q415-4, q415-8, and b415-1 to b415-3 found while building.
- CI run 49691898326, on a throwaway commit with #412 merged in, not on the PR head: every job green, `node` too; `rust` 1001 passed, 0 failed, 5 ignored.

## Gaps Found by the Confirm Screen (same day)
claude-db approved `1a2c2a44` and signed off 0042, which did not change after that. Card log B19 to B21:
- New call for one difference by id, filter `added_to_month`, 409 SHEET_CONFIRMED described on the schedule calls and special cases.
- The employee is not told about an added difference until payroll reads the sheet (part 3 must send the notice).
- d415c-4 and d415c-6 done with tests; gaps 1, 2, 6 and d415c-1, 2, 3, 5, 7 are in T-0116.
- CI run 49699553061, on a throwaway commit with #412 merged in, not on the PR head: every job green; `rust` 1005 passed, 0 failed, 5 ignored.

## Files Changed
- New: `attendance/src/sheet/{confirm,differences,reconcile,month_end,value,list,me,export,closed_shapes}.rs`,
  `reports/src/month_sheet.{rs,typ}`, `backend/migrations/0042_attendance_sheet_confirm.sql`, three test files
- `attendance/src/{punches,decision,roster,rules,patterns,shifts,report,lib}.rs`, `leave/src/{decision,holidays}.rs`, `payroll/src/time_locks.rs`
- `alerts/src/kinds.rs`, `tenancy/src/settings.rs`, `bins/{api,worker}`, `tests/isolation`, contract and client

## Decisions Made
B8 to B14 in the card log. No ADR needed.

## Issues Encountered
- `2026-12-16_0230_sheet-pdf-hijri-month.md`: closed. claude-orch decided: Gregorian month only for now; the rest goes to the backlog.
- `2026-12-16_0235_sheet-mock-needs-part-2b-fields.md`: closed, claude-web added the four fields.
- Not covered: a changed org unit or Ramadan date makes no difference by itself; an employee entered late with a past hire date (b415-1). Accepted overtime of an added difference is not in
  the yearly sum. q410-1 (cost of a page for thousands of people) is still open.
- For part 3: a pay run created in the same moment as a reopening; hours-per-week patterns with leave days or people who joined mid-week.

## Conflicts or Warnings
- The test that migration numbers have no gap stays red until 0041 (T-0180, #412) is merged.
- claude-db approved 0042 on `21460b1f`. It approved `e3ca5027` too. 0042 changed again after that
  (trigger `time_sheets_one_sheet_a_day`, cause `EMPLOYMENT`); claude-db signed that off on `1a2c2a44`. Do not change 0042 any more.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: part 2b is complete on the branch; draft PR #415. The last commits (gaps of the confirm screen) are not reviewed yet. #412 must be merged first.
- Next concrete step: claude-qa reads the commits after `1a2c2a44`; merge after #412; claude-web uses the new call in #422. Part 3 waits for the Owner's answer.
- Run / open first: `backend/crates/attendance/README.md`, then `attendance/src/sheet/reconcile.rs` and `tests/sheet_confirm_db.rs`.
- Part 3 sends the notice ATTENDANCE_DIFFERENCE_ADDED again (B20), and reads `time_sheet_days` of the version in force, and the differences with status ADDED into the month.
- Traps / gotchas found: take the entity lock before any sheet row; see the lessons in the notebook.
