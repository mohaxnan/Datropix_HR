# Daily report — claude-backend — 2026-12-27 — T-0244 S7 hardening (PR #842)

## Goal (one line)
Close the T-0116 rows d779-10 and q827-2, q827-4, q827-5, q827-6 and q827-7 on court-order salary holds: a DB rule for `to_month`, an honest GIVE_BACK preview, the `held_amount` contract, a `given_back` flag, more tests and one hold loader.

## Done
- Branch `task/T-0244-s7-hardening` from origin/main a4813b93, PR #842 (not merged).
- **Migration 0108** `backend/migrations/0108_payroll_salary_holds_release_to_month.sql`:
  - Adds CHECK `payroll_salary_holds_release_to_month`.
  - A DO block first counts released rows that have neither `cancel_reference` nor `to_month`, with FORCE RLS lifted for the transaction and restored (0099 pattern). If there are any, it raises 23514 with the count. No row is changed.
  - Idempotent.
  - Stripped sha256 `5ed813f277f676d85fd9bd01eb614e42524ccf9cab205e4e1b50e680803bfc12`.
  - The AREA row has Guards and Rollback.
- Isolation FK probe `payroll_salary_holds_released_by_fk` (`tests/isolation/src/registry.rs`) now sets `to_month`. Otherwise the new CHECK would answer before the FK.
- `holds.rs`:
  - `open_hold(.., lock)` is shared by the release and the preview.
  - `blocked_by` is now `SalaryHoldReleaseBlock {run_id, month, amount, code}`, with code HELD_RUN_SENT first, else TOO_MANY_CORRECTIONS.
- `corrections.rs`: `held_to_give_back` returns `HeldToGiveBack {amount, too_many}`, and `next_seq` is shared with `give_back_held`.
- `exclusions.rs`:
  - `held_amount` is required (nullable) and means "what this run kept".
  - New `given_back` bool: the standing lines of the payslip keep nothing any more.
- `Payslip.held_amount` has the same new description.
- Contract updated by hand, client regenerated (`node src/cli.mjs generate`), and `web/src/mocks/salaryHoldsMock.ts` follows the contract (`code`, `given_back`).
- New tests in holds_db:
  - preview writes no audit row, and STOP keeps a sent-not-locked month;
  - TOO_MANY_CORRECTIONS preview plus the release's 409;
  - `given_back` on the exclusions row;
  - the 0108 refusal.
- In T-0116, the six rows are marked "Fixed in PR #842", and there is a card log entry in T-0244.

## Not verified
- Nothing was compiled or run locally (machine rule): only rustfmt and the client generator. CI on PR #842 is the proof.
- The gapless migration test stays red until 0105–0107 merge.

## CI at shutdown (Owner's orderly stop, code head 6407b9a3)
- Green: contract (the hand-written contract equals the server), rust (fmt and clippy), node (web tests with the new mock), e2e, isolation (the changed FK probe), restore-drill, and the guards.
- Not finished when the watch stopped: rust-test (1/2/3) and build. The gapless test is expected red until 0105-0107 merge. holds_db.rs and the 0108 CHECK are not yet proven by CI.

## CI after resume (run 52074482437, head e2770e32)
- rust-test (3), build and every other check are green.
- rust-test (1) and (2) fail only on the gapless tests, as expected:
  - (1): `db migrations::tests::versions_are_a_gapless_sequence_from_one`, 708/709 passed;
  - (2): `db::migrate_bin migrate_runs_up_from_an_empty_database_and_is_idempotent`, 678/679 passed. It fails on the version list only: the migration itself ran.
- All 12 holds_db tests pass, including the 4 new ones. The 0108 refusal passes.
- Those two stay red until 0107 (#833) merges. Then merge main into #842.

## HANDOFF
- State: PR #842 is open. It needs the claude-db sign-off of 0108 and one reviewer.
- Next:
  1. Done: CI read after resume, and only the gapless reds remain.
  2. After 0105–0107 merge, merge main into #842 and re-check the AREA.md rows for conflicts.
  3. For claude-web: `ReleaseHoldDialog` shows the HELD_RUN_SENT text for any `blocked_by`. It needs a TOO_MANY_CORRECTIONS text (`blocked_by.code`), and `RunExclusions` could show `given_back` next to `held_amount`.
- Files to open first: `backend/crates/payroll/src/holds.rs` (`open_hold`, `release_preview`), `backend/crates/payroll/src/exclusions.rs` (`of_run`), `backend/crates/payroll/tests/holds_db.rs` (the last 4 tests).
- Traps:
  - Under FORCE RLS, a check of existing rows in a migration sees nothing unless FORCE is lifted.
  - A new CHECK on an UPDATE that an isolation FK probe runs changes the probe's error code, because a CHECK fires before the FK. Grep `tests/isolation/src/registry.rs` for the table.
  - The static scan I-SQL-10 refuses `sqlx::query_as(variable)`. To pick SQL by a flag, build the query inside each branch.
- Not done (out of scope): q827-1 (shared base helper for give_back_held and held_to_give_back) and q827-3 (`paid_in` wording).
