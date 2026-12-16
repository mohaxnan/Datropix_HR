# T-0197 — The payroll run table is the place to work (web)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Payroll |
| Deliverable | Payroll work table (Owner, 2026-12-16) |
| Role | claude-web |
| Owner | claude-web |
| Status | DONE (PR 1 to 4 and the walk-6 fixes merged; PR 4 #475 merged 2026-12-16) |
| Priority | P0 |
| Depends on | T-0180 (#412, merged) |
| Reviewer | claude-qa |
| Branch | task/T-0197-run-table |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / 2026-12-16 |

## Goal
HR adds, deducts and enters overtime in the table of an open run, without looking for another tab.

## Scope
- PR 1 (this one): the buttons in each row, what is not calculated yet, one bar to recalculate, why a closed run cannot be changed.
- The way back (small PR): a cell opens its entries; delete.
- PR 2: choosing employees; payslips; one entry for many; optional columns.
- PR 3: edit an entry; work days; the files of an entry in the cell's list.
- PR 4: the employee's side panel. Later: filters, a download of what the table shows, who is not in the run and why.
- Out: server and contract (T-0198, T-0198d), file on an entry (#419), `web/src/modules/loans`.

## Server contract for PR 2 and PR 3 (full text: card T-0198)
- Payslips of a selection or the whole run: `POST /v1/payroll/runs/{run_id}/payslips/pdf` (#440). At most 200 people a file; above that the user
  chooses a part and the page says why.
- The same entry for many: `POST /v1/payroll/runs/{run_id}/entries/bulk` (#441). All or nothing, a reason per person, one `idempotency_key` per opened form.
- Facts per row: `employees[]` in `GET …/payslips` (#442): number, department, job title, payment method.
- For part 3: edit an entry (#450, `PATCH` with `expected_version`), work days (#447, card T-0198d), and the file of an entry (#419): `EntryFilesButton` with the count in the list that a cell opens, see card T-0111. Excel: T-0170.

## Files / areas locked
- web/src/modules/payroll/{PayrollRunPage,RunTableEntries,EntryDialog}.tsx · runEntries.ts · runTable.test.tsx
- web/src/modules/payroll/{CellEntriesDialog,cellEntries.test,RunSelection,runSelection.test}.tsx · runSelectionModel.ts · payrollApi.ts · payrollTypes.ts
- web/src/modules/payroll/{WorkDays,editEntry.test,EmployeePaySections,PayslipPage,payrollUi}.tsx · payrollModel.ts · entryMonth.ts
- web/src/modules/payroll/{EmployeePayPanel,EntryList,employeePanel.test}.tsx · lineSource.ts
- web/src/mocks/payrollHandlers.ts
- web/src/modules/payroll/{employeePay,freeNames}.test.tsx · packages/i18n/locales/{ar,en}/payroll.json

## Acceptance criteria (PR 1)
- [x] 1. Each row of an open run has «+ إضافة», «+ ساعات», «+ حسم». The form opens for that employee and that kind: name, amount or hours, note.
- [x] 2. After saving, the cell shows the amount at once with «لم يُحسب بعد»; the table keeps its place, its search and the focus.
- [x] 3. One bar at the bottom of the window says how many items are new or deleted, with the only «أعد الحساب» button. Sending is refused as before.
- [x] 4. A run that is not open, or a reader without the right, gets the reason in words and who can open it.
- [x] 5. A run never calculated lists the employees of its legal entity, so the month can be filled in first.
- [x] 6. On a phone the three buttons and the marks stand under the name.

## Acceptance criteria (small PR after PR 1: the way back, q444-1..3)
- [x] 1. «لم يُحسب بعد» in a cell is a button. It opens this employee's entries of that kind: name, amount or hours, note, delete with a confirmation.
- [x] 2. After a recalculation the cell keeps a button «أُدخل هذا الشهر» with the sum entered, so one sees which part of the column it is (q444-3).
- [x] 3. Hours carry the unit «ساعة» in the column of riyals (q444-2).
- [x] 4. After the last entry is deleted the focus is on the row's «+» of that kind, ready for the right amount. A closed run or a reader gets the list without delete.

## Acceptance criteria (PR 2)
- [x] 1. Employees can be ticked one by one or all that are shown. The search keeps the ticks, and the bar says how many it hides.
- [x] 2. «طباعة القسائم المحددة» and «طباعة كل القسائم» download one PDF. Progress, "busy, try again", "too many" and who has no payslip are said in words.
  More than 200 people are offered as parts of 200. The page says when the file says «مسودة» or misses changes not calculated.
- [x] 3. One addition, deduction or overtime for everybody ticked, with one note. The form shows the names and the sum; nobody gets it if one is refused,
  and one button goes on without those. A lost answer can be sent again without a second entry.
- [x] 4. Department and job title under the name; department, job title and payment method as columns on request, remembered in this browser.
  On a phone they stay under the name, with «لا حساب بنكي مسجل» where that is so.
- [x] 5. A closed run or a reader can tick and print, not add.

## Acceptance criteria (PR 3)
- [x] 1. In the list a cell opens, and in the entries tab, an entry of an open run has «edit»: name, amount, hours, days or note. Only what changed is sent.
- [x] 2. The cell and the bar say it is edited and not calculated. A change of the note alone asks for no recalculation.
- [x] 3. Somebody else changed or deleted the entry, or the run closed: said in words, and what was typed stays in the form.
- [x] 4. An addition or a deduction can be entered as 1–31 work days instead of an amount, with a required note, also for many employees.
- [x] 5. The payslip page shows the paid days of the month and each reason for unpaid ones. In the table: a line under the name when something
  moved the days, and a column on request.
- [x] 6. Each entry in the cell's list has its files button with the count (#419).

## Acceptance criteria (PR 4, the employee's panel)
- [x] 1. The name in a row opens a panel beside the table: net, earnings and deductions with the totals, work days, what a legal limit moved, warnings.
- [x] 2. Each item says where it comes from (contract, fixed item, attendance, leave, loans, penalties, social insurance, entered this month), with the
  hours or days and the note it was entered with.
- [x] 3. What was entered this month can be added to, edited, deleted and given files there. The panel stays open and says that the net does not have it yet.
- [x] 4. Links to the payslip and the employee's file. Closing gives the focus back to the name.
- [x] 5. Before the first calculation it shows what was entered and says why there is no salary. A reader or a closed run: no changes.

## Decisions
- The name opened the payslip before; it now opens the panel, and the payslip is one press further.
- The panel has no recalculation of its own: it says to close it and press «أعد الحساب», which is in the bar or in the refusal message.
- An edit is marked as not calculated only on the screen where it was made: the entry has no `updated_at`, and none will come. After a reload an
  entry with `version` above 1 says that it was changed after it was entered, and, while the run has changes, that the last calculation may not
  have it. A changed note raises the version too, so it is never called "not calculated" for that alone.
- No files in the edit form: the list has the button for them. No edit in the employee's own file page, and no day section in the employee's own view yet.
- After one entry for many is saved the ticks are cleared: pressing the button again by habit must not enter it twice.
- A whole run over 200 is cut on the screen before it is asked; the server makes one file of a company at a time, so the parts are taken one by one.
- «أُدخل هذا الشهر» is what was entered, not "of which": the calculation may take less of a deduction (monthly limit).
- The bar counts new and deleted items apart. After a reload a deletion can no longer be known (see "Server lacks"), and one sum would then be wrong.
- Marks compare an entry's `created_at` with the run's `calculated_at`, both from the server, never the browser's clock.
- After a recalculation the old salaries stay on screen until the new ones are read, with their marks: a number is never shown as calculated when it is not.

## Evidence
- Payroll tests, one worker: 171 passed (13 new in `runTable.test.tsx`; after the last wording change those 13 ran again, not the rest). i18n: 32 passed.
- Two tests of `freeNames.test.tsx` now open the run as a reader without the manage right, because the add buttons stand between the numbers they
  compare; two of `employeePay.test.tsx` look for the new bar instead of the old notice.
- tsc, eslint, stylelint and the production build (bundle budget) clean.
- Looked at in Edge with mock data, Arabic, 1280 and 375 px: draft run, table, form, saved, refused sending, recalculated, locked run. No sideways
  page scroll. From pressing «+ حسم» to the marked cell: one form, three fields, two presses. A script did it in 3 seconds; no person was timed.

- The way back: 6 new tests in `cellEntries.test.tsx`; payroll and me, one worker: 197 passed. i18n 32 passed; tsc, eslint, stylelint and the
  production build clean. Four older expectations now look past the new button. Looked at in Edge, Arabic, mock data, 1280 and 375 px: marks, list,
  confirmation, recalculated, list again; no sideways page scroll.

- PR 2: 16 new tests in `runSelection.test.tsx`. Payroll and me, one worker: 212 passed; one phone test was added after that run and its file passed alone (16). i18n 32 passed; tsc, lint and build clean.
  Looked at in Edge, Arabic, mock data, 1280 and 375 px: ticked, printed, one deduction for three, saved, columns, locked run; no sideways page scroll.

- PR 3: 10 new tests in `editEntry.test.tsx`. The payroll test files one at a time (not the full suite). After the merge with main: editEntry 10, runSelection 16, cellEntries 6, entryFiles 17, freeNames 15, runTable 13 passed; payroll 22 of 23, the one was an English text that expected the Arabic comma, corrected and passed alone. Before the merge only: employeePay 19, payrollModel 58, entryMonth 13, handover 11, returnedRun 19. i18n 32 passed. tsc and eslint (payroll and mocks) clean.
  Looked at in Edge, Arabic, mock data, 1280 and 375 px: work days entered, marks, recalculated, list, edit, edited mark, payslip page; no sideways page scroll. Production build and bundle budget clean.

- PR 4: 5 new tests in `employeePanel.test.tsx`. Passed one file at a time on the tree with #472: employeePanel 5, runTable 13, runSelection 17, cellEntries 6, editEntry 11, lateChanges 8, entryFiles 17, payroll 20, freeNames 15, handover 11, employeePay 19, returnedRun 19, i18n 32.
  Seen in Edge with mock data at 1280 and 375 px.

## Not tested
- PR 4: not against the real server. The source of a deduction for an advance is read from its code when its entry was deleted after the calculation.
- PR 3: the files button and the "changed meanwhile" messages were not opened in the browser (tests only). Not against the real
  server: edit needs #450, days need #447. Without them an entry has no `version`, so no edit button is shown; the days choice is shown and would be refused.
- PR 2 against the real server: the entry for many needs #441 and the facts need #442; without #442 the columns are simply not offered. The PDF itself
  was not looked at (the mock sends an empty one).
- The real server and the demo; a real phone; a screen reader; a run with hundreds of employees.

## Server lacks (for T-0198)
- How many changes are not calculated, deletions included: the run only says `needs_recalculation`.
- Who is in a run before its first calculation: the web lists the active employees (first 200 of the company) and the server refuses the others.
- An approved run cannot be opened again by anyone; the page says so.

## Log
- 2026-12-16 claude-qa: PR 4 (#475 @ 4fd66bb4, the employee's panel) fast lane APPROVE + MERGED to main (local --no-ff, noreply) after #472 landed;
  merged with #476 (T-0222) cleanly, merged PayrollRunPage/CellEntriesDialog read whole, payroll.json has one `panel` key. No blocker; q475-1..5 in
  T-0116; review reports/reviews/PR-475_T-0197-employee-panel_review.md. Reading + CI (ci-gate green); no local tests, no browser. Card done.
- 2026-12-16 claude-web: PR 4 (the employee's panel), branch `task/T-0197-employee-panel`, on top of #472. Card back from done to review for it.
- 2026-12-16 claude-web: PR 3 updated: #457 merged in; the red test of PR 3 was a late focus (amount instead of days: the focus came with the next
  frame and took the keys of the next field). The focus now moves with the press. After a reload a corrected entry says so.
- 2026-12-16 claude-web: PR 3 (edit, work days, files in the cell's list; q451-3, q452-1, q452-2), branch `task/T-0197-run-table-3`.
- 2026-12-16 claude-web: PR 2 (ticking, payslips, one entry for many, facts in the row), branch `task/T-0197-run-table-2`.
- 2026-12-16 claude-web: small PR for q444-1..3 (the way back from the table), branch `task/T-0197-entries-of-cell`.
- 2026-12-16 claude-web: created; PR 1 built, moved to review.
- 2026-12-16 claude-qa: small PR (#451 @ 65327b8c, q444-1..3) fast lane APPROVE + MERGED to main 9c2e8fa2 (redone on main 4c76450c; the first local merge 38f5b0d7 predated #441 and was dropped) (local --no-ff, noreply).
  No blocker; q451-1..5 in T-0116. Reading + CI (ci-gate green); no local tests, no browser. Card stays in review: PR 2 and PR 3 follow.
- 2026-12-16 claude-qa: PR 1 (#444 @ 953fc3e5) fast lane APPROVE + MERGED to main (local --no-ff, noreply). No blocker; q444-1..8 in T-0116.
  Reading + CI (ci-gate green at the head); qa ran no local tests and no browser (low-memory machine, no node_modules). Card stays in
  review: PR 2 and PR 3 follow.
- 2026-12-16 claude-qa: PR 2 (#452 @ c70e6f97: tick, print payslips, one entry for many, facts) fast lane APPROVE + MERGED to main
  (local --no-ff, noreply, after #451 and #442, one push). No blocker; q452-1..6 in T-0116; review
  reports/reviews/2026-12-16_claude-qa_PR-442-452_T-0198-T-0197.md. Reading + CI per PR head; no browser. Card stays in review: PR 3 follows.
- 2026-12-16 claude-web: small PR, branch `task/T-0197-bar-test-tie`: the red node job of #448 and #454 (the mock gave a calculation and the next entry one
  millisecond, so the entry counted as calculated) and q452-3 (who of the ticked has no payslip is named before the print).
- 2026-12-16 claude-qa: #457 @ 01029cc4 (bar test: the cause was real — the mock stamped a calculation and the next entry in one millisecond; the test now
  freezes the clock to reproduce it and the mock keeps the order, not a longer timeout) and PR 3 #455 @ c3c382f7 (edit with `expected_version`, stale/gone
  said and typed text kept, days need a note, reasons in ar/en, types match the contract) fast lane APPROVE + MERGED (local --no-ff, noreply, one push).
  q457-1..2, q455-1..4 in T-0116. Reading + CI per head; no local tests, no browser. All PRs on main → card done.
- 2026-12-16 claude-web: small PR, branch `task/T-0197-walk6`: five faults of demo walk 6 (phone menu, width at 1280, order of the fields, words on
  the marks, how overtime is made).
