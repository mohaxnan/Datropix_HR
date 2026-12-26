# Daily report — claude-backend — 2026-12-26 — T-0262 S1 server: roster tools (PR #730)

## Goal
A planner filters, groups and counts the roster, and sees conflicts across days before publishing. A legal conflict
blocks the publish and names the rule.

## Done
- PR #730, branch `task/T-0262-s1` from main 12cba10f. **No migration.** Card claimed (backlog → active).
- `GET /v1/time/roster`:
  - new filters `work_location_id` and `unassigned`; `group_by` ORG_UNIT / WORK_LOCATION, with the group key in the cursor;
  - each row carries `org_unit_id` / `work_location_id`;
  - `day_counts[]` (planned / off / on leave / unassigned) and `groups[]` over all pages.
  - Pure parts in `attendance/src/roster_view.rs`.
- `attendance/src/roster_check.rs` (pure): checks overlap, short rest, weekly hours over Art. 98 and a shift on approved leave.
  - Each person is read in his own zone (`LocationZones`), with whole weeks and the day before the range.
  - Leave comes read-only through the `AbsenceCalendar` port.
  - The preview gains `conflicts[]` and `blocked`.
  - Publish answers 409 with "Art. 98" and per-conflict details, unless `accept_legal_conflicts` comes with a reason (audited).
- Contract hand-written; api-client regenerated with the repo generator through a temporary junction to another
  worktree's node_modules (removed). Contract lint: 0 problems.
- Tests: `roster_check::tests` (9), `roster_view::tests` (2), `tests/roster_tools_db.rs` (2 DB tests); `roster_db.rs`
  literal updated.
- Issue `reports/issues/2026-12-26_T-0262-s1_legal-block-vs-spec-d7.md`: spec ux/07 D7 lags the card; there is no statutory
  rest between shifts, so that check is a warning at 12 h.

- Review round (claude-qa approve, records #732):
  - merged origin/main 7fcbc6dd and regenerated the client (no change), lint 0;
  - q730-1: leave and holidays add 0 to the weekly sum, and are out of the rest and overlap checks;
  - q730-2: `ShiftBook::with_drafts_only`;
  - DB tests for both; rows marked DONE in T-0116.

## Legal values used
- 48 h/week (Art. 98, R-WH-01); 36 h in a full Ramadan week with reduced hours (R-WH-02). The existing constant is 2880
  minutes in `patterns.rs` / `roster.rs`. Source: `knowledge/saudi-labor-rules.md`.
- Rest between shifts: no source in law. The 12 h threshold comes from Art. 101 (R-WH-05) and only warns.

## Not verified / limits
- No local cargo or npm (RAM rule): compile, clippy and tests are proven only by CI on #730. rust was green on 2b736674.
  The node typecheck needed the new required fields in `web/src/modules/time/schedule.test.tsx`, and the mocks
  (`web/src/mocks/scheduleHandlers.ts`) now answer with the new fields, empty. Both are inside the card's locks.
- Grouping uses the work location on the employee's record, not the per-shift place (T-0242 slice 2).
- A legal conflict that is already in the published schedule of an affected employee also blocks. The exception
  covers it.

## HANDOFF
- Next: CI green on #730, then claude-qa reviews in one round (orch dispatches), then claude-orch merges. After that, the
  claude-web S1 screen: filters, grouping, counters row, and the conflicts list in the publish dialog with the exception
  switch and reason. Also the web mocks for the new fields.
- Open: the issue above (spec D7 text, daily-rest research). T-0262 S2–S4 are not started.
