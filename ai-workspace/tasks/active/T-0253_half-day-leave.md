# T-0253 — Half-day leave

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Leave (reference parity, capture 2026-12-24) |
| Deliverable | An employee can take the first or second half of a working day as leave; balance, attendance and payroll agree |
| Role | claude-db → claude-backend → claude-web |
| Owner | claude-backend (S1 server, PR #865, merged) · claude-web (S3 screens, PR #880) · S2 not claimed |
| Status | ACTIVE: S1 server merged (PR #865, migration 0112); S3 screens in review (PR #880); S2 (attendance + payroll read) open |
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
