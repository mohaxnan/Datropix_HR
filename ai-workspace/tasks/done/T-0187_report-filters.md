# T-0187 — Reports keep the chosen legal entity, and other faults of demo walk 2

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR in shadow mode |
| Deliverable | `reports/reviews/2026-12-16_claude-qa_demo-walk-2.md`, faults 1, 3, 5, 6, 7 |
| Role | claude-web |
| Owner | claude-web |
| Status | DONE |
| Priority | P1 |
| Depends on | — |
| Reviewer | claude-qa |
| Branch | task/T-0187-report-filters |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / 2026-12-16 |

## Goal
A person who chooses a legal entity in a report gets that entity, on the screen and in the Excel file.

## Scope
- In: the five points below (web + i18n only).
- Out (do NOT do here): server code, contract, demo data, the other faults of the walk (listed under "Open").

## Files / areas locked
- web/src/modules/reports/{reportsUi,reports.test}.tsx · web/src/modules/approvals/{InboxPage,approvals.test,requestFacts.test}.tsx
- web/src/modules/time/sheet/{SheetPage,sheet.test}.tsx (the report link only) · web/src/modules/payroll/payroll.test.tsx
- web/src/mocks/payrollHandlers.ts · packages/i18n/locales/{ar,en}/payroll.json (warning count texts only)

## Acceptance criteria
- [x] 1. The chosen entity reaches the report request and the file request, clearing it works, one filter form: one test per
      report (headcount, attendance, leave, expiring documents, loans, discipline, end of service), also with every other filter.
- [x] 2. The inbox row and the three decision dialogs name the legal entity of a payroll run; an older request shows month and net.
- [x] 3. The sheet's link opens the attendance report with the entity and the month of the sheet.
- [x] 4. Phone: the decision buttons of the inbox are on the screen without swiping.
- [x] 5. The warning count says people.

## Cause of fault 1 (confirmed)
- **Lost entity.** `FilterForm.submit()` navigated to `{ ...outcome.filters, ...kept }`, and `kept` held the key `legal_entity_id` with the
  value `undefined` when the form has that field. A key that is undefined still overwrites in a spread. The URL therefore never got
  `entity=`, and the page and the Excel both read the URL. All seven reports with this field were affected; payroll was not.
- **Other filters.** Dates, department and days were not lost: `kept` has no key for them. `run_id` has one, but no form field.
- **Second form.** `FilterForm` and `ReportBody` were siblings with the same `key={search}`. When the URL changed, React matched only one
  of the two old children and left the old form on the page. This happened in all eight reports, payroll included.
- Seen failing first: 8 of the 10 new report tests failed on the old code (seven reports, and the payroll form).

## What changed
1. `kept` has no key for a field of the form; the two siblings have different keys. The lists of entities and departments load once for
   the page, so the select does not say "all entities" for a moment after each "show report".
2. Already on main with #421 (merged while this card was open). Only a test was added: row, three dialogs, request without the names.
3. `/reports/attendance?from=…&to=…&entity=…` with the first and last day of the sheet's month.
4. Below 640 px the list of waiting requests is cards (as in the violations and handover lists), buttons 44 px high. The wide table is as before.
5. The contract says `warning_count` = payslips with at least one warning. Texts in the run, the send dialog, the approval card and the
   column of the runs list now say employees. The mock counted warnings; it counts people now.

## Evidence
- Vitest, one worker: reports, approvals (2 files), payroll, sheet, leave, time: 271 of 272 passed; the one failure was a wrong number in
  a new assertion of `payroll.test.tsx` (the mock has two people with warnings), corrected, file run again: 23 passed. i18n 32 passed.
- tsc, eslint, stylelint and the production build (bundle budget) clean.
- Looked at in Edge with the mock data, Arabic: inbox at 375 px (buttons between 116 and 342 px, page 375 px wide) and 1280 px, attendance
  report after choosing an entity (one form, entity in the address), runs list.

## Not tested
- The real server and the demo; the content of the Excel file (only its request); English by eye; a real phone; a screen reader; printing.

## Open (faults of the walk not touched here)
- 1, rest: the Excel file does not name the entity (server). The printed page does not either: the filters are not printed (web).
- 2: the run page after a rejection. #421 covers a returned run; a rejected one was not checked here.
- 4: the notification text of a run names the sender as if it were his salary (server).
- 8: «إجمالي الحسميات» against «الحسميات»; «المنشأة» / «الكيان القانوني»; the role `employee` in «صلاحياتي»; «إلغاء» beside «إلغاء الطلب»; the menu
  marks «طلباتي» on a request opened from «الموافقات».
- The other lists of the approvals page (decided, delegations) are still tables that scroll on a phone.

## Log
- 2026-12-16 claude-web: created, built, moved to review.
- 2026-12-16 claude-qa: fast-lane review of PR #425 at 21f2ef5c → APPROVE (no blocker), merged to main; findings q425-1..5 in T-0116;
  review `reports/reviews/2026-12-16_claude-qa_PR425_T-0187-report-filters.md`. Card done.
