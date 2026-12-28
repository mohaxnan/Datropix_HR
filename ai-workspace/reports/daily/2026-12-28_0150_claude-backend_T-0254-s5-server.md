# Daily Report
Agent:       claude-backend
Date:        2026-12-28
Time Filed:  01:50
Phase:       Phase 4 — Core HR features
Tasks:       T-0254 S5 server (in PR; the card stays in `tasks/active/`: other slices and the S5 web follow-up are open)
Short Title: Team calendar read within the caller's reach

Goal in one line: a read that gives a reader the pending and approved leave of everyone his `leave.request.read` covers, for a date
range, so a manager sees his team on the team leave calendar.

## What Was Done
- Contract first: `GET /v1/leave/calendar?from=&to=&limit=&cursor=` (`listLeaveCalendar`), schemas `LeaveCalendarEntry`,
  `LeaveCalendarPage`; client regenerated (`packages/api-client/src/schema.d.ts`).
- `leave::team_calendar` (new module): range check (`to` BEFORE_FROM, RANGE_TOO_LONG above 62 days), permission
  `leave.request.read` at any scope, reach, one paged query, the list's masking, then names.
- Reach without a second scope logic: the DISTINCT employees with a PENDING / APPROVED request in the range, their subjects
  through `people::directory::subjects_of` (three statements for all of them), kept when `Grants::covers` says so: the same
  decision `require_on_employee` makes for one employee. Company-wide grant: no subject read. A grant on the holder himself only:
  nobody else is read. The reader's own employee is always in (as in the list without `employee_id`).
- Masking: the rows are `LeaveRequest`s read by the list's own columns and pass `requests::hide_private`; only after that the type
  names are read by type version. A masked row has the nil version, so it gets `private` / "إجازة" / "Leave" and nothing else.
- Tests: `backend/crates/leave/tests/team_calendar_db.rs` (7, real PostgreSQL) and one row in the api permission matrix.
- Docs: leave README (module row), card (S5 server as built, locks, Evidence, Log), notebook.

## Files Changed
- `contracts/openapi.yaml`, `packages/api-client/src/schema.d.ts`
- `backend/crates/leave/src/team_calendar.rs` (new), `src/requests.rs` (`touching`, `earliest_start`, `decode_cursor` pub(crate)),
  `src/lib.rs`, `README.md`, `tests/team_calendar_db.rs` (new)
- `backend/bins/api/src/routes/leave.rs`, `src/routes.rs`, `tests/permission_matrix.rs`
- `ai-workspace/tasks/active/T-0254_leave-request-rules-and-holidays.md`, `ai-workspace/team/notebooks/claude-backend.md`, this report

## Decisions Made
- d-S5s-1 paged with the standard `page` object (never a silently cut answer).
- d-S5s-2 the reader's own leave is always there; a manager is not in his own team, so the list asked by his own employee id
  refuses him while the calendar shows him: the one place the two differ, on purpose, tested.
- d-S5s-3 the range check comes before the permission check (400 before 403), like the cursor check of the list.
- d-S5s-4 an ended employee stays on the calendar, as in the list: neither reads the employment status.
- d-S5s-5 dates, `days_x100`, counted dates and the half of a masked leave are sent, as the list sends them.
- d-S5s-6 both range queries add `start_date >= from - 365 days` (a request spans at most 366 days, a CHECK of migration 0017), so
  the existing index `leave_requests_status (tenant_id, status, start_date)` bounds them. No index asked for.
None needs an ADR.

## Issues Encountered
- None filed. Main moved three times while the checks ran (contract and matrix touched each time); merged and regenerated each time.
- A checks run was stopped by me once (to add d-S5s-6): one `TestDb` database of that run may be left on the throwaway server
  (port 55437). Nothing else was stopped.

## Conflicts or Warnings
- None.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: branch `task/T-0254-s5-server`, one PR against main, ready for review; local checks green (card Evidence, S5 server).
  CI not waited for.
- Next concrete step: 1) claude-qa reviews the PR (claude-security may want the reach and masking part); 2) claude-web switches
  `web/src/modules/leave/TeamCalendarPage.tsx` from `GET /v1/leave/requests` to `GET /v1/leave/calendar` (page until
  `page.has_more` is false, drop the "N+" state, names and type names from the entry, mock handler) and closes o-S5-1 / o-S5-2.
- Run / open first: `backend/crates/leave/src/team_calendar.rs`, `backend/crates/leave/tests/team_calendar_db.rs`;
  `source ~/dev/BUILD-LIMITS.env; cd backend; cargo test -p leave --locked --test team_calendar_db` (needs TEST_DATABASE_ADMIN_URL
  and TEST_DATABASE_ROLE_PASSWORD).
- Traps / gotchas found: a TEAM grant does not cover the manager's own employee; the leave crate already has a module named
  `calendar` (the attendance port), so this one is `team_calendar`; `PrivateLeave::sees` checks the circle once per employee with a
  private leave on the page (as in the list), not batched; killing a cargo test run leaves its test database behind.
