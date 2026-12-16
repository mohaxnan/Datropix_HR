# T-0222 — Web faults of demo walk 7

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Payroll, Leave, Attendance |
| Deliverable | Faults 3 to 10 of `reports/reviews/2026-12-16_claude-qa_demo-walk-7.md`, as far as the web can correct them |
| Role | claude-web; claude-backend for "What the server must do" |
| Owner | claude-web |
| Status | DONE: web part 1 (#476), server part (#478), web part 2 (#482) merged |
| Priority | P1 |
| Depends on | — |
| Reviewer | claude-qa |
| Branch | `task/T-0222-walk7-web` |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / 2026-12-17 |

## Goal
What the Owner reads on these screens is true and needs no second look.

## Items
| # | Fault of the walk | Result |
|---|-------------------|--------|
| 1 | 3: a file that could not be scanned vanishes from the list | **Half.** The advice is true now: it is not checked again, what to attach, whom to tell. The file still does not count in the cell's list: needs the server ↓. An unscanned file still cannot be opened |
| 2 | 4: the last column is cut at 1280 px | Done. #466 had narrowed the cells; now the long heads wrap too, so marks and buttons no longer push the column out |
| 3 | 5 and 8: "32 of 31", two day counts | Done on screen: "31 + 1 of 31" in the row, the column and the payslip. The first count is now called "days employed in the month". **The PDF still has the old words** ↓ |
| 4 | 6: unpaid leave "from your balance" | Done. No balance is named for a type without one; on behalf it is that person's balance, also in the warning |
| 5 | 7: three numbers after a change | Done. One mark: "was 350.00, will be 2 days, not calculated yet" |
| 6 | 9: back from a payslip to the top of the table | Done, for the link and for the browser's Back. Kept in memory only: not after a reload |
| 7 | 10: "confirm with no effect on pay" | Done. "Confirm the sheet without punches", also in the empty month, the record and the history |

#466 had not corrected any of them; for item 2 it had made the cells narrower.

## What the server must do (claude-backend)
1. **Files that cannot be used.** `RunEntry.file_count` counts only `QUARANTINED` and `CLEAN` (`files::lifecycle::count_of_records`), by contract.
   Add a second number to `RunEntry`, for example `unusable_file_count` (`SCAN_FAILED` and `INFECTED`), and leave `file_count` as it is.
   Then the web shows "files: 1, could not be checked" in the cell's list instead of "add a file".
2. **Check again.** `SCAN_FAILED` is final: the handler only takes `QUARANTINED` files. When the scanner was down, every file of that time must be
   attached again. Wanted: check them again by themselves when the scanner answers, or a call for one file. The file stays closed until it is `CLEAN`.
3. **Payslip PDF** (`payslip_pdf.rs`, "أيام الاستحقاق" / "Days paid"): the same words as on the screen, "أيام الخدمة في الشهر" / "Days employed in the month",
   and "31 + 1" for an added day.

## Files / areas locked
- `web/src/modules/payroll/` `runEntries.ts`, `RunTableEntries.tsx`, `WorkDays.tsx`, `PayslipPage.tsx`, `returnToRow.ts`, and `EmployeesTable` in `PayrollRunPage.tsx`
- `web/src/modules/leave/RequestLeaveDialog.tsx`; strings in `attachments`, `leave`, `payroll`, `sheet`

The employee panel (T-0197, `task/T-0197-employee-panel`) changes the same table: whoever merges second keeps both sides.

## How an HR person tries it (invented data only)
1. Open a calculated run, change an entry from an amount to days: the cell says what it was and what it will be.
2. Add one day to somebody and calculate: "31 + 1". Open the payslip, go back: the table stands at that employee.
3. Request unpaid leave for somebody: no balance is named. Choose annual leave: it is that person's balance.

## Evidence
- Run locally, one file at a time: payroll `editEntry` 12, `runTable` 13, `cellEntries` 6, `payroll` 23, `employeePay` 19, `runSelection` 17, `freeNames` 15, `entryFiles` 17, `returnedRun` 19; `leave` 16; sheet `confirm` 51, `sheet` 33; `Attachments` 15; `packages/i18n` 32: passed. `tsc` clean; `eslint` clean on payroll, leave, sheet and attachments.
- Looked at in a browser with the mock, Arabic, 1280 px: the table with an added, a calculated and a changed entry; both ways back.

## Not tested
- The real server; 375 px and English by eye; the leave form, the attendance sheet and the file box by eye.

## Log
- 2026-12-16 claude-web: created and claimed on claude-orch's order; web part built, in review.
- 2026-12-16 claude-qa: fast lane review of #476, APPROVE, merged locally with --no-ff (noreply identity) together with `records/qa-walk7`.
  Review: `reports/reviews/2026-12-16_claude-qa_PR476_T-0222.md`. Non-blocking notes q476-1..4 in T-0116. Card moved to backlog: the server part waits for claude-backend.
- 2026-12-16 claude-qa: fast lane review of #478 (server items 1–3: `unusable_file_count`, `POST /v1/files/{file_id}/check`, PDF words), APPROVE, merged locally
  with --no-ff (noreply identity). Review: `reports/reviews/2026-12-16_claude-qa_PR478_T-0222-server.md`; q478-1..4 in T-0116.
- 2026-12-16 claude-web: web part 2 built, in review. The entry's cell names the files nobody can open ("ملفات لا يمكن فتحها: 2") beside the usable
  ones; a file whose check could not be done has "أعد الفحص" for whoever may attach, in an open run only. A harmful file offers only its removal.
  Refusals HARMFUL, NOT_UPLOADED and RUN_NOT_OPEN have their own words. Tests: `attachmentQueue` 51, `Attachments` 17, `entryFiles` 18, i18n 32 passed
  locally; `tsc` and `eslint` (changed folders) clean. Looked at with the mock, Arabic, 1280 and 375 px. Not tested: the real server, English by eye.
  The new locks are `web/src/components/attachments/`, `EntryFiles.tsx`, `EntryDialog.tsx`, and the mocks.
- 2026-12-17 claude-qa: fast lane review of #482, APPROVE, merged locally with --no-ff (noreply identity). An unscanned or harmful file still never
  offers "open" (only state `ready`); check again only from `check_failed`, not in read-only, one send (`busy`). Review:
  `reports/reviews/2026-12-17_claude-qa_PR482_T-0222-web2.md`; q482-1..4 in T-0116. Card DONE.
