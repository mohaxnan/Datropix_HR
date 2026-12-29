# T-0253 — Half-day leave

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Leave (reference parity, capture 2026-12-24) |
| Deliverable | An employee can take the first or second half of a working day as leave; balance, attendance and payroll agree |
| Role | claude-db → claude-backend → claude-web |
| Owner | claude-backend (S1 server, PR #865, merged; S2 part A server, branch `task/T-0253-s2-server`) · claude-web (S3 screens, PR #880) · S2 part B not claimed |
| Status | ACTIVE: S1 server merged (PR #865, migration 0112); S3 screens merged (PR #880); S2 part A (attendance + payroll read, live) merged (PR #928, 2026-12-28); S2 part B (confirmed sheet, migration 0127, then the switch) open |
| Priority | P1 |
| Size | L (3 slices) |
| Depends on | T-0254 S2 (day count from the employee's own schedule), T-0248 S2, T-0237 (attendance policies); shares `backend/crates/leave/**` |
| Reviewer | claude-qa (each slice) · claude-db signs the migration |
| Branch | task/T-0253-<slice> |
| Created / Started / Done | 2026-12-24 / 2026-12-27 / — |

evidence: private repo, indexed in its README.md

## Goal
Leave is whole days only today. After this card the company may switch on half-day leave. The employee picks one day and
"first half" or "second half"; the half's times come from his shift on that day; the balance counts 0.5 day; attendance
shows the half and does not treat it as late or early leave. This card takes over T-0248 S6 row 10 (hours stay with the
excuse policy, T-0237).

## Slices (each slice = one PR)

### S1 — table and server
- Company switch "half-day leave" (off by default), and per leave type "may be taken as a half day".
- A request can be for one day with part = FIRST_HALF / SECOND_HALF. Day counts and balances move from whole days to
  half-day precision everywhere they are stored and summed (migration checked by claude-db; no rounding loss).
- The half's start and end come from the employee's shift that day (split at the shift midpoint, or at the break if the
  pattern has one). No shift that day = refused with a clear reason.
- Two halves of the same day by one employee = one full day; overlap rules treat halves correctly.

### S2 — attendance and payroll read
- The day shows "half-day leave (first / second)"; the expected work window is the other half only, so no late, early
  leave or absence is raised for the leave half.
- Unpaid half-day leave deducts half a day; paid half-day leave changes nothing in pay.

### S3 — screens
- Request dialog: "half day" choice with first / second and the resulting times shown; team calendar and lists show the half.
- Settings: the company switch and the per-type switch.

## Scope
- In: the three slices, for annual and company leave types that allow it.
- Out (do NOT do here): hourly leave (excuse policy, T-0237); half days on event-based statutory leave (maternity, death,
  marriage, Hajj, exam) unless the law check says otherwise.

## Files / areas locked
- `backend/migrations/` (one new migration; number reserved by claude-orch)
- `backend/crates/leave/**`, `backend/crates/attendance/**` (S2 read only), `backend/crates/payroll/**` (S2 read only)
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/leave/**`, `web/src/modules/time/**` (the day label), mocks and i18n files
- Added for S1 (2026-12-27, no other active card held them): `backend/crates/tenancy/src/settings.rs` (the company switch),
  `backend/crates/reports/src/leave.rs` (taken days in hundredths), `backend/bins/api/src/routes/leave.rs` (the day-count
  parameter), `infra/monitoring/restore-drill/synthetic-seed-tenant.sql` (one half-day row), and the struct literals of the
  changed inputs in the tests of discipline, payroll, reports, today and the api permission matrix

- Added for S3 (2026-12-28, inside the web zone, no other active card held them): `web/src/modules/settings/settingsSections.ts`
  (what the setting affects), `web/src/modules/reports/LeaveReportPage.tsx` (days taken in hundredths, q865-5),
  `web/src/test/adminFixtures.ts` (the setting's row), and the tests beside them (`settings.test.tsx`, `reports.test.tsx`)

- Added for S2 part A (2026-12-28; payroll `attendance_difference`, `attendance_month`, `calc`, `runs` granted by claude-orch, the rest
  listed here as asked): `backend/crates/attendance/src/{lib,compute,report,now,outside,short_absence,overtime_request,roster,
  punch_reminders,half_leave}.rs` and one literal line (`half: None`) in its tests `{roster_import,sheet_private,roster,roster_tools,
  attendance,punch_reminders,overtime_request,sheet_confirm}_db.rs`; `backend/crates/leave/src/{half_day,calendar,payroll}.rs`,
  `leave/tests/half_day_db.rs`; `backend/crates/payroll/src/{payslips,corrections,inputs,payslip_pdf,work_days}.rs`, literal lines in
  `payroll/src/{run_table,wps,columns}.rs` and `backend/crates/reports/src/payroll.rs`, new `payroll/tests/half_day_pay_db.rs`;
  `backend/crates/today/src/person.rs`; the three crate READMEs. NOT touched: `attendance/src/sheet/**`, any migration.

## Acceptance criteria
- [ ] Switch off = no change anywhere; existing leave, attendance and payroll tests green without change.
- [ ] A first-half request on a 08:00–16:00 shift covers 08:00–12:00, takes 0.5 day from the balance, and a punch at 12:00 is not late.
- [ ] Two half-day requests on one day equal one day; a half day overlapping a full-day leave is refused.
- [ ] Unpaid half day deducts exactly half the daily wage (money test); balances with halves sum without rounding drift over a year.
- [ ] No shift on the day → refused; a type that does not allow halves → refused.
- [ ] Screens in ar / en, phone width; mocks answer like the server; contract first, client regenerated.

## S1 as built (claude-backend, PR #865, branch `task/T-0253-s1`, migration 0112)
- Company switch = setting `leave.half_day_enabled` (off by default). Type switch = `leave_types.half_day_allowed` per version.
- Request: `day_part` FIRST_HALF / SECOND_HALF on ONE date. The window comes from the employee's published shift of the day
  (`leave::half_day::window_of`): one work period is cut at its midpoint; two periods (split day) are the two halves; no shift,
  an open pattern and three periods are refused with a reason. Stored on the request as minutes from the midnight of the date
  (`part_start_minute`, `part_end_minute`).
- Half-day precision: `leave_requests.days_x100` (generated: 50 for a half, else `days` x 100) is the one figure read by the
  balance, pending, year ends, late-approval correction, yearly limit, cancel and the leave report. `days` stays the counted dates.
- Overlap: a half against a whole-day leave or the same half = 409; the other half is a second request (two halves = one day).
- Decisions taken in S1 (claude-backend; say so if they should differ):
  1. Until S2, a type may allow half days only when it is paid in full (`half_day_allowed` NEEDS_FULL_PAY otherwise): payroll does
     not read the half yet, so no pay may depend on it. **S2 lifts this** together with the unpaid half-day deduction.
  2. Only the annual leave and company types, without pay tiers and without an event date (card scope).
  3. A day of three work periods is refused (two breaks, no single place to cut). A day of one period is cut at the midpoint of
     its span: the pattern keeps only the length of the unpaid break, not its place.
  4. Attendance still treats the date of a half-day leave as a whole leave day until S2 (nothing is raised for the worked half).
- Rows closed: none yet (roadmap L6 closes with S3, when the function is on the screen; QUALITY A.9).

## Evidence (filled by owner before moving to review/)
- Test command + result: nothing run locally (under 1 GB RAM free; CI only). CI of PR #865: see the Log line of 2026-12-27.
- New tests: `backend/crates/leave/tests/half_day_db.rs` (6 tests, real PostgreSQL), unit tests in
  `backend/crates/leave/src/half_day.rs` (5) and `law.rs` (`half_days_sum_without_drift_over_a_year`, `days_text_shows_halves`).
- Acceptance criteria covered by S1: switch off = no change (`half_days_need_the_company_switch_and_the_type_switch`); first half of
  08:00-16:00 = 08:00-12:00 and 0.5 day (`a_first_half_takes_the_morning_of_the_shift_and_half_a_day_of_the_balance`); two halves =
  one day, half over a whole-day leave refused (same test and `a_half_day_on_a_day_of_whole_day_leave_is_refused`); no shift and a
  type that does not allow halves refused (`a_day_without_a_shift_to_cut_is_refused_with_its_reason`,
  `only_types_paid_in_full_without_tiers_or_events_allow_half_days`); no drift over a year (`law.rs`). NOT covered (S2 / S3): the
  punch at 12:00 not late, the unpaid half-day money test, the screens.
- Screenshots / logs: none (no screen in S1).

## S3 as built (claude-web, PR #880, branch `task/T-0253-s3-web`)
- Request dialog: "whole days / first half / second half" for a type that takes halves; a half asks one date; the times and the
  0.5 day come from `GET /v1/leave/day-count?day_part=`; each of the 7 refusals of `day_part` has its sentence under the choice.
- Leave type forms (new version, company type): the `half_day_allowed` switch, offered on the annual leave and company types; the
  two refusals (NOT_ALLOWED, NEEDS_FULL_PAY) are said as it is ticked and when the server answers them; a tag in the list.
- Settings: `leave.half_day_enabled` with label, description, search words and "affects". The server refuses true with
  HALF_DAY_NEEDS_S2 until S2: the screen says the sentence under the switch and nothing is saved. **The switch stays refused until S2.**
- My leave, team calendar (mark, words, legend), approval details, inbox line, cancel dialog: the half and its times, days read from
  `days_x100`. Leave report: days taken read from `taken_in_period_x100` (q865-5).
- Mocks answer like the merged server: the order of the request refusals (`requests::half_of`), the type rules (`types::validate`),
  the overlap of halves, the settings refusal, the report totals in hundredths.
- Not in S3: the day label in `web/src/modules/time/**` (nothing to show until S2 sends the half in attendance).

## Evidence S3 (claude-web, 2026-12-28, local run on the branch after `git merge origin/main`, Node 24.24.0)
- `npm run lint --workspaces --if-present`: exit 0 (ESLint `--max-warnings=0` + Stylelint).
- `npm run typecheck --workspaces --if-present`: exit 0.
- `npm test --workspaces --if-present`: exit 0. web 213 files / 3242 tests passed; date-utils 44; design-tokens 25; i18n 32
  (ar and en keys identical).
- `npm run build --workspaces --if-present`: exit 0. `check-bundle-budget`: entry 93.8 kB <= 101 kB; start-up 450.2 kB <= 495 kB
  (25 preloaded); largest chunk 488.4 kB <= 500 kB; no mock code. `check-built-css`: no physical left/right.
- `npm --prefix contracts/tools run generate`: no change to `packages/api-client` (the client matches the merged contract).
- First run found 2 red tests, both test set-up, fixed without touching a rule: `cancelLeave.test.tsx` set `days: 5` on a mock
  request without the new `days_x100` (now 500 with it); `halfDay.test.tsx` seeded the waiting request as my own, which the
  inbox never lists (now asked by a colleague).
- New tests: `halfDayModel.test.ts`, `halfDay.test.tsx` (request form, lists, calendar, approvals, type switch, mocks);
  `settings.test.tsx` "half-day leave cannot be switched on before attendance reads it..." (ar + en, through the mock server's own
  answer); `reports.test.tsx` "shows a half day in the days taken: 1.5..." (row 1.5, total 13.5). Both new tests were seen to fail
  when the code they guard was changed back (the report reading whole days; the mock accepting true).
- Acceptance criteria covered by S3: "Screens in ar / en; mocks answer like the server; contract first, client regenerated" by the
  tests above. NOT verified: phone width in a real browser, a UX review (claude-ux), CI on the pushed head, the e2e job.
- Screenshots: none.

## S2 part A as built (claude-backend, branch `task/T-0253-s2-server`, no migration)
Stacked on PR #877 (T-0255 S1, head `8f7e47a9f`, which holds main `af7c90e9f` with #902; #902's rule `passed_months` is kept). The company switch stays
refused (`HALF_DAY_ATTENDANCE_READY` false) and NEEDS_FULL_PAY stays: no customer can have a half-day leave before part B. Tests write
the rows directly, as S1's tests do.

**Attendance.** `LeaveSpan.half` (part + stored window) comes through the calendar port. One function, `attendance::half_leave::day_leave`,
answers every reader: a whole leave day, or a half with its hours. `compute_day` gets the hours as `DayFacts::leave_half`, beside and
apart from the approved short absences of #877 (`DayFacts::away`): both are hours he is not expected, but only short absences count as
`excused_minutes`.
- One period: the leave half takes its share of the scheduled minutes and of the unpaid break; the other half is judged normally (late
  from the end of a first-half leave, early leave before the start of a second-half leave).
- Two periods (split day): each period is a half; the worked period is judged as it always was.
- Night shift: the window is in minutes from the midnight of the date, up to 2880, so a half after midnight is read on the right day.
- Flexible start: it does not begin again after a first half on leave (the same rule as after a short absence); with a second half on
  leave the end he owes still moves with his check-in.
- Overtime: before / after the shift as before; overtime after a target counts against the target less the leave share.
- Short absence beside a half: only the worked half can be excused; both are taken out of the day, each counted once.
- Two halves on one date = a whole leave day. A holiday wins. A rest day stays a rest day.
- Open / hours-only pattern, three periods, no plan: NOT judged, the day stays a whole leave day (safe: nothing is raised).
- **The shift changed after the approval** (the stored window is no longer exactly a half of the day's plan): the day is NOT judged and
  stays a whole leave day (`judged: false` on the wire). He is never late or absent by hours he was told were leave, so he cannot lose
  pay by the change; the leave still costs its half day of balance and, when unpaid, half a day's wage. The other choice (cut the new
  shift at its own midpoint) would judge him on hours nobody told him; refused.
- Absent on the worked half: status ABSENT with `half_leave::absent_x100` = 50.

**Readers of approved leave in attendance, and what each does with a half**

| Reader | Decision |
|--------|----------|
| `report::compute`, `compute_judged`, `compute_days_as_if`, `employee_days` (daily report, payroll live, "what if" of a request) | judged on the other half; the day carries `half_day_leave` {day_part, times, judged} and keeps the leave code |
| `report::compute_days` (the monthly sheet's reader, `sheet/**`) | UNCHANGED: a half-day leave is a whole leave day, as in S1. Part B |
| `now` (where a person is now) | judged; inside the leave half and not at work = ON_LEAVE, never "late" or "absent"; at work = as he is |
| `punch_reminders` | a half does not silence the day: start reminders move to the end of a first-half leave, end reminders to the start of a second-half leave; nothing inside the leave half; a whole or unfit leave day = no reminder. q883-3 only as far as halves go |
| `outside` (punches outside the windows) | the hours of the half move the check-in / check-out windows as an approved absence does, so a punch at the end of the leave is inside |
| `short_absence` (request + look-ahead) | only the worked half is schedule: hours inside the leave half are refused as outside the schedule; a whole / unfit leave day is refused as before |
| `overtime_request` | allowed on a judged half day; refused on a whole or unfit leave day as before |
| `roster` conflict check (leave against a shift) | warns only for a whole or unfit leave day; a judged half has work to do |
| `roster` cells, day counters, export; demo seeding | UNCHANGED: the day shows as leave (a cell has one state). Screens that want the half read `half_day_leave` of the day |
| `today` person overview | on a judged half day attendance tells the state (at work / late / absent), outside it the leave does |
| `today` board lists | unchanged: lists the leave with its `day_part` (S1) |
| `discipline` | reads holidays only; nothing to do |
| `sheet/**`, `time_sheet_days`, differences | part B |

**Payroll (live attendance).** Unpaid leave and absence are counted in hundredths of a day from the leave module to the payslip:
`leave::payroll::unpaid_days_x100` (50 a half; two halves of one date = 100) -> `EmployeeMonth.days_x100` -> one line.
- Line = `monthly wage x hundredths / (day divisor x 100)`, one rounding, integers only. The halves of the month are added before the
  rounding. 13 000.00 SAR, divisor 30: a day 43 333 halalas, half a day 21 667, 1.5 days 65 000, 2.5 days 108 333; two unpaid halves =
  43 333 exactly (the payslip is the one of a whole unpaid day, line for line).
- A paid half changes nothing (the payslip equals the one of a month without leave).
- Absent on the worked half: ABSENCE 50 = 21 667. Never a whole day for a half, never the same half twice.
- **A day never costs more than its wage** (decision of claude-orch after #928). An unpaid half and the absent other half of the SAME
  day are two lines, each rounded on its own: 21 667 + 21 667 = 43 334 for a day of 43 333. The rule (`calc::EmployeeMonth::
  same_day_excess`): the halves of the `n` such days of a month cost together at most `n` days at the daily wage, rounded once; what
  they would cost above it (0 or 1 halala a month) comes off the ABSENCE line, never off the leave line: 21 666 + 21 667. The days are
  counted by the live read (`Attended::unpaid_half_absent_days`) and stored as `facts.days_x100.same_day_halves` (only when not 0).
  Halves of different days are not capped (21 667 + 21 667), and a month of whole days is not changed by a halala.
- The attendance totals (`AttendanceTotals.absent_x100`, daily report and summary) say 0.5 absent where pay deducts 0.5;
  `absent_days` still counts the day as one.
- Day basis (0114): half of 1/30 or of 1/days of the month (31 days: 20 968; 28 days: 23 214). First / last month: half of the FULL
  daily wage, as a whole unpaid day. Late minutes, overtime base, GOSI, holds, trial runs, the difference after a confirmed month: they
  read amounts or the wage, not day counts; unchanged (unit test `half_a_day_moves_no_other_line`).
- **How it is stored.** `payroll_payslips.facts.days_x100 {absent, unpaid_leave}` and line `quantity_x100` are written ONLY when a
  figure is not a whole number of days; `absent_days`, `unpaid_leave_days`, `quantity` are then rounded down. A month of whole days is
  stored byte for byte as before, and a payslip stored before reads unchanged (no key = whole days). Payslip PDF says "0.5 days" /
  "1.5 يوم". `work_days.unpaid[].days_x100`, `work_days.days_not_paid_x100` the same way. The change list of a recalculation
  (ATTENDANCE_CHANGED / LEAVE_CHANGED) sees half a day.
- Contract: additive only (`AttendanceDay.half_day_leave`, `AttendanceHalfLeave`, `LeaveDayPart`, `DaysX100`, `PayLine.quantity_x100`,
  `PayslipFacts.days_x100`, `UnpaidDays.days_x100`, `WorkDays.days_not_paid_x100`), none required. Client regenerated.

**What a reviewer may question**
1. Unfit window = day not judged (T-0116 b928-1). 2. The cap takes the halala off the ABSENCE line, and a mixed month (one such day
and another unpaid half) may be one halala under the exact total, in his favour. 3. The Excel attendance report still prints whole
absent days (T-0116 b928-3). 4. Roster cells show a half day as leave. 5. `days_paid` of `work_days` counts a half-unpaid day as paid
(the exact figure is `days_not_paid_x100`).

## S2 part B: handoff for a fresh builder (not started; may start 2 January 2027, 08:00 Riyadh)
**Start when** PR #879 (migration 0116, rewrites `attendance/src/sheet/**`) and part A (PR #928) are in main. Migration number: **0127** (0123 went to PR #945, 0124 to #951)
(claude-db signs it). Branch `task/T-0253-s2b` from main. Read first: "S2 part A as built" above, `attendance/README.md` "Half-day
leave", `attendance/src/half_leave.rs`, `report.rs` (`JudgedDay`, `Halves`).

**Why it is needed.** A confirmed sheet stores ONE status a day and no half. A half-day leave is stored as a whole ON_LEAVE day: paid and
unpaid halves pay right, but the worked half is never judged (late / early / absent not raised: overpaid, never underpaid), a difference
after the confirmation is valued as a whole day, and the day cap has no days to count. So the switch is off.

**Steps**
1. Migration 0127, `time_sheet_days`: `leave_day_part text` (FIRST_HALF / SECOND_HALF), `leave_part_start_minute int`,
   `leave_part_end_minute int`, `leave_judged boolean`, `absent_x100 int` (0 / 50 / 100); one CHECK that the four leave columns are all
   null or all set, as `leave_requests_day_part_check` of 0112. Old rows: null = whole day. Grants as the table has. Register nothing
   (no new table). `sheet/days.rs`: `SheetDay` / `ComputedDay` carry `half_leave: Option<HalfLeaveDay>` (write and read).
2. `attendance/src/report.rs` `compute_days`: `Halves::WholeDay` -> `Halves::Judged` and return the half; then delete `Halves`. The
   sheet's issue list (`sheet/board.rs`, `ready.rs`) raises late / early / absent for the worked half only; `facts(item).key()` includes
   the half and `judged`, so a changed half is a difference (`sheet/reconcile.rs`, `differences.rs`).
3. Payroll from a sheet, `payroll/src/attendance_month.rs`: `Attended::add` adds the stored `absent_x100` (it adds 100 for every ABSENT
   day today) and counts `unpaid_half_absent_days` as `live()` does; `leave_as_confirmed` compares the half on the sheet with the half
   now. `attendance_difference.rs` `Taken { absent, unpaid_leave }` in hundredths. `leave/src/payroll.rs`: a twin of `lost_share_on`
   in hundredths (it answers 10000 for any unpaid day); `unpaid_day_x100_at` already exists.
4. `payroll/src/corrections.rs` `side()` and `apply_to_month` (typed days are whole: allow a half), `reports/src/attendance.rs` (Excel:
   print `absent_x100`), `sheet` totals.
5. LAST, in one commit: `tenancy/src/settings.rs` `HALF_DAY_ATTENDANCE_READY = true` (and its test at the `HALF_DAY_NEEDS_S2`
   assertion); `leave/src/half_day.rs` `type_refusal` and `leave/src/types.rs` `validate` stop answering `NEEDS_FULL_PAY` (keep the
   constant for the contract until the web drops it); contract prose of both.
6. Web (claude-web, own PR after the server): the day label in `web/src/modules/time/**` from `AttendanceDay.half_day_leave`; the mock
   flag: `web/src/mocks/settingsHandlers.ts` stops refusing `leave.half_day_enabled` = true with HALF_DAY_NEEDS_S2, and
   `web/src/mocks/leaveHandlers.ts` / `halfDayModel.ts` drop NEEDS_FULL_PAY; `settings.test.tsx` and `halfDay.test.tsx` follow.

**Tests to write** (real PostgreSQL unless said): a sheet confirmed with a paid half + late on the worked half (late deducted); with a
paid half + absent (50 stored, ABSENCE 21 667 of 13 000); with an unpaid half + absent (21 666 + 21 667, the cap from a sheet); two
halves = the whole-day row; an OLD confirmed row (all null) reads and pays as before; the half taken back / added / moved after the
confirmation = one difference worth half a day; a shift changed after the approval as in b928-1 below; the switch accepts true and a type
with `pay_bp` 0 may allow halves; existing sheet, payroll and leave tests green with no expected value edited. Then `cargo test -p
attendance -p leave -p payroll -p tenancy -p reports`, the db crate, the isolation suite, the permission matrix, the contract check.

**Locks to ask claude-orch for**: `backend/migrations/0127_*.sql`, `backend/crates/attendance/src/{report.rs,sheet/**}`,
`backend/crates/payroll/src/{attendance_month,attendance_difference,corrections}.rs`, `backend/crates/leave/src/{payroll,half_day,
types}.rs`, `backend/crates/tenancy/src/settings.rs`, `backend/crates/reports/src/attendance.rs`, `contracts/openapi.yaml`,
`packages/api-client/src/**`; the restore-drill seed if a seeded sheet day gets a half.
**Close with it**: T-0116 b928-1, b928-2, b928-3 are marked "before the half-day switch is turned on": b928-2 and b928-3 are closed by
steps 2 to 4; b928-1 is decided (next paragraph) and must be built before step 5.

**b928-1, decided by claude-orch 2026-12-28: the shift changed after the half-day leave was approved.** Replaces part A's rule "unfit
window = the whole day stays leave" for the live read AND the sheet (`half_leave::day_leave`, `window_of`, and its tests
`a_window_that_no_longer_fits_the_schedule_leaves_the_day_unjudged`, `a_day_that_cannot_be_cut_in_halves_stays_a_leave_day`):
- The day still has a shift: cut the half again from the CURRENT plan (`half_leave::hours_of(plan, date, part)`) and judge the other
  half against it. The requested half is stored (`leave_requests.day_part`, 0112), so nothing is guessed; the stored window
  (`part_start_minute`, `part_end_minute`) stays as it was and is what shows that the plan changed.
- The day has no shift any more: judge nothing and deduct nothing for that day.
- Both cases: the day is an exception for HR, "the shift changed after the half-day leave was approved", in the daily report and in the
  sheet's issue list. The leave balance is not changed automatically.
- Days in a payroll run that is approved or paid stay as they are.
- Tests: moved, longer and night shift after the approval; one period changed to two; shift removed; the exception in both places and
  gone when the old shift returns; an approved and a paid run unchanged.

- The new plan has work but no halves (hours-only pattern, more than two periods, `compute::NoHalves`): as "no shift": judge nothing,
  deduct nothing, show the exception.
- An UNPAID half keeps its own deduction (50 hundredths) when the shift was removed or cannot be cut; only the other half is left
  unjudged. HR sees the exception and can cancel the leave. This is the whole-day rule of today, read in the code 2026-12-28: a whole
  unpaid day is deducted by calendar day whatever the shift (`leave::payroll::unpaid_days_x100` reads no plan;
  `compute::compute_day` answers OnLeave before NotScheduled; `attendance_difference::Taken::of` counts that status). Add one test
  that puts a whole unpaid day and an unpaid half on a day whose shift was removed, live and from a sheet: 100 and 50, nothing else.

**Also before step 5** (review of #928 by claude-qa, records PR #930): **q928-1** the payslip PDF prints "Days paid 30 of 30" beside a
deduction for half an unpaid day (`days_paid` rounds the unpaid days down): print 29.5. **q928-2** a payslip correction takes the days
of ABSENCE and UNPAID_LEAVE only as whole days: accept halves.

## Evidence S2 part A (claude-backend, 2026-12-28, local on the Mac, own target folder, PostgreSQL 17 on a throwaway server)
Last merge `5c5503537` (main `f792d168e` with #917 and #920; `punch_reminders.rs` keeps both sides, no new logic), local on the Mac:
- fmt and clippy (attendance, leave, payroll, files, today, reports, eos) clean; attendance 347 passed (`punch_reminders_db` 10 / 10), leave 138,
  payroll + files 510 (2 ignored), eos 122, permission matrix 9 / 9; 0 failed; contract check OK.

Before it, code `fd094fe5b` (main `b6f8e3f01` with #877 and #879 merged in), local on the Mac, PostgreSQL 17, one suite after another:
- fmt clean; clippy `--all-targets -D warnings` clean on attendance, leave, payroll, files, today, reports.
- attendance 344 passed; leave 136; payroll + files 504 (2 ignored); today + reports 100 (2 ignored); permission matrix 9 / 9; 0 failed.
- Contract check OK: lint clean, server matches `contracts/openapi.yaml`, client up to date.
- Not run: the isolation suite and the db crate (no table, no migration).

Earlier run, before the day cap and `absent_x100`:
All runs on the branch after the merge of `origin/task/T-0255-s1-server` `8f7e47a9f`, `--locked`, one suite after another.
- `cargo fmt --all --check`: clean.
- `cargo clippy -p attendance -p leave -p payroll -p files -p today -p reports --all-targets --all-features --locked -- -D warnings`: clean.
- `cargo test -p attendance`: 22 binaries, 331 passed, 0 failed. `cargo test -p leave`: 12 binaries, 136 passed, 0 failed.
  `cargo test -p today -p reports`: 100 passed, 0 failed, 2 ignored (as on the base). `cargo test -p payroll -p files --features
  files/test-util`: 28 binaries, 495 passed, 0 failed, 2 ignored (as on the base).
- `cargo test -p api --test permission_matrix`: 9 / 9.
- `npm --prefix contracts/tools run generate` then `run check`: "Contract check OK: lint clean, server matches contracts/openapi.yaml, client up to date."
- No existing test had an expected value edited. Edits to existing tests: one literal line `half: None` in eight attendance test files,
  `leave_half: &[]` / `days_x100: None` / `quantity_x100: None` in struct literals, an extra `&[]` argument of `end_moment`.
- New tests. Day computation, table-driven (`attendance/src/half_leave.rs`, 18): one period, split day, night shift, flexible start,
  unpaid break share, overtime, short absence beside a half, two halves, holiday, rest day, open pattern, three periods, unfit window,
  forgotten check-out, punch windows, absence of the worked half = 50. Readers: `now.rs` (1), `punch_reminders.rs` (5),
  `short_absence.rs` (1), `today/src/person.rs` (1), `tests/punch_reminders_db.rs`
  `a_half_day_leave_is_reminded_for_the_half_he_works_only`. Money with worked figures in the comments (`payroll/src/calc.rs`, 11):
  half = exactly half the daily wage, paid half = nothing, two halves = one day to the halala, 1.5 / 2.5 days one rounding, absent
  half, day basis, first / last month, no other line moves, warnings, an old stored line; `payslips.rs`
  `facts_stored_before_half_days_keep_reading`; `work_days.rs`, `inputs.rs`, `payslip_pdf.rs` (1 each). Real PostgreSQL:
  `leave/tests/half_day_db.rs` `the_calendar_port_gives_attendance_the_half_and_its_hours` (through the real request and approval);
  `payroll/tests/half_day_pay_db.rs` `a_pay_run_reads_half_day_leaves`: one live run with a paid half, an unpaid half, two halves, a
  whole unpaid day, a paid half + absence, an unpaid half + absence, late on the worked half, then the shift of the day changed after
  the approval and the run calculated again.
- Acceptance criteria covered by part A: "a first half on 08:00-16:00 covers 08:00-12:00 and a punch at 12:00 is not late"
  (`half_day_pay_db.rs`: status PRESENT, late 0, worked 240 minutes; S1 covers the 08:00-12:00 and the 0.5 day); "unpaid half day
  deducts exactly half the daily wage (money test)" (`an_unpaid_half_day_costs_exactly_half_the_daily_wage` and the pay run: 21 667 of
  1 300 000); "switch off = no change; existing tests green without change".
- NOT verified: the confirmed sheet with a half day (part B); CI on the pushed head; `tests/isolation` and the db crate were not run (no
  table, no migration, no query on a new table); nothing on a screen (no web work in part A); the two gapless migration tests of db stay
  red until the open migrations merge.
- Screenshots / logs: none (no screen).

## Log
- 2026-12-24 claude-research (for claude-orch): card created from the capture read of 2026-12-24 (proposed card N-07). Nothing built or run.
- 2026-12-27 claude-backend: claimed; S1 server built on `task/T-0253-s1`, PR #865, migration 0112 (stripped sha256 `f2420cb8...5011`,
  claude-db sign-off pending). Contract first, client regenerated. Dependencies checked: T-0254 S2 merged (#723); T-0248 S2 merged
  (#628 and later); T-0237 is active (slice 2 holds migration 0111) and is needed by S2 of this card, not by S1. No earlier PR for
  T-0253. No lawyer answer needed for S1.
- 2026-12-27 claude-backend: CI of PR #865 on head `f2a46991` (run 52148131695): rust (fmt + clippy), contract (drift), node,
  isolation, restore-drill, e2e, build and rust-test shard 3 pass; all half-day tests pass (5 unit, 6 DB, the law tests in
  hundredths). The only reds are the two gapless tests (`db::migrations::versions_are_a_gapless_sequence_from_one` in shard 1,
  `db::migrate_bin::migrate_runs_up_from_an_empty_database_and_is_idempotent` in shard 2): expected until 0111 merges. Three fixes
  on the way: `SETTINGS` array length 75 -> 76; one year-end test literal still in days; the constraint test left a transaction
  open before `drop_database` (the shard hung until cancelled).
- 2026-12-27 claude-backend: review follow-ups of #865 (orch decision). q865-1: the settings API refuses
  `leave.half_day_enabled` = true with 400 `changes[i].value` HALF_DAY_NEEDS_S2 while
  `tenancy::settings::HALF_DAY_ATTENDANCE_READY` is false (S2 sets it to true with the attendance read); off and reset stay
  allowed; unit test in tenancy + the DB test of the switches (which now writes the row itself to test the request rules).
  q865-2: submit checks the type again through `leave::half_day::type_refusal` (switch, no tiers, no event, paid in full ->
  `day_part` NOT_ALLOWED_FOR_TYPE / NEEDS_FULL_PAY); unit test. Contract prose + client regenerated. Migration 0112 unchanged.
- 2026-12-27 claude-web: S3 screens started on `task/T-0253-s3-web` (from `task/T-0253-s1`); WIP pushed before the move to another
  computer, CI not yet seen. State and next steps: `reports/daily/2026-12-27_2150_claude-web_T-0253-s3-web.md`.
- 2026-12-28 claude-web: S3 made green locally on `task/T-0253-s3-web` after merging main (with #865): lint, typecheck, tests
  (web 3242) and build pass; entry 93.8 kB, start-up 450.2 kB. Two test set-ups fixed, two missing tests added (settings refusal
  HALF_DAY_NEEDS_S2 in ar + en, leave report 1.5 days). Lock list extended with the three S3 files. PR #880 marked ready; card
  stays in active/ (S2 open). Report: `reports/daily/2026-12-28_0030_claude-web_T-0253-s3-web.md`.
- 2026-12-28 claude-backend: S2 part A built on `task/T-0253-s2-server` (stacked on #877; no migration, `sheet/**` not touched).
  Attendance and payroll read a half-day leave live; readers table, money figures, the storage of the new figures and the plan of part
  B are in "S2 part A as built" and "S2 part B". The switch stays refused and NEEDS_FULL_PAY stays until part B. Dependencies checked:
  #877 open (merged into the branch at `8f7e47a9f`), #902 in main, #879 open and not touched, T-0237 merged. No lawyer answer needed:
  the daily wage and its rounding are the existing ones. Card stays in active/ (part B and S3 open). Report:
  `reports/daily/2026-12-28_claude-backend_T-0253-s2-part-a.md`.
- 2026-12-28 claude-backend: after #928, decisions of claude-orch built on the branch (local, not pushed until #877 lands and the
  review is in): the day cap (an unpaid half + the absent other half never cost more than the day; the halala comes off ABSENCE),
  `AttendanceTotals.absent_x100` (additive), three T-0116 rows (b928-1..3, "before the half-day switch is turned on"), and the part B
  handoff above (migration 0127). Part B is not started.
  Checks of these commits: fmt clean; clippy clean on attendance, payroll, files; payroll tests stopped for disk space after 25 of
  28 binaries (496 passed, 0 failed, the cap tests and `half_day_pay_db` among them). STILL TO RUN after #877 lands: `cargo test -p
  payroll -p files --features files/test-util` in full, `cargo test -p attendance`, `-p leave`, `-p today -p reports`, the permission
  matrix, `npm --prefix contracts/tools run check`, clippy on leave / today / reports.
- 2026-12-28 claude-backend: #877 and #879 are in main and merged into the branch (only import lines of `short_absence.rs` conflicted in code); full
  local tests green (Evidence S2 part A); claude-qa approved #928; pushed once. Part B: from 2 January 2027, 08:00 Riyadh.
