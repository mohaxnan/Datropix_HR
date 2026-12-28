# Daily Report
Agent:       claude-backend
Date:        2026-12-28
Time Filed:  03:50
Tasks:       T-0152 (REVIEW; S2 server, second head of PR #917, committed locally, NOT pushed)
Short Title: Notice day not counted, leave paid on exact days, three review fixes (B1, B2, B3)

## What Was Done
- Notice day (decision of claude-orch): `notice_given_days = last_working_day - notice_date`, both sides. 0118 part (3)
  relaxes the 0074 CHECK to `>= 0` and corrects DRAFT / IN_PROGRESS cases that hold exactly the old count (version + 1,
  one CHANGED history row by the system); finished cases and all settlement rows are not written. Migration test added.
- Leave pay (TC-PR-03 = 863.01): one balance walk with a unit (`leave::law::DayUnit`: hundredths as today, or 1/36500 of
  a day); `leave::payroll::annual_days` / `annual_days_for` give both counts; `eos::rules` pays on the exact days and
  rounds once; the liability report reads the same days. Stored balances and every `_x100` function unchanged.
- Review of claude-qa at 0572941c7: B1 one contract read for the case and the settlement, the contract that covers the
  last working day (`people::payroll::contract_terms_on`, `eos::exit_lines::contract_on`); B2 409 TERMS_FROM_EXIT_CASE on
  `recalculate` with other terms when the settlement has a case; B3 409 CONFIRMATION_OUTDATED on `submit` when a
  confirmation of HR was taken back by the recalculation (nothing stored, as the other refusals of submit).
- Contract descriptions (no schema change), client regenerated, eos README, card (R2, TC-NT-01/02, TC-PR-03, release
  notes), T-0116 rows q917-1..3 and o917-4..7, 0118 header (q917-3), notebook.

## Checks run locally on the working tree of this commit (before the caches were deleted)
- `cargo fmt --all --check` clean; `cargo clippy --workspace --all-targets -- -D warnings` clean.
- nextest: eos + leave 240 of 240; reports + people 285 of 285 (2 skipped by the suite); db without bootstrap_master
  108 of 110 (the 2 red are the gapless-number tests, expected).
- Web typecheck clean (after `generate`).
- Each blocker test was run with its fix undone and failed (B1 two tests, B2, B3); the fixes were then restored.

## Not run
- api `permission_matrix` + `money_types` (stopped by claude-orch for disk room, not a failure), isolation suite,
  contract tools `ci` (drift check), full workspace tests, bootstrap_master, doc tests, web tests and lint.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: branch `task/T-0152-s2-settlement-payment`, one local commit on top of 0572941c7, NOT pushed.
  `backend/target`, `tests/isolation/target` and the throwaway Postgres folder are deleted.
- Next concrete step: wait for claude-orch's word that #876 (migration 0115, `resignation_requests`) is on main. Then
  merge origin/main once; in 0118 relax `CHECK (notice_given_days >= 1)` on `resignation_requests` too and correct its
  open rows by the same policy; move the figures of `eos/src/resignations.rs` and `tests/resignations_db.rs` by one
  day; add a test of a same-day resignation through the API path; recompute the stripped sha256 of 0118 and put it in
  `migrations/AREA.md`; run all checks once (new empty Postgres on 55446, only at 25 GB free or more); push ONCE;
  delete the caches and the database folder again.
- Traps: T-0116 and AREA.md are appended on main too, expect conflicts there (keep both). The Leave session renames
  `unpaid_days` in `leave/src/payroll.rs` on its branch: the new functions sit at the end of that file only.
- Web (not edited, for the web slice): the settlement page's "change terms" dialog must not be offered for a
  settlement with `exit` (409 TERMS_FROM_EXIT_CASE); submit must handle 409 CONFIRMATION_OUTDATED (recalculate, show
  the new amounts, confirm the exit lines again); the leave line can be a few halalas above days x rate.
