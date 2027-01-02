# T-0288 — Cut-off day of the attendance per pay group

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (parity slices) |
| Deliverable | A pay group reads attendance from one cut-off day to the next |
| Role | claude-backend → claude-web |
| Owner | claude-backend |
| Status | IN PROGRESS: S1 to S2d written and in the final PR #1139, CI pending; S3 not started |
| Priority | P1 |
| Size | XL |
| Depends on | T-0250 S1, T-0280 S1b, T-0285 (stacked); migration 0154 |
| Reviewer | claude-qa |
| Branch | S1: `task/T-0288-s1-cutoff-server` (on `task/T-0280-joined-0152`) |
| Created / Started / Done | 2027-01-02 / 2027-01-02 / — |
| Source | Build sheet of the pay group settings (private, with claude-orch) |

## Goal
A group that pays before the end of the month can close its attendance on a day it chooses, for example the 25th: what happens after it goes into the next month's run.
This is S2 of T-0250 without the pay day, which is built. It is its own card because it touches attendance, payroll and the locks together.

## Scope
- In: a cut-off day per group, 1 to 31 or none (= the calendar month, as today).
- In: **the window of one month changed by hand** from the group's page (added 2027-01-02, it was missing here): the day on which this month's window ends, for this month only; the cut-off day of the group stays.
- In: the window of the run, stored when the run is opened and shown on the run and the payslip.
- In: confirming and reading the sheet by date range, also over two months.
- In: moves between groups, joiners, leavers, the first month after a change.
- In: web: the day in the create page and the group's settings, the window on the run page, the two days in the question before a move.
- Out: another calendar than the Gregorian month for the salary itself; payment more than once a month.

## Contract draft
`PayGroupSettings` gets `cutoff_day: 1-31 | null` with the `expected_version` it has today. In a shorter month it is the last day.
**S1 as built:** `cutoff_day` may be left out of the PUT (it stays), so the page of today goes on working. `next_window { month, from, to, days, set_by_hand }` is the open run's, else that of the next month without a run. The preview answers three of these.
`PayGroupSettings.next_window { from, to }` and `PayrollRun.attendance_window { from, to }` are read only.

| Call | What |
|---|---|
| `PUT /v1/payroll/pay-groups/{id}/settings` | 409 `GROUP_RUN_OPEN` while a run of the group is open. Answers the first month it counts for and the length of that first window |
| `GET /v1/payroll/pay-groups/{id}/settings/cutoff-preview?day=` | the windows of the next three months, before saving |
| `PUT /v1/payroll/pay-groups/{id}/windows/{month}` | `{ to, expected_version }`: another last day for this one month; `to: null` = the cut-off day again. 400 `to` OUT_OF_RANGE (not a day of that month); 409 `GROUP_RUN_SENT` once the run was sent or ever locked, `LATER_MONTH_OPENED` when the month after has a run. An open run is marked for a new calculation. The first day is shown and cannot be chosen: it follows from the month before |
| Confirming and reading the sheet | take `from` and `to`, or a run; the month stays as a short way for groups without a cut-off |
| Move of an employee to another group | its check names the days that would be paid twice or not at all and how they are settled; 409 `WINDOW_GAP` when it cannot |

**What must be true inside**
1. A window per group. Two groups of one legal entity may have different ones; each confirms its own range.
2. The run stores its window when it is opened. Salary, joining and leaving stay on the calendar month; only absence, lateness, overtime and unpaid leave follow the window.
3. Every day is in exactly one window: the first month after a change, the last salary of a leaver (the days after the cut-off go into it or into the settlement), the first month of a joiner.
4. A change counts from the next month without a run. A reopened run keeps the window it had.
5. The lock of a paid month, the attendance differences, the estimate and the gate of the run ask for the window of the group, not for the month of the legal entity.

## The rule of the days (accepted by claude-orch, 2027-01-02)
**One rule for everybody, and the cases follow from it.** Each run keeps a window for each person: `from` = the day after the last day that a run of his covered (locked or skipped, in whatever group), or his first day of work if none
did; `to` = the cut-off day of the group in that month (the last day of a shorter month; no cut-off = the last day), or the day set by hand. So no day is in two windows and none is between two, by the way it is
worked out and not by a check. The salary is that of the calendar month.

Examples with cut-off 25 unless said:

| Case | Window | Salary |
|---|---|---|
| Every month | 26 Feb to 25 Mar | March, whole |
| First month after none → 25 (February was whole) | 1 to 25 Mar, 25 days. 26 to 31 Mar go to April | March, whole |
| 25 → none | 26 Feb to 31 Mar, 34 days | March, whole |
| 19 → 25, and 25 → 19 | 20 Feb to 25 Mar (34 days), and 26 Feb to 19 Mar (22 days) | March, whole |
| By hand: March ends on the 20th | 26 Feb to 20 Mar; April then begins on 21 Mar | March, whole |
| Joins 10 Mar | 10 to 25 Mar | his days of March |
| Joins 28 Mar, after the cut-off | not in the March run, which says so (`JOINED_AFTER_CUTOFF`). April: 28 Mar to 25 Apr | April, and a line of its own for his 4 days of March |
| Leaves 20 Mar | 26 Feb to 20 Mar | his days of March |
| Leaves 28 Mar, after the cut-off | March: 26 Feb to 25 Mar. 26 to 28 Mar go into the settlement | his days of March, to the 28th, in the March run |
| Leaves 3 Apr | April: 26 Mar to 3 Apr | his days of April |
| Moves in April from cut-off 25 to a group without one | 26 Mar to 30 Apr | April, whole, in the new group |
| Moves in April from no cut-off to 25 | 1 to 25 Apr | April, whole, in the new group |

With this rule a move is never refused for a gap, so 409 `WINDOW_GAP` falls away; the question before the move shows his window.
A run that is reopened keeps its windows. A day that changes inside a covered window stays a difference of that month, as today.

**Decided by claude-orch, 2027-01-02**
1. The absence of one window never costs more than the salary of the month. Nothing is carried on, and the run says in words what was not taken: shown, never dropped in silence.
2. The late joiner is paid in the next run, his earlier days on a line of their own, his insurance for the month it belongs to. **Inferred, not seen:** how the comparison pays him, and whether his attendance before that month
   counts, is on claude-jisr's list. The rule stands in one place in the code, so it can change.
3. Attendance after the last window in the settlement is the second piece. Until it is merged, the run or the settlement of a leaver with such days says that they are not counted.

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
- Decided: a leaver's days after the cut-off go into the settlement (second piece).
- Decided (claude-orch, 2027-01-02): three pieces, each reviewed by itself, and the web offers the setting only after S3.
  - **S1** the window of a group that takes attendance live or not at all: settings, run, per person, by hand, most that is taken, locks. Migration 0154.
  - **S2** the confirmed sheet by range, so that every source can have a cut-off; movers into such a group.
  - **S3** the late joiner in the next run with a line of his earlier days; the leaver's days after the cut-off in the settlement.
    Migration 0163. **Rule of S2 (accepted by claude-orch, 2027-01-02):** (1) a group with a cut-off has its own sheet per month: the people it pays, the days of their windows; everybody else stays on the sheet of the legal
    entity; (2) every day of a person is on exactly one sheet, that of the run that counts it; (3) it can be confirmed from the day after the window ends, and the closing day of the company does not apply to it; (4) confirming,
    opening again, chain, decisions and exclusions as today, each group by itself, the page names who still has to confirm which sheet, and the run says which days are missing; (5) a change of a confirmed day is a difference and goes into the
    next open sheet of the group that pays him; (6) 409 for a change of the cut-off or a day by hand while that sheet is confirmed; days already confirmed stay where they are. Tests: a move inside the window, a joiner, a leaver,
    a cut-off set or removed between two months.
  - **S2b** (migration 0168) a named reviewer per group, one person who can be changed. He confirms besides those who hold the right. Written on `task/T-0288-s2b-sheet-reviewer-server` (on S1b), not compiled yet: `PUT .../pay-groups/{id}/attendance-reviewer`, saved with the managers. Web: the card of the managers gets this one person; whoever only reviews has no permission, so the menu entry of the sheets has to ask `listTimeSheets`.
  - **S2c** (column in 0168) a whole sheet can be left out: the run then takes nothing from attendance, and says so, to its approver too. Written on `task/T-0288-s2c-sheet-left-out-server` (on S2b), not compiled yet: `left_out` with a reason when confirming; opening the sheet undoes it. The run names people and days with punches that are left out (`sheets[].left_out`), the request of the approver too. Nothing on the payslip says that somebody was present. Web: the choice beside "without effect", the line on the run page and two facts in the approval details.
  - Later, once it is known what it does to an open run: changing the cut-off while a run is open, with no day twice or lost.
  - **S1b** (claude-orch, 2027-01-02, from the reading of #1082; its own PR, right after S2 compiles and before S3; until it is merged the contract says the setting is not for use):
    - q1082-2: 409 in `set_window` and when a run is opened, when a sent or locked run of the next month holds a payslip of one of its people that does not begin the day after the new end. **[done]**
    - q1082-3: a day of the month before is priced with the pay of that day. **[done, for every kind; the divisor, the hours of the day and the free minutes are in the README]**
    - q1082-4: the check of the source looks at the group's own source too, not only the run's. **[S2 removed this check: every source reads the days of the window]**
    - q1082-5: `locked()` and `runs_of_leave` ask for the run of the person's own group, not of the legal entity. **[done]**
    - q1082-6: the preview of a short absence by the window. **[done in S2 (`sheet_of_day`)]**
    - q1082-7: annual leave on lines of its own is clipped to the calendar month; the contract and the README name every kind. **[done]**
    - q1082-8: the words say "attendance only", or the days are clipped. q1082-9: `hold_to` sets `lowered_to`. **[8: gone with S2, his attendance of these days is counted too; 9: done]**
    - q1082-10: the missing tests, above all a property test over all people: each day is counted exactly once or is named in `not_counted`. **[`attendance_windows_rules_db.rs`, `group_sheets_db.rs`]**
  - Two conditions for S1: a group without a cut-off day calculates exactly as before (`whole_payslip_db.rs`), and the contract says which days no run counts yet (`cutoff_day` of the settings, the two PUTs).

## Hand-off (always current)
**S1 server.** Built as the rule above says. In words:
- Inferred, not seen: how the comparison pays the late joiner. S1 pays him in his own month as today, S3 moves him.
- A group needs its own source LIVE or NONE for a cut-off or a day by hand: 409 SHEET_IS_MONTHLY. After a cut-off is taken away, the source is fixed until the long month was run.
- `to` by hand is a day of that month: a window that ended in the month before would leave a month without any day.
- A month a group did not run is not bridged: its next run begins on the first of its month. Only a trial run and the preview look over such a gap. The days between (also those of a skipped month) are counted by nobody: the next run says ATTENDANCE_DAYS_NOT_COUNTED with the exact days on the payslip of each person concerned, as for the other two holes, and its approver reads it there (q0154-1, decided by claude-orch). Who left inside such a month has no payslip in the next run, so he is not named.
- **Repaired in S1b (q1082-3), wrong before it:** a day of the month before is priced with the pay of this month, whatever the company chose for a raise. Pay 10,000, from 1 March 13,000, absence on 27 February: the March run takes 433.33 and must take 333.33.
- When the old group of somebody who moved has not opened its month yet, the new one begins after the day on which that run will end. If it ends on another day after all, the check at sending and lock says INPUTS_CHANGED.
- **Deploy note for the release list (0154).** 1. Replace every api and worker, 2. see that none of the release before runs, 3. only then may a group have a cut-off day. The release before calculates the calendar month, and nothing in the program stops it.
- Web, after S3: words for ATTENDANCE_DAYS_NOT_COUNTED and ATTENDANCE_OVER_SALARY, the window on the run and the payslip, the setting, the preview, one month by hand.

**S2 server (migration 0163, branch `task/T-0288-s2-sheet-windows-server` on S1).** Built as the seven points say. In words:
- All routes of a sheet take `pay_group_id`; left out = the sheet of the legal entity. The list shows both kinds with their days. The run names its sheet, the days of it and who can confirm it; the refusal at sending has `days:<from>/<to>`.
- SHEET_IS_MONTHLY is gone: every source can have a cut-off day. In its place 409 SHEET_CONFIRMED while the sheet of the group or the one of its legal entity is confirmed for a month without a run.
- A group has its own sheet for every month whose days are not the calendar month, also for the long month after the cut-off day was taken away.
- Somebody recorded after the sheet of his group was confirmed stands on no other sheet: his run says he was left out, and the sheet of the group is opened and confirmed again to count him (q1096-3).
- Somebody who comes from such a group into one without brings the days nobody counted: they stand on the sheet of his legal entity, and its first day is then before the month.
- Nobody has to act for the closing day of a group's sheet: the company's closing day is not for it.
- Somebody left out of a confirmed sheet, or on one without effect, stands there with his days all the same (`time_sheet_people`, q0163-4): no second sheet takes them. Limit: sheets confirmed before 0163 have no such rows; that matters only for somebody left out there who moves into a group with a cut-off before the month has a run.
- **Deploy note (0163).** (1) The release with S1 on every api and worker; an older one fails on every sheet after this file, also on those that exist. (2) The migration. (3) The release with S2 on every api and worker. No pay group gets a cut-off day before (3) is done.
- Web, after S3: the list with the groups' sheets, `pay_group_id` in every call of the sheet page, who confirms which sheet on the run page, words for SHEET_CONFIRMED on the cut-off day.

**S2b reviewer, S2c sheet left out (0168), S2d run sent without its sheet (0172).** Stacked PRs #1104, #1105, #1106; judge them by the tip (#1106): the lower ones alone fail clippy and lack the payroll locks of `Payroll::new`.
- S2b: a pay group names who reviews its sheet. He sees that sheet only.
- S2c: a whole sheet can be left out on purpose. The run, its approver and the chain of the sheet read how many days with a punch that is.
- S2d: one yes sends a run without the sheets nobody confirmed. What such a sheet says later becomes differences PAID_BEFORE, measured against what the run paid: the day in full, or the leave it counted at its lock.
- A run is refused (ATTENDANCE_CHANGED) when the sheet of its group begins before every day it counts: an earlier month with a confirmed sheet is paid first (q1103-1).
- Known limit of S2d (q1106-18): a run that is sent without its sheet is not asked about the days between an earlier confirmed month without a run and its own first day; they stay on no sheet until that month's sheet is opened and confirmed again. No pay changes.
- Known limit of S2d (q1106-19): the new group of somebody ran January, has no run of February and its March is not open yet: its days of March are then expected from 26 February, but its run will begin on 1 March. When the old group's sheet of February is confirmed in between, his 26 to 28 February stand on no sheet until that sheet is opened and confirmed again. No pay changes.
- Known limit of S2d: a holiday entered after the lock on a counted sick day is not given back.
- After the re-checks, on top of 7e356c0ba: what a run paid is measured again when it is locked (q1106-9). Nobody who stands on a sheet leaves it out or confirms it without effect, except the account owner: 403 OWN_RECORD (q1104-2 of the auth review). The gate compares each person's first day on the sheet with the first day the run counts of him (q1103-3) and names an unpaid earlier month first, `unpaid_month:<YYYY-MM>` (q1103-4). A person recorded late has no named days before the group's first run (q1103-5). `payroll::unconfirmed::paid_without_sheet` is for the settlement (q1106-6).
- Days on no sheet: a group whose first run begins on the 1st left the days after the cut-off day of the month before on none. Rule now (`windows::own_days`): a month without a run stands on the group's own sheet to its last day as soon as the group has a run of a later month, because no run can count it any more. Before that run is open the month can still be paid to the cut-off day, and its sheet ends there; the rest is then named by nobody yet. A sheet of that month confirmed to the cut-off day stops the later run (`unpaid_gap`, `unpaid_month:<YYYY-MM>`). A locked run can have the gap only when it was locked before this change; then the sheet of the month before shows the days as soon as it is read, and is opened again when it was confirmed. No pay changes.
- Last rows, on top of 55ca9c0f4: a payslip that names no days counted from the first of its month (q1103-6); `unpaid_month` names no month before the group's latest run (q1103-7) and only when the sheet begins too early (q1106-15); a day HR ignored before the lock is measured at the lock too and keeps the answer, so the same leave entered again after it opens a difference (q1106-13). New tests of these wait for CI.
- q0154-1 (a sent run that comes back after the days changed): cannot happen. While a run is sent the cut-off day is refused (GROUP_RUN_OPEN) and so is its month by hand (GROUP_RUN_SENT), so no code; a test holds it. The day basis of T-0287 has no such refusal and needs its own function.
- Row, not built (q1104-4): the naming of a reviewer survives a suspended membership and counts again when it is made active. Clear it, or show it at the reactivation.
- Rows of the web (#1131), for the server part of S3, not built: (1) a flag on TimeSheet and TimeSheetListItem that the reader is the named reviewer; (2) the pay group in ATTENDANCE_SHEET_REMINDER, its link opens the sheet of the legal entity now; (3) `pay_group_id` on OpenDifference and as a filter of listTimeSheetDifferences; (4) the attendance window in the month overview for a group without a run.
- **Deploy note (web #1131).** 0172 and the release with S2d (#1106) on every api and worker before that web: it offers sending without a sheet as soon as the attendance of a run carries `unconfirmed`.
- q1105-2 is on the release list.
- **Release step (days on no sheet).** No pay group gets a cut-off day before the release with `windows::own_days` (#1106, 43822f524) runs on every api and worker: an older one leaves the days before the first run of a group on no sheet.

**Evidence, local turn 2027-01-02, tree f8acbfc5a:** clippy with all targets and features for payroll, attendance, approvals, leave, reports, api: clean (before the last small edits). group_sheets_db: all 24 passed (23 in one run, the last one alone after its test data was corrected). run_figures_db 4 of 4. Contract check against the built server OK. Not run: permission_matrix, isolation, the two db tests of 0172, payroll lib and the other suites, a real server.

**Web (claude-web, 2027-01-02, branch `task/T-0288-cutoff-web`, on #1110 with #1106 at 55ca9c0f4).** Built: the cut-off day with its preview and the days of one month, the sheet of a pay group (list, sheet, board, links), its named reviewer with the menu entry, a whole sheet left out, the second bar and the days under the period, sending without a confirmed sheet after a yes, the differences that stop a confirmation as links (T-0293), q1110-1, q1110-2.
- **Deploy note.** The cut-off day and the days of one month are offered only in a build with `VITE_PAY_GROUP_CUTOFF=on`. A production build without it shows them only for a group that has them already. Turn it on after S1, then 0163 and S2, run on every api and worker. Sending without a sheet has no switch: the page offers it when the server sends `unconfirmed`, so 0172 has to run on every api and worker before this web does.
- **Evidence:** type check, lint, i18n (32), build with bundle budget. Payroll, approvals and mocks: 2481 of 2486 passed; of the five, four were repaired and one ran out of time on a loaded machine. Run page, landing, rights and sheets again after that: 998 of 998. Pictures against the mock: `_evidence/2027-01-02_cutoff-web`. Not run: the whole suite in one piece, CI, a real server.
- **Gaps of the server:** a sheet does not say that the reader is its named reviewer (the web infers it from the list, and the menu asks for the list once); the reminder of a sheet carries no pay group, so its link opens the sheet of the legal entity; a waiting difference has no pay group and the list of differences no filter for one; the overview of the month gives no attendance days for a group without a run.
- **Not found in the reference, so not copied:** pictures of the sheet pages (ours keep their look), how the earlier days of a late joiner are paid, what happens to a sheet when the cut-off changes, from which day a sheet can be confirmed.

## Related
T-0250 S2, T-0280 (section "What the cut-off day needs")
