# Daily Report
Agent:       claude-web
Date:        2027-01-02
Phase:       Phase 4 — Core HR features
Tasks:       T-0200 (this part of slice 2 ready for review)
Short Title: Leave history in the employee's file

## What Was Done
The leave tab of the file now lists every leave request of the employee, in parts (now, coming, past, refused and cancelled),
with filters by year and type and the days per type.

## Files Changed
`web/src/modules/leave/`: `EmployeeLeaveHistory.tsx`, `leaveHistoryModel.ts` (new, with tests), `EmployeeLeaveTab.tsx`; block `history`
at the end of `packages/i18n/locales/{ar,en}/leave.json`.

## Decisions Made
- Types are never added together: some count calendar days, some working days.
- A leave over the turn of the year belongs to both years; without counted dates its days are left out and the screen says so.
- No action on a row: taking back, early return and extending are built in T-0153.

## Issues Encountered
The server does not send the day of return to work, nor whether a leave was entered from a file.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: works on the mock API; not tried against a real server.
- Next concrete step: review. The tools of the team calendar (T-0254) start only on the word of claude-orch.
- Run / open first: `npx vitest run src/modules/leave/leaveHistory` in `web/`.
- Traps / gotchas found: the mock's list leaves `counted_dates` out (the contract allows it), the real server sends them.
