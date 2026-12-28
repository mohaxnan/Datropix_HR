# T-0254 — Leave request rules and holidays

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Leave (reference parity, capture 2026-12-24) |
| Deliverable | Request date window, day count from the employee's own schedule, probation rules per type, holidays as scoped ranges |
| Role | claude-backend → claude-web (claude-db for each migration) |
| Owner | claude-backend (S1 server) |
| Status | ACTIVE (S1 server + screen in PR; S2 server in PR; S4 server in PR #736) |
| Priority | P1 (S5 is P2) |
| Size | M (5 slices) |
| Depends on | T-0248 S2 (shares `backend/crates/leave/**`, take turns); S2 needs the published roster (attendance); S3 needs T-0211 (probation end); S4 scope by area needs T-0249 S2 |
| Reviewer | claude-qa (each slice) · claude-db signs each migration |
| Branch | task/T-0254-<slice> |
| Created / Started / Done | 2026-12-24 / 2026-12-26 / — |

evidence: private repo, indexed in its README.md

## Goal
The rules around a leave request become company settings: how far back and ahead a request may be dated, how its days are
counted, what is allowed in probation, and which holidays apply to whom. S3 takes over T-0248 S6 rows 4 and 11
("extends probation"); do not build it twice.

## Slices (each slice = one PR; server first, then screen)

### S1 — request date window
- Company setting, with an optional value per leave type: maximum days in the past and maximum days in the future for the
  start date. The minimum notice per type (exists) stays. HR on behalf may pass the window with a right and a reason.

### S2 — working-day count from the employee's own schedule
- For types counted in working days: the count uses the employee's own roster / work pattern for those dates, not only the
  company weekend. No roster for a date = the company weekend rule.
- The count and the days it was based on are stored on the request (a snapshot), so a later roster change does not change
  an approved request silently; a change after approval goes through T-0153.

### S3 — leave and probation
- Per leave type: "allowed during probation" (yes / no), "maximum days during probation", "extends the probation end".
- When "extends" is on, an approved leave moves the probation end date by its days, within the legal limit; the move is
  shown on the file and audited; cancelling the leave moves it back. Read by the probation decision of T-0211.
- Added 2026-12-25: the probation length and how its days are counted come from the employee's probation policy
  (T-0249 S6) once that exists; until then from the contract dates as today.

### S4 — holidays as ranges with scope
- A holiday is a date range with name ar / en and description; it can be edited, not only added and deleted.
- Scope: whole company, or chosen work locations / areas / departments. Option "extends probation".
- Seeded defaults for the Saudi official holidays of the year (dates confirmed by HR before they apply; Hijri shown).
- Leave day counts and attendance read the holidays that apply to that employee.

### S5 — team calendar (P2)
- An "overlap" tab (who is off at the same time in my team), counters per day, and a saved view per reader.
- Built 2026-12-28 (claude-web, web only, branch `task/T-0254-s5-web`, on main after #880): the team calendar `/leave/calendar` has two
  tabs, "Month" and "Overlap". Month: two counter rows under the grid, people off per day, approved and waiting apart. Overlap: the
  days of the shown month on which two or more people are off in the same half of the day, joined into spans, each with the people,
  their leave type (a private type stays "Leave" as the server sends it), their own dates, the half, and approved / waiting.
  The tab is kept per membership in this browser (`localStorage`), not on the server.
- OPEN after this slice (each needs a server change, so it was left out):
  - o-S5-1 "my team" for a manager: `GET /v1/leave/requests` without `employee_id` answers the whole company to a company-wide
    `leave.request.read` and ONLY the caller's own requests to everybody else (`leave::requests::list`). A manager with a team reach
    therefore sees his own leave only, and no overlap. Needed: the list (or a calendar operation) answers the caller's reach.
  - o-S5-2 a complete month: the calendar reads the newest 200 approved and 200 pending requests by start date, not the requests of a
    month. When the server says there is more, the counters read "N+" and both tabs say the list is not complete. Needed: a filter by
    date range on the list, or a calendar operation per month.
  - o-S5-3 a view kept across browsers and devices: no server store exists for a reader's view of this screen (the saved views of the
    employee list are `/v1/people/employee-views`, bound to that list's filters, columns and sort). Needed: a per-reader preference store.
  - o-S5-4 the weekend in the grid is still the web's Friday + Saturday default, and the counters follow a request's first to last date
    like the marks of the grid do, not its `counted_dates`: a leave over a weekend counts the person as off on the weekend too.
- S5 server, built 2026-12-28 (claude-backend, branch `task/T-0254-s5-server`): `GET /v1/leave/calendar?from=&to=` (`listLeaveCalendar`,
  `leave::team_calendar`). The PENDING and APPROVED requests that touch the range (at most 62 days, first and last day included) of every
  employee the reader's `leave.request.read` covers, and his own; earliest start first, paged like every list (`limit` 1–200, `cursor`,
  `page.has_more`). Each entry: `request_id`, `employee` (`EmployeeRef`: id, code, full name ar / en), `leave_type_code`,
  `leave_type_name_ar` / `_en`, `start_date`, `end_date`, `counted_dates` (when stored), `half_day` (part and clock times), `days_x100`,
  `status`. No note, event date, paper, pay or balance. A private type reads `private` / "إجازة" / "Leave" by the rule of the list.
  This answers o-S5-1 and o-S5-2 on the server, and gives the screen the `counted_dates` it needs for the counters of o-S5-4.
  OPEN, the web follow-up: `TeamCalendarPage` still reads `GET /v1/leave/requests`; switching it to this read (page until `has_more` is
  false, drop the "N+" state, mock handler, names from the entry) is not done here. o-S5-3 and the weekend of o-S5-4 stay open.
- S5 web 2, built 2026-12-28 (claude-web, branch `task/T-0254-s5-web2`, stacked on the S5 server PR #901): the team calendar reads
  `GET /v1/leave/calendar` for the month shown, every page (200 a page, at most 10 pages). State of the open points after it:
  - o-S5-1 CLOSED on the screen: the rows, counters and overlaps are of everyone the reader's `leave.request.read` covers and his own;
    the names of the people and of the types come from the entry (no directory or type list is read). The screen says whose leave is
    shown in one sentence that fits every reader.
  - o-S5-2 CLOSED but for the bound: the month is read to its last page. Left: a month with more than 2,000 leaves in the reader's reach
    (10 pages) or a page after the first that does not load is shown as a part, said as "not complete" (banner, "N+" counters,
    "Load again" for a failed page), never as the month.
  - o-S5-4 counters CLOSED: counters and overlaps follow `counted_dates` (first to last date for a request without them); a day inside a
    leave that the leave does not count shows as an outline with a dash, named in the legend. Left of o-S5-4: the GREY of a weekend
    day in the grid is still the web's Friday + Saturday default, the same for every row (the calendar entry does not say a person's
    rest days as such; `counted_dates` only says which days of a leave count).
  - o-S5-3 stays OPEN (no server store for a reader's view).

## Scope
- In: the five slices; audit entry for every setting change.
- Out (do NOT do here): balances and carry (T-0252); half days (T-0253); change of an approved leave and return
  confirmation (T-0153); leave types and audience (T-0248); settings that differ per legal entity.

## Files / areas locked
- `backend/migrations/` (new migration per slice that needs one; number reserved by claude-orch)
- `backend/crates/leave/**`, the leave routes under `backend/bins/api/src/routes/`
- `backend/crates/people/**` (S3: probation end port only), `backend/crates/attendance/**` (S2, S4: read only)
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/leave/**`, `web/src/modules/settings/**` (links), mocks and i18n files
- S1 (claude-backend, 2026-12-26): `backend/migrations/0087_leave_request_date_window.sql` + `backend/migrations/AREA.md` (its row);
  `backend/crates/tenancy/src/settings.rs` (two `leave.*` keys); `backend/crates/access/src/catalog.rs` +
  `packages/i18n/locales/*/roles.json` (permission `leave.request.outside_window`); one-line struct-literal additions
  (`outside_window_reason: None`, `request_max_*: None`) in the tests of `discipline`, `payroll`, `reports`, `today` and
  `backend/bins/api/tests/permission_matrix.rs`. Add-on (orch, issue 2026-12-26_T-0256-s2_board-location-filter):
  `backend/crates/attendance/src/sheet/board.rs`, `backend/crates/attendance/tests/board_db.rs`, the board query in
  `backend/bins/api/src/routes/time.rs`.
- S2 (claude-backend, 2026-12-26, branch task/T-0254-s2): `backend/migrations/0091_leave_request_counted_dates.sql` (number
  reserved by claude-orch; 0090 = T-0264 S1, PR #720) + `backend/migrations/AREA.md` (its row); `backend/crates/leave/**`
  (new `src/counting.rs`, `law::working_dates`, requests, demo, README, new `tests/schedule_count_db.rs`);
  `backend/crates/attendance/**` read only (public `book::load_book`, `book::unit_chains`, `ShiftBook::resolve`; no
  attendance file changed); `contracts/openapi.yaml` (`LeaveRequest.counted_dates`) + `packages/api-client/src/schema.d.ts`
  (regenerated). No leave route changed (the request shape gains one optional field).
- S4 (claude-backend, 2026-12-26, branch task/T-0254-s4, PR #736): `backend/migrations/0093_leave_holiday_ranges.sql` (number
  reserved by claude-orch; 0092 = T-0173 S1, PR #727) + `backend/migrations/AREA.md` (its row); `backend/crates/leave/**` (holidays,
  new `recount`, counting, calendar, law defaults, lib seed, tiers / payroll readers, README, new `tests/holiday_ranges_db.rs`,
  `tests/leave_db.rs`); the holiday parts of attendance: `src/lib.rs` (port `holidays_of` + `HolidayDates`), `src/report.rs`,
  `src/now.rs`, `src/short_absence.rs`, `src/overtime_request.rs`, `src/sheet/reconcile.rs` (`holiday_changed` takes a range),
  `tests/sheet_confirm_db.rs` (its one call), README; NOT `roster.rs` / `roster_check.rs` (PR #730). Beyond the brief's list,
  needed by the readers: `backend/crates/people/src/places.rs` (new, read only) + `src/lib.rs` (one `pub mod`) + README;
  `backend/crates/payroll/src/attendance_month.rs` (one reader line); `backend/crates/settingshub/src/lib.rs` (the holidays step
  counts a CONFIRMED one); `backend/bins/api/src/routes/leave.rs` + `routes.rs` (PUT route); `backend/bins/api/tests/permission_matrix.rs`
  (PUT row + `HolidayInput::one_day`); `contracts/openapi.yaml`, `packages/api-client/src/schema.d.ts` (regenerated).
- S5 server (claude-backend, 2026-12-28, branch task/T-0254-s5-server from origin/main 56a761e5): `backend/crates/leave/src/team_calendar.rs`
  (new), `src/requests.rs` (two `pub(crate)` helpers: `touching`, `earliest_start`; `decode_cursor` made `pub(crate)`; the list itself
  unchanged), `src/lib.rs` (one `pub mod` + doc), `README.md`, `tests/team_calendar_db.rs` (new); `backend/bins/api/src/routes/leave.rs` +
  `routes.rs` (one GET route); `backend/bins/api/tests/permission_matrix.rs` (one row); `contracts/openapi.yaml` (path
  `/v1/leave/calendar`, schemas `LeaveCalendarEntry`, `LeaveCalendarPage`) + `packages/api-client/src/schema.d.ts` (regenerated).
  No migration, no permission, no web, mock or i18n file.

- S4 screen (claude-web, 2026-12-26, branch task/T-0254-s4-web from main 536e5af8): `web/src/modules/leave/**` (new `holidaysModel.ts`,
  `HolidaysPanel.tsx`, `HolidayPlaces.tsx`, `HolidayEditResult.tsx`, `useHolidayDates.ts`, tests; `LeaveAdminPage`, `TeamCalendarPage`,
  `leaveApi`, `leaveTypes`, holiday part of `leaveModel` moved out), `web/src/mocks/leaveHandlers.ts`, `packages/i18n/locales/*/{leave,approvals}.json`;
  beyond the card's web list: `web/src/modules/approvals/standIn.ts` (one refusal line: 409 `request_id` INSUFFICIENT_BALANCE).

- S5 screen (claude-web, 2026-12-28, branch task/T-0254-s5-web from #880's head 02bdb770, then origin/main 56a761e5 merged in after #880 landed):
  `web/src/modules/leave/TeamCalendarPage.tsx`, new `teamCalendarModel.ts`, `TeamCalendarOverlap.tsx`, `teamCalendarModel.test.ts`,
  `teamCalendar.test.tsx`; `packages/i18n/locales/*/leave.json` (new keys `calendar.tab.*`, `calendar.count.*`, `calendar.overlap.*`
  only, at the end of `calendar`); `web/AREA.md` (one row). No backend, contract, client, mock or migration file. Added by the orch brief of 2026-12-28: rows q880-1 and
  u880-3 of `tasks/backlog/T-0116_hardening-backlog.md` (the day cell of the same grid), marked DONE there.

- S5 web 2 (claude-web, 2026-12-28, branch `task/T-0254-s5-web2` from the S5 server head 73cfa8c0): `web/src/modules/leave/TeamCalendarPage.tsx`,
  `TeamCalendarOverlap.tsx`, `teamCalendarModel.ts`, new `useLeaveCalendar.ts`, `leaveApi.ts` (`calendar`), `leaveTypes.ts` (one type),
  tests `teamCalendar.test.tsx`, `teamCalendarModel.test.ts`, new `teamCalendarRead.test.ts`, `leaveModel.test.ts` (the rows test);
  `web/src/mocks/leaveHandlers.ts` (the calendar handler, `calendarReach`, `withoutCountedDates`); `packages/i18n/locales/*/leave.json`
  (`calendar.*` only); `web/AREA.md` (one row); rows u887-1 and u887-2 of `tasks/backlog/T-0116_hardening-backlog.md`, marked DONE there
  (orch brief). No backend, contract, client or migration file.

## Acceptance criteria
- [ ] S1: a start date outside the window is refused for the employee with the allowed range in the message; HR with the right and a reason passes, audited.
- [ ] S2: an employee on a Sunday–Thursday roster and one on a six-day roster get different counts for the same dates; a roster change after approval does not alter the stored count.
- [ ] S3: a type not allowed in probation is refused for a probationer; the day limit holds; an approved "extends" leave moves the probation end and a cancel moves it back; never past the legal maximum.
- [ ] S4: a holiday for one location shortens the count only for employees there; editing a range re-counts PENDING requests only and lists the approved ones it touches.
- [ ] S5: the overlap tab shows only people within the reader's reach; private leave types still read as "Leave" (T-0247).
- [ ] Existing leave tests green without change at default settings; RLS and isolation test for any new table.
- [ ] Contract first, client regenerated, ar / en in step, Hijri and Gregorian shown on holidays, mocks answer like the server.

## Evidence (filled by owner before moving to review/)
- Test command + result: S1 (PR #700) CI run 51871962618 on 33d3b8bd: every test in the rust job log passed, incl.
  leave_db `the_company_window_holds_for_the_employee_and_is_shown_per_type`, `hr_passes_the_window_only_with_the_right_and_a_reason_audited`,
  `a_type_window_replaces_the_company_window`; `window::tests::*` (3); tenancy `leave_request_window_defaults_and_choices`;
  attendance board_db `the_location_filter_keeps_the_people_of_that_place`. ci-gate was NOT green on that run: the rust job
  was cancelled at its 40-minute limit while building the api smoke step, and restore-drill failed on Docker
  `toomanyrequests`. A new run follows this commit; its result is reported on the PR, not here.
- S1 screen (PR #708, claude-web): CI run 51881867934 on 0fc0e50b: node vitest 2727 passed / 1 failed (an existing exact
  `toCreateInput` body test without the two new null fields; fixed in the next commit), incl. `leave/requestWindow.test.tsx`
  (11 tests: window rules, employee refusal with dates, HR reason flow, server-asked reason, TOO_LONG, denial in Arabic,
  type form); isolation, e2e, contract green. Final run after the fix: on the PR.
- S2 (PR #723, head a136d440 code + docs): PR run 51902506420: contract, isolation, node, e2e green; rust red ONLY on
  db `versions_are_a_gapless_sequence_from_one` (0091 ahead of 0090 = PR #720, open), and cargo stopped at the db crate,
  so the leave tests did not run there. Verification run 51904881728 (workflow_dispatch on a temporary branch = this PR
  merged with #720 head 2bbc162e, branch deleted after): every test before `people` passed, incl. leave
  `law::tests::working_dates_follow_the_schedule_and_fall_back_to_the_weekend`, `schedule_count_db` (4/4:
  `a_sunday_to_thursday_roster_and_a_six_day_roster_count_the_same_dates_differently`,
  `a_date_without_a_roster_follows_the_company_weekend`, `a_roster_change_after_approval_keeps_the_stored_count`,
  `the_database_refuses_counted_dates_that_disagree_with_the_request`), all other leave suites and the api test binaries;
  it stopped at #720's own `people::prehire_db::cancel_ends_access_and_finishing_makes_an_ordinary_member` (not this
  PR). Crates after `people` (payroll, reports, tenancy, today, ...) are not yet verified: they run once #720 merges.
- S4 (PR #736, head 5e5b3a53): PR run 51926253854: contract, isolation, node, e2e, restore-drill green; rust red ONLY on
  db `versions_are_a_gapless_sequence_from_one` (0093 ahead of 0092 = PR #727, open). Verification run 51926258703
  (workflow_dispatch on temporary branch verify/T-0254-s4 = this PR merged with #727 head ed13daee, deleted after):
  conclusion success, rust and ci-gate green, incl. `holiday_ranges_db` (4 tests), `holidays::tests::*`, `law::tests::*`,
  leave_db `the_attendance_calendar_sees_holidays_and_approved_leave_only`, api `every_default_role_against_every_endpoint`.
- S4 screen (claude-web): no local run (no node_modules, 7.8 GB RAM rule): tests `leave/holidaysModel.test.ts` (6) and
  `leave/holidays.test.tsx` (5: proposed range + Hijri + confirm with the full body q736-7; name-only edit keeps range and
  places q736-7; recounted / approved lists; chosen departments + form refusals in English; reader without manage sees no
  action) and the updated `leave.test.tsx` run in CI on the PR; results on the PR.
- S5 screen (claude-web, 2026-12-28, branch task/T-0254-s5-web with origin/main 56a761e5 merged in): local run on the Mac from the
  worktree root after `npm ci`: `npm run lint --workspaces --if-present` exit 0; `npm run typecheck --workspaces --if-present` exit 0;
  `npm test --workspaces --if-present` exit 0 (web 215 files / 3299 tests, date-utils 44, design-tokens 25, i18n 32);
  `npm run build --workspaces --if-present` exit 0 (largest chunk 488.4 kB of 500, entry 93.8 kB of 101, start-up 450.2 kB of 495;
  the lazy `TeamCalendarPage` chunk 15.2 kB). New: `leave/teamCalendarModel.test.ts` + `leave/teamCalendar.test.tsx`, 57 tests together
  (overlap edges, halves, month boundaries, approved / waiting, cut list and failed pending list, private type in ar and en, arrow keys in
  both directions, 403, the kept tab per membership, unreadable stored data, q880-1 in both orders, u880-3 in ar and en). The run
  before it (same code but for the last fix) had 2 failures under a machine load above 150: `loans/loanPapers.test.tsx` (not in this
  change; alone: 4 passed) and `leave/leave.test.tsx` "shows who is off this month" (in this change, a real fault: the page title was
  mounted again when the data arrived; fixed, see the Log). CI result: on the PR. Not looked at in a browser: no screenshots.
- S5 server (claude-backend, 2026-12-28, branch task/T-0254-s5-server with origin/main 4fdd2a86 merged in), local run on the Mac, real
  PostgreSQL 17 (throwaway, port 55437), all exit 0: `cargo fmt --all --check`; `cargo clippy -p leave -p api --all-targets --all-features
  --locked -- -D warnings`; `cargo test -p leave --locked` (135 passed, 0 failed: 59 unit + 10 DB suites, incl. the new
  `team_calendar_db` 7/7: `a_reader_sees_the_leave_of_the_people_he_reaches_and_his_own`, `another_company_never_appears`,
  `a_private_type_is_masked_as_the_list_masks_it`, `the_range_takes_what_touches_it_and_only_open_or_approved_leave`,
  `halves_and_counted_dates_are_sent`, `the_range_is_bounded_and_the_pages_are_complete`, `an_ended_employee_stays_as_in_the_list`);
  `cargo test -p api --locked --test permission_matrix` (9 passed, incl. `every_default_role_against_every_endpoint` with the new row
  and `the_matrix_lists_every_documented_operation`); `npm --prefix contracts/tools run check` ("lint clean, server matches
  contracts/openapi.yaml, client up to date"). NOT run locally: the other crates and api test binaries, `cargo clippy --workspace`, the
  force-warn check, the isolation suite, node, e2e. CI result: on the PR.
- S5 web 2 (claude-web, 2026-12-28, branch task/T-0254-s5-web2 = S5 server head 73cfa8c0 + this change; origin/main was already in it),
  local run on the Mac from the worktree root after `npm ci`, limits of `BUILD-LIMITS.env`, all exit 0: `npm run lint --workspaces
  --if-present`; `npm run typecheck --workspaces --if-present`; `npm test -w @datropix/web -- --maxWorkers=2` (216 files / 3384 tests
  passed, none failed, 346 s); i18n 32, date-utils 44, design-tokens 25; `npm run build --workspaces --if-present` (largest chunk 488.4 kB
  of 500, entry 93.7 kB of 101, start-up 450.1 kB of 495). Tests of this change: `leave/teamCalendar.test.tsx` (40: a manager sees his
  team and himself and not another team, ar + en; an employee sees only himself, ar + en; two pages read; a failed second page said and
  read again, ar + en; the bound; a month left while loading; counted dates over a weekend, ar + en, and the fall-back; overlap only on
  days that count for both; private type, ar + en; halves; the kept tab; 403; a failed month keeps the month buttons),
  `leave/teamCalendarRead.test.ts` (19: the mock's reach, masking, entry shape, range and page refusals, paging; `readLeaveCalendar`),
  `leave/teamCalendarModel.test.ts` (+5 counted-date cases), `leave/leaveModel.test.ts` (the rows test). No cargo. NOT verified: not
  looked at in a browser (no screenshots); not run against the real server of #901; CI result: on the PR.
- Screenshots / logs:

## Log
- 2026-12-28 claude-web: S5 web 2, branch task/T-0254-s5-web2, stacked on the S5 server PR #901. The team calendar reads
  `GET /v1/leave/calendar` for the month shown (see S5 above). Decisions: d-S5w-1 the bound is 10 pages of 200 (2,000 leaves a month in
  one reader's reach); d-S5w-2 a failed later page keeps what was read, says "not complete" and offers "Load again", which reads the
  month from its first page; d-S5w-3 the "N+" / "at least N" marks stay, but ONLY in those two states (the pages come earliest start
  first, so a part is a lower bound); d-S5w-4 the month's answer is stored with its month and the state derived from it, so every
  change of month shows loading and nothing of the month left behind; the tabs stay during that loading once a month was read;
  d-S5w-5 a day inside a leave that the leave does not count: an outline in the colour of its status with a dash, no fill, own words
  for a screen reader, own legend entry; d-S5w-6 u887-1 is SAID in the note, not counted twice, so the two rows still add up to
  everybody counted; d-S5w-7 a first page that fails for another reason than "denied" keeps the month buttons; d-S5w-8 the mock's team
  is the direct reports of the signed-in employee (`manager_id`), the only team the mock knows: the server decides by scope, which
  may reach further. Asked of nobody on the server: nothing was missing for this slice. Open: o-S5-3, the weekend grey of o-S5-4.
- 2026-12-28 claude-backend: S5 server, branch task/T-0254-s5-server from origin/main 56a761e5 (then 4fdd2a86 merged in). New read
  `GET /v1/leave/calendar` (see S5 above). Reach: not a second scope logic: the employees with a leave in the range are read once, their
  `access::Subject`s together (`people::directory::subjects_of`, three statements for all), and kept when `Grants::covers` says so, which
  is the decision `require_on_employee` makes for one employee; a company-wide grant reads no subject; a grant on the holder himself
  only reads nobody else. Masking: the rows go through `requests::hide_private` (the list's own function) before the type names are
  read by type version, and a masked row has the nil version by then. Decisions: d-S5s-1 paged with the standard `page`, not one
  unbounded answer and not a cut list; d-S5s-2 the reader's own leave is always there, as in the list without `employee_id` (a manager
  is not in his own team, so the list by his own employee id refuses him: the one place the two differ, tested); d-S5s-3 the range
  check comes before the permission check (400 before 403), like the cursor check of the list; d-S5s-4 an ended employee stays, as in
  the list: neither reads the employment status; d-S5s-5 `days_x100`, the dates and the half of a masked leave are sent, as the list
  sends them (a length can hint at a type; the list has the same); d-S5s-6 both range queries add `start_date >= from - 365 days` (a
  request spans at most 366 days, CHECK of 0017), so the existing index `leave_requests_status (tenant_id, status, start_date)` bounds
  them: no new index asked for. Open: q-S5s-1 `PrivateLeave::sees` still checks the circle once per employee WITH a private leave on
  the page (the list does the same); q-S5s-2 the web follow-up above.
- 2026-12-28 claude-web: S5 screen, branch task/T-0254-s5-web (from #880's head, origin/main merged after #880 landed). Web only, built
  from what `GET /v1/leave/requests` already sends. Decisions: d-S5-1 a half against a whole day overlaps (in that half); a first and a
  second half do not, judged by the half's name, not by clock times of different shifts; d-S5-2 the counters count people, once a day,
  approved before waiting (a person with an approved and a waiting half is "approved"), so the two rows add up to everybody counted;
  d-S5-3 counters and overlaps follow a request's first to last date like the grid's marks (not `counted_dates`); d-S5-4 the kept view is
  the tab only, per membership, in this browser's `localStorage` (the employee list's saved views are a server store of that list alone);
  the month is not kept (a returning reader gets today's month) and the screen has no other filter; d-S5-5 when a page is cut or the
  pending list fails, counters read "N+" ("at least N") and both tabs say the list is not complete; the first page is still the only one
  read; d-S5-6 days in a row with the same overlapping leaves are one span, cut at the month. Also q880-1 and u880-3 (T-0116) in the grid.
  Fault found by an existing test and fixed: the title must keep its place in the tree in every state of the page. Open: o-S5-1..4 above.
- 2026-12-26 claude-backend: S4 server, branch task/T-0254-s4 from origin/main 7fcbc6dd, PR #736. Holidays are ranges
  (`holiday_date` = first day kept under its name so every old writer, reader and fixture still works; `end_date` <= 60 days) with
  description, status PROPOSED / CONFIRMED and scope COMPANY / CHOSEN (work locations, areas, org units with their sub-units; uuid
  arrays checked on write, no FK, a deleted place matches nobody); `extends_probation` stored only. `PUT /v1/leave/holidays/{id}` →
  `HolidayEdit`. Seeds PROPOSED (2025–2027, one range per holiday). Readers: leave count (employee's place) and attendance
  `AbsenceCalendar::holidays_of` (judged days, live board, short absences, overtime requests, payroll's sheet); `holidays()` = the
  company's (roster, demo, discipline / custody deadlines, sick tiers). A change recounts PENDING working-day requests on the old and
  new days (days, counted_dates, one-rate pay share; audited `leave.request.recount`; 0 days = left and told) and lists APPROVED ones.
  Decisions: d-S4-1 the field `holiday_date` keeps its name (the first day) and every new input field is optional and non-null in the
  contract, so the current screen and mocks compile unchanged; d-S4-2 old rows are NOT merged into multi-day ranges (expand / contract:
  the release before reads `holiday_date` only); d-S4-3 create and delete recount PENDING too but keep their answers (201 Holiday / 204),
  only the edit returns the lists; d-S4-4 Hijri is not computed on the server (no Umm al-Qura converter in the backend, T-0012): the
  screen shows it with the web helper. Open: q-S4-1 the approvals request facts keep the `days` of submit after a recount (approvals
  owns them; a condition on `days` reads the old figure); q-S4-2 CLOSED after #730 merged: roster view, export, my schedule and the
  publish conflict check read `holidays_of` (a holiday of chosen places shows only for their people); q-S4-3 legal deadlines (discipline, custody), sick tiers and the paid share of a sick day read the company's
  holidays only; q-S4-4 an employee's place is read as it is today, not as it was on the holiday's dates.
- 2026-12-26 claude-backend: S4 follow-up on PR #736 after #727 and #730 merged: main merged (AREA.md 0092 + 0093 rows kept,
  notebook both blocks); roster reads `holidays_of` (q-S4-2 closed); q736-1: the last APPROVE of a leave request re-checks the
  balance (`leave::approval_check`, 409 `request_id` INSUFFICIENT_BALANCE), DB test in `holiday_ranges_db`.
- 2026-12-26 claude-backend: S2 server, branch task/T-0254-s2 from origin/main b1872eb3. Working-day types count the
  employee's own published work days through `attendance::book` (temporary › standing › org unit › company default
  pattern; drafts never); a date no schedule covers follows `work.weekend_days`; holidays never count. Submit stores the
  counted dates (`leave_requests.counted_dates`, migration 0091, CHECK: as many as `days`, inside the span, no NULL);
  `LeaveRequest.counted_dates` (optional, left out for older rows). The preview `GET /v1/leave/day-count` counts with
  the same employee's schedule. The yearly limit (R10) reads stored dates of a request that crosses 31 December.
  Decision (d-S2-1): a PENDING request is NOT counted again on a roster change: the snapshot is what the approver and the
  balance check saw; a recount of PENDING requests belongs to the S4 mechanism (holiday edits re-count PENDING) and can
  be extended to roster publishes then. Not changed: the sick pay tiers of a working-day type still use the company
  weekend (no statutory tiered type counts working days today).
- 2026-12-26 claude-web: S1 screen, PR #708 (branch task/T-0254-s1-web from 4e600111): settings rows for the two keys (no
  limit / days, d700-3 sentence), type form window fields (kept across versions), request form dates from `requestable_types`
  (HR: type + company settings when readable; q700-1 note), HR reason (`outside_window_reason`, REQUIRED / TOO_LONG), role
  editor note (d700-3), board work location select. Locks used beyond the card list, from the orch brief:
  `web/src/modules/roles/**` (note), `web/src/modules/time/sheet/**` (board add-on).
- 2026-12-26 claude-backend: claimed S1 (server). Branch task/T-0254-s1 from origin/main 1503b7bc. Settings
  `leave.request_max_past_days` / `leave.request_max_future_days` (-1 = no limit, default; 0–3650), per type version
  `request_max_past_days` / `request_max_future_days` (NULL = company, -1 = none), permission `leave.request.outside_window`
  (HR admin + HR officer by default) + `outside_window_reason` (audited), `GET /v1/leave/me` earliest/latest start per type.
  No edit endpoint exists for a request: the window applies on create; a change of an approved leave (T-0153) must call
  `leave::window` too. Board add-on: `work_location_id` filter.
- 2026-12-24 claude-research (for claude-orch): card created from the capture read of 2026-12-24 (proposed card N-08). Nothing built or run.
- 2026-12-25 claude-research (for claude-orch): S3 reads the probation policy of T-0249 S6 (deep read of 2026-12-25). Docs only; nothing built or run.
- 2026-12-26 claude-web: S4 screen. Holidays tab = ranges (Hijri + Gregorian, days), scope (company / chosen work locations, areas,
  departments by name), status (proposed / confirmed; proposed note), description, extends probation. `leave.type.manage` adds, edits,
  confirms, deletes; every PUT sends the whole holiday (q736-7). An edit / confirmation shows `HolidayEdit` (recounted, pending with no
  day, approved). Team calendar reads ranges (confirmed only; only whole-company ones grey a day; chosen ones listed "some places only").
  Approval refusal 409 INSUFFICIENT_BALANCE has its sentence. Mock answers like the server (validation, 409 DUPLICATE, PUT, recount).
