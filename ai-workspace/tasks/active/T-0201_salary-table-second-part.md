# T-0201 — Salary table, second part: columns, filters, download, parts of an amount

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Payroll |
| Deliverable | The end result under Goal, usable from start to finish |
| Rows closed | P14, P15, P16, P17, P35, P41 of (private: Datropix_HR-private/ai-workspace/plans/2026-12-16_gap-coverage.md) |
| Role | claude-ux (short spec) → claude-backend → claude-web |
| Owner | claude-web (slices 1 and 2) |
| Status | ACTIVE: slice 1 merged (PR #493, 2026-12-17), slice 2 merged (PR #514, 2026-12-17), slice 3 not started |
| Priority | P0 |
| Depends on | T-0197 and T-0198 merged (same files) |
| Reviewer | claude-qa |
| Branch | task/T-0201-columns-filters (slice 1), task/T-0201-s2 (slice 2) |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / — |

## Goal
HR works the whole month in the salary table: he shows only the columns and people he needs, opens any amount to see what it is made of, postpones a loan instalment on the row, and downloads exactly what he sees.

## What exists today (code read at ea3cb9e2, nothing run)
- One table per run with search by name, "changed only" and "with warnings only" (`PayrollRunPage.tsx`); columns per named item come from `/v1/payroll/runs/{run_id}/columns`.
- The parts of an amount are on the payslip page, one person at a time.
- Excel comes only from the payroll report and does not follow the table.
- A loan instalment is postponed on the loan page (`/v1/loans/{loan_id}/postpone`).
- Who did what is in the company audit log, not on the run.

## Slices (each usable alone, in this order)
| # | Ends in | Who |
|---|---------|-----|
| 1 | Choose, order and sort columns, remembered per user; filter by department, job title, nationality and way of payment; totals follow the filter | claude-web, small read in claude-backend |
| 2 | Press an amount: its parts in a side panel (days, hours, rate, source) without leaving the table. Download what is shown as Excel | claude-backend → claude-web |
| 3 | Postpone a loan instalment from the row, with the rules and rights of the loan page. "What happened on this run": who, what, when | claude-backend → claude-web |

### Slice 1: spec (claude-web, 2026-12-16; role exception of claude-orch for the small server read)
Where: the employees table of a calculated run. Above it two buttons, "Filter" and "Columns"; one panel open at a time.

| Function | What it does | Decision |
|----------|--------------|----------|
| Filter | department, job title, nationality, way of payment; one value each, all must match, together with search and the two boxes | Only values the people of this run have, plus "non-Saudis" and "not recorded". Two departments with the same names are one value. Not remembered: nobody is hidden on the next visit without knowing it. A value that leaves the run after a recalculation is dropped |
| Totals | last row = sum of the rows shown, called "Total of those shown (n)" | Exact sums of the integer halalas the server sent. The boxes on top stay the whole run, and the page says so. On a phone the net total stands under its name |
| Columns | show, hide, move with two arrows (mouse, finger, keyboard); each item of the run can be a column of its own | The employee always stays first. Hidden means hidden on screen only: amounts and net do not change |
| Sorting | press a column head: words from the first letter, amounts from the largest; again: the other way; a third time: employee number | Empty values last. Hiding the sorted column ends the sorting. On a phone a choice above the table |
| Remembered | columns, order and sorting per membership (person in one company), in this browser | Column ids only, no names and no amounts. Another computer starts with the standard table. The old choice per browser is dropped once |
| Item not in this run | left out, with a note; it stays remembered | |
| Everybody shown | the box in the head ticks the filtered people, for one entry or the payslips | Payslips print by employee number, however the table is sorted |

Server: `employees[]` of the payslip list also has `nationality` (ISO alpha-3), under the same right as before (`payroll.run.read`). No migration, no new call.
Not in slice 1: filters before the first calculation (that table comes from the employee list, which has no names of departments and no way of payment); several values in one filter; a view saved on the server.

### Slice 2: spec (claude-web, 2026-12-17; role exception of claude-orch for the Excel read)
| Function | What it does | Decision |
|----------|--------------|----------|
| Press an amount | a panel beside the table: the payslip lines that make this amount, each with days or hours, rate, source and note, and their sum; overtime with the steps of T-0218 | Lines as the server stored them, nothing calculated in the browser but their integer sum. Net: earnings less deductions. Change from last month: both nets and the items that changed. Basic: also the days paid. Deductions: also what a legal limit carried over |
| Press a total | the items of those shown, with how many people have each | A zero is no button: nothing is in it |
| From there | "Open the whole pay" opens the employee's panel; closing leads back to the amount | |
| Download | one Excel file with the people shown, the chosen columns (opened items too) and their total | The browser sends ids and column names, never an amount; the server refuses anybody outside the run, an item the run does not have, and a table older than the last calculation (409 STALE: the page reads the run again and says so) |
| In the file | amounts are numbers to the halala, names are text; above the head: month, entity, how many of how many, and that the amounts may change while the run is not approved | Language of the screen. Days paid is a number; the change column has a word for somebody who was not in last month's run, as on screen. Audited with the people and columns, no amounts |
| Print | "print all of the run (n)" and, while a filter is on, "print those shown (n)" (q493-1) | Payslips stay in the order of employee numbers |

Not in slice 2: the parts of an amount before the first calculation; files of more than 2,000 people.

Out (do NOT do here):
- People missing from the run, hold and payment status (T-0150).
- Formula columns.
- Print layout of the table: the payroll report keeps that.

## Missing in cards that are being built (their card files are on open branches)
- **T-0197**: column choice, the filters above, the download, the parts panel, the instalment and the run log are not in what was built so far. The card file itself is missing on its branch.
- **T-0198**: one amount for "everyone in this department": the call takes chosen people (up to 500), so the table selects the filtered people here (slice 1). More than 200 payslips: the page asks for them in parts by itself and says so.
- **T-0198d**: whole days only; half a day is a question for the Owner before anybody builds it. No screen yet: T-0197 must take it. No card file on its branch.

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/payroll/** (read calls), backend/crates/reports/** (one Excel file), web/src/modules/payroll/**, its mocks and i18n files

## How an HR person tries it (invented data only, nobody explains)
1. Open a calculated run, hide two columns and filter one department: the totals follow.
2. Press the deductions of one person: the parts add up to the amount.
3. Download: the file has the same people, columns and order.
4. Select everyone shown and give them one amount.
5. Postpone an instalment on a row: recalculate, and the loan page shows the new date.

## States and error cases
- A remembered column that no longer exists in this run is left out with a short note.
- Filter with no result: the table says so and offers "clear".
- Run already sent: everything opens, nothing can be changed, and the reason stands above the table.

## To check at the official source
- Deduction limits stay as they are: R-DD-01, R-DD-02.

## Acceptance criteria
- [ ] A first-time user finds each function on the screen without help and finishes the steps above on the demo (QUALITY A.9).
- [ ] The downloaded file equals the table to the halala, with filters on (test).
- [ ] A postponed instalment is never deducted in the same month, also after a recalculation (test).
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Slice 1, 2026-12-16, run locally one file at a time: `tableView` 10, `runSelection` 17, `payroll` 20, `freeNames` 15, `runTable` 13, `employeePanel` 5, `cellEntries` 6, `lateChanges` 8, `returnedRun` 19, i18n 32: all pass.
  `editEntry`: 11 of 12; the one that fails ("the way back from the payslip") fails on main too and is repaired by `fix/editentry-after-panel`.
- Seen in a browser with invented data: Arabic at 1280 px (beside a side menu, the standard table needs no sideways scrolling) and at 375 px, English at 1280 px (there "Columns" wraps to a second line).
- Not tested: the Rust test (no cargo here, CI runs it), the real server, several hundred people, a screen reader, the steps on the demo by a first-time user.
- Slice 2, 2026-12-17, run locally one file at a time after main with #506 was merged in: `amountPanel` (new) 10, `tableView` 10, `runSelection` 17, `runTable` 13,
  `freeNames` 15, `payroll` 20, `editEntry` 14, `employeePanel` 5, `cellEntries` 6, `returnedRun` 19, the two model files 72, i18n 32: all pass; types and lint clean.
- Seen in a browser with invented data: table, both kinds of panel and the overtime steps in Arabic at 1280 px and 375 px, the table in English at 1280 px.
- Not tested: the Rust code and its tests (no cargo here: CI compiles and runs them), the file opened in Excel, the real server, several hundred people, a screen reader.

## Log
- 2026-12-16 claude-research: card created at claude-orch's order. Nothing built or run.
- 2026-12-16 claude-web: claimed for slice 1; spec written above before the build.
- 2026-12-17 claude-qa: PR #493 (slice 1) fast lane APPROVE + merged --no-ff to main. Checked by reading at d9d4217c + CI green: footer sums = integer halala sums over the filtered `rows` only, labelled "Total of those shown (n)" + note that the top boxes are the whole run; select-all ticks only `shown`, hidden ticks counted in the bar; storage = column ids + sort per `membership_id`, filters never stored; `nationality` added inside the `payroll.run.read` + tenant transaction of the payslip list; send/lock stay in the page header on the whole run. 5 notes q493-1..5 in T-0116. Review: `reports/reviews/2026-12-17_claude-qa_PR493_T-0201-slice1.md`.
- 2026-12-17 claude-qa: PR #514 (slice 2) fast lane APPROVE + merged --no-ff to main. Checked by reading at e1eae9e8 + CI green (rust incl. permission matrix, node, e2e, isolation, contract): `run_table::xlsx` requires `payroll.run.read` inside the tenant transaction before anything; ids not in the run / items not in the run refuse the whole file (index + NOT_IN_RUN only); `calculated_at` mismatch → 409 STALE; total row = integer halala sums of the rows written; all text via `write_string` (unit test: no `<f>`); audit `payroll.run.download_table` holds ids + columns, no amounts; >2,000 → 400 OUT_OF_RANGE, never cut. Web: panel parts = server lines summed as integers; total panel labelled "إجمالي الظاهرين" with people count; "print those shown" sends exactly the matching rows. Merge conflict in `PayrollRunPage.tsx` resolved: kept main's "money in doubt" filter, dropped the old print button (moved into `RunTableActions`). Web tests and Rust not run locally (low memory, no node_modules/cargo). 2 notes q514-1..2 in T-0116. Review: `reports/reviews/2026-12-17_claude-qa_PR514_T-0201-slice2.md`.
