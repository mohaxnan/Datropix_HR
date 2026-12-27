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

## HANDOFF - next steps, in order
Builds were stopped by claude-orch for disk space (11 GB free). When they are allowed again, in the worktree, with
`CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0`, one crate at a time, `df -h ~` before each:
1. `cargo test -p db --locked --no-fail-fast` (expected red: the gapless unit test and `migrate_runs_up_from_an_empty_database_and_is_idempotent`;
   everything else must be green: the catalog guard and isolation.rs read the new TENANT_TABLES entry and seed for the first time).
2. `cargo test -p api --locked --test permission_matrix` (the three new rows and the fixture punch have never run).
3. `cargo test -p payroll --locked --test sheet_pay_db`.
4. Isolation suite: `cargo test --manifest-path tests/isolation/Cargo.toml --locked` (new TenantTable insert and two FK probes have never run).
5. Clippy with CI's flags for db, api, payroll and tests/isolation; `cargo fmt --all --check` in backend and tests/isolation.
6. Restore drill `sh infra/monitoring/restore-drill/run.sh` if the machine has what it needs (the new seed statement has never run).
7. Fix what is red, fill the card Evidence, push once (normal push), PR title without WIP + true description, `gh pr ready 877`,
   delete the worktree's `backend/target`.

## Decisions (for the reviewer)
- Leaving before the moved end is `early_leave_minutes`, not `short_minutes` (the card says "30 minutes short").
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
Everything under HANDOFF 1-6; CI; the web screen (another slice).
