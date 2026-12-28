# Daily report - claude-backend - T-0255 S1 server (PR #877), 2026-12-28

Goal in one line: a work pattern gets a flexible start and a check-out window start, and a punch outside every window is
kept, flagged, listed for HR and used for a day only after HR accepts it (card T-0255 slice 1, server).

## Done today (branch `task/T-0255-s1-server`, local commits, NOT pushed)
- Merged origin/main (0112 in); notebook conflict kept both sides.
- First compile ever: clean. Attendance unit tests 164 / 164.
- Contract first: `GET /v1/time/outside-punches`, `POST` + `DELETE /v1/time/outside-punches/{punch_id}/acceptance`, schemas
  `OutsidePunch`, `OutsidePunchPage`, `OutsidePunchReason`, `OutsidePunchState`, `OutsidePunchAcceptInput`, and
  `check_out_opens_before` / `flexible_start_minutes` on `WorkPattern` (not required) and `WorkPatternInput` (not nullable).
  Client regenerated with `npm --prefix contracts/tools run generate`. `run check`: lint clean, server matches, client fresh.
- Routes `backend/bins/api/src/routes/time_outside.rs`, registered in `routes.rs` after `time::import_punches`.
- Registrations of `time_punch_acceptances`: `tests/isolation/src/registry.rs` (TenantTable + FK probes punch / accepted_by),
  `backend/crates/db/tests/common/mod.rs` (TENANT_TABLES 147 -> 148 + seed), restore-drill seed, `backend/migrations/AREA.md` row.
- Tests: `backend/crates/attendance/tests/outside_punches_db.rs` (7), permission matrix rows (list / accept / take back = HR) with a
  fixture punch at 02:30 of 2026-11-17.
- `backend/crates/attendance/README.md` section; card Evidence + Log + lock list.
- Migration 0117 not changed: stripped sha256 `502b53441a04a2af69a45028686e7e8ea3a35da526af1b176d59f3a790e9ceaf`.

## Results (real)
- `cargo test -p attendance --locked`: 164 unit + 110 DB, 0 failed.
- `cargo clippy -p attendance --all-targets --all-features --locked -- -D warnings`: clean. `cargo fmt --all` applied (backend and tests/isolation).
- Contract check OK.
- `cargo test -p db --locked`: lib 6 passed, 1 failed (`versions_are_a_gapless_sequence_from_one`, expected until 0113-0116 merge); cargo
  stopped there.

## Results after the second merge of main (56a761e58), own target folder, debug info off
- attendance: 164 unit + 110 DB passed. db (`--no-fail-fast`): 109 passed, 2 failed, both expected (gapless unit test,
  `migrate_runs_up_from_an_empty_database_and_is_idempotent`). api `--test permission_matrix`: 9 / 9. payroll `--test sheet_pay_db`: 22 / 22.
  Isolation suite: 38 / 38.
- Confirmed month, taking an acceptance back: exactly ONE VOID difference (the waiting one is closed by `sheet::reconcile`, not deleted,
  because the day pays the same again as when confirmed); asserted by id and day.

- clippy `--all-targets --all-features --locked -- -D warnings`: attendance, db, api, tests/isolation clean; payroll clean when run as
  `-p payroll -p files` (alone, `-p payroll` does not compile two of its tests: `files::Storage::in_memory` needs the `test-util` feature of
  `files`, which only a workspace build switches on; the same on main, not touched here). `cargo fmt --all --check`: clean in backend and tests/isolation.

## Review round (CHANGES REQUESTED on 3e05a881), after the merge of main 1e35bb9d3
- Fixed: approved absence minutes moved the end of a flexible day (deductible early leave); the window gap ignored absences; the now
  view dropped the check-in after an absence; q877-1, q877-2 (`OutsidePunch.reason` nullable), d877-1. 0117 SQL unchanged.
- attendance 169 unit + 113 DB passed; db 109 passed / 2 expected red (sequence tests); matrix 9 / 9; payroll sheet_pay_db 22 / 22;
  isolation 38 / 38; clippy per crate and fmt clean; contract check OK. Probe: the new tests fail on the old code.

## q883-2: flexible days in the punch reminders (after the merge of main ea303571c, PR #883)
- `punch_reminders.rs`: "before late" from the latest start + grace; the two end reminders at the end the person owes
  (`end_moment` over `DayPlan::end_moved_by` = the judged day's own minutes); the due search covers ends moved by up to the
  flexible minutes (night shift too) and sends nothing at the plain end; accepted punches and approved absences are read batched,
  only when such a reminder is near. "Before start" stays at the earliest start. "He is in" stays read from raw punches.
- attendance 180 unit + 120 DB passed; tenancy 27 + 10; probe: the two new DB tests fail on the reminder code of main.

## HANDOFF - next steps, in order
1. The q883-2 commit is LOCAL (not pushed): push it when claude-orch says (a push would cancel the CI run of 1b7e362d), then
   apply the prepared PR description (it names the reminders part).
2. Second review of PR #877 by claude-qa (the SQL of 0117 did not change). CI: the two sequence tests stay red until 0114-0116 merge.
3. Left to CI: the other crates, the api tests beside the matrix, workspace clippy + force-warn, the restore drill (Docker), web.
4. After the merge: the web slice of S1 (pattern editor fields, HR list of outside punches on the day), then S2.
5. Open in T-0116 around the reminders: q883-1 (start shortly after midnight), q883-3 (approved absence does not silence),
   q883-5 (cost per minute; a flexible day adds two batched reads while an end reminder is near).

## Decisions (for the reviewer)
- Leaving before the moved end is `early_leave_minutes`, not `short_minutes` (the card says "30 minutes short"). Payroll does NOT treat the
  two alike: `payroll::attendance_month::deducted_minutes` deducts early leave under `SheetPolicy.early_leave_deduction` and short hours under
  `short_hours_deduction`, two separate company rules; so these minutes follow the early-leave rule.
- Flexible start only on a day with ONE period; earliest start = the period start; the late grace applies after the latest start.
- "Outside window" is never stored; only the acceptance is a row. No new permission: accept = `time.punch.manage`.
- The routes use the module without payroll locks (as `POST /v1/time/punches`): `fact_changed` reads the calendar only.
- The matrix lists with `employee_id` (HR, as `GET /v1/time/punches`); without it every role gets 200 with its own reach.
- A confirmed month: acceptance = difference with cause PUNCH; taking it back leaves nothing waiting.

## Traps
- A legacy shift has `time_shift_periods` rows: change them too in a raw UPDATE.
- `cargo test -p db` stops after the red gapless unit test: `--no-fail-fast`.
- Commits here end with the trailer of the model that wrote them (Fable 5.2), per the session's attribution rule; the brief named another model.

## Not verified
What is left to CI (HANDOFF 2); the web screen (another slice).
