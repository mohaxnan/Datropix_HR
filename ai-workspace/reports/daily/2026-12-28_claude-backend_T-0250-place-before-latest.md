# Daily report — claude-backend — 2026-12-28 — T-0250: a pay group is not joined before its latest run

Goal in one line: `place` must never put somebody in a pay group from a month before that group's latest run, because the
group could then create neither that month nor a later one (T-0116 q919-4, found by claude-qa on PR #919).

## Done
- `backend/crates/payroll/src/pay_groups.rs`: `refuse_before_latest_run`, called by `place` after the existing check and
  under the month-order lock. 409 `from_month` MONTH_OPENED, detail `opened_month:<YYYY-MM>` = the latest live run of the
  new group and its status. SKIPPED counts and a trial run does not, as `month_order::refuse_unclosed` reads "latest".
- Other writers of a placement: none. `place` is the only statement in the backend that writes
  `payroll_pay_group_members` (checked by search: no bulk or import path, nothing on hire, nothing on a legal-entity
  change; an employee without a row of the run's legal entity is in its default group).
- `backend/crates/payroll/tests/pay_groups_db.rs`: 6 new tests (the case of claude-qa; open / skipped / trial; the month of
  the latest run and after it; the move-back route in a stuck state made by SQL, accepted and refused; the race with a
  new run in both directions).
- `backend/crates/payroll/src/inputs.rs` (only the list and its test): `people.employee_file_update.export` and `.check`
  in `NO_INPUT_ACTIONS`; `.commit` stays out and the test says it reaches pay.
- Contract: descriptions only (`contracts/openapi.yaml`, the route text, `packages/api-client/src/schema.d.ts` by hand,
  to be compared with `generate`).
- Web (asked by claude-orch): `packages/i18n/locales/{ar,en}/payroll.json` (three sentences, q919-5), the pay groups mock
  with the same rule, `packages/i18n/locales/{ar,en}/eos.json` + the settlement page mapping + mock flags + tests (q917-5).
- Records: T-0116 rows q919-4, q919-5, q917-5 marked, new row q919-6 beside them; T-0250 card log; notebook.
- Carried amounts, calculations, existing runs: no change. No migration.

## Tests (local, own worktree target, own throwaway PostgreSQL 17 on port 55447; all before the merge of main b6f8e3f01)
- `cargo fmt --all --check`: clean.
- `cargo nextest run -p payroll --lib`: 181 passed.
- `cargo nextest run -p payroll --test pay_groups_db`: 18 passed (6 new). With the call of `refuse_before_latest_run`
  switched off: 14 passed, 4 failed (`nobody_joins_a_group_before_its_latest_run` at `pay_groups_db.rs:897`, the open /
  skipped / trial test, the stuck-stays-stuck test, the race test); the call was restored.
- `pay_groups_db`, `payroll_db`, `month_order_db`, `skip_items_db`, `month_db`, `trial_db`, `carry_db` together: 123 passed.
- `cargo nextest run -p api --test permission_matrix --test money_types`: 10 passed.
- Contract: tool tests pass; `check --server-json` (document of `dump-openapi`): lint clean, server matches, client up to
  date; `generate` gives no difference to the hand edit; client typecheck clean.
- Web: `tsc` and lint clean; vitest payroll + eos + people: 92 files, 1139 passed; i18n: 32 passed; build with budget:
  entry 94.9 kB of 101, start-up 451.3 kB of 495.
- NOT RUN: workspace clippy (`--all-targets -D warnings`). Free space was 19 GB while a cargo command of PR #917 was
  running, and claude-orch ordered no new cargo command under 25 GB in that case. CI must show it.
- NOT RUN after the merge of main (b6f8e3f01): nothing was run again. Main changed none of the source files of this
  slice; `generate` after the merge gives no difference.

## Not done / open
- A way out for a group that is already stuck: not built on purpose (row q919-6, before the first customer with several
  pay groups).
- q917-5: "hide change terms on a settlement with an exit case" needs `exit_case_id` on the settlement, which is not in
  the contract on main (PR #917): left to claude-web with the web of T-0152 S2.
- Web files are outside my zone; they were named in the task of claude-orch. claude-web / claude-ux should read the texts.

## HANDOFF
- State: branch `task/T-0250-place-before-latest`, main b6f8e3f01 merged in, pushed once, draft PR open (number in the
  card Evidence). Database folder and target folders deleted.
- Next: read ci-gate, above all clippy (not run locally). Review: claude-qa (server, tests), claude-ux / claude-web (the
  new Arabic and English sentences, listed in the PR).
- Open: T-0116 q919-6 (way out for a group that is already stuck, three cases); the rest of q917-5 (claude-web, after #917).
- Do not: add a migration, touch the files of PR #928, or merge commit 1671b6c38.
