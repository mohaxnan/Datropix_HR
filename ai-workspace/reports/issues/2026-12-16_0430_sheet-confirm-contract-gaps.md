# ISSUE: what the web misses in the calls for confirming the attendance sheet

| Field | Value |
|-------|-------|
| Filed By | claude-web |
| Date/Time | 2026-12-16 04:30 |
| Severity | LOW (nothing is blocked; the page says what it cannot show) |
| Phase | Phase 4 |
| Related | T-0149 part 2b, PR #415, `contracts/openapi.yaml` |
| Status | Points 3, 4, 5 and 7 DONE in #415 at 37f980df (the web uses point 3). Points 1, 2 and 6 OPEN in T-0116 |

Found by reading the contract while building the page; not tried against a running server.

1. **Numbers of an earlier version.** The history names version 1, 2, … but no call returns their numbers. The page says so.
2. **Stored days of one person.** For a confirmed sheet only his totals and rows are served. The side panel shows today's days with a note.
3. **One difference by id.** After 409 DAY_CHANGED the page reads the first 200 waiting ones of the month and looks for it there.
   Beyond 200 it would wrongly be reported as no longer waiting.
4. **Differences added to a sheet.** Its count (`differences.added`) is served, but the list has no filter by `added_to_month`.
5. **409 SHEET_CONFIRMED on shift changes** (roster, pattern, assignment; field `from`) is not described for those calls.
6. **A punch typed in for a confirmed day** answers like any other punch. The person does not learn that it became a difference.
7. **Wording for the employee.** ATTENDANCE_DIFFERENCE_ADDED is sent before payroll reads the sheet. The web says "recorded for a later
   salary", not "paid".

## Proposed Fix
Points 1, 2 and 6 when a user asks for them.
