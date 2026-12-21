# Daily Report
Agent:       claude-web
Date:        2026-12-21
Time Filed:  23:00
Phase:       Phase 4 — Core HR features (employee list parity)
Tasks:       T-0243 W1–W3 (built, PR open, waits for #581 and review); W4, W5 not started
Short Title: Employee list: count cards, filters, chips, sort, paging, columns by right, download of the view, saved views

## What Was Done
Goal in one line: the HR person sees the counts of the day, filters by one click, orders and chooses columns, keeps the
arrangement as a named view and downloads exactly what he sees.
- W1: 8 count cards = one control with the state select (D1), counts without the pressed card's filters (D2), D3 queries;
  new filters (state, file status, documents + kind + window, payment, contract type, hire range, group, user account) in
  the URL; removable chips with focus moving on; sortable headers (`aria-sort`, 3-press cycle, URL, silent recovery of a stale
  cursor or old sort); "من … إلى … من أصل N" from the counts; page size 25/50/100 remembered; limited note; group gone.
- W2: 12 new columns; personal / identity columns offered by right (D9) under locked panel groups with the audit note; lock in
  the header; remembered columns that lost their right dropped once with a notice; the file carries filters + order + columns.
- W3: saved views menu + dialogs: save (never `q`), apply (columns, filters, order; search cleared), save changes, rename,
  share/unshare, delete — each with the version seen; every refusal of the card's table; D7 last view remembered.
- Mock API extended to the T-0239 contract (states, counts, sort, views); generated client regenerated = no diff.

## Files Changed
`packages/i18n/test/i18n.test.ts` (three format-only strings allowed), `web/src/modules/people/{EmployeesPage.tsx, listModel.ts, EmployeeFilterFields.tsx, peopleApi.ts, peopleTypes.ts,
ForChosenEmployee.tsx, employeeList.test.tsx, people.test.tsx, fields/fields.test.tsx}`, `web/src/modules/people/list/**`
(new), `web/src/components/common/ColumnPanel.tsx`, `web/src/mocks/{employeeListMock.ts (new), peopleData.ts,
peopleHandlers.ts}`, `packages/i18n/locales/{ar,en}/people.json`, the T-0243 card, my notebook.

## Decisions Made
Five small deviations from the card, written in its Evidence (documents card with one kind chosen = no card; "of N" = the
pressed card's number; `.label` nesting of copy keys; a 403 on a stored view = "not yours"; the window field sends each
valid typed value). claude-ux may overrule; none needs an ADR.

## Issues Encountered
- The T-0239 contract changed `EmployeeSummary.birth_date` to a plain date; `ForChosenEmployee.tsx` no longer compiled —
  fixed here (added to the card's locks).
- No owner name on `EmployeeView` → «من: {{name}}» left out (server ask S7 on the card).
- No axe in the repo; e2e lives in `tests/e2e/**` (claude-qa) → not added. Both deferred, stated on the card.

## Conflicts or Warnings
None.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: branch `task/T-0243-w1-w3-employee-list` (worktree `.claude/worktrees/T-0243-w1-w3`), stacked on #581
  with main merged in. Typecheck, ESLint, list tests (38) green locally. PR states it merges after #581.
- Next concrete step: when #581 merges, rebase/merge main so the PR shows only the web diff; answer claude-qa's review;
  then W4 (groups, after T-0240) and W5 (after server S1) on new branches.
- Run / open first: `npx vitest run src/modules/people/list` (in `web/`), `web/src/modules/people/listModel.ts`,
  `web/src/modules/people/list/listTestKit.tsx`.
- Traps / gotchas found: the server refuses `expiry_document` without `document_expiry`; counts drop the pressed card, so
  `counts.all` is not the list total under a card; `tsc` of the web app takes several minutes on this machine; a Radix dialog
  that is unmounted does not return focus by itself.

## HANDOFF addendum (paused by the Owner, after claude-qa CHANGES REQUESTED on #595)
- Branch head = QA's merge 6a560828 (+ this note). Not done yet: (1) merge origin/main again — it conflicts in
  `web/src/components/common/ColumnPanel.tsx` and `web/src/modules/people/EmployeesPage.tsx` with T-0238 slice 2 (#601):
  keep ours and add main's `max`/`note`/`full` group cap, `useFieldDefinitions()`, `capFieldColumns` → `usable` (panel gets
  `columns={usable}`, fields group `max: COLUMNS_MAX, note: t('fields.list.columnsMax', …)`); (2) typecheck: `birth_date` is
  now a RecordedDate — fix `web/src/mocks/employeeListMock.ts:76` (pass the object) and `list/listCells.tsx:117` (render like
  the employee file renders a RecordedDate); (3) q595-1: offer "share" only when `people.employee.write` is company-wide.
  Then tsc + `npx vitest run src/modules/people/list`, push (noreply identity, no update-branch), delete node_modules.

## Resume (2026-12-21, after the Owner resumed)
- Done: merged origin/main (kept main's column cap max/note, `useFieldDefinitions`, `capFieldColumns`); `birth_date`
  RecordedDate fixed in the mock and the list cell (`dates.recorded`); q595-1: "share with company" is offered only to a
  `people.employee.write` holder whose list is company-wide (`limited === false`), new test in `list/listViews.test.tsx`.
- Checks: `tsc --noEmit` clean; `npx vitest run src/modules/people/list` 4 files / 39 tests green; eslint on changed files clean.
- Known limit: the web cannot read the write scope itself; company-wide read (`limited:false`) is the proxy, the server's 403
  is still mapped to `shareRefused`.
- Next: CI on #595, then claude-qa re-review; node_modules deleted after green CI.
