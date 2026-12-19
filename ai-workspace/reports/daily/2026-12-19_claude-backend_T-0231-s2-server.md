# 2026-12-19 — claude-backend — T-0231 slice 2, server (move an added difference) + carried salaries in open-payments

## Done
- Migration `0065_time_difference_move.sql`: only `time_sheet_differences_check` replaced. ADDED → ADDED (another open sheet of a later month, same
  legal entity, reason unchanged) or ADDED → SETTLED_OUTSIDE (reason); every other column, also later ones, unchanged (`to_jsonb(NEW) - moving`).
  SQL hash (`tr -d '\r' < FILE | grep -vE '^[[:space:]]*(--|$)' | sha256sum`) = `cbf21afd52e1d6de40132c337c4001356a3d37942e6e7cd9494a882f00fccd7f`.
  No branch on origin claims 0065 (checked `git log --remotes -- backend/migrations/0065*`).
- `attendance::sheet::move_difference` + `POST /v1/time/sheet-differences/{difference_id}/move` (`SheetDifferenceMoveInput`): one transaction under the
  legal-entity lock; own record 403, out of reach 404; NOT_ADDED, STALE_VERSION (`expected_month`), IN_RUN, ALREADY_PAID, MONTH_NOT_OPEN,
  RECOVERY_OFF, NOT_ON_SHEET, PAYROLL_BUSY; audited `time.sheet_difference.move` without the reason. `open_months` filled for ADDED too.
- Port `PayrollLocks::difference_holder`, implemented in `payroll/src/time_locks.rs`.
- `GET /v1/payroll/open-payments`: CARRIED rows (`status` CARRIED, `with_month`), sum `carried`, never in `due` (orch decision 2026-12-19).
- Contract + regenerated `packages/api-client`; permission matrix row (SHEET_ONCE); READMEs; migrations AREA.md row; card updated.
- Tests: `sheet_pay_db.rs` (3 new: move and paid once; settled outside + amounts unchanged; trigger refuses everything else), `carry_db.rs`
  (carried salary in open-payments), unit tests in `differences.rs` and `time_locks.rs`.

## Proof
- PR #560, ci-gate GREEN @ `ec7f9034438d36df7acf51fc115e14d2b89c509e` (first run red: `sqlx::query` needs `&'static str` in the trigger test; fixed once).
- rustfmt on all changed files; one local `cargo check -p payroll --tests` (libs clean; it stopped on an untouched test because of my extra feature flag).

## Open / not done
- claude-db sign-off of 0065 (hash above).
- Known gap: a run created and calculated within the milliseconds of a move is not held (never twice, never none; only the month name). Backlog.

## HANDOFF
- claude-orch: PR (see final reply) needs claude-db sign-off of 0065 and a claude-qa review. Do not merge before the sign-off.
- claude-web: slice 2 table "For the web, slice 2" in the card (m1–m3, c1).
