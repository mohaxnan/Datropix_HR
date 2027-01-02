# T-0255 — Work pattern options: flexible start, check-out window, automatic overtime

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Attendance (reference parity, capture 2026-12-24) |
| Deliverable | A work pattern can be flexible, has a full punch window, and can accept overtime by rule |
| Role | claude-backend → claude-web (claude-db for the migration) |
| Owner | claude-backend (S1 server) |
| Status | ACTIVE |
| Priority | P1 |
| Size | M (3 slices) |
| Depends on | T-0149 (attendance month confirmed), T-0207 (overtime as a request), T-0237 (attendance policies; shares `backend/crates/attendance/**`, take turns) |
| Reviewer | claude-qa (each slice) · claude-db signs the migration |
| Branch | task/T-0255-<slice> |
| Created / Started / Done | 2026-12-24 / 2026-12-27 / — |

evidence: private repo, indexed in its README.md

## Goal
A work pattern today has fixed times, three window fields, and punches outside the windows are dropped; overtime is only
offered to HR. After this card a pattern can have a flexible start with make-up time, a check-out window start, keeps and
flags outside punches, and can accept overtime automatically within a cap the company sets.

## Slices (each slice = one PR; server first, then screen)

### S1 — flexible start, check-out window, outside punches kept
- Pattern option "flexible start": earliest and latest start; the required hours stay the same, so a later start moves
  the expected end (make-up time). Late is counted only after the latest start; short hours are counted at the day's end.
- Pattern field "check-out accepted from" (beside the existing window fields).
- A punch outside every window is kept in the punch book with a flag "outside window" and shown to HR on the day; it is
  not used for the day's result until HR accepts it. Nothing is dropped.

### S2 — automatic overtime options per pattern
- Where overtime counts: only after the shift, or also for extra time inside a flexible shift.
- How it is measured: after the required hours are worked, or after the scheduled end time.
- "Accept without review up to N minutes per day": within the cap the overtime is accepted by rule (recorded as accepted
  by the rule, audited, visible on the month sheet); above the cap it goes to the overtime request path of T-0207.
- The legal overtime rate and basis of T-0229 are unchanged.

### S3 — weekly pattern depth (added 2026-12-25)
- A weekday of a weekly pattern can hold several shifts (split day); each is computed on its own and the day adds them.
- A work location per weekday (for example three days at the office, two at a branch): the fence and the reporting
  method of that day's location apply.
- Repeat rule (every week, or every N weeks) with an effective date; the pattern shows its number of off days.
  A change with a past effective date recalculates open days only.

### Follow-ups of S1 (not built)
- **f255-1** (claude-backend, then claude-web): a work-pattern setting for a flexible day that says from which end early leave is
  measured: the moved end (default, as built) or the plain end of the pattern. Do not start before claude-orch confirms the
  need. Open patterns stay hours-only; that is where short hours apply.

## Scope
- In: the three slices; pattern editor fields; day and month sheet show the flags.
- Out (do NOT do here): time off in lieu (T-0237 slice 2); the daily issues board (T-0256); roster tools (T-0262);
  devices (T-0266); punch reminders (T-0265).

## Files / areas locked
- `backend/migrations/` (one new migration; number reserved by claude-orch)
- `backend/crates/attendance/**`, the attendance routes under `backend/bins/api/src/routes/`
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/time/**`, mocks and i18n files
- S1 server registrations of the new table (outside the list above, part of the slice): `tests/isolation/src/registry.rs`,
  `backend/crates/db/tests/common/mod.rs`, `infra/monitoring/restore-drill/synthetic-seed-tenant.sql`, `backend/migrations/AREA.md`,
  `backend/bins/api/tests/permission_matrix.rs`; payroll: the two new fields in one test literal (`crates/payroll/tests/sheet_pay_db.rs`), no source.

## Acceptance criteria
- [ ] Existing patterns behave exactly as before (existing attendance tests green without change).
- [ ] S1: flexible 07:00–09:00, 8 hours: in at 08:30 and out at 16:30 = no late, no short time; out at 16:00 = 30 minutes early leave (the end moves with the check-in; the pattern's early-leave grace applies); in at 09:10 = 10 minutes late.
- [ ] S1: a punch outside the windows is stored, flagged, listed for HR, and changes the day only after HR accepts it.
- [ ] S2: with a 60-minute cap, 45 extra minutes are accepted by rule and reach the month sheet; 90 minutes open a request for the whole amount; both are audited.
- [ ] S2: "after hours worked" and "after end time" give different results on a late-start day, as specified.
- [ ] S3: a weekday with two shifts gives late and short time per shift and one day total; a punch at the wrong location of that weekday is flagged; a two-week repeat gives the right shift on each date; closed days are not recalculated.
- [ ] Contract first, client regenerated, ar / en in step, mocks answer like the server; RLS on any new table.

## Evidence (filled by owner before moving to review/)
- S1 server (PR #877, branch `task/T-0255-s1-server`, migration 0117 stripped sha256 `502b53441a04a2af69a45028686e7e8ea3a35da526af1b176d59f3a790e9ceaf`, unchanged). Local runs of 2026-12-28 on the Mac, Postgres 17, debug info off:
  - `cargo test -p attendance --locked`: unit 164 passed / 0 failed; 18 DB test files 110 passed / 0 failed (the new `outside_punches_db.rs` 7 / 7; every older file green without a change of its assertions).
  - `cargo clippy -p attendance --all-targets --all-features --locked -- -D warnings`: clean.
  - `npm --prefix contracts/tools run generate` then `run check`: "Contract check OK: lint clean, server matches contracts/openapi.yaml, client up to date."
  - After the second merge of main (56a761e58), all on the worktree's own target folder: `cargo test -p attendance --locked --no-fail-fast` 164 + 110 passed again.
  - `cargo test -p db --locked --no-fail-fast`: 109 passed, 2 failed = `migrations::tests::versions_are_a_gapless_sequence_from_one` and `migrate_runs_up_from_an_empty_database_and_is_idempotent` (both expected: 0113-0116 are other open PRs). catalog.rs and isolation.rs green with the new table.
  - `cargo test -p api --locked --test permission_matrix`: 9 passed / 0 failed. `cargo test -p payroll --locked --test sheet_pay_db`: 22 passed / 0 failed.
  - Isolation suite (`tests/isolation`, `cargo test --locked --no-fail-fast`): 38 passed / 0 failed (the new table row and both FK probes).
  - clippy (CI flags, per crate): attendance, db, api, tests/isolation clean; payroll clean as `-p payroll -p files` (alone it lacks the `test-util` feature of `files`, as on main). `cargo fmt --all --check` clean (backend, tests/isolation).
  - Left to CI: the other crates' tests and the api tests beside the matrix (routes.rs, http.rs ...), workspace clippy + force-warn check, the restore drill (needs Docker), web checks.
  - **Review fix of 2026-12-28 (claude-qa + claude-db, CHANGES REQUESTED on `3e05a881`), built and run after the merge of main `1e35bb9d3`, all on the worktree's own target folder, debug info off.** Blocking: approved absence minutes no longer move the end of a flexible day (`DayPlan::moved_minutes`; minutes after the latest start do not move it either, they are late already); same cause: the gap between the windows follows an approved absence (`DayPlan::gaps`, `window_place` with the day's absences; the list, accept and the now view read them). q877-1 (a work day's windows win over a day off, `outside::outside_of`), q877-2 (an accepted punch stays listed, `reason` nullable in the contract), d877-1 (a take-back that deletes nothing = 404, no audit). 0117 SQL not touched (same sha).
    - `cargo test -p attendance --locked --no-fail-fast`: unit 169 passed / 0 failed; DB 113 passed / 0 failed (`outside_punches_db.rs` 10 / 10). clippy `-p attendance` clean.
    - New tests: compute `approved_hours_do_not_move_the_end_of_a_flexible_day` (the review's two rows: early leave 0), `overtime_and_until_end_read_the_end_without_the_approved_hours`, `approved_hours_move_the_two_windows_with_them` (240 and 360 worked), `a_night_shift_punch_is_between_its_windows_and_in_the_next_calendar_day`; outside `a_work_days_windows_win_over_a_day_off`; DB `an_approved_absence_moves_the_windows_for_the_day_and_for_the_list` (also the now view), `a_take_back_that_deletes_nothing_is_not_found_and_not_audited` (the zero-rows case for certain: another transaction deletes the row and holds it), `a_night_shift_punch_between_the_windows_is_accepted_for_the_day_of_its_shift` (22:00-06:00, punch 02:00, then a roster rest day), the widened-pattern part of `a_punch_between_the_two_windows_waits_for_hr`.
    - Probe: with the fixes reverted locally the three compute tests on approved hours, the outside unit test and the three DB tests named above fail; with only the now-view fix reverted the absence DB test fails on the check-in. Restored, all green.
    - `npm --prefix contracts/tools run check`: "Contract check OK: lint clean, server matches contracts/openapi.yaml, client up to date."
    - `cargo test -p db --locked --no-fail-fast`: 109 passed, 2 failed = the same two sequence tests (0114-0116 are other open PRs). `cargo test -p api --locked --test permission_matrix`: 9 / 9. `cargo test -p payroll --locked --test sheet_pay_db`: 22 / 22. Isolation suite: 38 passed / 0 failed.
    - clippy (CI flags, per crate): attendance, db, api, tests/isolation clean; payroll clean as `-p payroll -p files`. `cargo fmt --all --check` clean (backend, tests/isolation).
    - **q883-2, flexible days in the punch reminders (after the merge of main `ea303571c` with PR #883; local, pushed as a second push of #877).** `punch_reminders::moments` counts "before late" from the latest start + grace; `punch_reminders::end_moment` moves "before end" / "after end" by `DayPlan::end_moved_by` (the judged day's `moved_minutes`, check-in as `compute_day` reads it, approved absence minutes not owed); the due search holds an end reminder of a flexible day from its earliest moment up to the flexible minutes later and reads accepted punches + approved absences batched only then; "before start" stays at the earliest start; the sent-once key is unchanged (day + reminder). "He is in" is still read from the raw punches of the window (so a check-in the day accepts because of an approved absence counts as in), left as it is.
      - `cargo test -p attendance --locked --no-fail-fast`: unit 180 passed / 0 failed; DB 120 passed / 0 failed (`punch_reminders_db.rs` 7 / 7, `outside_punches_db.rs` 10 / 10). New: unit `a_flexible_day_counts_the_grace_from_the_latest_start`, `the_end_reminders_follow_the_end_he_owes`, `a_day_without_a_flexible_start_keeps_its_end`, `a_flexible_night_shift_ends_later_on_the_next_day`; DB `a_flexible_day_is_reminded_at_the_latest_start_and_at_the_moved_end` (07:00-09:00, 8 hours: in 08:30 = both end reminders around 16:30, nothing at 15:00; "before late" at 09:10; in 07:00 = plain end; approved absence 07:00-08:30 + in 08:30 = plain end), `a_flexible_night_shift_is_reminded_at_its_moved_end_on_the_next_day`. The five older reminder tests are unchanged and green (a pattern without flexible minutes behaves as before).
      - Probe: with `punch_reminders.rs` as on main the two new DB tests fail, the five older pass.
      - `cargo test -p tenancy --locked`: 27 + 10 passed. `cargo test -p worker --locked`: 7 passed. clippy `-p worker -p tenancy -p attendance` (CI flags) clean; `cargo fmt --all --check` clean; contract check OK (no contract change in this part; SETTINGS length 80 as merged).
  - Acceptance S1: flexible 07:00-09:00 / 8 hours = `compute::tests::a_flexible_start_moves_the_end_and_counts_late_after_the_latest_start` and, through the stored pattern, `outside_punches_db::a_flexible_start_is_read_from_the_stored_pattern` (08:30-16:30 nothing; out 16:00 = 30 minutes, reported as `early_leave_minutes`; in 09:10 = 10 late). Outside punch kept / listed / used only after acceptance = `an_outside_punch_is_kept_listed_and_used_only_after_hr_accepts_it`, `a_punch_between_the_two_windows_waits_for_hr`; confirmed month = `accepting_for_a_day_of_a_confirmed_month_is_a_difference`. The screen is the web slice: these boxes stay open until it exists.
  - **Before the push of the review fix + q883-2 (2026-12-28), own target, per crate.** On the merge of main `dcbb858a4` (0114 in, TENANT_TABLES 150): `cargo test -p db --locked --no-fail-fast` 109 passed, 2 failed = the two sequence tests (0115, 0116 still open); isolation suite 38 passed / 0 failed; clippy `-p attendance -p db` clean. Main moved again (`1100c578e`: approvals, leave, payroll, people, api, contract; no attendance, db or migration file), merged, then on that merge: `cargo test -p attendance --locked --no-fail-fast` 180 unit + 125 DB passed / 0 failed; `cargo test -p payroll --locked --test sheet_pay_db` 24 / 24; `cargo test -p api --locked --test permission_matrix` 9 / 9; clippy `-p attendance -p db` clean; fmt clean; contract check OK. Main moved a third time (`af7c90e9f`: `TENANT_TABLES` and `SETTINGS` became slices, db test files and tenancy settings only), merged, then: `cargo test -p db --locked --no-fail-fast` 109 passed, 2 failed (the same two); `cargo test -p tenancy --locked` 27 + 10; clippy `-p db -p tenancy -p attendance` clean. 0117 SQL unchanged (same sha).
- S1 screen of the outside punches (branch `task/T-0255-outside-punches`, claude-web, 2027-01-02): a third view on `/time/punches`, offered with `time.punch.manage` and `time.attendance.read`: filter by employee (or everybody) and up to 31 days, waiting / accepted / all, the reason of each punch, accept for one of `accept_for` with both days as they count now, take back. An overtaken decision (ALREADY_ACCEPTED, INSIDE_WINDOW, NOT_A_DAY_OF_THE_PUNCH, 404) is said and the list is read again. The day of the month calendar says that punches wait and links to them. Tests: `web/src/modules/time/outsidePunches.test.tsx` (11). Server unchanged.
- Screenshots / logs:

## Log
- 2026-12-24 claude-research (for claude-orch): card created from the capture read of 2026-12-24 (proposed card N-10). Nothing built or run.
- 2026-12-25 claude-research (for claude-orch): S3 (several shifts on a weekday, location per weekday, repeat rule) added from the deep read of 2026-12-25. Docs only; nothing built or run.
- 2026-12-27 claude-backend: claimed; S1 server started (migration 0117, stripped sha256 `502b53441a04a2af69a45028686e7e8ea3a35da526af1b176d59f3a790e9ceaf`). Stopped early for the move to another computer: WIP pushed as a draft PR, HANDOFF in the daily report. Not compiled, no CI result yet.
- 2026-12-28 claude-backend: S1 server resumed on the Mac. main merged (0112), compiled, contract + three routes + client, registrations of `time_punch_acceptances`, `outside_punches_db.rs`, matrix rows, README. attendance green (164 + 110), contract check OK; db / api matrix / payroll / isolation not run yet (builds stopped for disk space). Later the same day: main merged again, db / api matrix / payroll sheet_pay_db / isolation run (only the two expected gapless reds), pushed, PR ready for review. Daily report `2026-12-28_claude-backend_T-0255-s1-server.md`.
- 2026-12-28 claude-orch decision: on a flexible day, leaving before the moved end is early leave, not short hours, so pay follows `payroll.early_leave_deduction`. The acceptance line above is corrected to say so; no code change.
- 2026-12-28 claude-backend: review of #877 (CHANGES REQUESTED): fix written for the blocking pay bug (approved absence on a flexible day), the same cause in the window gap, q877-1, q877-2, d877-1; main merged (0113). Committed locally, NOT compiled or tested yet (no build slot): tests pending, not pushed.
- 2026-12-28 claude-backend: review fix built and run (results in Evidence); the now view had the same fault and reads approved absences now; pushed to PR #877 for the second review. q883-2 (reminders on flexible days) follows after #883.
- 2026-12-28 claude-backend: main merged (PR #883, reminders); q883-2 built on top: flexible days in the punch reminders (results in Evidence). Committed locally; pushed when claude-orch says (CI of 1b7e362d running).
- 2026-12-28 claude-backend: main merged twice more (0114 by the coordinator, then `1100c578e`), suites rerun (Evidence), review fix + q883-2 pushed to PR #877.
- 2027-01-02 claude-web: screen of the outside punches built on the server of S1; draft PR. The attendance sheet and the daily board do not name them yet.
- 2027-01-02 claude-web: review of PR #1179 (approved): q1179-1, -2 and -3 done. Open:
  - **q1179-4** (claude-web): the two days in the accept dialog are the attendance now; in a confirmed month say that they are not the confirmed sheet.
  - **q1179-5** (claude-web): preselect `work_date` only when it is one of `accept_for`; otherwise ask for a choice.
  - **q1179-6** (claude-backend, then claude-web): a take-back names the day or time of the acceptance it means, and is refused when somebody accepted the punch anew.
- 2027-01-02 claude-web: web part on `task/T-0255-shift-group-editors`: the save keeps `flexible_start_minutes` and `check_out_opens_before` (failing test first), both in the editor, length, flexibility and windows in the list. Results in the pull request.
