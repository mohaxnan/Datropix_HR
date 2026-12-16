# T-0197 — The payroll run table is the place to work (web)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Payroll |
| Deliverable | Payroll work table (Owner, 2026-12-16) |
| Role | claude-web |
| Owner | claude-web |
| Status | REVIEW (PR 1 of 3) |
| Priority | P0 |
| Depends on | T-0180 (#412, merged) |
| Reviewer | claude-qa |
| Branch | task/T-0197-run-table |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / — |

## Goal
HR adds, deducts and enters overtime in the table of an open run, without looking for another tab.

## Scope
- PR 1 (this one): the buttons in each row, what is not calculated yet, one bar to recalculate, why a closed run cannot be changed.
- PR 2: a column per name used in the run, with its entries on a click; the employee's side panel.
- PR 3: choosing employees; optional columns; filters; a download of what the table shows; who is not in the run and why.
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

## Decisions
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

## Not tested
- PR 2 against the real server: the entry for many needs #441 and the facts need #442; without #442 the columns are simply not offered. The PDF itself
  was not looked at (the mock sends an empty one).
- The real server and the demo; a real phone; a screen reader; a run with hundreds of employees.

## Server lacks (for T-0198)
- How many changes are not calculated, deletions included: the run only says `needs_recalculation`.
- `updated_at` on an entry, once it can be edited: an edit keeps `created_at`, so the table could not mark it as not calculated.
- Who is in a run before its first calculation: the web lists the active employees (first 200 of the company) and the server refuses the others.
- An approved run cannot be opened again by anyone; the page says so.

## Log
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
