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
- [ ] S1: flexible 07:00–09:00, 8 hours: in at 08:30 and out at 16:30 = no late, no short time; out at 16:00 = 30 minutes short; in at 09:10 = 10 minutes late.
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
  - `cargo test -p db --locked`: lib 6 passed, 1 failed = `migrations::tests::versions_are_a_gapless_sequence_from_one` (expected: 0113-0116 are other open PRs). cargo stopped there, so the db integration tests DID NOT RUN.
  - NOT RUN yet (builds were stopped for disk space by claude-orch): db integration tests (`cargo test -p db --no-fail-fast`), `-p api --test permission_matrix`, `-p payroll --test sheet_pay_db`, the isolation suite (`tests/isolation`), clippy of db / api / payroll / isolation, `cargo fmt --check` was run (clean). Not pushed.
  - Acceptance S1: flexible 07:00-09:00 / 8 hours = `compute::tests::a_flexible_start_moves_the_end_and_counts_late_after_the_latest_start` and, through the stored pattern, `outside_punches_db::a_flexible_start_is_read_from_the_stored_pattern` (08:30-16:30 nothing; out 16:00 = 30 minutes, reported as `early_leave_minutes`; in 09:10 = 10 late). Outside punch kept / listed / used only after acceptance = `an_outside_punch_is_kept_listed_and_used_only_after_hr_accepts_it`, `a_punch_between_the_two_windows_waits_for_hr`; confirmed month = `accepting_for_a_day_of_a_confirmed_month_is_a_difference`. The screen is the web slice: these boxes stay open until it exists.
- Screenshots / logs:

## Log
- 2026-12-24 claude-research (for claude-orch): card created from the capture read of 2026-12-24 (proposed card N-10). Nothing built or run.
- 2026-12-25 claude-research (for claude-orch): S3 (several shifts on a weekday, location per weekday, repeat rule) added from the deep read of 2026-12-25. Docs only; nothing built or run.
- 2026-12-27 claude-backend: claimed; S1 server started (migration 0117, stripped sha256 `502b53441a04a2af69a45028686e7e8ea3a35da526af1b176d59f3a790e9ceaf`). Stopped early for the move to another computer: WIP pushed as a draft PR, HANDOFF in the daily report. Not compiled, no CI result yet.
- 2026-12-28 claude-backend: S1 server resumed on the Mac. main merged (0112), compiled, contract + three routes + client, registrations of `time_punch_acceptances`, `outside_punches_db.rs`, matrix rows, README. attendance green (164 + 110), contract check OK; db / api matrix / payroll / isolation not run yet (builds stopped for disk space); not pushed. Daily report `2026-12-28_claude-backend_T-0255-s1-server.md`.
