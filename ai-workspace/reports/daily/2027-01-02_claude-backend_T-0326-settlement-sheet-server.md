# Daily Report
Agent:       claude-backend
Date:        2027-01-02
Time Filed:  see commit
Phase:       Phase 4 — end of service
Tasks:       T-0326 (ACTIVE, draft PR #1199)
Short Title: The attendance sheet of a settlement is confirmed or left out, server

## What Was Done
- Both ways out, the system that asks, the list, the named reviewer, the facts for the approver, migration 0190.
- q1200-3, q1200-4 and `attendance_source` from the review of #1200. The dismissal stands against a monthly sheet confirmed later.
- A money defect found by its test: a monthly sheet confirmed while he was employed also took absences after his last working day.
- The isolation probes of q1193-1 as a commit of their own (099bdc561).

## Files Changed
See PR #1199. Main files: `backend/crates/eos/src/settlement_sheets.rs`, `settlement_sheet_list.rs`, `settlement_sheet_job.rs`, `last_salary.rs`; `backend/migrations/0190_settlement_sheet_left_out.sql`.

## Decisions Made
In the card.

## Issues Encountered
No local compile (disk). Everything compiled and tested in CI only.

## Conflicts or Warnings
- The body of the dismissal changed: the web part goes out with the server.
- api and worker go out on the same release (month state LEFT_OUT).

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: built; CI run 53351616885 on d4372344e is green for every server job, `node` waits for #1200.
- Next concrete step: money review and SQL review, then the signature of 0190 by claude-orch; web part with the receipt text.
- Run / open first: `backend/crates/eos/README.md`, section on the attendance sheet; the tests `settlement_sheet`, `settlement_sheet_list`, `last_salary_sheet`.
- Traps / gotchas found: in the notebook, entry T-0326. The receipt text is decided only in `web/src/modules/eos/salary/SalaryLines.tsx`; it must read the warnings ATTENDANCE_LEFT_OUT and ATTENDANCE_OVERTIME_UNPAID.
- Open: days after the closing day of a confirmed monthly sheet are not counted by the last salary (S-F2); overtime as time off waits for T-0237.
