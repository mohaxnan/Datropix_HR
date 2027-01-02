# Daily Report
Agent:       claude-web
Date:        2027-01-02
Time Filed:  09:10
Phase:       Phase 4 — Core HR (parity slices)
Tasks:       T-0284 web (#1034)
Short Title: Two kinds of exempt employees

## What Was Done
- The tab of exempt employees and every place that shows an exempt day, see "Web part" on the card.

## Files Changed
`web/src/modules/payroll/paySettings/exempt/`, `web/src/modules/time/` (month, boards, sheet), `web/src/modules/payroll/AttendanceFacts.tsx`, mocks, `time.json`, `sheet.json`, `payroll.json` in both languages.

## Checks
- Full web suite: 270 files, 4,884 tests, all pass. Typecheck, lint, build and bundle budget pass (entry 98.8 of 101 kB, start-up 447.0 of 495 kB).
- 20 pictures, ar/en at 1440 and 390, looked at in part (every screen once or more); no page wider than the screen. Kept outside the repository.
- Not run: a real server.

## Decisions Made
No ADR.

## Issues Encountered
None outside the card.

## Conflicts or Warnings
#1032 conflicts with main in the backend; claude-backend has the merge. #1034 takes main with that head, not before.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: complete on mock data.
- Next concrete step: merge the new head of #1032 here, run the web checks, then the independent review.
- Run / open first: `npm run dev -- --mode mock`, `/admin/settings/payroll?tab=exempt`, then `/time/attendance?employee=0c000000-0000-4000-8000-000000000003`.
- Traps / gotchas found: see the notebook of 2027-01-02.
