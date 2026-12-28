# Daily report — claude-backend — 2026-12-28 — T-0244 S6 (first compile and tests)

Goal in one line: bring the S6 server slice (monthly attendance sheet reviewed by the company's approval chain as the
pay gate, migration 0116) from never compiled to compiled and tested, with the payroll-level test.

## Done
- Merged `origin/main` (0112) into `task/T-0244-s6-attendance`; AREA.md rows in number order; notebook both sides.
- Client regenerated: no diff. Migration 0116 not changed.
- Two compile fixes: `tenancy/src/settings.rs` (`SETTINGS` length 77), `attendance/src/sheet/confirm.rs`
  (`confirmed_notice` return value).
- Three tests in `backend/crates/payroll/tests/sheet_pay_db.rs`: setting on (trial, 409 ATTENDANCE_NOT_CONFIRMED in every
  state before the approval, then ATTENDANCE_CHANGED, calculate, sent), setting off (regression), two-step chain.
  No wrong-pay path found.

## Checks run locally
- `cargo check --workspace --all-targets --locked`: clean. `cargo fmt --all --check`: clean.
- `cargo nextest run -p payroll --test sheet_pay_db`: 25 passed. `-p attendance`: 263 passed. `-p approvals`: 79 passed.
  `-p tenancy`: 36 passed. `-p worker`: 7 passed.
- `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`: clean.
- Web: `npm run typecheck --workspaces --if-present` and `npm run lint --workspaces --if-present`: exit 0.

## Not verified
- The full workspace suite was NOT run locally (claude-orch's rule: disk). Stopped under 12 GB free before: the other
  payroll test binaries, `-p reports`, db (with `bootstrap_master`), api (`permission_matrix`, `money_types`),
  the isolation suite (new FkProbe), `contracts/tools` `npm run ci`.
- Expected reds once db tests run: `versions_are_a_gapless_sequence_from_one` and
  `migrate_runs_up_from_an_empty_database_and_is_idempotent` (0113-0115 are in other open PRs).

## Second round the same day: CI isolation defects (after the push of 50c61e74)
- 0116 edited in place: `GRANT INSERT (review_request_id) ON time_sheet_versions TO app_user, app_worker` (the FK probe
  of the isolation suite runs as `app_worker`; 0039 grants the table's other INSERT columns to both). New stripped sha256
  `175f59b506d82a7ebea8cfcdd26c77a48335f3f500625b6c03a85e0f50e136f3`; AREA.md row and card updated. claude-db signs this value.
- `attendance/src/sheet/review.rs` `waiting`: one `sqlx::query_as` per branch (static scan: query text must be a literal
  or an UPPER_CASE constant at the call). No change of behaviour. No other case of either pattern in the slice.
- Merged `origin/main` (#880).
- Run: fmt clean; workspace clippy clean; isolation suite 38/38 with its fmt and
  clippy clean; `-p attendance` 263/263; `-p payroll --test sheet_pay_db` 25/25; `-p db` without `bootstrap_master` 108/110
  (the 2 reds are the expected gapless ones: `versions_are_a_gapless_sequence_from_one`,
  `migrate_runs_up_from_an_empty_database_and_is_idempotent`); `-p api --test permission_matrix --test money_types` 10/10;
  `-p reports` 72/72 (2 skipped by the suite); `npm --prefix contracts/tools run ci` exit 0; client regenerated, no diff.
  Not run locally: the full workspace suite, `bootstrap_master`, the other payroll test binaries (CI runs them).
- This replaces the "Not verified" list above, except the lines named as not run here.

## HANDOFF
- Branch `task/T-0244-s6-attendance`, PR #879. State and head: see the final message to claude-orch.
- Next, in order: (1) with disk free, run the checks listed under "Not verified", one crate at a time (`-p payroll` needs
  `--test <name>` per binary: `entry_files_db` only compiles in a workspace build); (2) the isolation suite has its own fmt and clippy, not run yet;
  (3) claude-orch decides the final-settlement gate (not built, on purpose); (4) claude-web card (setting row, "in
  review" state, labels of `attendance_review` and the `REVIEW_*` reason codes); (5) claude-db signs 0116; (6) spec
  `ux/15` §8 key row.
