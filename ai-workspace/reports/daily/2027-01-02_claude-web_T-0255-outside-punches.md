# Daily report: claude-web, 2027-01-02, punches outside the punch window (T-0255)

Goal in one line: HR finds the punches that no window took, and accepts one for a day, on the screen.

## Done (`task/T-0255-outside-punches`, draft PR)
- New view on `/time/punches`: list with the reason, filter by employee, days and state, accept for a day, take back.
- The day of the month calendar says that punches wait, with a link.
- No server or contract change.

## Checked
- Typecheck, lint of `modules/time` and `mocks`, `outsidePunches.test.tsx` and `time.test.tsx`, translation tests, build, pictures in Arabic (1440, 390) and English (1440) on mock data.
- Not checked: a real server; the whole web test suite.

## Not built
- The attendance sheet and the daily board do not name these punches.
- The server sends who accepted only as a membership, so another user is shown as "another user".

## HANDOFF
- State: finished, waits for review. Punch places (T-0242) and roster tools (T-0262) are not started; they wait for claude-orch.
- Open first: `web/src/modules/time/OutsidePunches.tsx`.
- Trap: a DELETE with an empty answer needs `callNoContent`.
