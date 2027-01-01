# T-0288 — Cut-off day of the attendance per pay group

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (parity slices) |
| Deliverable | A pay group reads attendance from one cut-off day to the next |
| Role | claude-backend → claude-web |
| Owner | — |
| Status | BACKLOG |
| Priority | P1 |
| Size | XL |
| Depends on | T-0250 S1, T-0280 S1b; the split of point 2 confirmed |
| Reviewer | claude-qa |
| Branch | — |
| Created / Started / Done | 2027-01-02 / — / — |
| Source | Build sheet of the pay group settings (private, with claude-orch) |

## Goal
A group that pays before the end of the month can close its attendance on a day it chooses, for example the 25th: what happens after it goes into the next month's run.
This is S2 of T-0250 without the pay day, which is built. It is its own card because it touches attendance, payroll and the locks together.

## Scope
- In: a cut-off day per group, 1 to 31 or none (= the calendar month, as today).
- In: the window of the run, stored when the run is opened and shown on the run and the payslip.
- In: confirming and reading the sheet by date range, also over two months.
- In: moves between groups, joiners, leavers, the first month after a change.
- In: web: the day in the create page and the group's settings, the window on the run page, the two days in the question before a move.
- Out: another calendar than the Gregorian month for the salary itself; payment more than once a month.

## Contract draft
`PayGroupSettings` gets `cutoff_day: 1-31 | null` with the `expected_version` it has today. In a shorter month it is the last day.
`PayGroupSettings.next_window { from, to }` and `PayrollRun.attendance_window { from, to }` are read only.

| Call | What |
|---|---|
| `PUT /v1/payroll/pay-groups/{id}/settings` | 409 `GROUP_RUN_OPEN` while a run of the group is open. Answers the first month it counts for and the length of that first window |
| `GET /v1/payroll/pay-groups/{id}/settings/cutoff-preview?day=` | the windows of the next three months, before saving |
| Confirming and reading the sheet | take `from` and `to`, or a run; the month stays as a short way for groups without a cut-off |
| Move of an employee to another group | its check names the days that would be paid twice or not at all and how they are settled; 409 `WINDOW_GAP` when it cannot |

**What must be true inside**
1. A window per group. Two groups of one legal entity may have different ones; each confirms its own range.
2. The run stores its window when it is opened. Salary, joining and leaving stay on the calendar month; only absence, lateness, overtime and unpaid leave follow the window.
3. Every day is in exactly one window: the first month after a change, the last salary of a leaver (the days after the cut-off go into it or into the settlement), the first month of a joiner.
4. A change counts from the next month without a run. A reopened run keeps the window it had.
5. The lock of a paid month, the attendance differences, the estimate and the gate of the run ask for the window of the group, not for the month of the legal entity.

## Effect on pay
- No amount changes for a group without a cut-off day, and none has one on the day this arrives.
- With a cut-off the salary of the month is the same; deductions and overtime after the cut-off come one month later.
- The first window after a change is shorter or longer than a month: its deductions are too. The page shows its length before saving.
- The monthly caps of deductions (Arts. 92, 93) hold for the month they are paid in.

## Files / areas
- backend: `attendance` (sheet by range, confirmation, differences), `payroll` (run, settings, locks, estimate, settlement, moves), migrations, OpenAPI
- web: `modules/payroll/payGroups`, `landing`, `run`, i18n

## Acceptance and tests
- [ ] With cut-off 25, an absence on the 27th is in the next month's run, and the run page shows the window.
- [ ] No day is lost or paid twice over twelve months, for cut-off 1, 19, 28 and 31, February, a leap year, a change, a move, a joiner, a leaver and a reopened run (property test over every day).
- [ ] Two groups of one legal entity with different windows confirm and run apart.
- [ ] A change is refused while a run of the group is open.
- [ ] A schedule or punch change inside a paid window is refused; the day after it is open.
- [ ] The estimate and the run read the same days.
- [ ] Tenant isolation, rights, and the speed of a run of 2,000 employees over two months of sheets.

## Open questions
- Decided by claude-orch on 2027-01-02, to be confirmed before building: the split of point 2 holds (salary on the calendar month, only attendance and unpaid leave by the window).
- A leaver's days after the cut-off: in his last salary or in the settlement? Proposal: in the settlement, which already closes everything.
- Is it built in one piece or in three: window and sheet, then moves and leavers, then the web? Proposal: three, with the setting offered only after the last.

## Related
T-0250 S2, T-0280 (section "What the cut-off day needs")
