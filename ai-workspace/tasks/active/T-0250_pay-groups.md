# T-0250 — Pay groups: several pay schedules per legal entity

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md` (reference parity, capture 2026-12-24) |
| Deliverable | A legal entity can run payroll for several groups of employees, each with its own cut-off, pay day and monthly run |
| Role | claude-db → claude-backend → claude-web |
| Owner | claude-backend (S1, with the claude-db part) |
| Status | ACTIVE: S1 server merged (#852, migration 0110); S1 web in PR #866 (branch task/T-0250-s1-web) |
| Priority | P1 |
| Size | L (4 slices) |
| Depends on | T-0244 S5 (period order), T-0240 (groups), T-0149 (attendance month), T-0150 (pay month); S3 after T-0236 (approval conditions) |
| Reviewer | claude-qa (each slice) · claude-db signs each migration · Owner sign-off (payroll change, PROTOCOL §7) |
| Branch | task/T-0250-<slice> |
| Created / Started / Done | 2026-12-24 / 2026-12-27 / — |

evidence: private repo, indexed in its README.md

## Goal
Today there is one pay run per legal entity and month (T-0244 names several schedules as out of scope). After this card a
legal entity can have several pay groups: each has its members, a cut-off day for the attendance window, a pay day, and
its own run per month. One default group keeps today's behaviour, so a company that never opens the setting sees no change.

## Slices (each slice = one PR; table first, then server, then screen)

### S1 — pay groups and one run per group and month
- Table "pay groups": legal entity, name ar / en, default flag (exactly one per legal entity), on / off.
- Members: every employee of the entity is in exactly one group; the default group holds everyone not placed elsewhere.
  Membership is dated; a move takes effect from the next open month, never inside a closed one.
- The pay run key becomes (legal entity, pay group, month). Existing runs are attached to the default group by the migration.
- Month order (T-0244 S5) is checked per group. Run list and run page show and filter by group.
- Rights: the existing payroll rights apply; reach can be limited to chosen groups.
- Skipped month per group (added 2026-12-25): the "skipped" state of T-0244 S5 applies to one group's month, with a
  reason; the other groups of the entity are not affected. A run in which every member is left out is marked
  "nobody to pay" and closes without the payment step, so the month order is not blocked.

### S2 — cut-off day and pay day per group
- Per group: "cut-off day" (the attendance window of a pay month runs from the day after last month's cut-off to this
  month's cut-off; default = calendar month) and "pay day" (shown on the run and used for the bank file date).
- The attendance month confirmed by T-0149 is read for the group's window. Days after the cut-off reach the next run.
- Changing the cut-off applies from the next unopened month and is refused while a run of the group is open.

### S3 — approval path by pay group
- The pay-run approval request carries the fact "pay group", so the company can route each group's run to its own chain
  (approval conditions, T-0236). No fixed approver.

### S4 — move employees between pay groups (added 2026-12-25)
- HR chooses one or many employees and a target group. The server checks each employee and answers per employee:
  "moves from month X", or refused with a reason: he is inside a sent or closed run of the month; the two groups'
  attendance windows differ so days would be paid twice or not at all (the answer names the days); he is not in this
  legal entity.
- Preview first, then apply; the employees that pass are moved, the refused ones are listed with their reason. Each
  move is dated and audited.

## Scope
- In: the four slices; migration of existing runs to the default group; audit of group, member and setting changes.
- Out (do NOT do here): calculation settings per group (T-0251); payment batches (T-0261); weekly or bi-weekly pay periods;
  a different currency per group.

## Files / areas locked
- `backend/migrations/` (one new migration per slice; number reserved by claude-orch)
- `backend/crates/payroll/**`, the payroll routes under `backend/bins/api/src/routes/`
- `backend/crates/attendance/**` (S2: reading the month by window only)
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/payroll/**`, its mocks and i18n files
- S1 web (added by claude-web 2026-12-27): `web/src/app/App.tsx`, `web/src/app/routePermissions.ts` (the route), `web/src/modules/settings/settingsSections.ts`, `packages/i18n/locales/*/admin.json` (the settings link), `web/AREA.md`

## Acceptance criteria
- [ ] S1: a company with no extra group runs payroll exactly as before (existing payroll tests green without change).
- [ ] S1: two groups in one entity each open, calculate and close their own run for the same month; an employee is never in two runs of a month.
- [ ] S1: an employee moved between groups mid-month is paid once, by the group that held him when the month opened.
- [ ] S2: with cut-off day 25, an absence on the 27th is in next month's run; the run page shows the window and the pay day.
- [ ] S2: a cut-off change is refused while a run of that group is open.
- [x] S3: the approvers of a pay group are asked for that group's run only (built as a chain bound to the group, not as a condition).
- [ ] S1: one group skips a month with a reason while another group of the same entity runs it; a run with every member left out closes as "nobody to pay" and the next month opens.
- [ ] S4: a bulk move of ten employees with two inside a closed run moves eight and lists the two with the reason; a move between groups with different windows never leaves a day unpaid or paid twice (money test).
- [ ] Money tests with real edge cases (joiner and leaver across the cut-off, February, group move); isolation test for the new tables; RLS on each.
- [ ] Contract first, client regenerated, ar / en in step, mocks answer like the server; every change audited.

## Evidence (filled by owner before moving to review/)
- Test command + result: S1 = CI on PR #852 (no local cargo). New tests: `backend/crates/payroll/tests/pay_groups_db.rs` (6),
  permission matrix (5 cases), isolation registries (2 tables, 4 FK probes). Existing payroll tests unchanged.
- Screenshots / logs: PR #852 checks.
- S1 web = CI on PR #866, node job green at 5419eadb (29 new tests; entry 93.8 kB of 101, start-up 450.2 kB of 495; no local npm / vitest on this machine). New tests: `web/src/modules/payroll/payGroups/payGroupsModel.test.ts`,
  `payGroups.test.tsx` (screen, members, run list and dialogs, nobody to pay); `payrollModel.test.ts` (the `?group=` query).
- Place before the latest run (q919-4, branch task/T-0250-place-before-latest), local on 2026-12-28: fmt clean; payroll
  `--lib` 181 passed; `pay_groups_db` 18 passed (6 new; 4 of them fail with the fix switched off); with `payroll_db`,
  `month_order_db`, `skip_items_db`, `month_db`, `trial_db`, `carry_db` 123 passed; api `permission_matrix` + `money_types`
  10 passed; contract check OK; web lint + typecheck clean, payroll + eos + people 1139 passed, i18n 32 passed, build
  inside the budget. Not run locally: workspace clippy (disk), and nothing again after the merge of main b6f8e3f01.

- **S3 server (claude-backend, 2026-12-30, branch `task/T-0250-s3-group-approvals`, migration 0127).** Approvers and payroll managers of a
  group. Done / next:
  - [x] migration, contract, client, matrix rows, isolation registries, restore-drill seed
  - [x] `pay_group_people_db.rs`: 11 tests green on a local PostgreSQL
  - [x] CI on 78032511: every job that ran is green (rust, rust-test 1-3, isolation, contract, restore-drill, node, e2e). Local, PostgreSQL 17: payroll, approvals, files, reports, people 1005 passed, 0 failed; permission matrix, isolation suite, clippy, contract check passed. No existing test was changed.
  - [ ] claude-db sign-off of 0127; review by claude-qa, and claude-security for the rights of a role
  - [ ] web: the page (cards 1 and 2) and the route gates from `GET /v1/payroll/my-pay-groups`

## Log
- 2026-12-24 claude-research (for claude-orch): card created from the capture read of 2026-12-24 (proposed card N-01). Nothing built or run.
- 2026-12-25 claude-research (for claude-orch): S1 gained the skipped month per group and the "nobody to pay" mark; S4 (move between groups with a reason per employee) added from the deep read of 2026-12-25. Docs only; nothing built or run.
- 2026-12-27 claude-backend: S1 server + migration 0110 (with the claude-db part), draft PR #852. Groups table (one default per legal entity), dated membership, run key (legal entity, pay group, month), existing runs on the default group; month order / skip / trial per group; run list filter and run fields `pay_group_id`, `pay_group`, `nobody_to_pay`; routes `/v1/payroll/pay-groups`. Not built: reach limited to chosen groups (payroll rights are company-wide checks, the access model has no pay-group scope: needs its own card); month check / state still read the default group's run. Web: no fix needed (new fields optional).
- 2026-12-27 claude-backend: review fixes on #852 in one push. B1 (qa #858): a hold's last sent month counts only runs that pay him (his group's run of that month, or one with his payslip), in release, release preview and the next open run; test `a_release_ignores_the_sent_month_of_another_group`. q852-5: turning a group off is refused 409 `active` GROUP_HAS_UNRUN_MONTHS (detail `unrun_month:YYYY-MM` NO_RUN) while a member has a past month in it with no live run; `update` takes the month-order lock first; test `a_group_with_an_unrun_past_month_is_not_turned_off`. s852-2: runs and trial runs take the month-order lock before the INSERT. d852-4: trial wording says pay group (README, trial.rs). 0110 unchanged.
- 2026-12-28 claude-backend: group correctness (T-0116 q852-1, -4, -5, -6 server), branch task/T-0250-group-correctness, stacked on
  #868, no migration. One rule for "the employee's group in the run's month", judged at the run's month: Rust
  `pay_groups::employee_groups_at`, SQL `pay_groups::run_pays!`. q852-1: an untied carried salary goes with, is shown on and is
  sent back by the next open run of the employee's own group only (`carry::going_with`, payments `home_join!`, open payments
  `with_month`). q852-4: a difference's salary month has passed only when the run of the group that held him in that month is
  LOCKED / SKIPPED. q852-5: the unrun-month refusal was already on main (GROUP_HAS_UNRUN_MONTHS); the race is closed: `place`, a
  new run and a new trial run decide `active` under the month-order lock (`refuse_turned_off`). q852-6: month check and state
  carry the optional `unrun_pay_group_months` (contract additive). Tests failed before, pass now: carry_db (1), sheet_pay_db (1 + 1
  guard), pay_groups_db (2; + 1 for the new field). Not done: the web part of q852-6; q852-2, -3, -7, -8, -9; `carry::next_start`
  is still per entity (safe).
- 2026-12-28 claude-backend: nobody joins a group before its latest run (T-0116 q919-4, q919-5; branch
  task/T-0250-place-before-latest, no migration). `pay_groups::place` also refuses a month before the latest live run of
  the new group, whatever the employee's next move is: 409 `from_month` MONTH_OPENED, detail `opened_month:<YYYY-MM>` =
  that latest run and its status (`refuse_before_latest_run`; SKIPPED counts, a trial run does not, as the month order
  reads it; under the month-order lock). `place` is the only writer of `payroll_pay_group_members` (no bulk or import
  path, no row on hire or on a legal-entity change: an employee without a row of the run's legal entity is in its
  default group). Carried amounts, calculations and existing runs: nothing changes. Contract: descriptions only. Web:
  the three "later run" sentences say when the move back is accepted; the mock has the same rule. Not built: a way out
  for a group that is already stuck (T-0116 q919-6, before the first customer with several pay groups). Also in the PR,
  asked by claude-orch: `people.employee_file_update.export` / `.check` in `NO_INPUT_ACTIONS` (not `.commit`), and the
  web texts of q917-5 on the settlement page.
- 2026-12-27 claude-web: S1 web, PR #866. `/payroll/pay-groups` (payroll.run.read; controls with payroll.run.manage): groups per legal entity with the default one marked, new group, rename, on / off, placing an employee from a month; refusals in sentences (GROUP_HAS_UNRUN_MONTHS and MONTH_OPENED name their month). Runs: group badge in the list and on the run, `?group=` filter, group choice in the new-run and trial dialogs only where an entity has an own group that is on, trial offer per pay group; `nobody_to_pay` said in words, no payment step. Linked from the payroll settings card and the runs list. Not built: a list of the members of a group (no route in the contract), reach limited to chosen groups (server note above). The month check / month page still read the default group's run (server note above): no change on the web.
- 2026-12-28 claude-web: web part of q852-6, in PR of branch `task/T-0251-s1-web` (with T-0251 S1 web). The month page names each pay group that has people for a month it never ran, with its oldest such month and a link to the new-run dialog of that month and group (`unrun_pay_group_months` of the month state, else of the last check; said once; nothing when the list is empty or left out); the month card on the runs page counts them after a check. Without `payroll.run.manage` the groups are named without the link. Tests `payGroups/unrunMonths.test.tsx` (11).
- 2026-12-30 claude-backend: S3 server, PR #984 (approvers and payroll managers of a group, migration 0127). State and next steps: Evidence, S3.
