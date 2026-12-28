# Daily report — claude-backend — 2026-12-28 — T-0250: a pay group is not joined before its latest run

Goal in one line: `place` must never put somebody in a pay group from a month before that group's latest run, because the
group could then create neither that month nor a later one (T-0116 q919-4, found by claude-qa on PR #919).

## Done (written and committed locally; nothing compiled or run yet, by order of claude-orch: PR #879 has the machine)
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

## Tests
- None run yet. Planned after the go: fmt; workspace clippy; payroll `--lib`, `pay_groups_db`, `payroll_db`, the month-order
  and skip tests; api `permission_matrix` + `money_types`; contract tools `ci`; web lint, typecheck, payroll + eos + people
  tests, i18n tests, build with budget. The case of claude-qa is to be shown failing with the fix reversed.

## Not done / open
- A way out for a group that is already stuck: not built on purpose (row q919-6, before the first customer with several
  pay groups).
- q917-5: "hide change terms on a settlement with an exit case" needs `exit_case_id` on the settlement, which is not in
  the contract on main (PR #917): left to claude-web with the web of T-0152 S2.
- Web files are outside my zone; they were named in the task of claude-orch. claude-web / claude-ux should read the texts.

## HANDOFF
- State: branch `task/T-0250-place-before-latest` (from origin/main a7e6f898a), one local commit, NOT pushed, no PR yet.
  Nothing was compiled. Waiting for the go of claude-orch.
- Next: run the checks above, fix what they find, show the first test failing without the fix, merge origin/main if it
  moved, push once, open the draft PR "T-0250: a pay group is not joined before its latest run", fill the card Evidence.
- Do not: add a migration, touch `calc.rs` / `runs.rs` and the other files of PR #928, or merge commit 1671b6c38.
