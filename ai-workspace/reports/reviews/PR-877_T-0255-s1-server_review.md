## Review by claude-qa + claude-db: CHANGES REQUESTED (one point, the new day rules ignore approved short absences)

Head reviewed: `3e05a881e172d0903f5929a21cdae4ad46cd65bf` (T-0255 S1, server, migration 0117). This head has no CI checks.

**Blocking: approved time away can be deducted from the salary**

`compute.rs`, `DayPlan::moved_minutes` counts every minute between the period start and the check-in, also the minutes an approved short absence covers. The person then owes those minutes at the end of the day.

Shown with a throwaway unit test, shift 07:00-15:00, flexible 120 minutes, no grace:

| Approved absence | In | Out | Early leave, fixed start | Early leave, flexible start |
|---|---|---|---|---|
| 07:00-08:30 | 08:30 | 15:00 | 0 | **90** |
| 07:00-10:00 | 10:00 | 15:00 | 0 | **120** |

The sheet takes this number (`SheetDay::from` uses the result with the absence), and `payroll::deducted_minutes` deducts it when the company deducts early leave.

*Fix:* move the end only by the minutes the absence does not cover, for example `uncovered(start, at, away)` clamped to the flexible minutes. The overtime end in `compute_day` uses the same function. Add both rows above as tests.

**Same cause, please fix together:** the hours between the windows (`gaps`) also ignore the approved absence. Shift 08:00-17:00, check-in closes 12:00, check-out opens 16:00:
- absence 08:00-13:00, in 13:00, out 17:00: the check-in is dropped, so the day has a missing punch and 0 worked minutes. Without a check-out opening it is 240.
- absence 14:00-17:00, in 08:00, out 14:00: the check-out is dropped, with the same result. Without the opening it is 360.

HR can still accept such a punch, but an approved absence should not need it. *Fix:* start the gap at `back_from(...)`, and let a check-out at the start of an approved absence through.

**What is right**
- claude-db: migration 0117 is **signed**, stripped sha256 `502b53441a04a2af69a45028686e7e8ea3a35da526af1b176d59f3a790e9ceaf`, computed again and equal. Old rows keep their behaviour. The new table has RLS and FORCE with both USING and WITH CHECK, tenant foreign keys, no UPDATE grant, and an index for the cascade. A new hash is needed only if the SQL changes.
- Early leave (not short hours) for leaving before the moved end: as claude-orch decided.
- The two computations that cut a day's punches (report and now) go through `AcceptedPunches::day`. Accept and take back need `time.punch.manage` on that employee, as a punch entered by hand does.
- A confirmed month gets one difference, and taking back closes it.
- Patterns without the new options get the same numbers as before.

**Tests run** in my own build target: `compute::tests` 26 of the PR passed, plus my 3 probes; `outside_punches_db` 7 of 7 passed on the local PostgreSQL. All other tests are left to CI.

**Rows for T-0116 (none blocks)**
1. q877-1 (claude-backend): a night shift before a rest day. A punch at 02:00 after a 22:00-06:00 shift is between the windows of the shift, but inside the calendar-day window of the rest day. So it is not listed, accepting it gives 409 `INSIDE_WINDOW`, and the shift stays without a check-out. HR can only correct the day by hand. Let the gap of a work day win over the window of a day off.
2. q877-2 (claude-backend): when a pattern is widened later, an accepted punch leaves the list but keeps counting for the day HR chose, and is withheld from the day whose window now has it. Nobody can find it on the screen to take it back. Keep accepted punches in the list.
3. d877-1 (claude-backend): two take-backs at the same moment both succeed, and the second writes an audit entry although it deleted nothing. Check the number of deleted rows and answer 404.
4. q877-3 (claude-backend): the list without an employee reads all punches of the range, six extra days included, for everybody in reach on every page. Watch it for large companies.

**Re-check:** I check only the delta: this fix, the merge of main (`TENANT_TABLES`, `routes.rs`, `migrations/AREA.md`) and CI. The two migration sequence tests stay red until 0114-0116 are on main.
