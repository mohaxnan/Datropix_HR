# Daily report - claude-backend - T-0255 S1 server (WIP, stopped for the machine move)

Goal in one line: a work pattern gets a flexible start and a check-out window start, and a punch outside every
window is kept, flagged, listed for HR and used for a day only after HR accepts it (card T-0255 slice 1, server).

## State
- Branch `task/T-0255-s1-server` (worktree `.claude/worktrees/be-t0255-s1`), draft PR (number in the PR list: search `T-0255`).
- NOTHING was compiled or tested: cargo is forbidden locally, and no CI result was read. Only `rustfmt --edition 2024` ran
  (the files parse). Expect compile errors on the first CI run.
- Earlier work on T-0255: none (`gh pr list --state all --search T-0255` shows only the card PRs #629 / #630).

## Done (in the branch)
- Migration `backend/migrations/0117_time_flexible_start_and_punch_acceptances.sql` (0117 given by claude-orch; 0112-0115
  taken, 0116 kept for T-0244 S6). Stripped sha256 `502b53441a04a2af69a45028686e7e8ea3a35da526af1b176d59f3a790e9ceaf`.
  `time_shifts` + `flexible_start_minutes` (0-360, default 0) + `check_out_opens_before` (0-720, NULL = no limit), CHECK
  FIXED only; new tenant table `time_punch_acceptances` (punch_id unique, work_date, accepted_by_membership_id; RLS + FORCE,
  policy `tenant_isolation`; SELECT / DELETE / column INSERT to app_user + app_worker; FK to the punch ON DELETE CASCADE).
- `attendance/src/compute.rs`: `Tolerance.flexible_start_minutes` / `check_out_opens_before`, `DayPlan::flexible_minutes`
  (one period only), `moved_minutes`, `gaps`, `window_place` + `WindowPlace`, `DayFacts.accepted`; late counted from the
  latest start, the end (early leave, UNTIL_END, overtime AFTER_END, day window) moves with the check-in; unit tests with
  the card's cases (07:00-09:00, 8 hours).
- `attendance/src/patterns.rs`: both fields on `WorkPattern`, `WorkPatternInput`, `PatternSettings`, insert / freeze /
  overwrite / read, validation (`OUT_OF_RANGE`, `ONE_PERIOD_ONLY`, `OPEN_PATTERN`), audit, unit test. Every
  `WorkPatternInput` literal in tests (attendance, payroll) has the two fields.
- `attendance/src/outside.rs` (new, `pub mod outside` in lib.rs): `AcceptedPunches` (read + `day`), list / accept /
  unaccept services (`time.attendance.read` / `time.punch.manage`), audit `time.punch.accept_outside` /
  `time.punch.unaccept_outside`, `fact_changed` for confirmed months, unit tests.
- `report.rs` and `now.rs` read the day's punches through `AcceptedPunches::day`.

## HANDOFF - next steps, in order
1. Routes: add `backend/bins/api/src/routes/time_outside.rs` (model: `time_overtime.rs`): `GET /v1/time/outside-punches`
   (query employee_id?, from, to, state?, limit, cursor -> `OutsidePunchPage`), `POST` and `DELETE
   /v1/time/outside-punches/{punch_id}/acceptance` (body `OutsidePunchAcceptInput`, 201 `OutsidePunch` / 204). Register in
   `routes.rs` (`pub mod time_outside;` + `.routes(routes!(...))` after `time::import_punches`).
2. Contract first rule: write the three paths, the schemas `OutsidePunch`, `OutsidePunchPage`, `OutsidePunchReason`,
   `OutsidePunchState`, `OutsidePunchAcceptInput` and the two new `WorkPattern` / `WorkPatternInput` properties in
   `contracts/openapi.yaml` (output fields not required, input fields not nullable), then
   `npm --prefix contracts/tools run generate` ONLY (never `check`).
3. Registrations for the new table: `tests/isolation/src/registry.rs` (TenantTable + FkProbes
   `time_punch_acceptances_punch_fk` -> `FkTarget::TimePunch`, `time_punch_acceptances_accepted_by_fk` ->
   `FkTarget::Membership`), `backend/crates/db/tests/common/mod.rs` (TENANT_TABLES entry + seed statement, model:
   `time_punch_positions`), `infra/monitoring/restore-drill/synthetic-seed-tenant.sql`, `backend/migrations/AREA.md` row
   (sha above, Guards, Rollback: drop the table, then the CHECK and the two columns).
4. Tests still to write: `backend/crates/attendance/tests/outside_punches_db.rs` on `sheet_world` (a 02:30 punch after the
   3rd of STAFF is listed OUTSIDE_DAY, accepted for the 3rd closes that day's missing check-out, taking it back opens it
   again; scope, other company, ALREADY_ACCEPTED, INSIDE_WINDOW, NOT_A_DAY_OF_THE_PUNCH; a pattern with both limits via a
   raw UPDATE for BETWEEN_WINDOWS); permission matrix rows in `backend/bins/api/tests/permission_matrix.rs` (list = HR;
   accept / unaccept either a fixture punch or a const list like `PUNCH_POSITION_KEPT`).
5. `backend/crates/attendance/README.md` section, then push, watch CI (gapless red from 0112-0116 is expected), fix compile
   errors, fill the card Evidence, un-draft the PR.

## Decisions taken (for the reviewer)
- Flexible start = minutes after the period start (earliest start = period start); only days with ONE period move.
- Leaving before the moved end is reported as `early_leave_minutes` (with the early-leave grace), not `short_minutes`.
- The late grace applies after the latest start.
- "Outside window" is never stored: it is read from the schedule; only the acceptance is a row.
- No new permission: accept uses `time.punch.manage`.

## Traps
- `SELECT ... FOR UPDATE` on `time_punches` is not possible (no UPDATE grant): the unique key + ON CONFLICT guards a double accept.
- `fixed()` in compute tests has `needs_assignment: false`: overtime lands in `overtime_minutes`.

## Not verified
Everything above: no compile, no test, no CI read.
