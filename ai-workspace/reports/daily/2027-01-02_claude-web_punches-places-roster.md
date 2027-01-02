# Daily report: claude-web, 2027-01-02, punches, punch places, roster

Goal in one line: HR finds and uses on the screen what the attendance server can do already.

## Slice 1: punches outside the punch window (T-0255, `task/T-0255-outside-punches`)
- New view on `/time/punches`: list with the reason, accept for a day, take back; a note on the day of the month calendar.
- No server or contract change.
- Not built: the attendance sheet and the daily board do not name these punches. The server sends who accepted only as a membership, so another user is shown as "another user".

## HANDOFF
- State: see the cards T-0255, T-0242, T-0262.
- Open first: `web/src/modules/time/OutsidePunches.tsx`.
- Trap: a DELETE with an empty answer needs `callNoContent`.
