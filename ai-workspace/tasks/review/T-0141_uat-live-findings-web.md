# T-0141 — UAT live-run findings L4–L8, L12, L16, web side

| Field | Value |
|-------|-------|
| Phase | Phase 2/4 — built locally (Owner exception #26) · UAT fixes |
| Deliverable | Web fixes for `ai-workspace/uat/06_live-run-findings.md` (PR #361): L4, L5, L6, L7, L8, L12, L16 + orch additions |
| Role | claude-web (backend side: T-0140, claude-backend) |
| Owner | claude-web |
| Status | REVIEW |
| Priority | P0 (L4 UAT blocker) / high |
| Depends on | T-0140 contract (same PR #376) |
| Reviewer | claude-qa (fast lane, PROTOCOL §7); claude-ux for the top bar at 360/390 px |
| Branch | task/T-0140-uat-live-findings-backend (PR #376 carries both halves, orch update 2026-12-13) |
| Created / Started / Done | 2026-12-13 / 2026-12-13 / — |

## Goal
On a phone no page is wider than the screen; the menu lists only what the user may open; an approver sees
whose request it is by name; a manager sees his team by name; the Today board and the bell agree; the leave
card explains what is not counted; the EOS report shows a missing wage as missing; a lock refused because an
objection changed says who and what to do.

## Files / areas locked
- web/src/** (except modules/time — see below), packages/i18n/locales/**
- web/src/modules/time/timeUi.tsx + DailyBoardPage.tsx: ONLY the employee directory / its type (names from the
  team endpoint). web-T-0144 rebuilds modules/time in parallel.
- tests/e2e/playwright.config.ts, tests/e2e/fixtures/mockMode.ts, tests/e2e/specs/narrow-screens.spec.ts (new)

## Decisions (defaults taken without asking — Owner: speed)
- D1 (L4) Shared cause = the top bar: below `sm` the product name lives only in the drawer (date already
  moved there, T-0060), language and account buttons become 44 px icon buttons (visible text kept in the
  accessible name, WCAG 2.5.3 satisfied: no visible label below sm). Second shared cause: `sr-only` labels
  inside a wide table escape a non-positioned scroll box → one global base rule makes every
  `overflow-*-auto/scroll` box `position: relative` (`:where`, zero specificity) instead of page-by-page fixes.
- D2 (L4 test) New Playwright spec runs against a SECOND dev server in mock mode (`vite --mode mock`, port
  5198) — 43 routes at 390 px + the shell at 360 px (ar + en) + 44 px targets in the top bar. On failure it
  names the elements that stick out (not inside a clipping scroll box).
- D3 (L6) Menu: one table `web/src/app/routePermissions.ts` (route → any-of codes) next to the routes; no
  per-item `requires`. Source of codes: `SessionView.permissions`; when that list is missing or EMPTY the
  old call (`GET …/effective-permissions`) is the fallback, and while nothing is known every item shows.
  Own screens, the inbox and "my requests" need nothing. Empty groups disappear (already). Deep links still
  open the page and the server's 403 shows the denied state.
- D4 (L7/L16) `web/src/modules/people/employeeDirectory.ts`: the company list when `people.employee.read` is
  held or unknown; the caller's team (`GET /v1/people/team`) when it is known to be missing OR the server
  answers 403. Every picker / name lookup goes through it (time `useEmployeeDirectory` delegates; leave
  `useEmployeeNames`). Leave balances: a manager without the company list gets a "your team only" table.
- D5 (L5) Names: `useMemberLabel(id, employee?)` → "Name · EMP-0001"; "You" for oneself; short reference only
  without an employee record. Inbox requester, request detail (requester, subject, assignee), history
  (actor, on behalf of, to), delegations (from/to), the member pickers; leave approval details take the
  request's `subject` (no 403 on `/v1/people/employees/{id}` for a manager).
- D6 (roles) Users tab, who-can list, user access page title, assign dialog options, change log (actor +
  "for user" line from `subject_employee`), audit page actor: names + number when the API sends them.
- D7 (L8) The Today alerts card IS the bell: latest 6 notifications (`/v1/me/notifications`), the unread
  number = the bell's own count; mark read announces the change so the bell updates; "All notifications"
  link. The old board-alert rows (dismiss, severity) are gone with their strings.
- D8 (L12) Balance card: a "Not counted −175.13" line + one sentence naming the carry-over limit.
- D9 (L15 web) EOS liability: `null` amounts show «غير متوفر» in warning colour; a note counts the rows left
  out of the totals; NO_CONTRACT warning text says the wage is missing (not zero).
- D10 (PENALTIES_CHANGED) Lock refusal with `run`/`PENALTIES_CHANGED`: the confirm dialog closes, a warning
  names the affected employee codes and says: recalculate, send for approval again, lock; a "Recalculate
  now" button (for holders of `payroll.run.manage`).

## Touched in modules/time (web-T-0144 rebuilds it — merge note)
- `timeUi.tsx`: `useEmployeeDirectory` delegates to `people/employeeDirectory` (list type `DirectoryEmployee`,
  `EmployeeSelect` accepts it); the old `EMPLOYEE_PICKER_LIMIT` const moved to `DIRECTORY_LIMIT`.
- `DailyBoardPage.tsx`: two prop types `EmployeeSummary` → `DirectoryEmployee`. Nothing else.
- Not changed: `CorrectionApprovalDetails` still reads the employee record (a manager sees "—"); the daily
  board / shifts still ask `/v1/people/org-units` for the unit filter (403 noise for a manager) → T-0144.

## Acceptance criteria
- [x] First commit: web types/mocks adapted to the T-0140 contract (b40b6192) — node job green on CI
- [x] L4 top bar + shared scroll-box rule; Playwright spec at 390/360 px in mock mode (CI e2e)
- [x] L16/L7 no company-list call when the permission is known missing; team list instead (unit tests)
- [x] L6 menu from session codes, route table, empty groups gone, fallback kept (tests)
- [x] L5 names in inbox / detail / history / delegations / pickers; roles + audit names
- [x] L8 Today card = bell; L12 not-counted line; EOS missing wage; PENALTIES_CHANGED sentence (tests)
- [x] No new library; size budgets not raised
- [x] CI ci-gate green (78eaeee0: node, e2e 55/55, rust, contract all pass)

## Evidence
Machine: < 1 GB free RAM → no Docker, no demo, no full build; typecheck + lint + single test files
(`vitest run --maxWorkers=1`). Results (local, this branch):
- `tsc -p web/tsconfig.json --noEmit` → 0 errors; `eslint . --max-warnings=0` (web) → clean; stylelint → clean.
- vitest (each run alone): reports 27/27; roles+approvals 141/141 then approvals+leave 51/51; leave 26/26 (+ L7
  team test, + L12 test); people/employeeDirectory 4/4; today+approvals+roles+audit 169 (after test update);
  payroll+custody+discipline+eos+loans 157/157 (+ PENALTIES_CHANGED test); people+notifications+auth+reports
  +me+components+lib 205/205; packages/i18n 28/28.
- `src/lib/myPermissions.test.tsx` "hides roles…" timed out locally on the COMMITTED code too (control run with
  my changes stashed) and passed later in a full lib run → machine load, not this change.
- CI e2e on 47579d31: 55 passed incl. all 45 narrow-screens tests (390 px routes, 360 px ar+en, 44 px targets).
  CI node on 47579d31 failed in App.test (Today card read `items` of a non-list body → shell crash); fixed in
  78eaeee0 (card goes through `todayApi.notifications`, shape-checked) — App + today 29/29 locally.
- NOT run locally: the Playwright spec (no browser/RAM here — CI e2e runs it), `vite build` + bundle budget (CI).

## Log
- 2026-12-13 claude-web: card created by the owner (orch brief); worked on the T-0140 branch (PR #376).
