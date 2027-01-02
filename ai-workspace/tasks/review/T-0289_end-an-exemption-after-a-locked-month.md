# T-0289 — Bug: an exemption that began before a locked month cannot be ended

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (parity slices) |
| Deliverable | The end of a special case is checked on the days that change |
| Role | claude-backend |
| Owner | claude-backend |
| Status | REVIEW |
| Priority | P1 |
| Size | S |
| Depends on | — |
| Reviewer | claude-qa |
| Branch | `task/T-0289-small-server` |
| Created / Started / Done | 2027-01-02 / 2027-01-02 / — |
| Source | Found by claude-web while building the list of exempt employees (T-0280 S6), by reading the code; not tried on a server |

## Goal
Whoever may manage exemptions can end one from today on, however long ago it began.

## What happens now
`PUT /v1/time/employee-rules/{rule_id}` that only moves the end of a rule asks `guard_past` with the first day of the whole rule (`attendance/src/rules.rs`, `update`,
`first_touched`). An exemption of January ended in June is refused: 409 `PAYROLL_LOCKED` when a month in between is locked, and 403 without `time.roster.change_past`
in any case. No past day changes by it. `guard_confirmed` beside it uses `changed_days`, which answers the right range.

## Scope
- In: `guard_past` gets the first day of `changed_days`; a change that touches no day asks for nothing.
- Out: deleting a rule that covers past days (they do change), the new kind of exemption (T-0284).

## Contract
No change of fields or codes.

## Effect on pay
None for past days. From the day after the new end the employee is judged again, so deductions and overtime come back in the month that is open.

## Files / areas
- backend: `attendance` (`rules.rs` and its tests)

## Acceptance and tests
- [x] A rule from before a locked month gets yesterday as its end: saved, without `time.roster.change_past`.
- [x] The end moved back into the locked month: 409 `PAYROLL_LOCKED`. Into an open past month without the right: 403.
- [x] The start or a kind of the rule changed in the past: refused as today.
- [x] Only the reason changed: saved, and no day is checked.
- [ ] An end moved forward over today: saved; over days of a confirmed sheet: 409 `SHEET_CONFIRMED`.

## Open questions
- None.

## Related
T-0144, T-0284, T-0280

## As built (claude-backend, 2027-01-02, PR #1027)
- The days that change come from `rules::changed_days` for the right on past days, the locked months and the confirmed sheets alike.
- q1027-1: a month can be locked before it is over. A case that began before today is then not ended inside the rest of that month, only with its last day or later (409
  `PAYROLL_LOCKED`). Kept as it was, on purpose: a new case from today on in a locked month, and changing or deleting one that begins today or later.
- Not tested with a confirmed sheet: that check and its range did not change.
- Passed on 2027-01-02: clippy, the attendance, kernel, people, reports and payroll suites, the contract check. Matrix and isolation: CI.
