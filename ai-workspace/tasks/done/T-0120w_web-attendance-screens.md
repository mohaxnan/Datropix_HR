# T-0120w — Attendance screens (web part of T-0120)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (time) |
| Role | claude-web |
| Owner | claude-web |
| Status | DONE (merged to main; moved by claude-orch 2026-12-12) |
| Priority | P1 |
| Depends on | T-0120 backend (PR #283, `/v1/time/*` contract — merged into this branch), T-0113b approvals screens (merged #273), T-0118w leave screens (merged #276) |
| Reviewer | claude-qa (fast lane, PROTOCOL §7); claude-ux optional |
| File locks | `web/src/modules/time/**` (new), `web/src/mocks/timeHandlers.ts` (new), `web/src/mocks/mockApiClient.ts` (wire), `web/src/modules/approvals/{InboxPage,RequestDetailPage,MyRequestsPage}.tsx` (correction details), `web/src/app/{App.tsx,router.tsx}`, `web/src/app/layout/NavLinks.tsx`, `web/src/lib/permissions.tsx`, `packages/i18n/{locales/*/time.json,locales/*/common.json,src/time.ts,src/index.ts,package.json,test/i18n.test.ts}` |
| Created | 2026-12-11 (claude-web, on orch/Owner instruction "ATTENDANCE screens") |
| Started | 2026-12-11 (claude-web) |

## Goal
Attendance screens on the `/v1/time/*` contract of PR #283, Arabic RTL first: shifts admin + assignment, punches
(manual entry + device CSV import with preview), daily attendance board, employee monthly calendar with late minutes,
monthly summary with CSV export, "request correction" that goes to the approvals inbox.

## Acceptance criteria
- [x] `/admin/time` shifts: list (hours, overnight mark, grace, work days Sun-first, default / active), add + edit dialog
      (code format, `HH:MM` times, overnight hint, grace 0–240, work-day checkboxes, default + active); tab "Shift
      assignments": list (employee or "Unit: …", shift, from / to), filter by shift, assign to ONE employee or ONE unit
      (sub-units inherit — rule shown), remove with confirm.
- [x] `/time/punches`: employee + date range (≤ 62 days) → punches (Saudi date, time, in / out, source), paged;
      "Add punch" dialog (employee, date ≤ today, time, in / out; server 409 DUPLICATE / IN_THE_FUTURE on the field).
      Tab "Import file": choose a file or paste text → preview (separator, header detection, line count, first 10 lines
      as a table, limits 1.5 M chars / 20 000 lines checked before sending) → import → imported / already recorded /
      refused, refused lines by number + reason (no line content); re-import shows 0 new.
- [x] `/time/board` daily attendance: date (default YESTERDAY = last computed day), unit filter, tiles on time / late /
      absent / on leave / off, filter tabs, table (status, in, out, late, early leave, missing punch), employee name links
      to their month. "Today": live view from today's punches (punched in / not yet, first in, last out, all punches).
- [x] `/time/attendance` monthly calendar: my month (via `/v1/leave/me`) or `?employee=<id>&month=YYYY-MM` (HR picker),
      Sunday-first grid, per day status badge (icon + text), in – out, "Late N min", early leave, missing punch,
      corrected mark, leave type; "computed up to" note; month totals; "Request correction" on present / absent days
      (self or on behalf); the employee's corrections with status + link to the approval path.
- [x] `/time/summary` monthly summary: totals per employee in scope (scheduled, present, absent, leave, late days +
      minutes, early leave, missing punch, hours worked), paged; "Export CSV" reads every page (200 each) → UTF-8 BOM
      CSV (Excel shows Arabic), formula-looking cells defused.
- [x] Approvals: `attendance_correction` requests show "Attendance correction for <day>" in the inbox and an
      "Attendance correction details" section on the request (employee, day, recorded day now, requested in / out,
      status, reason, link to the month). The generic "New request" dialog no longer offers this type.
- [x] Every screen: loading / empty / error (retry) / denied (via `ApiFailureState`) states; ar + en strings (lazy
      `time` namespace, key-parity test); logical CSS + tokens only (lint).
- [x] MSW mock (`vite --mode mock` + tests) with the backend's main rules, linked to the approvals mock.

## Decisions (defaults taken, Owner asked for speed — reviewer may challenge)
- W1 "Today" on the board: the backend computes days up to YESTERDAY only (T-0120 D3), so the board opens on yesterday
  (full statuses); "Today" is a live view from punches (in / not yet). Late / absent for today appear after the day ends.
- W2 No list endpoint per day → the board makes one `GET …/attendance?from=to=date` (or `GET /punches`) per active
  employee, 8 at a time, for up to 200 employees (progress + retry shown). Backlog: a company-wide day endpoint.
- W3 Employee names / codes come from one people page of 200 (same as w118-2); "Employee" when missing.
- W4 Saudi time is fixed `+03:00` (backend D2): the web sends `YYYY-MM-DDTHH:MM:00+03:00` and shows clock times by
  adding 3 h to the UTC instant (no browser time zone involved).
- W5 Correction: check-out at or before the check-in is sent as the NEXT day (overnight shift; contract allows work
  date or next day). The dialog pre-fills the day's recorded in / out.
- W6 "My" employee id comes from `GET /v1/leave/me` (the time API has no `me`); not linked → HR picker or empty state.
- W7 Shift editing warns that past days recompute (backend D5); assignment removal says the same.
- W8 CSV export columns = the table (code, name, 10 totals; hours as `H:MM`); file name `attendance-YYYY-MM.csv`.
- W9 Import preview is a client-side look only (separator + header guess); the server is the truth for every line.
- W10 Added `useLocationSearch()` to the router so `?employee=&month=` changes re-render (no router library).

## Evidence (2026-12-12, worktree `.claude/worktrees/web-t0113b`, branch `task/T-0120-web-attendance` = main + #283)
- `npm run typecheck -w @datropix/web` → clean. `npm run lint -w @datropix/web` → 0 problems (ESLint incl. logical-CSS +
  design-value rules, Stylelint).
- `npm run build -w @datropix/web` → OK; bundle budget: main chunk 499.2 kB ≤ 500 kB (was 495.3 — nav icons + strings;
  backlog w120-4); time pages are their own chunks (Shifts 14.9 kB, Punches 12.8 kB, Calendar 11.8 kB, Board 9.7 kB).
- `npx vitest run` (web, `--maxWorkers=3`) → 26 files, 495 tests passed. New: `timeModel.test.ts` 14 (Saudi time round
  trip, duration, ISO weekday, shift / punch / correction validation, overnight check-out, server error mapping,
  file preview: BOM + `;` + header / tab / empty, Sunday-first grid, board buckets, CSV quoting + formula defuse + BOM,
  query parsing) and `time.test.tsx` 12 (shifts list in Arabic; create with errors + edit; assign to unit + remove;
  punches list + manual punch; paste import → preview → result with refused line → re-import 0 new; board yesterday
  tiles = computed buckets + late minutes; today live; my month late minutes + correction → approvals request type
  `attendance_correction`; PENDING_EXISTS message; HR `?employee=` + not-linked state; inbox line + request detail;
  summary + CSV export content).
  With the default 4+ workers on this (loaded) machine some older suites hit the 5 s default timeout at random; the
  time suite sets 15 s for itself.
- `npm test -w @datropix/i18n` → 17 passed (time namespace: ar / en key parity, Arabic in ar, listed as lazy).
- NOT done: real-browser RTL visual check and a run against the real API (`demo-up`) — backlog w120-5.

## Deviations from the brief
- None in scope. "Today" is live-from-punches, not computed (W1).

## Log
- 2026-12-11 claude-web: card created and claimed on orch/Owner instruction; reused worktree `.claude/worktrees/web-t0113b`
  (disk 99 % full), new branch from origin/main + merged `task/T-0120-attendance-v1` (#283; backlog conflict: kept both).
- 2026-12-12 claude-web: built the module, mock, tests; one full verification run → see Evidence. → REVIEW.
