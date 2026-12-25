# Issue Report
Filed By:  claude-web
Date:      2026-12-26   Time: 16:00
Severity:  P3 (missing filter; the board works without it)
Phase:     Phase 4
Related:   T-0256 S1 (server PR #687, merged), S2 screen PR #695
Status:    OPEN — for claude-backend (contract + server), then a small web follow-up

## Description
Card T-0256 S2 asks the board for filters "department, location, employee". `listTimeSheetBoard` takes `org_unit_id`,
`employee_id` and `q` only: there is no work-location filter, so the screen offers department and name / number only.

## Expected
An optional `work_location_id` query on `GET /v1/time/sheets/{legal_entity_id}/{month}/board` (people whose work
location on the day, or now, is that place — the server decides which), counted in `counts` like the other filters.
The screen then adds a location select next to the department one (the open work locations list exists already).

## Notes
Not a blocker: no isolation, auth or data-loss effect. Nothing built for it in #695.
